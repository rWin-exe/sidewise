//! A text file in memory: loading, safe saving, editing and undo.
use super::diff::hash_text;
use super::runs::{Effort, match_runs};
use super::trace::Trace;
use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, SystemTime};

/// Files above this size are refused instead of filling the memory.
const MAX_FILE: u64 = 512 << 20;
/// Binary files are shown up to this size.
const MAX_BINARY: u64 = 16 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Enc {
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// UTF-16 without the mark at the start that normally announces it.
    Utf16LeBare,
    Utf16BeBare,
    Windows1252,
}

/// Windows-1252 differs from Latin-1 only here. Codes without a character keep
/// their number, so every file survives being read and saved.
const WIN_1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–',
    '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

impl Enc {
    pub const ALL: [Enc; 5] = [Enc::Utf8, Enc::Utf8Bom, Enc::Utf16Le, Enc::Utf16Be, Enc::Windows1252];

    pub fn name(self) -> &'static str {
        match self {
            Enc::Utf8 => "UTF-8",
            Enc::Utf8Bom => "UTF-8 with BOM",
            Enc::Utf16Le | Enc::Utf16LeBare => "UTF-16 LE",
            Enc::Utf16Be | Enc::Utf16BeBare => "UTF-16 BE",
            Enc::Windows1252 => "Windows-1252",
        }
    }

    /// The bytes of a text, or `None` when a character has no place in it.
    fn encode(self, text: &str) -> Option<Vec<u8>> {
        let wide = |mark: bool, le: bool| -> Vec<u8> {
            let units = mark.then_some(0xFEFFu16).into_iter().chain(text.encode_utf16());
            units.flat_map(|u| if le { u.to_le_bytes() } else { u.to_be_bytes() }).collect()
        };
        Some(match self {
            Enc::Utf8 => text.as_bytes().to_vec(),
            Enc::Utf8Bom => [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat(),
            Enc::Utf16Le => wide(true, true),
            Enc::Utf16Be => wide(true, false),
            Enc::Utf16LeBare => wide(false, true),
            Enc::Utf16BeBare => wide(false, false),
            Enc::Windows1252 => text
                .chars()
                .map(|c| match c as u32 {
                    n @ (0..=0x7F | 0xA0..=0xFF) => Some(n as u8),
                    _ => WIN_1252.iter().position(|w| *w == c).map(|p| p as u8 + 0x80),
                })
                .collect::<Option<_>>()?,
        })
    }
}

/// Reads bytes as text; `None` means the file is not a text file.
pub fn decode(b: &[u8]) -> Option<(String, Enc)> {
    let wide = |b: &[u8], le: bool| {
        let (pairs, rest) = b.as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|c| if le { u16::from_le_bytes(*c) } else { u16::from_be_bytes(*c) }).collect();
        rest.is_empty().then(|| String::from_utf16(&units).ok()).flatten()
    };
    if let Some(r) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8(r.to_vec()).ok().map(|s| (s, Enc::Utf8Bom));
    }
    if let Some(r) = b.strip_prefix(&[0xFF, 0xFE]) {
        return wide(r, true).map(|s| (s, Enc::Utf16Le));
    }
    if let Some(r) = b.strip_prefix(&[0xFE, 0xFF]) {
        return wide(r, false).map(|s| (s, Enc::Utf16Be));
    }
    if b.contains(&0) {
        // Mostly Latin text in UTF-16 has a zero in every other place.
        let head = &b[..b.len().min(4096) & !1];
        let zeros = |odd: usize| head.iter().skip(odd).step_by(2).filter(|x| **x == 0).count() * 2;
        let (even, odd) = (zeros(0), zeros(1));
        return if odd * 10 > head.len() * 6 && even * 20 < head.len() {
            wide(b, true).map(|s| (s, Enc::Utf16LeBare))
        } else if even * 10 > head.len() * 6 && odd * 20 < head.len() {
            wide(b, false).map(|s| (s, Enc::Utf16BeBare))
        } else {
            None
        };
    }
    match std::str::from_utf8(b) {
        Ok(s) => Some((s.to_string(), Enc::Utf8)),
        Err(_) => {
            let c = |c: &u8| if (0x80..0xA0).contains(c) { WIN_1252[*c as usize - 0x80] } else { *c as char };
            Some((b.iter().map(c).collect(), Enc::Windows1252))
        }
    }
}

