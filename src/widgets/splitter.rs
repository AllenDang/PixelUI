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
    pub(super) position: SplitPosition,
    pub(super) divider: Option<NodeId>,
    pub(super) metrics: Option<crate::layout::SplitMetrics>,
    grab_px: Option<(i64, u64)>,
}

impl Splitter {
    /// Bind a focusable and hit-testable child of the container. The container's
    /// arranged bounds must match the `Split` region and the position is shared.
    /// Arrow keys step from the arranged geometry; relative accessibility
    /// actions use the requested share. The caller applies pane constraints.
    pub fn new(container: NodeId, axis: StripAxis, position: SplitPosition) -> Self {
        Self {
            container,
            axis,
            position,
            divider: None,
            metrics: None,
            grab_px: None,
        }
    }

    /// Use the axis and shared position of a direct divider leaf in a measured
    /// split. Bind the result to `divider`, a direct child of `container`.
    /// Dragging snaps to a reachable divider edge in the measured split, even
    /// when the scene container extends beyond it. Relative actions advance
    /// by 500 basis points or to the next reachable edge if rounding would
    /// stall. They do nothing when the divider is already at that limit.
    pub fn for_layout(
        container: NodeId,
        divider: NodeId,
        layout: &crate::layout::MeasuredLayout,
    ) -> Result<Self, WidgetError> {
        let (_, axis, watch) = layout
            .split_dividers()
            .find(|(node, _, _)| *node == divider)
            .ok_or(WidgetError::InvalidSplitter { node: divider })?;
        Ok(Self {
            divider: Some(divider),
            metrics: Some(watch.metrics.get_or_init(Default::default).clone()),
            ..Self::new(container, axis, watch.position().clone())
        })
    }

    /// The requested ratio, before measured layout applies its constraints.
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

    fn edges(&self, rect: RectPx) -> (i64, i64) {
        let (start, end) = match self.axis {
            StripAxis::Horizontal => (rect.left, rect.right),
            StripAxis::Vertical => (rect.top, rect.bottom),
        };
        (i64::from(start), i64::from(end))
    }

    pub(super) fn relative_share(&self, delta: i32) -> Option<u16> {
        let requested = self.basis_points();
        if let Some(metrics) = &self.metrics {
            return metrics.read()?.step(requested, delta);
        }
        let share = (i32::from(requested) + delta).clamp(0, 10_000) as u16;
        (share != requested).then_some(share)
    }

    #[cfg(feature = "accessibility")]
    pub(super) fn ax_state(&self, node: &mut accesskit::Node) {
        use accesskit::Action;
        let requested = self.basis_points();
        let (value, min, max, increase, decrease) = if let Some(metrics) = &self.metrics {
            let Some(geometry) = metrics.read() else {
                return;
            };
            let Some((min, max)) = geometry.accessible_range() else {
                return;
            };
            let arranged = geometry.arranged_share;
            (
                geometry.accessible_share(arranged),
                min,
                max,
                geometry.step(arranged, 500).is_some(),
                geometry.step(arranged, -500).is_some(),
            )
        } else {
            node.set_numeric_value_step(500.);
            (requested, 0, 10_000, requested < 10_000, requested > 0)
        };
        node.set_numeric_value(f64::from(value));
        node.set_min_numeric_value(f64::from(min));
        node.set_max_numeric_value(f64::from(max));
        // An absolute request can repair an empty queued grip even at a
        // measured limit where no relative step is available.
        node.add_action(Action::SetValue);
        if increase {
            node.add_action(Action::Increment);
        }
        if decrease {
            node.add_action(Action::Decrement);
        }
    }

    #[cfg(feature = "accessibility")]
    pub(super) fn ax_set_share(&self, desired: u16) -> Option<u16> {
        if let Some(metrics) = &self.metrics {
            metrics
                .read()?
                .set_visible_share(self.basis_points(), desired)
        } else {
            Some(desired)
        }
    }

    fn raw_span(&self, bounds: RectPx, container: RectPx) -> (i64, i64) {
        let (start, end) = self.edges(bounds);
        let (origin, limit) = self.edges(container);
        (origin, limit - origin - (end - start))
    }

    fn drag_share(&self, bounds: RectPx, container: RectPx, desired: i64) -> Option<u16> {
        let (start, _) = self.edges(bounds);
        if let Some(metrics) = &self.metrics {
            return metrics.read()?.drag(start, desired, self.basis_points());
        }
        let (origin, available) = self.raw_span(bounds, container);
        (available > 0 && desired != start).then(|| share_at(desired - origin, available))
    }

    pub(super) fn input(
        &mut self,
        node: NodeId,
        bounds: RectPx,
        container: RectPx,
        input: Input,
        pointer: Option<PointPx>,
        captured: Option<u64>,
    ) -> Option<WidgetMessage> {
        let (start, _) = self.edges(bounds);
        let coordinate = |p: PointPx| {
            i64::from(if self.axis == StripAxis::Horizontal {
                p.x
            } else {
                p.y
            })
        };
        let basis_points = match input {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } => {
                self.grab_px = pointer
                    .filter(|&p| bounds.contains(p))
                    .zip(captured)
                    .map(|(p, version)| (coordinate(p) - start, version));
                return None;
            }
            Input::PointerMoved { .. } => {
                let (offset, version) = self.grab_px?;
                if captured != Some(version) {
                    self.grab_px = None;
                    return None;
                }
                self.drag_share(bounds, container, coordinate(pointer?) - offset)?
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
                if self.metrics.is_some() {
                    self.relative_share(direction)?
                } else {
                    let (origin, available) = self.raw_span(bounds, container);
                    if available <= 0 {
                        return None;
                    }
                    (i32::from(share_at(start - origin, available)) + direction).clamp(0, 10_000)
                        as u16
                }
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

fn share_at(offset: i64, available: i64) -> u16 {
    ((offset.clamp(0, available) * 10_000 + available / 2) / available) as u16
}

impl Widgets {
    /// Sets the desired leading share and requests a layout, even if the
    /// divider has no visible pixels yet. Same value is a no-op.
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
            scene.request_layout();
            scene.invalidate_content(node);
        }
        Ok(changed)
    }
}
