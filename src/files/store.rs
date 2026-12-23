//! Opening, reading again and saving the files of a comparison.
use super::*;
use crate::picker::Want;

const SAVE_FIRST: &str = "Save this side first, or undo its changes, before opening another file there.";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Saved {
    Yes,
    No,
    /// A question has to be answered first.
    Waiting,
}

impl FileView {
    pub fn load(&mut self, p: usize, path: &Path) {
        if self.panes[p].doc.dirty() {
            self.message = Some(SAVE_FIRST.into());
            return;
        }
        if self.merge.is_some() {
            self.message = Some("This merge belongs to its three files. Open others in a new comparison.".into());
            return;
        }
        match Doc::load(path) {
            Ok(d) => self.put(p, d),
            Err(e) => {
                let pane = &mut self.panes[p];
                pane.path_text = pane.doc.path.as_ref().map_or(String::new(), |p| p.display().to_string());
                self.message = Some(Note::warn(e));
            }
        }
    }

    pub(super) fn browse(&mut self, p: usize) {
        if self.panes[p].doc.dirty() {
            self.message = Some(SAVE_FIRST.into());
            return;
        }
        let near = self.panes[p].doc.path.as_ref().or(self.panes.iter().find_map(|p| p.doc.path.as_ref()));
        self.wants = Some((Pick::new(Want::File, "Choose a file to compare").near(near), Purpose::Open(p)));
    }

    pub fn save(&mut self, p: usize, new_place: bool, force: bool) -> Saved {
        // Saving over the original by accident would lose it: the merged file
        // gets a place of its own the first time.
        let merged = self.three() && p == 1 && !self.result_saved && self.merge.is_none();
        if p == 1 {
            self.show_base(false);
        }
        let d = &mut self.panes[p].doc;
        if d.binary {
            self.message = Some(NOT_TEXT.into());
            return Saved::No;
        }
        match d.path.clone() {
            Some(path) if !new_place && !merged => {
                if !force && d.disk() == Disk::Changed {
                    self.ask = Some(Ask::Overwrite(p));
                    return Saved::Waiting;
                }
                self.write(p, &path)
            }
            path => {
                let title = if merged { "Save the merged file" } else { "Save as" };
                self.wants = Some((Pick::new(Want::Save, title).near(path.as_ref()), Purpose::Save(p)));
                Saved::Waiting
            }
        }
    }

    pub(super) fn write(&mut self, p: usize, path: &Path) -> Saved {
        let pane = &mut self.panes[p];
        let enc = pane.doc.enc;
        if let Err(e) = pane.doc.save(path, self.keep_old) {
            self.message = Some(Note::warn(e));
            return Saved::No;
        }
        if pane.doc.enc != enc {
            self.message =
                Some(Note::warn(format!("Saved as {}, because {} doesn't have all of these letters.", pane.doc.enc.name(), enc.name())));
        }
        pane.path_text = path.display().to_string();
        if self.merge.is_none() {
            pane.title = None;
        }
        let lang = Lang::guess(Some(path), &pane.doc.lines[0]);
        if lang != Lang::default() && lang != pane.lang {
            pane.lang = lang;
            pane.colors = None;
        }
        if p == 1 {
            self.result_saved = true;
        }
        self.panes[p].disk = Disk::Same;
        self.check_twice();
        self.events.push(Event::Saved(path.to_path_buf()));
        Saved::Yes
    }

    pub fn next_dirty(&self) -> Option<usize> {
        let aside = self.merge.iter().filter_map(|m| m.aside.as_ref());
        self.panes.iter().position(|p| p.doc.dirty()).or(aside.into_iter().any(|p| p.doc.dirty()).then_some(1))
    }

    /// Saves every changed side. When one of them needs an answer first, it goes
    /// on from there.
    pub(super) fn save_all(&mut self) {
        self.saving_all = (0..self.panes.len()).any(|p| self.panes[p].doc.dirty() && self.save(p, false, false) == Saved::Waiting);
    }

    /// A question about saving a side was answered.
    pub(super) fn answered(&mut self, saved: Saved) {
        self.refused |= saved != Saved::Yes;
        if std::mem::take(&mut self.saving_all) && saved == Saved::Yes {
            self.save_all();
        }
    }

    /// Reads all files again. Not the one Git waits for: there it left marks in
    /// the text, and the merge here is meant to take their place.
    pub(super) fn reload_all(&mut self) {
        (0..self.panes.len()).filter(|p| *p != 1 || self.merge.is_none()).collect::<Vec<_>>().into_iter().for_each(|p| self.reload(p));
    }

    pub(super) fn reload(&mut self, p: usize) {
        if self.panes[p].doc.path.is_some() {
            self.panes[p].disk = Disk::Same;
            match self.panes[p].doc.reload() {
                Ok(()) => {
                    self.letters = true;
                    if self.three() && !self.is_result(p) {
                        self.panes[p].begin();
                    }
                }
                Err(e) => {
                    self.panes[p].doc.accept_disk();
                    self.message = Some(Note::warn(e));
                }
            }
        }
    }

    /// Looks once a second whether another program changed a file.
    pub(super) fn watch(&mut self, ctx: &Context, st: &Settings) {
        ctx.request_repaint_after(Duration::from_secs(1));
        if self.checked.elapsed() < Duration::from_millis(900) {
            return;
        }
        self.checked = Instant::now();
        for p in 0..self.panes.len() {
            let disk = self.panes[p].doc.disk();
            // A merge is never thrown away without asking.
            if disk == Disk::Changed && st.watch && !self.panes[p].doc.dirty() && !self.is_result(p) {
                self.message = Some(format!("Another program changed “{}”. It was read again.", self.panes[p].name()).into());
                self.reload(p);
            } else {
                self.panes[p].disk = disk;
            }
        }
    }
}
