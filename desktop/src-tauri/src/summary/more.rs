//! More of what the window can ask of summaries (the parity work): a pasted summary, the
//! language, the built-in models' downloads, Ollama's own models, a custom server's test, the
//! guide to this computer with its speed test, name formats and suggestions, and what happens by
//! itself once a recording is saved.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{Datelike, Local, Timelike};
use serde::Serialize;
use tauri::{Emitter, Manager};
use tokio_util::sync::CancellationToken;

use super::commands::{self, Ai, AiView, SUMMARY_EVENT};
use super::language::{self, Found};
use super::{machine, models, naming, SummaryEvent};
use crate::library::Library;
use crate::providers::ollama::{Local as OllamaModel, Ollama};
use crate::providers::{self, AiError, Connection, Model, Request, Timeouts};
use crate::speech::commands::DownloadEvent;

type AiState<'a> = tauri::State<'a, Arc<Ai>>;

fn library<'a>(state: &'a tauri::State<'_, crate::State>) -> Result<&'a Arc<Library>, String> {
    state.0.as_ref().map_err(Clone::clone)
}

fn failed(what: &'static str, said: &'static str) -> impl Fn(anyhow::Error) -> String {
    move |e| {
        eprintln!("summary: {what} failed: {e:#}");
        said.to_string()
    }
}

// ===== A pasted summary =====

/// Saves the person's own summary; one being written meanwhile is stopped
#[tauri::command]
pub async fn summary_paste(
    state: tauri::State<'_, crate::State>,
    ai: AiState<'_>,
    meeting_id: String,
    markdown: String,
) -> Result<String, String> {
    // Our own sentences, never the text pasted
    let saved = library(&state)?
        .summary_paste(&meeting_id, &markdown)
        .await
        .map_err(|e| e.to_string())?;
    ai.cancel_job(&meeting_id);
    Ok(saved)
}

// ===== The language =====

#[derive(Debug, Clone, Serialize)]
pub struct LanguageView {
    /// The meeting's own choice: a code, "auto", or None when it follows Settings
    pub language: Option<String>,
    /// False when the meeting has no folder to keep a choice in, so the window keeps it
    pub kept_here: bool,
    #[serde(flatten)]
    pub found: Found,
}

async fn folder(library: &Library, meeting_id: &str) -> Result<Option<std::path::PathBuf>, String> {
    Ok(library
        .meeting_source(meeting_id)
        .await
        .map_err(failed("reading the meeting", "The meeting could not be read."))?
        .ok_or("The meeting was not found.")?
        .folder_path)
}

#[tauri::command]
pub async fn summary_language(state: tauri::State<'_, crate::State>, meeting_id: String) -> Result<LanguageView, String> {
    let library = library(&state)?;
    let folder = folder(library, &meeting_id).await?;
    let meeting = library
        .meeting(&meeting_id)
        .await
        .map_err(failed("reading the meeting", "The meeting could not be read."))?
        .ok_or("The meeting was not found.")?;
    Ok(LanguageView {
        language: crate::writes::saved_summary_language(folder.as_deref()),
        kept_here: folder.is_some_and(|f| f.join(crate::recording::files::METADATA_FILE).is_file()),
        found: language::detect(&meeting.segments),
    })
}

/// Keeps a meeting's summary language (None: as Settings has it); false when the window must
#[tauri::command]
pub async fn summary_set_language(
    state: tauri::State<'_, crate::State>,
    meeting_id: String,
    language: Option<String>,
) -> Result<bool, String> {
    let folder = folder(library(&state)?, &meeting_id).await?;
    language::save(folder.as_deref(), language.as_deref()).map_err(failed("saving the language", "The language could not be saved."))
}

// ===== The built-in models =====

/// Starts downloading a built-in model; it reports through `summary-model-download` events. Once
/// here, it is chosen when no other model was, or when the chosen built-in one is not here.
#[tauri::command]
pub fn summary_model_download(app: tauri::AppHandle, ai: AiState<'_>, model: String) -> Result<(), String> {
    let (spec, cancel) = ai.built_in.begin(&model)?;
    let ai = ai.inner().clone();
    tauri::async_runtime::spawn(async move {
        let emit = |e: DownloadEvent| {
            let _ = app.emit(models::DOWNLOAD_EVENT, e);
        };
        let last = ai.built_in.run(spec, cancel, emit).await;
        if last.state == "ready" {
            if let Some(Ok(library)) = app.try_state::<crate::State>().map(|s| s.0.clone()) {
                if let Err(e) = adopt(&library, &ai, &spec.id).await {
                    eprintln!("summary: the downloaded model was not chosen: {e:#}");
                }
            }
        }
        emit(last);
    });
    Ok(())
}

