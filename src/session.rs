//! What was compared: to open closed tabs again, and to keep a comparison
//! together with its options in a file.
use crate::settings::{FolderRules, Settings};
use crate::text::diff::Rules;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    Files(Vec<Option<PathBuf>>),
    Folders(Vec<Option<PathBuf>>),
}

impl What {
    pub fn paths(&self) -> &[Option<PathBuf>] {
        match self {
            What::Files(p) | What::Folders(p) => p,
        }
    }
}

/// The ending of a saved comparison, and what file dialogs call it.
pub const KIND: (&str, &str) = ("Saved comparison", "sidewise");

#[derive(Serialize, Deserialize)]
pub struct Session {
    version: u32,
    pub compare: What,
    pub rules: Rules,
    pub folders: FolderRules,
}

impl Session {
    pub fn new(compare: What, st: &Settings) -> Session {
        Session { version: 1, compare, rules: st.rules.clone(), folders: st.folders.clone() }
    }

    pub fn save(&self, to: &Path) -> Result<(), String> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        crate::disk::write(to, text.as_bytes(), false).map_err(|e| format!("Can't save {}: {e}", to.display()))
    }

    pub fn load(from: &Path) -> Result<Session, String> {
        let text = std::fs::read_to_string(from).map_err(|e| format!("Can't open {}: {e}", from.display()))?;
        let s: Session = serde_json::from_str(&text).map_err(|_| format!("{} isn't a saved comparison.", from.display()))?;
        let sides = s.compare.paths().len();
        let fits = matches!((&s.compare, sides), (What::Files(_), 2 | 3) | (What::Folders(_), 2));
        if fits { Ok(s) } else { Err(format!("{} isn't a saved comparison.", from.display())) }
    }
}

/// Whether a file is a saved comparison, going by its name.
pub fn is_one(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(KIND.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comparisons_can_be_kept() {
        let dir = crate::disk::tests::folder("session");
        let file = dir.join("mine.sidewise");
        let mut st = Settings::default();
        st.folders.exclude = "*.tmp".into();
        let what = What::Folders(vec![Some("/a".into()), Some("/b".into())]);
        Session::new(what.clone(), &st).save(&file).unwrap();
        let back = Session::load(&file).unwrap();
        assert!(is_one(&file) && back.compare == what && back.folders == st.folders);
        std::fs::write(&file, "{\"version\":1}").unwrap();
        assert!(Session::load(&file).is_err());
        assert!(Session::load(&dir.join("none")).is_err());
    }
}
