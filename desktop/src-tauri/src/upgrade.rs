//! Bringing a library up to date (plan AE6). A library made or last opened by an older version of
//! the earlier app lacks some of its schema changes; the new app replaces the earlier one through
//! an ordinary update, so it has to apply them itself, the way the earlier app would have.
//!
//! * The schema changes since the first public version are kept as data in `migrations/`, their
//!   checksums pinned by a test. They are applied as the earlier app's database library applies them: each in its own transaction,
//!   recorded in `_sqlx_migrations` with the same checksum, so the earlier app still accepts the
//!   library. Windows builds of the earlier app embedded the files with CRLF line endings and Mac
//!   builds with LF, so the checksum follows the system (plan PK2).
//! * Before any change, a copy of the whole library is made with `VACUUM INTO` (a consistent
//!   snapshot, even of rows still in the write-ahead log) beside it in `backups/`, named and kept as
//!   the earlier app names and keeps them (`meeting_minutes.pre-<newest change>.<UTC time>.bak`, the
//!   three newest). The copy is checked before anything is changed; without a good copy, nothing
//!   is.
//! * A library with a change this app does not know, or one that did not finish, is never touched
//!   (`schema::check` refuses it as before).
//! * A shipped build with no library yet (a first start on a new computer) makes an empty one:
//!   the tables the first public version had (`schema/foundation.sql`), then the same files; so it does over a file with no tables at all (a
//!   zero-byte file from a first start that failed). A file with tables but no record of changes
//!   is someone else's and is refused. A development build never makes one.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha384};
use sqlx::sqlite::SqliteConnectOptions;
use sqlx::{Connection, SqliteConnection};

use crate::schema::{self, SchemaProblem};

/// The changes the first public version already carried: version, description, and the checksums
/// recorded for them on a Mac and on Windows. Every library ever released has them, so they are
/// never applied here: a new library is laid down from `schema/foundation.sql`, which leaves the
/// same tables, and their record is written as if they had been.
const FOUNDATION: &[(i64, &str, &str, &str)] = &[
    (
        20250916100000,
        "initial_schema",
        "7458ff9ff8c4fc1d0c21fba3078b72555ed8e7585c05c12f21e92a6406ce2fa5bdb37b1a571d0fd37be9f1142786685b",
        "298f47afaa1fe9b3312bc1d9d23d0bc780bdd12f54206df690b5aa7c1117bc3d1c40d99918d7266e5522bd86ef8d7793",
    ),
    (
        20250920155811,
        "add_openrouter_api_key",
        "214d65142af1c9f35bf70c8b56742f90cea59ad238f88474f4a4e68d0d2379daf2cce26aa019f86cfca02a2bea380bd2",
        "e006a52615896541acce6ea2ba1e918109976d78792b70a41ecc94f07ed255dbd79038a6022f1c7c5e9e8803d0b2d3d0",
    ),
    (
        20251006000000,
        "add_audio_sync_fields",
        "8a82ee1452083b05f6ac4a1ff84cdb08ae1c579b9e8405f11a91d612f8d4ffe1dcbaa864b6661bcc1465b5a325aa54d4",
        "9ac46a88e49d20e3b665d79912134c14106460675dd8aa70ecb3eb25e934bd9fda102a6c2a932078f44671c30c8640a4",
    ),
    (
        20251010153942,
        "add_ollama_endpoint",
        "27c924fdd27b50288ef0bbaccde5731acccfc1e72a7c41018e69638c72b6c074d851e8536f840c8663a829ffd55e43e5",
        "eb12baae2c08a0487c28ae64eb18c1f115cb110c5bc6ba127322b1952e06367b1e26c45c0642c26ea153e7729edb2cc2",
    ),
    (
        20251101000000,
        "add_summary_backup",
        "dab914be5bdf2f3b718f2c6b30f62e30750b2ff24af94b83a82e4a7f30a336dcab1187dcb32959a1c3bdcfd78ec62139",
        "07d6ed23b60c0af3de7cb1891c9c3a79c0310c9d6e857e0441e1615f7574cb62f44329cc318af386f3d23a9b7c8a3950",
    ),
    (
        20251105120000,
        "add_pro_license_custom_openai",
        "f5de8e11d508dd1bef80b8b95ba33675b24fea4d63742c7d16b2cdfd8054c5a02415daf9b7becc8277beef7beb446e91",
        "e91730ceb5dca556da33c49daa79db820b8d499f8a246e6397168a1b56b3b15a4001dc20dc74b7877206e8bc2213fa2f",
    ),
    (
        20251110000000,
        "add_grace_period_to_licensing",
        "0b7283bccaede4f067c375539736e2da7a77bd0aa2d52643aafcf9d379b8bbbf9251b04f0a08057ef0dfb1b182d1ec3d",
        "f11c86bf0ef57c6daec61a7f1de4f403c5fe6d9aafdf1677229db777b711935be633279a37efcb8e6555b1438fb0bea8",
    ),
    (
        20251110000001,
        "add_speaker_field",
        "8c7e0dd650585576c55da259a091618cc6597f13a77d62bdb1ed4c827ed77e5e4e759bcd418eb79e2158fb2f3801f667",
        "c5d436603d3fc94728c62eb1cbeb22245ad345dfabefdc2d29e679204af24c5c966c8b4b1caeed4bde1f2a706c24613e",
    ),
    (
        20251223000000,
        "add_meeting_notes",
        "9a2891ab5801b6c987ec9c4aca34581ca41ff7f25385e039340da9688cc19df4b590b9e98d5f01bf5f33a7e985d3d15c",
        "d9024f5483da5adcfe3cae4fccea9c5be755d9e46f25aa666b4d40a466dd3fc2039e1a2998d7c5ac63c4777eb9392377",
    ),
    (
        20251229000000,
        "add_gemini_api_key",
        "f24ee2cf9a10d33141258f0edfc59bdd3354dfb0bd4307e82b5a0d9aede013df91252ce84f2382613e3f04e4f61c331b",
        "806e0cfce84a9a7a8cbc7bd19c33a040963913b57a6f28932b5ff3fbdaa111aff290fc5fd8d5b4491b61b8aa69b5a6a9",
    ),
];
const FOUNDATION_SQL: &str = include_str!("../schema/foundation.sql");

