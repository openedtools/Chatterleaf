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
//! at all is deleted while the setting is Keep, nor while the clock leapt ahead (until the person
//! says the time is right) or the earlier app is open (it may be reading the audio to find
//! speakers or transcribe again); a recording still going, or not yet saved whole, is not
//! stamped; leaving Keep never brings back older deadlines; and what the person says yes to (a
//! batch held back, or applying a setting to the recordings they have) goes to the Bin.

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
/// Why "right after save" kept a recording's audio (the earlier app's words)
pub const EMPTY_KEPT: &str = "The transcript is empty, so the audio was kept.";
pub const DETECTION_KEPT: &str = "Speaker detection did not finish, so the audio was kept.";
pub const UNTRANSCRIBED_KEPT: &str = "Some of this recording is not transcribed yet, so the audio was kept.";
pub const ELSEWHERE_KEPT: &str = "The recording could not be deleted from where it is, so the audio was kept.";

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
    /// Parity: of those, the ones the person had said yes to, by meeting id: the next try puts
    /// them in the Bin too, as promised
    pub bin_again: Vec<String>,
    /// Due, but the folder is shared or not in a recordings folder: kept
    pub kept_by_rules: usize,
    /// Recordings stamped by this sweep
    pub stamped: usize,
    /// Due recordings held back for a yes, by meeting id
    pub held: Vec<String>,
    /// The clock is earlier than one already seen: nothing was done
    pub clock_went_back: bool,
    /// The clock leapt ahead: nothing was done, and no time was saved as seen
    pub clock_jumped: bool,
    /// The earlier app is open: nothing was stamped or deleted
    pub earlier_app_open: bool,
    /// The deadline came: the sweep stopped between recordings, the rest wait for the next one
    pub stopped_early: bool,
    /// AE6 package 5: recordings whose detection on save never finished (the app quit), left
    /// unstamped for detection to run again
    pub detect_again: Vec<String>,
    /// Recordings whose detection on save never finished, stamped with their audio kept
    pub detection_kept: usize,
}

/// What the sweep may do this time, from outside the library
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Guards {
    /// The wall clock moved more than a day further than time really passed, not yet confirmed
    pub clock_jumped: bool,
    /// The earlier app is open, or holds its lock
    pub earlier_app_open: bool,
    /// When to stop, between recordings (the closed-app sweep must end inside its task's limit)
    pub deadline: Option<std::time::Instant>,
    /// AE6 package 5: the speaker model is there, so detection on save cut short can run again
    pub detect_again: bool,
}

