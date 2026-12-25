//! Speech transcribed from the audio already saved on disk rather than from memory: when the
//! transcription falls far behind during a recording (its queue is held on disk instead of in
//! memory), and at recovery, for whatever a crash or a forced quit left untranscribed. Either
//! app's pieces are read a block at a time, cut at pauses as a recording cuts them, and each
//! line handed back with its time in the recording.
//!
//! How far the transcription got is kept in the meeting folder (`.transcribed`: the end, in
//! seconds, of the last piece it finished), so recovery starts where it stopped.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::Result;

use super::checkpoint::{self, CHECKPOINT_DIR};
use super::mixer::MIX_RATE;
use super::resample::Resampler;
use super::segmenter::{AudioPiece, PauseSegmenter};
use crate::speech::audio::SAMPLE_RATE;
use crate::speech::{Engine, Transcript};

/// How far the transcription got, in the meeting folder
pub const PROGRESS_FILE: &str = ".transcribed";
/// Audio read at a time (half a second at the mix rate)
const BLOCK: usize = MIX_RATE as usize / 2;

/// Notes that everything up to `end` seconds is transcribed
pub fn mark_progress(folder: &Path, end: f64) -> Result<()> {
    super::files::write_atomic(&folder.join(PROGRESS_FILE), format!("{end:.3}").as_bytes())
}

/// How far the transcription got (0 when it never said)
pub fn progress(folder: &Path) -> f64 {
    std::fs::read_to_string(folder.join(PROGRESS_FILE))
        .ok()
        .and_then(|t| t.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 0.0)
        .unwrap_or(0.0)
}

/// A line found in saved audio: start and end in the recording, and the words
#[derive(Debug, Clone, PartialEq)]
pub struct Heard {
    pub start: f64,
    pub end: f64,
    pub text: String,
}

/// Transcribes a piece, trying once more if the engine fails
pub fn transcribe_piece(engine: &mut dyn Engine, samples: &[f32], language: Option<&str>) -> Result<String> {
    Ok(hear_piece(engine, samples, language)?.text)
}

/// A faint voice made louder for the speech model, never beyond clipping. The recording itself is
/// kept as it was heard. The iPhone does the same.
fn lifted(samples: &[f32]) -> std::borrow::Cow<'_, [f32]> {
    let peak = samples.iter().fold(0.0f32, |most, s| most.max(s.abs()));
    if peak <= 0.0005 || peak >= 0.3 {
        return samples.into();
    }
    let gain = (0.3 / peak).min(20.0);
    samples.iter().map(|s| s * gain).collect::<Vec<_>>().into()
}

/// The same, with all the engine said about it; the text is trimmed
pub fn hear_piece(engine: &mut dyn Engine, samples: &[f32], language: Option<&str>) -> Result<Transcript> {
    let trimmed = |t: Transcript| Transcript {
        text: t.text.trim().to_string(),
        ..t
    };
    let samples = &lifted(samples)[..];
    match engine.transcribe(samples, language) {
        Ok(t) => Ok(trimmed(t)),
        Err(first) => {
            eprintln!("recording: a piece failed to transcribe, trying again: {first:#}");
            Ok(trimmed(engine.transcribe(samples, language)?))
        }
    }
}

/// What a pass over saved audio did
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outcome {
    /// Pieces of speech gone through
    pub pieces: usize,
    /// Stretches that could not be transcribed, twice tried
    pub failed: Vec<(f64, f64)>,
}

/// Cuts 16 kHz audio at pauses and transcribes each piece
struct Cutter<'a, F: FnMut(Heard)> {
    failed: Vec<(f64, f64)>,
    segmenter: PauseSegmenter,
    /// Where the cutter's own time 0 is in the recording
    offset: f64,
    engine: &'a mut dyn Engine,
    language: Option<&'a str>,
    heard: F,
    pieces: usize,
}

impl<F: FnMut(Heard)> Cutter<'_, F> {
    fn push(&mut self, low: &[f32]) {
        let pieces = self.segmenter.push(low);
        self.transcribe(pieces);
    }

    fn finish(mut self) -> Outcome {
        let rest = self.segmenter.flush();
        self.transcribe(rest);
        Outcome {
            pieces: self.pieces,
            failed: self.failed,
        }
    }

    fn transcribe(&mut self, pieces: impl IntoIterator<Item = AudioPiece>) {
        for piece in pieces {
            self.pieces += 1;
            match transcribe_piece(self.engine, &piece.samples, self.language) {
                Ok(text) => {
                    if !text.is_empty() {
                        (self.heard)(Heard {
                            start: self.offset + piece.start,
                            end: self.offset + piece.end(),
                            text,
                        });
                    }
                }
                // Logged without its words and noted; the rest go on
                Err(e) => {
                    eprintln!(
                        "recording: saved audio at {:.1} s was not transcribed: {e:#}",
                        self.offset + piece.start
                    );
                    self.failed.push((self.offset + piece.start, self.offset + piece.end()));
                }
            }
        }
    }
}

