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
use std::time::Duration;

use chrono::{DateTime, Utc};

use super::sweep::{Guards, SweepReport};
use crate::library::Library;
use crate::{data_dir, earlier_app};

pub const FLAG: &str = "--retention-sweep";
/// Ends the sweep well before the task's 10-minute limit would stop it
const LIMIT: Duration = Duration::from_secs(8 * 60);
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
        let ran = tauri::async_runtime::block_on(async {
            tokio::time::timeout(LIMIT, sweep_closed(&dir, development, Utc::now(), || earlier_app::presence() == earlier_app::Presence::Closed))
                .await
                .unwrap_or(Ran::TimedOut)
        });
        eprintln!("retention: the daily check while closed: {ran:?}");
    }
    true
}

/// One sweep of the library in `dir`, only while no copy of the app has it open
pub async fn sweep_closed(dir: &Path, development: bool, now: DateTime<Utc>, earlier_app_closed: impl FnOnce() -> bool) -> Ran {
    // Held until the sweep ends, so the app opened meanwhile waits for it
    let Some(_lock) = earlier_app::try_take(dir) else {
        return Ran::AppOpen;
    };
    if !earlier_app_closed() {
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
    // Many due at once are held for a yes the next time the app is open, as there
    let result = library.retention_sweep(&roots, now, &HashSet::new(), Guards::default()).await;
    library.close().await;
    match result {
        Ok(report) => Ran::Swept(report),
        Err(_) => Ran::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn library_in(dir: &Path) {
        crate::upgrade::bring_up_to_date(&dir.join(data_dir::DATABASE_FILE), true, Utc::now(), || Ok(())).await.unwrap();
    }

    async fn last_sweep(dir: &Path) -> Option<String> {
        use sqlx::Connection;
        let mut conn = sqlx::SqliteConnection::connect(&format!("sqlite://{}", dir.join(data_dir::DATABASE_FILE).display())).await.unwrap();
        let seen: Option<String> = sqlx::query_scalar("SELECT CAST(last_sweep_at AS TEXT) FROM retention_state WHERE id = 1")
            .fetch_optional(&mut conn)
            .await
            .unwrap()
            .flatten();
        conn.close().await.unwrap();
        seen
    }

    #[tokio::test]
    async fn a_closed_app_sweeps_once_and_lets_go_of_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        library_in(dir.path()).await;
        assert!(matches!(sweep_closed(dir.path(), true, Utc::now(), || true).await, Ran::Swept(_)));
        assert!(last_sweep(dir.path()).await.is_some(), "the sweep ran and noted its time");
        assert!(earlier_app::try_take(dir.path()).is_some(), "the lock was let go");
    }

    #[tokio::test]
    async fn nothing_is_done_while_an_app_is_open() {
        let dir = tempfile::tempdir().unwrap();
        library_in(dir.path()).await;
        // The open app holds the lock
        let held = earlier_app::try_take(dir.path()).unwrap();
        assert_eq!(sweep_closed(dir.path(), true, Utc::now(), || true).await, Ran::AppOpen);
        drop(held);
        // The earlier app runs (or cannot be told not to)
        assert_eq!(sweep_closed(dir.path(), true, Utc::now(), || false).await, Ran::EarlierAppOpen);
        assert_eq!(last_sweep(dir.path()).await, None, "nothing was written");
    }

    #[tokio::test]
    async fn no_library_is_made_or_changed() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(sweep_closed(dir.path(), false, Utc::now(), || true).await, Ran::NoLibrary);
        assert!(!dir.path().join(data_dir::DATABASE_FILE).exists());
        std::fs::write(dir.path().join(data_dir::DATABASE_FILE), b"").unwrap();
        assert_eq!(sweep_closed(dir.path(), false, Utc::now(), || true).await, Ran::NoLibrary);
        assert_eq!(std::fs::read(dir.path().join(data_dir::DATABASE_FILE)).unwrap(), b"");
    }

    #[test]
    fn the_earlier_apps_task_flag_is_the_one_honoured() {
        // The flag the earlier app's Task Scheduler entry passes (its retention/scheduled.rs)
        assert_eq!(FLAG, "--retention-sweep");
    }
}
