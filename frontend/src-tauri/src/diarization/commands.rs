//! Tauri commands for automatic speaker detection.

use super::embedder::SpeakerEmbedder;
use super::fbank::SAMPLE_RATE;
use super::labeling::{assign_speakers, LineInput, Options};
use super::model;
use super::timeline::{SpokenWord, Timeline};
use super::turns::{TurnFinder, MAX_VOICES};
use super::who::{parakeet_hearing, who_said_what, Line, Outcome, Said};
use crate::audio::decoder::decode_audio_file;
use crate::audio::retranscription::{find_audio_file, is_retranscription_in_progress};
use crate::database::repositories::{meeting::MeetingsRepository, people::PeopleRepository};
use crate::people::models::{MeetingSpeaker, SpeakerSuggestion};
use crate::state::AppState;
use log::{error as log_error, info as log_info};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// A line longer than this is measured on its first stretch only (keeps very long lines cheap).
const MAX_LINE_SECS: f64 = 20.0;

static DETECTING: AtomicBool = AtomicBool::new(false);
static DOWNLOADING: AtomicBool = AtomicBool::new(false);
/// Set by the person's Stop; cleared when a detection starts.
static STOP: AtomicBool = AtomicBool::new(false);
const STOPPED: &str = "Stopped. Nothing was changed.";

fn unless_stopped() -> anyhow::Result<()> {
    if STOP.load(Ordering::SeqCst) {
        anyhow::bail!(STOPPED);
    }
    Ok(())
}

/// Clears a busy flag when dropped, including on early returns and panics.
struct Busy(&'static AtomicBool);
impl Busy {
    fn acquire(flag: &'static AtomicBool) -> Option<Self> {
        (!flag.swap(true, Ordering::SeqCst)).then(|| Busy(flag))
    }
}
impl Drop for Busy {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

fn models_dir<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("models").join("speaker"))
        .map_err(|e| format!("Could not find the app data folder: {e}"))
}

#[derive(Serialize)]
pub struct SpeakerModelStatus {
    pub downloaded: bool,
    pub size_bytes: u64,
    /// The optional model that hears who speaks at every moment (plan Phase Z)
    pub turns_downloaded: bool,
    pub turns_size_bytes: u64,
}

#[derive(Serialize)]
pub struct DetectSpeakersResult {
    pub speakers: Vec<MeetingSpeaker>,
    pub lines_labeled: usize,
    pub lines_total: usize,
    /// Unnamed speakers whose voice matches someone named in an earlier meeting
    pub suggestions: Vec<SpeakerSuggestion>,
}

#[derive(Serialize)]
pub struct SplitSpeakerResult {
    pub speakers: Vec<MeetingSpeaker>,
    /// The speaker the second person was given
    pub new_key: String,
    /// The lines that are theirs now
    pub moved: Vec<String>,
}

#[derive(Clone, Serialize)]
struct DetectionProgress<'a> {
    meeting_id: &'a str,
    /// "decoding", "listening" (done of 100), "analyzing" (lines) or "clustering"
    phase: &'static str,
    done: usize,
    total: usize,
}

#[derive(Clone, Serialize)]
struct DownloadProgress {
    downloaded: u64,
    total: u64,
}

/// Is the on-device voice model already downloaded?
#[tauri::command]
pub async fn speaker_model_status<R: Runtime>(app: AppHandle<R>) -> Result<SpeakerModelStatus, String> {
    let dir = models_dir(&app)?;
    // Full checksum, not just presence: a wrong file counts as "not downloaded" so the UI offers a fresh one
    let (downloaded, turns_downloaded) =
        tokio::task::spawn_blocking(move || (model::VOICE.is_verified(&dir), model::TURNS.is_verified(&dir))).await.unwrap_or_default();
    Ok(SpeakerModelStatus { downloaded, size_bytes: model::VOICE.bytes, turns_downloaded, turns_size_bytes: model::TURNS.bytes })
}

