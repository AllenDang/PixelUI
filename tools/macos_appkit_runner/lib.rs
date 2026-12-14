//! Disposable consumer-side routing experiment. All model types are identical
//! to the ordinary public library types; the shim changes one entry point only.
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(feature = "appkit")]
extern crate self as pixelui;
pub use retained_ui::*;

#[cfg(feature = "appkit")]
mod ax;
#[cfg(feature = "appkit")]
mod chooser;
#[cfg(feature = "appkit")]
mod clipboard;
#[cfg(feature = "appkit")]
mod drops;
#[cfg(feature = "appkit")]
mod quartz;
#[cfg(feature = "appkit")]
mod shell;
#[cfg(feature = "appkit")]
mod view;

#[cfg(feature = "lifecycle")]
mod text_accessibility;
#[cfg(feature = "lifecycle")]
pub mod text_geometry;

#[cfg(feature = "appkit")]
pub mod desktop {
    pub use retained_ui::desktop::*;

    use crate::{scene::Scene, widgets::Widgets};

    pub fn run_desktop_windows(
        windows: Vec<WidgetWindow>,
        on_event: impl FnMut(
            DesktopEvent,
            &mut Scene,
            &mut Widgets,
            &mut DesktopAccess<'_>,
        ) -> Result<(), DesktopError>
        + 'static,
    ) -> Result<(), SceneAppError> {
        let (host, frames) = NativeDesktopHost::appkit_windows(windows, Box::new(on_event))?;
        super::shell::run(host, frames)
    }
}
