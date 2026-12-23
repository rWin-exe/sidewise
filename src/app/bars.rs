//! Menus, tabs and the toolbar.
use super::*;
use crate::command::keys_of;
use crate::settings::Look;
use crate::text::diff::{Detail, Rules};
use crate::text::syntax::Lang;
use eframe::egui::{PopupCloseBehavior, TextWrapMode};

struct Menu<'a> {
    app: &'a App,
    out: Option<Cmd>,
}

impl Menu<'_> {
    fn item(&mut self, ui: &mut Ui, text: &str, cmd: Cmd) {
        let keys = keys_of(ui.ctx(), cmd).unwrap_or_default();
        let r = ui.add_enabled(self.app.can(cmd), Button::new(text).shortcut_text(keys).wrap_mode(TextWrapMode::Extend));
        spots::note(text, r.rect);
        if r.clicked() {
            self.out = Some(cmd);
            ui.close_menu();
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

    fn top<R>(&mut self, ui: &mut Ui, name: &str, add: impl FnOnce(&mut Self, &mut Ui) -> R) {
        let r = widgets::menu(ui, name, |ui| {
            ui.set_min_width(230.0);
            add(self, ui)
        });
        spots::note(format_args!("menu {name}"), r.rect);
    }
}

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
        let before = (st.rules.clone(), st.look, st.hide_same, st.hide_empty, st.show_size, st.show_date);
        let mut recent = None;
        let mut m = Menu { app: self, out: None };
        let (files, folders) = match self.front() {
            Some(View::Files(v)) => (Some(v), None),
            Some(View::Folders(v)) => (None, Some(v)),
            None => (None, None),
        };
        let any = files.is_some() || folders.is_some();
        let three = files.is_some_and(|v| v.three());
        egui::menu::bar(ui, |ui| {
            // Flat until the pointer is over them.
            ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
            ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::NONE;
            ui.spacing_mut().button_padding = vec2(9.0, 3.0);
            ui.spacing_mut().item_spacing.x = 1.0;
            m.top(ui, "File", |m, ui| {
                m.item(ui, "Compare two files", Cmd::NewFiles);
                m.item(ui, "Compare three files", Cmd::NewThree);
                m.item(ui, "Compare folders", Cmd::NewFolders);
                if files.is_some() {
                    m.item(ui, "Compare the current file", Cmd::CompareCurrent);
                }
                ui.separator();
                if any {
                    let what = if files.is_some() { "file" } else { "folder" };
                    m.item(ui, &format!("Open the left {what}…"), Cmd::Open(0));
                    if three {
                        m.item(ui, "Open the middle file…", Cmd::Open(1));
                    }
                    m.item(ui, &format!("Open the right {what}…"), Cmd::Open(1 + three as usize));
                }
                ui.menu_button("Recent", |ui| {
                    if st.recent.is_empty() {
                        ui.add_enabled(false, Button::new("Nothing yet"));
                    }
                    for r in &st.recent {
                        let b = ui.add(Button::new(start::names(r)).wrap_mode(TextWrapMode::Extend));
                        if b.on_hover_text(start::places(r, "\n")).clicked() {
                            recent = Some(r.clone());
                            ui.close_menu();
                        }
                    }
                });
                m.item(ui, "Open a saved comparison…", Cmd::OpenSession);
                if any {
                    m.item(ui, "Save this comparison…", Cmd::SaveSession);
                }
                ui.separator();
                if files.is_some() {
                    m.item(ui, "Save", Cmd::Save);
                    m.item(ui, "Save as…", Cmd::SaveAs);
                    m.item(ui, "Save all", Cmd::SaveAll);
                    ui.separator();
                }
                if any {
                    m.item(ui, "Save a report…", Cmd::Report);
                }
                if files.is_some() {
                    m.item(ui, "Save the changes as a patch…", Cmd::Patch);
                    m.item(ui, "Print…", Cmd::Print);
                }
                if any {
                    ui.separator();
                }
                m.item(ui, "Close the tab", Cmd::Close);
                m.item(ui, "Close the other tabs", Cmd::CloseOthers);
                m.item(ui, "Open the last closed tab", Cmd::Reopen);
                m.item(ui, "Quit", Cmd::Quit);
            });
            if files.is_some() {
                m.top(ui, "Edit", |m, ui| {
                    m.item(ui, "Undo", Cmd::Undo);
                    m.item(ui, "Redo", Cmd::Redo);
                    ui.separator();
                    m.item(ui, "Cut", Cmd::Cut);
                    m.item(ui, "Copy", Cmd::Copy);
                    m.item(ui, "Paste", Cmd::Paste);
                    m.item(ui, "Select all", Cmd::SelectAll);
                    ui.separator();
                    m.item(ui, "Find…", Cmd::Find);
                    m.item(ui, "Replace…", Cmd::Replace);
                    m.item(ui, "Find next", Cmd::FindNext);
                    m.item(ui, "Find previous", Cmd::FindPrev);
                    m.item(ui, "Go to line…", Cmd::GotoLine);
                    ui.separator();
                    m.item(ui, "Set or remove a bookmark", Cmd::BookmarkToggle);
                    m.item(ui, "Next bookmark", Cmd::BookmarkNext);
                    m.item(ui, "Previous bookmark", Cmd::BookmarkPrev);
                    m.item(ui, "Remove all bookmarks", Cmd::BookmarkClear);
                    ui.separator();
                    m.item(ui, "Copy the path", Cmd::CopyPath);
                    m.item(ui, "Show in the file manager", Cmd::Reveal);
                });
            }
            if folders.is_some() {
                m.top(ui, "Edit", |m, ui| {
                    m.item(ui, "Select all", Cmd::SelectAll);
                    m.item(ui, "Select changed files", Cmd::SelectModified);
                    m.item(ui, "Select items only on the left", Cmd::SelectRemoved);
                    m.item(ui, "Select items only on the right", Cmd::SelectAdded);
                    m.item(ui, "Invert the selection", Cmd::SelectInvert);
                    ui.separator();
                    m.item(ui, "Find…", Cmd::Find);
                    m.item(ui, "Find text in the files…", Cmd::FindInside);
                    m.item(ui, "Find next", Cmd::FindNext);
                    m.item(ui, "Find previous", Cmd::FindPrev);
                    ui.separator();
                    m.item(ui, "Rename…", Cmd::Rename);
                    m.item(ui, "New folder…", Cmd::NewFolder);
                    m.item(ui, "Move to the trash…", Cmd::Trash);
                    ui.separator();
                    m.item(ui, "Copy the path", Cmd::CopyPath);
                    m.item(ui, "Show in the file manager", Cmd::Reveal);
                });
            }
            m.top(ui, "View", |m, ui| {
                if let Some(v) = files {
                    m.choice(ui, v.layout == Layout::Side, "Side by side", Cmd::Arrange(Layout::Side));
                    m.choice(ui, v.layout == Layout::Stack, "One above the other", Cmd::Arrange(Layout::Stack));
                    if three {
                        m.choice(ui, v.layout == Layout::Mixed, "Middle file below", Cmd::Arrange(Layout::Mixed));
                        m.choice(ui, v.layout == Layout::First, "Only left and middle", Cmd::Arrange(Layout::First));
                        m.choice(ui, v.layout == Layout::Last, "Only middle and right", Cmd::Arrange(Layout::Last));
                    }
                    ui.separator();
                    m.switch(ui, v.collapse, "Fold equal lines", Cmd::Collapse);
                    m.item(ui, "Fold or show equal lines here", Cmd::FoldHere);
                    m.switch(ui, v.outline, "Structure", Cmd::Outline);
                    m.switch(ui, st.sync_scroll, "Scroll together", Cmd::SyncScroll);
                    m.switch(ui, st.wrap, "Wrap long lines", Cmd::Wrap);
                    m.switch(ui, st.show_spaces, "Show spaces and tabs", Cmd::Spaces);
                    ui.separator();
                    m.item(ui, "Larger text", Cmd::Bigger);
                    m.item(ui, "Smaller text", Cmd::Smaller);
                    m.item(ui, "Normal text size", Cmd::NormalSize);
                    let now = v.panes[v.focus].lang;
                    ui.menu_button("Language", |ui| {
                        ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                            for l in Lang::all() {
                                m.choice(ui, l == now, l.name(), Cmd::Language(l));
                            }
                        });
                    });
                    ui.separator();
                }
                if folders.is_some() {
                    m.item(ui, "Open all folders", Cmd::ExpandAll);
                    m.item(ui, "Close all folders", Cmd::CollapseAll);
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
            });
            if any {
                m.top(ui, "Compare", |m, ui| {
                    m.item(ui, "Next difference", Cmd::Next);
                    m.item(ui, "Previous difference", Cmd::Prev);
                    if three {
                        m.item(ui, "Next conflict", Cmd::NextConflict);
                        m.item(ui, "Previous conflict", Cmd::PrevConflict);
                    }
                    ui.separator();
                    if files.is_some() {
                        rules(ui, &mut st.rules);
                        widgets::check(ui, &mut st.rules.similar_lines, "Pair similar lines");
                        ui.separator();
                        for (d, t) in [(Detail::Line, "Mark whole lines"), (Detail::Word, "Mark changed words"), (Detail::Symbol, "Mark changed letters")] {
                            widgets::choice(ui, &mut st.rules.detail, d, t);
                        }
                        ui.separator();
                        m.item(ui, "Read again", Cmd::Refresh);
                    } else {
                        m.item(ui, "Compare the selected items", Cmd::CompareSelected);
                        m.item(ui, "Compare everything again", Cmd::Refresh);
                        m.item(ui, "Compare the selected items again", Cmd::RefreshSelected);
                    }
                });
            }
            if files.is_some() {
                m.top(ui, "Merge", |m, ui| {
                    m.item(ui, if three { "Use the left version" } else { "Copy to the right" }, Cmd::ToRight);
                    m.item(ui, if three { "Use the right version" } else { "Copy to the left" }, Cmd::ToLeft);
                    m.item(ui, "Insert the left version before", Cmd::BeforeRight);
                    m.item(ui, "Insert the left version after", Cmd::AfterRight);
                    m.item(ui, "Insert the right version before", Cmd::BeforeLeft);
                    m.item(ui, "Insert the right version after", Cmd::AfterLeft);
                    m.item(ui, "Remove these lines", Cmd::RemoveBlock);
                    ui.separator();
                    m.item(ui, if three { "Use the whole left file" } else { "Copy all changes to the right" }, Cmd::AllRight);
                    m.item(ui, if three { "Use the whole right file" } else { "Copy all changes to the left" }, Cmd::AllLeft);
                    if three {
                        m.item(ui, "Merge everything without conflicts", Cmd::AutoMerge);
                    }
                    ui.separator();
                    m.item(ui, if three { "Swap left and right" } else { "Swap the sides" }, Cmd::Swap(0, 1 + three as usize));
                    if three {
                        m.item(ui, "Swap left and middle", Cmd::Swap(0, 1));
                        m.item(ui, "Swap middle and right", Cmd::Swap(1, 2));
                    }
                    if m.app.can(Cmd::Accept) {
                        ui.separator();
                        m.item(ui, "Show the original or the merged file", Cmd::ShowBase);
                        m.item(ui, "Take my version", Cmd::TakeAll(0));
                        m.item(ui, "Take the original version", Cmd::TakeAll(1));
                        m.item(ui, "Take their version", Cmd::TakeAll(2));
                        m.item(ui, "Accept the result", Cmd::Accept);
                    }
                });
            }
            if folders.is_some() {
                m.top(ui, "Copy", |m, ui| {
                    m.item(ui, "Copy the selected items to the right…", Cmd::ToRight);
                    m.item(ui, "Copy the selected items to the left…", Cmd::ToLeft);
                    m.item(ui, "Copy the selected items to a folder…", Cmd::CopyTo);
                    ui.separator();
                    m.item(ui, "Copy all differences to the right…", Cmd::AllRight);
                    m.item(ui, "Copy all differences to the left…", Cmd::AllLeft);
                    ui.separator();
                    m.item(ui, "Make the right side like the left…", Cmd::MirrorRight);
                    m.item(ui, "Make the left side like the right…", Cmd::MirrorLeft);
                    ui.separator();
                    m.item(ui, "Swap the sides", Cmd::Swap(0, 1));
                });
            }
            m.top(ui, "Tools", |m, ui| m.item(ui, "Options…", Cmd::Options));
            m.top(ui, "Help", |m, ui| {
                m.item(ui, "Shortcuts", Cmd::Keys);
                m.item(ui, "About Sidewise", Cmd::About);
            });
        });
        let out = m.out;
        self.st = st;
        if before != (self.st.rules.clone(), self.st.look, self.st.hide_same, self.st.hide_empty, self.st.show_size, self.st.show_date) {
            self.st.save();
        }
        if let Some(r) = recent {
            self.open(&r);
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
                    let paths: Vec<PathBuf> = t.what().paths().iter().flatten().cloned().collect();
                    if !paths.is_empty() {
                        r.clone().on_hover_text(start::places(&paths, "\n"));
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
        let before = (st.rules.clone(), st.hide_same, st.hide_empty);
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
                        for (t, c) in [
                            ("Copy all differences to the right…", Cmd::AllRight),
                            ("Copy all differences to the left…", Cmd::AllLeft),
                            ("Make the right side like the left…", Cmd::MirrorRight),
                            ("Make the left side like the right…", Cmd::MirrorLeft),
                        ] {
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
        if before != (self.st.rules.clone(), self.st.hide_same, self.st.hide_empty) {
            self.st.save();
        }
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
