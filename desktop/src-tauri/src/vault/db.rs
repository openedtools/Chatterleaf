//! The library's side of sync, in the tables the earlier app made for it (Phases E and F), so
//! both apps share one record of what was written and read: `vault_settings`, `sync_state` and
//! `sync_pending` (files this computer wrote), `vault_imports` (files other devices wrote, as
//! last read), `vault_base` (titles, folders and names both sides last agreed on) and
//! `vault_devices`. Also what each vault file is made from. No schema change.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::SqlitePool;

use super::files::Line;
use super::text;

#[derive(Debug, Clone, Default, Serialize)]
pub struct Settings {
    pub enabled: bool,
    pub folder: Option<String>,
    pub device_id: Option<String>,
    pub vault_id: Option<String>,
    pub disclosed_at: Option<String>,
    pub last_export_at: Option<String>,
    pub last_report: Option<String>,
}

type SettingsRow = (i64, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>);

pub async fn settings(pool: &SqlitePool) -> sqlx::Result<Settings> {
    let row: Option<SettingsRow> = sqlx::query_as("SELECT enabled, folder, device_id, vault_id, disclosed_at, last_export_at, last_report FROM vault_settings WHERE id = 1")
        .fetch_optional(pool)
        .await?;
    Ok(match row {
        None => Settings::default(),
        Some((enabled, folder, device_id, vault_id, disclosed_at, last_export_at, last_report)) => {
            Settings { enabled: enabled != 0, folder, device_id, vault_id, disclosed_at, last_export_at, last_report }
        }
    })
}

/// This install's device ID, made once and shared with the earlier app (they are one device)
pub async fn device_id(pool: &SqlitePool) -> sqlx::Result<String> {
    if let Some(id) = settings(pool).await?.device_id {
        return Ok(id);
    }
    let bytes = uuid::Uuid::new_v4().into_bytes();
    let made = format!("dev-{:02x}{:02x}{:02x}{:02x}", bytes[0], bytes[1], bytes[2], bytes[3]);
    sqlx::query("INSERT INTO vault_settings (id, device_id) VALUES (1, ?) ON CONFLICT(id) DO UPDATE SET device_id = COALESCE(vault_settings.device_id, excluded.device_id)")
        .bind(&made)
        .execute(pool)
        .await?;
    Ok(settings(pool).await?.device_id.unwrap_or(made))
}

/// Two paths of one folder
pub fn same_folder(a: &str, b: &str) -> bool {
    let real = |p: &str| dunce::canonicalize(p).ok();
    a == b || (real(a).is_some() && real(a) == real(b))
}

