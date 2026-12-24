//! The start page: what to compare, and what was compared last.
use super::*;
use crate::paths::{names, places};
use eframe::egui::{CursorIcon, FontId, Painter, Role, UiBuilder, WidgetInfo};

/// The page doesn't get wider than this, however large the window is.
const WIDTH: f32 = 860.0;

/// What somebody chose on the page.
enum Choice {
    Do(Cmd),
    /// Sample texts; true for three of them.
    Example(bool),
    Again(Vec<PathBuf>),
    /// Takes one comparison off the list, or all of them.
    Forget(Option<usize>),
}

/// The small drawing on a card: sheets or folders with a change in them.
fn picture(p: &Painter, r: Rect, cmd: Cmd, color: Color32, pal: &theme::Palette) {
    let ink = theme::between(pal.paper, pal.soft, 0.45);
    let sheets = if cmd == Cmd::NewThree { 3 } else { 2 };
    for k in 0..sheets {
        let at = r.left_top() + vec2(18.0 + k as f32 * 54.0, 20.0);
        if cmd == Cmd::NewFolders {
            let front = if k == 1 { color } else { ink };
            p.rect_filled(Rect::from_min_size(at + vec2(0.0, 7.0), vec2(20.0, 12.0)), 3.0, front);
            p.rect_filled(Rect::from_min_size(at + vec2(0.0, 13.0), vec2(43.0, 35.0)), 4.0, front);
            continue;
        }
        p.rect(Rect::from_min_size(at, vec2(43.0, 60.0)), 4.0, pal.window, Stroke::new(1.0_f32, ink), StrokeKind::Inside);
        for l in 0..5 {
            let hit = l == 2 || (sheets == 3 && l == 3 && k > 0);
            let w = [30.0, 22.0, 32.0, 26.0, 18.0][l];
            p.rect_filled(Rect::from_min_size(at + vec2(6.0, 8.0 + l as f32 * 10.0), vec2(w, 5.0)), 1.5, if hit { color } else { ink });
        }
    }
}

/// A large button that starts one kind of comparison.
fn card(ui: &mut Ui, width: f32, (title, text): (&str, &str), color: Color32, cmd: Cmd) -> bool {
    let pal = theme::of(ui);
    let (r, resp) = ui.allocate_exact_size(vec2(width, 182.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("{title}: {text}")));
    spots::note(format_args!("card {title}"), r);
    let hot = resp.hovered() || resp.has_focus();
    let edge = Stroke::new(if hot { 1.5_f32 } else { 1.0 }, if hot { pal.accent } else { pal.line });
    let p = ui.painter();
    p.rect(r, 10.0, pal.paper, edge, StrokeKind::Inside);
    picture(p, r, cmd, color, pal);
    p.text(r.left_top() + vec2(18.0, 96.0), Align2::LEFT_TOP, title, theme::bold(16.0), pal.ink);
    let words = p.layout(text.into(), theme::text(13.0), pal.soft, width - 34.0);
    p.galley(r.left_top() + vec2(18.0, 122.0), words, pal.soft);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// One of the comparisons made before.
fn past(ui: &mut Ui, n: usize, paths: &[PathBuf], folders: bool) -> Option<Choice> {
    let pal = theme::of(ui);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let resp = ui.interact(r, Id::unique(("recent", n)), Sense::click());
    let cross = Rect::from_center_size(pos2(r.right() - 20.0, r.center().y), vec2(24.0, 24.0));
    let x = ui.interact(cross, Id::unique(("forget", n)), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Compare again: {}", places(paths, ", "))));
    x.widget_info(|| WidgetInfo::labeled(Role::Button, true, format!("Take {} off the list", names(paths))));
    spots::note(format_args!("recent {n}"), r);
    let p = ui.painter();
    if resp.hovered() || x.hovered() || resp.has_focus() || x.has_focus() {
        p.rect_filled(r, 8.0, pal.hover);
        icons::draw(p, cross.shrink(5.0), Icon::Close, if x.hovered() || x.has_focus() { pal.ink } else { pal.soft });
    }
    let icon = match paths.len() {
        _ if folders => Icon::Folders,
        3 => Icon::Three,
        _ => Icon::Files,
    };
    icons::draw(p, Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), vec2(20.0, 20.0)), icon, pal.accent);
    let width = r.width() - 88.0;
    let big = theme::text(13.5);
    let write = |y: f32, text: &str, font: &FontId, ink: Color32| {
        let words = p.layout_job(crate::field::name_job(text, font, ink));
        p.galley(pos2(r.left() + 46.0, r.top() + y), words, ink);
    };
    write(5.0, &widgets::fit_path(ui, &names(paths), &big, width), &big, pal.ink);
    let small = theme::text(11.5);
    let each = width / paths.len() as f32 - 14.0;
    let line: Vec<String> = paths.iter().map(|x| widgets::fit_path(ui, &x.display().to_string(), &small, each)).collect();
    write(25.0, &line.join("  ·  "), &small, pal.soft);
    if x.on_hover_text("Take it off the list").clicked() {
        return Some(Choice::Forget(Some(n)));
    }
    resp.on_hover_text(places(paths, "\n")).clicked().then(|| Choice::Again(paths.to_vec()))
}

