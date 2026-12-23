//! The window around the comparisons: which ones are open, and everything that
//! concerns more than one of them.
mod bars;
mod keys;
mod options;
mod start;
mod windows;

use crate::command::Cmd;
use crate::files::{self, FileView, Saved};
use crate::folders::{self, FolderView};
use crate::icons::{self, Icon};
use crate::note::{self, Note};
use crate::picker::{self, Pick, Picking, Want};
use crate::session::{self, Session, What};
use crate::settings::{Kept, Layout, Place, Settings};
use crate::text::doc::Doc;
use crate::theme;
use crate::widgets::{self, spots, Tool};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Button, Color32, Context, Event, Frame, Id, Key, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, TextEdit,
    TopBottomPanel, Ui, ViewportCommand,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

enum View {
    Files(Box<FileView>),
    Folders(Box<FolderView>),
}

impl View {
    fn id(&self) -> Id {
        match self {
            View::Files(v) => v.id,
            View::Folders(v) => v.id,
        }
    }

    /// The part of the window that takes the keys.
    fn keys_id(&self) -> Id {
        match self {
            View::Files(v) => v.text_id(v.focus),
            View::Folders(v) => v.list_id(),
        }
    }

    fn title(&self) -> String {
        match self {
            View::Files(v) => v.title(),
            View::Folders(v) => v.title(),
        }
    }

    fn icon(&self) -> Icon {
        match self {
            View::Files(v) if v.three() => Icon::Three,
            View::Files(_) => Icon::Files,
            View::Folders(_) => Icon::Folders,
        }
    }

    fn what(&self) -> What {
        match self {
            View::Files(v) => What::Files(v.paths()),
            View::Folders(v) => What::Folders(v.paths()),
        }
    }

    /// Whether a dialog of this comparison is open.
    fn asking(&self) -> bool {
        match self {
            View::Files(v) => v.asking(),
            View::Folders(v) => v.asking(),
        }
    }

    fn can(&self, cmd: Cmd) -> bool {
        match self {
            View::Files(v) => v.can(cmd),
            View::Folders(v) => v.can(cmd),
        }
    }

    fn unsaved(&self) -> bool {
        matches!(self, View::Files(v) if v.unsaved())
    }

    /// Whether files are being copied or moved.
    fn working(&self) -> bool {
        matches!(self, View::Folders(v) if v.working())
    }

    /// An empty comparison that nobody would miss.
    fn blank(&self) -> bool {
        let named = matches!(self, View::Files(v) if v.dirty() || v.panes.iter().any(|p| p.title.is_some()));
        !named && self.what().paths().iter().all(Option::is_none)
    }
}

/// Who gets the answer of a file dialog.
enum For {
    Files(Id, files::Purpose),
    Folders(Id, folders::Purpose),
    OpenSession,
    SaveSession(What),
}

/// Tabs on their way out, and the questions that come with it.
struct Leaving {
    tabs: Vec<Id>,
    quit: bool,
    /// The person wants the changes saved, which may take more questions.
    saving: bool,
}

pub struct App {
    tabs: Vec<View>,
    cur: usize,
    /// The start page is in front of the open comparisons.
    home: bool,
    closed: Vec<What>,
    st: Settings,
    kept: Kept,
    /// How large the window is right now.
    place: Option<Place>,
    toast: Option<(Note, Instant)>,
    asked: Option<(Picking, For, Instant)>,
    leaving: Option<Leaving>,
    options: Option<options::Pages>,
    help: Option<windows::Help>,
    /// The first key of a shortcut that has two.
    first_key: Option<(Key, Instant)>,
    /// A text field had the cursor in the last frame.
    field: bool,
    dropped: Option<(Vec<PathBuf>, Instant)>,
    quitting: bool,
    title: String,
    /// Closes together with its only comparison, because another program waits.
    alone: bool,
    /// What the other program is told in the end: 0 for a finished merge.
    pub code: i32,
}

const MOST_CLOSED: usize = 20;

impl App {
    pub fn new(kept: Kept) -> App {
        App {
            tabs: vec![],
            cur: 0,
            home: true,
            closed: vec![],
            st: kept.settings(),
            kept,
            place: None,
            toast: None,
            asked: None,
            leaving: None,
            options: None,
            help: None,
            first_key: None,
            field: false,
            dropped: None,
            quitting: false,
            title: String::new(),
            alone: false,
            code: 0,
        }
    }

    pub fn say(&mut self, t: impl Into<Note>) {
        self.toast = Some((t.into(), Instant::now()));
    }

