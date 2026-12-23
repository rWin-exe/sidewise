//! Compares two texts line by line and marks what differs inside a line.
//!
//! Equal lines are matched first. Inside a changed block, similar lines are then
//! paired by a cost table, and each pair is compared piece by piece.
use super::runs::{Effort, MAX_COMPARE_AREA, Run, match_runs};
use super::syntax::{Span, Tok};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;

/// Longest line, in pieces, that is still compared piece by piece.
pub const MAX_PIECES: usize = 1500;
/// Farthest a block is moved to a tidier place, in lines.
const MAX_SLIDE: usize = 200;
/// Fewest words that make a block count as moved.
const MIN_MOVED: usize = 6;

/// What a newer text did to an older one. Of two texts the right one is newer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Changed,
    New,
    Missing,
}

impl Kind {
    pub fn of(old: &Range<usize>, new: &Range<usize>) -> Kind {
        match (old.is_empty(), new.is_empty()) {
            (true, _) => Kind::New,
            (_, true) => Kind::Missing,
            _ => Kind::Changed,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Detail {
    Line,
    Word,
    Symbol,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub ignore_spaces: bool,
    pub ignore_case: bool,
    pub ignore_comments: bool,
    pub ignore_breaks: bool,
    pub similar_lines: bool,
    pub detail: Detail,
}

impl Default for Rules {
    fn default() -> Self {
        Rules {
            ignore_spaces: false,
            ignore_case: false,
            ignore_comments: false,
            ignore_breaks: false,
            similar_lines: true,
            detail: Detail::Symbol,
        }
    }
}

impl Rules {
    pub fn ignores_anything(&self) -> bool {
        self.ignore_spaces || self.ignore_case || self.ignore_comments || self.ignore_breaks
    }
}

#[derive(Clone, Debug)]
pub struct Block {
    pub kind: Kind,
    pub a: Range<usize>,
    pub b: Range<usize>,
    /// A difference the current rules say not to count.
    pub ignored: bool,
    /// The same text exists elsewhere on the other side.
    pub moved: bool,
}

#[derive(Clone, Default, Debug)]
pub struct Diff {
    pub blocks: Vec<Block>,
    /// The line shown next to a changed line, or none when it has no partner.
    partner: [HashMap<usize, Option<usize>>; 2],
}

#[derive(Clone, Copy)]
pub struct Side<'a> {
    pub lines: &'a [String],
    pub spans: &'a [Vec<Span>],
}

impl<'a> Side<'a> {
    fn spans_at(&self, line: usize) -> &'a [Span] {
        self.spans.get(line).map_or(&[], |v| v)
    }
}

/// A quick, well-mixing hash; the texts are not hostile and 64 bits are plenty.
pub fn hash_text(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ s.len() as u64;
    for c in s.as_bytes().chunks(8) {
        let mut w = [0u8; 8];
        w[..c.len()].copy_from_slice(c);
        h = mix(h, u64::from_le_bytes(w));
    }
    h ^ h >> 29
}

pub fn mix(h: u64, v: u64) -> u64 {
    (h.rotate_left(23) ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

/// Cuts a line into words, runs of spaces and single other characters.
pub fn tokens(s: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let class = |c: char| {
        if c.is_whitespace() {
            1
        } else if c.is_alphanumeric() || c == '_' {
            2
        } else {
            0
        }
    };
    let mut at = 0;
    std::iter::from_fn(move || {
        let mut it = s[at..].chars();
        let first = it.next()?;
        let k = class(first);
        let mut end = at + first.len_utf8();
        if k != 0 {
            for c in it.take_while(|c| class(*c) == k) {
                end += c.len_utf8();
            }
        }
        let r = at..end;
        at = end;
        Some(r)
    })
}

fn is_space(t: &str) -> bool {
    t.starts_with(char::is_whitespace)
}

fn text_hash(s: &str, rules: &Rules) -> u64 {
    if rules.ignore_case && !s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()) {
        hash_text(&s.to_lowercase())
    } else {
        hash_text(s)
    }
}

/// Tells for places in rising order whether they lie inside a comment.
struct Comments<'a> {
    spans: &'a [Span],
    next: usize,
}

impl Comments<'_> {
    fn covers(&mut self, r: &Range<usize>) -> bool {
        while self.spans.get(self.next).is_some_and(|s| s.range.end < r.end) {
            self.next += 1;
        }
        self.spans.get(self.next).is_some_and(|s| s.tok == Tok::Comment && s.range.start <= r.start)
    }
}

