//! What surrounds the texts: finding and replacing, the structure, messages,
//! questions and the status line.
use super::*;
use crate::icons::{self, Icon};
use crate::text::search::{self, Hit, MAX_HITS, Query};
use crate::text::structure::State;
use crate::theme;
use crate::widgets::{self, Tool, spots};
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{
    Align, Button, Color32, FontId, Frame, Key, Margin, Modifiers, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, vec2,
};
use regex::Regex;

#[derive(Default)]
pub(super) struct Finder {
    pub open: bool,
    replace: bool,
    pub query: Query,
    with: String,
    /// Put the cursor into the field.
    grab: bool,
    pattern: Option<Result<Regex, String>>,
    built: Query,
    pub hits: Vec<Hit>,
    /// The side and text the hits belong to.
    seen: Option<(usize, u64, u64, Query)>,
}

impl Finder {
    /// The pattern while its hits should be shown.
    pub fn shown(&self) -> Option<&Regex> {
        self.pattern.as_ref()?.as_ref().ok().filter(|_| self.open)
    }
}

impl FileView {
    pub(super) fn open_find(&mut self, replace: bool) {
        let p = &self.panes[self.focus];
        let (a, b) = p.selection();
        if a < b && a.line == b.line {
            self.find.query.text = p.doc.slice(a, b);
        }
        self.find.open = true;
        self.find.replace = replace;
        self.find.grab = true;
    }

    /// Finds all places again if the text or the question changed.
    fn look(&mut self) {
        let f = &mut self.find;
        if f.built != f.query {
            f.built = f.query.clone();
            f.pattern = f.query.build().transpose();
        }
        let d = &self.panes[self.focus].doc;
        let key = (self.focus, d.rev, self.load, f.query.clone());
        if f.seen.as_ref() != Some(&key) {
            f.hits = match &f.pattern {
                Some(Ok(re)) => search::find_all(re, &d.lines),
                _ => vec![],
            };
            f.seen = Some(key);
        }
    }

    pub(super) fn find_step(&mut self, forward: bool) {
        if self.find.query.text.is_empty() {
            return self.open_find(false);
        }
        self.look();
        let (a, b) = self.panes[self.focus].selection();
        let hits = &self.find.hits;
        // The place that is selected already has been seen.
        let next = if forward {
            hits.iter().find(|h| h.0 >= b && **h != (a, b)).or(hits.first())
        } else {
            hits.iter().rev().find(|h| h.1 <= a).or(hits.last())
        };
        match next.copied() {
            Some((from, to)) => {
                self.active = None;
                self.move_to(self.focus, to, false);
                self.panes[self.focus].anchor = from;
            }
            None => self.message = Some(format!("“{}” isn't on this side.", self.find.query.text).into()),
        }
    }

    fn replace_one(&mut self) {
        self.look();
        let (a, b) = self.panes[self.focus].selection();
        if let (Some(re), true) = (self.find.shown().cloned(), self.find.hits.contains(&(a, b))) {
            let line = &self.panes[self.focus].doc.lines[a.line];
            let at = line.char_indices().nth(a.col).map_or(line.len(), |c| c.0);
            let new = search::replacement(&re, &self.find.query, line, at, &self.find.with);
            self.type_in(self.focus, &new, false);
        }
        self.find_step(true);
    }

    fn replace_all(&mut self) {
        self.look();
        let Some(re) = self.find.shown().cloned() else { return };
        if self.may_change(self.focus) {
            let n = search::replace_all(&mut self.panes[self.focus].doc, &re, &self.find.query, &self.find.with);
            self.message = Some(format!("Replaced {}.", plural(n, "place")).into());
        }
    }

