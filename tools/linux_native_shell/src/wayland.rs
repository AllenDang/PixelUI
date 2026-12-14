#[cfg(feature = "shell-fixtures")]
use crate::{PEER_TITLE, TITLE};
use crate::{
    Result,
    contents::Contents,
    keyboard::{KeyBinding, Keymap},
};
#[cfg(any(feature = "shell-fixtures", feature = "gallery-probe"))]
use pixelui::input::Key;
use pixelui::{
    input::{Input, Phase, PointerButton},
    raster::ExtentPx,
    scene::PointPx,
};
use std::{
    ffi::{c_char, c_int, c_uint},
    fs::File,
    os::{
        fd::{AsFd, FromRawFd, OwnedFd},
        unix::fs::FileExt,
    },
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wayland_client::protocol::wl_output;
use wayland_client::protocol::{wl_keyboard, wl_pointer};
use wayland_client::{
    Connection, Dispatch, Proxy, QueueHandle, WEnum,
    backend::{Backend, ObjectData, ObjectId, protocol::Message},
    delegate_noop,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_buffer, wl_compositor, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface},
};
#[cfg(feature = "text-v3-probe")]
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3, zwp_text_input_v3,
};
#[cfg(feature = "gallery-fractional-probe")]
mod fractional;
use wayland_protocols::xdg::shell::client::xdg_toplevel;
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_wm_base};

#[cfg(feature = "gallery-gio-chooser-probe")]
mod chooser;
#[cfg(feature = "gallery-probe")]
mod gallery;
mod requests;
#[cfg(any(
    feature = "gallery-gio-chooser-probe",
    feature = "gallery-fractional-probe"
))]
mod wire;

unsafe extern "C" {
    fn memfd_create(name: *const c_char, flags: c_uint) -> c_int;
}

struct Output {
    proxy: wl_output::WlOutput,
    scale: i32,
    pending: i32,
}

// Each SHM slot may be older than the last surface commit. Track all rows
// changed since this particular slot was written, without touching a busy slot.
#[derive(Default)]
struct UploadRows {
    top: u32,
    bottom: u32,
}

impl UploadRows {
    fn full(height: u32) -> Self {
        Self {
            top: 0,
            bottom: height,
        }
    }

    fn include(&mut self, top: u32, bottom: u32) {
        if self.top == self.bottom {
            *self = Self { top, bottom };
        } else {
            self.top = self.top.min(top);
            self.bottom = self.bottom.max(bottom);
        }
    }

    fn span(&self, stride: usize) -> std::ops::Range<usize> {
        self.top as usize * stride..self.bottom as usize * stride
    }
}

// The callback is attached to the exact wl_buffer rather than routing its
// release through a toplevel ID and a second typed queue. A retired buffer's
// callback can never mark a newly allocated slot writable.
#[derive(Default)]
struct BufferUse(AtomicBool);

impl ObjectData for BufferUse {
    fn event(
        self: Arc<Self>,
        _: &Backend,
        event: Message<ObjectId, OwnedFd>,
    ) -> Option<Arc<dyn ObjectData>> {
        if event.opcode == wl_buffer::EVT_RELEASE_OPCODE && event.args.is_empty() {
            self.0.store(false, Ordering::Relaxed);
        }
        None
    }

    fn destroyed(&self, _: ObjectId) {}
}

struct NoEvents;

impl ObjectData for NoEvents {
    fn event(
        self: Arc<Self>,
        _: &Backend,
        _: Message<ObjectId, OwnedFd>,
    ) -> Option<Arc<dyn ObjectData>> {
        None
    }

    fn destroyed(&self, _: ObjectId) {}
}

struct ShmBuffer {
    proxy: wl_buffer::WlBuffer,
    file: File,
    extent: ExtentPx,
    upload_rows: UploadRows,
    busy: Arc<BufferUse>,
}

impl Drop for ShmBuffer {
    fn drop(&mut self) {
        self.proxy.destroy();
    }
}

