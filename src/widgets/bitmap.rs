//! Original 5×7 Latin UI lettering and punctuation on a hard-edged pixel grid.

use crate::{
    raster::Canvas,
    scene::{RectPx, Rgba},
};

use super::pixel::{edge, fill};

use super::{LabelAlign, LabelLayout, LabelOverflow};

// Snap shared edges from the label origin without forcing each cell to an integer size.
const SUBPIXELS: i64 = 256;
fn pitch(font_px: f32) -> i64 {
    (((font_px / 8.).clamp(1., 64.) * SUBPIXELS as f32).round() as i64).max(SUBPIXELS)
}
fn snap(cell: i64, pitch: i64) -> i64 {
    (cell * pitch + SUBPIXELS / 2) / SUBPIXELS
}

fn ink_width(count: usize, pitch: i64) -> i64 {
    snap((count as i64 * 6 - 1).max(0), pitch)
}

#[cfg(not(feature = "pixel-font-zh-hans"))]
pub(super) fn fits(text: &str, area: RectPx, font_px: f32) -> bool {
    let ascii = text.is_ascii();
    let count = if ascii {
        text.len()
    } else {
        text.chars().count()
    };
    let pitch = pitch(font_px);
    supported(text, ascii)
        && ink_width(count, pitch) <= i64::from(area.right) - i64::from(area.left)
        && snap(7, pitch) <= i64::from(area.bottom) - i64::from(area.top)
}

// Leave unsupported strings to the shaper as a whole, never paint a prefix of
// a mixed-script label. Keep byte iteration for the usual ASCII labels.
fn supported(text: &str, ascii: bool) -> bool {
    if ascii {
        text.bytes().all(|byte| ascii_glyph(byte).is_some())
    } else {
        text.chars().all(|ch| glyph(ch).is_some())
    }
}

pub(super) fn formatted(
    canvas: &mut Canvas<'_>,
    text: &str,
    area: RectPx,
    clip: RectPx,
    style: (f32, Rgba),
    layout: LabelLayout,
) -> bool {
    if layout == LabelLayout::default() {
        return line(canvas, text, area, clip, style.0, style.1);
    }
    let ascii = text.is_ascii();
    if !supported(text, ascii) {
        return false;
    }
    let Some(clip) = area.intersect(clip) else {
        return true;
    };
    let pitch = pitch(style.0);
    let width = i64::from(area.right) - i64::from(area.left);
    let capacity = (((width * SUBPIXELS + SUBPIXELS / 2 - 1) / pitch + 1) / 6).max(0) as usize;
    // Capacity and alignment count glyphs; slicing (including wrap points)
    // must still use UTF-8 byte offsets.
    let end_at = |row: &str, n| {
        if ascii {
            row.len().min(n)
        } else {
            row.char_indices()
                .nth(n)
                .map_or(row.len(), |(index, _)| index)
        }
    };
    let draw = |canvas: &mut Canvas<'_>, row: &str, row_area: RectPx| {
        let count = if ascii {
            row.len()
        } else {
            row.chars().count()
        };
        let extra = (width - ink_width(count, pitch)).max(0);
        let offset = match layout.align {
            LabelAlign::Left => 0,
            LabelAlign::Center => extra / 2,
            LabelAlign::Right => extra,
        };
        let left = edge(i64::from(area.left) + offset);
        paint_line(
            canvas,
            row,
            RectPx { left, ..row_area },
            clip,
            style.0,
            style.1,
            ascii,
        );
    };
    match layout.overflow {
        LabelOverflow::Wrap => {
            let mut rest = text;
            let line_height = snap(9, pitch);
            let mut top = i64::from(area.top);
            let limit = i64::from(area.bottom);
            while !rest.is_empty() && top < limit {
                let mut end = end_at(rest, capacity.max(1));
                if end < rest.len() && rest.as_bytes()[end] != b' ' {
                    end = rest[..end]
                        .rfind(' ')
                        .filter(|&index| index != 0)
                        .unwrap_or(end);
                }
                draw(
                    canvas,
                    rest[..end].trim_end_matches(' '),
                    RectPx {
                        top: edge(top),
                        bottom: edge(top + line_height),
                        ..area
                    },
                );
                rest = rest[end..].trim_start_matches(' ');
                top += line_height;
            }
        }
        LabelOverflow::Ellipsis if end_at(text, capacity) < text.len() => {
            let prefix = end_at(text, capacity.saturating_sub(3));
            let suffix = &"..."[..capacity.min(3)];
            let mut visible = String::with_capacity(prefix + suffix.len());
            visible.push_str(&text[..prefix]);
            visible.push_str(suffix);
            draw(canvas, &visible, area);
        }
        _ => draw(canvas, text, area),
    }
    true
}

