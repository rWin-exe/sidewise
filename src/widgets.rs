//! Buttons, dialogs and notices shared by the whole program.
use crate::command::{Cmd, keys_of};
use crate::field;
use crate::icons::{self, Icon};
use crate::paths;
use crate::text::order;
use crate::theme;
use eframe::egui::containers::menu::{MenuButton, MenuConfig};
use eframe::egui::{
    self, Align2, Atom, Atoms, Button, Color32, Context, CornerRadius, Frame, Id, Key, Margin, Modal, Modifiers, Popup, PopupCloseBehavior,
    Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, TextEdit, TextWrapMode, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use std::path::PathBuf;

/// Remembers where named things are drawn, so that the robot can click on them.
#[cfg(any(test, debug_assertions))]
pub mod spots {
    use eframe::egui::Rect;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    thread_local! {
        static SPOTS: RefCell<HashMap<String, (Rect, u64)>> = RefCell::default();
        static FRAME: Cell<u64> = const { Cell::new(0) };
    }

    /// Another frame begins. What isn't drawn in it is no longer there.
    pub fn tick() {
        FRAME.set(FRAME.get() + 1);
    }
    pub fn note(name: impl std::fmt::Display, r: Rect) {
        SPOTS.with(|s| s.borrow_mut().insert(name.to_string(), (r, FRAME.get())));
    }
    /// Where something was in the frame before.
    pub fn find(name: &str) -> Option<Rect> {
        SPOTS.with(|s| s.borrow().get(name).filter(|x| x.1 + 1 >= FRAME.get()).map(|x| x.0))
    }
}

#[cfg(not(any(test, debug_assertions)))]
pub mod spots {
    pub fn note(_: impl std::fmt::Display, _: eframe::egui::Rect) {}
}

#[derive(Clone, Copy)]
pub struct Tool<'a> {
    pub icon: Icon,
    pub label: &'a str,
    pub tip: &'a str,
    pub enabled: bool,
    pub on: bool,
}

/// A part of the window that can't be used while `off`. Its colors stay as they
/// are, because the dialog in front darkens everything behind it.
pub fn part<R>(ui: &mut Ui, off: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    let how = if off { UiBuilder::new().disabled() } else { UiBuilder::new() };
    ui.scope_builder(how, add).inner
}

/// A flat button with an icon, for the toolbar and the headings.
pub fn tool(ui: &mut Ui, t: Tool) -> Response {
    let p = theme::of(ui);
    let ink = if !t.enabled {
        theme::between(p.soft, p.window, 0.55)
    } else if t.on {
        p.accent
    } else {
        p.ink
    };
    let words = (!t.label.is_empty()).then(|| ui.painter().layout_no_wrap(t.label.into(), theme::text(13.0), ink));
    let width = words.as_ref().map_or(28.0, |g| 34.0 + g.size().x);
    let (r, resp) = ui.allocate_exact_size(vec2(width, 28.0), if t.enabled { Sense::click() } else { Sense::hover() });
    resp.widget_info(|| WidgetInfo::selected(Role::Button, t.enabled, t.on, if t.label.is_empty() { t.tip } else { t.label }));
    if ui.is_rect_visible(r) {
        let fill = if t.on || (t.enabled && resp.is_pointer_button_down_on()) {
            p.accent_soft
        } else if t.enabled && resp.hovered() {
            p.hover
        } else {
            Color32::TRANSPARENT
        };
        let edge = if resp.has_focus() { Stroke::new(1.5_f32, p.accent) } else { Stroke::NONE };
        ui.painter().rect(r, 6.0, fill, edge, StrokeKind::Inside);
        let left = if words.is_some() { r.left() + 6.0 } else { r.center().x - 9.0 };
        icons::draw(ui.painter(), Rect::from_min_size(pos2(left, r.center().y - 9.0), vec2(18.0, 18.0)), t.icon, ink);
        if let Some(g) = words {
            let at = pos2(r.left() + 27.0, r.center().y - g.size().y / 2.0);
            ui.painter().galley(at, g, ink);
        }
    }
    spots::note(if t.label.is_empty() { t.tip } else { t.label }, r);
    if t.tip.is_empty() { resp } else { resp.on_hover_text(t.tip) }
}

