//! Measures and paints single lines of text. Only the part that can be seen is
//! laid out, so a line may be megabytes long.
use crate::field;
use crate::text::order::{self, Piece};
use crate::text::places::{Place, Places, match_back, match_forth};
use crate::text::syntax::{Span, Tok};
use crate::theme::Palette;
use eframe::egui::epaint::text::FontsView;
use eframe::egui::text::LayoutJob;
use eframe::egui::{Color32, FontId, Painter, Rect, Stroke, Ui, pos2, vec2};
use std::collections::HashMap;
use std::ops::Range;

/// Sizes of the text font. Every plain letter of it is one cell wide; only
/// letters from other fonts and tabs have widths of their own.
pub struct Metrics {
    pub font: FontId,
    pub cell: f32,
    pub row: f32,
    pub tab: usize,
}

/// Up to this many bytes a text is measured exactly as it is drawn, with letters that
/// are put together from several signs. In longer ones the widths of the single letters
/// are added up, and all of them stand in the order of the text, also those that run from
/// right to left.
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

    /// Finds out where the letters of a row stand.
    pub fn places(&self, ui: &Ui, text: &str) -> Places {
        if plain(text) {
            let width = text.len() as f32 * self.cell;
            return Places { even: Some((self.cell, text.len())), all: vec![], pieces: vec![order::whole(text)], width };
        }
        let exact = text.len() <= EXACT;
        let order = if exact { order::pieces(text) } else { vec![order::whole(text)] };
        let mut out = Places { even: None, all: vec![Place::default(); text.chars().count()], pieces: vec![], width: 0.0 };
        let mut known = HashMap::new();
        ui.fonts_mut(|f| {
            for piece in order {
                match piece.back {
                    true => self.place_back(f, text, piece, &mut out),
                    false => self.place(f, &mut known, text, piece, exact, &mut out),
                }
            }
        });
        out
    }

    /// The signs that the library draws for a text, from left to right: the letter each
    /// one stands for, and how wide it is.
    fn signs(&self, f: &mut FontsView, text: String) -> Vec<(char, f32)> {
        let drawn = f.layout_no_wrap(text, self.font.clone(), Color32::WHITE);
        drawn.rows.iter().flat_map(|r| &r.glyphs).map(|g| (g.chr, g.advance_width)).collect()
    }

    /// Gives places to letters that run from left to right. `known` remembers how wide
    /// single letters are.
    fn place(&self, f: &mut FontsView, known: &mut HashMap<char, f32>, text: &str, piece: Piece, exact: bool, out: &mut Places) {
        let mut n = piece.letters.start;
        let mut step = |x: &mut f32, wide: f32| {
            out.all[n] = Place { from: *x, to: *x + wide, back: false };
            *x += wide;
            n += 1;
        };
        let mut alone = |f: &mut FontsView, c: char| match c {
            ' '..='~' => self.cell,
            _ => *known.entry(c).or_insert_with(|| self.signs(f, c.into()).iter().map(|s| s.1).sum()),
        };
        let x = &mut out.width;
        // Letters of scripts that the library would turn around are measured alone.
        for part in order::parts(&text[piece.bytes.clone()], |c| c == '\t' || order::runs_back(c)) {
            if part == "\t" {
                let stop = self.cell * self.tab as f32;
                let next = ((*x + 0.01) / stop).floor() * stop + stop;
                step(x, next - *x);
            } else if plain(part) {
                part.bytes().for_each(|_| step(x, self.cell));
            } else if exact {
                let signs = self.signs(f, part.into());
                let own = match_forth(part, signs.len(), |p| self.signs(f, p.into()).len());
                own.into_iter().for_each(|r| step(x, signs[r].iter().map(|s| s.1).sum()));
            } else {
                part.chars().for_each(|c| step(x, alone(f, c)));
            }
        }
        out.pieces.push(piece);
    }

    /// Gives places to a word that runs from right to left, or to a single sign.
    fn place_back(&self, f: &mut FontsView, text: &str, word: Piece, out: &mut Places) {
        let letters: Vec<char> = text[word.bytes.clone()].chars().map(order::turned).collect();
        // Usually the whole word fits. If its letters come from several fonts, the
        // library draws them in several parts, and these have to be found.
        let (mut parts, mut from, mut byte) = (vec![], 0, word.bytes.start);
        while from < letters.len() {
            let mut to = letters.len();
            let widths = loop {
                let part = &letters[from..to];
                let signs = self.signs(f, part.iter().collect());
                match match_back(part, &signs) {
                    Some(own) => break own.into_iter().map(|k| k.map_or(0.0, |k| signs[k].1)).collect(),
                    None if part.len() > 40 => to = from + part.len() / 2,
                    None if part.len() > 1 => to -= 1,
                    None => break vec![signs.iter().map(|s| s.1).sum::<f32>()],
                }
            };
            let size: usize = text[byte..].chars().take(to - from).map(char::len_utf8).sum();
            let letters = word.letters.start + from..word.letters.start + to;
            parts.push((Piece { letters, bytes: byte..byte + size, back: true }, widths));
            (from, byte) = (to, byte + size);
        }
        for (piece, widths) in parts.into_iter().rev() {
            out.width += widths.iter().sum::<f32>();
            let mut right = out.width;
            for (n, wide) in piece.letters.clone().zip(widths) {
                out.all[n] = Place { from: right, to: right - wide, back: true };
                right -= wide;
            }
            out.pieces.push(piece);
        }
    }

    /// Paints `line[part]`, whose letters stand at `places`, with its left end at `x0`.
    /// Only what lies inside `clip` is laid out.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &self,
        ui: &Ui,
        painter: &Painter,
        line: &str,
        part: Range<usize>,
        places: &Places,
        spans: &[Span],
        (x0, y): (f32, f32),
        clip: Rect,
        p: &Palette,
        spaces: bool,
    ) {
        let text = &line[part.clone()];
        let (left, right) = (clip.left() - x0, clip.right() - x0);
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
        let mut start = None;
        // A run of letters in one color, and the empty space before it.
        let (mut run, mut run_ink, mut gap) = (String::new(), p.ink, 0.0);
        let mut flush = |run: &mut String, ink: Color32, gap: &mut f32| {
            if !run.is_empty() {
                field::add_run(&mut job, run, *gap, &self.font, ink);
                run.clear();
                *gap = 0.0;
            }
        };
        for piece in &places.pieces {
            // The letters that can be seen: byte, start and end of each. A word is
            // drawn as a whole.
            let all: Vec<(usize, char, Place)> = match places.even {
                Some((cell, count)) => {
                    let from = ((left / cell).floor().max(0.0) as usize).min(count);
                    let to = ((right / cell).ceil().max(0.0) as usize).clamp(from, count);
                    text[from..to].bytes().enumerate().map(|(n, b)| (from + n, b as char, places.of(from + n))).collect()
                }
                None => {
                    let letters = text[piece.bytes.clone()].char_indices().zip(&places.all[piece.letters.clone()]);
                    let letters = letters.map(|((byte, c), p)| (piece.bytes.start + byte, c, *p));
                    let (a, b) = (|p: Place| p.from.min(p.to), |p: Place| p.from.max(p.to));
                    match piece.back {
                        true if places.all[piece.letters.clone()].iter().all(|p| b(*p) < left || a(*p) > right) => vec![],
                        true => letters.collect(),
                        false => letters.skip_while(|l| l.2.to < left).take_while(|l| l.2.from <= right).collect(),
                    }
                }
            };
            let Some(first) = all.first() else { continue };
            start = start.or(if piece.back { all.last().map(|l| l.2.to) } else { Some(first.2.from) });
            let mut next = spans.partition_point(|s| s.range.end <= part.start + first.0);
            for (at, c, place) in all {
                if c == '\t' {
                    flush(&mut run, run_ink, &mut gap);
                    gap += place.to - place.from;
                    arrows.push((place.from, place.to));
                    continue;
                }
                let byte = part.start + at;
                while spans.get(next).is_some_and(|s| s.range.end <= byte) {
                    next += 1;
                }
                let color = spans.get(next).filter(|s| s.range.start <= byte).map_or(p.ink, |s| ink(s.tok));
                let (show, color) = match c {
                    ' ' if spaces => ('·', faint),
                    // The letters of a word are joined, so they can't have several colors.
                    _ if piece.back => (order::turned(c), if run.is_empty() { color } else { run_ink }),
                    _ => (c, color),
                };
                let alone = !piece.back && order::runs_back(c);
                if color != run_ink || alone {
                    flush(&mut run, run_ink, &mut gap);
                    run_ink = color;
                }
                run.push(show);
                if alone {
                    flush(&mut run, run_ink, &mut gap);
                }
            }
            flush(&mut run, run_ink, &mut gap);
        }
        if !job.text.is_empty() {
            let g = ui.fonts_mut(|f| f.layout_job(job));
            let top = y + (self.row - g.size().y) / 2.0;
            painter.galley(pos2(x0 + start.unwrap_or_default(), top), g, p.ink);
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
    use crate::text::places::TOUCH;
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

    /// Draws one frame, and tells which signs were painted where, from left to right.
    fn painted(ctx: &egui::Context, add: impl FnMut(&mut Ui)) -> Vec<(char, f32, f32)> {
        let mut all = vec![];
        for s in crate::testing::draw(ctx, egui::RawInput::default(), add).shapes {
            let egui::Shape::Text(t) = s.shape else { continue };
            for r in &t.galley.rows {
                let signs = r.glyphs.iter().filter(|g| g.advance_width > 0.0);
                all.extend(signs.map(|g| (g.chr, t.pos.x + r.pos.x + g.pos.x, g.advance_width)));
            }
        }
        all.sort_by(|a, b| a.1.total_cmp(&b.1));
        all
    }

    /// What is marked, selected or clicked has to be where the letters are drawn, however
    /// much the desktop enlarges them, and whatever fonts the system has.
    #[test]
    fn places_and_letters_agree() {
        let long = "many letters in one line ".repeat(20);
        let mut texts: Vec<String> = [
            "plain text",
            &long,
            "äöü → ß",
            "e\u{301}te\u{301}",
            "漢字 x",
            "கொடு கை",
            "কোথায় কে",
            "हिन्दी में क्षेत्र",
            "a\tb\t\tc",
            "",
            "مرحبا بالعالم",
            "<b>مرحبا</b> and more",
            "say שלום עולם now",
            "שָׁלוֹם (עולם) 42",
            "عمر ٤٢ سنة، ۱۲۳",
            "می\u{200c}خواهم\tלא\t",
            "אb\u{202e}cד",
        ]
        .map(String::from)
        .into();
        // Too long to be measured as a whole.
        texts.push("x = שלום, 漢; ".repeat(400));
        let mut dice = crate::testing::random(3);
        let some: Vec<char> = "ab 1٢،.(<\"\t\u{5b8}\u{200f}שלםمرحبلای\u{200c}é漢-".chars().collect();
        texts.extend((0..crate::testing::rounds(60)).map(|_| (0..dice(16)).map(|_| some[dice(some.len())]).collect()));
        for fonts in [false, true] {
            let ctx = egui::Context::default();
            crate::theme::begin(&ctx);
            if fonts {
                ctx.add_font_provider(std::sync::Arc::new(egui_system_font_provider::SystemFontProvider::new()));
            }
            for scale in [1.0, 1.25, 1.5, 2.0] {
                // The scale counts from the next frame on.
                ctx.set_pixels_per_point(scale);
                crate::testing::draw(&ctx, egui::RawInput::default(), |_| {});
                for size in [8.0, 13.0, 17.0] {
                    for s in &texts {
                        let case = format!("{scale} × {size}, fonts {fonts}, {:?}", s.chars().take(60).collect::<String>());
                        // The whole row, and a part of it as in a window that is scrolled.
                        for part in [None, Some(0.4)] {
                            if part.is_none() && s.len() > EXACT {
                                continue;
                            }
                            let mut found = None;
                            let shown = painted(&ctx, |ui| {
                                let m = Metrics::new(ui, size, 4);
                                let p = m.places(ui, s);
                                let clip = part.map_or((0.0, p.width + 1.0), |x| (x * p.width, x * p.width + 300.0));
                                let all = Rect::from_min_max(pos2(clip.0, 0.0), pos2(clip.1, 100.0));
                                let painter = ui.painter().with_clip_rect(all);
                                m.paint(ui, &painter, s, 0..s.len(), &p, &[], (0.0, 0.0), all, crate::theme::palette(false), false);
                                found = Some((p, clip));
                            });
                            let (places, clip) = found.unwrap();
                            // The fonts of a system move some letters towards each other.
                            let off = if fonts { 1.0 + size * 0.2 } else { 1.0 };
                            check(s, &places, &shown, clip, off, &case);
                        }
                    }
                }
            }
        }
    }

    /// Signs may be painted `off` their places by this much.
    fn check(s: &str, places: &Places, shown: &[(char, f32, f32)], clip: (f32, f32), off: f32, case: &str) {
        let letters: Vec<char> = s.chars().collect();
        let n = letters.len();
        assert_eq!(places.count(), n, "{case}");
        // Together the letters cover the row without a gap.
        let all = places.spans(0..n);
        assert!(all.len() <= 1 && all.iter().all(|a| a.0.abs() < 0.1 && (a.1 - places.width).abs() < 0.1), "{case}: {all:?}");
        // Every sign is painted at the place of its letter, and no letter is left out.
        // Letters without room of their own share the place of the one before.
        let ends = |p: &Place| (p.from.min(p.to), p.from.max(p.to));
        let room = |i: usize| places.of(i).from != places.of(i).to;
        let shared = |i: usize| i..(i + 1..n).find(|k| room(*k)).unwrap_or(n);
        let real = (0..n).filter(|i| room(*i) && letters[*i] != '\t');
        let mut own: Vec<(Range<usize>, Place)> = real.map(|i| (shared(i), places.of(i))).collect();
        own.sort_by(|a, b| ends(&a.1).0.total_cmp(&ends(&b.1).0));
        let mut seen = vec![false; own.len()];
        for (sign, x, wide) in shown {
            // Where letters are very narrow, more than one place can be meant.
            let first = own.partition_point(|l| ends(&l.1).1 < x + wide - off);
            let near = (first..own.len()).take_while(|k| ends(&own[*k].1).0 <= x + off);
            let named = |k: &usize| {
                let (these, p) = &own[*k];
                letters[these.clone()].iter().any(|c| *sign == if p.back { order::turned(*c) } else { *c })
            };
            let fits: Vec<usize> = near.filter(named).collect();
            let Some(at) = fits.iter().find(|k| !seen[**k]).or(fits.first()) else {
                panic!("{case}: “{sign}” is at {x} + {wide}, where {:?} should be", own.get(first));
            };
            seen[*at] = true;
        }
        let inside = |p: &Place| ends(p).1 > clip.0 + 1.0 && ends(p).0 < clip.1 - 1.0;
        assert!(own.iter().zip(&seen).all(|(l, s)| *s || !inside(&l.1)), "{case}: a letter isn't painted");
        for i in 0..n {
            let p = places.of(i);
            // A click puts the cursor on the side of the letter where the mouse is.
            if p.from != p.to {
                let (first, second) = (p.from + (p.to - p.from) * 0.3, p.from + (p.to - p.from) * 0.7);
                let same = |a: f32, b: f32| (a - b).abs() < TOUCH;
                assert_eq!(places.gap_at(first), i, "{case} {i}");
                assert!(same(places.cursor(i, Some(first)), p.from), "{case} {i}");
                assert!(same(places.cursor(places.gap_at(second), Some(second)), p.to), "{case} {i}");
            }
            // Whatever changed can be seen, at least at the letter before.
            let own = places.spans(i..i + 1);
            assert!(own.len() == 1 && (own[0].1 > own[0].0 || !(0..i).any(room)), "{case} {i}: {own:?}");
            // For long texts this takes too long.
            if n > 1000 && i > 100 {
                break;
            }
        }
    }

    #[test]
    fn tabs_lead_to_the_next_stop() {
        let ctx = egui::Context::default();
        crate::theme::begin(&ctx);
        painted(&ctx, |ui| {
            let m = Metrics::new(ui, 13.0, 4);
            assert_eq!(m.places(ui, "a\tb").cursor(2, None), m.cell * 4.0);
            assert_eq!(m.places(ui, "abcd\tb").cursor(5, None), m.cell * 8.0);
        });
    }

    /// With the keyboard the cursor walks from one end of a word to the other.
    #[test]
    fn the_cursor_follows_the_direction() {
        let ctx = egui::Context::default();
        crate::theme::begin(&ctx);
        painted(&ctx, |ui| {
            let m = Metrics::new(ui, 13.0, 4);
            let p = m.places(ui, "ab שלום cd");
            let at: Vec<i32> = (0..=10).map(|n| (p.cursor(n, None) / m.cell).round() as i32).collect();
            assert_eq!(at, [0, 1, 2, 7, 6, 5, 4, 3, 8, 9, 10]);
            // Where the direction changes, the mouse decides.
            assert_eq!([2.9, 7.1].map(|x| p.cursor(p.gap_at(x * m.cell), Some(x * m.cell)) / m.cell).map(|x| x.round() as i32), [3, 7]);
            let cells = |r: Range<usize>| p.spans(r).iter().map(|s| [s.0, s.1].map(|x| (x / m.cell).round() as i32)).collect::<Vec<_>>();
            assert_eq!(cells(3..5), [[5, 7]]);
            assert_eq!(cells(1..5), [[1, 3], [5, 7]]);
        });
    }
}
