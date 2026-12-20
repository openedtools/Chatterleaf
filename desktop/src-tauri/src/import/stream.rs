//! An audio file read a little at a time, as the engines want it (mono, 16 kHz), so an import of
//! any length holds only a few seconds of sound in memory. The reader built in (M4A/AAC, WAV,
//! MP3, FLAC) is tried first; any other kind is converted by FFmpeg, piped a block at a time.
//! FFmpeg runs as a child that a stop kills at once.

use std::io::Read;
use std::path::Path;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, Context, Result};
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as DecodeError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

use crate::recording::resample::Resampler;
use crate::speech::audio::SAMPLE_RATE;

/// FFmpeg converting a file, shared so a stop can kill it
pub type ChildSlot = Arc<Mutex<Option<Child>>>;

/// Bytes read from FFmpeg at a time (a quarter of a second of 16 kHz floats)
const PIPE_BYTES: usize = SAMPLE_RATE as usize;

struct Native {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    /// The rate the decoder gives, and the resampler from it
    resampler: Option<(u32, Resampler)>,
    interleaved: Vec<f32>,
    mono: Vec<f32>,
}

struct Piped {
    stdout: ChildStdout,
    child: ChildSlot,
    bytes: Vec<u8>,
    /// Bytes of a sample cut across two reads
    carry: Vec<u8>,
}

enum Inner {
    Native(Box<Native>),
    Piped(Piped),
}

pub struct Stream {
    inner: Inner,
    /// The file's length, when the container says
    pub total_seconds: Option<f64>,
    /// Samples given so far
    pub given: u64,
}

impl Stream {
    /// Opens the file, with FFmpeg (killable through `child`) for kinds the reader does not know
    pub fn open(path: &Path, ffmpeg: Option<&Path>, child: &ChildSlot) -> Result<Stream> {
        let total_seconds = crate::recording::join::media_seconds(path);
        let inner = match Native::open(path) {
            Ok(native) => Inner::Native(Box::new(native)),
            Err(first) => {
                let Some(ffmpeg) = ffmpeg else {
                    return Err(first.context("read the audio (FFmpeg is not installed to convert it)"));
                };
                Inner::Piped(Piped::open(path, ffmpeg, child)?)
            }
        };
        Ok(Stream {
            inner,
            total_seconds,
            given: 0,
        })
    }

    /// The next stretch of samples in `out` (emptied first). False at the end of the file.
    pub fn next(&mut self, out: &mut Vec<f32>) -> Result<bool> {
        out.clear();
        let more = match &mut self.inner {
            Inner::Native(n) => n.next(out)?,
            Inner::Piped(p) => p.next(out)?,
        };
        self.given += out.len() as u64;
        Ok(more || !out.is_empty())
    }
}

impl Native {
    fn open(path: &Path) -> Result<Native> {
        let file = std::fs::File::open(path).context("open the audio")?;
        let source = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
            hint.with_extension(ext);
        }
        let format = symphonia::default::get_probe()
            .probe(&hint, source, FormatOptions::default(), MetadataOptions::default())
            .context("not an audio file this app can read")?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or_else(|| anyhow!("the file has no audio"))?;
        let id = track.id;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or_else(|| anyhow!("the audio's format is unknown"))?;
        let decoder = symphonia::default::get_codecs()
            .make_audio_decoder(params, &AudioDecoderOptions::default())
            .context("no decoder for this audio")?;
        Ok(Native {
            format,
            decoder,
            track: id,
            resampler: None,
            interleaved: Vec::new(),
            mono: Vec::new(),
        })
    }

    /// Decodes packets until some sound comes out, or the file ends
    fn next(&mut self, out: &mut Vec<f32>) -> Result<bool> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(false),
                Err(DecodeError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(false),
                Err(e) => return Err(anyhow!(e).context("reading the audio failed")),
            };
            if packet.track_id != self.track {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(decoded) => decoded,
                // A damaged packet: skipped, as players do
                Err(DecodeError::DecodeError(_)) => continue,
                Err(e) => return Err(anyhow!(e).context("decoding the audio failed")),
            };
            let rate = decoded.spec().rate();
            let channels = decoded.spec().channels().count().max(1);
            self.interleaved.resize(decoded.samples_interleaved(), 0.0);
            decoded.copy_to_slice_interleaved(&mut self.interleaved);
            self.mono.clear();
            self.mono.extend(self.interleaved.chunks(channels).map(|frame| {
                let sum: f32 = frame.iter().map(|s| if s.is_finite() { *s } else { 0.0 }).sum();
                (sum / frame.len() as f32).clamp(-1.0, 1.0)
            }));
            // HE-AAC can change its rate after the first packet: a new resampler then
            if self.resampler.as_ref().is_none_or(|(r, _)| *r != rate) {
                self.resampler = Some((rate, Resampler::new(rate.max(1), SAMPLE_RATE)));
            }
            if let Some((_, r)) = self.resampler.as_mut() {
                r.push_into(&self.mono, out);
            }
            if !out.is_empty() {
                return Ok(true);
            }
        }
    }
}

impl Piped {
    fn open(path: &Path, ffmpeg: &Path, slot: &ChildSlot) -> Result<Piped> {
        let mut cmd = Command::new(ffmpeg);
        cmd.args(["-nostdin", "-hide_banner", "-v", "error", "-i"])
            .arg(path)
            .args(["-vn", "-ac", "1", "-ar", "16000", "-f", "f32le", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let mut child = cmd.spawn().context("run FFmpeg")?;
        let stdout = child.stdout.take().ok_or_else(|| anyhow!("FFmpeg gave no output"))?;
        *slot.lock().unwrap_or_else(|p| p.into_inner()) = Some(child);
        Ok(Piped {
            stdout,
            child: slot.clone(),
            bytes: vec![0; PIPE_BYTES],
            carry: Vec::new(),
        })
    }

    fn next(&mut self, out: &mut Vec<f32>) -> Result<bool> {
        let n = match self.stdout.read(&mut self.bytes) {
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => return Ok(true),
            Err(e) => return Err(anyhow!(e).context("FFmpeg stopped")),
        };
        if n == 0 {
            let status = self.child.lock().unwrap_or_else(|p| p.into_inner()).take().map(|mut c| c.wait());
            return match status {
                Some(Ok(s)) if s.success() => Ok(false),
                // Killed by a stop, or FFmpeg could not read the file
                _ => Err(anyhow!("FFmpeg could not read the file")),
            };
        }
        self.carry.extend_from_slice(&self.bytes[..n]);
        let whole = self.carry.len() / 4 * 4;
        out.extend(
            self.carry[..whole]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .map(|s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 }),
        );
        self.carry.drain(..whole);
        Ok(true)
    }
}

impl Drop for Piped {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.lock().unwrap_or_else(|p| p.into_inner()).take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// Kills FFmpeg if it is converting (a stop)
pub fn kill(slot: &ChildSlot) {
    if let Some(c) = slot.lock().unwrap_or_else(|p| p.into_inner()).as_mut() {
        let _ = c.kill();
    }
}
