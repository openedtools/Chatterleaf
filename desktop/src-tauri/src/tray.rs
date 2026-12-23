//! The tray (the menu bar on a Mac): start, pause, resume and stop a recording, open the window
//! or Settings, and quit. Closing the main window hides it here instead of quitting, so a
//! recording and sync go on. One copy of the app at a time: opening it again brings the window
//! forward. A start-up problem is said in a dialog, and nothing is changed.

use std::sync::Arc;
use std::time::Duration;

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, Wry};

use crate::recording::commands::{self as rec, Recorder, TrayPhase};

const TRAY_ID: &str = "chatterleaf";

/// What each menu row says and whether it can be chosen, for a recording's state
pub fn rows(phase: TrayPhase) -> [(&'static str, &'static str, bool); 4] {
    let start = match phase {
        TrayPhase::Idle => "Start Recording",
        TrayPhase::Starting => "Starting\u{2026}",
        TrayPhase::Saving => "Saving the recording\u{2026}",
        _ => "Recording",
    };
    [
        ("start", start, phase == TrayPhase::Idle),
        ("pause", "Pause", phase == TrayPhase::Recording),
        ("resume", "Resume", phase == TrayPhase::Paused),
        ("stop", "Stop and Save", matches!(phase, TrayPhase::Recording | TrayPhase::Paused)),
    ]
}

/// Parity: the rows while the model that is to transcribe is still downloading: the first says so
/// and cannot be chosen. A recording already going keeps its own rows.
pub fn rows_now(phase: TrayPhase, model_downloading: bool) -> [(&'static str, &'static str, bool); 4] {
    let mut rows = rows(phase);
    if phase == TrayPhase::Idle && model_downloading {
        rows[0] = ("start", "Downloading transcription model\u{2026}", false);
    }
    rows
}

/// Parity: said when recording is asked for from outside the window before the welcome is done
pub const SETUP_FIRST: &str = "Please complete setup first.";

/// Why a recording may not be started from the tray yet
fn refused_before_setup(data_dir: &std::path::Path) -> Option<&'static str> {
    (!crate::onboarding::read(data_dir).completed).then_some(SETUP_FIRST)
}

fn menu(app: &AppHandle, phase: TrayPhase, model_downloading: bool) -> tauri::Result<Menu<Wry>> {
    let menu = Menu::new(app)?;
    for (id, text, enabled) in rows_now(phase, model_downloading) {
        menu.append(&MenuItem::with_id(app, id, text, enabled, None::<&str>)?)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "open", "Open Chatterleaf", true, None::<&str>)?)?;
    menu.append(&MenuItem::with_id(app, "settings", "Settings\u{2026}", true, None::<&str>)?)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(app, "quit", "Quit Chatterleaf", true, None::<&str>)?)?;
    Ok(menu)
}

/// Brings the main window forward, making it again if it was closed. Not after a start-up
/// problem: nothing was set up, and a window then would have nothing behind it.
pub fn show_main(app: &AppHandle) {
    if app.try_state::<Arc<Recorder>>().is_none() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = rec::show_main_window(app).await {
            eprintln!("tray: main window not shown: {e}");
        }
    });
}

fn chosen(app: &AppHandle, id: &str) {
    let recorder = app.state::<Arc<Recorder>>();
    match id {
        "open" => show_main(app),
        "settings" => {
            show_main(app);
            let _ = app.emit_to("main", "open-settings", ());
        }
        "quit" => app.exit(0),
        "pause" => {
            if let Err(e) = rec::recording_pause(recorder) {
                eprintln!("tray: pause refused: {e}");
            }
        }
        "resume" => {
            if let Err(e) = rec::recording_resume(recorder) {
                eprintln!("tray: resume refused: {e}");
            }
        }
        "start" | "stop" => {
            let app = app.clone();
            let id = id.to_string();
            tauri::async_runtime::spawn(async move {
                let refused = refused_before_setup(app.state::<Arc<Recorder>>().data_dir().0).filter(|_| id == "start");
                let result = if let Some(why) = refused {
                    Err(why.to_string())
                } else if id == "start" {
                    // The remembered "transcript only" applies; the language chosen in the window is
                    // kept there, so a tray recording finds its language by itself
                    rec::recording_start(app.clone(), app.state(), app.state(), app.state(), None, None).await.map(|_| ())
                } else {
                    rec::recording_stop(app.clone(), app.state()).await.map(|_| ())
                };
                if let Err(message) = result {
                    // Said in the window, where the person can read it
                    show_main(&app);
                    let _ = app.emit_to("main", "tray-problem", message);
                }
            });
        }
        _ => {}
    }
}

