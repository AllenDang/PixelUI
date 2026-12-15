//! Non-interactive retained tooltips with a one-shot hover deadline.

use std::time::{Duration, Instant};

use super::{
    Widget, WidgetError, Widgets,
    overlay::{anchored_rect, physical},
};
use crate::{
    input::{Input, Key, Phase},
    layout::LogicalSize,
    scene::{NodeId, Scene},
};

const DELAY: Duration = Duration::from_millis(550);

#[derive(Clone, Copy)]
pub(super) struct Tooltip {
    pub(super) tip: NodeId,
    size: LogicalSize,
}

#[derive(Default)]
pub(super) struct HoverHelp {
    pub(super) anchor: Option<NodeId>,
    due: Option<Instant>,
    shown: Option<NodeId>,
}

impl Widgets {
    /// Attach a top-level, initially hidden `Widget::Tooltip` node. It must be
    /// inserted after the anchor and be nonfocusable and non-hit-testable.
    /// The tooltip owns its bounds; keep it out of the window layout.
    pub fn bind_tooltip(
        &mut self,
        scene: &Scene,
        anchor: NodeId,
        tip: NodeId,
        size: LogicalSize,
    ) -> Result<(), WidgetError> {
        let bad = || WidgetError::InvalidTooltip { node: tip };
        if anchor >= tip
            || scene.widget_spec(anchor).is_none()
            || !matches!(self.by_node.get(&tip), Some(Widget::Tooltip { .. }))
            || scene.widget_spec(tip).is_none_or(|spec| {
                spec.parent.is_some() || spec.focusable || spec.hit_testable || spec.visible
            })
            || !((1..=4096).contains(&size.width) && (1..=1024).contains(&size.height))
            || self.tooltips.contains_key(&anchor)
            || self.tooltips.values().any(|spec| spec.tip == tip)
        {
            return Err(bad());
        }
        self.tooltips.insert(anchor, Tooltip { tip, size });
        self.layout_bindings_dirty = true;
        Ok(())
    }

    pub(super) fn tooltip_input(
        &mut self,
        scene: &mut Scene,
        input: Input,
        target: Option<NodeId>,
        now: Instant,
    ) {
        if self.tooltips.is_empty() {
            return;
        }
        let (target, due) = match input {
            Input::PointerMoved { .. } if scene.capture_owner().is_none() => {
                (target, now.checked_add(DELAY))
            }
            Input::Key {
                key: Key::Help,
                phase: Phase::Pressed,
            } => (scene.focus(), Some(now)),
            Input::PointerMoved { .. }
            | Input::PointerLeft
            | Input::PointerButton { .. }
            | Input::Scroll { .. }
            | Input::WindowFocused { focused: false }
            | Input::Key {
                phase: Phase::Pressed,
                ..
            } => (None, None),
            _ => return,
        };
        let anchor = std::iter::successors(target, |&node| scene.widget_spec(node)?.parent)
            .find(|node| self.tooltips.contains_key(node));
        if self.help.anchor != anchor
            || (matches!(input, Input::Key { key: Key::Help, .. }) && self.help.shown.is_none())
        {
            self.hide_tooltip(scene);
            self.help.anchor = anchor;
            self.help.due = anchor.and(due);
        }
    }

    pub(super) fn hide_tooltip(&mut self, scene: &mut Scene) -> bool {
        self.help.anchor = None;
        self.help.due = None;
        self.help
            .shown
            .take()
            .is_some_and(|node| scene.set_visible(node, false).is_ok())
    }

    pub(crate) fn tooltip_tick(
        &mut self,
        scene: &mut Scene,
        scale: f64,
        now: Instant,
        active: bool,
    ) -> (Option<Instant>, bool) {
        let Some(anchor) = self.help.anchor else {
            return (None, false);
        };
        let Some(spec) = self.tooltips.get(&anchor).copied() else {
            return (None, self.hide_tooltip(scene));
        };
        let Some(rect) = scene
            .widget_clip(anchor)
            .filter(|_| active && scene.modal_root().is_none())
        else {
            return (None, self.hide_tooltip(scene));
        };
        if self.admit_layout_write(scene).is_err() {
            return (None, self.hide_tooltip(scene));
        }
        if let Some(due) = self.help.due {
            if now < due {
                return (Some(due), false);
            }
            self.help.due = None;
        } else if self.help.shown.is_none() {
            return (None, false);
        }
        let Some(bounds) = anchored_rect(
            scene.widget_viewport(),
            rect,
            physical(spec.size.width, scale),
            physical(spec.size.height, scale),
            1,
        ) else {
            return (None, self.hide_tooltip(scene));
        };
        if self.help.shown == Some(spec.tip) && scene.widget_bounds(spec.tip) == Some(bounds) {
            return (None, false);
        }
        if scene.set_bounds(spec.tip, bounds).is_ok() && scene.set_visible(spec.tip, true).is_ok() {
            self.help.shown = Some(spec.tip);
            (None, true)
        } else {
            (None, self.hide_tooltip(scene))
        }
    }
}
