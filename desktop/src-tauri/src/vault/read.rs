//! Bringing what other devices put in the library folder into this computer's library
//! (sync-format.md sections 9 to 12).
//!
//! A note is only ever written by the device that recorded it, so it is copied in whole and is
//! read-only here. A title or folder may be changed anywhere: the later change wins, and one made
//! on this computer goes back out as a filing file.
//!
//! No file is trusted. Each is read with a size cap and checked, and one that does not parse is
//! counted and passed over. A missing file removes nothing; only a deletion mark does.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use sqlx::{SqliteConnection, SqlitePool};

use super::db::{self, Base};
use super::disk;
use super::files::{self, Device, Filing, Folder, Line, Note, Person, Tombstone};
use super::text;

/// No real recording runs past a day
const LONGEST_RECORDING: f64 = 86_400.0;
const TITLE_LIMIT: usize = 500;
const NAME_LIMIT: usize = 80;
/// What belongs to a meeting besides its own row
const MEETING_PARTS: [&str; 4] = ["transcripts", "meeting_speakers", "meeting_user_notes", "summary_processes"];

/// Counts from one read, never titles, names or paths
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadReport {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    /// Titles and folders changed here, written for the other devices
    pub filed: usize,
    /// Meetings whose transcript has not arrived yet
    pub waiting: usize,
    /// Files that could not be read or are not valid
    pub skipped: usize,
    /// Meetings changed by the read, for the Markdown export and the open window
    #[serde(skip)]
    pub changed: Vec<String>,
    pub folders_changed: bool,
}

/// A readable note, where it lies and what that place says about its folder
pub(super) struct SeenNote {
    pub(super) note: Note,
    pub(super) dir: String,
    /// The vault ID of the folder its directory belongs to
    pub(super) folder: Option<String>,
    /// It lies in a directory whose folder file is missing (on its way, or deleted)
    pub(super) folder_unknown: bool,
    pub(super) sha: String,
}

/// What the library folder holds at one moment, every file checked
#[derive(Default)]
pub(super) struct Snapshot {
    /// Each folder file and the directory it was found in
    pub(super) folders: Vec<(String, Folder)>,
    pub(super) notes: HashMap<String, SeenNote>,
    /// Each person file and the hash of its bytes
    pub(super) people: Vec<(Person, String)>,
    pub(super) filings: HashMap<String, Filing>,
    devices: Vec<Device>,
    /// Deletion marks: what was deleted, and by which device
    pub(super) deleted_by: HashMap<String, String>,
    unreadable: usize,
}

pub(super) fn title_or_untitled(raw: &str) -> String {
    let title = text::one_line(raw, TITLE_LIMIT);
    if title.is_empty() {
        "Untitled".to_string()
    } else {
        title
    }
}

fn joined(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

/// The files in `dir` named `<id><ending>` with a valid ID, as (path in the vault, ID)
fn files_by_id(root: &Path, dir: &str, ending: &str, valid: fn(&str) -> bool) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for name in disk::names(root, dir) {
        if let Some(id) = name.strip_suffix(ending).filter(|id| valid(id)) {
            found.push((joined(dir, &name), id.to_string()));
        }
    }
    found
}

impl Snapshot {
    fn take(root: &Path) -> Snapshot {
        let mut snap = Snapshot::default();
        for (dir, folder) in snap.folder_files(root) {
            snap.notes_in(root, &dir, folder);
        }
        snap.person_files(root);
        snap.filing_files(root);
        snap.device_files(root);
        snap.deletion_marks(root);
        snap
    }

    /// Reads each directory's folder file, and gives every directory notes may be in (the
    /// top level first) with the folder it belongs to
    fn folder_files(&mut self, root: &Path) -> Vec<(String, Option<String>)> {
        let mut dirs = vec![(String::new(), None)];
        for dir in disk::folder_dirs(root) {
            // No readable folder file says nothing yet: it may still be on its way
            let file = disk::read_text(root, &format!("{dir}/_folder.json"), text::SMALL_LIMIT).and_then(|t| Folder::parse(&t).ok());
            let id = file.as_ref().map(|f| f.id.clone());
            if let Some(file) = file {
                if self.folders.iter().all(|(_, known)| known.id != file.id) {
                    self.folders.push((dir.clone(), file));
                }
            }
            dirs.push((dir, id));
        }
        dirs
    }

    fn notes_in(&mut self, root: &Path, dir: &str, folder: Option<String>) {
        for (rel, id) in files_by_id(root, dir, ".md", text::is_ulid) {
            let read = disk::read_text(root, &rel, text::NOTE_LIMIT).and_then(|source| {
                let note = Note::parse(&source).ok()?;
                Some((note, text::sha256(source.as_bytes())))
            });
            let Some((note, sha)) = read else {
                self.unreadable += 1;
                continue;
            };
            if note.id != id || !text::is_device(&note.updated_by) {
                self.unreadable += 1;
                continue;
            }
            // Its recorder may be moving it, so it can be in two places: the newer copy counts
            let newer = match self.notes.get(&id) {
                Some(other) => (note.rev, &note.updated) > (other.note.rev, &other.note.updated),
                None => true,
            };
            if newer {
                let folder_unknown = folder.is_none() && !dir.is_empty();
                self.notes.insert(id, SeenNote { note, dir: dir.to_string(), folder: folder.clone(), folder_unknown, sha });
            }
        }
    }

    fn person_files(&mut self, root: &Path) {
        for (rel, id) in files_by_id(root, "_people", ".md", text::is_ulid) {
            let read = disk::read_text(root, &rel, text::PERSON_LIMIT).and_then(|source| Some((Person::parse(&source).ok()?, text::sha256(source.as_bytes()))));
            match read {
                Some((person, sha)) if person.id == id => self.people.push((person, sha)),
                _ => self.unreadable += 1,
            }
        }
    }

