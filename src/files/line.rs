//! Measures and paints single lines of text. Only the part that can be seen is
//! laid out, so a line may be megabytes long.
use crate::text::syntax::{Span, Tok};
use crate::theme::Palette;
use eframe::egui::text::{LayoutJob, TextFormat};
use eframe::egui::{Color32, FontId, Painter, Rect, Stroke, Ui, pos2, vec2};

/// Sizes of the text font. Every plain letter of it is one cell wide; only
/// letters from other fonts and tabs have widths of their own.
pub struct Metrics {
    pub font: FontId,
    pub cell: f32,
    pub row: f32,
    pub tab: usize,
}

/// Up to this many bytes a text is measured exactly as it is drawn, with letters
/// that are put together from several signs. In longer ones the widths of the
/// single letters are added up.
const EXACT: usize = 4000;

fn plain(text: &str) -> bool {
    text.bytes().all(|b| (b' '..=b'~').contains(&b))
}

impl Metrics {
    pub fn new(ui: &Ui, size: f32, tab: usize) -> Metrics {
        let font = FontId::monospace(size);
        let ppp = ui.ctx().pixels_per_point();
        let (cell, row) = ui.fonts_mut(|f| (f.glyph_width(&font, '0'), f.row_height(&font)));
        Metrics { font, cell, row: ((row + 3.0) * ppp).round().max(1.0) / ppp, tab: tab.max(1) }
    }

    /// Where each letter starts, seen from the start of the text, and in the end
    /// where the last one is over.
    fn stops(&self, ui: &Ui, text: &str) -> Vec<f32> {
        let mut out = vec![0.0];
        let mut x = 0.0;
        ui.fonts_mut(|f| {
            for (n, piece) in text.split('\t').enumerate() {
                if n > 0 {
                    let stop = self.cell * self.tab as f32;
                    x = ((x + 0.01) / stop).floor() * stop + stop;
                    out.push(x);
                }
                let mut step = |wide: f32| {
                    x += wide;
                    out.push(x);
                };
                if plain(piece) {
                    piece.bytes().for_each(|_| step(self.cell));
                } else if piece.len() <= EXACT {
                    let drawn = f.layout_no_wrap(piece.into(), self.font.clone(), Color32::WHITE);
                    drawn.rows.iter().flat_map(|r| &r.glyphs).for_each(|g| step(g.advance_width));
                } else {
                    piece.chars().for_each(|c| step(f.glyph_width(&self.font, c)));
                }
            }
        });
        out
    }

    /// Where the letter with this number starts.
    pub fn x_of(&self, ui: &Ui, text: &str, col: usize) -> f32 {
        if plain(text) {
            return col.min(text.len()) as f32 * self.cell;
        }
        let stops = self.stops(ui, text);
        stops[col.min(stops.len() - 1)]
    }

    /// The gap between two letters that is closest to `x`.
    pub fn col_at(&self, ui: &Ui, text: &str, want: f32) -> usize {
        if plain(text) {
            return ((want / self.cell).round().max(0.0) as usize).min(text.len());
        }
        self.stops(ui, text).windows(2).take_while(|w| want >= (w[0] + w[1]) / 2.0).count()
    }