/// The pieces of a line that count under the rules: place, hash, is it a space.
/// The flag tells whether a comment was left out.
fn counted(line: &str, spans: &[Span], rules: &Rules) -> (Vec<(Range<usize>, u64, bool)>, bool) {
    let mut comments = Comments { spans, next: 0 };
    let mut out = Vec::new();
    let mut had_comment = false;
    for r in tokens(line) {
        if rules.ignore_comments && comments.covers(&r) {
            had_comment = true;
            continue;
        }
        let t = &line[r.clone()];
        let space = is_space(t);
        if !(space && rules.ignore_spaces) {
            out.push((r, text_hash(t, rules), space));
        }
    }
    // Dropping a trailing comment must not leave the space before it behind.
    if had_comment {
        while out.last().is_some_and(|t| t.2) {
            out.pop();
        }
    }
    (out, had_comment)
}

/// What decides whether two lines are equal.
struct Key {
    hash: u64,
    /// Nothing but spaces and, if ignored, comments.
    blank: bool,
    had_comment: bool,
}

fn key(line: &str, spans: &[Span], rules: &Rules) -> Key {
    if !(rules.ignore_spaces || rules.ignore_case || rules.ignore_comments) {
        return Key { hash: hash_text(line), blank: line.trim_start().is_empty(), had_comment: false };
    }
    let (parts, had_comment) = counted(line, spans, rules);
    let hash = parts.iter().fold(7, |h, p| mix(h, p.1));
    Key { hash, blank: parts.iter().all(|p| p.2), had_comment }
}

/// A line prepared for the cost table.
struct Weighed {
    hash: u64,
    words: u64,
    word_cost: i64,
    space_cost: i64,
    /// Up to four words from each end, sorted.
    sample: Vec<u64>,
}

fn weigh(line: &str, spans: &[Span], rules: &Rules) -> Weighed {
    let (parts, _) = counted(line, spans, rules);
    let mut sample: Vec<u64> = parts.iter().filter(|p| !p.2).map(|p| p.1).collect();
    let words = sample.len();
    let word_hash = sample.iter().fold(7, |h, v| mix(h, *v));
    if words > 8 {
        sample.drain(4..words - 4);
    }
    sample.sort_unstable();
    Weighed {
        hash: parts.iter().fold(7, |h, p| mix(h, p.1)),
        words: word_hash,
        word_cost: words as i64 * 16,
        space_cost: (parts.len() - words) as i64 * 8,
        sample,
    }
}

/// Cost of putting two lines next to each other, and whether they are alike:
/// 0 = the same, 1 = similar, 4 = unrelated.
fn pair_cost(a: &Weighed, b: &Weighed) -> (i64, u8) {
    let words = a.word_cost + b.word_cost;
    let spaces = a.space_cost + b.space_cost;
    let total = words + spaces;
    if a.hash == b.hash {
        return (-48 - total, 0);
    }
    let cost = if a.words == b.words {
        spaces - words
    } else {
        let (mut i, mut j, mut common) = (0, 0, 0i64);
        while i < a.sample.len() && j < b.sample.len() {
            match a.sample[i].cmp(&b.sample[j]) {
                std::cmp::Ordering::Equal => {
                    common += 1;
                    i += 1;
                    j += 1;
                }
                std::cmp::Ordering::Less => i += 1,
                std::cmp::Ordering::Greater => j += 1,
            }
        }
        if common == 0 {
            return (total, 4);
        }
        let share = a.word_cost.min(b.word_cost) * common * 2 / total;
        total - (share * 2 + 4) / 8 * 8
    };
    (cost, if cost < total { 1 } else { 4 })
}

