//! Reading what other devices wrote into this computer's library (sync-format.md sections 9 to
//! 12). A note has one writer, the device that recorded it, so its contents are copied in whole
//! and stay read-only here. Titles and folders can be changed on any device: the latest change
//! wins, and a change made here is written back as a filing file.
//!
//! Every file is untrusted: read with a size cap, checked, and passed over when it does not
//! parse. Nothing is removed because a file is missing, only because a deletion mark says so.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

use super::db::{self, Base};
use super::disk;
use super::files::{self, Device, Filing, Folder, Line, Note, Person, Tombstone};
use super::text;

/// Longer than a day is not a real recording
const LONGEST: f64 = 86_400.0;
const TITLE_CHARS: usize = 500;
const NAME_CHARS: usize = 80;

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

struct Found {
    note: Note,
    dir: String,
    folder: Option<String>,
    /// Its directory has no readable folder file yet (on its way, or deleted)
    folder_unknown: bool,
    sha: String,
}

/// Everything readable in the vault at one moment
#[derive(Default)]
struct Vault {
    folders: Vec<(String, Folder)>,
    notes: HashMap<String, Found>,
    people: Vec<(Person, String)>,
    filing: HashMap<String, Filing>,
    devices: Vec<Device>,
    /// Deleted things, and the device that deleted each
    marks: HashMap<String, String>,
    skipped: usize,
}

fn clean_title(t: &str) -> String {
    Some(text::one_line(t, TITLE_CHARS)).filter(|t| !t.is_empty()).unwrap_or_else(|| "Untitled".into())
}

fn look(root: &Path) -> Vault {
    let mut v = Vault::default();
    let mut dirs: Vec<(String, Option<String>)> = vec![(String::new(), None)];
    for dir in disk::folder_dirs(root) {
        // A missing or unreadable folder file says nothing: it may be on its way
        let file = disk::read_text(root, &format!("{dir}/_folder.json"), text::SMALL_LIMIT).and_then(|t| Folder::parse(&t).ok());
        let id = file.as_ref().map(|f| f.id.clone());
        if let Some(f) = file {
            if !v.folders.iter().any(|(_, k)| k.id == f.id) {
                v.folders.push((dir.clone(), f));
            }
        }
        dirs.push((dir, id));
    }
    for (dir, folder) in dirs {
        for name in disk::names(root, &dir) {
            let Some(id) = name.strip_suffix(".md").filter(|id| text::is_ulid(id)) else { continue };
            let rel = if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
            let parsed = disk::read_text(root, &rel, text::NOTE_LIMIT).and_then(|t| Note::parse(&t).ok().map(|n| (n, text::sha256(t.as_bytes()))));
            let Some((note, sha)) = parsed.filter(|(n, _)| n.id == id && text::is_device(&n.updated_by)) else {
                v.skipped += 1;
                continue;
            };
            // In two places while its recorder moves it: the newer copy counts
            if v.notes.get(id).is_none_or(|k| (note.rev, &note.updated) > (k.note.rev, &k.note.updated)) {
                v.notes.insert(id.to_string(), Found { note, dir: dir.clone(), folder: folder.clone(), folder_unknown: folder.is_none() && !dir.is_empty(), sha });
            }
        }
    }
    for name in disk::names(root, "_people") {
        let Some(id) = name.strip_suffix(".md").filter(|id| text::is_ulid(id)) else { continue };
        match disk::read_text(root, &format!("_people/{name}"), text::PERSON_LIMIT).and_then(|t| Person::parse(&t).ok().map(|p| (p, text::sha256(t.as_bytes())))) {
            Some((p, sha)) if p.id == id => v.people.push((p, sha)),
            _ => v.skipped += 1,
        }
    }
    for name in disk::names(root, "_filing") {
        let Some(id) = name.strip_suffix(".json").filter(|id| text::is_ulid(id)) else { continue };
        let file = disk::read_text(root, &format!("_filing/{name}"), text::SMALL_LIMIT).and_then(|t| serde_json::from_str::<Filing>(&t).ok());
        match file {
            Some(f) if f.id == id && text::read_time(&f.updated).is_some() && f.folder.as_deref().is_none_or(text::is_ulid) && !text::one_line(&f.title, TITLE_CHARS).is_empty() => {
                v.filing.insert(id.to_string(), f);
            }
            _ => v.skipped += 1,
        }
    }
    for name in disk::names(root, "_devices") {
        let Some(id) = name.strip_suffix(".json").filter(|id| text::is_device(id)) else { continue };
        match disk::read_text(root, &format!("_devices/{name}"), text::SMALL_LIMIT).and_then(|t| serde_json::from_str::<Device>(&t).ok()) {
            Some(d) if d.id == id => v.devices.push(d),
            _ => v.skipped += 1,
        }
    }
    for id in disk::names(root, "_trash").into_iter().filter(|id| text::is_ulid(id)) {
        let mark = disk::read_text(root, &format!("_trash/{id}/_deleted.json"), text::SMALL_LIMIT).and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
        if let Some(mark) = mark.filter(|m| m["id"] == id.as_str()) {
            let by = mark["deleted_by"].as_str().unwrap_or_default().to_string();
            v.marks.insert(id, by);
        }
    }
    v
}

