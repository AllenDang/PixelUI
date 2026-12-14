//! Connect real Gallery callbacks to the native seat and portal without winit handles.
use super::*;
use pixelui::{
    desktop::{
        DesktopError, FileEvent, NativeDesktopHost, NativeWaylandTransfer, NativeWidgetFrame,
    },
    text::TextClipboard,
};
#[cfg(not(feature = "gallery-gio-chooser-probe"))]
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle, WindowHandle,
};
#[cfg(not(feature = "gallery-gio-chooser-probe"))]
use std::ptr::NonNull;

pub(super) struct Display<'a> {
    pub connection: &'a Connection,
    #[cfg(feature = "gallery-gio-chooser-probe")]
    pub globals: &'a wayland_client::globals::GlobalList,
}

pub(super) struct DispatchScope {
    pub focus: Option<usize>,
    pub pull_drops: bool,
}

#[cfg(not(feature = "gallery-gio-chooser-probe"))]
struct Parent<'a> {
    connection: &'a Connection,
    surface: &'a wl_surface::WlSurface,
}
#[cfg(not(feature = "gallery-gio-chooser-probe"))]
impl HasDisplayHandle for Parent<'_> {
    fn display_handle(&self) -> std::result::Result<DisplayHandle<'_>, HandleError> {
        let display = NonNull::new(self.connection.backend().display_ptr().cast())
            .ok_or(HandleError::Unavailable)?;
        // SAFETY: the owned connection stays alive until the chooser returns.
        Ok(unsafe {
            DisplayHandle::borrow_raw(RawDisplayHandle::Wayland(WaylandDisplayHandle::new(
                display,
            )))
        })
    }
}
#[cfg(not(feature = "gallery-gio-chooser-probe"))]
impl HasWindowHandle for Parent<'_> {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        let surface =
            NonNull::new(self.surface.id().as_ptr().cast()).ok_or(HandleError::Unavailable)?;
        // SAFETY: the toplevel and surface are retained while the chooser is running.
        Ok(unsafe {
            WindowHandle::borrow_raw(RawWindowHandle::Wayland(WaylandWindowHandle::new(surface)))
        })
    }
}

pub(super) fn wait_frame(
    connection: &Connection,
    queue: &mut wayland_client::EventQueue<State>,
    state: &mut State,
    deadline: Option<std::time::Instant>,
    #[cfg(feature = "gallery-ax-probe")] wake: Option<std::os::fd::RawFd>,
) -> Result<()> {
    use std::os::fd::AsRawFd;
    #[cfg(not(feature = "gallery-ax-probe"))]
    let wake: Option<std::os::fd::RawFd> = None;
    if wake.is_none() && deadline.is_none() {
        queue.blocking_dispatch(state)?;
        return Ok(());
    }
    if queue.dispatch_pending(state)? != 0 {
        return Ok(());
    }
    connection.flush()?;
    if let Some(guard) = queue.prepare_read() {
        let display = guard.connection_fd().as_raw_fd();
        #[cfg(feature = "gallery-ax-probe")]
        let ready = match wake {
            Some(wake) => crate::deadline::wait_ax(display, wake, deadline)?,
            None => crate::deadline::wait(display, deadline.expect("retained deadline"))?,
        };
        #[cfg(not(feature = "gallery-ax-probe"))]
        let ready = crate::deadline::wait(display, deadline.expect("retained deadline"))?;
        if ready {
            match guard.read() {
                Err(wayland_client::backend::WaylandError::Io(error))
                    if error.kind() == std::io::ErrorKind::WouldBlock => {}
                result => {
                    result?;
                }
            }
        }
        // With an AX-only wake, dropping the unconsumed guard cancels the
        // prepared read. Never block in libwayland on a non-display wake.
    }
    queue.dispatch_pending(state)?;
    Ok(())
}

pub(super) struct Desktop {
    host: NativeDesktopHost,
    transfer: Option<NativeWaylandTransfer>,
    next_id: usize,
    #[cfg(feature = "gallery-fractional-probe")]
    scaling: Option<super::fractional::Managers>,
}
impl Desktop {
    pub(super) fn new(
        host: NativeDesktopHost,
        connection: &Connection,
        globals: &wayland_client::globals::GlobalList,
        queue: &QueueHandle<State>,
        #[cfg(feature = "gallery-fractional-probe")] scaling: Option<super::fractional::Managers>,
    ) -> Self {
        Self {
            host,
            transfer: NativeWaylandTransfer::bind_with_globals(connection, globals, queue),
            next_id: 0,
            #[cfg(feature = "gallery-fractional-probe")]
            scaling,
        }
    }

    pub(super) fn open_next(
        &mut self,
        comp: &wl_compositor::WlCompositor,
        shell: &xdg_wm_base::XdgWmBase,
        queue: &QueueHandle<State>,
        frame: Box<NativeWidgetFrame>,
    ) -> Result<Toplevel> {
        let id = self.next_id;
        self.next_id = id.checked_add(1).ok_or("Wayland window ID exhausted")?;
        let title = frame.options().title.clone();
        let mut window = Toplevel::open(
            id,
            comp,
            shell,
            &title,
            "org.pixelui.gallery",
            queue,
            Contents::Editor(frame),
        )?;
        self.register(&mut window)?;
        Ok(window)
    }

