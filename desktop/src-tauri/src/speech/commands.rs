//! What the window can ask of the speech module: the models and their states, download, cancel,
//! delete, and choosing the model that transcribes. Download progress arrives as
//! `speech-download` events.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::Emitter;
use tokio_util::sync::CancellationToken;

use super::catalog::{self, EngineKind, ModelSpec};
use super::download::{DownloadError, Downloader};
use super::ready::Ready;
use super::settings::SpeechSettings;
use super::store::{ModelState, ModelStore};

/// The event that carries download progress
pub const DOWNLOAD_EVENT: &str = "speech-download";

/// The speech module's state while the app runs
pub struct Speech {
    store: ModelStore,
    settings_path: PathBuf,
    settings: Mutex<SpeechSettings>,
    downloads: Mutex<HashMap<String, CancellationToken>>,
    downloader: Downloader,
    /// The model kept loaded (PL3), and whether to keep one
    ready: Ready,
    keep: AtomicBool,
}

/// One model as the Models page shows it
#[derive(Debug, Clone, Serialize)]
pub struct ModelRow {
    pub id: String,
    pub engine: EngineKind,
    pub label: String,
    pub note: String,
    /// Bytes to download, all files together
    pub size: u64,
    /// Language codes, or none for "about 100"
    pub languages: Option<Vec<String>>,
    #[serde(flatten)]
    pub state: ModelState,
    pub downloading: bool,
    /// The model that transcribes
    pub chosen: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelsView {
    pub engine: EngineKind,
    pub models: Vec<ModelRow>,
    /// Where models are kept
    pub folder: String,
}

/// Download progress for the window
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DownloadEvent {
    pub model: String,
    /// "downloading", "ready", "cancelled" or "failed"
    pub state: &'static str,
    pub done: u64,
    pub total: u64,
    pub message: Option<String>,
}

impl Speech {
    pub fn new(models_root: PathBuf, settings_path: PathBuf, downloader: Downloader) -> Self {
        let settings = SpeechSettings::load(&settings_path);
        Self {
            store: ModelStore::new(models_root),
            settings_path,
            settings: Mutex::new(settings),
            downloads: Mutex::new(HashMap::new()),
            downloader,
            ready: Ready::default(),
            keep: AtomicBool::new(false),
        }
    }

    /// Turns "Keep the speech model ready" on or off, at start and in Settings
    pub fn set_keep_ready(self: &Arc<Self>, on: bool) {
        self.keep.store(on, Ordering::SeqCst);
        self.keep_ready();
    }

    /// Loads the chosen model in the background if it is to be kept, and lets go of any other.
    /// Parakeet only, as in the earlier app. Called whenever the choice or its files change.
    pub fn keep_ready(self: &Arc<Self>) {
        let spec = Some(self.settings().chosen()).filter(|s| {
            self.keep.load(Ordering::SeqCst) && s.engine == EngineKind::Parakeet && self.store.state(s) == ModelState::Installed
        });
        self.ready.want(spec.map(|s| s.id.as_str()));
        let Some(spec) = spec else { return };
        let this = Arc::clone(self);
        let started = std::thread::Builder::new().name("speech-ready".into()).spawn(move || {
            let from = std::time::Instant::now();
            match this.ready.prepare(&spec.id, || super::load(&this.store, spec)) {
                Ok(true) => eprintln!("speech: {} ready after {:.1} s", spec.id, from.elapsed().as_secs_f32()),
                Ok(false) => {}
                Err(e) => eprintln!("speech: {} not made ready: {e:#}", spec.id),
            }
        });
        if let Err(e) = started {
            eprintln!("speech: the model is not made ready ahead: {e}");
        }
    }

    /// A model to transcribe with: the one kept ready, or loaded now. It goes back when dropped.
    pub fn engine(&self, spec: &ModelSpec) -> anyhow::Result<Box<dyn super::Engine>> {
        self.ready.take(&spec.id, || super::load(&self.store, spec))
    }

    /// The kept model, to wait for a load going before the app exits
    pub fn ready(&self) -> &Ready {
        &self.ready
    }

    pub fn store(&self) -> &ModelStore {
        &self.store
    }

    pub fn settings(&self) -> SpeechSettings {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn view(&self) -> ModelsView {
        let settings = self.settings();
        let chosen = settings.chosen();
        let downloads = self.downloads.lock().unwrap_or_else(|e| e.into_inner());
        let models = catalog::catalog()
            .models
            .iter()
            .map(|m| ModelRow {
                id: m.id.clone(),
                engine: m.engine,
                label: m.label.clone(),
                note: m.note.clone(),
                size: m.bytes(),
                languages: m.language_codes(),
                state: self.store.state(m),
                downloading: downloads.contains_key(&m.id),
                chosen: m.id == chosen.id,
            })
            .collect();
        ModelsView {
            engine: settings.engine,
            models,
            folder: self.store.root().display().to_string(),
        }
    }

    /// Parity: the model that is to transcribe is on its way, so nothing can be recorded yet (the
    /// tray says so)
    pub fn waiting_for_model(&self) -> bool {
        let chosen = self.settings().chosen();
        let downloading = self.downloads.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&chosen.id);
        downloading && self.store.state(chosen) != ModelState::Installed
    }

