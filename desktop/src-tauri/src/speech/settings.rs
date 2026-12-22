//! Which engine and model transcribe: saved as `speech-settings.json` in the data folder.

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::catalog::{self, EngineKind, ModelSpec, DEFAULT_PARAKEET, DEFAULT_WHISPER};
use super::store::{ModelState, ModelStore};

pub const SETTINGS_FILE: &str = "speech-settings.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpeechSettings {
    pub engine: EngineKind,
    /// The Parakeet model used when Parakeet is the engine
    pub parakeet_model: String,
    /// The Whisper model used when Whisper is the engine
    pub whisper_model: String,
    /// The meeting language for Whisper ("de"), or none to detect it
    #[serde(default)]
    pub language: Option<String>,
    /// A cloud service for live recordings ("soniox"); none for this computer
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_service: Option<String>,
}

impl Default for SpeechSettings {
    fn default() -> Self {
        Self {
            engine: EngineKind::Parakeet,
            parakeet_model: DEFAULT_PARAKEET.to_string(),
            whisper_model: DEFAULT_WHISPER.to_string(),
            language: None,
            live_service: None,
        }
    }
}

impl SpeechSettings {
    /// Reads the settings; a missing or unreadable file gives the defaults.
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    /// Saves through a temporary file, so a crash never leaves half a file.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&temp, path)?;
        Ok(())
    }

    /// Makes a model the one that transcribes, and its engine the engine.
    pub fn select(&mut self, spec: &ModelSpec) {
        match spec.engine {
            EngineKind::Parakeet => self.parakeet_model = spec.id.clone(),
            EngineKind::Whisper => self.whisper_model = spec.id.clone(),
            // A speaker model never transcribes
            EngineKind::Speaker | EngineKind::Summary => return,
        }
        self.engine = spec.engine;
    }

    /// The chosen model of an engine. An id the catalogue no longer has falls back to the default.
    pub fn model_for(&self, engine: EngineKind) -> &'static ModelSpec {
        let (id, default) = match engine {
            EngineKind::Parakeet | EngineKind::Speaker | EngineKind::Summary => (&self.parakeet_model, DEFAULT_PARAKEET),
            EngineKind::Whisper => (&self.whisper_model, DEFAULT_WHISPER),
        };
        let engine = match engine {
            EngineKind::Speaker | EngineKind::Summary => EngineKind::Parakeet,
            other => other,
        };
        catalog::find(id)
            .filter(|m| m.engine == engine)
            .or_else(|| catalog::find(default))
            .expect("the default models are in the catalogue")
    }

    /// The model that transcribes now
    pub fn chosen(&self) -> &'static ModelSpec {
        self.model_for(self.engine)
    }

    /// The chosen model when it is downloaded, or a message saying what to do.
    pub fn ready_model(&self, store: &ModelStore) -> Result<&'static ModelSpec, String> {
        let spec = self.chosen();
        match store.state(spec) {
            ModelState::Installed => Ok(spec),
            ModelState::SetAside => Err(format!("{} failed its check and needs downloading again.", spec.label)),
            _ => Err(format!("{} is not downloaded yet. Download it in Settings, Transcription.", spec.label)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parakeet_v3_is_the_default() {
        let s = SpeechSettings::default();
        assert_eq!(s.engine, EngineKind::Parakeet);
        assert_eq!(s.chosen().id, DEFAULT_PARAKEET);
    }

    #[test]
    fn choosing_a_whisper_model_switches_the_engine_and_keeps_the_parakeet_choice() {
        let mut s = SpeechSettings::default();
        s.select(catalog::find("parakeet-tdt-0.6b-v2-int8").unwrap());
        s.select(catalog::find("base").unwrap());
        assert_eq!(s.engine, EngineKind::Whisper);
        assert_eq!(s.chosen().id, "base");
        assert_eq!(s.model_for(EngineKind::Parakeet).id, "parakeet-tdt-0.6b-v2-int8");
        s.select(catalog::find(DEFAULT_PARAKEET).unwrap());
        assert_eq!(s.engine, EngineKind::Parakeet);
        assert_eq!(s.model_for(EngineKind::Whisper).id, "base");
    }

    #[test]
    fn an_unknown_or_mismatched_model_falls_back_to_the_default() {
        let s = SpeechSettings {
            whisper_model: "gone-model".into(),
            engine: EngineKind::Whisper,
            ..Default::default()
        };
        assert_eq!(s.chosen().id, DEFAULT_WHISPER);
        let s = SpeechSettings {
            parakeet_model: "base".into(),
            ..Default::default()
        };
        assert_eq!(s.chosen().id, DEFAULT_PARAKEET);
    }

    #[test]
    fn the_chosen_model_is_ready_only_when_downloaded() {
        let dir = tempfile::tempdir().unwrap();
        let store = ModelStore::new(dir.path());
        let mut s = SpeechSettings::default();
        s.select(catalog::find("tiny-q5_1").unwrap());
        let err = s.ready_model(&store).unwrap_err();
        assert!(err.contains("Whisper tiny, compressed") && err.contains("not downloaded"), "{err}");
        // A file of the pinned size counts as downloaded (the hash is checked when it loads)
        let file = std::fs::File::create(dir.path().join("ggml-tiny-q5_1.bin")).unwrap();
        file.set_len(catalog::find("tiny-q5_1").unwrap().bytes()).unwrap();
        assert_eq!(s.ready_model(&store).unwrap().id, "tiny-q5_1");
    }

    #[test]
    fn settings_survive_a_save_and_a_damaged_file_gives_the_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(SETTINGS_FILE);
        assert_eq!(SpeechSettings::load(&path), SpeechSettings::default());
        let mut s = SpeechSettings::default();
        s.select(catalog::find("small").unwrap());
        s.language = Some("de".into());
        s.save(&path).unwrap();
        assert_eq!(SpeechSettings::load(&path), s);
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(SpeechSettings::load(&path), SpeechSettings::default());
    }
}
