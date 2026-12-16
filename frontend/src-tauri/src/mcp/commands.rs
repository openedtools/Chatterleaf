//! Tauri commands for "Connect to Claude" (spec F-MCP-2). Nothing is written until the person
//! clicks Add or Remove.

use serde::Serialize;

use super::claude_desktop::{self, EntryState};

#[derive(Debug, Serialize)]
pub struct ConnectorStatus {
    /// absent, current, stale, or unreadable (the settings file could not be read)
    pub state: String,
    /// The command another assistant runs to start the connector.
    pub command: String,
    /// Claude Desktop's settings folder exists, so Claude Desktop is very likely installed.
    pub claude_desktop_found: bool,
}

fn this_program() -> Result<String, String> {
    std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|_| "Could not find where this app is installed.".to_string())
}

fn status_for(command: String) -> Result<ConnectorStatus, String> {
    let path = claude_desktop::config_path().ok_or("Could not find Claude Desktop's settings folder.")?;
    let claude_desktop_found = path.parent().is_some_and(|dir| dir.is_dir());
    // A file that cannot be read (no permission, not UTF-8) is shown as unreadable and left alone
    let Ok(existing) = claude_desktop::read(&path) else {
        return Ok(ConnectorStatus { state: "unreadable".into(), command, claude_desktop_found });
    };
    let state = match claude_desktop::state(existing.as_deref(), &command) {
        Ok(EntryState::Absent) => "absent",
        Ok(EntryState::Current) => "current",
        Ok(EntryState::Stale) => "stale",
        Err(_) => "unreadable",
    };
    Ok(ConnectorStatus { state: state.into(), command, claude_desktop_found })
}

/// At start-up: keeps a connection the person made working after the app moved (spec F-MCP-2).
pub fn repair_connection() {
    let (Ok(command), Some(path)) = (this_program(), claude_desktop::config_path()) else { return };
    let Ok(existing) = claude_desktop::read(&path) else { return };
    if let Some(text) = claude_desktop::repaired_entry(existing.as_deref(), &command, |old| std::path::Path::new(old).exists()) {
        match claude_desktop::save(&path, &text) {
            Ok(()) => log::info!("Claude connector: the entry now starts this copy; the one it named is gone"),
            Err(_) => log::warn!("Claude connector: the entry names a copy that is gone, and could not be saved"),
        }
    }
}

#[tauri::command]
pub async fn api_claude_connector_status() -> Result<ConnectorStatus, String> {
    status_for(this_program()?)
}

#[tauri::command]
pub async fn api_claude_connector_add() -> Result<ConnectorStatus, String> {
    let command = this_program()?;
    let path = claude_desktop::config_path().ok_or("Could not find Claude Desktop's settings folder.")?;
    let existing = claude_desktop::read(&path).map_err(|_| claude_desktop::ConfigError::Unreadable.to_string())?;
    let text = claude_desktop::with_entry(existing.as_deref(), &command).map_err(|e| e.to_string())?;
    claude_desktop::save(&path, &text).map_err(|_| "Could not save Claude Desktop's settings file.".to_string())?;
    log::info!("Claude connector: entry added to Claude Desktop's settings");
    status_for(command)
}

#[tauri::command]
pub async fn api_claude_connector_remove() -> Result<ConnectorStatus, String> {
    let command = this_program()?;
    let path = claude_desktop::config_path().ok_or("Could not find Claude Desktop's settings folder.")?;
    let existing = claude_desktop::read(&path).map_err(|_| claude_desktop::ConfigError::Unreadable.to_string())?;
    if let Some(text) = claude_desktop::without_entry(existing.as_deref()).map_err(|e| e.to_string())? {
        claude_desktop::save(&path, &text).map_err(|_| "Could not save Claude Desktop's settings file.".to_string())?;
        log::info!("Claude connector: entry removed from Claude Desktop's settings");
    }
    status_for(command)
}
