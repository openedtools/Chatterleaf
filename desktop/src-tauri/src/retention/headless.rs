//! The daily audio check while the app is closed (AE6). The earlier app made a Windows Task
//! Scheduler entry ("Quire daily audio check (<account>)") that starts `<install>\quire.exe
//! --retention-sweep` once a day and stops it after 10 minutes. After the switch that program is
//! this app, so the task is kept as it is and this start is honoured: no window, one sweep by the
//! same rules and guards as the open app's, then the program ends, well inside the limit.
//!
//! It never runs beside the app: this app holds the earlier app's lock file while it is open (as
//! the earlier app does), so the sweep does nothing when it cannot take that lock, and nothing
//! while the earlier app runs or cannot be told to be closed. A recording is only ever made by an
//! open app, so none is under way. It never makes, upgrades or creates a library: one that is
//! missing or not at a known version is left alone.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};

use super::sweep::{Guards, SweepReport};
use crate::library::Library;
use crate::{data_dir, earlier_app};

pub const FLAG: &str = "--retention-sweep";
/// Ends the sweep well before the task's 10-minute limit would stop it
const LIMIT: Duration = Duration::from_secs(8 * 60);
/// Beyond the deadline, a call that hangs is given up after this
const LAST_RESORT: Duration = Duration::from_secs(60);
const IDENTIFIER: &str = "com.openedtools.notes";

/// What a closed-app sweep did
#[derive(Debug, PartialEq)]
pub enum Ran {
    Swept(SweepReport),
    /// The app (this one or the earlier one) is open: its own sweep runs there
    AppOpen,
    /// The earlier app runs, or it cannot be told that it does not
    EarlierAppOpen,
    /// No library, or one this app does not open as it is
    NoLibrary,
    Failed,
    TimedOut,
}

/// Runs the sweep and returns true when started with `--retention-sweep`
pub fn run_if_asked() -> bool {
    if !std::env::args().skip(1).any(|a| a == FLAG) {
        return false;
    }
    let development = !cfg!(feature = "shipped");
    let app_data = dirs::data_dir().map(|d| d.join(IDENTIFIER));
    let from_env = std::env::var(data_dir::DATA_DIR_VAR).ok();
    if let Ok(dir) = data_dir::choose(from_env.as_deref(), development, app_data.as_deref()) {
        let deadline = Instant::now() + LIMIT;
        let ran = tauri::async_runtime::block_on(async {
            // The deadline stops the sweep between recordings; this is only the last resort
            tokio::time::timeout(LIMIT + LAST_RESORT, sweep_closed(&dir, development, Utc::now(), earlier_app::EARLIER_APP, Some(deadline)))
                .await
                .unwrap_or(Ran::TimedOut)
        });
        eprintln!("retention: the daily check while closed: {ran:?}");
    }
    true
}