impl ShmBuffer {
    fn new(shm: &wl_shm::WlShm, extent: ExtentPx) -> Result<Self> {
        // SAFETY: static NUL-terminated name; the new descriptor is uniquely owned.
        let fd = unsafe { memfd_create(c"pixelui-native-shell".as_ptr(), 1) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let file = unsafe { File::from_raw_fd(fd) };
        // Frame bounds both physical dimensions by 4,096.
        let stride = extent.width as i32 * 4;
        let len = stride * extent.height as i32;
        file.set_len(len as u64)?;
        let pool: wl_shm_pool::WlShmPool = shm.send_constructor(
            wl_shm::Request::CreatePool {
                fd: file.as_fd(),
                size: len,
            },
            Arc::new(NoEvents),
        )?;
        let busy = Arc::new(BufferUse::default());
        let proxy = pool.send_constructor(
            wl_shm_pool::Request::CreateBuffer {
                offset: 0,
                width: extent.width as i32,
                height: extent.height as i32,
                stride,
                format: WEnum::Value(wl_shm::Format::Xrgb8888),
            },
            busy.clone(),
        );
        // A successfully created buffer retains its pool on the server.
        pool.destroy();
        let proxy = proxy?;
        Ok(Self {
            proxy,
            file,
            extent,
            upload_rows: UploadRows::full(extent.height),
            busy,
        })
    }

    fn busy(&self) -> bool {
        self.busy.0.load(Ordering::Relaxed)
    }

    fn note_damage(&mut self, extent: ExtentPx, top: u32, bottom: u32) {
        if self.extent == extent {
            self.upload_rows.include(top, bottom);
        } else {
            // If a later resize returns to this slot's dimensions, it still
            // needs a complete copy of the new shadow, not a stale age.
            self.upload_rows = UploadRows::full(self.extent.height);
        }
    }

    fn upload(&mut self, words: &[u32]) -> std::io::Result<()> {
        debug_assert!(!self.busy());
        // SAFETY: initialized, tightly packed u32 values can be viewed as native
        // bytes over the same borrowed extent (wl_shm XRGB8888 on x86-64).
        let bytes = unsafe {
            std::slice::from_raw_parts(words.as_ptr().cast(), std::mem::size_of_val(words))
        };
        let range = self.upload_rows.span(self.extent.width as usize * 4);
        let offset = range.start as u64;
        self.file.write_all_at(&bytes[range], offset)
    }
}

struct Toplevel {
    id: usize,
    surface: wl_surface::WlSurface,
    shell_surface: xdg_surface::XdgSurface,
    shell_window: xdg_toplevel::XdgToplevel,
    frame: Contents,
    buffers: [Option<ShmBuffer>; 2],
    outputs: Vec<ObjectId>,
    position: Option<(f64, f64)>,
    pending_logical: (i32, i32),
    logical: (i32, i32),
    scale: i32,
    #[cfg(feature = "gallery-fractional-probe")]
    fractional: Option<fractional::SurfaceScale>,
    configured: bool,
    #[cfg(feature = "gallery-probe")]
    transfer_key: Option<pixelui::desktop::NativeWaylandSurface>,
    #[cfg(feature = "gallery-ax-probe")]
    ax: Option<crate::gallery_ax::WindowAdapter>,
}

impl Toplevel {
    fn open(
        id: usize,
        comp: &wl_compositor::WlCompositor,
        shell: &xdg_wm_base::XdgWmBase,
        title: &str,
        app_id: &str,
        q: &QueueHandle<State>,
        frame: Contents,
    ) -> Result<Self> {
        let logical = frame.logical_size();
        let (surface, shell_surface, shell_window) =
            requests::open(comp, shell, title, app_id, q, id)?;
        Ok(Self {
            id,
            surface,
            shell_surface,
            shell_window,
            frame,
            buffers: [None, None],
            outputs: Vec::new(),
            position: None,
            pending_logical: logical,
            logical,
            scale: 1,
            #[cfg(feature = "gallery-fractional-probe")]
            fractional: None,
            configured: false,
            #[cfg(feature = "gallery-probe")]
            transfer_key: None,
            #[cfg(feature = "gallery-ax-probe")]
            ax: None,
        })
    }

    #[cfg(feature = "gallery-fractional-probe")]
    fn viewport_axes(&self) -> Option<(f64, f64)> {
        self.fractional.as_ref().and_then(|scaling| scaling.axes)
    }

    fn pixels_per_surface_unit(&self) -> (f64, f64) {
        #[cfg(feature = "gallery-fractional-probe")]
        if let Some(axes) = self.viewport_axes() {
            return axes;
        }
        (f64::from(self.scale), f64::from(self.scale))
    }

    fn point(&mut self, position: (f64, f64)) -> Result<()> {
        self.position = Some(position);
        let (sx, sy) = self.pixels_per_surface_unit();
        self.frame.input(Input::PointerMoved {
            position: PointPx {
                x: (position.0 * sx).floor() as i32,
                y: (position.1 * sy).floor() as i32,
            },
        })
    }

    fn sync_geometry(&mut self, outputs: &[Output]) -> Result<()> {
        if !self.configured {
            return Ok(());
        }
        self.scale = outputs
            .iter()
            .filter(|output| self.outputs.contains(&output.proxy.id()))
            .map(|output| output.scale)
            .max()
            .unwrap_or(1);
        self.resize_frame()?;
        if let Some(point) = self.position {
            self.point(point)?;
        }
        Ok(())
    }

    fn resize_frame(&mut self) -> Result<()> {
        #[cfg(feature = "gallery-fractional-probe")]
        if let Some(scaling) = &mut self.fractional
            && let Some((extent, scale)) = scaling.geometry(self.logical)?
            && let Some(frame) = self.frame.widget_mut()
        {
            return Ok(frame.resize(extent, scale)?);
        }
        self.frame
            .resize(self.logical.0, self.logical.1, self.scale)
    }

