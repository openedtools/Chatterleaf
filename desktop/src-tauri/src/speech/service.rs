//! Which service transcribes live recordings: this computer, or Soniox when the person chose it
//! (Settings, Transcription). Only live recordings: imports, transcribing again and recovery
//! always use the model on this computer.

use std::sync::Arc;

use serde::Serialize;

use super::commands::Speech;
use super::soniox;
use crate::library::Library;
use crate::summary::commands::Ai;

/// The choice as Settings shows it
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ServiceView {
    /// "soniox", or none for this computer
    pub chosen: Option<String>,
    pub has_key: bool,
    pub allow_cloud: bool,
}

/// What a recording that starts now uses: the service's key, or why it stays on this computer
/// though the service was chosen
#[derive(Debug, PartialEq)]
pub enum Live {
    Here,
    Soniox { key: String },
    HereBecause(&'static str),
}

const CLOUD_OFF: &str = "Soniox is chosen, but cloud services are off, so this recording is transcribed on this computer. Nothing is sent.";
const NO_KEY: &str =
    "Soniox is chosen, but no key is saved, so this recording is transcribed on this computer. Add the key under Settings, Transcription.";
const KEY_UNREAD: &str =
    "The Soniox key could not be read from the system's credential store, so this recording is transcribed on this computer.";

pub fn decide(chosen: Option<&str>, allowed: bool, key: impl FnOnce() -> Result<Option<String>, String>) -> Live {
    if chosen != Some(soniox::ID) {
        return Live::Here;
    }
    if !allowed {
        return Live::HereBecause(CLOUD_OFF);
    }
    match key() {
        Ok(Some(key)) => Live::Soniox {
            key: key.trim().to_string(),
        },
        Ok(None) => Live::HereBecause(NO_KEY),
        Err(e) => {
            eprintln!("speech: the Soniox key was not read: {e}");
            Live::HereBecause(KEY_UNREAD)
        }
    }
}

fn library<'a>(state: &'a tauri::State<'_, crate::State>) -> Result<&'a Arc<Library>, String> {
    state.0.as_ref().map_err(Clone::clone)
}

async fn view(library: &Library, speech: &Speech, ai: &Ai) -> Result<ServiceView, String> {
    let store = ai.keys.clone();
    let has_key = tokio::task::spawn_blocking(move || store.get(soniox::KEY_ACCOUNT))
        .await
        .map_err(|_| "The credential store did not answer.".to_string())??
        .is_some();
    let choice = library.ai_choice().await.map_err(|e| {
        eprintln!("speech: the cloud switch was not read: {e:#}");
        "The cloud setting could not be read.".to_string()
    })?;
    Ok(ServiceView {
        chosen: speech.settings().live_service,
        has_key,
        allow_cloud: choice.allow_cloud,
    })
}

type Speeches<'a> = tauri::State<'a, Arc<Speech>>;

#[tauri::command]
pub async fn speech_service(
    state: tauri::State<'_, crate::State>,
    speech: Speeches<'_>,
    ai: tauri::State<'_, Arc<Ai>>,
) -> Result<ServiceView, String> {
    view(library(&state)?, &speech, &ai).await
}

/// Chooses who transcribes live recordings: "soniox", or none for this computer
#[tauri::command]
pub async fn speech_service_choose(
    state: tauri::State<'_, crate::State>,
    speech: Speeches<'_>,
    ai: tauri::State<'_, Arc<Ai>>,
    service: Option<String>,
) -> Result<ServiceView, String> {
    let library = library(&state)?;
    if service.is_some() && !view(library, &speech, &ai).await?.allow_cloud {
        return Err("Allow cloud services first, under Settings, Privacy.".into());
    }
    speech.choose_service(service.as_deref())?;
    view(library, &speech, &ai).await
}

/// Saves the Soniox key in the system's credential store; an empty one removes it
#[tauri::command]
pub async fn speech_service_key(
    state: tauri::State<'_, crate::State>,
    speech: Speeches<'_>,
    ai: tauri::State<'_, Arc<Ai>>,
    key: String,
) -> Result<ServiceView, String> {
    let store = ai.keys.clone();
    tokio::task::spawn_blocking(move || match key.trim() {
        "" => store.delete(soniox::KEY_ACCOUNT),
        key => store.set(soniox::KEY_ACCOUNT, key),
    })
    .await
    .map_err(|_| "The key could not be saved.".to_string())??;
    view(library(&state)?, &speech, &ai).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soniox_only_with_the_switch_on_and_a_key_and_otherwise_here_with_the_reason() {
        let unasked = || -> Result<Option<String>, String> { panic!("the key was looked up") };
        assert_eq!(decide(None, true, unasked), Live::Here);
        assert_eq!(decide(Some("another"), true, unasked), Live::Here);
        assert_eq!(decide(Some("soniox"), false, unasked), Live::HereBecause(CLOUD_OFF));
        assert_eq!(decide(Some("soniox"), true, || Ok(None)), Live::HereBecause(NO_KEY));
        assert_eq!(decide(Some("soniox"), true, || Err("locked".into())), Live::HereBecause(KEY_UNREAD));
        assert_eq!(
            decide(Some("soniox"), true, || Ok(Some(" k ".into()))),
            Live::Soniox { key: "k".into() }
        );
    }
}
