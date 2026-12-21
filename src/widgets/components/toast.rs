//! Non-modal retained notifications, driven by the window's widget timer.

use std::time::{Duration, Instant};

use crate::{
    controls::{ControlAction, ControlChange, ControlId, ControlKind},
    input::{Input, Key, Phase, PointerButton},
    scene::{NodeId, NodeSpec, PointPx, RectPx, Rgba, Scene, SceneError},
    widgets::{
        CustomAccessibility, CustomAction, CustomEvent, CustomPaint, CustomResponse, CustomRole,
        CustomWidget, LabelAlign, LabelFormat, LabelLayout, LabelOverflow, StatusKind, TextRole,
        Theme, Widget, WidgetError, WidgetMessage, Widgets, overlay::physical,
    },
};

const VISIBLE: usize = 3;
const DEFAULT_DURATION: Duration = Duration::from_secs(4);
const ACTION_DURATION: Duration = Duration::from_secs(8);
const TRANSPARENT: Rgba = Rgba {
    red: 0,
    green: 0,
    blue: 0,
    alpha: 0,
};
const EMPTY: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};

/// The window edge and horizontal alignment of the notification stack.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToastPosition {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    #[default]
    BottomRight,
}

impl ToastPosition {
    fn top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopCenter | Self::TopRight)
    }
}

/// A window-local handle, stable across updates to a toast with the same key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ToastId(NodeId);

/// An application button to invoke before closing the toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastAction {
    label: String,
    control: ControlId,
}

impl ToastAction {
    pub fn new(label: impl Into<String>, control: ControlId) -> Self {
        Self {
            label: label.into(),
            control,
        }
    }
}

/// The content and lifetime of one notification. Display labels use the standard
/// widget label size limit. The title and optional description each use one line.
#[derive(Clone, Debug)]
pub struct ToastSpec {
    title: String,
    description: Option<String>,
    tone: StatusKind,
    key: Option<String>,
    lifetime: Lifetime,
    action: Option<ToastAction>,
}

#[derive(Clone, Copy, Debug)]
enum Lifetime {
    Default,
    Timed(Duration),
    Persistent,
}

impl ToastSpec {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            description: None,
            tone: StatusKind::Info,
            key: None,
            lifetime: Lifetime::Default,
            action: None,
        }
    }

    pub fn description(mut self, text: impl Into<String>) -> Self {
        self.description = Some(text.into());
        self
    }

    pub fn tone(mut self, tone: StatusKind) -> Self {
        self.tone = tone;
        self
    }

    /// By default the title is the key. Reusing a key replaces the content,
    /// restarts the lifetime and brings the toast to the front.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// The lifetime defaults to four seconds, or eight seconds with an action.
    pub fn duration(mut self, duration: Duration) -> Self {
        self.lifetime = Lifetime::Timed(duration);
        self
    }

    pub fn persistent(mut self) -> Self {
        self.lifetime = Lifetime::Persistent;
        self
    }

    pub fn action(mut self, action: ToastAction) -> Self {
        self.action = Some(action);
        self
    }
}

#[derive(Default)]
pub(in crate::widgets) struct Toasts {
    position: ToastPosition,
    entries: Vec<Entry>,
    // New entries form an unticked tail until their first expiry check.
    ticked_entries: usize,
    expanded: bool,
    focus_after_modal: Option<(NodeId, u64)>,
}

struct Entry {
    id: ToastId,
    key: String,
    nodes: CardNodes,
    timer: Option<Timer>,
}

struct Timer {
    left: Duration,
    since: Option<Instant>,
}

impl Timer {
    fn elapse(&mut self, now: Instant) -> bool {
        if let Some(since) = &mut self.since {
            self.left = self
                .left
                .saturating_sub(now.saturating_duration_since(*since));
            *since = now.max(*since);
        }
        self.left.is_zero()
    }

    fn schedule(&mut self, now: Instant, paused: bool) -> Option<Instant> {
        if paused {
            self.since = None;
            None
        } else {
            self.since.get_or_insert(now).checked_add(self.left)
        }
    }
}

struct CardNodes {
    root: NodeId,
    body: NodeId,
    title: NodeId,
    description: Option<NodeId>,
    close: NodeId,
    action: Option<(NodeId, NodeId)>, // button and its decorative text
}

