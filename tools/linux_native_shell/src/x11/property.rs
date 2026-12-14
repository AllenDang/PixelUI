//! The window thread and the clipboard worker use the same Xlib property ABI.
use super::{
    Header, Ptr, Window, XCreateSimpleWindow, XDefaultRootWindow, XDestroyWindow, XFlush,
    XSelectInput,
};
use std::{
    ffi::{c_int, c_long, c_uchar, c_ulong},
    ptr::{NonNull, null_mut},
};

pub(super) const PROPERTY_MASK: c_long = 1 << 22;
pub(super) const PROPERTY_NOTIFY: c_int = 28;
pub(super) const NEW_VALUE: c_int = 0;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct PropertyEvent {
    pub(super) header: Header,
    pub(super) atom: c_ulong,
    pub(super) time: c_ulong,
    pub(super) state: c_int,
}

/// Fresh, unmapped requestor for one conversion. Destroying it retires any
/// future chunks for this request without consuming a server atom per transfer.
pub(super) struct TransferWindow(Ptr, pub(super) Window);

impl TransferWindow {
    pub(super) fn new(dpy: Ptr) -> Option<Self> {
        // SAFETY: caller owns this live Xlib display and drops the helper first.
        let window = unsafe {
            let window = XCreateSimpleWindow(dpy, XDefaultRootWindow(dpy), 0, 0, 1, 1, 0, 0, 0);
            if window != 0 {
                XSelectInput(dpy, window, PROPERTY_MASK);
            }
            window
        };
        if window == 0 {
            None
        } else {
            Some(Self(dpy, window))
        }
    }
}

impl Drop for TransferWindow {
    fn drop(&mut self) {
        // SAFETY: the owner keeps the same display alive until this window drops.
        unsafe {
            XDestroyWindow(self.0, self.1);
            XFlush(self.0);
        }
    }
}

#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn XGetWindowProperty(
        dpy: Ptr,
        window: Window,
        property: c_ulong,
        offset: c_long,
        length: c_long,
        delete: c_int,
        requested: c_ulong,
        kind: *mut c_ulong,
        format: *mut c_int,
        items: *mut c_ulong,
        remaining: *mut c_ulong,
        bytes: *mut *mut c_uchar,
    ) -> c_int;
    pub(super) fn XFree(data: Ptr) -> c_int;
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ReadError {
    Unavailable,
    Limit,
}

pub(super) struct Property {
    pub(super) kind: c_ulong,
    format: c_int,
    count: usize,
    data: Option<NonNull<c_uchar>>,
}

impl Property {
    pub(super) fn read(
        dpy: Ptr,
        window: Window,
        name: c_ulong,
        requested: c_ulong,
        limit: usize,
        delete: bool,
    ) -> Result<Self, ReadError> {
        let (mut kind, mut format, mut count, mut left, mut bytes) = (0, 0, 0, 0, null_mut());
        let words = c_long::try_from(limit.div_ceil(4)).map_err(|_| ReadError::Limit)?;
        // SAFETY: callers use their live, thread-owned Xlib display. The
        // request length is measured in protocol words, not Xlib's host longs.
        let status = unsafe {
            XGetWindowProperty(
                dpy,
                window,
                name,
                0,
                words,
                c_int::from(delete),
                requested,
                &mut kind,
                &mut format,
                &mut count,
                &mut left,
                &mut bytes,
            )
        };
        // Take ownership even on a rejected reply; Xlib may allocate for an
        // empty or partial result too.
        let data = Self {
            kind,
            format,
            count: count as usize,
            data: NonNull::new(bytes),
        };
        if status != 0
            || kind == 0
            || (requested != 0 && kind != requested)
            || (count != 0 && data.data.is_none())
            || !matches!(format, 8 | 16 | 32)
        {
            return Err(ReadError::Unavailable);
        }
        if left != 0 || data.count > limit / (format as usize / 8) {
            return Err(ReadError::Limit);
        }
        Ok(data)
    }