    /// Paints `line[from..to]` with its left end at `x0`. Only what lies inside
    /// `clip` is laid out.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &self,
        ui: &Ui,
        painter: &Painter,
        line: &str,
        part: std::ops::Range<usize>,
        spans: &[Span],
        (x0, y): (f32, f32),
        clip: Rect,
        p: &Palette,
        spaces: bool,
    ) {
        let text = &line[part.clone()];
        // The letters that can be seen: number, byte, start and end of each.
        let (left, right) = (clip.left() - x0, clip.right() - x0);
        let all: Vec<(usize, char, f32, f32)> = if plain(text) {
            let from = ((left / self.cell).floor().max(0.0) as usize).min(text.len());
            let to = ((right / self.cell).ceil().max(0.0) as usize).clamp(from, text.len());
            let x = |n: usize| n as f32 * self.cell;
            text[from..to].bytes().enumerate().map(|(n, b)| (from + n, b as char, x(from + n), x(from + n + 1))).collect()
        } else {
            let stops = self.stops(ui, text);
            let ends = stops.windows(2).zip(text.char_indices()).map(|(w, (byte, c))| (byte, c, w[0], w[1]));
            ends.skip_while(|l| l.3 < left).take_while(|l| l.2 <= right).collect()
        };
        let Some(start) = all.first().map(|l| l.2) else { return };
        let ink = |t: Tok| match t {
            Tok::Comment => p.comment,
            Tok::Text => p.text,
            Tok::Number => p.number,
            Tok::Keyword => p.keyword,
            Tok::Tag => p.tag,
        };
        let faint = p.soft.gamma_multiply(0.7);
        let mut job = LayoutJob { break_on_newline: false, ..Default::default() };
        job.wrap.max_width = f32::INFINITY;
        let mut arrows = Vec::new();
        let mut next = spans.partition_point(|s| s.range.end <= part.start + all[0].0);
        // A run of letters in one color, and the empty space before it.
        let (mut run, mut run_ink, mut gap) = (String::new(), p.ink, 0.0);
        let mut flush = |run: &mut String, ink: Color32, gap: &mut f32| {
            if !run.is_empty() {
                job.append(run, *gap, TextFormat { font_id: self.font.clone(), color: ink, ..Default::default() });
                run.clear();
                *gap = 0.0;
            }
        };
        for (at, c, from, to) in all {
            if c == '\t' {
                flush(&mut run, run_ink, &mut gap);
                gap += to - from;
                arrows.push((from, to));
                continue;
            }
            let byte = part.start + at;
            while spans.get(next).is_some_and(|s| s.range.end <= byte) {
                next += 1;
            }
            let color = spans.get(next).filter(|s| s.range.start <= byte).map_or(p.ink, |s| ink(s.tok));
            let (show, color) = if spaces && c == ' ' { ('·', faint) } else { (c, color) };
            if color != run_ink {
                flush(&mut run, run_ink, &mut gap);
                run_ink = color;
            }
            run.push(show);
        }
        flush(&mut run, run_ink, &mut gap);
        if !job.text.is_empty() {
            let g = ui.fonts_mut(|f| f.layout_job(job));
            let top = y + (self.row - g.size().y) / 2.0;
            painter.galley(pos2(x0 + start, top), g, p.ink);
        }
        if spaces {
            let (m, pen) = (y + self.row / 2.0, Stroke::new(1.0_f32, faint));
            for (from, to) in arrows {
                let tip = pos2(x0 + to - 2.0, m);
                painter.line_segment([pos2(x0 + from + 2.0, m), tip], pen);
                painter.line_segment([tip - vec2(3.0, 3.0), tip], pen);
                painter.line_segment([tip - vec2(3.0, -3.0), tip], pen);
            }
        }
    }
}

/// How many cells a letter takes when lines are wrapped.
fn cells(c: char, at: usize, tab: usize) -> usize {
    match c as u32 {
        9 => tab - at % tab,
        0x1100..=0x115F
        | 0x2E80..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE6F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x1F300..=0x1FAFF
        | 0x20000..=0x3FFFD => 2,
        _ => 1,
    }
}

