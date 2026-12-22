//! Where downloaded models live, and whether each one is there and sound.
//!
//! The layout is the one the earlier desktop app uses, so the models it already downloaded are found
//! and not downloaded again: a Whisper model is one file at the top of the models folder
//! (`ggml-small-q5_1.bin`), a Parakeet model is a folder of files under `parakeet/<id>/`. A file that
//! fails its check is set aside under the name `<file>.unverified`, as the earlier app does too.
//!
//! A file is hashed once; its size and modification time are then remembered in
//! `.chatterleaf-verified.json`, so later checks are instant until the file changes.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use anyhow::{anyhow, Context, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};

use super::catalog::{EngineKind, ModelFile, ModelSpec};

const RECORD_FILE: &str = ".chatterleaf-verified.json";
/// What a download in progress is called until it is complete and checked
pub const PART_SUFFIX: &str = ".part";
/// What a file that failed its check is renamed to (the earlier app's name for it)
pub const SET_ASIDE_SUFFIX: &str = ".unverified";

/// Serialises updates of the record file within this process
static RECORD_LOCK: Mutex<()> = Mutex::new(());

/// How a model stands on disk
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ModelState {
    /// Every file is there at its pinned size
    Installed,
    /// Some bytes are on disk: a download that can resume
    Partial { bytes: u64 },
    /// A file failed its check and was set aside: it needs downloading again
    SetAside,
    /// Nothing on disk
    Missing,
}

/// Another Chatterleaf (or this one) is downloading or deleting the model
#[derive(Debug, PartialEq, Eq)]
pub struct Busy;

/// Held while a model is downloaded or deleted; released when dropped
pub struct ModelLock {
    _file: std::fs::File,
}

/// Why a model may not be used
#[derive(Debug, PartialEq, Eq)]
pub enum CheckProblem {
    /// A file is missing or not at its full size
    NotDownloaded(String),
    /// A file did not match its pinned SHA-256 (it has been set aside)
    Mismatch(String),
}

impl std::fmt::Display for CheckProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CheckProblem::NotDownloaded(file) => write!(f, "{file} is not downloaded"),
            CheckProblem::Mismatch(file) => {
                write!(f, "{file} did not match its check and was set aside; download the model again")
            }
        }
    }
}

impl std::error::Error for CheckProblem {}

/// The models folder
#[derive(Debug, Clone)]
pub struct ModelStore {
    root: PathBuf,
}

