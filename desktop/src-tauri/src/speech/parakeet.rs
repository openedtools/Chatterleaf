//! Parakeet (NVIDIA's TDT 0.6B, exported to ONNX) through ONNX Runtime.
//!
//! Three networks run in turn: a feature extractor turns 16 kHz samples into 128 log-mel bands
//! every 10 ms, the encoder turns those into one vector per 80 ms, and the decoder-joint network
//! reads them one at a time and says which token comes next and how many frames to move on (the
//! "token and duration" part of TDT). Decoding is greedy: always the likeliest token.

use std::path::Path;
use std::sync::OnceLock;

use anyhow::{anyhow, bail, Context, Result};
use ort::environment::Environment;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::Session;
use ort::value::Tensor;

use super::{Engine, Piece, Transcript};

/// Seconds per encoder frame: 10 ms features, 8 times subsampled
const FRAME_SECONDS: f32 = 0.08;
/// The frame steps a TDT model can choose from
const STEPS: [usize; 5] = [0, 1, 2, 3, 4];
/// Most tokens taken from one frame before moving on, so a confused model cannot loop forever
const MOST_TOKENS_PER_FRAME: usize = 10;

pub struct Parakeet {
    id: String,
    features: Session,
    encoder: Session,
    decoder: Session,
    /// Token texts by id, with the word-start mark turned into a space
    tokens: Vec<String>,
    blank: usize,
    /// (layers, width) of each of the decoder's two state tensors
    state_shapes: [(usize, usize); 2],
}

/// The decoder's memory between tokens
struct DecoderState {
    a: Vec<f32>,
    b: Vec<f32>,
}

impl Parakeet {
    /// Loads a model from its folder (`encoder-model.int8.onnx`, `decoder_joint-model.int8.onnx`,
    /// `nemo128.onnx`, `vocab.txt`). The caller has checked the files against the catalogue.
    pub fn load(folder: &Path, id: &str) -> Result<Self> {
        let environment = environment()?;
        let open = |name: &str| -> Result<Session> {
            let build = || -> Result<Session> {
                let mut builder = Session::builder(&environment)
                    .map_err(|e| anyhow!("{e}"))?
                    .with_optimization_level(GraphOptimizationLevel::Level3)
                    .map_err(|e| anyhow!("{e}"))?;
                builder.commit_from_file(folder.join(name)).map_err(|e| anyhow!("{e}"))
            };
            build().with_context(|| format!("could not load {name}"))
        };
        let features = open("nemo128.onnx")?;
        let encoder = open("encoder-model.int8.onnx")?;
        let decoder = open("decoder_joint-model.int8.onnx")?;
        let vocab = std::fs::read_to_string(folder.join("vocab.txt")).context("could not read vocab.txt")?;
        let (tokens, blank) = read_vocab(&vocab)?;
        let state_shapes = [state_shape(&decoder, "input_states_1")?, state_shape(&decoder, "input_states_2")?];
        Ok(Self {
            id: id.to_string(),
            features,
            encoder,
            decoder,
            tokens,
            blank,
            state_shapes,
        })
    }

    /// Runs the feature extractor and the encoder: one vector per 80 ms frame.
    fn encode(&mut self, audio: &[f32]) -> Result<Vec<Vec<f32>>> {
        let waveform = Tensor::from_array(([1usize, audio.len()], audio.to_vec()))?;
        let length = Tensor::from_array(([1usize], vec![audio.len() as i64]))?;
        let out = self
            .features
            .run(ort::inputs!["waveforms" => waveform, "waveforms_lens" => length])?;
        let (shape, mel) = out["features"].try_extract_tensor::<f32>()?;
        let mel_shape: Vec<usize> = shape.iter().map(|d| *d as usize).collect();
        let mel = mel.to_vec();
        let (_, mel_len) = out["features_lens"].try_extract_tensor::<i64>()?;
        let mel_len = mel_len[0];
        drop(out);

        let signal = Tensor::from_array((mel_shape, mel))?;
        let length = Tensor::from_array(([1usize], vec![mel_len]))?;
        let out = self.encoder.run(ort::inputs!["audio_signal" => signal, "length" => length])?;
        let (shape, data) = out["outputs"].try_extract_tensor::<f32>()?;
        // [1, width, frames]
        let (width, frames) = match shape.iter().map(|d| *d as usize).collect::<Vec<_>>()[..] {
            [1, w, f] => (w, f),
            ref other => bail!("unexpected encoder output shape {other:?}"),
        };
        let (_, lengths) = out["encoded_lengths"].try_extract_tensor::<i64>()?;
        let used = (lengths[0].max(0) as usize).min(frames);
        Ok((0..used).map(|t| (0..width).map(|d| data[d * frames + t]).collect()).collect())
    }

