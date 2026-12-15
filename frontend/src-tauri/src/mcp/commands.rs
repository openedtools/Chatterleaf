//! Tauri commands for "Connect to Claude" (spec F-MCP-2). Nothing is written until the person
//! clicks Add or Remove.

use serde::Serialize;
use std::path::PathBuf;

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

fn config_paths() -> Result<Vec<PathBuf>, String> {
    let paths = claude_desktop::config_paths();
    if paths.is_empty() {
        return Err("Could not find Claude Desktop's settings folder.".to_string());
    }
    Ok(paths)
}

fn status_for(paths: &[PathBuf], command: String) -> ConnectorStatus {
    let claude_desktop_found = paths.iter().filter_map(|p| p.parent()).any(|dir| dir.is_dir());
    let state = match claude_desktop::state_in(paths, &command) {
        Ok(EntryState::Absent) => "absent",
        Ok(EntryState::Current) => "current",
        Ok(EntryState::Stale) => "stale",
        // Shown as unreadable and left alone
        Err(_) => "unreadable",
    };
    ConnectorStatus { state: state.into(), command, claude_desktop_found }
}

#[tauri::command]
pub async fn api_claude_connector_status() -> Result<ConnectorStatus, String> {
    Ok(status_for(&config_paths()?, this_program()?))
}

#[tauri::command]
pub async fn api_claude_connector_add() -> Result<ConnectorStatus, String> {
    let command = this_program()?;
    let paths = config_paths()?;
    claude_desktop::add_to(&paths, &command).map_err(|e| e.to_string())?;
    log::info!("Claude connector: entry added to Claude Desktop's settings ({} files)", paths.len());
    Ok(status_for(&paths, command))
}

#[tauri::command]
pub async fn api_claude_connector_remove() -> Result<ConnectorStatus, String> {
    let command = this_program()?;
    let paths = config_paths()?;
    claude_desktop::remove_from(&paths).map_err(|e| e.to_string())?;
    log::info!("Claude connector: entry removed from Claude Desktop's settings");
    Ok(status_for(&paths, command))
}
