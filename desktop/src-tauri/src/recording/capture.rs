//! The microphone and the computer's sound, through cpal. Each stream runs on a thread of its own
//! and sends mono blocks at the device's rate into the recording (`Feed`). The computer's sound
//! is the default output device opened for input: cpal makes a Core Audio process tap for it on
//! the Mac (macOS 14.6 or later) and uses WASAPI loopback on Windows.

use std::sync::mpsc::{channel, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};
use serde::Serialize;

use super::session::{Feed, Source};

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

/// A running capture stream; dropping it stops it
pub struct Capture {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
    pub name: String,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn mono_sender<T>(
    source: Source,
    rate: u32,
    channels: usize,
    feed: Sender<Feed>,
) -> impl FnMut(&[T], &cpal::InputCallbackInfo) + Send + 'static
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = channels.max(1);
    move |data: &[T], _| {
        let samples: Vec<f32> = data
            .chunks(channels)
            .map(|frame| frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / frame.len() as f32)
            .collect();
        let _ = feed.send(Feed::Audio { source, rate, samples });
    }
}

fn build(device: &cpal::Device, source: Source, feed: Sender<Feed>) -> Result<cpal::Stream> {
    let supported = match source {
        Source::Microphone => device.default_input_config(),
        // An output device opened for input records what it plays
        Source::System => device.default_output_config(),
    }
    .map_err(|e| anyhow!("the device's format could not be read: {e}"))?;
    let format = supported.sample_format();
    let config: StreamConfig = supported.into();
    let (rate, channels) = (config.sample_rate, config.channels as usize);
    let lost = feed.clone();
    let on_error = move |e: cpal::Error| {
        eprintln!("recording: {source:?} stream error: {e}");
        if matches!(e.kind(), cpal::ErrorKind::DeviceNotAvailable) {
            let _ = lost.send(Feed::Lost { source });
        }
    };
    let stream = match format {
        SampleFormat::F32 => device.build_input_stream::<f32, _, _>(config, mono_sender(source, rate, channels, feed), on_error, None),
        SampleFormat::I16 => device.build_input_stream::<i16, _, _>(config, mono_sender(source, rate, channels, feed), on_error, None),
        SampleFormat::I32 => device.build_input_stream::<i32, _, _>(config, mono_sender(source, rate, channels, feed), on_error, None),
        SampleFormat::U16 => device.build_input_stream::<u16, _, _>(config, mono_sender(source, rate, channels, feed), on_error, None),
        other => return Err(anyhow!("the device's sample format ({other}) is not supported")),
    }
    .map_err(|e| anyhow!("the stream could not be opened: {e}"))?;
    stream.play().map_err(|e| anyhow!("the stream could not start: {e}"))?;
    Ok(stream)
}

fn open(source: Source, wanted: Option<String>, feed: Sender<Feed>) -> Result<Capture> {
    let (ready_tx, ready_rx) = channel::<Result<String>>();
    let (stop_tx, stop_rx) = channel::<()>();
    let thread = std::thread::Builder::new()
        .name(format!("recording-{source:?}").to_lowercase())
        .spawn(move || {
            let host = cpal::default_host();
            let device = match source {
                Source::Microphone => wanted
                    .as_deref()
                    .and_then(|w| host.input_devices().ok()?.find(|d| name_of(d).as_deref() == Some(w)))
                    .or_else(|| host.default_input_device()),
                Source::System => host.default_output_device(),
            };
            let Some(device) = device else {
                let _ = ready_tx.send(Err(anyhow!(match source {
                    Source::Microphone => "No microphone was found.",
                    Source::System => "No sound output was found to record the computer's sound from.",
                })));
                return;
            };
            let name = name_of(&device).unwrap_or_else(|| "Unnamed device".into());
            match build(&device, source, feed) {
                Ok(stream) => {
                    let _ = ready_tx.send(Ok(name));
                    // Held here until the capture is dropped
                    let _ = stop_rx.recv();
                    drop(stream);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            }
        })?;
    // Opening can wait on a permission prompt
    match ready_rx.recv_timeout(Duration::from_secs(120)) {
        Ok(Ok(name)) => Ok(Capture {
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
pub fn open_microphone(name: Option<&str>, feed: Sender<Feed>) -> Result<Capture> {
    open(Source::Microphone, name.map(str::to_string), feed)
}

/// Opens the computer's sound
pub fn open_system_audio(feed: Sender<Feed>) -> Result<Capture> {
    open(Source::System, None, feed)
}

/// Plays an audio file into a recording as if it were a microphone, at the speed it was
/// recorded (`speed` 1.0) or faster. For tests and for trying the pipeline without speaking.
pub fn play_file(path: &std::path::Path, source: Source, speed: f64, feed: Sender<Feed>) -> Result<JoinHandle<()>> {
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
    }
}