/// What applying a setting to the recordings already kept would do
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ApplyPreview {
    /// Recordings that still have their audio and would change
    pub recordings: usize,
    pub bytes: u64,
    /// Of those, already past the new deadline: their audio goes to the Bin at once
    pub due_now: usize,
    /// Those recordings, by (meeting id, title), oldest first
    pub due: Vec<(String, String)>,
    /// Recordings marked to keep their audio (by hand, under the Keep setting, or because their
    /// transcript or speakers were never finished): left as they are unless the person includes them
    pub kept: usize,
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

    /// Saves the setting for recordings made from now on; `detect_on_save` stays as it is. Leaving Keep marks the recordings that
    /// still carry an older deadline as kept, so none falls due by surprise: changing those is
    /// what "apply to the recordings I have" is for, with its count first.
    pub async fn set_retention(&self, retention: Retention) -> Result<()> {
        let before = self.retention_setting().await?.retention;
        if before == Retention::Always && retention != Retention::Always {
            let pool = self.writer().await?;
            sqlx::query(
                "UPDATE meetings SET audio_retention = 'keep', audio_expires_at = NULL
                 WHERE audio_state = 'present' AND audio_retention IS NOT NULL AND audio_retention <> 'keep'
                   AND delete_requested_at IS NULL",
            )
            .execute(pool)
            .await?;
        }
        self.save_retention_setting(retention).await
    }

    /// Saves the setting alone
    pub async fn save_retention_setting(&self, retention: Retention) -> Result<()> {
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
        let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUMNS} FROM meetings WHERE id = ?")))
            .bind(id)
            .fetch_optional(pool)
            .await?;
        Ok(row.map(to_audio))
    }

    async fn all_audio(pool: &SqlitePool) -> Result<Vec<Audio>> {
        let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT {COLUMNS} FROM meetings WHERE delete_requested_at IS NULL")))
            .fetch_all(pool)
            .await?;
        Ok(rows.into_iter().map(to_audio).collect())
    }

    pub(crate) async fn shared(pool: &SqlitePool, id: &str, folder: &str) -> Result<bool> {
        // Another meeting's folder, or a part of another meeting kept in a folder of its own
        let others: Vec<(String,)> = sqlx::query_as(
            "SELECT folder_path FROM meetings WHERE id <> ?1 AND folder_path IS NOT NULL AND folder_path <> ''
             UNION ALL
             SELECT part_folder FROM meeting_parts WHERE meeting_id <> ?1 AND part_folder IS NOT NULL AND part_folder <> ''",
        )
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
    async fn remove_audio(pool: &SqlitePool, audio: &Audio, roots: &[PathBuf], now: DateTime<Utc>, way: files::Way) -> Result<Removal> {
        let Some(folder) = audio.folder.clone() else {
            Self::set_audio_state(pool, &audio.id, "none", None).await?;
            return Ok(Removal::Done);
        };
        let shared = Self::shared(pool, &audio.id, &folder).await?;
        let roots = roots.to_vec();
        let path = PathBuf::from(&folder);
        let done = on_disk(
            move || files::delete_audio(&path, &roots, shared, way),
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
    /// save" deletes its audio once the transcript is there. Returns whether it stamped, and why
    /// the audio was kept.
    async fn stamp_late(
        pool: &SqlitePool,
        audio: &Audio,
        setting: RetentionSetting,
        roots: &[PathBuf],
        now: DateTime<Utc>,
        detection: Option<bool>,
    ) -> Result<(bool, Option<&'static str>)> {
        Self::stamp_one(pool, audio, setting, roots, now, detection).await
    }

    /// AE6 package 5: how detection on save went for a recording the sweep stamps. None when the
    /// setting is off; true when it is not for detection (thoughts, transcript only, another
    /// device), as if the setting were off, or when detected speakers reach its last line; false when
    /// it never finished.
    async fn detection_of(&self, id: &str, setting: RetentionSetting) -> Result<Option<bool>> {
        if !setting.detect_on_save {
            return Ok(None);
        }
        Ok(Some(!self.wants_detection_on_save(id).await? || self.speakers_reach_the_end(id).await?))
    }

    /// True while the audio holds speech not transcribed yet (or its folder cannot be looked at in
    /// time)
    async fn words_wait(audio: &Audio) -> bool {
        let Some(folder) = audio.folder.clone() else { return false };
        on_disk(move || files::untranscribed(Path::new(&folder)), true).await
    }

    /// Stamps one recording. `detection` says how speaker detection on save went: `None` when it
    /// was not asked for (with detection on save on, the audio is then kept, as in the earlier app), true
    /// when it finished (the audio may go), false when it did not (kept, and said why). Returns
    /// whether it stamped, and why the audio was kept when "right after save" kept it.
    async fn stamp_one(
        pool: &SqlitePool,
        audio: &Audio,
        setting: RetentionSetting,
        roots: &[PathBuf],
        now: DateTime<Utc>,
        detection: Option<bool>,
    ) -> Result<(bool, Option<&'static str>)> {
        let Some(folder) = audio.folder.clone() else {
            return Ok((false, None));
        };
        if audio.facts.retention.is_some() {
            return Ok((false, None));
        }
        let parts: Vec<(String,)> = sqlx::query_as(
            "SELECT part_folder FROM meeting_parts WHERE meeting_id = ? AND joined = 0 AND part_folder IS NOT NULL AND part_folder <> ''",
        )
        .bind(&audio.id)
        .fetch_all(pool)
        .await?;
        let part_going = on_disk(
            move || parts.iter().any(|(f,)| crate::recording::continuing::unfinished_part(Path::new(f))),
            true,
        )
        .await;
        if part_going {
            return Ok((false, None));
        }
        let path = PathBuf::from(&folder);
        let (where_, live, pieces, has_audio, mode) = on_disk(
            move || {
                (
                    files::reach(&path),
                    files::still_recording(&path),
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
            return Ok((false, None));
        }
        let mode = if mode.as_deref() == Some("transcript_only") {
            "transcript_only".to_string()
        } else {
            audio.mode.clone()
        };
        // Left unstamped while some of it is not transcribed: the sweep stamps it once it is
        if setting.retention != Retention::Always && mode != "transcript_only" && Self::words_wait(audio).await {
            return Ok((false, (setting.retention == Retention::AfterSave).then_some(UNTRANSCRIBED_KEPT)));
        }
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
            return Ok((taken, None));
        }
        // Right after save: only with a saved transcript, and not when speakers were to be found
        let (lines,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM transcripts WHERE meeting_id = ?")
            .bind(&audio.id)
            .fetch_one(pool)
            .await?;
        let detected = match detection {
            Some(done) => done,
            // Detection on save never ran for it: the audio is kept (the earlier app's rule)
            None => !setting.detect_on_save,
        };
        let kept_because = if lines == 0 {
            Some(EMPTY_KEPT)
        } else if !detected {
            Some(DETECTION_KEPT)
        } else {
            let fresh = Self::audio_of(pool, &audio.id).await?.unwrap_or_else(|| audio.clone());
            match Self::remove_audio(pool, &fresh, roots, now, files::Way::Remove).await? {
                Removal::Kept(_) => Some(ELSEWHERE_KEPT),
                _ => None,
            }
        };
        if kept_because.is_some() {
            // Kept means kept: no deadline left for a later sweep
            sqlx::query("UPDATE meetings SET audio_retention = 'keep', audio_expires_at = NULL WHERE id = ?")
                .bind(&audio.id)
                .execute(pool)
                .await?;
        }
        Ok((true, kept_because))
    }

    /// AE6 package 5: stamps a recording once speaker detection on save is over, as the earlier
    /// app's finalize does. With "right after save", the audio goes only if detection finished;
    /// otherwise it is kept and the reason is returned, to be shown. The sweep's guards hold here
    /// too: while one blocks, nothing is stamped, and a later sweep stamps it.
    pub async fn stamp_after_detection(
        &self,
        meeting_id: &str,
        roots: &[PathBuf],
        now: DateTime<Utc>,
        detected: bool,
        guards: Guards,
    ) -> Result<Option<&'static str>> {
        if guards.clock_jumped || guards.earlier_app_open {
            eprintln!("retention: stamping after detection waits for the next sweep");
            return Ok(None);
        }
        let pool = self.writer().await?;
        if policy::clock_went_back(now, Self::latest_clock_seen(pool).await?) {
            eprintln!("retention: the clock reads earlier than before; stamping after detection waits");
            return Ok(None);
        }
        let Some(audio) = Self::audio_of(pool, meeting_id).await? else {
            return Ok(None);
        };
        let setting = self.retention_setting().await?;
        Ok(Self::stamp_one(pool, &audio, setting, roots, now, Some(detected)).await?.1)
    }

    async fn latest_clock_seen(pool: &SqlitePool) -> Result<Option<DateTime<Utc>>> {
        let seen: Option<(Option<String>,)> = sqlx::query_as("SELECT CAST(latest_clock_seen AS TEXT) FROM retention_state WHERE id = 1")
            .fetch_optional(pool)
            .await?;
        Ok(seen.and_then(|(t,)| t).as_deref().and_then(parse_time))
    }

    /// One sweep. `agreed` are the meetings the person said yes to after an earlier sweep held them
    /// back; anything else that falls due in large numbers is held back again.
    pub async fn retention_sweep(
        &self,
        roots: &[PathBuf],
        now: DateTime<Utc>,
        agreed: &HashSet<String>,
        guards: Guards,
    ) -> Result<SweepReport> {
        let mut report = SweepReport::default();
        if guards.clock_jumped {
            // Not even the time is kept: a time from the future would hold everything back later
            eprintln!("retention: the clock leapt ahead; nothing deleted until the time is confirmed");
            report.clock_jumped = true;
            return Ok(report);
        }
        if guards.earlier_app_open {
            // Nothing written either: the earlier app keeps its own times
            report.earlier_app_open = true;
            return Ok(report);
        }
        let pool = self.writer().await?;
        let seen = Self::latest_clock_seen(pool).await?;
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
            // AE6 package 5: speaker detection on save has not finished with it yet
            if crate::who_spoke::commands::pending(&id) {
                continue;
            }
            let Some(audio) = Self::audio_of(pool, &id).await? else { continue };
            // Not transcribed whole yet: it waits, and its speakers with it
            if setting.retention != Retention::Always && Self::words_wait(&audio).await {
                continue;
            }
            let detection = self.detection_of(&id, setting).await?;
            if detection == Some(false) && guards.detect_again {
                // AE6 package 5: the app quit while detecting; detection runs again first
                report.detect_again.push(id);
                continue;
            }
            let (stamped, kept) = Self::stamp_late(pool, &audio, setting, roots, now, detection).await?;
            if stamped {
                report.stamped += 1;
            }
            if kept == Some(DETECTION_KEPT) {
                report.detection_kept += 1;
            }
        }

        // Keep means nothing is deleted, whatever older recordings were stamped with
        if setting.retention == Retention::Always {
            return Ok(report);
        }

        let all = Self::all_audio(pool).await?;
        let with_audio = all.iter().filter(|a| a.facts.state == "present").count();
        let (yes, past): (Vec<&Audio>, Vec<&Audio>) = all
            .iter()
            .filter(|a| policy::verdict(&a.facts, now) == Verdict::Due)
            .partition(|a| agreed.contains(&a.id));
        // Audio with speech not transcribed yet waits, unless the person said yes to it
        let mut due = Vec::new();
        for a in past {
            if !Self::words_wait(a).await {
                due.push(a);
            }
        }
        let due = if policy::ask_first(due.len(), with_audio) {
            eprintln!("retention: {} recordings are due at once; waiting for a yes", due.len());
            report.held = due.iter().map(|a| a.id.clone()).collect();
            Vec::new()
        } else {
            due
        };
        // What the person said yes to goes to the Bin; the rest, as the earlier app does, for good
        let ways = yes
            .into_iter()
            .map(|a| (a, files::Way::Bin))
            .chain(due.into_iter().map(|a| (a, files::Way::Remove)));
        for (audio, way) in ways {
            if guards.deadline.is_some_and(|d| std::time::Instant::now() >= d) {
                report.stopped_early = true;
                break;
            }
            // Looked at again just before: "Keep this one" may have been pressed, or more recording
            // begun, since the list was read
            let Some(audio) = Self::audio_of(pool, &audio.id).await? else { continue };
            if policy::verdict(&audio.facts, now) != Verdict::Due || self.part_going(&audio.id).await? {
                continue;
            }
            match Self::remove_audio(pool, &audio, roots, now, way).await? {
                Removal::Done => report.deleted += 1,
                Removal::Waiting => {
                    report.waiting += 1;
                    if way == files::Way::Bin {
                        report.bin_again.push(audio.id.clone());
                    }
                }
                Removal::Kept(_) => report.kept_by_rules += 1,
            }
        }
        Ok(report)
    }

    /// Applies a setting to every recording that still has its audio (with `apply` false, only
    /// counts). Recordings marked to keep their audio are left alone unless `include_kept`: the
    /// library cannot tell "Keep this one" from the Keep setting, so the person chooses, seeing
    /// how many. A recording without a transcript is never included: its audio is all there is.
    /// The recordings already past the new deadline are named, oldest first.
    pub async fn retention_apply(&self, retention: Retention, now: DateTime<Utc>, apply: bool, include_kept: bool) -> Result<ApplyPreview> {
        let pool = if apply { self.writer().await? } else { &self.pool };
        let mut present: Vec<Audio> = Self::all_audio(pool)
            .await?
            .into_iter()
            .filter(|a| a.facts.state == "present" && a.facts.finalized_at.is_some())
            .collect();
        present.sort_by_key(|a| a.facts.finalized_at);
        let mut preview = ApplyPreview::default();
        let mut due_ids = Vec::new();
        for a in &present {
            // A recording going, being saved or imported, or a part being added: left alone
            if self.busy_with(a).await? {
                continue;
            }
            // Speech not transcribed yet: only a setting that keeps the audio is applied
            if retention != Retention::Always && Self::words_wait(a).await {
                continue;
            }
            if a.facts.retention == Some(Retention::Always) {
                preview.kept += 1;
                if !include_kept || !Self::has_lines(pool, &a.id).await? {
                    continue;
                }
            }
            preview.recordings += 1;
            let deadline = a.facts.finalized_at.and_then(|f| retention.due_at(f));
            if deadline.is_some_and(|d| d <= now) {
                due_ids.push(a.id.clone());
            }
            if let Some(folder) = a.folder.clone() {
                preview.bytes += on_disk(move || files::audio_bytes(Path::new(&folder)), 0).await;
            }
            if apply {
                sqlx::query("UPDATE meetings SET audio_retention = ?, audio_expires_at = ? WHERE id = ? AND audio_state = 'present'")
                    .bind(retention.stored())
                    .bind(deadline.map(stamp))
                    .bind(&a.id)
                    .execute(pool)
                    .await?;
            }
        }
        preview.due_now = due_ids.len();
        preview.due = self.titles_of(&due_ids).await?;
        Ok(preview)
    }

    /// True while something is still writing a meeting's audio: a recording or a part of it being
    /// recorded or saved (or waiting to be finished), or an import filling its folder
    async fn busy_with(&self, a: &Audio) -> Result<bool> {
        if self.part_going(&a.id).await? {
            return Ok(true);
        }
        let Some(folder) = a.folder.clone() else {
            return Ok(false);
        };
        Ok(on_disk(
            move || {
                let path = Path::new(&folder);
                files::still_recording(path) || has_pieces(path) || path.join(crate::import::IN_PROGRESS).exists()
            },
            true,
        )
        .await)
    }

    async fn has_lines(pool: &SqlitePool, id: &str) -> Result<bool> {
        let (n,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM transcripts WHERE meeting_id = ? AND TRIM(transcript) <> ''")
            .bind(id)
            .fetch_one(pool)
            .await?;
        Ok(n > 0)
    }

    /// Marks recordings to keep their audio (the person's "keep these" to a batch held back)
    pub async fn retention_keep(&self, ids: &[String]) -> Result<()> {
        let pool = self.writer().await?;
        for id in ids {
            sqlx::query("UPDATE meetings SET audio_retention = 'keep', audio_expires_at = NULL WHERE id = ?")
                .bind(id)
                .execute(pool)
                .await?;
        }
        Ok(())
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
        lib.library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(state(&lib, "meeting-a").await, (Some("h24".into()), "present".into()));
        // Switched to Keep before the day was up: the audio stays, now and later
        lib.library.set_retention(Retention::Always).await.unwrap();
        let report = lib
            .library
            .retention_sweep(&lib.roots, at(9, 10), &none(), Guards::default())
            .await
            .unwrap();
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
            .retention_sweep(&lib.roots, at(1, 9) + Duration::minutes(5), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(r.stamped, 0);
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(r.stamped, 1);
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(2, 9), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(r.deleted, 0, "a day after 10:00 is not yet at 9:00");
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(2, 10), &none(), Guards::default())
            .await
            .unwrap();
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
        lib.library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(state(&lib, "meeting-said").await, (Some("off".into()), "deleted".into()));
        assert!(!with_lines.join("audio.mp4").exists());
        assert_eq!(
            state(&lib, "meeting-empty").await,
            (Some("keep".into()), "present".into()),
            "no transcript: kept for good"
        );
        assert!(empty.join("audio.mp4").exists());
    }

    /// Says in the folder that a stretch was not transcribed, or (`left` false) that nothing is
    fn not_transcribed(folder: &Path, left: bool) {
        let losses = if left { r#"{"at":60.0,"seconds":5.0,"kind":"untranscribed"}"# } else { "" };
        let text = format!(
            r#"{{"version":"1.0","meeting_id":null,"meeting_name":"Made up","created_at":"2026-12-01T09:00:00Z","completed_at":null,"duration_seconds":90.0,"devices":{{"microphone":null,"system_audio":null}},"audio_file":"audio.mp4","transcript_file":"transcripts.json","sample_rate":48000,"status":"completed","losses":[{losses}]}}"#
        );
        std::fs::write(folder.join("metadata.json"), text).unwrap();
    }

    #[tokio::test]
    async fn right_after_save_waits_while_speech_is_not_transcribed() {
        let lib = library().await;
        lib.library.set_retention(Retention::AfterSave).await.unwrap();
        let folder = recording(&lib, "meeting-a", at(1, 9), 3).await;
        not_transcribed(&folder, true);
        for day in [1, 20] {
            lib.library
                .retention_sweep(&lib.roots, at(day, 10), &none(), Guards::default())
                .await
                .unwrap();
            assert!(folder.join("audio.mp4").exists(), "day {day}");
        }
        // Transcribed since: the person's setting counts again
        not_transcribed(&folder, false);
        lib.library
            .retention_sweep(&lib.roots, at(21, 10), &none(), Guards::default())
            .await
            .unwrap();
        assert!(!folder.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn a_deadline_already_set_waits_while_speech_is_not_transcribed() {
        let lib = library().await;
        lib.library.set_retention(Retention::Day).await.unwrap();
        let mut folders = Vec::new();
        for i in 0..5 {
            folders.push(recording(&lib, &format!("meeting-{i}"), at(1, 9), 2).await);
        }
        // Stamped with a deadline, as version 0.15.0 did
        lib.library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(state(&lib, "meeting-0").await.0.as_deref(), Some("h24"));
        folders.iter().for_each(|f| not_transcribed(f, true));
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(5, 10), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!((r.deleted, r.held.len()), (0, 0), "nothing deleted, and nobody asked about them");
        assert!(folders.iter().all(|f| f.join("audio.mp4").exists()));
        // Applying a setting to every recording leaves them alone too
        let p = lib.library.retention_apply(Retention::Day, at(5, 10), false, false).await.unwrap();
        assert_eq!(p.due_now, 0);
        // What the person deletes by hand goes
        lib.library.meeting_delete_audio("meeting-0", &lib.roots).await.unwrap();
        assert!(!folders[0].join("audio.mp4").exists());
        not_transcribed(&folders[1], false);
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(5, 11), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(r.deleted, 1);
        assert!(!folders[1].join("audio.mp4").exists());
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
        lib.library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(state(&lib, "meeting-a").await, (Some("keep".into()), "present".into()));
        assert!(folder.join("audio.mp4").exists());
    }

    // ===== AE6 package 5: right after save waits for speaker detection on save =====

    /// What a finished detection leaves: lines labeled with speakers
    async fn detected(lib: &Lib, id: &str) {
        sqlx::query("UPDATE transcripts SET speaker = 'S1' WHERE meeting_id = ?")
            .bind(id)
            .execute(lib.library.writer().await.unwrap())
            .await
            .unwrap();
    }

    async fn off_with_detection(lib: &Lib) {
        lib.library.set_retention(Retention::AfterSave).await.unwrap();
        lib.library.set_detect_on_save(true).await.unwrap();
    }

    #[tokio::test]
    async fn once_detection_on_save_finishes_right_after_save_deletes_the_audio() {
        let lib = library().await;
        off_with_detection(&lib).await;
        let folder = recording(&lib, "meeting-a", at(1, 9), 3).await;
        let kept = lib
            .library
            .stamp_after_detection("meeting-a", &lib.roots, at(1, 9), true, Guards::default())
            .await
            .unwrap();
        assert_eq!(kept, None);
        assert_eq!(state(&lib, "meeting-a").await, (Some("off".into()), "deleted".into()));
        assert!(!folder.join("audio.mp4").exists());
        assert!(folder.join("transcripts.json").exists());
    }

    #[tokio::test]
    async fn detection_on_save_that_did_not_finish_keeps_the_audio_and_says_why() {
        let lib = library().await;
        off_with_detection(&lib).await;
        let folder = recording(&lib, "meeting-a", at(1, 9), 3).await;
        let kept = lib
            .library
            .stamp_after_detection("meeting-a", &lib.roots, at(1, 9), false, Guards::default())
            .await
            .unwrap();
        assert_eq!(kept, Some(DETECTION_KEPT));
        assert_eq!(state(&lib, "meeting-a").await, (Some("keep".into()), "present".into()));
        assert!(folder.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn after_detection_nothing_is_deleted_past_a_guard_and_the_next_sweep_deletes_it() {
        for guards in [
            Guards {
                earlier_app_open: true,
                ..Guards::default()
            },
            Guards {
                clock_jumped: true,
                ..Guards::default()
            },
        ] {
            let lib = library().await;
            off_with_detection(&lib).await;
            let folder = recording(&lib, "meeting-a", at(1, 9), 3).await;
            detected(&lib, "meeting-a").await;
            let kept = lib
                .library
                .stamp_after_detection("meeting-a", &lib.roots, at(1, 9), true, guards)
                .await
                .unwrap();
            assert_eq!(kept, None, "not kept for good: {guards:?}");
            assert_eq!(state(&lib, "meeting-a").await, (None, "present".into()), "{guards:?}");
            assert!(folder.join("audio.mp4").exists());
            lib.library
                .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
                .await
                .unwrap();
            assert_eq!(state(&lib, "meeting-a").await, (Some("off".into()), "deleted".into()), "{guards:?}");
        }
    }

    #[tokio::test]
    async fn after_detection_a_clock_set_back_deletes_nothing() {
        let lib = library().await;
        off_with_detection(&lib).await;
        lib.library
            .retention_sweep(&lib.roots, at(5, 9), &none(), Guards::default())
            .await
            .unwrap();
        // The clock now reads days earlier than a time already seen
        let folder_b = recording(&lib, "meeting-b", at(1, 9), 3).await;
        lib.library
            .stamp_after_detection("meeting-b", &lib.roots, at(1, 9), true, Guards::default())
            .await
            .unwrap();
        assert_eq!(state(&lib, "meeting-b").await, (None, "present".into()));
        assert!(folder_b.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn thoughts_get_no_detection_so_right_after_save_deletes_their_audio() {
        let lib = library().await;
        off_with_detection(&lib).await;
        let folder = recording(&lib, "meeting-thoughts", at(1, 9), 2).await;
        sqlx::query("UPDATE meetings SET kind = 'thoughts' WHERE id = 'meeting-thoughts'")
            .execute(lib.library.writer().await.unwrap())
            .await
            .unwrap();
        lib.library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(state(&lib, "meeting-thoughts").await, (Some("off".into()), "deleted".into()));
        assert!(!folder.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn detection_cut_short_by_a_quit_runs_again_or_says_why_the_audio_was_kept() {
        let lib = library().await;
        off_with_detection(&lib).await;
        // Saved long ago and never stamped: the app quit while detecting
        recording(&lib, "meeting-old", at(1, 9), 3).await;
        // With the model there, the sweep leaves it for detection to run again
        let again = Guards {
            detect_again: true,
            ..Guards::default()
        };
        let report = lib.library.retention_sweep(&lib.roots, at(1, 10), &none(), again).await.unwrap();
        assert_eq!(report.detect_again, ["meeting-old"]);
        assert_eq!(report.detection_kept, 0);
        assert_eq!(state(&lib, "meeting-old").await, (None, "present".into()));
        // Without it, the audio is kept and the sweep says why
        let report = lib
            .library
            .retention_sweep(&lib.roots, at(1, 11), &none(), Guards::default())
            .await
            .unwrap();
        assert!(report.detect_again.is_empty());
        assert_eq!(report.detection_kept, 1);
        assert_eq!(state(&lib, "meeting-old").await, (Some("keep".into()), "present".into()));
    }

    #[tokio::test]
    async fn detection_that_finished_before_a_quit_is_not_run_again() {
        let lib = library().await;
        off_with_detection(&lib).await;
        recording(&lib, "meeting-old", at(1, 9), 3).await;
        detected(&lib, "meeting-old").await;
        let again = Guards {
            detect_again: true,
            ..Guards::default()
        };
        let report = lib.library.retention_sweep(&lib.roots, at(1, 10), &none(), again).await.unwrap();
        assert!(report.detect_again.is_empty());
        assert_eq!(state(&lib, "meeting-old").await, (Some("off".into()), "deleted".into()));
    }

    #[tokio::test]
    async fn the_sweep_leaves_a_recording_alone_while_its_detection_is_pending() {
        let lib = library().await;
        off_with_detection(&lib).await;
        let folder = recording(&lib, "meeting-pending", at(1, 9), 3).await;
        let waiting = crate::who_spoke::commands::Pending::start("meeting-pending");
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(r.stamped, 0);
        assert_eq!(
            state(&lib, "meeting-pending").await,
            (None, "present".into()),
            "not stamped keep while waiting"
        );
        drop(waiting);
        // Done (true): the audio goes
        lib.library
            .stamp_after_detection("meeting-pending", &lib.roots, at(1, 10), true, Guards::default())
            .await
            .unwrap();
        assert_eq!(state(&lib, "meeting-pending").await, (Some("off".into()), "deleted".into()));
        assert!(!folder.join("audio.mp4").exists());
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
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(1, 12), &none(), Guards::default())
            .await
            .unwrap();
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
        lib.library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(3, 10), &none(), Guards::default())
            .await
            .unwrap();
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
        lib.library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        // A sixth, stamped later, is not due yet when the person says yes
        let late = recording(&lib, "meeting-late", at(2, 0), 1).await;
        lib.library
            .retention_sweep(&lib.roots, at(2, 1), &none(), Guards::default())
            .await
            .unwrap();
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(2, 11), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!((r.deleted, r.held.len()), (0, 5));
        assert!(folders.iter().all(|f| f.join("audio.mp4").exists()));
        let agreed: HashSet<String> = r.held.into_iter().collect();
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(2, 12), &agreed, Guards::default())
            .await
            .unwrap();
        assert_eq!(r.deleted, 5);
        assert!(folders.iter().all(|f| !f.join("audio.mp4").exists()));
        assert!(late.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn a_clock_set_back_pauses_until_the_time_is_trusted() {
        let lib = library().await;
        lib.library.set_retention(Retention::Day).await.unwrap();
        let folder = recording(&lib, "meeting-a", at(1, 9), 1).await;
        lib.library
            .retention_sweep(&lib.roots, at(10, 10), &none(), Guards::default())
            .await
            .unwrap();
        // Stamped on the 10th; now the clock says the 5th... then the 12th... back again
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(5, 10), &none(), Guards::default())
            .await
            .unwrap();
        assert!(r.clock_went_back);
        assert!(folder.join("audio.mp4").exists());
        lib.library.retention_trust_clock(at(5, 10)).await.unwrap();
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(5, 11), &none(), Guards::default())
            .await
            .unwrap();
        assert!(!r.clock_went_back);
        assert!(folder.join("audio.mp4").exists(), "stamped on the 10th: not due on the 5th");
    }

    #[tokio::test]
    async fn applying_to_existing_recordings_counts_first_and_changes_only_on_yes() {
        let lib = library().await;
        lib.library.set_retention(Retention::Always).await.unwrap();
        let folder = recording(&lib, "meeting-a", at(1, 9), 1).await;
        recording(&lib, "meeting-b", at(5, 9), 1).await;
        lib.library
            .retention_sweep(&lib.roots, at(6, 10), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(state(&lib, "meeting-a").await, (Some("keep".into()), "present".into()));
        // Made under Keep, so marked to keep: left alone unless the person includes them
        let preview = lib.library.retention_apply(Retention::Day, at(6, 11), false, false).await.unwrap();
        assert_eq!((preview.recordings, preview.kept), (0, 2));
        let preview = lib.library.retention_apply(Retention::Day, at(6, 11), false, true).await.unwrap();
        assert_eq!((preview.recordings, preview.due_now, preview.bytes), (2, 0, 14));
        assert_eq!(
            state(&lib, "meeting-a").await.0.as_deref(),
            Some("keep"),
            "counting changes nothing"
        );
        lib.library.retention_apply(Retention::Day, at(6, 11), true, true).await.unwrap();
        lib.library.save_retention_setting(Retention::Day).await.unwrap();
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(7, 11), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(r.deleted, 2);
        assert!(!folder.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn apply_leaves_kept_and_transcriptless_recordings_and_names_those_due_at_once() {
        let lib = library().await;
        lib.library.set_retention(Retention::Month).await.unwrap();
        recording(&lib, "meeting-old", at(1, 9), 1).await;
        recording(&lib, "meeting-new", at(8, 9), 1).await;
        recording(&lib, "meeting-kept", at(1, 9), 1).await;
        recording(&lib, "meeting-silent", at(1, 9), 0).await;
        lib.library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        lib.library
            .retention_sweep(&lib.roots, at(8, 10), &none(), Guards::default())
            .await
            .unwrap();
        lib.library.retention_keep(&["meeting-kept".to_string()]).await.unwrap();
        sqlx::query("UPDATE meetings SET audio_retention = 'keep', audio_expires_at = NULL WHERE id = 'meeting-silent'")
            .execute(lib.library.writer().await.unwrap())
            .await
            .unwrap();
        let p = lib.library.retention_apply(Retention::Week, at(9, 12), false, false).await.unwrap();
        assert_eq!((p.recordings, p.kept, p.due_now), (2, 2, 1));
        assert_eq!(p.due, vec![("meeting-old".to_string(), "Made up".to_string())]);
        lib.library.retention_apply(Retention::Week, at(9, 12), true, false).await.unwrap();
        assert_eq!(state(&lib, "meeting-kept").await.0.as_deref(), Some("keep"));
        // Even when the person includes kept ones, a recording with no transcript keeps its audio
        let p = lib.library.retention_apply(Retention::Week, at(9, 12), false, true).await.unwrap();
        assert_eq!((p.recordings, p.due_now), (3, 2));
        assert!(!p.due.iter().any(|(id, _)| id == "meeting-silent"));
    }

    #[tokio::test]
    async fn apply_leaves_meetings_still_being_recorded_or_added_to() {
        let lib = library().await;
        lib.library.set_retention(Retention::Month).await.unwrap();
        recording(&lib, "meeting-done", at(1, 9), 1).await;
        recording(&lib, "meeting-more", at(1, 9), 1).await;
        let saving = recording(&lib, "meeting-saving", at(1, 9), 1).await;
        lib.library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        // A part being added, its folder not done yet
        let part = lib.roots[0].join("Rec meeting-more (part 2)");
        std::fs::create_dir_all(&part).unwrap();
        sqlx::query(
            "INSERT INTO meeting_parts (meeting_id, part, offset_s, started_at, joined, silence_before, part_folder)
             VALUES ('meeting-more', 2, 60.0, '2026-12-09T10:00:00Z', 0, 0, ?)",
        )
        .bind(part.to_string_lossy().to_string())
        .execute(lib.library.writer().await.unwrap())
        .await
        .unwrap();
        // A recording still being saved
        std::fs::write(saving.join(crate::recording::session::LOCK_FILE), b"").unwrap();
        let p = lib.library.retention_apply(Retention::Day, at(9, 12), false, false).await.unwrap();
        assert_eq!((p.recordings, p.due_now), (1, 1));
        assert_eq!(p.due, vec![("meeting-done".to_string(), "Made up".to_string())]);
        lib.library.retention_apply(Retention::Day, at(9, 12), true, false).await.unwrap();
        assert_eq!(state(&lib, "meeting-more").await.0.as_deref(), Some("d30"), "left as it was");
    }

    #[tokio::test]
    async fn leaving_keep_brings_back_no_old_deadline() {
        let lib = library().await;
        lib.library.set_retention(Retention::Day).await.unwrap();
        let folder = recording(&lib, "meeting-a", at(1, 9), 1).await;
        lib.library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(state(&lib, "meeting-a").await.0.as_deref(), Some("h24"));
        // Keep for a while, then back to a day: the old deadline must not come back
        lib.library.set_retention(Retention::Always).await.unwrap();
        lib.library.set_retention(Retention::Day).await.unwrap();
        assert_eq!(state(&lib, "meeting-a").await.0.as_deref(), Some("keep"));
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(9, 10), &none(), Guards::default())
            .await
            .unwrap();
        assert_eq!(r.deleted, 0);
        assert!(folder.join("audio.mp4").exists());
        // A recording made after applies the new setting
        let new = recording(&lib, "meeting-b", at(9, 10), 1).await;
        lib.library
            .retention_sweep(&lib.roots, at(9, 11), &none(), Guards::default())
            .await
            .unwrap();
        lib.library
            .retention_sweep(&lib.roots, at(10, 12), &none(), Guards::default())
            .await
            .unwrap();
        assert!(!new.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn nothing_is_touched_while_the_earlier_app_is_open_or_the_clock_leapt() {
        let lib = library().await;
        lib.library.set_retention(Retention::Day).await.unwrap();
        let folder = recording(&lib, "meeting-a", at(1, 9), 1).await;
        lib.library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        let open = Guards {
            earlier_app_open: true,
            ..Default::default()
        };
        let r = lib.library.retention_sweep(&lib.roots, at(3, 10), &none(), open).await.unwrap();
        assert!(r.earlier_app_open && r.deleted == 0);
        assert!(folder.join("audio.mp4").exists());
        let leapt = Guards {
            clock_jumped: true,
            ..Default::default()
        };
        let r = lib.library.retention_sweep(&lib.roots, at(28, 10), &none(), leapt).await.unwrap();
        assert!(r.clock_jumped && r.deleted == 0);
        let (seen,): (Option<String>,) = sqlx::query_as("SELECT CAST(latest_clock_seen AS TEXT) FROM retention_state WHERE id = 1")
            .fetch_one(lib.library.writer().await.unwrap())
            .await
            .unwrap();
        assert!(
            !seen.unwrap_or_default().starts_with("2026-12-28"),
            "a leapt time is never kept as seen"
        );
        assert!(folder.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn a_yes_to_a_held_batch_sends_the_audio_to_the_bin() {
        let lib = library().await;
        lib.library.set_retention(Retention::Day).await.unwrap();
        let folder = recording(&lib, "meeting-bin", at(1, 9), 1).await;
        std::fs::write(folder.join("audio.mp4"), b"bin me, meeting-bin").unwrap();
        lib.library
            .retention_sweep(&lib.roots, at(1, 10), &none(), Guards::default())
            .await
            .unwrap();
        let agreed: HashSet<String> = ["meeting-bin".to_string()].into();
        let r = lib
            .library
            .retention_sweep(&lib.roots, at(3, 10), &agreed, Guards::default())
            .await
            .unwrap();
        assert_eq!(r.deleted, 1);
        let in_bin = std::fs::read_dir(files::test_bin())
            .unwrap()
            .flatten()
            .any(|d| std::fs::read(d.path().join("audio.mp4")).is_ok_and(|b| b == b"bin me, meeting-bin"));
        assert!(in_bin);
    }

    // Parity: a deletion that fails is tried again, and what Settings lists about storage

    #[cfg(unix)]
    fn lock(folder: &Path, locked: bool) {
        use std::os::unix::fs::PermissionsExt;
        // Nothing can be taken out of a folder that cannot be written
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(if locked { 0o500 } else { 0o700 })).unwrap();
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_deletion_that_fails_is_pending_and_tried_again_by_the_next_sweep() {
        let lib = library().await;
        lib.library.set_retention(Retention::Day).await.unwrap();
        let folder = recording(&lib, "meeting-a", at(1, 9), 2).await;
        let sweep = |when| lib.library.retention_sweep(&lib.roots, when, &NONE, Guards::default());
        sweep(at(1, 10)).await.unwrap();
        lock(&folder, true);
        let first = sweep(at(2, 11)).await.unwrap();
        assert_eq!((first.deleted, first.waiting), (0, 1));
        assert!(first.bin_again.is_empty(), "nobody was asked about this one");
        assert_eq!(state(&lib, "meeting-a").await, (Some("h24".into()), "present".into()), "not said to be gone");
        let lists = lib.library.storage_lists(&lib.roots, at(2, 11)).await.unwrap();
        assert_eq!(lists.pending.iter().map(|k| k.id.as_str()).collect::<Vec<_>>(), ["meeting-a"]);
        lock(&folder, false);
        let second = sweep(at(2, 12)).await.unwrap();
        assert_eq!((second.deleted, second.waiting), (1, 0));
        assert!(!folder.join("audio.mp4").exists());
        assert!(folder.join("transcripts.json").exists());
        assert!(lib.library.storage_lists(&lib.roots, at(2, 12)).await.unwrap().pending.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_failed_move_to_the_bin_is_named_so_the_next_try_is_the_bin_too() {
        let lib = library().await;
        lib.library.set_retention(Retention::Day).await.unwrap();
        let folder = recording(&lib, "meeting-a", at(1, 9), 2).await;
        let yes = HashSet::from(["meeting-a".to_string()]);
        lib.library.retention_sweep(&lib.roots, at(1, 10), &NONE, Guards::default()).await.unwrap();
        lock(&folder, true);
        let r = lib.library.retention_sweep(&lib.roots, at(2, 11), &yes, Guards::default()).await.unwrap();
        lock(&folder, false);
        assert_eq!(r.bin_again, ["meeting-a"]);
        // Switched to Keep meanwhile: a yes given before deletes nothing now
        lib.library.set_retention(Retention::Always).await.unwrap();
        let r = lib.library.retention_sweep(&lib.roots, at(2, 12), &yes, Guards::default()).await.unwrap();
        assert_eq!(r.deleted, 0);
        assert!(folder.join("audio.mp4").exists());
    }

    static NONE: std::sync::LazyLock<HashSet<String>> = std::sync::LazyLock::new(HashSet::new);

    #[tokio::test]
    async fn storage_lists_only_look_and_say_why_audio_stays() {
        let lib = library().await;
        lib.library.set_retention(Retention::Day).await.unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let moved = recording_in(&lib, elsewhere.path(), "meeting-moved", at(1, 9), 2).await;
        let plain = recording(&lib, "meeting-plain", at(1, 9), 2).await;
        lib.library.retention_sweep(&lib.roots, at(1, 10), &NONE, Guards::default()).await.unwrap();
        // A recording folder with no meeting, one still recording, and a folder of something else
        let lost = lib.roots[0].join("Seed swap 2026-11-02");
        std::fs::create_dir(&lost).unwrap();
        std::fs::write(lost.join("metadata.json"), b"{}").unwrap();
        std::fs::write(lost.join("audio.mp4"), b"12345").unwrap();
        let going = lib.roots[0].join("Going");
        std::fs::create_dir(&going).unwrap();
        std::fs::write(going.join("metadata.json"), b"{}").unwrap();
        std::fs::write(going.join(crate::recording::session::LOCK_FILE), b"").unwrap();
        std::fs::create_dir(lib.roots[0].join("Holiday photos")).unwrap();

        let early = lib.library.storage_lists(&lib.roots, at(1, 11)).await.unwrap();
        assert!(early.pending.is_empty() && early.kept_by_rules.is_empty(), "nothing is due yet");
        let lists = lib.library.storage_lists(&lib.roots, at(3, 9)).await.unwrap();
        assert_eq!(lists.unmanaged, [crate::retention::lists::Unmanaged { name: "Seed swap 2026-11-02".into(), bytes: 5 }]);
        assert_eq!(lists.kept_by_rules.len(), 1);
        assert_eq!(lists.kept_by_rules[0].id, "meeting-moved");
        assert!(lists.kept_by_rules[0].why.contains("not in the recordings folder"));
        assert_eq!(lists.pending[0].id, "meeting-plain");
        assert!(lists.past_but_kept.is_empty());
        // The setting becomes Keep without the recordings being changed
        lib.library.save_retention_setting(Retention::Always).await.unwrap();
        let lists = lib.library.storage_lists(&lib.roots, at(3, 9)).await.unwrap();
        assert_eq!(lists.past_but_kept.len(), 2);
        assert!(lists.pending.is_empty() && lists.kept_by_rules.is_empty());
        for folder in [&moved, &plain, &lost, &going] {
            assert!(folder.join("metadata.json").exists(), "only looked at");
        }
        assert!(moved.join("audio.mp4").exists() && plain.join("audio.mp4").exists() && lost.join("audio.mp4").exists());
        // The sweep itself never touches a folder without a meeting
        lib.library.save_retention_setting(Retention::Day).await.unwrap();
        lib.library.retention_sweep(&lib.roots, at(3, 9), &NONE, Guards::default()).await.unwrap();
        assert!(lost.join("audio.mp4").exists());
    }
}
