//! What the person can change, and where it is kept.
use crate::text::diff::{Kind, Rules};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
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
    /// How the window was when the program ended last.
    pub place: Option<Place>,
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
    fn read(text: &str) -> Settings {
        let mut s: Settings = serde_json::from_str(text).unwrap_or_else(|_| Settings::parts(text));
        if std::mem::take(&mut s.dark) && s.look == Look::System {
            s.look = Look::Dark;
        }
        s.font_size = s.font_size.clamp(8.0, 32.0);
        s.tab_size = s.tab_size.clamp(1, 16);
        s.recent.retain(|r| !r.is_empty());
        s.recent.truncate(MOST_RECENT);
        s
    }

    /// Takes over each value that can be understood on its own, so that a single
    /// broken one doesn't cost all the others.
    fn parts(text: &str) -> Settings {
        let mut good = Map::new();
        if let Ok(Value::Object(all)) = serde_json::from_str(text) {
            for (k, v) in all {
                let one = Map::from_iter([(k.clone(), v.clone())]);
                if serde_json::from_value::<Settings>(one.into()).is_ok() {
                    good.insert(k, v);
                }
            }
        }
        serde_json::from_value(good.into()).unwrap_or_default()
    }

    /// Notes what is compared now, for the start page and the lists of paths.
    pub fn remember(&mut self, paths: &[Option<PathBuf>], folders: bool) {
        // A name that is no proper text can't be written into the settings.
        if paths.iter().flatten().any(|p| p.to_str().is_none()) {
            return;
        }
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
    }

    /// Each setting under its name.
    fn fields(&self) -> Map<String, Value> {
        match serde_json::to_value(self) {
            Ok(Value::Object(all)) => all,
            _ => Map::new(),
        }
    }
}

/// The settings on disk. Several windows share them, and Git opens one for every
/// file. So each window writes only what was changed in it, and everything else
/// stays as the others saved it.
pub struct Kept {
    /// None if nothing shall be kept.
    file: Option<PathBuf>,
    /// The settings as this window read or wrote them last.
    seen: Settings,
}

impl Kept {
    /// The settings of this person. Without `write` they are only read.
    pub fn open(write: bool) -> Kept {
        let mut kept = Kept::at(file());
        kept.file.take_if(|_| !write);
        kept
    }

    pub fn at(file: Option<PathBuf>) -> Kept {
        let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok());
        Kept { file, seen: text.map_or_else(Settings::default, |t| Settings::read(&t)) }
    }

    pub fn settings(&self) -> Settings {
        self.seen.clone()
    }

    /// Writes what was changed since the last time, if anything was.
    pub fn save(&mut self, st: &Settings) {
        if *st == self.seen {
            return;
        }
        let (was, now) = (self.seen.fields(), st.fields());
        self.write(now.into_iter().filter(|(k, v)| was.get(k) != Some(v)).collect());
        self.seen = st.clone();
    }

    /// Notes how the window was in the end.
    pub fn save_place(&mut self, place: Place) {
        self.write(Settings { place: Some(place), ..Settings::default() }.fields().into_iter().filter(|(k, _)| k == "place").collect());
    }

    fn write(&self, changed: Map<String, Value>) {
        let Some(file) = &self.file else { return };
        let mut all = match std::fs::read_to_string(file).map(|t| serde_json::from_str(&t)) {
            Ok(Ok(Value::Object(all))) => all,
            _ => self.seen.fields(),
        };
        all.extend(changed);
        // It is part of "look" now, and would win over it the next time.
        all.remove("dark");
        // Losing a preference is no reason to disturb the person.
        if let Ok(text) = serde_json::to_string_pretty(&all) {
            let _ = file.parent().map(std::fs::create_dir_all);
            let _ = crate::disk::write(file, text.as_bytes(), false);
        }
    }

    /// Takes over the lists of paths as other windows left them, before
    /// something is added to them or taken away.
    pub fn refresh_lists(&mut self, st: &mut Settings) {
        let Some(text) = self.file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()) else { return };
        let disk = Settings::read(&text);
        for s in [st, &mut self.seen] {
            (s.recent, s.past_files, s.past_folders) = (disk.recent.clone(), disk.past_files.clone(), disk.past_folders.clone());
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

    #[test]
    fn windows_leave_each_others_settings_alone() {
        let file = crate::disk::tests::folder("settings").join("deeper/settings.json");
        let open = || {
            let kept = Kept::at(Some(file.clone()));
            let st = kept.settings();
            (kept, st)
        };
        let ((mut one, mut a), (mut two, mut b)) = (open(), open());
        a.wrap = true;
        one.save(&a);
        // The second window still has the old value, but nobody changed it there.
        b.show_spaces = true;
        two.save(&b);
        two.save_place(Place { size: [800.0, 600.0], full: true });
        let (_, st) = open();
        assert!(st.wrap && st.show_spaces && st.place.unwrap().full && st.sync_scroll);
        // Both windows add to the same list.
        let add = |kept: &mut Kept, st: &mut Settings, name: &str| {
            kept.refresh_lists(st);
            st.remember(&[Some(name.into()), Some("/x".into())], false);
            kept.save(st);
        };
        add(&mut one, &mut a, "/a");
        add(&mut two, &mut b, "/b");
        add(&mut one, &mut a, "/c");
        let (_, st) = open();
        assert_eq!(st.recent.iter().map(|r| r[0].to_str().unwrap()).collect::<Vec<_>>(), ["/c", "/b", "/a"]);
        assert!(st.wrap && st.show_spaces);
        // What this version doesn't know is none of its business, and an old name is.
        std::fs::write(&file, "{\"dark\":true,\"from_the_future\":[1]}").unwrap();
        a.look = Look::System;
        a.tab_size = 7;
        one.save(&a);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("from_the_future") && !text.contains("dark") && open().1.tab_size == 7);
        // Nothing is written where nothing shall be kept.
        assert!(Kept::at(None).file.is_none());
    }

    /// One strange name must not keep all settings from being saved.
    #[cfg(unix)]
    #[test]
    fn names_that_are_no_text_are_not_remembered() {
        use std::os::unix::ffi::OsStrExt;
        let mut s = Settings::default();
        s.remember(&[Some(std::ffi::OsStr::from_bytes(b"/gr\xfcn").into()), Some("/b".into())], false);
        assert!(s.recent.is_empty() && serde_json::to_string(&s).is_ok());
    }
}