/// A note's transcript lines, when its sidecar has arrived whole; None while it has not
fn lines_of(root: &Path, f: &Found) -> Option<Vec<Line>> {
    let Some(t) = &f.note.transcript else { return Some(Vec::new()) };
    // The file name comes from the checked ID and hash, never from the note's own text
    let name = files::sidecar_name(&f.note.id, &t.sha256);
    if name != t.file {
        return None;
    }
    let rel = if f.dir.is_empty() { name } else { format!("{}/{name}", f.dir) };
    let bytes = disk::read(root, &rel)?;
    if text::sha256(&bytes) != t.sha256 {
        return None;
    }
    let (owner, lines) = files::parse_sidecar(std::str::from_utf8(&bytes).ok()?).ok()?;
    let sane = |n: f64| n.is_finite() && (0.0..=LONGEST).contains(&n);
    (owner == f.note.id && lines.iter().all(|l| sane(l.start) && sane(l.end))).then_some(lines)
}

fn later(a: &str, b: &str) -> bool {
    text::read_time(a) > text::read_time(b)
}

/// Now, or just after `time` when this computer's clock is behind it
fn just_after(time: &str) -> String {
    let next = text::read_time(time).map(|t| t + chrono::Duration::milliseconds(1));
    text::stamp(next.into_iter().chain([Utc::now()]).max().unwrap_or_else(Utc::now))
}

/// `name`, or `name (2)` and on when another folder here has it (case ignored)
async fn free_folder_name(db: &mut sqlx::SqliteConnection, name: &str, except: &str) -> sqlx::Result<String> {
    for n in 1.. {
        let candidate = if n == 1 { name.to_string() } else { format!("{name} ({n})") };
        let taken: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM folders WHERE name = ? COLLATE NOCASE AND id <> ?").bind(&candidate).bind(except).fetch_one(&mut *db).await?;
        if taken == 0 {
            return Ok(candidate);
        }
    }
    unreachable!()
}

async fn devices(pool: &SqlitePool, me: &str, v: &Vault) -> sqlx::Result<()> {
    for d in v.devices.iter().filter(|d| d.id != me) {
        sqlx::query("INSERT OR REPLACE INTO vault_devices (id, name, platform) VALUES (?, ?, ?)")
            .bind(&d.id)
            .bind(text::one_line(&d.name, 40))
            .bind(text::one_line(&d.platform, 20))
            .execute(pool)
            .await?;
    }
    Ok(())
}