    /// One step of the decoder-joint network: the scores for every token and every step size,
    /// and the state it would move to if a token is taken.
    fn step(&mut self, frame: &[f32], previous: usize, state: &DecoderState) -> Result<(Vec<f32>, DecoderState)> {
        let [(l1, w1), (l2, w2)] = self.state_shapes;
        let encoder_outputs = Tensor::from_array(([1usize, frame.len(), 1], frame.to_vec()))?;
        let targets = Tensor::from_array(([1usize, 1], vec![previous as i32]))?;
        let target_length = Tensor::from_array(([1usize], vec![1i32]))?;
        let s1 = Tensor::from_array(([l1, 1, w1], state.a.clone()))?;
        let s2 = Tensor::from_array(([l2, 1, w2], state.b.clone()))?;
        let out = self.decoder.run(ort::inputs![
            "encoder_outputs" => encoder_outputs,
            "targets" => targets,
            "target_length" => target_length,
            "input_states_1" => s1,
            "input_states_2" => s2,
        ])?;
        let (_, scores) = out["outputs"].try_extract_tensor::<f32>()?;
        let (_, a) = out["output_states_1"].try_extract_tensor::<f32>()?;
        let (_, b) = out["output_states_2"].try_extract_tensor::<f32>()?;
        Ok((
            scores.to_vec(),
            DecoderState {
                a: a.to_vec(),
                b: b.to_vec(),
            },
        ))
    }

    /// Greedy token-and-duration decoding. Returns each token with its frame and how likely the
    /// model found it.
    fn decode(&mut self, frames: &[Vec<f32>]) -> Result<Vec<(usize, usize, f32)>> {
        let [(l1, w1), (l2, w2)] = self.state_shapes;
        let mut state = DecoderState {
            a: vec![0.0; l1 * w1],
            b: vec![0.0; l2 * w2],
        };
        let mut previous = self.blank;
        let mut found = Vec::new();
        let mut t = 0;
        let mut taken_here = 0;
        let vocab = self.tokens.len();
        while t < frames.len() {
            let (scores, next_state) = self.step(&frames[t], previous, &state)?;
            if scores.len() < vocab {
                bail!("the decoder gave {} scores for {} tokens", scores.len(), vocab);
            }
            let (token_scores, step_scores) = scores.split_at(vocab);
            let token = argmax(token_scores);
            if token != self.blank {
                // Only a real token moves the decoder's memory on
                state = next_state;
                previous = token;
                found.push((token, t, probability(token_scores, token)));
                taken_here += 1;
            }
            // TDT models also choose how far to move; plain transducers have no step scores
            let step = if step_scores.is_empty() {
                0
            } else {
                STEPS.get(argmax(step_scores)).copied().unwrap_or(1)
            };
            if step > 0 {
                t += step;
                taken_here = 0;
            } else if token == self.blank || taken_here >= MOST_TOKENS_PER_FRAME {
                t += 1;
                taken_here = 0;
            }
        }
        Ok(found)
    }
}

impl Engine for Parakeet {
    fn model_id(&self) -> &str {
        &self.id
    }

    /// Parakeet finds the language itself (among its 25), so `language` is not used.
    fn transcribe(&mut self, audio: &[f32], _language: Option<&str>) -> Result<Transcript> {
        super::check_piece(audio)?;
        if audio.is_empty() {
            return Ok(Transcript::default());
        }
        let frames = self.encode(audio)?;
        let found = self.decode(&frames)?;
        let mut transcript = assemble(found.iter().map(|&(token, frame, _)| (self.tokens[token].as_str(), frame)));
        transcript.confidence = super::mean(found.iter().map(|f| f.2));
        Ok(transcript)
    }
}

/// Builds the text and the words with their times from decoded tokens. A token starting with a
/// space begins a new word. In the text, a space survives only before a letter or digit, so
/// punctuation sits against its word ("benches ," becomes "benches,").
fn assemble<'a>(tokens: impl Iterator<Item = (&'a str, usize)>) -> Transcript {
    let mut raw = String::new();
    let mut words: Vec<(String, usize, usize)> = Vec::new();
    for (text, frame) in tokens {
        raw.push_str(text);
        let starts_word = text.starts_with(' ') || words.is_empty();
        let piece = text.trim_start();
        if starts_word {
            words.push((piece.to_string(), frame, frame));
        } else if let Some(last) = words.last_mut() {
            last.0.push_str(piece);
            last.2 = frame;
        }
    }
    let chars: Vec<char> = raw.chars().collect();
    let mut text = String::with_capacity(raw.len());
    for (i, c) in chars.iter().enumerate() {
        if c.is_whitespace() {
            let next_is_word = chars.get(i + 1).is_some_and(|n| n.is_alphanumeric() || *n == '_');
            if !text.is_empty() && next_is_word {
                text.push(' ');
            }
        } else {
            text.push(*c);
        }
    }
    let pieces = words
        .into_iter()
        .filter(|(w, ..)| !w.is_empty())
        .map(|(text, first, last)| Piece {
            start_s: first as f32 * FRAME_SECONDS,
            end_s: (last + 1) as f32 * FRAME_SECONDS,
            text,
        })
        .collect();
    Transcript {
        text,
        pieces,
        ..Default::default()
    }
}

