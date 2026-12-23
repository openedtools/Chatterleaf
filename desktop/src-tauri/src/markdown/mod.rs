//! The Markdown export: one file per meeting in a folder the person chose, for Obsidian or any
//! notes app. Kept in the earlier app's tables (`markdown_export_settings`, `markdown_exports`)
//! so both apps know which files are theirs. A file someone changed is never overwritten unless
//! they ask for it to be replaced; files are written whole and never through a link.

pub mod render;

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use chrono::{Local, Utc};
use serde::Serialize;
use sqlx::SqlitePool;

use render::{Page, Said};

const MOST_CLASHES: u32 = 99;

/// Which clock a file's date and name use: this computer's, or UTC for tests
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Zone {
    Local,
    Utc,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Settings {
    pub enabled: bool,
    pub folder: Option<String>,
    pub confirmed_at: Option<String>,
    pub last_export_at: Option<String>,
}

pub async fn settings(pool: &SqlitePool) -> sqlx::Result<Settings> {
    type Row = (i64, Option<String>, Option<String>, Option<String>);
    let row: Option<Row> =
        sqlx::query_as("SELECT enabled, folder, confirmed_at, last_export_at FROM markdown_export_settings WHERE id = 1").fetch_optional(pool).await?;
    Ok(row.map_or_else(Settings::default, |(enabled, folder, confirmed_at, last_export_at)| Settings { enabled: enabled != 0, folder, confirmed_at, last_export_at }))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Exported {
    pub meeting_id: String,
    pub rel_path: String,
    pub sha256: String,
    pub exported_at: String,
}

type ExportedRow = (String, String, String, String);

fn as_exported((meeting_id, rel_path, sha256, exported_at): ExportedRow) -> Exported {
    Exported { meeting_id, rel_path, sha256, exported_at }
}

async fn exported(pool: &SqlitePool) -> sqlx::Result<Vec<Exported>> {
    let rows: Vec<ExportedRow> = sqlx::query_as("SELECT meeting_id, rel_path, sha256, exported_at FROM markdown_exports ORDER BY rel_path").fetch_all(pool).await?;
    Ok(rows.into_iter().map(as_exported).collect())
}

async fn exported_one(pool: &SqlitePool, id: &str) -> sqlx::Result<Option<Exported>> {
    let row: Option<ExportedRow> = sqlx::query_as("SELECT meeting_id, rel_path, sha256, exported_at FROM markdown_exports WHERE meeting_id = ?").bind(id).fetch_optional(pool).await?;
    Ok(row.map(as_exported))
}

async fn note_written(pool: &SqlitePool, id: &str, rel: &str, sha: &str) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO markdown_exports (meeting_id, rel_path, sha256, exported_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(meeting_id) DO UPDATE SET rel_path = ?2, sha256 = ?3, exported_at = ?4",
    )
    .bind(id)
    .bind(rel)
    .bind(sha)
    .bind(Utc::now().to_rfc3339())
    .execute(pool)
    .await?;
    Ok(())
}

/// What a meeting's file is made from, or None when the meeting is gone
pub async fn page(pool: &SqlitePool, meeting_id: &str, zone: Zone) -> sqlx::Result<Option<Page>> {
    let row: Option<(String, String, String, Option<String>)> =
        sqlx::query_as("SELECT m.id, m.title, CAST(m.created_at AS TEXT), f.name FROM meetings m LEFT JOIN folders f ON f.id = m.folder_id WHERE m.id = ?")
            .bind(meeting_id)
            .fetch_optional(pool)
            .await?;
    let Some((id, title, created, folder)) = row else { return Ok(None) };
    let when = crate::library::parse_time(&created)
        .map(|t| match zone {
            Zone::Local => t.with_timezone(&Local).naive_local(),
            Zone::Utc => t.naive_utc(),
        })
        .unwrap_or_default();
    let notes: Option<String> = sqlx::query_scalar("SELECT body_markdown FROM meeting_user_notes WHERE meeting_id = ?").bind(meeting_id).fetch_optional(pool).await?;
    // The summary as the person last saw it: an edited one's backup holds the original
    let summary: Option<Option<String>> = sqlx::query_scalar("SELECT COALESCE(result_backup, result) FROM summary_processes WHERE meeting_id = ?").bind(meeting_id).fetch_optional(pool).await?;
    let summary = summary
        .flatten()
        .and_then(|r| serde_json::from_str::<serde_json::Value>(&r).ok())
        .and_then(|v| v.get("markdown").and_then(|m| m.as_str()).map(str::to_string));
    type LineRow = (String, Option<f64>, Option<f64>, Option<String>, Option<String>);
    let rows: Vec<LineRow> = sqlx::query_as(
        "SELECT t.transcript, t.audio_start_time, t.audio_end_time, t.speaker, p.name FROM transcripts t
         LEFT JOIN meeting_speakers ms ON ms.meeting_id = t.meeting_id AND ms.speaker_key = t.speaker
         LEFT JOIN people p ON p.id = ms.person_id
         WHERE t.meeting_id = ? ORDER BY COALESCE(t.audio_start_time, 0), t.timestamp, t.id",
    )
    .bind(meeting_id)
    .fetch_all(pool)
    .await?;
    let lines = rows
        .into_iter()
        .map(|(text, start, end, key, person)| {
            let start = start.unwrap_or(0.0);
            Said { start, end: end.unwrap_or(start), speaker: crate::vault::db::speaker_label(key.as_deref(), person.as_deref()), text }
        })
        .collect();
    Ok(Some(Page { id, title, when, folder, notes, summary, lines }))
}

// ===== Files =====

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Written,
    Unchanged,
    ChangedOutside,
    Removed,
    Kept,
    Skipped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Clean,
    Edited,
    Missing,
}

