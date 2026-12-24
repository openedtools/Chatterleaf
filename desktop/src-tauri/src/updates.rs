//! Updates (plan AE6), from the earlier app's channel and signed with its key (tauri.conf.json), so
//! installed copies of either app take the same releases.
//!
//! * Nothing is asked of the release address until the person presses "Check for updates", or,
//!   once a day at most, when they turned the daily check on (off by default; the window keeps
//!   that choice and when it last checked, under the earlier app's keys).
//! * Nothing is downloaded or installed without a click on "Install and restart". Installing is
//!   refused while a recording starts, runs or is being saved, or an import runs, both before the
//!   download and again after it (a recording can start from the tray meanwhile); a refused
//!   download is kept for the next try. From then until the app has restarted, new recordings and
//!   imports are refused (`installing`). The update's signature is checked by the updater before
//!   anything is installed.
//! * On a Mac the new app replaces this one and it restarts; on Windows the installer takes over
//!   (passive mode) and ends the app at once. Neither waits for the window, so notes not saved yet
//!   are saved first, and nothing is installed when they cannot be.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The words for an install refused because something is running that a restart would cut short
pub const BUSY: &str = "Finish the recording first. Installing restarts Chatterleaf.";
pub const IMPORT_BUSY: &str = "Wait for the import to finish. Installing restarts Chatterleaf.";

const INSTALLING_ALREADY: &str = "The update is being installed already.";
const NOTES_UNSAVED: &str =
    "Your notes could not be saved yet, so nothing was installed. Look at My notes in the open meeting, then press Install and restart again.";
/// The longest an install waits for the notes, as a quit does
const NOTES_WAIT: Duration = Duration::from_secs(3);

/// What a check found, kept until it is installed or a later check replaces it
#[derive(Default)]
pub struct Updates {
    found: Mutex<Option<Update>>,
    /// A downloaded update's version and bytes, kept when the install was refused after it
    downloaded: Mutex<Option<(String, Vec<u8>)>>,
}

/// The answer to "Check for updates"
#[derive(Serialize)]
pub struct UpdateCheck {
    pub current: String,
    /// The newer version, when there is one
    pub available: Option<String>,
    pub notes: Option<String>,
}

/// What would stop an install now, in words; None when nothing does
pub fn blocked(recording: bool, importing: bool) -> Option<&'static str> {
    if recording {
        Some(BUSY)
    } else if importing {
        Some(IMPORT_BUSY)
    } else {
        None
    }
}

/// An update is being put in place, or is in place and the app is about to restart
static INSTALLING: AtomicBool = AtomicBool::new(false);

/// True while an update is being put in place
pub fn installing() -> bool {
    INSTALLING.load(Ordering::SeqCst)
}

