//! Shared native Wayland seat clipboard and receive-only file DnD.

use std::{
    collections::{HashMap, hash_map::RandomState},
    hash::BuildHasher,
    os::fd::AsFd,
    sync::Mutex,
    time::Instant,
};

use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use smithay_client_toolkit::{
    data_device_manager::{
        DataDeviceManagerState,
        data_source::{CopyPasteSource, DataSourceData},
    },
    globals::GlobalData,
};
use wayland_client::protocol::{wl_keyboard, wl_pointer};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
    backend::Backend,
    backend::ObjectId,
    globals::{GlobalList, GlobalListContents, registry_queue_init},
    protocol::{
        wl_callback::WlCallback,
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::{DndAction, WlDataDeviceManager},
        wl_data_offer::{self, WlDataOffer},
        wl_data_source::{self, WlDataSource},
        wl_registry::{self, WlRegistry},
        wl_seat::{self, WlSeat},
        wl_surface::WlSurface,
    },
};
use winit::{
    event_loop::OwnedDisplayHandle,
    window::{Window, WindowId},
};
use {wl_keyboard::WlKeyboard, wl_pointer::WlPointer};

use super::{CLIPBOARD_MAX_BYTES, DesktopError, check_text, transfer};
#[cfg(all(feature = "linux-native-shell-experiment", target_env = "gnu"))]
use crate::text::TextClipboard;
use crate::text::{ClipboardWrite, PendingClipboardWrite};
mod order;
use order::{Order, Scope, Stamp, Trigger};

#[cfg(all(feature = "linux-native-shell-experiment", target_env = "gnu"))]
pub mod shared_queue;
const URI_LIST: &str = "text/uri-list";
const TEXT: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];

pub(in crate::desktop) struct WaylandServices {
    transfer: NativeWaylandTransfer,
    windows: HashMap<WindowId, NativeWaylandSurface>,
    scope: Scope,
    // Must outlive the guest state, event queue and connection.
    _display: OwnedDisplayHandle,
}

impl WaylandServices {
    #[allow(unsafe_code)]
    pub(in crate::desktop) fn connect(display: OwnedDisplayHandle) -> Option<Self> {
        let RawDisplayHandle::Wayland(raw) = display.display_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: winit owns this live wl_display. _display keeps it alive after every guest proxy
        // is dropped. This connection never disconnects the host display. After initial registry
        // discovery, only winit reads incoming socket events; we dispatch this queue on its thread.
        let backend = unsafe { Backend::from_foreign_display(raw.display.as_ptr().cast()) };
        let transfer = NativeWaylandTransfer::bind(&Connection::from_backend(backend))?;
        Some(Self {
            transfer,
            windows: HashMap::new(),
            scope: Scope::Ambient,
            _display: display,
        })
    }

    pub(in crate::desktop) fn register(&mut self, window: &Window) {
        if let Some(surface) = raw_surface(window)
            && let Some(key) = self.transfer.register_raw(surface)
        {
            self.windows.insert(window.id(), key);
        }
    }

    pub(in crate::desktop) fn unregister(&mut self, window: &Window) {
        if let Some(surface) = self.windows.remove(&window.id()) {
            self.transfer.unregister(surface);
        }
    }

    pub(in crate::desktop) fn pump(&mut self) -> Result<(), DesktopError> {
        self.transfer.pump()
    }

    pub(in crate::desktop) fn flush_before_host(&self) -> Result<(), DesktopError> {
        let conn = &self.transfer.connection;
        drain_host_output(
            || conn.flush(),
            |deadline| transfer::wait_writable(conn, deadline),
        )
    }

    pub(in crate::desktop) fn begin_input(
        &mut self,
        window: WindowId,
        event: &winit::event::WindowEvent,
    ) {
        self.scope = self
            .windows
            .get(&window)
            .map_or(Scope::Ambient, |&surface| {
                self.transfer.state.order.start(surface, event)
            });
    }

    pub(in crate::desktop) fn end_input(&mut self) {
        self.scope = Scope::Ambient;
    }

    pub(in crate::desktop) fn finish_input_batch(&mut self) {
        self.transfer.state.order.reset();
    }

    fn stamp(&self, window: NativeWaylandSurface) -> Result<Option<Stamp>, DesktopError> {
        match self.scope {
            Scope::Ambient => Ok(None),
            Scope::Input(Some(stamp)) if stamp.surface == window => Ok(Some(stamp)),
            Scope::Input(_) => Err(DesktopError::ClipboardUnavailable),
        }
    }

    pub(in crate::desktop) fn take_drops(&mut self) -> Vec<(WindowId, PendingFileDrop)> {
        self.transfer
            .take_drops()
            .into_iter()
            .filter_map(|drop| {
                self.windows
                    .iter()
                    .find_map(|(&id, &key)| (key == drop.surface).then_some(id))
                    .map(|id| (id, drop))
            })
            .collect()
    }

    pub(in crate::desktop) fn supports(&self, window: WindowId) -> bool {
        self.windows
            .get(&window)
            .is_some_and(|&key| self.transfer.supports(key))
    }

