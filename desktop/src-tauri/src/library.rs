//! The meeting library: an existing SQLite database, opened as it is. This module never creates a
//! database and never runs or changes schema migrations; it refuses a library at a schema version
//! it does not know (see `schema`).
//!
//! Reading uses a read-only connection. The few things the app writes (summaries, automatic
//! names, the AI choice: `writes`) go through a second connection opened only when the first
//! write happens, and only into tables and columns the earlier app already has, in the shapes it
//! reads.

use std::path::Path;

use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, NaiveDateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};

use crate::schema;

/// A folder people made to sort their meetings
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Folder {
    pub id: String,
    pub name: String,
    /// Its leaf colour, 0 to 3, by the order folders were made in (see `folders`)
    pub leaf: u8,
}

/// One meeting in the list
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct MeetingRow {
    pub id: String,
    pub title: String,
    /// When it was recorded, UTC, RFC 3339 with milliseconds; None when the stored time is unreadable
    pub created_at: Option<String>,
    pub folder_id: Option<String>,
    /// "thoughts" for a recording of one person's own thoughts; None for a meeting
    pub kind: Option<String>,
    /// How long it is: where its last transcript line ends, in seconds
    pub length_s: Option<f64>,
    /// How its notes begin, for the list to show while it has no name of its own
    pub opening: Option<String>,
}

/// Everything the list needs: folders by name, meetings newest first
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Listing {
    pub folders: Vec<Folder>,
    pub meetings: Vec<MeetingRow>,
}

/// One line of a transcript
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Segment {
    pub id: String,
    pub text: String,
    /// Seconds from the start of the recording
    pub start: Option<f64>,
    pub end: Option<f64>,
    /// The speaker slot ("S1", "S2") or the audio source ("mic", "system") the line came from
    pub speaker_key: Option<String>,
    /// The person linked to the speaker slot, when one was named
    pub speaker_name: Option<String>,
    /// The line's first text when it was changed (by hand or by the transcript check)
    pub edited_from: Option<String>,
}

/// One saved meeting, whole
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Meeting {
    pub id: String,
    pub title: String,
    pub created_at: Option<String>,
    pub folder: Option<Folder>,
    pub kind: Option<String>,
    pub length_s: Option<f64>,
    pub summary_markdown: Option<String>,
    pub notes_markdown: Option<String>,
    pub segments: Vec<Segment>,
    /// Recorded on another device and synced here: read only (the library refuses changes)
    pub elsewhere: bool,
    /// The summary's state: "completed", "pending" (being written), "failed", "cancelled"; None
    /// when none was ever asked for
    pub summary_status: Option<String>,
    /// Why the last summary failed
    pub summary_error: Option<String>,
    /// When each decision in the summary was made, where the summary says
    pub decision_times: Vec<DecisionTime>,
    /// The person pasted this summary in themselves, so it is replaced only after a yes
    pub summary_pasted: bool,
}

/// A decision and the time in the recording it was made
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DecisionTime {
    pub text: String,
    /// Seconds from the start of the recording
    pub at: f64,
}

/// An open library
pub struct Library {
    pub(crate) pool: SqlitePool,
    pub(crate) path: std::path::PathBuf,
    pub(crate) writer: tokio::sync::OnceCell<SqlitePool>,
}

/// Meetings waiting to be deleted are never shown
const SHOWN: &str = "m.delete_requested_at IS NULL";

/// A meeting's length: where its last line ends
const LENGTH: &str = "(SELECT MAX(COALESCE(t.audio_end_time, t.audio_start_time)) FROM transcripts t WHERE t.meeting_id = m.id)";

impl Library {
    /// Opens an existing library, read only for now. Refuses a missing file (it is never
    /// created) and a library whose schema this app does not know.
    pub async fn open(path: &Path) -> Result<Library> {
        if !path.is_file() {
            return Err(anyhow!("No library was found at {}.", path.display()));
        }
        let options = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(false)
            // Nothing in the app writes yet: read only until a phase needs to write (review of AE1)
            .read_only(true)
            .foreign_keys(true)
            // As the earlier app does: deleted text is overwritten, not left in free pages
            .pragma("secure_delete", "ON");
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .with_context(|| "The library could not be opened.")?;
        if let Err(problem) = check_schema(&pool).await {
            pool.close().await;
            return Err(problem);
        }
        Ok(Library {
            pool,
            path: path.to_path_buf(),
            writer: tokio::sync::OnceCell::new(),
        })
    }