/// A place in the text: line, and character inside the line.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

/// How a line ends in the file. Kept per line, so mixed files stay as they were.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Eol {
    Lf,
    CrLf,
    Cr,
}

impl Eol {
    pub const ALL: [Eol; 3] = [Eol::CrLf, Eol::Lf, Eol::Cr];

    fn text(self) -> &'static str {
        match self {
            Eol::Lf => "\n",
            Eol::CrLf => "\r\n",
            Eol::Cr => "\r",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Eol::Lf => "LF (Linux, Mac)",
            Eol::CrLf => "CRLF (Windows)",
            Eol::Cr => "CR (old Mac)",
        }
    }
}

struct Edit {
    at: usize,
    old: Vec<String>,
    new: Vec<String>,
    old_ends: Vec<Eol>,
    new_ends: Vec<Eol>,
    old_enc: Enc,
    new_enc: Enc,
    before: Pos,
    after: Pos,
    typed: Option<Instant>,
    /// What the record of a merge was on the other side of this edit.
    trace: Option<Trace>,
}

/// The text a merge began with, and what became of its lines since.
#[derive(Clone)]
pub struct Begun {
    pub lines: Arc<Vec<String>>,
    pub trace: Trace,
}

/// Lines `at..at + old` became `at..at + new`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub at: usize,
    pub old: usize,
    pub new: usize,
}

/// How the file on disk compares with what was read.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Disk {
    Same,
    Changed,
    Gone,
}

type Stamp = (Option<SystemTime>, u64);

pub struct Doc {
    pub path: Option<PathBuf>,
    /// Where a text came from that can be read only once, such as the output of
    /// another program. There is no file behind it to watch or to save.
    pub source: Option<PathBuf>,
    pub lines: Vec<String>,
    ends: Vec<Eol>,
    eol: Eol,
    pub enc: Enc,
    /// The bytes of a file that isn't text, shown as numbers; not for editing.
    pub binary: bool,
    /// Changes whenever the text does; returns to the old value on undo.
    pub rev: u64,
    saved_rev: u64,
    next_rev: u64,
    stamp: Option<Stamp>,
    /// The state of the file that was found to be another one.
    other: Option<Stamp>,
    undo: Vec<(Edit, u64)>,
    redo: Vec<(Edit, u64)>,
    /// What changed since somebody last asked, in order.
    changes: Vec<Change>,
    /// The text is the result of a merge, or could become one.
    merges: bool,
    /// Set with the first change to it. Until then the text is what it was.
    begun: Option<Begun>,
}

fn cut_lines(text: &str) -> (Vec<String>, Vec<Eol>) {
    let (mut lines, mut ends) = (Vec::new(), Vec::new());
    let b = text.as_bytes();
    let (mut start, mut i) = (0, 0);
    while i < b.len() {
        let e = match b[i] {
            b'\n' => Some((Eol::Lf, 1)),
            b'\r' if b.get(i + 1) == Some(&b'\n') => Some((Eol::CrLf, 2)),
            b'\r' => Some((Eol::Cr, 1)),
            _ => None,
        };
        if let Some((e, n)) = e {
            lines.push(text[start..i].to_string());
            ends.push(e);
            i += n;
            start = i;
        } else {
            i += 1;
        }
    }
    lines.push(text[start..].to_string());
    (lines, ends)
}

/// Bytes as rows of place, sixteen numbers and their letters.
fn hex_lines(b: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(b.len() / 16 * 79 + 79);
    for (n, row) in b.chunks(16).enumerate() {
        let _ = write!(s, "{:08X}  ", n * 16);
        for k in 0..16 {
            let _ = match row.get(k) {
                Some(v) => write!(s, "{v:02X} "),
                None => write!(s, "   "),
            };
            if k == 7 {
                s.push(' ');
            }
        }
        s.push(' ');
        s.extend(row.iter().map(|c| if (0x20..0x7F).contains(c) { *c as char } else { '·' }));
        s.push('\n');
    }
    s.pop();
    s
}

