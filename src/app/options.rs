//! The options, on a copy until the person agrees.
use super::*;
use crate::settings::{Colors, FolderRules, Look};
use crate::text::diff::{Detail, Rules};
use eframe::egui::{DragValue, Slider};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    General,
    Text,
    Compare,
    Colors,
    Folders,
    Filters,
}

const PAGES: [(Page, Icon, &str); 6] = [
    (Page::General, Icon::Gear, "General"),
    (Page::Text, Icon::File, "Text"),
    (Page::Compare, Icon::NotEqual, "Comparing"),
    (Page::Colors, Icon::Pencil, "Colors"),
    (Page::Folders, Icon::Folders, "Folders"),
    (Page::Filters, Icon::Filter, "Filters"),
];

pub(super) struct Pages {
    st: Settings,
    page: Page,
}

impl Pages {
    pub fn new(st: &Settings) -> Pages {
        Pages { st: st.clone(), page: Page::General }
    }

    pub fn filters(st: &Settings) -> Pages {
        Pages { st: st.clone(), page: Page::Filters }
    }
}

/// Files and folders that other programs create again at any time.
const USUAL_FILES: &str = "*.exe; *.dll; *.pdb; *.obj; *.o; *.class; *.pyc; *.tmp; *~";
const USUAL_FOLDERS: &str = ".git; .svn; .hg; .vs; bin; obj; node_modules; target; __pycache__";

fn detail(ui: &mut Ui, d: &mut Detail) {
    for (v, t) in [(Detail::Line, "Whole lines"), (Detail::Word, "Changed words"), (Detail::Symbol, "Changed letters")] {
        widgets::choice(ui, d, v, t);
    }
}

fn ignore(ui: &mut Ui, r: &mut Rules) {
    widgets::option(ui, &mut r.ignore_spaces, "Ignore spaces", "Also tabs, and spaces at the end of a line.");
    widgets::option(ui, &mut r.ignore_breaks, "Ignore line breaks", "The same words may be spread over other lines.");
    widgets::option(ui, &mut r.ignore_case, "Ignore upper and lower case", "");
    widgets::option(ui, &mut r.ignore_comments, "Ignore comments", "In the languages this program knows.");
}

fn general(ui: &mut Ui, s: &mut Settings) {
    widgets::heading(ui, "Look");
    for (l, t) in [(Look::System, "Like the desktop"), (Look::Light, "Light"), (Look::Dark, "Dark")] {
        widgets::choice(ui, &mut s.look, l, t);
    }
    widgets::heading(ui, "Files");
    widgets::option(
        ui,
        &mut s.watch,
        "Read files again when another program changes them",
        "Only while you have no unsaved changes there. Otherwise you are asked.",
    );
    widgets::option(ui, &mut s.keep_old, "Keep the old version when saving", "As a second file with .bak at the end of its name.");
    widgets::option(
        ui,
        &mut s.trash_replaced,
        "Put files that get replaced into the trash",
        "When folders are copied, so that you can bring them back.",
    );
    widgets::heading(ui, "Keys");
    widgets::option(ui, &mut s.tab_moves, "The Tab key goes to the next side", "Instead of writing a tab into the text.");
}

fn slider<N: egui::emath::Numeric>(ui: &mut Ui, v: &mut N, range: std::ops::RangeInclusive<N>, name: &str) {
    let pal = theme::of(ui);
    ui.scope(|ui| {
        let look = ui.visuals_mut();
        look.selection.bg_fill = pal.accent;
        for w in [&mut look.widgets.hovered, &mut look.widgets.active, &mut look.widgets.inactive] {
            w.fg_stroke = Stroke::new(2.0_f32, pal.accent);
        }
        ui.add(Slider::new(v, range).show_value(false)).accessible_name(name);
    });
}

fn text(ui: &mut Ui, s: &mut Settings) {
    widgets::heading(ui, "Size");
    egui::Grid::new("sizes").num_columns(3).spacing([20.0, 8.0]).show(ui, |ui| {
        ui.label("Text size");
        slider(ui, &mut s.font_size, 8.0..=32.0, "Text size");
        s.font_size = s.font_size.round();
        ui.add(DragValue::new(&mut s.font_size).range(8.0..=32.0).max_decimals(0)).accessible_name("Text size");
        ui.end_row();
        ui.label("Width of a tab");
        slider(ui, &mut s.tab_size, 1..=16, "Width of a tab");
        ui.add(DragValue::new(&mut s.tab_size).range(1..=16).suffix(" letters")).accessible_name("Width of a tab");
        ui.end_row();
    });
    widgets::heading(ui, "Reading");
    widgets::option(ui, &mut s.sync_scroll, "Scroll all sides together", "");
    widgets::option(ui, &mut s.wrap, "Wrap long lines", "");
    widgets::option(ui, &mut s.show_spaces, "Show spaces and tabs", "");
    widgets::option(
        ui,
        &mut s.collapse_on_open,
        "Fold equal lines when a comparison opens",
        "Only the changes and a few lines around them stay visible.",
    );
}

