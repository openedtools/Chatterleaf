//! From one voiceprint per transcript line to a speaker for every line (the ordinary way, without
//! the optional model).
//!
//! The steps and numbers are the earlier app's, except how the number of people is guessed (`group`):
//! 1. What every voice in the recording shares (the room, the microphone) is mostly taken away:
//!    each voiceprint loses 0.8 of the meeting's average.
//! 2. Lines of a second or more are the anchors (all measured lines when none is that long), at
//!    most 800 of them, evenly spread. They are grouped by the tree in `group`, into the number of
//!    people given or guessed.
//! 3. Every measured line then goes to the nearest group's centre, and the centres are worked out
//!    again (from lines of a second or more where a group has any), up to ten times or until
//!    nothing moves. A number the person gave is kept even when a group empties.
//! 4. Lines too short to measure take the speaker before them, else the one after.
//! 5. Speakers are numbered in the order they first speak. Each speaker's remembered voice is the
//!    average of their lines' own voiceprints (before step 1), so it compares across meetings.

use super::group::{distances, Tree};
use super::voice::{dot, unit};

const SHARED_SHARE: f32 = 0.8;
pub const ANCHOR_SECS: f64 = 1.0;
/// People are counted on lines of this length, when there are a few: the longer a line, the more it
/// says about a voice
const COUNTED_SECS: f64 = 2.0;
pub const MOST_PEOPLE: usize = 8;
const MOST_ANCHORS: usize = 800;
const ROUNDS: usize = 10;

/// One line: its length in seconds, and its voiceprint when it could be measured
#[derive(Debug, Clone)]
pub struct Measured {
    pub secs: f64,
    pub print: Option<Vec<f32>>,
}

/// A remembered voice: unit length, and how many lines it was averaged from
pub type Voice = (Vec<f32>, usize);

#[derive(Debug, Clone, PartialEq)]
pub struct Speakers {
    /// Each line's speaker, numbered from 0 by who speaks first
    pub of_line: Vec<usize>,
    pub count: usize,
    /// Each speaker's voice, when any of their lines could be measured
    pub voices: Vec<Option<Voice>>,
}

/// Prints that cannot be trusted (wrong length, not finite, all zero) count as unmeasured
fn checked(lines: &[Measured]) -> Vec<Measured> {
    let width = lines.iter().filter_map(|l| l.print.as_ref()).map(Vec::len).find(|&w| w > 0);
    lines
        .iter()
        .map(|l| Measured {
            secs: if l.secs.is_finite() { l.secs.max(0.0) } else { 0.0 },
            print: l
                .print
                .clone()
                .filter(|p| Some(p.len()) == width && p.iter().all(|v| v.is_finite()) && p.iter().any(|v| *v != 0.0)),
        })
        .collect()
}

fn mean_unit<'a>(prints: impl Iterator<Item = &'a Vec<f32>>, width: usize) -> Vec<f32> {
    let mut sum = vec![0f32; width];
    for p in prints {
        sum.iter_mut().zip(p).for_each(|(s, v)| *s += v);
    }
    unit(sum)
}

fn closest(print: &[f32], centres: &[Vec<f32>]) -> usize {
    let mut best = 0;
    for (i, c) in centres.iter().enumerate().skip(1) {
        // A later centre wins a tie, as the earlier app's max_by does
        if dot(print, c) >= dot(print, &centres[best]) {
            best = i;
        }
    }
    best
}

/// Moves the centres until each sits among its nearest lines
fn settle(prints: &[Vec<f32>], secs: &[f64], mut centres: Vec<Vec<f32>>) -> Vec<Vec<f32>> {
    let Some(width) = prints.first().map(Vec::len) else {
        return centres;
    };
    for _ in 0..ROUNDS {
        let nearest: Vec<usize> = prints.iter().map(|p| closest(p, &centres)).collect();
        let moved: Vec<Vec<f32>> = (0..centres.len())
            .map(|c| {
                let mine: Vec<usize> = (0..prints.len()).filter(|&i| nearest[i] == c).collect();
                let long: Vec<usize> = mine.iter().copied().filter(|&i| secs[i] >= ANCHOR_SECS).collect();
                let from = if long.is_empty() { mine } else { long };
                if from.is_empty() {
                    centres[c].clone()
                } else {
                    mean_unit(from.iter().map(|&i| &prints[i]), width)
                }
            })
            .collect();
        if moved == centres {
            break;
        }
        centres = moved;
    }
    centres
}

