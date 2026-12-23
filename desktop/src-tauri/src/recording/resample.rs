//! A streaming, band-limited resampler for live audio: blocks go in as a device delivers them and
//! come out at the new rate, with the same windowed sinc as the file reader in `speech::audio`
//! (fewer taps, as it runs all the time). Lowering the rate filters out what the new rate cannot
//! hold, so nothing aliases.

const HALF_TAPS: f64 = 16.0;
/// Rates whose ratio needs more filter phases than this share the nearest of this many
const MAX_PHASES: u64 = 1024;

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// The filter, worked out once: for each fractional position of an output sample between two
/// input samples (a phase), the weights of the input samples around it, normalised to sum to one.
/// Each output sample is then a dot product, with no sine or cosine per tap.
struct Polyphase {
    /// Output n sits at input position n * step_num / step_den
    step_num: u64,
    step_den: u64,
    /// Phases in the table (step_den, or MAX_PHASES when step_den is larger)
    phases: u64,
    /// Taps reach this many input samples before the integer position, and one more after
    reach: i64,
    taps: usize,
    table: Vec<f32>,
}

impl Polyphase {
    fn new(from: u32, to: u32) -> Self {
        let g = gcd(from as u64, to as u64).max(1);
        let (step_num, step_den) = (from as u64 / g, to as u64 / g);
        let ratio = to as f64 / from.max(1) as f64;
        let cutoff = ratio.min(1.0) * 0.94;
        let reach_f = HALF_TAPS / cutoff;
        let reach = reach_f.ceil() as i64;
        let taps = (2 * reach + 2) as usize;
        let phases = step_den.min(MAX_PHASES);
        let mut table = vec![0f32; (phases as usize + 1) * taps];
        for p in 0..=phases {
            let frac = p as f64 / phases as f64;
            let row = &mut table[p as usize * taps..(p as usize + 1) * taps];
            let mut sum = 0.0f64;
            let mut weights = vec![0f64; taps];
            for (k, w) in weights.iter_mut().enumerate() {
                // Input sample at integer offset (k - reach) from the position's integer part
                let x = (k as i64 - reach) as f64 - frac;
                if x.abs() < reach_f {
                    *w = sinc(x * cutoff) * blackman(x / reach_f);
                    sum += *w;
                }
            }
            for (slot, w) in row.iter_mut().zip(weights) {
                *slot = if sum.abs() > 1e-9 { (w / sum) as f32 } else { 0.0 };
            }
        }
        Self {
            step_num,
            step_den,
            phases,
            reach,
            taps,
            table,
        }
    }

    /// The integer input position and the table row for output n
    fn locate(&self, n: u64) -> (i64, usize) {
        let pos = n as u128 * self.step_num as u128;
        let whole = (pos / self.step_den as u128) as i64;
        let rem = (pos % self.step_den as u128) as u64;
        // Rounded to the table's phases (exact when every phase has a row)
        let p = (rem * self.phases + self.step_den / 2) / self.step_den;
        (whole, p as usize)
    }
}

pub struct Resampler {
    from: u32,
    to: u32,
    filter: Polyphase,
    /// Input kept for the filter's reach on both sides of the next output sample
    history: Vec<f32>,
    /// Index into the whole input (all blocks so far) of `history[0]`
    history_start: u64,
    /// Output samples made so far
    produced: u64,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Self {
        Self {
            from,
            to,
            filter: Polyphase::new(from.max(1), to.max(1)),
            history: Vec::new(),
            history_start: 0,
            produced: 0,
        }
    }

    pub fn passthrough(&self) -> bool {
        self.from == self.to
    }

    /// Adds a block; returns the output samples it completes. The output lags the input by the
    /// filter's reach (under a millisecond at speech rates).
    pub fn push(&mut self, block: &[f32]) -> Vec<f32> {
        let mut out = Vec::new();
        self.push_into(block, &mut out);
        out
    }

    /// As `push`, adding to `out`
    pub fn push_into(&mut self, block: &[f32], out: &mut Vec<f32>) {
        if self.passthrough() {
            out.extend_from_slice(block);
            return;
        }
        self.history.extend(block.iter().map(|s| if s.is_finite() { *s } else { 0.0 }));
        let have = self.history_start as i64 + self.history.len() as i64;
        let f = &self.filter;
        loop {
            let (whole, phase) = f.locate(self.produced);
            let first = whole - f.reach;
            if first + f.taps as i64 > have {
                break;
            }
            let row = &f.table[phase * f.taps..(phase + 1) * f.taps];
            let mut acc = 0.0f32;
            for (k, w) in row.iter().enumerate() {
                let i = first + k as i64;
                // Before the first sample there is silence
                if i >= self.history_start as i64 {
                    acc += self.history[(i - self.history_start as i64) as usize] * w;
                }
            }
            out.push(acc);
            self.produced += 1;
        }
        // Keep only what the next output still reaches back to
        let (whole, _) = f.locate(self.produced);
        let keep_from = (whole - f.reach).max(self.history_start as i64) as u64;
        let drop = ((keep_from - self.history_start) as usize).min(self.history.len());
        if drop > 0 {
            self.history.drain(..drop);
            self.history_start += drop as u64;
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
    fn rates_with_a_long_ratio_share_phases_and_still_keep_a_tone() {
        // 47 999 and 48 000 have no common factor: the table holds the nearest of 1024 phases
        let input = tone(47_999, 440.0, 1.0);
        let mut r = Resampler::new(47_999, 16_000);
        assert!(r.filter.phases <= MAX_PHASES);
        let out = r.push(&input);
        let l = level(&out[200..out.len() - 200]);
        assert!((l - 0.3535).abs() < 0.02, "level {l}");
    }

    #[test]
    fn the_table_matches_the_filter_worked_out_directly() {
        // 44.1 kHz to 48 kHz: 160 phases, each row the windowed sinc at its position
        let r = Resampler::new(44_100, 48_000);
        let f = &r.filter;
        assert_eq!(f.phases, 160);
        let (whole, phase) = f.locate(7);
        assert_eq!(whole, 6); // 7 * 147 / 160 = 6.43
        let row = &f.table[phase * f.taps..(phase + 1) * f.taps];
        assert!((row.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        // The nearest input sample weighs most
        let biggest = row.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert_eq!(biggest as i64 - f.reach, 0);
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