impl CardNodes {
    fn all(&self) -> impl Iterator<Item = NodeId> + '_ {
        [self.root, self.body, self.title, self.close]
            .into_iter()
            .chain(self.description)
            .chain(
                self.action
                    .into_iter()
                    .flat_map(|(button, text)| [button, text]),
            )
    }

    fn buttons(&self) -> impl Iterator<Item = NodeId> {
        std::iter::once(self.close).chain(self.action.map(|(button, _)| button))
    }
}

impl Widgets {
    /// Queue or replace a transient in-window notification. The widget timer
    /// positions it over the window content without taking focus. The newest
    /// three peek behind one another; hover or focus in the stack expands it
    /// and pauses its timers. Older entries wait with their timers running.
    pub fn show_toast(
        &mut self,
        scene: &mut Scene,
        spec: ToastSpec,
    ) -> Result<ToastId, WidgetError> {
        self.show_toast_at(scene, spec, Instant::now())
    }

    fn show_toast_at(
        &mut self,
        scene: &mut Scene,
        mut spec: ToastSpec,
        now: Instant,
    ) -> Result<ToastId, WidgetError> {
        Self::check_label(&spec.title)?;
        if spec.title.trim().is_empty() {
            return Err(WidgetError::InvalidLabel);
        }
        if let Some(description) = &spec.description {
            Self::check_label(description)?;
        }
        if let Some(action) = &spec.action {
            Self::check_label(&action.label)?;
            if action.label.trim().is_empty() {
                return Err(WidgetError::InvalidLabel);
            }
            if !self
                .state(action.control)
                .is_some_and(|state| matches!(state.kind, ControlKind::Button(_)))
                || self
                    .control_node(action.control)
                    .is_none_or(|node| !scene.contains_node(node))
                || self.dropdowns.contains_key(&action.control)
            {
                return Err(WidgetError::InvalidCommand { id: action.control });
            }
        }
        let key = spec.key.take().unwrap_or_else(|| spec.title.clone());
        let previous = self
            .toasts
            .entries
            .iter()
            .position(|entry| entry.key == key);
        let duration = match spec.lifetime {
            Lifetime::Default if spec.action.is_some() => Some(ACTION_DURATION),
            Lifetime::Default => Some(DEFAULT_DURATION),
            Lifetime::Timed(duration) => Some(duration),
            Lifetime::Persistent => None,
        };
        let nodes = self.mount_toast(scene, spec)?;
        let id = previous.map_or(ToastId(nodes.root), |index| self.remove_toast(scene, index));
        self.toasts.entries.push(Entry {
            id,
            key,
            nodes,
            timer: duration.map(|left| Timer {
                left,
                since: Some(now),
            }),
        });
        Ok(id)
    }

    /// Close a queued or visible notification. Returns false for a stale or foreign handle.
    pub fn close_toast(&mut self, scene: &mut Scene, id: ToastId) -> bool {
        let Some(index) = self
            .toasts
            .entries
            .iter()
            .position(|entry| entry.id == id && scene.contains_node(entry.nodes.root))
        else {
            return false;
        };
        self.remove_toast(scene, index);
        true
    }

    /// Move the stack and future notifications on the next widget tick.
    pub fn set_toast_position(&mut self, position: ToastPosition) {
        self.toasts.position = position;
    }

