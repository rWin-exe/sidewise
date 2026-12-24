#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Sidewise: compares and merges files and folders side by side.
mod app;
mod args;
mod command;
#[cfg(not(any(windows, target_os = "macos")))]
mod desktop;
mod disk;
mod field;
mod files;
mod folders;
mod icons;
mod note;
mod outside;
mod paths;
mod picker;
#[cfg(any(test, debug_assertions))]
mod robot;
mod session;
mod settings;
mod shot;
#[cfg(test)]
mod testing;
mod text;
mod theme;
mod view;
mod when;
mod widgets;
mod window;

/// A program with a window has no console of its own on Windows. For what is
/// printed it borrows the one it was started from, if there is one.
#[cfg(windows)]
fn borrow_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    const PARENT: u32 = u32::MAX;
    // Safety: takes a plain number, and failing has no consequences.
    unsafe { AttachConsole(PARENT) };
}

/// Ends the program because there is no window.
fn give_up(why: &str, code: i32) -> ! {
    eprintln!("{why}");
    // After a start with the mouse, Windows has no place where this could be read.
    #[cfg(windows)]
    if std::os::windows::io::AsRawHandle::as_raw_handle(&std::io::stderr()).is_null() {
        rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Sidewise").set_description(why).show();
    }
    std::process::exit(code)
}

fn main() {
    #[cfg(windows)]
    borrow_console();
    let args = match args::read(std::env::args_os().skip(1)) {
        Ok(a) => a,
        Err(e) => give_up(&e, 2),
    };
    if let Some(t) = args.say {
        print!("{t}");
        return;
    }
    let mut app = app::App::new(settings::Kept::open(args.shot.is_none()));
    // The other program waits for an answer, so nothing must keep it from one.
    if let (Some([mine, base, theirs]), Some(result)) = (&args.merge, &args.result) {
        app.merge_tool([mine, base, theirs], result).unwrap_or_else(|e| give_up(&e, 2));
    } else if let Some(three) = args.example {
        app.example(three);
    } else {
        app.open(&args.paths);
    }
    app.name_sides(&args.titles);
    std::thread::spawn(|| disk::remove_old_pages(&std::env::temp_dir()));
    if let Err(e) = window::run(&mut app, args.shot.map(shot::Shot::new)) {
        give_up(&format!("The window can't be opened: {e}"), 3);
    }
    std::process::exit(app.code);
}
