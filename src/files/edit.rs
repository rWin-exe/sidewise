//! The cursor, typing, selecting and the mouse inside a text.
use super::line::Metrics;
use super::rows::Row;
use super::*;
use eframe::egui::{Event, EventFilter, ImeEvent, Key, Modifiers, Response, Ui, ViewportCommand};

/// The text keeps these keys for itself while the cursor is in it.
pub(super) const KEEP: EventFilter = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };

fn class(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if c.is_alphanumeric() || c == '_' {
        1
    } else {
        2
    }
}

/// The word or run of signs around a letter.
fn word_at(line: &str, col: usize) -> (usize, usize) {
    let c: Vec<char> = line.chars().collect();
    let Some(last) = c.len().checked_sub(1) else { return (0, 0) };
    // Behind the end of a word the word itself is meant.
    let mut from = col.min(last);
    if class(c[from]) != 1 && from > 0 && class(c[from - 1]) == 1 {
        from -= 1;
    }
    let (k, mut to) = (class(c[from]), from);
    while from > 0 && class(c[from - 1]) == k {
        from -= 1;
    }
    while to < c.len() && class(c[to]) == k {
        to += 1;
    }
    (from, to)
}

impl FileView {
    pub(super) fn move_to(&mut self, p: usize, to: Pos, keep_anchor: bool) {
        let pane = &mut self.panes[p];
        pane.caret = pane.doc.clamp(to);
        if !keep_anchor {
            pane.anchor = pane.caret;
        }
        pane.goal = None;
        self.go = Some(Go::Caret(p));
    }

    fn select(&mut self, p: usize, from: Pos, to: Pos) {
        self.move_to(p, to, false);
        self.panes[p].anchor = self.panes[p].doc.clamp(from);
    }

    pub(super) fn type_in(&mut self, p: usize, text: &str, typed: bool) {
        let (a, b) = self.panes[p].selection();
        if (a == b && text.is_empty()) || !self.may_change(p) {
            return;
        }
        let to = self.panes[p].doc.replace(a, b, text, typed);
        self.move_to(p, to, false);
    }

    pub(super) fn edit_command(&mut self, cmd: Cmd, ctx: &Context) {
        let f = self.focus;
        let pane = &mut self.panes[f];
        let line = pane.caret.line;
        match cmd {
            Cmd::Undo | Cmd::Redo => {
                let to = if cmd == Cmd::Undo { pane.doc.undo() } else { pane.doc.redo() };
                if let Some(to) = to {
                    self.move_to(f, to, false);
                }
            }
            Cmd::Copy | Cmd::Cut => {
                let (a, b) = pane.selection();
                if a < b {
                    ctx.copy_text(pane.doc.slice(a, b));
                    if cmd == Cmd::Cut {
                        self.type_in(f, "", false);
                    }
                }
            }
            Cmd::Paste => {
                self.grab_focus = true;
                ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
            }
            Cmd::SelectAll => {
                pane.anchor = Pos::default();
                pane.caret = pane.doc.end();
                self.grab_focus = true;
            }
            Cmd::Find | Cmd::Replace => self.open_find(cmd == Cmd::Replace),
            Cmd::FindNext | Cmd::FindPrev => self.find_step(cmd == Cmd::FindNext),
            Cmd::GotoLine => self.goto = Some(String::new()),
            Cmd::BookmarkToggle => {
                if !pane.bookmarks.remove(&line) {
                    pane.bookmarks.insert(line);
                }
            }
            Cmd::BookmarkClear => pane.bookmarks.clear(),
            Cmd::BookmarkNext | Cmd::BookmarkPrev => {
                let marks = &pane.bookmarks;
                let to = if cmd == Cmd::BookmarkNext {
                    marks.range(line + 1..).next().or(marks.first())
                } else {
                    marks.range(..line).next_back().or(marks.last())
                };
                if let Some(line) = to.copied() {
                    self.active = None;
                    self.move_to(f, Pos { line, col: 0 }, false);
                    self.grab_focus = true;
                }
            }
            _ => {}
        }
    }

