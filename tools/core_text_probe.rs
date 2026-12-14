//! External macOS CPU typesetting experiment. Not linked by the library or Gallery.
//! Build on macOS: rustc --edition 2024 -O -D warnings tools/core_text_probe.rs -o target/core-text-probe

use std::ffi::c_void;
use std::ptr::{NonNull, null, null_mut};

type Ref = *const c_void;
type Context = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct Range {
    start: isize,
    length: isize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: f64,
    y: f64,
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: Ref);
    fn CFStringCreateWithBytes(
        allocator: Ref,
        bytes: *const u8,
        length: isize,
        encoding: u32,
        external: u8,
    ) -> Ref;
    fn CFStringGetLength(text: Ref) -> isize;
    fn CFDictionaryCreate(
        allocator: Ref,
        keys: *const Ref,
        values: *const Ref,
        count: isize,
        key_callbacks: Ref,
        value_callbacks: Ref,
    ) -> Ref;
    fn CFAttributedStringCreate(allocator: Ref, text: Ref, attributes: Ref) -> Ref;
    fn CFArrayGetCount(array: Ref) -> isize;
    fn CFArrayGetValueAtIndex(array: Ref, index: isize) -> Ref;
    // Only take the addresses of these exported callback records; never read
    // them as u8. Core Foundation interprets their ABI representation.
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    static kCFBooleanTrue: Ref;
}

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontAttributeName: Ref;
    static kCTForegroundColorFromContextAttributeName: Ref;
    fn CTFontCreateUIFontForLanguage(kind: u32, size: f64, language: Ref) -> Ref;
    fn CTLineCreateWithAttributedString(text: Ref) -> Ref;
    fn CTLineGetGlyphRuns(line: Ref) -> Ref;
    fn CTRunGetGlyphCount(run: Ref) -> isize;
    fn CTRunGetGlyphs(run: Ref, range: Range, out: *mut u16);
    fn CTRunGetPositions(run: Ref, range: Range, out: *mut Point);
    fn CTRunGetAdvances(run: Ref, range: Range, out: *mut Point);
    fn CTRunGetStatus(run: Ref) -> u32;
    fn CTRunGetStringRange(run: Ref) -> Range;
    fn CTLineGetTypographicBounds(
        line: Ref,
        ascent: *mut f64,
        descent: *mut f64,
        leading: *mut f64,
    ) -> f64;
    fn CTLineGetOffsetForStringIndex(line: Ref, index: isize, secondary: *mut f64) -> f64;
    fn CTLineGetStringIndexForPosition(line: Ref, position: Point) -> isize;
    fn CTLineDraw(line: Ref, context: Context);
    fn CTLineCreateTruncatedLine(line: Ref, width: f64, truncation: u32, token: Ref) -> Ref;
    fn CTTypesetterCreateWithAttributedString(text: Ref) -> Ref;
    fn CTTypesetterSuggestLineBreak(typesetter: Ref, start: isize, width: f64) -> isize;
    fn CTTypesetterCreateLine(typesetter: Ref, range: Range) -> Ref;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateDeviceRGB() -> Ref;
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits: usize,
        stride: usize,
        color_space: Ref,
        format: u32,
    ) -> Context;
    fn CGContextSetAllowsFontSmoothing(context: Context, enabled: bool);
    fn CGContextSetRGBFillColor(context: Context, r: f64, g: f64, b: f64, a: f64);
    fn CGContextTranslateCTM(context: Context, x: f64, y: f64);
    fn CGContextSetTextPosition(context: Context, x: f64, y: f64);
}

struct Owned(NonNull<c_void>);
impl Owned {
    /// Take one Create-rule ownership reference to a Core Foundation object.
    unsafe fn from_create(pointer: Ref) -> Self {
        Self(NonNull::new(pointer.cast_mut()).expect("Core Foundation allocation failed"))
    }

    fn as_ref(&self) -> Ref {
        self.0.as_ptr()
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: this owns the one non-null Create-rule reference.
        unsafe { CFRelease(self.as_ref()) }
    }
}

fn attributed(text: &str, size: f64) -> Owned {
    const UTF8: u32 = 0x0800_0100;
    const SYSTEM_FONT: u32 = 2;
    // SAFETY: every UTF-8 byte is readable for its declared length. The live
    // dictionary uses Core Foundation retaining callbacks and typed attributes.
    unsafe {
        let text = Owned::from_create(CFStringCreateWithBytes(
            null(),
            text.as_ptr(),
            isize::try_from(text.len()).unwrap(),
            UTF8,
            0,
        ));
        let font = Owned::from_create(CTFontCreateUIFontForLanguage(SYSTEM_FONT, size, null()));
        let keys = [
            kCTFontAttributeName,
            kCTForegroundColorFromContextAttributeName,
        ];
        let values = [font.as_ref(), kCFBooleanTrue];
        let attributes = Owned::from_create(CFDictionaryCreate(
            null(),
            keys.as_ptr(),
            values.as_ptr(),
            2,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
            (&raw const kCFTypeDictionaryValueCallBacks).cast(),
        ));
        Owned::from_create(CFAttributedStringCreate(
            null(),
            text.as_ref(),
            attributes.as_ref(),
        ))
    }
}

