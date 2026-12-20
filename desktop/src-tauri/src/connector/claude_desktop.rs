//! Claude Desktop's settings file (`claude_desktop_config.json`): adding, checking and removing
//! this app's entry, `"quire": {"command": <this program>, "args": ["--mcp"]}` under
//! `mcpServers`, the same entry the earlier app writes. Every other setting and server stays as
//! it is, a file that cannot be read is never replaced, and a file is saved whole.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

pub const ENTRY: &str = "quire";
const FILE: &str = "claude_desktop_config.json";

#[derive(Debug, PartialEq)]
pub enum Trouble {
    Unreadable,
    NotSaved,
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Trouble::Unreadable => "Claude Desktop's settings file could not be read, so it was left as it is. Fix or remove it in Claude Desktop, then try again.",
            Trouble::NotSaved => "Claude Desktop's settings could not all be saved. Quit Claude Desktop, then try again.",
        })
    }
}

/// How this app's entry stands in Claude Desktop's settings
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    Absent,
    Current,
    /// Starts another copy of the app, or with other arguments
    Stale,
    /// In some of Claude Desktop's settings files, not all (Windows store installs)
    Partial,
}

/// The entry for `command`; `env` only for a development build, which names its own data folder
pub fn entry(command: &str, env: Option<&Map<String, Value>>) -> Value {
    let mut e = json!({ "command": command, "args": [super::FLAG] });
    if let Some(env) = env {
        e["env"] = Value::Object(env.clone());
    }
    e
}

fn parse(text: Option<&str>) -> Result<Map<String, Value>, Trouble> {
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else { return Ok(Map::new()) };
    match serde_json::from_str::<Value>(text.strip_prefix('\u{feff}').unwrap_or(text)) {
        Ok(Value::Object(map)) if matches!(map.get("mcpServers"), None | Some(Value::Object(_))) => Ok(map),
        _ => Err(Trouble::Unreadable),
    }
}

fn out(map: Map<String, Value>) -> String {
    serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_default() + "\n"
}

pub fn with_entry(text: Option<&str>, wanted: &Value) -> Result<String, Trouble> {
    let mut map = parse(text)?;
    if let Value::Object(servers) = map.entry("mcpServers").or_insert_with(|| json!({})) {
        servers.insert(ENTRY.into(), wanted.clone());
    }
    Ok(out(map))
}

/// The file without this app's entry, or None when it had none
pub fn without_entry(text: Option<&str>) -> Result<Option<String>, Trouble> {
    let mut map = parse(text)?;
    let removed = match map.get_mut("mcpServers") {
        Some(Value::Object(s)) => s.remove(ENTRY).is_some(),
        _ => false,
    };
    Ok(removed.then(|| out(map)))
}

pub fn standing(text: Option<&str>, wanted: &Value) -> Result<Standing, Trouble> {
    Ok(match parse(text)?.get("mcpServers").and_then(|s| s.get(ENTRY)) {
        None => Standing::Absent,
        Some(found) if found == wanted => Standing::Current,
        Some(_) => Standing::Stale,
    })
}

/// When the entry starts a copy of the app that is no longer there (the app moved or updated),
/// the file brought up to date; never adds an entry the person did not ask for
pub fn repaired(text: Option<&str>, wanted: &Value, exists: impl Fn(&str) -> bool) -> Option<String> {
    if standing(text, wanted).ok()? != Standing::Stale {
        return None;
    }
    let map = parse(text).ok()?;
    let old = map.get("mcpServers")?.get(ENTRY)?.get("command")?.as_str()?;
    if Some(old) == wanted["command"].as_str() || exists(old) {
        return None;
    }
    with_entry(text, wanted).ok()
}

/// Where Claude Desktop keeps its settings on this computer. On Windows the store version keeps
/// them in a package folder, so every one found counts.
pub fn usual_places() -> Vec<PathBuf> {
    let base = if cfg!(target_os = "linux") { dirs::config_dir() } else { dirs::data_dir() };
    let Some(base) = base else { return Vec::new() };
    if cfg!(windows) {
        return windows_places(&base, dirs::data_local_dir().as_deref());
    }
    vec![base.join("Claude").join(FILE)]
}

