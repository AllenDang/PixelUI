//! A retained searchable select built from a text field, a keyed list, and an anchored popup.

use std::collections::BTreeMap;

use super::*;
use crate::{
    controls::ButtonStyle,
    layout::{LayoutNode, LogicalSize, MeasuredLayout},
    scene::NodeSpec,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectOption {
    pub key: RowKey,
    pub label: String,
}

/// A searchable picker. Multi-select changes are provisional until Apply.
pub struct SelectSpec {
    pub label: String,
    pub options: Vec<SelectOption>,
    pub mode: ListSelectionMode,
    pub selected: Vec<RowKey>,
}

struct Options {
    ordered: Vec<(SelectOption, String)>,
    by_key: BTreeMap<RowKey, usize>,
}

impl Options {
    fn new(options: Vec<SelectOption>) -> Result<Self, WidgetError> {
        if options.len() > 16_384 {
            return Err(WidgetError::InvalidSelect);
        }
        let mut by_key = BTreeMap::new();
        let mut ordered = Vec::with_capacity(options.len());
        for option in options {
            Widgets::check_label(&option.label)?;
            if by_key.insert(option.key, ordered.len()).is_some() {
                return Err(WidgetError::InvalidSelect);
            }
            let search = option.label.to_lowercase();
            ordered.push((option, search));
        }
        Ok(Self { ordered, by_key })
    }

    fn selection(
        &self,
        mode: ListSelectionMode,
        mut keys: Vec<RowKey>,
    ) -> Result<Vec<RowKey>, WidgetError> {
        keys.sort_unstable();
        if (mode == ListSelectionMode::Single && keys.len() > 1)
            || keys.windows(2).any(|pair| pair[0] == pair[1])
            || !keys.iter().all(|key| self.by_key.contains_key(key))
        {
            return Err(WidgetError::InvalidSelect);
        }
        Ok(keys)
    }

    fn label(&self, key: RowKey) -> Option<&str> {
        Some(&self.ordered[*self.by_key.get(&key)?].0.label)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Trigger,
    Popup,
    Query,
    List,
    Apply,
}

pub(super) struct Select {
    pub(super) label: String,
    pub(super) popup: NodeId,
    query: NodeId,
    list: NodeId,
    status: NodeId,
    apply: Option<NodeId>,
    mode: ListSelectionMode,
    options: Options,
    selected: Vec<RowKey>,
    draft: Vec<RowKey>,
}

impl Select {
    fn live(&self, scene: &Scene) -> bool {
        [self.popup, self.query, self.list, self.status]
            .into_iter()
            .chain(self.apply)
            .all(|node| scene.contains_node(node))
    }

    fn trigger_label(&self) -> String {
        match (self.mode, self.selected.as_slice()) {
            (_, []) => self.label.clone(),
            (ListSelectionMode::Single, [value]) => {
                self.options.label(*value).unwrap_or(&self.label).into()
            }
            _ => format!("{} selected", self.selected.len()),
        }
    }

    fn update_status(
        &self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        found: usize,
    ) -> Result<(), WidgetError> {
        let label = if found == 0 {
            "No matches".into()
        } else if self.mode == ListSelectionMode::Multiple {
            format!("{found} matches · {} selected", self.draft.len())
        } else {
            format!("{found} matches")
        };
        widgets.set_label(scene, self.status, label)
    }

    fn filter(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        let query = widgets
            .text_editor(self.query)
            .ok_or(WidgetError::InvalidSelect)?
            .text()
            .trim()
            .to_lowercase();
        let selected = if self.mode == ListSelectionMode::Single {
            &self.selected
        } else {
            &self.draft
        };
        let mut keys = Vec::new();
        let rows: Vec<_> = self
            .options
            .ordered
            .iter()
            .filter_map(|(option, text)| {
                if !text.contains(&query) {
                    return None;
                }
                if selected.binary_search(&option.key).is_ok() {
                    keys.push(option.key);
                }
                Some(ListRow::item(option.key, option.label.clone()))
            })
            .collect();
        let found = rows.len();
        let replaced = widgets.replace_list_rows(scene, self.list, rows)?;
        widgets.set_list_selection_keys(scene, self.list, &keys)?;
        if keys.is_empty() && replaced {
            let bounds = scene
                .widget_bounds(self.list)
                .ok_or(WidgetError::InvalidSelect)?;
            if let Some(Widget::List(view)) = widgets.by_node.get_mut(&self.list) {
                let (_, content, viewport) = view.dimensions(bounds, widgets.dropdown_scale);
                view.scroll.set_offset(0, content, viewport);
            }
        }
        if found == 0 && scene.focus() == Some(self.list) {
            scene.set_focus(Some(self.query))?;
        }
        scene.set_visible(self.list, found != 0)?;
        self.update_status(scene, widgets, found)
    }
}

const EMPTY: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};
const CLEAR: Rgba = Rgba {
    red: 0,
    green: 0,
    blue: 0,
    alpha: 0,
};
const WIDTH: u32 = 270;

fn insert(
    scene: &mut Scene,
    parent: Option<NodeId>,
    visible: bool,
    interactive: bool,
) -> Result<NodeId, WidgetError> {
    Ok(scene.insert(NodeSpec {
        parent,
        bounds: EMPTY,
        fill: CLEAR,
        visible,
        hit_testable: interactive,
        focusable: interactive,
    })?)
}

fn leaf(node: NodeId, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize {
            width: WIDTH,
            height,
        },
    }
}