    fn present(
        &mut self,
        outputs: &[Output],
        shm: &wl_shm::WlShm,
        #[cfg(feature = "gallery-ax-probe")] ax_initial: bool,
    ) -> Result<()> {
        self.sync_geometry(outputs)?;
        #[cfg(feature = "gallery-ax-probe")]
        if self.configured
            && let Some(ax) = self.ax.as_mut()
            && let Some(frame) = self.frame.widget_mut()
        {
            ax.update(frame, ax_initial);
        }
        if !self.configured
            || self
                .buffers
                .iter()
                .all(|slot| slot.as_ref().is_some_and(ShmBuffer::busy))
        {
            return Ok(());
        }
        let Self {
            frame,
            surface,
            scale,
            #[cfg(feature = "gallery-fractional-probe")]
            fractional,
            #[cfg(feature = "gallery-fractional-probe")]
            logical,
            buffers,
            ..
        } = self;
        frame.submit(None, |extent, words, area| {
            for buffer in buffers.iter_mut().flatten() {
                buffer.note_damage(extent, area.top as u32, area.bottom as u32);
            }
            let index = buffers
                .iter()
                .position(|slot| {
                    slot.as_ref()
                        .is_some_and(|buffer| !buffer.busy() && buffer.extent == extent)
                })
                .or_else(|| {
                    buffers
                        .iter()
                        .position(|slot| slot.as_ref().is_none_or(|buffer| !buffer.busy()))
                })
                .expect("a compositor-released or unused SHM slot");
            let slot = &mut buffers[index];
            if !slot.as_ref().is_some_and(|buffer| buffer.extent == extent) {
                *slot = Some(ShmBuffer::new(shm, extent)?);
            }
            let buffer = slot.as_mut().expect("initialized SHM slot");
            // Only repair rows stale for this slot. The compositor damage
            // stays relative to the last committed surface, not this slot.
            buffer.upload(words)?;
            #[cfg(feature = "gallery-fractional-probe")]
            let buffer_scale = match fractional {
                Some(scaling) => scaling.buffer_scale(*logical, *scale)?,
                None => *scale,
            };
            #[cfg(not(feature = "gallery-fractional-probe"))]
            let buffer_scale = *scale;
            requests::present(surface, &buffer.proxy, &buffer.busy.0, buffer_scale, area)?;
            buffer.upload_rows = UploadRows::default();
            Ok(())
        })
    }
}

impl Drop for Toplevel {
    fn drop(&mut self) {
        #[cfg(feature = "gallery-fractional-probe")]
        drop(self.fractional.take());
        requests::destroy_roles(&self.shell_window, &self.shell_surface);
        self.buffers = [None, None];
        requests::destroy_surface(&self.surface);
    }
}

// Protocol user data stores an ID, never a slot. Keep only live toplevels,
// ordered by the monotonically increasing ID even after a middle window closes.
struct ActiveWindows(Vec<Toplevel>);

impl ActiveWindows {
    fn index(&self, id: usize) -> Option<usize> {
        self.0.binary_search_by_key(&id, |window| window.id).ok()
    }

    fn get_mut(&mut self, id: usize) -> Option<&mut Toplevel> {
        let index = self.index(id)?;
        self.0.get_mut(index)
    }

    fn push(&mut self, window: Toplevel) {
        debug_assert!(self.0.last().is_none_or(|last| last.id < window.id));
        self.0.push(window);
    }
}

struct State {
    windows: ActiveWindows,
    shm: wl_shm::WlShm,
    outputs: Vec<Output>,
    pointer: Option<wl_pointer::WlPointer>,
    pointer_window: Option<usize>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    keyboard_window: Option<usize>,
    keymap: Option<Keymap>,
    #[cfg(all(feature = "text-v3-probe", feature = "shell-fixtures"))]
    ime: Option<crate::wayland_ime::Native>,
    #[cfg(feature = "widget-probe")]
    widget_ime: Option<crate::wayland_ime::WidgetNative>,
    #[cfg(feature = "gallery-probe")]
    gallery: Option<gallery::Desktop>,
    #[cfg(feature = "gallery-probe")]
    deferred: Option<Vec<DeferredEvent>>,
    #[cfg(feature = "gallery-probe")]
    seat_global: Option<u32>,
    failure: Result<()>,
}

#[cfg(feature = "gallery-probe")]
type DeferredEvent = Box<dyn FnOnce(&mut State, &Connection, &QueueHandle<State>)>;

enum WindowEvent {
    Input(Input),
    Point((f64, f64)),
    Leave,
    Scroll(wl_pointer::Axis, f64),
}

impl State {
    #[cfg(feature = "gallery-probe")]
    fn defer_event<I, D>(&mut self, proxy: &I, event: I::Event, data: D) -> Option<I::Event>
    where
        I: Proxy + 'static,
        I::Event: 'static,
        D: Copy + 'static,
        Self: Dispatch<I, D>,
    {
        let Some(deferred) = &mut self.deferred else {
            return Some(event);
        };
        let proxy = proxy.clone();
        deferred.push(Box::new(move |state, connection, queue| {
            <Self as Dispatch<I, D>>::event(state, &proxy, event, &data, connection, queue);
        }));
        None
    }

    #[cfg(feature = "gallery-probe")]
    fn forward_registry(
        &mut self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        q: &QueueHandle<Self>,
    ) {
        if let Some(desktop) = &mut self.gallery {
            desktop.registry_event(registry, event, q);
        }
    }

    fn surface_owner(&self, surface: &wl_surface::WlSurface) -> Option<usize> {
        self.windows
            .0
            .iter()
            .find(|window| window.surface.id() == surface.id())
            .map(|window| window.id)
    }

    // Each protocol callback enters the same geometry/input/IME transaction.
    fn window_event(&mut self, id: usize, event: WindowEvent) {
        if self.failure.is_ok()
            && let Some(window) = self.windows.get_mut(id)
        {
            self.failure = window
                .sync_geometry(&self.outputs)
                .and_then(|()| match event {
                    WindowEvent::Input(input) => window.frame.input(input),
                    WindowEvent::Point(position) => window.point(position),
                    WindowEvent::Leave => {
                        window.position = None;
                        window.frame.input(Input::PointerLeft)
                    }
                    WindowEvent::Scroll(axis, value) => {
                        let (sx, sy) = window.pixels_per_surface_unit();
                        let (delta_x_px, delta_y_px) = match axis {
                            wl_pointer::Axis::HorizontalScroll => ((value * sx).round() as i32, 0),
                            wl_pointer::Axis::VerticalScroll => (0, (value * sy).round() as i32),
                            _ => return Ok(()),
                        };
                        window.frame.input(Input::Scroll {
                            delta_x_px,
                            delta_y_px,
                        })
                    }
                });
        }
        #[cfg(feature = "widget-probe")]
        self.refresh_widget(id);
    }

