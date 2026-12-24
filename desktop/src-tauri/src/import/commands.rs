//! The import commands: choose a file, import it, transcribe a meeting again, stop. One job runs
//! at a time, on its own thread; it tells the window how it goes through the `import` event.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use chrono::Utc;
use tauri::Emitter;

use super::{ImportEvent, Request};
use crate::recording::commands::Recorder;
use crate::recording::options::StartOptions;
use crate::speech::commands::Speech;

pub const EVENT: &str = "import";

struct Running {
    job: String,
    cancel: Arc<AtomicBool>,
    /// FFmpeg, while it converts the file: a stop kills it
    child: super::stream::ChildSlot,
    last: ImportEvent,
}

/// The person chose to stop the import and quit: the app may exit
static QUITTING: AtomicBool = AtomicBool::new(false);

/// What earlier imports left was cleaned up at this start; imports wait for it
static READY: AtomicBool = AtomicBool::new(false);
/// Said when an import is asked for before the start-up cleanup is done
pub const NOT_READY: &str = "Chatterleaf is still getting ready. Try the import again in a moment.";

/// The start-up cleanup of earlier imports is done: imports may begin
pub fn leftovers_cleaned() {
    READY.store(true, Ordering::SeqCst);
}

/// The job going, or the last one's end, for a window opened meanwhile
static JOB: Mutex<Option<Running>> = Mutex::new(None);

fn job() -> std::sync::MutexGuard<'static, Option<Running>> {
    JOB.lock().unwrap_or_else(|p| p.into_inner())
}

/// Asks for an audio file to import
#[tauri::command]
pub async fn import_pick(app: tauri::AppHandle) -> Result<Option<String>, String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Import an audio file")
            .add_filter("Audio", &super::EXTENSIONS)
            .blocking_pick_file()
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(picked.and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned()))
}

/// Imports an audio file as a new meeting, into `folder_id` when given
#[tauri::command]
pub async fn import_file(
    app: tauri::AppHandle,
    recorder: tauri::State<'_, Arc<Recorder>>,
    speech: tauri::State<'_, Arc<Speech>>,
    library: tauri::State<'_, crate::State>,
    path: String,
    folder_id: Option<String>,
    options: Option<StartOptions>,
) -> Result<String, String> {
    let source = PathBuf::from(path);
    if !super::accepted(&source) {
        return Err("Chatterleaf imports MP4, M4A, WAV, MP3, FLAC, OGG, AAC, MKV, WebM and WMA files.".into());
    }
    if !source.is_file() {
        return Err("That file is not there any more.".into());
    }
    let request = Request {
        title: super::default_title(&source),
        source,
        folder_id,
        created_at: crate::writes::now_text(),
        language: options.unwrap_or_default().language(),
        link: false,
    };
    start(app, &recorder, &speech, &library, request)
}

/// Transcribes a meeting's audio again into a new meeting; the first one stays as it is
#[tauri::command]
pub async fn import_again(
    app: tauri::AppHandle,
    recorder: tauri::State<'_, Arc<Recorder>>,
    speech: tauri::State<'_, Arc<Speech>>,
    library: tauri::State<'_, crate::State>,
    meeting_id: String,
    options: Option<StartOptions>,
) -> Result<String, String> {
    let lib = library.0.as_ref().map_err(Clone::clone)?.clone();
    let again = lib.again_source(&meeting_id).await.map_err(|e| {
        eprintln!("import: the meeting's audio could not be looked up: {e:#}");
        "The meeting could not be read.".to_string()
    })??;
    let request = Request {
        source: again.audio,
        title: again.title,
        folder_id: again.folder_id,
        created_at: again.created_at,
        language: options.unwrap_or_default().language(),
        link: true,
    };
    start(app, &recorder, &speech, &library, request)
}

/// Stops the import going; nothing it made is kept
#[tauri::command]
pub fn import_cancel() {
    if let Some(r) = job().as_ref() {
        r.cancel.store(true, Ordering::SeqCst);
        super::stream::kill(&r.child);
    }
}

