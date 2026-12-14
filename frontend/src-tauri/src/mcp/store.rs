//! Read-only access to the meetings database for the connector.

use anyhow::Result;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::SqlitePool;
use std::path::{Path, PathBuf};

/// The database file inside the app's data folder (the same file `database/manager.rs` opens).
pub fn database_file(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("meeting_minutes.sqlite")
}

/// Opens the database read-only: SQLite itself refuses any write on this connection. If SQLite
/// cannot open it that way (for example a journal left by a crash), it is opened with
/// `query_only`, which still refuses every change to the data.
pub async fn open_read_only(db: &Path) -> Result<SqlitePool> {
    let pool = SqlitePoolOptions::new().max_connections(1);
    let read_only = SqliteConnectOptions::new().filename(db).read_only(true);
    match pool.clone().connect_with(read_only).await {
        Ok(pool) => Ok(pool),
        Err(_) => {
            let query_only = SqliteConnectOptions::new().filename(db).pragma("query_only", "ON");
            Ok(pool.connect_with(query_only).await?)
        }
    }
}

/// A folder and how many meetings it holds. `name` None is the unfiled meetings.
#[derive(Debug, Clone, PartialEq)]
pub struct FolderCount {
    pub name: Option<String>,
    pub meetings: i64,
}

/// One meeting in a list.
#[derive(Debug, Clone, PartialEq)]
pub struct MeetingRow {
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub folder: Option<String>,
    pub has_summary: bool,
    /// Seconds of transcript, when there is one.
    pub length_s: Option<f64>,
}

/// A folder filter: a folder's name (letter case ignored), or "Unfiled".
pub enum FolderFilter<'a> {
    Any,
    Named(&'a str),
    Unfiled,
}

impl<'a> FolderFilter<'a> {
    pub fn from(name: Option<&'a str>) -> Self {
        match name.map(str::trim).filter(|n| !n.is_empty()) {
            None => FolderFilter::Any,
            Some(n) if n.eq_ignore_ascii_case("unfiled") => FolderFilter::Unfiled,
            Some(n) => FolderFilter::Named(n),
        }
    }
}

/// Meetings that are not being deleted (the only ones the connector ever shows).
const LIVE: &str = "m.delete_requested_at IS NULL";

const ROW_COLUMNS: &str = "m.id, m.title, CAST(m.created_at AS TEXT), f.name,
    EXISTS (SELECT 1 FROM summary_processes s WHERE s.meeting_id = m.id AND LOWER(s.status) = 'completed'),
    (SELECT MAX(t.audio_end_time) FROM transcripts t WHERE t.meeting_id = m.id)";

type RawRow = (String, String, String, Option<String>, bool, Option<f64>);

fn to_row((id, title, created_at, folder, has_summary, length_s): RawRow) -> MeetingRow {
    MeetingRow { id, title, created_at, folder, has_summary, length_s }
}

pub async fn folders(pool: &SqlitePool) -> Result<Vec<FolderCount>> {
    let named: Vec<(String, i64)> = sqlx::query_as(&format!(
        "SELECT f.name, COUNT(m.id) FROM folders f LEFT JOIN meetings m ON m.folder_id = f.id AND {LIVE}
         GROUP BY f.id ORDER BY f.name COLLATE NOCASE"
    ))
    .fetch_all(pool)
    .await?;
    let unfiled: i64 = sqlx::query_scalar(&format!("SELECT COUNT(*) FROM meetings m WHERE m.folder_id IS NULL AND {LIVE}"))
        .fetch_one(pool)
        .await?;
    let mut out: Vec<FolderCount> = named.into_iter().map(|(name, meetings)| FolderCount { name: Some(name), meetings }).collect();
    out.push(FolderCount { name: None, meetings: unfiled });
    Ok(out)
}

pub async fn recent(pool: &SqlitePool, limit: i64, folder: FolderFilter<'_>) -> Result<Vec<MeetingRow>> {
    let filter = match folder {
        FolderFilter::Any => "1",
        FolderFilter::Named(_) => "f.name = ? COLLATE NOCASE",
        FolderFilter::Unfiled => "m.folder_id IS NULL",
    };
    let sql = format!(
        "SELECT {ROW_COLUMNS} FROM meetings m LEFT JOIN folders f ON f.id = m.folder_id
         WHERE {LIVE} AND {filter} ORDER BY m.created_at DESC LIMIT ?"
    );
    let mut query = sqlx::query_as::<_, RawRow>(&sql);
    if let FolderFilter::Named(name) = folder {
        query = query.bind(name.to_string());
    }
    Ok(query.bind(limit).fetch_all(pool).await?.into_iter().map(to_row).collect())
}

/// A LIKE pattern that matches `term` anywhere, with `%`, `_` and `\` taken literally.
fn contains_pattern(term: &str) -> String {
    let mut escaped = String::with_capacity(term.len() + 2);
    escaped.push('%');
    for c in term.chars() {
        if matches!(c, '%' | '_' | '\\') {
            escaped.push('\\');
        }
        escaped.push(c);
    }
    escaped.push('%');
    escaped
}