    fn mount_toast(
        &mut self,
        scene: &mut Scene,
        spec: ToastSpec,
    ) -> Result<CardNodes, WidgetError> {
        let theme = self.theme;
        let root = insert(scene, None, theme.track, false, true, false)?;
        let nodes = (|| -> Result<CardNodes, SceneError> {
            let body = insert(scene, Some(root), theme.pressed, true, false, false)?;
            let title = insert(scene, Some(body), TRANSPARENT, true, false, false)?;
            let description = spec
                .description
                .as_ref()
                .map(|_| insert(scene, Some(body), TRANSPARENT, true, false, false))
                .transpose()?;
            let close = insert(scene, Some(body), TRANSPARENT, true, true, true)?;
            let action = spec
                .action
                .as_ref()
                .map(|_| {
                    let button = insert(scene, Some(body), TRANSPARENT, true, true, true)?;
                    let text = insert(scene, Some(button), TRANSPARENT, true, false, false)?;
                    Ok((button, text))
                })
                .transpose()?;
            Ok(CardNodes {
                root,
                body,
                title,
                description,
                close,
                action,
            })
        })();
        let nodes = match nodes {
            Ok(nodes) => nodes,
            Err(error) => {
                let _ = scene.remove(root);
                return Err(error.into());
            }
        };
        // These IDs are fresh, and their labels were validated before insertion.
        self.by_node.push(
            nodes.title,
            Widget::Status {
                label: spec.title,
                kind: spec.tone,
            },
        );
        if let Some((node, text)) = nodes.description.zip(spec.description) {
            self.toast_label(node, text, LabelAlign::Left);
            self.text_roles.insert(node, TextRole::Hint);
        }
        let close = "Dismiss notification".to_owned();
        self.bind_custom(scene, nodes.close, ToastButton::new(theme, close, None))
            .expect("fresh toast button node");
        if let Some(((button, text), action)) = nodes.action.zip(spec.action) {
            self.bind_custom(
                scene,
                button,
                ToastButton::new(theme, action.label.clone(), Some(action.control)),
            )
            .expect("fresh toast button node");
            self.toast_label(text, action.label, LabelAlign::Center);
        }
        Ok(nodes)
    }

    fn toast_label(&mut self, node: NodeId, text: String, align: LabelAlign) {
        self.by_node.push(node, Widget::Label { text });
        self.label_formats.insert(
            node,
            LabelFormat {
                layout: LabelLayout {
                    align,
                    overflow: LabelOverflow::Ellipsis,
                },
                icon: None,
            },
        );
    }

    fn remove_toast(&mut self, scene: &mut Scene, index: usize) -> ToastId {
        let Entry { id, nodes, .. } = self.toasts.entries.remove(index);
        if index < self.toasts.ticked_entries {
            self.toasts.ticked_entries -= 1;
        }
        if scene.contains_node(nodes.root) {
            let _ = scene.remove(nodes.root);
        }
        for node in nodes.all() {
            self.by_node.remove(&node);
            self.label_formats.remove(&node);
            self.text_roles.remove(&node);
            #[cfg(feature = "accessibility")]
            self.accessible_names.remove(&node);
        }
        self.reconcile_input_owners(scene);
        id
    }

    pub(in crate::widgets) fn defer_toast_modal_focus(&mut self, scene: &Scene, opener: NodeId) {
        // The modal exit could not restore its hidden opener. Retry after placement,
        // but only if focus has not changed in the meantime.
        if scene.focus().is_none()
            && scene.widget_clip(opener).is_none()
            && self
                .toasts
                .entries
                .iter()
                .any(|entry| entry.nodes.buttons().any(|button| button == opener))
        {
            self.toasts.focus_after_modal = Some((opener, scene.focus_version()));
        }
    }

    pub(crate) fn toast_tick(
        &mut self,
        scene: &mut Scene,
        scale: f64,
        now: Instant,
        visible: bool,
        focused: bool,
        pointer: Option<PointPx>,
    ) -> (Option<Instant>, bool) {
        let modal = scene.modal_root().is_some();
        let interactive = visible && !modal && focused;
        if modal {
            self.toasts.focus_after_modal = None;
        }
        let mut dirty = false;
        // Expired cards must not displace a live card, even temporarily during placement.
        for i in (0..self.toasts.entries.len()).rev() {
            let entry = &mut self.toasts.entries[i];
            let retired = !entry.nodes.all().all(|node| scene.contains_node(node));
            if retired || entry.timer.as_mut().is_some_and(|timer| timer.elapse(now)) {
                dirty |= retired || scene.widget_clip(entry.nodes.root).is_some();
                self.remove_toast(scene, i);
            }
        }
        self.toasts.ticked_entries = self.toasts.entries.len();
        if self.toasts.entries.is_empty() {
            self.toasts.focus_after_modal = None;
            return (None, visible && dirty);
        }
        let (paused, changed) = self.place_toast_stack(scene, scale, visible, interactive, pointer);
        dirty |= changed;
        let next = self
            .toasts
            .entries
            .iter_mut()
            .filter_map(|entry| {
                let pause = paused && scene.widget_clip(entry.nodes.root).is_some();
                entry.timer.as_mut()?.schedule(now, pause)
            })
            .min();
        // A hidden window catches up on elapsed time on its next visible tick;
        // it never wakes the desktop just to redraw a notification.
        (next.filter(|_| visible), visible && dirty)
    }

