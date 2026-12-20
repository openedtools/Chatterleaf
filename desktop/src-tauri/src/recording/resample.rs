//! A streaming, band-limited resampler for live audio: blocks go in as a device delivers them and
//! come out at the new rate, with the same windowed sinc as the file reader in `speech::audio`
//! (fewer taps, as it runs all the time). Lowering the rate filters out what the new rate cannot
//! hold, so nothing aliases.

const HALF_TAPS: f64 = 16.0;

pub struct Resampler {
    from: u32,
    to: u32,
    /// Input kept for the filter's reach on both sides of the next output sample
    history: Vec<f32>,
    /// Index into the whole input (all blocks so far) of `history[0]`
    history_start: u64,
    /// Output samples made so far
    produced: u64,
    cutoff: f64,
    reach: f64,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        let ratio = to as f64 / from.max(1) as f64;
        let cutoff = ratio.min(1.0) * 0.94;
        Self {
            from,
            to,
            history: Vec::new(),
            history_start: 0,
            produced: 0,
            cutoff,
            reach: HALF_TAPS / cutoff,
        }
    }

    pub fn passthrough(&self) -> bool {
        self.from == self.to
    }

    /// Adds a block; returns the output samples it completes. The output lags the input by the
    /// filter's reach (under a millisecond at speech rates).
    pub fn push(&mut self, block: &[f32]) -> Vec<f32> {
        if self.passthrough() {
            return block.to_vec();
        }
        self.history.extend(block.iter().map(|s| if s.is_finite() { *s } else { 0.0 }));
        let step = self.from as f64 / self.to as f64;
        let have = self.history_start + self.history.len() as u64;
        let mut out = Vec::new();
        loop {
            let centre = self.produced as f64 * step;
            let last_needed = (centre + self.reach).floor() as u64;
            if last_needed >= have {
                break;
            }
            out.push(self.sample_at(centre));
            self.produced += 1;
        }
        // Keep only what the next output still reaches back to
        let centre = self.produced as f64 * step;
        let keep_from = ((centre - self.reach).ceil().max(0.0) as u64).max(self.history_start);
        let drop = (keep_from - self.history_start) as usize;
        if drop > 0 {
            self.history.drain(..drop.min(self.history.len()));
            self.history_start += drop as u64;
        }
        out
    }

    fn sample_at(&self, centre: f64) -> f32 {
        let first = (centre - self.reach).ceil().max(0.0) as u64;
        let last = (centre + self.reach).floor() as u64;
        let mut acc = 0.0f64;
        let mut weight = 0.0f64;
        for i in first.max(self.history_start)..=last {
            let Some(sample) = self.history.get((i - self.history_start) as usize) else {
                break;
            };
            let x = i as f64 - centre;
            let w = sinc(x * self.cutoff) * blackman(x / self.reach);
            acc += *sample as f64 * w;
            weight += w;
        }
        if weight.abs() > 1e-9 {
            (acc / weight) as f32
        } else {
            0.0
        }
    }
}

fn sinc(x: f64) -> f64 {
    if x.abs() < 1e-12 {
        1.0
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

fn blackman(t: f64) -> f64 {
    if t.abs() >= 1.0 {
        return 0.0;
    }
    let a = std::f64::consts::PI * (t + 1.0);
    0.42 - 0.5 * a.cos() + 0.08 * (2.0 * a).cos()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, hz: f32, secs: f32) -> Vec<f32> {
        (0..(rate as f32 * secs) as usize)
            .map(|i| (i as f32 / rate as f32 * hz * 2.0 * std::f32::consts::PI).sin() * 0.5)
            .collect()
    }

    fn level(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn the_same_rate_passes_through() {
        let mut r = Resampler::new(48_000, 48_000);
        assert_eq!(r.push(&[0.1, 0.2]), vec![0.1, 0.2]);
    }

    #[test]
    fn blocks_of_any_size_give_the_right_length_and_keep_a_tone() {
        for (from, to) in [(48_000, 16_000), (44_100, 48_000), (96_000, 48_000), (16_000, 48_000)] {
            let input = tone(from, 440.0, 2.0);
            let mut r = Resampler::new(from, to);
            let mut out = Vec::new();
            for block in input.chunks(517) {
                out.extend(r.push(block));
            }
            let expected = input.len() as f64 * to as f64 / from as f64;
            assert!(
                (out.len() as f64 - expected).abs() < 64.0,
                "{from}->{to}: {} vs {expected}",
                out.len()
            );
            let l = level(&out[100..out.len() - 100]);
            assert!((l - 0.3535).abs() < 0.02, "{from}->{to}: level {l}");
        }
    }

    #[test]
    fn lowering_the_rate_removes_what_it_cannot_hold() {
        // 12 kHz cannot exist at 16 kHz: it must not come back as a false lower tone
        let input = tone(48_000, 12_000.0, 1.0);
        let mut r = Resampler::new(48_000, 16_000);
        let out = r.push(&input);
        assert!(level(&out[100..]) < 0.02, "{}", level(&out[100..]));
    }
}