/// Every schema change since, oldest first: version, description and the file's text
pub const MIGRATIONS: &[(i64, &str, &str)] = &[
    (20261027000000, "add_speakers_and_people", include_str!("../migrations/20261027000000_add_speakers_and_people.sql")),
    (20261028000000, "add_folders", include_str!("../migrations/20261028000000_add_folders.sql")),
    (20261031000000, "add_person_notes", include_str!("../migrations/20261031000000_add_person_notes.sql")),
    (20261101000000, "add_voiceprints", include_str!("../migrations/20261101000000_add_voiceprints.sql")),
    (20261102000000, "drop_unused_tables", include_str!("../migrations/20261102000000_drop_unused_tables.sql")),
    (20261103000000, "add_meeting_user_notes", include_str!("../migrations/20261103000000_add_meeting_user_notes.sql")),
    (20261104000000, "add_markdown_export", include_str!("../migrations/20261104000000_add_markdown_export.sql")),
    (20261105000000, "add_audio_retention", include_str!("../migrations/20261105000000_add_audio_retention.sql")),
    (20261106000000, "add_retention_settings", include_str!("../migrations/20261106000000_add_retention_settings.sql")),
    (20261107000000, "add_cloud_switch", include_str!("../migrations/20261107000000_add_cloud_switch.sql")),
    (20261108000000, "add_vault", include_str!("../migrations/20261108000000_add_vault.sql")),
    (20261109000000, "add_meeting_names", include_str!("../migrations/20261109000000_add_meeting_names.sql")),
    (20261110000000, "add_transcript_edits", include_str!("../migrations/20261110000000_add_transcript_edits.sql")),
    (20261111000000, "add_meeting_kind", include_str!("../migrations/20261111000000_add_meeting_kind.sql")),
    (20261130000000, "add_person_is_me", include_str!("../migrations/20261130000000_add_person_is_me.sql")),
    (20261130000001, "add_meeting_topics", include_str!("../migrations/20261130000001_add_meeting_topics.sql")),
    (20261201000000, "add_meeting_parts", include_str!("../migrations/20261201000000_add_meeting_parts.sql")),
    (20261215000000, "add_synced_meetings", include_str!("../migrations/20261215000000_add_synced_meetings.sql")),
    (20261217000000, "add_speaker_by_hand", include_str!("../migrations/20261217000000_add_speaker_by_hand.sql")),
    (20261218000000, "shorter_meeting_names", include_str!("../migrations/20261218000000_shorter_meeting_names.sql")),
    (20261223000000, "add_earlier_names", include_str!("../migrations/20261223000000_add_earlier_names.sql")),
];

/// How many copies made before a schema change are kept (the earlier app's number)
pub const KEEP_BACKUPS: usize = 3;
const PREFIX: &str = "meeting_minutes.pre-";
const SUFFIX: &str = ".bak";

/// What was done to the library before it was opened
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// It already had every change
    UpToDate,
    /// The changes it lacked were applied, after a copy was made
    Upgraded { applied: Vec<i64>, backup: PathBuf },
    /// There was none, and an empty one was made
    Created,
}

/// The folder beside the library that holds the copies
pub fn backups_dir(library: &Path) -> PathBuf {
    library.parent().unwrap_or_else(|| Path::new(".")).join("backups")
}

/// `meeting_minutes.pre-<newest change>.<UTC time>.bak`, as the earlier app names them
pub fn backup_name(newest: i64, now: DateTime<Utc>) -> String {
    format!("{PREFIX}{newest}.{}{SUFFIX}", now.format("%Y%m%dT%H%M%SZ"))
}

/// A schema file's text as the earlier app embedded it on this system: LF on a Mac, CRLF on
/// Windows, whatever the checkout's line endings are
fn as_embedded(text: &str, windows: bool) -> String {
    let lf = text.replace("\r\n", "\n");
    if windows {
        lf.replace('\n', "\r\n")
    } else {
        lf
    }
}

