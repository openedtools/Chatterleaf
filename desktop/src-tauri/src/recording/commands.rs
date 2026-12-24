//! What the window can ask of the recorder, and the `recording` event it listens to.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{Emitter, Manager};

use super::capture::{self, Capture, Microphone};
use super::files::Devices;
use super::permissions::{self, Access, Permissions};
use super::prefs;
use super::recover::{self, Recovered};
use super::session::{Emit, Feed, Plan, RecEvent, Session, Snapshot, Stopped};
use crate::speech::commands::Speech;
use crate::speech::{service, soniox};

pub const EVENT: &str = "recording";
/// The floating recorder's window
pub const FLOAT_WINDOW: &str = "recorder";

#[derive(Default)]
struct Live {
    session: Option<Session>,
    microphone: Option<Capture>,
    system: Option<Capture>,
    /// Counts recordings started, so work begun for one never lands in the next
    generation: u64,
}

pub struct Recorder {
    data_dir: PathBuf,
    development: bool,
    live: Mutex<Live>,
    recovered: Mutex<Vec<Recovered>>,
    /// The floating recorder is wanted (the person can hide it)
    float_wanted: Mutex<bool>,
    /// A recording is being started: a second start is refused meanwhile
    starting: AtomicBool,
    /// The person chose to quit; the app may exit
    quitting: AtomicBool,
    /// A stopped recording is being saved (its last words, its audio joined)
    saving: AtomicBool,
    /// Quitting was asked while saving: the app quits once the save is done
    quit_after_save: AtomicBool,
}

impl Recorder {
    pub fn new(data_dir: PathBuf, development: bool) -> Self {
        Self {
            data_dir,
            development,
            live: Mutex::new(Live::default()),
            recovered: Mutex::new(Vec::new()),
            float_wanted: Mutex::new(true),
            starting: AtomicBool::new(false),
            quitting: AtomicBool::new(false),
            saving: AtomicBool::new(false),
            quit_after_save: AtomicBool::new(false),
        }
    }

    /// True while a recording is going, starting, or being saved
    pub fn is_recording(&self) -> bool {
        self.starting.load(Ordering::SeqCst) || self.saving() || self.live().session.is_some()
    }

    /// True while a stopped recording is being saved
    pub fn saving(&self) -> bool {
        self.saving.load(Ordering::SeqCst)
    }

    /// Quitting was asked while saving: the app quits once the save is done
    pub fn quit_after_save(&self) {
        self.quit_after_save.store(true, Ordering::SeqCst);
    }

    /// True once the person chose to quit
    pub fn quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }

    /// The folders recordings may be in: the chosen one and the default
    pub fn roots(&self) -> Vec<PathBuf> {
        prefs::sweep_roots(&self.data_dir, self.development)
    }

    /// The data folder, and whether this is a test build (which records only into its own folder)
    pub fn data_dir(&self) -> (&std::path::Path, bool) {
        (&self.data_dir, self.development)
    }

    /// Where new recordings (and imported files) go
    pub fn recordings_root(&self) -> PathBuf {
        prefs::recordings_root(&self.data_dir, &prefs::read(&self.data_dir), self.development)
    }

    /// Marks a recording as starting. What would refuse it is looked at only once it is marked,
    /// so an import or an install beginning at the same moment never goes on beside it.
    fn claim_start(&self, refused: impl Fn() -> Option<&'static str>) -> Result<(), String> {
        if self
            .starting
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Err("A recording is already starting.".into());
        }
        if let Some(why) = refused() {
            self.starting.store(false, Ordering::SeqCst);
            return Err(why.into());
        }
        Ok(())
    }

    fn live(&self) -> std::sync::MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Said when record is pressed during an import
pub const IMPORT_RUNNING: &str = "An import is running: stop it to record.";

/// Why a recording cannot start now. Never two models at once: an import going is stopped first,
/// by the person.
fn not_now(importing: bool, installing: bool) -> Option<&'static str> {
    if installing {
        Some(UPDATE_INSTALLING)
    } else {
        importing.then_some(IMPORT_RUNNING)
    }
}

/// Said when record is pressed while an update installs
const UPDATE_INSTALLING: &str = "An update is being installed. Record once Chatterleaf has restarted.";

type RecorderState<'a> = tauri::State<'a, Arc<Recorder>>;

