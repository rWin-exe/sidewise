//! In which order the letters of a line stand on screen. Arabic and Hebrew run from
//! right to left, also between words of other languages. Every line begins on the left
//! nevertheless, so that both sides of a comparison stay easy to compare.
use std::ops::Range;
use unicode_bidi::data_source::BidiMatchedOpeningBracket;
use unicode_bidi::{BidiClass, BidiDataSource, BidiInfo, HardcodedBidiData, Level};

/// Letters next to each other that run in one direction.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Piece {
    /// Which letters of the text they are, counted from its start.
    pub letters: Range<usize>,
    pub bytes: Range<usize>,
    /// From right to left. It's a single word then, or a single sign between words.
    pub back: bool,
}

impl Piece {
    /// What the library has to draw for it.
    pub fn shown(&self, text: &str) -> String {
        let letters = text[self.bytes.clone()].chars();
        if self.back { letters.map(turned).collect() } else { letters.collect() }
    }
}

/// Whether a letter belongs to a script that runs from right to left.
pub fn runs_back(c: char) -> bool {
    matches!(c as u32, 0x590..=0x8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFC | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
}

/// What a sign looks like in text that runs from right to left: brackets are turned.
pub fn turned(c: char) -> char {
    const PAIRS: [char; 12] = ['(', ')', '[', ']', '{', '}', '<', '>', '«', '»', '‹', '›'];
    PAIRS.iter().position(|p| *p == c).map_or(c, |n| PAIRS[n ^ 1])
}

/// The rules of Unicode for each letter, except for the invisible signs that force text
/// into another order. With them, code can be made to look like something it isn't.
struct Honest;

impl BidiDataSource for Honest {
    fn bidi_class(&self, c: char) -> BidiClass {
        use BidiClass::*;
        match HardcodedBidiData.bidi_class(c) {
            LRE | LRO | RLE | RLO | PDF | LRI | RLI | FSI | PDI => BN,
            other => other,
        }
    }

    fn bidi_matched_opening_bracket(&self, c: char) -> Option<BidiMatchedOpeningBracket> {
        HardcodedBidiData.bidi_matched_opening_bracket(c)
    }
}

/// The whole text as one piece that runs from left to right.
pub fn whole(text: &str) -> Piece {
    Piece { letters: 0..text.chars().count(), bytes: 0..text.len(), back: false }
}

/// The pieces of a line in the order in which they stand on screen, from left to right.
pub fn pieces(text: &str) -> Vec<Piece> {
    use BidiClass::{AL, BN, NSM, R};
    if !text.chars().any(runs_back) {
        return vec![whole(text)];
    }
    let starts: Vec<usize> = text.char_indices().map(|c| c.0).collect();
    let letter = |byte: usize| starts.partition_point(|s| *s < byte);
    let info = BidiInfo::new_with_data_source(&Honest, text, Some(Level::ltr()));
    let mut out: Vec<Piece> = vec![];
    for para in &info.paragraphs {
        let (levels, runs) = info.visual_runs(para, para.range.clone());
        for run in runs {
            if levels[run.start].is_ltr() {
                out.push(Piece { letters: letter(run.start)..letter(run.end), bytes: run, back: false });
                continue;
            }
            // The letters of a word are joined, so they have to be drawn together.
            let (first, mut in_word) = (out.len(), false);
            for (at, c) in text[run.clone()].char_indices() {
                let at = run.start + at;
                let end = at + c.len_utf8();
                let class = info.original_classes[at];
                let of_word = matches!(class, R | AL);
                match out[first..].last_mut() {
                    // Dots and strokes belong to the letter before.
                    Some(p) if matches!(class, NSM | BN) || (of_word && in_word) => {
                        p.bytes.end = end;
                        p.letters.end += 1;
                    }
                    _ => {
                        let n = letter(at);
                        out.push(Piece { letters: n..n + 1, bytes: at..end, back: true });
                        in_word = of_word;
                    }
                }
            }
            out[first..].reverse();
        }
    }
    out
}

/// Splits a text so that each letter for which `alone` holds is a part of its own.
pub fn parts(text: &str, alone: impl Fn(char) -> bool + Copy) -> impl Iterator<Item = &str> {
    let cut = move |p: &str| p.len() - p.chars().next_back().filter(|c| alone(*c)).map_or(0, char::len_utf8);
    text.split_inclusive(alone).flat_map(move |p| <[&str; 2]>::from(p.split_at(cut(p)))).filter(|p| !p.is_empty())
}

/// The pieces of a short text, cut so that each can be drawn by itself. In a path the
/// folders keep their places, and so do the names of two sides, whatever their language.
pub fn runs(text: &str, path: bool) -> Vec<Piece> {
    if !text.chars().any(runs_back) {
        return vec![whole(text)];
    }
    let (mut out, mut byte, mut letter) = (vec![], 0, 0);
    let mut add = |bytes: Range<usize>, letters: Range<usize>, back| out.push(Piece { letters, bytes, back });
    for name in text.split_inclusive(|c| path && matches!(c, '/' | '\\' | '–' | '·')) {
        for p in pieces(name) {
            if p.back {
                add(p.bytes.start + byte..p.bytes.end + byte, p.letters.start + letter..p.letters.end + letter, true);
                continue;
            }
            let (mut at, mut n) = (p.bytes.start + byte, p.letters.start + letter);
            for part in parts(&name[p.bytes], runs_back) {
                let count = part.chars().count();
                add(at..at + part.len(), n..n + count, false);
                (at, n) = (at + part.len(), n + count);
            }
        }
        byte += name.len();
        letter += name.chars().count();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::random;

    /// What stands on screen from left to right. Words are left as they are.
    fn seen(text: &str) -> Vec<String> {
        pieces(text).iter().map(|p| p.shown(text)).collect()
    }

    #[test]
    fn words_stand_where_they_are_read() {
        assert_eq!(seen("plain text"), ["plain text"]);
        assert_eq!(seen("äöü 漢字"), ["äöü 漢字"]);
        assert_eq!(seen("مرحبا بالعالم"), ["بالعالم", " ", "مرحبا"]);
        assert_eq!(seen("say שלום עולם now"), ["say ", "עולם", " ", "שלום", " now"]);
        // Tags, names and what ends a line stay where they are.
        assert_eq!(seen("<b>שלום</b>"), ["<b>", "שלום", "</b>"]);
        assert_eq!(seen("\"a\": \"שלום עולם\","), ["\"a\": \"", "עולם", " ", "שלום", "\","]);
        assert_eq!(seen("\tשלום\t(שלום עולם)\t"), ["\t", "שלום", "\t", "(", "עולם", " ", "שלום", ")", "\t"]);
        // Numbers run from left to right in every language.
        assert_eq!(seen("גיל 42 שנה"), ["שנה", " ", "42", " ", "גיל"]);
        assert_eq!(seen("عمر ٤٢ سنة"), ["سنة", " ", "٤٢", " ", "عمر"]);
        // Brackets open towards what they enclose.
        assert_eq!(seen("אב (גד) הו"), ["הו", " ", "(", "גד", ")", " ", "אב"]);
        // Vowels stay with their letter, and an invisible gap doesn't end a word.
        assert_eq!(seen("שָׁלוֹם"), ["שָׁלוֹם"]);
        assert_eq!(seen("می\u{200c}خواهم"), ["می\u{200c}خواهم"]);
        assert!(seen("").iter().all(|s| s.is_empty()));
    }

    #[test]
    fn names_keep_their_places() {
        let names = |text: &str| runs(text, true).iter().map(|p| p.shown(text)).collect::<Vec<_>>();
        assert_eq!(names("/home/new name.txt"), ["/home/new name.txt"]);
        // The folder comes first, and the numbers of a name follow its words.
        assert_eq!(names("/a/שלום עולם/אב 7.txt").concat(), "/a/עולם שלום/7 אב.txt");
        assert_eq!(names("C:\\שלום\\אב").concat(), "C:\\שלום\\אב");
        assert_eq!(names("שלום – אב").concat(), "שלום – אב");
        assert_eq!(names("٤٢"), ["٤", "٢"]);
        assert_eq!(parts("a\t\tbc\t", |c| c == '\t').collect::<Vec<_>>(), ["a", "\t", "\t", "bc", "\t"]);
    }

    /// Such signs can hide what a program really does ("Trojan Source").
    #[test]
    fn invisible_signs_change_nothing() {
        for sign in ['\u{202a}', '\u{202b}', '\u{202d}', '\u{202e}', '\u{202c}', '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}'] {
            let code = format!("if admin {sign}{{ begin(); }}{sign} // only");
            assert_eq!(seen(&code).concat(), code);
            let mixed = format!("{sign}a = {sign}\"שלום\"; b(c);{sign}");
            let without = |s: String| s.replace(sign, "");
            let shown: Vec<String> = seen(&mixed).into_iter().map(without).filter(|s| !s.is_empty()).collect();
            assert_eq!(shown.concat(), "a = \"שלום\"; b(c);", "{:x}", sign as u32);
        }
    }

    /// Every letter stands somewhere, and none stands twice.
    #[test]
    fn nothing_gets_lost() {
        let mut dice = random(7);
        let some: Vec<char> = "ab 1٢،.(<\"\t\u{5b8}\u{200f}\u{202e}\u{2029}שלםمرحبلای\u{200c}é漢😀-".chars().collect();
        for _ in 0..crate::testing::rounds(3000) {
            let text: String = (0..dice(14)).map(|_| some[dice(some.len())]).collect();
            let mut all = vec![pieces(&text), runs(&text, false), runs(&text, true)].swap_remove(dice(3));
            for p in &all {
                assert_eq!(text[p.bytes.clone()].chars().count(), p.letters.len(), "{text:?}");
                assert_eq!(text[..p.bytes.start].chars().count(), p.letters.start, "{text:?}");
            }
            all.sort_by_key(|p| p.letters.start);
            let mut next = 0;
            for p in all {
                assert_eq!(p.letters.start, next, "{text:?}");
                next = p.letters.end;
            }
            assert_eq!(next, text.chars().count(), "{text:?}");
        }
    }
}
