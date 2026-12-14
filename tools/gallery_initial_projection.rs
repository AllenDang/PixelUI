//! Unshipped comparison probe. Stage as `examples/gallery_initial_projection.rs`
//! beside `gallery.rs` and build with `--locked --release` and the tested native
//! shell features (e.g. `macos-native-shell-experiment`). No window is mapped.
#[path = "gallery.rs"]
pub mod gallery;

use pixelui::{desktop::NativeWidgetFrame, raster::ExtentPx, scene::RectPx};
use std::{
    error::Error,
    hash::{DefaultHasher, Hash, Hasher},
};

fn main() -> Result<(), Box<dyn Error>> {
    for window in [
        gallery::build()?.0,
        gallery::indicators::build()?.0,
        gallery::commands::build()?.0,
        gallery::calendar::build()?.0,
        gallery::color::build()?.0,
        gallery::text_editing::build()?.0,
        gallery::text_forms::build()?.0,
        gallery::navigation::build()?.0,
        gallery::table::build()?.0,
        gallery::outline::build()?.0,
        gallery::scroll_grid::build()?.0,
        gallery::pixel_canvas::build()?.0,
        gallery::services::build()?.0,
    ] {
        let mut frame = NativeWidgetFrame::new(window)?;
        let options = frame.options();
        let (title, width, height) = (options.title.clone(), options.width, options.height);
        for scale in [1., 1.25, 2.] {
            let extent = ExtentPx {
                width: (f64::from(width) * scale).round() as u32,
                height: (f64::from(height) * scale).round() as u32,
            };
            let viewport = RectPx {
                left: 0,
                top: 0,
                right: i32::try_from(extent.width)?,
                bottom: i32::try_from(extent.height)?,
            };
            frame.resize(extent, scale)?;
            let mut pixels = None;
            frame.submit(None, |actual, words, area| {
                if actual != extent
                    || area != viewport
                    || words.len() != extent.width as usize * extent.height as usize
                {
                    return Err("initial frame did not cover the full viewport".into());
                }
                let mut hash = DefaultHasher::new();
                words.hash(&mut hash);
                pixels = Some(hash.finish());
                Ok(())
            })?;
            let pixels = pixels.ok_or("initial frame was not submitted")?;
            let tree = frame.accessibility_tree().ok_or("no AX projection")?;
            let mut ax = DefaultHasher::new();
            format!("{tree:?}").hash(&mut ax);
            println!(
                "{title} {scale} {pixels:016x} {:016x} {}",
                ax.finish(),
                tree.nodes.len()
            );
        }
    }
    Ok(())
}
