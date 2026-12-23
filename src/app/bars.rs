//! Menus, tabs and the toolbar.
use super::*;
use crate::command::keys_of;
use crate::paths;
use crate::settings::Look;
use crate::text::diff::{Detail, Rules};
use crate::text::syntax::Lang;
use eframe::egui::{PopupCloseBehavior, TextWrapMode};

/// The menus while they are being drawn: what stands in them depends on the
/// comparison in front.
struct Menu<'a> {
    app: &'a App,
    files: Option<&'a FileView>,
    folders: bool,
    three: bool,
    /// What was chosen.
    out: Option<Cmd>,
    /// A comparison from the list of recent ones.
    again: Option<Vec<PathBuf>>,
}

impl<'a> Menu<'a> {
    fn new(app: &'a App) -> Menu<'a> {
        let files = match app.front() {
            Some(View::Files(v)) => Some(&**v),
            _ => None,
        };
        let folders = matches!(app.front(), Some(View::Folders(_)));
        Menu { app, files, folders, three: files.is_some_and(|v| v.three()), out: None, again: None }
    }

    /// A menu of the bar at the top.
    fn top(&mut self, ui: &mut Ui, name: &str, add: impl FnOnce(&mut Self, &mut Ui)) {
        let r = widgets::menu(ui, name, |ui| {
            ui.set_min_width(230.0);
            add(self, ui);
        });
        spots::note(format_args!("menu {name}"), r.rect);
    }

    fn item(&mut self, ui: &mut Ui, text: &str, cmd: Cmd) {
        if widgets::item(ui, self.app.can(cmd), text, cmd) {
            self.out = Some(cmd);
        }
    }

    /// The same with a dot in front while it is the current choice.
    fn choice(&mut self, ui: &mut Ui, on: bool, text: &str, cmd: Cmd) {
        let r = ui.add_enabled_ui(self.app.can(cmd), |ui| ui.radio(on, text)).inner;
        spots::note(text, r.rect);
        if r.clicked() {
            self.out = Some(cmd);
            ui.close_menu();
        }
    }

    /// A command that is either on or off.
    fn switch(&mut self, ui: &mut Ui, mut on: bool, text: &str, cmd: Cmd) {
        let r = ui.add_enabled_ui(self.app.can(cmd), |ui| ui.checkbox(&mut on, text)).inner;
        spots::note(text, r.rect);
        if r.changed() {
            self.out = Some(cmd);
        }
        if let Some(k) = keys_of(ui.ctx(), cmd) {
            r.on_hover_text(k);
        }
    }

    fn file(&mut self, ui: &mut Ui, recent: &[Vec<PathBuf>]) {
        let any = self.files.is_some() || self.folders;
        self.item(ui, "Compare two files", Cmd::NewFiles);
        self.item(ui, "Compare three files", Cmd::NewThree);
        self.item(ui, "Compare folders", Cmd::NewFolders);
        if self.files.is_some() {
            self.item(ui, "Compare the current file", Cmd::CompareCurrent);
        }
        ui.separator();
        if any {
            let what = if self.folders { "folder" } else { "file" };
            self.item(ui, &format!("Open the left {what}…"), Cmd::Open(0));
            if self.three {
                self.item(ui, "Open the middle file…", Cmd::Open(1));
            }
            self.item(ui, &format!("Open the right {what}…"), Cmd::Open(1 + self.three as usize));
        }
        ui.menu_button("Recent", |ui| {
            if recent.is_empty() {
                ui.add_enabled(false, Button::new("Nothing yet"));
            }
            for r in recent {
                let b = ui.add(Button::new(paths::names(r)).wrap_mode(TextWrapMode::Extend));
                if b.on_hover_text(paths::places(r, "\n")).clicked() {
                    self.again = Some(r.clone());
                    ui.close_menu();
                }
            }
        });
        self.item(ui, "Open a saved comparison…", Cmd::OpenSession);
        if any {
            self.item(ui, "Save this comparison…", Cmd::SaveSession);
        }
        ui.separator();
        if self.files.is_some() {
            self.item(ui, "Save", Cmd::Save);
            self.item(ui, "Save as…", Cmd::SaveAs);
            self.item(ui, "Save all", Cmd::SaveAll);
            ui.separator();
        }
        if any {
            self.item(ui, "Save a report…", Cmd::Report);
            if self.files.is_some() {
                self.item(ui, "Save the changes as a patch…", Cmd::Patch);
                self.item(ui, "Print…", Cmd::Print);
            }
            ui.separator();
        }
        self.item(ui, "Close the tab", Cmd::Close);
        self.item(ui, "Close the other tabs", Cmd::CloseOthers);
        self.item(ui, "Open the last closed tab", Cmd::Reopen);
        self.item(ui, "Quit", Cmd::Quit);
    }

    fn edit_texts(&mut self, ui: &mut Ui) {
        self.item(ui, "Undo", Cmd::Undo);
        self.item(ui, "Redo", Cmd::Redo);
        ui.separator();
        self.item(ui, "Cut", Cmd::Cut);
        self.item(ui, "Copy", Cmd::Copy);
        self.item(ui, "Paste", Cmd::Paste);
        self.item(ui, "Select all", Cmd::SelectAll);
        ui.separator();
        self.item(ui, "Find…", Cmd::Find);
        self.item(ui, "Replace…", Cmd::Replace);
        self.item(ui, "Find next", Cmd::FindNext);
        self.item(ui, "Find previous", Cmd::FindPrev);
        self.item(ui, "Go to line…", Cmd::GotoLine);
        ui.separator();
        self.item(ui, "Set or remove a bookmark", Cmd::BookmarkToggle);
        self.item(ui, "Next bookmark", Cmd::BookmarkNext);
        self.item(ui, "Previous bookmark", Cmd::BookmarkPrev);
        self.item(ui, "Remove all bookmarks", Cmd::BookmarkClear);
        ui.separator();
        self.item(ui, "Copy the path", Cmd::CopyPath);
        self.item(ui, "Show in the file manager", Cmd::Reveal);
    }

    fn edit_list(&mut self, ui: &mut Ui) {
        self.item(ui, "Select all", Cmd::SelectAll);
        self.item(ui, "Select changed files", Cmd::SelectModified);
        self.item(ui, "Select items only on the left", Cmd::SelectRemoved);
        self.item(ui, "Select items only on the right", Cmd::SelectAdded);
        self.item(ui, "Invert the selection", Cmd::SelectInvert);
        ui.separator();
        self.item(ui, "Find…", Cmd::Find);
        self.item(ui, "Find text in the files…", Cmd::FindInside);
        self.item(ui, "Find next", Cmd::FindNext);
        self.item(ui, "Find previous", Cmd::FindPrev);
        ui.separator();
        self.item(ui, "Rename…", Cmd::Rename);
        self.item(ui, "New folder…", Cmd::NewFolder);
        self.item(ui, "Move to the trash…", Cmd::Trash);
        ui.separator();
        self.item(ui, "Copy the path", Cmd::CopyPath);
        self.item(ui, "Show in the file manager", Cmd::Reveal);
    }

    fn view(&mut self, ui: &mut Ui, st: &mut Settings) {
        if let Some(v) = self.files {
            self.choice(ui, v.layout == Layout::Side, "Side by side", Cmd::Arrange(Layout::Side));
            self.choice(ui, v.layout == Layout::Stack, "One above the other", Cmd::Arrange(Layout::Stack));
            if self.three {
                self.choice(ui, v.layout == Layout::Mixed, "Middle file below", Cmd::Arrange(Layout::Mixed));
                self.choice(ui, v.layout == Layout::First, "Only left and middle", Cmd::Arrange(Layout::First));
                self.choice(ui, v.layout == Layout::Last, "Only middle and right", Cmd::Arrange(Layout::Last));
            }
            ui.separator();
            self.switch(ui, v.collapse, "Fold equal lines", Cmd::Collapse);
            self.item(ui, "Fold or show equal lines here", Cmd::FoldHere);
            self.switch(ui, v.outline, "Structure", Cmd::Outline);
            self.switch(ui, st.sync_scroll, "Scroll together", Cmd::SyncScroll);
            self.switch(ui, st.wrap, "Wrap long lines", Cmd::Wrap);
            self.switch(ui, st.show_spaces, "Show spaces and tabs", Cmd::Spaces);
            ui.separator();
            self.item(ui, "Larger text", Cmd::Bigger);
            self.item(ui, "Smaller text", Cmd::Smaller);
            self.item(ui, "Normal text size", Cmd::NormalSize);
            let now = v.panes[v.focus].lang;
            ui.menu_button("Language", |ui| {
                ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for l in Lang::all() {
                        self.choice(ui, l == now, l.name(), Cmd::Language(l));
                    }
                });
            });
            ui.separator();
        }
        if self.folders {
            self.item(ui, "Open all folders", Cmd::ExpandAll);
            self.item(ui, "Close all folders", Cmd::CollapseAll);
            ui.separator();
            widgets::check(ui, &mut st.hide_same, "Hide equal files");
            widgets::check(ui, &mut st.hide_empty, "Hide empty folders");
            widgets::check(ui, &mut st.show_size, "Show sizes");
            widgets::check(ui, &mut st.show_date, "Show dates");
            ui.separator();
        }
        for (l, t) in [(Look::System, "Colors like the desktop"), (Look::Light, "Light colors"), (Look::Dark, "Dark colors")] {
            widgets::choice(ui, &mut st.look, l, t);
        }
    }

    fn compare(&mut self, ui: &mut Ui, st: &mut Settings) {
        self.item(ui, "Next difference", Cmd::Next);
        self.item(ui, "Previous difference", Cmd::Prev);
        if self.three {
            self.item(ui, "Next conflict", Cmd::NextConflict);
            self.item(ui, "Previous conflict", Cmd::PrevConflict);
        }
        ui.separator();
        if self.folders {
            self.item(ui, "Compare the selected items", Cmd::CompareSelected);
            self.item(ui, "Compare everything again", Cmd::Refresh);
            self.item(ui, "Compare the selected items again", Cmd::RefreshSelected);
            return;
        }
        rules(ui, &mut st.rules);
        widgets::check(ui, &mut st.rules.similar_lines, "Pair similar lines");
        ui.separator();
        for (d, t) in [(Detail::Line, "Mark whole lines"), (Detail::Word, "Mark changed words"), (Detail::Symbol, "Mark changed letters")] {
            widgets::choice(ui, &mut st.rules.detail, d, t);
        }
        ui.separator();
        self.item(ui, "Read again", Cmd::Refresh);
    }

    fn merge(&mut self, ui: &mut Ui) {
        let three = self.three;
        self.item(ui, if three { "Use the left version" } else { "Copy to the right" }, Cmd::ToRight);
        self.item(ui, if three { "Use the right version" } else { "Copy to the left" }, Cmd::ToLeft);
        self.item(ui, "Insert the left version before", Cmd::BeforeRight);
        self.item(ui, "Insert the left version after", Cmd::AfterRight);
        self.item(ui, "Insert the right version before", Cmd::BeforeLeft);
        self.item(ui, "Insert the right version after", Cmd::AfterLeft);
        self.item(ui, "Remove these lines", Cmd::RemoveBlock);
        ui.separator();
        self.item(ui, if three { "Use the whole left file" } else { "Copy all changes to the right" }, Cmd::AllRight);
        self.item(ui, if three { "Use the whole right file" } else { "Copy all changes to the left" }, Cmd::AllLeft);
        if three {
            self.item(ui, "Merge everything without conflicts", Cmd::AutoMerge);
        }
        ui.separator();
        self.item(ui, if three { "Swap left and right" } else { "Swap the sides" }, Cmd::Swap(0, 1 + three as usize));
        if three {
            self.item(ui, "Swap left and middle", Cmd::Swap(0, 1));
            self.item(ui, "Swap middle and right", Cmd::Swap(1, 2));
        }
        if self.app.can(Cmd::Accept) {
            ui.separator();
            self.item(ui, "Show the original or the merged file", Cmd::ShowBase);
            self.item(ui, "Take my version", Cmd::TakeAll(0));
            self.item(ui, "Take the original version", Cmd::TakeAll(1));
            self.item(ui, "Take their version", Cmd::TakeAll(2));
            self.item(ui, "Accept the result", Cmd::Accept);
        }
    }

    fn copy(&mut self, ui: &mut Ui) {
        self.item(ui, "Copy the selected items to the right…", Cmd::ToRight);
        self.item(ui, "Copy the selected items to the left…", Cmd::ToLeft);
        self.item(ui, "Copy the selected items to a folder…", Cmd::CopyTo);
        ui.separator();
        for (text, cmd) in ALL_AT_ONCE {
            self.item(ui, text, cmd);
        }
        ui.separator();
        self.item(ui, "Swap the sides", Cmd::Swap(0, 1));
    }
}