/// Chooses a model that has just arrived, unless another choice already works
async fn adopt(library: &Library, ai: &Ai, id: &str) -> anyhow::Result<bool> {
    let choice = library.ai_choice().await?;
    let idle = match choice.provider.as_deref().map(providers::provider) {
        None => true,
        Some(Some(p)) => p.id == "builtin-ai" && !ai.built_in.installed(&choice.model),
        Some(None) => false,
    };
    if idle {
        library.save_ai_choice("builtin-ai", id, None, None).await?;
    }
    Ok(idle)
}

#[tauri::command]
pub fn summary_model_cancel(ai: AiState<'_>, model: String) {
    ai.built_in.cancel(&model);
}

#[tauri::command]
pub async fn summary_model_delete(state: tauri::State<'_, crate::State>, ai: AiState<'_>, model: String) -> Result<AiView, String> {
    if ai.working() {
        return Err("A model is working now. Wait for it to finish, or stop it, then delete the model.".into());
    }
    // The helper may still hold the file open
    ai.helper.stop().await;
    ai.built_in.delete(&model)?;
    commands::view(library(&state)?, &ai).await
}

// ===== Ollama's own models =====

/// The event that carries an Ollama download's progress
pub const OLLAMA_EVENT: &str = "ollama-download";
pub(super) const PULL_JOB: &str = "ollama-pull";

async fn ollama(library: &Library, ai: &Ai) -> Result<Ollama, String> {
    let choice = library
        .ai_choice()
        .await
        .map_err(failed("reading the choice", "The AI settings could not be read."))?;
    let address = choice.ollama_endpoint.unwrap_or_else(|| providers::OLLAMA_DEFAULT.into());
    if !providers::is_local_address(&address) && !choice.allow_cloud {
        return Err(AiError::CloudOff("Ollama on another computer".into()).to_string());
    }
    let key = ai.key("ollama").await.map_err(|e| e.to_string())?;
    Ollama::new(&address, key, Timeouts::default()).map_err(|e| e.to_string())
}

fn ollama_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    let fine = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '/');
    if name.is_empty() || name.len() > 200 || !name.chars().all(fine) {
        return Err("Type a model's name as Ollama lists it, such as llama3.2 or qwen2.5:7b.".into());
    }
    Ok(name.to_string())
}

/// Refuses to fetch a model that could not be used while cloud services are off
fn may_pull(allow_cloud: bool, name: &str) -> Result<(), String> {
    if !allow_cloud && providers::ollama::runs_elsewhere(name, None) {
        return Err(AiError::CloudOff(format!("The Ollama model {name}")).to_string());
    }
    Ok(())
}

#[tauri::command]
pub async fn ollama_models(state: tauri::State<'_, crate::State>, ai: AiState<'_>) -> Result<Vec<OllamaModel>, String> {
    let ollama = ollama(library(&state)?, &ai).await?;
    tokio::time::timeout(Duration::from_secs(20), ollama.list())
        .await
        .map_err(|_| "Ollama took too long to list its models.".to_string())?
        .map_err(|e| e.to_string())
}