/// Where a long line is cut to fit into `width` cells: the letter and the byte
/// each part starts with. Cuts fall behind spaces when that doesn't waste much.
pub fn breaks(text: &str, width: usize, tab: usize) -> Vec<(usize, usize)> {
    let width = width.max(8);
    let mut out = vec![(0, 0)];
    if text.len() <= width && !text.contains('\t') {
        return out;
    }
    let mut used = 0;
    // The last good place to cut, with the cells used up to there.
    let mut good: Option<(usize, usize, usize)> = None;
    let mut before = ' ';
    for (n, (byte, c)) in text.char_indices().enumerate() {
        let w = cells(c, used, tab);
        // One space behind a word may stick out, nobody will miss it.
        let sticks_out = c == ' ' && before != ' ';
        before = c;
        if used + w > width && used > 0 && !sticks_out {
            let cut = match good.take() {
                Some((n, b, u)) if u * 2 >= width => {
                    used -= u;
                    (n, b)
                }
                _ => {
                    used = 0;
                    (n, byte)
                }
            };
            out.push(cut);
        }
        used += w;
        if c.is_whitespace() || matches!(c, ',' | ';' | '/' | '-') {
            good = Some((n + 1, byte + c.len_utf8(), used));
        }
    }
    // A cut behind the very last letter would leave an empty part.
    if out.len() > 1 && out.last().unwrap().1 >= text.len() {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    #[test]
    fn long_lines_are_cut_at_words() {
        let parts = |s: &str, w: usize| -> Vec<String> {
            let b = breaks(s, w, 4);
            let ends = b.iter().skip(1).map(|b| b.1).chain([s.len()]);
            b.iter().zip(ends).map(|(b, e)| s[b.1..e].to_string()).collect()
        };
        assert_eq!(parts("one two three four", 9), ["one two ", "three ", "four"]);
        assert_eq!(parts("one two three four", 7), ["one two ", "three ", "four"]);
        assert_eq!(parts("abcdefghijklmnopqrst", 8), ["abcdefgh", "ijklmnop", "qrst"]);
        assert_eq!(parts("a\tb\tc\td", 8), ["a\tb\t", "c\td"]);
        assert_eq!(parts("漢字漢字漢字", 8), ["漢字漢字", "漢字"]);
        assert_eq!((parts("", 8), parts("12345678", 8)), (vec![String::new()], vec!["12345678".to_string()]));
        // Nothing gets lost, whatever the text looks like.
        let long = "x, y;\tz ".repeat(50) + &"w".repeat(100);
        assert_eq!(parts(&long, 23).concat(), long);
        assert!(breaks(&long, 23, 4).iter().all(|(c, b)| long[..*b].chars().count() == *c));
    }

    /// What is marked, selected or clicked has to be where the letters are drawn,
    /// however much the desktop enlarges them.
    #[test]
    fn places_and_letters_agree() {
        let ctx = egui::Context::default();
        crate::theme::begin(&ctx);
        let long = "many letters in one line ".repeat(20);
        for scale in [1.0, 1.25, 1.5, 2.0] {
            // The scale counts from the next frame on.
            ctx.set_pixels_per_point(scale);
            crate::testing::draw(&ctx, egui::RawInput::default(), |_| {});
            crate::testing::draw(&ctx, egui::RawInput::default(), |ui| {
                for size in [8.0, 12.0, 13.0, 17.0] {
                    let m = Metrics::new(ui, size, 4);
                    for s in ["plain text", &long, "äöü → ß", "e\u{301}te\u{301}", "漢字 x", "a\tb\t\tc", ""] {
                        let n = s.chars().count();
                        let places: Vec<f32> = (0..=n).map(|col| m.x_of(ui, s, col)).collect();
                        assert!(places.is_sorted(), "{s:?} {places:?}");
                        for (col, x) in places.iter().enumerate() {
                            // Several letters may stand at the same place.
                            assert_eq!(places[m.col_at(ui, s, *x)], *x, "{s:?} {col}");
                        }
                        if s.contains('\t') {
                            continue;
                        }
                        let drawn = ui.fonts_mut(|f| f.layout_no_wrap(s.into(), m.font.clone(), Color32::WHITE));
                        for (g, x) in drawn.rows[0].glyphs.iter().zip(&places) {
                            assert!((g.pos.x - x).abs() <= 1.0, "{scale} × {size}, {s:?}: “{}” is at {} and not at {x}", g.chr, g.pos.x);
                        }
                    }
                    assert_eq!(m.x_of(ui, "a\tb", 2), m.cell * 4.0);
                    assert_eq!(m.x_of(ui, "abcd\tb", 5), m.cell * 8.0);
                }
            });
        }
    }
}