/// Draws the accent color around what has the keyboard.
pub fn ring(ui: &Ui, r: Rect, round: u8) {
    ui.painter().rect_stroke(r, round, Stroke::new(1.5_f32, theme::of(ui).accent), StrokeKind::Inside);
}

pub fn link(ui: &mut Ui, t: &str) -> Response {
    let r = ui.add(egui::Link::new(RichText::new(t).color(theme::of(ui).accent)));
    spots::note(t, r.rect);
    r
}

/// The button for the most likely answer.
fn main_button(ui: &mut Ui, t: &str, size: Vec2) -> Response {
    let p = theme::of(ui);
    let b = Button::new(RichText::new(t).color(p.on_accent)).fill(p.accent).stroke(Stroke::NONE);
    let r = ui.add(b.min_size(size));
    if r.has_focus() {
        ring(ui, r.rect.expand(3.0), 9);
    }
    spots::note(t, r.rect);
    r
}

/// Shows a field to type into. The name is for those who can't see what it is for.
pub fn field(ui: &mut Ui, text: &mut String, name: &str, with: impl FnOnce(TextEdit) -> TextEdit) -> Response {
    named(ui, text, name, false, with)
}

/// The same for a path.
pub fn field_for_path(ui: &mut Ui, text: &mut String, name: &str, with: impl FnOnce(TextEdit) -> TextEdit) -> Response {
    named(ui, text, name, true, with)
}

fn named(ui: &mut Ui, text: &mut String, name: &str, path: bool, with: impl FnOnce(TextEdit) -> TextEdit) -> Response {
    let r = field::show(ui, text, path, with).accessible_name(name);
    if r.has_focus() {
        ring(ui, r.rect, 6);
    }
    spots::note(name, r.rect);
    r
}

/// What stands in front of a name and tells whether it counts.
#[derive(Clone, Copy)]
pub enum Sign {
    /// Only keeps the place free, below others that have a sign.
    Empty,
    /// One of several ways.
    Ring(bool),
    /// Something that is on or off.
    Tick(bool),
}

/// Width of a sign, and of the space behind it.
const SIGN: f32 = 16.0;
const BEHIND: f32 = 8.0;

impl Sign {
    fn draw(self, ui: &Ui, r: Rect, hot: bool) {
        let p = theme::of(ui);
        let (on, round) = match self {
            Sign::Empty => return,
            Sign::Ring(on) => (on, 8),
            Sign::Tick(on) => (on, 4),
        };
        let (fill, edge) = match (on, hot) {
            (true, _) => (p.accent, p.accent),
            (_, true) => (p.accent_soft, p.accent),
            _ => (p.paper, p.edge),
        };
        ui.painter().rect(r, round, fill, Stroke::new(1.2_f32, edge), StrokeKind::Inside);
        match self {
            Sign::Tick(true) => icons::draw(ui.painter(), r.shrink(1.0), Icon::Tick, p.on_accent),
            Sign::Ring(true) => _ = ui.painter().circle_filled(r.center(), 3.0, p.on_accent),
            _ => {}
        }
    }

    /// Tells a screen reader what this is and whether it is on.
    fn tell(self, ui: &Ui, r: &Response, name: &str) {
        let (role, on) = match self {
            Sign::Empty => return,
            Sign::Ring(on) => (Role::RadioButton, on),
            Sign::Tick(on) => (Role::CheckBox, on),
        };
        r.widget_info(|| WidgetInfo::selected(role, ui.is_enabled() && r.enabled(), on, name));
    }
}

/// A sign with a name next to it.
fn signed(ui: &mut Ui, sign: Sign, name: &str) -> Response {
    let ink = theme::of(ui).ink;
    let room = (ui.available_width() - SIGN - BEHIND).max(60.0);
    let words = ui.painter().layout(name.into(), theme::text(13.0), ink, room);
    let size = vec2(SIGN + BEHIND + words.size().x, words.size().y.max(ui.spacing().interact_size.y));
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    sign.tell(ui, &resp, name);
    if ui.is_rect_visible(r) {
        let at = Rect::from_center_size(pos2(r.left() + SIGN / 2.0, r.center().y), Vec2::splat(SIGN));
        sign.draw(ui, at, resp.hovered());
        if resp.has_focus() {
            ring(ui, at.expand(3.0), if matches!(sign, Sign::Ring(_)) { 11 } else { 6 });
        }
        let y = r.center().y - words.size().y / 2.0;
        ui.painter().galley(pos2(r.left() + SIGN + BEHIND, y), words, ink);
    }
    spots::note(name, r);
    resp
}

