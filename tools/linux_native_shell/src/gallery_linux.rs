use crate::Result;
use pixelui::{
    desktop::{
        DesktopAccess, DesktopError, DesktopEvent, NativeDesktopHost, SceneAppError, WidgetWindow,
    },
    scene::Scene,
    widgets::Widgets,
};
use std::{env, ffi::OsStr};

type DesktopHandler = Box<
    dyn FnMut(
        DesktopEvent,
        &mut Scene,
        &mut Widgets,
        &mut DesktopAccess<'_>,
    ) -> std::result::Result<(), DesktopError>,
>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    X11,
    Wayland,
}

fn select(
    display: Option<&OsStr>,
    wayland: Option<&OsStr>,
    inherited: Option<&OsStr>,
) -> Option<Backend> {
    let assigned = |value: Option<&OsStr>| value.is_some_and(|value| !value.is_empty());
    if assigned(wayland) || assigned(inherited) {
        Some(Backend::Wayland)
    } else if assigned(display) {
        Some(Backend::X11)
    } else {
        None
    }
}

pub fn run() -> Result<()> {
    let (hub, handler) = crate::gallery_app::build()?;
    Ok(run_boxed(vec![hub], handler)?)
}

/// Private same-signature runner comparison for independent Linux consumers.
pub fn run_desktop_windows(
    windows: Vec<WidgetWindow>,
    on_event: impl FnMut(
        DesktopEvent,
        &mut Scene,
        &mut Widgets,
        &mut DesktopAccess<'_>,
    ) -> std::result::Result<(), DesktopError>
    + 'static,
) -> std::result::Result<(), SceneAppError> {
    run_boxed(windows, Box::new(on_event))
}

fn run_boxed(
    windows: Vec<WidgetWindow>,
    on_event: DesktopHandler,
) -> std::result::Result<(), SceneAppError> {
    let startup = NativeDesktopHost::initial_windows(windows, on_event)?;
    match select(
        env::var_os("DISPLAY").as_deref(),
        env::var_os("WAYLAND_DISPLAY").as_deref(),
        env::var_os("WAYLAND_SOCKET").as_deref(),
    ) {
        // Never silently fall back to XWayland after a native Wayland error.
        Some(Backend::Wayland) => crate::wayland::run_desktop(startup),
        Some(Backend::X11) => crate::x11::run_desktop(startup),
        None => Err("Gallery requires a native X11 or Wayland session".into()),
    }
    .map_err(|error| match error.downcast::<SceneAppError>() {
        Ok(error) => *error,
        Err(error) => SceneAppError::EventLoop(error),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_wayland_wins_when_both_displays_are_advertised() {
        let x11 = Some(OsStr::new(":4"));
        let wayland = Some(OsStr::new("wayland-1"));
        let inherited = Some(OsStr::new("3"));
        assert_eq!(select(x11, wayland, None), Some(Backend::Wayland));
        assert_eq!(select(x11, None, inherited), Some(Backend::Wayland));
        assert_eq!(select(None, None, inherited), Some(Backend::Wayland));
        assert_eq!(select(x11, Some(OsStr::new("")), None), Some(Backend::X11));
        assert_eq!(select(None, None, None), None);
    }
}
