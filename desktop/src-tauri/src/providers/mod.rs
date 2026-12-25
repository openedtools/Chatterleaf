//! One connection to AI (plan AE3). Three kinds of model sit behind the same call:
//!
//! * the built-in model, run by the `chatterleaf-model` program that ships with the app (`builtin`);
//! * any service that speaks the OpenAI chat format: OpenAI, Groq, OpenRouter, Gemini's
//!   compatible address, Ollama, LM Studio or another address the person types (`openai`);
//! * Claude, through Anthropic's Messages API (`claude`).
//!
//! Every kind streams its answer as it is written, can be stopped at any moment, lists its models
//! and fails with a sentence a person can act on. Keys come from the system's credential store
//! (`keys`) and are never logged or sent back to the window.

pub mod builtin;
pub mod claude;
pub mod keys;
pub mod ollama;
pub mod openai;
pub mod sse;

#[cfg(test)]
pub mod mock_server;

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

/// The kinds of model the app can talk to
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    BuiltIn,
    OpenAi,
    Claude,
}

/// One provider the person can choose. `id` is the name saved in the library's settings, the
/// same one the earlier app saves, so a choice made in either app carries over.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ProviderInfo {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    /// True when what is sent leaves this computer for a company's servers
    pub cloud: bool,
    /// Where requests go, when the address is fixed
    pub base: Option<&'static str>,
    /// True when it cannot be used without a key
    pub needs_key: bool,
    /// How many transcript tokens to send in one request
    pub chunk_tokens: usize,
}

/// Every provider, in the order the Models page lists them: on this computer first
pub const PROVIDERS: &[ProviderInfo] = &[
    ProviderInfo {
        id: "builtin-ai",
        label: "Built-in model",
        kind: Kind::BuiltIn,
        cloud: false,
        base: None,
        needs_key: false,
        chunk_tokens: builtin::CHUNK_TOKENS,
    },
    ProviderInfo {
        id: "ollama",
        label: "Ollama",
        kind: Kind::OpenAi,
        cloud: false,
        base: None,
        needs_key: false,
        // Ollama's own default window is small, and its OpenAI address cuts longer input silently
        chunk_tokens: 3_000,
    },
    ProviderInfo {
        id: "custom-openai",
        label: "LM Studio or another server",
        kind: Kind::OpenAi,
        cloud: false,
        base: None,
        needs_key: false,
        chunk_tokens: 6_000,
    },
    ProviderInfo {
        id: "claude",
        label: "Claude",
        kind: Kind::Claude,
        cloud: true,
        base: Some("https://api.anthropic.com"),
        needs_key: true,
        chunk_tokens: 150_000,
    },
    ProviderInfo {
        id: "openai",
        label: "OpenAI",
        kind: Kind::OpenAi,
        cloud: true,
        base: Some("https://api.openai.com/v1"),
        needs_key: true,
        chunk_tokens: 100_000,
    },
    ProviderInfo {
        id: "gemini",
        label: "Gemini",
        kind: Kind::OpenAi,
        cloud: true,
        base: Some("https://generativelanguage.googleapis.com/v1beta/openai"),
        needs_key: true,
        chunk_tokens: 150_000,
    },
    ProviderInfo {
        id: "groq",
        label: "Groq",
        kind: Kind::OpenAi,
        cloud: true,
        base: Some("https://api.groq.com/openai/v1"),
        needs_key: true,
        // Groq's free tier counts tokens per minute tightly
        chunk_tokens: 10_000,
    },
    ProviderInfo {
        id: "openrouter",
        label: "OpenRouter",
        kind: Kind::OpenAi,
        cloud: true,
        base: Some("https://openrouter.ai/api/v1"),
        needs_key: true,
        chunk_tokens: 60_000,
    },
];

/// Ollama's address when none was saved
pub const OLLAMA_DEFAULT: &str = "http://localhost:11434";
/// LM Studio's address, offered as a starting point for "another server"
pub const LM_STUDIO_DEFAULT: &str = "http://localhost:1234/v1";
/// A custom server's context window when none was saved (LM Studio's default)
pub const CUSTOM_CONTEXT_DEFAULT: u32 = 8_192;

