//! Bounded cache for an unchanged rectangle when the native buffer always has age zero.

use crate::{raster::Canvas, scene::RectPx};

// Fits the 1080p pan-v1 sidebar but cannot retain a second frame. Optional on allocation failure.
const MAX_WORDS: usize = 2 * 1024 * 1024 / size_of::<u32>();
const MIN_WORDS: usize = 4096;

#[derive(Default)]
pub(super) struct DirectCache {
    region: Option<(RectPx, RectPx, f64)>, // viewport, cached rectangle, physical scale
    words: Vec<u32>,
}

impl DirectCache {
    /// Return the disjoint parts of the viewport still requiring paint.
    pub(super) fn restore(
        &self,
        canvas: &mut Canvas<'_>,
        viewport: RectPx,
        scale: f64,
        damage: Option<RectPx>,
    ) -> Option<[RectPx; 4]> {
        let (scope, area, old_scale) = self.region?;
        if scope != viewport
            || old_scale != scale
            || damage.is_some_and(|d| d.intersect(area).is_some())
        {
            return None;
        }
        canvas.restore_native(area, &self.words);
        Some(complement(viewport, area))
    }

    /// Cache a part of the already painted frame that was unaffected by the latest edit.
    pub(super) fn remember(
        &mut self,
        canvas: &Canvas<'_>,
        viewport: RectPx,
        scale: f64,
        damage: Option<RectPx>,
    ) {
        self.region = None;
        let Some(area) = damage.and_then(|damage| largest_strip(viewport, damage)) else {
            self.words.clear();
            return;
        };
        if canvas.remember_native(area, &mut self.words) {
            self.region = Some((viewport, area, scale));
        }
    }

    pub(super) fn release(&mut self) {
        *self = Self::default();
    }

    #[cfg(all(feature = "perf-tools", target_os = "macos"))]
    pub(super) fn resident_bytes(&self) -> usize {
        self.words.capacity() * size_of::<u32>()
    }
}

fn complement(outer: RectPx, inner: RectPx) -> [RectPx; 4] {
    [
        RectPx {
            bottom: inner.top,
            ..outer
        },
        RectPx {
            top: inner.bottom,
            ..outer
        },
        RectPx {
            top: inner.top,
            bottom: inner.bottom,
            right: inner.left,
            ..outer
        },
        RectPx {
            top: inner.top,
            bottom: inner.bottom,
            left: inner.right,
            ..outer
        },
    ]
}

fn largest_strip(viewport: RectPx, damage: RectPx) -> Option<RectPx> {
    let inner = viewport.intersect(damage)?;
    complement(viewport, inner)
        .into_iter()
        .filter_map(|mut rect| {
            let width = (rect.right.abs_diff(rect.left) as usize).min(MAX_WORDS);
            if width == 0 {
                return None;
            }
            let height = (rect.bottom.abs_diff(rect.top) as usize).min(MAX_WORDS / width);
            let size = width * height;
            if size < MIN_WORDS {
                return None;
            }
            rect.right = rect.left + width as i32;
            rect.bottom = rect.top + height as i32;
            Some((rect, size))
        })
        .max_by_key(|(_, size)| *size)
        .map(|(rect, _)| rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        raster::{ExtentPx, Rgb},
        scene::Rgba,
    };

    #[test]
    fn cache_copies_with_alpha_and_rejects_damage_scale_and_viewport_changes() {
        let extent = ExtentPx {
            width: 192,
            height: 100,
        };
        let viewport = extent.bounds().unwrap();
        let damage = RectPx {
            right: 120,
            ..viewport
        };
        let stable = RectPx {
            left: 120,
            ..viewport
        };
        assert_eq!(largest_strip(viewport, damage), Some(stable));
        let mut first = vec![0; 192 * 100];
        let mut cache = DirectCache::default();
        let fg = Rgba {
            red: 215,
            green: 101,
            blue: 77,
            alpha: 197,
        };
        let bg = Rgb {
            red: 75,
            green: 55,
            blue: 61,
        };
        let mut canvas = Canvas::new_native_words(&mut first, extent, 192).unwrap();
        canvas.fill(viewport, fg);
        cache.remember(&canvas, viewport, 1.25, Some(damage));
        canvas.finish_native_words(bg);

        let mut next = vec![0; 192 * 100];
        let mut canvas = Canvas::new_native_words(&mut next, extent, 192).unwrap();
        assert!(cache.restore(&mut canvas, viewport, 1., None).is_none());
        assert!(
            cache
                .restore(&mut canvas, viewport, 1.25, Some(stable))
                .is_none()
        );
        assert!(cache.restore(&mut canvas, damage, 1.25, None).is_none());
        for part in cache
            .restore(&mut canvas, viewport, 1.25, Some(damage))
            .unwrap()
        {
            canvas.fill(part, fg);
        }
        canvas.finish_native_words(bg);
        assert_eq!(first, next);
        cache.release();
        assert!(cache.words.is_empty());
    }

    #[test]
    fn cached_strip_is_bounded_and_nonoverlapping_at_both_pinned_sizes() {
        for width in [1920, 3840] {
            let viewport = RectPx {
                left: 0,
                top: 0,
                right: width,
                bottom: width * 9 / 16,
            };
            let damage = RectPx {
                right: width * 3 / 4,
                ..viewport
            };
            let stable = largest_strip(viewport, damage).unwrap();
            assert!(stable.intersect(damage).is_none());
            assert_eq!(stable.intersect(viewport), Some(stable));
            assert!(
                (stable.right.abs_diff(stable.left) * stable.bottom.abs_diff(stable.top)) as usize
                    <= MAX_WORDS
            );
            assert!(largest_strip(viewport, viewport).is_none());
        }
    }
}
