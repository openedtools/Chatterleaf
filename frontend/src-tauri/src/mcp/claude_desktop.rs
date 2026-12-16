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
    /// A settings file could not be written.
    NotSaved,
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unreadable => "Claude Desktop's settings file could not be read, so it was left as it is. Fix or remove it in Claude Desktop, then try again.",
            Self::NotSaved => "Claude Desktop's settings could not all be saved. Quit Claude Desktop, then try again.",
        })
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
    /// Current in some of Claude Desktop's settings files and missing from others.
    Partial,
}

const FILE: &str = "claude_desktop_config.json";

/// Every settings file Claude Desktop may read on this computer.
pub fn config_paths() -> Vec<PathBuf> {
    #[cfg(target_os = "linux")]
    let base = dirs::config_dir();
    // macOS: ~/Library/Application Support; Windows: %APPDATA%
    #[cfg(not(target_os = "linux"))]
    let base = dirs::data_dir();
    let Some(base) = base else { return Vec::new() };
    if cfg!(target_os = "windows") {
        return windows_config_paths(&base, dirs::data_local_dir().as_deref());
    }
    vec![base.join("Claude").join(FILE)]
}

/// On Windows the folder depends on how Claude Desktop was installed, and more than one can be left
/// behind, with nothing in them that says which one is in use. So every one that exists is returned;
/// an entry in a file Claude does not read does no harm. Without any, the usual one, ready for Claude.
/// * `%APPDATA%\Claude`: the usual place
/// * `%LOCALAPPDATA%\Claude-Data\claude_<id>`: where an installed package (MSIX) was seen to keep it
/// * `%LOCALAPPDATA%\Packages\Claude_<id>\LocalCache\Roaming\Claude`: where Windows redirects
///   a package's `%APPDATA%`
fn windows_config_paths(roaming: &Path, local: Option<&Path>) -> Vec<PathBuf> {
    let usual = roaming.join("Claude");
    let mut folders = vec![usual.clone()];
    if let Some(local) = local {
        folders.extend(claude_packages(&local.join("Claude-Data")));
        let redirected = Path::new("LocalCache").join("Roaming").join("Claude");
        folders.extend(claude_packages(&local.join("Packages")).into_iter().map(|dir| dir.join(&redirected)));
    }
    folders.retain(|dir| dir.is_dir());
    if folders.is_empty() {
        folders.push(usual);
    }
    folders.into_iter().map(|dir| dir.join(FILE)).collect()
}

/// What is in `dir` under a Claude package's name (`Claude_<id>`, in any case), in a steady order.
fn claude_packages(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut found: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().to_lowercase().starts_with("claude_"))
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

/// The state over every settings file: connected only when all of them start this copy of Chatterleaf.
pub fn state_in(paths: &[PathBuf], command: &str) -> Result<EntryState, ConfigError> {
    let mut states = Vec::new();
    for (_, text) in read_all(paths)? {
        states.push(state(text.as_deref(), command)?);
    }
    Ok(if states.contains(&EntryState::Stale) {
        EntryState::Stale
    } else if !states.contains(&EntryState::Current) {
        EntryState::Absent
    } else if states.contains(&EntryState::Absent) {
        EntryState::Partial
    } else {
        EntryState::Current
    })
}

/// The first settings file that cannot be read, so the person can be told which one it is.
pub fn unreadable_in(paths: &[PathBuf]) -> Option<&PathBuf> {
    paths.iter().find(|p| !matches!(read(p).map(|text| parse(text.as_deref()).is_ok()), Ok(true)))
}

/// Adds or updates Chatterleaf's entry in every settings file. If any of them cannot be read, none is changed.
pub fn add_to(paths: &[PathBuf], command: &str) -> Result<(), ConfigError> {
    let mut changes = Vec::new();
    for (path, text) in read_all(paths)? {
        // A file that is already right is left untouched
        if state(text.as_deref(), command)? != EntryState::Current {
            changes.push((path, with_entry(text.as_deref(), command)?));
        }
    }
    save_all(changes)
}

