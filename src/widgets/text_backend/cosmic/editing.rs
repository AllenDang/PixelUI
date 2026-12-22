//! Shaped editable text, in projected UTF-8 byte offsets and local physical pixels.

use cosmic_text::{Attrs, Buffer, Cursor, Metrics, Shaping, Wrap};

use super::super::EditorInk;
use super::{FontEngine, GlyphPaint, rgba};
use crate::{
    raster::Canvas,
    scene::{RectPx, Rgba},
    text::ByteRange,
    widgets::pixel,
};

pub(in crate::widgets) struct EditorText {
    buffer: Buffer,
    shaped: String,
    starts: Vec<usize>,
}

impl EditorText {
    pub(in crate::widgets) fn new(engine: &mut FontEngine) -> Self {
        Self {
            buffer: Buffer::new(&mut engine.fonts, Metrics::new(12., 16.)),
            shaped: String::new(),
            starts: vec![0],
        }
    }

    pub(in crate::widgets) fn shape(
        &mut self,
        engine: &mut FontEngine,
        projection: &mut String,
        size: f32,
        height: f32,
        width: Option<f32>,
    ) {
        let wrap = if width.is_some() {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        };
        self.buffer.set_wrap(wrap);
        self.buffer
            .set_metrics_and_size(Metrics::new(size, height), width, None);
        if self.shaped != *projection {
            std::mem::swap(&mut self.shaped, projection);
            self.buffer
                .set_text(&self.shaped, &Attrs::new(), Shaping::Advanced, None);
            self.starts.clear();
            let mut start = 0;
            for line in &self.buffer.lines {
                self.starts.push(start);
                start += line.text().len() + line.ending().as_str().len();
            }
        }
        self.buffer.shape_until_scroll(&mut engine.fonts, false);
    }

    #[cfg(test)]
    pub(in crate::widgets) fn projected(&self) -> &str {
        &self.shaped
    }

    pub(in crate::widgets) fn extent(&self) -> (f32, f32) {
        self.buffer
            .layout_runs()
            .fold((0., 0.), |(width, _), line| {
                (width.max(line.line_w), line.line_top + line.line_height)
            })
    }

    fn cursor(&self, byte: usize) -> Cursor {
        let line = self
            .starts
            .partition_point(|&start| start <= byte)
            .saturating_sub(1);
        Cursor::new(
            line,
            (byte - self.starts[line]).min(self.buffer.lines[line].text().len()),
        )
    }

    pub(in crate::widgets) fn caret(&self, byte: usize) -> Option<RectPx> {
        let cursor = self.cursor(byte);
        self.buffer
            .layout_runs()
            .filter(|r| r.line_i == cursor.line)
            .find_map(|run| {
                let x = run.cursor_position(&cursor)?.round() as i32;
                Some(RectPx {
                    left: x,
                    right: x.saturating_add(1),
                    top: run.line_top.round() as i32,
                    bottom: (run.line_top + run.line_height).round() as i32,
                })
            })
    }

    // Under the AppKit shell, query the same shaped runs used for highlights.

    pub(in crate::widgets) fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let cursor = self.buffer.hit(x, y)?;
        Some(self.starts[cursor.line] + cursor.index)
    }

    pub(in crate::widgets) fn draw(
        &self,
        canvas: &mut Canvas<'_>,
        engine: &mut FontEngine,
        ink: EditorInk,
    ) {
        let EditorInk {
            origin,
            viewport,
            clip,
            font_size,
            text,
            selection,
            mark,
        } = ink;
        let color = rgba(text);
        let cursors = |(range, color): (ByteRange, Rgba)| {
            (self.cursor(range.start), self.cursor(range.end), color)
        };
        let selection = selection.map(cursors);
        let (mark_start, mark_end, mark_ink) = cursors(mark);
        let mut paint = GlyphPaint {
            canvas,
            fonts: &mut engine.fonts,
            cache: &mut engine.cache,
            origin,
            clip,
        };
        let margin = font_size.ceil() as i32 * 2;
        for run in self.buffer.layout_runs() {
            let top = run.line_top.round() as i32;
            let bottom = (run.line_top + run.line_height).round() as i32;
            if origin
                .y
                .saturating_add(bottom)
                .saturating_add(font_size as i32)
                < viewport.top
            {
                continue;
            }
            if origin
                .y
                .saturating_add(top)
                .saturating_sub(font_size as i32)
                >= viewport.bottom
            {
                break;
            }
            let mut draw_span = |x: f32, width: f32, top, bottom, color| {
                pixel::fill(
                    paint.canvas,
                    RectPx {
                        left: origin.x.saturating_add(x.floor() as i32),
                        right: origin.x.saturating_add((x + width).ceil() as i32),
                        top: origin.y.saturating_add(top),
                        bottom: origin.y.saturating_add(bottom),
                    },
                    clip,
                    color,
                );
            };
            if let Some((start, end, selection_ink)) = selection
                && (start.line..=end.line).contains(&run.line_i)
            {
                for (x, width) in run.highlight(start, end) {
                    draw_span(x, width, top, bottom, selection_ink);
                }
            }
            if mark_start != mark_end && (mark_start.line..=mark_end.line).contains(&run.line_i) {
                for (x, width) in run.highlight(mark_start, mark_end) {
                    draw_span(x, width, bottom.saturating_sub(1), bottom, mark_ink);
                }
            }
            for glyph in run.glyphs {
                let physical = glyph.physical((0., run.line_y), 1.0);
                let x = origin.x.saturating_add(physical.x);
                if x.saturating_add(margin) < viewport.left
                    || x.saturating_sub(margin) >= viewport.right
                {
                    continue;
                }
                paint.glyph(physical, color, 255);
            }
        }
    }
}