    pub async fn close(self) {
        self.pool.close().await;
        if let Some(writer) = self.writer.get() {
            writer.close().await;
        }
    }

    /// Folders by name, and the meetings to show, newest first
    pub async fn listing(&self) -> Result<Listing> {
        let folders = self.folders().await?;
        type Row = (String, String, String, Option<String>, Option<String>, Option<f64>, Option<String>);
        let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT m.id, m.title, CAST(m.created_at AS TEXT), m.folder_id, m.kind, {LENGTH},
             (SELECT SUBSTR(u.body_markdown, 1, 1000) FROM meeting_user_notes u WHERE u.meeting_id = m.id) FROM meetings m WHERE {SHOWN}"
        )))
        .fetch_all(&self.pool)
        .await?;
        let mut meetings: Vec<(Option<DateTime<Utc>>, MeetingRow)> = rows
            .into_iter()
            .map(|(id, title, created, folder_id, kind, length_s, notes)| {
                let when = parse_time(&created);
                (
                    when,
                    MeetingRow {
                        id,
                        title,
                        created_at: when.map(format_time),
                        folder_id,
                        kind,
                        length_s,
                        opening: notes.as_deref().and_then(crate::typed::first_words),
                    },
                )
            })
            .collect();
        // Newest first; unreadable times last
        meetings.sort_by(|(a, ra), (b, rb)| b.cmp(a).then_with(|| ra.id.cmp(&rb.id)));
        Ok(Listing {
            folders,
            meetings: meetings.into_iter().map(|(_, row)| row).collect(),
        })
    }

    /// One meeting with its summary, notes and transcript; None when there is no such meeting to show
    pub async fn meeting(&self, id: &str) -> Result<Option<Meeting>> {
        self.meeting_with(id, None).await
    }

    /// One meeting, with only the lines in `page` (offset and how many) when given (AE6: long
    /// transcripts load in pages)
    pub async fn meeting_with(&self, id: &str, page: Option<(i64, i64)>) -> Result<Option<Meeting>> {
        type Row = (
            String,
            String,
            String,
            Option<String>,
            Option<f64>,
            Option<String>,
            Option<String>,
            bool,
        );
        let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT m.id, m.title, CAST(m.created_at AS TEXT), m.kind, {LENGTH}, f.id, f.name, m.origin_device IS NOT NULL
             FROM meetings m LEFT JOIN folders f ON f.id = m.folder_id
             WHERE m.id = ? AND {SHOWN}"
        )))
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        let Some((id, title, created, kind, length_s, folder_id, _folder_name, elsewhere)) = row else {
            return Ok(None);
        };
        let folder = match folder_id {
            Some(folder_id) => self.folders().await?.into_iter().find(|f| f.id == folder_id),
            None => None,
        };

        // While a new summary is being made, or after one failed, the earlier summary waits in the
        // backup column, and that is the one to show
        let summary: Option<(Option<String>, String, Option<String>)> =
            sqlx::query_as("SELECT COALESCE(result_backup, result), status, error FROM summary_processes WHERE meeting_id = ?")
                .bind(&id)
                .fetch_optional(&self.pool)
                .await?;
        let (summary_json, summary_status, summary_error) = match summary {
            Some((json, status, error)) => {
                let status = status.to_ascii_lowercase();
                let error = (status == "failed").then_some(error).flatten();
                (json, Some(status), error)
            }
            None => (None, None, None),
        };
        let summary_markdown = summary_json.as_deref().and_then(summary_text);
        let decision_times = summary_json.as_deref().map(decision_times).unwrap_or_default();
        let summary_pasted = summary_markdown.is_some() && summary_json.as_deref().is_some_and(crate::summary_formats::pasted);

        let notes: Option<(String,)> = sqlx::query_as("SELECT body_markdown FROM meeting_user_notes WHERE meeting_id = ?")
            .bind(&id)
            .fetch_optional(&self.pool)
            .await?;
        let notes_markdown = notes.map(|(n,)| n).filter(|n| !n.trim().is_empty());

        let segments = self.lines(&id, page).await?;

        Ok(Some(Meeting {
            id,
            title,
            created_at: parse_time(&created).map(format_time),
            folder,
            kind,
            length_s,
            summary_markdown,
            notes_markdown,
            segments,
            elsewhere,
            summary_status,
            summary_error,
            decision_times,
            summary_pasted,
        }))
    }
}

