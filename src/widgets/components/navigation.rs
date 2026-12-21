//! Retained navigation composed from ordinary scene nodes and widgets.
//!
//! Navigation requests do not change application state. Apply them in the app,
//! then update the presentation. Include the supplied layout in the window's
//! measured layout; the scene parent, if any, must cover the arranged children.
//!
//! A sidebar can use a column of links or app-styled buttons, with icons and
//! adjacent badge labels. Radio, tab, or segment controls are alternatives when
//! immediate registry-owned selection is wanted. A row of independent
//! [`Widgets::bind_menu_button`] bindings supplies top-level menu triggers, but
//! those bindings alone do not give the row a menu-bar accessibility role or
//! coordinate hover and arrow-key switching across menus.

use std::{cmp::Ordering, collections::HashSet};

use crate::{
    controls::{
        ButtonStyle, ControlAction, ControlChange, ControlError, ControlId, ControlKind,
        ControlSpec,
    },
    layout::{LayoutNode, LogicalSize, StripAxis},
    scene::{NodeId, NodeSpec, RectPx, Rgba, Scene, SceneError},
    widgets::{
        Icon, IconStyle, LabelAlign, LabelFormat, LabelLayout, StatusKind, TextRole, Widget,
        WidgetError, WidgetEvent, Widgets,
    },
};

const GAP: u32 = 4;
const ICON_SIDE: u16 = 12;
const MAX_SIBLINGS: usize = 5;
type Leaf = LayoutNode<'static>;

/// An ancestor of the current breadcrumb. The preferred width includes icon
/// and label padding, but not the chevron separator.
#[derive(Clone, Copy, Debug)]
pub struct BreadcrumbItem<'a> {
    pub control: ControlId,
    pub label: &'a str,
    pub width: u32,
    pub icon: Option<IconStyle>,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreadcrumbAction {
    Navigate(ControlId),
}

/// A fixed-depth path with links for ancestors and a passive final label.
/// The app can relabel the links and current label using ordinary widget APIs.
/// The composed layout wraps whole parts (including their leading chevrons).
pub struct Breadcrumb {
    ancestors: Vec<(NodeId, ControlId)>,
    parts: Vec<Vec<Leaf>>,
    current_node: NodeId,
}

