//! Sync with the iPhone, iPad and other computers through a shared folder, the "vault"
//! (`intent/private-meeting-recorder/sync-format.md`). One run reads what other devices wrote
//! (`read`), then writes this computer's own meetings, people and folders (`write`).
//!
//! The earlier app keeps the same records in the same library, so either app can run sync and
//! they agree on every byte. Runs happen at launch, when the window comes back, every five
//! minutes, a few seconds after the library changes, and again a minute after a run that could
//! not finish. Nothing is read in while a recording is being made.

pub mod carry;
pub mod db;
pub mod disk;
pub mod files;
pub mod read;
pub mod text;
pub mod write;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use sqlx::SqlitePool;
use tauri::{Emitter, Manager};

use read::{Preview, ReadReport};
use write::WriteReport;

/// A burst of changes (typing notes) is written once, this long after the last
pub const AFTER_CHANGE: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(300);
/// How often the library is checked for changes made by this app or the earlier one
const LOOK_EVERY: Duration = Duration::from_secs(4);

fn db_problem(e: sqlx::Error) -> String {
    eprintln!("vault: library error: {e}");
    "The sync settings could not be read or saved.".to_string()
}

fn marker_at(root: &Path) -> Option<files::Marker> {
    disk::read_text(root, write::MARKER, text::SMALL_LIMIT).and_then(|t| files::Marker::parse(&t).ok())
}

/// One sync of `folder`: read what others wrote (when it is a library this app can read), write
/// this computer's part, and say which device this is
pub async fn sync_folder(pool: &SqlitePool, folder: &str, read_too: bool) -> Result<(Option<ReadReport>, WriteReport), String> {
    sync_folder_with(pool, folder, read_too, &|_| false).await
}

/// The same, leaving out meetings still being recorded or saved
pub async fn sync_folder_with(pool: &SqlitePool, folder: &str, read_too: bool, busy: write::Busy<'_>) -> Result<(Option<ReadReport>, WriteReport), String> {
    let root = disk::open_root(folder)?;
    if !crate::fence::allows(&root) {
        return Err(crate::fence::REFUSED.into());
    }
    let me = db::device_id(pool).await.map_err(db_problem)?;
    let readable = marker_at(&root).is_some_and(|m| m.min_reader <= text::LEVEL);
    let read = if read_too && readable { Some(read::read_vault(pool, &root, &me).await.map_err(db_problem)?) } else { None };
    let written = write::write_vault_with(pool, folder, busy).await?;
    read::announce(&root, &me);
    Ok((read, written))
}

/// What happened last, for Settings
#[derive(Default)]
struct Last {
    read: Option<ReadReport>,
    error: Option<String>,
}

/// The sync worker: one run at a time, asked for by time, focus or change
pub struct Sync {
    run_lock: tokio::sync::Mutex<()>,
    next: Mutex<Option<Instant>>,
    wake: tokio::sync::Notify,
    last: Mutex<Last>,
    /// Folders allowed in a development build: only inside its own data folder
    guard: Option<PathBuf>,
    /// Why another app keeps this one from syncing now (the earlier app open), if it does
    gate: Gate,
    /// Where `sync.lock` is taken for each run
    data_dir: PathBuf,
    /// The person chose to sync although the earlier app's state cannot be told
    anyway: std::sync::atomic::AtomicBool,
}

pub type Gate = Box<dyn Fn() -> crate::earlier_app::Presence + Send + std::marker::Sync>;

pub const EARLIER_APP_OPEN: &str = "Paused while the earlier Chatterleaf app is open, so the two never write the library folder at once. The earlier app syncs meanwhile.";

pub const CANNOT_TELL: &str = "Paused: this app could not tell whether the earlier Chatterleaf app is open";

/// This app's own lock on a run, across its copies (a development and a release build)
pub const RUN_LOCK_FILE: &str = "sync.lock";

pub fn take_run_lock(dir: &Path) -> Option<std::fs::File> {
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(RUN_LOCK_FILE)).ok()?;
    file.try_lock().ok().map(|_| file)
}