impl Widgets {
    /// Mount a button with an anchored searchable popup. Lay out only the returned leaf.
    /// The popup is window-scoped and cannot open over another active overlay.
    pub fn mount_select(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        spec: SelectSpec,
    ) -> Result<Picker, WidgetError> {
        Self::check_label(&spec.label)?;
        if spec.label.is_empty() {
            return Err(WidgetError::InvalidSelect);
        }
        let options = Options::new(spec.options)?;
        let selected = options.selection(spec.mode, spec.selected)?;
        let title = spec.label;
        let trigger = insert(scene, parent, true, true)?;
        let popup = match insert(scene, None, false, false) {
            Ok(popup) => popup,
            Err(error) => {
                let _ = scene.remove(trigger);
                return Err(error);
            }
        };
        let result = (|| {
            let query = insert(scene, Some(popup), true, true)?;
            let list = insert(scene, Some(popup), true, true)?;
            let status = insert(scene, Some(popup), true, false)?;
            let apply = (spec.mode == ListSelectionMode::Multiple)
                .then(|| insert(scene, Some(popup), true, true))
                .transpose()?;
            let select = Select {
                label: title,
                popup,
                query,
                list,
                status,
                apply,
                mode: spec.mode,
                options,
                draft: selected.clone(),
                selected,
            };
            self.bind_select_button(
                scene,
                trigger,
                select.trigger_label(),
                ButtonStyle::Secondary,
            )?;
            self.bind_managed(scene, popup, Widget::Overlay(OverlayKind::Popup))?;
            let mut field = TextField::search(512, String::new()).map_err(WidgetError::Text)?;
            field.suggestions = Some(list);
            self.bind_managed(scene, query, Widget::TextField(Box::new(field)))?;
            let mut view = List::from_rows(24, Vec::new())?
                .with_selection_mode(spec.mode)
                .with_ax_click_activation();
            view.search = Some(query);
            self.bind_managed(scene, list, Widget::List(view))?;
            self.bind_managed(
                scene,
                status,
                Widget::Label {
                    text: String::new(),
                },
            )?;
            self.set_text_role(scene, status, TextRole::Hint)?;
            let mut leaves = vec![leaf(query, 27), leaf(list, 144), leaf(status, 21)];
            if let Some(apply) = apply {
                let command =
                    self.bind_select_button(scene, apply, "Apply".into(), ButtonStyle::Primary)?;
                self.set_text_action_guards(scene, query, &[command])?;
                leaves.push(leaf(apply, 26));
            }
            let layout = MeasuredLayout::measure(&LayoutNode::Strip {
                axis: crate::layout::StripAxis::Vertical,
                children: &leaves,
                gap: 2,
                stretch_child: 1,
            })
            .map_err(|_| WidgetError::InvalidSelect)?;
            self.layout_overlay(scene, popup, OverlayPlacement::Anchor(trigger), layout)?;
            select.filter(scene, self)?;
            Ok(select)
        })();
        let select = match result {
            Ok(select) => select,
            Err(error) => {
                let _ = scene.remove(popup);
                let _ = scene.remove(trigger);
                return Err(error);
            }
        };
        self.select_parts.insert(trigger, (trigger, Part::Trigger));
        self.select_parts.insert(popup, (trigger, Part::Popup));
        self.select_parts
            .insert(select.query, (trigger, Part::Query));
        self.select_parts.insert(select.list, (trigger, Part::List));
        if let Some(apply) = select.apply {
            self.select_parts.insert(apply, (trigger, Part::Apply));
        }
        self.selects.insert(trigger, select);
        Ok(Picker {
            node: trigger,
            preferred: LogicalSize {
                width: 176,
                height: 27,
            },
        })
    }