/// Finds and finishes unfinished recordings, at start
pub fn recover_at_start(app: tauri::AppHandle, library: Arc<crate::library::Library>) {
    let recorder = app.state::<Arc<Recorder>>().inner().clone();
    tauri::async_runtime::spawn(async move {
        let roots = recorder.roots();
        let ffmpeg = super::join::find_ffmpeg();
        let speech = app.state::<Arc<Speech>>().inner().clone();
        let loader: Option<super::queue::Loader> = speech.settings().ready_model(speech.store()).ok().map(|spec| {
            let speech = speech.clone();
            Box::new(move || speech.engine(spec)) as super::queue::Loader
        });
        let earlier = tauri::async_runtime::spawn_blocking(recover::earlier_app_running)
            .await
            .unwrap_or(true);
        let mut how = recover::Recovery::new(ffmpeg.as_deref(), std::time::SystemTime::now());
        how.earlier_app_running = earlier;
        how.engine = Some(recover::LazyEngine::new(loader, None));
        // An import cut off part way leaves no hidden audio (AE5b)
        let leftovers = library.clean_import_leftovers(&roots).await;
        if leftovers > 0 {
            eprintln!("import: {leftovers} unfinished import folder(s) removed");
        }
        // Imports wait for this, so the cleanup never takes a folder an import is filling
        crate::import::commands::leftovers_cleaned();
        let found = recover::recover_all(&library, &roots, &mut how).await;
        if !found.is_empty() {
            eprintln!("recording: {} unfinished recording(s) recovered", found.len());
            *recorder.recovered.lock().unwrap_or_else(|p| p.into_inner()) = found.clone();
            let _ = app.emit(EVENT, serde_json::json!({ "kind": "recovered", "meetings": found }));
        }
    });
}

/// Everything the recording screen and Home need
#[derive(Serialize)]
pub struct Overview {
    /// The recording now, if one is going
    pub live: Option<Snapshot>,
    pub microphones: Vec<Microphone>,
    /// The remembered microphone (None: the system's default)
    pub microphone: Option<String>,
    pub system_audio: bool,
    /// "Transcript only: do not save audio", remembered
    pub transcript_only: bool,
    /// Parity: the outputs whose sound can be recorded, and the one chosen (None: the default)
    pub outputs: Vec<Microphone>,
    pub output: Option<String>,
    /// Words shown as they are spoken (AE5b)
    pub live_preview: bool,
    /// The speech model stays loaded between recordings (PL3)
    pub keep_model_ready: bool,
    pub permissions: Permissions,
    /// The speech model that will transcribe, or why none can
    pub model: Option<String>,
    pub model_problem: Option<String>,
    /// Recordings finished at this start
    pub recovered: Vec<Recovered>,
    pub float_wanted: bool,
}

#[tauri::command]
pub async fn recorder_overview(recorder: RecorderState<'_>, speech: tauri::State<'_, Arc<Speech>>) -> Result<Overview, String> {
    let recorder = recorder.inner().clone();
    let speech = speech.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let p = prefs::read(&recorder.data_dir);
        let settings = speech.settings();
        let (model, model_problem) = match settings.ready_model(speech.store()) {
            Ok(spec) => (Some(spec.label.to_string()), None),
            Err(why) => (None, Some(why)),
        };
        let live_preview = prefs::live_preview_on(&p, whisper_on_processor(settings.chosen()));
        Overview {
            live: recorder.live().session.as_ref().map(Session::snapshot),
            microphones: capture::microphones(),
            microphone: p.microphone,
            system_audio: p.system_audio,
            transcript_only: p.transcript_only,
            outputs: capture::outputs(),
            output: p.system_device,
            live_preview,
            keep_model_ready: p.keep_model_ready,
            permissions: permissions::current(),
            model,
            model_problem,
            recovered: recorder.recovered.lock().map(|r| r.clone()).unwrap_or_default(),
            float_wanted: *recorder.float_wanted.lock().unwrap_or_else(|p| p.into_inner()),
        }
    })
    .await
    .map_err(|e| e.to_string())
}

fn emitter(app: &tauri::AppHandle) -> Emit {
    let app = app.clone();
    Arc::new(move |event: RecEvent| {
        let _ = app.emit(EVENT, &event);
    })
}

