//! Experimental safe boundary for CPU Core Text on macOS. No runtime library is shipped.
#![cfg(target_os = "macos")]
#![deny(unsafe_op_in_unsafe_fn)]

mod ffi;

use ffi::*;
use std::{ops::Range as Span, ptr::null_mut};

#[derive(Clone, Copy, PartialEq)]
pub enum Flow {
    Unbounded,
    Wrap(f32),
    Ellipsis(f32),
}

pub struct Layout {
    units: Vec<usize>,
    lines: Vec<Line>,
    pitch: f32,
    advance: f32,
}

pub struct Line {
    native: Option<Owned>,
    start: usize,
    end: usize,
    advance: f32,
    baseline: f32,
}

/// First laid-out fragment of a checked UTF-16 character range.
pub struct CharacterFragment {
    pub units: Span<usize>,
    pub row: usize,
    pub horizontal: Span<f32>,
}

impl Layout {
    pub fn new(text: &str, size: f32, pitch: f32, flow: Flow) -> Option<Self> {
        if !(1.0..=512.0).contains(&size) || !(1.0..=1024.0).contains(&pitch) {
            return None;
        }
        let limit = match flow {
            Flow::Unbounded => None,
            Flow::Wrap(width) | Flow::Ellipsis(width) if width.is_finite() && width > 0. => {
                Some(f64::from(width))
            }
            _ => return None,
        };
        let units = text
            .char_indices()
            .flat_map(|(byte, ch)| std::iter::repeat_n(byte, ch.len_utf16()))
            .chain([text.len()])
            .collect::<Vec<_>>();
        // Core Text string indices are native-signed UTF-16 units, not Rust bytes.
        isize::try_from(units.len()).ok()?;
        let attributes = attributed(text, f64::from(size))?;
        // SAFETY: `attributes` is a live CFAttributedString and this takes the Create reference.
        let typesetter = unsafe {
            Owned::from_create(CTTypesetterCreateWithAttributedString(attributes.as_ref()))
        }?;
        let mut layout = Self {
            units,
            lines: Vec::new(),
            pitch,
            advance: 0.,
        };
        let mut start = 0;
        for paragraph in text.split('\n') {
            let end = start + paragraph.encode_utf16().count();
            if start == end {
                layout.lines.push(Line {
                    native: None,
                    start,
                    end,
                    advance: 0.,
                    baseline: 0.,
                });
            }
            while start < end {
                let mut stop = end;
                if let Flow::Wrap(_) = flow {
                    // SAFETY: current start is an in-bounds scalar boundary in the retained string.
                    let count = unsafe {
                        CTTypesetterSuggestLineBreak(typesetter.as_ref(), start as isize, limit?)
                    };
                    stop = start.saturating_add(count.max(1) as usize).min(end);
                    // A narrow viewport must still advance over one whole scalar.
                    while stop < end && layout.units[stop] == layout.units[stop - 1] {
                        stop += 1;
                    }
                }
                let range = Range {
                    start: start as isize,
                    length: (stop - start) as isize,
                };
                // SAFETY: nonzero range is contained in the retained attributed string.
                let native = unsafe {
                    Owned::from_create(CTTypesetterCreateLine(typesetter.as_ref(), range))
                }?;
                let mut row = Line::new(native, start, stop, pitch);
                if matches!(flow, Flow::Ellipsis(_)) && f64::from(row.advance) > limit? {
                    let token = attributed("…", f64::from(size))?;
                    // SAFETY: both attributed string/line objects are live; truncation argument 1 is End.
                    row = unsafe {
                        let token =
                            Owned::from_create(CTLineCreateWithAttributedString(token.as_ref()))?;
                        match Owned::from_create(CTLineCreateTruncatedLine(
                            row.native.as_ref()?.as_ref(),
                            limit?,
                            1,
                            token.as_ref(),
                        )) {
                            Some(line) => Line::new(line, start, stop, pitch),
                            None => Line {
                                native: None,
                                start,
                                end: stop,
                                advance: 0.,
                                baseline: 0.,
                            },
                        }
                    };
                }
                layout.advance = layout.advance.max(row.advance);
                layout.lines.push(row);
                start = stop;
            }
            if matches!(flow, Flow::Ellipsis(_)) {
                break;
            }
            start = end + 1;
        }
        Some(layout)
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }
    pub fn pitch(&self) -> f32 {
        self.pitch
    }
    pub fn extent(&self) -> (f32, f32) {
        (self.advance, self.pitch * self.lines.len() as f32)
    }

