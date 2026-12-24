//! A recording's folder and the two files the earlier app keeps in it, in its shapes, so either
//! app can open a recording the other made:
//!
//! * the folder: `<title>_<UTC yyyy-mm-dd_HH-MM-SS>_<6 hex>` in the recordings folder, the title
//!   with `/ \ : * ? " < > |` and control characters made `_`
//! * `metadata.json`: `status` is "recording" until the recording is saved, then "completed",
//!   with when it ended and how long it is. This app also writes the meeting's id and the
//!   bookmarks; fields it does not know are kept as they are.
//! * `transcripts.json`: every line so far, rewritten whole (through a temporary file) as each
//!   line arrives, so a crash keeps every line already shown.
//!
//! What was said is private: the folder is the person's alone (0700) and every file in it,
//! audio and transcript, is readable by them alone (0600). On Windows the files inherit the
//! user's own profile folder's permissions, which other users cannot read.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

pub const METADATA_FILE: &str = "metadata.json";
pub const TRANSCRIPT_FILE: &str = "transcripts.json";
pub const STATUS_RECORDING: &str = "recording";
pub const STATUS_COMPLETED: &str = "completed";

pub fn sanitize(title: &str) -> String {
    let cleaned: String = title
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        "Meeting".to_string()
    } else {
        cleaned.to_string()
    }
}

/// Opens a new file only its owner may read or write (truncating one already there)
pub fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    make_private(path)?;
    Ok(file)
}

/// Makes a file (or, for a folder, the folder) its owner's alone
pub fn make_private(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if path.is_dir() { 0o700 } else { 0o600 };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

/// Makes a new, empty folder for a recording inside `root`. Its errors, like the others here, are
/// logged, so they never hold a path: the folder is named after the meeting.
pub fn make_meeting_folder(root: &Path, title: &str, now: DateTime<Utc>) -> Result<PathBuf> {
    std::fs::create_dir_all(root).context("make the recordings folder")?;
    let stem = format!("{}_{}", sanitize(title), now.format("%Y-%m-%d_%H-%M-%S"));
    let mut last = None;
    for _ in 0..5 {
        let tag = uuid::Uuid::new_v4().simple().to_string();
        let path = root.join(format!("{stem}_{}", &tag[..6]));
        match std::fs::create_dir(&path) {
            Ok(()) => {
                make_private(&path)?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e).context("make the meeting's folder"),
        }
    }
    Err(last
        .map(anyhow::Error::from)
        .unwrap_or_else(|| anyhow::anyhow!("no free folder name")))
}

/// Writes a file whole through a temporary name, so a reader never sees half of it
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let temp = path.with_file_name(format!(".{name}.tmp"));
    {
        use std::io::Write;
        let mut f = create_private(&temp).context("write a file in the meeting's folder")?;
        f.write_all(bytes)?;
        f.sync_data()?;
    }
    std::fs::rename(&temp, path).context("replace a file in the meeting's folder")?;
    Ok(())
}

