//! Reads what other devices wrote to the vault into this computer's library (spec F-SYNC-5,
//! `sync-format.md` sections 9, 9a, 9b and 12). A note has one writer, the device that recorded
//! it, so nothing here merges contents: another device's meeting is copied in and is read-only.
//! Titles and folders can be changed anywhere and the latest change wins.
//!
//! Every file is untrusted (section 14): read with limits, checked, and skipped when it does not
//! parse. Nothing is removed because a file is missing, only because a tombstone says so.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use super::export::{read_owned, write_atomic};
use super::format::{self, Folder, Note, Person, Segment};
use super::store;

/// A day: longer times in a file are not a real recording.
const MAX_SECONDS: f64 = 86_400.0;
const MAX_TITLE_CHARS: usize = 500;
const MAX_NAME_CHARS: usize = 80;

/// Counts from one run; never titles, names or paths.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImportReport {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    /// Titles and folders changed here, written for the other devices
    pub filed: usize,
    /// Meetings whose transcript has not arrived yet
    pub waiting: usize,
    /// Files that could not be read or are not valid
    pub skipped: usize,
    /// Meetings whose contents, title or folder changed here, for the Markdown export
    #[serde(skip)]
    pub changed_ids: Vec<String>,
    pub folders_changed: bool,
}

/// `_filing/<note id>.json` (section 9a)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Filing {
    pub quire: i64,
    pub id: String,
    pub title: String,
    pub folder: Option<String>,
    pub updated: String,
    pub updated_by: String,
}

/// `_devices/<device id>.json` (section 9b)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    pub quire: i64,
    pub id: String,
    pub name: String,
    pub platform: String,
}

struct FoundNote {
    note: Note,
    dir: String,
    folder: Option<String>,
    /// Its directory has no readable folder file: still on its way, or the folder was deleted
    folder_unknown: bool,
    sha: String,
}

#[derive(Default)]
struct Snapshot {
    /// The directory of each folder, with what its file says
    folders: Vec<(String, Folder)>,
    notes: HashMap<String, FoundNote>,
    people: Vec<(Person, String)>,
    filing: HashMap<String, Filing>,
    devices: Vec<Device>,
    /// What was deleted, and by which device
    tombstones: HashMap<String, String>,
    skipped: usize,
}

fn is_device(id: &str) -> bool {
    id.strip_prefix("dev-").map_or(false, |h| h.len() == 8 && h.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
}

fn one_line(text: &str, max: usize) -> String {
    crate::database::repositories::people::clean_single_line(text).chars().take(max).collect::<String>().trim().to_string()
}

fn names(root: &Path, dir: &str) -> Vec<String> {
    let path = if dir.is_empty() { root.to_path_buf() } else { root.join(dir) };
    if !fs::symlink_metadata(&path).map_or(false, |m| m.is_dir() && !m.file_type().is_symlink()) {
        return vec![];
    }
    let mut out: Vec<String> = fs::read_dir(path).map(|rd| rd.flatten().filter_map(|e| e.file_name().into_string().ok()).collect()).unwrap_or_default();
    out.sort();
    out
}

fn text(root: &Path, rel: &str, limit: usize) -> Option<String> {
    read_owned(root, rel).filter(|b| b.len() <= limit).and_then(|b| String::from_utf8(b).ok())
}

fn scan(root: &Path) -> Snapshot {
    let mut s = Snapshot::default();
    let mut dirs: Vec<(String, Option<String>, bool)> = vec![(String::new(), None, false)];
    for name in names(root, "") {
        if name.starts_with('_') || name.starts_with('.') || !root.join(&name).is_dir() {
            continue;
        }
        // A folder file that is missing or unreadable says nothing: it may still be on its way
        let folder = text(root, &format!("{name}/_folder.json"), format::MAX_FOLDER_BYTES).and_then(|t| format::parse_folder(&t).ok());
        let id = folder.as_ref().map(|f| f.id.clone());
        if let Some(f) = folder {
            if !s.folders.iter().any(|(_, known)| known.id == f.id) {
                s.folders.push((name.clone(), f));
            }
        }
        let unknown = id.is_none();
        dirs.push((name, id, unknown));
    }
    for (dir, folder, folder_unknown) in dirs {
        for name in names(root, &dir) {
            let Some(id) = name.strip_suffix(".md").filter(|id| format::is_ulid(id)) else { continue };
            let rel = if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
            let Some(t) = text(root, &rel, format::MAX_NOTE_BYTES) else {
                s.skipped += 1;
                continue;
            };
            let Some(note) = format::parse_note(&t).ok().filter(|n| n.id == id && is_device(&n.updated_by)) else {
                s.skipped += 1;
                continue;
            };
            // In two places while its recorder moves it: the newer copy counts
            let newer = s.notes.get(id).map_or(true, |known| (note.rev, &note.updated) > (known.note.rev, &known.note.updated));
            if newer {
                s.notes.insert(id.to_string(), FoundNote { note, dir: dir.clone(), folder: folder.clone(), folder_unknown, sha: format::sha256_hex(t.as_bytes()) });
            }
        }
    }
    for name in names(root, "_people") {
        let Some(id) = name.strip_suffix(".md").filter(|id| format::is_ulid(id)) else { continue };
        match text(root, &format!("_people/{name}"), format::MAX_PERSON_BYTES).and_then(|t| format::parse_person(&t).ok().map(|p| (p, format::sha256_hex(t.as_bytes())))) {
            Some((p, sha)) if p.id == id => s.people.push((p, sha)),
            _ => s.skipped += 1,
        }
    }
    for name in names(root, "_filing") {
        let Some(id) = name.strip_suffix(".json").filter(|id| format::is_ulid(id)) else { continue };
        match text(root, &format!("_filing/{name}"), format::MAX_FOLDER_BYTES).and_then(|t| serde_json::from_str::<Filing>(&t).ok()) {
            Some(f) if f.id == id && store::stored_time(&f.updated).is_some() && f.folder.as_deref().map_or(true, format::is_ulid) && !one_line(&f.title, MAX_TITLE_CHARS).is_empty() => {
                s.filing.insert(id.to_string(), f);
            }
            _ => s.skipped += 1,
        }
    }
    for name in names(root, "_devices") {
        let Some(id) = name.strip_suffix(".json").filter(|id| is_device(id)) else { continue };
        match text(root, &format!("_devices/{name}"), format::MAX_FOLDER_BYTES).and_then(|t| serde_json::from_str::<Device>(&t).ok()) {
            Some(d) if d.id == id => s.devices.push(d),
            _ => s.skipped += 1,
        }
    }
    for id in names(root, "_trash") {
        if !format::is_ulid(&id) {
            continue;
        }
        let stone = text(root, &format!("_trash/{id}/_deleted.json"), format::MAX_FOLDER_BYTES).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
        if let Some(stone) = stone.filter(|v| v["id"] == id.as_str()) {
            let by = stone["deleted_by"].as_str().unwrap_or_default().to_string();
            s.tombstones.insert(id, by);
        }
    }
    s
}

/// The generated summary and the person's notes in a note's body; text under no heading is notes
/// (the phone's `bodySections`).
fn sections(body: &str) -> (Option<String>, Option<String>) {
    let (mut summary, mut notes, mut in_summary) = (Vec::new(), Vec::new(), false);
    for line in body.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)) {
        match line {
            "## Summary" => in_summary = true,
            "## Notes" => in_summary = false,
            _ if in_summary => summary.push(line),
            _ => notes.push(line),
        }
    }
    let clean = |lines: Vec<&str>| Some(lines.join("\n").trim().to_string()).filter(|t| !t.is_empty());
    (clean(summary), clean(notes))
}