/// A path inside the export folder: a file, or a folder and a file, nothing else
fn place(root: &Path, rel: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = rel.split('/').collect();
    let ok = parts.len() <= 2 && parts.iter().all(|p| !p.is_empty() && *p != "." && *p != ".." && !p.contains('\\') && !p.contains(':'));
    ok.then(|| parts.iter().fold(root.to_path_buf(), |p, c| p.join(c)))
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

fn state(root: &Path, rel: &str, sha: &str) -> State {
    let Some(path) = place(root, rel) else { return State::Missing };
    if path.parent().is_some_and(|p| p != root && is_link(p)) {
        return State::Edited;
    }
    match fs::symlink_metadata(&path) {
        Err(_) => State::Missing,
        Ok(m) if !m.file_type().is_file() => State::Edited,
        Ok(_) => match fs::read(&path) {
            Ok(bytes) if crate::vault::text::sha256(&bytes) == sha => State::Clean,
            _ => State::Edited,
        },
    }
}

fn split(rel: &str) -> (Option<&str>, &str) {
    rel.rsplit_once('/').map_or((None, rel), |(d, n)| (Some(d), n))
}

fn joined(dir: Option<&str>, name: &str) -> String {
    dir.map_or_else(|| name.to_string(), |d| format!("{d}/{name}"))
}

fn same(a: &str, b: &str) -> bool {
    crate::vault::text::folded(a) == crate::vault::text::folded(b)
}

/// The file is already where this meeting's file belongs, with or without a clash number
fn in_place(rel: &str, dir: Option<&str>, stem: &str) -> bool {
    let (rel_dir, name) = split(rel);
    let dirs = match (rel_dir, dir) {
        (None, None) => true,
        (Some(a), Some(b)) => same(a, b),
        _ => false,
    };
    let Some(base) = name.strip_suffix(".md").filter(|_| dirs) else { return false };
    same(base, stem) || base.rsplit_once(" (").is_some_and(|(head, tail)| same(head, stem) && tail.strip_suffix(')').is_some_and(|n| n.parse::<u32>().is_ok()))
}

fn free_name(root: &Path, dir: Option<&str>, stem: &str, claimed: &[String]) -> Option<String> {
    let folder = match dir {
        Some(d) => place(root, d)?,
        None => root.to_path_buf(),
    };
    let there: Vec<String> = fs::read_dir(&folder).map(|rd| rd.flatten().map(|e| crate::vault::text::folded(&e.file_name().to_string_lossy())).collect()).unwrap_or_default();
    (1..=MOST_CLASHES).find_map(|n| {
        let name = render::file_name(stem, n);
        let rel = joined(dir, &name);
        (!claimed.iter().any(|c| same(c, &rel)) && !there.contains(&crate::vault::text::folded(&name))).then_some(rel)
    })
}

fn make_dir(root: &Path, dir: Option<&str>) -> io::Result<PathBuf> {
    crate::fence::check(root)?;
    let Some(dir) = dir else { return Ok(root.to_path_buf()) };
    let path = place(root, dir).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a usable folder name"))?;
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_dir() && !m.file_type().is_symlink() => Ok(path),
        Ok(_) => Err(io::Error::new(io::ErrorKind::AlreadyExists, "something else is in the way of a folder")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir(&path).map(|_| path),
        Err(e) => Err(e),
    }
}

/// Written beside its place as `.<name>.quire-part`, then moved in. A new file never replaces
/// one that appeared meanwhile.
fn write_whole(path: &Path, bytes: &[u8], replace: bool) -> io::Result<()> {
    crate::fence::check(path)?;
    let dir = path.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no folder"))?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("export.md");
    let staging = dir.join(format!(".{name}.quire-part"));
    if let Ok(m) = fs::symlink_metadata(&staging) {
        if !m.file_type().is_file() {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, "the staging name is taken"));
        }
        fs::remove_file(&staging)?;
    }
    let done = (|| {
        let mut f = OpenOptions::new().write(true).create_new(true).open(&staging)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if replace {
            fs::rename(&staging, path)
        } else {
            fs::hard_link(&staging, path)?;
            fs::remove_file(&staging)
        }
    })();
    if done.is_err() {
        let _ = fs::remove_file(&staging);
    }
    done
}

