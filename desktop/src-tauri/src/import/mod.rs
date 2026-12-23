//! Audio files made into meetings (plan AE5b): importing a file from elsewhere, and transcribing
//! a meeting's own audio again into a new meeting, which leaves the first one as it was.
//!
//! Both end in what the earlier app's import writes, so either app reads the result:
//!
//! * a new folder under the recordings folder (`<title>_<UTC time>_<6 hex>`), holding the audio
//!   as `audio.<ext>`, `transcripts.json`, and `metadata.json` with `"source": "import"`;
//! * a `meetings` row (id, title, created and updated times, `folder_path`, `audio_state`
//!   "present", and `folder_id` when it goes into a folder) and one `transcripts` row per line,
//!   written in one transaction once every line is known, so a stopped or failed import leaves
//!   nothing half-made. Its folder is then removed.
//!
//! Nothing is written to the library while the words are found, and the file is read a few
//! seconds at a time (`stream`), so a long file never sits in memory whole. The folder carries
//! `.import-in-progress` until the meeting is saved; one left by a crash is removed at the next
//! start. Stretches the model failed on are noted in the meeting's notes as a recording notes
//! them. The audio is never sent anywhere.

pub mod commands;
pub mod stream;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{anyhow, Context, Result};
use chrono::{DateTime, Local, Utc};
use serde::Serialize;

use crate::library::Library;
use crate::recording::db::{new_line_id, NewLine};
use crate::recording::files::{self, Metadata, SegmentFile, TranscriptFile};
use crate::recording::saved::{transcribe_piece, Heard};
use crate::recording::segmenter::PauseSegmenter;
use crate::speech::audio::SAMPLE_RATE;
use crate::speech::Engine;
use crate::writes::now_text;

/// The audio files either app imports, by extension
pub const EXTENSIONS: [&str; 10] = ["mp4", "m4a", "wav", "mp3", "flac", "ogg", "aac", "mkv", "webm", "wma"];
/// Where a meeting's own audio is looked for, in the earlier app's order
const AUDIO_NAMES: [&str; 10] = [
    "audio.mp4",
    "audio.m4a",
    "audio.wav",
    "audio.mp3",
    "audio.flac",
    "audio.ogg",
    "recording.mp4",
    "audio.mkv",
    "audio.webm",
    "audio.wma",
];
/// Why a meeting with a part in a folder of its own is not transcribed again
pub const APART: &str = "Part of this meeting's audio is still kept apart, so it cannot be transcribed again whole.";
/// Added to the title of a meeting transcribed again
pub const AGAIN: &str = " (transcribed again)";
/// The title of an import whose file name gives none
pub const UNTITLED: &str = "Imported Audio";
/// Audio handed to the cutter at a time (half a second)
const BLOCK: usize = SAMPLE_RATE as usize / 2;

/// True for a file this app can import
pub fn accepted(path: &Path) -> bool {
    extension(path).is_some()
}

fn extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    EXTENSIONS.contains(&ext.as_str()).then_some(ext)
}

/// The file's name without its extension, or "Imported Audio"
pub fn default_title(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(200).collect())
        .unwrap_or_else(|| UNTITLED.to_string())
}

/// What an import or a second transcription says as it goes
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ImportEvent {
    /// The file is being copied in and read
    Reading {
        job: String,
        title: String,
    },
    /// Words are being found: `done` runs from 0 to 1
    Transcribing {
        job: String,
        title: String,
        done: f64,
    },
    Done {
        job: String,
        title: String,
        meeting_id: String,
        lines: usize,
    },
    Failed {
        job: String,
        title: String,
        message: String,
    },
    Cancelled {
        job: String,
        title: String,
    },
}

/// One file to make into a meeting
#[derive(Debug, Clone)]
pub struct Request {
    pub source: PathBuf,
    pub title: String,
    pub folder_id: Option<String>,
    /// RFC 3339; a meeting transcribed again keeps the first one's
    pub created_at: String,
    pub language: Option<String>,
    /// Link the audio rather than copy it, where the disk allows (the meeting's own audio)
    pub link: bool,
}

/// A new meeting's folder, with the audio in it
pub struct Prepared {
    pub folder: PathBuf,
    pub audio: PathBuf,
}

/// Marks a folder an import is still making: a folder left with it after a crash, with no
/// meeting in the library, is removed at the next start (`clean_leftovers`)
pub const IN_PROGRESS: &str = ".import-in-progress";
/// Bytes copied at a time, so a stop is heard during a long copy
const COPY_BYTES: usize = 1 << 20;