fn stamp_of(path: &Path) -> Option<Stamp> {
    std::fs::metadata(path).ok().map(|m| (m.modified().ok(), m.len()))
}

pub fn size_text(n: u64) -> String {
    const K: f64 = 1024.0;
    let f = n as f64;
    // The next unit starts above its limit, not at it.
    for (limit, unit) in [(K.powi(4), "TB"), (K.powi(3), "GB"), (K.powi(2), "MB"), (K, "KB")] {
        if f > limit {
            return format!("{:.1} {unit}", f / limit);
        }
    }
    format!("{n} B")
}

impl Doc {
    pub fn empty() -> Doc {
        Doc::from_text("", Enc::Utf8, None)
    }

    pub fn from_text(text: &str, enc: Enc, path: Option<PathBuf>) -> Doc {
        let (lines, mut ends) = cut_lines(text);
        let count = |e: Eol| ends.iter().filter(|x| **x == e).count();
        let native = if cfg!(windows) { Eol::CrLf } else { Eol::Lf };
        let eol = if ends.is_empty() { native } else { [Eol::Cr, Eol::CrLf, Eol::Lf].into_iter().max_by_key(|e| count(*e)).unwrap() };
        ends.push(eol);
        Doc {
            path,
            source: None,
            lines,
            ends,
            eol,
            enc,
            binary: false,
            rev: 0,
            saved_rev: 0,
            next_rev: 1,
            stamp: None,
            other: None,
            undo: vec![],
            redo: vec![],
            changes: vec![],
            merges: false,
            begun: None,
        }
    }

    /// From here on, changes to the text are part of a merge.
    pub fn begin(&mut self) {
        (self.merges, self.begun) = (true, None);
        self.undo.iter_mut().chain(&mut self.redo).for_each(|(e, _)| e.trace = None);
    }

    /// How the merge began, as soon as something was changed since.
    pub fn begun(&self) -> Option<&Begun> {
        self.begun.as_ref()
    }

    /// Has to be called before the lines change.
    fn remember(&mut self) {
        if self.merges && self.begun.is_none() {
            self.begun = Some(Begun { lines: Arc::new(self.lines.clone()), trace: Trace::default() });
        }
    }