/// Folders: deleted elsewhere, renamed elsewhere, new from elsewhere, or deleted here
async fn folders(pool: &SqlitePool, root: &Path, me: &str, v: &Vault, report: &mut ReadReport) -> sqlx::Result<()> {
    let agreed = db::bases(pool, "folder").await?;
    // In the vault now, or known from it: a file away for a moment does not free its ID
    let in_vault: HashSet<&str> = v.folders.iter().map(|(_, f)| f.id.as_str()).chain(agreed.keys().map(String::as_str)).collect();

    // Deleted on another device: the folder goes, its meetings stay, unfiled
    for id in v.marks.keys() {
        let local: Option<String> = sqlx::query_scalar("SELECT id FROM folders WHERE sync_id = ?").bind(id).fetch_optional(pool).await?;
        if let Some(local) = local {
            let mut tx = pool.begin().await?;
            sqlx::query("UPDATE meetings SET folder_id = NULL WHERE folder_id = ?").bind(&local).execute(&mut *tx).await?;
            sqlx::query("DELETE FROM folders WHERE id = ?").bind(&local).execute(&mut *tx).await?;
            tx.commit().await?;
            report.folders_changed = true;
        }
        db::drop_base(pool, "folder", id).await?;
    }

    let mut live: Vec<&(String, Folder)> = v.folders.iter().filter(|(_, f)| !v.marks.contains_key(&f.id)).collect();
    live.sort_by(|a, b| a.1.id.cmp(&b.1.id));
    // The file's creation time is every device's word: folder colours follow that order
    for (_, f) in &live {
        sqlx::query("UPDATE folders SET created_at = ? WHERE sync_id = ? AND created_at <> ?").bind(&f.created).bind(&f.id).bind(&f.created).execute(pool).await?;
    }

    // Renames from elsewhere go in together: a name one folder gives up may be another's new one.
    // Each first takes a name no one can type (its vault ID), then its free name.
    let mut renamed: HashSet<&str> = HashSet::new();
    let mut tx = pool.begin().await?;
    let mut winners: Vec<(String, String, &Folder)> = Vec::new();
    for (_, f) in &live {
        let name = text::one_line(&f.name, NAME_CHARS);
        let local: Option<(String, String, String)> = sqlx::query_as("SELECT id, name, CAST(updated_at AS TEXT) FROM folders WHERE sync_id = ?").bind(&f.id).fetch_optional(&mut *tx).await?;
        let Some((local_id, here, changed)) = local.filter(|_| !name.is_empty()) else { continue };
        let theirs = match agreed.get(&f.id) {
            _ if here == name => false,
            Some(b) if b.name == here => true,
            Some(b) if b.name == name => false,
            // Never read before and written by this computer (an older version): its own
            None if f.updated_by == me => false,
            _ => later(&f.updated, &changed),
        };
        if theirs {
            sqlx::query("UPDATE folders SET name = ? WHERE id = ?").bind(&f.id).bind(&local_id).execute(&mut *tx).await?;
            winners.push((local_id, name, f));
        }
    }
    for (local_id, name, f) in winners {
        let free = free_folder_name(&mut tx, &name, &local_id).await?;
        // A number added here goes back to everyone as the later change
        let at = if free == name { f.updated.clone() } else { just_after(&f.updated) };
        sqlx::query("UPDATE folders SET name = ?, updated_at = ? WHERE id = ?").bind(&free).bind(&at).bind(&local_id).execute(&mut *tx).await?;
        db::set_base(&mut *tx, "folder", &f.id, &Base { name, folder: None, changed_at: f.updated.clone() }).await?;
        renamed.insert(&f.id);
        report.folders_changed = true;
    }
    tx.commit().await?;

    for (dir, f) in live {
        if renamed.contains(f.id.as_str()) {
            continue;
        }
        let name = text::one_line(&f.name, NAME_CHARS);
        if name.is_empty() {
            continue;
        }
        let local: Option<String> = sqlx::query_scalar("SELECT name FROM folders WHERE sync_id = ?").bind(&f.id).fetch_optional(pool).await?;
        let base = agreed.get(&f.id);
        match local {
            // A name changed here stays; the writer puts it in the file
            Some(here) => {
                if here == name || base.is_none() {
                    db::set_base(pool, "folder", &f.id, &Base { name, folder: None, changed_at: f.updated.clone() }).await?;
                }
            }
            // Known before and gone here: deleted on this computer, so the others are told
            None if base.is_some() => {
                let mark = Tombstone { id: f.id.clone(), deleted_at: text::now_stamp(), deleted_by: me.to_string(), folder_at_deletion: None }.render();
                let told = disk::write(root, &format!("_trash/{}/_deleted.json", f.id), mark.as_bytes()).and_then(|_| disk::remove(root, &format!("{dir}/_folder.json")));
                if told.is_ok() {
                    disk::remove_empty(root, dir);
                    db::drop_base(pool, "folder", &f.id).await?;
                } else {
                    report.skipped += 1;
                }
            }
            None => {
                let same: Option<(String, Option<String>)> = sqlx::query_as("SELECT id, sync_id FROM folders WHERE name = ? COLLATE NOCASE").bind(&name).fetch_optional(pool).await?;
                match same {
                    // The same name, and that folder not in the vault yet: one folder from now on
                    Some((id, sync)) if sync.as_deref().is_none_or(|s| !in_vault.contains(s)) => {
                        // Written as the file writes it, so the case does not count as a rename
                        sqlx::query("UPDATE folders SET sync_id = ?, created_at = ?, name = ? WHERE id = ?").bind(&f.id).bind(&f.created).bind(&name).bind(&id).execute(pool).await?;
                    }
                    other => {
                        let mut here = name.clone();
                        // Two folders, one name: the larger ID gets a number, on every device
                        if let Some((id, Some(sync))) = other {
                            let mut conn = pool.acquire().await?;
                            if sync > f.id {
                                let free = free_folder_name(&mut conn, &name, "").await?;
                                sqlx::query("UPDATE folders SET name = ?, updated_at = ? WHERE id = ?").bind(&free).bind(text::now_stamp()).bind(&id).execute(&mut *conn).await?;
                            } else {
                                here = free_folder_name(&mut conn, &name, "").await?;
                            }
                        }
                        let at = if here == name { f.updated.clone() } else { just_after(&f.updated) };
                        sqlx::query("INSERT INTO folders (id, name, created_at, updated_at, sync_id) VALUES (?, ?, ?, ?, ?)")
                            .bind(format!("folder-{}", text::new_ulid(Utc::now().timestamp_millis() as u64)))
                            .bind(&here)
                            .bind(&f.created)
                            .bind(at)
                            .bind(&f.id)
                            .execute(pool)
                            .await?;
                    }
                }
                report.folders_changed = true;
                // A number added here differs from this base, so it is written back
                db::set_base(pool, "folder", &f.id, &Base { name, folder: None, changed_at: f.updated.clone() }).await?;
            }
        }
    }
    Ok(())
}

