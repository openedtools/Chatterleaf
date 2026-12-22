//! Living beside the earlier app, which opens the same library.
//!
//! * Its daily audio check (Windows, `--retention-sweep`) runs only when it can take `app.lock`
//!   in the data folder, which the earlier app holds while it is open. This app holds the same
//!   lock, taken the same way (an exclusive lock on the open file), for as long as it runs, so
//!   that check never sweeps while this app records or sweeps.
//! * Speaker detection and transcribing again happen only inside the earlier app, and it reads the
//!   audio for them without telling anyone; so while it runs, this app deletes no audio at all
//!   (`presence` tells). Its Claude connector (`quire --mcp`), which Claude Desktop keeps
//!   running, is not the app being open.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

/// The earlier app's lock file, in the data folder
pub const APP_LOCK_FILE: &str = "app.lock";

static LOCK: Mutex<Option<File>> = Mutex::new(None);
static HELD: AtomicBool = AtomicBool::new(false);

/// The lock file as found: free (and now taken), held by someone, or not openable at all
pub enum LockState {
    Free(File),
    Held,
    Unopenable(std::io::Error),
}

pub fn lock_state(dir: &Path) -> LockState {
    let opened = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(APP_LOCK_FILE));
    match opened {
        Err(e) => LockState::Unopenable(e),
        Ok(file) => match file.try_lock() {
            Ok(()) => LockState::Free(file),
            Err(_) => LockState::Held,
        },
    }
}

/// Takes the lock if no one holds it
pub fn try_take(dir: &Path) -> Option<File> {
    match lock_state(dir) {
        LockState::Free(file) => Some(file),
        _ => None,
    }
}

/// The lock, waiting up to `wait` while someone holds it (the earlier app restarting after an
/// update lets go a moment later)
pub fn take_within(dir: &Path, wait: Duration) -> LockState {
    let until = std::time::Instant::now() + wait;
    loop {
        match lock_state(dir) {
            LockState::Held if std::time::Instant::now() < until => std::thread::sleep(Duration::from_millis(100)),
            state => return state,
        }
    }
}

/// Keeps a lock this app has already taken until the app ends
pub fn keep(file: File) {
    *LOCK.lock().unwrap_or_else(|p| p.into_inner()) = Some(file);
    HELD.store(true, Ordering::SeqCst);
}

/// Why the lock could not be opened, while it cannot
static LOCK_PROBLEM: Mutex<Option<String>> = Mutex::new(None);

/// Takes the lock now, or as soon as whoever holds it lets go, and keeps it until the app ends
pub fn hold(dir: PathBuf) {
    let _ = std::thread::Builder::new().name("earlier-app-lock".into()).spawn(move || loop {
        let state = lock_state(&dir);
        let problem = match &state {
            LockState::Unopenable(e) => Some(format!("{:?}", e.kind())),
            _ => None,
        };
        *LOCK_PROBLEM.lock().unwrap_or_else(|p| p.into_inner()) = problem;
        if let LockState::Free(file) = state {
            *LOCK.lock().unwrap_or_else(|p| p.into_inner()) = Some(file);
            HELD.store(true, Ordering::SeqCst);
            return;
        }
        std::thread::sleep(Duration::from_secs(5));
    });
}

/// Whether this app holds the lock (false while the earlier app or its check has it)
pub fn held() -> bool {
    HELD.load(Ordering::SeqCst)
}

/// The earlier app's program, as the system lists it
pub const EARLIER_APP: &str = if cfg!(windows) { "quire.exe" } else { "quire" };

/// What can be told about the earlier app
#[derive(Debug, Clone, PartialEq)]
pub enum Presence {
    Closed,
    Open,
    /// It could not be told; the reason holds no paths
    Unknown(String),
}

static SAID_UNKNOWN: AtomicBool = AtomicBool::new(false);

/// Logs a check that could not be made, once per run of the app
fn say_once(why: &str) {
    if !SAID_UNKNOWN.swap(true, Ordering::SeqCst) {
        eprintln!("earlier app: could not tell whether it is open ({why})");
    }
}

/// Whether the earlier app is open. Its lock comes first: while this app does not hold
/// `app.lock`, someone else does. Holding it, a running earlier app (one started after this
/// one, which runs without the lock) is looked for among the processes.
pub fn presence() -> Presence {
    if !held() {
        if let Some(problem) = LOCK_PROBLEM.lock().unwrap_or_else(|p| p.into_inner()).clone() {
            say_once(&problem);
            return Presence::Unknown(format!("the lock file could not be opened ({problem})"));
        }
        return Presence::Open;
    }
    presence_holding_lock(EARLIER_APP)
}

/// Whether the earlier app (a program named `program`) runs, for a caller that holds `app.lock`
/// itself: the closed-app sweep, which takes the lock on its own
pub fn presence_holding_lock(program: &str) -> Presence {
    match running(program) {
        Ok(true) => Presence::Open,
        Ok(false) => Presence::Closed,
        Err(e) => {
            say_once(&e.to_string());
            Presence::Unknown("the running programs could not be listed".into())
        }
    }
}

/// Whether a program of this name runs, leaving out the earlier app's Claude connector
/// (`quire --mcp`), which Claude Desktop keeps running whether the app is open or not, and this
/// very process: a shipped build of this app has the earlier app's program name (AE6)
pub fn running(program: &str) -> std::io::Result<bool> {
    let lines = command_lines(program)?;
    Ok(lines.iter().any(|args| !args.split_whitespace().any(|a| a == "--mcp")))
}

