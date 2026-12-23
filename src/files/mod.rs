//! Two or three texts next to each other: what is shown, and what the commands
//! do. Drawing, typing and the panels are in the modules below.
mod compare;
mod draw;
mod edit;
mod line;
mod panels;
mod rows;

use crate::command::Cmd;
use crate::note::{self, Note};
use crate::picker::{Pick, Want};
use crate::settings::{Layout, Settings};
use crate::text::diff::{Diff, Kind, Region, Side};
use crate::text::doc::{size_text, Change, Disk, Doc, Enc, Eol, Pos};
use crate::text::export;
use crate::text::merge::{self, Open};
use crate::text::syntax::{Highlight, Lang};
use compare::{Job, Key, Parts, Texts};
use eframe::egui::{self, Context, Pos2, Rect};
use rows::{Plan, Row, Rows};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Pane {
    pub doc: Doc,
    pub title: Option<String>,
    pub lang: Lang,
    colors: Option<Highlight>,
    caret: Pos,
    anchor: Pos,
    /// Where the cursor wants to be while it moves up and down.
    goal: Option<f32>,
    path_text: String,
    /// How far the text is moved sideways.
    hx: f32,
    /// First visible row while the sides scroll on their own.
    own: f32,
    /// Cells of the longest line.
    longest: usize,
    bookmarks: BTreeSet<usize>,
    /// What another program did to the file, as far as the person must know.
    disk: Disk,
    /// Only to look at.
    fixed: bool,
    /// What the text was at first. With three files the changes of both outer
    /// sides are measured by that of the middle one.
    origin: Option<Arc<Vec<String>>>,
}

impl Pane {
    fn new(doc: Doc) -> Pane {
        let path_text = doc.path.as_ref().map_or(String::new(), |p| p.display().to_string());
        let lang = if doc.binary { Lang::default() } else { Lang::guess(doc.path.as_deref(), &doc.lines[0]) };
        let title = doc.source.as_ref().map(|s| s.display().to_string());
        Pane {
            doc,
            title,
            lang,
            colors: None,
            caret: Pos::default(),
            anchor: Pos::default(),
            goal: None,
            path_text,
            hx: 0.0,
            own: 0.0,
            longest: 0,
            bookmarks: BTreeSet::new(),
            disk: Disk::Same,
            fixed: false,
            origin: None,
        }
    }

    /// From here on, changes to the text are part of a merge.
    fn begin(&mut self) {
        self.origin = Some(Arc::new(self.doc.lines.clone()));
    }

    /// Size and date of the file for the tip over its path.
    fn about(&self) -> Option<String> {
        let path = self.doc.path.as_ref()?;
        let m = std::fs::metadata(path).ok()?;
        let date = m.modified().map_or(String::new(), |t| format!(", changed {}", crate::when::date_text(t)));
        Some(format!("{}\n{}{date}", path.display(), size_text(m.len())))
    }

