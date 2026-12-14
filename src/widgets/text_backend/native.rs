//! Shared native CPU layout/raster integration without platform objects in widgets.

#[cfg(target_os = "macos")]
use pixelui_core_text::{Flow, Layout, Line, Raster};
#[cfg(target_os = "linux")]
use pixelui_pango_text::{Flow, Layout, Line, Raster};

use crate::{
    raster::Canvas,
    scene::{RectPx, Rgba},
    widgets::{LabelAlign, LabelLayout, LabelOverflow},
};

pub(in crate::widgets) struct FontEngine {
    raster: Option<Raster>,
    #[cfg(test)]
    label_metrics: (usize, f32),
}

impl FontEngine {
    pub(in crate::widgets) fn new() -> Self {
        Self {
            raster: None,
            #[cfg(test)]
            label_metrics: (0, 0.),
        }
    }

    #[cfg(target_os = "macos")]
    pub(in crate::widgets) fn trim_raster_cache(&mut self) {
        self.raster = None;
    }

    #[cfg(test)]
    pub(in crate::widgets) fn label_metrics(&self) -> (usize, f32) {
        self.label_metrics
    }

    pub(in crate::widgets) fn draw_label(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        area: RectPx,
        clip: RectPx,
        style: (f32, Rgba, bool),
        format: LabelLayout,
    ) {
        let size = style.0.clamp(1., 512.);
        let pitch = size * 1.22;
        let width = area.right.abs_diff(area.left) as f32;
        let flow = match format.overflow {
            LabelOverflow::Wrap => Flow::Wrap(width),
            LabelOverflow::Ellipsis => Flow::Ellipsis(width),
            _ => Flow::Unbounded,
        };
        let Some(page) = Layout::new(text, size, pitch, flow) else {
            return;
        };
        #[cfg(test)]
        {
            self.label_metrics = (page.lines().len(), page.extent().0);
        }
        let top = area.top as f32
            + if matches!(flow, Flow::Wrap(_)) {
                0.
            } else {
                ((area.bottom.abs_diff(area.top) as f32 - pitch.ceil()).max(0.) / 2.).floor()
            };
        for (row, line) in page.lines().iter().enumerate() {
            let y = top + row as f32 * pitch;
            if y - size >= clip.bottom as f32 {
                break;
            }
            if y + pitch + size < clip.top as f32 {
                continue;
            }
            let spare = (width - line.advance()).max(0.);
            let x = area.left as f32
                + match format.align {
                    LabelAlign::Left => 0.,
                    LabelAlign::Center => (spare / 2.).floor(),
                    LabelAlign::Right => spare.floor(),
                };
            self.line(canvas, line, clip, (x, y), (pitch, size), style.1);
        }
    }

    fn line(
        &mut self,
        canvas: &mut Canvas<'_>,
        line: &Line,
        clip: RectPx,
        origin: (f32, f32),
        (pitch, size): (f32, f32),
        color: Rgba,
    ) {
        let (x, y) = origin;
        let Some(ink) = (RectPx {
            left: (x - size).floor() as i32,
            top: (y - size).floor() as i32,
            right: (x + line.advance() + size).ceil() as i32,
            bottom: (y + pitch + size).ceil() as i32,
        })
        .intersect(clip) else {
            return;
        };
        if self.raster.is_none() {
            self.raster = Raster::new();
        }
        let Some(raster) = &mut self.raster else {
            return;
        };
        // Bound scratch independently of viewport, document length and native scale.
        let mut top = ink.top;
        while top < ink.bottom {
            let bottom = top.saturating_add(Raster::HEIGHT as i32).min(ink.bottom);
            let mut left = ink.left;
            while left < ink.right {
                let right = left.saturating_add(Raster::WIDTH as i32).min(ink.right);
                if let Some(pixels) = raster.draw(
                    line,
                    (x - left as f32, y + line.baseline() - top as f32),
                    [color.red, color.green, color.blue, color.alpha],
                ) {
                    canvas.composite_text_tile(
                        RectPx {
                            left,
                            top,
                            right,
                            bottom,
                        },
                        pixels,
                        Raster::STRIDE,
                        Raster::CHANNELS,
                    );
                }
                left = right;
            }
            top = bottom;
        }
    }
}

#[cfg(feature = "text-widgets")]
mod editing {
    use super::{Flow, FontEngine, Layout, RectPx};
    use crate::{
        raster::Canvas,
        widgets::{pixel, text_backend::EditorInk},
    };

