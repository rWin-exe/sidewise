//! Asks for files and folders with the desktop's own dialogs, without freezing
//! the window while they are open.
use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Want {
    File,
    Save,
    Folder,
}

#[derive(Clone, Debug)]
pub struct Pick {
    pub want: Want,
    pub title: &'static str,
    pub dir: Option<PathBuf>,
    pub name: Option<String>,
    /// What to call the kind of file, and its ending.
    pub kind: Option<(&'static str, &'static str)>,
}

impl Pick {
    pub fn new(want: Want, title: &'static str) -> Pick {
        Pick { want, title, dir: None, name: None, kind: None }
    }

    /// Starts in the folder of `path` and proposes its name.
    pub fn near(mut self, path: Option<&PathBuf>) -> Pick {
        if let Some(p) = path {
            self.dir = p.parent().filter(|d| !d.as_os_str().is_empty()).map(PathBuf::from);
            self.name = p.file_name().map(|n| n.to_string_lossy().into_owned());
        }
        self
    }

    pub fn named(mut self, name: String, kind: (&'static str, &'static str)) -> Pick {
        self.name = Some(name);
        self.kind = Some(kind);
        self
    }

    /// Adds the ending to a name that was typed without one. The dialog only
    /// asked about the name as it is, so another file must not be hit by this.
    fn complete(&self, file: PathBuf) -> PathBuf {
        match self.kind {
            Some((_, end)) if self.want == Want::Save && file.extension().is_none() => {
                let whole = file.with_extension(end);
                if whole.exists() { file } else { whole }
            }
            _ => file,
        }
    }
}

pub struct Picking(Receiver<Option<PathBuf>>);

impl Picking {
    /// `None` while the dialog is still open.
    pub fn answer(&self) -> Option<Option<PathBuf>> {
        match self.0.try_recv() {
            Ok(a) => Some(a),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(None),
        }
    }
}

#[cfg(test)]
thread_local! {
    /// What the next dialogs answer in tests, and what was asked.
    pub static ANSWERS: std::cell::RefCell<Vec<Option<PathBuf>>> = const { std::cell::RefCell::new(Vec::new()) };
    pub static ASKED: std::cell::RefCell<Vec<Pick>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
pub fn start(p: Pick, _: &egui::Context) -> Picking {
    let (tx, rx) = channel();
    let next = ANSWERS.with(|a| {
        let mut a = a.borrow_mut();
        (!a.is_empty()).then(|| a.remove(0)).flatten()
    });
    tx.send(next.map(|f| p.complete(f))).unwrap();
    ASKED.with(|a| a.borrow_mut().push(p));
    Picking(rx)
}

#[cfg(not(test))]
pub fn start(p: Pick, ctx: &egui::Context) -> Picking {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    let ask = move || {
        let mut d = rfd::FileDialog::new().set_title(p.title);
        if let Some(dir) = p.dir.as_ref().filter(|d| d.is_dir()) {
            d = d.set_directory(dir);
        }
        if let (Some(name), Want::Save) = (&p.name, p.want) {
            d = d.set_file_name(name);
        }
        if let Some((name, end)) = p.kind {
            d = d.add_filter(name, &[end]).add_filter("All files", &["*"]);
        }
        let answer = match p.want {
            Want::File => d.pick_file(),
            Want::Save => d.save_file(),
            Want::Folder => d.pick_folder(),
        };
        let _ = tx.send(answer.map(|f| p.complete(f)));
        ctx.request_repaint();
    };
    // Only macOS insists on showing dialogs from the main thread.
    if cfg!(target_os = "macos") {
        ask();
    } else {
        std::thread::spawn(ask);
    }
    Picking(rx)
}
