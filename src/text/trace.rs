//! Follows what becomes of the lines of a text while it is edited.
//!
//! Comparing the text with what it was before leaves doubts wherever a line is
//! there more than once. Whoever changes the text knows it for sure.
use super::diff::hash_text;
use super::runs::{Effort, Run, match_runs};
use std::ops::Range;

/// Lines of the first text, and those that stand in their place now.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    was: Range<usize>,
    now: Range<usize>,
    /// Not looked at yet: some of the lines may be back to what they were.
    fresh: bool,
}

/// Everything that changed, in order. Between the parts all is as it was.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace {
    parts: Vec<Part>,
}

/// Up to this many lines are searched for those that are back.
const MOST: usize = 2000;

/// Whether two ranges share a line, or one of them is a place inside of the other,
/// or both are the same place. To be next to each other isn't enough.
fn overlap(a: &Range<usize>, b: &Range<usize>) -> bool {
    (a.start < b.end && b.start < a.end) || (a.is_empty() && a == b)
}

impl Trace {
    /// Lines `at..at + old` gave way to `new` others.
    pub fn note(&mut self, at: usize, old: usize, new: usize) {
        let c = at..at + old;
        let first = self.parts.partition_point(|p| p.now.end <= c.start && !overlap(&p.now, &c));
        let end = first + self.parts[first..].iter().take_while(|p| overlap(&p.now, &c)).count();
        // All parts it concerns become one with it.
        let (was, now) = match &self.parts[first..end] {
            [] => {
                let start = self.parts[..first].last().map_or(c.start, |p| p.was.end + c.start - p.now.end);
                (start..start + old, c)
            }
            all => {
                let (a, b) = (&all[0], &all[all.len() - 1]);
                let now = a.now.start.min(c.start)..b.now.end.max(c.end);
                (a.was.start - (a.now.start - now.start)..b.was.end + (now.end - b.now.end), now)
            }
        };
        let now = now.start..now.end + new - old;
        let left = (!was.is_empty() || !now.is_empty()).then_some(Part { was, now, fresh: true });
        for p in &mut self.parts[end..] {
            p.now = p.now.start + new - old..p.now.end + new - old;
        }
        self.parts.splice(first..end, left);
    }

    /// The same for lines that were exchanged as a whole. Those that are in both
    /// versions stayed what they were. `was` is the first text and `now` the one
    /// after the change.
    pub fn note_lines(&mut self, at: usize, old: &[String], new: usize, was: &[String], now: &[String]) {
        let new = &now[at..at + new];
        let runs = if old.len() == new.len() { vec![] } else { common(old, new) };
        for (a, b) in gaps(old, new, &runs).iter().rev() {
            self.note(at + a.start, a.len(), b.len());
        }
        self.settle(was, now);
    }

    /// Lines that were gone can be back, for example with the version of a side.
    fn settle(&mut self, was: &[String], now: &[String]) {
        let all = std::mem::take(&mut self.parts);
        let touch = |a: &Part, b: &Part| a.was.end == b.was.start && a.now.end == b.now.start;
        for group in all.chunk_by(touch) {
            let (first, last) = (&group[0], &group[group.len() - 1]);
            let (a, b) = (first.was.start..last.was.end, first.now.start..last.now.end);
            let small = a.len().max(b.len()) <= MOST;
            let (x, y) = (&was[a.clone()], &now[b.clone()]);
            let runs = if small && group.iter().any(|p| p.fresh) { common(x, y) } else { vec![] };
            if runs.is_empty() {
                self.parts.extend(group.iter().map(|p| Part { fresh: false, ..p.clone() }));
                continue;
            }
            self.parts.extend(gaps(x, y, &runs).into_iter().map(|(r, s)| Part {
                was: a.start + r.start..a.start + r.end,
                now: b.start + s.start..b.start + s.end,
                fresh: false,
            }));
        }
    }

    /// Where lines of the first text are now, or a place between two of them.
    /// `None` when something else was written there; next to it doesn't matter.
    pub fn place(&self, lines: &Range<usize>) -> Option<Range<usize>> {
        let after = self.parts.partition_point(|p| p.was.end <= lines.start && !overlap(&p.was, lines));
        if self.parts.get(after).is_some_and(|p| overlap(&p.was, lines)) {
            return None;
        }
        let start = self.parts[..after].last().map_or(lines.start, |p| p.now.end + lines.start - p.was.end);
        Some(start..start + lines.len())
    }

