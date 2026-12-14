//! Bounded direct and incremental XDND selection transfers for the private X11 Gallery.
use super::property::{NEW_VALUE, Property, PropertyEvent, TransferWindow};
use super::*;
use pixelui::desktop::{FileEvent, native_x11_drop_paths};
use std::{
    ffi::CStr,
    path::PathBuf,
    time::{Duration, Instant},
};

const XA_ATOM: c_ulong = 4;
const MAX_BYTES: usize = 1_048_576;
const TIMEOUT: Duration = Duration::from_millis(250);

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Selection {
    pub(super) kind: c_int,
    pub(super) serial: c_ulong,
    pub(super) send_event: c_int,
    pub(super) display: Ptr,
    pub(super) requestor: Window,
    pub(super) selection: c_ulong,
    pub(super) target: c_ulong,
    pub(super) property: c_ulong,
    pub(super) time: c_ulong,
}

#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    pub(super) fn XGetSelectionOwner(dpy: Ptr, selection: c_ulong) -> Window;
    pub(super) fn XConvertSelection(
        dpy: Ptr,
        selection: c_ulong,
        target: c_ulong,
        property: c_ulong,
        requestor: Window,
        time: c_ulong,
    ) -> c_int;
    pub(super) fn XSendEvent(
        dpy: Ptr,
        window: Window,
        propagate: c_int,
        mask: c_long,
        event: *mut XEvent,
    ) -> c_int;
}

pub(super) struct Atoms {
    aware: c_ulong,
    enter: c_ulong,
    position: c_ulong,
    status: c_ulong,
    leave: c_ulong,
    drop: c_ulong,
    finished: c_ulong,
    copy: c_ulong,
    types: c_ulong,
    selection: c_ulong,
    uri: c_ulong,
    incr: c_ulong,
    data: c_ulong,
}
impl Atoms {
    pub(super) fn new(display: &Display) -> Self {
        let atom = |name: &CStr| {
            // SAFETY: valid string on the main thread's live display.
            unsafe { XInternAtom(display.0.as_ptr(), name.as_ptr(), 0) }
        };
        Self {
            aware: atom(c"XdndAware"),
            enter: atom(c"XdndEnter"),
            position: atom(c"XdndPosition"),
            status: atom(c"XdndStatus"),
            leave: atom(c"XdndLeave"),
            drop: atom(c"XdndDrop"),
            finished: atom(c"XdndFinished"),
            copy: atom(c"XdndActionCopy"),
            types: atom(c"XdndTypeList"),
            selection: atom(c"XdndSelection"),
            uri: atom(c"text/uri-list"),
            incr: atom(c"INCR"),
            data: atom(c"_PIXELUI_XDND_DATA"),
        }
    }
    pub(super) fn advertise(&self, display: &Display, window: Window) {
        let version: c_ulong = 5;
        // SAFETY: Xlib's format 32 takes one native long per protocol word.
        unsafe {
            XChangeProperty(
                display.0.as_ptr(),
                window,
                self.aware,
                XA_ATOM,
                32,
                0,
                (&raw const version).cast(),
                1,
            );
        }
    }
    fn reply(
        &self,
        dpy: Ptr,
        target: Window,
        from: Window,
        kind: c_ulong,
        flags: c_long,
        action: c_ulong,
    ) {
        let mut words = [from as c_long, flags, 0, 0, 0];
        words[if kind == self.status { 4 } else { 2 }] = action as c_long;
        let mut event = XEvent { padding: [0; 24] };
        event.client = ClientMessage {
            kind: 33,
            serial: 0,
            send_event: 1,
            display: dpy,
            window: target,
            message_type: kind,
            format: 32,
            words,
        };
        // SAFETY: the union contains an initialized ClientMessage with the Xlib ABI.
        unsafe {
            XSendEvent(dpy, target, 0, 0, &mut event);
            XFlush(dpy);
        }
    }
    fn finish(&self, dpy: Ptr, window: Window, drag: Drag, success: bool) {
        // Before v5 the unused words must remain zero.
        let status = success && drag.version == 5;
        self.reply(
            dpy,
            drag.source,
            window,
            self.finished,
            c_long::from(status),
            if status { self.copy } else { 0 },
        );
    }
}

#[derive(Clone, Copy)]
struct Drag {
    source: Window,
    version: c_ulong,
    uri: bool,
    accept: bool,
}

struct Pending {
    drag: Drag,
    time: c_ulong,
    end: Instant,
    requestor: TransferWindow,
    bytes: Option<Vec<u8>>,
}

pub(super) enum TransferEvent {
    Selection(Selection),
    Property(PropertyEvent),
}

#[derive(Default)]
pub(super) struct Incoming {
    drag: Option<Drag>,
    pending: Option<Pending>,
}
impl Incoming {
    pub(super) fn requestor(&self) -> Option<Window> {
        Some(self.pending.as_ref()?.requestor.1)
    }

    pub(super) fn deadline(
        &mut self,
        atoms: &Atoms,
        display: &Display,
        window: Window,
        now: Instant,
    ) -> Option<Instant> {
        let end = self.pending.as_ref()?.end;
        if now < end {
            return Some(end);
        }
        self.cancel(atoms, display, window);
        None
    }

