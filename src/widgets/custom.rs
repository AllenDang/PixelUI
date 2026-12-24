//! Extension boundary for app-owned, non-text primitives. The retained scene
//! remains the authority for geometry, clipping, input, and damage.

use super::WidgetMessage;
use super::{MAX_LABEL_BYTES, TextPainter, Theme, WidgetError, Widgets};
use crate::input::{Input, Key, Phase, PointerButton, Routing};
use crate::raster::{Canvas, Pixmap, RasterError, SliceInsetsPx};
use crate::scene::{NodeId, PointPx, RectPx, Rgba, Scene};
use std::any::Any;
use std::collections::BTreeMap;
use std::ops::ControlFlow;

/// One app-defined primitive bound to a retained node by `Widgets::bind_custom`.
/// Paint must reproduce the same pixels for the same state, even on partial
/// repaint. Native text input and IME are not part of this extension boundary.
pub trait CustomWidget: Any + Send + Sync {
    fn paint(&self, paint: &mut CustomPaint<'_, '_>);

    /// Refine the pointer shape within the already clipped node. Returning
    /// false allows the node underneath to be hit. This must not mutate state.
    fn hit_test(&self, position: PointPx, bounds: RectPx, scale: f64) -> bool {
        let _ = (position, bounds, scale);
        true
    }

    /// Return `Changed` when paint or accessibility properties have changed.
    /// Update the same state for pointer, keyboard, and accessibility actions.
    fn event(&mut self, event: CustomEvent) -> CustomResponse {
        let _ = event;
        CustomResponse::Ignored
    }

    /// Expose this node only. Do not supply private application data here.
    fn accessibility(&self) -> Option<CustomAccessibility<'_>> {
        None
    }
}

/// Apply drawing only inside the intersection of the widget, ancestor clips,
/// and current damage. Coordinates are window-local physical pixels.
pub struct CustomPaint<'a, 'pixels> {
    pub(super) canvas: &'a mut Canvas<'pixels>,
    pub(super) bounds: RectPx,
    pub(super) clip: RectPx,
    pub(super) scale: f64,
    pub(super) focused: bool,
    pub(super) text: &'a mut TextPainter,
    pub(super) theme: Theme,
}

impl CustomPaint<'_, '_> {
    pub const fn bounds(&self) -> RectPx {
        self.bounds
    }

    pub const fn clip(&self) -> RectPx {
        self.clip
    }

    pub const fn scale(&self) -> f64 {
        self.scale
    }

    pub const fn focused(&self) -> bool {
        self.focused
    }

    /// Draw a face with this window's button treatment. Content and input remain caller-owned.
    pub fn button_face(&mut self, pressed: bool, enabled: bool) {
        let grid = super::pixel::unit(self.scale);
        let face = super::pixel::button_face(self.theme, pressed, enabled, false);
        super::pixel::plate(self.canvas, self.bounds, self.clip, face, grid, pressed);
    }

    pub fn fill(&mut self, area: RectPx, color: Rgba) {
        if let Some(area) = self.clip.intersect(area) {
            self.canvas.fill(area, color);
        }
    }

    /// The full destination determines sampling; clipping does not rescale it.
    pub fn blit_nearest(&mut self, source: &Pixmap<'_>, destination: RectPx) {
        self.canvas.blit_nearest(source, destination, self.clip);
    }

    pub fn blit_nine_slice(
        &mut self,
        source: &Pixmap<'_>,
        destination: RectPx,
        insets: SliceInsetsPx,
    ) -> Result<(), RasterError> {
        self.canvas
            .blit_nine_slice(source, destination, insets, self.clip)
    }
}

