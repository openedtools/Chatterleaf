//! What the window can ask of speaker detection, and the worker that runs it.
//!
//! One detection at a time, on its own threads, so a recording never waits for it. A detection is
//! refused while a recording is going or being saved (it would compete with the live transcript)
//! and while an import runs; "Detect speakers when a recording ends" starts one right after the
//! save instead. The retention sweep waits while a detection reads the audio. Progress arrives as
//! `speaker-detection` events; Stop leaves the meeting as it was.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::anyhow;
use serde::Serialize;
use tauri::{Emitter, Manager};

use super::apply::{self, Line};
use super::detect::{self, Heard, Sides, Step, STOPPED};
use super::models::{ModelRow, SpeakerModels, DOWNLOAD_EVENT, VOICES};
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

static PENDING: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// True while detection on save has yet to finish with a meeting: the retention sweep leaves it
/// unstamped, so "right after save" can still delete its audio once detection is over
pub fn pending(meeting_id: &str) -> bool {
    PENDING.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|m| m == meeting_id)
}

/// True while any meeting waits for detection on save
pub fn any_pending() -> bool {
    !PENDING.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// The speaker model is downloaded, so detection on save can run
pub fn can_detect(app: &tauri::AppHandle) -> bool {
    app.try_state::<Arc<Detector>>().is_some_and(|d| d.models.ready(VOICES).is_some())
}

/// A meeting waiting for detection on save; no longer pending when dropped
pub struct Pending(String);

impl Pending {
    pub fn start(meeting_id: &str) -> Pending {
        PENDING.lock().unwrap_or_else(|e| e.into_inner()).push(meeting_id.to_string());
        Pending(meeting_id.to_string())
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        let mut all = PENDING.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(at) = all.iter().position(|m| *m == self.0) {
            all.remove(at);
        }
    }
}

/// Said when a recording starts while speakers are being detected
pub const RECORDING_STARTED: &str = "A recording started, so speaker detection stopped. Nothing was changed.";

/// Why a detection ends early: a recording started (it needs the computer more), or Stop
pub fn halt(stop: bool, recording: bool) -> Option<&'static str> {
    if recording {
        Some(RECORDING_STARTED)
    } else if stop {
        Some(STOPPED)
    } else {
        None
    }
}

/// Held while a detection runs; lets go when dropped, also on an error or a panic
struct Running;

impl Running {
    fn take() -> Option<Running> {
        (!DETECTING.swap(true, Ordering::SeqCst)).then_some(Running)
    }

    /// Takes the detection, then waits for any audio delete already going to finish, so a delete
    /// never removes audio a detection is reading (see `AudioDelete`)
    async fn take_after_deletes() -> Option<Running> {
        let running = Running::take()?;
        while DELETING.load(Ordering::SeqCst) > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        Some(running)
    }
}

/// Deletes of a meeting's audio going now (a meeting deleted, Delete audio now, a delete retried)
static DELETING: AtomicUsize = AtomicUsize::new(0);

/// Said when a delete is asked for while speakers are being detected
pub const DETECTING_NOW: &str = "Not while speakers are being detected: detection is reading a recording. Try again when it is done.";

/// Held while a meeting's audio may be deleted. Refused while a detection runs, and a detection
/// starting meanwhile waits until it is dropped: each marks itself before looking at the other,
/// so at least one of them sees the other.
pub struct AudioDelete(());

impl AudioDelete {
    pub fn begin() -> Option<AudioDelete> {
        DELETING.fetch_add(1, Ordering::SeqCst);
        if DETECTING.load(Ordering::SeqCst) {
            DELETING.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(AudioDelete(()))
    }

    /// As `begin`, also refused while detection on save has yet to run on this meeting
    pub fn begin_for(meeting_id: &str) -> Result<AudioDelete, String> {
        if pending(meeting_id) {
            return Err(DETECTING_NOW.into());
        }
        AudioDelete::begin().ok_or_else(|| DETECTING_NOW.to_string())
    }
}

impl Drop for AudioDelete {
    fn drop(&mut self) {
        DELETING.fetch_sub(1, Ordering::SeqCst);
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
    /// The recorder, to stop when a recording starts (set by the first detection)
    recorder: std::sync::OnceLock<Arc<Recorder>>,
    now: Mutex<Option<Progress>>,
}

impl Detector {
    pub fn new(models_root: PathBuf) -> Self {
        Self {
            models: Arc::new(SpeakerModels::new(models_root, crate::speech::download::Downloader::default())),
            stop: AtomicBool::new(false),
            recorder: std::sync::OnceLock::new(),
            now: Mutex::new(None),
        }
    }

