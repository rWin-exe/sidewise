//! Lists two folders as one tree and compares the files in it.
use crate::settings::FolderRules;
use crate::text::diff::{self, Rules, same_text};
use crate::text::doc::decode;
use crate::text::runs::Effort;
use crate::text::syntax::{Highlight, Lang};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::SystemTime;

/// Dates this many seconds apart still count as equal.
const NEAR: u64 = 2;
/// Larger files are only compared byte by byte, whatever the rules say.
const MAX_TEXT: u64 = 64 << 20;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum State {
    Modified,
    OnlyLeft,
    OnlyRight,
    Unknown,
    Same,
}

/// What stands behind a name.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    /// A file or folder of its own, or a link to a file.
    Plain,
    /// A link to a folder. It is never entered, because it may lead in circles.
    FolderLink,
    /// A link that leads nowhere.
    DeadLink,
    /// A pipe, a socket or a device. Reading it could wait forever.
    Special,
    /// The name is all that may be known about it.
    Unread,
}

impl Sort {
    pub fn is_link(self) -> bool {
        matches!(self, Sort::FolderLink | Sort::DeadLink)
    }
}

#[derive(Clone, Debug)]
pub struct Meta {
    /// The real name on this side; on Windows the case may differ.
    pub name: OsString,
    pub size: u64,
    pub time: Option<SystemTime>,
    pub sort: Sort,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub name: String,
    /// The place in the tree, the same for both sides.
    pub rel: PathBuf,
    pub dir: bool,
    pub side: [Option<Meta>; 2],
    pub state: State,
    pub parent: usize,
    pub kids: Vec<usize>,
    pub note: Option<String>,
}

#[derive(Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub total: AtomicUsize,
    pub stop: AtomicBool,
}