/// Geometry and routing for an input event. `hit` means the pointer actually
/// hits this node; a captured drag can have `captured` true and `hit` false.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CustomInput {
    pub input: Input,
    pub bounds: RectPx,
    pub clip: RectPx,
    pub scale: f64,
    pub pointer: Option<PointPx>,
    pub hit: bool,
    pub focused: bool,
    pub captured: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CustomEvent {
    Input(CustomInput),
    /// Clear any armed keyboard action. Tab remains owned by the window.
    FocusLost,
    /// Cancel a primary drag rather than treating it as a release. Window blur,
    /// hiding, or loss of capture can cause this. Removal instead drops the widget.
    CaptureLost,
    PointerExited,
    Accessibility(CustomAction),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CustomResponse {
    /// An unhandled wheel event can bubble to a containing scroll area.
    Ignored,
    Handled,
    /// Handled; invalidate this node for pixels and accessibility.
    Changed,
    /// Handle one Input or Accessibility event and emit WidgetMessage::Custom.
    /// During lifecycle notifications only the changed flag is used.
    Emit {
        code: u32,
        changed: bool,
    },
}

impl CustomResponse {
    fn message(self, node: NodeId) -> Option<WidgetMessage> {
        match self {
            Self::Emit { code, .. } => Some(WidgetMessage::Custom { node, code }),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CustomAction {
    Activate,
    Increment,
    Decrement,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CustomRole {
    Canvas,
    /// Non-interactive display text. The name contains the visible text and may span lines.
    Label,
    Button,
    /// Values must be finite with `min < max` and `min <= value <= max`.
    Slider {
        min: f64,
        max: f64,
        value: f64,
    },
}

/// Single-node semantics. Button promises `Activate`; Slider promises
/// `Increment`/`Decrement` away from its bounds. Canvas and Label have no custom actions.
/// Invalid labels or numeric ranges do not publish actionable semantics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CustomAccessibility<'a> {
    pub name: &'a str,
    pub role: CustomRole,
}

pub(super) fn check_static_text(text: &str) -> Result<(), WidgetError> {
    if text.len() > MAX_LABEL_BYTES
        || text
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        Err(WidgetError::InvalidLabel)
    } else {
        Ok(())
    }
}

#[derive(Default)]
pub(super) struct CustomWidgets(BTreeMap<NodeId, Entry>);

struct Entry {
    widget: Box<dyn CustomWidget>,
    focus: Option<u64>,
    capture: Option<u64>,
    hovered: bool,
}

impl Entry {
    fn event(&mut self, scene: &mut Scene, node: NodeId, event: CustomEvent) -> CustomResponse {
        let response = self.widget.event(event);
        if matches!(
            response,
            CustomResponse::Changed | CustomResponse::Emit { changed: true, .. }
        ) {
            scene.invalidate_content(node);
        }
        response
    }
}

impl CustomWidgets {
    pub(super) fn contains_key(&self, node: &NodeId) -> bool {
        self.0.contains_key(node)
    }

    pub(super) fn keys(&self) -> impl Iterator<Item = &NodeId> {
        self.0.keys()
    }

    fn sync(&mut self, scene: &mut Scene, release: Option<NodeId>) {
        self.0.retain(|&node, entry| {
            if !scene.contains_node(node) {
                return false;
            }
            let focus = (scene.focus() == Some(node)).then(|| scene.focus_version());
            if entry.focus.is_some() && entry.focus != focus {
                entry.event(scene, node, CustomEvent::FocusLost);
            }
            entry.focus = focus;
            if entry.capture.is_some_and(|version| {
                !((scene.capture_owner() == Some(node) && scene.capture_version() == version)
                    || (release == Some(node)
                        && scene.capture_version() == version.wrapping_add(1)))
            }) {
                entry.capture = None;
                entry.event(scene, node, CustomEvent::CaptureLost);
            }
            if entry.hovered && !scene.is_input_visible(node) {
                entry.hovered = false;
                entry.event(scene, node, CustomEvent::PointerExited);
            }
            true
        });
    }

    pub(super) fn paint(&self, node: NodeId, mut paint: CustomPaint<'_, '_>) {
        if let Some(entry) = self.0.get(&node) {
            entry.widget.paint(&mut paint);
        }
    }

    fn hit(&self, fill: &crate::scene::FillRect, point: PointPx, scale: f64) -> bool {
        self.0
            .get(&fill.node)
            .is_none_or(|entry| entry.widget.hit_test(point, fill.layout_bounds, scale))
    }

    fn hit_at(&self, scene: &mut Scene, point: PointPx, scale: f64) -> Option<NodeId> {
        scene.hit_test_filtered(point, |fill| self.hit(fill, point, scale))
    }

    pub(super) fn before_input(
        &mut self,
        scene: &mut Scene,
        input: Input,
        route: Routing,
        pointer: Option<PointPx>,
        scale: f64,
    ) {
        if self.0.is_empty() {
            return;
        }
        let release = match input {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            } if route.released_capture == route.target => route.target,
            _ => None,
        };
        self.sync(scene, release);
        if matches!(
            input,
            Input::PointerMoved { .. }
                | Input::PointerLeft
                | Input::WindowFocused { focused: false }
        ) {
            let hovered = route.target.filter(|node| {
                self.0.contains_key(node)
                    && pointer.and_then(|p| self.hit_at(scene, p, scale)) == Some(*node)
            });
            for (&node, entry) in &mut self.0 {
                if entry.hovered && hovered != Some(node) {
                    entry.event(scene, node, CustomEvent::PointerExited);
                }
                entry.hovered = hovered == Some(node);
            }
        }
    }

    pub(super) fn input(
        &mut self,
        scene: &mut Scene,
        input: Input,
        route: Routing,
        pointer: Option<PointPx>,
        scale: f64,
    ) -> ControlFlow<Option<WidgetMessage>> {
        let Some(node) = route.target.filter(|node| self.0.contains_key(node)) else {
            return ControlFlow::Continue(());
        };
        if !scene.is_input_visible(node)
            || matches!(
                input,
                Input::WindowFocused { .. }
                    | Input::Key {
                        key: Key::Tab(_),
                        ..
                    }
            )
        {
            return ControlFlow::Break(None);
        }
        let (Some(bounds), Some(clip)) = (scene.widget_bounds(node), scene.widget_clip(node))
        else {
            return ControlFlow::Break(None);
        };
        let hit = pointer.and_then(|point| self.hit_at(scene, point, scale)) == Some(node);
        let entry = self.0.get_mut(&node).unwrap();
        let captured = match input {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } => {
                if !hit || scene.capture_owner() != Some(node) || entry.capture.is_some() {
                    return ControlFlow::Break(None);
                }
                entry.capture = Some(scene.capture_version());
                true
            }
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            } => {
                // The input router may already have cleared capture on this
                // exact release. Never deliver an unarmed or stale release.
                if entry.capture.take().is_none() {
                    return ControlFlow::Break(None);
                }
                true
            }
            _ => entry.capture.is_some(),
        };
        let response = entry.event(
            scene,
            node,
            CustomEvent::Input(CustomInput {
                input,
                bounds,
                clip,
                pointer,
                scale,
                hit,
                captured,
                focused: scene.focus() == Some(node),
            }),
        );
        if response == CustomResponse::Ignored && matches!(input, Input::Scroll { .. }) {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(response.message(node))
        }
    }
}