    /// Everything typed while the cursor is in side `p`.
    pub(super) fn keys(&mut self, ui: &Ui, p: usize, m: &Metrics, st: &Settings) {
        let (events, alt) = ui.input(|i| (i.events.clone(), i.modifiers.alt));
        // Alt with a letter belongs to menus, except where it writes letters.
        let writes = !alt || cfg!(target_os = "macos");
        for e in events {
            let was = (self.panes[p].caret, self.panes[p].doc.rev);
            match e {
                Event::Text(t) if writes && !t.chars().any(char::is_control) => self.type_in(p, &t, true),
                Event::Ime(ImeEvent::Preedit { text, .. }) => self.half_typed = text,
                Event::Ime(ImeEvent::Commit(t)) => {
                    self.half_typed.clear();
                    if t != "\n" && t != "\r" {
                        self.type_in(p, &t, true);
                    }
                }
                Event::Paste(t) => self.type_in(p, &t, false),
                Event::Copy => self.edit_command(Cmd::Copy, ui.ctx()),
                Event::Cut => self.edit_command(Cmd::Cut, ui.ctx()),
                Event::Key { key, pressed: true, modifiers, .. } if !modifiers.alt => self.key(ui, p, key, modifiers, m, st),
                _ => {}
            }
            if was != (self.panes[p].caret, self.panes[p].doc.rev) {
                self.active = None;
                self.moved = Instant::now();
                // The next key needs to know the new rows.
                self.refresh(ui.ctx(), st);
            }
        }
    }

    fn left(&self, p: usize, word: bool) -> Pos {
        let (d, c) = (&self.panes[p].doc, self.panes[p].caret);
        if c.col == 0 {
            return if c.line == 0 { c } else { Pos { line: c.line - 1, col: d.len(c.line - 1) } };
        }
        let mut col = c.col - 1;
        if word {
            let l: Vec<char> = d.lines[c.line].chars().collect();
            while col > 0 && class(l[col]) == 0 {
                col -= 1;
            }
            while col > 0 && class(l[col - 1]) == class(l[col]) {
                col -= 1;
            }
        }
        Pos { line: c.line, col }
    }

    fn right(&self, p: usize, word: bool) -> Pos {
        let (d, c) = (&self.panes[p].doc, self.panes[p].caret);
        let n = d.len(c.line);
        if c.col >= n {
            return if c.line + 1 < d.lines.len() { Pos { line: c.line + 1, col: 0 } } else { c };
        }
        let mut col = c.col + 1;
        if word {
            let l: Vec<char> = d.lines[c.line].chars().collect();
            while col < n && class(l[col]) == class(l[col - 1]) {
                col += 1;
            }
            while col < n && class(l[col]) == 0 {
                col += 1;
            }
        }
        Pos { line: c.line, col }
    }

    /// Moves the cursor up or down and keeps its place in the row.
    fn by_rows(&mut self, ui: &Ui, p: usize, n: isize, m: &Metrics, select: bool) {
        let pane = &self.panes[p];
        let c = pane.caret;
        let text = &pane.doc.lines[c.line];
        let (row, start) = self.rows.of_letter(p, c.line, c.col, text);
        let rows = &self.rows.rows[p];
        let goal = pane.goal.unwrap_or_else(|| {
            let bytes = match rows[row] {
                Row::Line { part, .. } => self.rows.part(p, part as usize, text).1,
                Row::Fold { .. } => 0..text.len(),
            };
            m.places(ui, &text[bytes]).cursor(c.col - start, None)
        });
        let step = |r: usize, n: isize| r.saturating_add_signed(n).min(rows.len() - 1);
        let mut r = step(row, n);
        if matches!(rows[r], Row::Fold { .. }) {
            r = step(r, n.signum());
        }
        if let Row::Line { line, part } = rows[r] {
            let line = line as usize;
            let text = &pane.doc.lines[line];
            let (letters, bytes) = self.rows.part(p, part as usize, text);
            let col = (letters.start + m.places(ui, &text[bytes]).gap_at(goal)).min(letters.end.max(1) - 1);
            self.move_to(p, Pos { line, col }, select);
            self.panes[p].goal = Some(goal);
        }
    }