/// Copies that concern two whole folders.
const ALL_AT_ONCE: [(&str, Cmd); 4] = [
    ("Copy all differences to the right…", Cmd::AllRight),
    ("Copy all differences to the left…", Cmd::AllLeft),
    ("Make the right side like the left…", Cmd::MirrorRight),
    ("Make the left side like the right…", Cmd::MirrorLeft),
];

/// What the comparison leaves out, for the menu and the toolbar.
fn rules(ui: &mut Ui, r: &mut Rules) {
    widgets::check(ui, &mut r.ignore_spaces, "Ignore spaces");
    widgets::check(ui, &mut r.ignore_breaks, "Ignore line breaks");
    widgets::check(ui, &mut r.ignore_case, "Ignore upper and lower case");
    widgets::check(ui, &mut r.ignore_comments, "Ignore comments");
}

/// A button with an icon and its keys in the tip.
fn button(ui: &mut Ui, app: &App, (icon, label, tip): (Icon, &str, &str), cmd: Cmd, on: bool) -> bool {
    let tip = keys_of(ui.ctx(), cmd).map_or(tip.to_string(), |k| format!("{tip} ({k})"));
    let r = widgets::tool(ui, Tool { icon, label, tip: &tip, enabled: app.can(cmd), on });
    spots::note(format_args!("tool {cmd:?}"), r.rect);
    r.clicked()
}

