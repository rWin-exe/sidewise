//! Two folders next to each other as one tree: selecting, and what the commands
//! do. Listing, copying and drawing are in the modules below.
mod draw;
mod report;
mod scan;
mod work;

use crate::command::{self, Cmd};
use crate::icons::Icon;
use crate::note::{self, Note};
use crate::picker::{Pick, Want};
use crate::session::What;
use crate::settings::{FolderRules, Settings};
use crate::view::{Comparison, Event, News, Purpose};
use eframe::egui::{self, Context, Modifiers, Pos2};
use scan::{Item, Progress, State, Tree, Verdict};
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};
use work::{Done, Keep, Plan, count};

/// What the work in the background sends.
enum Step {
    Listed(Result<Tree, String>),
    Verdict(Verdict),
    /// Files that contain the text somebody looked for.
    Found(HashSet<PathBuf>),
    /// An action is over.
    Done(Done),
}

struct Job {
    what: &'static str,
    rx: Receiver<Step>,
    prog: Arc<Progress>,
    /// Changes files, so nothing else may start meanwhile.
    changes: bool,
}

impl Drop for Job {
    fn drop(&mut self) {
        // A comparison nobody waits for can stop; copying has to come to an end.
        if !self.changes {
            self.prog.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

enum Ask {
    Work {
        plan: Plan,
        title: &'static str,
        into: PathBuf,
        mirror: bool,
    },
    CopyTo {
        side: usize,
        chosen: Vec<usize>,
        target: String,
        keep: Keep,
    },
    Trash {
        paths: Vec<PathBuf>,
    },
    Rename {
        text: String,
        paths: Vec<PathBuf>,
        both: bool,
        wrong: Option<String>,
    },
    NewFolder {
        text: String,
        places: Vec<PathBuf>,
        both: bool,
        wrong: Option<String>,
    },
    /// Nothing to decide: an action worked only in part.
    Failed(Done),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Column {
    Name,
    Size,
    Date,
    State,
}

#[derive(Default)]
struct Finder {
    open: bool,
    grab: bool,
    text: String,
    /// Look into the files instead of at their names.
    inside: bool,
    hits: Vec<usize>,
    /// What the hits belong to.
    seen: Option<(String, bool, u64)>,
}

/// What the visible rows depend on.
type Laid = (bool, bool, bool, (Column, bool), u64);

pub struct FolderView {
    pub id: egui::Id,
    pub roots: [PathBuf; 2],
    typed: [String; 2],
    tree: Tree,
    open: HashSet<PathBuf>,
    picked: [BTreeSet<usize>; 2],
    /// The item the keyboard is at; 0 for none.
    cursor: usize,
    /// Where a selection with Shift starts.
    anchor: usize,
    pub side: usize,
    job: Option<Job>,
    ask: Option<Ask>,
    seen: Option<FolderRules>,
    /// Files saved while something else was going on, to compare them later.
    stale: Vec<PathBuf>,
    /// The folders were not shown before: open those with changes.
    first: bool,
    /// Bring the cursor into view.
    go: bool,
    grab_focus: bool,
    /// Item and depth of each row.
    rows: Vec<(usize, usize)>,
    laid: Option<Laid>,
    /// Counts changes of the tree and of what is open in it.
    turn: u64,
    sort: (Column, bool),
    find: Finder,
    /// Letters typed one after the other, to jump to a name.
    typing: (String, Instant),
    last_target: Option<PathBuf>,
    /// The dialog was not on screen before.
    fresh: bool,
    /// How far the list is scrolled.
    scrolled: f32,
    /// What is selected, in words, and what that belongs to.
    summary: (u64, String),
    /// Letters the fonts may not have yet.
    letters: bool,
    /// Where the right side begins on screen.
    middle: f32,
    pub wants: Option<(Pick, Purpose)>,
    pub message: Option<Note>,
    pub events: Vec<Event>,
}

/// More files than this are not opened at once.
const MOST_TABS: usize = 12;

impl FolderView {
    pub fn new(l: PathBuf, r: PathBuf) -> FolderView {
        static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let show = |p: &PathBuf| p.display().to_string();
        FolderView {
            id: egui::Id::new(("folders", COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))),
            typed: [show(&l), show(&r)],
            roots: [l, r],
            tree: Tree::default(),
            open: HashSet::new(),
            picked: Default::default(),
            cursor: 0,
            anchor: 0,
            side: 0,
            job: None,
            ask: None,
            seen: None,
            stale: vec![],
            first: true,
            go: false,
            grab_focus: true,
            rows: vec![],
            laid: None,
            turn: 0,
            sort: (Column::Name, false),
            find: Finder::default(),
            typing: (String::new(), Instant::now()),
            last_target: None,
            fresh: false,
            scrolled: 0.0,
            summary: (0, String::new()),
            letters: false,
            middle: 0.0,
            wants: None,
            message: None,
            events: vec![],
        }
    }

    pub fn ready(&self) -> bool {
        self.roots.iter().all(|r| !r.as_os_str().is_empty())
    }

    /// The compared folders, as far as they are chosen.
    pub fn paths(&self) -> Vec<Option<PathBuf>> {
        self.roots.iter().map(|r| Some(r.clone()).filter(|r| !r.as_os_str().is_empty())).collect()
    }

    fn start(&mut self, ctx: &Context, what: &'static str, changes: bool, work: impl FnOnce(Sender<Step>, &Progress) + Send + 'static) {
        let (tx, rx) = channel();
        let prog = Arc::new(Progress::default());
        self.job = Some(Job { what, rx, prog: prog.clone(), changes });
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            work(tx, &prog);
            ctx.request_repaint();
        });
    }

    /// Compares everything again, or only some of the items.
    fn rescan(&mut self, ctx: &Context, st: &Settings, only: Option<Vec<usize>>) {
        if !self.ready() || self.working() {
            return;
        }
        let (roots, rules) = (self.roots.clone(), st.folders.clone());
        self.seen = Some(rules.clone());
        let part = only.map(|ids| (self.tree.clone(), ids));
        self.start(ctx, "Comparing", false, move |tx, prog| {
            let tree = match part {
                Some((mut t, ids)) => {
                    t.refresh(&roots, &ids, &rules);
                    Ok(t)
                }
                None => Tree::list(&roots, &rules, prog),
            };
            let pairs = tree.as_ref().map_or(vec![], |t| t.pairs(&roots));
            let _ = tx.send(Step::Listed(tree));
            scan::compare(&pairs, &rules, prog, move |v| drop(tx.send(Step::Verdict(v))));
        });
    }

    fn poll(&mut self, ctx: &Context, st: &Settings) {
        let mut changed = false;
        loop {
            let Some(j) = &self.job else { return };
            match j.rx.try_recv() {
                Ok(Step::Listed(Ok(t))) => {
                    self.take_tree(t);
                    if self.first && st.expand_levels > 0 {
                        self.open_levels(st.expand_levels as usize);
                    }
                }
                Ok(Step::Listed(Err(e))) => {
                    self.take_tree(Tree::default());
                    self.message = Some(Note::warn(e));
                }
                Ok(Step::Verdict((i, state, note))) => {
                    let it = &mut self.tree.items[i];
                    (it.state, it.note) = (state, note);
                    changed = true;
                }
                Ok(Step::Found(paths)) => {
                    let is = |i: &usize| !self.tree.items[*i].dir && paths.contains(&self.tree.items[*i].rel);
                    self.find.hits = (1..self.tree.items.len()).filter(is).collect();
                    self.find_step(true);
                }
                Ok(Step::Done(done)) => {
                    if done.failed.is_empty() {
                        self.message = Some(done.say.into());
                    } else {
                        self.ask = Some(Ask::Failed(done));
                    }
                    self.job = None;
                    self.stale.clear();
                    return self.rescan(ctx, st, None);
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(80));
                    break;
                }
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    changed = true;
                    self.tree.settle();
                    if std::mem::take(&mut self.first) && st.expand_changed {
                        // Open the folders that lead to a change on both sides.
                        let deep = |i: &Item| st.expand_levels == 0 || i.rel.components().count() <= st.expand_levels as usize;
                        let go = self.tree.items.iter().filter(|i| i.dir && i.state == State::Modified && deep(i));
                        self.open.extend(go.map(|i| i.rel.clone()));
                    }
                    self.catch_up(ctx, st);
                    break;
                }
            }
        }
        if changed {
            self.tree.settle();
            self.turn += 1;
        }
    }

    /// Shows a new tree and keeps what was selected.
    fn take_tree(&mut self, t: Tree) {
        let rel = |i: usize| self.tree.items.get(i).map(|i| i.rel.clone());
        let names = [0, 1].map(|s: usize| self.picked[s].iter().filter_map(|i| rel(*i)).collect::<HashSet<_>>());
        let at = [rel(self.cursor), rel(self.anchor)];
        self.tree = t;
        let items = &self.tree.items;
        self.picked =
            [0, 1].map(|s| (1..items.len()).filter(|i| items[*i].side[s].is_some() && names[s].contains(&items[*i].rel)).collect());
        [self.cursor, self.anchor] = at.map(|a| a.and_then(|a| items.iter().position(|i| i.rel == a)).unwrap_or(0));
        self.turn += 1;
        self.letters = true;
        self.find.seen = None;
        self.find.hits.clear();
    }

    fn set_root(&mut self, side: usize, p: PathBuf) {
        // Otherwise the copying would go on unseen.
        if self.working() {
            self.typed[side] = self.roots[side].display().to_string();
            self.message = Some("Files are still being copied or moved. Choose another folder when that is done.".into());
            return;
        }
        self.typed[side] = p.display().to_string();
        self.roots[side] = p;
        self.job = None;
        self.stale.clear();
        self.first = true;
        self.seen = None;
        self.open.clear();
        self.take_tree(Tree::default());
        self.events.push(Event::Opened);
    }

    /// The side at a place of the window, or the one most likely meant.
    pub fn side_at(&self, at: Option<Pos2>) -> usize {
        let free = self.roots.iter().position(|r| r.as_os_str().is_empty());
        at.map_or(free.unwrap_or(self.side), |at| (at.x > self.middle) as usize)
    }

    /// Compares what was saved meanwhile, as soon as nothing else goes on. A new
    /// file isn't in the tree yet, so the folder it is in gets listed again.
    fn catch_up(&mut self, ctx: &Context, st: &Settings) {
        if self.job.is_some() || self.tree.items.is_empty() {
            return;
        }
        let mut ids = BTreeSet::new();
        for file in std::mem::take(&mut self.stale) {
            for side in 0..2 {
                if let Ok(rel) = file.strip_prefix(&self.roots[side]) {
                    ids.insert(self.tree.nearest(side, rel));
                }
            }
        }
        match ids.first() {
            None => {}
            Some(0) => self.rescan(ctx, st, None),
            Some(_) => self.rescan(ctx, st, Some(ids.into_iter().collect())),
        }
    }

    /// The items in the order they are shown, all of them or only the visible ones.
    fn order(&self, st: &Settings, all: bool) -> Vec<(usize, usize)> {
        let items = &self.tree.items;
        if items.is_empty() {
            return vec![];
        }
        let mut files = vec![false; items.len()];
        for i in (1..items.len()).rev() {
            files[items[i].parent] |= !items[i].dir || files[i];
        }
        let waits = self.job.as_ref().is_some_and(|j| !j.changes);
        let show = |i: usize| {
            let same = items[i].state == State::Same || (waits && items[i].state == State::Unknown);
            !(st.hide_same && same || st.hide_empty && items[i].dir && !files[i])
        };
        let size = |i: usize| items[i].side.iter().flatten().map(|m| m.size).max();
        let date = |i: usize| items[i].side.iter().flatten().filter_map(|m| m.time).max();
        let (by, down) = self.sort;
        let kids = |i: usize| {
            let mut v: Vec<usize> = items[i].kids.iter().copied().filter(|k| show(*k)).collect();
            v.sort_by(|&a, &b| {
                let o = match by {
                    Column::Name => a.cmp(&b),
                    Column::Size => size(a).cmp(&size(b)),
                    Column::Date => date(a).cmp(&date(b)),
                    Column::State => items[a].state.cmp(&items[b].state),
                };
                items[b].dir.cmp(&items[a].dir).then(if down { o.reverse() } else { o }).then(a.cmp(&b))
            });
            v
        };
        let mut out = Vec::new();
        let mut todo: Vec<(usize, usize)> = kids(0).into_iter().rev().map(|k| (k, 0)).collect();
        while let Some((i, depth)) = todo.pop() {
            out.push((i, depth));
            if items[i].dir && (all || self.open.contains(&items[i].rel)) {
                todo.extend(kids(i).into_iter().rev().map(|k| (k, depth + 1)));
            }
        }
        out
    }

    fn arrange(&mut self, st: &Settings) {
        let now = (st.hide_same, st.hide_empty, self.job.is_some(), self.sort, self.turn);
        if self.laid != Some(now) {
            self.rows = self.order(st, false);
            self.laid = Some(now);
            // Nobody wants to copy or remove what can't be seen any more.
            if self.job.is_none() && (st.hide_same || st.hide_empty) {
                let shown = self.shown(st);
                self.picked.iter_mut().for_each(|p| p.retain(|i| shown.contains(i)));
            }
        }
    }

    /// Everything the list shows or would show with all folders open.
    fn shown(&self, st: &Settings) -> BTreeSet<usize> {
        self.order(st, true).into_iter().map(|r| r.0).collect()
    }

    fn open_levels(&mut self, n: usize) {
        let near = |i: &&Item| i.dir && i.rel.components().count() <= n;
        self.open = self.tree.items.iter().filter(near).map(|i| i.rel.clone()).collect();
        self.turn += 1;
    }

    fn there(&self, i: usize, side: usize) -> bool {
        self.tree.items[i].side[side].is_some()
    }

    /// Chosen items of a side without those already inside a chosen folder.
    fn chosen(&self, side: usize) -> Vec<usize> {
        let inside = |mut i: usize| {
            while self.tree.items[i].parent != 0 {
                i = self.tree.items[i].parent;
                if self.picked[side].contains(&i) {
                    return true;
                }
            }
            false
        };
        self.picked[side].iter().copied().filter(|i| !inside(*i)).collect()
    }

    /// What a copy starts with. With nothing selected on that side, the items
    /// selected on the other one are meant.
    fn source(&self, side: usize) -> Vec<usize> {
        match self.chosen(side) {
            v if v.is_empty() => self.chosen(1 - side),
            v => v,
        }
    }

    fn forget_picks(&mut self) {
        self.picked = Default::default();
    }

    /// Selects one item and opens the folders above it.
    fn pick(&mut self, i: usize) {
        self.forget_picks();
        if !self.there(i, self.side) {
            self.side = 1 - self.side;
        }
        self.picked[self.side].insert(i);
        (self.cursor, self.anchor, self.go) = (i, i, true);
        let mut p = self.tree.items[i].parent;
        while p != 0 {
            if self.open.insert(self.tree.items[p].rel.clone()) {
                self.turn += 1;
            }
            p = self.tree.items[p].parent;
        }
    }

    /// Selects like every list does: Ctrl adds, Shift takes all in between.
    fn click(&mut self, i: usize, side: usize, m: Modifiers) {
        // Where an item is missing, its other side is meant.
        let side = if self.there(i, side) { side } else { 1 - side };
        self.side = side;
        if m.shift && self.anchor != 0 {
            let at = |x: usize| self.rows.iter().position(|r| r.0 == x);
            let Some(b) = at(i) else { return };
            // The first item may be inside a folder that was closed since.
            let a = at(self.anchor).unwrap_or(b);
            if !m.command {
                self.forget_picks();
            }
            let range: Vec<usize> = self.rows[a.min(b)..=a.max(b)].iter().map(|r| r.0).filter(|k| self.there(*k, side)).collect();
            self.picked[side].extend(range);
        } else {
            if !m.command {
                self.forget_picks();
                self.picked[side].insert(i);
            } else if !self.picked[side].remove(&i) {
                self.picked[side].insert(i);
            }
            self.anchor = i;
        }
        self.cursor = i;
    }

    /// The next item that differs. A folder that is missing on one side counts
    /// once, not once for every file in it.
    fn step(&mut self, st: &Settings, forward: bool) {
        let items = &self.tree.items;
        let one = |i: usize| i != 0 && matches!(items[i].state, State::OnlyLeft | State::OnlyRight);
        let ok = |i: usize| !one(items[i].parent) && (one(i) || (!items[i].dir && items[i].state != State::Same));
        let all = self.order(st, true);
        let at = all.iter().position(|r| r.0 == self.cursor);
        let next = if forward {
            all[at.map_or(0, |a| a + 1)..].iter().find(|r| ok(r.0))
        } else {
            all[..at.unwrap_or(all.len())].iter().rev().find(|r| ok(r.0))
        };
        match next {
            Some(r) => self.pick(r.0),
            None if all.iter().any(|r| ok(r.0)) => {
                self.message = Some(format!("This is the {} difference.", if forward { "last" } else { "first" }).into())
            }
            None => self.message = Some("There is no difference.".into()),
        }
    }

    fn ask_across(&mut self, chosen: &[usize], from: usize, mirror: bool) {
        let plan = Plan::across(&self.tree, &self.roots, chosen, from, mirror);
        if plan.is_empty() {
            let why = if plan.odd + plan.unread > 0 {
                "links to folders, pipes and what can't be read are left alone"
            } else {
                "these items are equal, or missing on that side"
            };
            self.message = Some(format!("Nothing to copy: {why}.").into());
            return;
        }
        let title = match (mirror, from) {
            (true, 0) => "Make the right side like the left?",
            (true, _) => "Make the left side like the right?",
            (_, 0) => "Copy to the right?",
            _ => "Copy to the left?",
        };
        self.ask = Some(Ask::Work { plan, title, into: self.roots[1 - from].clone(), mirror });
    }

    fn select(&mut self, st: &Settings, want: impl Fn(&Item) -> bool) {
        let (items, shown) = (&self.tree.items, self.shown(st));
        self.picked = [0, 1].map(|s| shown.iter().copied().filter(|i| items[*i].side[s].is_some() && want(&items[*i])).collect());
        let n = self.picked[0].union(&self.picked[1]).count();
        self.message = Some(if n == 0 { "There are none.".into() } else { format!("{} selected.", count(n, "item")).into() });
        if let Some(s) = (0..2).find(|s| !self.picked[*s].is_empty()).filter(|_| self.picked[self.side].is_empty()) {
            self.side = s;
        }
    }

    fn launch(&mut self, i: usize) {
        self.events.push(Event::Compare(What::Files([0, 1].map(|s| self.tree.path(&self.roots, s, i)).to_vec())));
    }

    /// Compares what is selected: one item on each side with one another, or
    /// each item with its counterpart.
    fn compare_selected(&mut self) {
        let [l, r] = [self.chosen(0), self.chosen(1)];
        if let ([a], [b]) = (&l[..], &r[..]) {
            if a != b {
                let (x, y) = (&self.tree.items[*a], &self.tree.items[*b]);
                let paths = (self.tree.path(&self.roots, 0, *a), self.tree.path(&self.roots, 1, *b));
                match (x.dir, y.dir, paths) {
                    (false, false, (a, b)) => self.events.push(Event::Compare(What::Files(vec![a, b]))),
                    (true, true, (a, b)) => self.events.push(Event::Compare(What::Folders(vec![a, b]))),
                    _ => self.message = Some("A file and a folder can't be compared.".into()),
                }
                return;
            }
        }
        let all: BTreeSet<usize> = l.into_iter().chain(r).collect();
        let files: Vec<usize> = all.iter().copied().filter(|i| !self.tree.items[*i].dir).collect();
        match (&files[..], all.len()) {
            (_, 0) => self.message = Some("Select one file, or one item on each side while holding Ctrl.".into()),
            ([], 1) => {
                let i = *all.first().unwrap();
                match [0, 1].map(|s| self.tree.path(&self.roots, s, i)) {
                    [a @ Some(_), b @ Some(_)] => self.events.push(Event::Compare(What::Folders(vec![a, b]))),
                    _ => self.message = Some("This folder is only on one side.".into()),
                }
            }
            ([], _) => self.message = Some("Select files, or one folder on each side.".into()),
            (f, _) if f.len() > MOST_TABS => {
                self.message = Some(format!("That would open {} tabs. Select up to {MOST_TABS} files.", f.len()).into())
            }
            _ => files.iter().for_each(|i| self.launch(*i)),
        }
    }

    /// The path the person means: the first selected item, or the whole folder.
    fn here(&self) -> PathBuf {
        let first = self.chosen(self.side).first().copied().or(self.chosen(1 - self.side).first().copied());
        let side = if self.picked[self.side].is_empty() && first.is_some() { 1 - self.side } else { self.side };
        first.and_then(|i| self.tree.path(&self.roots, side, i)).unwrap_or(self.roots[side].clone())
    }

    fn go_to_side(&mut self, side: usize) {
        self.side = side;
        self.grab_focus = true;
        if self.cursor != 0 && self.there(self.cursor, side) {
            self.forget_picks();
            self.picked[side].insert(self.cursor);
        }
    }

    /// Finds items by name; looking into files runs in the background.
    fn look(&mut self, ctx: &Context) {
        let now = (self.find.text.clone(), self.find.inside, self.turn);
        let same = |s: &(String, bool, u64)| s.0 == now.0 && s.1 == now.1 && (s.1 || s.2 == now.2);
        if self.find.seen.as_ref().is_some_and(same) || self.find.text.is_empty() {
            return;
        }
        let what = self.find.text.to_lowercase();
        if !self.find.inside {
            let is = |i: &usize| self.tree.items[*i].name.to_lowercase().contains(&what);
            self.find.hits = (1..self.tree.items.len()).filter(is).collect();
        } else if self.job.is_none() {
            let files: Vec<(PathBuf, Vec<PathBuf>)> = (1..self.tree.items.len())
                .filter(|i| !self.tree.items[*i].dir)
                .map(|i| (self.tree.items[i].rel.clone(), (0..2).filter_map(|s| self.tree.path(&self.roots, s, i)).collect()))
                .collect();
            self.find.hits.clear();
            self.start(ctx, "Searching", false, move |tx, prog| {
                prog.total.store(files.len(), std::sync::atomic::Ordering::Relaxed);
                let mut found = HashSet::new();
                for (rel, paths) in files.into_iter().take_while(|_| !prog.stopped()) {
                    let small = |p: &PathBuf| std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() < 64 << 20);
                    let text = |p: &PathBuf| std::fs::read(p).ok().and_then(|b| crate::text::doc::decode(&b)).map(|t| t.0.to_lowercase());
                    if paths.iter().filter(|p| small(p)).any(|p| text(p).is_some_and(|t| t.contains(&what))) {
                        found.insert(rel);
                    }
                    prog.done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
                let _ = tx.send(Step::Found(found));
            });
        } else {
            return;
        }
        self.find.seen = Some(now);
    }

    fn find_step(&mut self, forward: bool) {
        if self.find.text.is_empty() {
            (self.find.open, self.find.grab) = (true, true);
            return;
        }
        let (c, hits) = (self.cursor, &self.find.hits);
        let next =
            if forward { hits.iter().find(|i| **i > c).or(hits.first()) } else { hits.iter().rev().find(|i| **i < c).or(hits.last()) };
        match next.copied() {
            Some(i) => self.pick(i),
            None if self.job.is_some() => {}
            None => self.message = Some(format!("Nothing found for “{}”.", self.find.text).into()),
        }
    }

    /// Letters of the names for the search for fonts, once after listing.
    fn new_letters(&mut self) -> Vec<char> {
        if !std::mem::take(&mut self.letters) {
            return vec![];
        }
        let names = self.tree.items.iter().filter(|i| !i.name.is_ascii()).take(20_000);
        names.flat_map(|i| i.name.chars().filter(|c| !c.is_ascii())).collect::<BTreeSet<char>>().into_iter().collect()
    }
}