/// Pairs the lines of a changed area by the cheapest route through the table.
fn pair_lines(a: &[Weighed], b: &[Weighed], effort: &Effort) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    const UP: u8 = 2;
    const LEFT: u8 = 3;
    const SWITCH: i64 = 16;
    let w = m + 1;
    let mut tag = vec![0u8; (n + 1) * w];
    let gap = |l: &Weighed| l.word_cost + l.space_cost + 8;
    let mut row: Vec<i64> = vec![0; w];
    for j in 1..=m {
        row[j] = row[j - 1] + gap(&b[j - 1]);
        tag[j] = LEFT;
    }
    for i in 1..=n {
        if effort.stopped() {
            return vec![];
        }
        let mut diag = row[0];
        row[0] += gap(&a[i - 1]);
        tag[i * w] = UP;
        for j in 1..=m {
            let up_from = row[j];
            let (c, alike) = pair_cost(&a[i - 1], &b[j - 1]);
            let mut d = diag + c;
            if (tag[(i - 1) * w + j - 1] == 0) != (alike == 0) {
                d += SWITCH;
            }
            let mut up = up_from + gap(&a[i - 1]);
            if tag[(i - 1) * w + j] == 0 {
                up += SWITCH;
            }
            let mut left = row[j - 1] + gap(&b[j - 1]);
            if tag[i * w + j - 1] == 0 {
                left += SWITCH;
            }
            let (cost, t) = if up < d && up < left {
                (up, UP)
            } else if left < d {
                (left, LEFT)
            } else {
                (d, alike)
            };
            diag = up_from;
            row[j] = cost;
            tag[i * w + j] = t;
        }
    }
    let (mut i, mut j) = (n, m);
    let mut out = Vec::new();
    while i > 0 && j > 0 {
        match tag[i * w + j] {
            UP => i -= 1,
            LEFT => j -= 1,
            _ => {
                i -= 1;
                j -= 1;
                out.push((i, j));
            }
        }
    }
    out.reverse();
    out
}

/// Compares two texts to be read: changes with nothing but blank lines between
/// them count as one.
pub fn compare(a: Side, b: Side, rules: &Rules, effort: &mut Effort) -> Diff {
    compare_by(a, b, rules, effort, |k| !k.blank)
}

/// Compares two texts to be merged: every change stands for itself, because the
/// one below the blank line may be somebody else's.
pub fn compare_to_merge(a: Side, b: Side, rules: &Rules, effort: &mut Effort) -> Diff {
    compare_by(a, b, rules, effort, |_| true)
}

/// `parts` tells which lines can keep two changes apart when they are equal.
fn compare_by(a: Side, b: Side, rules: &Rules, effort: &mut Effort, parts: impl Fn(&Key) -> bool) -> Diff {
    let keys = |s: &Side| -> Vec<Key> { s.lines.iter().enumerate().map(|(i, l)| key(l, s.spans_at(i), rules)).collect() };
    let (ka, kb) = (keys(&a), keys(&b));
    let ha: Vec<u64> = ka.iter().map(|k| k.hash).collect();
    let hb: Vec<u64> = kb.iter().map(|k| k.hash).collect();
    let strong: Vec<bool> = ka.iter().map(parts).collect();
    let mut runs = match_runs(&ha, &hb, &strong, effort);
    runs.push((ha.len(), hb.len(), 0));
    slide(&mut runs, &ha, &hb, a.lines, b.lines);

    let mut out = Diff::default();
    let (mut pa, mut pb) = (0, 0);
    for (i, j, k) in runs {
        if i > pa || j > pb {
            let (ra, rb) = (pa..i, pb..j);
            let kind = Kind::of(&ra, &rb);
            let ignored = is_ignored((&a, &ka, &ra), (&b, &kb, &rb), rules);
            if kind == Kind::Changed && !ignored {
                out.pair((&a, &ra), (&b, &rb), rules, effort);
            }
            out.blocks.push(Block { kind, a: ra, b: rb, ignored, moved: false });
        }
        pa = i + k;
        pb = j + k;
    }
    find_moved(&mut out.blocks, &a, &b, rules);
    out
}

impl Diff {
    fn pair(&mut self, (a, ra): (&Side, &Range<usize>), (b, rb): (&Side, &Range<usize>), rules: &Rules, effort: &mut Effort) {
        let (n, m) = (ra.len(), rb.len());
        self.partner[0].extend(ra.clone().map(|l| (l, None)));
        self.partner[1].extend(rb.clone().map(|l| (l, None)));
        // A single pair of lines needs no table, and huge blocks get none.
        let table = rules.similar_lines && n * m > 1 && n.max(m) <= MAX_COMPARE_AREA && n * m <= effort.pairs;
        let pairs: Vec<(usize, usize)> = if table {
            effort.pairs -= n * m;
            let list =
                |s: &Side, r: &Range<usize>| -> Vec<Weighed> { r.clone().map(|l| weigh(&s.lines[l], s.spans_at(l), rules)).collect() };
            pair_lines(&list(a, ra), &list(b, rb), effort)
        } else {
            (0..n.min(m)).map(|x| (x, x)).collect()
        };
        for (x, y) in pairs {
            self.partner[0].insert(ra.start + x, Some(rb.start + y));
            self.partner[1].insert(rb.start + y, Some(ra.start + x));
        }
    }