/// Draw a fixed-pitch label when every character has a built-in pixel glyph.
pub(super) fn line(
    canvas: &mut Canvas<'_>,
    text: &str,
    area: RectPx,
    clip: RectPx,
    font_px: f32,
    ink: Rgba,
) -> bool {
    let ascii = text.is_ascii();
    if !supported(text, ascii) {
        return false;
    }
    paint_line(canvas, text, area, clip, font_px, ink, ascii);
    true
}

fn paint_line(
    canvas: &mut Canvas<'_>,
    text: &str,
    area: RectPx,
    clip: RectPx,
    font_px: f32,
    ink: Rgba,
    ascii: bool,
) {
    let Some(clip) = area.intersect(clip) else {
        return;
    };
    let pitch = pitch(font_px);
    let snap = |cell| snap(cell, pitch);
    let height = snap(7);
    let top =
        i64::from(area.top) + ((i64::from(area.bottom) - i64::from(area.top) - height).max(0) / 2);
    let advance = pitch * 6;
    let first = ((i64::from(clip.left) - i64::from(area.left)) * SUBPIXELS / advance)
        .saturating_sub(1)
        .max(0) as usize;
    let last = (((i64::from(clip.right) - i64::from(area.left)) * SUBPIXELS + advance - 1)
        / advance
        + 1) as usize;
    let mut draw_glyph = |index: usize, bitmap: [u8; 7]| {
        let cell = index as i64 * 6;
        for (row, bits) in bitmap.into_iter().enumerate() {
            let y = top + snap(row as i64);
            let bottom = top + snap(row as i64 + 1);
            if y >= i64::from(clip.bottom) || bottom <= i64::from(clip.top) {
                continue;
            }
            let mut x = 0;
            // Horizontally adjacent cells are one write span, not individual fill calls.
            while x < 5 {
                if bits & (16 >> x) == 0 {
                    x += 1;
                    continue;
                }
                let start = x;
                while x < 5 && bits & (16 >> x) != 0 {
                    x += 1;
                }
                fill(
                    canvas,
                    RectPx {
                        left: edge(i64::from(area.left) + snap(cell + start)),
                        right: edge(i64::from(area.left) + snap(cell + x)),
                        top: edge(y),
                        bottom: edge(bottom),
                    },
                    clip,
                    ink,
                );
            }
        }
    };
    if ascii {
        for (index, byte) in text.bytes().enumerate().take(last).skip(first) {
            draw_glyph(index, ascii_glyph(byte).expect("checked ASCII glyph"));
        }
    } else {
        for (index, ch) in text.chars().enumerate().take(last).skip(first) {
            draw_glyph(index, glyph(ch).expect("checked pixel glyph"));
        }
    }
}

fn glyph(ch: char) -> Option<[u8; 7]> {
    Some(match ch {
        '…' => [0, 0, 0, 0, 0, 0, 21],
        '·' => [0, 0, 0, 4, 0, 0, 0],
        '–' => [0, 0, 0, 14, 0, 0, 0],
        '—' => [0, 0, 0, 31, 0, 0, 0],
        '×' => [0, 17, 10, 4, 10, 17, 0],
        ch if ch.is_ascii() => return ascii_glyph(ch as u8),
        _ => return None,
    })
}