/// Turns sync on for a folder. Another folder starts with no record of what was written there
/// but `carried`, the rows brought over from the folder used until now.
pub async fn turn_on(pool: &SqlitePool, folder: &str, carried: &super::carry::Carried) -> sqlx::Result<()> {
    let same = settings(pool).await?.folder.is_some_and(|b| same_folder(&b, folder));
    let mut tx = pool.begin().await?;
    if !same {
        for table in ["sync_state", "sync_pending", "vault_imports", "vault_base"] {
            sqlx::query(sqlx::AssertSqlSafe(format!("DELETE FROM {table}"))).execute(&mut *tx).await?;
        }
        for w in &carried.written {
            insert_written(&mut tx, w).await?;
        }
        for (id, sha) in &carried.seen {
            sqlx::query("INSERT INTO vault_imports (kind, sync_id, sha256, local_id) SELECT 'note', sync_id, ?, id FROM meetings WHERE sync_id = ?")
                .bind(sha)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
    }
    sqlx::query(
        "INSERT INTO vault_settings (id, enabled, folder, disclosed_at) VALUES (1, 1, ?, ?)
         ON CONFLICT(id) DO UPDATE SET enabled = 1, folder = excluded.folder,
           vault_id = CASE WHEN vault_settings.folder = excluded.folder THEN vault_settings.vault_id ELSE NULL END,
           disclosed_at = COALESCE(vault_settings.disclosed_at, excluded.disclosed_at)",
    )
    .bind(folder)
    .bind(text::now_stamp())
    .execute(&mut *tx)
    .await?;
    tx.commit().await
}

pub async fn turn_off(pool: &SqlitePool) -> sqlx::Result<()> {
    sqlx::query("UPDATE vault_settings SET enabled = 0 WHERE id = 1").execute(pool).await?;
    Ok(())
}

pub async fn set_vault_id(pool: &SqlitePool, id: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE vault_settings SET vault_id = ? WHERE id = 1").bind(id).execute(pool).await?;
    Ok(())
}

/// Counts from a run, as JSON; never titles or paths
pub async fn note_run(pool: &SqlitePool, report: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE vault_settings SET last_export_at = ?, last_report = ? WHERE id = 1").bind(text::now_stamp()).bind(report).execute(pool).await?;
    Ok(())
}

fn millis(stored: Option<&str>) -> u64 {
    stored.and_then(text::read_time).map_or(0, |t| t.timestamp_millis().max(0) as u64)
}

/// Gives each meeting, person and folder its vault ID the first time, from when it was made,
/// and never changes it after
pub async fn give_ids(pool: &SqlitePool) -> sqlx::Result<usize> {
    let mut given = 0;
    for table in ["meetings", "people", "folders"] {
        let rows: Vec<(String, Option<String>)> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT id, CAST(created_at AS TEXT) FROM {table} WHERE sync_id IS NULL"))).fetch_all(pool).await?;
        for (id, created) in rows {
            given += sqlx::query(sqlx::AssertSqlSafe(format!("UPDATE {table} SET sync_id = ? WHERE id = ? AND sync_id IS NULL")))
                .bind(text::new_ulid(millis(created.as_deref())))
                .bind(&id)
                .execute(pool)
                .await?
                .rows_affected() as usize;
        }
    }
    Ok(given)
}

fn epoch() -> String {
    text::stamp(DateTime::<Utc>::UNIX_EPOCH)
}

#[derive(Debug, Clone)]
pub struct FolderSource {
    pub sync_id: String,
    pub name: String,
    pub created: String,
    pub updated: String,
}

pub async fn folders(pool: &SqlitePool) -> sqlx::Result<Vec<FolderSource>> {
    let rows: Vec<(String, String, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT sync_id, name, CAST(created_at AS TEXT), CAST(updated_at AS TEXT) FROM folders WHERE sync_id IS NOT NULL").fetch_all(pool).await?;
    Ok(rows
        .into_iter()
        .map(|(sync_id, name, c, u)| {
            let created = text::as_stamp(c.as_deref()).unwrap_or_else(epoch);
            let updated = text::as_stamp(u.as_deref()).unwrap_or_else(|| created.clone());
            FolderSource { sync_id, name, created, updated }
        })
        .collect())
}

#[derive(Debug, Clone)]
pub struct PersonSource {
    pub sync_id: String,
    pub name: String,
    pub notes: Option<String>,
    pub created: String,
    pub updated: String,
}

/// People made on this computer (another device's people are its to write)
pub async fn people(pool: &SqlitePool) -> sqlx::Result<Vec<PersonSource>> {
    let rows: Vec<PersonRow> = sqlx::query_as(
        "SELECT sync_id, name, notes, CAST(created_at AS TEXT), CAST(updated_at AS TEXT) FROM people WHERE sync_id IS NOT NULL AND origin_device IS NULL",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(sync_id, name, notes, c, u)| {
            let created = text::as_stamp(c.as_deref()).unwrap_or_else(epoch);
            let updated = text::as_stamp(u.as_deref()).unwrap_or_else(|| created.clone());
            PersonSource { sync_id, name, notes, created, updated }
        })
        .collect())
}

/// Meetings this computer recorded, not being deleted, oldest first
pub async fn own_meetings(pool: &SqlitePool) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar("SELECT id FROM meetings WHERE sync_id IS NOT NULL AND delete_requested_at IS NULL AND origin_device IS NULL ORDER BY created_at, id").fetch_all(pool).await
}

