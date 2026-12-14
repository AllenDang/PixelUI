#[cfg(feature = "widgets")]
#[path = "../examples/panels/s3_composite.rs"]
pub mod panel;
#[cfg(feature = "widgets")]
#[path = "../examples/panels/panel_support.rs"]
pub mod panel_support;
#[cfg(feature = "widgets")]
pub use panel::main;

#[cfg(not(feature = "widgets"))]
include!("../examples/minimal.rs");
