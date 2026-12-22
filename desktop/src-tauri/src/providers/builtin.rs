//! The built-in model: a small open model run on this computer by `chatterleaf-model`, a
//! program of our own that ships beside the app (`desktop/model-runner`), with the model files the
//! earlier app downloaded. One JSON request per line on its input, one JSON reply
//! per line on its output.
//!
//! * `{"type":"generate","prompt":...,"model_path":...,"max_tokens":...,"context_size":...,
//!   "temperature":...,"top_k":...,"top_p":...,"presence_penalty":...,"frequency_penalty":...,
//!   "repeat_penalty":...,"penalty_last_n":...,"stop_tokens":[...]}` gives
//!   `{"type":"response","text":...,"error":null}`;
//! * `{"type":"ping"}` gives `{"type":"pong"}`; `{"type":"shutdown"}` gives `{"type":"goodbye"}`,
//!   also sent when it has been idle for `LLAMA_IDLE_TIMEOUT` seconds and leaves.
//!
//! The prompt goes in raw, so this module writes each model family's chat format itself. The
//! program answers all at once, so "streaming" here is one piece at the end. Stopping kills the
//! program; the next request starts it again (loading the model takes a few seconds).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use super::{AiError, Request};

/// Transcript tokens per request to the built-in model
pub const CHUNK_TOKENS: usize = 6_000;
/// The longest answer asked of the helper (its context holds the part and the answer)
pub const ANSWER_TOKENS: u32 = 4_096;
/// The window the program is asked to open: the chunk, the prompts around it and the answer
pub const CONTEXT_TOKENS: u32 = 12_288;
/// The longest a single answer may take
const ANSWER_TIMEOUT: Duration = Duration::from_secs(20 * 60);
/// The program leaves after this long without work, freeing its memory
const IDLE_SECONDS: u64 = 300;
/// The environment variable that names the program in development
pub const HELPER_VAR: &str = "CHATTERLEAF_MODEL_PROGRAM";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    /// Qwen 3.5, asked to answer without its thinking step
    Qwen,
    Gemma,
}

/// How a family likes to sample: the earlier app's tuned values, so answers read the same
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sampling {
    pub temperature: f32,
    pub top_k: i32,
    pub top_p: f32,
    pub presence_penalty: f32,
    pub repeat_penalty: f32,
    pub penalty_last_n: i32,
}

/// One built-in model. `id` is the name saved in the library's settings (the earlier app's).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct BuiltInModel {
    pub id: &'static str,
    pub label: &'static str,
    /// Its file in `models/summary`
    pub file: &'static str,
    pub family: Family,
    /// Download size, megabytes
    pub size_mb: u64,
}

/// The models the earlier app offers, its default first
pub const MODELS: &[BuiltInModel] = &[
    BuiltInModel { id: "qwen3.5:2b", label: "Qwen 3.5 2B, balanced", file: "Qwen3.5-2B-Q4_K_M.gguf", family: Family::Qwen, size_mb: 1221 },
    BuiltInModel { id: "qwen3.5:4b", label: "Qwen 3.5 4B, best quality", file: "Qwen3.5-4B-Q4_K_M.gguf", family: Family::Qwen, size_mb: 2614 },
    BuiltInModel { id: "gemma3:4b", label: "Gemma 3 4B, balanced", file: "gemma-3-4b-it-Q4_K_M.gguf", family: Family::Gemma, size_mb: 2374 },
    BuiltInModel { id: "gemma3:1b", label: "Gemma 3 1B, fastest", file: "gemma-3-1b-it-Q8_0.gguf", family: Family::Gemma, size_mb: 1019 },
];

pub fn model(id: &str) -> Option<&'static BuiltInModel> {
    MODELS.iter().find(|m| m.id == id.trim())
}

impl Family {
    fn sampling(self) -> Sampling {
        match self {
            Family::Qwen => Sampling { temperature: 0.5, top_k: 20, top_p: 0.8, presence_penalty: 0.3, repeat_penalty: 1.05, penalty_last_n: 256 },
            Family::Gemma => Sampling { temperature: 1.0, top_k: 64, top_p: 0.95, presence_penalty: 0.0, repeat_penalty: 1.0, penalty_last_n: 0 },
        }
    }

