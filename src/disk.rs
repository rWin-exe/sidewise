//! Changes files. Everything this program writes, moves or removes goes through
//! here, and none of it can leave half a file behind.
use std::fs::{File, Metadata};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// The tests may only touch files in a folder of their own.
fn guard(_p: &Path) {
    #[cfg(test)]
    crate::testing::guard(_p);
}

/// A name next to `path` that nobody else uses.
fn near(path: &Path) -> PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    path.with_file_name(format!(".sidewise-{}-{}.tmp", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)))
}

/// Writes a file so that a crash or a full disk can't leave half of it behind.
pub fn write(path: &Path, bytes: &[u8], keep_old: bool) -> io::Result<()> {
    // A link stays a link: the file it points to is the one that changes.
    let path = &std::fs::canonicalize(path).unwrap_or(path.to_path_buf());
    guard(path);
    let old = std::fs::metadata(path).ok();
    if old.as_ref().is_some_and(|m| m.permissions().readonly()) {
        return Err(io::Error::new(ErrorKind::PermissionDenied, "the file is write-protected"));
    }
    if keep_old && old.is_some() {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        std::fs::copy(path, path.with_file_name(format!("{name}.bak")))?;
    }
    let near = near(path);
    let whole = (|| {
        let mut f = File::options().write(true).create_new(true).open(&near)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        f.metadata()
    })();
    let done = match (whole, &old) {
        (Ok(_), None) => std::fs::rename(&near, path),
        (Ok(new), Some(old)) if can_swap(path, old, &new) => match swap(&near, path, old) {
            // Windows can fail half way: the old file is gone, the new one isn't there yet.
            Err(_) if !path.exists() => std::fs::rename(&near, path),
            Err(_) => refill(path, bytes),
            ok => ok,
        },
        // It would lose its owner or something else: only its contents may change.
        (Ok(_), Some(_)) => refill(path, bytes),
        // The folder may forbid new files while the file itself is writable.
        (Err(e), Some(_)) if e.kind() == ErrorKind::PermissionDenied => refill(path, bytes),
        (Err(e), _) => Err(e),
    };
    if near.symlink_metadata().is_ok() {
        let _ = std::fs::remove_file(&near);
    }
    done
}

/// Changes what is in a file but not the file itself: the way out when it can't
/// be replaced as a whole. If that fails half way, the old contents come back.
fn refill(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let old = std::fs::read(path)?;
    std::fs::write(path, bytes).inspect_err(|_| {
        let _ = std::fs::write(path, &old);
    })
}

/// Whether a new file can take the place of an old one and nothing gets lost.
#[cfg(unix)]
fn can_swap(_path: &Path, old: &Metadata, new: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    #[cfg(target_os = "freebsd")]
    {
        use std::os::freebsd::fs::MetadataExt as _;
        if old.st_flags() != new.st_flags() || has_notes(_path) {
            return false;
        }
    }
    old.nlink() == 1 && (old.uid(), old.gid()) == (new.uid(), new.gid())
}

/// Whether a file has rights for single people, or something that other programs
/// noted about it. Here nobody passes that on to a new file, so the old one stays.
#[cfg(target_os = "freebsd")]
fn has_notes(file: &Path) -> bool {
    use std::ffi::{CString, c_char, c_int, c_void};
    use std::ptr::null_mut;
    unsafe extern "C" {
        fn acl_get_file(file: *const c_char, kind: c_int) -> *mut c_void;
        fn acl_is_trivial_np(rights: *mut c_void, answer: *mut c_int) -> c_int;
        fn acl_free(rights: *mut c_void) -> c_int;
        fn extattr_list_file(file: *const c_char, space: c_int, names: *mut c_void, size: usize) -> isize;
    }
    /// The notes of people. The system has a space of its own.
    const USER: c_int = 1;
    /// ZFS and UFS keep rights in different ways, and only know their own.
    const KINDS: [c_int; 2] = [4, 2];
    let Ok(file) = CString::new(file.as_os_str().as_encoded_bytes()) else { return false };
    // Safety: the name ends with a zero and lives until the end. Rights are only looked
    // at if there are some, and freed once.
    let beyond_the_usual = |kind| unsafe {
        let rights = acl_get_file(file.as_ptr(), kind);
        if rights.is_null() {
            return false;
        }
        let mut usual = 0;
        acl_is_trivial_np(rights, &mut usual);
        acl_free(rights);
        usual == 0
    };
    // Safety: without a place for the names, it only tells how long they are.
    let size = unsafe { extattr_list_file(file.as_ptr(), USER, null_mut(), 0) };
    size > 0 || KINDS.into_iter().any(beyond_the_usual)
}

