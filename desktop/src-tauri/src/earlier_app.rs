//! Living beside the earlier app, which opens the same library.
//!
//! * Its daily audio check (Windows, `--retention-sweep`) runs only when it can take `app.lock`
//!   in the data folder, which the earlier app holds while it is open. This app holds the same
//!   lock, taken the same way (an exclusive lock on the open file), for as long as it runs, so
//!   that check never sweeps while this app records or sweeps.
//! * Speaker detection and transcribing again happen only inside the earlier app, and it reads the
//!   audio for them without telling anyone; so while it runs, this app deletes no audio at all
//!   (`recover::earlier_app_running` tells).

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// The earlier app's lock file, in the data folder
pub const APP_LOCK_FILE: &str = "app.lock";

static LOCK: Mutex<Option<File>> = Mutex::new(None);
static HELD: AtomicBool = AtomicBool::new(false);

/// Takes the lock if no one holds it
pub fn try_take(dir: &Path) -> Option<File> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(APP_LOCK_FILE))
        .ok()?;
    file.try_lock().ok().map(|_| file)
}

/// Takes the lock now, or as soon as whoever holds it lets go, and keeps it until the app ends
pub fn hold(dir: PathBuf) {
    let _ = std::thread::Builder::new().name("earlier-app-lock".into()).spawn(move || loop {
        if let Some(file) = try_take(&dir) {
            *LOCK.lock().unwrap_or_else(|p| p.into_inner()) = Some(file);
            HELD.store(true, Ordering::SeqCst);
            return;
        }
        std::thread::sleep(Duration::from_secs(5));
    });
}

/// Whether this app holds the lock (false while the earlier app or its check has it)
pub fn held() -> bool {
    HELD.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_is_taken_once_and_free_again_when_let_go() {
        let dir = tempfile::tempdir().unwrap();
        let first = try_take(dir.path()).expect("free at first");
        assert!(try_take(dir.path()).is_none(), "the earlier app's check would find it held");
        drop(first);
        assert!(try_take(dir.path()).is_some());
    }
}