/// Transcribes `[from, to)` seconds of the recording (to the end when `to` is None) from the
/// pieces in `folder/.checkpoints`, this app's or the earlier app's, or, once they are joined,
/// from the joined `audio` file (read whole).
pub fn transcribe(
    folder: &Path,
    from: f64,
    to: Option<f64>,
    audio: Option<&Path>,
    engine: &mut dyn Engine,
    language: Option<&str>,
    heard: impl FnMut(Heard),
) -> Result<Outcome> {
    let dir = folder.join(CHECKPOINT_DIR);
    let ours = checkpoint::our_chunks(&dir);
    let from = from.max(0.0);
    let mut cut = Cutter {
        segmenter: PauseSegmenter::default(),
        offset: from,
        engine,
        language,
        heard,
        pieces: 0,
        failed: Vec::new(),
    };
    let old = checkpoint::old_chunks(&dir);
    if !ours.is_empty() {
        read_ours(&ours, from, to, &mut cut)?;
    } else if !old.is_empty() {
        read_earlier_apps(&old, from, to, &mut cut)?;
    } else if let Some(audio) = audio {
        let all = crate::speech::audio::read_file(audio)?;
        let rate = SAMPLE_RATE as f64;
        let a = ((from * rate) as usize).min(all.len());
        let b = to.map_or(all.len(), |t| ((t * rate) as usize).min(all.len()));
        cut.push(&all[a..b.max(a)]);
    }
    Ok(cut.finish())
}

/// Transcribes only these stretches (start and end, in seconds) of a joined `audio` file, read
/// once; the ones that failed again are given back
pub fn transcribe_stretches(
    audio: &Path,
    stretches: &[(f64, f64)],
    engine: &mut dyn Engine,
    language: Option<&str>,
    mut heard: impl FnMut(Heard),
) -> Result<Vec<(f64, f64)>> {
    let all = crate::speech::audio::read_file(audio)?;
    let at = |seconds: f64| ((seconds.max(0.0) * SAMPLE_RATE as f64) as usize).min(all.len());
    let mut failed = Vec::new();
    for &(from, to) in stretches {
        let mut cut = Cutter {
            segmenter: PauseSegmenter::default(),
            offset: from,
            engine: &mut *engine,
            language,
            heard: &mut heard,
            pieces: 0,
            failed: Vec::new(),
        };
        cut.push(&all[at(from)..at(to).max(at(from))]);
        failed.extend(cut.finish().failed);
    }
    Ok(failed)
}

fn read_ours<F: FnMut(Heard)>(pieces: &[PathBuf], from: f64, to: Option<f64>, cut: &mut Cutter<'_, F>) -> Result<()> {
    let first = (from * MIX_RATE as f64).round() as u64;
    let last = to.map(|t| (t * MIX_RATE as f64).round() as u64);
    let mut to16 = Resampler::new(MIX_RATE, SAMPLE_RATE);
    let mut bytes = vec![0u8; BLOCK * 2];
    let mut block = Vec::with_capacity(BLOCK);
    let mut low = Vec::new();
    let mut at = 0u64;
    for piece in pieces {
        let n = checkpoint::wav_samples(piece);
        let (lo, hi) = (at, at + n);
        at = hi;
        let start = first.max(lo);
        let end = last.map_or(hi, |l| l.min(hi));
        if start >= end {
            continue;
        }
        let mut file = File::open(piece)?;
        file.seek(SeekFrom::Start(44 + (start - lo) * 2))?;
        let mut left = end - start;
        while left > 0 {
            let want = (left as usize).min(BLOCK);
            let got = read_full(&mut file, &mut bytes[..want * 2])? / 2;
            if got == 0 {
                break;
            }
            block.clear();
            block.extend(
                bytes[..got * 2]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| i16::from_le_bytes(*b) as f32 / 32768.0),
            );
            low.clear();
            to16.push_into(&block, &mut low);
            cut.push(&low);
            left -= got as u64;
        }
    }
    Ok(())
}

fn read_full(file: &mut File, buf: &mut [u8]) -> Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        let n = file.read(&mut buf[filled..])?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    Ok(filled)
}