impl Progress {
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// Parents always come before what is in them.
#[derive(Clone, Default)]
pub struct Tree {
    pub items: Vec<Item>,
    /// Files and folders the filters left out.
    pub left_out: usize,
}

/// `*` and `?` patterns separated by `;`. `*.*` means every file.
pub fn matches(list: &str, name: &str) -> bool {
    fn fit(p: &[char], n: &[char]) -> bool {
        let (mut i, mut k) = (0, 0);
        // The last star, and how much of the name it has taken so far.
        let mut star = None;
        while k < n.len() {
            match (p.get(i), star) {
                (Some('*'), _) => {
                    star = Some((i, k));
                    i += 1;
                }
                (Some(c), _) if *c == '?' || *c == n[k] => (i, k) = (i + 1, k + 1),
                (_, Some((at, taken))) => {
                    star = Some((at, taken + 1));
                    (i, k) = (at + 1, taken + 1);
                }
                _ => return false,
            }
        }
        p[i..].iter().all(|c| *c == '*')
    }
    let name: Vec<char> = name.to_lowercase().chars().collect();
    let mut all = list.split([';', ',']).map(str::trim).filter(|p| !p.is_empty());
    all.any(|p| p == "*.*" || fit(&p.to_lowercase().chars().collect::<Vec<_>>(), &name))
}

#[cfg(windows)]
fn hidden_or_system(_: &str, m: Option<&std::fs::Metadata>) -> (bool, bool) {
    use std::os::windows::fs::MetadataExt;
    m.map_or((false, false), |m| (m.file_attributes() & 2 != 0, m.file_attributes() & 4 != 0))
}

#[cfg(not(windows))]
fn hidden_or_system(name: &str, _: Option<&std::fs::Metadata>) -> (bool, bool) {
    (name.starts_with('.'), false)
}

/// Folders first, then by name whatever the case. Only Windows sees names that
/// differ just in case as the same file.
type Name = (bool, String, OsString);
type Listed = BTreeMap<Name, [Option<Meta>; 2]>;

/// Lists what is directly in a folder on both sides. An item that is left out on
/// one side is left out on the other too, or it would look as if it was missing.
fn list_both(t: &Tree, roots: &[PathBuf; 2], at: usize, rules: &FolderRules) -> (Listed, usize, Option<String>) {
    let (mut found, mut out, mut note) = (Listed::new(), BTreeSet::new(), None);
    for side in 0..2 {
        if let Some(p) = t.path(roots, side, at) {
            note = list_one(&p, side, rules, &mut found, &mut out).err().or(note);
        }
    }
    found.retain(|k, _| !out.contains(k));
    (found, out.len(), note)
}

/// Lists one folder of one side. What goes wrong with a single name doesn't stop
/// the others, but it is told: a name that was silently left out here would look
/// as if it was missing, and a mirror removes what is missing.
fn list_one(dir: &Path, side: usize, rules: &FolderRules, into: &mut Listed, out: &mut BTreeSet<Name>) -> Result<(), String> {
    let read = std::fs::read_dir(dir).map_err(|e| fail(dir, e))?;
    let mut done = Ok(());
    for e in read {
        let e = match e {
            Ok(e) => e,
            Err(e) => {
                done = Err(fail(dir, e));
                continue;
            }
        };
        let real = e.file_name();
        let name = real.to_string_lossy().into_owned();
        let own = match e.metadata() {
            // Somebody removed it just now.
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            own => own.ok(),
        };
        let (hidden, system) = hidden_or_system(&name, own.as_ref());
        let link = own.as_ref().is_some_and(|m| m.is_symlink());
        let m = if link { std::fs::metadata(e.path()).ok().or(own) } else { own };
        let sort = match &m {
            None => Sort::Unread,
            Some(m) if m.is_symlink() => Sort::DeadLink,
            Some(m) if m.is_dir() && link => Sort::FolderLink,
            Some(m) if m.is_dir() || m.is_file() => Sort::Plain,
            Some(_) => Sort::Special,
        };
        let dir = sort != Sort::FolderLink && m.as_ref().map_or_else(|| e.file_type().is_ok_and(|t| t.is_dir()), |m| m.is_dir());
        let size = m.as_ref().map_or(0, |m| m.len());
        let skip = (hidden && !rules.hidden_files)
            || (system && !rules.system_files)
            || if dir {
                rules.use_exclude_folders && matches(&rules.exclude_folders, &name)
            } else {
                (rules.use_include && !rules.include.trim().is_empty() && !matches(&rules.include, &name))
                    || (rules.use_exclude && matches(&rules.exclude, &name))
                    || (rules.skip_big && size > rules.big_bytes)
            };
        let key = (!dir, name.to_lowercase(), if cfg!(windows) { OsString::new() } else { real.clone() });
        if skip {
            out.insert(key);
        } else {
            into.entry(key).or_default()[side] = Some(Meta { name: real, size, time: m.and_then(|m| m.modified().ok()), sort });
        }
    }
    done
}

impl Tree {
    /// Lists both folders. Files that are on both sides stay `Unknown`.
    pub fn list(roots: &[PathBuf; 2], rules: &FolderRules, prog: &Progress) -> Result<Tree, String> {
        for p in roots {
            if !p.is_dir() {
                return Err(format!("The folder does not exist: {}", p.display()));
            }
            std::fs::read_dir(p).map_err(|e| fail(p, e))?;
        }
        let here = Some(Meta { name: OsString::new(), size: 0, time: None, sort: Sort::Plain });
        let root = Item {
            name: String::new(),
            rel: PathBuf::new(),
            dir: true,
            side: [here.clone(), here],
            state: State::Unknown,
            parent: 0,
            kids: vec![],
            note: None,
        };
        let mut t = Tree { items: vec![root], left_out: 0 };
        t.walk(roots, 0, rules, prog)?;
        t.settle();
        Ok(t)
    }

    fn walk(&mut self, roots: &[PathBuf; 2], at: usize, rules: &FolderRules, prog: &Progress) -> Result<(), String> {
        let (found, left_out, note) = list_both(self, roots, at, rules);
        self.left_out += left_out;
        // Where one side couldn't be read, nobody knows what is missing there.
        let doubt = note.is_some() || (self.items[at].state == State::Unknown && self.items[at].side.iter().any(Option::is_none));
        self.items[at].note = note.or(self.items[at].note.take());
        for ((file, ..), side) in found {
            if prog.stopped() {
                return Err("Stopped.".into());
            }
            prog.done.fetch_add(1, Ordering::Relaxed);
            let name = side.iter().flatten().next().unwrap().name.to_string_lossy().into_owned();
            let alone = side.iter().any(Option::is_none);
            let state = match &side {
                _ if doubt => State::Unknown,
                [Some(_), None] => State::OnlyLeft,
                [None, _] => State::OnlyRight,
                _ => State::Unknown,
            };
            let note = (doubt && alone).then(|| "The folder can't be read on the other side, so this may be there as well.".to_string());
            let id = self.items.len();
            let rel = self.items[at].rel.join(&name);
            self.items.push(Item { name, rel, dir: !file, side, state, parent: at, kids: vec![], note });
            self.items[at].kids.push(id);
            if !file {
                self.walk(roots, id, rules, prog)?;
            }
        }
        Ok(())
    }