/// Finds the speakers. `people` is the number the person gave, if any.
pub fn find_speakers(lines: &[Measured], people: Option<usize>) -> Speakers {
    let lines = checked(lines);
    if lines.is_empty() {
        return Speakers {
            of_line: Vec::new(),
            count: 0,
            voices: Vec::new(),
        };
    }
    let measured: Vec<usize> = (0..lines.len()).filter(|&i| lines[i].print.is_some()).collect();
    if measured.is_empty() {
        return Speakers {
            of_line: vec![0; lines.len()],
            count: 1,
            voices: vec![None],
        };
    }
    let own: Vec<&Vec<f32>> = measured.iter().map(|&i| lines[i].print.as_ref().unwrap()).collect();
    let width = own[0].len();
    let shared = mean_unit_raw(&own, width);
    let centred: Vec<Vec<f32>> = own
        .iter()
        .map(|p| unit(p.iter().zip(&shared).map(|(v, s)| v - SHARED_SHARE * s).collect()))
        .collect();
    // The lines at least this long (their place in `measured`), evenly thinned out when very many
    let lasting = |least: f64| -> Vec<usize> {
        let all: Vec<usize> = (0..measured.len()).filter(|&k| lines[measured[k]].secs >= least).collect();
        let step = all.len().div_ceil(MOST_ANCHORS).max(1);
        all.into_iter().step_by(step).collect()
    };
    let mut anchors = lasting(ANCHOR_SECS);
    if anchors.is_empty() {
        anchors = lasting(0.0);
    }
    let anchor_prints: Vec<Vec<f32>> = anchors.iter().map(|&k| centred[k].clone()).collect();
    let tree = Tree::build(&distances(&anchor_prints), anchor_prints.len());
    let k = match people {
        Some(k) => k.clamp(1, anchor_prints.len()),
        None => {
            // One voice or more is judged on the voiceprints as they are: taking away the shared
            // part would make even one person look spread out
            let long = lasting(COUNTED_SECS);
            let counted = if long.len() < 4 { &anchors } else { &long };
            let raw: Vec<Vec<f32>> = counted.iter().map(|&k| own[k].clone()).collect();
            let table = distances(&raw);
            Tree::build(&table, raw.len()).guess_count(&table, MOST_PEOPLE).min(anchors.len())
        }
    };
    let groups = match people {
        Some(_) => tree.cut(k).into_iter().map(Some).collect(),
        None => tree.cut_to_people(k),
    };
    let k = groups.iter().flatten().max().map_or(1, |m| m + 1);
    let first: Vec<Vec<f32>> = (0..k)
        .map(|g| mean_unit(anchor_prints.iter().zip(&groups).filter(|(_, &x)| x == Some(g)).map(|(p, _)| p), width))
        .collect();
    let secs: Vec<f64> = measured.iter().map(|&i| lines[i].secs).collect();
    let centres = settle(&centred, &secs, first.clone());

    let mut who: Vec<Option<usize>> = vec![None; lines.len()];
    for (k_index, &i) in measured.iter().enumerate() {
        who[i] = Some(closest(&centred[k_index], &centres));
    }
    if people.is_some() && (0..k).any(|g| !who.contains(&Some(g))) {
        // A group emptied while settling: the tree's own k groups are used instead
        for (k_index, &i) in measured.iter().enumerate() {
            who[i] = Some(closest(&centred[k_index], &first));
        }
        for (&k_index, &g) in anchors.iter().zip(&groups) {
            who[measured[k_index]] = g;
        }
    }
    for i in 0..who.len() {
        if who[i].is_none() {
            who[i] = who[..i]
                .iter()
                .rev()
                .flatten()
                .next()
                .copied()
                .or_else(|| who[i + 1..].iter().flatten().next().copied());
        }
    }
    let mut order: Vec<usize> = Vec::new();
    let of_line: Vec<usize> = who
        .into_iter()
        .map(|g| {
            let g = g.unwrap_or(0);
            match order.iter().position(|&o| o == g) {
                Some(n) => n,
                None => {
                    order.push(g);
                    order.len() - 1
                }
            }
        })
        .collect();
    let count = order.len().max(1);
    let voices = (0..count)
        .map(|s| {
            let theirs: Vec<(&Vec<f32>, f64)> = lines
                .iter()
                .zip(&of_line)
                .filter(|(_, &w)| w == s)
                .filter_map(|(l, _)| l.print.as_ref().map(|p| (p, l.secs)))
                .collect();
            let long: Vec<&Vec<f32>> = theirs.iter().filter(|(_, secs)| *secs >= ANCHOR_SECS).map(|(p, _)| *p).collect();
            let from = if long.is_empty() {
                theirs.iter().map(|(p, _)| *p).collect()
            } else {
                long
            };
            let width = from.first()?.len();
            Some((mean_unit(from.iter().copied(), width), from.len()))
        })
        .collect();
    Speakers { of_line, count, voices }
}

