//! Retained tree, paint order, and input ownership for one window. No OS handles.

use std::{
    fmt,
    sync::atomic::{AtomicU64, Ordering},
};

use crate::node_map::NodeMap;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A live node identity belongs to exactly one scene; removed identities never recur.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(u64);

impl NodeId {
    // Retained nodes and AX aliases share the same non-recycled identity space.
    pub(crate) fn allocate_range(count: u64) -> Result<u64, SceneError> {
        // The Linux comparison also reserves bit 62 for AX text runs.
        let bits = if cfg!(all(
            target_os = "linux",
            feature = "linux-native-shell-experiment"
        )) {
            62
        } else {
            63
        };
        NEXT_ID
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |start| {
                start.checked_add(count).filter(|&end| end <= 1 << bits)
            })
            .map_err(|_| SceneError::IdsExhausted)
    }

    pub(crate) fn storage_key(self) -> u64 {
        self.0
    }
}

#[cfg(feature = "accessibility")]
impl NodeId {
    pub(crate) fn a11y_number(self) -> u64 {
        self.0
    }
    pub(crate) fn from_a11y_number(value: u64) -> Self {
        Self(value)
    }
}

/// Window-local, physical pixel edges. Right and bottom are exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RectPx {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl RectPx {
    fn checked(self) -> Result<Self, SceneError> {
        if self.left > self.right || self.top > self.bottom {
            return Err(SceneError::InvertedRect { rect: self });
        }
        Ok(self)
    }

    fn nonempty(self) -> Option<Self> {
        (self.left < self.right && self.top < self.bottom).then_some(self)
    }

    /// The shared pixels, or `None` if the rectangles touch only at an edge
    /// or either rectangle has no area.
    pub fn intersect(self, other: Self) -> Option<Self> {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
        .nonempty()
    }

    /// The bounding rectangle of two nonempty areas, not a disjoint region.
    /// Empty inputs still contribute their edge coordinates; use `Option`
    /// when accumulating damage that may be absent.
    pub fn union(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    pub fn contains(self, point: PointPx) -> bool {
        self.left <= point.x && point.x < self.right && self.top <= point.y && point.y < self.bottom
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PointPx {
    pub x: i32,
    pub y: i32,
}

/// Straight-alpha sRGB color, not a platform buffer word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
    pub alpha: u8,
}

/// Already arranged node. Child bounds are window-local, not parent-relative.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeSpec {
    pub parent: Option<NodeId>,
    pub bounds: RectPx,
    pub fill: Rgba,
    pub visible: bool,
    pub hit_testable: bool,
    pub focusable: bool,
}

