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
| `src/text` | reading and saving texts, comparing, coloring, structure, reports and patches |
| `src/files` | the view of two or three files |
| `src/folders` | the view of two folders, copying and bringing them in line |
| `src/app` | menus, tabs, start page, options, windows |
| `src/robot.rs` | a mouse and keyboard for the tests; not part of the finished program |

`cargo test` runs all tests. They only write below `target/test-files`.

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
