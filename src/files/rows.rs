//! Arranges the lines of all sides in rows, folds equal parts away and finds
//! the scroll position of each side.
use super::line::breaks;
use crate::text::diff::Region;
use std::collections::HashSet;
use std::ops::Range;

/// Equal lines kept around a change when the rest is folded away.
pub const CONTEXT: usize = 3;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Row {
    /// A line, or one part of it when long lines are wrapped.
    Line {
        line: u32,
        part: u32,
    },
    Fold {
        from: u32,
        to: u32,
        key: u32,
    },
}

/// Rows that belong together: one region, or the equal lines between two.
pub struct Seg {
    pub region: Option<usize>,
    pub rows: [Range<usize>; 3],
    /// Start and height on the shared scroll bar.
    pub v0: f32,
    pub vh: f32,
}

#[derive(Default)]
pub struct Rows {
    pub segs: Vec<Seg>,
    pub rows: [Vec<Row>; 3],
    pub total: f32,
    /// Letters per row of each side when long lines are wrapped.
    pub wrap: Option<[usize; 3]>,
    tab: usize,
}

pub struct Plan<'a> {
    pub texts: Vec<&'a [String]>,
    /// The sides that can be seen; the others don't make a region taller.
    pub seen: Vec<usize>,
    pub regions: &'a [Region],
    /// Equal parts are folded, except those that start at these lines.
    pub fold: Option<&'a HashSet<usize>>,
    pub wrap: Option<[usize; 3]>,
    pub tab: usize,
}

impl Rows {
    pub fn build(plan: &Plan) -> Rows {
        let mut out = Rows { wrap: plan.wrap, tab: plan.tab, ..Rows::default() };
        let mut pos = [0usize; 3];
        for g in 0..=plan.regions.len() {
            let last = g == plan.regions.len();
            let start = if last { plan.texts[0].len() } else { plan.regions[g].r[0].start };
            let same = start - pos[0];
            if same > 0 {
                let head = if g == 0 { 0 } else { CONTEXT };
                let tail = if last { 0 } else { CONTEXT };
                let fold = plan.fold.is_some_and(|open| !plan.regions.is_empty() && same > head + tail + 1 && !open.contains(&pos[0]));
                if fold {
                    out.equal(plan, pos, head);
                    let (from, to) = (pos.map(|p| p + head), pos.map(|p| p + same - tail));
                    out.seg(plan, None, |p, rows, _| rows.push(Row::Fold { from: from[p] as u32, to: to[p] as u32, key: pos[0] as u32 }));
                    out.equal(plan, to, tail);
                } else {
                    out.equal(plan, pos, same);
                }
            }
            if !last {
                let r = &plan.regions[g].r;
                out.seg(plan, Some(g), |p, rows, lines| lines(rows, r[p].clone()));
                pos = [r[0].end, r[1].end, r[2].end];
            }
        }
        out
    }

    /// Equal lines. Wrapped lines may need more rows on a narrower side; then
    /// each of them gets a segment of its own, so that they stay in line.
    fn equal(&mut self, plan: &Plan, from: [usize; 3], n: usize) {
        if n == 0 {
            return;
        }
        if plan.wrap.is_none() {
            return self.seg(plan, None, |p, rows, lines| lines(rows, from[p]..from[p] + n));
        }
        let mut done = 0;
        for k in 0..n {
            let tall = |p: usize| self.parts(&plan.texts[p][from[p] + k], p);
            let first = tall(plan.seen[0]);
            if plan.seen.iter().any(|p| tall(*p) != first) {
                if k > done {
                    self.seg(plan, None, |p, rows, lines| lines(rows, from[p] + done..from[p] + k));
                }
                self.seg(plan, None, |p, rows, lines| lines(rows, from[p] + k..from[p] + k + 1));
                done = k + 1;
            }
        }
        if n > done {
            self.seg(plan, None, |p, rows, lines| lines(rows, from[p] + done..from[p] + n));
        }
    }

    fn parts(&self, text: &str, p: usize) -> usize {
        self.wrap.map_or(1, |w| breaks(text, w[p], self.tab).len())
    }