fn segments(root: &Path, found: &FoundNote) -> Option<Vec<Segment>> {
    let Some(t) = &found.note.transcript else { return Some(vec![]) };
    // The name comes from the checked ID and hash, never from the file's own text
    let file = format::sidecar_name(&found.note.id, &t.sha256);
    if file != t.file {
        return None;
    }
    let rel = if found.dir.is_empty() { file } else { format!("{}/{file}", found.dir) };
    let bytes = read_owned(root, &rel)?;
    if format::sha256_hex(&bytes) != t.sha256 {
        return None;
    }
    let (owner, segments) = format::parse_sidecar(&String::from_utf8(bytes).ok()?).ok()?;
    let sane = |n: f64| n.is_finite() && (0.0..=MAX_SECONDS).contains(&n);
    (owner == found.note.id && segments.iter().all(|s| sane(s.start) && sane(s.end))).then_some(segments)
}

#[derive(Clone, PartialEq, Debug)]
struct Base {
    name: String,
    folder: Option<String>,
    changed_at: String,
}

async fn bases(pool: &SqlitePool, kind: &str) -> Result<HashMap<String, Base>, sqlx::Error> {
    let rows: Vec<(String, String, Option<String>, String)> =
        sqlx::query_as("SELECT sync_id, name, folder_sync_id, changed_at FROM vault_base WHERE kind = ?").bind(kind).fetch_all(pool).await?;
    Ok(rows.into_iter().map(|(id, name, folder, changed_at)| (id, Base { name, folder, changed_at })).collect())
}

async fn set_base(pool: &SqlitePool, kind: &str, id: &str, base: &Base) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT OR REPLACE INTO vault_base (kind, sync_id, name, folder_sync_id, changed_at) VALUES (?, ?, ?, ?, ?)")
        .bind(kind).bind(id).bind(&base.name).bind(&base.folder).bind(&base.changed_at).execute(pool).await?;
    Ok(())
}

async fn drop_base(pool: &SqlitePool, kind: &str, id: &str) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM vault_base WHERE kind = ? AND sync_id = ?").bind(kind).bind(id).execute(pool).await?;
    Ok(())
}

fn later(a: &str, b: &str) -> bool {
    store::stored_time(a) > store::stored_time(b)
}

