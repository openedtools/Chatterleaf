//! The development fence. A development build may write, rename or delete files for sync and the
//! Markdown export only inside its own data folder, whatever a copied library's settings say, so
//! a real vault or export folder is never touched. Every writer in `vault::disk` and `markdown`
//! asks here first; a shipped build sets no fence.

use std::cell::RefCell;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

static FENCE: OnceLock<PathBuf> = OnceLock::new();

thread_local! {
    /// A fence for one test's thread only, so tests running side by side do not meet it
    static THIS_THREAD: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

pub const REFUSED: &str = "This is a development build: it writes only inside its own data folder, so a real library or export folder is never touched.";

/// Sets the fence for the whole app (development builds, once, at start)
pub fn set(data_dir: &Path) {
    if let Some(real) = resolved(data_dir) {
        let _ = FENCE.set(real);
    }
}

/// A fence for the calling thread until the returned value is dropped (tests)
pub fn for_this_thread(data_dir: &Path) -> ThreadFence {
    THIS_THREAD.with(|t| *t.borrow_mut() = resolved(data_dir));
    ThreadFence(())
}

pub struct ThreadFence(());

impl Drop for ThreadFence {
    fn drop(&mut self) {
        THIS_THREAD.with(|t| *t.borrow_mut() = None);
    }
}

fn current() -> Option<PathBuf> {
    THIS_THREAD.with(|t| t.borrow().clone()).or_else(|| FENCE.get().cloned())
}

/// Where a path really is: its deepest existing folder with links resolved, then the rest. None
/// when the rest climbs up (`..`) or nothing of it exists.
fn resolved(path: &Path) -> Option<PathBuf> {
    let mut rest: Vec<&std::ffi::OsStr> = Vec::new();
    let mut base = path;
    loop {
        if let Ok(real) = dunce::canonicalize(base) {
            return Some(rest.iter().rev().fold(real, |p, c| p.join(c)));
        }
        match base.components().next_back()? {
            Component::Normal(name) => rest.push(name),
            _ => return None,
        }
        base = base.parent()?;
    }
}

/// True when this build may write at `path`
pub fn allows(path: &Path) -> bool {
    match current() {
        None => true,
        Some(fence) => resolved(path).is_some_and(|p| p.starts_with(&fence)),
    }
}

/// The same, as an error a writer returns
pub fn check(path: &Path) -> io::Result<()> {
    if allows(path) {
        Ok(())
    } else {
        Err(io::Error::new(io::ErrorKind::PermissionDenied, REFUSED))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_inside_the_fence() {
        let inside = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        assert!(allows(outside.path()), "no fence, no limit");
        let _f = for_this_thread(inside.path());
        assert!(allows(inside.path()));
        assert!(allows(&inside.path().join("Vault/not made yet/x.md")));
        assert!(!allows(outside.path()));
        assert!(!allows(&inside.path().join("../elsewhere")));
        assert!(check(&outside.path().join("x")).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.path(), inside.path().join("link")).unwrap();
            assert!(!allows(&inside.path().join("link/x.md")), "a link out of the fence is outside");
        }
    }
}
