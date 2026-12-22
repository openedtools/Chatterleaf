//! A sound check for Settings (parity): how loud the chosen microphone and output are right now,
//! while the person looks. Nothing is kept: each reading is one number, and the samples are gone
//! once it is taken. The check only runs when asked for, ends by itself after a minute, and lets
//! go of the devices when a recording starts.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::Emitter;

use super::capture::{self, Capture, Tap};
use super::commands::Recorder;
use super::permissions;
use super::prefs;
use super::session::{Feed, Source};

/// The event the window hears the levels through
pub const EVENT: &str = "audio-levels";
/// How often a level is said
const EVERY: Duration = Duration::from_millis(100);
/// A check nobody ended is over after this long
const LONGEST: Duration = Duration::from_secs(60);

/// The loudest sample since the last reading, 0 to 1; None for a device that is not open
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Reading {
    pub microphone: Option<f32>,
    pub system: Option<f32>,
    /// The check is over
    pub ended: bool,
}

/// Empties a ring, keeping only its loudest sample
fn loudest(tap: &mut Tap) -> f32 {
    let mut peak = 0.0f32;
    while let Ok(sample) = tap.ring.pop() {
        peak = peak.max(sample.abs());
    }
    if peak.is_finite() {
        peak.min(1.0)
    } else {
        0.0
    }
}

/// Reads the devices until told to stop or `longest` is over; the last reading says so
fn read(feed: &Receiver<Feed>, stop: &AtomicBool, every: Duration, longest: Duration, say: impl Fn(Reading)) {
    let until = Instant::now() + longest;
    let mut taps: Vec<Tap> = Vec::new();
    while !stop.load(Ordering::SeqCst) && Instant::now() < until {
        std::thread::sleep(every);
        while let Ok(news) = feed.try_recv() {
            match news {
                // A device that changed takes the place of the one before
                Feed::Tap(tap) => {
                    taps.retain(|t| t.source != tap.source);
                    taps.push(tap);
                }
                Feed::Lost { source } => taps.retain(|t| t.source != source),
                Feed::Audio { .. } => {}
            }
        }
        let mut now = Reading::default();
        for tap in &mut taps {
            let level = Some(loudest(tap));
            match tap.source {
                Source::Microphone => now.microphone = level,
                Source::System => now.system = level,
            }
        }
        say(now);
    }
    say(Reading {
        ended: true,
        ..Reading::default()
    });
}

struct Check {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// The sound check going, if one is
#[derive(Default)]
pub struct Levels(Mutex<Option<Check>>);

impl Levels {
    /// Ends the check and waits until its devices are closed
    pub fn stop(&self) {
        let check = self.0.lock().unwrap_or_else(|p| p.into_inner()).take();
        end(check);
    }
}

fn end(check: Option<Check>) {
    if let Some(check) = check {
        check.stop.store(true, Ordering::SeqCst);
        let _ = check.thread.join();
    }
}

type LevelsState<'a> = tauri::State<'a, Arc<Levels>>;

/// Starts the check on the remembered devices; a check already going starts again on them
#[tauri::command]
pub async fn levels_start(app: tauri::AppHandle, levels: LevelsState<'_>, recorder: tauri::State<'_, Arc<Recorder>>) -> Result<(), String> {
    let (levels, recorder) = (levels.inner().clone(), recorder.inner().clone());
    tauri::async_runtime::spawn_blocking(move || {
        let mut going = levels.0.lock().unwrap_or_else(|p| p.into_inner());
        end(going.take());
        if recorder.is_recording() {
            return Err("A recording is going, so the sound is already being heard.".to_string());
        }
        if permissions::ask_microphone() == permissions::Access::Denied {
            return Err("Chatterleaf may not use the microphone. Allow it in the system's privacy settings first.".into());
        }
        let p = prefs::read(recorder.data_dir().0);
        let (tx, rx) = sync_channel::<Feed>(super::session::FEED_SLOTS);
        let microphone = capture::open_microphone(p.microphone.as_deref(), tx.clone()).map_err(|e| {
            eprintln!("levels: microphone not opened: {e:#}");
            "The microphone could not be opened. Check that one is connected, or choose another.".to_string()
        })?;
        let system: Option<Capture> = (p.system_audio && permissions::system_audio_supported())
            .then(|| capture::open_system_audio(p.system_device.as_deref(), tx))
            .and_then(|opened| opened.map_err(|e| eprintln!("levels: computer sound not opened: {e:#}")).ok());
        // A recording that started while the devices opened has them to itself
        if recorder.is_recording() {
            return Err("A recording is going, so the sound is already being heard.".into());
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let thread = std::thread::Builder::new()
            .name("sound-check".into())
            .spawn(move || {
                read(&rx, &stopping, EVERY, LONGEST, |r| {
                    let _ = app.emit(EVENT, r);
                });
                drop((microphone, system));
            })
            .map_err(|e| e.to_string())?;
        *going = Some(Check { stop, thread });
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn levels_stop(levels: LevelsState<'_>) -> Result<(), String> {
    let levels = levels.inner().clone();
    tauri::async_runtime::spawn_blocking(move || levels.stop())
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reading_is_the_loudest_sample_since_the_last_one() {
        let (mut mic, tap) = capture::ring(Source::Microphone, 1000, "Made up", 1);
        let (tx, rx) = sync_channel(4);
        tx.send(Feed::Tap(tap)).unwrap();
        for s in [0.1, -0.6, 0.2] {
            mic.push(s).unwrap();
        }
        let said = Mutex::new(Vec::new());
        let stop = AtomicBool::new(false);
        read(&rx, &stop, Duration::from_millis(1), Duration::from_secs(5), |r| {
            let mut said = said.lock().unwrap();
            said.push(r);
            if said.len() == 2 {
                stop.store(true, Ordering::SeqCst);
            }
        });
        let said = said.into_inner().unwrap();
        assert_eq!(said[0].microphone, Some(0.6));
        assert_eq!(said[0].system, None, "not open");
        assert_eq!(said[1].microphone, Some(0.0), "each sample counts once");
        assert_eq!(
            said.last(),
            Some(&Reading {
                ended: true,
                ..Reading::default()
            })
        );
    }

    #[test]
    fn a_check_nobody_ends_is_over_by_itself() {
        let (_tx, rx) = sync_channel(1);
        let ended = AtomicBool::new(false);
        read(
            &rx,
            &AtomicBool::new(false),
            Duration::from_millis(1),
            Duration::from_millis(20),
            |r| ended.store(r.ended, Ordering::SeqCst),
        );
        assert!(ended.load(Ordering::SeqCst));
    }

    #[test]
    fn a_device_that_goes_away_shows_no_level() {
        let (_mic, tap) = capture::ring(Source::Microphone, 1000, "Made up", 1);
        let (tx, rx) = sync_channel(4);
        tx.send(Feed::Tap(tap)).unwrap();
        tx.send(Feed::Lost {
            source: Source::Microphone,
        })
        .unwrap();
        let first = Mutex::new(None);
        read(
            &rx,
            &AtomicBool::new(false),
            Duration::from_millis(1),
            Duration::from_millis(10),
            |r| {
                first.lock().unwrap().get_or_insert(r);
            },
        );
        assert_eq!(first.into_inner().unwrap().unwrap().microphone, None);
    }
}
