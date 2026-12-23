//! Everything the program can be told to do, and the keys for it.
use crate::settings::Layout;
use crate::text::syntax::Lang;
use eframe::egui::{Context, Key, KeyboardShortcut, Modifiers};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cmd {
    NewFiles,
    NewThree,
    NewFolders,
    /// A new comparison that starts with the file of the current side.
    CompareCurrent,
    OpenSession,
    SaveSession,
    Reopen,
    Open(usize),
    Save,
    SaveAs,
    SaveAll,
    Refresh,
    RefreshSelected,
    Report,
    Patch,
    Print,
    Close,
    CloseOthers,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Find,
    /// Looks for text in all files of two folders.
    FindInside,
    Replace,
    FindNext,
    FindPrev,
    GotoLine,
    BookmarkToggle,
    BookmarkNext,
    BookmarkPrev,
    BookmarkClear,
    Next,
    Prev,
    NextConflict,
    PrevConflict,
    ToLeft,
    ToRight,
    BeforeLeft,
    AfterLeft,
    BeforeRight,
    AfterRight,
    RemoveBlock,
    AllLeft,
    AllRight,
    AutoMerge,
    /// Exchanges two sides.
    Swap(usize, usize),
    /// Takes a whole version as the merged file, saves it and closes.
    TakeAll(usize),
    Accept,
    /// Shows the common original in place of the merged file, or the merged file again.
    ShowBase,
    Collapse,
    FoldHere,
    Arrange(Layout),
    Outline,
    Wrap,
    Spaces,
    Bigger,
    Smaller,
    NormalSize,
    SyncScroll,
    Activate(usize),
    ActivatePath(usize),
    NextSide,
    PrevSide,
    Language(Lang),
    Reveal,
    CopyPath,
    ExpandAll,
    CollapseAll,
    SelectAdded,
    SelectRemoved,
    SelectModified,
    SelectInvert,
    CompareSelected,
    CopyTo,
    MirrorLeft,
    MirrorRight,
    Rename,
    NewFolder,
    Trash,
    Options,
    /// The options that tell which files take part.
    Filters,
    Keys,
    About,
    NextTab,
    PrevTab,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Everywhere,
    Files,
    Folders,
}

pub struct Shortcut {
    pub keys: KeyboardShortcut,
    /// The second key of a two-step shortcut.
    pub then: Option<Key>,
    pub cmd: Cmd,
    /// Empty for a second way to do the same.
    pub say: &'static str,
    pub place: Place,
}