    pub(super) fn read(&mut self, window: WindowId) -> Result<Option<String>, DesktopError> {
        let key = *self
            .windows
            .get(&window)
            .ok_or(DesktopError::ClipboardUnavailable)?;
        self.transfer.read(key, self.stamp(key)?)
    }

    pub(super) fn write(
        &mut self,
        window: WindowId,
        text: &str,
    ) -> Result<ClipboardWrite, DesktopError> {
        let key = *self
            .windows
            .get(&window)
            .ok_or(DesktopError::ClipboardUnavailable)?;
        let queue = self
            .transfer
            .queue
            .as_ref()
            .expect("winit has a guest queue")
            .handle();
        self.transfer.write(key, self.stamp(key)?, text, &queue)
    }

    #[cfg(feature = "text-widgets")]
    pub(in crate::desktop) fn allows_cut(&self, window: WindowId, write: &ClipboardWrite) -> bool {
        self.windows
            .get(&window)
            .is_some_and(|&surface| self.transfer.state.allows_cut(surface, write))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeWaylandSurface {
    raw: usize,
    generation: u64,
}

// Keep only live surfaces in address order. A recycled native pointer must
// never reuse the key of a previously registered toplevel.
struct Surfaces {
    live: Vec<NativeWaylandSurface>,
    next_generation: u64,
}

impl Surfaces {
    fn new() -> Self {
        Self {
            live: Vec::new(),
            next_generation: 1,
        }
    }

    fn index(&self, raw: usize) -> Result<usize, usize> {
        self.live.binary_search_by_key(&raw, |surface| surface.raw)
    }

    fn get(&self, raw: usize) -> Option<NativeWaylandSurface> {
        Some(self.live[self.index(raw).ok()?])
    }

    fn register(&mut self, raw: usize) -> Option<NativeWaylandSurface> {
        if raw == 0 {
            return None;
        }
        match self.index(raw) {
            Ok(index) => Some(self.live[index]),
            Err(index) => {
                let generation = self.next_generation;
                self.next_generation = generation.checked_add(1)?;
                let key = NativeWaylandSurface { raw, generation };
                self.live.insert(index, key);
                Some(key)
            }
        }
    }

    fn remove(&mut self, key: NativeWaylandSurface) -> bool {
        if let Ok(index) = self.index(key.raw)
            && self.live[index] == key
        {
            self.live.remove(index);
            return true;
        }
        false
    }
}

pub struct NativeWaylandTransfer {
    state: State,
    queue: Option<EventQueue<State>>,
    connection: Connection,
}

impl NativeWaylandTransfer {
    /// Bind on the runner's existing connection. The runner performs socket reads;
    /// the transfer layer only pumps its own event queue after registry discovery.
    pub fn bind(connection: &Connection) -> Option<Self> {
        let connection = connection.clone();
        let (globals, queue) = registry_queue_init::<State>(&connection).ok()?;
        Self::from_globals(connection, &globals, queue, true)
    }

    /// Bind data-device events on the private runner's own ordered queue.
    #[cfg(all(feature = "linux-native-shell-experiment", target_env = "gnu"))]
    pub fn bind_with_globals<D>(
        connection: &Connection,
        globals: &GlobalList,
        queue: &QueueHandle<D>,
    ) -> Option<Self>
    where
        D: Dispatch<WlDataDeviceManager, GlobalData>
            + Dispatch<WlSeat, u32>
            + Dispatch<WlDataDevice, u32>
            + 'static,
    {
        Self::bind_on_queue(connection.clone(), globals, queue, false)
    }

    fn from_globals(
        connection: Connection,
        globals: &GlobalList,
        queue: EventQueue<State>,
        mirror_input: bool,
    ) -> Option<Self> {
        let mut transfer = Self::bind_on_queue(connection, globals, &queue.handle(), mirror_input)?;
        transfer.queue = Some(queue);
        Some(transfer)
    }

    fn bind_on_queue<D>(
        connection: Connection,
        globals: &GlobalList,
        qh: &QueueHandle<D>,
        mirror_input: bool,
    ) -> Option<Self>
    where
        D: Dispatch<WlDataDeviceManager, GlobalData>
            + Dispatch<WlSeat, u32>
            + Dispatch<WlDataDevice, u32>
            + 'static,
    {
        if globals.registry().backend().upgrade().as_ref() != Some(&connection.backend()) {
            return None;
        }
        let manager = DataDeviceManagerState::bind(globals, qh).ok()?;
        let mut state = State {
            manager,
            mirror_input,
            seats: Vec::new(),
            surfaces: Surfaces::new(),
            order: Order::default(),
            dropped: Vec::new(),
        };
        globals.contents().with_list(|list| {
            for global in list {
                if global.interface == WlSeat::interface().name {
                    state.add_seat(globals.registry(), qh, global.name, global.version);
                }
            }
        });
        flush_pending(&connection).ok()?;
        Some(Self {
            state,
            queue: None,
            connection,
        })
    }

    #[cfg(all(feature = "linux-native-shell-experiment", target_env = "gnu"))]
    pub fn registry_event<D>(
        &mut self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        queue: &QueueHandle<D>,
    ) where
        D: Dispatch<WlSeat, u32> + Dispatch<WlDataDevice, u32> + 'static,
    {
        if registry.backend().upgrade().as_ref() != Some(&self.connection.backend()) {
            return;
        }
        self.state.registry_event(registry, event, queue);
    }

    #[cfg(all(feature = "linux-native-shell-experiment", target_env = "gnu"))]
    pub fn register(&mut self, surface: &WlSurface) -> Option<NativeWaylandSurface> {
        if surface.backend().upgrade().as_ref() != Some(&self.connection.backend()) {
            return None;
        }
        self.register_raw(surface_id(surface))
    }

    fn register_raw(&mut self, raw: usize) -> Option<NativeWaylandSurface> {
        self.state.surfaces.register(raw)
    }

    pub fn unregister(&mut self, key: NativeWaylandSurface) {
        let surface = key.raw;
        if self.state.surfaces.remove(key) {
            self.state.dropped.retain(|drop| drop.surface != key);
            for seat in &mut self.state.seats {
                if seat.key_focus == Some(surface) {
                    seat.key_focus = None;
                    seat.focus_epoch = seat.focus_epoch.wrapping_add(1);
                    seat.key_serial = None;
                }
                if seat.pointer_focus == Some(surface) {
                    seat.pointer_focus = None;
                    seat.pointer_serial = None;
                }
            }
        }
    }

    /// Private runner: input and its serial arrive on the window event queue.
    /// Mirroring those events on a second queue would allow future input to overtake a callback.
    #[cfg(all(feature = "linux-native-shell-experiment", target_env = "gnu"))]
    pub fn record_input(
        &mut self,
        seat: u32,
        surface: Option<NativeWaylandSurface>,
        serial: Option<u32>,
        keyboard: bool,
    ) {
        if self.state.mirror_input {
            return;
        }
        let raw = surface
            .filter(|&key| self.state.surfaces.get(key.raw) == Some(key))
            .map(|key| key.raw);
        if let Some(seat) = self.state.seat_mut(seat) {
            if keyboard && (seat.key_focus != raw || serial.is_none()) {
                seat.focus_epoch = seat.focus_epoch.wrapping_add(1);
            }
            let (focus, last) = if keyboard {
                (&mut seat.key_focus, &mut seat.key_serial)
            } else {
                (&mut seat.pointer_focus, &mut seat.pointer_serial)
            };
            *focus = raw;
            *last = raw.and(serial).map(|serial| (Instant::now(), serial));
        }
    }

    pub fn pump(&mut self) -> Result<(), DesktopError> {
        if let Some(queue) = &mut self.queue {
            queue
                .dispatch_pending(&mut self.state)
                .map_err(|_| DesktopError::ClipboardTransfer)?;
        }
        flush_pending(&self.connection)
    }

    pub fn take_drops(&mut self) -> Vec<PendingFileDrop> {
        std::mem::take(&mut self.state.dropped)
    }

    pub fn supports(&self, key: NativeWaylandSurface) -> bool {
        !self.state.seats.is_empty() && self.state.surfaces.get(key.raw) == Some(key)
    }

    #[cfg(all(feature = "linux-native-shell-experiment", target_env = "gnu"))]
    pub fn clipboard<'a, D>(
        &'a mut self,
        key: NativeWaylandSurface,
        queue: &'a QueueHandle<D>,
    ) -> impl TextClipboard<Error = DesktopError> + 'a
    where
        D: Dispatch<WlDataSource, DataSourceData> + Dispatch<WlCallback, ObjectId> + 'static,
    {
        SurfaceClipboard(self, key, queue)
    }

    fn read(
        &mut self,
        window: NativeWaylandSurface,
        context: Option<Stamp>,
    ) -> Result<Option<String>, DesktopError> {
        let seat = self
            .state
            .selection_seat(window, context)
            .ok_or(DesktopError::ClipboardUnavailable)?;
        // A local write is usable by the next operation before the compositor's
        // selection echo. The sync fence ends this provisional ownership even
        // if the server rejected the serial or another owner won the selection.
        if context.is_none()
            && let Some(pending) = seat.publications.last()
            && pending.window == window
            && pending.focus_epoch == seat.focus_epoch
        {
            return Ok(Some(pending.text.clone()));
        }
        let Some(offer) = &seat.selection else {
            return Ok(None);
        };
        if let Some(owner) = seat.sources().find(|owner| offer.has_mime(&owner.stamp)) {
            return Ok(Some(owner.text.clone()));
        }
        let Some(mime) = TEXT.into_iter().find(|mime| offer.has_mime(mime)) else {
            return Ok(None);
        };
        let pipe = offer
            .receive(mime)
            .map_err(|_| DesktopError::ClipboardTransfer)?;
        self.connection
            .flush()
            .map_err(|_| DesktopError::ClipboardTransfer)?;
        let bytes = transfer::read(pipe, CLIPBOARD_MAX_BYTES)
            .map_err(|_| DesktopError::ClipboardTransfer)?;
        let text = String::from_utf8(bytes).map_err(|_| DesktopError::InvalidClipboardText)?;
        check_text(&text)?;
        Ok(Some(text))
    }

    fn write<D>(
        &mut self,
        window: NativeWaylandSurface,
        context: Option<Stamp>,
        text: &str,
        queue: &QueueHandle<D>,
    ) -> Result<ClipboardWrite, DesktopError>
    where
        D: Dispatch<WlDataSource, DataSourceData> + Dispatch<WlCallback, ObjectId> + 'static,
    {
        check_text(text)?;
        let seat = self
            .state
            .selection_seat(window, context)
            .ok_or(DesktopError::ClipboardUnavailable)?;
        if seat.publications.len() == MAX_PENDING_PUBLICATIONS {
            return Err(DesktopError::ClipboardTransfer);
        }
        let focus_epoch = seat.focus_epoch;
        let serial = context
            .map(|stamp| stamp.serial)
            .or_else(|| seat.serial().map(|(_, serial)| serial))
            .ok_or(DesktopError::ClipboardUnavailable)?;
        let stamp = format!(
            "application/x-pixelui-selection-{:016x}",
            RandomState::new().hash_one((std::process::id(), seat.id, serial))
        );
        let source = self
            .state
            .manager
            .create_copy_paste_source(queue, TEXT.into_iter().chain([stamp.as_str()]));
        seat.device.set_selection(Some(source.inner()), serial);
        self.connection.display().sync(queue, source.inner().id());
        flush_pending(&self.connection)?;
        let (receipt, publication) = ClipboardWrite::pending();
        // Rejected or still provisional writes must not displace the source
        // that actually owns the clipboard. Every fence matches its own id.
        let seat_id = seat.id;
        let seat = self.state.seat_mut(seat_id).expect("live selected seat");
        seat.publications.push(Owner {
            source,
            text: text.into(),
            stamp,
            window,
            focus_epoch,
            receipt: publication,
            #[cfg(feature = "text-widgets")]
            echoed_selection: None,
        });
        Ok(receipt)
    }
}

fn flush_pending(connection: &Connection) -> Result<(), DesktopError> {
    classify_flush(connection.flush())
}

// The stock host immediately re-flushes this same display and exits on
// WouldBlock. Retry transient backpressure at its batch handoff, with the
// same finite ceiling as other Wayland service I/O (no indefinite main wait).
fn drain_host_output(
    mut flush: impl FnMut() -> Result<(), wayland_client::backend::WaylandError>,
    mut wait: impl FnMut(Instant) -> std::io::Result<()>,
) -> Result<(), DesktopError> {
    use std::{io::ErrorKind, time::Duration};
    use wayland_client::backend::WaylandError;
    let deadline = Instant::now() + Duration::from_millis(250);
    loop {
        match flush() {
            Err(WaylandError::Io(error)) if error.kind() == ErrorKind::WouldBlock => {
                wait(deadline).map_err(|_| DesktopError::ClipboardTransfer)?;
            }
            result => return classify_flush(result),
        }
    }
}

fn classify_flush(
    result: Result<(), wayland_client::backend::WaylandError>,
) -> Result<(), DesktopError> {
    use std::io::ErrorKind;
    use wayland_client::backend::WaylandError;
    match result {
        Ok(()) => Ok(()),
        Err(WaylandError::Io(error)) if error.kind() == ErrorKind::WouldBlock => Ok(()),
        Err(_) => Err(DesktopError::ClipboardTransfer),
    }
}

#[test]
fn guest_flush_backpressure_does_not_teardown_services() {
    use std::io::ErrorKind;
    use wayland_client::backend::WaylandError;
    assert!(classify_flush(Err(WaylandError::Io(ErrorKind::WouldBlock.into()))).is_ok());
    assert!(classify_flush(Ok(())).is_ok());
    assert!(matches!(
        classify_flush(Err(WaylandError::Io(ErrorKind::BrokenPipe.into()))),
        Err(DesktopError::ClipboardTransfer)
    ));
}

#[test]
fn host_handoff_retries_a_blocked_shared_display_without_waiting_on_success() {
    use std::{cell::Cell, io::ErrorKind};
    use wayland_client::backend::WaylandError;
    let attempts = Cell::new(0);
    let waits = Cell::new(0);
    let blocked = || Err(WaylandError::Io(ErrorKind::WouldBlock.into()));
    drain_host_output(
        || {
            let before = attempts.replace(attempts.get() + 1);
            if before < 2 { blocked() } else { Ok(()) }
        },
        |_| {
            waits.set(waits.get() + 1);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!((attempts.get(), waits.get()), (3, 2));
    assert!(matches!(
        drain_host_output(blocked, |_| Err(ErrorKind::TimedOut.into())),
        Err(DesktopError::ClipboardTransfer)
    ));
}

#[cfg(all(feature = "linux-native-shell-experiment", target_env = "gnu"))]
struct SurfaceClipboard<'a, D>(
    &'a mut NativeWaylandTransfer,
    NativeWaylandSurface,
    &'a QueueHandle<D>,
);
#[cfg(all(feature = "linux-native-shell-experiment", target_env = "gnu"))]
impl<D> TextClipboard for SurfaceClipboard<'_, D>
where
    D: Dispatch<WlDataSource, DataSourceData> + Dispatch<WlCallback, ObjectId> + 'static,
{
    type Error = DesktopError;
    fn read_text(&mut self) -> Result<Option<String>, DesktopError> {
        self.0.read(self.1, None)
    }
    fn write_text(&mut self, text: &str) -> Result<(), DesktopError> {
        self.publish_text(text).map(|_| ())
    }
    fn publish_text(&mut self, text: &str) -> Result<ClipboardWrite, DesktopError> {
        self.0.write(self.1, None, text, self.2)
    }
}

fn raw_surface(window: &Window) -> Option<usize> {
    if let RawWindowHandle::Wayland(raw) = window.window_handle().ok()?.as_raw() {
        Some(raw.surface.as_ptr() as usize)
    } else {
        None
    }
}

fn surface_id(surface: &WlSurface) -> usize {
    surface.id().as_ptr() as usize
}

struct State {
    manager: DataDeviceManagerState,
    mirror_input: bool,
    seats: Vec<Seat>,
    surfaces: Surfaces,
    dropped: Vec<PendingFileDrop>,
    order: Order,
}

struct Seat {
    id: u32,
    proxy: WlSeat,
    device: WlDataDevice,
    unassigned: Vec<Offer>,
    selection: Option<Offer>,
    drag: Option<Drag>,
    keyboard: Option<WlKeyboard>,
    pointer: Option<WlPointer>,
    key_focus: Option<usize>,
    pointer_focus: Option<usize>,
    focus_epoch: u64,
    selection_epoch: u64,
    key_serial: Option<(Instant, u32)>,
    pointer_serial: Option<(Instant, u32)>,
    owner: Option<Owner>,
    previous: Option<Owner>,
    publications: Vec<Owner>,
    button_frame: Vec<(NativeWaylandSurface, Trigger, Option<Stamp>)>,
}

struct Owner {
    source: CopyPasteSource,
    text: String,
    stamp: String,
    window: NativeWaylandSurface,
    focus_epoch: u64,
    receipt: PendingClipboardWrite,
    #[cfg(feature = "text-widgets")]
    echoed_selection: Option<u64>,
}

const MAX_PENDING_PUBLICATIONS: usize = 2;

impl Seat {
    fn stamp(&self, window: NativeWaylandSurface, serial: u32) -> Option<Stamp> {
        (self.key_focus == Some(window.raw)).then_some(Stamp {
            seat: self.id,
            surface: window,
            serial,
            focus: self.focus_epoch,
            selection: self.selection_epoch,
        })
    }

    fn sources(&self) -> impl Iterator<Item = &Owner> {
        self.owner
            .iter()
            .chain(&self.previous)
            .chain(&self.publications)
    }

    fn serial(&self) -> Option<(Instant, u32)> {
        self.key_serial
            .into_iter()
            .chain(
                self.pointer_serial
                    .filter(|_| self.pointer_focus == self.key_focus),
            )
            .max_by_key(|(when, _)| *when)
    }

    fn still_focused(&self, owner: &Owner) -> bool {
        self.key_focus == Some(owner.window.raw) && self.focus_epoch == owner.focus_epoch
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        if self.device.version() >= 2 {
            self.device.release();
        }
        if let Some(keyboard) = &self.keyboard
            && keyboard.version() >= 3
        {
            keyboard.release();
        }
        if let Some(pointer) = &self.pointer
            && pointer.version() >= 3
        {
            pointer.release();
        }
        if self.proxy.version() >= 5 {
            self.proxy.release();
        }
    }
}

impl State {
    // A fence acknowledges publication, not permission to edit the document.
    // Use the live state of the particular seat/source after all queued input.
    #[cfg(feature = "text-widgets")]
    fn allows_cut(&self, window: NativeWaylandSurface, write: &ClipboardWrite) -> bool {
        self.surfaces.get(window.raw) == Some(window)
            && self.seats.iter().any(|seat| {
                seat.owner.as_ref().is_some_and(|owner| {
                    owner.window == window
                        && owner.receipt.matches(write)
                        && seat.still_focused(owner)
                        && owner.echoed_selection == Some(seat.selection_epoch)
                        && owner.source.inner().is_alive()
                })
            })
    }

    fn seat_index(&self, id: u32) -> Option<usize> {
        self.seats.iter().position(|seat| seat.id == id)
    }

    fn seat_mut(&mut self, id: u32) -> Option<&mut Seat> {
        let index = self.seat_index(id)?;
        self.seats.get_mut(index)
    }

    fn add_seat<D>(&mut self, registry: &WlRegistry, qh: &QueueHandle<D>, id: u32, version: u32)
    where
        D: Dispatch<WlSeat, u32> + Dispatch<WlDataDevice, u32> + 'static,
    {
        if self.seat_index(id).is_some() {
            return;
        }
        let proxy: WlSeat = registry.bind(id, version.min(5), qh, id);
        let device = self
            .manager
            .data_device_manager()
            .get_data_device(&proxy, qh, id);
        self.seats.push(Seat {
            id,
            proxy,
            device,
            unassigned: Vec::new(),
            selection: None,
            drag: None,
            keyboard: None,
            pointer: None,
            key_focus: None,
            pointer_focus: None,
            focus_epoch: 0,
            selection_epoch: 0,
            key_serial: None,
            pointer_serial: None,
            owner: None,
            previous: None,
            publications: Vec::new(),
            button_frame: Vec::new(),
        });
    }

    fn selection_seat(
        &self,
        window: NativeWaylandSurface,
        context: Option<Stamp>,
    ) -> Option<&Seat> {
        let Some(stamp) = context else {
            return self.focused_seat(window);
        };
        if self.surfaces.get(window.raw) != Some(window) || stamp.surface != window {
            return None;
        }
        self.seats.iter().find(|seat| {
            seat.id == stamp.seat
                && seat.key_focus == Some(window.raw)
                && seat.focus_epoch == stamp.focus
                && seat.selection_epoch == stamp.selection
        })
    }

    fn mirror_trigger(&mut self, id: u32, surface: Option<usize>, trigger: Trigger, serial: u32) {
        let Some(window) = surface.and_then(|raw| self.surfaces.get(raw)) else {
            return;
        };
        let stamp = self
            .seat_index(id)
            .and_then(|i| self.seats[i].stamp(window, serial));
        self.order.push(window, trigger, stamp);
    }

    fn focused_seat(&self, window: NativeWaylandSurface) -> Option<&Seat> {
        if self.surfaces.get(window.raw) != Some(window) {
            return None;
        }
        self.seats
            .iter()
            .filter(|seat| seat.key_focus == Some(window.raw))
            .max_by_key(|seat| seat.serial())
    }

    fn registry_event<D>(
        &mut self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        qh: &QueueHandle<D>,
    ) where
        D: Dispatch<WlSeat, u32> + Dispatch<WlDataDevice, u32> + 'static,
    {
        match event {
            wl_registry::Event::Global {
                name,
                interface,
                version,
            } if interface == WlSeat::interface().name => {
                self.add_seat(registry, qh, name, version)
            }
            wl_registry::Event::GlobalRemove { name } => {
                if let Some(index) = self.seat_index(name) {
                    self.seats.swap_remove(index);
                }
            }
            _ => {}
        }
    }

    fn send_clipboard(
        &self,
        source: &WlDataSource,
        mime: &str,
        fd: impl std::io::Write + std::os::fd::AsFd,
    ) {
        if TEXT.contains(&mime)
            && let Some(owner) = self
                .seats
                .iter()
                .flat_map(Seat::sources)
                .find(|owner| owner.source.inner() == source)
        {
            let _ = transfer::write(fd, owner.text.as_bytes());
        }
    }

    fn cancel_clipboard(&mut self, source: &WlDataSource) {
        for seat in &mut self.seats {
            seat.publications
                .retain(|posted| posted.source.inner() != source);
            for slot in [&mut seat.owner, &mut seat.previous] {
                if slot
                    .as_ref()
                    .is_some_and(|owner| owner.source.inner() == source)
                {
                    *slot = None;
                }
            }
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        state.registry_event(registry, event, qh);
    }
}

impl Dispatch<WlSeat, u32> for State {
    fn event(
        state: &mut Self,
        proxy: &WlSeat,
        event: wl_seat::Event,
        id: &u32,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if !state.mirror_input {
            return;
        }
        let Some(seat) = state.seat_mut(*id) else {
            return;
        };
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        {
            if capabilities.contains(wl_seat::Capability::Keyboard) {
                if seat.keyboard.is_none() {
                    seat.keyboard = Some(proxy.get_keyboard(qh, *id));
                }
            } else if let Some(keyboard) = seat.keyboard.take() {
                if keyboard.version() >= 3 {
                    keyboard.release();
                }
                seat.key_focus = None;
                seat.focus_epoch = seat.focus_epoch.wrapping_add(1);
                seat.key_serial = None;
            }
            if capabilities.contains(wl_seat::Capability::Pointer) {
                if seat.pointer.is_none() {
                    seat.pointer = Some(proxy.get_pointer(qh, *id));
                }
            } else if let Some(pointer) = seat.pointer.take() {
                if pointer.version() >= 3 {
                    pointer.release();
                }
                seat.pointer_focus = None;
                seat.pointer_serial = None;
                seat.button_frame.clear();
            }
        }
    }
}

impl Dispatch<WlKeyboard, u32> for State {
    fn event(
        state: &mut Self,
        proxy: &WlKeyboard,
        event: wl_keyboard::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(seat) = state
            .seat_mut(*id)
            .filter(|seat| seat.keyboard.as_ref() == Some(proxy))
        else {
            return;
        };
        match event {
            wl_keyboard::Event::Enter { surface, .. } => {
                seat.key_focus = Some(surface_id(&surface));
                seat.focus_epoch = seat.focus_epoch.wrapping_add(1);
                seat.key_serial = None;
            }
            wl_keyboard::Event::Leave { .. } => {
                seat.key_focus = None;
                seat.focus_epoch = seat.focus_epoch.wrapping_add(1);
                seat.key_serial = None;
            }
            wl_keyboard::Event::Key {
                serial,
                key,
                state: WEnum::Value(phase),
                ..
            } => {
                seat.key_serial = Some((Instant::now(), serial));
                let window = seat.key_focus;
                state.mirror_trigger(
                    *id,
                    window,
                    Trigger::Key(key, phase == wl_keyboard::KeyState::Pressed),
                    serial,
                );
            }
            _ => {}
        }
    }
}

impl Dispatch<WlPointer, u32> for State {
    fn event(
        state: &mut Self,
        proxy: &WlPointer,
        event: wl_pointer::Event,
        id: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(index) = state.seat_index(*id) else {
            return;
        };
        let seat = &mut state.seats[index];
        if seat.pointer.as_ref() != Some(proxy) {
            return;
        };
        match event {
            wl_pointer::Event::Enter { surface, .. } => {
                seat.pointer_focus = Some(surface_id(&surface));
                seat.pointer_serial = None;
            }
            wl_pointer::Event::Leave { .. } => {
                seat.pointer_focus = None;
                seat.pointer_serial = None;
            }
            wl_pointer::Event::Button {
                serial,
                button,
                state: WEnum::Value(phase),
                ..
            } => {
                seat.pointer_serial = Some((Instant::now(), serial));
                let Some(window) = seat.pointer_focus.and_then(|raw| state.surfaces.get(raw))
                else {
                    return;
                };
                let trigger = Trigger::Button(
                    order::button(button),
                    phase == wl_pointer::ButtonState::Pressed,
                );
                let stamp = seat.stamp(window, serial);
                if proxy.version() < 5 {
                    state.order.push(window, trigger, stamp);
                } else if seat.button_frame.len() == order::LIMIT {
                    seat.button_frame.clear();
                    state.order.invalidate();
                } else {
                    seat.button_frame.push((window, trigger, stamp));
                }
            }
            wl_pointer::Event::Frame => {
                for (window, trigger, stamp) in seat.button_frame.drain(..) {
                    state.order.push(window, trigger, stamp);
                }
            }
            _ => {}
        }
    }
}

/// A decoded local drop. Losing the target, or failing to deliver it, rejects the offer.
pub struct PendingFileDrop {
    pub surface: NativeWaylandSurface,
    pub paths: Vec<std::path::PathBuf>,
    offer: Offer,
}

impl PendingFileDrop {
    pub fn accept(self) {
        if self.offer.0.version() >= 3 {
            self.offer.0.finish();
        }
    }
}

// Every incoming protocol offer has one owner: unassigned, selection, drag,
// or pending application delivery. A new Enter cannot destroy a previous drop.
struct Offer(WlDataOffer);

impl Offer {
    fn has_mime(&self, mime: &str) -> bool {
        self.0.data::<WaylandOfferData>().is_some_and(|data| {
            data.0
                .lock()
                .expect("offer data")
                .mimes
                .iter()
                .any(|offered| offered == mime)
        })
    }

    fn selected_copy(&self) -> bool {
        self.0.version() < 3
            || self
                .0
                .data::<WaylandOfferData>()
                .is_some_and(|data| data.0.lock().expect("offer data").copy)
    }

    fn receive(&self, mime: &str) -> std::io::Result<std::fs::File> {
        let (read, write) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC)?;
        self.0.receive(mime.into(), write.as_fd());
        Ok(read.into())
    }
}

impl Drop for Offer {
    fn drop(&mut self) {
        self.0.destroy();
    }
}

#[derive(Clone, Default)]
pub struct WaylandOfferData(std::sync::Arc<Mutex<OfferData>>);

#[derive(Default)]
struct OfferData {
    mimes: Vec<String>,
    copy: bool,
}

struct Drag {
    offer: Offer,
    surface: Option<NativeWaylandSurface>,
}

impl WaylandOfferData {
    fn apply(&self, event: wl_data_offer::Event) {
        let mut data = self.0.lock().expect("offer data");
        match event {
            wl_data_offer::Event::Offer { mime_type } => data.mimes.push(mime_type),
            wl_data_offer::Event::Action { dnd_action } => {
                data.copy = dnd_action == WEnum::Value(DndAction::Copy)
            }
            _ => (),
        }
    }
}

impl Dispatch<WlDataOffer, WaylandOfferData> for State {
    fn event(
        _: &mut Self,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        data: &WaylandOfferData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        data.apply(event);
    }
}

impl Seat {
    fn take_offer(&mut self, proxy: WlDataOffer) -> Option<Offer> {
        self.unassigned
            .iter()
            .position(|offer| offer.0 == proxy)
            .map(|index| self.unassigned.swap_remove(index))
    }
}

impl Dispatch<WlDataDevice, u32> for State {
    wayland_client::event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, WaylandOfferData::default())
    ]);

    fn event(
        state: &mut Self,
        device: &WlDataDevice,
        event: wl_data_device::Event,
        id: &u32,
        conn: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.data_device_event(device, event, *id, conn);
    }
}