/// The folders both sides have, new ones, renames and deletions.
async fn folders(pool: &SqlitePool, root: &Path, device: &str, s: &Snapshot, report: &mut ImportReport) -> Result<(), sqlx::Error> {
    let known = bases(pool, "folder").await?;
    // In the vault now, or known from it before: a file away for a moment is not a free ID
    let in_vault: HashSet<&str> = s.folders.iter().map(|(_, f)| f.id.as_str()).chain(known.keys().map(String::as_str)).collect();

    // Deleted elsewhere: the folder goes, its meetings stay
    for id in s.tombstones.keys() {
        let local: Option<String> = sqlx::query_scalar("SELECT id FROM folders WHERE sync_id = ?").bind(id).fetch_optional(pool).await?;
        if let Some(local) = local {
            sqlx::query("UPDATE meetings SET folder_id = NULL WHERE folder_id = ?").bind(&local).execute(pool).await?;
            sqlx::query("DELETE FROM folders WHERE id = ?").bind(&local).execute(pool).await?;
            report.folders_changed = true;
        }
        drop_base(pool, "folder", id).await?;
    }

    let mut found: Vec<&(String, Folder)> = s.folders.iter().filter(|(_, f)| !s.tombstones.contains_key(&f.id)).collect();
    found.sort_by(|a, b| a.1.id.cmp(&b.1.id));
    // When a folder was made is the file's word on every device: their colours follow that order
    for (_, f) in &found {
        sqlx::query("UPDATE folders SET created_at = ? WHERE sync_id = ? AND created_at <> ?").bind(&f.created).bind(&f.id).bind(&f.created).execute(pool).await?;
    }
    // Renames made elsewhere go in together: a name one folder gives up can be another's new name
    let mut renamed: HashSet<&str> = HashSet::new();
    let mut tx = pool.begin().await?;
    let mut winners: Vec<(String, String, &Folder)> = Vec::new();
    for (_, f) in &found {
        let name = one_line(&f.name, MAX_NAME_CHARS);
        let local: Option<(String, String, String)> =
            sqlx::query_as("SELECT id, name, CAST(updated_at AS TEXT) FROM folders WHERE sync_id = ?").bind(&f.id).fetch_optional(&mut *tx).await?;
        let Some((local_id, here, changed)) = local.filter(|_| !name.is_empty()) else { continue };
        let theirs_wins = match known.get(&f.id) {
            _ if here == name => false,
            Some(b) if b.name == here => true,
            Some(b) if b.name == name => false,
            // Never read before: the file is this computer's own from an older version
            None if f.updated_by == device => false,
            _ => later(&f.updated, &changed),
        };
        if theirs_wins {
            sqlx::query("UPDATE folders SET name = ? WHERE id = ?").bind(&f.id).bind(&local_id).execute(&mut *tx).await?;
            winners.push((local_id, name, f));
        }
    }
    for (local_id, name, f) in winners {
        let free = free_name(&mut tx, &name, &local_id).await?;
        // A number added here is written back for everyone, as the later change
        let at = if free == name { f.updated.clone() } else { after(&f.updated) };
        sqlx::query("UPDATE folders SET name = ?, updated_at = ? WHERE id = ?").bind(&free).bind(&at).bind(&local_id).execute(&mut *tx).await?;
        sqlx::query("INSERT OR REPLACE INTO vault_base (kind, sync_id, name, folder_sync_id, changed_at) VALUES ('folder', ?, ?, NULL, ?)").bind(&f.id).bind(&name).bind(&f.updated).execute(&mut *tx).await?;
        renamed.insert(&f.id);
        report.folders_changed = true;
    }
    tx.commit().await?;

    for (dir, f) in found {
        if renamed.contains(f.id.as_str()) {
            continue;
        }
        let Some(name) = Some(one_line(&f.name, MAX_NAME_CHARS)).filter(|n| !n.is_empty()) else { continue };
        let local: Option<String> = sqlx::query_scalar("SELECT name FROM folders WHERE sync_id = ?").bind(&f.id).fetch_optional(pool).await?;
        let base = known.get(&f.id);
        match local {
            // A name changed here stays: the writer puts it in the file
            Some(here) => {
                if here == name || base.is_none() {
                    set_base(pool, "folder", &f.id, &Base { name, folder: None, changed_at: f.updated.clone() }).await?;
                }
            }
            // Known before and gone here: deleted on this computer, so the others are told
            None if base.is_some() => {
                let stone = serde_json::json!({ "id": f.id, "deleted_at": format::timestamp(Utc::now()), "deleted_by": device, "folder_at_deletion": null });
                let removed = write_atomic(root, &format!("_trash/{}/_deleted.json", f.id), format!("{stone}\n").as_bytes())
                    .and_then(|_| fs::remove_file(root.join(dir).join("_folder.json")));
                if removed.is_ok() {
                    let _ = fs::remove_dir(root.join(dir));
                    drop_base(pool, "folder", &f.id).await?;
                } else {
                    report.skipped += 1;
                }
            }
            None => {
                let same: Option<(String, Option<String>)> =
                    sqlx::query_as("SELECT id, sync_id FROM folders WHERE name = ? COLLATE NOCASE").bind(&name).fetch_optional(pool).await?;
                let mut here = name.clone();
                match same {
                    // The same name, not in the vault yet: one folder from now on
                    Some((id, sync)) if sync.as_deref().map_or(true, |s| !in_vault.contains(s)) => {
                        sqlx::query("UPDATE folders SET sync_id = ?, created_at = ? WHERE id = ?").bind(&f.id).bind(&f.created).bind(&id).execute(pool).await?;
                        here = sqlx::query_scalar("SELECT name FROM folders WHERE id = ?").bind(&id).fetch_one(pool).await?;
                        // Keeps how it is written here from counting as a rename
                        if here != name {
                            sqlx::query("UPDATE folders SET name = ? WHERE id = ?").bind(&name).bind(&id).execute(pool).await?;
                            here = name.clone();
                        }
                    }
                    other => {
                        // Two folders with one name: the larger ID gets a number, on every device
                        if let Some((id, Some(sync))) = other {
                            if sync > f.id {
                                let free = free_name(&mut *pool.acquire().await?, &name, "").await?;
                                sqlx::query("UPDATE folders SET name = ?, updated_at = ? WHERE id = ?").bind(&free).bind(format::timestamp(Utc::now())).bind(&id).execute(pool).await?;
                            } else {
                                here = free_name(&mut *pool.acquire().await?, &name, "").await?;
                            }
                        }
                        sqlx::query("INSERT INTO folders (id, name, created_at, updated_at, sync_id) VALUES (?, ?, ?, ?, ?)")
                            .bind(format!("folder-{}", format::new_ulid(Utc::now().timestamp_millis() as u64))).bind(&here).bind(&f.created).bind(if here == name { f.updated.clone() } else { after(&f.updated) }).bind(&f.id).execute(pool).await?;
                    }
                }
                report.folders_changed = true;
                // When it was numbered here, the base keeps the file's name, so the number is written back
                set_base(pool, "folder", &f.id, &Base { name, folder: None, changed_at: f.updated.clone() }).await?;
            }
        }
    }
    Ok(())
}

