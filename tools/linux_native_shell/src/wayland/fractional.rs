//! Optional native fractional-scale-v1 geometry for the actual Gallery surfaces.
use super::wire::{self, Object};
use super::*;
use std::{
    os::fd::OwnedFd,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};
use wayland_client::{
    backend::{
        Backend, ObjectData, ObjectId,
        protocol::{Argument, Message},
        smallvec::smallvec,
    },
    globals::GlobalList,
};
use wayland_protocols::wp::{
    fractional_scale::v1::client::{
        wp_fractional_scale_manager_v1 as scale_manager, wp_fractional_scale_v1 as scale,
    },
    viewporter::client::{wp_viewport as viewport, wp_viewporter as viewporter},
};

const DENOMINATOR: u32 = 120;

// These v1 objects have no events except preferred_scale. Reuse the display
// backend and generated wire descriptors, without a typed queue per object.
#[derive(Default)]
struct Preferred(AtomicU32);

impl ObjectData for Preferred {
    fn event(
        self: Arc<Self>,
        _: &Backend,
        msg: Message<ObjectId, OwnedFd>,
    ) -> Option<Arc<dyn ObjectData>> {
        if msg.opcode == scale::EVT_PREFERRED_SCALE_OPCODE
            && let [Argument::Uint(units)] = msg.args.as_slice()
            && (1..=4 * DENOMINATOR).contains(units)
        {
            self.0.store(*units, Ordering::Relaxed);
        }
        None
    }

    fn destroyed(&self, _: ObjectId) {}
}

pub(super) struct Managers {
    scale: Object,
    viewporter: Object,
}

impl Managers {
    pub(super) fn bind(connection: &Connection, globals: &GlobalList) -> Result<Option<Self>> {
        let scale = (
            scale_manager::WpFractionalScaleManagerV1::interface(),
            scale_manager::REQ_DESTROY_OPCODE,
        );
        let viewporter = (
            viewporter::WpViewporter::interface(),
            viewporter::REQ_DESTROY_OPCODE,
        );
        let (scale_id, viewport_id) = (
            wire::global_name(globals, scale),
            wire::global_name(globals, viewporter),
        );
        let (Some(scale_id), Some(viewport_id)) = (scale_id, viewport_id) else {
            return Ok(None);
        };
        Ok(Some(Self {
            scale: Object::bind(connection, globals, scale_id, scale)?,
            viewporter: Object::bind(connection, globals, viewport_id, viewporter)?,
        }))
    }

    pub(super) fn attach(&self, surface: &wl_surface::WlSurface) -> Result<SurfaceScale> {
        let preferred = Arc::new(Preferred::default());
        let proxy = self.scale.for_surface(
            surface,
            scale_manager::REQ_GET_FRACTIONAL_SCALE_OPCODE,
            (
                scale::WpFractionalScaleV1::interface(),
                scale::REQ_DESTROY_OPCODE,
            ),
            preferred.clone(),
        )?;
        let viewport = self.viewporter.for_surface(
            surface,
            viewporter::REQ_GET_VIEWPORT_OPCODE,
            (
                viewport::WpViewport::interface(),
                viewport::REQ_DESTROY_OPCODE,
            ),
            Arc::new(NoEvents),
        )?;
        Ok(SurfaceScale {
            viewport,
            _proxy: proxy,
            preferred,
            axes: None,
            destination: None,
        })
    }
}

pub(super) struct SurfaceScale {
    viewport: Object,
    _proxy: Object,
    preferred: Arc<Preferred>,
    pub(super) axes: Option<(f64, f64)>,
    destination: Option<(i32, i32)>,
}

impl SurfaceScale {
    pub(super) fn geometry(&mut self, logical: (i32, i32)) -> Result<Option<(ExtentPx, f64)>> {
        let units = self.preferred.0.load(Ordering::Relaxed);
        if units == 0 {
            return Ok(None);
        }
        let extent =
            physical_extent(logical, units).ok_or("fractional surface exceeds SHM bounds")?;
        // Use the actual rounded buffer dimensions for protocol coordinates.
        // Nominal scale is still used for fonts, strokes and layout snapping.
        self.axes = Some((
            f64::from(extent.width) / f64::from(logical.0),
            f64::from(extent.height) / f64::from(logical.1),
        ));
        Ok(Some((extent, f64::from(units) / f64::from(DENOMINATOR))))
    }

    pub(super) fn buffer_scale(&mut self, logical: (i32, i32), integer: i32) -> Result<i32> {
        // Match the snapshot used for this frame even if another reader queues a
        // new preferred scale between geometry and presentation.
        if self.axes.is_none() {
            return Ok(integer);
        }
        if self.destination != Some(logical) {
            self.viewport.send(
                viewport::REQ_SET_DESTINATION_OPCODE,
                smallvec![Argument::Int(logical.0), Argument::Int(logical.1)],
            )?;
            self.destination = Some(logical);
        }
        Ok(1)
    }
}

fn physical_extent(logical: (i32, i32), units: u32) -> Option<ExtentPx> {
    fn dimension(logical: i32, units: u32) -> Option<u32> {
        if logical <= 0 || !(1..=4 * DENOMINATOR).contains(&units) {
            return None;
        }
        let rounded = (u64::from(logical as u32) * u64::from(units) + u64::from(DENOMINATOR / 2))
            / u64::from(DENOMINATOR);
        (rounded <= 4096).then_some(rounded.max(1) as u32)
    }
    Some(ExtentPx {
        width: dimension(logical.0, units)?,
        height: dimension(logical.1, units)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_toplevel_half_points_and_bounds_large_buffers() {
        assert_eq!(
            physical_extent((319, 226), 150),
            Some(ExtentPx {
                width: 399,
                height: 283
            })
        );
        assert_eq!(
            physical_extent((1, 1), 60),
            Some(ExtentPx {
                width: 1,
                height: 1
            })
        );
        assert_eq!(physical_extent((i32::MAX, 1), 150), None);
        assert_eq!(physical_extent((1, -1), 150), None);
        assert_eq!(physical_extent((1, 1), 0), None);
    }
}