/// Makes the meeting's folder and puts the audio in it as `audio.<ext>`. None when `cancel` was
/// set meanwhile (the folder is gone again).
pub fn prepare(root: &Path, request: &Request, now: DateTime<Utc>, cancel: &AtomicBool) -> Result<Option<Prepared>> {
    let ext = extension(&request.source).ok_or_else(|| anyhow!("not an audio file this app imports"))?;
    if !request.source.is_file() {
        return Err(anyhow!("the audio file is not there"));
    }
    let folder = files::make_meeting_folder(root, &request.title, now)?;
    let audio = folder.join(format!("audio.{ext}"));
    let placed = std::fs::write(folder.join(IN_PROGRESS), b"")
        .map_err(anyhow::Error::from)
        .and_then(|()| {
            if request.link && std::fs::hard_link(&request.source, &audio).is_ok() {
                return Ok(true);
            }
            copy_until(&request.source, &audio, cancel)
        });
    match placed {
        Ok(true) => Ok(Some(Prepared { folder, audio })),
        Ok(false) => {
            let _ = std::fs::remove_dir_all(&folder);
            Ok(None)
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(&folder);
            Err(e).context("copy the audio into its folder")
        }
    }
}

/// Copies a block at a time; false when `cancel` was set
fn copy_until(from: &Path, to: &Path, cancel: &AtomicBool) -> Result<bool> {
    use std::io::{Read, Write};
    let mut src = std::fs::File::open(from)?;
    let mut dst = std::fs::OpenOptions::new().write(true).create_new(true).open(to)?;
    let mut buf = vec![0u8; COPY_BYTES];
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Ok(false);
        }
        let n = src.read(&mut buf)?;
        if n == 0 {
            break;
        }
        dst.write_all(&buf[..n])?;
    }
    dst.sync_all()?;
    Ok(true)
}

/// What the words came to: the lines, the stretches the model failed on twice, and the length
#[derive(Debug, Default)]
pub struct Found {
    pub heard: Vec<Heard>,
    pub failed: Vec<(f64, f64)>,
    pub seconds: f64,
}

/// Finds the words: the audio, read a stretch at a time by `next` (false at the end), is cut at
/// pauses as a recording is, and each piece (never over 30 s) goes to the engine. `done` hears how
/// far it got (0 to 1) when `total_seconds` is known. None when `cancel` was set.
pub fn transcribe(
    mut next: impl FnMut(&mut Vec<f32>) -> Result<bool>,
    total_seconds: Option<f64>,
    engine: &mut dyn Engine,
    language: Option<&str>,
    cancel: &AtomicBool,
    mut done: impl FnMut(f64),
) -> Result<Option<Found>> {
    let mut segmenter = PauseSegmenter::default();
    let mut found = Found::default();
    let (mut pieces, mut failed) = (0usize, 0usize);
    let mut run = |pieces_now: Vec<crate::recording::segmenter::AudioPiece>, found: &mut Found| {
        for piece in pieces_now {
            pieces += 1;
            match transcribe_piece(engine, &piece.samples, language) {
                Ok(text) if !text.is_empty() => found.heard.push(Heard {
                    start: piece.start,
                    end: piece.end(),
                    text,
                }),
                Ok(_) => {}
                Err(e) => {
                    failed += 1;
                    eprintln!("import: a piece at {:.1} s was not transcribed: {e:#}", piece.start);
                    match found.failed.last_mut() {
                        Some(last) if piece.start - last.1 < 0.5 => last.1 = piece.end(),
                        _ => found.failed.push((piece.start, piece.end())),
                    }
                }
            }
        }
    };
    let mut block = Vec::with_capacity(BLOCK);
    let mut given = 0u64;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Ok(None);
        }
        let more = next(&mut block)?;
        given += block.len() as u64;
        for part in block.chunks(BLOCK) {
            let cut = segmenter.push(part);
            run(cut, &mut found);
        }
        if let Some(total) = total_seconds.filter(|t| *t > 0.0) {
            done((given as f64 / SAMPLE_RATE as f64 / total).min(0.99));
        }
        if !more {
            break;
        }
    }
    if cancel.load(Ordering::SeqCst) {
        return Ok(None);
    }
    run(segmenter.flush().into_iter().collect(), &mut found);
    if pieces > 0 && failed == pieces {
        return Err(anyhow!("the speech model failed on every piece of the audio"));
    }
    found.seconds = given as f64 / SAMPLE_RATE as f64;
    done(1.0);
    Ok(Some(found))
}

