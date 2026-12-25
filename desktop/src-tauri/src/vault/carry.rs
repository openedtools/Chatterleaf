//! Changing from one library folder to another that is already a library, for example when the
//! iPhone copied the shared folder into Chatterleaf's own folder in iCloud Drive and this computer
//! follows later. Meetings, people and folders come from this computer's own library, so the new
//! folder gets them anyway. What only the old folder and the record of it know is carried here:
//!
//! - what was deleted on this computer, so a copy made earlier does not keep it on other devices;
//! - titles and folders this computer gave to other devices' meetings;
//! - revision numbers, so a copy of the old folder made later never counts as newer.
//!
//! The old folder is only read. Files are written before the record changes, and writing them
//! again does no harm, so a move that fails halfway can simply be tried again.

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::Path;

use sqlx::SqlitePool;

use super::db::{self, Written};
use super::disk;
use super::files::{self, Filing, Tombstone};
use super::read::{stamp_after, title_or_untitled, Snapshot};
use super::text;

/// For a carried file: it has been where it is since long before anything it is compared with
const LONG_AGO: &str = "1970-01-01T00:00:00.000Z";

pub const STILL_ARRIVING: &str = "The library there has not finished downloading from iCloud, so sync still uses the folder it had. Try again in a few minutes.";

/// What this computer's record starts with in the new folder
#[derive(Default)]
pub struct Carried {
    pub written: Vec<Written>,
    /// Other devices' notes there, by ID and hash, that are older than what this computer has
    pub seen: Vec<(String, String)>,
}

/// What this computer's library holds now, by vault ID
struct Living {
    meetings: HashSet<String>,
    /// Those of them being deleted
    going: HashSet<String>,
    people: HashSet<String>,
    /// Folder names by ID
    folders: HashMap<String, String>,
}

impl Living {
    async fn read(pool: &SqlitePool) -> sqlx::Result<Living> {
        let meetings: Vec<(String, bool)> = sqlx::query_as("SELECT sync_id, delete_requested_at IS NOT NULL FROM meetings WHERE sync_id IS NOT NULL").fetch_all(pool).await?;
        Ok(Living {
            going: meetings.iter().filter(|(_, going)| *going).map(|(id, _)| id.clone()).collect(),
            meetings: meetings.into_iter().map(|(id, _)| id).collect(),
            people: db::people(pool).await?.into_iter().map(|p| p.sync_id).collect(),
            folders: db::folders(pool).await?.into_iter().map(|f| (f.sync_id, f.name)).collect(),
        })
    }

    fn has(&self, id: &str) -> bool {
        self.meetings.contains(id) || self.people.contains(id) || self.folders.contains_key(id)
    }
}

/// A note or person as it is in the new folder
struct There {
    rel: String,
    sha: String,
    rev: i64,
    by: String,
    /// The transcript beside a note
    sidecar: Option<String>,
}

fn there(snap: &Snapshot, kind: &str, id: &str) -> Option<There> {
    if kind == "person" {
        return snap.people.iter().find(|(p, _)| p.id == id).map(|(p, sha)| There { rel: format!("_people/{id}.md"), sha: sha.clone(), rev: p.rev, by: p.updated_by.clone(), sidecar: None });
    }
    let seen = snap.notes.get(id)?;
    let at = |name: &str| if seen.dir.is_empty() { name.to_string() } else { format!("{}/{name}", seen.dir) };
    let sidecar = seen.note.transcript.as_ref().map(|t| at(&files::sidecar_name(id, &t.sha256)));
    Some(There { rel: at(&format!("{id}.md")), sha: seen.sha.clone(), rev: seen.note.rev, by: seen.note.updated_by.clone(), sidecar })
}

fn refused(e: std::io::Error) -> String {
    eprintln!("vault: the new folder could not be written to while changing over ({:?})", e.kind());
    "The new library folder could not be written to, so sync still uses the folder it had. Try again in a moment.".into()
}

