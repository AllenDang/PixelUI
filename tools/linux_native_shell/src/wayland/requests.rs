//! Window protocol transactions for the shell's generated Wayland proxies.
use super::{State, wl_buffer, wl_compositor, wl_surface, xdg_surface, xdg_toplevel, xdg_wm_base};
use crate::Result;
use pixelui::scene::RectPx;
use std::sync::atomic::{AtomicBool, Ordering};
use wayland_client::{Proxy, QueueHandle};

pub(super) type WindowObjects = (
    wl_surface::WlSurface,
    xdg_surface::XdgSurface,
    xdg_toplevel::XdgToplevel,
);

pub(super) fn open(
    comp: &wl_compositor::WlCompositor,
    shell: &xdg_wm_base::XdgWmBase,
    title: &str,
    app_id: &str,
    queue: &QueueHandle<State>,
    owner: usize,
) -> Result<WindowObjects> {
    // The generated encoder expects protocol strings without interior NULs.
    if title.as_bytes().contains(&0) || app_id.as_bytes().contains(&0) {
        return Err("Wayland window title or app ID contains NUL".into());
    }
    let surface: wl_surface::WlSurface = comp.send_constructor(
        wl_compositor::Request::CreateSurface {},
        queue.make_data::<wl_surface::WlSurface, _>(owner),
    )?;
    let xdg: xdg_surface::XdgSurface = shell.send_constructor(
        xdg_wm_base::Request::GetXdgSurface {
            surface: surface.clone(),
        },
        queue.make_data::<xdg_surface::XdgSurface, _>(owner),
    )?;
    let window: xdg_toplevel::XdgToplevel = xdg.send_constructor(
        xdg_surface::Request::GetToplevel {},
        queue.make_data::<xdg_toplevel::XdgToplevel, _>(owner),
    )?;
    window.send_request(xdg_toplevel::Request::SetTitle {
        title: title.into(),
    })?;
    window.send_request(xdg_toplevel::Request::SetAppId {
        app_id: app_id.into(),
    })?;
    surface.send_request(wl_surface::Request::Commit {})?;
    Ok((surface, xdg, window))
}

pub(super) fn present(
    surface: &wl_surface::WlSurface,
    buffer: &wl_buffer::WlBuffer,
    busy: &AtomicBool,
    scale: i32,
    area: RectPx,
) -> Result<()> {
    surface.send_request(wl_surface::Request::SetBufferScale { scale })?;
    surface.send_request(wl_surface::Request::Attach {
        buffer: Some(buffer.clone()),
        x: 0,
        y: 0,
    })?;
    surface.send_request(wl_surface::Request::DamageBuffer {
        x: area.left,
        y: area.top,
        width: area.right - area.left,
        height: area.bottom - area.top,
    })?;

    // Mark ownership before commit. A locally rejected request did not
    // transfer the buffer; a successfully queued one needs a real release.
    busy.store(true, Ordering::Relaxed);
    if let Err(error) = surface.send_request(wl_surface::Request::Commit {}) {
        busy.store(false, Ordering::Relaxed);
        return Err(error.into());
    }
    Ok(())
}

pub(super) fn pong(shell: &xdg_wm_base::XdgWmBase, serial: u32) -> Result<()> {
    shell.send_request(xdg_wm_base::Request::Pong { serial })?;
    Ok(())
}

pub(super) fn acknowledge(xdg: &xdg_surface::XdgSurface, serial: u32) -> Result<()> {
    xdg.send_request(xdg_surface::Request::AckConfigure { serial })?;
    Ok(())
}

pub(super) fn destroy_roles(window: &xdg_toplevel::XdgToplevel, xdg: &xdg_surface::XdgSurface) {
    window.destroy();
    xdg.destroy();
}

pub(super) fn destroy_surface(surface: &wl_surface::WlSurface) {
    surface.destroy();
}

pub(super) fn destroy_shell(shell: &xdg_wm_base::XdgWmBase) {
    shell.destroy();
}

#[cfg(test)]
mod tests {
    use super::{destroy_surface, wl_compositor, wl_surface};
    use std::os::unix::net::UnixStream;
    use wayland_client::{
        Connection, Dispatch, Proxy, QueueHandle, backend::ObjectId, delegate_noop,
        protocol::wl_registry,
    };

    struct Probe;

    delegate_noop!(Probe: ignore wl_registry::WlRegistry);
    delegate_noop!(Probe: ignore wl_compositor::WlCompositor);

    impl Dispatch<wl_surface::WlSurface, usize> for Probe {
        fn event(
            _: &mut Self,
            _: &wl_surface::WlSurface,
            _: wl_surface::Event,
            _: &usize,
            _: &Connection,
            _: &QueueHandle<Self>,
        ) {
        }
    }

    #[test]
    fn rejects_nul_in_window_metadata_before_encoding_it() {
        let (client, _peer) = UnixStream::pair().unwrap();
        let conn = Connection::from_socket(client).unwrap();
        let queue = conn.new_event_queue::<super::State>();
        let handle = queue.handle();
        let registry = conn
            .display()
            .get_registry(&conn.new_event_queue::<Probe>().handle(), ());
        let comp = registry.bind(1, 4, &handle, ());
        let shell = registry.bind(2, 1, &handle, ());
        for (title, app_id) in [("bad\0title", "app"), ("title", "bad\0app")] {
            assert!(matches!(
                super::open(&comp, &shell, title, app_id, &handle, 1),
                Err(error) if error.to_string().contains("NUL")
            ));
        }
        assert!(super::open(&comp, &shell, "前橋", "org.pixelui.probe", &handle, 1).is_ok());
    }

    #[test]
    fn proxy_resolution_preserves_type_version_and_queue_data() {
        let (client, _peer) = UnixStream::pair().unwrap();
        let conn = Connection::from_socket(client).unwrap();
        let queue = conn.new_event_queue::<Probe>();
        let handle = queue.handle();
        // Exercise local proxy bookkeeping only. Keep the peer socket open;
        // no registry response or other compositor behavior is simulated.
        let registry = conn.display().get_registry(&handle, ());
        let comp: wl_compositor::WlCompositor = registry.bind(1, 4, &handle, ());
        let surface = comp.create_surface(&handle, 1729);
        assert!(wl_surface::WlSurface::from_id(&conn, registry.id()).is_err());
        let live = wl_surface::WlSurface::from_id(&conn, surface.id()).unwrap();
        assert_eq!(live.version(), 4);
        assert_eq!(live.data::<usize>(), Some(&1729));

        let null = wl_surface::WlSurface::from_id(&conn, ObjectId::null()).unwrap();
        assert!(null.id().is_null());
        assert_eq!(null.version(), 0);
        assert!(null.object_data().is_none());

        let id = surface.id();
        destroy_surface(&surface);
        let retired = wl_surface::WlSurface::from_id(&conn, id.clone()).unwrap();
        assert_eq!(retired.id(), id);
        assert_eq!(retired.version(), 0);
        assert!(retired.object_data().is_none());
    }
}