    /// Reposition the ticked stack without advancing timers or resampling hover.
    pub(crate) fn reflow_toasts(&mut self, scene: &mut Scene, scale: f64, visible: bool) -> bool {
        let show = visible && scene.modal_root().is_none();
        self.toasts.ticked_entries != 0
            && self.place_toasts(scene, scale, show, self.toasts.expanded)
    }

    fn place_toast_stack(
        &mut self,
        scene: &mut Scene,
        scale: f64,
        visible: bool,
        interactive: bool,
        pointer: Option<PointPx>,
    ) -> (bool, bool) {
        let restore = if interactive {
            self.toasts
                .focus_after_modal
                .take()
                .and_then(|(node, version)| {
                    (scene.focus().is_none()
                        && scene.focus_version() == version
                        && self.accepts_input_owner(scene, node)
                        && self
                            .toasts
                            .entries
                            .iter()
                            .rev()
                            .take(VISIBLE)
                            .any(|entry| entry.nodes.buttons().any(|button| button == node)))
                    .then_some(node)
                })
        } else {
            None
        };
        let expanded =
            interactive && (restore.is_some() || self.toasts.interacting(scene, pointer));
        self.toasts.expanded = expanded;
        let mut dirty = self.reflow_toasts(scene, scale, visible);
        if let Some(node) = restore {
            let _ = scene.set_focus(Some(node));
        }
        // Recheck after the stack has moved or become visible.
        let over = interactive && self.toasts.interacting(scene, pointer);
        if over != expanded {
            self.toasts.expanded = over;
            dirty |= self.reflow_toasts(scene, scale, visible);
        }
        (over, dirty)
    }

    fn place_toasts(&mut self, scene: &mut Scene, scale: f64, show: bool, expanded: bool) -> bool {
        let viewport = scene.widget_viewport();
        let place = show
            .then(|| Placement::new(viewport, scale, self.theme, self.toasts.position))
            .flatten();
        let mut dirty = false;
        let mut offset = 0;
        let entries = &self.toasts.entries[..self.toasts.ticked_entries];
        // A closed stack uses the front card's height, so only edges peek out.
        let front = entries.last().map(|entry| &entry.nodes);
        scene.reflow(|scene| {
            for (depth, entry) in entries.iter().rev().enumerate() {
                let nodes = &entry.nodes;
                let Some(placement) = place.filter(|_| depth < VISIBLE) else {
                    dirty |= set_visible(scene, nodes.root, false);
                    continue;
                };
                let leads = expanded || depth == 0;
                let height = placement.height(if expanded {
                    nodes
                } else {
                    front.expect("front card")
                });
                let depth = depth as i64;
                let distance = if expanded {
                    offset
                } else {
                    depth * placement.peek
                };
                let inset = if expanded { 0 } else { depth * placement.inset };
                offset += height + placement.gap;
                let Some(card) = placement.card(distance, height, inset) else {
                    dirty |= set_visible(scene, nodes.root, false);
                    continue;
                };
                dirty |= set_bounds(scene, nodes.root, card);
                let inner = inset_rect(card, placement.border);
                dirty |= set_bounds(scene, nodes.body, inner);
                for node in [
                    Some(nodes.title),
                    nodes.description,
                    Some(nodes.close),
                    nodes.action.map(|(button, _)| button),
                ]
                .into_iter()
                .flatten()
                {
                    dirty |= set_visible(scene, node, leads);
                }
                if leads {
                    dirty |= placement.content(scene, nodes, inner);
                }
                dirty |= set_visible(scene, nodes.root, true);
            }
        });
        if !show {
            return dirty;
        }
        // Render disabled actions with the same guards used for activation.
        let count = self.toasts.ticked_entries;
        for index in (count.saturating_sub(VISIBLE)..count).rev() {
            let Some((node, text)) = self.toasts.entries[index].nodes.action else {
                continue;
            };
            let Some(button) = self.custom_widget::<ToastButton>(scene, node) else {
                continue;
            };
            let enabled = self.toast_button_allowed(scene, node);
            if enabled != button.enabled {
                self.edit_custom::<ToastButton, _>(scene, node, |button| {
                    button.enabled = enabled;
                    if !enabled {
                        button.reset();
                    }
                });
                if enabled {
                    self.text_roles.remove(&text);
                } else {
                    self.text_roles.insert(text, TextRole::Hint);
                }
                scene.invalidate_content(text);
                dirty = true;
            }
        }
        dirty
    }