fn remove_ours(root: &Path, rel: &str) -> io::Result<()> {
    crate::fence::check(root)?;
    let Some(path) = place(root, rel) else { return Ok(()) };
    if path.parent().is_some_and(|p| p != root && !fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())) {
        return Ok(());
    }
    match fs::symlink_metadata(&path) {
        Ok(m) if m.file_type().is_file() => fs::remove_file(&path),
        _ => Ok(()),
    }
}

#[derive(Debug)]
pub enum Problem {
    Refused(&'static str),
    Io(io::Error),
    Db(sqlx::Error),
}

impl From<io::Error> for Problem {
    fn from(e: io::Error) -> Self {
        Problem::Io(e)
    }
}
impl From<sqlx::Error> for Problem {
    fn from(e: sqlx::Error) -> Self {
        Problem::Db(e)
    }
}

/// Writes, moves or removes one meeting's file
pub async fn export_one(pool: &SqlitePool, root: &Path, meeting_id: &str, replace: bool, zone: Zone) -> Result<Outcome, Problem> {
    let before = exported_one(pool, meeting_id).await?;
    let Some(page) = page(pool, meeting_id, zone).await? else {
        // Deleted: its file goes too, unless someone changed it
        let Some(before) = before else { return Ok(Outcome::Skipped) };
        let outcome = match state(root, &before.rel_path, &before.sha256) {
            State::Clean => {
                remove_ours(root, &before.rel_path)?;
                Outcome::Removed
            }
            State::Edited => Outcome::Kept,
            State::Missing => Outcome::Removed,
        };
        sqlx::query("DELETE FROM markdown_exports WHERE meeting_id = ?").bind(meeting_id).execute(pool).await?;
        return Ok(outcome);
    };
    if before.is_none() && page.is_empty() {
        return Ok(Outcome::Skipped);
    }
    let bytes = render::render(&page).into_bytes();
    let sha = crate::vault::text::sha256(&bytes);
    let dir = render::folder_dir(&page);
    let stem = render::stem(&page);
    let current = match &before {
        Some(b) => {
            let now = state(root, &b.rel_path, &b.sha256);
            if now != State::Clean && !replace {
                return Ok(Outcome::ChangedOutside);
            }
            Some((b.rel_path.clone(), now))
        }
        None => None,
    };
    if let Some((rel, now)) = &current {
        if in_place(rel, dir.as_deref(), &stem) && place(root, rel).is_some() {
            if *now == State::Clean && before.as_ref().is_some_and(|b| b.sha256 == sha) {
                return Ok(Outcome::Unchanged);
            }
            let path = make_dir(root, split(rel).0)?.join(split(rel).1);
            if is_link(&path) {
                return Err(Problem::Refused("A link is in the way of a file."));
            }
            write_whole(&path, &bytes, path.exists())?;
            note_written(pool, &page.id, rel, &sha).await?;
            return Ok(Outcome::Written);
        }
    }
    let claimed: Vec<String> = exported(pool).await?.into_iter().filter(|r| r.meeting_id != page.id).map(|r| r.rel_path).collect();
    make_dir(root, dir.as_deref())?;
    let target = free_name(root, dir.as_deref(), &stem, &claimed).ok_or(Problem::Refused("Too many files with the same name."))?;
    let path = place(root, &target).ok_or(Problem::Refused("That file name cannot be used."))?;
    write_whole(&path, &bytes, false)?;
    note_written(pool, &page.id, &target, &sha).await?;
    if let Some((old, _)) = current {
        if !same(&old, &target) {
            remove_ours(root, &old)?;
        }
    }
    Ok(Outcome::Written)
}

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Report {
    pub written: usize,
    pub unchanged: usize,
    pub changed_outside: usize,
    pub removed: usize,
    pub failed: usize,
}

static RUN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Every meeting, and every meeting that has a file (deleted ones lose theirs)
async fn every_meeting(pool: &SqlitePool) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT id FROM meetings UNION SELECT meeting_id FROM markdown_exports ORDER BY 1").fetch_all(pool).await
}

