//! Files inside the vault folder, handled as untrusted ground (sync-format.md sections 14 and
//! 15): every path is built from checked parts, no link is ever followed, reads have a size cap,
//! and writes are whole files staged in `_tmp` and renamed into place.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::text;

/// The longest vault folder path allowed, and where Settings starts warning (section 15)
pub const ROOT_REFUSE: usize = 120;
pub const ROOT_WARN: usize = 100;

/// A folder the person chose, checked: absolute, there, a folder, not the top of a disk, and
/// short enough for Windows' path limit. The message is shown as it is and holds no path.
pub fn open_root(folder: &str) -> Result<PathBuf, String> {
    let folder = folder.trim();
    let length = folder.chars().count();
    if length > ROOT_REFUSE {
        return Err(format!("That folder's path is {length} characters long. Choose one under {ROOT_REFUSE}, so every file stays within the Windows path limit."));
    }
    let path = Path::new(folder);
    if folder.is_empty() || !path.is_absolute() {
        return Err("Choose a folder on this computer.".into());
    }
    let real = dunce::canonicalize(path).map_err(|_| "That folder could not be found.".to_string())?;
    if !real.is_dir() {
        return Err("That is not a folder.".into());
    }
    if real.parent().is_none() {
        return Err("Choose a folder, not the top of a disk.".into());
    }
    Ok(real)
}

/// The parts of a path inside the vault, or None for anything that could leave it
pub fn parts(rel: &str) -> Option<Vec<&str>> {
    let parts: Vec<&str> = rel.split('/').collect();
    parts.iter().all(|p| !p.is_empty() && *p != "." && *p != ".." && !p.contains('\\') && !p.contains(':')).then_some(parts)
}

pub fn path_of(root: &Path, rel: &str) -> Option<PathBuf> {
    parts(rel).map(|ps| ps.iter().fold(root.to_path_buf(), |p, c| p.join(c)))
}

/// A real file at `rel` (no link anywhere on the way), read whole if it is at most `limit` bytes
pub fn read_capped(root: &Path, rel: &str, limit: usize) -> Option<Vec<u8>> {
    let ps = parts(rel)?;
    let mut path = root.to_path_buf();
    for (i, p) in ps.iter().enumerate() {
        path.push(p);
        let meta = fs::symlink_metadata(&path).ok()?;
        let last = i + 1 == ps.len();
        if meta.file_type().is_symlink() || (last && !meta.is_file()) || (!last && !meta.is_dir()) {
            return None;
        }
        if last && meta.len() as usize > limit {
            return None;
        }
    }
    fs::read(&path).ok()
}

/// As `read_capped` with the largest limit any vault file has
pub fn read(root: &Path, rel: &str) -> Option<Vec<u8>> {
    read_capped(root, rel, text::SIDECAR_LIMIT)
}

pub fn read_text(root: &Path, rel: &str, limit: usize) -> Option<String> {
    read_capped(root, rel, limit).and_then(|b| String::from_utf8(b).ok())
}

/// Something is at `rel`, readable or not (a file still downloading counts)
pub fn exists(root: &Path, rel: &str) -> bool {
    path_of(root, rel).is_some_and(|p| fs::symlink_metadata(p).is_ok())
}

/// The names in a directory of the vault, sorted; empty when it is not a real directory
pub fn names(root: &Path, dir: &str) -> Vec<String> {
    let path = if dir.is_empty() { Some(root.to_path_buf()) } else { path_of(root, dir) };
    let Some(path) = path else { return Vec::new() };
    if !fs::symlink_metadata(&path).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
        return Vec::new();
    }
    let mut out: Vec<String> = fs::read_dir(path).map(|rd| rd.flatten().filter_map(|e| e.file_name().into_string().ok()).collect()).unwrap_or_default();
    out.sort();
    out
}

/// The top-level directories people see as folders (no reserved or hidden names, no links)
pub fn folder_dirs(root: &Path) -> Vec<String> {
    names(root, "")
        .into_iter()
        .filter(|n| !n.starts_with('_') && !n.starts_with('.'))
        .filter(|n| fs::symlink_metadata(root.join(n)).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()))
        .collect()
}

