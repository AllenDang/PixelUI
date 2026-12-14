//! App-wide X11 CLIPBOARD, isolated from the window/chooser event loop.
use super::{
    drop::*,
    property::{
        NEW_VALUE, PROPERTY_MASK, PROPERTY_NOTIFY, Property, PropertyEvent, ReadError,
        TransferWindow, XFree,
    },
    *,
};
use crate::wake::Wake;
use pixelui::{desktop::DesktopError, text::TextClipboard};
use std::{
    cell::Cell,
    ffi::CStr,
    io,
    os::fd::AsRawFd,
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

type Transfer<T> = std::result::Result<T, DesktopError>;
type Atom = c_ulong;
const LIMIT: usize = 1_048_576;
const TIMEOUT: Duration = Duration::from_millis(250);
const SEND_TIMEOUT: Duration = Duration::from_secs(2);
const STRUCTURE_MASK: c_long = 1 << 17;
const XA_ATOM: Atom = 4;
const XA_INTEGER: Atom = 19;
const XA_STRING: Atom = 31;
const MAX_SENDERS: usize = 4;
const MAX_PAIRS: usize = 32;

const DESTROY_NOTIFY: c_int = 17;
const SELECTION_CLEAR: c_int = 29;
const SELECTION_REQUEST: c_int = 30;
const SELECTION_NOTIFY: c_int = 31;
const DELETED: c_int = 1;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Request {
    header: Header,
    requestor: Window,
    selection: Atom,
    target: Atom,
    property: Atom,
    time: c_ulong,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Clear {
    header: Header,
    selection: Atom,
    time: c_ulong,
}

#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn XInitThreads() -> c_int;
    fn XSetSelectionOwner(display: Ptr, selection: Atom, owner: Window, time: c_ulong) -> c_int;
    fn XMaxRequestSize(display: Ptr) -> c_long;
    fn XGetAtomName(display: Ptr, atom: Atom) -> *mut c_char;
}

thread_local! { static CONNECTION: Cell<Ptr> = const { Cell::new(null_mut()) }; }

pub(super) fn enable_threads() -> Result<()> {
    // SAFETY: called by the standalone runner before its first Xlib call.
    if unsafe { XInitThreads() } == 0 {
        return Err("Xlib thread initialization failed".into());
    }
    Ok(())
}

pub(super) fn expected_x_error(dpy: Ptr, code: c_uchar, request: c_uchar) -> bool {
    // A foreign requestor can close while we set properties/watch its window;
    // MULTIPLE can also contain numbers that aren't valid server atoms.
    matches!((code, request), (3, 2 | 18) | (5, 17))
        && CONNECTION.with(|display| display.get() == dpy)
}

#[derive(Default)]
pub(super) struct Clipboard(Option<Session>);

impl TextClipboard for Clipboard {
    type Error = DesktopError;

    fn read_text(&mut self) -> Transfer<Option<String>> {
        self.submit(None)
    }

    fn write_text(&mut self, text: &str) -> Transfer<()> {
        if text.len() > LIMIT {
            return Err(DesktopError::ClipboardLimit { max_bytes: LIMIT });
        }
        if text.as_bytes().contains(&0) {
            return Err(DesktopError::InvalidClipboardText);
        }
        self.submit(Some(text.into())).map(|_| ())
    }
}

impl Clipboard {
    fn submit(&mut self, write: Option<String>) -> Transfer<Option<String>> {
        if self.0.is_none() {
            self.0 = Some(Session::new().map_err(|_| DesktopError::ClipboardUnavailable)?);
        }
        let session = self.0.as_mut().expect("clipboard session");
        session.mailbox.submit(write, &session.wake, TIMEOUT * 2)
    }
}

#[derive(Default)]
enum Slot {
    #[default]
    Idle,
    Queued(Option<String>),
    Running,
    Ready(Transfer<Option<String>>),
    Abandoned,
    Closed,
}

enum Next {
    Wait,
    Transfer(Option<String>),
    Stop,
}

/// An exclusive clipboard client needs only one outstanding request. Keep a
/// timed-out in-flight request reserved until its worker result is discarded.
#[derive(Default)]
struct Mailbox {
    slot: Mutex<Slot>,
    ready: Condvar,
}

impl Mailbox {
    fn submit(
        &self,
        write: Option<String>,
        wake: &Wake,
        budget: Duration,
    ) -> Transfer<Option<String>> {
        let mut slot = self.slot.lock().unwrap();
        if !matches!(*slot, Slot::Idle) {
            return Err(DesktopError::ClipboardUnavailable);
        }
        *slot = Slot::Queued(write);
        if wake.notify().is_err() {
            *slot = Slot::Idle;
            return Err(DesktopError::ClipboardTransfer);
        }
        let (mut slot, _) = self
            .ready
            .wait_timeout_while(slot, budget, |s| {
                matches!(*s, Slot::Queued(_) | Slot::Running)
            })
            .unwrap();
        match std::mem::take(&mut *slot) {
            Slot::Ready(result) => result,
            state => {
                *slot = match state {
                    Slot::Closed => Slot::Closed,
                    Slot::Running => Slot::Abandoned,
                    _ => Slot::Idle,
                };
                Err(DesktopError::ClipboardTransfer)
            }
        }
    }

    fn take(&self) -> Next {
        let mut slot = self.slot.lock().unwrap();
        match std::mem::replace(&mut *slot, Slot::Running) {
            Slot::Queued(write) => Next::Transfer(write),
            Slot::Closed => {
                *slot = Slot::Closed;
                Next::Stop
            }
            state => {
                *slot = state;
                Next::Wait
            }
        }
    }

    fn finish(&self, result: Transfer<Option<String>>) {
        let mut slot = self.slot.lock().unwrap();
        match *slot {
            Slot::Running => {
                *slot = Slot::Ready(result);
                self.ready.notify_one();
            }
            Slot::Abandoned => *slot = Slot::Idle,
            _ => (),
        }
    }

    fn close(&self) {
        *self.slot.lock().unwrap() = Slot::Closed;
        self.ready.notify_one();
    }
}

struct Session {
    mailbox: Arc<Mailbox>,
    wake: Wake,
    worker: Option<JoinHandle<()>>,
}

impl Session {
    fn new() -> io::Result<Self> {
        let wake = Wake::new()?;
        let input = wake.clone();
        let mailbox = Arc::new(Mailbox::default());
        let jobs = mailbox.clone();
        let worker = thread::Builder::new()
            .name("pixelui-x11-selection".into())
            .spawn(move || {
                if let Ok(mut worker) = Worker::open() {
                    let _ = worker.run(input, &jobs);
                }
                jobs.close();
            })?;
        Ok(Self {
            mailbox,
            wake,
            worker: Some(worker),
        })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.mailbox.close();
        let _ = self.wake.notify();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Atoms {
    clipboard: Atom,
    utf8: Atom,
    mime_utf8: Atom,
    plain: Atom,
    text: Atom,
    incr: Atom,
    targets: Atom,
    timestamp: Atom,
    multiple: Atom,
    atom_pair: Atom,
    data: Atom,
    stamp: Atom,
}

impl Atoms {
    fn new(dpy: Ptr) -> Self {
        let intern = |name: &CStr| {
            // SAFETY: private live display and a terminated atom name.
            unsafe { XInternAtom(dpy, name.as_ptr(), 0) }
        };
        Self {
            clipboard: intern(c"CLIPBOARD"),
            utf8: intern(c"UTF8_STRING"),
            mime_utf8: intern(c"text/plain;charset=utf-8"),
            plain: intern(c"text/plain"),
            text: intern(c"TEXT"),
            incr: intern(c"INCR"),
            targets: intern(c"TARGETS"),
            timestamp: intern(c"TIMESTAMP"),
            multiple: intern(c"MULTIPLE"),
            atom_pair: intern(c"ATOM_PAIR"),
            data: intern(c"_PIXELUI_CLIPBOARD_DATA"),
            stamp: intern(c"_PIXELUI_CLIPBOARD_TIME"),
        }
    }
}

impl From<ReadError> for DesktopError {
    fn from(error: ReadError) -> Self {
        match error {
            ReadError::Unavailable => Self::ClipboardTransfer,
            ReadError::Limit => Self::ClipboardLimit { max_bytes: LIMIT },
        }
    }
}

fn transfer_window(dpy: Ptr) -> Transfer<TransferWindow> {
    TransferWindow::new(dpy).ok_or(DesktopError::ClipboardUnavailable)
}

struct Owned {
    bytes: Arc<[u8]>,
    latin1: Option<Arc<[u8]>>,
    time: c_ulong,
}

impl Owned {
    fn new(text: String, time: c_ulong) -> Self {
        let latin1 = text
            .chars()
            .map(|ch| u8::try_from(ch as u32).ok())
            .collect::<Option<Vec<_>>>()
            .map(Arc::from);
        Self {
            bytes: text.into_bytes().into(),
            latin1,
            time,
        }
    }
}

struct SendIncr {
    window: Window,
    property: Atom,
    kind: Atom,
    bytes: Arc<[u8]>,
    sent: usize,
    end: Instant,
}

impl SendIncr {
    fn next(&mut self, chunk: usize) -> &[u8] {
        let start = self.sent;
        self.sent = start.saturating_add(chunk).min(self.bytes.len());
        &self.bytes[start..self.sent]
    }
}

struct Worker {
    owner: TransferWindow,
    display: Display,
    atoms: Atoms,
    chunk: usize,
    owned: Option<Owned>,
    sends: Vec<SendIncr>,
}

impl Worker {
    fn open() -> Transfer<Self> {
        // SAFETY: Xlib thread support was enabled before creating either
        // connection; only this worker owns this selection connection.
        let display = Display(
            NonNull::new(unsafe { XOpenDisplay(null()) })
                .ok_or(DesktopError::ClipboardUnavailable)?,
        );
        let dpy = display.0.as_ptr();
        CONNECTION.with(|current| current.set(dpy));
        let owner = transfer_window(dpy)?;
        let atoms = Atoms::new(dpy);
        // SAFETY: live private connection; reserve space for the request header.
        let bytes = unsafe { XMaxRequestSize(dpy) }
            .saturating_mul(4)
            .saturating_sub(64);
        let chunk = usize::try_from(bytes)
            .ok()
            .filter(|&size| size >= 4096)
            .ok_or(DesktopError::ClipboardUnavailable)?
            .min(48 * 1024);
        Ok(Self {
            owner,
            display,
            atoms,
            chunk,
            owned: None,
            sends: Vec::new(),
        })
    }

    fn dpy(&self) -> Ptr {
        self.display.0.as_ptr()
    }

    fn fd(&self) -> c_int {
        // SAFETY: ready while the private connection remains alive.
        unsafe { XConnectionNumber(self.dpy()) }
    }

    fn pending(&self) -> Option<XEvent> {
        // SAFETY: only this worker consumes its initialized event queue.
        unsafe {
            if XPending(self.dpy()) == 0 {
                return None;
            }
            let mut event = XEvent { padding: [0; 24] };
            XNextEvent(self.dpy(), &mut event);
            Some(event)
        }
    }

    fn run(&mut self, wake_input: Wake, jobs: &Mailbox) -> io::Result<()> {
        loop {
            wake_input.drain()?;
            match jobs.take() {
                Next::Transfer(write) => {
                    let result = match write {
                        Some(text) => self.own(text).map(|()| None),
                        None => self.read(),
                    };
                    jobs.finish(result);
                    continue;
                }
                Next::Stop => return Ok(()),
                Next::Wait => (),
            }
            self.expire();
            if let Some(event) = self.pending() {
                self.handle(&event);
            } else {
                crate::deadline::wait_ax(
                    self.fd(),
                    wake_input.as_raw_fd(),
                    self.sends.iter().map(|x| x.end).min(),
                )?;
            }
        }
    }

    fn wait(&mut self, end: Instant, mut matches: impl FnMut(&XEvent) -> bool) -> Transfer<XEvent> {
        while Instant::now() < end {
            self.expire();
            if let Some(event) = self.pending() {
                if matches(&event) {
                    return Ok(event);
                }
                self.handle(&event);
            } else {
                let next = self
                    .sends
                    .iter()
                    .map(|x| x.end)
                    .min()
                    .map_or(end, |next| next.min(end));
                crate::deadline::wait(self.fd(), next)
                    .map_err(|_| DesktopError::ClipboardTransfer)?;
            }
        }
        Err(DesktopError::ClipboardTransfer)
    }

    fn owned_on_server(&self) -> bool {
        // SAFETY: querying the server on the clipboard connection.
        unsafe { XGetSelectionOwner(self.dpy(), self.atoms.clipboard) == self.owner.1 }
    }

    fn own(&mut self, text: String) -> Transfer<()> {
        let (window, stamp) = (self.owner.1, self.atoms.stamp);
        let end = Instant::now() + TIMEOUT;
        put8(self.dpy(), window, stamp, XA_INTEGER, &[0]);
        let event = self.wait(end, |event| property_event(event, window, stamp, NEW_VALUE))?;
        // SAFETY: the property matcher accepted only PropertyNotify on our window.
        let time = unsafe { event.property.time };
        // SAFETY: valid private selection window and its X server timestamp.
        unsafe { XSetSelectionOwner(self.dpy(), self.atoms.clipboard, window, time) };
        if !self.owned_on_server() {
            return Err(DesktopError::ClipboardUnavailable);
        }
        self.owned = Some(Owned::new(text, time));
        Ok(())
    }

    fn read(&mut self) -> Transfer<Option<String>> {
        // SAFETY: the worker owns this display.
        let owner = unsafe { XGetSelectionOwner(self.dpy(), self.atoms.clipboard) };
        if owner == 0 {
            return Ok(None);
        }
        if owner == self.owner.1 {
            return self
                .owned
                .as_ref()
                .map(|value| decode(&value.bytes, false))
                .transpose();
        }
        // A fresh hidden requestor prevents a late notification or INCR chunk
        // from an expired conversion being accepted by a later paste.
        let requestor = transfer_window(self.dpy())?;
        let (selection, property) = (self.atoms.clipboard, self.atoms.data);
        let end = Instant::now() + TIMEOUT;
        for target in [self.atoms.utf8, self.atoms.mime_utf8, XA_STRING] {
            // SAFETY: conversion queues a request for our temporary window.
            unsafe { XConvertSelection(self.dpy(), selection, target, property, requestor.1, 0) };
            let event = self.wait(end, |event| {
                // SAFETY: interpret the selection union member only on its event kind.
                unsafe {
                    event.kind == SELECTION_NOTIFY
                        && event.selection.requestor == requestor.1
                        && event.selection.selection == selection
                        && event.selection.target == target
                }
            })?;
            // SAFETY: this is the matching SelectionNotify.
            let found = unsafe { event.selection.property };
            if found == 0 {
                continue;
            }
            if found != property {
                return Err(DesktopError::ClipboardTransfer);
            }
            let header = Property::read(self.dpy(), requestor.1, property, 0, LIMIT, true)?;
            if header.kind != self.atoms.incr {
                return decode(header.bytes(target)?, target == XA_STRING).map(Some);
            }
            let [hint] = header.words(self.atoms.incr)? else {
                return Err(DesktopError::ClipboardTransfer);
            };
            if *hint > LIMIT as c_ulong {
                return Err(DesktopError::ClipboardLimit { max_bytes: LIMIT });
            }
            let mut bytes = Vec::new();
            loop {
                self.wait(end, |event| {
                    property_event(event, requestor.1, property, NEW_VALUE)
                })?;
                let chunk = Property::read(
                    self.dpy(),
                    requestor.1,
                    property,
                    0,
                    LIMIT - bytes.len(),
                    true,
                )?;
                let chunk = chunk.bytes(target)?;
                if chunk.is_empty() {
                    return decode(&bytes, target == XA_STRING).map(Some);
                }
                bytes.extend_from_slice(chunk);
            }
        }
        Ok(None)
    }

    fn handle(&mut self, event: &XEvent) {
        // SAFETY: only active members of the event union are read.
        unsafe {
            match event.kind {
                SELECTION_REQUEST => self.request(event.selection_request),
                SELECTION_CLEAR
                    if event.selection_clear.header.window == self.owner.1
                        && event.selection_clear.selection == self.atoms.clipboard
                        && !self.owned_on_server() =>
                {
                    self.owned = None
                }
                PROPERTY_NOTIFY
                    if event.property.header.send_event == 0 && event.property.state == DELETED =>
                {
                    self.advance(event.property);
                }
                DESTROY_NOTIFY if event.destroy.header.send_event == 0 => self
                    .sends
                    .retain(|send| send.window != event.destroy.window),
                _ => (),
            }
        }
    }

    fn request(&mut self, request: Request) {
        if request.header.send_event != 0 {
            return;
        }
        let property = if request.property != 0 {
            request.property
        } else {
            request.target
        };
        let valid = request.header.window == self.owner.1
            && request.selection == self.atoms.clipboard
            && self
                .owned
                .as_ref()
                .is_some_and(|owned| !older(request.time, owned.time));
        let success = if !valid {
            false
        } else if request.target == self.atoms.multiple {
            request.property != 0 && self.multiple(request.requestor, request.property)
        } else {
            self.convert(request.requestor, request.target, property)
        };
        let dpy = self.dpy();
        let mut event = XEvent { padding: [0; 24] };
        event.selection = Selection {
            kind: SELECTION_NOTIFY,
            serial: 0,
            send_event: 1,
            display: dpy,
            requestor: request.requestor,
            selection: request.selection,
            target: request.target,
            property: if success { property } else { 0 },
            time: request.time,
        };
        // SAFETY: fully initialized selection reply on this connection.
        unsafe {
            XSendEvent(dpy, request.requestor, 0, 0, &mut event);
            XFlush(dpy);
        }
    }

    fn multiple(&mut self, window: Window, property: Atom) -> bool {
        let Ok(data) = Property::read(self.dpy(), window, property, 0, MAX_PAIRS * 8, false) else {
            return false;
        };
        let Ok(pairs) = data.words(self.atoms.atom_pair) else {
            return false;
        };
        if !pairs.len().is_multiple_of(2) {
            return false;
        }
        let mut reply = Vec::from(pairs);
        for pair in 0..reply.len() / 2 {
            let (target, dest) = (pairs[pair * 2], pairs[pair * 2 + 1]);
            let unique = !pairs[..pair * 2]
                .iter()
                .skip(1)
                .step_by(2)
                .any(|&prior| prior == dest);
            // The server validates the outer MULTIPLE property, not the atom
            // numbers stored inside it. Never change a property with a bad atom.
            if dest == property
                || !unique
                || !valid_atom(self.dpy(), dest)
                || !self.convert(window, target, dest)
            {
                reply[pair * 2 + 1] = 0;
            }
        }
        put32(self.dpy(), window, property, self.atoms.atom_pair, &reply);
        true
    }

    fn convert(&mut self, window: Window, target: Atom, property: Atom) -> bool {
        let Some(owned) = &self.owned else {
            return false;
        };
        if property == 0
            || self
                .sends
                .iter()
                .any(|s| s.window == window && s.property == property)
        {
            return false;
        }
        let a = &self.atoms;
        if target == a.targets {
            let values = [
                a.targets,
                a.timestamp,
                a.multiple,
                a.utf8,
                a.mime_utf8,
                a.plain,
                a.text,
                XA_STRING,
            ];
            let count = values.len() - usize::from(owned.latin1.is_none());
            put32(self.dpy(), window, property, XA_ATOM, &values[..count]);
            return true;
        }
        if target == a.timestamp {
            put32(self.dpy(), window, property, XA_INTEGER, &[owned.time]);
            return true;
        }
        let (kind, bytes) = if target == XA_STRING {
            let Some(bytes) = &owned.latin1 else {
                return false;
            };
            (XA_STRING, bytes)
        } else if [a.utf8, a.mime_utf8, a.plain, a.text].contains(&target) {
            (if target == a.text { a.utf8 } else { target }, &owned.bytes)
        } else {
            return false;
        };
        if bytes.len() <= self.chunk {
            put8(self.dpy(), window, property, kind, bytes);
        } else {
            if self.sends.len() == MAX_SENDERS {
                return false;
            }
            // SAFETY: selecting events on the worker's *separate* connection
            // cannot overwrite the requestor's own event selection.
            unsafe { XSelectInput(self.dpy(), window, PROPERTY_MASK | STRUCTURE_MASK) };
            put32(
                self.dpy(),
                window,
                property,
                a.incr,
                &[bytes.len() as c_ulong],
            );
            self.sends.push(SendIncr {
                window,
                property,
                kind,
                bytes: bytes.clone(),
                sent: 0,
                end: Instant::now() + SEND_TIMEOUT,
            });
        }
        true
    }

    fn advance(&mut self, event: PropertyEvent) {
        let Some(index) = self
            .sends
            .iter()
            .position(|send| send.window == event.header.window && send.property == event.atom)
        else {
            return;
        };
        let dpy = self.dpy();
        let send = &mut self.sends[index];
        let (window, property, kind) = (send.window, send.property, send.kind);
        let bytes = send.next(self.chunk);
        put8(dpy, window, property, kind, bytes);
        if bytes.is_empty() {
            self.remove(index);
        }
        // SAFETY: finish this asynchronous property change on the worker display.
        unsafe {
            XFlush(dpy);
        }
    }

    fn remove(&mut self, index: usize) {
        let window = self.sends.swap_remove(index).window;
        if !self.sends.iter().any(|send| send.window == window) {
            // SAFETY: release this private connection's watch on the foreign requestor.
            unsafe { XSelectInput(self.dpy(), window, 0) };
        }
    }

    fn expire(&mut self) {
        let now = Instant::now();
        for index in (0..self.sends.len()).rev() {
            if self.sends[index].end <= now {
                self.remove(index);
            }
        }
    }
}

fn property_event(event: &XEvent, window: Window, atom: Atom, state: c_int) -> bool {
    // SAFETY: inspect the property union member only for PropertyNotify.
    unsafe {
        event.kind == PROPERTY_NOTIFY
            && event.property.header.send_event == 0
            && event.property.header.window == window
            && event.property.atom == atom
            && event.property.state == state
    }
}

fn valid_atom(dpy: Ptr, atom: Atom) -> bool {
    if atom == 0 {
        return false;
    }
    // SAFETY: synchronous atom lookup on the worker's live connection.
    let name = unsafe { XGetAtomName(dpy, atom) };
    if name.is_null() {
        return false;
    }
    // SAFETY: XGetAtomName allocated this name with Xlib.
    unsafe { XFree(name.cast()) };
    true
}

fn put8(dpy: Ptr, window: Window, property: Atom, kind: Atom, bytes: &[u8]) {
    // SAFETY: format 8 takes one byte per element; our limits fit in c_int.
    unsafe {
        XChangeProperty(
            dpy,
            window,
            property,
            kind,
            8,
            0,
            bytes.as_ptr(),
            bytes.len() as c_int,
        );
    }
}

fn put32(dpy: Ptr, window: Window, property: Atom, kind: Atom, words: &[c_ulong]) {
    // SAFETY: the Xlib API reads one native long per protocol word.
    unsafe {
        XChangeProperty(
            dpy,
            window,
            property,
            kind,
            32,
            0,
            words.as_ptr().cast(),
            words.len() as c_int,
        );
    }
}

fn decode(bytes: &[u8], latin1: bool) -> Transfer<String> {
    if bytes.contains(&0) {
        return Err(DesktopError::InvalidClipboardText);
    }
    let projected_len = bytes.len()
        + if latin1 {
            bytes.iter().filter(|&&b| b > 127).count()
        } else {
            0
        };
    if projected_len > LIMIT {
        return Err(DesktopError::ClipboardLimit { max_bytes: LIMIT });
    }
    let text = if latin1 {
        bytes.iter().copied().map(char::from).collect()
    } else {
        std::str::from_utf8(bytes)
            .map_err(|_| DesktopError::InvalidClipboardText)?
            .to_owned()
    };
    Ok(text)
}

fn older(time: c_ulong, reference: c_ulong) -> bool {
    time != 0 && ((time as u32).wrapping_sub(reference as u32) as i32) < 0
}

// Separate process fixture: the ordinary Gallery has no test hook.
#[cfg(feature = "shell-fixtures")]
pub(crate) fn probe(path: Option<&std::path::Path>) -> Result<()> {
    use std::io::{Read, Write};

    enable_threads()?;
    // SAFETY: the development runner owns global Xlib setup for this process.
    PREVIOUS_ERROR_HANDLER.get_or_init(|| unsafe { XSetErrorHandler(Some(handle_x_error)) });
    let mut clipboard = Clipboard::default();
    if let Some(path) = path {
        let mut text = String::new();
        std::fs::File::open(path)?
            .take((LIMIT + 1) as u64)
            .read_to_string(&mut text)?;
        clipboard.write_text(&text)?;
        println!("clipboard ready");
        io::stdout().flush()?;
        io::stdin().read_line(&mut String::new())?;
    } else if let Some(text) = clipboard.read_text()? {
        io::stdout().write_all(text.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mailbox_drops_timed_out_work_and_completes_the_next_request() {
        let mailbox = Mailbox::default();
        let wake = Wake::new().unwrap();
        assert!(matches!(
            mailbox.submit(Some("expired".into()), &wake, Duration::ZERO),
            Err(DesktopError::ClipboardTransfer)
        ));
        wake.drain().unwrap();
        assert!(matches!(mailbox.take(), Next::Wait));

        *mailbox.slot.lock().unwrap() = Slot::Abandoned;
        assert!(matches!(
            mailbox.submit(None, &wake, Duration::ZERO),
            Err(DesktopError::ClipboardUnavailable)
        ));
        mailbox.finish(Ok(Some("late".into())));
        assert!(matches!(mailbox.take(), Next::Wait));

        thread::scope(|scope| {
            let worker = scope.spawn(|| {
                assert!(
                    crate::deadline::wait(
                        wake.as_raw_fd(),
                        Instant::now() + Duration::from_secs(2)
                    )
                    .unwrap()
                );
                wake.drain().unwrap();
                assert!(matches!(mailbox.take(), Next::Transfer(None)));
                mailbox.finish(Ok(Some("新".into())));
            });
            assert_eq!(
                mailbox
                    .submit(None, &wake, Duration::from_secs(2))
                    .unwrap()
                    .as_deref(),
                Some("新")
            );
            worker.join().unwrap();
        });
        mailbox.close();
        assert!(matches!(mailbox.take(), Next::Stop));
    }

    #[test]
    fn chunk_boundaries_do_not_truncate_text_and_zero_terminates_after_exact_multiple() {
        let data: Arc<[u8]> = Arc::from("界x😀".as_bytes());
        let mut transfer = SendIncr {
            window: 0,
            property: 0,
            kind: 0,
            bytes: data.clone(),
            sent: 0,
            end: Instant::now(),
        };
        let mut result = Vec::new();
        for _ in 0..4 {
            result.extend_from_slice(transfer.next(2));
        }
        assert!(transfer.next(2).is_empty());
        assert_eq!(decode(&result, false).unwrap(), "界x😀");
        assert!(decode(&[0], true).is_err());
        assert_eq!(decode(&[0xe9], true).unwrap(), "é");
    }

    #[test]
    fn timestamp_is_wrap_aware_and_utf8_limit_applies_to_latin1_fallback() {
        assert!(older(u32::MAX as c_ulong, 4));
        assert!(!older(4, u32::MAX as c_ulong));
        assert!(!older(0, 4));
        assert!(matches!(
            decode(&vec![0xff; LIMIT / 2 + 1], true),
            Err(DesktopError::ClipboardLimit { .. })
        ));
    }
}
