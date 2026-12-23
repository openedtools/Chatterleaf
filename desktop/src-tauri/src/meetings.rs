//! A meeting as a whole (plan AE6): made with no recording (notes first), renamed, deleted, its
//! audio kept or deleted by hand, its recording folder shown, its summary edited, and its long
//! transcript read in pages. Everything is written in the earlier app's tables and columns, as it
//! writes them:
//!
//! * A new meeting is one `meetings` row (`meeting-<uuid>`, the title, created and updated now);
//!   every other column keeps its default, so it has no recording (`folder_path` NULL).
//! * An empty new meeting (its default title, no notes, no recording, no summary, no speakers, in
//!   no folder, made on this computer) can be taken away again, database row only.
//! * A rename sets `title` and `updated_at`. It works for a meeting from another device too, as
//!   in the earlier app; sync sends it out as a filing file (sync-format.md section 9a).
//! * Deleting is the earlier app's two steps: `delete_requested_at` is set (the meeting is hidden
//!   at once), the recording's own files are removed (never another meeting's folder, never a
//!   folder without the app's marker files, never anything else in it), and only then the rows go,
//!   in one transaction. A file that cannot be removed now (a lock, a drive not attached) leaves
//!   the meeting "being deleted", tried again at the next start and every hour. Sync sees the
//!   meeting gone and writes its tombstone (sync-format.md section 12). Another device's meeting
//!   is refused before anything is marked. There is no undo, as in the earlier app.
//! * Keep this one sets `audio_retention = 'keep'` and clears the deadline; Delete audio now
//!   removes the audio files only (to the system's Bin: the person said yes) and notes
//!   `audio_state = 'deleted'` with the time.
//! * An edited summary is saved as `{"markdown": ...}` (kept `pasted` and decision times), the
//!   shape both apps read, never while a summary is being written.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Result};
use serde::Serialize;

use crate::library::{format_time, Library, Meeting, MeetingRow};
use crate::retention::files::{self, Reach, Refusal};
use crate::writes::now_text;

/// The longest meeting name kept
const TITLE_CHARS: usize = 300;
/// How often meetings waiting to be deleted are tried again
const RETRY_EVERY: Duration = Duration::from_secs(60 * 60);

pub const NOT_THERE: &str = "This meeting is not in the library any more.";
pub const ELSEWHERE_DELETE: &str = "This meeting was recorded on another device. Delete it there.";
pub const BUSY: &str = "This meeting is being recorded or saved. Try again once that is done.";

/// A meeting name as it is kept: one line, single spaces, not empty, within the limit
pub fn clean_title(title: &str) -> Result<String> {
    let title: String = title.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return Err(anyhow!("Type a name for the meeting."));
    }
    if title.chars().count() > TITLE_CHARS {
        return Err(anyhow!("Meeting names can be up to {TITLE_CHARS} characters."));
    }
    Ok(title)
}

/// A meeting just made, and why it could not be filed where asked (it is made all the same)
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Made {
    pub meeting: MeetingRow,
    pub problem: Option<String>,
}

/// How a delete ended: gone, waiting for a file to be free, or gone with its recording left
/// where it is (outside the recordings folder, or reached through a link): the folders it is in
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Deleted {
    Gone,
    Waiting,
    Kept(Vec<String>),
}

/// AE6: deleting (a meeting or its audio) waits until the earlier app is closed: it may be
/// using the recording, or hold the meeting's row. Also when that cannot be told.
pub fn delete_gate(presence: &crate::earlier_app::Presence) -> Result<(), String> {
    if *presence == crate::earlier_app::Presence::Closed {
        Ok(())
    } else {
        Err(EARLIER_OPEN.into())
    }
}

pub const EARLIER_OPEN: &str = "Not while the earlier Chatterleaf app is open: it may be using this recording. Close it, then try again.";

/// One continued part of a meeting (the first part has none)
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Part {
    pub part: i64,
    /// Where on the meeting's timeline the part starts, in seconds
    pub offset_s: f64,
    /// When the part was recorded, RFC 3339; None when unreadable
    pub started_at: Option<String>,
}

/// A meeting's audio as the library has it, for the words on its page
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct AudioView {
    /// "present", "none" or "deleted"
    pub state: String,
    /// "audio" or "transcript_only"
    pub mode: String,
    /// The stored retention ("keep", "7d", ...), None before the sweep stamped it
    pub retention: Option<String>,
    pub expires_at: Option<String>,
    pub deleted_at: Option<String>,
    pub finalized: bool,
    /// The meeting has a recording folder (a notes-first meeting has none until recorded into)
    pub has_folder: bool,
    pub elsewhere: bool,
}

