//! Compares all sides, at once when they are small and in the background when
//! they are large. Until a new result arrives, the old one follows every edit.
use crate::text::diff::{self, Diff, Region, Rules, Side};
use crate::text::doc::Change;
use crate::text::merge::{self, Open};
use crate::text::outline::outline;
use crate::text::runs::Effort;
use crate::text::structure;
use crate::text::syntax::{Highlight, Lang};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Texts up to this many lines are compared at once the first time.
const SMALL: usize = 6000;
/// Later on, a comparison that took longer than this moves to the background.
const QUICK: Duration = Duration::from_millis(12);
/// Pause in typing before a large text is compared again.
pub const PAUSE: Duration = Duration::from_millis(300);

/// Everything a result depends on.
#[derive(Clone, PartialEq, Debug)]
pub struct Key {
    pub revs: Vec<u64>,
    pub langs: Vec<Lang>,
    pub rules: Rules,
    pub outline: bool,
    /// Counts loaded files: a new file may start with the same revision.
    pub load: u64,
}

pub type Parts = Result<Vec<structure::Row>, &'static str>;

/// What is compared: all sides and, for three of them, the text the middle one
/// started as.
#[derive(Clone, Copy)]
pub struct Texts<'a> {
    pub sides: &'a [&'a [String]],
    pub origin: Option<&'a [String]>,
}

pub struct Outcome {
    pub diffs: Vec<Diff>,
    pub regions: Vec<Region>,
    /// The changes of the outer sides that the middle one doesn't hold yet.
    pub open: Vec<Open>,
    pub parts: Option<Parts>,
    /// Colors that were missing and had to be found first.
    pub colors: Vec<Option<Highlight>>,
    pub took: Took,
}

/// How long a comparison took, and for how many lines.
pub type Took = (Duration, usize);

/// `None` when it was called off.
pub fn compute(texts: Texts, colors: &[Option<&Highlight>], key: &Key, stop: Option<&AtomicBool>) -> Option<Outcome> {
    let begun = Instant::now();
    let Texts { sides: texts, origin } = texts;
    let gone = || stop.is_some_and(|s| s.load(Ordering::Relaxed));
    let new: Vec<Option<Highlight>> = std::thread::scope(|s| {
        let start = |p: usize| colors[p].is_none().then(|| (texts[p], key.langs[p]));
        // Several cores only pay off when a text is large.
        let jobs: Vec<_> = (0..texts.len())
            .map(|p| match start(p) {
                Some((t, l)) if t.len() > SMALL => (None, Some(s.spawn(move || Highlight::new(l, t)))),
                Some((t, l)) => (Some(Highlight::new(l, t)), None),
                None => (None, None),
            })
            .collect();
        jobs.into_iter().map(|(done, job)| done.or_else(|| job.and_then(|j| j.join().ok()))).collect()
    });
    if gone() {
        return None;
    }
    let none = Vec::new();
    let color = |p: usize| new[p].as_ref().or(colors[p]);
    let side = |p: usize| Side { lines: texts[p], spans: color(p).map_or(&none, |h| &h.spans) };
    let pair = |p: usize| diff::compare(side(p), side(p + 1), &key.rules, &mut Effort { stop, ..Effort::default() });
    let diffs: Vec<Diff> = if texts.len() == 3 && texts[1].len() > SMALL {
        std::thread::scope(|s| {
            let other = s.spawn(|| pair(1));
            let first = pair(0);
            Some(vec![first, other.join().ok()?])
        })?
    } else {
        (0..texts.len() - 1).map(pair).collect()
    };
    if gone() {
        return None;
    }
    let (mut regions, mut open) = (vec![], vec![]);
    if let [l, r] = &diffs[..] {
        regions = diff::regions3(l, r, texts[0], texts[2]);
        open = match origin.filter(|o| *o != texts[1]) {
            Some(o) => left_to_merge(o, [side(0), side(1), side(2)], &diffs, key, stop),
            // Nobody touched the middle so far.
            None => merge::open(&regions, &[], &l.blocks, &r.blocks),
        };
        show_open(&mut regions, &open);
        if gone() {
            return None;
        }
    } else {
        regions.extend(diff::regions2(&diffs[0]));
    }
    let parts = key.outline.then(|| {
        let last = texts.len() - 1;
        let blank = Highlight::default();
        let list = |p: usize| outline(key.langs[p], texts[p], color(p).unwrap_or(&blank));
        list(0).and_then(|a| structure::compare(&a, &list(last)?, texts[0], texts[last]))
    });
    Some(Outcome { diffs, regions, open, parts, colors: new, took: (begun.elapsed(), lines_in(texts)) })
}