/// Puts a finished file in the place of an old one.
#[cfg(unix)]
fn swap(new: &Path, old: &Path, was: &Metadata) -> io::Result<()> {
    std::fs::set_permissions(new, was.permissions())?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pass_on_notes(old, new)?;
    std::fs::rename(new, old)
}

/// Gives a file the notes of another one: the rights of single people and what
/// other programs keep there. It loses those that it got from its folder.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn pass_on_notes(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{XattrFlags, removexattr, setxattr};
    let (want, have) = (notes(from)?, notes(to)?);
    for (name, value) in want.iter().filter(|(name, value)| have.get(*name) != Some(value)) {
        setxattr(to, name.as_slice(), value, XattrFlags::empty())?;
    }
    for name in have.keys().filter(|name| !want.contains_key(*name)) {
        removexattr(to, name.as_slice())?;
    }
    Ok(())
}

/// What the system and other programs noted about a file besides its contents.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn notes(file: &Path) -> rustix::io::Result<std::collections::BTreeMap<Vec<u8>, Vec<u8>>> {
    use rustix::buffer::spare_capacity;
    use rustix::fs::{getxattr, getxattr_query, listxattr, listxattr_query};
    let size = match listxattr_query(file) {
        // Not every disk can keep them.
        Err(rustix::io::Errno::NOTSUP) => 0,
        size => size?,
    };
    let mut names = Vec::with_capacity(size);
    if size > 0 {
        listxattr(file, spare_capacity(&mut names))?;
    }
    let value = |name: &[u8]| {
        let mut value = Vec::with_capacity(getxattr_query(file, name)?.max(1));
        getxattr(file, name, spare_capacity(&mut value))?;
        Ok((name.to_vec(), value))
    };
    names.split(|b| *b == 0).filter(|n| !n.is_empty()).map(value).collect()
}

#[cfg(windows)]
fn can_swap(_: &Path, _: &Metadata, _: &Metadata) -> bool {
    true
}

