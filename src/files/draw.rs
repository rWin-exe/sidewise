//! Draws the texts, the bands between them and the overview on the right.
use super::line::Metrics;
use super::rows::Row;
use super::*;
use crate::command::keys_of;
use crate::icons::{self, Icon};
use crate::text::places;
use crate::text::search;
use crate::theme::{self, Palette, brighter, solid, tint};
use crate::widgets::{self, Tool, Typed, spots};
use eframe::egui::{
    Align2, Color32, CursorIcon, FontId, Mesh, Pos2, Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, vec2,
};

const HEAD: f32 = 36.0;
const GAP: f32 = 54.0;
const MAP: f32 = 20.0;
/// Height of the bar for scrolling sideways.
const BAR: f32 = 10.0;
/// What the fields with the paths are called.
const SIDES: [&str; 3] = ["Path of the first file", "Path of the second file", "Path of the third file"];
/// Edges of a change; this gray shows on light and on dark pages.
const EDGE: Color32 = Color32::from_rgb(128, 128, 128);

struct Areas {
    /// Side number, its heading and its text.
    panes: Vec<(usize, Rect, Rect)>,
    /// The two sides around a gap, and the gap itself.
    gaps: Vec<(usize, usize, Rect)>,
    map: Rect,
}

/// Where the copy button of a change points.
fn arrow(layout: Layout, from: usize, to: usize) -> Icon {
    match (layout, from < to) {
        (Layout::Stack, true) | (Layout::Mixed, _) => Icon::Down,
        (Layout::Stack, false) => Icon::Up,
        (_, true) => Icon::Right,
        _ => Icon::Left,
    }
}

impl FileView {
    pub fn text_id(&self, p: usize) -> egui::Id {
        self.id.with(("text", p))
    }

    fn areas(&self, body: Rect) -> Areas {
        let map = Rect::from_min_max(pos2(body.right() - MAP, body.top()), body.max);
        let area = Rect::from_min_max(body.min, pos2(map.left(), body.bottom()));
        let seen = self.visible_panes();
        let cut = |r: Rect| (Rect::from_min_size(r.min, vec2(r.width(), HEAD)), Rect::from_min_max(pos2(r.left(), r.top() + HEAD), r.max));
        let mut out = Areas { panes: vec![], gaps: vec![], map };
        match self.layout {
            Layout::Stack => {
                let h = area.height() / seen.len() as f32;
                for (n, p) in seen.into_iter().enumerate() {
                    let (head, text) = cut(Rect::from_min_size(pos2(area.left(), area.top() + h * n as f32), vec2(area.width(), h)));
                    out.panes.push((p, head, text));
                }
            }
            Layout::Mixed if self.three() => {
                let half = area.size() / 2.0;
                let at = [area.min, pos2(area.left(), area.center().y), pos2(area.center().x, area.top())];
                for (p, at) in at.into_iter().enumerate() {
                    let (head, text) = cut(Rect::from_min_size(at, vec2(if p == 1 { area.width() } else { half.x - 1.0 }, half.y)));
                    out.panes.push((p, head, text));
                }
            }
            _ => {
                // The middle, or the second of two, counts as one share.
                let share = |p: usize| [self.split[0], 1.0, self.split[1]][p];
                let whole: f32 = seen.iter().map(|p| share(*p)).sum();
                let room = area.width() - GAP * (seen.len() - 1) as f32;
                let mut x = area.left();
                for (n, p) in seen.iter().enumerate() {
                    let w = (room * share(*p) / whole).round();
                    let (head, text) = cut(Rect::from_min_max(pos2(x, area.top()), pos2(x + w, area.bottom())));
                    out.panes.push((*p, head, text));
                    x += w;
                    if let Some(q) = seen.get(n + 1) {
                        out.gaps.push((*p, *q, Rect::from_min_max(pos2(x, area.top()), pos2(x + GAP, area.bottom()))));
                        x += GAP;
                    }
                }
            }
        }
        out
    }

    /// Whether a side shows a change, and the pair of sides whose color it takes.
    pub(super) fn shown(&self, i: usize, p: usize) -> Option<usize> {
        let c = self.regions[i].changed;
        match (self.panes.len(), p) {
            (2, _) => Some(0),
            (_, 0) => c[0].then_some(0),
            (_, 2) => c[1].then_some(1),
            _ => match self.layout {
                Layout::First => c[0].then_some(0),
                Layout::Last => c[1].then_some(1),
                _ => Some(!c[0] as usize),
            },
        }
    }

    /// The color of a change between a pair of sides. What was merged already
    /// steps back behind what is still to do.
    fn color(&self, i: usize, g: usize, st: &Settings) -> [u8; 4] {
        let r = &self.regions[i];
        let c = if r.moved { st.colors.moved } else { st.colors.of(r.kind(g, self.three())) };
        let [red, green, blue, strength] = if self.active == Some(i) { brighter(c) } else { c };
        [red, green, blue, if r.open { strength } else { strength / 2 }]
    }

    /// The changes on screen.
    fn visible(&self, tops: &[f32; 3]) -> Vec<usize> {
        let seen = self.visible_panes();
        let found: BTreeSet<usize> =
            seen.iter().flat_map(|p| self.rows.segs[self.rows.visible(*p, tops[*p], self.h)].iter().filter_map(|s| s.region)).collect();
        found.into_iter().filter(|i| self.counts(*i)).collect()
    }

