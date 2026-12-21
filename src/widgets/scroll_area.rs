//! Retained arbitrary descendants inside a two-axis clipped viewport.

use super::{
    ScrollPort, Theme, Widget, WidgetError, Widgets, pixel,
    scroll::{ScrollGrab, ScrollTracks},
};
use crate::{
    input::{Input, Key, Phase, PointerButton},
    layout::{LayoutError, LogicalSize, MeasuredLayout, Scale},
    raster::Canvas,
    scene::{NodeId, PointPx, RectPx, Scene},
};

pub struct ScrollArea {
    clip: NodeId,
    layout: MeasuredLayout,
    minimum_width: Option<u32>,
    stretch_height: bool,
    offset: ScrollPort,
    drag: Option<ScrollGrab>,
    arranged: Option<Arrangement>,
}

#[derive(Clone, Copy)]
struct Arrangement {
    bounds: RectPx,
    scale: Scale,
    offset: super::ScrollOffsetPx,
    tracks: ScrollTracks,
}

impl ScrollArea {
    /// The clip must be an immediate child of the bound scroll node. Put every
    /// leaf of `layout` below that clip, and omit those leaves from the window's
    /// outer layout. The inner layout uses its preferred logical extent.
    /// Removing a child later leaves its measured slot empty.
    pub fn new(clip: NodeId, layout: MeasuredLayout) -> Self {
        Self {
            clip,
            layout,
            minimum_width: None,
            stretch_height: false,
            offset: ScrollPort::default(),
            drag: None,
            arranged: None,
        }
    }

    /// Reflow the content to the body's logical width. Below `minimum_width`
    /// the content retains that width and can be scrolled horizontally.
    #[must_use]
    pub fn with_width_reflow(mut self, minimum_width: u32) -> Self {
        self.minimum_width = Some(minimum_width);
        self.arranged = None;
        self
    }

    /// Grow content to fill a tall body, while retaining its measured height
    /// as a vertical scroll floor. Use a `Strip` to give surplus to large views.
    #[must_use]
    pub fn with_stretched_height(mut self) -> Self {
        self.stretch_height = true;
        self.arranged = None;
        self
    }

    pub(super) fn layout(&self) -> &MeasuredLayout {
        &self.layout
    }

    pub(super) fn clip_node(&self) -> NodeId {
        self.clip
    }

    pub(super) fn validate(&self, scene: &Scene, node: NodeId) -> Result<(), WidgetError> {
        let invalid = || WidgetError::InvalidScrollArea { node };
        if scene
            .widget_spec(self.clip)
            .is_none_or(|spec| spec.parent != Some(node))
        {
            return Err(invalid());
        }
        let mut size = self.layout.preferred();
        size.width = size.width.max(self.minimum_width.unwrap_or(0));
        let leaves = self
            .layout
            .arrange(size, Scale::new(1.).expect("unit scale"))
            .map_err(|_| invalid())?;
        if leaves
            .iter()
            .any(|leaf| leaf.node == self.clip || !scene.in_subtree(self.clip, leaf.node))
        {
            return Err(invalid());
        }
        Ok(())
    }

    fn tracks(&self, bounds: RectPx, scale: f64) -> ScrollTracks {
        if let Some(cached) = self.arranged
            && cached.bounds == bounds
            && Scale::new(scale).ok() == Some(cached.scale)
        {
            return cached.tracks;
        }
        let content = self.layout.preferred();
        ScrollTracks::new(
            bounds,
            scaled_extent(content.width, scale),
            scaled_extent(content.height, scale),
            scale,
        )
    }

    fn fit(
        &self,
        bounds: RectPx,
        scale: Scale,
        factor: f64,
        height_for: &dyn Fn(u32) -> Result<u32, LayoutError>,
    ) -> Result<(ScrollTracks, LogicalSize), LayoutError> {
        let preferred = self.layout.preferred();
        if self.minimum_width.is_none() && !self.stretch_height {
            return Ok((
                ScrollTracks::new(
                    bounds,
                    scaled_extent(preferred.width, factor),
                    scaled_extent(preferred.height, factor),
                    factor,
                ),
                preferred,
            ));
        }
        ScrollTracks::fit(bounds, factor, |viewport| {
            let visible = scale.logical_size(viewport)?;
            let width = self
                .minimum_width
                .map_or(preferred.width, |min| visible.width.max(min));
            let natural_height = height_for(width)?;
            let height = if self.stretch_height {
                natural_height.max(visible.height)
            } else {
                natural_height
            };
            // Physical edges have already snapped at the outer layout. When
            // a logical width fits, don't put a 1px rounding difference behind a bar.
            let x = if self.minimum_width.is_some() && width == visible.width {
                u64::from(viewport.width)
            } else {
                scaled_extent(width, factor)
            };
            let y = if height == visible.height {
                u64::from(viewport.height)
            } else {
                scaled_extent(height, factor)
            };
            Ok((LogicalSize { width, height }, [x, y]))
        })
    }

