//! The retention setting, stamping finished recordings with it, and the sweep that deletes audio
//! once it is due. Everything is read and written in the earlier app's columns:
//!
//! * `retention_state` (one row): `default_retention` (the setting), `detect_on_save`,
//!   `last_sweep_at` and `latest_clock_seen` (to notice a clock set back)
//! * `meetings`: `audio_retention`, `audio_expires_at`, `finalized_at`, `audio_state`
//!   (`present`, `none`, `deleted`), `audio_deleted_at`, `mode`
//!
//! Safety rules, all kept from the earlier app: nothing is deleted from a recording that was never
//! stamped, from a folder that fails `files::check`, while the clock reads earlier than one already
//! seen, or when many recordings fall due at once before the person says yes. Added here: nothing
//! at all is deleted while the setting is Keep, and a recording still going (or whose pieces were
//! not joined yet) is not stamped.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::Result;
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use sqlx::SqlitePool;

use super::files::{self, Reach, Refusal};
use super::policy::{self, AudioFacts, Retention, Verdict};
use crate::library::{parse_time, Library};
use crate::recording::checkpoint::CHECKPOINT_DIR;

/// A recording the window never stamped is stamped by the sweep once it has been saved this long
const LATE_AFTER_MINUTES: i64 = 10;

/// The retention setting as saved
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RetentionSetting {
    pub retention: Retention,
    /// The earlier app's "find speakers when a recording is saved"; with it on, audio of recordings
    /// stamped by the sweep is kept rather than deleted after save (speakers were never found)
    pub detect_on_save: bool,
}

/// One meeting's audio as the library has it
#[derive(Debug, Clone, PartialEq)]
struct Audio {
    id: String,
    folder: Option<String>,
    facts: AudioFacts,
    mode: String,
}

/// What one sweep did
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SweepReport {
    pub deleted: usize,
    /// A file in use: tried again next time
    pub waiting: usize,
    /// Due, but the folder is shared or not in a recordings folder: kept
    pub kept_by_rules: usize,
    /// Recordings stamped by this sweep
    pub stamped: usize,
    /// Due recordings held back for a yes, by meeting id
    pub held: Vec<String>,
    /// The clock is earlier than one already seen: nothing was done
    pub clock_went_back: bool,
}

/// What applying a setting to the recordings already kept would do
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ApplyPreview {
    /// Recordings that still have their audio
    pub recordings: usize,
    pub bytes: u64,
    /// Of those, already past the new deadline: deleted at the next sweep
    pub due_now: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Removal {
    Done,
    Waiting,
    Kept(Refusal),
}

const COLUMNS: &str = "id, folder_path, audio_retention, CAST(audio_expires_at AS TEXT), CAST(finalized_at AS TEXT), audio_state, mode";
type Row = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    String,
    String,
);

fn to_audio((id, folder, retention, expires, finalized, state, mode): Row) -> Audio {
    let time = |t: Option<String>| t.as_deref().and_then(parse_time);
    Audio {
        id,
        folder: folder.filter(|f| !f.trim().is_empty()),
        facts: AudioFacts {
            retention: retention.as_deref().and_then(Retention::from_stored),
            expires_at: time(expires),
            finalized_at: time(finalized),
            state,
        },
        mode,
    }
}

fn stamp(t: DateTime<Utc>) -> String {
    t.to_rfc3339()
}

/// The same folder, spelled two ways: the same place on disk when both can be found, otherwise the
/// same text ignoring a trailing separator and letter case
fn same_folder(a: &str, b: &str) -> bool {
    if let (Ok(x), Ok(y)) = (dunce::canonicalize(a), dunce::canonicalize(b)) {
        return x == y;
    }
    let plain = |s: &str| s.trim_end_matches(['/', '\\']).to_lowercase();
    plain(a) == plain(b)
}

/// Pieces of a recording that were not joined yet: it is going, or waits for recovery
fn has_pieces(folder: &Path) -> bool {
    std::fs::read_dir(folder.join(CHECKPOINT_DIR)).is_ok_and(|mut d| d.next().is_some())
}