/// One-time download of the voice model (about 26 MB), or with `turns` the optional one that hears
/// who speaks at every moment (about 106 MB). Emits `speaker-model-download-progress`.
#[tauri::command]
pub async fn speaker_model_download<R: Runtime>(app: AppHandle<R>, turns: Option<bool>) -> Result<(), String> {
    let wanted = if turns.unwrap_or(false) { &model::TURNS } else { &model::VOICE };
    let dir = models_dir(&app)?;
    let verified_dir = dir.clone();
    if tokio::task::spawn_blocking(move || wanted.is_verified(&verified_dir)).await.unwrap_or(false) {
        return Ok(());
    }
    let Some(_busy) = Busy::acquire(&DOWNLOADING) else {
        return Err("The speaker model is already downloading".to_string());
    };

    // log-ok: an app data, model or tool path; no meeting data
    log_info!("Downloading speaker model to {}", dir.display());
    let mut last_emitted = 0u64;
    wanted.download(&dir, |downloaded, total| {
        // About one event per 256 KB, and always the final one
        if downloaded - last_emitted >= 256 * 1024 || downloaded == total {
            last_emitted = downloaded;
            let _ = app.emit("speaker-model-download-progress", DownloadProgress { downloaded, total });
        }
    })
    .await
    .map(|_| ())
    .map_err(|e| {
        log_error!("Speaker model download failed: {e:#}");
        e.to_string()
    })
}

/// Work out who spoke each line of a saved meeting from the voices in its recording.
///
/// `num_speakers` is how many people spoke, if known (more reliable than guessing); `None`
/// estimates it. Replaces the meeting's current speaker labels but keeps names the user gave
/// wherever a voice still matches. Emits `speaker-detection-progress`.
///
/// Each speaker's average voice is kept on this computer so later meetings can suggest names;
/// pass `remember_voices: false` to keep nothing.
#[tauri::command]
pub async fn api_detect_speakers<R: Runtime>(
    app: AppHandle<R>,
    state: tauri::State<'_, AppState>,
    meeting_id: String,
    num_speakers: Option<u32>,
    remember_voices: Option<bool>,
) -> Result<DetectSpeakersResult, String> {
    detect_speakers(&app, state.db_manager.pool(), meeting_id, num_speakers, remember_voices).await
}

/// Stops a running detection at its next step. The meeting stays as it was.
#[tauri::command]
pub fn api_stop_detecting_speakers() {
    STOP.store(true, Ordering::SeqCst);
}

/// True while speaker detection runs, so the retention sweep leaves audio alone meanwhile.
pub(crate) fn is_detecting() -> bool {
    DETECTING.load(Ordering::SeqCst)
}

/// A meeting's lines with the voice heard in each.
struct MeasuredLines {
    /// Line id, start and end, for the lines that have timing
    timed: Vec<(String, f64, f64)>,
    inputs: Vec<LineInput>,
    lines_total: usize,
}

/// The meeting's audio file and the folder of the checked speaker models, or why there is none.
async fn audio_and_models<R: Runtime>(app: &AppHandle<R>, pool: &sqlx::SqlitePool, meeting_id: &str) -> Result<(PathBuf, PathBuf), String> {
    if is_retranscription_in_progress() {
        return Err("Wait for retranscription to finish before detecting speakers".to_string());
    }
    // A continued meeting whose file lacks some voices (silence, or a part kept apart)
    crate::continuation::refuse_detection(pool, meeting_id).await?;

    let meeting = MeetingsRepository::get_meeting_metadata(pool, meeting_id)
        .await
        .map_err(|e| format!("Could not load the meeting: {e}"))?
        .ok_or_else(|| "Meeting not found".to_string())?;
    let folder = meeting
        .folder_path
        .filter(|p| !p.trim().is_empty())
        .ok_or_else(|| "This meeting has no saved recording, so there is no audio to analyse".to_string())?;
    let audio_path = find_audio_file(Path::new(&folder)).map_err(|e| e.to_string())?;

    let models = models_dir(app)?;
    let verified_dir = models.clone();
    if !tokio::task::spawn_blocking(move || model::VOICE.is_verified(&verified_dir)).await.unwrap_or(false) {
        return Err("The speaker model is missing or is not the expected file. Open Detect speakers again to download it.".to_string());
    }
    Ok((audio_path, models))
}

const NO_TIMES: &str = "This transcript has no timing information, so voices cannot be matched to lines";

