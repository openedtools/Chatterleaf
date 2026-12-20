//! Smaller settings, kept where the earlier app keeps them so a choice carries over either way:
//!
//! * `preferences.json` in the data folder (the earlier app's settings store): the recording
//!   reminder under `show_recording_notification` (on unless set to false). Other keys stay as
//!   they are.
//! * `naming_settings.auto_name` in the library: name meetings from their summary.
//!
//! Also the app's version, the update check (asks the release address only when the person
//! presses the button; installing comes with the switch, AE6), and showing the app's folders.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Result;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::library::Library;

pub const PREFERENCES_FILE: &str = "preferences.json";
const REMINDER_KEY: &str = "show_recording_notification";

fn read_preferences(data_dir: &Path) -> Map<String, Value> {
    std::fs::read_to_string(data_dir.join(PREFERENCES_FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// Whether the recording reminder shows when a recording starts
pub fn reminder_on(data_dir: &Path) -> bool {
    read_preferences(data_dir)
        .get(REMINDER_KEY)
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

/// Turns the reminder on or off, keeping every other key in the file. A file that cannot be read
/// as settings is left alone rather than replaced.
pub fn set_reminder(data_dir: &Path, on: bool) -> Result<()> {
    let path = data_dir.join(PREFERENCES_FILE);
    if let Ok(text) = std::fs::read_to_string(&path) {
        if !serde_json::from_str::<Value>(&text).is_ok_and(|v| v.is_object()) {
            anyhow::bail!("preferences.json is not readable as settings; left as it is");
        }
    }
    let mut all = read_preferences(data_dir);
    all.insert(REMINDER_KEY.into(), Value::Bool(on));
    crate::recording::files::write_atomic(&path, &serde_json::to_vec_pretty(&Value::Object(all))?)
}

impl Library {
    /// Turns automatic names on or off; a new row gets the earlier app's default format
    pub async fn set_auto_name(&self, on: bool) -> Result<()> {
        let pool = self.writer().await?;
        sqlx::query(
            "INSERT INTO naming_settings (id, auto_name, title_format) VALUES (1, ?1, '{topic}')
             ON CONFLICT(id) DO UPDATE SET auto_name = excluded.auto_name",
        )
        .bind(on as i64)
        .execute(pool)
        .await?;
        Ok(())
    }
}

/// The data folder, for the commands here
pub struct DataDir(pub PathBuf);

/// Everything the smaller settings show
#[derive(Serialize)]
pub struct Preferences {
    pub reminder: bool,
    pub auto_name: bool,
    pub version: String,
    /// Where recordings are kept, the speech models, and the library file
    pub recordings_folder: String,
    pub models_folder: String,
    pub library_file: String,
}

fn library(state: &tauri::State<'_, crate::State>) -> Result<Arc<Library>, String> {
    state.0.as_ref().cloned().map_err(Clone::clone)
}

#[tauri::command]
pub async fn preferences(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::State>,
    dir: tauri::State<'_, DataDir>,
    recorder: tauri::State<'_, Arc<crate::recording::commands::Recorder>>,
    speech: tauri::State<'_, Arc<crate::speech::commands::Speech>>,
) -> Result<Preferences, String> {
    let auto_name = match library(&state) {
        Ok(l) => l.naming().await.map(|n| n.auto_name).unwrap_or(true),
        Err(_) => true,
    };
    Ok(Preferences {
        reminder: reminder_on(&dir.0),
        auto_name,
        version: app.package_info().version.to_string(),
        recordings_folder: recorder.roots().first().map(|p| p.display().to_string()).unwrap_or_default(),
        models_folder: speech.store().root().display().to_string(),
        library_file: dir.0.join(crate::data_dir::DATABASE_FILE).display().to_string(),
    })
}

#[tauri::command]
pub fn set_reminder_on(dir: tauri::State<'_, DataDir>, on: bool) -> Result<(), String> {
    set_reminder(&dir.0, on).map_err(|e| {
        eprintln!("settings: the reminder choice was not saved: {e:#}");
        "The choice could not be saved.".to_string()
    })
}

#[tauri::command]
pub async fn set_auto_name(state: tauri::State<'_, crate::State>, on: bool) -> Result<(), String> {
    library(&state)?.set_auto_name(on).await.map_err(|e| {
        eprintln!("settings: automatic names not saved: {e:#}");
        "The choice could not be saved.".to_string()
    })
}

/// Shows one of the app's folders in Finder or Explorer
#[tauri::command]
pub fn show_folder(
    dir: tauri::State<'_, DataDir>,
    recorder: tauri::State<'_, Arc<crate::recording::commands::Recorder>>,
    speech: tauri::State<'_, Arc<crate::speech::commands::Speech>>,
    which: String,
) -> Result<(), String> {
    let path = match which.as_str() {
        "recordings" => recorder.roots().first().cloned().unwrap_or_default(),
        "models" => speech.store().root().to_path_buf(),
        "library" => dir.0.clone(),
        _ => return Err("Unknown folder.".into()),
    };
    if !path.is_dir() {
        return Err("That folder is not there yet. It is made when it is first needed.".into());
    }
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("/usr/bin/open");
    // net: none; shows a local folder the person asked to see
    #[cfg(target_os = "windows")]
    let mut command = std::process::Command::new("explorer");
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let mut command = std::process::Command::new("xdg-open");
    command.arg(&path).spawn().map(|_| ()).map_err(|e| {
        eprintln!("settings: a folder was not shown: {e}");
        "The folder could not be shown.".to_string()
    })
}

/// The answer to "Check for updates"
#[derive(Serialize)]
pub struct UpdateCheck {
    pub current: String,
    /// The newer version, when there is one
    pub available: Option<String>,
    pub notes: Option<String>,
}

/// Asks the release address whether a newer version is out. Only when the person presses the
/// button; nothing is downloaded.
#[tauri::command]
pub async fn check_for_update(app: tauri::AppHandle) -> Result<UpdateCheck, String> {
    use tauri_plugin_updater::UpdaterExt;
    let current = app.package_info().version.to_string();
    let updater = app.updater().map_err(|e| {
        eprintln!("updates: the updater is not set up: {e}");
        "Updates could not be checked.".to_string()
    })?;
    // net: "Check for updates" in Settings, About (pressed by the person; one small file)
    let found = updater.check().await.map_err(|e| {
        eprintln!("updates: the check failed: {e}");
        "Updates could not be checked. Check the internet connection and try again.".to_string()
    })?;
    Ok(UpdateCheck {
        current,
        available: found.as_ref().map(|u| u.version.clone()),
        notes: found.and_then(|u| u.body),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reminder_carries_over_and_other_keys_stay() {
        let dir = tempfile::tempdir().unwrap();
        assert!(reminder_on(dir.path()), "on when never set");
        std::fs::write(
            dir.path().join(PREFERENCES_FILE),
            r#"{"show_recording_notification":false,"first_run_notice_acknowledged":true}"#,
        )
        .unwrap();
        assert!(!reminder_on(dir.path()), "the earlier app's choice");
        set_reminder(dir.path(), true).unwrap();
        assert!(reminder_on(dir.path()));
        let kept: Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join(PREFERENCES_FILE)).unwrap()).unwrap();
        assert_eq!(kept["first_run_notice_acknowledged"], true);
    }

    #[test]
    fn an_unreadable_preferences_file_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(PREFERENCES_FILE), "not json").unwrap();
        assert!(set_reminder(dir.path(), false).is_err());
        assert_eq!(std::fs::read_to_string(dir.path().join(PREFERENCES_FILE)).unwrap(), "not json");
    }

    #[tokio::test]
    async fn automatic_names_switch_in_the_earlier_apps_row() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("meeting_minutes.sqlite");
        crate::sample::create(&path).await.unwrap();
        let library = Library::open(&path).await.unwrap();
        assert!(library.naming().await.unwrap().auto_name);
        library.set_auto_name(false).await.unwrap();
        let n = library.naming().await.unwrap();
        assert!(!n.auto_name);
        assert_eq!(n.format, "{topic}");
        library.set_auto_name(true).await.unwrap();
        assert!(library.naming().await.unwrap().auto_name);
    }
}
