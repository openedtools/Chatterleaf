//! Downloading the built-in summary models (`summary-models.json`). They are kept where the
//! earlier app keeps them (`summary/` in the models folder), so its downloads are found, and
//! follow the speech models' rules (plan AE2): pinned to a revision, a size and a SHA-256,
//! downloaded to `.part` with resume, checked before use, set aside when the check fails.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use serde::Deserialize;
use tokio_util::sync::CancellationToken;

use crate::speech::catalog::ModelSpec;
use crate::speech::commands::DownloadEvent;
use crate::speech::download::{DownloadError, Downloader};
use crate::speech::store::{CheckProblem, ModelState, ModelStore};

/// The event that carries download progress
pub const DOWNLOAD_EVENT: &str = "summary-model-download";

#[derive(Deserialize)]
struct Catalog {
    models: Vec<ModelSpec>,
}

pub fn all() -> &'static [ModelSpec] {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    &CATALOG
        .get_or_init(|| serde_json::from_str(include_str!("../../summary-models.json")).expect("summary-models.json is valid"))
        .models
}

pub fn find(id: &str) -> Result<&'static ModelSpec, String> {
    all()
        .iter()
        .find(|m| m.id == id.trim())
        .ok_or_else(|| "There is no built-in model with that name.".to_string())
}

pub struct SummaryModels {
    store: ModelStore,
    downloader: Downloader,
    downloads: Mutex<HashMap<String, CancellationToken>>,
}

impl SummaryModels {
    pub fn new(models_root: PathBuf, downloader: Downloader) -> Self {
        Self {
            store: ModelStore::new(models_root),
            downloader,
            downloads: Mutex::new(HashMap::new()),
        }
    }

    pub fn state(&self, spec: &ModelSpec) -> ModelState {
        self.store.state(spec)
    }

    pub fn installed(&self, id: &str) -> bool {
        find(id).is_ok_and(|m| self.store.state(m) == ModelState::Installed)
    }

    pub fn downloading(&self, id: &str) -> bool {
        self.downloads.lock().unwrap_or_else(|e| e.into_inner()).contains_key(id)
    }

    /// The model to use when none was named: the suggested one if it is here, else any that is,
    /// else the suggested one (to download)
    pub fn default_id(&self, suggested: &'static str) -> &'static str {
        if self.installed(suggested) {
            return suggested;
        }
        all()
            .iter()
            .find(|m| self.store.state(m) == ModelState::Installed)
            .map(|m| m.id.as_str())
            .unwrap_or(suggested)
    }

    /// Checks a model's file against its pin before it is used. The first check of a file reads
    /// all of it (some seconds); after that it is remembered until the file changes.
    pub fn check(&self, id: &str) -> Result<(), String> {
        let spec = find(id)?;
        self.store.verify(spec).map_err(|e| match e {
            CheckProblem::NotDownloaded(_) => format!("{} is not downloaded yet. Download it in Settings, Summaries.", spec.label),
            CheckProblem::Mismatch(_) => format!(
                "{} did not match its published checksum, so it is not used. Download it again in Settings, Summaries.",
                spec.label
            ),
        })
    }

    /// Marks a download as going; refused while one is
    pub fn begin(&self, id: &str) -> Result<(&'static ModelSpec, CancellationToken), String> {
        let spec = find(id)?;
        let mut downloads = self.downloads.lock().unwrap_or_else(|e| e.into_inner());
        if downloads.contains_key(&spec.id) {
            return Err(format!("{} is already downloading.", spec.label));
        }
        let cancel = CancellationToken::new();
        downloads.insert(spec.id.clone(), cancel.clone());
        Ok((spec, cancel))
    }

    /// Runs a download marked by `begin`; `progress` hears how it goes, and the last word (ready,
    /// cancelled or failed) is returned
    pub async fn run(
        &self,
        spec: &'static ModelSpec,
        cancel: CancellationToken,
        progress: impl Fn(DownloadEvent) + Send + Sync,
    ) -> DownloadEvent {
        let total = spec.bytes();
        let event = |state, done, message| DownloadEvent {
            model: spec.id.clone(),
            state,
            done,
            total,
            message,
        };
        let result = self
            .downloader
            .download(&self.store, spec, &cancel, |p| progress(event("downloading", p.done, None)))
            .await;
        self.downloads.lock().unwrap_or_else(|e| e.into_inner()).remove(&spec.id);
        let kept = match self.store.state(spec) {
            ModelState::Partial { bytes } => bytes,
            _ => 0,
        };
        match result {
            Ok(()) => event("ready", total, None),
            Err(DownloadError::Cancelled) => event("cancelled", kept, None),
            Err(DownloadError::Failed(message)) => {
                eprintln!("summary: download of {} failed: {message}", spec.id);
                event("failed", kept, Some(message))
            }
        }
    }

    /// Stops a download; what arrived is kept, so starting again resumes
    pub fn cancel(&self, id: &str) {
        if let Some(token) = self.downloads.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
            token.cancel();
        }
    }