    fn unit(&self, byte: usize) -> usize {
        self.units
            .partition_point(|&start| start < byte)
            .min(self.units.len() - 1)
    }

    pub fn caret(&self, byte: usize) -> Option<(usize, f32)> {
        let unit = self.unit(byte);
        // Upstream affinity at a soft wrap, downstream after a hard newline.
        let row = self
            .lines
            .partition_point(|line| line.end < unit)
            .min(self.lines.len().checked_sub(1)?);
        let line = &self.lines[row];
        Some((row, line.offset(unit.clamp(line.start, line.end)).0))
    }

    /// For a nonempty range, soft-wrap boundaries use the row containing the
    /// first character. A caret keeps the layout's usual upstream affinity.
    pub fn first_fragment(&self, units: Span<usize>) -> Option<CharacterFragment> {
        let scalar_boundary = |unit: usize| {
            self.units
                .get(unit)
                .is_some_and(|byte| unit == 0 || *byte != self.units[unit - 1])
        };
        if units.start > units.end || !scalar_boundary(units.start) || !scalar_boundary(units.end) {
            return None;
        }
        let row;
        let horizontal;
        let end;
        if units.is_empty() {
            if units.start > self.lines.last()?.end {
                return None;
            }
            let (caret_row, x) = self.caret(self.units[units.start])?;
            row = caret_row;
            horizontal = x..x;
            end = units.end;
        } else {
            row = self
                .lines
                .partition_point(|line| line.start <= units.start)
                .checked_sub(1)?;
            let line = &self.lines[row];
            // A hard break belongs to the line before it, including empty lines.
            let limit = self.lines.get(row + 1).map_or(line.end, |next| next.start);
            end = units.end.min(limit);
            if end <= units.start {
                return None;
            }
            let mut left = f32::INFINITY;
            let mut right = f32::NEG_INFINITY;
            self.highlight(row, self.units[units.start]..self.units[end], |a, b| {
                if a.is_finite() && b.is_finite() {
                    left = left.min(a);
                    right = right.max(b);
                }
            });
            horizontal = if left <= right {
                left..right
            } else {
                let x = line.offset(units.start.min(line.end)).0;
                x..x
            };
        }
        (horizontal.start.is_finite() && horizontal.end.is_finite()).then_some(CharacterFragment {
            units: units.start..end,
            row,
            horizontal,
        })
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<usize> {
        if x.is_nan() || !y.is_finite() {
            return None;
        }
        let line = self
            .lines
            .get(((y / self.pitch) as usize).min(self.lines.len().checked_sub(1)?))?;
        // Treat a bad native metric as an unavailable hit, not as an invalid
        // `clamp` bound. Infinities in x intentionally probe either row edge.
        if !line.advance.is_finite() || line.advance < 0. {
            return None;
        }
        let unit = if let Some(native) = &line.native {
            // SAFETY: the line is retained and the hit is limited to finite layout coordinates.
            let hit = unsafe {
                CTLineGetStringIndexForPosition(
                    native.as_ref(),
                    Point {
                        x: f64::from(x.max(0.).min(line.advance)),
                        y: 0.,
                    },
                )
            };
            if hit < 0 {
                line.start
            } else {
                (hit as usize).clamp(line.start, line.end)
            }
        } else {
            line.start
        };
        self.units.get(unit).copied()
    }

    /// Emit disjoint physical highlight spans for a projected UTF-8 byte range.
    pub fn highlight(&self, row: usize, bytes: Span<usize>, mut visit: impl FnMut(f32, f32)) {
        if bytes.is_empty() {
            return;
        }
        let Some(line) = self.lines.get(row) else {
            return;
        };
        let Some(native) = &line.native else {
            return;
        };
        let start = self.unit(bytes.start).max(line.start);
        let end = self.unit(bytes.end).min(line.end);
        if start >= end {
            return;
        }
        // SAFETY: the array and each run are borrowed only while this line is retained.
        // Glyph buffers contain one CGPoint/CGSize per glyph for the exact requested range.
        unsafe {
            let runs = CTLineGetGlyphRuns(native.as_ref());
            for index in 0..CFArrayGetCount(runs) {
                let run = CFArrayGetValueAtIndex(runs, index);
                let range = CTRunGetStringRange(run);
                let from = (range.start as usize).max(start);
                let to = ((range.start + range.length) as usize).min(end);
                if from >= to {
                    continue;
                }
                let (mut a, alt_a) = line.offset(from);
                let (mut b, alt_b) = line.offset(to);
                if (a != alt_a || b != alt_b)
                    && let Some((lo, hi)) = run_edges(run)
                {
                    let rtl = CTRunGetStatus(run) & 1 != 0;
                    let edge = |index| {
                        if index == range.start as usize {
                            Some(if rtl { hi } else { lo })
                        } else if index == (range.start + range.length) as usize {
                            Some(if rtl { lo } else { hi })
                        } else {
                            None
                        }
                    };
                    for (offset, alternate, index) in [(&mut a, alt_a, from), (&mut b, alt_b, to)] {
                        if let Some(target) = edge(index)
                            && (alternate - target).abs() < (*offset - target).abs()
                        {
                            *offset = alternate;
                        }
                    }
                }
                visit(a.min(b), a.max(b));
            }
        }
    }
}

unsafe fn run_edges(run: Ref) -> Option<(f32, f32)> {
    // SAFETY: caller provides a currently borrowed CTRun.
    let count = unsafe { CTRunGetGlyphCount(run) };
    if count <= 0 {
        return None;
    }
    let all = Range {
        start: 0,
        length: count,
    };
    let mut positions = vec![Point::default(); count as usize];
    let mut advances = positions.clone();
    // SAFETY: buffers have exactly count CGPoint / CGSize slots.
    unsafe {
        CTRunGetPositions(run, all, positions.as_mut_ptr());
        CTRunGetAdvances(run, all, advances.as_mut_ptr());
    }
    let (lo, hi) = positions
        .iter()
        .zip(advances)
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (p, a)| {
            (lo.min(p.x), hi.max(p.x + a.x))
        });
    Some((lo as f32, hi as f32))
}