/// Writes into the library at `new` what the folder used until now alone knows, and gives the
/// rows this computer's record starts with there. `old` is None when that folder is gone.
pub async fn carry_over(pool: &SqlitePool, old: Option<&Path>, new: &Path, me: &str) -> Result<Carried, String> {
    let db_err = |e: sqlx::Error| {
        eprintln!("vault: the record could not be read: {e}");
        "The sync settings could not be read or saved.".to_string()
    };
    // A folder made since the last run has no ID yet
    db::give_ids(pool).await.map_err(db_err)?;
    // A run's pending writes first: they are newer than the record
    let mut before = db::pending(pool).await.map_err(db_err)?;
    before.extend(db::written(pool).await.map_err(db_err)?);
    let living = Living::read(pool).await.map_err(db_err)?;
    let was = match old {
        Some(root) => super::read::snapshot(root).await,
        None => Snapshot::default(),
    };
    let snap = super::read::snapshot(new).await;
    let now = text::now_stamp();
    let mut rows: Vec<Written> = Vec::new();

    let mut deleted: Vec<&str> = Vec::new();
    let mut looked_at: HashSet<(&str, &str)> = HashSet::new();
    for row in &before {
        let (kind, id) = (row.kind.as_str(), row.sync_id.as_str());
        match kind {
            "tombstone" => deleted.push(id),
            "note" | "person" if looked_at.insert((kind, id)) => {
                if !living.has(id) {
                    deleted.push(id);
                    continue;
                }
                if living.going.contains(id) {
                    continue;
                }
                let at = there(&snap, kind, id);
                // Newer there, or not this computer's: the usual rules settle it
                if at.as_ref().is_some_and(|t| t.by != me || t.rev >= row.rev.unwrap_or(0)) {
                    continue;
                }
                // Its transcript there too, so it goes once a newer one takes its place
                if let Some((rel, bytes)) = at.as_ref().and_then(|t| t.sidecar.clone()).and_then(|rel| disk::read(new, &rel).map(|b| (rel, b))) {
                    rows.push(Written::new("sidecar", id, &rel, &bytes, &now));
                }
                let (rel_path, sha256) = at.map_or_else(|| (row.rel_path.clone(), row.sha256.clone()), |t| (t.rel, t.sha));
                rows.push(Written { rel_path, sha256, exported_at: LONG_AGO.into(), ..row.clone() });
            }
            _ => {}
        }
    }
    deleted.extend(was.deleted_by.iter().filter(|(_, by)| *by == me).map(|(id, _)| id.as_str()));
    // A folder both sides knew and this library has no more was deleted here
    let agreed = db::bases(pool, "folder").await.map_err(db_err)?;
    deleted.extend(agreed.keys().map(String::as_str));
    deleted.retain(|id| text::is_ulid(id) && (!living.has(id) || living.going.contains(*id)));
    deleted.sort_unstable();
    deleted.dedup();

    for id in &deleted {
        let rel = format!("_trash/{id}/_deleted.json");
        if !disk::exists(new, &rel) {
            let mark = old
                .filter(|_| was.deleted_by.get(*id).is_some_and(|by| by == me))
                .and_then(|root| disk::read_text(root, &rel, text::SMALL_LIMIT))
                .unwrap_or_else(|| Tombstone { id: id.to_string(), deleted_at: now.clone(), deleted_by: me.into(), folder_at_deletion: None }.render());
            disk::write(new, &rel, mark.as_bytes()).map_err(refused)?;
            rows.push(Written::new("tombstone", id, &rel, mark.as_bytes(), &now));
        }
        // Known as this computer's and planned no more, so the next run moves it to `_trash`
        for kind in ["note", "person"] {
            let Some(at) = there(&snap, kind, id).filter(|t| t.by == me) else { continue };
            let known = |kind: &str, rel: String, sha256: String, since: &str| Written { sha256, ..Written::new(kind, id, &rel, b"", since) };
            if let Some((rel, bytes)) = at.sidecar.and_then(|rel| disk::read(new, &rel).map(|b| (rel, b))) {
                rows.push(known("sidecar", rel, text::sha256(&bytes), &now));
            }
            rows.push(known(kind, at.rel, at.sha, LONG_AGO));
        }
        if let Some((dir, _)) = snap.folders.iter().find(|(_, f)| f.id == *id) {
            disk::remove(new, &format!("{dir}/_folder.json")).map_err(refused)?;
            disk::remove_empty(new, dir);
        }
    }

    titles(pool, &living, &deleted, (&was, &snap), new, me).await?;

    // Another device's meeting this computer has in a later version than the new folder does stays
    // as it is until that device brings the later one there itself
    let taken: HashMap<String, String> =
        sqlx::query_as::<_, (String, String)>("SELECT sync_id, sha256 FROM vault_imports WHERE kind = 'note'").fetch_all(pool).await.map_err(db_err)?.into_iter().collect();
    let older = snap.notes.iter().filter(|(id, seen)| {
        was.notes.get(*id).is_some_and(|had| had.note.updated_by == seen.note.updated_by && had.note.updated_by != me && had.note.rev > seen.note.rev && taken.get(*id) == Some(&had.sha))
    });
    let seen = older.map(|(id, seen)| (id.clone(), seen.sha.clone())).collect();

    let mut paths = HashSet::new();
    rows.retain(|r| paths.insert((r.kind.clone(), text::folded(&r.rel_path))));
    Ok(Carried { written: rows, seen })
}

