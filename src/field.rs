//! How names, paths and fields are laid out if letters in them run from right to left.
//!
//! The library that draws them turns such words around, but it counts their letters from
//! the left and adds empty ones behind them. In a field the cursor would then move among
//! letters that don't exist, and some keys would even end the program.
use crate::text::order;
use crate::text::places::{Place, Places, match_back, match_forth};
use eframe::egui::epaint::text::Glyph;
use eframe::egui::text::{CCursor, CCursorRange, LayoutJob, LayoutSection, TextFormat};
use eframe::egui::{Color32, FontId, Galley, Response, TextBuffer, TextEdit, TextStyle, Ui, pos2};
use std::ops::Range;
use std::sync::Arc;

/// Adds letters that are drawn by themselves. "LayoutJob::append" would put them together
/// with those before if they look the same, and the library would turn both around as one.
pub fn add_run(job: &mut LayoutJob, text: &str, gap: f32, font: &FontId, ink: Color32) {
    let from = job.text.len();
    job.text.push_str(text);
    let format = TextFormat { font_id: font.clone(), color: ink, ..Default::default() };
    job.sections.push(LayoutSection { leading_space: gap, ..LayoutSection::new(from.into()..job.text.len().into(), format) });
}

/// A name or a path as it is read.
pub fn name_job(text: &str, font: &FontId, ink: Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    order::runs(text, true).iter().for_each(|p| add_run(&mut job, &p.shown(text), 0.0, font, ink));
    job
}

/// Shows a field for `text`. In a `path` the folders keep their places.
pub fn show(ui: &mut Ui, text: &mut String, path: bool, with: impl FnOnce(TextEdit) -> TextEdit) -> Response {
    let mut places = None;
    let mut layouter = |ui: &Ui, text: &dyn TextBuffer, _: f32| {
        let (galley, found) = lay_out(ui, text.as_str(), path);
        places = found;
        galley
    };
    let out = with(TextEdit::singleline(text)).layouter(&mut layouter).show(ui);
    let r = out.response.response;
    // The library looks for the letter under the mouse as if all ran from left to right.
    if let Some(places) = places
        && r.is_pointer_button_down_on()
        && let Some(mouse) = r.interact_pointer_pos()
    {
        let here = CCursor::new(places.gap_at(mouse.x - out.galley_pos.x));
        let new = ui.input(|i| i.pointer.any_pressed() && !i.modifiers.shift);
        let mut state = out.state;
        let from = state.cursor.char_range().filter(|_| !new).map_or(here, |r| r.secondary);
        state.cursor.set_char_range(Some(CCursorRange::two(from, here)));
        state.store(ui.ctx(), r.id);
        ui.ctx().request_repaint();
    }
    r
}

