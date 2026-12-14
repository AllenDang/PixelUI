#[cfg(feature = "widget-probe")]
use crate::keyboard::{line_edge, printable};
#[cfg(feature = "shell-fixtures")]
use crate::{HEIGHT, PEER_TITLE, TITLE, WIDTH};
use crate::{Result, contents::Contents, keyboard::navigation};
#[cfg(feature = "gallery-ax-probe")]
mod accessibility;
#[cfg(feature = "gallery-xlib-clipboard-probe")]
pub(crate) mod clipboard;
#[cfg(feature = "gallery-probe")]
mod drop;
#[cfg(feature = "gallery-probe")]
mod gallery;
#[cfg(feature = "gallery-probe")]
mod property;
#[cfg(feature = "widget-probe")]
use pixelui::input::Shortcut;
use pixelui::{
    input::{Input, Key, Phase, PointerButton},
    raster::ExtentPx,
    scene::{PointPx, RectPx},
};
use std::{
    ffi::{CString, c_char, c_int, c_long, c_uchar, c_uint, c_ulong, c_void},
    ptr::{NonNull, null, null_mut},
    sync::OnceLock,
};

type Ptr = *mut c_void;
type Window = c_ulong;

#[repr(C)]
struct XErrorEvent {
    kind: c_int,
    display: Ptr,
    resource: c_ulong,
    serial: c_ulong,
    error_code: c_uchar,
    request_code: c_uchar,
    minor_code: c_uchar,
}

type ErrorHandler = Option<unsafe extern "C" fn(Ptr, *mut XErrorEvent) -> c_int>;
static PREVIOUS_ERROR_HANDLER: OnceLock<ErrorHandler> = OnceLock::new();

unsafe extern "C" fn handle_x_error(display: Ptr, event: *mut XErrorEvent) -> c_int {
    // SAFETY: Xlib invokes the handler with a live event. All other failures
    // are delegated untouched to the handler that Xlib returned at install.
    unsafe {
        let error = &*event;
        if error.error_code == 9 && error.request_code == 72 {
            // BadDrawable from PutImage: the server can destroy our Window
            // before its DestroyNotify is dispatched. The dead window and
            // its damage journal are removed when that notification arrives.
            return 0;
        }
        #[cfg(feature = "gallery-probe")]
        if error.error_code == 3 && matches!(error.request_code, 4 | 20 | 25) {
            // XDND uses properties and replies on windows which a different
            // client can destroy between messages. Cleanup is idempotent.
            return 0;
        }
        #[cfg(feature = "gallery-xlib-clipboard-probe")]
        if clipboard::expected_x_error(display, error.error_code, error.request_code) {
            return 0;
        }
        #[cfg(feature = "gallery-ax-probe")]
        if error.error_code == 3 && error.request_code == 40 {
            // Ignore a client-bounds translation racing DestroyNotify.
            return 0;
        }
        if let Some(Some(previous)) = PREVIOUS_ERROR_HANDLER.get() {
            return previous(display, event);
        }
    }
    std::process::abort()
}