    /// The comparison on screen; none while the start page is there.
    fn front(&self) -> Option<&View> {
        self.tabs.get(self.cur).filter(|_| !self.home)
    }

    fn front_mut(&mut self) -> Option<&mut View> {
        self.tabs.get_mut(self.cur).filter(|_| !self.home)
    }

    fn tab(&mut self, id: Id) -> Option<&mut View> {
        self.tabs.iter_mut().find(|t| t.id() == id)
    }

    fn show(&mut self, i: usize) {
        (self.cur, self.home) = (i, false);
        match &mut self.tabs[i] {
            View::Files(v) => v.take_keys(),
            View::Folders(v) => v.take_keys(),
        }
    }

    fn add(&mut self, mut v: View) {
        if let View::Files(v) = &mut v {
            v.collapse = self.st.collapse_on_open;
            v.layout = if v.three() { self.st.three } else { self.st.two };
        }
        if self.front().is_some_and(View::blank) {
            self.tabs[self.cur] = v;
        } else {
            self.tabs.push(v);
            self.cur = self.tabs.len() - 1;
        }
        self.show(self.cur);
    }

    /// Opens a comparison, or shows it if it is open already.
    fn compare(&mut self, what: What) -> bool {
        if what.paths().iter().any(Option::is_some) {
            if let Some(i) = self.tabs.iter().position(|t| t.what() == what) {
                self.show(i);
                return true;
            }
        }
        match &what {
            What::Files(paths) => {
                let load = |p: &Option<PathBuf>| p.as_deref().map_or(Ok(Doc::empty()), Doc::load);
                match paths.iter().map(load).collect::<Result<Vec<_>, _>>() {
                    Ok(docs) => self.add(View::Files(Box::new(FileView::new(docs)))),
                    Err(e) => {
                        self.say(Note::warn(e));
                        return false;
                    }
                }
            }
            What::Folders(p) => {
                let side = |n: usize| p[n].clone().unwrap_or_default();
                self.add(View::Folders(Box::new(FolderView::new(side(0), side(1)))));
            }
        }
        self.remember(&what);
        true
    }

    fn remember(&mut self, what: &What) {
        if what.paths().iter().any(Option::is_some) {
            self.kept.refresh_lists(&mut self.st);
            self.st.remember(what.paths(), matches!(what, What::Folders(_)));
            self.kept.save(&self.st);
        }
    }