/// The lines as they go into the library: their wall-clock times count from the meeting's start
pub fn lines(heard: &[Heard], created_at: &str) -> Vec<NewLine> {
    let start = DateTime::parse_from_rfc3339(created_at)
        .map(|t| t.with_timezone(&Local))
        .unwrap_or_else(|_| Local::now());
    heard
        .iter()
        .map(|h| NewLine {
            id: new_line_id(),
            text: h.text.clone(),
            clock: (start + chrono::Duration::milliseconds((h.start * 1000.0) as i64))
                .format("%H:%M:%S")
                .to_string(),
            start: h.start,
            end: h.end,
        })
        .collect()
}

/// Writes `transcripts.json` and `metadata.json` as the earlier app's import does
pub fn write_files(folder: &Path, meeting_id: &str, request: &Request, audio: &Path, lines: &[NewLine], seconds: f64) -> Result<()> {
    let mut transcript = TranscriptFile::new();
    transcript.segments = lines
        .iter()
        .enumerate()
        .map(|(i, l)| SegmentFile {
            id: format!("seg_{i}"),
            text: l.text.clone(),
            audio_start_time: l.start,
            audio_end_time: l.end,
            duration: l.end - l.start,
            display_time: l.clock.clone(),
            confidence: 1.0,
            sequence_id: i as u64,
            speaker: None,
        })
        .collect();
    transcript.total_segments = transcript.segments.len();
    transcript.write(folder)?;
    let mut extra = serde_json::Map::new();
    extra.insert("source".into(), "import".into());
    Metadata {
        version: "1.0".into(),
        meeting_id: Some(meeting_id.to_string()),
        meeting_name: Some(request.title.clone()),
        created_at: request.created_at.clone(),
        completed_at: Some(files::time_text(Utc::now())),
        duration_seconds: Some(seconds),
        devices: Default::default(),
        audio_file: audio.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string(),
        transcript_file: files::TRANSCRIPT_FILE.into(),
        sample_rate: SAMPLE_RATE,
        status: "completed".into(),
        mode: Some("audio".into()),
        bookmarks: Vec::new(),
        losses: Vec::new(),
        writer: None,
        extra,
    }
    .write(folder)
}

/// The audio of a meeting to transcribe again, and what the new meeting starts from
#[derive(Debug, Clone, PartialEq)]
pub struct Again {
    pub audio: PathBuf,
    pub title: String,
    pub created_at: String,
    pub folder_id: Option<String>,
}

type AgainRow = (
    String,
    Option<String>,
    Option<String>,
    String,
    String,
    Option<String>,
    Option<String>,
);

impl Library {
    /// Where a meeting's audio is, to transcribe it again; or, in plain words, why it cannot be
    pub async fn again_source(&self, meeting_id: &str) -> Result<std::result::Result<Again, String>> {
        let pool = self.writer().await?;
        let row: Option<AgainRow> = sqlx::query_as(
            "SELECT title, CAST(created_at AS TEXT), folder_path, audio_state, mode, origin_device, folder_id
             FROM meetings WHERE id = ? AND delete_requested_at IS NULL",
        )
        .bind(meeting_id)
        .fetch_optional(pool)
        .await?;
        let Some((title, created_at, folder_path, audio_state, mode, origin, folder_id)) = row else {
            return Ok(Err("This meeting is not in the library any more.".into()));
        };
        if origin.is_some_and(|o| !o.is_empty()) {
            return Ok(Err("This meeting was recorded on another device; its audio is there.".into()));
        }
        if mode == crate::recording::options::TRANSCRIPT_ONLY {
            return Ok(Err("This meeting was recorded as transcript only, so no audio was saved.".into()));
        }
        if audio_state == "deleted" {
            return Ok(Err("This meeting's audio was deleted, so there is no audio to work with.".into()));
        }
        let apart: Option<(i64,)> = sqlx::query_as("SELECT part FROM meeting_parts WHERE meeting_id = ? AND joined = 0 LIMIT 1")
            .bind(meeting_id)
            .fetch_optional(pool)
            .await?;
        if apart.is_some() {
            return Ok(Err(APART.into()));
        }
        let audio = folder_path
            .as_deref()
            .filter(|_| audio_state == "present")
            .and_then(|f| find_audio(Path::new(f)));
        let Some(audio) = audio else {
            return Ok(Err("This meeting has no saved audio.".into()));
        };
        Ok(Ok(Again {
            audio,
            title: if title.ends_with(AGAIN) { title } else { format!("{title}{AGAIN}") },
            created_at: created_at.unwrap_or_else(now_text),
            folder_id,
        }))
    }