/// The checksum the earlier app's database library records for a schema file: SHA-384 of its text
pub fn checksum(text: &str, windows: bool) -> Vec<u8> {
    Sha384::digest(as_embedded(text, windows).as_bytes()).to_vec()
}

/// The table the earlier app's database library keeps its record in, created as it creates it
const RECORD_TABLE: &str = "CREATE TABLE IF NOT EXISTS _sqlx_migrations (
    version BIGINT PRIMARY KEY,
    description TEXT NOT NULL,
    installed_on TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    success BOOLEAN NOT NULL,
    checksum BLOB NOT NULL,
    execution_time BIGINT NOT NULL
);";

async fn connect(path: &Path, create: bool) -> Result<SqliteConnection> {
    let options = SqliteConnectOptions::new()
        .filename(path)
        .create_if_missing(create)
        .busy_timeout(Duration::from_secs(10))
        // As the earlier app opens it
        .foreign_keys(true)
        .pragma("secure_delete", "ON");
    SqliteConnection::connect_with(&options).await.context("The library could not be opened.")
}

/// The changes a library records, as (version, finished); None when it has no record at all
async fn recorded(conn: &mut SqliteConnection) -> Result<Option<Vec<(i64, bool)>>> {
    let has: Option<(String,)> = sqlx::query_as("SELECT name FROM sqlite_master WHERE type = 'table' AND name = '_sqlx_migrations'")
        .fetch_optional(&mut *conn)
        .await?;
    if has.is_none() {
        return Ok(None);
    }
    Ok(Some(sqlx::query_as("SELECT version, success FROM _sqlx_migrations").fetch_all(&mut *conn).await?))
}

/// Brings the library at `path` up to date, or makes one when `create` allows and there is none.
/// Refuses (and changes nothing in) a library that is not one, is newer, or has an unfinished
/// change. `may_change` is asked just before an existing library would be changed (the app says
/// no while the earlier app has it open).
pub async fn bring_up_to_date(path: &Path, create: bool, now: DateTime<Utc>, may_change: impl FnOnce() -> Result<()>) -> Result<Outcome> {
    bring_up_to_date_on(path, create, now, cfg!(windows), may_change).await
}

async fn bring_up_to_date_on(path: &Path, create: bool, now: DateTime<Utc>, windows: bool, may_change: impl FnOnce() -> Result<()>) -> Result<Outcome> {
    if !path.exists() {
        if !create {
            bail!("No library was found at {}.", path.display());
        }
        return make_new(path, windows, false).await;
    }
    let mut conn = connect(path, false).await?;
    let Some(applied) = recorded(&mut conn).await? else {
        // No record of changes. With no tables either (a zero-byte file from a first start that
        // failed), it is a library never made, as the earlier app treated it; with tables of its
        // own, it is someone else's file and is never touched.
        let tables: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
            .fetch_one(&mut conn)
            .await?;
        conn.close().await.ok();
        if tables > 0 {
            bail!("{}", SchemaProblem::NotALibrary);
        }
        if !create {
            bail!("The library at {} is empty, and a development build never makes one.", path.display());
        }
        // Not while the earlier app holds it; then the empty file's journal goes with it
        may_change()?;
        for leftover in ["-wal", "-shm"] {
            let file = PathBuf::from(format!("{}{leftover}", path.display()));
            if file.exists() {
                std::fs::remove_file(&file).context("A file left beside the empty library could not be removed.")?;
            }
        }
        return make_new(path, windows, true).await;
    };
    let missing = match schema::check(&applied) {
        Ok(()) => {
            conn.close().await.ok();
            return Ok(Outcome::UpToDate);
        }
        Err(SchemaProblem::Older(v)) if FOUNDATION.iter().any(|f| f.0 == v) => {
            conn.close().await.ok();
            bail!("{}", SchemaProblem::NotALibrary);
        }
        Err(SchemaProblem::Older(_)) => MIGRATIONS.iter().filter(|(v, _, _)| !applied.iter().any(|(a, _)| a == v)).collect::<Vec<_>>(),
        Err(problem) => {
            conn.close().await.ok();
            bail!("{problem}");
        }
    };
    if let Err(e) = may_change() {
        conn.close().await.ok();
        return Err(e);
    }
    let newest = MIGRATIONS.last().map(|(v, _, _)| *v).unwrap_or_default();
    let backup = match back_up(&mut conn, path, newest, now).await {
        Ok(backup) => backup,
        Err(e) => {
            conn.close().await.ok();
            return Err(e.context("This library is from an older version of Chatterleaf and needs bringing up to date, but a copy of it could not be made first, so it was left untouched."));
        }
    };
    let mut done = Vec::new();
    for (version, description, text) in missing {
        if let Err(e) = apply(&mut conn, *version, description, text, windows).await {
            conn.close().await.ok();
            return Err(e.context(format!(
                "Bringing the library up to date stopped at schema change {version}. The changes before it were kept, and a copy from before any change is in {}.",
                backup.display()
            )));
        }
        done.push(*version);
    }
    conn.close().await.ok();
    Ok(Outcome::Upgraded { applied: done, backup })
}

