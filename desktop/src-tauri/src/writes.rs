//! What the app writes into the library, and the settings it reads for AI. Everything goes into
//! tables and columns the earlier app already has, in the shapes it reads, so a summary written
//! here shows in the earlier app and a choice made in either app carries over:
//!
//! * `summary_processes`: one row per meeting. While a summary is written the row is `PENDING`
//!   with the earlier summary kept in `result_backup`; it ends `completed` with the new summary
//!   as `{"markdown": ...}` in `result`, or `failed` / `cancelled` with the earlier one put back.
//!   Each step checks `start_time`, so a newer request always wins over an older one.
//! * `meetings.title`: an automatic name, only while the title is still the default one, and
//!   only if nobody renamed it while the model worked.
//! * `settings` (row `'1'`): `provider`, `model`, `ollamaEndpoint`, `customOpenAIConfig`.
//! * `cloud_settings.allow_cloud`: the switch for sending to cloud services.
//!
//! The write connection is opened at the first write, never runs migrations, and goes only to the
//! library the app opened (in development, the test library `CHATTERLEAF_DATA_DIR` names).

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use chrono::{SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};

use crate::library::Library;

/// Times as the earlier app writes them (RFC 3339 with an offset)
pub fn now_text() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Micros, false)
}

/// The AI choice saved in the library
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AiChoice {
    /// The provider's saved name ("claude", "builtin-ai"...); None when nothing was ever chosen
    pub provider: Option<String>,
    pub model: String,
    pub ollama_endpoint: Option<String>,
    pub custom: Option<CustomServer>,
    /// Cloud services allowed; off until the person turns it on
    pub allow_cloud: bool,
}

/// A custom OpenAI-compatible server, as the earlier app stores it (JSON in
/// `settings.customOpenAIConfig`; its key is in the credential store, never here)
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CustomServer {
    pub endpoint: String,
    pub model: String,
    #[serde(rename = "maxTokens", default, skip_serializing_if = "Option::is_none")]
    pub max_tokens: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(rename = "topP", default, skip_serializing_if = "Option::is_none")]
    pub top_p: Option<f32>,
    #[serde(rename = "contextSize", default, skip_serializing_if = "Option::is_none")]
    pub context_size: Option<u32>,
}

/// Automatic names: on by default, the name being just the topic
#[derive(Debug, Clone, PartialEq)]
pub struct Naming {
    pub auto_name: bool,
    pub format: String,
}

/// What a meeting's summary is written from
#[derive(Debug, Clone, PartialEq)]
pub struct MeetingSource {
    pub title: String,
    pub created_at: Option<chrono::DateTime<Utc>>,
    pub folder_name: Option<String>,
    /// The meeting's own folder on disk, where its `metadata.json` keeps the summary language
    pub folder_path: Option<PathBuf>,
}

/// How this app signs the summary rows it starts (in `summary_processes.metadata`)
pub const WRITER: &str = "chatterleaf-desktop";
/// Said on a summary that was being written when the app closed
pub const STALE_MESSAGE: &str = "The app closed before the summary was finished. Write it again.";

impl Library {
    /// The write connection, opened the first time it is needed
    pub(crate) async fn writer(&self) -> Result<&SqlitePool> {
        self.writer
            .get_or_try_init(|| async {
                let options = SqliteConnectOptions::new()
                    .filename(&self.path)
                    .create_if_missing(false)
                    .foreign_keys(true)
                    .busy_timeout(Duration::from_secs(10))
                    .pragma("secure_delete", "ON");
                SqlitePoolOptions::new()
                    .max_connections(1)
                    .connect_with(options)
                    .await
                    .context("The library could not be opened for writing.")
            })
            .await
    }

