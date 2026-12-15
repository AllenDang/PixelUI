//! Retained toolbar overflow: the same command appears on the strip or in More.

use super::{
    GroupKind, Widget, WidgetError, Widgets,
    overlay::{anchored_rect, physical},
    pixel,
};
use crate::scene::{NodeId, RectPx, Scene};

#[derive(Clone, Copy, Debug)]
pub struct ToolbarItem {
    pub button: NodeId,
    pub overflow: NodeId,
    pub width: u16,
}

pub struct ToolbarSpec {
    pub root: NodeId,
    pub more: NodeId,
    pub items: Vec<ToolbarItem>,
    pub more_width: u16,
    pub menu_width: u16,
    pub row_height: u16,
}

pub(super) struct Toolbar {
    pub(super) spec: ToolbarSpec,
    pub(super) menu: NodeId,
    shown: usize,
    displaced_focus: Option<DisplacedFocus>,
}

#[derive(Clone, Copy)]
struct DisplacedFocus {
    node: NodeId,
    // None means the More menu itself temporarily owns focus.
    more_version: Option<u64>,
}

impl Widgets {
    /// The outer layout positions only `root`, a `GroupKind::Toolbar`. Bind More
    /// to an anchored menu first. List buttons in priority order; each overflow
    /// node must be a CommandItem for the same control, inside that More menu.
    pub fn bind_toolbar(&mut self, scene: &Scene, spec: ToolbarSpec) -> Result<(), WidgetError> {
        let bad = || WidgetError::InvalidToolbar { node: spec.root };
        let menu = *self.menu_buttons.get(&spec.more).ok_or_else(bad)?;
        let immediate = |node, parent| {
            scene
                .widget_spec(node)
                .is_some_and(|spec| spec.parent == Some(parent))
        };
        let unique = |i: usize, item: ToolbarItem| {
            !spec.items[..i]
                .iter()
                .any(|other| other.button == item.button || other.overflow == item.overflow)
        };
        if !matches!(self.by_node.get(&spec.root), Some(Widget::Group { kind: GroupKind::Toolbar, .. }))
            || !immediate(spec.more, spec.root) || spec.items.is_empty() || spec.items.len() > 32
            || [spec.more_width, spec.menu_width, spec.row_height].contains(&0)
            || self.bound_visibility_owns(spec.more)
            || self.toolbars.iter().any(|bar| bar.spec.root == spec.root || bar.menu == menu)
            || spec.items.iter().copied().enumerate().any(|(i, item)| {
                let id = self.control_parts(item.button).map(|(id, _, _)| id);
                item.width == 0 || item.button == spec.more || !immediate(item.button, spec.root)
                    || !immediate(item.overflow, menu) || !unique(i, item)
                    || self.bound_visibility_owns(item.button) || self.bound_visibility_owns(item.overflow)
                    || !matches!(self.by_node.get(&item.overflow), Some(Widget::CommandItem { id: alias }) if Some(*alias) == id)
            })
        { return Err(bad()); }
        self.toolbars.push(Toolbar {
            spec,
            menu,
            shown: 0,
            displaced_focus: None,
        });
        self.layout_bindings_dirty = true;
        Ok(())
    }

