//! "Connect to Claude" (spec F-MCP-2): adds or removes Chatterleaf's entry in Claude Desktop's own
//! settings file, keeping everything else in it. The file is never overwritten when it cannot be
//! read as a JSON object.

use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// The name Chatterleaf's entry has under `mcpServers`. It stays "quire", the app's earlier name, so a
/// connection made before the rename is updated and not doubled.
pub const ENTRY: &str = "quire";

#[derive(Debug, PartialEq)]
pub enum ConfigError {
    /// The file exists but is not a JSON object, or its `mcpServers` is not an object.
    Unreadable,
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Claude Desktop's settings file could not be read, so it was left as it is. Fix or remove it in Claude Desktop, then try again.")
    }
}

/// The entry Claude Desktop needs to start this copy of Chatterleaf as a connector.
pub fn entry(command: &str) -> Value {
    json!({ "command": command, "args": [super::FLAG] })
}

fn parse(existing: Option<&str>) -> Result<Map<String, Value>, ConfigError> {
    let Some(text) = existing.filter(|t| !t.trim().is_empty()) else {
        return Ok(Map::new());
    };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => match map.get("mcpServers") {
            None | Some(Value::Object(_)) => Ok(map),
            Some(_) => Err(ConfigError::Unreadable),
        },
        _ => Err(ConfigError::Unreadable),
    }
}

fn write(map: Map<String, Value>) -> String {
    let mut text = serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_default();
    text.push('\n');
    text
}

/// The file's new text with Chatterleaf's entry added or brought up to date.
pub fn with_entry(existing: Option<&str>, command: &str) -> Result<String, ConfigError> {
    let mut map = parse(existing)?;
    let servers = map.entry("mcpServers").or_insert_with(|| json!({}));
    if let Value::Object(servers) = servers {
        servers.insert(ENTRY.to_string(), entry(command));
    }
    Ok(write(map))
}

/// The file's new text with only Chatterleaf's entry taken out. None when there was nothing to remove.
pub fn without_entry(existing: Option<&str>) -> Result<Option<String>, ConfigError> {
    let mut map = parse(existing)?;
    let removed = match map.get_mut("mcpServers") {
        Some(Value::Object(servers)) => servers.remove(ENTRY).is_some(),
        _ => false,
    };
    Ok(removed.then(|| write(map)))
}

/// The file's new text when Chatterleaf's entry starts a copy that is no longer there, as after the
/// Windows installer moved the app to a folder with its new name. None when there is nothing to
/// repair: no entry, an entry for this copy, or one for another copy that still exists.
pub fn repaired_entry(existing: Option<&str>, command: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
    if state(existing, command).ok()? != EntryState::Stale {
        return None;
    }
    let map = parse(existing).ok()?;
    let old = map.get("mcpServers")?.get(ENTRY)?.get("command")?.as_str()?;
    if old == command || exists(old) {
        return None;
    }
    with_entry(existing, command).ok()
}

