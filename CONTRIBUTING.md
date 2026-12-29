# Working on Sidewise

## Build it

    cargo run --release -- LEFT RIGHT

needs Rust 1.95 or later and what Rust itself asks for: a C compiler on Linux, the
Xcode command line tools on a Mac, the Visual Studio build tools on Windows, and nothing
else on FreeBSD. The finished program is `target/release/sidewise`.

GitHub runs the tests on all four systems with every push. The installers and packages
are made by [Installwerk](https://github.com/rWin-exe/installwerk). When something about
them changes, GitHub builds them, installs Sidewise on each system in the table of the
[README](README.md#install), starts it there and removes it again. For FreeBSD this
happens in virtual machines. On Linux, Windows and macOS it also installs Sidewise over
the version before and looks whether anything is left behind.

## How the code is arranged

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

## Tests

`cargo test` runs all tests, on all four systems. They only write below
`target/test-files`. Some of them use random input, and can take longer to find
more:

    MORE=50 cargo test files::tests               50 times as many texts to compare and merge
    ROUNDS=10-50 cargo test nothing_breaks        40 other ways to click and type at random

A failure says how to see it again, for example with `ROUNDS=17-18`.

Without a computer with FreeBSD, `.github/freebsd.sh` starts one in a virtual machine on
Linux and runs programs there, as the tests on GitHub do.

## Publishing a version

1. Raise `version` in `Cargo.toml`, build once and commit both `Cargo` files. Describe
   the version in `CHANGELOG.md`.
2. On the page of this repository open “Actions”, choose “Packages” on the left and
   then “Run workflow”.
3. After about a quarter of an hour the files wait in a draft under “Releases”, with a
   text made of `README.md` and `CHANGELOG.md`. Nobody else sees it before you publish it.
   GitHub sets the tag then.

Start it again after a correction: the draft gets the new files and the new text.