    fn filing_files(&mut self, root: &Path) {
        for (rel, id) in files_by_id(root, "_filing", ".json", text::is_ulid) {
            let file = disk::read_text(root, &rel, text::SMALL_LIMIT).and_then(|t| serde_json::from_str::<Filing>(&t).ok());
            let valid = |f: &Filing| {
                f.id == id && text::read_time(&f.updated).is_some() && f.folder.as_deref().is_none_or(text::is_ulid) && !text::one_line(&f.title, TITLE_LIMIT).is_empty()
            };
            match file {
                Some(f) if valid(&f) => {
                    self.filings.insert(id, f);
                }
                _ => self.unreadable += 1,
            }
        }
    }

    fn device_files(&mut self, root: &Path) {
        for (rel, id) in files_by_id(root, "_devices", ".json", text::is_device) {
            match disk::read_text(root, &rel, text::SMALL_LIMIT).and_then(|t| serde_json::from_str::<Device>(&t).ok()) {
                Some(device) if device.id == id => self.devices.push(device),
                _ => self.unreadable += 1,
            }
        }
    }

    fn deletion_marks(&mut self, root: &Path) {
        for id in disk::names(root, "_trash") {
            if !text::is_ulid(&id) {
                continue;
            }
            let Some(mark) = disk::read_text(root, &format!("_trash/{id}/_deleted.json"), text::SMALL_LIMIT).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else {
                continue;
            };
            if mark["id"].as_str() == Some(id.as_str()) {
                let by = mark["deleted_by"].as_str().unwrap_or_default().to_string();
                self.deleted_by.insert(id, by);
            }
        }
    }

    fn is_deleted(&self, id: &str) -> bool {
        self.deleted_by.contains_key(id)
    }

    /// Marked deleted by the device that recorded it (marks and files arrive in any order)
    fn withdrawn(&self, seen: &SeenNote, me: &str) -> bool {
        seen.note.updated_by != me && self.deleted_by.get(&seen.note.id) == Some(&seen.note.updated_by)
    }
}

/// A note's transcript lines once its sidecar has arrived whole; None until then
fn arrived_lines(root: &Path, seen: &SeenNote) -> Option<Vec<Line>> {
    let Some(sidecar) = &seen.note.transcript else { return Some(Vec::new()) };
    // The name is made from the checked ID and hash, never taken from the note's text
    let expected = files::sidecar_name(&seen.note.id, &sidecar.sha256);
    if expected != sidecar.file {
        return None;
    }
    let bytes = disk::read(root, &joined(&seen.dir, &expected))?;
    if text::sha256(&bytes) != sidecar.sha256 {
        return None;
    }
    let (owner, lines) = files::parse_sidecar(std::str::from_utf8(&bytes).ok()?).ok()?;
    // NaN and infinity are outside the range too
    let in_range = |t: f64| (0.0..=LONGEST_RECORDING).contains(&t);
    if owner != seen.note.id || lines.iter().any(|l| !in_range(l.start) || !in_range(l.end)) {
        return None;
    }
    Some(lines)
}

fn is_later(a: &str, b: &str) -> bool {
    text::read_time(a) > text::read_time(b)
}

/// The time now, or a millisecond after `time` if this computer's clock has not reached it
pub(super) fn stamp_after(time: &str) -> String {
    let now = Utc::now();
    match text::read_time(time).map(|t| t + Duration::milliseconds(1)) {
        Some(after) if after > now => text::stamp(after),
        _ => text::stamp(now),
    }
}

/// `wanted`, or `wanted (2)`, `wanted (3)` and on while another folder has it (case ignored)
async fn unused_folder_name(conn: &mut SqliteConnection, wanted: &str, except: &str) -> sqlx::Result<String> {
    let mut candidate = wanted.to_string();
    let mut number = 1;
    loop {
        let clash: Option<i64> = sqlx::query_scalar("SELECT 1 FROM folders WHERE name = ? COLLATE NOCASE AND id <> ? LIMIT 1").bind(&candidate).bind(except).fetch_optional(&mut *conn).await?;
        if clash.is_none() {
            return Ok(candidate);
        }
        number += 1;
        candidate = format!("{wanted} ({number})");
    }
}

/// Whether the name in a folder file replaces the one this computer has
fn their_name_wins(file: &Folder, theirs: &str, ours: &str, ours_changed: &str, agreed: Option<&Base>, me: &str) -> bool {
    if theirs == ours {
        return false;
    }
    match agreed {
        // Not changed here since both last agreed
        Some(base) if base.name == ours => true,
        // Changed only here
        Some(base) if base.name == theirs => false,
        // Never read, and written by this computer (an earlier version): already ours
        None if file.updated_by == me => false,
        _ => is_later(&file.updated, ours_changed),
    }
}

fn same_place(a: &Base, b: &Base) -> bool {
    a.name == b.name && a.folder == b.folder
}

/// The person for a vault person ID: the one with that ID, or the one it was matched to
const PERSON_FOR_VAULT_ID: &str = "SELECT p.id FROM people p WHERE p.sync_id = ?1 OR p.id = (SELECT local_id FROM vault_imports WHERE kind = 'person' AND sync_id = ?1) LIMIT 1";

/// Which version of each file of a kind was last taken in
async fn taken_in(pool: &SqlitePool, kind: &str) -> sqlx::Result<HashMap<String, String>> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT sync_id, sha256 FROM vault_imports WHERE kind = ?").bind(kind).fetch_all(pool).await?;
    Ok(rows.into_iter().collect())
}

async fn note_taken_in<'e>(db: impl sqlx::SqliteExecutor<'e>, kind: &str, vault_id: &str, sha: &str, local_id: &str) -> sqlx::Result<()> {
    sqlx::query("INSERT OR REPLACE INTO vault_imports (kind, sync_id, sha256, local_id) VALUES (?, ?, ?, ?)").bind(kind).bind(vault_id).bind(sha).bind(local_id).execute(db).await?;
    Ok(())
}

/// One meeting from another device, stored whole
struct Arrival<'a> {
    seen: &'a SeenNote,
    lines: &'a [Line],
}

