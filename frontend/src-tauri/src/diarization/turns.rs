//! Who is speaking at every moment of a recording, heard by a second small model (plan Phase Z).
//!
//! NVIDIA's Nemotron-3-Diarization (OpenMDW 1.1) reads the recording in long steps and keeps a
//! small memory of each voice, so the same person keeps the same number from start to end. It
//! gives, for every 10 ms, how likely each of up to eight people is to be speaking.
//!
//! The step-by-step memory follows NVIDIA NeMo (Apache-2.0) through the Rust version in
//! `parakeet-rs` by Enes Altun (MIT); see THIRD_PARTY_NOTICES.md.

use anyhow::{anyhow, bail, Context, Result};
use ndarray::{concatenate, s, Array1, Array2, Array3, ArrayView2, Axis};
use ort::session::{builder::GraphOptimizationLevel, Session};
use ort::value::{Tensor, TensorRef};
use realfft::{RealFftPlanner, RealToComplex};
use std::path::Path;
use std::sync::Arc;

pub const MAX_VOICES: usize = 8;
/// Frames of activity per second of audio.
pub const FRAMES_PER_SEC: usize = 100;

const SAMPLE_RATE: usize = 16_000;
const FFT: usize = 512;
const WINDOW: usize = 400;
const HOP: usize = 160;
const MELS: usize = 128;
const EMB: usize = 512;
/// 10 ms frames in one of the model's own 80 ms frames
const SUB: usize = 8;

// NVIDIA's settings for a whole recording, in 80 ms frames
const CHUNK: usize = 340;
const AHEAD: usize = 40;
const QUEUE: usize = 40;
const QUEUE_MOVE: usize = 300;
const MEMORY: usize = 264;
const QUIET_PER_VOICE: usize = 1;

/// The model keeps its sound window and filters in 16-bit numbers; ours must be rounded the same way.
fn bf16(x: f32) -> f32 {
    let bits = x.to_bits();
    f32::from_bits((bits + 0x7FFF + ((bits >> 16) & 1)) & 0xFFFF_0000)
}

/// Log-mel features, worked out for any stretch of the recording (so an hour needs little memory).
struct Features {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    /// For each mel band, its first frequency bin and its weights
    bands: Vec<(usize, Vec<f32>)>,
}

impl Features {
    fn new() -> Self {
        let mut window = vec![0.0; FFT];
        for i in 0..WINDOW {
            let angle = 2.0 * std::f64::consts::PI * i as f64 / (WINDOW - 1) as f64;
            window[(FFT - WINDOW) / 2 + i] = bf16((0.5 - 0.5 * angle.cos()) as f32);
        }
        Self { fft: RealFftPlanner::<f32>::new().plan_fft_forward(FFT), window, bands: mel_bands() }
    }

    fn frames_in(samples: usize) -> usize {
        samples / HOP + 1
    }

    /// Frames `from..to` of the whole recording.
    fn compute(&self, audio: &[f32], from: usize, to: usize) -> Result<Array2<f32>> {
        let emphasised = |i: isize| -> f32 {
            let at = |i: isize| if i < 0 { 0.0 } else { audio.get(i as usize).copied().filter(|v| v.is_finite()).map_or(0.0, |v| v.clamp(-1.0, 1.0)) };
            if i < 0 || i as usize >= audio.len() { 0.0 } else { at(i) - 0.97 * at(i - 1) }
        };
        let mut out = Array2::zeros((to - from, MELS));
        let (mut input, mut spectrum) = (self.fft.make_input_vec(), self.fft.make_output_vec());
        let mut scratch = self.fft.make_scratch_vec();
        for (row, frame) in (from..to).enumerate() {
            let start = (frame * HOP) as isize - (FFT / 2) as isize;
            for (i, v) in input.iter_mut().enumerate() {
                *v = if self.window[i] == 0.0 { 0.0 } else { emphasised(start + i as isize) * self.window[i] };
            }
            self.fft.process_with_scratch(&mut input, &mut spectrum, &mut scratch).map_err(|e| anyhow!("Sound analysis failed: {e}"))?;
            for (band, (first, weights)) in self.bands.iter().enumerate() {
                let power: f32 = weights.iter().zip(&spectrum[*first..]).map(|(w, c)| w * c.norm_sqr()).sum();
                out[[row, band]] = (power + 5.960_464_5e-8).ln();
            }
        }
        Ok(out)
    }
}

