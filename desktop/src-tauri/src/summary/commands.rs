//! What the window can ask of the AI side: the provider choice and keys (Settings, Summaries), the
//! templates, and writing or stopping a summary. Summaries report through `summary` events.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::Emitter;
use tokio_util::sync::CancellationToken;

use super::templates::{self, TemplateInfo};
use super::{Origin, SummaryEvent};
use crate::library::Library;
use crate::providers::builtin::{self, BuiltInConnection, Helper};
use crate::providers::claude::{self, ClaudeConnection};
use crate::providers::keys::{self, KeyStore};
use crate::providers::ollama;
use crate::providers::openai::{OpenAiConnection, Tuning};
use crate::providers::{self, AiError, Connection, Kind, Leave, ProviderInfo, Timeouts, Withdrawn};
use crate::speech::store::ModelState;
use crate::writes::{AiChoice, CustomServer};

/// The event a summary reports through
pub const SUMMARY_EVENT: &str = "summary";

/// The AI side's state while the app runs
pub struct Ai {
    /// The app's data folder (custom templates live in its `templates` folder)
    pub data_dir: PathBuf,
    /// Where models are kept (built-in models in its `summary` folder)
    pub models_dir: PathBuf,
    pub keys: Arc<dyn KeyStore>,
    pub helper: Arc<Helper>,
    /// The built-in models' files and downloads
    pub built_in: Arc<super::models::SummaryModels>,
    jobs: Mutex<HashMap<String, CancellationToken>>,
    /// The leave that connections to models elsewhere are given now
    leave: Mutex<Arc<Leave>>,
    /// One change of the cloud switch or the model at a time, so the leave follows what is saved
    changing: tokio::sync::Mutex<()>,
}

/// Where the chosen model runs
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Runs {
    Here,
    /// On other computers, a company's or the person's own; named as a refusal names it
    Elsewhere(String),
    /// Asked for through this computer's Ollama, which passes it on to its own servers
    OllamaCloud(String),
}

/// How long the Ollama on this computer has to say what a model is: before work, and for Settings
const ASK_BEFORE_WORK: Duration = Duration::from_secs(5);
const ASK_FOR_SETTINGS: Duration = Duration::from_secs(2);

/// True when a server of one's own is most likely Ollama, by its usual port
fn ollama_port(address: &str) -> bool {
    reqwest::Url::parse(address.trim()).is_ok_and(|u| u.port() == Some(11434))
}

impl Ai {
    pub fn new(data_dir: PathBuf, models_dir: PathBuf, keys: Arc<dyn KeyStore>, helper: Arc<Helper>) -> Ai {
        let built_in = super::models::SummaryModels::new(models_dir.clone(), crate::speech::download::Downloader::default());
        Ai {
            built_in: Arc::new(built_in),
            data_dir,
            models_dir,
            keys,
            helper,
            jobs: Mutex::new(HashMap::new()),
            leave: Mutex::default(),
            changing: tokio::sync::Mutex::default(),
        }
    }

    fn templates_dir(&self) -> PathBuf {
        self.data_dir.join("templates")
    }

    /// A saved key, read off the async threads (the system may ask the person first)
    pub(super) async fn key(&self, provider: &str) -> Result<Option<String>, AiError> {
        let store = self.keys.clone();
        let account = keys::account(provider);
        tokio::task::spawn_blocking(move || store.get(&account))
            .await
            .map_err(|_| AiError::Other("The credential store could not be read.".into()))?
            .map_err(AiError::Other)
    }

    /// Whether a key is saved for a provider, never the key itself
    pub async fn has_key(&self, provider: &str) -> Result<bool, String> {
        self.key(provider).await.map(|k| k.is_some()).map_err(|e| e.to_string())
    }

    /// Where a choice's model runs. The one place that decides it, for refusing it while cloud
    /// services are off and for what Settings says.
    pub(super) async fn runs(&self, choice: &AiChoice, wait: Duration) -> Runs {
        let Some(info) = choice.provider.as_deref().and_then(providers::provider) else {
            return Runs::Here;
        };
        if info.cloud {
            return Runs::Elsewhere(info.label.into());
        }
        let (address, model, account, elsewhere, ask) = match (info.id, &choice.custom) {
            ("ollama", _) => {
                let address = choice.ollama_endpoint.as_deref().unwrap_or(providers::OLLAMA_DEFAULT);
                (address, &choice.model, "ollama", "Ollama on another computer", true)
            }
            ("custom-openai", Some(c)) if !c.endpoint.trim().is_empty() => {
                let model = if c.model.trim().is_empty() { &choice.model } else { &c.model };
                (c.endpoint.as_str(), model, "custom-openai", "A server on another computer", ollama_port(&c.endpoint))
            }
            _ => return Runs::Here,
        };
        if !providers::is_local_address(address) {
            return Runs::Elsewhere(elsewhere.into());
        }
        let named = ollama::runs_elsewhere(model, None);
        let passed_on = named || (ask && !model.trim().is_empty() && {
            // A key that cannot be read stops the work itself, with its own words
            let key = self.key(account).await.ok().flatten();
            match ollama::Ollama::new(address, key, Timeouts::default()) {
                Ok(here) => here.elsewhere(model, wait).await,
                Err(_) => false,
            }
        });
        if passed_on {
            Runs::OllamaCloud(format!("The Ollama model {}", model.trim()))
        } else {
            Runs::Here
        }
    }

    /// The chosen model, ready to answer, or why it cannot be used
    pub async fn connect(&self, choice: &AiChoice) -> Result<Connection, AiError> {
        let Some(id) = choice.provider.as_deref() else {
            return Err(AiError::Other("Choose how summaries are written in Settings, Summaries.".into()));
        };
        let info = providers::provider(id)
            .ok_or_else(|| AiError::Other("The saved summary model is not one this app knows. Choose one in Settings, Summaries.".into()))?;
        // Taken first: a switch turned off from here on is noticed, however far this has come
        let leave = self.leave.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let away = match self.runs(choice, ASK_BEFORE_WORK).await {
            Runs::Here => false,
            Runs::Elsewhere(who) | Runs::OllamaCloud(who) if !choice.allow_cloud => return Err(AiError::CloudOff(who)),
            Runs::Elsewhere(_) | Runs::OllamaCloud(_) => true,
        };
        let mut connection = self.connection(choice, info).await?;
        if away {
            connection.needs(leave);
        }
        Ok(connection)
    }