/// Where a page of lines ended: the order key of its last line (AE6). The next page starts after
/// it, so lines merged, restored or deleted meanwhile never shift what is read next.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct LineCursor {
    pub start: f64,
    pub at: String,
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct LinePage {
    pub lines: Vec<Segment>,
    /// None when the page reached the end
    pub next: Option<LineCursor>,
}

type LineRow = (
    String,
    String,
    Option<f64>,
    Option<f64>,
    Option<String>,
    Option<String>,
    Option<String>,
    f64,
    String,
);

const LINE_COLUMNS: &str = "SELECT t.id, t.transcript, t.audio_start_time, t.audio_end_time, t.speaker, p.name, t.original_text,
                COALESCE(t.audio_start_time, 0), CAST(t.timestamp AS TEXT)
             FROM transcripts t
             LEFT JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
             LEFT JOIN people p ON p.id = s.person_id";

/// Rows as lines, with the cursor after the last when `limit` rows came (there may be more)
fn line_page(rows: Vec<LineRow>, limit: i64) -> LinePage {
    let next = (limit > 0 && rows.len() as i64 >= limit)
        .then(|| {
            rows.last().map(|r| LineCursor {
                start: r.7,
                at: r.8.clone(),
                id: r.0.clone(),
            })
        })
        .flatten();
    let lines = rows
        .into_iter()
        .map(|(id, text, start, end, speaker_key, speaker_name, edited_from, _, _)| Segment {
            id,
            text,
            start,
            end,
            speaker_key: speaker_key.filter(|k| !k.trim().is_empty()),
            speaker_name: speaker_name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()),
            edited_from,
        })
        .collect();
    LinePage { lines, next }
}

impl Library {
    /// AE6: the lines after `after`, in time order, `limit` of them
    pub async fn lines_after(&self, id: &str, after: &LineCursor, limit: i64) -> Result<LinePage> {
        let rows: Vec<LineRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{LINE_COLUMNS}
             WHERE t.meeting_id = ? AND (COALESCE(t.audio_start_time, 0), CAST(t.timestamp AS TEXT), t.id) > (?, ?, ?)
             ORDER BY COALESCE(t.audio_start_time, 0), CAST(t.timestamp AS TEXT), t.id
             LIMIT ?"
        )))
        .bind(id)
        .bind(after.start)
        .bind(&after.at)
        .bind(&after.id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(line_page(rows, limit))
    }

    /// The first `limit` lines (all of them with -1), and where the next page starts
    pub async fn first_lines(&self, id: &str, limit: i64) -> Result<LinePage> {
        let rows: Vec<LineRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "{LINE_COLUMNS}
             WHERE t.meeting_id = ?
             ORDER BY COALESCE(t.audio_start_time, 0), CAST(t.timestamp AS TEXT), t.id
             LIMIT ?"
        )))
        .bind(id)
        .bind(limit)
        .fetch_all(&self.pool)
        .await?;
        Ok(line_page(rows, limit))
    }

    /// A meeting's lines in time order; with `page`, only `(offset, how many)` of them
    pub async fn lines(&self, id: &str, page: Option<(i64, i64)>) -> Result<Vec<Segment>> {
        type Line = (
            String,
            String,
            Option<f64>,
            Option<f64>,
            Option<String>,
            Option<String>,
            Option<String>,
        );
        let (offset, limit) = page.unwrap_or((0, -1));
        let lines: Vec<Line> = sqlx::query_as(
            "SELECT t.id, t.transcript, t.audio_start_time, t.audio_end_time, t.speaker, p.name, t.original_text
             FROM transcripts t
             LEFT JOIN meeting_speakers s ON s.meeting_id = t.meeting_id AND s.speaker_key = t.speaker
             LEFT JOIN people p ON p.id = s.person_id
             WHERE t.meeting_id = ?
             ORDER BY COALESCE(t.audio_start_time, 0), t.timestamp, t.id
             LIMIT ? OFFSET ?",
        )
        .bind(id)
        .bind(limit)
        .bind(offset.max(0))
        .fetch_all(&self.pool)
        .await?;
        Ok(lines
            .into_iter()
            .map(|(id, text, start, end, speaker_key, speaker_name, edited_from)| Segment {
                id,
                text,
                start,
                end,
                speaker_key: speaker_key.filter(|k| !k.trim().is_empty()),
                speaker_name: speaker_name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()),
                edited_from,
            })
            .collect())
    }
}

