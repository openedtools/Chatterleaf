//! Chatterleaf's new desktop app. The UI talks to this core only through the commands below.

pub mod data_dir;
pub mod edits;
pub mod library;
pub mod providers;
pub mod recording;
pub mod folders;
pub mod earlier_app;
pub mod retention;
pub mod search;
pub mod schema;
pub mod settings;
pub mod speech;
pub mod summary;
pub mod writes;
// AE5b: notes, import and transcribing again, copies and exports, onboarding, speakers and people
mod command_list;
pub mod handoff;
pub mod import;
pub mod notes;
pub mod onboarding;
pub mod speakers;

#[cfg(any(test, feature = "sample"))]
pub mod sample;

use library::{Library, Listing, Meeting};
use serde::Serialize;
use speech::commands::Speech;
use std::sync::Arc;
use tauri::Manager;

/// A summary this app started that is still "being written" this long after is abandoned
const STALE_SUMMARY_MINUTES: i64 = 30;

/// The open library, or why it could not be opened
pub struct State(pub Result<Arc<Library>, String>);

/// Whether the library is open, for the UI to show a message when it is not
#[derive(Serialize)]
struct LibraryStatus {
    ready: bool,
    problem: Option<String>,
}

#[tauri::command]
fn library_status(state: tauri::State<'_, State>) -> LibraryStatus {
    match &state.0 {
        Ok(_) => LibraryStatus {
            ready: true,
            problem: None,
        },
        Err(problem) => LibraryStatus {
            ready: false,
            problem: Some(problem.clone()),
        },
    }
}

fn open_library<'a>(state: &'a tauri::State<'_, State>) -> Result<&'a Library, String> {
    state.0.as_ref().map(|l| l.as_ref()).map_err(Clone::clone)
}

#[tauri::command]
async fn list_meetings(state: tauri::State<'_, State>) -> Result<Listing, String> {
    open_library(&state)?.listing().await.map_err(|e| {
        eprintln!("library: listing failed: {e:#}");
        "The meetings could not be read.".to_string()
    })
}