    pub fn models(&self) -> &Arc<SpeakerModels> {
        &self.models
    }

    fn watch(&self, app: &tauri::AppHandle) {
        if let Some(recorder) = app.try_state::<Arc<Recorder>>() {
            let _ = self.recorder.set(recorder.inner().clone());
        }
    }

    /// Why the detection must end now: Stop, or a recording that started meanwhile
    fn halted(&self) -> Option<&'static str> {
        halt(
            self.stop.load(Ordering::SeqCst),
            self.recorder.get().is_some_and(|r| r.is_recording()),
        )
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
    let Some(_running) = Running::take_after_deletes().await else {
        return Err("Speakers are being detected in another meeting. Try again when it is done.".into());
    };
    detector.stop.store(false, Ordering::SeqCst);
    detector.watch(app);
    let emit = progress_sender(app, detector, meeting_id);
    emit(Step::Reading);
    let result = detect_now(detector, library, meeting_id, people, &emit).await;
    detector.report(None);
    let (heard, total) = result?;
    // Stop, or a recording started, after the last step: nothing is written
    if let Some(why) = detector.halted() {
        return Err(why.into());
    }
    let labeled = heard.lines.iter().filter(|(_, s)| !matches!(s, apply::Said::Whole(None))).count();
    let voices = if remember { heard.voices.clone() } else { Vec::new() };
    let speakers = library.speakers_detected(meeting_id, &heard.lines, &voices).await.map_err(plain)?;
    eprintln!("speakers: {speakers} found in a meeting ({labeled} of {total} lines)");
    let _ = app.emit(DONE_EVENT, meeting_id);
    Ok(Detected {
        speakers,
        lines_labeled: labeled,
        lines_total: total,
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
) -> Result<(Heard, usize), String> {
    let voice_file = models_ready(detector)?;
    let (samples, lines, total) = read_meeting(library, meeting_id, None).await?;
    let (detector, emit) = (detector.clone(), emit.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let mut progress = |step: Step| -> anyhow::Result<()> {
            if let Some(why) = detector.halted() {
                return Err(anyhow!(why));
            }
            emit(step);
            Ok(())
        };
        let mut model = VoiceModel::load(&voice_file)?;
        Ok((detect::by_lines(&samples, &lines, people, &mut model, &mut progress)?, total))
    })
    .await
    .map_err(|e| format!("Speaker detection stopped unexpectedly: {e}"))?
    .map_err(|e: anyhow::Error| {
        let text = e.to_string();
        if text == STOPPED || text == RECORDING_STARTED {
            text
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

/// The speaker models and "Detect speakers when a recording ends", for Settings
#[derive(Debug, Clone, Serialize)]
pub struct SpeakerSettings {
    pub models: Vec<ModelRow>,
    pub detect_on_save: bool,
}

#[tauri::command]
pub async fn speaker_models(state: tauri::State<'_, crate::State>, detector: DetectorState<'_>) -> Result<SpeakerSettings, String> {
    Ok(SpeakerSettings {
        models: detector.models.rows(),
        detect_on_save: library(&state)?.retention_setting().await.map_err(plain)?.detect_on_save,
    })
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
    let Some(_running) = Running::take_after_deletes().await else {
        return Err("Speakers are being detected in another meeting. Try again when it is done.".into());
    };
    let detector = detector.inner().clone();
    detector.stop.store(false, Ordering::SeqCst);
    detector.watch(&app);
    let emit = progress_sender(&app, &detector, &meeting_id);
    emit(Step::Reading);
    let found = two_now(&detector, &library, &meeting_id, &key, &emit).await;
    detector.report(None);
    let (sides, voices) = found?;
    if let Some(why) = detector.halted() {
        return Err(why.into());
    }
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
    let detector = detector.clone();
    let emit = emit.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut progress = |step: Step| -> anyhow::Result<()> {
            if let Some(why) = detector.halted() {
                return Err(anyhow!(why));
            }
            emit(step);
            Ok(())
        };
        let mut model = VoiceModel::load(&voice_file)?;
        detect::two_by_lines(&samples, &theirs, &mut model, &mut progress)
    })
    .await
    .map_err(|e| format!("Splitting stopped unexpectedly: {e}"))?
    .map_err(|e: anyhow::Error| {
        let text = e.to_string();
        if text == STOPPED || text == RECORDING_STARTED || text.starts_with("Only one voice") {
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

/// Says why detection on save kept a recording's audio (shown at the foot of the window)
pub const NOTE_EVENT: &str = "speaker-detection-note";

/// After a recording is saved: with "Detect speakers when a recording ends" on, detection runs in
/// the background. Then, as the earlier app's finalize does, the recording is stamped with the
/// recordings setting: with "right after save" the audio goes once detection finished, and is
/// kept, saying why, when it did not.
///
/// `known`: the speech engine told the voices apart itself (Soniox), so detection has nothing to
/// find and only the stamping is left.
pub fn after_save(app: &tauri::AppHandle, meeting_id: &str, known: bool) {
    let (app, meeting_id) = (app.clone(), meeting_id.to_string());
    // Pending from now, so the retention sweep cannot stamp it first
    let waiting = Pending::start(&meeting_id);
    tauri::async_runtime::spawn(async move {
        let _waiting = waiting;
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
        let detected = if known {
            true
        } else if detector.models.ready(VOICES).is_none() {
            eprintln!("speakers: detection after the recording skipped: the speaker model is not downloaded");
            false
        } else {
            // The save has just ended; the recorder lets go a moment later
            for _ in 0..20 {
                if refusal(&app).is_none() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            }
            match run(&app, &detector, &library, &meeting_id, None, true).await {
                Ok(_) => true,
                Err(e) => {
                    eprintln!("speakers: detection after the recording did not finish: {e}");
                    false
                }
            }
        };
        // "Right after save" may delete the audio here: not while another detection reads it (a
        // later sweep stamps it then)
        let Some(_busy) = AudioDelete::begin() else {
            eprintln!("speakers: stamping after detection waits for the next sweep (a detection is running)");
            return;
        };
        let roots = app.state::<Arc<Recorder>>().roots();
        let now = chrono::Utc::now();
        // The sweep's guards: while one blocks, a later sweep stamps it
        let guards = crate::retention::commands::guards(&app, now).await;
        match library.stamp_after_detection(&meeting_id, &roots, now, detected, guards).await {
            Ok(Some(why)) => {
                let _ = app.emit(NOTE_EVENT, why);
            }
            Ok(None) => {}
            Err(e) => eprintln!("speakers: the recording could not be stamped after detection: {e:#}"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_starting_or_stop_ends_a_detection_and_a_recording_says_so() {
        assert_eq!(halt(false, false), None);
        assert_eq!(halt(true, false), Some(STOPPED));
        assert_eq!(halt(false, true), Some(RECORDING_STARTED));
        assert_eq!(halt(true, true), Some(RECORDING_STARTED));
    }

    /// A delete is refused while a detection reads audio, and a detection waits for a delete
    /// already going. One test, as both share the process-wide flags.
    #[tokio::test]
    async fn a_delete_never_removes_audio_a_detection_is_reading() {
        let running = Running::take().expect("no other detection in the tests");
        assert!(AudioDelete::begin().is_none(), "refused while detecting");
        assert_eq!(AudioDelete::begin_for("meeting-a").err().as_deref(), Some(DETECTING_NOW));
        // A yes to deleting recordings is refused with the reason, never dropped (retention)
        let sweeper = std::sync::Arc::new(crate::retention::commands::Sweeper::default());
        let wait = std::time::Duration::ZERO;
        assert_eq!(sweeper.for_a_yes(wait).await.err().as_deref(), Some(DETECTING_NOW));
        drop(running);
        let going = sweeper.for_a_yes(wait).await.expect("no detection now");
        let still = crate::retention::commands::STILL_GOING;
        assert_eq!(sweeper.for_a_yes(wait).await.err().as_deref(), Some(still));
        drop(going);
        let waiting = Pending::start("meeting-saved");
        assert!(AudioDelete::begin_for("meeting-saved").is_err(), "detection on save has yet to run");
        drop(waiting);
        let deleting = AudioDelete::begin().expect("no detection now");
        let detection = tokio::spawn(async { Running::take_after_deletes().await.map(|_| ()) });
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        assert!(!detection.is_finished(), "the detection waits for the delete");
        assert!(detecting(), "and a second delete is refused meanwhile");
        assert!(AudioDelete::begin().is_none());
        drop(deleting);
        assert!(detection.await.unwrap().is_some());
        assert!(!detecting());
        assert!(AudioDelete::begin().is_some());
    }

    #[test]
    fn a_meeting_is_pending_only_while_held() {
        let held = Pending::start("meeting-held");
        assert!(pending("meeting-held") && !pending("meeting-other"));
        drop(held);
        assert!(!pending("meeting-held"));
    }
}
