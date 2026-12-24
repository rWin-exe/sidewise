//! What the program can be told when it is started.
use std::ffi::OsString;
use std::path::PathBuf;

pub const HELP: &str = "\
Sidewise compares and merges files and folders side by side.

  sidewise                               the start page
  sidewise LEFT RIGHT                    two files or two folders
  sidewise LEFT MIDDLE RIGHT             three files
  sidewise FILE.sidewise                 a saved comparison

  --merge MINE BASE THEIRS --result FILE
        Merges two versions of BASE and saves the result as FILE. Ends with 0
        once the result was accepted, and with 1 otherwise.
  --title TEXT    names a side instead of its path; repeat it for the next side
  --example, --example-merge             opens sample texts
  --screenshot FILE.png                  saves a picture of the window and ends
  --help, --version

With Git:
  git config --global difftool.sidewise.cmd 'sidewise \"$LOCAL\" \"$REMOTE\"'
  git config --global mergetool.sidewise.cmd 'sidewise --merge \"$LOCAL\" \"$BASE\" \"$REMOTE\" --result \"$MERGED\"'
  git config --global mergetool.sidewise.trustExitCode true
";

#[derive(Default, Debug, PartialEq)]
pub struct Args {
    pub paths: Vec<PathBuf>,
    pub merge: Option<[PathBuf; 3]>,
    pub result: Option<PathBuf>,
    pub titles: Vec<String>,
    pub shot: Option<PathBuf>,
    /// Open sample texts; true for three of them.
    pub example: Option<bool>,
    /// Only to be printed.
    pub say: Option<String>,
}

pub fn read(args: impl IntoIterator<Item = OsString>) -> Result<Args, String> {
    let mut out = Args::default();
    let mut args = args.into_iter();
    let mut plain = false;
    while let Some(a) = args.next() {
        let name = a.to_str().unwrap_or_default().to_string();
        let mut next = |what: &str| args.next().ok_or(format!("{name} needs {what}."));
        let full = |p: OsString| std::path::absolute(&p).unwrap_or(p.into());
        match name.as_str() {
            _ if plain => out.paths.push(full(a)),
            "--" => plain = true,
            "--help" | "-h" => out.say = Some(HELP.into()),
            "--version" | "-V" => out.say = Some(concat!("Sidewise ", env!("CARGO_PKG_VERSION"), "\n").into()),
            "--screenshot" => out.shot = Some(next("a file name")?.into()),
            "--example" => out.example = Some(false),
            "--example-merge" => out.example = Some(true),
            "--title" => out.titles.push(next("a text")?.to_string_lossy().into_owned()),
            "--result" => out.result = Some(full(next("a file")?)),
            "--merge" => {
                let three = "three files: yours, the common original and theirs";
                out.merge = Some([full(next(three)?), full(next(three)?), full(next(three)?)]);
            }
            _ if name.starts_with("--") => return Err(format!("{name} isn't known. Try --help.")),
            // This is how menus and file managers of Linux and FreeBSD hand files over.
            _ => out.paths.push(crate::paths::of_address(&name).unwrap_or_else(|| full(a))),
        }
    }
    if out.merge.is_some() != out.result.is_some() {
        return Err("--merge and --result belong together.".into());
    }
    if out.merge.is_some() && !out.paths.is_empty() {
        return Err("--merge takes three files and nothing else.".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn try_it(line: &str) -> Result<Args, String> {
        read(line.split(' ').filter(|w| !w.is_empty()).map(OsString::from))
    }

    #[test]
    fn lines_are_understood() {
        assert_eq!(try_it("").unwrap(), Args::default());
        let a = try_it("/a /b --title Old --title New").unwrap();
        assert_eq!((a.paths.len(), a.titles), (2, vec!["Old".to_string(), "New".to_string()]));
        let m = try_it("--merge /m /b /t --result /r").unwrap();
        let full = |p: &str| std::path::absolute(p).unwrap();
        assert_eq!((m.merge, m.result), (Some([full("/m"), full("/b"), full("/t")]), Some(full("/r"))));
        assert_eq!(try_it("-- --help").unwrap().paths.len(), 1);
        let files = try_it("file:///tmp/%C3%A4%20b.txt file:///C:/c.txt").unwrap().paths;
        assert_eq!(files, [PathBuf::from("/tmp/ä b.txt"), PathBuf::from("C:/c.txt")]);
        assert!(try_it("--help").unwrap().say.unwrap().contains("--merge"));
        for bad in ["--merge /a /b", "--merge /a /b /c", "--result /r", "--screenshot", "--nonsense", "--merge /m /b /t --result /r /x"] {
            assert!(try_it(bad).is_err(), "{bad}");
        }
    }
}