    /// The parts of a line that differ from its partner, as byte ranges.
    /// `side` is 0 for the left text and 1 for the right one.
    pub fn marks(&self, a: Side, b: Side, side: usize, line: usize, rules: &Rules) -> Vec<Range<usize>> {
        if rules.detail == Detail::Line {
            return vec![];
        }
        match self.partner[side].get(&line) {
            None => vec![],
            Some(None) => vec![inked(&if side == 0 { a } else { b }.lines[line])],
            Some(Some(other)) => {
                let (x, y) = if side == 0 { (line, *other) } else { (*other, line) };
                let both = mark_line((&a.lines[x], a.spans_at(x)), (&b.lines[y], b.spans_at(y)), rules);
                if side == 0 { both.0 } else { both.1 }
            }
        }
    }
}

/// A line without the space around its text.
fn inked(s: &str) -> Range<usize> {
    let end = s.trim_end().len();
    (s.len() - s.trim_start().len()).min(end)..end
}

type Marks = Vec<Range<usize>>;

fn mark_line((a, sa): (&str, &[Span]), (b, sb): (&str, &[Span]), rules: &Rules) -> (Marks, Marks) {
    let pieces = |line: &str, spans: &[Span]| -> Vec<(Range<usize>, u64, bool)> {
        if rules.detail == Detail::Word {
            return counted(line, spans, rules).0;
        }
        let mut comments = Comments { spans, next: 0 };
        line.char_indices()
            .map(|(i, c)| (i..i + c.len_utf8(), c))
            .filter(|(r, _)| !(rules.ignore_comments && comments.covers(r)))
            .filter(|(_, c)| !(rules.ignore_spaces && c.is_whitespace()))
            .map(|(r, c)| {
                let same = if rules.ignore_case { c.to_lowercase().fold(0, |h, c| h << 21 | c as u64) } else { c as u64 };
                (r, same, c.is_whitespace())
            })
            .collect()
    };
    let (pa, pb) = (pieces(a, sa), pieces(b, sb));
    if pa.len() > MAX_PIECES || pb.len() > MAX_PIECES {
        return (vec![0..a.len()], vec![0..b.len()]);
    }
    let ha: Vec<u64> = pa.iter().map(|p| p.1).collect();
    let hb: Vec<u64> = pb.iter().map(|p| p.1).collect();
    let strong: Vec<bool> = pa.iter().map(|p| !p.2).collect();
    let (mut ma, mut mb) = (vec![false; pa.len()], vec![false; pb.len()]);
    for (i, j, k) in match_runs(&ha, &hb, &strong, &mut Effort { steps: 2_000_000, ..Effort::default() }) {
        ma[i..i + k].fill(true);
        mb[j..j + k].fill(true);
    }
    let open = |p: &[(Range<usize>, u64, bool)], hit: &[bool]| {
        let mut out: Marks = Vec::new();
        for (r, _) in p.iter().zip(hit).filter(|x| !x.1).map(|((r, ..), h)| (r, h)) {
            match out.last_mut() {
                Some(l) if l.end == r.start => l.end = r.end,
                _ => out.push(r.clone()),
            }
        }
        out
    };
    (open(&pa, &ma), open(&pb, &mb))
}