async fn read_before(pool: &SqlitePool, kind: &str) -> sqlx::Result<HashMap<String, String>> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT sync_id, sha256 FROM vault_imports WHERE kind = ?").bind(kind).fetch_all(pool).await?;
    Ok(rows.into_iter().collect())
}

async fn remember<'e>(db: impl sqlx::SqliteExecutor<'e>, kind: &str, id: &str, sha: &str, local: &str) -> sqlx::Result<()> {
    sqlx::query("INSERT OR REPLACE INTO vault_imports (kind, sync_id, sha256, local_id) VALUES (?, ?, ?, ?)").bind(kind).bind(id).bind(sha).bind(local).execute(db).await?;
    Ok(())
}

const PERSON_BY_VAULT_ID: &str = "SELECT p.id FROM people p WHERE p.sync_id = ?1 OR p.id = (SELECT local_id FROM vault_imports WHERE kind = 'person' AND sync_id = ?1) LIMIT 1";

/// People from other devices. One whose name is already used here is the same person.
async fn people(pool: &SqlitePool, me: &str, v: &Vault) -> sqlx::Result<()> {
    // Deleted by the device that added them. One this computer's own meetings name stays, as its own.
    for (id, by) in &v.marks {
        let gone: Option<String> = sqlx::query_scalar("SELECT id FROM people WHERE sync_id = ? AND origin_device = ?").bind(id).bind(by).fetch_optional(pool).await?;
        let Some(person) = gone else { continue };
        let used: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM meeting_speakers ms JOIN meetings m ON m.id = ms.meeting_id WHERE ms.person_id = ? AND m.origin_device IS NULL")
            .bind(&person)
            .fetch_one(pool)
            .await?;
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
    for (p, sha) in &v.people {
        if p.updated_by == me || v.marks.contains_key(&p.id) || seen.get(&p.id) == Some(sha) {
            continue;
        }
        let ours: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM people WHERE sync_id = ? AND origin_device IS NULL").bind(&p.id).fetch_one(pool).await?;
        let name = text::one_line(&p.name, NAME_CHARS);
        if ours > 0 || name.is_empty() {
            continue;
        }
        let notes = Some(p.body.trim().to_string()).filter(|n| !n.is_empty());
        let same: Option<String> = sqlx::query_scalar("SELECT id FROM people WHERE name = ? COLLATE NOCASE").bind(&name).fetch_optional(pool).await?;
        let theirs: Option<String> = sqlx::query_scalar("SELECT id FROM people WHERE sync_id = ? AND origin_device IS NOT NULL").bind(&p.id).fetch_optional(pool).await?;
        let local = match (theirs, same) {
            (Some(id), other) => {
                // Renamed there, unless the new name is another person's here
                if other.as_deref().is_none_or(|o| o == id) {
                    sqlx::query("UPDATE people SET name = ?, notes = ?, updated_at = ? WHERE id = ?").bind(&name).bind(&notes).bind(&p.updated).bind(&id).execute(pool).await?;
                }
                id
            }
            (None, Some(id)) => id,
            (None, None) => {
                let id = format!("person-{}", p.id);
                sqlx::query("INSERT INTO people (id, name, notes, created_at, updated_at, sync_id, origin_device) VALUES (?, ?, ?, ?, ?, ?, ?)")
                    .bind(&id)
                    .bind(&name)
                    .bind(&notes)
                    .bind(&p.created)
                    .bind(&p.updated)
                    .bind(&p.id)
                    .bind(&p.updated_by)
                    .execute(pool)
                    .await?;
                id
            }
        };
        remember(pool, "person", &p.id, sha, &local).await?;
    }
    Ok(())
}

/// Stores one meeting from another device, whole, in one transaction. True when it is new.
async fn store_meeting(pool: &SqlitePool, f: &Found, lines: &[Line]) -> sqlx::Result<bool> {
    let n = &f.note;
    let mut tx = pool.begin().await?;
    let existing: Option<String> = sqlx::query_scalar("SELECT id FROM meetings WHERE sync_id = ?").bind(&n.id).fetch_optional(&mut *tx).await?;
    let is_new = existing.is_none();
    let id = existing.unwrap_or_else(|| format!("meeting-{}", n.id));
    if is_new {
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, sync_id, finalized_at, audio_state) VALUES (?, ?, ?, ?, ?, ?, 'none')")
            .bind(&id)
            .bind(clean_title(&n.title))
            .bind(&n.created)
            .bind(&n.updated)
            .bind(&n.id)
            .bind(&n.updated)
            .execute(&mut *tx)
            .await?;
    } else {
        // The library refuses changes to another device's meeting; this lifts that for this
        // transaction only, and the last statement sets it again
        sqlx::query("UPDATE meetings SET origin_device = NULL, updated_at = ? WHERE id = ?").bind(&n.updated).bind(&id).execute(&mut *tx).await?;
        for table in ["transcripts", "meeting_speakers", "meeting_user_notes", "summary_processes"] {
            sqlx::query(&format!("DELETE FROM {table} WHERE meeting_id = ?")).bind(&id).execute(&mut *tx).await?;
        }
    }
    let began = text::read_time(n.started.as_deref().unwrap_or(&n.created));
    for (i, line) in lines.iter().enumerate() {
        let at = began.map(|t| text::stamp(t + chrono::Duration::milliseconds((line.start * 1000.0) as i64))).unwrap_or_default();
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration, speaker) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
            .bind(format!("transcript-{}-{i}", n.id))
            .bind(&id)
            .bind(&line.text)
            .bind(at)
            .bind(line.start)
            .bind(line.end)
            .bind((line.end - line.start).max(0.0))
            .bind(line.speaker.map(|s| format!("S{s}")))
            .execute(&mut *tx)
            .await?;
    }
    for sp in &n.speakers {
        let mut person: Option<String> = None;
        if let Some(pid) = &sp.person {
            person = sqlx::query_scalar(PERSON_BY_VAULT_ID).bind(pid).fetch_optional(&mut *tx).await?;
        }
        if person.is_none() {
            person = sqlx::query_scalar("SELECT id FROM people WHERE name = ? COLLATE NOCASE").bind(text::one_line(&sp.name, NAME_CHARS)).fetch_optional(&mut *tx).await?;
        }
        sqlx::query("INSERT OR IGNORE INTO meeting_speakers (id, meeting_id, speaker_key, person_id, created_at) VALUES (?, ?, ?, ?, ?)")
            .bind(format!("speaker-{}-{}", n.id, sp.slot))
            .bind(&id)
            .bind(format!("S{}", sp.slot))
            .bind(person)
            .bind(&n.created)
            .execute(&mut *tx)
            .await?;
    }
    let (summary, notes) = files::body_parts(&n.body);
    if let Some(markdown) = summary {
        let at = n.summary.as_ref().and_then(|m| m.generated_at.clone()).unwrap_or_else(|| n.updated.clone());
        let model = n.summary.as_ref().and_then(|m| m.model.clone()).map(|m| serde_json::json!({ "model": m }).to_string());
        sqlx::query("INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, result, metadata) VALUES (?, 'completed', ?, ?, ?, ?)")
            .bind(&id)
            .bind(&at)
            .bind(&at)
            .bind(serde_json::json!({ "markdown": markdown }).to_string())
            .bind(model)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(markdown) = notes {
        sqlx::query("INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES (?, '[]', ?, ?)").bind(&id).bind(markdown).bind(&n.updated).execute(&mut *tx).await?;
    }
    let kind = n.other_text("kind").filter(|k| *k == "thoughts").map(str::to_string);
    let mode = if n.mode == "transcript_only" { "transcript_only" } else { "audio" };
    sqlx::query("UPDATE meetings SET origin_device = ?, kind = ?, mode = ? WHERE id = ?").bind(&n.updated_by).bind(kind).bind(mode).bind(&id).execute(&mut *tx).await?;
    remember(&mut *tx, "note", &n.id, &f.sha, &id).await?;
    tx.commit().await?;
    Ok(is_new)
}

