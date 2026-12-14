//! Private CPU text boundary. The widgets keep UTF-8 projection and interaction state.

#[cfg(not(all(
    not(feature = "pixel-font-zh-hans"),
    any(
        all(target_os = "macos", feature = "macos-native-text-experiment"),
        all(
            target_os = "linux",
            target_env = "gnu",
            feature = "linux-native-text-experiment"
        )
    )
)))]
#[path = "text_backend/cosmic.rs"]
mod engine;

#[cfg(all(
    not(feature = "pixel-font-zh-hans"),
    any(
        all(target_os = "macos", feature = "macos-native-text-experiment"),
        all(
            target_os = "linux",
            target_env = "gnu",
            feature = "linux-native-text-experiment"
        )
    )
))]
#[path = "text_backend/native.rs"]
mod engine;

#[cfg(feature = "text-widgets")]
pub(super) use engine::EditorText;
pub(super) use engine::FontEngine;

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
