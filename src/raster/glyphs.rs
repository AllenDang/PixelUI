//! Composite cached straight-color glyph images without visiting clipped pixels.
use super::{Canvas, ExtentPx, Pixel, RectPx, Rgba};
use crate::scene::PointPx;

pub(crate) enum GlyphPixels<'a> {
    // Swash uses the mask byte as alpha, replacing (not multiplying) the base alpha.
    Coverage { samples: &'a [u8], color: Rgba },
    StraightRgba(&'a [u8]),
}

impl Canvas<'_> {
    pub(crate) fn composite_glyph(
        &mut self,
        origin: PointPx,
        extent: ExtentPx,
        pixels: GlyphPixels<'_>,
        clip: RectPx,
    ) {
        let Ok(width) = i32::try_from(extent.width) else {
            return;
        };
        let Ok(height) = i32::try_from(extent.height) else {
            return;
        };
        let area = RectPx {
            left: origin.x,
            top: origin.y,
            right: origin.x.saturating_add(width),
            bottom: origin.y.saturating_add(height),
        };
        let Some(draw) = area
            .intersect(clip)
            .and_then(|r| r.intersect(self.layout.bounds))
        else {
            return;
        };
        let (data, bpp) = match pixels {
            GlyphPixels::Coverage { samples, .. } => (samples, 1),
            GlyphPixels::StraightRgba(samples) => (samples, 4),
        };
        let Some(stride) = (width as usize).checked_mul(bpp) else {
            return;
        };
        if stride.checked_mul(height as usize) != Some(data.len()) {
            return;
        }
        let start = draw.top.abs_diff(area.top) as usize * stride
            + draw.left.abs_diff(area.left) as usize * bpp;
        let bytes = draw.right.abs_diff(draw.left) as usize * bpp;
        for (n, y) in (draw.top..draw.bottom).enumerate() {
            let offset = start + n * stride;
            let row = &data[offset..offset + bytes];
            let dest = &mut self.pixels[self.layout.span(y, draw)];
            match pixels {
                GlyphPixels::Coverage { color, .. } => {
                    for (pixel, &alpha) in dest.iter_mut().zip(row) {
                        blend(pixel, Rgba { alpha, ..color });
                    }
                }
                GlyphPixels::StraightRgba(_) => {
                    for (pixel, &[red, green, blue, alpha]) in
                        dest.iter_mut().zip(row.as_chunks::<4>().0)
                    {
                        blend(
                            pixel,
                            Rgba {
                                red,
                                green,
                                blue,
                                alpha,
                            },
                        );
                    }
                }
            }
        }
    }
}

fn blend(dest: &mut Pixel, color: Rgba) {
    match color.alpha {
        0 => {}
        255 => *dest = Pixel::from_straight(color),
        _ => *dest = Pixel::from_straight(color).over(*dest),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipped_glyph_rows_match_one_pixel_fills_for_masks_and_color() {
        let canvas_extent = ExtentPx {
            width: 5,
            height: 6,
        };
        let glyph_extent = ExtentPx {
            width: 6,
            height: 5,
        };
        let origin = PointPx { x: -1, y: -2 };
        let clip = RectPx {
            left: 1,
            top: 0,
            right: 8,
            bottom: 4,
        };
        let mask: Vec<_> = [0, 1, 67, 144, 254, 255]
            .into_iter()
            .cycle()
            .take(30)
            .collect();
        let color = Rgba {
            red: 91,
            green: 189,
            blue: 34,
            alpha: 173,
        };
        let rgba: Vec<_> = mask
            .iter()
            .enumerate()
            .flat_map(|(i, &a)| [200, 87, 7 * i as u8, a])
            .collect();
        let under = Pixel::from_straight(color);
        for colored in [false, true] {
            let mut actual = [under; 42];
            let mut reference = actual;
            Canvas::new(&mut actual, canvas_extent, 7)
                .unwrap()
                .composite_glyph(
                    origin,
                    glyph_extent,
                    if colored {
                        GlyphPixels::StraightRgba(&rgba)
                    } else {
                        GlyphPixels::Coverage {
                            samples: &mask,
                            color,
                        }
                    },
                    clip,
                );
            let mut canvas = Canvas::new(&mut reference, canvas_extent, 7).unwrap();
            for (i, &alpha) in mask.iter().enumerate() {
                let x = origin.x + (i as i32 % glyph_extent.width as i32);
                let y = origin.y + (i as i32 / glyph_extent.width as i32);
                if clip.contains(PointPx { x, y }) {
                    let color = if colored {
                        Rgba {
                            red: rgba[4 * i],
                            green: rgba[4 * i + 1],
                            blue: rgba[4 * i + 2],
                            alpha,
                        }
                    } else {
                        Rgba { alpha, ..color }
                    };
                    canvas.fill(
                        RectPx {
                            left: x,
                            top: y,
                            right: x + 1,
                            bottom: y + 1,
                        },
                        color,
                    );
                }
            }
            assert_ne!(actual, [under; 42]);
            assert_eq!(actual, reference);
            let mut canvas = Canvas::new(&mut actual, canvas_extent, 7).unwrap();
            canvas.composite_glyph(
                origin,
                glyph_extent,
                GlyphPixels::StraightRgba(&rgba[..32]),
                clip,
            );
            assert_eq!(actual, reference);
        }
    }
}
