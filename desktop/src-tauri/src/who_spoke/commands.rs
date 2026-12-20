//! What the window can ask of speaker detection, and the worker that runs it.
//!
//! One detection at a time, on its own threads, so a recording never waits for it. A detection is
//! refused while a recording is going or being saved (it would compete with the live transcript)
//! and while an import runs; "Detect speakers when a recording ends" starts one right after the
//! save instead. The retention sweep waits while a detection reads the audio. Progress arrives as
//! `speaker-detection` events; Stop leaves the meeting as it was.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::anyhow;
use serde::Serialize;
use tauri::{Emitter, Manager};

use super::apply::{self, Line};
use super::detect::{self, Heard, Sides, Step, STOPPED};
use super::models::{ModelRow, SpeakerModels, DOWNLOAD_EVENT, TURNS, VOICES};
use super::turns;
use super::voice::VoiceModel;
use crate::library::Library;
use crate::recording::commands::Recorder;

/// The event that carries a detection's progress
pub const PROGRESS_EVENT: &str = "speaker-detection";
/// Sent when a detection changed a meeting's speakers (also one started at the end of a recording)
pub const DONE_EVENT: &str = "speakers-detected";

static DETECTING: AtomicBool = AtomicBool::new(false);

/// True while a detection reads a meeting's audio (the retention sweep waits)
pub fn detecting() -> bool {
    DETECTING.load(Ordering::SeqCst)
}

/// Held while a detection runs; lets go when dropped, also on an error or a panic
struct Running;