/// A button that opens a small panel below itself.
fn panel(ui: &mut Ui, tool: Tool, close: PopupCloseBehavior, add: impl FnOnce(&mut Ui)) {
    let id = ui.id().with(tool.tip);
    let r = widgets::tool(ui, tool);
    if r.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    egui::popup_below_widget(ui, id, &r, close, |ui| {
        ui.set_width(250.0);
        add(ui);
    });
}

impl App {
    pub(super) fn menus(&mut self, ui: &mut Ui) -> Option<Cmd> {
        // The menus change some settings themselves, while they ask the rest of
        // the program what is possible.
        let mut st = std::mem::take(&mut self.st);
        let mut m = Menu::new(self);
        egui::menu::bar(ui, |ui| {
            // Flat until the pointer is over them.
            ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
            ui.spacing_mut().button_padding = vec2(9.0, 3.0);
            ui.spacing_mut().item_spacing.x = 1.0;
            m.top(ui, "File", |m, ui| m.file(ui, &st.recent));
            if m.files.is_some() {
                m.top(ui, "Edit", Menu::edit_texts);
            }
            if m.folders {
                m.top(ui, "Edit", Menu::edit_list);
            }
            m.top(ui, "View", |m, ui| m.view(ui, &mut st));
            if m.files.is_some() || m.folders {
                m.top(ui, "Compare", |m, ui| m.compare(ui, &mut st));
            }
            if m.files.is_some() {
                m.top(ui, "Merge", Menu::merge);
            }
            if m.folders {
                m.top(ui, "Copy", Menu::copy);
            }
            m.top(ui, "Tools", |m, ui| m.item(ui, "Options…", Cmd::Options));
            m.top(ui, "Help", |m, ui| {
                m.item(ui, "Shortcuts", Cmd::Keys);
                m.item(ui, "About Sidewise", Cmd::About);
            });
        });
        let (out, again) = (m.out, m.again);
        self.st = st;
        if let Some(paths) = again {
            self.open(&paths);
        }
        out
    }