impl Sync {
    pub fn new(data_dir: PathBuf, development: bool) -> Sync {
        // The earlier app writes the same files and records and takes no lock for it: this app
        // syncs only while the earlier app is closed
        Sync::with_gate(data_dir, development, Box::new(crate::earlier_app::presence))
    }

    pub fn with_gate(data_dir: PathBuf, development: bool, gate: Gate) -> Sync {
        Sync {
            run_lock: tokio::sync::Mutex::new(()),
            next: Mutex::new(None),
            wake: tokio::sync::Notify::new(),
            last: Mutex::new(Last::default()),
            guard: development.then(|| data_dir.clone()),
            gate,
            data_dir,
            anyway: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Why sync and the Markdown export wait for another app, if they do
    pub fn other_app(&self) -> Option<String> {
        match (self.gate)() {
            crate::earlier_app::Presence::Closed => None,
            crate::earlier_app::Presence::Open => Some(EARLIER_APP_OPEN.to_string()),
            crate::earlier_app::Presence::Unknown(_) if self.anyway.load(std::sync::atomic::Ordering::SeqCst) => None,
            crate::earlier_app::Presence::Unknown(why) => Some(format!("{CANNOT_TELL} ({why}). If it is closed, choose Sync anyway.")),
        }
    }

    /// Whether to offer "Sync anyway": the earlier app's state cannot be told, and the person
    /// has not said yet
    pub fn may_sync_anyway(&self) -> bool {
        matches!((self.gate)(), crate::earlier_app::Presence::Unknown(_)) && !self.anyway.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The person said the earlier app is closed; lasts until this app quits
    pub fn sync_anyway(&self) {
        self.anyway.store(true, std::sync::atomic::Ordering::SeqCst);
        self.soon(Duration::ZERO);
    }

    /// This app's lock on a sync or export run, across its copies
    pub fn take_run_lock(&self) -> Option<std::fs::File> {
        take_run_lock(&self.data_dir)
    }

    /// The folder a development build keeps to, if this is one
    pub fn guard(&self) -> Option<&Path> {
        self.guard.as_deref()
    }

    /// Asks for a run after `delay`; an earlier request stays earlier
    pub fn soon(&self, delay: Duration) {
        let at = Instant::now() + delay;
        let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
        if next.is_none_or(|n| at < n) {
            *next = Some(at);
        }
        drop(next);
        self.wake.notify_one();
    }

    /// Runs once now if sync is on. None when it is off.
    /// Never during a recording: a meeting being recorded or saved is written once, when saved
    pub async fn run(&self, pool: &SqlitePool, recording: &(dyn Fn() -> bool + Send + std::marker::Sync)) -> Result<Option<(Option<ReadReport>, WriteReport)>, String> {
        let _one = self.run_lock.lock().await;
        let result = async {
            let s = db::settings(pool).await.map_err(db_problem)?;
            let Some(folder) = s.folder.filter(|_| s.enabled) else { return Ok(None) };
            self.allowed(&folder)?;
            if let Some(why) = self.other_app() {
                return Err(why);
            }
            if recording() {
                // The change saving makes asks for a run; this is in case it does not
                self.soon(RETRY);
                return Ok(None);
            }
            let Some(_held) = take_run_lock(&self.data_dir) else {
                self.soon(RETRY);
                return Err("Another copy of Chatterleaf is syncing. This one tries again in a minute.".into());
            };
            // A recording started during the run leaves every meeting not yet written for later
            sync_folder_with(pool, &folder, true, &|_| recording()).await.map(Some)
        }
        .await;
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        last.error = result.as_ref().err().cloned();
        if let Ok(Some((Some(read), _))) = &result {
            last.read = Some(read.clone());
        }
        result
    }

    /// A development build syncs only inside its own data folder, never a real library
    fn allowed(&self, folder: &str) -> Result<(), String> {
        let Some(guard) = &self.guard else { return Ok(()) };
        let inside = |p: &Path| dunce::canonicalize(guard).is_ok_and(|g| p.starts_with(g));
        let path = Path::new(folder.trim());
        let real = dunce::canonicalize(path).ok().or_else(|| path.parent().and_then(|p| dunce::canonicalize(p).ok()).map(|p| p.join(path.file_name().unwrap_or_default())));
        if real.as_deref().is_some_and(inside) {
            Ok(())
        } else {
            Err("This is a development build: choose a folder inside its data folder, so a real library is never touched.".into())
        }
    }
}

/// A quick look at whether anything sync writes has changed, in this app or the earlier one
async fn fingerprint(pool: &SqlitePool) -> Option<String> {
    sqlx::query_scalar(
        "SELECT (SELECT COUNT(*) || '|' || IFNULL(MAX(CAST(updated_at AS TEXT)), '') || '|' || IFNULL(SUM(LENGTH(title)), 0) || '|' || IFNULL(SUM(LENGTH(folder_id)), 0) FROM meetings)
           || '/' || (SELECT COUNT(*) || '|' || IFNULL(MAX(CAST(updated_at AS TEXT)), '') FROM folders)
           || '/' || (SELECT COUNT(*) || '|' || IFNULL(MAX(CAST(updated_at AS TEXT)), '') FROM people)
           || '/' || (SELECT COUNT(*) || '|' || IFNULL(MAX(rowid), 0) FROM transcripts)
           || '/' || (SELECT COUNT(*) || '|' || IFNULL(MAX(CAST(updated_at AS TEXT)), '') FROM meeting_user_notes)
           || '/' || (SELECT COUNT(*) || '|' || IFNULL(MAX(CAST(updated_at AS TEXT)), '') FROM summary_processes)
           || '/' || (SELECT COUNT(*) || '|' || IFNULL(SUM(LENGTH(IFNULL(person_id, ''))), 0) FROM meeting_speakers)",
    )
    .fetch_one(pool)
    .await
    .ok()
}

fn recording_now<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> bool {
    app.try_state::<Arc<crate::recording::commands::Recorder>>().is_some_and(|r| r.is_recording())
}

/// Starts the worker: a run at launch, then whenever one is asked for
pub fn start(app: tauri::AppHandle, library: Arc<crate::library::Library>) {
    let sync = app.state::<Arc<Sync>>().inner().clone();
    sync.soon(Duration::from_secs(2));
    // Changes, and the five-minute look for what other devices wrote
    let watcher = sync.clone();
    let lib = library.clone();
    tauri::async_runtime::spawn(async move {
        let mut seen = fingerprint(&lib.pool).await;
        let mut last_look = Instant::now();
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            let now = fingerprint(&lib.pool).await;
            if now != seen {
                seen = now;
                watcher.soon(AFTER_CHANGE);
            }
            if last_look.elapsed() >= EVERY {
                last_look = Instant::now();
                watcher.soon(Duration::ZERO);
            }
        }
    });
    tauri::async_runtime::spawn(async move {
        loop {
            let due = *sync.next.lock().unwrap_or_else(|e| e.into_inner());
            match due {
                None => sync.wake.notified().await,
                Some(at) if at > Instant::now() => {
                    let _ = tokio::time::timeout(at - Instant::now(), sync.wake.notified()).await;
                }
                Some(_) => {
                    *sync.next.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    let Ok(pool) = library.writer().await else {
                        sync.soon(RETRY);
                        continue;
                    };
                    let recording = || recording_now(&app);
                    match sync.run(pool, &recording).await {
                        Ok(Some((read, written))) => {
                            if !written.verified {
                                // A file locked by a cloud drive, or still downloading, is usually free in a minute
                                sync.soon(RETRY);
                            }
                            if let Some(read) = read.filter(|r| !r.changed.is_empty() || r.folders_changed) {
                                eprintln!("vault: read {} new, {} changed, {} removed, {} waiting", read.added, read.updated, read.removed, read.waiting);
                                // Counts only: the window reads its lists again
                                let _ = app.emit("vault-synced", &read);
                            }
                        }
                        Ok(None) => {}
                        Err(e) => {
                            // The messages hold no titles or paths
                            eprintln!("vault: the run did not finish: {e}");
                            sync.soon(RETRY);
                        }
                    }
                    // The Markdown export follows the same changes; it writes only what changed,
                    // never while the earlier app (which exports too) is open or a recording goes
                    if sync.other_app().is_some() || recording_now(&app) {
                        continue;
                    }
                    match crate::markdown::export(&sync, pool, None, false, crate::markdown::Zone::Local).await {
                        Ok(Some(r)) if r.written + r.removed + r.failed > 0 => {
                            eprintln!("markdown: {} written, {} removed, {} failed", r.written, r.removed, r.failed);
                        }
                        Err(e) => eprintln!("markdown: the export did not run: {e}"),
                        _ => {}
                    }
                }
            }
        }
    });
}

/// The window came back: look for what other devices wrote
pub fn on_focus<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(sync) = app.try_state::<Arc<Sync>>() {
        sync.soon(Duration::from_secs(1));
    }
}

// ===== Safety copy before joining a library =====

const BACKUP_PREFIX: &str = "meeting_minutes.before-sync.";
const BACKUP_SUFFIX: &str = ".bak";

/// A whole copy of the library in `backups/` beside it, made before meetings from another
/// library come in. Only the newest such copy is kept.
pub async fn safety_copy(pool: &SqlitePool, library_file: &Path) -> Result<PathBuf, String> {
    let dir = library_file.parent().unwrap_or_else(|| Path::new(".")).join("backups");
    crate::fence::check(&dir).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{:?}", e.kind()))?;
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S%3fZ");
    let target = dir.join(format!("{BACKUP_PREFIX}{stamp}{BACKUP_SUFFIX}"));
    sqlx::query("VACUUM INTO ?").bind(target.to_string_lossy().to_string()).execute(pool).await.map_err(|e| e.to_string())?;
    for old in std::fs::read_dir(&dir).map_err(|e| format!("{:?}", e.kind()))?.flatten() {
        let name = old.file_name().to_string_lossy().to_string();
        if name.starts_with(BACKUP_PREFIX) && name.ends_with(BACKUP_SUFFIX) && old.path() != target {
            let _ = std::fs::remove_file(old.path());
        }
    }
    Ok(target)
}

// ===== What Settings does =====

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub enabled: bool,
    pub folder: Option<String>,
    pub last_run_at: Option<String>,
    pub last_report: Option<WriteReport>,
    /// The folder to offer: Chatterleaf's own in iCloud Drive when the iPhone or iPad keeps its
    /// library there, else one in iCloud Drive, inside the data folder for a development build
    pub suggested_folder: Option<String>,
    /// The library the iPhone or iPad keeps in Chatterleaf's own folder in iCloud Drive, when this
    /// Mac has it and syncs with another folder
    pub icloud_folder: Option<String>,
    pub last_read: Option<ReadReport>,
    pub last_error: Option<String>,
    /// The other devices in the library, by their general names ("iPhone")
    pub devices: Vec<String>,
    /// The folder's path is long enough to warn about
    pub long_path: bool,
    /// The earlier app's state cannot be told: offer "Sync anyway"
    pub may_sync_anyway: bool,
}