#[repr(C)]
union XEvent {
    kind: c_int,
    client: ClientMessage,
    destroy: Destroy,
    header: Header,
    configure: Configure,
    expose: Expose,
    pointer: Pointer,
    #[cfg(feature = "gallery-probe")]
    selection: drop::Selection,
    #[cfg(feature = "gallery-xlib-clipboard-probe")]
    selection_request: clipboard::Request,
    #[cfg(feature = "gallery-xlib-clipboard-probe")]
    selection_clear: clipboard::Clear,
    #[cfg(feature = "gallery-probe")]
    property: property::PropertyEvent,
    padding: [c_long; 24],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ClientMessage {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Ptr,
    window: Window,
    message_type: c_ulong,
    format: c_int,
    words: [c_long; 5],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Header {
    kind: c_int,
    serial: c_ulong,
    send_event: c_int,
    display: Ptr,
    window: Window,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Destroy {
    header: Header,
    window: Window,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Configure {
    header: Header,
    window: Window,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Expose {
    header: Header,
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Pointer {
    header: Header,
    root: Window,
    subwindow: Window,
    time: c_ulong,
    x: c_int,
    y: c_int,
    x_root: c_int,
    y_root: c_int,
    state: c_uint,
    // Common XButtonEvent/XKeyEvent ABI: button or keycode. Other variants
    // only use the common prefix through y and never read this field.
    detail: c_uint,
}

#[link(name = "libX11.so.6", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn XOpenDisplay(name: *const c_char) -> Ptr;
    fn XCloseDisplay(display: Ptr) -> c_int;
    fn XDefaultScreen(display: Ptr) -> c_int;
    fn XDefaultRootWindow(display: Ptr) -> Window;
    fn XDefaultDepth(display: Ptr, screen: c_int) -> c_int;
    fn XDefaultVisual(display: Ptr, screen: c_int) -> Ptr;
    fn XCreateSimpleWindow(
        display: Ptr,
        parent: Window,
        x: c_int,
        y: c_int,
        width: c_uint,
        height: c_uint,
        border_width: c_uint,
        border: c_ulong,
        background: c_ulong,
    ) -> Window;
    fn XStoreName(display: Ptr, window: Window, title: *const c_char) -> c_int;
    fn XChangeProperty(
        display: Ptr,
        window: Window,
        property: c_ulong,
        r#type: c_ulong,
        format: c_int,
        mode: c_int,
        data: *const c_uchar,
        len: c_int,
    ) -> c_int;
    #[cfg(feature = "gallery-probe")]
    fn XGetInputFocus(display: Ptr, focused: *mut Window, revert: *mut c_int) -> c_int;
    fn XCreateGC(display: Ptr, window: Window, mask: c_ulong, values: Ptr) -> Ptr;
    fn XCreateImage(
        display: Ptr,
        visual: Ptr,
        depth: c_uint,
        format: c_int,
        offset: c_int,
        data: *mut c_char,
        width: c_uint,
        height: c_uint,
        bitmap_pad: c_int,
        stride: c_int,
    ) -> Ptr;
    fn XDestroyImage(image: Ptr) -> c_int;
    fn XPutPixel(image: Ptr, x: c_int, y: c_int, pixel: c_ulong) -> c_int;
    fn XPutImage(
        display: Ptr,
        window: Window,
        gc: Ptr,
        image: Ptr,
        src_x: c_int,
        src_y: c_int,
        dest_x: c_int,
        dest_y: c_int,
        width: c_uint,
        height: c_uint,
    ) -> c_int;
    fn XSelectInput(display: Ptr, window: Window, mask: c_long) -> c_int;
    fn XSetWMProtocols(
        display: Ptr,
        window: Window,
        protocols: *mut c_ulong,
        count: c_int,
    ) -> c_int;
    fn XInternAtom(display: Ptr, name: *const c_char, only_if_exists: c_int) -> c_ulong;
    fn XkbLookupKeySym(
        display: Ptr,
        code: c_uchar,
        state: c_uint,
        mods: *mut c_uint,
        symbol: *mut c_ulong,
    ) -> c_int;
    fn XkbSetDetectableAutoRepeat(display: Ptr, detectable: c_int, supported: *mut c_int) -> c_int;
    fn XMapWindow(display: Ptr, window: Window) -> c_int;
    fn XDestroyWindow(display: Ptr, window: Window) -> c_int;
    fn XFreeGC(display: Ptr, gc: Ptr) -> c_int;
    fn XNextEvent(display: Ptr, event: *mut XEvent) -> c_int;
    fn XPeekEvent(display: Ptr, event: *mut XEvent) -> c_int;
    fn XPending(display: Ptr) -> c_int;
    #[cfg(any(feature = "atspi-transport", feature = "gallery-probe"))]
    fn XConnectionNumber(display: Ptr) -> c_int;
    fn XFlush(display: Ptr) -> c_int;
    #[cfg(feature = "xim-probe")]
    fn XFilterEvent(event: *mut XEvent, window: Window) -> c_int;
    fn XSetErrorHandler(handler: ErrorHandler) -> ErrorHandler;
}
unsafe extern "C" {
    fn calloc(count: usize, length: usize) -> Ptr;
    fn free(bytes: Ptr);
}

struct Display(NonNull<c_void>);
impl Drop for Display {
    fn drop(&mut self) {
        // SAFETY: owns one live opened Xlib display and all server resources on it.
        unsafe {
            XCloseDisplay(self.0.as_ptr());
        }
    }
}
struct Image(NonNull<c_void>);
impl Drop for Image {
    fn drop(&mut self) {
        // SAFETY: XDestroyImage also frees the C allocation handed to XCreateImage.
        unsafe {
            XDestroyImage(self.0.as_ptr());
        }
    }
}

const EVENT_MASK: c_long = 0x7f | (1 << 15) | (1 << 17) | (1 << 21);

struct ProbeWindow<'a> {
    display: &'a Display,
    window: Window,
    gc: NonNull<c_void>,
    frame: Contents,
    image: Option<(ExtentPx, Image)>,
    #[cfg(feature = "gallery-ax-probe")]
    ax: Option<crate::gallery_ax::WindowAdapter>,
    #[cfg(feature = "gallery-probe")]
    incoming: drop::Incoming,
    #[cfg(feature = "xim-probe")]
    xim: Option<crate::xim::WindowInput<'a>>,
}

impl<'a> ProbeWindow<'a> {
    fn prepare(
        display: &'a Display,
        #[cfg(feature = "shell-fixtures")] title: &str,
        x: c_int,
        mut close: c_ulong,
        mut frame: Contents,
    ) -> Result<Self> {
        let (title, width, height) = match &frame {
            #[cfg(feature = "shell-fixtures")]
            Contents::Toggle(_) => (title, WIDTH as u32, HEIGHT as u32),
            #[cfg(feature = "widget-probe")]
            Contents::Editor(frame) => {
                let options = frame.options();
                (options.title.as_str(), options.width, options.height)
            }
        };
        let title = CString::new(title)?;
        if !(1..=4096).contains(&width) || !(1..=4096).contains(&height) {
            return Err("X11 experimental window outside supported dimensions".into());
        }
        frame.resize(width as i32, height as i32, 1)?;
        let dpy = display.0.as_ptr();
        // SAFETY: main-thread access to the open display. Connection teardown
        // destroys all server windows, including any on the error path.
        unsafe {
            let root = XDefaultRootWindow(dpy);
            let window = XCreateSimpleWindow(dpy, root, x, 0, width, height, 0, 0, 0);
            if window == 0 {
                return Err("X11 window creation failed".into());
            }
            XStoreName(dpy, window, title.as_ptr());
            let name = XInternAtom(dpy, c"_NET_WM_NAME".as_ptr(), 0);
            let utf8 = XInternAtom(dpy, c"UTF8_STRING".as_ptr(), 0);
            XChangeProperty(
                dpy,
                window,
                name,
                utf8,
                8,
                0,
                title.as_bytes().as_ptr(),
                c_int::try_from(title.as_bytes().len())?,
            );
            let pid = XInternAtom(dpy, c"_NET_WM_PID".as_ptr(), 0);
            let cardinal = XInternAtom(dpy, c"CARDINAL".as_ptr(), 0);
            let value = c_ulong::from(std::process::id());
            XChangeProperty(
                dpy,
                window,
                pid,
                cardinal,
                32,
                0,
                (&value as *const c_ulong).cast(),
                1,
            );
            XSelectInput(dpy, window, EVENT_MASK);
            XSetWMProtocols(dpy, window, &mut close, 1);
            let gc = NonNull::new(XCreateGC(dpy, window, 0, null_mut()))
                .ok_or("X11 GC creation failed")?;
            Ok(Self {
                display,
                window,
                gc,
                frame,
                image: None,
                #[cfg(feature = "gallery-ax-probe")]
                ax: None,
                #[cfg(feature = "gallery-probe")]
                incoming: drop::Incoming::default(),
                #[cfg(feature = "xim-probe")]
                xim: None,
            })
        }
    }

    fn show(&self) {
        // SAFETY: this owns a live window on the borrowed open display.
        unsafe { XMapWindow(self.display.0.as_ptr(), self.window) };
    }

    #[cfg(feature = "gallery-probe")]
    fn attach_gallery(
        &mut self,
        method: Option<&'a crate::xim::Method>,
        drops: Option<&drop::Atoms>,
        #[cfg(feature = "gallery-ax-probe")] mailbox: Option<&mut crate::gallery_ax::Mailbox>,
    ) -> Result<()> {
        if let Some(method) = method {
            self.attach_ime(
                method,
                #[cfg(feature = "shell-fixtures")]
                None,
                #[cfg(feature = "shell-fixtures")]
                false,
            )?;
        }
        if let Some(drops) = drops {
            drops.advertise(self.display, self.window);
        }
        #[cfg(feature = "gallery-ax-probe")]
        if let Some(mailbox) = mailbox {
            self.attach_accessibility(mailbox);
        }
        Ok(())
    }

    #[cfg(feature = "xim-probe")]
    fn attach_ime(
        &mut self,
        method: &'a crate::xim::Method,
        #[cfg(feature = "shell-fixtures")] log: Option<&'static str>,
        #[cfg(feature = "shell-fixtures")] standalone: bool,
    ) -> Result<()> {
        let context = method.context(
            self.window,
            #[cfg(feature = "shell-fixtures")]
            log,
            #[cfg(feature = "shell-fixtures")]
            standalone,
        )?;
        // SAFETY: live top-level on the borrowed Xlib display.
        unsafe {
            XSelectInput(
                self.display.0.as_ptr(),
                self.window,
                EVENT_MASK | context.filter_mask(),
            );
        }
        self.xim = Some(context);
        Ok(())
    }
}

impl Drop for ProbeWindow<'_> {
    fn drop(&mut self) {
        // SAFETY: the GC is owned here and the borrowed display stays live.
        unsafe {
            XFreeGC(self.display.0.as_ptr(), self.gc.as_ptr());
        }
    }
}

#[cfg(feature = "shell-fixtures")]
pub enum Mode {
    Single,
    Pair,
    #[cfg(feature = "atspi-transport")]
    Atspi,
    #[cfg(feature = "xim-probe")]
    XimPair,
    #[cfg(feature = "widget-probe")]
    WidgetXimPair,
}

#[cfg(feature = "shell-fixtures")]
pub fn run(mode: Mode) -> Result<()> {
    run_mode::<false>(
        mode,
        #[cfg(feature = "gallery-probe")]
        None,
    )
}

#[cfg(feature = "gallery-probe")]
pub(super) fn run_desktop(startup: crate::Startup) -> Result<()> {
    run_mode::<true>(
        #[cfg(feature = "shell-fixtures")]
        Mode::Single,
        Some(startup),
    )
}

fn run_mode<const GALLERY: bool>(
    #[cfg(feature = "shell-fixtures")] mode: Mode,
    #[cfg(feature = "gallery-probe")] startup: Option<crate::Startup>,
) -> Result<()> {
    #[cfg(feature = "shell-fixtures")]
    let pair = !GALLERY
        && match mode {
            Mode::Single => false,
            Mode::Pair => true,
            #[cfg(feature = "atspi-transport")]
            Mode::Atspi => false,
            #[cfg(feature = "xim-probe")]
            Mode::XimPair => true,
            #[cfg(feature = "widget-probe")]
            Mode::WidgetXimPair => true,
        };
    #[cfg(all(feature = "xim-probe", feature = "shell-fixtures"))]
    let widget = GALLERY
        || match mode {
            #[cfg(feature = "widget-probe")]
            Mode::WidgetXimPair => true,
            _ => false,
        };
    #[cfg(feature = "gallery-probe")]
    let gallery = GALLERY;
    #[cfg(feature = "gallery-probe")]
    let (mut host, initial) = startup.unzip();
    #[cfg(feature = "gallery-xlib-clipboard-probe")]
    let mut clipboard = gallery.then(clipboard::Clipboard::default);
    #[cfg(all(
        feature = "gallery-probe",
        not(feature = "gallery-xlib-clipboard-probe")
    ))]
    let mut clipboard = gallery.then(pixelui::desktop::NativeX11SystemClipboard::default);
    #[cfg(feature = "shell-fixtures")]
    let contents = |title: &str| {
        #[cfg(feature = "widget-probe")]
        if widget {
            return Contents::editor(title);
        }
        let _ = title;
        Contents::toggle()
    };
    #[cfg(feature = "gallery-xlib-clipboard-probe")]
    if gallery {
        clipboard::enable_threads()?;
    }
    // SAFETY: main-thread-only Xlib calls. Each pointer is checked immediately
    // after allocation. The C image owns enough tightly packed, 32-bit rows for
    // the supported probe depth; all pixel writes are within that extent.
    unsafe {
        let display = Display(NonNull::new(XOpenDisplay(null())).ok_or("no X11 display")?);
        let dpy = display.0.as_ptr();
        // The standalone probe owns the Xlib connections; the production
        // PixelUI library doesn't install this process-wide callback.
        PREVIOUS_ERROR_HANDLER.get_or_init(|| XSetErrorHandler(Some(handle_x_error)));
        let screen = XDefaultScreen(dpy);
        if XDefaultDepth(dpy, screen) != 24 {
            return Err("probe expects a 24-bit X11 visual".into());
        }
        let detectable_repeat = XkbSetDetectableAutoRepeat(dpy, 1, null_mut()) != 0;
        let close = XInternAtom(dpy, c"WM_DELETE_WINDOW".as_ptr(), 0);
        let protocols = XInternAtom(dpy, c"WM_PROTOCOLS".as_ptr(), 0);
        let visual = XDefaultVisual(dpy, screen);
        #[cfg(all(feature = "xim-probe", feature = "shell-fixtures"))]
        let method = (widget || matches!(mode, Mode::XimPair))
            .then(|| crate::xim::Method::open(dpy))
            .transpose()?;
        #[cfg(not(feature = "shell-fixtures"))]
        let method = Some(crate::xim::Method::open(dpy)?);
        let mut windows = Vec::new();
        #[cfg(feature = "gallery-probe")]
        if let Some(initial) = initial {
            for (index, frame) in initial.enumerate() {
                windows.push(ProbeWindow::prepare(
                    &display,
                    #[cfg(feature = "shell-fixtures")]
                    TITLE,
                    if index == 0 { 0 } else { 28 },
                    close,
                    Contents::Editor(frame),
                )?);
            }
        }
        #[cfg(feature = "shell-fixtures")]
        if !GALLERY {
            windows.push(ProbeWindow::prepare(
                &display,
                TITLE,
                0,
                close,
                contents(TITLE)?,
            )?);
            if pair {
                windows.push(ProbeWindow::prepare(
                    &display,
                    PEER_TITLE,
                    WIDTH + 40,
                    close,
                    contents(PEER_TITLE)?,
                )?);
            }
        }
        #[cfg(feature = "gallery-probe")]
        let drops = gallery.then(|| drop::Atoms::new(&display));
        #[cfg(feature = "gallery-ax-probe")]
        let mut mailbox = gallery.then(crate::gallery_ax::Mailbox::new).transpose()?;
        #[cfg(feature = "gallery-probe")]
        if gallery {
            for entry in &mut windows {
                entry.attach_gallery(
                    method.as_ref(),
                    drops.as_ref(),
                    #[cfg(feature = "gallery-ax-probe")]
                    mailbox.as_mut(),
                )?;
            }
        }
        #[cfg(all(feature = "xim-probe", feature = "shell-fixtures"))]
        if !GALLERY && let Some(method) = &method {
            for (entry, title) in windows.iter_mut().zip([TITLE, PEER_TITLE]) {
                entry.attach_ime(method, Some(title), !widget)?;
            }
        }
        for entry in &windows {
            entry.show();
        }
        XFlush(dpy);
        #[cfg(feature = "atspi-transport")]
        let mut bridge = matches!(mode, Mode::Atspi)
            .then(|| crate::ax::Bridge::open(XConnectionNumber(dpy)))
            .transpose()?;
        let mut event = XEvent { padding: [0; 24] };
        let mut keys_down = [false; 256];
        while !windows.is_empty() {
            #[cfg(feature = "gallery-ax-probe")]
            let mut ax_event = None;
            #[cfg(feature = "gallery-ax-probe")]
            if let Some(mailbox) = mailbox.as_mut() {
                while let Some((id, message)) = mailbox.take()? {
                    if let Some(window) = windows
                        .iter()
                        .find(|entry| entry.ax.as_ref().is_some_and(|ax| ax.id == id))
                    {
                        ax_event = Some((window.window, message));
                        break;
                    }
                }
            }
            #[cfg(feature = "gallery-probe")]
            if gallery {
                let now = std::time::Instant::now();
                let mut deadline = None;
                for window in &mut windows {
                    if let Some(drops) = &drops {
                        let next = window
                            .incoming
                            .deadline(drops, &display, window.window, now);
                        deadline = deadline.into_iter().chain(next).min();
                    }
                    if let Some(frame) = window.frame.widget_mut() {
                        let (next, changed) = frame.tick(now, true);
                        deadline = deadline.into_iter().chain(next).min();
                        if changed {
                            #[cfg(feature = "gallery-ax-probe")]
                            if let Some(ax) = window.ax.as_mut() {
                                ax.update(frame, false);
                            }
                            window.present(visual, None)?;
                        }
                    }
                }
                #[cfg(feature = "gallery-ax-probe")]
                if let Some(mailbox) = &mailbox
                    && ax_event.is_none()
                    && XPending(dpy) == 0
                {
                    crate::deadline::wait_ax(XConnectionNumber(dpy), mailbox.fd(), deadline)?;
                    continue;
                }
                #[cfg(feature = "gallery-ax-probe")]
                let deadline = deadline.filter(|_| ax_event.is_none());
                if let Some(deadline) = deadline
                    && XPending(dpy) == 0
                {
                    crate::deadline::wait(XConnectionNumber(dpy), deadline)?;
                    continue;
                }
            }
            let mut expose = None;
            #[cfg(not(feature = "atspi-transport"))]
            let from_ax = false;
            #[cfg(feature = "atspi-transport")]
            let from_ax = if let Some(bridge) = bridge.as_mut() {
                let mut pending = bridge.dispatch(false);
                while pending == 0 && XPending(dpy) == 0 {
                    pending = bridge.dispatch(true);
                }
                for _ in 0..pending {
                    windows[0].frame.toggle_fixture()?.activate()?;
                }
                pending > 0
            } else {
                false
            };
            #[cfg(feature = "gallery-ax-probe")]
            let ax_window = ax_event.as_ref().map(|(window, _)| *window);
            #[cfg(not(feature = "gallery-ax-probe"))]
            let ax_window: Option<Window> = None;
            let mut repeat = false;
            let (selected, _private_key) = if let Some(window) = ax_window {
                (window, false)
            } else if from_ax {
                (windows[0].window, false)
            } else {
                XNextEvent(dpy, &mut event);
                if event.kind == 3 && !detectable_repeat && XPending(dpy) != 0 {
                    let mut next = XEvent { padding: [0; 24] };
                    XPeekEvent(dpy, &mut next);
                    if next.kind == 2
                        && next.pointer.time == event.pointer.time
                        && next.pointer.detail == event.pointer.detail
                        && next.header.window == event.header.window
                    {
                        continue;
                    }
                }
                if event.kind == 3
                    && let Some(down) = keys_down.get_mut(event.pointer.detail as usize)
                {
                    *down = false;
                } else if event.kind == 10 {
                    keys_down.fill(false);
                }
                // The XIM protocol still receives its non-key events. Never
                // offer a raw key from the focused private editor to Xlib's
                // IM filter, even if our XIC has already been unfocused.
                #[cfg(feature = "widget-probe")]
                let private_key = matches!(event.kind, 2 | 3)
                    && windows.iter().any(|entry| {
                        entry.window == event.header.window
                            && matches!(&entry.frame, Contents::Editor(panel) if panel.private_text_focus())
                    });
                #[cfg(not(feature = "widget-probe"))]
                let private_key = false;
                #[cfg(feature = "xim-probe")]
                if !private_key && method.is_some() && XFilterEvent(&mut event, 0) != 0 {
                    continue;
                }
                // XIM can filter and forward the same press. Count only the
                // delivered press, but still clear a physical release it consumes.
                if event.kind == 2
                    && let Some(down) = keys_down.get_mut(event.pointer.detail as usize)
                {
                    repeat = std::mem::replace(down, true);
                }
                let window = match event.kind {
                    17 => event.destroy.window,
                    22 => event.configure.window,
                    #[cfg(feature = "gallery-probe")]
                    31 => event.selection.requestor,
                    #[cfg(feature = "gallery-probe")]
                    property::PROPERTY_NOTIFY => event.property.header.window,
                    2..=10 | 12 | 33 => event.header.window,
                    _ => continue,
                };
                (window, private_key)
            };
            let from_ax = from_ax || ax_window.is_some();
            let Some(index) = windows.iter().position(|entry| {
                #[cfg(feature = "gallery-probe")]
                if !from_ax && matches!(event.kind, 31 | property::PROPERTY_NOTIFY) {
                    return entry.incoming.requestor() == Some(selected);
                }
                entry.window == selected
            }) else {
                continue;
            };
            if !from_ax && event.kind == 17 {
                #[cfg(feature = "gallery-probe")]
                if let Some(drops) = &drops {
                    windows[index].incoming.cancel(drops, &display, selected);
                }
                windows.swap_remove(index);
                continue;
            }
            if !from_ax && event.kind == 33 {
                let message = event.client;
                if message.message_type == protocols
                    && message.format == 32
                    && message.words[0] as c_ulong == close
                {
                    #[cfg(feature = "gallery-probe")]
                    if let Some(drops) = &drops {
                        windows[index].incoming.cancel(drops, &display, selected);
                    }
                    drop(windows.swap_remove(index));
                    XDestroyWindow(dpy, selected);
                } else {
                    #[cfg(feature = "gallery-probe")]
                    if let Some(drops) = &drops {
                        windows[index].incoming.message(drops, &display, message);
                    }
                }
                continue;
            }
            let entry = &mut windows[index];
            #[cfg(feature = "widget-probe")]
            let before = entry.frame.widget_mut().and_then(|panel| panel.text_node());
            #[cfg(feature = "gallery-ax-probe")]
            let initial = matches!(
                ax_event.as_ref(),
                Some((_, crate::gallery_ax::Event::Snapshot))
            );
            #[cfg(feature = "gallery-ax-probe")]
            if let Some((_, crate::gallery_ax::Event::Action(request))) = ax_event
                && let Some(frame) = entry.frame.widget_mut()
            {
                frame.accessibility_action(request);
            }
            #[cfg(not(feature = "xim-probe"))]
            let ime_handled = false;
            #[cfg(feature = "xim-probe")]
            let ime_handled = if !from_ax
                && !_private_key
                && let Some(context) = entry.xim.as_mut()
            {
                match event.kind {
                    #[cfg(feature = "shell-fixtures")]
                    9 | 10 if !widget => {
                        context.focus(event.kind == 9);
                        false
                    }
                    2 => context.key(
                        std::ptr::addr_of_mut!(event).cast(),
                        event.pointer.state,
                        &mut entry.frame,
                    )?,
                    _ => false,
                }
            } else {
                false
            };
            let ProbeWindow { frame, .. } = entry;
            if !from_ax && !ime_handled {
                match event.kind {
                    2 | 3 => {
                        let event_data = event.pointer;
                        let mut symbol = 0;
                        let mut consumed = 0;
                        if let Ok(code) = c_uchar::try_from(event_data.detail)
                            && XkbLookupKeySym(
                                dpy,
                                code,
                                event_data.state,
                                &mut consumed,
                                &mut symbol,
                            ) != 0
                            && let Ok(symbol) = u32::try_from(symbol)
                        {
                            let shift = event_data.state & 1 != 0;
                            let key = navigation(symbol, shift);
                            #[cfg(feature = "widget-probe")]
                            let key = if event.kind == 2 {
                                key_after_local_editor(
                                    frame,
                                    event_data.state,
                                    symbol,
                                    key,
                                    _private_key,
                                    repeat,
                                )
                            } else {
                                key
                            };
                            if let Some(key) = key.filter(|key| !repeat || *key != Key::Space) {
                                let phase = if event.kind == 2 {
                                    Phase::Pressed
                                } else {
                                    Phase::Released
                                };
                                frame.input(Input::Key { key, phase })?;
                            }
                        }
                    }
                    4 | 5 => {
                        let button = event.pointer;
                        let position = PointPx {
                            x: button.x,
                            y: button.y,
                        };
                        frame.input(Input::PointerMoved { position })?;
                        if button.detail == 1 {
                            let phase = if event.kind == 4 {
                                Phase::Pressed
                            } else {
                                Phase::Released
                            };
                            frame.input(Input::PointerButton {
                                button: PointerButton::Primary,
                                phase,
                            })?;
                        } else if let Some(button) = match button.detail {
                            2 => Some(PointerButton::Middle),
                            3 => Some(PointerButton::Secondary),
                            _ => None,
                        } {
                            let phase = if event.kind == 4 {
                                Phase::Pressed
                            } else {
                                Phase::Released
                            };
                            frame.input(Input::PointerButton { button, phase })?;
                        } else if event.kind == 4 {
                            let (delta_x_px, delta_y_px) = match button.detail {
                                4 => (0, -32),
                                5 => (0, 32),
                                6 => (-32, 0),
                                7 => (32, 0),
                                _ => (0, 0),
                            };
                            if delta_x_px != 0 || delta_y_px != 0 {
                                frame.input(Input::Scroll {
                                    delta_x_px,
                                    delta_y_px,
                                })?;
                            }
                        }
                    }
                    6 | 7 => {
                        let p = event.pointer;
                        frame.input(Input::PointerMoved {
                            position: PointPx { x: p.x, y: p.y },
                        })?;
                    }
                    8 => frame.input(Input::PointerLeft)?,
                    9 | 10 => frame.input(Input::WindowFocused {
                        focused: event.kind == 9,
                    })?,
                    12 => {
                        let e = event.expose;
                        expose = Some(RectPx {
                            left: e.x,
                            top: e.y,
                            right: e.x.saturating_add(e.width),
                            bottom: e.y.saturating_add(e.height),
                        });
                    }
                    22 => {
                        let e = event.configure;
                        frame.resize(e.width, e.height, 1)?;
                    }
                    _ => {}
                }
            }
            #[cfg(feature = "gallery-ax-probe")]
            if !from_ax && event.kind == 22 {
                let e = event.configure;
                entry.accessibility_bounds(f64::from(e.width), f64::from(e.height));
            }
            #[cfg(feature = "gallery-probe")]
            let children =
                if let (Some(host), Some(clipboard)) = (host.as_mut(), clipboard.as_mut()) {
                    let files = if !from_ax && let Some(drops) = &drops {
                        let transfer = match event.kind {
                            31 => Some(drop::TransferEvent::Selection(event.selection)),
                            property::PROPERTY_NOTIFY => {
                                Some(drop::TransferEvent::Property(event.property))
                            }
                            _ => None,
                        };
                        transfer.map_or_else(Vec::new, |transfer| {
                            entry
                                .incoming
                                .received(drops, &display, entry.window, transfer)
                        })
                    } else {
                        Vec::new()
                    };
                    let mut children = Vec::new();
                    for file in files.into_iter().map(Some).chain(std::iter::once(None)) {
                        children.extend(gallery::dispatch(
                            entry,
                            host,
                            #[cfg(not(feature = "gallery-gio-chooser-probe"))]
                            screen,
                            file,
                            clipboard,
                        )?);
                    }
                    children
                } else {
                    Vec::new()
                };
            #[cfg(feature = "widget-probe")]
            if let Some(panel) = entry.frame.widget_mut()
                && let Some(context) = entry.xim.as_mut()
            {
                let after = panel.text_node();
                if before.is_some() && after.is_some() && before != after {
                    context.reset();
                }
                context.focus(after.is_some());
            }
            #[cfg(feature = "atspi-transport")]
            if let Some(bridge) = bridge.as_mut() {
                let (checked, focused) = entry.frame.toggle_fixture()?.accessible_state();
                bridge.update(checked, focused);
            }
            #[cfg(feature = "gallery-ax-probe")]
            if let Some(ax) = entry.ax.as_mut()
                && let Some(frame) = entry.frame.widget_mut()
            {
                ax.update(frame, initial);
            }
            entry.present(visual, expose)?;
            #[cfg(feature = "gallery-probe")]
            for child in children {
                let mut next = ProbeWindow::prepare(
                    &display,
                    #[cfg(feature = "shell-fixtures")]
                    "",
                    28,
                    close,
                    child,
                )?;
                next.attach_gallery(
                    method.as_ref(),
                    drops.as_ref(),
                    #[cfg(feature = "gallery-ax-probe")]
                    mailbox.as_mut(),
                )?;
                next.show();
                windows.push(next);
                XFlush(dpy);
            }
        }
    }
    Ok(())
}