    fn bind_select_button(
        &mut self,
        scene: &Scene,
        node: NodeId,
        label: String,
        style: ButtonStyle,
    ) -> Result<ControlId, WidgetError> {
        let id = self.allocate_picker_control()?;
        self.bind_managed(
            scene,
            node,
            Widget::Control {
                id,
                spec: ControlSpec {
                    enabled: true,
                    kind: ControlKind::Button(style),
                },
                label,
                skin: None,
            },
        )?;
        Ok(id)
    }

    /// The committed keys in key order. Query filtering never removes selection.
    pub fn select_keys(&self, scene: &Scene, node: NodeId) -> Option<&[RowKey]> {
        let select = self
            .selects
            .get(&node)
            .filter(|s| scene.contains_node(node) && s.live(scene))?;
        Some(&select.selected)
    }

    /// Replace the selection, resetting any open draft. Does not emit a user message.
    pub fn set_select_keys(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        keys: Vec<RowKey>,
    ) -> Result<(), WidgetError> {
        self.with_select(scene, node, |widgets, scene, select| {
            let keys = select.options.selection(select.mode, keys)?;
            select.draft.clone_from(&keys);
            select.selected = keys;
            widgets.set_label(scene, node, select.trigger_label())?;
            select.filter(scene, widgets)
        })
    }

    /// Refresh ordered options in place; preserve committed and draft keys which still exist.
    pub fn replace_select_options(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        options: Vec<SelectOption>,
    ) -> Result<(), WidgetError> {
        let options = Options::new(options)?;
        self.with_select(scene, node, |widgets, scene, select| {
            select
                .selected
                .retain(|key| options.by_key.contains_key(key));
            select.draft.retain(|key| options.by_key.contains_key(key));
            select.options = options;
            widgets.set_label(scene, node, select.trigger_label())?;
            select.filter(scene, widgets)
        })
    }

    fn with_select<T>(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        action: impl FnOnce(&mut Self, &mut Scene, &mut Select) -> Result<T, WidgetError>,
    ) -> Result<T, WidgetError> {
        let mut select = self
            .selects
            .remove(&node)
            .ok_or(WidgetError::UnknownNode { node })?;
        let result = if scene.contains_node(node) && select.live(scene) {
            action(self, scene, &mut select)
        } else {
            Err(WidgetError::UnknownNode { node })
        };
        self.selects.insert(node, select);
        result
    }

    fn select_accept(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        select: &mut Select,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let changed = select.selected != select.draft;
        if changed {
            select.selected.clone_from(&select.draft);
            self.set_label(scene, node, select.trigger_label())?;
        }
        self.close_overlay(scene, select.popup)?;
        Ok(changed.then_some(WidgetMessage::SelectChanged { node }))
    }

    pub(super) fn select_control(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        part: Part,
        change: ControlChange,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        if change != ControlChange::Activated {
            return Ok(None);
        }
        self.with_select(scene, node, |widgets, scene, select| match part {
            Part::Trigger if scene.modal_root().is_none() && scene.widget_clip(node).is_some() => {
                select.draft.clone_from(&select.selected);
                // Clear the scratch editor and its history. A new open isn't an undo step.
                let mut field = TextField::search(512, String::new()).map_err(WidgetError::Text)?;
                field.suggestions = Some(select.list);
                *widgets
                    .text_field_mut(select.query)
                    .ok_or(WidgetError::InvalidSelect)? = field;
                widgets.focus_widget(scene, Some(node))?;
                widgets.open_overlay(scene, select.popup)?;
                if scene.modal_root() == Some(select.popup) {
                    // Reveal selection using the arranged viewport.
                    select.filter(scene, widgets)?;
                    widgets.focus_widget(scene, Some(select.query))?;
                }
                Ok(None)
            }
            Part::Apply if scene.modal_root() == Some(select.popup) => {
                widgets.select_accept(scene, node, select)
            }
            _ => Ok(None),
        })
    }