/// The provider with this saved name. The earlier app also accepted a few older spellings of the
/// built-in model's name.
pub fn provider(id: &str) -> Option<&'static ProviderInfo> {
    let id = match id.trim().to_ascii_lowercase().as_str() {
        "local-llama" | "localllama" => "builtin-ai".to_string(),
        other => other.to_string(),
    };
    PROVIDERS.iter().find(|p| p.id == id)
}

/// A rough count of tokens: about four characters per token for Latin script, about one per
/// character for scripts such as Chinese, Japanese and Korean. Used to cut long meetings and to
/// budget requests; it errs on the high side.
pub fn estimate_tokens(text: &str) -> usize {
    let mut narrow = 0usize;
    let mut wide = 0usize;
    for c in text.chars() {
        if (c as u32) < 0x2E80 {
            narrow += 1;
        } else {
            wide += 1;
        }
    }
    narrow.div_ceil(4) + wide
}

/// What one request asks of a model
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    /// How the model should behave (a system prompt)
    pub system: String,
    /// The work itself
    pub user: String,
    /// The longest answer wanted, in tokens
    pub max_tokens: u32,
}

/// How long to wait. The first piece of an answer can take a while (a local model loads, a cloud
/// model thinks), so the wait applies between pieces, not to the whole answer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timeouts {
    pub connect: Duration,
    /// The longest silence while an answer streams
    pub idle: Duration,
}

impl Default for Timeouts {
    fn default() -> Self {
        Timeouts {
            connect: Duration::from_secs(15),
            idle: Duration::from_secs(180),
        }
    }
}

/// Why work that sends to a model elsewhere had to stop
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Withdrawn {
    /// Cloud services were turned off
    CloudOff,
    /// Another model was chosen
    OtherModel,
}

/// The leave to send to a model that is not on this computer. Every connection to one holds the
/// leave given when it was made, and none can send without it, so taking the leave back stops all
/// work under way, a request being answered included. A model on this computer needs none.
#[derive(Debug, Default)]
pub struct Leave {
    gone: CancellationToken,
    why: OnceLock<Withdrawn>,
}

impl Leave {
    pub fn take_back(&self, why: Withdrawn) {
        let _ = self.why.set(why);
        self.gone.cancel();
    }

    pub fn taken_back(&self) -> Option<Withdrawn> {
        self.why.get().copied()
    }
}

/// Why a request did not give an answer. Each says what to do in words a person understands; none
/// carries a key, a prompt or meeting text.
#[derive(Debug, Clone, PartialEq)]
pub enum AiError {
    Cancelled,
    /// The provider needs a key and none is saved
    NoKey(String),
    /// Cloud services are switched off
    CloudOff(String),
    /// The leave to send was taken back while the work was going on
    Stopped { provider: String, why: Withdrawn },
    /// No model chosen
    NoModel(String),
    /// The service answered with an error
    Refused { provider: String, status: u16, message: String },
    Timeout(String),
    /// The service could not be reached
    Unreachable(String),
    /// The built-in model could not run
    BuiltIn(String),
    /// The answer was empty
    Empty(String),
    /// The answer stopped before it was finished (too long, or the stream broke off)
    Cut(String),
    /// Anything else, said as it is
    Other(String),
}