    #[cfg(feature = "widget-probe")]
    fn refresh_widget(&mut self, id: usize) {
        if let Some(ime) = self.widget_ime.as_mut()
            && let Some(window) = self.windows.get_mut(id)
        {
            #[cfg(feature = "gallery-fractional-probe")]
            if ime.entered() == Some(id) {
                ime.set_viewport_axes(window.viewport_axes());
            }
            if let Some(frame) = window.frame.widget_mut() {
                ime.refresh(id, frame);
            }
        }
    }

    fn input(&mut self, id: usize, input: Input) {
        self.window_event(id, WindowEvent::Input(input));
    }

    #[cfg(feature = "gallery-probe")]
    fn record_transfer_input(
        &mut self,
        keyboard: bool,
        window: Option<usize>,
        serial: Option<u32>,
    ) {
        let key = window
            .and_then(|id| self.windows.get_mut(id))
            .and_then(|window| window.transfer_key);
        if let (Some(desktop), Some(seat)) = (&mut self.gallery, self.seat_global) {
            desktop.record_input(seat, key, serial, keyboard);
        }
    }

    fn set_keyboard_window(&mut self, id: Option<usize>) {
        if self.keyboard_window == id {
            return;
        }
        #[cfg(feature = "gallery-probe")]
        self.record_transfer_input(true, id, None);
        if let Some(old) = std::mem::replace(&mut self.keyboard_window, id) {
            self.input(old, Input::WindowFocused { focused: false });
        }
        if let Some(new) = id {
            self.input(new, Input::WindowFocused { focused: true });
        }
    }

    fn set_pointer_window(&mut self, id: Option<usize>) {
        if self.pointer_window == id {
            return;
        }
        #[cfg(feature = "gallery-probe")]
        self.record_transfer_input(false, id, None);
        if let Some(old) = std::mem::replace(&mut self.pointer_window, id) {
            self.window_event(old, WindowEvent::Leave);
        }
    }

    fn close(&mut self, id: usize) {
        if self.pointer_window == Some(id) {
            self.set_pointer_window(None);
        }
        if self.keyboard_window == Some(id) {
            self.set_keyboard_window(None);
        }
        #[cfg(all(feature = "text-v3-probe", feature = "shell-fixtures"))]
        if self.failure.is_ok()
            && let Some(ime) = self.ime.as_mut()
        {
            self.failure = ime.leave(id);
        }
        #[cfg(feature = "widget-probe")]
        if let Some(ime) = self.widget_ime.as_mut() {
            ime.leave(
                id,
                self.windows
                    .get_mut(id)
                    .and_then(|window| window.frame.widget_mut()),
            );
        }
        if let Some(index) = self.windows.index(id) {
            #[cfg(feature = "gallery-probe")]
            if let Some(gallery) = &mut self.gallery {
                gallery.unregister(&mut self.windows.0[index]);
            }
            self.windows.0.remove(index);
        }
    }
}

#[cfg(feature = "shell-fixtures")]
pub enum Mode {
    Single,
    Pair,
    #[cfg(feature = "text-v3-probe")]
    ImePair,
    #[cfg(feature = "widget-probe")]
    WidgetImePair,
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

// Keep the actual compositor path shared without retaining all fixture setup
// variants in the complete Gallery executable.
fn run_mode<const GALLERY: bool>(
    #[cfg(feature = "shell-fixtures")] mode: Mode,
    #[cfg(feature = "gallery-probe")] startup: Option<crate::Startup>,
) -> Result<()> {
    let gallery_mode = GALLERY;
    #[cfg(feature = "shell-fixtures")]
    let pair = !gallery_mode && !matches!(mode, Mode::Single);
    #[cfg(all(feature = "text-v3-probe", feature = "shell-fixtures"))]
    let widget = GALLERY
        || match mode {
            #[cfg(feature = "widget-probe")]
            Mode::WidgetImePair => true,
            _ => false,
        };
    #[cfg(all(feature = "text-v3-probe", feature = "shell-fixtures"))]
    let use_text_input = widget || matches!(mode, Mode::ImePair);
    #[cfg(not(feature = "shell-fixtures"))]
    let (widget, use_text_input) = (true, true);
    #[cfg(feature = "shell-fixtures")]
    let contents = |title: &str| {
        #[cfg(feature = "widget-probe")]
        if widget {
            return Contents::editor(title);
        }
        let _ = title;
        Contents::toggle()
    };
    let conn = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn)?;
    let q = queue.handle();
    let comp: wl_compositor::WlCompositor = globals.bind(&q, 4..=4, ())?;
    let shm: wl_shm::WlShm = globals.bind(&q, 1..=1, ())?;
    let shell: xdg_wm_base::XdgWmBase = globals.bind(&q, 1..=1, ())?;
    #[cfg(feature = "gallery-probe")]
    let (host, initial) = startup.unzip();
    #[cfg(feature = "gallery-probe")]
    let mut desktop = host
        .map(|host| -> Result<_> {
            Ok(gallery::Desktop::new(
                host,
                &conn,
                &globals,
                &q,
                #[cfg(feature = "gallery-fractional-probe")]
                fractional::Managers::bind(&conn, &globals)?,
            ))
        })
        .transpose()?;
    let mut windows = ActiveWindows(Vec::new());
    #[cfg(feature = "gallery-probe")]
    if let (Some(desktop), Some(initial)) = (&mut desktop, initial) {
        for frame in initial {
            windows.push(desktop.open_next(&comp, &shell, &q, frame)?);
        }
    }
    #[cfg(feature = "shell-fixtures")]
    if !GALLERY {
        windows.push(Toplevel::open(
            0,
            &comp,
            &shell,
            TITLE,
            "org.pixelui.native-shell-probe",
            &q,
            contents(TITLE)?,
        )?);
        if pair {
            windows.push(Toplevel::open(
                1,
                &comp,
                &shell,
                PEER_TITLE,
                "org.pixelui.native-shell-peer",
                &q,
                contents(PEER_TITLE)?,
            )?);
        }
    }

