//! Private CPU text boundary. The widgets keep UTF-8 projection and interaction state.

#[path = "text_backend/cosmic.rs"]
mod engine;

#[cfg(feature = "text-widgets")]
pub(super) use engine::EditorText;
pub(super) use engine::{FontEngine, pixel_dot};

#[cfg(feature = "text-widgets")]
use crate::{
    scene::{PointPx, RectPx, Rgba},
    text::ByteRange,
};

#[cfg(feature = "text-widgets")]
pub(super) struct EditorInk {
    pub(super) origin: PointPx,
    pub(super) viewport: RectPx,
    pub(super) clip: RectPx,
    pub(super) font_size: f32,
    pub(super) text: Rgba,
    pub(super) selection: Option<(ByteRange, Rgba)>,
    pub(super) mark: (ByteRange, Rgba),
}