/// A meeting page's first look: the meeting with its first lines, how many lines there are, its
/// parts and its audio
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Opened {
    pub meeting: Meeting,
    pub total_lines: i64,
    pub parts: Vec<Part>,
    pub audio: AudioView,
    /// Where the next page of lines starts; None when every line is here
    pub next: Option<crate::library::LineCursor>,
}

/// What Delete audio now did
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AudioDeleted {
    Deleted,
    /// A file is in use, or the drive is not attached: nothing changed; the person tries again
    Waiting,
    /// Another meeting uses the same recording folder
    Shared,
    /// Not in a recordings folder, not one of the app's folders, or a link
    Outside,
    /// The folder is gone: there was no audio to delete
    Missing,
    /// The recording is not finished, or was never put back together after a stop: its
    /// pieces may be its only sound, so it is left alone
    Unfinished,
}

/// Meetings a recording is being started into right now (AE6): never tidied away meanwhile
static STARTING_INTO: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Holds a meeting as being recorded into until dropped
pub struct StartingInto(String);

pub fn starting_into(id: &str) -> StartingInto {
    STARTING_INTO.lock().unwrap_or_else(|p| p.into_inner()).push(id.to_string());
    StartingInto(id.to_string())
}

impl Drop for StartingInto {
    fn drop(&mut self) {
        let mut all = STARTING_INTO.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(at) = all.iter().position(|x| *x == self.0) {
            all.remove(at);
        }
    }
}

fn is_starting_into(id: &str) -> bool {
    STARTING_INTO.lock().unwrap_or_else(|p| p.into_inner()).iter().any(|x| x == id)
}

/// The recording files of a meeting being deleted, removed narrowly
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Removal {
    pub removed: usize,
    pub failed: usize,
}

/// Removes the app's own files from a recording folder (its audio, checkpoint pieces and the
/// marker files), then the folder if that empties it. Nothing at all unless it is a real folder
/// holding a marker file; anything else in it stays, and so does the folder.
pub fn remove_recording(folder: &Path) -> Removal {
    let mut report = Removal::default();
    if files::is_link(folder) || !folder.is_dir() {
        return report;
    }
    let marked = files::MARKERS
        .iter()
        .any(|m| std::fs::symlink_metadata(folder.join(m)).is_ok_and(|x| x.is_file()));
    if !marked {
        return report;
    }
    remove_files(files::audio_files(folder).into_iter().map(|(p, _)| p), &mut report);
    // The markers stay while any audio is left, so a later try still knows the folder as ours
    if report.failed > 0 {
        return report;
    }
    remove_files(files::MARKERS.iter().map(|m| folder.join(m)), &mut report);
    let pieces = folder.join(crate::recording::checkpoint::CHECKPOINT_DIR);
    if !files::is_link(&pieces) {
        let _ = std::fs::remove_dir(&pieces);
    }
    if report.failed == 0 && std::fs::remove_dir(folder).is_ok() {
        report.removed += 1;
    }
    report
}

fn remove_files(paths: impl IntoIterator<Item = PathBuf>, report: &mut Removal) {
    for path in paths {
        let present = std::fs::symlink_metadata(&path).is_ok_and(|m| m.is_file() || m.file_type().is_symlink());
        if !present {
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => report.removed += 1,
            Err(_) => report.failed += 1,
        }
    }
}

/// Something is still writing into this folder: a recording, its save, an import. (Pieces left
/// in `.checkpoints` alone are not: deleting the meeting removes them, as the earlier app does.)
fn folder_busy(folder: &Path) -> bool {
    files::still_recording(folder) || folder.join(crate::import::IN_PROGRESS).exists()
}

async fn on_disk<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, otherwise: T) -> T {
    tokio::task::spawn_blocking(work).await.unwrap_or(otherwise)
}

type Place = (Option<String>, Option<String>);

impl Library {
    /// Makes a meeting with no recording, filed in `folder_id` when given. A failure to file it
    /// leaves it made, unfiled, and says why.
    pub async fn meeting_create(&self, title: &str, folder_id: Option<&str>) -> Result<Made> {
        let title = clean_title(title)?;
        let pool = self.writer().await?;
        let id = crate::recording::db::new_meeting_id();
        let now = chrono::Utc::now();
        let at = now_text();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES (?1, ?2, ?3, ?3)")
            .bind(&id)
            .bind(&title)
            .bind(&at)
            .execute(pool)
            .await?;
        let mut row = MeetingRow {
            id: id.clone(),
            title,
            created_at: Some(format_time(now)),
            folder_id: None,
            kind: None,
            length_s: None,
            opening: None,
        };
        let mut problem = None;
        if let Some(folder) = folder_id {
            match self.move_to_folder(&id, Some(folder)).await {
                Ok(_) => row.folder_id = Some(folder.to_string()),
                Err(e) => problem = Some(format!("The meeting was made, but it could not be put in that folder: {e}")),
            }
        }
        Ok(Made { meeting: row, problem })
    }