    /// Deletes a model and any part of a download
    pub fn delete(&self, id: &str) -> Result<(), String> {
        let spec = find(id)?;
        // Held across the delete, so no download starts meanwhile
        let downloads = self.downloads.lock().unwrap_or_else(|e| e.into_inner());
        if downloads.contains_key(&spec.id) {
            return Err(format!("{} is downloading. Cancel the download first.", spec.label));
        }
        let _lock = self
            .store
            .lock(spec)
            .map_err(|_| format!("{} is downloading in another Chatterleaf window.", spec.label))?;
        self.store.delete(spec).map_err(|e| {
            eprintln!("summary: deleting {} failed: {e:#}", spec.id);
            format!("{} could not be deleted.", spec.label)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::builtin;
    use crate::speech::catalog::EngineKind;

    fn models(dir: &std::path::Path) -> SummaryModels {
        // Nothing listens there: a download in these tests fails at once, never reaching the network
        SummaryModels::new(
            dir.to_path_buf(),
            Downloader::with_urls(|f| format!("http://127.0.0.1:9/{}", f.name)),
        )
    }

    /// A file of the pinned size (holding nothing), made without writing its gigabytes
    fn full_size(dir: &std::path::Path, id: &str) -> PathBuf {
        let spec = find(id).unwrap();
        let path = dir.join("summary").join(&spec.files[0].name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::File::create(&path).unwrap().set_len(spec.files[0].bytes).unwrap();
        path
    }

    #[test]
    fn every_model_is_pinned_and_matches_the_one_the_helper_runs() {
        assert_eq!(all().len(), builtin::MODELS.len());
        for m in all() {
            assert_eq!(m.engine, EngineKind::Summary);
            assert_eq!(m.files.len(), 1);
            let f = &m.files[0];
            assert_eq!(f.sha256.len(), 64);
            assert!(f.sha256.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)));
            let rest = f.url.split_once("/resolve/").expect("a Hugging Face file").1;
            assert!(f.url.starts_with("https://huggingface.co/"));
            assert_eq!(rest.split('/').next().unwrap().len(), 40, "{} is not pinned to a commit", f.url);
            let runs = builtin::model(&m.id).expect("the helper knows it");
            assert_eq!((runs.file, runs.label), (f.name.as_str(), m.label.as_str()));
            assert!(runs.size_mb.abs_diff(f.bytes / (1024 * 1024)) <= 1, "{}", m.id);
        }
    }

    #[test]
    fn a_name_with_a_colon_locks_under_a_name_windows_allows() {
        let dir = tempfile::tempdir().unwrap();
        let models = models(dir.path());
        let _lock = models.store.lock(find("qwen3.5:2b").unwrap()).unwrap();
        assert!(std::fs::read_dir(dir.path())
            .unwrap()
            .all(|f| !f.unwrap().file_name().to_string_lossy().contains(':')));
        assert!(models.delete("qwen3.5:2b").unwrap_err().contains("another Chatterleaf window"));
    }

    #[test]
    fn states_defaults_and_delete() {
        let dir = tempfile::tempdir().unwrap();
        let models = models(dir.path());
        assert_eq!(models.default_id("qwen3.5:4b"), "qwen3.5:4b", "nothing here: the suggested one");
        let path = full_size(dir.path(), "gemma3:1b");
        assert!(models.installed("gemma3:1b") && !models.installed("qwen3.5:2b"));
        assert_eq!(models.default_id("qwen3.5:4b"), "gemma3:1b");
        std::fs::write(dir.path().join("summary/notes.txt"), "not ours").unwrap();
        models.delete("gemma3:1b").unwrap();
        assert!(!path.exists() && dir.path().join("summary/notes.txt").exists());
        assert!(models.delete("nonsense").is_err());
        assert!(models.check("gemma3:1b").unwrap_err().contains("not downloaded yet"));
    }

    #[tokio::test]
    async fn one_download_at_a_time_and_a_failure_says_why() {
        let dir = tempfile::tempdir().unwrap();
        let models = models(dir.path());
        let (spec, cancel) = models.begin("gemma3:1b").unwrap();
        assert!(models.begin("gemma3:1b").err().unwrap().contains("already downloading"));
        assert!(models.delete("gemma3:1b").unwrap_err().contains("Cancel the download first"));
        assert!(models.downloading("gemma3:1b"));
        let last = models.run(spec, cancel, |_| {}).await;
        assert_eq!(last.state, "failed");
        assert!(last.message.unwrap().contains("Could not reach"));
        assert!(!models.downloading("gemma3:1b"));

        // Part of a download stays, to go on from
        std::fs::create_dir_all(dir.path().join("summary")).unwrap();
        std::fs::write(dir.path().join("summary/gemma-3-1b-it-Q8_0.gguf.part"), b"some of it").unwrap();
        let (spec, cancel) = models.begin("gemma3:1b").unwrap();
        models.cancel("gemma3:1b");
        let last = models.run(spec, cancel, |_| {}).await;
        assert_eq!((last.state, last.done), ("cancelled", 10));
    }
}
