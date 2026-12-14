//! Offscreen Rust CPU blend comparison. Copy into an isolated tree's `examples/`
//! and build `--locked --release --example raster_pairs_comparison`.
use pixelui::{
    raster::{Canvas, ExtentPx, Pixel, Pixmap},
    scene::{RectPx, Rgba},
};
use std::{error::Error, hint::black_box, time::Instant};

const EXTENT: ExtentPx = ExtentPx {
    width: 824,
    height: 611,
};
const STRIDE: usize = 832;
const LIMIT: RectPx = RectPx {
    left: 13,
    top: 7,
    right: 811,
    bottom: 601,
};
const TILE: ExtentPx = ExtentPx {
    width: 347,
    height: 219,
};

fn color(seed: usize) -> Rgba {
    Rgba {
        red: seed.wrapping_mul(193) as u8,
        green: seed.wrapping_mul(187).rotate_right(5) as u8,
        blue: seed.wrapping_mul(103).rotate_right(12) as u8,
        alpha: match seed % 7 {
            0 => 0,
            1 => 255,
            _ => (seed % 254 + 1) as u8,
        },
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let mode = args.next().ok_or("expected fill or blit")?;
    let count: u32 = args.next().ok_or("expected iteration count")?.parse()?;
    if args.next().is_some() || count == 0 || !matches!(mode.as_str(), "fill" | "blit") {
        return Err("usage: raster_pairs_comparison (fill|blit) POSITIVE_ITERATIONS".into());
    }
    let source: Vec<_> = (0..TILE.width as usize * TILE.height as usize)
        .map(|i| Pixel::from_straight(color(i)))
        .collect();
    let tile = Pixmap::new(&source, TILE, TILE.width as usize)?;
    let base = Pixel::from_straight(Rgba {
        red: 245,
        green: 219,
        blue: 171,
        alpha: 131,
    });
    let mut pixels = vec![base; STRIDE * EXTENT.height as usize];
    let mut canvas = Canvas::new(&mut pixels, EXTENT, STRIDE)?;
    let start = Instant::now();
    for i in 0..count {
        let canvas = black_box(&mut canvas);
        let dx = (i % 23) as i32;
        let area = RectPx {
            left: dx - 13,
            top: (i % 29) as i32 - 16,
            right: 809 - dx,
            bottom: 592 + dx,
        };
        if mode == "fill" {
            canvas.fill(area, color(i as usize * 8369));
        } else {
            canvas.blit_nearest(&tile, area, LIMIT);
        }
    }
    let duration = start.elapsed().as_nanos();
    let digest = pixels.iter().fold(0xcbf2_9ce4_8422_2325u64, |hash, pixel| {
        (hash ^ u64::from(u32::from_be_bytes(pixel.rgba()))).wrapping_mul(0x100_0000_01b3)
    });
    println!("mode={mode} count={count} digest={digest:016x} elapsed-ns={duration}");
    Ok(())
}