/// Now, or just after `time` when this clock is behind it
fn after(time: &str) -> String {
    let next = store::stored_time(time).map(|t| t + chrono::Duration::milliseconds(1));
    format::timestamp(next.into_iter().chain([Utc::now()]).max().unwrap_or_else(Utc::now))
}

/// `name`, or `name (2)` and so on when another folder here has it.
async fn free_name(db: &mut sqlx::SqliteConnection, name: &str, except: &str) -> Result<String, sqlx::Error> {
    let mut n = 1;
    loop {
        let candidate = if n == 1 { name.to_string() } else { format!("{name} ({n})") };
        let taken: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM folders WHERE name = ? COLLATE NOCASE AND id <> ?").bind(&candidate).bind(except).fetch_one(&mut *db).await?;
        if taken == 0 {
            return Ok(candidate);
        }
        n += 1;
    }
}

async fn read_before(pool: &SqlitePool, kind: &str) -> Result<HashMap<String, (String, Option<String>)>, sqlx::Error> {
    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as("SELECT sync_id, sha256, local_id FROM vault_imports WHERE kind = ?").bind(kind).fetch_all(pool).await?;
    Ok(rows.into_iter().map(|(id, sha, local)| (id, (sha, local))).collect())
}

async fn remember<'e>(db: impl sqlx::SqliteExecutor<'e>, kind: &str, id: &str, sha: &str, local: Option<&str>) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT OR REPLACE INTO vault_imports (kind, sync_id, sha256, local_id) VALUES (?, ?, ?, ?)").bind(kind).bind(id).bind(sha).bind(local).execute(db).await?;
    Ok(())
}

/// People from other devices. One with a name already used here stands for the same person.
async fn people(pool: &SqlitePool, device: &str, s: &Snapshot) -> Result<(), sqlx::Error> {
    // Deleted by the device that added them. One this computer's own meetings name stays, as its own.
    for (id, by) in &s.tombstones {
        let gone: Option<String> = sqlx::query_scalar("SELECT id FROM people WHERE sync_id = ? AND origin_device = ?").bind(id).bind(by).fetch_optional(pool).await?;
        let Some(person) = gone else { continue };
        let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM meeting_speakers ms JOIN meetings m ON m.id = ms.meeting_id WHERE ms.person_id = ? AND m.origin_device IS NULL")
            .bind(&person).fetch_one(pool).await?;
        let mut tx = pool.begin().await?;
        if used > 0 {
            sqlx::query("UPDATE people SET sync_id = NULL, origin_device = NULL WHERE id = ?").bind(&person).execute(&mut *tx).await?;
        } else {
            sqlx::query("UPDATE meeting_speakers SET person_id = NULL WHERE person_id = ?").bind(&person).execute(&mut *tx).await?;
            sqlx::query("DELETE FROM people WHERE id = ?").bind(&person).execute(&mut *tx).await?;
        }
        sqlx::query("DELETE FROM vault_imports WHERE kind = 'person' AND sync_id = ?").bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
    }
    let seen = read_before(pool, "person").await?;
    for (p, sha) in &s.people {
        if p.updated_by == device || s.tombstones.contains_key(&p.id) {
            continue;
        }
        let own: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM people WHERE sync_id = ? AND origin_device IS NULL").bind(&p.id).fetch_one(pool).await?;
        if own > 0 || seen.get(&p.id).map_or(false, |(old, _)| old == sha) {
            continue;
        }
        let name = one_line(&p.name, MAX_NAME_CHARS);
        if name.is_empty() {
            continue;
        }
        let notes = Some(p.body.trim().to_string()).filter(|n| !n.is_empty());
        let same: Option<String> = sqlx::query_scalar("SELECT id FROM people WHERE name = ? COLLATE NOCASE").bind(&name).fetch_optional(pool).await?;
        let imported: Option<String> = sqlx::query_scalar("SELECT id FROM people WHERE sync_id = ? AND origin_device IS NOT NULL").bind(&p.id).fetch_optional(pool).await?;
        let local = match (imported, same) {
            (Some(id), other) => {
                let rename = other.as_deref().map_or(true, |o| o == id);
                if rename {
                    sqlx::query("UPDATE people SET name = ?, notes = ?, updated_at = ? WHERE id = ?").bind(&name).bind(&notes).bind(&p.updated).bind(&id).execute(pool).await?;
                }
                id
            }
            (None, Some(id)) => id,
            (None, None) => {
                let id = format!("person-{}", p.id);
                sqlx::query("INSERT INTO people (id, name, notes, created_at, updated_at, sync_id, origin_device) VALUES (?, ?, ?, ?, ?, ?, ?)")
                    .bind(&id).bind(&name).bind(&notes).bind(&p.created).bind(&p.updated).bind(&p.id).bind(&p.updated_by).execute(pool).await?;
                id
            }
        };
        remember(pool, "person", &p.id, sha, Some(&local)).await?;
    }
    Ok(())
}

