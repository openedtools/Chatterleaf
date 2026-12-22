//! Parity with the earlier desktop app: the fixture recordings, transcribed by each engine, must give
//! the same words the earlier app gives with the same model (`tests/speech/expected.json`, recorded
//! by running the earlier app's own model code on the same files).
//!
//! Models are large and never downloaded by tests. A model is used when it is already on this
//! computer: in `CHATTERLEAF_TEST_MODELS` (a models folder laid out like the app's), or else in the
//! earlier app's models folder. Either way it is copied into a temporary folder first (a cheap
//! clone on APFS) and only the copy is used. With no model the test says so and passes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::catalog::{self, EngineKind, ModelSpec};
use super::store::ModelStore;

const FIXTURES: [&str; 2] = ["garden-club-monologue.m4a", "he_aac_48k_5s.m4a"];

pub(crate) fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../frontend/src-tauri/tests/fixtures")
}

/// Expected text by model id, then by fixture
fn expected() -> BTreeMap<String, BTreeMap<String, String>> {
    serde_json::from_str(include_str!("../../tests/speech/expected.json")).unwrap()
}

/// Folders that may hold models already downloaded on this computer
fn model_sources() -> Vec<PathBuf> {
    let mut sources = Vec::new();
    if let Some(dir) = std::env::var_os("CHATTERLEAF_TEST_MODELS") {
        sources.push(PathBuf::from(dir));
    }
    // The earlier app's data folder (the same app identifier), read only
    if cfg!(target_os = "macos") {
        if let Some(home) = std::env::var_os("HOME") {
            sources.push(PathBuf::from(home).join("Library/Application Support/com.openedtools.notes/models"));
        }
    } else if cfg!(windows) {
        if let Some(roaming) = std::env::var_os("APPDATA") {
            sources.push(PathBuf::from(roaming).join("com.openedtools.notes").join("models"));
        }
    }
    sources
}

/// Copies a model found on this computer into `into`, or `None` when no complete copy exists.
pub(crate) fn copy_model(spec: &ModelSpec, into: &Path) -> Option<ModelStore> {
    let target = ModelStore::new(into);
    for source in model_sources().into_iter().map(ModelStore::new) {
        let complete = spec
            .files
            .iter()
            .all(|f| super::store::file_size(&source.path_of(spec, f)) == Some(f.bytes));
        if !complete {
            continue;
        }
        for f in &spec.files {
            let to = target.path_of(spec, f);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            // std::fs::copy clones on APFS, so this takes no time or space
            std::fs::copy(source.path_of(spec, f), &to).unwrap();
        }
        return Some(target);
    }
    None
}

fn words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

/// Transcribes every fixture with every model of an engine found on this computer
fn check_engine(engine: EngineKind) {
    let expected = expected();
    let mut ran = 0;
    for spec in catalog::catalog().models.iter().filter(|m| m.engine == engine) {
        let dir = tempfile::tempdir().unwrap();
        let Some(store) = copy_model(spec, dir.path()) else { continue };
        ran += 1;
        let mut model = super::load(&store, spec).unwrap_or_else(|e| panic!("{} did not load: {e:#}", spec.id));
        // Longer than one piece: refused, not cut silently
        assert!(model.transcribe(&vec![0.0; 31 * super::audio::SAMPLE_RATE as usize], None).is_err());
        let mut first_pass = Vec::new();
        for name in FIXTURES {
            let audio = super::audio::read_file(&fixtures().join(name)).unwrap();
            let started = std::time::Instant::now();
            let got = model.transcribe(&audio, None).unwrap();
            // log-ok: a test-only module; the text is the fictional fixture recordings
            println!("parity: {} on {name} ({} ms): {}", spec.id, started.elapsed().as_millis(), got.text);
            match expected.get(&spec.id).and_then(|e| e.get(name)) {
                Some(want) => assert_eq!(words(&got.text), words(want), "{} on {name} differs from the earlier app", spec.id),
                None => println!("parity: no transcript from the earlier app for {} on {name}; not compared", spec.id),
            }
            // Clear speech, so the model is sure of most of it; with no words there is nothing to be sure of
            assert_eq!(got.confidence.is_some(), !got.text.trim().is_empty(), "{} on {name}", spec.id);
            if let Some(sure) = got.confidence {
                println!("parity: {} was {:.2} sure of {name}", spec.id, sure);
                assert!(sure > 0.5 && sure <= 1.0, "{sure}");
            }
            // Word times stay inside the audio and in order
            let length = audio.len() as f32 / super::audio::SAMPLE_RATE as f32;
            assert!(got.pieces.windows(2).all(|w| w[0].start_s <= w[1].start_s));
            assert!(got.pieces.iter().all(|p| p.start_s <= p.end_s && p.end_s <= length.max(30.0) + 0.5));
            first_pass.push((name, audio, got.text));
        }
        // A piece's words never depend on the pieces before it: the same again, in the other order
        for (name, audio, text) in first_pass.iter().rev() {
            let again = model.transcribe(audio, None).unwrap();
            assert_eq!(&again.text, text, "{} on {name} changed when transcribed again", spec.id);
        }
    }
    if ran == 0 {
        println!("parity: skipped for {engine:?}: no downloaded model found (set CHATTERLEAF_TEST_MODELS to a models folder)");
    }
}

#[test]
fn parakeet_matches_the_earlier_app() {
    check_engine(EngineKind::Parakeet);
}

#[test]
fn whisper_matches_the_earlier_app() {
    check_engine(EngineKind::Whisper);
}