impl Arrival<'_> {
    /// Stores it in one transaction. True when the meeting is new here.
    async fn store(&self, pool: &SqlitePool) -> sqlx::Result<bool> {
        let mut tx = pool.begin().await?;
        let (meeting, is_new) = self.open_row(&mut tx).await?;
        self.put_lines(&mut tx, &meeting).await?;
        self.put_speakers(&mut tx, &meeting).await?;
        self.put_texts(&mut tx, &meeting).await?;
        self.close_row(&mut tx, &meeting).await?;
        tx.commit().await?;
        Ok(is_new)
    }

    /// The meeting's row, made or emptied of what the file replaces
    async fn open_row(&self, tx: &mut SqliteConnection) -> sqlx::Result<(String, bool)> {
        let note = &self.seen.note;
        let known: Option<String> = sqlx::query_scalar("SELECT id FROM meetings WHERE sync_id = ?").bind(&note.id).fetch_optional(&mut *tx).await?;
        if let Some(meeting) = known {
            // Another device's meeting is read-only in the library; clearing its origin lifts
            // that for this transaction, and `close_row` sets it again
            sqlx::query("UPDATE meetings SET origin_device = NULL, updated_at = ? WHERE id = ?").bind(&note.updated).bind(&meeting).execute(&mut *tx).await?;
            for part in MEETING_PARTS {
                sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {part} WHERE meeting_id = ?"))).bind(&meeting).execute(&mut *tx).await?;
            }
            return Ok((meeting, false));
        }
        let meeting = format!("meeting-{}", note.id);
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, sync_id, finalized_at, audio_state) VALUES (?, ?, ?, ?, ?, ?, 'none')")
            .bind(&meeting)
            .bind(title_or_untitled(&note.title))
            .bind(&note.created)
            .bind(&note.updated)
            .bind(&note.id)
            .bind(&note.updated)
            .execute(&mut *tx)
            .await?;
        Ok((meeting, true))
    }

    async fn put_lines(&self, tx: &mut SqliteConnection, meeting: &str) -> sqlx::Result<()> {
        let note = &self.seen.note;
        let start = text::read_time(note.started.as_deref().unwrap_or(&note.created));
        for (n, line) in self.lines.iter().enumerate() {
            let said_at = match start {
                Some(t) => text::stamp(t + Duration::milliseconds((line.start * 1000.0) as i64)),
                None => String::new(),
            };
            let length = if line.end > line.start { line.end - line.start } else { 0.0 };
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
                .bind(format!("transcript-{}-{n}", note.id))
                .bind(meeting)
                .bind(&line.text)
                .bind(said_at)
                .bind(line.start)
                .bind(line.end)
                .bind(length)
                .bind(line.speaker.map(|slot| format!("S{slot}")))
                .execute(&mut *tx)
                .await?;
        }
        Ok(())
    }

    async fn put_speakers(&self, tx: &mut SqliteConnection, meeting: &str) -> sqlx::Result<()> {
        let note = &self.seen.note;
        for speaker in &note.speakers {
            let by_id: Option<String> = match &speaker.person {
                Some(vault_id) => sqlx::query_scalar(PERSON_FOR_VAULT_ID).bind(vault_id).fetch_optional(&mut *tx).await?,
                None => None,
            };
            let person = match by_id {
                Some(found) => Some(found),
                None => sqlx::query_scalar("SELECT id FROM people WHERE name = ? COLLATE NOCASE").bind(text::one_line(&speaker.name, NAME_LIMIT)).fetch_optional(&mut *tx).await?,
            };
            sqlx::query("INSERT OR IGNORE INTO meeting_speakers (id, meeting_id, speaker_key, person_id, created_at) VALUES (?, ?, ?, ?, ?)")
                .bind(format!("speaker-{}-{}", note.id, speaker.slot))
                .bind(meeting)
                .bind(format!("S{}", speaker.slot))
                .bind(person)
                .bind(&note.created)
                .execute(&mut *tx)
                .await?;
        }
        Ok(())
    }

    /// The summary and the person's own notes, from the note's body
    async fn put_texts(&self, tx: &mut SqliteConnection, meeting: &str) -> sqlx::Result<()> {
        let note = &self.seen.note;
        let (summary, own_notes) = files::body_parts(&note.body);
        if let Some(markdown) = summary {
            let about = note.summary.as_ref();
            let made = about.and_then(|s| s.generated_at.clone()).unwrap_or_else(|| note.updated.clone());
            let metadata = about.and_then(|s| s.model.as_ref()).map(|model| serde_json::json!({ "model": model }).to_string());
            sqlx::query("INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, result, metadata) VALUES (?, 'completed', ?, ?, ?, ?)")
                .bind(meeting)
                .bind(&made)
                .bind(&made)
                .bind(serde_json::json!({ "markdown": markdown }).to_string())
                .bind(metadata)
                .execute(&mut *tx)
                .await?;
        }
        if let Some(markdown) = own_notes {
            sqlx::query("INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES (?, '[]', ?, ?)")
                .bind(meeting)
                .bind(markdown)
                .bind(&note.updated)
                .execute(&mut *tx)
                .await?;
        }
        Ok(())
    }

    async fn close_row(&self, tx: &mut SqliteConnection, meeting: &str) -> sqlx::Result<()> {
        let note = &self.seen.note;
        let thoughts = note.other_text("kind") == Some("thoughts");
        let mode = match note.mode.as_str() {
            "transcript_only" => "transcript_only",
            _ => "audio",
        };
        sqlx::query("UPDATE meetings SET origin_device = ?, kind = ?, mode = ? WHERE id = ?")
            .bind(&note.updated_by)
            .bind(thoughts.then_some("thoughts"))
            .bind(mode)
            .bind(meeting)
            .execute(&mut *tx)
            .await?;
        note_taken_in(&mut *tx, "note", &note.id, &self.seen.sha, meeting).await
    }
}

