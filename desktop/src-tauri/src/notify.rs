//! A system notification when a recording starts and when it is saved, off until turned on in
//! Settings, General. The choice is kept where the earlier app keeps it (`notifications.json` in
//! the data folder), so it carries over either way; every other field in the file stays, and a new
//! file gets every field the earlier app requires. The notification never names the meeting: it
//! can show on a locked or shared screen.

use std::path::Path;

use anyhow::Result;
use serde_json::{json, Value};
use tauri_plugin_notification::NotificationExt;

pub const FILE: &str = "notifications.json";
const CHOICES: &str = "notification_preferences";
const STARTED: &str = "show_recording_started";
const STOPPED: &str = "show_recording_stopped";

/// What the earlier app writes for someone who chose nothing
fn untouched() -> Value {
    json!({
        "recording_notifications": true,
        "time_based_reminders": true,
        "meeting_reminders": true,
        "respect_do_not_disturb": true,
        "notification_sound": true,
        "system_permission_granted": false,
        "consent_given": false,
        "manual_dnd_mode": false,
        CHOICES: {
            STARTED: false,
            STOPPED: false,
            "show_recording_paused": true,
            "show_recording_resumed": true,
            "show_transcription_complete": true,
            "show_meeting_reminders": true,
            "show_system_errors": true,
            "meeting_reminder_minutes": [15, 5],
        },
    })
}

/// True when recordings are announced: both moments are on, as the earlier app reads its switch
pub fn on(data_dir: &Path) -> bool {
    let file: Value = std::fs::read_to_string(data_dir.join(FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let is = |key: &str| file[CHOICES][key].as_bool() == Some(true);
    is(STARTED) && is(STOPPED)
}

/// Turns both moments on or off. A file that cannot be read as settings is left alone.
pub fn set(data_dir: &Path, on: bool) -> Result<()> {
    let path = data_dir.join(FILE);
    let mut file = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .ok()
            .filter(|v| v.is_object() && v.get(CHOICES).is_none_or(Value::is_object))
            .ok_or_else(|| anyhow::anyhow!("{FILE} is not readable as settings; left as it is"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => untouched(),
        Err(e) => return Err(e.into()),
    };
    if file.get(CHOICES).is_none() {
        file[CHOICES] = untouched()[CHOICES].clone();
    }
    file[CHOICES][STARTED] = json!(on);
    file[CHOICES][STOPPED] = json!(on);
    crate::recording::files::write_atomic(&path, &serde_json::to_vec_pretty(&file)?)
}

/// The two moments that are announced
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Moment {
    Started,
    Saved,
    /// Stopped, but something is left to finish or tell: the app says what
    SavedWithNote,
}

/// The title and the line under it
pub fn words(moment: Moment) -> (&'static str, &'static str) {
    match moment {
        Moment::Started => ("Recording started", "Chatterleaf is recording. Tell people if you have not yet."),
        Moment::Saved => ("Recording saved", "Its transcript is in Chatterleaf."),
        Moment::SavedWithNote => (
            "Recording ended",
            "Open Chatterleaf: there is something to know about this recording.",
        ),
    }
}

/// Shows it, when the person turned notifications on. Never stops a recording: a system that
/// refuses is only noted in the log.
pub fn recording(app: &tauri::AppHandle, data_dir: &Path, moment: Moment) {
    if !on(data_dir) {
        return;
    }
    let (title, body) = words(moment);
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        eprintln!("notifications: not shown: {e}");
    }
}

#[tauri::command]
pub fn set_notifications_on(dir: tauri::State<'_, crate::settings::DataDir>, on: bool) -> Result<(), String> {
    set(&dir.0, on).map_err(|e| {
        eprintln!("settings: the notifications choice was not saved: {e:#}");
        "The choice could not be saved.".to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_until_turned_on_and_a_new_file_has_every_field_the_earlier_app_needs() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!on(dir.path()));
        set(dir.path(), true).unwrap();
        assert!(on(dir.path()));
        let file: Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join(FILE)).unwrap()).unwrap();
        let mut expected = untouched();
        expected[CHOICES][STARTED] = json!(true);
        expected[CHOICES][STOPPED] = json!(true);
        assert_eq!(file, expected);
        set(dir.path(), false).unwrap();
        assert!(!on(dir.path()));
    }

    #[test]
    fn the_earlier_apps_choice_is_read_and_its_other_fields_stay() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE);
        let mut earlier = untouched();
        earlier["manual_dnd_mode"] = json!(true);
        earlier["later_field"] = json!(7);
        earlier[CHOICES][STARTED] = json!(true);
        std::fs::write(&path, earlier.to_string()).unwrap();
        assert!(!on(dir.path()), "only one of the two is on");
        set(dir.path(), true).unwrap();
        let file: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!((&file["manual_dnd_mode"], &file["later_field"]), (&json!(true), &json!(7)));
        std::fs::write(&path, "not json").unwrap();
        assert!(set(dir.path(), true).is_err() && !on(dir.path()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "not json");
    }

    #[test]
    fn what_is_shown_never_names_a_meeting_and_has_words_for_each_moment() {
        for m in [Moment::Started, Moment::Saved, Moment::SavedWithNote] {
            let (title, body) = words(m);
            assert!(title.starts_with("Recording") && !body.is_empty());
        }
    }
}
