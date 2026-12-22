//! What Settings can ask about retention, and the background sweep: at start, every hour, and when
//! the window comes to the front (at most every five minutes). One sweep at a time.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{Emitter, Manager};

use super::policy::Retention;
use super::policy::{clock_jumped, steady_now};
use super::sweep::{ApplyPreview, Guards, SweepReport};
use crate::library::Library;
use crate::recording::commands::Recorder;
use crate::who_spoke::commands::AudioDelete;

const EVERY: Duration = Duration::from_secs(60 * 60);
const FOCUS_GAP: Duration = Duration::from_secs(5 * 60);
/// How long a yes waits for a sweep already going; the page says it may wait this long
const AGREED_WAIT: Duration = Duration::from_secs(60);
/// Said when a sweep already going outlasts that wait
pub const STILL_GOING: &str = "A clean-up of recordings is still going, so nothing was changed. Try again in a few minutes.";
/// Told to the window when a sweep did something it shows
pub const EVENT: &str = "retention";

/// The sweep's state between runs
#[derive(Default)]
pub struct Sweeper {
    running: AtomicBool,
    /// Due recordings held back for a yes
    held: Mutex<Vec<String>>,
    clock_went_back: AtomicBool,
    earlier_app_open: AtomicBool,
    /// The wall clock and the steady clock when last compared, while the app runs
    last_tick: Mutex<Option<(chrono::DateTime<chrono::Utc>, Duration)>>,
    /// The wall clock leapt ahead and the person has not said the time is right
    clock_jumped: AtomicBool,
    last_focus: Mutex<Option<Instant>>,
    /// Recordings whose detection on save was run again since the app started
    tried_again: Mutex<HashSet<String>>,
    /// Parity: recordings the person said yes to whose move to the Bin did not work yet. The next
    /// sweep tries again, into the Bin; it never adds a recording nobody said yes to.
    bin_again: Mutex<HashSet<String>>,
}

/// Which recording's detection runs again now: the first not tried yet, and once all were, round
/// again from the first. One that can never finish (its drive is away) must not keep the rest
/// from their turn.
fn next_to_detect(tried: &mut HashSet<String>, waiting: &[String]) -> Option<String> {
    let next = match waiting.iter().find(|id| !tried.contains(*id)) {
        Some(id) => id.clone(),
        None => {
            tried.clear();
            waiting.first()?.clone()
        }
    };
    tried.insert(next.clone());
    Some(next)
}

impl Sweeper {
    /// Compares how far the wall clock moved with how much time really passed since last time
    fn check_clock(&self, now: chrono::DateTime<chrono::Utc>, steady: Duration) -> bool {
        let mut last = self.last_tick.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((then, was)) = *last {
            if clock_jumped(then, steady.saturating_sub(was), now) {
                self.clock_jumped.store(true, Ordering::SeqCst);
            }
        }
        if !self.clock_jumped.load(Ordering::SeqCst) {
            *last = Some((now, steady));
        }
        self.clock_jumped.load(Ordering::SeqCst)
    }

