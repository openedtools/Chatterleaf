//! Tauri commands for "Connect to Claude" (spec F-MCP-2). Nothing is written until the person
//! clicks Add or Remove.

use serde::Serialize;
use std::path::PathBuf;

use super::claude_desktop::{self, EntryState};

#[derive(Debug, Serialize)]
pub struct ConnectorStatus {
    /// absent, current, stale, partial (in some settings files only), or unreadable
    pub state: String,
    /// The command another assistant runs to start the connector.
    pub command: String,
    /// The settings file that could not be read, when the state is unreadable.
    pub unreadable_file: Option<String>,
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
        Ok(EntryState::Partial) => "partial",
        // Shown as unreadable and left alone
        Err(_) => "unreadable",
    };
    let unreadable_file = claude_desktop::unreadable_in(paths).map(|p| p.to_string_lossy().into_owned());
    ConnectorStatus { state: state.into(), command, unreadable_file, claude_desktop_found }
}

/// At start-up: keeps a connection the person made working after the app moved (spec F-MCP-2).
pub fn repair_connection() {
    let Ok(command) = this_program() else { return };
    // Each settings file on its own: one that cannot be read does not keep the others broken
    let (repaired, failed) = claude_desktop::repair_in(&claude_desktop::config_paths(), &command);
    if repaired + failed > 0 {
        log::info!("Claude connector: the copy it started is gone; {repaired} settings file(s) now start this one, {failed} could not be saved");
    }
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
    log::info!("Claude connector: entry is in Claude Desktop's settings ({} files)", paths.len());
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
