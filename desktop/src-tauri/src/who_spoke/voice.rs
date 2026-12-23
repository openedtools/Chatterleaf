//! The speaker model (WeSpeaker ResNet34, ONNX): a stretch of speech in, a voiceprint out. A
//! voiceprint is 256 numbers of unit length; two stretches of one person point the same way.

use std::path::Path;

use anyhow::{anyhow, Context, Result};
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;

use super::fbank::{frames, FilterBank, BANDS, RATE};

/// Shorter speech than this says too little about a voice
pub const SHORTEST_SECS: f64 = 0.4;

/// Unit length (left as it is when all zeros)
pub fn unit(mut v: Vec<f32>) -> Vec<f32> {
    let size = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if size > 0.0 {
        v.iter_mut().for_each(|x| *x /= size);
    }
    v
}

pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// A damaged or hostile file can hold NaN, infinity or wild values: they become silence or are
/// held to -1..1, so they never turn into NaN features
fn tame(audio: &[f32]) -> std::borrow::Cow<'_, [f32]> {
    if audio.iter().all(|s| s.is_finite() && s.abs() <= 1.0) {
        std::borrow::Cow::Borrowed(audio)
    } else {
        std::borrow::Cow::Owned(audio.iter().map(|s| if s.is_finite() { s.clamp(-1.0, 1.0) } else { 0.0 }).collect())
    }
}

pub struct VoiceModel {
    session: Session,
    bank: FilterBank,
    input: String,
    output: String,
}

/// The threads one voice model may use: half the cores, at least one
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get()).div_ceil(2).max(1)
}

impl VoiceModel {
    /// Loads the model file. The caller has checked it against its pinned SHA-256.
    pub fn load(file: &Path) -> Result<Self> {
        let environment = crate::speech::parakeet::environment()?;
        let mut builder = Session::builder(&environment)
            .map_err(|e| anyhow!("{e}"))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| anyhow!("{e}"))?
            // Half the cores at most, so a recording or the window is never starved
            .with_intra_threads(threads())
            .map_err(|e| anyhow!("{e}"))?;
        let session = builder
            .commit_from_file(file)
            .map_err(|e| anyhow!("{e}"))
            .context("the speaker model could not be loaded")?;
        let input = session
            .inputs()
            .first()
            .map(|i| i.name().to_string())
            .ok_or_else(|| anyhow!("the speaker model has no input"))?;
        let output = session
            .outputs()
            .first()
            .map(|o| o.name().to_string())
            .ok_or_else(|| anyhow!("the speaker model has no output"))?;
        Ok(Self {
            session,
            bank: FilterBank::new(),
            input,
            output,
        })
    }

    /// The voiceprint of 16 kHz mono audio, or None when it is too short or the model's answer is
    /// not usable
    pub fn voiceprint(&mut self, audio: &[f32]) -> Result<Option<Vec<f32>>> {
        let audio = tame(audio);
        let count = frames(audio.len());
        if count == 0 || (audio.len() as f64) < SHORTEST_SECS * RATE as f64 {
            return Ok(None);
        }
        let mut features = self.bank.features(&audio);
        // Each band's average over the stretch is taken away (this also takes away loudness)
        for band in 0..BANDS {
            let mean = (0..count).map(|t| features[t * BANDS + band]).sum::<f32>() / count as f32;
            for t in 0..count {
                features[t * BANDS + band] -= mean;
            }
        }
        let input = Tensor::from_array(([1usize, count, BANDS], features))?;
        let out = self.session.run(ort::inputs![self.input.as_str() => input])?;
        let (_, values) = out[self.output.as_str()].try_extract_tensor::<f32>()?;
        if values.is_empty() || values.iter().any(|v| !v.is_finite()) {
            return Ok(None);
        }
        Ok(Some(unit(values.to_vec())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_audio_is_used_as_it_is_and_damaged_audio_is_tamed() {
        assert!(matches!(tame(&[0.0, 1.0, -0.5]), std::borrow::Cow::Borrowed(_)));
        let tamed = tame(&[f32::NAN, f32::INFINITY, 3.0, -7.0, 0.25]);
        assert_eq!(tamed.as_ref(), &[0.0, 0.0, 1.0, -1.0, 0.25]);
    }

    #[test]
    fn unit_length_and_dot() {
        let v = unit(vec![3.0, 4.0]);
        assert!((v[0] - 0.6).abs() < 1e-6 && (v[1] - 0.8).abs() < 1e-6);
        assert_eq!(unit(vec![0.0, 0.0]), vec![0.0, 0.0]);
        assert!((dot(&v, &v) - 1.0).abs() < 1e-6);
    }
}