    async fn connection(&self, choice: &AiChoice, info: &'static ProviderInfo) -> Result<Connection, AiError> {
        let timeouts = Timeouts::default();
        match info.id {
            "builtin-ai" => {
                let connection = BuiltInConnection::new(&choice.model, &self.models_dir, self.helper.clone())?;
                // Never run a file that is not the published one
                let (models, id) = (self.built_in.clone(), connection.model.id);
                tokio::task::spawn_blocking(move || models.check(id))
                    .await
                    .map_err(|_| AiError::Other("The model could not be checked.".into()))?
                    .map_err(AiError::Other)?;
                Ok(Connection::BuiltIn(connection))
            }
            "ollama" => {
                let endpoint = choice.ollama_endpoint.clone().unwrap_or_else(|| providers::OLLAMA_DEFAULT.into());
                let trimmed = endpoint.trim().trim_end_matches('/');
                let base = if trimmed.ends_with("/v1") {
                    trimmed.to_string()
                } else {
                    format!("{trimmed}/v1")
                };
                let mut c = OpenAiConnection::new("Ollama", &base, self.key("ollama").await?, &choice.model, timeouts)?;
                c.chunk_tokens = info.chunk_tokens;
                c.answer_tokens = answer_tokens(info.id);
                Ok(Connection::OpenAi(c))
            }
            "custom-openai" => {
                let custom = choice
                    .custom
                    .clone()
                    .filter(|c| !c.endpoint.trim().is_empty())
                    .ok_or_else(|| AiError::Other("Enter the server's address in Settings, Summaries.".into()))?;
                let model = if custom.model.trim().is_empty() {
                    choice.model.clone()
                } else {
                    custom.model.clone()
                };
                let mut c = OpenAiConnection::new("The server", &custom.endpoint, self.key("custom-openai").await?, &model, timeouts)?;
                c.tuning = Tuning {
                    max_tokens: custom.max_tokens.and_then(|t| u32::try_from(t).ok()).filter(|t| *t > 0),
                    temperature: custom.temperature,
                    top_p: custom.top_p,
                };
                c.chunk_tokens = custom_chunk_tokens(custom.context_size, c.tuning.max_tokens);
                c.answer_tokens = c.tuning.max_tokens.unwrap_or_else(|| {
                    let window = custom.context_size.filter(|n| *n > 0).unwrap_or(providers::CUSTOM_CONTEXT_DEFAULT);
                    (window / 2).min(4_096)
                });
                Ok(Connection::OpenAi(c))
            }
            "claude" => {
                let key = self.key("claude").await?.ok_or_else(|| AiError::NoKey("Claude".into()))?;
                Ok(Connection::Claude(ClaudeConnection::new(
                    info.base.unwrap_or_default(),
                    key,
                    &choice.model,
                    timeouts,
                )?))
            }
            _ => {
                let key = self.key(info.id).await?.ok_or_else(|| AiError::NoKey(info.label.into()))?;
                let mut c = OpenAiConnection::new(info.label, info.base.unwrap_or_default(), Some(key), &choice.model, timeouts)?;
                c.completion_tokens_field = info.id == "openai";
                c.chunk_tokens = info.chunk_tokens;
                c.answer_tokens = answer_tokens(info.id);
                Ok(Connection::OpenAi(c))
            }
        }
    }
}

/// The longest answer to ask each service for. Services refuse a request for more than their
/// models give, so this stays within what their usual models allow (Groq's are the smallest).
pub fn answer_tokens(provider: &str) -> u32 {
    match provider {
        "groq" => 8_192,
        "ollama" => 8_192,
        _ => 16_000,
    }
}

/// Transcript tokens per request to a custom server: its window, less room for the answer (at
/// most half the window) and for the prompts around the transcript; never below 512
pub fn custom_chunk_tokens(context: Option<u32>, max_tokens: Option<u32>) -> usize {
    let window = context.filter(|c| *c > 0).unwrap_or(providers::CUSTOM_CONTEXT_DEFAULT) as usize;
    let answer = (max_tokens.unwrap_or(2_048) as usize).min(window / 2);
    window.saturating_sub(answer).saturating_sub(1_200).max(512)
}

/// One provider as Settings shows it
#[derive(Debug, Clone, Serialize)]
pub struct ProviderRow {
    pub id: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    pub cloud: bool,
    pub needs_key: bool,
    pub has_key: bool,
}

/// One built-in model as Settings shows it
#[derive(Debug, Clone, Serialize)]
pub struct BuiltInRow {
    pub id: &'static str,
    pub label: &'static str,
    pub size_mb: u64,
    pub downloaded: bool,
    pub note: String,
    /// Bytes to download
    pub size: u64,
    #[serde(flatten)]
    pub state: ModelState,
    pub downloading: bool,
    /// The one that suits this computer
    pub recommended: bool,
}

/// Everything Settings shows about summaries. Keys are never in it, only whether one is saved.
#[derive(Debug, Clone, Serialize)]
pub struct AiView {
    pub provider: Option<String>,
    pub model: String,
    pub ollama_endpoint: String,
    pub custom: Option<CustomServer>,
    pub allow_cloud: bool,
    /// The chosen Ollama model is one Ollama runs on its own servers, not on this computer
    pub model_in_cloud: bool,
    pub providers: Vec<ProviderRow>,
    pub built_in: Vec<BuiltInRow>,
    /// The built-in model's helper program is present
    pub helper_found: bool,
    pub claude_models: Vec<&'static str>,
}

