//! From "how likely is each voice, every 10 ms" to "who said these words" (plan Phase Z).

use super::turns::{FRAMES_PER_SEC, MAX_VOICES};
use ndarray::Array2;

/// Below this a voice is not speaking.
const SPEAKING: f32 = 0.5;
/// A turn shorter than this is not a turn of its own: a breath, or the end of a word.
const SHORTEST_TURN_SECS: f64 = 0.3;

/// One person to every moment of the recording.
pub struct Timeline {
    /// Who holds the floor, per 10 ms. `None` while nobody speaks.
    floor: Vec<Option<usize>>,
    /// Who is heard at all, per 10 ms, one bit for each voice.
    heard: Vec<u8>,
}

/// A stretch of one line and who speaks in it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Turn {
    pub start: f64,
    pub end: f64,
    pub voice: usize,
}

/// A word and when it is said, in seconds from the start of the recording.
#[derive(Debug, Clone, PartialEq)]
pub struct SpokenWord {
    pub text: String,
    pub at: f64,
}

/// Part of a line's text that one person said.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub text: String,
    pub start: f64,
    pub end: f64,
    pub voice: usize,
}

impl Timeline {
    pub fn new(likely: &Array2<f32>) -> Self {
        let mut floor: Vec<Option<usize>> = Vec::with_capacity(likely.nrows());
        let mut heard = Vec::with_capacity(likely.nrows());
        let mut since = [0usize; MAX_VOICES];
        for (t, row) in likely.rows().into_iter().enumerate() {
            let mut now = 0u8;
            for (voice, &p) in row.iter().enumerate() {
                if p > SPEAKING {
                    if heard.last().map_or(true, |before: &u8| before & (1 << voice) == 0) {
                        since[voice] = t;
                    }
                    now |= 1 << voice;
                }
            }
            // While people talk over each other, the one who had the floor keeps it
            let holder = floor.last().copied().flatten().filter(|&v| now & (1 << v) != 0);
            floor.push(holder.or_else(|| (0..MAX_VOICES).filter(|v| now & (1 << v) != 0).min_by_key(|&v| since[v])));
            heard.push(now);
        }
        Self { floor, heard }
    }

    /// The voices heard anywhere, in the order they first speak.
    pub fn voices(&self) -> Vec<usize> {
        let mut order = Vec::new();
        for voice in self.floor.iter().flatten() {
            if !order.contains(voice) {
                order.push(*voice);
            }
        }
        order
    }

    /// Stretches (in seconds) where this voice speaks alone, longest first.
    pub fn alone(&self, voice: usize) -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = runs(&self.heard).filter(|r| r.2 == 1 << voice).map(|(a, b, _)| (secs(a), secs(b))).collect();
        out.sort_by(|a, b| (b.1 - b.0).total_cmp(&(a.1 - a.0)));
        out
    }

    /// Everything `from` said is now said by `into`.
    pub fn same_person(&mut self, from: usize, into: usize) {
        for voice in self.floor.iter_mut().flatten() {
            if *voice == from {
                *voice = into;
            }
        }
        for heard in &mut self.heard {
            if *heard & (1 << from) != 0 {
                *heard = *heard & !(1 << from) | 1 << into;
            }
        }
    }

    /// The turns in a line, covering it from start to end. Empty when nobody is heard in it.
    pub fn turns(&self, start: f64, end: f64) -> Vec<Turn> {
        let (a, b) = (frame(start).min(self.floor.len()), frame(end).min(self.floor.len()));
        let mut turns: Vec<Turn> = runs(&self.floor[a..b.max(a)])
            .filter_map(|(from, to, voice)| voice.map(|voice| Turn { start: secs(a + from), end: secs(a + to), voice }))
            .collect();
        // The shortest go first, so one long turn is never worn away from both ends
        loop {
            join_neighbours(&mut turns);
            let shortest = (0..turns.len()).min_by(|&x, &y| (turns[x].end - turns[x].start).total_cmp(&(turns[y].end - turns[y].start)));
            match shortest {
                Some(i) if turns.len() > 1 && turns[i].end - turns[i].start < SHORTEST_TURN_SECS => {
                    turns.remove(i);
                }
                _ => break,
            }
        }
        // A pause belongs to whoever spoke before it
        if let (Some(first), Some(last)) = (turns.first().copied(), turns.len().checked_sub(1)) {
            turns[0].start = start.min(first.start);
            for i in 0..last {
                turns[i].end = turns[i + 1].start;
            }
            turns[last].end = end.max(turns[last].end);
        }
        turns
    }

    /// Who speaks for most of a line, or the nearest person when nobody is heard in it.
    pub fn mostly(&self, start: f64, end: f64) -> Option<usize> {
        let (a, b) = (frame(start).min(self.floor.len()), frame(end).min(self.floor.len()));
        let mut spoke = [0usize; MAX_VOICES];
        for heard in &self.heard[a..b.max(a)] {
            for (voice, count) in spoke.iter_mut().enumerate() {
                *count += usize::from(heard & (1 << voice) != 0);
            }
        }
        let most = (0..MAX_VOICES).max_by_key(|&v| (spoke[v], MAX_VOICES - v)).filter(|&v| spoke[v] > 0);
        most.or_else(|| {
            let before = self.floor[..a].iter().rposition(Option::is_some);
            let after = self.floor[a..].iter().position(Option::is_some).map(|i| a + i);
            let nearest = match (before, after) {
                (Some(x), Some(y)) => Some(if a - x <= y - a { x } else { y }),
                (x, y) => x.or(y),
            };
            nearest.and_then(|i| self.floor[i])
        })
    }
}