/// Listen to a saved meeting's recording and measure the voice in each line, or only in the lines
/// of one speaker. The caller holds the `DETECTING` flag.
async fn measure_lines<R: Runtime>(
    app: &AppHandle<R>,
    pool: &sqlx::SqlitePool,
    meeting_id: &str,
    only_speaker: Option<&str>,
) -> Result<MeasuredLines, String> {
    let (audio_path, models) = audio_and_models(app, pool, meeting_id).await?;
    let model_path = model::VOICE.path(&models);

    // Lines we can place in the recording
    let rows: Vec<(String, Option<f64>, Option<f64>)> = sqlx::query_as(
        "SELECT id, audio_start_time, audio_end_time FROM transcripts
         WHERE meeting_id = ? AND (? IS NULL OR speaker = ?) ORDER BY audio_start_time ASC",
    )
    .bind(meeting_id)
    .bind(only_speaker)
    .bind(only_speaker)
    .fetch_all(pool)
    .await
    .map_err(|e| format!("Could not load the transcript: {e}"))?;
    let lines_total = rows.len();
    let timed: Vec<(String, f64, f64)> = rows
        .into_iter()
        .filter_map(|(id, start, end)| match (start, end) {
            (Some(s), Some(e)) if e > s => Some((id, s, e)),
            _ => None,
        })
        .collect();
    if timed.is_empty() {
        return Err(NO_TIMES.to_string());
    }

    let progress_app = app.clone();
    let progress_meeting = meeting_id.to_string();
    let lines_for_blocking = timed.clone();

    // Decoding and the model are CPU-heavy; keep them off the async runtime
    let inputs = tokio::task::spawn_blocking(move || -> anyhow::Result<_> {
        let emit = |phase: &'static str, done: usize, total: usize| {
            let _ = progress_app.emit(
                "speaker-detection-progress",
                DetectionProgress { meeting_id: &progress_meeting, phase, done, total },
            );
        };
        emit("decoding", 0, 0);
        let samples = decode_audio_file(&audio_path)?.to_whisper_format();
        let mut embedder = SpeakerEmbedder::load(&model_path)?;

        let total = lines_for_blocking.len();
        let mut inputs = Vec::with_capacity(total);
        for (i, (_, start, end)) in lines_for_blocking.iter().enumerate() {
            let from = ((start * SAMPLE_RATE as f64) as usize).min(samples.len());
            let to = ((end.min(start + MAX_LINE_SECS) * SAMPLE_RATE as f64) as usize).min(samples.len());
            let embedding = if to > from { embedder.embed(&samples[from..to])? } else { None };
            inputs.push(LineInput { duration: end - start, embedding });
            if i % 5 == 0 || i + 1 == total {
                unless_stopped()?;
                emit("analyzing", i + 1, total);
            }
        }
        emit("clustering", total, total);
        Ok(inputs)
    })
    .await
    .map_err(|e| format!("Speaker detection stopped unexpectedly: {e}"))?
    .map_err(why_it_failed)?;
    Ok(MeasuredLines { timed, inputs, lines_total })
}

fn why_it_failed(e: anyhow::Error) -> String {
    if STOP.load(Ordering::SeqCst) {
        return STOPPED.to_string();
    }
    log_error!("Speaker detection failed: {e:#}");
    format!("Speaker detection failed: {e}")
}

/// The installed Parakeet model that can place words in time, if there is one.
fn installed_parakeet(models_root: &Path) -> Option<PathBuf> {
    use crate::model_manifest::{files_of, installed_path};
    ["parakeet-tdt-0.6b-v3-int8", "parakeet-tdt-0.6b-v2-int8"].into_iter().find_map(|model| {
        let files = files_of("parakeet", model);
        let here = |path: &PathBuf, bytes: u64| std::fs::metadata(path).map_or(false, |m| m.len() == bytes);
        let complete = !files.is_empty() && files.iter().all(|pin| installed_path(models_root, pin).map_or(false, |path| here(&path, pin.bytes)));
        complete.then(|| models_root.join("parakeet").join(model))
    })
}