/// What a choice in Settings sends
#[derive(Debug, Clone, Deserialize)]
pub struct ChoiceForm {
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub endpoint: Option<String>,
    #[serde(default)]
    pub context_size: Option<u32>,
    /// A custom server's finer settings, all at once: one left out goes back to the server's own
    #[serde(default)]
    pub tuning: Option<TuningForm>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct TuningForm {
    #[serde(default)]
    pub context_size: Option<u32>,
    #[serde(default)]
    pub max_tokens: Option<u32>,
    #[serde(default)]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub top_p: Option<f32>,
}

/// Puts the finer settings into a custom server's, or says which one is out of range
pub fn tune(server: &mut CustomServer, form: &TuningForm) -> Result<(), String> {
    if form.context_size.is_some_and(|n| n < 512) {
        return Err("The context size should be 512 or more.".into());
    }
    if form.max_tokens == Some(0) {
        return Err("The longest answer should be 1 token or more.".into());
    }
    if form.temperature.is_some_and(|t| !(0.0..=2.0).contains(&t)) {
        return Err("The temperature should be between 0 and 2.".into());
    }
    if form.top_p.is_some_and(|p| !(p > 0.0 && p <= 1.0)) {
        return Err("Top P should be above 0 and at most 1.".into());
    }
    server.context_size = form.context_size;
    server.max_tokens = form.max_tokens.map(i64::from);
    server.temperature = form.temperature;
    server.top_p = form.top_p;
    Ok(())
}

fn library<'a>(state: &'a tauri::State<'_, crate::State>) -> Result<&'a Arc<Library>, String> {
    state.0.as_ref().map_err(Clone::clone)
}

fn read_failed(e: anyhow::Error) -> String {
    eprintln!("ai: reading settings failed: {e:#}");
    "The AI settings could not be read.".to_string()
}

fn write_failed(e: anyhow::Error) -> String {
    eprintln!("ai: saving settings failed: {e:#}");
    "The AI settings could not be saved.".to_string()
}

pub(super) async fn view(library: &Library, ai: &Ai) -> Result<AiView, String> {
    let choice = library.ai_choice().await.map_err(read_failed)?;
    let mut rows = Vec::new();
    for p in providers::PROVIDERS {
        let has_key = if p.kind == Kind::BuiltIn {
            false
        } else {
            ai.key(p.id).await.ok().flatten().is_some()
        };
        rows.push(ProviderRow {
            id: p.id,
            label: p.label,
            kind: p.kind,
            cloud: p.cloud,
            needs_key: p.needs_key,
            has_key,
        });
    }
    let model_in_cloud = matches!(ai.runs(&choice, ASK_FOR_SETTINGS).await, Runs::OllamaCloud(_));
    let suggested = super::machine::summary_model(&super::machine::this_machine());
    Ok(AiView {
        provider: choice.provider.as_deref().and_then(providers::provider).map(|p| p.id.to_string()),
        model: match choice.provider.as_deref() {
            Some("custom-openai") => choice.custom.as_ref().map(|c| c.model.clone()).unwrap_or(choice.model),
            _ => choice.model,
        },
        ollama_endpoint: choice.ollama_endpoint.unwrap_or_else(|| providers::OLLAMA_DEFAULT.into()),
        custom: choice.custom,
        allow_cloud: choice.allow_cloud,
        model_in_cloud,
        providers: rows,
        built_in: builtin::MODELS
            .iter()
            .filter_map(|m| {
                let spec = super::models::find(m.id).ok()?;
                let state = ai.built_in.state(spec);
                Some(BuiltInRow {
                    id: m.id,
                    label: m.label,
                    size_mb: m.size_mb,
                    downloaded: state == ModelState::Installed,
                    note: spec.note.clone(),
                    size: spec.bytes(),
                    state,
                    downloading: ai.built_in.downloading(m.id),
                    recommended: m.id == suggested,
                })
            })
            .collect(),
        helper_found: ai.helper.found(),
        claude_models: claude::KNOWN_MODELS.to_vec(),
    })
}

#[tauri::command]
pub async fn ai_settings(state: tauri::State<'_, crate::State>, ai: tauri::State<'_, Arc<Ai>>) -> Result<AiView, String> {
    view(library(&state)?, &ai).await
}

/// Removes a provider's key, saved for an address it no longer has
async fn forget_key(ai: &Ai, provider: &'static str) -> Result<(), String> {
    let store = ai.keys.clone();
    tokio::task::spawn_blocking(move || store.delete(&keys::account(provider)))
        .await
        .map_err(|_| "The old key could not be removed.".to_string())?
}

#[tauri::command]
pub async fn ai_choose(state: tauri::State<'_, crate::State>, ai: tauri::State<'_, Arc<Ai>>, choice: ChoiceForm) -> Result<AiView, String> {
    let library = library(&state)?;
    let info = providers::provider(&choice.provider).ok_or("That provider is not one this app knows.")?;
    let saved = library.ai_choice().await.map_err(read_failed)?;
    let mut model = choice.model.trim().to_string();
    if info.id == "claude" && model.is_empty() {
        model = claude::DEFAULT_MODEL.to_string();
    }
    if info.id == "builtin-ai" && model.is_empty() {
        model = ai.built_in.default_id(super::machine::summary_model(&super::machine::this_machine())).to_string();
    }
    let endpoint = choice.endpoint.as_deref().map(str::trim).filter(|e| !e.is_empty());
    if let Some(e) = endpoint {
        if !reqwest::Url::parse(e).is_ok_and(|u| matches!(u.scheme(), "http" | "https")) {
            return Err("That address is not a web address (it should start with http:// or https://).".into());
        }
    }
    let (ollama, custom) = match info.id {
        "ollama" => {
            let new_endpoint = endpoint.unwrap_or(providers::OLLAMA_DEFAULT).to_string();
            let before = saved.ollama_endpoint.as_deref().unwrap_or(providers::OLLAMA_DEFAULT);
            // A key is never sent to an address it was not saved for
            if providers::ollama::native_base(before) != providers::ollama::native_base(&new_endpoint) {
                forget_key(&ai, "ollama").await?;
            }
            (Some(new_endpoint), None)
        }
        "custom-openai" => {
            let mut c = saved.custom.clone().unwrap_or_default();
            let new_endpoint = endpoint.unwrap_or(providers::LM_STUDIO_DEFAULT).to_string();
            // A key is never sent to an address it was not saved for
            if !c.endpoint.is_empty() && c.endpoint.trim_end_matches('/') != new_endpoint.trim_end_matches('/') {
                forget_key(&ai, "custom-openai").await?;
            }
            c.endpoint = new_endpoint;
            c.model = model.clone();
            if choice.context_size.is_some() {
                c.context_size = choice.context_size.filter(|n| *n >= 512);
            }
            if let Some(form) = &choice.tuning {
                tune(&mut c, form)?;
            }
            (None, Some(c))
        }
        _ => (None, None),
    };
    ai.choose(library, info.id, &model, ollama.as_deref(), custom.as_ref())
        .await
        .map_err(write_failed)?;
    view(library, &ai).await
}

#[tauri::command]
pub async fn ai_set_key(
    state: tauri::State<'_, crate::State>,
    ai: tauri::State<'_, Arc<Ai>>,
    provider: String,
    key: String,
) -> Result<AiView, String> {
    let info = providers::provider(&provider)
        .filter(|p| p.kind != Kind::BuiltIn)
        .ok_or("That provider takes no key.")?;
    let store = ai.keys.clone();
    let id = info.id;
    tokio::task::spawn_blocking(move || keys::save(store.as_ref(), id, &key))
        .await
        .map_err(|_| "The key could not be saved.".to_string())??;
    view(library(&state)?, &ai).await
}

impl Ai {
    /// Turns cloud services on or off. Off stops all work that sends to a model elsewhere, at once;
    /// what was stopped does not go on when they are turned on again.
    pub(crate) async fn allow_cloud(&self, library: &Library, allow: bool) -> anyhow::Result<()> {
        let _one = self.changing.lock().await;
        library.set_allow_cloud(allow).await?;
        let mut leave = self.leave.lock().unwrap_or_else(|e| e.into_inner());
        if !allow {
            leave.take_back(Withdrawn::CloudOff);
        } else if leave.taken_back().is_some() {
            *leave = Arc::default();
        }
        Ok(())
    }

