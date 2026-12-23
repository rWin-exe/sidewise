//! Draws the two folders, handles mouse and keys, and asks before files change.
use super::*;
use crate::icons::{self, Icon};
use crate::text::diff::mix;
use crate::text::doc::size_text;
use crate::theme::{self, Palette, tint};
use crate::when::date_text;
use crate::widgets::{self, Tool, Typed, spots};
use eframe::egui::{
    Align, Align2, Color32, Event as Input, EventFilter, FontId, Frame, Key, Margin, Rect, Response, RichText, Role, ScrollArea, Sense,
    Stroke, StrokeKind, TextEdit, Ui, UiBuilder, Vec2, WidgetInfo, pos2, text::LayoutJob, vec2,
};
use std::sync::atomic::Ordering;

const HEAD: f32 = 36.0;
const TITLES: f32 = 24.0;
const MID: f32 = 40.0;
/// How far each level of the tree is moved in.
const DEEP: f32 = 18.0;

struct Sizes {
    row: f32,
    half: f32,
    size: f32,
    date: f32,
    font: FontId,
}

impl FolderView {
    pub fn list_id(&self) -> egui::Id {
        self.id.with("list")
    }

    /// Whether keys without Ctrl or Alt belong to the list.
    pub fn has_keys(&self, ctx: &Context) -> bool {
        ctx.memory(|m| m.focused().is_none_or(|f| f == self.list_id()))
    }

    pub(super) fn draw(&mut self, ui: &mut Ui, st: &mut Settings) {
        let ctx = ui.ctx().clone();
        let had = ui.memory(|m| m.focused());
        self.poll(&ctx, st);
        if self.seen.as_ref() != Some(&st.folders) && !self.working() {
            self.rescan(&ctx, st, None);
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        self.find_bar(ui);
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        let pal = theme::of(ui);
        ui.painter().rect_filled(area, 0.0, pal.paper);
        let half = ((area.width() - MID) / 2.0).floor();
        self.middle = area.left() + half + MID / 2.0;
        for side in 0..2 {
            let left = area.left() + if side == 0 { 0.0 } else { half + MID };
            self.head(ui, side, Rect::from_min_size(pos2(left, area.top()), vec2(half, HEAD)), st);
        }
        let mid = Rect::from_min_size(pos2(area.left() + half, area.top()), vec2(MID, HEAD));
        ui.painter().rect_filled(mid, 0.0, pal.panel);

        let font = theme::text(st.font_size);
        let wide = |t: &str| ui.painter().layout_no_wrap(t.into(), font.clone(), pal.ink).size().x + 18.0;
        let sizes = Sizes {
            row: (st.font_size * 1.35 + 6.0).round(),
            half,
            size: if st.show_size { wide("1023.9 MB").max(64.0) } else { 0.0 },
            date: if st.show_date { wide("2024-12-28 20:58") } else { 0.0 },
            font,
        };
        self.titles(ui, Rect::from_min_size(pos2(area.left(), area.top() + HEAD), vec2(area.width(), TITLES)), &sizes);
        let list = Rect::from_min_max(pos2(area.left(), area.top() + HEAD + TITLES), area.max);
        let resp = ui.interact(list, self.list_id(), Sense::click());
        self.tell(&resp);
        if resp.clicked() || (ui.is_enabled() && std::mem::take(&mut self.grab_focus)) {
            resp.request_focus();
        }
        self.arrange(st);
        if resp.has_focus() {
            let keep = EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };
            ui.memory_mut(|m| m.set_focus_lock_filter(resp.id, keep));
            // What a field just got isn't meant for the list as well.
            if had.is_none_or(|id| id == resp.id) {
                self.keys(ui, st, (list.height() / sizes.row) as usize);
            }
        }
        self.arrange(st);
        let mut menu = None;
        let mut child = ui.new_child(UiBuilder::new().max_rect(list));
        let mut scroll = ScrollArea::vertical().id_salt(self.id).auto_shrink(false);
        if std::mem::take(&mut self.go) {
            // Only scroll when the row isn't on screen already.
            let at = self.rows.iter().position(|r| r.0 == self.cursor).unwrap_or(0) as f32 * sizes.row;
            let top = self.scrolled;
            if at < top || at + sizes.row > top + list.height() {
                scroll = scroll.vertical_scroll_offset((at - list.height() / 2.5).max(0.0));
            }
        }
        let out = scroll.show_rows(&mut child, sizes.row, self.rows.len(), |ui, range| {
            for n in range {
                let (i, depth) = self.rows[n];
                let (r, resp) = ui.allocate_exact_size(vec2(area.width(), sizes.row), Sense::click());
                let picked = self.picked.iter().any(|p| p.contains(&i));
                resp.widget_info(|| WidgetInfo::selected(Role::TreeItem, true, picked, self.words(i)));
                let r = Rect::from_min_size(pos2(area.left(), r.top()), r.size());
                self.row(ui, i, depth, r, &sizes, st, resp.hovered());
                self.row_mouse(ui, &resp, i, depth, r, &sizes);
                resp.context_menu(|ui| menu = self.menu(ui, i));
            }
        });
        self.scrolled = out.state.clamped_offset().y;
        let line = Stroke::new(1.0_f32, pal.line);
        ui.painter().vline(area.left() + half, area.y_range(), line);
        ui.painter().vline(area.left() + half + MID, area.y_range(), line);
        if self.rows.is_empty() {
            self.nothing(ui, list, st);
        }
        if let Some(c) = menu {
            self.grab_focus = true;
            self.run(c, &ctx, st);
        }
        self.dialogs(&ctx, st);
    }

