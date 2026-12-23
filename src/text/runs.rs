//! Finds the parts two sequences have in common.
//!
//! The longest equal run is taken first, then the search goes on above and below
//! it. Areas that would take too long that way, such as thousands of identical
//! lines, are handed to a plain shortest-edit search, so the time stays bounded
//! for every input.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// Largest area, in lines per side, that is searched as a whole.
pub const MAX_COMPARE_AREA: usize = 2000;
/// An element that occurs more often than this in an area can't start a run.
const COMMON: usize = 200;
/// Most edits the fallback follows before it settles for the best split so far.
const MAX_EDITS: isize = 512;

/// A run of equal elements: start on the left, start on the right, length.
pub type Run = (usize, usize, usize);

type Area = (usize, usize, usize, usize);

/// How much work a comparison may still do, and whether it was called off.
pub struct Effort<'a> {
    /// Steps left for the thorough search.
    pub steps: usize,
    /// Pairs of lines that may still be weighed against each other.
    pub pairs: usize,
    pub stop: Option<&'a AtomicBool>,
}

impl Default for Effort<'_> {
    fn default() -> Self {
        Effort { steps: 60_000_000, pairs: 16_000_000, stop: None }
    }
}

impl Effort<'_> {
    pub fn stopped(&self) -> bool {
        self.stop.is_some_and(|s| s.load(Ordering::Relaxed))
    }

    pub fn spend(&mut self, n: usize) -> bool {
        self.steps = self.steps.saturating_sub(n);
        self.steps > 0
    }
}

/// Finds matching runs, longest first, never crossing. `strong` marks the
/// elements of `a` that may form a match on their own.
pub fn match_runs(a: &[u64], b: &[u64], strong: &[bool], effort: &mut Effort) -> Vec<Run> {
    // Small numbers instead of hashes: every later look-up is an array access.
    let mut names: HashMap<u64, u32> = HashMap::with_capacity(b.len());
    let mut at: Vec<Vec<u32>> = Vec::new();
    let idb: Vec<u32> = b
        .iter()
        .enumerate()
        .map(|(j, h)| {
            let id = *names.entry(*h).or_insert(at.len() as u32);
            if id as usize == at.len() {
                at.push(Vec::new());
            }
            at[id as usize].push(j as u32);
            id
        })
        .collect();
    let ida: Vec<u32> = a.iter().map(|h| names.get(h).copied().unwrap_or(u32::MAX)).collect();
    let mut s = Search { a: &ida, b: &idb, strong, at, weight: vec![0; a.len() + 1], out: Vec::new() };
    for i in 0..a.len() {
        s.weight[i + 1] = s.weight[i] + strong[i] as u32;
    }
    s.go(effort);
    let mut out = s.out;
    out.sort_unstable();
    let mut merged: Vec<Run> = Vec::with_capacity(out.len());
    for (i, j, k) in out {
        match merged.last_mut() {
            Some(m) if m.0 + m.2 == i && m.1 + m.2 == j => m.2 += k,
            _ => merged.push((i, j, k)),
        }
    }
    merged
}

struct Search<'a> {
    a: &'a [u32],
    b: &'a [u32],
    strong: &'a [bool],
    /// Where each element stands in `b`, in order.
    at: Vec<Vec<u32>>,
    /// Number of strong elements before each place in `a`.
    weight: Vec<u32>,
    out: Vec<Run>,
}