/// Slaney-style mel filters, as librosa makes them.
fn mel_bands() -> Vec<(usize, Vec<f32>)> {
    const LINEAR: f64 = 200.0 / 3.0;
    let step = 6.4f64.ln() / 27.0;
    let to_mel = |hz: f64| if hz < 1000.0 { hz / LINEAR } else { 15.0 + (hz / 1000.0).ln() / step };
    let to_hz = |mel: f64| if mel < 15.0 { mel * LINEAR } else { 1000.0 * (step * (mel - 15.0)).exp() };
    let top = to_mel(SAMPLE_RATE as f64 / 2.0);
    let edges: Vec<f64> = (0..MELS + 2).map(|i| to_hz(top * i as f64 / (MELS + 1) as f64)).collect();
    (0..MELS)
        .map(|m| {
            let weight = |bin: usize| {
                let hz = bin as f64 * SAMPLE_RATE as f64 / FFT as f64;
                let rise = (hz - edges[m]) / (edges[m + 1] - edges[m]);
                let fall = (edges[m + 2] - hz) / (edges[m + 2] - edges[m + 1]);
                let height = rise.min(fall).max(0.0) as f32;
                bf16(height * (2.0 / (edges[m + 2] - edges[m])) as f32)
            };
            let bins: Vec<usize> = (0..=FFT / 2).filter(|&b| weight(b) > 0.0).collect();
            match (bins.first(), bins.last()) {
                (Some(&a), Some(&b)) => (a, (a..=b).map(weight).collect()),
                _ => (0, Vec::new()),
            }
        })
        .collect()
}

/// What the model has heard so far: a short queue, and a memory of each voice's clearest moments.
struct Memory {
    kept: Array2<f32>,
    kept_voices: Option<Array2<f32>>,
    queue: Array2<f32>,
    quiet: Array1<f32>,
}

impl Memory {
    fn new(quiet: Array1<f32>) -> Self {
        Self { kept: Array2::zeros((0, EMB)), kept_voices: None, queue: Array2::zeros((0, EMB)), quiet }
    }

    /// Takes in one step: `sounds` are its frames, `voices` who was heard in the memory, the queue
    /// and the step together.
    fn take_in(&mut self, sounds: ArrayView2<f32>, voices: ArrayView2<f32>) {
        let (kept, queued, new) = (self.kept.nrows(), self.queue.nrows(), sounds.nrows());
        let queue_voices = voices.slice(s![kept..kept + queued + new, ..]);
        self.queue = join(self.queue.view(), sounds);
        if self.queue.nrows() <= QUEUE {
            return;
        }
        let moved = QUEUE_MOVE.max((new + queued).saturating_sub(QUEUE)).min(self.queue.nrows());
        let moved_voices = queue_voices.slice(s![..moved, ..]);
        let grown = join(self.kept.view(), self.queue.slice(s![..moved, ..]));
        self.queue = self.queue.slice(s![moved.., ..]).to_owned();
        if let Some(before) = &self.kept_voices {
            self.kept_voices = Some(join(before.view(), moved_voices));
        }
        self.kept = grown;
        if self.kept.nrows() > MEMORY {
            let all = match self.kept_voices.take() {
                Some(v) => v,
                None => join(voices.slice(s![..kept, ..]), moved_voices),
            };
            let (sounds, voices) = self.clearest(&all);
            self.kept = sounds;
            self.kept_voices = Some(voices);
        }
    }