impl State {
    fn data_device_event(
        &mut self,
        device: &WlDataDevice,
        event: wl_data_device::Event,
        id: u32,
        conn: &Connection,
    ) {
        let entered = match &event {
            wl_data_device::Event::Enter { surface, .. } => self.surfaces.get(surface_id(surface)),
            _ => None,
        };
        let Some(seat) = self.seat_mut(id).filter(|seat| seat.device == *device) else {
            if let wl_data_device::Event::DataOffer { id } = event {
                id.destroy();
            }
            return;
        };
        match event {
            wl_data_device::Event::DataOffer { id } => seat.unassigned.push(Offer(id)),
            wl_data_device::Event::Selection { id } => {
                seat.selection_epoch = seat.selection_epoch.wrapping_add(1);
                seat.selection = id.and_then(|offer| seat.take_offer(offer));
            }
            wl_data_device::Event::Enter { serial, id, .. } => {
                seat.drag = id.and_then(|proxy| seat.take_offer(proxy)).map(|offer| {
                    let target = entered.filter(|_| offer.has_mime(URI_LIST));
                    offer.0.accept(serial, target.map(|_| URI_LIST.into()));
                    if target.is_some() && offer.0.version() >= 3 {
                        offer.0.set_actions(DndAction::Copy, DndAction::Copy);
                    }
                    Drag {
                        offer,
                        surface: target,
                    }
                });
            }
            wl_data_device::Event::Leave => {
                seat.drag = None;
            }
            wl_data_device::Event::Drop => {
                if let Some(Drag {
                    offer,
                    surface: Some(surface),
                }) = seat.drag.take()
                    && self.surfaces.get(surface.raw) == Some(surface)
                    && offer.selected_copy()
                    && let Ok(pipe) = offer.receive(URI_LIST)
                    && conn.flush().is_ok()
                    && let Ok(bytes) = transfer::read(pipe, CLIPBOARD_MAX_BYTES)
                {
                    let paths: Vec<_> = transfer::file_paths(&bytes).collect();
                    if !paths.is_empty() {
                        self.dropped.push(PendingFileDrop {
                            surface,
                            paths,
                            offer,
                        });
                    }
                }
            }
            _ => (),
        }
    }
}