    pub(super) fn tab_bar(&mut self, ui: &mut Ui, ctx: &Context) -> Option<Cmd> {
        let (mut out, mut show, mut close) = (None, None, None);
        ScrollArea::horizontal().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.add_space(6.0);
                for (i, t) in self.tabs.iter().enumerate() {
                    let on = i == self.cur && !self.home;
                    let (go, gone, r) = tab(ui, t.id(), t.icon(), &t.title(), on, t.unsaved());
                    spots::note(format_args!("tab {i}"), r.rect);
                    if go {
                        show = Some(i);
                    }
                    if gone {
                        close = Some(t.id());
                    }
                    let all: Vec<PathBuf> = t.what().paths().iter().flatten().cloned().collect();
                    if !all.is_empty() {
                        r.clone().on_hover_text(paths::places(&all, "\n"));
                    }
                    r.context_menu(|ui| {
                        let mut item = |ui: &mut Ui, on: bool, text: &str, cmd: Cmd| {
                            if ui.add_enabled(on, Button::new(text).wrap_mode(TextWrapMode::Extend)).clicked() {
                                (show, out) = (Some(i), Some(cmd));
                                ui.close_menu();
                            }
                        };
                        item(ui, true, "Close", Cmd::Close);
                        item(ui, self.can(Cmd::CloseOthers), "Close the other tabs", Cmd::CloseOthers);
                        item(ui, self.can(Cmd::Reopen), "Open the last closed tab", Cmd::Reopen);
                        ui.separator();
                        item(ui, t.can(Cmd::SaveSession), "Save this comparison…", Cmd::SaveSession);
                    });
                }
                if self.home {
                    let (_, gone, r) = tab(ui, Id::new("start tab"), Icon::Plus, "New comparison", true, false);
                    spots::note("start tab", r.rect);
                    if gone {
                        out = Some(Cmd::Close);
                    }
                } else if widgets::tool(ui, Tool { icon: Icon::Plus, label: "", tip: "New comparison", enabled: true, on: false }).clicked() {
                    self.home = true;
                }
            });
        });
        if let Some(i) = show {
            self.show(i);
        }
        if let Some(id) = close {
            self.leave(vec![id], false, ctx);
        }
        out
    }

    pub(super) fn toolbar(&mut self, ui: &mut Ui) -> Option<Cmd> {
        let mut st = std::mem::take(&mut self.st);
        let (mut out, mut filters) = (None, false);
        let app: &App = self;
        // Without enough room the names give way to the icons.
        let wide = ui.available_width() > 1080.0;
        let name = |t: &'static str| if wide { t } else { "" };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let mut b = |ui: &mut Ui, icon: Icon, label: &str, tip: &str, cmd: Cmd, on: bool| {
                if button(ui, app, (icon, label, tip), cmd, on) {
                    out = Some(cmd);
                }
            };
            match app.front() {
                Some(View::Files(v)) => {
                    let three = v.three();
                    b(ui, Icon::Save, "", "Save the current side", Cmd::Save, false);
                    b(ui, Icon::Undo, "", "Undo", Cmd::Undo, false);
                    b(ui, Icon::Redo, "", "Redo", Cmd::Redo, false);
                    widgets::divider(ui);
                    b(ui, Icon::Up, name("Previous"), "Previous difference", Cmd::Prev, false);
                    b(ui, Icon::Down, name("Next"), "Next difference", Cmd::Next, false);
                    if three {
                        b(ui, Icon::ChevronUp, "", "Previous conflict", Cmd::PrevConflict, false);
                        b(ui, Icon::ChevronDown, "", "Next conflict", Cmd::NextConflict, false);
                    }
                    widgets::divider(ui);
                    if three {
                        b(ui, Icon::Right, name("Use left"), "Put the left version in the middle", Cmd::ToRight, false);
                        b(ui, Icon::Left, name("Use right"), "Put the right version in the middle", Cmd::ToLeft, false);
                        b(ui, Icon::Merge, name("Merge"), "Take over every change that only one side made", Cmd::AutoMerge, false);
                    } else {
                        b(ui, Icon::Left, name("Copy left"), "Copy this change to the left", Cmd::ToLeft, false);
                        b(ui, Icon::Right, name("Copy right"), "Copy this change to the right", Cmd::ToRight, false);
                    }
                    widgets::divider(ui);
                    b(ui, Icon::Refresh, "", "Read the files again", Cmd::Refresh, false);
                    b(ui, Icon::Swap, "", if three { "Swap the outer sides" } else { "Swap the sides" }, Cmd::Swap(0, 1 + three as usize), false);
                    widgets::divider(ui);
                    if three {
                        let all = [
                            (Layout::Side, Icon::Three, "Side by side"),
                            (Layout::Stack, Icon::Rows, "One above the other"),
                            (Layout::Mixed, Icon::Mixed, "Middle file below"),
                            (Layout::First, Icon::Columns, "Only left and middle"),
                            (Layout::Last, Icon::Columns, "Only middle and right"),
                        ];
                        let icon = all.iter().find(|x| x.0 == v.layout).map_or(Icon::Three, |x| x.1);
                        panel(ui, Tool { icon, label: "", tip: "How the files are arranged", enabled: true, on: false }, PopupCloseBehavior::CloseOnClick, |ui| {
                            for (l, _, t) in all {
                                let r = ui.radio(v.layout == l, t);
                                spots::note(t, r.rect);
                                if r.clicked() {
                                    out = Some(Cmd::Arrange(l));
                                }
                            }
                        });
                    } else if v.layout == Layout::Stack {
                        b(ui, Icon::Columns, "", "Put the files side by side", Cmd::Arrange(Layout::Side), false);
                    } else {
                        b(ui, Icon::Rows, "", "Put one file above the other", Cmd::Arrange(Layout::Stack), false);
                    }
                    let mut b = |ui: &mut Ui, icon: Icon, tip: &str, cmd: Cmd, on: bool| {
                        if button(ui, app, (icon, "", tip), cmd, on) {
                            out = Some(cmd);
                        }
                    };
                    b(ui, Icon::Fold, "Fold equal lines", Cmd::Collapse, v.collapse);
                    b(ui, Icon::Structure, "Show classes, functions and elements", Cmd::Outline, v.outline);
                    b(ui, Icon::Scroll, "Scroll all sides together", Cmd::SyncScroll, st.sync_scroll);
                    b(ui, Icon::Wrap, "Wrap long lines", Cmd::Wrap, st.wrap);
                    b(ui, Icon::Spaces, "Show spaces and tabs", Cmd::Spaces, st.show_spaces);
                    widgets::divider(ui);
                    let on = st.rules.ignores_anything();
                    let tool = Tool { icon: Icon::Filter, label: name("Ignore"), tip: "What the comparison leaves out", enabled: true, on };
                    panel(ui, tool, PopupCloseBehavior::CloseOnClickOutside, |ui| rules(ui, &mut st.rules));
                }
                Some(View::Folders(_)) => {
                    b(ui, Icon::Up, name("Previous"), "Previous difference", Cmd::Prev, false);
                    b(ui, Icon::Down, name("Next"), "Next difference", Cmd::Next, false);
                    widgets::divider(ui);
                    b(ui, Icon::Left, name("Copy left"), "Copy the selected items to the left", Cmd::ToLeft, false);
                    b(ui, Icon::Right, name("Copy right"), "Copy the selected items to the right", Cmd::ToRight, false);
                    let mut all = None;
                    let tool = Tool { icon: Icon::Mirror, label: name("Bring in line"), tip: "Copy everything, or make both sides equal", enabled: app.can(Cmd::MirrorRight), on: false };
                    panel(ui, tool, PopupCloseBehavior::CloseOnClick, |ui| {
                        for (t, c) in ALL_AT_ONCE {
                            let r = ui.selectable_label(false, t);
                            spots::note(t, r.rect);
                            if r.clicked() {
                                all = Some(c);
                            }
                        }
                    });
                    widgets::divider(ui);
                    let mut b = |ui: &mut Ui, icon: Icon, tip: &str, cmd: Cmd| {
                        if button(ui, app, (icon, "", tip), cmd, false) {
                            all = Some(cmd);
                        }
                    };
                    b(ui, Icon::Refresh, "Compare again", Cmd::Refresh);
                    b(ui, Icon::Swap, "Swap the sides", Cmd::Swap(0, 1));
                    b(ui, Icon::Expand, "Open all folders", Cmd::ExpandAll);
                    b(ui, Icon::Collapse, "Close all folders", Cmd::CollapseAll);
                    out = out.or(all);
                    widgets::divider(ui);
                    let toggle = |ui: &mut Ui, icon: Icon, label: &str, tip: &str, on: &mut bool| {
                        if widgets::tool(ui, Tool { icon, label, tip, enabled: true, on: *on }).clicked() {
                            *on = !*on;
                        }
                    };
                    toggle(ui, Icon::NotEqual, name("Only differences"), "Hide equal files", &mut st.hide_same);
                    toggle(ui, Icon::Folder, "", "Hide empty folders", &mut st.hide_empty);
                    let tool = Tool { icon: Icon::Filter, label: name("Filters"), tip: "Choose which files take part", enabled: true, on: false };
                    filters = widgets::tool(ui, tool).clicked();
                }
                None => {}
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if button(ui, app, (Icon::Gear, "", "Options"), Cmd::Options, false) {
                    out = Some(Cmd::Options);
                }
                if button(ui, app, (Icon::Search, "", "Find"), Cmd::Find, false) {
                    out = Some(Cmd::Find);
                }
            });
        });
        self.st = st;
        if filters {
            self.options = Some(options::Pages::filters(&self.st));
        }
        out
    }
}

