//! What Settings can ask about retention, and the background sweep: at start, every hour, and when
//! the window comes to the front (at most every five minutes). One sweep at a time.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{Emitter, Manager};

use super::policy::Retention;
use super::sweep::{ApplyPreview, SweepReport};
use crate::library::Library;
use crate::recording::commands::Recorder;

const EVERY: Duration = Duration::from_secs(60 * 60);
const FOCUS_GAP: Duration = Duration::from_secs(5 * 60);
/// Told to the window when a sweep did something it shows
pub const EVENT: &str = "retention";

/// The sweep's state between runs
#[derive(Default)]
pub struct Sweeper {
    running: AtomicBool,
    /// Due recordings held back for a yes
    held: Mutex<Vec<String>>,
    clock_went_back: AtomicBool,
    last_focus: Mutex<Option<Instant>>,
}

impl Sweeper {
    fn held(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.held.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Retention as Settings shows it
#[derive(Serialize)]
pub struct RetentionView {
    pub setting: Retention,
    /// Recordings due at once, waiting for a yes: (meeting id, title)
    pub held: Vec<(String, String)>,
    pub clock_went_back: bool,
}

fn library(state: &tauri::State<'_, crate::State>) -> Result<Arc<Library>, String> {
    state.0.as_ref().cloned().map_err(Clone::clone)
}

fn plain(e: anyhow::Error) -> String {
    eprintln!("retention: {e:#}");
    "The recordings setting could not be read or saved.".to_string()
}

/// One sweep, unless one is going. `agreed` covers meetings the person said yes to.
pub async fn sweep_once(app: &tauri::AppHandle, library: &Library, agreed: HashSet<String>) -> Option<SweepReport> {
    let sweeper = app.state::<Arc<Sweeper>>().inner().clone();
    if sweeper.running.swap(true, Ordering::SeqCst) {
        return None;
    }
    let roots = app.state::<Arc<Recorder>>().roots();
    let result = library.retention_sweep(&roots, chrono::Utc::now(), &agreed).await;
    sweeper.running.store(false, Ordering::SeqCst);
    match result {
        Ok(report) => {
            sweeper.clock_went_back.store(report.clock_went_back, Ordering::SeqCst);
            if !report.clock_went_back {
                *sweeper.held() = report.held.clone();
            }
            if report.deleted > 0 || !report.held.is_empty() || report.clock_went_back {
                let _ = app.emit(EVENT, &report);
            }
            Some(report)
        }
        Err(e) => {
            eprintln!("retention: sweep failed: {e:#}");
            None
        }
    }
}

/// Starts the sweeps: now, then every hour
pub fn start(app: tauri::AppHandle, library: Arc<Library>) {
    tauri::async_runtime::spawn(async move {
        loop {
            sweep_once(&app, &library, HashSet::new()).await;
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// The main window came to the front: a sweep, if the last focus sweep was a while ago
pub fn on_focus(app: &tauri::AppHandle) {
    let sweeper = app.state::<Arc<Sweeper>>().inner().clone();
    {
        let mut last = sweeper.last_focus.lock().unwrap_or_else(|p| p.into_inner());
        if last.is_some_and(|t| t.elapsed() < FOCUS_GAP) {
            return;
        }
        *last = Some(Instant::now());
    }
    let Ok(library) = app.state::<crate::State>().0.clone() else {
        return;
    };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        sweep_once(&app, &library, HashSet::new()).await;
    });
}

async fn view(library: &Library, sweeper: &Sweeper) -> Result<RetentionView, String> {
    let setting = library.retention_setting().await.map_err(plain)?.retention;
    let ids = sweeper.held().clone();
    Ok(RetentionView {
        setting,
        held: library.titles_of(&ids).await.map_err(plain)?,
        clock_went_back: sweeper.clock_went_back.load(Ordering::SeqCst),
    })
}

#[tauri::command]
pub async fn retention_view(
    state: tauri::State<'_, crate::State>,
    sweeper: tauri::State<'_, Arc<Sweeper>>,
) -> Result<RetentionView, String> {
    let library = library(&state)?;
    view(&library, &sweeper).await
}

/// Saves the setting for recordings made from now on
#[tauri::command]
pub async fn retention_set(
    state: tauri::State<'_, crate::State>,
    sweeper: tauri::State<'_, Arc<Sweeper>>,
    setting: Retention,
) -> Result<RetentionView, String> {
    let library = library(&state)?;
    library.set_retention(setting).await.map_err(plain)?;
    if setting == Retention::Always {
        // Nothing is deleted under Keep, so nothing waits for a yes
        sweeper.held().clear();
    }
    view(&library, &sweeper).await
}

/// How many recordings, and how much audio, a setting would change if applied to those kept now
#[tauri::command]
pub async fn retention_preview(state: tauri::State<'_, crate::State>, setting: Retention) -> Result<ApplyPreview, String> {
    library(&state)?
        .retention_apply(setting, chrono::Utc::now(), false)
        .await
        .map_err(plain)
}

/// Applies a setting to the recordings kept now (after the preview), and saves it as the setting
#[tauri::command]
pub async fn retention_apply(
    state: tauri::State<'_, crate::State>,
    sweeper: tauri::State<'_, Arc<Sweeper>>,
    setting: Retention,
) -> Result<RetentionView, String> {
    let library = library(&state)?;
    library.retention_apply(setting, chrono::Utc::now(), true).await.map_err(plain)?;
    library.set_retention(setting).await.map_err(plain)?;
    view(&library, &sweeper).await
}

/// The person said yes to the recordings held back: they go now (and only they)
#[tauri::command]
pub async fn retention_confirm(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::State>,
    sweeper: tauri::State<'_, Arc<Sweeper>>,
) -> Result<RetentionView, String> {
    let library = library(&state)?;
    let agreed: HashSet<String> = sweeper.held().iter().cloned().collect();
    sweep_once(&app, &library, agreed).await;
    view(&library, &sweeper).await
}

/// The person checked the date and time after the clock went back: deleting goes on from now
#[tauri::command]
pub async fn retention_trust_clock(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::State>,
    sweeper: tauri::State<'_, Arc<Sweeper>>,
) -> Result<RetentionView, String> {
    let library = library(&state)?;
    library.retention_trust_clock(chrono::Utc::now()).await.map_err(plain)?;
    sweeper.clock_went_back.store(false, Ordering::SeqCst);
    sweep_once(&app, &library, HashSet::new()).await;
    view(&library, &sweeper).await
}