    /// Whether it leads from one text to the other.
    #[cfg(test)]
    pub fn fits(&self, was: &[String], now: &[String]) -> bool {
        let (mut i, mut j) = (0, 0);
        for p in &self.parts {
            if was.get(i..p.was.start) != now.get(j..p.now.start) || p.was.start < i {
                return false;
            }
            (i, j) = (p.was.end, p.now.end);
        }
        was.get(i..) == now.get(j..)
    }
}

/// The lines two versions have in common.
fn common(old: &[String], new: &[String]) -> Vec<Run> {
    let sums = |l: &[String]| l.iter().map(|l| hash_text(l)).collect::<Vec<u64>>();
    match_runs(&sums(old), &sums(new), &vec![true; old.len()], &mut Effort::default())
}

/// What lies between them, in pieces as small as possible.
fn gaps(old: &[String], new: &[String], runs: &[Run]) -> Vec<(Range<usize>, Range<usize>)> {
    let (mut out, mut i, mut j) = (vec![], 0, 0);
    for (a, b, n) in runs.iter().copied().chain([(old.len(), new.len(), 0)]) {
        if a - i == b - j {
            // Every line became another one.
            out.extend((0..a - i).filter(|k| old[i + k] != new[j + k]).map(|k| (i + k..i + k + 1, j + k..j + k + 1)));
        } else {
            out.push((i..a, j..b));
        }
        (i, j) = (a + n, b + n);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::random;

    /// Edits at random, with lines that can't be confused: every line knows
    /// whether it is still one of the first text.
    #[test]
    fn every_line_is_found_again() {
        let mut rnd = random(3);
        for round in 0..crate::testing::rounds(300) {
            let was: Vec<String> = (0..3 + rnd(12)).map(|i| format!("{i}")).collect();
            let (mut now, mut trace) = (was.clone(), Trace::default());
            for step in 0..1 + rnd(8) {
                let at = rnd(now.len() + 1);
                let old = rnd(4).min(now.len() - at);
                let new = rnd(4);
                now.splice(at..at + old, (0..new).map(|k| format!("new {step} {k}")));
                trace.note(at, old, new);
                assert!(trace.fits(&was, &now), "round {round}: {now:?} {trace:?}");
            }
            let find = |l: usize| now.iter().position(|x| *x == was[l]);
            for a in 0..=was.len() {
                for b in a + 1..=was.len().min(a + 3) {
                    let all: Option<Vec<usize>> = (a..b).map(find).collect();
                    let want = all.filter(|l| l.windows(2).all(|w| w[0] + 1 == w[1])).map(|l| l[0]..l[0] + l.len());
                    assert_eq!(trace.place(&(a..b)), want, "round {round}: {a}..{b} in {now:?} {trace:?}");
                }
                // A place between two lines that are both there.
                if let (Some(above), Some(below)) = (a.checked_sub(1).and_then(find), was.get(a).and_then(|_| find(a))) {
                    let want = (above + 1 == below).then_some(below..below);
                    assert_eq!(trace.place(&(a..a)), want, "round {round}: {a} in {now:?} {trace:?}");
                }
            }
        }
    }

    #[test]
    fn small_steps_leave_the_places_between_lines() {
        let lines = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        let (was, mut now, mut trace) = (lines("a b c d"), lines("a b c d"), Trace::default());
        let mut put = |trace: &mut Trace, r: Range<usize>, new: &str| {
            let new = if new.is_empty() { vec![] } else { lines(new) };
            let n = new.len();
            let old: Vec<String> = now.splice(r.clone(), new).collect();
            trace.note_lines(r.start, &old, n, &was, &now);
            assert!(trace.fits(&was, &now));
        };
        // One line after the other gets another text.
        put(&mut trace, 1..3, "B C");
        assert_eq!((trace.place(&(2..2)), trace.place(&(1..2)), trace.place(&(3..4))), (Some(2..2), None, Some(3..4)));
        // Something new is put between them.
        put(&mut trace, 2..2, "new");
        assert_eq!((trace.place(&(2..2)), trace.place(&(1..1)), trace.place(&(3..3))), (None, Some(1..1), Some(4..4)));
        // One step takes something new away and brings an old line back.
        put(&mut trace, 1..4, "b");
        assert_eq!((trace.place(&(1..2)), trace.place(&(2..3)), trace.place(&(3..4))), (Some(1..2), None, Some(2..3)));
        put(&mut trace, 2..2, "c");
        assert_eq!(trace, Trace::default());
    }
}