impl Comparison for FolderView {
    fn id(&self) -> egui::Id {
        self.id
    }

    fn place(&self) -> command::Place {
        command::Place::Folders
    }

    fn keys_id(&self) -> egui::Id {
        self.list_id()
    }

    fn path_id(&self, side: usize) -> egui::Id {
        self.id.with(("path", side))
    }

    fn title(&self) -> String {
        let name = |p: &PathBuf| p.file_name().map_or(p.display().to_string(), |n| n.to_string_lossy().into_owned());
        match (self.roots[0].as_os_str().is_empty(), self.roots[1].as_os_str().is_empty()) {
            (true, true) => "Folders".into(),
            _ if name(&self.roots[0]) == name(&self.roots[1]) => name(&self.roots[0]),
            _ => format!("{} – {}", name(&self.roots[0]), name(&self.roots[1])),
        }
    }

    fn icon(&self) -> Icon {
        Icon::Folders
    }

    fn what(&self) -> What {
        What::Folders(self.paths())
    }

    fn ui(&mut self, ui: &mut egui::Ui, st: &mut Settings) {
        self.draw(ui, st);
    }

    fn status_line(&mut self, ui: &mut egui::Ui) {
        self.draw_status(ui);
    }

    /// Whether a command would do anything right now.
    fn can(&self, cmd: Cmd) -> bool {
        let idle = !self.working();
        let calm = self.job.is_none() && !self.tree.items.is_empty();
        let any = !self.picked[0].is_empty() || !self.picked[1].is_empty();
        match cmd {
            Cmd::ToLeft | Cmd::ToRight | Cmd::CopyTo | Cmd::Trash | Cmd::Rename | Cmd::RefreshSelected => calm && any,
            Cmd::AllLeft | Cmd::AllRight | Cmd::MirrorLeft | Cmd::MirrorRight | Cmd::NewFolder => calm,
            Cmd::Next
            | Cmd::Prev
            | Cmd::ExpandAll
            | Cmd::CollapseAll
            | Cmd::SelectAll
            | Cmd::Find
            | Cmd::FindInside
            | Cmd::FindNext
            | Cmd::FindPrev => !self.tree.items.is_empty(),
            Cmd::SelectAdded | Cmd::SelectRemoved | Cmd::SelectModified | Cmd::SelectInvert | Cmd::Report => calm,
            Cmd::CompareSelected => any,
            Cmd::Refresh | Cmd::Swap(..) | Cmd::SaveSession => idle && self.ready(),
            Cmd::Reveal | Cmd::Copy | Cmd::CopyPath => !self.roots[self.side].as_os_str().is_empty(),
            Cmd::Open(p) | Cmd::ActivatePath(p) => idle && p < 2,
            Cmd::Activate(p) => p < 2,
            Cmd::NextSide | Cmd::PrevSide => true,
            _ => false,
        }
    }

