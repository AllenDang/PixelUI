//! Independent Linux retained-shell experiment, never selected by the ordinary Gallery.
#![deny(unsafe_op_in_unsafe_fn)]
#![cfg(any(feature = "shell-fixtures", feature = "gallery-probe"))]

#[cfg(feature = "atspi-transport")]
mod ax;
mod contents;
#[cfg(feature = "gallery-probe")]
mod deadline;
#[cfg(feature = "shell-fixtures")]
mod frame;
#[cfg(feature = "gallery-probe")]
#[path = "../../example-probes/apps/gallery_windows.rs"]
pub mod gallery_app;
#[cfg(feature = "gallery-ax-probe")]
mod gallery_ax;
mod keyboard;
#[cfg(feature = "gallery-gio-chooser-probe")]
mod portal_chooser;
#[cfg(any(feature = "gallery-ax-probe", feature = "gallery-xlib-clipboard-probe"))]
mod wake;
mod wayland;
#[cfg(feature = "text-v3-probe")]
mod wayland_ime;
mod x11;
#[cfg(feature = "xim-probe")]
mod xim;

use std::error::Error;

#[cfg(feature = "shell-fixtures")]
const TITLE: &str = "PixelUI native shell probe";
#[cfg(feature = "shell-fixtures")]
const PEER_TITLE: &str = "PixelUI native shell peer";
#[cfg(feature = "shell-fixtures")]
const WIDTH: i32 = 208;
#[cfg(feature = "shell-fixtures")]
const HEIGHT: i32 = 128;
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[cfg(feature = "gallery-probe")]
type Startup = (
    pixelui::desktop::NativeDesktopHost,
    pixelui::desktop::NativeInitialFrames,
);

#[cfg(feature = "gallery-probe")]
fn gallery_startup() -> Result<Startup> {
    let (hub, handler) = gallery_app::build()?;
    Ok(pixelui::desktop::NativeDesktopHost::initial_windows(
        vec![hub],
        handler,
    )?)
}

#[cfg(feature = "shell-fixtures")]
pub fn run_probe() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("x11") => x11::run(x11::Mode::Single),
        Some("x11-pair") => x11::run(x11::Mode::Pair),
        #[cfg(feature = "gallery-xlib-clipboard-probe")]
        Some("x11-clipboard-read") => x11::clipboard::probe(None),
        #[cfg(feature = "gallery-xlib-clipboard-probe")]
        Some("x11-clipboard-write") => {
            let path = std::env::args_os().nth(2).ok_or("x11-clipboard-write requires a file path")?;
            x11::clipboard::probe(Some(std::path::Path::new(&path)))
        }
        #[cfg(feature = "atspi-transport")]
        Some("x11-atspi") => x11::run(x11::Mode::Atspi),
        #[cfg(feature = "xim-probe")]
        Some("x11-xim") => x11::run(x11::Mode::XimPair),
        #[cfg(feature = "widget-probe")]
        Some("x11-widget") => x11::run(x11::Mode::WidgetXimPair),
        #[cfg(feature = "gallery-probe")]
        Some("x11-gallery") => run_x11_gallery(),
        Some("wayland") => wayland::run(wayland::Mode::Single),
        Some("wayland-pair") => wayland::run(wayland::Mode::Pair),
        #[cfg(feature = "text-v3-probe")]
        Some("wayland-ime") => wayland::run(wayland::Mode::ImePair),
        #[cfg(feature = "widget-probe")]
        Some("wayland-widget") => wayland::run(wayland::Mode::WidgetImePair),
        #[cfg(feature = "gallery-probe")]
        Some("wayland-gallery") => run_wayland_gallery(),
        _ => Err("usage: pixelui-linux-native-shell-probe x11|x11-pair|wayland|wayland-pair|x11-atspi|x11-xim|wayland-ime|x11-widget|wayland-widget|x11-gallery|wayland-gallery".into()),
    }
}

#[cfg(feature = "gallery-probe")]
pub fn run_x11_gallery() -> Result<()> {
    x11::run_desktop(gallery_startup()?)
}

#[cfg(feature = "gallery-probe")]
pub fn run_wayland_gallery() -> Result<()> {
    wayland::run_desktop(gallery_startup()?)
}

#[cfg(feature = "gallery-ax-probe")]
#[doc(hidden)]
pub mod gallery_linux;