    fn arrange(&mut self, scene: &mut Scene, node: NodeId, scale: f64) -> Result<(), WidgetError> {
        let Some(bounds) = scene.widget_bounds(node) else {
            return Ok(());
        };
        if !scene.contains_node(self.clip) {
            return Ok(());
        }
        let scale_factor = scale;
        let scale = Scale::new(scale).map_err(|_| WidgetError::InvalidScrollArea { node })?;
        if self.arranged.is_some_and(|cached| {
            cached.bounds == bounds
                && cached.scale == scale
                && self.offset.offset(cached.tracks.size) == cached.offset
                && !self.layout.needs_arrangement()
        }) {
            return Ok(());
        }
        let (mut leaves, tracks) = self
            .layout
            .arrange_in(scale, |height_for| {
                let (tracks, content) = self.fit(bounds, scale, scale_factor, height_for)?;
                Ok((content, tracks))
            })
            .map_err(|_| WidgetError::InvalidScrollArea { node })?;
        // The binding validated the leaves before any subtree could retire.
        leaves.retain(|leaf| scene.contains_node(leaf.node));
        let body = tracks.body;
        let offset = self.offset.offset(tracks.size);
        scene.arrange_scrolled_children(
            node,
            std::iter::once((self.clip, body)).chain(
                leaves
                    .iter()
                    .map(|leaf| (leaf.node, offset.place_child(body, leaf.bounds))),
            ),
        )?;
        // Once the content fits, discard any now-unreachable offset instead
        // of resurrecting it when a responsive pane becomes narrow again.
        if self.minimum_width.is_some() || self.stretch_height {
            self.offset.scroll(tracks.size, 0, 0);
        }
        self.arranged = Some(Arrangement {
            bounds,
            scale,
            offset,
            tracks,
        });
        Ok(())
    }

    pub(super) fn input(
        &mut self,
        bounds: RectPx,
        scale: f64,
        event: Input,
        point: Option<PointPx>,
        captured: bool,
    ) -> bool {
        let tracks = self.tracks(bounds, scale);
        match event {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } if captured => {
                if let Some((grab, changed)) =
                    point.and_then(|point| tracks.press(&mut self.offset, point))
                {
                    self.drag = Some(grab);
                    changed
                } else {
                    self.drag = None;
                    false
                }
            }
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            } => {
                self.drag = None;
                false
            }
            Input::PointerMoved { .. } if captured => point
                .zip(self.drag)
                .is_some_and(|(point, grab)| tracks.drag(&mut self.offset, point, grab)),
            Input::Key {
                key,
                phase: Phase::Pressed,
            } => {
                let step = (18. * scale).round() as i64;
                let (x, y) = match key {
                    Key::Down => (0, step),
                    Key::Up => (0, -step),
                    Key::Left => (-step, 0),
                    Key::Right => (step, 0),
                    _ => return false,
                };
                self.offset.scroll(tracks.size, x, y)
            }
            _ => false,
        }
    }

    pub(super) fn paint(
        &self,
        canvas: &mut Canvas<'_>,
        bounds: RectPx,
        clip: RectPx,
        scale: f64,
        theme: Theme,
    ) {
        pixel::fill(canvas, bounds, clip, pixel::tone(theme.surface, -26));
        self.tracks(bounds, scale)
            .paint(&self.offset, canvas, clip, scale, theme);
    }

    #[cfg(feature = "accessibility")]
    pub(super) fn ax_state(&self, node: &mut accesskit::Node, bounds: RectPx, scale: f64) {
        self.offset.ax_both(node, self.tracks(bounds, scale).size);
    }

    #[cfg(feature = "accessibility")]
    pub(super) fn ax_scroll(
        &mut self,
        bounds: RectPx,
        scale: f64,
        action: accesskit::Action,
        page: bool,
    ) -> bool {
        use accesskit::Action;
        let size = self.tracks(bounds, scale).size;
        let step = (18. * scale).round() as u32;
        let x = i64::from(if page { size.viewport.width } else { step });
        match action {
            Action::ScrollLeft => self.offset.scroll(size, -x, 0),
            Action::ScrollRight => self.offset.scroll(size, x, 0),
            _ => self.offset.ax_scroll_vertical(size, step, action, page),
        }
    }
}