impl Line {
    fn new(native: Owned, start: usize, end: usize, pitch: f32) -> Self {
        let (mut ascent, mut descent) = (0., 0.);
        // SAFETY: line is retained; ascent and descent are writable CGFloat slots.
        let advance = unsafe {
            CTLineGetTypographicBounds(native.as_ref(), &mut ascent, &mut descent, null_mut())
        }
        .max(0.) as f32;
        let baseline = ((pitch - (ascent + descent) as f32) * 0.5 + ascent as f32).clamp(0., pitch);
        Self {
            native: Some(native),
            start,
            end,
            advance,
            baseline,
        }
    }

    pub fn advance(&self) -> f32 {
        self.advance
    }
    pub fn baseline(&self) -> f32 {
        self.baseline
    }

    fn offset(&self, unit: usize) -> (f32, f32) {
        let Some(line) = &self.native else {
            return (0., 0.);
        };
        let mut alternate = 0.;
        // SAFETY: unit is bounded to the original line and the output slot is valid.
        let primary =
            unsafe { CTLineGetOffsetForStringIndex(line.as_ref(), unit as isize, &mut alternate) };
        (primary as f32, alternate as f32)
    }
}

/// CPU scratch tile with a Quartz-owned, fixed-size premultiplied RGBA8 buffer.
pub struct Raster(Owned);

