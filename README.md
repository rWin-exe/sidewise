# Sidewise

[![Tests](https://github.com/rWin-exe/sidewise/actions/workflows/tests.yml/badge.svg?branch=main)](https://github.com/rWin-exe/sidewise/actions/workflows/tests.yml)

Compares and merges files and folders side by side. Everything stays on this
computer; the program never goes online.

## Install

The [releases](https://github.com/rWin-exe/sidewise/releases) have a file for each
system:

| System | File | How to install it |
|---|---|---|
| Windows 10 and later | `Sidewise-Setup-…-windows-x64.exe` | open it |
| macOS 11 and later | `Sidewise-Setup-…-macos.zip` | unpack it and open “Install Sidewise” |
| Debian 12, Ubuntu 22.04 and later | `sidewise_…_amd64.deb` | `sudo apt install ./sidewise_…_amd64.deb` |
| Fedora and its relatives | `sidewise-….x86_64.rpm` | `sudo dnf install ./sidewise-….x86_64.rpm` |
| Arch Linux, Manjaro | `sidewise-…-x86_64.pkg.tar.zst` | `sudo pacman -U sidewise-…-x86_64.pkg.tar.zst` |
| Void Linux with glibc | `sidewise-….x86_64.xbps` | `xbps-rindex -a sidewise-….x86_64.xbps`, then `sudo xbps-install -R . sidewise` |
| Solus | `sidewise-…-x86_64.eopkg` | `sudo eopkg install sidewise-…-x86_64.eopkg` |
| Alpine Linux | `sidewise-….x86_64.apk` | as `root`: `apk add --allow-untrusted ./sidewise-….x86_64.apk` |
| [FreeBSD 14](#freebsd) and later | `sidewise-…-freebsd-x64.pkg` | as `root`: `pkg install ./sidewise-…-freebsd-x64.pkg` |
| Other Linux systems | `Sidewise-Setup-…-linux-x64.run` | make it executable and start it |

`Sidewise-Portable-…` holds only the program. Unpack it anywhere and start it. All files
are for Intel and AMD processors, and those for Macs also for Apple chips.

The files have no paid signature, so Windows and macOS ask before the first start. On
Windows choose “More info” and “Run anyway”; on a Mac open the system settings,
“Privacy & Security”, and choose “Open anyway”.

## Start

    sidewise                          the start page
    sidewise LEFT RIGHT               two files or two folders
    sidewise LEFT MIDDLE RIGHT        three files
    sidewise --help                   everything else

F1 shows all shortcuts inside the program.

## Use it with Git

    git config --global diff.tool sidewise
    git config --global difftool.sidewise.cmd 'sidewise "$LOCAL" "$REMOTE"'
    git config --global merge.tool sidewise
    git config --global mergetool.sidewise.cmd 'sidewise --merge "$LOCAL" "$BASE" "$REMOTE" --result "$MERGED"'
    git config --global mergetool.sidewise.trustExitCode true

On Windows enter these lines in Git Bash; the other command lines read the quotes in
their own way.

Once it is installed, every new terminal knows `sidewise`. With the portable version,
write the whole path of the program instead of the first `sidewise` between the quotes.

## FreeBSD

Sidewise runs on FreeBSD 14 and later, on Intel and AMD processors, with X11 and with
Wayland. It does the same as on the other systems, also [with Git](#use-it-with-git).

- **As `root`**, `pkg install` with the package from the table installs it for everybody,
  together with the libraries it needs. `pkg add` would leave them out.
- **Without `root`**, make `Sidewise-Setup-…-freebsd-x64.run` executable and start it. It
  installs Sidewise for one person and expects the libraries to be there, as they are on
  a computer with a desktop.

What is special here:

- Files are chosen in the dialog of the desktop. Many desktops have none on FreeBSD, so
  the package brings `zenity` along, which has one. After the other installer, a notice
  tells if it is missing.
- When you save a file, its access lists, extended attributes and flags stay, on ZFS and
  on UFS.
- Deleted files go to the trash of the desktop, `~/.local/share/Trash`.
- The options are in `~/.config/sidewise`.

To [build it](#build-it) there, `pkg install rust` is enough. On Linux, the tools that
[`packages.yml`](.github/workflows/packages.yml) installs build it for FreeBSD:

    cargo zigbuild --release --target x86_64-unknown-freebsd

## Build it

    cargo run --release -- LEFT RIGHT

needs Rust 1.95 or later and what Rust itself asks for: a C compiler on Linux, the
Xcode command line tools on a Mac, the Visual Studio build tools on Windows, and nothing
else on FreeBSD. The finished program is `target/release/sidewise`.

GitHub runs the tests on all four systems with every push. The installers and packages
are made by [Installwerk](https://github.com/rWin-exe/installwerk). When something about
them changes, GitHub builds them, installs Sidewise on each of the systems above, starts
it there and removes it again. For FreeBSD this happens in virtual machines.

To publish a new version:

1. Raise `version` in `Cargo.toml`, build once and commit both `Cargo` files. Describe
   the version in `CHANGELOG.md`.
2. On the page of this repository open “Actions”, choose “Packages” on the left and
   then “Run workflow”.
3. After about a quarter of an hour the files wait in a draft under “Releases”, with a
   text made of this page and `CHANGELOG.md`. Nobody else sees it before you publish it.
   GitHub sets the tag then.

Start it again after a correction: the draft gets the new files and the new text.

## Known limits

- In messages, Arabic and Hebrew names of files with several words stand in the wrong
  order.
- The program for Macs also runs on Intel chips, but it was only tried with an Apple
  chip. If something doesn't work, please
  [tell us](https://github.com/rWin-exe/sidewise/issues).

## How it is built

| Place | What it does |
|---|---|
| `src/text` | reading texts, comparing and merging them, coloring, structure, reports and patches, and in which order letters stand on screen |
| `src/files` | the view of two or three files |
| `src/folders` | the view of two folders, copying and bringing them in line |
| `src/view.rs` | what every kind of comparison has to offer the window |
| `src/app` | what the window shows: menus, tabs, start page, options, dialogs |
| `src/window.rs` | the window itself, and another one when the graphics card stops |
| `src/widgets.rs`, `src/theme.rs` | buttons, fields and menus that all of them share, and their colors |
| `src/field.rs` | how names, paths and fields are drawn in languages that run from right to left |
| `src/command.rs` | everything the program can be told to do, and the keys for it |
| `src/disk.rs` | the only place that changes files |
| `src/settings.rs` | the options, and how several windows share them |
| `src/robot.rs`, `src/testing.rs` | a mouse and keyboard for the tests; not part of the finished program |
| `packaging` | `installwerk.toml` describes the installers and packages; `packages.yml` in `.github/workflows` makes them and tries them with `try.sh` |

A new kind of comparison implements `Comparison` from `src/view.rs` and gets a
place in the enum `View` in `src/app.rs`; menus, tabs and closing work with it then.

`cargo test` runs all tests, on all four systems. They only write below
`target/test-files`. Some of them use random input, and can take longer to find
more:

    MORE=50 cargo test files::tests               50 times as many texts to compare and merge
    ROUNDS=10-50 cargo test nothing_breaks        40 other ways to click and type at random

A failure says how to see it again, for example with `ROUNDS=17-18`.

Without a computer with FreeBSD, `.github/freebsd.sh` starts one in a virtual machine on
Linux and runs programs there, as the tests on GitHub do.

## License

MIT, see [LICENSE](LICENSE). The fonts have their own licenses, listed below.

## Credits

- Letters: Noto Sans by the Noto project authors, Apache License 2.0
  (`assets/fonts/LICENSE-NotoSans.txt`)
- Letters and signs that come with egui: Hack (MIT License), Ubuntu Light
  (Ubuntu Font Licence 1.0), Noto Emoji (SIL Open Font License 1.1) and
  emoji-icon-font (MIT License), each by its authors
- Built with Rust and egui
- All icons and sample texts were made for this program