fn windows_places(roaming: &Path, local: Option<&Path>) -> Vec<PathBuf> {
    let usual = roaming.join("Claude");
    let mut dirs = vec![usual.clone()];
    if let Some(local) = local {
        dirs.extend(packages(&local.join("Claude-Data")));
        dirs.extend(packages(&local.join("Packages")).into_iter().map(|d| d.join("LocalCache").join("Roaming").join("Claude")));
    }
    dirs.retain(|d| d.is_dir());
    if dirs.is_empty() {
        dirs.push(usual);
    }
    dirs.into_iter().map(|d| d.join(FILE)).collect()
}

fn packages(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> =
        std::fs::read_dir(dir).map(|rd| rd.flatten().filter(|e| e.file_name().to_string_lossy().to_lowercase().starts_with("claude_")).map(|e| e.path()).collect()).unwrap_or_default();
    found.sort();
    found
}

fn read(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::read_to_string(path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Saved through `<file>.json.quire-tmp`, then renamed, as the earlier app does
fn save(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let staging = path.with_extension("json.quire-tmp");
    std::fs::write(&staging, text)?;
    std::fs::rename(&staging, path)
}

fn read_all(paths: &[PathBuf]) -> Result<Vec<(&PathBuf, Option<String>)>, Trouble> {
    paths.iter().map(|p| read(p).map(|t| (p, t)).map_err(|_| Trouble::Unreadable)).collect()
}

fn save_all(changes: Vec<(&PathBuf, String)>) -> Result<(), Trouble> {
    if changes.iter().filter(|(p, t)| save(p, t).is_err()).count() > 0 {
        Err(Trouble::NotSaved)
    } else {
        Ok(())
    }
}

pub fn standing_in(paths: &[PathBuf], wanted: &Value) -> Result<Standing, Trouble> {
    let mut all = Vec::new();
    for (_, text) in read_all(paths)? {
        all.push(standing(text.as_deref(), wanted)?);
    }
    Ok(if all.contains(&Standing::Stale) {
        Standing::Stale
    } else if !all.contains(&Standing::Current) {
        Standing::Absent
    } else if all.contains(&Standing::Absent) {
        Standing::Partial
    } else {
        Standing::Current
    })
}

pub fn unreadable_in(paths: &[PathBuf]) -> Option<&PathBuf> {
    paths.iter().find(|p| !read(p).is_ok_and(|t| parse(t.as_deref()).is_ok()))
}

pub fn add_to(paths: &[PathBuf], wanted: &Value) -> Result<(), Trouble> {
    let mut changes = Vec::new();
    for (path, text) in read_all(paths)? {
        if standing(text.as_deref(), wanted)? != Standing::Current {
            changes.push((path, with_entry(text.as_deref(), wanted)?));
        }
    }
    save_all(changes)
}

pub fn remove_from(paths: &[PathBuf]) -> Result<(), Trouble> {
    let mut changes = Vec::new();
    for (path, text) in read_all(paths)? {
        if let Some(t) = without_entry(text.as_deref())? {
            changes.push((path, t));
        }
    }
    save_all(changes)
}

/// (repaired, could not be saved)
pub fn repair_in(paths: &[PathBuf], wanted: &Value) -> (usize, usize) {
    let mut done = (0, 0);
    for path in paths {
        let Ok(text) = read(path) else { continue };
        let Some(fixed) = repaired(text.as_deref(), wanted, |old| Path::new(old).exists()) else { continue };
        match save(path, &fixed) {
            Ok(()) => done.0 += 1,
            Err(_) => done.1 += 1,
        }
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    const CMD: &str = "/Applications/Chatterleaf.app/Contents/MacOS/chatterleaf";

    fn wanted() -> Value {
        entry(CMD, None)
    }

    #[test]
    fn the_entry_is_the_earlier_apps() {
        assert_eq!(wanted(), json!({ "command": CMD, "args": ["--mcp"] }));
        for empty in [None, Some(""), Some(" \n")] {
            let text = with_entry(empty, &wanted()).unwrap();
            let v: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(v["mcpServers"].as_object().unwrap().len(), 1);
            assert!(text.ends_with("}\n"));
        }
    }

    #[test]
    fn other_servers_and_settings_stay() {
        let before = r#"{"globalShortcut":"Ctrl+Space","mcpServers":{"notes":{"command":"notes-server","env":{"A":"1"}}}}"#;
        let v: Value = serde_json::from_str(&with_entry(Some(before), &wanted()).unwrap()).unwrap();
        assert_eq!(v["globalShortcut"], "Ctrl+Space");
        assert_eq!(v["mcpServers"]["notes"]["env"]["A"], "1");
        let gone: Value = serde_json::from_str(&without_entry(Some(&v.to_string())).unwrap().unwrap()).unwrap();
        assert!(gone["mcpServers"]["notes"].is_object() && gone["mcpServers"].get(ENTRY).is_none());
        assert_eq!(without_entry(Some(before)).unwrap(), None, "nothing to remove, nothing written");
    }

    #[test]
    fn a_broken_file_is_never_replaced() {
        for broken in ["{not json", "[1]", r#"{"mcpServers": []}"#] {
            assert_eq!(with_entry(Some(broken), &wanted()), Err(Trouble::Unreadable));
            assert_eq!(without_entry(Some(broken)), Err(Trouble::Unreadable));
        }
        assert!(with_entry(Some("\u{feff}{}"), &wanted()).is_ok());
    }

    #[test]
    fn only_an_entry_to_a_missing_copy_is_repaired() {
        let moved = r#"{"mcpServers":{"other":{"command":"x"},"quire":{"command":"/gone/quire","args":["--mcp"]}}}"#;
        assert_eq!(standing(Some(moved), &wanted()).unwrap(), Standing::Stale);
        let fixed = repaired(Some(moved), &wanted(), |_| false).unwrap();
        assert_eq!(standing(Some(&fixed), &wanted()).unwrap(), Standing::Current);
        assert!(repaired(Some(moved), &wanted(), |_| true).is_none(), "another copy that is still there is left alone");
        assert!(repaired(Some(r#"{"mcpServers":{}}"#), &wanted(), |_| false).is_none(), "never added unasked");
    }

    #[test]
    fn every_settings_file_counts() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a").join(FILE);
        let b = dir.path().join("b").join(FILE);
        let paths = vec![a.clone(), b.clone()];
        assert_eq!(standing_in(&paths, &wanted()).unwrap(), Standing::Absent);
        add_to(&paths[..1], &wanted()).unwrap();
        assert_eq!(standing_in(&paths, &wanted()).unwrap(), Standing::Partial);
        add_to(&paths, &wanted()).unwrap();
        assert_eq!(standing_in(&paths, &wanted()).unwrap(), Standing::Current);
        std::fs::write(&b, "{broken").unwrap();
        assert_eq!(unreadable_in(&paths), Some(&b));
        assert!(add_to(&paths, &wanted()).is_err());
        remove_from(&paths[..1]).unwrap();
        assert_eq!(standing(read(&a).unwrap().as_deref(), &wanted()).unwrap(), Standing::Absent);
        assert!(!a.with_extension("json.quire-tmp").exists());
    }

    #[test]
    fn windows_store_folders_are_found() {
        let dir = tempfile::tempdir().unwrap();
        let roaming = dir.path().join("Roaming");
        let local = dir.path().join("Local");
        let store = local.join("Packages").join("Claude_abc").join("LocalCache").join("Roaming").join("Claude");
        std::fs::create_dir_all(&store).unwrap();
        assert_eq!(windows_places(&roaming, Some(&local)), vec![store.join(FILE)]);
        assert_eq!(windows_places(&roaming, None), vec![roaming.join("Claude").join(FILE)]);
    }
}