/// The earlier app's AAC pieces, each read whole (30 s at most) and trimmed to the stretch
fn read_earlier_apps<F: FnMut(Heard)>(pieces: &[PathBuf], from: f64, to: Option<f64>, cut: &mut Cutter<'_, F>) -> Result<()> {
    let rate = SAMPLE_RATE as f64;
    let mut at = 0.0;
    for piece in pieces {
        let audio = match crate::speech::audio::read_file(piece) {
            Ok(a) => a,
            // A piece cut off by a crash may not open; its time is unknown, so the rest would be
            // misplaced: stop here
            Err(e) => {
                eprintln!("recording: an earlier app's piece could not be read: {e:#}");
                break;
            }
        };
        let (lo, hi) = (at, at + audio.len() as f64 / rate);
        at = hi;
        let start = from.max(lo);
        let end = to.map_or(hi, |t| t.min(hi));
        if start >= end {
            continue;
        }
        let a = ((start - lo) * rate) as usize;
        let b = (((end - lo) * rate) as usize).min(audio.len());
        cut.push(&audio[a..b]);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::checkpoint::CheckpointWriter;
    use crate::recording::queue::tests::Counting;
    use crate::recording::segmenter::tests::{hum, voice};

    /// Speech and pauses written as a recording writes them, at 48 kHz
    fn saved(folder: &Path, parts: &[(f64, bool)]) {
        let mut w = CheckpointWriter::create(&folder.join(CHECKPOINT_DIR), MIX_RATE).unwrap();
        let mut up = Resampler::new(SAMPLE_RATE, MIX_RATE);
        for (secs, speaking) in parts {
            let audio = if *speaking { voice(*secs, 0.3) } else { hum(*secs, 0.001) };
            w.push(&up.push(&audio)).unwrap();
        }
        w.push(&up.push(&[0.0; 64])).unwrap();
        w.finish().unwrap();
    }

    #[test]
    fn a_faint_voice_is_made_louder_and_a_loud_one_left_alone() {
        assert!((lifted(&[0.03, -0.015])[0] - 0.3).abs() < 0.001);
        assert!((lifted(&[0.002])[0] - 0.04).abs() < 0.001, "never more than twenty times");
        assert_eq!(&lifted(&[0.5, -0.2])[..], &[0.5, -0.2]);
        assert_eq!(&lifted(&[0.0001])[..], &[0.0001], "silence stays silence");
    }

    #[test]
    fn saved_audio_after_a_point_becomes_lines_at_their_times() {
        let dir = tempfile::tempdir().unwrap();
        saved(
            dir.path(),
            &[(0.5, false), (3.0, true), (1.0, false), (40.0, false), (4.0, true), (1.0, false)],
        );
        let mut engine = Counting {
            delay: std::time::Duration::ZERO,
        };
        let mut lines = Vec::new();
        transcribe(dir.path(), 10.0, None, None, &mut engine, None, |h| lines.push(h)).unwrap();
        // Only the speech after 10 s, at its place in the recording
        // (a piece takes in the quiet before its words, as a live recording's does)
        assert!(!lines.is_empty(), "{lines:?}");
        assert!(lines[0].start >= 10.0 && lines[0].start <= 45.5, "{lines:?}");
        assert!(lines.iter().all(|l| l.end > 45.5 && l.end <= 50.0), "{lines:?}");
        let mut all = Vec::new();
        transcribe(dir.path(), 0.0, Some(20.0), None, &mut engine, None, |h| all.push(h)).unwrap();
        assert_eq!(all.len(), 1, "{all:?}");
        assert!(all[0].start <= 0.5 && all[0].end > 3.0 && all[0].end < 4.5, "{all:?}");
    }

    #[test]
    fn a_worker_far_behind_keeps_the_rest_on_disk_and_still_hears_every_word_in_order() {
        use crate::recording::queue::{QueuedPiece, Transcriber, WorkerEvent};
        use std::sync::{Arc, Mutex};
        let dir = tempfile::tempdir().unwrap();
        let parts = [
            (0.5, false),
            (3.0, true),
            (1.0, false),
            (3.0, true),
            (1.0, false),
            (3.0, true),
            (1.0, false),
            (3.0, true),
            (1.0, false),
        ];
        saved(dir.path(), &parts);
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let t = Transcriber::start(
            Box::new(|| {
                Ok(Box::new(Counting {
                    delay: std::time::Duration::from_millis(300),
                }) as Box<dyn Engine>)
            }),
            None,
            Some(dir.path().to_path_buf()),
            move |e| seen.lock().unwrap().push(e),
        )
        .with_limit(1.0);
        let mut behind = 0;
        for start in [0.5, 4.5, 8.5, 12.5] {
            let piece = QueuedPiece {
                piece: AudioPiece {
                    start,
                    samples: voice(3.0, 0.3),
                },
                side: None,
            };
            if t.send(piece) {
                behind += 1;
            }
        }
        assert_eq!(behind, 1, "the person is told once");
        t.finish();
        let starts: Vec<f64> = events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                WorkerEvent::Line { start, .. } => Some(*start),
                _ => None,
            })
            .collect();
        assert_eq!(starts.len(), 4, "{starts:?}");
        assert!(starts.windows(2).all(|w| w[0] < w[1]), "in order: {starts:?}");
        // Each line holds its words: it starts before them, after the line before ended
        for (got, words) in starts.iter().zip([0.5, 4.5, 8.5, 12.5]) {
            assert!(*got <= words + 0.1 && *got > words - 4.0, "{starts:?}");
        }
        assert!(progress(dir.path()) > 15.0, "{}", progress(dir.path()));
    }

    #[test]
    fn progress_is_kept_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(progress(dir.path()), 0.0);
        mark_progress(dir.path(), 12.25).unwrap();
        assert_eq!(progress(dir.path()), 12.25);
    }
}
