//! The speech models people can download: what each one is, which files it needs, and the size,
//! address and SHA-256 every file must have (`speech-models.json`, the same pins the earlier app
//! uses, so a model it downloaded passes the same check here).

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

/// Which engine runs a model
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    /// NVIDIA's Parakeet through ONNX Runtime: the default
    Parakeet,
    /// OpenAI's Whisper through whisper.cpp
    Whisper,
    /// A speaker model (`speaker-models.json`, plan AE6 package 5): not speech to text, but kept
    /// and checked by the same rules, in the earlier app's `speaker/` folder
    Speaker,
    /// A built-in summary model (`summary-models.json`), kept and checked by the same rules in the
    /// earlier app's `summary/` folder
    Summary,
}

/// Which languages a model understands
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Languages {
    /// The 25 European languages in `european_languages`
    European,
    /// English only
    English,
    /// About 100 languages (Whisper's multilingual models)
    Many,
}

/// One file of a model, pinned by size and hash
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFile {
    /// The name on disk
    pub name: String,
    pub bytes: u64,
    /// Lowercase hex
    pub sha256: String,
    /// Pinned to a fixed revision of its source
    pub url: String,
}

/// A model in the catalogue
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSpec {
    /// The name the earlier app uses too (its folder or file is found by it)
    pub id: String,
    pub engine: EngineKind,
    pub label: String,
    pub languages: Languages,
    /// One line for the Models page
    pub note: String,
    pub files: Vec<ModelFile>,
}

impl ModelSpec {
    /// Every file together
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }

    /// The language codes it understands, or `None` for "about 100"
    pub fn language_codes(&self) -> Option<Vec<String>> {
        match self.languages {
            Languages::European => Some(catalog().european_languages.clone()),
            Languages::English => Some(vec!["en".to_string()]),
            Languages::Many => None,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Catalog {
    pub european_languages: Vec<String>,
    pub models: Vec<ModelSpec>,
}

/// The catalogue, read once from the file built into the app
pub fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| serde_json::from_str(include_str!("../../speech-models.json")).expect("speech-models.json is valid"))
}

/// A model by its id
pub fn find(id: &str) -> Option<&'static ModelSpec> {
    catalog().models.iter().find(|m| m.id == id)
}

/// The model a new install starts with
pub const DEFAULT_PARAKEET: &str = "parakeet-tdt-0.6b-v3-int8";
/// The Whisper model suggested first (good on most computers)
pub const DEFAULT_WHISPER: &str = "small-q5_1";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_is_pinned_to_a_revision_a_size_and_a_hash() {
        assert!(!catalog().models.is_empty());
        for m in &catalog().models {
            assert!(!m.files.is_empty(), "{}", m.id);
            for f in &m.files {
                assert_eq!(f.sha256.len(), 64, "{} {}", m.id, f.name);
                assert!(
                    f.sha256.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c)),
                    "{} {}",
                    m.id,
                    f.name
                );
                assert!(f.bytes > 0);
                assert!(f.url.starts_with("https://huggingface.co/"), "{}", f.url);
                assert!(!f.url.contains("/resolve/main/"), "{} is not pinned to a revision", f.url);
                assert!(f.url.ends_with(&format!("/{}", f.name)), "{}", f.url);
                assert!(!f.name.contains('/') && !f.name.contains('\\') && !f.name.starts_with('.'));
            }
        }
    }

    #[test]
    fn ids_are_unique_and_the_defaults_exist() {
        let mut ids: Vec<_> = catalog().models.iter().map(|m| m.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), catalog().models.len());
        assert_eq!(find(DEFAULT_PARAKEET).unwrap().engine, EngineKind::Parakeet);
        assert_eq!(find(DEFAULT_WHISPER).unwrap().engine, EngineKind::Whisper);
    }

    #[test]
    fn parakeet_covers_25_european_languages_and_whisper_about_100() {
        let parakeet = find(DEFAULT_PARAKEET).unwrap();
        let codes = parakeet.language_codes().unwrap();
        assert_eq!(codes.len(), 25);
        assert!(codes.iter().any(|c| c == "de") && codes.iter().any(|c| c == "uk"));
        assert_eq!(find(DEFAULT_WHISPER).unwrap().language_codes(), None);
    }

    #[test]
    fn parakeet_models_have_their_four_files() {
        for m in catalog().models.iter().filter(|m| m.engine == EngineKind::Parakeet) {
            let mut names: Vec<_> = m.files.iter().map(|f| f.name.as_str()).collect();
            names.sort();
            assert_eq!(
                names,
                [
                    "decoder_joint-model.int8.onnx",
                    "encoder-model.int8.onnx",
                    "nemo128.onnx",
                    "vocab.txt"
                ],
                "{}",
                m.id
            );
        }
        for m in catalog().models.iter().filter(|m| m.engine == EngineKind::Whisper) {
            assert_eq!(m.files.len(), 1, "{}", m.id);
            assert!(m.files[0].name.starts_with("ggml-") && m.files[0].name.ends_with(".bin"));
        }
    }
}