/// Every shortcut, most specific first; also the source of the help window.
pub fn shortcuts() -> Vec<Shortcut> {
    use Place::*;
    const NONE: Modifiers = Modifiers::NONE;
    const C: Modifiers = Modifiers::COMMAND;
    const A: Modifiers = Modifiers::ALT;
    const S: Modifiers = Modifiers::SHIFT;
    let (cs, ca, sa) = (C.plus(S), C.plus(A), S.plus(A));
    let one = |place, m, k, cmd, say| Shortcut { keys: KeyboardShortcut::new(m, k), then: None, cmd, say, place };
    let two = |place, k, then, cmd, say| Shortcut { keys: KeyboardShortcut::new(C, k), then: Some(then), cmd, say, place };
    vec![
        one(Everywhere, cs, Key::N, Cmd::CompareCurrent, "New comparison with the current file"),
        one(Everywhere, C, Key::N, Cmd::NewFiles, "New comparison of two files"),
        one(Everywhere, cs, Key::T, Cmd::Reopen, "Open the last closed tab again"),
        one(Everywhere, C, Key::T, Cmd::NewThree, "New comparison of three files"),
        one(Everywhere, C, Key::D, Cmd::NewFolders, "New comparison of two folders"),
        two(Everywhere, Key::O, Key::Num1, Cmd::Open(0), "Open the first file or folder"),
        two(Everywhere, Key::O, Key::Num2, Cmd::Open(1), "Open the second file or folder"),
        two(Everywhere, Key::O, Key::Num3, Cmd::Open(2), "Open the third file"),
        one(Everywhere, C, Key::W, Cmd::Close, "Close the tab (also Escape)"),
        one(Everywhere, C, Key::F4, Cmd::Close, ""),
        one(Everywhere, cs, Key::Tab, Cmd::PrevTab, "Previous tab"),
        one(Everywhere, C, Key::Tab, Cmd::NextTab, "Next tab"),
        one(Everywhere, C, Key::Q, Cmd::Quit, "Quit"),
        one(Everywhere, NONE, Key::F1, Cmd::Keys, "Show the shortcuts"),
        one(Everywhere, C, Key::Comma, Cmd::Options, "Options"),
        one(Files, cs, Key::S, Cmd::SaveAll, "Save all changed sides"),
        one(Files, C, Key::S, Cmd::Save, "Save the current side"),
        one(Folders, S, Key::F5, Cmd::RefreshSelected, "Compare the selected items again"),
        one(Everywhere, NONE, Key::F5, Cmd::Refresh, "Read again from disk"),
        one(Files, C, Key::P, Cmd::Print, "Print"),
        one(Everywhere, sa, Key::ArrowDown, Cmd::NextConflict, "Next conflict"),
        one(Everywhere, sa, Key::ArrowUp, Cmd::PrevConflict, "Previous conflict"),
        one(Everywhere, ca, Key::CloseBracket, Cmd::NextConflict, ""),
        one(Everywhere, ca, Key::OpenBracket, Cmd::PrevConflict, ""),
        one(Everywhere, A, Key::ArrowDown, Cmd::Next, "Next difference"),
        one(Everywhere, A, Key::ArrowUp, Cmd::Prev, "Previous difference"),
        one(Everywhere, A, Key::ArrowRight, Cmd::ToRight, "Copy to the right (three files: use the left version)"),
        one(Everywhere, A, Key::ArrowLeft, Cmd::ToLeft, "Copy to the left (three files: use the right version)"),
        one(Everywhere, cs, Key::Num1, Cmd::ActivatePath(0), "Edit the first path"),
        one(Everywhere, cs, Key::Num2, Cmd::ActivatePath(1), "Edit the second path"),
        one(Everywhere, cs, Key::Num3, Cmd::ActivatePath(2), "Edit the third path"),
        one(Everywhere, C, Key::Num1, Cmd::Activate(0), "Go to the first side"),
        one(Everywhere, C, Key::Num2, Cmd::Activate(1), "Go to the second side"),
        one(Everywhere, C, Key::Num3, Cmd::Activate(2), "Go to the third side"),
        one(Everywhere, S, Key::F6, Cmd::PrevSide, "Previous side"),
        one(Everywhere, NONE, Key::F6, Cmd::NextSide, "Next side"),
        one(Files, cs, Key::Z, Cmd::Redo, "Redo"),
        one(Files, C, Key::Y, Cmd::Redo, ""),
        one(Files, C, Key::Z, Cmd::Undo, "Undo"),
        one(Files, C, Key::H, Cmd::Replace, "Replace"),
        one(Files, C, Key::R, Cmd::Replace, ""),
        one(Folders, cs, Key::F, Cmd::FindInside, "Find text in the files"),
        one(Everywhere, C, Key::F, Cmd::Find, "Find"),
        one(Everywhere, S, Key::F3, Cmd::FindPrev, "Find previous"),
        one(Everywhere, NONE, Key::F3, Cmd::FindNext, "Find next"),
        one(Files, C, Key::G, Cmd::GotoLine, "Go to line"),
        one(Everywhere, C, Key::A, Cmd::SelectAll, "Select all"),
        two(Files, Key::B, Key::T, Cmd::BookmarkToggle, "Set or remove a bookmark"),
        two(Files, Key::B, Key::N, Cmd::BookmarkNext, "Next bookmark"),
        two(Files, Key::B, Key::P, Cmd::BookmarkPrev, "Previous bookmark"),
        two(Files, Key::B, Key::C, Cmd::BookmarkClear, "Remove all bookmarks"),
        two(Files, Key::E, Key::S, Cmd::Spaces, "Show spaces and tabs"),
        two(Files, Key::E, Key::W, Cmd::Wrap, "Wrap long lines"),
        two(Files, Key::M, Key::L, Cmd::Collapse, "Fold or show all equal lines"),
        two(Files, Key::M, Key::M, Cmd::FoldHere, "Fold or show the equal lines at the cursor"),
        one(Files, C, Key::Plus, Cmd::Bigger, "Larger text"),
        one(Files, C, Key::Equals, Cmd::Bigger, ""),
        one(Files, C, Key::Minus, Cmd::Smaller, "Smaller text"),
        one(Files, C, Key::Num0, Cmd::NormalSize, "Normal text size"),
        one(Folders, NONE, Key::F2, Cmd::Rename, "Rename"),
        one(Folders, S, Key::Delete, Cmd::Trash, ""),
        one(Folders, NONE, Key::Delete, Cmd::Trash, "Move to the trash"),
        one(Folders, cs, Key::C, Cmd::CopyPath, "Copy the path"),
        one(Folders, cs, Key::ArrowDown, Cmd::ExpandAll, "Open all folders"),
        one(Folders, cs, Key::ArrowUp, Cmd::CollapseAll, "Close all folders"),
        one(Folders, C, Key::Slash, Cmd::CollapseAll, ""),
        one(Folders, A, Key::Plus, Cmd::SelectAdded, "Select items only on the right"),
        one(Folders, A, Key::Minus, Cmd::SelectRemoved, "Select items only on the left"),
        one(Folders, A, Key::Slash, Cmd::SelectInvert, "Invert the selection"),
        one(Folders, NONE, Key::Enter, Cmd::CompareSelected, "Compare the selected files or folders"),
    ]
}