impl std::fmt::Display for AiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AiError::Cancelled => write!(f, "Stopped."),
            AiError::NoKey(p) => write!(f, "{p} needs an API key. Add one in Settings, Summaries."),
            AiError::CloudOff(p) => write!(
                f,
                "{p} runs on a company's servers, and sending to cloud services is switched off. Turn it on in Settings, Privacy, or choose a model on this computer."
            ),
            AiError::Stopped { provider, why } => {
                let what = match why {
                    Withdrawn::CloudOff => "Cloud services were switched off",
                    Withdrawn::OtherModel => "Another model was chosen",
                };
                write!(f, "{what}, so {provider} was stopped and nothing more is sent to it. What you already had is kept.")
            }
            AiError::NoModel(p) => write!(f, "Choose a model for {p} in Settings, Summaries."),
            AiError::Refused { provider, status, message } => match status {
                401 | 403 => write!(f, "{provider} did not accept the API key ({status}). Check it in Settings, Summaries."),
                404 => write!(f, "{provider} does not know that model or address ({status}). {message}"),
                429 => write!(f, "{provider} says too many requests or no credit left ({status}). Wait a minute, or check the account. {message}"),
                _ => write!(f, "{provider} answered with an error ({status}). {message}"),
            },
            AiError::Timeout(p) => write!(f, "{p} stopped answering. Try again."),
            AiError::Unreachable(p) => write!(f, "{p} could not be reached. Check the address and that it is running, or the internet connection."),
            AiError::BuiltIn(m) => write!(f, "The built-in model could not run: {m}"),
            AiError::Empty(p) => write!(f, "{p} gave an empty answer. Try again, or try another model."),
            AiError::Cut(p) => write!(f, "{p} stopped before the summary was finished, so the earlier one was kept. Try again, or try another model."),
            AiError::Other(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for AiError {}

impl AiError {
    /// A short name for the log: no provider message, no text of the meeting
    pub fn kind(&self) -> &'static str {
        match self {
            AiError::Cancelled => "stopped",
            AiError::NoKey(_) => "no key",
            AiError::CloudOff(_) => "cloud off",
            AiError::Stopped { why: Withdrawn::CloudOff, .. } => "cloud switched off",
            AiError::Stopped { why: Withdrawn::OtherModel, .. } => "another model chosen",
            AiError::NoModel(_) => "no model",
            AiError::Refused { .. } => "refused",
            AiError::Timeout(_) => "timeout",
            AiError::Unreachable(_) => "unreachable",
            AiError::BuiltIn(_) => "built-in model failed",
            AiError::Empty(_) => "empty answer",
            AiError::Cut(_) => "answer cut off",
            AiError::Other(_) => "other",
        }
    }
}

/// A client for one provider: timeouts, and no redirects, so a server cannot send the
/// transcript on to another address. A model on this computer is spoken to directly: a proxy set
/// on the computer would carry the meeting's text off it.
pub(crate) fn client(timeouts: &Timeouts, address: &str) -> reqwest::Result<reqwest::Client> {
    let mut builder = reqwest::Client::builder();
    if is_local_address(address) {
        builder = builder.no_proxy();
    }
    builder
        .connect_timeout(timeouts.connect)
        .read_timeout(timeouts.idle)
        .redirect(reqwest::redirect::Policy::none())
        .build()
}

/// The most read of an answer that comes whole (a list of models, an error, a short answer)
const MOST_BODY: usize = 8 * 1024 * 1024;

