use super::*;
use crate::settings::Settings;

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