/// A meeting's title and folder as this computer has them
struct Placed {
    meeting: String,
    vault_id: String,
    title: String,
    /// The vault ID of its folder
    folder: Option<String>,
    origin: Option<String>,
    updated: String,
    /// Its folder's row here, to change it only if no one else has meanwhile
    folder_row: Option<String>,
}

type PlacedRow = (String, String, String, Option<String>, Option<String>, String, Option<String>);

impl From<PlacedRow> for Placed {
    fn from((meeting, vault_id, title, folder, origin, updated, folder_row): PlacedRow) -> Self {
        Placed { meeting, vault_id, title, folder, origin, updated, folder_row }
    }
}

/// One read of the library folder into the library
struct Reader<'a> {
    pool: &'a SqlitePool,
    root: &'a Path,
    me: &'a str,
    snap: &'a Snapshot,
    report: ReadReport,
}

impl Reader<'_> {
    async fn devices(&mut self) -> sqlx::Result<()> {
        for device in &self.snap.devices {
            if device.id == self.me {
                continue;
            }
            sqlx::query("INSERT OR REPLACE INTO vault_devices (id, name, platform) VALUES (?, ?, ?)")
                .bind(&device.id)
                .bind(text::one_line(&device.name, 40))
                .bind(text::one_line(&device.platform, 20))
                .execute(self.pool)
                .await?;
        }
        Ok(())
    }

    /// Folders deleted elsewhere, renamed elsewhere, new from elsewhere, or deleted here
    async fn folders(&mut self) -> sqlx::Result<()> {
        let agreed = db::bases(self.pool, "folder").await?;
        self.drop_folders_deleted_elsewhere().await?;
        let snap = self.snap;
        let mut live: Vec<&(String, Folder)> = snap.folders.iter().filter(|(_, f)| !snap.is_deleted(&f.id)).collect();
        live.sort_by(|a, b| a.1.id.cmp(&b.1.id));
        // Every device takes a folder's creation time from its file: colours follow that order
        for (_, file) in &live {
            sqlx::query("UPDATE folders SET created_at = ? WHERE sync_id = ? AND created_at <> ?").bind(&file.created).bind(&file.id).bind(&file.created).execute(self.pool).await?;
        }
        let renamed = self.take_renames(&live, &agreed).await?;
        // In the vault now, or known from it before: a file away for a moment keeps its ID taken
        let known: HashSet<&str> = snap.folders.iter().map(|(_, f)| f.id.as_str()).chain(agreed.keys().map(String::as_str)).collect();
        for (dir, file) in live {
            if !renamed.contains(&file.id) {
                self.settle_folder(dir, file, agreed.get(&file.id), &known).await?;
            }
        }
        Ok(())
    }

    /// A folder deleted on another device goes; its meetings stay, in no folder
    async fn drop_folders_deleted_elsewhere(&mut self) -> sqlx::Result<()> {
        for vault_id in self.snap.deleted_by.keys() {
            let row: Option<String> = sqlx::query_scalar("SELECT id FROM folders WHERE sync_id = ?").bind(vault_id).fetch_optional(self.pool).await?;
            if let Some(row) = row {
                let mut tx = self.pool.begin().await?;
                sqlx::query("UPDATE meetings SET folder_id = NULL WHERE folder_id = ?").bind(&row).execute(&mut *tx).await?;
                sqlx::query("DELETE FROM folders WHERE id = ?").bind(&row).execute(&mut *tx).await?;
                tx.commit().await?;
                self.report.folders_changed = true;
            }
            db::drop_base(self.pool, "folder", vault_id).await?;
        }
        Ok(())
    }

    /// Renames from other devices, all in one transaction, since a name one folder gives up may
    /// be another's new one: each winner first takes its vault ID as a name (no one can type
    /// it), then the first free form of its new name. Gives the folders renamed.
    async fn take_renames(&mut self, live: &[&(String, Folder)], agreed: &HashMap<String, Base>) -> sqlx::Result<HashSet<String>> {
        let mut tx = self.pool.begin().await?;
        let mut winners = Vec::new();
        for (_, file) in live {
            let theirs = text::one_line(&file.name, NAME_LIMIT);
            if theirs.is_empty() {
                continue;
            }
            let here: Option<(String, String, String)> = sqlx::query_as("SELECT id, name, CAST(updated_at AS TEXT) FROM folders WHERE sync_id = ?").bind(&file.id).fetch_optional(&mut *tx).await?;
            let Some((row, ours, ours_changed)) = here else { continue };
            if their_name_wins(file, &theirs, &ours, &ours_changed, agreed.get(&file.id), self.me) {
                sqlx::query("UPDATE folders SET name = ? WHERE id = ?").bind(&file.id).bind(&row).execute(&mut *tx).await?;
                winners.push((row, theirs, file));
            }
        }
        let mut renamed = HashSet::new();
        for (row, theirs, file) in winners {
            let name = unused_folder_name(&mut tx, &theirs, &row).await?;
            // A number added here makes this the later change, so it goes back to everyone
            let changed = if name == theirs { file.updated.clone() } else { stamp_after(&file.updated) };
            sqlx::query("UPDATE folders SET name = ?, updated_at = ? WHERE id = ?").bind(&name).bind(&changed).bind(&row).execute(&mut *tx).await?;
            db::set_base(&mut *tx, "folder", &file.id, &Base { name: theirs, folder: None, changed_at: file.updated.clone() }).await?;
            renamed.insert(file.id.clone());
            self.report.folders_changed = true;
        }
        tx.commit().await?;
        Ok(renamed)
    }

    async fn settle_folder(&mut self, dir: &str, file: &Folder, agreed: Option<&Base>, known: &HashSet<&str>) -> sqlx::Result<()> {
        let theirs = text::one_line(&file.name, NAME_LIMIT);
        if theirs.is_empty() {
            return Ok(());
        }
        let ours: Option<String> = sqlx::query_scalar("SELECT name FROM folders WHERE sync_id = ?").bind(&file.id).fetch_optional(self.pool).await?;
        let agreed_now = Base { name: theirs.clone(), folder: None, changed_at: file.updated.clone() };
        match (ours, agreed) {
            // A name changed here stays as it is: the writer puts it in the file
            (Some(ours), _) => {
                if ours == theirs || agreed.is_none() {
                    db::set_base(self.pool, "folder", &file.id, &agreed_now).await?;
                }
            }
            // Known before and gone from here: deleted on this computer, so the others are told
            (None, Some(_)) => self.tell_folder_deleted(dir, file).await?,
            (None, None) => {
                self.take_new_folder(file, &theirs, known).await?;
                self.report.folders_changed = true;
                // A number added here differs from this, so the writer sends it back
                db::set_base(self.pool, "folder", &file.id, &agreed_now).await?;
            }
        }
        Ok(())
    }

    async fn tell_folder_deleted(&mut self, dir: &str, file: &Folder) -> sqlx::Result<()> {
        let mark = Tombstone { id: file.id.clone(), deleted_at: text::now_stamp(), deleted_by: self.me.to_string(), folder_at_deletion: None }.render();
        let marked = disk::write(self.root, &format!("_trash/{}/_deleted.json", file.id), mark.as_bytes());
        if marked.and_then(|_| disk::remove(self.root, &format!("{dir}/_folder.json"))).is_err() {
            self.report.skipped += 1;
            return Ok(());
        }
        disk::remove_empty(self.root, dir);
        db::drop_base(self.pool, "folder", &file.id).await
    }

    /// A folder this computer has never had
    async fn take_new_folder(&mut self, file: &Folder, theirs: &str, known: &HashSet<&str>) -> sqlx::Result<()> {
        let same_name: Option<(String, Option<String>)> = sqlx::query_as("SELECT id, sync_id FROM folders WHERE name = ? COLLATE NOCASE").bind(theirs).fetch_optional(self.pool).await?;
        let not_in_vault = |vault_id: &Option<String>| vault_id.as_deref().is_none_or(|id| !known.contains(id));
        if let Some((row, vault_id)) = &same_name {
            if not_in_vault(vault_id) {
                // A folder of the same name not in the vault yet: from now on they are one. The
                // name is taken as the file has it, so its letter case is not a rename.
                sqlx::query("UPDATE folders SET sync_id = ?, created_at = ?, name = ? WHERE id = ?").bind(&file.id).bind(&file.created).bind(theirs).bind(row).execute(self.pool).await?;
                return Ok(());
            }
        }
        let mut name = theirs.to_string();
        // Two folders with one name: on every device, the one with the larger ID gets a number
        if let Some((row, Some(vault_id))) = &same_name {
            let mut conn = self.pool.acquire().await?;
            if vault_id.as_str() > file.id.as_str() {
                let other = unused_folder_name(&mut conn, theirs, "").await?;
                sqlx::query("UPDATE folders SET name = ?, updated_at = ? WHERE id = ?").bind(&other).bind(text::now_stamp()).bind(row).execute(&mut *conn).await?;
            } else {
                name = unused_folder_name(&mut conn, theirs, "").await?;
            }
        }
        let changed = if name == theirs { file.updated.clone() } else { stamp_after(&file.updated) };
        let row = format!("folder-{}", text::new_ulid(Utc::now().timestamp_millis() as u64));
        sqlx::query("INSERT INTO folders (id, name, created_at, updated_at, sync_id) VALUES (?, ?, ?, ?, ?)")
            .bind(row)
            .bind(&name)
            .bind(&file.created)
            .bind(changed)
            .bind(&file.id)
            .execute(self.pool)
            .await?;
        Ok(())
    }

    /// People from other devices. Someone whose name is already used here is that person.
    async fn people(&mut self) -> sqlx::Result<()> {
        self.drop_people_deleted_elsewhere().await?;
        let taken = taken_in(self.pool, "person").await?;
        for (file, sha) in &self.snap.people {
            let unchanged = taken.get(&file.id) == Some(sha);
            if file.updated_by == self.me || self.snap.is_deleted(&file.id) || unchanged {
                continue;
            }
            let name = text::one_line(&file.name, NAME_LIMIT);
            let own: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM people WHERE sync_id = ? AND origin_device IS NULL").bind(&file.id).fetch_one(self.pool).await?;
            if own > 0 || name.is_empty() {
                continue;
            }
            let row = self.take_person(file, &name).await?;
            note_taken_in(self.pool, "person", &file.id, sha, &row).await?;
        }
        Ok(())
    }

    /// Someone deleted by the device that added them goes, unless one of this computer's own
    /// meetings names them: then they stay, as this computer's own
    async fn drop_people_deleted_elsewhere(&mut self) -> sqlx::Result<()> {
        for (vault_id, by) in &self.snap.deleted_by {
            let row: Option<String> = sqlx::query_scalar("SELECT id FROM people WHERE sync_id = ? AND origin_device = ?").bind(vault_id).bind(by).fetch_optional(self.pool).await?;
            let Some(row) = row else { continue };
            let named_here: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM meeting_speakers ms JOIN meetings m ON m.id = ms.meeting_id WHERE ms.person_id = ? AND m.origin_device IS NULL")
                .bind(&row)
                .fetch_one(self.pool)
                .await?;
            let mut tx = self.pool.begin().await?;
            if named_here == 0 {
                sqlx::query("UPDATE meeting_speakers SET person_id = NULL WHERE person_id = ?").bind(&row).execute(&mut *tx).await?;
                sqlx::query("DELETE FROM people WHERE id = ?").bind(&row).execute(&mut *tx).await?;
            } else {
                sqlx::query("UPDATE people SET sync_id = NULL, origin_device = NULL WHERE id = ?").bind(&row).execute(&mut *tx).await?;
            }
            sqlx::query("DELETE FROM vault_imports WHERE kind = 'person' AND sync_id = ?").bind(vault_id).execute(&mut *tx).await?;
            tx.commit().await?;
        }
        Ok(())
    }

    /// Stores one person file. Gives the person's row.
    async fn take_person(&mut self, file: &Person, name: &str) -> sqlx::Result<String> {
        let notes = file.body.trim();
        let notes = (!notes.is_empty()).then(|| notes.to_string());
        let by_name: Option<String> = sqlx::query_scalar("SELECT id FROM people WHERE name = ? COLLATE NOCASE").bind(name).fetch_optional(self.pool).await?;
        let from_them: Option<String> = sqlx::query_scalar("SELECT id FROM people WHERE sync_id = ? AND origin_device IS NOT NULL").bind(&file.id).fetch_optional(self.pool).await?;
        if let Some(row) = from_them {
            // Renamed on their device, unless the new name is someone else's here
            if by_name.as_deref().is_none_or(|other| other == row) {
                sqlx::query("UPDATE people SET name = ?, notes = ?, updated_at = ? WHERE id = ?").bind(name).bind(&notes).bind(&file.updated).bind(&row).execute(self.pool).await?;
            }
            return Ok(row);
        }
        if let Some(row) = by_name {
            return Ok(row);
        }
        let row = format!("person-{}", file.id);
        sqlx::query("INSERT INTO people (id, name, notes, created_at, updated_at, sync_id, origin_device) VALUES (?, ?, ?, ?, ?, ?, ?)")
            .bind(&row)
            .bind(name)
            .bind(&notes)
            .bind(&file.created)
            .bind(&file.updated)
            .bind(&file.id)
            .bind(&file.updated_by)
            .execute(self.pool)
            .await?;
        Ok(row)
    }

    async fn remove_meeting(&self, row: &str, vault_id: &str) -> sqlx::Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("UPDATE meetings SET origin_device = NULL WHERE id = ?").bind(row).execute(&mut *tx).await?;
        for part in MEETING_PARTS {
            sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {part} WHERE meeting_id = ?"))).bind(row).execute(&mut *tx).await?;
        }
        sqlx::query("DELETE FROM meetings WHERE id = ?").bind(row).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM vault_imports WHERE kind = 'note' AND sync_id = ?").bind(vault_id).execute(&mut *tx).await?;
        sqlx::query("DELETE FROM vault_base WHERE kind = 'filing' AND sync_id = ?").bind(vault_id).execute(&mut *tx).await?;
        tx.commit().await
    }

    async fn notes(&mut self) -> sqlx::Result<()> {
        let snap = self.snap;
        let me = self.me;
        let taken = taken_in(self.pool, "note").await?;
        let rows: Vec<(String, String, Option<String>)> = sqlx::query_as("SELECT sync_id, id, origin_device FROM meetings WHERE sync_id IS NOT NULL").fetch_all(self.pool).await?;
        let here: HashMap<String, (String, Option<String>)> = rows.into_iter().map(|(vault_id, row, origin)| (vault_id, (row, origin))).collect();

        // Only the device that recorded a meeting deletes it
        for (vault_id, (row, origin)) in &here {
            let Some(origin) = origin else { continue };
            let marked_by_recorder = snap.deleted_by.get(vault_id) == Some(origin);
            let file_still_counts = snap.notes.get(vault_id).is_some_and(|seen| !snap.withdrawn(seen, me));
            if marked_by_recorder && !file_still_counts {
                self.remove_meeting(row, vault_id).await?;
                self.report.removed += 1;
                self.report.changed.push(row.clone());
            }
        }

        let mut arrived: Vec<&SeenNote> = snap.notes.values().filter(|seen| !snap.withdrawn(seen, me)).collect();
        arrived.sort_by(|a, b| a.note.id.cmp(&b.note.id));
        for seen in arrived {
            let known = here.get(&seen.note.id);
            // This computer's own (its writer keeps it), or one of its own deleted here
            let ours = seen.note.updated_by == me || known.is_some_and(|(_, origin)| origin.is_none());
            let unchanged = known.is_some() && taken.get(&seen.note.id) == Some(&seen.sha);
            if ours || unchanged {
                continue;
            }
            let Some(lines) = arrived_lines(self.root, seen) else {
                self.report.waiting += 1;
                continue;
            };
            // A meeting that cannot be stored never holds up the others
            match (Arrival { seen, lines: &lines }).store(self.pool).await {
                Ok(is_new) => {
                    if is_new {
                        self.report.added += 1;
                    } else {
                        self.report.updated += 1;
                    }
                    let row = known.map(|(row, _)| row.clone()).unwrap_or_else(|| format!("meeting-{}", seen.note.id));
                    self.report.changed.push(row);
                }
                Err(e) => {
                    eprintln!("vault: a meeting from another device could not be stored: {e}");
                    self.report.skipped += 1;
                }
            }
        }
        Ok(())
    }

    /// Speakers stored before their person's file arrived are given that person now
    async fn link_waiting_speakers(&mut self) -> sqlx::Result<()> {
        let waiting: Vec<(String, String, String, String)> = sqlx::query_as(
            "SELECT ms.id, ms.speaker_key, m.sync_id, m.id FROM meeting_speakers ms JOIN meetings m ON m.id = ms.meeting_id
             WHERE ms.person_id IS NULL AND m.origin_device IS NOT NULL AND m.sync_id IS NOT NULL",
        )
        .fetch_all(self.pool)
        .await?;
        for (speaker_row, slot_key, vault_id, meeting) in waiting {
            let Some(seen) = self.snap.notes.get(&vault_id) else { continue };
            let Some(speaker) = seen.note.speakers.iter().find(|s| format!("S{}", s.slot) == slot_key) else { continue };
            let Some(person) = speaker.person.as_ref() else { continue };
            if self.snap.is_deleted(person) {
                continue;
            }
            let row: Option<String> = sqlx::query_scalar(PERSON_FOR_VAULT_ID).bind(person).fetch_optional(self.pool).await?;
            if let Some(row) = row {
                sqlx::query("UPDATE meeting_speakers SET person_id = ? WHERE id = ?").bind(row).bind(speaker_row).execute(self.pool).await?;
                self.report.changed.push(meeting);
            }
        }
        Ok(())
    }

    /// Since when each of this computer's notes has been in each directory it was written to
    async fn placed_since(&self) -> sqlx::Result<HashMap<(String, String), String>> {
        let written: Vec<(String, String, String)> = sqlx::query_as("SELECT sync_id, rel_path, exported_at FROM sync_state WHERE kind IN ('note', 'sidecar')").fetch_all(self.pool).await?;
        let mut since: HashMap<(String, String), String> = HashMap::new();
        for (vault_id, rel, at) in written {
            let dir = match rel.rsplit_once('/') {
                Some((dir, _)) => dir.to_string(),
                None => String::new(),
            };
            match since.get_mut(&(vault_id.clone(), dir.clone())) {
                Some(first) if is_later(first, &at) => *first = at,
                Some(_) => {}
                None => {
                    since.insert((vault_id, dir), at);
                }
            }
        }
        Ok(since)
    }

    /// Titles and folders: each goes to whoever changed it last (section 9a)
    async fn filing(&mut self) -> sqlx::Result<()> {
        let agreed = db::bases(self.pool, "filing").await?;
        let folder_rows: HashMap<String, String> = sqlx::query_as::<_, (String, String)>("SELECT sync_id, id FROM folders WHERE sync_id IS NOT NULL").fetch_all(self.pool).await?.into_iter().collect();
        let since = self.placed_since().await?;
        let rows: Vec<PlacedRow> = sqlx::query_as(
            "SELECT m.id, m.sync_id, m.title, f.sync_id, m.origin_device, CAST(m.updated_at AS TEXT), m.folder_id
             FROM meetings m LEFT JOIN folders f ON f.id = m.folder_id WHERE m.sync_id IS NOT NULL AND m.delete_requested_at IS NULL ORDER BY m.sync_id",
        )
        .fetch_all(self.pool)
        .await?;
        for row in rows {
            self.settle_filing(Placed::from(row), &agreed, &folder_rows, &since).await?;
        }
        Ok(())
    }

    /// A folder ID, unless that folder has been deleted anywhere
    fn living(&self, folder: Option<String>) -> Option<String> {
        folder.filter(|f| !self.snap.is_deleted(f))
    }

    async fn settle_filing(&mut self, row: Placed, agreed: &HashMap<String, Base>, folder_rows: &HashMap<String, String>, since: &HashMap<(String, String), String>) -> sqlx::Result<()> {
        let snap = self.snap;
        let ours = Base { name: title_or_untitled(&row.title), folder: row.folder.clone(), changed_at: String::new() };
        // A folder deleted anywhere is no folder: its going is no change made here
        let base: Option<Base> = agreed.get(&row.vault_id).map(|b| Base { folder: self.living(b.folder.clone()), ..b.clone() });
        let note = if row.origin.is_some() { snap.notes.get(&row.vault_id) } else { None };
        let changed_here = base.as_ref().is_some_and(|b| !same_place(b, &ours));

        let theirs = if let Some(file) = snap.filings.get(&row.vault_id) {
            Some(Base { name: title_or_untitled(&file.title), folder: self.living(file.folder.clone()), changed_at: file.updated.clone() })
        } else if let Some(seen) = note {
            // A filing file read before and away now undoes nothing; what a note says carries
            // no time, since moving a note does not change it
            let set_by_file = base.as_ref().is_some_and(|b| !b.changed_at.is_empty());
            let folder = if seen.folder_unknown { ours.folder.clone() } else { self.living(seen.folder.clone()) };
            (!set_by_file).then(|| Base { name: title_or_untitled(&seen.note.title), folder, changed_at: String::new() })
        } else {
            None
        };

        let Some(theirs) = theirs else {
            if row.origin.is_some() {
                if changed_here {
                    let after = [base.as_ref().map(|b| b.changed_at.as_str()), note.map(|n| n.note.updated.as_str())];
                    self.publish_filing(&row.vault_id, &ours, &after).await?;
                }
            } else if base.is_none() || changed_here {
                // This computer's own, set nowhere else: its note says it. Remember when it changed.
                let changed_at = if changed_here { text::now_stamp() } else { String::new() };
                db::set_base(self.pool, "filing", &row.vault_id, &Base { changed_at, ..ours }).await?;
            }
            return Ok(());
        };

        if same_place(&theirs, &ours) {
            if base.as_ref() != Some(&theirs) {
                db::set_base(self.pool, "filing", &row.vault_id, &theirs).await?;
            }
            return Ok(());
        }

        // Never compared before: this computer's own note says what it last told the others,
        // and a directory it moved into after their change counts as a change made here
        let base = base.or_else(|| {
            let seen = snap.notes.get(&row.vault_id).filter(|n| row.origin.is_none() && n.note.updated_by == self.me)?;
            let moved_after = since.get(&(row.vault_id.clone(), seen.dir.clone())).is_some_and(|at| is_later(at, &theirs.changed_at));
            let folder = match () {
                _ if moved_after => theirs.folder.clone(),
                _ if seen.folder_unknown => ours.folder.clone(),
                _ => self.living(seen.folder.clone()),
            };
            Some(Base { name: title_or_untitled(&seen.note.title), folder, changed_at: String::new() })
        });

        // Title and folder each go to whoever changed them. Changed on both sides, the change
        // made here is the one being written now, so it is the latest.
        let merged = match &base {
            Some(b) if is_later(&b.changed_at, &theirs.changed_at) => ours.clone(),
            Some(b) => Base {
                name: (if ours.name != b.name { &ours.name } else { &theirs.name }).clone(),
                folder: (if ours.folder != b.folder { &ours.folder } else { &theirs.folder }).clone(),
                changed_at: String::new(),
            },
            None => {
                if row.origin.is_some() || is_later(&theirs.changed_at, &row.updated) {
                    theirs.clone()
                } else {
                    ours.clone()
                }
            }
        };

        if !same_place(&merged, &ours) {
            let folder_row = match &merged.folder {
                None => None,
                // Its folder has not arrived yet: a later run tries again
                Some(vault_id) => match folder_rows.get(vault_id) {
                    Some(local) => Some(local.clone()),
                    None => return Ok(()),
                },
            };
            // Only if no one changed it here meanwhile; if so, the next run sees that
            let stored = sqlx::query("UPDATE meetings SET title = ?, folder_id = ? WHERE id = ? AND title = ? AND folder_id IS ?")
                .bind(&merged.name)
                .bind(folder_row)
                .bind(&row.meeting)
                .bind(&row.title)
                .bind(&row.folder_row)
                .execute(self.pool)
                .await?;
            if stored.rows_affected() == 0 {
                return Ok(());
            }
            self.report.changed.push(row.meeting.clone());
            self.report.updated += 1;
        }

        if same_place(&merged, &theirs) {
            db::set_base(self.pool, "filing", &row.vault_id, &theirs).await
        } else {
            let after = [Some(theirs.changed_at.as_str()), base.as_ref().map(|b| b.changed_at.as_str()), note.map(|n| n.note.updated.as_str())];
            self.publish_filing(&row.vault_id, &merged, &after).await
        }
    }

    /// Writes a title and folder set here for the other devices, stamped after each time it
    /// replaces (even when this computer's clock is behind) so the latest change wins
    async fn publish_filing(&mut self, vault_id: &str, place: &Base, after: &[Option<&str>]) -> sqlx::Result<()> {
        let mut at = stamp_after("");
        for time in after.iter().flatten() {
            at = at.max(stamp_after(time));
        }
        let file = Filing { quire: text::LEVEL, id: vault_id.to_string(), title: place.name.clone(), folder: place.folder.clone(), updated: at.clone(), updated_by: self.me.to_string() };
        if disk::write(self.root, &format!("_filing/{vault_id}.json"), file.render().as_bytes()).is_err() {
            self.report.skipped += 1;
            return Ok(());
        }
        db::set_base(self.pool, "filing", vault_id, &Base { name: place.name.clone(), folder: place.folder.clone(), changed_at: at }).await?;
        self.report.filed += 1;
        Ok(())
    }
}