async fn on_disk<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static, otherwise: T) -> T {
    tokio::task::spawn_blocking(work).await.unwrap_or(otherwise)
}

impl Library {
    pub async fn retention_setting(&self) -> Result<RetentionSetting> {
        let row: Option<(Option<String>, i64)> =
            sqlx::query_as("SELECT default_retention, detect_on_save FROM retention_state WHERE id = 1")
                .fetch_optional(&self.pool)
                .await?;
        let (retention, detect) = row.unwrap_or((None, 0));
        Ok(RetentionSetting {
            // The earlier app's own fallback when the row holds nothing readable
            retention: retention.as_deref().and_then(Retention::from_stored).unwrap_or(Retention::Week),
            detect_on_save: detect != 0,
        })
    }

    /// Saves the setting for recordings made from now on; `detect_on_save` stays as it is
    pub async fn set_retention(&self, retention: Retention) -> Result<()> {
        let pool = self.writer().await?;
        sqlx::query(
            "INSERT INTO retention_state (id, default_retention) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET default_retention = excluded.default_retention",
        )
        .bind(retention.stored())
        .execute(pool)
        .await?;
        Ok(())
    }

    async fn audio_of(pool: &SqlitePool, id: &str) -> Result<Option<Audio>> {
        let row: Option<Row> = sqlx::query_as(&format!("SELECT {COLUMNS} FROM meetings WHERE id = ?"))
            .bind(id)
            .fetch_optional(pool)
            .await?;
        Ok(row.map(to_audio))
    }

    async fn all_audio(pool: &SqlitePool) -> Result<Vec<Audio>> {
        let rows: Vec<Row> = sqlx::query_as(&format!("SELECT {COLUMNS} FROM meetings WHERE delete_requested_at IS NULL"))
            .fetch_all(pool)
            .await?;
        Ok(rows.into_iter().map(to_audio).collect())
    }

    async fn shared(pool: &SqlitePool, id: &str, folder: &str) -> Result<bool> {
        let others: Vec<(String,)> =
            sqlx::query_as("SELECT folder_path FROM meetings WHERE id <> ? AND folder_path IS NOT NULL AND folder_path <> ''")
                .bind(id)
                .fetch_all(pool)
                .await?;
        Ok(others.iter().any(|(other,)| same_folder(other, folder)))
    }

    async fn set_audio_state(pool: &SqlitePool, id: &str, state: &str, deleted_at: Option<DateTime<Utc>>) -> Result<()> {
        sqlx::query("UPDATE meetings SET audio_state = ?, audio_deleted_at = COALESCE(?, audio_deleted_at) WHERE id = ?")
            .bind(state)
            .bind(deleted_at.map(stamp))
            .bind(id)
            .execute(pool)
            .await?;
        Ok(())
    }

    /// Deletes one meeting's audio and writes down what happened
    async fn remove_audio(pool: &SqlitePool, audio: &Audio, roots: &[PathBuf], now: DateTime<Utc>) -> Result<Removal> {
        let Some(folder) = audio.folder.clone() else {
            Self::set_audio_state(pool, &audio.id, "none", None).await?;
            return Ok(Removal::Done);
        };
        let shared = Self::shared(pool, &audio.id, &folder).await?;
        let roots = roots.to_vec();
        let path = PathBuf::from(&folder);
        let done = on_disk(
            move || files::delete_audio(&path, &roots, shared),
            files::Deletion {
                refused: Some(Refusal::Unreachable),
                ..Default::default()
            },
        )
        .await;
        match done.refused {
            Some(Refusal::Missing) => {
                Self::set_audio_state(pool, &audio.id, "none", None).await?;
                Ok(Removal::Done)
            }
            Some(Refusal::Unreachable) => Ok(Removal::Waiting),
            Some(refusal) => Ok(Removal::Kept(refusal)),
            None if done.complete() => {
                Self::set_audio_state(pool, &audio.id, "deleted", Some(now)).await?;
                eprintln!("retention: deleted the audio of {} ({} file(s))", audio.id, done.removed);
                Ok(Removal::Done)
            }
            None => {
                eprintln!("retention: {} audio file(s) of {} stayed; tried again later", done.stayed, audio.id);
                Ok(Removal::Waiting)
            }
        }
    }