/// A response's text, read no further than `MOST_BODY`, so a broken server cannot fill the memory
pub(crate) async fn body_text(mut response: reqwest::Response) -> reqwest::Result<String> {
    let mut body: Vec<u8> = Vec::new();
    while let Some(piece) = response.chunk().await? {
        body.extend_from_slice(&piece);
        if body.len() > MOST_BODY {
            body.truncate(MOST_BODY);
            break;
        }
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// Turns a failed HTTP call into an error that names the provider and never the request
pub(crate) fn http_error(provider: &str, e: &reqwest::Error) -> AiError {
    if e.is_timeout() {
        AiError::Timeout(provider.to_string())
    } else {
        AiError::Unreachable(provider.to_string())
    }
}

/// The error message in a service's error body (`{"error": {"message": ...}}` or
/// `{"error": "..."}`), cut short; the body itself is never shown or logged whole
pub(crate) fn error_message(body: &str) -> String {
    let parsed: Option<serde_json::Value> = serde_json::from_str(body).ok();
    let message = parsed.as_ref().and_then(|v| {
        let e = v.get("error")?;
        e.get("message").and_then(|m| m.as_str()).or_else(|| e.as_str()).map(str::to_string)
    });
    let mut text = message.unwrap_or_default().trim().to_string();
    if text.chars().count() > 240 {
        text = text.chars().take(240).collect::<String>() + "...";
    }
    text
}

/// A model ready to answer
pub enum Connection {
    BuiltIn(builtin::BuiltInConnection),
    OpenAi(openai::OpenAiConnection),
    Claude(claude::ClaudeConnection),
}

impl Connection {
    /// The provider's name for messages
    pub fn label(&self) -> String {
        match self {
            Connection::BuiltIn(_) => "The built-in model".to_string(),
            Connection::OpenAi(c) => c.label.clone(),
            Connection::Claude(_) => "Claude".to_string(),
        }
    }

    /// False once cloud services were turned off, or another model was chosen, under work that
    /// goes to a model elsewhere
    pub fn may_send(&self) -> bool {
        self.leave().is_none_or(|l| l.taken_back().is_none())
    }

    fn leave(&self) -> Option<&Arc<Leave>> {
        match self {
            Connection::BuiltIn(_) => None,
            Connection::OpenAi(c) => c.leave.as_ref(),
            Connection::Claude(c) => c.leave.as_ref(),
        }
    }

    /// Ties the connection to a leave; for a model that is not on this computer
    pub fn needs(&mut self, leave: Arc<Leave>) {
        match self {
            Connection::BuiltIn(_) => {}
            Connection::OpenAi(c) => c.leave = Some(leave),
            Connection::Claude(c) => c.leave = Some(leave),
        }
    }

    /// Runs `work`, which sends something, for as long as there is leave to
    async fn with_leave<T>(&self, work: impl std::future::Future<Output = Result<T, AiError>>) -> Result<T, AiError> {
        let Some(leave) = self.leave() else { return work.await };
        tokio::select! {
            biased;
            _ = leave.gone.cancelled() => Err(AiError::Stopped {
                provider: self.label(),
                why: leave.taken_back().unwrap_or(Withdrawn::CloudOff),
            }),
            done = work => done,
        }
    }

    /// The models the service offers
    pub async fn models(&self, cancel: &CancellationToken) -> Result<Vec<String>, AiError> {
        self.with_leave(async {
            match self {
                Connection::OpenAi(c) => c.models(cancel).await,
                Connection::Claude(c) => c.models(cancel).await,
                Connection::BuiltIn(_) => Ok(Vec::new()),
            }
        })
        .await
    }

    /// How many transcript tokens fit in one request
    pub fn chunk_tokens(&self) -> usize {
        match self {
            Connection::BuiltIn(_) => builtin::CHUNK_TOKENS,
            Connection::OpenAi(c) => c.chunk_tokens,
            Connection::Claude(_) => provider("claude").map_or(100_000, |p| p.chunk_tokens),
        }
    }
}

/// Anything that answers a request, streaming: the real connections, and stand-ins in tests
pub trait Model: Send + Sync {
    /// Sends `request` and calls `on_text` with each piece of the answer as it arrives. Returns
    /// the whole answer. Stops with `AiError::Cancelled` soon after `cancel` fires.
    fn complete<'a>(
        &'a self,
        request: &'a Request,
        cancel: &'a CancellationToken,
        on_text: &'a mut (dyn FnMut(&str) + Send),
    ) -> impl std::future::Future<Output = Result<String, AiError>> + Send + 'a;

    /// Transcript tokens per request
    fn budget(&self) -> usize;

    /// The longest answer this model may be asked for, thinking included
    fn answer_tokens(&self) -> u32 {
        4_096
    }
}

impl Model for Connection {
    async fn complete<'a>(&'a self, request: &'a Request, cancel: &'a CancellationToken, on_text: &'a mut (dyn FnMut(&str) + Send)) -> Result<String, AiError> {
        let text = self
            .with_leave(async {
                match self {
                    Connection::BuiltIn(c) => c.complete(request, cancel, on_text).await,
                    Connection::OpenAi(c) => c.complete(request, cancel, on_text).await,
                    Connection::Claude(c) => c.complete(request, cancel, on_text).await,
                }
            })
            .await?;
        if text.trim().is_empty() {
            return Err(AiError::Empty(self.label()));
        }
        Ok(text)
    }

    fn budget(&self) -> usize {
        self.chunk_tokens()
    }

    fn answer_tokens(&self) -> u32 {
        match self {
            Connection::BuiltIn(_) => builtin::ANSWER_TOKENS,
            Connection::OpenAi(c) => c.answer_tokens,
            Connection::Claude(_) => claude::ANSWER_TOKENS,
        }
    }
}