/// Lays out the text of a field in the way the library expects it: with one sign for each
/// letter, in the order of the text. The places are only told if they are needed.
fn lay_out(ui: &Ui, text: &str, path: bool) -> (Arc<Galley>, Option<Places>) {
    let font = TextStyle::Body.resolve(ui.style());
    let pieces = order::runs(text, path);
    // All of this is what the library does by itself; it fills in the color as well.
    let mut job = LayoutJob { break_on_newline: false, keep_trailing_whitespace: true, ..Default::default() };
    pieces.iter().for_each(|p| add_run(&mut job, &p.shown(text), 0.0, &font, Color32::PLACEHOLDER));
    let height = ui.fonts_mut(|f| f.row_height(&font)) + ui.spacing().extra_text_line_spacing;
    job.sections.iter_mut().for_each(|s| s.format.line_height = Some(height));
    let mut galley = ui.fonts_mut(|f| f.layout_job(job));
    let count = text.chars().count();
    let drawn = galley.rows.first().map_or(&[][..], |r| &r.glyphs);
    let Some(first) = drawn.first().copied().filter(|_| pieces.iter().any(|p| p.back) || drawn.len() != count) else {
        return (galley, None);
    };
    let mut alone = |text: &str| ui.fonts_mut(|f| f.layout_no_wrap(text.into(), font.clone(), Color32::PLACEHOLDER).rows[0].glyphs.len());
    let whole = Arc::make_mut(&mut galley);
    Arc::make_mut(&mut whole.job).text = text.to_string();
    let row = Arc::make_mut(&mut whole.rows[0].row);
    let mut places = Places { even: None, all: vec![Place::default(); count], pieces: vec![], width: row.size.x };
    let mut signs: Vec<Glyph> = vec![first; count];
    let mut rest = &row.glyphs[..];
    for piece in &pieces {
        // The signs of all pieces follow each other. By itself each has as many.
        let shown = piece.shown(text);
        let drawn;
        (drawn, rest) = rest.split_at(alone(&shown).min(rest.len()));
        let own: Vec<Range<usize>> = if piece.back {
            let letters: Vec<char> = shown.chars().collect();
            let known: Vec<(char, f32)> = drawn.iter().map(|g| (g.chr, g.advance_width)).collect();
            let own = match_back(&letters, &known).unwrap_or_else(|| {
                // With several fonts in one word this is only nearly right.
                let real: Vec<usize> = (0..drawn.len()).rev().filter(|k| drawn[*k].advance_width > 0.0).collect();
                (0..letters.len()).map(|n| real.get(n).copied()).collect()
            });
            own.into_iter().map(|k| k.map_or(0..0, |k| k..k + 1)).collect()
        } else {
            match_forth(&shown, drawn.len(), &mut alone)
        };
        let end = |g: &Glyph| g.pos.x + g.advance_width;
        let left = drawn.iter().map(|g| g.pos.x).fold(f32::MAX, f32::min);
        // Where the next letter begins.
        let mut x = if piece.back { drawn.iter().map(end).fold(0.0, f32::max) } else { left };
        for ((letter, c), own) in piece.letters.clone().zip(text[piece.bytes.clone()].chars()).zip(own) {
            let from = x;
            if let [first, .., last] | [first @ last] = &drawn[own] {
                signs[letter] = *first;
                x = if piece.back { first.pos.x } else { end(last) };
            }
            places.all[letter] = Place { from, to: x, back: piece.back };
            let sign = &mut signs[letter];
            (sign.chr, sign.pos, sign.advance_width) = (c, pos2(from, sign.pos.y), (x - from).abs());
        }
    }
    places.pieces = pieces;
    row.glyphs = signs;
    // The library puts the cursor here when it is behind the last letter.
    row.size.x = places.cursor(count, None);
    (galley, Some(places))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{draw, random};
    use eframe::egui::{Context, RawInput};

    fn window(fonts: bool) -> Context {
        let ctx = Context::default();
        crate::theme::begin(&ctx);
        if fonts {
            ctx.add_font_provider(Arc::new(egui_system_font_provider::SystemFontProvider::new()));
        }
        draw(&ctx, RawInput::default(), |_| {});
        ctx
    }

    /// Most texts have nothing to turn around, and nothing changes for them.
    #[test]
    fn usual_fields_look_as_ever() {
        draw(&window(true), RawInput::default(), |ui| {
            for text in ["", "one", "/home/me/Größe.txt ", "漢字 😀 e\u{301}", "a  b"] {
                let usual = TextEdit::singleline(&mut text.to_string()).show(ui).galley;
                let (ours, places) = lay_out(ui, text, true);
                assert!(places.is_none());
                assert_eq!((usual.size(), usual.text(), usual.rows.len()), (ours.size(), ours.text(), ours.rows.len()));
                let signs =
                    |g: &Galley| g.rows[0].glyphs.iter().map(|g| (g.chr, g.pos, g.advance_width, g.line_height)).collect::<Vec<_>>();
                assert_eq!(signs(&usual), signs(&ours), "{text:?}");
            }
        });
    }

    /// The library ends the program if there are more signs than letters.
    #[test]
    fn every_letter_has_one_sign() {
        let mut dice = random(9);
        let some: Vec<char> = "ab 1٢،.(</–\u{5b8}\u{200f}שלםمرحبلای\u{200c}é漢-".chars().collect();
        let mut texts =
            ["שלום עולם", "مرحبا بالعالم 42", "/a/שלום/אב (1).txt", "لا", "שָׁלוֹם", "கொடு கை", "কোথায় কে"].map(String::from).to_vec();
        texts.extend((0..crate::testing::rounds(200)).map(|_| (0..dice(12)).map(|_| some[dice(some.len())]).collect()));
        for fonts in [false, true] {
            draw(&window(fonts), RawInput::default(), |ui| {
                for text in &texts {
                    let (galley, places) = lay_out(ui, text, dice(2) == 1);
                    let signs = &galley.rows[0].glyphs;
                    assert_eq!(signs.iter().map(|g| g.chr).collect::<String>(), *text, "{text:?}");
                    assert_eq!(galley.end().index.0, text.chars().count(), "{text:?}");
                    let Some(places) = places else { continue };
                    let all = places.spans(0..signs.len());
                    // The places are whole pixels here, so there can be thin gaps.
                    let (left, right) = (all.first().map_or(0.0, |s| s.0), all.last().map_or(0.0, |s| s.1));
                    assert!(left.abs() < 1.0 && (right - places.width).abs() < 1.5, "{text:?}: {all:?}, {}", places.width);
                    assert!(all.windows(2).all(|w| w[1].0 - w[0].1 < 1.5), "{text:?}: {all:?}");
                    for (n, g) in signs.iter().enumerate() {
                        assert_eq!(galley.pos_from_cursor(CCursor::new(n)).min.x.round(), places.of(n).from.round(), "{text:?} {n}");
                        assert!(g.advance_width >= 0.0 && g.pos.y.is_finite());
                    }
                }
            });
        }
    }
}