    pub(super) fn registry_event(
        &mut self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        queue: &QueueHandle<State>,
    ) {
        if let Some(transfer) = &mut self.transfer {
            transfer.registry_event(registry, event, queue);
        }
    }

    pub(super) fn record_input(
        &mut self,
        seat: u32,
        surface: Option<pixelui::desktop::NativeWaylandSurface>,
        serial: Option<u32>,
        keyboard: bool,
    ) {
        if let Some(transfer) = &mut self.transfer {
            transfer.record_input(seat, surface, serial, keyboard);
        }
    }

    pub(super) fn register(&mut self, window: &mut Toplevel) -> Result<()> {
        #[cfg(feature = "gallery-fractional-probe")]
        if let Some(scaling) = &self.scaling {
            window.fractional = Some(scaling.attach(&window.surface)?);
        }
        window.transfer_key = self
            .transfer
            .as_mut()
            .and_then(|transfer| transfer.register(&window.surface));
        Ok(())
    }

    pub(super) fn unregister(&mut self, window: &mut Toplevel) {
        if let Some(key) = window.transfer_key.take()
            && let Some(transfer) = &mut self.transfer
        {
            transfer.unregister(key);
        }
    }

    pub(super) fn dispatch(
        &mut self,
        display: Display<'_>,
        comp: &wl_compositor::WlCompositor,
        shell: &xdg_wm_base::XdgWmBase,
        queue: &QueueHandle<State>,
        windows: &mut ActiveWindows,
        scope: DispatchScope,
    ) -> Result<()> {
        let mut drops = if scope.pull_drops {
            self.transfer
                .as_mut()
                .map_or_else(Vec::new, NativeWaylandTransfer::take_drops)
        } else {
            Vec::new()
        };
        let mut pending = Vec::new();
        for window in &mut windows.0 {
            let id = window.id;
            let Some(frame) = window.frame.widget_mut() else {
                continue;
            };
            let key = window.transfer_key;
            let mut clipboard = self.transfer.as_mut().and_then(|transfer| {
                key.filter(|&key| transfer.supports(key))
                    .map(|key| transfer.clipboard(key, queue))
            });
            #[cfg(not(feature = "gallery-gio-chooser-probe"))]
            let parent = Parent {
                connection: display.connection,
                surface: &window.surface,
            };
            let mut deliver = |event| -> Result<()> {
                let selection = clipboard
                    .as_mut()
                    .map(|clip| clip as &mut dyn TextClipboard<Error = DesktopError>);
                let child = self
                    .host
                    .dispatch_wayland(frame, event, selection, |request| {
                        #[cfg(not(feature = "gallery-gio-chooser-probe"))]
                        let choice = NativeDesktopHost::choose_file(request, &parent);
                        #[cfg(feature = "gallery-gio-chooser-probe")]
                        let choice = super::chooser::choose(
                            display.connection,
                            display.globals,
                            &window.surface,
                            request,
                        );
                        (choice, scope.focus == Some(id))
                    })?;
                pending.extend(child);
                Ok(())
            };
            for mut drop in drops.extract_if(.., |drop| Some(drop.surface) == key) {
                for path in std::mem::take(&mut drop.paths) {
                    deliver(Some(FileEvent::Dropped(path)))?;
                }
                drop.accept();
            }
            deliver(None)?;
        }
        for frame in pending {
            windows.push(self.open_next(comp, shell, queue, frame)?);
        }
        Ok(())
    }
}

impl pixelui::desktop::wayland_queue::TransferHost for State {
    fn enqueue_transfer(&mut self, event: impl FnOnce(&mut NativeWaylandTransfer) + 'static) {
        let apply = move |state: &mut State| {
            if let Some(transfer) = state
                .gallery
                .as_mut()
                .and_then(|desktop| desktop.transfer.as_mut())
            {
                event(transfer);
            }
        };
        if let Some(deferred) = &mut self.deferred {
            deferred.push(Box::new(move |state, _, _| apply(state)));
        } else {
            apply(self);
        }
    }
}

use pixelui::desktop::wayland_queue::{DataSourceData, GlobalData, OfferData};
use wayland_client::protocol::{
    wl_callback::WlCallback, wl_data_device::WlDataDevice,
    wl_data_device_manager::WlDataDeviceManager, wl_data_offer::WlDataOffer,
    wl_data_source::WlDataSource,
};

wayland_client::delegate_dispatch!(State: [WlDataDeviceManager: GlobalData] => NativeWaylandTransfer);
wayland_client::delegate_dispatch!(State: [wl_seat::WlSeat: u32] => NativeWaylandTransfer);
wayland_client::delegate_dispatch!(State: [WlDataDevice: u32] => NativeWaylandTransfer);
wayland_client::delegate_dispatch!(State: [WlDataOffer: OfferData] => NativeWaylandTransfer);
wayland_client::delegate_dispatch!(State: [WlDataSource: DataSourceData] => NativeWaylandTransfer);
wayland_client::delegate_dispatch!(State: [WlCallback: ObjectId] => NativeWaylandTransfer);
