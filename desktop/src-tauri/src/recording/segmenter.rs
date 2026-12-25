//! Cuts 16 kHz mono audio into pieces at pauses, so each piece can be transcribed as soon as the
//! speaker stops. A port of the iPhone's PauseSegmenter (ios/VaultKit RecordingKit), so both apps
//! cut alike: loudness in 30 ms frames against the room's own noise, pieces of 1 to 14 s, and a
//! quick first piece so the person soon sees that it works. When in doubt, sound is passed on: a
//! line too many can be deleted, words never written down are gone.

use crate::speech::audio::SAMPLE_RATE;

/// A stretch of audio to transcribe, with where it starts in the recording
#[derive(Debug, Clone, PartialEq)]
pub struct AudioPiece {
    /// Seconds from the start of the recording (paused time left out)
    pub start: f64,
    pub samples: Vec<f32>,
}

impl AudioPiece {
    pub fn end(&self) -> f64 {
        self.start + self.samples.len() as f64 / SAMPLE_RATE as f64
    }
}

/// 30 ms at 16 kHz
const FRAME: usize = 480;
/// Below this is a microphone with nothing in front of it
const NOTHING: f32 = 0.0006;

#[derive(Debug, Clone)]
pub struct PauseSegmenter {
    /// Silence this long after speech ends a piece
    pub pause_seconds: f64,
    /// Pieces shorter than this wait for more speech (unless the recording ends)
    pub minimum_seconds: f64,
    /// A piece never grows past this, so a long monologue still shows lines
    pub maximum_seconds: f64,
    /// The first piece comes sooner: once there are `first_seconds` since the first word a breath
    /// ends it, and it never waits past `first_maximum_seconds`
    pub first_seconds: f64,
    pub first_pause_seconds: f64,
    pub first_maximum_seconds: f64,

    buffer: Vec<f32>,
    buffer_start: usize,
    consumed: usize,
    /// The room's own loudness: it drops at once to anything quieter and climbs slowly, doubling in
    /// about ten seconds, so a quiet voice never passes for the room
    room: f32,
    /// The loudest frame of the piece so far, and how far a frame stood out from the room
    loudest: f32,
    stood_out: f32,
    silent_frames: usize,
    heard_speech: bool,
    first_done: bool,
    first_frames: usize,
    pending: Vec<f32>,
}

impl Default for PauseSegmenter {
    fn default() -> Self {
        Self {
            pause_seconds: 0.6,
            minimum_seconds: 1.0,
            maximum_seconds: 14.0,
            first_seconds: 2.5,
            first_pause_seconds: 0.2,
            first_maximum_seconds: 8.0,
            buffer: Vec::new(),
            buffer_start: 0,
            consumed: 0,
            room: 0.002,
            loudest: 0.0,
            stood_out: 0.0,
            silent_frames: 0,
            heard_speech: false,
            first_done: false,
            first_frames: 0,
            pending: Vec::new(),
        }
    }
}

fn rms(frame: &[f32]) -> f32 {
    let sum: f32 = frame.iter().map(|s| s * s).sum();
    (sum / frame.len().max(1) as f32).sqrt()
}

fn seconds(samples: usize) -> f64 {
    samples as f64 / SAMPLE_RATE as f64
}

impl PauseSegmenter {
    /// Adds audio; returns any pieces that are now complete.
    pub fn push(&mut self, samples: &[f32]) -> Vec<AudioPiece> {
        self.pending.extend_from_slice(samples);
        let mut out = Vec::new();
        let mut at = 0;
        while self.pending.len() - at >= FRAME {
            let level = rms(&self.pending[at..at + FRAME]);
            self.room = if level < self.room {
                level.max(0.0001)
            } else {
                (self.room * 1.002).min(level)
            };
            self.loudest = self.loudest.max(level);
            self.stood_out = self.stood_out.max(level / self.room);
            let speech = level > (self.room * 2.5).max(NOTHING * 1.5);
            if speech {
                self.heard_speech = true;
                self.silent_frames = 0;
            } else {
                self.silent_frames += 1;
            }
            self.buffer.extend_from_slice(&self.pending[at..at + FRAME]);
            at += FRAME;
            self.consumed += FRAME;
            let length = seconds(self.buffer.len());
            let silence = seconds(self.silent_frames * FRAME);
            let paused = silence >= self.pause_seconds;
            if self.heard_speech && !self.first_done {
                self.first_frames += 1;
            }
            let since_first_word = seconds(self.first_frames * FRAME);
            let first = !self.first_done
                && ((silence >= self.first_pause_seconds && since_first_word >= self.first_seconds)
                    || since_first_word >= self.first_maximum_seconds);
            if self.heard_speech && (first || (paused && length >= self.minimum_seconds) || length >= self.maximum_seconds) {
                out.push(self.cut());
            } else if !self.heard_speech && length >= self.maximum_seconds {
                if self.may_hold_words() {
                    out.push(self.cut());
                } else {
                    self.drop_quiet();
                }
            }
        }
        self.pending.drain(..at);
        out
    }

