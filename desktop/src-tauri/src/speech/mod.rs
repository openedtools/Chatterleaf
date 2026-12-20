//! Speech to text behind one interface (plan AE2). Two engines, both optional downloads:
//! Parakeet (the default, 25 European languages) and Whisper (about 100 languages).
//!
//! * `catalog`: the models, with their pinned files
//! * `store`: where models live and whether they are sound
//! * `download`: fetching a model with progress, resume and cancel
//! * `settings`: which engine and model transcribe
//! * `audio`: turning an audio file into what the engines read
//! * `commands`: what the window can ask for

pub mod audio;
pub mod catalog;
pub mod commands;
pub mod download;
pub mod parakeet;
pub mod settings;
pub mod store;
pub mod whisper;

#[cfg(test)]
mod parity;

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
}

/// A loaded speech model. Audio is mono, 16 kHz (`audio::SAMPLE_RATE`), floats in -1..1, one
/// piece at a time (recording cuts it at pauses).
pub trait Engine: Send {
    fn model_id(&self) -> &str;
    /// `language` is a hint such as "de"; engines that find the language themselves ignore it.
    fn transcribe(&mut self, audio: &[f32], language: Option<&str>) -> Result<Transcript>;
}

/// Checks a downloaded model against the catalogue, then loads it. A model that fails the check
/// is set aside and never loaded.
pub fn load(store: &ModelStore, spec: &ModelSpec) -> Result<Box<dyn Engine>> {
    store.verify(spec)?;
    Ok(match spec.engine {
        EngineKind::Parakeet => Box::new(parakeet::Parakeet::load(&store.folder_of(spec), &spec.id)?),
        EngineKind::Whisper => Box::new(whisper::Whisper::load(&store.path_of(spec, &spec.files[0]), &spec.id)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::store::tests::made_up;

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