/// Writes one meeting from another device, whole, in one transaction.
async fn put_meeting(pool: &SqlitePool, found: &FoundNote, lines: &[Segment]) -> Result<bool, sqlx::Error> {
    let n = &found.note;
    let mut tx = pool.begin().await?;
    let existing: Option<String> = sqlx::query_scalar("SELECT id FROM meetings WHERE sync_id = ?").bind(&n.id).fetch_optional(&mut *tx).await?;
    let is_new = existing.is_none();
    let id = existing.unwrap_or_else(|| format!("meeting-{}", n.id));
    if is_new {
        let title = Some(one_line(&n.title, MAX_TITLE_CHARS)).filter(|t| !t.is_empty()).unwrap_or_else(|| "Untitled".into());
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, sync_id, finalized_at, audio_state) VALUES (?, ?, ?, ?, ?, ?, 'none')")
            .bind(&id).bind(title).bind(&n.created).bind(&n.updated).bind(&n.id).bind(&n.updated).execute(&mut *tx).await?;
    } else {
        // Lets this transaction past the triggers; set again below
        sqlx::query("UPDATE meetings SET origin_device = NULL, updated_at = ? WHERE id = ?").bind(&n.updated).bind(&id).execute(&mut *tx).await?;
        for table in ["transcripts", "meeting_speakers", "meeting_user_notes", "summary_processes"] {
            sqlx::query(&format!("DELETE FROM {table} WHERE meeting_id = ?")).bind(&id).execute(&mut *tx).await?;
        }
    }
    let start = store::stored_time(n.started.as_deref().unwrap_or(&n.created));
    for (i, line) in lines.iter().enumerate() {
        let at = start.map(|t| format::timestamp(t + chrono::Duration::milliseconds((line.start * 1000.0) as i64))).unwrap_or_default();
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(format!("transcript-{}-{i}", n.id)).bind(&id).bind(&line.text).bind(at).bind(line.start).bind(line.end).bind((line.end - line.start).max(0.0))
            .bind(line.speaker.map(|s| format!("S{s}"))).execute(&mut *tx).await?;
    }
    for sp in &n.speakers {
        let name = one_line(&sp.name, MAX_NAME_CHARS);
        let mut person: Option<String> = None;
        if let Some(pid) = &sp.person {
            person = sqlx::query_scalar(
                "SELECT p.id FROM people p WHERE p.sync_id = ?1 OR p.id = (SELECT local_id FROM vault_imports WHERE kind = 'person' AND sync_id = ?1) LIMIT 1",
            ).bind(pid).fetch_optional(&mut *tx).await?;
        }
        if person.is_none() {
            person = sqlx::query_scalar("SELECT id FROM people WHERE name = ? COLLATE NOCASE").bind(&name).fetch_optional(&mut *tx).await?;
        }
        sqlx::query("INSERT OR IGNORE INTO meeting_speakers (id, meeting_id, speaker_key, person_id, created_at) VALUES (?, ?, ?, ?, ?)")
            .bind(format!("speaker-{}-{}", n.id, sp.slot)).bind(&id).bind(format!("S{}", sp.slot)).bind(person).bind(&n.created).execute(&mut *tx).await?;
    }
    let (summary, notes) = sections(&n.body);
    if let Some(markdown) = summary {
        let meta = n.summary.as_ref();
        let at = meta.and_then(|m| m.generated_at.clone()).unwrap_or_else(|| n.updated.clone());
        let model = meta.and_then(|m| m.model.clone()).map(|m| serde_json::json!({ "model": m }).to_string());
        sqlx::query("INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, result, metadata) VALUES (?, 'completed', ?, ?, ?, ?)")
            .bind(&id).bind(&at).bind(&at).bind(serde_json::json!({ "markdown": markdown }).to_string()).bind(model).execute(&mut *tx).await?;
    }
    if let Some(markdown) = notes {
        sqlx::query("INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES (?, '[]', ?, ?)").bind(&id).bind(markdown).bind(&n.updated).execute(&mut *tx).await?;
    }
    let kind = n.extra.iter().find(|(k, _)| k == "kind").and_then(|(_, v)| v.as_str()).filter(|k| *k == "thoughts").map(str::to_string);
    let mode = if n.mode == "transcript_only" { "transcript_only" } else { "audio" };
    sqlx::query("UPDATE meetings SET origin_device = ?, kind = ?, mode = ? WHERE id = ?").bind(&n.updated_by).bind(kind).bind(mode).bind(&id).execute(&mut *tx).await?;
    remember(&mut *tx, "note", &n.id, &found.sha, Some(&id)).await?;
    tx.commit().await?;
    Ok(is_new)
}