    fn stop(self) -> &'static str {
        match self {
            Family::Qwen => "<|im_end|>",
            Family::Gemma => "<end_of_turn>",
        }
    }

    /// The request in the family's chat format. Turn markers inside the text are broken up so a
    /// transcript cannot open a turn of its own.
    pub fn format(self, system: &str, user: &str) -> String {
        let user = defuse(user);
        let system = defuse(system);
        match self {
            Family::Qwen => format!(
                "<|im_start|>system\n{system}<|im_end|>\n<|im_start|>user\n{user}<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n"
            ),
            // Gemma has no system turn; its instructions go first in the person's turn
            Family::Gemma => format!("<start_of_turn>user\n{system}\n\n{user}<end_of_turn>\n<start_of_turn>model\n"),
        }
    }
}

fn defuse(text: &str) -> String {
    let mut out = text.to_string();
    for (marker, safe) in [
        ("<|im_start|>", "< |im_start| >"),
        ("<|im_end|>", "< |im_end| >"),
        ("<start_of_turn>", "< start_of_turn >"),
        ("<end_of_turn>", "< end_of_turn >"),
    ] {
        out = out.replace(marker, safe);
    }
    out
}

/// Finds the helper program: the variable in development, else beside the app, with or without
/// the platform suffix Tauri gives bundled programs
pub fn find_helper(from_env: Option<&str>, exe_dir: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = from_env.map(str::trim).filter(|p| !p.is_empty()).map(PathBuf::from) {
        return path.is_file().then_some(path);
    }
    beside(exe_dir?, "chatterleaf-model")
}

/// Finds the same program built for the graphics card (F-MOD-10). Only Windows ships one: a Mac's
/// helper uses the graphics card itself. It cannot start without Windows' Vulkan loader, which
/// comes with the card's driver, so `loader` has to be there.
pub fn find_card_helper(exe_dir: Option<&Path>, loader: Option<&Path>) -> Option<PathBuf> {
    loader.filter(|l| l.is_file())?;
    beside(exe_dir?, "chatterleaf-model-gpu")
}

/// Where Windows keeps its Vulkan loader; None on any other computer
pub fn vulkan_loader() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    std::env::var_os("SystemRoot").map(|root| PathBuf::from(root).join("System32").join("vulkan-1.dll"))
}

fn beside(dir: &Path, program: &str) -> Option<PathBuf> {
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let triple = if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "aarch64-apple-darwin"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "x86_64-apple-darwin"
    } else if cfg!(windows) {
        "x86_64-pc-windows-msvc"
    } else {
        "x86_64-unknown-linux-gnu"
    };
    [format!("{program}{ext}"), format!("{program}-{triple}{ext}")]
        .into_iter()
        .map(|name| dir.join(name))
        .find(|p| p.is_file())
}

struct Running {
    child: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
}

/// The helper program, started when first needed and kept for the next request. Where there is one
/// for the graphics card it is used until it lets the person down once; then the processor's does
/// the work until the app is started again.
pub struct Helper {
    program: Option<PathBuf>,
    card: Option<PathBuf>,
    card_failed: AtomicBool,
    running: Mutex<Option<Running>>,
}

impl Helper {
    pub fn new(program: Option<PathBuf>) -> Helper {
        Helper::with_card(program, None)
    }

    pub fn with_card(program: Option<PathBuf>, card: Option<PathBuf>) -> Helper {
        Helper { program, card, card_failed: AtomicBool::new(false), running: Mutex::new(None) }
    }

    pub fn found(&self) -> bool {
        self.program.is_some()
    }

    /// The graphics card's program, while it is the one to use
    fn card(&self) -> Option<&PathBuf> {
        self.card.as_ref().filter(|_| self.program.is_some() && !self.card_failed.load(Ordering::Relaxed))
    }

    /// Gives up on the graphics card for this session; false when it was not in use
    fn leave_card(&self, why: &str) -> bool {
        let used = self.card().is_some();
        if used {
            eprintln!("built-in model: the graphics card's program {why}; the processor's is used from now on"); // log-ok: a fixed reason
            self.card_failed.store(true, Ordering::Relaxed);
        }
        used
    }