/// Puts the tray icon up and keeps its menu in step with the recording
pub fn start(app: &AppHandle) -> tauri::Result<()> {
    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .tooltip("Chatterleaf")
        .menu(&menu(app, TrayPhase::Idle, false)?)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| chosen(app, event.id().as_ref()));
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut shown = (TrayPhase::Idle, false);
        loop {
            tokio::time::sleep(Duration::from_millis(700)).await;
            let phase = app.state::<Arc<Recorder>>().tray_phase();
            let downloading = app.state::<Arc<crate::speech::commands::Speech>>().waiting_for_model();
            if (phase, downloading) == shown {
                continue;
            }
            shown = (phase, downloading);
            if let (Some(tray), Ok(m)) = (app.tray_by_id(TRAY_ID), menu(&app, phase, downloading)) {
                let _ = tray.set_menu(Some(m));
            }
        }
    });
    Ok(())
}

/// The main window's close button hides it while the app runs on in the tray. While recording,
/// the floating recorder's own rule applies (lib.rs), so this only handles the quiet case.
pub fn on_close(window: &tauri::Window, api: &tauri::CloseRequestApi) {
    if window.label() != rec::MAIN_WINDOW {
        return;
    }
    let Some(recorder) = window.app_handle().try_state::<Arc<Recorder>>() else { return };
    if recorder.quitting() || recorder.is_recording() {
        return;
    }
    api.prevent_close();
    let _ = window.hide();
}

static INSTANCE: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

/// A development build's one copy per data folder: a lock held while it runs
pub fn hold_instance(data_dir: &std::path::Path) -> Result<(), String> {
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(data_dir.join("instance.lock"))
        .map_err(|e| format!("The data folder could not be used ({:?}).", e.kind()))?;
    file.try_lock().map_err(|_| "Another copy of this development build is already using this data folder.".to_string())?;
    *INSTANCE.lock().unwrap_or_else(|p| p.into_inner()) = Some(file);
    Ok(())
}

/// A start-up problem, said in a dialog; the app quits when it is read, having changed nothing
pub fn startup_problem(app: &tauri::App, message: String) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
    eprintln!("Chatterleaf: {message}");
    if let Some(window) = app.get_webview_window(rec::MAIN_WINDOW) {
        let _ = window.destroy();
    }
    app.dialog()
        .message(message)
        .title("Chatterleaf could not start")
        .kind(MessageDialogKind::Error)
        .show(|_| std::process::exit(2));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_offers_only_what_can_be_done_now() {
        let enabled = |p| rows(p).iter().filter(|r| r.2).map(|r| r.0).collect::<Vec<_>>();
        assert_eq!(enabled(TrayPhase::Idle), ["start"]);
        assert_eq!(enabled(TrayPhase::Recording), ["pause", "stop"]);
        assert_eq!(enabled(TrayPhase::Paused), ["resume", "stop"]);
        assert!(enabled(TrayPhase::Starting).is_empty());
        assert!(enabled(TrayPhase::Saving).is_empty());
        assert_eq!(rows(TrayPhase::Saving)[0].1, "Saving the recording\u{2026}");
    }

    #[test]
    fn a_model_on_its_way_is_said_instead_of_start() {
        let first = rows_now(TrayPhase::Idle, true)[0];
        assert_eq!(first, ("start", "Downloading transcription model\u{2026}", false));
        assert_eq!(rows_now(TrayPhase::Idle, false), rows(TrayPhase::Idle));
        assert_eq!(rows_now(TrayPhase::Recording, true), rows(TrayPhase::Recording), "a recording can still be stopped");
    }

    #[test]
    fn recording_from_the_tray_waits_for_the_welcome() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(refused_before_setup(dir.path()), Some(SETUP_FIRST));
        crate::onboarding::write(dir.path(), 2, false).unwrap();
        assert_eq!(refused_before_setup(dir.path()), Some(SETUP_FIRST));
        crate::onboarding::write(dir.path(), 4, true).unwrap();
        assert_eq!(refused_before_setup(dir.path()), None);
    }

    #[test]
    fn one_development_copy_per_data_folder() {
        let dir = tempfile::tempdir().unwrap();
        hold_instance(dir.path()).unwrap();
        // A second copy, here as a second open of the same lock
        let again = std::fs::OpenOptions::new().write(true).open(dir.path().join("instance.lock")).unwrap();
        assert!(again.try_lock().is_err());
    }
}