fn suggestion(sync: &Sync) -> Option<String> {
    if let Some(guard) = &sync.guard {
        return Some(guard.join("Vault").to_string_lossy().to_string());
    }
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)?;
    suggested_in(&home, cfg!(windows)).map(|p| p.to_string_lossy().to_string())
}

/// Chatterleaf's own folder in iCloud Drive, as a Mac has it. Only the iPhone and iPad app makes
/// it, and starts the library in it ("Sync with iCloud"); macOS keeps it in step.
const APP_FOLDER: &str = "Library/Mobile Documents/iCloud~com~openedtools~notes/Documents";

/// The path is Chatterleaf's own folder in iCloud Drive
fn is_app_folder(path: &Path) -> bool {
    path.ends_with(APP_FOLDER)
}

/// A library is at `root`, or its marker is still on its way
fn has_library(root: &Path) -> bool {
    disk::exists(root, write::MARKER) || disk::exists(root, write::MARKER_STUB)
}

fn suggested_in(home: &Path, windows: bool) -> Option<PathBuf> {
    let drive = home.join(if windows { "iCloudDrive" } else { "Library/Mobile Documents/com~apple~CloudDocs" });
    let shared = drive.is_dir().then(|| drive.join("Chatterleaf"));
    if windows {
        return shared;
    }
    let own = home.join(APP_FOLDER);
    if has_library(&own) {
        return Some(own);
    }
    // Meetings there and no marker yet: the iPhone's library is still arriving
    let arriving = !shared.as_deref().is_some_and(has_library) && disk::names(&own, "").iter().any(|n| !n.starts_with('.'));
    if arriving {
        Some(own)
    } else {
        shared
    }
}