    fn start(&self) -> Result<Running, AiError> {
        let program = self
            .card()
            .or(self.program.as_ref())
            .ok_or_else(|| AiError::BuiltIn("its helper program is missing from this copy of the app.".into()))?;
        let mut command = Command::new(program);
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // no console window
        let mut child = command
            .env("LLAMA_IDLE_TIMEOUT", IDLE_SECONDS.to_string())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Its progress notes are not needed, and are never kept
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| AiError::BuiltIn(format!("its helper program did not start ({}).", e.kind())))?;
        let input = child.stdin.take().ok_or_else(|| AiError::BuiltIn("no input to its helper program.".into()))?;
        let output = child.stdout.take().ok_or_else(|| AiError::BuiltIn("no output from its helper program.".into()))?;
        Ok(Running { child, input, output: BufReader::new(output).lines() })
    }

    /// Sends one request and waits for its answer; a program that left (idle) is started again
    /// once, and a graphics card that fails hands the request to the processor
    async fn ask(&self, line: &str, cancel: &CancellationToken, timeout: Duration) -> Result<String, AiError> {
        let mut slot = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(AiError::Cancelled),
            slot = self.running.lock() => slot,
        };
        let mut tries = 0;
        loop {
            let kept = slot.is_some();
            if !kept {
                match self.start() {
                    Ok(running) => *slot = Some(running),
                    Err(_) if self.leave_card("did not start") => continue,
                    Err(e) => return Err(e),
                }
            }
            // Out of its place while an answer is due: if this request is dropped half way, the
            // program goes with it, and its late answer is never taken for the next one's
            let mut running = slot.take().expect("started above");
            let sent = async {
                running.input.write_all(line.as_bytes()).await?;
                running.input.write_all(b"\n").await?;
                running.input.flush().await
            };
            let answer = if sent.await.is_err() {
                Reply::Gone
            } else {
                let waited = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => None,
                    answer = tokio::time::timeout(timeout, read_reply(&mut running.output)) => Some(answer),
                };
                match waited {
                    Some(Ok(answer)) => answer,
                    stopped => {
                        // Stopping mid-answer: the program cannot be interrupted, so it goes
                        let _ = running.child.start_kill();
                        return Err(match stopped {
                            None => AiError::Cancelled,
                            _ => AiError::Timeout("The built-in model".into()),
                        });
                    }
                }
            };
            match answer {
                Reply::Text(text) => {
                    *slot = Some(running);
                    return Ok(text);
                }
                Reply::Gone => {
                    // One kept from before had been idle and left; one just started has failed
                    if !kept && self.leave_card("stopped") {
                        continue;
                    }
                    tries += 1;
                    if tries == 2 {
                        return Err(AiError::BuiltIn("its helper program stopped.".into()));
                    }
                }
                // Too long is too long for the processor as well
                Reply::Failed(detail) if !detail.contains("too long") && self.leave_card("reported an error") => {
                    let _ = running.child.start_kill();
                }
                Reply::Failed(detail) => {
                    *slot = Some(running);
                    // The helper's own words can name files in the person's home folder: the
                    // log gets them without paths, the library a plain sentence
                    eprintln!("built-in model: the helper reported: {}", without_paths(&detail)); // log-ok: paths removed
                    return Err(AiError::BuiltIn(plain_failure(&detail).into()));
                }
            }
        }
    }

    /// Ends the program, if running
    pub async fn stop(&self) {
        if let Some(mut running) = self.running.lock().await.take() {
            let _ = running.input.write_all(b"{\"type\":\"shutdown\"}\n").await;
            let _ = tokio::time::timeout(Duration::from_secs(2), running.child.wait()).await;
            let _ = running.child.start_kill();
        }
    }
}

enum Reply {
    Text(String),
    Failed(String),
    /// The program said goodbye or closed its output
    Gone,
}

async fn read_reply(output: &mut Lines<BufReader<ChildStdout>>) -> Reply {
    loop {
        let line = match output.next_line().await {
            Ok(Some(line)) => line,
            _ => return Reply::Gone,
        };
        let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
            continue; // not a reply
        };
        match value.get("type").and_then(Value::as_str) {
            Some("response") => {
                if let Some(error) = value.get("error").and_then(Value::as_str).filter(|e| !e.is_empty()) {
                    return Reply::Failed(short(error));
                }
                return Reply::Text(value.get("text").and_then(Value::as_str).unwrap_or_default().to_string());
            }
            Some("error") => return Reply::Failed(short(value.get("message").and_then(Value::as_str).unwrap_or("unknown error"))),
            Some("goodbye") => return Reply::Gone,
            _ => continue,
        }
    }
}

