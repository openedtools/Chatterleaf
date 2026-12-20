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

/// Makes a new, empty folder for a recording inside `root`
pub fn make_meeting_folder(root: &Path, title: &str, now: DateTime<Utc>) -> Result<PathBuf> {
    std::fs::create_dir_all(root).with_context(|| format!("make the recordings folder {}", root.display()))?;
    let stem = format!("{}_{}", sanitize(title), now.format("%Y-%m-%d_%H-%M-%S"));
    let mut last = None;
    for _ in 0..5 {
        let tag = uuid::Uuid::new_v4().simple().to_string();
        let path = root.join(format!("{stem}_{}", &tag[..6]));
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = Some(e),
            Err(e) => return Err(e).with_context(|| format!("make {}", path.display())),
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
        let mut f = std::fs::File::create(&temp).with_context(|| format!("write {}", temp.display()))?;
        f.write_all(bytes)?;
        f.sync_data()?;
    }
    std::fs::rename(&temp, path).with_context(|| format!("replace {}", path.display()))?;
    Ok(())
}

pub fn time_text(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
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
    /// Which app is recording into the folder (this app's; the earlier app ignores it)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub writer: Option<String>,
    /// Anything else, kept as it is
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Metadata {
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