/// "Speaker 2" for a numbered slot with nobody named, the person's name when there is one,
/// otherwise the key itself ("mic")
pub fn speaker_label(key: Option<&str>, person: Option<&str>) -> Option<String> {
    if let Some(name) = person.map(str::trim).filter(|n| !n.is_empty()) {
        return Some(name.to_string());
    }
    let key = key.map(str::trim).filter(|k| !k.is_empty())?;
    match key.strip_prefix('S').and_then(|n| n.parse::<u32>().ok()).filter(|n| *n > 0) {
        Some(n) => Some(format!("Speaker {n}")),
        None => Some(key.to_string()),
    }
}

#[derive(Debug, Clone)]
pub struct SpeakerSource {
    pub key: String,
    pub name: String,
    pub person: Option<String>,
}

/// What one meeting's note and sidecar are made from
#[derive(Debug, Clone)]
pub struct NoteSource {
    pub meeting_id: String,
    pub sync_id: String,
    pub title: String,
    pub created: String,
    pub updated: String,
    pub folder: Option<String>,
    pub mode: String,
    pub retention: Option<String>,
    pub expires: Option<String>,
    pub audio_state: String,
    pub audio_deleted_at: Option<String>,
    /// Each line, and the speaker key it carries
    pub lines: Vec<(Line, Option<String>)>,
    pub speakers: Vec<SpeakerSource>,
    pub summary_status: Option<String>,
    pub summary_at: Option<String>,
    pub summary_model: Option<String>,
    pub summary: Option<String>,
    pub notes: Option<String>,
    pub kind: Option<String>,
}

type PersonRow = (String, String, Option<String>, Option<String>, Option<String>);
type LineRow = (String, String, Option<f64>, Option<f64>, Option<String>);
type SummaryRow = (String, Option<String>, Option<String>, Option<String>, Option<String>);
type MeetingFields = (String, String, Option<String>, Option<String>, Option<String>, String, Option<String>, Option<String>, String, Option<String>, Option<String>);

/// The vault's word for a summary state
fn summary_word(status: &str) -> &'static str {
    match status.to_ascii_lowercase().as_str() {
        "completed" => "done",
        "failed" | "error" | "cancelled" => "failed",
        "pending" | "processing" | "started" | "running" => "pending",
        _ => "none",
    }
}

/// The first of `keys` that holds a string in a JSON object stored as text
fn json_text(stored: Option<&str>, keys: &[&str]) -> Option<String> {
    let object: serde_json::Value = serde_json::from_str(stored?).ok()?;
    keys.iter().find_map(|k| object.get(*k)).and_then(serde_json::Value::as_str).map(str::to_string)
}