/// Meetings holding every term (letter case ignored for ASCII letters only, as SQLite's LIKE does) in the title, summary,
/// notes or any transcript line, newest first, each with a short piece of matching text.
pub async fn search(pool: &SqlitePool, terms: &[String], limit: i64) -> Result<Vec<(MeetingRow, Option<String>)>> {
    let mut found: Option<std::collections::HashSet<String>> = None;
    for term in terms {
        let pattern = contains_pattern(term);
        let ids: Vec<(String,)> = sqlx::query_as(&format!(
            "SELECT m.id FROM meetings m WHERE {LIVE} AND (
                m.title LIKE ?1 ESCAPE '\\'
                OR m.id IN (SELECT meeting_id FROM transcripts WHERE transcript LIKE ?1 ESCAPE '\\')
                OR m.id IN (SELECT meeting_id FROM meeting_user_notes WHERE body_markdown LIKE ?1 ESCAPE '\\')
                OR m.id IN (SELECT meeting_id FROM summary_processes WHERE LOWER(status) = 'completed' AND json_valid(result) AND json_extract(result, '$.markdown') LIKE ?1 ESCAPE '\\'))"
        ))
        .bind(&pattern)
        .fetch_all(pool)
        .await?;
        let ids: std::collections::HashSet<String> = ids.into_iter().map(|(id,)| id).collect();
        found = Some(match found {
            None => ids,
            Some(so_far) => so_far.intersection(&ids).cloned().collect(),
        });
    }
    let Some(found) = found.filter(|f| !f.is_empty()) else {
        return Ok(Vec::new());
    };
    let mut rows: Vec<MeetingRow> = Vec::with_capacity(found.len());
    for id in &found {
        let row: Option<RawRow> = sqlx::query_as(&format!(
            "SELECT {ROW_COLUMNS} FROM meetings m LEFT JOIN folders f ON f.id = m.folder_id WHERE m.id = ?"
        ))
        .bind(id)
        .fetch_optional(pool)
        .await?;
        rows.extend(row.map(to_row));
    }
    rows.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    rows.truncate(limit.max(0) as usize);

    let first = contains_pattern(&terms[0]);
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let line: Option<(String,)> = sqlx::query_as(
            "SELECT transcript FROM transcripts WHERE meeting_id = ? AND transcript LIKE ? ESCAPE '\\'
             ORDER BY COALESCE(audio_start_time, 0) LIMIT 1",
        )
        .bind(&row.id)
        .bind(&first)
        .fetch_optional(pool)
        .await?;
        out.push((row, line.map(|(text,)| text)));
    }
    Ok(out)
}

/// One meeting as the Markdown export renders it, unless it is missing or being deleted.
pub async fn meeting(pool: &SqlitePool, id: &str) -> Result<Option<crate::markdown_export::render::ExportMeeting>> {
    let live: Option<(String,)> = sqlx::query_as(&format!("SELECT m.id FROM meetings m WHERE m.id = ? AND {LIVE}"))
        .bind(id)
        .fetch_optional(pool)
        .await?;
    if live.is_none() {
        return Ok(None);
    }
    Ok(crate::markdown_export::store::load_meeting(pool, id).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mcp::{protocol, test_library};

    #[tokio::test]
    async fn a_whole_session_leaves_the_database_file_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let db = database_file(dir.path());
        {
            let options = sqlx::sqlite::SqliteConnectOptions::new().filename(&db).create_if_missing(true);
            let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect_with(options).await.unwrap();
            test_library::seed(&pool).await;
            pool.close().await;
        }
        let before = std::fs::read(&db).unwrap();

        let pool = open_read_only(&db).await.unwrap();
        for line in [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_folders","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"recent_meetings","arguments":{}}}"#,
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"search_meetings","arguments":{"query":"tomato"}}}"#,
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"get_meeting","arguments":{"id":"m-seeds"}}}"#,
        ] {
            if let Some(answer) = protocol::handle_line(line, Some(&pool)).await {
                let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
                assert!(answer.get("result").is_some(), "{answer}");
                assert_ne!(answer["result"]["isError"], true, "{answer}");
            }
        }
        let write = sqlx::query("DELETE FROM meetings").execute(&pool).await;
        assert!(write.is_err(), "the connection refuses writes");
        pool.close().await;

        assert_eq!(std::fs::read(&db).unwrap(), before, "not one byte changed");
    }

    async fn seeded_wal_library(dir: &Path) -> PathBuf {
        let db = database_file(dir);
        let options = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&db)
            .create_if_missing(true)
            .journal_mode(sqlx::sqlite::SqliteJournalMode::Wal);
        let pool = sqlx::sqlite::SqlitePoolOptions::new().max_connections(1).connect_with(options).await.unwrap();
        test_library::seed(&pool).await;
        pool.close().await;
        db
    }

    #[tokio::test]
    async fn a_wal_library_opens_after_a_clean_quit_and_stays_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let db = seeded_wal_library(dir.path()).await;
        // A clean quit leaves no side files behind
        for side in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{side}", db.display()));
        }
        let before = std::fs::read(&db).unwrap();

        let pool = open_read_only(&db).await.expect("opens with no side files");
        let folders = folders(&pool).await.unwrap();
        assert_eq!(folders.len(), 3);
        let write = sqlx::query("DELETE FROM meetings").execute(&pool).await;
        assert!(write.is_err(), "the connection refuses writes");
        pool.close().await;

        assert_eq!(std::fs::read(&db).unwrap(), before, "not one byte of the database changed");
    }

    #[tokio::test]
    async fn search_reads_the_summary_text_not_its_storage_wrapper() {
        let dir = tempfile::tempdir().unwrap();
        let db = seeded_wal_library(dir.path()).await;
        let pool = open_read_only(&db).await.unwrap();
        assert!(search(&pool, &["markdown".into()], 10).await.unwrap().is_empty());
        assert_eq!(search(&pool, &["bins".into()], 10).await.unwrap().len(), 1);
    }
}