    let mut outputs = Vec::new();
    let mut seat: Option<wl_seat::WlSeat> = None;
    #[cfg(feature = "gallery-probe")]
    let mut seat_global = None;
    for global in globals.contents().clone_list() {
        match global.interface.as_str() {
            "wl_output" if global.version >= 2 => outputs.push(Output {
                proxy: globals.registry().bind(global.name, 2, &q, ()),
                scale: 1,
                pending: 1,
            }),
            "wl_seat" if seat.is_none() && global.version >= 5 => {
                seat = Some(globals.registry().bind(global.name, 5, &q, ()));
                #[cfg(feature = "gallery-probe")]
                {
                    seat_global = Some(global.name);
                }
            }
            _ => (),
        }
    }
    let mut state = State {
        windows,
        shm,
        outputs,
        pointer: None,
        pointer_window: None,
        keyboard: None,
        keyboard_window: None,
        keymap: None,
        #[cfg(all(feature = "text-v3-probe", feature = "shell-fixtures"))]
        ime: None,
        #[cfg(feature = "widget-probe")]
        widget_ime: None,
        #[cfg(feature = "gallery-probe")]
        gallery: desktop,
        #[cfg(feature = "gallery-probe")]
        deferred: None,
        #[cfg(feature = "gallery-probe")]
        seat_global,
        failure: Ok(()),
    };
    #[cfg(feature = "text-v3-probe")]
    if use_text_input {
        let seat = seat
            .as_ref()
            .ok_or("Wayland text input requires a native seat")?;
        let manager: std::result::Result<zwp_text_input_manager_v3::ZwpTextInputManagerV3, _> =
            globals.bind(&q, 1..=1, ());
        match manager {
            Ok(manager) => {
                let object = manager.get_text_input(seat, &q, ());
                #[cfg(feature = "widget-probe")]
                if widget {
                    state.widget_ime = Some(crate::wayland_ime::WidgetNative::new(
                        #[cfg(feature = "shell-fixtures")]
                        object.clone(),
                        #[cfg(not(feature = "shell-fixtures"))]
                        object,
                        #[cfg(feature = "shell-fixtures")]
                        !gallery_mode,
                    ));
                }
                #[cfg(feature = "shell-fixtures")]
                if !widget {
                    state.ime = Some(crate::wayland_ime::Native::new(object)?);
                }
                manager.destroy();
            }
            Err(error) if !gallery_mode => return Err(error.into()),
            Err(_) => (),
        }
    }
    #[cfg(feature = "gallery-probe")]
    let mut deadline = None;
    #[cfg(feature = "gallery-ax-probe")]
    let mut mailbox = gallery_mode
        .then(crate::gallery_ax::Mailbox::new)
        .transpose()?;
    #[cfg(feature = "gallery-probe")]
    let dispatch = |state: &mut State, pull_drops: bool| -> Result<()> {
        let Some(desktop) = &mut state.gallery else {
            return Ok(());
        };
        if !pull_drops
            && !state
                .windows
                .0
                .iter_mut()
                .filter_map(|window| window.frame.widget_mut())
                .any(|frame| frame.has_pending_desktop_event())
        {
            return Ok(());
        }
        desktop.dispatch(
            gallery::Display {
                connection: &conn,
                #[cfg(feature = "gallery-gio-chooser-probe")]
                globals: &globals,
            },
            &comp,
            &shell,
            &q,
            &mut state.windows,
            gallery::DispatchScope {
                focus: state.keyboard_window,
                pull_drops,
            },
        )?;
        #[cfg(feature = "widget-probe")]
        if let Some(id) = state.widget_ime.as_ref().and_then(|ime| ime.entered()) {
            state.refresh_widget(id);
        }
        Ok(())
    };
    #[cfg(feature = "gallery-probe")]
    let mut turn = Vec::new();
    while !state.windows.0.is_empty() {
        #[cfg(feature = "gallery-ax-probe")]
        let mut ax_message = None;
        #[cfg(feature = "gallery-ax-probe")]
        if let Some(mailbox) = mailbox.as_mut() {
            while let Some((id, message)) = mailbox.take()? {
                if let Some(window) = state
                    .windows
                    .0
                    .iter()
                    .find(|window| window.ax.as_ref().is_some_and(|ax| ax.id == id))
                {
                    ax_message = Some((window.id, message));
                    break;
                }
            }
        }
        #[cfg(feature = "gallery-ax-probe")]
        let needs_display = ax_message.is_none();
        #[cfg(all(feature = "gallery-probe", not(feature = "gallery-ax-probe")))]
        let needs_display = true;
        #[cfg(feature = "gallery-probe")]
        if needs_display {
            // The Wayland client dispatches a whole queue at once. Keep the
            // decoded events in that order, then make each app edit atomic with
            // its desktop callback before a later native event can change it.
            if gallery_mode {
                state.deferred = Some(std::mem::take(&mut turn));
            }
            gallery::wait_frame(
                &conn,
                &mut queue,
                &mut state,
                deadline,
                #[cfg(feature = "gallery-ax-probe")]
                mailbox.as_ref().map(crate::gallery_ax::Mailbox::fd),
            )?;
            if let Some(decoded) = state.deferred.take() {
                turn = decoded;
                for event in turn.drain(..) {
                    event(&mut state, &conn, &q);
                    std::mem::replace(&mut state.failure, Ok(()))?;
                    dispatch(&mut state, false)?;
                }
            }
        }
        #[cfg(not(feature = "gallery-probe"))]
        queue.blocking_dispatch(&mut state)?;
        std::mem::replace(&mut state.failure, Ok(()))?;
        #[cfg(feature = "gallery-ax-probe")]
        let mut ax_initial = None;
        #[cfg(feature = "gallery-ax-probe")]
        if let Some((id, message)) = ax_message {
            match message {
                crate::gallery_ax::Event::Snapshot => ax_initial = Some(id),
                crate::gallery_ax::Event::Action(request) => {
                    if let Some(frame) = state
                        .windows
                        .get_mut(id)
                        .and_then(|window| window.frame.widget_mut())
                    {
                        frame.accessibility_action(request);
                    }
                }
            }
        }
        #[cfg(feature = "gallery-probe")]
        dispatch(&mut state, true)?;
        #[cfg(feature = "gallery-probe")]
        {
            let now = std::time::Instant::now();
            deadline = state
                .windows
                .0
                .iter_mut()
                .filter_map(|window| {
                    window
                        .frame
                        .widget_mut()
                        .and_then(|frame| frame.tick(now, window.configured).0)
                })
                .min();
        }
        for window in &mut state.windows.0 {
            #[cfg(feature = "gallery-ax-probe")]
            if window.configured
                && window.ax.is_none()
                && let Some(mailbox) = mailbox.as_mut()
            {
                window.ax = Some(mailbox.attach());
            }
            #[cfg(feature = "gallery-ax-probe")]
            let initial = ax_initial == Some(window.id);
            window.present(
                &state.outputs,
                &state.shm,
                #[cfg(feature = "gallery-ax-probe")]
                initial,
            )?;
        }
        #[cfg(feature = "widget-probe")]
        if let Some(id) = state.widget_ime.as_ref().and_then(|ime| ime.entered()) {
            state.refresh_widget(id);
        }
    }
    #[cfg(all(feature = "text-v3-probe", feature = "shell-fixtures"))]
    drop(state.ime.take());
    #[cfg(feature = "widget-probe")]
    drop(state.widget_ime.take());
    requests::destroy_shell(&shell);
    conn.flush()?;
    Ok(())
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _q: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        {
            if let Some(deferred) = &mut state.deferred {
                let registry = registry.clone();
                deferred.push(Box::new(move |state, _, q| {
                    state.forward_registry(&registry, event, q)
                }));
                return;
            }
            state.forward_registry(registry, event, _q);
        }
        #[cfg(not(feature = "gallery-probe"))]
        let _ = (state, registry, event);
    }
}