/// The iPhone's library in iCloud, when `used` is another folder
fn unused_app_folder(home: &Path, used: Option<&str>) -> Option<PathBuf> {
    let own = home.join(APP_FOLDER);
    let used = used?;
    (has_library(&own) && !db::same_folder(used, &own.to_string_lossy())).then_some(own)
}

fn icloud_folder(sync: &Sync, used: Option<&str>) -> Option<String> {
    if cfg!(windows) || sync.guard.is_some() {
        return None;
    }
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    unused_app_folder(&home, used).map(|p| p.to_string_lossy().to_string())
}

pub async fn status(sync: &Sync, pool: &SqlitePool) -> Result<Status, String> {
    let s = db::settings(pool).await.map_err(db_problem)?;
    let devices = db::devices(pool).await.map_err(db_problem)?.into_iter().map(|(_, name)| name).collect();
    let last = sync.last.lock().unwrap_or_else(|e| e.into_inner());
    Ok(Status {
        last_error: last.error.clone().filter(|_| s.enabled),
        last_read: last.read.clone(),
        enabled: s.enabled,
        long_path: s.folder.as_deref().is_some_and(|f| f.chars().count() > disk::ROOT_WARN),
        icloud_folder: icloud_folder(sync, s.folder.as_deref()),
        folder: s.folder,
        last_run_at: s.last_export_at,
        last_report: s.last_report.and_then(|r| serde_json::from_str(&r).ok()),
        suggested_folder: suggestion(sync),
        may_sync_anyway: s.enabled && sync.may_sync_anyway(),
        devices,
    })
}