/// Reads `vocab.txt`: one "token id" per line; `<blk>` is the blank. The word-start mark
/// (U+2581) becomes a space.
fn read_vocab(text: &str) -> Result<(Vec<String>, usize)> {
    let mut entries = Vec::new();
    for line in text.lines() {
        let Some((token, id)) = line.trim_end().rsplit_once(' ') else {
            continue;
        };
        let Ok(id) = id.parse::<usize>() else { continue };
        entries.push((token.replace('\u{2581}', " "), id));
    }
    let size = entries
        .iter()
        .map(|(_, id)| id + 1)
        .max()
        .ok_or_else(|| anyhow!("vocab.txt is empty"))?;
    let mut tokens = vec![String::new(); size];
    let mut blank = None;
    for (token, id) in entries {
        if token == "<blk>" {
            blank = Some(id);
        }
        tokens[id] = token;
    }
    let blank = blank.ok_or_else(|| anyhow!("vocab.txt has no <blk> token"))?;
    Ok((tokens, blank))
}

/// ONNX Runtime's environment: one per process, made on first use and kept
pub(crate) fn environment() -> Result<Environment> {
    static ENVIRONMENT: OnceLock<Result<Environment, String>> = OnceLock::new();
    ENVIRONMENT
        .get_or_init(|| ort::init().with_name("chatterleaf").build().map_err(|e| e.to_string()))
        .clone()
        .map_err(|e| anyhow!("ONNX Runtime could not start: {e}"))
}

/// The (layers, width) of a decoder state input, whose shape is [layers, batch, width]
fn state_shape(session: &Session, name: &str) -> Result<(usize, usize)> {
    let input = session
        .inputs()
        .iter()
        .find(|i| i.name() == name)
        .ok_or_else(|| anyhow!("the decoder has no input {name}"))?;
    let shape = input.dtype().tensor_shape().ok_or_else(|| anyhow!("{name} is not a tensor"))?;
    match shape.iter().copied().collect::<Vec<i64>>()[..] {
        [layers, _, width] if layers > 0 && width > 0 => Ok((layers as usize, width as usize)),
        ref other => bail!("unexpected shape {other:?} for {name}"),
    }
}

/// The share of one score among all of them (softmax), whether they are raw scores or logarithms
fn probability(scores: &[f32], chosen: usize) -> f32 {
    let top = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let sum: f32 = scores.iter().map(|s| (s - top).exp()).sum();
    (scores[chosen] - top).exp() / sum
}

fn argmax(values: &[f32]) -> usize {
    let mut best = 0;
    for (i, v) in values.iter().enumerate() {
        if *v > values[best] {
            best = i;
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_vocabulary_marks_word_starts_and_finds_the_blank() {
        let (tokens, blank) = read_vocab("<unk> 0\n\u{2581}the 1\ns 2\n, 3\n<blk> 4\n").unwrap();
        assert_eq!(tokens, vec!["<unk>", " the", "s", ",", "<blk>"]);
        assert_eq!(blank, 4);
        assert!(read_vocab("a 0\n").is_err());
    }

    #[test]
    fn tokens_become_text_and_timed_words() {
        let t = assemble([(" The", 0), (" ben", 3), ("ches", 4), (",", 5), (" too", 9), (".", 10)].into_iter());
        assert_eq!(t.text, "The benches, too.");
        let words: Vec<_> = t.pieces.iter().map(|p| (p.text.as_str(), p.start_s, p.end_s)).collect();
        assert_eq!(words.len(), 3);
        assert_eq!(words[1].0, "benches,");
        assert!((words[1].1 - 0.24).abs() < 1e-6 && (words[1].2 - 0.48).abs() < 1e-6);
        assert_eq!(words[2].0, "too.");
    }

    #[test]
    fn spaces_before_punctuation_and_doubled_spaces_go() {
        let t = assemble([(" Yes", 0), (" ?", 1), ("  no", 2), (" 3", 3)].into_iter());
        assert_eq!(t.text, "Yes? no 3");
    }

    #[test]
    fn a_tokens_probability_is_its_share_of_the_scores() {
        assert!((probability(&[0.0, 0.0], 0) - 0.5).abs() < 1e-6);
        assert!((probability(&[1000.0, 0.0, 0.0], 0) - 1.0).abs() < 1e-6, "large scores do not overflow");
        // Logarithms of probabilities give those probabilities back
        let logs = [0.7f32.ln(), 0.2f32.ln(), 0.1f32.ln()];
        assert!((probability(&logs, 1) - 0.2).abs() < 1e-5);
        assert_eq!(crate::speech::mean([]), None);
        assert!((crate::speech::mean([0.5, 1.0]).unwrap() - 0.75).abs() < 1e-6);
    }

    #[test]
    fn argmax_takes_the_first_of_equals() {
        assert_eq!(argmax(&[0.1, 0.9, 0.9, 0.2]), 1);
        assert_eq!(argmax(&[]), 0);
    }
}
