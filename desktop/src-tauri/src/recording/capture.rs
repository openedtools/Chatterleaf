//! The microphone and the computer's sound, through cpal. Each stream runs on a thread of its own.
//! Its callback (on the system's audio thread) only turns each frame into one mono sample and
//! pushes it into a fixed ring buffer (`Tap`): no allocation, no lock, no waiting. A sample that
//! finds the ring full is counted, never silently dropped. The recording reads the rings.
//!
//! The computer's sound is the default output device opened for input: cpal makes a Core Audio
//! process tap for it on the Mac (macOS 14.6 or later) and uses WASAPI loopback on Windows. When
//! the default output changes (headphones plugged in), the tap follows it, and so does the
//! microphone when none was chosen: the new stream opens before the old one closes.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};
use serde::Serialize;

use super::session::{Feed, Source};

/// Seconds of sound a ring holds before samples are lost (the recording reads it every few ms)
const RING_SECONDS: usize = 4;
/// How often a stream that follows the default device checks whether it changed
const FOLLOW_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Microphone {
    pub name: String,
    pub default: bool,
}

fn name_of(device: &cpal::Device) -> Option<String> {
    device
        .description()
        .ok()
        .map(|d| d.name().to_string())
        .filter(|n| !n.trim().is_empty())
}

/// The microphones on this computer, the system's default first
pub fn microphones() -> Vec<Microphone> {
    let host = cpal::default_host();
    let default = host.default_input_device().and_then(|d| name_of(&d));
    let mut out: Vec<Microphone> = Vec::new();
    if let Ok(devices) = host.input_devices() {
        for d in devices {
            if let Some(name) = name_of(&d) {
                if !out.iter().any(|m| m.name == name) {
                    out.push(Microphone {
                        default: Some(&name) == default.as_ref(),
                        name,
                    });
                }
            }
        }
    }
    out.sort_by_key(|m| !m.default);
    out
}

/// Parity: the sound outputs on this computer, whose sound can be recorded, the default first
pub fn outputs() -> Vec<Microphone> {
    let host = cpal::default_host();
    let default = host.default_output_device().and_then(|d| name_of(&d));
    let names = host.output_devices().map(|all| all.filter_map(|d| name_of(&d)).collect::<Vec<_>>());
    let mut out: Vec<Microphone> = Vec::new();
    for name in names.unwrap_or_default() {
        if !out.iter().any(|o| o.name == name) {
            out.push(Microphone {
                default: Some(&name) == default.as_ref(),
                name,
            });
        }
    }
    out.sort_by_key(|o| !o.default);
    out
}

/// Milliseconds since the recorder's clock started (for "when did this stream last speak")
pub fn now_ms() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// What a stream's callback tells the recording, without locks
#[derive(Debug, Default)]
pub struct TapStats {
    /// Samples that found the ring full
    pub overruns: AtomicU64,
    /// `now_ms` of the last callback (0: none yet)
    pub last_ms: AtomicU64,
    /// The stream has stopped; what is left in the ring is all there is
    pub closed: AtomicBool,
}

/// One stream's ring of mono samples at the device's rate, read by the recording
pub struct Tap {
    pub source: Source,
    pub rate: u32,
    /// The device's name, for the screen
    pub name: String,
    pub ring: rtrb::Consumer<f32>,
    pub stats: Arc<TapStats>,
}

impl std::fmt::Debug for Tap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tap")
            .field("source", &self.source)
            .field("rate", &self.rate)
            .finish_non_exhaustive()
    }
}

/// A ring for a stream: the end the callback writes and the tap the recording reads
pub fn ring(source: Source, rate: u32, name: &str, seconds: usize) -> (rtrb::Producer<f32>, Tap) {
    let (producer, consumer) = rtrb::RingBuffer::new((rate as usize * seconds).max(1024));
    (
        producer,
        Tap {
            source,
            rate,
            name: name.to_string(),
            ring: consumer,
            stats: Arc::new(TapStats::default()),
        },
    )
}

/// A running capture; dropping it stops it
pub struct Capture {
    stop: Option<SyncSender<()>>,
    thread: Option<JoinHandle<()>>,
    name: Arc<Mutex<String>>,
}