    /// Renames a meeting; returns the name as kept
    pub async fn meeting_rename(&self, id: &str, title: &str) -> Result<String> {
        let title = clean_title(title)?;
        let pool = self.writer().await?;
        let done = sqlx::query("UPDATE meetings SET title = ?, updated_at = ? WHERE id = ? AND delete_requested_at IS NULL")
            .bind(&title)
            .bind(now_text())
            .bind(id)
            .execute(pool)
            .await?;
        if done.rows_affected() == 0 {
            return Err(anyhow!(NOT_THERE));
        }
        Ok(title)
    }

    /// Takes away a new meeting left empty: still `default_title`, in no folder, with no recording,
    /// no lines, no summary, no speakers, no parts, no topics and no notes at all (neither words
    /// nor blocks), and not being recorded into right now. Checked and
    /// deleted in one transaction. Database rows only. True when it was taken away.
    pub async fn meeting_discard_empty(&self, id: &str, default_title: &str) -> Result<bool> {
        if is_starting_into(id) {
            return Ok(false);
        }
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let empty: Option<(i64,)> = sqlx::query_as(
            "SELECT 1 FROM meetings WHERE id = ?1 AND title = ?2
               AND COALESCE(TRIM(folder_path), '') = '' AND folder_id IS NULL
               AND origin_device IS NULL AND delete_requested_at IS NULL
               AND NOT EXISTS (SELECT 1 FROM transcripts WHERE meeting_id = ?1)
               AND NOT EXISTS (SELECT 1 FROM transcript_chunks WHERE meeting_id = ?1)
               AND NOT EXISTS (SELECT 1 FROM summary_processes WHERE meeting_id = ?1)
               AND NOT EXISTS (SELECT 1 FROM meeting_speakers WHERE meeting_id = ?1)
               AND NOT EXISTS (SELECT 1 FROM meeting_parts WHERE meeting_id = ?1)
               AND NOT EXISTS (SELECT 1 FROM meeting_topics WHERE meeting_id = ?1)
               AND NOT EXISTS (SELECT 1 FROM meeting_user_notes WHERE meeting_id = ?1
                               AND (TRIM(body_markdown, ' ' || char(9) || char(10) || char(13)) <> ''
                                    OR TRIM(COALESCE(body_blocks, ''), ' ' || char(9) || char(10) || char(13)) NOT IN ('', '[]')))",
        )
        .bind(id)
        .bind(default_title)
        .fetch_optional(&mut *tx)
        .await?;
        if empty.is_none() || is_starting_into(id) {
            return Ok(false);
        }
        sqlx::query("DELETE FROM meeting_user_notes WHERE meeting_id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM meetings WHERE id = ?").bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(true)
    }

    /// True while something writes this meeting's files: a recording, its save, an import, a part
    async fn meeting_busy(&self, id: &str, folder: Option<&str>) -> Result<bool> {
        if self.part_going(id).await? {
            return Ok(true);
        }
        let Some(folder) = folder.map(PathBuf::from) else {
            return Ok(false);
        };
        Ok(on_disk(move || folder_busy(&folder), true).await)
    }

    /// Deletes a meeting, files first, rows last (see the module notes). `roots` are not needed
    /// to delete a whole recording (the earlier app removes one wherever it is, by its markers).
    /// Deletes a meeting once `delete_gate` lets it: nothing changes otherwise
    pub async fn meeting_delete_when(&self, presence: &crate::earlier_app::Presence, id: &str, roots: &[PathBuf]) -> Result<Deleted> {
        delete_gate(presence).map_err(|e| anyhow!(e))?;
        self.meeting_delete(id, roots).await
    }