/// Exports the given meetings (all when None) if the export is on. Stops if it is turned off.
pub async fn run(pool: &SqlitePool, ids: Option<&[String]>, replace: bool, zone: Zone) -> Result<Option<Report>, String> {
    let _one = RUN.lock().await;
    let s = settings(pool).await.map_err(problem)?;
    let Some(folder) = s.folder.filter(|_| s.enabled) else { return Ok(None) };
    let root = crate::vault::disk::open_root(&folder)?;
    if !crate::fence::allows(&root) {
        return Err(crate::fence::REFUSED.into());
    }
    let ids = match ids {
        Some(ids) => ids.to_vec(),
        None => every_meeting(pool).await.map_err(problem)?,
    };
    let mut report = Report::default();
    for id in &ids {
        if !settings(pool).await.is_ok_and(|now| now.enabled && now.folder.as_deref() == Some(folder.as_str())) {
            break;
        }
        match export_one(pool, &root, id, replace, zone).await {
            Ok(Outcome::Written) => report.written += 1,
            Ok(Outcome::Unchanged | Outcome::Skipped) => report.unchanged += 1,
            Ok(Outcome::ChangedOutside | Outcome::Kept) => report.changed_outside += 1,
            Ok(Outcome::Removed) => report.removed += 1,
            Err(e) => {
                report.failed += 1;
                let why = match e {
                    Problem::Io(e) => format!("file error ({:?})", e.kind()),
                    Problem::Db(_) => "library error".to_string(),
                    Problem::Refused(r) => r.to_string(),
                };
                eprintln!("markdown: one meeting was not exported: {why}");
            }
        }
    }
    if report.written + report.removed > 0 {
        let _ = sqlx::query("UPDATE markdown_export_settings SET last_export_at = ? WHERE id = 1").bind(Utc::now().to_rfc3339()).execute(pool).await;
    }
    Ok(Some(report))
}

fn problem(e: sqlx::Error) -> String {
    eprintln!("markdown: library error: {e}");
    "The export settings could not be read or saved.".to_string()
}

// ===== Settings =====

#[derive(Debug, Clone, Serialize)]
pub struct ChangedFile {
    pub meeting_id: String,
    pub title: String,
    pub path: String,
    /// "edited" or "missing"
    pub state: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub enabled: bool,
    pub folder: Option<String>,
    pub last_export_at: Option<String>,
    pub exported: usize,
    pub changed: Vec<ChangedFile>,
}