/// What turning sync on with this folder would do. Writes nothing.
pub async fn preview(sync: &Sync, pool: &SqlitePool, folder: &str) -> Result<Preview, String> {
    sync.allowed(folder)?;
    let s = db::settings(pool).await.map_err(db_problem)?;
    let leaves_current = s.enabled && s.folder.as_deref().is_some_and(|f| f != folder.trim());
    // A folder not there yet is made when sync is turned on
    if !Path::new(folder.trim()).exists() {
        return Ok(Preview { leaves_current, ..read::preview(pool, Path::new(""), false).await.map_err(db_problem)? });
    }
    let root = disk::open_root(folder)?;
    let found = marker_at(&root).is_some();
    // In Chatterleaf's own folder only the iPhone or iPad starts a library: this one is on its way
    let downloading = !found && (has_library(&root) || is_app_folder(&root));
    Ok(Preview { leaves_current, downloading, ..read::preview(pool, &root, found).await.map_err(db_problem)? })
}

async fn markdown_folder(pool: &SqlitePool) -> Option<PathBuf> {
    let folder: Option<String> = sqlx::query_scalar("SELECT folder FROM markdown_export_settings WHERE id = 1").fetch_optional(pool).await.ok().flatten().flatten();
    folder.and_then(|f| dunce::canonicalize(f).ok())
}