/// Puts this device's file in the library folder, under a general name, for the "recorded on"
/// labels on the other devices
pub fn announce(root: &Path, me: &str) {
    let rel = format!("_devices/{me}.json");
    let wanted = Device::this_computer(me).render();
    if disk::read(root, &rel).is_some_and(|bytes| bytes == wanted.as_bytes()) {
        return;
    }
    if let Err(e) = disk::write(root, &rel, wanted.as_bytes()) {
        eprintln!("vault: this computer's device file could not be written ({:?})", e.kind());
    }
}

/// What joining the library at a folder would do, shown before it is turned on
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Preview {
    /// A Chatterleaf library is already there
    pub found: bool,
    /// Meetings there that this computer does not have
    pub to_add: usize,
    /// Meetings here that the library there does not have
    pub to_share: usize,
    /// Folders with the same name on both sides, which become one
    pub to_combine: usize,
    /// Another library is in use now, and this one replaces it
    pub leaves_current: bool,
    /// A library is there but iCloud has not downloaded its marker yet
    pub downloading: bool,
}

pub(super) async fn snapshot(root: &Path) -> Snapshot {
    let root = root.to_path_buf();
    // Reading may wait while a cloud drive downloads a file
    tokio::task::spawn_blocking(move || Snapshot::take(&root)).await.unwrap_or_default()
}