    fn seg(&mut self, plan: &Plan, region: Option<usize>, fill: impl Fn(usize, &mut Vec<Row>, &dyn Fn(&mut Vec<Row>, Range<usize>))) {
        let mut rows: [Range<usize>; 3] = [0..0, 0..0, 0..0];
        for p in 0..plan.texts.len() {
            let mut all = std::mem::take(&mut self.rows[p]);
            let from = all.len();
            let lines = |rows: &mut Vec<Row>, r: Range<usize>| {
                for l in r {
                    let parts = self.parts(&plan.texts[p][l], p);
                    rows.extend((0..parts).map(|part| Row::Line { line: l as u32, part: part as u32 }));
                }
            };
            fill(p, &mut all, &lines);
            rows[p] = from..all.len();
            self.rows[p] = all;
        }
        let vh = plan.seen.iter().map(|p| rows[*p].len()).max().unwrap_or(0) as f32;
        self.segs.push(Seg { region, rows, v0: self.total, vh });
        self.total += vh;
    }

    /// The first row of a line; a folded line gives the row of its fold.
    pub fn of_line(&self, p: usize, line: usize) -> usize {
        let start = |r: &Row| match r {
            Row::Line { line, .. } => *line as usize,
            Row::Fold { from, .. } => *from as usize,
        };
        let rows = &self.rows[p];
        let after = rows.partition_point(|r| start(r) <= line);
        let mut at = after.saturating_sub(1);
        if let Some(Row::Line { part, .. }) = rows.get(at) {
            at -= *part as usize;
        }
        at
    }

    /// The row of a letter, and the letter and byte this row starts with.
    pub fn of_letter(&self, p: usize, line: usize, col: usize, text: &str) -> (usize, usize) {
        let row = self.of_line(p, line);
        let Some(w) = self.wrap else { return (row, 0) };
        let cuts = breaks(text, w[p], self.tab);
        let k = cuts.partition_point(|c| c.0 <= col).max(1) - 1;
        (row + k, cuts[k].0)
    }

    /// The letters and bytes a part of a line covers.
    pub fn part(&self, p: usize, part: usize, text: &str) -> (Range<usize>, Range<usize>) {
        let Some(w) = self.wrap else { return (0..usize::MAX, 0..text.len()) };
        let cuts = breaks(text, w[p], self.tab);
        let from = cuts.get(part).copied().unwrap_or((0, 0));
        match cuts.get(part + 1) {
            Some(to) => (from.0..to.0, from.1..to.1),
            None => (from.0..usize::MAX, from.1..text.len()),
        }
    }

    /// The rows of a line range; an empty range sits between two rows.
    pub fn span(&self, p: usize, r: &Range<usize>, lines: usize) -> (usize, usize) {
        let at = |l: usize| if l >= lines { self.rows[p].len() } else { self.of_line(p, l) };
        (at(r.start), at(r.end))
    }

    /// The first visible row of each side for a shared scroll position.
    pub fn tops(&self, v: f32, h: f32) -> [f32; 3] {
        let max = (self.total - h).max(0.0);
        if max == 0.0 {
            return [0.0; 3];
        }
        let v = v.clamp(0.0, max);
        // The line of sight wanders from the top edge to the bottom edge, so
        // that all sides reach both of their ends.
        let t = v / max;
        let at = v + t * h;
        let k = self.segs.partition_point(|s| s.v0 <= at).max(1) - 1;
        let s = &self.segs[k];
        let f = if s.vh > 0.0 { ((at - s.v0) / s.vh).min(1.0) } else { 1.0 };
        [0, 1, 2].map(|p| (s.rows[p].start as f32 + f * s.rows[p].len() as f32 - t * h).max(0.0))
    }

