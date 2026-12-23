//! Grouping voiceprints into people: a tree built by joining the two closest groups again and
//! again (average linkage on cosine distance), and two ways to guess how many people there are.
//!
//! The numbers are the earlier app's, so a meeting gets the same speakers in either app: one voice
//! when the tree's top join is closer than 0.45; otherwise, with ten or more voiceprints, the
//! largest gap between the eigenvalues of the similarity graph (each voiceprint keeping its
//! nearest 5 percent, at least 5), else the largest gap between the tree's join heights.

use nalgebra::DMatrix;

use super::voice::dot;

/// Below this top join, everything is one voice
pub const ONE_VOICE_BELOW: f32 = 0.45;
/// The eigenvalue guess needs at least this many voiceprints
const EIGEN_FROM: usize = 10;
/// Each voiceprint keeps this share of its most similar neighbours, and at least `NEIGHBOURS_AT_LEAST`
const NEIGHBOUR_SHARE: f64 = 0.05;
const NEIGHBOURS_AT_LEAST: usize = 5;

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

    /// How many people from the join heights: one when the top join is close, else the count
    /// above the largest jump between successive heights (at most `most`)
    pub fn guess_count(&self, most: usize) -> usize {
        let n = self.leaves;
        let h = self.heights();
        match n {
            0 | 1 => return 1,
            2 => return if h[0] >= ONE_VOICE_BELOW { 2 } else { 1 },
            _ => {}
        }
        if h[n - 2] < ONE_VOICE_BELOW {
            return 1;
        }
        let mut best = (1, 0f32);
        for k in 2..=most.min(n) {
            let below = if n > k { h[n - k - 1] } else { 0.0 };
            let jump = h[n - k] - below;
            if jump > best.1 {
                best = (k, jump);
            }
        }
        best.0
    }
}

/// How many people from the similarity graph's eigenvalues, or None when there are too few
/// voiceprints for it
pub fn eigen_count(prints: &[Vec<f32>], most: usize) -> Option<usize> {
    let m = prints.len();
    if m < EIGEN_FROM || most < 2 {
        return None;
    }
    let keep = ((NEIGHBOUR_SHARE * m as f64) as usize).max(NEIGHBOURS_AT_LEAST).min(m);
    // Each row keeps its most similar neighbours (itself among them), ties to the lower index
    let mut near = vec![0f64; m * m];
    let mut row: Vec<(f64, usize)> = Vec::with_capacity(m);
    for i in 0..m {
        row.clear();
        for j in 0..m {
            let s = dot(&prints[i], &prints[j]) as f64;
            row.push((if s.is_finite() { s.max(0.0) } else { 0.0 }, j));
        }
        row.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        for &(s, j) in &row[..keep] {
            near[i * m + j] = s;
        }
    }
    // The graph's Laplacian: degree on the diagonal minus the (made symmetric) similarities
    let laplacian = DMatrix::from_fn(m, m, |i, j| {
        if i == j {
            (0..m).map(|k| (near[i * m + k] + near[k * m + i]) / 2.0).sum::<f64>() - (near[i * m + i] + near[i * m + i]) / 2.0
        } else {
            -(near[i * m + j] + near[j * m + i]) / 2.0
        }
    });
    let mut values: Vec<f64> = laplacian.symmetric_eigenvalues().iter().copied().collect();
    values.sort_by(f64::total_cmp);
    let mut best: Option<(usize, f64)> = None;
    for k in 2..=most.min(m - 1) {
        let gap = values[k] - values[k - 1];
        if best.is_none_or(|(_, g)| gap > g) {
            best = Some((k, gap));
        }
    }
    best.map(|(k, _)| k)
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
        assert_eq!(tree.guess_count(8), 2);
    }

    #[test]
    fn one_voice_when_everything_is_close() {
        let prints = vec![axis(0, 0.0), axis(0, 0.02), axis(0, 0.04)];
        assert_eq!(Tree::build(&distances(&prints), 3).guess_count(8), 1);
        assert_eq!(Tree::build(&distances(&prints[..1]), 1).guess_count(8), 1);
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
    fn the_eigenvalues_count_well_separated_groups() {
        for k in 2..=5 {
            assert_eq!(eigen_count(&blobs(k, 12, 0.18, 300 + k as u64), 8), Some(k), "k={k}");
        }
        assert_eq!(eigen_count(&blobs(3, 3, 0.18, 7), 8), None, "too few to trust");
    }
}
