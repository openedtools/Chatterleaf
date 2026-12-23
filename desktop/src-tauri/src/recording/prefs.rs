//! Recording choices, kept where the earlier app keeps them: `recording_preferences.json` in the
//! data folder, under `preferences`. This app reads `save_folder` (where recordings go) and reads
//! and writes `preferred_mic_device` ("Name (input)", the earlier app's form), and adds
//! `record_system_audio`. Every other key is kept as it is.

use std::path::{Path, PathBuf};

use anyhow::Result;
use serde_json::{Map, Value};

pub const PREFS_FILE: &str = "recording_preferences.json";
/// The recordings folder when none was chosen
pub const DEFAULT_FOLDER: &str = "recordings";

#[derive(Debug, Clone, PartialEq)]
pub struct RecordingPrefs {
    pub save_folder: Option<PathBuf>,
    /// The microphone's name, without the earlier app's " (input)"
    pub microphone: Option<String>,
    pub system_audio: bool,
    /// "Transcript only: do not save audio", the earlier app's `transcript_only`
    pub transcript_only: bool,
    /// Words shown as they are spoken, before the line is final: the earlier app's
    /// `live_preview`; None when never chosen (see `live_preview_on`)
    pub live_preview: Option<bool>,
    /// "Keep the speech model ready", the earlier app's `keep_speech_model_ready`
    pub keep_model_ready: bool,
    /// Parity: the output whose sound is recorded, the earlier app's `preferred_system_device`
    /// ("Name (output)"); None: the system's default, which is followed when it changes
    pub system_device: Option<String>,
}

