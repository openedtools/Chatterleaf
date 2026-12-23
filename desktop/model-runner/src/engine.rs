//! Loading a model and writing an answer with it, through llama.cpp

use std::ffi::CString;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{AddBos, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use llama_cpp_2::{list_llama_ggml_backend_devices, max_devices, send_logs_to_tracing, LlamaBackendDeviceType, LogOptions, TokenToStringError};

use crate::messages::{Job, Taste};

/// Prompt tokens read at a time
const READ_AT_ONCE: usize = 2048;
/// Graphics memory left for the screen and other programs
const LEAVE_FREE: usize = 1 << 30;

const TOO_LONG: &str = "The prompt is too long for the context.";

/// A loaded model, kept for the next request
pub struct Engine {
    model: LlamaModel,
    file: PathBuf,
    context_size: u32,
    backend: LlamaBackend,
}

/// Answers one job, loading its model first unless `kept` holds it already
pub fn answer(kept: &mut Option<Engine>, job: &Job, app_gone: &AtomicBool) -> Result<String, String> {
    if !kept.as_ref().is_some_and(|e| e.file == job.model_path && e.context_size == job.context_size) {
        // The old model's memory is given back before the new one asks for its own
        let backend = match kept.take() {
            Some(old) => old.backend,
            None => {
                send_logs_to_tracing(LogOptions::default().with_logs_enabled(false));
                LlamaBackend::init().map_err(|_| "The model engine did not start.")?
            }
        };
        *kept = Some(Engine::load(backend, &job.model_path, job.context_size)?);
    }
    kept.as_ref().expect("loaded above").write(job, app_gone)
}

impl Engine {
    fn load(backend: LlamaBackend, file: &Path, context_size: u32) -> Result<Engine, String> {
        let model = on_graphics_card(&backend, file, context_size)
            .or_else(|| LlamaModel::load_from_file(&backend, file, &LlamaModelParams::default().with_n_gpu_layers(0)).ok())
            .ok_or("Could not load the model.")?;
        Ok(Engine { model, file: file.to_path_buf(), context_size, backend })
    }

    fn write(&self, job: &Job, app_gone: &AtomicBool) -> Result<String, String> {
        let prompt = self.model.str_to_token(&job.prompt, AddBos::Always).map_err(|_| "The prompt could not be read.")?;
        let room = room_for_answer(prompt.len(), self.context_size as usize, job.max_tokens).ok_or(TOO_LONG)?;
        let mut context = self
            .model
            .new_context(&self.backend, context_params(self.context_size))
            .map_err(|_| "There is not enough memory to run the model.")?;

        let mut batch = LlamaBatch::new(READ_AT_ONCE, 1);
        let mut position = 0;
        for part in prompt.chunks(READ_AT_ONCE) {
            batch.clear();
            for token in part {
                position += 1;
                // Only the end of the prompt needs a guess at what follows
                read_next(&mut batch, *token, position - 1, position == prompt.len())?;
            }
            if app_gone.load(Ordering::Relaxed) {
                return Err("Stopped.".into());
            }
            run(&mut context, &mut batch)?;
        }

        let mut pick = sampler(&job.taste);
        let mut written = Written::new(&job.stop_tokens);
        for _ in 0..room {
            // Picking a token also tells the sampler about it, which the penalties count on
            let token = pick.sample(&context, batch.n_tokens() - 1);
            if self.model.is_eog_token(token) || written.add(&self.spell(token)?) || app_gone.load(Ordering::Relaxed) {
                break;
            }
            batch.clear();
            read_next(&mut batch, token, position, true)?;
            position += 1;
            run(&mut context, &mut batch)?;
        }
        Ok(written.finish())
    }

    /// A token's bytes, which can be part of a letter. The model's control marks have none.
    fn spell(&self, token: LlamaToken) -> Result<Vec<u8>, String> {
        let bytes = match self.model.token_to_piece_bytes(token, 64, false, None) {
            Err(TokenToStringError::InsufficientBufferSpace(needed)) => self.model.token_to_piece_bytes(token, needed.unsigned_abs() as usize, false, None),
            other => other,
        };
        match bytes {
            Err(TokenToStringError::UnknownTokenType) => Ok(Vec::new()),
            other => other.map_err(|_| "The answer could not be read.".into()),
        }
    }
}

fn read_next(batch: &mut LlamaBatch, token: LlamaToken, position: usize, guess: bool) -> Result<(), String> {
    let position = i32::try_from(position).map_err(|_| TOO_LONG)?;
    batch.add(token, position, &[0], guess).map_err(|_| TOO_LONG.into())
}

fn run(context: &mut LlamaContext, batch: &mut LlamaBatch) -> Result<(), String> {
    context.decode(batch).map_err(|_| "The model stopped working partway.".into())
}

/// Loads the model with as much of it on the graphics card as fits, by llama.cpp's own
/// measurement. None when there is no card worth using or it does not work out; the processor is
/// used then.
fn on_graphics_card(backend: &LlamaBackend, file: &Path, context_size: u32) -> Option<LlamaModel> {
    let devices = list_llama_ggml_backend_devices();
    let of = |kind| devices.iter().filter(|d| d.device_type == kind).map(|d| d.index).collect::<Vec<_>>();
    let cards = of(LlamaBackendDeviceType::Gpu);
    if cards.is_empty() {
        return None;
    }
    let mut params = LlamaModelParams::default();
    if !of(LlamaBackendDeviceType::IntegratedGpu).is_empty() {
        // Graphics built into the processor are often slower than the processor itself here
        params = params.with_devices(&cards).ok()?;
    }
    let mut params = pin!(params);
    let name = CString::new(file.to_str()?).ok()?;
    let mut margins = vec![LEAVE_FREE; max_devices()];
    let errors_only = 4;
    params.as_mut().fit_params(&name, &mut context_params(context_size), &mut margins, context_size, errors_only).ok()?;
    let model = LlamaModel::load_from_file(backend, file, &params).ok()?;
    // The conversation's own memory has to fit there too
    model.new_context(backend, context_params(context_size)).ok()?;
    Some(model)
}

fn context_params(size: u32) -> LlamaContextParams {
    // Half the processor, so the app and everything else stay quick
    let threads = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).max(1)) as i32;
    LlamaContextParams::default()
        .with_n_ctx(NonZeroU32::new(size))
        .with_n_batch(READ_AT_ONCE as u32)
        .with_n_threads(threads)
        .with_n_threads_batch(threads)
}

