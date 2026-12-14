use cosmic_text::{Attrs, Buffer, Color, Cursor, FontSystem, Metrics, Shaping, SwashCache, Wrap};

use crate::editor::{Editor, Field};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn contains(self, x: f64, y: f64) -> bool {
        f64::from(self.x) <= x
            && x < f64::from(self.right())
            && f64::from(self.y) <= y
            && y < f64::from(self.bottom())
    }

    fn right(self) -> i32 {
        self.x.saturating_add(self.width)
    }

    fn bottom(self) -> i32 {
        self.y.saturating_add(self.height)
    }

    fn intersect(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Self::new(
            x,
            y,
            self.right().min(other.right()).saturating_sub(x).max(0),
            self.bottom().min(other.bottom()).saturating_sub(y).max(0),
        )
    }
}

pub struct Layout {
    label: Rect,
    fields: [Rect; 2],
    canvas: Rect,
    scale: f32,
}

impl Layout {
    pub fn new(width: i32, height: i32, scale: f64) -> Self {
        let snap = |logical: f64| (logical * scale).round() as i32;
        let margin = snap(14.);
        let content = width.saturating_sub(margin * 2).max(0);
        let canvas_top = snap(151.);
        Self {
            label: Rect::new(margin, snap(12.), content, snap(27.)),
            fields: [
                Rect::new(margin, snap(45.), content, snap(40.)),
                Rect::new(margin, snap(95.), content, snap(40.)),
            ],
            canvas: Rect::new(
                margin,
                canvas_top,
                content,
                (height - canvas_top - margin).max(0),
            ),
            scale: scale as f32,
        }
    }

    pub fn hit_field(&self, x: f64, y: f64) -> Option<Field> {
        Field::ALL
            .into_iter()
            .find(|field| self.fields[field.index()].contains(x, y))
    }
}

pub struct Frame<'a> {
    pixels: &'a mut [u32],
    bounds: Rect,
}

impl<'a> Frame<'a> {
    pub fn new(pixels: &'a mut [u32], width: i32, height: i32) -> Self {
        Self {
            pixels,
            bounds: Rect::new(0, 0, width, height),
        }
    }

    fn fill(&mut self, area: Rect, color: u32) {
        self.rows(area, |row| row.fill(color));
    }

    fn blend(&mut self, area: Rect, color: Color) {
        let alpha = u32::from(color.a());
        if alpha == 0 {
            return;
        }
        self.rows(area, |row| {
            let blend =
                |src: u8, dst: u32| (u32::from(src) * alpha + dst * (255 - alpha) + 127) / 255;
            for pixel in row {
                *pixel = (blend(color.r(), (*pixel >> 16) & 255) << 16)
                    | (blend(color.g(), (*pixel >> 8) & 255) << 8)
                    | blend(color.b(), *pixel & 255);
            }
        });
    }

    fn rows(&mut self, area: Rect, mut edit: impl FnMut(&mut [u32])) {
        let area = self.bounds.intersect(area);
        if area.width == 0 || area.height == 0 {
            return;
        }
        for y in area.y..area.bottom() {
            let start = y as usize * self.bounds.width as usize + area.x as usize;
            edit(&mut self.pixels[start..start + area.width as usize]);
        }
    }

    fn draw_sprite(&mut self, panel: Rect, scale: f32) {
        self.fill(panel, 0x0029_303a);
        let zoom = (panel.width.min(panel.height) / 8).min((12. * scale).round() as i32);
        if zoom <= 0 {
            return;
        }
        let x = panel.x + (panel.width - 8 * zoom) / 2;
        let y = panel.y + (panel.height - 8 * zoom) / 2;
        // One axis-aligned rectangle per texel, with no sampling or blending between them.
        let sprite = [
            b"...++...",
            b"..++++..",
            b".++++++.",
            b"++o++o++",
            b"++++++++",
            b".+oooo+.",
            b"..++++..",
            b"...++...",
        ];
        for (row, line) in sprite.iter().enumerate() {
            for (column, &texel) in line.iter().enumerate() {
                let color = match texel {
                    b'+' => 0x006f_dcca,
                    b'o' => 0x001e_5454,
                    _ if (row + column) % 2 == 0 => 0x003d_4755,
                    _ => 0x0032_3a45,
                };
                self.fill(
                    Rect::new(x + column as i32 * zoom, y + row as i32 * zoom, zoom, zoom),
                    color,
                );
            }
        }
    }
}

pub struct TextPainter {
    fonts: FontSystem,
    cache: SwashCache,
    buffer: Buffer,
}

impl TextPainter {
    pub fn new() -> Self {
        let mut fonts = FontSystem::new();
        let mut buffer = Buffer::new(&mut fonts, Metrics::new(18.0, 25.0));
        buffer.set_wrap(Wrap::None);
        Self {
            fonts,
            cache: SwashCache::new(),
            buffer,
        }
    }