#[tauri::command]
pub async fn recording_start(
    app: tauri::AppHandle,
    recorder: RecorderState<'_>,
    speech: tauri::State<'_, Arc<Speech>>,
    library: tauri::State<'_, crate::State>,
    title: Option<String>,
    options: Option<super::options::StartOptions>,
) -> Result<Snapshot, String> {
    let options = options.unwrap_or_default();
    let library = library.0.as_ref().map_err(Clone::clone)?.clone();
    let recorder = recorder.inner().clone();
    let float_wanted = recorder.clone();
    let speech = speech.inner().clone();
    let rt = tokio::runtime::Handle::current();
    let app2 = app.clone();
    let keys = app.state::<Arc<crate::summary::commands::Ai>>().keys.clone();
    // One start at a time: a second press while the first is opening devices is refused
    recorder.claim_start(|| not_now(crate::import::commands::busy(), crate::updates::installing()))?;
    let starting = recorder.clone();
    // Parity: a sound check going lets go of the devices first
    let levels = app.state::<Arc<super::levels::Levels>>().inner().clone();
    let snapshot = tauri::async_runtime::spawn_blocking(move || -> Result<Snapshot, String> {
        if recorder.live().session.is_some() {
            return Err("A recording is already going.".into());
        }
        levels.stop();
        // Nothing half-starts: the model and the microphone are checked first
        let spec = speech.settings().ready_model(speech.store())?;
        if permissions::ask_microphone() == Access::Denied {
            return Err("Chatterleaf may not use the microphone. Allow it in System Settings, Privacy & Security, Microphone, then press record again.".into());
        }
        let p = prefs::read(&recorder.data_dir);
        // More into a meeting: checked first, and a transcript-only meeting stays so (AE5b)
        let continues = match options.continues.as_deref() {
            Some(id) => Some(
                rt.block_on(library.continue_prepare(id))
                    .map_err(|e| {
                        eprintln!("recording: the meeting to continue could not be read: {e:#}");
                        "The meeting could not be read.".to_string()
                    })??,
            ),
            None => None,
        };
        // AE6: the first recording of a meeting made with notes only, under its own name; held
        // as being recorded into until the start is done, so it is never tidied away meanwhile
        let _starting = options.into.as_deref().map(crate::meetings::starting_into);
        let into = match options.into.as_deref() {
            Some(_) if continues.is_some() => return Err("Choose either Record more or Record, not both.".into()),
            Some(id) => Some((
                id.to_string(),
                rt.block_on(library.record_into_prepare(id))
                    .map_err(|e| {
                        eprintln!("recording: the meeting to record into could not be read: {e:#}");
                        "The meeting could not be read.".to_string()
                    })??,
            )),
            None => None,
        };
        let title = match &into {
            Some((_, name)) => Some(name.clone()),
            None => title,
        };
        // A part follows its meeting: audio when the meeting keeps audio, none when it is
        // transcript only, whatever the transcript-only choice says
        let keep_audio = match &continues {
            Some(c) => !c.transcript_only,
            None => !options.transcript_only.unwrap_or(p.transcript_only),
        };
        // With no audio kept, words spoken while the model loads would have nowhere to wait, so
        // the model is loaded first (plan PAD13)
        let loaded = if keep_audio {
            None
        } else {
            Some(speech.engine(spec).map_err(|e| {
                eprintln!("recording: the speech model did not load for a transcript-only recording: {e:#}");
                "The speech model could not be loaded, and a transcript-only recording keeps no audio to transcribe later. Check the model under Settings, Transcription.".to_string()
            })?)
        };
        // Parity: Soniox when it was chosen, allowed and has a key; the local model takes over
        // whenever it cannot go on. Asked before the microphone opens, as the credential store may
        // stop to ask the person.
        let allowed = {
            let (rt, library) = (rt.clone(), library.clone());
            move || rt.block_on(library.ai_choice()).is_ok_and(|c| c.allow_cloud)
        };
        let service = service::decide(speech.settings().live_service.as_deref(), allowed(), || {
            keys.get(soniox::KEY_ACCOUNT)
        });
        let (tx, rx) = std::sync::mpsc::sync_channel::<Feed>(super::session::FEED_SLOTS);
        let microphone = capture::open_microphone(p.microphone.as_deref(), tx.clone()).map_err(|e| {
            eprintln!("recording: microphone not opened: {e:#}");
            format!("The microphone could not be opened ({e}). Check that one is connected, or choose another.")
        })?;
        let mut system_problem = None;
        let system = if p.system_audio && permissions::system_audio_supported() {
            match capture::open_system_audio(p.system_device.as_deref(), tx.clone()) {
                Ok(c) => Some(c),
                Err(e) => {
                    eprintln!("recording: computer sound not opened: {e:#}");
                    system_problem = Some("The computer's sound could not be recorded this time, so only the microphone is. If the Mac asked, allow Chatterleaf under Privacy & Security, Screen & System Audio Recording.".to_string());
                    None
                }
            }
        } else {
            None
        };
        // Parity: a recordings folder that is not there never stops the recording
        let (root, folder_problem) = prefs::root_for_recording(&recorder.data_dir, &p, recorder.development);
        let plan = Plan {
            root,
            title: title.unwrap_or_default(),
            devices: Devices {
                microphone: Some(microphone.name()),
                system_audio: system.as_ref().map(Capture::name),
            },
            with_system: system.is_some(),
            ffmpeg: super::join::find_ffmpeg(),
            language: options.language(),
            keep_audio,
            kind: if continues.is_some() || into.is_some() { None } else { options.kind() },
            continues,
            live_preview: prefs::live_preview_on(&p, whisper_on_processor(spec)),
            into: into.map(|(id, _)| id),
        };
        let loader: super::queue::Loader = match loaded {
            Some(engine) => Box::new(move || Ok(engine)),
            None => Box::new(move || speech.engine(spec)),
        };
        let (loader, service_name, service_problem): (super::queue::Loader, _, _) = match service {
            service::Live::Here => (loader, None, None),
            service::Live::HereBecause(why) => (loader, None, Some(why.to_string())),
            service::Live::Soniox { key } => {
                // With no audio kept there is nothing to go back to: the local model is in memory
                // already, so it can take over at once
                let local = if keep_audio { soniox::Local::Later(loader) } else { soniox::Local::Loaded(loader().map_err(|e| e.to_string())?) };
                let engine = soniox::Soniox::new(soniox::Endpoint::default(), key, Box::new(allowed), local);
                let loader: super::queue::Loader = Box::new(move || Ok(Box::new(engine)));
                (loader, Some(soniox::LABEL.to_string()), None)
            }
        };
        let emit = emitter(&app2);
        let session = Session::start(plan, library, rt, loader, emit.clone(), (tx, rx)).map_err(|e| {
            eprintln!("recording: not started: {e:#}");
            "The recording could not be started: its folder or the library could not be written.".to_string()
        })?;
        session.set_service(service_name);
        for message in [system_problem, folder_problem].into_iter().flatten().chain(service_problem) {
            session.tell(message.clone());
            emit(RecEvent::Problem { message });
        }
        let snapshot = session.snapshot();
        let mut live = recorder.live();
        live.generation += 1;
        live.session = Some(session);
        live.microphone = Some(microphone);
        live.system = system;
        Ok(snapshot)
    })
    .await;
    starting.starting.store(false, Ordering::SeqCst);
    let snapshot = snapshot.map_err(|e| e.to_string())??;
    let wanted = *float_wanted.float_wanted.lock().unwrap_or_else(|p| p.into_inner());
    if wanted {
        if let Err(e) = show_float(&app) {
            eprintln!("recording: floating recorder not shown: {e}");
        }
    }
    crate::notify::recording(&app, &float_wanted.data_dir, crate::notify::Moment::Started);
    Ok(snapshot)
}

