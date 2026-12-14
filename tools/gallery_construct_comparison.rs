//! Cold construction probe for the unchanged public Gallery factories.
//! Stage in `examples/` alongside `gallery.rs`; build with the ordinary Gallery features.
#[path = "gallery.rs"]
pub mod gallery;

use std::{error::Error, hint::black_box, time::Instant};

fn main() -> Result<(), Box<dyn Error>> {
    let loops = std::env::args()
        .nth(1)
        .ok_or("expected loop count")?
        .parse::<u32>()?;
    let start = Instant::now();
    for _ in 0..loops {
        let _ = black_box(gallery::build()?);
        let _ = black_box(gallery::indicators::build()?);
        let _ = black_box(gallery::commands::build()?);
        let _ = black_box(gallery::calendar::build()?);
        let _ = black_box(gallery::color::build()?);
        let _ = black_box(gallery::text_editing::build()?);
        let _ = black_box(gallery::text_forms::build()?);
        let _ = black_box(gallery::navigation::build()?);
        let _ = black_box(gallery::table::build()?);
        let _ = black_box(gallery::outline::build()?);
        let _ = black_box(gallery::scroll_grid::build()?);
        let _ = black_box(gallery::pixel_canvas::build()?);
        let _ = black_box(gallery::services::build()?);
    }
    println!(
        "constructors={loops} elapsed-ns={}",
        start.elapsed().as_nanos()
    );
    Ok(())
}