/// An ordered rectangle fill, preclipped to the viewport and the ancestor chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FillRect {
    pub node: NodeId,
    /// Unclipped layout; sampling and content alignment use this rectangle.
    pub layout_bounds: RectPx,
    pub bounds: RectPx,
    pub color: Rgba,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusDirection {
    Forward,
    Backward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneError {
    InvertedRect { rect: RectPx },
    UnknownNode { node: NodeId },
    NotFocusable { node: NodeId },
    NotCapturable { node: NodeId },
    NotModalRoot { node: NodeId },
    IdsExhausted,
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for SceneError {}

struct Node {
    spec: NodeSpec,
    children: Vec<NodeId>,
}

struct Placed {
    fill: FillRect,
    hit_testable: bool,
    focusable: bool,
}

#[derive(Clone, Copy)]
struct ModalScope {
    root: NodeId,
    opener: Option<NodeId>,
    restore_focus: Option<NodeId>,
    restore_enabled: bool,
    restore_source: Option<NodeId>,
}

/// One window's arranged scene. Root and sibling order is insertion order. Parents
/// paint below descendants; later siblings cover previous sibling subtrees.
pub struct Scene {
    viewport: RectPx,
    roots: Vec<NodeId>,
    nodes: NodeMap<Node>,
    placed: Vec<Placed>,
    walk: Vec<(NodeId, RectPx)>,
    needs_rebuild: bool,
    damage: Option<RectPx>,
    #[cfg(feature = "widgets")]
    layout_pending: bool,
    focus: Option<NodeId>,
    #[cfg(feature = "widgets")]
    focus_version: u64,
    capture: Option<NodeId>,
    #[cfg(feature = "widgets")]
    capture_version: u64,
    modal: Option<ModalScope>,
    deferred_input_prune: Option<bool>,
}

impl Scene {
    pub fn new(viewport: RectPx) -> Result<Self, SceneError> {
        let viewport = viewport.checked()?;
        Ok(Self {
            viewport,
            roots: Vec::new(),
            nodes: NodeMap::new(),
            placed: Vec::new(),
            walk: Vec::new(),
            needs_rebuild: false,
            damage: viewport.nonempty(),
            #[cfg(feature = "widgets")]
            layout_pending: false,
            focus: None,
            #[cfg(feature = "widgets")]
            focus_version: 0,
            capture: None,
            #[cfg(feature = "widgets")]
            capture_version: 0,
            modal: None,
            deferred_input_prune: None,
        })
    }

    pub fn insert(&mut self, spec: NodeSpec) -> Result<NodeId, SceneError> {
        spec.bounds.checked()?;
        if let Some(parent) = spec.parent {
            self.node(parent)?;
        }
        let id = NodeId(NodeId::allocate_range(1)?);
        if let Some(parent) = spec.parent {
            self.nodes.get_mut(&parent).unwrap().children.push(id);
        } else {
            self.roots.push(id);
        }
        self.nodes.push(
            id,
            Node {
                spec,
                children: Vec::new(),
            },
        );
        self.invalidate(self.clipped(id));
        Ok(id)
    }

    /// Removes this node and its entire subtree.
    pub fn remove(&mut self, id: NodeId) -> Result<(), SceneError> {
        let parent = self.node(id)?.spec.parent;
        let old = self.clipped(id);
        let siblings = match parent {
            Some(parent) => &mut self.nodes.get_mut(&parent).unwrap().children,
            None => &mut self.roots,
        };
        siblings.retain(|sibling| *sibling != id);
        // Iteration avoids recursion on an agent-generated deep tree.
        let mut pending = vec![id];
        while let Some(id) = pending.pop() {
            pending.extend(self.nodes.remove(&id).unwrap().children);
        }
        self.invalidate(old);
        self.prune_input_owners();
        Ok(())
    }

    /// Whether this scene still owns the node. Foreign and retired IDs
    /// return false, irrespective of bounds, visibility, or focus.
    pub fn contains_node(&self, id: NodeId) -> bool {
        self.nodes.get(&id).is_some()
    }

    // Outer placement and scroll-content placement use different coordinate
    // spaces. Check input eligibility only after both sets of bounds are set.
    pub(crate) fn reflow<T>(&mut self, place: impl FnOnce(&mut Self) -> T) -> T {
        struct Reflow<'a> {
            scene: &'a mut Scene,
            outer: Option<bool>,
        }
        impl Drop for Reflow<'_> {
            fn drop(&mut self) {
                let pending = std::mem::replace(&mut self.scene.deferred_input_prune, self.outer);
                if pending == Some(true) {
                    self.scene.prune_input_owners();
                }
            }
        }
        let outer = self.deferred_input_prune.replace(false);
        let update = Reflow { scene: self, outer };
        place(update.scene)
    }

    /// Moving a parent changes its clip; it does not translate window-local children.
    pub fn set_bounds(&mut self, id: NodeId, bounds: RectPx) -> Result<(), SceneError> {
        bounds.checked()?;
        self.update_spec(id, |spec| spec.bounds = bounds)
    }

    /// Hiding a node hides its subtree and revokes its input ownership.
    pub fn set_visible(&mut self, id: NodeId, visible: bool) -> Result<(), SceneError> {
        self.update_spec(id, |spec| spec.visible = visible)
    }

    pub fn set_viewport(&mut self, viewport: RectPx) -> Result<(), SceneError> {
        let viewport = viewport.checked()?;
        if self.viewport != viewport {
            self.invalidate(self.viewport.nonempty());
            self.viewport = viewport;
            self.invalidate(viewport.nonempty());
            self.prune_input_owners();
        }
        Ok(())
    }

    // Apply one backend layout transaction before pruning input owners. Validating all
    // updates first prevents partial movement if an ID belongs to a different window.
    pub(crate) fn apply_arrangement(
        &mut self,
        viewport: RectPx,
        placements: impl Iterator<Item = (NodeId, RectPx)> + Clone,
    ) -> Result<(), SceneError> {
        viewport.checked()?;
        let mut changed = viewport != self.viewport;
        for (id, bounds) in placements.clone() {
            bounds.checked()?;
            changed |= self.node(id)?.spec.bounds != bounds;
        }
        if changed {
            self.invalidate(self.viewport.nonempty());
            self.viewport = viewport;
            for (id, bounds) in placements {
                self.nodes.get_mut(&id).unwrap().spec.bounds = bounds;
            }
            self.invalidate(viewport.nonempty());
            self.prune_input_owners();
        }
        Ok(())
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn arrange_scrolled_children(
        &mut self,
        root: NodeId,
        placements: impl Iterator<Item = (NodeId, RectPx)> + Clone,
    ) -> Result<(), SceneError> {
        let area = self.clipped(root);
        let mut changed = false;
        for (id, bounds) in placements.clone() {
            bounds.checked()?;
            changed |= self.node(id)?.spec.bounds != bounds;
        }
        if changed {
            for (id, bounds) in placements {
                self.nodes.get_mut(&id).unwrap().spec.bounds = bounds;
            }
            self.invalidate(area);
            self.prune_input_owners();
        }
        Ok(())
    }

    /// Takes the conservative union of damage accumulated since the last call.
    /// After a viewport change, the returned damage may extend outside the new viewport.
    pub fn take_damage(&mut self) -> Option<RectPx> {
        self.damage.take()
    }

    /// Returns the stable back-to-front paint sequence, rebuilt only after mutation.
    pub fn paint_commands(&mut self) -> impl ExactSizeIterator<Item = &FillRect> {
        self.rebuild();
        self.placed.iter().map(|node| &node.fill)
    }

    /// The last painted hit-testable node whose clipped area contains the point.
    pub fn hit_test(&mut self, point: PointPx) -> Option<NodeId> {
        self.hit_test_filtered(point, |_| true)
    }

    pub(crate) fn hit_test_filtered(
        &mut self,
        point: PointPx,
        accepts: impl Fn(&FillRect) -> bool,
    ) -> Option<NodeId> {
        self.rebuild();
        self.placed
            .iter()
            .rev()
            .find(|node| {
                node.hit_testable
                    && node.fill.bounds.contains(point)
                    && self.in_active_scope(node.fill.node)
                    && accepts(&node.fill)
            })
            .map(|node| node.fill.node)
    }

    /// Uses explicit pointer capture if present, including outside the viewport.
    pub fn pointer_target(&mut self, point: PointPx) -> Option<NodeId> {
        self.capture.or_else(|| self.hit_test(point))
    }

    pub fn capture_owner(&self) -> Option<NodeId> {
        self.capture
    }

    pub fn set_capture(&mut self, target: Option<NodeId>) -> Result<(), SceneError> {
        if let Some(node) = target
            && (!self.node(node)?.spec.hit_testable || !self.is_input_visible(node))
        {
            return Err(SceneError::NotCapturable { node });
        }
        self.change_capture(target);
        Ok(())
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn capture_version(&self) -> u64 {
        self.capture_version
    }

    fn change_capture(&mut self, target: Option<NodeId>) {
        if self.capture != target {
            self.capture = target;
            #[cfg(feature = "widgets")]
            {
                self.capture_version = self.capture_version.wrapping_add(1);
            }
        }
    }

    pub fn focus(&self) -> Option<NodeId> {
        self.focus
    }

    pub fn set_focus(&mut self, target: Option<NodeId>) -> Result<(), SceneError> {
        if let Some(node) = target
            && (!self.node(node)?.spec.focusable || !self.is_input_visible(node))
        {
            return Err(SceneError::NotFocusable { node });
        }
        self.change_focus(target);
        Ok(())
    }

    #[cfg(feature = "accessibility")]
    pub(crate) fn accessible_node(&self, node: NodeId) -> Option<NodeSpec> {
        self.is_input_visible(node).then(|| self.nodes[&node].spec)
    }

    /// Borrow the rebuilt placement and immutable scene together so an AX
    /// projection uses the same order and clips as paint without a copy.
    #[cfg(feature = "accessibility")]
    pub(crate) fn accessibility_view(
        &mut self,
    ) -> (&Self, impl Iterator<Item = (&FillRect, &NodeSpec)>) {
        self.rebuild();
        let scene = &*self;
        let placed = scene.placed.iter().filter_map(|entry| {
            let fill = &entry.fill;
            scene
                .in_active_scope(fill.node)
                .then(|| (fill, &scene.nodes[&fill.node].spec))
        });
        (scene, placed)
    }

    /// Restricts input to a single modal subtree without changing paint order.
    /// Replacing the modal preserves the original outside focus to restore on exit.
    pub fn set_modal(&mut self, target: Option<NodeId>) -> Result<(), SceneError> {
        let Some(root) = target else {
            self.exit_modal();
            return Ok(());
        };
        self.node(root)?;
        if self.clipped(root).is_none() {
            return Err(SceneError::NotModalRoot { node: root });
        }
        if self.modal.is_some_and(|scope| scope.root == root) {
            return Ok(());
        }
        self.modal = Some(ModalScope {
            root,
            ..self.modal.unwrap_or(ModalScope {
                root,
                opener: self.focus,
                restore_focus: self.focus,
                restore_enabled: true,
                restore_source: None,
            })
        });
        self.change_capture(None);
        if self.focus.is_none_or(|id| !self.in_active_scope(id)) {
            self.change_focus(None);
            self.step_focus(FocusDirection::Forward);
        }
        Ok(())
    }

    /// Steps through visible focusable nodes in paint order (or reverse), wrapping once.
    pub fn step_focus(&mut self, direction: FocusDirection) -> Option<NodeId> {
        self.step_focus_filtered(direction, |_, _| true)
    }

    pub(crate) fn step_focus_filtered(
        &mut self,
        direction: FocusDirection,
        accepts: impl Fn(&Self, NodeId) -> bool,
    ) -> Option<NodeId> {
        self.rebuild();
        let ids = self
            .placed
            .iter()
            .filter(|node| node.focusable && self.in_active_scope(node.fill.node))
            .map(|node| node.fill.node);
        let accepts = |id| accepts(self, id);
        let next = match direction {
            FocusDirection::Forward => wrap_next(ids, self.focus, accepts),
            FocusDirection::Backward => wrap_next(ids.rev(), self.focus, accepts),
        };
        self.change_focus(next);
        self.focus
    }

    fn node(&self, node: NodeId) -> Result<&Node, SceneError> {
        self.nodes
            .get(&node)
            .ok_or(SceneError::UnknownNode { node })
    }

    fn update_spec(
        &mut self,
        id: NodeId,
        mutate: impl FnOnce(&mut NodeSpec),
    ) -> Result<(), SceneError> {
        let before = self.node(id)?.spec;
        let mut after = before;
        mutate(&mut after);
        if before != after {
            let old = self.clipped(id);
            self.nodes.get_mut(&id).unwrap().spec = after;
            self.invalidate(old);
            self.invalidate(self.clipped(id));
            self.prune_input_owners();
        }
        Ok(())
    }

    fn clipped(&self, mut id: NodeId) -> Option<RectPx> {
        let mut clip = self.viewport.nonempty()?;
        loop {
            let node = self.nodes.get(&id)?;
            if !node.spec.visible {
                return None;
            }
            clip = clip.intersect(node.spec.bounds)?;
            if let Some(parent) = node.spec.parent {
                id = parent;
            } else {
                return Some(clip);
            }
        }
    }

    fn in_active_scope(&self, id: NodeId) -> bool {
        let Some(scope) = self.modal else {
            return true;
        };
        self.in_subtree(scope.root, id)
    }

    pub(crate) fn in_subtree(&self, root: NodeId, mut id: NodeId) -> bool {
        loop {
            if id == root {
                return true;
            }
            let Some(parent) = self.nodes.get(&id).and_then(|node| node.spec.parent) else {
                return false;
            };
            id = parent;
        }
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn focus_first_in(
        &mut self,
        root: NodeId,
        accepts: impl Fn(&Scene, NodeId) -> bool,
    ) {
        self.rebuild();
        let target = self
            .placed
            .iter()
            .find(|entry| {
                entry.focusable
                    && self.in_active_scope(entry.fill.node)
                    && self.in_subtree(root, entry.fill.node)
                    && accepts(self, entry.fill.node)
            })
            .map(|entry| entry.fill.node);
        if let Some(node) = target {
            self.change_focus(Some(node));
        }
    }

    pub(crate) fn is_input_visible(&self, id: NodeId) -> bool {
        self.in_active_scope(id) && self.clipped(id).is_some()
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn update_modal_restore(
        &mut self,
        eligibility: impl Fn(&Self, NodeId) -> (bool, Option<NodeId>),
    ) {
        if let Some(saved) = self.modal
            && let Some(opener) = saved.opener
        {
            let (opener_enabled, source) = eligibility(self, opener);
            let target_enabled = saved
                .restore_focus
                .is_some_and(|target| target == opener || eligibility(self, target).0);
            let scope = self.modal.as_mut().expect("saved modal opener");
            scope.restore_enabled = opener_enabled && target_enabled;
            scope.restore_source = source;
        }
    }

    // Identity is retained even while the opener is disabled.
    #[cfg(feature = "widgets")]
    pub(crate) fn modal_opener(&self) -> Option<NodeId> {
        self.modal.and_then(|scope| scope.opener)
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn redirect_modal_return(&mut self, opener: NodeId, target: NodeId) -> bool {
        if let Some(scope) = &mut self.modal
            && scope.opener == Some(opener)
            && scope.restore_focus != Some(target)
        {
            scope.restore_focus = Some(target);
            return true;
        }
        false
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn modal_return_focus(&self) -> Option<NodeId> {
        self.modal.and_then(|scope| scope.restore_focus)
    }

    // Unlike a redirect, this replaces an opener whose node no longer
    // represents the saved action. The caller refreshes widget eligibility.
    #[cfg(feature = "widgets")]
    pub(crate) fn rebind_modal_return_focus(&mut self, from: NodeId, to: Option<NodeId>) {
        if let Some(scope) = &mut self.modal
            && scope.restore_focus == Some(from)
        {
            scope.restore_focus = to;
            if scope.opener == Some(from) {
                scope.opener = to;
                scope.restore_source = None;
            }
        }
    }

    fn exit_modal(&mut self) {
        if let Some(scope) = self.modal.take() {
            self.change_capture(None);
            let opener_live = scope
                .opener
                .is_some_and(|opener| self.contains_node(opener))
                && scope
                    .restore_source
                    .is_none_or(|source| self.contains_node(source));
            self.change_focus(scope.restore_focus.filter(|&node| {
                scope.restore_enabled && opener_live && self.clipped(node).is_some()
            }));
        }
    }

    fn prune_input_owners(&mut self) {
        if let Some(pending) = &mut self.deferred_input_prune {
            *pending = true;
            return;
        }
        if self
            .modal
            .is_some_and(|scope| self.clipped(scope.root).is_none())
        {
            self.exit_modal();
        }
        self.change_focus(self.focus.filter(|&id| self.is_input_visible(id)));
        self.change_capture(self.capture.filter(|&id| self.is_input_visible(id)));
    }

    #[cfg(feature = "widgets")]
    pub(crate) const fn focus_version(&self) -> u64 {
        self.focus_version
    }

    fn change_focus(&mut self, target: Option<NodeId>) {
        if self.focus != target {
            self.add_damage(self.focus.and_then(|id| self.clipped(id)));
            self.add_damage(target.and_then(|id| self.clipped(id)));
            self.focus = target;
            #[cfg(feature = "widgets")]
            {
                self.focus_version = self.focus_version.wrapping_add(1);
            }
        }
    }

    fn add_damage(&mut self, rect: Option<RectPx>) {
        if let Some(rect) = rect {
            self.damage = Some(self.damage.map_or(rect, |old| old.union(rect)));
        }
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn has_damage(&self) -> bool {
        self.damage.is_some()
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn request_layout(&mut self) {
        self.layout_pending = true;
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn frame_pending(&self) -> bool {
        self.layout_pending || self.has_damage()
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn finish_layout(&mut self) {
        self.layout_pending = false;
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn invalidate_content(&mut self, node: NodeId) {
        self.add_damage(self.clipped(node));
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn widget_clip(&self, node: NodeId) -> Option<RectPx> {
        self.clipped(node)
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn modal_root(&self) -> Option<NodeId> {
        self.modal.map(|scope| scope.root)
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn widget_bounds(&self, node: NodeId) -> Option<RectPx> {
        self.nodes.get(&node).map(|entry| entry.spec.bounds)
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn widget_spec(&self, node: NodeId) -> Option<NodeSpec> {
        self.nodes.get(&node).map(|entry| entry.spec)
    }

    #[cfg(feature = "widgets")]
    pub(crate) fn widget_viewport(&self) -> RectPx {
        self.viewport
    }

    fn invalidate(&mut self, rect: Option<RectPx>) {
        if rect.is_some() {
            self.needs_rebuild = true;
            self.add_damage(rect);
        }
    }

    fn rebuild(&mut self) {
        if !self.needs_rebuild {
            return;
        }
        self.needs_rebuild = false;
        self.placed.clear();
        self.walk
            .extend(self.roots.iter().rev().map(|&id| (id, self.viewport)));
        while let Some((id, clip)) = self.walk.pop() {
            let node = &self.nodes[&id];
            if !node.spec.visible {
                continue;
            }
            let Some(bounds) = clip.intersect(node.spec.bounds) else {
                continue;
            };
            self.placed.push(Placed {
                fill: FillRect {
                    node: id,
                    layout_bounds: node.spec.bounds,
                    bounds,
                    color: node.spec.fill,
                },
                hit_testable: node.spec.hit_testable,
                focusable: node.spec.focusable,
            });
            self.walk
                .extend(node.children.iter().rev().map(|&child| (child, bounds)));
        }
    }
}

fn wrap_next(
    ids: impl Iterator<Item = NodeId>,
    current: Option<NodeId>,
    mut accepts: impl FnMut(NodeId) -> bool,
) -> Option<NodeId> {
    let mut first = None;
    let mut found_current = current.is_none();
    for id in ids {
        if accepts(id) {
            if found_current {
                return Some(id);
            }
            first.get_or_insert(id);
        }
        found_current |= current == Some(id);
    }
    first
}

#[cfg(test)]
mod tests;