pub async fn status(pool: &SqlitePool) -> Result<Status, String> {
    let s = settings(pool).await.map_err(problem)?;
    let rows = exported(pool).await.map_err(problem)?;
    let mut changed = Vec::new();
    if let Some(root) = s.folder.as_deref().and_then(|f| crate::vault::disk::open_root(f).ok()) {
        for row in &rows {
            let word = match state(&root, &row.rel_path, &row.sha256) {
                State::Clean => continue,
                State::Edited => "edited",
                State::Missing => "missing",
            };
            let title: Option<String> = sqlx::query_scalar("SELECT title FROM meetings WHERE id = ?").bind(&row.meeting_id).fetch_optional(pool).await.map_err(problem)?;
            if let Some(title) = title {
                changed.push(ChangedFile { meeting_id: row.meeting_id.clone(), title, path: row.rel_path.clone(), state: word.into() });
            }
        }
    }
    Ok(Status { enabled: s.enabled, folder: s.folder, last_export_at: s.last_export_at, exported: rows.len(), changed })
}

/// Turns the export on for a folder, never one that overlaps the sync folder. Another folder
/// starts with no record of files.
pub async fn turn_on(pool: &SqlitePool, folder: &str, guard: Option<&Path>) -> Result<(), String> {
    let root = crate::vault::disk::open_root(folder)?;
    if let Some(guard) = guard {
        if !dunce::canonicalize(guard).is_ok_and(|g| root.starts_with(g)) {
            return Err("This is a development build: choose a folder inside its data folder.".into());
        }
    }
    let vault = crate::vault::db::settings(pool).await.map_err(problem)?.folder;
    if vault.and_then(|v| dunce::canonicalize(v).ok()).is_some_and(|v| v == root || root.starts_with(&v) || v.starts_with(&root)) {
        return Err("Choose a folder apart from the sync folder, so Obsidian does not show sync's files.".into());
    }
    let folder = root.to_string_lossy().to_string();
    let mut tx = pool.begin().await.map_err(problem)?;
    let before: Option<Option<String>> = sqlx::query_scalar("SELECT folder FROM markdown_export_settings WHERE id = 1").fetch_optional(&mut *tx).await.map_err(problem)?;
    if before.flatten().as_deref() != Some(folder.as_str()) {
        sqlx::query("DELETE FROM markdown_exports").execute(&mut *tx).await.map_err(problem)?;
    }
    sqlx::query(
        "INSERT INTO markdown_export_settings (id, enabled, folder, confirmed_at) VALUES (1, 1, ?1, ?2)
         ON CONFLICT(id) DO UPDATE SET enabled = 1, folder = ?1, confirmed_at = ?2",
    )
    .bind(&folder)
    .bind(Utc::now().to_rfc3339())
    .execute(&mut *tx)
    .await
    .map_err(problem)?;
    tx.commit().await.map_err(problem)
}

pub async fn turn_off(pool: &SqlitePool) -> Result<(), String> {
    let _one = RUN.lock().await;
    sqlx::query("UPDATE markdown_export_settings SET enabled = 0 WHERE id = 1").execute(pool).await.map_err(problem)?;
    Ok(())
}

/// The earlier app exports to the same folder: never both at once
fn not_with_the_earlier_app(sync: &crate::vault::Sync) -> Result<(), String> {
    sync.other_app().map_or(Ok(()), |why| Err(why.replace("syncs", "exports").replace("library folder", "Markdown folder").replace("Sync anyway", "Sync anyway under Sync")))
}

/// A run of the export, never beside the earlier app's, and under the same lock as sync runs so
/// that two copies of this app (a development and a release build) never export at once
pub async fn export(sync: &crate::vault::Sync, pool: &SqlitePool, ids: Option<&[String]>, replace: bool, zone: Zone) -> Result<Option<Report>, String> {
    not_with_the_earlier_app(sync)?;
    let Some(_held) = sync.take_run_lock() else {
        return Err("Another copy of Chatterleaf is syncing or exporting. Try again in a moment.".into());
    };
    run(pool, ids, replace, zone).await
}

/// Turns the export on and writes every file, after checking for the earlier app first, so
/// nothing is saved while it is open
pub async fn turn_on_and_export(sync: &crate::vault::Sync, pool: &SqlitePool, folder: &str) -> Result<Report, String> {
    not_with_the_earlier_app(sync)?;
    turn_on(pool, folder, sync.guard()).await?;
    Ok(export(sync, pool, None, false, Zone::Local).await?.unwrap_or_default())
}