async fn remove_meeting(pool: &SqlitePool, id: &str, sync_id: &str) -> sqlx::Result<()> {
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

async fn notes(pool: &SqlitePool, root: &Path, me: &str, v: &Vault, report: &mut ReadReport) -> sqlx::Result<()> {
    let seen = read_before(pool, "note").await?;
    let here: HashMap<String, (String, Option<String>)> = sqlx::query_as::<_, (String, String, Option<String>)>("SELECT sync_id, id, origin_device FROM meetings WHERE sync_id IS NOT NULL")
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|(sync, id, origin)| (sync, (id, origin)))
        .collect();
    // Marked deleted by its recorder, even if its file is still there (files arrive in any order)
    let marked = |f: &Found| f.note.updated_by != me && v.marks.get(&f.note.id) == Some(&f.note.updated_by);
    for (sync_id, (id, origin)) in &here {
        // Only the device that recorded a meeting deletes it
        if origin.is_some() && v.marks.get(sync_id) == origin.as_ref() && v.notes.get(sync_id).is_none_or(marked) {
            remove_meeting(pool, id, sync_id).await?;
            report.removed += 1;
            report.changed.push(id.clone());
        }
    }
    let mut live: Vec<&Found> = v.notes.values().filter(|f| !marked(f)).collect();
    live.sort_by(|a, b| a.note.id.cmp(&b.note.id));
    for f in live {
        let local = here.get(&f.note.id);
        // This computer's own (the writer keeps it), or one of its own deleted here
        if f.note.updated_by == me || local.is_some_and(|(_, origin)| origin.is_none()) {
            continue;
        }
        if local.is_some() && seen.get(&f.note.id) == Some(&f.sha) {
            continue;
        }
        let Some(lines) = lines_of(root, f) else {
            report.waiting += 1;
            continue;
        };
        // One meeting that cannot be stored never stops the others
        match store_meeting(pool, f, &lines).await {
            Ok(true) => report.added += 1,
            Ok(false) => report.updated += 1,
            Err(e) => {
                eprintln!("vault: a meeting from another device could not be stored: {e}");
                report.skipped += 1;
                continue;
            }
        }
        report.changed.push(local.map_or_else(|| format!("meeting-{}", f.note.id), |(id, _)| id.clone()));
    }
    Ok(())
}