    fn run(&mut self, cmd: Cmd, ctx: &Context, st: &mut Settings) {
        if !self.can(cmd) {
            return;
        }
        self.fresh = true;
        match cmd {
            Cmd::Refresh => self.rescan(ctx, st, None),
            Cmd::RefreshSelected => {
                let all: BTreeSet<usize> = self.chosen(0).into_iter().chain(self.chosen(1)).collect();
                self.rescan(ctx, st, Some(all.into_iter().collect()));
            }
            Cmd::Open(s) => {
                let near = Some(&self.roots[s]).filter(|r| r.is_dir()).cloned();
                let mut pick = Pick::new(Want::Folder, "Choose a folder to compare");
                pick.dir = near;
                self.wants = Some((pick, Purpose::Open(s)));
            }
            Cmd::Next => self.step(st, true),
            Cmd::Prev => self.step(st, false),
            Cmd::ToRight => self.ask_across(&self.source(0), 0, false),
            Cmd::ToLeft => self.ask_across(&self.source(1), 1, false),
            Cmd::AllRight => self.ask_across(&[0], 0, false),
            Cmd::AllLeft => self.ask_across(&[0], 1, false),
            Cmd::MirrorRight => self.ask_across(&[0], 0, true),
            Cmd::MirrorLeft => self.ask_across(&[0], 1, true),
            Cmd::CopyTo => {
                let side = if self.picked[self.side].is_empty() { 1 - self.side } else { self.side };
                let target = self.last_target.as_ref().map_or(String::new(), |p| p.display().to_string());
                self.ask = Some(Ask::CopyTo { side, chosen: self.chosen(side), target, keep: Keep::Relative });
            }
            Cmd::Swap(..) => {
                self.roots.swap(0, 1);
                self.typed.swap(0, 1);
                self.picked.swap(0, 1);
                self.tree.swap();
                self.side = 1 - self.side;
                self.turn += 1;
                // Results that are still on their way belong to the old order.
                if self.job.take().is_some() {
                    self.seen = None;
                }
                self.events.push(Event::Opened);
            }
            Cmd::ExpandAll => self.open_levels(usize::MAX),
            Cmd::CollapseAll => self.open_levels(0),
            Cmd::SelectAll => {
                let all = self.shown(st).into_iter().filter(|i| self.there(*i, self.side)).collect();
                self.forget_picks();
                self.picked[self.side] = all;
            }
            Cmd::SelectAdded => self.select(st, |i| i.state == State::OnlyRight),
            Cmd::SelectRemoved => self.select(st, |i| i.state == State::OnlyLeft),
            Cmd::SelectModified => self.select(st, |i| !i.dir && i.state == State::Modified),
            Cmd::SelectInvert => {
                let was = std::mem::take(&mut self.picked[self.side]);
                self.picked[self.side] = self.shown(st).into_iter().filter(|i| self.there(*i, self.side) && !was.contains(i)).collect();
            }
            Cmd::CompareSelected => self.compare_selected(),
            Cmd::Activate(s) => self.go_to_side(s),
            Cmd::NextSide | Cmd::PrevSide => self.go_to_side(1 - self.side),
            Cmd::CopyPath | Cmd::Copy => {
                ctx.copy_text(self.here().display().to_string());
                self.message = Some("Path copied.".into());
            }
            Cmd::Reveal => {
                if let Err(e) = crate::widgets::reveal(ctx, &self.here()) {
                    self.message = Some(Note::warn(e));
                }
            }
            Cmd::Trash => {
                let on = |s: usize| self.chosen(s).into_iter().map(move |i| (s, i));
                let paths = on(0).chain(on(1)).filter_map(|(s, i)| self.tree.path(&self.roots, s, i)).collect();
                self.ask = Some(Ask::Trash { paths });
            }
            Cmd::Rename => {
                let all: BTreeSet<usize> = self.picked[0].union(&self.picked[1]).copied().collect();
                if let (Some(i), 1) = (all.first().copied(), all.len()) {
                    let side = if self.picked[self.side].is_empty() { 1 - self.side } else { self.side };
                    let paths = [side, 1 - side].into_iter().filter_map(|s| self.tree.path(&self.roots, s, i)).collect();
                    self.ask = Some(Ask::Rename { text: self.tree.items[i].name.clone(), paths, both: true, wrong: None });
                } else {
                    self.message = Some("Select one item to rename.".into());
                }
            }
            Cmd::NewFolder => {
                let (items, side) = (&self.tree.items, self.side);
                let mut base = if items[self.cursor].dir { self.cursor } else { items[self.cursor].parent };
                while !self.there(base, side) {
                    base = items[base].parent;
                }
                let places = [side, 1 - side].into_iter().filter_map(|s| self.tree.path(&self.roots, s, base)).collect();
                self.ask = Some(Ask::NewFolder { text: "New folder".into(), places, both: false, wrong: None });
            }
            Cmd::Report => {
                let pick =
                    Pick::new(Want::Save, "Save the report").near(Some(&self.roots[0])).named("folders.html".into(), ("Web page", "html"));
                self.wants = Some((pick, Purpose::Report));
            }
            Cmd::Find | Cmd::FindInside => {
                self.find.open = true;
                self.find.grab = true;
                self.find.inside = cmd == Cmd::FindInside;
                self.find.hits.clear();
                self.find.seen = None;
            }
            Cmd::FindNext => self.find_step(true),
            Cmd::FindPrev => self.find_step(false),
            _ => {}
        }
    }

