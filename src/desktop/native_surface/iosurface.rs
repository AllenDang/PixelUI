//! Experimental AppKit presenter. CPU access is limited to a locked, non-displayed IOSurface.
#![allow(unsafe_code)]

use std::{
    io,
    mem::size_of,
    ptr,
    sync::Arc,
    time::{Duration, Instant},
};

use objc2_06::{MainThreadMarker, msg_send, rc::Retained, runtime::AnyObject};
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CGPoint, CGRect};
use objc2_core_graphics::kCGColorSpaceSRGB;
use objc2_io_surface::{
    IOSurfaceLockOptions, IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceColorSpace,
    kIOSurfaceHeight, kIOSurfacePixelFormat, kIOSurfaceWidth,
};
use objc2_quartz_core::{CALayer, CATransaction, kCAGravityTopLeft};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

const MAX_SURFACES: usize = 3;
const RETRY: Duration = Duration::from_millis(4);
const WORD: usize = size_of::<u32>();

struct Slot {
    surface: CFRetained<IOSurfaceRef>,
    stride: usize,
    words: usize,
    last_submit: Option<u64>,
}

impl Slot {
    fn new(width: u32, height: u32) -> io::Result<Self> {
        let values = [width, height, WORD as u32, u32::from_be_bytes(*b"BGRA")]
            .map(|value| CFNumber::new_i32(value as i32));
        // SAFETY: these are constant Core Foundation keys supplied by IOSurface.framework.
        let keys = unsafe {
            [
                kIOSurfaceWidth,
                kIOSurfaceHeight,
                kIOSurfaceBytesPerElement,
                kIOSurfacePixelFormat,
            ]
        };
        let numbers = values.each_ref().map(|number| &**number);
        let dictionary = CFDictionary::from_slices(&keys, &numbers);
        // SAFETY: the dictionary has the required numeric width, height, element size and format.
        let surface = unsafe { IOSurfaceRef::new(dictionary.as_opaque()) }
            .ok_or_else(|| io::Error::other("IOSurface allocation failed"))?;
        // SAFETY: both constants are live CFStrings and the newly created surface is still private.
        unsafe { surface.set_value(kIOSurfaceColorSpace, kCGColorSpaceSRGB) };
        let row_bytes = surface.bytes_per_row();
        let bytes = row_bytes.checked_mul(height as usize);
        if surface.width() != width as usize
            || surface.height() != height as usize
            || surface.bytes_per_element() != WORD
            || !row_bytes.is_multiple_of(WORD)
            || row_bytes / WORD < width as usize
            || !bytes.is_some_and(|n| n <= surface.alloc_size() && n <= isize::MAX as usize)
        {
            return Err(io::Error::other("unexpected IOSurface row layout"));
        }
        Ok(Self {
            surface,
            stride: row_bytes / WORD,
            words: bytes.unwrap() / WORD,
            last_submit: None,
        })
    }
}

fn writable_slot(shown: Option<usize>, busy: impl Iterator<Item = bool>) -> Option<usize> {
    busy.enumerate().find_map(|(index, busy)| {
        // Even if the compositor isn't using it at this instant, the layer can use it again.
        (Some(index) != shown && !busy).then_some(index)
    })
}

fn buffer_age(serial: u64, last_submit: Option<u64>) -> u8 {
    last_submit
        .and_then(|last| serial.wrapping_sub(last).checked_add(1))
        .and_then(|age| u8::try_from(age).ok())
        .unwrap_or(0)
}

pub(in crate::desktop) struct Presenter {
    window: Arc<Window>,
    root: Retained<CALayer>,
    layer: Retained<CALayer>,
    size: (u32, u32),
    slots: Vec<Slot>,
    shown: Option<usize>,
    serial: u64,
    occluded: bool,
    retry_at: Option<Instant>,
}