impl Capture {
    /// The device being recorded now (it changes when the default device does)
    pub fn name(&self) -> String {
        self.name.lock().map(|n| n.clone()).unwrap_or_default()
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// The callback: frames to mono, into the ring. Runs on the audio thread, so it allocates nothing.
fn ring_writer<T>(
    channels: usize,
    mut producer: rtrb::Producer<f32>,
    stats: Arc<TapStats>,
) -> impl FnMut(&[T], &cpal::InputCallbackInfo) + Send + 'static
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = channels.max(1);
    move |data: &[T], _| {
        stats.last_ms.store(now_ms(), Ordering::Relaxed);
        let mut lost = 0u64;
        for frame in data.chunks(channels) {
            let mono = frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / frame.len() as f32;
            if producer.push(mono).is_err() {
                lost += 1;
            }
        }
        if lost > 0 {
            stats.overruns.fetch_add(lost, Ordering::Relaxed);
        }
    }
}

/// The stream is over and will not come back by itself: its device went, its format changed
/// (headphones switching to their call sound), or the system's sound service stopped. On Windows
/// any error but the three named here ends the stream, whatever its kind, so an unknown one
/// counts as the end: opening a stream once too often costs a moment, a silent one the meeting.
fn ends_stream(kind: cpal::ErrorKind) -> bool {
    !matches!(
        kind,
        cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied | cpal::ErrorKind::DeviceChanged
    )
}

/// Opens a stream on the device and hands its tap to the recording
fn build(device: &cpal::Device, source: Source, name: &str, feed: &SyncSender<Feed>) -> Result<Open> {
    let supported = match source {
        Source::Microphone => device.default_input_config(),
        // An output device opened for input records what it plays
        Source::System => device.default_output_config(),
    }
    .map_err(|e| anyhow!("the device's format could not be read: {e}"))?;
    let format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let (rate, channels) = (config.sample_rate, config.channels as usize);
    let (producer, tap) = ring(source, rate, name, RING_SECONDS);
    let stats = tap.stats.clone();
    let lost = feed.clone();
    let dead = Arc::new(AtomicBool::new(false));
    let ended = dead.clone();
    let on_error = move |e: cpal::Error| {
        if ends_stream(e.kind()) {
            ended.store(true, Ordering::Relaxed);
        }
        eprintln!("recording: {source:?} stream error: {e}");
        if matches!(e.kind(), cpal::ErrorKind::DeviceNotAvailable) {
            // Never blocks the audio thread
            let _ = lost.try_send(Feed::Lost { source });
        }
    };
    let s = stats.clone();
    let stream = match format {
        SampleFormat::F32 => device.build_input_stream::<f32, _, _>(config, ring_writer(channels, producer, s), on_error, None),
        SampleFormat::I16 => device.build_input_stream::<i16, _, _>(config, ring_writer(channels, producer, s), on_error, None),
        SampleFormat::I32 => device.build_input_stream::<i32, _, _>(config, ring_writer(channels, producer, s), on_error, None),
        SampleFormat::U16 => device.build_input_stream::<u16, _, _>(config, ring_writer(channels, producer, s), on_error, None),
        other => return Err(anyhow!("the device's sample format ({other}) is not supported")),
    }
    .map_err(|e| anyhow!("the stream could not be opened: {e}"))?;
    stream.play().map_err(|e| anyhow!("the stream could not start: {e}"))?;
    feed.send(Feed::Tap(tap)).map_err(|_| anyhow!("the recording has ended"))?;
    Ok(Open { stream, stats, dead })
}

fn default_device(host: &cpal::Host, source: Source) -> Option<cpal::Device> {
    match source {
        Source::Microphone => host.default_input_device(),
        Source::System => host.default_output_device(),
    }
}

/// A stream that is open, and the flag its tap reads when it stops
struct Open {
    stream: cpal::Stream,
    stats: Arc<TapStats>,
    /// The stream ended by itself: it is opened again
    dead: Arc<AtomicBool>,
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = self.stream.pause();
        self.stats.closed.store(true, Ordering::Relaxed);
    }
}

fn open(source: Source, wanted: Option<String>, feed: SyncSender<Feed>) -> Result<Capture> {
    let (ready_tx, ready_rx) = channel::<Result<String>>();
    let (stop_tx, stop_rx) = std::sync::mpsc::sync_channel::<()>(1);
    let name = Arc::new(Mutex::new(String::new()));
    let shown = name.clone();
    let thread = std::thread::Builder::new()
        .name(format!("recording-{source:?}").to_lowercase())
        .spawn(move || {
            let host = cpal::default_host();
            let pick = || match (&wanted, source) {
                (Some(w), Source::Microphone) => host
                    .input_devices()
                    .ok()
                    .and_then(|mut all| all.find(|d| name_of(d).as_deref() == Some(w.as_str())))
                    .or_else(|| host.default_input_device()),
                // Parity: the output chosen in Settings, or the default when it is gone
                (Some(w), Source::System) => host
                    .output_devices()
                    .ok()
                    .and_then(|mut all| all.find(|d| name_of(d).as_deref() == Some(w.as_str())))
                    .or_else(|| host.default_output_device()),
                _ => default_device(&host, source),
            };
            let device = pick();
            let Some(device) = device else {
                let _ = ready_tx.send(Err(anyhow!(match source {
                    Source::Microphone => "No microphone was found.",
                    Source::System => "No sound output was found to record the computer's sound from.",
                })));
                return;
            };
            let mut current = name_of(&device).unwrap_or_else(|| "Unnamed device".into());
            let mut open = match build(&device, source, &current, &feed) {
                Ok(opened) => opened,
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                    return;
                }
            };
            if let Ok(mut n) = shown.lock() {
                *n = current.clone();
            }
            let _ = ready_tx.send(Ok(current.clone()));
            // A device nobody chose follows the default device, and so does the computer's sound
            // when the chosen output was not there
            let follows = wanted.is_none() || (source == Source::System && wanted.as_deref() != Some(current.as_str()));
            let mut told = false;
            loop {
                match stop_rx.recv_timeout(FOLLOW_EVERY) {
                    Err(RecvTimeoutError::Timeout) if follows || open.dead.load(Ordering::Relaxed) => {}
                    Err(RecvTimeoutError::Timeout) => continue,
                    _ => break,
                }
                let ended = open.dead.load(Ordering::Relaxed);
                let Some(device) = (if ended { pick() } else { default_device(&host, source) }) else { continue };
                let Some(now) = name_of(&device) else { continue };
                if now == current && !ended {
                    continue;
                }
                // The new stream opens before the old one closes, so nothing falls between them
                match build(&device, source, &now, &feed) {
                    Ok(opened) => {
                        eprintln!("recording: {source:?} {}", if ended { "opened again" } else { "moved to the new default device" });
                        open = opened;
                        told = false;
                        current = now;
                        if let Ok(mut n) = shown.lock() {
                            *n = current.clone();
                        }
                    }
                    // Tried again every second, and said once
                    Err(e) if !told => {
                        told = true;
                        eprintln!("recording: {source:?} could not be opened again: {e:#}");
                    }
                    Err(_) => {}
                }
            }
            drop(open);
        })?;
    // Opening can wait on a permission prompt
    match ready_rx.recv_timeout(Duration::from_secs(120)) {
        Ok(Ok(_)) => Ok(Capture {
            stop: Some(stop_tx),
            thread: Some(thread),
            name,
        }),
        Ok(Err(e)) => {
            let _ = thread.join();
            Err(e)
        }
        Err(_) => Err(anyhow!("the device did not answer")),
    }
}