/// Turns sync on for a folder, made if its parent is there. Never shares a folder with the
/// Markdown export. Joining a library that is already there first makes a safety copy.
pub const ASK_FIRST: &str = "That folder is not a Chatterleaf library yet. Choose Start a new library to make one there.";

/// A folder that is not a library yet becomes one only with `start_new`, the person's answer to
/// "Start a new library here?" (sync-format section 5).
pub async fn turn_on(sync: &Sync, pool: &SqlitePool, library_file: &Path, folder: &str, start_new: bool) -> Result<(), String> {
    let folder = folder.trim().to_string();
    sync.allowed(&folder)?;
    let path = Path::new(&folder);
    let markdown = markdown_folder(pool).await;
    let overlaps = |root: &Path| markdown.as_ref().is_some_and(|md| md == root || root.starts_with(md) || md.starts_with(root));
    const OVERLAP: &str = "Choose a folder apart from the Markdown export folder, so Obsidian does not show sync's files.";
    if path.is_absolute() && !path.exists() {
        let parent = path.parent().and_then(|p| dunce::canonicalize(p).ok()).ok_or("That folder could not be found.")?;
        if overlaps(&parent.join(path.file_name().unwrap_or_default())) {
            return Err(OVERLAP.into());
        }
        crate::fence::check(path).map_err(|e| e.to_string())?;
        std::fs::create_dir(path).map_err(|e| format!("The folder could not be made ({:?}).", e.kind()))?;
    }
    let root = disk::open_root(&folder)?;
    if overlaps(&root) {
        return Err(OVERLAP.into());
    }
    let _one = sync.run_lock.lock().await;
    let before = db::settings(pool).await.map_err(db_problem)?.folder;
    let leaves = before.clone().filter(|b| !db::same_folder(b, &folder));
    if leaves.is_some() && (start_new || disk::exists(&root, write::MARKER)) {
        carry::ready(&root).await?;
    }
    if !disk::exists(&root, write::MARKER) {
        if is_app_folder(&root) {
            return Err(write::STILL_DOWNLOADING.into());
        }
        if !start_new {
            return Err(ASK_FIRST.into());
        }
        write::start_library(pool, &root).await?;
    } else if before.as_deref() != Some(folder.as_str()) {
        match marker_at(&root) {
            None => return Err(write::MARKER_UNREADABLE.into()),
            Some(m) if m.min_reader > text::LEVEL => return Err(write::NEWER_LIBRARY.into()),
            Some(_) => {}
        }
        safety_copy(pool, library_file).await.map_err(|e| {
            eprintln!("vault: no safety copy before joining: {e}");
            "Chatterleaf could not make a safety copy of your meetings first, so sync was not turned on. Check that the disk has free space.".to_string()
        })?;
    }
    // Into a new library too: a copy of the old one may be joined from there later
    let carried = match leaves {
        Some(before) => {
            let me = db::device_id(pool).await.map_err(db_problem)?;
            carry::carry_over(pool, disk::open_root(&before).ok().as_deref(), &root, &me).await?
        }
        None => carry::Carried::default(),
    };
    db::turn_on(pool, &folder, &carried).await.map_err(db_problem)?;
    // What went wrong in the folder used until now is no longer so
    sync.last.lock().unwrap_or_else(|e| e.into_inner()).error = None;
    Ok(())
}