/// The changes to `origin` that the middle side lacks, now that it is no longer
/// the original itself.
fn left_to_merge(origin: &[String], [l, mid, r]: [Side; 3], diffs: &[Diff], key: &Key, stop: Option<&AtomicBool>) -> Vec<Open> {
    let colors = if key.rules.ignore_comments { Highlight::new(key.langs[1], origin) } else { Highlight::default() };
    let o = Side { lines: origin, spans: &colors.spans };
    // Nobody will see these, so nothing has to be found inside of the lines.
    let rules = Rules { similar_lines: false, ..key.rules.clone() };
    let plain = Rules { similar_lines: false, ..Rules::default() };
    let find = |a: Side, b: Side, rules: &Rules| diff::compare(a, b, rules, &mut Effort { stop, ..Effort::default() });
    let (left, right, edits) = if origin.len() > SMALL {
        std::thread::scope(|s| {
            let left = s.spawn(|| find(l, o, &rules));
            let right = s.spawn(|| find(o, r, &rules));
            let edits = find(o, mid, &plain);
            (left.join().unwrap_or_default(), right.join().unwrap_or_default(), edits)
        })
    } else {
        (find(l, o, &rules), find(o, r, &rules), find(o, mid, &plain))
    };
    let changes = diff::regions3(&left, &right, l.lines, r.lines);
    merge::open(&changes, &edits.blocks, &diffs[0].blocks, &diffs[1].blocks)
}

/// Marks the regions that hold something open. A conflict somebody decided about
/// is none any more, even if all three texts still differ there.
pub fn show_open(regions: &mut [Region], open: &[Open]) {
    for r in regions {
        let near = open.partition_point(|o| o.at.end < r.r[1].start);
        let here = || open[near..].iter().take_while(|o| o.at.start <= r.r[1].end).filter(|o| diff::meets(&o.at, &r.r[1]));
        (r.open, r.conflict) = (here().next().is_some(), here().any(|o| o.conflict));
    }
}

fn lines_in(texts: &[&[String]]) -> usize {
    texts.iter().map(|t| t.len()).sum()
}

/// Whether the wait would be too short to notice.
pub fn at_once(texts: &[&[String]], last: Option<Took>) -> bool {
    let lines = lines_in(texts);
    // A large file may have come after a small one.
    let quick = |(time, of): Took| time.mul_f64(lines as f64 / of.max(1) as f64) < QUICK;
    last.map_or(lines <= SMALL, quick)
        && texts.iter().flat_map(|t| t.iter()).take(4 * SMALL).map(|l| l.len()).sum::<usize>() < 4_000_000
}

/// A comparison running in the background.
pub struct Job {
    pub key: Key,
    rx: Receiver<Option<Outcome>>,
    stop: Arc<AtomicBool>,
}

impl Job {
    pub fn start(texts: Vec<Vec<String>>, origin: Option<Arc<Vec<String>>>, colors: Vec<Option<Highlight>>, key: Key, ctx: eframe::egui::Context) -> Job {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (key2, stop2) = (key.clone(), stop.clone());
        std::thread::spawn(move || {
            let sides: Vec<&[String]> = texts.iter().map(|t| &t[..]).collect();
            let colors: Vec<Option<&Highlight>> = colors.iter().map(|c| c.as_ref()).collect();
            let texts = Texts { sides: &sides, origin: origin.as_ref().map(|o| &o[..]) };
            let _ = tx.send(compute(texts, &colors, &key2, Some(&stop2)));
            ctx.request_repaint();
        });
        Job { key, rx, stop }
    }