async fn remove_meeting(pool: &SqlitePool, id: &str, sync_id: &str) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE meetings SET origin_device = NULL WHERE id = ?").bind(id).execute(&mut *tx).await?;
    for table in ["transcripts", "meeting_speakers", "meeting_user_notes", "summary_processes"] {
        sqlx::query(&format!("DELETE FROM {table} WHERE meeting_id = ?")).bind(id).execute(&mut *tx).await?;
    }
    sqlx::query("DELETE FROM meetings WHERE id = ?").bind(id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM vault_imports WHERE kind = 'note' AND sync_id = ?").bind(sync_id).execute(&mut *tx).await?;
    sqlx::query("DELETE FROM vault_base WHERE kind = 'filing' AND sync_id = ?").bind(sync_id).execute(&mut *tx).await?;
    tx.commit().await
}

async fn notes(pool: &SqlitePool, root: &Path, device: &str, s: &Snapshot, report: &mut ImportReport) -> Result<(), sqlx::Error> {
    let seen = read_before(pool, "note").await?;
    let here: HashMap<String, (String, Option<String>)> =
        sqlx::query_as::<_, (String, String, Option<String>)>("SELECT sync_id, id, origin_device FROM meetings WHERE sync_id IS NOT NULL").fetch_all(pool).await?
            .into_iter().map(|(sync, id, origin)| (sync, (id, origin))).collect();
    // Its recorder marked it deleted, though its file may still be here (a deletion cut short, or
    // files that arrive out of order): the mark decides
    let marked = |n: &FoundNote| n.note.updated_by != device && s.tombstones.get(&n.note.id) == Some(&n.note.updated_by);
    for (sync_id, (id, origin)) in &here {
        // Only its recorder deletes a meeting
        if origin.is_some() && s.tombstones.get(sync_id) == origin.as_ref() && s.notes.get(sync_id).map_or(true, |n| marked(n)) {
            remove_meeting(pool, id, sync_id).await?;
            report.removed += 1;
            report.changed_ids.push(id.clone());
        }
    }
    let mut found: Vec<&FoundNote> = s.notes.values().filter(|n| !marked(n)).collect();
    found.sort_by(|a, b| a.note.id.cmp(&b.note.id));
    for f in found {
        let local = here.get(&f.note.id);
        // Ours: the writer keeps it. One of ours that is gone here was deleted here.
        if f.note.updated_by == device || local.map_or(false, |(_, origin)| origin.is_none()) {
            continue;
        }
        if local.is_some() && seen.get(&f.note.id).map_or(false, |(sha, _)| *sha == f.sha) {
            continue;
        }
        let Some(lines) = segments(root, f) else {
            report.waiting += 1;
            continue;
        };
        // One meeting that cannot be stored must not stop the others
        match put_meeting(pool, f, &lines).await {
            Ok(true) => report.added += 1,
            Ok(false) => report.updated += 1,
            Err(e) => {
                log::warn!("Vault import: a meeting could not be stored: {}", e);
                report.skipped += 1;
                continue;
            }
        }
        report.changed_ids.push(local.map_or_else(|| format!("meeting-{}", f.note.id), |(id, _)| id.clone()));
    }
    Ok(())
}

/// Speakers stored before the file of the person they are had arrived.
async fn name_speakers(pool: &SqlitePool, s: &Snapshot, report: &mut ImportReport) -> Result<(), sqlx::Error> {
    let unnamed: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT ms.id, ms.speaker_key, m.sync_id FROM meeting_speakers ms JOIN meetings m ON m.id = ms.meeting_id
         WHERE ms.person_id IS NULL AND m.origin_device IS NOT NULL AND m.sync_id IS NOT NULL",
    ).fetch_all(pool).await?;
    for (row, key, note) in unnamed {
        let Some(sp) = s.notes.get(&note).and_then(|f| f.note.speakers.iter().find(|sp| format!("S{}", sp.slot) == key)) else { continue };
        let Some(wanted) = sp.person.as_ref().filter(|p| !s.tombstones.contains_key(*p)) else { continue };
        let person: Option<String> = sqlx::query_scalar(
            "SELECT p.id FROM people p WHERE p.sync_id = ?1 OR p.id = (SELECT local_id FROM vault_imports WHERE kind = 'person' AND sync_id = ?1) LIMIT 1",
        ).bind(wanted).fetch_optional(pool).await?;
        if let Some(person) = person {
            sqlx::query("UPDATE meeting_speakers SET person_id = ? WHERE id = ?").bind(person).bind(row).execute(pool).await?;
            let id: String = sqlx::query_scalar("SELECT id FROM meetings WHERE sync_id = ?").bind(&note).fetch_one(pool).await?;
            report.changed_ids.push(id);
        }
    }
    Ok(())
}