/// How long the answer may get beside the prompt; None when there is no room for one
fn room_for_answer(prompt: usize, context: usize, longest: usize) -> Option<usize> {
    let left = context.checked_sub(prompt).filter(|left| *left > 0 && prompt > 0)?;
    Some(left.min(longest))
}

fn sampler(taste: &Taste) -> LlamaSampler {
    let mut steps = Vec::new();
    if taste.penalty_last_n > 0 {
        steps.push(LlamaSampler::penalties(taste.penalty_last_n, taste.repeat_penalty, taste.frequency_penalty, taste.presence_penalty));
    }
    if taste.temperature > 0.0 {
        steps.push(LlamaSampler::top_k(taste.top_k));
        steps.push(LlamaSampler::top_p(taste.top_p, 1));
        steps.push(LlamaSampler::temp(taste.temperature));
        steps.push(LlamaSampler::dist(seed()));
    } else {
        steps.push(LlamaSampler::greedy());
    }
    LlamaSampler::chain_simple(steps)
}

/// A different number each time, from the clock
fn seed() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.subsec_nanos() ^ t.as_secs() as u32)
}

/// The answer so far, watched for the words that end it
struct Written<'a> {
    bytes: Vec<u8>,
    stops: &'a [String],
}

impl<'a> Written<'a> {
    fn new(stops: &'a [String]) -> Self {
        Written { bytes: Vec::new(), stops }
    }

    /// Adds a piece; true when a stop word is now complete (it and what follows are cut off)
    fn add(&mut self, piece: &[u8]) -> bool {
        let before = self.bytes.len();
        self.bytes.extend_from_slice(piece);
        let cut = self
            .stops
            .iter()
            .filter(|s| !s.is_empty())
            .filter_map(|stop| {
                let from = before.saturating_sub(stop.len() - 1);
                self.bytes[from..].windows(stop.len()).position(|w| w == stop.as_bytes()).map(|at| from + at)
            })
            .min();
        if let Some(at) = cut {
            self.bytes.truncate(at);
        }
        cut.is_some()
    }

    fn finish(self) -> String {
        String::from_utf8_lossy(&self.bytes).trim_end().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_word_is_seen_across_pieces_and_cut_off() {
        let stops = ["<|im_end|>".to_string(), String::new()];
        let mut w = Written::new(&stops);
        assert!(!w.add(b"Seeds swap in May. <|im"));
        assert!(!w.add(b"_en"));
        assert!(w.add(b"d|> and more"));
        assert_eq!(w.finish(), "Seeds swap in May.");
    }

    #[test]
    fn a_letter_split_between_pieces_is_whole_again() {
        let mut w = Written::new(&[]);
        for byte in "Señor café 🌱".as_bytes() {
            assert!(!w.add(&[*byte]));
        }
        assert_eq!(w.finish(), "Señor café 🌱");
    }

    #[test]
    fn the_answer_gets_what_the_prompt_leaves() {
        assert_eq!(room_for_answer(1000, 4096, 500), Some(500));
        assert_eq!(room_for_answer(4000, 4096, 500), Some(96));
        assert_eq!(room_for_answer(4096, 4096, 500), None);
        assert_eq!(room_for_answer(9000, 4096, 500), None);
        assert_eq!(room_for_answer(0, 4096, 500), None);
    }

    #[test]
    fn a_missing_model_is_an_error_without_its_path() {
        let job: Job = serde_json::from_str(r#"{"model_path":"/no/such/model.gguf","prompt":"x","max_tokens":1,"context_size":512}"#).unwrap();
        let error = answer(&mut None, &job, &AtomicBool::new(false)).unwrap_err();
        assert_eq!(error, "Could not load the model.");
    }
}