    /// Where an item is on one side, if it is there.
    pub fn path(&self, roots: &[PathBuf; 2], side: usize, i: usize) -> Option<PathBuf> {
        self.items[i].side[side].as_ref()?;
        Some(self.place(&roots[side], side, i))
    }

    /// Where an item is or would be on one side.
    pub fn place(&self, root: &Path, side: usize, mut i: usize) -> PathBuf {
        let mut names = vec![];
        while i != 0 {
            let it = &self.items[i];
            names.extend(it.side[side].as_ref().or(it.side[1 - side].as_ref()).map(|m| &m.name));
            i = it.parent;
        }
        let mut p = root.to_path_buf();
        p.extend(names.into_iter().rev());
        p
    }

    /// The right folder becomes the left one.
    pub fn swap(&mut self) {
        for it in &mut self.items {
            it.side.swap(0, 1);
            it.state = match it.state {
                State::OnlyLeft => State::OnlyRight,
                State::OnlyRight => State::OnlyLeft,
                s => s,
            };
        }
    }

    /// Works out the states of folders from what is in them.
    pub fn settle(&mut self) {
        for i in (0..self.items.len()).rev() {
            let it = &self.items[i];
            if !it.dir || it.side.iter().any(|s| s.is_none()) {
                continue;
            }
            let kids = || it.kids.iter().map(|k| self.items[*k].state);
            let state = if kids().any(|s| matches!(s, State::Modified | State::OnlyLeft | State::OnlyRight)) {
                State::Modified
            } else if it.note.is_some() || kids().any(|s| s == State::Unknown) {
                State::Unknown
            } else {
                State::Same
            };
            self.items[i].state = state;
        }
    }

    /// The item at a place on one side, or the deepest folder in the tree that
    /// leads there.
    pub fn nearest(&self, side: usize, rel: &Path) -> usize {
        let mut at = 0;
        for name in rel.iter() {
            let is = |k: &&usize| self.items[**k].side[side].as_ref().is_some_and(|m| m.name == name);
            let Some(k) = self.items[at].kids.iter().find(is) else { break };
            at = *k;
        }
        at
    }

    /// Lists some items again, with everything below them. The files among them
    /// have to be compared after that.
    pub fn refresh(&mut self, roots: &[PathBuf; 2], chosen: &[usize], rules: &FolderRules) {
        for &i in chosen {
            let parent = self.items[i].parent;
            let old = self.items[i].clone();
            let (found, ..) = list_both(self, roots, parent, rules);
            // The same names, whether both, one or none of them are still there.
            let same = |m: &[Option<Meta>; 2]| {
                let names = |s: &[Option<Meta>; 2]| s.iter().flatten().map(|m| m.name.clone()).collect::<Vec<_>>();
                names(m).iter().any(|n| names(&old.side).contains(n))
            };
            let now = found.into_iter().find(|(k, m)| k.0 != old.dir && same(m));
            let it = &mut self.items[i];
            it.kids.clear();
            it.note = None;
            let Some((_, side)) = now else {
                it.side = [None, None];
                self.items[parent].kids.retain(|k| *k != i);
                continue;
            };
            it.state = match &side {
                [Some(_), None] => State::OnlyLeft,
                [None, _] => State::OnlyRight,
                _ => State::Unknown,
            };
            it.side = side;
            if it.dir {
                let _ = self.walk(roots, i, rules, &Progress::default());
            }
        }
        self.compact();
        self.settle();
    }

    /// Brings the items back into the order of the tree, without the lost ones.
    fn compact(&mut self) {
        fn add(old: &[Item], i: usize, parent: usize, new: &mut Vec<Item>) {
            let id = new.len();
            new.push(Item { parent, kids: vec![], ..old[i].clone() });
            for &k in &old[i].kids {
                let kid = new.len();
                new[id].kids.push(kid);
                add(old, k, id, new);
            }
        }
        let mut new = Vec::with_capacity(self.items.len());
        add(&self.items, 0, 0, &mut new);
        self.items = new;
    }

