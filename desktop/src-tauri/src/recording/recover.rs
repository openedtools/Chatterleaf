//! Recordings that never finished (the app or the computer stopped mid-recording), finished at
//! the next start. Both apps' leftovers are found in the recordings folders:
//!
//! * this app's: `metadata.json` signed by this app, with the meeting already in the library.
//!   The audio pieces are joined, any line in `transcripts.json` the library lacks is added,
//!   and the meeting is marked finished.
//! * the earlier app's: a folder with its `audio_chunk_000.mp4` pieces or `status: "recording"`
//!   in its metadata, and no meeting in the library for the folder (the earlier app adds the
//!   meeting only at stop). The pieces are joined as it would join them, and a meeting is made
//!   from its `transcripts.json`.
//!
//! Words a crash left untranscribed are not lost: the saved audio after the last piece the
//! transcription finished (this app's `.transcribed` note, or the earlier app's last line) is
//! transcribed before the pieces are joined, when a speech model is ready.
//!
//! A folder is left alone while a recording may be alive in it: this app's lock is held, or, for
//! the earlier app's folders, the earlier app is running at all or wrote to the folder in the
//! last few minutes. Nothing is deleted except the pieces that were joined, and those only once
//! the joined audio is checked.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::Result;
use serde::Serialize;

use super::checkpoint::{self, CHECKPOINT_DIR};
use super::db::{self, NewLine};
use super::files::{self, Metadata, TranscriptFile};
use super::join;
use super::queue::Loader;
use super::saved;
use super::session::{self, WRITER};
use crate::library::Library;
use crate::speech::Engine;

/// The earlier app writes a piece every 30 s; a folder it touched more recently may be recording
const OLD_APP_QUIET: Duration = Duration::from_secs(180);

/// The earlier app's program, as the system lists it
const EARLIER_APP: &str = if cfg!(windows) { "quire.exe" } else { "quire" };

/// True when the earlier app is running (or when that cannot be told: then its folders wait)
pub fn earlier_app_running() -> bool {
    let out = if cfg!(windows) {
        let mut cmd = std::process::Command::new("tasklist");
        cmd.args(["/FI", &format!("IMAGENAME eq {EARLIER_APP}"), "/NH"]);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.output()
            .map(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains(EARLIER_APP))
    } else {
        // Exits 0 when a process has exactly this name, 1 when none does
        std::process::Command::new("/usr/bin/pgrep")
            .args(["-x", EARLIER_APP])
            .output()
            .and_then(|o| match o.status.code() {
                Some(0) => Ok(true),
                Some(1) => Ok(false),
                _ => Err(std::io::Error::other("pgrep failed")),
            })
    };
    out.unwrap_or_else(|e| {
        eprintln!("recording: could not tell whether the earlier app is running ({e}); its folders wait");
        true
    })
}

/// A speech model, loaded only when some recording needs words transcribed
pub struct LazyEngine {
    loader: Option<Loader>,
    engine: Option<Box<dyn Engine>>,
    pub language: Option<String>,
}

impl LazyEngine {
    pub fn new(loader: Option<Loader>, language: Option<String>) -> Self {
        Self {
            loader,
            engine: None,
            language,
        }
    }

    /// Loads it the first time (blocking)
    fn get(&mut self) -> Option<&mut Box<dyn Engine>> {
        if self.engine.is_none() {
            if let Some(load) = self.loader.take() {
                match load() {
                    Ok(e) => self.engine = Some(e),
                    Err(e) => eprintln!("recording: the speech model did not load for recovery: {e:#}"),
                }
            }
        }
        self.engine.as_mut()
    }
}

/// What recovery needs besides the library
pub struct Recovery<'a> {
    pub ffmpeg: Option<&'a Path>,
    pub now: SystemTime,
    pub earlier_app_running: bool,
    /// None: no model to transcribe what a crash left
    pub engine: Option<LazyEngine>,
}

impl<'a> Recovery<'a> {
    pub fn new(ffmpeg: Option<&'a Path>, now: SystemTime) -> Self {
        Self {
            ffmpeg,
            now,
            earlier_app_running: false,
            engine: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Recovered {
    pub meeting_id: String,
    pub title: String,
    pub lines: usize,
    pub audio_file: Option<String>,
    pub from_earlier_app: bool,
    /// Why the audio is still in pieces, when it is
    pub problem: Option<String>,
}

fn newest_change(folder: &Path) -> Option<SystemTime> {
    let mut newest = None;
    for dir in [folder.to_path_buf(), folder.join(CHECKPOINT_DIR)] {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())) {
            if let Ok(t) = e.metadata().and_then(|m| m.modified()) {
                newest = newest.max(Some(t));
            }
        }
    }
    newest
}

fn has_pieces(folder: &Path) -> bool {
    let dir = folder.join(CHECKPOINT_DIR);
    !checkpoint::our_chunks(&dir).is_empty() || !checkpoint::old_chunks(&dir).is_empty()
}

/// True when the folder holds a recording that did not finish
fn unfinished(folder: &Path, metadata: Option<&Metadata>) -> bool {
    has_pieces(folder) || metadata.is_some_and(|m| m.status == files::STATUS_RECORDING)
}

fn same_folder(a: &str, b: &Path) -> bool {
    let a = dunce::canonicalize(a).unwrap_or_else(|_| PathBuf::from(a));
    let b = dunce::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    a == b
}

/// Finds and finishes every unfinished recording in the given recordings folders
pub async fn recover_all(library: &Library, roots: &[PathBuf], how: &mut Recovery<'_>) -> Vec<Recovered> {
    let mut out = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root) else { continue };
        let mut folders: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        folders.sort();
        for folder in folders {
            let key = dunce::canonicalize(&folder).unwrap_or_else(|_| folder.clone());
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
            match recover_one(library, &folder, how).await {
                Ok(Some(r)) => out.push(r),
                Ok(None) => {}
                Err(e) => eprintln!("recording: a recording could not be recovered: {e:#}"),
            }
        }
    }
    out
}