    /// Marks a summary as being written, keeping the earlier one to put back. Returns the start
    /// time that the later steps must quote. Refuses a meeting recorded on another device (the
    /// library would refuse it too).
    pub async fn summary_begin(&self, meeting_id: &str) -> Result<String> {
        let pool = self.writer().await?;
        // One write transaction from the check to the mark, so nothing changes in between
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let elsewhere: Option<(bool,)> = sqlx::query_as("SELECT origin_device IS NOT NULL FROM meetings WHERE id = ? AND delete_requested_at IS NULL")
            .bind(meeting_id)
            .fetch_optional(&mut *tx)
            .await?;
        match elsewhere {
            None => return Err(anyhow!("The meeting was not found.")),
            Some((true,)) => return Err(anyhow!("This meeting was recorded on another device; its summary can be written there.")),
            Some((false,)) => {}
        }
        let started = now_text();
        // `metadata` (never written by the earlier app) records that this app started the row and
        // when, so a clean-up after a crash can tell its own rows from the earlier app's
        let mark = serde_json::json!({ "writer": WRITER, "start_time": started }).to_string();
        sqlx::query(
            "INSERT INTO summary_processes (meeting_id, status, created_at, updated_at, start_time, result, error, metadata)
             VALUES (?1, 'PENDING', ?2, ?2, ?2, NULL, NULL, ?3)
             ON CONFLICT(meeting_id) DO UPDATE SET
                status = 'PENDING',
                updated_at = excluded.updated_at,
                start_time = excluded.start_time,
                result_backup = result,
                result_backup_timestamp = excluded.updated_at,
                error = NULL,
                metadata = excluded.metadata",
        )
        .bind(meeting_id)
        .bind(&started)
        .bind(&mark)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(started)
    }

