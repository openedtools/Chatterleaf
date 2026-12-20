//! Mixes the microphone and the computer's sound into one track. The two come from different
//! devices with their own clocks and block sizes, so each waits in its own queue and the mix takes
//! what both have. When one falls silent (a device that stalls or stops), the other is not held
//! up for long: after `MAX_LAG` the quiet one is filled with silence.

use std::collections::VecDeque;

/// The rate everything is mixed and saved at (as the earlier app saves)
pub const MIX_RATE: u32 = 48_000;

/// The most one source may run ahead of the other before the other is filled with silence
pub const MAX_LAG: usize = MIX_RATE as usize / 4;

/// A block of the mix, with each source's own samples for telling which side spoke
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Mixed {
    pub samples: Vec<f32>,
    pub mic: Vec<f32>,
    pub system: Vec<f32>,
}

#[derive(Default)]
pub struct Mixer {
    mic: VecDeque<f32>,
    system: VecDeque<f32>,
    /// False while recording only the microphone
    with_system: bool,
}

impl Mixer {
    pub fn new(with_system: bool) -> Self {
        Self {
            with_system,
            ..Default::default()
        }
    }

    pub fn push_mic(&mut self, samples: &[f32]) {
        self.mic.extend(samples);
    }

    pub fn push_system(&mut self, samples: &[f32]) {
        if self.with_system {
            self.system.extend(samples);
        }
    }

    /// Samples waiting from one side (the microphone when `system` is false)
    pub fn queued(&self, system: bool) -> usize {
        if system {
            self.system.len()
        } else {
            self.mic.len()
        }
    }

    /// What can be mixed now
    pub fn take(&mut self) -> Mixed {
        if !self.with_system {
            return self.take_n(self.mic.len());
        }
        let (m, s) = (self.mic.len(), self.system.len());
        let n = m.min(s);
        let ahead = m.max(s) - n;
        if ahead > MAX_LAG {
            // One side stalled: let the other through, keeping half the allowance to absorb jitter
            self.take_n(m.max(s) - MAX_LAG / 2)
        } else {
            self.take_n(n)
        }
    }

    /// Everything left, the shorter side filled with silence (at pause and stop)
    pub fn drain(&mut self) -> Mixed {
        let n = self.mic.len().max(self.system.len());
        self.take_n(n)
    }

    fn take_n(&mut self, n: usize) -> Mixed {
        let mut out = Mixed {
            samples: Vec::with_capacity(n),
            mic: Vec::with_capacity(n),
            system: Vec::with_capacity(if self.with_system { n } else { 0 }),
        };
        for _ in 0..n {
            let a = self.mic.pop_front().unwrap_or(0.0);
            let mixed = if self.with_system {
                let b = self.system.pop_front().unwrap_or(0.0);
                out.system.push(b);
                a + b
            } else {
                a
            };
            out.mic.push(a);
            out.samples.push(mixed.clamp(-1.0, 1.0));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_microphone_alone_passes_straight_through() {
        let mut m = Mixer::new(false);
        m.push_mic(&[0.1, 0.2, 0.3]);
        m.push_system(&[0.5]);
        assert_eq!(m.take().samples, vec![0.1, 0.2, 0.3]);
    }

    #[test]
    fn both_sources_are_added_sample_for_sample_and_kept_within_range() {
        let mut m = Mixer::new(true);
        m.push_mic(&[0.1, 0.2, 0.9]);
        m.push_system(&[0.1, 0.1]);
        let out = m.take();
        assert_eq!(out.samples.len(), 2);
        assert!((out.samples[1] - 0.3).abs() < 1e-6);
        m.push_system(&[0.5]);
        assert_eq!(m.take().samples, vec![1.0]);
    }

    #[test]
    fn a_stalled_source_holds_the_other_back_only_briefly() {
        let mut m = Mixer::new(true);
        m.push_mic(&vec![0.1; MAX_LAG]);
        assert!(m.take().samples.is_empty());
        m.push_mic(&vec![0.1; MIX_RATE as usize]);
        let out = m.take();
        assert_eq!(out.samples.len(), MAX_LAG + MIX_RATE as usize - MAX_LAG / 2);
        assert!(out.system.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn drain_gives_back_every_sample() {
        let mut m = Mixer::new(true);
        m.push_mic(&[0.1; 10]);
        m.push_system(&[0.1; 4]);
        let first = m.take();
        assert_eq!(first.samples.len(), 4);
        assert_eq!(m.drain().samples.len(), 6);
        assert!(m.drain().samples.is_empty());
    }
}