/// A box to tick.
pub fn check(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let mut r = signed(ui, Sign::Tick(*on), name);
    if r.clicked() {
        *on = !*on;
        r.mark_changed();
    }
    r
}

/// One of several choices.
pub fn choice<T: PartialEq>(ui: &mut Ui, now: &mut T, this: T, name: &str) -> Response {
    let r = signed(ui, Sign::Ring(*now == this), name);
    if r.clicked() {
        *now = this;
    }
    r
}

/// A setting with an explanation under its name.
pub fn option(ui: &mut Ui, on: &mut bool, name: &str, more: &str) {
    check(ui, on, name);
    if !more.is_empty() {
        ui.add_space(-3.0);
        ui.horizontal(|ui| {
            ui.add_space(SIGN + BEHIND);
            ui.add(egui::Label::new(RichText::new(more).size(12.0).color(theme::of(ui).soft)).wrap());
        });
    }
}

/// A button that opens a menu below itself.
pub fn menu<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> Response {
    // Each entry knows whether it closes the menu.
    let stays = MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside);
    MenuButton::new(title).config(stays).ui(ui, add).0
}

/// An entry of a menu, with the keys that do the same.
pub fn entry(ui: &mut Ui, sign: Option<Sign>, enabled: bool, name: &str, keys: &str) -> Response {
    let mut parts = match name.chars().any(order::runs_back) {
        true => Atoms::new(field::name_job(name, &egui::TextStyle::Button.resolve(ui.style()), Color32::PLACEHOLDER)),
        false => Atoms::new(name),
    };
    if let Some(sign) = sign {
        parts.push_left(Atom::paint(Vec2::splat(SIGN), move |ui, a| sign.draw(ui, a.rect, false)));
    }
    let mut b = Button::new(parts).wrap_mode(TextWrapMode::Extend);
    if !keys.is_empty() {
        b = b.shortcut_text(keys);
    }
    let r = ui.add_enabled(enabled, b);
    if let Some(sign) = sign {
        sign.tell(ui, &r, name);
    }
    spots::note(name, r.rect);
    r
}

/// An entry for a command. True when it was chosen.
pub fn item(ui: &mut Ui, sign: Option<Sign>, enabled: bool, text: &str, cmd: Cmd) -> bool {
    let chosen = entry(ui, sign, enabled, text, &keys_of(ui.ctx(), cmd).unwrap_or_default()).clicked();
    // Several boxes can be ticked one after the other.
    if chosen && !matches!(sign, Some(Sign::Tick(_))) {
        ui.close();
    }
    chosen
}

/// An entry that switches a setting. The menu stays open for the next one.
pub fn flag(ui: &mut Ui, on: &mut bool, name: &str) {
    *on ^= entry(ui, Some(Sign::Tick(*on)), true, name, "").clicked();
}

/// An entry for one of several choices. True when it was chosen.
pub fn pick(ui: &mut Ui, on: bool, name: &str) -> bool {
    let chosen = entry(ui, Some(Sign::Ring(on)), true, name, "").clicked();
    if chosen {
        ui.close();
    }
    chosen
}

/// Lets a screen reader say a text whenever it changes.
pub fn announce(text: &Response) {
    text.ctx.accesskit_node_builder(text.id, |n| n.set_live(egui::accesskit::Live::Polite));
}

/// Whether a menu or a list is open. It gets Escape first.
pub fn menu_open(ctx: &Context) -> bool {
    Popup::is_any_open(ctx)
}

/// A thin line between groups of buttons.
pub fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 28.0), Sense::hover());
    ui.painter().vline(r.center().x, r.shrink2(vec2(0.0, 5.0)).y_range(), Stroke::new(1.0_f32, theme::of(ui).line));
}

