//! Nonmodal panels made from ordinary retained scene nodes. Later siblings
//! paint and hit-test above earlier ones; pressing a panel does not reorder it.

use crate::{
    input::{Input, Key, Phase, PointerButton},
    layout::{LogicalSize, MeasuredLayout, Scale},
    raster::ExtentPx,
    scene::{NodeId, NodeSpec, PointPx, RectPx, Rgba, Scene, SceneError},
    widgets::{
        CustomAccessibility, CustomEvent, CustomPaint, CustomResponse, CustomRole, CustomWidget,
        LabelFormat, LabelLayout, LabelOverflow, Theme, Widget, WidgetError, WidgetMessage,
        Widgets,
    },
};

const GRIP: u32 = 12;
const KEY_STEP: u32 = 8;
const GEOMETRY_CHANGED: u32 = 1;

pub struct FloatingPanelSpec {
    pub title: String,
    /// Logical offset from the viewport (or the visible parent area's top left).
    pub position: [u32; 2],
    pub size: LogicalSize,
    /// Enables the lower-right resize grip and sets the minimum logical size.
    /// A smaller viewport takes precedence over the minimum.
    pub resize_minimum: Option<LogicalSize>,
}

/// Handle to a movable retained panel. Drag the title or use its arrow keys;
/// the optional resize grip has its own tab stop and uses the same keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloatingPanel {
    root: NodeId,
    title: NodeId,
    label: NodeId,
    body: NodeId,
    grip: Option<NodeId>,
}

impl FloatingPanel {
    /// Insert above already-installed siblings, without changing focus or
    /// modality. Use `None` for a window-relative panel, or a viewport-sized
    /// layer node for a panel clipped to that layer. Exclude the panel's own
    /// nodes from the outer measured layout.
    pub fn install(
        scene: &mut Scene,
        widgets: &mut Widgets,
        parent: Option<NodeId>,
        spec: FloatingPanelSpec,
    ) -> Result<Self, WidgetError> {
        Widgets::check_label(&spec.title)?;
        let theme = widgets.theme;
        let empty = RectPx {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let clear = Rgba {
            alpha: 0,
            ..theme.surface
        };
        let insert = |scene: &mut Scene, parent, fill, hit_testable, focusable| {
            scene.insert(NodeSpec {
                parent,
                bounds: empty,
                fill,
                visible: true,
                hit_testable,
                focusable,
            })
        };
        let root = insert(scene, parent, theme.surface, true, false)?;
        let installed = (|| {
            let title = insert(scene, Some(root), theme.pressed, true, true)?;
            let label = insert(scene, Some(title), clear, false, false)?;
            let body = insert(scene, Some(root), clear, false, false)?;
            let grip = if spec.resize_minimum.is_some() {
                Some(insert(scene, Some(root), theme.pressed, true, true)?)
            } else {
                None
            };
            let panel = Self {
                root,
                title,
                label,
                body,
                grip,
            };
            let minimum = spec.resize_minimum.unwrap_or_default();
            let state = PanelState {
                panel,
                offset: spec.position.map(f64::from),
                size: [f64::from(spec.size.width), f64::from(spec.size.height)],
                minimum: [minimum.width.max(1), minimum.height.max(1)],
                layout: None,
            };
            state.place(scene, widgets.dropdown_scale, theme)?;
            widgets.bind_custom(scene, root, state)?;
            widgets.bind_custom(
                scene,
                title,
                Handle::new(root, false, &spec.title, theme.muted_text),
            )?;
            if let Some(grip) = grip {
                widgets.bind_custom(
                    scene,
                    grip,
                    Handle::new(root, true, &spec.title, theme.muted_text),
                )?;
            }
            widgets.bind(scene, label, Widget::Label { text: spec.title })?;
            widgets.format_label(
                scene,
                label,
                LabelFormat {
                    layout: LabelLayout {
                        overflow: LabelOverflow::Ellipsis,
                        ..Default::default()
                    },
                    icon: None,
                },
            )?;
            widgets.layout_bindings_dirty = true;
            Ok(panel)
        })();
        if installed.is_err() {
            scene.remove(root)?;
        }
        installed
    }

    /// Hide or remove this node with the ordinary `Scene` operations.
    pub const fn root(self) -> NodeId {
        self.root
    }

    /// Parent for ordinary retained body controls. Use `layout_body` so their
    /// window-local bounds follow the panel when it moves or resizes.
    pub const fn body(self) -> NodeId {
        self.body
    }

    /// Set or replace the measured body layout. Its leaves must be descendants
    /// of `body()` and must not be arranged by another geometry writer.
    pub fn layout_body(
        self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        layout: MeasuredLayout,
    ) -> Result<(), WidgetError> {
        if !scene.contains_node(self.body) {
            return Err(SceneError::UnknownNode { node: self.body }.into());
        }
        if let Some(node) = layout
            .leaf_nodes()
            .find(|&node| node == self.body || !scene.in_subtree(self.body, node))
        {
            return Err(WidgetError::IncompatibleProperty { node });
        }
        let old = widgets
            .edit_custom::<PanelState, _>(scene, self.root, |state| state.layout.replace(layout))
            .ok_or(SceneError::UnknownNode { node: self.root })?;
        let was_dirty = widgets.layout_bindings_dirty;
        widgets.layout_bindings_dirty = true;
        let result = widgets.admit_layout_write(scene).and_then(|()| {
            widgets
                .custom_widget::<PanelState>(scene, self.root)
                .unwrap()
                .place(scene, widgets.dropdown_scale, widgets.theme)
        });
        if result.is_err() {
            widgets.edit_custom::<PanelState, _>(scene, self.root, |state| state.layout = old);
            widgets.layout_bindings_dirty = was_dirty;
        }
        result
    }

    /// Arranged window-local physical bounds, including the title and grip.
    pub fn bounds(self, scene: &Scene) -> Option<RectPx> {
        scene.widget_bounds(self.root)
    }

    /// The runner emits a normal custom message after an actual user geometry
    /// change, with the root as its source. Window/layout changes do not emit it.
    pub fn is_geometry_change(self, message: &WidgetMessage) -> bool {
        matches!(message, WidgetMessage::Custom { node, code: GEOMETRY_CHANGED } if *node == self.root)
    }

    fn nodes(self) -> impl Iterator<Item = NodeId> {
        [self.root, self.title, self.label, self.body]
            .into_iter()
            .chain(self.grip)
    }
}

struct PanelState {
    panel: FloatingPanel,
    offset: [f64; 2],
    size: [f64; 2],
    minimum: [u32; 2],
    layout: Option<MeasuredLayout>,
}

impl CustomWidget for PanelState {
    fn paint(&self, _: &mut CustomPaint<'_, '_>) {}
}

impl PanelState {
    fn area(&self, scene: &Scene) -> RectPx {
        let viewport = scene.widget_viewport();
        match scene
            .widget_spec(self.panel.root)
            .and_then(|spec| spec.parent)
        {
            None => viewport,
            Some(parent) => scene.widget_clip(parent).unwrap_or(RectPx {
                right: viewport.left,
                bottom: viewport.top,
                ..viewport
            }),
        }
    }

