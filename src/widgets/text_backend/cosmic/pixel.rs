//! Cached binary system glyphs. Shaping and advances stay in cosmic-text.

use std::collections::{HashMap, VecDeque};

use cosmic_text::{CacheKey, LayoutGlyph, Placement, SubpixelBin, SwashContent, SwashImage};

use super::{GlyphPaint, from_color};
use crate::scene::{PointPx, Rgba};

const ENTRIES: usize = 4096;
const SPAN_BYTES: usize = 1024 * 1024;
const COVERAGE: u8 = 112;

#[cfg(test)]
#[path = "pixel/tests.rs"]
mod tests;

/// Snap to the same logical dots as the native Latin strike at integer DPI.
/// Fractional DPI uses device pixels rather than unevenly sized dots.
pub(in crate::widgets) fn dot(scale: f64) -> i32 {
    let integer = scale.round();
    if (1. ..=8.).contains(&integer) && (scale - integer).abs() < 0.001 {
        integer as i32
    } else {
        1
    }
}

struct CachedGlyph {
    glyph: Glyph,
    reused: bool,
}

#[derive(Default)]
pub(super) struct GlyphCache {
    glyphs: HashMap<CacheKey, CachedGlyph>,
    fifo: VecDeque<CacheKey>,
    bytes: usize,
    #[cfg(test)]
    pub(super) misses: usize,
    #[cfg(test)]
    pub(super) evictions: usize,
}

impl GlyphCache {
    fn get(&mut self, key: &CacheKey) -> Option<&Glyph> {
        let entry = self.glyphs.get_mut(key)?;
        entry.reused = true;
        Some(&entry.glyph)
    }

    fn evict(&mut self) {
        use std::collections::hash_map::Entry;

        // Prefer glyphs that appeared only once. Give a reused glyph one extra
        // turn, but cap the search even if the entire queue has been reused.
        const PROBES: usize = 32;
        for probe in 0..PROBES {
            let oldest = self.fifo.pop_front().expect("nonempty glyph cache");
            let Entry::Occupied(mut entry) = self.glyphs.entry(oldest) else {
                unreachable!("glyph queue must match cache entries")
            };
            if probe + 1 < PROBES && std::mem::take(&mut entry.get_mut().reused) {
                self.fifo.push_back(oldest);
                continue;
            }
            self.bytes -= entry.remove().glyph.span_bytes();
            #[cfg(test)]
            {
                self.evictions += 1;
            }
            break;
        }
    }

    fn insert(&mut self, key: CacheKey, glyph: Glyph) {
        let bytes = glyph.span_bytes();
        if bytes > SPAN_BYTES {
            return;
        }
        while self.fifo.len() >= ENTRIES || self.bytes + bytes > SPAN_BYTES {
            self.evict();
        }
        self.glyphs.insert(
            key,
            CachedGlyph {
                glyph,
                reused: false,
            },
        );
        self.fifo.push_back(key);
        self.bytes += bytes;
    }

    #[cfg(test)]
    pub(super) fn usage(&self) -> (usize, usize) {
        (self.glyphs.len(), self.bytes)
    }
}

struct Span {
    x0: u16,
    x1: u16,
    y: u16,
}

enum Glyph {
    Mask {
        offset: PointPx,
        width: u16,
        spans: Box<[Span]>,
    },
    Smooth,
    Empty,
}

struct SplitStem {
    // Desired dot in glyph coordinates after shifting the outline half a dot right.
    x: i64,
    y: i64,
    rows: usize,
}