    fn key(&mut self, ui: &Ui, p: usize, key: Key, k: Modifiers, m: &Metrics, st: &Settings) {
        let d = &self.panes[p].doc;
        let c = self.panes[p].caret;
        let (a, b) = self.panes[p].selection();
        let page = (self.h as isize - 2).max(1);
        // Windows reports these as clipboard events, the others as plain keys.
        if !cfg!(windows) {
            let clip = match key {
                Key::Insert if k.command => Some(Cmd::Copy),
                Key::Insert if k.shift => Some(Cmd::Paste),
                Key::Delete if k.shift && a < b => Some(Cmd::Cut),
                _ => None,
            };
            if let Some(cmd) = clip {
                return self.edit_command(cmd, ui.ctx());
            }
        }
        let to = match key {
            Key::ArrowLeft if !k.shift && !k.command && a < b => a,
            Key::ArrowRight if !k.shift && !k.command && a < b => b,
            Key::ArrowLeft => self.left(p, k.command),
            Key::ArrowRight => self.right(p, k.command),
            Key::ArrowUp | Key::ArrowDown if k.command => {
                let by = if key == Key::ArrowUp { -1.0 } else { 1.0 };
                return self.scroll(p, by, st.sync_scroll);
            }
            Key::ArrowUp => return self.by_rows(ui, p, -1, m, k.shift),
            Key::ArrowDown => return self.by_rows(ui, p, 1, m, k.shift),
            Key::PageUp | Key::PageDown => {
                let n = if key == Key::PageUp { -page } else { page };
                self.scroll(p, n as f32, st.sync_scroll);
                return self.by_rows(ui, p, n, m, k.shift);
            }
            Key::Home if k.command => Pos::default(),
            Key::End if k.command => d.end(),
            Key::Home => {
                let text = d.lines[c.line].chars().take_while(|c| c.is_whitespace()).count();
                Pos { line: c.line, col: if c.col == text { 0 } else { text } }
            }
            Key::End => Pos { line: c.line, col: d.len(c.line) },
            Key::Backspace | Key::Delete => {
                if !self.may_change(p) {
                    return;
                }
                if a == b {
                    let other = if key == Key::Backspace { self.left(p, k.command) } else { self.right(p, k.command) };
                    self.panes[p].anchor = other;
                }
                return self.type_in(p, "", a == b && !k.command);
            }
            Key::Enter => {
                let indent: String = d.lines[a.line].chars().take(a.col).take_while(|c| c.is_whitespace()).collect();
                return self.type_in(p, &format!("\n{indent}"), false);
            }
            Key::Tab if st.tab_moves => return self.next_side(!k.shift),
            Key::Tab if !k.command => return self.tab(p, k.shift, st.tab_size),
            _ => return,
        };
        self.move_to(p, to, k.shift);
    }

    /// Writes a tab, or moves whole lines in and out.
    fn tab(&mut self, p: usize, out: bool, size: usize) {
        if !self.may_change(p) {
            return;
        }
        let d = &self.panes[p].doc;
        let (a, b) = self.panes[p].selection();
        let tabs = d.lines.iter().any(|l| l.starts_with('\t'));
        if a.line == b.line && !out {
            let to_stop = size - a.col % size;
            return self.type_in(p, &if tabs { "\t".into() } else { " ".repeat(to_stop) }, true);
        }
        let last = if b.col == 0 && b.line > a.line { b.line - 1 } else { b.line };
        let unit = if tabs { "\t".to_string() } else { " ".repeat(size) };
        let shift = |l: &String| {
            if !out {
                return if l.is_empty() { l.clone() } else { format!("{unit}{l}") };
            }
            let spaces = l.bytes().take(size).take_while(|c| *c == b' ').count();
            l.strip_prefix('\t').unwrap_or(&l[spaces..]).to_string()
        };
        let new: Vec<String> = d.lines[a.line..=last].iter().map(shift).collect();
        let moved = new[0].chars().count() as isize - d.len(a.line) as isize;
        self.panes[p].doc.replace_lines(a.line..last + 1, new);
        if a.line == b.line {
            let by = |c: Pos| Pos { line: c.line, col: c.col.saturating_add_signed(moved) };
            self.select(p, by(self.panes[p].anchor), by(self.panes[p].caret));
        } else {
            let end = Pos { line: last, col: self.panes[p].doc.len(last) };
            self.select(p, Pos { line: a.line, col: 0 }, end);
        }
    }

