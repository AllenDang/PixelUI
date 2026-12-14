//! Legacy multi-window diagnostic on the opt-in AppKit runner.
#[cfg(target_os = "macos")]
mod ax;
#[cfg(target_os = "macos")]
mod chooser;
#[cfg(target_os = "macos")]
mod clipboard;
#[cfg(target_os = "macos")]
mod drops;
#[cfg(target_os = "macos")]
#[path = "../gallery_windows.rs"]
pub mod gallery;
#[cfg(target_os = "macos")]
mod quartz;
#[cfg(target_os = "macos")]
mod shell;
#[cfg(target_os = "macos")]
mod view;

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (hub, handler) = gallery::build()?;
    let (host, frames) = pixelui::desktop::NativeDesktopHost::appkit_windows(vec![hub], handler)?;
    Ok(shell::run(host, frames)?)
}

#[cfg(not(target_os = "macos"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    Err("the experimental AppKit runner requires macOS".into())
}