    /// Starts downloading a model in the background. `emit` receives its progress.
    pub fn start_download(self: &Arc<Self>, id: &str, emit: impl Fn(DownloadEvent) + Send + Sync + 'static) -> Result<(), String> {
        let spec = find(id)?;
        let cancel = CancellationToken::new();
        {
            let mut downloads = self.downloads.lock().unwrap_or_else(|e| e.into_inner());
            if downloads.contains_key(id) {
                return Err(format!("{} is already downloading.", spec.label));
            }
            downloads.insert(id.to_string(), cancel.clone());
        }
        let this = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            this.run_download(spec, cancel, emit).await;
            this.keep_ready();
        });
        Ok(())
    }

    async fn run_download(&self, spec: &'static ModelSpec, cancel: CancellationToken, emit: impl Fn(DownloadEvent) + Send + Sync) {
        let total = spec.bytes();
        let event = |state, done, message| DownloadEvent {
            model: spec.id.clone(),
            state,
            done,
            total,
            message,
        };
        emit(event("downloading", 0, None));
        let result = self
            .downloader
            .download(&self.store, spec, &cancel, |p| emit(event("downloading", p.done, None)))
            .await;
        self.downloads.lock().unwrap_or_else(|e| e.into_inner()).remove(&spec.id);
        let partial = || match self.store.state(spec) {
            ModelState::Partial { bytes } => bytes,
            _ => 0,
        };
        match result {
            Ok(()) => emit(event("ready", total, None)),
            Err(DownloadError::Cancelled) => emit(event("cancelled", partial(), None)),
            Err(DownloadError::Failed(message)) => {
                eprintln!("speech: download of {} failed: {message}", spec.id);
                emit(event("failed", partial(), Some(message)));
            }
        }
    }

    /// Stops a download; what arrived is kept, so starting again resumes.
    pub fn cancel_download(&self, id: &str) {
        if let Some(token) = self.downloads.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
            token.cancel();
        }
    }

    /// Deletes a downloaded model (and any partial download).
    pub fn delete(&self, id: &str) -> Result<(), String> {
        let spec = find(id)?;
        // Held across the delete, so no download can start in this window meanwhile
        let downloads = self.downloads.lock().unwrap_or_else(|e| e.into_inner());
        if downloads.contains_key(id) {
            return Err(format!("{} is downloading. Cancel the download first.", spec.label));
        }
        // And none in another window
        let _lock = self
            .store
            .lock(spec)
            .map_err(|_| format!("{} is downloading in another Chatterleaf window.", spec.label))?;
        self.store.delete(spec).map_err(|e| {
            eprintln!("speech: deleting {} failed: {e:#}", spec.id);
            format!("{} could not be deleted.", spec.label)
        })
    }

    /// Chooses the cloud service for live recordings, or none for this computer
    pub fn choose_service(&self, service: Option<&str>) -> Result<(), String> {
        if service.is_some_and(|s| s != super::soniox::ID) {
            return Err("That service is not one this app knows.".into());
        }
        let mut settings = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut changed = settings.clone();
        changed.live_service = service.map(str::to_string);
        changed.save(&self.settings_path).map_err(|e| {
            eprintln!("speech: saving the speech settings failed: {e:#}");
            "The choice could not be saved.".to_string()
        })?;
        *settings = changed;
        Ok(())
    }

    /// Makes a downloaded model the one that transcribes.
    pub fn select(&self, id: &str) -> Result<(), String> {
        let spec = find(id)?;
        if self.store.state(spec) != ModelState::Installed {
            return Err(format!("Download {} before choosing it.", spec.label));
        }
        let mut settings = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        let mut changed = settings.clone();
        changed.select(spec);
        changed.save(&self.settings_path).map_err(|e| {
            eprintln!("speech: saving the speech settings failed: {e:#}");
            "The choice could not be saved.".to_string()
        })?;
        *settings = changed;
        Ok(())
    }
}

fn find(id: &str) -> Result<&'static ModelSpec, String> {
    catalog::find(id).ok_or_else(|| format!("There is no model called \"{id}\"."))
}

type SpeechState<'a> = tauri::State<'a, Arc<Speech>>;

#[tauri::command]
pub fn speech_models(speech: SpeechState<'_>) -> ModelsView {
    speech.view()
}

#[tauri::command]
pub fn speech_download(app: tauri::AppHandle, speech: SpeechState<'_>, model: String) -> Result<(), String> {
    speech.start_download(&model, move |event| {
        let _ = app.emit(DOWNLOAD_EVENT, event);
    })
}

#[tauri::command]
pub fn speech_cancel_download(speech: SpeechState<'_>, model: String) {
    speech.cancel_download(&model);
}

#[tauri::command]
pub fn speech_delete_model(speech: SpeechState<'_>, model: String) -> Result<ModelsView, String> {
    let deleted = speech.delete(&model);
    speech.keep_ready();
    deleted?;
    Ok(speech.view())
}