/// One schema change in its own transaction, recorded as the earlier app's library records it
async fn apply(conn: &mut SqliteConnection, version: i64, description: &str, text: &str, windows: bool) -> Result<()> {
    let sql = as_embedded(text, windows);
    let started = Instant::now();
    let mut tx = conn.begin().await?;
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql)).execute(&mut *tx).await.with_context(|| format!("schema change {version} ({description})"))?;
    record(&mut tx, version, description, checksum(text, windows), started.elapsed()).await?;
    tx.commit().await?;
    Ok(())
}

/// Writes down one finished schema change
async fn record(conn: &mut SqliteConnection, version: i64, description: &str, checksum: Vec<u8>, took: Duration) -> Result<()> {
    sqlx::query("INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (?1, ?2, TRUE, ?3, ?4)")
        .bind(version)
        // Named as the earlier app's library names it, from the file name
        .bind(description.replace('_', " "))
        .bind(checksum)
        .bind(i64::try_from(took.as_nanos()).unwrap_or(i64::MAX))
        .execute(conn)
        .await?;
    Ok(())
}

/// The first public version's tables in an empty database, with the record of how they came to be
async fn lay_foundation(conn: &mut SqliteConnection, windows: bool) -> Result<()> {
    let mut tx = conn.begin().await?;
    sqlx::raw_sql(RECORD_TABLE).execute(&mut *tx).await?;
    sqlx::raw_sql(FOUNDATION_SQL).execute(&mut *tx).await.context("the first tables")?;
    for (version, description, mac, win) in FOUNDATION {
        record(&mut tx, *version, description, from_hex(if windows { win } else { mac })?, Duration::ZERO).await?;
    }
    tx.commit().await?;
    Ok(())
}

fn from_hex(hex: &str) -> Result<Vec<u8>> {
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).context("a checksum is not hexadecimal")).collect()
}

/// An empty database with the first `changes` schema changes after the foundation, for tests and
/// the sample library
#[cfg(any(test, feature = "sample"))]
pub async fn library_with(path: &Path, changes: usize, windows: bool) -> Result<()> {
    let mut conn = connect(path, true).await?;
    lay_foundation(&mut conn, windows).await?;
    for (version, description, text) in MIGRATIONS.iter().take(changes) {
        apply(&mut conn, *version, description, text, windows).await?;
    }
    conn.close().await?;
    Ok(())
}

/// An empty library, every change applied, written under a temporary name and moved into place
/// only when complete. `replacing` puts it over an empty file with no tables.
async fn make_new(path: &Path, windows: bool, replacing: bool) -> Result<Outcome> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).context("The app's data folder could not be made.")?;
    }
    let part = path.with_extension("sqlite.part");
    let _ = std::fs::remove_file(&part);
    let mut conn = connect(&part, true).await?;
    let made = async {
        lay_foundation(&mut conn, windows).await?;
        for (version, description, text) in MIGRATIONS {
            apply(&mut conn, *version, description, text, windows).await?;
        }
        anyhow::Ok(())
    }
    .await;
    conn.close().await.ok();
    if let Err(e) = made {
        let _ = std::fs::remove_file(&part);
        return Err(e.context("A new library could not be made."));
    }
    if path.exists() && !replacing {
        // Someone made one meanwhile: theirs is kept
        let _ = std::fs::remove_file(&part);
        return Ok(Outcome::UpToDate);
    }
    std::fs::rename(&part, path).context("A new library could not be put in place.")?;
    Ok(Outcome::Created)
}

/// Copies the library into `backups/`, checks the copy opens and holds the same record of
/// changes, and keeps only the newest copies
async fn back_up(conn: &mut SqliteConnection, library: &Path, newest: i64, now: DateTime<Utc>) -> Result<PathBuf> {
    let dir = backups_dir(library);
    std::fs::create_dir_all(&dir).context("The backups folder could not be made.")?;
    let done = dir.join(backup_name(newest, now));
    let part = done.with_extension("part");
    let _ = std::fs::remove_file(&part);
    sqlx::query("VACUUM INTO ?").bind(part.to_string_lossy().into_owned()).execute(&mut *conn).await.context("The copy could not be written.")?;
    let check = async {
        let mut copy = connect(&part, false).await?;
        let ok: String = sqlx::query_scalar("PRAGMA quick_check").fetch_one(&mut copy).await?;
        let theirs = recorded(&mut copy).await?;
        copy.close().await.ok();
        let ours = recorded(conn).await?;
        if ok != "ok" || theirs.map(|mut v| { v.sort(); v }) != ours.map(|mut v| { v.sort(); v }) {
            return Err(anyhow!("the copy does not match the library"));
        }
        anyhow::Ok(())
    }
    .await;
    if let Err(e) = check {
        let _ = std::fs::remove_file(&part);
        return Err(e.context("The copy could not be checked."));
    }
    std::fs::rename(&part, &done).context("The copy could not be named.")?;
    prune(&dir, &done);
    Ok(done)
}

