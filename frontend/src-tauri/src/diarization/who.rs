//! Who said what in a saved meeting: the timeline of voices, joined to the transcript's lines
//! (plan Phase Z). Used by the detection command and by the accuracy check.

use super::cluster::{cosine_similarity, normalized};
use super::embedder::SpeakerEmbedder;
use super::labeling::Voice;
use super::timeline::{split_line, Piece, SpokenWord, Timeline};
use crate::parakeet_engine::{ParakeetModel, TimestampedResult};
use anyhow::{anyhow, Result};

const SAMPLE_RATE: f64 = 16_000.0;
/// A voice is measured on at most this much speech, in stretches of at most this length.
const MEASURED_SECS: f64 = 60.0;
const STRETCH_SECS: f64 = 10.0;
/// A stretch shorter than this says too little about a voice.
const SHORTEST_STRETCH_SECS: f64 = 1.0;
/// The second hearing takes at most this much audio at once.
const HEARING_SECS: f64 = 25.0;

#[derive(Debug, Clone)]
pub struct Line {
    pub text: String,
    pub start: f64,
    pub end: f64,
    /// Changed by the person: its words stay in one line.
    pub keep_whole: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    /// The whole line is one person's, or nobody could be heard.
    Whole(Option<usize>),
    /// The line held more than one person.
    Split(Vec<Piece>),
}

pub struct Outcome {
    /// One entry for every line given.
    pub lines: Vec<Said>,
    /// Each speaker's voice, for recognising them in other meetings.
    pub voices: Vec<Option<Voice>>,
}

/// Gives the words of a stretch of audio with their times, from the start of the stretch.
pub type SecondHearing<'a> = dyn FnMut(&[f32]) -> Result<Vec<SpokenWord>> + 'a;

fn cut(samples: &[f32], start: f64, end: f64) -> &[f32] {
    let at = |s: f64| ((s.max(0.0) * SAMPLE_RATE) as usize).min(samples.len());
    &samples[at(start)..at(end).max(at(start))]
}

/// A voice's average over the stretches where it speaks alone.
fn measure(timeline: &Timeline, voice: usize, samples: &[f32], embedder: &mut SpeakerEmbedder) -> Result<Option<Voice>> {
    let mut sum: Vec<f32> = Vec::new();
    let (mut count, mut left) = (0, MEASURED_SECS);
    for (start, end) in timeline.alone(voice) {
        // The first stretch counts however short it is: it is all there is
        if left <= 0.0 || (end - start < SHORTEST_STRETCH_SECS && count > 0) {
            break;
        }
        let mut at = start;
        while at < end && left > 0.0 {
            let to = end.min(at + STRETCH_SECS);
            if let Some(one) = embedder.embed(cut(samples, at, to))? {
                if sum.is_empty() {
                    sum = vec![0.0; one.len()];
                }
                sum.iter_mut().zip(&one).for_each(|(s, v)| *s += v);
                count += 1;
            }
            left -= to - at;
            at = to;
        }
    }
    Ok((count > 0).then(|| (normalized(sum), count)))
}

/// Joins the two most alike voices until there are as many as the person said.
fn follow_count(timeline: &mut Timeline, count: usize, samples: &[f32], embedder: &mut SpeakerEmbedder) -> Result<()> {
    let mut voices = Vec::new();
    for voice in timeline.voices() {
        voices.push((voice, measure(timeline, voice, samples, embedder)?));
    }
    while voices.len() > count.max(1) {
        let alike = |a: usize, b: usize| match (&voices[a].1, &voices[b].1) {
            (Some(a), Some(b)) => cosine_similarity(&a.0, &b.0),
            _ => 1.0, // never heard alone: the first to be joined to somebody
        };
        let pairs = (0..voices.len()).flat_map(|a| (a + 1..voices.len()).map(move |b| (a, b)));
        let Some((a, b)) = pairs.max_by(|&x, &y| alike(x.0, x.1).total_cmp(&alike(y.0, y.1))) else { break };
        let (into, from) = (voices[a].0, voices[b].0);
        timeline.same_person(from, into);
        voices.remove(b);
        voices[a].1 = measure(timeline, into, samples, embedder)?;
    }
    Ok(())
}

/// The words of a stretch with times from the start of the recording, heard in parts no longer than
/// `HEARING_SECS`, cut where it is quietest.
fn hear_again(samples: &[f32], start: f64, end: f64, hearing: &mut SecondHearing) -> Result<Vec<SpokenWord>> {
    let mut words = Vec::new();
    let mut at = start;
    while at < end {
        let mut to = end;
        if end - at > HEARING_SECS {
            let quietest = (0..40)
                .map(|i| at + HEARING_SECS - 4.0 + i as f64 * 0.1)
                .min_by(|&a, &b| {
                    let loud = |t: f64| cut(samples, t, t + 0.1).iter().map(|v| v * v).sum::<f32>();
                    loud(a).total_cmp(&loud(b))
                })
                .unwrap_or(at + HEARING_SECS);
            to = quietest + 0.05;
        }
        let part = cut(samples, at, to);
        if !part.is_empty() {
            words.extend(hearing(part)?.into_iter().map(|w| SpokenWord { at: at + w.at, text: w.text }));
        }
        at = to;
    }
    Ok(words)
}

