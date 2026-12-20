//! Copies saved as files (plan AE5b): one Markdown file through the system's save dialog, or a
//! file for each meeting in a new folder inside the folder the person picks. The window makes
//! the text; the core only asks where and writes it, never over a file that is already there
//! unless the person chose that file in the save dialog (new files are made with `create_new`,
//! so nothing appearing meanwhile is written over). A place inside the vault folder is refused,
//! as the earlier app refuses it: those files belong to sync.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct NamedText {
    pub name: String,
    pub text: String,
}

/// Names Windows keeps for devices, whatever the extension
const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4",
    "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// A file or folder name with nothing a system refuses, at most 80 characters, never hidden, never
/// ending in a dot or a space, never one of Windows' device names
pub fn safe_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let cleaned: String = cleaned.trim_start_matches('.').chars().take(80).collect();
    let mut cleaned = cleaned.trim_end_matches(['.', ' ']).trim().to_string();
    if cleaned.is_empty() {
        return "Meeting".into();
    }
    let stem = cleaned.split('.').next().unwrap_or_default().trim();
    if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(stem)) {
        cleaned.insert_str(stem.len(), " meeting");
    }
    cleaned
}

/// `name`, or "name 2", "name 3"... (before the extension)
fn numbered(name: &str, n: usize) -> String {
    if n < 2 {
        return name.to_string();
    }
    match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => format!("{s} {n}.{e}"),
        _ => format!("{name} {n}"),
    }
}

/// Makes a new folder `name` in `parent`, or "name 2" and so on when one is there
fn new_folder(parent: &Path, name: &str) -> Result<PathBuf> {
    for n in 1..=999 {
        let dir = parent.join(numbered(name, n));
        match std::fs::create_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).context("make the folder"),
        }
    }
    anyhow::bail!("no free folder name")
}

/// Writes a new file `name` in `dir`, or "name 2" and so on: never over one already there
fn new_file(dir: &Path, name: &str, text: &str) -> Result<()> {
    use std::io::Write;
    for n in 1..=999 {
        let path = dir.join(numbered(name, n));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => return f.write_all(text.as_bytes()).context("write a file"),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e).context("write a file"),
        }
    }
    anyhow::bail!("no free file name")
}

/// Writes each file into a new folder `folder` inside `parent`; returns the folder made
pub fn write_each(parent: &Path, folder: &str, files: &[NamedText]) -> Result<PathBuf> {
    let dir = new_folder(parent, &safe_name(folder))?;
    for f in files {
        let mut name = safe_name(&f.name);
        if !name.to_ascii_lowercase().ends_with(".md") {
            name.push_str(".md");
        }
        new_file(&dir, &name, &f.text)?;
    }
    Ok(dir)
}

/// Said when the place chosen is inside the vault folder
pub const IN_VAULT: &str = "Choose a place outside the vault folder, so the files do not get mixed up with synced meetings.";

/// Refuses `place` when it is the vault folder or inside it
pub fn outside_vault(place: &Path, vault: Option<&Path>) -> std::result::Result<(), String> {
    let Some(vault) = vault else { return Ok(()) };
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if real(place).starts_with(real(vault)) {
        return Err(IN_VAULT.into());
    }
    Ok(())
}

impl crate::library::Library {
    /// The vault folder the earlier app syncs meetings into, when one is set (`vault_settings`).
    /// AE5c's sync settings may take this over; the refusal stays the same.
    pub async fn vault_folder(&self) -> Option<PathBuf> {
        let pool = self.writer().await.ok()?;
        let row: Option<(Option<String>,)> = sqlx::query_as("SELECT folder FROM vault_settings WHERE id = 1 AND enabled = 1")
            .fetch_optional(pool)
            .await
            .ok()?;
        row.and_then(|r| r.0).filter(|f| !f.trim().is_empty()).map(PathBuf::from)
    }
}

async fn vault_of(state: &tauri::State<'_, crate::State>) -> Option<PathBuf> {
    match state.0.as_ref() {
        Ok(library) => library.vault_folder().await,
        Err(_) => None,
    }
}

/// Saves one Markdown file where the person says; returns its name, or None when they closed
/// the dialog
#[tauri::command]
pub async fn copy_save_file(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::State>,
    name: String,
    text: String,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let vault = vault_of(&state).await;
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
        outside_vault(path.parent().unwrap_or(&path), vault.as_deref())?;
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
pub async fn copy_save_each(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::State>,
    folder: String,
    files: Vec<NamedText>,
) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let vault = vault_of(&state).await;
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
        outside_vault(&parent, vault.as_deref())?;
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
        assert_eq!(safe_name("Pond plan. . "), "Pond plan");
        assert_eq!(safe_name("con"), "con meeting");
        assert_eq!(safe_name("LPT1.md"), "LPT1 meeting.md");
        assert_eq!(safe_name("Console notes.md"), "Console notes.md");
    }

    #[test]
    fn a_place_inside_the_vault_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("Vault");
        std::fs::create_dir_all(vault.join("Meetings")).unwrap();
        assert_eq!(outside_vault(&vault.join("Meetings"), Some(&vault)), Err(IN_VAULT.into()));
        assert_eq!(outside_vault(&vault, Some(&vault)), Err(IN_VAULT.into()));
        assert_eq!(outside_vault(dir.path(), Some(&vault)), Ok(()));
        assert_eq!(outside_vault(&vault, None), Ok(()));
    }

    #[tokio::test]
    async fn the_vault_folder_is_read_where_the_earlier_app_keeps_it() {
        let (_dir, path) = crate::recording::db::tests::sample_library().await;
        let library = crate::library::Library::open(&path).await.unwrap();
        assert_eq!(library.vault_folder().await, None);
        let pool = crate::recording::db::tests::raw(&path).await;
        sqlx::query("INSERT INTO vault_settings (id, enabled, folder) VALUES (1, 1, '/fictional/Vault')")
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(library.vault_folder().await, Some(PathBuf::from("/fictional/Vault")));
        // Sync turned off: the folder is only a remembered choice
        sqlx::query("UPDATE vault_settings SET enabled = 0").execute(&pool).await.unwrap();
        assert_eq!(library.vault_folder().await, None);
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
