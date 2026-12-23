//! Colors, fonts and spacing of the whole window.
use crate::settings::{Colors, Look, Settings};
use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId, Rounding, Shadow, Stroke, TextStyle, Ui, vec2};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub struct Palette {
    /// Menu, toolbar and status line.
    pub window: Color32,
    /// Quiet areas next to the text.
    pub panel: Color32,
    pub paper: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub soft: Color32,
    pub accent: Color32,
    /// Behind things that are switched on.
    pub accent_soft: Color32,
    pub hover: Color32,
    pub select: Color32,
    pub hit: Color32,
    pub warn: Color32,
    pub warn_soft: Color32,
    pub danger: Color32,
    pub good: Color32,
    pub comment: Color32,
    pub text: Color32,
    pub number: Color32,
    pub keyword: Color32,
    pub tag: Color32,
}

const fn c(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

static LIGHT: Palette = Palette {
    window: c(0xF4F5F8),
    panel: c(0xEEF0F4),
    paper: c(0xFFFFFF),
    line: c(0xDCDFE6),
    ink: c(0x1B1E25),
    soft: c(0x646B78),
    accent: c(0x1F5FD0),
    accent_soft: c(0xDCE7FB),
    hover: c(0xE4E8EF),
    select: c(0xB4D2FA),
    hit: c(0xFFE58A),
    warn: c(0x9A5B00),
    warn_soft: c(0xFFF2D6),
    danger: c(0xC62828),
    good: c(0x1E7B34),
    comment: c(0x007600),
    text: c(0xA31515),
    number: c(0x804000),
    keyword: c(0x0028C8),
    tag: c(0x8C1E1E),
};

static DARK: Palette = Palette {
    window: c(0x22242A),
    panel: c(0x292C33),
    paper: c(0x1A1C20),
    line: c(0x383C45),
    ink: c(0xE3E5EA),
    soft: c(0x9BA2AF),
    accent: c(0x6AA8FF),
    accent_soft: c(0x2B3E5C),
    hover: c(0x343841),
    select: c(0x2A4F7C),
    hit: c(0x6B5A12),
    warn: c(0xF2B85C),
    warn_soft: c(0x40341F),
    danger: c(0xFF7B7B),
    good: c(0x7BD88F),
    comment: c(0x78AA6E),
    text: c(0xE0A082),
    number: c(0xBED2A0),
    keyword: c(0x6EAAEB),
    tag: c(0x6EAAEB),
};

pub fn palette(dark: bool) -> &'static Palette {
    if dark { &DARK } else { &LIGHT }
}

pub fn of(ui: &Ui) -> &'static Palette {
    palette(ui.visuals().dark_mode)
}

/// Blends the way the screen shows it; egui's own helper mixes in linear light,
/// which turns these soft tints neon.
pub fn tint(c: [u8; 4]) -> Color32 {
    let m = |v: u8| ((v as u32 * c[3] as u32 + 127) / 255) as u8;
    Color32::from_rgba_premultiplied(m(c[0]), m(c[1]), m(c[2]), c[3])
}

/// A color between two others, without letting anything shine through.
pub fn between(a: Color32, b: Color32, part: f32) -> Color32 {
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * part).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

pub fn solid(c: [u8; 4]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// The color of the difference being looked at: 1.5 times the brightness,
/// but never so bright that the color is lost on white.
pub fn brighter(c: [u8; 4]) -> [u8; 4] {
    let f = |v: u8| v as f32 / 255.0;
    let (r, g, b) = (f(c[0]), f(c[1]), f(c[2]));
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let l = (hi + lo) / 2.0;
    let d = hi - lo;
    let s = if d == 0.0 { 0.0 } else { d / (1.0 - (2.0 * l - 1.0).abs()) };
    let h = if d == 0.0 {
        0.0
    } else if hi == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if hi == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    let l = (l * 1.5).min(0.8_f32.max(l));
    let q = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = q * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (q, x, 0.0),
        1 => (x, q, 0.0),
        2 => (0.0, q, x),
        3 => (0.0, x, q),
        4 => (x, 0.0, q),
        _ => (q, 0.0, x),
    };
    let m = l - q / 2.0;
    let u = |v: f32| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    [u(r), u(g), u(b), c[3]]
}

/// A readable text color in the tone of a difference.
pub fn ink_of(c: [u8; 4], dark: bool) -> Color32 {
    let f = |v: u8| if dark { v.saturating_add((255 - v) / 3) } else { (v as f32 * 0.62) as u8 };
    Color32::from_rgb(f(c[0]), f(c[1]), f(c[2]))
}

