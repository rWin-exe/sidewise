//! What the tests share: a place for their files, and numbers that look random.
use eframe::egui;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

/// Everything the tests create lies below this folder.
const HOME: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/target/test-files");

/// A new folder for a test. Earlier runs may have left some behind.
pub fn folder(name: &str) -> PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let home = std::path::absolute(HOME).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    loop {
        let dir = home.join(format!("{name}-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        match std::fs::create_dir(&dir) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            done => return done.map(|_| dir).unwrap(),
        }
    }
}

/// Stops a test that is about to change something outside of its folder.
pub fn guard(p: &Path) {
    let up = p.components().any(|c| c == Component::ParentDir);
    let real = p.ancestors().find_map(|a| a.canonicalize().ok());
    let inside = real.zip(Path::new(HOME).canonicalize().ok()).is_some_and(|(p, home)| p.starts_with(home));
    assert!(inside && !up, "a test wanted to change {}", p.display());
}

/// The tests have a trash of their own.
pub fn trash(p: &Path) -> Result<(), String> {
    std::fs::rename(p, folder("trash").join(p.file_name().unwrap())).map_err(|e| e.to_string())
}

/// Writes a file and the folders above it.
pub fn put(p: PathBuf, t: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, t).unwrap();
}

pub fn read(p: impl AsRef<Path>) -> String {
    std::fs::read_to_string(p).unwrap()
}

/// A path in the way this system writes it: `a/b` becomes `a\b` on Windows.
pub fn native(p: &str) -> String {
    p.replace('/', std::path::MAIN_SEPARATOR_STR)
}

/// Numbers below what is asked for. They look random, but are the same each time.
pub fn random(seed: u64) -> impl FnMut(usize) -> usize {
    let mut s = seed;
    move |n| {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (s >> 33) as usize % n
    }
}

/// How many rounds a test shall take: more than usual if the variable MORE says
/// how many times as many.
pub fn rounds(n: usize) -> usize {
    n * std::env::var("MORE").ok().and_then(|m| m.parse().ok()).unwrap_or(1)
}

/// Draws one frame without a screen.
pub fn draw(ctx: &egui::Context, input: egui::RawInput, add: impl FnMut(&mut egui::Ui)) -> egui::FullOutput {
    let mut out = ctx.run_ui(input, add);
    // The letters would be painted by the graphics card, and there is none.
    out.textures_delta.clear();
    out
}
