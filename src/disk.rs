//! Changes files. Everything this program writes, moves or removes goes through
//! here, and none of it can leave half a file behind.
use std::fs::{File, Metadata};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// The tests may only touch files in a folder of their own.
fn guard(_p: &Path) {
    #[cfg(test)]
    assert!(_p.starts_with(tests::HOME) && !_p.components().any(|c| c.as_os_str() == ".."), "a test wanted to change {}", _p.display());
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
        (Ok(new), Some(old)) if can_swap(old, &new) => std::fs::set_permissions(&near, old.permissions()).and_then(|_| std::fs::rename(&near, path)),
        // Another owner or a shared file: only its contents may change.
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

/// Changes what is in a file but not the file itself. If that fails half way,
/// the old contents come back.
fn refill(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let old = std::fs::read(path)?;
    std::fs::write(path, bytes).inspect_err(|_| {
        let _ = std::fs::write(path, &old);
    })
}

#[cfg(unix)]
fn can_swap(old: &Metadata, new: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    old.nlink() == 1 && (old.uid(), old.gid()) == (new.uid(), new.gid())
}

#[cfg(not(unix))]
fn can_swap(_: &Metadata, _: &Metadata) -> bool {
    false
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
    return tests::trash(p);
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

/// Puts a page for the browser where only this person can read it.
pub fn page(html: &str) -> io::Result<PathBuf> {
    #[cfg(not(test))]
    let dir = std::env::temp_dir();
    #[cfg(test)]
    let dir = tests::folder("pages");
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
pub mod tests {
    use super::*;

    /// Everything the tests create lies below this folder.
    pub const HOME: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/target/test-files");

    /// A new folder for a test.
    pub fn folder(name: &str) -> PathBuf {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let dir = Path::new(HOME).join(format!("{name}-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub fn put(p: PathBuf, t: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, t).unwrap();
    }

    pub fn read(p: impl AsRef<Path>) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    /// The tests have a trash of their own.
    pub fn trash(p: &Path) -> Result<(), String> {
        std::fs::rename(p, folder("trash").join(p.file_name().unwrap())).map_err(|e| e.to_string())
    }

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
    #[should_panic(expected = "a test wanted to change")]
    fn tests_stay_in_their_folder() {
        let _ = create_folder(&Path::new(HOME).join("../../elsewhere"), false);
    }
}