/// Colors for a web page, where nothing can be mixed by hand.
pub fn web(c: &Colors) -> [String; 3] {
    [c.modified, c.inserted, c.missing].map(|c| format!("#{:02x}{:02x}{:02x}{:02x}", c[0], c[1], c[2], c[3]))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn text(size: f32) -> FontId {
    FontId::proportional(size)
}

/// Fonts for scripts the built-in ones don't have, found on this computer.
#[derive(Default)]
struct Extra {
    asked: BTreeSet<char>,
    files: Vec<(PathBuf, u32)>,
}

fn fonts(extra: &Extra) -> FontDefinitions {
    let mut f = FontDefinitions::default();
    f.font_data.insert("text".into(), FontData::from_static(include_bytes!("../assets/fonts/NotoSans-Regular.ttf")));
    f.font_data.insert("bold".into(), FontData::from_static(include_bytes!("../assets/fonts/NotoSans-SemiBold.ttf")));
    let usual = f.families[&FontFamily::Proportional].clone();
    // The font of the compared text has arrows and signs the others lack.
    let list = |first: &str| [first.to_string()].into_iter().chain(usual.iter().cloned()).chain(["Hack".to_string()]).collect::<Vec<_>>();
    f.families.insert(FontFamily::Proportional, list("text"));
    f.families.insert(FontFamily::Name("bold".into()), list("bold"));
    f.families.get_mut(&FontFamily::Monospace).unwrap().push("text".into());
    for (n, (path, index)) in extra.files.iter().enumerate() {
        if let Ok(bytes) = std::fs::read(path) {
            let name = format!("extra{n}");
            f.font_data.insert(name.clone(), FontData { index: *index, ..FontData::from_owned(bytes) });
            f.families.values_mut().for_each(|v| v.push(name.clone()));
        }
    }
    f
}

fn font_for(c: char) -> Option<(PathBuf, u32)> {
    if cfg!(any(windows, target_os = "macos")) {
        let dir = if cfg!(windows) { "C:\\Windows\\Fonts" } else { "/System/Library/Fonts" };
        let names: &[&str] = match c as u32 {
            0x3040..=0x30FF => &["msgothic.ttc", "YuGothM.ttc", "Hiragino Sans GB.ttc"],
            0x1100..=0x11FF | 0xAC00..=0xD7FF => &["malgun.ttf", "AppleSDGothicNeo.ttc"],
            0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF => {
                &["msyh.ttc", "simsun.ttc", "Hiragino Sans GB.ttc", "PingFang.ttc"]
            }
            0x0900..=0x0DFF => &["Nirmala.ttf", "Nirmala.ttc", "Kohinoor.ttc"],
            0x0E00..=0x0EFF => &["LeelawUI.ttf", "Thonburi.ttc"],
            _ => &["segoeui.ttf", "seguisym.ttf", "Supplemental/Arial Unicode.ttf"],
        };
        return names.iter().map(|n| PathBuf::from(dir).join(n)).find(|p| p.is_file()).map(|p| (p, 0));
    }
    let ask = format!("sans-serif:charset={:x}", c as u32);
    let out = std::process::Command::new("fc-match").args(["-f", "%{index}|%{file}", &ask]).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    let (index, file) = text.split_once('|')?;
    Some((PathBuf::from(file), index.parse::<u32>().unwrap_or(0) & 0xFFFF)).filter(|f| f.0.is_file())
}

fn extra(ctx: &egui::Context) -> Arc<Mutex<Extra>> {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Arc<Mutex<Extra>>>(egui::Id::new("fonts")).clone())
}

/// Makes sure the letters of a text can be shown, loading a font if needed.
pub fn cover(ctx: &egui::Context, letters: impl Iterator<Item = char>) {
    let state = extra(ctx);
    let mut state = state.lock().unwrap();
    let new: BTreeSet<char> = letters.filter(|c| *c as u32 > 0x2FF && !state.asked.contains(c)).take(5000).collect();
    let id = FontId::monospace(13.0);
    let missing: Vec<char> = new.iter().copied().filter(|c| !c.is_control() && !ctx.fonts(|f| f.has_glyph(&id, *c))).collect();
    state.asked.extend(new);
    let known = state.files.len();
    // One letter of each block is enough to find the font for its script.
    let mut blocks = BTreeSet::new();
    for c in missing.into_iter().filter(|c| blocks.insert(*c as u32 >> 8)).take(6) {
        if let Some(f) = font_for(c).filter(|f| !state.files.contains(f)) {
            state.files.push(f);
        }
    }
    if state.files.len() > known {
        ctx.set_fonts(fonts(&state));
    }
}

