use super::scan::tests::both;
use super::*;

fn view(roots: [PathBuf; 2], st: &Settings) -> FolderView {
    let [l, r] = roots;
    let mut v = FolderView::new(l, r);
    v.rescan(&Context::default(), st, None);
    settle(&mut v, st);
    v
}

/// Lets the work in the background finish.
fn settle(v: &mut FolderView, st: &Settings) {
    let (ctx, begun) = (Context::default(), Instant::now());
    while v.job.is_some() {
        v.poll(&ctx, st);
        assert!(begun.elapsed().as_secs() < 20);
        std::thread::sleep(Duration::from_millis(2));
    }
    v.arrange(st);
}

fn at(v: &FolderView, n: &str) -> usize {
    v.tree.items.iter().position(|i| i.rel == Path::new(n)).unwrap()
}

fn names(v: &FolderView) -> Vec<&str> {
    v.rows.iter().map(|r| v.tree.items[r.0].name.as_str()).collect()
}

fn said(v: &FolderView) -> Option<&str> {
    v.message.as_ref().map(|m| m.text.as_str())
}

const NONE: Modifiers = Modifiers::NONE;

#[test]
fn folders_with_changes_open_by_themselves() {
    let mut st = Settings::default();
    let mut v = view(both(), &st);
    assert_eq!(names(&v), ["new", "sub", "edit.txt", "gone.txt", "same.txt"]);
    st.hide_same = true;
    v.arrange(&st);
    assert_eq!(names(&v), ["new", "sub", "edit.txt", "gone.txt"]);
    v.run(Cmd::ExpandAll, &Context::default(), &mut st);
    v.sort = (Column::Name, true);
    v.arrange(&st);
    assert_eq!(names(&v), ["sub", "edit.txt", "new", "deep", "a.txt", "gone.txt"]);
    v.run(Cmd::CollapseAll, &Context::default(), &mut st);
    v.sort = (Column::State, false);
    v.arrange(&st);
    assert_eq!(names(&v), ["sub", "new", "gone.txt"]);
}

#[test]
fn stepping_through_differences() {
    let (mut st, ctx) = (Settings::default(), Context::default());
    let mut v = view(both(), &st);
    let mut seen = vec![];
    for _ in 0..4 {
        v.run(Cmd::Next, &ctx, &mut st);
        seen.push(v.tree.items[v.cursor].name.clone());
    }
    // A folder that is missing on the other side counts once.
    assert_eq!(seen, ["new", "edit.txt", "gone.txt", "gone.txt"]);
    assert_eq!(said(&v), Some("This is the last difference."));
    v.run(Cmd::Prev, &ctx, &mut st);
    assert_eq!(v.tree.items[v.cursor].name, "edit.txt");
}

#[test]
fn both_sides_have_a_selection_of_their_own() {
    let (mut st, ctx) = (Settings::default(), Context::default());
    let mut v = view(both(), &st);
    let (edit, gone, same) = (at(&v, "sub/edit.txt"), at(&v, "gone.txt"), at(&v, "same.txt"));
    v.click(edit, 0, NONE);
    // The file is only on the right, so a click on the left means the right.
    v.click(gone, 0, Modifiers::COMMAND);
    assert_eq!((v.chosen(0), v.chosen(1)), (vec![edit], vec![gone]));
    v.run(Cmd::CompareSelected, &ctx, &mut st);
    let Some(Event::Compare(What::Files(two))) = v.events.pop() else { panic!() };
    let [Some(a), Some(b)] = &two[..] else { panic!() };
    assert!(a.ends_with("l/sub/edit.txt") && b.ends_with("r/gone.txt"));
    v.click(edit, 0, NONE);
    v.click(same, 0, Modifiers::SHIFT);
    assert_eq!(v.chosen(0), [edit, same]);
    v.click(at(&v, "sub"), 0, Modifiers::COMMAND);
    assert_eq!(v.chosen(0), [at(&v, "sub"), same]);
    v.run(Cmd::SelectInvert, &ctx, &mut st);
    assert_eq!(v.chosen(0), [at(&v, "new")]);
}

#[test]
fn what_is_hidden_is_never_selected() {
    let (mut st, ctx) = (Settings::default(), Context::default());
    let mut v = view(both(), &st);
    v.run(Cmd::SelectAll, &ctx, &mut st);
    assert_eq!(v.picked[0].len(), 6);
    st.hide_same = true;
    v.arrange(&st);
    assert_eq!(v.picked[0].len(), 5);
    assert!(!v.picked[0].contains(&at(&v, "same.txt")));
    v.run(Cmd::SelectAll, &ctx, &mut st);
    assert_eq!(v.picked[0].len(), 5);
    v.run(Cmd::SelectInvert, &ctx, &mut st);
    assert!(v.picked[0].is_empty());
}

