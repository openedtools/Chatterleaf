//! Audio for the engines: both want mono samples at 16 kHz, as 32-bit floats between -1 and 1.
//! This reads an audio file (M4A/AAC, WAV, MP3, FLAC) into that form.

use std::path::Path;

use anyhow::{anyhow, Context, Result};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as DecodeError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// The rate both engines expect
pub const SAMPLE_RATE: u32 = 16_000;

/// Reads a whole audio file as mono 16 kHz samples.
pub fn read_file(path: &Path) -> Result<Vec<f32>> {
    let (samples, rate, channels) = decode(path)?;
    Ok(prepare(&samples, channels, rate))
}

/// Mixes interleaved samples down to mono, scales them into -1..1 when they go past it, and
/// resamples to 16 kHz.
pub fn prepare(interleaved: &[f32], channels: usize, rate: u32) -> Vec<f32> {
    let channels = channels.max(1);
    let mut mono: Vec<f32> = interleaved
        .chunks(channels)
        .map(|frame| {
            let sum: f32 = frame.iter().map(|s| if s.is_finite() { *s } else { 0.0 }).sum();
            sum / frame.len() as f32
        })
        .collect();
    let peak = mono.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if peak > 1.0 {
        mono.iter_mut().for_each(|s| *s /= peak);
    }
    resample(&mono, rate, SAMPLE_RATE)
}

/// Decodes a file to interleaved samples, with the rate and channel count the decoder produced
/// (not the container's claim: HE-AAC files claim twice the rate of the audio inside).
fn decode(path: &Path) -> Result<(Vec<f32>, u32, usize)> {
    // The folder is named after the meeting, and this is logged, so the path stays out
    let file = std::fs::File::open(path).context("open the audio")?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(&hint, source, FormatOptions::default(), MetadataOptions::default())
        .context("not an audio file this app can read")?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| anyhow!("the file has no audio"))?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| anyhow!("the audio's format is unknown"))?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .context("no decoder for this audio")?;

    let mut samples = Vec::new();
    let mut rate = 0;
    let mut channels = 0;
    let mut buffer = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(DecodeError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(anyhow!(e).context("reading the audio failed")),
        };
        if packet.track_id != track_id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(decoded) => {
                rate = decoded.spec().rate();
                channels = decoded.spec().channels().count();
                buffer.resize(decoded.samples_interleaved(), 0.0f32);
                decoded.copy_to_slice_interleaved(&mut buffer);
                samples.extend_from_slice(&buffer);
            }
            // A damaged packet: skip it, as players do
            Err(DecodeError::DecodeError(_)) => {}
            Err(e) => return Err(anyhow!(e).context("decoding the audio failed")),
        }
    }
    if rate == 0 || channels == 0 {
        return Err(anyhow!("the file holds no audio"));
    }
    Ok((samples, rate, channels))
}

/// Band-limited resampling with a windowed sinc (Blackman window). Offline use only: it reads the
/// whole input. Lowering the rate filters out what the new rate cannot hold, so speech keeps its
/// shape and no aliasing creeps in.
pub fn resample(input: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || input.is_empty() || from == 0 || to == 0 {
        return input.to_vec();
    }
    const HALF_TAPS: f64 = 32.0;
    let ratio = to as f64 / from as f64;
    // The cutoff, as a fraction of the input rate's Nyquist: a little under the lower Nyquist
    let cutoff = ratio.min(1.0) * 0.94;
    let reach = HALF_TAPS / cutoff;
    let out_len = ((input.len() as f64) * ratio).round() as usize;
    let mut out = Vec::with_capacity(out_len);
    for n in 0..out_len {
        let centre = n as f64 / ratio;
        let first = (centre - reach).ceil().max(0.0) as usize;
        let last = ((centre + reach).floor() as usize).min(input.len() - 1);
        let mut acc = 0.0f64;
        let mut weight = 0.0f64;
        for (i, sample) in input.iter().enumerate().take(last + 1).skip(first) {
            let x = i as f64 - centre;
            let w = sinc(x * cutoff) * blackman(x / reach);
            acc += *sample as f64 * w;
            weight += w;
        }
        out.push(if weight.abs() > 1e-9 { (acc / weight) as f32 } else { 0.0 });
    }
    out
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

/// A Blackman window over -1..1
fn blackman(t: f64) -> f64 {
    if t.abs() >= 1.0 {
        return 0.0;
    }
    let a = std::f64::consts::PI * (t + 1.0);
    0.42 - 0.5 * a.cos() + 0.08 * (2.0 * a).cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(freq: f32, rate: u32, seconds: f32) -> Vec<f32> {
        (0..(rate as f32 * seconds) as usize)
            .map(|i| (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin() * 0.5)
            .collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn audio_that_cannot_be_opened_is_reported_without_its_folder() {
        let dir = tempfile::tempdir().unwrap();
        let logged = format!("{:#}", read_file(&dir.path().join("Heron talk_2026-12-20/audio.mp4")).unwrap_err());
        assert!(!logged.contains("Heron") && !logged.contains('/'), "{logged}");
    }

    #[test]
    fn stereo_becomes_mono_by_averaging() {
        assert_eq!(prepare(&[0.5, -0.5, 1.0, 0.0], 2, SAMPLE_RATE), vec![0.0, 0.5]);
    }

    #[test]
    fn audio_past_full_scale_is_scaled_down() {
        let out = prepare(&[2.0, -1.0, 0.5], 1, SAMPLE_RATE);
        assert_eq!(out, vec![1.0, -0.5, 0.25]);
    }

    #[test]
    fn resampling_keeps_length_and_speech_band_tones() {
        let input = tone(440.0, 48_000, 1.0);
        let out = resample(&input, 48_000, 16_000);
        assert_eq!(out.len(), 16_000);
        // Away from the edges the tone keeps its level
        let middle = &out[1_000..15_000];
        assert!((rms(middle) - 0.5 / 2f32.sqrt()).abs() < 0.01, "{}", rms(middle));
    }

    #[test]
    fn resampling_down_removes_what_the_new_rate_cannot_hold() {
        // 11 kHz is above 16 kHz audio's 8 kHz limit: it must not fold back as a false tone
        let out = resample(&tone(11_000.0, 48_000, 0.5), 48_000, 16_000);
        assert!(rms(&out[500..7_500]) < 0.01, "{}", rms(&out[500..7_500]));
    }

    #[test]
    fn the_fixture_recordings_decode_at_their_real_length() {
        let fixtures = crate::speech::parity::fixtures();
        // The monologue: 16 kHz mono AAC, about 24.7 s
        let speech = read_file(&fixtures.join("garden-club-monologue.m4a")).unwrap();
        assert!((speech.len() as f32 / 16_000.0 - 24.7).abs() < 0.3, "{}", speech.len());
        // HE-AAC: the container claims 48 kHz, the decoded core is 24 kHz; 5.1 s either way
        let he = read_file(&fixtures.join("pond-chime-he-aac.m4a")).unwrap();
        assert!((he.len() as f32 / 16_000.0 - 5.1).abs() < 0.3, "{}", he.len());
    }
}