/// Titles and folders: the latest change wins, whoever made it (section 9a).
async fn filing(pool: &SqlitePool, root: &Path, device: &str, s: &Snapshot, report: &mut ImportReport) -> Result<(), sqlx::Error> {
    let known = bases(pool, "filing").await?;
    let folder_ids: HashMap<String, String> =
        sqlx::query_as::<_, (String, String)>("SELECT sync_id, id FROM folders WHERE sync_id IS NOT NULL").fetch_all(pool).await?.into_iter().collect();
    // Since when each of this computer's notes has been in its directory: its transcript stays
    // the same file while the note changes
    let mut placed: HashMap<(String, String), String> = HashMap::new();
    for (sync_id, rel, at) in sqlx::query_as::<_, (String, String, String)>("SELECT sync_id, rel_path, exported_at FROM sync_state WHERE kind IN ('note', 'sidecar')").fetch_all(pool).await? {
        let dir = rel.rsplit_once('/').map_or(String::new(), |(d, _)| d.to_string());
        let first = placed.entry((sync_id, dir)).or_insert_with(|| at.clone());
        if later(first, &at) {
            *first = at;
        }
    }
    let rows: Vec<(String, String, String, Option<String>, Option<String>, String, Option<String>)> = sqlx::query_as(
        "SELECT m.id, m.sync_id, m.title, f.sync_id, m.origin_device, CAST(m.updated_at AS TEXT), m.folder_id
         FROM meetings m LEFT JOIN folders f ON f.id = m.folder_id WHERE m.sync_id IS NOT NULL AND m.delete_requested_at IS NULL ORDER BY m.sync_id",
    ).fetch_all(pool).await?;
    for (id, sync_id, title, folder, origin, updated, folder_row) in rows {
        let clean = |t: &str| Some(one_line(t, MAX_TITLE_CHARS)).filter(|t| !t.is_empty()).unwrap_or_else(|| "Untitled".into());
        let here = Base { name: clean(&title), folder, changed_at: String::new() };
        let same = |b: &Base| b.name == here.name && b.folder == here.folder;
        // A folder deleted anywhere is no folder, so its going is not a change made here
        let gone = |f: &String| s.tombstones.contains_key(f);
        let base = known.get(&sync_id).cloned().map(|b| Base { folder: b.folder.filter(|f| !gone(f)), ..b });
        let base = base.as_ref();
        // A base time is kept only for a filing or a change made here. What a note says has none:
        // a move does not change the note, so its time says nothing about the folder.
        let filed = s.filing.get(&sync_id);
        let note = s.notes.get(&sync_id).filter(|_| origin.is_some());
        let theirs = match (filed, note) {
            // A deleted folder is no folder
            (Some(f), _) => Some(Base { name: clean(&f.title), folder: f.folder.clone().filter(|f| !s.tombstones.contains_key(f)), changed_at: f.updated.clone() }),
            // Set from a device before, and that file is away: it is never undone by its absence
            (None, Some(_)) if base.map_or(false, |b| !b.changed_at.is_empty()) => None,
            (None, Some(n)) => {
                let folder = if n.folder_unknown { here.folder.clone() } else { n.folder.clone().filter(|f| !s.tombstones.contains_key(f)) };
                Some(Base { name: clean(&n.note.title), folder, changed_at: String::new() })
            }
            (None, None) => None,
        };
        let moved_here = base.map_or(false, |b| !same(b));
        let Some(theirs) = theirs else {
            if origin.is_none() {
                // This computer's own, set nowhere else: its note says it. Remembers when it changed here.
                if base.is_none() || moved_here {
                    let changed_at = if moved_here { format::timestamp(Utc::now()) } else { String::new() };
                    set_base(pool, "filing", &sync_id, &Base { changed_at, ..here }).await?;
                }
                continue;
            }
            if !moved_here {
                continue;
            }
            file_here(pool, root, device, &sync_id, &here, &[base.map(|b| b.changed_at.as_str()), note.map(|n| n.note.updated.as_str())], report).await?;
            continue;
        };
        if same(&theirs) {
            if base != Some(&theirs) {
                set_base(pool, "filing", &sync_id, &theirs).await?;
            }
            continue;
        }
        // Never compared before (this computer just updated, or its folder was chosen again): its own
        // note says what it last gave the others. A folder it was put in after their change counts
        // as changed here.
        let own = s.notes.get(&sync_id).filter(|n| origin.is_none() && n.note.updated_by == device).map(|n| {
            let moved_after = placed.get(&(sync_id.clone(), n.dir.clone())).map_or(false, |at| later(at, &theirs.changed_at));
            let folder = if moved_after { theirs.folder.clone() } else if n.folder_unknown { here.folder.clone() } else { n.folder.clone().filter(|f| !gone(f)) };
            Base { name: clean(&n.note.title), folder, changed_at: String::new() }
        });
        let base = base.or(own.as_ref());
        // The title and the folder each go to whoever changed them; changed on both sides, the one
        // made here is being written now and is the latest. An old copy arriving late changes nothing.
        let merged = match base {
            Some(b) if later(&b.changed_at, &theirs.changed_at) => here.clone(),
            Some(b) => Base {
                name: if here.name != b.name { here.name.clone() } else { theirs.name.clone() },
                folder: if here.folder != b.folder { here.folder.clone() } else { theirs.folder.clone() },
                changed_at: String::new(),
            },
            None if origin.is_some() || later(&theirs.changed_at, &updated) => theirs.clone(),
            None => here.clone(),
        };
        if !same(&merged) {
            // Its folder has not arrived yet: try again on a later run
            let local_folder = match &merged.folder {
                Some(f) => match folder_ids.get(f) {
                    Some(local) => Some(local.clone()),
                    None => continue,
                },
                None => None,
            };
            // Changed here while this ran: the next run sees it
            let stored = sqlx::query("UPDATE meetings SET title = ?, folder_id = ? WHERE id = ? AND title = ? AND folder_id IS ?")
                .bind(&merged.name).bind(local_folder).bind(&id).bind(&title).bind(&folder_row).execute(pool).await?.rows_affected();
            if stored == 0 {
                continue;
            }
            report.changed_ids.push(id);
            report.updated += 1;
        }
        if merged.name == theirs.name && merged.folder == theirs.folder {
            set_base(pool, "filing", &sync_id, &theirs).await?;
        } else {
            file_here(pool, root, device, &sync_id, &merged, &[Some(&theirs.changed_at), base.map(|b| b.changed_at.as_str()), note.map(|n| n.note.updated.as_str())], report).await?;
        }
    }
    Ok(())
}

