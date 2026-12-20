//! The two speaker models (`speaker-models.json`): the speaker model, needed to detect speakers,
//! and Better detection, an optional download. Both live where the earlier app keeps them
//! (`speaker/` in the models folder), so its downloads are used here, and follow the speech
//! models' rules (plan AE2): pinned to a revision, a size and a SHA-256, downloaded to `.part`
//! with resume, checked before use, a file that fails set aside as `.unverified`, and a lock so two
//! running copies never download one model at once.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

use crate::speech::catalog::ModelSpec;
use crate::speech::commands::DownloadEvent;
use crate::speech::download::{DownloadError, Downloader};
use crate::speech::store::{ModelState, ModelStore};

pub const VOICES: &str = "speaker-voices";
/// Better detection (the earlier app's optional model, which follows who speaks from moment to
/// moment). Pinned so a later step can build it; not offered until then (plan AE6 notes).
pub const TURNS: &str = "speaker-turns";

/// The models Settings and the detection dialog offer
fn offered() -> impl Iterator<Item = &'static ModelSpec> {
    all().iter().filter(|m| m.id != TURNS)
}
/// The event that carries download progress
pub const DOWNLOAD_EVENT: &str = "speaker-model-download";

#[derive(Deserialize)]
struct Catalog {
    models: Vec<ModelSpec>,
}

pub fn all() -> &'static [ModelSpec] {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    &CATALOG
        .get_or_init(|| serde_json::from_str(include_str!("../../speaker-models.json")).expect("speaker-models.json is valid"))
        .models
}

pub fn find(id: &str) -> Option<&'static ModelSpec> {
    all().iter().find(|m| m.id == id)
}

/// One speaker model as Settings and the detection dialog show it
#[derive(Debug, Clone, Serialize)]
pub struct ModelRow {
    pub id: String,
    pub label: String,
    pub note: String,
    pub size: u64,
    #[serde(flatten)]
    pub state: ModelState,
    pub downloading: bool,
}

pub struct SpeakerModels {
    store: ModelStore,
    downloader: Downloader,
    downloads: Mutex<HashMap<String, CancellationToken>>,
}

impl SpeakerModels {
    pub fn new(models_root: PathBuf, downloader: Downloader) -> Self {
        Self {
            store: ModelStore::new(models_root),
            downloader,
            downloads: Mutex::new(HashMap::new()),
        }
    }

    pub fn store(&self) -> &ModelStore {
        &self.store
    }

    pub fn rows(&self) -> Vec<ModelRow> {
        let downloads = self.downloads.lock().unwrap_or_else(|e| e.into_inner());
        offered()
            .map(|m| ModelRow {
                id: m.id.clone(),
                label: m.label.clone(),
                note: m.note.clone(),
                size: m.bytes(),
                state: self.store.state(m),
                downloading: downloads.contains_key(&m.id),
            })
            .collect()
    }

    /// The model's file, checked against its pin, or None when it is not there or fails the
    /// check (a failing file is set aside, so the model shows as needing a download)
    pub fn ready(&self, id: &str) -> Option<PathBuf> {
        let spec = find(id)?;
        self.store.verify(spec).ok()?;
        Some(self.store.path_of(spec, &spec.files[0]))
    }

    pub fn start_download(self: &Arc<Self>, id: &str, emit: impl Fn(DownloadEvent) + Send + Sync + 'static) -> Result<(), String> {
        let spec = offered()
            .find(|m| m.id == id)
            .ok_or_else(|| format!("There is no speaker model called \"{id}\"."))?;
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
            let total = spec.bytes();
            let event = |state, done, message| DownloadEvent {
                model: spec.id.clone(),
                state,
                done,
                total,
                message,
            };
            emit(event("downloading", 0, None));
            let result = this
                .downloader
                .download(&this.store, spec, &cancel, |p| emit(event("downloading", p.done, None)))
                .await;
            this.downloads.lock().unwrap_or_else(|e| e.into_inner()).remove(&spec.id);
            let partial = || match this.store.state(spec) {
                ModelState::Partial { bytes } => bytes,
                _ => 0,
            };
            match result {
                Ok(()) => emit(event("ready", total, None)),
                Err(DownloadError::Cancelled) => emit(event("cancelled", partial(), None)),
                Err(DownloadError::Failed(message)) => {
                    eprintln!("speakers: download of {} failed: {message}", spec.id);
                    emit(event("failed", partial(), Some(message)));
                }
            }
        });
        Ok(())
    }

    pub fn cancel_download(&self, id: &str) {
        if let Some(token) = self.downloads.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
            token.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::catalog::EngineKind;

    #[test]
    fn both_models_are_pinned_and_kept_where_the_earlier_app_keeps_them() {
        assert_eq!(all().len(), 2);
        for m in all() {
            assert_eq!(m.engine, EngineKind::Speaker);
            assert_eq!(m.files.len(), 1);
            let f = &m.files[0];
            assert_eq!(f.sha256.len(), 64);
            assert!(f.sha256.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)));
            assert!(f.url.starts_with("https://") && f.url.ends_with(&format!("/{}", f.name)));
            assert!(
                !f.url.contains("/resolve/main/") && !f.url.contains("/latest/"),
                "{} is not pinned",
                f.url
            );
        }
        let voice = find(VOICES).unwrap();
        assert_eq!(voice.files[0].name, "wespeaker_en_voxceleb_resnet34.onnx");
        assert_eq!(voice.files[0].bytes, 26_534_365);
        let rest = voice.files[0]
            .url
            .strip_prefix("https://huggingface.co/csukuangfj/speaker-embedding-models/resolve/")
            .unwrap();
        assert_eq!(rest.split('/').next().unwrap().len(), 40, "a full commit, not a branch");
        let turns = find(TURNS).unwrap();
        assert_eq!(turns.files[0].name, "nemotron3-diarization-int8.onnx");
        assert!(turns.files[0].url.contains("/releases/download/speaker-model-1/"));
        let store = ModelStore::new("/models");
        assert_eq!(
            store.path_of(voice, &voice.files[0]),
            PathBuf::from("/models/speaker/wespeaker_en_voxceleb_resnet34.onnx")
        );
    }

    #[test]
    fn a_wrong_file_is_never_ready_and_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let models = SpeakerModels::new(dir.path().to_path_buf(), Downloader::default());
        assert!(models.ready(VOICES).is_none());
        let voice = find(VOICES).unwrap();
        let path = models.store().path_of(voice, &voice.files[0]);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, vec![0u8; voice.files[0].bytes as usize]).unwrap();
        assert_eq!(
            models.store().state(voice),
            ModelState::Installed,
            "the right size passes the quick look"
        );
        assert!(models.ready(VOICES).is_none(), "but not the check");
        assert!(!path.exists());
        assert_eq!(models.store().state(voice), ModelState::SetAside);
    }

    #[test]
    fn better_detection_is_not_offered_until_it_is_built() {
        let dir = tempfile::tempdir().unwrap();
        let models = Arc::new(SpeakerModels::new(dir.path().to_path_buf(), Downloader::default()));
        assert_eq!(models.rows().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), [VOICES]);
        assert!(models.start_download(TURNS, |_| {}).is_err());
    }
}