#[cfg(feature = "text-v3-probe")]
delegate_noop!(State: ignore zwp_text_input_manager_v3::ZwpTextInputManagerV3);

#[cfg(feature = "text-v3-probe")]
impl Dispatch<zwp_text_input_v3::ZwpTextInputV3, ()> for State {
    fn event(
        state: &mut Self,
        _input: &zwp_text_input_v3::ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(_input, event, ()) else {
            return;
        };
        let owner = match &event {
            zwp_text_input_v3::Event::Enter { surface }
            | zwp_text_input_v3::Event::Leave { surface } => state.surface_owner(surface),
            _ => None,
        };
        #[cfg(feature = "widget-probe")]
        if state.failure.is_ok()
            && let Some(ime) = state.widget_ime.as_mut()
        {
            let id = if matches!(
                event,
                zwp_text_input_v3::Event::Enter { .. } | zwp_text_input_v3::Event::Leave { .. }
            ) {
                owner
            } else {
                ime.entered()
            };
            let window = id.and_then(|id| state.windows.get_mut(id));
            #[cfg(feature = "gallery-fractional-probe")]
            ime.set_viewport_axes(window.as_deref().and_then(Toplevel::viewport_axes));
            let frame = window.and_then(|window| window.frame.widget_mut());
            state.failure = ime.event(event, id, frame);
            #[cfg(feature = "shell-fixtures")]
            return;
        }
        #[cfg(feature = "shell-fixtures")]
        if state.failure.is_ok()
            && let Some(ime) = state.ime.as_mut()
        {
            state.failure = ime.event(event, owner);
        }
    }
}
delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_shm::WlShm);

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        state: &mut Self,
        shell: &xdg_wm_base::XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event
            && state.failure.is_ok()
        {
            state.failure = requests::pong(shell, serial);
        }
    }
}
impl Dispatch<xdg_surface::XdgSurface, usize> for State {
    fn event(
        state: &mut Self,
        xdg: &xdg_surface::XdgSurface,
        event: xdg_surface::Event,
        owner: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(xdg, event, *owner) else {
            return;
        };
        if let xdg_surface::Event::Configure { serial } = event
            && state.failure.is_ok()
            && let Some(window) = state.windows.get_mut(*owner)
        {
            if let Err(error) = requests::acknowledge(xdg, serial) {
                state.failure = Err(error);
                return;
            }
            window.configured = true;
            window.logical = window.pending_logical;
        }
    }
}
impl Dispatch<xdg_toplevel::XdgToplevel, usize> for State {
    fn event(
        state: &mut Self,
        _toplevel: &xdg_toplevel::XdgToplevel,
        event: xdg_toplevel::Event,
        owner: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(_toplevel, event, *owner) else {
            return;
        };
        let Some(window) = state.windows.get_mut(*owner) else {
            return;
        };
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } if width >= 0 && height >= 0 => {
                if width != 0 {
                    window.pending_logical.0 = width;
                }
                if height != 0 {
                    window.pending_logical.1 = height;
                }
            }
            xdg_toplevel::Event::Close => state.close(*owner),
            _ => (),
        }
    }
}
impl Dispatch<wl_surface::WlSurface, usize> for State {
    fn event(
        state: &mut Self,
        _surface: &wl_surface::WlSurface,
        event: wl_surface::Event,
        owner: &usize,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(_surface, event, *owner) else {
            return;
        };
        let (output, inside) = match event {
            wl_surface::Event::Enter { output } => (output, true),
            wl_surface::Event::Leave { output } => (output, false),
            _ => return,
        };
        if let Some(window) = state.windows.get_mut(*owner) {
            let id = output.id();
            if inside && !window.outputs.contains(&id) {
                window.outputs.push(id);
            } else if !inside {
                window.outputs.retain(|known| *known != id);
            }
        }
    }
}
impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        state: &mut Self,
        output: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(output, event, ()) else {
            return;
        };
        let Some(entry) = state
            .outputs
            .iter_mut()
            .find(|known| known.proxy.id() == output.id())
        else {
            return;
        };
        match event {
            wl_output::Event::Scale { factor } => entry.pending = factor.max(1),
            wl_output::Event::Done => entry.scale = entry.pending,
            _ => (),
        }
    }
}
impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        q: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(seat, event, ()) else {
            return;
        };
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        else {
            return;
        };
        if caps.contains(wl_seat::Capability::Pointer) {
            if state.pointer.is_none() {
                state.pointer = Some(seat.get_pointer(q, ()));
            }
        } else if let Some(pointer) = state.pointer.take() {
            pointer.release();
            state.set_pointer_window(None);
        }
        if caps.contains(wl_seat::Capability::Keyboard) {
            if state.keyboard.is_none() {
                state.keyboard = Some(seat.get_keyboard(q, ()));
            }
        } else if let Some(keyboard) = state.keyboard.take() {
            keyboard.release();
            state.keymap = None;
            state.set_keyboard_window(None);
        }
    }
}
impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        pointer: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(pointer, event, ()) else {
            return;
        };
        if state.pointer.as_ref() != Some(pointer) {
            return;
        }
        match event {
            wl_pointer::Event::Enter {
                surface,
                surface_x,
                surface_y,
                ..
            } => {
                let owner = state.surface_owner(&surface);
                state.set_pointer_window(owner);
                if let Some(id) = owner {
                    state.window_event(id, WindowEvent::Point((surface_x, surface_y)));
                }
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                if let Some(id) = state.pointer_window {
                    state.window_event(id, WindowEvent::Point((surface_x, surface_y)));
                }
            }
            wl_pointer::Event::Leave { surface, .. }
                if state.surface_owner(&surface) == state.pointer_window =>
            {
                state.set_pointer_window(None);
            }
            wl_pointer::Event::Button {
                button: button @ 0x110..=0x112,
                state: WEnum::Value(phase),
                serial: _serial,
                ..
            } => {
                let Some(id) = state.pointer_window else {
                    return;
                };
                let phase = if phase == wl_pointer::ButtonState::Pressed {
                    Phase::Pressed
                } else {
                    Phase::Released
                };
                #[cfg(feature = "gallery-probe")]
                state.record_transfer_input(false, Some(id), Some(_serial));
                state.input(
                    id,
                    Input::PointerButton {
                        button: match button {
                            0x110 => PointerButton::Primary,
                            0x111 => PointerButton::Secondary,
                            _ => PointerButton::Middle,
                        },
                        phase,
                    },
                );
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(axis),
                value,
                ..
            } => {
                if let Some(id) = state.pointer_window {
                    state.window_event(id, WindowEvent::Scroll(axis, value));
                }
            }
            _ => (),
        }
    }
}
impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        keyboard: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        #[cfg(feature = "gallery-probe")]
        let Some(event) = state.defer_event(keyboard, event, ()) else {
            return;
        };
        if state.keyboard.as_ref() != Some(keyboard) {
            return;
        }
        match event {
            wl_keyboard::Event::Keymap {
                format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
                fd,
                size,
            } => match Keymap::from_wayland(fd, size) {
                Ok(map) => state.keymap = Some(map),
                Err(error) if state.failure.is_ok() => state.failure = Err(error),
                Err(_) => (),
            },
            wl_keyboard::Event::Keymap { .. } => state.keymap = None,
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                if let Some(map) = state.keymap.as_mut() {
                    map.modifiers(mods_depressed, mods_latched, mods_locked, group);
                }
            }
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(phase),
                serial: _serial,
                ..
            } => {
                let (Some(id), Some(decoded)) = (
                    state.keyboard_window,
                    state.keymap.as_ref().and_then(|map| map.decode(key)),
                ) else {
                    return;
                };
                #[cfg(feature = "gallery-probe")]
                state.record_transfer_input(true, Some(id), Some(_serial));
                #[cfg(feature = "gallery-probe")]
                if state.gallery.is_some()
                    && phase == wl_keyboard::KeyState::Pressed
                    && let Some(ch) = decoded.printable()
                    && state
                        .windows
                        .get_mut(id)
                        .and_then(|window| window.frame.widget_mut())
                        .is_some_and(|frame| frame.type_character(ch))
                {
                    state.refresh_widget(id);
                    return;
                }
                if let Some(binding) = decoded.binding() {
                    let phase = if phase == wl_keyboard::KeyState::Pressed {
                        Phase::Pressed
                    } else {
                        Phase::Released
                    };
                    let (key, selection) = match binding {
                        KeyBinding::Input(key, selection) => (key, selection),
                        #[cfg(feature = "widget-probe")]
                        KeyBinding::LineEdge { end, extend } => {
                            if phase == Phase::Pressed
                                && let Some(frame) = state
                                    .windows
                                    .get_mut(id)
                                    .and_then(|window| window.frame.widget_mut())
                            {
                                frame.local_text_line_edge(end, extend);
                                state.refresh_widget(id);
                            }
                            return;
                        }
                    };
                    #[cfg(not(feature = "widget-probe"))]
                    let _ = selection;
                    #[cfg(all(feature = "text-v3-probe", feature = "shell-fixtures"))]
                    if phase == Phase::Pressed
                        && let Some(ime) = state.ime.as_mut()
                    {
                        match ime.keyboard(id, key) {
                            Ok(true) => return,
                            Err(error) => {
                                state.failure = Err(error);
                                return;
                            }
                            Ok(false) => (),
                        }
                    }
                    #[cfg(feature = "widget-probe")]
                    if phase == Phase::Pressed
                        && let Some(ime) = state.widget_ime.as_mut()
                        && let Some(frame) = state
                            .windows
                            .get_mut(id)
                            .and_then(|window| window.frame.widget_mut())
                    {
                        match ime.keyboard(id, frame, key) {
                            Ok(true) => return,
                            Ok(false) => (),
                            Err(error) => {
                                state.failure = Err(error);
                                return;
                            }
                        }
                    }
                    #[cfg(feature = "gallery-probe")]
                    if phase == Phase::Pressed
                        && let Key::Command(command) = key
                        && let Some(frame) =
                            state.windows.get_mut(id).and_then(|w| w.frame.widget_mut())
                        && frame.local_text_command(command)
                    {
                        state.refresh_widget(id);
                        return;
                    }
                    #[cfg(feature = "widget-probe")]
                    if phase == Phase::Pressed
                        && let Some(extend) = selection
                        && let Some(frame) =
                            state.windows.get_mut(id).and_then(|w| w.frame.widget_mut())
                        && frame.local_text_navigation(key, extend, false)
                    {
                        state.refresh_widget(id);
                        return;
                    }
                    #[cfg(feature = "shell-fixtures")]
                    if key == Key::Escape && phase == Phase::Pressed {
                        #[cfg(feature = "gallery-probe")]
                        let fixture = state.gallery.is_none();
                        #[cfg(not(feature = "gallery-probe"))]
                        let fixture = true;
                        if fixture {
                            state.close(id);
                            return;
                        }
                    }
                    state.input(id, Input::Key { key, phase });
                }
            }
            wl_keyboard::Event::Enter { surface, .. } => {
                state.set_keyboard_window(state.surface_owner(&surface));
            }
            wl_keyboard::Event::Leave { surface, .. }
                if state.surface_owner(&surface) == state.keyboard_window =>
            {
                state.set_keyboard_window(None);
            }
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::UploadRows;

    #[test]
    fn alternating_slots_repair_every_damaged_row_before_reuse() {
        let mut pending = [UploadRows::full(8), UploadRows::full(8)];
        let mut slots = [[0; 8]; 2];
        let mut shadow = [1; 8];
        let mut uploaded = 0;
        for (step, (top, bottom)) in [(0, 8), (2, 3), (6, 7), (4, 5), (0, 1)]
            .into_iter()
            .enumerate()
        {
            shadow[top..bottom].fill(step + 2);
            for dirty in &mut pending {
                dirty.include(top as u32, bottom as u32);
            }
            let slot = step % slots.len();
            let range = pending[slot].span(1);
            uploaded += range.len();
            slots[slot][range.clone()].copy_from_slice(&shadow[range]);
            pending[slot] = UploadRows::default();
            assert_eq!(slots[slot], shadow);
        }
        assert!(uploaded < slots[0].len() * 5);
    }
}