/// Hear who speaks at every moment and give each line, or each part of one, to its speaker
/// (plan Phase Z). `None` when the optional model is not installed or cannot run here, so that the
/// ordinary way is used. The caller holds the `DETECTING` flag.
async fn hear_lines<R: Runtime>(
    app: &AppHandle<R>,
    pool: &sqlx::SqlitePool,
    meeting_id: &str,
    num_speakers: Option<usize>,
) -> Result<Option<(Vec<(String, Said)>, Outcome, usize)>, String> {
    let (audio_path, models) = audio_and_models(app, pool, meeting_id).await?;
    let verified_dir = models.clone();
    // It knows at most eight voices; a larger meeting is grouped the ordinary way
    if num_speakers.map_or(false, |n| n > MAX_VOICES)
        || !tokio::task::spawn_blocking(move || model::TURNS.is_verified(&verified_dir)).await.unwrap_or(false)
    {
        return Ok(None);
    }
    let rows: Vec<(String, String, Option<f64>, Option<f64>, bool)> = sqlx::query_as(
        "SELECT id, transcript, audio_start_time, audio_end_time, original_text IS NOT NULL OR speaker_by_hand = 1
         FROM transcripts WHERE meeting_id = ? ORDER BY audio_start_time ASC",
    )
    .bind(meeting_id)
    .fetch_all(pool)
    .await
    .map_err(|e| format!("Could not load the transcript: {e}"))?;
    let lines_total = rows.len();
    let (ids, lines): (Vec<String>, Vec<Line>) = rows
        .into_iter()
        .filter_map(|(id, text, start, end, keep_whole)| match (start, end) {
            (Some(start), Some(end)) if end > start => Some((id, Line { text, start, end, keep_whole })),
            _ => None,
        })
        .unzip();
    if lines.is_empty() {
        return Err(NO_TIMES.to_string());
    }

    let progress_app = app.clone();
    let progress_meeting = meeting_id.to_string();
    let heard = tokio::task::spawn_blocking(move || -> anyhow::Result<Outcome> {
        let emit = |phase: &'static str, done: usize, total: usize| {
            let _ = progress_app.emit(
                "speaker-detection-progress",
                DetectionProgress { meeting_id: &progress_meeting, phase, done, total },
            );
        };
        emit("decoding", 0, 0);
        let samples = decode_audio_file(&audio_path)?.to_whisper_format();
        unless_stopped()?;
        // Each large model leaves memory before the next one comes in
        let timeline = {
            let mut finder = TurnFinder::load(&model::TURNS.path(&models))?;
            emit("listening", 0, 100);
            Timeline::new(&finder.listen(&samples, |share| {
                emit("listening", (share * 100.0) as usize, 100);
                unless_stopped()
            })?)
        };
        let mut embedder = SpeakerEmbedder::load(&model::VOICE.path(&models))?;
        let parakeet_dir = models.parent().and_then(installed_parakeet);
        let mut parakeet = None;
        let mut hearing = |part: &[f32]| -> anyhow::Result<Vec<SpokenWord>> {
            if parakeet.is_none() {
                let dir = parakeet_dir.as_ref().ok_or_else(|| anyhow::anyhow!("Parakeet is not installed"))?;
                parakeet = Some(crate::parakeet_engine::ParakeetModel::new(dir, true).map_err(|e| anyhow::anyhow!("{e}"))?);
            }
            let Some(model) = parakeet.as_mut() else { return Ok(Vec::new()) };
            parakeet_hearing(model)(part)
        };
        let total = lines.len();
        who_said_what(timeline, &lines, num_speakers, &samples, &mut embedder, parakeet_dir.is_some().then_some(&mut hearing as _), |done| {
            emit("analyzing", done, total);
            unless_stopped()
        })
    })
    .await
    .map_err(|e| format!("Speaker detection stopped unexpectedly: {e}"))?;
    match heard {
        // Nobody heard (a very faint recording): the ordinary way still tells lines apart
        Ok(outcome) if outcome.voices.is_empty() => Ok(None),
        Ok(outcome) => Ok(Some((ids.into_iter().zip(outcome.lines.iter().cloned()).collect(), outcome, lines_total))),
        Err(e) if STOP.load(Ordering::SeqCst) => Err(why_it_failed(e)),
        Err(e) => {
            log_error!("The speaker turn model could not be used; grouping by line instead: {e:#}");
            Ok(None)
        }
    }
}