/// Whether the file holds Chatterleaf's entry, and whether it starts this copy of Chatterleaf.
pub fn state(existing: Option<&str>, command: &str) -> Result<EntryState, ConfigError> {
    let map = parse(existing)?;
    Ok(match map.get("mcpServers").and_then(|s| s.get(ENTRY)) {
        None => EntryState::Absent,
        Some(found) if *found == entry(command) => EntryState::Current,
        Some(_) => EntryState::Stale,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryState {
    Absent,
    /// Present and starts this copy of Chatterleaf.
    Current,
    /// Present but starts another copy (Chatterleaf moved or was reinstalled elsewhere).
    Stale,
}

/// Claude Desktop's settings file on this computer.
pub fn config_path() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    let base = dirs::config_dir();
    // macOS: ~/Library/Application Support; Windows: %APPDATA%
    #[cfg(not(target_os = "linux"))]
    let base = dirs::data_dir();
    base.map(|dir| dir.join("Claude").join("claude_desktop_config.json"))
}

/// Reads the file, None when it does not exist.
pub fn read(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Writes the file atomically (a staging file, then a rename), creating Claude's folder if needed.
pub fn save(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let staging = path.with_extension("json.quire-tmp");
    std::fs::write(&staging, text)?;
    std::fs::rename(&staging, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: &str = "/Applications/Chatterleaf.app/Contents/MacOS/quire";

    fn servers(text: &str) -> Map<String, Value> {
        serde_json::from_str::<Value>(text).unwrap()["mcpServers"].as_object().unwrap().clone()
    }

    #[test]
    fn a_missing_or_empty_file_gets_only_quires_entry() {
        for existing in [None, Some(""), Some("  \n")] {
            let text = with_entry(existing, CMD).unwrap();
            let servers = servers(&text);
            assert_eq!(servers.len(), 1);
            assert_eq!(servers[ENTRY], json!({ "command": CMD, "args": ["--mcp"] }));
        }
    }

    #[test]
    fn other_servers_and_settings_are_kept() {
        let existing = r#"{"globalShortcut":"Ctrl+Space","mcpServers":{"notes":{"command":"notes-server","env":{"A":"1"}}}}"#;
        let text = with_entry(Some(existing), CMD).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["globalShortcut"], "Ctrl+Space");
        assert_eq!(value["mcpServers"]["notes"], json!({ "command": "notes-server", "env": { "A": "1" } }));
        assert_eq!(value["mcpServers"][ENTRY]["command"], CMD);
    }

    #[test]
    fn an_old_entry_is_brought_up_to_date() {
        let existing = r#"{"mcpServers":{"quire":{"command":"/old/place/quire","args":["--mcp"]}}}"#;
        assert_eq!(state(Some(existing), CMD).unwrap(), EntryState::Stale);
        let text = with_entry(Some(existing), CMD).unwrap();
        assert_eq!(state(Some(&text), CMD).unwrap(), EntryState::Current);
    }

    #[test]
    fn a_connection_to_a_copy_that_is_gone_is_repaired_and_nothing_else_is() {
        let moved = r#"{"mcpServers":{"other":{"command":"x"},"quire":{"command":"C:\\Quire\\quire.exe","args":["--mcp"]}}}"#;
        let fixed = repaired_entry(Some(moved), CMD, |_| false).expect("repaired");
        assert_eq!(state(Some(&fixed), CMD).unwrap(), EntryState::Current);
        assert!(servers(&fixed).contains_key("other"));
        assert_eq!(repaired_entry(Some(moved), CMD, |_| true), None, "another copy that still exists is left alone");
        assert_eq!(repaired_entry(Some(&fixed), CMD, |_| false), None);
        assert_eq!(repaired_entry(Some(r#"{"mcpServers":{}}"#), CMD, |_| false), None, "never added unasked");
        assert_eq!(repaired_entry(None, CMD, |_| false), None);
        assert_eq!(repaired_entry(Some("not json"), CMD, |_| false), None);
    }

    #[test]
    fn an_unreadable_file_is_refused() {
        for bad in ["{not json", "[1,2]", r#"{"mcpServers":[]}"#, "\"text\""] {
            assert_eq!(with_entry(Some(bad), CMD), Err(ConfigError::Unreadable), "{bad}");
            assert_eq!(without_entry(Some(bad)), Err(ConfigError::Unreadable), "{bad}");
        }
    }

    #[test]
    fn a_byte_order_mark_is_accepted() {
        let text = with_entry(Some("\u{feff}{\"mcpServers\":{}}"), CMD).unwrap();
        assert_eq!(servers(&text).len(), 1);
    }

    #[test]
    fn remove_takes_out_only_quire() {
        let existing = with_entry(Some(r#"{"mcpServers":{"notes":{"command":"n"}}}"#), CMD).unwrap();
        let text = without_entry(Some(&existing)).unwrap().expect("something removed");
        let servers = servers(&text);
        assert!(servers.contains_key("notes") && !servers.contains_key(ENTRY));
        assert_eq!(without_entry(Some(&text)).unwrap(), None, "nothing left to remove");
        assert_eq!(without_entry(None).unwrap(), None);
        assert_eq!(state(Some(&text), CMD).unwrap(), EntryState::Absent);
    }

    #[test]
    fn saving_creates_the_folder_and_replaces_the_file_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Claude").join("claude_desktop_config.json");
        assert_eq!(read(&path).unwrap(), None);
        save(&path, "{}\n").unwrap();
        save(&path, "{\"a\":1}\n").unwrap();
        assert_eq!(read(&path).unwrap().as_deref(), Some("{\"a\":1}\n"));
        assert!(!path.with_extension("json.quire-tmp").exists());
    }
}
