//! Paths as people write, paste and read them.
use std::path::{Path, PathBuf};

/// The path somebody typed into a field: relative to nothing but the current
/// folder, with `~` for the home folder, and without quotes around it.
pub fn typed(text: &str) -> PathBuf {
    let text = text.trim();
    let bare = ['"', '\''].iter().find_map(|q| text.strip_prefix(*q)?.strip_suffix(*q)).unwrap_or(text);
    let home = std::env::home_dir().filter(|_| !cfg!(windows));
    let path = match (bare.strip_prefix('~'), home) {
        (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => home.join(rest.trim_start_matches('/')),
        _ => PathBuf::from(bare),
    };
    std::path::absolute(&path).unwrap_or(path)
}

/// The path in an address such as `file:///home/me/a%20b.txt`. File managers use them.
pub fn of_address(text: &str) -> Option<PathBuf> {
    let (mut out, mut b) = (Vec::new(), text.strip_prefix("file://")?.bytes());
    while let Some(c) = b.next() {
        let hex = |b: Option<u8>| (b? as char).to_digit(16);
        out.push(if c == b'%' { (hex(b.next())? * 16 + hex(b.next())?) as u8 } else { c });
    }
    let path = String::from_utf8(out).ok()?;
    // On Windows a slash stands before the drive: "/C:/a.txt".
    let drive = path.as_bytes().get(2) == Some(&b':');
    Some(path.strip_prefix('/').filter(|_| drive).unwrap_or(&path).into())
}

/// Files and folders copied in a file manager arrive as text, one per line.
pub fn pasted(text: &str) -> Option<Vec<PathBuf>> {
    let path = |l: &str| if l.starts_with("file://") { of_address(l) } else { Some(PathBuf::from(l)) };
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).take(4).collect();
    let all: Vec<PathBuf> = lines.into_iter().map(path).collect::<Option<_>>()?;
    (matches!(all.len(), 1..=3) && all.iter().all(|p| p.is_absolute() && p.exists())).then_some(all)
}

/// The names of what was compared, as "a.txt – b.txt".
pub fn names(paths: &[PathBuf]) -> String {
    let mut all: Vec<String> = paths.iter().map(|p| name(p)).collect();
    all.dedup();
    all.join(" – ")
}

/// Whole paths, one after the other.
pub fn places(paths: &[PathBuf], between: &str) -> String {
    paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(between)
}

/// The last part of a path, or all of it if there is no such part.
pub fn name(p: &Path) -> String {
    p.file_name().map_or(p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_paths() {
        let here = std::env::current_dir().unwrap();
        assert_eq!((typed(" a/b.txt "), typed("\"a b\"")), (here.join("a/b.txt"), here.join("a b")));
        assert_eq!(typed("~x"), here.join("~x"));
        if let Some(home) = std::env::home_dir().filter(|_| cfg!(unix)) {
            assert_eq!((typed("~"), typed("~/a/b")), (home.join(""), home.join("a/b")));
        }
    }
}