    /// Adds the imported meeting and every line in one go
    pub async fn import_save(
        &self,
        meeting_id: &str,
        request: &Request,
        folder: &Path,
        lines: &[NewLine],
        failed: &[(f64, f64)],
    ) -> Result<()> {
        let pool = self.writer().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let folder_id = match &request.folder_id {
            // A folder deleted meanwhile: the meeting goes in with none
            Some(id) => sqlx::query_as::<_, (String,)>("SELECT id FROM folders WHERE id = ?")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?
                .map(|r| r.0),
            None => None,
        };
        sqlx::query(
            "INSERT INTO meetings (id, title, created_at, updated_at, folder_path, audio_state, folder_id)
             VALUES (?1, ?2, ?3, ?4, ?5, 'present', ?6)",
        )
        .bind(meeting_id)
        .bind(&request.title)
        .bind(&request.created_at)
        .bind(now_text())
        .bind(folder.to_string_lossy().as_ref())
        .bind(folder_id)
        .execute(&mut *tx)
        .await?;
        for line in lines {
            sqlx::query(
                "INSERT INTO transcripts (id, meeting_id, transcript, timestamp, audio_start_time, audio_end_time, duration)
                 VALUES (?, ?, ?, ?, ?, ?, ?)",
            )
            .bind(&line.id)
            .bind(meeting_id)
            .bind(&line.text)
            .bind(&line.clock)
            .bind(line.start)
            .bind(line.end)
            .bind(line.end - line.start)
            .execute(&mut *tx)
            .await?;
        }
        if !failed.is_empty() {
            // As a recording notes them: "Could not transcribe 1:05 to 1:20"
            let losses: Vec<files::Loss> = failed
                .iter()
                .map(|&(a, b)| files::Loss {
                    at: a,
                    seconds: b - a,
                    kind: files::LossKind::Untranscribed,
                })
                .collect();
            let (markdown, blocks) = crate::recording::db::recording_notes(&[], &losses);
            sqlx::query("INSERT INTO meeting_user_notes (meeting_id, body_blocks, body_markdown, updated_at) VALUES (?, ?, ?, ?)")
                .bind(meeting_id)
                .bind(&blocks)
                .bind(&markdown)
                .bind(now_text())
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        // Saved whole: the folder is the meeting's now
        let _ = std::fs::remove_file(folder.join(IN_PROGRESS));
        Ok(())
    }

    /// Removes what an import left when the app stopped part way: a folder still marked
    /// `.import-in-progress` with no meeting in the library. One with a meeting (saved just before
    /// the stop) only loses the mark. Only folders directly inside a recordings folder are looked at.
    pub async fn clean_import_leftovers(&self, roots: &[PathBuf]) -> usize {
        let mut removed = 0;
        for root in roots {
            let Ok(entries) = std::fs::read_dir(root) else { continue };
            for entry in entries.flatten() {
                let folder = entry.path();
                if !folder.is_dir() || !folder.join(IN_PROGRESS).is_file() {
                    continue;
                }
                match self.meeting_for_folder(&folder).await {
                    Ok(Some(_)) => {
                        let _ = std::fs::remove_file(folder.join(IN_PROGRESS));
                    }
                    Ok(None) => {
                        if std::fs::remove_dir_all(&folder).is_ok() {
                            removed += 1;
                        }
                    }
                    // The library could not be read: nothing is removed
                    Err(_) => {}
                }
            }
        }
        removed
    }
}

/// A meeting folder's audio file, in the earlier app's order, then any audio file at all
pub fn find_audio(folder: &Path) -> Option<PathBuf> {
    if let Some(found) = AUDIO_NAMES.iter().map(|n| folder.join(n)).find(|p| p.is_file()) {
        return Some(found);
    }
    let mut any: Vec<PathBuf> = std::fs::read_dir(folder)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && accepted(p) && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
        .collect();
    any.sort();
    any.into_iter().next()
}

#[cfg(test)]
mod tests;
