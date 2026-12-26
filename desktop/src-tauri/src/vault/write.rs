//! Writing this computer's part of the vault (sync-format.md sections 6 to 12 and 16): its own
//! meetings, its own people and the shared folders. Every file is planned from the library first;
//! only what changed is written (sidecar before note); a file someone else changed in the vault
//! is left alone; a meeting deleted here leaves a deletion mark; and the run is recorded only
//! when the vault reads back exactly as planned.
//!
//! The earlier app writes the same files from the same library with the same device ID, so the
//! bytes must be the same as its bytes: otherwise the two apps would take turns rewriting them.
//! `tests/vault/earlier` holds what the earlier app wrote, and the tests compare.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use super::db::{self, NoteSource, Written};
use super::disk;
use super::files::{self, Audio, Folder, Line, Marker, Note, Person, Speaker, SummaryInfo, Tombstone, TranscriptLink};
use super::text::{self, Fm};

pub const MARKER: &str = "quire-format.json";
/// What iCloud Drive leaves in place of the marker until it downloads it
pub const MARKER_STUB: &str = ".quire-format.json.icloud";
pub const STILL_DOWNLOADING: &str = "The library in that folder has not finished downloading from iCloud yet. Nothing was written; sync tries again in a minute.";
pub const NEWER_LIBRARY: &str = "This library was made by a newer Chatterleaf. Update the app to write to it.";
pub const MARKER_UNREADABLE: &str = "That folder's quire-format.json cannot be read yet. Try again in a moment. If macOS asked whether Chatterleaf may use your iCloud Drive files, it needs a yes: System Settings, Privacy & Security, Files and Folders.";
pub const NOT_A_LIBRARY: &str = "The library folder has no quire-format.json: is its drive connected, and iCloud Drive signed in? Nothing was written. To start a new library there, turn sync off and on again.";

/// Makes `root` a new, empty library, when the person asked for one there
pub async fn start_library(pool: &SqlitePool, root: &Path) -> Result<(), String> {
    if disk::exists(root, MARKER) {
        return Ok(());
    }
    if disk::exists(root, MARKER_STUB) {
        return Err(STILL_DOWNLOADING.into());
    }
    let db_err = |e: sqlx::Error| {
        eprintln!("vault: the library could not be read: {e}");
        "The sync settings could not be saved.".to_string()
    };
    let settings = db::settings(pool).await.map_err(db_err)?;
    let device = db::device_id(pool).await.map_err(db_err)?;
    let vault_id = settings.vault_id.clone().unwrap_or_else(|| text::new_ulid(Utc::now().timestamp_millis() as u64));
    let marker = Marker { format: "quire-vault".into(), version: 1, min_reader: 1, vault_id: vault_id.clone(), created: text::now_stamp(), created_by: device };
    disk::write(root, MARKER, marker.render().as_bytes()).map_err(|e| format!("The library folder could not be written to ({:?}).", e.kind()))?;
    db::set_vault_id(pool, &vault_id).await.map_err(db_err)
}
/// Sidecars no note points at any more may go after this many days (section 7)
const SIDECAR_DAYS: i64 = 7;
/// A deleted note's text stays in `_trash` this long, its mark this long (section 12)
const TRASH_DAYS: i64 = 30;
const MARK_DAYS: i64 = 365;

/// Counts from one run, never titles or paths. The same JSON the earlier app saves.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct WriteReport {
    pub written: usize,
    pub unchanged: usize,
    /// Files someone changed in the vault since this computer wrote them: left alone
    pub changed_in_vault: usize,
    pub moved: usize,
    pub deleted: usize,
    pub failed: usize,
    pub notes: usize,
    pub people: usize,
    pub folders: usize,
    /// The vault read back exactly as planned, so the run was recorded
    pub verified: bool,
}

#[derive(Debug, Clone)]
struct Plan {
    kind: &'static str,
    sync_id: String,
    rel: String,
    bytes: String,
    content_key: Option<String>,
    rev: Option<i64>,
    updated: Option<String>,
}

const RETENTIONS: [&str; 6] = ["off", "h24", "d7", "d14", "d30", "keep"];