impl Recorder {
    /// The recording's controls, taken without holding the lock while they are used
    fn controls(&self) -> Result<super::session::Controls, String> {
        Ok(self.live().session.as_ref().ok_or("Nothing is recording.")?.controls())
    }
}

#[tauri::command]
pub fn recording_pause(recorder: RecorderState<'_>) -> Result<(), String> {
    recorder.controls()?.pause();
    Ok(())
}

#[tauri::command]
pub fn recording_resume(recorder: RecorderState<'_>) -> Result<(), String> {
    recorder.controls()?.resume();
    Ok(())
}

#[tauri::command]
pub async fn recording_bookmark(recorder: RecorderState<'_>) -> Result<f64, String> {
    let controls = recorder.controls()?;
    tauri::async_runtime::spawn_blocking(move || controls.bookmark().ok_or_else(|| "The bookmark was not saved.".to_string()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn recording_stop(app: tauri::AppHandle, recorder: RecorderState<'_>) -> Result<Stopped, String> {
    let recorder = recorder.inner().clone();
    let (session, microphone, system) = {
        let mut live = recorder.live();
        let session = live.session.take().ok_or("Nothing is recording.")?;
        // Counted as recording until saved, so quitting meanwhile waits for the save
        recorder.saving.store(true, Ordering::SeqCst);
        (session, live.microphone.take(), live.system.take())
    };
    let stopped = tauri::async_runtime::spawn_blocking(move || {
        // The streams stop first, so every sample they sent is in the recording
        drop(microphone);
        drop(system);
        session.stop()
    })
    .await
    .map_err(|e| e.to_string());
    // Parity: the notification at the end (also when the app quits after saving)
    if let Ok(saved) = &stopped {
        let moment = if saved.problem.is_some() { crate::notify::Moment::SavedWithNote } else { crate::notify::Moment::Saved };
        crate::notify::recording(&app, &recorder.data_dir, moment);
    }
    let quit_if_asked = || {
        let asked = recorder.quit_after_save.load(Ordering::SeqCst);
        if asked {
            recorder.quitting.store(true, Ordering::SeqCst);
            app.exit(0);
        }
        asked
    };
    if quit_if_asked() {
        return stopped;
    }
    // Saved: the floating recorder goes only now. With the main window closed it comes back
    // first, to show the saved meeting (and so closing the last window does not quit).
    if app.get_webview_window(MAIN_WINDOW).is_none() {
        if let Err(e) = open_main_window(&app) {
            eprintln!("recording: main window not shown after saving: {e}");
        }
    }
    hide_float(&app);
    recorder.saving.store(false, Ordering::SeqCst);
    // A quit asked just before saving ended is not missed
    if quit_if_asked() {
        return stopped;
    }
    // AE6 package 5: "Detect speakers when a recording ends"
    if let Ok(saved) = &stopped {
        crate::who_spoke::commands::after_save(&app, &saved.meeting_id, saved.speakers_known);
        // Parity: an automatic summary or name, once detection (above) is through
        crate::summary::more::recording_saved(&app, &saved.meeting_id);
    }
    stopped
}

/// Chooses the microphone (None: the system's default); remembered, and switched to at once
/// when a recording is going
#[tauri::command]
pub async fn recording_set_microphone(recorder: RecorderState<'_>, name: Option<String>) -> Result<Option<String>, String> {
    let recorder = recorder.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        prefs::remember_microphone(&recorder.data_dir, name.as_deref()).map_err(|e| {
            eprintln!("recording: microphone choice not saved: {e:#}");
            "The choice could not be saved.".to_string()
        })?;
        // The device opens without the recording held, so pause and stop never wait on it
        let (feed, generation) = {
            let live = recorder.live();
            match live.session.as_ref() {
                Some(s) => (s.feeder(), live.generation),
                None => return Ok(name),
            }
        };
        // The new one opens before the old one closes; the recording reads the old one's last
        // samples, then the new one's
        let opened = capture::open_microphone(name.as_deref(), feed).map_err(|e| {
            eprintln!("recording: microphone not switched: {e:#}");
            "That microphone could not be opened. Choose another; the recording goes on.".to_string()
        })?;
        let shown = opened.name();
        let old = {
            let mut live = recorder.live();
            match live.session.as_ref() {
                // Still the recording it was opened for
                Some(s) if live.generation == generation => {
                    s.set_microphone(Some(shown.clone()));
                    live.microphone.replace(opened)
                }
                // Stopped meanwhile (and maybe another started): the new one is not needed
                _ => Some(opened),
            }
        };
        drop(old);
        Ok(Some(shown))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Whisper without the graphics chip (it uses Metal only on the Mac)
fn whisper_on_processor(spec: &crate::speech::catalog::ModelSpec) -> bool {
    spec.engine == crate::speech::catalog::EngineKind::Whisper && !cfg!(target_os = "macos")
}

/// Remembers "Show words as they are spoken" for the next recordings (AE5b)
#[tauri::command]
pub fn recording_set_live_preview(recorder: RecorderState<'_>, on: bool) -> Result<(), String> {
    prefs::remember_live_preview(&recorder.data_dir, on).map_err(|e| {
        eprintln!("recording: live words choice not saved: {e:#}");
        "The choice could not be saved.".to_string()
    })
}

/// Remembers "Keep the speech model ready", and loads or lets go of the model now (PL3)
#[tauri::command]
pub fn recording_set_keep_model_ready(recorder: RecorderState<'_>, speech: tauri::State<'_, Arc<Speech>>, on: bool) -> Result<(), String> {
    prefs::remember_keep_model_ready(&recorder.data_dir, on).map_err(|e| {
        eprintln!("recording: keeping the model ready not saved: {e:#}");
        "The choice could not be saved.".to_string()
    })?;
    speech.inner().set_keep_ready(on);
    Ok(())
}

/// Remembers "Transcript only: do not save audio" for the next recordings
#[tauri::command]
pub fn recording_set_transcript_only(recorder: RecorderState<'_>, on: bool) -> Result<(), String> {
    prefs::remember_transcript_only(&recorder.data_dir, on).map_err(|e| {
        eprintln!("recording: transcript-only choice not saved: {e:#}");
        "The choice could not be saved.".to_string()
    })
}

#[tauri::command]
pub fn recording_set_system_audio(recorder: RecorderState<'_>, on: bool) -> Result<(), String> {
    prefs::remember_system_audio(&recorder.data_dir, on).map_err(|e| {
        eprintln!("recording: system audio choice not saved: {e:#}");
        "The choice could not be saved.".to_string()
    })
}

/// Parity: chooses the output whose sound is recorded (None: the system's default), from the next
/// recording on
#[tauri::command]
pub fn recording_set_output(recorder: RecorderState<'_>, name: Option<String>) -> Result<(), String> {
    prefs::remember_system_device(&recorder.data_dir, name.as_deref()).map_err(|e| {
        eprintln!("recording: output choice not saved: {e:#}");
        "The choice could not be saved.".to_string()
    })
}

/// Parity: the language of the recording going on, from its next words (None: found by the model)
#[tauri::command]
pub fn recording_set_language(recorder: RecorderState<'_>, language: Option<String>) -> Result<(), String> {
    let language = super::options::StartOptions {
        language,
        ..Default::default()
    }
    .language();
    recorder.controls()?.set_language(language);
    Ok(())
}

/// Opens the Mac's privacy settings for the microphone or the computer's sound
#[tauri::command]
pub fn open_privacy_settings(which: String) -> Result<(), String> {
    let url = match which.as_str() {
        "microphone" => permissions::MICROPHONE_SETTINGS,
        "system_audio" => permissions::SYSTEM_AUDIO_SETTINGS,
        _ => return Err("Unknown setting.".into()),
    };
    if !cfg!(target_os = "macos") {
        return Err("Open the system's privacy settings to allow the microphone.".into());
    }
    std::process::Command::new("/usr/bin/open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn show_float(app: &tauri::AppHandle) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window(FLOAT_WINDOW) {
        return w.show();
    }
    let (x, y) = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| {
            let size = m.size().to_logical::<f64>(m.scale_factor());
            (size.width - 210.0, 60.0)
        })
        .unwrap_or((40.0, 60.0));
    tauri::WebviewWindowBuilder::new(app, FLOAT_WINDOW, tauri::WebviewUrl::App(Path::new("float/").to_path_buf()))
        .title("Chatterleaf recorder")
        .inner_size(FLOAT_REST.0, FLOAT_REST.1)
        .position(x, y)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible_on_all_workspaces(true)
        .focused(false)
        .shadow(true)
        .build()?;
    Ok(())
}

/// The floating recorder at rest: the leaf and the time
pub const FLOAT_REST: (f64, f64) = (176.0, 72.0);

fn hide_float(app: &tauri::AppHandle) {
    if let Some(w) = app.get_webview_window(FLOAT_WINDOW) {
        let _ = w.close();
    }
}

/// Shows or hides the floating recorder (hidden stays hidden until the next recording)
#[tauri::command]
pub async fn recorder_float(app: tauri::AppHandle, recorder: RecorderState<'_>, show: bool) -> Result<(), String> {
    *recorder.float_wanted.lock().unwrap_or_else(|p| p.into_inner()) = show;
    if show {
        if recorder.live().session.is_some() {
            show_float(&app).map_err(|e| e.to_string())?;
        }
    } else {
        hide_float(&app);
    }
    Ok(())
}

/// Brings the main window forward, making it again if it was closed (from the floating
/// recorder, and when the app asks before quitting). Async, like every command that may make a
/// window: a window made on the main thread from a command can hang on Windows.
#[tauri::command]
pub async fn show_main_window(app: tauri::AppHandle) -> Result<(), String> {
    open_main_window(&app)
}

fn open_main_window(app: &tauri::AppHandle) -> Result<(), String> {
    let window = match app.get_webview_window(MAIN_WINDOW) {
        Some(w) => w,
        None => tauri::WebviewWindowBuilder::new(app, MAIN_WINDOW, tauri::WebviewUrl::default())
            .title("Chatterleaf")
            .inner_size(1100.0, 720.0)
            .min_inner_size(720.0, 480.0)
            .build()
            .map_err(|e| e.to_string())?,
    };
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
    Ok(())
}

pub const MAIN_WINDOW: &str = "main";

/// The person asked to quit while recording: the main window asks whether to stop and save
/// first or keep recording
pub fn ask_before_quitting(app: &tauri::AppHandle) {
    // Called from the run loop: the window is made off it
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = open_main_window(&app) {
            eprintln!("recording: main window not shown to ask about quitting: {e}");
        }
        let _ = app.emit(EVENT, serde_json::json!({ "kind": "quit_asked" }));
    });
}

/// The main window was closed while recording: the floating recorder stays, so the recording
/// can still be seen and stopped, and its leaf brings the window back
pub fn main_window_closed(app: &tauri::AppHandle) {
    // Called from the run loop: the window is made off it
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = show_float(&app) {
            eprintln!("recording: floating recorder not shown after the window closed: {e}");
        }
    });
}