/// Whether the desktop asks for dark windows; `None` when it doesn't say.
fn desktop_dark() -> Option<bool> {
    if cfg!(any(windows, target_os = "macos")) {
        return None;
    }
    let out = std::process::Command::new("gsettings").args(["get", "org.gnome.desktop.interface", "color-scheme"]).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    out.status.success().then(|| text.contains("dark"))
}

/// Applied once at the start.
pub fn begin(ctx: &egui::Context) {
    ctx.set_fonts(fonts(&Extra::default()));
    // Where the window system doesn't tell, ask the desktop itself.
    let dark = desktop_dark().unwrap_or(false);
    ctx.options_mut(|o| {
        o.fallback_theme = if dark { egui::Theme::Dark } else { egui::Theme::Light };
        // These keys change the size of the compared text instead.
        o.zoom_with_keyboard = false;
    });
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ctx.set_visuals_of(theme, visuals(theme == egui::Theme::Dark));
    }
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, text(11.5)),
            (TextStyle::Body, text(13.0)),
            (TextStyle::Button, text(13.0)),
            (TextStyle::Heading, bold(17.0)),
            (TextStyle::Monospace, FontId::monospace(12.5)),
        ]
        .into();
        s.spacing.button_padding = vec2(10.0, 5.0);
        s.spacing.item_spacing = vec2(8.0, 6.0);
        s.spacing.menu_margin = egui::Margin::same(6.0);
        s.spacing.interact_size.y = 24.0;
        s.spacing.icon_width = 16.0;
        s.spacing.combo_height = 320.0;
        s.spacing.tooltip_width = 420.0;
        s.interaction.tooltip_delay = 0.4;
        s.animation_time = 0.08;
    });
}

pub fn apply(ctx: &egui::Context, st: &Settings) {
    let want = match st.look {
        Look::System => egui::ThemePreference::System,
        Look::Light => egui::ThemePreference::Light,
        Look::Dark => egui::ThemePreference::Dark,
    };
    if ctx.options(|o| o.theme_preference) != want {
        ctx.set_theme(want);
    }
}

fn visuals(dark: bool) -> egui::Visuals {
    let p = palette(dark);
    let mut v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.override_text_color = None;
    v.panel_fill = p.window;
    v.window_fill = p.window;
    v.faint_bg_color = p.panel;
    v.extreme_bg_color = p.paper;
    v.code_bg_color = p.panel;
    v.hyperlink_color = p.accent;
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.danger;
    v.selection.bg_fill = p.select;
    v.selection.stroke = Stroke::new(1.0_f32, p.ink);
    v.window_stroke = Stroke::new(1.0_f32, p.line);
    v.window_rounding = Rounding::same(10.0);
    v.menu_rounding = Rounding::same(8.0);
    v.popup_shadow =
        Shadow { offset: vec2(0.0, 4.0), blur: 14.0, spread: 0.0, color: Color32::from_black_alpha(if dark { 110 } else { 40 }) };
    v.window_shadow =
        Shadow { offset: vec2(0.0, 10.0), blur: 34.0, spread: 0.0, color: Color32::from_black_alpha(if dark { 150 } else { 60 }) };
    v.striped = false;
    v.indent_has_left_vline = false;
    let w = &mut v.widgets;
    for (s, fill, edge, ink) in [
        (&mut w.noninteractive, p.window, p.line, p.ink),
        (&mut w.inactive, p.hover, p.line, p.ink),
        (&mut w.hovered, p.hover, p.accent, p.ink),
        (&mut w.active, p.accent_soft, p.accent, p.ink),
        (&mut w.open, p.hover, p.line, p.ink),
    ] {
        s.bg_fill = fill;
        s.weak_bg_fill = fill;
        s.bg_stroke = Stroke::new(1.0_f32, edge);
        s.fg_stroke = Stroke::new(1.0_f32, ink);
        s.rounding = Rounding::same(6.0);
        s.expansion = 0.0;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_current_difference_is_brighter() {
        assert_eq!(brighter([0, 0, 100, 65]), [0, 0, 150, 65]);
        assert_eq!(brighter([192, 192, 192, 60]), [204, 204, 204, 60]);
        assert_eq!(tint([255, 0, 0, 51]), Color32::from_rgba_premultiplied(51, 0, 0, 51));
    }

    #[test]
    fn built_in_fonts_load() {
        let ctx = egui::Context::default();
        begin(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            for c in "Größe → “ok” … ·–×".chars() {
                assert!(ctx.fonts(|f| f.has_glyph(&bold(14.0), c) && f.has_glyph(&text(14.0), c)), "{c}");
            }
            cover(ctx, "aé".chars());
        });
    }
}