    pub(in crate::widgets) fn toast_button_allowed(&self, scene: &Scene, node: NodeId) -> bool {
        self.toasts.entries.is_empty()
            || self
                .custom_widget::<ToastButton>(scene, node)
                .and_then(|button| button.action)
                .is_none_or(|id| {
                    self.control_node(id)
                        .is_some_and(|source| self.accepts_input_owner(scene, source))
                })
    }

    pub(in crate::widgets) fn toast_escape(&mut self, scene: &mut Scene) -> bool {
        let Some(focus) = scene.focus().filter(|_| scene.modal_root().is_none()) else {
            return false;
        };
        let Some(index) = self
            .toasts
            .entries
            .iter()
            .position(|entry| entry.nodes.buttons().any(|button| button == focus))
        else {
            return false;
        };
        self.remove_toast(scene, index);
        true
    }

    pub(in crate::widgets) fn toast_button_message(
        &mut self,
        scene: &mut Scene,
        message: Option<WidgetMessage>,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let Some(WidgetMessage::Custom { node, .. }) = message else {
            return Ok(message);
        };
        let Some(button) = self.custom_widget::<ToastButton>(scene, node) else {
            return Ok(message);
        };
        if !scene.is_input_visible(node)
            || scene.modal_root().is_some()
            || !self.toast_button_allowed(scene, node)
        {
            return Ok(None);
        }
        let Some(index) = self
            .toasts
            .entries
            .iter()
            .position(|entry| entry.nodes.buttons().any(|button| button == node))
        else {
            return Ok(None);
        };
        let event = if let Some(control) = button.action {
            let event = self.perform(scene, control, ControlAction::Activate)?;
            if event.change != ControlChange::Activated {
                return Ok(None);
            }
            Some(event)
        } else {
            None
        };
        self.remove_toast(scene, index);
        event
            .map(|event| self.control_message(scene, event))
            .transpose()
            .map(Option::flatten)
    }

    #[cfg(feature = "accessibility")]
    pub(in crate::widgets) fn toast_ax_decorative(&self, node: NodeId) -> bool {
        self.toasts.entries.iter().any(|entry| {
            let nodes = &entry.nodes;
            node == nodes.title
                || Some(node) == nodes.description
                || nodes.action.is_some_and(|(_, text)| node == text)
        })
    }

    #[cfg(feature = "accessibility")]
    pub(in crate::widgets) fn toast_ax_status(&self, node: NodeId) -> Option<accesskit::Node> {
        let nodes = &self
            .toasts
            .entries
            .iter()
            .find(|entry| entry.nodes.root == node)?
            .nodes;
        let Widget::Status { label, kind } = self.by_node.get(&nodes.title)? else {
            return None;
        };
        let mut status = accesskit::Node::new(accesskit::Role::Status);
        status.set_label(label.as_str());
        if let Some(Widget::Label { text }) =
            nodes.description.and_then(|node| self.by_node.get(&node))
        {
            status.set_description(text.as_str());
        }
        status.set_live(if *kind == StatusKind::Error {
            accesskit::Live::Assertive
        } else {
            accesskit::Live::Polite
        });
        Some(status)
    }
}

impl Toasts {
    fn interacting(&self, scene: &Scene, pointer: Option<PointPx>) -> bool {
        self.entries.iter().any(|entry| {
            entry
                .nodes
                .buttons()
                .any(|button| Some(button) == scene.focus())
        }) || pointer.is_some_and(|point| {
            self.entries
                .iter()
                .rev()
                .take(VISIBLE)
                .filter_map(|entry| scene.widget_clip(entry.nodes.root))
                .reduce(RectPx::union)
                .is_some_and(|stack| stack.contains(point))
        })
    }
}