/// Draws one tab. Tells whether it was clicked, and whether it shall close.
fn tab(ui: &mut Ui, id: Id, icon: Icon, title: &str, on: bool, dot: bool) -> (bool, bool, egui::Response) {
    let p = theme::of(ui);
    let font = theme::text(13.0);
    let short = widgets::fit_path(ui, title, &font, 260.0);
    let ink = if on { p.ink } else { p.soft };
    let words = ui.painter().layout_no_wrap(short, font, ink);
    let (r, _) = ui.allocate_exact_size(vec2(words.size().x + 62.0, 31.0), Sense::hover());
    let resp = ui.interact(r, id.with("tab"), Sense::click());
    let cross = Rect::from_center_size(pos2(r.right() - 16.0, r.center().y), vec2(20.0, 20.0));
    let x = ui.interact(cross, id.with("close tab"), Sense::click());
    let over = resp.hovered() || x.hovered();
    if on {
        ui.painter().rect_filled(r, widgets::TOP_ROUND, p.window);
        ui.painter().rect_filled(Rect::from_min_size(pos2(r.left() + 7.0, r.top()), vec2(r.width() - 14.0, 2.0)), 1.0, p.accent);
    } else if over {
        ui.painter().rect_filled(r, widgets::TOP_ROUND, p.hover);
    }
    icons::draw(ui.painter(), Rect::from_center_size(pos2(r.left() + 18.0, r.center().y), vec2(16.0, 16.0)), icon, if on { p.accent } else { p.soft });
    let at = pos2(r.left() + 32.0, r.center().y - words.size().y / 2.0);
    ui.painter().galley(at, words, ink);
    if dot && !x.hovered() {
        ui.painter().circle_filled(cross.center(), 4.0, p.warn);
    } else if on || over {
        if x.hovered() {
            ui.painter().rect_filled(cross, 5.0, p.line);
        }
        icons::draw(ui.painter(), cross.shrink(3.0), Icon::Close, p.soft);
    }
    (resp.clicked(), x.clicked() || resp.middle_clicked(), resp)
}