    /// The scroll position at which side `p` starts with row `top`.
    pub fn v_for(&self, p: usize, top: f32, h: f32) -> f32 {
        let (mut lo, mut hi) = (0.0, (self.total - h).max(0.0));
        for _ in 0..40 {
            let mid = (lo + hi) / 2.0;
            if self.tops(mid, h)[p] < top {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        hi
    }

    /// The segments that show up between two rows of a side.
    pub fn visible(&self, p: usize, top: f32, h: f32) -> Range<usize> {
        let a = self.segs.partition_point(|s| (s.rows[p].end as f32) < top);
        let b = self.segs.partition_point(|s| s.rows[p].start as f32 <= top + h);
        a..b.max(a)
    }
}

#[cfg(test)]
mod tests {
    use super::super::compare::{Key, Texts, compute};
    use super::*;
    use crate::text::{diff::Rules, syntax::Lang};

    fn lines(s: &str) -> Vec<String> {
        s.split('\n').map(String::from).collect()
    }

    fn regions(texts: &[&[String]]) -> Vec<Region> {
        let n = texts.len();
        let key = Key { revs: vec![0; n], langs: vec![Lang::default(); n], rules: Rules::default(), outline: false, load: 0 };
        compute(Texts { sides: texts, origin: None }, &vec![None; n], &key, None).unwrap().regions
    }

    #[test]
    fn both_sides_reach_both_ends() {
        let long: String = (0..200).map(|i| format!("line {i}\n")).collect();
        let (a, b) = (lines(&long), lines(&long.replace("line 90\n", &"extra\n".repeat(120))));
        let regions = regions(&[&a, &b]);
        let mut plan = Plan { texts: vec![&a, &b], seen: vec![0, 1], regions: &regions, fold: None, wrap: None, tab: 4 };
        let r = Rows::build(&plan);
        assert_eq!(r.tops(0.0, 30.0)[..2], [0.0, 0.0]);
        assert_eq!(r.tops(f32::MAX, 30.0)[..2], [201.0 - 30.0, 320.0 - 30.0]);
        for top in [0.0, 55.0, 90.0, 170.0] {
            assert!((r.tops(r.v_for(0, top, 30.0), 30.0)[0] - top).abs() < 0.1);
        }
        // Folded: the ends, three lines around the change, and the change.
        let open = HashSet::new();
        plan.fold = Some(&open);
        let r = Rows::build(&plan);
        assert_eq!((r.rows[0].len(), r.rows[1].len()), (1 + 3 + 1 + 3 + 1, 1 + 3 + 120 + 3 + 1));
        assert_eq!(r.span(0, &(90..91), a.len()), (4, 5));
        assert_eq!((r.of_line(0, 10), r.of_line(0, 88)), (0, 2));
        let open = HashSet::from([0]);
        plan.fold = Some(&open);
        assert_eq!(Rows::build(&plan).rows[0].len(), 91 + 3 + 1);
    }

    #[test]
    fn wrapped_lines_stay_side_by_side() {
        let a = lines("short\nthis line is long enough to be wrapped twice or more\nend\nX\nlast");
        let b = lines("short\nthis line is long enough to be wrapped twice or more\nend\nY\nlast");
        let regions = regions(&[&a, &b]);
        let plan = Plan { texts: vec![&a, &b], seen: vec![0, 1], regions: &regions, fold: None, wrap: Some([20, 60, 0]), tab: 4 };
        let r = Rows::build(&plan);
        assert_eq!((r.rows[0].len(), r.rows[1].len()), (4 + 3, 5));
        // "end" is in one segment on both sides, below the wrapped line.
        let seg = r.segs.iter().find(|s| s.rows[1].contains(&2)).unwrap();
        assert_eq!((seg.rows[0].start, seg.rows[1].start), (4, 2));
        let (row, start) = r.of_letter(0, 1, 25, &a[1]);
        assert_eq!((row, r.rows[0][row]), (2, Row::Line { line: 1, part: 1 }));
        assert_eq!(r.part(0, 1, &a[1]).0.start, start);
        assert_eq!((r.of_line(0, 1), r.of_line(0, 2)), (1, 4));
        assert_eq!(r.span(0, &(3..4), a.len()), (5, 6));
    }

    #[test]
    fn only_visible_segments_are_listed() {
        let a: Vec<String> = (0..1000).map(|i| i.to_string()).collect();
        let mut b = a.clone();
        (0..1000).step_by(10).for_each(|i| b[i] = "x".into());
        let regions = regions(&[&a, &b]);
        let r = Rows::build(&Plan { texts: vec![&a, &b], seen: vec![0, 1], regions: &regions, fold: None, wrap: None, tab: 4 });
        let v = r.visible(0, 500.0, 20.0);
        assert!(v.len() < 8 && r.segs[v.start].rows[0].end >= 500 && r.segs[v.end - 1].rows[0].start <= 520);
    }
}
