# Sidewise

Compares and merges files and folders side by side. Everything stays on this
computer; the program never goes online.

## Start

    cargo run --release                          the start page
    cargo run --release -- LEFT RIGHT            two files or two folders
    cargo run --release -- LEFT MIDDLE RIGHT     three files
    cargo run --release -- --help                everything else

F1 shows all shortcuts inside the program.

## Use it with Git

    git config --global diff.tool sidewise
    git config --global difftool.sidewise.cmd 'sidewise "$LOCAL" "$REMOTE"'
    git config --global merge.tool sidewise
    git config --global mergetool.sidewise.cmd 'sidewise --merge "$LOCAL" "$BASE" "$REMOTE" --result "$MERGED"'
    git config --global mergetool.sidewise.trustExitCode true

For this the finished program (`target/release/sidewise`) has to be in a folder
that is searched for programs, for example `~/.local/bin`.

## How it is built

| Place | What it does |
|---|---|
| `src/text` | reading texts, comparing and merging them, coloring, structure, reports and patches |
| `src/files` | the view of two or three files |
| `src/folders` | the view of two folders, copying and bringing them in line |
| `src/view.rs` | what every kind of comparison has to offer the window |
| `src/app` | the window: menus, tabs, start page, options, dialogs |
| `src/widgets.rs`, `src/theme.rs` | buttons, fields and menus that all of them share, and their colors |
| `src/command.rs` | everything the program can be told to do, and the keys for it |
| `src/disk.rs` | the only place that changes files |
| `src/settings.rs` | the options, and how several windows share them |
| `src/robot.rs`, `src/testing.rs` | a mouse and keyboard for the tests; not part of the finished program |

A new kind of comparison implements `Comparison` from `src/view.rs` and gets a
place in the enum `View` in `src/app.rs`; menus, tabs and closing work with it then.

`cargo test` runs all tests, on Linux, Windows and macOS alike. They only write
below `target/test-files`. Some of them use random input, and can take longer to
find more:

    MORE=50 cargo test files::tests               50 times as many texts to compare and merge
    ROUNDS=10-50 cargo test nothing_breaks        40 other ways to click and type at random

A failure says how to see it again, for example with `ROUNDS=17-18`.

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
