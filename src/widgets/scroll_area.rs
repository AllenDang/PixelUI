//! Retained arbitrary descendants inside a two-axis clipped viewport.

use super::{
    ScrollPort, Theme, Widget, WidgetError, Widgets, pixel,
    scroll::{ScrollGrab, ScrollTracks},
};
use crate::{
    input::{Input, Key, Phase, PointerButton},
    layout::{MeasuredLayout, Scale},
    raster::Canvas,
    scene::{NodeId, PointPx, RectPx, Scene},
};

pub struct ScrollArea {
    clip: NodeId,
    layout: MeasuredLayout,
    offset: ScrollPort,
    drag: Option<ScrollGrab>,
    arranged: Option<(RectPx, Scale, super::ScrollOffsetPx)>,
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
            offset: ScrollPort::default(),
            drag: None,
            arranged: None,
        }
    }

    pub(super) fn validate(&self, scene: &Scene, node: NodeId) -> Result<(), WidgetError> {
        let invalid = || WidgetError::InvalidScrollArea { node };
        if scene
            .widget_spec(self.clip)
            .is_none_or(|spec| spec.parent != Some(node))
        {
            return Err(invalid());
        }
        let leaves = self
            .layout
            .arrange(self.layout.preferred(), Scale::new(1.).expect("unit scale"))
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
        let content = self.layout.preferred();
        let extent = |n| (f64::from(n) * scale).round().min(f64::from(i32::MAX)) as u64;
        ScrollTracks::new(bounds, extent(content.width), extent(content.height), scale)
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
        let tracks = self.tracks(bounds, scale_factor);
        let offset = self.offset.offset(tracks.size);
        if self.arranged == Some((bounds, scale, offset)) && !self.layout.needs_arrangement() {
            return Ok(());
        }
        let mut leaves = self
            .layout
            .arrange(self.layout.preferred(), scale)
            .map_err(|_| WidgetError::InvalidScrollArea { node })?;
        // The binding validated the leaves before any subtree could retire.
        leaves.retain(|leaf| scene.contains_node(leaf.node));
        let body = tracks.body;
        scene.arrange_scrolled_children(
            node,
            std::iter::once((self.clip, body)).chain(
                leaves
                    .iter()
                    .map(|leaf| (leaf.node, offset.place_child(body, leaf.bounds))),
            ),
        )?;
        self.arranged = Some((bounds, scale, offset));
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

impl Widgets {
    pub(crate) fn reflow_scroll_areas(
        &mut self,
        scene: &mut Scene,
        scale: f64,
    ) -> Result<(), WidgetError> {
        self.scroll_areas
            .retain(|&node| scene.widget_bounds(node).is_some());
        for &node in &self.scroll_areas {
            if let Some(Widget::ScrollArea(area)) = self.by_node.get_mut(&node) {
                area.arrange(scene, node, scale)?;
            }
        }
        Ok(())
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