struct Tile {
    left: usize,
    top: usize,
    width: usize,
    height: usize,
}

fn raster(line: &Owned, tile: &Tile, full_height: usize) -> Vec<u8> {
    let stride = tile.width.checked_mul(4).unwrap();
    let mut pixels = vec![0u8; stride.checked_mul(tile.height).unwrap()];
    const PREMULTIPLIED_RGBA: u32 = (4 << 12) | 1; // 32-bit big-endian ordering, premultiplied last.
    // SAFETY: the bitmap buffer is large enough and stays exclusively owned
    // here without mutation or relocation until the context has been released.
    unsafe {
        let space = Owned::from_create(CGColorSpaceCreateDeviceRGB());
        let context = Owned::from_create(CGBitmapContextCreate(
            pixels.as_mut_ptr().cast(),
            tile.width,
            tile.height,
            8,
            stride,
            space.as_ref(),
            PREMULTIPLIED_RGBA,
        ));
        let ctx = context.0.as_ptr();
        CGContextSetAllowsFontSmoothing(ctx, false);
        CGContextSetRGBFillColor(ctx, 0.75, 0.25, 0.125, 0.8);
        CGContextTranslateCTM(
            ctx,
            -(tile.left as f64),
            -((full_height - tile.top - tile.height) as f64),
        );
        CGContextSetTextPosition(ctx, 6.25, 18.5);
        CTLineDraw(line.as_ref(), ctx);
    }
    pixels
}

fn verify_bidi_selection_and_ellipsis() {
    let input = attributed("abc אבג def", 21.);
    let token = attributed("…", 21.);
    // SAFETY: both strings and all lines remain retained while queried. Array
    // and run borrows cannot outlive their line, and glyph buffers are sized
    // to the corresponding run. Range bounds are within this input text.
    unsafe {
        let line = Owned::from_create(CTLineCreateWithAttributedString(input.as_ref()));
        let ellipsis = Owned::from_create(CTLineCreateWithAttributedString(token.as_ref()));
        let truncated = Owned::from_create(CTLineCreateTruncatedLine(
            line.as_ref(),
            62.,
            1,
            ellipsis.as_ref(),
        ));
        let width =
            CTLineGetTypographicBounds(truncated.as_ref(), null_mut(), null_mut(), null_mut());
        assert!(width.is_finite() && (30. ..=62.0).contains(&width));

        let line_ref = line.as_ref();
        let runs = CTLineGetGlyphRuns(line_ref);
        // Select "bc א" logically. Visually, the selected Alef sits on the
        // right of the two unselected Hebrew letters. Do not paint one union.
        let selection = 1..5;
        let mut intervals = Vec::new();
        for i in 0..CFArrayGetCount(runs) {
            let run = CFArrayGetValueAtIndex(runs, i);
            let range = CTRunGetStringRange(run);
            let end = range.start + range.length;
            let from = selection.start.max(range.start);
            let to = selection.end.min(end);
            let count = CTRunGetGlyphCount(run);
            if from >= to || count == 0 {
                continue;
            }
            let all = Range {
                start: 0,
                length: count,
            };
            let mut positions = vec![Point::default(); count as usize];
            let mut advances = positions.clone(); // CGSize and CGPoint both hold two CGFloat fields.
            CTRunGetPositions(run, all, positions.as_mut_ptr());
            CTRunGetAdvances(run, all, advances.as_mut_ptr());
            let (lo, hi) = positions.iter().zip(advances.iter()).fold(
                (f64::INFINITY, f64::NEG_INFINITY),
                |(left, right), (p, a)| (left.min(p.x), right.max(p.x + a.x)),
            );
            let rtl = CTRunGetStatus(run) & 1 != 0;
            let offset = |index| {
                let mut secondary = 0.;
                let primary = CTLineGetOffsetForStringIndex(line_ref, index, &mut secondary);
                // At split carets pick the edge belonging to the current visual run.
                let expected = if index == range.start {
                    Some(if rtl { hi } else { lo })
                } else if index == end {
                    Some(if rtl { lo } else { hi })
                } else {
                    None
                };
                if let Some(edge) = expected
                    && (secondary - edge).abs() < (primary - edge).abs()
                {
                    secondary
                } else {
                    primary
                }
            };
            let (a, b) = (offset(from), offset(to));
            assert!(a.min(b) >= lo - 0.75 && a.max(b) <= hi + 0.75);
            intervals.push((a.min(b), a.max(b)));
        }
        intervals.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(intervals.len(), 2);
        assert!(intervals[0].0 < intervals[0].1 && intervals[1].0 < intervals[1].1);
        assert!(
            intervals[0].1 + 5. < intervals[1].0,
            "unselected Hebrew must leave a gap: {intervals:?}"
        );
    }
}