fn frame(secs: f64) -> usize {
    (secs.max(0.0) * FRAMES_PER_SEC as f64).round() as usize
}

fn secs(frame: usize) -> f64 {
    frame as f64 / FRAMES_PER_SEC as f64
}

/// Runs of the same value: where each starts, where it ends, and the value.
fn runs<T: Copy + PartialEq>(values: &[T]) -> impl Iterator<Item = (usize, usize, T)> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        let value = *values.get(at)?;
        let from = at;
        while values.get(at) == Some(&value) {
            at += 1;
        }
        Some((from, at, value))
    })
}

fn join_neighbours(turns: &mut Vec<Turn>) {
    turns.dedup_by(|next, before| {
        let same = next.voice == before.voice;
        if same {
            before.end = next.end;
        }
        same
    });
}

/// Letters and digits only, so "Pond," and "pond" are the same word.
fn plain(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// When each word of a line was said. The line's own words are kept; `heard` is the same audio
/// transcribed again, with times. `None` when the two are too different to trust.
fn word_times(words: &[&str], heard: &[SpokenWord], start: f64, end: f64) -> Option<Vec<f64>> {
    let (a, b): (Vec<String>, Vec<String>) = (words.iter().map(|w| plain(w)).collect(), heard.iter().map(|w| plain(&w.text)).collect());
    // The longest run of words both have in common, in order
    let mut best = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            best[i][j] = if !a[i].is_empty() && a[i] == b[j] { best[i + 1][j + 1] + 1 } else { best[i + 1][j].max(best[i][j + 1]) };
        }
    }
    if (best[0][0] as usize) * 2 < words.len() {
        return None;
    }
    let mut times: Vec<Option<f64>> = vec![None; words.len()];
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if !a[i].is_empty() && a[i] == b[j] {
            // A little before the end, so a last word never makes a line of no length
            times[i] = Some(heard[j].at.min(end - 0.1).max(start));
            i += 1;
            j += 1;
        } else if best[i + 1][j] >= best[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    // A word heard differently is placed between the ones around it
    let known: Vec<usize> = (0..times.len()).filter(|&i| times[i].is_some()).collect();
    Some((0..times.len()).map(|i| {
        times[i].unwrap_or_else(|| {
            let before = known.iter().rev().find(|&&k| k < i).map_or((-1.0, start), |&k| (k as f64, times[k].unwrap()));
            let after = known.iter().find(|&&k| k > i).map_or((times.len() as f64, end), |&k| (k as f64, times[k].unwrap()));
            before.1 + (after.1 - before.1) * (i as f64 - before.0) / (after.0 - before.0)
        })
    }).collect())
}

