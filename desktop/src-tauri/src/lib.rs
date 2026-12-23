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
pub mod typed;

// AE5c: sync, the Claude connector, the Markdown export, the tray and the look
pub mod vault;
pub mod markdown;
pub mod connector;
pub mod fence;
pub mod tray;

// AE6: the release build, updates, the log file and bringing an older library up to date
pub mod release;
pub mod upgrade;
pub mod log_file;
pub mod updates;
// AE6: meetings made, renamed and deleted; the meeting page's audio, parts and pages
pub mod meetings;
pub mod summary_formats;
// AE6 package 5: speakers found from a meeting's saved audio
pub mod who_spoke;
// Parity: speech engines and settings
pub mod cloud_notice;
pub mod links;
pub mod notify;

// Parity: recording. Pictures in My notes
pub mod note_pictures;
// Parity, People: the people map, topics, and what a person's page links to
pub mod people_links;
pub mod people_names;
pub mod promises;
pub mod topics;

#[cfg(any(test, feature = "sample"))]
pub mod sample;

use library::{Library, Listing, Meeting};
use serde::Serialize;
use speech::commands::Speech;
use std::sync::Arc;
use tauri::Manager;

/// A summary this app started that is still "being written" this long after is abandoned
const STALE_SUMMARY_MINUTES: i64 = 30;
/// How long the upgrade waits for the earlier app to let go of its lock (it may be restarting)
const UPGRADE_LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(8);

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
    let builder = tauri::Builder::default();
    // AE5c: one copy at a time (registered first, as the plugin asks). The plugin is keyed by the
    // app identifier, which a development build shares with the real app, so a development build
    // keeps to one copy per data folder instead (tray::hold_instance) and never grabs the real app.
    #[cfg(feature = "shipped")]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| tray::show_main(app)));
    builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        // Parity: a notification when a recording starts and is saved (asked from here only)
        .plugin(tauri_plugin_notification::init())
        // AE6: what the update check found, until it is installed
        .manage(updates::Updates::default())
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Focused(true)) {
                retention::commands::on_focus(window.app_handle());
                vault::on_focus(window.app_handle());
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                tray::on_close(window, api);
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
                    tray::startup_problem(app, message);
                    return Ok(());
                }
            };
            // AE6: from here on the error stream also goes to the log file
            log_file::start(development, &dir, &app.package_info().version.to_string());
            if development {
                if let Err(message) = tray::hold_instance(&dir) {
                    tray::startup_problem(app, message);
                    return Ok(());
                }
            }
            if let Err(message) = data_dir::check_recordings(&dir, development) {
                tray::startup_problem(app, message);
                return Ok(());
            }
            let models_env = std::env::var(data_dir::MODELS_DIR_VAR).ok();
            let models = match data_dir::choose_models(models_env.as_deref(), &dir, development, app_data.as_deref()) {
                Ok(models) => models,
                Err(message) => {
                    tray::startup_problem(app, message);
                    return Ok(());
                }
            };
            let settings = dir.join(speech::settings::SETTINGS_FILE);
            let speech = Arc::new(Speech::new(models.clone(), settings, speech::download::Downloader::default()));
            // Loaded in the background now, so the first recording transcribes at once (PL3)
            speech.set_keep_ready(recording::prefs::read(&dir).keep_model_ready);
            app.manage(speech);
            // AE6 package 5: speaker models live beside the speech models
            app.manage(Arc::new(who_spoke::commands::Detector::new(models.clone())));
            let helper_env = std::env::var(providers::builtin::HELPER_VAR).ok();
            let exe_dir = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf));
            let helper = providers::builtin::find_helper(helper_env.as_deref(), exe_dir.as_deref());
            let card = providers::builtin::find_card_helper(exe_dir.as_deref(), providers::builtin::vulkan_loader().as_deref());
            app.manage(Arc::new(summary::commands::Ai::new(
                dir.clone(),
                models,
                Arc::new(providers::keys::SystemKeys::for_this_build()),
                Arc::new(providers::builtin::Helper::with_card(helper, card)),
            )));
            app.manage(Arc::new(recording::commands::Recorder::new(dir.clone(), development)));
            app.manage(Arc::new(recording::levels::Levels::default()));
            app.manage(Arc::new(retention::commands::Sweeper::default()));
            app.manage(settings::DataDir(dir.clone()));
            app.manage(Arc::new(vault::Sync::new(dir.clone(), development)));
            if development {
                // Sync and the Markdown export write only inside the data folder, whatever a
                // copied library's settings point at
                fence::set(&dir);
            }
            // AE6: the earlier app's daily Windows audio check starts this program
            #[cfg(all(windows, feature = "shipped"))]
            retention::task::repoint_at_start();
            // A Claude Desktop entry that starts a copy of the app that is gone starts this one
            connector::repair_at_start(&dir);
            if let Err(e) = tray::start(app.handle()) {
                eprintln!("tray: not shown: {e}");
            }
            let path = dir.join(data_dir::DATABASE_FILE);
            // AE6: an older library is brought up to date (a copy first), and a shipped build
            // with none makes an empty one, before the earlier app's lock is taken below
            // The earlier app's lock is taken (waiting a few seconds, as it may be restarting after
            // the update) and held through the change, then kept while this app runs
            let taken = std::cell::RefCell::new(None);
            let prepared = tauri::async_runtime::block_on(upgrade::bring_up_to_date(&path, !development, chrono::Utc::now(), || {
                match earlier_app::take_within(&dir, UPGRADE_LOCK_WAIT) {
                    earlier_app::LockState::Held => anyhow::bail!("This library is from an older version of Chatterleaf and needs bringing up to date, but the earlier Chatterleaf has it open. Quit it, then open this one again."),
                    earlier_app::LockState::Free(file) => {
                        *taken.borrow_mut() = Some(file);
                        Ok(())
                    }
                    earlier_app::LockState::Unopenable(_) => Ok(()),
                }
            }));
            match &prepared {
                Ok(upgrade::Outcome::Upgraded { applied, .. }) => eprintln!("library: brought up to date ({} schema change(s)), after a copy in backups/", applied.len()),
                Ok(upgrade::Outcome::Created) => eprintln!("library: none was found, so an empty one was made"),
                _ => {}
            }
            // The earlier app's lock, held while this app runs, so its daily check never sweeps
            // under a recording this app is making
            match taken.into_inner() {
                Some(file) => earlier_app::keep(file),
                None => earlier_app::hold(dir.clone()),
            }
            let opened = match prepared {
                Ok(_) => tauri::async_runtime::block_on(Library::open(&path)).map(Arc::new).map_err(|e| format!("{e:#}")),
                Err(e) => Err(format!("{e:#}")),
            };
            if let Err(problem) = &opened {
                eprintln!("library: not opened: {problem}");
            }
            if let Ok(library) = &opened {
                // Recordings that did not finish (this app's or the earlier app's) are finished
                recording::commands::recover_at_start(app.handle().clone(), library.clone());
                // Audio past its time is deleted now and every hour, by the earlier app's rules
                retention::commands::start(app.handle().clone(), library.clone());
                // Sync with the other devices: at launch, on focus, every few minutes, after changes
                vault::start(app.handle().clone(), library.clone());
                // AE6: deletes left waiting on a file in use are tried again
                meetings::start(app.handle().clone(), library.clone());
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
            recording::commands::recording_set_keep_model_ready,
            // ===== AE5c =====
            vault::commands::sync_status,
            vault::commands::sync_preview,
            vault::commands::sync_turn_on,
            vault::commands::sync_turn_off,
            vault::commands::sync_now,
            vault::commands::sync_anyway,
            vault::commands::sync_remove_files,
            vault::commands::sync_recorded_on,
            vault::commands::choose_folder,
            markdown::commands::markdown_status,
            markdown::commands::markdown_turn_on,
            markdown::commands::markdown_turn_off,
            markdown::commands::markdown_export_all,
            markdown::commands::markdown_replace,
            connector::commands::connector_status,
            connector::commands::connector_add,
            connector::commands::connector_remove,
            connector::commands::connector_test,
            // ===== AE6 =====
            updates::update_install,
            updates::update_blocked,
            release::about_texts,
            // ===== AE6 meetings =====
            meetings::commands::meeting_create,
            meetings::commands::meeting_rename,
            meetings::commands::meeting_discard_empty,
            meetings::commands::meeting_delete,
            meetings::commands::meeting_open,
            meetings::commands::meeting_lines,
            meetings::commands::meeting_audio,
            meetings::commands::meeting_keep_audio,
            meetings::commands::meeting_delete_audio,
            meetings::commands::meeting_show_folder,
            meetings::commands::summary_save,
            // ===== AE6 package 5: speakers from saved audio =====
            who_spoke::commands::speaker_detection,
            who_spoke::commands::speaker_models,
            who_spoke::commands::speaker_model_download,
            who_spoke::commands::speaker_model_cancel,
            who_spoke::commands::speakers_detect,
            who_spoke::commands::speakers_detect_stop,
            who_spoke::commands::speaker_two_people,
            who_spoke::commands::speakers_set_detect_on_save,
            // ===== Parity: recording =====
            note_pictures::notes_add_picture,
            note_pictures::notes_add_picture_file,
            note_pictures::notes_picture,
            recording::commands::recording_set_output,
            recording::commands::recording_set_language,
            recording::continuing::latest_recording,
            recording::levels::levels_start,
            recording::levels::levels_stop,
            retention::lists::storage_lists,
            retention::task::daily_check,
            // ===== Parity: summaries and models =====
            summary::more::summary_paste,
            summary::more::summary_language,
            summary::more::summary_set_language,
            summary::more::summary_model_download,
            summary::more::summary_model_cancel,
            summary::more::summary_model_delete,
            summary::more::ollama_models,
            summary::more::ollama_pull,
            summary::more::ollama_pull_cancel,
            summary::more::ollama_delete,
            summary::more::ai_test,
            summary::more::model_guide,
            summary::more::price_page_open,
            summary::more::model_speed_test,
            summary::more::model_speed_stop,
            summary::more::name_format,
            summary::more::name_format_try,
            summary::more::name_format_set,
            summary::more::meeting_suggest_name,
            summary::more::after_recordings,
            // ===== Parity: speech engines and settings =====
            summary::commands::transcript_replace_everywhere,
            links::open_link,
            notify::set_notifications_on,
            cloud_notice::cloud_notice,
            cloud_notice::cloud_notice_answer,
            speech::service::speech_service,
            speech::service::speech_service_choose,
            speech::service::speech_service_key,
            // Parity, People: a person renamed and removed, what they said, the map and topics
            people_links::commands::people_map,
            people_links::commands::person_links,
            people_links::commands::person_said,
            people_links::commands::person_rename,
            people_links::commands::person_remove,
            promises::commands::promises_all,
            promises::commands::before_meeting,
            typed::commands::attendee_add,
            typed::commands::attendee_remove,
            typed::commands::note_tick,
            topics::commands::topics_list,
            topics::commands::topic_use,
            topics::commands::topic_rename,
            topics::commands::topic_remove,
            topics::commands::topics_find,
            topics::commands::topics_now,
            topics::commands::topics_stop,
            markdown::commands::markdown_on,
            markdown::commands::markdown_show_folder,
        ])
        .build(tauri::generate_context!())
        .expect("Chatterleaf could not start")
        .run(|app, event| {
            // AE5c: after a start-up problem nothing was set up; the dialog quits the app
            let Some(recorder) = app.try_state::<Arc<recording::commands::Recorder>>() else { return };
            match event {
                // AE5c: the Dock icon brings back the window hidden to the tray
                #[cfg(target_os = "macos")]
                tauri::RunEvent::Reopen { has_visible_windows: false, .. } => tray::show_main(app),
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
                // Quit in the first seconds, while the speech model loads: the windows go at once
                // and the app once the load is over (exiting in the middle of one crashes)
                tauri::RunEvent::Exit => {
                    let speech = app.state::<Arc<Speech>>();
                    if speech.ready().is_loading() {
                        for window in app.webview_windows().values() {
                            let _ = window.hide();
                        }
                    }
                    speech.ready().close();
                }
                _ => {}
            }
        });
}
