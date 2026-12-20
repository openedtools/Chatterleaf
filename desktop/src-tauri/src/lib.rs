//! Chatterleaf's new desktop app. The UI talks to this core only through the commands below.

pub mod data_dir;
pub mod library;
pub mod schema;

#[cfg(any(test, feature = "sample"))]
pub mod sample;

use library::{Library, Listing, Meeting};
use serde::Serialize;
use tauri::Manager;

/// The open library, or why it could not be opened
struct State(Result<Library, String>);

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
    state.0.as_ref().map_err(Clone::clone)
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
            let path = dir.join(data_dir::DATABASE_FILE);
            let opened = tauri::async_runtime::block_on(Library::open(&path)).map_err(|e| format!("{e:#}"));
            if let Err(problem) = &opened {
                eprintln!("library: not opened: {problem}");
            }
            app.manage(State(opened));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![library_status, list_meetings, get_meeting])
        .run(tauri::generate_context!())
        .expect("Chatterleaf could not start");
}