    /// Saves which model is used. When the work would now go somewhere else, what is still being
    /// sent to the model chosen before stops; a model on this computer finishes what it is doing.
    async fn choose(&self, library: &Library, provider: &str, model: &str, ollama: Option<&str>, custom: Option<&CustomServer>) -> anyhow::Result<()> {
        let _one = self.changing.lock().await;
        let before = place(&library.ai_choice().await?);
        library.save_ai_choice(provider, model, ollama, custom).await?;
        if place(&library.ai_choice().await?) != before {
            let mut leave = self.leave.lock().unwrap_or_else(|e| e.into_inner());
            // Taken back already: cloud services are off, and stay so
            if leave.taken_back().is_none() {
                leave.take_back(Withdrawn::OtherModel);
                *leave = Arc::default();
            }
        }
        Ok(())
    }
}

/// Where a choice sends the work: the provider, and for a server its address and model too (one
/// Ollama has models here and in its cloud)
fn place(choice: &AiChoice) -> (Option<&'static str>, String, String) {
    let id = choice.provider.as_deref().and_then(providers::provider).map(|p| p.id);
    let (address, model) = match (id, &choice.custom) {
        (Some("ollama"), _) => (choice.ollama_endpoint.as_deref().unwrap_or(providers::OLLAMA_DEFAULT), choice.model.as_str()),
        (Some("custom-openai"), Some(c)) => (c.endpoint.as_str(), c.model.as_str()),
        _ => ("", ""),
    };
    (id, address.trim_end_matches('/').to_string(), model.to_string())
}

#[tauri::command]
pub async fn ai_set_cloud(state: tauri::State<'_, crate::State>, ai: tauri::State<'_, Arc<Ai>>, allow: bool) -> Result<AiView, String> {
    let library = library(&state)?;
    ai.allow_cloud(library, allow).await.map_err(write_failed)?;
    view(library, &ai).await
}

/// The models a provider offers. For Claude without a key, the known ones.
#[tauri::command]
pub async fn ai_models(
    state: tauri::State<'_, crate::State>,
    ai: tauri::State<'_, Arc<Ai>>,
    provider: String,
) -> Result<Vec<String>, String> {
    let library = library(&state)?;
    let mut choice = library.ai_choice().await.map_err(read_failed)?;
    let info = providers::provider(&provider).ok_or("That provider is not one this app knows.")?;
    if info.id == "builtin-ai" {
        return Ok(builtin::MODELS
            .iter()
            .filter(|m| ai.built_in.installed(m.id))
            .map(|m| m.id.to_string())
            .collect());
    }
    if info.id == "claude" && ai.key("claude").await.ok().flatten().is_none() {
        return Ok(claude::KNOWN_MODELS.iter().map(|m| m.to_string()).collect());
    }
    choice.provider = Some(info.id.to_string());
    choice.model = "listing".into();
    if let Some(c) = choice.custom.as_mut() {
        c.model = "listing".into();
    }
    let connection = ai.connect(&choice).await.map_err(|e| e.to_string())?;
    let cancel = CancellationToken::new();
    let listed = tokio::time::timeout(Duration::from_secs(20), connection.models(&cancel))
        .await
    .map_err(|_| format!("{} took too long to list its models.", connection.label()))?;
    listed.map_err(|e| e.to_string())
}

#[tauri::command]
pub fn summary_templates(ai: tauri::State<'_, Arc<Ai>>) -> Vec<TemplateInfo> {
    templates::list(Some(&ai.templates_dir()))
}

/// Starts writing a summary; it reports through `summary` events and is saved when done
#[tauri::command]
pub async fn summary_write(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::State>,
    ai: tauri::State<'_, Arc<Ai>>,
    meeting_id: String,
    template_id: Option<String>,
    language: Option<String>,
) -> Result<(), String> {
    start_summary(&app, library(&state)?, ai.inner(), &meeting_id, template_id, language).await
}

/// Starts a summary, asked for or by itself after a recording. `language` is the one to write in
/// when the meeting has no choice of its own.
pub(super) async fn start_summary(
    app: &tauri::AppHandle,
    library: &Arc<Library>,
    ai: &Arc<Ai>,
    meeting_id: &str,
    template_id: Option<String>,
    language: Option<String>,
) -> Result<(), String> {
    let (app, library, meeting_id) = (app.clone(), library.clone(), meeting_id.to_string());
    let meeting = library
        .meeting(&meeting_id)
        .await
        .map_err(|e| {
            eprintln!("summary: reading the meeting failed: {e:#}");
            "The meeting could not be read.".to_string()
        })?
        .ok_or("The meeting was not found.")?;
    if meeting.elsewhere {
        return Err("This meeting was recorded on another device; its summary can be written there.".into());
    }
    let template_id = template_id.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| {
        if meeting.kind.as_deref() == Some("thoughts") {
            templates::THOUGHTS_ID
        } else {
            templates::DEFAULT_ID
        }
        .to_string()
    });
    let template = templates::get(Some(&ai.templates_dir()), &template_id).ok_or("That template was not found.")?;
    let choice = library.ai_choice().await.map_err(read_failed)?;
    let connection = ai.connect(&choice).await.map_err(|e| e.to_string())?;
    let cancel = CancellationToken::new();
    {
        let mut jobs = ai.jobs.lock().map_err(|_| "busy")?;
        if jobs.contains_key(&meeting_id) {
            return Err("A summary for this meeting is already being written.".into());
        }
        jobs.insert(meeting_id.clone(), cancel.clone());
    }
    let job = ai.job_ends(meeting_id.clone());
    let started = match library.summary_begin(&meeting_id).await {
        Ok(started) => started,
        Err(e) => {
            eprintln!("summary: could not start: {e:#}");
            return Err("The summary could not be started.".into());
        }
    };
    let origin = Origin {
        template_id,
        provider: choice.provider.clone().unwrap_or_default(),
        model: model_name(&connection),
        language,
    };
    tauri::async_runtime::spawn(async move {
        let _job = job;
        let emit = |e: SummaryEvent| {
            let _ = app.emit(SUMMARY_EVENT, e);
        };
        super::run(&library, &connection, &meeting, &template, &origin, &started, &cancel, &emit).await;
    });
    Ok(())
}

pub(super) fn model_name(connection: &Connection) -> String {
    match connection {
        Connection::BuiltIn(c) => c.model.id.to_string(),
        Connection::OpenAi(c) => c.model.clone(),
        Connection::Claude(c) => c.model.clone(),
    }
}

/// Stops a summary being written; the earlier one stays. False when none was being written here
/// (a row left "being written" by a closed app is then simply shown as it is).
#[tauri::command]
pub fn summary_cancel(ai: tauri::State<'_, Arc<Ai>>, meeting_id: String) -> bool {
    let Ok(jobs) = ai.jobs.lock() else { return false };
    match jobs.get(&meeting_id) {
        Some(cancel) => {
            cancel.cancel();
            true
        }
        None => false,
    }
}

// ===== Transcript changes and people (no AI) =====

fn change_failed(e: anyhow::Error) -> String {
    // These messages are this app's own sentences (never meeting text), so they are shown as they are
    let shown = e.to_string();
    eprintln!("edit: {}", if shown.len() > 200 { "failed" } else { shown.as_str() }); // log-ok: own sentences only
    shown
}

#[tauri::command]
pub async fn transcript_edit_line(
    state: tauri::State<'_, crate::State>,
    meeting_id: String,
    line_id: String,
    text: String,
    before: Option<String>,
) -> Result<Option<String>, String> {
    library(&state)?
        .edit_line(&meeting_id, &line_id, &text, before.as_deref())
        .await
        .map_err(change_failed)
}

#[tauri::command]
pub async fn transcript_undo_line(state: tauri::State<'_, crate::State>, meeting_id: String, line_id: String) -> Result<String, String> {
    library(&state)?.undo_line(&meeting_id, &line_id).await.map_err(change_failed)
}

#[tauri::command]
pub async fn transcript_fix(
    state: tauri::State<'_, crate::State>,
    meeting_id: String,
    line_id: String,
    find: String,
    replace: String,
    at: Option<usize>,
) -> Result<String, String> {
    library(&state)?
        .fix_in_line(&meeting_id, &line_id, &find, &replace, at)
        .await
        .map_err(change_failed)
}

/// Accept all: the same fix in the lines the check flagged; returns the batch, for Undo
#[tauri::command]
pub async fn transcript_replace_lines(
    state: tauri::State<'_, crate::State>,
    meeting_id: String,
    find: String,
    replace: String,
    line_ids: Vec<String>,
) -> Result<Vec<crate::edits::LineChange>, String> {
    library(&state)?
        .replace_in_lines(&meeting_id, &find, &replace, &line_ids)
        .await
        .map_err(change_failed)
}

