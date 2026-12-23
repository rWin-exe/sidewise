//! The start page: what to compare, and what was compared last.
use super::*;
use eframe::egui::{CursorIcon, Painter};

/// The names of what was compared, as "a.txt – b.txt".
pub(super) fn names(paths: &[PathBuf]) -> String {
    let name = |p: &PathBuf| p.file_name().map_or(p.display().to_string(), |n| n.to_string_lossy().into_owned());
    let mut all: Vec<String> = paths.iter().map(name).collect();
    all.dedup();
    all.join(" – ")
}

pub(super) fn places(paths: &[PathBuf], between: &str) -> String {
    paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(between)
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
        p.rect(Rect::from_min_size(at, vec2(43.0, 60.0)), 4.0, pal.window, Stroke::new(1.0_f32, ink));
        for l in 0..5 {
            let hit = l == 2 || (sheets == 3 && l == 3 && k > 0);
            let w = [30.0, 22.0, 32.0, 26.0, 18.0][l];
            p.rect_filled(Rect::from_min_size(at + vec2(6.0, 8.0 + l as f32 * 10.0), vec2(w, 5.0)), 1.5, if hit { color } else { ink });
        }
    }
}

impl App {
    pub(super) fn start_page(&mut self, ui: &mut Ui) -> Option<Cmd> {
        let pal = theme::of(ui);
        let (mut out, mut example, mut open, mut forget) = (None, None, None, None);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let side = ((ui.available_width() - 860.0) / 2.0).max(24.0);
            Frame::none().inner_margin(Margin::symmetric(side, 44.0)).show(ui, |ui| {
                ui.label(RichText::new("What do you want to compare?").font(theme::bold(25.0)));
                let hint = if widgets::can_drop() {
                    "You can also drop two files or two folders anywhere in this window."
                } else {
                    "You can also copy two files or folders in your file manager and paste them here."
                };
                ui.label(RichText::new(hint).size(13.5).color(pal.soft));
                ui.add_space(20.0);
                let c = &self.st.colors;
                let cards = [
                    ("Files", "See what changed between two files, and copy changes across.", c.modified, Cmd::NewFiles),
                    ("Folders", "Find changed, new and missing files, and bring folders in line.", c.inserted, Cmd::NewFolders),
                    ("Three files", "Join two edited versions of the same original file.", c.missing, Cmd::NewThree),
                ];
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 14.0;
                    let w = ((ui.available_width() - 28.0) / 3.0).max(160.0);
                    for (title, text, color, cmd) in cards {
                        let (r, resp) = ui.allocate_exact_size(vec2(w, 182.0), Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, title));
                        spots::note(format_args!("card {title}"), r);
                        let hot = resp.hovered() || resp.has_focus();
                        let p = ui.painter();
                        p.rect(r, 10.0, pal.paper, Stroke::new(if hot { 1.5_f32 } else { 1.0 }, if hot { pal.accent } else { pal.line }));
                        picture(p, r, cmd, theme::solid(color), pal);
                        p.text(r.left_top() + vec2(18.0, 96.0), Align2::LEFT_TOP, title, theme::bold(16.0), pal.ink);
                        let words = p.layout(text.into(), theme::text(13.0), pal.soft, w - 34.0);
                        p.galley(r.left_top() + vec2(18.0, 122.0), words, pal.soft);
                        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            out = Some(cmd);
                        }
                    }
                });
                ui.add_space(16.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(RichText::new("New here? Look at an example with").color(pal.soft));
                    if widgets::link(ui, "two files").clicked() {
                        example = Some(false);
                    }
                    ui.label(RichText::new("or with").color(pal.soft));
                    if widgets::link(ui, "three files").clicked() {
                        example = Some(true);
                    }
                });
                if self.st.recent.is_empty() {
                    return;
                }
                ui.add_space(26.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Recent").font(theme::bold(15.0)));
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if widgets::link(ui, "Clear the list").clicked() {
                            forget = Some(None);
                        }
                    });
                });
                ui.add_space(2.0);
                ui.spacing_mut().item_spacing.y = 1.0;
                for (n, paths) in self.st.recent.iter().enumerate() {
                    let folders = self.st.past_folders[0].contains(&paths[0]);
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
                    let resp = ui.interact(r, Id::new(("recent", n)), Sense::click());
                    let cross = Rect::from_center_size(pos2(r.right() - 20.0, r.center().y), vec2(24.0, 24.0));
                    let x = ui.interact(cross, Id::new(("forget", n)), Sense::click());
                    spots::note(format_args!("recent {n}"), r);
                    let p = ui.painter();
                    if resp.hovered() || x.hovered() || resp.has_focus() {
                        p.rect_filled(r, 8.0, pal.hover);
                        icons::draw(p, cross.shrink(5.0), Icon::Close, if x.hovered() { pal.ink } else { pal.soft });
                    }
                    let icon = if folders { Icon::Folders } else if paths.len() == 3 { Icon::Three } else { Icon::Files };
                    icons::draw(p, Rect::from_center_size(pos2(r.left() + 22.0, r.center().y), vec2(20.0, 20.0)), icon, pal.accent);
                    let width = r.width() - 88.0;
                    let big = theme::text(13.5);
                    p.text(pos2(r.left() + 46.0, r.top() + 5.0), Align2::LEFT_TOP, widgets::fit_path(ui, &names(paths), &big, width), big, pal.ink);
                    let small = theme::text(11.5);
                    let each = width / paths.len() as f32 - 14.0;
                    let line = paths.iter().map(|x| widgets::fit_path(ui, &x.display().to_string(), &small, each)).collect::<Vec<_>>().join("  ·  ");
                    p.text(pos2(r.left() + 46.0, r.top() + 25.0), Align2::LEFT_TOP, line, small, pal.soft);
                    if resp.on_hover_text(places(paths, "\n")).clicked() {
                        open = Some(paths.clone());
                    }
                    if x.on_hover_text("Take it off the list").clicked() {
                        forget = Some(Some(n));
                    }
                }
            });
        });
        if let Some(three) = example {
            self.example(three);
        }
        if let Some(paths) = open {
            self.open(&paths);
        }
        if let Some(which) = forget {
            let gone = which.map(|n| self.st.recent[n].clone());
            self.kept.refresh_lists(&mut self.st);
            self.st.recent.retain(|r| gone.as_ref().is_some_and(|g| r != g));
        }
        out
    }
}