pub async fn note_source(pool: &SqlitePool, meeting_id: &str) -> sqlx::Result<Option<NoteSource>> {
    let row: Option<MeetingFields> = sqlx::query_as(
        "SELECT m.sync_id, m.title, CAST(m.created_at AS TEXT), CAST(m.updated_at AS TEXT), f.sync_id, m.mode,
                m.audio_retention, m.audio_expires_at, m.audio_state, m.audio_deleted_at, m.kind
         FROM meetings m LEFT JOIN folders f ON f.id = m.folder_id WHERE m.id = ? AND m.sync_id IS NOT NULL",
    )
    .bind(meeting_id)
    .fetch_optional(pool)
    .await?;
    let Some((sync_id, title, created, updated, folder, mode, retention, expires, audio_state, audio_deleted_at, kind)) = row else { return Ok(None) };
    let created = text::as_stamp(created.as_deref()).unwrap_or_else(epoch);
    let updated = text::as_stamp(updated.as_deref()).unwrap_or_else(|| created.clone());

    let raw: Vec<LineRow> = sqlx::query_as(
        "SELECT id, transcript, audio_start_time, audio_end_time, speaker FROM transcripts WHERE meeting_id = ? ORDER BY COALESCE(audio_start_time, 0), timestamp, id",
    )
    .bind(meeting_id)
    .fetch_all(pool)
    .await?;
    let lines = raw
        .into_iter()
        .map(|(id, words, start, end, key)| {
            let start = start.unwrap_or(0.0);
            (Line { id: format!("seg-{id}"), start, end: end.unwrap_or(start), speaker: None, text: words }, key)
        })
        .collect();

    let named: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT ms.speaker_key, p.name, p.sync_id FROM meeting_speakers ms LEFT JOIN people p ON p.id = ms.person_id WHERE ms.meeting_id = ? ORDER BY ms.speaker_key",
    )
    .bind(meeting_id)
    .fetch_all(pool)
    .await?;
    let speakers = named
        .into_iter()
        .map(|(key, name, person)| SpeakerSource { name: speaker_label(Some(&key), name.as_deref()).unwrap_or_else(|| key.clone()), key, person })
        .collect();

    let summary_row: Option<SummaryRow> =
        sqlx::query_as("SELECT status, result, CAST(updated_at AS TEXT), metadata, result_backup FROM summary_processes WHERE meeting_id = ?").bind(meeting_id).fetch_optional(pool).await?;
    let (summary_status, summary_at, summary_model, summary) = match summary_row {
        None => (None, None, None, None),
        Some((status, result, at, metadata, earlier)) => {
            let word = summary_word(&status);
            let done = word == "done";
            // When a new one fails or is stopped, the summary shown here is the earlier one, and the
            // other devices keep it too. While it is written the note has none, as the earlier app
            // writes it (both apps' files must match)
            let shown = match word {
                "done" => result,
                "failed" => earlier.or(result),
                _ => None,
            };
            let markdown = json_text(shown.as_deref(), &["markdown"]);
            let model = json_text(metadata.as_deref(), &["model", "model_name"]);
            (Some(word.to_string()), if done { text::as_stamp(at.as_deref()) } else { None }, model, markdown)
        }
    };
    let notes: Option<String> = sqlx::query_scalar("SELECT body_markdown FROM meeting_user_notes WHERE meeting_id = ?").bind(meeting_id).fetch_optional(pool).await?;
    Ok(Some(NoteSource {
        meeting_id: meeting_id.to_string(),
        sync_id,
        title,
        created,
        updated,
        folder,
        mode,
        retention,
        expires: text::as_stamp(expires.as_deref()),
        audio_state,
        audio_deleted_at: text::as_stamp(audio_deleted_at.as_deref()),
        lines,
        speakers,
        summary_status,
        summary_at,
        summary_model,
        summary,
        notes,
        kind,
    }))
}

/// One file this computer wrote (or was about to)
#[derive(Debug, Clone, PartialEq)]
pub struct Written {
    pub sync_id: String,
    pub kind: String,
    pub rel_path: String,
    pub sha256: String,
    pub content_key: Option<String>,
    pub rev: Option<i64>,
    pub updated: Option<String>,
    pub exported_at: String,
}

impl Written {
    pub fn new(kind: &str, sync_id: &str, rel: &str, bytes: &[u8], at: &str) -> Written {
        Written { sync_id: sync_id.into(), kind: kind.into(), rel_path: rel.into(), sha256: text::sha256(bytes), content_key: None, rev: None, updated: None, exported_at: at.into() }
    }
}

type WrittenRow = (String, String, String, String, Option<String>, Option<i64>, Option<String>, String);

async fn written_in<'e, E: sqlx::Executor<'e, Database = sqlx::Sqlite>>(db: E, table: &str) -> sqlx::Result<Vec<Written>> {
    let rows: Vec<WrittenRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT sync_id, kind, rel_path, sha256, content_key, rev, updated, exported_at FROM {table}"))).fetch_all(db).await?;
    Ok(rows
        .into_iter()
        .map(|(sync_id, kind, rel_path, sha256, content_key, rev, updated, exported_at)| Written { sync_id, kind, rel_path, sha256, content_key, rev, updated, exported_at })
        .collect())
}

/// The record of a finished, verified run
pub async fn written(pool: &SqlitePool) -> sqlx::Result<Vec<Written>> {
    written_in(pool, "sync_state").await
}

/// Files a run was about to write when it stopped
pub async fn pending(pool: &SqlitePool) -> sqlx::Result<Vec<Written>> {
    written_in(pool, "sync_pending").await
}