/// Stops syncing; every file stays where it is
pub async fn turn_off(pool: &SqlitePool) -> Result<(), String> {
    // No lock: a run in progress notices within a few files and stops
    db::turn_off(pool).await.map_err(db_problem)
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct RemoveReport {
    pub removed: usize,
    /// Files changed in the folder since this computer wrote them: left in place
    pub kept: usize,
}

/// Another device has written in this folder
fn others_in(root: &Path, me: &str) -> bool {
    if disk::names(root, "_devices").iter().any(|n| n.starts_with("dev-") && *n != format!("{me}.json")) {
        return true;
    }
    let by = |rel: &str| disk::read_text(root, rel, text::NOTE_LIMIT).and_then(|t| files::Note::parse(&t).ok()).map(|n| n.updated_by);
    let dirs = std::iter::once(String::new()).chain(disk::folder_dirs(root).into_iter().map(|d| format!("{d}/")));
    dirs.collect::<Vec<_>>()
        .into_iter()
        .any(|dir| disk::names(root, dir.trim_end_matches('/')).iter().filter(|n| n.ends_with(".md")).any(|n| by(&format!("{dir}{n}")).is_some_and(|b| b != me)))
}

/// Removes this computer's files from the folder, after the person confirms: only files it
/// wrote that nobody changed since, then the folders it made once empty. Sync is turned off.
pub async fn remove_files(sync: &Sync, pool: &SqlitePool) -> Result<RemoveReport, String> {
    let _one = sync.run_lock.lock().await;
    let s = db::settings(pool).await.map_err(db_problem)?;
    let Some(folder) = s.folder.clone() else { return Ok(RemoveReport::default()) };
    sync.allowed(&folder)?;
    let root = disk::open_root(&folder)?;
    if !crate::fence::allows(&root) {
        return Err(crate::fence::REFUSED.into());
    }
    let me = s.device_id.clone().unwrap_or_default();
    let mut report = RemoveReport::default();
    let mut dirs: Vec<String> = vec!["_people".into(), "_tmp".into(), "_trash".into()];
    let mut rows = db::pending(pool).await.map_err(db_problem)?;
    let pending_done: Vec<(String, String)> = rows.iter().map(|r| (r.kind.clone(), r.rel_path.clone())).collect();
    let before = db::written(pool).await.map_err(db_problem)?;
    rows.extend(before.iter().cloned());
    let mut left: Vec<db::Written> = Vec::new();
    // What other devices wrote stays readable: folders and deletion marks stay with them
    let others = others_in(&root, &me);
    for row in rows {
        if others && matches!(row.kind.as_str(), "folder" | "tombstone") {
            continue;
        }
        if row.kind == "note" {
            let _ = disk::remove(&root, &format!("_filing/{}.json", row.sync_id));
        }
        let Some(bytes) = disk::read(&root, &row.rel_path) else { continue };
        if text::sha256(&bytes) != row.sha256 {
            report.kept += 1;
        } else if disk::remove(&root, &row.rel_path).is_ok() {
            report.removed += 1;
        } else {
            left.push(row.clone());
        }
        let mut dir = row.rel_path.as_str();
        while let Some((parent, _)) = dir.rsplit_once('/') {
            dirs.push(parent.to_string());
            dir = parent;
        }
    }
    report.kept += left.len();
    if !me.is_empty() {
        let rel = format!("_devices/{me}.json");
        if disk::read(&root, &rel).is_some() && disk::remove(&root, &rel).is_ok() {
            report.removed += 1;
        }
        dirs.push("_devices".into());
        dirs.push("_filing".into());
    }
    let made_here = marker_at(&root).is_some_and(|m| m.created_by == me);
    if made_here && !others && report.kept == 0 && disk::remove(&root, write::MARKER).is_ok() {
        report.removed += 1;
    }
    // Deepest first, so `_trash/<id>` goes before `_trash`
    dirs.sort_by_key(|d| std::cmp::Reverse(d.matches('/').count()));
    dirs.dedup();
    for dir in dirs {
        disk::remove_empty(&root, &dir);
    }
    // A file that could not be removed is still this computer's
    if !db::replace_written(pool, &before, &pending_done, &left).await.map_err(db_problem)? {
        return Err("The library folder changed while files were being removed. Try again in a moment.".into());
    }
    db::turn_off(pool).await.map_err(db_problem)?;
    Ok(report)
}

/// The device a meeting from elsewhere was recorded on, by its general name ("iPhone")
pub async fn recorded_on(pool: &SqlitePool, meeting_id: &str) -> sqlx::Result<Option<String>> {
    sqlx::query_scalar("SELECT COALESCE(d.name, 'another device') FROM meetings m LEFT JOIN vault_devices d ON d.id = m.origin_device WHERE m.id = ? AND m.origin_device IS NOT NULL")
        .bind(meeting_id)
        .fetch_optional(pool)
        .await
}

// ===== Commands =====

pub mod commands {
    use super::*;

    type Lib<'a> = tauri::State<'a, crate::State>;

    async fn pool<'a>(state: &'a Lib<'_>) -> Result<&'a SqlitePool, String> {
        let library = state.0.as_ref().map_err(Clone::clone)?;
        library.writer().await.map_err(|e| {
            eprintln!("vault: the library could not be opened for writing: {e:#}");
            "The library could not be opened for sync.".to_string()
        })
    }

    #[tauri::command]
    pub async fn sync_status(state: Lib<'_>, sync: tauri::State<'_, Arc<Sync>>) -> Result<Status, String> {
        status(&sync, pool(&state).await?).await
    }

    #[tauri::command]
    pub async fn sync_preview(state: Lib<'_>, sync: tauri::State<'_, Arc<Sync>>, folder: String) -> Result<Preview, String> {
        preview(&sync, pool(&state).await?, &folder).await
    }

    #[tauri::command]
    pub async fn sync_turn_on(app: tauri::AppHandle, state: Lib<'_>, sync: tauri::State<'_, Arc<Sync>>, folder: String, start_new: Option<bool>) -> Result<Status, String> {
        let library = state.0.as_ref().map_err(Clone::clone)?;
        let p = pool(&state).await?;
        let used = db::settings(p).await.map_err(db_problem)?;
        if used.enabled && used.folder.is_some_and(|f| !db::same_folder(&f, folder.trim())) {
            // The folder used until now gets the last changes first; if it cannot, the move goes on
            if let Err(e) = sync.run(p, &|| recording_now(&app)).await {
                eprintln!("vault: no last run before changing folders: {e}");
            }
        }
        turn_on(&sync, p, &library.path, &folder, start_new.unwrap_or(false)).await?;
        sync.soon(Duration::ZERO);
        status(&sync, p).await
    }

    #[tauri::command]
    pub async fn sync_turn_off(state: Lib<'_>, sync: tauri::State<'_, Arc<Sync>>) -> Result<Status, String> {
        let p = pool(&state).await?;
        turn_off(p).await?;
        status(&sync, p).await
    }

    #[tauri::command]
    pub async fn sync_now(app: tauri::AppHandle, state: Lib<'_>, sync: tauri::State<'_, Arc<Sync>>) -> Result<Status, String> {
        let p = pool(&state).await?;
        sync.run(p, &|| recording_now(&app)).await?;
        status(&sync, p).await
    }

    /// The person says the earlier app is closed, when this app cannot tell
    #[tauri::command]
    pub async fn sync_anyway(app: tauri::AppHandle, state: Lib<'_>, sync: tauri::State<'_, Arc<Sync>>) -> Result<Status, String> {
        sync.sync_anyway();
        let p = pool(&state).await?;
        sync.run(p, &|| recording_now(&app)).await?;
        status(&sync, p).await
    }

    #[tauri::command]
    pub async fn sync_remove_files(state: Lib<'_>, sync: tauri::State<'_, Arc<Sync>>) -> Result<RemoveReport, String> {
        remove_files(&sync, pool(&state).await?).await
    }

    #[tauri::command]
    pub async fn sync_recorded_on(state: Lib<'_>, meeting_id: String) -> Result<Option<String>, String> {
        let library = state.0.as_ref().map_err(Clone::clone)?;
        recorded_on(&library.pool, &meeting_id).await.map_err(db_problem)
    }

    /// The system's folder chooser
    #[tauri::command]
    pub async fn choose_folder(app: tauri::AppHandle, title: String) -> Result<Option<String>, String> {
        use tauri_plugin_dialog::DialogExt;
        let picked = tokio::task::spawn_blocking(move || app.dialog().file().set_title(title).blocking_pick_folder()).await.map_err(|_| "The folder chooser did not open.".to_string())?;
        Ok(picked.and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().to_string()))
    }
}
