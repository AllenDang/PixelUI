//! Optional Linux CPU text boundary. GTK is not used; Pango shapes, Cairo paints a small image.
#![cfg(all(target_os = "linux", target_env = "gnu", feature = "enabled"))]
#![deny(unsafe_op_in_unsafe_fn)]

mod ffi;
use ffi::*;
use std::{
    ops::Range,
    ptr::{NonNull, null_mut},
};

const SCALE: f32 = 1024.;
fn device(units: i32) -> f32 {
    units as f32 / SCALE
}

struct Owned(NonNull<std::ffi::c_void>, unsafe extern "C" fn(Ptr));
impl Owned {
    unsafe fn new(ptr: Ptr, drop: unsafe extern "C" fn(Ptr)) -> Option<Self> {
        Some(Self(NonNull::new(ptr)?, drop))
    }
    fn ptr(&self) -> Ptr {
        self.0.as_ptr()
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: this holds a single Create reference of the corresponding type.
        unsafe { (self.1)(self.ptr()) }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Flow {
    Unbounded,
    Wrap(f32),
    Ellipsis(f32),
}

pub struct Layout {
    lines: Vec<Line>,
    // Pango's read-only line pointers are valid only while the unchanged layout lives.
    _layout: Owned,
    text: Box<str>,
    pitch: f32,
    width: f32,
}

pub struct Line {
    native: NonNull<std::ffi::c_void>,
    start: usize,
    end: usize,
    origin_x: i32,
    advance: f32,
    baseline: f32,
}

impl Layout {
    pub fn new(text: &str, size: f32, pitch: f32, flow: Flow) -> Option<Self> {
        if !(1.0..=512.0).contains(&size) || !(1.0..=1024.0).contains(&pitch) || text.contains('\0')
        {
            return None;
        }
        let width = match flow {
            Flow::Unbounded => -1,
            Flow::Wrap(width) | Flow::Ellipsis(width) if width.is_finite() && width > 0. => {
                ((width * SCALE).round() as i32).max(1)
            }
            _ => return None,
        };
        let text = if matches!(flow, Flow::Ellipsis(_)) {
            text.split('\n').next()?
        } else {
            text
        };
        let length = i32::try_from(text.len()).ok()?;
        // SAFETY: constructors return owned objects; the default font map is
        // borrowed only while requesting a context. Pango copies the UTF-8 input.
        unsafe {
            let map = NonNull::new(pango_cairo_font_map_get_default())?;
            let context = Owned::new(pango_font_map_create_context(map.as_ptr()), g_object_unref)?;
            let layout = Owned::new(pango_layout_new(context.ptr()), g_object_unref)?;
            let desc = Owned::new(pango_font_description_new(), pango_font_description_free)?;
            pango_font_description_set_family(desc.ptr(), c"sans-serif".as_ptr());
            pango_font_description_set_absolute_size(desc.ptr(), f64::from(size * SCALE));
            pango_layout_set_font_description(layout.ptr(), desc.ptr());
            pango_layout_set_text(layout.ptr(), text.as_ptr().cast(), length);
            pango_layout_set_width(layout.ptr(), width);
            pango_layout_set_wrap(layout.ptr(), 2); // PANGO_WRAP_WORD_CHAR
            if matches!(flow, Flow::Ellipsis(_)) {
                pango_layout_set_ellipsize(layout.ptr(), 3);
            }
            let iter = Owned::new(pango_layout_get_iter(layout.ptr()), pango_layout_iter_free)?;
            let mut lines = Vec::new();
            let mut width = 0.0_f32;
            loop {
                let native = NonNull::new(pango_layout_iter_get_line_readonly(iter.ptr()))?;
                let start =
                    usize::try_from(pango_layout_line_get_start_index(native.as_ptr())).ok()?;
                let length = usize::try_from(pango_layout_line_get_length(native.as_ptr())).ok()?;
                let end = start.checked_add(length)?;
                if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
                    return None;
                }
                let mut logical = Rect::default();
                let mut placed = Rect::default();
                pango_layout_line_get_extents(native.as_ptr(), null_mut(), &mut logical);
                pango_layout_iter_get_line_extents(iter.ptr(), null_mut(), &mut placed);
                let advance = device(logical.width).max(0.);
                let baseline =
                    ((pitch - device(logical.height)) * 0.5 - device(logical.y)).clamp(0., pitch);
                width = width.max(advance);
                lines.push(Line {
                    native,
                    start,
                    end,
                    origin_x: placed.x,
                    advance,
                    baseline,
                });
                if pango_layout_iter_next_line(iter.ptr()) == 0 {
                    break;
                }
            }
            drop(iter);
            Some(Self {
                lines,
                _layout: layout,
                text: text.into(),
                pitch,
                width,
            })
        }
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }
    pub fn pitch(&self) -> f32 {
        self.pitch
    }
    pub fn extent(&self) -> (f32, f32) {
        (self.width, self.pitch * self.lines.len() as f32)
    }

    pub fn caret(&self, byte: usize) -> Option<(usize, f32)> {
        if !self.text.is_char_boundary(byte) {
            return None;
        }
        let row = self
            .lines
            .partition_point(|line| line.end < byte)
            .min(self.lines.len().checked_sub(1)?);
        let line = &self.lines[row];
        let index = byte.clamp(line.start, line.end);
        let mut x = 0;
        // SAFETY: line is a valid borrow and index is a UTF-8 boundary within it.
        unsafe {
            pango_layout_line_index_to_x(line.native.as_ptr(), index as i32, 0, &mut x);
        }
        Some((row, device(x)))
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if x.is_nan() || !y.is_finite() {
            return None;
        }
        let row = ((y / self.pitch) as usize).min(self.lines.len().checked_sub(1)?);
        let line = &self.lines[row];
        if line.start == line.end {
            return Some(line.start);
        }
        let (mut index, mut trailing) = (line.start as i32, 0);
        // SAFETY: Pango writes the byte index and character count to the two supplied slots.
        unsafe {
            pango_layout_line_x_to_index(
                line.native.as_ptr(),
                (x * SCALE).round() as i32,
                &mut index,
                &mut trailing,
            );
        }
        let at = (index.max(0) as usize).clamp(line.start, line.end);
        let remainder = self.text.get(at..line.end)?;
        // The trailing count is Unicode scalars, not bytes.
        Some(
            at + remainder
                .char_indices()
                .nth(trailing.max(0) as usize)
                .map_or(remainder.len(), |(offset, _)| offset),
        )
    }

    pub fn highlight(&self, row: usize, span: Range<usize>, mut visit: impl FnMut(f32, f32)) {
        let Some(line) = self.lines.get(row) else {
            return;
        };
        let start = span.start.max(line.start);
        let end = span.end.min(line.end);
        if start >= end || !self.text.is_char_boundary(start) || !self.text.is_char_boundary(end) {
            return;
        }
        let (mut ranges, mut count) = (null_mut(), 0);
        // SAFETY: valid line and UTF-8 range. Pango returns two integers per
        // range in a GLib allocation; keep it live for callback iteration.
        unsafe {
            pango_layout_line_get_x_ranges(
                line.native.as_ptr(),
                start as i32,
                end as i32,
                &mut ranges,
                &mut count,
            );
            let Some(owner) = Owned::new(ranges.cast(), g_free) else {
                return;
            };
            let values =
                std::slice::from_raw_parts(owner.ptr().cast::<i32>(), count.max(0) as usize * 2);
            for edges in values.chunks_exact(2) {
                let left = device(edges[0].saturating_sub(line.origin_x));
                let right = device(edges[1].saturating_sub(line.origin_x));
                if right > left {
                    visit(left, right);
                }
            }
        }
    }
}

impl Line {
    pub fn advance(&self) -> f32 {
        self.advance
    }
    pub fn baseline(&self) -> f32 {
        self.baseline
    }
}

/// Reusable bounded CPU tile; no graphics driver, OS window, or GPU surface.
pub struct Raster {
    cr: Owned,
    surface: Owned,
}
impl Raster {
    pub const WIDTH: usize = 256;
    pub const HEIGHT: usize = 32;
    pub const STRIDE: usize = Self::WIDTH * 4;
    /// Indices of red, green, blue and alpha within a native-endian ARGB32 pixel.
    pub const CHANNELS: [usize; 4] = if cfg!(target_endian = "little") {
        [2, 1, 0, 3]
    } else {
        [1, 2, 3, 0]
    };