/// Speakers stored before their person's file arrived get their person now
async fn name_speakers(pool: &SqlitePool, v: &Vault, report: &mut ReadReport) -> sqlx::Result<()> {
    let unnamed: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT ms.id, ms.speaker_key, m.sync_id, m.id FROM meeting_speakers ms JOIN meetings m ON m.id = ms.meeting_id
         WHERE ms.person_id IS NULL AND m.origin_device IS NOT NULL AND m.sync_id IS NOT NULL",
    )
    .fetch_all(pool)
    .await?;
    for (row, key, note, meeting) in unnamed {
        let Some(sp) = v.notes.get(&note).and_then(|f| f.note.speakers.iter().find(|s| format!("S{}", s.slot) == key)) else { continue };
        let Some(wanted) = sp.person.as_ref().filter(|p| !v.marks.contains_key(*p)) else { continue };
        let person: Option<String> = sqlx::query_scalar(PERSON_BY_VAULT_ID).bind(wanted).fetch_optional(pool).await?;
        if let Some(person) = person {
            sqlx::query("UPDATE meeting_speakers SET person_id = ? WHERE id = ?").bind(person).bind(row).execute(pool).await?;
            report.changed.push(meeting);
        }
    }
    Ok(())
}

type FilingRow = (String, String, String, Option<String>, Option<String>, String, Option<String>);

