//! The sound features the speaker model was trained on: Kaldi's log-mel filter bank, 80 bands,
//! a 25 ms window every 10 ms, at 16 kHz.
//!
//! The model only recognises a voice when its features are made exactly as in training, so every
//! setting is Kaldi's (and torchaudio's `compliance.kaldi.fbank`): samples on the 16-bit scale, only
//! whole frames, each frame's average taken away, pre-emphasis 0.97, a Hamming window, a 512-point
//! transform of the zero-padded frame, the power at each frequency, triangular bands evenly spaced
//! on Kaldi's mel scale from 20 Hz to 8 kHz (using the bins below 8 kHz), and the natural log with
//! the smallest float as the floor. No dither, no energy.

use std::sync::Arc;

use realfft::num_complex::Complex32;
use realfft::{RealFftPlanner, RealToComplex};

pub const RATE: usize = 16_000;
pub const BANDS: usize = 80;
/// 25 ms
const WINDOW: usize = 400;
/// 10 ms
const HOP: usize = 160;
const FFT: usize = 512;
const LOWEST_HZ: f64 = 20.0;

/// Whole frames in this many samples
pub fn frames(samples: usize) -> usize {
    if samples < WINDOW {
        0
    } else {
        (samples - WINDOW) / HOP + 1
    }
}

fn kaldi_mel(hz: f64) -> f64 {
    1127.0 * (hz / 700.0).ln_1p()
}

/// One band: the first frequency bin it covers and the weight of each bin from there
struct Band {
    from: usize,
    weights: Vec<f32>,
}

pub struct FilterBank {
    hamming: [f32; WINDOW],
    bands: Vec<Band>,
    fft: Arc<dyn RealToComplex<f32>>,
}

impl Default for FilterBank {
    fn default() -> Self {
        Self::new()
    }
}

impl FilterBank {
    pub fn new() -> Self {
        let mut hamming = [0f32; WINDOW];
        for (i, w) in hamming.iter_mut().enumerate() {
            let phase = 2.0 * std::f64::consts::PI * i as f64 / (WINDOW - 1) as f64;
            *w = (0.54 - 0.46 * phase.cos()) as f32;
        }
        let lowest = kaldi_mel(LOWEST_HZ);
        let highest = kaldi_mel(RATE as f64 / 2.0);
        let spacing = (highest - lowest) / (BANDS + 1) as f64;
        let bin_hz = RATE as f64 / FFT as f64;
        let bands = (0..BANDS)
            .map(|b| {
                let left = lowest + spacing * b as f64;
                let (centre, right) = (left + spacing, left + 2.0 * spacing);
                let mut band = Band {
                    from: 0,
                    weights: Vec::new(),
                };
                // Bins strictly inside the triangle; Kaldi leaves out the bin at 8 kHz
                for bin in 0..FFT / 2 {
                    let m = kaldi_mel(bin as f64 * bin_hz);
                    if m <= left || m >= right {
                        continue;
                    }
                    if band.weights.is_empty() {
                        band.from = bin;
                    }
                    let rising = m <= centre;
                    let w = if rising {
                        (m - left) / (centre - left)
                    } else {
                        (right - m) / (right - centre)
                    };
                    band.weights.push(w as f32);
                }
                band
            })
            .collect();
        Self {
            hamming,
            bands,
            fft: RealFftPlanner::<f32>::new().plan_fft_forward(FFT),
        }
    }

    /// Features of 16 kHz mono audio in -1..1: one row of 80 per frame, row after row
    pub fn features(&self, audio: &[f32]) -> Vec<f32> {
        let count = frames(audio.len());
        let mut out = Vec::with_capacity(count * BANDS);
        let mut frame = [0f32; WINDOW];
        let mut padded = vec![0f32; FFT];
        let mut spectrum = vec![Complex32::new(0.0, 0.0); FFT / 2 + 1];
        let mut scratch = self.fft.make_scratch_vec();
        for f in 0..count {
            let samples = &audio[f * HOP..f * HOP + WINDOW];
            let mut sum = 0f32;
            for (slot, s) in frame.iter_mut().zip(samples) {
                *slot = s * 32768.0;
                sum += *slot;
            }
            let mean = sum / WINDOW as f32;
            frame.iter_mut().for_each(|s| *s -= mean);
            // Pre-emphasis from the end backwards, so each sample uses its neighbour's old value;
            // the first sample is emphasised against itself, as Kaldi does
            for i in (1..WINDOW).rev() {
                frame[i] -= 0.97 * frame[i - 1];
            }
            let first = frame[0];
            frame[0] -= 0.97 * first;
            for ((p, s), w) in padded.iter_mut().zip(&frame).zip(&self.hamming) {
                *p = s * w;
            }
            padded[WINDOW..].iter_mut().for_each(|p| *p = 0.0);
            if self.fft.process_with_scratch(&mut padded, &mut spectrum, &mut scratch).is_err() {
                // Cannot happen with these fixed sizes; a silent frame keeps the rows in step
                spectrum.iter_mut().for_each(|c| *c = Complex32::new(0.0, 0.0));
            }
            for band in &self.bands {
                let mut energy = 0f32;
                for (w, c) in band.weights.iter().zip(&spectrum[band.from..]) {
                    energy += w * c.norm_sqr();
                }
                out.push(energy.max(f32::EPSILON).ln());
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_frames_count() {
        assert_eq!(frames(0), 0);
        assert_eq!(frames(399), 0);
        assert_eq!(frames(400), 1);
        assert_eq!(frames(559), 1);
        assert_eq!(frames(560), 2);
        assert_eq!(frames(RATE), 98);
    }

    #[test]
    fn silence_sits_at_the_floor() {
        let f = FilterBank::new().features(&[0.0; 2000]);
        assert_eq!(f.len(), frames(2000) * BANDS);
        assert!(f.iter().all(|v| (v - f32::EPSILON.ln()).abs() < 1e-6));
    }

    #[test]
    fn a_tone_lights_the_band_its_pitch_falls_in() {
        let tone: Vec<f32> = (0..RATE / 2)
            .map(|i| 0.3 * (2.0 * std::f32::consts::PI * 1500.0 * i as f32 / RATE as f32).sin())
            .collect();
        let f = FilterBank::new().features(&tone);
        let row = &f[20 * BANDS..21 * BANDS];
        let loudest = (0..BANDS).max_by(|&a, &b| row[a].total_cmp(&row[b])).unwrap();
        let spacing = (kaldi_mel(8000.0) - kaldi_mel(LOWEST_HZ)) / (BANDS + 1) as f64;
        let expected = (kaldi_mel(1500.0) - kaldi_mel(LOWEST_HZ)) / spacing - 1.0;
        assert!(
            (loudest as f64 - expected).abs() <= 1.0,
            "band {loudest}, about {expected:.1} expected"
        );
    }

    #[test]
    fn every_band_covers_some_bins() {
        let bank = FilterBank::new();
        assert_eq!(bank.bands.len(), BANDS);
        assert!(bank
            .bands
            .iter()
            .all(|b| !b.weights.is_empty() && b.from + b.weights.len() <= FFT / 2));
    }
}
