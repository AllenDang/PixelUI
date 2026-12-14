//! Local native reconversion probe. The reusable Rust editor, not NSTextView, owns the text.

#[cfg(target_os = "macos")]
mod native;

#[cfg(target_os = "macos")]
fn main() {
    native::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("The AppKit reconversion probe requires macOS.");
}