/// Titles and folders: each goes to whoever changed it last (section 9a)
async fn filing(pool: &SqlitePool, root: &Path, me: &str, v: &Vault, report: &mut ReadReport) -> sqlx::Result<()> {
    let agreed = db::bases(pool, "filing").await?;
    let folder_rows: HashMap<String, String> = sqlx::query_as::<_, (String, String)>("SELECT sync_id, id FROM folders WHERE sync_id IS NOT NULL").fetch_all(pool).await?.into_iter().collect();
    // Since when each of this computer's notes has been in its directory
    let mut placed: HashMap<(String, String), String> = HashMap::new();
    for (sync_id, rel, at) in sqlx::query_as::<_, (String, String, String)>("SELECT sync_id, rel_path, exported_at FROM sync_state WHERE kind IN ('note', 'sidecar')").fetch_all(pool).await? {
        let dir = rel.rsplit_once('/').map_or(String::new(), |(d, _)| d.to_string());
        let first = placed.entry((sync_id, dir)).or_insert_with(|| at.clone());
        if later(first, &at) {
            *first = at;
        }
    }
    let rows: Vec<FilingRow> = sqlx::query_as(
        "SELECT m.id, m.sync_id, m.title, f.sync_id, m.origin_device, CAST(m.updated_at AS TEXT), m.folder_id
         FROM meetings m LEFT JOIN folders f ON f.id = m.folder_id WHERE m.sync_id IS NOT NULL AND m.delete_requested_at IS NULL ORDER BY m.sync_id",
    )
    .fetch_all(pool)
    .await?;
    let deleted = |f: &String| v.marks.contains_key(f);
    for (id, sync_id, title, folder, origin, updated, folder_row) in rows {
        let here = Base { name: clean_title(&title), folder, changed_at: String::new() };
        let same = |b: &Base| b.name == here.name && b.folder == here.folder;
        // A folder deleted anywhere is no folder, so its going is no change made here
        let base = agreed.get(&sync_id).cloned().map(|b| Base { folder: b.folder.filter(|f| !deleted(f)), ..b });
        let base = base.as_ref();
        let filed = v.filing.get(&sync_id);
        let note = v.notes.get(&sync_id).filter(|_| origin.is_some());
        let theirs = match (filed, note) {
            (Some(f), _) => Some(Base { name: clean_title(&f.title), folder: f.folder.clone().filter(|f| !deleted(f)), changed_at: f.updated.clone() }),
            // Set by a filing file before, now away: its absence undoes nothing
            (None, Some(_)) if base.is_some_and(|b| !b.changed_at.is_empty()) => None,
            // What a note says carries no time: moving a note does not change it
            (None, Some(n)) => {
                let folder = if n.folder_unknown { here.folder.clone() } else { n.folder.clone().filter(|f| !deleted(f)) };
                Some(Base { name: clean_title(&n.note.title), folder, changed_at: String::new() })
            }
            (None, None) => None,
        };
        let changed_here = base.is_some_and(|b| !same(b));
        let Some(theirs) = theirs else {
            if origin.is_none() {
                // This computer's own, set nowhere else: its note says it. Remember when it changed.
                if base.is_none() || changed_here {
                    let changed_at = if changed_here { text::now_stamp() } else { String::new() };
                    db::set_base(pool, "filing", &sync_id, &Base { changed_at, ..here }).await?;
                }
            } else if changed_here {
                let times = [base.map(|b| b.changed_at.as_str()), note.map(|n| n.note.updated.as_str())];
                file_here(pool, root, me, &sync_id, &here, &times, report).await?;
            }
            continue;
        };
        if same(&theirs) {
            if base != Some(&theirs) {
                db::set_base(pool, "filing", &sync_id, &theirs).await?;
            }
            continue;
        }
        // Never compared before: this computer's own note says what it last told the others.
        // A directory it moved into after their change counts as changed here.
        let own = v.notes.get(&sync_id).filter(|n| origin.is_none() && n.note.updated_by == me).map(|n| {
            let moved_after = placed.get(&(sync_id.clone(), n.dir.clone())).is_some_and(|at| later(at, &theirs.changed_at));
            let folder = if moved_after {
                theirs.folder.clone()
            } else if n.folder_unknown {
                here.folder.clone()
            } else {
                n.folder.clone().filter(|f| !deleted(f))
            };
            Base { name: clean_title(&n.note.title), folder, changed_at: String::new() }
        });
        let base = base.or(own.as_ref());
        // Title and folder each go to whoever changed them; changed on both sides, the change
        // made here is the one being written now, so it is the latest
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
            let local_folder = match &merged.folder {
                // Its folder has not arrived yet: a later run tries again
                Some(f) => match folder_rows.get(f) {
                    Some(local) => Some(local.clone()),
                    None => continue,
                },
                None => None,
            };
            // Changed here while this ran: the next run sees it
            let stored = sqlx::query("UPDATE meetings SET title = ?, folder_id = ? WHERE id = ? AND title = ? AND folder_id IS ?")
                .bind(&merged.name)
                .bind(local_folder)
                .bind(&id)
                .bind(&title)
                .bind(&folder_row)
                .execute(pool)
                .await?
                .rows_affected();
            if stored == 0 {
                continue;
            }
            report.changed.push(id);
            report.updated += 1;
        }
        if merged.name == theirs.name && merged.folder == theirs.folder {
            db::set_base(pool, "filing", &sync_id, &theirs).await?;
        } else {
            let times = [Some(theirs.changed_at.as_str()), base.map(|b| b.changed_at.as_str()), note.map(|n| n.note.updated.as_str())];
            file_here(pool, root, me, &sync_id, &merged, &times, report).await?;
        }
    }
    Ok(())
}