    pub(super) fn find_bar(&mut self, ui: &mut Ui) {
        if !self.find.open {
            return;
        }
        self.look();
        let pal = theme::of(ui);
        let enter = |ui: &mut Ui| {
            ui.input_mut(|i| {
                let back = i.consume_key(Modifiers::SHIFT, Key::Enter);
                (back || i.consume_key(Modifiers::NONE, Key::Enter)).then_some(!back)
            })
        };
        let (mut step, mut one, mut all) = (None, false, false);
        Frame::none().fill(pal.panel).inner_margin(Margin::symmetric(10.0, 5.0)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                icons::draw(ui.painter(), r, Icon::Search, pal.soft);
                let id = self.id.with("find");
                // Enter looks further, so take it before the field gives up the cursor.
                if ui.memory(|m| m.has_focus(id)) {
                    step = enter(ui);
                }
                let field = TextEdit::singleline(&mut self.find.query.text).id(id).hint_text("Find on this side").desired_width(240.0);
                let field = ui.add(field);
                spots::note("Find on this side", field.rect);
                if std::mem::take(&mut self.find.grab) {
                    field.request_focus();
                    let end = self.find.query.text.chars().count();
                    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
                    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(end));
                    state.cursor.set_char_range(Some(all));
                    state.store(ui.ctx(), id);
                }
                let q = &mut self.find.query;
                for (on, label, tip) in [
                    (&mut q.case, "Aa", "Upper and lower case matter"),
                    (&mut q.word, "Word", "Whole words only"),
                    (&mut q.regex, ".*", "Use a regular expression"),
                ] {
                    let b = Button::new(RichText::new(label).color(if *on { pal.accent } else { pal.soft })).fill(if *on {
                        pal.accent_soft
                    } else {
                        pal.panel
                    });
                    let r = ui.add(b);
                    spots::note(tip, r.rect);
                    if r.on_hover_text(tip).clicked() {
                        *on = !*on;
                    }
                }
                let any = !self.find.hits.is_empty();
                let button = |ui: &mut Ui, icon, tip| widgets::tool(ui, Tool { icon, label: "", tip, enabled: any, on: false }).clicked();
                if button(ui, Icon::ChevronUp, "Previous (Shift+Enter)") {
                    step = Some(false);
                }
                if button(ui, Icon::ChevronDown, "Next (Enter)") {
                    step = Some(true);
                }
                let n = self.find.hits.len();
                let at = self.find.hits.binary_search(&self.panes[self.focus].selection()).ok();
                let say = match (&self.find.pattern, at) {
                    (Some(Err(e)), _) => e.clone(),
                    _ if self.find.query.text.is_empty() => String::new(),
                    (_, _) if n == 0 => "Not on this side".into(),
                    (_, Some(i)) => format!("{} of {n}", i + 1),
                    _ if n >= MAX_HITS => format!("more than {MAX_HITS}"),
                    _ => format!("{n} found"),
                };
                ui.add_space(4.0);
                ui.colored_label(if n == 0 { pal.warn } else { pal.soft }, say);
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if widgets::tool(ui, Tool { icon: Icon::Close, label: "", tip: "Close (Escape)", enabled: true, on: false }).clicked() {
                        self.find.open = false;
                        self.grab_focus = true;
                    }
                    if !self.find.replace && widgets::link(ui, "Replace…").clicked() {
                        self.find.replace = true;
                    }
                });
            });
            if self.find.replace {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_space(22.0);
                    let id = self.id.with("replace");
                    one |= ui.memory(|m| m.has_focus(id)) && enter(ui).is_some();
                    let field = ui.add(TextEdit::singleline(&mut self.find.with).id(id).hint_text("Replace with").desired_width(240.0));
                    spots::note("Replace with", field.rect);
                    let any = !self.find.hits.is_empty();
                    let r = ui.add_enabled(any, Button::new("Replace"));
                    spots::note("Replace", r.rect);
                    one |= r.clicked();
                    let r = ui.add_enabled(any, Button::new("Replace all"));
                    spots::note("Replace all", r.rect);
                    all = r.clicked();
                });
            }
        });
        if let Some(forward) = step {
            self.find_step(forward);
        }
        if one {
            self.replace_one();
        }
        if all {
            self.replace_all();
        }
    }

    /// Classes, functions and elements of both files, with what happened to them.
    pub(super) fn outline_panel(&mut self, ui: &mut Ui, st: &Settings) {
        if !self.outline {
            return;
        }
        let pal = theme::of(ui);
        let mut jump = None;
        let mut alone = None;
        let frame = Frame::none().fill(pal.window).inner_margin(Margin::symmetric(8.0, 8.0));
        egui::SidePanel::left(self.id.with("outline")).frame(frame).default_width(280.0).width_range(180.0..=600.0).show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Structure").font(theme::bold(13.5)));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if widgets::tool(ui, Tool { icon: Icon::Close, label: "", tip: "Close the structure", enabled: true, on: false })
                        .clicked()
                    {
                        self.outline = false;
                    }
                });
            });
            ui.horizontal(|ui| {
                widgets::check(ui, &mut self.outline_hide, "Hide equal parts");
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    let name = |s: Sort| match s {
                        Sort::Order => "In order",
                        Sort::Name => "By name",
                        Sort::Kind => "By kind",
                    };
                    egui::ComboBox::from_id_salt(self.id.with("sort")).width(86.0).selected_text(name(self.outline_sort)).show_ui(
                        ui,
                        |ui| {
                            for s in [Sort::Order, Sort::Name, Sort::Kind] {
                                ui.selectable_value(&mut self.outline_sort, s, name(s));
                            }
                        },
                    );
                });
            });
            ui.separator();
            let all = match &self.parts {
                Some(Ok(rows)) => rows,
                Some(Err(e)) => return drop(ui.label(RichText::new(*e).color(pal.soft))),
                None => return drop(ui.label(RichText::new("Reading the structure…").color(pal.soft))),
            };
            let mut rows: Vec<_> = all.iter().filter(|r| !self.outline_hide || r.state != State::Same).collect();
            match self.outline_sort {
                Sort::Order => {}
                Sort::Name => rows.sort_by_cached_key(|r| r.name.to_lowercase()),
                Sort::Kind => rows.sort_by_cached_key(|r| (r.what, r.name.to_lowercase())),
            }
            if rows.is_empty() {
                let say = if all.is_empty() { "No classes, functions or elements found." } else { "All parts are equal." };
                return drop(ui.label(RichText::new(say).color(pal.soft)));
            }
            ScrollArea::both().auto_shrink(false).show_rows(ui, 22.0, rows.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for r in &rows[range] {
                    let (c, say) = match r.state {
                        State::Same => (None, "equal"),
                        State::Changed => (Some(st.colors.modified), "changed"),
                        State::OnlyLeft => (Some(st.colors.missing), "only on the left"),
                        State::OnlyRight => (Some(st.colors.inserted), "only on the right"),
                        State::Moved => (Some(st.colors.moved), "moved"),
                    };
                    let deep = if self.outline_sort == Sort::Order { r.depth } else { 0 };
                    let mut text = LayoutJob::default();
                    text.append(&r.name, deep as f32 * 14.0, TextFormat::simple(FontId::proportional(13.0), pal.ink));
                    text.append(r.what, 8.0, TextFormat::simple(FontId::proportional(11.0), pal.soft));
                    let mut b = Button::new(text).stroke(Stroke::NONE).wrap_mode(egui::TextWrapMode::Extend);
                    b = b.fill(c.map_or(Color32::TRANSPARENT, theme::tint)).min_size(vec2(ui.available_width(), 21.0));
                    let b = ui.add(b).on_hover_text(format!("{}, {say}. Click to go there.", r.what));
                    spots::note(&r.name, b.rect);
                    if b.clicked() {
                        jump = Some((r.a.clone(), r.b.clone()));
                    }
                    b.context_menu(|ui| {
                        let both = r.a.clone().zip(r.b.clone());
                        let item = ui.add_enabled(both.is_some(), Button::new("Compare only this part"));
                        spots::note("Compare only this part", item.rect);
                        if item.clicked() {
                            alone = both.map(|b| (r.name.clone(), b));
                            ui.close_menu();
                        }
                    });
                }
            });
        });
        let last = self.panes.len() - 1;
        if let Some((name, (a, b))) = alone {
            let part = |p: usize, r: Range<usize>| {
                let pane = &self.panes[p];
                let mut d = Doc::from_text(&pane.doc.lines[r].join("\n"), Enc::Utf8, None);
                d.binary = pane.doc.binary;
                (d, format!("{name} in {}", pane.name()), pane.lang)
            };
            let sides = [part(0, a), part(last, b)];
            let mut v = FileView::new(vec![]);
            v.panes = sides
                .into_iter()
                .map(|(d, title, lang)| {
                    let mut p = Pane::new(d);
                    (p.title, p.lang) = (Some(title), lang);
                    p
                })
                .collect();
            self.events.push(Event::Show(Box::new(v)));
        }
        match jump {
            Some((Some(a), b)) => self.jump(0, a.start, b.map(|b| (last, b.start))),
            Some((None, Some(b))) => self.jump(last, b.start, None),
            _ => {}
        }
    }

    /// Shows a line in the upper part of the view.
    fn jump(&mut self, p: usize, line: usize, other: Option<(usize, usize)>) {
        self.active = None;
        self.focus = p;
        self.grab_focus = true;
        self.move_to(p, Pos { line, col: 0 }, false);
        self.go = Some(Go::Top(p, line));
        if let Some((q, line)) = other {
            self.panes[q].own = (self.rows.of_line(q, line) as f32 - 3.0).max(0.0);
            (self.panes[q].caret, self.panes[q].anchor) = (Pos { line, col: 0 }, Pos { line, col: 0 });
        }
    }

    /// Strips above the texts that tell something about the files.
    pub(super) fn notices(&mut self, ui: &mut Ui) {
        if let Some(m) = self.merge.as_ref().filter(|m| !m.accepted) {
            let to = m.aside.as_ref().unwrap_or(&self.panes[1]).name();
            let other = if m.aside.is_some() { "Show the merged file" } else { "Show the original" };
            let say = format!("Another program waits for the merged file “{to}”.");
            match widgets::notice(ui, false, true, &say, &[other, "Take mine", "Take the original", "Take theirs", "Accept the result"]) {
                Some(0) => self.show_base(m.aside.is_none()),
                Some(n @ 1..=3) => self.take_all(n - 1),
                Some(4) => self.accept_merge(),
                _ => {}
            }
        }
        for p in 0..self.panes.len() {
            let name = self.panes[p].name();
            match self.panes[p].disk {
                Disk::Same => {}
                Disk::Changed => {
                    let say = format!("Another program changed “{name}”.");
                    match widgets::notice(ui, true, false, &say, &["Keep my version", "Read it again"]) {
                        Some(1) => self.reload(p),
                        Some(_) => {
                            self.panes[p].doc.accept_disk();
                            self.panes[p].disk = Disk::Same;
                        }
                        None => {}
                    }
                }
                Disk::Gone => {
                    let say = format!("“{name}” was moved or deleted. Saving creates it again.");
                    if widgets::notice(ui, true, false, &say, &[]).is_some() {
                        self.panes[p].doc.accept_disk();
                        self.panes[p].disk = Disk::Same;
                    }
                }
            }
        }
        if !self.exact() {
            return;
        }
        let empty = self.panes.iter().all(|p| p.doc.path.is_none() && p.doc.lines == [""]);
        let binary = self.panes.iter().any(|p| p.doc.binary);
        let (a, b) = (&self.panes[0].doc, &self.panes[self.panes.len() - 1].doc);
        let none = self.live().next().is_none();
        let mut say: Vec<(&'static str, bool, String)> = vec![];
        if self.twice {
            say.push(("twice", true, "The same file is open on two sides.".into()));
        }
        if binary {
            say.push(("binary", false, "These aren't text files, so their bytes are shown. They can be compared but not changed.".into()));
        }
        if empty || self.twice || !none {
            // Nothing to say about equality.
        } else if !self.equal {
            say.push(("ignored", false, "The files differ only in ways the options leave out.".into()));
        } else if a.enc != b.enc || a.eol_name() != b.eol_name() {
            let what = |d: &Doc| format!("{}, {}", d.enc.name(), d.eol_name());
            say.push(("stored", false, format!("The texts are equal, but they are stored differently: {} and {}.", what(a), what(b))));
        } else {
            say.push(("equal", false, if self.three() { "All files are equal." } else { "Both files are equal." }.into()));
        }
        // Once a message no longer fits, it may show up again later.
        self.hidden.retain(|k| say.iter().any(|s| s.0 == *k));
        for (key, warn, text) in say {
            if !self.hidden.contains(key) && widgets::notice(ui, warn, false, &text, &[]).is_some() {
                self.hidden.insert(key);
            }
        }
    }

    pub(super) fn dialogs(&mut self, ctx: &Context) {
        if let Some(mut text) = self.goto.take() {
            let last = self.panes[self.focus].doc.lines.len();
            let answer = widgets::dialog(ctx, "Go to line", 300.0, |ui| {
                let field = ui.add(TextEdit::singleline(&mut text).hint_text(format!("1 to {last}")).desired_width(f32::INFINITY));
                widgets::take_cursor(ui, &field);
                widgets::answers(ui, &["Cancel", "Go"])
            });
            match answer {
                None => self.goto = Some(text),
                Some(n) => {
                    self.grab_focus = true;
                    if let (1, Ok(line)) = (n, text.trim().parse::<usize>()) {
                        self.jump(self.focus, line.clamp(1, last) - 1, None);
                    }
                }
            }
        }
        match self.ask {
            Some(Ask::Overwrite(p)) => {
                let say =
                    format!("Another program changed “{}” after you opened it. Saving now replaces those changes.", self.panes[p].name());
                let answer = widgets::dialog(ctx, "The file changed", 420.0, |ui| {
                    ui.label(say);
                    widgets::answers(ui, &["Cancel", "Save anyway"])
                });
                if let Some(n) = answer {
                    self.ask = None;
                    let saved = if n == 0 { Saved::No } else { self.save(p, false, true) };
                    self.answered(saved);
                }
            }
            Some(Ask::Reload) => {
                let answer = widgets::dialog(ctx, "Read the files again?", 420.0, |ui| {
                    ui.label("Your unsaved changes are replaced by what is on disk. Undo brings them back.");
                    widgets::answers(ui, &["Cancel", "Read again"])
                });
                if let Some(n) = answer {
                    self.ask = None;
                    if n == 1 {
                        self.reload_all();
                    }
                }
            }
            Some(Ask::Unfinished) => {
                let (conflicts, others) = self.missing();
                let what = match (conflicts, others) {
                    (0, n) => plural(n, "change"),
                    (c, 0) => plural(c, "conflict"),
                    (c, n) => format!("{} and {}", plural(c, "conflict"), plural(n, "other change")),
                };
                let one = conflicts + others == 1;
                let say = format!(
                    "{what} {} not in the merged file yet. If you accept it now, {} left out.",
                    if one { "is" } else { "are" },
                    if one { "it is" } else { "they are" }
                );
                let go_on = if conflicts > 0 { "Show the conflict" } else { "Merge the rest" };
                let answer = widgets::dialog(ctx, "The merge isn't complete", 440.0, |ui| {
                    ui.label(say);
                    widgets::answers(ui, &["Cancel", "Accept anyway", go_on])
                });
                if let Some(n) = answer {
                    self.ask = None;
                    match n {
                        0 => self.grab_focus = true,
                        1 => self.finish(true),
                        _ if conflicts > 0 => self.then = Some(Then::Conflict),
                        _ => {
                            self.auto_merge();
                            self.then = Some(Then::Accept);
                        }
                    }
                }
            }
            None => {}
        }
    }

    /// The status line: counts on the left, facts about the side on the right.
    pub(super) fn draw_status(&mut self, ui: &mut Ui) {
        let pal = theme::of(ui);
        let s = self.status();
        ui.horizontal(|ui| {
            if s.busy {
                ui.add(egui::Spinner::new().size(13.0).color(pal.soft));
            }
            ui.label(s.text);
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().button_padding = vec2(7.0, 2.0);
                let quiet = &mut ui.visuals_mut().widgets.inactive;
                quiet.weak_bg_fill = Color32::TRANSPARENT;
                quiet.fg_stroke.color = pal.soft;
                quiet.bg_stroke = Stroke::NONE;
                let d = &self.panes[self.focus].doc;
                let (binary, enc, eol, eol_name) = (d.binary, d.enc, d.eol(), d.eol_name());
                let lang = self.panes[self.focus].lang;
                let menu = widgets::menu(ui, if binary { "Bytes" } else { lang.name() }, |ui| {
                    ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                        ui.set_min_width(150.0);
                        for l in Lang::all() {
                            if ui.selectable_label(l == lang, l.name()).clicked() {
                                self.panes[self.focus].lang = l;
                                self.panes[self.focus].colors = None;
                                ui.close_menu();
                            }
                        }
                    });
                });
                spots::note("language", menu.on_hover_text("How this side is colored").rect);
                if binary {
                    return;
                }
                let menu = widgets::menu(ui, enc.name(), |ui| {
                    for e in Enc::ALL {
                        let r = ui.selectable_label(e.name() == enc.name(), e.name());
                        spots::note(e.name(), r.rect);
                        if r.clicked() {
                            self.set_enc(e);
                            ui.close_menu();
                        }
                    }
                });
                spots::note("encoding", menu.on_hover_text("How letters are stored in the file").rect);
                let menu = widgets::menu(ui, eol_name, |ui| {
                    for e in Eol::ALL {
                        let on = e == eol && !self.panes[self.focus].doc.mixed_ends();
                        let r = ui.selectable_label(on, e.name());
                        spots::note(e.name(), r.rect);
                        if r.clicked() {
                            self.set_eol(e);
                            ui.close_menu();
                        }
                    }
                });
                spots::note("line ends", menu.on_hover_text("How lines end in the file").rect);
                let b = ui.add(Button::new(s.place)).on_hover_text("Go to a line");
                spots::note("place", b.rect);
                if b.clicked() {
                    self.goto = Some(String::new());
                }
            });
        });
    }
}