    /// Keeps the moments that tell the voices apart best, sharing the room between them.
    fn clearest(&self, voices: &Array2<f32>) -> (Array2<f32>, Array2<f32>) {
        let n = voices.nrows();
        let room = MEMORY / MAX_VOICES - QUIET_PER_VOICE;
        let log = |p: f32| p.max(0.25).ln();
        let mut scores = Array2::from_shape_fn((n, MAX_VOICES), |(t, v)| {
            let others: f32 = (0..MAX_VOICES).map(|o| log(1.0 - voices[[t, o]])).sum();
            log(voices[[t, v]]) - log(1.0 - voices[[t, v]]) + others - 0.5f32.ln()
        });
        for v in 0..MAX_VOICES {
            let clear = (0..n).filter(|&t| scores[[t, v]] > 0.0).count();
            for t in 0..n {
                if voices[[t, v]] <= 0.5 || (scores[[t, v]] <= 0.0 && clear >= room / 2) {
                    scores[[t, v]] = f32::NEG_INFINITY;
                } else if t >= MEMORY {
                    scores[[t, v]] += 0.05; // newer moments are favoured a little
                }
            }
            for (share, lift) in [(0.75, 2.0), (1.5, 1.0)] {
                let mut order: Vec<usize> = (0..n).collect();
                order.sort_by(|&a, &b| scores[[b, v]].total_cmp(&scores[[a, v]]));
                for &t in order.iter().take((room as f32 * share) as usize) {
                    scores[[t, v]] -= lift * 0.5f32.ln(); // minus infinity stays as it is
                }
            }
        }
        // Voice by voice and in time order; every voice also gets its quiet frames, first in line
        let quiet = MAX_VOICES * QUIET_PER_VOICE;
        let mut order: Vec<(usize, usize)> = (0..MAX_VOICES).flat_map(|v| (0..n).map(move |t| (v, t))).filter(|&(v, t)| scores[[t, v]] > f32::NEG_INFINITY).collect();
        order.sort_by(|&(av, at), &(bv, bt)| scores[[bt, bv]].total_cmp(&scores[[at, av]]));
        order.truncate(MEMORY - quiet);
        order.extend((0..MAX_VOICES).flat_map(|v| (0..QUIET_PER_VOICE).map(move |q| (v, n + q))));
        order.sort_unstable();
        let mut sounds = Array2::zeros((MEMORY, EMB));
        let mut heard = Array2::zeros((MEMORY, MAX_VOICES));
        for row in 0..MEMORY {
            match order.get(row) {
                Some(&(_, t)) if t < n => {
                    sounds.row_mut(row).assign(&self.kept.row(t));
                    heard.row_mut(row).assign(&voices.row(t));
                }
                _ => sounds.row_mut(row).assign(&self.quiet),
            }
        }
        (sounds, heard)
    }
}

fn join(a: ArrayView2<f32>, b: ArrayView2<f32>) -> Array2<f32> {
    concatenate(Axis(0), &[a.view(), b.view()]).expect("both have the same width")
}

pub struct TurnFinder {
    session: Session,
    features: Features,
    quiet: Array1<f32>,
}

impl TurnFinder {
    pub fn load(model: &Path) -> Result<Self> {
        let session = Session::builder()?
            .with_optimization_level(GraphOptimizationLevel::Level3)?
            .commit_from_file(model)
            .with_context(|| format!("Failed to load the speaker turn model {}", model.display()))?;
        let quiet: Vec<f32> = session
            .metadata()?
            .custom("learnable_sil_emb")?
            .unwrap_or_default()
            .split(',')
            .filter_map(|v| v.trim().parse().ok())
            .collect();
        if quiet.len() != EMB {
            bail!("The speaker turn model is not the expected one");
        }
        Ok(Self { session, features: Features::new(), quiet: Array1::from_vec(quiet) })
    }