    fn fitted(&self, area: RectPx, scale: f64) -> RectPx {
        let [left, right] = fit_axis(
            area.left,
            area.right,
            self.offset[0],
            self.size[0],
            self.minimum[0],
            scale,
        );
        let [top, bottom] = fit_axis(
            area.top,
            area.bottom,
            self.offset[1],
            self.size[1],
            self.minimum[1],
            scale,
        );
        RectPx {
            left,
            top,
            right,
            bottom,
        }
    }

    fn place(&self, scene: &mut Scene, scale: f64, theme: Theme) -> Result<(), WidgetError> {
        let bounds @ RectPx {
            left,
            top,
            right,
            bottom,
        } = self.fitted(self.area(scene), scale);
        let width = i64::from(right) - i64::from(left);
        let height = i64::from(bottom) - i64::from(top);
        let grip_size = if self.panel.grip.is_some() {
            px(f64::from(GRIP), scale)
                .max(1)
                .min(width)
                .min((height - 1).max(0))
        } else {
            0
        };
        let title_height = px(
            f64::from(theme.font_size) + 2. * f64::from(theme.padding),
            scale,
        )
        .max(1)
        .min(height - grip_size);
        let title = RectPx {
            bottom: (i64::from(top) + title_height) as i32,
            ..bounds
        };
        let body = RectPx {
            top: title.bottom,
            bottom: (i64::from(bottom) - grip_size) as i32,
            ..bounds
        };
        let grip = RectPx {
            left: (i64::from(right) - grip_size) as i32,
            top: body.bottom,
            ..bounds
        };
        let bad_layout = || WidgetError::IncompatibleProperty {
            node: self.panel.body,
        };
        let mut leaves = Vec::new();
        if let Some(layout) = &self.layout {
            let scale_factor = Scale::new(scale).map_err(|_| bad_layout())?;
            let physical = ExtentPx {
                width: body.right.abs_diff(body.left),
                height: body.bottom.abs_diff(body.top),
            };
            let nearest = scale_factor
                .logical_size(physical)
                .map_err(|_| bad_layout())?;
            // Round up only if the nearest extent still snaps short. The
            // retained body clips any overflow.
            let cover = |logical: u32, physical: u32| {
                if px(f64::from(logical), scale) < i64::from(physical) {
                    logical.checked_add(1).ok_or_else(bad_layout)
                } else {
                    Ok(logical)
                }
            };
            let extent = LogicalSize {
                width: cover(nearest.width, physical.width)?,
                height: cover(nearest.height, physical.height)?,
            };
            leaves = layout
                .arrange(extent, scale_factor)
                .map_err(|_| bad_layout())?;
        }
        let fixed = [
            (self.panel.root, bounds),
            (self.panel.title, title),
            (self.panel.label, title),
            (self.panel.body, body),
        ];
        let translate = |rect: RectPx| RectPx {
            left: body.left.saturating_add(rect.left),
            right: body.left.saturating_add(rect.right),
            top: body.top.saturating_add(rect.top),
            bottom: body.top.saturating_add(rect.bottom),
        };
        scene.reflow(|scene| {
            for (node, bounds) in fixed
                .into_iter()
                .chain(self.panel.grip.map(|node| (node, grip)))
                .chain(
                    leaves
                        .into_iter()
                        .map(|leaf| (leaf.node, translate(leaf.bounds))),
                )
            {
                if scene.contains_node(node) {
                    scene.set_bounds(node, bounds)?;
                }
            }
            Ok(())
        })
    }
}

fn px(logical: f64, scale: f64) -> i64 {
    (logical * scale).round().clamp(0., f64::from(u32::MAX)) as i64
}

fn fit_axis(start: i32, end: i32, offset: f64, size: f64, min: u32, scale: f64) -> [i32; 2] {
    let (start, end) = (i64::from(start), i64::from(end));
    let size = px(size.max(f64::from(min)), scale).max(1).min(end - start);
    let leading = start + px(offset, scale).min(end - start - size);
    [leading as i32, (leading + size) as i32]
}

#[derive(Clone, Copy)]
enum Goal {
    Absolute([i64; 2]),
    Step([i64; 2]),
}

struct Handle {
    root: NodeId,
    resize: bool,
    name: String,
    ink: Rgba,
    grab: Option<[i64; 2]>,
    goal: Option<Goal>,
}

impl Handle {
    fn new(root: NodeId, resize: bool, title: &str, ink: Rgba) -> Self {
        let action = if resize { "Resize panel" } else { "Move panel" };
        let mut name = format!("{action}: {title}");
        if title.trim().is_empty() || Widgets::check_label(&name).is_err() {
            name = action.into();
        }
        Self {
            root,
            resize,
            name,
            ink,
            grab: None,
            goal: None,
        }
    }
}

fn point(p: PointPx) -> [i64; 2] {
    [i64::from(p.x), i64::from(p.y)]
}

impl CustomWidget for Handle {
    fn paint(&self, paint: &mut CustomPaint<'_, '_>) {
        if !self.resize {
            return;
        }
        let bounds = paint.bounds();
        let unit = crate::widgets::pixel::unit(paint.scale());
        let ink = self.ink;
        // Three short marks, confined by the grip's retained clip.
        for (x, y) in [(2, 2), (4, 2), (2, 4)] {
            let left = bounds.right.saturating_sub(x * unit);
            let top = bounds.bottom.saturating_sub(y * unit);
            paint.fill(
                RectPx {
                    left,
                    top,
                    right: left + unit,
                    bottom: top + unit,
                },
                ink,
            );
        }
    }

