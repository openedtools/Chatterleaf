//! The app's log file (plan AE6), where the earlier app keeps its own, so a report reads the same:
//! `~/Library/Logs/com.openedtools.notes/quire.log` on a Mac and
//! `%LOCALAPPDATA%\com.openedtools.notes\logs\quire.log` on Windows, where an installed app has
//! no console. A development build writes `logs/quire.log` inside its own data folder instead, so
//! it never mixes with the real app's.
//!
//! Everything the app writes to its error stream goes into the file (and still to the console when
//! there is one). The app's log lines hold counts, timings and errors only, never meeting text,
//! names or keys (`frontend/scripts/lint/logs.mjs` checks every call). Each start writes the
//! version on its own line first. Past 5 MB the file starts again, keeping the previous one as
//! `quire.log.1`.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};

/// Past this size the log starts again at the next start
pub const MAX_BYTES: u64 = 5 * 1024 * 1024;
const FILE_NAME: &str = "quire.log";

/// Where the log goes: the earlier app's place for a shipped build, the data folder in development
pub fn path(development: bool, data_dir: &Path) -> Option<PathBuf> {
    if development {
        return Some(data_dir.join("logs").join(FILE_NAME));
    }
    #[cfg(target_os = "macos")]
    let dir = dirs::home_dir()?.join("Library/Logs/com.openedtools.notes");
    #[cfg(not(target_os = "macos"))]
    let dir = dirs::data_local_dir()?.join("com.openedtools.notes").join("logs");
    Some(dir.join(FILE_NAME))
}

/// The first line of each run: the version, when and on what
pub fn header(version: &str, now: DateTime<Utc>) -> String {
    format!(
        "Chatterleaf {version} started {} on {} {}\n",
        now.format("%Y-%m-%dT%H:%M:%SZ"),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// Opens the log for adding to, starting a new one past the size limit, and writes the header
pub fn open(path: &Path, version: &str, now: DateTime<Utc>) -> io::Result<File> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
        std::fs::rename(path, path.with_extension("log.1"))?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(header(version, now).as_bytes())?;
    Ok(file)
}

/// Copies everything read into the file and the console until the reader ends. A sink that fails
/// is skipped, never the reading: the app's writes must never wait on a full pipe.
pub fn tee(mut from: impl Read, file: &mut impl Write, mut console: Option<&mut dyn Write>) {
    let mut buf = [0u8; 8192];
    loop {
        match from.read(&mut buf) {
            Ok(0) => return,
            Ok(n) => {
                let _ = file.write_all(&buf[..n]).and_then(|_| file.flush());
                if let Some(c) = console.as_mut() {
                    let _ = c.write_all(&buf[..n]);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
}

/// Sends the app's error stream to the log from now on. Failing that, the app logs to the console
/// only, as before.
pub fn start(development: bool, data_dir: &Path, version: &str) {
    let Some(path) = path(development, data_dir) else { return };
    let file = match open(&path, version, Utc::now()) {
        Ok(file) => file,
        Err(e) => {
            eprintln!("log: the log file could not be opened ({:?})", e.kind());
            return;
        }
    };
    if let Err(e) = redirect(file) {
        eprintln!("log: the error stream could not be sent to the log file ({:?})", e.kind());
    }
}

#[cfg(unix)]
fn redirect(mut file: File) -> io::Result<()> {
    use std::os::fd::FromRawFd;
    let mut ends = [0; 2];
    // SAFETY: plain descriptor calls; each new descriptor is owned by exactly one File below
    unsafe {
        if libc::pipe(ends.as_mut_ptr()) != 0 {
            return Err(io::Error::last_os_error());
        }
        let console = libc::dup(libc::STDERR_FILENO);
        if console < 0 || libc::dup2(ends[1], libc::STDERR_FILENO) < 0 {
            let e = io::Error::last_os_error();
            libc::close(ends[0]);
            libc::close(ends[1]);
            if console >= 0 {
                libc::close(console);
            }
            return Err(e);
        }
        libc::close(ends[1]);
        let reader = File::from_raw_fd(ends[0]);
        let mut console = File::from_raw_fd(console);
        std::thread::Builder::new().name("log-file".into()).spawn(move || tee(reader, &mut file, Some(&mut console)))?;
    }
    Ok(())
}

#[cfg(windows)]
fn redirect(file: File) -> io::Result<()> {
    use std::os::windows::io::IntoRawHandle;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetStdHandle(which: u32, handle: *mut std::ffi::c_void) -> i32;
    }
    // A Windows release build has no console: the error stream goes straight to the file. Rust
    // looks the handle up on every write, so this takes effect at once.
    let handle = file.into_raw_handle();
    // SAFETY: the handle is a valid file handle given up by `into_raw_handle`, kept for the run
    if unsafe { SetStdHandle(STD_ERROR_HANDLE, handle) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(unix, windows)))]
fn redirect(_file: File) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    #[test]
    fn the_log_is_where_the_earlier_app_keeps_it_and_development_keeps_its_own() {
        let data = Path::new("/made/up/data");
        assert_eq!(path(true, data).unwrap(), data.join("logs/quire.log"));
        let real = path(false, data).unwrap();
        assert!(real.ends_with(if cfg!(target_os = "macos") { "Library/Logs/com.openedtools.notes/quire.log" } else { "com.openedtools.notes/logs/quire.log" }));
    }

    #[test]
    fn every_run_starts_with_the_version() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("logs/quire.log");
        drop(open(&file, "0.15.0", at("2026-12-20T10:00:00Z")).unwrap());
        let mut again = open(&file, "0.15.1", at("2026-12-21T10:00:00Z")).unwrap();
        again.write_all(b"recording: started\n").unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].starts_with("Chatterleaf 0.15.0 started 2026-12-20T10:00:00Z on "));
        assert!(lines[1].starts_with("Chatterleaf 0.15.1 started 2026-12-21T10:00:00Z"));
        assert_eq!(lines[2], "recording: started");
    }

    #[test]
    fn a_large_log_starts_again_keeping_the_last_one() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("quire.log");
        std::fs::write(&file, vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        drop(open(&file, "0.15.0", Utc::now()).unwrap());
        assert_eq!(std::fs::metadata(file.with_extension("log.1")).unwrap().len(), MAX_BYTES + 1);
        assert!(std::fs::read_to_string(&file).unwrap().starts_with("Chatterleaf 0.15.0"));
    }

    #[test]
    fn everything_read_reaches_the_file_and_the_console_even_when_one_fails() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::Error::other("full"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let text = "summary: 3 parts\n".repeat(2000);
        let mut file = Vec::new();
        let mut console = Vec::new();
        tee(text.as_bytes(), &mut file, Some(&mut console));
        assert_eq!(file, text.as_bytes());
        assert_eq!(console, text.as_bytes());
        let mut file = Vec::new();
        tee(text.as_bytes(), &mut file, Some(&mut Broken));
        assert_eq!(file, text.as_bytes(), "a console that fails stops nothing");
        tee(text.as_bytes(), &mut Broken, None);
    }
}
