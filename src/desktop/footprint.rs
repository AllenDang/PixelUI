//! Opt-in trace for the single-window macOS footprint fixture (`perf-tools` only).

use std::sync::OnceLock;

use super::{ExtentPx, WindowEvent};
use winit::dpi::LogicalPosition;

pub(super) fn position() -> Option<LogicalPosition<i32>> {
    static POSITION: OnceLock<Option<LogicalPosition<i32>>> = OnceLock::new();
    *POSITION.get_or_init(|| {
        let at = std::env::var("PIXELUI_FOOTPRINT_AT").ok()?;
        let (x, y) = at.split_once(',')?;
        Some(LogicalPosition::new(x.parse().ok()?, y.parse().ok()?))
    })
}

pub(super) fn opened(presenter: &str) {
    if position().is_some() {
        eprintln!("probe presenter {presenter}");
    }
}

pub(super) fn event(event: &WindowEvent) {
    if position().is_none() {
        return;
    }
    match event {
        WindowEvent::Focused(value) => eprintln!("probe focus {value}"),
        WindowEvent::Occluded(value) => eprintln!("probe occluded {value}"),
        WindowEvent::MouseInput { .. }
        | WindowEvent::MouseWheel { .. }
        | WindowEvent::KeyboardInput { .. }
        | WindowEvent::Ime(_) => eprintln!("probe input"),
        _ => {}
    }
}

pub(super) fn submitted(extent: ExtentPx, scale: f64) {
    if position().is_some() {
        eprintln!("probe geometry {} {} {scale}", extent.width, extent.height);
        eprintln!("probe present");
    }
}