    pub(super) fn bytes(&self, expected: c_ulong) -> Result<&[u8], ReadError> {
        let (data, count) = self.typed(expected, 8)?;
        // SAFETY: an Xlib format-8 reply has exactly `count` initialized bytes.
        Ok(unsafe { std::slice::from_raw_parts(data.as_ptr(), count) })
    }

    pub(super) fn words(&self, expected: c_ulong) -> Result<&[c_ulong], ReadError> {
        let (data, count) = self.typed(expected, 32)?;
        // SAFETY: Xlib expands format 32 to aligned native longs, not packed u32s.
        Ok(unsafe { std::slice::from_raw_parts(data.as_ptr(), count) })
    }

    fn typed<T>(&self, expected: c_ulong, format: c_int) -> Result<(NonNull<T>, usize), ReadError> {
        if self.kind != expected || self.format != format {
            return Err(ReadError::Unavailable);
        }
        if self.count > isize::MAX as usize / size_of::<T>() {
            return Err(ReadError::Limit);
        }
        Ok((
            self.data.map_or_else(NonNull::dangling, NonNull::cast),
            self.count,
        ))
    }
}

impl Drop for Property {
    fn drop(&mut self) {
        if let Some(data) = self.data {
            // SAFETY: this reply exclusively owns the XGetWindowProperty allocation.
            unsafe { XFree(data.as_ptr().cast()) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::x11::{
        Display, XChangeProperty, XCreateSimpleWindow, XDefaultRootWindow, XInternAtom,
        XOpenDisplay,
    };

    #[test]
    #[ignore = "requires a disposable X server; run under Xvfb"]
    fn bounded_properties_preserve_wire_counts_types_and_delete_semantics() {
        // SAFETY: every request uses this thread's live disposable display
        // and window. The display owns cleanup when this test exits.
        let display =
            Display(NonNull::new(unsafe { XOpenDisplay(std::ptr::null()) }).expect("Xvfb display"));
        let dpy = display.0.as_ptr();
        let (window, name) = unsafe {
            (
                XCreateSimpleWindow(dpy, XDefaultRootWindow(dpy), 0, 0, 1, 1, 0, 0, 0),
                XInternAtom(dpy, c"_PIXELUI_PROPERTY_FIXTURE".as_ptr(), 0),
            )
        };
        let put = |kind, format, bytes, count| {
            // SAFETY: the payload passed by each test below contains exactly
            // `count` elements of the Xlib representation for `format`.
            unsafe { XChangeProperty(dpy, window, name, kind, format, 0, bytes, count) };
        };
        let read = |kind, limit, delete| Property::read(dpy, window, name, kind, limit, delete);
        const XA_CARDINAL: c_ulong = 6;
        const XA_STRING: c_ulong = 31;
        let words: [c_ulong; 3] = [0x0102_0304, 17, 0x7f00_00f1];
        put(XA_CARDINAL, 32, words.as_ptr().cast(), 3);
        assert!(matches!(
            read(XA_CARDINAL, 11, false),
            Err(ReadError::Limit)
        ));
        assert!(matches!(read(XA_CARDINAL, 4, false), Err(ReadError::Limit)));
        assert!(matches!(
            read(XA_STRING, 12, true),
            Err(ReadError::Unavailable)
        ));
        let data = read(XA_CARDINAL, 12, true).unwrap();
        assert_eq!(data.words(XA_CARDINAL), Ok(words.as_slice()));
        assert_eq!(data.bytes(XA_CARDINAL), Err(ReadError::Unavailable));
        assert!(matches!(read(0, 12, false), Err(ReadError::Unavailable)));

        let bytes = b"abcde";
        put(XA_STRING, 8, bytes.as_ptr(), 5);
        assert!(matches!(read(0, 4, false), Err(ReadError::Limit)));
        assert_eq!(
            read(0, 5, false).unwrap().bytes(XA_STRING),
            Ok(bytes.as_slice())
        );
        put(XA_STRING, 8, bytes.as_ptr(), 0);
        let empty = read(0, 0, true).unwrap();
        assert_eq!(empty.bytes(XA_STRING), Ok([].as_slice()));
        assert!(matches!(read(0, 0, false), Err(ReadError::Unavailable)));
    }
}