/// Replace everywhere: the same fix in every line of the meeting; returns the batch, for Undo
#[tauri::command]
pub async fn transcript_replace_everywhere(
    state: tauri::State<'_, crate::State>,
    meeting_id: String,
    find: String,
    replace: String,
) -> Result<Vec<crate::edits::LineChange>, String> {
    library(&state)?.replace_everywhere(&meeting_id, &find, &replace).await.map_err(change_failed)
}

/// Undo for an "accept all" batch, in one go; returns the lines put back
#[tauri::command]
pub async fn transcript_restore_lines(
    state: tauri::State<'_, crate::State>,
    meeting_id: String,
    batch: Vec<crate::edits::LineChange>,
) -> Result<Vec<String>, String> {
    library(&state)?.restore_lines(&meeting_id, &batch).await.map_err(change_failed)
}

/// Gives one line to another speaker slot; returns that slot's name
#[tauri::command]
pub async fn line_speaker(
    state: tauri::State<'_, crate::State>,
    meeting_id: String,
    line_id: String,
    speaker_key: String,
) -> Result<Option<String>, String> {
    library(&state)?
        .set_line_speaker(&meeting_id, &line_id, &speaker_key)
        .await
        .map_err(change_failed)
}

#[tauri::command]
pub async fn speaker_name(
    state: tauri::State<'_, crate::State>,
    meeting_id: String,
    speaker_key: String,
    name: Option<String>,
) -> Result<Option<String>, String> {
    let name = name.filter(|n| !n.trim().is_empty());
    library(&state)?
        .name_speaker(&meeting_id, &speaker_key, name.as_deref())
        .await
        .map_err(change_failed)
}

#[tauri::command]
pub async fn people_list(state: tauri::State<'_, crate::State>) -> Result<Vec<crate::edits::Person>, String> {
    library(&state)?.people().await.map_err(read_failed)
}

#[tauri::command]
pub async fn person_meetings(state: tauri::State<'_, crate::State>, person_id: String) -> Result<Vec<crate::edits::PersonMeeting>, String> {
    library(&state)?.person_meetings(&person_id).await.map_err(read_failed)
}

/// Connects for a feature (Ask, the transcript check), saying plainly what to set up when no
/// model is ready
pub(crate) async fn connect_for(ai: &Ai, choice: &AiChoice, feature: &str) -> Result<Connection, String> {
    if choice.provider.is_none() {
        return Err(format!(
            "{feature} needs an AI model, and none is chosen yet. In Settings, Summaries, \
             choose the built-in model (it works offline) or a service."
        ));
    }
    ai.connect(choice).await.map_err(|e| match e {
        AiError::NoModel(_) | AiError::NoKey(_) | AiError::CloudOff(_) | AiError::BuiltIn(_) => {
            format!("{feature} needs a working AI model. {e}")
        }
        other => other.to_string(),
    })
}

// ===== The transcript check =====

/// The event the transcript check reports through
pub const CHECK_EVENT: &str = "check";

#[derive(Debug, Clone, Serialize)]
pub struct CheckEvent {
    pub meeting_id: String,
    /// "reading", "done", "failed" or "cancelled"
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggestions: Option<Vec<super::check::Suggestion>>,
}

impl CheckEvent {
    fn new(meeting_id: &str, state: &'static str) -> CheckEvent {
        CheckEvent {
            meeting_id: meeting_id.to_string(),
            state,
            part: None,
            parts: None,
            message: None,
            suggestions: None,
        }
    }
}

impl Ai {
    /// Registers a job under `key`; false when one is already running
    pub(crate) fn start_job(&self, key: String, cancel: &CancellationToken) -> bool {
        let Ok(mut jobs) = self.jobs.lock() else { return false };
        if jobs.contains_key(&key) {
            return false;
        }
        jobs.insert(key, cancel.clone());
        true
    }

    /// Takes the job off the list when dropped, also when its work ends in a panic, so the same
    /// thing can always be asked for again. Only for a job that is on the list.
    pub(crate) fn job_ends(self: &Arc<Self>, key: impl Into<String>) -> JobEnds {
        JobEnds { ai: self.clone(), key: key.into() }
    }

    /// True while any model is at work (Ollama fetching one is not)
    pub(super) fn working(&self) -> bool {
        self.jobs.lock().map(|j| j.keys().any(|k| k != super::more::PULL_JOB)).unwrap_or(true)
    }

    pub(crate) fn has_job(&self, key: &str) -> bool {
        self.jobs.lock().is_ok_and(|j| j.contains_key(key))
    }

    pub(crate) fn cancel_job(&self, key: &str) -> bool {
        let Ok(jobs) = self.jobs.lock() else { return false };
        jobs.get(key).map(CancellationToken::cancel).is_some()
    }
}

/// See `Ai::job_ends`
pub(crate) struct JobEnds {
    ai: Arc<Ai>,
    key: String,
}

impl Drop for JobEnds {
    fn drop(&mut self) {
        self.ai.jobs.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.key);
    }
}

