//! Native declarations; all raw objects remain inside this crate.

use std::ffi::c_void;
use std::ptr::{NonNull, null};

pub(crate) type Ref = *const c_void;
pub(crate) type Context = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Range {
    pub(crate) start: isize,
    pub(crate) length: isize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Point {
    pub(crate) x: f64,
    pub(crate) y: f64,
}

#[repr(C)]
pub(crate) struct Rect {
    pub(crate) origin: Point,
    pub(crate) size: Point, // CGSize has the same pair-of-CGFloat representation.
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn CFRelease(value: Ref);
    pub(crate) fn CFStringCreateWithBytes(
        allocator: Ref,
        bytes: *const u8,
        length: isize,
        encoding: u32,
        external: u8,
    ) -> Ref;
    pub(crate) fn CFDictionaryCreate(
        allocator: Ref,
        keys: *const Ref,
        values: *const Ref,
        count: isize,
        key_callbacks: Ref,
        value_callbacks: Ref,
    ) -> Ref;
    pub(crate) fn CFAttributedStringCreate(allocator: Ref, text: Ref, attributes: Ref) -> Ref;
    pub(crate) fn CFArrayGetCount(array: Ref) -> isize;
    pub(crate) fn CFArrayGetValueAtIndex(array: Ref, index: isize) -> Ref;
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
    pub(crate) fn CTFontCreateUIFontForLanguage(kind: u32, size: f64, language: Ref) -> Ref;
    pub(crate) fn CTLineCreateWithAttributedString(text: Ref) -> Ref;
    pub(crate) fn CTLineGetGlyphRuns(line: Ref) -> Ref;
    pub(crate) fn CTRunGetGlyphCount(run: Ref) -> isize;
    pub(crate) fn CTRunGetPositions(run: Ref, range: Range, out: *mut Point);
    pub(crate) fn CTRunGetAdvances(run: Ref, range: Range, out: *mut Point);
    pub(crate) fn CTRunGetStatus(run: Ref) -> u32;
    pub(crate) fn CTRunGetStringRange(run: Ref) -> Range;
    pub(crate) fn CTLineGetTypographicBounds(
        line: Ref,
        ascent: *mut f64,
        descent: *mut f64,
        leading: *mut f64,
    ) -> f64;
    pub(crate) fn CTLineGetOffsetForStringIndex(
        line: Ref,
        index: isize,
        secondary: *mut f64,
    ) -> f64;
    pub(crate) fn CTLineGetStringIndexForPosition(line: Ref, position: Point) -> isize;
    pub(crate) fn CTLineDraw(line: Ref, context: Context);
    pub(crate) fn CTLineCreateTruncatedLine(
        line: Ref,
        width: f64,
        truncation: u32,
        token: Ref,
    ) -> Ref;
    pub(crate) fn CTTypesetterCreateWithAttributedString(text: Ref) -> Ref;
    pub(crate) fn CTTypesetterSuggestLineBreak(typesetter: Ref, start: isize, width: f64) -> isize;
    pub(crate) fn CTTypesetterCreateLine(typesetter: Ref, range: Range) -> Ref;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn CGColorSpaceCreateDeviceRGB() -> Ref;
    pub(crate) fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits: usize,
        stride: usize,
        color_space: Ref,
        format: u32,
    ) -> Context;
    pub(crate) fn CGContextSetAllowsFontSmoothing(context: Context, enabled: bool);
    pub(crate) fn CGContextSetRGBFillColor(context: Context, r: f64, g: f64, b: f64, a: f64);
    pub(crate) fn CGContextSetTextPosition(context: Context, x: f64, y: f64);
    pub(crate) fn CGContextClearRect(context: Context, area: Rect);
    pub(crate) fn CGContextSaveGState(context: Context);
    pub(crate) fn CGContextRestoreGState(context: Context);
    pub(crate) fn CGBitmapContextGetData(context: Context) -> *mut u8;
    pub(crate) fn CGBitmapContextGetBytesPerRow(context: Context) -> usize;
}

pub(crate) struct Owned(NonNull<c_void>);
impl Owned {
    /// Take one Create-rule ownership reference to a Core Foundation object.
    pub(crate) unsafe fn from_create(pointer: Ref) -> Option<Self> {
        NonNull::new(pointer.cast_mut()).map(Self)
    }

    pub(crate) fn as_ref(&self) -> Ref {
        self.0.as_ptr()
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: this owns the one non-null Create-rule reference.
        unsafe { CFRelease(self.as_ref()) }
    }
}

pub(crate) fn attributed(text: &str, size: f64) -> Option<Owned> {
    const UTF8: u32 = 0x0800_0100;
    const SYSTEM_FONT: u32 = 2;
    // SAFETY: every UTF-8 byte is readable for its declared length. The live
    // dictionary uses Core Foundation retaining callbacks and typed attributes.
    unsafe {
        let text = Owned::from_create(CFStringCreateWithBytes(
            null(),
            text.as_ptr(),
            isize::try_from(text.len()).ok()?,
            UTF8,
            0,
        ))?;
        let font = Owned::from_create(CTFontCreateUIFontForLanguage(SYSTEM_FONT, size, null()))?;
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
        ))?;
        Owned::from_create(CFAttributedStringCreate(
            null(),
            text.as_ref(),
            attributes.as_ref(),
        ))
    }
}