fn ascii_glyph(byte: u8) -> Option<[u8; 7]> {
    Some(match byte {
        b' ' => [0; 7],
        b'A' => [14, 17, 17, 31, 17, 17, 17],
        b'B' => [30, 17, 17, 30, 17, 17, 30],
        b'C' => [14, 17, 16, 16, 16, 17, 14],
        b'D' => [28, 18, 17, 17, 17, 18, 28],
        b'E' => [31, 16, 16, 30, 16, 16, 31],
        b'F' => [31, 16, 16, 30, 16, 16, 16],
        b'G' => [14, 17, 16, 23, 17, 17, 15],
        b'H' => [17, 17, 17, 31, 17, 17, 17],
        b'I' => [14, 4, 4, 4, 4, 4, 14],
        b'J' => [7, 2, 2, 2, 18, 18, 12],
        b'K' => [17, 18, 20, 24, 20, 18, 17],
        b'L' => [16, 16, 16, 16, 16, 16, 31],
        b'M' => [17, 27, 21, 21, 17, 17, 17],
        b'N' => [17, 25, 25, 21, 19, 19, 17],
        b'O' => [14, 17, 17, 17, 17, 17, 14],
        b'P' => [30, 17, 17, 30, 16, 16, 16],
        b'Q' => [14, 17, 17, 17, 21, 18, 13],
        b'R' => [30, 17, 17, 30, 20, 18, 17],
        b'S' => [15, 16, 16, 14, 1, 1, 30],
        b'T' => [31, 4, 4, 4, 4, 4, 4],
        b'U' => [17, 17, 17, 17, 17, 17, 14],
        b'V' => [17, 17, 17, 17, 10, 10, 4],
        b'W' => [17, 17, 17, 21, 21, 27, 17],
        b'X' => [17, 17, 10, 4, 10, 17, 17],
        b'Y' => [17, 17, 10, 4, 4, 4, 4],
        b'Z' => [31, 1, 2, 4, 8, 16, 31],
        b'a' => [0, 0, 14, 1, 15, 17, 15],
        b'b' => [16, 16, 22, 25, 17, 17, 30],
        b'c' => [0, 0, 14, 17, 16, 16, 15],
        b'd' => [1, 1, 13, 19, 17, 17, 15],
        b'e' => [0, 0, 14, 17, 31, 16, 15],
        b'f' => [6, 9, 8, 30, 8, 8, 8],
        b'g' => [0, 0, 15, 17, 15, 1, 14],
        b'h' => [16, 16, 22, 25, 17, 17, 17],
        b'i' => [4, 0, 12, 4, 4, 4, 14],
        b'j' => [2, 0, 6, 2, 2, 18, 12],
        b'k' => [16, 16, 18, 20, 24, 20, 18],
        b'l' => [12, 4, 4, 4, 4, 4, 14],
        b'm' => [0, 0, 26, 21, 21, 21, 21],
        b'n' => [0, 0, 22, 25, 17, 17, 17],
        b'o' => [0, 0, 14, 17, 17, 17, 14],
        b'p' => [0, 0, 30, 17, 30, 16, 16],
        b'q' => [0, 0, 15, 17, 15, 1, 1],
        b'r' => [0, 0, 22, 25, 16, 16, 16],
        b's' => [0, 0, 15, 16, 14, 1, 30],
        b't' => [8, 8, 30, 8, 8, 9, 6],
        b'u' => [0, 0, 17, 17, 17, 19, 13],
        b'v' => [0, 0, 17, 17, 17, 10, 4],
        b'w' => [0, 0, 17, 17, 21, 21, 10],
        b'x' => [0, 0, 17, 10, 4, 10, 17],
        b'y' => [0, 0, 17, 17, 15, 1, 14],
        b'z' => [0, 0, 31, 2, 4, 8, 31],
        b'0' => [14, 17, 19, 21, 25, 17, 14],
        b'1' => [4, 12, 4, 4, 4, 4, 14],
        b'2' => [14, 17, 1, 6, 8, 16, 31],
        b'3' => [30, 1, 1, 14, 1, 1, 30],
        b'4' => [2, 6, 10, 18, 31, 2, 2],
        b'5' => [31, 16, 16, 30, 1, 1, 30],
        b'6' => [14, 16, 16, 30, 17, 17, 14],
        b'7' => [31, 1, 2, 4, 8, 8, 8],
        b'8' => [14, 17, 17, 14, 17, 17, 14],
        b'9' => [14, 17, 17, 15, 1, 1, 14],
        b'.' => [0, 0, 0, 0, 0, 0, 4],
        b',' => [0, 0, 0, 0, 0, 4, 8],
        b':' => [0, 0, 4, 0, 0, 4, 0],
        b';' => [0, 0, 4, 0, 0, 4, 8],
        b'+' => [0, 4, 4, 31, 4, 4, 0],
        b'-' => [0, 0, 0, 31, 0, 0, 0],
        b'_' => [0, 0, 0, 0, 0, 0, 31],
        b'/' => [1, 1, 2, 4, 8, 16, 16],
        b'\\' => [16, 16, 8, 4, 2, 1, 1],
        b'|' => [4; 7],
        b'>' => [16, 8, 4, 2, 4, 8, 16],
        b'<' => [1, 2, 4, 8, 4, 2, 1],
        b'=' => [0, 0, 31, 0, 31, 0, 0],
        b'!' => [4, 4, 4, 4, 4, 0, 4],
        b'?' => [14, 17, 1, 6, 4, 0, 4],
        b'(' => [2, 4, 8, 8, 8, 4, 2],
        b')' => [8, 4, 2, 2, 2, 4, 8],
        b'[' => [14, 8, 8, 8, 8, 8, 14],
        b']' => [14, 2, 2, 2, 2, 2, 14],
        b'#' => [10, 10, 31, 10, 31, 10, 10],
        b'%' => [25, 26, 2, 4, 8, 11, 19],
        b'&' => [12, 18, 18, 12, 21, 18, 13],
        b'*' => [0, 4, 21, 14, 21, 4, 0],
        b'\'' => [4, 4, 8, 0, 0, 0, 0],
        b'"' => [10, 10, 20, 0, 0, 0, 0],
        _ => return None,
    })
}