impl Presenter {
    pub(super) fn new(window: Arc<Window>) -> io::Result<Self> {
        MainThreadMarker::new()
            .ok_or_else(|| io::Error::other("AppKit requires the main thread"))?;
        let handle = window.window_handle().map_err(io::Error::other)?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return Err(io::Error::other("IOSurface requires an AppKit window"));
        };
        // SAFETY: the AppKit handle borrows the window's live NSView; we are on the main thread.
        let root: Option<Retained<CALayer>> = unsafe {
            let view = handle.ns_view.cast::<AnyObject>().as_ref();
            let _: () = msg_send![view, setWantsLayer: true];
            msg_send![view, layer]
        };
        let root = root.ok_or_else(|| io::Error::other("AppKit did not create a view layer"))?;
        let layer = CALayer::new();
        layer.setAnchorPoint(CGPoint::ZERO);
        layer.setGeometryFlipped(true);
        layer.setOpaque(true);
        // SAFETY: kCAGravityTopLeft is a constant Core Animation gravity name.
        layer.setContentsGravity(unsafe { kCAGravityTopLeft });
        root.addSublayer(&layer);
        Ok(Self {
            window,
            root,
            layer,
            size: (0, 0),
            slots: Vec::new(),
            shown: None,
            serial: 0,
            occluded: false,
            retry_at: None,
        })
    }

    pub(super) fn window(&self) -> &Arc<Window> {
        &self.window
    }

    pub(super) fn resize(&mut self, width: u32, height: u32) {
        if std::mem::replace(&mut self.size, (width, height)) != (width, height) {
            // Keep the old contents on the layer until the new size is painted, but never write
            // through that old surface again. Core Animation owns its reference until replaced.
            self.reset_slots();
        }
    }

    pub(super) fn acquire(&mut self) -> io::Result<Option<Frame<'_>>> {
        if self.occluded {
            return Ok(None);
        }
        let free = writable_slot(
            self.shown,
            self.slots.iter().map(|slot| slot.surface.is_in_use()),
        );
        let index = if let Some(index) = free {
            index
        } else if self.slots.len() < MAX_SURFACES {
            let index = self.slots.len();
            self.slots.push(Slot::new(self.size.0, self.size.1)?);
            index
        } else {
            self.retry_at = Some(Instant::now() + RETRY);
            return Ok(None);
        };
        self.retry_at = None;
        let slot = &mut self.slots[index];
        // SAFETY: the selected surface isn't the displayed one or busy, and we pass a null seed.
        let status = unsafe {
            slot.surface
                .lock(IOSurfaceLockOptions::empty(), ptr::null_mut())
        };
        if status != 0 {
            return Err(io::Error::other(format!("IOSurfaceLock returned {status}")));
        }
        // If this frame is not submitted, this slot must not claim to hold its previous contents.
        let age = buffer_age(self.serial, slot.last_submit.take());
        let frame = Frame {
            presenter: self,
            index,
            age,
            locked: true,
        };
        if !frame
            .slot()
            .surface
            .base_address()
            .as_ptr()
            .cast::<u32>()
            .is_aligned()
        {
            return Err(io::Error::other("unaligned IOSurface base address"));
        }
        Ok(Some(frame))
    }

    pub(super) fn next_retry(&mut self, now: Instant) -> Option<Instant> {
        let retry = self.retry_at?;
        if now < retry {
            return Some(retry);
        }
        self.retry_at = None;
        self.window.request_redraw();
        None
    }

    pub(super) fn release_spares(&mut self) {
        if let Some(shown) = self.shown {
            self.slots.swap(0, shown);
            self.slots.truncate(1);
            self.shown = Some(0);
        } else {
            self.slots.clear();
        }
    }

    pub(super) fn set_occluded(&mut self, occluded: bool) -> bool {
        if std::mem::replace(&mut self.occluded, occluded) == occluded {
            return false;
        }
        if occluded {
            CATransaction::begin();
            CATransaction::setDisableActions(true);
            // SAFETY: nil is a valid layer contents value. Work already queued by the compositor
            // keeps its own surface references.
            unsafe { self.layer.setContents(None) };
            CATransaction::commit();
            self.reset_slots();
        }
        true
    }

    fn reset_slots(&mut self) {
        self.retry_at = None;
        self.shown = None;
        self.slots.clear();
    }
}

