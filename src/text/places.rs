//! Where the letters of a row stand on screen, for marking, selecting and clicking.
use super::order::Piece;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Where a letter begins and where it is over. In Arabic and Hebrew it begins on the
/// right. Letters that share a sign with the one before have no room of their own.
#[derive(Clone, Copy, Default, Debug)]
pub struct Place {
    pub from: f32,
    pub to: f32,
    pub back: bool,
}

/// Where the letters of a row stand, seen from its left end.
pub struct Places {
    /// The width of each letter if they are all the same, and how many there are.
    pub even: Option<(f32, usize)>,
    /// Otherwise the place of each letter, and the pieces from left to right.
    pub all: Vec<Place>,
    pub pieces: Vec<Piece>,
    pub width: f32,
}

impl Places {
    pub fn count(&self) -> usize {
        self.even.map_or(self.all.len(), |e| e.1)
    }

    pub fn of(&self, n: usize) -> Place {
        match self.even {
            Some((cell, _)) => Place { from: n as f32 * cell, to: (n + 1) as f32 * cell, back: false },
            None => self.all[n],
        }
    }

    /// Where the cursor stands in front of a letter. Where the direction changes there
    /// are two such places; the one closer to `near` counts, for example to the mouse.
    pub fn cursor(&self, letter: usize, near: Option<f32>) -> f32 {
        let letter = letter.min(self.count());
        let before = letter.checked_sub(1).map(|n| self.of(n));
        let after = (letter < self.count()).then(|| self.of(letter));
        match (before, after) {
            (Some(b), Some(a)) => match near {
                Some(x) if (x - b.to).abs() < (x - a.from).abs() => b.to,
                None if b.back && !a.back => b.to,
                _ => a.from,
            },
            (Some(b), None) => b.to,
            (None, a) => a.map_or(0.0, |a| a.from),
        }
    }

    /// The gap between two letters that is closest to `x`.
    pub fn gap_at(&self, x: f32) -> usize {
        if let Some((cell, count)) = self.even {
            return ((x / cell).round().max(0.0) as usize).min(count);
        }
        // The letter at this place, or the closest one.
        let far = |p: &Place| (p.from.min(p.to) - x).max(x - p.from.max(p.to)).max(0.0);
        let real = self.all.iter().enumerate().filter(|(_, p)| p.from != p.to);
        let Some((n, p)) = real.min_by(|a, b| far(a.1).total_cmp(&far(b.1))) else { return self.count() };
        if (x - p.from).abs() < (x - p.to).abs() {
            return n;
        }
        // Signs that are put on a letter stay with it.
        n + 1 + self.all[n + 1..].iter().take_while(|q| q.from == q.to && (q.to - p.to).abs() < TOUCH).count()
    }

    /// The left and right ends of what these letters cover, from left to right. Letters
    /// that follow each other in the text can stand apart on screen.
    pub fn spans(&self, letters: Range<usize>) -> Vec<(f32, f32)> {
        let (from, to) = (letters.start.min(self.count()), letters.end.min(self.count()));
        if from >= to {
            return vec![];
        }
        // What has no room of its own shows at the letter it belongs to.
        let own = |n: usize| (0..=n).rev().map(|n| self.of(n)).find(|p| p.from != p.to).unwrap_or(self.of(n));
        if self.pieces.iter().all(|p| !p.back) {
            return vec![(own(from).from, self.of(to - 1).to)];
        }
        let mut all: Vec<(f32, f32)> = (from..to).map(own).map(|p| (p.from.min(p.to), p.from.max(p.to))).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut out = vec![];
        all.into_iter().for_each(|s| join(&mut out, s));
        out
    }
}

/// Which letters of a text these bytes are.
pub fn letters(text: &str, bytes: Range<usize>) -> Range<usize> {
    let from = text[..bytes.start].chars().count();
    from..from + text[bytes].chars().count()
}

/// Closer places are the same; sums of widths are never quite exact.
pub const TOUCH: f32 = 0.05;

/// Adds a span, and makes it one with the last if they touch.
pub fn join(spans: &mut Vec<(f32, f32)>, (a, b): (f32, f32)) {
    match spans.last_mut() {
        Some(last) if a <= last.1 + TOUCH && b >= last.0 - TOUCH => *last = (last.0.min(a), last.1.max(b)),
        _ => spans.push((a, b)),
    }
}

