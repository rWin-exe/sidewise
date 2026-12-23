//! Short messages for the person. Whoever writes one says whether something went
//! wrong, so that nobody has to guess it from the words later.

use std::sync::{Mutex, PoisonError};

/// What work in the background has to say, until the window looks for it.
static INBOX: Mutex<Vec<Note>> = Mutex::new(Vec::new());

pub fn post(note: Note) {
    INBOX.lock().unwrap_or_else(PoisonError::into_inner).push(note);
}

pub fn collect() -> Vec<Note> {
    std::mem::take(&mut INBOX.lock().unwrap_or_else(PoisonError::into_inner))
}

#[derive(Clone, PartialEq, Debug)]
pub struct Note {
    pub text: String,
    /// Something went wrong or needs attention: shown longer and with a sign.
    pub warns: bool,
}

impl Note {
    pub fn warn(text: impl Into<String>) -> Note {
        Note { text: text.into(), warns: true }
    }
}

impl<T: Into<String>> From<T> for Note {
    fn from(text: T) -> Note {
        Note { text: text.into(), warns: false }
    }
}

/// What to say about something that worked or didn't.
pub fn of(done: Result<String, String>) -> Note {
    done.map_or_else(Note::warn, Note::from)
}
