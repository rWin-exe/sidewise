//! What the rest of the desktop does for this program: it lets files be dropped,
//! shows them in the file manager and opens pages in the browser.
use crate::note::{self, Note};
use eframe::egui::Context;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether files can be dropped into the window; some desktops don't allow it.
pub static DROPS: AtomicBool = AtomicBool::new(true);

pub fn can_drop() -> bool {
    DROPS.load(Ordering::Relaxed)
}

/// Opens a file or folder with the program the desktop uses for it.
pub fn open(p: &Path) -> Result<(), String> {
    let mut c = if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        c.arg(p);
        c
    } else {
        let mut c = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
        c.arg(p);
        c
    };
    launch(&mut c)
}

/// Shows a file in the desktop's file manager. Its answer may take a few seconds,
/// and the window must not wait for that.
pub fn reveal(ctx: &Context, p: &Path) -> Result<(), String> {
    if cfg!(test) || p.is_dir() {
        return open(p);
    }
    let (ctx, p) = (ctx.clone(), p.to_path_buf());
    std::thread::spawn(move || {
        if let Err(e) = select_in_file_manager(&p) {
            note::post(Note::warn(e));
            ctx.request_repaint();
        }
    });
    Ok(())
}

#[cfg(windows)]
fn select_in_file_manager(p: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    // Explorer reads this by itself and wants quotes around the path alone.
    let mut arg = std::ffi::OsString::from("/select,\"");
    arg.push(p);
    arg.push("\"");
    launch(std::process::Command::new("explorer").raw_arg(arg))
}

#[cfg(target_os = "macos")]
fn select_in_file_manager(p: &Path) -> Result<(), String> {
    launch(std::process::Command::new("open").arg("-R").arg(p))
}

/// Most file managers of Linux and FreeBSD can select a file; if not, its folder is opened.
#[cfg(not(any(windows, target_os = "macos")))]
fn select_in_file_manager(p: &Path) -> Result<(), String> {
    let letter = |b: &u8| if b.is_ascii_alphanumeric() || b"/._-~".contains(b) { (*b as char).to_string() } else { format!("%{b:02X}") };
    let uri: String = p.as_os_str().as_encoded_bytes().iter().map(letter).collect();
    let asked = std::process::Command::new("gdbus")
        .args([
            "call",
            "--session",
            "--timeout",
            "3",
            "--dest",
            "org.freedesktop.FileManager1",
            "--object-path",
            "/org/freedesktop/FileManager1",
        ])
        .args(["--method", "org.freedesktop.FileManager1.ShowItems"])
        .arg(format!("['file://{uri}']"))
        .arg("")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    if asked.is_ok_and(|s| s.success()) { Ok(()) } else { open(p.parent().unwrap_or(p)) }
}

fn launch(c: &mut std::process::Command) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    let quiet = c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    match quiet.spawn() {
        Ok(mut child) => {
            // Wait elsewhere, so that no finished program is left behind.
            std::thread::spawn(move || child.wait());
            Ok(())
        }
        Err(e) => Err(format!("Can't start {}: {e}", c.get_program().display())),
    }
}
