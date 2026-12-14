//! Standalone entry point for the same retained panel used by the Gallery.
#[path = "../../../examples/panels/desktop_scroll_grid.rs"]
pub mod panel;
#[path = "../../../examples/panels/panel_support.rs"]
pub mod panel_support;

pub use panel::{build, main};
