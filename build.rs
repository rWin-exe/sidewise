//! Gives the program for Windows its icon, and the name and version that the file
//! properties and the task manager show.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=packaging/icon.ico");
    // The system the program is for, which need not be the one that builds it.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    winresource::WindowsResource::new()
        .set_icon("packaging/icon.ico")
        .set("ProductName", "Sidewise")
        .set("FileDescription", "Sidewise")
        .set("OriginalFilename", "sidewise.exe")
        .set("LegalCopyright", "Copyright (c) 2026 rWin-exe, MIT License")
        .compile()
        .expect("the resource compiler of the Windows SDK or of MinGW is needed");
}
