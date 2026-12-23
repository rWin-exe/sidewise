//! What appears above the comparisons: questions, help and short messages.
use super::*;
use crate::command::{Place, keys_text, shortcuts};

pub(super) struct Help {
    /// The shortcuts, or else what this program is.
    pub keys: bool,
    pub filter: String,
}

impl App {
    pub(super) fn windows(&mut self, ctx: &Context) {
        if self.leaving.as_ref().is_some_and(|l| !l.saving) {
            self.leaving_dialog(ctx);
        } else if self.options.is_some() {
            self.options_dialog(ctx);
        } else if self.help.is_some() {
            self.help_dialog(ctx);
        }
        self.drop_hint(ctx);
        self.waiting(ctx);
        self.toast(ctx);
    }

    fn leaving_dialog(&mut self, ctx: &Context) {
        let open = self.unsaved();
        let merge = open.iter().find(|i| matches!(&self.tabs[**i], View::Files(v) if v.merge.is_some())).copied();
        if let Some(i) = merge {
            let answer = widgets::dialog(ctx, "The merge isn't finished", 460.0, |ui| {
                ui.label(
                    "Another program waits for the merged file. Accept what is in the middle now, or leave the file as it is on disk?",
                );
                widgets::answers(ui, &["Cancel", "Leave it as it is", "Accept the result"])
            });
            match answer {
                Some(0) => self.leaving = None,
                Some(1) => {
                    let id = self.tabs[i].id();
                    self.close(id, ctx);
                    if self.unsaved().is_empty() {
                        self.leave_now(ctx);
                    }
                }
                Some(_) => {
                    self.leaving = None;
                    self.show(i);
                    self.run(Cmd::Accept, ctx);
                }
                None => {}
            }
            return;
        }
        let mut names = vec![];
        for i in &open {
            if let View::Files(v) = &self.tabs[*i] {
                names.extend(v.panes.iter().filter(|p| p.doc.dirty()).map(|p| (p.name(), p.doc.path.clone())));
            }
        }
        let title = if names.len() == 1 { "Save your changes?" } else { "Save these changes?" };
        let answer = widgets::dialog(ctx, title, 480.0, |ui| {
            let pal = theme::of(ui);
            ui.label(if names.len() == 1 {
                "This file has changes that aren't saved:"
            } else {
                "These files have changes that aren't saved:"
            });
            ui.add_space(4.0);
            for (name, path) in names.iter().take(8) {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    icons::draw(ui.painter(), r, Icon::File, pal.accent);
                    ui.label(RichText::new(name).font(theme::bold(13.0)));
                    let dir =
                        path.as_ref().and_then(|p| p.parent()).map_or("not saved anywhere yet".to_string(), |p| p.display().to_string());
                    let font = theme::text(12.0);
                    let dir = widgets::fit_path(ui, &dir, &font, ui.available_width() - 4.0);
                    ui.label(RichText::new(dir).font(font).color(pal.soft));
                });
            }
            if names.len() > 8 {
                ui.colored_label(pal.soft, format!("and {} more", names.len() - 8));
            }
            widgets::answers(ui, &["Cancel", "Don't save", if names.len() == 1 { "Save" } else { "Save all" }])
        });
        match answer {
            Some(0) => self.leaving = None,
            Some(1) => self.leave_now(ctx),
            Some(_) => {
                for t in &mut self.tabs {
                    if let View::Files(v) = t {
                        v.refused = false;
                    }
                }
                if let Some(l) = &mut self.leaving {
                    l.saving = true;
                }
                ctx.request_repaint();
            }
            None => {}
        }
    }

    fn help_dialog(&mut self, ctx: &Context) {
        let Some(mut help) = self.help.take() else { return };
        let answer = if help.keys {
            widgets::dialog(ctx, "Shortcuts", 560.0, |ui| {
                let field =
                    ui.add(TextEdit::singleline(&mut help.filter).hint_text("Look for a command or a key").desired_width(f32::INFINITY));
                spots::note("find a shortcut", field.rect);
                widgets::take_cursor(ui, &field);
                ui.add_space(4.0);
                let height = (ctx.content_rect().height() - 260.0).clamp(160.0, 520.0);
                ScrollArea::vertical().max_height(height).auto_shrink(false).show(ui, |ui| Self::key_list(ui, &help.filter));
                widgets::answers(ui, &["Close"])
            })
        } else {
            widgets::dialog(ctx, "About Sidewise", 460.0, |ui| {
                let soft = theme::of(ui).soft;
                ui.label(concat!("Version ", env!("CARGO_PKG_VERSION")));
                ui.add_space(6.0);
                ui.label(
                    "Compares and merges files and folders side by side. Everything stays on this computer; the program never goes online.",
                );
                ui.add_space(8.0);
                ui.label(RichText::new("Built with Rust and egui. Letters: Noto Sans by the Noto project authors, Apache License 2.0; Hack and emoji-icon-font, MIT License; Ubuntu Light, Ubuntu Font Licence 1.0; Noto Emoji, SIL Open Font License 1.1.").size(12.0).color(soft));
                widgets::answers(ui, &["Close"])
            })
        };
        if answer.is_none() {
            self.help = Some(help);
        }
    }

    fn key_list(ui: &mut Ui, filter: &str) {
        let pal = theme::of(ui);
        let ctx = ui.ctx().clone();
        let what = filter.trim().to_lowercase();
        let mut any = false;
        for (place, title) in [(Place::Everywhere, "Everywhere"), (Place::Files, "In files"), (Place::Folders, "In folders")] {
            let mut list: Vec<(String, &str)> =
                shortcuts().iter().filter(|s| s.place == place && !s.say.is_empty()).map(|s| (keys_text(&ctx, s), s.say)).collect();
            if place == Place::Folders {
                // These two arrive as letters, not as keys.
                list.push(("Alt+*".into(), "Select changed files"));
                list.push(("Letters".into(), "Jump to a name that starts like this"));
            }
            list.retain(|(k, t)| k.to_lowercase().contains(&what) || t.to_lowercase().contains(&what));
            if list.is_empty() {
                continue;
            }
            any = true;
            widgets::heading(ui, title);
            for (keys, text) in list {
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(150.0, 20.0), Sense::hover());
                    ui.painter().text(r.left_center(), Align2::LEFT_CENTER, keys, theme::text(12.5), pal.accent);
                    ui.label(text);
                });
            }
        }
        if !any {
            ui.colored_label(pal.soft, "Nothing fits.");
        }
    }

    /// Tells what happens when files are let go over the window.
    fn drop_hint(&self, ctx: &Context) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.hovered_files.iter().filter_map(|f| f.path.clone()).collect());
        if files.is_empty() || self.busy() {
            return;
        }
        let pal = theme::palette(ctx.global_style().visuals.dark_mode);
        let here = self.front().and_then(|v| v.welcomes(&files[0]));
        let say = match (files.len(), here) {
            (1, Some(say)) => say,
            (1, _) if session::is_one(&files[0]) => "Drop to open the saved comparison",
            (1, _) => "Drop to compare it with another one",
            (2 | 3, _) => "Drop to compare them",
            _ => "Only two or three files, or two folders, can be compared",
        };
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::unique("drop")));
        let screen = ctx.content_rect();
        p.rect(screen.shrink(6.0), 10.0, pal.accent.gamma_multiply(0.12), Stroke::new(2.0_f32, pal.accent), StrokeKind::Inside);
        let words = p.layout_no_wrap(say.into(), theme::bold(17.0), pal.ink);
        let r = Rect::from_center_size(screen.center(), words.size() + vec2(48.0, 30.0));
        p.rect(r, 10.0, pal.paper, Stroke::new(1.0_f32, pal.accent), StrokeKind::Inside);
        p.galley(r.center() - words.size() / 2.0, words, pal.ink);
    }

    /// The way out if the desktop's file dialog got lost.
    fn waiting(&mut self, ctx: &Context) {
        let Some((_, _, since)) = &self.asked else { return };
        if since.elapsed() < Duration::from_secs(3) || !ctx.input(|i| i.focused) {
            return;
        }
        let mut stop = false;
        egui::Area::new(Id::unique("waiting")).order(egui::Order::Foreground).anchor(Align2::CENTER_BOTTOM, [0.0, -84.0]).show(ctx, |ui| {
            Frame::popup(ui.style()).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(14.0));
                    ui.label("Waiting for the file dialog. It may be behind this window.");
                    stop = widgets::link(ui, "Stop waiting").clicked();
                });
            });
        });
        if stop && let Some((_, who, _)) = self.asked.take() {
            self.answer(who, None);
        }
    }

    fn toast(&mut self, ctx: &Context) {
        let Some((Note { text, warns: bad }, at)) = &self.toast else { return };
        let bad = *bad;
        // Long enough to read it.
        let time = 3.0 + text.chars().count() as f32 * 0.05 + if bad { 6.0 } else { 0.0 };
        let left = time - at.elapsed().as_secs_f32();
        let mut close = left <= 0.0;
        if !close {
            egui::Area::new(Id::unique("toast")).order(egui::Order::Foreground).anchor(Align2::CENTER_BOTTOM, [0.0, -40.0]).show(
                ctx,
                |ui| {
                    let pal = theme::of(ui);
                    Frame::popup(ui.style()).inner_margin(Margin::symmetric(12, 7)).show(ui, |ui| {
                        ui.set_max_width((ctx.content_rect().width() - 120.0).clamp(40.0, 720.0));
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(17.0, 17.0), Sense::hover());
                            icons::draw(
                                ui.painter(),
                                r,
                                if bad { Icon::Warn } else { Icon::Info },
                                if bad { pal.warn } else { pal.accent },
                            );
                            ui.add(egui::Label::new(text.as_str()).wrap());
                            close = widgets::tool(
                                ui,
                                Tool { icon: Icon::Close, label: "", tip: "Close the message", enabled: true, on: false },
                            )
                            .clicked();
                        });
                    });
                },
            );
            ctx.request_repaint_after(Duration::from_secs_f32(left.max(0.05)));
        }
        if close {
            self.toast = None;
        }
    }
}