impl Dispatch<WlCallback, ObjectId> for State {
    fn event(
        state: &mut Self,
        _: &WlCallback,
        _: <WlCallback as Proxy>::Event,
        source: &ObjectId,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.selection_synced(source);
    }
}

impl State {
    fn selection_synced(&mut self, source: &ObjectId) {
        for seat in &mut self.seats {
            let Some(index) = seat
                .publications
                .iter()
                .position(|posted| posted.source.inner().id() == *source)
            else {
                continue;
            };
            let posted = seat.publications.remove(index);
            let echoed = seat
                .selection
                .as_ref()
                .is_some_and(|offer| offer.has_mime(&posted.stamp));
            let focus_valid = seat.still_focused(&posted)
                && self.surfaces.get(posted.window.raw) == Some(posted.window);
            posted.receipt.resolve(echoed && focus_valid);
            // Even a cut no longer safe to apply can have taken selection
            // ownership. Keep serving its bytes until a real successor wins.
            if echoed {
                #[cfg(feature = "text-widgets")]
                let posted = Owner {
                    echoed_selection: Some(seat.selection_epoch),
                    ..posted
                };
                seat.previous = seat.owner.replace(posted);
            }
            break;
        }
    }

    fn data_source_event(&mut self, source: &WlDataSource, event: wl_data_source::Event) {
        match event {
            wl_data_source::Event::Send { mime_type, fd } => {
                self.send_clipboard(source, &mime_type, std::fs::File::from(fd))
            }
            wl_data_source::Event::Cancelled => self.cancel_clipboard(source),
            _ => (),
        }
    }
}

