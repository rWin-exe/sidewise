//! Buttons, dialogs and notices shared by the whole program.
use crate::command::{Cmd, keys_of};
use crate::icons::{self, Icon};
use crate::note::{self, Note};
use crate::paths;
use crate::theme;
use eframe::egui::{
    self, Align, Align2, Area, Button, Color32, Context, Frame, Id, Key, Margin, Modifiers, Order, PopupCloseBehavior, Rect, Response,
    RichText, Rounding, Sense, Stroke, TextEdit, TextWrapMode, Ui, UiBuilder, WidgetInfo, WidgetType, pos2, vec2,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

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
    resp.widget_info(|| WidgetInfo::selected(WidgetType::Button, t.enabled, t.on, if t.label.is_empty() { t.tip } else { t.label }));
    if ui.is_rect_visible(r) {
        let fill = if t.on || (t.enabled && resp.is_pointer_button_down_on()) {
            p.accent_soft
        } else if t.enabled && resp.hovered() {
            p.hover
        } else {
            Color32::TRANSPARENT
        };
        let edge = if resp.has_focus() { Stroke::new(1.5_f32, p.accent) } else { Stroke::NONE };
        ui.painter().rect(r, 6.0, fill, edge);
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

pub fn link(ui: &mut Ui, t: &str) -> Response {
    let r = ui.add(egui::Link::new(RichText::new(t).color(theme::of(ui).accent)));
    spots::note(t, r.rect);
    r
}

/// A button that opens a menu below itself.
pub fn menu<R>(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui) -> R) -> Response {
    let show = |ui: &mut Ui| {
        let now = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|d| d.insert_temp(Id::new("open menu"), now));
        add(ui);
    };
    ui.menu_button(title, show).response
}

/// An entry of a menu with its keys. The menu closes when it is chosen.
pub fn item(ui: &mut Ui, enabled: bool, text: &str, cmd: Cmd) -> bool {
    let keys = keys_of(ui.ctx(), cmd).unwrap_or_default();
    let r = ui.add_enabled(enabled, Button::new(text).shortcut_text(keys).wrap_mode(TextWrapMode::Extend));
    spots::note(text, r.rect);
    if r.clicked() {
        ui.close_menu();
    }
    r.clicked()
}

/// Whether a menu or a list was open in the last frame. It gets Escape first.
pub fn menu_open(ctx: &Context) -> bool {
    let drawn: Option<u64> = ctx.data(|d| d.get_temp(Id::new("open menu")));
    drawn.is_some_and(|n| n + 1 >= ctx.cumulative_pass_nr()) || ctx.is_context_menu_open() || ctx.memory(|m| m.any_popup_open())
}

/// A thin line between groups of buttons.
pub fn divider(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(9.0, 28.0), Sense::hover());
    ui.painter().vline(r.center().x, r.shrink2(vec2(0.0, 5.0)).y_range(), Stroke::new(1.0_f32, theme::of(ui).line));
}

/// The strip above a comparison that tells something about it. Returns the
/// number of the clicked button; the one behind the last is the closing cross.
/// Some notices stay until something was decided, so they have none (`stays`).
pub fn notice(ui: &mut Ui, warn: bool, stays: bool, text: &str, buttons: &[&str]) -> Option<usize> {
    let p = theme::of(ui);
    let mut out = None;
    Frame::none().fill(if warn { p.warn_soft } else { p.accent_soft }).inner_margin(Margin::symmetric(10.0, 3.0)).show(ui, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(17.0, 17.0), Sense::hover());
            icons::draw(ui.painter(), r, if warn { Icon::Warn } else { Icon::Info }, if warn { p.warn } else { p.accent });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !stays && tool(ui, Tool { icon: Icon::Close, label: "", tip: "Hide this message", enabled: true, on: false }).clicked() {
                    out = Some(buttons.len());
                }
                for (n, b) in buttons.iter().enumerate().rev() {
                    if link(ui, b).clicked() {
                        out = Some(n);
                    }
                    ui.add_space(6.0);
                }
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| ui.add(egui::Label::new(text).truncate()));
            });
        });
    });
    out
}