/// An added or removed block can often move up or down a few lines and mean the
/// same. Put it where it starts and ends at the least indented lines, so that it
/// covers a whole function and not the end of one and the start of the next.
fn slide(runs: &mut Vec<Run>, ha: &[u64], hb: &[u64], ta: &[String], tb: &[String]) {
    runs.insert(0, (0, 0, 0));
    for n in 1..runs.len() {
        let (p, q) = (runs[n - 1], runs[n]);
        let (a, b) = (p.0 + p.2..q.0, p.1 + p.2..q.1);
        let (h, t, r) = match (a.is_empty(), b.is_empty()) {
            (false, true) => (ha, ta, a),
            (true, false) => (hb, tb, b),
            _ => continue,
        };
        // Runs keep one line at least, or two blocks would become one. Only the
        // ends of the text have no other block behind them. The same change must
        // not end up in two places when texts with other changes are compared.
        let above = p.2 - (p.2 > 0 && (p.0, p.1) != (0, 0)) as usize;
        let below = q.2 - (q.2 > 0 && (q.0 + q.2, q.1 + q.2) != (ha.len(), hb.len())) as usize;
        let up = (1..=above.min(MAX_SLIDE)).take_while(|d| h[r.start - d] == h[r.end - d]).count() as isize;
        let down = (0..below.min(MAX_SLIDE)).take_while(|d| h[r.start + d] == h[r.end + d]).count() as isize;
        let indent = |at: usize| t[at..].iter().take(20).find(|s| !s.trim_start().is_empty()).map_or(0, |s| s.len() - s.trim_start().len());
        let at = |base: usize, d: isize| (base as isize + d) as usize;
        let best = (-up..=down).min_by_key(|d| (indent(at(r.start, *d)) + indent(at(r.end, *d)), -d)).unwrap_or(0);
        runs[n - 1].2 = at(p.2, best);
        runs[n] = (at(q.0, best), at(q.1, best), at(q.2, -best));
    }
}

type Part<'a, 'b> = (&'a Side<'b>, &'a [Key], &'a Range<usize>);

fn is_ignored((a, ka, ra): Part, (b, kb, rb): Part, rules: &Rules) -> bool {
    if rules.ignore_breaks {
        let words = |s: &Side, r: &Range<usize>| -> Vec<u64> {
            r.clone().flat_map(|l| counted(&s.lines[l], s.spans_at(l), rules).0).filter(|p| !p.2).map(|p| p.1).collect()
        };
        if words(a, ra) == words(b, rb) {
            return true;
        }
    }
    // Lines that only held a comment vanish entirely.
    let all = || ka[ra.clone()].iter().chain(&kb[rb.clone()]);
    rules.ignore_comments && all().all(|k| k.blank) && all().any(|k| k.had_comment)
}

fn find_moved(blocks: &mut [Block], a: &Side, b: &Side, rules: &Rules) {
    let key = |s: &Side, r: &Range<usize>| -> Option<u64> {
        let (mut h, mut words) = (7, 0);
        for l in r.clone() {
            for p in counted(&s.lines[l], s.spans_at(l), rules).0.iter().filter(|p| !p.2) {
                h = mix(h, p.1);
                words += 1;
            }
        }
        (words >= MIN_MOVED).then_some(h)
    };
    let mut left: HashMap<u64, usize> = HashMap::new();
    for (i, k) in blocks.iter().enumerate().filter(|(_, k)| k.kind == Kind::Missing && !k.ignored) {
        if let Some(h) = key(a, &k.a) {
            left.insert(h, i);
        }
    }
    if left.is_empty() {
        return;
    }
    for j in 0..blocks.len() {
        if blocks[j].kind == Kind::New
            && !blocks[j].ignored
            && let Some(i) = key(b, &blocks[j].b).and_then(|k| left.remove(&k))
        {
            blocks[i].moved = true;
            blocks[j].moved = true;
        }
    }
}

/// One change across two or three texts, as line ranges of each text.
#[derive(Clone, Debug)]
pub struct Region {
    pub r: [Range<usize>; 3],
    /// Which outer side differs from the middle (three texts only).
    pub changed: [bool; 2],
    pub conflict: bool,
    pub ignored: bool,
    pub moved: bool,
    /// The merged text in the middle doesn't hold this change yet (three texts
    /// only).
    pub open: bool,
}

impl Region {
    /// What happened between a pair of sides: 0 for the first two, 1 for the
    /// last two of three texts.
    ///
    /// With three texts the outer ones are newer than the original in the middle.
    /// Once their change was merged, or decided against, it is the other way
    /// round: now the middle has something the outer side doesn't know.
    pub fn kind(&self, pair: usize, three: bool) -> Kind {
        let (mid, outer) = (&self.r[1], &self.r[pair * 2]);
        if three && self.open { Kind::of(mid, outer) } else { Kind::of(outer, mid) }
    }
}

/// Whether two ranges have something in common. An empty one stands between two
/// lines and meets everything that reaches this place.
pub fn meets(a: &Range<usize>, b: &Range<usize>) -> bool {
    if a.is_empty() || b.is_empty() { a.start <= b.end && b.start <= a.end } else { a.start < b.end && b.start < a.end }
}