/// The strip above a comparison that tells something about it. Returns the
/// number of the clicked button; the one behind the last is the closing cross.
/// Some notices stay until something was decided: they have no cross, and their
/// last button is the way on.
pub fn notice(ui: &mut Ui, warn: bool, stays: bool, text: &str, buttons: &[&str]) -> Option<usize> {
    let p = theme::of(ui);
    let wide = |t: &str| ui.painter().layout_no_wrap(t.into(), theme::text(13.0), p.ink).size().x;
    let links: f32 = buttons.iter().map(|b| wide(b) + 14.0).sum();
    // Without enough room the buttons go below the text.
    let one_row = wide(text) + links + 90.0 <= ui.available_width();
    let mut out = None;
    let mut button = |ui: &mut Ui, n: usize| {
        let main = stays && n + 1 == buttons.len();
        let r = if main { main_button(ui, buttons[n], vec2(0.0, 24.0)) } else { link(ui, buttons[n]) };
        if r.clicked() {
            out = Some(n);
        }
        ui.add_space(6.0);
    };
    let mut hide = false;
    Frame::NONE.fill(if warn { p.warn_soft } else { p.accent_soft }).inner_margin(Margin::symmetric(10, 3)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(17.0, 28.0), Sense::hover());
            let r = Rect::from_center_size(r.center(), Vec2::splat(17.0));
            icons::draw(ui.painter(), r, if warn { Icon::Warn } else { Icon::Info }, if warn { p.warn } else { p.accent });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !stays {
                    hide = tool(ui, Tool { icon: Icon::Close, label: "", tip: "Hide this message", enabled: true, on: false }).clicked();
                }
                if one_row {
                    ui.spacing_mut().button_padding.y = 2.0;
                    (0..buttons.len()).rev().for_each(|n| button(ui, n));
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(text).wrap()));
            });
        });
        if !one_row && !buttons.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().button_padding.y = 2.0;
                ui.add_space(17.0);
                (0..buttons.len()).for_each(|n| button(ui, n));
            });
            ui.add_space(3.0);
        }
    });
    if hide { Some(buttons.len()) } else { out }
}

/// A dialog in the middle of the window; everything behind it is out of reach.
pub fn dialog<R>(ctx: &Context, title: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let style = ctx.global_style();
    let room = ctx.content_rect().width() - 60.0;
    Modal::new(Id::unique(("dialog", title)))
        .frame(Frame::window(&style).inner_margin(Margin::same(20)))
        .backdrop_color(Color32::from_black_alpha(if style.visuals.dark_mode { 110 } else { 50 }))
        .show(ctx, |ui| {
            ui.set_width(width.min(room).max(40.0));
            announce(&ui.label(RichText::new(title).font(theme::bold(16.0))));
            ctx.accesskit_node_builder(ui.unique_id(), |n| {
                n.set_role(Role::Dialog);
                n.set_label(title);
                n.set_modal();
            });
            ui.add_space(6.0);
            add(ui)
        })
        .inner
}

/// The buttons below a dialog, the most likely answer on the right. Enter
/// presses that one and Escape the first one.
pub fn answers(ui: &mut Ui, list: &[&str]) -> Option<usize> {
    let main = list.len() - 1;
    let mut out = None;
    ui.add_space(12.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let size = vec2(80.0, 28.0);
        for (n, t) in list.iter().enumerate().rev() {
            let r = if n == main { main_button(ui, t, size) } else { ui.add(Button::new(*t).min_size(size)) };
            spots::note(t, r.rect);
            if r.clicked() {
                out = Some(n);
            }
        }
    });
    let press = |k: Key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    // A button that has the keyboard takes Enter for itself.
    let typing = ui.memory(|m| m.focused()).is_none_or(|id| egui::TextEdit::load_state(ui.ctx(), id).is_some());
    if press(Key::Escape) {
        out = Some(0);
    } else if out.is_none() && typing && press(Key::Enter) {
        out = Some(main);
    }
    out
}

/// A heading inside a page of options.
pub fn heading(ui: &mut Ui, t: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(t).font(theme::bold(13.5)));
}