    fn held(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.held.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn bin_again(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.bin_again.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The turn to sweep; one already going is waited for up to `wait`
    async fn turn(self: &Arc<Self>, wait: Duration) -> Option<Turn> {
        let until = Instant::now() + wait;
        while self.running.swap(true, Ordering::SeqCst) {
            if Instant::now() >= until {
                return None;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Some(Turn(self.clone()))
    }

    /// What a yes to deleting audio needs before anything changes: no speaker detection reading
    /// audio (one starting meanwhile waits), and the turn to sweep. Otherwise why not, to be shown.
    pub(crate) async fn for_a_yes(self: &Arc<Self>, wait: Duration) -> Result<(AudioDelete, Turn), String> {
        let busy = AudioDelete::begin().ok_or_else(|| crate::who_spoke::commands::DETECTING_NOW.to_string())?;
        let turn = self.turn(wait).await.ok_or_else(|| STILL_GOING.to_string())?;
        Ok((busy, turn))
    }
}

/// Held by the one sweep going; the next may start when it is dropped
pub(crate) struct Turn(Arc<Sweeper>);

impl Drop for Turn {
    fn drop(&mut self) {
        self.0.running.store(false, Ordering::SeqCst);
    }
}

/// Retention as Settings shows it
#[derive(Serialize)]
pub struct RetentionView {
    pub setting: Retention,
    /// Recordings due at once, waiting for a yes: (meeting id, title)
    pub held: Vec<(String, String)>,
    pub clock_went_back: bool,
    /// The clock leapt more than a day ahead while the app ran: deleting waits for a yes
    pub clock_jumped: bool,
    /// The earlier app is open: no audio is deleted until it closes
    pub earlier_app_open: bool,
}

fn library(state: &tauri::State<'_, crate::State>) -> Result<Arc<Library>, String> {
    state.0.as_ref().cloned().map_err(Clone::clone)
}

fn plain(e: anyhow::Error) -> String {
    eprintln!("retention: {e:#}");
    "The recordings setting could not be read or saved.".to_string()
}

/// The earlier app is open, or it cannot be told that it is closed (`earlier_app::presence`)
async fn earlier_app_not_closed() -> bool {
    tauri::async_runtime::spawn_blocking(|| crate::earlier_app::presence() != crate::earlier_app::Presence::Closed).await.unwrap_or(true)
}

/// What deleting must wait for now: the earlier app open, or not known to be closed; the clock
/// leapt ahead. Also whether detection on save cut short can run again (AE6 package 5).
pub async fn guards(app: &tauri::AppHandle, now: chrono::DateTime<chrono::Utc>) -> Guards {
    let sweeper = app.state::<Arc<Sweeper>>().inner().clone();
    let earlier = earlier_app_not_closed().await;
    sweeper.earlier_app_open.store(earlier, Ordering::SeqCst);
    Guards {
        clock_jumped: sweeper.check_clock(now, steady_now()),
        earlier_app_open: earlier,
        detect_again: crate::who_spoke::commands::can_detect(app),
        deadline: None,
    }
}

/// One sweep, unless one is going. `agreed` covers meetings the person said yes to.
pub async fn sweep_once(app: &tauri::AppHandle, library: &Library, agreed: HashSet<String>) -> Option<SweepReport> {
    // AE6 package 5: a speaker detection is reading a meeting's audio; the next sweep goes ahead.
    // Held to the end, so a detection starting meanwhile waits for the sweep.
    let busy = AudioDelete::begin()?;
    let turn = app.state::<Arc<Sweeper>>().inner().turn(Duration::ZERO).await?;
    sweep_holding(app, library, agreed, busy, turn).await
}

/// As `sweep_once`, by a caller that already holds off speaker detection and has the turn.
/// None: the sweep failed.
async fn sweep_holding(
    app: &tauri::AppHandle,
    library: &Library,
    agreed: HashSet<String>,
    busy: AudioDelete,
    turn: Turn,
) -> Option<SweepReport> {
    let sweeper = app.state::<Arc<Sweeper>>().inner().clone();
    let roots = app.state::<Arc<Recorder>>().roots();
    let now = chrono::Utc::now();
    let guards = guards(app, now).await;
    let mut agreed = agreed;
    agreed.extend(sweeper.bin_again().iter().cloned());
    let result = library.retention_sweep(&roots, now, &agreed, guards).await;
    drop(busy);
    drop(turn);
    match result {
        Ok(report) => {
            sweeper.clock_went_back.store(report.clock_went_back, Ordering::SeqCst);
            if !report.clock_went_back && !report.clock_jumped && !report.earlier_app_open {
                *sweeper.bin_again() = report.bin_again.iter().cloned().collect();
                *sweeper.held() = report.held.clone();
            }
            if report.deleted > 0 || report.waiting > 0 || !report.held.is_empty() || report.clock_went_back || report.clock_jumped {
                let _ = app.emit(EVENT, &report);
            }
            // AE6 package 5: detection on save cut short by a quit runs again, one at a time,
            // or, without the model, the person is told why the audio was kept
            if report.detection_kept > 0 {
                let _ = app.emit(crate::who_spoke::commands::NOTE_EVENT, super::sweep::DETECTION_KEPT);
            }
            if !report.detect_again.is_empty() && !crate::who_spoke::commands::detecting() && !crate::who_spoke::commands::any_pending() {
                let next = next_to_detect(&mut sweeper.tried_again.lock().unwrap_or_else(|p| p.into_inner()), &report.detect_again);
                if let Some(id) = next {
                    crate::who_spoke::commands::after_save(app, &id, false);
                }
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
        clock_jumped: sweeper.clock_jumped.load(Ordering::SeqCst),
        earlier_app_open: sweeper.earlier_app_open.load(Ordering::SeqCst),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recording_that_never_finishes_does_not_keep_the_rest_from_detection() {
        let waiting = vec!["stuck".to_string(), "b".to_string(), "c".to_string()];
        let mut tried = HashSet::new();
        let turns: Vec<_> = (0..5).map(|_| next_to_detect(&mut tried, &waiting).unwrap()).collect();
        assert_eq!(turns, ["stuck", "b", "c", "stuck", "b"]);
        assert_eq!(next_to_detect(&mut tried, &[]), None);
    }

    #[tokio::test]
    async fn a_sweep_waits_its_turn_and_gives_up_when_the_wait_is_over() {
        let sweeper = Arc::new(Sweeper::default());
        let going = sweeper.turn(Duration::ZERO).await.expect("nothing is going");
        assert!(sweeper.turn(Duration::ZERO).await.is_none(), "an hourly sweep skips");
        assert!(sweeper.turn(Duration::from_millis(250)).await.is_none(), "the wait ends");
        let waiting = tokio::spawn({
            let sweeper = sweeper.clone();
            async move { sweeper.turn(Duration::from_secs(20)).await.is_some() }
        });
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(!waiting.is_finished());
        drop(going);
        assert!(waiting.await.unwrap(), "it goes once the other is done");
        assert!(sweeper.turn(Duration::ZERO).await.is_some(), "and gives the turn back");
    }

    #[test]
    fn a_wall_clock_that_leaps_ahead_pauses_deleting_until_trusted() {
        let sweeper = Sweeper::default();
        let t0 = chrono::Utc::now();
        let hour = Duration::from_secs(3600);
        assert!(!sweeper.check_clock(t0, Duration::from_secs(100)));
        assert!(!sweeper.check_clock(t0 + chrono::Duration::hours(1), Duration::from_secs(100) + hour));
        // Three days on the wall, an hour really
        let leapt = t0 + chrono::Duration::days(3);
        assert!(sweeper.check_clock(leapt, Duration::from_secs(100) + hour * 2));
        // It stays paused, and the leapt time is not kept as the time last seen
        assert!(sweeper.check_clock(leapt + chrono::Duration::hours(1), Duration::from_secs(100) + hour * 3));
        assert_eq!(sweeper.last_tick.lock().unwrap().unwrap().0, t0 + chrono::Duration::hours(1));
    }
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
    dir: tauri::State<'_, crate::settings::DataDir>,
    setting: Retention,
) -> Result<RetentionView, String> {
    let library = library(&state)?;
    library.set_retention(setting).await.map_err(plain)?;
    if setting == Retention::Always {
        // Nothing is deleted under Keep, so nothing waits for a yes, nor for another try
        sweeper.held().clear();
        sweeper.bin_again().clear();
    }
    // Parity: the daily check on Windows is there while audio is deleted, and goes with Keep
    super::task::follow_setting(dir.0.clone(), setting).await;
    view(&library, &sweeper).await
}

/// How many recordings, and how much audio, a setting would change if applied to those kept now
#[tauri::command]
pub async fn retention_preview(
    state: tauri::State<'_, crate::State>,
    setting: Retention,
    include_kept: Option<bool>,
) -> Result<ApplyPreview, String> {
    library(&state)?
        .retention_apply(setting, chrono::Utc::now(), false, include_kept.unwrap_or(false))
        .await
        .map_err(plain)
}

/// Applies a setting to the recordings kept now (after the preview), and saves it as the setting.
/// The recordings the preview named as due at once go now, to the Bin.
#[tauri::command]
pub async fn retention_apply(
    app: tauri::AppHandle,
    state: tauri::State<'_, crate::State>,
    sweeper: tauri::State<'_, Arc<Sweeper>>,
    dir: tauri::State<'_, crate::settings::DataDir>,
    setting: Retention,
    include_kept: Option<bool>,
) -> Result<RetentionView, String> {
    let library = library(&state)?;
    // As the sweep: nothing is stamped or deleted while the earlier app is open (or not known
    // closed), so a meeting it is busy with is never touched; same check as sync's
    if earlier_app_not_closed().await {
        return Err("Not while the earlier Chatterleaf app is open: it may be using these recordings. Close it, then apply.".into());
    }
    // Before anything is stamped: were the sweep below put off, by a detection or by a sweep
    // already going, what was agreed to here would later go for good instead of to the Bin.
    // Held through that sweep.
    let (busy, turn) = sweeper.for_a_yes(AGREED_WAIT).await?;
    let done = library
        .retention_apply(setting, chrono::Utc::now(), true, include_kept.unwrap_or(false))
        .await
        .map_err(plain)?;
    // Only the setting: the recordings were just stamped, so leaving Keep re-stamps nothing
    library.save_retention_setting(setting).await.map_err(plain)?;
    super::task::follow_setting(dir.0.clone(), setting).await;
    let agreed: HashSet<String> = done.due.into_iter().map(|(id, _)| id).collect();
    if !agreed.is_empty() && sweep_holding(&app, &library, agreed, busy, turn).await.is_none() {
        return Err("The setting was saved, but moving the audio to the Bin did not finish.".into());
    }
    view(&library, &sweeper).await
}

/// "Keep all recordings" to a batch held back: those recordings keep their audio; the setting
/// stays as it is
#[tauri::command]
pub async fn retention_keep_held(
    state: tauri::State<'_, crate::State>,
    sweeper: tauri::State<'_, Arc<Sweeper>>,
) -> Result<RetentionView, String> {
    let library = library(&state)?;
    let ids = sweeper.held().clone();
    library.retention_keep(&ids).await.map_err(plain)?;
    sweeper.held().clear();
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
    // Those shown when the person said yes, not ones a sweep holds back while this waits
    let agreed: HashSet<String> = sweeper.held().iter().cloned().collect();
    let (busy, turn) = sweeper.for_a_yes(AGREED_WAIT).await?;
    if sweep_holding(&app, &library, agreed, busy, turn).await.is_none() {
        return Err("Moving the audio to the Bin did not finish. Try again.".into());
    }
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
    sweeper.clock_jumped.store(false, Ordering::SeqCst);
    *sweeper.last_tick.lock().unwrap_or_else(|p| p.into_inner()) = Some((chrono::Utc::now(), steady_now()));
    sweep_once(&app, &library, HashSet::new()).await;
    view(&library, &sweeper).await
}