/// Repairs every settings file whose entry starts a copy that is gone. Returns how many were
/// repaired and how many could not be saved.
pub fn repair_in(paths: &[PathBuf], command: &str) -> (usize, usize) {
    let mut done = (0, 0);
    for path in paths {
        let Ok(text) = read(path) else { continue };
        let Some(fixed) = repaired_entry(text.as_deref(), command, |old| Path::new(old).exists()) else { continue };
        match save(path, &fixed) {
            Ok(()) => done.0 += 1,
            Err(_) => done.1 += 1,
        }
    }
    done
}

/// Takes Chatterleaf's entry out of every settings file. If any of them cannot be read, none is changed.
pub fn remove_from(paths: &[PathBuf]) -> Result<(), ConfigError> {
    let mut changes = Vec::new();
    for (path, text) in read_all(paths)? {
        if let Some(text) = without_entry(text.as_deref())? {
            changes.push((path, text));
        }
    }
    save_all(changes)
}

fn read_all(paths: &[PathBuf]) -> Result<Vec<(&PathBuf, Option<String>)>, ConfigError> {
    // No permission, or not UTF-8, counts as unreadable too
    paths.iter().map(|p| read(p).map(|text| (p, text)).map_err(|_| ConfigError::Unreadable)).collect()
}

/// Tries every file, so one that cannot be written does not hold back the others.
fn save_all(changes: Vec<(&PathBuf, String)>) -> Result<(), ConfigError> {
    let failed = changes.iter().filter(|(path, text)| save(path, text).is_err()).count();
    if failed > 0 { Err(ConfigError::NotSaved) } else { Ok(()) }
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
    fn every_settings_file_is_repaired_even_beside_one_that_cannot_be_read() {
        let dir = tempfile::tempdir().unwrap();
        let files: Vec<PathBuf> = ["broken", "usual", "package", "empty"].iter().map(|d| dir.path().join(d).join(FILE)).collect();
        let gone = with_entry(None, &dir.path().join("Quire/quire.exe").to_string_lossy()).unwrap();
        for (file, text) in files.iter().zip(["not json", &gone, &gone, "{}"]) {
            save(file, text).unwrap();
        }
        assert_eq!(repair_in(&files, CMD), (2, 0));
        assert_eq!(read(&files[0]).unwrap().unwrap(), "not json");
        for file in &files[1..3] {
            assert_eq!(state(read(file).unwrap().as_deref(), CMD).unwrap(), EntryState::Current);
        }
        assert_eq!(read(&files[3]).unwrap().unwrap(), "{}");
        assert_eq!(repair_in(&files, CMD), (0, 0));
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

    /// A made-up Windows profile: (roaming, local) app data folders.
    fn windows_profile(root: &Path) -> (PathBuf, PathBuf) {
        let (roaming, local) = (root.join("Roaming"), root.join("Local"));
        std::fs::create_dir_all(&roaming).unwrap();
        std::fs::create_dir_all(&local).unwrap();
        (roaming, local)
    }

    #[test]
    fn windows_without_claude_uses_the_usual_place() {
        let dir = tempfile::tempdir().unwrap();
        let (roaming, local) = windows_profile(dir.path());
        let usual = vec![roaming.join("Claude").join(FILE)];
        assert_eq!(windows_config_paths(&roaming, Some(&local)), usual);
        assert_eq!(windows_config_paths(&roaming, None), usual);
    }

    #[test]
    fn windows_finds_the_folder_a_packaged_claude_reads() {
        let dir = tempfile::tempdir().unwrap();
        let (roaming, local) = windows_profile(dir.path());
        let data = local.join("Claude-Data").join("claude_abc123");
        let store = local.join("Packages").join("Claude_abc123").join("LocalCache").join("Roaming").join("Claude");
        for folder in [&data, &store, &local.join("Claude-Data").join("other"), &local.join("Packages").join("Claude_empty")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        std::fs::write(local.join("Claude-Data").join("claude_notes.txt"), "a file, not a folder").unwrap();
        assert_eq!(windows_config_paths(&roaming, Some(&local)), vec![data.join(FILE), store.join(FILE)]);

        // The usual folder is there too (an older install, or an earlier version): it is kept up to date as well
        let usual = roaming.join("Claude");
        std::fs::create_dir_all(&usual).unwrap();
        assert_eq!(
            windows_config_paths(&roaming, Some(&local)),
            vec![usual.join(FILE), data.join(FILE), store.join(FILE)]
        );
    }

    #[test]
    fn an_entry_only_in_the_place_claude_does_not_read_is_not_connected() {
        let dir = tempfile::tempdir().unwrap();
        let (roaming, local) = windows_profile(dir.path());
        let usual = roaming.join("Claude").join(FILE);
        let data = local.join("Claude-Data").join("claude_abc123").join(FILE);
        save(&usual, &with_entry(None, CMD).unwrap()).unwrap();
        save(&data, r#"{"preferences":{"a":1}}"#).unwrap();

        let paths = windows_config_paths(&roaming, Some(&local));
        assert_eq!(state_in(&paths, CMD).unwrap(), EntryState::Partial);

        add_to(&paths, CMD).unwrap();
        assert_eq!(state_in(&paths, CMD).unwrap(), EntryState::Current);
        let value: Value = serde_json::from_str(&read(&data).unwrap().unwrap()).unwrap();
        assert_eq!(value["preferences"]["a"], 1);
        assert_eq!(value["mcpServers"][ENTRY], entry(CMD));

        remove_from(&paths).unwrap();
        assert_eq!(state_in(&paths, CMD).unwrap(), EntryState::Absent);
        assert!(!read(&usual).unwrap().unwrap().contains("--mcp"));
        assert!(!read(&data).unwrap().unwrap().contains("--mcp"));
    }

    #[test]
    fn one_unreadable_file_means_no_file_is_changed() {
        let dir = tempfile::tempdir().unwrap();
        let (good, bad) = (dir.path().join("good.json"), dir.path().join("bad.json"));
        std::fs::write(&good, "{}").unwrap();
        std::fs::write(&bad, "{not json").unwrap();
        let paths = [good.clone(), bad.clone()];
        assert_eq!(state_in(&paths, CMD), Err(ConfigError::Unreadable));
        assert_eq!(unreadable_in(&paths), Some(&bad));
        assert_eq!(unreadable_in(&paths[..1]), None);
        assert_eq!(add_to(&paths, CMD), Err(ConfigError::Unreadable));
        assert_eq!(remove_from(&paths), Err(ConfigError::Unreadable));
        assert_eq!(read(&good).unwrap().as_deref(), Some("{}"));
        assert_eq!(read(&bad).unwrap().as_deref(), Some("{not json"));
    }

    #[test]
    fn a_file_that_is_already_right_is_not_rewritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        let compact = serde_json::to_string(&json!({ "mcpServers": { ENTRY: entry(CMD) } })).unwrap();
        std::fs::write(&path, &compact).unwrap();
        add_to(&[path.clone()], CMD).unwrap();
        assert_eq!(read(&path).unwrap(), Some(compact));
    }

    #[test]
    fn one_file_that_cannot_be_saved_does_not_hold_back_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let (blocked, good) = (dir.path().join("blocked.json"), dir.path().join("good.json"));
        for path in [&blocked, &good] {
            std::fs::write(path, with_entry(None, CMD).unwrap()).unwrap();
        }
        // A folder where the staging file goes makes the write fail on every system
        std::fs::create_dir(blocked.with_extension("json.quire-tmp")).unwrap();
        let paths = [blocked.clone(), good.clone()];
        assert_eq!(remove_from(&paths), Err(ConfigError::NotSaved));
        assert!(read(&blocked).unwrap().unwrap().contains("--mcp"));
        assert!(!read(&good).unwrap().unwrap().contains("--mcp"));
        // Claude may still start Chatterleaf, so this must not read as "not connected"
        assert_eq!(state_in(&paths, CMD).unwrap(), EntryState::Partial);
    }

    #[test]
    fn an_old_entry_in_any_file_asks_for_an_update() {
        let dir = tempfile::tempdir().unwrap();
        let paths = [dir.path().join("a.json"), dir.path().join("b.json"), dir.path().join("missing.json")];
        save(&paths[0], &with_entry(None, CMD).unwrap()).unwrap();
        save(&paths[1], &with_entry(None, "/old/place/quire").unwrap()).unwrap();
        assert_eq!(state_in(&paths, CMD).unwrap(), EntryState::Stale);
        add_to(&paths, CMD).unwrap();
        assert_eq!(state_in(&paths, CMD).unwrap(), EntryState::Current);
    }
}