/// Holds the mark that an update installs, and takes it away when the install does not happen
struct Marked(&'static AtomicBool);

impl Marked {
    /// None when it is marked already
    fn new(mark: &'static AtomicBool) -> Option<Marked> {
        mark.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
            // Made only then: one made and thrown away would take the mark away
            .then(|| Marked(mark))
    }
}

impl Drop for Marked {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Asks the window to save its notes and waits until none are unsaved; false when `wait` ran out
async fn notes_saved(ask: impl Fn(), unsaved: impl Fn() -> bool, wait: Duration) -> bool {
    if !unsaved() {
        return true;
    }
    ask();
    let until = std::time::Instant::now() + wait;
    while unsaved() {
        if std::time::Instant::now() >= until {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    true
}

async fn save_notes(app: &tauri::AppHandle) -> bool {
    let ask = || drop(app.emit(crate::notes::FLUSH_EVENT, ()));
    notes_saved(ask, crate::notes::unsaved, NOTES_WAIT).await
}

fn blocked_now(app: &tauri::AppHandle) -> Option<&'static str> {
    let recording = app
        .try_state::<std::sync::Arc<crate::recording::commands::Recorder>>()
        .is_some_and(|r| r.is_recording());
    blocked(recording, crate::import::commands::busy())
}

/// Bytes kept from an earlier download, only for the same version
fn kept_bytes(kept: &Mutex<Option<(String, Vec<u8>)>>, version: &str) -> Option<Vec<u8>> {
    let mut kept = kept.lock().unwrap_or_else(|p| p.into_inner());
    match kept.as_ref() {
        Some((v, _)) if v == version => kept.take().map(|(_, b)| b),
        _ => {
            *kept = None;
            None
        }
    }
}

/// Asks the release address whether a newer version is out, and keeps what it found
pub async fn check(app: &tauri::AppHandle) -> Result<UpdateCheck, String> {
    let current = app.package_info().version.to_string();
    let updater = app.updater().map_err(|e| {
        eprintln!("updates: the updater is not set up: {e}");
        "Updates could not be checked.".to_string()
    })?;
    // net: "Check for updates" in Settings, About, or the daily check the person turned on (one small file)
    let found = updater.check().await.map_err(|e| {
        eprintln!("updates: the check failed: {e}");
        "Updates could not be checked. Check the internet connection and try again.".to_string()
    })?;
    let answer = UpdateCheck {
        current,
        available: found.as_ref().map(|u| u.version.clone()),
        notes: found.as_ref().and_then(|u| u.body.clone()),
    };
    if let Some(state) = app.try_state::<Updates>() {
        *state.found.lock().unwrap_or_else(|p| p.into_inner()) = found;
    }
    Ok(answer)
}

/// "Install and restart": downloads the update found by the last check (checking again when there
/// is none), installs it and restarts. Refused while recording or importing.
#[tauri::command]
pub async fn update_install(app: tauri::AppHandle, state: tauri::State<'_, Updates>) -> Result<(), String> {
    if let Some(why) = blocked_now(&app) {
        return Err(why.into());
    }
    let mut update = state.found.lock().unwrap_or_else(|p| p.into_inner()).clone();
    if update.is_none() {
        check(&app).await?;
        update = state.found.lock().unwrap_or_else(|p| p.into_inner()).clone();
    }
    let Some(update) = update else {
        return Err("There is no newer version to install.".into());
    };
    let bytes = match kept_bytes(&state.downloaded, &update.version) {
        Some(bytes) => bytes,
        // net: "Install and restart", pressed by the person; the update the check found
        None => update.download(|_, _| {}, || {}).await.map_err(|e| {
            eprintln!("updates: the download failed: {e}");
            "The update could not be downloaded. Check the internet connection and try again.".to_string()
        })?,
    };
    // Marked first, then looked: a recording or an import does the same the other way round, so
    // one beginning now and this install never both go on
    let marked = Marked::new(&INSTALLING);
    let refused = match blocked_now(&app) {
        _ if marked.is_none() => Some(INSTALLING_ALREADY),
        Some(why) => Some(why),
        None if !save_notes(&app).await => Some(NOTES_UNSAVED),
        None => None,
    };
    if let Some(why) = refused {
        *state.downloaded.lock().unwrap_or_else(|p| p.into_inner()) = Some((update.version.clone(), bytes));
        return Err(why.into());
    }
    eprintln!("updates: installing {}", update.version);
    update.install(&bytes).map_err(|e| {
        eprintln!("updates: the install failed: {e}");
        "The update could not be installed. Chatterleaf was left as it was.".to_string()
    })?;
    // The mark stays until the restart: what began now would be cut short
    std::mem::forget(marked);
    // Notes typed while it installed; a restart does not wait for the window as a quit does
    if !save_notes(&app).await {
        eprintln!("updates: restarting with notes the window could not save");
    }
    app.request_restart();
    Ok(())
}

/// Whether installing would be refused now, for the window to say so before the person clicks
#[tauri::command]
pub fn update_blocked(app: tauri::AppHandle) -> Option<String> {
    blocked_now(&app).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_or_an_import_stops_an_install() {
        assert_eq!(blocked(true, false), Some(BUSY));
        assert_eq!(blocked(true, true), Some(BUSY));
        assert_eq!(blocked(false, true), Some(IMPORT_BUSY));
        assert_eq!(blocked(false, false), None);
    }

    #[test]
    fn an_install_is_marked_once_and_only_until_it_is_over() {
        static MARK: AtomicBool = AtomicBool::new(false);
        let marked = Marked::new(&MARK);
        assert!(marked.is_some() && MARK.load(Ordering::SeqCst));
        assert!(Marked::new(&MARK).is_none(), "one install at a time");
        assert!(MARK.load(Ordering::SeqCst), "the second try leaves the first one's mark");
        drop(marked);
        assert!(!MARK.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn an_install_waits_for_notes_not_saved_yet() {
        use std::sync::atomic::AtomicU32;
        // Saved a few looks after the window was asked
        let (asked, looks) = (AtomicU32::new(0), AtomicU32::new(0));
        let ask = || {
            asked.fetch_add(1, Ordering::SeqCst);
        };
        assert!(notes_saved(ask, || looks.fetch_add(1, Ordering::SeqCst) < 3, Duration::from_secs(5)).await);
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        assert!(looks.load(Ordering::SeqCst) > 3, "waited until they were saved");
        // Nothing unsaved: the window is not asked
        assert!(notes_saved(ask, || false, Duration::from_secs(5)).await);
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // Never saved: the install must not go on
        assert!(!notes_saved(ask, || true, Duration::from_millis(100)).await);
    }

    #[test]
    fn a_kept_download_is_used_once_and_only_for_its_version() {
        let kept = Mutex::new(Some(("0.15.0".to_string(), vec![1, 2, 3])));
        assert_eq!(kept_bytes(&kept, "0.15.1"), None, "a newer version needs its own download");
        assert!(kept.lock().unwrap().is_none());
        *kept.lock().unwrap() = Some(("0.15.0".into(), vec![1, 2, 3]));
        assert_eq!(kept_bytes(&kept, "0.15.0"), Some(vec![1, 2, 3]));
        assert_eq!(kept_bytes(&kept, "0.15.0"), None);
    }
}