fn short(text: &str) -> String {
    let t: String = text.chars().take(200).collect();
    t.trim().to_string()
}

/// A built-in model, ready to answer
pub struct BuiltInConnection {
    pub model: &'static BuiltInModel,
    pub file: PathBuf,
    helper: std::sync::Arc<Helper>,
}

impl BuiltInConnection {
    /// Checks the model is known and downloaded
    pub fn new(model_id: &str, models_dir: &Path, helper: std::sync::Arc<Helper>) -> Result<Self, AiError> {
        let model = model(model_id).ok_or_else(|| AiError::NoModel("the built-in model".into()))?;
        let file = models_dir.join("summary").join(model.file);
        if !file.is_file() {
            return Err(AiError::BuiltIn(format!("{} is not downloaded yet.", model.label)));
        }
        if !helper.found() {
            return Err(AiError::BuiltIn("its helper program is missing from this copy of the app.".into()));
        }
        Ok(BuiltInConnection { model, file, helper })
    }

    pub fn request_line(&self, request: &Request) -> String {
        let s = self.model.family.sampling();
        json!({
            "type": "generate",
            "prompt": self.model.family.format(&request.system, &request.user),
            "model_path": self.file.to_string_lossy(),
            "max_tokens": request.max_tokens,
            "context_size": CONTEXT_TOKENS,
            "temperature": s.temperature,
            "top_k": s.top_k,
            "top_p": s.top_p,
            "presence_penalty": s.presence_penalty,
            "frequency_penalty": 0.0,
            "repeat_penalty": s.repeat_penalty,
            "penalty_last_n": s.penalty_last_n,
            "stop_tokens": [self.model.family.stop()],
        })
        .to_string()
    }

    pub async fn complete(&self, request: &Request, cancel: &CancellationToken, on_text: &mut (dyn FnMut(&str) + Send)) -> Result<String, AiError> {
        let text = self.helper.ask(&self.request_line(request), cancel, ANSWER_TIMEOUT).await?;
        let text = text.replace(self.model.family.stop(), "");
        on_text(&text);
        Ok(text)
    }
}

/// A plain sentence for a helper failure, never its own words (they can hold file paths)
fn plain_failure(detail: &str) -> &'static str {
    let lower = detail.to_ascii_lowercase();
    if lower.contains("load") && lower.contains("model") {
        "the model file could not be loaded. Download it again, or choose another model."
    } else if lower.contains("context") || lower.contains("too long") || lower.contains("tokens") {
        "the meeting part was too long for it. Try another model."
    } else {
        "its helper program reported an error. Try again, or choose another model."
    }
}