    /// Whether anything in the piece rose above the room, though not clearly enough to be speech: a
    /// voice only just over a fan. A steady hum varies by far less.
    fn may_hold_words(&self) -> bool {
        self.heard_speech || (self.loudest > NOTHING && self.stood_out > 1.7)
    }

    fn drop_quiet(&mut self) {
        self.buffer_start = self.consumed;
        self.buffer.clear();
        self.loudest = 0.0;
        self.stood_out = 0.0;
    }

    fn cut(&mut self) -> AudioPiece {
        let piece = AudioPiece {
            start: seconds(self.buffer_start),
            samples: std::mem::take(&mut self.buffer),
        };
        self.buffer_start = self.consumed;
        self.heard_speech = false;
        self.first_done = true;
        self.silent_frames = 0;
        self.loudest = 0.0;
        self.stood_out = 0.0;
        piece
    }

    /// The speech gathered so far for the piece not cut yet, for a preview of its words (None
    /// before anyone speaks). The piece itself is unchanged.
    /// Only the newest `most` seconds are given, so a preview stays quick however long the
    /// speech runs.
    pub fn unfinished(&self, most: f64) -> Option<AudioPiece> {
        if !self.heard_speech || self.buffer.is_empty() {
            return None;
        }
        let keep = ((most * SAMPLE_RATE as f64) as usize).min(self.buffer.len());
        let skip = self.buffer.len() - keep;
        Some(AudioPiece {
            start: seconds(self.buffer_start + skip),
            samples: self.buffer[skip..].to_vec(),
        })
    }

    /// The rest, when the recording stops or pauses. Quiet with no speech in it is dropped.
    pub fn flush(&mut self) -> Option<AudioPiece> {
        let pending = std::mem::take(&mut self.pending);
        self.consumed += pending.len();
        self.buffer.extend_from_slice(&pending);
        if !self.may_hold_words() || self.buffer.is_empty() {
            self.drop_quiet();
            return None;
        }
        Some(self.cut())
    }