impl SplitStem {
    fn find(image: &SwashImage) -> Option<Self> {
        let Placement {
            left,
            top,
            width,
            height,
        } = image.placement;
        // Look only at small, roughly square glyphs. This covers UI Han glyphs
        // without shifting narrow Latin stems or most joining-script glyphs.
        if image.content != SwashContent::Mask
            || !(8..=18).contains(&width)
            || !(8..=18).contains(&height)
            || width.abs_diff(height) > 4
            || (width * height) as usize != image.data.len()
        {
            return None;
        }
        let mut best = None;
        let width = width as usize;
        for x in 0..width - 1 {
            let mut rows = 0;
            for (y, row) in image.data.chunks_exact(width).enumerate() {
                let (a, b) = (row[x], row[x + 1]);
                // Two similar weak samples, with clear space to their sides, are
                // evidence for one shared stroke rather than two distinct strokes.
                let split = a.min(b) >= 72
                    && a.max(b) <= 146
                    && a.abs_diff(b) <= 46
                    && u16::from(a) + u16::from(b) >= 164
                    && (x == 0 || row[x - 1] < 55)
                    && row.get(x + 2).is_none_or(|&p| p < 55);
                rows = if split { rows + 1 } else { 0 };
                if rows >= 3 && best.as_ref().is_none_or(|stem: &Self| rows > stem.rows) {
                    best = Some(Self {
                        x: i64::from(left) + x as i64 + 1,
                        y: y as i64 + 1 - rows as i64 - i64::from(top),
                        rows,
                    });
                }
            }
        }
        best
    }

    fn centered_in(&self, image: &SwashImage) -> bool {
        let Placement {
            left,
            top,
            width,
            height,
        } = image.placement;
        if image.content != SwashContent::Mask
            || (width as usize).checked_mul(height as usize) != Some(image.data.len())
        {
            return false;
        }
        let x = self.x - i64::from(left);
        let sample = |x: i64, y: i64| {
            if (0..i64::from(width)).contains(&x) && (0..i64::from(height)).contains(&y) {
                image.data[y as usize * width as usize + x as usize]
            } else {
                0
            }
        };
        let y = self.y + i64::from(top);
        (y..y + self.rows as i64)
            .filter(|&row| {
                sample(x, row) >= COVERAGE
                    && sample(x - 1, row) < COVERAGE
                    && sample(x + 1, row) < COVERAGE
            })
            .count()
            >= self.rows.div_ceil(2) + 1
    }
}

fn rasterize(mut raster: impl FnMut(CacheKey) -> Option<SwashImage>, key: CacheKey) -> Glyph {
    let image = raster(key);
    if let Some(stem) = image.as_ref().and_then(SplitStem::find) {
        // Retry at most once, only on a cache miss. Translate the outline, not
        // an already-sampled mask, so the stem can land in one pixel column.
        let centered = raster(CacheKey {
            x_bin: SubpixelBin::Two,
            ..key
        });
        if centered
            .as_ref()
            .is_some_and(|candidate| stem.centered_in(candidate))
        {
            return Glyph::from_image(centered);
        }
    }
    Glyph::from_image(image)
}

impl Glyph {
    fn from_image(image: Option<SwashImage>) -> Self {
        let Some(image) = image else {
            return Self::Empty;
        };
        if image.content != SwashContent::Mask {
            return Self::Smooth;
        }
        let Placement {
            left,
            top,
            width,
            height,
        } = image.placement;
        if width == 0 || height == 0 {
            return Self::Empty;
        }
        if width > u16::MAX.into()
            || height > u16::MAX.into()
            || (width as usize).checked_mul(height as usize) != Some(image.data.len())
        {
            return Self::Smooth;
        }
        let mut spans = Vec::new();
        for (y, row) in image.data.chunks_exact(width as usize).enumerate() {
            let mut x = 0;
            while x < row.len() {
                if row[x] < COVERAGE {
                    x += 1;
                    continue;
                }
                let first = x;
                while x < row.len() && row[x] >= COVERAGE {
                    x += 1;
                }
                spans.push(Span {
                    x0: first as u16,
                    x1: x as u16,
                    y: y as u16,
                });
            }
        }
        if spans.is_empty() {
            // Very small marks can cover less than half of any dot. Keep their
            // strongest dot without promoting the faint fringes of normal strokes.
            let Some((index, _)) = image
                .data
                .iter()
                .copied()
                .enumerate()
                .max_by_key(|&(_, p)| p)
                .filter(|&(_, peak)| peak >= 32)
            else {
                return Self::Empty;
            };
            let x = (index % width as usize) as u16;
            spans.push(Span {
                x0: x,
                x1: x + 1,
                y: (index / width as usize) as u16,
            });
        }
        Self::Mask {
            offset: PointPx {
                x: left,
                y: top.saturating_neg(),
            },
            width: width as u16,
            spans: spans.into_boxed_slice(),
        }
    }