/// Notes a file just before it is written, so a run cut short still knows it as its own
pub async fn about_to_write(pool: &SqlitePool, w: &Written) -> sqlx::Result<()> {
    sqlx::query("INSERT OR REPLACE INTO sync_pending (sync_id, kind, rel_path, sha256, content_key, rev, updated, exported_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&w.sync_id)
        .bind(&w.kind)
        .bind(&w.rel_path)
        .bind(&w.sha256)
        .bind(&w.content_key)
        .bind(w.rev)
        .bind(&w.updated)
        .bind(&w.exported_at)
        .execute(pool)
        .await?;
    Ok(())
}

/// The record as a set, for telling whether it changed
fn record_key(rows: &[Written]) -> Vec<String> {
    let mut keys: Vec<String> = rows.iter().map(|w| format!("{}|{}|{}|{}|{:?}|{:?}|{:?}|{}", w.kind, w.rel_path, w.sync_id, w.sha256, w.content_key, w.rev, w.updated, w.exported_at)).collect();
    keys.sort();
    keys
}

async fn insert_written(tx: &mut sqlx::SqliteConnection, w: &Written) -> sqlx::Result<()> {
    sqlx::query("INSERT INTO sync_state (sync_id, kind, rel_path, sha256, content_key, rev, updated, exported_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
        .bind(&w.sync_id)
        .bind(&w.kind)
        .bind(&w.rel_path)
        .bind(&w.sha256)
        .bind(&w.content_key)
        .bind(w.rev)
        .bind(&w.updated)
        .bind(&w.exported_at)
        .execute(tx)
        .await?;
    Ok(())
}

/// Replaces the whole record at once, after the vault read back as planned, but only when the
/// record is still `before` (what the run started from): a run of the other app in between keeps
/// its rows, and false is returned. Only the pending rows named in `pending_done` are cleared.
pub async fn replace_written(pool: &SqlitePool, before: &[Written], pending_done: &[(String, String)], rows: &[Written]) -> sqlx::Result<bool> {
    let mut tx = pool.begin().await?;
    // A write first, so the transaction holds the write lock before it compares
    sqlx::query("UPDATE sync_state SET rel_path = rel_path WHERE 0").execute(&mut *tx).await?;
    let now = written_in(&mut *tx, "sync_state").await?;
    if record_key(&now) != record_key(before) {
        tx.rollback().await?;
        return Ok(false);
    }
    sqlx::query("DELETE FROM sync_state").execute(&mut *tx).await?;
    for (kind, rel) in pending_done {
        sqlx::query("DELETE FROM sync_pending WHERE kind = ? AND rel_path = ?").bind(kind).bind(rel).execute(&mut *tx).await?;
    }
    for w in rows {
        insert_written(&mut tx, w).await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// The title, folder or name both sides last agreed on
#[derive(Debug, Clone, PartialEq)]
pub struct Base {
    pub name: String,
    pub folder: Option<String>,
    /// When it was last changed here or by a filing file; empty when only a note said so
    pub changed_at: String,
}

pub async fn bases(pool: &SqlitePool, kind: &str) -> sqlx::Result<HashMap<String, Base>> {
    let rows: Vec<(String, String, Option<String>, String)> =
        sqlx::query_as("SELECT sync_id, name, folder_sync_id, changed_at FROM vault_base WHERE kind = ?").bind(kind).fetch_all(pool).await?;
    Ok(rows.into_iter().map(|(id, name, folder, changed_at)| (id, Base { name, folder, changed_at })).collect())
}

pub async fn set_base<'e>(db: impl sqlx::SqliteExecutor<'e>, kind: &str, id: &str, b: &Base) -> sqlx::Result<()> {
    sqlx::query("INSERT OR REPLACE INTO vault_base (kind, sync_id, name, folder_sync_id, changed_at) VALUES (?, ?, ?, ?, ?)")
        .bind(kind)
        .bind(id)
        .bind(&b.name)
        .bind(&b.folder)
        .bind(&b.changed_at)
        .execute(db)
        .await?;
    Ok(())
}

pub async fn drop_base(pool: &SqlitePool, kind: &str, id: &str) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM vault_base WHERE kind = ? AND sync_id = ?").bind(kind).bind(id).execute(pool).await?;
    Ok(())
}

/// The other devices in the library, by their general names
pub async fn devices(pool: &SqlitePool) -> sqlx::Result<Vec<(String, String)>> {
    sqlx::query_as("SELECT id, name FROM vault_devices ORDER BY name, id").fetch_all(pool).await
}
