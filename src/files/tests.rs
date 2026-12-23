use super::*;
use crate::settings::Settings;
use crate::testing::{random, rounds};

fn view(texts: &[&str]) -> FileView {
    let mut v = FileView::new(texts.iter().map(|t| Doc::from_text(t, Enc::Utf8, None)).collect());
    settle(&mut v, &Settings::default());
    v
}

/// Lets comparisons in the background finish.
fn settle(v: &mut FileView, st: &Settings) {
    let ctx = Context::default();
    let begun = Instant::now();
    loop {
        v.refresh(&ctx, st);
        if v.exact() && v.job.is_none() {
            return;
        }
        assert!(begun.elapsed().as_secs() < 30);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn run(v: &mut FileView, cmd: Cmd) {
    let mut st = Settings::default();
    v.run(cmd, &Context::default(), &mut st);
    settle(v, &st);
}

#[test]
fn merging_two() {
    let mut v = view(&["a\nb\nc\nd\n", "a\nX\nc\nd\nnew\n"]);
    assert_eq!((v.regions.len(), v.active), (2, Some(0)));
    run(&mut v, Cmd::ToRight);
    assert_eq!(v.panes[1].doc.text(), "a\nb\nc\nd\nnew\n");
    assert_eq!((v.regions.len(), v.active), (1, Some(0)));
    run(&mut v, Cmd::ToLeft);
    assert!(v.regions.is_empty() && v.active.is_none());
    run(&mut v, Cmd::Activate(1));
    run(&mut v, Cmd::Undo);
    assert_eq!(v.panes[1].doc.text(), "a\nX\nc\nd\nnew\n");
    run(&mut v, Cmd::AllLeft);
    assert_eq!(v.panes[0].doc.text(), v.panes[1].doc.text());
}

#[test]
fn merging_three() {
    let mut v = view(&["A\nb\nc\nd\nE1\n", "a\nb\nc\nd\ne\n", "a\nb\nC\nd\nE2\n"]);
    run(&mut v, Cmd::AutoMerge);
    assert_eq!(v.panes[1].doc.text(), "A\nb\nC\nd\ne\n");
    assert_eq!(v.regions.iter().filter(|r| r.conflict).count(), 1);
    assert!(v.regions[v.active.unwrap()].conflict);
    run(&mut v, Cmd::ToLeft);
    assert_eq!(v.panes[1].doc.text(), "A\nb\nC\nd\nE2\n");
}

#[test]
fn blocks_can_be_put_before_and_after() {
    let mut v = view(&["1\nleft\n2", "1\nright\n2"]);
    run(&mut v, Cmd::AfterRight);
    assert_eq!(v.panes[1].doc.text(), "1\nright\nleft\n2");
    run(&mut v, Cmd::Undo);
    run(&mut v, Cmd::Next);
    run(&mut v, Cmd::BeforeLeft);
    assert_eq!(v.panes[0].doc.text(), "1\nright\nleft\n2");
    run(&mut v, Cmd::Undo);
    run(&mut v, Cmd::Next);
    run(&mut v, Cmd::RemoveBlock);
    assert_eq!(v.panes[0].doc.text(), "1\n2");
}

#[test]
fn swapping_keeps_the_place() {
    let mut v = view(&["a\nb\nc\nd", "a\nX\nc\nY"]);
    run(&mut v, Cmd::Next);
    assert_eq!(v.active, Some(1));
    run(&mut v, Cmd::Swap(0, 1));
    assert_eq!((v.active, v.focus, v.panes[0].doc.lines[3].as_str()), (Some(1), 1, "Y"));
}

/// An original and two versions of it with a few changes each. With `twins` some
/// lines are there more than once.
fn versions(rnd: &mut impl FnMut(usize) -> usize, twins: bool) -> [String; 3] {
    let base: Vec<String> =
        (0..6 + rnd(14)).map(|i| if twins && rnd(4) == 0 { ["", "}", "x"][rnd(3)].into() } else { format!("line {i}") }).collect();
    let mut edit = |side: &str| {
        let mut v = base.clone();
        for k in 0..1 + rnd(3) {
            let at = rnd(v.len() + 1);
            match rnd(3) {
                0 => v.insert(at, if twins && rnd(4) == 0 { "}".into() } else { format!("{side} adds {k}") }),
                1 if at < v.len() => drop(v.remove(at)),
                _ if at < v.len() => v[at] = format!("{side} writes {k}"),
                _ => {}
            }
        }
        v.join("\n") + "\n"
    };
    let (left, right) = (edit("left"), edit("right"));
    [left, base.join("\n") + "\n", right]
}

fn view_of(texts: &[String; 3]) -> FileView {
    view(&texts.each_ref().map(|t| t.as_str()))
}

fn middle(v: &FileView) -> String {
    v.panes[1].doc.text()
}

/// Both sides took one of two equal lines away, and one of them did more.
#[test]
fn the_same_change_is_made_only_once() {
    for (left, base, right, want) in [("a\nb\n", "a\nb\n\n", "A\nb\n", "A\nb\n"), ("b\nc\nd\n", "b\nb\nc\nd\n", "b\nc\nD\n", "b\nc\nD\n")] {
        let mut v = view(&[left, base, right]);
        run(&mut v, Cmd::AutoMerge);
        assert_eq!((middle(&v).as_str(), v.missing()), (want, (0, 0)));
    }
}

/// What was written above and below a new line doesn't decide about it.
#[test]
fn writing_next_to_a_change_does_not_hide_it() {
    let mut v = view(&["one\n\ntwo\n", "one\n\ntwo\n", "one\nnew\n\ntwo\n"]);
    for line in [2, 0] {
        v.move_to(1, Pos { line, col: 0 }, false);
        v.type_in(1, "my ", false);
        settle(&mut v, &Settings::default());
    }
    assert_eq!(v.missing(), (0, 1));
    run(&mut v, Cmd::AutoMerge);
    assert_eq!((middle(&v).as_str(), v.missing()), ("my one\nnew\n\nmy two\n", (0, 0)));
    // But what was written in its place does.
    run(&mut v, Cmd::Undo);
    v.move_to(1, Pos { line: 0, col: 6 }, false);
    v.type_in(1, "\nother", false);
    settle(&mut v, &Settings::default());
    assert_eq!(v.missing(), (0, 0));
}

#[test]
fn merging_again_changes_nothing() {
    let mut v = view(&["A\nb\nc\nd\ne\n", "a\nb\nc\nd\ne\n", "a\nb\nc\nd\nE\n"]);
    assert_eq!(v.missing(), (0, 2));
    run(&mut v, Cmd::AutoMerge);
    // The left side still has an "e" and the right one an "a", but nobody wrote these.
    assert_eq!((middle(&v).as_str(), v.missing(), v.regions.len()), ("A\nb\nc\nd\nE\n", (0, 0), 2));
    assert!(!v.can(Cmd::AutoMerge) && v.regions.iter().all(|r| !r.open));
    run(&mut v, Cmd::AutoMerge);
    assert_eq!(middle(&v), "A\nb\nc\nd\nE\n");
    run(&mut v, Cmd::Undo);
    assert_eq!((middle(&v).as_str(), v.missing()), ("a\nb\nc\nd\ne\n", (0, 2)));
}

/// Whatever was taken over by hand before, "Merge" adds just the rest.
#[test]
fn changes_can_be_merged_in_any_order() {
    let mut rnd = random(21);
    let mut tried = 0;
    for round in 0..rounds(250) {
        let texts = versions(&mut rnd, false);
        let mut v = view_of(&texts);
        if v.missing().0 > 0 {
            continue;
        }
        tried += 1;
        let mut whole = view_of(&texts);
        run(&mut whole, Cmd::AutoMerge);
        let want = middle(&whole);
        for _ in 0..rnd(6) {
            let live: Vec<usize> = v.live().collect();
            if live.is_empty() {
                break;
            }
            v.active = Some(live[rnd(live.len())]);
            let cmd = [Cmd::ToRight, Cmd::ToLeft][rnd(2)];
            if v.can(cmd) {
                run(&mut v, cmd);
            }
            if rnd(4) == 0 {
                run(&mut v, Cmd::Undo);
            }
        }
        let before = middle(&v);
        run(&mut v, Cmd::AutoMerge);
        assert_eq!(middle(&v), want, "round {round}\n{texts:?}\nbefore {before:?}");
        assert_eq!(v.missing(), (0, 0), "round {round}");
    }
    assert!(tried > 80, "{tried}");
}

/// What the person writes into the merged text is never taken away again, and
/// a second "Merge" has nothing to do.
#[test]
fn merging_keeps_what_was_written() {
    let mut rnd = random(5);
    for round in 0..rounds(250) {
        let texts = versions(&mut rnd, true);
        let mut v = view_of(&texts);
        let mut mine = vec![];
        for k in 0..1 + rnd(3) {
            let line = rnd(v.panes[1].doc.lines.len());
            let word = format!("typed {k} ");
            v.focus = 1;
            v.move_to(1, Pos { line, col: 0 }, false);
            v.type_in(1, &word, false);
            mine.push(word);
            settle(&mut v, &Settings::default());
        }
        run(&mut v, Cmd::AutoMerge);
        let after = middle(&v);
        assert!(mine.iter().all(|w| after.contains(w.as_str())), "round {round}\n{texts:?}\n{after:?}");
        assert_eq!(v.missing().1, 0, "round {round}\n{texts:?}\n{after:?}");
        run(&mut v, Cmd::AutoMerge);
        assert_eq!(middle(&v), after, "round {round}");
    }
}

/// Only what the person writes at the place of a change decides about it. All
/// other changes get into the merged text, however close they are.
#[test]
fn merging_loses_nothing() {
    let mut rnd = random(77);
    let mut tried = 0;
    for round in 0..rounds(250) {
        let texts = versions(&mut rnd, true);
        let mut v = view_of(&texts);
        let all: Vec<Region> = v.regions.iter().filter(|r| !r.conflict).cloned().collect();
        // From the last line to the first, so that the numbers stay right.
        let mut lines: Vec<(usize, bool)> = (0..1 + rnd(5)).map(|_| (rnd(v.panes[1].doc.lines.len()), rnd(3) == 0)).collect();
        lines.sort_unstable_by(|a, b| b.cmp(a));
        lines.dedup_by_key(|l| l.0);
        for (line, more) in &lines {
            v.focus = 1;
            let end = v.panes[1].doc.lines[*line].chars().count();
            v.move_to(1, Pos { line: *line, col: if *more { end } else { 0 } }, false);
            v.type_in(1, if *more { "\ntyped" } else { "typed " }, false);
            settle(&mut v, &Settings::default());
        }
        run(&mut v, Cmd::AutoMerge);
        let decided = |o: &Range<usize>| {
            lines.iter().any(|(l, more)| match more {
                false => o.contains(l),
                true if o.is_empty() => o.start == l + 1,
                true => o.start < l + 1 && l + 1 < o.end,
            })
        };
        for r in all.iter().filter(|r| !decided(&r.r[1])) {
            let side = if r.changed[0] { 0 } else { 2 };
            for new in &v.panes[side].doc.lines[r.r[side].clone()] {
                // Other lines may be there more than once.
                if new.contains("left") || new.contains("right") {
                    tried += 1;
                    let there = v.panes[1].doc.lines.contains(new);
                    assert!(there, "round {round}, wrote in {lines:?}\n{texts:?}\nlost {new:?} in\n{:?}", middle(&v));
                }
            }
        }
        assert_eq!(v.missing().1, 0, "round {round}");
    }
    assert!(tried > 200, "{tried}");
}

/// Where Git merges without a conflict, the result here is the same. Only when equal
/// lines changed places there are two ways to see it: then one may ask where the
/// other is sure, or keep one more of these lines.
#[test]
fn merges_are_those_of_git() {
    let git = |args: &[&std::ffi::OsStr]| std::process::Command::new("git").arg("merge-file").arg("-p").args(args).output();
    let dir = crate::testing::folder("git");
    let files = ["left", "base", "right"].map(|n| dir.join(n));
    let mut rnd = random(8);
    let (mut same, mut careful, mut odd) = (0, 0, 0);
    let clear = |t: &str| t.lines().filter(|l| !["", "}", "x"].contains(l)).map(String::from).collect::<Vec<_>>();
    for round in 0..rounds(200) {
        let texts = versions(&mut rnd, true);
        files.iter().zip(&texts).for_each(|(f, t)| std::fs::write(f, t).unwrap());
        let Ok(out) = git(&files.each_ref().map(|f| f.as_os_str())) else { return };
        let mut v = view_of(&texts);
        let conflicts = v.missing().0;
        run(&mut v, Cmd::AutoMerge);
        match out.status.code().unwrap() {
            0 if conflicts > 0 => odd += 1,
            0 => {
                let (here, there) = (middle(&v), String::from_utf8(out.stdout).unwrap());
                assert_eq!(clear(&here), clear(&there), "round {round}\n{texts:?}\n{here:?}\n{there:?}");
                if here == there { same += 1 } else { odd += 1 }
            }
            // Git also stops at changes to neighbouring lines.
            _ => careful += 1,
        }
    }
    println!("{same} equal, {odd} seen in another way, {careful} only a conflict there");
    assert!(same > 60 && careful > 20 && odd * 500 <= same, "{same} {careful} {odd}");
}

/// The comparison of a large text takes a while, and a report may come first.
#[test]
fn a_report_is_right_at_any_time() {
    let long: String = (0..9000).map(|i| format!("line {i}\n")).collect();
    let mut v = FileView::new([&long, &long.replace("line 50\n", "x\n")].map(|t| Doc::from_text(t, Enc::Utf8, None)).into());
    let st = Settings::default();
    v.refresh(&Context::default(), &st);
    assert!(!v.exact());
    let early = v.report(&st);
    assert!(early.contains("1 difference<") && early.contains("line 48") && !early.contains("line 60<"));
    settle(&mut v, &st);
    assert!(v.report(&st) == early);
}

#[test]
fn a_large_file_after_a_small_one_goes_to_the_background() {
    let mut v = view(&["a", "b"]);
    let long: String = (0..100_000).map(|i| format!("{i}\n")).collect();
    v.put(0, Doc::from_text(&long, Enc::Utf8, None));
    v.put(1, Doc::from_text(&long.replace('7', "x"), Enc::Utf8, None));
    v.refresh(&Context::default(), &Settings::default());
    assert!(v.job.is_some());
}