    fn escape(&mut self) -> bool {
        let had = self.ask.take().is_some() || self.find.open;
        self.find.open = false;
        self.grab_focus |= had;
        had
    }

    /// Puts the cursor back into the list.
    fn take_keys(&mut self) {
        self.grab_focus = true;
    }

    fn asking(&self) -> bool {
        self.ask.is_some()
    }

    fn picked(&mut self, what: Purpose, path: Option<PathBuf>, _: &Settings) {
        let Some(path) = path else { return };
        match what {
            Purpose::Open(side) => self.set_root(side, path),
            Purpose::Target => {
                if let Some(Ask::CopyTo { target, .. }) = &mut self.ask {
                    *target = path.display().to_string();
                }
            }
            Purpose::Report => {
                let done = crate::disk::write(&path, report::html(&self.tree, &self.roots).as_bytes(), false);
                self.message = Some(note::of(
                    done.map(|_| format!("Saved {}.", path.display())).map_err(|e| format!("Can't save {}: {e}", path.display())),
                ));
            }
            Purpose::Save(_) | Purpose::Patch => {}
        }
    }

    fn welcomes(&self, path: &Path) -> Option<&'static str> {
        path.is_dir().then_some("Drop the folder on the side where you want it")
    }

    fn take(&mut self, path: &Path, at: Option<Pos2>) {
        self.set_root(self.side_at(at), path.to_path_buf());
    }

    fn news(&mut self) -> News {
        News { note: self.message.take(), wants: self.wants.take(), events: std::mem::take(&mut self.events), letters: self.new_letters() }
    }

    /// Another part of the program saved this file.
    fn saved(&mut self, file: &Path, ctx: &Context, st: &Settings) {
        self.stale.push(file.to_path_buf());
        self.catch_up(ctx, st);
    }

    /// Whether files are being changed right now.
    fn working(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.changes)
    }

    /// Whether nothing is left to do.
    #[cfg(test)]
    fn idle(&self) -> bool {
        self.job.is_none() && self.wants.is_none()
    }

    /// What must be true at any time, whatever the person does.
    #[cfg(test)]
    fn check(&self) {
        let n = self.tree.items.len();
        assert!(self.side < 2 && (n == 0 || self.cursor.max(self.anchor) < n));
        for s in 0..2 {
            assert!(self.picked[s].iter().all(|i| *i > 0 && *i < n && self.there(*i, s)));
        }
        assert!(self.rows.iter().all(|r| r.0 < n));
    }
}

#[cfg(test)]
mod tests;
