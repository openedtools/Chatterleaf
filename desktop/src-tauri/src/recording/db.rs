//! What a recording writes into the library, in the rows the earlier app reads:
//!
//! * `meetings`: written when the recording starts (`meeting-<uuid>`, the title, created and
//!   updated times as RFC 3339, `folder_path`), so a crash never leaves a recording the library
//!   does not know. At the end `audio_state` says whether the audio file is there and `mode`
//!   how it was recorded. Audio retention is left unset (`audio_retention` NULL), which is how the
//!   earlier app marks a meeting its retention rules have not stamped yet; nothing is deleted.
//! * `transcripts`: one row per line as it arrives (`transcript-<uuid>`, the text, the wall clock
//!   time "HH:MM:SS", and the line's start, end and length in the recording). `speaker` is left
//!   empty, as the earlier app leaves it: it holds speaker slots found later, not audio sources.
//! * `meeting_user_notes`: bookmarks, as a list in the notes ("Bookmark at 1:05"), and any
//!   stretch where sound was lost ("Lost 2 s of audio at 4:10 (the disk would not take it)");
//!   after anything the person typed, never in its place.

use anyhow::Result;

use crate::library::Library;
use crate::writes::now_text;

/// A new meeting's id, in the earlier app's form
pub fn new_meeting_id() -> String {
    format!("meeting-{}", uuid::Uuid::new_v4())
}

pub fn new_line_id() -> String {
    format!("transcript-{}", uuid::Uuid::new_v4())
}

/// One line as it goes into the library
#[derive(Debug, Clone, PartialEq)]
pub struct NewLine {
    pub id: String,
    pub text: String,
    /// Wall clock "HH:MM:SS" when it was heard
    pub clock: String,
    pub start: f64,
    pub end: f64,
}

const BOOKMARK_PREFIX: &str = "Bookmark at ";
/// How a note about lost audio begins
pub const LOSS_PREFIX: &str = "Lost ";
/// How a note about speech the model failed on begins
pub const UNTRANSCRIBED_PREFIX: &str = "Could not transcribe ";
/// How a note about words lost with a transcript-only recording cut off begins
pub const MISSING_PREFIX: &str = "Some words may be missing ";

/// "1:05", "1:02:03"
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).floor() as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// The notes for the bookmarks and any lost audio: Markdown, and the same as the editor's blocks
pub fn recording_notes(marks: &[f64], losses: &[super::files::Loss]) -> (String, String) {
    notes_from_lines(&our_lines(marks, losses))
}

/// The lines a recording writes into the notes, without the bullet
pub(crate) fn our_lines(marks: &[f64], losses: &[super::files::Loss]) -> Vec<String> {
    marks
        .iter()
        .map(|m| format!("{BOOKMARK_PREFIX}{}", clock(*m)))
        .chain(losses.iter().map(super::files::Loss::describe))
        .collect()
}

/// The notes for these lines, each a bullet: Markdown, and the editor's blocks
pub(crate) fn notes_from_lines(lines: &[String]) -> (String, String) {
    let markdown = lines.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n");
    let blocks: Vec<serde_json::Value> = lines
        .iter()
        .map(|l| {
            serde_json::json!({
                "id": uuid::Uuid::new_v4().to_string(),
                "type": "bulletListItem",
                "props": { "textColor": "default", "backgroundColor": "default", "textAlignment": "left" },
                "content": [{ "type": "text", "text": l, "styles": {} }],
                "children": [],
            })
        })
        .collect();
    (markdown, serde_json::Value::Array(blocks).to_string())
}

/// True when the notes hold only what a recording wrote into them
pub(crate) fn only_ours(markdown: &str) -> bool {
    markdown.lines().map(str::trim).filter(|l| !l.is_empty()).all(|l| {
        [BOOKMARK_PREFIX, LOSS_PREFIX, UNTRANSCRIBED_PREFIX, MISSING_PREFIX]
            .iter()
            .any(|p| l.starts_with(&format!("- {p}")))
    })
}