    fn accessibility(&self) -> Option<CustomAccessibility<'_>> {
        Some(CustomAccessibility {
            name: &self.name,
            role: CustomRole::Canvas,
        })
    }

    fn event(&mut self, event: CustomEvent) -> CustomResponse {
        let input = match event {
            CustomEvent::Input(input) => input,
            CustomEvent::CaptureLost => {
                self.grab = None;
                return CustomResponse::Handled;
            }
            _ => return CustomResponse::Ignored,
        };
        self.goal = match input.input {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } if input.captured && input.hit => {
                self.grab = input.pointer.map(|p| {
                    let [x, y] = point(p);
                    let (a, b) = if self.resize {
                        (input.bounds.right, input.bounds.bottom)
                    } else {
                        (input.bounds.left, input.bounds.top)
                    };
                    [i64::from(a) - x, i64::from(b) - y]
                });
                None
            }
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            } => {
                self.grab = None;
                None
            }
            Input::PointerMoved { position } if input.captured => self.grab.map(|[dx, dy]| {
                let [x, y] = point(position);
                Goal::Absolute([x + dx, y + dy])
            }),
            Input::Key {
                key,
                phase: Phase::Pressed,
            } if input.focused && !input.captured => {
                let step = px(f64::from(KEY_STEP), input.scale).max(1);
                match key {
                    Key::Left => Some(Goal::Step([-step, 0])),
                    Key::Right => Some(Goal::Step([step, 0])),
                    Key::Up => Some(Goal::Step([0, -step])),
                    Key::Down => Some(Goal::Step([0, step])),
                    _ => None,
                }
            }
            _ => None,
        };
        if self.goal.is_some() {
            CustomResponse::Emit {
                code: GEOMETRY_CHANGED,
                changed: false,
            }
        } else {
            CustomResponse::Ignored
        }
    }
}