/// Cuts a line where the speaker changes, so each piece is one person's words. `None` when the
/// words cannot be placed or all belong to one person; the line then stays whole.
pub fn split_line(text: &str, start: f64, end: f64, turns: &[Turn], heard: &[SpokenWord]) -> Option<Vec<Piece>> {
    if turns.len() < 2 {
        return None;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let times = word_times(&words, heard, start, end)?;
    let voice_at = |t: f64| turns.iter().rev().find(|turn| t >= turn.start).unwrap_or(&turns[0]).voice;
    let mut pieces: Vec<Piece> = Vec::new();
    for (word, &at) in words.iter().zip(&times) {
        let voice = voice_at(at);
        match pieces.last_mut() {
            Some(piece) if piece.voice == voice => {
                piece.text.push(' ');
                piece.text.push_str(word);
            }
            _ => {
                if let Some(before) = pieces.last_mut() {
                    before.end = at;
                }
                pieces.push(Piece { text: word.to_string(), start: at, end, voice });
            }
        }
    }
    if pieces.len() < 2 {
        return None;
    }
    pieces[0].start = start;
    Some(pieces)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A timeline from stretches of (from, to, voice) in seconds.
    fn timeline(len: f64, stretches: &[(f64, f64, usize)]) -> Timeline {
        let mut likely = Array2::zeros((frame(len), MAX_VOICES));
        for &(from, to, voice) in stretches {
            for t in frame(from)..frame(to) {
                likely[[t, voice]] = 0.9;
            }
        }
        Timeline::new(&likely)
    }

    fn said(words: &[(&str, f64)]) -> Vec<SpokenWord> {
        words.iter().map(|(text, at)| SpokenWord { text: text.to_string(), at: *at }).collect()
    }

    #[test]
    fn a_line_holding_two_voices_becomes_two_lines_with_the_right_words() {
        let t = timeline(10.0, &[(1.0, 3.0, 0), (3.2, 5.0, 1)]);
        let turns = t.turns(1.0, 5.0);
        assert_eq!(turns.iter().map(|t| t.voice).collect::<Vec<_>>(), [0, 1]);
        let heard = said(&[("shall", 1.0), ("we", 1.4), ("dig", 1.8), ("the", 2.2), ("pond", 2.6), ("yes", 3.3), ("on", 3.9), ("monday", 4.3)]);
        let pieces = split_line("Shall we dig the pond? Yes, on Monday.", 1.0, 5.0, &turns, &heard).unwrap();
        assert_eq!(pieces, [
            Piece { text: "Shall we dig the pond?".into(), start: 1.0, end: 3.3, voice: 0 },
            Piece { text: "Yes, on Monday.".into(), start: 3.3, end: 5.0, voice: 1 },
        ]);
    }

    #[test]
    fn no_word_is_lost_or_changed_when_the_second_hearing_differs() {
        let t = timeline(10.0, &[(0.0, 4.0, 0), (4.0, 8.0, 1)]);
        let text = "We need  two benches, I think. Robin said three.";
        let heard = said(&[("we", 0.2), ("need", 0.6), ("too", 1.0), ("benches", 1.6), ("think", 3.0), ("robin", 4.4), ("says", 5.0), ("three", 6.0)]);
        let pieces = split_line(text, 0.0, 8.0, &t.turns(0.0, 8.0), &heard).unwrap();
        assert_eq!(pieces.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["We need two benches, I think.", "Robin said three."]);
    }

    #[test]
    fn a_last_word_timed_past_the_end_still_has_length() {
        let t = timeline(5.0, &[(0.0, 3.5, 0), (3.5, 4.1, 1)]);
        let pieces = split_line("one two", 0.0, 4.0, &t.turns(0.0, 4.0), &said(&[("one", 1.0), ("two", 4.08)])).unwrap();
        assert!(pieces[1].end > pieces[1].start);
    }

    #[test]
    fn a_line_heard_quite_differently_is_left_whole() {
        let t = timeline(8.0, &[(0.0, 4.0, 0), (4.0, 8.0, 1)]);
        let turns = t.turns(0.0, 8.0);
        assert_eq!(split_line("one two three four five", 0.0, 8.0, &turns, &said(&[("six", 1.0), ("one", 5.0)])), None);
        assert_eq!(split_line("", 0.0, 8.0, &turns, &[]), None);
        assert_eq!(split_line("one two", 0.0, 8.0, &turns, &said(&[("one", 1.0), ("two", 2.0)])), None, "all one person's words");
    }

    #[test]
    fn talking_over_someone_does_not_take_the_floor() {
        let t = timeline(6.0, &[(0.0, 5.0, 0), (2.0, 2.6, 1)]);
        assert_eq!(t.turns(0.0, 5.0).len(), 1);
        let t = timeline(6.0, &[(0.0, 3.0, 0), (2.0, 5.0, 1)]);
        assert_eq!(t.turns(0.0, 5.0)[1], Turn { start: 3.0, end: 5.0, voice: 1 }, "the next person has it once the first stops");
    }

    #[test]
    fn a_blip_is_not_a_turn_and_turns_cover_the_whole_line() {
        let t = timeline(10.0, &[(1.0, 3.0, 0), (3.0, 3.1, 1), (3.1, 5.0, 0), (6.0, 8.0, 2)]);
        assert_eq!(t.turns(0.5, 9.0), [Turn { start: 0.5, end: 6.0, voice: 0 }, Turn { start: 6.0, end: 9.0, voice: 2 }]);
        assert!(t.turns(9.0, 10.0).is_empty());
        assert!(t.turns(50.0, 60.0).is_empty(), "past the end of the audio");
    }

    #[test]
    fn a_whole_line_goes_to_whoever_speaks_most_or_is_nearest() {
        let t = timeline(20.0, &[(1.0, 2.0, 3), (2.0, 5.0, 1), (15.0, 16.0, 2)]);
        assert_eq!(t.mostly(1.0, 5.0), Some(1));
        assert_eq!(t.mostly(6.0, 7.0), Some(1), "nobody is heard: the nearest");
        assert_eq!(t.mostly(13.0, 14.0), Some(2));
        assert_eq!(timeline(5.0, &[]).mostly(0.0, 5.0), None);
        assert_eq!(t.voices(), [3, 1, 2]);
    }

    #[test]
    fn joined_voices_are_one_person_everywhere() {
        let mut t = timeline(10.0, &[(0.0, 2.0, 0), (2.0, 4.0, 1), (5.0, 7.0, 2)]);
        t.same_person(1, 0);
        assert_eq!(t.voices(), [0, 2]);
        assert_eq!(t.turns(0.0, 4.0).len(), 1);
        assert_eq!(t.alone(0), [(0.0, 4.0)]);
        assert!(t.alone(1).is_empty());
    }
}
