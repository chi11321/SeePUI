//! Build script for the `SeePUI` binary.
//!
//! - On Windows: embeds `assets/brand/app-icon.ico` into `SeePUI.exe` via `seepui.rc`
//!   so Explorer, the taskbar, and Alt-Tab show the SeePUI icon.
//! - On macOS / Linux: icons are packaged by `cargo-bundle` from
//!   `[package.metadata.bundle].icon`.

#[cfg(target_os = "windows")]
fn main() {
    println!("cargo:rerun-if-changed=assets/brand/app-icon.ico");
    println!("cargo:rerun-if-changed=seepui.rc");
    embed_resource::compile("seepui.rc", embed_resource::NONE)
        .manifest_optional()
        .expect("failed to compile seepui.rc");
}

#[cfg(not(target_os = "windows"))]
fn main() {
    println!("cargo:rerun-if-changed=Info.plist.ext");
}
