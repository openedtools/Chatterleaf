//! Grouping voiceprints into people: a tree built by joining the two closest groups again and
//! again (average linkage on cosine distance), and a guess at how many people there are.
//!
//! One voice when the tree's top join is closer than 0.45, as in the earlier app. Otherwise the
//! number whose groups fit best, without those that hold hardly any lines. The earlier app took the
//! largest gap between a similarity graph's eigenvalues. Measured 2026-12-24 on six real meetings
//! and nine made-up ones: both ways found the right number in four of the six, and this one in all
//! nine made-up ones, where the earlier way found it in six. The iPhone and iPad count the same way.

use super::voice::dot;

/// Below this top join, everything is one voice
pub const ONE_VOICE_BELOW: f32 = 0.45;
/// A group with less than this share of the voiceprints is not counted as a person: a laugh, or two
/// people talking at once
const LEAST_SHARE: f64 = 0.03;

/// Cosine distance between every pair, as one n by n table (row after row)
pub fn distances(prints: &[Vec<f32>]) -> Vec<f32> {
    let n = prints.len();
    let mut table = vec![0f32; n * n];
    for i in 0..n {
        for j in i + 1..n {
            let similar = dot(&prints[i], &prints[j]);
            let d = if similar.is_finite() { (1.0 - similar).max(0.0) } else { 2.0 };
            table[i * n + j] = d;
            table[j * n + i] = d;
        }
    }
    table
}

/// The tree: which two groups were joined at each step, and how far apart they were. Leaves are
/// 0..n; the group made at step s is n + s.
pub struct Tree {
    leaves: usize,
    joins: Vec<(usize, usize, f32)>,
}

impl Tree {
    /// Average linkage: always join the two closest groups (the first such pair, scanning row by
    /// row); a joined group's distance to another is the size-weighted mean of its parts'.
    pub fn build(table: &[f32], n: usize) -> Tree {
        assert_eq!(table.len(), n * n);
        let mut d: Vec<f64> = table.iter().map(|&x| x as f64).collect();
        let mut alive = vec![true; n];
        let mut size = vec![1usize; n];
        let mut name: Vec<usize> = (0..n).collect();
        let mut joins = Vec::with_capacity(n.saturating_sub(1));
        for step in 0..n.saturating_sub(1) {
            let mut best = (0, 0, f64::INFINITY);
            for i in (0..n).filter(|&i| alive[i]) {
                for j in (i + 1..n).filter(|&j| alive[j]) {
                    if d[i * n + j] < best.2 {
                        best = (i, j, d[i * n + j]);
                    }
                }
            }
            let (keep, gone, distance) = best;
            joins.push((name[keep], name[gone], distance as f32));
            let (a, b) = (size[keep] as f64, size[gone] as f64);
            for k in (0..n).filter(|&k| alive[k] && k != keep && k != gone) {
                let mean = (a * d[keep * n + k] + b * d[gone * n + k]) / (a + b);
                d[keep * n + k] = mean;
                d[k * n + keep] = mean;
            }
            alive[gone] = false;
            size[keep] += size[gone];
            name[keep] = n + step;
        }
        Tree { leaves: n, joins }
    }

    /// The height of each join, in the order they were made
    pub fn heights(&self) -> Vec<f32> {
        self.joins.iter().map(|j| j.2).collect()
    }

    /// The group of every leaf when the tree is cut into `k` groups, numbered by first leaf
    pub fn cut(&self, k: usize) -> Vec<usize> {
        let n = self.leaves;
        if n == 0 {
            return Vec::new();
        }
        let k = k.clamp(1, n);
        // Union the first n - k joins
        let mut parent: Vec<usize> = (0..2 * n).collect();
        fn root(parent: &mut [usize], mut x: usize) -> usize {
            while parent[x] != x {
                parent[x] = parent[parent[x]];
                x = parent[x];
            }
            x
        }
        for (step, &(a, b, _)) in self.joins.iter().take(n - k).enumerate() {
            let made = n + step;
            let (ra, rb) = (root(&mut parent, a), root(&mut parent, b));
            parent[ra] = made;
            parent[rb] = made;
        }
        let mut numbers: Vec<(usize, usize)> = Vec::new();
        (0..n)
            .map(|leaf| {
                let r = root(&mut parent, leaf);
                match numbers.iter().find(|(g, _)| *g == r) {
                    Some(&(_, number)) => number,
                    None => {
                        numbers.push((r, numbers.len()));
                        numbers.len() - 1
                    }
                }
            })
            .collect()
    }

    /// How many people: one when the top join is close, else the number of groups (at most `most`)
    /// that fits best, each voiceprint close to its own group and far from the next. Groups with
    /// hardly any voiceprints are not counted. `table` is what the tree was built from.
    pub fn guess_count(&self, table: &[f32], most: usize) -> usize {
        if self.joins.last().is_none_or(|j| j.2 < ONE_VOICE_BELOW) {
            return 1;
        }
        let mut best = (2, f64::NEG_INFINITY);
        for k in 2..=most.min(self.leaves - 1) {
            let fits = fit(&self.cut(k), k, table);
            if fits > best.1 {
                best = (k, fits);
            }
        }
        self.solid(&self.cut(best.0)).len().max(1)
    }

