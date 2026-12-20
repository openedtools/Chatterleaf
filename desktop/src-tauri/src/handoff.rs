//! Copies saved as files (plan AE5b): one Markdown file through the system's save dialog, or a
//! file for each meeting in a new folder inside the folder the person picks. The window makes
//! the text; the core only asks where and writes it, never over a file that is already there
//! unless the person chose that file in the save dialog.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct NamedText {
    pub name: String,
    pub text: String,
}

/// A file or folder name with nothing a system refuses, at most 80 characters, never hidden
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned: String = cleaned.trim_start_matches('.').chars().take(80).collect();
    let cleaned = cleaned.trim().to_string();
    if cleaned.is_empty() {
        "Meeting".into()
    } else {
        cleaned
    }
}

/// `name`, or "name 2", "name 3"... (before the extension) when it is taken
fn free(parent: &Path, name: &str) -> PathBuf {
    let first = parent.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (2..)
        .map(|n| parent.join(format!("{stem} {n}{ext}")))
        .find(|p| !p.exists())
        .expect("a free name")
}

/// Writes each file into a new folder `folder` inside `parent`; returns the folder made
pub fn write_each(parent: &Path, folder: &str, files: &[NamedText]) -> Result<PathBuf> {
    let dir = free(parent, &safe_name(folder));
    std::fs::create_dir(&dir).context("make the folder")?;
    for f in files {
        let mut name = safe_name(&f.name);
        if !name.to_ascii_lowercase().ends_with(".md") {
            name.push_str(".md");
        }
        std::fs::write(free(&dir, &name), &f.text).context("write a file")?;
    }
    Ok(dir)
}

/// Saves one Markdown file where the person says; returns its name, or None when they closed
/// the dialog
#[tauri::command]
pub async fn copy_save_file(app: tauri::AppHandle, name: String, text: String) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let mut name = safe_name(&name);
    if !name.to_ascii_lowercase().ends_with(".md") {
        name.push_str(".md");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let Some(path) = app
            .dialog()
            .file()
            .set_title("Save as a Markdown file")
            .set_file_name(&name)
            .add_filter("Markdown", &["md"])
            .blocking_save_file()
            .and_then(|p| p.into_path().ok())
        else {
            return Ok(None);
        };
        std::fs::write(&path, text).map_err(|_| {
            eprintln!("copy: a file could not be saved");
            "The file could not be saved there. Choose another place.".to_string()
        })?;
        Ok(path.file_name().map(|n| n.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Saves a file for each meeting in a new folder inside the folder the person picks; returns the
/// new folder's name, or None when they closed the dialog
#[tauri::command]
pub async fn copy_save_each(app: tauri::AppHandle, folder: String, files: Vec<NamedText>) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    tauri::async_runtime::spawn_blocking(move || {
        let Some(parent) = app
            .dialog()
            .file()
            .set_title("Choose where the new folder goes")
            .blocking_pick_folder()
            .and_then(|p| p.into_path().ok())
        else {
            return Ok(None);
        };
        let made = write_each(&parent, &folder, &files).map_err(|_| {
            eprintln!("copy: the files could not be saved");
            "The files could not be saved there. Choose another place.".to_string()
        })?;
        Ok(made.file_name().map(|n| n.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_keep_to_what_every_system_takes() {
        assert_eq!(safe_name("../Pond: plan?"), "Pond plan");
        assert_eq!(safe_name("a/b\\c"), "a b c");
        assert_eq!(safe_name("   "), "Meeting");
        assert_eq!(safe_name(&"x".repeat(200)).len(), 80);
    }

    #[test]
    fn each_meeting_goes_in_a_new_folder_and_nothing_is_written_over() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("Garden Club")).unwrap();
        let files = vec![
            NamedText {
                name: "2026-11-12 1000 Pond committee.md".into(),
                text: "# Pond committee".into(),
            },
            NamedText {
                name: "2026-11-12 1000 Pond committee.md".into(),
                text: "# Pond committee, again".into(),
            },
            NamedText {
                name: "../escape".into(),
                text: "x".into(),
            },
        ];
        let made = write_each(dir.path(), "Garden Club", &files).unwrap();
        assert_eq!(made, dir.path().join("Garden Club 2"), "the folder already there is left alone");
        let mut names: Vec<String> = std::fs::read_dir(&made)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        assert_eq!(
            names,
            vec![
                "2026-11-12 1000 Pond committee 2.md",
                "2026-11-12 1000 Pond committee.md",
                "escape.md"
            ]
        );
        assert!(!dir.path().join("escape.md").exists());
        assert_eq!(
            std::fs::read_to_string(made.join("2026-11-12 1000 Pond committee 2.md")).unwrap(),
            "# Pond committee, again"
        );
    }
}