/// Stops the recording, saves it whole (every queued piece transcribed, the audio joined), and
/// quits
#[tauri::command]
pub async fn recording_stop_and_quit(app: tauri::AppHandle, recorder: RecorderState<'_>) -> Result<(), String> {
    let r = recorder.inner().clone();
    if r.live().session.is_some() {
        recording_stop(app.clone(), recorder).await?;
    } else if r.saving() {
        // Stopped somewhere else a moment ago: the save quits once it is done
        r.quit_after_save();
        if r.saving() {
            return Ok(());
        }
    }
    r.quitting.store(true, Ordering::SeqCst);
    app.exit(0);
    Ok(())
}

// AE5c: what the tray menu shows, read without holding the recording's lock for long
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayPhase {
    Idle,
    Starting,
    Recording,
    Paused,
    Saving,
}

impl Recorder {
    pub fn tray_phase(&self) -> TrayPhase {
        if self.starting.load(Ordering::SeqCst) {
            return TrayPhase::Starting;
        }
        if self.saving() {
            return TrayPhase::Saving;
        }
        match self.live().session.as_ref().map(|s| s.snapshot().phase) {
            None => TrayPhase::Idle,
            Some(super::session::Phase::Paused) => TrayPhase::Paused,
            Some(super::session::Phase::Recording) => TrayPhase::Recording,
            Some(_) => TrayPhase::Saving,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_is_refused_while_an_update_installs() {
        assert_eq!(not_now(false, false), None);
        assert_eq!(not_now(true, false), Some(IMPORT_RUNNING));
        assert!(not_now(false, true).is_some_and(|why| why.contains("update")));
        assert!(not_now(true, true).is_some_and(|why| why.contains("update")));
    }

    #[test]
    fn a_start_is_marked_before_it_looks_and_let_go_when_refused() {
        let r = Recorder::new(PathBuf::from("made-up"), true);
        // An install looking at this moment sees the recording
        let refused = r.claim_start(|| {
            assert!(r.is_recording());
            Some("no")
        });
        assert_eq!(refused, Err("no".into()));
        assert!(!r.is_recording());
        assert_eq!(r.claim_start(|| None), Ok(()));
        assert!(r.claim_start(|| None).is_err(), "one start at a time");
    }
}