/// Finishes one folder's recording if it did not finish; None when there was nothing to do
pub async fn recover_one(library: &Library, folder: &Path, how: &mut Recovery<'_>) -> Result<Option<Recovered>> {
    let (ffmpeg, now) = (how.ffmpeg, how.now);
    let metadata = Metadata::read(folder);
    if !unfinished(folder, metadata.as_ref()) {
        return Ok(None);
    }
    let ours = metadata.as_ref().is_some_and(|m| m.writer.as_deref() == Some(WRITER));
    if ours {
        if session::is_live(folder) {
            return Ok(None);
        }
    } else if how.earlier_app_running || newest_change(folder).is_some_and(|t| now.duration_since(t).unwrap_or_default() < OLD_APP_QUIET) {
        // The earlier app may still be recording into it
        return Ok(None);
    }
    let mut lines_file = TranscriptFile::read(folder).unwrap_or_default();
    let mut metadata = metadata.unwrap_or_else(|| Metadata {
        version: "1.0".into(),
        meeting_id: None,
        meeting_name: None,
        created_at: files::time_text(chrono::Utc::now()),
        completed_at: None,
        duration_seconds: None,
        devices: Default::default(),
        audio_file: join::AUDIO_FILE.into(),
        transcript_file: files::TRANSCRIPT_FILE.into(),
        sample_rate: super::mixer::MIX_RATE,
        status: files::STATUS_RECORDING.into(),
        mode: None,
        bookmarks: Vec::new(),
        losses: Vec::new(),
        writer: None,
        extra: Default::default(),
    });
    let folder_text = folder.to_string_lossy().into_owned();

    // Which meeting it belongs to
    let known = match metadata.meeting_id.as_deref() {
        Some(id) if library.meeting_exists(id).await? => Some(id.to_string()),
        _ => library.meeting_for_folder(folder).await?,
    };
    if known.is_none() && !ours && lines_file.segments.is_empty() && !has_pieces(folder) {
        // The earlier app's folder with nothing in it to recover
        return Ok(None);
    }
    let title = metadata
        .meeting_name
        .clone()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| "Recovered recording".to_string());
    // Lines are added to a meeting this app was recording, or to one made here; a meeting the
    // earlier app already saved keeps its lines as they are (they may have been edited there)
    let add_lines = ours || known.is_none();
    let meeting_id = match known {
        Some(id) => id,
        None => {
            let id = db::new_meeting_id();
            let created = chrono::DateTime::parse_from_rfc3339(&metadata.created_at)
                .map(|t| t.with_timezone(&chrono::Utc).to_rfc3339_opts(chrono::SecondsFormat::Micros, false))
                .unwrap_or_else(|_| crate::writes::now_text());
            library.recording_create(&id, &title, &created, Some(&folder_text)).await?;
            id
        }
    };
    // Lines the library lacks (all of them for the earlier app's recordings)
    let have = library.recording_line_starts(&meeting_id).await?;
    let mut added = 0;
    for seg in lines_file.segments.iter().filter(|_| add_lines) {
        let text = seg.text.trim();
        // A line is known by where it starts: its text may have been edited since
        if text.is_empty() || have.iter().any(|(start, _)| (start - seg.audio_start_time).abs() < 0.01) {
            continue;
        }
        let clock = if seg.display_time.len() == 8 && seg.display_time.chars().nth(2) == Some(':') {
            seg.display_time.clone()
        } else {
            "00:00:00".into()
        };
        library
            .recording_add_line(
                &meeting_id,
                &NewLine {
                    id: db::new_line_id(),
                    text: text.to_string(),
                    clock,
                    start: seg.audio_start_time,
                    end: seg.audio_end_time,
                },
            )
            .await?;
        added += 1;
    }
    // Words the transcription had not reached when it stopped, from the saved audio
    let mut problem = None;
    if add_lines && has_pieces(folder) {
        let last_line = lines_file.segments.iter().map(|s| s.audio_end_time).fold(0.0, f64::max);
        let from = if ours { saved::progress(folder).max(last_line) } else { last_line };
        let left = join::checkpoint_seconds(&folder.join(CHECKPOINT_DIR)) - from;
        if left > 0.5 {
            match transcribe_rest(folder, from, &mut how.engine).await {
                Some(heard) => {
                    let mut next = lines_file.segments.iter().map(|s| s.sequence_id + 1).max().unwrap_or(0);
                    let have = library.recording_line_starts(&meeting_id).await?;
                    for h in heard {
                        // A line already there (heard before the crash) is not added twice
                        if have.iter().any(|(start, _)| (start - h.start).abs() < 0.01)
                            || lines_file
                                .segments
                                .iter()
                                .any(|s| h.start < s.audio_end_time - 0.05 && h.end > s.audio_start_time + 0.05)
                        {
                            continue;
                        }
                        let clock = chrono::Local::now().format("%H:%M:%S").to_string();
                        library
                            .recording_add_line(
                                &meeting_id,
                                &NewLine {
                                    id: db::new_line_id(),
                                    text: h.text.clone(),
                                    clock: clock.clone(),
                                    start: h.start,
                                    end: h.end,
                                },
                            )
                            .await?;
                        let seg = files::SegmentFile {
                            id: format!("seg_{next}"),
                            text: h.text,
                            audio_start_time: h.start,
                            audio_end_time: h.end,
                            duration: h.end - h.start,
                            display_time: clock,
                            confidence: 1.0,
                            sequence_id: next,
                            speaker: None,
                        };
                        next += 1;
                        if let Err(e) = lines_file.put(folder, seg) {
                            eprintln!("recording: a recovered line was not written to transcripts.json: {e:#}");
                        }
                        added += 1;
                    }
                }
                None => {
                    problem = Some(format!(
                        "Its last {} s were not transcribed: no speech model was ready. The audio is kept.",
                        left.round()
                    ))
                }
            }
        }
    }
    if !metadata.bookmarks.is_empty() || !metadata.losses.is_empty() {
        library.recording_notes(&meeting_id, &metadata.bookmarks, &metadata.losses).await?;
    }
    let folder_owned = folder.to_path_buf();
    let ffmpeg_owned = ffmpeg.map(Path::to_path_buf);
    let joined = tokio::task::spawn_blocking(move || join::join(&folder_owned, ffmpeg_owned.as_deref())).await?;
    let (joined, join_problem) = match joined {
        Ok(j) => (j, None),
        Err(e) => {
            eprintln!("recording: recovered audio not joined: {e:#}");
            (None, Some("Its audio pieces could not be joined yet; they are kept.".to_string()))
        }
    };
    let audio_there = joined.is_some() || folder.join(join::AUDIO_FILE).is_file();
    library.recording_finish(&meeting_id, audio_there, None).await?;
    if join_problem.is_none() {
        let last_line = lines_file.segments.iter().map(|s| s.audio_end_time).fold(0.0, f64::max);
        metadata.status = files::STATUS_COMPLETED.into();
        metadata.meeting_id = Some(meeting_id.clone());
        metadata.completed_at.get_or_insert_with(|| files::time_text(chrono::Utc::now()));
        metadata.duration_seconds = Some(joined.as_ref().map_or(last_line, |j| j.seconds));
        if let Some(j) = &joined {
            metadata.audio_file = j.file_name.clone();
        }
        metadata.write(folder)?;
        let _ = std::fs::remove_file(folder.join(session::LOCK_FILE));
        let _ = std::fs::remove_file(folder.join(saved::PROGRESS_FILE));
    }
    let problem = join_problem.or(problem);
    let lines = if ours { have.len() + added } else { added };
    Ok(Some(Recovered {
        meeting_id,
        title,
        lines,
        audio_file: joined.map(|j| j.file_name),
        from_earlier_app: !ours,
        problem,
    }))
}