#[test]
fn copying_asks_first() {
    let (mut st, ctx) = (Settings::default(), Context::default());
    let mut v = view(both(), &st);
    v.click(at(&v, "gone.txt"), 1, NONE);
    // Nothing is selected on the left, and the selected file isn't there.
    v.run(Cmd::ToRight, &ctx, &mut st);
    assert!(v.ask.is_none() && v.message.take().unwrap().text.starts_with("Nothing to copy"));
    v.run(Cmd::ToLeft, &ctx, &mut st);
    let Some(ask) = v.ask.take() else { panic!() };
    v.do_it(&ctx, &st, ask);
    assert!(v.working() && !v.can(Cmd::Refresh));
    settle(&mut v, &st);
    assert_eq!(said(&v), Some("1 file copied."));
    assert_eq!(v.tree.items[at(&v, "gone.txt")].state, State::Same);
    // The selection survives a new comparison.
    assert_eq!(v.chosen(1), [at(&v, "gone.txt")]);
}

#[test]
fn a_saved_file_is_compared_again() {
    let (st, ctx) = (Settings::default(), Context::default());
    let mut v = view(both(), &st);
    let file = v.roots[1].join("sub/edit.txt");
    std::fs::write(&file, "Hello World").unwrap();
    v.saved(&file, &ctx, &st);
    settle(&mut v, &st);
    assert_eq!(v.tree.items[at(&v, "sub")].state, State::Same);
}

#[test]
fn finding_names_and_texts() {
    let (st, ctx) = (Settings::default(), Context::default());
    let mut v = view(both(), &st);
    v.find.text = "EDIT".into();
    v.look(&ctx);
    v.find_step(true);
    assert_eq!(v.tree.items[v.cursor].name, "edit.txt");
    (v.find.text, v.find.inside) = ("hello w".into(), true);
    v.look(&ctx);
    settle(&mut v, &st);
    assert_eq!(v.find.hits, [at(&v, "sub/edit.txt")]);
}

#[test]
fn another_folder_has_to_wait_for_a_copy() {
    let (st, ctx) = (Settings::default(), Context::default());
    let mut v = view(both(), &st);
    let was = v.roots.clone();
    v.start(&ctx, "Copying", true, |_, _| std::thread::sleep(Duration::from_millis(60)));
    // The dialog was opened before, and its answer comes now.
    v.picked(Purpose::Open(0), Some(was[1].clone()), &st);
    assert!(v.working() && v.roots == was && said(&v).unwrap().starts_with("Files are still being copied"));
}

#[test]
fn files_saved_during_a_comparison_are_compared_later() {
    let (st, ctx) = (Settings::default(), Context::default());
    let mut v = view(both(), &st);
    let (file, new) = (v.roots[1].join("sub/edit.txt"), v.roots[0].join("sub/new.txt"));
    v.start(&ctx, "Comparing", false, |_, _| std::thread::sleep(Duration::from_millis(60)));
    std::fs::write(&file, "Hello World").unwrap();
    v.saved(&file, &ctx, &st);
    settle(&mut v, &st);
    assert_eq!(v.tree.items[at(&v, "sub/edit.txt")].state, State::Same);
    // A file nobody knew before shows up as well.
    std::fs::write(&new, "new").unwrap();
    v.saved(&new, &ctx, &st);
    settle(&mut v, &st);
    assert_eq!(v.tree.items[at(&v, "sub/new.txt")].state, State::OnlyLeft);
}

#[test]
fn what_didnt_work_is_listed() {
    let (mut st, ctx) = (Settings::default(), Context::default());
    let mut v = view(both(), &st);
    v.run(Cmd::AllRight, &ctx, &mut st);
    let Some(ask) = v.ask.take() else { panic!() };
    std::fs::remove_file(v.roots[0].join("new/deep/a.txt")).unwrap();
    v.do_it(&ctx, &st, ask);
    settle(&mut v, &st);
    let Some(Ask::Failed(done)) = &v.ask else { panic!("{:?}", v.message) };
    assert!(done.say == "1 file copied." && done.failed.len() == 1 && done.failed[0].contains("a.txt"));
    assert_eq!(v.tree.items[at(&v, "sub/edit.txt")].state, State::Same);
}