    pub(crate) fn reflow_toolbars(
        &mut self,
        scene: &mut Scene,
        scope: Option<NodeId>,
        scale: f64,
    ) -> Result<(), WidgetError> {
        for index in 0..self.toolbars.len() {
            if self.placement_scope(scene, self.toolbars[index].spec.root) != scope {
                continue;
            }
            let bar = &mut self.toolbars[index];
            for item in &bar.spec.items {
                if !scene.contains_node(item.button) && scene.contains_node(item.overflow) {
                    scene.set_visible(item.overflow, false)?;
                }
            }
            bar.spec
                .items
                .retain(|item| scene.contains_node(item.button));
            let spec = &bar.spec;
            if scene.widget_spec(spec.more).is_none() {
                continue;
            }
            let Some(bounds) = scene.widget_bounds(spec.root) else {
                continue;
            };
            let width = i64::from(bounds.right) - i64::from(bounds.left);
            let cell = |item: &ToolbarItem| physical(u32::from(item.width), scale);
            let more = physical(u32::from(spec.more_width), scale).min(width);
            let overflow = spec.items.iter().map(cell).sum::<i64>() > width;
            let limit = width - if overflow { more } else { 0 };
            let mut used = 0;
            let mut placements = Vec::with_capacity(spec.items.len() + 1);
            let focus = scene.focus();
            let menu_open = scene.modal_root() == Some(bar.menu);
            let menu_scope = menu_open
                || self
                    .menu_parents
                    .iter()
                    .any(|parent| parent.root == bar.menu);
            let remember = bar.displaced_focus.filter(|saved| {
                spec.items.iter().any(|item| item.button == saved.node)
                    && match saved.more_version {
                        Some(version) => {
                            focus == Some(spec.more) && version == scene.focus_version()
                        }
                        None => menu_scope || matches!(scene.modal_opener(), Some(node) if node == spec.more || node == saved.node),
                    }
            }).or_else(|| {
                // Some modals are opened while the command itself is still
                // visible. Its saved identity must follow subsequent overflow
                // even when there was no displaced More focus to park.
                scene.modal_opener().filter(|&node| spec.items.iter().any(|item| item.button == node)).map(|node| DisplacedFocus { node, more_version: None })
            });
            let mut moved_from_alias = None;
            let mut displaced = None;
            let mut returned = None;
            bar.shown = 0;
            for (i, item) in spec.items.iter().enumerate() {
                let right = used + cell(item);
                let fits = right <= limit && bar.shown == i;
                if fits {
                    if remember.is_some_and(|saved| saved.node == item.button) {
                        returned = Some(item.button);
                    }
                    if menu_open && focus == Some(item.overflow) {
                        moved_from_alias = Some(item.button);
                    }
                    placements.push((
                        item.button,
                        RectPx {
                            left: pixel::edge(i64::from(bounds.left) + used),
                            right: pixel::edge(i64::from(bounds.left) + right),
                            ..bounds
                        },
                    ));
                    used = right;
                    bar.shown += 1;
                }
                if !fits && focus == Some(item.button) {
                    displaced = Some(item.button);
                }
                scene.set_visible(item.button, fits)?;
                if scene.widget_spec(item.overflow).is_some() {
                    scene.set_visible(item.overflow, !fits)?;
                }
            }
            let moved_from_more = !overflow && focus == Some(spec.more);
            placements.push((
                spec.more,
                RectPx {
                    left: pixel::edge(i64::from(bounds.right) - more),
                    ..bounds
                },
            ));
            scene.arrange_scrolled_children(spec.root, placements.into_iter())?;
            scene.set_visible(spec.more, overflow)?;
            let restore = if moved_from_alias.is_some() {
                moved_from_alias
            } else if displaced.is_some() {
                Some(spec.more)
            } else if returned.is_some() && focus == Some(spec.more) {
                returned
            } else if moved_from_more {
                spec.items.last().map(|item| item.button)
            } else {
                None
            };
            let more_node = spec.more;
            let menu = bar.menu;
            bar.displaced_focus = remember;
            if !menu_scope
                && remember.is_some_and(|saved| saved.more_version.is_none())
                && let Some(from) = scene.modal_opener()
            {
                // Keep the logical opener while it moves between the strip
                // and More. The saved return target follows the final width.
                let to = returned.unwrap_or(more_node);
                if scene.redirect_modal_return(from, to) {
                    self.refresh_modal_restore(scene);
                }
            }
            if menu_open && (!overflow || moved_from_alias.is_some()) {
                self.close_overlay(scene, menu)?;
            }
            if let Some(node) = restore.filter(|&node| self.enabled(node).is_some()) {
                let _ = scene.set_focus(Some(node));
            }
            if let Some(node) = displaced
                && scene.focus() == Some(more_node)
            {
                self.toolbars[index].displaced_focus = Some(DisplacedFocus {
                    node,
                    more_version: Some(scene.focus_version()),
                });
            }
        }
        Ok(())
    }