/// The command line of every process with this program name
#[cfg(not(windows))]
fn command_lines(program: &str) -> std::io::Result<Vec<String>> {
    // pgrep exits 0 when a process has exactly this name, 1 when none does
    let found = std::process::Command::new("/usr/bin/pgrep").args(["-x", program]).output()?;
    match found.status.code() {
        Some(0) => {}
        Some(1) => return Ok(Vec::new()),
        _ => return Err(std::io::Error::other("pgrep failed")),
    }
    let mut lines = Vec::new();
    let me = std::process::id().to_string();
    for pid in String::from_utf8_lossy(&found.stdout).split_whitespace().filter(|pid| *pid != me) {
        let args = std::process::Command::new("/bin/ps").args(["-o", "args=", "-p", pid]).output()?;
        let text = String::from_utf8_lossy(&args.stdout).trim().to_string();
        // Gone in between: nothing to count
        if !text.is_empty() {
            lines.push(text);
        }
    }
    Ok(lines)
}

#[cfg(windows)]
fn command_lines(program: &str) -> std::io::Result<Vec<String>> {
    use std::os::windows::process::CommandExt;
    // One bracketed line per process, so one whose command line cannot be read still counts
    // This process left out: a shipped build of this app has the earlier app's program name (AE6)
    let me = std::process::id();
    let script = format!("Get-CimInstance Win32_Process -Filter \"Name='{program}' AND ProcessId <> {me}\" | ForEach-Object {{ '[' + $_.CommandLine + ']' }}");
    let out = std::process::Command::new("powershell").args(["-NoProfile", "-NonInteractive", "-Command", &script]).creation_flags(0x0800_0000).output()?;
    if !out.status.success() {
        return Err(std::io::Error::other("the process list could not be read"));
    }
    Ok(String::from_utf8_lossy(&out.stdout).lines().map(str::trim).filter(|l| l.starts_with('[')).map(|l| l.trim_matches(['[', ']']).to_string()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Right after the earlier app installs an update and restarts, it may still hold its lock
    /// for a moment: the lock is waited for, then kept, rather than refused at once
    #[test]
    fn the_lock_is_waited_for_a_while_and_then_kept() {
        let dir = tempfile::tempdir().unwrap();
        let LockState::Free(theirs) = lock_state(dir.path()) else { panic!("free at first") };
        let letting_go = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(400));
            drop(theirs);
        });
        let LockState::Free(mine) = take_within(dir.path(), Duration::from_secs(5)) else { panic!("taken once let go") };
        letting_go.join().unwrap();
        // Held now: someone else waits in vain
        assert!(matches!(take_within(dir.path(), Duration::from_millis(300)), LockState::Held));
        drop(mine);
        assert!(matches!(take_within(dir.path(), Duration::from_millis(300)), LockState::Free(_)));
    }

    /// Claude Desktop keeps the earlier app's connector (`quire --mcp`) running; that is not the
    /// earlier app being open
    #[cfg(unix)]
    #[test]
    fn the_connector_alone_is_not_the_earlier_app() {
        let dir = tempfile::tempdir().unwrap();
        let name = format!("qfake{}", std::process::id() % 100_000);
        let program = dir.path().join(&name);
        std::os::unix::fs::symlink("/bin/bash", &program).unwrap();
        assert!(!running(&name).unwrap());
        let mut connector = std::process::Command::new(&program).args(["-c", "sleep 30; true", "x", "--mcp"]).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(!running(&name).unwrap(), "only the connector runs");
        let mut app = std::process::Command::new(&program).args(["-c", "sleep 30; true"]).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(running(&name).unwrap(), "the app itself runs");
        let _ = app.kill();
        let _ = connector.kill();
        let _ = (app.wait(), connector.wait());
    }

    /// A shipped build is itself named `quire`: it must never count itself as the earlier app
    #[cfg(unix)]
    #[test]
    fn this_process_is_never_the_earlier_app() {
        let me = std::process::id().to_string();
        let exe = std::env::current_exe().unwrap();
        let full = exe.file_name().unwrap().to_string_lossy().into_owned();
        // The name the system lists this process under (it may be cut short); `-a` lists the
        // asking process's ancestors too, which pgrep otherwise leaves out
        let listed = (1..=full.len()).rev().map(|n| full[..n].to_string()).find(|name| {
            std::process::Command::new("/usr/bin/pgrep").args(["-a", "-x", name]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().any(|p| p == me))
        });
        let name = listed.expect("pgrep lists this test process");
        assert!(command_lines(&name).unwrap().iter().all(|l| !l.contains(&full)), "this process was counted");
    }

    #[test]
    fn a_check_that_cannot_be_made_is_unknown_not_closed() {
        let dir = tempfile::tempdir().unwrap();
        // A file where the data folder should be: the lock cannot be opened
        let file = dir.path().join("not-a-folder");
        std::fs::write(&file, "x").unwrap();
        assert!(matches!(lock_state(&file), LockState::Unopenable(_)));
        assert!(matches!(lock_state(dir.path()), LockState::Free(_)));
    }

    #[test]
    fn the_lock_is_taken_once_and_free_again_when_let_go() {
        let dir = tempfile::tempdir().unwrap();
        let first = try_take(dir.path()).expect("free at first");
        assert!(try_take(dir.path()).is_none(), "the earlier app's check would find it held");
        drop(first);
        // A process another test starts at this moment shares the open file until it begins its
        // own program, so the lock may stay held for a moment
        let freed = (0..50).any(|_| try_take(dir.path()).is_some() || {
            std::thread::sleep(Duration::from_millis(20));
            false
        });
        assert!(freed);
    }
}