/// Writes a title and folder set here for the other devices, stamped after every time it
/// replaces even when this clock is behind, so the change made last wins
async fn file_here(pool: &SqlitePool, root: &Path, me: &str, sync_id: &str, here: &Base, times: &[Option<&str>], report: &mut ReadReport) -> sqlx::Result<()> {
    let at = times.iter().flatten().map(|t| just_after(t)).max().unwrap_or_else(|| just_after(""));
    let file = Filing { quire: text::LEVEL, id: sync_id.into(), title: here.name.clone(), folder: here.folder.clone(), updated: at.clone(), updated_by: me.into() };
    if disk::write(root, &format!("_filing/{sync_id}.json"), file.render().as_bytes()).is_ok() {
        db::set_base(pool, "filing", sync_id, &Base { name: here.name.clone(), folder: here.folder.clone(), changed_at: at }).await?;
        report.filed += 1;
    } else {
        report.skipped += 1;
    }
    Ok(())
}

/// Says which device this is, under a general name, for the "recorded on" labels elsewhere
pub fn announce(root: &Path, me: &str) {
    let bytes = Device::this_computer(me).render();
    let rel = format!("_devices/{me}.json");
    if disk::read(root, &rel).as_deref() != Some(bytes.as_bytes()) {
        if let Err(e) = disk::write(root, &rel, bytes.as_bytes()) {
            eprintln!("vault: this computer's device file could not be written ({:?})", e.kind());
        }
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

pub async fn preview(pool: &SqlitePool, root: &Path, found: bool) -> sqlx::Result<Preview> {
    let path = root.to_path_buf();
    let v = if found { tokio::task::spawn_blocking(move || look(&path)).await.unwrap_or_default() } else { Vault::default() };
    let here: Vec<(Option<String>, Option<String>)> = sqlx::query_as("SELECT sync_id, origin_device FROM meetings WHERE delete_requested_at IS NULL").fetch_all(pool).await?;
    let ids: HashSet<&str> = here.iter().filter_map(|(id, _)| id.as_deref()).collect();
    let names: Vec<(String, Option<String>)> = sqlx::query_as("SELECT name, sync_id FROM folders").fetch_all(pool).await?;
    Ok(Preview {
        found,
        to_add: v.notes.keys().filter(|id| !ids.contains(id.as_str())).count(),
        to_share: here.iter().filter(|(id, origin)| origin.is_none() && id.as_deref().is_none_or(|id| !v.notes.contains_key(id))).count(),
        to_combine: names
            .iter()
            .filter(|(name, id)| v.folders.iter().any(|(_, f)| id.as_deref() != Some(f.id.as_str()) && !v.marks.contains_key(&f.id) && text::folded(&f.name) == text::folded(name)))
            .count(),
        leaves_current: false,
        downloading: false,
    })
}

/// Reads the vault at `root` (already known to be one) into the library
pub async fn read_vault(pool: &SqlitePool, root: &Path, me: &str) -> sqlx::Result<ReadReport> {
    let path = root.to_path_buf();
    // Reading may wait for a cloud drive to download a file
    let v = tokio::task::spawn_blocking(move || look(&path)).await.unwrap_or_default();
    let mut report = ReadReport { skipped: v.skipped, ..Default::default() };
    db::give_ids(pool).await?;
    devices(pool, me, &v).await?;
    folders(pool, root, me, &v, &mut report).await?;
    people(pool, me, &v).await?;
    notes(pool, root, me, &v, &mut report).await?;
    name_speakers(pool, &v, &mut report).await?;
    filing(pool, root, me, &v, &mut report).await?;
    report.changed.sort();
    report.changed.dedup();
    Ok(report)
}