impl Raster {
    pub const WIDTH: usize = 256;
    pub const HEIGHT: usize = 32;
    pub const STRIDE: usize = Self::WIDTH * 4;
    pub const CHANNELS: [usize; 4] = [0, 1, 2, 3];

    pub fn new() -> Option<Self> {
        // SAFETY: takes the Create references. A null data pointer asks Quartz
        // to own the allocation for the lifetime of the bitmap context.
        unsafe {
            let space = Owned::from_create(CGColorSpaceCreateDeviceRGB())?;
            let ptr = CGBitmapContextCreate(
                null_mut(),
                Self::WIDTH,
                Self::HEIGHT,
                8,
                Self::STRIDE,
                space.as_ref(),
                (4 << 12) | 1,
            );
            let context = Owned::from_create(ptr)?;
            if CGBitmapContextGetBytesPerRow(ptr) != Self::STRIDE {
                return None;
            }
            CGContextSetAllowsFontSmoothing(ptr, false);
            Some(Self(context))
        }
    }

    /// Position is the baseline in tile-local coordinates, with y increasing down.
    /// The borrowed pixels remain valid until the next draw or context release.
    pub fn draw(&mut self, line: &Line, position: (f32, f32), ink: [u8; 4]) -> Option<&[u8]> {
        let line = line.native.as_ref()?;
        if !position.0.is_finite() || !position.1.is_finite() {
            return None;
        }
        let ctx = self.0.as_ref().cast_mut();
        // SAFETY: Quartz synchronously draws into its own fixed-size buffer.
        // The mutable receiver prevents issuing another draw while the returned
        // slice is borrowed, and its lifetime ties the slice to the context.
        unsafe {
            CGContextClearRect(
                ctx,
                Rect {
                    origin: Point::default(),
                    size: Point {
                        x: Self::WIDTH as f64,
                        y: Self::HEIGHT as f64,
                    },
                },
            );
            CGContextSaveGState(ctx);
            let [r, g, b, a] = ink.map(|c| f64::from(c) / 255.);
            CGContextSetRGBFillColor(ctx, r, g, b, a);
            CGContextSetTextPosition(
                ctx,
                f64::from(position.0),
                Self::HEIGHT as f64 - f64::from(position.1),
            );
            CTLineDraw(line.as_ref(), ctx);
            CGContextRestoreGState(ctx);
            let data = CGBitmapContextGetData(ctx);
            (!data.is_null()).then(|| std::slice::from_raw_parts(data, Self::STRIDE * Self::HEIGHT))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphemes_and_hard_breaks_keep_native_utf16_indices_private() {
        let text = "A😀e\u{301}界\nB\n";
        let page = Layout::new(text, 20., 28., Flow::Wrap(50.)).unwrap();
        let emoji = text.find('😀').unwrap();
        assert_ne!(page.caret(emoji), page.caret(emoji + '😀'.len_utf8()));
        for y in 0..page.extent().1 as usize {
            for x in [0., 6.5, 19., 37., 110.] {
                assert!(text.is_char_boundary(page.hit(x, y as f32).unwrap()));
            }
        }
        assert_eq!(page.hit(0., 500.), Some(text.len()));
        assert!(page.caret(text.len()).unwrap().0 >= 2);
    }

    #[test]
    fn character_fragments_report_first_hard_line_and_reject_split_scalars() {
        let page = Layout::new("A😀\n\n終", 18., 24., Flow::Unbounded).unwrap();
        let first = page.first_fragment(0..6).unwrap();
        assert_eq!((first.units, first.row), (0..4, 0));
        assert!(!first.horizontal.is_empty());
        let newline = page.first_fragment(3..6).unwrap();
        assert_eq!((newline.units, newline.row), (3..4, 0));
        assert!(newline.horizontal.is_empty());
        let empty = page.first_fragment(4..6).unwrap();
        assert_eq!((empty.units, empty.row), (4..5, 1));
        assert!(empty.horizontal.is_empty());
        let last = page.first_fragment(5..6).unwrap();
        assert_eq!((last.units, last.row), (5..6, 2));
        assert!(page.first_fragment(2..3).is_none());
        assert!(page.first_fragment(0..2).is_none());
        assert!(page.first_fragment(6..7).is_none());
    }

    #[test]
    fn character_fragment_uses_downstream_soft_wrap_without_moving_the_caret() {
        let page = Layout::new("abcdef ghijk", 18., 24., Flow::Wrap(30.)).unwrap();
        let cut = page.lines()[0].end;
        let through_wrap = page.first_fragment(0..12).unwrap();
        assert_eq!((through_wrap.units, through_wrap.row), (0..cut, 0));
        let after = page.first_fragment(cut..cut + 1).unwrap();
        assert_eq!((after.units, after.row), (cut..cut + 1, 1));
        let caret = page.first_fragment(cut..cut).unwrap();
        assert_eq!((caret.units, caret.row), (cut..cut, 0));
        assert!(caret.horizontal.is_empty());
    }

    #[test]
    fn hit_rejects_invalid_native_metrics_but_supports_both_edge_probes() {
        let text = "A😀界";
        let mut page = Layout::new(text, 20., 28., Flow::Unbounded).unwrap();
        assert_eq!(page.hit(f32::NEG_INFINITY, 0.), Some(0));
        assert_eq!(page.hit(f32::INFINITY, 0.), Some(text.len()));
        assert_eq!(page.hit(f32::NAN, 0.), None);
        for invalid in [-1., f32::INFINITY, f32::NAN] {
            page.lines[0].advance = invalid;
            assert_eq!(page.hit(1., 0.), None);
        }
    }

    #[test]
    fn mixed_direction_highlight_is_not_a_visual_union() {
        let page = Layout::new("abc אבג def", 21., 28., Flow::Unbounded).unwrap();
        let mut spans = Vec::new();
        page.highlight(0, 1..6, |left, right| spans.push((left, right)));
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(spans.len(), 2);
        assert!(spans[0].1 + 5. < spans[1].0);
        let rect = page.first_fragment(1..5).unwrap();
        assert_eq!(rect.horizontal, spans[0].0..spans[1].1);
    }

    #[test]
    fn scratch_reuse_clears_undrawn_pixels_and_keeps_source_premultiplied() {
        let page = Layout::new("Café 界😀", 19., 24., Flow::Unbounded).unwrap();
        let a = &page.lines()[0];
        let mut painter = Raster::new().unwrap();
        let ink = [240, 85, 20, 180];
        let drawn = painter.draw(a, (5.25, 22.5), ink).unwrap().to_vec();
        assert!(drawn.chunks_exact(4).filter(|px| px[3] != 0).count() > 100);
        assert!(
            drawn
                .chunks_exact(4)
                .all(|px| px[..3].iter().all(|&c| c <= px[3]))
        );
        let clear = painter.draw(a, (-1000., -1000.), ink).unwrap();
        assert!(clear.iter().all(|&b| b == 0));
        assert_eq!(painter.draw(a, (5.25, 22.5), ink).unwrap(), drawn);
    }

    #[test]
    fn narrow_wrapping_advances_by_a_shaping_cluster() {
        for text in ["e\u{301}", "👩‍💻", "😀"] {
            let page = Layout::new(text, 20., 27., Flow::Wrap(1.)).unwrap();
            assert_eq!(page.lines().len(), 1, "{text:?}");
        }
    }
}
