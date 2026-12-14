//! Quartz image handoff. The AppKit view never borrows mutable raster storage.
use objc2::msg_send;
use objc2_app_kit::NSGraphicsContext;
use objc2_foundation::NSRect;
use pixelui::raster::ExtentPx;
use std::{
    ffi::c_void,
    ptr::{NonNull, null},
};

type Cf = *const c_void;
const XRGB_NATIVE_LITTLE_ENDIAN: u32 = (2 << 12) | 6;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataCreate(allocator: Cf, bytes: *const u8, length: isize) -> Cf;
    fn CFRelease(value: Cf);
}
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGDataProviderCreateWithCFData(data: Cf) -> Cf;
    fn CGColorSpaceCreateDeviceRGB() -> Cf;
    fn CGImageCreate(
        width: usize,
        height: usize,
        bits_per_component: usize,
        bits_per_pixel: usize,
        bytes_per_row: usize,
        color_space: Cf,
        bitmap_info: u32,
        provider: Cf,
        decode: *const f64,
        interpolate: bool,
        rendering_intent: i32,
    ) -> Cf;
    fn CGContextSetInterpolationQuality(context: *mut c_void, quality: i32);
    fn CGContextDrawImage(context: *mut c_void, rect: NSRect, image: Cf);
}

struct OwnedCf(NonNull<c_void>);
impl OwnedCf {
    fn new(ptr: Cf) -> Option<Self> {
        NonNull::new(ptr.cast_mut()).map(Self)
    }

    fn as_ptr(&self) -> Cf {
        self.0.as_ptr()
    }
}
impl Drop for OwnedCf {
    fn drop(&mut self) {
        // SAFETY: owns exactly one Create-rule CF reference.
        unsafe { CFRelease(self.as_ptr()) };
    }
}

pub(super) struct Image(OwnedCf);

impl Image {
    pub(super) fn copy_from(extent: ExtentPx, pixels: &[u32]) -> Option<Self> {
        let width = extent.width as usize;
        let height = extent.height as usize;
        if pixels.len() != width.checked_mul(height)? || pixels.is_empty() {
            return None;
        }
        let bytes = isize::try_from(std::mem::size_of_val(pixels)).ok()?;
        let stride = width.checked_mul(4)?;
        // SAFETY: CFData copies exactly the initialized slice. The provider
        // retains the copy, so drawing (including deferred Quartz work) never
        // aliases the mutable retained frame. Create functions return +1 refs.
        unsafe {
            let data = OwnedCf::new(CFDataCreate(null(), pixels.as_ptr().cast(), bytes))?;
            let provider = OwnedCf::new(CGDataProviderCreateWithCFData(data.as_ptr()))?;
            let space = OwnedCf::new(CGColorSpaceCreateDeviceRGB())?;
            OwnedCf::new(CGImageCreate(
                width,
                height,
                8,
                32,
                stride,
                space.as_ptr(),
                XRGB_NATIVE_LITTLE_ENDIAN,
                provider.as_ptr(),
                null(),
                false,
                0,
            ))
            .map(Self)
        }
    }

    pub(super) fn draw(&self, bounds: NSRect) {
        // SAFETY: called only during -[NSView drawRect:] on the main thread.
        // The retained NSGraphicsContext owns its CGContext for this call.
        unsafe {
            if let Some(context) = NSGraphicsContext::currentContext() {
                let cg: *mut c_void = msg_send![&*context, CGContext];
                if !cg.is_null() {
                    CGContextSetInterpolationQuality(cg, 1); // kCGInterpolationNone
                    CGContextDrawImage(cg, bounds, self.0.as_ptr());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::{NSPoint, NSSize};

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGBitmapContextCreate(
            data: *mut c_void,
            width: usize,
            height: usize,
            bits_per_component: usize,
            bytes_per_row: usize,
            color_space: Cf,
            bitmap_info: u32,
        ) -> Cf;
    }

    #[test]
    fn image_owns_an_immutable_copy_with_native_channels_and_row_order() {
        let extent = ExtentPx {
            width: 2,
            height: 2,
        };
        let expected = [0x00_ff_00_00, 0x00_00_ff_00, 0x00_00_00_ff, 0x00_19_26_83];
        let mut src = expected;
        let image = Image::copy_from(extent, &src).unwrap();
        src.fill(0);
        assert_ne!(src, expected);
        let mut out = [0u32; 4];
        // SAFETY: the test's temporary bitmap context references the exact 2×2
        // buffer and is released before we examine the bytes.
        unsafe {
            let space = OwnedCf::new(CGColorSpaceCreateDeviceRGB()).unwrap();
            let cx = OwnedCf::new(CGBitmapContextCreate(
                out.as_mut_ptr().cast(),
                2,
                2,
                8,
                8,
                space.as_ptr(),
                XRGB_NATIVE_LITTLE_ENDIAN,
            ))
            .unwrap();
            let rect = NSRect::new(NSPoint::new(0., 0.), NSSize::new(2., 2.));
            CGContextDrawImage(cx.as_ptr().cast_mut(), rect, image.0.as_ptr());
        }
        assert_eq!(out.map(|pixel| pixel & 0x00_ff_ff_ff), expected);
    }
}