/// True while a file is being imported (until its thread has cleaned up after a stop)
pub fn busy() -> bool {
    busy_in(&job())
}

/// True once the person chose to stop the import and quit
pub fn quitting() -> bool {
    QUITTING.load(Ordering::SeqCst)
}

/// Quitting during an import asks first; the window hears `quit_asked`
pub fn ask_before_quitting(app: &tauri::AppHandle) {
    let _ = app.emit(EVENT, serde_json::json!({ "state": "quit_asked" }));
    if let Some(window) = tauri::Manager::get_webview_window(app, crate::recording::commands::MAIN_WINDOW) {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Stops the import, waits until its folder is cleaned up, then quits
#[tauri::command]
pub async fn import_stop_and_quit(app: tauri::AppHandle) {
    import_cancel();
    for _ in 0..600 {
        if !busy() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    QUITTING.store(true, Ordering::SeqCst);
    app.exit(0);
}

/// How the import going (or the last one) stands
#[tauri::command]
pub fn import_status() -> Option<ImportEvent> {
    job().as_ref().map(|r| r.last.clone())
}

/// Why an import cannot start now
fn not_now(recording: bool, installing: bool) -> Option<&'static str> {
    if installing {
        Some("An update is being installed. Import once Chatterleaf has restarted.")
    } else {
        recording.then_some("A recording is going. Import once it is saved.")
    }
}

fn start(
    app: tauri::AppHandle,
    recorder: &Arc<Recorder>,
    speech: &Arc<Speech>,
    library: &crate::State,
    request: Request,
) -> Result<String, String> {
    let library = library.0.as_ref().map_err(Clone::clone)?.clone();
    if !READY.load(Ordering::SeqCst) {
        return Err(NOT_READY.into());
    }
    if let Some(why) = not_now(recorder.is_recording(), crate::updates::installing()) {
        return Err(why.into());
    }
    let spec = speech.settings().ready_model(speech.store())?;
    let id = uuid::Uuid::new_v4().simple().to_string();
    let cancel = Arc::new(AtomicBool::new(false));
    let child: super::stream::ChildSlot = Arc::default();
    {
        let mut running = job();
        if busy_in(&running) {
            return Err("Another file is being imported. Wait for it, or stop it.".into());
        }
        *running = Some(Running {
            job: id.clone(),
            cancel: cancel.clone(),
            child: child.clone(),
            last: ImportEvent::Reading {
                job: id.clone(),
                title: request.title.clone(),
            },
        });
    }
    // Checked again once the job is marked, so a recording starting at the same moment and this
    // import never both go on (the recording checks for an import once it is marked starting)
    if let Some(why) = not_now(recorder.is_recording(), crate::updates::installing()) {
        *job() = None;
        return Err(why.into());
    }
    let root = recorder.recordings_root();
    let speech = speech.clone();
    let rt = tokio::runtime::Handle::current();
    let job_id = id.clone();
    let emit = move |event: ImportEvent| {
        if let Some(r) = job().as_mut().filter(|r| r.job == job_id) {
            r.last = event.clone();
        }
        let _ = app.emit(EVENT, event);
    };
    let job_id = id.clone();
    std::thread::Builder::new()
        .name("import".into())
        .spawn(move || {
            let title = request.title.clone();
            emit(ImportEvent::Reading {
                job: job_id.clone(),
                title: title.clone(),
            });
            let fail = |message: &str| ImportEvent::Failed {
                job: job_id.clone(),
                title: title.clone(),
                message: message.into(),
            };
            let cancelled = || ImportEvent::Cancelled {
                job: job_id.clone(),
                title: title.clone(),
            };
            let prepared = match super::prepare(&root, &request, Utc::now(), &cancel) {
                Ok(Some(p)) => p,
                Ok(None) => return emit(cancelled()),
                Err(_) => {
                    eprintln!("import: the audio could not be copied into the recordings folder");
                    return emit(fail("The file could not be copied into the recordings folder. Check there is space, and that the folder can be written to."));
                }
            };
            let folder = prepared.folder.clone();
            let give_up = |event: ImportEvent| {
                let _ = std::fs::remove_dir_all(&folder);
                emit(event);
            };
            if cancel.load(Ordering::SeqCst) {
                return give_up(cancelled());
            }
            // The model first, so each piece goes straight to it and nothing waits in memory
            let mut engine = match speech.engine(spec) {
                Ok(e) => e,
                Err(e) => {
                    eprintln!("import: the speech model did not load: {e:#}");
                    return give_up(fail("The speech model could not be loaded. Check it under Settings, Transcription."));
                }
            };
            if cancel.load(Ordering::SeqCst) {
                return give_up(cancelled());
            }
            let ffmpeg = crate::recording::join::find_ffmpeg();
            let unreadable = if ffmpeg.is_some() {
                "This file could not be read as audio."
            } else {
                "This file could not be read as audio. With FFmpeg installed, Chatterleaf reads more kinds of file."
            };
            let mut stream = match super::stream::Stream::open(&prepared.audio, ffmpeg.as_deref(), &child) {
                Ok(s) => s,
                Err(_) => {
                    eprintln!("import: the audio could not be opened");
                    return give_up(fail(unreadable));
                }
            };
            let total = stream.total_seconds;
            let mut shown = -1.0;
            let found = super::transcribe(
                |out| stream.next(out),
                total,
                engine.as_mut(),
                request.language.as_deref(),
                &cancel,
                |done| {
                    if done - shown >= 0.01 || done >= 1.0 {
                        shown = done;
                        emit(ImportEvent::Transcribing {
                            job: job_id.clone(),
                            title: title.clone(),
                            done: done.min(1.0),
                        });
                    }
                },
            );
            drop(stream);
            let found = match found {
                Ok(Some(f)) if f.seconds > 0.0 => f,
                Ok(Some(_)) => {
                    eprintln!("import: the file held no sound");
                    return give_up(fail(unreadable));
                }
                Ok(None) => return give_up(cancelled()),
                // A stop that killed FFmpeg reads as a failure: it is a stop
                Err(_) if cancel.load(Ordering::SeqCst) => return give_up(cancelled()),
                Err(e) => {
                    let whole = format!("{e:#}").contains("every piece");
                    eprintln!("import: the file could not be transcribed");
                    return give_up(fail(if whole {
                        "The speech model could not transcribe this file."
                    } else {
                        unreadable
                    }));
                }
            };
            drop(engine);
            let heard = found.heard;
            let seconds = found.seconds;
            let lines = super::lines(&heard, &request.created_at);
            let meeting_id = crate::recording::db::new_meeting_id();
            let saved = super::write_files(&prepared.folder, &meeting_id, &request, &prepared.audio, &lines, seconds).and_then(|()| {
                rt.block_on(library.import_save(&meeting_id, &request, &prepared.folder, &lines, &found.failed))
            });
            if saved.is_err() {
                eprintln!("import: the meeting could not be saved");
                return give_up(fail("The meeting could not be saved to the library."));
            }
            emit(ImportEvent::Done {
                job: job_id.clone(),
                title,
                meeting_id,
                lines: lines.len(),
            });
        })
        .map_err(|_| {
            *job() = None;
            "The import could not be started.".to_string()
        })?;
    Ok(id)
}

fn busy_in(running: &Option<Running>) -> bool {
    running
        .as_ref()
        .is_some_and(|r| matches!(r.last, ImportEvent::Reading { .. } | ImportEvent::Transcribing { .. }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_import_is_refused_while_an_update_installs() {
        assert_eq!(not_now(false, false), None);
        assert!(not_now(true, false).is_some_and(|why| why.contains("recording")));
        assert!(not_now(false, true).is_some_and(|why| why.contains("update")));
    }
}