pub fn regions2(d: &Diff) -> Vec<Region> {
    let region = |b: &Block| Region {
        r: [b.a.clone(), b.b.clone(), 0..0],
        changed: [true, false],
        conflict: false,
        ignored: b.ignored,
        moved: b.moved,
        open: true,
    };
    d.blocks.iter().map(region).collect()
}

/// Joins the two comparisons with the middle text into shared regions.
/// `left` compares left with middle and `right` compares middle with right.
pub fn regions3(left: &Diff, right: &Diff, l: &[String], r: &[String]) -> Vec<Region> {
    let (lb, rb) = (&left.blocks, &right.blocks);
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < lb.len() || j < rb.len() {
        let (i0, j0) = (i, j);
        let ls = lb.get(i).map_or(usize::MAX, |b| b.b.start);
        let rs = rb.get(j).map_or(usize::MAX, |b| b.a.start);
        let mut c = if ls <= rs {
            i += 1;
            lb[i - 1].b.clone()
        } else {
            j += 1;
            rb[j - 1].a.clone()
        };
        loop {
            let meets = |n: &Range<usize>| if c.is_empty() || n.is_empty() { n.start <= c.end } else { n.start < c.end };
            if i < lb.len() && meets(&lb[i].b) {
                c.end = c.end.max(lb[i].b.end);
                i += 1;
            } else if j < rb.len() && meets(&rb[j].a) {
                c.end = c.end.max(rb[j].a.end);
                j += 1;
            } else {
                break;
            }
        }
        // The place in an outer text that lines up with a place in the middle.
        let to_l = |n: usize, p: usize| if n == 0 { p } else { lb[n - 1].a.end + p - lb[n - 1].b.end };
        let to_r = |n: usize, p: usize| if n == 0 { p } else { rb[n - 1].b.end + p - rb[n - 1].a.end };
        let lr = to_l(i0, c.start)..to_l(i, c.end);
        let rr = to_r(j0, c.start)..to_r(j, c.end);
        let lc = lb[i0..i].iter().any(|b| !b.ignored);
        let rc = rb[j0..j].iter().any(|b| !b.ignored);
        out.push(Region {
            conflict: lc && rc && l[lr.clone()] != r[rr.clone()],
            changed: [lc, rc],
            ignored: !lc && !rc,
            moved: false,
            open: lc || rc,
            r: [lr, c, rr],
        });
    }
    out
}

/// Equality test used by the folder comparison for text files.
pub fn same_text(a: &str, b: &str, rules: &Rules) -> bool {
    if a == b {
        return true;
    }
    if !(rules.ignore_spaces || rules.ignore_case || rules.ignore_breaks) {
        return false;
    }
    let norm = |s: &str| -> Vec<u64> {
        let mut v = Vec::new();
        for r in tokens(s) {
            let t = &s[r];
            if !is_space(t) {
                v.push(text_hash(t, rules));
                continue;
            }
            if !rules.ignore_breaks {
                v.extend(t.chars().filter(|c| *c == '\n').map(|_| 1u64));
            }
            if !rules.ignore_spaces {
                v.extend(t.chars().filter(|c| *c != '\n' && *c != '\r').map(|c| c as u64 + 2));
            }
        }
        v
    };
    norm(a) == norm(b)
}

#[cfg(test)]
mod tests {
    use super::super::syntax::{Highlight, Lang};
    use super::*;

    fn v(s: &str) -> Vec<String> {
        s.split('\n').map(String::from).collect()
    }

    struct Both {
        d: Diff,
        a: (Vec<String>, Highlight),
        b: (Vec<String>, Highlight),
        rules: Rules,
    }

    impl Both {
        fn marks(&self, side: usize, line: usize) -> Marks {
            let s = |x: &'_ (Vec<String>, Highlight)| -> (Vec<String>, Vec<Vec<Span>>) { (x.0.clone(), x.1.spans.clone()) };
            let (a, b) = (s(&self.a), s(&self.b));
            self.d.marks(Side { lines: &a.0, spans: &a.1 }, Side { lines: &b.0, spans: &b.1 }, side, line, &self.rules)
        }
        fn live(&self) -> usize {
            self.d.blocks.iter().filter(|b| !b.ignored).count()
        }
    }