/// Speaker slots: keys in the order lines first use them, then speakers with no lines
fn slot_keys(source: &NoteSource) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    let used = source.lines.iter().filter_map(|(_, k)| k.clone());
    for key in used.chain(source.speakers.iter().map(|s| s.key.clone())) {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// One meeting's note and sidecar text; `rev` and `updated` are decided by the caller
pub fn note_for(source: &NoteSource, device: &str) -> (Note, String) {
    let keys = slot_keys(source);
    let slot = |key: &Option<String>| key.as_ref().and_then(|k| keys.iter().position(|x| x == k)).map(|i| i as i64 + 1);
    let lines: Vec<Line> = source.lines.iter().map(|(l, key)| Line { speaker: slot(key), ..l.clone() }).collect();
    let sidecar = files::render_sidecar(&source.sync_id, &lines);
    let sha = text::sha256(sidecar.as_bytes());
    let speakers = keys
        .iter()
        .enumerate()
        .map(|(i, key)| {
            let n = i as i64 + 1;
            let named = source.speakers.iter().find(|s| s.key == *key);
            let name = match named {
                Some(s) => s.name.clone(),
                None => format!("Speaker {n}"),
            };
            Speaker { slot: n, name, person: named.and_then(|s| s.person.clone()) }
        })
        .collect();
    let recorded = !lines.is_empty();
    let last_end = lines.iter().fold(0.0_f64, |m, l| m.max(l.end));
    let ended = if recorded {
        text::read_time(&source.created).map(|t| text::stamp(t + chrono::Duration::milliseconds((last_end * 1000.0).round() as i64)))
    } else {
        None
    };
    let retention = match source.retention.as_deref() {
        Some(chosen) if RETENTIONS.contains(&chosen) => chosen.to_string(),
        _ => "keep".to_string(),
    };
    let state = if matches!(source.audio_state.as_str(), "present" | "deleted") { source.audio_state.clone() } else { "none".to_string() };
    let expires = if retention != "keep" && state == "present" { source.expires.clone() } else { None };
    let deleted_at = if state == "deleted" { source.audio_deleted_at.clone() } else { None };
    let mut other = Vec::new();
    if let Some(kind) = &source.kind {
        other.push(("kind".to_string(), Fm::Text(kind.clone())));
    }
    // The library's own ID, for the way back (section 16.2)
    other.push(("legacy_id".to_string(), Fm::text(&source.meeting_id)));
    let note = Note {
        id: source.sync_id.clone(),
        title: source.title.clone(),
        created: source.created.clone(),
        updated: source.updated.clone(),
        updated_by: device.to_string(),
        rev: 1,
        started: if recorded { Some(source.created.clone()) } else { None },
        ended,
        duration_s: recorded.then(|| last_end.round() as i64),
        language: None,
        source: String::from(if recorded { "recorded" } else { "typed" }),
        mode: String::from(match source.mode.as_str() {
            "transcript_only" => "transcript_only",
            _ => "audio",
        }),
        speakers,
        transcript: recorded.then(|| TranscriptLink { file: files::sidecar_name(&source.sync_id, &sha), sha256: sha.clone(), segments: lines.len() as i64 }),
        summary: source.summary_status.as_ref().map(|status| SummaryInfo { status: status.clone(), generated_at: source.summary_at.clone(), model: source.summary_model.clone() }),
        audio: Audio { retention, expires, state, deleted_at },
        other,
        body: files::compose_body(source.summary.as_deref(), source.notes.as_deref()),
    };
    let sidecar_text = if recorded { sidecar } else { String::new() };
    (note, sidecar_text)
}

fn person_body(notes: Option<&str>) -> String {
    match notes.filter(|n| !n.trim().is_empty()) {
        Some(n) if n.ends_with('\n') => format!("\n{n}"),
        Some(n) => format!("\n{n}\n"),
        None => String::new(),
    }
}

/// What this computer knows it wrote: a run's pending writes first (newer), then the record
struct Known {
    rows: Vec<Written>,
}

impl Known {
    fn of(&self, kind: &str, id: &str) -> Option<&Written> {
        self.rows.iter().find(|row| row.sync_id == id && row.kind == kind)
    }
    /// Records for a path, compared as Windows and macOS compare names
    fn at(&self, rel: &str) -> Vec<&Written> {
        let want = text::folded(rel);
        self.rows.iter().filter(|r| text::folded(&r.rel_path) == want).collect()
    }
}

/// What this device last wrote for one note or person: its revision, its time, and the key
/// of its content, to tell whether the content has changed since
#[derive(Debug, Clone, PartialEq)]
struct Earlier {
    rev: i64,
    updated: String,
    key: String,
}

impl Earlier {
    /// From the record this computer keeps
    fn recorded(row: &Written) -> Earlier {
        Earlier { rev: row.rev.unwrap_or(0), updated: row.updated.clone().unwrap_or_default(), key: row.content_key.clone().unwrap_or_default() }
    }

    /// From the file itself, when it is this device's and the record is gone (a folder chosen
    /// again), so a revision never goes back
    fn in_file(root: &Path, rel: &str, kind: &str, id: &str, device: &str) -> Option<Earlier> {
        let source = disk::read_text(root, rel, text::SIDECAR_LIMIT)?;
        let mine = |file_id: &str, by: &str| file_id == id && by == device;
        match kind {
            "note" => Note::parse(&source).ok().filter(|n| mine(&n.id, &n.updated_by)).map(|n| Earlier { rev: n.rev, key: n.content_key(), updated: n.updated }),
            "person" => Person::parse(&source).ok().filter(|p| mine(&p.id, &p.updated_by)).map(|p| Earlier { rev: p.rev, key: p.content_key(), updated: p.updated }),
            "folder" => Folder::parse(&source).ok().filter(|f| mine(&f.id, &f.updated_by)).map(|_| Earlier { rev: 0, updated: String::new(), key: String::new() }),
            _ => None,
        }
    }

    /// The record when there is one, else the file
    fn of(known: &Known, root: &Path, kind: &str, id: &str, rel: &str, device: &str) -> Option<Earlier> {
        known.of(kind, id).map(Earlier::recorded).or_else(|| Earlier::in_file(root, rel, kind, id, device))
    }
}

/// The revision and time to write: unchanged content keeps both; changed content takes the next
/// revision and the time now; a first write is revision 1 at `first`
fn revision(earlier: Option<Earlier>, key: &str, first: &str) -> (i64, String) {
    let Some(earlier) = earlier else { return (1, first.to_string()) };
    let unchanged = earlier.key == key && !earlier.updated.is_empty();
    if unchanged {
        (earlier.rev.max(1), earlier.updated)
    } else {
        (earlier.rev + 1, text::now_stamp())
    }
}

/// This device's notes in the vault that its record has lost (the folder was chosen again):
/// they are adopted so `rev` goes on, and a copy written later than the library's is kept in
/// `_conflicts` first, so a library put back from an old copy never loses newer text
async fn lost_notes(pool: &SqlitePool, root: &Path, device: &str, known: &HashSet<String>, now: &str) -> sqlx::Result<Vec<Written>> {
    let ours: HashSet<String> = sqlx::query_scalar("SELECT sync_id FROM meetings WHERE sync_id IS NOT NULL AND origin_device IS NULL").fetch_all(pool).await?.into_iter().collect();
    let mut dirs = vec![String::new()];
    dirs.extend(disk::folder_dirs(root).into_iter().map(|d| format!("{d}/")));
    let mut out = Vec::new();
    for dir in dirs {
        for name in disk::names(root, dir.trim_end_matches('/')) {
            // One deleted here may still arrive from a copy made earlier: it is adopted to be moved to `_trash`
            let Some(id) = name.strip_suffix(".md").filter(|id| ours.contains(*id) || deleted_by_us(root, id, device)) else { continue };
            let rel = format!("{dir}{name}");
            if known.contains(&text::folded(&rel)) {
                continue;
            }
            let (Some(Earlier { rev, updated, key }), Some(bytes)) = (Earlier::in_file(root, &rel, "note", id, device), disk::read(root, &rel)) else { continue };
            keep_if_newer(pool, root, id, device, &updated, &key, &bytes).await?;
            let note = std::str::from_utf8(&bytes).ok().and_then(|t| Note::parse(t).ok());
            if let Some(t) = note.and_then(|n| n.transcript) {
                let side = format!("{dir}{}", files::sidecar_name(id, &t.sha256));
                if !known.contains(&text::folded(&side)) {
                    if let Some(b) = disk::read(root, &side) {
                        out.push(Written::new("sidecar", id, &side, &b, now));
                    }
                }
            }
            out.push(Written { rev: Some(rev), updated: Some(updated), content_key: Some(key), ..Written::new("note", id, &rel, &bytes, now) });
        }
    }
    out.sort_by_key(|w| std::cmp::Reverse(w.rev));
    Ok(out)
}

fn deleted_by_us(root: &Path, id: &str, device: &str) -> bool {
    text::is_ulid(id)
        && disk::read_text(root, &format!("_trash/{id}/_deleted.json"), text::SMALL_LIMIT)
            .and_then(|t| serde_json::from_str::<Tombstone>(&t).ok())
            .is_some_and(|mark| mark.id == id && mark.deleted_by == device)
}

async fn keep_if_newer(pool: &SqlitePool, root: &Path, id: &str, device: &str, updated: &str, key: &str, bytes: &[u8]) -> sqlx::Result<()> {
    let row: Option<String> = sqlx::query_scalar("SELECT id FROM meetings WHERE sync_id = ?").bind(id).fetch_optional(pool).await?;
    let Some(meeting) = row else { return Ok(()) };
    let Some(source) = db::note_source(pool, &meeting).await? else { return Ok(()) };
    let (here, _) = note_for(&source, device);
    if here.content_key() == key || text::read_time(updated) <= text::read_time(&source.updated) {
        return Ok(());
    }
    let compact: String = updated.chars().filter(char::is_ascii_alphanumeric).collect();
    let rel = format!("_conflicts/{id}.{device}.{compact}.md");
    if !disk::exists(root, &rel) {
        disk::write(root, &rel, bytes).map_err(sqlx::Error::Io)?;
        eprintln!("vault: a newer copy of one of this computer's notes was kept in _conflicts");
    }
    Ok(())
}

/// Top-level directories holding another device's folder, which this app's folders never use
fn their_dirs(root: &Path, ours: &HashSet<&str>, device: &str, known: &Known) -> Vec<String> {
    disk::folder_dirs(root)
        .into_iter()
        .filter(|dir| {
            match disk::read_text(root, &format!("{dir}/_folder.json"), text::SMALL_LIMIT).and_then(|t| Folder::parse(&t).ok()) {
                Some(f) => !ours.contains(f.id.as_str()),
                // Its folder file is still on its way: another device's notes in it say whose it
                // is, unless this app knows the directory as one of its own
                None => {
                    known.at(&format!("{dir}/_folder.json")).is_empty()
                        && disk::names(root, dir).iter().filter(|n| n.ends_with(".md")).any(|n| {
                            disk::read_text(root, &format!("{dir}/{n}"), text::NOTE_LIMIT).and_then(|t| Note::parse(&t).ok()).is_some_and(|note| note.updated_by != device)
                        })
                }
            }
        })
        .collect()
}

/// This app's folders as they are in the vault: their directory, file text, and whether the
/// directory holds anything this app did not write (then it keeps its name)
fn our_dirs(root: &Path, ours: &HashSet<&str>, known: &Known) -> HashMap<String, (String, String, bool)> {
    let mut out = HashMap::new();
    for dir in disk::folder_dirs(root) {
        let Some(source) = disk::read_text(root, &format!("{dir}/_folder.json"), text::SMALL_LIMIT) else { continue };
        let Some(f) = Folder::parse(&source).ok().filter(|f| ours.contains(f.id.as_str())) else { continue };
        let shared = disk::names(root, &dir).iter().any(|n| !n.starts_with('.') && known.at(&format!("{dir}/{n}")).is_empty());
        out.insert(f.id, (dir, source, shared));
    }
    out
}

/// Meetings being recorded or saved here: not written until they are done (sync-format section 6)
pub type Busy<'a> = &'a (dyn Fn(&str) -> bool + Send + Sync);

async fn plan(pool: &SqlitePool, root: &Path, device: &str, known: &Known, busy: Busy<'_>, held: &mut HashSet<String>) -> sqlx::Result<Vec<Plan>> {
    let mut out = Vec::new();
    let folders = db::folders(pool).await?;
    let folder_ids: HashSet<&str> = folders.iter().map(|f| f.sync_id.as_str()).collect();
    let present = our_dirs(root, &folder_ids, known);
    let mut taken = their_dirs(root, &folder_ids, device, known);
    taken.extend(present.values().filter(|(_, _, shared)| *shared).map(|(d, _, _)| d.clone()));
    let free: Vec<(String, String)> = folders.iter().filter(|f| !present.get(&f.sync_id).is_some_and(|p| p.2)).map(|f| (f.sync_id.clone(), f.name.clone())).collect();
    let mut dirs: HashMap<String, String> = files::dir_names(&free, &taken).into_iter().collect();
    for (id, (dir, _, shared)) in &present {
        if *shared {
            dirs.insert(id.clone(), dir.clone());
        }
    }
    let agreed = db::bases(pool, "folder").await?;
    for f in &folders {
        let rel = format!("{}/_folder.json", dirs[&f.sync_id]);
        // A shared folder's file stays as it is unless its name was changed here
        if let (Some((_, source, _)), Some(base)) = (present.get(&f.sync_id), agreed.get(&f.sync_id)) {
            if base.name == f.name {
                out.push(Plan { kind: "folder", sync_id: f.sync_id.clone(), rel, bytes: source.clone(), content_key: None, rev: None, updated: None });
                continue;
            }
        }
        let file = Folder { quire: text::LEVEL, id: f.sync_id.clone(), name: f.name.clone(), created: f.created.clone(), updated: f.updated.clone(), updated_by: device.into() };
        out.push(Plan { kind: "folder", sync_id: f.sync_id.clone(), rel, bytes: file.render(), content_key: None, rev: None, updated: None });
    }

    for p in db::people(pool).await? {
        let rel = format!("_people/{}.md", p.sync_id);
        let mut person = Person {
            id: p.sync_id.clone(),
            name: p.name.clone(),
            aliases: Vec::new(),
            created: p.created.clone(),
            updated: String::new(),
            updated_by: device.into(),
            rev: 0,
            merged_into: None,
            other: Vec::new(),
            body: person_body(p.notes.as_deref()),
        };
        let key = person.content_key();
        let (rev, updated) = revision(Earlier::of(known, root, "person", &p.sync_id, &rel, device), &key, &p.updated);
        person.rev = rev;
        person.updated = updated.clone();
        out.push(Plan { kind: "person", sync_id: p.sync_id, rel, bytes: person.render(), content_key: Some(key), rev: Some(rev), updated: Some(updated) });
    }

    // Deleted ones too: a meeting still being saved keeps its files until it is done
    let mine: Vec<(String, String)> = sqlx::query_as("SELECT id, sync_id FROM meetings WHERE sync_id IS NOT NULL AND origin_device IS NULL").fetch_all(pool).await?;
    held.extend(mine.into_iter().filter(|(id, _)| busy(id)).map(|(_, sync_id)| sync_id));
    for meeting in db::own_meetings(pool).await? {
        let Some(source) = db::note_source(pool, &meeting).await? else { continue };
        if busy(&meeting) {
            // Its files, if any, stay as they are; it is written once, when it is saved
            held.insert(source.sync_id.clone());
            continue;
        }
        let (mut note, sidecar) = note_for(&source, device);
        let dir = source.folder.as_ref().and_then(|f| dirs.get(f)).map(|d| format!("{d}/")).unwrap_or_default();
        if let Some(t) = &note.transcript {
            out.push(Plan { kind: "sidecar", sync_id: note.id.clone(), rel: format!("{dir}{}", t.file), bytes: sidecar, content_key: None, rev: None, updated: None });
        }
        let rel = format!("{dir}{}.md", note.id);
        let key = note.content_key();
        let (rev, updated) = revision(Earlier::of(known, root, "note", &note.id, &rel, device), &key, &source.updated);
        note.rev = rev;
        note.updated = updated.clone();
        out.push(Plan { kind: "note", sync_id: note.id.clone(), rel, bytes: note.render(), content_key: Some(key), rev: Some(rev), updated: Some(updated) });
    }
    Ok(out)
}

/// Reads every written file back: its bytes, that it parses, and that each note points at the
/// sidecar written beside it
fn read_back(root: &Path, files: &[(String, String, &'static str)]) -> Result<(), &'static str> {
    let by_rel: HashMap<&str, &str> = files.iter().map(|(r, b, _)| (r.as_str(), b.as_str())).collect();
    for (rel, bytes, kind) in files {
        let on_disk = disk::read(root, rel).ok_or("a file could not be read back")?;
        if on_disk != bytes.as_bytes() {
            return Err("a file does not hold what was written");
        }
        let ok = match *kind {
            "note" => Note::parse(bytes).ok().is_some_and(|n| {
                n.transcript.is_none_or(|t| {
                    let beside = match rel.rsplit_once('/') {
                        Some((dir, _)) => format!("{dir}/{}", t.file),
                        None => t.file.clone(),
                    };
                    by_rel.get(beside.as_str()).map(|s| text::sha256(s.as_bytes())) == Some(t.sha256)
                })
            }),
            "sidecar" => files::parse_sidecar(bytes).is_ok(),
            "person" => Person::parse(bytes).is_ok(),
            "folder" => Folder::parse(bytes).is_ok(),
            _ => Marker::parse(bytes).is_ok(),
        };
        if !ok {
            return Err("a file read back does not parse");
        }
    }
    Ok(())
}

/// Sidecar file names some note points at: in the vault's notes, or in a copy kept in
/// `_conflicts` (section 7: such a sidecar is never collected), or in a note in `_trash`
fn sidecars_in_use(root: &Path) -> HashSet<String> {
    let mut dirs: Vec<String> = vec![String::new(), "_conflicts".to_string()];
    dirs.extend(disk::folder_dirs(root));
    // A note in _trash can be put back for 30 days, transcript and all
    dirs.extend(disk::names(root, "_trash").into_iter().filter(|id| text::is_ulid(id)).map(|id| format!("_trash/{id}")));
    let mut names = HashSet::new();
    for dir in dirs {
        for file in disk::names(root, &dir).into_iter().filter(|n| n.ends_with(".md")) {
            let rel = if dir.is_empty() { file } else { format!("{dir}/{file}") };
            let link = disk::read_text(root, &rel, text::NOTE_LIMIT).and_then(|t| Note::parse(&t).ok()).and_then(|n| n.transcript);
            names.extend(link.map(|t| t.file));
        }
    }
    names
}

/// Moves a note or person deleted here into `_trash/<id>/` with its mark. None when the file is
/// not this computer's to move (changed in the vault, or something else already in the way).
async fn to_trash(pool: &SqlitePool, root: &Path, old: &Written, folder: Option<String>, device: &str, now: &str) -> std::io::Result<Option<Vec<Written>>> {
    let Some(bytes) = disk::read(root, &old.rel_path) else { return Ok(None) };
    if text::sha256(&bytes) != old.sha256 {
        return Ok(None);
    }
    let name = last_part(&old.rel_path);
    let kept_rel = format!("_trash/{}/{name}", old.sync_id);
    let mark_rel = format!("_trash/{}/_deleted.json", old.sync_id);
    if disk::exists(root, &kept_rel) && disk::read(root, &kept_rel).as_deref() != Some(&bytes[..]) {
        return Ok(None);
    }
    let mark = Tombstone { id: old.sync_id.clone(), deleted_at: now.to_string(), deleted_by: device.to_string(), folder_at_deletion: folder }.render();
    let kept = Written::new("trash", &old.sync_id, &kept_rel, &bytes, now);
    let marked = Written::new("tombstone", &old.sync_id, &mark_rel, mark.as_bytes(), now);
    let io = |e: sqlx::Error| std::io::Error::other(e.to_string());
    db::about_to_write(pool, &kept).await.map_err(io)?;
    db::about_to_write(pool, &marked).await.map_err(io)?;
    disk::write(root, &kept_rel, &bytes)?;
    if !disk::exists(root, &mark_rel) {
        disk::write(root, &mark_rel, mark.as_bytes())?;
    }
    disk::remove(root, &old.rel_path)?;
    Ok(Some(vec![kept, marked]))
}

/// The file or directory name at the end of a path in the vault
fn last_part(rel: &str) -> &str {
    rel.rsplit_once('/').map_or(rel, |(_, name)| name)
}

async fn still_syncing_to(pool: &SqlitePool, folder: &str) -> bool {
    db::settings(pool).await.is_ok_and(|s| s.enabled && s.folder.as_deref() == Some(folder))
}

fn dir_of(rel: &str) -> Option<&str> {
    rel.rsplit_once('/').map(|(d, _)| d)
}

/// Writes this computer's part of the vault at `folder`
pub async fn write_vault(pool: &SqlitePool, folder: &str) -> Result<WriteReport, String> {
    write_vault_with(pool, folder, &|_| false).await
}

/// The same, leaving out meetings that are still being recorded or saved
pub async fn write_vault_with(pool: &SqlitePool, folder: &str, busy: Busy<'_>) -> Result<WriteReport, String> {
    let root = disk::open_root(folder)?;
    if !crate::fence::allows(&root) {
        return Err(crate::fence::REFUSED.into());
    }
    let db_err = |e: sqlx::Error| {
        eprintln!("vault: the library could not be read: {e}");
        "The meetings could not be read for sync.".to_string()
    };
    let device = db::device_id(pool).await.map_err(db_err)?;
    let settings = db::settings(pool).await.map_err(db_err)?;
    let now = text::now_stamp();
    // A run for the folder in Settings stops if sync is turned off or moved meanwhile
    let watched = settings.enabled && settings.folder.as_deref() == Some(folder);
    let mut check: Vec<(String, String, &'static str)> = Vec::new();

    // The marker: an existing vault is joined, a folder holding something else is refused
    match disk::read(&root, MARKER) {
        Some(bytes) => {
            let Some(marker) = String::from_utf8(bytes).ok().and_then(|t| Marker::parse(&t).ok()) else {
                return Err("That folder holds a quire-format.json that is not a Chatterleaf library. Choose another folder.".into());
            };
            if marker.min_reader > text::LEVEL {
                return Err(NEWER_LIBRARY.into());
            }
            if settings.vault_id.as_ref() != Some(&marker.vault_id) {
                db::set_vault_id(pool, &marker.vault_id).await.map_err(db_err)?;
            }
        }
        None if disk::exists(&root, MARKER) => return Err(MARKER_UNREADABLE.into()),
        // Never made here on its own: an empty folder may be a drive not connected, or iCloud
        // Drive not downloaded yet (section 5: a library is made only when the person asks)
        None if disk::exists(&root, MARKER_STUB) => return Err(STILL_DOWNLOADING.into()),
        None => return Err(NOT_A_LIBRARY.into()),
    }

    db::give_ids(pool).await.map_err(db_err)?;
    let record = db::written(pool).await.map_err(db_err)?;
    let mut rows = db::pending(pool).await.map_err(db_err)?;
    // The pending rows this run may clear: those it found, and those it adds
    let mut pending_done: Vec<(String, String)> = rows.iter().map(|r| (r.kind.clone(), r.rel_path.clone())).collect();
    rows.extend(record.iter().cloned());
    let seen: HashSet<String> = rows.iter().map(|r| text::folded(&r.rel_path)).collect();
    rows.extend(lost_notes(pool, &root, &device, &seen, &now).await.map_err(db_err)?);
    let known = Known { rows };
    let mut held: HashSet<String> = HashSet::new();
    let plans = plan(pool, &root, &device, &known, busy, &mut held).await.map_err(db_err)?;
    let shared = db::bases(pool, "folder").await.map_err(db_err)?;
    let mut report = WriteReport::default();
    let mut next: Vec<Written> = Vec::new();
    let keep_old = |next: &mut Vec<Written>, rel: &str| next.extend(record.iter().filter(|r| r.rel_path == rel).cloned());

    // A folder renamed only in letter case keeps its directory, renamed in place
    for p in plans.iter().filter(|p| p.kind == "folder") {
        if let Some(old) = known.of("folder", &p.sync_id) {
            if let (Some(a), Some(b)) = (dir_of(&old.rel_path), dir_of(&p.rel)) {
                if a != b && text::folded(a) == text::folded(b) {
                    if let Err(e) = disk::rename_case(&root, a, b) {
                        eprintln!("vault: a folder could not be renamed ({:?})", e.kind());
                    }
                }
            }
        }
    }

    let mut placed: HashSet<(String, String)> = HashSet::new();
    let mut stopped = false;
    for (n, p) in plans.iter().enumerate() {
        if watched && n % 25 == 0 && !still_syncing_to(pool, folder).await {
            stopped = true;
            break;
        }
        match p.kind {
            "note" => report.notes += 1,
            "person" => report.people += 1,
            "folder" => report.folders += 1,
            _ => {}
        }
        // No note without its sidecar in place: the sidecar is the note's commit point
        let needs_side = p.kind == "note" && plans.iter().any(|s| s.kind == "sidecar" && s.sync_id == p.sync_id);
        if needs_side && !placed.contains(&("sidecar".to_string(), p.sync_id.clone())) {
            report.failed += 1;
            keep_old(&mut next, &p.rel);
            continue;
        }
        let there = disk::read(&root, &p.rel);
        let is_ours = |bytes: &[u8]| {
            // A folder's name is shared: reading the vault has already settled whose is latest
            if p.kind == "folder" && shared.contains_key(&p.sync_id) {
                return std::str::from_utf8(bytes).ok().and_then(|t| Folder::parse(t).ok()).is_some_and(|f| f.id == p.sync_id);
            }
            let sha = text::sha256(bytes);
            let records = known.at(&p.rel);
            records.iter().any(|r| r.sha256 == sha) || (records.is_empty() && Earlier::in_file(&root, &p.rel, p.kind, &p.sync_id, &device).is_some())
        };
        let go_ahead = match &there {
            Some(on_disk) if on_disk == p.bytes.as_bytes() => {
                report.unchanged += 1;
                Ok(true)
            }
            Some(bytes) if !is_ours(bytes) => {
                report.changed_in_vault += 1;
                Ok(false)
            }
            // There but not readable now (locked, or still downloading): try later
            None if disk::exists(&root, &p.rel) => {
                report.failed += 1;
                Ok(false)
            }
            _ => {
                let w = Written { content_key: p.content_key.clone(), rev: p.rev, updated: p.updated.clone(), ..Written::new(p.kind, &p.sync_id, &p.rel, p.bytes.as_bytes(), &now) };
                // Recorded before writing, so a run cut short still knows the file as its own
                pending_done.push((w.kind.clone(), w.rel_path.clone()));
                match db::about_to_write(pool, &w).await {
                    Ok(()) => disk::write(&root, &p.rel, p.bytes.as_bytes()).map(|_| {
                        report.written += 1;
                        true
                    }),
                    Err(e) => Err(std::io::Error::other(e.to_string())),
                }
            }
        };
        match go_ahead {
            Ok(true) => {
                placed.insert((p.kind.to_string(), p.sync_id.clone()));
                check.push((p.rel.clone(), p.bytes.clone(), p.kind));
                let sha = text::sha256(p.bytes.as_bytes());
                let since = record.iter().find(|r| r.rel_path == p.rel && r.sha256 == sha).map_or_else(|| now.clone(), |r| r.exported_at.clone());
                next.push(Written { content_key: p.content_key.clone(), rev: p.rev, updated: p.updated.clone(), exported_at: since, ..Written::new(p.kind, &p.sync_id, &p.rel, p.bytes.as_bytes(), &now) });
            }
            Ok(false) => keep_old(&mut next, &p.rel),
            Err(e) => {
                report.failed += 1;
                eprintln!("vault: a {} file could not be written ({:?})", p.kind, e.kind());
                keep_old(&mut next, &p.rel);
            }
        }
    }

    if stopped || (watched && !still_syncing_to(pool, folder).await) {
        report.failed += 1;
        return Ok(report);
    }

    // What this computer wrote before and plans no more: moves, deletions, old sidecars, trash
    let planned_rels: HashSet<String> = plans.iter().map(|p| text::folded(&p.rel)).collect();
    let planned_ids: HashSet<(&str, &str)> = plans.iter().map(|p| (p.kind, p.sync_id.as_str())).collect();
    let folder_of_dir: HashMap<String, String> = known.rows.iter().filter(|r| r.kind == "folder").filter_map(|r| dir_of(&r.rel_path).map(|d| (d.to_string(), r.sync_id.clone()))).collect();
    let mut done: HashSet<String> = HashSet::new();
    let mut emptied: Vec<String> = Vec::new();
    // Read only when an old sidecar is due to go
    let mut referenced: Option<HashSet<String>> = None;
    for old in &known.rows {
        if held.contains(&old.sync_id) && matches!(old.kind.as_str(), "note" | "sidecar") {
            next.push(old.clone());
            continue;
        }
        let folded = text::folded(&old.rel_path);
        if planned_rels.contains(&folded) || !done.insert(format!("{}|{folded}", old.kind)) {
            continue;
        }
        let present = disk::exists(&root, &old.rel_path);
        let readable = disk::read(&root, &old.rel_path);
        let ours = readable.as_ref().is_some_and(|b| known.at(&old.rel_path).iter().any(|r| r.sha256 == text::sha256(b)));
        let age = text::read_time(&old.exported_at).map_or(0, |t| (Utc::now() - t).num_days());
        let mut kept = false;
        match old.kind.as_str() {
            "sidecar" => {
                let name = last_part(&old.rel_path);
                if age >= SIDECAR_DAYS && ours && !referenced.get_or_insert_with(|| sidecars_in_use(&root)).contains(name) {
                    let _ = disk::remove(&root, &old.rel_path);
                } else {
                    kept = present;
                }
            }
            // Moved: the old file goes only once the new one is in place
            "note" | "person" if planned_ids.contains(&(old.kind.as_str(), old.sync_id.as_str())) => {
                if ours && placed.contains(&(old.kind.clone(), old.sync_id.clone())) && disk::remove(&root, &old.rel_path).is_ok() {
                    report.moved += 1;
                } else {
                    kept = present;
                    if readable.is_some() && !ours {
                        report.changed_in_vault += 1;
                    }
                }
            }
            "note" | "person" => {
                let folder = if old.kind == "note" { dir_of(&old.rel_path).and_then(|d| folder_of_dir.get(d).cloned()) } else { None };
                match to_trash(pool, &root, old, folder, &device, &now).await {
                    Ok(Some(rows)) => {
                        report.deleted += 1;
                        pending_done.extend(rows.iter().map(|r| (r.kind.clone(), r.rel_path.clone())));
                        next.extend(rows);
                        // Its title does not stay behind (section 9a)
                        let _ = disk::remove(&root, &format!("_filing/{}.json", old.sync_id));
                    }
                    Ok(None) => {
                        kept = present;
                        if readable.is_some() {
                            report.changed_in_vault += 1;
                        }
                    }
                    Err(e) => {
                        report.failed += 1;
                        eprintln!("vault: a deleted {} could not be moved to _trash ({:?})", old.kind, e.kind());
                        kept = present;
                    }
                }
            }
            // Deleted here and the others not told yet: the next read writes the mark first
            "folder" if !planned_ids.contains(&("folder", old.sync_id.as_str())) && shared.contains_key(&old.sync_id) => kept = present,
            "folder" => {
                if ours && disk::remove(&root, &old.rel_path).is_ok() {
                    emptied.extend(dir_of(&old.rel_path).map(str::to_string));
                } else {
                    kept = present;
                }
            }
            "trash" | "tombstone" => {
                let limit = if old.kind == "trash" { TRASH_DAYS } else { MARK_DAYS };
                if age >= limit && ours {
                    let _ = disk::remove(&root, &old.rel_path);
                    emptied.extend(dir_of(&old.rel_path).map(str::to_string));
                } else {
                    kept = present;
                }
            }
            _ => {}
        }
        if kept {
            next.push(old.clone());
        }
    }
    // Each folder written is remembered, so deleting it here later is known as a deletion
    for p in plans.iter().filter(|p| p.kind == "folder" && placed.contains(&("folder".to_string(), p.sync_id.clone()))) {
        if let Ok(f) = Folder::parse(&p.bytes) {
            sqlx::query("INSERT OR IGNORE INTO vault_base (kind, sync_id, name, folder_sync_id, changed_at) VALUES ('folder', ?, ?, NULL, ?)")
                .bind(&p.sync_id)
                .bind(&f.name)
                .bind(&f.updated)
                .execute(pool)
                .await
                .map_err(db_err)?;
        }
    }
    for dir in emptied {
        disk::remove_empty(&root, &dir);
    }
    disk::remove_empty(&root, "_tmp");

    report.verified = report.failed == 0
        && match read_back(&root, &check) {
            Ok(()) => true,
            Err(why) => {
                eprintln!("vault: {why}");
                false
            }
        };
    if report.verified {
        next.sort_by(|a, b| (&a.kind, &a.rel_path).cmp(&(&b.kind, &b.rel_path)));
        next.dedup_by(|a, b| a.kind == b.kind && a.rel_path == b.rel_path);
        // Only if the record is still the one this run started from: another app's run
        // meanwhile keeps its rows, and this run counts as unfinished
        if !db::replace_written(pool, &record, &pending_done, &next).await.map_err(db_err)? {
            eprintln!("vault: the record changed during the run; it is tried again");
            report.verified = false;
        }
    }
    db::note_run(pool, &serde_json::to_string(&report).unwrap_or_default()).await.map_err(db_err)?;
    Ok(report)
}