    /// Opens whatever was given: files, folders or a saved comparison.
    pub fn open(&mut self, paths: &[PathBuf]) {
        let dirs = paths.iter().filter(|p| p.is_dir()).count();
        // Git names this one for a file that doesn't exist on a side.
        let nothing = |p: &Path| p == Path::new("/dev/null") || (cfg!(windows) && p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("nul")));
        let some = |p: &PathBuf| Some(p.clone()).filter(|p| !nothing(p));
        let what = match paths {
            [] => return,
            [one] if session::is_one(one) => return self.open_session(one),
            [a] if dirs == 1 => What::Folders(vec![some(a), None]),
            [a] => What::Files(vec![some(a), None]),
            [a, b] if dirs == 2 => What::Folders(vec![some(a), some(b)]),
            // A file and a folder: take the file of the same name inside it.
            [a, b] if dirs == 1 => {
                let inside = |dir: &PathBuf, file: &PathBuf| some(&dir.join(file.file_name().unwrap_or_default()));
                What::Files(if a.is_dir() { vec![inside(a, b), some(b)] } else { vec![some(a), inside(b, a)] })
            }
            _ if dirs == 0 && paths.len() <= 3 => What::Files(paths.iter().map(some).collect()),
            _ => return self.say("Choose two or three files, or two folders."),
        };
        self.compare(what);
    }

    /// Names for the sides of the comparison on screen, instead of its paths.
    pub fn name_sides(&mut self, names: &[String]) {
        if let Some(View::Files(v)) = self.front_mut() {
            for (p, n) in v.panes.iter_mut().zip(names) {
                p.title = Some(n.clone());
            }
        }
    }

    pub fn example(&mut self, three: bool) {
        self.add(View::Files(Box::new(FileView::sample(three))));
    }

    /// Merges two versions for a program that waits for the result.
    pub fn merge_tool(&mut self, [mine, base, theirs]: [&Path; 3], result: &Path) -> Result<(), String> {
        let v = FileView::merge_tool(Doc::load(mine)?, Doc::load(base)?, Doc::load(theirs)?, result);
        self.add(View::Files(Box::new(v)));
        (self.alone, self.code) = (true, 1);
        Ok(())
    }

    fn open_session(&mut self, file: &Path) {
        match Session::load(file) {
            Ok(s) => {
                let other = self.st.rules != s.rules || self.st.folders != s.folders;
                (self.st.rules, self.st.folders) = (s.rules, s.folders);
                if self.compare(s.compare) && other {
                    self.say("The options saved with this comparison are in use now.");
                }
            }
            Err(e) => self.say(Note::warn(e)),
        }
    }

    /// Whether a command would do anything right now.
    fn can(&self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::NewFiles | Cmd::NewThree | Cmd::NewFolders | Cmd::OpenSession | Cmd::Quit | Cmd::Options | Cmd::Keys | Cmd::About => true,
            Cmd::Reopen => !self.closed.is_empty(),
            Cmd::Close => !self.tabs.is_empty(),
            Cmd::CloseOthers => self.tabs.len() > 1,
            Cmd::NextTab | Cmd::PrevTab => self.tabs.len() > 1 || (self.home && !self.tabs.is_empty()),
            Cmd::Wrap | Cmd::Spaces | Cmd::SyncScroll | Cmd::Bigger | Cmd::Smaller | Cmd::NormalSize => matches!(self.front(), Some(View::Files(_))),
            _ => self.front().is_some_and(|v| v.can(cmd)),
        }
    }

    fn run(&mut self, cmd: Cmd, ctx: &Context) {
        ctx.request_repaint();
        if !self.can(cmd) {
            return;
        }
        let n = self.tabs.len();
        match cmd {
            Cmd::NewFiles => drop(self.compare(What::Files(vec![None; 2]))),
            Cmd::NewThree => drop(self.compare(What::Files(vec![None; 3]))),
            Cmd::NewFolders => drop(self.compare(What::Folders(vec![None; 2]))),
            Cmd::CompareCurrent => {
                if let Some(View::Files(v)) = self.front() {
                    let path = v.panes[v.focus].doc.path.clone();
                    self.compare(What::Files(vec![path, None]));
                }
            }
            Cmd::OpenSession => {
                let mut pick = Pick::new(Want::File, "Open a saved comparison");
                pick.kind = Some(session::KIND);
                self.ask(pick, For::OpenSession, ctx);
            }
            Cmd::SaveSession => {
                let v = &self.tabs[self.cur];
                let (name, what) = (format!("{}.{}", v.title(), session::KIND.1), v.what());
                let near = what.paths().iter().flatten().next();
                let pick = Pick::new(Want::Save, "Save this comparison").near(near).named(name, session::KIND);
                self.ask(pick, For::SaveSession(what), ctx);
            }
            Cmd::Reopen => {
                if let Some(w) = self.closed.pop() {
                    self.compare(w);
                }
            }
            Cmd::Close if self.home => self.show(self.cur),
            Cmd::Close => self.leave(vec![self.tabs[self.cur].id()], false, ctx),
            Cmd::CloseOthers => {
                let others = self.tabs.iter().enumerate().filter(|t| t.0 != self.cur).map(|t| t.1.id()).collect();
                self.leave(others, false, ctx);
            }
            Cmd::Quit => self.leave(self.tabs.iter().map(View::id).collect(), true, ctx),
            Cmd::Options => self.options = Some(options::Pages::new(&self.st)),
            Cmd::Keys | Cmd::About => self.help = Some(windows::Help { keys: cmd == Cmd::Keys, filter: String::new() }),
            Cmd::NextTab => self.show(if self.home { 0 } else { (self.cur + 1) % n }),
            Cmd::PrevTab => self.show(if self.home { n - 1 } else { (self.cur + n - 1) % n }),
            Cmd::Wrap | Cmd::Spaces | Cmd::SyncScroll | Cmd::Bigger | Cmd::Smaller | Cmd::NormalSize => {
                let st = &mut self.st;
                match cmd {
                    Cmd::Wrap => st.wrap = !st.wrap,
                    Cmd::Spaces => st.show_spaces = !st.show_spaces,
                    Cmd::SyncScroll => st.sync_scroll = !st.sync_scroll,
                    Cmd::Bigger => st.font_size = (st.font_size + 1.0).min(32.0),
                    Cmd::Smaller => st.font_size = (st.font_size - 1.0).max(8.0),
                    _ => st.font_size = Settings::default().font_size,
                }
            }
            Cmd::ActivatePath(p) => {
                let id = match self.front() {
                    Some(View::Files(v)) => v.path_id(p),
                    Some(View::Folders(v)) => v.path_id(p),
                    None => return,
                };
                ctx.memory_mut(|m| m.request_focus(id));
            }
            _ => match self.tabs.get_mut(self.cur) {
                Some(View::Files(v)) => v.run(cmd, ctx, &mut self.st),
                Some(View::Folders(v)) => v.run(cmd, ctx, &self.st),
                None => {}
            },
        }
    }

    /// Opens a file dialog of the desktop, one at a time.
    fn ask(&mut self, pick: Pick, who: For, ctx: &Context) {
        if self.asked.is_some() {
            self.say("A file dialog is still open. It may be behind this window.");
            return self.answer(who, None);
        }
        self.asked = Some((picker::start(pick, ctx), who, Instant::now()));
    }

    /// Looks whether the file dialog has been answered.
    fn hear(&mut self, ctx: &Context) {
        let Some((p, ..)) = &self.asked else { return };
        match p.answer() {
            Some(path) => {
                if let Some((_, who, _)) = self.asked.take() {
                    self.answer(who, path);
                }
            }
            None => ctx.request_repaint_after(Duration::from_millis(250)),
        }
    }

    fn answer(&mut self, who: For, path: Option<PathBuf>) {
        match who {
            For::Files(id, why) => {
                if let Some(View::Files(v)) = self.tabs.iter_mut().find(|t| t.id() == id) {
                    v.picked(why, path, &self.st);
                }
            }
            For::Folders(id, why) => {
                if let Some(View::Folders(v)) = self.tab(id) {
                    v.picked(why, path);
                }
            }
            For::OpenSession => {
                if let Some(p) = path {
                    self.open_session(&p);
                }
            }
            For::SaveSession(what) => {
                if let Some(p) = path {
                    let done = Session::new(what, &self.st).save(&p);
                    self.say(note::of(done.map(|_| format!("Saved {}.", p.display()))));
                }
            }
        }
    }

    /// Closes tabs, and the program with them if `quit` says so. Asks first if
    /// that would lose anything.
    fn leave(&mut self, tabs: Vec<Id>, quit: bool, ctx: &Context) {
        if let Some(i) = self.tabs.iter().position(|t| t.working() && tabs.contains(&t.id())) {
            self.show(i);
            return self.say("Files are still being copied or moved. Wait until that is done, or stop it below.");
        }
        self.leaving = Some(Leaving { tabs, quit, saving: false });
        if self.unsaved().is_empty() {
            self.leave_now(ctx);
        }
    }

    /// The closing tabs that still have something to save.
    fn unsaved(&self) -> Vec<usize> {
        let Some(l) = &self.leaving else { return vec![] };
        (0..self.tabs.len()).filter(|i| self.tabs[*i].unsaved() && l.tabs.contains(&self.tabs[*i].id())).collect()
    }

    /// Saves one file after the other; each may need an answer of its own.
    fn save_before_leaving(&mut self, ctx: &Context) {
        if !self.leaving.as_ref().is_some_and(|l| l.saving) || self.asked.is_some() {
            return;
        }
        for i in self.unsaved() {
            let View::Files(v) = &mut self.tabs[i] else { continue };
            if v.asking() {
                return;
            }
            if std::mem::take(&mut v.refused) {
                self.leaving = None;
                return;
            }
            while let Some(p) = v.next_dirty() {
                match v.save(p, false, false) {
                    Saved::Yes => {}
                    Saved::Waiting => return self.show(i),
                    Saved::No => {
                        self.leaving = None;
                        return self.show(i);
                    }
                }
            }
        }
        self.leave_now(ctx);
    }

    fn leave_now(&mut self, ctx: &Context) {
        let Some(l) = self.leaving.take() else { return };
        for id in l.tabs {
            self.close(id, ctx);
        }
        if l.quit {
            self.quit(ctx);
        }
    }

    fn quit(&mut self, ctx: &Context) {
        self.quitting = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    fn close(&mut self, id: Id, ctx: &Context) {
        let Some(i) = self.tabs.iter().position(|t| t.id() == id) else { return };
        let v = self.tabs.remove(i);
        if v.what().paths().iter().any(Option::is_some) {
            self.closed.push(v.what());
            if self.closed.len() > MOST_CLOSED {
                self.closed.remove(0);
            }
        }
        if i < self.cur {
            self.cur -= 1;
        }
        if self.tabs.is_empty() {
            (self.cur, self.home) = (0, true);
        } else if !self.home {
            self.show(self.cur.min(self.tabs.len() - 1));
        } else {
            self.cur = self.cur.min(self.tabs.len() - 1);
        }
        if let View::Files(v) = v {
            if v.merge.as_ref().is_some_and(|m| m.accepted) {
                self.code = 0;
            }
            if v.merge.is_some() && self.alone {
                self.quit(ctx);
            }
        }
    }

    /// Files were dropped or pasted; `at` tells where, if that is known.
    fn receive(&mut self, paths: &[PathBuf], at: Option<Pos2>) {
        match (paths, self.front_mut()) {
            ([one], Some(View::Files(v))) if one.is_file() && !session::is_one(one) => v.load(v.side_at(at), one),
            ([one], Some(View::Folders(v))) if one.is_dir() => v.drop_folder(v.side_at(at), one.clone()),
            _ => self.open(paths),
        }
    }

    /// Not every system tells where the pointer is while something is dragged.
    /// It shows up right after the drop, so wait a moment for it.
    fn drops(&mut self, ctx: &Context) {
        let (new, at) = ctx.input(|i| {
            let at = i.events.iter().rev().find_map(|e| if let Event::PointerMoved(p) = e { Some(*p) } else { None });
            (i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect::<Vec<_>>(), at)
        });
        if !new.is_empty() {
            self.dropped.get_or_insert((vec![], Instant::now())).0.extend(new);
        }
        let Some((_, since)) = &self.dropped else { return };
        if at.is_some() || since.elapsed() > Duration::from_millis(350) {
            if let Some((paths, _)) = self.dropped.take() {
                self.receive(&paths, at);
            }
        } else {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }

    /// Collects what the comparisons have to tell.
    fn news(&mut self, ctx: &Context) {
        let (mut say, mut asks, mut letters) = (None, vec![], vec![]);
        let (mut files, mut folders) = (vec![], vec![]);
        for t in &mut self.tabs {
            let id = t.id();
            match t {
                View::Files(v) => {
                    say = v.message.take().or(say);
                    asks.extend(v.wants.take().map(|(p, why)| (p, For::Files(id, why))));
                    files.extend(v.events.drain(..).map(|e| (id, e)));
                    letters.extend(v.new_letters().into_iter().flatten());
                }
                View::Folders(v) => {
                    say = v.message.take().or(say);
                    asks.extend(v.wants.take().map(|(p, why)| (p, For::Folders(id, why))));
                    folders.extend(v.events.drain(..).map(|e| (id, e)));
                    letters.extend(v.new_letters().into_iter().flatten());
                }
            }
        }
        for n in say.into_iter().chain(note::collect()) {
            self.say(n);
        }
        if !letters.is_empty() {
            theme::cover(ctx, letters.into_iter());
        }
        for (pick, who) in asks {
            self.ask(pick, who, ctx);
        }
        for (id, e) in files {
            match e {
                files::Event::Opened => {
                    if let Some(w) = self.tab(id).map(|t| t.what()) {
                        self.remember(&w);
                    }
                }
                files::Event::Saved(p) => {
                    for t in &mut self.tabs {
                        if let View::Folders(v) = t {
                            v.saved(&p, ctx, &self.st);
                        }
                    }
                }
                files::Event::Finished => self.close(id, ctx),
                files::Event::NewTab(v) => self.add(View::Files(v)),
                files::Event::Page(p) => {
                    if let Err(e) = widgets::open_outside(&p) {
                        self.say(Note::warn(e));
                    }
                }
            }
        }
        for (id, e) in folders {
            match e {
                folders::Event::Opened => {
                    if let Some(w) = self.tab(id).map(|t| t.what()) {
                        self.remember(&w);
                    }
                }
                folders::Event::Files(p) => drop(self.compare(What::Files(p.to_vec()))),
                folders::Event::Folders(a, b) => drop(self.compare(What::Folders(vec![Some(a), Some(b)]))),
            }
        }
    }

    /// Notes how large the window is, for the next start.
    fn note_place(&mut self, ctx: &Context) {
        let full = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let size = ctx.screen_rect().size();
        let was = self.place.or(self.st.place).map_or([size.x, size.y], |p| p.size);
        self.place = Some(Place { size: if full { was } else { [size.x, size.y] }, full });
    }

    /// The window is gone, and with it the program.
    pub fn end(&mut self) {
        self.kept.save(&self.st);
        if let Some(p) = self.place {
            self.kept.save_place(p);
        }
    }

    /// Whether a dialog keeps everything behind it out of reach.
    fn busy(&self) -> bool {
        self.leaving.is_some() || self.options.is_some() || self.help.is_some() || self.front().is_some_and(View::asking)
    }

    /// Whether nothing is left to do in the comparison on screen.
    #[cfg(test)]
    fn idle(&self) -> bool {
        let quiet = match self.front().filter(|_| !self.busy()) {
            Some(View::Files(v)) => v.idle(),
            Some(View::Folders(v)) => v.idle(),
            None => true,
        };
        quiet && self.asked.is_none() && self.dropped.is_none()
    }

    /// What is still going on, for the message of a test that waits in vain.
    #[cfg(test)]
    fn why(&self) -> String {
        let front = match self.front() {
            Some(View::Files(v)) => v.why(),
            _ => String::new(),
        };
        format!("asked {} dropped {} busy {} {front}", self.asked.is_some(), self.dropped.is_some(), self.busy())
    }

    #[cfg(test)]
    fn check(&self) {
        assert!(self.tabs.is_empty() || self.cur < self.tabs.len());
        for t in &self.tabs {
            match t {
                View::Files(v) => v.check(),
                View::Folders(v) => v.check(),
            }
        }
    }

    pub fn frame(&mut self, ctx: &Context) {
        theme::apply(ctx, &self.st);
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.tabs.iter().any(|t| t.unsaved() || t.working()) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.leaving.is_none() {
                self.run(Cmd::Quit, ctx);
            }
        }
        self.note_place(ctx);
        self.hear(ctx);
        self.save_before_leaving(ctx);
        if !self.busy() {
            self.keys(ctx);
            self.drops(ctx);
        }

        let busy = self.busy();
        let p = theme::palette(ctx.style().visuals.dark_mode);
        let mut cmd = None;
        // The start page alone needs no tab.
        let tabs = !self.tabs.is_empty();
        TopBottomPanel::top("menu").frame(Frame::none().fill(p.panel).inner_margin(Margin::symmetric(8.0, 3.0))).show_separator_line(!tabs).show(ctx, |ui| {
            cmd = widgets::part(ui, busy, |ui| self.menus(ui));
        });
        if tabs {
            TopBottomPanel::top("tabs").frame(Frame::none().fill(p.panel)).show_separator_line(false).show(ctx, |ui| {
                let c = widgets::part(ui, busy, |ui| self.tab_bar(ui, ctx));
                cmd = cmd.take().or(c);
            });
        }
        if self.front().is_some() {
            TopBottomPanel::top("tools").frame(Frame::none().fill(p.window).inner_margin(Margin::symmetric(8.0, 5.0))).show(ctx, |ui| {
                let c = widgets::part(ui, busy, |ui| self.toolbar(ui));
                cmd = cmd.take().or(c);
            });
            TopBottomPanel::bottom("status").frame(Frame::none().fill(p.window).inner_margin(Margin::symmetric(10.0, 4.0))).show(ctx, |ui| {
                widgets::part(ui, busy, |ui| match self.tabs.get_mut(self.cur) {
                    Some(View::Files(v)) => v.status_line(ui),
                    Some(View::Folders(v)) => v.status_line(ui),
                    None => {}
                });
            });
        }
        egui::CentralPanel::default().frame(Frame::none().fill(p.window)).show(ctx, |ui| {
            widgets::part(ui, busy, |ui| match self.tabs.get_mut(self.cur).filter(|_| !self.home) {
                Some(View::Files(v)) => v.ui(ui, &mut self.st),
                Some(View::Folders(v)) => v.ui(ui, &mut self.st),
                None => cmd = cmd.take().or(self.start_page(ui)),
            });
        });
        if let Some(c) = cmd {
            self.run(c, ctx);
        }
        self.news(ctx);
        self.windows(ctx);

        // Whatever was clicked or closed, the next keys are for the comparison.
        let nobody = ctx.memory(|m| m.focused()).is_none() && !widgets::menu_open(ctx);
        if let Some(v) = self.front().filter(|_| (busy || nobody) && !self.busy()) {
            ctx.memory_mut(|m| m.request_focus(v.keys_id()));
        }
        self.field = keys::in_field(ctx);
        // Settings may change in many places; here they are kept.
        self.kept.save(&self.st);
        let title = self.front().map_or("Sidewise".into(), |v| format!("{}{} – Sidewise", if v.unsaved() { "• " } else { "" }, v.title()));
        if self.title != title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }
}

#[cfg(test)]
mod tests;