    /// Stamps a finished recording that was never stamped with the setting, and with "right after
    /// save" deletes its audio once the transcript is there. True when it stamped it.
    async fn stamp_late(
        pool: &SqlitePool,
        audio: &Audio,
        setting: RetentionSetting,
        roots: &[PathBuf],
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let Some(folder) = audio.folder.clone() else {
            return Ok(false);
        };
        if audio.facts.retention.is_some() {
            return Ok(false);
        }
        let path = PathBuf::from(&folder);
        let (where_, live, pieces, has_audio, mode) = on_disk(
            move || {
                (
                    files::reach(&path),
                    crate::recording::session::is_live(&path),
                    has_pieces(&path),
                    !files::audio_files(&path).is_empty(),
                    files::recorded_mode(&path),
                )
            },
            (Reach::Unreachable, true, true, false, None),
        )
        .await;
        // A drive that is not attached, a recording still going, or pieces not joined yet: later
        if where_ == Reach::Unreachable || live || pieces {
            return Ok(false);
        }
        let mode = if mode.as_deref() == Some("transcript_only") {
            "transcript_only".to_string()
        } else {
            audio.mode.clone()
        };
        let state = if has_audio && mode != "transcript_only" {
            "present"
        } else {
            "none"
        };
        let retention = setting.retention;
        // Taken only while still unstamped, so two stampers never both act
        let taken = sqlx::query(
            "UPDATE meetings SET mode = ?, audio_retention = ?, finalized_at = ?, audio_expires_at = ?, audio_state = ?
             WHERE id = ? AND audio_retention IS NULL",
        )
        .bind(&mode)
        .bind(retention.stored())
        .bind(stamp(now))
        .bind(retention.due_at(now).map(stamp))
        .bind(state)
        .bind(&audio.id)
        .execute(pool)
        .await?
        .rows_affected()
            == 1;
        if !taken || retention != Retention::AfterSave || state != "present" {
            return Ok(taken);
        }
        // Right after save: only with a saved transcript, and not when speakers were to be found
        let (lines,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM transcripts WHERE meeting_id = ?")
            .bind(&audio.id)
            .fetch_one(pool)
            .await?;
        let keep = if lines == 0 || setting.detect_on_save {
            true
        } else {
            let fresh = Self::audio_of(pool, &audio.id).await?.unwrap_or_else(|| audio.clone());
            matches!(Self::remove_audio(pool, &fresh, roots, now).await?, Removal::Kept(_))
        };
        if keep {
            // Kept means kept: no deadline left for a later sweep
            sqlx::query("UPDATE meetings SET audio_retention = 'keep', audio_expires_at = NULL WHERE id = ?")
                .bind(&audio.id)
                .execute(pool)
                .await?;
        }
        Ok(true)
    }

    /// One sweep. `agreed` are the meetings the person said yes to after an earlier sweep held them
    /// back; anything else that falls due in large numbers is held back again.
    pub async fn retention_sweep(&self, roots: &[PathBuf], now: DateTime<Utc>, agreed: &HashSet<String>) -> Result<SweepReport> {
        let pool = self.writer().await?;
        let mut report = SweepReport::default();
        let seen: Option<(Option<String>,)> = sqlx::query_as("SELECT CAST(latest_clock_seen AS TEXT) FROM retention_state WHERE id = 1")
            .fetch_optional(pool)
            .await?;
        let seen = seen.and_then(|(t,)| t).as_deref().and_then(parse_time);
        if policy::clock_went_back(now, seen) {
            eprintln!("retention: the clock reads earlier than before; nothing deleted");
            report.clock_went_back = true;
            return Ok(report);
        }
        let latest = seen.map_or(now, |s| s.max(now));
        sqlx::query(
            "INSERT INTO retention_state (id, last_sweep_at, latest_clock_seen) VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET last_sweep_at = excluded.last_sweep_at, latest_clock_seen = excluded.latest_clock_seen",
        )
        .bind(stamp(now))
        .bind(stamp(latest))
        .execute(pool)
        .await?;

        let setting = self.retention_setting().await?;

        // Recordings saved but never stamped, once they have been saved a while
        let unstamped: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT id, CAST(created_at AS TEXT), CAST(updated_at AS TEXT) FROM meetings
             WHERE folder_path IS NOT NULL AND folder_path <> '' AND audio_retention IS NULL AND delete_requested_at IS NULL",
        )
        .fetch_all(pool)
        .await?;
        for (id, created, updated) in unstamped {
            let saved = [parse_time(&created), parse_time(&updated)].into_iter().flatten().max();
            if saved.is_some_and(|s| now - s < Duration::minutes(LATE_AFTER_MINUTES)) {
                continue;
            }
            if let Some(audio) = Self::audio_of(pool, &id).await? {
                if Self::stamp_late(pool, &audio, setting, roots, now).await? {
                    report.stamped += 1;
                }
            }
        }

        // Keep means nothing is deleted, whatever older recordings were stamped with
        if setting.retention == Retention::Always {
            return Ok(report);
        }

        let all = Self::all_audio(pool).await?;
        let with_audio = all.iter().filter(|a| a.facts.state == "present").count();
        let (yes, due): (Vec<&Audio>, Vec<&Audio>) = all
            .iter()
            .filter(|a| policy::verdict(&a.facts, now) == Verdict::Due)
            .partition(|a| agreed.contains(&a.id));
        let due = if policy::ask_first(due.len(), with_audio) {
            eprintln!("retention: {} recordings are due at once; waiting for a yes", due.len());
            report.held = due.iter().map(|a| a.id.clone()).collect();
            Vec::new()
        } else {
            due
        };
        for audio in yes.into_iter().chain(due) {
            match Self::remove_audio(pool, audio, roots, now).await? {
                Removal::Done => report.deleted += 1,
                Removal::Waiting => report.waiting += 1,
                Removal::Kept(_) => report.kept_by_rules += 1,
            }
        }
        Ok(report)
    }