impl App {
    pub(super) fn start_page(&mut self, ui: &mut Ui) -> Option<Cmd> {
        let mut choice = None;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let room = ui.available_rect_before_wrap();
            let width = (room.width() - 48.0).clamp(160.0, WIDTH);
            let page = Rect::from_min_size(pos2(room.center().x - width / 2.0, room.top() + 44.0), vec2(width, room.height()));
            ui.scope_builder(UiBuilder::new().max_rect(page), |ui| {
                choice = self.start_cards(ui).or(self.start_recent(ui));
                ui.add_space(30.0);
            });
        });
        match choice? {
            Choice::Do(cmd) => return Some(cmd),
            Choice::Example(three) => self.example(three),
            Choice::Again(paths) => self.open(&paths),
            Choice::Forget(which) => {
                let gone = which.map(|n| self.st.recent[n].clone());
                self.kept.refresh_lists(&mut self.st);
                self.st.recent.retain(|r| gone.as_ref().is_some_and(|g| r != g));
            }
        }
        None
    }

    /// What can be compared, and an example for a start.
    fn start_cards(&self, ui: &mut Ui) -> Option<Choice> {
        let pal = theme::of(ui);
        let mut choice = None;
        ui.label(RichText::new("What do you want to compare?").font(theme::bold(25.0)));
        let hint = if crate::outside::can_drop() {
            "You can also drop two files or two folders anywhere in this window."
        } else {
            "You can also copy two files or folders in your file manager and paste them here."
        };
        ui.label(RichText::new(hint).size(13.5).color(pal.soft));
        ui.add_space(20.0);
        let c = &self.st.colors;
        let cards = [
            (("Files", "See what changed between two files, and copy changes across."), c.modified, Cmd::NewFiles),
            (("Folders", "Find changed, new and missing files, and bring folders in line."), c.inserted, Cmd::NewFolders),
            (("Three files", "Join two edited versions of the same original file."), c.missing, Cmd::NewThree),
        ];
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            let width = ((ui.available_width() - 28.0) / 3.0).max(160.0);
            for (words, color, cmd) in cards {
                if card(ui, width, words, theme::calm(color, ui.visuals().dark_mode), cmd) {
                    choice = Some(Choice::Do(cmd));
                }
            }
        });
        ui.add_space(16.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.label(RichText::new("New here? Look at an example with").color(pal.soft));
            if widgets::link(ui, "two files").clicked() {
                choice = Some(Choice::Example(false));
            }
            ui.label(RichText::new("or with").color(pal.soft));
            if widgets::link(ui, "three files").clicked() {
                choice = Some(Choice::Example(true));
            }
        });
        choice
    }

    /// What was compared last.
    fn start_recent(&self, ui: &mut Ui) -> Option<Choice> {
        if self.st.recent.is_empty() {
            return None;
        }
        let mut choice = None;
        ui.add_space(26.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Recent").font(theme::bold(15.0)));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if widgets::link(ui, "Clear the list").clicked() {
                    choice = Some(Choice::Forget(None));
                }
            });
        });
        ui.add_space(2.0);
        ui.spacing_mut().item_spacing.y = 1.0;
        for (n, paths) in self.st.recent.iter().enumerate() {
            choice = past(ui, n, paths, self.st.past_folders[0].contains(&paths[0])).or(choice);
        }
        choice
    }
}
