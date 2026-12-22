//! Smaller settings, kept where the earlier app keeps them so a choice carries over either way:
//!
//! * `preferences.json` in the data folder (the earlier app's settings store): the recording
//!   reminder under `show_recording_notification` (on unless set to false). Other keys stay as
//!   they are.
//! * `naming_settings` in the library: name meetings from their summary (`auto_name`), and how
//!   those names are put together (`title_format`).
//!
//! Also the app's version, the update check (in `updates`), and showing the app's folders.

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
    set_flag(data_dir, REMINDER_KEY, on)
}

/// The earlier app's own first-run notice was read here too (the welcome shows its words), so
/// that app does not show it again
pub fn set_first_run_read(data_dir: &Path) -> Result<()> {
    set_flag(data_dir, "first_run_notice_acknowledged", true)
}

fn set_flag(data_dir: &Path, key: &str, on: bool) -> Result<()> {
    let path = data_dir.join(PREFERENCES_FILE);
    if let Ok(text) = std::fs::read_to_string(&path) {
        if !serde_json::from_str::<Value>(&text).is_ok_and(|v| v.is_object()) {
            anyhow::bail!("preferences.json is not readable as settings; left as it is");
        }
    }
    let mut all = read_preferences(data_dir);
    all.insert(key.into(), Value::Bool(on));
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

/// The longest name format kept
const FORMAT_CHARS: usize = 120;

/// A format as it is kept: one line, spaces single; an empty one is the topic alone
fn clean_format(format: &str) -> Result<String, String> {
    let format = format.split_whitespace().collect::<Vec<_>>().join(" ");
    if format.chars().count() > FORMAT_CHARS {
        return Err(format!("A name format can be up to {FORMAT_CHARS} characters."));
    }
    Ok(if format.is_empty() { "{topic}".into() } else { format })
}

/// The name a made-up meeting would get now, for the preview under the format
fn example_name(format: &str, now: chrono::DateTime<chrono::Local>) -> Result<String, String> {
    use chrono::{Datelike, Timelike};
    let start = crate::summary::naming::Start {
        year: now.year(),
        month: now.month(),
        day: now.day(),
        hour: now.hour(),
        minute: now.minute(),
    };
    Ok(crate::summary::naming::format_title(&clean_format(format)?, start, "Budget review", "Garden club"))
}

impl Library {
    /// Keeps the format automatic names are made in
    pub async fn set_name_format(&self, format: &str) -> Result<()> {
        sqlx::query(
            "INSERT INTO naming_settings (id, auto_name, title_format) VALUES (1, 1, ?1)
             ON CONFLICT(id) DO UPDATE SET title_format = excluded.title_format",
        )
        .bind(format)
        .execute(self.writer().await?)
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
    /// How automatic names are put together ("{date} {topic}")
    pub name_format: String,
    /// A system notification when a recording starts and is saved
    pub notifications: bool,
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
    let naming = match library(&state) {
        Ok(l) => l.naming().await.ok(),
        Err(_) => None,
    };
    Ok(Preferences {
        reminder: reminder_on(&dir.0),
        auto_name: naming.as_ref().is_none_or(|n| n.auto_name),
        name_format: naming.map_or_else(|| "{topic}".into(), |n| n.format),
        notifications: crate::notify::on(&dir.0),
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

/// Saves the name format; returns it as kept
#[tauri::command]
pub async fn set_name_format(state: tauri::State<'_, crate::State>, format: String) -> Result<String, String> {
    let format = clean_format(&format)?;
    library(&state)?.set_name_format(&format).await.map_err(|e| {
        eprintln!("settings: the name format was not saved: {e:#}");
        "The choice could not be saved.".to_string()
    })?;
    Ok(format)
}

/// What a made-up meeting would be called now in this format
#[tauri::command]
pub fn name_format_preview(format: String) -> Result<String, String> {
    example_name(&format, chrono::Local::now())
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

/// Asks the release address whether a newer version is out. Only when the person presses the
/// button or turned the daily check on; nothing is downloaded (installing: `updates`, AE6).
#[tauri::command]
pub async fn check_for_update(app: tauri::AppHandle) -> Result<crate::updates::UpdateCheck, String> {
    crate::updates::check(&app).await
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
    #[tokio::test]
    async fn a_name_format_is_kept_in_the_earlier_apps_row_beside_the_switch() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("meeting_minutes.sqlite");
        crate::sample::create(&path).await.unwrap();
        let library = Library::open(&path).await.unwrap();
        library.set_auto_name(false).await.unwrap();
        library.set_name_format("{date} {topic}").await.unwrap();
        let n = library.naming().await.unwrap();
        assert_eq!((n.auto_name, n.format.as_str()), (false, "{date} {topic}"));
        library.set_auto_name(true).await.unwrap();
        assert_eq!(library.naming().await.unwrap().format, "{date} {topic}");
        library.close().await;
    }

    #[test]
    fn the_preview_uses_the_rules_real_names_use() {
        use chrono::TimeZone;
        let now = chrono::Local.with_ymd_and_hms(2026, 11, 3, 14, 5, 0).unwrap();
        let of = |f: &str| example_name(f, now).unwrap();
        assert_eq!(of("{date} {topic}"), "2026-11-03 Budget review");
        assert_eq!(of("{short date}  {time} {folder}: {topic}"), "11.03.26 14.05 Garden club Budget review");
        assert_eq!(of("  "), "Budget review", "an empty format is the topic alone");
        assert!(example_name(&"x".repeat(121), now).is_err());
    }
}