pub fn time_text(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Why a stretch of a recording holds silence instead of sound
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LossKind {
    /// The computer was too busy to take the sound from the device in time
    Busy,
    /// The disk would not take the audio (full, or gone)
    Disk,
    /// No sound came from any device (unplugged, or stopped by the system)
    NoSound,
    /// The sound is there, but the speech model failed on it twice
    Untranscribed,
    /// Transcript only: Chatterleaf stopped (a crash) with words still waiting to be
    /// transcribed, and no audio was kept to go back to (AE5b)
    Unfinished,
}

/// A stretch of a recording that holds silence instead of what was there
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Loss {
    /// Seconds into the recording
    pub at: f64,
    pub seconds: f64,
    pub kind: LossKind,
}

impl Loss {
    /// "Lost 2 s of audio at 4:10 (the disk was full)", for the notes and the screen
    pub fn describe(&self) -> String {
        if self.kind == LossKind::Untranscribed {
            return format!(
                "{}{} to {}",
                super::db::UNTRANSCRIBED_PREFIX,
                super::db::clock(self.at),
                super::db::clock(self.at + self.seconds.max(0.0))
            );
        }
        if self.kind == LossKind::Unfinished {
            return format!(
                "{}after {}: Chatterleaf stopped before it had transcribed them",
                super::db::MISSING_PREFIX,
                super::db::clock(self.at)
            );
        }
        let why = match self.kind {
            LossKind::Busy => "the computer was too busy",
            LossKind::Disk => "the disk would not take it",
            LossKind::NoSound => "no sound reached Chatterleaf",
            LossKind::Untranscribed | LossKind::Unfinished => unreachable!("described above"),
        };
        let secs = self.seconds.max(0.0);
        let length = if secs < 1.0 {
            "under a second".to_string()
        } else {
            format!("{} s", secs.round())
        };
        format!(
            "{}{length} of audio at {} ({why})",
            super::db::LOSS_PREFIX,
            super::db::clock(self.at)
        )
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Devices {
    pub microphone: Option<String>,
    pub system_audio: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    pub version: String,
    pub meeting_id: Option<String>,
    pub meeting_name: Option<String>,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub duration_seconds: Option<f64>,
    pub devices: Devices,
    pub audio_file: String,
    pub transcript_file: String,
    pub sample_rate: u32,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Seconds into the recording the person marked (this app's; the earlier app ignores it)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bookmarks: Vec<f64>,
    /// Stretches of silence where sound was lost (this app's; the earlier app ignores it)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub losses: Vec<Loss>,
    /// Which app is recording into the folder (this app's; the earlier app ignores it)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writer: Option<String>,
    /// Anything else, kept as it is
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

/// How many times speech noted as not transcribed was tried again (this app's; the earlier app
/// ignores it)
const TRIES_KEY: &str = "untranscribed_tries";
/// After this many tries at it, speech the model fails on is left alone; its audio stays
const MOST_TRIES: u64 = 3;

impl Metadata {
    /// Some of the sound was never made into words
    pub fn untranscribed(&self) -> bool {
        self.losses.iter().any(|l| l.kind == LossKind::Untranscribed)
    }

    /// Whether speech not transcribed may be tried again
    pub fn may_try_again(&self) -> bool {
        self.tries() < MOST_TRIES
    }

    fn tries(&self) -> u64 {
        self.extra.get(TRIES_KEY).and_then(serde_json::Value::as_u64).unwrap_or(0)
    }

    /// Counts one more try (written before it, so one that ends the app counts too)
    pub fn count_try(&mut self) {
        self.extra.insert(TRIES_KEY.into(), (self.tries() + 1).into());
    }

    pub fn forget_tries(&mut self) {
        self.extra.remove(TRIES_KEY);
    }

    pub fn read(folder: &Path) -> Option<Metadata> {
        let text = std::fs::read_to_string(folder.join(METADATA_FILE)).ok()?;
        serde_json::from_str(&text).ok()
    }

    pub fn write(&self, folder: &Path) -> Result<()> {
        write_atomic(&folder.join(METADATA_FILE), &serde_json::to_vec_pretty(self)?)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SegmentFile {
    pub id: String,
    pub text: String,
    pub audio_start_time: f64,
    pub audio_end_time: f64,
    pub duration: f64,
    pub display_time: String,
    pub confidence: f32,
    pub sequence_id: u64,
    /// "mic" or "system": which side was louder (this app's; the earlier app ignores it)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptFile {
    pub version: String,
    pub segments: Vec<SegmentFile>,
    pub last_updated: String,
    pub total_segments: usize,
}

impl TranscriptFile {
    pub fn new() -> Self {
        Self {
            version: "1.0".into(),
            segments: Vec::new(),
            last_updated: time_text(Utc::now()),
            total_segments: 0,
        }
    }

    pub fn read(folder: &Path) -> Option<TranscriptFile> {
        let text = std::fs::read_to_string(folder.join(TRANSCRIPT_FILE)).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Adds or replaces a line (by its sequence number) and writes the file
    pub fn put(&mut self, folder: &Path, segment: SegmentFile) -> Result<()> {
        match self.segments.iter_mut().find(|s| s.sequence_id == segment.sequence_id) {
            Some(existing) => *existing = segment,
            None => self.segments.push(segment),
        }
        self.segments.sort_by(|a, b| {
            a.audio_start_time
                .total_cmp(&b.audio_start_time)
                .then(a.sequence_id.cmp(&b.sequence_id))
        });
        self.total_segments = self.segments.len();
        self.last_updated = time_text(Utc::now());
        self.write(folder)
    }

    pub fn write(&self, folder: &Path) -> Result<()> {
        write_atomic(&folder.join(TRANSCRIPT_FILE), &serde_json::to_vec_pretty(self)?)
    }
}

impl Default for TranscriptFile {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What goes wrong with a meeting's folder is logged, and the folder is named after the title
    #[test]
    fn a_folder_or_file_that_cannot_be_written_is_reported_without_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let when = Utc::now();
        let not_a_folder = dir.path().join("Heron talk");
        std::fs::write(&not_a_folder, "").unwrap();
        let mut said = vec![make_meeting_folder(&not_a_folder, "Heron talk", when).unwrap_err()];
        said.push(write_atomic(&not_a_folder.join("Heron talk.json"), b"{}").unwrap_err());
        // The temporary file is written, but a folder stands where the file should go
        let taken = dir.path().join("Heron talk.json");
        std::fs::create_dir_all(taken.join("inside")).unwrap();
        said.push(write_atomic(&taken, b"{}").unwrap_err());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let locked = dir.path().join("locked");
            std::fs::create_dir(&locked).unwrap();
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
            said.push(make_meeting_folder(&locked, "Heron talk", when).unwrap_err());
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        for e in said {
            let logged = format!("{e:#}");
            assert!(!logged.contains("Heron") && !logged.contains('/'), "{logged}");
        }
    }

    #[test]
    fn titles_become_safe_folder_names() {
        assert_eq!(sanitize("Pond: plans / budget?"), "Pond_ plans _ budget_");
        assert_eq!(sanitize("  \t "), "Meeting");
        let dir = tempfile::tempdir().unwrap();
        let when = DateTime::parse_from_rfc3339("2026-12-20T09:05:03Z").unwrap().with_timezone(&Utc);
        let a = make_meeting_folder(dir.path(), "Meeting, 20 Dec 2026 09:05", when).unwrap();
        let name = a.file_name().unwrap().to_str().unwrap().to_string();
        assert!(name.starts_with("Meeting, 20 Dec 2026 09_05_2026-12-20_09-05-03_"), "{name}");
        assert_eq!(name.len(), "Meeting, 20 Dec 2026 09_05_2026-12-20_09-05-03_".len() + 6);
        let b = make_meeting_folder(dir.path(), "Meeting, 20 Dec 2026 09:05", when).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn metadata_keeps_fields_it_does_not_know() {
        let dir = tempfile::tempdir().unwrap();
        let text = r#"{"version":"1.0","meeting_id":null,"meeting_name":"Pond","created_at":"2026-12-20T09:05:03Z","completed_at":null,"duration_seconds":null,"devices":{"microphone":"Desk mic","system_audio":null},"audio_file":"audio.mp4","transcript_file":"transcripts.json","sample_rate":48000,"status":"recording","retranscribed_at":"x"}"#;
        std::fs::write(dir.path().join(METADATA_FILE), text).unwrap();
        let mut m = Metadata::read(dir.path()).unwrap();
        assert_eq!(m.status, STATUS_RECORDING);
        m.status = STATUS_COMPLETED.into();
        m.write(dir.path()).unwrap();
        let back: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.path().join(METADATA_FILE)).unwrap()).unwrap();
        assert_eq!(back["retranscribed_at"], "x");
        assert_eq!(back["status"], "completed");
        assert!(back.get("bookmarks").is_none() && back.get("mode").is_none());
    }

    #[test]
    fn transcript_lines_are_kept_in_time_order_and_replaced_by_number() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = TranscriptFile::new();
        let line = |seq: u64, start: f64, text: &str| SegmentFile {
            id: format!("seg_{seq}"),
            text: text.into(),
            audio_start_time: start,
            audio_end_time: start + 1.0,
            duration: 1.0,
            display_time: "09:05:03".into(),
            confidence: 1.0,
            sequence_id: seq,
            speaker: None,
        };
        t.put(dir.path(), line(1, 5.0, "second")).unwrap();
        t.put(dir.path(), line(0, 1.0, "first")).unwrap();
        t.put(dir.path(), line(1, 5.0, "second, fixed")).unwrap();
        let back = TranscriptFile::read(dir.path()).unwrap();
        assert_eq!(back.total_segments, 2);
        assert_eq!(back.segments[0].text, "first");
        assert_eq!(back.segments[1].text, "second, fixed");
        assert!(!dir.path().join(".transcripts.json.tmp").exists());
    }
}
