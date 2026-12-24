//! Copies, mirrors and removes files. Everything is planned first, so that the
//! person sees what will happen, and nothing is ever deleted for good.
use super::scan::{Progress, Sort, State, Tree};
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
    /// Links that lead to a folder or nowhere, pipes and the like. There is no
    /// content in them that could be copied.
    pub odd: usize,
    /// What couldn't be read. What it holds is unknown, so it isn't touched.
    pub unread: usize,
}

/// What came out of an action.
#[derive(Debug, PartialEq)]
pub struct Done {
    pub say: String,
    /// What went wrong, one line for each item.
    pub failed: Vec<String>,
}

/// After so many failures in a row nothing else will work either: the disk is
/// full, or it isn't there any more.
const HOPELESS: usize = 20;

/// Does something with each item. One that fails doesn't stop the others.
/// Returns for how many it worked.
fn each<T>(all: &[T], prog: &Progress, failed: &mut Vec<String>, act: impl Fn(&T) -> Result<(), String>) -> usize {
    let (mut done, mut in_a_row) = (0, 0);
    for x in all.iter().take_while(|_| !prog.stopped()) {
        match act(x) {
            Ok(()) => (done, in_a_row) = (done + 1, 0),
            Err(e) => {
                failed.push(e);
                in_a_row += 1;
            }
        }
        prog.done.fetch_add(1, Ordering::Relaxed);
        if in_a_row >= HOPELESS {
            failed.push("Nothing worked any more, so the rest was left alone.".into());
            prog.stop.store(true, Ordering::Relaxed);
        }
    }
    done
}