impl Library {
    /// Makes the meeting a recording goes into
    pub async fn recording_create(&self, id: &str, title: &str, created_at: &str, folder_path: Option<&str>) -> Result<()> {
        let pool = self.writer().await?;
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_path) VALUES (?1, ?2, ?3, ?3, ?4)")
            .bind(id)
            .bind(title)
            .bind(created_at)
            .bind(folder_path)
            .execute(pool)
            .await?;
        Ok(())
    }

    /// AE6: whether a meeting made with notes only can take its first recording; its title, or in
    /// plain words why not
    pub async fn record_into_prepare(&self, id: &str) -> Result<std::result::Result<String, String>> {
        let pool = self.writer().await?;
        let row: Option<(String, Option<String>, Option<String>)> =
            sqlx::query_as("SELECT title, folder_path, origin_device FROM meetings WHERE id = ? AND delete_requested_at IS NULL")
                .bind(id)
                .fetch_optional(pool)
                .await?;
        let Some((title, folder, origin)) = row else {
            return Ok(Err("This meeting is not in the library any more.".into()));
        };
        if origin.is_some_and(|o| !o.trim().is_empty()) {
            return Ok(Err(
                "This meeting was recorded on another device, so it can only be recorded into there.".into(),
            ));
        }
        let (lines,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM transcripts WHERE meeting_id = ?")
            .bind(id)
            .fetch_one(pool)
            .await?;
        if folder.is_some_and(|f| !f.trim().is_empty()) || lines > 0 {
            return Ok(Err("This meeting already has a recording. Record more adds to it.".into()));
        }
        Ok(Ok(title))
    }

    /// AE6: gives a notes-first meeting the folder of its first recording, only while it has none
    pub async fn recording_adopt(&self, id: &str, folder_path: &str) -> Result<Adopted> {
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let before: Option<(Option<String>, Option<String>)> = sqlx::query_as("SELECT mode, kind FROM meetings WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
        let done = sqlx::query(
            "UPDATE meetings SET folder_path = ?, updated_at = ? WHERE id = ? AND COALESCE(TRIM(folder_path), '') = ''
               AND COALESCE(TRIM(origin_device), '') = '' AND delete_requested_at IS NULL",
        )
        .bind(folder_path)
        .bind(now_text())
        .bind(id)
        .execute(&mut *tx)
        .await?;
        if done.rows_affected() == 0 {
            anyhow::bail!("the meeting already has a recording or is gone");
        }
        tx.commit().await?;
        let (mode, kind) = before.unwrap_or_default();
        Ok(Adopted { mode, kind })
    }

    /// AE6: undoes `recording_adopt` (and the `recording_mark` after it) when the recording could
    /// not start after all: the meeting gets back the mode and kind it had before
    pub async fn recording_unadopt(&self, id: &str, folder_path: &str, before: &Adopted) -> Result<()> {
        let pool = self.writer().await?;
        sqlx::query("UPDATE meetings SET folder_path = NULL, mode = ?, kind = ? WHERE id = ? AND folder_path = ?")
            .bind(&before.mode)
            .bind(&before.kind)
            .bind(id)
            .bind(folder_path)
            .execute(pool)
            .await?;
        Ok(())
    }

    /// True when the meeting is in the library (and not waiting to be deleted)
    pub async fn meeting_exists(&self, id: &str) -> Result<bool> {
        let pool = self.writer().await?;
        let found: Option<(String,)> = sqlx::query_as("SELECT id FROM meetings WHERE id = ? AND delete_requested_at IS NULL")
            .bind(id)
            .fetch_optional(pool)
            .await?;
        Ok(found.is_some())
    }

    /// Adds a line to a meeting being recorded
    pub async fn recording_add_line(&self, meeting_id: &str, line: &NewLine) -> Result<()> {
        // Both or neither, so a line that failed can be added again
        let mut tx = self.writer().await?.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query(
            "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&line.id)
        .bind(meeting_id)
        .bind(&line.text)
        .bind(&line.clock)
        .bind(line.start)
        .bind(line.end)
        .bind(line.end - line.start)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE meetings SET updated_at = ? WHERE id = ?")
            .bind(now_text())
            .bind(meeting_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Writes the bookmarks and any lost audio into the meeting's notes. While the notes hold only
    /// such lines they are written whole; once the person has typed, the missing ones are added
    /// after their text. Returns false when nothing changed.
    pub async fn recording_notes(&self, meeting_id: &str, marks: &[f64], losses: &[super::files::Loss]) -> Result<bool> {
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let existing: Option<(String,)> = sqlx::query_as("SELECT body_markdown FROM meeting_user_notes WHERE meeting_id = ?")
            .bind(meeting_id)
            .fetch_optional(&mut *tx)
            .await?;
        if existing.as_ref().is_some_and(|(md,)| !only_ours(md)) {
            // The person typed too: ours go after their text, which stays as it is
            let added = crate::notes::add_lines_after(&mut tx, meeting_id, &our_lines(marks, losses)).await?;
            tx.commit().await?;
            return Ok(added);
        }
        let (markdown, blocks) = recording_notes(marks, losses);
        sqlx::query(
            "INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(meeting_id) DO UPDATE SET body_blocks = excluded.body_blocks, body_markdown = excluded.body_markdown, updated_at = excluded.updated_at",
        )
        .bind(meeting_id)
        .bind(&blocks)
        .bind(&markdown)
        .bind(now_text())
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(true)
    }

    /// Speech noted as not transcribed was tried again: the notes about it (`before`) go, and those
    /// about what is still not (`after`) are there. Other lines stay as they are, and so do notes
    /// the person typed in.
    pub async fn retried_notes(&self, meeting_id: &str, before: &[super::files::Loss], after: &[super::files::Loss]) -> Result<()> {
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let existing: Option<(String,)> = sqlx::query_as("SELECT body_markdown FROM meeting_user_notes WHERE meeting_id = ?")
            .bind(meeting_id)
            .fetch_optional(&mut *tx)
            .await?;
        let Some((existing,)) = existing.filter(|(md,)| only_ours(md)) else {
            return Ok(());
        };
        let (gone, still) = (our_lines(&[], before), our_lines(&[], after));
        let lines: Vec<String> = existing
            .lines()
            .map(|l| l.trim().trim_start_matches("- ").to_string())
            .filter(|l| !l.is_empty() && !gone.contains(l))
            .chain(still)
            .collect();
        let (markdown, blocks) = notes_from_lines(&lines);
        sqlx::query("UPDATE meeting_user_notes SET body_blocks = ?, body_markdown = ?, updated_at = ? WHERE meeting_id = ?")
            .bind(&blocks)
            .bind(&markdown)
            .bind(now_text())
            .bind(meeting_id)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(())
    }

    /// Marks a meeting as changed just now (while it is recorded or saved, see `heartbeat`)
    pub async fn touch_meeting(&self, meeting_id: &str) -> Result<()> {
        let pool = self.writer().await?;
        sqlx::query("UPDATE meetings SET updated_at = ? WHERE id = ? AND delete_requested_at IS NULL")
            .bind(now_text())
            .bind(meeting_id)
            .execute(pool)
            .await?;
        Ok(())
    }

    /// Marks a recording finished: whether its audio file is there. A transcript-only recording
    /// stays `transcript_only`.
    pub async fn recording_finish(&self, meeting_id: &str, audio_present: bool, folder_path: Option<&str>) -> Result<()> {
        let pool = self.writer().await?;
        sqlx::query(
            "UPDATE meetings SET audio_state = ?, mode = CASE WHEN mode = 'transcript_only' THEN mode ELSE 'audio' END, updated_at = ?, folder_path = COALESCE(?, folder_path)
             WHERE id = ?",
        )
        .bind(if audio_present { "present" } else { "none" })
        .bind(now_text())
        .bind(folder_path)
        .bind(meeting_id)
        .execute(pool)
        .await?;
        Ok(())
    }

    /// The lines a meeting has, by start time (for recovery: what is already in the library)
    pub async fn recording_line_spans(&self, meeting_id: &str) -> Result<Vec<(f64, f64)>> {
        let pool = self.writer().await?;
        let rows: Vec<(Option<f64>, Option<f64>)> =
            sqlx::query_as("SELECT audio_start_time, audio_end_time FROM transcripts WHERE meeting_id = ?")
                .bind(meeting_id)
                .fetch_all(pool)
                .await?;
        Ok(rows
            .into_iter()
            .map(|(s, e)| {
                let s = s.unwrap_or(0.0);
                (s, e.unwrap_or(s).max(s))
            })
            .collect())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::sample;
    use chrono::{DateTime, Utc};
    use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
    use std::path::{Path, PathBuf};

    pub(crate) async fn sample_library() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::data_dir::DATABASE_FILE);
        sample::create(&path).await.unwrap();
        (dir, path)
    }

    pub(crate) async fn raw(path: &Path) -> SqlitePool {
        SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(SqliteConnectOptions::new().filename(path))
            .await
            .unwrap()
    }

    /// Reads a meeting the way the earlier app's models do: times as chrono UTC times, the
    /// transcript columns it maps
    pub(crate) async fn as_the_earlier_app_reads(
        path: &Path,
        id: &str,
    ) -> (String, Vec<(String, String, Option<f64>, Option<f64>, Option<f64>)>, String) {
        let pool = raw(path).await;
        let (title, _created, _updated, _folder): (String, DateTime<Utc>, DateTime<Utc>, Option<String>) =
            sqlx::query_as("SELECT title, created_at, updated_at, folder_path FROM meetings WHERE id = ?")
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap();
        let lines = sqlx::query_as("SELECT transcript, timestamp, audio_start_time, audio_end_time, duration FROM transcripts WHERE meeting_id = ? ORDER BY audio_start_time")
            .bind(id)
            .fetch_all(&pool)
            .await
            .unwrap();
        let (state,): (String,) = sqlx::query_as("SELECT audio_state FROM meetings WHERE id = ?")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
        pool.close().await;
        (title, lines, state)
    }

    #[tokio::test]
    async fn a_recording_reads_back_here_and_as_the_earlier_app_reads_it() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let id = new_meeting_id();
        library
            .recording_create(&id, "Meeting, 20 Dec 2026 09:05", &now_text(), Some("/made/up/folder"))
            .await
            .unwrap();
        for (i, text) in ["The pond needs a new pump.", "Agreed, before spring."].iter().enumerate() {
            let line = NewLine {
                id: new_line_id(),
                text: text.to_string(),
                clock: "09:05:10".into(),
                start: i as f64 * 3.0,
                end: i as f64 * 3.0 + 2.5,
            };
            library.recording_add_line(&id, &line).await.unwrap();
        }
        library.recording_finish(&id, true, None).await.unwrap();
        let m = library.meeting(&id).await.unwrap().unwrap();
        assert_eq!(m.segments.len(), 2);
        assert_eq!(m.length_s, Some(5.5));
        let (title, lines, state) = as_the_earlier_app_reads(&path, &id).await;
        assert_eq!(title, "Meeting, 20 Dec 2026 09:05");
        assert_eq!(lines[1].0, "Agreed, before spring.");
        assert_eq!(lines[1].4, Some(2.5));
        assert_eq!(state, "present");
        assert!(library.listing().await.unwrap().meetings.iter().any(|row| row.id == id));
    }

    #[tokio::test]
    async fn bookmarks_go_into_the_notes_and_after_anything_typed() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let id = new_meeting_id();
        library.recording_create(&id, "Pond", &now_text(), None).await.unwrap();
        assert!(library.recording_notes(&id, &[65.2], &[]).await.unwrap());
        assert!(library.recording_notes(&id, &[65.2, 3725.0], &[]).await.unwrap());
        let m = library.meeting(&id).await.unwrap().unwrap();
        assert_eq!(m.notes_markdown.as_deref(), Some("- Bookmark at 1:05\n- Bookmark at 1:02:05"));
        // Lost audio is told in the same list, and the list can still be rewritten after it
        let lost = super::super::files::Loss {
            at: 250.0,
            seconds: 2.4,
            kind: super::super::files::LossKind::Disk,
        };
        assert!(library
            .recording_notes(&id, &[65.2, 3725.0], std::slice::from_ref(&lost))
            .await
            .unwrap());
        assert!(library.recording_notes(&id, &[65.2, 3725.0], &[lost]).await.unwrap());
        let m = library.meeting(&id).await.unwrap().unwrap();
        assert_eq!(
            m.notes_markdown.as_deref(),
            Some("- Bookmark at 1:05\n- Bookmark at 1:02:05\n- Lost 2 s of audio at 4:10 (the disk would not take it)")
        );
        let pool = raw(&path).await;
        let (blocks,): (String,) = sqlx::query_as("SELECT body_blocks FROM meeting_user_notes WHERE meeting_id = ?")
            .bind(&id)
            .fetch_one(&pool)
            .await
            .unwrap();
        let blocks: serde_json::Value = serde_json::from_str(&blocks).unwrap();
        assert_eq!(blocks[1]["content"][0]["text"], "Bookmark at 1:02:05");
        pool.close().await;
        // The person types: what they wrote stays as it is, and a later bookmark goes after it
        let typed =
            "Bring the net\n- Bookmark at 1:05\n- Bookmark at 1:02:05\n- Lost 2 s of audio at 4:10 (the disk would not take it)\nAsk Sam";
        library.save_notes(&id, typed, None).await.unwrap();
        assert!(library.recording_notes(&id, &[65.2, 3725.0, 90.0], &[]).await.unwrap());
        assert!(!library.recording_notes(&id, &[65.2, 90.0], &[]).await.unwrap(), "nothing new");
        let notes = library.notes(&id).await.unwrap();
        assert_eq!(notes.markdown, format!("{typed}\n- Bookmark at 1:30"));
        assert!(notes.editable);
    }
}

/// AE6: what a notes-first meeting had before a recording was started into it, so a start that
/// fails can put it back
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Adopted {
    pub mode: Option<String>,
    pub kind: Option<String>,
}
