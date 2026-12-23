//! Copies, mirrors and removes files. Everything is planned first, so that the
//! person sees what will happen, and nothing is ever deleted for good.
use super::scan::{Progress, State, Tree};
use crate::disk;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

pub struct Copy {
    pub from: PathBuf,
    pub to: PathBuf,
    pub replaces: bool,
}

/// What an action would do.
#[derive(Default)]
pub struct Plan {
    pub folders: Vec<PathBuf>,
    pub files: Vec<Copy>,
    /// Goes to the trash; what is inside a folder is not listed again.
    pub gone: Vec<PathBuf>,
    pub gone_files: usize,
    pub gone_folders: usize,
    /// Links to folders, which are not copied.
    pub links: usize,
    /// Folders that couldn't be read. What they hold is unknown, so nothing in
    /// them is touched.
    pub unread: usize,
}

/// Which folders are created around copied files.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Keep {
    /// None: all files land next to each other.
    Flat,
    /// Those below the folder that all chosen items share.
    Relative,
    /// All of them, from the compared folder on.
    Full,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.folders.is_empty() && self.files.is_empty() && self.gone.is_empty()
    }

    /// Copies what differs to the same place on the other side. A mirror also
    /// removes what only the other side has.
    pub fn across(t: &Tree, roots: &[PathBuf; 2], chosen: &[usize], from: usize, mirror: bool) -> Plan {
        let to = 1 - from;
        let mut p = Plan::default();
        let mut todo: Vec<usize> = chosen.iter().rev().copied().collect();
        while let Some(i) = todo.pop() {
            let it = &t.items[i];
            if it.state == State::Same {
                continue;
            }
            if it.dir && it.note.is_some() {
                p.unread += 1;
                continue;
            }
            let place = || t.place(&roots[to], to, i);
            let Some(m) = &it.side[from] else {
                if mirror {
                    let all = t.below(i);
                    p.gone_folders += all.iter().filter(|k| t.items[**k].dir).count();
                    p.gone_files += all.iter().filter(|k| !t.items[**k].dir).count();
                    p.gone.push(place());
                }
                continue;
            };
            let there = it.side[to].is_some();
            if it.dir {
                if !there {
                    p.folders.push(place());
                }
                todo.extend(it.kids.iter().rev());
            } else if m.link {
                p.links += 1;
            } else {
                p.files.push(Copy { from: t.place(&roots[from], from, i), to: place(), replaces: there });
            }
        }
        p
    }

    /// Copies the chosen items of one side into any folder.
    pub fn into(t: &Tree, roots: &[PathBuf; 2], chosen: &[usize], side: usize, target: &Path, keep: Keep) -> Plan {
        let mut p = Plan::default();
        // The deepest folder that holds all chosen items.
        let mut base = chosen.first().map_or(PathBuf::new(), |i| t.items[t.items[*i].parent].rel.clone());
        while !chosen.iter().all(|i| t.items[*i].rel.starts_with(&base)) {
            base.pop();
        }
        let mut used = HashSet::new();
        let mut todo: Vec<usize> = chosen.iter().rev().copied().collect();
        while let Some(i) = todo.pop() {
            let it = &t.items[i];
            let Some(from) = t.path(roots, side, i) else { continue };
            let rel = it.rel.strip_prefix(&base).unwrap_or(&it.rel);
            let mut to = match keep {
                Keep::Flat => target.join(it.rel.file_name().unwrap_or_default()),
                Keep::Relative => target.join(rel),
                Keep::Full => target.join(&it.rel),
            };
            if it.dir {
                if keep != Keep::Flat && !to.is_dir() {
                    p.folders.push(to);
                }
                todo.extend(it.kids.iter().rev());
            } else if it.side[side].as_ref().is_some_and(|m| m.link) {
                p.links += 1;
            } else {
                // Files of the same name from different folders all survive.
                let mut n = 2;
                while !used.insert(to.clone()) {
                    to = numbered(&target.join(it.rel.file_name().unwrap_or_default()), n);
                    n += 1;
                }
                p.files.push(Copy { from, replaces: to.exists(), to });
            }
        }
        p
    }

    /// Does all of it; returns what happened in a few words.
    pub fn carry_out(&self, trash_replaced: bool, prog: &Progress) -> Result<String, String> {
        prog.total.store(self.files.len() + self.gone.len(), Ordering::Relaxed);
        let (mut copied, mut gone) = (0, 0);
        // First what has to go: a file and a folder may share a name.
        for p in self.gone.iter().take_while(|_| !prog.stopped()) {
            disk::trash(p)?;
            gone += 1;
            prog.done.fetch_add(1, Ordering::Relaxed);
        }
        for d in self.folders.iter().take_while(|_| !prog.stopped()) {
            disk::create_folder(d, true)?;
        }
        for f in self.files.iter().take_while(|_| !prog.stopped()) {
            disk::copy(&f.from, &f.to, trash_replaced).map_err(|e| format!("Stopped after {}. {e}", count(copied, "file")))?;
            copied += 1;
            prog.done.fetch_add(1, Ordering::Relaxed);
        }
        let stop = if prog.stopped() { "Stopped. " } else { "" };
        let mut say = match copied {
            0 if !self.folders.is_empty() => count(self.folders.len(), "folder") + " created",
            n => count(n, "file") + " copied",
        };
        if gone > 0 {
            say += &format!(", {} moved to the trash", count(gone, "item"));
        }
        Ok(format!("{stop}{say}."))
    }
}

