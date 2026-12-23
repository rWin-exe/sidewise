//! What the window needs from a comparison, whatever it is that gets compared.
//! A new kind of comparison has to offer this and nothing else.
use crate::command::{Cmd, Place};
use crate::files::FileView;
use crate::icons::Icon;
use crate::note::Note;
use crate::picker::Pick;
use crate::session::What;
use crate::settings::Settings;
use eframe::egui::{Context, Id, Pos2, Ui};
use std::path::{Path, PathBuf};

/// Why a comparison asks for a file or folder.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Purpose {
    /// Something else for a side.
    Open(usize),
    /// A place for the text of a side.
    Save(usize),
    Report,
    Patch,
    /// The folder to copy into.
    Target,
}

/// What a comparison tells the program around it.
pub enum Event {
    /// Something else is compared now.
    Opened,
    Saved(PathBuf),
    /// The merge is finished: close the tab.
    Finished,
    /// Something to compare in a tab of its own.
    Compare(What),
    /// The same, with texts that aren't in any file.
    Show(Box<FileView>),
    /// A page for the browser.
    Page(PathBuf),
}

/// Everything that has come up since the window looked last.
pub struct News {
    pub note: Option<Note>,
    pub wants: Option<(Pick, Purpose)>,
    pub events: Vec<Event>,
    /// Letters the fonts may not have yet.
    pub letters: Vec<char>,
}

pub trait Comparison {
    fn id(&self) -> Id;

    /// Which shortcuts belong to it.
    fn place(&self) -> Place;

    /// The part of the window that takes the keys.
    fn keys_id(&self) -> Id;

    /// The field with the path of a side.
    fn path_id(&self, side: usize) -> Id;

    fn title(&self) -> String;
    fn icon(&self) -> Icon;

    /// What is compared, to open it again later.
    fn what(&self) -> What;

    fn ui(&mut self, ui: &mut Ui, st: &mut Settings);
    fn status_line(&mut self, ui: &mut Ui);

    /// Whether a command would do anything right now.
    fn can(&self, cmd: Cmd) -> bool;
    fn run(&mut self, cmd: Cmd, ctx: &Context, st: &mut Settings);

    /// Closes what is open inside of it; false when there was nothing.
    fn escape(&mut self) -> bool;

    /// Puts the cursor back into the texts or the list.
    fn take_keys(&mut self);

    /// Whether one of its dialogs is open.
    fn asking(&self) -> bool;

    /// The answer of a file dialog, or none if the person backed out.
    fn picked(&mut self, what: Purpose, path: Option<PathBuf>, st: &Settings);

    /// What happens when this file or folder is dropped here, in words; none if
    /// it is of the wrong kind.
    fn welcomes(&self, path: &Path) -> Option<&'static str>;

    /// Takes a file or folder that was dropped at a place of the window.
    fn take(&mut self, path: &Path, at: Option<Pos2>);

    fn news(&mut self) -> News;

    /// Another part of the program saved this file.
    fn saved(&mut self, _file: &Path, _ctx: &Context, _st: &Settings) {}

    /// Whether something would be lost by closing it now.
    fn unsaved(&self) -> bool {
        false
    }

    /// Whether files are being copied or moved.
    fn working(&self) -> bool {
        false
    }

    /// Whether it is empty, so that nobody would miss it.
    fn blank(&self) -> bool {
        self.what().paths().iter().all(Option::is_none)
    }

    /// Whether nothing is left to do.
    #[cfg(test)]
    fn idle(&self) -> bool;

    /// What is still going on, for the message of a test that waits in vain.
    #[cfg(test)]
    fn why(&self) -> String {
        String::new()
    }

    /// Checks what must be true at any time, whatever the person does.
    #[cfg(test)]
    fn check(&self);
}