fn insert(
    scene: &mut Scene,
    parent: Option<NodeId>,
    fill: Rgba,
    visible: bool,
    hit_testable: bool,
    focusable: bool,
) -> Result<NodeId, SceneError> {
    scene.insert(NodeSpec {
        parent,
        bounds: EMPTY,
        fill,
        visible,
        hit_testable,
        focusable,
    })
}

fn set_bounds(scene: &mut Scene, node: NodeId, bounds: RectPx) -> bool {
    scene.widget_bounds(node) != Some(bounds) && scene.set_bounds(node, bounds).is_ok()
}

fn set_visible(scene: &mut Scene, node: NodeId, visible: bool) -> bool {
    scene
        .widget_spec(node)
        .is_some_and(|spec| spec.visible != visible)
        && scene.set_visible(node, visible).is_ok()
}

fn inset_rect(rect: RectPx, inset: i64) -> RectPx {
    let x = inset.min((i64::from(rect.right) - i64::from(rect.left) - 1).max(0) / 2) as i32;
    let y = inset.min((i64::from(rect.bottom) - i64::from(rect.top) - 1).max(0) / 2) as i32;
    RectPx {
        left: rect.left + x,
        top: rect.top + y,
        right: rect.right - x,
        bottom: rect.bottom - y,
    }
}

#[derive(Clone, Copy)]
struct Placement {
    area: RectPx,
    position: ToastPosition,
    width: i64,
    line: i64,
    pad: i64,
    border: i64,
    gap: i64,
    peek: i64,
    inset: i64,
    close_width: i64,
}

impl Placement {
    fn new(viewport: RectPx, scale: f64, theme: Theme, position: ToastPosition) -> Option<Self> {
        viewport.intersect(viewport)?;
        let pixels = |logical| physical(logical, scale);
        let area = inset_rect(viewport, pixels(16));
        let width = i64::from(area.right) - i64::from(area.left);
        let window = i64::from(viewport.right) - i64::from(viewport.left);
        Some(Self {
            area,
            position,
            width: if window < pixels(480) {
                width
            } else {
                width.min(pixels(360))
            },
            line: pixels(u32::from(theme.font_size) * 3 / 2 + 4),
            pad: pixels(4),
            border: pixels(1),
            gap: pixels(8),
            peek: pixels(10),
            inset: pixels(12),
            close_width: pixels(24),
        })
    }

    fn height(self, nodes: &CardNodes) -> i64 {
        self.line * (1 + i64::from(nodes.description.is_some()) + i64::from(nodes.action.is_some()))
            + (self.border + self.pad) * 2
    }

    fn card(self, distance: i64, height: i64, inset: i64) -> Option<RectPx> {
        let inset = inset.min((self.width - 1) / 2);
        let left = i64::from(self.area.left);
        let right = i64::from(self.area.right);
        let x = match self.position {
            ToastPosition::TopLeft | ToastPosition::BottomLeft => left,
            ToastPosition::TopCenter | ToastPosition::BottomCenter => {
                left + (right - left - self.width) / 2
            }
            ToastPosition::TopRight | ToastPosition::BottomRight => right - self.width,
        };
        let top = i64::from(self.area.top);
        let bottom = i64::from(self.area.bottom);
        let (y, end) = if self.position.top() {
            (
                (top + distance).min(bottom),
                (top + distance + height).min(bottom),
            )
        } else {
            (
                (bottom - distance - height).max(top),
                (bottom - distance).max(top),
            )
        };
        (y < end).then_some(RectPx {
            left: (x + inset) as i32,
            top: y as i32,
            right: (x + self.width - inset) as i32,
            bottom: end as i32,
        })
    }

    fn content(self, scene: &mut Scene, nodes: &CardNodes, inner: RectPx) -> bool {
        let content = inset_rect(inner, self.pad);
        let first = row(content, 0, self.line);
        let width = i64::from(first.right) - i64::from(first.left);
        let split = (i64::from(first.right) - self.close_width.min(width / 3)) as i32;
        let mut dirty = set_bounds(
            scene,
            nodes.title,
            RectPx {
                right: split,
                ..first
            },
        );
        dirty |= set_bounds(
            scene,
            nodes.close,
            RectPx {
                left: split,
                ..first
            },
        );
        if let Some(node) = nodes.description {
            dirty |= set_bounds(scene, node, row(content, 1, self.line));
        }
        if let Some((button, text)) = nodes.action {
            let rect = row(
                content,
                1 + i64::from(nodes.description.is_some()),
                self.line,
            );
            dirty |= set_bounds(scene, button, rect);
            dirty |= set_bounds(scene, text, rect);
        }
        dirty
    }
}

