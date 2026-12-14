//! The focusable handle for a retained `LayoutNode::Split`.

use super::{Theme, Widget, WidgetError, WidgetMessage, Widgets, pixel};
use crate::{
    input::{Input, Key, Phase, PointerButton},
    layout::{SplitPosition, StripAxis},
    raster::Canvas,
    scene::{NodeId, PointPx, RectPx, Scene},
};

pub struct Splitter {
    pub(super) container: NodeId,
    pub(super) axis: StripAxis,
    position: SplitPosition,
    grab_px: Option<i64>,
}

impl Splitter {
    /// Bind a focusable and hit-testable child of the container. The container's
    /// arranged bounds must match the `Split` region and the position is shared.
    pub fn new(container: NodeId, axis: StripAxis, position: SplitPosition) -> Self {
        Self {
            container,
            axis,
            position,
            grab_px: None,
        }
    }

    pub fn basis_points(&self) -> u16 {
        self.position.basis_points()
    }

    pub(super) fn change(
        &mut self,
        node: NodeId,
        basis_points: u16,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let changed = self
            .position
            .set_basis_points(basis_points)
            .map_err(|_| WidgetError::InvalidSplitShare)?;
        Ok(changed.then_some(WidgetMessage::SplitChanged {
            node,
            leading_basis_points: basis_points,
        }))
    }

    pub(super) fn input(
        &mut self,
        node: NodeId,
        bounds: RectPx,
        container: RectPx,
        input: Input,
        pointer: Option<PointPx>,
        captured: bool,
    ) -> Option<WidgetMessage> {
        let (origin, extent, divider) = match self.axis {
            StripAxis::Horizontal => (
                container.left,
                container.right.abs_diff(container.left),
                bounds.right.abs_diff(bounds.left),
            ),
            StripAxis::Vertical => (
                container.top,
                container.bottom.abs_diff(container.top),
                bounds.bottom.abs_diff(bounds.top),
            ),
        };
        let start = if self.axis == StripAxis::Horizontal {
            bounds.left
        } else {
            bounds.top
        };
        let coordinate = |p: PointPx| {
            i64::from(if self.axis == StripAxis::Horizontal {
                p.x
            } else {
                p.y
            })
        };
        let available = i64::from(extent.saturating_sub(divider));
        if available == 0 {
            self.grab_px = None;
            return None;
        }
        let current = i64::from(start) - i64::from(origin);
        let round = |offset: i64| {
            ((offset.clamp(0, available) * 10_000 + available / 2) / available) as u16
        };
        let basis_points = match input {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } if captured => {
                self.grab_px = pointer
                    .filter(|&p| bounds.contains(p))
                    .map(|p| coordinate(p) - i64::from(start));
                return None;
            }
            Input::PointerMoved { .. } if captured => {
                round(coordinate(pointer?) - self.grab_px? - i64::from(origin))
            }
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            } => {
                self.grab_px = None;
                return None;
            }
            Input::Key {
                key,
                phase: Phase::Pressed,
            } => {
                let direction = match (self.axis, key) {
                    (StripAxis::Horizontal, Key::Left) | (StripAxis::Vertical, Key::Up) => -500,
                    (StripAxis::Horizontal, Key::Right) | (StripAxis::Vertical, Key::Down) => 500,
                    _ => return None,
                };
                (i32::from(round(current)) + direction).clamp(0, 10_000) as u16
            }
            _ => return None,
        };
        self.change(node, basis_points).ok().flatten()
    }

    pub(super) fn paint(
        &self,
        canvas: &mut Canvas<'_>,
        bounds: RectPx,
        clip: RectPx,
        scale: f64,
        theme: Theme,
    ) {
        let grid = pixel::unit(scale);
        pixel::plate(canvas, bounds, clip, theme.pressed, grid, true);
        let mid = |a, b| pixel::edge((i64::from(a) + i64::from(b) - i64::from(grid)) / 2);
        let x = mid(bounds.left, bounds.right);
        let y = mid(bounds.top, bounds.bottom);
        let Some(clip) = clip.intersect(bounds) else {
            return;
        };
        for shift in [-3 * grid, 0, 3 * grid] {
            let left = if self.axis == StripAxis::Vertical {
                x.saturating_add(shift)
            } else {
                x
            };
            let top = if self.axis == StripAxis::Horizontal {
                y.saturating_add(shift)
            } else {
                y
            };
            let dot = RectPx {
                left,
                top,
                right: left.saturating_add(grid),
                bottom: top.saturating_add(grid),
            };
            pixel::fill(canvas, dot, clip, theme.muted_text);
        }
    }
}

impl Widgets {
    /// Sets the desired leading share and invalidates the bound splitter so the
    /// native runner schedules a new layout. Same value is a no-op.
    pub fn set_split_share(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        basis_points: u16,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        if scene.widget_bounds(node).is_none() {
            return Err(WidgetError::UnknownNode { node });
        }
        let Some(Widget::Splitter(split)) = self.by_node.get_mut(&node) else {
            return Err(WidgetError::InvalidSplitter { node });
        };
        let changed = split.change(node, basis_points)?;
        if changed.is_some() {
            scene.invalidate_content(node);
        }
        Ok(changed)
    }
}
