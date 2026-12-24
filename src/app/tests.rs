//! Uses the whole program the way a person does: with a mouse and a keyboard
//! that exist only inside the test, and in files of the test's own.
use super::*;
use crate::picker::{ANSWERS, ASKED};
use crate::robot::Robot;
use crate::testing::{folder, native, put, random, read};
use eframe::egui::{self, OutputCommand, RawInput, ViewportEvent, ViewportId};

/// A file that is let go over the window.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

/// A window without a screen.
struct Desk {
    ctx: Context,
    app: App,
    robot: Robot,
    time: f64,
    size: [f32; 2],
    title: String,
    /// What was copied last.
    copied: String,
    /// The program ended.
    ended: bool,
    paste: bool,
    /// Happens in the next frame.
    drop: Vec<PathBuf>,
    close: bool,
    /// What a screen reader was told about the last frame.
    nodes: Vec<(egui::accesskit::NodeId, egui::accesskit::Node)>,
}

impl Desk {
    fn new() -> Desk {
        ANSWERS.with(|a| a.borrow_mut().clear());
        ASKED.with(|a| a.borrow_mut().clear());
        let ctx = Context::default();
        theme::begin(&ctx);
        let mut d = Desk {
            ctx,
            app: App::new(Kept::at(None)),
            robot: Robot::default(),
            time: 0.0,
            size: [1280.0, 800.0],
            title: String::new(),
            copied: String::new(),
            ended: false,
            paste: false,
            drop: vec![],
            close: false,
            nodes: vec![],
        };
        d.settle();
        d
    }

    /// Files in a folder of their own, and the window that compares them.
    fn files(texts: &[&str]) -> (Desk, Vec<PathBuf>) {
        let dir = folder("app");
        let all: Vec<PathBuf> = ["one.txt", "two.txt", "three.txt"].iter().take(texts.len()).map(|n| dir.join(n)).collect();
        all.iter().zip(texts).for_each(|(p, t)| put(p.clone(), t));
        let mut d = Desk::new();
        d.app.open(&all);
        d.settle();
        (d, all)
    }

    /// Two folders with one of everything.
    fn folders() -> (Desk, PathBuf, PathBuf) {
        let dir = folder("app");
        let (l, r) = (dir.join("left"), dir.join("right"));
        put(l.join("same.txt"), "same");
        put(r.join("same.txt"), "same");
        put(l.join("sub/edit.txt"), "one\ntwo");
        put(r.join("sub/edit.txt"), "one\n2");
        put(l.join("new/deep/a.txt"), "a");
        put(r.join("gone.txt"), "g");
        let mut d = Desk::new();
        d.app.open(&[l.clone(), r.clone()]);
        d.settle();
        (d, l, r)
    }

    fn frame(&mut self) {
        let screen = Rect::from_min_size(Pos2::ZERO, self.size.into());
        let mut input = RawInput { screen_rect: Some(screen), time: Some(self.time), focused: true, ..Default::default() };
        if std::mem::take(&mut self.close) {
            input.viewports.get_mut(&ViewportId::ROOT).unwrap().events.push(ViewportEvent::Close);
        }
        if std::mem::take(&mut self.paste) {
            input.events.push(Input::Paste(self.robot.clipboard.clone()));
        }
        input.dropped_files = self.drop.drain(..).map(|p| std::sync::Arc::new(Dropped(p)) as egui::DroppedFileHandle).collect();
        self.robot.play(&mut input);
        self.time += 1.0 / 60.0;
        let app = &mut self.app;
        let out = crate::testing::draw(&self.ctx, input, |ui| app.frame(ui));
        self.nodes = out.platform_output.accesskit_update.map_or(vec![], |u| u.nodes);
        for c in out.platform_output.commands {
            if let OutputCommand::CopyText(text) = c {
                self.copied.clone_from(&text);
                self.robot.clipboard = text;
            }
        }
        for c in &out.viewport_output[&ViewportId::ROOT].commands {
            match c {
                ViewportCommand::Close => self.ended = true,
                ViewportCommand::Title(t) => self.title = t.clone(),
                ViewportCommand::RequestPaste => self.paste = true,
                _ => {}
            }
        }
    }

