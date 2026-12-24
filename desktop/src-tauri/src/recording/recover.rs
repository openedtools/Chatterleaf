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
//! Speech still not transcribed after that (no model was ready, or the model failed on it) is noted
//! as lost in the folder's `metadata.json`, and tried again from the joined audio at later starts
//! (`retry_lost`), a few times at most. While it is noted, the retention sweep leaves the audio.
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
use super::files::{self, Loss, LossKind, Metadata, TranscriptFile};
use super::join;
use super::queue::Loader;
use super::saved;
use super::session::{self, WRITER};
use crate::library::Library;
use crate::speech::Engine;

/// The earlier app writes a piece every 30 s; a folder it touched more recently may be recording
const OLD_APP_QUIET: Duration = Duration::from_secs(180);

/// True when the earlier app is running (or when that cannot be told: then its folders wait).
/// Its Claude connector alone does not count.
pub fn earlier_app_running() -> bool {
    crate::earlier_app::running(crate::earlier_app::EARLIER_APP).unwrap_or_else(|e| {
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
                Ok(None) => match retry_lost(library, &folder, how).await {
                    Ok(r) => out.extend(r),
                    Err(e) => eprintln!("recording: speech not transcribed could not be tried again: {e:#}"),
                },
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
    // A part recorded into a meeting already there: its lines go on at the part's offset (AE5b)
    let continues = super::continuing::Continues::from_metadata(&metadata).filter(|_| ours);
    let offset = continues.as_ref().map_or(0.0, |c| c.offset);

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
    // A progress note left behind means a stretch failed to transcribe before: tried again
    let retrying = folder.join(saved::PROGRESS_FILE).is_file();
    let add_lines = ours || known.is_none() || retrying;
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
    let have = library.recording_line_spans(&meeting_id).await?;
    let mut added = 0;
    for seg in lines_file.segments.iter().filter(|_| add_lines) {
        let text = seg.text.trim();
        // A line is known by where it starts: its text may have been edited since
        if text.is_empty() || have.iter().any(|(start, _)| (start - (seg.audio_start_time + offset)).abs() < 0.01) {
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
                    start: seg.audio_start_time + offset,
                    end: seg.audio_end_time + offset,
                },
            )
            .await?;
        added += 1;
    }
    // Words the transcription had not reached when it stopped, from the saved audio
    let mut problem = None;
    let mut untranscribed: Vec<(f64, f64)> = Vec::new();
    // Left as it is: no model was ready, or it failed too many times
    let mut untried = None;
    let pieces = has_pieces(folder);
    let joined_audio = if pieces { None } else { join::joined_file(folder) };
    if add_lines && (pieces || (retrying && joined_audio.is_some())) {
        let last_line = lines_file.segments.iter().map(|s| s.audio_end_time).fold(0.0, f64::max);
        // The note says where the transcription stopped, or where it first failed
        let from = if retrying { saved::progress(folder) } else { last_line };
        let total = match &joined_audio {
            Some(audio) => join::media_seconds(audio).unwrap_or(0.0),
            None => join::checkpoint_seconds(&folder.join(CHECKPOINT_DIR)),
        };
        let left = total - from;
        if left > 0.5 {
            let allowed = metadata.may_try_again();
            let every = super::heartbeat::EVERY;
            let ready = allowed && super::heartbeat::touching(library, &meeting_id, every, model_ready(&mut how.engine)).await;
            let rest = if ready {
                metadata.count_try();
                if let Err(e) = metadata.write(folder) {
                    eprintln!("recording: a try at the untranscribed speech was not counted: {e:#}");
                }
                let rest = transcribe_rest(folder, from, total, joined_audio.clone(), &mut how.engine);
                super::heartbeat::touching(library, &meeting_id, every, rest).await
            } else {
                None
            };
            match rest {
                Some(rest) => {
                    untranscribed = rest.failed;
                    added += add_heard(library, &meeting_id, folder, offset, rest.heard, &mut lines_file).await?;
                }
                None => {
                    untried = Some((from, total));
                    problem = Some(if allowed {
                        format!(
                            "Its last {} s were not transcribed: no speech model was ready. The audio is kept, and Chatterleaf tries again when it opens with a model ready.",
                            left.round()
                        )
                    } else {
                        not_transcribed(&[(from, total)], false)
                    });
                }
            }
        }
    }
    let noted_before = metadata.untranscribed();
    if add_lines && retrying && untried.is_none() {
        // Stretches noted as failed earlier were tried again just now
        metadata.losses.retain(|l| l.kind != LossKind::Untranscribed);
    }
    // Noted, so the audio is kept until its words are there
    let new = untranscribed.iter().chain(untried.iter().filter(|_| !noted_before));
    metadata.losses.extend(new.map(|&s| lost(s)));
    if !metadata.untranscribed() {
        metadata.forget_tries();
    }
    // Transcript only keeps its waiting words in memory: a crash may have lost some (AE5b)
    let transcript_only = metadata.mode.as_deref() == Some(super::options::TRANSCRIPT_ONLY);
    if ours && transcript_only && !metadata.losses.iter().any(|l| l.kind == LossKind::Unfinished) {
        let heard_to = lines_file.segments.iter().map(|s| s.audio_end_time).fold(0.0, f64::max);
        metadata.losses.push(Loss {
            at: heard_to,
            seconds: 0.0,
            kind: LossKind::Unfinished,
        });
    }
    metadata.losses.sort_by(|a, b| a.at.total_cmp(&b.at));
    let retry_later = !untranscribed.is_empty() && metadata.may_try_again();
    if let Some(&(start, _)) = untranscribed.first() {
        // Kept, so the next start tries again from the first stretch that failed
        if let Err(e) = retry_later.then(|| saved::mark_progress(folder, start)).transpose() {
            eprintln!("recording: progress not noted: {e:#}");
        }
        problem = Some(not_transcribed(&untranscribed, retry_later));
    }
    if !metadata.bookmarks.is_empty() || !metadata.losses.is_empty() || noted_before {
        match &continues {
            None => {
                library.recording_notes(&meeting_id, &metadata.bookmarks, &metadata.losses).await?;
            }
            Some(c) => {
                let marks: Vec<f64> = metadata.bookmarks.iter().map(|m| m + c.offset).collect();
                let losses: Vec<Loss> = metadata.losses.iter().map(|l| Loss { at: l.at + c.offset, ..l.clone() }).collect();
                library.continue_notes(&meeting_id, &marks, &losses).await?;
            }
        }
    }
    let folder_owned = folder.to_path_buf();
    let ffmpeg_owned = ffmpeg.map(Path::to_path_buf);
    let joined = super::heartbeat::touching(
        library,
        &meeting_id,
        super::heartbeat::EVERY,
        tokio::task::spawn_blocking(move || join::join(&folder_owned, ffmpeg_owned.as_deref())),
    )
    .await?;
    let (joined, join_problem) = match joined {
        Ok(j) => (j, None),
        Err(e) => {
            eprintln!("recording: recovered audio not joined: {e:#}");
            (None, Some("Its audio pieces could not be joined yet; they are kept.".to_string()))
        }
    };
    let audio_there = joined.is_some() || join::joined_file(folder).is_some();
    if continues.is_none() {
        library.recording_finish(&meeting_id, audio_there, None).await?;
    }
    if join_problem.is_none() {
        let last_line = lines_file.segments.iter().map(|s| s.audio_end_time).fold(0.0, f64::max);
        // Left "recording" while a stretch waits to be transcribed again, and a part until its
        // audio is joined (below)
        if !retry_later && continues.is_none() {
            metadata.status = files::STATUS_COMPLETED.into();
        }
        metadata.meeting_id = Some(meeting_id.clone());
        metadata.completed_at.get_or_insert_with(|| files::time_text(chrono::Utc::now()));
        metadata.duration_seconds = Some(joined.as_ref().map_or(last_line, |j| j.seconds));
        if let Some(j) = &joined {
            metadata.audio_file = j.file_name.clone();
        }
        metadata.write(folder)?;
        let _ = std::fs::remove_file(folder.join(session::LOCK_FILE));
        if !retry_later {
            let _ = std::fs::remove_file(folder.join(saved::PROGRESS_FILE));
        }
        // A part: its audio onto the meeting's now, as the stop would have done
        if let (Some(c), false) = (&continues, retry_later) {
            let f = super::continuing::finish_and_mark(library, c, folder, ffmpeg, &mut metadata).await?;
            problem = problem.or(f.notice);
        }
    } else {
        // Noted for the next start, which also joins the pieces: what still waits, and how often
        // it was tried
        metadata.meeting_id = Some(meeting_id.clone());
        if let Err(e) = metadata.write(folder) {
            eprintln!("recording: what is left to recover was not noted: {e:#}");
        }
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

fn lost((start, end): (f64, f64)) -> Loss {
    Loss {
        at: start,
        seconds: end - start,
        kind: LossKind::Untranscribed,
    }
}

/// What the person is told about stretches the model failed on
fn not_transcribed(stretches: &[(f64, f64)], again: bool) -> String {
    let (start, end) = stretches.first().copied().unwrap_or_default();
    format!(
        "{}{} to {}{}. The audio is kept{}",
        db::UNTRANSCRIBED_PREFIX,
        db::clock(start),
        db::clock(end),
        if stretches.len() > 1 { " and elsewhere" } else { "" },
        if again {
            ", and Chatterleaf tries again the next time it opens."
        } else {
            " until you delete it. Chatterleaf has stopped trying; Transcribe again, in the meeting's menu, makes a new meeting from it."
        }
    )
}

/// Adds lines heard in saved audio to the meeting (which starts at `offset` on its timeline) and
/// to the folder's transcripts.json, leaving out those either already has; how many were added
async fn add_heard(
    library: &Library,
    meeting_id: &str,
    folder: &Path,
    offset: f64,
    heard: Vec<saved::Heard>,
    lines_file: &mut TranscriptFile,
) -> Result<usize> {
    let mut next = lines_file.segments.iter().map(|s| s.sequence_id + 1).max().unwrap_or(0);
    let have = library.recording_line_spans(meeting_id).await?;
    let overlaps = |a: f64, b: f64, s: f64, e: f64| a < e - 0.05 && b > s + 0.05;
    let mut added = 0;
    for h in heard {
        // A line already there (heard before the crash, in the library or in transcripts.json) is
        // not added twice
        let (on_start, on_end) = (h.start + offset, h.end + offset);
        if have
            .iter()
            .any(|&(s, e)| (s - on_start).abs() < 0.01 || overlaps(on_start, on_end, s, e))
            || lines_file
                .segments
                .iter()
                .any(|s| overlaps(h.start, h.end, s.audio_start_time, s.audio_end_time))
        {
            continue;
        }
        let clock = chrono::Local::now().format("%H:%M:%S").to_string();
        library
            .recording_add_line(
                meeting_id,
                &NewLine {
                    id: db::new_line_id(),
                    text: h.text.clone(),
                    clock: clock.clone(),
                    start: on_start,
                    end: on_end,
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
    Ok(added)
}

/// Tries again the stretches a finished recording's folder notes as not transcribed, from its
/// joined audio, when a model is ready. Only those stretches, so a line the person deleted
/// elsewhere does not come back. None when there was nothing to do.
async fn retry_lost(library: &Library, folder: &Path, how: &mut Recovery<'_>) -> Result<Option<Recovered>> {
    let Some(mut metadata) = Metadata::read(folder) else { return Ok(None) };
    if !metadata.untranscribed()
        || !metadata.may_try_again()
        || metadata.status != files::STATUS_COMPLETED
        || crate::retention::files::still_recording(folder)
    {
        return Ok(None);
    }
    let (Some(meeting_id), Some(audio)) = (metadata.meeting_id.clone(), join::joined_file(folder)) else {
        return Ok(None);
    };
    let Some(meeting) = library.meeting(&meeting_id).await? else { return Ok(None) };
    if !model_ready(&mut how.engine).await {
        return Ok(None);
    }
    metadata.count_try();
    metadata.write(folder)?;
    let of_words = |m: &Metadata| -> Vec<Loss> { m.losses.iter().filter(|l| l.kind == LossKind::Untranscribed).cloned().collect() };
    let before = of_words(&metadata);
    let stretches: Vec<(f64, f64)> = before.iter().map(|l| (l.at, l.at + l.seconds)).collect();
    let retried = super::heartbeat::touching(
        library,
        &meeting_id,
        super::heartbeat::EVERY,
        transcribe_lost(audio, stretches, &mut how.engine),
    );
    let Some(rest) = retried.await else { return Ok(None) };
    let offset = super::continuing::Continues::from_metadata(&metadata).map_or(0.0, |c| c.offset);
    let mut lines_file = TranscriptFile::read(folder).unwrap_or_default();
    let added = add_heard(library, &meeting_id, folder, offset, rest.heard, &mut lines_file).await?;
    // The words are in: now the note that keeps the audio goes
    let mut metadata = Metadata::read(folder).unwrap_or(metadata);
    metadata.losses.retain(|l| l.kind != LossKind::Untranscribed);
    metadata.losses.extend(rest.failed.iter().map(|&s| lost(s)));
    metadata.losses.sort_by(|a, b| a.at.total_cmp(&b.at));
    if !metadata.untranscribed() {
        metadata.forget_tries();
    }
    metadata.write(folder)?;
    let moved = |losses: Vec<Loss>| -> Vec<Loss> { losses.into_iter().map(|l| Loss { at: l.at + offset, ..l }).collect() };
    library.retried_notes(&meeting_id, &moved(before), &moved(of_words(&metadata))).await?;
    let problem = (!rest.failed.is_empty()).then(|| not_transcribed(&rest.failed, metadata.may_try_again()));
    Ok(Some(Recovered {
        meeting_id,
        title: meeting.title,
        lines: lines_file.segments.len().max(added),
        audio_file: None,
        from_earlier_app: false,
        problem,
    }))
}

/// Loads the model if there is one and it is not loaded yet; whether it can transcribe
async fn model_ready(engine: &mut Option<LazyEngine>) -> bool {
    let Some(mut lazy) = engine.take() else { return false };
    let loaded = tokio::task::spawn_blocking(move || {
        let ready = lazy.get().is_some();
        (lazy, ready)
    });
    let Ok((lazy, ready)) = loaded.await else { return false };
    *engine = Some(lazy);
    ready
}

/// Transcribes only `stretches` of the joined `audio`. None when no model can.
async fn transcribe_lost(audio: PathBuf, stretches: Vec<(f64, f64)>, engine: &mut Option<LazyEngine>) -> Option<Rest> {
    let mut lazy = engine.take()?;
    let done = tokio::task::spawn_blocking(move || {
        let language = lazy.language.clone();
        let rest = lazy.get().map(|e| {
            let mut heard = Vec::new();
            let failed = saved::transcribe_stretches(&audio, &stretches, e.as_mut(), language.as_deref(), |h| heard.push(h)).unwrap_or_else(|e| {
                eprintln!("recording: kept audio could not be read to try its words again: {e:#}");
                stretches.clone()
            });
            Rest { heard, failed }
        });
        (lazy, rest)
    });
    let (lazy, rest) = done.await.ok()?;
    *engine = Some(lazy);
    rest
}

/// What transcribing the rest of a recording gave
struct Rest {
    heard: Vec<saved::Heard>,
    /// Stretches that could not be transcribed, twice tried
    failed: Vec<(f64, f64)>,
}

/// Transcribes the saved audio after `from` seconds (the pieces, or the joined `audio` once
/// they are gone), loading the model if this is the first recording that needs it. None when
/// no model can transcribe.
async fn transcribe_rest(folder: &Path, from: f64, total: f64, audio: Option<PathBuf>, engine: &mut Option<LazyEngine>) -> Option<Rest> {
    let mut lazy = engine.take()?;
    let folder = folder.to_path_buf();
    let (lazy, rest) = tokio::task::spawn_blocking(move || {
        let language = lazy.language.clone();
        let rest = lazy.get().map(|e| {
            let mut heard = Vec::new();
            let failed = match saved::transcribe(&folder, from, None, audio.as_deref(), e.as_mut(), language.as_deref(), |h| {
                heard.push(h)
            }) {
                Ok(outcome) => outcome.failed,
                Err(e) => {
                    eprintln!("recording: saved audio not transcribed at recovery: {e:#}");
                    let end = heard.last().map_or(from, |h: &saved::Heard| h.end).max(from);
                    vec![(end, total.max(end))]
                }
            };
            Rest { heard, failed }
        });
        (lazy, rest)
    })
    .await
    .ok()?;
    *engine = Some(lazy);
    rest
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