/// One sweep of the library in `dir`, only while no copy of the app has it open. `program` is
/// the earlier app's program name, looked for among the running programs; `deadline` stops the
/// sweep between recordings.
pub async fn sweep_closed(dir: &Path, development: bool, now: DateTime<Utc>, program: &str, deadline: Option<Instant>) -> Ran {
    // Held until the sweep ends, so the app opened meanwhile waits for it
    let Some(_lock) = earlier_app::try_take(dir) else {
        return Ran::AppOpen;
    };
    // Holding the lock, only a running earlier app (or not knowing) stops the sweep
    if earlier_app::presence_holding_lock(program) != earlier_app::Presence::Closed {
        return Ran::EarlierAppOpen;
    }
    let path = dir.join(data_dir::DATABASE_FILE);
    if !path.is_file() {
        return Ran::NoLibrary;
    }
    let Ok(library) = Library::open(&path).await else {
        return Ran::NoLibrary;
    };
    let roots = crate::recording::prefs::sweep_roots(dir, development);
    // The open app's guards (the lock and the earlier-app check stand in for its other two). Speaker
    // detection never runs here, so a recording whose detection on save was cut short by a quit is
    // left unstamped, audio and all, for the open app: it runs detection again there, or keeps the
    // audio and says why. Stamping it here would keep its audio for good without a word.
    let guards = Guards {
        deadline,
        detect_again: true,
        ..Guards::default()
    };
    // Many due at once are held for a yes the next time the app is open, as there
    let result = library.retention_sweep(&roots, now, &HashSet::new(), guards).await;
    library.close().await;
    match result {
        Ok(report) => Ran::Swept(report),
        Err(_) => Ran::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;
    use sqlx::Connection;

    /// No program of this name runs: the earlier app is closed, as the real check sees it
    fn nobody() -> String {
        format!("qnone{}", std::process::id())
    }

    fn at(day: u32, hour: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, day, hour, 0, 0).unwrap()
    }

    fn db(dir: &Path) -> String {
        format!("sqlite://{}", dir.join(data_dir::DATABASE_FILE).display())
    }

    /// A fictional library whose audio is kept a day, with one recording saved at `saved`
    async fn library_with_a_recording(dir: &Path, saved: DateTime<Utc>) -> std::path::PathBuf {
        crate::sample::create(&dir.join(data_dir::DATABASE_FILE)).await.unwrap();
        let library = Library::open(&dir.join(data_dir::DATABASE_FILE)).await.unwrap();
        library.set_retention(crate::retention::policy::Retention::Day).await.unwrap();
        library.close().await;
        let folder = dir.join(crate::recording::prefs::DEFAULT_FOLDER).join("Rec made up");
        std::fs::create_dir_all(&folder).unwrap();
        for f in ["audio.mp4", "metadata.json", "transcripts.json"] {
            std::fs::write(folder.join(f), b"made up").unwrap();
        }
        let mut conn = sqlx::SqliteConnection::connect(&db(dir)).await.unwrap();
        sqlx::query("INSERT INTO meetings (id, title, created_at, updated_at, folder_path, audio_state) VALUES ('meeting-a', 'Made up', ?1, ?1, ?2, 'present')")
            .bind(saved.to_rfc3339())
            .bind(folder.to_string_lossy().into_owned())
            .execute(&mut conn)
            .await
            .unwrap();
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp) VALUES ('a-1', 'meeting-a', 'Made-up words', '10:00:00')")
            .execute(&mut conn)
            .await
            .unwrap();
        conn.close().await.unwrap();
        folder
    }

    async fn audio_state(dir: &Path) -> String {
        let mut conn = sqlx::SqliteConnection::connect(&db(dir)).await.unwrap();
        let state: String = sqlx::query_scalar("SELECT audio_state FROM meetings WHERE id = 'meeting-a'").fetch_one(&mut conn).await.unwrap();
        conn.close().await.unwrap();
        state
    }

    async fn last_sweep(dir: &Path) -> Option<String> {
        let mut conn = sqlx::SqliteConnection::connect(&db(dir)).await.unwrap();
        let seen: Option<String> = sqlx::query_scalar("SELECT CAST(last_sweep_at AS TEXT) FROM retention_state WHERE id = 1")
            .fetch_optional(&mut conn)
            .await
            .unwrap()
            .flatten();
        conn.close().await.unwrap();
        seen
    }

    /// The whole closed-app path, with the real check for the earlier app: the recording is
    /// stamped, and a day later its audio is deleted, the transcript kept
    #[tokio::test]
    async fn a_closed_app_deletes_audio_past_its_time() {
        let dir = tempfile::tempdir().unwrap();
        let folder = library_with_a_recording(dir.path(), at(1, 9)).await;
        let first = sweep_closed(dir.path(), true, at(1, 10), &nobody(), None).await;
        assert!(matches!(first, Ran::Swept(ref r) if r.stamped == 1), "{first:?}");
        assert!(folder.join("audio.mp4").exists());
        let second = sweep_closed(dir.path(), true, at(2, 11), &nobody(), None).await;
        assert!(matches!(second, Ran::Swept(ref r) if r.deleted == 1), "{second:?}");
        assert!(!folder.join("audio.mp4").exists());
        assert!(folder.join("transcripts.json").exists());
        assert_eq!(audio_state(dir.path()).await, "deleted");
        assert!(earlier_app::try_take(dir.path()).is_some(), "the lock was let go");
    }

    /// With the earlier app running (a stand-in program of the name the check looks for),
    /// nothing is deleted or written
    #[cfg(unix)]
    #[tokio::test]
    async fn nothing_is_deleted_while_the_earlier_app_runs() {
        let dir = tempfile::tempdir().unwrap();
        let folder = library_with_a_recording(dir.path(), at(1, 9)).await;
        let bin = tempfile::tempdir().unwrap();
        let name = format!("qearly{}", std::process::id() % 100_000);
        let program = bin.path().join(&name);
        std::os::unix::fs::symlink("/bin/sleep", &program).unwrap();
        let mut earlier = std::process::Command::new(&program).arg("30").spawn().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let ran = sweep_closed(dir.path(), true, at(3, 10), &name, None).await;
        let _ = earlier.kill();
        let _ = earlier.wait();
        assert_eq!(ran, Ran::EarlierAppOpen);
        assert!(folder.join("audio.mp4").exists());
        assert_eq!(last_sweep(dir.path()).await, None, "nothing was written");
    }

    #[tokio::test]
    async fn nothing_is_done_while_an_app_holds_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        let folder = library_with_a_recording(dir.path(), at(1, 9)).await;
        let held = earlier_app::try_take(dir.path()).unwrap();
        assert_eq!(sweep_closed(dir.path(), true, at(3, 10), &nobody(), None).await, Ran::AppOpen);
        drop(held);
        assert!(folder.join("audio.mp4").exists());
        assert_eq!(last_sweep(dir.path()).await, None);
    }

    /// Past the deadline the sweep stops between recordings and closes the library
    #[tokio::test]
    async fn a_sweep_past_its_deadline_stops_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let folder = library_with_a_recording(dir.path(), at(1, 9)).await;
        sweep_closed(dir.path(), true, at(1, 10), &nobody(), None).await;
        let ran = sweep_closed(dir.path(), true, at(2, 11), &nobody(), Some(std::time::Instant::now())).await;
        assert!(matches!(ran, Ran::Swept(ref r) if r.stopped_early && r.deleted == 0), "{ran:?}");
        assert!(folder.join("audio.mp4").exists());
        assert_eq!(audio_state(dir.path()).await, "present");
    }

    async fn audio_state_of(dir: &Path, id: &str) -> (Option<String>, String) {
        let mut conn = sqlx::SqliteConnection::connect(&db(dir)).await.unwrap();
        let row: (Option<String>, String) = sqlx::query_as("SELECT audio_retention, audio_state FROM meetings WHERE id = ?")
            .bind(id)
            .fetch_one(&mut conn)
            .await
            .unwrap();
        conn.close().await.unwrap();
        row
    }

    /// The closed-app sweep uses the open app's detection-aware stamping: a recording whose
    /// detection on save was cut short is left unstamped, audio and all, for the open app (which
    /// runs detection again, or keeps the audio and says why); one detection finished on goes
    #[tokio::test]
    async fn detection_cut_short_is_left_for_the_open_app() {
        let dir = tempfile::tempdir().unwrap();
        let folder = library_with_a_recording(dir.path(), at(1, 9)).await;
        let library = Library::open(&dir.path().join(data_dir::DATABASE_FILE)).await.unwrap();
        library.set_retention(crate::retention::policy::Retention::AfterSave).await.unwrap();
        library.set_detect_on_save(true).await.unwrap();
        library.close().await;
        let ran = sweep_closed(dir.path(), true, at(1, 10), &nobody(), None).await;
        assert!(matches!(ran, Ran::Swept(ref r) if r.stamped == 0 && r.detect_again == ["meeting-a"] && r.detection_kept == 0), "{ran:?}");
        assert_eq!(audio_state_of(dir.path(), "meeting-a").await, (None, "present".into()), "not stamped, not kept for good");
        assert!(folder.join("audio.mp4").exists());
        // Detection finished (the open app labeled the lines): the next closed sweep stamps it and
        // "right after save" deletes the audio
        let mut conn = sqlx::SqliteConnection::connect(&db(dir.path())).await.unwrap();
        sqlx::query("UPDATE transcripts SET speaker = 'S1' WHERE meeting_id = 'meeting-a'").execute(&mut conn).await.unwrap();
        conn.close().await.unwrap();
        let ran = sweep_closed(dir.path(), true, at(1, 11), &nobody(), None).await;
        assert!(matches!(ran, Ran::Swept(ref r) if r.stamped == 1), "{ran:?}");
        assert_eq!(audio_state_of(dir.path(), "meeting-a").await, (Some("off".into()), "deleted".into()));
        assert!(!folder.join("audio.mp4").exists());
        assert!(folder.join("transcripts.json").exists());
    }

    /// More recorded onto a meeting that already had speakers, and the app quit before detection
    /// ran on it: the old labels do not count as detection finished, so the audio stays
    #[tokio::test]
    async fn a_part_added_to_a_meeting_with_speakers_is_left_for_the_open_app() {
        let dir = tempfile::tempdir().unwrap();
        let folder = library_with_a_recording(dir.path(), at(1, 9)).await;
        let library = Library::open(&dir.path().join(data_dir::DATABASE_FILE)).await.unwrap();
        library.set_retention(crate::retention::policy::Retention::AfterSave).await.unwrap();
        library.set_detect_on_save(true).await.unwrap();
        library.close().await;
        let mut conn = sqlx::SqliteConnection::connect(&db(dir.path())).await.unwrap();
        sqlx::query("UPDATE transcripts SET speaker = 'S1' WHERE meeting_id = 'meeting-a'").execute(&mut conn).await.unwrap();
        sqlx::query("UPDATE transcripts SET audio_start_time = 0, audio_end_time = 4 WHERE id = 'a-1'").execute(&mut conn).await.unwrap();
        // A line detection left without a speaker (it has no time in the audio) does not count
        sqlx::query("INSERT INTO transcripts (id, meeting_id, transcript, timestamp) VALUES ('a-0', 'meeting-a', 'Made-up words with no time', '10:00:01')")
            .execute(&mut conn)
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time)
             VALUES ('a-2', 'meeting-a', 'Made-up words, recorded later', '10:30:00', 60, 64)",
        )
        .execute(&mut conn)
        .await
        .unwrap();
        conn.close().await.unwrap();
        let ran = sweep_closed(dir.path(), true, at(1, 11), &nobody(), None).await;
        assert!(matches!(ran, Ran::Swept(ref r) if r.stamped == 0 && r.detect_again == ["meeting-a"]), "{ran:?}");
        assert_eq!(audio_state_of(dir.path(), "meeting-a").await, (None, "present".into()));
        assert!(folder.join("audio.mp4").exists());
        // Detection ran on the new part too: now it is finished, the untimed line notwithstanding
        let mut conn = sqlx::SqliteConnection::connect(&db(dir.path())).await.unwrap();
        sqlx::query("UPDATE transcripts SET speaker = 'S2' WHERE id = 'a-2'").execute(&mut conn).await.unwrap();
        conn.close().await.unwrap();
        let ran = sweep_closed(dir.path(), true, at(1, 12), &nobody(), None).await;
        assert!(matches!(ran, Ran::Swept(ref r) if r.stamped == 1 && r.detect_again.is_empty()), "{ran:?}");
        assert!(!folder.join("audio.mp4").exists());
    }

    #[tokio::test]
    async fn no_library_is_made_or_changed() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(sweep_closed(dir.path(), false, Utc::now(), &nobody(), None).await, Ran::NoLibrary);
        assert!(!dir.path().join(data_dir::DATABASE_FILE).exists());
        std::fs::write(dir.path().join(data_dir::DATABASE_FILE), b"").unwrap();
        assert_eq!(sweep_closed(dir.path(), false, Utc::now(), &nobody(), None).await, Ran::NoLibrary);
        assert_eq!(std::fs::read(dir.path().join(data_dir::DATABASE_FILE)).unwrap(), b"");
    }

    #[test]
    fn the_earlier_apps_task_flag_is_the_one_honoured() {
        // The flag the earlier app's Task Scheduler entry passes
        assert_eq!(FLAG, "--retention-sweep");
    }
}