    /// How likely each voice is to be speaking, one row per 10 ms, for 16 kHz mono samples.
    /// `on_progress` is told the share done, from 0 to 1; an error from it stops the work.
    pub fn listen(&mut self, audio: &[f32], mut on_progress: impl FnMut(f32) -> Result<()>) -> Result<Array2<f32>> {
        let total = Features::frames_in(audio.len());
        let mut memory = Memory::new(self.quiet.clone());
        let mut heard = Array2::zeros((total, MAX_VOICES));
        let mut at = 0;
        while at < total {
            let end = (at + (CHUNK + AHEAD) * SUB).min(total);
            let len = end - at;
            let mut chunk = Array3::zeros((1, len.next_multiple_of(SUB), MELS));
            chunk.slice_mut(s![0, ..len, ..]).assign(&self.features.compute(audio, at, end)?);
            let kept = memory.kept.view().insert_axis(Axis(0));
            let queue = memory.queue.view().insert_axis(Axis(0));
            let length = |n: usize| Tensor::from_array(([1usize], vec![n as i64]));
            let out = self.session.run(ort::inputs![
                "chunk" => TensorRef::from_array_view(chunk.view())?,
                "chunk_lengths" => length(len)?,
                "spkcache" => TensorRef::from_array_view(kept)?,
                "spkcache_lengths" => length(memory.kept.nrows())?,
                "fifo" => TensorRef::from_array_view(queue)?,
                "fifo_lengths" => length(memory.queue.nrows())?,
            ])?;
            let read = |name: &str| -> Result<Array2<f32>> {
                let all = out.get(name).ok_or_else(|| anyhow!("The speaker turn model gave no {name}"))?.try_extract_array::<f32>()?;
                Ok(all.into_dimensionality::<ndarray::Ix3>()?.index_axis_move(Axis(0), 0).to_owned())
            };
            let (voices, fine, sounds) = (read("preds_diar")?, read("preds_hires")?, read("chunk_pre_encode_embs")?);
            let step = CHUNK.min(len.div_ceil(SUB));
            let before = memory.kept.nrows() + memory.queue.nrows();
            if voices.nrows() < before + step || fine.nrows() < (before + step) * SUB || sounds.nrows() < step {
                bail!("The speaker turn model gave an answer of the wrong size");
            }
            if fine.iter().any(|p| !p.is_finite()) {
                bail!("The speaker turn model gave an answer that cannot be read");
            }
            let rows = (step * SUB).min(total - at);
            heard.slice_mut(s![at..at + rows, ..]).assign(&fine.slice(s![before * SUB..before * SUB + rows, ..]));
            drop(out);
            memory.take_in(sounds.slice(s![..step, ..]), voices.view());
            at += CHUNK * SUB;
            on_progress(at.min(total) as f32 / total as f32)?;
        }
        Ok(heard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pure_tone_lands_in_its_own_band_and_silence_in_none() {
        let tone: Vec<f32> = (0..16_000).map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 16_000.0).sin() * 0.5).collect();
        let f = Features::new();
        let x = f.compute(&tone, 10, 12).unwrap();
        let loudest = (0..MELS).max_by(|&a, &b| x[[0, a]].total_cmp(&x[[0, b]])).unwrap();
        let (first, weights) = &f.bands[loudest];
        assert!((*first..first + weights.len()).contains(&32), "1000 Hz is bin 32");
        let silent = f.compute(&[0.0; 1600], 0, 3).unwrap();
        assert!(silent.iter().all(|v| (*v - 5.960_464_5e-8f32.ln()).abs() < 1e-3));
    }

    #[test]
    fn features_of_a_stretch_are_those_of_the_whole() {
        let audio: Vec<f32> = (0..8000).map(|i| ((i * i) as f32 * 0.001).sin() * 0.3).collect();
        let f = Features::new();
        let all = f.compute(&audio, 0, Features::frames_in(audio.len())).unwrap();
        assert_eq!(all.slice(s![17..29, ..]), f.compute(&audio, 17, 29).unwrap());
    }

    #[test]
    fn broken_samples_do_not_reach_the_model() {
        let x = Features::new().compute(&[f32::NAN, f32::INFINITY, 1e30, 0.1], 0, 1).unwrap();
        assert!(x.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn the_memory_stays_small_and_keeps_every_voice() {
        let mut m = Memory::new(Array1::from_elem(EMB, -1.0));
        for step in 0..6 {
            // Voice 0 talks nearly all the time; voice 1 only in the first step
            let before = m.kept.nrows() + m.queue.nrows();
            let sounds = Array2::from_elem((CHUNK, EMB), step as f32);
            let mut voices = Array2::zeros((before + CHUNK, MAX_VOICES));
            if let Some(v) = &m.kept_voices {
                voices.slice_mut(s![..v.nrows(), ..]).assign(v);
            }
            for t in 0..CHUNK {
                voices[[before + t, usize::from(step == 0 && t < 60)]] = 0.95;
            }
            m.take_in(sounds.view(), voices.view());
            assert!(m.kept.nrows() <= MEMORY && m.queue.nrows() <= QUEUE, "step {step}");
        }
        let voices = m.kept_voices.unwrap();
        assert!((0..MEMORY).filter(|&t| voices[[t, 1]] > 0.5).count() >= 20, "the one who spoke once is remembered");
        assert!((0..MEMORY).filter(|&t| m.kept[[t, 0]] == -1.0).count() >= MAX_VOICES, "quiet frames are kept too");
    }
}