    fn span_bytes(&self) -> usize {
        match self {
            Self::Mask { spans, .. } => size_of_val(&**spans),
            _ => 0,
        }
    }

    fn paint(&self, paint: &mut GlyphPaint<'_, '_>, origin: PointPx, dot: i32, ink: Rgba) {
        let Self::Mask {
            offset,
            width,
            spans,
        } = self
        else {
            return;
        };
        let x = paint
            .origin
            .x
            .saturating_add(origin.x.saturating_add(offset.x).saturating_mul(dot));
        // Skip horizontally rejected masks before preparing ink or visiting
        // spans. Use the raster extent, not the advance, to keep overhangs.
        if x >= paint.clip.right
            || (x < paint.clip.left && x.saturating_add(i32::from(*width) * dot) <= paint.clip.left)
        {
            return;
        }
        let y = paint
            .origin
            .y
            .saturating_add(origin.y.saturating_add(offset.y).saturating_mul(dot));
        let Some(mut ink) = paint.canvas.span_ink(paint.clip, ink) else {
            return;
        };
        let clip = ink.clip();
        let row_y = |row: u16| y.saturating_add(i32::from(row) * dot);
        let first = spans.partition_point(|span| row_y(span.y).saturating_add(dot) <= clip.top);
        for span in &spans[first..] {
            let top = row_y(span.y);
            if top >= clip.bottom {
                break;
            }
            ink.fill(
                x.saturating_add(i32::from(span.x0) * dot),
                top,
                x.saturating_add(i32::from(span.x1) * dot),
                top.saturating_add(dot),
            );
        }
    }
}

impl GlyphPaint<'_, '_> {
    pub(super) fn pixel_glyph(
        &mut self,
        cache: &mut GlyphCache,
        glyph: &LayoutGlyph,
        baseline: f32,
        dot: i32,
        color: cosmic_text::Color,
        opacity: u8,
    ) {
        if opacity == 0 {
            return;
        }
        let pitch = dot as f32;
        let origin = PointPx {
            x: ((glyph.x + glyph.font_size * glyph.x_offset) / pitch).round() as i32,
            y: ((baseline + glyph.y - glyph.font_size * glyph.y_offset) / pitch).round() as i32,
        };
        // The cache identity uses the logical size and a canonical phase. Any
        // corrective phase is chosen once, not from the current paint position.
        let (key, _, _) = CacheKey::new(
            glyph.font_id,
            glyph.glyph_id,
            (glyph.font_size / pitch).round().max(1.),
            (0., 0.),
            glyph.font_weight,
            glyph.cache_key_flags,
        );
        let ink = Rgba {
            alpha: opacity,
            ..from_color(color)
        };
        if let Some(bitmap) = cache.get(&key) {
            if matches!(bitmap, Glyph::Smooth) {
                self.glyph(glyph.physical((0., baseline), 1.), color, opacity);
            } else {
                bitmap.paint(self, origin, dot, ink);
            }
            return;
        }
        #[cfg(test)]
        {
            cache.misses += 1;
        }
        // Do not retain a second grayscale copy in Swash's regular image cache.
        let bitmap = rasterize(|key| self.cache.get_image_uncached(self.fonts, key), key);
        if matches!(bitmap, Glyph::Smooth) {
            // In particular, preserve original color emoji and their antialiasing.
            self.glyph(glyph.physical((0., baseline), 1.), color, opacity);
        } else {
            bitmap.paint(self, origin, dot, ink);
        }
        cache.insert(key, bitmap);
    }
}