fn scaled_extent(logical: u32, scale: f64) -> u64 {
    (f64::from(logical) * scale)
        .round()
        .min(f64::from(i32::MAX)) as u64
}

impl Widgets {
    /// Read the pane's effective physical-pixel offset after layout has arranged it.
    pub fn scroll_area_offset(&self, scene: &Scene, node: NodeId) -> Option<super::ScrollOffsetPx> {
        let Widget::ScrollArea(area) = self.widget(scene, node)? else {
            return None;
        };
        let bounds = scene.widget_bounds(node)?;
        scene.contains_node(area.clip).then_some(())?;
        let layout = area.arranged.filter(|layout| {
            layout.bounds == bounds && Scale::new(self.dropdown_scale).ok() == Some(layout.scale)
        })?;
        Some(area.offset.offset(layout.tracks.size))
    }

    /// Request a physical-pixel offset, clamped to the arranged content. The
    /// runner applies the child placements during its next layout pass.
    pub fn set_scroll_area_offset(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        offset: super::ScrollOffsetPx,
    ) -> Result<bool, WidgetError> {
        if !scene.contains_node(node) {
            return Err(WidgetError::UnknownNode { node });
        }
        self.admit_layout_write(scene)?;
        let Some(Widget::ScrollArea(area)) = self.by_node.get_mut(&node) else {
            return Err(WidgetError::IncompatibleProperty { node });
        };
        if !scene.contains_node(area.clip) {
            return Err(WidgetError::InvalidScrollArea { node });
        }
        area.arrange(scene, node, self.dropdown_scale)?;
        let tracks = area
            .arranged
            .ok_or(WidgetError::InvalidScrollArea { node })?
            .tracks;
        let changed = area.offset.set_offset(tracks.size, offset);
        if changed {
            area.drag = None;
            scene.invalidate_content(node);
        }
        Ok(changed)
    }

    pub(super) fn reflow_scroll_and_floating_scope(
        &mut self,
        scene: &mut Scene,
        scope: Option<NodeId>,
        scale: f64,
    ) -> Result<(), WidgetError> {
        if scope.is_none() {
            self.scroll_areas.retain(|&node| scene.contains_node(node));
        }
        // Both lists are in node order. A writer places only its own node or
        // descendants, so its nested writers must run later regardless of kind.
        // No allocation or extra layout pass is needed when there are no panels.
        let panels: Vec<_> = self.floating_roots(scene).collect();
        let mut panels = panels.into_iter().peekable();
        for &node in &self.scroll_areas {
            while let Some(panel) = panels.next_if(|panel| *panel < node) {
                self.place_floating(scene, panel, scope, scale)?;
            }
            if self.placement_scope(scene, node) == scope
                && let Some(Widget::ScrollArea(area)) = self.by_node.get_mut(&node)
            {
                area.arrange(scene, node, scale)?;
            }
        }
        for panel in panels {
            self.place_floating(scene, panel, scope, scale)?;
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn reflow_scroll_areas(
        &mut self,
        scene: &mut Scene,
        scale: f64,
    ) -> Result<(), WidgetError> {
        self.reflow_scroll_and_floating_scope(scene, None, scale)
    }

    pub(super) fn scroll_ancestor(
        &mut self,
        scene: &mut Scene,
        mut target: NodeId,
        scale: f64,
        x: i32,
        y: i32,
    ) {
        let mut delta = (x, y);
        while delta != (0, 0) {
            let Some(spec) = scene.widget_spec(target) else {
                return;
            };
            let remaining = match self.by_node.get_mut(&target) {
                Some(Widget::List(list)) => {
                    let (_, content, viewport) = list.dimensions(spec.bounds, scale);
                    (
                        delta.0,
                        list.scroll.consume_wheel(delta.1, content, viewport),
                    )
                }
                Some(Widget::VirtualGrid(grid)) => grid.consume_wheel(spec.bounds, scale, delta),
                Some(Widget::Outline(outline)) => outline.consume_wheel(spec.bounds, scale, delta),
                Some(Widget::Table(table)) => table.consume_wheel(spec.bounds, scale, delta),
                Some(Widget::ScrollArea(area)) if scene.contains_node(area.clip) => area
                    .offset
                    .consume_wheel(area.tracks(spec.bounds, scale).size, delta),
                _ => delta,
            };
            if delta != remaining {
                scene.invalidate_content(target);
            }
            delta = remaining;
            if scene.modal_root() == Some(target) {
                return;
            }
            let Some(parent) = spec.parent else {
                return;
            };
            target = parent;
        }
    }
}

#[cfg(test)]
mod tests;