/// Which signs belong to which letter of a text that runs from left to right. Letters that
/// are put together, such as an "e" and its accent, share their signs, because these can
/// stand in any order: in Hindi some vowels are drawn before the letter they follow.
/// Usually there are as many signs as letters, some of them empty. If not, `alone` tells
/// how many a part of the text has by itself.
pub fn match_forth(text: &str, signs: usize, mut alone: impl FnMut(&str) -> usize) -> Vec<Range<usize>> {
    let usual = signs == text.chars().count();
    let mut out: Vec<Range<usize>> = vec![];
    let mut next = 0;
    for part in text.graphemes(true) {
        let letters = part.chars().count();
        let to = (next + if usual { letters } else { alone(part) }).min(signs);
        out.push(next..to);
        out.extend((1..letters).map(|_| to..to));
        next = to;
    }
    // Nothing that is drawn gets lost.
    if let Some(last) = out.iter_mut().rfind(|r| r.start < r.end) {
        last.end = signs;
    }
    out
}

/// Which sign belongs to which letter of a word that runs from right to left. The library
/// that draws tells the signs from left to right, each with the first letter it stands
/// for and its width, and adds empty ones for the rest. `None` if they don't stand in the
/// order of the letters, which happens when these come from several fonts.
pub fn match_back(letters: &[char], signs: &[(char, f32)]) -> Option<Vec<Option<usize>>> {
    let mut out = vec![None; letters.len()];
    let mut next = 0;
    for (k, (c, _)) in signs.iter().enumerate().rev().filter(|s| s.1.1 > 0.0) {
        let n = next + letters[next..].iter().position(|l| l == c)?;
        out[n] = Some(k);
        next = n + 1;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_their_signs() {
        let forth = |text: &str, signs: usize| match_forth(text, signs, |p| if p == "கொ" { 3 } else { p.chars().count() });
        assert_eq!(forth("abc", 3), [0..1, 1..2, 2..3]);
        assert_eq!(forth("e\u{301}x", 3), [0..2, 2..2, 2..3]);
        // The vowel of this syllable stands before its consonant.
        assert_eq!(forth("हिन", 3), [0..2, 2..2, 2..3]);
        // Two letters, three signs.
        assert_eq!(forth("கொக", 4), [0..3, 3..3, 3..4]);
        // Whatever the library does, nothing breaks.
        assert_eq!((forth("ab", 5), forth("abc", 1), forth("", 0)), (vec![0..1, 1..5], vec![0..1, 1..1, 1..1], vec![]));
        // From right to left, with empty signs behind the others.
        let back = |letters: &str, signs: &[(char, f32)]| match_back(&letters.chars().collect::<Vec<_>>(), signs);
        assert_eq!(back("אבג", &[('ג', 5.0), ('ב', 5.0), ('א', 5.0), ('ב', 0.0)]), Some(vec![Some(2), Some(1), Some(0)]));
        assert_eq!(back("לאב", &[('ב', 5.0), ('ל', 9.0)]), Some(vec![Some(1), None, Some(0)]));
        assert_eq!(back("אב", &[('א', 5.0), ('ב', 5.0)]), None);
    }

    #[test]
    fn spans_and_gaps() {
        let place = |from, to, back| Place { from, to, back };
        // "ab" and then two letters that run back, the first of them with a stroke.
        let all = vec![place(0., 5., false), place(5., 10., false), place(20., 15., true), place(15., 15., true), place(15., 10., true)];
        let back = Piece { letters: 2..5, bytes: 2..8, back: true };
        let p = Places { even: None, all, pieces: vec![back], width: 20.0 };
        assert_eq!(
            (p.spans(1..3), p.spans(0..5), p.spans(3..4), p.spans(2..2)),
            (vec![(5., 10.), (15., 20.)], vec![(0., 20.)], vec![(15., 20.)], vec![])
        );
        assert_eq!([-3.0, 2.0, 9.0, 11.0, 14.0, 16.0, 19.0, 30.0].map(|x| p.gap_at(x)), [0, 0, 2, 5, 4, 4, 2, 2]);
        assert_eq!((p.cursor(2, None), p.cursor(2, Some(9.0)), p.cursor(5, None), p.cursor(9, None)), (20.0, 10.0, 10.0, 10.0));
    }
}
