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
use std::path::Path;

use sqlx::SqlitePool;

use super::db::{self, Written};
use super::disk;
use super::files::{self, Filing, Tombstone};
use super::read::Snapshot;
use super::text;

/// For a carried file: it has been where it is since long before anything it is compared with
const LONG_AGO: &str = "1970-01-01T00:00:00.000Z";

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
pub async fn carry_over(pool: &SqlitePool, old: Option<&Path>, new: &Path, me: &str) -> Result<Vec<Written>, String> {
    let db_err = |e: sqlx::Error| {
        eprintln!("vault: the record could not be read: {e}");
        "The sync settings could not be read or saved.".to_string()
    };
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
                let at = there(&snap, kind, id);
                // Newer there, or not this computer's: the usual rules settle it
                if at.as_ref().is_some_and(|t| t.by != me || t.rev >= row.rev.unwrap_or(0)) {
                    continue;
                }
                let (rel_path, sha256) = at.map_or_else(|| (row.rel_path.clone(), row.sha256.clone()), |t| (t.rel, t.sha));
                rows.push(Written { rel_path, sha256, exported_at: LONG_AGO.into(), ..row.clone() });
            }
            _ => {}
        }
    }
    deleted.extend(was.deleted_by.iter().filter(|(_, by)| *by == me).map(|(id, _)| id.as_str()));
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

    // The later title and folder counts, as between any two devices (section 9a)
    for (id, ours) in was.filings.iter().filter(|(id, f)| f.updated_by == me && living.meetings.contains(*id)) {
        let newer_there = snap.filings.get(id).is_some_and(|theirs| (text::read_time(&theirs.updated), &theirs.updated_by) >= (text::read_time(&ours.updated), &ours.updated_by));
        if newer_there || snap.deleted_by.contains_key(id) {
            continue;
        }
        let folder = ours.folder.as_ref().and_then(|f| folder_there(&snap, &living, f));
        let file = Filing { folder, ..ours.clone() };
        disk::write(new, &format!("_filing/{id}.json"), file.render().as_bytes()).map_err(refused)?;
    }
    Ok(rows)
}

/// The folder in the new library that a folder of the old one is: the same, the one of the same
/// name it becomes one with, or this computer's own, which the next run writes there
fn folder_there(snap: &Snapshot, living: &Living, id: &str) -> Option<String> {
    if snap.deleted_by.contains_key(id) {
        return None;
    }
    if snap.folders.iter().any(|(_, f)| f.id == id) {
        return Some(id.to_string());
    }
    let name = text::folded(living.folders.get(id)?);
    let same = snap.folders.iter().find(|(_, f)| !snap.deleted_by.contains_key(&f.id) && text::folded(&f.name) == name);
    Some(same.map_or_else(|| id.to_string(), |(_, f)| f.id.clone()))
}