#[tauri::command]
pub fn speech_select_model(speech: SpeechState<'_>, model: String) -> Result<ModelsView, String> {
    speech.select(&model)?;
    speech.keep_ready();
    Ok(speech.view())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::settings::SETTINGS_FILE;

    fn speech(dir: &std::path::Path) -> Arc<Speech> {
        // Nothing listens there: a download in these tests fails at once, never reaching the network
        let downloader = Downloader::with_urls(|f| format!("http://127.0.0.1:9/{}", f.name));
        Arc::new(Speech::new(dir.join("models"), dir.join(SETTINGS_FILE), downloader))
    }

    fn install(dir: &std::path::Path, id: &str) {
        let spec = catalog::find(id).unwrap();
        let store = ModelStore::new(dir.join("models"));
        for f in &spec.files {
            let path = store.path_of(spec, f);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::File::create(path).unwrap().set_len(f.bytes).unwrap();
        }
    }

    #[test]
    fn the_view_lists_every_model_with_its_state_and_the_choice() {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path(), "base-q5_1");
        let view = speech(dir.path()).view();
        assert_eq!(view.models.len(), catalog::catalog().models.len());
        assert_eq!(view.engine, EngineKind::Parakeet);
        let chosen: Vec<_> = view.models.iter().filter(|m| m.chosen).map(|m| m.id.as_str()).collect();
        assert_eq!(chosen, [catalog::DEFAULT_PARAKEET]);
        let base = view.models.iter().find(|m| m.id == "base-q5_1").unwrap();
        assert_eq!(base.state, ModelState::Installed);
        assert!(base.languages.is_none());
        let json = serde_json::to_value(base).unwrap();
        assert_eq!(json["state"], "installed");
        assert_eq!(json["size"], 59_707_625);
    }

    #[test]
    fn the_tray_waits_only_for_the_model_that_is_to_transcribe() {
        let dir = tempfile::tempdir().unwrap();
        let s = speech(dir.path());
        assert!(!s.waiting_for_model());
        let going = |id: &str| s.downloads.lock().unwrap().insert(id.to_string(), CancellationToken::new());
        going("base-q5_1");
        assert!(!s.waiting_for_model(), "another model");
        going(catalog::DEFAULT_PARAKEET);
        assert!(s.waiting_for_model());
        install(dir.path(), catalog::DEFAULT_PARAKEET);
        assert!(!s.waiting_for_model(), "already here");
    }

    #[test]
    fn the_live_service_is_saved_beside_the_model_and_only_a_known_one() {
        let dir = tempfile::tempdir().unwrap();
        let s = speech(dir.path());
        assert!(s.choose_service(Some("somewhere-else")).is_err());
        s.choose_service(Some("soniox")).unwrap();
        let again = speech(dir.path()).settings();
        assert_eq!(again.live_service.as_deref(), Some("soniox"));
        assert_eq!(again.chosen().id, catalog::DEFAULT_PARAKEET, "the local model stays chosen, to take over");
        s.choose_service(None).unwrap();
        assert_eq!(speech(dir.path()).settings().live_service, None);
    }

    #[test]
    fn only_a_downloaded_model_can_be_chosen_and_the_choice_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let s = speech(dir.path());
        let err = s.select("base-q5_1").unwrap_err();
        assert!(err.contains("Download Whisper base, compressed"), "{err}");
        install(dir.path(), "base-q5_1");
        s.select("base-q5_1").unwrap();
        assert_eq!(s.settings().engine, EngineKind::Whisper);
        assert!(s.select("no-such-model").is_err());
        // A new start reads the saved choice
        assert_eq!(speech(dir.path()).settings().chosen().id, "base-q5_1");
    }

    #[test]
    fn deleting_removes_the_files_and_unknown_models_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        install(dir.path(), catalog::DEFAULT_PARAKEET);
        let s = speech(dir.path());
        s.delete(catalog::DEFAULT_PARAKEET).unwrap();
        assert_eq!(
            s.store().state(catalog::find(catalog::DEFAULT_PARAKEET).unwrap()),
            ModelState::Missing
        );
        assert!(s.delete("no-such-model").is_err());
    }

    #[tokio::test]
    async fn a_model_downloads_once_at_a_time_and_cannot_be_deleted_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let s = speech(dir.path());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        // Hold the download open: the slot is taken before any network work starts
        s.downloads.lock().unwrap().insert("tiny".into(), CancellationToken::new());
        assert!(s.start_download("tiny", |_| {}).unwrap_err().contains("already downloading"));
        assert!(s.delete("tiny").unwrap_err().contains("Cancel the download first"));
        assert!(s.view().models.iter().find(|m| m.id == "tiny").unwrap().downloading);
        s.downloads.lock().unwrap().clear();

        // A real start against a closed port fails and frees the slot
        s.start_download("tiny", move |e| {
            let _ = tx.send(e);
        })
        .unwrap();
        let mut last = None;
        while let Some(event) = rx.recv().await {
            let done = event.state != "downloading";
            last = Some(event);
            if done {
                break;
            }
        }
        let last = last.unwrap();
        assert_eq!(last.state, "failed");
        assert!(last.message.is_some());
        assert!(!s.downloads.lock().unwrap().contains_key("tiny"));
    }
}