/// Makes the directories for `rel` and returns where the file goes; refuses a link or a file
/// standing where a directory should be
fn make_parents(root: &Path, rel: &str) -> io::Result<PathBuf> {
    crate::fence::check(root)?;
    let ps = parts(rel).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a vault path"))?;
    let mut dir = root.to_path_buf();
    for p in &ps[..ps.len() - 1] {
        dir.push(p);
        match fs::symlink_metadata(&dir) {
            Ok(m) if m.is_dir() && !m.file_type().is_symlink() => {}
            Ok(_) => return Err(io::Error::new(io::ErrorKind::AlreadyExists, "something else is in the way")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => fs::create_dir(&dir)?,
            Err(e) => return Err(e),
        }
    }
    Ok(dir.join(ps[ps.len() - 1]))
}

/// Writes a whole file: to `_tmp/<random>.part`, flushed, then renamed into place
pub fn write(root: &Path, rel: &str, bytes: &[u8]) -> io::Result<()> {
    let target = make_parents(root, rel)?;
    let staging = make_parents(root, &format!("_tmp/{}.part", &uuid::Uuid::new_v4().simple().to_string()[..16]))?;
    let done = (|| {
        let mut f = fs::OpenOptions::new().write(true).create_new(true).open(&staging)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&staging, &target)
    })();
    if done.is_err() {
        let _ = fs::remove_file(&staging);
    }
    done
}

/// Removes a real file at `rel`; nothing there is not an error
pub fn remove(root: &Path, rel: &str) -> io::Result<()> {
    crate::fence::check(root)?;
    if read(root, rel).is_none() {
        return Ok(());
    }
    match path_of(root, rel) {
        Some(p) => fs::remove_file(p),
        None => Ok(()),
    }
}

/// Removes a directory of the vault if it is empty
pub fn remove_empty(root: &Path, rel: &str) {
    if !crate::fence::allows(root) {
        return;
    }
    if let Some(p) = path_of(root, rel) {
        if fs::symlink_metadata(&p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
            let _ = fs::remove_dir(p);
        }
    }
}

/// A folder renamed only in letter case: its directory moves through `_tmp`, because Windows and
/// macOS see the two names as one
pub fn rename_case(root: &Path, from: &str, to: &str) -> io::Result<()> {
    crate::fence::check(root)?;
    let (Some(a), Some(b)) = (path_of(root, from), path_of(root, to)) else { return Ok(()) };
    if !fs::symlink_metadata(&a).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink()) {
        return Ok(());
    }
    let between = make_parents(root, &format!("_tmp/{}", &uuid::Uuid::new_v4().simple().to_string()[..16]))?;
    fs::rename(&a, &between)?;
    fs::rename(&between, &b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_never_leave_the_vault() {
        for bad in ["../x", "a/../b", "/abs", "a//b", "c:\\x", "a\\b", "", "."] {
            assert!(parts(bad).is_none(), "{bad}");
        }
        assert_eq!(parts("Garden Club/x.md").unwrap(), vec!["Garden Club", "x.md"]);
    }

    #[cfg(unix)]
    #[test]
    fn links_are_never_followed() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.md"), "x").unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("Linked")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("secret.md"), dir.path().join("a.md")).unwrap();
        assert!(read(dir.path(), "Linked/secret.md").is_none());
        assert!(read(dir.path(), "a.md").is_none());
        assert!(write(dir.path(), "Linked/new.md", b"x").is_err());
        assert!(!outside.path().join("new.md").exists());
        assert!(folder_dirs(dir.path()).is_empty());
    }

    #[test]
    fn writes_are_whole_and_staging_is_cleaned() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "A/b.md", b"hello").unwrap();
        assert_eq!(read(dir.path(), "A/b.md").unwrap(), b"hello");
        assert!(names(dir.path(), "_tmp").is_empty());
        assert!(read_capped(dir.path(), "A/b.md", 3).is_none(), "over the limit is not read at all");
        remove(dir.path(), "A/b.md").unwrap();
        remove_empty(dir.path(), "A");
        assert!(!dir.path().join("A").exists());
    }

    #[test]
    fn roots_are_checked() {
        assert!(open_root("relative/path").is_err());
        assert!(open_root(&format!("/{}", "a".repeat(130))).unwrap_err().contains("131"));
        let dir = tempfile::tempdir().unwrap();
        assert!(open_root(&dir.path().to_string_lossy()).is_ok());
    }
}
