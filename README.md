<p align="center">
  <img src="docs/banner.svg" alt="Sidewise: compare and merge files and folders, side by side">
</p>

<p align="center">
  <a href="https://github.com/rWin-exe/sidewise/releases/latest"><img src="https://img.shields.io/github/v/release/rWin-exe/sidewise?color=1f5fd0" alt="Latest release"></a>
  <a href="https://github.com/rWin-exe/sidewise/actions/workflows/tests.yml"><img src="https://github.com/rWin-exe/sidewise/actions/workflows/tests.yml/badge.svg?branch=main" alt="Tests"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-1f5fd0" alt="License: MIT"></a>
</p>

Sidewise shows what has changed between files or folders and brings the changes
together. It runs on Windows, macOS, Linux and FreeBSD, and Git can use it to compare
and merge. Everything stays on your computer; the program never goes online.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshot-dark.png">
  <img src="docs/screenshot-light.png" alt="Two versions of a file next to each other. Changed, new and missing lines are colored and connected with their counterparts.">
</picture>

## What it does

- **Two files:** marks every change down to the letter. A click copies it to the other
  side, and you can write on both sides.
- **Three files:** joins two edited versions of the same original. It takes over what is
  clear and shows you the conflicts.
- **Folders:** finds changed, new and missing files, copies them across or makes one side
  like the other.
- **Only what matters:** spaces, line breaks, upper and lower case and comments can be
  ignored, and files left out by their names.
- **To pass on:** reports as web pages, changes as patches, and printing.

## Install

The [latest release](https://github.com/rWin-exe/sidewise/releases/latest) has a file for
each system:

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

FreeBSD 14 and later is supported like the other systems. [Its own page](docs/freebsd.md)
tells how to install Sidewise with and without `root`, and what is special there.

## Known limits

- In messages, Arabic and Hebrew names of files with several words stand in the wrong
  order.
- The program for Macs also runs on Intel chips, but it was only tried with an Apple
  chip. If something doesn't work, please
  [tell us](https://github.com/rWin-exe/sidewise/issues).

## Build it

    cargo run --release -- LEFT RIGHT

needs Rust 1.95 or later. [CONTRIBUTING.md](CONTRIBUTING.md) tells what else it takes, how
the code is arranged, and how to test it and publish a version.

## License

[MIT](LICENSE). Sidewise contains the fonts Noto Sans
([Apache License 2.0](assets/fonts/LICENSE-NotoSans.txt)), Hack (MIT License), Ubuntu
Light (Ubuntu Font Licence 1.0), Noto Emoji (SIL Open Font License 1.1) and
emoji-icon-font (MIT License), each by its authors. It is built with
[Rust](https://www.rust-lang.org) and [egui](https://github.com/emilk/egui).