    /// Seconds of audio taken in so far
    pub fn position(&self) -> f64 {
        seconds(self.consumed + self.pending.len())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A made-up voice: a tone whose loudness wobbles like syllables
    pub(crate) fn voice(secs: f64, loud: f32) -> Vec<f32> {
        let n = (secs * SAMPLE_RATE as f64) as usize;
        (0..n)
            .map(|i| {
                let t = i as f32 / SAMPLE_RATE as f32;
                let syllable = 0.6 + 0.4 * (t * 2.0 * std::f32::consts::PI * 4.0).sin().abs();
                loud * syllable * (t * 2.0 * std::f32::consts::PI * 220.0).sin()
            })
            .collect()
    }

    /// Room noise: a steady hiss at the given level (a cheap repeatable noise)
    pub(crate) fn hum(secs: f64, level: f32) -> Vec<f32> {
        let n = (secs * SAMPLE_RATE as f64) as usize;
        let mut x: u32 = 12345;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                ((x >> 16) as f32 / 32768.0 - 1.0) * level
            })
            .collect()
    }

    fn feed(seg: &mut PauseSegmenter, audio: &[f32]) -> Vec<AudioPiece> {
        // In uneven blocks, as a device delivers them
        let mut out = Vec::new();
        for block in audio.chunks(1234) {
            out.extend(seg.push(block));
        }
        out
    }

    #[test]
    fn speech_still_going_can_be_previewed_without_changing_the_piece() {
        let mut seg = PauseSegmenter::default();
        let mut audio = hum(1.0, 0.001);
        assert!(feed(&mut seg, &audio).is_empty());
        assert!(seg.unfinished(30.0).is_none(), "nobody has spoken");
        audio = voice(2.0, 0.3);
        // Long enough for the first piece to come at its first pause, not yet
        let first = feed(&mut seg, &audio[..SAMPLE_RATE as usize]);
        assert!(first.is_empty());
        let preview = seg.unfinished(30.0).unwrap();
        assert!(preview.samples.len() >= SAMPLE_RATE as usize);
        // Only the newest stretch, ending where the speech is now
        let tail = seg.unfinished(0.5).unwrap();
        assert_eq!(tail.samples.len(), SAMPLE_RATE as usize / 2);
        assert!((tail.end() - preview.end()).abs() < 1e-9);
        let rest = feed(&mut seg, &audio[SAMPLE_RATE as usize..]);
        let mut pieces = rest;
        pieces.extend(feed(&mut seg, &hum(1.5, 0.001)));
        pieces.extend(seg.flush());
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].start, preview.start, "the piece starts where the preview did");
        assert!(pieces[0].samples.starts_with(&preview.samples));
    }

    #[test]
    fn silence_alone_makes_no_pieces() {
        let mut seg = PauseSegmenter::default();
        assert!(feed(&mut seg, &vec![0.0; SAMPLE_RATE as usize * 40]).is_empty());
        assert!(seg.flush().is_none());
    }

    #[test]
    fn the_first_piece_comes_quickly_and_later_ones_end_at_pauses() {
        let mut seg = PauseSegmenter::default();
        let mut audio = hum(1.0, 0.001);
        audio.extend(voice(3.0, 0.3));
        audio.extend(hum(1.0, 0.001));
        audio.extend(voice(4.0, 0.3));
        audio.extend(hum(1.5, 0.001));
        let pieces = feed(&mut seg, &audio);
        assert_eq!(
            pieces.len(),
            2,
            "{:?}",
            pieces.iter().map(|p| (p.start, p.end())).collect::<Vec<_>>()
        );
        // The first piece ends at the first breath after 2.5 s of speech, well under 8 s
        assert!(pieces[0].end() < 4.5, "{}", pieces[0].end());
        // The second ends at the pause after the second stretch of speech
        assert!(pieces[1].end() > 9.0 && pieces[1].end() < 10.0, "{}", pieces[1].end());
        // Pieces follow on from each other with no audio lost between them
        assert!((pieces[1].start - pieces[0].end()).abs() < 1e-9);
    }

    #[test]
    fn a_long_monologue_is_cut_at_most_every_14_seconds() {
        let mut seg = PauseSegmenter::default();
        let pieces = feed(&mut seg, &voice(60.0, 0.3));
        assert!(pieces.len() >= 4);
        for p in &pieces {
            assert!(p.end() - p.start <= 14.0 + 0.031, "{}", p.end() - p.start);
        }
        // The first piece of a monologue with no breath ends by 8 s
        assert!(pieces[0].end() <= 8.05);
    }

    #[test]
    fn a_noisy_room_is_learnt_and_speech_over_it_is_still_cut_at_pauses() {
        let mut seg = PauseSegmenter::default();
        let mut audio = hum(5.0, 0.02);
        let mut speech = voice(3.0, 0.3);
        let noise = hum(3.0, 0.02);
        speech.iter_mut().zip(&noise).for_each(|(s, n)| *s += n);
        audio.extend(speech);
        audio.extend(hum(3.0, 0.02));
        let pieces = feed(&mut seg, &audio);
        assert_eq!(pieces.len(), 1);
        assert!(pieces[0].start >= 0.0 && pieces[0].end() < 9.0);
    }

    #[test]
    fn flush_returns_the_open_speech_and_drops_open_quiet() {
        let mut seg = PauseSegmenter::default();
        let mut audio = voice(10.0, 0.3);
        audio.truncate(audio.len() - 7);
        let pieces = feed(&mut seg, &audio);
        let rest = seg.flush().expect("the rest of the speech");
        let total: usize = pieces.iter().map(|p| p.samples.len()).sum::<usize>() + rest.samples.len();
        assert_eq!(total, audio.len(), "no sample lost");
        feed(&mut seg, &hum(0.5, 0.0005));
        assert!(seg.flush().is_none());
    }

    /// Seconds of `secs` passed on for a room at `noise` where someone says words at `loud`
    /// between breaths, from the third second on
    fn heard(secs: f64, noise: f32, loud: f32) -> f64 {
        let mut audio = hum(secs, noise * 1.73);
        for (i, s) in audio.iter_mut().enumerate() {
            let t = i as f64 / SAMPLE_RATE as f64;
            if t > 3.0 && (t - 3.0) % 2.8 < 2.0 {
                *s += (t * 1200.0).sin() as f32 * loud * 1.41 * (0.6 + 0.4 * (t * 9.0).sin().abs() as f32);
            }
        }
        let mut seg = PauseSegmenter::default();
        let mut pieces = feed(&mut seg, &audio);
        pieces.extend(seg.flush());
        pieces.iter().map(|p| p.end() - p.start).sum()
    }

    #[test]
    fn a_quiet_voice_is_heard_in_a_quiet_room_and_over_a_fan() {
        for loud in [0.003, 0.002, 0.0015] {
            assert!(heard(60.0, 0.0003, loud) > 45.0, "{loud}");
        }
        assert!(heard(60.0, 0.01, 0.02) > 45.0);
    }

    #[test]
    fn a_room_with_nobody_speaking_holds_no_words_and_a_fan_is_learnt() {
        for noise in [0.0, 0.0002, 0.001] {
            assert!(heard(60.0, noise, 0.0) < 15.0, "{noise}");
        }
        // Taken for a voice until its loudness is learnt; it used to be sent on for ever
        assert!(heard(180.0, 0.01, 0.0) < 30.0);
    }
}