impl ModelStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The folder a model's files sit in
    pub fn folder_of(&self, spec: &ModelSpec) -> PathBuf {
        match spec.engine {
            EngineKind::Whisper => self.root.clone(),
            EngineKind::Parakeet => self.root.join("parakeet").join(&spec.id),
            EngineKind::Speaker => self.root.join("speaker"),
            EngineKind::Summary => self.root.join("summary"),
        }
    }

    pub fn path_of(&self, spec: &ModelSpec, file: &ModelFile) -> PathBuf {
        self.folder_of(spec).join(&file.name)
    }

    pub fn part_path(&self, spec: &ModelSpec, file: &ModelFile) -> PathBuf {
        with_suffix(&self.path_of(spec, file), PART_SUFFIX)
    }

    pub fn set_aside_path(&self, spec: &ModelSpec, file: &ModelFile) -> PathBuf {
        with_suffix(&self.path_of(spec, file), SET_ASIDE_SUFFIX)
    }

    /// A lock across every running copy of the app, so two never download or delete the same
    /// model at once. The lock files sit hidden at the top of the models folder and stay there.
    pub fn lock(&self, spec: &ModelSpec) -> std::result::Result<ModelLock, Busy> {
        let _ = std::fs::create_dir_all(&self.root);
        // Summary models' names hold a colon, which Windows does not allow in a file's name
        let path = self.root.join(format!(".{}.chatterleaf-lock", spec.id.replace(':', "-")));
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|_| Busy)?;
        file.try_lock().map_err(|_| Busy)?;
        Ok(ModelLock { _file: file })
    }

    /// How the model stands, from file sizes alone (no hashing)
    pub fn state(&self, spec: &ModelSpec) -> ModelState {
        let mut complete = 0;
        let mut on_disk = 0u64;
        let mut set_aside = false;
        for file in &spec.files {
            let size = file_size(&self.path_of(spec, file));
            match size {
                Some(n) if n == file.bytes => {
                    complete += 1;
                    on_disk += n;
                }
                // Smaller: the earlier app's partial download, which resumes
                Some(n) if n < file.bytes => on_disk += n,
                _ => {}
            }
            on_disk += file_size(&self.part_path(spec, file)).unwrap_or(0).min(file.bytes);
            set_aside |= self.set_aside_path(spec, file).exists();
        }
        if complete == spec.files.len() {
            ModelState::Installed
        } else if set_aside {
            ModelState::SetAside
        } else if on_disk > 0 {
            ModelState::Partial {
                bytes: on_disk.min(spec.bytes()),
            }
        } else {
            ModelState::Missing
        }
    }

    /// Checks every file of a model against its pinned size and SHA-256, hashing only files that
    /// changed since they last passed. A file that does not match is set aside, so it is never
    /// loaded and shows as needing a download.
    pub fn verify(&self, spec: &ModelSpec) -> std::result::Result<(), CheckProblem> {
        for file in &spec.files {
            let path = self.path_of(spec, file);
            match file_size(&path) {
                Some(n) if n == file.bytes => {}
                Some(n) if n > file.bytes => {
                    self.set_aside(spec, file);
                    return Err(CheckProblem::Mismatch(file.name.clone()));
                }
                _ => return Err(CheckProblem::NotDownloaded(file.name.clone())),
            }
            if self.remembered(&path) {
                continue;
            }
            match sha256_of(&path) {
                Ok(hash) if hash == file.sha256 => self.remember(&path),
                Ok(_) => {
                    eprintln!("speech: {} of {} did not match its pinned hash; set aside", file.name, spec.id);
                    self.set_aside(spec, file);
                    return Err(CheckProblem::Mismatch(file.name.clone()));
                }
                Err(e) => {
                    eprintln!("speech: could not read {} of {}: {e:#}", file.name, spec.id);
                    return Err(CheckProblem::NotDownloaded(file.name.clone()));
                }
            }
        }
        Ok(())
    }

    /// Removes a model's files, downloads in progress and set-aside copies. Leaves anything else in
    /// the folder alone.
    pub fn delete(&self, spec: &ModelSpec) -> Result<()> {
        for file in &spec.files {
            for path in [
                self.path_of(spec, file),
                self.part_path(spec, file),
                self.set_aside_path(spec, file),
            ] {
                match std::fs::remove_file(&path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => return Err(anyhow!(e).context(format!("could not delete {}", file.name))),
                }
            }
        }
        if spec.engine == EngineKind::Parakeet {
            // Only when empty: never remove files this app does not know
            let _ = std::fs::remove_dir(self.folder_of(spec));
        }
        Ok(())
    }

    /// Records that a file passed its check, by size and modification time
    pub fn remember(&self, path: &Path) {
        let Some(stamp) = stamp(path) else { return };
        let _guard = RECORD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut record = self.read_record();
        record.insert(self.key(path), stamp);
        if let Ok(text) = serde_json::to_string_pretty(&record) {
            let _ = std::fs::create_dir_all(&self.root);
            let _ = std::fs::write(self.root.join(RECORD_FILE), text);
        }
    }

    fn remembered(&self, path: &Path) -> bool {
        let Some(stamp) = stamp(path) else { return false };
        let _guard = RECORD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        self.read_record().get(&self.key(path)) == Some(&stamp)
    }

    pub fn set_aside(&self, spec: &ModelSpec, file: &ModelFile) {
        let aside = self.set_aside_path(spec, file);
        let _ = std::fs::remove_file(&aside);
        if let Err(e) = std::fs::rename(self.path_of(spec, file), &aside) {
            eprintln!("speech: could not set aside {}: {e}", file.name);
        }
    }

    fn read_record(&self) -> BTreeMap<String, String> {
        std::fs::read_to_string(self.root.join(RECORD_FILE))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn key(&self, path: &Path) -> String {
        let relative = path.strip_prefix(&self.root).unwrap_or(path);
        relative
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    }
}

/// SHA-256 of a file as lowercase hex
pub fn sha256_of(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

pub fn file_size(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| m.len())
}

/// What identifies a file's content without reading it: size, modification time, and the file's
/// identity (inode and change time on Mac and Linux, creation time on Windows), so a same-size
/// file put in its place with the same modification time is hashed again.
fn stamp(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!("{}:{}:{}", meta.len(), modified.as_nanos(), identity(&meta)))
}