/// Speaker detection for one meeting, also run by the finalizer when detect-on-save is on.
pub(crate) async fn detect_speakers<R: Runtime>(
    app: &AppHandle<R>,
    pool: &sqlx::SqlitePool,
    meeting_id: String,
    num_speakers: Option<u32>,
    remember_voices: Option<bool>,
) -> Result<DetectSpeakersResult, String> {
    let Some(_busy) = Busy::acquire(&DETECTING) else {
        return Err("Speaker detection is already running".to_string());
    };
    log_info!("Detecting speakers for {} (requested speakers: {:?})", meeting_id, num_speakers);
    STOP.store(false, Ordering::SeqCst);
    let num_speakers = num_speakers.map(|n| n as usize);
    let (lines, voices, lines_total) = match hear_lines(app, pool, &meeting_id, num_speakers).await? {
        Some((lines, outcome, total)) => (lines, outcome.voices, total),
        None => {
            let MeasuredLines { timed, inputs, lines_total } = measure_lines(app, pool, &meeting_id, None).await?;
            let options = Options { num_speakers, ..Options::default() };
            let labeling = tokio::task::spawn_blocking(move || assign_speakers(&inputs, &options))
                .await
                .map_err(|e| format!("Speaker detection stopped unexpectedly: {e}"))?;
            let lines = timed.into_iter().zip(labeling.labels).map(|((id, _, _), who)| (id, Said::Whole(Some(who)))).collect();
            (lines, labeling.voices, lines_total)
        }
    };
    let lines_labeled = lines.iter().filter(|(_, said)| !matches!(said, Said::Whole(None))).count();
    let remembered = if remember_voices.unwrap_or(true) { voices.as_slice() } else { &[] };
    let speakers = PeopleRepository::apply_heard_lines(pool, &meeting_id, &lines, remembered)
        .await
        .map_err(|e| e.to_string())?;
    crate::markdown_export::schedule(pool, &meeting_id, crate::markdown_export::CHANGE_DELAY);
    // A failure to guess names must never undo a successful detection
    let suggestions = PeopleRepository::suggest_people_for_meeting(pool, &meeting_id).await.unwrap_or_else(|e| {
        log_error!("Could not suggest names for {}: {}", meeting_id, e);
        Vec::new()
    });

    log_info!("Detected {} speakers in {}", speakers.len(), meeting_id);
    Ok(DetectSpeakersResult { speakers, lines_labeled, lines_total, suggestions })
}

/// A second person must be heard for at least this long to be given a speaker of their own.
const SECOND_PERSON_SECS: f64 = 3.0;

struct HeardLine {
    id: String,
    said: Said,
    secs: f64,
    /// One of the lines of the speaker being split
    theirs: bool,
}

/// The two people heard most in one speaker's lines, the one who spoke more first, and the lines
/// of each. Every line that is not the second's goes to the first. `None` when only one is really
/// there: a voice heard more in other speakers' lines already has a speaker.
fn two_people(lines: &[HeardLine]) -> Option<([usize; 2], [Vec<String>; 2])> {
    let who = |said: &Said| match said {
        Said::Whole(who) => *who,
        Said::Split(pieces) => {
            let spoke = |v: usize| -> f64 { pieces.iter().filter(|p| p.voice == v).map(|p| p.end - p.start).sum() };
            pieces.iter().map(|p| p.voice).max_by(|&a, &b| spoke(a).total_cmp(&spoke(b)))
        }
    };
    let secs = |v: usize, theirs: bool| -> f64 { lines.iter().filter(|l| l.theirs == theirs && who(&l.said) == Some(v)).map(|l| l.secs).sum() };
    let mut order: Vec<usize> = (0..MAX_VOICES).filter(|&v| secs(v, true) > 0.0).collect();
    order.sort_by(|&a, &b| secs(b, true).total_cmp(&secs(a, true)));
    let more = *order.first()?;
    let less = order[1..].iter().copied().find(|&v| secs(v, true) >= SECOND_PERSON_SECS && secs(v, true) > secs(v, false))?;
    let (second, first): (Vec<_>, Vec<_>) = lines.iter().filter(|l| l.theirs).partition(|l| who(&l.said) == Some(less));
    let ids = |lines: Vec<&HeardLine>| lines.into_iter().map(|l| l.id.clone()).collect();
    Some(([more, less], [ids(first), ids(second)]))
}