    pub fn paint(
        &mut self,
        frame: &mut Frame<'_>,
        layout: &Layout,
        editor: &Editor,
    ) -> Option<Rect> {
        let frame_bounds = frame.bounds;
        frame.fill(frame_bounds, 0x0018_1d25);
        frame.draw_sprite(layout.canvas, layout.scale);
        self.line(
            frame,
            layout.label,
            layout.scale,
            "中文 · 日本語 · 한국어",
            ("", None),
            false,
        );
        let mut anchor = None;
        for field in Field::ALL {
            let area = layout.fields[field.index()];
            let active = editor.active() == Some(field);
            frame.fill(area, if active { 0x005b_a4c8 } else { 0x003a_4654 });
            frame.fill(
                Rect::new(area.x + 1, area.y + 1, area.width - 2, area.height - 2),
                0x0022_2934,
            );
            let padding = (layout.scale * 7.).round() as i32;
            let contents = Rect::new(
                area.x + padding,
                area.y + padding,
                area.width - 2 * padding,
                area.height - 2 * padding,
            );
            let caret = self.line(
                frame,
                contents,
                layout.scale,
                editor.value(field),
                editor.composition(field),
                active,
            );
            if active {
                anchor = caret;
            }
        }
        anchor
    }

    fn line(
        &mut self,
        frame: &mut Frame<'_>,
        bounds: Rect,
        scale: f32,
        committed: &str,
        (marked, marked_cursor): (&str, Option<(usize, usize)>),
        active: bool,
    ) -> Option<Rect> {
        if bounds.width <= 1 || bounds.height <= 0 {
            return None;
        }
        let mut buffer = self.buffer.borrow_with(&mut self.fonts);
        buffer.set_metrics_and_size(Metrics::new(18. * scale, 25. * scale), None, None);
        let attrs = Attrs::new();
        buffer.set_rich_text(
            [
                (committed, attrs.clone()),
                (marked, attrs.clone().color(Color::rgb(119, 202, 255))),
            ],
            &attrs,
            Shaping::Advanced,
            None,
        );
        let byte = committed.len() + marked_cursor.map_or(marked.len(), |(_, end)| end);
        let cursor = Cursor::new(0, byte);
        let x = buffer
            .layout_runs()
            .find_map(|run| run.cursor_position(&cursor))
            .unwrap_or(0.);
        let last_x = bounds.width - 1;
        let scroll = (x.round() as i32 - last_x).max(0);
        buffer.draw(
            &mut self.cache,
            Color::rgb(235, 240, 247),
            |x, y, w, h, color| {
                let area = Rect::new(bounds.x + x - scroll, bounds.y + y, w as i32, h as i32);
                frame.blend(area.intersect(bounds), color);
            },
        );
        let caret = Rect::new(
            bounds.x + (x.round() as i32 - scroll).clamp(0, last_x),
            bounds.y,
            1,
            bounds.height,
        );
        if active && (marked.is_empty() || marked_cursor.is_some()) {
            frame.fill(caret, 0x00e4_f5ff);
        }
        Some(caret)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clips_without_writing_neighboring_rows() {
        let mut pixels = [0; 6];
        let mut frame = Frame::new(&mut pixels, 3, 2);
        frame.fill(Rect::new(-2, 1, 3, 4), 0x00ff_0000);
        frame.blend(Rect::new(2, -1, 2, 2), Color::rgba(0, 255, 0, 128));
        assert_eq!(pixels, [0, 0, 0x0000_8000, 0x00ff_0000, 0, 0]);
    }

    #[test]
    fn hit_testing_uses_the_same_scaled_rectangle_as_paint() {
        let layout = Layout::new(580, 400, 1.25);
        assert_eq!(layout.hit_field(17.0, 60.0), None);
        assert_eq!(layout.hit_field(18.0, 60.0), Some(Field::First));
        assert_eq!(layout.hit_field(18.0, 120.0), Some(Field::Second));
        assert_eq!(layout.hit_field(18.0, 200.0), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn system_cjk_glyphs_and_marked_caret_render_at_physical_size() {
        use winit::event::Ime;

        let size = (720, 440);
        let mut pixels = vec![0; (size.0 * size.1) as usize];
        let mut frame = Frame::new(&mut pixels, size.0, size.1);
        let mut editor = Editor::default();
        let mut painter = TextPainter::new();

        let bounds = Rect::new(16, 16, 600, 60);
        painter.line(
            &mut frame,
            bounds,
            2.,
            "中文日本語한국어",
            ("", None),
            false,
        );
        assert!(
            painter
                .buffer
                .layout_runs()
                .flat_map(|run| run.glyphs)
                .all(|glyph| glyph.glyph_id != 0)
        );
        assert!(frame.pixels.iter().any(|&pixel| pixel != 0));

        let layout = Layout::new(size.0, size.1, 1.25);
        editor.focus(Some(Field::First));
        let before = painter.paint(&mut frame, &layout, &editor).unwrap();
        editor.ime(Ime::Preedit("かな".into(), Some((3, 3))));
        let during = painter.paint(&mut frame, &layout, &editor).unwrap();
        assert_eq!((before.y, before.height), (during.y, during.height));
        assert!(during.x > before.x);
    }
}