    /// After a crash or a quit mid-summary: this app's own rows still "being written" that were
    /// started before `cutoff` are marked failed, with the earlier summary put back. A row the
    /// earlier app started (or started again) is never touched: its start time no longer matches
    /// the one this app recorded. Returns how many were cleaned.
    pub async fn summary_clean_stale(&self, cutoff: chrono::DateTime<Utc>) -> Result<u64> {
        const STALE: &str = "LOWER(status) = 'pending' AND json_valid(metadata) AND json_extract(metadata, '$.writer') = ?1
             AND json_extract(metadata, '$.start_time') = start_time AND start_time < ?2";
        let cutoff = cutoff.to_rfc3339_opts(chrono::SecondsFormat::Micros, false);
        // Read first, so a library with nothing to clean is never opened for writing
        let (count,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT COUNT(*) FROM summary_processes WHERE {STALE}")))
            .bind(WRITER)
            .bind(&cutoff)
            .fetch_one(&self.pool)
            .await?;
        if count == 0 {
            return Ok(0);
        }
        let now = now_text();
        Ok(sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE summary_processes
             SET status = 'failed', error = ?3, updated_at = ?4, end_time = ?4,
                 result = COALESCE(result_backup, result), result_backup = NULL, result_backup_timestamp = NULL
             WHERE {STALE}"
        )))
        .bind(WRITER)
        .bind(&cutoff)
        .bind(STALE_MESSAGE)
        .bind(&now)
        .execute(self.writer().await?)
        .await?
        .rows_affected())
    }

    /// Saves a finished summary. False when a newer request took over meanwhile (nothing saved).
    pub async fn summary_complete(&self, meeting_id: &str, started: &str, result: &serde_json::Value, parts: i64, seconds: f64) -> Result<bool> {
        let pool = self.writer().await?;
        let now = now_text();
        let mut tx = pool.begin().await?;
        let done = sqlx::query(
            "UPDATE summary_processes
             SET status = 'completed', result = ?, updated_at = ?, end_time = ?, chunk_count = ?, processing_time = ?,
                 error = NULL, result_backup = NULL, result_backup_timestamp = NULL
             WHERE meeting_id = ? AND start_time = ? AND LOWER(status) = 'pending'",
        )
        .bind(result.to_string())
        .bind(&now)
        .bind(&now)
        .bind(parts)
        .bind(seconds)
        .bind(meeting_id)
        .bind(started)
        .execute(&mut *tx)
        .await?
        .rows_affected()
            == 1;
        if done {
            // The earlier app exports and syncs meetings whose time moved
            sqlx::query("UPDATE meetings SET updated_at = ? WHERE id = ?").bind(&now).bind(meeting_id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(done)
    }

    /// A summary that failed: says why and puts the earlier one back
    pub async fn summary_failed(&self, meeting_id: &str, started: &str, why: &str) -> Result<bool> {
        self.summary_end(meeting_id, started, "failed", why).await
    }

    /// A summary the person stopped: the earlier one comes back
    pub async fn summary_cancelled(&self, meeting_id: &str, started: &str) -> Result<bool> {
        self.summary_end(meeting_id, started, "cancelled", "Generation was cancelled by user").await
    }

    async fn summary_end(&self, meeting_id: &str, started: &str, status: &str, why: &str) -> Result<bool> {
        let pool = self.writer().await?;
        let now = now_text();
        Ok(sqlx::query(
            "UPDATE summary_processes
             SET status = ?, error = ?, updated_at = ?, end_time = ?,
                 result = COALESCE(result_backup, result), result_backup = NULL, result_backup_timestamp = NULL
             WHERE meeting_id = ? AND start_time = ? AND LOWER(status) = 'pending'",
        )
        .bind(status)
        .bind(why)
        .bind(&now)
        .bind(&now)
        .bind(meeting_id)
        .bind(started)
        .execute(pool)
        .await?
        .rows_affected()
            == 1)
    }

    /// Renames a meeting, but only if its title is still `was` (a name typed meanwhile wins) and
    /// it was recorded here
    pub async fn rename_if_unchanged(&self, meeting_id: &str, was: &str, name: &str) -> Result<bool> {
        let pool = self.writer().await?;
        Ok(sqlx::query("UPDATE meetings SET title = ?, updated_at = ? WHERE id = ? AND title = ? AND origin_device IS NULL")
            .bind(name)
            .bind(now_text())
            .bind(meeting_id)
            .bind(was)
            .execute(pool)
            .await?
            .rows_affected()
            == 1)
    }

    /// What naming and the summary language need to know about a meeting
    pub async fn meeting_source(&self, meeting_id: &str) -> Result<Option<MeetingSource>> {
        let row: Option<(String, String, Option<String>, Option<String>)> = sqlx::query_as(
            "SELECT m.title, CAST(m.created_at AS TEXT), f.name, m.folder_path
             FROM meetings m LEFT JOIN folders f ON f.id = m.folder_id WHERE m.id = ?",
        )
        .bind(meeting_id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|(title, created, folder_name, folder_path)| MeetingSource {
            title,
            created_at: crate::library::parse_time(&created),
            folder_name,
            folder_path: folder_path.filter(|p| !p.trim().is_empty()).map(PathBuf::from),
        }))
    }

    /// The automatic-name settings; no row means the defaults
    pub async fn naming(&self) -> Result<Naming> {
        let row: Option<(i64, String)> = sqlx::query_as("SELECT auto_name, title_format FROM naming_settings WHERE id = 1")
            .fetch_optional(&self.pool)
            .await?;
        Ok(match row {
            Some((auto, format)) => Naming { auto_name: auto != 0, format },
            None => Naming { auto_name: true, format: "{topic}".into() },
        })
    }

    /// The saved AI choice
    pub async fn ai_choice(&self) -> Result<AiChoice> {
        type Row = (Option<String>, Option<String>, Option<String>, Option<String>);
        let row: Option<Row> =
            sqlx::query_as("SELECT provider, model, ollamaEndpoint, customOpenAIConfig FROM settings WHERE id = '1'")
                .fetch_optional(&self.pool)
                .await?;
        let allow: Option<(i64,)> = sqlx::query_as("SELECT allow_cloud FROM cloud_settings WHERE id = 1").fetch_optional(&self.pool).await?;
        let (provider, model, ollama, custom) = row.unwrap_or_default();
        Ok(AiChoice {
            provider: provider.filter(|p| !p.trim().is_empty()),
            model: model.unwrap_or_default(),
            ollama_endpoint: ollama.filter(|e| !e.trim().is_empty()),
            // An unreadable configuration is treated as none, never overwritten unasked
            custom: custom.as_deref().and_then(|j| serde_json::from_str(j).ok()),
            allow_cloud: allow.is_some_and(|(a,)| a != 0),
        })
    }

    /// Saves the provider and model, and for Ollama its address; for a custom server, its
    /// settings (without a key). Other columns, including the earlier app's speech choice, stay.
    pub async fn save_ai_choice(&self, provider: &str, model: &str, ollama_endpoint: Option<&str>, custom: Option<&CustomServer>) -> Result<()> {
        let pool = self.writer().await?;
        let mut tx = pool.begin().await?;
        // `whisperModel` is required; a new row gets the earlier app's own default
        sqlx::query(
            "INSERT INTO settings (id, provider, model, whisperModel) VALUES ('1', ?1, ?2, 'large-v3')
             ON CONFLICT(id) DO UPDATE SET provider = excluded.provider, model = excluded.model",
        )
        .bind(provider)
        .bind(model)
        .execute(&mut *tx)
        .await?;
        if let Some(endpoint) = ollama_endpoint {
            sqlx::query("UPDATE settings SET ollamaEndpoint = ? WHERE id = '1'").bind(endpoint).execute(&mut *tx).await?;
        }
        if let Some(custom) = custom {
            sqlx::query("UPDATE settings SET customOpenAIConfig = ? WHERE id = '1'")
                .bind(serde_json::to_string(custom)?)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        Ok(())
    }

    /// Turns sending to cloud services on or off
    pub async fn set_allow_cloud(&self, allow: bool) -> Result<()> {
        let pool = self.writer().await?;
        sqlx::query("INSERT INTO cloud_settings (id, allow_cloud) VALUES (1, ?) ON CONFLICT(id) DO UPDATE SET allow_cloud = excluded.allow_cloud")
            .bind(allow as i64)
            .execute(pool)
            .await?;
        Ok(())
    }
}

/// The summary language saved for a meeting (`summary_language` in its `metadata.json`), a
/// language code; None when unset or unreadable
pub fn saved_summary_language(folder: Option<&std::path::Path>) -> Option<String> {
    let text = std::fs::read_to_string(folder?.join("metadata.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value
        .get("summary_language")?
        .as_str()
        .map(str::trim)
        .filter(|c| !c.is_empty() && c.len() <= 16)
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sample;
    use std::path::Path;

    async fn sample_library() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(crate::data_dir::DATABASE_FILE);
        sample::create(&path).await.unwrap();
        (dir, path)
    }

    async fn raw(path: &Path) -> SqlitePool {
        SqlitePoolOptions::new().max_connections(1).connect_with(SqliteConnectOptions::new().filename(path)).await.unwrap()
    }

    /// What the earlier app reads for a meeting's summary: the row's status, and the JSON it
    /// shows, which must hold non-empty `markdown` (or it shows nothing)
    async fn as_the_earlier_app_reads(path: &Path, meeting: &str) -> (String, serde_json::Value, Option<String>) {
        let pool = raw(path).await;
        let (status, result, backup): (String, Option<String>, Option<String>) =
            sqlx::query_as("SELECT status, result, result_backup FROM summary_processes WHERE meeting_id = ?")
                .bind(meeting)
                .fetch_one(&pool)
                .await
                .unwrap();
        pool.close().await;
        let shown = backup.or(result).unwrap_or_else(|| "null".into());
        (status, serde_json::from_str(&shown).unwrap(), None)
    }

    #[tokio::test]
    async fn a_written_summary_reads_back_here_and_as_the_earlier_app_reads_it() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let started = library.summary_begin(sample::HERON).await.unwrap();
        // While it is being written, the meeting page shows the state
        let m = library.meeting(sample::HERON).await.unwrap().unwrap();
        assert_eq!(m.summary_status.as_deref(), Some("pending"));
        let result = serde_json::json!({
            "markdown": "## Key Decisions\n- Fence the east bank [1:05]",
            "decision_times": [{ "text": "Fence the east bank", "at": 65.0 }],
        });
        assert!(library.summary_complete(sample::HERON, &started, &result, 1, 2.5).await.unwrap());
        let m = library.meeting(sample::HERON).await.unwrap().unwrap();
        assert_eq!(m.summary_status.as_deref(), Some("completed"));
        assert!(m.summary_markdown.unwrap().contains("Fence the east bank"));
        assert_eq!(m.decision_times, [crate::library::DecisionTime { text: "Fence the east bank".into(), at: 65.0 }]);
        library.close().await;

        let (status, shown, _) = as_the_earlier_app_reads(&path, sample::HERON).await;
        assert_eq!(status, "completed");
        assert!(shown["markdown"].as_str().unwrap().starts_with("## Key Decisions"));
    }

    #[tokio::test]
    async fn the_earlier_summary_is_kept_while_writing_and_comes_back_on_failure_or_stop() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let before = library.meeting(sample::POND_MEETING).await.unwrap().unwrap().summary_markdown;
        assert!(before.is_some());

        let started = library.summary_begin(sample::POND_MEETING).await.unwrap();
        assert_eq!(library.meeting(sample::POND_MEETING).await.unwrap().unwrap().summary_markdown, before);
        assert!(library.summary_failed(sample::POND_MEETING, &started, "Claude stopped answering. Try again.").await.unwrap());
        let m = library.meeting(sample::POND_MEETING).await.unwrap().unwrap();
        assert_eq!(m.summary_markdown, before);
        assert_eq!(m.summary_status.as_deref(), Some("failed"));
        assert_eq!(m.summary_error.as_deref(), Some("Claude stopped answering. Try again."));

        let started = library.summary_begin(sample::POND_MEETING).await.unwrap();
        assert!(library.summary_cancelled(sample::POND_MEETING, &started).await.unwrap());
        let m = library.meeting(sample::POND_MEETING).await.unwrap().unwrap();
        assert_eq!(m.summary_markdown, before);
        assert_eq!(m.summary_status.as_deref(), Some("cancelled"));
        assert_eq!(m.summary_error, None);
        library.close().await;
        let (status, shown, _) = as_the_earlier_app_reads(&path, sample::POND_MEETING).await;
        assert_eq!(status, "cancelled");
        assert_eq!(shown["markdown"].as_str(), before.as_deref());
    }

    #[tokio::test]
    async fn a_summary_left_being_written_by_a_closed_app_is_cleaned_only_when_it_is_this_app_s() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let before = library.meeting(sample::POND_MEETING).await.unwrap().unwrap().summary_markdown;
        // Ours, left being written (the app quit), and one the earlier app started meanwhile
        library.summary_begin(sample::POND_MEETING).await.unwrap();
        library.summary_begin(sample::HERON).await.unwrap();
        library.close().await;
        let pool = raw(&path).await;
        // The earlier app starts the heron summary again: its upsert keeps `metadata` but moves the start
        sqlx::query("UPDATE summary_processes SET start_time = '2026-12-19T09:00:00.000000+00:00' WHERE meeting_id = ?")
            .bind(sample::HERON)
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;

        let library = Library::open(&path).await.unwrap();
        // Too recent: nothing is cleaned
        assert_eq!(library.summary_clean_stale(Utc::now() - chrono::Duration::minutes(30)).await.unwrap(), 0);
        // Old enough: only ours is cleaned, with the earlier summary back
        assert_eq!(library.summary_clean_stale(Utc::now() + chrono::Duration::minutes(1)).await.unwrap(), 1);
        let m = library.meeting(sample::POND_MEETING).await.unwrap().unwrap();
        assert_eq!(m.summary_status.as_deref(), Some("failed"));
        assert_eq!(m.summary_markdown, before);
        assert_eq!(m.summary_error.as_deref(), Some(STALE_MESSAGE));
        assert_eq!(library.meeting(sample::HERON).await.unwrap().unwrap().summary_status.as_deref(), Some("pending"));
        library.close().await;
    }

    #[tokio::test]
    async fn nothing_to_clean_never_opens_the_library_for_writing() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        assert_eq!(library.summary_clean_stale(Utc::now()).await.unwrap(), 0);
        assert!(library.writer.get().is_none());
        library.close().await;
    }

    #[tokio::test]
    async fn an_older_request_never_overwrites_a_newer_one() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let first = library.summary_begin(sample::HERON).await.unwrap();
        tokio::time::sleep(Duration::from_millis(2)).await;
        let second = library.summary_begin(sample::HERON).await.unwrap();
        assert_ne!(first, second);
        let late = serde_json::json!({ "markdown": "late" });
        assert!(!library.summary_complete(sample::HERON, &first, &late, 1, 1.0).await.unwrap());
        assert!(!library.summary_failed(sample::HERON, &first, "x").await.unwrap());
        let fresh = serde_json::json!({ "markdown": "fresh" });
        assert!(library.summary_complete(sample::HERON, &second, &fresh, 1, 1.0).await.unwrap());
        assert_eq!(library.meeting(sample::HERON).await.unwrap().unwrap().summary_markdown.as_deref(), Some("fresh"));
        library.close().await;
    }

    #[tokio::test]
    async fn another_device_s_meeting_is_refused() {
        let (_dir, path) = sample_library().await;
        let pool = raw(&path).await;
        sqlx::query("UPDATE meetings SET origin_device = 'device-ipad-test' WHERE id = ?").bind(sample::HERON).execute(&pool).await.unwrap();
        pool.close().await;
        let library = Library::open(&path).await.unwrap();
        assert!(library.meeting(sample::HERON).await.unwrap().unwrap().elsewhere);
        let err = library.summary_begin(sample::HERON).await.unwrap_err().to_string();
        assert!(err.contains("another device"), "{err}");
        assert!(!library.rename_if_unchanged(sample::HERON, "Heron sighting follow-up", "Herons").await.unwrap());
        library.close().await;
    }

    #[tokio::test]
    async fn a_rename_waits_for_an_unchanged_title() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        assert!(!library.rename_if_unchanged(sample::HERON, "Something else", "Herons").await.unwrap());
        assert!(library.rename_if_unchanged(sample::HERON, "Heron sighting follow-up", "Heron visits").await.unwrap());
        assert_eq!(library.meeting(sample::HERON).await.unwrap().unwrap().title, "Heron visits");
        library.close().await;
    }

    #[tokio::test]
    async fn the_ai_choice_round_trips_in_the_earlier_app_s_columns() {
        let (_dir, path) = sample_library().await;
        let library = Library::open(&path).await.unwrap();
        let empty = library.ai_choice().await.unwrap();
        assert_eq!(empty.provider, None);
        assert!(!empty.allow_cloud);
        assert_eq!(library.naming().await.unwrap(), Naming { auto_name: true, format: "{topic}".into() });

        let custom = CustomServer { endpoint: "http://localhost:1234/v1".into(), model: "garden-7b".into(), context_size: Some(16384), ..Default::default() };
        library.save_ai_choice("custom-openai", "garden-7b", None, Some(&custom)).await.unwrap();
        library.set_allow_cloud(true).await.unwrap();
        let choice = library.ai_choice().await.unwrap();
        assert_eq!(choice.provider.as_deref(), Some("custom-openai"));
        assert_eq!(choice.custom, Some(custom));
        assert!(choice.allow_cloud);

        library.save_ai_choice("ollama", "llama3.2", Some("http://localhost:11434"), None).await.unwrap();
        library.close().await;

        // The earlier app reads `settings` with SELECT *: every required column is filled
        let pool = raw(&path).await;
        let (provider, model, whisper, json): (String, String, String, String) =
            sqlx::query_as("SELECT provider, model, whisperModel, customOpenAIConfig FROM settings WHERE id = '1'").fetch_one(&pool).await.unwrap();
        assert_eq!((provider.as_str(), model.as_str(), whisper.as_str()), ("ollama", "llama3.2", "large-v3"));
        let stored: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(stored["endpoint"], "http://localhost:1234/v1");
        assert_eq!(stored["contextSize"], 16384);
        assert!(stored.get("apiKey").is_none());
        pool.close().await;
    }

    #[tokio::test]
    async fn writing_changes_nothing_in_the_schema() {
        let (_dir, path) = sample_library().await;
        let snapshot = |pool: SqlitePool| async move {
            let s: Vec<(String, Option<String>)> = sqlx::query_as("SELECT name, sql FROM sqlite_master ORDER BY name").fetch_all(&pool).await.unwrap();
            pool.close().await;
            s
        };
        let before = snapshot(raw(&path).await).await;
        let library = Library::open(&path).await.unwrap();
        let started = library.summary_begin(sample::HERON).await.unwrap();
        library.summary_complete(sample::HERON, &started, &serde_json::json!({"markdown": "x"}), 1, 1.0).await.unwrap();
        library.save_ai_choice("claude", "claude-sonnet-5-5", None, None).await.unwrap();
        library.close().await;
        assert_eq!(snapshot(raw(&path).await).await, before);
    }

    #[test]
    fn reads_the_saved_summary_language() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(saved_summary_language(Some(dir.path())), None);
        std::fs::write(dir.path().join("metadata.json"), r#"{"summary_language":"de","other":1}"#).unwrap();
        assert_eq!(saved_summary_language(Some(dir.path())).as_deref(), Some("de"));
        std::fs::write(dir.path().join("metadata.json"), "not json").unwrap();
        assert_eq!(saved_summary_language(Some(dir.path())), None);
        assert_eq!(saved_summary_language(None), None);
    }
}
