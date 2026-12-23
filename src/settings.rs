//! What the person can change, and where it is kept.
use crate::text::diff::{Kind, Rules};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Colors {
    pub modified: [u8; 4],
    pub inserted: [u8; 4],
    pub missing: [u8; 4],
    pub moved: [u8; 4],
}

impl Default for Colors {
    fn default() -> Self {
        Colors {
            modified: [0, 150, 250, 65],
            inserted: [75, 235, 0, 65],
            missing: [255, 80, 120, 65],
            moved: [192, 192, 192, 60],
        }
    }
}

impl Colors {
    pub fn of(&self, kind: Kind) -> [u8; 4] {
        match kind {
            Kind::Changed => self.modified,
            Kind::New => self.inserted,
            Kind::Missing => self.missing,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Look {
    #[default]
    System,
    Light,
    Dark,
}

/// How the sides of a comparison are arranged.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Layout {
    #[default]
    Side,
    Stack,
    /// Three files: the outer ones on top, the middle one below.
    Mixed,
    First,
    Last,
}

/// What decides which files take part and when two of them are equal.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FolderRules {
    pub use_include: bool,
    pub include: String,
    pub use_exclude: bool,
    pub exclude: String,
    pub use_exclude_folders: bool,
    pub exclude_folders: String,
    pub hidden_files: bool,
    pub system_files: bool,
    pub skip_big: bool,
    pub big_bytes: u64,
    /// Read the files even when size and date already agree.
    pub always_read: bool,
    /// Compare as text with the ignore rules below, not byte by byte.
    pub as_text: bool,
    pub text: Rules,
}

impl Default for FolderRules {
    fn default() -> Self {
        FolderRules {
            use_include: true,
            include: "*.*".into(),
            use_exclude: true,
            exclude: String::new(),
            use_exclude_folders: true,
            exclude_folders: String::new(),
            hidden_files: false,
            system_files: false,
            skip_big: false,
            big_bytes: 10_485_760,
            always_read: true,
            as_text: true,
            text: Rules::default(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Place {
    pub size: [f32; 2],
    pub full: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub look: Look,
    /// Written by version 0.1 only.
    #[serde(skip_serializing)]
    dark: bool,
    pub rules: Rules,
    pub colors: Colors,
    pub font_size: f32,
    pub tab_size: usize,
    pub wrap: bool,
    pub show_spaces: bool,
    pub sync_scroll: bool,
    pub collapse_on_open: bool,
    pub two: Layout,
    pub three: Layout,
    /// Read a file again when another program changes it.
    pub watch: bool,
    /// Keep the old version as a .bak file when saving.
    pub keep_old: bool,
    pub folders: FolderRules,
    pub hide_same: bool,
    pub hide_empty: bool,
    pub show_size: bool,
    pub show_date: bool,
    pub expand_changed: bool,
    /// How many levels are opened by themselves; 0 means all.
    pub expand_levels: u32,
    pub color_folders: bool,
    /// Files that get replaced go to the trash first.
    pub trash_replaced: bool,
    /// The Tab key goes to the next side instead of writing a tab.
    pub tab_moves: bool,
    pub recent: Vec<Vec<PathBuf>>,
    /// The paths used on each side, newest first.
    pub past_files: [Vec<PathBuf>; 3],
    pub past_folders: [Vec<PathBuf>; 2],
    pub place: Option<Place>,
    #[serde(skip)]
    pub keep: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            look: Look::System,
            dark: false,
            rules: Rules::default(),
            colors: Colors::default(),
            font_size: 13.0,
            tab_size: 4,
            wrap: false,
            show_spaces: false,
            sync_scroll: true,
            collapse_on_open: false,
            two: Layout::Side,
            three: Layout::Side,
            watch: true,
            keep_old: false,
            folders: FolderRules::default(),
            hide_same: false,
            hide_empty: false,
            show_size: true,
            show_date: true,
            expand_changed: true,
            expand_levels: 0,
            color_folders: true,
            trash_replaced: true,
            tab_moves: false,
            recent: vec![],
            past_files: Default::default(),
            past_folders: Default::default(),
            place: None,
            keep: true,
        }
    }
}

fn file() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dir = if cfg!(windows) {
        var("APPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config")))
    };
    dir.map(|d| d.join("sidewise").join("settings.json"))
}