    /// What there is to say about an item in the list.
    fn state_of(it: &Item) -> &str {
        match it.state {
            State::Same => "Equal",
            State::Modified if it.dir => "Something in this folder differs",
            State::Modified => "Changed",
            State::OnlyLeft => "Only on the left",
            State::OnlyRight => "Only on the right",
            State::Unknown => it.note.as_deref().unwrap_or("Not compared yet"),
        }
    }

    fn words(&self, i: usize) -> String {
        let it = &self.tree.items[i];
        format!("{}. {}", it.rel.display(), Self::state_of(it))
    }

    /// Tells a screen reader about the item the keyboard is at.
    fn tell(&self, resp: &Response) {
        resp.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Tree, true, "Compared folders");
            info.current_text_value = (self.cursor > 0 && self.cursor < self.tree.items.len()).then(|| self.words(self.cursor));
            info
        });
    }

    fn nothing(&self, ui: &Ui, list: Rect, st: &Settings) {
        let say = if self.job.is_some() {
            "Comparing…"
        } else if !self.ready() {
            "Choose a folder on each side."
        } else if let Some(why) = &self.failed {
            why
        } else if st.hide_same && self.tree.items.iter().all(|i| i.state == State::Same) {
            "Both folders are equal."
        } else if self.tree.left_out > 0 {
            "The filters leave out everything. You can change them in the options."
        } else {
            "Both folders are empty."
        };
        let pal = theme::of(ui);
        let ink = if self.failed.is_some() && self.job.is_none() { pal.warn } else { pal.soft };
        let mut job = LayoutJob::simple(say.into(), theme::text(15.0), ink, (list.width() - 60.0).min(700.0));
        job.halign = Align::Center;
        let words = ui.painter().layout_job(job);
        let at = Rect::from_center_size(list.center() - vec2(0.0, 20.0), words.size());
        // The lines around the middle must not run through the words.
        ui.painter().rect_filled(at.expand2(vec2(14.0, 8.0)), 0.0, pal.paper);
        ui.painter().galley(at.center_top(), words, ink);
    }

    fn head(&mut self, ui: &mut Ui, side: usize, r: Rect, st: &mut Settings) {
        let pal = theme::of(ui);
        let on = self.side == side;
        ui.painter().rect_filled(r, 0.0, if on { pal.window } else { pal.panel });
        if on {
            ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(r.width(), 2.0)), 0.0, pal.accent);
        }
        let mut open = false;
        let mut go = None;
        ui.scope_builder(UiBuilder::new().max_rect(r.shrink2(vec2(6.0, 4.0))), |ui| {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if self.working() {
                    ui.disable();
                }
                ui.spacing_mut().item_spacing.x = 3.0;
                open = widgets::tool(
                    ui,
                    Tool { icon: Icon::Folder, label: "", tip: "Choose a folder for this side", enabled: true, on: false },
                )
                .clicked();
                let up = self.roots[side].parent().map(Path::to_path_buf);
                let tool = Tool { icon: Icon::Up, label: "", tip: "Go to the folder above", enabled: up.is_some(), on: false };
                if widgets::tool(ui, tool).clicked() {
                    go = up;
                }
                let past = widgets::past_paths(ui, &st.past_folders[side]);
                go = past.or(go.take());
                let id = self.path_id(side);
                let hint = if crate::outside::can_drop() { "Choose, type or drop a folder" } else { "Choose or type a folder" };
                let (field, typed) =
                    widgets::path_field(ui, id, &mut self.typed[side], hint, ["Path of the left folder", "Path of the right folder"][side]);
                spots::note(format_args!("path {side}"), field.rect);
                match typed {
                    Some(Typed::Path(path)) => go = Some(path),
                    Some(Typed::Left) => self.typed[side] = self.roots[side].display().to_string(),
                    None if field.has_focus() || self.typed[side].is_empty() => {}
                    None => drop(field.on_hover_text(self.typed[side].as_str())),
                }
            });
        });
        if open {
            self.run(Cmd::Open(side), &ui.ctx().clone(), st);
        }
        if let Some(p) = go {
            self.set_root(side, p);
            self.grab_focus = true;
        }
    }

    /// Titles over the columns; a click sorts by them.
    fn titles(&mut self, ui: &Ui, r: Rect, sizes: &Sizes) {
        let pal = theme::of(ui);
        ui.painter().rect_filled(r, 0.0, pal.panel);
        ui.painter().hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0_f32, pal.line));
        let mut list = vec![(Column::State, "", r.left() + sizes.half, MID)];
        for side in 0..2 {
            let x = r.left() + if side == 0 { 0.0 } else { sizes.half + MID };
            list.push((Column::Name, "Name", x, sizes.half - sizes.size - sizes.date));
            list.push((Column::Size, "Size", x + sizes.half - sizes.size - sizes.date, sizes.size));
            list.push((Column::Date, "Changed", x + sizes.half - sizes.date, sizes.date));
        }
        for (n, (col, name, x, w)) in list.into_iter().enumerate().filter(|x| x.1.3 > 0.0) {
            let at = Rect::from_min_size(pos2(x, r.top()), vec2(w, r.height()));
            let resp = ui.interact(at, self.id.with(("title", n)), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(at, 0.0, pal.hover);
            }
            spots::note(format_args!("title {n}"), at);
            let on = self.sort.0 == col;
            let ink = if on { pal.ink } else { pal.soft };
            let end = ui.painter().text(pos2(at.left() + 10.0, at.center().y), Align2::LEFT_CENTER, name, theme::text(12.0), ink).right();
            if on && (col != Column::Name || self.sort.1) {
                let spot = if name.is_empty() { at.center() } else { pos2(end + 10.0, at.center().y) };
                icons::draw(
                    ui.painter(),
                    Rect::from_center_size(spot, Vec2::splat(12.0)),
                    if self.sort.1 { Icon::ChevronDown } else { Icon::ChevronUp },
                    ink,
                );
            }
            if resp.on_hover_text(if col == Column::State { "Sort by what differs" } else { "Sort by this" }).clicked() {
                self.sort = (col, on && !self.sort.1);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn row(&self, ui: &Ui, i: usize, depth: usize, r: Rect, sizes: &Sizes, st: &Settings, hovered: bool) {
        let it = &self.tree.items[i];
        let pal = theme::of(ui);
        let on = ui.painter();
        let y = r.center().y;
        let color = match it.state {
            State::Modified if it.dir && !st.color_folders => None,
            State::Modified => Some(st.colors.modified),
            State::OnlyLeft => Some(st.colors.missing),
            State::OnlyRight => Some(st.colors.inserted),
            _ => None,
        };
        if let Some(c) = color {
            on.rect_filled(r, 0.0, tint(c));
        }
        if hovered {
            on.rect_filled(r, 0.0, pal.ink.gamma_multiply(0.04));
        }
        let hit = self.find.open && self.find.hits.binary_search(&i).is_ok();
        for side in 0..2 {
            let left = r.left() + if side == 0 { 0.0 } else { sizes.half + MID };
            let cell = Rect::from_min_size(pos2(left, r.top()), vec2(sizes.half, r.height()));
            if self.picked[side].contains(&i) {
                on.rect_filled(cell, 0.0, pal.select.gamma_multiply(if self.side == side { 0.8 } else { 0.5 }));
            }
            if self.cursor == i && self.side == side && ui.memory(|m| m.has_focus(self.list_id())) {
                on.rect_stroke(cell.shrink(0.5), 0.0, Stroke::new(1.0_f32, pal.accent), StrokeKind::Inside);
            }
            let Some(m) = &it.side[side] else { continue };
            let x = left + 8.0 + depth as f32 * DEEP;
            let room = Rect::from_min_max(cell.min, pos2(cell.right() - sizes.size - sizes.date, cell.bottom()));
            let name = on.with_clip_rect(room.intersect(on.clip_rect()));
            let ink = if it.state == State::Unknown && it.note.is_none() { pal.soft } else { pal.ink };
            let small = Rect::from_center_size(pos2(x + 6.0, y), Vec2::splat(12.0));
            if it.dir {
                icons::draw(&name, small, if self.open.contains(&it.rel) { Icon::ChevronDown } else { Icon::ChevronRight }, pal.soft);
            }
            let icon = Rect::from_center_size(pos2(x + 24.0, y), Vec2::splat(16.0));
            icons::draw(&name, icon, if it.dir { Icon::Folder } else { Icon::File }, if it.dir { pal.accent } else { pal.soft });
            let text = m.name.to_string_lossy();
            let g = name.layout_no_wrap(text.to_string(), sizes.font.clone(), ink);
            let at = pos2(x + 37.0, y - g.size().y / 2.0);
            if hit {
                name.rect_filled(Rect::from_min_size(at, g.size()).expand2(vec2(3.0, 0.0)), 3.0, pal.hit);
            }
            spots::note(format_args!("{side} {text}"), Rect::from_min_size(at, g.size()));
            name.galley(at, g, ink);
            if it.dir {
                continue;
            }
            if sizes.size > 0.0 {
                on.text(pos2(cell.right() - sizes.date - 10.0, y), Align2::RIGHT_CENTER, size_text(m.size), sizes.font.clone(), pal.ink);
            }
            if let (true, Some(t)) = (sizes.date > 0.0, m.time) {
                on.text(
                    pos2(cell.right() - sizes.date + 8.0, y),
                    Align2::LEFT_CENTER,
                    date_text(t),
                    sizes.font.clone(),
                    self.date_ink(it, side, pal),
                );
            }
        }
        let dark = ui.visuals().dark_mode;
        let (icon, ink) = match it.state {
            State::Same => (Icon::Equal, pal.soft),
            State::Modified => (Icon::NotEqual, theme::ink_of(st.colors.modified, dark)),
            State::OnlyLeft => (Icon::Left, theme::ink_of(st.colors.missing, dark)),
            State::OnlyRight => (Icon::Right, theme::ink_of(st.colors.inserted, dark)),
            State::Unknown if it.note.is_none() => return,
            State::Unknown => (Icon::Warn, pal.warn),
        };
        let mid = Rect::from_center_size(pos2(r.left() + sizes.half + MID / 2.0, y), Vec2::splat(15.0));
        icons::draw(on, mid, icon, ink);
    }

    /// Newer dates in green, older ones in red.
    fn date_ink(&self, it: &Item, side: usize, pal: &Palette) -> Color32 {
        let time = |s: usize| it.side[s].as_ref().and_then(|m| m.time);
        match (time(side), time(1 - side)) {
            (Some(a), Some(b)) if it.state != State::Same && a > b => pal.good,
            (Some(a), Some(b)) if it.state != State::Same && a < b => pal.danger,
            _ => pal.ink,
        }
    }

    fn row_mouse(&mut self, ui: &Ui, resp: &Response, i: usize, depth: usize, r: Rect, sizes: &Sizes) {
        let Some(at) = resp.interact_pointer_pos().filter(|_| resp.clicked() || resp.secondary_clicked()) else {
            if resp.hovered() {
                self.tip(ui, resp, i, r, sizes);
            }
            return;
        };
        ui.memory_mut(|m| m.request_focus(self.list_id()));
        let side = (at.x > r.left() + sizes.half + MID / 2.0) as usize;
        let left = r.left() + if side == 0 { 0.0 } else { sizes.half + MID };
        let arrow = left + 4.0 + depth as f32 * DEEP;
        if resp.secondary_clicked() {
            if !self.picked[side].contains(&i) {
                self.click(i, side, Modifiers::NONE);
            }
        } else if self.tree.items[i].dir && self.there(i, side) && (arrow..arrow + 18.0).contains(&at.x) {
            self.toggle(i);
        } else if resp.double_clicked() {
            self.open_item(i);
        } else {
            self.click(i, side, ui.input(|i| i.modifiers));
        }
    }

    /// The whole name when it doesn't fit, and why something wasn't compared.
    fn tip(&self, ui: &Ui, resp: &Response, i: usize, r: Rect, sizes: &Sizes) {
        let it = &self.tree.items[i];
        let Some(at) = ui.input(|i| i.pointer.hover_pos()) else { return };
        let x = at.x - r.left();
        if (sizes.half..sizes.half + MID).contains(&x) {
            resp.clone().on_hover_text_at_pointer(Self::state_of(it));
            return;
        }
        let name = ui.painter().layout_no_wrap(it.name.clone(), sizes.font.clone(), Color32::WHITE).size().x;
        let depth = it.rel.components().count().saturating_sub(1) as f32;
        if name + 45.0 + depth * DEEP > sizes.half - sizes.size - sizes.date {
            resp.clone().on_hover_text_at_pointer(it.rel.display().to_string());
        }
    }

    fn toggle(&mut self, i: usize) {
        let rel = self.tree.items[i].rel.clone();
        if !self.open.remove(&rel) {
            self.open.insert(rel);
        }
        self.turn += 1;
    }

    fn open_item(&mut self, i: usize) {
        if self.tree.items[i].dir {
            self.toggle(i);
        } else {
            self.launch(i);
        }
    }

    fn keys(&mut self, ui: &Ui, st: &mut Settings, page: usize) {
        let (events, alt) = ui.input(|i| (i.events.clone(), i.modifiers.alt));
        for e in events {
            match e {
                Input::Key { key, pressed: true, modifiers: m, .. } if !m.alt => self.key(ui, st, key, m, page),
                Input::Copy => {
                    let ctx = ui.ctx().clone();
                    self.run(Cmd::CopyPath, &ctx, st);
                }
                Input::Text(t) if !alt => self.jump_to(&t),
                _ => {}
            }
            self.arrange(st);
        }
    }

    fn key(&mut self, ui: &Ui, st: &mut Settings, key: Key, m: Modifiers, page: usize) {
        if self.rows.is_empty() {
            return;
        }
        let last = self.rows.len() - 1;
        let at = self.rows.iter().position(|r| r.0 == self.cursor);
        let by = |n: isize| at.map_or(0, |a| a.saturating_add_signed(n).min(last));
        let to = match key {
            Key::ArrowDown => by(1),
            Key::ArrowUp => by(-1),
            Key::PageDown => by(page as isize - 1),
            Key::PageUp => by(1 - page as isize),
            Key::Home => 0,
            Key::End => last,
            Key::Tab => return self.go_to_side(1 - self.side),
            Key::Enter => {
                let one = self.picked[0].len() + self.picked[1].len() == 1;
                match self.cursor {
                    i if i != 0 && one => self.open_item(i),
                    _ => self.run(Cmd::CompareSelected, &ui.ctx().clone(), st),
                }
                return;
            }
            Key::ArrowRight | Key::ArrowLeft => {
                let Some((i, depth)) = at.map(|a| self.rows[a]) else { return };
                let open = self.open.contains(&self.tree.items[i].rel);
                let dir = self.tree.items[i].dir;
                match key {
                    Key::ArrowRight if dir && !open => return self.toggle(i),
                    Key::ArrowLeft if dir && open => return self.toggle(i),
                    Key::ArrowLeft if depth > 0 => {
                        let parent = self.tree.items[i].parent;
                        self.rows.iter().position(|r| r.0 == parent).unwrap_or(0)
                    }
                    Key::ArrowRight if dir => by(1),
                    _ => return,
                }
            }
            _ => return,
        };
        let i = self.rows[to].0;
        self.click(i, self.side, Modifiers { command: false, ..m });
        self.go = true;
    }

    /// Typing the start of a name jumps to it.
    fn jump_to(&mut self, t: &str) {
        if self.typing.1.elapsed() > Duration::from_millis(900) {
            self.typing.0.clear();
        }
        self.typing.0 += &t.to_lowercase();
        self.typing.1 = Instant::now();
        let at = self.rows.iter().position(|r| r.0 == self.cursor).unwrap_or(0);
        // One letter goes on to the next name, more of them make it precise.
        let from = if self.typing.0.chars().count() > 1 { at } else { at + 1 };
        let order = (from..self.rows.len()).chain(0..from.min(self.rows.len()));
        let next = order.map(|n| self.rows[n].0).find(|i| self.tree.items[*i].name.to_lowercase().starts_with(&self.typing.0));
        if let Some(i) = next {
            self.click(i, self.side, Modifiers::NONE);
            self.go = true;
        }
    }

    fn menu(&self, ui: &mut Ui, i: usize) -> Option<Cmd> {
        let mut out = None;
        ui.set_min_width(230.0);
        let mut item = |ui: &mut Ui, text: &str, c: Cmd| {
            if widgets::item(ui, None, self.can(c), text, c) {
                out = Some(c);
            }
        };
        let two = self.picked[0].len() == 1 && self.picked[1].len() == 1 && self.picked[0] != self.picked[1];
        item(
            ui,
            if two {
                "Compare these two"
            } else if self.tree.items[i].dir {
                "Compare this folder on its own"
            } else {
                "Compare"
            },
            Cmd::CompareSelected,
        );
        item(ui, "Compare again", Cmd::RefreshSelected);
        ui.separator();
        item(ui, "Copy to the right…", Cmd::ToRight);
        item(ui, "Copy to the left…", Cmd::ToLeft);
        item(ui, "Copy to a folder…", Cmd::CopyTo);
        ui.separator();
        item(ui, "Rename…", Cmd::Rename);
        item(ui, "New folder…", Cmd::NewFolder);
        item(ui, "Move to the trash…", Cmd::Trash);
        ui.separator();
        item(ui, "Copy the path", Cmd::CopyPath);
        item(ui, "Show in the file manager", Cmd::Reveal);
        out
    }

    fn find_bar(&mut self, ui: &mut Ui) {
        if !self.find.open {
            return;
        }
        let pal = theme::of(ui);
        let ctx = ui.ctx().clone();
        let mut step = None;
        Frame::NONE.fill(pal.panel).inner_margin(Margin::symmetric(10, 5)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                icons::draw(ui.painter(), r, Icon::Search, pal.soft);
                let id = self.id.with("find");
                if ui.memory(|m| m.has_focus(id)) {
                    step = ui.input_mut(|i| {
                        let back = i.consume_key(Modifiers::SHIFT, Key::Enter);
                        (back || i.consume_key(Modifiers::NONE, Key::Enter)).then_some(!back)
                    });
                }
                let hint = if self.find.inside { "Find text in the files" } else { "Find a file or folder" };
                let field = widgets::field(ui, TextEdit::singleline(&mut self.find.text).id(id).hint_text(hint).desired_width(260.0), hint);
                if std::mem::take(&mut self.find.grab) {
                    field.request_focus();
                }
                if widgets::check(ui, &mut self.find.inside, "Inside the files").changed() {
                    self.find.hits.clear();
                }
                if !self.find.hits.is_empty() {
                    ui.colored_label(pal.soft, count(self.find.hits.len(), "hit"));
                } else if self.find.inside && self.find.seen.as_ref().is_none_or(|s| s.0 != self.find.text) && !self.find.text.is_empty() {
                    ui.colored_label(pal.soft, "Press Enter to search");
                }
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if widgets::tool(ui, Tool { icon: Icon::Close, label: "", tip: "Close (Escape)", enabled: true, on: false }).clicked() {
                        self.find.open = false;
                        self.grab_focus = true;
                    }
                });
            });
        });
        // Names are found while typing, texts only when asked for.
        if !self.find.inside || step.is_some() {
            self.look(&ctx);
        }
        if let Some(forward) = step {
            self.find_step(forward);
        }
    }

    /// Shows the first few of many paths.
    fn some(ui: &mut Ui, all: &[&Path], root: &Path) {
        let pal = theme::of(ui);
        for p in all.iter().take(6) {
            let p = p.strip_prefix(root).unwrap_or(p).display().to_string();
            let font = FontId::monospace(12.0);
            let p = widgets::fit_path(ui, &p, &font, ui.available_width() - 14.0);
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.label(RichText::new(p).font(font));
            });
        }
        if all.len() > 6 {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                ui.colored_label(pal.soft, format!("and {} more", all.len() - 6));
            });
        }
    }

    fn work_dialog(ui: &mut Ui, plan: &Plan, into: &Path, mirror: bool, trash: bool) -> Option<usize> {
        let pal = theme::of(ui);
        ui.label(format!("Into {}", into.display()));
        ui.add_space(6.0);
        let replaced: Vec<&Path> = plan.files.iter().filter(|f| f.replaces).map(|f| f.to.as_path()).collect();
        let new: Vec<&Path> = plan.files.iter().filter(|f| !f.replaces).map(|f| f.to.as_path()).collect();
        let mut group = |say: String, list: Vec<&Path>, ink: Color32| {
            if !list.is_empty() {
                ui.label(RichText::new(say).font(theme::bold(13.0)).color(ink));
                Self::some(ui, &list, into);
                ui.add_space(6.0);
            }
        };
        group(count(new.len(), "new file"), new, pal.ink);
        let old = if trash { "the old ones go to the trash" } else { "the old ones are lost" };
        group(format!("{} replaced, {old}", count(replaced.len(), "file")), replaced, pal.warn);
        let kinds = [(plan.gone_files, "file"), (plan.gone_folders, "folder")];
        let kinds: Vec<String> = kinds.iter().filter(|k| k.0 > 0).map(|(n, what)| count(*n, what)).collect();
        let gone = format!("{} moved to the trash", kinds.join(" and "));
        group(gone, plan.gone.iter().map(|p| p.as_path()).collect(), pal.danger);
        let mut more = |n: usize, say: String| {
            if n > 0 {
                ui.colored_label(pal.soft, say);
            }
        };
        more(plan.folders.len(), format!("{} created.", count(plan.folders.len(), "folder")));
        more(plan.odd, format!("{} left out: links to folders, pipes and the like have no content to copy.", count(plan.odd, "item")));
        more(plan.unread, format!("{} left out, because of missing rights to read it.", count(plan.unread, "item")));
        more(plan.gone_folders, "Folders go with everything in them, also files your filters hide.".into());
        widgets::answers(ui, &["Cancel", if mirror { "Mirror" } else { "Copy" }])
    }

    fn dialogs(&mut self, ctx: &Context, st: &Settings) {
        let Some(mut ask) = self.ask.take() else { return };
        let mut browse = false;
        let fresh = std::mem::take(&mut self.fresh);
        let answer = match &mut ask {
            Ask::Work { plan, title, into, mirror } => {
                widgets::dialog(ctx, title, 520.0, |ui| Self::work_dialog(ui, plan, into, *mirror, st.trash_replaced))
            }
            Ask::CopyTo { chosen, target, keep, .. } => widgets::dialog(ctx, "Copy to a folder", 520.0, |ui| {
                ui.label(format!("{} selected.", count(chosen.len(), "item")));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let b = ui.button("Choose…");
                    spots::note("Choose…", b.rect);
                    browse = b.clicked();
                    let edit = TextEdit::singleline(target).hint_text("Folder to copy into").desired_width(f32::INFINITY);
                    widgets::field(ui, edit, "Folder to copy into");
                });
                widgets::heading(ui, "Folders around the files");
                widgets::choice(ui, keep, Keep::Relative, "Keep them below the selected items");
                widgets::choice(ui, keep, Keep::Full, "Keep all of them, from the compared folder on");
                widgets::choice(ui, keep, Keep::Flat, "Leave them out and put all files next to each other");
                widgets::answers(ui, &["Cancel", "Continue"])
            }),
            Ask::Trash { paths } => widgets::dialog(ctx, "Move to the trash?", 520.0, |ui| {
                Self::some(ui, &paths.iter().map(|p| p.as_path()).collect::<Vec<_>>(), Path::new(""));
                ui.add_space(6.0);
                ui.colored_label(theme::of(ui).soft, "Folders go with everything in them, also files your filters hide.");
                widgets::answers(ui, &["Cancel", "Move to the trash"])
            }),
            Ask::Rename { text, paths, both, wrong } => widgets::dialog(ctx, "Rename", 420.0, |ui| {
                Self::name_field(ui, text, fresh, wrong);
                if paths.len() == 2 {
                    ui.add_space(4.0);
                    widgets::check(ui, both, "Rename it on both sides");
                }
                widgets::answers(ui, &["Cancel", "Rename"])
            }),
            Ask::NewFolder { text, places, both, wrong } => widgets::dialog(ctx, "New folder", 420.0, |ui| {
                ui.colored_label(theme::of(ui).soft, format!("In {}", places[0].display()));
                ui.add_space(4.0);
                Self::name_field(ui, text, fresh, wrong);
                if places.len() == 2 {
                    ui.add_space(4.0);
                    widgets::check(ui, both, "Create it on both sides");
                }
                widgets::answers(ui, &["Cancel", "Create"])
            }),
            Ask::Failed(done) => widgets::dialog(ctx, "Not everything worked", 620.0, |ui| {
                ui.label(&done.say);
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("{} didn't work:", count(done.failed.len(), "item")))
                        .font(theme::bold(13.0))
                        .color(theme::of(ui).danger),
                );
                let height = (ctx.content_rect().height() - 300.0).clamp(60.0, 320.0);
                ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                    for f in done.failed.iter().take(200) {
                        ui.add(egui::Label::new(f).wrap());
                    }
                    if done.failed.len() > 200 {
                        ui.colored_label(theme::of(ui).soft, format!("and {} more", done.failed.len() - 200));
                    }
                });
                widgets::answers(ui, &["Close"])
            }),
        };
        if browse {
            let mut pick = Pick::new(Want::Folder, "Choose the folder to copy into");
            pick.dir = self.last_target.clone().or(Some(self.roots[self.side].clone()));
            self.wants = Some((pick, Purpose::Target));
        }
        match answer {
            None => self.ask = Some(ask),
            Some(0) => self.grab_focus = true,
            Some(_) => {
                self.grab_focus = true;
                self.do_it(ctx, st, ask);
            }
        }
    }

    /// The field for a name, and below it why the last one couldn't be used.
    fn name_field(ui: &mut Ui, text: &mut String, fresh: bool, wrong: &Option<String>) {
        let id = ui.scope_id().with("name");
        let field = widgets::field(ui, TextEdit::singleline(text).id(id).desired_width(f32::INFINITY), "name");
        if fresh {
            field.request_focus();
            // Whoever renames a file rarely means its ending.
            let stem = text.rfind('.').filter(|p| *p > 0).unwrap_or(text.len());
            let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
            let end = egui::text::CCursor::new(text[..stem].chars().count());
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
            state.store(ui.ctx(), id);
        }
        if let Some(why) = wrong {
            ui.add_space(2.0);
            ui.add(egui::Label::new(RichText::new(why).color(theme::of(ui).danger)).wrap());
            spots::note("what is wrong", ui.min_rect());
        }
    }

    pub(super) fn do_it(&mut self, ctx: &Context, st: &Settings, ask: Ask) {
        let trash = st.trash_replaced;
        match ask {
            Ask::Work { plan, mirror, .. } => {
                let what = if mirror { "Mirroring" } else { "Copying" };
                self.start(ctx, what, true, move |tx, prog| drop(tx.send(Step::Done(plan.carry_out(trash, prog)))));
            }
            Ask::CopyTo { side, chosen, target, keep } => {
                let into = crate::paths::typed(&target);
                if target.trim().is_empty() {
                    self.message = Some("Choose a folder to copy into.".into());
                    self.ask = Some(Ask::CopyTo { side, chosen, target, keep });
                    return;
                }
                self.last_target = Some(into.clone());
                let mut plan = Plan::into(&self.tree, &self.roots, &chosen, side, &into, keep);
                if !into.is_dir() {
                    plan.folders.insert(0, into.clone());
                }
                self.ask = Some(Ask::Work { plan, title: "Copy to this folder?", into, mirror: false });
            }
            Ask::Trash { paths } => {
                self.start(ctx, "Moving to the trash", true, move |tx, prog| drop(tx.send(Step::Done(work::throw_away(&paths, prog)))))
            }
            Ask::Failed(_) => {}
            Ask::Rename { text, paths, both, .. } => {
                if let Err(e) = work::rename(&paths[..if both { paths.len() } else { 1 }], text.trim()) {
                    // The person can correct the name right there.
                    self.fresh = true;
                    self.ask = Some(Ask::Rename { text, paths, both, wrong: Some(e) });
                    return;
                }
                self.message = Some(format!("Renamed to “{}”.", text.trim()).into());
                self.rescan(ctx, st, None);
            }
            Ask::NewFolder { text, places, both, .. } => {
                let name = text.trim().to_string();
                if let Err(e) = work::new_folders(&places[..if both { places.len() } else { 1 }], &name) {
                    self.fresh = true;
                    self.ask = Some(Ask::NewFolder { text, places, both, wrong: Some(e) });
                    return;
                }
                self.message = Some(format!("Created “{name}”.").into());
                let mut above = self.cursor;
                while above != 0 {
                    self.open.insert(self.tree.items[above].rel.clone());
                    above = self.tree.items[above].parent;
                }
                self.rescan(ctx, st, None);
            }
        }
    }

    /// The status line: progress, or what differs and what is selected.
    pub(super) fn draw_status(&mut self, ui: &mut Ui) {
        let pal = theme::of(ui);
        ui.horizontal(|ui| {
            if let Some(j) = &self.job {
                let (done, total) = (j.prog.done.load(Ordering::Relaxed), j.prog.total.load(Ordering::Relaxed));
                if total > 0 {
                    let bar = egui::ProgressBar::new(done as f32 / total as f32).desired_width(180.0).desired_height(8.0).fill(pal.accent);
                    ui.add(bar);
                    ui.label(format!("{} {done} of {total}", j.what));
                } else {
                    ui.add(egui::Spinner::new().size(13.0).color(pal.soft));
                    ui.label(format!("Listing {done}"));
                }
                if widgets::link(ui, "Stop").clicked() {
                    j.prog.stop.store(true, Ordering::Relaxed);
                }
                return;
            }
            if self.tree.items.is_empty() {
                let say = if self.failed.is_some() { "The folders could not be compared" } else { "No folders compared yet" };
                ui.label(RichText::new(say).color(pal.soft));
                return;
            }
            let n = |s: State| self.tree.items.iter().filter(|i| !i.dir && i.state == s).count();
            let parts = [
                (State::Modified, "changed"),
                (State::OnlyLeft, "only on the left"),
                (State::OnlyRight, "only on the right"),
                (State::Same, "equal"),
                (State::Unknown, "not compared"),
            ];
            let mut list: Vec<String> =
                parts.iter().map(|(s, t)| (n(*s), t)).filter(|x| x.0 > 0).map(|(n, t)| format!("{n} {t}")).collect();
            if list.is_empty() {
                list.push("No files".into());
            }
            widgets::announce(&ui.label(list.join("  ·  ")));
            if self.tree.left_out > 0 {
                let r = ui.label(RichText::new(format!("·  {} left out by the filters", self.tree.left_out)).color(pal.soft));
                r.on_hover_text("The options tell which files take part.");
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                // Adding up thousands of files takes too long to do it every time.
                let now = self.picked.iter().flatten().fold(self.turn ^ self.side as u64, |h, i| mix(h, *i as u64));
                if self.summary.0 != now {
                    let all: BTreeSet<usize> = (0..2).flat_map(|s| self.chosen(s)).collect();
                    let size = |i: usize| {
                        self.tree.items[i].side[self.side]
                            .as_ref()
                            .or(self.tree.items[i].side[1 - self.side].as_ref())
                            .map_or(0, |m| m.size)
                    };
                    let sum: u64 = all.iter().flat_map(|i| self.tree.below(*i)).filter(|i| !self.tree.items[*i].dir).map(size).sum();
                    let say =
                        if all.is_empty() { String::new() } else { format!("{} selected, {}", count(all.len(), "item"), size_text(sum)) };
                    self.summary = (now, say);
                }
                if !self.summary.1.is_empty() {
                    ui.label(RichText::new(&self.summary.1).color(pal.soft));
                }
            });
        });
    }
}