/// One speaker is really two people: tell their voices apart in the recording and give the second
/// one a speaker of their own. Every other speaker, and every name, stays as it is. "Same person
/// as" puts the two back together.
#[tauri::command]
pub async fn api_split_meeting_speaker<R: Runtime>(
    app: AppHandle<R>,
    state: tauri::State<'_, AppState>,
    meeting_id: String,
    speaker_key: String,
) -> Result<SplitSpeakerResult, String> {
    let pool = state.db_manager.pool();
    let Some(_busy) = Busy::acquire(&DETECTING) else {
        return Err("Speaker detection is already running".to_string());
    };
    STOP.store(false, Ordering::SeqCst);
    // The turn model may already hear two people where this meeting has one
    if let Some((lines, outcome, _)) = hear_lines(&app, pool, &meeting_id, None).await? {
        let facts: Vec<(String, f64, bool)> = sqlx::query_as(
            "SELECT id, audio_end_time - audio_start_time, COALESCE(speaker = ?, 0) FROM transcripts
             WHERE meeting_id = ? AND audio_end_time > audio_start_time",
        )
            .bind(&speaker_key)
            .bind(&meeting_id)
            .fetch_all(pool)
            .await
            .map_err(|e| format!("Could not load the transcript: {e}"))?;
        let facts: std::collections::HashMap<String, (f64, bool)> = facts.into_iter().map(|(id, secs, theirs)| (id, (secs, theirs))).collect();
        let lines: Vec<HeardLine> = lines
            .into_iter()
            .filter_map(|(id, said)| facts.get(&id).map(|&(secs, theirs)| HeardLine { id, said, secs, theirs }))
            .collect();
        if let Some(([more, less], sides)) = two_people(&lines) {
            let voices = [outcome.voices[more].as_ref(), outcome.voices[less].as_ref()];
            let (speakers, new_key, moved) = PeopleRepository::split_speaker(pool, &meeting_id, &speaker_key, [&sides[0], &sides[1]], voices)
                .await
                .map_err(|e| e.to_string())?;
            crate::markdown_export::schedule(pool, &meeting_id, crate::markdown_export::CHANGE_DELAY);
            log_info!("Split a speaker in {}: {} lines moved", meeting_id, moved.len());
            return Ok(SplitSpeakerResult { speakers, new_key, moved });
        }
    }
    let MeasuredLines { timed, inputs, .. } = measure_lines(&app, pool, &meeting_id, Some(&speaker_key)).await?;
    // Ordinary detection, told there are two people. A grouping written for this job alone did worse
    // on real recordings (70 against 72 percent of lines; see the Phase W deviations log).
    let seconds: Vec<f64> = inputs.iter().map(|line| line.duration).collect();
    let labeling = tokio::task::spawn_blocking(move || assign_speakers(&inputs, &Options { num_speakers: Some(2), ..Options::default() }))
        .await
        .map_err(|e| format!("Splitting stopped unexpectedly: {e}"))?;
    if labeling.num_speakers != 2 {
        return Err("Only one voice could be heard in these lines. Move lines one at a time instead: click the name on a line, then This line only.".to_string());
    }
    let spoke = |who: usize| -> f64 { seconds.iter().zip(&labeling.labels).filter(|(_, &l)| l == who).map(|(s, _)| s).sum() };
    let more = usize::from(spoke(1) > spoke(0));

    let lines_of = |who: usize| -> Vec<String> {
        timed.iter().zip(&labeling.labels).filter(|(_, &l)| l == who).map(|((id, _, _), _)| id.clone()).collect()
    };
    let voices = [labeling.voices[more].as_ref(), labeling.voices[1 - more].as_ref()];
    let (speakers, new_key, moved) =
        PeopleRepository::split_speaker(pool, &meeting_id, &speaker_key, [&lines_of(more), &lines_of(1 - more)], voices)
            .await
            .map_err(|e| e.to_string())?;
    crate::markdown_export::schedule(pool, &meeting_id, crate::markdown_export::CHANGE_DELAY);
    log_info!("Split a speaker in {}: {} lines moved", meeting_id, moved.len());
    Ok(SplitSpeakerResult { speakers, new_key, moved })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_people_in_one_speakers_lines_are_found_and_one_is_not_made_two() {
        let line = |id: &str, who: Option<usize>, secs: f64, theirs: bool| HeardLine { id: id.to_string(), said: Said::Whole(who), secs, theirs };
        let mut lines = vec![line("a", Some(3), 9.0, true), line("b", Some(1), 4.0, true), line("d", None, 2.0, true), line("e", Some(5), 1.0, true), line("other", Some(2), 9.0, false)];
        let (who, sides) = two_people(&lines).unwrap();
        assert_eq!(who, [3, 1]);
        assert_eq!(sides, [vec!["a".to_string(), "d".into(), "e".into()], vec!["b".to_string()]]);
        // That voice already has a speaker: these are stray lines, not a hidden person
        lines.push(line("ben", Some(1), 30.0, false));
        assert!(two_people(&lines).is_none());
        assert!(two_people(&lines[..1]).is_none());
        assert!(two_people(&[]).is_none());
    }
}
