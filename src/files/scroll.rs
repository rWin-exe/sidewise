//! What part of the texts can be seen, and how the view gets from one difference
//! to the next.
use super::rows::{Plan, Row, Rows};
use super::*;

/// Where the view goes next.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Go {
    Caret(usize),
    /// A line of a side, in the upper part of the view.
    Top(usize, usize),
    Region(usize),
}

/// Everything the rows on screen depend on.
#[derive(Clone, PartialEq)]
pub(super) struct Arranged {
    seen: Vec<usize>,
    fold: Option<usize>,
    wrap: Option<[usize; 3]>,
    tab: usize,
    /// Linked and separate scrolling keep their places in different ways.
    sync: bool,
    revs: Vec<u64>,
    regions: u64,
}

impl FileView {
    /// Puts the lines into rows if anything about them changed.
    pub(super) fn arrange(&mut self, st: &Settings) {
        let now = Arranged {
            seen: self.visible_panes(),
            fold: self.collapse.then_some(self.unfolded.len()),
            wrap: st.wrap.then_some(self.cols),
            tab: st.tab_size,
            sync: st.sync_scroll,
            revs: self.panes.iter().map(|p| p.doc.rev).collect(),
            regions: self.turn,
        };
        if self.arranged.as_ref() == Some(&now) {
            return;
        }
        let plan = Plan {
            texts: self.panes.iter().map(|p| &p.doc.lines[..]).collect(),
            seen: now.seen.clone(),
            regions: &self.regions,
            fold: self.collapse.then_some(&self.unfolded),
            wrap: now.wrap,
            tab: now.tab,
        };
        self.rows = Rows::build(&plan);
        // The line at the top of the current side stays where it was.
        let p = if now.seen.contains(&self.focus) { self.focus } else { now.seen[0] };
        for (q, pane) in self.panes.iter_mut().enumerate() {
            let line = self.top[q].0.min(pane.doc.lines.len() - 1);
            pane.own = self.rows.of_line(q, line) as f32 + self.top[q].1;
            let tabs = |l: &str| l.bytes().filter(|b| *b == b'\t').count();
            pane.longest = pane.doc.lines.iter().map(|l| l.len() + tabs(l) * (now.tab - 1)).max().unwrap_or(0);
        }
        self.v = if self.top[p] == (0, 0.0) { 0.0 } else { self.rows.v_for(p, self.panes[p].own, self.h) };
        self.arranged = Some(now);
    }

    /// Notes which lines are at the top, to find them again later.
    pub(super) fn note_top(&mut self, sync: bool) {
        let tops = self.tops(sync);
        for (p, top) in tops.iter().enumerate().take(self.panes.len()) {
            let row = top.max(0.0) as usize;
            self.top[p] = match self.rows.rows[p].get(row) {
                Some(Row::Line { line, part }) => (*line as usize, top.fract() + *part as f32),
                Some(Row::Fold { from, .. }) => (*from as usize, top.fract()),
                None => (0, 0.0),
            };
        }
    }

    pub(super) fn tops(&self, sync: bool) -> [f32; 3] {
        if sync {
            return self.rows.tops(self.v, self.h);
        }
        let mut out = [0.0; 3];
        for (p, pane) in self.panes.iter().enumerate() {
            out[p] = pane.own.clamp(0.0, (self.rows.rows[p].len() as f32 - self.h).max(0.0));
        }
        out
    }

    pub(super) fn scroll(&mut self, p: usize, by: f32, sync: bool) {
        if sync {
            self.v = (self.v + by).clamp(0.0, (self.rows.total - self.h).max(0.0));
        } else {
            let max = (self.rows.rows[p].len() as f32 - self.h).max(0.0);
            self.panes[p].own = (self.panes[p].own + by).clamp(0.0, max);
        }
    }