    /// Clicks and drags. `numbers` is the right edge of the line numbers and
    /// `left` the place where the first letter of a row starts.
    pub(super) fn mouse(&mut self, ui: &Ui, p: usize, resp: &Response, (numbers, left): (f32, f32), m: &Metrics, st: &Settings) {
        let rect = resp.rect;
        let top = self.tops(st.sync_scroll)[p];
        let row_at = |v: &FileView, y: f32| (((y - rect.top()) / m.row + top).max(0.0) as usize).min(v.rows.rows[p].len() - 1);
        if let Some(at) = resp.hover_pos() {
            let fold = matches!(self.rows.rows[p][row_at(self, at.y)], Row::Fold { .. });
            ui.ctx().set_cursor_icon(match (fold, at.x < numbers) {
                (true, _) => egui::CursorIcon::PointingHand,
                (_, true) => egui::CursorIcon::Default,
                _ => egui::CursorIcon::Text,
            });
        }
        let Some(at) = resp.interact_pointer_pos() else { return };
        let (pressed, down, shift) = ui.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.modifiers.shift));
        let menu = resp.secondary_clicked();
        if !(down || menu || resp.clicked() || resp.drag_stopped()) {
            return;
        }
        self.focus = p;
        resp.request_focus();
        self.moved = Instant::now();
        let (line, part) = match self.rows.rows[p][row_at(self, at.y)] {
            Row::Line { line, part } => (line as usize, part as usize),
            Row::Fold { key, .. } => {
                if resp.clicked() {
                    self.unfolded.insert(key as usize);
                }
                return;
            }
        };
        let text = &self.panes[p].doc.lines[line];
        let (letters, bytes) = self.rows.part(p, part, text);
        let places = m.places(ui, &text[bytes]);
        let col = (letters.start + places.gap_at(at.x - left)).min(letters.end.max(1) - 1);
        let to = Pos { line, col };
        let (a, b) = self.panes[p].selection();
        if resp.triple_clicked() || (pressed && at.x < numbers && !shift) {
            // A whole line; dragging on takes more of them.
            let d = &self.panes[p].doc;
            let next = if line + 1 < d.lines.len() { Pos { line: line + 1, col: 0 } } else { d.end() };
            (self.panes[p].anchor, self.panes[p].caret) = (Pos { line, col: 0 }, next);
            self.lines_only = !resp.triple_clicked();
        } else if resp.double_clicked() {
            let (from, end) = word_at(text, col);
            (self.panes[p].anchor, self.panes[p].caret) = (Pos { line, col: from }, Pos { line, col: end });
        } else if menu {
            if !(a <= to && to <= b && a < b) {
                (self.panes[p].caret, self.panes[p].anchor) = (to, to);
            }
        } else if pressed {
            self.lines_only = false;
            self.panes[p].caret = to;
            if !shift {
                self.panes[p].anchor = to;
            }
        } else if down && resp.dragged() {
            let first = self.panes[p].anchor;
            self.panes[p].caret = match self.lines_only {
                true if line >= first.line => self.panes[p].doc.clamp(Pos { line: line + 1, col: 0 }),
                true => Pos { line, col: 0 },
                _ => to,
            };
            // Beyond the edge the text moves along, faster with more distance.
            let far = (at.y - rect.bottom()).max(0.0) + (at.y - rect.top()).min(0.0);
            if far != 0.0 {
                let time = ui.input(|i| i.stable_dt).min(0.1);
                self.scroll(p, (far.signum() * 6.0 + far / m.row * 8.0) * time, st.sync_scroll);
                ui.ctx().request_repaint();
            }
        }
        // Where the direction of a text changes, the cursor stands where the mouse is.
        let here = places.cursor(col - letters.start, Some(at.x - left));
        self.panes[p].goal = (self.panes[p].caret == to).then_some(here);
        if pressed || menu {
            let hit = self.live().find(|i| self.shown(*i, p).is_some() && self.regions[*i].r[p].contains(&line));
            self.active = hit;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        assert_eq!(word_at("let total_sum = 1;", 6), (4, 13));
        assert_eq!(word_at("let total_sum = 1;", 13), (4, 13));
        assert_eq!(word_at("a  += b", 1), (0, 1));
        assert_eq!((word_at("a  += b", 4), word_at("", 0), word_at("ab", 9)), ((3, 5), (0, 0), (0, 2)));
    }
}
