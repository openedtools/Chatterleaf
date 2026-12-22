//! Better detection: who speaks from moment to moment, and lines cut where the speaker changes
//! (plan Phase Z).
//!
//! NVIDIA's Nemotron-3-Diarization describes its answer as one row per short, even step of time
//! with up to eight people, each a probability of speaking then, a person keeping one column from
//! start to end. That is `Timeline` here. `Listener` is whatever makes one from a recording.
//!
//! NOT CONNECTED YET: the file pinned in `speaker-models.json` is this project's own conversion,
//! its inputs and outputs are described nowhere public, and it was not on the computer this was
//! written on. So there is no `Listener` for it, the app does not offer the download, and
//! detection uses the ordinary way. What is here is proved with made-up timelines only.

use std::collections::HashMap;

use anyhow::Result;

use super::apply::{Line, Piece, Said};
use super::detect::{stretch, Heard, Step};
use super::label::{Voice, ANCHOR_SECS};
use super::voice::{dot, unit};
use crate::speech::{Engine, Transcript};

/// The most people the model follows
pub const MOST: usize = 8;
/// From this probability a person counts as speaking
const SPEAKING: f32 = 0.5;
/// Someone else's words inside a line shorter than this do not cut it
const SHORTEST_TURN: f64 = 0.4;
/// The second hearing has to agree with this share of the line's words, or the line stays whole
const AGREE: f64 = 0.6;
/// The sound around a line that is heard with it, so its first and last words are whole
const AROUND: f64 = 0.2;
/// A voice is remembered from at most this much of a person's speech
const MOST_STRETCHES: usize = 40;

/// How likely each person is to be speaking, step by step
#[derive(Debug, Clone, PartialEq)]
pub struct Timeline {
    pub step_secs: f64,
    pub steps: Vec<[f32; MOST]>,
}

/// Hears a whole recording (16 kHz) and tells who speaks when. `progress` is given the share
/// done, and may stop the work by returning an error.
pub trait Listener {
    fn listen(&mut self, audio: &[f32], progress: &mut dyn FnMut(f32) -> Result<()>) -> Result<Timeline>;
}

impl Timeline {
    fn steps_in(&self, start: f64, end: f64) -> &[[f32; MOST]] {
        let at = |s: f64| ((s.max(0.0) / self.step_secs) as usize).min(self.steps.len());
        let from = at(start);
        // A word shorter than a step still has the step it falls in
        let to = at(end + self.step_secs * 0.999).max((from + 1).min(self.steps.len()));
        &self.steps[from..to]
    }

    /// Who speaks for most of a stretch, or None when nobody does. Where people talk over each
    /// other it is the one heard for longer, then the surer one.
    fn main_voice(&self, start: f64, end: f64) -> Option<usize> {
        let mut time = [0f32; MOST];
        for step in self.steps_in(start, end) {
            for (t, &p) in time.iter_mut().zip(step) {
                if p >= SPEAKING {
                    *t += 1.0 + p * 1e-3;
                }
            }
        }
        let mut best = None;
        for (who, &t) in time.iter().enumerate() {
            if t > 0.0 && best.is_none_or(|b: usize| t > time[b]) {
                best = Some(who);
            }
        }
        best
    }

    /// The stretches where one person speaks and nobody else does, longest first
    fn alone(&self, who: usize) -> Vec<(f64, f64)> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (i, step) in self.steps.iter().enumerate() {
            let only = step.iter().enumerate().all(|(w, &p)| (p >= SPEAKING) == (w == who));
            match out.last_mut() {
                Some(last) if only && last.1 == i => last.1 = i + 1,
                _ if only => out.push((i, i + 1)),
                _ => {}
            }
        }
        out.sort_by_key(|(a, b)| std::cmp::Reverse(b - a));
        out.into_iter()
            .map(|(a, b)| (a as f64 * self.step_secs, b as f64 * self.step_secs))
            .collect()
    }

    /// Joins the columns of voices that are one person: `into[who]` is the column to keep
    fn joined(&self, into: &[usize; MOST]) -> Timeline {
        let steps = self.steps.iter().map(|step| {
            let mut row = [0f32; MOST];
            for (who, &p) in step.iter().enumerate() {
                row[into[who]] = row[into[who]].max(p);
            }
            row
        });
        Timeline {
            step_secs: self.step_secs,
            steps: steps.collect(),
        }
    }
}