    /// The selected range, in order.
    fn picked(&self) -> (Pos, Pos) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    pub fn name(&self) -> String {
        let file = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned());
        self.title.clone().or_else(|| self.doc.path.as_ref().and_then(file)).unwrap_or("Untitled".into())
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Purpose {
    Open(usize),
    Save(usize),
    Report,
    Patch,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Saved {
    Yes,
    No,
    /// A question has to be answered first.
    Waiting,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ask {
    Overwrite(usize),
    Reload,
    /// The merge shall be accepted, but something is still missing in it.
    Unfinished,
}

/// What the program around this view has to know.
pub enum Event {
    /// Other files are compared now.
    Opened,
    Saved(PathBuf),
    /// The merge is finished: close the tab.
    Finished,
    NewTab(Box<FileView>),
    Page(PathBuf),
}

/// Set when another program, such as Git, waits for the merged file.
pub struct MergeTool {
    pub accepted: bool,
    /// The common original of both versions.
    base: String,
    /// The merged file while the common original is shown in its place.
    aside: Option<Pane>,
}

#[derive(Clone, Copy, PartialEq)]
enum Place {
    Replace,
    Before,
    After,
    Remove,
}

/// What to do once a merged text has been compared again.
#[derive(Clone, Copy, PartialEq)]
enum Then {
    /// Go to the first difference at or behind a line of a side.
    Near(usize, usize),
    /// Go to the first conflict.
    Conflict,
    /// End the merge if nothing is missing in it.
    Accept,
}

/// The parts of a line that differ from its neighbours.
type Marks = Rc<Vec<Range<usize>>>;

/// Where the view goes next.
#[derive(Clone, Copy, PartialEq)]
enum Go {
    Caret(usize),
    /// A line of a side, in the upper part of the view.
    Top(usize, usize),
    Region(usize),
}

#[derive(Clone, PartialEq)]
struct Arranged {
    seen: Vec<usize>,
    fold: Option<usize>,
    wrap: Option<[usize; 3]>,
    tab: usize,
    /// Linked and separate scrolling keep their places in different ways.
    sync: bool,
    revs: Vec<u64>,
    regions: u64,
}

pub struct Status {
    pub text: String,
    pub busy: bool,
    pub place: String,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sort {
    Order,
    Name,
    Kind,
}

pub struct FileView {
    pub id: egui::Id,
    pub panes: Vec<Pane>,
    diffs: Vec<Diff>,
    pub regions: Vec<Region>,
    /// What the middle of three files still lacks from the outer ones.
    open: Vec<Open>,
    /// The revision of the middle text right after everything was merged.
    merged: Option<u64>,
    parts: Option<Parts>,
    seen: Option<Key>,
    load: u64,
    took: Option<compare::Took>,
    job: Option<Job>,
    edited: Option<Instant>,
    /// Marks inside lines, found when a line is shown for the first time.
    marks: RefCell<HashMap<(usize, usize), Marks>>,
    rows: Rows,
    arranged: Option<Arranged>,
    /// Counts changes of the regions.
    turn: u64,
    /// Letters per row when long lines are wrapped.
    cols: [usize; 3],
    v: f32,
    h: f32,
    /// The first visible line of each side, and how much of it is hidden.
    top: [(usize, f32); 3],
    pub active: Option<usize>,
    pub focus: usize,
    pub collapse: bool,
    unfolded: HashSet<usize>,
    pub layout: Layout,
    split: [f32; 2],
    pub outline: bool,
    outline_hide: bool,
    outline_sort: Sort,
    go: Option<Go>,
    grab_focus: bool,
    then: Option<Then>,
    /// Show the first difference as soon as there is a result.
    first: bool,
    find: panels::Finder,
    goto: Option<String>,
    ask: Option<Ask>,
    /// The person backed out of saving.
    pub refused: bool,
    /// All changed sides are being saved, one question after the other.
    saving_all: bool,
    hidden: HashSet<&'static str>,
    pub wants: Option<(Pick, Purpose)>,
    pub message: Option<Note>,
    pub events: Vec<Event>,
    result_saved: bool,
    pub merge: Option<MergeTool>,
    checked: Instant,
    keep_old: bool,
    /// The same file is open on two sides.
    twice: bool,
    /// All sides hold the same lines, whatever the rules leave out.
    equal: bool,
    /// When the cursor last moved, so that it starts to blink from there.
    moved: Instant,
    /// Letters an input method hasn't finished yet.
    half_typed: String,
    /// The mouse selects whole lines.
    lines_only: bool,
    zoom: f32,
    map_grab: f32,
    /// Letters the fonts may not have yet.
    letters: bool,
    /// Where the sides were drawn.
    places: Vec<(usize, Rect)>,
}

const PICK_FIRST: &str = "Pick a difference first.";
const NOT_TEXT: &str = "Files that aren't text can be compared but not changed.";
const SAVE_FIRST: &str = "Save this side first, or undo its changes, before opening another file there.";

fn plural(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

impl FileView {
    pub fn new(docs: Vec<Doc>) -> FileView {
        static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut v = FileView {
            id: egui::Id::new(("files", n)),
            panes: docs.into_iter().map(Pane::new).collect(),
            diffs: vec![],
            regions: vec![],
            open: vec![],
            merged: None,
            parts: None,
            seen: None,
            load: 0,
            took: None,
            job: None,
            edited: None,
            marks: RefCell::default(),
            rows: Rows::default(),
            arranged: None,
            turn: 0,
            cols: [80; 3],
            v: 0.0,
            h: 30.0,
            top: [(0, 0.0); 3],
            active: None,
            focus: 0,
            collapse: false,
            unfolded: HashSet::new(),
            layout: Layout::Side,
            split: [1.0; 2],
            outline: false,
            outline_hide: false,
            outline_sort: Sort::Order,
            go: None,
            grab_focus: false,
            then: None,
            first: true,
            find: Default::default(),
            goto: None,
            ask: None,
            refused: false,
            saving_all: false,
            hidden: HashSet::new(),
            wants: None,
            message: None,
            events: vec![],
            result_saved: false,
            merge: None,
            checked: Instant::now(),
            keep_old: false,
            twice: false,
            equal: false,
            moved: Instant::now(),
            half_typed: String::new(),
            lines_only: false,
            zoom: 1.0,
            map_grab: 0.0,
            letters: true,
            places: vec![],
        };
        if v.three() {
            v.panes.iter_mut().for_each(Pane::begin);
        }
        v.check_twice();
        v
    }

    fn check_twice(&mut self) {
        let real: Vec<PathBuf> = self.panes.iter().filter_map(|p| p.doc.path.as_ref()?.canonicalize().ok()).collect();
        self.twice = real.iter().enumerate().any(|(n, a)| real[n + 1..].contains(a));
    }

    pub fn sample(three: bool) -> FileView {
        let left = include_str!("../../assets/example/order-old.txt");
        let right = include_str!("../../assets/example/order-new.txt");
        let mine = include_str!("../../assets/example/order-mine.txt");
        let texts = if three { vec![mine, left, right] } else { vec![left, right] };
        let names: &[&str] = if three { &["Mine", "Original and result", "Theirs"] } else { &["Order (old).cs", "Order (new).cs"] };
        let mut v = FileView::new(texts.iter().map(|t| Doc::from_text(t, Enc::Utf8, None)).collect());
        for (p, n) in v.panes.iter_mut().zip(names) {
            p.title = Some(n.to_string());
            p.lang = Lang::named("C#").unwrap_or_default();
        }
        v
    }

    /// Merges two versions for another program. The merged text starts as the
    /// common original and is saved as `result`.
    pub fn merge_tool(mine: Doc, base: Doc, theirs: Doc, result: &Path) -> FileView {
        let text = base.text();
        let mut to = Doc::from_text(&text, base.enc, Some(result.to_path_buf()));
        to.binary = base.binary;
        to.accept_disk();
        let mut v = FileView::new(vec![mine, to, theirs]);
        v.focus = 1;
        v.merge = Some(MergeTool { accepted: false, base: text, aside: None });
        v
    }

    /// Puts the common original in the place of the merged file, or takes it away.
    fn show_base(&mut self, on: bool) {
        let lang = self.panes[1].lang;
        let Some(m) = self.merge.as_mut().filter(|m| m.aside.is_some() != on) else { return };
        let other = m.aside.take().unwrap_or_else(|| {
            let mut p = Pane::new(Doc::from_text(&m.base, Enc::Utf8, None));
            (p.title, p.lang, p.fixed) = (Some("Common original".into()), lang, true);
            p.begin();
            p
        });
        let was = std::mem::replace(&mut self.panes[1], other);
        m.aside = on.then_some(was);
        self.other_texts();
    }

    /// Everything known about the differences belongs to other texts now.
    fn other_texts(&mut self) {
        self.load += 1;
        self.regions.clear();
        self.open.clear();
        self.merged = None;
        self.arranged = None;
        self.active = None;
    }

    pub fn three(&self) -> bool {
        self.panes.len() == 3
    }

    pub fn dirty(&self) -> bool {
        self.next_dirty().is_some()
    }

    /// Whether something would be lost by closing this now.
    pub fn unsaved(&self) -> bool {
        self.merge.as_ref().map_or(self.dirty(), |m| !m.accepted)
    }

    pub fn paths(&self) -> Vec<Option<PathBuf>> {
        self.panes.iter().map(|p| p.doc.path.clone()).collect()
    }

    pub fn title(&self) -> String {
        let (a, b) = (self.panes[0].name(), self.panes.last().unwrap().name());
        if a == b { a } else { format!("{a} – {b}") }
    }

    /// Puts the cursor back into the text.
    pub fn take_keys(&mut self) {
        self.grab_focus = true;
    }

    /// The side at a place of the window, or the one most likely meant.
    pub fn side_at(&self, at: Option<Pos2>) -> usize {
        let there = at.and_then(|at| self.places.iter().find(|p| p.1.contains(at)));
        let free = |p: &Pane| p.doc.path.is_none() && p.doc.lines == [""];
        there.map(|p| p.0).or_else(|| self.panes.iter().position(free)).unwrap_or(self.focus)
    }

    /// Whether a dialog of this view is open.
    pub fn asking(&self) -> bool {
        self.ask.is_some() || self.goto.is_some()
    }

    /// The sides that can be seen in the current arrangement.
    fn visible_panes(&self) -> Vec<usize> {
        match (self.panes.len(), self.layout) {
            (3, Layout::First) => vec![0, 1],
            (3, Layout::Last) => vec![1, 2],
            (n, _) => (0..n).collect(),
        }
    }

    fn counts(&self, i: usize) -> bool {
        let r = &self.regions[i];
        !r.ignored
            && match (self.panes.len(), self.layout) {
                (3, Layout::First) => r.changed[0],
                (3, Layout::Last) => r.changed[1],
                _ => true,
            }
    }

    fn live(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        (0..self.regions.len()).filter(|i| self.counts(*i))
    }

    /// Whether the differences on screen belong to the text on screen.
    fn exact(&self) -> bool {
        self.seen.as_ref().is_some_and(|s| s.load == self.load && self.panes.iter().zip(&s.revs).all(|(p, r)| p.doc.rev == *r))
    }

    fn compared(&self) -> bool {
        self.seen.as_ref().is_some_and(|s| s.load == self.load)
    }

    pub fn status(&self) -> Status {
        let p = &self.panes[self.focus];
        let (a, b) = p.picked();
        let mut place = format!("Line {}, column {}", p.caret.line + 1, p.caret.col + 1);
        if a < b {
            let n = if b.line - a.line > 20_000 { 0 } else { p.doc.slice(a, b).chars().count() };
            place += &if n > 0 { format!("  ({n} selected)") } else { format!("  ({} lines selected)", b.line - a.line) };
        }
        if !self.compared() {
            return Status { text: "Comparing…".into(), busy: true, place };
        }
        let live: Vec<usize> = self.live().collect();
        let n = live.len();
        let mut text = if n == 0 { "No differences".to_string() } else { plural(n, "difference") };
        if let Some(i) = self.active.and_then(|a| live.iter().position(|x| *x == a)) {
            text = format!("Difference {} of {n}", i + 1);
        }
        if n == 0 {
            // Nothing to add.
        } else if self.three() {
            text += "  ·  ";
            text += &match self.missing() {
                (0, 0) => "everything is merged".into(),
                (0, n) => format!("{} to merge", plural(n, "change")),
                (c, 0) => plural(c, "conflict"),
                (c, n) => format!("{} and {} to merge", plural(c, "conflict"), plural(n, "other change")),
            };
        } else {
            let count = |k: Kind| live.iter().filter(|i| self.regions[**i].kind(0, false) == k).count();
            let kinds = [(Kind::Changed, "changed"), (Kind::New, "new"), (Kind::Missing, "missing")];
            let list: Vec<String> = kinds.iter().map(|(k, t)| (count(*k), t)).filter(|x| x.0 > 0).map(|(n, t)| format!("{n} {t}")).collect();
            text += &format!("  ·  {}", list.join(", "));
        }
        Status { text, busy: self.job.is_some(), place }
    }

    /// How many conflicts, and how many changes only one side made, the merged
    /// file doesn't hold yet.
    fn missing(&self) -> (usize, usize) {
        let conflicts = self.open.iter().filter(|o| o.conflict).count();
        (conflicts, self.open.len() - conflicts)
    }

    /// Puts a text on a side, in place of what was there.
    fn put(&mut self, p: usize, doc: Doc) {
        self.panes[p] = Pane::new(doc);
        if self.three() {
            self.panes[p].begin();
        }
        self.other_texts();
        self.seen = None;
        self.v = 0.0;
        self.top = Default::default();
        self.first = true;
        self.focus = p;
        self.letters = true;
        self.hidden.clear();
        self.unfolded.clear();
        if p == 1 {
            self.result_saved = false;
        }
        self.check_twice();
        self.events.push(Event::Opened);
    }

    pub fn load(&mut self, p: usize, path: &Path) {
        if self.panes[p].doc.dirty() {
            self.message = Some(SAVE_FIRST.into());
            return;
        }
        if self.merge.is_some() {
            self.message = Some("This merge belongs to its three files. Open others in a new comparison.".into());
            return;
        }
        match Doc::load(path) {
            Ok(d) => self.put(p, d),
            Err(e) => {
                let pane = &mut self.panes[p];
                pane.path_text = pane.doc.path.as_ref().map_or(String::new(), |p| p.display().to_string());
                self.message = Some(Note::warn(e));
            }
        }
    }

    fn browse(&mut self, p: usize) {
        if self.panes[p].doc.dirty() {
            self.message = Some(SAVE_FIRST.into());
            return;
        }
        let near = self.panes[p].doc.path.as_ref().or(self.panes.iter().find_map(|p| p.doc.path.as_ref()));
        self.wants = Some((Pick::new(Want::File, "Choose a file to compare").near(near), Purpose::Open(p)));
    }

    /// The answer to what this view wanted to know.
    pub fn picked(&mut self, what: Purpose, path: Option<PathBuf>, st: &Settings) {
        let Some(path) = path else {
            if matches!(what, Purpose::Save(_)) {
                self.answered(Saved::No);
            }
            return;
        };
        match what {
            Purpose::Open(p) => self.load(p, &path),
            Purpose::Save(p) => {
                let saved = self.write(p, &path);
                self.answered(saved);
            }
            Purpose::Report | Purpose::Patch => {
                let text = if what == Purpose::Report { self.report(st) } else { self.patch() };
                let done = crate::disk::write(&path, text.as_bytes(), false);
                self.message = Some(note::of(done.map(|_| format!("Saved {}.", path.display())).map_err(|e| format!("Can't save {}: {e}", path.display()))));
            }
        }
    }

    pub fn save(&mut self, p: usize, new_place: bool, force: bool) -> Saved {
        // Saving over the original by accident would lose it: the merged file
        // gets a place of its own the first time.
        let merged = self.three() && p == 1 && !self.result_saved && self.merge.is_none();
        if p == 1 {
            self.show_base(false);
        }
        let d = &mut self.panes[p].doc;
        if d.binary {
            self.message = Some(NOT_TEXT.into());
            return Saved::No;
        }
        match d.path.clone() {
            Some(path) if !new_place && !merged => {
                if !force && d.disk() == Disk::Changed {
                    self.ask = Some(Ask::Overwrite(p));
                    return Saved::Waiting;
                }
                self.write(p, &path)
            }
            path => {
                let title = if merged { "Save the merged file" } else { "Save as" };
                self.wants = Some((Pick::new(Want::Save, title).near(path.as_ref()), Purpose::Save(p)));
                Saved::Waiting
            }
        }
    }

    fn write(&mut self, p: usize, path: &Path) -> Saved {
        let pane = &mut self.panes[p];
        let enc = pane.doc.enc;
        if let Err(e) = pane.doc.save(path, self.keep_old) {
            self.message = Some(Note::warn(e));
            return Saved::No;
        }
        if pane.doc.enc != enc {
            self.message = Some(Note::warn(format!("Saved as {}, because {} doesn't have all of these letters.", pane.doc.enc.name(), enc.name())));
        }
        pane.path_text = path.display().to_string();
        if self.merge.is_none() {
            pane.title = None;
        }
        let lang = Lang::guess(Some(path), &pane.doc.lines[0]);
        if lang != Lang::default() && lang != pane.lang {
            pane.lang = lang;
            pane.colors = None;
        }
        if p == 1 {
            self.result_saved = true;
        }
        self.panes[p].disk = Disk::Same;
        self.check_twice();
        self.events.push(Event::Saved(path.to_path_buf()));
        Saved::Yes
    }

    pub fn next_dirty(&self) -> Option<usize> {
        let aside = self.merge.iter().filter_map(|m| m.aside.as_ref());
        self.panes.iter().position(|p| p.doc.dirty()).or(aside.into_iter().any(|p| p.doc.dirty()).then_some(1))
    }

    /// Saves every changed side. When one of them needs an answer first, it goes
    /// on from there.
    fn save_all(&mut self) {
        self.saving_all = (0..self.panes.len()).any(|p| self.panes[p].doc.dirty() && self.save(p, false, false) == Saved::Waiting);
    }

    /// A question about saving a side was answered.
    fn answered(&mut self, saved: Saved) {
        self.refused |= saved != Saved::Yes;
        if std::mem::take(&mut self.saving_all) && saved == Saved::Yes {
            self.save_all();
        }
    }

    /// Whether a side holds a merged text and no longer the file it began as.
    fn is_result(&self, p: usize) -> bool {
        p == 1 && (self.merge.is_some() || (self.three() && self.result_saved))
    }

    /// Reads all files again. Not the one Git waits for: there it left marks in
    /// the text, and the merge here is meant to take their place.
    fn reload_all(&mut self) {
        (0..self.panes.len()).filter(|p| *p != 1 || self.merge.is_none()).collect::<Vec<_>>().into_iter().for_each(|p| self.reload(p));
    }

    fn reload(&mut self, p: usize) {
        if self.panes[p].doc.path.is_some() {
            self.panes[p].disk = Disk::Same;
            match self.panes[p].doc.reload() {
                Ok(()) => {
                    self.letters = true;
                    if self.three() && !self.is_result(p) {
                        self.panes[p].begin();
                    }
                }
                Err(e) => {
                    self.panes[p].doc.accept_disk();
                    self.message = Some(Note::warn(e));
                }
            }
        }
    }

    /// Looks once a second whether another program changed a file.
    fn watch(&mut self, ctx: &Context, st: &Settings) {
        ctx.request_repaint_after(Duration::from_secs(1));
        if self.checked.elapsed() < Duration::from_millis(900) {
            return;
        }
        self.checked = Instant::now();
        for p in 0..self.panes.len() {
            let disk = self.panes[p].doc.disk();
            // A merge is never thrown away without asking.
            if disk == Disk::Changed && st.watch && !self.panes[p].doc.dirty() && !self.is_result(p) {
                self.message = Some(format!("Another program changed “{}”. It was read again.", self.panes[p].name()).into());
                self.reload(p);
            } else {
                self.panes[p].disk = disk;
            }
        }
    }

    /// Moves cursors, bookmarks and differences along with what just changed.
    fn catch_up(&mut self) {
        // Several sides change together when they are read again.
        let changes: Vec<(usize, Change)> = self.panes.iter_mut().enumerate().filter_map(|(p, pane)| Some((p, pane.doc.take_change()?))).collect();
        for (n, (p, c)) in changes.iter().enumerate() {
            let later: Vec<usize> = changes[n + 1..].iter().map(|c| c.0).collect();
            self.follow(*p, *c, &later);
        }
        if !self.visible_panes().contains(&self.focus) {
            self.focus = 1;
        }
    }

    /// Brings colors, differences and rows up to date with the texts.
    fn refresh(&mut self, ctx: &Context, st: &Settings) {
        self.catch_up();
        let key = self.basis(st);
        if self.seen.as_ref() != Some(&key) {
            self.compare(ctx, st, key);
        } else {
            self.job = None;
        }
        if self.exact() {
            self.go_on();
        }
        self.arrange(st);
        if self.first && self.exact() {
            self.first = false;
            // Not if the person already went somewhere.
            if self.go.is_none() && self.v == 0.0 && self.panes.iter().all(|p| p.caret == Pos::default()) {
                let a = self.live().next();
                if let Some(a) = a {
                    self.show_region(a, false);
                }
            }
        }
    }

    /// Moves everything that belongs to lines along with an edit.
    fn follow(&mut self, p: usize, c: Change, later: &[usize]) {
        let pane = &mut self.panes[p];
        if let Some(h) = &mut pane.colors {
            h.update(&pane.doc.lines, c.at, c.old, c.new);
        }
        pane.caret = pane.doc.clamp(pane.caret);
        pane.anchor = pane.doc.clamp(pane.anchor);
        let moved = |l: usize| if l >= c.at + c.old { l + c.new - c.old } else { l.min((c.at + c.new).max(c.at + 1) - 1) };
        pane.bookmarks = pane.bookmarks.iter().filter(|l| **l < c.at + c.new || **l >= c.at + c.old).map(|l| moved(*l)).collect();
        if self.top[p].0 >= c.at + c.old {
            self.top[p].0 = moved(self.top[p].0);
        }
        if p == 0 {
            self.unfolded = self.unfolded.iter().map(|l| moved(*l)).collect();
        }
        self.edited = Some(Instant::now());
        self.marks.borrow_mut().clear();
        if self.compared() {
            // Remember the current difference by its place, not its number.
            let at = self.active.map(|a| self.regions[a].r[self.focus].start);
            let texts: Vec<&[String]> = self.panes.iter().map(|p| &p.doc.lines[..]).collect();
            compare::follow(&mut self.regions, &texts, p, c, later);
            self.active = at.and_then(|l| self.live().find(|i| self.regions[*i].r[self.focus].start == l));
            self.turn += 1;
        }
    }

    /// Everything the result of a comparison depends on, as it is now.
    fn basis(&self, st: &Settings) -> Key {
        Key {
            revs: self.panes.iter().map(|p| p.doc.rev).collect(),
            langs: self.panes.iter().map(|p| p.lang).collect(),
            rules: st.rules.clone(),
            outline: self.outline,
            load: self.load,
        }
    }

    /// Compares the texts as they are now, however long it takes.
    fn compare_now(&self, st: &Settings) -> Option<compare::Outcome> {
        let texts: Vec<&[String]> = self.panes.iter().map(|p| &p.doc.lines[..]).collect();
        let colors: Vec<Option<&Highlight>> = self.panes.iter().map(|p| p.colors.as_ref()).collect();
        let origin = self.panes[1].origin.as_ref().filter(|_| self.three());
        compare::compute(Texts { sides: &texts, origin: origin.map(|o| &o[..]) }, &colors, &self.basis(st), None)
    }

    fn compare(&mut self, ctx: &Context, st: &Settings, key: Key) {
        let texts: Vec<&[String]> = self.panes.iter().map(|p| &p.doc.lines[..]).collect();
        if compare::at_once(&texts, self.took) {
            if let Some(out) = self.compare_now(st) {
                self.accept(key, out);
            }
            return;
        }
        if let Some(job) = &self.job {
            if job.key == key {
                match job.result() {
                    Some(Some(out)) => self.accept(key, out),
                    Some(None) => self.job = None,
                    None => ctx.request_repaint_after(Duration::from_millis(80)),
                }
                return;
            }
            self.job = None;
        }
        // Wait for a pause in typing; nothing to wait for with new files.
        let wait = self.edited.filter(|_| self.compared()).map_or(Duration::ZERO, |t| compare::PAUSE.saturating_sub(t.elapsed()));
        if wait > Duration::ZERO {
            ctx.request_repaint_after(wait);
            return;
        }
        let owned = texts.iter().map(|t| t.to_vec()).collect();
        let colors = self.panes.iter().map(|p| p.colors.clone()).collect();
        let origin = self.panes[1].origin.clone().filter(|_| self.three());
        self.job = Some(Job::start(owned, origin, colors, key, ctx.clone()));
        if !self.compared() && self.regions.is_empty() {
            self.regions = compare::unknown(&self.panes.iter().map(|p| &p.doc.lines[..]).collect::<Vec<_>>());
            self.turn += 1;
        }
    }

    fn accept(&mut self, key: Key, out: compare::Outcome) {
        for (p, c) in self.panes.iter_mut().zip(out.colors) {
            if c.is_some() {
                p.colors = c;
            }
        }
        let f = self.focus;
        let at = self.active.map(|a| self.regions[a].r[f].clone());
        self.diffs = out.diffs;
        self.regions = out.regions;
        self.open = out.open;
        if self.merged == Some(self.panes[1].doc.rev) {
            // Where equal lines stand close together, a change that was merged
            // just now may look as if it was still missing.
            self.open.retain(|o| o.conflict);
            compare::show_open(&mut self.regions, &self.open);
        }
        self.parts = out.parts;
        self.took = Some(out.took);
        self.equal = self.live().next().is_none() && self.panes.windows(2).all(|w| w[0].doc.lines == w[1].doc.lines);
        self.seen = Some(key);
        self.job = None;
        self.turn += 1;
        self.marks.borrow_mut().clear();
        self.active = at.and_then(|r| self.live().find(|i| self.regions[*i].r[f].start <= r.start && r.start <= self.regions[*i].r[f].end));
    }

    /// Goes on with what waited for the comparison.
    fn go_on(&mut self) {
        let Some(then) = self.then.take() else { return };
        let next = match then {
            Then::Accept => return self.finish(false),
            Then::Near(p, line) => self.live().find(|i| self.regions[*i].r[p].start >= line).or(self.live().last()),
            Then::Conflict => self.live().find(|i| self.regions[*i].conflict).or(self.live().next()),
        };
        self.active = None;
        if let Some(a) = next {
            self.show_region(a, false);
        }
    }

    /// Puts the lines into rows if anything about them changed.
    fn arrange(&mut self, st: &Settings) {
        let now = Arranged {
            seen: self.visible_panes(),
            fold: self.collapse.then_some(self.unfolded.len()),
            wrap: st.wrap.then_some(self.cols),
            tab: st.tab_size,
            sync: st.sync_scroll,
            revs: self.panes.iter().map(|p| p.doc.rev).collect(),
            regions: self.turn,
        };
        if self.arranged.as_ref() == Some(&now) {
            return;
        }
        let plan = Plan {
            texts: self.panes.iter().map(|p| &p.doc.lines[..]).collect(),
            seen: now.seen.clone(),
            regions: &self.regions,
            fold: self.collapse.then_some(&self.unfolded),
            wrap: now.wrap,
            tab: now.tab,
        };
        self.rows = Rows::build(&plan);
        // The line at the top of the current side stays where it was.
        let p = if now.seen.contains(&self.focus) { self.focus } else { now.seen[0] };
        for (q, pane) in self.panes.iter_mut().enumerate() {
            let line = self.top[q].0.min(pane.doc.lines.len() - 1);
            pane.own = self.rows.of_line(q, line) as f32 + self.top[q].1;
            let tabs = |l: &str| l.bytes().filter(|b| *b == b'\t').count();
            pane.longest = pane.doc.lines.iter().map(|l| l.len() + tabs(l) * (now.tab - 1)).max().unwrap_or(0);
        }
        self.v = if self.top[p] == (0, 0.0) { 0.0 } else { self.rows.v_for(p, self.panes[p].own, self.h) };
        self.arranged = Some(now);
    }

    /// Notes which lines are at the top, to find them again later.
    fn note_top(&mut self, sync: bool) {
        let tops = self.tops(sync);
        for p in 0..self.panes.len() {
            let row = tops[p].max(0.0) as usize;
            self.top[p] = match self.rows.rows[p].get(row) {
                Some(Row::Line { line, part }) => (*line as usize, tops[p].fract() + *part as f32),
                Some(Row::Fold { from, .. }) => (*from as usize, tops[p].fract()),
                None => (0, 0.0),
            };
        }
    }

    fn tops(&self, sync: bool) -> [f32; 3] {
        if sync {
            return self.rows.tops(self.v, self.h);
        }
        let mut out = [0.0; 3];
        for (p, pane) in self.panes.iter().enumerate() {
            out[p] = pane.own.clamp(0.0, (self.rows.rows[p].len() as f32 - self.h).max(0.0));
        }
        out
    }

    fn scroll(&mut self, p: usize, by: f32, sync: bool) {
        if sync {
            self.v = (self.v + by).clamp(0.0, (self.rows.total - self.h).max(0.0));
        } else {
            let max = (self.rows.rows[p].len() as f32 - self.h).max(0.0);
            self.panes[p].own = (self.panes[p].own + by).clamp(0.0, max);
        }
    }

    /// Scrolls up or down until the cursor or a difference can be seen.
    fn scroll_to(&mut self, sync: bool) {
        let Some(go) = self.go.take() else { return };
        let h = self.h;
        let top_for = |v: &mut FileView, p: usize, top: f32| {
            if sync {
                v.v = v.rows.v_for(p, top, h);
            } else {
                v.panes[p].own = top.clamp(0.0, (v.rows.rows[p].len() as f32 - h).max(0.0));
            }
        };
        match go {
            Go::Caret(p) => {
                let c = self.panes[p].caret;
                let row = self.rows.of_letter(p, c.line, c.col, &self.panes[p].doc.lines[c.line]).0 as f32;
                let top = self.tops(sync)[p];
                if row < top {
                    top_for(self, p, row);
                } else if row + 1.5 > top + h {
                    top_for(self, p, row + 1.5 - h);
                }
            }
            Go::Top(p, line) => {
                let row = self.rows.of_line(p, line.min(self.panes[p].doc.lines.len() - 1)) as f32;
                top_for(self, p, row - 3.0);
            }
            Go::Region(i) => {
                let Some(r) = self.regions.get(i).map(|r| r.r.clone()) else { return };
                let seen = self.visible_panes();
                // Aim at a side that has lines there.
                let p = if seen.contains(&self.focus) && !r[self.focus].is_empty() { self.focus } else { *seen.iter().max_by_key(|p| r[**p].len()).unwrap() };
                for q in if sync { vec![p] } else { seen } {
                    let row = self.rows.span(q, &r[q], self.panes[q].doc.lines.len()).0 as f32;
                    top_for(self, q, row - (h / 3.0).floor());
                }
            }
        }
    }

    fn show_region(&mut self, a: usize, focus: bool) {
        self.active = Some(a);
        let r = self.regions[a].r.clone();
        for (q, pane) in self.panes.iter_mut().enumerate() {
            pane.caret = pane.doc.clamp(Pos { line: r[q].start, col: 0 });
            pane.anchor = pane.caret;
            pane.goal = None;
        }
        self.go = Some(Go::Region(a));
        self.grab_focus |= focus;
    }

    /// The next difference in a direction, seen from the current one or, when
    /// there is none, from the cursor.
    fn neighbour(&self, forward: bool, conflicts: bool) -> Option<usize> {
        let f = self.focus;
        let line = self.panes[f].caret.line;
        let ok = |i: &usize| !conflicts || self.regions[*i].conflict;
        match (self.active, forward) {
            (Some(a), true) => self.live().filter(ok).find(|i| *i > a),
            (Some(a), false) => self.live().filter(ok).rev().find(|i| *i < a),
            (None, true) => self.live().filter(ok).find(|i| self.regions[*i].r[f].start >= line),
            (None, false) => self.live().filter(ok).rev().find(|i| self.regions[*i].r[f].start <= line),
        }
    }

    fn step(&mut self, forward: bool, conflicts: bool) {
        match self.neighbour(forward, conflicts) {
            Some(i) => self.show_region(i, true),
            None => {
                let what = if conflicts { "conflict" } else { "difference" };
                let any = self.live().any(|i| !conflicts || self.regions[i].conflict);
                let say = match (any, forward) {
                    (false, _) => format!("There is no {what}."),
                    (_, true) => format!("This is the last {what}."),
                    _ => format!("This is the first {what}."),
                };
                self.message = Some(say.into());
            }
        }
    }

    /// The change to act on: the active one, or the one at the cursor.
    fn current(&self) -> Option<usize> {
        let f = self.focus;
        let line = self.panes[f].caret.line;
        self.active.filter(|a| *a < self.regions.len()).or_else(|| {
            self.live().find(|i| {
                let r = &self.regions[*i].r[f];
                r.contains(&line) || (r.is_empty() && r.start == line)
            })
        })
    }

    fn may_change(&mut self, p: usize) -> bool {
        let why = match &self.panes[p] {
            p if p.doc.binary => NOT_TEXT,
            p if p.fixed => "This is the common original. Show the merged file again to change it.",
            _ => return true,
        };
        self.message = Some(why.into());
        false
    }

    fn merge_region(&mut self, i: usize, from: usize, to: usize, place: Place) {
        if !self.may_change(to) || self.panes[from].doc.binary {
            return;
        }
        let r = &self.regions[i].r;
        let (src, dst) = (r[from].clone(), r[to].clone());
        let lines = if place == Place::Remove { vec![] } else { self.panes[from].doc.lines[src].to_vec() };
        let at = match place {
            Place::Before => dst.start..dst.start,
            Place::After => dst.end..dst.end,
            _ => dst.clone(),
        };
        let line = if place == Place::After { dst.end } else { dst.start };
        self.panes[to].doc.replace_lines(at, lines);
        self.then = Some(Then::Near(to, line));
        self.active = None;
        self.focus = to;
        self.grab_focus = true;
    }

    /// From which side to which side a sideways copy goes. With three files the
    /// middle is always the target.
    fn route(&self, to_right: bool) -> (usize, usize) {
        match (self.panes.len(), to_right) {
            (3, true) => (0, 1),
            (3, false) => (2, 1),
            (_, true) => (0, 1),
            (_, false) => (1, 0),
        }
    }

    fn merge_side(&mut self, to_right: bool, place: Place) {
        match self.current() {
            Some(i) => {
                let (from, to) = self.route(to_right);
                self.merge_region(i, from, to, place);
            }
            None => self.message = Some(PICK_FIRST.into()),
        }
    }

    fn merge_all(&mut self, from: usize, to: usize) {
        if !self.may_change(to) || self.panes[from].doc.binary {
            return;
        }
        let n = self.panes[to].doc.lines.len();
        let all = self.panes[from].doc.lines.clone();
        self.panes[to].doc.replace_lines(0..n, all);
        // Undo is meant for the side that just changed.
        (self.focus, self.grab_focus) = (to, true);
        self.active = None;
    }

    /// Takes over every change that only one side made and that isn't there yet.
    fn auto_merge(&mut self) {
        if !self.may_change(1) {
            return;
        }
        if self.panes.iter().any(|p| p.doc.binary) {
            self.message = Some(NOT_TEXT.into());
            return;
        }
        let [l, mid, r] = [0, 1, 2].map(|p| &self.panes[p].doc.lines[..]);
        let (new, done) = merge::apply(&self.open, l, mid, r);
        if done == 0 || !self.exact() {
            self.message = Some("Nothing to merge automatically.".into());
            return;
        }
        let (n, conflicts) = (mid.len(), self.missing().0);
        self.panes[1].doc.replace_lines(0..n, new);
        self.merged = Some(self.panes[1].doc.rev);
        (self.focus, self.grab_focus) = (1, true);
        self.active = None;
        self.then = Some(Then::Conflict);
        let left = if conflicts == 0 { "There are no conflicts.".into() } else { format!("{} left for you.", plural(conflicts, "conflict")) };
        self.message = Some(format!("Merged {}. {left}", plural(done, "change")).into());
    }

    fn sides(&self) -> Vec<Side<'_>> {
        self.sides_with(&[])
    }

    /// All sides, with colors from elsewhere where they have none of their own.
    fn sides_with<'a>(&'a self, more: &'a [Option<Highlight>]) -> Vec<Side<'a>> {
        const NONE: &[Vec<crate::text::syntax::Span>] = &[];
        let colors = |p: usize| self.panes[p].colors.as_ref().or(more.get(p)?.as_ref());
        self.panes.iter().enumerate().map(|(p, pane)| Side { lines: &pane.doc.lines, spans: colors(p).map_or(NONE, |c| &c.spans) }).collect()
    }

    /// The parts of a line that differ from its neighbours.
    fn marks_of(&self, p: usize, l: usize, st: &Settings) -> Marks {
        if !self.exact() {
            return Rc::default();
        }
        if let Some(m) = self.marks.borrow().get(&(p, l)) {
            return m.clone();
        }
        let sides = self.sides();
        let seen = self.visible_panes();
        let mut out = Vec::new();
        if p > 0 && seen.contains(&(p - 1)) {
            out.extend(self.diffs[p - 1].marks(sides[p - 1], sides[p], 1, l, &st.rules));
        }
        if p + 1 < self.panes.len() && seen.contains(&(p + 1)) {
            out.extend(self.diffs[p].marks(sides[p], sides[p + 1], 0, l, &st.rules));
        }
        let out = Rc::new(out);
        self.marks.borrow_mut().insert((p, l), out.clone());
        out
    }

    fn report(&self, st: &Settings) -> String {
        // While a large text is still being compared, the differences on screen
        // are not those of the text. A report has to be right, so it waits.
        let fresh = if self.exact() { None } else { self.compare_now(st) };
        let (regions, diffs, colors) = fresh.as_ref().map_or((&self.regions, &self.diffs, &[][..]), |f| (&f.regions, &f.diffs, &f.colors[..]));
        export::html(&export::Report {
            names: self.panes.iter().map(|p| p.doc.path.as_ref().map_or(p.name(), |f| f.display().to_string())).collect(),
            sides: self.sides_with(colors),
            regions,
            diffs,
            rules: &st.rules,
            colors: crate::theme::web(&st.colors),
        })
    }

    fn patch(&self) -> String {
        let last = self.panes.len() - 1;
        let (a, b) = (&self.panes[0], &self.panes[last]);
        export::patch([&a.name(), &b.name()], &a.doc.text(), &b.doc.text())
    }

    fn print(&mut self, st: &Settings) {
        match crate::disk::page(&self.report(st)) {
            Ok(file) => {
                self.events.push(Event::Page(file));
                self.message = Some("The comparison opens in your browser. Print it from there.".into());
            }
            Err(e) => self.message = Some(Note::warn(format!("Can't prepare the page: {e}"))),
        }
    }

    /// Whether a command would do anything right now.
    pub fn can(&self, cmd: Cmd) -> bool {
        let d = &self.panes[self.focus].doc;
        let three = self.three();
        match cmd {
            Cmd::Undo => d.can_undo(),
            Cmd::Redo => d.can_redo(),
            Cmd::Cut | Cmd::Copy => self.panes[self.focus].caret != self.panes[self.focus].anchor,
            Cmd::Save => d.dirty() || d.path.is_none(),
            Cmd::SaveAll => self.dirty(),
            Cmd::Next | Cmd::Prev => self.neighbour(cmd == Cmd::Next, false).is_some(),
            Cmd::NextConflict | Cmd::PrevConflict => self.neighbour(cmd == Cmd::NextConflict, true).is_some(),
            Cmd::ToLeft | Cmd::ToRight | Cmd::BeforeLeft | Cmd::AfterLeft | Cmd::BeforeRight | Cmd::AfterRight => self.current().is_some_and(|i| {
                let right = matches!(cmd, Cmd::ToRight | Cmd::BeforeRight | Cmd::AfterRight);
                !three || self.regions[i].changed[!right as usize]
            }),
            Cmd::RemoveBlock => self.current().is_some_and(|i| !self.regions[i].r[self.focus].is_empty()),
            Cmd::AllLeft | Cmd::AllRight => self.live().next().is_some(),
            Cmd::AutoMerge => three && self.exact() && self.missing().1 > 0,
            Cmd::Open(p) => p < self.panes.len(),
            Cmd::Activate(p) | Cmd::ActivatePath(p) => self.visible_panes().contains(&p),
            Cmd::Refresh | Cmd::SaveSession => self.panes.iter().any(|p| p.doc.path.is_some()),
            Cmd::CompareCurrent | Cmd::Reveal | Cmd::CopyPath => d.path.is_some(),
            Cmd::Patch => !self.panes.iter().any(|p| p.doc.binary),
            Cmd::BookmarkNext | Cmd::BookmarkPrev | Cmd::BookmarkClear => !self.panes[self.focus].bookmarks.is_empty(),
            Cmd::Accept | Cmd::TakeAll(_) | Cmd::ShowBase => self.merge.is_some(),
            Cmd::Swap(a, b) => a.max(b) < self.panes.len() && self.merge.is_none(),
            Cmd::Arrange(Layout::Mixed | Layout::First | Layout::Last) => three,
            Cmd::Paste | Cmd::Replace => !d.binary && !self.panes[self.focus].fixed,
            Cmd::SaveAs => !d.binary,
            Cmd::Arrange(_) | Cmd::Outline | Cmd::Collapse | Cmd::FoldHere | Cmd::Language(_) | Cmd::NextSide | Cmd::PrevSide => true,
            Cmd::Find | Cmd::FindNext | Cmd::FindPrev | Cmd::GotoLine | Cmd::SelectAll | Cmd::BookmarkToggle | Cmd::Report | Cmd::Print => true,
            _ => false,
        }
    }

    pub fn run(&mut self, cmd: Cmd, ctx: &Context, st: &mut Settings) {
        let f = self.focus;
        match cmd {
            Cmd::Next => self.step(true, false),
            Cmd::Prev => self.step(false, false),
            Cmd::NextConflict => self.step(true, true),
            Cmd::PrevConflict => self.step(false, true),
            Cmd::ToRight => self.merge_side(true, Place::Replace),
            Cmd::ToLeft => self.merge_side(false, Place::Replace),
            Cmd::BeforeRight => self.merge_side(true, Place::Before),
            Cmd::AfterRight => self.merge_side(true, Place::After),
            Cmd::BeforeLeft => self.merge_side(false, Place::Before),
            Cmd::AfterLeft => self.merge_side(false, Place::After),
            Cmd::RemoveBlock => match self.current() {
                Some(i) => self.merge_region(i, f, f, Place::Remove),
                None => self.message = Some(PICK_FIRST.into()),
            },
            Cmd::AllRight | Cmd::AllLeft => {
                let (from, to) = self.route(cmd == Cmd::AllRight);
                self.merge_all(from, to);
            }
            Cmd::AutoMerge if self.three() => self.auto_merge(),
            Cmd::TakeAll(p) if self.merge.is_some() => self.take_all(p),
            Cmd::Accept if self.merge.is_some() => self.accept_merge(),
            Cmd::ShowBase => self.show_base(self.merge.as_ref().is_some_and(|m| m.aside.is_none())),
            Cmd::Save => drop(self.save(f, false, false)),
            Cmd::SaveAs => drop(self.save(f, true, false)),
            Cmd::SaveAll => self.save_all(),
            Cmd::Open(p) if p < self.panes.len() => self.browse(p),
            Cmd::Refresh => {
                if self.dirty() {
                    self.ask = Some(Ask::Reload);
                } else {
                    self.reload_all();
                }
            }
            Cmd::Report => {
                let kind = ("Web page", "html");
                self.wants = Some((Pick::new(Want::Save, "Save the report").near(self.panes[0].doc.path.as_ref()).named("comparison.html".into(), kind), Purpose::Report));
            }
            Cmd::Patch if self.patch().is_empty() => self.message = Some("Both files are equal, so there is nothing to save as a patch.".into()),
            Cmd::Patch => {
                let kind = ("Patch", "patch");
                self.wants = Some((Pick::new(Want::Save, "Save the patch").near(self.panes[0].doc.path.as_ref()).named("changes.patch".into(), kind), Purpose::Patch));
            }
            Cmd::Print => self.print(st),
            Cmd::Swap(a, b) if self.can(cmd) => {
                let line = self.active.map(|i| self.regions[i].r[f].start);
                self.panes.swap(a, b);
                self.top.swap(a, b);
                self.focus = if f == a { b } else if f == b { a } else { f };
                self.then = line.map(|l| Then::Near(self.focus, l));
                self.other_texts();
                if a == 1 || b == 1 {
                    self.result_saved = false;
                }
                self.events.push(Event::Opened);
            }
            Cmd::Collapse => {
                self.collapse = !self.collapse;
                self.unfolded.clear();
                self.go = self.active.map(Go::Region);
            }
            Cmd::FoldHere => self.fold_here(),
            Cmd::Arrange(l) => {
                self.layout = l;
                self.active = self.active.filter(|a| self.counts(*a));
                self.marks.borrow_mut().clear();
                self.go = self.active.map(Go::Region);
                *(if self.three() { &mut st.three } else { &mut st.two }) = l;
                st.save();
            }
            Cmd::Outline => self.outline = !self.outline,
            Cmd::Activate(p) if p < self.panes.len() => {
                self.focus = p;
                self.grab_focus = true;
            }
            Cmd::NextSide | Cmd::PrevSide => self.next_side(cmd == Cmd::NextSide),
            Cmd::Language(l) => {
                self.panes[f].lang = l;
                self.panes[f].colors = None;
            }
            Cmd::CopyPath => {
                if let Some(p) = &self.panes[f].doc.path {
                    ctx.copy_text(p.display().to_string());
                    self.message = Some("Path copied.".into());
                }
            }
            Cmd::Reveal => {
                if let Some(Err(e)) = self.panes[f].doc.path.as_deref().map(crate::widgets::reveal) {
                    self.message = Some(Note::warn(e));
                }
            }
            _ => self.edit_command(cmd, ctx),
        }
        self.catch_up();
    }

    fn next_side(&mut self, forward: bool) {
        let seen = self.visible_panes();
        let at = seen.iter().position(|p| *p == self.focus).unwrap_or(0);
        self.focus = seen[(at + if forward { 1 } else { seen.len() - 1 }) % seen.len()];
        self.grab_focus = true;
    }

    /// Ends the merge as soon as it is clear that nothing is missing in it.
    fn accept_merge(&mut self) {
        self.show_base(false);
        self.then = Some(Then::Accept);
    }

    /// Saves the merged file and ends the merge. Asks first if a change would get
    /// lost by that, unless `anyway` says that this is meant.
    fn finish(&mut self, anyway: bool) {
        if !anyway && !self.open.is_empty() {
            self.ask = Some(Ask::Unfinished);
            return;
        }
        if self.save(1, false, true) == Saved::Yes {
            if let Some(m) = &mut self.merge {
                m.accepted = true;
            }
            // The other two are only versions to look at.
            self.events.push(Event::Finished);
        }
    }

    /// Folds the equal lines at the cursor, or shows them again.
    fn fold_here(&mut self) {
        let line = self.panes[self.focus].caret.line;
        let mut start = [0; 3];
        for r in &self.regions {
            if r.r[self.focus].contains(&line) {
                self.message = Some("Only equal lines can be folded.".into());
                return;
            }
            if r.r[self.focus].start > line {
                break;
            }
            start = [r.r[0].end, r.r[1].end, r.r[2].end];
        }
        if !self.collapse {
            // Everything else stays open.
            self.collapse = true;
            self.unfolded = self.regions.iter().map(|r| r.r[0].end).chain([0]).collect();
        }
        if !self.unfolded.remove(&start[0]) {
            self.unfolded.insert(start[0]);
        }
        self.arranged = None;
    }

    pub fn set_eol(&mut self, e: Eol) {
        if self.may_change(self.focus) {
            self.panes[self.focus].doc.set_eol(e);
            self.catch_up();
        }
    }

    pub fn set_enc(&mut self, e: Enc) {
        if self.may_change(self.focus) {
            self.panes[self.focus].doc.set_enc(e);
        }
    }

    /// Closes what is open inside the view; false when there was nothing.
    pub fn escape(&mut self) -> bool {
        let had = self.find.open || self.asking();
        self.find.open = false;
        self.goto = None;
        self.refused |= self.ask.take().is_some();
        self.grab_focus |= had;
        had
    }

    /// Whether nothing is left to do.
    #[cfg(test)]
    pub fn idle(&self) -> bool {
        let still = self.go.is_none() && self.then.is_none() && self.wants.is_none();
        still && self.job.is_none() && self.exact()
    }

    #[cfg(test)]
    pub fn why(&self) -> String {
        format!("go {} then {} wants {} job {} exact {}", self.go.is_some(), self.then.is_some(), self.wants.is_some(), self.job.is_some(), self.exact())
    }

    /// What must be true at any time, whatever the person does.
    #[cfg(test)]
    pub fn check(&self) {
        let n = self.panes.len();
        assert!(self.focus < n && self.active.is_none_or(|a| a < self.regions.len()));
        for p in &self.panes {
            assert!(!p.doc.lines.is_empty() && p.doc.clamp(p.caret) == p.caret && p.doc.clamp(p.anchor) == p.anchor);
            assert!(p.bookmarks.iter().all(|l| *l < p.doc.lines.len()));
        }
        // Between the differences all sides have the same number of lines.
        let mut at = [0; 3];
        for r in self.regions.iter().filter(|_| self.compared()) {
            for q in 0..n {
                assert_eq!(r.r[q].start - at[q], r.r[0].start - at[0]);
                assert!(r.r[q].start <= r.r[q].end && r.r[q].end <= self.panes[q].doc.lines.len());
            }
            at = [r.r[0].end, r.r[1].end, r.r[2].end];
        }
    }

    /// Letters of the texts for the search for fonts, once after loading.
    pub fn new_letters(&mut self) -> Option<Vec<char>> {
        std::mem::take(&mut self.letters).then(|| {
            let all = self.panes.iter().filter(|p| !p.doc.binary).flat_map(|p| p.doc.lines.iter()).filter(|l| !l.is_ascii());
            all.take(20_000).flat_map(|l| l.chars().filter(|c| !c.is_ascii()).take(400)).collect::<BTreeSet<char>>().into_iter().collect()
        })
    }
}

#[cfg(test)]
mod tests;