/// Writes the title and folder set here for the other devices, stamped after what it replaces
/// even when this computer's clock is behind, so the change made last wins.
async fn file_here(pool: &SqlitePool, root: &Path, device: &str, sync_id: &str, here: &Base, known: &[Option<&str>], report: &mut ImportReport) -> Result<(), sqlx::Error> {
    let at = known.iter().flatten().map(|t| after(t)).max().unwrap_or_else(|| after(""));
    let file = Filing { quire: format::FORMAT_LEVEL, id: sync_id.into(), title: here.name.clone(), folder: here.folder.clone(), updated: at.clone(), updated_by: device.into() };
    let body = format!("{}\n", serde_json::to_string(&file).unwrap_or_default());
    if write_atomic(root, &format!("_filing/{sync_id}.json"), body.as_bytes()).is_ok() {
        set_base(pool, "filing", sync_id, &Base { name: here.name.clone(), folder: here.folder.clone(), changed_at: at }).await?;
        report.filed += 1;
    } else {
        report.skipped += 1;
    }
    Ok(())
}

/// A general name, never the one the person gave the computer: it often holds their own.
fn this_device(id: &str) -> Device {
    let (name, platform) = if cfg!(windows) { ("Windows PC", "windows") } else if cfg!(target_os = "macos") { ("Mac", "macos") } else { ("Computer", "linux") };
    Device { quire: format::FORMAT_LEVEL, id: id.into(), name: name.into(), platform: platform.into() }
}

/// Says which device this is, once, for the labels on its meetings.
pub fn announce(root: &Path, device: &str) {
    let me = format!("{}\n", serde_json::to_string(&this_device(device)).unwrap_or_default());
    let rel = format!("_devices/{device}.json");
    if read_owned(root, &rel).as_deref() != Some(me.as_bytes()) {
        let _ = write_atomic(root, &rel, me.as_bytes());
    }
}

async fn devices(pool: &SqlitePool, device: &str, s: &Snapshot) -> Result<(), sqlx::Error> {
    for d in s.devices.iter().filter(|d| d.id != device) {
        sqlx::query("INSERT OR REPLACE INTO vault_devices (id, name, platform) VALUES (?, ?, ?)")
            .bind(&d.id).bind(one_line(&d.name, 40)).bind(one_line(&d.platform, 20)).execute(pool).await?;
    }
    Ok(())
}

/// What joining the library at a folder would do, for the person to see first (F-SYNC-11).
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Preview {
    /// A Chatterleaf library is already there
    pub found: bool,
    /// Meetings there that this computer does not have
    pub to_add: usize,
    /// Meetings here that the library does not have
    pub to_share: usize,
    /// Folders with the same name on both sides
    pub to_combine: usize,
    /// The library in use now is another one
    pub leaves_current: bool,
}

pub async fn preview(pool: &SqlitePool, root: &Path, found: bool) -> Result<Preview, sqlx::Error> {
    let path = root.to_path_buf();
    let s = if found { tokio::task::spawn_blocking(move || scan(&path)).await.unwrap_or_default() } else { Snapshot::default() };
    let here: Vec<(Option<String>, Option<String>)> = sqlx::query_as("SELECT sync_id, origin_device FROM meetings WHERE delete_requested_at IS NULL").fetch_all(pool).await?;
    let ids: HashSet<&str> = here.iter().filter_map(|(id, _)| id.as_deref()).collect();
    let names: Vec<(String, Option<String>)> = sqlx::query_as("SELECT name, sync_id FROM folders").fetch_all(pool).await?;
    Ok(Preview {
        found,
        to_add: s.notes.keys().filter(|id| !ids.contains(id.as_str())).count(),
        to_share: here.iter().filter(|(id, origin)| origin.is_none() && id.as_deref().map_or(true, |id| !s.notes.contains_key(id))).count(),
        to_combine: names
            .iter()
            .filter(|(name, id)| s.folders.iter().any(|(_, f)| id.as_deref() != Some(f.id.as_str()) && !s.tombstones.contains_key(&f.id) && f.name.to_lowercase() == name.to_lowercase()))
            .count(),
        leaves_current: false,
    })
}

/// Reads the vault at `root` (already checked to be one) into the library.
pub async fn import(pool: &SqlitePool, root: &Path, device: &str) -> Result<ImportReport, sqlx::Error> {
    let path = root.to_path_buf();
    // Reading can wait for the cloud drive to download a file
    let s = tokio::task::spawn_blocking(move || scan(&path)).await.unwrap_or_default();
    let mut report = ImportReport { skipped: s.skipped, ..Default::default() };
    store::assign_sync_ids(pool).await?;
    devices(pool, device, &s).await?;
    folders(pool, root, device, &s, &mut report).await?;
    people(pool, device, &s).await?;
    notes(pool, root, device, &s, &mut report).await?;
    name_speakers(pool, &s, &mut report).await?;
    filing(pool, root, device, &s, &mut report).await?;
    report.changed_ids.sort();
    report.changed_ids.dedup();
    Ok(report)
}