    fn cmp(a: &str, b: &str, rules: &Rules) -> Both {
        let lang = Lang::named("C#").unwrap();
        let one = |s: &str| {
            let l = v(s);
            let h = Highlight::new(lang, &l);
            (l, h)
        };
        let (a, b) = (one(a), one(b));
        let d = compare(Side { lines: &a.0, spans: &a.1.spans }, Side { lines: &b.0, spans: &b.1.spans }, rules, &mut Effort::default());
        Both { d, a, b, rules: rules.clone() }
    }

    fn words() -> Rules {
        Rules { detail: Detail::Word, ..Rules::default() }
    }

    #[test]
    fn kinds() {
        let r = Rules::default();
        let d = cmp("a\nb\nc\nd", "a\nc\nx\nd", &r).d;
        assert_eq!(d.blocks.len(), 2);
        assert_eq!((d.blocks[0].kind, d.blocks[0].a.clone()), (Kind::Missing, 1..2));
        assert_eq!((d.blocks[1].kind, d.blocks[1].b.clone()), (Kind::New, 2..3));
        assert!(cmp("a\nb", "a\nb", &r).d.blocks.is_empty());
        assert_eq!(cmp("", "x", &r).d.blocks.len(), 1);
    }

    #[test]
    fn words_are_marked() {
        let c = cmp("int total = 1;", "int total = 25;", &words());
        assert_eq!((c.marks(0, 0), c.marks(1, 0)), (vec![12..13], vec![12..14]));
        let whole = Rules { detail: Detail::Line, ..Rules::default() };
        assert!(cmp("int a;", "int b;", &whole).marks(0, 0).is_empty());
    }

    #[test]
    fn letters_are_marked_by_default() {
        let c = cmp("Add(count)", "Add(amount)", &Rules::default());
        assert_eq!((c.marks(0, 0), c.marks(1, 0)), (vec![4..5], vec![4..6]));
        let r = Rules { ignore_case: true, ignore_spaces: true, ..Rules::default() };
        let c = cmp("ADD (x)", "add(y)", &r);
        assert_eq!((c.marks(0, 0), c.marks(1, 0)), (vec![5..6], vec![4..5]));
    }

    #[test]
    fn similar_lines_are_paired() {
        let c = cmp("return first + second;", "// new\n// more\nreturn first + third;", &words());
        assert_eq!(c.marks(0, 0), vec![15..21]);
        assert_eq!(c.marks(1, 2), vec![15..20]);
        assert_eq!(c.marks(1, 0), vec![0..6]);
        assert_eq!((c.d.partner[0][&0], c.d.partner[1][&0]), (Some(2), None));
    }

    #[test]
    fn ignore_rules() {
        let mut r = Rules::default();
        assert_eq!(cmp("a  b", "a b", &r).live(), 1);
        r.ignore_spaces = true;
        assert_eq!(cmp("a  b ", "a b", &r).live(), 0);
        assert_eq!(cmp("ab", "a b", &r).live(), 1);
        r.ignore_case = true;
        assert_eq!(cmp("Hello", "hELLO", &r).live(), 0);
        r = Rules { ignore_comments: true, ..Rules::default() };
        assert_eq!(cmp("x = 1; // one\n// gone\ny", "x = 1; // two\ny", &r).live(), 0);
        assert_eq!(cmp("x  = 1; // one", "x = 1; // one", &r).live(), 1);
        assert_eq!(cmp("a /* 1 */ b /* 2 */", "a /* 3 */ b /* 4 */", &r).live(), 0);
        r = Rules { ignore_breaks: true, ..Rules::default() };
        assert_eq!(cmp("f(a,\n  b)\n\nz", "f(a, b)\nz", &r).live(), 0);
        assert_eq!(cmp("f(a,\n  c)\nz", "f(a, b)\nz", &r).live(), 1);
    }

    #[test]
    fn folder_rules() {
        let mut r = Rules::default();
        assert!(!same_text("a\r\nb", "a\nB", &r));
        r.ignore_case = true;
        assert!(same_text("a\r\nb", "a\nB", &r));
        assert!(!same_text("a \nb", "a\nb", &r));
        r.ignore_spaces = true;
        assert!(same_text("a \nb", "a\nb", &r));
        assert!(!same_text("a\n\nb", "a\nb", &r));
        r.ignore_breaks = true;
        assert!(same_text("a\n\nb", "a\nb", &r));
    }