    /// A command hidden by overflow, not by its page. A closed More menu
    /// should not make a registered shortcut disappear with its visual alias.
    pub(super) fn toolbar_overflow_command(&self, scene: &Scene, source: NodeId) -> bool {
        self.toolbars.iter().any(|bar| {
            scene.widget_clip(bar.spec.more).is_some()
                && scene.modal_root().is_none_or(|scope| {
                    scene.in_subtree(scope, bar.spec.more) && scene.in_subtree(scope, source)
                })
                && bar
                    .spec
                    .items
                    .iter()
                    .skip(bar.shown)
                    .any(|item| item.button == source && scene.contains_node(item.overflow))
        })
    }

    pub(super) fn is_toolbar_menu(&self, menu: NodeId) -> bool {
        self.toolbars.iter().any(|bar| bar.menu == menu)
    }

    pub(super) fn toolbar_visibility_owns(&self, node: NodeId) -> bool {
        self.toolbars.iter().any(|bar| {
            bar.spec.more == node
                || bar
                    .spec
                    .items
                    .iter()
                    .any(|item| item.button == node || item.overflow == node)
        })
    }

    pub(super) fn park_toolbar_focus(&mut self, scene: &Scene) {
        for bar in &mut self.toolbars {
            if let Some(saved) = &mut bar.displaced_focus
                && scene.focus() == Some(bar.spec.more)
                && saved.more_version == Some(scene.focus_version())
            {
                saved.more_version = None;
            }
        }
    }

    pub(super) fn restore_toolbar_menu_focus(&mut self, scene: &Scene) {
        for bar in &mut self.toolbars {
            if let Some(saved) = bar
                .displaced_focus
                .filter(|saved| saved.more_version.is_none())
            {
                if scene.focus() == Some(bar.spec.more) {
                    bar.displaced_focus = Some(DisplacedFocus {
                        more_version: Some(scene.focus_version()),
                        ..saved
                    });
                } else if !matches!(scene.modal_opener(), Some(node) if node == bar.spec.more || node == saved.node)
                    && !self
                        .menu_parents
                        .iter()
                        .any(|parent| parent.trigger == bar.spec.more)
                {
                    bar.displaced_focus = None;
                }
            }
        }
    }

    pub(super) fn place_toolbar_menu(
        &self,
        scene: &mut Scene,
        menu: NodeId,
        scale: f64,
    ) -> Result<Option<bool>, WidgetError> {
        let Some(bar) = self.toolbars.iter().find(|bar| bar.menu == menu) else {
            return Ok(None);
        };
        let Some(anchor) = scene.widget_clip(bar.spec.more) else {
            return Ok(Some(false));
        };
        let rows = bar.spec.items[bar.shown..]
            .iter()
            .filter(|item| scene.contains_node(item.button) && scene.contains_node(item.overflow))
            .collect::<Vec<_>>();
        let count = rows.len() as i64;
        if count == 0 {
            return Ok(Some(false));
        }
        let viewport = scene.widget_viewport();
        let width = physical(u32::from(bar.spec.menu_width), scale);
        let row = physical(u32::from(bar.spec.row_height), scale);
        let Some(bounds) = anchored_rect(viewport, anchor, width, row, count) else {
            return Ok(Some(false));
        };
        let pitch = (i64::from(bounds.bottom) - i64::from(bounds.top)) / count;
        let edge = |i: usize| pixel::edge(i64::from(bounds.top) + i as i64 * pitch);
        let placement = rows
            .iter()
            .enumerate()
            .map(|(i, item)| {
                (
                    item.overflow,
                    RectPx {
                        top: edge(i),
                        bottom: edge(i + 1),
                        ..bounds
                    },
                )
            })
            .collect::<Vec<_>>();
        scene.apply_arrangement(viewport, std::iter::once((menu, bounds)).chain(placement))?;
        Ok(Some(true))
    }
}