/// Keeps the newest copies made before a schema change; other files in the folder stay
fn prune(dir: &Path, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut copies: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            // Ordered by the time in the name, which follows the version
            let stamp = name.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?.rsplit('.').next()?.to_string();
            Some((stamp, e.path()))
        })
        .collect();
    copies.sort();
    let excess = copies.len().saturating_sub(KEEP_BACKUPS);
    for (_, path) in copies.into_iter().take(excess) {
        if path != keep {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::migrate::{Migration, MigrationType, Migrator};
    use sqlx::sqlite::SqlitePoolOptions;
    use std::borrow::Cow;

    fn allow() -> Result<()> {
        Ok(())
    }

    fn refuse() -> Result<()> {
        Err(anyhow!("refused"))
    }

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    const ALL: usize = 31;

    /// A library as the earlier app leaves it with its first `n` changes: its foundation, then the
    /// rest through its own database library (sqlx), which also checks what is recorded already
    async fn earlier_app_library(path: &Path, n: usize, windows: bool) {
        if !path.exists() {
            library_with(path, 0, windows).await.unwrap();
        }
        let foundation = FOUNDATION.iter().map(|(v, d, mac, win)| {
            let mut m = Migration::new(*v, Cow::Owned(d.replace('_', " ")), MigrationType::Simple, sqlx::SqlStr::from_static(""), false);
            m.checksum = Cow::Owned(from_hex(if windows { win } else { mac }).unwrap());
            m
        });
        let later = MIGRATIONS
            .iter()
            .take(n - FOUNDATION.len())
            .map(|(v, d, t)| Migration::new(*v, Cow::Owned(d.replace('_', " ")), MigrationType::Simple, sqlx::SqlSafeStr::into_sql_str(sqlx::AssertSqlSafe(as_embedded(t, windows))), false));
        let mut migrator = Migrator::DEFAULT;
        migrator.migrations = Cow::Owned(foundation.chain(later).collect());
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(SqliteConnectOptions::new().filename(path).create_if_missing(true).foreign_keys(true))
            .await
            .unwrap();
        migrator.run(&pool).await.unwrap();
        pool.close().await;
    }

    /// Every table, index and trigger as SQLite records it, and the record of changes
    async fn shape(path: &Path) -> (Vec<(String, Option<String>)>, Vec<(i64, String, bool, Vec<u8>)>) {
        let mut conn = connect(path, false).await.unwrap();
        let tables = sqlx::query_as("SELECT name, sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name").fetch_all(&mut conn).await.unwrap();
        let record = sqlx::query_as("SELECT version, description, success, checksum FROM _sqlx_migrations ORDER BY version").fetch_all(&mut conn).await.unwrap();
        conn.close().await.unwrap();
        (tables, record)
    }

    #[test]
    fn the_foundation_and_the_files_together_are_the_known_list() {
        let ours: Vec<(i64, &str)> = FOUNDATION.iter().map(|f| (f.0, f.1)).chain(MIGRATIONS.iter().map(|(v, d, _)| (*v, *d))).collect();
        assert_eq!(ours, schema::KNOWN);
        assert_eq!(ours.len(), ALL);
    }

    /// Libraries on people's computers have exactly these columns (name, type, required, default,
    /// place in the key) and links; a new library must be the same
    #[tokio::test]
    async fn the_foundation_has_the_columns_of_every_released_library() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.sqlite");
        library_with(&path, 0, false).await.unwrap();
        let mut conn = connect(&path, false).await.unwrap();
        let columns: Vec<String> = sqlx::query_scalar(COLUMNS).fetch_all(&mut conn).await.unwrap();
        let links: Vec<String> = sqlx::query_scalar(LINKS).fetch_all(&mut conn).await.unwrap();
        conn.close().await.unwrap();
        assert_eq!(columns, include_str!("../tests/foundation-columns.txt").lines().collect::<Vec<_>>());
        assert_eq!(links, ["summary_processes.meeting_id > meetings.id CASCADE", "transcript_chunks.meeting_id > meetings.id CASCADE", "transcripts.meeting_id > meetings.id CASCADE"]);
    }

    const COLUMNS: &str = "SELECT m.name || '.' || c.name || ' ' || c.type || ' ' || c.\"notnull\" || ' ' || COALESCE(c.dflt_value, '-') || ' ' || c.pk
        FROM sqlite_master m, pragma_table_info(m.name) c WHERE m.type = 'table' AND m.name <> '_sqlx_migrations' ORDER BY m.name, c.cid";
    const LINKS: &str = "SELECT m.name || '.' || f.\"from\" || ' > ' || f.\"table\" || '.' || f.\"to\" || ' ' || f.on_delete
        FROM sqlite_master m, pragma_foreign_key_list(m.name) f WHERE m.type = 'table' ORDER BY m.name";

    #[tokio::test]
    async fn a_file_from_before_any_released_version_is_refused_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.sqlite");
        library_with(&path, 0, false).await.unwrap();
        let mut conn = connect(&path, false).await.unwrap();
        sqlx::query("DELETE FROM _sqlx_migrations WHERE version = ?").bind(FOUNDATION[9].0).execute(&mut conn).await.unwrap();
        conn.close().await.unwrap();
        let before = std::fs::read(&path).unwrap();
        let e = bring_up_to_date(&path, true, Utc::now(), allow).await.unwrap_err();
        assert!(format!("{e:#}").contains("not a Chatterleaf library"), "{e:#}");
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    /// The SHA-384 of each schema file (LF line endings), pinned here so the copies are checked
    /// even after the earlier app's folder is deleted
    const PINNED: &[(i64, &str)] = &[
        (20261027000000, "f1ef45ed4955ffa5052567972473d0743b5a73d22d2a72b6c9af6a85ffb326383c3d32ff985c3383f5165d63f9064c27"),
        (20261028000000, "a2104681c6035cecf9d912fd6b9f904c890a0776af24f63f4e05d3b215543f6bb297f64ea06bb46a004a18d7d60198d6"),
        (20261031000000, "2f53a35842fec2d5c488b4905d04ce6a16a479a4175a41832df2f7302dd7cb3f9dd5dcf730e0bcd30fe67cbcf49fba1d"),
        (20261101000000, "1d5ed026d00fbf68a7af656c5581b1f1e4f3f250a6152f1f23954a526fe48b7612e66e6d61a50eb78332e37253295a1c"),
        (20261102000000, "04cfcaef927b40a812077d69d006a3a5d9927e61e8afbefada56afa3fa2a4afa22a09f9e6daac6bbfbd00418065a2790"),
        (20261103000000, "9e6d8e2f675d626969aa14964b1328857e188b93e85bcaa1309b2518572537d86d767ae2fa36d7076796f3a563dace31"),
        (20261104000000, "2ff8a0b1f86462e6ac8f34db68216904278071e91ee94e095f0f610e1c251f669844e64143b336e9b1e8100b9c5f3ce9"),
        (20261105000000, "f2dd9467ed1ee73498ee7e67200e9976cb061224af92ae78412ef0b9a2120c42c55e91cee68f3e0d6c58585909636a18"),
        (20261106000000, "28196332be2092d29a08f2989ac25e10f3733cdbd3ead5235834a6e3d320f9dcc216535a1113f9028bb9f43fceba5881"),
        (20261107000000, "54d68ebb02721e0c2d7718d792efcaa83cdcf193ad9434de5d1426caf65f3f0e21fdf575cf3348d957930675149207db"),
        (20261108000000, "06edf4229745c75d3b1e3ba06fa9bc965ae88eadb33e163b17a7b61602d16ea2543809182cff63d639a518e3f289f349"),
        (20261109000000, "69fc31d0050611d83bc2b33d09e0df54c922563b084ab6b2b90b28f9490c5350958fd5518a7f5d8b91ea8f44bd82b917"),
        (20261110000000, "899d056170f2f98c53e344b655618452ff9b70f530a5273428b01abd7a36f3805a1c60a456482dc8fe19061e72fa74e0"),
        (20261111000000, "cec4020f6875311fcce636ab4e917f5f4df288c6227b64643e27049810656297db1b1666533745bf1e1f60b9fc920081"),
        (20261130000000, "676a84b146378c5d3a67879af6a305a674ef664bc3080a04783681340350eca2b110c5afbbff07854856a3945f08584b"),
        (20261130000001, "94be0d4e8ed5bcb86c41acc9c10ede4c894fa9f8f4401f7f3da4720634e66135faff10fc7ffc289573bb6a777f5c9c2a"),
        (20261201000000, "1571f9fd4b9296de7bec040037de90833f594ce9a2b125ef919caf5e82b9c81f411850e1c0eb430599e49d2e95d20095"),
        (20261215000000, "23e1d2d2e9c4794df1d3aad5bc3b4fa55e5c407ee976166a82d6a855f8a5e3c526eec090ec3ff9f5a0c41333c9a3262e"),
        (20261217000000, "acda3adad290318c531abaef3c69a7be0fb3dd9cdc453d6be669d4987f4b8484ca4c7053690c1147e20f19df8378cfc8"),
        (20261218000000, "1b6d61afdd1779617f5653f291f40c978837064e294d4e214fe9dfa4f7eb932b6943a2be108422f8aa78ea8050a65e11"),
        (20261223000000, "5652b171a87dd2faccf0ea6a8a7b275ffe0a34e0b2039435446feb797e69b9c8942b5e17d9cf69fff7c5bb3e12b73c7b"),
    ];

    #[test]
    fn the_schema_files_match_their_pinned_checksums() {
        assert_eq!(PINNED.len(), MIGRATIONS.len());
        for ((version, _, text), (pinned_version, pinned)) in MIGRATIONS.iter().zip(PINNED) {
            assert_eq!(version, pinned_version);
            let hex: String = checksum(text, false).iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(&hex, pinned, "schema file {version} changed");
        }
    }

    #[tokio::test]
    async fn an_empty_file_or_one_with_no_tables_is_a_fresh_library() {
        let dir = tempfile::tempdir().unwrap();
        let reference = dir.path().join("reference.sqlite");
        earlier_app_library(&reference, ALL, cfg!(windows)).await;
        // A zero-byte file left by a first start that failed
        let empty = dir.path().join("empty/meeting_minutes.sqlite");
        std::fs::create_dir_all(empty.parent().unwrap()).unwrap();
        std::fs::write(&empty, b"").unwrap();
        // A database with no tables at all
        let bare = dir.path().join("bare/meeting_minutes.sqlite");
        std::fs::create_dir_all(bare.parent().unwrap()).unwrap();
        connect(&bare, true).await.unwrap().close().await.unwrap();
        for file in [&empty, &bare] {
            // A development build never makes one, and leaves the file as it is
            let before = std::fs::read(file).unwrap();
            assert!(bring_up_to_date(file, false, Utc::now(), allow).await.is_err());
            assert_eq!(std::fs::read(file).unwrap(), before);
            // Not while the earlier app holds its lock: the file stays as it is
            assert!(bring_up_to_date(file, true, Utc::now(), refuse).await.is_err());
            assert_eq!(std::fs::read(file).unwrap(), before);
            // Leftovers of the empty one's journal go with it
            let wal = PathBuf::from(format!("{}-wal", file.display()));
            let shm = PathBuf::from(format!("{}-shm", file.display()));
            std::fs::write(&wal, b"left over").unwrap();
            std::fs::write(&shm, b"left over").unwrap();
            assert_eq!(bring_up_to_date(file, true, Utc::now(), allow).await.unwrap(), Outcome::Created);
            assert!(!wal.exists() && !shm.exists());
            assert_eq!(shape(file).await, shape(&reference).await);
            crate::library::Library::open(file).await.unwrap().close().await;
        }
    }

    #[test]
    fn checksums_follow_the_systems_line_endings() {
        assert_eq!(checksum("a\r\nb\n", false), checksum("a\nb\n", false));
        assert_eq!(checksum("a\nb\n", true), Sha384::digest(b"a\r\nb\r\n").to_vec());
        assert_ne!(checksum("a\nb\n", true), checksum("a\nb\n", false));
    }

    /// An older library brought up to date is the same as one the earlier app brought up to date,
    /// row for row in the record and statement for statement in the schema, and the earlier app's
    /// own database library still accepts it
    async fn upgrade_matches_the_earlier_app(windows: bool) {
        let dir = tempfile::tempdir().unwrap();
        let older = dir.path().join("older/meeting_minutes.sqlite");
        let reference = dir.path().join("reference/meeting_minutes.sqlite");
        std::fs::create_dir_all(older.parent().unwrap()).unwrap();
        std::fs::create_dir_all(reference.parent().unwrap()).unwrap();
        earlier_app_library(&older, 20, windows).await;
        earlier_app_library(&reference, ALL, windows).await;

        let outcome = bring_up_to_date_on(&older, false, at("2026-12-20T10:00:00Z"), windows, allow).await.unwrap();
        let Outcome::Upgraded { applied, backup } = outcome else { panic!("not upgraded: {outcome:?}") };
        assert_eq!(applied, MIGRATIONS[10..].iter().map(|(v, _, _)| *v).collect::<Vec<_>>());
        assert_eq!(backup.file_name().unwrap().to_string_lossy(), format!("meeting_minutes.pre-{}.20261220T100000Z.bak", MIGRATIONS.last().unwrap().0));
        assert_eq!(shape(&older).await, shape(&reference).await);
        // The copy is the library as it was
        assert_eq!(shape(&backup).await.1.len(), 20);

        // The earlier app (all its changes, same line endings) opens it without complaint
        earlier_app_library(&older, ALL, windows).await;
        // And it is up to date for this app
        assert_eq!(bring_up_to_date_on(&older, false, at("2026-12-20T11:00:00Z"), windows, refuse).await.unwrap(), Outcome::UpToDate);
        crate::library::Library::open(&older).await.unwrap().close().await;
    }

    #[tokio::test]
    async fn an_older_library_is_brought_up_to_date_as_the_earlier_app_would_on_a_mac() {
        upgrade_matches_the_earlier_app(false).await;
    }

    #[tokio::test]
    async fn an_older_library_is_brought_up_to_date_as_the_earlier_app_would_on_windows() {
        upgrade_matches_the_earlier_app(true).await;
    }

    #[tokio::test]
    async fn the_rows_survive_and_the_copy_holds_them_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("meeting_minutes.sqlite");
        earlier_app_library(&path, 25, false).await;
        let mut conn = connect(&path, false).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at) VALUES ('meeting-seed-swap', 'Seed swap', '2026-03-01T10:00:00Z', '2026-03-01T10:00:00Z')")
            .execute(&mut conn)
            .await
            .unwrap();
        conn.close().await.unwrap();
        let Outcome::Upgraded { backup, .. } = bring_up_to_date(&path, false, at("2026-12-20T10:00:00Z"), allow).await.unwrap() else { panic!() };
        for file in [&path, &backup] {
            let mut conn = connect(file, false).await.unwrap();
            let title: String = sqlx::query_scalar("SELECT title FROM meetings WHERE id = 'meeting-seed-swap'").fetch_one(&mut conn).await.unwrap();
            assert_eq!(title, "Seed swap");
            conn.close().await.unwrap();
        }
    }

    #[tokio::test]
    async fn newer_unfinished_and_foreign_files_are_never_touched() {
        let dir = tempfile::tempdir().unwrap();
        // A newer app's change
        let newer = dir.path().join("newer.sqlite");
        earlier_app_library(&newer, ALL, false).await;
        let mut conn = connect(&newer, false).await.unwrap();
        sqlx::query("INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) VALUES (20991231000000, 'later', TRUE, x'00', 0)").execute(&mut conn).await.unwrap();
        conn.close().await.unwrap();
        // An older library whose last change did not finish
        let unfinished = dir.path().join("unfinished.sqlite");
        earlier_app_library(&unfinished, 10, false).await;
        let mut conn = connect(&unfinished, false).await.unwrap();
        sqlx::query("UPDATE _sqlx_migrations SET success = FALSE WHERE version = (SELECT MAX(version) FROM _sqlx_migrations)").execute(&mut conn).await.unwrap();
        conn.close().await.unwrap();
        // Not a library
        let foreign = dir.path().join("foreign.sqlite");
        let mut conn = connect(&foreign, true).await.unwrap();
        sqlx::query("CREATE TABLE notes (x TEXT)").execute(&mut conn).await.unwrap();
        conn.close().await.unwrap();

        for (file, says) in [(&newer, "newer version"), (&unfinished, "did not finish"), (&foreign, "not a Chatterleaf library")] {
            let before = std::fs::read(file).unwrap();
            let e = bring_up_to_date(file, true, Utc::now(), allow).await.unwrap_err();
            assert!(format!("{e:#}").contains(says), "{e:#}");
            assert_eq!(std::fs::read(file).unwrap(), before, "{} changed", file.display());
        }
        assert!(!backups_dir(&newer).exists(), "no copies were made");
    }

    #[tokio::test]
    async fn without_a_good_copy_nothing_is_changed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("meeting_minutes.sqlite");
        earlier_app_library(&path, 20, false).await;
        // A file where the backups folder should be: no copy can be made
        std::fs::write(backups_dir(&path), "in the way").unwrap();
        let before = shape(&path).await;
        let e = bring_up_to_date(&path, false, Utc::now(), allow).await.unwrap_err();
        assert!(format!("{e:#}").contains("left untouched"), "{e:#}");
        assert_eq!(shape(&path).await, before);
    }

    #[tokio::test]
    async fn an_older_library_is_not_changed_while_the_app_says_no() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("meeting_minutes.sqlite");
        earlier_app_library(&path, 20, false).await;
        let before = shape(&path).await;
        let e = bring_up_to_date(&path, false, Utc::now(), || Err(anyhow!("Close the earlier Chatterleaf first."))).await.unwrap_err();
        assert!(format!("{e:#}").contains("earlier Chatterleaf"));
        assert_eq!(shape(&path).await, before);
        assert!(!backups_dir(&path).exists());
    }

    #[tokio::test]
    async fn a_missing_library_is_made_only_when_allowed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data/meeting_minutes.sqlite");
        assert!(bring_up_to_date(&path, false, Utc::now(), allow).await.is_err());
        assert!(!path.exists());
        assert_eq!(bring_up_to_date(&path, true, Utc::now(), refuse).await.unwrap(), Outcome::Created);
        let reference = dir.path().join("reference.sqlite");
        earlier_app_library(&reference, ALL, cfg!(windows)).await;
        assert_eq!(shape(&path).await, shape(&reference).await);
        assert!(!path.with_extension("sqlite.part").exists());
        crate::library::Library::open(&path).await.unwrap().close().await;
    }

    #[test]
    fn only_the_three_newest_copies_are_kept_and_other_files_stay() {
        let dir = tempfile::tempdir().unwrap();
        let names = [
            "meeting_minutes.pre-20261111000000.20261101T090000Z.bak",
            "meeting_minutes.pre-20261201000000.20261202T090000Z.bak",
            "meeting_minutes.pre-20261215000000.20261216T090000Z.bak",
            "meeting_minutes.pre-20261218000000.20261219T090000Z.bak",
            "meeting_minutes.before-sync.20261201T090000000Z.bak",
            "notes.txt",
        ];
        for n in names {
            std::fs::write(dir.path().join(n), "x").unwrap();
        }
        let newest = dir.path().join(names[3]);
        prune(dir.path(), &newest);
        let mut left: Vec<String> = std::fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        let mut want: Vec<String> = names[1..].iter().map(|s| s.to_string()).collect();
        want.sort();
        assert_eq!(left, want, "the oldest copy went; the sync copy and other files stayed");
    }
}