    pub async fn meeting_delete(&self, id: &str, roots: &[PathBuf]) -> Result<Deleted> {
        let pool = self.writer().await?;
        let row: Option<Place> = sqlx::query_as("SELECT folder_path, origin_device FROM meetings WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await?;
        let Some((folder, origin)) = row else {
            return Err(anyhow!(NOT_THERE));
        };
        if origin.is_some_and(|o| !o.trim().is_empty()) {
            return Err(anyhow!(ELSEWHERE_DELETE));
        }
        let folder = folder.filter(|f| !f.trim().is_empty());
        if self.meeting_busy(id, folder.as_deref()).await? {
            return Err(anyhow!(BUSY));
        }
        let before: Option<(Option<String>,)> = sqlx::query_as("SELECT CAST(delete_requested_at AS TEXT) FROM meetings WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await?;
        sqlx::query("UPDATE meetings SET delete_requested_at = COALESCE(delete_requested_at, ?) WHERE id = ?")
            .bind(now_text())
            .bind(id)
            .execute(pool)
            .await?;
        // Once marked, nothing new starts in it; something that started just before is checked
        // again with the folder as it is now
        let now: Option<(Option<String>,)> = sqlx::query_as("SELECT folder_path FROM meetings WHERE id = ?")
            .bind(id)
            .fetch_optional(pool)
            .await?;
        let folder = now.and_then(|(f,)| f).filter(|f| !f.trim().is_empty());
        if self.meeting_busy(id, folder.as_deref()).await? {
            if before.and_then(|(b,)| b).is_none() {
                sqlx::query("UPDATE meetings SET delete_requested_at = NULL WHERE id = ?")
                    .bind(id)
                    .execute(pool)
                    .await?;
            }
            return Err(anyhow!(BUSY));
        }

        // The meeting's own folder, and any part kept apart in a folder of its own
        let mut folders: Vec<String> = folder.into_iter().collect();
        let apart: Vec<(String,)> = sqlx::query_as(
            "SELECT part_folder FROM meeting_parts WHERE meeting_id = ? AND part_folder IS NOT NULL AND TRIM(part_folder) <> ''",
        )
        .bind(id)
        .fetch_all(pool)
        .await?;
        folders.extend(apart.into_iter().map(|(f,)| f));
        let mut kept = Vec::new();
        for folder in folders {
            let path = PathBuf::from(&folder);
            let reach = on_disk(move || files::reach(&path), Reach::Unreachable).await;
            match reach {
                Reach::Gone => continue,
                Reach::Unreachable => {
                    eprintln!("meetings: a recording folder of {id} cannot be reached; deleting it is tried again later");
                    return Ok(Deleted::Waiting);
                }
                Reach::Here => {}
            }
            if Self::shared(pool, id, &folder).await? {
                continue;
            }
            // Files are removed only inside a recordings folder, never through a link: anything
            // else stays where it is, and the person is told where
            let (path, held) = (PathBuf::from(&folder), roots.to_vec());
            if !on_disk(move || files::contained(&path, &held), false).await {
                kept.push(folder);
                continue;
            }
            let path = PathBuf::from(&folder);
            let report = on_disk(move || remove_recording(&path), Removal { removed: 0, failed: 1 }).await;
            if report.failed > 0 {
                eprintln!(
                    "meetings: {} file(s) of {id} are in use; deleting it is tried again later",
                    report.failed
                );
                return Ok(Deleted::Waiting);
            }
        }
        // The pictures in its notes are the meeting's too, unless another meeting's notes show them
        let (shown,): (bool,) =
            sqlx::query_as("SELECT EXISTS (SELECT 1 FROM meeting_user_notes WHERE meeting_id <> ? AND INSTR(body_blocks, ?) > 0)")
                .bind(id)
                .bind(id)
                .fetch_one(pool)
                .await?;
        let (dir, key) = (self.data_dir().to_path_buf(), id.to_string());
        let left = if shown { 0 } else { on_disk(move || crate::note_pictures::remove_all(&dir, &key), 1).await };
        if left > 0 {
            eprintln!("meetings: {left} picture(s) of {id} are in use; deleting it is tried again later");
            return Ok(Deleted::Waiting);
        }

        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        for table in [
            "transcript_chunks",
            "summary_processes",
            "transcripts",
            "meeting_speakers",
            "meeting_user_notes",
        ] {
            sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table} WHERE meeting_id = ?")))
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        // The rest (parts, topics, the earlier notes table) follows by the schema's cascade
        sqlx::query("DELETE FROM meetings WHERE id = ?").bind(id).execute(&mut *tx).await?;
        tx.commit().await?;
        if kept.is_empty() {
            eprintln!("meetings: deleted {id}");
            Ok(Deleted::Gone)
        } else {
            eprintln!(
                "meetings: deleted {id}; {} recording folder(s) outside the recordings folder left as they are",
                kept.len()
            );
            Ok(Deleted::Kept(kept))
        }
    }

    /// Tries again every delete left waiting (this app's or the earlier app's); how many finished
    pub async fn retry_deletes(&self, roots: &[PathBuf]) -> Result<usize> {
        let waiting: Vec<(String,)> =
            sqlx::query_as("SELECT id FROM meetings WHERE delete_requested_at IS NOT NULL AND COALESCE(TRIM(origin_device), '') = ''")
                .fetch_all(&self.pool)
                .await?;
        let mut finished = 0;
        for (id,) in waiting {
            match self.meeting_delete(&id, roots).await {
                Ok(Deleted::Gone | Deleted::Kept(_)) => finished += 1,
                Ok(Deleted::Waiting) => {}
                Err(e) => eprintln!("meetings: deleting {id} again did not finish: {e:#}"),
            }
        }
        Ok(finished)
    }

    /// The meeting's continued parts, in order
    pub async fn meeting_parts(&self, id: &str) -> Result<Vec<Part>> {
        let rows: Vec<(i64, f64, Option<String>)> =
            sqlx::query_as("SELECT part, offset_s, CAST(started_at AS TEXT) FROM meeting_parts WHERE meeting_id = ? ORDER BY part")
                .bind(id)
                .fetch_all(&self.pool)
                .await?;
        Ok(rows
            .into_iter()
            .map(|(part, offset_s, started)| Part {
                part,
                offset_s,
                started_at: started.as_deref().and_then(crate::library::parse_time).map(format_time),
            })
            .collect())
    }

    pub async fn line_count(&self, id: &str) -> Result<i64> {
        let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM transcripts WHERE meeting_id = ?")
            .bind(id)
            .fetch_one(&self.pool)
            .await?;
        Ok(n)
    }

    /// What the meeting page shows first: the meeting with its first `first` lines
    pub async fn meeting_open(&self, id: &str, first: i64) -> Result<Option<Opened>> {
        let Some(mut meeting) = self.meeting_with(id, Some((0, 0))).await? else {
            return Ok(None);
        };
        let page = self.first_lines(id, first.max(1)).await?;
        meeting.segments = page.lines;
        let Some(audio) = self.meeting_audio(id).await? else {
            return Ok(None);
        };
        Ok(Some(Opened {
            total_lines: self.line_count(id).await?,
            parts: self.meeting_parts(id).await?,
            meeting,
            audio,
            next: page.next,
        }))
    }

    pub async fn meeting_audio(&self, id: &str) -> Result<Option<AudioView>> {
        type Row = (
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
        );
        let row: Option<Row> = sqlx::query_as(
            "SELECT audio_state, mode, audio_retention, CAST(audio_expires_at AS TEXT), CAST(audio_deleted_at AS TEXT),
                    CAST(finalized_at AS TEXT), folder_path, origin_device
             FROM meetings WHERE id = ? AND delete_requested_at IS NULL",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        let time = |t: Option<String>| t.as_deref().and_then(crate::library::parse_time).map(format_time);
        Ok(
            row.map(|(state, mode, retention, expires, deleted, finalized, folder, origin)| AudioView {
                state,
                mode,
                retention,
                expires_at: time(expires),
                deleted_at: time(deleted),
                finalized: finalized.is_some(),
                has_folder: folder.is_some_and(|f| !f.trim().is_empty()),
                elsewhere: origin.is_some_and(|o| !o.trim().is_empty()),
            }),
        )
    }

    /// Keep this one: the audio stays, whatever the setting
    pub async fn meeting_keep_audio(&self, id: &str) -> Result<()> {
        let pool = self.writer().await?;
        let done = sqlx::query(
            "UPDATE meetings SET audio_retention = 'keep', audio_expires_at = NULL
             WHERE id = ? AND audio_state = 'present' AND delete_requested_at IS NULL AND COALESCE(TRIM(origin_device), '') = ''",
        )
        .bind(id)
        .execute(pool)
        .await?;
        if done.rows_affected() == 0 {
            return Err(anyhow!("This meeting has no audio here to keep."));
        }
        Ok(())
    }

    /// Delete audio now: the audio files only, to the Bin; transcript, notes and summary stay
    pub async fn meeting_delete_audio(&self, id: &str, roots: &[PathBuf]) -> Result<AudioDeleted> {
        let pool = self.writer().await?;
        let row: Option<(Option<String>, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT folder_path, origin_device, CAST(finalized_at AS TEXT) FROM meetings WHERE id = ? AND delete_requested_at IS NULL",
        )
        .bind(id)
        .fetch_optional(pool)
        .await?;
        let Some((folder, origin, finalized)) = row else {
            return Err(anyhow!(NOT_THERE));
        };
        if origin.is_some_and(|o| !o.trim().is_empty()) {
            return Err(anyhow!("This meeting was recorded on another device; its audio is there."));
        }
        let Some(folder) = folder.filter(|f| !f.trim().is_empty()) else {
            return Err(anyhow!("This meeting has no recording."));
        };
        if self.meeting_busy(id, Some(&folder)).await? {
            return Err(anyhow!(BUSY));
        }
        // As the earlier app: never before the recording is finished
        if finalized.is_none_or(|f| f.trim().is_empty()) {
            return Ok(AudioDeleted::Unfinished);
        }
        // Pieces with no joined audio beside them are an unrecovered recording's only sound
        let path = PathBuf::from(&folder);
        let pieces_only = on_disk(
            move || {
                let found = files::audio_files(&path);
                !found.is_empty()
                    && found
                        .iter()
                        .all(|(_, name)| name.starts_with(crate::recording::checkpoint::CHECKPOINT_DIR))
            },
            true,
        )
        .await;
        if pieces_only {
            return Ok(AudioDeleted::Unfinished);
        }
        let shared = Self::shared(pool, id, &folder).await?;
        let first_roots = roots.to_vec();
        let path = PathBuf::from(&folder);
        let done = on_disk(
            move || files::delete_audio(&path, &first_roots, shared, files::Way::Bin),
            files::Deletion {
                refused: Some(Refusal::Unreachable),
                ..Default::default()
            },
        )
        .await;
        let mut outcome = match done.refused {
            Some(Refusal::Missing) => AudioDeleted::Missing,
            Some(Refusal::Unreachable) => AudioDeleted::Waiting,
            Some(Refusal::Shared) => AudioDeleted::Shared,
            Some(Refusal::Recording) => return Err(anyhow!(BUSY)),
            Some(Refusal::Link | Refusal::NotOurs | Refusal::Elsewhere) => AudioDeleted::Outside,
            None if done.complete() => AudioDeleted::Deleted,
            None => AudioDeleted::Waiting,
        };
        // A part kept apart in a folder of its own has audio too
        if outcome == AudioDeleted::Deleted {
            let apart: Vec<(String,)> = sqlx::query_as(
                "SELECT part_folder FROM meeting_parts WHERE meeting_id = ? AND part_folder IS NOT NULL AND TRIM(part_folder) <> ''",
            )
            .bind(id)
            .fetch_all(pool)
            .await?;
            for (part,) in apart {
                let shared = Self::shared(pool, id, &part).await?;
                let roots = roots.to_vec();
                let path = PathBuf::from(&part);
                let more = on_disk(
                    move || files::delete_audio(&path, &roots, shared, files::Way::Bin),
                    files::Deletion {
                        refused: Some(Refusal::Unreachable),
                        ..Default::default()
                    },
                )
                .await;
                match more.refused {
                    // Gone already, or not this meeting's alone to delete: nothing to do there
                    Some(Refusal::Missing | Refusal::Shared | Refusal::Link | Refusal::NotOurs | Refusal::Elsewhere) => {}
                    Some(Refusal::Recording) => return Err(anyhow!(BUSY)),
                    Some(Refusal::Unreachable) => outcome = AudioDeleted::Waiting,
                    None if more.complete() => {}
                    None => outcome = AudioDeleted::Waiting,
                }
            }
        }
        let now = now_text();
        match outcome {
            AudioDeleted::Deleted => {
                sqlx::query(
                    "UPDATE meetings SET audio_state = 'deleted', audio_deleted_at = ?1, audio_expires_at = COALESCE(audio_expires_at, ?1) WHERE id = ?2",
                )
                .bind(&now)
                .bind(id)
                .execute(pool)
                .await?;
                eprintln!("meetings: deleted the audio of {id} by hand ({} file(s))", done.removed);
            }
            AudioDeleted::Missing => {
                sqlx::query("UPDATE meetings SET audio_state = 'none' WHERE id = ?")
                    .bind(id)
                    .execute(pool)
                    .await?;
            }
            // A file in use (or a drive not there) is said to the person, who tries again; nothing
            // is noted, so the meeting still shows its audio as it is
            AudioDeleted::Waiting | AudioDeleted::Shared | AudioDeleted::Outside | AudioDeleted::Unfinished => {}
        }
        Ok(outcome)
    }

    /// The meeting's recording folder, when it is there
    pub async fn meeting_folder(&self, id: &str) -> Result<PathBuf> {
        let row: Option<(Option<String>,)> =
            sqlx::query_as("SELECT folder_path FROM meetings WHERE id = ? AND delete_requested_at IS NULL")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
        let Some((folder,)) = row else {
            return Err(anyhow!(NOT_THERE));
        };
        let Some(folder) = folder.filter(|f| !f.trim().is_empty()).map(PathBuf::from) else {
            return Err(anyhow!("This meeting has no recording folder."));
        };
        if !folder.is_dir() {
            return Err(anyhow!("The recording folder is not there (its drive may not be attached)."));
        }
        Ok(folder)
    }

    /// Saves a summary edited by hand. Refused while a summary is being written (that one is
    /// newer), for another device's meeting, and when there is no summary yet.
    pub async fn summary_save(&self, id: &str, markdown: &str) -> Result<String> {
        let text = markdown.replace("\r\n", "\n").trim().to_string();
        if text.is_empty() {
            return Err(anyhow!("A summary cannot be empty. To make a new one, use Write again."));
        }
        // Both apps hide a summary holding a model's thinking marks: it would vanish once saved
        if crate::summary_formats::readable(&serde_json::json!({ "markdown": text }).to_string()).is_none() {
            return Err(anyhow!("A summary cannot hold <think> marks. Take them out, then save."));
        }
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let meeting: Option<(Option<String>,)> =
            sqlx::query_as("SELECT origin_device FROM meetings WHERE id = ? AND delete_requested_at IS NULL")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
        match meeting {
            None => return Err(anyhow!(NOT_THERE)),
            Some((Some(o),)) if !o.trim().is_empty() => {
                return Err(anyhow!(
                    "This meeting was recorded on another device; its summary can be changed there."
                ))
            }
            _ => {}
        }
        let row: Option<(String, Option<String>)> = sqlx::query_as("SELECT status, result FROM summary_processes WHERE meeting_id = ?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
        let Some((status, result)) = row else {
            return Err(anyhow!("There is no summary to change yet."));
        };
        if matches!(
            status.to_ascii_lowercase().as_str(),
            "pending" | "processing" | "started" | "summarizing"
        ) {
            return Err(anyhow!(
                "A summary is being written for this meeting. Wait for it, or stop it, then change it."
            ));
        }
        if result.as_deref().is_some_and(crate::summary_formats::has_pictures) {
            return Err(anyhow!(
                "This summary holds a picture or file, which editing here would lose. Change it in the earlier Chatterleaf app."
            ));
        }
        let mut stored = serde_json::json!({ "markdown": text });
        if let Some(old) = result.as_deref() {
            if crate::summary_formats::pasted(old) {
                stored["pasted"] = serde_json::Value::Bool(true);
            }
            if let Some(times) = serde_json::from_str::<serde_json::Value>(old)
                .ok()
                .and_then(|v| v.get(crate::summary::DECISION_TIMES_KEY).cloned())
            {
                stored[crate::summary::DECISION_TIMES_KEY] = times;
            }
        }
        let now = now_text();
        sqlx::query("UPDATE summary_processes SET result = ?, updated_at = ? WHERE meeting_id = ?")
            .bind(stored.to_string())
            .bind(&now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE meetings SET updated_at = ? WHERE id = ?")
            .bind(&now)
            .bind(id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(text)
    }
}

/// Whether the earlier app is open, asked off the async threads (unknown if that fails)
async fn presence() -> crate::earlier_app::Presence {
    tauri::async_runtime::spawn_blocking(crate::earlier_app::presence)
        .await
        .unwrap_or_else(|_| crate::earlier_app::Presence::Unknown("the check did not finish".into()))
}

/// Tries the deletes left waiting at start and every hour, never while the earlier app is open
/// (it may hold those files itself)
pub fn start(app: tauri::AppHandle, library: Arc<Library>) {
    use tauri::Manager;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        loop {
            // Not while speakers are being detected: the detection may be reading this audio
            let busy = crate::who_spoke::commands::AudioDelete::begin();
            if busy.is_some() && delete_gate(&presence().await).is_ok() {
                // The recordings folders the sweep uses, read fresh each time
                let roots = app.state::<Arc<crate::recording::commands::Recorder>>().roots();
                match library.retry_deletes(&roots).await {
                    Ok(0) => {}
                    Ok(n) => eprintln!("meetings: {n} delete(s) left waiting finished"),
                    Err(e) => eprintln!("meetings: deletes left waiting were not tried: {e:#}"),
                }
            }
            drop(busy);
            tokio::time::sleep(RETRY_EVERY).await;
        }
    });
}

pub mod commands {
    use super::*;
    use crate::recording::commands::Recorder;

    type Lib<'a> = tauri::State<'a, crate::State>;

    fn library(state: &Lib<'_>) -> Result<Arc<Library>, String> {
        state.0.as_ref().cloned().map_err(Clone::clone)
    }

    /// The reason for a refusal said in plain words; anything unexpected is logged and said briefly
    fn plain(e: anyhow::Error, what: &str) -> String {
        let text = e.to_string();
        if text.ends_with('.') && !text.contains('\n') && e.chain().count() == 1 {
            text
        } else {
            eprintln!("meetings: {what}: {e:#}");
            format!("The meeting could not be {what}.")
        }
    }

    #[tauri::command]
    pub async fn meeting_create(state: Lib<'_>, title: String, folder_id: Option<String>) -> Result<Made, String> {
        library(&state)?
            .meeting_create(&title, folder_id.as_deref())
            .await
            .map_err(|e| plain(e, "made"))
    }

    #[tauri::command]
    pub async fn meeting_rename(state: Lib<'_>, meeting_id: String, title: String) -> Result<String, String> {
        library(&state)?
            .meeting_rename(&meeting_id, &title)
            .await
            .map_err(|e| plain(e, "renamed"))
    }

    #[tauri::command]
    pub async fn meeting_discard_empty(state: Lib<'_>, meeting_id: String, title: String) -> Result<bool, String> {
        library(&state)?
            .meeting_discard_empty(&meeting_id, &title)
            .await
            .map_err(|e| plain(e, "tidied away"))
    }

    #[tauri::command]
    pub async fn meeting_delete(state: Lib<'_>, recorder: tauri::State<'_, Arc<Recorder>>, meeting_id: String) -> Result<Deleted, String> {
        let library = library(&state)?;
        // Not while speakers are being detected (it may be reading this audio), held to the end
        let _busy = crate::who_spoke::commands::AudioDelete::begin_for(&meeting_id)?;
        // As Delete audio now and the retry: the earlier app may hold this recording's files
        library
            .meeting_delete_when(&presence().await, &meeting_id, &recorder.roots())
            .await
            .map_err(|e| plain(e, "deleted"))
    }

    #[tauri::command]
    pub async fn meeting_open(state: Lib<'_>, meeting_id: String, first: Option<i64>) -> Result<Option<Opened>, String> {
        library(&state)?.meeting_open(&meeting_id, first.unwrap_or(400)).await.map_err(|e| {
            eprintln!("meetings: reading a meeting failed: {e:#}");
            "The meeting could not be read.".to_string()
        })
    }

    #[tauri::command]
    pub async fn meeting_lines(
        state: Lib<'_>,
        meeting_id: String,
        after: crate::library::LineCursor,
        limit: i64,
    ) -> Result<crate::library::LinePage, String> {
        library(&state)?
            .lines_after(&meeting_id, &after, limit.clamp(1, 5000))
            .await
            .map_err(|e| {
                eprintln!("meetings: reading lines failed: {e:#}");
                "The transcript could not be read.".to_string()
            })
    }

    #[tauri::command]
    pub async fn meeting_audio(state: Lib<'_>, meeting_id: String) -> Result<Option<AudioView>, String> {
        library(&state)?.meeting_audio(&meeting_id).await.map_err(|e| plain(e, "read"))
    }

    #[tauri::command]
    pub async fn meeting_keep_audio(state: Lib<'_>, meeting_id: String) -> Result<Option<AudioView>, String> {
        let library = library(&state)?;
        library.meeting_keep_audio(&meeting_id).await.map_err(|e| plain(e, "changed"))?;
        library.meeting_audio(&meeting_id).await.map_err(|e| plain(e, "read"))
    }

    /// The result, and the audio as it is now
    #[derive(Serialize)]
    pub struct AudioDone {
        pub result: AudioDeleted,
        pub audio: Option<AudioView>,
    }

    #[tauri::command]
    pub async fn meeting_delete_audio(
        state: Lib<'_>,
        recorder: tauri::State<'_, Arc<Recorder>>,
        meeting_id: String,
    ) -> Result<AudioDone, String> {
        let library = library(&state)?;
        // Not while speakers are being detected (it may be reading this audio), held to the end
        let _busy = crate::who_spoke::commands::AudioDelete::begin_for(&meeting_id)?;
        // As the sweep: the earlier app may be using this audio to find speakers or transcribe
        delete_gate(&presence().await)?;
        let result = library
            .meeting_delete_audio(&meeting_id, &recorder.roots())
            .await
            .map_err(|e| plain(e, "changed"))?;
        let audio = library.meeting_audio(&meeting_id).await.map_err(|e| plain(e, "read"))?;
        Ok(AudioDone { result, audio })
    }

    #[tauri::command]
    pub async fn meeting_show_folder(state: Lib<'_>, meeting_id: String) -> Result<(), String> {
        let folder = library(&state)?.meeting_folder(&meeting_id).await.map_err(|e| plain(e, "read"))?;
        #[cfg(target_os = "macos")]
        let mut command = std::process::Command::new("/usr/bin/open");
        // net: none; shows a local folder the person asked to see
        #[cfg(target_os = "windows")]
        let mut command = std::process::Command::new("explorer");
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let mut command = std::process::Command::new("xdg-open");
        command.arg(&folder).spawn().map(|_| ()).map_err(|e| {
            eprintln!("meetings: the recording folder was not shown: {e}");
            "The folder could not be shown.".to_string()
        })
    }

    #[tauri::command]
    pub async fn summary_save(state: Lib<'_>, meeting_id: String, markdown: String) -> Result<String, String> {
        library(&state)?
            .summary_save(&meeting_id, &markdown)
            .await
            .map_err(|e| plain(e, "changed"))
    }
}

#[cfg(test)]
#[path = "meetings_tests.rs"]
mod tests;