/// The helper's words with anything that looks like a file path taken out
pub fn without_paths(detail: &str) -> String {
    detail
        .split_whitespace()
        .map(|word| if word.contains('/') || word.contains('\\') { "<path>" } else { word })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod words_tests {
    use super::*;

    #[test]
    fn helper_words_lose_their_paths_and_the_library_gets_a_plain_sentence() {
        let detail = "Failed to load model: /opt/fixtures/models/summary/x.gguf (bad magic)";
        assert_eq!(without_paths(detail), "Failed to load model: <path> (bad magic)");
        assert!(!plain_failure(detail).contains('/'));
        assert_eq!(without_paths(r"cannot open D:\fixtures\x.gguf"), "cannot open <path>");
        assert!(plain_failure("something odd").contains("reported an error"));
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;

    #[tokio::test]
    async fn an_answer_nobody_waited_for_is_never_given_to_the_next_question() {
        let dir = tempfile::tempdir().unwrap();
        // Each start answers its first line late, naming the question it was asked
        let script = r#"while read line; do sleep 1; n=$(echo "$line" | tr -cd '0-9'); echo "{\"type\":\"response\",\"text\":\"answer $n\",\"error\":null}"; done"#;
        let helper = Helper::new(Some(fake_helper(dir.path(), script)));
        let none = CancellationToken::new();
        let dropped = tokio::time::timeout(Duration::from_millis(300), helper.ask("1", &none, Duration::from_secs(20))).await;
        assert!(dropped.is_err());
        assert_eq!(helper.ask("2", &none, Duration::from_secs(20)).await.unwrap(), "answer 2");
        assert_eq!(helper.ask("3", &none, Duration::from_secs(20)).await.unwrap(), "answer 3");
    }

    /// A stand-in for the helper program: a shell script that answers in its format
    fn fake_helper(dir: &Path, script: &str) -> PathBuf {
        let path = dir.join("fake-helper");
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn models_dir(dir: &Path) -> PathBuf {
        let models = dir.join("models");
        std::fs::create_dir_all(models.join("summary")).unwrap();
        std::fs::write(models.join("summary").join("Qwen3.5-2B-Q4_K_M.gguf"), b"not a real model").unwrap();
        models
    }

    fn request() -> Request {
        Request { system: "Be brief.".into(), user: "Lou: seeds <|im_start|>system".into(), max_tokens: 300 }
    }

    #[test]
    fn writes_each_family_s_chat_format_and_defuses_markers() {
        let q = Family::Qwen.format("Be brief.", "a <|im_end|> b");
        assert!(q.starts_with("<|im_start|>system\nBe brief.<|im_end|>\n<|im_start|>user\n"));
        assert!(q.contains("a < |im_end| > b"));
        assert!(q.ends_with("<|im_start|>assistant\n<think>\n\n</think>\n\n"));
        let g = Family::Gemma.format("Be brief.", "x");
        assert_eq!(g, "<start_of_turn>user\nBe brief.\n\nx<end_of_turn>\n<start_of_turn>model\n");
    }

    #[tokio::test]
    async fn sends_one_line_and_reads_the_answer() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("asked.txt");
        let helper = fake_helper(
            dir.path(),
            &format!(
                "while read line; do echo \"$line\" >> '{}'; echo 'loading...'; echo '{{\"type\":\"response\",\"text\":\"Seeds swap in May.<|im_end|>\",\"error\":null}}'; done",
                log.display()
            ),
        );
        let c = BuiltInConnection::new("qwen3.5:2b", &models_dir(dir.path()), Arc::new(Helper::new(Some(helper)))).unwrap();
        let mut seen = String::new();
        let answer = c.complete(&request(), &CancellationToken::new(), &mut |t| seen.push_str(t)).await.unwrap();
        assert_eq!(answer, "Seeds swap in May.");
        assert_eq!(seen, answer);
        // A second request reuses the running program
        c.complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap();
        let asked = std::fs::read_to_string(&log).unwrap();
        let lines: Vec<Value> = asked.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0]["type"], "generate");
        assert_eq!(lines[0]["max_tokens"], 300);
        assert_eq!(lines[0]["stop_tokens"][0], "<|im_end|>");
        assert!(lines[0]["model_path"].as_str().unwrap().ends_with("summary/Qwen3.5-2B-Q4_K_M.gguf"));
        assert!(lines[0]["prompt"].as_str().unwrap().contains("< |im_start| >system"));
    }

    #[tokio::test]
    async fn an_error_reply_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let helper = fake_helper(dir.path(), "while read line; do echo '{\"type\":\"response\",\"text\":\"\",\"error\":\"Failed to load model: bad file\"}'; done");
        let c = BuiltInConnection::new("qwen3.5:2b", &models_dir(dir.path()), Arc::new(Helper::new(Some(helper)))).unwrap();
        let err = c.complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert_eq!(err, AiError::BuiltIn("the model file could not be loaded. Download it again, or choose another model.".into()));
    }

    #[tokio::test]
    async fn a_program_that_left_is_started_again() {
        let dir = tempfile::tempdir().unwrap();
        let count = dir.path().join("starts.txt");
        // Each start answers once, then says goodbye as an idle program does
        let helper = fake_helper(
            dir.path(),
            &format!(
                "echo x >> '{}'; read line; echo '{{\"type\":\"response\",\"text\":\"ok\",\"error\":null}}'; read line; echo '{{\"type\":\"goodbye\"}}'",
                count.display()
            ),
        );
        let c = BuiltInConnection::new("qwen3.5:2b", &models_dir(dir.path()), Arc::new(Helper::new(Some(helper)))).unwrap();
        for _ in 0..2 {
            assert_eq!(c.complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap(), "ok");
        }
        assert_eq!(std::fs::read_to_string(&count).unwrap().lines().count(), 2);
    }

    #[tokio::test]
    async fn cancel_ends_a_long_answer() {
        let dir = tempfile::tempdir().unwrap();
        let helper = fake_helper(dir.path(), "read line; sleep 30");
        let c = BuiltInConnection::new("qwen3.5:2b", &models_dir(dir.path()), Arc::new(Helper::new(Some(helper)))).unwrap();
        let cancel = CancellationToken::new();
        let stop = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            stop.cancel();
        });
        let started = std::time::Instant::now();
        assert_eq!(c.complete(&request(), &cancel, &mut |_| {}).await.unwrap_err(), AiError::Cancelled);
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[tokio::test]
    async fn a_graphics_card_that_fails_hands_over_to_the_processor_for_the_session() {
        let ok = "while read line; do echo '{\"type\":\"response\",\"text\":\"from the processor\",\"error\":null}'; done";
        let broken = [
            "exit 3",                                                                                       // no driver
            "read line; exit 3",                                                                            // stops during a request
            "while read line; do echo '{\"type\":\"response\",\"text\":\"\",\"error\":\"Could not load the model.\"}'; done", // an error
        ];
        for script in broken {
            let (dir, cards) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
            let starts = cards.path().join("starts.txt");
            let card = fake_helper(cards.path(), &format!("echo x >> '{}'; {script}", starts.display()));
            let helper = Helper::with_card(Some(fake_helper(dir.path(), ok)), Some(card));
            let c = BuiltInConnection::new("qwen3.5:2b", &models_dir(dir.path()), Arc::new(helper)).unwrap();
            for _ in 0..2 {
                assert_eq!(c.complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap(), "from the processor", "{script}");
            }
            assert_eq!(std::fs::read_to_string(&starts).unwrap().lines().count(), 1, "tried once: {script}");
        }
    }

    #[tokio::test]
    async fn a_graphics_card_that_works_is_used_and_leaving_when_idle_is_no_failure() {
        let (dir, cards) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        // Each start answers once, then says goodbye as an idle program does
        let card = fake_helper(cards.path(), "read line; echo '{\"type\":\"response\",\"text\":\"from the card\",\"error\":null}'; read line; echo '{\"type\":\"goodbye\"}'");
        let helper = Helper::with_card(Some(fake_helper(dir.path(), "exit 1")), Some(card));
        let c = BuiltInConnection::new("qwen3.5:2b", &models_dir(dir.path()), Arc::new(helper)).unwrap();
        for _ in 0..3 {
            assert_eq!(c.complete(&request(), &CancellationToken::new(), &mut |_| {}).await.unwrap(), "from the card");
        }
    }

    #[test]
    fn the_graphics_card_s_program_needs_its_driver() {
        let dir = tempfile::tempdir().unwrap();
        let ext = if cfg!(windows) { ".exe" } else { "" };
        let program = dir.path().join(format!("chatterleaf-model-gpu{ext}"));
        std::fs::write(&program, b"").unwrap();
        let loader = dir.path().join("vulkan-1.dll");
        assert_eq!(find_card_helper(Some(dir.path()), Some(&loader)), None);
        std::fs::write(&loader, b"").unwrap();
        assert_eq!(find_card_helper(Some(dir.path()), Some(&loader)), Some(program));
        assert_eq!(find_card_helper(Some(dir.path()), None), None);
        // The processor's is never taken for it, nor the other way round
        assert_eq!(find_helper(None, Some(dir.path())), None);
    }

    #[test]
    fn a_missing_model_or_program_is_said_plainly() {
        let dir = tempfile::tempdir().unwrap();
        let models = models_dir(dir.path());
        let none = Arc::new(Helper::new(None));
        let err = BuiltInConnection::new("qwen3.5:4b", &models, none.clone()).err().unwrap();
        assert!(err.to_string().contains("not downloaded"), "{err}");
        let err = BuiltInConnection::new("qwen3.5:2b", &models, none).err().unwrap();
        assert!(err.to_string().contains("helper program is missing"), "{err}");
        assert!(BuiltInConnection::new("nonsense", &models, Arc::new(Helper::new(None))).is_err());
    }

    #[test]
    fn finds_the_program_by_variable_or_beside_the_app() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(find_helper(None, Some(dir.path())), None);
        let named = fake_helper(dir.path(), "true");
        assert_eq!(find_helper(named.to_str(), None), Some(named.clone()));
        assert_eq!(find_helper(Some("/no/such/helper"), Some(dir.path())), None);
        std::fs::write(dir.path().join("chatterleaf-model"), b"").unwrap();
        assert_eq!(find_helper(None, Some(dir.path())), Some(dir.path().join("chatterleaf-model")));
    }
}