/// Reads the schema versions and refuses what this app does not know
async fn check_schema(pool: &SqlitePool) -> Result<()> {
    let has_record: Option<(String,)> = sqlx::query_as("SELECT name FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations'")
        .fetch_optional(pool)
        .await
        .map_err(|_| anyhow!("{}", schema::SchemaProblem::NotALibrary))?;
    if has_record.is_none() {
        return Err(anyhow!("{}", schema::SchemaProblem::NotALibrary));
    }
    let applied: Vec<(i64, bool)> = sqlx::query_as("SELECT version, success FROM _sqlx_migrations")
        .fetch_all(pool)
        .await?;
    schema::check(&applied).map_err(|problem| anyhow!("{problem}"))
}

/// The summary's text from its stored JSON, in any of the shapes the earlier app saved
/// (`summary_formats`); None when there is none
fn summary_text(json: &str) -> Option<String> {
    crate::summary_formats::readable(json)
}

/// The decision times this app stores beside the summary (`decision_times`, a key the earlier
/// app does not read); none when absent or unreadable
fn decision_times(json: &str) -> Vec<DecisionTime> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    value
        .get(crate::summary::DECISION_TIMES_KEY)
        .and_then(|v| serde_json::from_value::<Vec<DecisionTime>>(v.clone()).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d.at.is_finite() && d.at >= 0.0)
        .collect()
}

/// Stored times come in a few shapes: RFC 3339, or a date and time with a space, with or without
/// an offset. A time without an offset is UTC.
pub fn parse_time(text: &str) -> Option<DateTime<Utc>> {
    let text = text.trim();
    if let Ok(t) = DateTime::parse_from_rfc3339(text) {
        return Some(t.with_timezone(&Utc));
    }
    for shape in ["%Y-%m-%d %H:%M:%S%.f%:z", "%Y-%m-%d %H:%M:%S%.f%z"] {
        if let Ok(t) = DateTime::parse_from_str(text, shape) {
            return Some(t.with_timezone(&Utc));
        }
    }
    for shape in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S%.f"] {
        if let Ok(t) = NaiveDateTime::parse_from_str(text, shape) {
            return Some(t.and_utc());
        }
    }
    None
}

