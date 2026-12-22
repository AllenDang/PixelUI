//! Native proportional Latin strikes. Unsupported labels go to the shaper intact.

use crate::{
    raster::{Canvas, glyphs::SpanInk},
    scene::{RectPx, Rgba},
};

use super::{LabelAlign, LabelLayout, LabelOverflow, pixel::edge};

// BE codepoint, advance, left bearing, signed top from line origin, row count, 14 BE masks.
const RECORD: usize = 34;
const TEN: &[[u8; RECORD]] = include_bytes!("fonts/pixelui-latin-10.bin")
    .as_chunks::<RECORD>()
    .0;
const TWELVE: &[[u8; RECORD]] = include_bytes!("fonts/pixelui-latin-12.bin")
    .as_chunks::<RECORD>()
    .0;
const SUBPIXELS: i64 = 256;

struct Strike {
    data: &'static [[u8; RECORD]],
    line_height: i64,
    pitch: i64,
}

impl Strike {
    fn new(font_px: f32, scale: f64) -> Self {
        // Choose the glyph design in logical units, not by monitor DPI.
        let (native, data) = if f64::from(font_px) / scale <= 11. {
            (10, TEN)
        } else {
            (12, TWELVE)
        };
        let pitch = ((font_px / native as f32).clamp(1., 64.) * SUBPIXELS as f32).round() as i64;
        Self {
            data,
            line_height: native + 4,
            pitch,
        }
    }

    fn snap(&self, dots: i64) -> i64 {
        (dots * self.pitch + SUBPIXELS / 2).div_euclid(SUBPIXELS)
    }

    fn glyph(&self, ch: char) -> Option<&'static [u8; RECORD]> {
        if (' '..='~').contains(&ch) {
            return Some(&self.data[ch as usize - ' ' as usize]);
        }
        let code = u16::try_from(u32::from(ch)).ok()?;
        let index = self
            .data
            .binary_search_by_key(&code, |g| u16::from_be_bytes([g[0], g[1]]))
            .ok()?;
        Some(&self.data[index])
    }

    fn width(&self, text: &str) -> Option<i64> {
        text.chars()
            .try_fold(0, |dots, ch| Some(dots + i64::from(self.glyph(ch)?[2])))
    }

    fn fit(&self, text: &str, width: i64, tail: i64) -> (usize, i64) {
        let mut dots = 0;
        for (index, ch) in text.char_indices() {
            let next = dots + i64::from(self.glyph(ch).expect("checked glyph")[2]);
            if self.snap(next + tail) > width {
                return (index, dots);
            }
            dots = next;
        }
        (text.len(), dots)
    }
}

pub(super) fn fits(text: &str, area: RectPx, font_px: f32, scale: f64) -> bool {
    let strike = Strike::new(font_px, scale);
    strike
        .width(text)
        .is_some_and(|dots| strike.snap(dots) <= i64::from(area.right) - i64::from(area.left))
        && strike.snap(strike.line_height) <= i64::from(area.bottom) - i64::from(area.top)
}

pub(super) fn formatted(
    canvas: &mut Canvas<'_>,
    text: &str,
    area: RectPx,
    clip: RectPx,
    (font_px, ink, scale): (f32, Rgba, f64),
    layout: LabelLayout,
) -> bool {
    let strike = Strike::new(font_px, scale);
    let Some(text_dots) = strike.width(text) else {
        return false;
    };
    let Some(mut ink) = area
        .intersect(clip)
        .and_then(|clip| canvas.span_ink(clip, ink))
    else {
        return true;
    };
    let clip = ink.clip();
    let width = i64::from(area.right) - i64::from(area.left);
    let top = i64::from(area.top);
    let height = i64::from(area.bottom) - top;
    let draw = |ink: &mut SpanInk<'_>, row: &str, dots, suffix, top| {
        let extra = (width - strike.snap(dots)).max(0);
        let left = i64::from(area.left)
            + match layout.align {
                LabelAlign::Left => 0,
                LabelAlign::Center => extra / 2,
                LabelAlign::Right => extra,
            };
        let mut pen = 0;
        for ch in row.chars().chain(suffix) {
            if left + strike.snap(pen) >= i64::from(clip.right) {
                break;
            }
            let glyph = strike.glyph(ch).expect("checked glyph");
            let next = pen + i64::from(glyph[2]);
            if left + strike.snap(next) > i64::from(clip.left) {
                let x = pen + i64::from(glyph[3]);
                let glyph_top = i64::from(glyph[4] as i8);
                for (row, mask) in glyph[6..]
                    .chunks_exact(2)
                    .take(glyph[5] as usize)
                    .enumerate()
                {
                    let y = glyph_top + row as i64;
                    let y0 = top + strike.snap(y);
                    let y1 = top + strike.snap(y + 1);
                    if y0 >= i64::from(clip.bottom) || y1 <= i64::from(clip.top) {
                        continue;
                    }
                    let mut mask = u16::from_be_bytes([mask[0], mask[1]]);
                    while mask != 0 {
                        let start = mask.leading_zeros();
                        let end = start + (mask << start).leading_ones();
                        mask &= u16::MAX.checked_shr(end).unwrap_or(0);
                        ink.fill(
                            edge(left + strike.snap(x + i64::from(start))),
                            edge(y0),
                            edge(left + strike.snap(x + i64::from(end))),
                            edge(y1),
                        );
                    }
                }
            }
            pen = next;
        }
    };
    if layout.overflow == LabelOverflow::Wrap {
        let mut rest = text;
        let mut row = 0;
        while !rest.is_empty() {
            let row_top = top + strike.snap(row * strike.line_height);
            if row_top >= i64::from(area.bottom) {
                break;
            }
            let (mut end, mut dots) = strike.fit(rest, width, 0);
            if end == 0 {
                let ch = rest.chars().next().expect("nonempty row");
                end = ch.len_utf8();
                dots = i64::from(strike.glyph(ch).expect("checked glyph")[2]);
            } else if end < rest.len()
                && rest.as_bytes()[end] != b' '
                && let Some(space) = rest[..end].rfind(' ').filter(|&i| i > 0)
            {
                end = space;
                dots = strike.width(&rest[..end]).expect("checked glyphs");
            }
            draw(&mut ink, &rest[..end], dots, None, row_top);
            rest = rest[end..].trim_start_matches(' ');
            row += 1;
        }
    } else {
        let top = top + ((height - strike.snap(strike.line_height)).max(0) / 2);
        if layout.overflow == LabelOverflow::Ellipsis && strike.snap(text_dots) > width {
            let suffix = i64::from(strike.glyph('…').expect("ellipsis in both strikes")[2]);
            if strike.snap(suffix) <= width {
                let (end, dots) = strike.fit(text, width, suffix);
                draw(&mut ink, &text[..end], dots + suffix, Some('…'), top);
            }
        } else {
            draw(&mut ink, text, text_dots, None, top);
        }
    }
    true
}