pub fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn numbered(p: &Path, n: usize) -> PathBuf {
    let stem = p.file_stem().unwrap_or_default().to_string_lossy();
    let end = p.extension().map_or(String::new(), |e| format!(".{}", e.to_string_lossy()));
    p.with_file_name(format!("{stem} ({n}){end}"))
}

/// Only names that stay inside the folder they are typed in.
pub fn good_name(n: &str) -> bool {
    let bad = |c: char| c == '/' || c == '\0' || (cfg!(windows) && "\\:*?\"<>|".contains(c));
    !n.trim().is_empty() && n != "." && n != ".." && !n.contains(bad)
}

/// Gives items another name, or none of them if one name is taken.
pub fn rename(paths: &[PathBuf], name: &str) -> Result<(), String> {
    if !good_name(name) {
        return Err(format!("“{name}” can't be used as a name."));
    }
    let paths: Vec<&PathBuf> = paths.iter().filter(|p| p.file_name() != Some(name.as_ref())).collect();
    for old in &paths {
        // Where the case of letters doesn't matter, "a" may become "A": there is
        // something of that name, but it is the item itself.
        let alike = old.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase() == name.to_lowercase());
        let another = || old.parent().and_then(|d| d.read_dir().ok()).is_none_or(|d| d.flatten().any(|e| e.file_name() == name));
        if old.with_file_name(name).symlink_metadata().is_ok() && (!alike || another()) {
            return Err(format!("“{name}” already exists."));
        }
    }
    paths.into_iter().try_for_each(|old| disk::rename(old, &old.with_file_name(name)))
}

#[cfg(test)]
mod tests {
    use super::super::scan::tests::{both, scan, state};
    use super::*;
    use crate::disk::tests::{folder, put};
    use crate::settings::FolderRules;

    fn at(t: &Tree, n: &str) -> usize {
        t.items.iter().position(|i| i.rel == Path::new(n)).unwrap()
    }

    #[test]
    fn copying_across() {
        let roots = both();
        let rules = FolderRules::default();
        let t = scan(&roots, &rules);
        let p = Plan::across(&t, &roots, &[0], 0, false);
        let replaced = p.files.iter().filter(|f| f.replaces).count();
        assert_eq!((p.files.len(), p.folders.len(), replaced, p.gone.len()), (2, 2, 1, 0));
        assert_eq!(p.carry_out(true, &Progress::default()).unwrap(), "2 files copied.");
        let t = scan(&roots, &rules);
        assert_eq!((state(&t, "new"), state(&t, "sub"), state(&t, "gone.txt")), (State::Same, State::Same, State::OnlyRight));
        assert_eq!(std::fs::read_to_string(roots[1].join("sub/edit.txt")).unwrap(), "Hello World");
        // Nothing temporary may stay behind.
        let left = std::fs::read_dir(roots[1].join("sub")).unwrap().count();
        assert_eq!(left, 1);
    }