    pub fn load(path: &Path) -> Result<Doc, String> {
        let show = path.display();
        let meta = std::fs::metadata(path).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => format!("The file does not exist: {show}"),
            _ => format!("Can't open {show}: {e}"),
        })?;
        if meta.is_dir() {
            return Err(format!("{show} is a folder, not a file."));
        }
        if meta.len() > MAX_FILE {
            return Err(format!("{show} is too large to open ({}).", size_text(meta.len())));
        }
        // Not everything tells its size beforehand, and some things never end.
        let mut bytes = Vec::with_capacity(meta.len() as usize + 1);
        let read = std::fs::File::open(path).and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut bytes));
        if read.map_err(|e| format!("Can't open {show}: {e}"))? as u64 > MAX_FILE {
            return Err(format!("{show} is too large to open."));
        }
        let mut d = match decode(&bytes) {
            Some((text, enc)) => Doc::from_text(&text, enc, Some(path.to_path_buf())),
            None if meta.len() > MAX_BINARY => {
                return Err(format!("{show} isn't a text file and is too large to show ({}).", size_text(meta.len())));
            }
            None => {
                let mut d = Doc::from_text(&hex_lines(&bytes), Enc::Utf8, Some(path.to_path_buf()));
                d.binary = true;
                d
            }
        };
        d.stamp = Some((meta.modified().ok(), meta.len()));
        if !meta.is_file() {
            d.source = d.path.take();
        }
        Ok(d)
    }

    /// Reads the file again. Undo brings back what was there before.
    pub fn reload(&mut self) -> Result<(), String> {
        let Some(path) = &self.path else { return Ok(()) };
        let new = Doc::load(path)?;
        self.set_enc(new.enc);
        self.eol = new.eol;
        let start = Pos::default();
        self.splice(0..self.lines.len(), new.lines, new.ends, (start, start), false);
        if new.binary != self.binary {
            self.binary = new.binary;
            self.undo.clear();
        }
        self.saved_rev = self.rev;
        self.stamp = new.stamp;
        Ok(())
    }

    pub fn dirty(&self) -> bool {
        self.rev != self.saved_rev
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Everything that changed since the last call, joined into one change.
    pub fn take_change(&mut self) -> Option<Change> {
        std::mem::take(&mut self.changes).into_iter().reduce(|a, b| {
            // The second change counts lines after the first one happened.
            let at = a.at.min(b.at);
            let len = (a.at + a.new).max(b.at + b.old) - at;
            Change { at, old: len + a.old - a.new, new: len + b.new - b.old }
        })
    }

    pub fn mixed_ends(&self) -> bool {
        self.ends[..self.lines.len() - 1].iter().any(|e| *e != self.eol)
    }

    pub fn eol(&self) -> Eol {
        self.eol
    }

    pub fn eol_name(&self) -> &'static str {
        match self.eol {
            _ if self.lines.len() == 1 => "No line ends",
            _ if self.mixed_ends() => "Mixed line ends",
            Eol::Lf => "LF",
            Eol::CrLf => "CRLF",
            Eol::Cr => "CR",
        }
    }

    pub fn text(&self) -> String {
        let mut s = String::with_capacity(self.lines.iter().map(|l| l.len() + 2).sum());
        for (i, l) in self.lines.iter().enumerate() {
            s.push_str(l);
            if i + 1 < self.lines.len() {
                s.push_str(self.ends[i].text());
            }
        }
        s
    }

    /// Whether another program changed the file since it was read. A new date
    /// alone doesn't count when the contents are still the same.
    pub fn disk(&mut self) -> Disk {
        let (Some(p), Some(was)) = (&self.path, self.stamp) else { return Disk::Same };
        match stamp_of(p) {
            None => Disk::Gone,
            Some(now) if now == was => Disk::Same,
            Some(now) if self.other == Some(now) => Disk::Changed,
            Some(now) => {
                let same = now.1 == was.1
                    && !self.dirty()
                    && Doc::load(p).is_ok_and(|d| d.lines == self.lines && d.ends == self.ends && d.enc == self.enc);
                if same {
                    self.stamp = Some(now);
                    Disk::Same
                } else {
                    // Reading it once is enough to know.
                    self.other = Some(now);
                    Disk::Changed
                }
            }
        }
    }

    /// Stops reminding about a change on disk that the person chose to ignore.
    pub fn accept_disk(&mut self) {
        self.stamp = self.path.as_deref().and_then(stamp_of);
    }

    pub fn save(&mut self, path: &Path, keep_old: bool) -> Result<(), String> {
        let fail = |e: &dyn std::fmt::Display| format!("Can't save {}: {e}", path.display());
        if self.binary {
            return Err(fail(&"this is not a text file"));
        }
        let text = self.text();
        let mut enc = self.enc;
        let bytes = enc.encode(&text).unwrap_or_else(|| {
            enc = Enc::Utf8;
            text.into_bytes()
        });
        crate::disk::write(path, &bytes, keep_old).map_err(|e| fail(&e))?;
        self.enc = enc;
        self.path = Some(path.to_path_buf());
        self.saved_rev = self.rev;
        self.stamp = stamp_of(path);
        // Letters typed from now on are a change of their own.
        if let Some((e, _)) = self.undo.last_mut() {
            e.typed = None;
        }
        Ok(())
    }

    pub fn len(&self, line: usize) -> usize {
        let l = &self.lines[line];
        if l.is_ascii() { l.len() } else { l.chars().count() }
    }

    pub fn clamp(&self, p: Pos) -> Pos {
        if p.line >= self.lines.len() {
            return self.end();
        }
        Pos { line: p.line, col: p.col.min(self.len(p.line)) }
    }

    pub fn end(&self) -> Pos {
        let line = self.lines.len() - 1;
        Pos { line, col: self.len(line) }
    }

    pub fn slice(&self, a: Pos, b: Pos) -> String {
        let cut = |l: &str, from: usize, to: usize| -> String { l.chars().skip(from).take(to - from).collect() };
        if a.line == b.line {
            return cut(&self.lines[a.line], a.col, b.col);
        }
        let mut s = cut(&self.lines[a.line], a.col, self.len(a.line));
        for l in &self.lines[a.line + 1..b.line] {
            s.push('\n');
            s.push_str(l);
        }
        s.push('\n');
        s + &cut(&self.lines[b.line], 0, b.col)
    }

    /// Replaces the text between two places; returns the place after it.
    pub fn replace(&mut self, a: Pos, b: Pos, text: &str, typed: bool) -> Pos {
        let head: String = self.lines[a.line].chars().take(a.col).collect();
        let tail: String = self.lines[b.line].chars().skip(b.col).collect();
        let (mut new, _) = cut_lines(text);
        let after = Pos { line: a.line + new.len() - 1, col: new.last().unwrap().chars().count() + if new.len() == 1 { a.col } else { 0 } };
        new[0].insert_str(0, &head);
        new.last_mut().unwrap().push_str(&tail);
        let mut ends = vec![self.eol; new.len()];
        *ends.last_mut().unwrap() = self.ends[b.line];
        self.splice(a.line..b.line + 1, new, ends, (b, after), typed);
        after
    }

    /// Replaces whole lines (used when a change is copied across).
    pub fn replace_lines(&mut self, r: Range<usize>, new: Vec<String>) {
        let ends = self.ends_for(&r, &new);
        let at = Pos { line: r.start, col: 0 };
        self.splice(r, new, ends, (at, at), false);
    }

    /// The ends of lines that take the place of others. In a file with different
    /// line ends every line that stays keeps its own.
    fn ends_for(&self, r: &Range<usize>, new: &[String]) -> Vec<Eol> {
        if r.len() == new.len() {
            return self.ends[r.clone()].to_vec();
        }
        let mut ends = vec![self.eol; new.len()];
        if self.mixed_ends() {
            let sums = |l: &[String]| l.iter().map(|l| hash_text(l)).collect::<Vec<u64>>();
            let (a, b) = (sums(&self.lines[r.clone()]), sums(new));
            for (i, j, n) in match_runs(&a, &b, &vec![true; a.len()], &mut Effort::default()) {
                ends[j..j + n].copy_from_slice(&self.ends[r.start + i..r.start + i + n]);
            }
        }
        ends
    }

    /// Gives every line the same end; can be undone like any other change.
    pub fn set_eol(&mut self, eol: Eol) {
        self.eol = eol;
        let n = self.lines.len();
        self.splice(0..n, self.lines.clone(), vec![eol; n], (Pos::default(), Pos::default()), false);
    }

    /// Chooses how the text is stored the next time it is saved.
    pub fn set_enc(&mut self, enc: Enc) {
        if enc != self.enc {
            let was = std::mem::replace(&mut self.enc, enc);
            let at = Pos::default();
            let none = || (vec![], vec![]);
            let ((old, old_ends), (new, new_ends)) = (none(), none());
            let trace = self.begun.as_ref().map(|b| b.trace.clone());
            self.keep(Edit { at: 0, old, new, old_ends, new_ends, old_enc: was, new_enc: enc, before: at, after: at, typed: None, trace });
        }
    }

    /// Replaces several ranges of whole lines at once, in order and as one step.
    pub fn replace_parts(&mut self, parts: &[(Range<usize>, &[String])]) {
        self.remember();
        let mut trace = self.begun.as_ref().map(|b| b.trace.clone());
        let (mut new, mut at) = (Vec::with_capacity(self.lines.len()), 0);
        for (r, lines) in parts {
            new.extend_from_slice(&self.lines[at..r.start]);
            new.extend_from_slice(lines);
            at = r.end;
        }
        new.extend_from_slice(&self.lines[at..]);
        for (r, lines) in parts.iter().rev() {
            trace.iter_mut().for_each(|t| t.note(r.start, r.len(), lines.len()));
        }
        self.replace_lines(0..self.lines.len(), new);
        // The exact places are known here and need not be found again.
        if let (Some(b), Some(t)) = (&mut self.begun, trace) {
            b.trace = t;
        }
    }

    /// Tells those who follow the text what just changed in it. Returns the record
    /// of the merge from before.
    fn changed(&mut self, at: usize, old: &[String], new: usize) -> Option<Trace> {
        self.changes.push(Change { at, old: old.len(), new });
        let b = self.begun.as_mut()?;
        let was = b.trace.clone();
        b.trace.note_lines(at, old, new, &b.lines, &self.lines);
        Some(was)
    }

    /// The same for going back or forth to a text that was there already, when the
    /// record is known. Returns the one for the way back.
    fn returned(&mut self, at: usize, old: &[String], new: usize, trace: Option<Trace>) -> Option<Trace> {
        let was = self.changed(at, old, new);
        // Without one, the merge began in between.
        let (b, trace) = (self.begun.as_mut()?, trace?);
        b.trace = trace;
        was
    }

    fn keep(&mut self, e: Edit) {
        let was = self.rev;
        self.rev = self.next_rev;
        self.next_rev += 1;
        self.redo.clear();
        self.undo.push((e, was));
    }

    fn splice(&mut self, r: Range<usize>, mut new: Vec<String>, mut new_ends: Vec<Eol>, (before, after): (Pos, Pos), typed: bool) {
        if r == (0..self.lines.len()) && new.is_empty() {
            new.push(String::new());
            new_ends.push(self.eol);
        }
        // Equal lines at both ends need no work, now or when undoing.
        let same = |s: &Doc, old: usize, k: usize| s.lines[old] == new[k] && s.ends[old] == new_ends[k];
        let most = r.len().min(new.len());
        let head = (0..most).take_while(|k| same(self, r.start + k, *k)).count();
        let tail = (0..most - head).take_while(|k| same(self, r.end - 1 - k, new.len() - 1 - k)).count();
        if head + tail == r.len() && r.len() == new.len() {
            return;
        }
        let r = r.start + head..r.end - tail;
        new.truncate(new.len() - tail);
        new.drain(..head);
        new_ends.truncate(new_ends.len() - tail);
        new_ends.drain(..head);

        self.remember();
        let old: Vec<String> = self.lines.splice(r.clone(), new.iter().cloned()).collect();
        let old_ends: Vec<Eol> = self.ends.splice(r.clone(), new_ends.iter().copied()).collect();
        let trace = self.changed(r.start, &old, new.len());
        let now = Instant::now();
        // Letters typed in a row undo together.
        if let Some((e, _)) = self.undo.last_mut().filter(|_| typed && self.redo.is_empty()) {
            let quick = e.typed.is_some_and(|t| now.duration_since(t).as_millis() < 900);
            if quick && e.at == r.start && r.len() == 1 && new.len() == 1 && e.new.len() == 1 && self.rev != self.saved_rev {
                e.new = new;
                e.new_ends = new_ends;
                e.after = after;
                e.typed = Some(now);
                self.rev = self.next_rev;
                self.next_rev += 1;
                return;
            }
        }
        let enc = self.enc;
        self.keep(Edit {
            at: r.start,
            old,
            new,
            old_ends,
            new_ends,
            old_enc: enc,
            new_enc: enc,
            before,
            after,
            typed: typed.then_some(now),
            trace,
        });
    }

    pub fn undo(&mut self) -> Option<Pos> {
        let (mut e, was) = self.undo.pop()?;
        self.remember();
        self.lines.splice(e.at..e.at + e.new.len(), e.old.iter().cloned());
        self.ends.splice(e.at..e.at + e.new.len(), e.old_ends.iter().copied());
        e.trace = self.returned(e.at, &e.new, e.old.len(), e.trace.take());
        self.enc = e.old_enc;
        e.typed = None;
        let then = std::mem::replace(&mut self.rev, was);
        let p = e.before;
        self.redo.push((e, then));
        self.settle();
        Some(self.clamp(p))
    }

    pub fn redo(&mut self) -> Option<Pos> {
        let (mut e, then) = self.redo.pop()?;
        self.remember();
        self.lines.splice(e.at..e.at + e.old.len(), e.new.iter().cloned());
        self.ends.splice(e.at..e.at + e.old.len(), e.new_ends.iter().copied());
        e.trace = self.returned(e.at, &e.old, e.new.len(), e.trace.take());
        self.enc = e.new_enc;
        let was = std::mem::replace(&mut self.rev, then);
        let p = e.after;
        self.undo.push((e, was));
        self.settle();
        Some(self.clamp(p))
    }

    /// New lines take the line end most lines have.
    fn settle(&mut self) {
        let n = self.lines.len() - 1;
        if n > 0 {
            let count = |e: Eol| self.ends[..n].iter().filter(|x| **x == e).count();
            self.eol = [Eol::Cr, Eol::CrLf, Eol::Lf].into_iter().max_by_key(|e| count(*e)).unwrap();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{folder, random};

    fn at(line: usize, col: usize) -> Pos {
        Pos { line, col }
    }

    #[test]
    fn edit_and_undo() {
        let mut d = Doc::from_text("one\ntwo\nthree", Enc::Utf8, None);
        let p = d.replace(at(0, 1), at(1, 1), "X\nY", false);
        assert_eq!((d.text().as_str(), p), ("oX\nYwo\nthree", at(1, 1)));
        d.replace_lines(0..3, vec![]);
        assert_eq!(d.text(), "");
        d.undo();
        d.undo();
        assert_eq!(d.text(), "one\ntwo\nthree");
        assert!(!d.dirty() && !d.can_undo() && d.can_redo());
        d.redo();
        assert_eq!(d.text(), "oX\nYwo\nthree");
        assert!(d.dirty());
    }

    #[test]
    fn only_the_changed_lines_are_reported() {
        let mut d = Doc::from_text("a\nb\nc\nd", Enc::Utf8, None);
        d.replace_lines(0..4, ["a", "b", "x", "y", "d"].map(String::from).to_vec());
        assert_eq!(d.take_change(), Some(Change { at: 2, old: 1, new: 2 }));
        d.undo();
        assert_eq!(d.take_change(), Some(Change { at: 2, old: 2, new: 1 }));
        // Putting the same text back is no change at all.
        d.replace_lines(1..2, vec!["b".into()]);
        assert!(!d.dirty() && d.take_change().is_none());
    }

    #[test]
    fn several_changes_become_one() {
        let mut rnd = random(7);
        for _ in 0..500 {
            let mut d = Doc::from_text(&(0..12).map(|i| format!("{i}\n")).collect::<String>(), Enc::Utf8, None);
            let before = d.lines.clone();
            for _ in 0..1 + rnd(4) {
                let a = rnd(d.lines.len());
                let b = (a + rnd(4)).min(d.lines.len());
                d.replace_lines(a..b, (0..rnd(4)).map(|_| format!("new {}", rnd(3))).collect());
            }
            let Some(c) = d.take_change() else { continue };
            // Outside of it nothing may differ.
            assert_eq!(before[..c.at], d.lines[..c.at]);
            assert_eq!(before[c.at + c.old..], d.lines[c.at + c.new..]);
        }
    }

    #[test]
    fn reading_again_can_be_undone() {
        let f = folder("again").join("a.txt");
        std::fs::write(&f, "one\ntwo").unwrap();
        let mut d = Doc::load(&f).unwrap();
        d.replace(at(0, 0), at(0, 0), "my ", false);
        std::fs::write(&f, "\u{feff}one\nthree\r\nfour").unwrap();
        d.reload().unwrap();
        assert_eq!((d.text().as_str(), d.dirty(), d.enc, d.disk()), ("one\nthree\r\nfour", false, Enc::Utf8Bom, Disk::Same));
        d.undo();
        assert!(d.dirty());
        assert_eq!(d.lines, ["my one", "two"]);
    }

    #[test]
    fn typing_undoes_in_one_go() {
        let mut d = Doc::from_text("", Enc::Utf8, None);
        for (i, c) in ["a", "b", "c"].iter().enumerate() {
            d.replace(at(0, i), at(0, i), c, true);
        }
        assert_eq!(d.text(), "abc");
        d.undo();
        assert_eq!((d.text().as_str(), d.dirty()), ("", false));
        d.redo();
        assert_eq!(d.text(), "abc");
    }

    #[test]
    fn line_ends_and_encoding_can_change() {
        let mut d = Doc::from_text("a\r\nb\nc", Enc::Utf8, None);
        assert!(d.mixed_ends());
        d.set_eol(Eol::Lf);
        assert_eq!((d.text().as_str(), d.eol_name()), ("a\nb\nc", "LF"));
        d.undo();
        assert_eq!(d.text(), "a\r\nb\nc");
        assert!(!d.dirty());
        d.set_enc(Enc::Utf16Le);
        assert!(d.dirty());
        d.undo();
        assert!(!d.dirty() && d.enc == Enc::Utf8);
    }

    #[test]
    fn different_line_ends_survive_a_merge() {
        let mut d = Doc::from_text("a\r\nb\nc\r\nd\n", Enc::Utf8, None);
        d.replace_lines(0..5, ["a", "b", "new", "c", "d", ""].map(String::from).to_vec());
        assert_eq!(d.text(), "a\r\nb\nnew\nc\r\nd\n");
    }

    /// The output of another program can't be read a second time.
    #[cfg(unix)]
    #[test]
    fn pipes_are_read_once() {
        let f = folder("pipe").join("p");
        assert!(std::process::Command::new("mkfifo").arg(&f).status().unwrap().success());
        let to = f.clone();
        let writer = std::thread::spawn(move || std::fs::write(to, "one\ntwo"));
        let mut d = Doc::load(&f).unwrap();
        writer.join().unwrap().unwrap();
        assert_eq!((d.text().as_str(), d.path.is_none(), d.source.as_ref()), ("one\ntwo", true, Some(&f)));
        d.reload().unwrap();
        assert_eq!((d.text().as_str(), d.disk()), ("one\ntwo", Disk::Same));
    }

    #[test]
    fn files_survive_a_round_trip() {
        let f = folder("doc").join("round-trip.txt");
        for bytes in [
            b"a\r\nb\nc\rd".to_vec(),
            b"\xEF\xBB\xBFhi\n".to_vec(),
            b"\xFF\xFEh\0i\0\n\0".to_vec(),
            b"\xFE\xFF\0h\0i".to_vec(),
            b"h\0e\0l\0l\0o\0\r\0\n\0".to_vec(),
            (0x80..=0xFFu8).collect(),
            b"".to_vec(),
        ] {
            std::fs::write(&f, &bytes).unwrap();
            let mut d = Doc::load(&f).unwrap();
            assert!(!d.binary);
            d.save(&f, false).unwrap();
            assert_eq!(std::fs::read(&f).unwrap(), bytes);
        }
        std::fs::write(&f, b"caf\xE9 \x80").unwrap();
        assert_eq!(Doc::load(&f).unwrap().lines[0], "café €");
        std::fs::write(&f, b"a\0b\0\0\0\x01\xFFhello world and more").unwrap();
        let mut d = Doc::load(&f).unwrap();
        assert!(d.binary && d.lines[0].starts_with("00000000  61 00 62 00 00 00 01 FF  68") && d.lines[0].ends_with("a·b·····hello wo"));
        assert!(d.save(&f, false).is_err());
    }

    #[test]
    fn changes_on_disk_are_noticed() {
        let f = folder("disk").join("watched.txt");
        std::fs::write(&f, "one").unwrap();
        let mut d = Doc::load(&f).unwrap();
        assert_eq!(d.disk(), Disk::Same);
        std::fs::write(&f, "other text").unwrap();
        assert_eq!(d.disk(), Disk::Changed);
        d.accept_disk();
        assert_eq!(d.disk(), Disk::Same);
        d.replace(at(0, 0), at(0, 0), "my ", false);
        d.save(&f, true).unwrap();
        assert_eq!((d.disk(), d.dirty()), (Disk::Same, false));
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "my one");
        assert_eq!(std::fs::read_to_string(f.with_file_name("watched.txt.bak")).unwrap(), "other text");
        std::fs::remove_file(&f).unwrap();
        assert_eq!(d.disk(), Disk::Gone);
        // Nothing temporary may stay behind.
        let left: Vec<_> = std::fs::read_dir(f.parent().unwrap()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(left, ["watched.txt.bak"]);
    }
}