impl Breadcrumb {
    pub fn mount(
        scene: &mut Scene,
        widgets: &mut Widgets,
        parent: Option<NodeId>,
        ancestors: &[BreadcrumbItem<'_>],
        current: &str,
        current_width: u32,
    ) -> Result<Self, WidgetError> {
        check_ids(widgets, ancestors.iter().map(|item| item.control))?;
        Widgets::check_label(current)?;
        for item in ancestors {
            Widgets::check_label(item.label)?;
            if item.icon.is_some_and(|icon| icon.side == 0) {
                return Err(WidgetError::InvalidImage);
            }
        }
        let height = control_height(widgets);
        let mut links = Vec::with_capacity(ancestors.len());
        let mut parts = Vec::with_capacity(ancestors.len() + 1);
        for (index, item) in ancestors.iter().enumerate() {
            let mut leaves = breadcrumb_prefix(scene, widgets, parent, index, height)?;
            let node = control(
                scene,
                widgets,
                parent,
                item.control,
                ControlKind::Link,
                item.label,
                item.enabled,
            )?;
            widgets.set_icon(scene, node, item.icon)?;
            leaves.push(leaf(node, item.width, height));
            parts.push(leaves);
            links.push((node, item.control));
        }
        let mut leaves = breadcrumb_prefix(scene, widgets, parent, ancestors.len(), height)?;
        let current_node = label(scene, widgets, parent, current)?;
        leaves.push(leaf(current_node, current_width, height));
        parts.push(leaves);
        Ok(Self {
            ancestors: links,
            parts,
            current_node,
        })
    }

    pub fn current_node(&self) -> NodeId {
        self.current_node
    }

    pub fn action(&self, event: WidgetEvent) -> Option<BreadcrumbAction> {
        (event.change == ControlChange::LinkRequested
            && self.ancestors.contains(&(event.node, event.control)))
        .then_some(BreadcrumbAction::Navigate(event.control))
    }

    /// Pass the layout to an enclosing layout or directly to measurement.
    pub fn with_layout<R>(&self, use_layout: impl FnOnce(LayoutNode<'_>) -> R) -> R {
        let children: Vec<_> = self
            .parts
            .iter()
            .map(|children| LayoutNode::Row { children, gap: 0 })
            .collect();
        use_layout(LayoutNode::Flow {
            children: &children,
            column_gap: GAP,
            row_gap: GAP,
        })
    }
}

fn breadcrumb_prefix(
    scene: &mut Scene,
    widgets: &mut Widgets,
    parent: Option<NodeId>,
    index: usize,
    height: u32,
) -> Result<Vec<Leaf>, WidgetError> {
    let mut leaves = Vec::with_capacity(2);
    if index != 0 {
        let separator = label(scene, widgets, parent, "")?;
        widgets.set_icon(
            scene,
            separator,
            Some(icon("chevron-right", Some(widgets.theme.muted_text))),
        )?;
        leaves.push(leaf(
            separator,
            u32::from(ICON_SIDE) + 2 * padding(widgets),
            height,
        ));
    }
    Ok(leaves)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaginationMode {
    /// First, last, and a moving window of pages. Siblings are capped at five.
    Numbered { siblings: usize },
    /// Previous, a passive page/count label, and next.
    Simple,
}

impl PaginationMode {
    /// IDs needed by [`Pagination::mount`], in previous, next, then numbered
    /// slot order. An empty or single-page dataset needs none.
    pub fn control_count(self, page_count: usize) -> usize {
        if page_count <= 1 {
            return 0;
        }
        match self {
            Self::Simple => 2,
            Self::Numbered { siblings } => 2 + page_count.min(2 * siblings.min(MAX_SIBLINGS) + 5),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaginationAction {
    /// A zero-based page index requested by the user.
    SelectPage(usize),
}

#[derive(Clone, Copy)]
struct Button {
    node: NodeId,
    id: ControlId,
}

impl Button {
    fn matches(self, event: WidgetEvent) -> bool {
        event.node == self.node && event.control == self.id
    }
}

struct PageSlot {
    button: Button,
    passive: NodeId,
    layers: [Leaf; 2],
    item: Option<PageItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PageItem {
    Page(usize),
    Current(usize),
    Gap,
}

/// Pagination for a fixed page count and mode, with bounded reusable slots.
/// Labels show one-based numbers. Updating the displayed page does not
/// generate a navigation request or require remeasuring the layout.
pub struct Pagination {
    registry: u64,
    page_count: usize,
    mode: PaginationMode,
    current: Option<usize>,
    edges: Option<(Button, Button)>,
    slots: Vec<PageSlot>,
    summary: Option<Leaf>,
    edge_size: LogicalSize,
}

impl Pagination {
    /// The provided IDs are reserved for this component. Numbered IDs belong
    /// to slots, not page indices; handle events with [`Self::action`] before
    /// changing the displayed page. No nodes are mounted for counts 0 or 1.
    pub fn mount(
        scene: &mut Scene,
        widgets: &mut Widgets,
        parent: Option<NodeId>,
        page_count: usize,
        current: usize,
        mode: PaginationMode,
        ids: &[ControlId],
    ) -> Result<Self, WidgetError> {
        if ids.len() != mode.control_count(page_count) {
            return Err(WidgetError::InvalidPages);
        }
        check_ids(widgets, ids.iter().copied())?;
        let mut pagination = Self {
            registry: widgets.registry_id,
            page_count,
            mode,
            current: None,
            edges: None,
            slots: Vec::new(),
            summary: None,
            edge_size: LogicalSize {
                width: label_width(widgets, 8),
                height: control_height(widgets),
            },
        };
        if let [prev, next, slots @ ..] = ids {
            let previous = page_button(scene, widgets, parent, *prev, "Previous")?;
            let digits = page_count.ilog10() + 1;
            let width = label_width(widgets, digits);
            let height = control_height(widgets);
            if mode == PaginationMode::Simple {
                let node = label(scene, widgets, parent, "")?;
                center_label(scene, widgets, node)?;
                pagination.summary = Some(leaf(node, label_width(widgets, 2 * digits + 3), height));
            }
            for &id in slots {
                let button = page_button(scene, widgets, parent, id, "")?;
                let passive = label(scene, widgets, parent, "")?;
                center_label(scene, widgets, passive)?;
                pagination.slots.push(PageSlot {
                    button,
                    passive,
                    layers: [
                        leaf(button.node, width, height),
                        leaf(passive, width, height),
                    ],
                    item: None,
                });
            }
            let next = page_button(scene, widgets, parent, *next, "Next")?;
            pagination.edges = Some((previous, next));
        }
        pagination.set_current(scene, widgets, current)?;
        Ok(pagination)
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// Present an app-selected page. Values beyond the end display the last
    /// page; an empty dataset has no current page.
    pub fn set_current(
        &mut self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        current: usize,
    ) -> Result<(), WidgetError> {
        check_nodes(
            scene,
            widgets,
            self.registry,
            self.edges
                .into_iter()
                .flat_map(|(prev, next)| [prev.node, next.node])
                .chain(
                    self.slots
                        .iter()
                        .flat_map(|slot| [slot.button.node, slot.passive]),
                )
                .chain(self.summary.iter().map(leaf_id)),
        )?;
        let current = self.page_count.checked_sub(1).map(|last| current.min(last));
        if self.current == current {
            return Ok(());
        }
        if let (Some(current), Some((prev, next))) = (current, self.edges) {
            let focus = scene.focus();
            let modal_return = scene.modal_return_focus();
            let page_for = |node| {
                self.slots.iter().find_map(|slot| match slot.item {
                    Some(PageItem::Page(page)) if node == slot.button.node => Some(page),
                    _ => None,
                })
            };
            let focused_page = focus.and_then(page_for);
            let modal_page = modal_return.and_then(page_for);
            let last = self.page_count - 1;
            #[cfg(feature = "accessibility")]
            if let PaginationMode::Numbered { siblings } = self.mode {
                // Retire queued actions before publishing any new slot bindings.
                for (slot, item) in
                    self.slots
                        .iter()
                        .zip(page_items(current, self.page_count, siblings))
                {
                    if matches!(item, PageItem::Page(_))
                        && slot.item.is_some()
                        && slot.item != Some(item)
                    {
                        widgets.renew_accessible_identity(slot.button.node)?;
                    }
                }
            }
            set_enabled(scene, widgets, prev, current > 0)?;
            set_enabled(scene, widgets, next, current < last)?;
            if let Some(summary) = &self.summary {
                widgets.set_label(
                    scene,
                    leaf_id(summary),
                    format!("{} / {}", current + 1, self.page_count),
                )?;
            } else if let PaginationMode::Numbered { siblings } = self.mode {
                for (slot, item) in
                    self.slots
                        .iter_mut()
                        .zip(page_items(current, self.page_count, siblings))
                {
                    slot.update(scene, widgets, item)?;
                }
            }
            let numbered = self.slots.iter().filter_map(|slot| match slot.item {
                Some(PageItem::Page(page)) => Some((page, slot.button.node)),
                _ => None,
            });
            let same_page = |page| {
                numbered
                    .clone()
                    .find_map(|(candidate, node)| (page == Some(candidate)).then_some(node))
            };
            let edge = if current < last { next.node } else { prev.node };
            let candidates = |page, from| {
                let same = same_page(page);
                same.into_iter().chain([edge]).chain(
                    numbered
                        .clone()
                        .map(|(_, node)| node)
                        .filter(move |&node| Some(node) != from && Some(node) != same),
                )
            };
            // Recycled slots must not inherit live or suspended focus. Keep
            // the logical page first, then try the preferred edge and visible pages.
            if scene.focus().is_none()
                && (focused_page.is_some() || focus == Some(prev.node) || focus == Some(next.node))
            {
                for target in candidates(focused_page, focus) {
                    if widgets.focus_widget(scene, Some(target)).is_ok() {
                        break;
                    }
                }
            }
            if let Some(from) = modal_return
                && ((modal_page.is_some() && same_page(modal_page) != Some(from))
                    || (from == prev.node && current == 0)
                    || (from == next.node && current == last))
            {
                // The active modal prevents live focus on these nodes; test
                // what will be eligible when that scope closes instead.
                let target = candidates(modal_page, Some(from)).find(|&node| {
                    scene.widget_spec(node).is_some_and(|spec| spec.focusable)
                        && scene.widget_clip(node).is_some()
                        && widgets.accepts_input_owner(scene, node)
                });
                scene.rebind_modal_return_focus(from, target);
                widgets.refresh_modal_restore(scene);
            }
        }
        self.current = current;
        Ok(())
    }

    pub fn action(&self, event: WidgetEvent) -> Option<PaginationAction> {
        if event.change != ControlChange::Activated {
            return None;
        }
        let current = self.current?;
        let (prev, next) = self.edges?;
        let target = if prev.matches(event) && current > 0 {
            current - 1
        } else if next.matches(event) && current < self.page_count - 1 {
            current + 1
        } else {
            self.slots.iter().find_map(|slot| match slot.item {
                Some(PageItem::Page(page)) if slot.button.matches(event) => Some(page),
                _ => None,
            })?
        };
        Some(PaginationAction::SelectPage(target))
    }

    pub fn with_layout<R>(&self, use_layout: impl FnOnce(LayoutNode<'_>) -> R) -> R {
        let mut children = Vec::new();
        if let Some((prev, next)) = self.edges {
            let LogicalSize { width, height } = self.edge_size;
            children.push(leaf(prev.node, width, height));
            if let Some(summary) = &self.summary {
                children.push(copy_leaf(summary));
            }
            children.extend(self.slots.iter().map(|slot| LayoutNode::Layer {
                children: &slot.layers,
            }));
            children.push(leaf(next.node, width, height));
        }
        use_layout(LayoutNode::Row {
            children: &children,
            gap: GAP,
        })
    }
}

impl PageSlot {
    fn update(
        &mut self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        item: PageItem,
    ) -> Result<(), WidgetError> {
        if self.item == Some(item) {
            return Ok(());
        }
        // Cancel captured input before a physical button starts representing
        // a different page, even when the button remains visible.
        set_enabled(scene, widgets, self.button, false)?;
        let interactive = match item {
            PageItem::Page(page) => {
                widgets.set_label(scene, self.button.node, (page + 1).to_string())?;
                #[cfg(feature = "accessibility")]
                widgets.set_accessible_name(
                    scene,
                    self.button.node,
                    format!("Page {}", page + 1),
                )?;
                true
            }
            PageItem::Current(page) => {
                widgets.set_label(scene, self.passive, (page + 1).to_string())?;
                widgets.set_text_role(scene, self.passive, TextRole::Heading)?;
                #[cfg(feature = "accessibility")]
                widgets.set_accessible_name(
                    scene,
                    self.passive,
                    format!("Current page {}", page + 1),
                )?;
                false
            }
            PageItem::Gap => {
                widgets.set_label(scene, self.passive, "…".into())?;
                widgets.set_text_role(scene, self.passive, TextRole::Hint)?;
                #[cfg(feature = "accessibility")]
                widgets.set_accessible_name(scene, self.passive, "Pages omitted".into())?;
                false
            }
        };
        scene.set_visible(self.passive, !interactive)?;
        scene.set_visible(self.button.node, interactive)?;
        set_enabled(scene, widgets, self.button, interactive)?;
        self.item = Some(item);
        Ok(())
    }
}

fn page_items(current: usize, count: usize, siblings: usize) -> impl Iterator<Item = PageItem> {
    let siblings = siblings.min(MAX_SIBLINGS);
    let slots = 2 * siblings + 5;
    (0..count.min(slots)).map(move |slot| {
        let page = if count <= slots {
            slot
        } else if slot == 0 {
            0
        } else if slot == slots - 1 {
            count - 1
        } else if current < siblings + 3 {
            if slot == slots - 2 {
                return PageItem::Gap;
            }
            slot
        } else if slot == 1 {
            return PageItem::Gap;
        } else if count - current <= siblings + 3 {
            count - slots + slot
        } else if slot == slots - 2 {
            return PageItem::Gap;
        } else {
            current - siblings + (slot - 2)
        };
        if page == current {
            PageItem::Current(page)
        } else {
            PageItem::Page(page)
        }
    })
}

/// A passive step. Width includes the title, marker, and text padding.
#[derive(Clone, Copy, Debug)]
pub struct StepItem<'a> {
    pub title: &'a str,
    pub description: Option<&'a str>,
    pub icon: Option<IconStyle>,
    pub width: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepState {
    Done,
    Current,
    Upcoming,
    Failed,
}

struct Step {
    node: NodeId,
    #[cfg(feature = "accessibility")]
    title: String,
    icon: Option<IconStyle>,
    content: Vec<Leaf>,
    connector: Option<Leaf>,
    state: Option<StepState>,
}

/// A passive, horizontal or vertical step indicator. The app supplies the
/// zero-based current index; an index past the end completes all nonfailed steps.
pub struct Steps {
    registry: u64,
    steps: Vec<Step>,
    axis: StripAxis,
}

impl Steps {
    pub fn mount(
        scene: &mut Scene,
        widgets: &mut Widgets,
        parent: Option<NodeId>,
        axis: StripAxis,
        items: &[StepItem<'_>],
        current: usize,
        failed: &[usize],
    ) -> Result<Self, WidgetError> {
        let titles = items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let title = format!("{}. {}", index + 1, item.title);
                Widgets::check_label(&title)?;
                #[cfg(feature = "accessibility")]
                Widgets::check_label(&step_name(&title, StepState::Upcoming))?;
                if let Some(description) = item.description {
                    Widgets::check_label(description)?;
                }
                if item.icon.is_some_and(|icon| icon.side == 0) {
                    return Err(WidgetError::InvalidImage);
                }
                Ok(title)
            })
            .collect::<Result<Vec<_>, WidgetError>>()?;
        let height = control_height(widgets);
        let mut steps = Vec::with_capacity(items.len());
        for (index, (item, title)) in items.iter().zip(titles).enumerate() {
            let connector = if index == 0 {
                None
            } else if axis == StripAxis::Horizontal {
                let node = bind(scene, widgets, parent, false, Widget::Separator)?;
                Some(leaf(
                    node,
                    2 * ICON_SIDE as u32 + 2 * padding(widgets),
                    height,
                ))
            } else {
                let node = label(scene, widgets, parent, "")?;
                widgets.set_icon(
                    scene,
                    node,
                    Some(IconStyle {
                        icon: Icon::from_rows([0x0180; 16]),
                        side: ICON_SIDE,
                        tint: Some(widgets.theme.track),
                    }),
                )?;
                Some(leaf(
                    node,
                    u32::from(ICON_SIDE) + 2 * padding(widgets),
                    u32::from(ICON_SIDE),
                ))
            };
            let node = bind(
                scene,
                widgets,
                parent,
                false,
                Widget::Status {
                    label: title.clone(),
                    kind: StatusKind::Info,
                },
            )?;
            let mut content = vec![leaf(node, item.width, height)];
            if let Some(description) = item.description {
                let node = label(scene, widgets, parent, description)?;
                widgets.set_text_role(scene, node, TextRole::Hint)?;
                content.push(leaf(node, item.width, height));
            }
            steps.push(Step {
                node,
                #[cfg(feature = "accessibility")]
                title,
                icon: item.icon,
                content,
                connector,
                state: None,
            });
        }
        let mut steps = Self {
            registry: widgets.registry_id,
            steps,
            axis,
        };
        steps.set_progress(scene, widgets, current, failed)?;
        Ok(steps)
    }

    /// Present the app's progress. Failure overrides the ordinal state.
    /// Out-of-range failure indices are ignored.
    pub fn set_progress(
        &mut self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        current: usize,
        failed: &[usize],
    ) -> Result<(), WidgetError> {
        check_nodes(
            scene,
            widgets,
            self.registry,
            self.steps
                .iter()
                .flat_map(|step| step.content.iter().chain(&step.connector))
                .map(leaf_id),
        )?;
        let failed: HashSet<_> = failed.iter().copied().collect();
        for (index, step) in self.steps.iter_mut().enumerate() {
            let state = if failed.contains(&index) {
                StepState::Failed
            } else {
                match index.cmp(&current) {
                    Ordering::Less => StepState::Done,
                    Ordering::Equal => StepState::Current,
                    Ordering::Greater => StepState::Upcoming,
                }
            };
            if step.state == Some(state) {
                continue;
            }
            let (kind, marker) = match state {
                StepState::Done => (StatusKind::Success, "check"),
                StepState::Current => (StatusKind::Warning, "chevron-right"),
                StepState::Upcoming => (StatusKind::Empty, "more"),
                StepState::Failed => (StatusKind::Error, "close"),
            };
            widgets.set_status(scene, step.node, kind)?;
            widgets.set_icon(
                scene,
                step.node,
                Some(step.icon.unwrap_or_else(|| icon(marker, None))),
            )?;
            widgets.set_text_role(
                scene,
                step.node,
                if state == StepState::Upcoming {
                    TextRole::Hint
                } else {
                    TextRole::Ui
                },
            )?;
            #[cfg(feature = "accessibility")]
            widgets.set_accessible_name(scene, step.node, step_name(&step.title, state))?;
            step.state = Some(state);
        }
        Ok(())
    }

    pub fn state(&self, index: usize) -> Option<StepState> {
        self.steps.get(index)?.state
    }

    pub fn with_layout<R>(&self, use_layout: impl FnOnce(LayoutNode<'_>) -> R) -> R {
        let mut children = Vec::new();
        if self.axis == StripAxis::Horizontal && !self.steps.is_empty() {
            // Connectors and titles share the first track; descriptions do
            // not affect their alignment, even when the layout shrinks.
            for step in &self.steps {
                children.extend(step.connector.iter().map(copy_leaf));
                children.push(copy_leaf(&step.content[0]));
            }
            let columns = children.len() as u32;
            if self.steps.iter().any(|step| step.content.len() > 1) {
                let empty_cell = || LayoutNode::Layer { children: &[] };
                for step in &self.steps {
                    if step.connector.is_some() {
                        children.push(empty_cell());
                    }
                    children.push(step.content.get(1).map_or_else(empty_cell, copy_leaf));
                }
            }
            return use_layout(LayoutNode::Grid {
                children: &children,
                columns,
                gap: GAP,
            });
        }
        for step in &self.steps {
            if let Some(connector) = &step.connector {
                children.push(LayoutNode::Flow {
                    children: std::slice::from_ref(connector),
                    column_gap: 0,
                    row_gap: 0,
                });
            }
            children.push(LayoutNode::Column {
                children: &step.content,
                gap: 0,
            });
        }
        use_layout(LayoutNode::Column {
            children: &children,
            gap: 2 * GAP,
        })
    }
}

#[cfg(feature = "accessibility")]
fn step_name(title: &str, state: StepState) -> String {
    let status = match state {
        StepState::Done => "done",
        StepState::Current => "current",
        StepState::Upcoming => "upcoming",
        StepState::Failed => "failed",
    };
    format!("{title}, {status}")
}

fn check_ids(
    widgets: &Widgets,
    ids: impl IntoIterator<Item = ControlId>,
) -> Result<(), WidgetError> {
    let mut used = HashSet::new();
    for id in ids {
        if widgets.state(id).is_some() || !used.insert(id) {
            return Err(ControlError::Duplicate { control: id }.into());
        }
    }
    Ok(())
}

fn check_nodes(
    scene: &Scene,
    widgets: &Widgets,
    registry: u64,
    nodes: impl IntoIterator<Item = NodeId>,
) -> Result<(), WidgetError> {
    for node in nodes {
        if registry != widgets.registry_id || widgets.widget(scene, node).is_none() {
            return Err(WidgetError::UnknownNode { node });
        }
    }
    Ok(())
}

fn control_height(widgets: &Widgets) -> u32 {
    u32::from(widgets.theme.font_size).max(u32::from(ICON_SIDE)) + 2 * padding(widgets)
}

fn padding(widgets: &Widgets) -> u32 {
    u32::from(widgets.theme.padding).max(3)
}

fn label_width(widgets: &Widgets, characters: u32) -> u32 {
    characters * (u32::from(widgets.theme.font_size) + 2) + 2 * padding(widgets)
}

fn leaf(node: NodeId, width: u32, height: u32) -> Leaf {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}

fn leaf_id(leaf: &Leaf) -> NodeId {
    let LayoutNode::Leaf { node, .. } = leaf else {
        unreachable!()
    };
    *node
}

fn copy_leaf<'a>(leaf: &Leaf) -> LayoutNode<'a> {
    let LayoutNode::Leaf { node, preferred } = leaf else {
        unreachable!()
    };
    LayoutNode::Leaf {
        node: *node,
        preferred: *preferred,
    }
}

fn bind(
    scene: &mut Scene,
    widgets: &mut Widgets,
    parent: Option<NodeId>,
    interactive: bool,
    widget: Widget,
) -> Result<NodeId, WidgetError> {
    let node = scene.insert(NodeSpec {
        parent,
        bounds: RectPx {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        fill: Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
        visible: true,
        hit_testable: interactive,
        focusable: interactive,
    })?;
    widgets.bind_managed(scene, node, widget)?;
    Ok(node)
}

fn control(
    scene: &mut Scene,
    widgets: &mut Widgets,
    parent: Option<NodeId>,
    id: ControlId,
    kind: ControlKind,
    label: &str,
    enabled: bool,
) -> Result<NodeId, WidgetError> {
    bind(
        scene,
        widgets,
        parent,
        true,
        Widget::Control {
            id,
            spec: ControlSpec { kind, enabled },
            label: label.into(),
            skin: None,
        },
    )
}

fn label(
    scene: &mut Scene,
    widgets: &mut Widgets,
    parent: Option<NodeId>,
    text: &str,
) -> Result<NodeId, WidgetError> {
    bind(
        scene,
        widgets,
        parent,
        false,
        Widget::Label { text: text.into() },
    )
}

fn center_label(scene: &mut Scene, widgets: &mut Widgets, node: NodeId) -> Result<(), WidgetError> {
    widgets.format_label(
        scene,
        node,
        LabelFormat {
            layout: LabelLayout {
                align: LabelAlign::Center,
                ..LabelLayout::default()
            },
            icon: None,
        },
    )
}

fn page_button(
    scene: &mut Scene,
    widgets: &mut Widgets,
    parent: Option<NodeId>,
    id: ControlId,
    label: &str,
) -> Result<Button, WidgetError> {
    let node = control(
        scene,
        widgets,
        parent,
        id,
        ControlKind::Button(ButtonStyle::Secondary),
        label,
        false,
    )?;
    Ok(Button { node, id })
}

fn set_enabled(
    scene: &mut Scene,
    widgets: &mut Widgets,
    button: Button,
    enabled: bool,
) -> Result<(), WidgetError> {
    let state = widgets
        .state(button.id)
        .ok_or(SceneError::UnknownNode { node: button.node })?;
    if state.enabled != enabled {
        widgets.perform(scene, button.id, ControlAction::SetEnabled(enabled))?;
    }
    Ok(())
}

fn icon(name: &str, tint: Option<Rgba>) -> IconStyle {
    IconStyle {
        icon: Icon::named(name).expect("built-in navigation icon"),
        side: ICON_SIDE,
        tint,
    }
}

#[cfg(test)]
mod tests;