    /// Goes on until the robot and the work in the background are done.
    fn settle(&mut self) {
        let begun = Instant::now();
        let mut quiet = 0;
        while quiet < 4 {
            self.frame();
            quiet = if self.robot.done() && self.app.idle() { quiet + 1 } else { 0 };
            if !self.app.idle() {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(begun.elapsed().as_secs() < 20, "never came to rest: {:?}", self.app.why());
        }
        self.app.check();
    }

    /// Lets the robot follow a script.
    fn go(&mut self, script: &str) -> &mut Desk {
        self.robot.plan(script);
        self.settle();
        self
    }

    /// The next file dialog gets this answer.
    fn next_answer(&self, p: Option<&Path>) {
        ANSWERS.with(|a| a.borrow_mut().push(p.map(PathBuf::from)));
    }

    fn view(&self) -> &FileView {
        match self.app.front() {
            Some(View::Files(v)) => v,
            _ => panic!("no files are in front"),
        }
    }

    fn text(&self, p: usize) -> String {
        self.view().panes[p].doc.text()
    }

    fn sees(&self, name: &str) -> bool {
        spots::find(name).is_some()
    }

    /// Things to click or type into that a screen reader has no words for.
    fn nameless(&mut self) -> Vec<String> {
        use egui::accesskit::{Action, Node, Role};
        self.ctx.enable_accesskit();
        self.frame();
        self.frame();
        self.ctx.disable_accesskit();
        let nodes = &self.nodes;
        // The scroll bars of the library say what they are by their role.
        let said = |n: &Node| n.role() == Role::ScrollBar || [n.label(), n.value()].iter().flatten().any(|t| !t.trim().is_empty());
        let use_of = |n: &Node| n.supports_action(Action::Click) || n.supports_action(Action::Focus);
        let odd = nodes.iter().filter(|(_, n)| use_of(n) && !said(n));
        odd.map(|(id, n)| format!("{:?} {id:?} at {:?}", n.role(), n.bounds())).collect()
    }

    fn message(&self) -> &str {
        self.app.toast.as_ref().map_or("", |t| &t.0.text)
    }

    fn tabs(&self) -> Vec<String> {
        self.app.tabs.iter().map(|t| t.title()).collect()
    }
}

#[test]
fn the_start_page_leads_everywhere() {
    let mut d = Desk::new();
    assert_eq!((d.title.as_str(), d.sees("tool Save")), ("Sidewise", false));
    d.go("click card Files");
    assert_eq!((d.tabs().len(), d.view().panes.len(), d.title.as_str()), (1, 2, "Untitled – Sidewise"));
    d.go("click New comparison; wait 2; click card Three files");
    assert_eq!((d.tabs().len(), d.view().three()), (2, true));
    d.go("key Ctrl+W");
    assert_eq!(d.tabs().len(), 1);
    d.go("click New comparison; wait 2; click card Folders");
    assert_eq!(d.title, "Folders – Sidewise");
    d.go("key Ctrl+W; key Ctrl+W; click two files");
    assert_eq!((d.tabs(), d.view().regions.is_empty()), (vec!["Order (old).cs – Order (new).cs".to_string()], false));
    d.go("click New comparison; click three files; key Ctrl+Tab");
    assert_eq!((d.tabs().len(), d.view().three()), (2, false));
    d.go("key Ctrl+Shift+Tab; middle tab 1");
    assert!(!d.view().three() && d.tabs().len() == 1);
    // The start page goes away again without closing anything.
    d.go("click New comparison; key Escape");
    assert!(!d.app.home && d.tabs().len() == 1);
}

/// As it happens when the graphics card stops.
#[test]
fn another_window_goes_on_with_the_same() {
    let (mut d, _) = Desk::files(&["one\ntwo", "one\n2"]);
    d.go("type new");
    let title = std::mem::take(&mut d.title);
    d.ctx = Context::default();
    theme::begin(&d.ctx);
    d.app.move_over();
    d.go("type er ");
    // The cursor is where it was: at the first difference.
    assert_eq!((d.text(0).as_str(), d.title == title), ("one\nnewer two", true));
    assert!(d.message().contains("opened again"));
    d.go("key Ctrl+Z; key Ctrl+Z");
    assert_eq!(d.text(0), "one\ntwo");
}

/// Hebrew runs from right to left, also between words that don't.
#[test]
fn letters_go_where_the_mouse_is() {
    let (mut d, _) = Desk::files(&["0123456789ab\nsay שלום now\n0123456789ab\n", "x"]);
    let at = |line: usize, cells: f32| format!("click line 0 {line} @ {} 5", cells * 7.8255);
    // The word begins on its right side, and it goes on where it ends: on the left.
    d.go(&format!("{}; type א", at(2, 7.8)));
    assert_eq!(d.text(0).lines().nth(1), Some("say אשלום now"));
    d.go(&format!("key Ctrl+Z; {}; type ת", at(2, 4.2)));
    assert_eq!(d.text(0).lines().nth(1), Some("say שלוםת now"));
    // What stands behind the word is hit as well.
    d.go(&format!("key Ctrl+Z; {}; type !", at(2, 12.1)));
    assert_eq!(d.text(0).lines().nth(1), Some("say שלום now!"));
    // Up and down stay in the same place on screen.
    d.go(&format!("key Ctrl+Z; {}; key Down; type *", at(1, 5.0)));
    assert_eq!(d.text(0).lines().nth(1), Some("say שלו*ם now"));
    d.go(&format!("key Ctrl+Z; {}; key Down; key Down; type *", at(1, 5.0)));
    assert_eq!(d.text(0).lines().nth(2), Some("01234*56789ab"));
    d.go(&format!("key Ctrl+Z; {}; key Up; key Up; type *", at(3, 5.0)));
    assert_eq!(d.text(0).lines().next(), Some("01234*56789ab"));
    // A double click takes the word.
    d.go(&format!("key Ctrl+Z; {}; type hello", at(2, 6.2).replace("click", "double")));
    assert_eq!(d.text(0).lines().nth(1), Some("say hello now"));
}

/// These keys once ended the program, and with it everything that wasn't saved.
#[test]
fn hebrew_in_a_field() {
    let (mut d, _) = Desk::files(&["say שלום now\nשלום עולם", "x"]);
    let said = |d: &mut Desk| {
        d.go("key Ctrl+A; key Ctrl+C");
        d.copied.clone()
    };
    d.go("key Ctrl+F; type שלום; key End; key Ctrl+Delete; key Home; key End");
    assert_eq!(said(&mut d), "שלום");
    d.go("key End; key Backspace; type ם; key Ctrl+Backspace; type a");
    assert_eq!(said(&mut d), "a");
    d.go("type abc עולם; key Ctrl+A; key Ctrl+X; key Ctrl+V; key ArrowLeft; key Delete");
    assert_eq!(said(&mut d), "abc עול");
    // The mouse finds the letters where they are: the word ends on its left side.
    let field = spots::find("Find on this side").unwrap();
    let at = |x: f32| format!("click Find on this side @ {x} {}", field.height() / 2.0);
    d.go(&format!("type שלום; {}; type <", at(2.0)));
    assert_eq!(said(&mut d), "שלום<");
    d.go(&format!("type שלום; {}; type >", at(field.width() - 5.0)));
    assert_eq!(said(&mut d), ">שלום");
    d.go("type שלום עולם; double Find on this side; triple Find on this side; type x");
    assert_eq!(said(&mut d), "x");
}

#[test]
fn typing_and_saving() {
    let (mut d, f) = Desk::files(&["one\ntwo\n", "one\ntwo\n"]);
    d.go("click line 1 2 @ 2 5; type a new ");
    assert_eq!((d.text(1).as_str(), d.view().regions.len(), d.title.starts_with('•')), ("one\na new two\n", 1, true));
    d.go("key Ctrl+Z");
    assert_eq!((d.text(1).as_str(), d.title.starts_with('•')), ("one\ntwo\n", false));
    d.go("key Ctrl+Shift+Z; key End; key Enter; type three; key Ctrl+S");
    assert_eq!((read(&f[1]).as_str(), d.view().dirty()), ("one\na new two\nthree\n", false));
    d.go("key Shift+Home; key Delete; key Backspace; click save 1");
    assert_eq!(read(&f[1]), "one\na new two\n");
    // A new text has no place yet, so the program asks for one.
    let new = f[0].with_file_name("fresh.txt");
    d.next_answer(Some(&new));
    d.go("key Ctrl+N; click text 0; type hello; key Ctrl+S");
    assert_eq!((read(&new).as_str(), d.view().panes[0].name().as_str()), ("hello", "fresh.txt"));
    assert_eq!(ASKED.with(|a| a.borrow().last().unwrap().title), "Save as");
    // Both sides are new: one question after the other.
    let (one, two) = (f[0].with_file_name("new one.txt"), f[0].with_file_name("new two.txt"));
    d.next_answer(Some(&one));
    d.next_answer(Some(&two));
    d.go("key Ctrl+N; click text 0; type first; click text 1; type second; key Ctrl+Shift+S");
    assert_eq!((read(&one).as_str(), read(&two).as_str(), d.view().dirty()), ("first", "second", false));
}

#[test]
fn selecting_with_mouse_and_keys() {
    let (mut d, _) = Desk::files(&["first line\nsecond line\nthird line", "x"]);
    d.go("double line 0 2 @ 20 5; key Ctrl+C");
    assert_eq!(d.copied, "second");
    d.go("drag line 0 1 @ 0 5 to line 0 3 @ 0 5; key Ctrl+X");
    assert_eq!((d.copied.as_str(), d.text(0).as_str()), ("first line\nsecond line\n", "third line"));
    d.go("key Ctrl+End; key Enter; key Ctrl+V");
    assert_eq!(d.text(0), "third line\nfirst line\nsecond line\n");
    d.go("triple line 0 2 @ 5 5; key Ctrl+C");
    assert_eq!(d.copied, "first line\n");
    // The menu of the right button works on what is selected.
    d.go("right line 0 2 @ 5 5; click Cut");
    assert_eq!(d.text(0), "third line\nsecond line\n");
    d.go("key Ctrl+Home; key Shift+ArrowDown; key Tab");
    assert_eq!(d.text(0), "    third line\nsecond line\n");
    d.go("key Shift+Tab; key Ctrl+A; click menu Edit; click Copy");
    assert_eq!(d.copied, "third line\nsecond line\n");
    d.go("key Delete; click menu Edit; click Paste");
    assert_eq!(d.text(0), "third line\nsecond line\n");
}

#[test]
fn copying_changes_across() {
    let (mut d, _) = Desk::files(&["a\nb\nc\nd\ne", "a\nB\nc\nD\ne\nf"]);
    assert_eq!((d.view().regions.len(), d.view().active), (3, Some(0)));
    d.go("click copy 1 0");
    assert_eq!((d.text(1).as_str(), d.view().active), ("a\nB\nc\nd\ne\nf", Some(1)));
    d.go("key Alt+ArrowUp; click tool ToLeft");
    assert_eq!(d.text(0), "a\nB\nc\nd\ne");
    d.go("click menu Merge; click Copy all changes to the left");
    assert_eq!((d.text(0), d.view().regions.len()), (d.text(1), 0));
    // Each side remembers its own changes.
    d.go("key Ctrl+Z; key Ctrl+Z; key Ctrl+2; key Ctrl+Z; key Ctrl+Home; key Alt+ArrowDown; key Alt+ArrowRight");
    assert_eq!((d.text(0).as_str(), d.text(1).as_str()), ("a\nb\nc\nd\ne", "a\nb\nc\nD\ne\nf"));
    d.go("click tool Swap(0, 1)");
    assert_eq!((d.text(0).as_str(), d.text(1).as_str()), ("a\nb\nc\nD\ne\nf", "a\nb\nc\nd\ne"));
}

#[test]
fn closing_asks_about_changes() {
    let (mut d, f) = Desk::files(&["one", "two"]);
    d.go("click line 0 1 @ 0 5; type my ; key Ctrl+W");
    assert!(d.sees("Don't save") && d.tabs().len() == 1);
    // Keys must not reach the text behind the question.
    d.go("type xyz; key Escape");
    assert!(!d.sees("Don't save") && d.text(0) == "my one");
    d.go("type x");
    assert_eq!(d.text(0), "my xone", "the cursor comes back after the question");
    d.go("key Ctrl+W; click Don't save");
    assert_eq!((read(&f[0]).as_str(), d.tabs().len()), ("one", 0));
    d.go("key Ctrl+Shift+T; click line 0 1 @ 0 5; type my ; middle tab 0; key Enter");
    assert_eq!((read(&f[0]).as_str(), d.tabs().len(), d.app.home), ("my one", 0, true));
}

#[test]
fn quitting_saves_everything_first() {
    let (mut d, f) = Desk::files(&["one", "two"]);
    let more = f[0].with_file_name("more.txt");
    d.go("click line 0 1 @ 0 5; type my ; click line 1 1 @ 0 5; type your ; key Ctrl+T; click text 1; type new");
    d.close = true;
    d.settle();
    assert!(d.sees("Save all") && !d.ended);
    // Backing out of the file dialog stops everything.
    d.next_answer(None);
    d.go("click Save all");
    assert!(!d.ended && d.tabs().len() == 2);
    assert_eq!((read(&f[0]).as_str(), read(&f[1]).as_str()), ("my one", "your two"));
    d.next_answer(Some(&more));
    d.go("key Ctrl+Q; key Enter");
    assert!(d.ended && read(&more) == "new");
}

#[test]
fn files_changed_elsewhere_are_noticed() {
    let (mut d, f) = Desk::files(&["one", "two"]);
    let wait = || std::thread::sleep(Duration::from_millis(1000));
    put(f[0].clone(), "one and more");
    wait();
    d.settle();
    assert_eq!((d.text(0).as_str(), d.view().dirty()), ("one and more", false));
    assert!(d.message().contains("read again"));
    d.go("click line 0 1 @ 0 5; type my ");
    put(f[0].clone(), "another text");
    d.go("key Ctrl+S; click Cancel");
    assert_eq!((read(&f[0]).as_str(), d.view().dirty()), ("another text", true));
    wait();
    d.settle();
    // The notice offers both ways out.
    d.go("click Keep my version; key Ctrl+S");
    assert_eq!(read(&f[0]), "my one and more");
    d.go("type x");
    put(f[0].clone(), "third text");
    d.go("key Ctrl+S; click Save anyway");
    assert_eq!(read(&f[0]), "my xone and more");
    std::fs::remove_file(&f[0]).unwrap();
    d.go("type y; key Ctrl+S");
    assert_eq!(read(&f[0]), "my xyone and more");
}

#[test]
fn merging_three_files() {
    let (mut d, f) = Desk::files(&["A\nb\nc\nd\nE1\n", "a\nb\nc\nd\ne\n", "a\nb\nC\nd\nE2\n"]);
    assert_eq!(d.view().regions.len(), 3);
    d.go("click text 0; click tool AutoMerge; key Ctrl+Z");
    assert_eq!(d.text(1), "a\nb\nc\nd\ne\n", "the keys belong to the merged text now");
    d.go("click tool AutoMerge");
    assert_eq!(d.text(1), "A\nb\nC\nd\ne\n");
    assert!(d.view().regions[d.view().active.unwrap()].conflict && d.message().contains("1 conflict"));
    d.go("click Use left");
    assert_eq!(d.text(1), "A\nb\nC\nd\nE1\n");
    // The first time the merged file gets a name of its own.
    let to = f[1].with_file_name("merged.txt");
    d.next_answer(Some(&to));
    d.go("key Ctrl+S; type x; key Ctrl+S");
    assert_eq!((read(&f[1]).as_str(), read(&to).contains('x')), ("a\nb\nc\nd\ne\n", true));
    assert_eq!(ASKED.with(|a| a.borrow().len()), 1);
    for how in ["One above the other", "Middle file below", "Only middle and right", "Side by side"] {
        d.go(&format!("click menu View; click {how}; key Ctrl+3; type z"));
    }
    assert_eq!(d.text(2).matches('z').count(), 4);
}

fn merge_desk() -> (Desk, PathBuf) {
    let dir = folder("merge");
    let [mine, base, theirs, to] = ["mine", "base", "theirs", "to"].map(|n| dir.join(n));
    put(mine.clone(), "A\nb\nc\nd\ne\n");
    put(base.clone(), "a\nb\nc\nd\ne\n");
    put(theirs.clone(), "a\nb\nc\nd\nE\n");
    put(to.clone(), "<<<<<<<");
    let mut d = Desk::new();
    d.app.merge_tool([&mine, &base, &theirs], &to).unwrap();
    d.settle();
    (d, to)
}

#[test]
fn merging_for_another_program() {
    let (mut d, to) = merge_desk();
    assert_eq!((d.text(1).as_str(), d.app.code), ("a\nb\nc\nd\ne\n", 1));
    d.go("click tool AutoMerge; click Show the original");
    assert_eq!(d.text(1), "a\nb\nc\nd\ne\n");
    d.go("key Ctrl+2; type x");
    assert!(d.text(1).starts_with("a\n") && d.message().contains("common original"));
    d.go("click Show the merged file; wait 5; click Accept the result");
    assert_eq!((read(&to).as_str(), d.app.code, d.ended), ("A\nb\nc\nd\nE\n", 0, true));

    let (mut d, to) = merge_desk();
    d.go("click Take theirs");
    assert_eq!((read(&to).as_str(), d.app.code, d.ended), ("a\nb\nc\nd\nE\n", 0, true));

    // Leaving without an answer tells the other program so.
    let (mut d, to) = merge_desk();
    d.go("key Ctrl+W; key Escape");
    assert!(!d.ended);
    d.go("key Ctrl+Q; click Leave it as it is");
    assert_eq!((read(&to).as_str(), d.app.code, d.ended), ("<<<<<<<", 1, true));

    let (mut d, to) = merge_desk();
    d.go("click tool AutoMerge");
    d.close = true;
    d.settle();
    d.go("key Enter");
    assert_eq!((read(&to).as_str(), d.app.code, d.ended), ("A\nb\nc\nd\nE\n", 0, true));
}

#[test]
fn a_merge_is_not_accepted_by_accident() {
    // Nothing was merged: accepting now would lose the work of both.
    let (mut d, to) = merge_desk();
    d.go("click Accept the result");
    assert!(d.sees("Accept anyway") && !d.ended && read(&to) == "<<<<<<<");
    d.go("key Escape");
    assert!(!d.sees("Accept anyway") && !d.ended && d.app.code == 1);
    d.go("click Accept the result; key Enter");
    assert_eq!((read(&to).as_str(), d.app.code, d.ended), ("A\nb\nc\nd\nE\n", 0, true));

    // Whoever means it can do it, also while the original is shown.
    let (mut d, to) = merge_desk();
    d.go("click Show the original; click Accept the result; click Accept anyway");
    assert_eq!((read(&to).as_str(), d.app.code, d.ended), ("a\nb\nc\nd\ne\n", 0, true));
}

#[test]
fn a_merge_survives_reading_again() {
    let (mut d, to) = merge_desk();
    d.go("key F5");
    assert_eq!(d.text(1), "a\nb\nc\nd\ne\n", "the marks of Git are not the original");
    d.go("click tool AutoMerge");
    put(to.clone(), "written by somebody else");
    std::thread::sleep(Duration::from_millis(1000));
    d.settle();
    // It is told, but nothing is thrown away.
    assert!(d.text(1) == "A\nb\nc\nd\nE\n" && d.sees("Keep my version"));
}

#[test]
fn finding_and_replacing() {
    let (mut d, _) = Desk::files(&["cat dog cat\nCat bird\ncat", "x"]);
    d.go("click line 0 1 @ 0 5; key Ctrl+F; type cat; key Enter; key Enter");
    assert_eq!(d.view().status().place, "Line 1, column 12  (3 selected)");
    d.go("click Upper and lower case matter; key Escape; key Ctrl+H; click Replace with; type cow; click Replace all");
    assert_eq!(d.text(0), "cow dog cow\nCat bird\ncow");
    d.go("key Escape; key Ctrl+Z");
    assert_eq!(d.text(0), "cat dog cat\nCat bird\ncat");
    // A selected word is what somebody looks for.
    d.go("double line 0 2 @ 40 5; key Ctrl+R; click Replace with; key Ctrl+A; type fish; click Replace");
    assert_eq!(d.text(0), "cat dog cat\nCat fish\ncat");
    // Half a pattern is no reason to give up.
    d.go("click Find on this side; key Ctrl+A; type (; click Use a regular expression; key Escape; key F3");
    assert!(!d.message().is_empty());
}

#[test]
fn shortcuts_with_two_keys() {
    let (mut d, f) = Desk::files(&["one", "two"]);
    d.go("click line 0 1 @ 0 5; key Ctrl+E; key W");
    assert!(d.app.st.wrap && d.text(0) == "one");
    d.go("key Ctrl+E; key Ctrl+S");
    assert!(d.app.st.show_spaces);
    d.go("key Ctrl+E");
    assert_eq!(d.message().replace("Cmd", "Ctrl"), "Ctrl+E was pressed. Now press S or W.");
    d.go("key X");
    assert!(d.message().contains("means nothing here") && d.text(0) == "one");
    d.go("key Ctrl+E; click line 0 1 @ 0 5; type s");
    assert!(d.message().is_empty() && d.text(0) == "sone");
    d.go("key Ctrl+Z");
    d.next_answer(Some(&f[1]));
    d.go("key Ctrl+O; key 1");
    assert_eq!((d.text(0).as_str(), d.view().focus), ("two", 0));
    d.go("key Ctrl+B; key T; key Ctrl+B; key Escape; key Ctrl+1; type a");
    assert_eq!((d.text(0).as_str(), d.tabs().len()), ("atwo", 1));
}

#[test]
fn options_count_after_ok() {
    let (mut d, _) = Desk::files(&["one", "ONE"]);
    assert_eq!(d.view().regions.len(), 1);
    d.go("key Ctrl+Comma; click page Comparing; click Ignore upper and lower case; key Escape");
    assert!(!d.app.st.rules.ignore_case && d.app.options.is_none());
    d.go("click menu Tools; click Options…; click page Comparing; click Ignore upper and lower case; click page General; click Dark; click OK");
    assert!(d.app.st.rules.ignore_case && d.ctx.global_style().visuals.dark_mode);
    assert_eq!(d.view().status().text, "No differences");
    d.go("key Ctrl+Comma; click page Comparing; click Standard values for this page; key Enter");
    assert!(!d.app.st.rules.ignore_case && d.app.st.look == crate::settings::Look::Dark);
    // The toolbar offers the most important ones directly.
    d.go("click Ignore; wait 3; click Ignore upper and lower case; click Ignore spaces; click text 0; click text 0; type x");
    assert!(d.app.st.rules.ignore_case && d.app.st.rules.ignore_spaces);
    assert_eq!(d.text(0).len(), 4);
    for page in ["Text", "Colors", "Folders", "Filters"] {
        d.go(&format!("key Ctrl+Comma; click page {page}; click Standard values for this page; click OK"));
    }
    assert!(d.app.st.rules.ignore_case);
}

#[test]
fn copying_between_folders() {
    let (mut d, l, r) = Desk::folders();
    d.go("click 0 edit.txt; click Copy right; wait 3");
    assert!(d.sees("Copy") && read(r.join("sub/edit.txt")) == "one\n2");
    d.go("key Escape");
    assert_eq!(read(r.join("sub/edit.txt")), "one\n2");
    d.go("key Alt+ArrowRight; wait 3; key Enter");
    assert_eq!((read(r.join("sub/edit.txt")).as_str(), d.message()), ("one\ntwo", "1 file copied."));
    d.go("click Bring in line; wait 3; click Make the right side like the left…; wait 3; click Mirror");
    assert!(!r.join("gone.txt").exists() && read(r.join("new/deep/a.txt")) == "a");
    assert!(d.message().contains("moved to the trash"));
    d.go("click menu Copy; click Copy all differences to the right…");
    assert!(d.message().starts_with("Nothing to copy"));
    let to = l.with_file_name("else");
    d.next_answer(Some(&to));
    d.go("click 0 new; ctrl-click 0 same.txt; right 0 new; click Copy to a folder…; click Choose…; click Continue; wait 3; click Copy");
    assert_eq!((read(to.join("new/deep/a.txt")).as_str(), read(to.join("same.txt")).as_str()), ("a", "same"));
}

#[test]
fn changing_folders() {
    let (mut d, l, r) = Desk::folders();
    // Renaming proposes the name without its ending.
    d.go("click 0 same.txt; key F2; type equal; key Enter");
    assert!(l.join("equal.txt").exists() && r.join("equal.txt").exists() && !l.join("same.txt").exists());
    d.go("click 0 equal.txt; key F2; key Ctrl+A; type sub; key Enter; wait 2");
    assert!(d.sees("what is wrong") && l.join("equal.txt").exists());
    // The dialog stays, so that the name can be corrected at once.
    d.go("key Ctrl+A; type better.txt; click Rename it on both sides; key Enter");
    assert!(l.join("better.txt").exists() && r.join("equal.txt").exists());
    d.go("click 0 sub; click menu Edit; click New folder…; type inner; click Create it on both sides; key Enter");
    assert!(l.join("sub/inner").is_dir() && r.join("sub/inner").is_dir());
    d.go("click 1 gone.txt; key Delete; wait 3; key Escape");
    assert!(r.join("gone.txt").exists());
    d.go("key Delete; wait 3; key Enter");
    assert!(!r.join("gone.txt").exists() && d.message() == "1 item moved to the trash.");
    // In a text field Delete is only a key.
    d.go("click 0 sub; click path 0; key Delete; key Backspace; key Escape");
    assert!(l.join("sub").exists() && !d.sees("Move to the trash"));
    d.go("click menu Edit; click Copy the path");
    assert_eq!(PathBuf::from(&d.copied), l.join("sub"));
}

#[test]
fn files_open_from_folders() {
    let (mut d, _, r) = Desk::folders();
    d.go("double 0 edit.txt");
    assert_eq!((d.tabs().len(), d.text(0).as_str(), d.text(1).as_str()), (2, "one\ntwo", "one\n2"));
    d.go("click copy 0 0; key Ctrl+S; click tab 0");
    assert_eq!(read(r.join("sub/edit.txt")), "one\ntwo");
    // Its folder knows already that both files are equal now.
    d.go("click Only differences");
    assert!(!d.sees("0 edit.txt") && d.sees("0 new"));
    d.go("click Only differences; click 0 edit.txt; key Enter");
    assert_eq!((d.tabs().len(), d.app.cur), (2, 1));
    // One file of each side, compared with one another.
    d.go("click tab 0; click 0 same.txt; ctrl-click 1 gone.txt; key Enter");
    assert_eq!((d.text(0).as_str(), d.text(1).as_str()), ("same", "g"));
    d.go("click tab 0; click 0 new; click menu Compare; click Compare the selected items");
    assert_eq!(d.message(), "This folder is only on one side.");
    d.go("click 0 sub; right 0 sub; click Compare this folder on its own");
    assert_eq!(d.tabs().last().unwrap(), "sub");
}

#[test]
fn swapping_folders() {
    let (mut d, l, r) = Desk::folders();
    // What is selected moves along, and so does what a copy does with it.
    d.go("click 0 new; click tool Swap(0, 1)");
    assert!(d.sees("1 new") && !d.sees("0 new") && d.sees("0 gone.txt"));
    assert_eq!(d.tabs(), ["right – left"]);
    d.go("key Alt+ArrowLeft; wait 3; key Enter");
    assert!(read(r.join("new/deep/a.txt")) == "a" && read(l.join("new/deep/a.txt")) == "a");
    d.go("click tool Swap(0, 1); click 0 sub; key Ctrl+C");
    assert_eq!(PathBuf::from(&d.copied), l.join("sub"));
}

#[test]
fn finding_in_folders() {
    let (mut d, ..) = Desk::folders();
    d.go("key Ctrl+F; type EDIT; key Enter; key Escape; key Ctrl+C");
    assert!(d.copied.ends_with("edit.txt"));
    d.go("key Ctrl+Shift+F; key Ctrl+A; type same; key Enter");
    d.go("key Escape; key Ctrl+C");
    assert!(d.copied.ends_with("same.txt"), "{}", d.copied);
    // Typing a letter jumps to a name.
    d.go("type g; key Ctrl+C");
    assert!(d.copied.ends_with("gone.txt"));
}

#[test]
fn comparisons_can_be_saved_and_opened() {
    let (mut d, l, _) = Desk::folders();
    let file = l.with_file_name("mine.sidewise");
    d.go("click menu View; click Show dates; key Escape; key Ctrl+Comma; click page Filters; click Leave out these files:; type *.x; key Enter");
    assert_eq!((d.app.st.folders.exclude.as_str(), d.app.st.show_date), ("*.x", false));
    // The ending may be missing in the answer, and is added then.
    d.next_answer(Some(&l.with_file_name("mine")));
    d.go("click menu File; click Save this comparison…; key Ctrl+W");
    assert!(file.exists() && d.app.home);
    d.app.st.folders.exclude.clear();
    d.next_answer(Some(&file));
    d.go("click menu File; click Open a saved comparison…");
    assert_eq!((d.tabs(), d.app.st.folders.exclude.as_str()), (vec!["left – right".to_string()], "*.x"));
    // Opening it once more shows the tab that is there.
    d.app.open(std::slice::from_ref(&file));
    assert_eq!(d.tabs().len(), 1);
    let report = l.with_file_name("report.html");
    d.next_answer(Some(&report));
    d.go("click menu File; click Save a report…");
    assert!(read(report).contains(&native("sub/edit.txt")));
}

#[test]
fn what_was_compared_can_be_opened_again() {
    let (mut d, f) = Desk::files(&["one", "two"]);
    d.go("key Ctrl+W; click recent 0");
    assert_eq!(d.tabs(), ["one.txt – two.txt"]);
    d.go("click New comparison; click recent 0");
    assert_eq!(d.tabs().len(), 1);
    d.go("key Ctrl+N; click Paths used before; wait 2");
    d.go(&format!("click past {}", f[1].display()));
    assert_eq!(d.view().paths(), [None, Some(f[1].clone())]);
    d.go("key Ctrl+W; key Ctrl+Shift+T");
    assert_eq!((d.tabs().len(), d.view().paths()), (2, vec![None, Some(f[1].clone())]));
    d.go("click New comparison; move recent 0; click recent 0 @ 840 20");
    assert!(d.app.st.recent.is_empty() && d.app.home);
}

#[test]
fn files_can_be_dropped_and_pasted() {
    let (mut d, f) = Desk::files(&["one", "two"]);
    let third = f[0].with_file_name("my third.txt");
    put(third.clone(), "three");
    d.drop = vec![third.clone()];
    d.go("move text 1");
    assert_eq!((d.text(0).as_str(), d.text(1).as_str()), ("one", "three"));
    // Without a place the side in use is meant.
    d.go("key Ctrl+1");
    d.drop = vec![f[1].clone()];
    d.settle();
    assert_eq!(d.text(0), "two");
    d.robot.clipboard = format!("file://{}\nfile://{}\n", f[0].display(), third.display()).replace(' ', "%20");
    d.go("click New comparison; key Ctrl+V");
    assert_eq!((d.tabs().len(), d.text(0).as_str(), d.text(1).as_str()), (2, "one", "three"));
    // In a text it is only text.
    d.go("click text 0; key Ctrl+V");
    assert!(d.text(0).contains("file://"));
    let dir = f[0].parent().unwrap();
    d.robot.clipboard = dir.display().to_string();
    d.go("key Ctrl+D; key Ctrl+V; key Ctrl+V");
    assert_eq!(d.title, format!("{} – Sidewise", dir.file_name().unwrap().to_string_lossy()));
}

#[test]
fn escape_goes_back_one_step() {
    let (mut d, _) = Desk::files(&["one", "two"]);
    d.go("key Ctrl+F; key Escape");
    assert!(!d.sees("Find on this side") && d.tabs().len() == 1);
    d.go("key Ctrl+G; key Escape; key F1; key Escape; click menu File; key Escape; click tool Options; key Escape");
    assert_eq!(d.tabs().len(), 1);
    // In a path it only takes the cursor out of the field.
    d.go("click path 0; type zzz; key Escape");
    assert!(d.tabs().len() == 1 && !d.view().panes[0].doc.dirty());
    d.go("key Escape");
    assert!(d.app.home);
    d.go("key Escape");
    assert!(d.app.home && !d.ended);
}

#[test]
fn help_and_paths() {
    let (mut d, f) = Desk::files(&["one", "two\nthree\nfour"]);
    d.go("key F1; wait 3; type fold or show all");
    assert!(d.app.help.as_ref().is_some_and(|h| h.filter == "fold or show all"));
    d.go("click Close; click menu Help; click About Sidewise; key Enter");
    assert!(d.app.help.is_none() && d.text(0) == "one");
    d.go("key Ctrl+2; key Ctrl+G; wait 2; type 3; key Enter; type x");
    assert_eq!(d.text(1), "two\nthree\nxfour");
    d.go(&format!("key Ctrl+Shift+1; key Ctrl+A; type {}; key Enter", f[1].display()));
    assert_eq!(d.text(0), "two\nthree\nfour");
    d.go("key Ctrl+Shift+1; key Ctrl+A; type /no/such/file; key Enter");
    assert!(d.message().starts_with("The file does not exist") && d.text(0) == "two\nthree\nfour");
}

#[test]
fn what_is_missing_is_called_by_its_name() {
    let (mut d, l, r) = Desk::folders();
    let gone = r.with_file_name("nowhere");
    // It was given in the place of a folder, so nothing is looked up inside of one.
    d.app.open(&[l.clone(), gone.clone()]);
    d.settle();
    assert_eq!((d.message(), d.tabs().len()), (format!("There is no file or folder “{}”.", gone.display()).as_str(), 1));
    // A file and a folder still mean the file of the same name in there.
    d.app.open(&[l.join("same.txt"), r.clone()]);
    d.settle();
    assert_eq!((d.tabs().len(), d.text(1).as_str()), (2, "same"));
    d.go("key Ctrl+W");
    std::fs::rename(&r, &gone).unwrap();
    d.go("key F5");
    let Some(View::Folders(v)) = d.app.front() else { panic!("no folders are in front") };
    assert_eq!(v.failed.as_deref(), Some(format!("The folder does not exist: {}", r.display()).as_str()));
    std::fs::rename(&gone, &r).unwrap();
    d.go("key F5");
    assert!(d.sees("0 same.txt"));
}

#[test]
fn the_structure_leads_to_its_parts() {
    let code = "class A\n{\n    void One()\n    {\n        x();\n    }\n}\n";
    let more = code.replace("x();", "y();").replace("    }\n}\n", "    }\n    void Two()\n    {\n    }\n}\n");
    let dir = folder("structure");
    put(dir.join("a.cs"), code);
    put(dir.join("b.cs"), &more);
    let mut d = Desk::new();
    d.app.open(&[dir.join("a.cs"), dir.join("b.cs")]);
    d.settle();
    d.go("click tool Outline; wait 5; click Two()");
    assert_eq!((d.view().focus, d.view().status().place.as_str()), (1, "Line 7, column 1"));
    d.go("right One(); click Compare only this part");
    assert_eq!((d.tabs().len(), d.view().regions.len()), (2, 1));
    d.go("click tab 0; click Hide equal parts; click Close the structure");
    assert!(!d.view().outline && d.tabs().len() == 2);
}

/// Both files get shorter between two looks at the disk.
#[test]
fn both_files_change_at_once() {
    let long: String = (0..60).map(|i| format!("line {i}\n")).collect();
    for keys in ["key F5", "wait 5"] {
        let (mut d, f) = Desk::files(&[&long, &long.replace("line 50", "x"), &long.replace("line 55", "y")]);
        for (n, f) in f.iter().enumerate() {
            put(f.clone(), &long[..100 * (n + 1)]);
            // Another date, so that the change is noticed for sure.
            let later = std::time::SystemTime::now() + Duration::from_secs(5);
            std::fs::File::options().write(true).open(f).unwrap().set_modified(later).unwrap();
        }
        if keys != "key F5" {
            std::thread::sleep(Duration::from_millis(950));
        }
        d.go(keys);
        d.app.check();
        d.settle();
        assert_eq!((0..3).map(|p| d.text(p).len()).collect::<Vec<_>>(), [100, 200, 300], "{keys}");
    }
}

#[test]
fn a_patch_needs_a_difference() {
    let (mut d, _) = Desk::files(&["one\ntwo\n", "one\ntwo\n"]);
    d.go("click menu File; wait 5; click Save the changes as a patch…; wait 5");
    assert!(d.message().starts_with("Both files are equal") && !d.sees("Save the patch"));
}

#[test]
fn moving_through_a_long_text() {
    let long: String = (0..500).map(|i| format!("line {i}\n")).collect();
    let (mut d, _) = Desk::files(&[&long, &long.replace("line 250\n", "changed\n")]);
    // The first difference is on screen from the start.
    assert!(d.sees("line 0 251") && !d.sees("line 0 1"));
    d.go("click text 0; key Ctrl+Home; wait 2");
    assert!(d.sees("line 0 1") && d.sees("line 1 1"));
    d.go("move text 0; wheel 0 2000");
    assert!(!d.sees("line 0 1") && !d.sees("line 1 1"));
    d.go("click map @ 8 600");
    assert!(d.sees("line 0 480") && d.sees("line 1 480"));
    d.go("click tool Collapse; wait 3");
    assert!(d.sees("line 0 251") && !d.sees("line 0 200"));
    d.go("click tool Collapse; click map @ 8 600; click tool SyncScroll; key Ctrl+1; key Ctrl+Home; wait 2");
    assert!(d.sees("line 0 1") && !d.sees("line 1 1"));
    d.go("key Alt+ArrowDown; wait 2");
    assert!(d.sees("line 0 251") && d.sees("line 1 251"));
    d.go("drag gap 0 to 300 400; double gap 0; key Ctrl+Equals; key Ctrl+0; key Ctrl+Minus");
    assert_eq!(d.app.st.font_size, 12.0);
}

/// Presses keys and buttons at random; nothing may ever break.
fn play_wildly(d: &mut Desk, seed: u64, steps: usize) {
    let mut rnd = random(seed);
    let keys = "ArrowUp ArrowDown ArrowLeft ArrowRight Home End PageUp PageDown Enter Tab Backspace Delete A B C D E F G H L M N P R S T V X Y Z 1 2 3 F1 F2 F3 F5 F6 Escape Equals Minus 0 Comma Slash";
    let keys: Vec<&str> = keys.split(' ').collect();
    for n in 0..steps {
        let (x, y) = (rnd(1280), rnd(800));
        let m = ["", "", "", "Ctrl+", "Ctrl+", "Shift+", "Alt+", "Ctrl+Shift+", "Shift+Alt+", "Ctrl+Alt+"][rnd(10)];
        let step = match rnd(12) {
            0..=3 => format!("key {m}{}", keys[rnd(keys.len())]),
            4 => ["type ab c", "type לא"][rnd(2)].to_string(),
            5..=7 => format!("{} {x} {y}", ["click", "click", "right", "double", "triple", "middle", "ctrl-click", "shift-click"][rnd(8)]),
            // Most buttons are near the top.
            8 => format!("click {} {}", rnd(700), rnd(100)),
            9 => format!("drag {x} {y} to {} {}", rnd(1280), rnd(800)),
            10 => format!("move {x} {y}; wheel {} {}", rnd(400) as i32 - 200, rnd(1500) as i32 - 700),
            _ => format!("wait {}", rnd(4)),
        };
        println!("{n}: {step}");
        d.robot.plan(&step);
        while !d.robot.done() {
            d.frame();
            d.app.check();
        }
        if d.ended {
            return;
        }
        if n % 40 == 0 {
            d.settle();
            let odd = d.nameless();
            assert!(odd.is_empty(), "without a name: {odd:?}");
        }
    }
    d.settle();
}

fn wild_files(seed: u64) {
    let say = |i: usize| if i % 9 == 4 { "says (שלום عالم) 42 times" } else { "of some words" };
    let text: String = (0..60).map(|i| format!("\tline {i} {};\n", say(i))).collect();
    let other = text.replace("line 7", "Line 7").replace("line 30 of", "").replace("\tline 31 of some words;\n", "");
    let third = text.replace("line 7", "x").replace("line 50", "ä 漢字 → 😀");
    let (mut d, _) = Desk::files(&[text.as_str(), &other, &third][..2 + seed as usize % 2]);
    play_wildly(&mut d, seed + 11, 400);
}

fn wild_folders(seed: u64) {
    let (mut d, l, r) = Desk::folders();
    for i in 0..30 {
        put(l.join(format!("many/{i}.txt")), &format!("{i}"));
        put(r.join(format!("many/{i}.txt")), &format!("{}", i % 7));
    }
    d.go("key F5");
    play_wildly(&mut d, seed + 101, 400);
}

/// A few rounds each time, or those the variable ROUNDS names, such as 10-50.
fn each_round(play: impl Fn(u64)) {
    let var = std::env::var("ROUNDS").unwrap_or_default();
    let named = var.split_once('-').and_then(|(a, b)| Some(a.parse().ok()?..b.parse().ok()?));
    for n in named.unwrap_or(0..3) {
        // Only shown when something breaks: how to see it again.
        println!("--- ROUNDS={n}-{}", n + 1);
        play(n);
    }
}

#[test]
fn nothing_breaks_with_two_files() {
    each_round(|n| wild_files(n * 2));
}

#[test]
fn nothing_breaks_with_three_files() {
    each_round(|n| wild_files(n * 2 + 1));
}

#[test]
fn nothing_breaks_with_folders() {
    each_round(wild_folders);
}

#[test]
fn small_windows_work_too() {
    let (mut d, ..) = Desk::folders();
    for size in [[760.0, 460.0], [300.0, 200.0], [2600.0, 1400.0], [1.0, 1.0]] {
        d.size = size;
        d.settle();
        for key in ["key Ctrl+Comma", "key F1", "key Ctrl+F", "key Ctrl+T", "key Ctrl+H", "key Ctrl+N"] {
            d.go(key).go("key Escape");
        }
    }
}

/// Whoever can't see the window hears what there is to use.
#[test]
fn everything_has_a_name() {
    let mut all = vec![];
    let mut look = |d: &mut Desk, what: &str| all.extend(d.nameless().into_iter().map(|n| format!("{what}: {n}")));
    let (mut d, _) = Desk::files(&["A\nb\nc\nd\ne\n", "a\nb\nc\nd\ne\n", "a\nb\nc\nd\nE\n"]);
    look(&mut d, "three files");
    d.go("click New comparison");
    look(&mut d, "start page");
    let (mut d, _) = Desk::files(&["class A { void one() {} }\nb", "class A { void two() {} }\nc"]);
    look(&mut d, "two files");
    d.go("key Ctrl+H; type b; click tool Outline");
    look(&mut d, "finding and structure");
    for page in ["General", "Text", "Comparing", "Colors", "Folders", "Filters"] {
        d.go(&format!("key Escape; key Ctrl+Comma; click page {page}"));
        look(&mut d, page);
    }
    d.go("key Escape; key F1");
    look(&mut d, "shortcuts");
    let dialog = |(_, n): &&(_, egui::accesskit::Node)| n.role() == egui::accesskit::Role::Dialog;
    assert_eq!(d.nodes.iter().find(dialog).and_then(|(_, n)| n.label()), Some("Shortcuts"));
    let (mut d, ..) = Desk::folders();
    look(&mut d, "folders");
    d.go("key Ctrl+F; type a");
    look(&mut d, "finding in folders");
    d.go("key Escape; click menu View");
    look(&mut d, "menu");
    assert!(all.is_empty(), "{} without a name:\n{}", all.len(), all.join("\n"));
}