fn compare(ui: &mut Ui, s: &mut Settings) {
    widgets::heading(ui, "Leave out");
    ignore(ui, &mut s.rules);
    widgets::heading(ui, "Inside a change");
    widgets::option(ui, &mut s.rules.similar_lines, "Pair similar lines", "Puts lines next to each other that were only edited.");
    ui.add_space(4.0);
    ui.label("Mark");
    detail(ui, &mut s.rules.detail);
}

fn colors(ui: &mut Ui, s: &mut Settings) {
    widgets::heading(ui, "Differences");
    let c = &mut s.colors;
    egui::Grid::new("colors").num_columns(5).spacing([18.0, 10.0]).show(ui, |ui| {
        for (name, v) in [("Changed", &mut c.modified), ("New", &mut c.inserted), ("Missing", &mut c.missing), ("Moved", &mut c.moved)] {
            ui.label(name);
            let mut rgb = [v[0], v[1], v[2]];
            ui.color_edit_button_srgb(&mut rgb).accessible_name(format!("Color for “{name}”"));
            slider(ui, &mut v[3], 20..=200, &format!("Strength of “{name}”"));
            ui.label("strength");
            *v = [rgb[0], rgb[1], rgb[2], v[3]];
            // How it looks behind text, on light and on dark paper.
            let (r, _) = ui.allocate_exact_size(vec2(150.0, 24.0), Sense::hover());
            for (n, dark) in [false, true].into_iter().enumerate() {
                let pal = theme::palette(dark);
                let half = Rect::from_min_size(r.min + vec2(75.0 * n as f32, 0.0), vec2(75.0, 24.0));
                ui.painter().rect_filled(half, 0.0, pal.paper);
                ui.painter().rect_filled(half, 0.0, theme::tint(*v));
                ui.painter().text(half.center(), Align2::CENTER_CENTER, "sample", egui::FontId::monospace(12.0), pal.ink);
            }
            ui.end_row();
        }
    });
}

fn folders(ui: &mut Ui, s: &mut Settings) {
    let f = &mut s.folders;
    widgets::heading(ui, "When files count as equal");
    widgets::option(ui, &mut f.always_read, "Compare contents even if size and date agree", "Safer, but slower with many files.");
    ui.add_space(2.0);
    widgets::choice(ui, &mut f.as_text, false, "Byte by byte");
    widgets::choice(ui, &mut f.as_text, true, "As text, leaving out what is ticked here:");
    ui.add_enabled_ui(f.as_text, |ui| {
        ui.indent("rules", |ui| {
            widgets::check(ui, &mut f.text.ignore_spaces, "Spaces");
            widgets::check(ui, &mut f.text.ignore_breaks, "Line breaks");
            widgets::check(ui, &mut f.text.ignore_case, "Upper and lower case");
            widgets::check(ui, &mut f.text.ignore_comments, "Comments");
        });
    });
    widgets::heading(ui, "List");
    widgets::option(ui, &mut s.expand_changed, "Open folders with changes after comparing", "");
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        let mut some = s.expand_levels > 0;
        if widgets::check(ui, &mut some, "Open only the first").changed() {
            s.expand_levels = if some { 2 } else { 0 };
        }
        ui.add_enabled(some, DragValue::new(&mut s.expand_levels).range(some as u32..=20));
        ui.label("levels");
    });
    widgets::check(ui, &mut s.color_folders, "Color folders that have changes in them");
    widgets::check(ui, &mut s.hide_same, "Hide equal files");
    widgets::check(ui, &mut s.hide_empty, "Hide empty folders");
    widgets::check(ui, &mut s.show_size, "Show sizes");
    widgets::check(ui, &mut s.show_date, "Show dates");
}

fn filters(ui: &mut Ui, f: &mut FolderRules) {
    let soft = theme::of(ui).soft;
    ui.add_space(8.0);
    ui.label(
        RichText::new("Separate several patterns with a semicolon. The star stands for any letters, for example *.cs; *.xml")
            .size(12.0)
            .color(soft),
    );
    let mut usual = false;
    for (on, text, name, hint) in [
        (&mut f.use_include, &mut f.include, "Only these files", "*.*"),
        (&mut f.use_exclude, &mut f.exclude, "Leave out these files", "*.tmp; *.exe"),
        (&mut f.use_exclude_folders, &mut f.exclude_folders, "Leave out these folders", "bin; obj"),
    ] {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            widgets::check(ui, on, name);
            if name != "Only these files" && text.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    usual |= widgets::link(ui, "Fill in the usual ones").clicked()
                });
            }
        });
        ui.add_enabled_ui(*on, |ui| {
            widgets::field(ui, TextEdit::singleline(text).hint_text(hint).desired_width(f32::INFINITY), &format!("{name}:"));
        });
    }
    if usual {
        for (text, all) in [(&mut f.exclude, USUAL_FILES), (&mut f.exclude_folders, USUAL_FOLDERS)] {
            if text.is_empty() {
                *text = all.into();
            }
        }
    }
    widgets::heading(ui, "Also");
    widgets::option(ui, &mut f.hidden_files, "Include hidden files", "");
    if cfg!(windows) {
        widgets::option(ui, &mut f.system_files, "Include system files", "");
    }
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        widgets::check(ui, &mut f.skip_big, "Leave out files larger than");
        let mut mb = f.big_bytes as f64 / 1_048_576.0;
        if ui.add_enabled(f.skip_big, DragValue::new(&mut mb).range(0.1..=100_000.0).speed(0.5).suffix(" MB")).changed() {
            f.big_bytes = (mb * 1_048_576.0) as u64;
        }
    });
}