/// Where a folder's meetings are written, for showing it: only a real folder inside the export
pub async fn folder_on_disk(pool: &SqlitePool, folder_id: &str) -> Result<PathBuf, String> {
    let chosen = settings(pool).await.map_err(problem)?;
    let root = chosen.folder.filter(|_| chosen.enabled).map(PathBuf::from).ok_or("The Markdown export is off.")?;
    let name: Option<String> = sqlx::query_scalar("SELECT name FROM folders WHERE id = ?").bind(folder_id).fetch_optional(pool).await.map_err(problem)?;
    let name = name.ok_or("That folder is no longer in the library.")?;
    if !root.is_dir() {
        return Err("The Markdown export's folder is not there now. Is its disk connected?".into());
    }
    place(&root, &render::clean_name(&name, "Folder"))
        .filter(|p| !is_link(p) && p.is_dir())
        .ok_or_else(|| "Nothing in this folder has been exported yet.".to_string())
}

pub mod commands {
    use super::*;
    use std::sync::Arc;

    type Lib<'a> = tauri::State<'a, crate::State>;

    async fn pool<'a>(state: &'a Lib<'_>) -> Result<&'a SqlitePool, String> {
        let library = state.0.as_ref().map_err(Clone::clone)?;
        library.writer().await.map_err(|e| {
            eprintln!("markdown: the library could not be opened for writing: {e:#}");
            "The library could not be opened for the export.".to_string()
        })
    }

    #[tauri::command]
    pub async fn markdown_status(state: Lib<'_>) -> Result<Status, String> {
        status(pool(&state).await?).await
    }

    /// Whether the export is on, without looking at its files (`markdown_status` reads them all)
    #[tauri::command]
    pub async fn markdown_on(state: Lib<'_>) -> Result<bool, String> {
        settings(pool(&state).await?).await.map(|s| s.enabled && s.folder.is_some()).map_err(problem)
    }

    /// Shows a folder's files in Finder or Explorer (parity, Folders)
    #[tauri::command]
    pub async fn markdown_show_folder(state: Lib<'_>, folder_id: String) -> Result<(), String> {
        let path = folder_on_disk(pool(&state).await?, &folder_id).await?;
        #[cfg(target_os = "macos")]
        let mut command = std::process::Command::new("/usr/bin/open");
        // net: none; shows a local folder the person asked to see
        #[cfg(target_os = "windows")]
        let mut command = std::process::Command::new("explorer");
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let mut command = std::process::Command::new("xdg-open");
        command.arg(&path).spawn().map(|_| ()).map_err(|e| {
            eprintln!("markdown: a folder was not shown: {e}");
            "The folder could not be shown.".to_string()
        })
    }

    #[tauri::command]
    pub async fn markdown_turn_on(state: Lib<'_>, sync: tauri::State<'_, Arc<crate::vault::Sync>>, folder: String) -> Result<Report, String> {
        turn_on_and_export(&sync, pool(&state).await?, &folder).await
    }

    #[tauri::command]
    pub async fn markdown_turn_off(state: Lib<'_>) -> Result<Status, String> {
        let p = pool(&state).await?;
        turn_off(p).await?;
        status(p).await
    }

    #[tauri::command]
    pub async fn markdown_export_all(state: Lib<'_>, sync: tauri::State<'_, Arc<crate::vault::Sync>>) -> Result<Report, String> {
        export(&sync, pool(&state).await?, None, false, Zone::Local).await?.ok_or_else(|| "The Markdown export is off.".to_string())
    }

    /// Writes this app's version over a file that was changed, after the person chose to
    #[tauri::command]
    pub async fn markdown_replace(state: Lib<'_>, sync: tauri::State<'_, Arc<crate::vault::Sync>>, meeting_id: String) -> Result<Status, String> {
        let p = pool(&state).await?;
        let report = export(&sync, p, Some(&[meeting_id]), true, Zone::Local).await?.ok_or_else(|| "The Markdown export is off.".to_string())?;
        if report.failed > 0 {
            return Err("That file could not be replaced.".into());
        }
        status(p).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
    use std::collections::BTreeMap;

    fn earlier() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vault/earlier")
    }