impl Search<'_> {
    fn go(&mut self, effort: &mut Effort) {
        let mut prev = vec![0u32; self.b.len() + 1];
        let mut cur = vec![0u32; self.b.len() + 1];
        let mut stack: Vec<Area> = vec![(0, self.a.len(), 0, self.b.len())];
        while let Some(area) = stack.pop() {
            if effort.stopped() {
                return;
            }
            let (a0, a1, b0, b1) = self.trim(area);
            if a0 >= a1 || b0 >= b1 {
                continue;
            }
            if (a1 - a0).max(b1 - b0) > MAX_COMPARE_AREA {
                let anchors = self.anchors((a0, a1, b0, b1));
                if !anchors.is_empty() {
                    let (mut pa, mut pb) = (a0, b0);
                    for (i, j) in anchors {
                        stack.push((pa, i, pb, j));
                        self.out.push((i, j, 1));
                        (pa, pb) = (i + 1, j + 1);
                    }
                    stack.push((pa, a1, pb, b1));
                    continue;
                }
            }
            if effort.steps == 0 {
                self.edits((a0, a1, b0, b1), effort);
                continue;
            }
            let (best, common) = self.longest((a0, a1, b0, b1), &mut prev, &mut cur, effort);
            match best {
                Some((i, j, k)) => {
                    self.out.push((i, j, k));
                    stack.push((a0, i, b0, j));
                    stack.push((i + k, a1, j + k, b1));
                }
                None if common => self.edits((a0, a1, b0, b1), effort),
                None => {}
            }
        }
    }

    /// Takes equal elements off both ends of an area.
    fn trim(&mut self, (mut a0, mut a1, mut b0, mut b1): Area) -> Area {
        let (start_a, start_b) = (a0, b0);
        while a0 < a1 && b0 < b1 && self.a[a0] == self.b[b0] {
            a0 += 1;
            b0 += 1;
        }
        if a0 > start_a {
            self.out.push((start_a, start_b, a0 - start_a));
        }
        let end = a1;
        while a0 < a1 && b0 < b1 && self.a[a1 - 1] == self.b[b1 - 1] {
            a1 -= 1;
            b1 -= 1;
        }
        if a1 < end {
            self.out.push((a1, b1, end - a1));
        }
        (a0, a1, b0, b1)
    }

    /// The run with the most strong elements; also tells whether elements were
    /// left out because they are too common.
    fn longest(&self, (a0, a1, b0, b1): Area, prev: &mut Vec<u32>, cur: &mut Vec<u32>, effort: &mut Effort) -> (Option<Run>, bool) {
        let mut best = (0u32, 0u32, 0usize, 0usize);
        let mut common = false;
        let mut old: Vec<u32> = Vec::new();
        let mut new: Vec<u32> = Vec::new();
        for i in a0..a1 {
            if let Some(js) = self.at.get(self.a[i] as usize) {
                let lo = js.partition_point(|j| (*j as usize) < b0);
                let hi = js.partition_point(|j| (*j as usize) < b1);
                if hi - lo > COMMON {
                    common = true;
                } else {
                    for &j in &js[lo..hi] {
                        let j = j as usize;
                        let k = if j > b0 { prev[j - 1] } else { 0 } + 1;
                        cur[j] = k;
                        new.push(j as u32);
                        let s = self.weight[i + 1] - self.weight[i + 1 - k as usize];
                        if (s, k) > (best.0, best.1) {
                            best = (s, k, i + 1 - k as usize, j + 1 - k as usize);
                        }
                    }
                }
                effort.spend(1 + (hi - lo).min(COMMON));
            } else {
                effort.spend(1);
            }
            for j in old.drain(..) {
                prev[j as usize] = 0;
            }
            std::mem::swap(prev, cur);
            std::mem::swap(&mut old, &mut new);
        }
        for j in old {
            prev[j as usize] = 0;
        }
        let (s, k, mut i, mut j) = best;
        if s == 0 {
            return (None, common);
        }
        let mut k = k as usize;
        // Common elements were skipped above, so the run may reach further.
        while i > a0 && j > b0 && self.a[i - 1] == self.b[j - 1] {
            i -= 1;
            j -= 1;
            k += 1;
        }
        while i + k < a1 && j + k < b1 && self.a[i + k] == self.b[j + k] {
            k += 1;
        }
        (Some((i, j, k)), common)
    }

    /// Elements that occur exactly once on both sides, in the same order.
    fn anchors(&self, (a0, a1, b0, b1): Area) -> Vec<(usize, usize)> {
        let mut seen: HashMap<u32, (u32, usize)> = HashMap::new();
        for i in a0..a1 {
            if self.strong[i] && self.a[i] != u32::MAX {
                let e = seen.entry(self.a[i]).or_default();
                e.0 += 1;
                e.1 = i;
            }
        }
        let mut pairs: Vec<(usize, usize)> = seen
            .iter()
            .filter(|(_, e)| e.0 == 1)
            .filter_map(|(id, e)| {
                let js = &self.at[*id as usize];
                let lo = js.partition_point(|j| (*j as usize) < b0);
                let once = lo < js.len() && (js[lo] as usize) < b1 && js.get(lo + 1).is_none_or(|j| *j as usize >= b1);
                once.then(|| (e.1, js[lo] as usize))
            })
            .collect();
        pairs.sort_unstable();
        // Longest series whose places also rise in b.
        let mut tails: Vec<usize> = Vec::new();
        let mut back = vec![usize::MAX; pairs.len()];
        for x in 0..pairs.len() {
            let p = tails.partition_point(|t| pairs[*t].1 < pairs[x].1);
            if p > 0 {
                back[x] = tails[p - 1];
            }
            if p == tails.len() {
                tails.push(x);
            } else {
                tails[p] = x;
            }
        }
        let mut out = Vec::new();
        let mut x = tails.last().copied().unwrap_or(usize::MAX);
        while x != usize::MAX {
            out.push(pairs[x]);
            x = back[x];
        }
        out.reverse();
        out
    }

    /// The fallback: fewest insertions and deletions, found from both ends.
    fn edits(&mut self, area: Area, effort: &Effort) {
        let from = self.out.len();
        let mut stack = vec![area];
        let side = 2 * MAX_EDITS as usize + 3;
        let (mut down, mut up) = (vec![0isize; side], vec![0isize; side]);
        while let Some(area) = stack.pop() {
            if effort.stopped() {
                return;
            }
            let (a0, a1, b0, b1) = self.trim(area);
            if a0 >= a1 || b0 >= b1 {
                continue;
            }
            let (x, y) = middle(&self.a[a0..a1], &self.b[b0..b1], &mut down, &mut up);
            // No progress means the two parts have nothing in common.
            if (x, y) != (0, 0) && (x, y) != (a1 - a0, b1 - b0) {
                stack.push((a0, a0 + x, b0, b0 + y));
                stack.push((a0 + x, a1, b0 + y, b1));
            }
        }
        // Blank lines alone are no match.
        let weight = &self.weight;
        let mut k = 0;
        self.out.retain(|r| {
            k += 1;
            k <= from || weight[r.0 + r.2] > weight[r.0]
        });
    }
}