    /// An item and everything below it.
    pub fn below(&self, i: usize) -> Vec<usize> {
        let mut out = vec![i];
        let mut n = 0;
        while n < out.len() {
            out.extend(&self.items[out[n]].kids);
            n += 1;
        }
        out
    }

    /// The files whose contents have to be compared.
    pub fn pairs(&self, roots: &[PathBuf; 2]) -> Vec<Pair> {
        let open = |(i, it): (usize, &Item)| {
            let [Some(a), Some(b)] = &it.side else { return None };
            let wanted = !it.dir && it.state == State::Unknown;
            wanted.then(|| Pair { id: i, paths: [0, 1].map(|s| self.place(&roots[s], s, i)), meta: [a.clone(), b.clone()] })
        };
        self.items.iter().enumerate().filter_map(open).collect()
    }
}

pub struct Pair {
    pub id: usize,
    paths: [PathBuf; 2],
    meta: [Meta; 2],
}

pub type Verdict = (usize, State, Option<String>);

/// Compares files on several cores and hands over each result at once.
pub fn compare(pairs: &[Pair], rules: &FolderRules, prog: &Progress, tell: impl Fn(Verdict) + Send + Clone) {
    prog.done.store(0, Ordering::Relaxed);
    prog.total.store(pairs.len(), Ordering::Relaxed);
    let next = AtomicUsize::new(0);
    let cores = std::thread::available_parallelism().map_or(2, |n| n.get()).min(8);
    std::thread::scope(|s| {
        for _ in 0..cores.min(pairs.len()) {
            let (tell, next) = (tell.clone(), &next);
            s.spawn(move || {
                while let Some(p) = pairs.get(next.fetch_add(1, Ordering::Relaxed)).filter(|_| !prog.stopped()) {
                    tell(match same_files(p, rules) {
                        Ok(true) => (p.id, State::Same, None),
                        Ok(false) => (p.id, State::Modified, None),
                        Err(e) => (p.id, State::Unknown, Some(e)),
                    });
                    prog.done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
}

fn same_files(p: &Pair, rules: &FolderRules) -> Result<bool, String> {
    let ([a, b], [ma, mb]) = (&p.paths, &p.meta);
    if ma.sort.is_link() || mb.sort.is_link() {
        return Ok(ma.sort.is_link() && mb.sort.is_link() && std::fs::read_link(a).ok() == std::fs::read_link(b).ok());
    }
    for (m, p) in [(ma, a), (mb, b)] {
        match m.sort {
            Sort::Special => return Err(format!("{} is a pipe, a socket or a device, so it can't be compared.", p.display())),
            Sort::Unread => return Err(format!("Can't read {}. You may not have the right to do so.", p.display())),
            _ => {}
        }
    }
    let near = match (ma.time, mb.time) {
        (Some(x), Some(y)) => x.duration_since(y).unwrap_or_else(|e| e.duration()).as_secs() <= NEAR,
        _ => false,
    };
    if ma.size == mb.size && near && !rules.always_read {
        return Ok(true);
    }
    let loose = rules.as_text && rules.text.ignores_anything();
    if ma.size != mb.size && !loose {
        return Ok(false);
    }
    let same = ma.size == mb.size && same_bytes(a, b)?;
    if same || !loose || ma.size.max(mb.size) > MAX_TEXT {
        return Ok(same);
    }
    let read = |p: &Path| std::fs::read(p).map_err(|e| fail(p, e));
    Ok(match (decode(&read(a)?), decode(&read(b)?)) {
        (Some(x), Some(y)) => same_by_rules(a, &x.0, &y.0, &rules.text),
        _ => false,
    })
}

fn fail(p: &Path, e: std::io::Error) -> String {
    format!("Can't read {}: {e}", p.display())
}

fn same_bytes(a: &Path, b: &Path) -> Result<bool, String> {
    let mut fa = std::fs::File::open(a).map_err(|e| fail(a, e))?;
    let mut fb = std::fs::File::open(b).map_err(|e| fail(b, e))?;
    let (mut ba, mut bb) = (vec![0; 1 << 17], vec![0; 1 << 17]);
    loop {
        let n = fa.read(&mut ba).map_err(|e| fail(a, e))?;
        if n == 0 {
            return Ok(fb.read(&mut bb[..1]).map_err(|e| fail(b, e))? == 0);
        }
        match fb.read_exact(&mut bb[..n]) {
            Ok(()) if ba[..n] == bb[..n] => {}
            Err(e) if e.kind() != std::io::ErrorKind::UnexpectedEof => return Err(fail(b, e)),
            _ => return Ok(false),
        }
    }
}

/// Whether the file comparison would show no difference.
fn same_by_rules(path: &Path, a: &str, b: &str, rules: &Rules) -> bool {
    let quick = same_text(a, b, rules);
    if quick || !rules.ignore_comments {
        return quick;
    }
    let lang = Lang::of(path);
    let one = |s: &str| {
        let lines: Vec<String> = s.lines().map(String::from).collect();
        let colors = Highlight::new(lang, &lines);
        (lines, colors.spans)
    };
    let (a, b) = (one(a), one(b));
    let d = diff::compare(diff::Side { lines: &a.0, spans: &a.1 }, diff::Side { lines: &b.0, spans: &b.1 }, rules, &mut Effort::default());
    d.blocks.iter().all(|b| b.ignored)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::testing::{folder, put};

    /// Two folders with one of everything.
    pub fn both() -> [PathBuf; 2] {
        let root = folder("folders");
        let (l, r) = (root.join("l"), root.join("r"));
        put(l.join("same.txt"), "x");
        put(r.join("same.txt"), "x");
        put(l.join("sub/edit.txt"), "Hello World");
        put(r.join("sub/edit.txt"), "hello  world");
        put(l.join("new/deep/a.txt"), "a");
        put(r.join("gone.txt"), "g");
        put(r.join(".hidden"), "h");
        // Windows doesn't go by the name.
        if cfg!(windows) {
            assert!(std::process::Command::new("attrib").arg("+h").arg(r.join(".hidden")).status().unwrap().success());
        }
        [l, r]
    }

    pub fn scan(roots: &[PathBuf; 2], rules: &FolderRules) -> Tree {
        let prog = Progress::default();
        let mut t = Tree::list(roots, rules, &prog).unwrap();
        finish(&mut t, roots, rules);
        t
    }

    pub fn finish(t: &mut Tree, roots: &[PathBuf; 2], rules: &FolderRules) {
        let (tx, rx) = std::sync::mpsc::channel();
        compare(&t.pairs(roots), rules, &Progress::default(), move |v| tx.send(v).unwrap());
        for (i, s, n) in rx {
            (t.items[i].state, t.items[i].note) = (s, n);
        }
        t.settle();
    }

    pub fn state(t: &Tree, n: &str) -> State {
        t.items.iter().find(|i| i.rel == Path::new(n)).unwrap_or_else(|| panic!("{n}")).state
    }

    #[test]
    fn patterns() {
        assert!(matches("*.*", "Makefile") && matches("*.cs; *.vb", "A.CS") && matches("a?c*", "abcd"));
        assert!(!matches("", "a") && !matches("*.cs", "a.csx") && !matches("bin;obj", "bins"));
        assert!(matches("**a*b", "xaab") && matches("a*", "a") && !matches("a?", "a") && matches("*.tar.gz", "x.tar.tar.gz"));
        // Many stars must not take ages.
        assert!(!matches(&"*a".repeat(40).replace("a*", "a*?"), &"a".repeat(60)) && !matches(&("*a".repeat(40) + "b"), &"a".repeat(200)));
    }

    #[test]
    fn states_of_files_and_folders() {
        let roots = both();
        let mut rules = FolderRules::default();
        let t = scan(&roots, &rules);
        assert_eq!((t.items.len(), t.left_out), (8, 1));
        assert_eq!(state(&t, "same.txt"), State::Same);
        assert_eq!((state(&t, "sub"), state(&t, "sub/edit.txt")), (State::Modified, State::Modified));
        assert_eq!((state(&t, "new/deep/a.txt"), state(&t, "gone.txt")), (State::OnlyLeft, State::OnlyRight));
        rules.text.ignore_case = true;
        rules.text.ignore_spaces = true;
        assert_eq!(state(&scan(&roots, &rules), "sub"), State::Same);
        rules.as_text = false;
        assert_eq!(state(&scan(&roots, &rules), "sub"), State::Modified);
        // Each filter can be switched off without losing its text.
        rules = FolderRules { exclude: "*.txt".into(), exclude_folders: "sub".into(), hidden_files: true, ..FolderRules::default() };
        let names = |t: &Tree| t.items[1..].iter().map(|i| i.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&scan(&roots, &rules)), ["new", "deep", ".hidden"]);
        (rules.use_exclude, rules.use_exclude_folders) = (false, false);
        assert_eq!(scan(&roots, &rules).items.len(), 9);
    }

    #[test]
    fn comments_can_be_left_out() {
        let root = folder("comments");
        let roots = [root.join("l"), root.join("r")];
        put(roots[0].join("a.cs"), "x(); // one\n// gone\ny();\n");
        put(roots[1].join("a.cs"), "x(); // two\ny();\n");
        let mut rules = FolderRules::default();
        assert_eq!(state(&scan(&roots, &rules), "a.cs"), State::Modified);
        rules.text.ignore_comments = true;
        assert_eq!(state(&scan(&roots, &rules), "a.cs"), State::Same);
    }

    #[test]
    fn parts_can_be_read_again() {
        let roots = both();
        let rules = FolderRules::default();
        let mut t = scan(&roots, &rules);
        put(roots[1].join("sub/edit.txt"), "Hello World");
        put(roots[1].join("sub/more/b.txt"), "b");
        std::fs::remove_file(roots[1].join("gone.txt")).unwrap();
        let at = |t: &Tree, n: &str| t.items.iter().position(|i| i.rel == Path::new(n)).unwrap();
        let chosen = [at(&t, "sub"), at(&t, "gone.txt")];
        t.refresh(&roots, &chosen, &rules);
        finish(&mut t, &roots, &rules);
        assert_eq!(
            (state(&t, "sub/edit.txt"), state(&t, "sub/more/b.txt"), state(&t, "sub")),
            (State::Same, State::OnlyRight, State::Modified)
        );
        assert!(!t.items.iter().any(|i| i.name == "gone.txt"));
        assert!(t.items.iter().enumerate().skip(1).all(|(i, it)| it.parent < i && t.items[it.parent].kids.contains(&i)));
        assert_eq!(t.below(at(&t, "sub")).len(), 4);
        assert_eq!(
            (t.nearest(1, Path::new("sub/more/b.txt")), t.nearest(0, Path::new("sub/more/b.txt"))),
            (at(&t, "sub/more/b.txt"), at(&t, "sub"))
        );
        assert_eq!(t.nearest(0, Path::new("nowhere/x")), 0);
    }

    #[test]
    fn left_out_on_one_side_means_on_both() {
        let root = folder("sizes");
        let roots = [root.join("l"), root.join("r")];
        put(roots[0].join("big.txt"), "0123456789");
        put(roots[1].join("big.txt"), "01");
        let rules = FolderRules { skip_big: true, big_bytes: 5, ..FolderRules::default() };
        let t = scan(&roots, &rules);
        assert_eq!((t.items.len(), t.left_out), (1, 1));
    }

    #[cfg(unix)]
    #[test]
    fn links_that_lead_in_circles_end() {
        let root = folder("circle");
        let roots = [root.join("l"), root.join("r")];
        put(roots[0].join("a/b.txt"), "b");
        put(roots[1].join("a/b.txt"), "b");
        for r in &roots {
            std::os::unix::fs::symlink(".", r.join("a/loop")).unwrap();
        }
        let t = scan(&roots, &FolderRules::default());
        assert_eq!((t.items.len(), state(&t, "a/loop"), state(&t, "a")), (4, State::Same, State::Same));
    }

    /// Reading a pipe waits until somebody writes into it, which may be never.
    #[cfg(unix)]
    #[test]
    fn pipes_and_dead_links() {
        let root = folder("special");
        let roots = [root.join("l"), root.join("r")];
        for r in &roots {
            put(r.join("a.txt"), "a");
            assert!(std::process::Command::new("mkfifo").arg(r.join("pipe")).status().unwrap().success());
            std::os::unix::fs::symlink("/no/such/place", r.join("dead")).unwrap();
        }
        std::os::unix::fs::symlink("/no/such/place", roots[0].join("changed")).unwrap();
        std::os::unix::fs::symlink("/another/place", roots[1].join("changed")).unwrap();
        let t = scan(&roots, &FolderRules::default());
        assert_eq!((state(&t, "a.txt"), state(&t, "pipe")), (State::Same, State::Unknown));
        assert_eq!((state(&t, "dead"), state(&t, "changed")), (State::Same, State::Modified));
        assert!(t.items.iter().find(|i| i.name == "pipe").unwrap().note.as_ref().unwrap().contains("a pipe"));
    }
}