/// Titles and folders given to meetings the new folder has too, from what this computer and the
/// others last agreed on: that holds a change made here that the old folder was never told
async fn titles(pool: &SqlitePool, living: &Living, deleted: &[&str], (was, snap): (&Snapshot, &Snapshot), new: &Path, me: &str) -> Result<(), String> {
    let db_err = |e: sqlx::Error| {
        eprintln!("vault: the titles could not be read: {e}");
        "The sync settings could not be read or saved.".to_string()
    };
    let agreed = db::bases(pool, "filing").await.map_err(db_err)?;
    let rows: Vec<(String, String, Option<String>, bool)> =
        sqlx::query_as("SELECT m.sync_id, m.title, f.sync_id, m.origin_device IS NULL FROM meetings m LEFT JOIN folders f ON f.id = m.folder_id WHERE m.sync_id IS NOT NULL AND m.delete_requested_at IS NULL")
            .fetch_all(pool)
            .await
            .map_err(db_err)?;
    for (id, title, folder, own) in rows {
        let Some(base) = agreed.get(&id) else { continue };
        let theirs = snap.filings.get(&id);
        // This computer's own meeting says its title itself, unless a filing file speaks for it
        if !snap.notes.contains_key(&id) || snap.deleted_by.contains_key(&id) || (own && theirs.is_none() && !was.filings.contains_key(&id)) {
            continue;
        }
        let title = title_or_untitled(&title);
        let (renamed, moved) = (title != base.name, folder != base.folder);
        let folder = folder.and_then(|f| folder_there(snap, living, deleted, &f));
        let untold = renamed || moved;
        let (name, place, updated) = match theirs {
            Some(t) if untold => {
                // Not told to anyone yet, so it is the latest; the other field stays as it is there
                let after = stamp_after(&t.updated).max(stamp_after(&base.changed_at));
                (if renamed { title } else { t.title.clone() }, if moved { folder } else { t.folder.clone() }, after)
            }
            Some(t) if text::read_time(&t.updated) >= text::read_time(&base.changed_at) => continue,
            None if !untold && base.changed_at.is_empty() => continue,
            Some(_) => (title, folder, base.changed_at.clone()),
            None => {
                // Only the note says it there. What its device changed since the copy was made is
                // kept, unless the same was changed here and not told yet.
                let seen = &snap.notes[&id];
                let had = was.notes.get(&id);
                let later = had.is_none() && text::read_time(&seen.note.updated) > text::read_time(&base.changed_at);
                let there_name = title_or_untitled(&seen.note.title);
                let name_changed = had.map_or(later, |h| title_or_untitled(&h.note.title) != there_name);
                let place_changed = !seen.folder_unknown && had.map_or(later, |h| !h.folder_unknown && h.folder.as_ref().and_then(|f| folder_there(snap, living, deleted, f)) != seen.folder);
                let name = if renamed || !name_changed { title } else { there_name };
                let place = if moved || !place_changed { folder } else { seen.folder.clone() };
                (name, place, if untold { stamp_after(&base.changed_at) } else { base.changed_at.clone() })
            }
        };
        let ours = Filing { quire: text::LEVEL, id: id.clone(), title: name, folder: place, updated, updated_by: me.into() };
        disk::write(new, &format!("_filing/{id}.json"), ours.render().as_bytes()).map_err(refused)?;
    }
    Ok(())
}

