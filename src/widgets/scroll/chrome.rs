//! Shared physical scrollbar geometry and captured thumb drag.

use super::{ScrollAxis, ScrollPort, ScrollSizePx};
use crate::{
    raster::{Canvas, ExtentPx},
    scene::{PointPx, RectPx},
    widgets::{Theme, pixel},
};

#[derive(Clone, Copy)]
pub(in crate::widgets) struct ScrollGrab {
    axis: ScrollAxis,
    grab: i64,
}

#[derive(Clone, Copy)]
pub(in crate::widgets) struct ScrollTracks {
    pub(in crate::widgets) body: RectPx,
    pub(in crate::widgets) size: ScrollSizePx,
    pub(in crate::widgets) bars: [Option<Bar>; 2],
    min_thumb: u32,
}

impl ScrollTracks {
    pub(in crate::widgets) fn new(
        bounds: RectPx,
        content_width: u64,
        content_height: u64,
        scale: f64,
    ) -> Self {
        let (tracks, ()) = Self::fit(bounds, scale, |_| {
            Ok::<_, std::convert::Infallible>(((), [content_width, content_height]))
        })
        .unwrap();
        tracks
    }

    /// Resolve the two bars together. A responsive measurement sees the body
    /// that remains, not the full outer size. At most two tracks can appear.
    pub(in crate::widgets) fn fit<T, E>(
        bounds: RectPx,
        scale: f64,
        mut measure: impl FnMut(ExtentPx) -> Result<(T, [u64; 2]), E>,
    ) -> Result<(Self, T), E> {
        let full_width = bounds.right.abs_diff(bounds.left);
        let full_height = bounds.bottom.abs_diff(bounds.top);
        let thickness = (7 * pixel::unit(scale)) as u32;
        let side = thickness.min(full_width.saturating_sub(1));
        let base = thickness.min(full_height.saturating_sub(1));
        let mut viewport = ExtentPx {
            width: full_width,
            height: full_height,
        };
        let (data, [content_width, content_height]) = loop {
            let (data, [width, height]) = measure(viewport)?;
            let next = ExtentPx {
                width: if height > u64::from(viewport.height) {
                    full_width - side
                } else {
                    viewport.width
                },
                height: if width > u64::from(viewport.width) {
                    full_height - base
                } else {
                    viewport.height
                },
            };
            if next == viewport {
                break (data, [width, height]);
            }
            viewport = next;
        };
        let ExtentPx { width, height } = viewport;
        let right = pixel::edge(i64::from(bounds.left) + i64::from(width));
        let bottom = pixel::edge(i64::from(bounds.top) + i64::from(height));
        let body = RectPx {
            right,
            bottom,
            ..bounds
        };
        let bars = [
            (width != full_width).then_some(Bar {
                axis: ScrollAxis::Vertical,
                rect: RectPx {
                    left: right,
                    right: bounds.right,
                    ..body
                },
            }),
            (height != full_height).then_some(Bar {
                axis: ScrollAxis::Horizontal,
                rect: RectPx {
                    top: bottom,
                    bottom: bounds.bottom,
                    ..body
                },
            }),
        ];
        let size = ScrollSizePx {
            viewport,
            content_width,
            content_height,
        };
        Ok((
            Self {
                body,
                size,
                bars,
                min_thumb: thickness.saturating_mul(2),
            },
            data,
        ))
    }

    pub(in crate::widgets) fn press(
        &self,
        port: &mut ScrollPort,
        point: PointPx,
    ) -> Option<(ScrollGrab, bool)> {
        let bar = self
            .bars
            .iter()
            .flatten()
            .find(|bar| bar.rect.contains(point))?;
        let thumb = port.thumb(bar.axis, self.size, bar.length(), self.min_thumb)?;
        let along = bar.along(point);
        let span = i64::from(thumb.start)..i64::from(thumb.start + thumb.length);
        let grab = if span.contains(&along) {
            along - span.start
        } else {
            i64::from(thumb.length / 2)
        };
        let moved = !span.contains(&along)
            && port.drag_thumb(
                bar.axis,
                self.size,
                bar.length(),
                self.min_thumb,
                along - grab,
            );
        Some((
            ScrollGrab {
                axis: bar.axis,
                grab,
            },
            moved,
        ))
    }

    pub(in crate::widgets) fn drag(
        &self,
        port: &mut ScrollPort,
        point: PointPx,
        state: ScrollGrab,
    ) -> bool {
        self.bars
            .iter()
            .flatten()
            .find(|bar| bar.axis == state.axis)
            .is_some_and(|bar| {
                port.drag_thumb(
                    state.axis,
                    self.size,
                    bar.length(),
                    self.min_thumb,
                    bar.along(point) - state.grab,
                )
            })
    }

    pub(in crate::widgets) fn paint(
        &self,
        port: &ScrollPort,
        canvas: &mut Canvas<'_>,
        clip: RectPx,
        scale: f64,
        theme: Theme,
    ) {
        let grid = pixel::unit(scale);
        for bar in self.bars.iter().flatten() {
            pixel::stipple(canvas, bar.rect, clip, grid, [theme.surface, theme.track]);
            if let Some(thumb) = port.thumb(bar.axis, self.size, bar.length(), self.min_thumb) {
                pixel::plate(
                    canvas,
                    bar.thumb_rect(thumb),
                    clip,
                    theme.pressed,
                    grid,
                    false,
                );
            }
        }
    }
}

#[derive(Clone, Copy)]
pub(in crate::widgets) struct Bar {
    pub(in crate::widgets) axis: ScrollAxis,
    pub(in crate::widgets) rect: RectPx,
}

impl Bar {
    fn length(&self) -> u32 {
        match self.axis {
            ScrollAxis::Horizontal => self.rect.right.abs_diff(self.rect.left),
            ScrollAxis::Vertical => self.rect.bottom.abs_diff(self.rect.top),
        }
    }

    fn along(&self, p: PointPx) -> i64 {
        match self.axis {
            ScrollAxis::Horizontal => i64::from(p.x) - i64::from(self.rect.left),
            ScrollAxis::Vertical => i64::from(p.y) - i64::from(self.rect.top),
        }
    }

    fn thumb_rect(&self, thumb: super::ScrollThumbPx) -> RectPx {
        let end = thumb.start + thumb.length;
        match self.axis {
            ScrollAxis::Horizontal => RectPx {
                left: pixel::edge(i64::from(self.rect.left) + i64::from(thumb.start)),
                right: pixel::edge(i64::from(self.rect.left) + i64::from(end)),
                ..self.rect
            },
            ScrollAxis::Vertical => RectPx {
                top: pixel::edge(i64::from(self.rect.top) + i64::from(thumb.start)),
                bottom: pixel::edge(i64::from(self.rect.top) + i64::from(end)),
                ..self.rect
            },
        }
    }
}