    pub(super) fn cancel(&mut self, atoms: &Atoms, display: &Display, window: Window) {
        self.drag = None;
        if let Some(pending) = self.pending.take() {
            atoms.finish(display.0.as_ptr(), window, pending.drag, false);
        }
    }

    pub(super) fn message(&mut self, a: &Atoms, display: &Display, m: ClientMessage) {
        let source = m.words[0] as Window;
        if m.format != 32 || self.pending.is_some() || source == 0 {
            return;
        }
        let dpy = display.0.as_ptr();
        let kind = m.message_type;
        if kind == a.enter {
            self.drag = None;
            let flags = m.words[1] as c_ulong;
            let version = (flags >> 24) & 0xff;
            if !(3..=5).contains(&version) {
                return;
            }
            let uri = if flags & 1 != 0 {
                Property::read(dpy, source, a.types, XA_ATOM, 256 * 4, false)
                    .and_then(|data| data.words(XA_ATOM).map(|atoms| atoms.contains(&a.uri)))
                    .unwrap_or(false)
            } else {
                m.words[2..].contains(&(a.uri as c_long))
            };
            self.drag = Some(Drag {
                source,
                version,
                uri,
                accept: false,
            });
            return;
        }
        let Some(drag) = self.drag.as_mut().filter(|drag| drag.source == source) else {
            return;
        };
        if kind == a.position {
            drag.accept = drag.uri && m.words[4] as c_ulong == a.copy;
            a.reply(
                dpy,
                source,
                m.window,
                a.status,
                2 | c_long::from(drag.accept),
                if drag.accept { a.copy } else { 0 },
            );
        } else if kind == a.leave {
            self.drag = None;
        } else if kind == a.drop {
            let drag = *drag;
            self.drag = None;
            let time = c_ulong::from(m.words[2] as u32);
            // SAFETY: a synchronous owner check followed by one asynchronous conversion.
            unsafe {
                // A source with a proxy can differ from the selection owner; this
                // direct-transfer experiment accepts only the owning source.
                if !drag.accept || time == 0 || XGetSelectionOwner(dpy, a.selection) != source {
                    a.finish(dpy, m.window, drag, false);
                    return;
                }
                let Some(requestor) = TransferWindow::new(dpy) else {
                    a.finish(dpy, m.window, drag, false);
                    return;
                };
                XConvertSelection(dpy, a.selection, a.uri, a.data, requestor.1, time);
                self.pending = Some(Pending {
                    drag,
                    time,
                    end: Instant::now() + TIMEOUT,
                    requestor,
                    bytes: None,
                });
                XFlush(dpy);
            }
        }
    }

    pub(super) fn received(
        &mut self,
        a: &Atoms,
        display: &Display,
        window: Window,
        event: TransferEvent,
    ) -> Vec<FileEvent> {
        let Some(pending) = self.pending.as_mut() else {
            return Vec::new();
        };
        let dpy = display.0.as_ptr();
        let requestor = pending.requestor.1;
        match event {
            TransferEvent::Selection(event)
                if pending.bytes.is_none()
                    && event.requestor == requestor
                    && event.selection == a.selection
                    && event.target == a.uri
                    && event.time == pending.time =>
            {
                if event.property == 0 {
                    return self.complete(a, dpy, window, Vec::new());
                }
                if event.property != a.data {
                    return Vec::new();
                }
            }
            TransferEvent::Property(event)
                if pending.bytes.is_some()
                    && event.header.send_event == 0
                    && event.header.window == requestor
                    && event.state == NEW_VALUE
                    && event.atom == a.data => {}
            _ => return Vec::new(),
        }
        // SAFETY: the display is live. A drag source keeps its selection until
        // XdndFinished; reject both expired data and a change of owner mid-stream.
        if Instant::now() >= pending.end
            || unsafe { XGetSelectionOwner(dpy, a.selection) } != pending.drag.source
        {
            return self.complete(a, dpy, window, Vec::new());
        }
        let remaining = MAX_BYTES - pending.bytes.as_ref().map_or(0, Vec::len);
        let Ok(data) = Property::read(dpy, requestor, a.data, 0, remaining, true) else {
            return self.complete(a, dpy, window, Vec::new());
        };
        if pending.bytes.is_none() && data.kind == a.incr {
            if matches!(data.words(a.incr), Ok([hint]) if *hint <= MAX_BYTES as c_ulong) {
                // Deleting the INCR header acknowledges it. Wait for a real
                // PropertyNotify without blocking the native event loop.
                pending.bytes = Some(Vec::new());
                return Vec::new();
            }
            return self.complete(a, dpy, window, Vec::new());
        }
        let Ok(chunk) = data.bytes(a.uri) else {
            return self.complete(a, dpy, window, Vec::new());
        };
        let paths = if let Some(buffer) = &mut pending.bytes {
            if !chunk.is_empty() {
                buffer.extend_from_slice(chunk);
                return Vec::new();
            }
            native_x11_drop_paths(buffer)
        } else {
            native_x11_drop_paths(chunk)
        };
        self.complete(a, dpy, window, paths)
    }

    fn complete(
        &mut self,
        a: &Atoms,
        dpy: Ptr,
        window: Window,
        paths: Vec<PathBuf>,
    ) -> Vec<FileEvent> {
        if let Some(pending) = self.pending.take() {
            a.finish(dpy, window, pending.drag, !paths.is_empty());
        }
        paths.into_iter().map(FileEvent::Dropped).collect()
    }
}
