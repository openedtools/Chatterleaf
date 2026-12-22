//! Whisper (OpenAI's model, in whisper.cpp's file format) through whisper.cpp. On the Mac it runs
//! on the graphics chip (Metal); elsewhere on the processor until a GPU build is added.

use std::path::Path;

use anyhow::{anyhow, Result};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

use super::{Engine, Piece, Transcript};

pub struct Whisper {
    id: String,
    /// The loaded model
    context: WhisperContext,
}

impl Whisper {
    /// Loads a `ggml-*.bin` model. The caller has checked the file against the catalogue.
    pub fn load(file: &Path, id: &str) -> Result<Self> {
        let params = WhisperContextParameters {
            use_gpu: cfg!(target_os = "macos"),
            ..Default::default()
        };
        let context = WhisperContext::new_with_params(file, params).map_err(|e| anyhow!("could not load the Whisper model: {e}"))?;
        // Starting once here catches a model that loads but cannot run
        context
            .create_state()
            .map_err(|e| anyhow!("could not start the Whisper model: {e}"))?;
        Ok(Self { id: id.to_string(), context })
    }
}

impl Engine for Whisper {
    fn model_id(&self) -> &str {
        &self.id
    }

    /// `language` is a code such as "de"; `None` lets Whisper detect it.
    fn transcribe(&mut self, audio: &[f32], language: Option<&str>) -> Result<Transcript> {
        super::check_piece(audio)?;
        if audio.is_empty() {
            return Ok(Transcript::default());
        }
        let mut params = FullParams::new(SamplingStrategy::BeamSearch {
            beam_size: 5,
            patience: -1.0,
        });
        params.set_language(Some(language.unwrap_or("auto")));
        params.set_translate(false);
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
        params.set_n_threads(threads as i32);
        // Pieces are short (cut at pauses), so whole segments are enough; without timestamp
        // tokens whisper.cpp also never drops a piece that ends on a lone timestamp
        params.set_no_timestamps(true);
        params.set_suppress_blank(true);
        params.set_suppress_nst(true);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        // As the earlier app: a little readier to call a quiet stretch speech (whisper.cpp's default is 0.6)
        params.set_no_speech_thold(0.55);

        // A fresh state for every piece, as the earlier app did. A reused one keeps the random
        // generator whisper.cpp falls back to on hard audio, so a piece's words would depend on
        // the pieces before it.
        let mut state = self
            .context
            .create_state()
            .map_err(|e| anyhow!("could not start the Whisper model: {e}"))?;
        state
            .full(params, audio)
            .map_err(|e| anyhow!("Whisper could not transcribe: {e}"))?;
        let mut pieces = Vec::new();
        let mut sure = Vec::new();
        // Ids from the end-of-text mark on are marks, not words
        let marks = self.context.token_eot();
        for segment in state.as_iter() {
            let text = segment.to_str_lossy().map_err(|e| anyhow!("Whisper gave unreadable text: {e}"))?;
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            sure.extend(
                (0..segment.n_tokens())
                    .filter_map(|i| segment.get_token(i))
                    .filter(|t| t.token_id() < marks)
                    .map(|t| t.token_probability()),
            );
            // Segment times are in hundredths of a second
            pieces.push(Piece {
                start_s: segment.start_timestamp() as f32 / 100.0,
                end_s: segment.end_timestamp() as f32 / 100.0,
                text: text.to_string(),
            });
        }
        let text = pieces.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join(" ");
        Ok(Transcript {
            text,
            pieces,
            confidence: super::mean(sure),
            speaker: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_not_a_whisper_model_is_refused_without_a_crash() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ggml-made-up.bin");
        std::fs::write(&path, b"not a whisper model at all").unwrap();
        assert!(Whisper::load(&path, "made-up").is_err());
        assert!(Whisper::load(&dir.path().join("missing.bin"), "made-up").is_err());
    }
}
