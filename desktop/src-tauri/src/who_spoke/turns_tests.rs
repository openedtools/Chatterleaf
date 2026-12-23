//! Better detection on made-up timelines: no model is used, so how well a real one hears is not
//! covered here.

use super::*;
use crate::speech;

const STEP: f64 = 0.1;

/// Who speaks, in order: (people speaking at once, seconds)
fn timeline(parts: &[(&[usize], f64)]) -> Timeline {
    let mut steps = Vec::new();
    for (who, secs) in parts {
        let mut row = [0.05f32; MOST];
        who.iter().for_each(|&w| row[w] = 0.9);
        steps.extend(vec![row; (secs / STEP).round() as usize]);
    }
    Timeline { step_secs: STEP, steps }
}

struct Given(Timeline);
impl Listener for Given {
    fn listen(&mut self, _: &[f32], progress: &mut dyn FnMut(f32) -> Result<()>) -> Result<Timeline> {
        progress(1.0)?;
        Ok(self.0.clone())
    }
}

/// Hears the given words, one each half second from the start of what it is given
struct Words(&'static str);
impl Engine for Words {
    fn model_id(&self) -> &str {
        "words"
    }
    fn transcribe(&mut self, _: &[f32], _: Option<&str>) -> Result<Transcript> {
        let pieces = self.0.split_whitespace().enumerate().map(|(i, w)| speech::Piece {
            start_s: i as f32 * 0.5,
            end_s: i as f32 * 0.5 + 0.4,
            text: w.into(),
        });
        Ok(Transcript {
            text: self.0.into(),
            pieces: pieces.collect(),
            ..Default::default()
        })
    }
}

fn line(id: &str, text: &str, start: f64, end: f64) -> Line {
    Line {
        id: id.into(),
        text: text.into(),
        start,
        end,
        keep_whole: false,
    }
}

/// `voices[k]`: the direction the k-th stretch measured points in
fn detect(t: Timeline, lines: &[Line], people: Option<usize>, hear: Option<&mut dyn Engine>, voices: &[[f32; 3]]) -> Option<Heard> {
    let audio = vec![0.0; (t.steps.len() as f64 * STEP * 16_000.0) as usize];
    let mut voices = voices.iter();
    let mut print = |_: &[f32]| Ok(voices.next().map(|v| unit(v.to_vec())));
    by_turns(&audio, lines, people, &mut Given(t), hear, &mut print, &mut |_| Ok(())).unwrap()
}

const APART: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn pieces(h: &Heard, at: usize) -> Vec<(&str, usize)> {
    match &h.lines[at].1 {
        Said::Split(p) => p.iter().map(|p| (p.text.as_str(), p.voice)).collect(),
        whole => panic!("not cut: {whole:?}"),
    }
}

#[test]
fn a_line_holding_two_voices_becomes_two_with_the_right_words_in_each() {
    // Columns 3 and 1 of the model: numbered 0 and 1 by who speaks first in the lines
    let t = timeline(&[(&[3], 1.5), (&[1], 1.5)]);
    let l = [line("a", "Shall we start? Yes, let's go.", 0.0, 3.0)];
    let h = detect(t, &l, None, Some(&mut Words("shall we start yes let's go")), &APART).unwrap();
    assert_eq!(pieces(&h, 0), [("Shall we start?", 0), ("Yes, let's go.", 1)]);
    let Said::Split(p) = &h.lines[0].1 else { unreachable!() };
    assert_eq!((p[0].start, p[1].end), (0.0, 3.0));
    assert_eq!(p[0].end, p[1].start);
    assert!((p[0].end - 1.45).abs() < 1e-6, "{p:?}");
    assert_eq!(h.voices.len(), 2);
}

#[test]
fn words_the_second_hearing_missed_stay_in_their_place_and_none_is_lost() {
    let t = timeline(&[(&[0], 2.0), (&[1], 2.0)]);
    let text = "The pond needs a new liner. Agreed, by spring then.";
    let l = [line("a", text, 0.0, 4.0)];
    let h = detect(t, &l, None, Some(&mut Words("the pond needs new agreed by spring")), &APART).unwrap();
    let said = pieces(&h, 0);
    assert_eq!(said.iter().map(|p| p.0).collect::<Vec<_>>().join(" "), text);
    assert_eq!(said.len(), 2);
}

#[test]
fn a_line_stays_whole_when_edited_heard_too_differently_or_never_heard_again() {
    let t = || timeline(&[(&[0], 2.0), (&[1], 1.0)]);
    let l = line("a", "Shall we start? Yes, let's go.", 0.0, 3.0);
    let edited = Line {
        keep_whole: true,
        ..l.clone()
    };
    let whole = |h: Heard| assert_eq!(h.lines[0].1, Said::Whole(Some(0)));
    whole(detect(t(), &[edited], None, Some(&mut Words("shall we start yes let's go")), &APART).unwrap());
    whole(
        detect(
            t(),
            std::slice::from_ref(&l),
            None,
            Some(&mut Words("something else was heard")),
            &APART,
        )
        .unwrap(),
    );
    whole(detect(t(), &[l], None, None, &APART).unwrap());
}

#[test]
fn a_moment_of_somebody_else_does_not_cut_a_line_and_overlap_shows_one_person() {
    let t = timeline(&[(&[0], 1.0), (&[1], 0.2), (&[0], 0.8), (&[0, 1], 1.0)]);
    let l = [line("a", "one two three four five six", 0.0, 3.0)];
    let h = detect(t, &l, None, Some(&mut Words("one two three four five six")), &APART).unwrap();
    assert_eq!(h.lines[0].1, Said::Whole(Some(0)));
}

#[test]
fn a_count_given_joins_the_voices_most_alike_and_none_is_invented() {
    let t = || timeline(&[(&[0], 2.0), (&[1], 2.0), (&[2], 2.0)]);
    let l = [line("a", "a", 0.0, 2.0), line("b", "b", 2.0, 4.0), line("c", "c", 4.0, 6.0)];
    let who = |h: &Heard| h.lines.iter().map(|(_, s)| s.clone()).collect::<Vec<_>>();
    let of = |n: [usize; 3]| n.map(|n| Said::Whole(Some(n))).to_vec();
    // The first and the last sound alike
    let alike = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.9, 0.0, 0.1]];
    let two = detect(t(), &l, Some(2), None, &alike).unwrap();
    assert_eq!(who(&two), of([0, 1, 0]));
    assert_eq!(two.voices[0].as_ref().unwrap().1, 2, "remembered from both");
    assert_eq!(who(&detect(t(), &l, Some(5), None, &alike).unwrap()), of([0, 1, 2]));
    assert!(
        detect(t(), &l, Some(9), None, &alike).is_none(),
        "more than it can follow: the ordinary way"
    );
}

#[test]
fn nobody_heard_is_nobody_and_stop_ends_it() {
    let l = [line("a", "a", 0.0, 1.0)];
    let h = detect(timeline(&[(&[], 1.0)]), &l, None, None, &APART).unwrap();
    assert_eq!(h.lines[0].1, Said::Whole(None));
    let mut print = |_: &[f32]| Ok(None);
    let mut stop = |_: Step| Err(anyhow::anyhow!(super::super::detect::STOPPED));
    let r = by_turns(
        &[0.0; 16_000],
        &l,
        None,
        &mut Given(timeline(&[(&[0], 1.0)])),
        None,
        &mut print,
        &mut stop,
    );
    assert_eq!(r.unwrap_err().to_string(), super::super::detect::STOPPED);
}