/// A name a library uses for a note, a person, a folder, a title or a deletion mark
fn is_library_file(name: &str) -> bool {
    let id = name.strip_suffix(".md").or_else(|| name.strip_suffix(".json"));
    matches!(name, "_folder.json" | "_deleted.json") || id.is_some_and(text::is_ulid)
}

/// Why the library at `root` cannot be changed over to yet, if so: a file has not been downloaded,
/// or cannot be opened. A file that cannot be read must not be taken for one that is not there.
/// A transcript on its way is waited for later, by the meeting it belongs to.
fn not_ready(root: &Path) -> Option<String> {
    let mut dirs = vec![String::new(), "_people".into(), "_filing".into()];
    dirs.extend(disk::folder_dirs(root));
    dirs.extend(disk::names(root, "_trash").into_iter().filter(|id| text::is_ulid(id)).map(|id| format!("_trash/{id}")));
    for dir in dirs {
        for name in disk::names(root, &dir) {
            if name.strip_prefix('.').and_then(|n| n.strip_suffix(".icloud")).is_some_and(is_library_file) {
                return Some(STILL_ARRIVING.into());
            }
            let rel = if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
            let Some(path) = disk::path_of(root, &rel).filter(|p| is_library_file(&name) && std::fs::symlink_metadata(p).is_ok_and(|m| m.is_file())) else { continue };
            match std::fs::File::open(path).and_then(|mut f| f.read(&mut [0; 1])) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                    return Some(format!("Chatterleaf may not open {name} in that library, so sync still uses the folder it had. Check who may read the file, then try again."));
                }
                Err(_) => return Some(STILL_ARRIVING.into()),
            }
        }
    }
    None
}

/// Whether `new` can be changed over to now; the message says why not. Nothing is written.
pub async fn ready(new: &Path) -> Result<(), String> {
    let new = new.to_path_buf();
    // Opening a file may wait while a cloud drive downloads it
    match tokio::task::spawn_blocking(move || not_ready(&new)).await {
        Ok(None) => Ok(()),
        Ok(Some(why)) => Err(why),
        Err(_) => Err(STILL_ARRIVING.into()),
    }
}

/// The folder in the new library that a folder of the old one is: the same, the one of the same
/// name it becomes one with, or this computer's own, which the next run writes there
fn folder_there(snap: &Snapshot, living: &Living, deleted: &[&str], id: &str) -> Option<String> {
    let gone = |f: &str| snap.deleted_by.contains_key(f) || deleted.contains(&f);
    if gone(id) {
        return None;
    }
    if snap.folders.iter().any(|(_, f)| f.id == id) {
        return Some(id.to_string());
    }
    let name = text::folded(living.folders.get(id)?);
    let same = snap.folders.iter().find(|(_, f)| !gone(&f.id) && text::folded(&f.name) == name);
    Some(same.map_or_else(|| id.to_string(), |(_, f)| f.id.clone()))
}