fn main() {
    const WIDTH: usize = 420;
    const HEIGHT: usize = 80;
    let text = "Edit 前橋後 서울 العربية 😀";
    let attrs = attributed(text, 23.0);
    // SAFETY: `attrs` is a live CFAttributedString; the line owns its runs.
    let line = unsafe { Owned::from_create(CTLineCreateWithAttributedString(attrs.as_ref())) };
    // SAFETY: returned array/runs are borrowed from the live line; each glyph
    // buffer uses exactly the count reported for that run.
    let (runs, glyphs, width) = unsafe {
        let runs = CTLineGetGlyphRuns(line.as_ref());
        let count = CFArrayGetCount(runs);
        let mut glyphs = 0;
        for i in 0..count {
            let run = CFArrayGetValueAtIndex(runs, i);
            let length = usize::try_from(CTRunGetGlyphCount(run)).unwrap();
            let mut ids = vec![0u16; length];
            CTRunGetGlyphs(
                run,
                Range {
                    start: 0,
                    length: length as isize,
                },
                ids.as_mut_ptr(),
            );
            assert!(
                ids.iter().all(|&glyph| glyph != 0),
                "fallback emitted a missing glyph"
            );
            glyphs += length;
        }
        let width = CTLineGetTypographicBounds(line.as_ref(), null_mut(), null_mut(), null_mut());
        (count, glyphs, width)
    };
    assert!(runs >= 4 && glyphs > 10 && width.is_finite() && width < WIDTH as f64);
    let emoji = text.find('😀').unwrap();
    let emoji_utf16 = text[..emoji].encode_utf16().count() as isize;
    // SAFETY: the offsets are valid UTF-16 character edges in the shaped line.
    unsafe {
        let mut alternate = 0.0;
        let left = CTLineGetOffsetForStringIndex(line.as_ref(), emoji_utf16, &mut alternate);
        let right = CTLineGetOffsetForStringIndex(line.as_ref(), emoji_utf16 + 2, null_mut());
        assert!(left.is_finite() && alternate.is_finite() && right.is_finite() && right > left);
        let hit = CTLineGetStringIndexForPosition(
            line.as_ref(),
            Point {
                x: left + 0.35 * (right - left),
                y: 0.,
            },
        );
        assert!((emoji_utf16..=emoji_utf16 + 2).contains(&hit));
        assert_ne!(hit, emoji_utf16 + 1, "hit split a surrogate pair");
    }

    let whole = raster(
        &line,
        &Tile {
            left: 0,
            top: 0,
            width: WIDTH,
            height: HEIGHT,
        },
        HEIGHT,
    );
    let mut nonzero = 0;
    let mut colored = 0;
    for pixel in whole.chunks_exact(4) {
        assert!(pixel[..3].iter().all(|&component| component <= pixel[3]));
        nonzero += usize::from(pixel[3] != 0);
        // System emoji may be colored even though normal text uses the set ink.
        colored += usize::from(pixel[3] > 32 && pixel[1] > pixel[0] / 2);
    }
    assert!(nonzero > 600 && colored > 20);
    for tile in [
        Tile {
            left: 43,
            top: 38,
            width: 173,
            height: 36,
        },
        Tile {
            left: 210,
            top: 42,
            width: 196,
            height: 31,
        },
    ] {
        let part = raster(&line, &tile, HEIGHT);
        for y in 0..tile.height {
            let row = ((y + tile.top) * WIDTH + tile.left) * 4;
            let first = y * tile.width * 4;
            assert_eq!(
                &whole[row..row + tile.width * 4],
                &part[first..first + tile.width * 4]
            );
        }
    }

    // SAFETY: the Core Text typesetter owns a validated attributed string. Every
    // suggested line must advance within the string; assert before creating it.
    let wrapped = unsafe {
        let length = text.encode_utf16().count() as isize;
        let plain = Owned::from_create(CFStringCreateWithBytes(
            null(),
            text.as_ptr(),
            text.len() as isize,
            0x0800_0100,
            0,
        ));
        assert_eq!(length, CFStringGetLength(plain.as_ref()));
        let typesetter = Owned::from_create(CTTypesetterCreateWithAttributedString(attrs.as_ref()));
        let mut start = 0;
        let mut lines = 0;
        while start < length {
            let span = CTTypesetterSuggestLineBreak(typesetter.as_ref(), start, 85.0);
            assert!(span > 0 && start + span <= length);
            let row = Owned::from_create(CTTypesetterCreateLine(
                typesetter.as_ref(),
                Range {
                    start,
                    length: span,
                },
            ));
            let width =
                CTLineGetTypographicBounds(row.as_ref(), null_mut(), null_mut(), null_mut());
            assert!(width.is_finite() && width > 0.0);
            lines += 1;
            start += span;
        }
        lines
    };
    assert!(wrapped >= 3);
    verify_bidi_selection_and_ellipsis();
    println!(
        "Core Text: ellipsis stays within its width; mixed-direction selection has two disjoint visual spans"
    );
    println!(
        "Core Text: {runs} runs, {glyphs} glyphs, {wrapped} wraps, {nonzero} nonzero premultiplied pixels; tiled render matches"
    );
}
