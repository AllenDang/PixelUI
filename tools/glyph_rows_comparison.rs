//! Diagnostic child of the portable text backend; stage as `cosmic/benchmark.rs`.

use super::*;
use crate::raster::Pixel;
use std::{hint::black_box, time::Instant};

#[test]
fn warm_glyph_raster_comparison() {
    let mut engine = FontEngine::new();
    let mut buffer = Buffer::new(&mut engine.fonts, Metrics::new(20., 24.));
    buffer.set_metrics_and_size(Metrics::new(20., 24.), Some(600.), None);
    buffer.set_text(
        &"前橋後 입력 日本語 😀 سلام é אבג file-name 012345 ".repeat(12),
        &Attrs::new(),
        Shaping::Advanced,
        None,
    );
    buffer.shape_until_scroll(&mut engine.fonts, false);
    let extent = ExtentPx {
        width: 600,
        height: 320,
    };
    let foreground = Color::rgb(112, 195, 98);
    let mut frame = |bulk: bool, clip, iterations| {
        let mut output = vec![Pixel::TRANSPARENT; 600 * 320];
        let start = Instant::now();
        for _ in 0..iterations {
            let mut canvas = Canvas::new(black_box(&mut output), extent, 600).unwrap();
            canvas.clear(clip);
            if bulk {
                buffer.shape_until_scroll(&mut engine.fonts, false);
                let mut paint = GlyphPaint {
                    canvas: &mut canvas,
                    fonts: &mut engine.fonts,
                    cache: &mut engine.cache,
                    clip,
                    origin: PointPx { x: 0, y: 0 },
                };
                for run in buffer.layout_runs() {
                    for glyph in run.glyphs {
                        paint.glyph(
                            glyph.physical((0., run.line_y), 1.),
                            glyph.color_opt.unwrap_or(foreground),
                        );
                    }
                    render_decoration(&mut paint, &run, foreground);
                }
            } else {
                buffer.draw(
                    &mut engine.fonts,
                    &mut engine.cache,
                    foreground,
                    |x, y, w, h, color| {
                        if let Some(rect) = (RectPx {
                            left: x,
                            top: y,
                            right: x + w as i32,
                            bottom: y + h as i32,
                        })
                        .intersect(clip)
                        {
                            canvas.fill(rect, from_color(color));
                        }
                    },
                );
            }
        }
        (start.elapsed().as_nanos(), output)
    };
    for (mode, clip) in [
        (
            "full",
            RectPx {
                left: 0,
                top: 0,
                right: 600,
                bottom: 320,
            },
        ),
        (
            "narrow",
            RectPx {
                left: 70,
                top: 0,
                right: 110,
                bottom: 320,
            },
        ),
    ] {
        assert_eq!(frame(false, clip, 1).1, frame(true, clip, 1).1);
        for run in 0..7 {
            let mut elapsed = [0; 2];
            for bulk in [run % 2 == 0, run % 2 != 0] {
                let (ns, output) = frame(bulk, clip, 250);
                black_box(output);
                elapsed[usize::from(bulk)] = ns;
            }
            println!(
                "{mode} run={run} old-ns={} row-ns={}",
                elapsed[0], elapsed[1]
            );
        }
    }
}