/// The plain average (not made unit length): what every voice shares
fn mean_unit_raw(prints: &[&Vec<f32>], width: usize) -> Vec<f32> {
    let mut sum = vec![0f32; width];
    for p in prints {
        sum.iter_mut().zip(p.iter()).for_each(|(s, v)| *s += v);
    }
    let n = prints.len() as f32;
    sum.iter_mut().for_each(|s| *s /= n);
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up meeting: one line per entry of `who`, each a slightly noisy print near that
    /// person's own direction
    fn meeting(who: &[usize], noise: f32, secs: impl Fn(usize) -> f64) -> Vec<Measured> {
        let mut seed = 7u64;
        let mut wobble = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 1000) as f32 / 1000.0 - 0.5
        };
        who.iter()
            .enumerate()
            .map(|(i, &p)| Measured {
                secs: secs(i),
                print: Some(unit((0..16).map(|d| if d == p { 1.0 } else { 0.0 } + noise * wobble()).collect())),
            })
            .collect()
    }

    #[test]
    fn two_people_taking_turns_are_two_speakers_numbered_by_who_speaks_first() {
        let who = [1, 1, 0, 1, 0, 0, 1, 0, 1, 1, 0, 0];
        let found = find_speakers(&meeting(&who, 0.1, |_| 3.0), None);
        assert_eq!(found.count, 2);
        let expected: Vec<usize> = who.iter().map(|&p| usize::from(p == 0)).collect();
        assert_eq!(found.of_line, expected);
        assert!(found.voices.iter().all(Option::is_some));
    }

    #[test]
    fn a_laugh_takes_nobodys_place() {
        // Three people, the second and third a little alike, and two sounds like nobody
        for (odd, seed) in [(vec![40], 0), (vec![40, 70], 1), (vec![5, 90], 2)] {
            let who: Vec<usize> = (0..100).map(|i| if odd.contains(&i) { 9 + i % 4 } else { [0, 1, 0, 2, 0][(i + seed) % 5] }).collect();
            let mut lines = meeting(&who, 0.25, |_| 3.0);
            for (line, _) in lines.iter_mut().zip(&who).filter(|(_, &p)| p == 1 || p == 2) {
                let print = line.print.as_mut().unwrap();
                print[3] += 0.8;
                *print = unit(print.clone());
            }
            let found = find_speakers(&lines, None);
            assert_eq!(found.count, 3);
            let real: Vec<(usize, usize)> = (0..100).filter(|i| !odd.contains(i)).map(|i| (who[i], found.of_line[i])).collect();
            for person in 0..3 {
                let mut theirs: Vec<usize> = real.iter().filter(|r| r.0 == person).map(|r| r.1).collect();
                theirs.dedup();
                assert_eq!(theirs.len(), 1, "one speaker for one person");
            }
            assert_ne!(real.iter().find(|r| r.0 == 1).unwrap().1, real.iter().find(|r| r.0 == 2).unwrap().1);
        }
    }

    #[test]
    fn a_count_given_is_followed_and_one_voice_stays_one() {
        let who = [0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2];
        assert_eq!(find_speakers(&meeting(&who, 0.1, |_| 2.0), Some(3)).count, 3);
        let alone = find_speakers(&meeting(&[0; 6], 0.02, |_| 2.0), None);
        assert_eq!(alone.count, 1);
        assert_eq!(alone.of_line, vec![0; 6]);
    }

    #[test]
    fn short_lines_take_the_speaker_before_them() {
        let mut lines = meeting(&[0, 1, 0, 1], 0.05, |_| 2.0);
        lines.insert(2, Measured { secs: 0.2, print: None });
        lines.insert(0, Measured { secs: 0.2, print: None });
        let found = find_speakers(&lines, Some(2));
        assert_eq!(found.of_line, vec![0, 0, 1, 1, 0, 1]);
    }

    #[test]
    fn nothing_measured_is_one_speaker_and_nothing_is_nothing() {
        let lines = vec![Measured { secs: 1.0, print: None }; 3];
        assert_eq!(find_speakers(&lines, None).of_line, vec![0, 0, 0]);
        assert_eq!(find_speakers(&[], None).count, 0);
        let broken = vec![Measured {
            secs: f64::NAN,
            print: Some(vec![f32::NAN; 4]),
        }];
        assert_eq!(find_speakers(&broken, None).count, 1);
    }
}