/// Transcribes the saved audio after `from` seconds, loading the model if this is the first
/// recording that needs it. None when no model can transcribe.
async fn transcribe_rest(folder: &Path, from: f64, engine: &mut Option<LazyEngine>) -> Option<Vec<saved::Heard>> {
    let mut lazy = engine.take()?;
    let folder = folder.to_path_buf();
    let (lazy, heard) = tokio::task::spawn_blocking(move || {
        let language = lazy.language.clone();
        let heard = lazy.get().map(|e| {
            let mut heard = Vec::new();
            if let Err(e) = saved::transcribe(&folder, from, None, e.as_mut(), language.as_deref(), |h| heard.push(h)) {
                eprintln!("recording: saved audio not transcribed at recovery: {e:#}");
            }
            heard
        });
        (lazy, heard)
    })
    .await
    .ok()?;
    *engine = Some(lazy);
    heard
}

impl Library {
    /// The meeting whose recording folder this is, if any
    pub async fn meeting_for_folder(&self, folder: &Path) -> Result<Option<String>> {
        let pool = self.writer().await?;
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT id, folder_path FROM meetings WHERE folder_path IS NOT NULL AND folder_path <> ''")
                .fetch_all(pool)
                .await?;
        Ok(rows.into_iter().find(|(_, p)| same_folder(p, folder)).map(|(id, _)| id))
    }
}
