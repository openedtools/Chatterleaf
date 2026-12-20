//! One detection, from audio and lines to who said each line. No library and no window here, so
//! tests run it on a fixture recording with the real model.

use anyhow::{anyhow, Result};

use super::apply::{Line, Said};
use super::fbank::RATE;
use super::label::{find_speakers, Measured, Voice};
use super::voice::VoiceModel;

/// A line longer than this is measured on its first part only
const MEASURE_AT_MOST_SECS: f64 = 20.0;

/// How far a detection has got, for the progress bar
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// Reading the recording
    Reading,
    /// Better detection listening, share done from 0 to 1
    Listening(f32),
    /// Lines measured so far, of all
    Measuring(usize, usize),
    /// Putting the voices together
    Grouping,
}

/// What detection heard
#[derive(Debug, Clone)]
pub struct Heard {
    pub lines: Vec<(String, Said)>,
    pub voices: Vec<Option<Voice>>,
}

/// One speaker's lines told apart: the lines of each and their voices
pub type Sides = ([Vec<String>; 2], [Option<Voice>; 2]);

/// Said when the person stops a detection
pub const STOPPED: &str = "Stopped. Nothing was changed.";

/// The part of the recording between two times
pub fn stretch(audio: &[f32], start: f64, end: f64) -> &[f32] {
    let at = |s: f64| ((s.max(0.0) * RATE as f64) as usize).min(audio.len());
    let (a, b) = (at(start), at(end));
    &audio[a..b.max(a)]
}

/// One voiceprint per line (lines too short to measure have none). `progress` may stop the work
/// by returning an error.
pub fn measure(
    audio: &[f32],
    lines: &[Line],
    model: &mut VoiceModel,
    progress: &mut dyn FnMut(Step) -> Result<()>,
) -> Result<Vec<Measured>> {
    let mut out = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        let part = stretch(audio, line.start, line.end.min(line.start + MEASURE_AT_MOST_SECS));
        let print = if part.is_empty() { None } else { model.voiceprint(part)? };
        out.push(Measured {
            secs: line.end - line.start,
            print,
        });
        if i % 5 == 0 || i + 1 == lines.len() {
            progress(Step::Measuring(i + 1, lines.len()))?;
        }
    }
    Ok(out)
}

/// The ordinary way: one voiceprint per line, grouped. `people` is the number the person gave.
pub fn by_lines(
    audio: &[f32],
    lines: &[Line],
    people: Option<usize>,
    model: &mut VoiceModel,
    progress: &mut dyn FnMut(Step) -> Result<()>,
) -> Result<Heard> {
    let measured = measure(audio, lines, model, progress)?;
    progress(Step::Grouping)?;
    let found = find_speakers(&measured, people);
    // Grouping can take a while on long meetings: Stop is heard once more before the result
    progress(Step::Grouping)?;
    Ok(Heard {
        lines: lines
            .iter()
            .zip(found.of_line)
            .map(|(l, who)| (l.id.clone(), Said::Whole(Some(who))))
            .collect(),
        voices: found.voices,
    })
}

/// "This is really two people", the ordinary way: one speaker's lines told apart as two voices.
/// Returns the lines of each, the one who spoke more first, and their voices.
pub fn two_by_lines(audio: &[f32], lines: &[Line], model: &mut VoiceModel, progress: &mut dyn FnMut(Step) -> Result<()>) -> Result<Sides> {
    let measured = measure(audio, lines, model, progress)?;
    progress(Step::Grouping)?;
    let found = find_speakers(&measured, Some(2));
    progress(Step::Grouping)?;
    if found.count != 2 {
        return Err(anyhow!(
            "Only one voice could be heard in these lines. To move a single line, choose another speaker on that line."
        ));
    }
    let spoke = |who: usize| -> f64 {
        lines
            .iter()
            .zip(&found.of_line)
            .filter(|(_, &w)| w == who)
            .map(|(l, _)| l.end - l.start)
            .sum()
    };
    let more = usize::from(spoke(1) > spoke(0));
    let of = |who: usize| -> Vec<String> {
        lines
            .iter()
            .zip(&found.of_line)
            .filter(|(_, &w)| w == who)
            .map(|(l, _)| l.id.clone())
            .collect()
    };
    let mut voices = found.voices;
    voices.resize(2, None);
    Ok(([of(more), of(1 - more)], [voices[more].take(), voices[1 - more].take()]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stretch_never_reaches_outside_the_recording() {
        let audio = vec![0.0f32; RATE * 2];
        assert_eq!(stretch(&audio, 0.5, 1.0).len(), RATE / 2);
        assert_eq!(stretch(&audio, 1.5, 9.0).len(), RATE / 2);
        assert!(stretch(&audio, 3.0, 4.0).is_empty());
        assert!(stretch(&audio, 1.0, 0.5).is_empty());
        assert_eq!(stretch(&audio, -1.0, 0.25).len(), RATE / 4);
    }
}