    pub(super) fn draw(&mut self, ui: &mut Ui, st: &mut Settings) {
        let had = ui.memory(|m| m.focused());
        self.keep_old = st.keep_old;
        self.watch(ui.ctx(), st);
        self.refresh(ui.ctx(), st);
        ui.spacing_mut().item_spacing.y = 0.0;
        self.notices(ui);
        self.find_bar(ui);
        self.outline_panel(ui, st);
        let body = ui.available_rect_before_wrap();
        ui.allocate_rect(body, Sense::hover());
        let pal = theme::of(ui);
        let m = Metrics::new(ui, st.font_size, st.tab_size);
        let sync = st.sync_scroll;

        self.gaps_drag(ui, &self.areas(body));
        let a = self.areas(body);
        self.places = a.panes.iter().map(|(p, head, text)| (*p, head.union(*text))).collect();
        for (p, head, _) in &a.panes {
            self.head(ui, *p, *head, st);
        }
        let reach = self.reaches(&a, &m, st);
        // A bar for scrolling sideways takes its room from all sides alike.
        let bar = reach.iter().any(|r| *r > 0.0);
        let texts: Vec<(usize, Rect)> = a
            .panes
            .iter()
            .map(|(p, _, t)| (*p, Rect::from_min_max(t.min, pos2(t.right(), t.bottom() - if bar { BAR } else { 0.0 }))))
            .collect();
        self.h = (texts[0].1.height() / m.row).max(1.0);
        for (p, r) in &texts {
            self.cols[*p] = ((r.width() - self.numbers(*p, &m) - 14.0) / m.cell).max(1.0) as usize;
        }
        self.wheel(ui, &a, &texts, &m, st);

        // Everything that may change something first, then all of the drawing.
        self.refresh(ui.ctx(), st);
        if ui.is_enabled() && std::mem::take(&mut self.grab_focus) {
            self.moved = Instant::now();
            ui.memory_mut(|m| m.request_focus(self.text_id(self.focus)));
        }
        let mut menu = None;
        for (p, r) in &texts {
            let resp = ui.interact(*r, self.text_id(*p), Sense::click_and_drag());
            self.tell(&resp, *p);
            spots::note(format_args!("text {p}"), *r);
            if resp.has_focus() {
                self.focus = *p;
                ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, edit::KEEP));
                // What a field or the other side just got isn't typed here too.
                if had.is_none_or(|id| id == resp.id) {
                    self.keys(ui, *p, &m, st);
                }
            }
            let numbers = r.left() + self.numbers(*p, &m);
            self.mouse(ui, *p, &resp, (numbers, numbers + 6.0 - self.panes[*p].hx), &m, st);
            resp.context_menu(|ui| menu = self.menu(ui, *p));
        }
        if let Some(c) = menu {
            self.grab_focus = true;
            self.run(c, ui.ctx(), st);
        }
        self.refresh(ui.ctx(), st);
        self.reveal(ui, &texts, &m, reach, st);
        self.arrange(st);
        let tops = self.tops(sync);
        let shown = self.visible(&tops);

        for (p, r) in &texts {
            self.pane(ui, *p, *r, &m, tops[*p], &shown, st);
        }
        let mut act = None;
        for (g, (l, r, rect)) in a.gaps.iter().enumerate() {
            let rect = Rect::from_min_max(pos2(rect.left(), rect.top() + HEAD), rect.max);
            act = act.or(self.gap(ui, (*l, *r), rect, m.row, &tops, &shown, st));
            let head = Rect::from_min_size(a.gaps[g].2.min, vec2(GAP, HEAD));
            ui.painter().rect_filled(head, 0.0, pal.panel);
        }
        if a.gaps.is_empty() {
            for (p, r) in &texts {
                act = act.or(self.buttons_inside(ui, *p, *r, m.row, tops[*p], &shown));
            }
        }
        if let Some((i, from, to)) = act {
            self.merge_region(i, from, to, Place::Replace);
        }
        self.map(ui, a.map, st);
        for (p, _, t) in &a.panes {
            if bar {
                let r = Rect::from_min_max(pos2(t.left(), t.bottom() - BAR), t.max);
                self.bar(ui, *p, r, reach[*p], sync);
            }
            // Hairlines between sides above each other.
            if t.bottom() < body.bottom() - 1.0 {
                ui.painter().hline(t.x_range(), t.bottom(), Stroke::new(1.0_f32, pal.line));
            }
        }
        self.note_top(sync);
        self.dialogs(ui.ctx());
        self.catch_up();
        if self.go.is_some() || self.then.is_some() || (self.grab_focus && ui.is_enabled()) {
            ui.ctx().request_repaint();
        }
    }

    /// Dragging a gap changes the widths; a double click evens them out.
    fn gaps_drag(&mut self, ui: &Ui, a: &Areas) {
        for (l, r, rect) in &a.gaps {
            let resp = ui.interact(*rect, self.id.with(("gap", *l)), Sense::click_and_drag());
            resp.widget_info(|| WidgetInfo::labeled(Role::Splitter, true, "Width of the sides"));
            spots::note(format_args!("gap {l}"), *rect);
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
            if resp.double_clicked() {
                self.split = [1.0; 2];
            }
            if resp.dragged() {
                let mut w = [0.0; 3];
                a.panes.iter().for_each(|x| w[x.0] = x.1.width());
                let both = w[*l] + w[*r];
                w[*l] = (w[*l] + resp.drag_delta().x).clamp(both * 0.15, both * 0.85);
                w[*r] = both - w[*l];
                // Widths are kept as shares of side 1, which is always there.
                for (k, p) in [(0, 0), (1, 2)] {
                    if w[p] > 0.0 {
                        self.split[k] = w[p] / w[1];
                    }
                }
            }
        }
    }

    /// Space for the line numbers.
    fn numbers(&self, p: usize, m: &Metrics) -> f32 {
        let digits = self.panes[p].doc.lines.len().ilog10() + 1;
        (digits.max(3) as f32 * m.cell * 0.88 + 16.0).round()
    }

    /// How far each side can be moved sideways; linked sides share the farthest.
    fn reaches(&self, a: &Areas, m: &Metrics, st: &Settings) -> [f32; 3] {
        let mut out = [0.0; 3];
        if st.wrap {
            return out;
        }
        for (p, _, text) in &a.panes {
            let more = self.panes[*p].longest as f32 * m.cell - (text.width() - self.numbers(*p, m) - 14.0);
            out[*p] = if more > 0.0 { more + 24.0 } else { 0.0 };
        }
        if st.sync_scroll { [out.into_iter().fold(0.0, f32::max); 3] } else { out }
    }

    fn wheel(&mut self, ui: &Ui, a: &Areas, texts: &[(usize, Rect)], m: &Metrics, st: &mut Settings) {
        let (wheel, zoom, at) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.pointer.hover_pos()));
        let whole = a.panes.iter().fold(a.map, |r, p| r.union(p.1).union(p.2));
        let Some(at) = at.filter(|at| whole.contains(*at) && ui.is_enabled() && ui.rect_contains_pointer(whole)) else { return };
        if zoom != 1.0 {
            // Whole steps, however finely the wheel turns.
            self.zoom *= zoom;
            if !(0.92..1.08).contains(&self.zoom) {
                st.font_size = (st.font_size + if self.zoom > 1.0 { 1.0 } else { -1.0 }).clamp(8.0, 32.0);
                self.zoom = 1.0;
            }
            return;
        }
        if wheel == Vec2::ZERO {
            return;
        }
        let side = |x: &&(usize, Rect)| x.1.expand2(vec2(GAP / 2.0, HEAD)).contains(at);
        let p = texts.iter().find(side).map_or(self.focus, |x| x.0);
        self.scroll(p, -wheel.y / m.row, st.sync_scroll);
        if !st.wrap {
            self.slide(p, self.panes[p].hx - wheel.x, st.sync_scroll);
        }
    }

    /// Moves the text sideways, all sides together if they are linked.
    fn slide(&mut self, p: usize, to: f32, sync: bool) {
        for q in 0..self.panes.len() {
            if sync || q == p {
                self.panes[q].hx = to.max(0.0);
            }
        }
    }

    /// Brings what was asked for into view, up and down and sideways.
    fn reveal(&mut self, ui: &Ui, texts: &[(usize, Rect)], m: &Metrics, reach: [f32; 3], st: &Settings) {
        let sync = st.sync_scroll;
        let sideways = match self.go {
            Some(Go::Caret(p) | Go::Top(p, _)) => {
                // Never leave the cursor inside a fold.
                let line = self.panes[p].caret.line;
                if let Some(Row::Fold { key, .. }) = self.rows.rows[p].get(self.rows.of_line(p, line)) {
                    self.unfolded.insert(*key as usize);
                    self.arranged = None;
                    self.arrange(st);
                }
                Some(p)
            }
            Some(Go::Region(i)) => {
                // In long lines the first place that differs has to be seen.
                let far = |(p, r): &(usize, Rect)| {
                    let line = self.regions.get(i)?.r[*p].clone().next()?;
                    let mark = self.marks_of(*p, line, st).first()?.clone();
                    let text = &self.panes[*p].doc.lines[line];
                    let x = m.places(ui, text).spans(places::letters(text, mark)).first()?.0;
                    let room = r.width() - self.numbers(*p, m) - 14.0;
                    (x > room - m.cell * 8.0).then_some(x - room / 3.0)
                };
                let to = texts.iter().filter_map(far).fold(0.0, f32::max);
                self.slide(0, to, true);
                None
            }
            None => None,
        };
        self.scroll_to(sync);
        for (p, r) in texts {
            if sideways == Some(*p) && !st.wrap {
                let c = self.panes[*p].caret;
                let x = m.places(ui, &self.panes[*p].doc.lines[c.line]).cursor(c.col, self.panes[*p].goal);
                let room = r.width() - self.numbers(*p, m) - 14.0;
                let hx = self.panes[*p].hx;
                let far = m.cell * 4.0;
                let to = if x > hx + room - m.cell {
                    x - room + far
                } else if x < hx {
                    x - far
                } else {
                    hx
                };
                if to != hx {
                    self.slide(*p, to, sync);
                }
            }
        }
        for (pane, reach) in self.panes.iter_mut().zip(reach) {
            pane.hx = pane.hx.min(reach);
        }
    }

    /// Tells a screen reader which text this is, and about the line at the cursor.
    fn tell(&self, resp: &Response, p: usize) {
        let pane = &self.panes[p];
        let line = pane.caret.line;
        resp.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::MultilineTextInput, true, pane.name());
            info.current_text_value = pane.doc.lines.get(line).cloned();
            info
        });
        resp.ctx.accesskit_node_builder(resp.id, |node| {
            let here = |r: &&Region| r.r[p].contains(&line);
            let change = self.regions.iter().find(here).map(|r| match r.kind(if p == 2 { 1 } else { 0 }, self.three()) {
                _ if r.conflict => ", conflict",
                Kind::Changed => ", changed",
                Kind::New => ", new",
                Kind::Missing => ", missing on the other side",
            });
            node.set_description(format!("Line {}{}", line + 1, change.unwrap_or_default()));
        });
    }

    fn head(&mut self, ui: &mut Ui, p: usize, r: Rect, st: &Settings) {
        let pal = theme::of(ui);
        let on = self.focus == p;
        ui.painter().rect_filled(r, 0.0, if on { pal.window } else { pal.panel });
        if on {
            ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width(), 2.0)), 0.0, pal.accent);
        }
        let mut open = false;
        let mut save = false;
        let mut past = None;
        ui.scope_builder(UiBuilder::new().max_rect(r.shrink2(vec2(6.0, 4.0))), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let d = &self.panes[p].doc;
                let tip = keys_of(ui.ctx(), Cmd::Save).map_or(String::new(), |k| format!("Save this side ({k})"));
                let b = widgets::tool(
                    ui,
                    Tool { icon: Icon::Save, label: "", tip: &tip, enabled: d.dirty() || (d.path.is_none() && d.lines != [""]), on: false },
                );
                spots::note(format_args!("save {p}"), b.rect);
                save = b.clicked();
                let b =
                    widgets::tool(ui, Tool { icon: Icon::Folder, label: "", tip: "Open a file on this side", enabled: true, on: false });
                spots::note(format_args!("open {p}"), b.rect);
                open = b.clicked();
                past = widgets::past_paths(ui, &st.past_files[p]);
                if self.panes[p].doc.dirty() {
                    let (dot, resp) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.0, pal.warn);
                    resp.on_hover_text("Changed and not saved yet");
                }
                let id = self.path_id(p);
                let pane = &mut self.panes[p];
                let free = if crate::outside::can_drop() {
                    "Drop a file here, open one, or just type below"
                } else {
                    "Open a file, or just type below"
                };
                let hint = pane.title.clone().unwrap_or(free.into());
                let (field, typed) = widgets::path_field(ui, id, &mut pane.path_text, &hint, SIDES[p]);
                spots::note(format_args!("path {p}"), field.rect);
                match typed {
                    Some(Typed::Path(path)) => {
                        self.load(p, &path);
                        self.grab_focus = true;
                    }
                    Some(Typed::Left) => pane.path_text = pane.doc.path.as_ref().map_or(String::new(), |p| p.display().to_string()),
                    None if field.has_focus() => {}
                    None => {
                        if let Some(about) = field.hovered().then(|| pane.about()).flatten() {
                            field.on_hover_text(about);
                        }
                    }
                }
            });
        });
        if let Some(path) = past {
            self.load(p, &path);
            self.grab_focus = true;
        }
        if open {
            self.focus = p;
            self.browse(p);
        }
        if save {
            self.focus = p;
            self.save(p, false, false);
        }
    }

    fn menu(&self, ui: &mut Ui, p: usize) -> Option<Cmd> {
        let mut out = None;
        ui.set_min_width(220.0);
        let mut item = |ui: &mut Ui, text: &str, c: Cmd| {
            if widgets::item(ui, None, self.can(c), text, c) {
                out = Some(c);
            }
        };
        let three = self.three();
        if self.active.is_some() {
            if (three || p == 0) && p != 2 {
                item(ui, if three { "Use the left version" } else { "Copy to the right" }, Cmd::ToRight);
                item(ui, "Insert the left version before", Cmd::BeforeRight);
                item(ui, "Insert the left version after", Cmd::AfterRight);
                ui.separator();
            }
            if p > 0 {
                item(ui, if three { "Use the right version" } else { "Copy to the left" }, Cmd::ToLeft);
                item(ui, "Insert the right version before", Cmd::BeforeLeft);
                item(ui, "Insert the right version after", Cmd::AfterLeft);
                ui.separator();
            }
            item(ui, "Remove these lines", Cmd::RemoveBlock);
            ui.separator();
        }
        item(ui, "Cut", Cmd::Cut);
        item(ui, "Copy", Cmd::Copy);
        item(ui, "Paste", Cmd::Paste);
        item(ui, "Select all", Cmd::SelectAll);
        ui.separator();
        item(ui, "Undo", Cmd::Undo);
        item(ui, "Redo", Cmd::Redo);
        ui.separator();
        item(ui, "Set or remove a bookmark", Cmd::BookmarkToggle);
        item(ui, "Fold or show equal lines here", Cmd::FoldHere);
        ui.separator();
        item(ui, "Copy the path", Cmd::CopyPath);
        item(ui, "Show in the file manager", Cmd::Reveal);
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn pane(&self, ui: &Ui, p: usize, rect: Rect, m: &Metrics, top: f32, shown: &[usize], st: &Settings) {
        let pal = theme::of(ui);
        let dark = ui.visuals().dark_mode;
        let pane = &self.panes[p];
        let on = ui.painter_at(rect);
        let numbers = rect.left() + self.numbers(p, m);
        let clip = Rect::from_min_max(pos2(numbers, rect.top()), rect.max);
        let on_text = ui.painter_at(clip);
        let left = numbers + 6.0 - pane.hx;
        let y_of = |row: f32| rect.top() + (row - top) * m.row;
        let focused = ui.memory(|m| m.has_focus(self.text_id(p)));
        on.rect_filled(rect, 0.0, pal.paper);
        on.rect_filled(Rect::from_min_max(rect.min, pos2(numbers, rect.bottom())), 0.0, pal.panel);

        for i in shown {
            let Some(g) = self.shown(*i, p) else { continue };
            let (a, b) = self.rows.span(p, &self.regions[*i].r[p], pane.doc.lines.len());
            let (y1, y2) = (y_of(a as f32), y_of(b as f32));
            let c = self.color(*i, g, st);
            on.rect_filled(Rect::from_x_y_ranges(rect.x_range(), y1..=y2), 0.0, tint(c));
            let mut edge = self.edge(*i, dark);
            if self.active == Some(*i) {
                edge.width = 2.0;
                on.rect_filled(Rect::from_min_max(pos2(rect.left(), y1), pos2(rect.left() + 4.0, y2)), 0.0, solid(c));
            }
            on.hline(rect.x_range(), y1, edge);
            if y2 > y1 {
                on.hline(rect.x_range(), y2, edge);
            }
        }

        let small = FontId::monospace(m.font.size * 0.88);
        let spans = pane.colors.as_ref().map_or(&[][..], |c| &c.spans);
        let find = self.find.shown().filter(|_| self.focus == p);
        let (sel_a, sel_b) = pane.selection();
        let select = if focused || self.find.open { pal.select } else { pal.select.gamma_multiply(0.6) };
        let last = ((top + self.h).ceil() as usize + 1).min(self.rows.rows[p].len());
        // Cutting a long line into rows is slow, so all rows of it share the work.
        let mut cuts = (usize::MAX, vec![]);
        for row in top as usize..last {
            let y = y_of(row as f32);
            let (l, part) = match self.rows.rows[p][row] {
                Row::Line { line, part } => (line as usize, part as usize),
                Row::Fold { from, to, .. } => {
                    let r = Rect::from_x_y_ranges(rect.x_range(), y + 2.0..=y + m.row - 2.0);
                    on.rect_filled(r, 0.0, pal.accent_soft);
                    let icon = Rect::from_center_size(pos2(numbers + 13.0, r.center().y), Vec2::splat(13.0));
                    icons::draw(&on, icon, Icon::Expand, pal.accent);
                    let say = format!("{} equal lines are folded. Click to show them.", to - from);
                    on.text(pos2(numbers + 26.0, r.center().y), Align2::LEFT_CENTER, say, theme::text(12.0), pal.soft);
                    continue;
                }
            };
            let line = &pane.doc.lines[l];
            if part == 0 {
                spots::note(format_args!("line {p} {}", l + 1), Rect::from_min_size(pos2(left, y), vec2(m.cell, m.row)));
            }
            let (letters, bytes) = match self.rows.wrap {
                None => (0..usize::MAX, 0..line.len()),
                Some(w) => {
                    if cuts.0 != l {
                        cuts = (l, line::breaks(line, w[p], m.tab));
                    }
                    let (c, b) = cuts.1.get(part).copied().unwrap_or_default();
                    let next = cuts.1.get(part + 1);
                    (c..next.map_or(usize::MAX, |n| n.0), b..next.map_or(line.len(), |n| n.1))
                }
            };
            let text = &line[bytes.clone()];
            let whole_row = |x1: f32, x2: f32| Rect::from_min_max(pos2(x1, y), pos2(x2, y + m.row));
            let here = focused && l == pane.caret.line;
            if part == 0 {
                let marked = pane.bookmarks.contains(&l);
                let ink = if marked {
                    pal.paper
                } else if here {
                    pal.ink
                } else {
                    pal.soft
                };
                if marked {
                    on.rect_filled(
                        Rect::from_min_max(pos2(rect.left() + 5.0, y + 1.0), pos2(numbers - 3.0, y + m.row - 1.0)),
                        4.0,
                        pal.accent,
                    );
                }
                on.text(pos2(numbers - 7.0, y + m.row / 2.0), Align2::RIGHT_CENTER, l + 1, small.clone(), ink);
            }
            let places = m.places(ui, text);
            // Where bytes of the line stand in this row.
            let boxes = |r: &Range<usize>| {
                let inside = |byte: usize| byte.clamp(bytes.start, bytes.end) - bytes.start;
                let spans = places.spans(places::letters(text, inside(r.start)..inside(r.end)));
                // Signs that nobody can see still show as a thin line.
                spans.into_iter().map(|(a, b)| Rect::from_min_max(pos2(left + a, y + 1.0), pos2(left + b.max(a + 2.0), y + m.row - 1.0)))
            };
            let c = st.colors.modified;
            let strong = tint([c[0], c[1], c[2], c[3].saturating_mul(2).min(150)]);
            for r in self.marks_of(p, l, st).iter().flat_map(boxes) {
                on_text.rect_filled(r, 2.0, strong);
            }
            for r in find.map_or(vec![], |re| search::in_line(re, line)).iter().flat_map(boxes) {
                on_text.rect(r, 2.0, pal.hit, Stroke::new(1.0_f32, pal.warn), StrokeKind::Inside);
            }
            if sel_a < sel_b && sel_a.line <= l && l <= sel_b.line {
                let from = if l == sel_a.line { sel_a.col.max(letters.start) } else { letters.start };
                let to = if l == sel_b.line { sel_b.col.min(letters.end) } else { letters.end };
                if from <= to {
                    let mut all = places.spans(from - letters.start..to - letters.start);
                    // The end of the line is selected as well.
                    if l < sel_b.line && letters.end == usize::MAX {
                        places::join(&mut all, (places.width, places.width + m.cell * 0.6));
                    }
                    for (a, b) in all {
                        on_text.rect_filled(whole_row(left + a, left + b), 0.0, select);
                    }
                }
            }
            m.paint(ui, &on_text, line, bytes.clone(), &places, spans.get(l).map_or(&[], |s| s), (left, y), clip, pal, st.show_spaces);
            if here && letters.start <= pane.caret.col && pane.caret.col < letters.end {
                let x = left + places.cursor(pane.caret.col - letters.start, pane.goal);
                self.caret(ui, &on_text, rect, (x, y), m, pal);
            }
        }
    }

    /// The blinking cursor, and letters an input method is still working on.
    fn caret(&self, ui: &Ui, on: &egui::Painter, pane: Rect, (x, y): (f32, f32), m: &Metrics, pal: &Palette) {
        let r = Rect::from_min_max(pos2(x, y + 1.0), pos2(x + 1.5, y + m.row - 1.0));
        ui.ctx().output_mut(|o| {
            o.ime = Some(egui::output::IMEOutput {
                purpose: Default::default(),
                rect: pane,
                cursor_rect: r,
                should_interrupt_composition: false,
            })
        });
        if !self.half_typed.is_empty() {
            let g = on.layout_no_wrap(self.half_typed.clone(), m.font.clone(), pal.ink);
            let r = Rect::from_min_size(pos2(x, y), vec2(g.size().x, m.row));
            on.rect_filled(r, 0.0, pal.accent_soft);
            on.galley(r.min, g, pal.ink);
            on.hline(r.x_range(), r.bottom() - 1.0, Stroke::new(1.0_f32, pal.accent));
            return;
        }
        let since = self.moved.elapsed().as_millis() as u64;
        if (since / 530).is_multiple_of(2) {
            on.rect_filled(r, 0.0, pal.ink);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(530 - since % 530));
    }

    fn edge(&self, i: usize, dark: bool) -> Stroke {
        if self.regions[i].conflict {
            Stroke::new(1.5_f32, if dark { Color32::from_rgb(255, 20, 20) } else { Color32::RED })
        } else {
            Stroke::new(if self.active == Some(i) { 2.0_f32 } else { 1.0 }, EDGE)
        }
    }

    /// The button that copies change `i`; true when it was clicked.
    fn copy_button(&self, ui: &Ui, i: usize, (from, to): (usize, usize), at: Rect) -> bool {
        let pal = theme::of(ui);
        let resp = ui.interact(at, self.id.with(("copy", i, from)), Sense::click());
        let (fill, ink) = if resp.hovered() { (pal.accent, pal.paper) } else { (pal.paper, pal.ink) };
        ui.painter().rect(at, 5.0, fill, Stroke::new(1.0_f32, if resp.hovered() { pal.accent } else { EDGE }), StrokeKind::Inside);
        icons::draw(ui.painter(), at.shrink(2.0), arrow(self.layout, from, to), ink);
        spots::note(format_args!("copy {i} {from}"), at);
        let tip = match (self.three(), self.layout, from < to) {
            (true, ..) => "Use this version in the middle",
            (_, Layout::Stack, true) => "Copy this change down",
            (_, Layout::Stack, false) => "Copy this change up",
            (_, _, true) => "Copy this change to the right",
            _ => "Copy this change to the left",
        };
        let hit = resp.clicked();
        resp.on_hover_text(tip);
        hit
    }

    /// The curved bands between two sides, with the copy buttons.
    #[allow(clippy::too_many_arguments)]
    fn gap(
        &self,
        ui: &Ui,
        (l, r): (usize, usize),
        rect: Rect,
        row: f32,
        tops: &[f32; 3],
        shown: &[usize],
        st: &Settings,
    ) -> Option<(usize, usize, usize)> {
        let pal = theme::of(ui);
        let mut act = None;
        let on = ui.painter_at(rect);
        on.rect_filled(rect, 0.0, pal.panel);
        let three = self.three();
        for i in shown.iter().copied().filter(|i| !three || self.regions[*i].changed[l]) {
            let y = |p: usize| {
                let (a, b) = self.rows.span(p, &self.regions[i].r[p], self.panes[p].doc.lines.len());
                (rect.top() + (a as f32 - tops[p]) * row, rect.top() + (b as f32 - tops[p]) * row)
            };
            let ((a1, a2), (b1, b2)) = (y(l), y(r));
            let fill = tint(self.color(i, l, st));
            let edge = self.edge(i, ui.visuals().dark_mode);
            const N: usize = 24;
            let mut mesh = Mesh::default();
            let (mut upper, mut lower): (Vec<Pos2>, Vec<Pos2>) = (vec![], vec![]);
            for k in 0..=N {
                let t = k as f32 / N as f32;
                let s = t * t * (3.0 - 2.0 * t);
                let x = rect.left() + t * rect.width();
                upper.push(pos2(x, a1 + (b1 - a1) * s));
                lower.push(pos2(x, a2 + (b2 - a2) * s));
                mesh.colored_vertex(upper[k], fill);
                mesh.colored_vertex(lower[k], fill);
                if k > 0 {
                    let v = k as u32 * 2;
                    mesh.add_triangle(v - 2, v - 1, v);
                    mesh.add_triangle(v - 1, v, v + 1);
                }
            }
            on.add(Shape::mesh(mesh));
            on.add(Shape::line(upper, edge));
            on.add(Shape::line(lower, edge));
            // The buttons stay on screen as long as a part of the change does.
            let mut button = |from: usize, to: usize, x: f32, top: f32, bottom: f32| {
                let y = top.max(rect.top()).min((bottom - 20.0).max(top)) + 1.0;
                let at = Rect::from_min_size(pos2(x, y), vec2(20.0, 18.0));
                if rect.expand(4.0).contains_rect(at) && self.copy_button(ui, i, (from, to), at) {
                    act = Some((i, from, to));
                }
            };
            if !three || l == 0 {
                button(l, r, rect.left() + 3.0, a1, a2);
            }
            if !three || r == 2 {
                button(r, l, rect.right() - 23.0, b1, b2);
            }
        }
        act
    }

    /// Copy buttons for sides that lie above each other.
    fn buttons_inside(&self, ui: &Ui, p: usize, rect: Rect, row: f32, top: f32, shown: &[usize]) -> Option<(usize, usize, usize)> {
        let to = match (self.three(), p) {
            (true, 1) => return None,
            (true, _) => 1,
            _ => 1 - p,
        };
        let mut act = None;
        for i in shown.iter().copied().filter(|i| self.shown(*i, p).is_some()) {
            let (a, b) = self.rows.span(p, &self.regions[i].r[p], self.panes[p].doc.lines.len());
            let (y1, y2) = (rect.top() + (a as f32 - top) * row, rect.top() + (b as f32 - top) * row);
            let y = y1.max(rect.top()).min((y2 - 20.0).max(y1)) + 1.0;
            let at = Rect::from_min_size(pos2(rect.right() - 28.0, y), vec2(20.0, 18.0));
            if rect.expand(4.0).contains_rect(at) && self.copy_button(ui, i, (p, to), at) {
                act = Some((i, p, to));
            }
        }
        act
    }

    /// The overview on the right; it also works as the scroll bar.
    fn map(&mut self, ui: &mut Ui, whole: Rect, st: &Settings) {
        let pal = theme::of(ui);
        ui.painter().rect_filled(whole, 0.0, pal.panel);
        ui.painter().vline(whole.left(), whole.y_range(), Stroke::new(1.0_f32, pal.line));
        for (n, icon, cmd, tip) in
            [(0, Icon::ChevronUp, Cmd::Prev, "Previous difference"), (1, Icon::ChevronDown, Cmd::Next, "Next difference")]
        {
            let at = Rect::from_min_size(whole.min + vec2(1.0, n as f32 * HEAD / 2.0), vec2(MAP - 1.0, HEAD / 2.0));
            let can = self.can(cmd);
            let resp = ui.interact(at, self.id.with(("jump", n)), if can { Sense::click() } else { Sense::hover() });
            if can && resp.hovered() {
                ui.painter().rect_filled(at, 0.0, pal.hover);
            }
            icons::draw(ui.painter(), at.shrink(1.0), icon, if can { pal.ink } else { theme::between(pal.soft, pal.window, 0.55) });
            let keys = keys_of(ui.ctx(), cmd).unwrap_or_default();
            if resp.on_hover_text(format!("{tip} ({keys})")).clicked() {
                self.step(cmd == Cmd::Next, false);
            }
        }

        let r = Rect::from_min_max(pos2(whole.left() + 1.0, whole.top() + HEAD), whole.max);
        let resp = ui.interact(r, self.id.with("map"), Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::labeled(Role::ScrollBar, true, "Overview of the differences"));
        spots::note("map", r);
        let on = ui.painter_at(r);
        let sync = st.sync_scroll;
        let f = self.focus;
        // Without linked scrolling the map shows the side in use.
        let total = if sync { self.rows.total } else { self.rows.rows[f].len() as f32 }.max(self.h);
        let scale = r.height() / total;
        let now = |v: &FileView| if sync { v.v } else { v.panes[f].own };
        let hidden = total - self.h;
        let tall = (self.h * scale).max(12.0).min(r.height());
        let y_of = |v: f32| r.top() + v / hidden.max(0.001) * (r.height() - tall);
        if let (Some(at), true) = (resp.interact_pointer_pos(), resp.is_pointer_button_down_on()) {
            let top = y_of(now(self));
            if ui.input(|i| i.pointer.primary_pressed()) {
                self.map_grab = if (top..top + tall).contains(&at.y) { at.y - top } else { tall / 2.0 };
            }
            let want = (at.y - self.map_grab - r.top()) / (r.height() - tall).max(0.001) * hidden;
            self.scroll(f, want - now(self), sync);
        }
        // Three files: the left one's changes on the left, the right one's on the right.
        let hits = self.find.shown().is_some();
        // While something is searched, the places found have a strip of their own.
        let (x1, x2) = (r.left() + 3.0, r.right() - if hits { 9.0 } else { 4.0 });
        let half = (x1 + x2 + 1.0) / 2.0;
        let ink_of = |i: usize, g: usize| match (&self.regions[i], solid(self.color(i, g, st))) {
            (r, _) if r.conflict => Color32::RED,
            (r, c) if !r.open => theme::between(c, pal.panel, 0.55),
            (_, c) => c,
        };
        let list = match (self.three(), self.layout) {
            (false, _) | (_, Layout::First) => vec![(0, x1, x2)],
            (_, Layout::Last) => vec![(1, x1, x2)],
            _ => vec![(0, x1, half - 1.0), (1, half, x2)],
        };
        let mut last = [(f32::MIN, Color32::TRANSPARENT); 2];
        for s in &self.rows.segs {
            let Some(i) = s.region.filter(|i| self.counts(*i)) else { continue };
            let (from, len) = if sync { (s.v0, s.vh) } else { (s.rows[f].start as f32, s.rows[f].len() as f32) };
            let y = r.top() + from * scale;
            let end = y + (len * scale).max(3.0);
            for (g, x1, x2) in list.iter().copied().filter(|x| self.regions[i].changed[x.0]) {
                let ink = ink_of(i, g);
                // Thousands of changes share a few hundred pixels.
                if (end - last[g].0 > 0.5) || ink != last[g].1 {
                    on.rect_filled(Rect::from_min_max(pos2(x1, y), pos2(x2, end)), 1.0, ink);
                    last[g] = (end, ink);
                }
            }
        }
        if hits {
            let (mut last, mut k) = (f32::MIN, 0);
            for h in &self.find.hits {
                let row = self.rows.of_line(f, h.0.line);
                while k + 1 < self.rows.segs.len() && self.rows.segs[k].rows[f].end <= row {
                    k += 1;
                }
                let place = match self.rows.segs.get(k).filter(|_| sync) {
                    Some(s) => s.v0 + row.saturating_sub(s.rows[f].start) as f32 / s.rows[f].len().max(1) as f32 * s.vh,
                    None => row as f32,
                };
                let y = (r.top() + place * scale).round();
                if y >= last + 3.0 {
                    on.rect_filled(Rect::from_min_size(pos2(r.right() - 7.0, y), vec2(5.0, 2.0)), 0.0, pal.warn);
                    last = y;
                }
            }
        }
        let view =
            Rect::from_min_size(pos2(r.left() + 1.0, y_of(now(self)).clamp(r.top(), r.bottom() - tall)), vec2(r.width() - 2.0, tall));
        let strong = if resp.hovered() || resp.dragged() { 0.16 } else { 0.10 };
        on.rect(view, 3.0, pal.ink.gamma_multiply(strong), Stroke::new(1.0_f32, pal.ink.gamma_multiply(0.45)), StrokeKind::Inside);
    }

    /// The bar for scrolling one side sideways.
    fn bar(&mut self, ui: &Ui, p: usize, r: Rect, reach: f32, sync: bool) {
        let pal = theme::of(ui);
        ui.painter().rect_filled(r, 0.0, pal.panel);
        if reach <= 0.0 {
            return;
        }
        let resp: Response = ui.interact(r, self.id.with(("bar", p)), Sense::click_and_drag());
        resp.widget_info(|| WidgetInfo::labeled(Role::ScrollBar, true, "Scroll sideways"));
        let wide = (r.width() * r.width() / (r.width() + reach)).max(30.0);
        let scale = (r.width() - wide) / reach;
        if resp.dragged() {
            self.slide(p, self.panes[p].hx + resp.drag_delta().x / scale, sync);
        } else if let (true, Some(at)) = (resp.clicked(), resp.interact_pointer_pos()) {
            self.slide(p, (at.x - r.left() - wide / 2.0) / scale, sync);
        }
        let hx = self.panes[p].hx.min(reach);
        let thumb = Rect::from_min_size(pos2(r.left() + hx * scale, r.top() + 2.0), vec2(wide, r.height() - 4.0));
        ui.painter().rect_filled(thumb, 3.0, pal.ink.gamma_multiply(if resp.hovered() || resp.dragged() { 0.45 } else { 0.28 }));
    }
}