/// Opens the named microphone, or the system's default when it is gone or none is named
pub fn open_microphone(name: Option<&str>, feed: SyncSender<Feed>) -> Result<Capture> {
    open(Source::Microphone, name.map(str::to_string), feed)
}

/// Opens the computer's sound: the named output's, or the system's default when it is gone or
/// none is named
pub fn open_system_audio(name: Option<&str>, feed: SyncSender<Feed>) -> Result<Capture> {
    open(Source::System, name.map(str::to_string), feed)
}

/// Plays an audio file into a recording as if it were a microphone, at the speed it was
/// recorded (`speed` 1.0) or faster. For tests and for trying the pipeline without speaking.
pub fn play_file(path: &std::path::Path, source: Source, speed: f64, feed: SyncSender<Feed>) -> Result<JoinHandle<()>> {
    let samples = crate::speech::audio::read_file(path)?;
    let rate = crate::speech::audio::SAMPLE_RATE;
    Ok(std::thread::spawn(move || {
        let block = rate as usize / 100;
        for chunk in samples.chunks(block) {
            if feed
                .send(Feed::Audio {
                    source,
                    rate,
                    samples: chunk.to_vec(),
                })
                .is_err()
            {
                return;
            }
            if speed > 0.0 {
                std::thread::sleep(Duration::from_secs_f64(0.01 / speed));
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_microphones_never_fails() {
        // A computer with no microphone (a build machine) gives an empty list
        let mics = microphones();
        assert!(mics.iter().filter(|m| m.default).count() <= 1);
        assert!(outputs().iter().filter(|o| o.default).count() <= 1);
    }

    #[test]
    fn every_error_that_ends_a_stream_opens_it_again() {
        use cpal::ErrorKind;
        for kind in [
            ErrorKind::DeviceNotAvailable,
            ErrorKind::StreamInvalidated,
            // Windows: the audio service stopped, and any code cpal has no name for
            ErrorKind::HostUnavailable,
            ErrorKind::BackendError,
            ErrorKind::DeviceBusy,
            ErrorKind::UnsupportedConfig,
            ErrorKind::UnsupportedOperation,
            ErrorKind::PermissionDenied,
            ErrorKind::ResourceExhausted,
            ErrorKind::Other,
        ] {
            assert!(ends_stream(kind), "{kind:?}");
        }
        // The stream goes on after these: opening it again each time would only cut the sound
        for kind in [ErrorKind::Xrun, ErrorKind::RealtimeDenied, ErrorKind::DeviceChanged] {
            assert!(!ends_stream(kind), "{kind:?}");
        }
    }

    #[test]
    fn a_full_ring_counts_what_it_could_not_hold() {
        let (producer, mut tap) = ring(Source::Microphone, 1000, "Test", 1);
        let mut write = ring_writer::<f32>(2, producer, tap.stats.clone());
        // 1500 stereo frames into a ring of 1024
        let data = vec![0.5f32; 3000];
        let info = cpal::InputCallbackInfo::new(cpal::InputStreamTimestamp {
            callback: cpal::StreamInstant::ZERO,
            capture: cpal::StreamInstant::ZERO,
        });
        write(&data, &info);
        assert_eq!(tap.ring.slots(), 1024);
        assert_eq!(tap.stats.overruns.load(Ordering::Relaxed), 1500 - 1024);
        assert!(tap.stats.last_ms.load(Ordering::Relaxed) > 0);
        assert_eq!(tap.ring.pop().unwrap(), 0.5);
    }
}