    pub fn new() -> Option<Self> {
        // SAFETY: the surface owns its backing bytes. Both native objects
        // survive until after all synchronous draws and reads have finished.
        unsafe {
            let surface = Owned::new(
                cairo_image_surface_create(0, Self::WIDTH as i32, Self::HEIGHT as i32),
                cairo_surface_destroy,
            )?;
            if cairo_surface_status(surface.ptr()) != 0
                || cairo_image_surface_get_stride(surface.ptr()) != Self::STRIDE as i32
            {
                return None;
            }
            let cr = Owned::new(cairo_create(surface.ptr()), cairo_destroy)?;
            if cairo_status(cr.ptr()) != 0 {
                return None;
            }
            Some(Self { cr, surface })
        }
    }

    pub fn draw(&mut self, line: &Line, position: (f32, f32), ink: [u8; 4]) -> Option<&[u8]> {
        if !position.0.is_finite() || !position.1.is_finite() || line.start == line.end {
            return None;
        }
        // SAFETY: surface and line are live. Flush before reading Cairo's
        // storage; no shared native handle escapes, and the returned slice is
        // an exclusive-receiver borrow of the surface's native-order bytes.
        unsafe {
            let cr = self.cr.ptr();
            cairo_set_operator(cr, 0); // CAIRO_OPERATOR_CLEAR
            cairo_paint(cr);
            cairo_set_operator(cr, 2); // CAIRO_OPERATOR_OVER
            let [r, g, b, a] = ink.map(|byte| f64::from(byte) / 255.);
            cairo_set_source_rgba(cr, r, g, b, a);
            cairo_move_to(cr, f64::from(position.0), f64::from(position.1));
            pango_cairo_show_layout_line(cr, line.native.as_ptr());
            cairo_surface_flush(self.surface.ptr());
            let data = NonNull::new(cairo_image_surface_get_data(self.surface.ptr()))?;
            Some(std::slice::from_raw_parts(
                data.as_ptr(),
                Self::STRIDE * Self::HEIGHT,
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapped_graphemes_preserve_utf8_boundaries_and_empty_rows() {
        let text = "Café e\u{301} 你好😀\nمرحبا\n";
        let shape = Layout::new(text, 18., 24., Flow::Wrap(46.)).unwrap();
        assert!(shape.lines().len() > 3);
        assert_eq!(shape.hit(0., 500.), Some(text.len()));
        for y in 0..shape.extent().1 as i32 {
            for x in [-500., 1., 14., 60., 600.] {
                assert!(text.is_char_boundary(shape.hit(x, y as f32).unwrap()));
            }
        }
        assert!(shape.caret(text.find('😀').unwrap() + 1).is_none());
    }

    #[test]
    fn bidi_selection_and_ellipsis_do_not_flatten_or_expand_the_line() {
        let text = "abc אבג def";
        let shape = Layout::new(text, 21., 28., Flow::Unbounded).unwrap();
        let mut spans = Vec::new();
        shape.highlight(0, 1..6, |left, right| spans.push((left, right)));
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(spans.len(), 2);
        assert!(spans[0].1 + 5. < spans[1].0);
        let clipped = Layout::new(text, 21., 28., Flow::Ellipsis(64.)).unwrap();
        assert_eq!(clipped.lines().len(), 1);
        assert!(clipped.extent().0 <= 64.);
    }

    #[test]
    fn reusable_tile_has_premultiplied_alpha_and_does_not_keep_old_ink() {
        let shape = Layout::new("Café 한글", 19., 24., Flow::Unbounded).unwrap();
        let line = &shape.lines()[0];
        let mut raster = Raster::new().unwrap();
        let ink = [230, 100, 20, 160];
        let original = raster.draw(line, (3.25, 21.), ink).unwrap().to_vec();
        let rgba = original
            .chunks_exact(4)
            .map(|px| Raster::CHANNELS.map(|channel| px[channel]));
        assert!(rgba.clone().filter(|px| px[3] > 0).count() > 100);
        assert!(rgba.clone().all(|px| px[..3].iter().all(|&c| c <= px[3])));
        assert!(rgba.clone().any(|[r, g, b, a]| a >= 100 && r > g && g > b));
        assert!(
            raster
                .draw(line, (-1000., -1000.), ink)
                .unwrap()
                .iter()
                .all(|&b| b == 0)
        );
        assert_eq!(raster.draw(line, (3.25, 21.), ink).unwrap(), original);
    }
}
