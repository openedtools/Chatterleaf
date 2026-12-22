//! Speech to text behind one interface (plan AE2). Two engines, both optional downloads:
//! Parakeet (the default, 25 European languages) and Whisper (about 100 languages).
//!
//! * `catalog`: the models, with their pinned files
//! * `store`: where models live and whether they are sound
//! * `download`: fetching a model with progress, resume and cancel
//! * `settings`: which engine and model transcribe
//! * `audio`: turning an audio file into what the engines read
//! * `ready`: keeping the chosen model loaded between recordings
//! * `service`: whether live recordings use this computer or Soniox
//! * `soniox`: the one cloud service that can transcribe a live recording
//! * `commands`: what the window can ask for

pub mod audio;
pub mod catalog;
pub mod commands;
pub mod download;
pub mod parakeet;
pub mod ready;
pub mod service;
pub mod settings;
pub mod soniox;
pub mod store;
pub mod whisper;

#[cfg(test)]
pub(crate) mod parity;

use anyhow::Result;
use serde::Serialize;

use catalog::{EngineKind, ModelSpec};
use store::ModelStore;

/// A stretch of a transcript with its times, in seconds from the start of the audio: a word for
/// Parakeet, a segment for Whisper.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Piece {
    pub start_s: f32,
    pub end_s: f32,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Transcript {
    pub text: String,
    pub pieces: Vec<Piece>,
    /// How sure the model was of these words, 0 to 1: the mean of the probabilities it gave them.
    /// None when nothing was heard or the engine does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    /// Who spoke most of it, as the engine numbers them; only an engine that tells voices apart
    /// says
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
}

/// The mean of the words' probabilities, or None without any
pub(crate) fn mean(probabilities: impl IntoIterator<Item = f32>) -> Option<f32> {
    let (sum, n) = probabilities.into_iter().filter(|p| p.is_finite()).fold((0.0, 0), |(s, n), p| (s + p, n + 1));
    (n > 0).then(|| (sum / n as f32).clamp(0.0, 1.0))
}

/// The longest piece an engine takes at once. Recording cuts at pauses well before this; longer
/// audio (an imported file) is cut into pieces by the caller. Parakeet's memory grows with the
/// piece and Whisper reads 30-second windows, so a longer piece is refused, not cut silently.
pub const MAX_PIECE_SECONDS: usize = 30;

/// A loaded speech model. Audio is mono, 16 kHz (`audio::SAMPLE_RATE`), floats in -1..1, one
/// piece of at most `MAX_PIECE_SECONDS` at a time.
pub trait Engine: Send {
    fn model_id(&self) -> &str;
    /// `language` is a hint such as "de"; engines that find the language themselves ignore it.
    /// A piece longer than `MAX_PIECE_SECONDS` is an error.
    fn transcribe(&mut self, audio: &[f32], language: Option<&str>) -> Result<Transcript>;
    /// The words of speech still going, for the screen only
    fn preview(&mut self, audio: &[f32], language: Option<&str>) -> Result<Transcript> {
        self.transcribe(audio, language)
    }
    /// Called every few seconds while no speech comes
    fn idle(&mut self) {}
    /// Something the person should know, said once
    fn note(&mut self) -> Option<String> {
        None
    }
}

/// Refuses a piece longer than `MAX_PIECE_SECONDS`
pub fn check_piece(audio: &[f32]) -> Result<()> {
    let most = MAX_PIECE_SECONDS * audio::SAMPLE_RATE as usize;
    if audio.len() > most {
        anyhow::bail!(
            "a piece of {:.1} s is longer than the {MAX_PIECE_SECONDS} s an engine takes at once; cut it first",
            audio.len() as f32 / audio::SAMPLE_RATE as f32
        );
    }
    Ok(())
}

/// Checks a downloaded model against the catalogue, then loads it. A model that fails the check
/// is set aside and never loaded.
pub fn load(store: &ModelStore, spec: &ModelSpec) -> Result<Box<dyn Engine>> {
    store.verify(spec)?;
    Ok(match spec.engine {
        EngineKind::Parakeet => Box::new(parakeet::Parakeet::load(&store.folder_of(spec), &spec.id)?),
        EngineKind::Whisper => Box::new(whisper::Whisper::load(&store.path_of(spec, &spec.files[0]), &spec.id)?),
        EngineKind::Speaker | EngineKind::Summary => anyhow::bail!("{} does not turn speech into text", spec.label),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::store::tests::made_up;

    #[test]
    fn pieces_up_to_30_seconds_are_taken_and_longer_ones_refused() {
        let rate = audio::SAMPLE_RATE as usize;
        assert!(check_piece(&vec![0.0; 30 * rate]).is_ok());
        let err = check_piece(&vec![0.0; 30 * rate + 1]).unwrap_err();
        assert!(err.to_string().contains("longer than the 30 s"), "{err}");
    }

    #[test]
    fn a_model_that_is_not_downloaded_or_fails_its_check_is_never_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let spec = made_up(EngineKind::Parakeet, &[("vocab.txt", b"<blk> 0\n")]);
        let err = load(&store, &spec).err().unwrap();
        assert!(err.to_string().contains("not downloaded"), "{err}");
        std::fs::create_dir_all(store.folder_of(&spec)).unwrap();
        std::fs::write(store.path_of(&spec, &spec.files[0]), b"<blk> 9\n").unwrap();
        let err = load(&store, &spec).err().unwrap();
        assert!(err.to_string().contains("set aside"), "{err}");
    }
}