#[tauri::command]
async fn get_meeting(state: tauri::State<'_, State>, id: String) -> Result<Option<Meeting>, String> {
    open_library(&state)?.meeting(&id).await.map_err(|e| {
        eprintln!("library: reading a meeting failed: {e:#}");
        "The meeting could not be read.".to_string()
    })
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Focused(true)) {
                retention::commands::on_focus(window.app_handle());
            }
        })
        .setup(|app| {
            // Every build is guarded until the switch (AE6) turns on the `shipped` feature
            let development = !cfg!(feature = "shipped");
            let app_data = app.path().app_data_dir().ok();
            let from_env = std::env::var(data_dir::DATA_DIR_VAR).ok();
            let dir = match data_dir::choose(from_env.as_deref(), development, app_data.as_deref()) {
                Ok(dir) => dir,
                Err(message) => {
                    // Refuse to start rather than risk the real library
                    eprintln!("Chatterleaf: {message}");
                    std::process::exit(2);
                }
            };
            if let Err(message) = data_dir::check_recordings(&dir, development) {
                eprintln!("Chatterleaf: {message}");
                std::process::exit(2);
            }
            let models_env = std::env::var(data_dir::MODELS_DIR_VAR).ok();
            let models = match data_dir::choose_models(models_env.as_deref(), &dir, development, app_data.as_deref()) {
                Ok(models) => models,
                Err(message) => {
                    eprintln!("Chatterleaf: {message}");
                    std::process::exit(2);
                }
            };
            let settings = dir.join(speech::settings::SETTINGS_FILE);
            app.manage(Arc::new(Speech::new(
                models.clone(),
                settings,
                speech::download::Downloader::default(),
            )));
            let helper_env = std::env::var(providers::builtin::HELPER_VAR).ok();
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf));
            let helper = providers::builtin::find_helper(helper_env.as_deref(), exe_dir.as_deref());
            app.manage(Arc::new(summary::commands::Ai::new(
                dir.clone(),
                models,
                Arc::new(providers::keys::SystemKeys::for_this_build()),
                Arc::new(providers::builtin::Helper::new(helper)),
            )));
            app.manage(Arc::new(recording::commands::Recorder::new(dir.clone(), development)));
            app.manage(Arc::new(retention::commands::Sweeper::default()));
            app.manage(settings::DataDir(dir.clone()));
            // The earlier app's lock, held while this app runs, so its daily check never sweeps
            // under a recording this app is making
            earlier_app::hold(dir.clone());
            let path = dir.join(data_dir::DATABASE_FILE);
            let opened = tauri::async_runtime::block_on(Library::open(&path))
                .map(Arc::new)
                .map_err(|e| format!("{e:#}"));
            if let Err(problem) = &opened {
                eprintln!("library: not opened: {problem}");
            }
            if let Ok(library) = &opened {
                // Recordings that did not finish (this app's or the earlier app's) are finished
                recording::commands::recover_at_start(app.handle().clone(), library.clone());
                // Audio past its time is deleted now and every hour, by the earlier app's rules
                retention::commands::start(app.handle().clone(), library.clone());
                // Summaries this app was writing when it last closed: marked failed, the
                // earlier one back. Only its own rows, and only when clearly abandoned.
                let library = library.clone();
                tauri::async_runtime::spawn(async move {
                    let cutoff = chrono::Utc::now() - chrono::Duration::minutes(STALE_SUMMARY_MINUTES);
                    match library.summary_clean_stale(cutoff).await {
                        Ok(0) => {}
                        Ok(n) => eprintln!("summary: {n} left unfinished by an earlier run marked failed"),
                        Err(e) => eprintln!("summary: clean-up failed: {e:#}"),
                    }
                });
            }
            app.manage(State(opened));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            library_status,
            list_meetings,
            get_meeting,
            speech::commands::speech_models,
            speech::commands::speech_download,
            speech::commands::speech_cancel_download,
            speech::commands::speech_delete_model,
            speech::commands::speech_select_model,
            summary::commands::ai_settings,
            summary::commands::ai_choose,
            summary::commands::ai_set_key,
            summary::commands::ai_set_cloud,
            summary::commands::ai_models,
            summary::commands::summary_templates,
            summary::commands::summary_write,
            summary::commands::summary_cancel,
            summary::commands::transcript_edit_line,
            folders::folder_create,
            folders::folder_rename,
            folders::folder_delete,
            folders::meeting_move,
            search::search_meetings,
            summary::commands::transcript_undo_line,
            summary::commands::transcript_fix,
            summary::commands::transcript_replace_lines,
            summary::commands::transcript_restore_lines,
            summary::commands::line_speaker,
            summary::commands::speaker_name,
            summary::commands::people_list,
            summary::commands::person_meetings,
            summary::commands::check_transcript,
            summary::commands::check_cancel,
            summary::commands::ask,
            summary::commands::ask_cancel,
            recording::commands::recorder_overview,
            recording::commands::recording_start,
            recording::commands::recording_pause,
            recording::commands::recording_resume,
            recording::commands::recording_bookmark,
            recording::commands::recording_stop,
            recording::commands::recording_set_microphone,
            recording::commands::recording_set_system_audio,
            recording::commands::open_privacy_settings,
            recording::commands::recorder_float,
            recording::commands::show_main_window,
            recording::commands::recording_stop_and_quit,
            retention::commands::retention_view,
            retention::commands::retention_set,
            retention::commands::retention_preview,
            retention::commands::retention_apply,
            retention::commands::retention_confirm,
            retention::commands::retention_trust_clock,
            retention::commands::retention_keep_held,
            settings::preferences,
            settings::set_reminder_on,
            settings::set_auto_name,
            settings::show_folder,
            settings::check_for_update,
            // ===== AE5b =====
            recording::commands::recording_set_transcript_only,
            notes::notes_get,
            notes::notes_save,
            notes::notes_add_answer,
            notes::notes_pending,
            notes::notes_flushed,
            import::commands::import_pick,
            import::commands::import_file,
            import::commands::import_again,
            import::commands::import_cancel,
            import::commands::import_status,
            import::commands::import_stop_and_quit,
            handoff::copy_save_file,
            handoff::copy_save_each,
            recording::place::recordings_folder,
            recording::place::recordings_folder_pick,
            recording::place::recordings_folder_set,
            onboarding::onboarding_get,
            onboarding::onboarding_set,
            speakers::commands::speakers_list,
            speakers::commands::speaker_add,
            speakers::commands::speaker_remove,
            speakers::commands::speaker_merge,
            speakers::commands::speaker_split,
            speakers::commands::speaker_suggestions,
            speakers::commands::people_merge,
            speakers::commands::person_set_me,
            speakers::commands::person_notes,
            speakers::commands::person_page,
            speakers::commands::person_forget_voice,
            speakers::commands::people_folders,
            recording::commands::recording_set_live_preview,
        ])
        .build(tauri::generate_context!())
        .expect("Chatterleaf could not start")
        .run(|app, event| {
            let recorder = app.state::<Arc<recording::commands::Recorder>>();
            match event {
                // Quitting while saving waits for the save, then quits
                tauri::RunEvent::ExitRequested { api, .. } if recorder.saving() && !recorder.quitting() => {
                    api.prevent_exit();
                    recorder.quit_after_save();
                }
                // Quitting while recording asks first (stop and save, or keep recording)
                tauri::RunEvent::ExitRequested { api, .. } if recorder.is_recording() && !recorder.quitting() => {
                    api.prevent_exit();
                    recording::commands::ask_before_quitting(app);
                }
                // Quitting during an import asks first (AE5b)
                tauri::RunEvent::ExitRequested { api, .. } if import::commands::busy() && !import::commands::quitting() => {
                    api.prevent_exit();
                    import::commands::ask_before_quitting(app);
                }
                // Notes typed but not saved yet are saved first (AE5b)
                tauri::RunEvent::ExitRequested { api, .. } if notes::hold(app, notes::Then::Quit) => {
                    api.prevent_exit();
                }
                tauri::RunEvent::WindowEvent {
                    label,
                    event: tauri::WindowEvent::CloseRequested { api, .. },
                    ..
                } if label == recording::commands::MAIN_WINDOW && !recorder.is_recording() && notes::hold(app, notes::Then::Close) => {
                    api.prevent_close();
                }
                // Closing the window while recording leaves the floating recorder
                tauri::RunEvent::WindowEvent {
                    label,
                    event: tauri::WindowEvent::CloseRequested { .. },
                    ..
                } if label == recording::commands::MAIN_WINDOW && recorder.is_recording() => {
                    recording::commands::main_window_closed(app);
                }
                _ => {}
            }
        });
}