fn row(area: RectPx, index: i64, line: i64) -> RectPx {
    let edge = |row: i64| (i64::from(area.top) + row * line).min(i64::from(area.bottom)) as i32;
    RectPx {
        top: edge(index),
        bottom: edge(index + 1),
        ..area
    }
}

struct ToastButton {
    theme: Theme,
    label: String,
    action: Option<ControlId>,
    enabled: bool,
    pointer_pressed: bool,
    key: Option<Key>,
}

impl ToastButton {
    fn new(theme: Theme, label: String, action: Option<ControlId>) -> Self {
        Self {
            theme,
            label,
            action,
            enabled: true,
            pointer_pressed: false,
            key: None,
        }
    }

    fn reset(&mut self) {
        self.pointer_pressed = false;
        self.key = None;
    }
}

impl CustomWidget for ToastButton {
    fn paint(&self, paint: &mut CustomPaint<'_, '_>) {
        let rect = paint.bounds();
        let ink = if self.enabled {
            self.theme.text
        } else {
            self.theme.muted_text
        };
        let fill = if !self.enabled {
            self.theme.disabled
        } else if self.pointer_pressed || self.key.is_some() {
            self.theme.track
        } else {
            self.theme.surface
        };
        paint.fill(rect, fill);
        if self.action.is_none() {
            let unit = physical(1, paint.scale());
            let x = (i64::from(rect.left) + i64::from(rect.right)) / 2;
            let y = (i64::from(rect.top) + i64::from(rect.bottom)) / 2;
            for i in -2..=2 {
                for j in [i, -i] {
                    let left = x + i * unit;
                    let top = y + j * unit;
                    if let (Ok(left), Ok(top), Ok(right), Ok(bottom)) = (
                        left.try_into(),
                        top.try_into(),
                        (left + unit).try_into(),
                        (top + unit).try_into(),
                    ) {
                        paint.fill(
                            RectPx {
                                left,
                                top,
                                right,
                                bottom,
                            },
                            ink,
                        );
                    }
                }
            }
        }
    }

    fn event(&mut self, event: CustomEvent) -> CustomResponse {
        const ACTIVATE: CustomResponse = CustomResponse::Emit {
            code: 0,
            changed: true,
        };
        match event {
            CustomEvent::FocusLost if self.key.take().is_some() => CustomResponse::Changed,
            CustomEvent::CaptureLost if std::mem::take(&mut self.pointer_pressed) => {
                CustomResponse::Changed
            }
            CustomEvent::Accessibility(CustomAction::Activate) => ACTIVATE,
            CustomEvent::Input(input) => match input.input {
                Input::PointerButton {
                    button: PointerButton::Primary,
                    phase: Phase::Pressed,
                } if input.hit && input.captured => {
                    self.pointer_pressed = true;
                    CustomResponse::Changed
                }
                Input::PointerButton {
                    button: PointerButton::Primary,
                    phase: Phase::Released,
                } if std::mem::take(&mut self.pointer_pressed) => {
                    if input.hit && input.captured {
                        ACTIVATE
                    } else {
                        CustomResponse::Changed
                    }
                }
                Input::Key {
                    key: key @ (Key::Enter | Key::Space),
                    phase: Phase::Pressed,
                } if input.focused && self.key.is_none() => {
                    self.key = Some(key);
                    CustomResponse::Changed
                }
                Input::Key {
                    key: key @ (Key::Enter | Key::Space),
                    phase: Phase::Released,
                } if input.focused && self.key == Some(key) => {
                    self.key = None;
                    ACTIVATE
                }
                _ => CustomResponse::Ignored,
            },
            _ => CustomResponse::Ignored,
        }
    }

    fn accessibility(&self) -> Option<CustomAccessibility<'_>> {
        Some(CustomAccessibility {
            name: &self.label,
            role: CustomRole::Button,
        })
    }
}

#[cfg(test)]
mod tests;
