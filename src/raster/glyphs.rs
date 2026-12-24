//! Composite cached straight-color glyph images without visiting clipped pixels.
use super::{Canvas, ExtentPx, Pixel, RectPx, Rgba};
use crate::scene::PointPx;

pub(crate) enum GlyphPixels<'a> {
    // Swash uses the mask byte as alpha; optional opacity is applied separately.
    Coverage { samples: &'a [u8], color: Rgba },
    StudioCoverage { samples: &'a [u8], color: Rgba },
    StraightRgba(&'a [u8]),
}

/// Repeated solid runs of one ink, clipped to both the caller and the canvas.
pub(crate) struct SpanInk<'a> {
    pixels: &'a mut [Pixel],
    clip: RectPx,
    stride: usize,
    ink: Pixel,
    opaque: bool,
}

impl SpanInk<'_> {
    pub(crate) fn clip(&self) -> RectPx {
        self.clip
    }

    #[inline]
    pub(crate) fn fill(&mut self, left: i32, top: i32, right: i32, bottom: i32) {
        let left = left.max(self.clip.left);
        let right = right.min(self.clip.right);
        let top = top.max(self.clip.top);
        let bottom = bottom.min(self.clip.bottom);
        if left >= right || top >= bottom {
            return;
        }
        let width = (right - left) as usize;
        let left = left as usize;
        if self.opaque {
            for y in top..bottom {
                let start = y as usize * self.stride + left;
                self.pixels[start..start + width].fill(self.ink);
            }
        } else {
            for y in top..bottom {
                let start = y as usize * self.stride + left;
                for dest in &mut self.pixels[start..start + width] {
                    *dest = self.ink.over(*dest);
                }
            }
        }
    }
}

impl Canvas<'_> {
    pub(crate) fn span_ink(&mut self, clip: RectPx, ink: Rgba) -> Option<SpanInk<'_>> {
        if ink.alpha == 0 {
            return None;
        }
        Some(SpanInk {
            pixels: self.pixels,
            clip: clip.intersect(self.layout.bounds)?,
            stride: self.layout.stride,
            ink: Pixel::from_straight(ink),
            opaque: ink.alpha == 255,
        })
    }

    pub(crate) fn composite_glyph(
        &mut self,
        origin: PointPx,
        extent: ExtentPx,
        pixels: GlyphPixels<'_>,
        clip: RectPx,
        opacity: u8,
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
            GlyphPixels::Coverage { samples, .. } | GlyphPixels::StudioCoverage { samples, .. } => {
                (samples, 1)
            }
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
        let studio = matches!(pixels, GlyphPixels::StudioCoverage { .. });
        for (n, y) in (draw.top..draw.bottom).enumerate() {
            let offset = start + n * stride;
            let row = &data[offset..offset + bytes];
            let dest = &mut self.pixels[self.layout.span(y, draw)];
            match pixels {
                GlyphPixels::Coverage { color, .. } | GlyphPixels::StudioCoverage { color, .. } => {
                    for (pixel, &alpha) in dest.iter_mut().zip(row) {
                        // A short coverage ramp gives system strokes the firmer
                        // edge of the bitmap face without erasing small marks.
                        let alpha = if studio {
                            studio_coverage(alpha)
                        } else {
                            alpha
                        };
                        blend(
                            pixel,
                            Rgba {
                                alpha: modulate(alpha, opacity),
                                ..color
                            },
                        );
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
                                alpha: modulate(alpha, opacity),
                            },
                        );
                    }
                }
            }
        }
    }
}

fn studio_coverage(alpha: u8) -> u8 {
    match alpha {
        0..=15 => 0,
        16..=52 => 64,
        53..=96 => 128,
        97..=160 => 192,
        _ => 255,
    }
}

fn modulate(alpha: u8, opacity: u8) -> u8 {
    if opacity == 255 {
        alpha
    } else {
        ((u16::from(alpha) * u16::from(opacity) + 127) / 255) as u8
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
    fn batched_spans_match_individual_fills_and_respect_padding() {
        let rect = |left, top, right, bottom| RectPx {
            left,
            top,
            right,
            bottom,
        };
        let bounds = rect(2, 1, 9, 5);
        let clip = rect(1, 2, 8, 6);
        let areas = [rect(-4, -2, 6, 3), rect(4, 2, 20, 4), rect(5, 3, 7, 8)];
        for alpha in [0, 1, 128, 255] {
            let color = Rgba {
                red: 223,
                green: 105,
                blue: 37,
                alpha,
            };
            let mut actual = [Pixel::TRANSPARENT; 13 * 7];
            let mut expected = actual;
            let extent = ExtentPx {
                width: 11,
                height: 7,
            };
            let mut canvas = Canvas::new(&mut actual, extent, 13).unwrap();
            canvas.layout.bounds = bounds;
            if let Some(mut ink) = canvas.span_ink(clip, color) {
                for r in areas {
                    ink.fill(r.left, r.top, r.right, r.bottom);
                }
            }
            let mut oracle = Canvas::new(&mut expected, extent, 13).unwrap();
            oracle.layout.bounds = bounds;
            for r in areas {
                if let Some(part) = r.intersect(clip) {
                    oracle.fill(part, color);
                }
            }
            assert_eq!(actual, expected);
        }

        let mut row = [Pixel::TRANSPARENT; 2];
        let extent = ExtentPx {
            width: 2,
            height: 1,
        };
        let mut canvas = Canvas::new(&mut row, extent, usize::MAX).unwrap();
        let ink = Rgba {
            red: 255,
            green: 255,
            blue: 255,
            alpha: 255,
        };
        canvas
            .span_ink(rect(0, 0, 2, 1), ink)
            .unwrap()
            .fill(1, 0, 2, 1);
        assert_eq!(row, [Pixel::TRANSPARENT, Pixel::from_straight(ink)]);
    }

    #[test]
    fn glyph_opacity_modulates_masks_and_color_images() {
        let extent = ExtentPx {
            width: 1,
            height: 1,
        };
        let origin = PointPx { x: 0, y: 0 };
        let clip = RectPx {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        };
        let color = Rgba {
            red: 255,
            green: 0,
            blue: 0,
            alpha: 128,
        };
        for glyph in [
            GlyphPixels::Coverage {
                samples: &[128],
                color,
            },
            GlyphPixels::StraightRgba(&[255, 0, 0, 128]),
        ] {
            let mut pixels = [Pixel::TRANSPARENT];
            Canvas::new(&mut pixels, extent, 1)
                .unwrap()
                .composite_glyph(origin, extent, glyph, clip, 128);
            assert_eq!(pixels[0].rgba(), [64, 0, 0, 64]);
        }
    }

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
                    255,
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
                255,
            );
            assert_eq!(actual, reference);
        }
    }
}