    async fn lab() -> (tempfile::TempDir, SqlitePool, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("meeting_minutes.sqlite");
        crate::sample::create(&file).await.unwrap();
        let pool = SqlitePoolOptions::new().max_connections(1).connect_with(SqliteConnectOptions::new().filename(&file)).await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(fs::read_to_string(earlier().join("setup.sql")).unwrap())).execute(&pool).await.unwrap();
        let root = dunce::canonicalize(dir.path()).unwrap().join("Notes");
        fs::create_dir(&root).unwrap();
        turn_on(&pool, &root.to_string_lossy(), None).await.unwrap();
        (dir, pool, root)
    }

    fn tree(root: &Path) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        for e in fs::read_dir(root).unwrap().flatten() {
            if e.path().is_dir() {
                for (k, v) in tree(&e.path()) {
                    out.insert(format!("{}/{k}", e.file_name().to_string_lossy()), v);
                }
            } else {
                out.insert(e.file_name().to_string_lossy().to_string(), fs::read_to_string(e.path()).unwrap());
            }
        }
        out
    }

    fn sync_with(dir: &Path, presence: crate::earlier_app::Presence) -> crate::vault::Sync {
        crate::vault::Sync::with_gate(dir.to_path_buf(), false, Box::new(move || presence.clone()))
    }

    #[tokio::test]
    async fn a_folder_is_shown_only_where_its_files_are() {
        let (_dir, pool, root) = lab().await;
        let garden = crate::sample::GARDEN;
        assert!(folder_on_disk(&pool, garden).await.unwrap_err().contains("exported yet"));
        run(&pool, None, false, Zone::Utc).await.unwrap();
        assert_eq!(folder_on_disk(&pool, garden).await.unwrap(), root.join("Garden Club"));
        assert!(folder_on_disk(&pool, "gone").await.is_err());
        #[cfg(unix)]
        {
            // A link standing where the folder was could lead anywhere
            fs::rename(root.join("Garden Club"), root.join("Moved")).unwrap();
            std::os::unix::fs::symlink(root.join("Moved"), root.join("Garden Club")).unwrap();
            assert!(folder_on_disk(&pool, garden).await.is_err());
        }
        turn_off(&pool).await.unwrap();
        assert!(folder_on_disk(&pool, garden).await.unwrap_err().contains("off"));
    }

    #[tokio::test]
    async fn turning_on_while_the_earlier_app_is_open_saves_nothing() {
        let (dir, pool, root) = lab().await;
        turn_off(&pool).await.unwrap();
        let sync = sync_with(dir.path(), crate::earlier_app::Presence::Open);
        assert!(turn_on_and_export(&sync, &pool, &root.to_string_lossy()).await.is_err());
        assert!(!status(&pool).await.unwrap().enabled, "the settings were not saved");
        assert!(tree(&root).is_empty());
    }

    #[tokio::test]
    async fn exports_never_overlap_across_copies_of_the_app() {
        let (dir, pool, root) = lab().await;
        let sync = sync_with(dir.path(), crate::earlier_app::Presence::Closed);
        let held = sync.take_run_lock().unwrap();
        assert!(export(&sync, &pool, None, false, Zone::Utc).await.is_err());
        assert!(tree(&root).is_empty(), "nothing written while another run holds the lock");
        drop(held);
        assert!(export(&sync, &pool, None, false, Zone::Utc).await.unwrap().is_some_and(|r| r.written > 0));
    }

    #[tokio::test]
    async fn the_files_are_the_earlier_apps_byte_for_byte() {
        let (_d, pool, root) = lab().await;
        let report = run(&pool, None, false, Zone::Utc).await.unwrap().unwrap();
        assert_eq!(report.failed, 0);
        let want = tree(&earlier().join("markdown"));
        let got = tree(&root);
        assert_eq!(got.keys().collect::<Vec<_>>(), want.keys().collect::<Vec<_>>());
        for (k, v) in &want {
            assert_eq!(&got[k], v, "{k}");
        }
        let again = run(&pool, None, false, Zone::Utc).await.unwrap().unwrap();
        assert_eq!((again.written, again.removed), (0, 0));
        // The same record as the earlier app's, so the earlier app sees every file as its own
        let theirs: Vec<serde_json::Value> = serde_json::from_str(&fs::read_to_string(earlier().join("markdown_exports.json")).unwrap()).unwrap();
        let ours = exported(&pool).await.unwrap();
        assert_eq!(ours.len(), theirs.len());
        for t in theirs {
            assert!(ours.iter().any(|o| o.meeting_id == t["meeting_id"].as_str().unwrap() && o.rel_path == t["rel_path"].as_str().unwrap() && o.sha256 == t["sha256"].as_str().unwrap()), "{t}");
        }
    }

    #[tokio::test]
    async fn a_changed_file_is_kept_until_the_person_replaces_it() {
        let (_d, pool, root) = lab().await;
        run(&pool, None, false, Zone::Utc).await.unwrap();
        let rel = "Garden Club/2026-11-12 1000 Pond committee.md";
        fs::write(root.join(rel), "my own words").unwrap();
        sqlx::query("UPDATE meetings SET title = 'Pond committee, renamed' WHERE id = 'meeting-pond-committee'").execute(&pool).await.unwrap();
        let r = run(&pool, Some(&["meeting-pond-committee".into()]), false, Zone::Utc).await.unwrap().unwrap();
        assert_eq!(r.changed_outside, 1);
        assert_eq!(fs::read_to_string(root.join(rel)).unwrap(), "my own words");
        assert_eq!(status(&pool).await.unwrap().changed.len(), 1);
        let r = run(&pool, Some(&["meeting-pond-committee".into()]), true, Zone::Utc).await.unwrap().unwrap();
        assert_eq!(r.written, 1);
        assert!(root.join("Garden Club/2026-11-12 1000 Pond committee, renamed.md").exists());
        assert!(!root.join(rel).exists());
    }

    #[tokio::test]
    async fn moves_and_deletions_follow_and_clashes_are_numbered() {
        let (_d, pool, root) = lab().await;
        run(&pool, None, false, Zone::Utc).await.unwrap();
        sqlx::query("UPDATE meetings SET folder_id = 'folder-pond-watch' WHERE id = 'meeting-heron'").execute(&pool).await.unwrap();
        sqlx::query("DELETE FROM transcripts WHERE meeting_id = 'meeting-thoughts'; DELETE FROM meeting_user_notes WHERE meeting_id = 'meeting-thoughts'; DELETE FROM meetings WHERE id = 'meeting-thoughts';")
            .execute(&pool)
            .await
            .unwrap();
        fs::write(root.join("Pond Watch/2026-07-19 0845 Lily pad survey (2).md"), "someone else's").unwrap();
        sqlx::query("UPDATE meetings SET title = 'Lily pad survey', created_at = '2026-07-19T08:45:00Z' WHERE id = 'meeting-heron'").execute(&pool).await.unwrap();
        let r = run(&pool, None, false, Zone::Utc).await.unwrap().unwrap();
        assert_eq!(r.removed, 1);
        assert!(root.join("Pond Watch/2026-07-19 0845 Lily pad survey (3).md").exists());
        assert!(!root.join("2026-08-05 1630 Heron sighting follow-up.md").exists());
        assert!(!root.join("2026-11-20 0715 Ideas for the seed table.md").exists());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_in_place_of_a_folder_is_never_followed() {
        let (_d, pool, root) = lab().await;
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), root.join("Garden Club")).unwrap();
        let r = run(&pool, None, false, Zone::Utc).await.unwrap().unwrap();
        assert_eq!(r.failed, 3);
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn the_export_never_shares_the_sync_folder() {
        let (_d, pool, root) = lab().await;
        sqlx::query("INSERT INTO vault_settings (id, enabled, folder) VALUES (1, 1, ?) ON CONFLICT(id) DO UPDATE SET folder = excluded.folder").bind(root.to_string_lossy().to_string()).execute(&pool).await.unwrap();
        assert!(turn_on(&pool, &root.to_string_lossy(), None).await.unwrap_err().contains("sync"));
    }
}