/// Puts the cursor into a field of a dialog while nothing else has it.
pub fn take_cursor(ui: &Ui, field: &Response) {
    if ui.memory(|m| m.focused()).is_none() {
        field.request_focus();
    }
}

/// Fits a path into a width by leaving out its middle.
pub fn fit_path(ui: &Ui, path: &str, font: &egui::FontId, width: f32) -> String {
    let wide = |s: &str| ui.fonts_mut(|f| s.chars().map(|c| f.glyph_width(font, c)).sum::<f32>());
    if wide(path) <= width {
        return path.to_string();
    }
    let all: Vec<char> = path.chars().collect();
    let (mut lo, mut hi) = (0, all.len());
    let cut = |n: usize| {
        let head = n / 3;
        let tail = n - head;
        all[..head].iter().chain(&['…']).chain(&all[all.len() - tail..]).collect::<String>()
    };
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if wide(&cut(mid)) <= width {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    cut(lo)
}

/// What somebody did in the field with a path.
pub enum Typed {
    Path(PathBuf),
    /// Went somewhere else. What the field says counts for nothing.
    Left,
}

/// A field that shows a path and takes another one with Enter. While nobody types,
/// the middle of a long path is left out, because its end matters most.
pub fn path_field(ui: &mut Ui, id: Id, text: &mut String, hint: &str, name: &str) -> (Response, Option<Typed>) {
    fn look<'e>(e: TextEdit<'e>, id: Id, hint: &str) -> TextEdit<'e> {
        e.id(id).hint_text(hint.to_string()).desired_width(f32::INFINITY).align(Align2::LEFT_CENTER)
    }
    if !ui.memory(|m| m.has_focus(id)) {
        let font = egui::TextStyle::Body.resolve(ui.style());
        let room = ui.available_width() - 2.0 * ui.spacing().button_padding.x - 2.0;
        let mut short = fit_path(ui, text, &font, room);
        let r = field_for_path(ui, &mut short, name, |e| look(e, id, hint));
        // Whoever hears the path instead of seeing it needs all of it.
        ui.ctx().accesskit_node_builder(r.id, |n| n.set_value(text.as_str()));
        if r.gained_focus() {
            ui.ctx().request_repaint();
        }
        // The cursor left the field between two frames.
        let left = r.lost_focus().then_some(Typed::Left);
        return (r, left);
    }
    let r = field_for_path(ui, text, name, |e| look(e, id, hint));
    let done = r.lost_focus().then(|| match ui.input(|i| i.key_pressed(Key::Enter)) && !text.trim().is_empty() {
        true => Typed::Path(paths::typed(text)),
        false => Typed::Left,
    });
    (r, done)
}

/// A small button next to a path that lists those used there before.
pub fn past_paths(ui: &mut Ui, list: &[PathBuf]) -> Option<PathBuf> {
    let b = tool(ui, Tool { icon: Icon::ChevronDown, label: "", tip: "Paths used before", enabled: !list.is_empty(), on: false });
    let mut out = None;
    Popup::menu(&b).width(460.0).show(|ui| {
        ui.set_width(460.0);
        ui.spacing_mut().item_spacing.y = 1.0;
        for p in list {
            let font = egui::TextStyle::Button.resolve(ui.style());
            let short = fit_path(ui, &p.display().to_string(), &font, 436.0);
            let r = entry(ui, None, true, &short, "");
            spots::note(format_args!("past {}", p.display()), r.rect);
            if r.clicked() {
                out = Some(p.clone());
            }
        }
    });
    out
}

/// Corners of a panel that touches the bar below it.
pub const TOP_ROUND: CornerRadius = CornerRadius { nw: 7, ne: 7, sw: 0, se: 0 };

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_shortened() {
        let ctx = Context::default();
        theme::begin(&ctx);
        crate::testing::draw(&ctx, egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let long = "/home/somebody/projects/a very long folder name/another one/file.txt";
                let s = fit_path(ui, long, &theme::text(13.0), 200.0);
                assert!(s.contains('…') && s.ends_with("file.txt") && s.starts_with("/home"));
                assert_eq!(fit_path(ui, "/a", &theme::text(13.0), 200.0), "/a");
            });
        });
    }
}
