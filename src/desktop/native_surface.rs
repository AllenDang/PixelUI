//! The window owns one presentation backend. Both report age in successful submissions.

use std::{num::NonZeroU32, sync::Arc};

use softbuffer::{Buffer, Context, Surface};
use winit::{event_loop::OwnedDisplayHandle, window::Window};

use super::{RectPx, SceneAppError};

#[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
mod iosurface;

type SoftSurface = Surface<OwnedDisplayHandle, Arc<Window>>;
type SoftBuffer<'a> = Buffer<'a, OwnedDisplayHandle, Arc<Window>>;

pub(super) enum NativeSurface {
    Softbuffer(SoftSurface),
    #[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
    IoSurface(iosurface::Presenter),
}

impl NativeSurface {
    pub(super) fn open(
        context: &Context<OwnedDisplayHandle>,
        window: Arc<Window>,
    ) -> Result<Self, SceneAppError> {
        #[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
        if std::env::var_os("PIXELUI_MACOS_PRESENTER").as_deref() == Some("iosurface".as_ref()) {
            return iosurface::Presenter::new(window)
                .map(Self::IoSurface)
                .map_err(surface_error);
        }
        Surface::new(context, window)
            .map(Self::Softbuffer)
            .map_err(surface_error)
    }

    pub(super) fn window(&self) -> &Arc<Window> {
        match self {
            Self::Softbuffer(surface) => surface.window(),
            #[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
            Self::IoSurface(surface) => surface.window(),
        }
    }

    #[cfg(all(feature = "perf-tools", target_os = "macos"))]
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Softbuffer(_) => "softbuffer",
            #[cfg(feature = "macos-iosurface-experiment")]
            Self::IoSurface(_) => "iosurface",
        }
    }

    pub(super) fn resize(
        &mut self,
        width: NonZeroU32,
        height: NonZeroU32,
    ) -> Result<(), SceneAppError> {
        match self {
            Self::Softbuffer(surface) => surface.resize(width, height).map_err(surface_error),
            #[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
            Self::IoSurface(surface) => {
                surface.resize(width.get(), height.get());
                Ok(())
            }
        }
    }

    /// `None` means hidden or temporarily out of writable buffers. The caller must leave damage pending.
    pub(super) fn acquire(&mut self) -> Result<Option<Acquired<'_>>, SceneAppError> {
        match self {
            Self::Softbuffer(surface) => surface
                .buffer_mut()
                .map(|buffer| Some(Acquired::Softbuffer(buffer)))
                .map_err(surface_error),
            #[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
            Self::IoSurface(surface) => surface
                .acquire()
                .map(|buffer| buffer.map(Acquired::IoSurface))
                .map_err(surface_error),
        }
    }

    /// True if the backend invalidated its contents because of the visibility change.
    pub(super) fn set_occluded(&mut self, occluded: bool) -> bool {
        match (self, occluded) {
            (Self::Softbuffer(_), _) => false,
            #[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
            (Self::IoSurface(surface), occluded) => surface.set_occluded(occluded),
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn next_retry(&mut self, now: std::time::Instant) -> Option<std::time::Instant> {
        match (self, now) {
            (Self::Softbuffer(_), _) => None,
            #[cfg(feature = "macos-iosurface-experiment")]
            (Self::IoSurface(surface), now) => surface.next_retry(now),
        }
    }

    #[cfg(target_os = "macos")]
    pub(super) fn release_spares(&mut self) {
        match self {
            Self::Softbuffer(_) => {}
            #[cfg(feature = "macos-iosurface-experiment")]
            Self::IoSurface(surface) => surface.release_spares(),
        }
    }
}

pub(super) enum Acquired<'a> {
    Softbuffer(SoftBuffer<'a>),
    #[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
    IoSurface(iosurface::Frame<'a>),
}

impl Acquired<'_> {
    pub(super) fn age(&self) -> u8 {
        match self {
            Self::Softbuffer(buffer) => buffer.age(),
            #[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
            Self::IoSurface(frame) => frame.age(),
        }
    }

    pub(super) fn stride(&self) -> usize {
        match self {
            Self::Softbuffer(buffer) => buffer.width().get() as usize,
            #[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
            Self::IoSurface(frame) => frame.stride(),
        }
    }

    pub(super) fn uses_bgra(&self) -> bool {
        match self {
            Self::Softbuffer(_) => false,
            #[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
            Self::IoSurface(_) => true,
        }
    }

    #[cfg(feature = "perf-tools")]
    pub(super) fn words(&self) -> &[u32] {
        match self {
            Self::Softbuffer(buffer) => buffer,
            #[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
            Self::IoSurface(frame) => frame.words(),
        }
    }

    pub(super) fn words_mut(&mut self) -> &mut [u32] {
        match self {
            Self::Softbuffer(buffer) => buffer,
            #[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
            Self::IoSurface(frame) => frame.words_mut(),
        }
    }

    pub(super) fn submit(self, area: Option<RectPx>, scale: f64) -> Result<(), SceneAppError> {
        match (self, scale) {
            (Self::Softbuffer(buffer), _) => {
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
            #[cfg(all(target_os = "macos", feature = "macos-iosurface-experiment"))]
            (Self::IoSurface(frame), scale) => frame.submit(scale).map_err(surface_error),
        }
    }
}

fn surface_error(error: impl std::error::Error + 'static) -> SceneAppError {
    SceneAppError::Surface(Box::new(error))
}