    pub(in crate::widgets) struct EditorText {
        layout: Option<Layout>,
        shaped: String,
        metrics: Option<(f32, f32, Option<f32>)>,
    }

    impl EditorText {
        pub(in crate::widgets) fn new(_engine: &mut FontEngine) -> Self {
            Self {
                layout: None,
                shaped: String::new(),
                metrics: None,
            }
        }

        pub(in crate::widgets) fn shape(
            &mut self,
            _engine: &mut FontEngine,
            projection: &mut String,
            size: f32,
            height: f32,
            width: Option<f32>,
        ) {
            let metrics = Some((size, height, width));
            if self.metrics == metrics && self.shaped == *projection {
                return;
            }
            if self.shaped != *projection {
                std::mem::swap(&mut self.shaped, projection);
            }
            self.layout = Layout::new(
                &self.shaped,
                size,
                height,
                width.map_or(Flow::Unbounded, Flow::Wrap),
            );
            self.metrics = metrics;
        }

        #[cfg(test)]
        pub(in crate::widgets) fn projected(&self) -> &str {
            &self.shaped
        }

        pub(in crate::widgets) fn extent(&self) -> (f32, f32) {
            self.layout.as_ref().map_or((0., 0.), Layout::extent)
        }

        pub(in crate::widgets) fn caret(&self, byte: usize) -> Option<RectPx> {
            let page = self.layout.as_ref()?;
            let (row, x) = page.caret(byte)?;
            let left = x.round() as i32;
            Some(RectPx {
                left,
                right: left.saturating_add(1),
                top: (row as f32 * page.pitch()).round() as i32,
                bottom: ((row + 1) as f32 * page.pitch()).round() as i32,
            })
        }

        #[cfg(all(target_os = "macos", feature = "macos-native-shell-experiment"))]
        pub(in crate::widgets) fn first_fragment(
            &self,
            requested: crate::text::Utf16Range,
        ) -> Option<(RectPx, crate::text::Utf16Range)> {
            let end = requested.location.checked_add(requested.length)?;
            let page = self.layout.as_ref()?;
            let fragment = page.first_fragment(requested.location..end)?;
            let zero_width = fragment.horizontal.is_empty();
            let left = if zero_width {
                fragment.horizontal.start.round() as i32
            } else {
                fragment.horizontal.start.floor() as i32
            };
            let right = if zero_width {
                left
            } else {
                fragment.horizontal.end.ceil() as i32
            };
            Some((
                RectPx {
                    left,
                    right,
                    top: (fragment.row as f32 * page.pitch()).round() as i32,
                    bottom: ((fragment.row + 1) as f32 * page.pitch()).round() as i32,
                },
                crate::text::Utf16Range {
                    location: fragment.units.start,
                    length: fragment.units.len(),
                },
            ))
        }

        pub(in crate::widgets) fn hit(&self, x: f32, y: f32) -> Option<usize> {
            self.layout.as_ref()?.hit(x, y)
        }

        pub(in crate::widgets) fn draw(
            &self,
            canvas: &mut Canvas<'_>,
            engine: &mut FontEngine,
            ink: EditorInk,
        ) {
            let Some(page) = &self.layout else {
                return;
            };
            let start = ((ink.viewport.top as f32 - ink.origin.y as f32 - ink.font_size)
                / page.pitch()) as usize;
            for (index, line) in page.lines().iter().enumerate().skip(start) {
                let y = ink.origin.y as f32 + index as f32 * page.pitch();
                if y - ink.font_size >= ink.viewport.bottom as f32 {
                    break;
                }
                let top = y.round() as i32;
                let bottom = (y + page.pitch()).round() as i32;
                let mut span = |range: crate::text::ByteRange, top, color| {
                    page.highlight(index, range.start..range.end, |left, right| {
                        pixel::fill(
                            canvas,
                            RectPx {
                                left: ink.origin.x.saturating_add(left.floor() as i32),
                                right: ink.origin.x.saturating_add(right.ceil() as i32),
                                top,
                                bottom,
                            },
                            ink.clip,
                            color,
                        );
                    });
                };
                if let Some((range, color)) = ink.selection {
                    span(range, top, color);
                }
                span(ink.mark.0, bottom.saturating_sub(1), ink.mark.1);
                engine.line(
                    canvas,
                    line,
                    ink.clip,
                    (ink.origin.x as f32, y),
                    (page.pitch(), ink.font_size),
                    ink.text,
                );
            }
        }
    }
}

#[cfg(feature = "text-widgets")]
pub(in crate::widgets) use editing::EditorText;