/// A point on a short route through the two parts (Myers' middle snake).
fn middle(a: &[u32], b: &[u32], down: &mut [isize], up: &mut [isize]) -> (usize, usize) {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let delta = n - m;
    let odd = delta & 1 != 0;
    let off = MAX_EDITS + 1;
    let at = |k: isize| (off + k) as usize;
    down[at(1)] = 0;
    up[at(1)] = 0;
    let limit = ((n + m + 1) / 2).min(MAX_EDITS);
    let inside = |x: isize, y: isize| x >= 0 && y >= 0 && x <= n && y <= m;
    let start = |v: &[isize], k: isize, d: isize| {
        if k == -d || (k != d && v[at(k - 1)] < v[at(k + 1)]) { v[at(k + 1)] } else { v[at(k - 1)] + 1 }
    };
    for d in 0..=limit {
        for k in (-d..=d).step_by(2) {
            let mut x = start(down, k, d);
            let x0 = x;
            while x < n && x - k < m && x >= 0 && x - k >= 0 && a[x as usize] == b[(x - k) as usize] {
                x += 1;
            }
            down[at(k)] = x;
            if odd && (k - delta).abs() < d && x + up[at(delta - k)] >= n && inside(x0, x0 - k) {
                return (x0 as usize, (x0 - k) as usize);
            }
        }
        for k in (-d..=d).step_by(2) {
            let mut x = start(up, k, d);
            while x < n && x - k < m && x >= 0 && x - k >= 0 && a[(n - 1 - x) as usize] == b[(m - 1 - x + k) as usize] {
                x += 1;
            }
            up[at(k)] = x;
            if !odd && (k - delta).abs() <= d && x + down[at(delta - k)] >= n && inside(n - x, m - x + k) {
                return ((n - x) as usize, (m - x + k) as usize);
            }
        }
    }
    // Too many edits: go on from the point that got furthest.
    let far = (-limit..=limit)
        .filter(|k| (k - limit) % 2 == 0)
        .map(|k| (down[at(k)], down[at(k)] - k))
        .filter(|(x, y)| inside(*x, *y))
        .max_by_key(|(x, y)| x + y);
    far.map_or((0, 0), |(x, y)| (x as usize, y as usize))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn random(seed: u64) -> impl FnMut(u64) -> u64 {
        let mut s = seed;
        move |n| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s % n
        }
    }

    fn check(a: &[u64], b: &[u64], runs: &[Run]) {
        let (mut i, mut j) = (0, 0);
        for &(x, y, k) in runs {
            assert!(x >= i && y >= j && k > 0);
            assert_eq!(a[x..x + k], b[y..y + k]);
            (i, j) = (x + k, y + k);
        }
        assert!(i <= a.len() && j <= b.len());
    }

    #[test]
    fn both_searches_give_valid_runs() {
        let mut rnd = random(99);
        for round in 0..600 {
            let mut make = |n: u64| -> Vec<u64> { (0..rnd(n)).map(|_| rnd(6)).collect() };
            let (a, b) = (make(60), make(60));
            let strong = vec![true; a.len()];
            check(&a, &b, &match_runs(&a, &b, &strong, &mut Effort::default()));
            let quick = match_runs(&a, &b, &strong, &mut Effort { steps: 0, ..Effort::default() });
            check(&a, &b, &quick);
            // The fallback must find as much as the best possible answer.
            let mut table = vec![vec![0; b.len() + 1]; a.len() + 1];
            for i in 0..a.len() {
                for j in 0..b.len() {
                    table[i + 1][j + 1] = if a[i] == b[j] { table[i][j] + 1 } else { table[i][j + 1].max(table[i + 1][j]) };
                }
            }
            let found: usize = quick.iter().map(|r| r.2).sum();
            assert_eq!(found, table[a.len()][b.len()], "round {round}");
        }
    }

    #[test]
    fn hard_input_stays_quick() {
        let mut rnd = random(7);
        let begun = std::time::Instant::now();
        // The same few lines over and over, and two unrelated files.
        let a: Vec<u64> = (0..60_000).map(|_| rnd(4)).collect();
        let b: Vec<u64> = (0..60_000).map(|_| rnd(4)).collect();
        check(&a, &b, &match_runs(&a, &b, &vec![true; a.len()], &mut Effort::default()));
        let c: Vec<u64> = (0..60_000).map(|_| 10 + rnd(300)).collect();
        let d: Vec<u64> = (0..60_000).map(|_| 10 + rnd(300)).collect();
        check(&c, &d, &match_runs(&c, &d, &vec![true; c.len()], &mut Effort::default()));
        assert!(match_runs(&a, &c, &vec![true; a.len()], &mut Effort::default()).is_empty());
        assert!(begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());
    }

    #[test]
    fn blank_elements_need_company() {
        let mut quick = Effort { steps: 0, ..Effort::default() };
        assert!(match_runs(&[1, 0, 2], &[3, 0, 4], &[true, false, true], &mut quick).is_empty());
        assert!(match_runs(&[1, 0, 2], &[3, 0, 4], &[true, false, true], &mut Effort::default()).is_empty());
    }
}