    #[test]
    fn a_mirror_makes_both_sides_equal() {
        let roots = both();
        let rules = FolderRules::default();
        let t = scan(&roots, &rules);
        let p = Plan::across(&t, &roots, &[0], 1, true);
        assert_eq!((p.files.len(), p.gone.len(), p.gone_files, p.gone_folders), (2, 1, 1, 2));
        assert_eq!(p.carry_out(false, &Progress::default()).unwrap(), "2 files copied, 1 item moved to the trash.");
        let t = scan(&roots, &rules);
        assert!(t.items.iter().all(|i| i.state == State::Same) && !roots[0].join("new").exists());
        // Files the filters hide are not touched.
        assert!(!roots[0].join(".hidden").exists());
    }

    #[test]
    fn a_file_can_take_the_place_of_a_folder() {
        let root = folder("clash");
        let roots = [root.join("l"), root.join("r")];
        put(roots[0].join("x"), "file");
        put(roots[1].join("x/y.txt"), "in a folder");
        let rules = FolderRules::default();
        let go = |mirror: bool| Plan::across(&scan(&roots, &rules), &roots, &[0], 0, mirror).carry_out(true, &Progress::default());
        assert!(go(false).is_err() && roots[1].join("x/y.txt").exists());
        go(true).unwrap();
        assert_eq!(std::fs::read_to_string(roots[1].join("x")).unwrap(), "file");
    }

    #[cfg(unix)]
    #[test]
    fn a_mirror_leaves_unreadable_folders_alone() {
        use std::os::unix::fs::PermissionsExt;
        let roots = both();
        put(roots[0].join("secret/a.txt"), "a");
        put(roots[1].join("secret/b.txt"), "b");
        let allow = |mode| std::fs::set_permissions(roots[0].join("secret"), std::fs::Permissions::from_mode(mode)).unwrap();
        allow(0o000);
        // Whoever may read everything can't test this.
        if std::fs::read_dir(roots[0].join("secret")).is_err() {
            let t = scan(&roots, &FolderRules::default());
            let p = Plan::across(&t, &roots, &[0], 0, true);
            assert!(p.unread == 1 && p.gone.len() == 1 && p.gone[0].ends_with("gone.txt"));
        }
        allow(0o755);
    }

    #[test]
    fn copying_into_a_folder() {
        let roots = both();
        put(roots[0].join("sub/x/a.txt"), "other a");
        let t = scan(&roots, &FolderRules::default());
        let target = folder("target");
        let names = |chosen: &[usize], keep: Keep| -> Vec<String> {
            let p = Plan::into(&t, &roots, chosen, 0, &target, keep);
            p.files.iter().map(|f| f.to.strip_prefix(&target).unwrap().display().to_string()).collect()
        };
        let chosen = [at(&t, "new"), at(&t, "sub")];
        assert_eq!(names(&chosen, Keep::Flat), ["a.txt", "a (2).txt", "edit.txt"]);
        assert_eq!(names(&chosen, Keep::Relative), ["new/deep/a.txt", "sub/x/a.txt", "sub/edit.txt"]);
        let one = [at(&t, "sub/x")];
        assert_eq!((names(&one, Keep::Relative), names(&one, Keep::Full)), (vec!["x/a.txt".to_string()], vec!["sub/x/a.txt".to_string()]));
        Plan::into(&t, &roots, &one, 0, &target, Keep::Relative).carry_out(true, &Progress::default()).unwrap();
        assert_eq!(std::fs::read_to_string(target.join("x/a.txt")).unwrap(), "other a");
    }

    #[test]
    fn names() {
        assert!(!good_name("../x") && !good_name(" ") && !good_name("..") && good_name("new folder"));
        let dir = folder("names");
        put(dir.join("a.txt"), "a");
        put(dir.join("b.txt"), "b");
        assert!(rename(&[dir.join("a.txt")], "b.txt").is_err());
        rename(&[dir.join("a.txt")], "a.txt").unwrap();
        rename(&[dir.join("a.txt")], "A.txt").unwrap();
        assert!(dir.join("A.txt").exists());
        // On Linux these are two files, and none of them may get lost.
        #[cfg(target_os = "linux")]
        {
            put(dir.join("a.txt"), "small");
            assert!(rename(&[dir.join("a.txt")], "A.txt").is_err());
            assert_eq!(std::fs::read_to_string(dir.join("A.txt")).unwrap(), "a");
        }
    }
}