/// Puts a finished file in the place of an old one, which passes on its rights,
/// its attributes and the date it was created. A plain rename would lose them.
#[cfg(windows)]
fn swap(new: &Path, old: &Path, _: &Metadata) -> io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ReplaceFileW(old: *const u16, new: *const u16, backup: *const u16, flags: u32, _: *const c_void, _: *const c_void) -> i32;
    }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<u16>>();
    let (old, new) = (wide(old), wide(new));
    // Safety: both names end with a zero and live until the call is over; all
    // other arguments may be left out.
    match unsafe { ReplaceFileW(old.as_ptr(), new.as_ptr(), null(), 0, null(), null()) } {
        0 => Err(io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// Copies a file with its date. The new one is complete before the old one goes.
pub fn copy(from: &Path, to: &Path, trash_replaced: bool) -> Result<(), String> {
    let fail = |e: io::Error| format!("Can't copy {}: {e}", from.display());
    // Opening a pipe would wait for somebody to write into it.
    if !std::fs::metadata(from).map_err(fail)?.is_file() {
        return Err(format!("Can't copy {}: it isn't an ordinary file.", from.display()));
    }
    let to = match to.symlink_metadata() {
        Ok(m) if m.is_symlink() => to.canonicalize().map_err(fail)?,
        _ => to.to_path_buf(),
    };
    guard(&to);
    if to.is_dir() {
        return Err(format!("There is a folder named {}.", to.display()));
    }
    std::fs::create_dir_all(to.parent().unwrap_or(Path::new("."))).map_err(fail)?;
    let near = near(&to);
    let done = (|| {
        std::fs::copy(from, &near).map_err(fail)?;
        // With the same date the two copies count as equal next time.
        if let Ok(t) = std::fs::metadata(from).and_then(|m| m.modified()) {
            // Only Windows insists on a file that may be written to.
            let _ = File::options().read(true).write(cfg!(windows)).open(&near).and_then(|h| h.set_modified(t));
        }
        if trash_replaced && to.exists() {
            trash(&to).map_err(|e| format!("{e} It was not replaced; the options tell whether replaced files go to the trash."))?;
        }
        std::fs::rename(&near, &to).map_err(fail)
    })();
    if done.is_err() {
        let _ = std::fs::remove_file(&near);
    }
    done
}

pub fn trash(p: &Path) -> Result<(), String> {
    guard(p);
    #[cfg(test)]
    return crate::testing::trash(p);
    #[cfg(not(test))]
    trash::delete(p).map_err(|e| format!("Can't move {} to the trash: {e}.", p.display()))
}

/// Creates one folder; `above` also creates the missing ones around it.
pub fn create_folder(p: &Path, above: bool) -> Result<(), String> {
    guard(p);
    if above { std::fs::create_dir_all(p) } else { std::fs::create_dir(p) }.map_err(|e| format!("Can't create {}: {e}", p.display()))
}

pub fn rename(old: &Path, new: &Path) -> Result<(), String> {
    guard(old);
    guard(new);
    std::fs::rename(old, new).map_err(|e| format!("Can't rename {}: {e}", old.display()))
}

/// Pages for the browser older than this are not needed any more.
const OLD_PAGE: Duration = Duration::from_secs(24 * 60 * 60);

/// Removes the pages of earlier days. They hold what was compared, and nobody
/// else takes them away.
pub fn remove_old_pages(dir: &Path) {
    let ours = |n: &str| {
        n.strip_prefix("sidewise-")
            .and_then(|n| n.strip_suffix(".html"))
            .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
    };
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = || e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|t| t > OLD_PAGE));
        if e.file_name().to_str().is_some_and(ours) && old() {
            guard(&e.path());
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Puts a page for the browser where only this person can read it.
pub fn page(html: &str) -> io::Result<PathBuf> {
    #[cfg(not(test))]
    let dir = std::env::temp_dir();
    #[cfg(test)]
    let dir = crate::testing::folder("pages");
    remove_old_pages(&dir);
    let mut how = File::options();
    how.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
    for n in 0.. {
        let file = dir.join(format!("sidewise-{}-{n}.html", std::process::id()));
        match how.open(&file) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
            Ok(mut f) => return f.write_all(html.as_bytes()).map(|_| file),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{folder, put, read};

    #[cfg(unix)]
    #[test]
    fn links_and_permissions_stay() {
        use std::os::unix::fs::PermissionsExt;
        let dir = folder("links");
        let (real, link) = (dir.join("real.sh"), dir.join("link.sh"));
        let allow = |mode| std::fs::set_permissions(&real, std::fs::Permissions::from_mode(mode)).unwrap();
        put(real.clone(), "a");
        allow(0o750);
        std::os::unix::fs::symlink(&real, &link).unwrap();
        write(&link, b"b", false).unwrap();
        assert!(link.symlink_metadata().unwrap().is_symlink());
        assert_eq!(read(&real), "b");
        assert_eq!(std::fs::metadata(&real).unwrap().permissions().mode() & 0o777, 0o750);
        allow(0o400);
        assert!(write(&real, b"c", false).is_err());
        // A copy keeps the date, even if nobody may write to it.
        std::fs::File::open(&real).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
        copy(&real, &dir.join("copy.sh"), true).unwrap();
        assert_eq!(std::fs::metadata(dir.join("copy.sh")).unwrap().modified().unwrap(), std::time::UNIX_EPOCH);
    }

    /// Rights for single people, and what other programs noted about a file: FreeBSD
    /// can't pass them on, so such a file isn't replaced but gets new contents.
    #[cfg(target_os = "freebsd")]
    #[test]
    fn notes_about_a_file_stay() {
        use std::os::unix::fs::MetadataExt;
        let f = folder("notes").join("file.txt");
        let ways: [&[&str]; 5] = [
            &["true"],
            &["chflags", "nodump"],
            &["setextattr", "user", "color", "red"],
            // UFS and ZFS write these in different ways.
            &["setfacl", "-m", "user:4321:rw"],
            &["setfacl", "-m", "user:4321:rw::allow"],
        ];
        for (n, way) in ways.iter().enumerate() {
            let _ = std::fs::remove_file(&f);
            put(f.clone(), "old");
            let done = std::process::Command::new(way[0]).args(&way[1..]).arg(&f).output().unwrap();
            if !done.status.success() {
                eprintln!("not possible on this disk: {way:?}, {}", String::from_utf8_lossy(&done.stderr));
                continue;
            }
            let number = f.metadata().unwrap().ino();
            write(&f, b"new", false).unwrap();
            assert_eq!(read(&f), "new");
            assert_eq!(f.metadata().unwrap().ino() == number, n > 0, "{way:?}");
        }
    }

    /// Rights for single people, and what other programs noted about a file.
    #[cfg(target_os = "linux")]
    #[test]
    fn notes_about_a_file_stay() {
        use rustix::fs::{XattrFlags, setxattr};
        let f = folder("notes").join("file.txt");
        put(f.clone(), "old");
        let entry = |tag: u8, may: u8, id: u32| [&[tag, 0, may, 0][..], &id.to_le_bytes()[..]].concat();
        let all = u32::MAX;
        // The owner and one other person may write, the group only reads.
        let list = [vec![2, 0, 0, 0], entry(1, 6, all), entry(2, 6, 4321), entry(4, 4, all), entry(16, 6, all), entry(32, 0, all)].concat();
        for (name, value) in [("user.color", &b"red"[..]), ("user.empty", b""), ("system.posix_acl_access", &list)] {
            if let Err(e) = setxattr(&f, name, value, XattrFlags::empty()) {
                return eprintln!("not possible on this disk: {name}, {e}");
            }
        }
        let before = notes(&f).unwrap();
        assert_eq!(before.len(), 3);
        write(&f, b"new", false).unwrap();
        assert_eq!((read(&f).as_str(), notes(&f).unwrap()), ("new", before));
        // What the folder hands on to new files doesn't change the rights of an old one.
        let shared =
            [vec![2, 0, 0, 0], entry(1, 7, all), entry(2, 7, 999), entry(4, 5, all), entry(16, 7, all), entry(32, 5, all)].concat();
        setxattr(f.parent().unwrap(), "system.posix_acl_default", &shared, XattrFlags::empty()).unwrap();
        for name in ["user.color", "system.posix_acl_access"] {
            rustix::fs::removexattr(&f, name).unwrap();
        }
        write(&f, b"newer", false).unwrap();
        assert_eq!((read(&f).as_str(), notes(&f).unwrap().len()), ("newer", 1));
    }

    #[test]
    fn a_failed_copy_keeps_the_old_file() {
        let dir = folder("failed");
        put(dir.join("old.txt"), "old");
        assert!(copy(&dir.join("missing.txt"), &dir.join("old.txt"), true).is_err());
        assert_eq!(read(dir.join("old.txt")), "old");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn pages_never_replace_each_other() {
        let (a, b) = (page("one").unwrap(), page("two").unwrap());
        assert_eq!((read(a), read(b)), ("one".into(), "two".into()));
    }

    #[test]
    fn old_pages_go_away() {
        let dir = folder("old pages");
        let names = ["sidewise-12-0.html", "sidewise-12-1.html", "sidewise-notes.html", "other.html"];
        for (n, name) in names.iter().enumerate() {
            put(dir.join(name), "x");
            let age = if n == 1 { Duration::ZERO } else { OLD_PAGE * 2 };
            File::options().write(true).open(dir.join(name)).unwrap().set_modified(std::time::SystemTime::now() - age).unwrap();
        }
        remove_old_pages(&dir);
        assert_eq!(names.map(|n| dir.join(n).exists()), [false, true, true, true]);
    }

    #[test]
    fn saving_replaces_the_whole_file() {
        let f = folder("whole").join("a file.txt");
        put(f.clone(), "old");
        write(&f, b"new", true).unwrap();
        assert_eq!((read(&f).as_str(), read(f.with_file_name("a file.txt.bak")).as_str()), ("new", "old"));
        assert_eq!(std::fs::read_dir(f.parent().unwrap()).unwrap().count(), 2);
    }

    #[test]
    #[should_panic(expected = "a test wanted to change")]
    fn tests_stay_in_their_folder() {
        let _ = create_folder(&folder("in").join("../../../elsewhere"), false);
    }
}