/// A word as it is compared: letters and digits only, small
fn plain(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// When each of a line's own words was said, from a second hearing of the line: words both have
/// take the heard time, the ones between share the time between. None when the two differ too much.
/// Times count from the start of what was heard.
fn word_times(words: &[&str], heard: &Transcript, length: f64) -> Option<Vec<(f64, f64)>> {
    let own: Vec<String> = words.iter().map(|w| plain(w)).collect();
    let other: Vec<(String, f64, f64)> = heard
        .pieces
        .iter()
        .map(|p| (plain(&p.text), f64::from(p.start_s), f64::from(p.end_s)))
        .filter(|(w, ..)| !w.is_empty())
        .collect();
    let (n, m) = (own.len(), other.len());
    // The longest run of words in the same order in both
    let mut common = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            common[i][j] = if !own[i].is_empty() && own[i] == other[j].0 {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }
    if n == 0 || f64::from(common[0][0]) < AGREE * n.max(m) as f64 {
        return None;
    }
    let mut times: Vec<Option<(f64, f64)>> = vec![None; n];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if !own[i].is_empty() && own[i] == other[j].0 {
            times[i] = Some((other[j].1, other[j].2.max(other[j].1)));
            i += 1;
            j += 1;
        } else if common[i + 1][j] >= common[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(n);
    let mut i = 0;
    while i < n {
        if let Some(t) = times[i] {
            out.push(t);
            i += 1;
            continue;
        }
        let gap = times[i..].iter().take_while(|t| t.is_none()).count();
        let from = out.last().map_or(0.0, |t| t.1);
        let to = times.get(i + gap).copied().flatten().map_or(length, |t| t.0).max(from);
        let each = (to - from) / gap as f64;
        out.extend((0..gap).map(|k| (from + each * k as f64, from + each * (k + 1) as f64)));
        i += gap;
    }
    Some(out)
}

/// Cuts a line where the speaker changes. `times` are its words' times in the recording. The words
/// come out as they went in, in order; None when one person said them all.
fn cut(line: &Line, words: &[&str], times: &[(f64, f64)], timeline: &Timeline) -> Option<Vec<Piece>> {
    let mut who: Vec<Option<usize>> = times.iter().map(|&(a, b)| timeline.main_voice(a, b)).collect();
    // Words nobody is heard at belong with the word before them, or the first one heard
    let first = who.iter().flatten().next().copied()?;
    let mut last = first;
    for w in &mut who {
        last = *w.get_or_insert(last);
    }
    let mut runs: Vec<(usize, usize, usize)> = Vec::new();
    for (i, w) in who.iter().flatten().enumerate() {
        match runs.last_mut() {
            Some(run) if run.2 == *w => run.1 = i + 1,
            _ => runs.push((i, i + 1, *w)),
        }
    }
    // A moment too short to be a turn goes to whoever speaks around it, the shortest first
    let secs = |run: &(usize, usize, usize)| times[run.1 - 1].1 - times[run.0].0;
    while runs.len() > 1 {
        let (at, short) = runs
            .iter()
            .enumerate()
            .map(|(i, r)| (i, secs(r)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .expect("more than one run");
        if short >= SHORTEST_TURN {
            break;
        }
        let beside = match (at.checked_sub(1), at + 1 < runs.len()) {
            (Some(before), true) if secs(&runs[before]) >= secs(&runs[at + 1]) => before,
            (Some(before), false) => before,
            _ => at + 1,
        };
        runs[at].2 = runs[beside].2;
        runs.dedup_by(|next, run| {
            let same = next.2 == run.2;
            if same {
                run.1 = next.1;
            }
            same
        });
    }
    if runs.len() < 2 {
        return None;
    }
    // Each cut falls between the two words, inside the line, and times never go backwards
    let mut edges = vec![line.start];
    for pair in runs.windows(2) {
        let between = (times[pair[0].1 - 1].1 + times[pair[1].0].0) / 2.0;
        edges.push(between.clamp(*edges.last().expect("starts with one"), line.end));
    }
    edges.push(line.end);
    let pieces = runs.iter().zip(edges.windows(2)).map(|(&(a, b, voice), edge)| Piece {
        text: words[a..b].join(" "),
        start: edge[0],
        end: edge[1],
        voice,
    });
    Some(pieces.collect())
}

/// Measures the voice of a stretch of speech
pub type Print<'a> = &'a mut dyn FnMut(&[f32]) -> Result<Option<Vec<f32>>>;

/// A person's voice, from the stretches where they speak alone
fn voice_of(audio: &[f32], timeline: &Timeline, who: usize, print: Print) -> Result<Option<Voice>> {
    let stretches = timeline.alone(who);
    let long = stretches.iter().take_while(|(a, b)| b - a >= ANCHOR_SECS).count();
    // Without one long stretch, the longest there is
    let mut prints = Vec::new();
    for &(a, b) in stretches.iter().take(long.clamp(1, MOST_STRETCHES)) {
        prints.extend(print(stretch(audio, a, b.min(a + 20.0)))?);
    }
    let Some(width) = prints.first().map(Vec::len) else {
        return Ok(None);
    };
    let mut sum = vec![0f32; width];
    for p in &prints {
        sum.iter_mut().zip(p).for_each(|(s, v)| *s += v);
    }
    Ok(Some((unit(sum), prints.len())))
}

/// Better detection. `hear` is the model that hears a line again for its words' times (Parakeet);
/// without it every line stays whole. None when it cannot follow as many people as were given:
/// the caller then uses the ordinary way. Fewer people than given may come out; none is invented.
pub fn by_turns(
    audio: &[f32],
    lines: &[Line],
    people: Option<usize>,
    listener: &mut dyn Listener,
    mut hear: Option<&mut dyn Engine>,
    print: Print,
    progress: &mut dyn FnMut(Step) -> Result<()>,
) -> Result<Option<Heard>> {
    if people.is_some_and(|p| p > MOST) {
        return Ok(None);
    }
    let mut timeline = listener.listen(audio, &mut |share| progress(Step::Listening(share)))?;
    let speaks = |t: &Timeline, who: usize| t.steps.iter().any(|s| s[who] >= SPEAKING);
    let mut voices: Vec<Option<Voice>> = vec![None; MOST];
    let mut there: Vec<usize> = (0..MOST).filter(|&w| speaks(&timeline, w)).collect();
    for &who in &there {
        voices[who] = voice_of(audio, &timeline, who, print)?;
        progress(Step::Grouping)?;
    }

    // More voices than people: the two most alike are one person, until the count fits
    let mut into: [usize; MOST] = std::array::from_fn(|i| i);
    while people.is_some_and(|p| there.len() > p.max(1)) {
        let mut best: Option<(usize, usize, f32)> = None;
        for (i, &a) in there.iter().enumerate() {
            for &b in &there[i + 1..] {
                if let (Some(va), Some(vb)) = (&voices[a], &voices[b]) {
                    let like = dot(&va.0, &vb.0);
                    if best.is_none_or(|x| like > x.2) {
                        best = Some((a, b, like));
                    }
                }
            }
        }
        // Voices that could not be measured are not joined by guessing
        let Some((keep, gone, _)) = best else { break };
        for w in into.iter_mut().filter(|w| **w == gone) {
            *w = keep;
        }
        let (a, b) = (voices[keep].take().expect("measured"), voices[gone].take().expect("measured"));
        let both = a.0.iter().zip(&b.0).map(|(x, y)| x * a.1 as f32 + y * b.1 as f32).collect();
        voices[keep] = Some((unit(both), a.1 + b.1));
        there.retain(|&w| w != gone);
    }
    timeline = timeline.joined(&into);

    let mut heard = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        progress(Step::Measuring(i + 1, lines.len()))?;
        let mut said = Said::Whole(timeline.main_voice(line.start, line.end));
        let several = (0..MOST)
            .filter(|&w| timeline.steps_in(line.start, line.end).iter().any(|s| s[w] >= SPEAKING))
            .count()
            > 1;
        if let (true, false, Some(engine)) = (several, line.keep_whole, hear.as_deref_mut()) {
            let from = (line.start - AROUND).max(0.0);
            let part = stretch(audio, from, line.end + AROUND);
            // A hearing that fails leaves the line whole; it is not worth the whole detection
            let again = engine
                .transcribe(part, None)
                .inspect_err(|e| eprintln!("speakers: a line was not heard again: {e:#}"))
                .unwrap_or_default();
            let words: Vec<&str> = line.text.split_whitespace().collect();
            if let Some(mut times) = word_times(&words, &again, line.end - from) {
                times.iter_mut().for_each(|t| *t = (t.0 + from, t.1 + from));
                if let Some(pieces) = cut(line, &words, &times, &timeline) {
                    said = Said::Split(pieces);
                }
            }
        }
        heard.push((line.id.clone(), said));
    }

    // People are numbered in the order they first speak in the lines
    let mut order: HashMap<usize, usize> = HashMap::new();
    let mut number = |who: usize| {
        let next = order.len();
        *order.entry(who).or_insert(next)
    };
    for (_, said) in &mut heard {
        match said {
            Said::Whole(who) => *who = who.map(&mut number),
            Said::Split(pieces) => pieces.iter_mut().for_each(|p| p.voice = number(p.voice)),
        }
    }
    let mut numbered = vec![None; order.len()];
    for (who, n) in order {
        numbered[n] = voices[who].take();
    }
    Ok(Some(Heard {
        lines: heard,
        voices: numbered,
    }))
}

#[cfg(test)]
#[path = "turns_tests.rs"]
mod tests;