#[cfg(feature = "widget-probe")]
fn key_after_local_editor(
    frame: &mut Contents,
    state: u32,
    symbol: u32,
    key: Option<Key>,
    private: bool,
    repeat: bool,
) -> Option<Key> {
    const CONTROL: u32 = 1 << 2;
    const COMMAND_MODIFIERS: u32 = CONTROL | (1 << 3) | (1 << 6);
    let Some(panel) = frame.widget_mut() else {
        return key;
    };
    let shift = state & 1 != 0;
    let handled = match state & COMMAND_MODIFIERS {
        0 => {
            if let Some(end) = line_edge(symbol) {
                panel.local_text_line_edge(end, shift);
                true
            } else {
                (private && printable(symbol).is_some_and(|ch| panel.type_character(ch)))
                    || key.is_some_and(|key| {
                        (private || matches!(key, Key::Enter | Key::Escape))
                            && panel.local_text_navigation(key, shift, repeat)
                    })
            }
        }
        // XFilterEvent and Xutf8LookupString had the first opportunity. All
        // retained editors share the same commands for unconsumed shortcuts.
        CONTROL => u8::try_from(symbol)
            .ok()
            .and_then(|letter| Shortcut::new(char::from(letter), shift))
            .is_some_and(|command| panel.local_text_command(command)),
        _ => false,
    };
    key.filter(|_| !handled)
}