/// Puts one page back to how it was at first.
fn standard(s: &mut Settings, page: Page) {
    let d = Settings::default();
    match page {
        Page::General => {
            (s.look, s.watch, s.keep_old, s.trash_replaced, s.tab_moves) = (d.look, d.watch, d.keep_old, d.trash_replaced, d.tab_moves)
        }
        Page::Text => {
            (s.font_size, s.tab_size, s.sync_scroll) = (d.font_size, d.tab_size, d.sync_scroll);
            (s.wrap, s.show_spaces, s.collapse_on_open) = (d.wrap, d.show_spaces, d.collapse_on_open);
        }
        Page::Compare => s.rules = d.rules,
        Page::Colors => s.colors = Colors::default(),
        Page::Folders => {
            (s.folders.always_read, s.folders.as_text, s.folders.text) = (d.folders.always_read, d.folders.as_text, d.folders.text);
            (s.expand_changed, s.expand_levels, s.color_folders) = (d.expand_changed, d.expand_levels, d.color_folders);
            (s.hide_same, s.hide_empty, s.show_size, s.show_date) = (d.hide_same, d.hide_empty, d.show_size, d.show_date);
        }
        Page::Filters => {
            let (read, as_text, text) = (s.folders.always_read, s.folders.as_text, s.folders.text.clone());
            s.folders = FolderRules { always_read: read, as_text, text, ..d.folders };
        }
    }
}

impl App {
    pub(super) fn options_dialog(&mut self, ctx: &Context) {
        let Some(mut o) = self.options.take() else { return };
        let answer = widgets::dialog(ctx, "Options", 660.0, |ui| {
            let pal = theme::of(ui);
            let height = (ctx.content_rect().height() - 210.0).clamp(200.0, 520.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(150.0);
                    ui.set_min_height(height);
                    ui.spacing_mut().item_spacing.y = 3.0;
                    for (page, icon, name) in PAGES {
                        let on = o.page == page;
                        let (r, resp) = ui.allocate_exact_size(vec2(146.0, 30.0), Sense::click());
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Tab, true, on, name));
                        spots::note(format_args!("page {name}"), r);
                        let ink = if on { pal.accent } else { pal.ink };
                        if on || resp.hovered() {
                            ui.painter().rect_filled(r, 6.0, if on { pal.accent_soft } else { pal.hover });
                        }
                        if resp.has_focus() {
                            widgets::ring(ui, r, 6);
                        }
                        icons::draw(ui.painter(), Rect::from_center_size(pos2(r.left() + 18.0, r.center().y), vec2(16.0, 16.0)), icon, ink);
                        ui.painter().text(pos2(r.left() + 34.0, r.center().y), Align2::LEFT_CENTER, name, theme::text(13.0), ink);
                        if resp.clicked() {
                            o.page = page;
                        }
                    }
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ScrollArea::vertical().id_salt(o.page as usize).max_height(height).min_scrolled_height(height).auto_shrink(false).show(
                        ui,
                        |ui| {
                            let s = &mut o.st;
                            match o.page {
                                Page::General => general(ui, s),
                                Page::Text => text(ui, s),
                                Page::Compare => compare(ui, s),
                                Page::Colors => colors(ui, s),
                                Page::Folders => folders(ui, s),
                                Page::Filters => filters(ui, &mut s.folders),
                            }
                            ui.add_space(12.0);
                            if widgets::link(ui, "Standard values for this page").clicked() {
                                standard(s, o.page);
                            }
                        },
                    );
                });
            });
            widgets::answers(ui, &["Cancel", "OK"])
        });
        match answer {
            None => self.options = Some(o),
            Some(1) => {
                // What was compared meanwhile stays, everything else is new.
                let (was, new) = (std::mem::take(&mut self.st), &mut o.st);
                (new.recent, new.past_files, new.past_folders) = (was.recent, was.past_files, was.past_folders);
                self.st = o.st;
            }
            Some(_) => {}
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_goes_back_to_its_standard_values() {
        let mut s = Settings::default();
        (s.wrap, s.keep_old) = (true, true);
        s.folders.exclude = "*.x".into();
        s.folders.as_text = false;
        standard(&mut s, Page::Filters);
        assert!(s.folders.exclude.is_empty() && !s.folders.as_text && s.wrap && s.keep_old);
        for (p, ..) in PAGES {
            standard(&mut s, p);
        }
        assert!(s == Settings::default());
    }
}
