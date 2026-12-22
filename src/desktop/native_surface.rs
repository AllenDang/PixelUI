//! The window owns a softbuffer surface for CPU presentation.

use std::{num::NonZeroU32, sync::Arc};

use softbuffer::{Buffer, Context, Surface};
use winit::{event_loop::OwnedDisplayHandle, window::Window};

use super::{RectPx, SceneAppError};

type SoftBuffer<'a> = Buffer<'a, OwnedDisplayHandle, Arc<Window>>;

pub(super) struct NativeSurface(Surface<OwnedDisplayHandle, Arc<Window>>);

impl NativeSurface {
    pub(super) fn open(
        context: &Context<OwnedDisplayHandle>,
        window: Arc<Window>,
    ) -> Result<Self, SceneAppError> {
        Surface::new(context, window)
            .map(Self)
            .map_err(surface_error)
    }

    pub(super) fn window(&self) -> &Arc<Window> {
        self.0.window()
    }

    #[cfg(all(feature = "perf-tools", target_os = "macos"))]
    pub(super) fn name(&self) -> &'static str {
        "softbuffer"
    }

    pub(super) fn resize(
        &mut self,
        width: NonZeroU32,
        height: NonZeroU32,
    ) -> Result<(), SceneAppError> {
        self.0.resize(width, height).map_err(surface_error)
    }

    pub(super) fn acquire(&mut self) -> Result<SoftBuffer<'_>, SceneAppError> {
        self.0.buffer_mut().map_err(surface_error)
    }
}

pub(super) fn submit(buffer: SoftBuffer<'_>, area: Option<RectPx>) -> Result<(), SceneAppError> {
    let result = if let Some(area) = area {
        buffer.present_with_damage(&[softbuffer::Rect {
            x: area.left as u32,
            y: area.top as u32,
            width: NonZeroU32::new(area.right.abs_diff(area.left)).unwrap(),
            height: NonZeroU32::new(area.bottom.abs_diff(area.top)).unwrap(),
        }])
    } else {
        buffer.present()
    };
    result.map_err(surface_error)
}

fn surface_error(error: impl std::error::Error + 'static) -> SceneAppError {
    SceneAppError::Surface(Box::new(error))
}