    /// Applies a setting to every recording that still has its audio (with `apply` false, only
    /// counts). Audio already deleted is never involved.
    pub async fn retention_apply(&self, retention: Retention, now: DateTime<Utc>, apply: bool) -> Result<ApplyPreview> {
        let pool = if apply { self.writer().await? } else { &self.pool };
        let kept: Vec<Audio> = Self::all_audio(pool)
            .await?
            .into_iter()
            .filter(|a| a.facts.state == "present" && a.facts.finalized_at.is_some())
            .collect();
        let mut preview = ApplyPreview {
            recordings: kept.len(),
            ..Default::default()
        };
        for a in &kept {
            let deadline = a.facts.finalized_at.and_then(|f| retention.due_at(f));
            if deadline.is_some_and(|d| d <= now) {
                preview.due_now += 1;
            }
            if let Some(folder) = a.folder.clone() {
                preview.bytes += on_disk(move || files::audio_bytes(Path::new(&folder)), 0).await;
            }
            if apply {
                sqlx::query("UPDATE meetings SET audio_retention = ?, audio_expires_at = ? WHERE id = ?")
                    .bind(retention.stored())
                    .bind(deadline.map(stamp))
                    .bind(&a.id)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(preview)
    }

    /// After the clock went back, the person confirmed the time: deleting goes on from now
    pub async fn retention_trust_clock(&self, now: DateTime<Utc>) -> Result<()> {
        let pool = self.writer().await?;
        sqlx::query(
            "INSERT INTO retention_state (id, latest_clock_seen) VALUES (1, ?1)
             ON CONFLICT(id) DO UPDATE SET latest_clock_seen = excluded.latest_clock_seen",
        )
        .bind(stamp(now))
        .execute(pool)
        .await?;
        Ok(())
    }

    /// Titles of the given meetings, for asking about them
    pub async fn titles_of(&self, ids: &[String]) -> Result<Vec<(String, String)>> {
        let mut out = Vec::new();
        for id in ids {
            let row: Option<(String,)> = sqlx::query_as("SELECT title FROM meetings WHERE id = ?")
                .bind(id)
                .fetch_optional(&self.pool)
                .await?;
            if let Some((title,)) = row {
                out.push((id.clone(), title));
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(day: u32, hour: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, day, hour, 0, 0).unwrap()
    }

    struct Lib {
        _dir: tempfile::TempDir,
        library: Library,
        roots: Vec<PathBuf>,
    }

    async fn library() -> Lib {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("meeting_minutes.sqlite");
        crate::sample::create(&path).await.unwrap();
        let library = Library::open(&path).await.unwrap();
        let roots = vec![dir.path().join("recordings")];
        std::fs::create_dir_all(&roots[0]).unwrap();
        Lib { _dir: dir, library, roots }
    }

    /// A saved recording at `saved`, unstamped, with audio and `lines` transcript lines
    async fn recording(lib: &Lib, id: &str, saved: DateTime<Utc>, lines: usize) -> PathBuf {
        recording_in(lib, &lib.roots[0].clone(), id, saved, lines).await
    }

    async fn recording_in(lib: &Lib, root: &Path, id: &str, saved: DateTime<Utc>, lines: usize) -> PathBuf {
        let folder = root.join(format!("Rec {id}"));
        std::fs::create_dir_all(&folder).unwrap();
        for f in ["audio.mp4", "metadata.json", "transcripts.json"] {
            std::fs::write(folder.join(f), b"made up").unwrap();
        }
        let pool = lib.library.writer().await.unwrap();
        sqlx::query(
            "INSERT INTO meetings (id, title, created_at, updated_at, folder_path, audio_state) VALUES (?, 'Made up', ?, ?, ?, 'present')",
        )
        .bind(id)
        .bind(stamp(saved))
        .bind(stamp(saved))
        .bind(folder.to_string_lossy().to_string())
        .execute(pool)
        .await
        .unwrap();
        for i in 0..lines {
            sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp) VALUES (?, ?, 'Made-up words', '10:00:00')")
                .bind(format!("{id}-{i}"))
                .bind(id)
                .execute(pool)
                .await
                .unwrap();
        }
        folder
    }

    async fn state(lib: &Lib, id: &str) -> (Option<String>, String) {
        sqlx::query_as("SELECT audio_retention, audio_state FROM meetings WHERE id = ?")
            .bind(id)
            .fetch_one(lib.library.writer().await.unwrap())
            .await
            .unwrap()
    }

    fn none() -> HashSet<String> {
        HashSet::new()
    }

    #[tokio::test]
    async fn the_setting_reads_and_writes_the_earlier_apps_row() {
        let lib = library().await;
        // The sample's schema was made before it had meetings, so the earlier app chose 7 days
        assert_eq!(lib.library.retention_setting().await.unwrap().retention, Retention::Week);
        lib.library.set_retention(Retention::TwoWeeks).await.unwrap();
        let (stored,): (String,) = sqlx::query_as("SELECT default_retention FROM retention_state WHERE id = 1")
            .fetch_one(lib.library.writer().await.unwrap())
            .await
            .unwrap();
        assert_eq!(stored, "d14");
    }

    #[tokio::test]
    async fn keep_deletes_nothing_even_when_older_recordings_are_due() {
        let lib = library().await;
        lib.library.set_retention(Retention::Day).await.unwrap();
        let folder = recording(&lib, "meeting-a", at(1, 9), 2).await;
        lib.library.retention_sweep(&lib.roots, at(1, 10), &none()).await.unwrap();
        assert_eq!(state(&lib, "meeting-a").await, (Some("h24".into()), "present".into()));
        // Switched to Keep before the day was up: the audio stays, now and later
        lib.library.set_retention(Retention::Always).await.unwrap();
        let report = lib.library.retention_sweep(&lib.roots, at(9, 10), &none()).await.unwrap();
        assert_eq!(report.deleted, 0);
        assert!(folder.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn a_day_after_the_stamp_the_audio_goes_and_the_transcript_stays() {
        let lib = library().await;
        lib.library.set_retention(Retention::Day).await.unwrap();
        let folder = recording(&lib, "meeting-a", at(1, 9), 2).await;
        // Saved five minutes ago: not stamped yet (the window gets the first chance)
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(1, 9) + Duration::minutes(5), &none())
            .await
            .unwrap();
        assert_eq!(r.stamped, 0);
        let r = lib.library.retention_sweep(&lib.roots, at(1, 10), &none()).await.unwrap();
        assert_eq!(r.stamped, 1);
        let r = lib.library.retention_sweep(&lib.roots, at(2, 9), &none()).await.unwrap();
        assert_eq!(r.deleted, 0, "a day after 10:00 is not yet at 9:00");
        let r = lib.library.retention_sweep(&lib.roots, at(2, 10), &none()).await.unwrap();
        assert_eq!(r.deleted, 1);
        assert_eq!(state(&lib, "meeting-a").await, (Some("h24".into()), "deleted".into()));
        assert!(!folder.join("audio.mp4").exists());
        assert!(folder.join("transcripts.json").exists() && folder.join("metadata.json").exists());
    }

    #[tokio::test]
    async fn right_after_save_waits_for_a_transcript_and_keeps_audio_without_one() {
        let lib = library().await;
        lib.library.set_retention(Retention::AfterSave).await.unwrap();
        let with_lines = recording(&lib, "meeting-said", at(1, 9), 3).await;
        let empty = recording(&lib, "meeting-empty", at(1, 9), 0).await;
        lib.library.retention_sweep(&lib.roots, at(1, 10), &none()).await.unwrap();
        assert_eq!(state(&lib, "meeting-said").await, (Some("off".into()), "deleted".into()));
        assert!(!with_lines.join("audio.mp4").exists());
        assert_eq!(
            state(&lib, "meeting-empty").await,
            (Some("keep".into()), "present".into()),
            "no transcript: kept for good"
        );
        assert!(empty.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn right_after_save_keeps_audio_when_speakers_were_to_be_found() {
        let lib = library().await;
        lib.library.set_retention(Retention::AfterSave).await.unwrap();
        sqlx::query("UPDATE retention_state SET detect_on_save = 1 WHERE id = 1")
            .execute(lib.library.writer().await.unwrap())
            .await
            .unwrap();
        let folder = recording(&lib, "meeting-a", at(1, 9), 3).await;
        lib.library.retention_sweep(&lib.roots, at(1, 10), &none()).await.unwrap();
        assert_eq!(state(&lib, "meeting-a").await, (Some("keep".into()), "present".into()));
        assert!(folder.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn a_recording_still_going_or_with_unjoined_pieces_is_not_stamped() {
        let lib = library().await;
        lib.library.set_retention(Retention::AfterSave).await.unwrap();
        let live = recording(&lib, "meeting-live", at(1, 9), 3).await;
        let lock = crate::recording::session::lock(&live).unwrap();
        let pieces = recording(&lib, "meeting-pieces", at(1, 9), 3).await;
        std::fs::create_dir_all(pieces.join(CHECKPOINT_DIR)).unwrap();
        std::fs::write(pieces.join(CHECKPOINT_DIR).join("chunk_00000.wav"), b"x").unwrap();
        let r = lib.library.retention_sweep(&lib.roots, at(1, 12), &none()).await.unwrap();
        assert_eq!(r.stamped, 0);
        assert_eq!(state(&lib, "meeting-live").await.0, None);
        assert_eq!(state(&lib, "meeting-pieces").await.0, None);
        assert!(live.join("audio.mp4").exists() && pieces.join("audio.mp4").exists());
        drop(lock);
    }

    #[tokio::test]
    async fn due_audio_outside_the_recordings_folder_or_shared_is_kept() {
        let lib = library().await;
        lib.library.set_retention(Retention::Day).await.unwrap();
        let outside_root = lib._dir.path().join("elsewhere");
        std::fs::create_dir_all(&outside_root).unwrap();
        let outside = recording_in(&lib, &outside_root, "meeting-out", at(1, 9), 1).await;
        let shared = recording(&lib, "meeting-one", at(1, 9), 1).await;
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_path, audio_retention) VALUES ('meeting-two', 'Made up', ?1, ?1, ?2, 'keep')")
            .bind(stamp(at(1, 9)))
            .bind(format!("{}/", shared.to_string_lossy()))
            .execute(lib.library.writer().await.unwrap())
            .await
            .unwrap();
        lib.library.retention_sweep(&lib.roots, at(1, 10), &none()).await.unwrap();
        let r = lib.library.retention_sweep(&lib.roots, at(3, 10), &none()).await.unwrap();
        assert_eq!(r.deleted, 0);
        assert_eq!(r.kept_by_rules, 2);
        assert!(outside.join("audio.mp4").exists() && shared.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn many_due_at_once_wait_for_a_yes_that_covers_exactly_those() {
        let lib = library().await;
        lib.library.set_retention(Retention::Day).await.unwrap();
        let mut folders = Vec::new();
        for i in 0..5 {
            folders.push(recording(&lib, &format!("meeting-{i}"), at(1, 9), 1).await);
        }
        lib.library.retention_sweep(&lib.roots, at(1, 10), &none()).await.unwrap();
        // A sixth, stamped later, is not due yet when the person says yes
        let late = recording(&lib, "meeting-late", at(2, 0), 1).await;
        lib.library.retention_sweep(&lib.roots, at(2, 1), &none()).await.unwrap();
        let r = lib.library.retention_sweep(&lib.roots, at(2, 11), &none()).await.unwrap();
        assert_eq!((r.deleted, r.held.len()), (0, 5));
        assert!(folders.iter().all(|f| f.join("audio.mp4").exists()));
        let agreed: HashSet<String> = r.held.into_iter().collect();
        let r = lib.library.retention_sweep(&lib.roots, at(2, 12), &agreed).await.unwrap();
        assert_eq!(r.deleted, 5);
        assert!(folders.iter().all(|f| !f.join("audio.mp4").exists()));
        assert!(late.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn a_clock_set_back_pauses_until_the_time_is_trusted() {
        let lib = library().await;
        lib.library.set_retention(Retention::Day).await.unwrap();
        let folder = recording(&lib, "meeting-a", at(1, 9), 1).await;
        lib.library.retention_sweep(&lib.roots, at(10, 10), &none()).await.unwrap();
        // Stamped on the 10th; now the clock says the 5th... then the 12th... back again
        let r = lib.library.retention_sweep(&lib.roots, at(5, 10), &none()).await.unwrap();
        assert!(r.clock_went_back);
        assert!(folder.join("audio.mp4").exists());
        lib.library.retention_trust_clock(at(5, 10)).await.unwrap();
        let r = lib.library.retention_sweep(&lib.roots, at(5, 11), &none()).await.unwrap();
        assert!(!r.clock_went_back);
        assert!(folder.join("audio.mp4").exists(), "stamped on the 10th: not due on the 5th");
    }

    #[tokio::test]
    async fn applying_to_existing_recordings_counts_first_and_changes_only_on_yes() {
        let lib = library().await;
        lib.library.set_retention(Retention::Always).await.unwrap();
        let folder = recording(&lib, "meeting-a", at(1, 9), 1).await;
        recording(&lib, "meeting-b", at(5, 9), 1).await;
        lib.library.retention_sweep(&lib.roots, at(6, 10), &none()).await.unwrap();
        assert_eq!(state(&lib, "meeting-a").await, (Some("keep".into()), "present".into()));
        let preview = lib.library.retention_apply(Retention::Day, at(6, 11), false).await.unwrap();
        assert_eq!((preview.recordings, preview.due_now, preview.bytes), (2, 0, 14));
        assert_eq!(
            state(&lib, "meeting-a").await.0.as_deref(),
            Some("keep"),
            "counting changes nothing"
        );
        lib.library.retention_apply(Retention::Day, at(6, 11), true).await.unwrap();
        lib.library.set_retention(Retention::Day).await.unwrap();
        let r = lib.library.retention_sweep(&lib.roots, at(7, 11), &none()).await.unwrap();
        assert_eq!(r.deleted, 2);
        assert!(!folder.join("audio.mp4").exists());
    }
}