impl Widgets {
    /// Bind an external primitive to an existing live node. `NodeSpec` decides
    /// whether it is pointer-eligible, keyboard-focusable, or decorative.
    /// The registry owns it until the node is removed or the window closes.
    pub fn bind_custom(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        widget: impl CustomWidget,
    ) -> Result<(), WidgetError> {
        if !scene.contains_node(node) {
            return Err(WidgetError::UnknownNode { node });
        }
        if self.by_node.contains_key(&node) || self.custom.contains_key(&node) {
            return Err(WidgetError::DuplicateNode { node });
        }
        self.custom.0.insert(
            node,
            Entry {
                widget: Box::new(widget),
                focus: None,
                capture: None,
                hovered: false,
            },
        );
        scene.invalidate_content(node);
        Ok(())
    }

    /// Read a live typed primitive; a different type, removed or foreign node
    /// returns `None`. Hidden but retained nodes can still be read or edited.
    pub fn custom_widget<T: CustomWidget>(&self, scene: &Scene, node: NodeId) -> Option<&T> {
        if !scene.contains_node(node) {
            return None;
        }
        let widget = self.custom.0.get(&node)?.widget.as_ref() as &dyn Any;
        widget.downcast_ref()
    }

    /// Edit a live typed primitive and invalidate its pixels and semantics.
    pub fn edit_custom<T: CustomWidget, R>(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        edit: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        if !scene.contains_node(node) {
            return None;
        }
        let widget = self.custom.0.get_mut(&node)?.widget.as_mut() as &mut dyn Any;
        let widget = widget.downcast_mut::<T>()?;
        scene.invalidate_content(node);
        Some(edit(widget))
    }

    pub(crate) fn reconcile_input_owners(&mut self, scene: &mut Scene) {
        let captured = |node, version| {
            scene.capture_owner() == Some(node) && scene.capture_version() == version
        };
        let stale_press = self
            .pressed
            .is_some_and(|press| !captured(press.node, press.capture_version));
        let stale_list = self
            .list_press
            .is_some_and(|press| !captured(press.node, press.capture_version));
        let stale_composite = self
            .composite_capture
            .is_some_and(|(node, version)| !captured(node, version));
        let stale_key = self.key_press.is_some_and(|press| {
            scene.focus() != Some(press.node) || scene.focus_version() != press.focus_version
        });
        if stale_press {
            self.set_pressed(scene, None);
        }
        if stale_key {
            self.set_key_press(scene, None);
        }
        if stale_list {
            self.take_list_press(scene);
        }
        if stale_composite {
            self.composite_capture = None;
            self.cancel_drag();
        }
        if self
            .hovered_control
            .is_some_and(|node| !scene.is_input_visible(node) || self.enabled(node).is_none())
        {
            self.set_hovered_control(scene, None);
        }
        self.custom.sync(scene, None);
    }

    pub(crate) fn custom_hit(
        &self,
        fill: &crate::scene::FillRect,
        point: PointPx,
        scale: f64,
    ) -> bool {
        self.custom.hit(fill, point, scale)
    }

    pub(super) fn widget_hit_test(
        &self,
        scene: &mut Scene,
        point: PointPx,
        scale: f64,
    ) -> Option<NodeId> {
        self.custom.hit_at(scene, point, scale)
    }
}

#[path = "custom/ax.rs"]
mod ax;

#[cfg(test)]
#[path = "custom/tests.rs"]
mod tests;
