//! Physical two-axis scrolling and shared geometry for virtual rows and scrollbars.

use std::{num::NonZeroU32, ops::Range};

use crate::{raster::ExtentPx, scene::RectPx};

mod chrome;
pub(super) use chrome::{ScrollGrab, ScrollTracks};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollAxis {
    Horizontal,
    Vertical,
}

/// A virtual content extent can exceed a native surface and the scene's signed bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollSizePx {
    pub viewport: ExtentPx,
    pub content_width: u64,
    pub content_height: u64,
}

impl ScrollSizePx {
    fn axis(self, axis: ScrollAxis) -> (u64, u32) {
        match axis {
            ScrollAxis::Horizontal => (self.content_width, self.viewport.width),
            ScrollAxis::Vertical => (self.content_height, self.viewport.height),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollOffsetPx {
    pub x: u64,
    pub y: u64,
}

impl ScrollOffsetPx {
    pub(super) fn place_child(self, viewport: RectPx, child: RectPx) -> RectPx {
        let shift = |edge, start, offset| {
            let origin = i64::from(edge) + i64::from(start);
            super::pixel::edge(origin.saturating_sub(i64::try_from(offset).unwrap_or(i64::MAX)))
        };
        RectPx {
            left: shift(child.left, viewport.left, self.x),
            right: shift(child.right, viewport.left, self.x),
            top: shift(child.top, viewport.top, self.y),
            bottom: shift(child.bottom, viewport.top, self.y),
        }
    }
}

/// An axis-local, half-open thumb span within the caller's physical track length.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollThumbPx {
    pub start: u32,
    pub length: u32,
}

#[derive(Default)]
pub struct ScrollPort {
    x: ScrollView,
    y: ScrollView,
}

impl ScrollPort {
    pub fn offset(&self, size: ScrollSizePx) -> ScrollOffsetPx {
        ScrollOffsetPx {
            x: self.x.offset(size.content_width, size.viewport.width),
            y: self.y.offset(size.content_height, size.viewport.height),
        }
    }
    pub(super) fn set_offset(&mut self, size: ScrollSizePx, offset: ScrollOffsetPx) -> bool {
        self.x
            .set_offset(offset.x, size.content_width, size.viewport.width)
            | self
                .y
                .set_offset(offset.y, size.content_height, size.viewport.height)
    }

    /// Positive deltas move the viewport right/down. Both axes are always clamped.
    pub fn scroll(&mut self, size: ScrollSizePx, delta_x: i64, delta_y: i64) -> bool {
        self.x
            .scroll(delta_x, size.content_width, size.viewport.width)
            | self
                .y
                .scroll(delta_y, size.content_height, size.viewport.height)
    }

    pub(super) fn consume_wheel(&mut self, size: ScrollSizePx, (x, y): (i32, i32)) -> (i32, i32) {
        (
            self.x
                .consume_wheel(x, size.content_width, size.viewport.width),
            self.y
                .consume_wheel(y, size.content_height, size.viewport.height),
        )
    }

    /// Select whole or partial fixed-size tracks intersecting the viewport. Range
    /// endpoints are indices into the full content, not into a realized child list.
    pub fn visible_tracks(
        &self,
        axis: ScrollAxis,
        size: ScrollSizePx,
        track_px: NonZeroU32,
    ) -> Range<u64> {
        let (content, viewport) = size.axis(axis);
        let track = u64::from(track_px.get());
        let start = self.axis(axis).offset(content, viewport);
        let first = start / track;
        if viewport == 0 {
            return first..first;
        }
        let end = start.saturating_add(u64::from(viewport)).min(content);
        first..end.div_ceil(track)
    }

    pub fn reveal(&mut self, axis: ScrollAxis, size: ScrollSizePx, span: Range<u64>) -> bool {
        let (content, viewport) = size.axis(axis);
        let start = span.start.min(content);
        let end = span.end.min(content);
        if start >= end || viewport == 0 {
            return false;
        }
        let scroll = self.axis_mut(axis);
        let old = scroll.offset(content, viewport);
        scroll.reveal(start, end, content, viewport);
        scroll.offset(content, viewport) != old
    }

    /// Translate a content-local rectangle for a child parented to the clipping viewport.
    pub fn place_child(&self, viewport: RectPx, size: ScrollSizePx, child: RectPx) -> RectPx {
        let size = ScrollSizePx {
            viewport: ExtentPx {
                width: viewport.right.abs_diff(viewport.left),
                height: viewport.bottom.abs_diff(viewport.top),
            },
            ..size
        };
        self.offset(size).place_child(viewport, child)
    }

    pub fn thumb(
        &self,
        axis: ScrollAxis,
        size: ScrollSizePx,
        track_px: u32,
        minimum_px: u32,
    ) -> Option<ScrollThumbPx> {
        let (content, viewport) = size.axis(axis);
        if track_px == 0 || viewport == 0 || content <= u64::from(viewport) {
            return None;
        }
        let extent = content - u64::from(viewport);
        let length = (u64::from(viewport) * u64::from(track_px)).div_ceil(content) as u32;
        let length = length.max(minimum_px).min(track_px);
        let travel = track_px - length;
        let offset = self.axis(axis).offset(content, viewport);
        let start = rounded_ratio(offset, u64::from(travel), extent) as u32;
        Some(ScrollThumbPx { start, length })
    }

    /// Set the viewport offset from the desired START of the thumb on its track.
    /// A gesture can subtract its pointer-to-thumb grab offset before calling this.
    pub fn drag_thumb(
        &mut self,
        axis: ScrollAxis,
        size: ScrollSizePx,
        track_px: u32,
        minimum_px: u32,
        start_px: i64,
    ) -> bool {
        let Some(thumb) = self.thumb(axis, size, track_px, minimum_px) else {
            return false;
        };
        let travel = track_px - thumb.length;
        if travel == 0 {
            return false;
        }
        let (content, viewport) = size.axis(axis);
        let start = start_px.clamp(0, i64::from(travel)) as u64;
        let position = rounded_ratio(start, content - u64::from(viewport), u64::from(travel));
        self.axis_mut(axis).set_offset(position, content, viewport)
    }

    #[cfg(feature = "accessibility")]
    pub(super) fn ax_vertical(&self, node: &mut accesskit::Node, size: ScrollSizePx) {
        let (content, viewport) = size.axis(ScrollAxis::Vertical);
        self.y
            .ax_axis(node, ScrollAxis::Vertical, content, viewport);
    }

    #[cfg(feature = "accessibility")]
    pub(super) fn ax_both(&self, node: &mut accesskit::Node, size: ScrollSizePx) {
        self.ax_vertical(node, size);
        let (content, viewport) = size.axis(ScrollAxis::Horizontal);
        self.x
            .ax_axis(node, ScrollAxis::Horizontal, content, viewport);
    }

    #[cfg(feature = "accessibility")]
    pub(super) fn ax_scroll_vertical(
        &mut self,
        size: ScrollSizePx,
        row: u32,
        action: accesskit::Action,
        page: bool,
    ) -> bool {
        let step = i64::from(if page { size.viewport.height } else { row });
        let delta = match action {
            accesskit::Action::ScrollUp => -step,
            accesskit::Action::ScrollDown => step,
            _ => return false,
        };
        self.scroll(size, 0, delta)
    }

    fn axis(&self, axis: ScrollAxis) -> &ScrollView {
        match axis {
            ScrollAxis::Horizontal => &self.x,
            ScrollAxis::Vertical => &self.y,
        }
    }

    fn axis_mut(&mut self, axis: ScrollAxis) -> &mut ScrollView {
        match axis {
            ScrollAxis::Horizontal => &mut self.x,
            ScrollAxis::Vertical => &mut self.y,
        }
    }
}

#[cfg(feature = "accessibility")]
impl ScrollView {
    pub(super) fn ax_axis(
        &self,
        node: &mut accesskit::Node,
        axis: ScrollAxis,
        content: u64,
        viewport: u32,
    ) {
        use accesskit::Action;
        let offset = self.offset(content, viewport);
        let max = content.saturating_sub(u64::from(viewport));
        let (back, forward) = match axis {
            ScrollAxis::Horizontal => {
                node.set_scroll_x_min(0.);
                node.set_scroll_x_max(max as f64);
                node.set_scroll_x(offset as f64);
                (Action::ScrollLeft, Action::ScrollRight)
            }
            ScrollAxis::Vertical => {
                node.set_scroll_y_min(0.);
                node.set_scroll_y_max(max as f64);
                node.set_scroll_y(offset as f64);
                (Action::ScrollUp, Action::ScrollDown)
            }
        };
        if offset > 0 {
            node.add_action(back);
        }
        if offset < max {
            node.add_action(forward);
        }
    }
}

/// Return the half-open viewport track range for an already intersected clip.
/// The origin is the unclipped content viewport; using it keeps row identity
/// and geometry unchanged when partial damage or a parent narrows the clip.
pub(super) fn clipped_tracks(
    origin: i32,
    visible: Range<i32>,
    offset: u64,
    pitch: u32,
) -> Range<u64> {
    if visible.is_empty() {
        return 0..0;
    }
    debug_assert!(visible.start >= origin && pitch > 0);
    let pitch = u64::from(pitch);
    let start = offset.saturating_add(u64::from(visible.start.abs_diff(origin)));
    let end = offset.saturating_add(u64::from(visible.end.abs_diff(origin)));
    start / pitch..end.div_ceil(pitch)
}

pub(super) fn virtual_row_rect(bounds: RectPx, index: u64, height: u32, offset: u64) -> RectPx {
    virtual_band_rect(bounds, index, height, height, offset)
}

pub(super) fn virtual_band_rect(
    bounds: RectPx,
    index: u64,
    pitch: u32,
    height: u32,
    offset: u64,
) -> RectPx {
    let y = i128::from(bounds.top) + i128::from(index) * i128::from(pitch) - i128::from(offset);
    let edge = |y: i128| y.clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32;
    RectPx {
        top: edge(y),
        bottom: edge(y + i128::from(height)),
        ..bounds
    }
}

fn rounded_ratio(a: u64, b: u64, denominator: u64) -> u64 {
    ((u128::from(a) * u128::from(b) + u128::from(denominator / 2)) / u128::from(denominator)) as u64
}

#[cfg(test)]
mod tests;

/// An independently usable vertical scroll model. Coordinates are physical pixels.
#[derive(Default)]
pub struct ScrollView {
    offset: u64,
}

impl ScrollView {
    pub fn offset(&self, content: u64, viewport: u32) -> u64 {
        self.offset.min(content.saturating_sub(u64::from(viewport)))
    }

    pub fn scroll(&mut self, delta_px: i64, content: u64, viewport: u32) -> bool {
        let old = self.offset(content, viewport);
        self.offset = old
            .saturating_add_signed(delta_px)
            .min(content.saturating_sub(u64::from(viewport)));
        self.offset != old
    }

    pub(super) fn consume_wheel(&mut self, delta: i32, content: u64, viewport: u32) -> i32 {
        let old = self.offset(content, viewport);
        self.scroll(i64::from(delta), content, viewport);
        // Clamping only reduces movement, so the remainder fits the original i32 delta.
        (i128::from(delta) + i128::from(old) - i128::from(self.offset)) as i32
    }

    /// Place a content-local child in window coordinates. Parent it to the viewport
    /// node to share scene clipping and hit testing. Units are physical pixels.
    pub fn place_child(&self, viewport: RectPx, content_height: u64, child: RectPx) -> RectPx {
        super::ScrollOffsetPx {
            x: 0,
            y: self.offset(content_height, viewport.bottom.abs_diff(viewport.top)),
        }
        .place_child(viewport, child)
    }

    pub(super) fn reveal(&mut self, start: u64, end: u64, content: u64, viewport: u32) {
        let old = self.offset(content, viewport);
        let viewport_end = old + u64::from(viewport);
        let next = if start < old || end - start > u64::from(viewport) {
            start
        } else if end > viewport_end {
            end - u64::from(viewport)
        } else {
            old
        };
        self.offset = next.min(content.saturating_sub(u64::from(viewport)));
    }

    pub(super) fn set_offset(&mut self, offset: u64, content: u64, viewport: u32) -> bool {
        let old = self.offset(content, viewport);
        self.offset = offset.min(content.saturating_sub(u64::from(viewport)));
        self.offset != old
    }
}