impl Dispatch<WlDataSource, DataSourceData> for State {
    fn event(
        state: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        _: &DataSourceData,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        state.data_source_event(source, event);
    }
}

wayland_client::delegate_dispatch!(State: [WlDataDeviceManager: GlobalData] => DataDeviceManagerState);

#[cfg(test)]
mod offer_tests;

#[cfg(test)]
mod tests {
    use super::Surfaces;

    #[test]
    fn registry_rejects_stale_keys_after_native_address_reuse() {
        let mut surfaces = Surfaces::new();
        assert!(surfaces.register(0).is_none());
        let high = surfaces.register(usize::MAX).unwrap();
        let old = surfaces.register(17).unwrap();
        let low = surfaces.register(1).unwrap();
        assert_eq!(surfaces.register(17), Some(old));
        assert!(surfaces.remove(old));
        assert!(surfaces.get(17).is_none());
        let new = surfaces.register(17).unwrap();
        assert_ne!(new, old);
        assert!(!surfaces.remove(old));
        assert_eq!(surfaces.get(17), Some(new));
        assert_eq!(surfaces.get(1), Some(low));
        assert_eq!(surfaces.get(usize::MAX), Some(high));
    }

    #[test]
    fn exhausted_registry_can_lookup_and_remove_but_cannot_reuse_a_generation() {
        let mut surfaces = Surfaces::new();
        surfaces.next_generation = u64::MAX - 1;
        let last = surfaces.register(9).unwrap();
        assert!(surfaces.register(11).is_none());
        assert_eq!(surfaces.register(9), Some(last));
        assert!(surfaces.remove(last));
        assert!(surfaces.register(9).is_none());
    }
}
