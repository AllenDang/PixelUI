//! Hold the export from the actual Wayland surface until chooser completion.
use super::wire::{self, Object};
use super::*;
use pixelui::desktop::{FileChoice, FileDialog};
use std::{
    ffi::CString,
    os::fd::{AsRawFd, OwnedFd},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use wayland_client::{
    backend::{
        Backend, ObjectData, ObjectId, WaylandError,
        protocol::{Argument, Message},
    },
    globals::GlobalList,
};
use wayland_protocols::xdg::foreign::zv2::client::{zxdg_exported_v2, zxdg_exporter_v2};

#[derive(Default)]
struct Token(Mutex<Option<CString>>);

impl ObjectData for Token {
    fn event(
        self: Arc<Self>,
        _: &Backend,
        msg: Message<ObjectId, OwnedFd>,
    ) -> Option<Arc<dyn ObjectData>> {
        if msg.opcode == zxdg_exported_v2::EVT_HANDLE_OPCODE
            && let [Argument::Str(Some(handle))] = msg.args.as_slice()
            && let Ok(handle) = handle.to_str()
            && !handle.is_empty()
        {
            *self.0.lock().unwrap() = CString::new(format!("wayland:{handle}")).ok();
        }
        None
    }

    fn destroyed(&self, _: ObjectId) {}
}

fn export(
    connection: &Connection,
    globals: &GlobalList,
    surface: &wl_surface::WlSurface,
) -> Option<(Object, CString)> {
    let spec = (
        zxdg_exporter_v2::ZxdgExporterV2::interface(),
        zxdg_exporter_v2::REQ_DESTROY_OPCODE,
    );
    let exporter =
        Object::bind(connection, globals, wire::global_name(globals, spec)?, spec).ok()?;
    let token = Arc::new(Token::default());
    let exported = exporter
        .for_surface(
            surface,
            zxdg_exporter_v2::REQ_EXPORT_TOPLEVEL_OPCODE,
            (
                zxdg_exported_v2::ZxdgExportedV2::interface(),
                zxdg_exported_v2::REQ_DESTROY_OPCODE,
            ),
            token.clone(),
        )
        .ok()?;
    drop(exporter);
    // Queue shell events during this bounded wait, but do not dispatch them
    // against UI state until the existing modal callback has finished.
    let backend = connection.backend();
    let deadline = Instant::now() + Duration::from_secs(1);
    loop {
        backend.dispatch_inner_queue().ok()?;
        if let Some(token) = token.0.lock().unwrap().take() {
            return Some((exported, token));
        }
        if Instant::now() >= deadline {
            return None;
        }
        connection.flush().ok()?;
        if let Some(read) = connection.prepare_read() {
            if !crate::deadline::wait(read.connection_fd().as_raw_fd(), deadline).ok()? {
                return None;
            }
            match read.read() {
                Err(WaylandError::Io(error)) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                result => {
                    result.ok()?;
                }
            }
        }
    }
}

pub(super) fn choose(
    connection: &Connection,
    globals: &GlobalList,
    surface: &wl_surface::WlSurface,
    request: FileDialog,
) -> FileChoice {
    let parent = export(connection, globals, surface);
    crate::portal_chooser::choose(request, parent.as_ref().map_or(c"", |(_, token)| token))
}