/// Asks Ollama to download a model; progress comes through `ollama-download` events
#[tauri::command]
pub async fn ollama_pull(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::State>,
    ai: AiState<'_>,
    model: String,
) -> Result<(), String> {
    let name = ollama_name(&model)?;
    let library = library(&state)?;
    let choice = library
        .ai_choice()
        .await
        .map_err(failed("reading the choice", "The AI settings could not be read."))?;
    may_pull(choice.allow_cloud, &name)?;
    let ollama = ollama(library, &ai).await?;
    let cancel = CancellationToken::new();
    if !ai.start_job(PULL_JOB.into(), &cancel) {
        return Err("Ollama is already downloading a model.".into());
    }
    let job = ai.job_ends(PULL_JOB);
    tauri::async_runtime::spawn(async move {
        let emit = |state, done, total, message| {
            let event = DownloadEvent {
                model: name.clone(),
                state,
                done,
                total,
                message,
            };
            let _ = app.emit(OLLAMA_EVENT, event);
        };
        emit("downloading", 0, 0, None);
        let mut shown = u64::MAX;
        let result = ollama
            .pull(&name, &cancel, &mut |done, total| {
                let step = done.saturating_mul(200) / total.max(1);
                if step != shown {
                    shown = step;
                    emit("downloading", done, total, None);
                }
            })
            .await;
        drop(job);
        match result {
            Ok(()) => emit("ready", 0, 0, None),
            Err(AiError::Cancelled) => emit("cancelled", 0, 0, None),
            Err(e) => {
                eprintln!("ollama: download failed: {}", e.kind());
                emit("failed", 0, 0, Some(e.to_string()));
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub fn ollama_pull_cancel(ai: AiState<'_>) -> bool {
    ai.cancel_job(PULL_JOB)
}

#[tauri::command]
pub async fn ollama_delete(state: tauri::State<'_, crate::State>, ai: AiState<'_>, model: String) -> Result<Vec<OllamaModel>, String> {
    let ollama = ollama(library(&state)?, &ai).await?;
    ollama.delete(&ollama_name(&model)?).await.map_err(|e| e.to_string())?;
    ollama.list().await.map_err(|e| e.to_string())
}

// ===== Trying a model =====

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tried {
    pub model: String,
    pub seconds: f64,
}

const TEST_WAIT: Duration = Duration::from_secs(60);

/// Asks the chosen model for one word, to see that its address, key and name work
pub async fn answers(connection: &Connection) -> Result<Tried, AiError> {
    let request = Request {
        system: "You are being tested. Answer with one word.".into(),
        user: "Say ready.".into(),
        max_tokens: 512,
    };
    let clock = Instant::now();
    let asked = tokio::time::timeout(TEST_WAIT, connection.complete(&request, &CancellationToken::new(), &mut |_| {})).await;
    match asked.map_err(|_| AiError::Timeout(connection.label()))? {
        // It answered; a small answer limit cutting it short is not a fault
        Ok(_) | Err(AiError::Cut(_)) => Ok(Tried {
            model: commands::model_name(connection),
            seconds: clock.elapsed().as_secs_f64(),
        }),
        Err(e) => Err(e),
    }
}

#[tauri::command]
pub async fn ai_test(state: tauri::State<'_, crate::State>, ai: AiState<'_>) -> Result<Tried, String> {
    let choice = library(&state)?
        .ai_choice()
        .await
        .map_err(failed("reading the choice", "The AI settings could not be read."))?;
    let connection = ai.connect(&choice).await.map_err(|e| e.to_string())?;
    answers(&connection).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn model_guide() -> machine::Guide {
    machine::guide(machine::this_machine())
}

/// A made-up meeting of a few minutes, for the speed test
const SAMPLE: &str = include_str!("speed-sample.txt");
const SPEED_JOB: &str = "speed-test";

/// Summarises the made-up sample with the model chosen, if it runs on this computer
pub async fn time_sample(connection: &Connection, cancel: &CancellationToken) -> Result<Tried, AiError> {
    let request = Request {
        system: super::SYSTEM.into(),
        user: format!(
            "Summarise this meeting in a short paragraph, then list the decisions and the tasks.\n\n<transcript>\n{SAMPLE}\n</transcript>"
        ),
        max_tokens: 2_000.min(connection.answer_tokens()),
    };
    let clock = Instant::now();
    connection.complete(&request, cancel, &mut |_| {}).await?;
    Ok(Tried {
        model: commands::model_name(connection),
        seconds: clock.elapsed().as_secs_f64(),
    })
}

#[tauri::command]
pub async fn model_speed_test(state: tauri::State<'_, crate::State>, ai: AiState<'_>) -> Result<Tried, String> {
    let choice = library(&state)?
        .ai_choice()
        .await
        .map_err(failed("reading the choice", "The AI settings could not be read."))?;
    runs_here(&ai, &choice).await?;
    let connection = ai.connect(&choice).await.map_err(|e| e.to_string())?;
    let cancel = CancellationToken::new();
    if !ai.start_job(SPEED_JOB.into(), &cancel) {
        return Err("The speed test is already running.".into());
    }
    let _job = ai.job_ends(SPEED_JOB);
    let result = time_sample(&connection, &cancel).await;
    result.map_err(|e| match e {
        AiError::Cut(p) => format!("{p} stopped before it finished the sample. Try again, or try another model."),
        other => other.to_string(),
    })
}

/// The speed test sends nothing anywhere, so it is only for a model on this computer
async fn runs_here(ai: &Ai, choice: &crate::writes::AiChoice) -> Result<(), String> {
    on_this_computer(choice)?;
    match ai.runs(choice, Duration::from_secs(5)).await {
        commands::Runs::Here => Ok(()),
        _ => Err(ELSEWHERE.into()),
    }
}

const ELSEWHERE: &str = "The speed test is for models on this computer. The one chosen runs elsewhere.";

fn on_this_computer(choice: &crate::writes::AiChoice) -> Result<(), String> {
    let here = match choice.provider.as_deref().and_then(providers::provider).map(|p| p.id) {
        None => return Err("Choose or download a model on this computer first.".into()),
        Some("builtin-ai") => true,
        Some("ollama") => providers::is_local_address(choice.ollama_endpoint.as_deref().unwrap_or(providers::OLLAMA_DEFAULT)),
        Some("custom-openai") => choice.custom.as_ref().is_some_and(|c| providers::is_local_address(&c.endpoint)),
        Some(_) => false,
    };
    if here {
        Ok(())
    } else {
        Err(ELSEWHERE.into())
    }
}

#[tauri::command]
pub fn model_speed_stop(ai: AiState<'_>) -> bool {
    ai.cancel_job(SPEED_JOB)
}

// ===== Prices =====

/// The address of a service's price page, from the file the cost guide reads; no other address
/// can be opened this way
fn price_page(provider: &str) -> Option<String> {
    let prices: serde_json::Value = serde_json::from_str(include_str!("../../../src/lib/prices.json")).ok()?;
    let page = prices["providers"][provider]["page"].as_str()?;
    page.starts_with("https://").then(|| page.to_string())
}

/// Opens a service's price page in the browser, when the person presses its link
#[tauri::command]
pub fn price_page_open(provider: String) -> Result<(), String> {
    let page = price_page(&provider).ok_or("There is no price page for that one.")?;
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("/usr/bin/open");
    // net: opens a fixed price page in the person's browser, when they press its link
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("explorer");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = std::process::Command::new("xdg-open");
    command.arg(&page).spawn().map(|_| ()).map_err(|e| {
        eprintln!("summary: the price page was not opened: {e}");
        "The page could not be opened.".to_string()
    })
}

// ===== Names =====

/// The longest name format kept
const FORMAT_CHARS: usize = 120;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct NameFormat {
    pub format: String,
    /// What a meeting held now would be called
    pub example: String,
}

/// A format's example, for a made-up meeting starting now
fn example(format: &str) -> NameFormat {
    let now = Local::now();
    let start = naming::Start {
        year: now.year(),
        month: now.month(),
        day: now.day(),
        hour: now.hour(),
        minute: now.minute(),
    };
    NameFormat {
        format: format.to_string(),
        example: naming::format_title(format, start, "Benches by the pond", "Garden committee"),
    }
}

/// A format as it is kept: one line, the default when empty
fn tidy_format(format: &str) -> Result<String, String> {
    let format = format.split_whitespace().collect::<Vec<_>>().join(" ");
    if format.chars().count() > FORMAT_CHARS {
        return Err("That name format is too long.".into());
    }
    Ok(if format.is_empty() { "{topic}".into() } else { format })
}

#[tauri::command]
pub async fn name_format(state: tauri::State<'_, crate::State>) -> Result<NameFormat, String> {
    let naming = library(&state)?
        .naming()
        .await
        .map_err(failed("reading the name format", "The name format could not be read."))?;
    Ok(example(&naming.format))
}

/// How a format would look, while it is typed; nothing is saved
#[tauri::command]
pub fn name_format_try(format: String) -> Result<NameFormat, String> {
    tidy_format(&format).map(|f| example(&f))
}

#[tauri::command]
pub async fn name_format_set(state: tauri::State<'_, crate::State>, format: String) -> Result<NameFormat, String> {
    let format = tidy_format(&format)?;
    library(&state)?
        .set_name_format(&format)
        .await
        .map_err(failed("saving the name format", "The name format could not be saved."))?;
    Ok(example(&format))
}

/// A name for a meeting from its words, in the person's format. Nothing is renamed: the person
/// sees it in the name field and keeps it or not.
#[tauri::command]
pub async fn meeting_suggest_name(state: tauri::State<'_, crate::State>, ai: AiState<'_>, meeting_id: String) -> Result<String, String> {
    let library = library(&state)?;
    let meeting = library
        .meeting(&meeting_id)
        .await
        .map_err(failed("reading the meeting", "The meeting could not be read."))?
        .ok_or("The meeting was not found.")?;
    if meeting.segments.iter().all(|s| s.text.trim().is_empty()) && meeting.notes_markdown.is_none() {
        return Err("There is no transcript or notes to take a name from yet.".into());
    }
    let choice = library
        .ai_choice()
        .await
        .map_err(failed("reading the choice", "The AI settings could not be read."))?;
    let connection = commands::connect_for(&ai, &choice, "Suggesting a name").await?;
    match super::suggest_name(library, &connection, &meeting, &CancellationToken::new()).await {
        Ok(Some(name)) => Ok(name),
        Ok(None) => Err("The model found no name in this meeting. Type one yourself, or try again.".into()),
        Err(e) => Err(match e {
            AiError::Cut(p) => format!("{p} stopped before it had a name. Try again."),
            other => other.to_string(),
        }),
    }
}

// ===== Once a recording is saved =====

/// Tells the window a saved recording waits for `after_recordings`
pub const SAVED_EVENT: &str = "recording-kept";

/// Recordings saved and not yet looked at. The window holds the "Auto summary" setting (in the
/// earlier app's place), and may only be opening when a recording ends, so it asks for these
/// when it is ready; each is handed out once.
static WAITING: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn recording_saved(app: &tauri::AppHandle, meeting_id: &str) {
    WAITING.lock().unwrap_or_else(|e| e.into_inner()).push(meeting_id.to_string());
    let _ = app.emit(SAVED_EVENT, meeting_id);
}

fn take_waiting() -> Vec<String> {
    std::mem::take(&mut *WAITING.lock().unwrap_or_else(|e| e.into_inner()))
}

/// What a saved recording gets by itself
#[derive(Debug, Clone, Copy, PartialEq)]
enum Next {
    Summary,
    /// Only a name, if it still has its first one
    Name,
}

/// With "Auto summary" on, a summary, unless there is one already (a recording continued into a
/// meeting whose summary the person may have changed or pasted). Otherwise just a name.
fn next_for(auto: bool, has_summary: bool) -> Next {
    if auto && !has_summary {
        Next::Summary
    } else {
        Next::Name
    }
}

/// Writes a summary (when `auto`) or a name for each recording saved since this was last asked;
/// returns those recordings
#[tauri::command]
pub async fn after_recordings(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::State>,
    ai: AiState<'_>,
    auto: bool,
    language: Option<String>,
) -> Result<Vec<String>, String> {
    let library = library(&state)?.clone();
    let waiting = take_waiting();
    for id in waiting.clone() {
        let (app, library, ai, language) = (app.clone(), library.clone(), ai.inner().clone(), language.clone());
        tauri::async_runtime::spawn(async move {
            // Speakers first, when they are being found, so the summary can use their names
            while crate::who_spoke::commands::pending(&id) {
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            if let Err(message) = follow_up(&app, &library, &ai, &id, auto, language).await {
                let mut e = SummaryEvent::new(&id, "failed");
                e.message = Some(message);
                let _ = app.emit(SUMMARY_EVENT, e);
            }
        });
    }
    Ok(waiting)
}

async fn follow_up(
    app: &tauri::AppHandle,
    library: &Arc<Library>,
    ai: &Arc<Ai>,
    id: &str,
    auto: bool,
    language: Option<String>,
) -> Result<(), String> {
    let Ok(Some(meeting)) = library.meeting(id).await else {
        return Ok(());
    };
    if meeting.segments.iter().all(|s| s.text.trim().is_empty()) {
        return Ok(());
    }
    match next_for(auto, meeting.summary_markdown.is_some()) {
        Next::Summary => commands::start_summary(app, library, ai, id, None, language).await,
        Next::Name => {
            // Quietly: nobody asked for this one, so no model ready is not a problem to show
            let Ok(choice) = library.ai_choice().await else { return Ok(()) };
            if !naming::is_default_title(&meeting.title) || !library.naming().await.is_ok_and(|n| n.auto_name) {
                return Ok(());
            }
            let Ok(connection) = ai.connect(&choice).await else { return Ok(()) };
            if let Some(title) = super::name_if_default(library, &connection, &meeting, &CancellationToken::new()).await {
                let mut e = SummaryEvent::new(id, "renamed");
                e.title = Some(title);
                let _ = app.emit(SUMMARY_EVENT, e);
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::builtin::Helper;
    use crate::providers::keys::MemoryKeys;
    use crate::providers::mock_server::{MockServer, Reply};
    use crate::sample;
    use crate::writes::{AiChoice, CustomServer};

    async fn sample_library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::data_dir::DATABASE_FILE);
        sample::create(&path).await.unwrap();
        (dir, Library::open(&path).await.unwrap())
    }

    fn ai(dir: &std::path::Path) -> Ai {
        Ai::new(
            dir.to_path_buf(),
            dir.join("models"),
            Arc::new(MemoryKeys::default()),
            Arc::new(Helper::new(None)),
        )
    }

    fn put_model(dir: &std::path::Path, id: &str) {
        let file = &models::find(id).unwrap().files[0];
        let folder = dir.join("models/summary");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::File::create(folder.join(&file.name)).unwrap().set_len(file.bytes).unwrap();
    }

    fn server(address: &str) -> AiChoice {
        AiChoice {
            provider: Some("custom-openai".into()),
            custom: Some(CustomServer {
                endpoint: format!("{address}/v1"),
                model: "garden-7b".into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn the_first_downloaded_model_is_chosen_and_a_working_choice_is_left_alone() {
        let (dir, library) = sample_library().await;
        let ai = ai(dir.path());
        put_model(dir.path(), "gemma3:1b");
        assert!(adopt(&library, &ai, "gemma3:1b").await.unwrap());
        let choice = library.ai_choice().await.unwrap();
        assert_eq!(
            (choice.provider.as_deref(), choice.model.as_str()),
            (Some("builtin-ai"), "gemma3:1b")
        );
        // A second download does not take over from one that works
        put_model(dir.path(), "qwen3.5:2b");
        assert!(!adopt(&library, &ai, "qwen3.5:2b").await.unwrap());
        // Chosen but not here (deleted): the new one steps in
        ai.built_in.delete("gemma3:1b").unwrap();
        assert!(adopt(&library, &ai, "qwen3.5:2b").await.unwrap());
        // A service the person chose is never changed
        library.save_ai_choice("claude", "claude-haiku-5-5", None, None).await.unwrap();
        assert!(!adopt(&library, &ai, "qwen3.5:2b").await.unwrap());
        library.close().await;
    }

    #[tokio::test]
    async fn a_server_is_tested_with_its_own_settings_and_says_what_is_wrong() {
        let dir = tempfile::tempdir().unwrap();
        let ok = "data: {\"choices\":[{\"delta\":{\"content\":\"Ready\"}}]}\n\ndata: [DONE]\n\n";
        let mock = MockServer::start(vec![Reply::events(200, vec![ok.into()])]).await;
        let mut choice = server(mock.address());
        let custom = choice.custom.as_mut().unwrap();
        (custom.max_tokens, custom.temperature, custom.top_p) = (Some(64), Some(0.5), Some(0.25));
        let tried = answers(&ai(dir.path()).connect(&choice).await.unwrap()).await.unwrap();
        assert_eq!(tried.model, "garden-7b");
        let body: serde_json::Value = serde_json::from_str(&mock.requests().await[0].body).unwrap();
        assert_eq!(
            (&body["max_tokens"], &body["temperature"], &body["top_p"]),
            (&64.into(), &0.5.into(), &0.25.into())
        );

        // Cut short by a small limit: it still answered
        let cut = "data: {\"choices\":[{\"delta\":{\"content\":\"Rea\"},\"finish_reason\":\"length\"}]}\n\ndata: [DONE]\n\n";
        let mock = MockServer::start(vec![Reply::events(200, vec![cut.into()])]).await;
        assert!(answers(&ai(dir.path()).connect(&server(mock.address())).await.unwrap())
            .await
            .is_ok());

        let mock = MockServer::start(vec![Reply::json(404, r#"{"error":{"message":"no such model"}}"#)]).await;
        let e = answers(&ai(dir.path()).connect(&server(mock.address())).await.unwrap())
            .await
            .unwrap_err();
        assert!(e.to_string().contains("no such model"), "{e}");
    }

    #[tokio::test]
    async fn the_speed_test_reads_only_the_made_up_sample_and_only_on_this_computer() {
        let dir = tempfile::tempdir().unwrap();
        let ok = "data: {\"choices\":[{\"delta\":{\"content\":\"Benches.\"}}]}\n\ndata: [DONE]\n\n";
        let mock = MockServer::start(vec![Reply::events(200, vec![ok.into()])]).await;
        let choice = server(mock.address());
        on_this_computer(&choice).unwrap();
        time_sample(&ai(dir.path()).connect(&choice).await.unwrap(), &CancellationToken::new())
            .await
            .unwrap();
        assert!(mock.requests().await[0].body.contains("compost"));

        assert!(on_this_computer(&AiChoice::default()).unwrap_err().contains("first"));
        let cloud = AiChoice {
            provider: Some("claude".into()),
            allow_cloud: true,
            ..Default::default()
        };
        assert!(on_this_computer(&cloud).unwrap_err().contains("runs elsewhere"));
        assert!(on_this_computer(&server("http://192.168.1.20:1234")).is_err());
    }

    #[test]
    fn every_cloud_service_has_a_price_page_and_nothing_else_does() {
        for p in providers::PROVIDERS {
            assert_eq!(price_page(p.id).is_some(), p.cloud, "{}", p.id);
        }
        assert!(price_page("https://example.com").is_none());
    }

    #[test]
    fn ollama_names_are_checked() {
        assert_eq!(ollama_name(" qwen2.5:7b ").unwrap(), "qwen2.5:7b");
        assert_eq!(
            ollama_name("hf.co/garden/tiny-GGUF:Q4_K_M").unwrap(),
            "hf.co/garden/tiny-GGUF:Q4_K_M"
        );
        for bad in ["", "two words", "a\"b"] {
            assert!(ollama_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_cloud_model_is_not_fetched_while_cloud_services_are_off() {
        assert!(may_pull(false, "gemma4:cloud").unwrap_err().contains("switched off"));
        assert!(may_pull(true, "gemma4:cloud").is_ok() && may_pull(false, "llama3.2").is_ok());
    }

    #[tokio::test]
    async fn ollama_elsewhere_waits_for_cloud_services() {
        let (dir, library) = sample_library().await;
        library
            .save_ai_choice("ollama", "llama3.2", Some("http://192.168.1.20:11434"), None)
            .await
            .unwrap();
        assert!(ollama(&library, &ai(dir.path())).await.err().unwrap().contains("switched off"));
        library.set_allow_cloud(true).await.unwrap();
        assert!(ollama(&library, &ai(dir.path())).await.is_ok());
        library.close().await;
    }

    #[tokio::test]
    async fn the_name_format_is_kept_beside_the_automatic_names_switch() {
        let (_dir, library) = sample_library().await;
        library.set_auto_name(false).await.unwrap();
        library.set_name_format("{date} {topic}").await.unwrap();
        let n = library.naming().await.unwrap();
        assert_eq!((n.auto_name, n.format.as_str()), (false, "{date} {topic}"));
        assert_eq!(tidy_format("  ").unwrap(), "{topic}");
        assert_eq!(tidy_format("{topic}\n {folder}").unwrap(), "{topic} {folder}");
        assert!(tidy_format(&"x".repeat(200)).is_err());
        assert_eq!(example("{topic}, {folder}").example, "Benches by the pond, Garden committee");
        library.close().await;
    }

    #[test]
    fn a_recording_is_handed_out_once_and_never_loses_a_summary_already_there() {
        WAITING.lock().unwrap().push("meeting-made-up".into());
        assert_eq!(take_waiting(), ["meeting-made-up"]);
        assert!(take_waiting().is_empty());
        assert_eq!(next_for(true, false), Next::Summary);
        assert_eq!(next_for(true, true), Next::Name);
        assert_eq!(next_for(false, false), Next::Name);
    }
}