impl Drop for Presenter {
    fn drop(&mut self) {
        self.layer.removeFromSuperlayer();
    }
}

pub(in crate::desktop) struct Frame<'a> {
    presenter: &'a mut Presenter,
    index: usize,
    age: u8,
    locked: bool,
}

impl Frame<'_> {
    fn slot(&self) -> &Slot {
        &self.presenter.slots[self.index]
    }

    pub(super) fn age(&self) -> u8 {
        self.age
    }

    pub(super) fn stride(&self) -> usize {
        self.slot().stride
    }

    #[cfg(feature = "perf-tools")]
    pub(super) fn words(&self) -> &[u32] {
        let slot = self.slot();
        // SAFETY: the frame holds the lock and validates alignment, element size and bounds.
        // IOSurface's allocation is initially zeroed; subsequent contents are all valid u32s.
        unsafe {
            std::slice::from_raw_parts(slot.surface.base_address().as_ptr().cast(), slot.words)
        }
    }

    pub(super) fn words_mut(&mut self) -> &mut [u32] {
        let slot = self.slot();
        // SAFETY: as for shared access, the locked allocation is valid for exactly this layout.
        // The lifetime of the mutable borrow prevents other Rust access until painting finishes;
        // the surface is not a layer's current contents and the system isn't using it.
        unsafe {
            std::slice::from_raw_parts_mut(slot.surface.base_address().as_ptr().cast(), slot.words)
        }
    }

    fn unlock(&mut self) -> io::Result<()> {
        if std::mem::replace(&mut self.locked, false) {
            // SAFETY: this releases the lock acquired for the frame, after any pixel borrow ended.
            let status = unsafe {
                self.slot()
                    .surface
                    .unlock(IOSurfaceLockOptions::empty(), ptr::null_mut())
            };
            if status != 0 {
                return Err(io::Error::other(format!(
                    "IOSurfaceUnlock returned {status}"
                )));
            }
        }
        Ok(())
    }

    pub(super) fn submit(mut self, scale: f64) -> io::Result<()> {
        self.unlock()?;
        let p = &mut self.presenter;
        let surface = &p.slots[self.index].surface;
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        p.layer.setFrame(CGRect {
            origin: CGPoint::ZERO,
            size: p.root.bounds().size,
        });
        p.layer.setContentsScale(scale);
        // SAFETY: IOSurfaceRef is toll-free bridged to IOSurface, a valid CALayer contents
        // object. `surface` remains owned while the layer retains it.
        unsafe {
            let contents = CFRetained::as_ptr(surface).cast::<AnyObject>();
            p.layer.setContents(Some(contents.as_ref()));
        }
        CATransaction::commit();
        p.serial = p.serial.wrapping_add(1);
        p.slots[self.index].last_submit = Some(p.serial);
        p.shown = Some(self.index);
        Ok(())
    }
}

impl Drop for Frame<'_> {
    fn drop(&mut self) {
        let _ = self.unlock();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_displayed_and_busy_slots() {
        assert_eq!(
            writable_slot(Some(0), [false, true, false].into_iter()),
            Some(2)
        );
        assert_eq!(
            writable_slot(Some(1), [true, false, true].into_iter()),
            None
        );
        assert_eq!(writable_slot(None, [false].into_iter()), Some(0));
    }

    #[test]
    fn age_is_relative_to_confirmed_submissions() {
        assert_eq!(buffer_age(8, None), 0);
        assert_eq!(buffer_age(8, Some(8)), 1);
        assert_eq!(buffer_age(8, Some(6)), 3);
        assert_eq!(buffer_age(0, Some(u64::MAX)), 2);
        assert_eq!(buffer_age(512, Some(1)), 0);
    }

    #[test]
    fn allocates_a_valid_stride_for_an_odd_width() {
        let slot = Slot::new(137, 7).unwrap();
        assert!(slot.stride >= 137);
        assert_eq!(slot.words, slot.stride * 7);
        assert_eq!(slot.last_submit, None);
    }
}
