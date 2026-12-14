//! Unshipped retained Gallery frame comparison. Stage beside `gallery.rs` and
//! build with the tested native frame features, without creating any windows.
#[path = "gallery.rs"]
pub mod gallery;

use pixelui::{desktop::NativeWidgetFrame, raster::ExtentPx, scene::RectPx};
use std::{
    error::Error,
    hash::{DefaultHasher, Hash, Hasher},
    hint::black_box,
    time::Instant,
};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [mode, extent, repeats] = args.as_slice() else {
        return Err("expected full|clip 1080p|4k REPEATS".into());
    };
    let (width, height) = match extent.as_str() {
        "1080p" => (1920, 1080),
        "4k" => (3840, 2160),
        _ => return Err("expected 1080p or 4k".into()),
    };
    let extent = ExtentPx { width, height };
    let viewport = RectPx {
        left: 0,
        top: 0,
        right: i32::try_from(width)?,
        bottom: i32::try_from(height)?,
    };
    let damage = match mode.as_str() {
        "full" => viewport,
        "clip" => RectPx {
            left: 45,
            top: 35,
            right: 265,
            bottom: 155,
        },
        _ => return Err("expected full or clip".into()),
    };
    let repeats: usize = repeats.parse()?;
    if repeats == 0 {
        return Err("expected a nonzero repeat count".into());
    }
    let mut hash = DefaultHasher::new();
    for panel in [
        gallery::indicators::build()?.0,
        gallery::text_forms::build()?.0,
        gallery::pixel_canvas::build()?.0,
    ] {
        let mut frame = NativeWidgetFrame::new(panel)?;
        frame.resize(extent, 1.25)?;
        let mut expected = DefaultHasher::new();
        frame.submit(None, |size, words, area| {
            assert_eq!((size, area), (extent, viewport));
            words.hash(&mut expected);
            Ok(())
        })?;
        let start = Instant::now();
        let mut count = 0;
        for _ in 0..repeats {
            frame.submit(Some(damage), |size, words, area| {
                assert_eq!((size, area), (extent, damage));
                black_box(words);
                count += 1;
                Ok(())
            })?;
        }
        let elapsed = start.elapsed();
        assert_eq!(count, repeats);
        frame.submit(Some(damage), |_, words, _| {
            let mut actual = DefaultHasher::new();
            words.hash(&mut actual);
            assert_eq!(actual.finish(), expected.finish());
            actual.finish().hash(&mut hash);
            Ok(())
        })?;
        println!("{} {} ns", frame.options().title, elapsed.as_nanos());
    }
    println!("digest={:016x}", hash.finish());
    Ok(())
}
