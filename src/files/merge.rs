//! Takes changes from one side to another, and ends a merge that Git waits for.
use super::*;
use crate::text::merge;

/// Set when another program, such as Git, waits for the merged file.
pub struct MergeTool {
    pub accepted: bool,
    /// The common original of both versions.
    pub(super) base: String,
    /// The merged file while the common original is shown in its place.
    pub(super) aside: Option<Pane>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Place {
    Replace,
    Before,
    After,
    Remove,
}

impl FileView {
    /// Puts the common original in the place of the merged file, or takes it away.
    pub(super) fn show_base(&mut self, on: bool) {
        let lang = self.panes[1].lang;
        let Some(m) = self.merge.as_mut().filter(|m| m.aside.is_some() != on) else { return };
        let other = m.aside.take().unwrap_or_else(|| {
            let mut p = Pane::new(Doc::from_text(&m.base, Enc::Utf8, None));
            (p.title, p.lang, p.fixed) = (Some("Common original".into()), lang, true);
            p.begin();
            p
        });
        let was = std::mem::replace(&mut self.panes[1], other);
        m.aside = on.then_some(was);
        self.other_texts();
    }

    /// How many conflicts, and how many changes only one side made, the merged
    /// file doesn't hold yet.
    pub(super) fn missing(&self) -> (usize, usize) {
        let conflicts = self.open.iter().filter(|o| o.conflict).count();
        (conflicts, self.open.len() - conflicts)
    }

    /// Whether a side holds a merged text and no longer the file it began as.
    pub(super) fn is_result(&self, p: usize) -> bool {
        p == 1 && (self.merge.is_some() || (self.three() && self.result_saved))
    }

    pub(super) fn may_change(&mut self, p: usize) -> bool {
        let why = match &self.panes[p] {
            p if p.doc.binary => NOT_TEXT,
            p if p.fixed => "This is the common original. Show the merged file again to change it.",
            _ => return true,
        };
        self.message = Some(why.into());
        false
    }

    pub(super) fn merge_region(&mut self, i: usize, from: usize, to: usize, place: Place) {
        if !self.may_change(to) || self.panes[from].doc.binary {
            return;
        }
        let r = &self.regions[i].r;
        let (src, dst) = (r[from].clone(), r[to].clone());
        let lines = if place == Place::Remove { vec![] } else { self.panes[from].doc.lines[src].to_vec() };
        let at = match place {
            Place::Before => dst.start..dst.start,
            Place::After => dst.end..dst.end,
            _ => dst.clone(),
        };
        let line = if place == Place::After { dst.end } else { dst.start };
        self.panes[to].doc.replace_lines(at, lines);
        self.then = Some(Then::Near(to, line));
        self.active = None;
        self.focus = to;
        self.grab_focus = true;
    }

    /// From which side to which side a sideways copy goes. With three files the
    /// middle is always the target.
    pub(super) fn route(&self, to_right: bool) -> (usize, usize) {
        match (self.panes.len(), to_right) {
            (3, true) => (0, 1),
            (3, false) => (2, 1),
            (_, true) => (0, 1),
            (_, false) => (1, 0),
        }
    }

    pub(super) fn merge_side(&mut self, to_right: bool, place: Place) {
        match self.current() {
            Some(i) => {
                let (from, to) = self.route(to_right);
                self.merge_region(i, from, to, place);
            }
            None => self.message = Some(PICK_FIRST.into()),
        }
    }

    pub(super) fn merge_all(&mut self, from: usize, to: usize) {
        if !self.may_change(to) || self.panes[from].doc.binary {
            return;
        }
        let n = self.panes[to].doc.lines.len();
        let all = self.panes[from].doc.lines.clone();
        self.panes[to].doc.replace_lines(0..n, all);
        // Undo is meant for the side that just changed.
        (self.focus, self.grab_focus) = (to, true);
        self.active = None;
    }

    /// Takes over every change that only one side made and that isn't there yet.
    pub(super) fn auto_merge(&mut self) {
        if !self.may_change(1) {
            return;
        }
        if self.panes.iter().any(|p| p.doc.binary) {
            self.message = Some(NOT_TEXT.into());
            return;
        }
        let [l, mid, r] = [0, 1, 2].map(|p| &self.panes[p].doc.lines[..]);
        let (new, done) = merge::apply(&self.open, l, mid, r);
        if done == 0 || !self.exact() {
            self.message = Some("Nothing to merge automatically.".into());
            return;
        }
        let (n, conflicts) = (mid.len(), self.missing().0);
        self.panes[1].doc.replace_lines(0..n, new);
        self.merged = Some(self.panes[1].doc.rev);
        (self.focus, self.grab_focus) = (1, true);
        self.active = None;
        self.then = Some(Then::Conflict);
        let left =
            if conflicts == 0 { "There are no conflicts.".into() } else { format!("{} left for you.", plural(conflicts, "conflict")) };
        self.message = Some(format!("Merged {}. {left}", plural(done, "change")).into());
    }

    /// Ends the merge as soon as it is clear that nothing is missing in it.
    pub(super) fn accept_merge(&mut self) {
        self.show_base(false);
        self.then = Some(Then::Accept);
    }

    /// Saves the merged file and ends the merge. Asks first if a change would get
    /// lost by that, unless `anyway` says that this is meant.
    pub(super) fn finish(&mut self, anyway: bool) {
        if !anyway && !self.open.is_empty() {
            self.ask = Some(Ask::Unfinished);
            return;
        }
        if self.save(1, false, true) == Saved::Yes {
            if let Some(m) = &mut self.merge {
                m.accepted = true;
            }
            // The other two are only versions to look at.
            self.events.push(Event::Finished);
        }
    }

    /// Takes a whole version as the merged file and ends the merge.
    pub(super) fn take_all(&mut self, p: usize) {
        self.show_base(false);
        if p == 1 {
            // The middle holds the common original until it is edited.
            while self.panes[1].doc.undo().is_some() {}
        } else {
            self.merge_all(p, 1);
        }
        self.finish(true);
    }
}