    /// `None` while it is still running.
    pub fn result(&self) -> Option<Option<Outcome>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// One region over everything, for texts that were never compared.
pub fn unknown(texts: &[&[String]]) -> Vec<Region> {
    let len = |p: usize| texts.get(p).map_or(0, |t| t.len());
    vec![Region { r: [0..len(0), 0..len(1), 0..len(2)], changed: [false; 2], conflict: false, ignored: true, moved: false, open: false }]
}

/// Keeps the regions in step with an edit on side `p`. The lines between two
/// regions stay equal in number on all sides, which the drawing relies on.
/// The sides in `later` changed as well, but their turn comes after this one:
/// until then their lines are not where the regions say.
pub fn follow(regions: &mut Vec<Region>, texts: &[&[String]], p: usize, c: Change, later: &[usize]) {
    let edit_end = c.at + c.old;
    let i = regions.partition_point(|r| r.r[p].end < c.at);
    let j = regions.partition_point(|r| r.r[p].start <= edit_end).max(i);
    let ends = |k: usize, q: usize| if k == 0 { 0 } else { regions[k - 1].r[q].end };
    let start = if i < j { regions[i].r[p].start.min(c.at) } else { c.at };
    let end = ends(j, p).max(edit_end);
    let mut r = [0..0, 0..0, 0..0];
    for (q, _) in texts.iter().enumerate() {
        let a = ends(i, q) + start - ends(i, p);
        let b = ends(j, q) + end - ends(j, p);
        r[q] = if q == p { a..b + c.new - c.old } else { a..b };
    }
    for g in &mut regions[j..] {
        g.r[p] = g.r[p].start + c.new - c.old..g.r[p].end + c.new - c.old;
    }
    let differ = |a: usize, b: usize| later.contains(&a) || later.contains(&b) || texts[a][r[a].clone()] != texts[b][r[b].clone()];
    let three = texts.len() == 3;
    let changed = [differ(0, 1), three && differ(1, 2)];
    let new = changed.contains(&true).then(|| Region {
        changed: if three { changed } else { [true, false] },
        conflict: three && changed == [true, true] && differ(0, 2),
        ignored: false,
        moved: false,
        open: true,
        r: r.clone(),
    });
    regions.splice(i..j, new);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn random(seed: u64) -> impl FnMut(usize) -> usize {
        let mut s = seed;
        move |n| {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (s >> 33) as usize % n
        }
    }

    fn key(n: usize) -> Key {
        Key { revs: vec![0; n], langs: vec![Lang::default(); n], rules: Rules::default(), outline: false, load: 0 }
    }

    fn regions(texts: &[&[String]]) -> Vec<Region> {
        let n = texts.len();
        compute(Texts { sides: texts, origin: None }, &vec![None; n], &key(n), None).unwrap().regions
    }

    /// Between the regions all sides must hold the same lines, after any edit.
    #[test]
    fn regions_follow_edits() {
        let mut rnd = random(3);
        for round in 0..300 {
            let n = 2 + round % 2;
            let mut texts: Vec<Vec<String>> = (0..n).map(|_| (0..1 + rnd(25)).map(|_| format!("l{}", rnd(6))).collect()).collect();
            fn all(t: &[Vec<String>]) -> Vec<&[String]> {
                t.iter().map(|t| &t[..]).collect()
            }
            let mut regions = regions(&all(&texts));
            for _ in 0..12 {
                let p = rnd(n);
                let at = rnd(texts[p].len() + 1);
                let old = rnd((texts[p].len() - at).min(4) + 1);
                let new = rnd(4);
                texts[p].splice(at..at + old, (0..new).map(|_| format!("l{}", rnd(6))).collect::<Vec<_>>());
                // Sometimes a second side changes before anyone looks.
                let twice = rnd(3) == 0;
                let q = (p + 1) % n;
                let mut second = None;
                if twice {
                    let at = rnd(texts[q].len() + 1);
                    let old = texts[q].len() - at;
                    texts[q].truncate(at);
                    second = Some(Change { at, old, new: 0 });
                }
                follow(&mut regions, &all(&texts), p, Change { at, old, new }, if twice { std::slice::from_ref(&q) } else { &[] });
                if let Some(c) = second {
                    follow(&mut regions, &all(&texts), q, c, &[]);
                }
                let mut pos = [0usize; 3];
                for r in regions.iter().map(|r| r.r.clone()).chain([[0, 1, 2].map(|q| texts.get(q).map_or(0..0, |t| t.len()..t.len()))]) {
                    for q in 1..n {
                        assert_eq!(texts[0][pos[0]..r[0].start], texts[q][pos[q]..r[q].start], "round {round}");
                    }
                    pos = [r[0].end, r[1].end, r[2].end];
                }
            }
        }
    }

    #[test]
    fn a_copied_change_is_gone_at_once() {
        let t = |s: &str| -> Vec<String> { s.split(' ').map(String::from).collect() };
        let (a, mut b) = (t("a b c d e"), t("a x y c d f"));
        let mut r = regions(&[&a, &b]);
        assert_eq!(r.len(), 2);
        b.splice(1..3, ["b".to_string()]);
        follow(&mut r, &[&a, &b], 1, Change { at: 1, old: 2, new: 1 }, &[]);
        assert_eq!((r.len(), r[0].r[1].clone()), (1, 4..5));
    }

    #[test]
    fn background_work_arrives_and_can_be_stopped() {
        let a: Vec<String> = (0..30_000).map(|i| format!("line {i}")).collect();
        let mut b = a.clone();
        b[77] = "x".into();
        let start = || Job::start(vec![a.clone(), b.clone()], None, vec![None, None], key(2), eframe::egui::Context::default());
        let (job, begun) = (start(), Instant::now());
        let out = loop {
            if let Some(r) = job.result() {
                break r.unwrap();
            }
            assert!(begun.elapsed().as_secs() < 20);
            std::thread::sleep(Duration::from_millis(2));
        };
        assert_eq!((out.regions.len(), out.colors[0].as_ref().unwrap().spans.len()), (1, 30_000));
        let stop = AtomicBool::new(true);
        assert!(compute(Texts { sides: &[&a, &b], origin: None }, &[None, None], &key(2), Some(&stop)).is_none());
        assert!(!at_once(&[&a, &b], None) && at_once(&[&a[..10], &b[..10]], None) && !at_once(&[&a[..10]], Some((PAUSE, 10))));
        let quick = Some((Duration::from_micros(500), 20));
        assert!(at_once(&[&a[..10], &b[..10]], quick) && !at_once(&[&a, &b], quick));
    }
}