#[cfg(unix)]
fn identity(meta: &std::fs::Metadata) -> String {
    use std::os::unix::fs::MetadataExt;
    format!("{}.{}.{}.{}", meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
}

#[cfg(windows)]
fn identity(meta: &std::fs::Metadata) -> String {
    use std::os::windows::fs::MetadataExt;
    meta.creation_time().to_string()
}

#[cfg(not(any(unix, windows)))]
fn identity(_meta: &std::fs::Metadata) -> String {
    String::new()
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::speech::catalog::Languages;

    /// A made-up model whose files hold the given bytes
    pub(crate) fn made_up(engine: EngineKind, files: &[(&str, &[u8])]) -> ModelSpec {
        ModelSpec {
            id: "made-up-model".into(),
            engine,
            label: "Made-up model".into(),
            languages: Languages::English,
            note: String::new(),
            files: files
                .iter()
                .map(|(name, data)| ModelFile {
                    name: name.to_string(),
                    bytes: data.len() as u64,
                    sha256: Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect(),
                    url: format!("https://example.invalid/rev/{name}"),
                })
                .collect(),
        }
    }

    fn put(store: &ModelStore, spec: &ModelSpec, name: &str, data: &[u8]) {
        let path = store.folder_of(spec).join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, data).unwrap();
    }

    #[test]
    fn whisper_files_sit_at_the_top_and_parakeet_in_its_own_folder() {
        let store = ModelStore::new("/models");
        let w = made_up(EngineKind::Whisper, &[("ggml-x.bin", b"x")]);
        let p = made_up(EngineKind::Parakeet, &[("vocab.txt", b"x")]);
        assert_eq!(store.path_of(&w, &w.files[0]), Path::new("/models/ggml-x.bin"));
        assert_eq!(
            store.path_of(&p, &p.files[0]),
            Path::new("/models/parakeet/made-up-model/vocab.txt")
        );
        assert_eq!(store.part_path(&w, &w.files[0]), Path::new("/models/ggml-x.bin.part"));
    }

    #[test]
    fn states_follow_the_files_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = made_up(EngineKind::Parakeet, &[("a.onnx", b"alpha"), ("vocab.txt", b"beta")]);
        assert_eq!(store.state(&spec), ModelState::Missing);
        put(&store, &spec, "a.onnx", b"alpha");
        assert_eq!(store.state(&spec), ModelState::Partial { bytes: 5 });
        put(&store, &spec, "vocab.txt.part", b"be");
        assert_eq!(store.state(&spec), ModelState::Partial { bytes: 7 });
        put(&store, &spec, "vocab.txt", b"beta");
        assert_eq!(store.state(&spec), ModelState::Installed);
    }

    #[test]
    fn a_file_matching_its_pin_passes_and_is_remembered() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", b"the right bytes")]);
        put(&store, &spec, "ggml-x.bin", b"the right bytes");
        assert_eq!(store.verify(&spec), Ok(()));
        let path = store.path_of(&spec, &spec.files[0]);
        assert!(store.remembered(&path));
        assert!(std::fs::read_to_string(dir.path().join(RECORD_FILE))
            .unwrap()
            .contains("ggml-x.bin"));
    }

    #[test]
    fn a_file_with_the_right_size_and_the_wrong_hash_is_set_aside() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", b"the right bytes")]);
        put(&store, &spec, "ggml-x.bin", b"the wrong bytes");
        assert_eq!(store.verify(&spec), Err(CheckProblem::Mismatch("ggml-x.bin".into())));
        assert!(!store.path_of(&spec, &spec.files[0]).exists());
        assert!(store.set_aside_path(&spec, &spec.files[0]).exists());
        assert_eq!(store.state(&spec), ModelState::SetAside);
    }

    #[test]
    fn a_changed_file_is_hashed_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", b"the right bytes")]);
        put(&store, &spec, "ggml-x.bin", b"the right bytes");
        store.verify(&spec).unwrap();
        // Same size, new content and time: the remembered pass no longer counts
        std::thread::sleep(std::time::Duration::from_millis(5));
        put(&store, &spec, "ggml-x.bin", b"the wrong bytes");
        assert!(store.verify(&spec).is_err());
    }

    #[test]
    fn a_short_or_missing_file_is_not_downloaded_and_stays_for_resuming() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", b"the right bytes")]);
        assert_eq!(store.verify(&spec), Err(CheckProblem::NotDownloaded("ggml-x.bin".into())));
        put(&store, &spec, "ggml-x.bin", b"the ri");
        assert_eq!(store.verify(&spec), Err(CheckProblem::NotDownloaded("ggml-x.bin".into())));
        assert!(store.path_of(&spec, &spec.files[0]).exists());
    }

    #[test]
    fn delete_removes_only_the_models_own_files() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = made_up(EngineKind::Parakeet, &[("a.onnx", b"alpha"), ("vocab.txt", b"beta")]);
        put(&store, &spec, "a.onnx", b"alpha");
        put(&store, &spec, "vocab.txt.part", b"be");
        put(&store, &spec, "a.onnx.unverified", b"old");
        put(&store, &spec, "notes.txt", b"not ours");
        store.delete(&spec).unwrap();
        assert_eq!(store.state(&spec), ModelState::Missing);
        assert!(store.folder_of(&spec).join("notes.txt").exists());
        std::fs::remove_file(store.folder_of(&spec).join("notes.txt")).unwrap();
        store.delete(&spec).unwrap();
        assert!(!store.folder_of(&spec).exists());
    }

    #[test]
    fn a_same_size_file_swapped_in_with_the_same_time_is_hashed_again() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = made_up(EngineKind::Whisper, &[("ggml-x.bin", b"the right bytes")]);
        put(&store, &spec, "ggml-x.bin", b"the right bytes");
        store.verify(&spec).unwrap();
        let path = store.path_of(&spec, &spec.files[0]);
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        // Another file of the same size, given the same modification time, moved into place
        let other = dir.path().join("other.bin");
        std::fs::write(&other, b"the wrong bytes").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&other)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        std::fs::rename(&other, &path).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), modified);
        assert!(store.verify(&spec).is_err());
    }

    #[test]
    fn only_one_holder_of_a_models_lock_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = made_up(EngineKind::Parakeet, &[("vocab.txt", b"x")]);
        let held = store.lock(&spec).unwrap();
        assert!(store.lock(&spec).is_err());
        drop(held);
        assert!(store.lock(&spec).is_ok());
    }
}
