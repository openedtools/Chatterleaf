//! First run (plan AE5b): whether the welcome has been gone through, kept where the earlier app
//! keeps it (`onboarding-status.json` in the data folder, under `status`), so a person who set up
//! the earlier app is not welcomed again, and either app sees the other's answer. Fields this app
//! does not use are kept as they are; a new file gets every field the earlier app requires.

use std::path::Path;

use anyhow::Result;
use serde::Serialize;
use serde_json::{json, Value};

pub const FILE: &str = "onboarding-status.json";
/// The steps of the welcome, as the earlier app counts them
pub const STEPS: u8 = 4;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Onboarding {
    pub completed: bool,
    pub step: u8,
}

fn read_file(dir: &Path) -> Value {
    std::fs::read_to_string(dir.join(FILE))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

pub fn read(dir: &Path) -> Onboarding {
    let status = &read_file(dir)["status"];
    Onboarding {
        completed: status["completed"].as_bool().unwrap_or(false),
        step: status["current_step"].as_u64().map_or(1, |s| s.clamp(1, STEPS as u64) as u8),
    }
}

pub fn write(dir: &Path, step: u8, completed: bool) -> Result<Onboarding> {
    let mut file = read_file(dir);
    let status = file
        .as_object_mut()
        .expect("an object")
        .entry("status")
        .or_insert_with(|| json!({}));
    if !status.is_object() {
        *status = json!({});
    }
    let s = status.as_object_mut().expect("an object");
    s.entry("version").or_insert_with(|| json!("1.0"));
    s.entry("model_status")
        .or_insert_with(|| json!({ "parakeet": "not_downloaded", "summary": "not_downloaded" }));
    s.insert("completed".into(), json!(completed));
    s.insert("current_step".into(), json!(step.clamp(1, STEPS)));
    s.insert("last_updated".into(), json!(chrono::Utc::now().to_rfc3339()));
    crate::recording::files::write_atomic(&dir.join(FILE), &serde_json::to_vec_pretty(&file)?)?;
    Ok(read(dir))
}

#[tauri::command]
pub fn onboarding_get(dir: tauri::State<'_, crate::settings::DataDir>) -> Onboarding {
    read(&dir.0)
}

#[tauri::command]
pub fn onboarding_set(dir: tauri::State<'_, crate::settings::DataDir>, step: u8, completed: bool) -> Result<Onboarding, String> {
    if completed {
        if let Err(e) = crate::settings::set_first_run_read(&dir.0) {
            eprintln!("onboarding: the first-run notice was not marked as read: {e:#}");
        }
    }
    write(&dir.0, step, completed).map_err(|e| {
        eprintln!("onboarding: not saved: {e:#}");
        "This could not be saved.".to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn someone_new_is_welcomed_and_the_earlier_app_reads_what_is_written() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), Onboarding { completed: false, step: 1 });
        write(dir.path(), 3, false).unwrap();
        write(dir.path(), 4, true).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join(FILE)).unwrap()).unwrap();
        let s = &v["status"];
        // Every field the earlier app's struct requires
        assert_eq!(s["version"], "1.0");
        assert_eq!(s["completed"], true);
        assert_eq!(s["current_step"], 4);
        assert_eq!(s["model_status"]["parakeet"], "not_downloaded");
        assert!(s["last_updated"].as_str().unwrap().contains('T'));
    }

    #[test]
    fn the_earlier_apps_answer_and_fields_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(FILE),
            r#"{"status":{"version":"1.0","completed":true,"current_step":4,"model_status":{"parakeet":"downloaded","summary":"downloaded","selected_summary_model":"made-up-model"},"last_updated":"2026-01-01T00:00:00Z"},"other":1}"#,
        )
        .unwrap();
        assert!(read(dir.path()).completed, "set up in the earlier app: not welcomed again");
        write(dir.path(), 9, true).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join(FILE)).unwrap()).unwrap();
        assert_eq!(v["status"]["model_status"]["selected_summary_model"], "made-up-model");
        assert_eq!(v["status"]["current_step"], STEPS);
        assert_eq!(v["other"], 1);
    }

    #[test]
    fn a_broken_file_reads_as_new() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), "not json").unwrap();
        assert!(!read(dir.path()).completed);
        assert!(write(dir.path(), 2, false).is_ok());
    }
}
