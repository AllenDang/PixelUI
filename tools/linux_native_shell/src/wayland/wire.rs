//! Small v1 objects whose callbacks only store a result, not run UI actions.
//!
//! Use the generated descriptors and the existing display backend. None of these
//! objects is registered on the shell's typed event queue, so waiting for one
//! result leaves pointer, key, and toplevel events pending for the main loop.
use super::NoEvents;
use crate::Result;
use std::{ffi::CString, os::fd::RawFd, sync::Arc};
use wayland_client::backend::{
    Backend, InvalidId, ObjectData, ObjectId,
    protocol::{Argument, Interface, Message},
    smallvec::SmallVec,
};
use wayland_client::{
    Connection, Proxy,
    backend::smallvec::smallvec,
    globals::GlobalList,
    protocol::{wl_registry, wl_surface::WlSurface},
};

pub(super) type Spec = (&'static Interface, u16);
pub(super) type Args = SmallVec<[Argument<ObjectId, RawFd>; 4]>;

pub(super) fn send(
    backend: &Backend,
    sender_id: ObjectId,
    opcode: u16,
    args: Args,
) -> std::result::Result<(), InvalidId> {
    backend.send_request(
        Message {
            sender_id,
            opcode,
            args,
        },
        None,
        None,
    )?;
    Ok(())
}

pub(super) struct Object {
    backend: Backend,
    id: ObjectId,
    destroy: u16,
}

#[cfg(any(
    feature = "gallery-gio-chooser-probe",
    feature = "gallery-fractional-probe"
))]
pub(super) fn global_name(globals: &GlobalList, (interface, _): Spec) -> Option<u32> {
    globals.contents().with_list(|list| {
        list.iter()
            .find(|global| global.interface == interface.name && global.version >= 1)
            .map(|global| global.name)
    })
}

impl Object {
    #[cfg(any(
        feature = "gallery-gio-chooser-probe",
        feature = "gallery-fractional-probe"
    ))]
    pub(super) fn bind(
        connection: &Connection,
        globals: &GlobalList,
        name: u32,
        spec: Spec,
    ) -> Result<Self> {
        let args = smallvec![
            Argument::Uint(name),
            Argument::Str(Some(Box::new(CString::new(spec.0.name)?))),
            Argument::Uint(1),
            Argument::NewId(ObjectId::null()),
        ];
        Self::create(
            &connection.backend(),
            globals.registry().id(),
            wl_registry::REQ_BIND_OPCODE,
            args,
            spec,
            Arc::new(NoEvents),
        )
    }

    #[cfg(any(
        feature = "gallery-gio-chooser-probe",
        feature = "gallery-fractional-probe"
    ))]
    pub(super) fn for_surface(
        &self,
        surface: &WlSurface,
        opcode: u16,
        spec: Spec,
        data: Arc<dyn ObjectData>,
    ) -> Result<Self> {
        let args = smallvec![
            Argument::NewId(ObjectId::null()),
            Argument::Object(surface.id())
        ];
        Self::create(&self.backend, self.id.clone(), opcode, args, spec, data)
    }

    pub(super) fn create(
        backend: &Backend,
        sender_id: ObjectId,
        opcode: u16,
        args: Args,
        (interface, destroy): Spec,
        data: Arc<dyn ObjectData>,
    ) -> Result<Self> {
        let id = backend.send_request(
            Message {
                sender_id,
                opcode,
                args,
            },
            Some(data),
            Some((interface, 1)),
        )?;
        Ok(Self {
            backend: backend.clone(),
            id,
            destroy,
        })
    }

    pub(super) fn id(&self) -> ObjectId {
        self.id.clone()
    }

    pub(super) fn send(&self, opcode: u16, args: Args) -> Result<()> {
        send(&self.backend, self.id(), opcode, args)?;
        Ok(())
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        let _ = self.send(self.destroy, SmallVec::new());
    }
}