pub async fn preview(pool: &SqlitePool, root: &Path, found: bool) -> sqlx::Result<Preview> {
    let snap = if found { snapshot(root).await } else { Snapshot::default() };
    let meetings: Vec<(Option<String>, Option<String>)> = sqlx::query_as("SELECT sync_id, origin_device FROM meetings WHERE delete_requested_at IS NULL").fetch_all(pool).await?;
    let folders: Vec<(String, Option<String>)> = sqlx::query_as("SELECT name, sync_id FROM folders").fetch_all(pool).await?;
    let here: HashSet<&str> = meetings.iter().filter_map(|(vault_id, _)| vault_id.as_deref()).collect();
    let me = db::settings(pool).await?.device_id.unwrap_or_default();
    // This computer's own that are not here were deleted here: they do not come back
    let to_add = snap.notes.iter().filter(|(id, seen)| !here.contains(id.as_str()) && seen.note.updated_by != me && !snap.withdrawn(seen, &me)).count();
    let to_share = meetings
        .iter()
        .filter(|(vault_id, origin)| origin.is_none() && !vault_id.as_ref().is_some_and(|id| snap.notes.contains_key(id)))
        .count();
    let matches = |name: &str, vault_id: Option<&str>| {
        let folded = text::folded(name);
        snap.folders.iter().any(|(_, file)| vault_id != Some(file.id.as_str()) && !snap.is_deleted(&file.id) && text::folded(&file.name) == folded)
    };
    let to_combine = folders.iter().filter(|(name, vault_id)| matches(name, vault_id.as_deref())).count();
    Ok(Preview { found, to_add, to_share, to_combine, leaves_current: false, downloading: false })
}

/// Reads the library folder at `root` (already known to be one) into the library
pub async fn read_vault(pool: &SqlitePool, root: &Path, me: &str) -> sqlx::Result<ReadReport> {
    let snap = snapshot(root).await;
    let mut reader = Reader { pool, root, me, snap: &snap, report: ReadReport { skipped: snap.unreadable, ..Default::default() } };
    db::give_ids(pool).await?;
    reader.devices().await?;
    reader.folders().await?;
    reader.people().await?;
    reader.notes().await?;
    reader.link_waiting_speakers().await?;
    reader.filing().await?;
    let mut report = reader.report;
    report.changed.sort();
    report.changed.dedup();
    Ok(report)
}