/// Moves items to the trash.
pub fn throw_away(paths: &[PathBuf], prog: &Progress) -> Done {
    prog.total.store(paths.len(), Ordering::Relaxed);
    let mut failed = vec![];
    let n = each(paths, prog, &mut failed, |p| disk::trash(p));
    Done { say: format!("{} moved to the trash.", count(n, "item")), failed }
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
                if it.state == State::Unknown {
                    p.unread += 1;
                } else if mirror {
                    let all = t.below(i);
                    p.gone_folders += all.iter().filter(|k| t.items[**k].dir).count();
                    p.gone_files += all.iter().filter(|k| !t.items[**k].dir).count();
                    p.gone.push(place());
                }
                continue;
            };
            let there = it.side[to].is_some();
            if m.sort == Sort::Unread {
                p.unread += 1;
            } else if it.dir {
                if !there {
                    p.folders.push(place());
                }
                todo.extend(it.kids.iter().rev());
            } else if m.sort != Sort::Plain {
                p.odd += 1;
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
            let (Some(from), Some(m)) = (t.path(roots, side, i), &it.side[side]) else { continue };
            let rel = it.rel.strip_prefix(&base).unwrap_or(&it.rel);
            let mut to = match keep {
                Keep::Flat => target.join(it.rel.file_name().unwrap_or_default()),
                Keep::Relative => target.join(rel),
                Keep::Full => target.join(&it.rel),
            };
            if m.sort == Sort::Unread || it.dir && it.note.is_some() {
                p.unread += 1;
            }
            if it.dir {
                if keep != Keep::Flat && !to.is_dir() {
                    p.folders.push(to);
                }
                todo.extend(it.kids.iter().rev());
            } else if matches!(m.sort, Sort::FolderLink | Sort::DeadLink | Sort::Special) {
                p.odd += 1;
            } else if m.sort == Sort::Plain {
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

    /// Does all of it, as far as it works.
    pub fn carry_out(&self, trash_replaced: bool, prog: &Progress) -> Done {
        prog.total.store(self.gone.len() + self.folders.len() + self.files.len(), Ordering::Relaxed);
        let mut failed = vec![];
        // First what has to go: a file and a folder may share a name.
        let gone = each(&self.gone, prog, &mut failed, |p| disk::trash(p));
        let made = each(&self.folders, prog, &mut failed, |d| disk::create_folder(d, true));
        let copied = each(&self.files, prog, &mut failed, |f| disk::copy(&f.from, &f.to, trash_replaced));
        let stop = if prog.stopped() { "Stopped. " } else { "" };
        let mut say = match copied {
            0 if made > 0 => count(made, "folder") + " created",
            n => count(n, "file") + " copied",
        };
        if gone > 0 {
            say += &format!(", {} moved to the trash", count(gone, "item"));
        }
        Done { say: format!("{stop}{say}."), failed }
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

fn check_name(name: &str) -> Result<(), String> {
    if good_name(name) { Ok(()) } else { Err(format!("“{name}” can't be used as a name.")) }
}

/// Creates a folder of the same name in each of these places, or in none of them
/// if the name is taken somewhere.
pub fn new_folders(places: &[PathBuf], name: &str) -> Result<(), String> {
    check_name(name)?;
    let all: Vec<PathBuf> = places.iter().map(|p| p.join(name)).collect();
    if all.iter().any(|p| p.symlink_metadata().is_ok()) {
        return Err(format!("“{name}” already exists."));
    }
    all.iter().try_for_each(|p| disk::create_folder(p, false))
}

/// Gives items another name, or none of them if one name is taken.
pub fn rename(paths: &[PathBuf], name: &str) -> Result<(), String> {
    check_name(name)?;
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
    use crate::settings::FolderRules;
    use crate::testing::{folder, native, put};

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
        assert_eq!(p.carry_out(true, &Progress::default()), Done { say: "2 files copied.".into(), failed: vec![] });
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
        assert_eq!(p.carry_out(false, &Progress::default()).say, "2 files copied, 1 item moved to the trash.");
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
        assert!(go(false).failed.len() == 1 && roots[1].join("x/y.txt").exists());
        assert!(go(true).failed.is_empty());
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

    /// Some folders tell the names in them but nothing else.
    #[cfg(unix)]
    #[test]
    fn a_mirror_removes_nothing_it_is_unsure_about() {
        use std::os::unix::fs::PermissionsExt;
        let roots = both();
        for r in &roots {
            put(r.join("dir/a.txt"), "a");
            put(r.join("dir/deep/b.txt"), "b");
        }
        let allow = |mode| std::fs::set_permissions(roots[0].join("dir"), std::fs::Permissions::from_mode(mode)).unwrap();
        allow(0o644);
        // Whoever may read everything can't test this.
        if std::fs::metadata(roots[0].join("dir/a.txt")).is_err() {
            let t = scan(&roots, &FolderRules::default());
            for n in ["dir", "dir/a.txt", "dir/deep", "dir/deep/b.txt"] {
                assert_eq!(state(&t, n), State::Unknown, "{n}");
            }
            let p = Plan::across(&t, &roots, &[0], 0, true);
            assert!(p.unread > 0 && !p.gone.iter().any(|g| g.starts_with(roots[1].join("dir"))), "{:?}", p.gone);
        }
        allow(0o755);
    }

    #[test]
    fn a_failure_doesnt_stop_the_rest() {
        let roots = both();
        let t = scan(&roots, &FolderRules::default());
        let mut p = Plan::across(&t, &roots, &[0], 0, false);
        let lost = |n: usize| Copy { from: roots[0].join("lost"), to: roots[1].join(format!("lost {n}")), replaces: false };
        p.files.insert(0, lost(0));
        let done = p.carry_out(true, &Progress::default());
        assert_eq!((done.say.as_str(), done.failed.len()), ("2 files copied.", 1));
        // But there is an end to it when nothing works.
        let p = Plan { files: (0..500).map(lost).collect(), ..Plan::default() };
        assert_eq!(p.carry_out(true, &Progress::default()).failed.len(), HOPELESS + 1);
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
        assert_eq!(names(&chosen, Keep::Relative), ["new/deep/a.txt", "sub/x/a.txt", "sub/edit.txt"].map(native));
        let one = [at(&t, "sub/x")];
        assert_eq!((names(&one, Keep::Relative), names(&one, Keep::Full)), (vec![native("x/a.txt")], vec![native("sub/x/a.txt")]));
        assert!(Plan::into(&t, &roots, &one, 0, &target, Keep::Relative).carry_out(true, &Progress::default()).failed.is_empty());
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
        // Both or none.
        let sides = [folder("names"), folder("names")];
        new_folders(&sides[1..], "new").unwrap();
        assert!(new_folders(&sides, "new").is_err() && !sides[0].join("new").exists());
        assert!(new_folders(&sides, "a/b").is_err() && new_folders(&sides, "other").is_ok() && sides[1].join("other").is_dir());
        // On Linux and FreeBSD these are two files, and none of them may get lost.
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            put(dir.join("a.txt"), "small");
            assert!(rename(&[dir.join("a.txt")], "A.txt").is_err());
            assert_eq!(std::fs::read_to_string(dir.join("A.txt")).unwrap(), "a");
        }
    }
}