/// Starts checking a meeting's transcript; it reports through `check` events
#[tauri::command]
pub async fn check_transcript(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::State>,
    ai: tauri::State<'_, Arc<Ai>>,
    meeting_id: String,
) -> Result<(), String> {
    let library = library(&state)?.clone();
    let meeting = library
        .meeting(&meeting_id)
        .await
        .map_err(read_failed)?
        .ok_or("The meeting was not found.")?;
    if meeting.elsewhere {
        return Err("This meeting was recorded on another device; check it there.".into());
    }
    if meeting.segments.iter().all(|s| s.text.trim().is_empty()) {
        return Err("This meeting has no transcript to check.".into());
    }
    let choice = library.ai_choice().await.map_err(read_failed)?;
    let connection = connect_for(&ai, &choice, "Checking the transcript").await?;
    let everyone: Vec<String> = library.people().await.map_err(read_failed)?.into_iter().map(|p| p.name).collect();
    let names = super::check::meeting_names(&meeting, &everyone);
    let cancel = CancellationToken::new();
    let key = format!("check:{meeting_id}");
    if !ai.start_job(key.clone(), &cancel) {
        return Err("This transcript is already being checked.".into());
    }
    let job = ai.job_ends(key);
    tauri::async_runtime::spawn(async move {
        let _job = job;
        let id = meeting.id.clone();
        let emit = |e: CheckEvent| {
            let _ = app.emit(CHECK_EVENT, e);
        };
        let result = super::check::check(&connection, &meeting, &names, &cancel, &mut |part, parts| {
            let mut e = CheckEvent::new(&id, "reading");
            e.part = Some(part);
            e.parts = Some(parts);
            emit(e);
        })
        .await;
        match result {
            Ok(found) => {
                let mut e = CheckEvent::new(&id, "done");
                e.suggestions = Some(found);
                emit(e);
            }
            Err(AiError::Cancelled) => emit(CheckEvent::new(&id, "cancelled")),
            Err(problem) => {
                eprintln!("check: failed: {}", problem.kind());
                let mut e = CheckEvent::new(&id, "failed");
                e.message = Some(match problem {
                    AiError::Cut(p) => format!("{p} stopped before the check was finished. Nothing was changed; try again."),
                    other => other.to_string(),
                });
                emit(e);
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub fn check_cancel(ai: tauri::State<'_, Arc<Ai>>, meeting_id: String) -> bool {
    ai.cancel_job(&format!("check:{meeting_id}"))
}

// ===== Ask =====

/// The event answers stream through
pub const ASK_EVENT: &str = "ask";

/// Starts answering a question about one meeting, or (no meeting) across the library. It
/// reports through `ask` events under `ask_id`, which the window chose.
#[tauri::command]
pub async fn ask(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::State>,
    ai: tauri::State<'_, Arc<Ai>>,
    ask_id: String,
    question: String,
    meeting_id: Option<String>,
) -> Result<(), String> {
    let question = question.trim().to_string();
    if question.is_empty() {
        return Err("Type a question first.".into());
    }
    if question.chars().count() > 2_000 {
        return Err("That question is too long (2,000 characters at most).".into());
    }
    let library = library(&state)?.clone();
    let choice = library.ai_choice().await.map_err(read_failed)?;
    let connection = connect_for(&ai, &choice, "Ask").await?;
    let budget = connection.chunk_tokens();
    let (request, sources) = match &meeting_id {
        Some(id) => {
            let meeting = library
                .meeting(id)
                .await
                .map_err(read_failed)?
                .ok_or("The meeting was not found.")?;
            if meeting.segments.is_empty() && meeting.notes_markdown.is_none() {
                return Err("This meeting has no transcript or notes to answer from.".into());
            }
            (super::ask::about_one(&meeting, &question, budget), Vec::new())
        }
        None => {
            let ids = super::ask::search(&library, &question).await.map_err(read_failed)?;
            if ids.is_empty() {
                return Err("No meeting mentions those words. Try other words, or ask on a meeting's page.".into());
            }
            let mut meetings = Vec::new();
            for id in ids {
                if let Some(m) = library.meeting(&id).await.map_err(read_failed)? {
                    meetings.push(m);
                }
            }
            super::ask::about_many(&meetings, &question, budget)
        }
    };
    let cancel = CancellationToken::new();
    let key = format!("ask:{ask_id}");
    if !ai.start_job(key.clone(), &cancel) {
        return Err("That question is already being answered.".into());
    }
    let job = ai.job_ends(key);
    tauri::async_runtime::spawn(async move {
        let _job = job;
        let emit = |e: super::ask::AskEvent| {
            let _ = app.emit(ASK_EVENT, e);
        };
        let result = super::ask::answer(&connection, request, &cancel, &mut |piece| {
            let mut e = super::ask::AskEvent::new(&ask_id, "text");
            e.text = Some(piece.to_string());
            emit(e);
        })
        .await;
        match result {
            Ok(whole) => {
                let mut e = super::ask::AskEvent::new(&ask_id, "done");
                e.text = Some(super::text::clean(&whole));
                e.sources = sources;
                emit(e);
            }
            Err(AiError::Cancelled) => emit(super::ask::AskEvent::new(&ask_id, "cancelled")),
            Err(problem) => {
                eprintln!("ask: failed: {}", problem.kind());
                let mut e = super::ask::AskEvent::new(&ask_id, "failed");
                e.message = Some(match problem {
                    AiError::Cut(p) => format!("{p} stopped before the answer was finished. Try again, or ask something narrower."),
                    other => other.to_string(),
                });
                emit(e);
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub fn ask_cancel(ai: tauri::State<'_, Arc<Ai>>, ask_id: String) -> bool {
    ai.cancel_job(&format!("ask:{ask_id}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::keys::MemoryKeys;
    use crate::providers::mock_server::{MockServer, Reply};
    use crate::providers::{Model, Request};

    fn ai(keys: MemoryKeys) -> Ai {
        let dir = std::env::temp_dir();
        Ai::new(dir.clone(), dir, Arc::new(keys), Arc::new(Helper::new(None)))
    }

    #[test]
    fn a_job_whose_work_panics_can_be_asked_for_again() {
        let ai = Arc::new(ai(MemoryKeys::default()));
        let cancel = CancellationToken::new();
        assert!(ai.start_job("check:m".into(), &cancel));
        assert!(!ai.start_job("check:m".into(), &cancel), "one at a time");
        let job = ai.job_ends("check:m");
        let broken = std::thread::spawn(move || {
            let _job = job;
            panic!("made up for this test");
        });
        assert!(broken.join().is_err());
        assert!(!ai.working() && ai.start_job("check:m".into(), &cancel));
    }

    fn choice(provider: &str, model: &str, cloud: bool) -> AiChoice {
        AiChoice {
            provider: Some(provider.into()),
            model: model.into(),
            allow_cloud: cloud,
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn refuses_cloud_providers_while_cloud_is_off_and_asks_for_missing_keys() {
        let a = ai(MemoryKeys::default());
        assert!(matches!(
            a.connect(&choice("claude", "", false)).await.err().unwrap(),
            AiError::CloudOff(_)
        ));
        assert_eq!(
            a.connect(&choice("claude", "", true)).await.err().unwrap(),
            AiError::NoKey("Claude".into())
        );
        assert_eq!(
            a.connect(&choice("groq", "m", true)).await.err().unwrap(),
            AiError::NoKey("Groq".into())
        );
        assert!(a
            .connect(&AiChoice::default())
            .await
            .err()
            .unwrap()
            .to_string()
            .contains("Settings, Summaries"));
    }

    #[tokio::test]
    async fn local_servers_need_no_cloud_but_another_computer_does() {
        let a = ai(MemoryKeys::default());
        let mut c = choice("ollama", "llama3.2", false);
        let Connection::OpenAi(o) = a.connect(&c).await.unwrap() else {
            panic!()
        };
        assert_eq!(o.base, "http://localhost:11434/v1");
        c.ollama_endpoint = Some("http://192.168.1.5:11434".into());
        assert!(matches!(a.connect(&c).await.err().unwrap(), AiError::CloudOff(_)));

        let mut c = choice("custom-openai", "", false);
        c.custom = Some(CustomServer {
            endpoint: "http://localhost:1234/v1".into(),
            model: "garden-7b".into(),
            context_size: Some(16_384),
            max_tokens: Some(1000),
            ..Default::default()
        });
        let Connection::OpenAi(o) = a.connect(&c).await.unwrap() else {
            panic!()
        };
        assert_eq!(o.model, "garden-7b");
        assert_eq!(o.chunk_tokens, 16_384 - 1000 - 1200);
        assert_eq!(o.key, None);
    }

    #[tokio::test]
    async fn uses_the_saved_key_and_each_service_s_address() {
        let keys = MemoryKeys::default();
        keys.set("summary:openai", "test-key-not-real").unwrap();
        keys.set("summary:claude", "test-key-not-real").unwrap();
        let a = ai(keys);
        let Connection::OpenAi(o) = a.connect(&choice("openai", "gpt-test", true)).await.unwrap() else {
            panic!()
        };
        assert_eq!(o.base, "https://api.openai.com/v1");
        assert!(o.completion_tokens_field);
        assert_eq!(o.key.as_deref(), Some("test-key-not-real"));
        let Connection::Claude(c) = a.connect(&choice("claude", "", true)).await.unwrap() else {
            panic!()
        };
        assert_eq!(c.model, "claude-sonnet-5-6");
    }

    /// A choice of a model in the Ollama at `address`
    fn in_ollama(address: &str, model: &str, cloud: bool) -> AiChoice {
        AiChoice {
            ollama_endpoint: Some(address.into()),
            ..choice("ollama", model, cloud)
        }
    }

    #[tokio::test]
    async fn an_ollama_model_named_for_its_cloud_needs_cloud_services() {
        let server = MockServer::start(vec![Reply::json(404, r#"{"error":"not found"}"#)]).await;
        let a = ai(MemoryKeys::default());
        for name in ["gemma4:cloud", "gpt-oss:120b-cloud", " Garden/Tiny:Cloud "] {
            let e = a.connect(&in_ollama(server.address(), name, false)).await.err().expect(name);
            assert!(matches!(&e, AiError::CloudOff(who) if who.contains(name.trim())), "{e}");
            assert!(e.to_string().contains("runs on a company's servers"), "{e}");
            assert!(a.connect(&in_ollama(server.address(), name, true)).await.is_ok(), "{name} with cloud services on");

            // The same model through Ollama's OpenAI address, set up as a server of one's own
            let mut c = choice("custom-openai", "", false);
            c.custom = Some(CustomServer { endpoint: format!("{}/v1", server.address()), model: name.into(), ..Default::default() });
            assert!(matches!(a.connect(&c).await.err().expect(name), AiError::CloudOff(_)));
        }
        // Ordinary names, also when Ollama cannot say more about them
        for name in ["llama3.2", "cloud", "cloudy:7b", "garden/cloud-notes:latest", "garden:7b-cloudy", "localhost:5000/x-cloud"] {
            assert!(a.connect(&in_ollama(server.address(), name, false)).await.is_ok(), "{name}");
        }
    }

    #[tokio::test]
    async fn an_ollama_model_that_only_passes_on_to_its_cloud_is_found_out() {
        let shown = r#"{"remote_host":"https://ollama.com:443","remote_model":"gpt-oss:120b","details":{}}"#;
        let server = MockServer::start(vec![Reply::json(200, shown)]).await;
        let a = ai(MemoryKeys::default());
        let e = a.connect(&in_ollama(server.address(), "my-notes-helper", false)).await.err().unwrap();
        assert!(matches!(e, AiError::CloudOff(_)), "{e}");
        let sent = server.requests().await;
        assert_eq!((sent.len(), sent[0].path.as_str(), sent[0].body.as_str()), (1, "/api/show", r#"{"model":"my-notes-helper"}"#));

        // A model that is here says so, and an Ollama that is closed proves nothing
        let here = MockServer::start(vec![Reply::json(200, r#"{"details":{"family":"llama"},"remote_host":""}"#)]).await;
        assert!(a.connect(&in_ollama(here.address(), "llama3.2", false)).await.is_ok());
        assert!(a.connect(&in_ollama("http://127.0.0.1:9", "llama3.2", false)).await.is_ok());
    }

    #[tokio::test]
    async fn settings_never_say_a_cloud_model_runs_here() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::data_dir::DATABASE_FILE);
        crate::sample::create(&path).await.unwrap();
        let library = Library::open(&path).await.unwrap();
        let a = ai(MemoryKeys::default());
        let server = MockServer::start(vec![Reply::json(404, "{}")]).await;
        library.save_ai_choice("ollama", "gemma4:cloud", Some(server.address()), None).await.unwrap();
        assert!(view(&library, &a).await.unwrap().model_in_cloud);
        library.save_ai_choice("ollama", "llama3.2", Some(server.address()), None).await.unwrap();
        assert!(!view(&library, &a).await.unwrap().model_in_cloud);
        library.close().await;
    }

    /// The start of an answer that never ends
    fn unfinished() -> Reply {
        let piece = format!("data: {}\n\n", serde_json::json!({"choices":[{"delta":{"content":"## Summary"}}]}));
        Reply::events(200, vec![piece]).then_wait(Duration::from_secs(30))
    }

    fn finished(text: &str) -> Reply {
        let piece = format!("data: {}\n\n", serde_json::json!({"choices":[{"delta":{"content":text}}]}));
        Reply::events(200, vec![piece, "data: [DONE]\n\n".into()])
    }

    async fn sample_library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::data_dir::DATABASE_FILE);
        crate::sample::create(&path).await.unwrap();
        let library = Library::open(&path).await.unwrap();
        library.set_allow_cloud(true).await.unwrap();
        (dir, library)
    }

    /// Writes the pond meeting's summary with `connection`, and calls `meanwhile` once it streams
    async fn summarise(library: &Library, connection: &Connection, meanwhile: impl std::future::Future<Output = ()>) -> Vec<SummaryEvent> {
        let id = crate::sample::POND_MEETING;
        let meeting = library.meeting(id).await.unwrap().unwrap();
        let started = library.summary_begin(id).await.unwrap();
        let template = templates::get(None, templates::DEFAULT_ID).unwrap();
        let origin = Origin { template_id: templates::DEFAULT_ID.into(), provider: "ollama".into(), model: "m".into(), language: None };
        let events = Mutex::new(Vec::new());
        let streaming = tokio::sync::Notify::new();
        let emit = |e: SummaryEvent| {
            if e.state == "text" {
                streaming.notify_one();
            }
            events.lock().unwrap().push(e);
        };
        let cancel = CancellationToken::new();
        let work = async {
            tokio::join!(super::super::run(library, connection, &meeting, &template, &origin, &started, &cancel, &emit), async {
                streaming.notified().await;
                meanwhile.await;
            });
        };
        tokio::time::timeout(Duration::from_secs(10), work).await.expect("the summary went on");
        events.into_inner().unwrap()
    }

    #[tokio::test]
    async fn turning_cloud_services_off_stops_a_summary_being_written_and_keeps_the_earlier_one() {
        let (_dir, library) = sample_library().await;
        let before = library.meeting(crate::sample::POND_MEETING).await.unwrap().unwrap().summary_markdown;
        assert!(before.is_some());
        let server = MockServer::start(vec![unfinished()]).await;
        let a = ai(MemoryKeys::default());
        let connection = a.connect(&in_ollama(server.address(), "gemma4:cloud", true)).await.unwrap();
        let events = summarise(&library, &connection, async { a.allow_cloud(&library, false).await.unwrap() }).await;
        let last = events.last().unwrap();
        assert_eq!(last.state, "failed");
        let why = last.message.as_deref().unwrap();
        assert!(why.contains("Cloud services were switched off") && why.contains("kept"), "{why}");
        let now = library.meeting(crate::sample::POND_MEETING).await.unwrap().unwrap();
        assert_eq!((now.summary_status.as_deref(), now.summary_markdown), (Some("failed"), before));

        // The same connection sends nothing more, for a name, a check or anything else
        let request = Request { system: "s".into(), user: "u".into(), max_tokens: 10 };
        let e = connection.complete(&request, &CancellationToken::new(), &mut |_| {}).await.unwrap_err();
        assert!(e.to_string().contains("switched off"), "{e}");
        assert_eq!(server.requests().await.len(), 1);
        library.close().await;
    }

    #[tokio::test]
    async fn work_that_had_not_sent_anything_yet_sends_nothing_once_cloud_services_are_off() {
        let (_dir, library) = sample_library().await;
        let server = MockServer::start(vec![finished("Benches")]).await;
        let a = ai(MemoryKeys::default());
        let c = in_ollama(server.address(), "gemma4:cloud", true);
        let before = a.connect(&c).await.unwrap();
        a.allow_cloud(&library, false).await.unwrap();
        // One that read the settings just before the switch, too
        let late = a.connect(&c).await.unwrap();
        let request = Request { system: "s".into(), user: "u".into(), max_tokens: 10 };
        for connection in [&before, &late] {
            assert!(connection.complete(&request, &CancellationToken::new(), &mut |_| {}).await.is_err());
        }
        assert!(server.requests().await.is_empty());

        // On again: new work may go, what was stopped stays stopped
        a.allow_cloud(&library, true).await.unwrap();
        assert!(before.complete(&request, &CancellationToken::new(), &mut |_| {}).await.is_err());
        let again = a.connect(&c).await.unwrap();
        assert_eq!(again.complete(&request, &CancellationToken::new(), &mut |_| {}).await.unwrap(), "Benches");
        library.close().await;
    }

    #[tokio::test]
    async fn a_model_on_this_computer_goes_on_when_cloud_services_are_turned_off() {
        let (_dir, library) = sample_library().await;
        let slow = |text: &str| {
            let piece = |t: &str| format!("data: {}\n\n", serde_json::json!({"choices":[{"delta":{"content":t}}]}));
            let mut pieces = vec![piece(text)];
            pieces.extend((0..40).map(|_| piece(" more")));
            pieces.push("data: [DONE]\n\n".into());
            Reply::events(200, pieces)
        };
        // Asked what the model is, then for the summary
        let server = MockServer::start(vec![Reply::json(200, "{}"), slow("## Summary\nBenches.")]).await;
        let a = ai(MemoryKeys::default());
        let connection = a.connect(&in_ollama(server.address(), "llama3.2", true)).await.unwrap();
        let events = summarise(&library, &connection, async { a.allow_cloud(&library, false).await.unwrap() }).await;
        assert!(events.iter().any(|e| e.state == "done"), "{events:?}");
        library.close().await;
    }

    #[tokio::test]
    async fn choosing_another_model_stops_what_a_cloud_one_was_doing() {
        let (_dir, library) = sample_library().await;
        let server = MockServer::start(vec![unfinished()]).await;
        let a = ai(MemoryKeys::default());
        let c = in_ollama(server.address(), "gemma4:cloud", true);
        library.save_ai_choice("ollama", &c.model, c.ollama_endpoint.as_deref(), None).await.unwrap();
        let connection = a.connect(&c).await.unwrap();
        let events = summarise(&library, &connection, async {
            // Saved again as it was: nothing changed, nothing stops
            a.choose(&library, "ollama", "gemma4:cloud", Some(server.address()), None).await.unwrap();
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(connection.may_send());
            a.choose(&library, "builtin-ai", "gemma3:1b", None, None).await.unwrap();
        })
        .await;
        let why = events.last().unwrap().message.clone().unwrap();
        assert!(why.contains("Another model was chosen"), "{why}");
        // Cloud services are still on, so the newly chosen model may be a cloud one
        assert!(a.connect(&c).await.unwrap().may_send());
        library.close().await;
    }

    #[test]
    fn a_custom_server_s_parts_fit_its_window() {
        assert_eq!(custom_chunk_tokens(None, None), 8192 - 2048 - 1200);
        assert_eq!(custom_chunk_tokens(Some(2048), Some(4000)), 512);
    }

    #[test]
    fn a_custom_server_s_finer_settings_are_checked_and_cleared() {
        let mut c = CustomServer::default();
        let form = TuningForm {
            context_size: Some(16_384),
            max_tokens: Some(2_000),
            temperature: Some(0.3),
            top_p: Some(0.9),
        };
        tune(&mut c, &form).unwrap();
        let saved = serde_json::to_value(&c).unwrap();
        assert_eq!((&saved["contextSize"], &saved["maxTokens"]), (&16_384.into(), &2_000.into()));
        for bad in [
            TuningForm { temperature: Some(3.0), ..Default::default() },
            TuningForm { top_p: Some(0.0), ..Default::default() },
            TuningForm { context_size: Some(100), ..Default::default() },
            TuningForm { max_tokens: Some(0), ..Default::default() },
        ] {
            assert!(tune(&mut c, &bad).is_err(), "{bad:?}");
        }
        assert_eq!(c.temperature, Some(0.3), "a refused form changes nothing");
        tune(&mut c, &TuningForm::default()).unwrap();
        assert_eq!((c.context_size, c.max_tokens, c.temperature, c.top_p), (None, None, None, None));
    }

    #[tokio::test]
    async fn a_built_in_model_with_the_wrong_bytes_is_never_run() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("helper");
        std::fs::write(&program, "").unwrap();
        let ai = Ai::new(dir.path().into(), dir.path().into(), Arc::new(MemoryKeys::default()), Arc::new(Helper::new(Some(program))));
        std::fs::create_dir_all(dir.path().join("summary")).unwrap();
        // A larger file than the published one is known to be wrong without reading it
        let file = &super::super::models::find("gemma3:1b").unwrap().files[0];
        let path = dir.path().join("summary").join(&file.name);
        std::fs::File::create(&path).unwrap().set_len(file.bytes + 1).unwrap();
        let e = ai.connect(&choice("builtin-ai", "gemma3:1b", false)).await.err().unwrap();
        assert!(e.to_string().contains("did not match its published checksum"), "{e}");
        assert!(!path.exists(), "set aside");
        std::fs::write(&path, "part of it").unwrap();
        let e = ai.connect(&choice("builtin-ai", "gemma3:1b", false)).await.err().unwrap();
        assert!(e.to_string().contains("not downloaded yet"), "{e}");
    }

    /// The whole path through a real connection: a summary streamed from a local server
    #[tokio::test]
    async fn a_connection_streams_a_summary_from_a_local_server() {
        let piece = |t: &str| format!("data: {}\n\n", serde_json::json!({"choices":[{"delta":{"content":t}}]}));
        let server = MockServer::start(vec![Reply::events(
            200,
            vec![piece("## Summary\n"), piece("Benches."), "data: [DONE]\n\n".into()],
        )])
        .await;
        let mut c = choice("custom-openai", "", false);
        c.custom = Some(CustomServer {
            endpoint: format!("{}/v1", server.address()),
            model: "garden-7b".into(),
            ..Default::default()
        });
        let connection = ai(MemoryKeys::default()).connect(&c).await.unwrap();
        let request = Request {
            system: "s".into(),
            user: "u".into(),
            max_tokens: 10,
        };
        let answer = connection.complete(&request, &CancellationToken::new(), &mut |_| {}).await.unwrap();
        assert_eq!(answer, "## Summary\nBenches.");
    }
}