    #[test]
    fn blocks_cover_whole_functions() {
        let a = "class O\n{\n    void A()\n    {\n        x();\n    }\n\n    void B()\n    {\n        y();\n    }\n}";
        let b = "class O\n{\n    void A()\n    {\n        x();\n    }\n}";
        let d = cmp(a, b, &Rules::default()).d;
        assert_eq!((d.blocks.len(), d.blocks[0].a.clone(), d.blocks[0].b.clone()), (1, 6..11, 6..6));
        let d = cmp(b, a, &Rules::default()).d;
        assert_eq!((d.blocks[0].a.clone(), d.blocks[0].b.clone()), (6..6, 6..11));
    }

    #[test]
    fn moved_blocks() {
        let f = "fn a(x: int) {\n  go(x, 1);\n}";
        let rest = "one();\ntwo();\nthree();\nfour();\nfive();";
        let d = cmp(&format!("{f}\n{rest}"), &format!("{rest}\n{f}"), &Rules::default()).d;
        assert_eq!(d.blocks.iter().filter(|b| b.moved).count(), 2);
    }

    fn plain(a: &[String], b: &[String]) -> Diff {
        compare(Side { lines: a, spans: &[] }, Side { lines: b, spans: &[] }, &Rules::default(), &mut Effort::default())
    }

    #[test]
    fn three_way() {
        let (l, c, x) = (v("a\nL\nc\nd\ne\nsame"), v("a\nb\nc\nd\ne\nf"), v("a\nR\nc\nD\ne\nsame"));
        let g = regions3(&plain(&l, &c), &plain(&c, &x), &l, &x);
        assert_eq!(g.len(), 3);
        assert!(g[0].conflict);
        assert_eq!((g[1].conflict, g[1].changed, g[1].r[0].clone()), (false, [false, true], 3..4));
        assert_eq!((g[2].conflict, g[2].changed), (false, [true, true]));
        // What an outer text adds to the original is new, and what it lacks is missing.
        let (l, c, x) = (v("a\nadded\nb\nc"), v("a\nb\nc"), v("a\nb"));
        let mut g = regions3(&plain(&l, &c), &plain(&c, &x), &l, &x);
        assert_eq!((g[0].kind(0, true), g[1].kind(1, true)), (Kind::New, Kind::Missing));
        // Afterwards the merged text is the newer one.
        g.iter_mut().for_each(|r| r.open = false);
        assert_eq!((g[0].kind(0, true), g[1].kind(1, true)), (Kind::Missing, Kind::New));
    }

    /// Random files: everything outside the blocks must be equal, in order.
    #[test]
    fn random_files_line_up() {
        let mut rnd = crate::testing::random(12345);
        let check = |a: &[String], b: &[String]| {
            let d = plain(a, b);
            let (mut i, mut j) = (0, 0);
            for k in &d.blocks {
                assert_eq!(a[i..k.a.start], b[j..k.b.start]);
                (i, j) = (k.a.end, k.b.end);
            }
            assert_eq!(a[i..], b[j..]);
            d
        };
        for _ in 0..400 {
            let mut make = || -> Vec<String> { (0..rnd(40)).map(|_| ["", "a b", "c", "d e f", "x"][rnd(5)].to_string()).collect() };
            let (a, b, c) = (make(), make(), make());
            let (d1, d2) = (check(&a, &b), check(&b, &c));
            let (mut i, mut j, mut k) = (0, 0, 0);
            for g in regions3(&d1, &d2, &a, &c) {
                assert_eq!(a[i..g.r[0].start], b[j..g.r[1].start]);
                assert_eq!(b[j..g.r[1].start], c[k..g.r[2].start]);
                (i, j, k) = (g.r[0].end, g.r[1].end, g.r[2].end);
            }
            assert_eq!(a[i..], b[j..]);
            assert_eq!(b[j..], c[k..]);
        }
    }

    #[test]
    fn large_files_are_quick() {
        let a: Vec<String> = (0..100_000).map(|i| format!("line {} {}", i, i % 7)).collect();
        let mut b = a.clone();
        for i in (0..100_000).step_by(97) {
            b[i] = format!("changed {i}");
        }
        let t = std::time::Instant::now();
        assert_eq!(plain(&a, &b).blocks.len(), 100_000usize.div_ceil(97));
        // Two unrelated files: one big block, still without a long wait.
        let c: Vec<String> = (0..20_000).map(|i| format!("other {} {}", i % 900, i % 11)).collect();
        assert!(!plain(&a[..20_000], &c).blocks.is_empty());
        assert!(t.elapsed().as_secs() < 8, "{:?}", t.elapsed());
    }
}