/// True when an address is this computer (so nothing leaves it)
pub fn is_local_address(address: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(address.trim()) else {
        return false;
    };
    match url.host() {
        Some(url::Host::Domain(d)) => d.eq_ignore_ascii_case("localhost") || d.to_ascii_lowercase().ends_with(".localhost"),
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    }
}

/// Runs `work` until it finishes or `cancel` fires
pub(crate) async fn or_cancel<T>(cancel: &CancellationToken, work: impl std::future::Future<Output = Result<T, AiError>>) -> Result<T, AiError> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(AiError::Cancelled),
        done = work => done,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_model_on_this_computer_is_never_reached_through_a_proxy() {
        // The proxy settings are read when a client is made, so the test runs itself again with one set
        if std::env::var("CHATTERLEAF_PROXY_TEST").is_err() {
            let proxy = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            proxy.set_nonblocking(true).unwrap();
            let at = format!("http://{}", proxy.local_addr().unwrap());
            let ran = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["providers::tests::a_model_on_this_computer_is_never_reached_through_a_proxy", "--exact"])
                .env("CHATTERLEAF_PROXY_TEST", "1")
                .env("HTTP_PROXY", &at)
                .env("http_proxy", &at)
                .env("ALL_PROXY", &at)
                .env_remove("NO_PROXY")
                .env_remove("no_proxy")
                .output()
                .unwrap();
            assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stdout));
            assert!(proxy.accept().is_err(), "the proxy heard from the app");
            return;
        }
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let model = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", model.local_addr().unwrap());
        let answers = tokio::spawn(async move {
            let (mut s, _) = model.accept().await.unwrap();
            let _ = s.read(&mut [0u8; 4096]).await;
            s.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok").await.unwrap();
        });
        let said = client(&Timeouts::default(), &address).unwrap().get(&address).send().await.unwrap();
        assert_eq!(body_text(said).await.unwrap(), "ok");
        answers.await.unwrap();
    }

    #[test]
    fn every_saved_name_the_earlier_app_uses_is_known() {
        for id in ["openai", "claude", "groq", "ollama", "openrouter", "gemini", "builtin-ai", "custom-openai"] {
            assert!(provider(id).is_some(), "{id}");
        }
        assert_eq!(provider("Local-Llama").unwrap().id, "builtin-ai");
        assert_eq!(provider("something-else"), None);
    }

    #[test]
    fn estimates_tokens_for_latin_and_wide_scripts() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);
        assert_eq!(estimate_tokens("회의록"), 3);
        assert!(estimate_tokens(&"word ".repeat(1000)) >= 1250);
    }

    #[test]
    fn knows_which_addresses_are_this_computer() {
        assert!(is_local_address("http://localhost:11434"));
        assert!(is_local_address("http://127.0.0.1:1234/v1"));
        assert!(is_local_address("http://[::1]:8080"));
        assert!(!is_local_address("http://192.168.1.20:1234/v1"));
        assert!(!is_local_address("https://api.example.com/v1"));
        assert!(!is_local_address("not an address"));
    }

    #[test]
    fn errors_read_plainly_and_carry_only_the_service_message() {
        assert_eq!(error_message(r#"{"error":{"message":"Model not found"}}"#), "Model not found");
        assert_eq!(error_message(r#"{"error":"bad"}"#), "bad");
        assert_eq!(error_message("<html>oops</html>"), "");
        let e = AiError::Refused { provider: "Groq".into(), status: 401, message: String::new() };
        assert!(e.to_string().contains("did not accept the API key"));
        assert!(AiError::CloudOff("OpenAI".into()).to_string().contains("switched off"));
    }
}