    /// The groups that hold enough to be a person, the largest first
    fn solid(&self, groups: &[usize]) -> Vec<usize> {
        let mut size = vec![0usize; groups.iter().max().map_or(0, |m| m + 1)];
        groups.iter().for_each(|&g| size[g] += 1);
        let least = LEAST_SHARE * self.leaves as f64;
        let mut solid: Vec<usize> = (0..size.len()).filter(|&g| size[g] as f64 >= least).collect();
        solid.sort_by_key(|&g| std::cmp::Reverse(size[g]));
        solid
    }

    /// `k` groups that are each a person, for a guessed `k`: cut until so many hold enough, so that
    /// a laugh standing apart does not push two people into one group. What is in none of them is
    /// None. When no cut has so many, the plain cut.
    pub fn cut_to_people(&self, k: usize) -> Vec<Option<usize>> {
        for more in k..=self.leaves {
            let groups = self.cut(more);
            let solid = self.solid(&groups);
            if solid.len() >= k {
                return groups.iter().map(|g| solid[..k].iter().position(|s| s == g)).collect();
            }
        }
        self.cut(k).into_iter().map(Some).collect()
    }
}

/// How well groups fit, at most 1 (the mean silhouette); a voiceprint alone in its group counts as nothing
fn fit(groups: &[usize], count: usize, table: &[f32]) -> f64 {
    let n = groups.len();
    let mut size = vec![0f64; count];
    groups.iter().for_each(|&g| size[g] += 1.0);
    let mut sum = 0.0;
    for (i, &mine) in groups.iter().enumerate().filter(|(_, &g)| size[g] > 1.0) {
        let mut far = vec![0f64; count];
        for (j, &g) in groups.iter().enumerate() {
            far[g] += f64::from(table[i * n + j]);
        }
        let own = far[mine] / (size[mine] - 1.0);
        let next = (0..count).filter(|&g| g != mine).map(|g| far[g] / size[g]).fold(f64::INFINITY, f64::min);
        if own.max(next) > 0.0 {
            sum += (next - own) / own.max(next);
        }
    }
    sum / n as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axis(i: usize, wobble: f32) -> Vec<f32> {
        super::super::voice::unit((0..8).map(|d| if d == i { 1.0 } else { wobble * ((d + i) % 3) as f32 }).collect())
    }

    #[test]
    fn the_closest_pair_joins_first_and_heights_rise() {
        let prints = vec![axis(0, 0.0), axis(0, 0.05), axis(1, 0.0), axis(1, 0.05)];
        let tree = Tree::build(&distances(&prints), 4);
        let h = tree.heights();
        assert_eq!(h.len(), 3);
        assert!(h[0] <= h[1] && h[1] <= h[2]);
        assert_eq!(tree.cut(2), vec![0, 0, 1, 1]);
        assert_eq!(tree.cut(1), vec![0, 0, 0, 0]);
        assert_eq!(tree.cut(4), vec![0, 1, 2, 3]);
        assert_eq!(tree.guess_count(&distances(&prints), 8), 2);
    }

    #[test]
    fn one_voice_when_everything_is_close() {
        let prints = vec![axis(0, 0.0), axis(0, 0.02), axis(0, 0.04)];
        assert_eq!(Tree::build(&distances(&prints), 3).guess_count(&distances(&prints), 8), 1);
        assert_eq!(Tree::build(&distances(&prints[..1]), 1).guess_count(&distances(&prints[..1]), 8), 1);
    }

    #[test]
    fn average_linkage_matches_a_worked_example() {
        // Points on a line at 0, 1, 5 and 6, with distance |a - b|
        let at = [0.0f32, 1.0, 5.0, 6.0];
        let table: Vec<f32> = (0..16).map(|i| (at[i / 4] - at[i % 4]).abs()).collect();
        let tree = Tree::build(&table, 4);
        // 0+1 at 1, then 2+3 at 1, then the two pairs at the mean of 5, 6, 4 and 5
        assert_eq!(tree.heights(), vec![1.0, 1.0, 5.0]);
    }

    /// `k` groups of `each` points around separate axes, with a little made-up noise
    fn blobs(k: usize, each: usize, noise: f32, seed: u64) -> Vec<Vec<f32>> {
        let mut state = seed;
        let mut next = || {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((state >> 33) as f32 / (1u64 << 31) as f32) - 0.5
        };
        (0..k * each)
            .map(|i| super::super::voice::unit((0..16).map(|d| f32::from(u8::from(d == i % k)) + noise * next()).collect()))
            .collect()
    }

    #[test]
    fn the_groups_that_fit_best_are_the_people() {
        for k in 2..=5 {
            let table = distances(&blobs(k, 12, 0.18, 300 + k as u64));
            assert_eq!(Tree::build(&table, k * 12).guess_count(&table, 8), k, "k={k}");
        }
    }

    #[test]
    fn a_sound_heard_once_or_twice_is_no_person() {
        let mut prints = blobs(3, 33, 0.18, 9);
        prints.insert(40, axis_of(16, 9));
        prints.insert(70, axis_of(16, 12));
        let table = distances(&prints);
        assert_eq!(Tree::build(&table, prints.len()).guess_count(&table, 8), 3);
    }

    fn axis_of(width: usize, i: usize) -> Vec<f32> {
        (0..width).map(|d| f32::from(u8::from(d == i))).collect()
    }
}