fn read_all(data_dir: &Path) -> Map<String, Value> {
    std::fs::read_to_string(data_dir.join(PREFS_FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

pub fn read(data_dir: &Path) -> RecordingPrefs {
    let all = read_all(data_dir);
    let prefs = all.get("preferences").and_then(Value::as_object);
    let text = |key: &str| {
        prefs
            .and_then(|p| p.get(key))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    RecordingPrefs {
        save_folder: text("save_folder").map(PathBuf::from),
        microphone: text("preferred_mic_device").map(|d| d.strip_suffix(" (input)").unwrap_or(&d).to_string()),
        system_audio: prefs
            .and_then(|p| p.get("record_system_audio"))
            .and_then(Value::as_bool)
            .unwrap_or(true),
        transcript_only: prefs
            .and_then(|p| p.get("transcript_only"))
            .and_then(Value::as_bool)
            .unwrap_or(false),
        live_preview: prefs.and_then(|p| p.get("live_preview")).and_then(Value::as_bool),
        keep_model_ready: prefs
            .and_then(|p| p.get("keep_speech_model_ready"))
            .and_then(Value::as_bool)
            .unwrap_or(true),
        system_device: text("preferred_system_device").map(|d| d.strip_suffix(" (output)").unwrap_or(&d).to_string()),
    }
}

/// Whether words are shown as they are spoken: as chosen, else on, except for Whisper running on
/// the processor (no graphics chip), where a preview each second costs too much
pub fn live_preview_on(p: &RecordingPrefs, whisper_on_processor: bool) -> bool {
    p.live_preview.unwrap_or(!whisper_on_processor)
}

pub fn remember_live_preview(data_dir: &Path, on: bool) -> Result<()> {
    set(data_dir, "live_preview", Value::Bool(on))
}

pub fn remember_keep_model_ready(data_dir: &Path, on: bool) -> Result<()> {
    set(data_dir, "keep_speech_model_ready", Value::Bool(on))
}

pub fn remember_transcript_only(data_dir: &Path, on: bool) -> Result<()> {
    set(data_dir, "transcript_only", Value::Bool(on))
}

/// Saves where recordings go, the earlier app's `save_folder`. None goes back to the default as
/// the earlier app reads it: an empty path (it requires the key)
pub fn remember_save_folder(data_dir: &Path, folder: Option<&Path>) -> Result<()> {
    set(
        data_dir,
        "save_folder",
        Value::String(folder.map(|f| f.to_string_lossy().into_owned()).unwrap_or_default()),
    )
}

/// Changes one key under `preferences`, keeping the rest
fn set(data_dir: &Path, key: &str, value: Value) -> Result<()> {
    let mut all = read_all(data_dir);
    let prefs = all.entry("preferences").or_insert_with(|| Value::Object(Map::new()));
    if !prefs.is_object() {
        *prefs = Value::Object(Map::new());
    }
    prefs.as_object_mut().expect("an object").insert(key.to_string(), value);
    super::files::write_atomic(&data_dir.join(PREFS_FILE), &serde_json::to_vec_pretty(&Value::Object(all))?)
}

pub fn remember_microphone(data_dir: &Path, name: Option<&str>) -> Result<()> {
    set(
        data_dir,
        "preferred_mic_device",
        name.map_or(Value::Null, |n| Value::String(format!("{n} (input)"))),
    )
}

pub fn remember_system_audio(data_dir: &Path, on: bool) -> Result<()> {
    set(data_dir, "record_system_audio", Value::Bool(on))
}

pub fn remember_system_device(data_dir: &Path, name: Option<&str>) -> Result<()> {
    set(
        data_dir,
        "preferred_system_device",
        name.map_or(Value::Null, |n| Value::String(format!("{n} (output)"))),
    )
}

/// Whether a recording can be made in the folder: it is there and a file can be written into it
pub fn can_write_into(folder: &Path) -> bool {
    if !folder.is_dir() {
        return false;
    }
    let probe = folder.join(".chatterleaf-write-check");
    let written = std::fs::write(&probe, b"").is_ok();
    if written {
        let _ = std::fs::remove_file(probe);
    }
    written
}

/// Where a recording starting now goes. A chosen folder that is not there (its drive is not
/// attached, say) or cannot be written never stops the recording: it goes into the default
/// folder, and what to tell the person comes back with it. The choice itself stays, so the next
/// recording uses the folder again once it is back. The default folder is always among the
/// folders the sweep and recovery know (`sweep_roots`).
pub fn root_for_recording(data_dir: &Path, prefs: &RecordingPrefs, development: bool) -> (PathBuf, Option<String>) {
    let chosen = recordings_root(data_dir, prefs, development);
    let default = data_dir.join(DEFAULT_FOLDER);
    if chosen == default || can_write_into(&chosen) {
        return (chosen, None);
    }
    let told = format!(
        "Your recordings folder is not available, so this recording is being saved in {} instead. The next one goes to your folder again once it is back.",
        default.display()
    );
    (default, Some(told))
}

/// Where recordings go. A development build always uses `recordings` in its own (test) data
/// folder, whatever the file says, so it can never write into a real recordings folder.
pub fn recordings_root(data_dir: &Path, prefs: &RecordingPrefs, development: bool) -> PathBuf {
    match &prefs.save_folder {
        Some(chosen) if !development && chosen.is_absolute() => chosen.clone(),
        _ => data_dir.join(DEFAULT_FOLDER),
    }
}

/// Every folder the sweep may delete audio in: the chosen recordings folder and, when another was
/// chosen, the default one too (recordings made before the choice stay there)
pub fn sweep_roots(data_dir: &Path, development: bool) -> Vec<PathBuf> {
    let chosen = recordings_root(data_dir, &read(data_dir), development);
    let default = data_dir.join(DEFAULT_FOLDER);
    if chosen == default {
        vec![chosen]
    } else {
        vec![chosen, default]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_read_and_written_beside_the_earlier_apps() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            read(dir.path()),
            RecordingPrefs {
                save_folder: None,
                microphone: None,
                system_audio: true,
                transcript_only: false,
                live_preview: None,
                keep_model_ready: true,
                system_device: None,
            }
        );
        std::fs::write(
            dir.path().join(PREFS_FILE),
            r#"{"preferences":{"save_folder":"/Volumes/Made Up/recordings","auto_save":true,"preferred_mic_device":"Desk Mic (input)","live_preview":false}}"#,
        )
        .unwrap();
        let p = read(dir.path());
        assert_eq!(p.microphone.as_deref(), Some("Desk Mic"));
        assert_eq!(p.live_preview, Some(false), "turned off in the earlier app");
        assert!(!live_preview_on(&p, false));
        remember_live_preview(dir.path(), true).unwrap();
        remember_keep_model_ready(dir.path(), false).unwrap();
        assert!(!read(dir.path()).keep_model_ready);
        assert!(live_preview_on(&read(dir.path()), true), "chosen: on even for Whisper on the processor");
        assert!(live_preview_on(&read(tempfile::tempdir().unwrap().path()), false));
        assert!(!live_preview_on(&read(tempfile::tempdir().unwrap().path()), true));
        remember_microphone(dir.path(), Some("Studio Mic")).unwrap();
        remember_system_audio(dir.path(), false).unwrap();
        let p = read(dir.path());
        assert_eq!(p.microphone.as_deref(), Some("Studio Mic"));
        assert!(!p.system_audio);
        assert!(!p.transcript_only);
        remember_transcript_only(dir.path(), true).unwrap();
        assert!(read(dir.path()).transcript_only);
        remember_save_folder(dir.path(), Some(Path::new("/Volumes/Made Up/elsewhere"))).unwrap();
        assert_eq!(read(dir.path()).save_folder, Some(PathBuf::from("/Volumes/Made Up/elsewhere")));
        remember_save_folder(dir.path(), None).unwrap();
        assert_eq!(read(dir.path()).save_folder, None);
        remember_save_folder(dir.path(), Some(Path::new("/Volumes/Made Up/recordings"))).unwrap();
        let p = read(dir.path());
        let raw: Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join(PREFS_FILE)).unwrap()).unwrap();
        assert_eq!(raw["preferences"]["auto_save"], true);
        assert_eq!(raw["preferences"]["preferred_mic_device"], "Studio Mic (input)");
        // Development never follows the saved folder
        assert_eq!(recordings_root(dir.path(), &p, true), dir.path().join("recordings"));
        assert_eq!(recordings_root(dir.path(), &p, false), PathBuf::from("/Volumes/Made Up/recordings"));
    }

    #[test]
    fn a_missing_recordings_folder_never_stops_a_recording() {
        let dir = tempfile::tempdir().unwrap();
        let chosen = dir.path().join("drive").join("Recordings");
        remember_save_folder(dir.path(), Some(&chosen)).unwrap();
        let p = read(dir.path());
        let (root, told) = root_for_recording(dir.path(), &p, false);
        assert_eq!(root, dir.path().join(DEFAULT_FOLDER));
        let told = told.expect("the person is told");
        assert!(told.contains("not available") && told.contains(&*root.to_string_lossy()), "{told}");
        // Where it went is a folder the sweep and recovery already know
        assert!(sweep_roots(dir.path(), false).contains(&root));
        // The choice stays, and is used again once the folder is back
        assert_eq!(read(dir.path()).save_folder.as_deref(), Some(chosen.as_path()));
        std::fs::create_dir_all(&chosen).unwrap();
        assert_eq!(root_for_recording(dir.path(), &p, false), (chosen.clone(), None));
        assert_eq!(std::fs::read_dir(&chosen).unwrap().count(), 0, "the check leaves nothing behind");
    }

    #[cfg(unix)]
    #[test]
    fn a_recordings_folder_that_cannot_be_written_is_as_good_as_missing() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let chosen = dir.path().join("locked");
        std::fs::create_dir(&chosen).unwrap();
        std::fs::set_permissions(&chosen, std::fs::Permissions::from_mode(0o500)).unwrap();
        remember_save_folder(dir.path(), Some(&chosen)).unwrap();
        let (root, told) = root_for_recording(dir.path(), &read(dir.path()), false);
        std::fs::set_permissions(&chosen, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(root, dir.path().join(DEFAULT_FOLDER));
        assert!(told.is_some());
    }

    #[test]
    fn the_chosen_output_is_kept_in_the_earlier_apps_form() {
        let dir = tempfile::tempdir().unwrap();
        remember_system_device(dir.path(), Some("Desk Speakers")).unwrap();
        let raw: Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join(PREFS_FILE)).unwrap()).unwrap();
        assert_eq!(raw["preferences"]["preferred_system_device"], "Desk Speakers (output)");
        assert_eq!(read(dir.path()).system_device.as_deref(), Some("Desk Speakers"));
        remember_system_device(dir.path(), None).unwrap();
        assert_eq!(read(dir.path()).system_device, None);
    }
}
