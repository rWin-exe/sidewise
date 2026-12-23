//! Two or three texts next to each other: what is shown, and what the commands
//! do. Drawing, typing and the panels are in the modules below.
mod compare;
mod draw;
mod edit;
mod line;
mod merge;
mod panels;
mod rows;
mod scroll;
mod store;

use crate::command::{self, Cmd};
use crate::icons::Icon;
use crate::note::{self, Note};
use crate::picker::{Pick, Want};
use crate::session::{self, What};
use crate::settings::{Layout, Settings};
use crate::text::diff::{Diff, Kind, Region, Side};
use crate::text::doc::{Change, Disk, Doc, Enc, Eol, Pos, size_text};
use crate::text::export;
use crate::text::merge::Open;
use crate::text::syntax::{Highlight, Lang};
use crate::view::{Comparison, Event, News, Purpose};
use compare::{Job, Key, Parts, Texts};
use eframe::egui::{self, Context, Pos2, Rect};
use merge::{MergeTool, Place};
use rows::Rows;
use scroll::{Arranged, Go};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
pub use store::Saved;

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
    fn selection(&self) -> (Pos, Pos) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }

    pub fn name(&self) -> String {
        let file = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned());
        self.title.clone().or_else(|| self.doc.path.as_ref().and_then(file)).unwrap_or("Untitled".into())
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ask {
    Overwrite(usize),
    Reload,
    /// The merge shall be accepted, but something is still missing in it.
    Unfinished,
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

    pub fn paths(&self) -> Vec<Option<PathBuf>> {
        self.panes.iter().map(|p| p.doc.path.clone()).collect()
    }

    /// The side at a place of the window, or the one most likely meant.
    pub fn side_at(&self, at: Option<Pos2>) -> usize {
        let there = at.and_then(|at| self.places.iter().find(|p| p.1.contains(at)));
        let free = |p: &Pane| p.doc.path.is_none() && p.doc.lines == [""];
        there.map(|p| p.0).or_else(|| self.panes.iter().position(free)).unwrap_or(self.focus)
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
        let (a, b) = p.selection();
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
            let list: Vec<String> =
                kinds.iter().map(|(k, t)| (count(*k), t)).filter(|x| x.0 > 0).map(|(n, t)| format!("{n} {t}")).collect();
            text += &format!("  ·  {}", list.join(", "));
        }
        Status { text, busy: self.job.is_some(), place }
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

    /// Moves cursors, bookmarks and differences along with what just changed.
    fn catch_up(&mut self) {
        // Several sides change together when they are read again.
        let changes: Vec<(usize, Change)> =
            self.panes.iter_mut().enumerate().filter_map(|(p, pane)| Some((p, pane.doc.take_change()?))).collect();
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

    fn sides(&self) -> Vec<Side<'_>> {
        self.sides_with(&[])
    }

    /// All sides, with colors from elsewhere where they have none of their own.
    fn sides_with<'a>(&'a self, more: &'a [Option<Highlight>]) -> Vec<Side<'a>> {
        const NONE: &[Vec<crate::text::syntax::Span>] = &[];
        let colors = |p: usize| self.panes[p].colors.as_ref().or(more.get(p)?.as_ref());
        self.panes
            .iter()
            .enumerate()
            .map(|(p, pane)| Side { lines: &pane.doc.lines, spans: colors(p).map_or(NONE, |c| &c.spans) })
            .collect()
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
        let (regions, diffs, colors) =
            fresh.as_ref().map_or((&self.regions, &self.diffs, &[][..]), |f| (&f.regions, &f.diffs, &f.colors[..]));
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

    fn next_side(&mut self, forward: bool) {
        let seen = self.visible_panes();
        let at = seen.iter().position(|p| *p == self.focus).unwrap_or(0);
        self.focus = seen[(at + if forward { 1 } else { seen.len() - 1 }) % seen.len()];
        self.grab_focus = true;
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

    /// Letters of the texts for the search for fonts, once after loading.
    fn new_letters(&mut self) -> Vec<char> {
        if !std::mem::take(&mut self.letters) {
            return vec![];
        }
        let all = self.panes.iter().filter(|p| !p.doc.binary).flat_map(|p| p.doc.lines.iter()).filter(|l| !l.is_ascii());
        all.take(20_000).flat_map(|l| l.chars().filter(|c| !c.is_ascii()).take(400)).collect::<BTreeSet<char>>().into_iter().collect()
    }
}

impl Comparison for FileView {
    fn id(&self) -> egui::Id {
        self.id
    }

    fn place(&self) -> command::Place {
        command::Place::Files
    }

    fn keys_id(&self) -> egui::Id {
        self.text_id(self.focus)
    }

    fn path_id(&self, side: usize) -> egui::Id {
        self.id.with(("path", side))
    }

    fn title(&self) -> String {
        let (a, b) = (self.panes[0].name(), self.panes.last().unwrap().name());
        if a == b { a } else { format!("{a} – {b}") }
    }

    fn icon(&self) -> Icon {
        if self.three() { Icon::Three } else { Icon::Files }
    }

    fn what(&self) -> What {
        What::Files(self.paths())
    }

    fn ui(&mut self, ui: &mut egui::Ui, st: &mut Settings) {
        self.draw(ui, st);
    }

    fn status_line(&mut self, ui: &mut egui::Ui) {
        self.draw_status(ui);
    }

    /// Whether a command would do anything right now.
    fn can(&self, cmd: Cmd) -> bool {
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
            Cmd::ToLeft | Cmd::ToRight | Cmd::BeforeLeft | Cmd::AfterLeft | Cmd::BeforeRight | Cmd::AfterRight => {
                self.current().is_some_and(|i| {
                    let right = matches!(cmd, Cmd::ToRight | Cmd::BeforeRight | Cmd::AfterRight);
                    !three || self.regions[i].changed[!right as usize]
                })
            }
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
            Cmd::Find | Cmd::FindNext | Cmd::FindPrev | Cmd::GotoLine | Cmd::SelectAll | Cmd::BookmarkToggle | Cmd::Report | Cmd::Print => {
                true
            }
            _ => false,
        }
    }

    fn run(&mut self, cmd: Cmd, ctx: &Context, st: &mut Settings) {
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
                self.wants = Some((
                    Pick::new(Want::Save, "Save the report").near(self.panes[0].doc.path.as_ref()).named("comparison.html".into(), kind),
                    Purpose::Report,
                ));
            }
            Cmd::Patch if self.patch().is_empty() => {
                self.message = Some("Both files are equal, so there is nothing to save as a patch.".into())
            }
            Cmd::Patch => {
                let kind = ("Patch", "patch");
                self.wants = Some((
                    Pick::new(Want::Save, "Save the patch").near(self.panes[0].doc.path.as_ref()).named("changes.patch".into(), kind),
                    Purpose::Patch,
                ));
            }
            Cmd::Print => self.print(st),
            Cmd::Swap(a, b) if self.can(cmd) => {
                let line = self.active.map(|i| self.regions[i].r[f].start);
                self.panes.swap(a, b);
                self.top.swap(a, b);
                self.focus = if f == a {
                    b
                } else if f == b {
                    a
                } else {
                    f
                };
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
                if let Some(Err(e)) = self.panes[f].doc.path.as_deref().map(|p| crate::widgets::reveal(ctx, p)) {
                    self.message = Some(Note::warn(e));
                }
            }
            _ => self.edit_command(cmd, ctx),
        }
        self.catch_up();
    }

    /// Closes what is open inside the view; false when there was nothing.
    fn escape(&mut self) -> bool {
        let had = self.find.open || self.asking();
        self.find.open = false;
        self.goto = None;
        self.refused |= self.ask.take().is_some();
        self.grab_focus |= had;
        had
    }

    /// Puts the cursor back into the text.
    fn take_keys(&mut self) {
        self.grab_focus = true;
    }

    /// Whether a dialog of this view is open.
    fn asking(&self) -> bool {
        self.ask.is_some() || self.goto.is_some()
    }

    /// The answer to what this view wanted to know.
    fn picked(&mut self, what: Purpose, path: Option<PathBuf>, st: &Settings) {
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
                self.message = Some(note::of(
                    done.map(|_| format!("Saved {}.", path.display())).map_err(|e| format!("Can't save {}: {e}", path.display())),
                ));
            }
            Purpose::Target => {}
        }
    }

    fn welcomes(&self, path: &Path) -> Option<&'static str> {
        (!path.is_dir() && !session::is_one(path)).then_some("Drop the file on the side where you want it")
    }

    fn take(&mut self, path: &Path, at: Option<Pos2>) {
        self.load(self.side_at(at), path);
    }

    fn news(&mut self) -> News {
        News { note: self.message.take(), wants: self.wants.take(), events: std::mem::take(&mut self.events), letters: self.new_letters() }
    }

    /// Whether something would be lost by closing this now.
    fn unsaved(&self) -> bool {
        self.merge.as_ref().map_or(self.dirty(), |m| !m.accepted)
    }

    fn blank(&self) -> bool {
        !self.dirty() && self.panes.iter().all(|p| p.title.is_none() && p.doc.path.is_none())
    }

    /// Whether nothing is left to do.
    #[cfg(test)]
    fn idle(&self) -> bool {
        let still = self.go.is_none() && self.then.is_none() && self.wants.is_none();
        still && self.job.is_none() && self.exact()
    }

    #[cfg(test)]
    fn why(&self) -> String {
        format!(
            "go {} then {} wants {} job {} exact {}",
            self.go.is_some(),
            self.then.is_some(),
            self.wants.is_some(),
            self.job.is_some(),
            self.exact()
        )
    }

    /// What must be true at any time, whatever the person does.
    #[cfg(test)]
    fn check(&self) {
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
}

#[cfg(test)]
mod tests;