    /// Scrolls up or down until the cursor or a difference can be seen.
    pub(super) fn scroll_to(&mut self, sync: bool) {
        let Some(go) = self.go.take() else { return };
        let h = self.h;
        let top_for = |v: &mut FileView, p: usize, top: f32| {
            if sync {
                v.v = v.rows.v_for(p, top, h);
            } else {
                v.panes[p].own = top.clamp(0.0, (v.rows.rows[p].len() as f32 - h).max(0.0));
            }
        };
        match go {
            Go::Caret(p) => {
                let c = self.panes[p].caret;
                let row = self.rows.of_letter(p, c.line, c.col, &self.panes[p].doc.lines[c.line]).0 as f32;
                let top = self.tops(sync)[p];
                if row < top {
                    top_for(self, p, row);
                } else if row + 1.5 > top + h {
                    top_for(self, p, row + 1.5 - h);
                }
            }
            Go::Top(p, line) => {
                let row = self.rows.of_line(p, line.min(self.panes[p].doc.lines.len() - 1)) as f32;
                top_for(self, p, row - 3.0);
            }
            Go::Region(i) => {
                let Some(r) = self.regions.get(i).map(|r| r.r.clone()) else { return };
                let seen = self.visible_panes();
                // Aim at a side that has lines there.
                let p = if seen.contains(&self.focus) && !r[self.focus].is_empty() {
                    self.focus
                } else {
                    *seen.iter().max_by_key(|p| r[**p].len()).unwrap()
                };
                for q in if sync { vec![p] } else { seen } {
                    let row = self.rows.span(q, &r[q], self.panes[q].doc.lines.len()).0 as f32;
                    top_for(self, q, row - (h / 3.0).floor());
                }
            }
        }
    }

    pub(super) fn show_region(&mut self, a: usize, focus: bool) {
        self.active = Some(a);
        let r = self.regions[a].r.clone();
        for (q, pane) in self.panes.iter_mut().enumerate() {
            pane.caret = pane.doc.clamp(Pos { line: r[q].start, col: 0 });
            pane.anchor = pane.caret;
            pane.goal = None;
        }
        self.go = Some(Go::Region(a));
        self.grab_focus |= focus;
    }

    /// The next difference in a direction, seen from the current one or, when
    /// there is none, from the cursor.
    pub(super) fn neighbour(&self, forward: bool, conflicts: bool) -> Option<usize> {
        let f = self.focus;
        let line = self.panes[f].caret.line;
        let ok = |i: &usize| !conflicts || self.regions[*i].conflict;
        match (self.active, forward) {
            (Some(a), true) => self.live().filter(ok).find(|i| *i > a),
            (Some(a), false) => self.live().filter(ok).rev().find(|i| *i < a),
            (None, true) => self.live().filter(ok).find(|i| self.regions[*i].r[f].start >= line),
            (None, false) => self.live().filter(ok).rev().find(|i| self.regions[*i].r[f].start <= line),
        }
    }

    pub(super) fn step(&mut self, forward: bool, conflicts: bool) {
        match self.neighbour(forward, conflicts) {
            Some(i) => self.show_region(i, true),
            None => {
                let what = if conflicts { "conflict" } else { "difference" };
                let any = self.live().any(|i| !conflicts || self.regions[i].conflict);
                let say = match (any, forward) {
                    (false, _) => format!("There is no {what}."),
                    (_, true) => format!("This is the last {what}."),
                    _ => format!("This is the first {what}."),
                };
                self.message = Some(say.into());
            }
        }
    }

    /// The change to act on: the active one, or the one at the cursor.
    pub(super) fn current(&self) -> Option<usize> {
        let f = self.focus;
        let line = self.panes[f].caret.line;
        self.active.filter(|a| *a < self.regions.len()).or_else(|| {
            self.live().find(|i| {
                let r = &self.regions[*i].r[f];
                r.contains(&line) || (r.is_empty() && r.start == line)
            })
        })
    }

    /// Folds the equal lines at the cursor, or shows them again.
    pub(super) fn fold_here(&mut self) {
        let line = self.panes[self.focus].caret.line;
        let mut start = [0; 3];
        for r in &self.regions {
            if r.r[self.focus].contains(&line) {
                self.message = Some("Only equal lines can be folded.".into());
                return;
            }
            if r.r[self.focus].start > line {
                break;
            }
            start = [r.r[0].end, r.r[1].end, r.r[2].end];
        }
        if !self.collapse {
            // Everything else stays open.
            self.collapse = true;
            self.unfolded = self.regions.iter().map(|r| r.r[0].end).chain([0]).collect();
        }
        if !self.unfolded.remove(&start[0]) {
            self.unfolded.insert(start[0]);
        }
        self.arranged = None;
    }
}
