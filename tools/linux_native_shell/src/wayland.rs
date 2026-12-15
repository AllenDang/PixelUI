mod events;

mod event_loop;
use event_loop::run_mode;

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