impl ProbeWindow<'_> {
    fn present(&mut self, visual: Ptr, expose: Option<RectPx>) -> Result<()> {
        let Self {
            display,
            window,
            frame,
            image,
            gc,
            ..
        } = self;
        let dpy = display.0.as_ptr();
        frame.submit(expose, |extent, pixels, area| {
            // SAFETY: the live Xlib window and GC use the visual selected on
            // this display. Coordinates are clipped to the contiguous image.
            unsafe {
                if image.as_ref().is_none_or(|(size, _)| *size != extent) {
                    *image = Some((extent, new_image(dpy, visual, extent)?));
                }
                let buffer = image.as_ref().ok_or("no X11 image")?.1.0.as_ptr();
                for y in area.top..area.bottom {
                    let row = y as usize * extent.width as usize;
                    for x in area.left..area.right {
                        XPutPixel(buffer, x, y, c_ulong::from(pixels[row + x as usize]));
                    }
                }
                XPutImage(
                    dpy,
                    *window,
                    gc.as_ptr(),
                    buffer,
                    area.left,
                    area.top,
                    area.left,
                    area.top,
                    area.right.abs_diff(area.left),
                    area.bottom.abs_diff(area.top),
                );
                XFlush(dpy);
                Ok(())
            }
        })
    }
}

unsafe fn new_image(display: Ptr, visual: Ptr, e: ExtentPx) -> Result<Image> {
    // SAFETY: caller supplies live Xlib display/visual, and Frame limits the
    // extent to at most 4096×4096. After Create the image owns the C allocation.
    unsafe {
        let bytes = NonNull::new(calloc(e.width as usize * e.height as usize, 4))
            .ok_or("allocate X11 image")?;
        let ptr = XCreateImage(
            display,
            visual,
            24,
            2,
            0,
            bytes.as_ptr().cast(),
            e.width,
            e.height,
            32,
            (e.width * 4) as i32,
        );
        if let Some(ptr) = NonNull::new(ptr) {
            Ok(Image(ptr))
        } else {
            free(bytes.as_ptr());
            Err("X11 image creation failed".into())
        }
    }
}