    pub(super) fn select_list_message(
        &mut self,
        scene: &mut Scene,
        message: Option<WidgetMessage>,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let (list, row, toggled) = match message {
            Some(WidgetMessage::ListActivated { node, row }) => (node, row, None),
            Some(WidgetMessage::ListSelectionChanged {
                node,
                row,
                selected,
            }) => (node, row, Some(selected)),
            Some(WidgetMessage::ListSelected { node, .. })
                if matches!(self.select_parts.get(&node), Some((_, Part::List))) =>
            {
                return Ok(None);
            }
            _ => return Ok(message),
        };
        let Some(&(node, Part::List)) = self.select_parts.get(&list) else {
            return Ok(message);
        };
        self.with_select(scene, node, |widgets, scene, select| {
            if scene.modal_root() != Some(select.popup)
                || widgets.suggestion_composition_active(list)
            {
                return Ok(None);
            }
            let Some(key) = widgets
                .list_row_key(list, row)
                .filter(|key| select.options.by_key.contains_key(key))
            else {
                return Ok(None);
            };
            if select.mode == ListSelectionMode::Single {
                select.draft.clear();
                select.draft.push(key);
                return widgets.select_accept(scene, node, select);
            }
            let Some(Widget::List(view)) = widgets.by_node.get_mut(&list) else {
                return Ok(None);
            };
            let selected = toggled.or_else(|| match view.toggle_row(list, row) {
                Some(WidgetMessage::ListSelectionChanged { selected, .. }) => Some(selected),
                _ => None,
            });
            match (selected, select.draft.binary_search(&key)) {
                (Some(true), Err(index)) => select.draft.insert(index, key),
                (Some(false), Ok(index)) => {
                    select.draft.remove(index);
                }
                _ => {}
            }
            let found = view.item_count();
            scene.invalidate_content(list);
            select.update_status(scene, widgets, found)?;
            Ok(None)
        })
    }

    pub(super) fn retire_selects(&mut self, scene: &mut Scene) -> Result<(), WidgetError> {
        loop {
            let retired = self.selects.iter().find_map(|(&node, select)| {
                (!scene.contains_node(node) || !select.live(scene)).then_some(node)
            });
            let Some(node) = retired else {
                return Ok(());
            };
            let select = self.selects.remove(&node).expect("registered select");
            if scene.contains_node(select.popup) {
                self.close_overlay(scene, select.popup)?;
                scene.remove(select.popup)?;
            }
            if scene.contains_node(node) {
                scene.remove(node)?;
            }
            self.overlay_layouts.remove(&select.popup);
            self.text_action_guards.remove(&select.query);
            for node in [node, select.popup, select.query, select.list, select.status]
                .into_iter()
                .chain(select.apply)
            {
                self.by_node.remove(&node);
                self.select_parts.remove(&node);
                self.text_roles.remove(&node);
                #[cfg(feature = "accessibility")]
                self.accessible_names.remove(&node);
            }
        }
    }

    pub(crate) fn refresh_select_query(&mut self, scene: &mut Scene, query: NodeId) -> bool {
        let Some(&(node, Part::Query)) = self.select_parts.get(&query) else {
            return false;
        };
        // The editor already owns the committed query. A retired picker cannot publish it.
        let _ = self.with_select(scene, node, |widgets, scene, select| {
            if scene.modal_root() == Some(select.popup) {
                select.filter(scene, widgets)?;
            }
            Ok(())
        });
        true
    }

    pub(crate) fn select_query_key(
        &mut self,
        scene: &mut Scene,
        query: NodeId,
        key: Key,
    ) -> Option<Option<WidgetMessage>> {
        let &(node, Part::Query) = self.select_parts.get(&query)? else {
            return None;
        };
        if !matches!(key, Key::Escape | Key::Enter) {
            return None;
        }
        if self.text_field(query).is_some_and(TextField::composing) {
            return Some(None);
        }
        let select = self.selects.get(&node)?;
        if scene.modal_root() != Some(select.popup) {
            return Some(None);
        }
        if key == Key::Escape {
            let _ = self.close_overlay(scene, select.popup);
            return Some(None);
        }
        let list = select.list;
        let Some(Widget::List(view)) = self.by_node.get(&list) else {
            return Some(None);
        };
        let event = view
            .selected
            .or_else(|| view.next_item(false))
            .map(|row| WidgetMessage::ListActivated { node: list, row });
        Some(self.select_list_message(scene, event).ok().flatten())
    }
}

#[cfg(test)]
mod tests;