/// Who said each line. `hearing` is the recogniser that places words in time; without it every
/// line stays whole. `on_progress` is told how many lines are done;
/// an error from it stops the work.
pub fn who_said_what(
    mut timeline: Timeline,
    lines: &[Line],
    count: Option<usize>,
    samples: &[f32],
    embedder: &mut SpeakerEmbedder,
    mut hearing: Option<&mut SecondHearing>,
    mut on_progress: impl FnMut(usize) -> Result<()>,
) -> Result<Outcome> {
    if let Some(count) = count {
        follow_count(&mut timeline, count, samples, embedder)?;
    }
    let mut said = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        let turns = timeline.turns(line.start, line.end);
        let mut pieces = None;
        if let (true, false, Some(hearing)) = (turns.len() > 1, line.keep_whole, hearing.as_deref_mut()) {
            // A line that cannot be heard again stays whole; the rest of the meeting goes on
            match hear_again(samples, line.start, line.end, hearing) {
                Ok(words) => pieces = split_line(&line.text, line.start, line.end, &turns, &words),
                Err(e) => log::warn!("Speaker detection: a line could not be heard again: {e}"),
            }
        }
        said.push(match pieces {
            Some(pieces) => Said::Split(pieces),
            None => Said::Whole(timeline.mostly(line.start, line.end)),
        });
        on_progress(i + 1)?;
    }

    // Number speakers in the order they first have words
    let mut order: Vec<usize> = Vec::new();
    let mut number = |voice: &mut usize| {
        let n = order.iter().position(|v| v == voice).unwrap_or_else(|| {
            order.push(*voice);
            order.len() - 1
        });
        *voice = n;
    };
    for said in &mut said {
        match said {
            Said::Whole(voice) => voice.iter_mut().for_each(&mut number),
            Said::Split(pieces) => pieces.iter_mut().for_each(|p| number(&mut p.voice)),
        }
    }
    let mut voices = Vec::with_capacity(order.len());
    for &voice in &order {
        voices.push(measure(&timeline, voice, samples, embedder)?);
    }
    Ok(Outcome { lines: said, voices })
}

/// The recogniser's pieces of words, put together into words with the time each starts.
pub fn words_of(result: &TimestampedResult) -> Vec<SpokenWord> {
    let mut words: Vec<SpokenWord> = Vec::new();
    for (token, &at) in result.tokens.iter().zip(&result.timestamps) {
        let starts = token.starts_with(' ') || token.starts_with('\u{2581}');
        let text = token.trim_start_matches([' ', '\u{2581}']);
        match words.last_mut() {
            Some(word) if !starts => word.text.push_str(text),
            _ => words.push(SpokenWord { text: text.to_string(), at: at as f64 }),
        }
    }
    words.retain(|w| !w.text.is_empty());
    words
}

/// Hears a stretch again with Parakeet, for its word times.
pub fn parakeet_hearing(model: &mut ParakeetModel) -> impl FnMut(&[f32]) -> Result<Vec<SpokenWord>> + '_ {
    move |samples| Ok(words_of(&model.transcribe_samples(samples.to_vec()).map_err(|e| anyhow!("{e}"))?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn word_pieces_become_words_with_the_time_of_their_first_piece() {
        let result = TimestampedResult {
            text: String::new(),
            tokens: [" Pon", "d", ",", " yes", "\u{2581}we", "'re", " "].map(String::from).to_vec(),
            timestamps: vec![0.1, 0.2, 0.3, 0.5, 0.9, 1.0, 1.2],
        };
        let words: Vec<(String, f32)> = words_of(&result).into_iter().map(|w| (w.text, w.at as f32)).collect();
        assert_eq!(words, [("Pond,".into(), 0.1), ("yes".into(), 0.5), ("we're".into(), 0.9)]);
    }

    #[test]
    fn a_long_line_is_heard_in_parts_and_keeps_its_times() {
        let samples = vec![0.0; 60 * 16_000];
        let mut lengths = Vec::new();
        let mut hearing = |part: &[f32]| {
            lengths.push(part.len() as f64 / SAMPLE_RATE);
            Ok(vec![SpokenWord { text: "x".into(), at: 1.0 }])
        };
        let words = hear_again(&samples, 2.0, 58.0, &mut hearing).unwrap();
        assert_eq!(words[0].at, 3.0);
        assert_eq!(words.len(), lengths.len());
        assert!(words.windows(2).all(|w| w[1].at > w[0].at + 15.0));
        assert!(lengths.iter().all(|l| *l <= HEARING_SECS + 0.1));
        assert!((lengths.iter().sum::<f64>() - 56.0).abs() < 0.01, "every moment is heard once");
    }
}