pub fn format_time(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;

    async fn sample_library() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::data_dir::DATABASE_FILE);
        sample::create(&path).await.unwrap();
        (dir, path)
    }

    async fn raw(path: &Path) -> SqlitePool {
        SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(SqliteConnectOptions::new().filename(path))
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn opens_the_sample_library() {
        let (_dir, path) = sample_library().await;
        Library::open(&path).await.unwrap().close().await;
    }

    #[tokio::test]
    async fn lists_folders_by_name_and_meetings_newest_first() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let listing = library.listing().await.unwrap();
        let folders: Vec<&str> = listing.folders.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(folders, ["Garden Club", "Neighbourhood", "Pond Watch"]);
        let titles: Vec<&str> = listing.meetings.iter().map(|m| m.title.as_str()).collect();
        assert_eq!(
            titles,
            [
                "Pond committee",
                "Planting plan",
                "Show prep",
                "Heron sighting follow-up",
                "Lily pad survey"
            ]
        );
        assert_eq!(listing.meetings[0].folder_id.as_deref(), Some(sample::GARDEN));
        assert_eq!(listing.meetings[0].length_s, Some(1920.0));
        // A time stored with a space and no offset is read as UTC
        assert_eq!(listing.meetings[3].created_at.as_deref(), Some("2026-08-05T16:30:00.000Z"));
        assert_eq!(listing.meetings[3].folder_id, None);
        library.close().await;
    }

    #[tokio::test]
    async fn meetings_waiting_to_be_deleted_are_not_shown() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let listing = library.listing().await.unwrap();
        assert!(listing.meetings.iter().all(|m| m.id != sample::BEING_DELETED));
        assert_eq!(library.meeting(sample::BEING_DELETED).await.unwrap(), None);
        library.close().await;
    }

    #[tokio::test]
    async fn gets_a_meeting_with_summary_notes_and_transcript_in_order() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let m = library.meeting(sample::POND_MEETING).await.unwrap().unwrap();
        assert_eq!(m.title, "Pond committee");
        assert_eq!(m.created_at.as_deref(), Some("2026-11-12T10:00:00.000Z"));
        assert_eq!(
            m.folder,
            Some(Folder {
                id: sample::GARDEN.into(),
                name: "Garden Club".into(),
                leaf: 0
            })
        );
        assert_eq!(m.length_s, Some(1920.0));
        let summary = m.summary_markdown.as_deref().unwrap();
        assert!(summary.contains("## Decisions") && summary.contains("## Action items"));
        assert!(m.notes_markdown.as_deref().unwrap().contains("weather-resistant"));
        let starts: Vec<f64> = m.segments.iter().map(|s| s.start.unwrap()).collect();
        assert!(starts.windows(2).all(|w| w[0] <= w[1]), "lines come in time order");
        assert_eq!(m.segments.len(), 11);
        assert_eq!(m.segments[3].text, "Great, decision made: two benches.");
        // A named speaker slot shows the person
        let names: Vec<&str> = m.segments[..3].iter().filter_map(|s| s.speaker_name.as_deref()).collect();
        assert_eq!(names, ["Sam", "Priya", "Lou"]);
        // An unnamed one keeps its slot
        let heron = library.meeting(sample::HERON).await.unwrap().unwrap();
        assert_eq!(heron.segments[0].speaker_key.as_deref(), Some("S1"));
        assert_eq!(heron.segments[0].speaker_name, None);
        library.close().await;
    }

    #[tokio::test]
    async fn the_earlier_summary_is_shown_while_a_new_one_is_made() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let m = library.meeting(sample::LILY_PADS).await.unwrap().unwrap();
        assert_eq!(m.summary_markdown.as_deref(), Some("Counted 42 lily pads on the east side."));
        // No notes and no summary come back as None, not as empty text
        let m = library.meeting(sample::HERON).await.unwrap().unwrap();
        assert_eq!(m.summary_markdown, None);
        assert_eq!(m.notes_markdown, None);
        assert_eq!(m.folder, None);
        library.close().await;
    }

    #[tokio::test]
    async fn an_unknown_meeting_is_none() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        assert_eq!(library.meeting("no-such-meeting").await.unwrap(), None);
        library.close().await;
    }

    #[tokio::test]
    async fn refuses_a_library_changed_by_a_newer_app_and_leaves_it_alone() {
        let (_dir, path) = sample_library().await;
        let pool = raw(&path).await;
        sqlx::query(
            "INSERT INTO _sqlx_migrations (version, description, installed_on, success, checksum, execution_time)
             VALUES (20991231000000, 'from_the_future', '2099-12-31 00:00:00', 1, x'00', 0)",
        )
        .execute(&pool)
        .await
        .unwrap();
        pool.close().await;
        let err = Library::open(&path).await.err().unwrap().to_string();
        assert!(err.contains("newer version"), "{err}");
        assert!(err.contains("20991231000000"), "{err}");
    }

    #[tokio::test]
    async fn refuses_a_missing_file_without_creating_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::data_dir::DATABASE_FILE);
        let err = Library::open(&path).await.err().unwrap().to_string();
        assert!(err.contains("No library"), "{err}");
        assert!(!path.exists());
    }

    #[tokio::test]
    async fn refuses_a_database_that_is_not_a_library() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("other.sqlite");
        let pool = SqlitePoolOptions::new()
            .connect_with(SqliteConnectOptions::new().filename(&path).create_if_missing(true))
            .await
            .unwrap();
        sqlx::query("CREATE TABLE notes (id TEXT)").execute(&pool).await.unwrap();
        pool.close().await;
        let err = Library::open(&path).await.err().unwrap().to_string();
        assert!(err.contains("not a Chatterleaf library"), "{err}");
    }

    #[tokio::test]
    async fn opening_and_reading_change_nothing_in_the_schema() {
        let (_dir, path) = sample_library().await;
        let snapshot = |pool: SqlitePool| async move {
            let schema: Vec<(String, Option<String>)> = sqlx::query_as("SELECT name, sql FROM sqlite_master ORDER BY name")
                .fetch_all(&pool)
                .await
                .unwrap();
            let versions: Vec<(i64, Vec<u8>)> = sqlx::query_as("SELECT version, checksum FROM _sqlx_migrations ORDER BY version")
                .fetch_all(&pool)
                .await
                .unwrap();
            pool.close().await;
            (schema, versions)
        };
        let before = snapshot(raw(&path).await).await;
        let library = Library::open(&path).await.unwrap();
        library.listing().await.unwrap();
        library.meeting(sample::POND_MEETING).await.unwrap();
        library.close().await;
        assert_eq!(snapshot(raw(&path).await).await, before);
    }

    #[test]
    fn reads_every_stored_time_shape() {
        let want = Some("2026-03-14T10:00:00.000Z".to_string());
        for text in [
            "2026-03-14T10:00:00Z",
            "2026-03-14T11:00:00+01:00",
            "2026-03-14 10:00:00",
            "2026-03-14T10:00:00",
            "2026-03-14 10:00:00.000+00:00",
        ] {
            assert_eq!(parse_time(text).map(format_time), want, "{text}");
        }
        assert_eq!(parse_time("last Tuesday"), None);
    }

    #[test]
    fn reads_the_summary_text_from_its_json() {
        assert_eq!(summary_text(r###"{"markdown":"## Hi"}"###).as_deref(), Some("## Hi"));
        assert_eq!(summary_text(r#"{"markdown":"  "}"#), None);
        assert_eq!(summary_text(r#"{"other":1}"#), None);
        assert_eq!(summary_text("not json"), None);
    }

    /// The UI tests run on a copy of what this module returns for the sample library, kept in
    /// desktop/tests/fixtures/library.json. Run with UPDATE_FIXTURE=1 to write it again.
    #[tokio::test]
    async fn the_ui_fixture_matches_the_sample_library() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let listing = library.listing().await.unwrap();
        let mut meetings = serde_json::Map::new();
        for row in &listing.meetings {
            let m = library.meeting(&row.id).await.unwrap().unwrap();
            meetings.insert(row.id.clone(), serde_json::to_value(m).unwrap());
        }
        let people = library.people().await.unwrap();
        let mut met = serde_json::Map::new();
        for p in &people {
            met.insert(
                p.id.clone(),
                serde_json::to_value(library.person_meetings(&p.id).await.unwrap()).unwrap(),
            );
        }
        library.close().await;
        let fixture = serde_json::json!({ "listing": listing, "meetings": meetings, "people": people, "person_meetings": met });
        let text = serde_json::to_string_pretty(&fixture).unwrap() + "\n";
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/library.json");
        if std::env::var("UPDATE_FIXTURE").is_ok_and(|v| v == "1") {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, &text).unwrap();
        }
        let saved = std::fs::read_to_string(&file).expect("run once with UPDATE_FIXTURE=1 to write the fixture");
        assert_eq!(saved, text, "the UI fixture is out of date: run the tests with UPDATE_FIXTURE=1");
    }
}

#[cfg(test)]
pub mod tests_support {
    use super::Meeting;

    /// A meeting with nothing in it, for tests to fill in
    pub fn empty_meeting() -> Meeting {
        Meeting {
            id: "meeting-test".into(),
            title: "Test".into(),
            created_at: None,
            folder: None,
            kind: None,
            length_s: None,
            summary_markdown: None,
            notes_markdown: None,
            segments: Vec::new(),
            elsewhere: false,
            summary_status: None,
            summary_error: None,
            decision_times: Vec::new(),
            summary_pasted: false,
        }
    }
}