impl Widgets {
    pub(in crate::widgets) fn floating_layouts<'a>(
        &'a self,
        scene: &'a Scene,
    ) -> impl Iterator<
        Item = (
            impl Iterator<Item = NodeId> + 'a,
            Option<&'a MeasuredLayout>,
        ),
    > + 'a {
        self.floating_panels(scene)
            .map(|state| (state.panel.nodes(), state.layout.as_ref()))
    }

    fn floating_panels<'a>(
        &'a self,
        scene: &'a Scene,
    ) -> impl Iterator<Item = &'a PanelState> + 'a {
        self.custom
            .keys()
            .filter_map(|&node| self.custom_widget::<PanelState>(scene, node))
    }

    pub(in crate::widgets) fn floating_roots<'a>(
        &'a self,
        scene: &'a Scene,
    ) -> impl Iterator<Item = NodeId> + 'a {
        self.floating_panels(scene).map(|state| state.panel.root)
    }

    pub(in crate::widgets) fn place_floating(
        &self,
        scene: &mut Scene,
        node: NodeId,
        scope: Option<NodeId>,
        scale: f64,
    ) -> Result<(), WidgetError> {
        if self.placement_scope(scene, node) == scope
            && let Some(state) = self.custom_widget::<PanelState>(scene, node)
        {
            state.place(scene, scale, self.theme)?;
        }
        Ok(())
    }

    pub(in crate::widgets) fn floating_input(
        &mut self,
        scene: &mut Scene,
        message: Option<WidgetMessage>,
        scale: f64,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let Some(WidgetMessage::Custom {
            node,
            code: GEOMETRY_CHANGED,
        }) = message
        else {
            return Ok(message);
        };
        let Some(handle) = self.custom_widget::<Handle>(scene, node) else {
            return Ok(message);
        };
        let (root, resize, Some(goal)) = (handle.root, handle.resize, handle.goal) else {
            return Ok(None);
        };
        let Some(state) = self.custom_widget::<PanelState>(scene, root) else {
            return Ok(None);
        };
        let area = state.area(scene);
        let bounds = state.fitted(area, scale);
        let mut offset = state.offset;
        let mut size = state.size;
        for (axis, start, end, area_start, area_end) in [
            (0, bounds.left, bounds.right, area.left, area.right),
            (1, bounds.top, bounds.bottom, area.top, area.bottom),
        ] {
            let (start, end) = (i64::from(start), i64::from(end));
            let (area_start, area_end) = (i64::from(area_start), i64::from(area_end));
            let edge = if resize { end } else { start };
            let desired = match goal {
                Goal::Absolute(edges) => edges[axis],
                Goal::Step(delta) => edge + delta[axis],
            };
            if resize {
                let min = px(f64::from(state.minimum[axis]), scale)
                    .max(1)
                    .min(area_end - start);
                let length = (desired - start).clamp(min, area_end - start);
                if length != end - start {
                    // Keep the currently visible leading edge fixed, including in a
                    // viewport that had previously clamped the requested offset.
                    size[axis] = length as f64 / scale;
                    offset[axis] = (start - area_start) as f64 / scale;
                }
            } else {
                let next = desired.clamp(area_start, area_end - (end - start));
                if next != start {
                    offset[axis] = (next - area_start) as f64 / scale;
                }
            }
        }
        if offset == state.offset && size == state.size {
            return Ok(None);
        }
        self.admit_layout_write(scene)?;
        let old = (state.offset, state.size);
        self.edit_custom::<PanelState, _>(scene, root, |state| {
            (state.offset, state.size) = (offset, size);
        });
        let state = self.custom_widget::<PanelState>(scene, root).unwrap();
        if let Err(error) = state.place(scene, scale, self.theme) {
            self.edit_custom::<PanelState, _>(scene, root, |state| {
                (state.offset, state.size) = old
            });
            return Err(error);
        }
        Ok(Some(WidgetMessage::Custom {
            node: root,
            code: GEOMETRY_CHANGED,
        }))
    }
}

#[cfg(test)]
#[path = "floating/tests.rs"]
mod tests;