impl Settings {
    pub fn load() -> Settings {
        let read = file().and_then(|f| std::fs::read_to_string(f).ok());
        read.map_or_else(Settings::default, |t| Settings::read(&t))
    }

    fn read(text: &str) -> Settings {
        let mut s: Settings = serde_json::from_str(text).unwrap_or_else(|_| Settings::parts(text));
        if std::mem::take(&mut s.dark) && s.look == Look::System {
            s.look = Look::Dark;
        }
        s.font_size = s.font_size.clamp(8.0, 32.0);
        s.tab_size = s.tab_size.clamp(1, 16);
        s.recent.retain(|r| !r.is_empty());
        s.recent.truncate(MOST_RECENT);
        s.keep = true;
        s
    }

    /// Takes over each value that can be understood on its own, so that a single
    /// broken one doesn't cost all the others.
    fn parts(text: &str) -> Settings {
        let mut good = serde_json::Map::new();
        if let Ok(serde_json::Value::Object(all)) = serde_json::from_str(text) {
            for (k, v) in all {
                let one = serde_json::Map::from_iter([(k.clone(), v.clone())]);
                if serde_json::from_value::<Settings>(one.into()).is_ok() {
                    good.insert(k, v);
                }
            }
        }
        serde_json::from_value(good.into()).unwrap_or_default()
    }

    pub fn save(&self) {
        if !self.keep || cfg!(test) {
            return;
        }
        if let (Some(f), Ok(t)) = (file(), serde_json::to_string_pretty(self)) {
            // Losing a preference is no reason to disturb the person.
            let _ = f.parent().map(std::fs::create_dir_all);
            let _ = crate::disk::write(&f, t.as_bytes(), false);
        }
    }

    /// Notes what is compared now, for the start page and the lists of paths.
    pub fn remember(&mut self, paths: &[Option<PathBuf>], folders: bool) {
        let past = if folders { &mut self.past_folders[..] } else { &mut self.past_files[..] };
        for (list, p) in past.iter_mut().zip(paths) {
            if let Some(p) = p {
                list.retain(|x| x != p);
                list.insert(0, p.clone());
                list.truncate(MOST_PATHS);
            }
        }
        if let Some(all) = paths.iter().cloned().collect::<Option<Vec<PathBuf>>>() {
            self.recent.retain(|r| *r != all);
            self.recent.insert(0, all);
            self.recent.truncate(MOST_RECENT);
        }
        self.save();
    }

    /// Keeps the place of the window without touching what another window saved.
    pub fn save_place(&self) {
        if self.keep && !cfg!(test) {
            Settings { place: self.place, ..Settings::load() }.save();
        }
    }
}

const MOST_RECENT: usize = 15;
/// Paths kept for each side.
const MOST_PATHS: usize = 25;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_and_broken_files_are_understood() {
        let old = Settings::read("{\"dark\":true,\"font_size\":99,\"folders\":{\"include\":\"*.cs\"}}");
        assert!(old.look == Look::Dark && old.sync_scroll && old.folders.big_bytes == 10_485_760 && old.folders.use_include);
        assert_eq!((old.font_size, old.folders.include.as_str()), (32.0, "*.cs"));
        assert!(Settings::read("not json") == Settings::default());
        let odd = Settings::read("{\"tab_size\":\"wide\",\"font_size\":15,\"wrap\":true}");
        assert_eq!((odd.tab_size, odd.font_size, odd.wrap), (4, 15.0, true));
        let mut s = Settings { look: Look::Light, ..Settings::default() };
        (0..30).for_each(|i| s.remember(&[Some(format!("/a/{i}").into())], false));
        s.remember(&[Some("/a/22".into())], false);
        assert_eq!((s.recent.len(), s.recent[0][0].clone()), (MOST_RECENT, PathBuf::from("/a/22")));
        assert_eq!((s.past_files[0].len(), s.past_files[0][0].clone()), (MOST_PATHS, PathBuf::from("/a/22")));
        // Half a comparison is nothing to come back to, but its path is.
        s.remember(&[Some("/b".into()), None], true);
        assert_eq!((s.recent.len(), s.past_folders[0].len(), s.past_folders[1].len()), (MOST_RECENT, 1, 0));
        assert!(Settings::read(&serde_json::to_string(&s).unwrap()) == s);
    }
}