/// A dialog in the middle of the window; everything behind it is out of reach.
pub fn dialog<R>(ctx: &Context, title: &str, width: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let screen = ctx.screen_rect();
    let dark = ctx.style().visuals.dark_mode;
    Area::new(Id::new("behind")).order(Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        let r = ui.allocate_rect(screen, Sense::click_and_drag());
        ui.painter().rect_filled(r.rect, 0.0, Color32::from_black_alpha(if dark { 110 } else { 50 }));
    });
    let area = Area::new(Id::new(("dialog", title))).order(Order::Foreground).anchor(Align2::CENTER_CENTER, [0.0, -10.0]);
    let shown = area.show(ctx, |ui| {
        Frame::window(ui.style()).inner_margin(Margin::same(20.0)).show(ui, |ui| {
            ui.set_width(width.min(screen.width() - 60.0).max(40.0));
            ui.label(RichText::new(title).font(theme::bold(16.0)));
            ui.add_space(6.0);
            add(ui)
        })
    });
    shown.inner.inner
}

/// The buttons below a dialog, the most likely answer on the right. Enter
/// presses that one and Escape the first one.
pub fn answers(ui: &mut Ui, list: &[&str]) -> Option<usize> {
    let p = theme::of(ui);
    let main = list.len() - 1;
    let mut out = None;
    ui.add_space(12.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        for (n, t) in list.iter().enumerate().rev() {
            let b = if n == main {
                egui::Button::new(RichText::new(*t).color(if ui.visuals().dark_mode { p.paper } else { Color32::WHITE }))
                    .fill(p.accent)
                    .stroke(Stroke::NONE)
            } else {
                egui::Button::new(*t)
            };
            let r = ui.add(b.min_size(vec2(80.0, 28.0)));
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

/// A box to tick.
pub fn check(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    let r = ui.checkbox(on, name);
    spots::note(name, r.rect);
    r
}

/// One of several choices.
pub fn choice<T: PartialEq>(ui: &mut Ui, now: &mut T, this: T, name: &str) -> Response {
    let r = ui.radio_value(now, this, name);
    spots::note(name, r.rect);
    r
}

/// Puts the cursor into a field of a dialog while nothing else has it.
pub fn take_cursor(ui: &Ui, field: &Response) {
    if ui.memory(|m| m.focused()).is_none() {
        field.request_focus();
    }
}

/// A setting with an explanation under its name.
pub fn option(ui: &mut Ui, on: &mut bool, name: &str, more: &str) -> Response {
    let r = check(ui, on, name);
    if !more.is_empty() {
        ui.horizontal(|ui| {
            ui.add_space(22.0);
            ui.add(egui::Label::new(RichText::new(more).size(12.0).color(theme::of(ui).soft)).wrap());
        });
    }
    r
}

/// Fits a path into a width by leaving out its middle.
pub fn fit_path(ui: &Ui, path: &str, font: &egui::FontId, width: f32) -> String {
    let wide = |s: &str| ui.fonts(|f| s.chars().map(|c| f.glyph_width(font, c)).sum::<f32>());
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
pub fn path_field(ui: &mut Ui, id: Id, text: &mut String, hint: &str) -> (Response, Option<Typed>) {
    let field = |t| TextEdit::singleline(t).id(id).hint_text(hint).desired_width(f32::INFINITY).vertical_align(Align::Center);
    if !ui.memory(|m| m.has_focus(id)) {
        let font = egui::TextStyle::Body.resolve(ui.style());
        let mut short = fit_path(ui, text, &font, ui.available_width() - 12.0);
        let r = ui.add(field(&mut short));
        if r.gained_focus() {
            ui.ctx().request_repaint();
        }
        // The cursor left the field between two frames.
        let left = r.lost_focus().then_some(Typed::Left);
        return (r, left);
    }
    let r = ui.add(field(text));
    let done = r.lost_focus().then(|| match ui.input(|i| i.key_pressed(Key::Enter)) && !text.trim().is_empty() {
        true => Typed::Path(paths::typed(text)),
        false => Typed::Left,
    });
    (r, done)
}

/// A small button next to a path that lists those used there before.
pub fn past_paths(ui: &mut Ui, id: Id, list: &[PathBuf]) -> Option<PathBuf> {
    let b = tool(ui, Tool { icon: Icon::ChevronDown, label: "", tip: "Paths used before", enabled: !list.is_empty(), on: false });
    if b.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    let mut out = None;
    egui::popup_below_widget(ui, id, &b, PopupCloseBehavior::CloseOnClick, |ui| {
        ui.set_width(460.0);
        ui.spacing_mut().item_spacing.y = 1.0;
        for p in list {
            let font = egui::TextStyle::Button.resolve(ui.style());
            let short = fit_path(ui, &p.display().to_string(), &font, 436.0);
            let r = ui.selectable_label(false, short);
            spots::note(format_args!("past {}", p.display()), r.rect);
            if r.clicked() {
                out = Some(p.clone());
            }
        }
    });
    out
}

/// Whether files can be dropped into the window; some desktops don't allow it.
pub static DROPS: AtomicBool = AtomicBool::new(true);

pub fn can_drop() -> bool {
    DROPS.load(Ordering::Relaxed)
}

/// Opens a file or folder with the program the desktop uses for it.
pub fn open_outside(p: &Path) -> Result<(), String> {
    let mut c = if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        c.arg(p);
        c
    } else {
        let mut c = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
        c.arg(p);
        c
    };
    launch(&mut c)
}

/// Shows a file in the desktop's file manager. Its answer may take a few seconds,
/// and the window must not wait for that.
pub fn reveal(ctx: &Context, p: &Path) -> Result<(), String> {
    if cfg!(test) || p.is_dir() {
        return open_outside(p);
    }
    let (ctx, p) = (ctx.clone(), p.to_path_buf());
    std::thread::spawn(move || {
        if let Err(e) = select_in_file_manager(&p) {
            note::post(Note::warn(e));
            ctx.request_repaint();
        }
    });
    Ok(())
}

#[cfg(windows)]
fn select_in_file_manager(p: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // Explorer reads this by itself and wants quotes around the path alone.
    let mut arg = std::ffi::OsString::from("/select,\"");
    arg.push(p);
    arg.push("\"");
    launch(std::process::Command::new("explorer").raw_arg(arg))
}

#[cfg(target_os = "macos")]
fn select_in_file_manager(p: &Path) -> Result<(), String> {
    launch(std::process::Command::new("open").arg("-R").arg(p))
}

/// Most Linux file managers can select a file; if not, its folder is opened.
#[cfg(not(any(windows, target_os = "macos")))]
fn select_in_file_manager(p: &Path) -> Result<(), String> {
    let letter = |b: &u8| if b.is_ascii_alphanumeric() || b"/._-~".contains(b) { (*b as char).to_string() } else { format!("%{b:02X}") };
    let uri: String = p.as_os_str().as_encoded_bytes().iter().map(letter).collect();
    let asked = std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--timeout",
            "3",
            "--dest",
            "org.freedesktop.FileManager1",
            "--object-path",
            "/org/freedesktop/FileManager1",
        ])
        .args(["--method", "org.freedesktop.FileManager1.ShowItems"])
        .arg(format!("['file://{uri}']"))
        .arg("")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    if asked.is_ok_and(|s| s.success()) { Ok(()) } else { open_outside(p.parent().unwrap_or(p)) }
}

fn launch(c: &mut std::process::Command) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    let quiet = c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    match quiet.spawn() {
        Ok(mut child) => {
            // Wait elsewhere, so that no finished program is left behind.
            std::thread::spawn(move || child.wait());
            Ok(())
        }
        Err(e) => Err(format!("Can't start {}: {e}", c.get_program().display())),
    }
}

/// Corners of a panel that touches the bar below it.
pub const TOP_ROUND: Rounding = Rounding { nw: 7.0, ne: 7.0, sw: 0.0, se: 0.0 };

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_shortened() {
        let ctx = Context::default();
        theme::begin(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let long = "/home/somebody/projects/a very long folder name/another one/file.txt";
                let s = fit_path(ui, long, &theme::text(13.0), 200.0);
                assert!(s.contains('…') && s.ends_with("file.txt") && s.starts_with("/home"));
                assert_eq!(fit_path(ui, "/a", &theme::text(13.0), 200.0), "/a");
            });
        });
    }
}