impl Running {
    fn take() -> Option<Running> {
        (!DETECTING.swap(true, Ordering::SeqCst)).then_some(Running)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        DETECTING.store(false, Ordering::SeqCst);
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Progress {
    pub meeting_id: String,
    /// "reading", "listening", "measuring" or "grouping"
    pub step: &'static str,
    pub done: usize,
    pub total: usize,
}

pub struct Detector {
    models: Arc<SpeakerModels>,
    stop: AtomicBool,
    now: Mutex<Option<Progress>>,
}

impl Detector {
    pub fn new(models_root: PathBuf) -> Self {
        Self {
            models: Arc::new(SpeakerModels::new(models_root, crate::speech::download::Downloader::default())),
            stop: AtomicBool::new(false),
            now: Mutex::new(None),
        }
    }

    pub fn models(&self) -> &Arc<SpeakerModels> {
        &self.models
    }

    fn report(&self, progress: Option<Progress>) {
        *self.now.lock().unwrap_or_else(|e| e.into_inner()) = progress;
    }

    fn running(&self) -> Option<Progress> {
        self.now.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// What the detection dialog shows for one meeting
#[derive(Debug, Clone, Serialize)]
pub struct DetectionView {
    pub models: Vec<ModelRow>,
    /// Why speakers cannot be detected in this meeting (no audio, another device), if so
    pub reason: Option<String>,
    pub has_speakers: bool,
    /// The detection running now, in any meeting
    pub running: Option<Progress>,
    pub detect_on_save: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Detected {
    pub speakers: usize,
    pub lines_labeled: usize,
    pub lines_total: usize,
    /// The optional model was used
    pub better: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TwoPeople {
    pub new_key: String,
    pub moved: usize,
}

type DetectorState<'a> = tauri::State<'a, Arc<Detector>>;

fn library<'a>(state: &'a tauri::State<'_, crate::State>) -> Result<&'a Arc<Library>, String> {
    state.0.as_ref().map_err(Clone::clone)
}

fn plain(e: anyhow::Error) -> String {
    eprintln!("speakers: {e:#}");
    e.to_string()
}

/// Why a detection cannot start now, if so
fn refusal(app: &tauri::AppHandle) -> Option<&'static str> {
    if app.try_state::<Arc<Recorder>>().is_some_and(|r| r.is_recording()) {
        return Some("Speakers can be detected once the recording is saved.");
    }
    if crate::import::commands::busy() {
        return Some("Wait for the import to finish before detecting speakers.");
    }
    None
}

/// The meeting's audio read into 16 kHz samples, and its lines
async fn read_meeting(library: &Library, meeting_id: &str, only: Option<&str>) -> Result<(Vec<f32>, Vec<Line>, usize), String> {
    let audio = apply::audio_for(library, meeting_id).await.map_err(plain)??;
    let (lines, total) = apply::lines_of(library, meeting_id, only).await.map_err(plain)?;
    if lines.is_empty() {
        return Err("This transcript has no times, so voices cannot be matched to its lines.".into());
    }
    let name = apply::file_name(&audio);
    let samples = tauri::async_runtime::spawn_blocking(move || crate::speech::audio::read_file(&audio))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| {
            eprintln!("speakers: the audio ({name}) could not be read: {e:#}");
            "The recording could not be read, so speakers cannot be detected from it.".to_string()
        })?;
    Ok((samples, lines, total))
}

/// Runs one detection. Used by the dialog and by detection at the end of a recording.
pub async fn run(
    app: &tauri::AppHandle,
    detector: &Arc<Detector>,
    library: &Arc<Library>,
    meeting_id: &str,
    people: Option<usize>,
    remember: bool,
) -> Result<Detected, String> {
    if let Some(why) = refusal(app) {
        return Err(why.into());
    }
    let Some(_running) = Running::take() else {
        return Err("Speakers are being detected in another meeting. Try again when it is done.".into());
    };
    detector.stop.store(false, Ordering::SeqCst);
    let emit = progress_sender(app, detector, meeting_id);
    emit(Step::Reading);
    let result = detect_now(detector, library, meeting_id, people, &emit).await;
    detector.report(None);
    let (heard, total, better) = result?;
    let labeled = heard.lines.iter().filter(|(_, s)| !matches!(s, apply::Said::Whole(None))).count();
    let voices = if remember { heard.voices.clone() } else { Vec::new() };
    let speakers = library.speakers_detected(meeting_id, &heard.lines, &voices).await.map_err(plain)?;
    eprintln!("speakers: {speakers} found in a meeting ({labeled} of {total} lines)");
    let _ = app.emit(DONE_EVENT, meeting_id);
    Ok(Detected {
        speakers,
        lines_labeled: labeled,
        lines_total: total,
        better,
    })
}

fn progress_sender(app: &tauri::AppHandle, detector: &Arc<Detector>, meeting_id: &str) -> impl Fn(Step) + Send + Sync + Clone + 'static {
    let (app, detector, meeting_id) = (app.clone(), detector.clone(), meeting_id.to_string());
    move |step| {
        let (name, done, total) = match step {
            Step::Reading => ("reading", 0, 0),
            Step::Listening(share) => ("listening", (share.clamp(0.0, 1.0) * 100.0) as usize, 100),
            Step::Measuring(done, total) => ("measuring", done, total),
            Step::Grouping => ("grouping", 0, 0),
        };
        let progress = Progress {
            meeting_id: meeting_id.clone(),
            step: name,
            done,
            total,
        };
        detector.report(Some(progress.clone()));
        let _ = app.emit(PROGRESS_EVENT, progress);
    }
}

async fn detect_now(
    detector: &Arc<Detector>,
    library: &Library,
    meeting_id: &str,
    people: Option<usize>,
    emit: &(impl Fn(Step) + Send + Sync + Clone + 'static),
) -> Result<(Heard, usize, bool), String> {
    let voice_file = models_ready(detector)?;
    let (samples, lines, total) = read_meeting(library, meeting_id, None).await?;
    let turns_file = detector
        .models
        .ready(TURNS)
        .filter(|_| people.is_none_or(|n| n <= turns::MOST_VOICES));
    let parakeet = parakeet_folder(library);
    let (detector, emit) = (detector.clone(), emit.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let mut progress = |step: Step| -> anyhow::Result<()> {
            if detector.stop.load(Ordering::SeqCst) {
                return Err(anyhow!(STOPPED));
            }
            emit(step);
            Ok(())
        };
        let mut model = VoiceModel::load(&voice_file)?;
        if let Some(turns_file) = turns_file {
            match turns::by_turns(&samples, &lines, people, &turns_file, &mut model, parakeet.as_ref(), &mut progress) {
                Ok(Some(heard)) => return Ok((heard, total, true)),
                // Nobody heard (a very faint recording): the ordinary way still tells lines apart
                Ok(None) => {}
                Err(e) if detector.stop.load(Ordering::SeqCst) => return Err(e),
                Err(e) => eprintln!("speakers: Better detection could not be used, so lines are grouped the ordinary way: {e:#}"),
            }
        }
        Ok((detect::by_lines(&samples, &lines, people, &mut model, &mut progress)?, total, false))
    })
    .await
    .map_err(|e| format!("Speaker detection stopped unexpectedly: {e}"))?
    .map_err(|e: anyhow::Error| {
        if e.to_string() == STOPPED {
            STOPPED.to_string()
        } else {
            plain(e.context("detection failed"))
        }
    })
}

fn models_ready(detector: &Detector) -> Result<PathBuf, String> {
    detector
        .models
        .ready(VOICES)
        .ok_or_else(|| "Download the speaker model first (Settings, Transcription).".to_string())
}

/// The Parakeet model on this computer, which can say when each word was spoken (Better detection
/// uses it to cut a line where the speaker changes)
fn parakeet_folder(_library: &Library) -> Option<turns::Hearing> {
    None
}

#[tauri::command]
pub async fn speaker_detection(
    state: tauri::State<'_, crate::State>,
    detector: DetectorState<'_>,
    meeting_id: String,
) -> Result<DetectionView, String> {
    let library = library(&state)?;
    let reason = apply::audio_for(library, &meeting_id).await.map_err(plain)?.err();
    Ok(DetectionView {
        models: detector.models.rows(),
        reason,
        has_speakers: library.has_speakers(&meeting_id).await.map_err(plain)?,
        running: detector.running(),
        detect_on_save: library.retention_setting().await.map_err(plain)?.detect_on_save,
    })
}

#[tauri::command]
pub fn speaker_models(detector: DetectorState<'_>) -> Vec<ModelRow> {
    detector.models.rows()
}

#[tauri::command]
pub fn speaker_model_download(app: tauri::AppHandle, detector: DetectorState<'_>, model: String) -> Result<(), String> {
    detector.models.start_download(&model, move |event| {
        let _ = app.emit(DOWNLOAD_EVENT, event);
    })
}

#[tauri::command]
pub fn speaker_model_cancel(detector: DetectorState<'_>, model: String) {
    detector.models.cancel_download(&model);
}

#[tauri::command]
pub async fn speakers_detect(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::State>,
    detector: DetectorState<'_>,
    meeting_id: String,
    people: Option<u32>,
    remember: Option<bool>,
) -> Result<Detected, String> {
    let library = library(&state)?.clone();
    let people = people.map(|n| n.clamp(1, 20) as usize);
    run(&app, detector.inner(), &library, &meeting_id, people, remember.unwrap_or(true)).await
}

#[tauri::command]
pub fn speakers_detect_stop(detector: DetectorState<'_>) {
    detector.stop.store(true, Ordering::SeqCst);
}

#[tauri::command]
pub async fn speaker_two_people(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::State>,
    detector: DetectorState<'_>,
    meeting_id: String,
    key: String,
) -> Result<TwoPeople, String> {
    let library = library(&state)?.clone();
    if let Some(why) = refusal(&app) {
        return Err(why.into());
    }
    let Some(_running) = Running::take() else {
        return Err("Speakers are being detected in another meeting. Try again when it is done.".into());
    };
    let detector = detector.inner().clone();
    detector.stop.store(false, Ordering::SeqCst);
    let emit = progress_sender(&app, &detector, &meeting_id);
    emit(Step::Reading);
    let found = two_now(&detector, &library, &meeting_id, &key, &emit).await;
    detector.report(None);
    let (sides, voices) = found?;
    let (new_key, moved) = library
        .speaker_two_people(&meeting_id, &key, [&sides[0], &sides[1]], [voices[0].as_ref(), voices[1].as_ref()])
        .await
        .map_err(plain)?;
    let _ = app.emit(DONE_EVENT, &meeting_id);
    Ok(TwoPeople { new_key, moved })
}

async fn two_now(
    detector: &Arc<Detector>,
    library: &Library,
    meeting_id: &str,
    key: &str,
    emit: &(impl Fn(Step) + Send + Sync + Clone + 'static),
) -> Result<Sides, String> {
    let voice_file = models_ready(detector)?;
    let (samples, theirs, _) = read_meeting(library, meeting_id, Some(key)).await?;
    let turns_file = detector.models.ready(TURNS);
    let all = if turns_file.is_some() {
        apply::lines_of(library, meeting_id, None).await.map_err(plain)?.0
    } else {
        Vec::new()
    };
    let (detector, emit, key) = (detector.clone(), emit.clone(), key.to_string());
    tauri::async_runtime::spawn_blocking(move || {
        let mut progress = |step: Step| -> anyhow::Result<()> {
            if detector.stop.load(Ordering::SeqCst) {
                return Err(anyhow!(STOPPED));
            }
            emit(step);
            Ok(())
        };
        let mut model = VoiceModel::load(&voice_file)?;
        if let Some(turns_file) = turns_file {
            // Better detection may already hear two people where the meeting has one
            match turns::two_by_turns(&samples, &all, &theirs, &key, &turns_file, &mut model, &mut progress) {
                Ok(Some(sides)) => return Ok(sides),
                Ok(None) => {}
                Err(e) if detector.stop.load(Ordering::SeqCst) => return Err(e),
                Err(e) => eprintln!("speakers: Better detection could not tell the voices apart: {e:#}"),
            }
        }
        detect::two_by_lines(&samples, &theirs, &mut model, &mut progress)
    })
    .await
    .map_err(|e| format!("Splitting stopped unexpectedly: {e}"))?
    .map_err(|e: anyhow::Error| {
        let text = e.to_string();
        if text == STOPPED || text.starts_with("Only one voice") {
            text
        } else {
            plain(e.context("splitting failed"))
        }
    })
}

#[tauri::command]
pub async fn speakers_set_detect_on_save(state: tauri::State<'_, crate::State>, on: bool) -> Result<(), String> {
    library(&state)?.set_detect_on_save(on).await.map_err(plain)
}

/// After a recording is saved: with "Detect speakers when a recording ends" on, detection runs in
/// the background. A failure is logged and changes nothing.
pub fn after_save(app: &tauri::AppHandle, meeting_id: &str) {
    let (app, meeting_id) = (app.clone(), meeting_id.to_string());
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<crate::State>() else { return };
        let Ok(library) = state.0.clone() else { return };
        let Some(detector) = app.try_state::<Arc<Detector>>().map(|d| d.inner().clone()) else {
            return;
        };
        match library.wants_detection_on_save(&meeting_id).await {
            Ok(true) => {}
            Ok(false) => return,
            Err(e) => {
                eprintln!("speakers: the detect-on-save setting could not be read: {e:#}");
                return;
            }
        }
        if detector.models.ready(VOICES).is_none() {
            eprintln!("speakers: detection after the recording skipped: the speaker model is not downloaded");
            return;
        }
        // The save has just ended; the recorder lets go a moment later
        for _ in 0..20 {
            if refusal(&app).is_none() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        if let Err(e) = run(&app, &detector, &library, &meeting_id, None, true).await {
            eprintln!("speakers: detection after the recording did not finish: {e}");
        }
    });
}