/// The keys of a command as shown in menus and tips.
pub fn keys_of(ctx: &Context, cmd: Cmd) -> Option<String> {
    let all = shortcuts();
    let s = all.iter().find(|s| s.cmd == cmd && !s.say.is_empty())?;
    Some(keys_text(ctx, s))
}

/// What stands on a key. The signs for the arrows are hard to read.
pub fn key_name(key: Key) -> &'static str {
    use Key::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp};
    if matches!(key, ArrowDown | ArrowLeft | ArrowRight | ArrowUp) { key.name() } else { key.symbol_or_name() }
}

pub fn keys_text(ctx: &Context, s: &Shortcut) -> String {
    let first = first_keys(ctx, &s.keys);
    s.then.map_or(first.clone(), |k| format!("{first}, {}", key_name(k)))
}

/// "Ctrl+," instead of "Ctrl+Comma".
pub fn first_keys(ctx: &Context, keys: &KeyboardShortcut) -> String {
    let all = ctx.format_shortcut(keys);
    let key = keys.logical_key;
    all.strip_suffix(key.name()).map_or(all.clone(), |held| format!("{held}{}", key_name(key)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_called_what_stands_on_them() {
        let ctx = Context::default();
        // On a Mac two of them have other names.
        let keys = |cmd| keys_of(&ctx, cmd).unwrap().replace("Cmd+", "Ctrl+").replace("Option+", "Alt+");
        assert_eq!((keys(Cmd::Options).as_str(), keys(Cmd::Bigger).as_str()), ("Ctrl+,", "Ctrl++"));
        assert_eq!((keys(Cmd::Next).as_str(), keys(Cmd::Open(0)).as_str()), ("Alt+Down", "Ctrl+O, 1"));
        assert_eq!((keys(Cmd::Trash).as_str(), keys(Cmd::Keys).as_str()), ("Delete", "F1"));
    }

    #[test]
    fn no_key_means_two_things() {
        let all = shortcuts();
        for (n, a) in all.iter().enumerate() {
            for b in &all[n + 1..] {
                let together = a.place == b.place || a.place == Place::Everywhere || b.place == Place::Everywhere;
                if together && a.keys == b.keys {
                    // Only two-step shortcuts may share their first key.
                    assert!(a.then.is_some() && b.then.is_some() && a.then != b.then, "{:?} and {:?}", a.cmd, b.cmd);
                }
            }
        }
    }
}
