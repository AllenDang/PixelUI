//! A retained searchable select built from a text field, a keyed list, and an anchored popup.

use std::collections::BTreeMap;

use super::*;
use crate::{
    controls::ButtonStyle,
    input::Shortcut,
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

/// Ordered choices with optional search. Section rows are headings; disabled rows cannot be picked.
pub struct SelectListSpec {
    pub label: String,
    pub rows: Vec<ListRow>,
    pub mode: ListSelectionMode,
    pub selected: Vec<RowKey>,
    pub searchable: bool,
}

/// A window command to display in the palette. Its shortcut is a display hint.
pub struct PaletteCommand {
    pub id: ControlId,
    pub title: String,
    pub keywords: String,
    pub shortcut: Option<Shortcut>,
    pub enabled: bool,
}

pub(super) struct Options {
    ordered: Vec<(ListRow, String)>,
    by_key: BTreeMap<RowKey, usize>,
}

impl Options {
    pub(super) fn new(rows: Vec<ListRow>) -> Result<Self, WidgetError> {
        if rows.len() > 16_384 {
            return Err(WidgetError::InvalidSelect);
        }
        let mut by_key = BTreeMap::new();
        let mut ordered = Vec::with_capacity(rows.len());
        for option in rows {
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
            || !keys.iter().all(|&key| self.choice(key).is_some())
        {
            return Err(WidgetError::InvalidSelect);
        }
        Ok(keys)
    }

    pub(super) fn choice(&self, key: RowKey) -> Option<&ListRow> {
        let row = &self.ordered[*self.by_key.get(&key)?].0;
        (row.kind != ListRowKind::Section).then_some(row)
    }

    pub(super) fn matches(&self, query: &str) -> Vec<ListRow> {
        self.ordered
            .iter()
            .filter(|(_, text)| text.contains(query))
            .map(|(row, _)| row.clone())
            .collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Part {
    Trigger,
    Popup,
    Query,
    List,
    Chips,
    Clear,
    Apply,
}

#[derive(Clone, Copy)]
struct SelectionBar {
    chips: NodeId,
    clear: NodeId,
}

pub(super) struct Select {
    pub(super) label: String,
    pub(super) popup: NodeId,
    query: NodeId,
    searchable: bool,
    pub(super) list: NodeId,
    status: NodeId,
    apply: Option<NodeId>,
    bar: Option<SelectionBar>,
    mode: ListSelectionMode,
    options: Options,
    selected: Vec<RowKey>,
    draft: Vec<RowKey>,
    pub(super) palette: Option<Shortcut>,
    #[cfg(feature = "time-zones")]
    pub(super) time_zone: bool,
}

pub(super) fn option_rows(options: Vec<SelectOption>) -> Vec<ListRow> {
    options
        .into_iter()
        .map(|entry| ListRow::item(entry.key, entry.label))
        .collect()
}

impl Select {
    fn live(&self, scene: &Scene) -> bool {
        [self.popup, self.query, self.list, self.status]
            .into_iter()
            .chain(self.apply)
            .chain(self.bar.into_iter().flat_map(|bar| [bar.chips, bar.clear]))
            .all(|node| scene.contains_node(node))
    }

    fn trigger_label(&self) -> String {
        match (self.mode, self.selected.as_slice()) {
            (_, []) => self.label.clone(),
            (ListSelectionMode::Single, [value]) => self
                .options
                .choice(*value)
                .map_or(self.label.as_str(), |row| row.label.as_str())
                .into(),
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
        let query = if self.searchable {
            widgets
                .text_editor(self.query)
                .ok_or(WidgetError::InvalidSelect)?
                .text()
                .trim()
                .to_lowercase()
        } else {
            String::new()
        };
        let selected = if self.mode == ListSelectionMode::Single {
            &self.selected
        } else {
            &self.draft
        };
        let mut keys = Vec::new();
        let mut rows = Vec::new();
        let mut section = None;
        let mut found = 0;
        for (option, text) in &self.options.ordered {
            if option.kind == ListRowKind::Section {
                section = Some(option);
                continue;
            }
            if !text.contains(&query) {
                continue;
            }
            if let Some(heading) = section.take() {
                rows.push(heading.clone());
            }
            if option.kind == ListRowKind::Item && selected.binary_search(&option.key).is_ok() {
                keys.push(option.key);
            }
            rows.push(option.clone());
            found += 1;
        }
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
        let restore = found == 0 && scene.focus() == Some(self.list);
        scene.set_visible(self.list, found != 0)?;
        if restore {
            scene.set_focus(self.fallback_focus(scene))?;
        }
        self.sync_bar(scene, widgets)?;
        self.update_status(scene, widgets, found)
    }

    fn fallback_focus(&self, scene: &Scene) -> Option<NodeId> {
        [self.query, self.list]
            .into_iter()
            .chain(self.apply)
            .find(|&node| scene.widget_clip(node).is_some())
    }

    fn sync_bar(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        let Some(bar) = self.bar else { return Ok(()) };
        let rows = self
            .draft
            .iter()
            .filter_map(|&key| self.options.choice(key))
            .map(|row| ListRow::item(row.key, row.label.clone()))
            .collect();
        widgets.replace_list_rows(scene, bar.chips, rows)?;
        let visible = !self.draft.is_empty();
        if !visible && matches!(scene.focus(), Some(node) if node == bar.chips || node == bar.clear)
        {
            scene.set_focus(self.fallback_focus(scene))?;
        }
        scene.set_visible(bar.chips, visible)?;
        scene.set_visible(bar.clear, visible)?;
        Ok(())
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

pub(super) fn insert(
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

pub(super) fn leaf(node: NodeId, height: u32) -> LayoutNode<'static> {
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
        self.mount_select_list(
            scene,
            parent,
            SelectListSpec {
                label: spec.label,
                rows: option_rows(spec.options),
                selected: spec.selected,
                mode: spec.mode,
                searchable: true,
            },
        )
    }

    /// Mount a fixed or searchable picker. Multi-select chips and Clear edit only the draft.
    pub fn mount_select_list(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        spec: SelectListSpec,
    ) -> Result<Picker, WidgetError> {
        Self::check_label(&spec.label)?;
        if spec.label.is_empty() {
            return Err(WidgetError::InvalidSelect);
        }
        self.mount_select_surface(scene, parent, spec, None)
    }

    /// Mount a window-local launcher. Choosing a row emits `CommandInvoked`.
    pub fn mount_command_palette(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        label: String,
        shortcut: Shortcut,
        commands: Vec<PaletteCommand>,
    ) -> Result<Picker, WidgetError> {
        Self::check_label(&label)?;
        if label.is_empty() || self.shortcuts.contains_key(&shortcut) || commands.len() > 16_384 {
            return Err(WidgetError::InvalidSelect);
        }
        let mut rows = Vec::with_capacity(commands.len());
        let mut terms = Vec::with_capacity(commands.len());
        for command in commands {
            Self::check_label(&command.title)?;
            Self::check_label(&command.keywords)?;
            if command.title.is_empty() {
                return Err(WidgetError::InvalidSelect);
            }
            terms.push(format!("{} {}", command.title, command.keywords).to_lowercase());
            let title = if let Some(hint) = command.shortcut {
                format!(
                    "{}   ·   {}",
                    command.title,
                    super::picker::format_shortcut(hint)
                )
            } else {
                command.title
            };
            rows.push(ListRow {
                key: RowKey(u64::from(command.id.0)),
                label: title,
                kind: if command.enabled {
                    ListRowKind::Item
                } else {
                    ListRowKind::Disabled
                },
            });
        }
        let picker = self.mount_select_surface(
            scene,
            parent,
            SelectListSpec {
                label,
                rows,
                mode: ListSelectionMode::Single,
                selected: Vec::new(),
                searchable: true,
            },
            Some(shortcut),
        )?;
        let select = self
            .selects
            .get_mut(&picker.node)
            .expect("just mounted palette");
        for ((_, key), terms) in select.options.ordered.iter_mut().zip(terms) {
            *key = terms;
        }
        Ok(picker)
    }

    fn mount_select_surface(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        spec: SelectListSpec,
        palette: Option<Shortcut>,
    ) -> Result<Picker, WidgetError> {
        let options = Options::new(spec.rows)?;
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
            let query = insert(scene, Some(popup), spec.searchable, true)?;
            let list = insert(scene, Some(popup), true, true)?;
            let status = insert(scene, Some(popup), true, false)?;
            let bar = if spec.mode == ListSelectionMode::Multiple {
                Some(SelectionBar {
                    chips: insert(scene, Some(popup), false, true)?,
                    clear: insert(scene, Some(popup), false, true)?,
                })
            } else {
                None
            };
            let apply = (spec.mode == ListSelectionMode::Multiple)
                .then(|| insert(scene, Some(popup), true, true))
                .transpose()?;
            let select = Select {
                label: title,
                popup,
                query,
                list,
                searchable: spec.searchable,
                status,
                apply,
                bar,
                mode: spec.mode,
                options,
                draft: selected.clone(),
                selected,
                palette,
                #[cfg(feature = "time-zones")]
                time_zone: false,
            };
            let opener = self.bind_select_button(
                scene,
                trigger,
                select.trigger_label(),
                ButtonStyle::Secondary,
            )?;
            self.bind_managed(scene, popup, Widget::Overlay(OverlayKind::Popup))?;
            let mut field = TextField::search(512, String::new()).map_err(WidgetError::Text)?;
            field.suggestions = spec.searchable.then_some(list);
            self.bind_managed(scene, query, Widget::TextField(Box::new(field)))?;
            let mut view = List::from_rows(24, Vec::new())?
                .with_selection_mode(spec.mode)
                .with_ax_click_activation();
            view.search = spec.searchable.then_some(query);
            self.bind_managed(scene, list, Widget::List(view))?;
            #[cfg(feature = "accessibility")]
            if palette.is_some() {
                self.set_accessible_name(scene, query, "Search commands".into())?;
                self.set_accessible_name(scene, list, "Commands".into())?;
            }
            self.bind_managed(
                scene,
                status,
                Widget::Label {
                    text: String::new(),
                },
            )?;
            self.set_text_role(scene, status, TextRole::Hint)?;
            let mut leaves = Vec::new();
            if spec.searchable {
                leaves.push(leaf(query, 27));
            }
            let list_index = leaves.len();
            leaves.extend([leaf(list, 144), leaf(status, 21)]);
            let mut guards = Vec::new();
            let bar_leaves = bar.map(|bar| {
                [
                    leaf(bar.chips, 44),
                    LayoutNode::Leaf {
                        node: bar.clear,
                        preferred: LogicalSize {
                            width: 58,
                            height: 44,
                        },
                    },
                ]
            });
            if let (Some(bar), Some(bar_leaves)) = (bar, &bar_leaves) {
                let mut view = List::from_rows(22, Vec::new())?.with_ax_click_activation();
                view.search = spec.searchable.then_some(query);
                self.bind_managed(scene, bar.chips, Widget::List(view))?;
                #[cfg(feature = "accessibility")]
                self.set_accessible_name(scene, bar.chips, "Selected values".into())?;
                guards.push(self.bind_select_button(
                    scene,
                    bar.clear,
                    "Clear".into(),
                    ButtonStyle::Secondary,
                )?);
                leaves.push(LayoutNode::Strip {
                    axis: crate::layout::StripAxis::Horizontal,
                    children: bar_leaves,
                    gap: 2,
                    stretch_child: 0,
                });
            }
            if let Some(apply) = apply {
                guards.push(self.bind_select_button(
                    scene,
                    apply,
                    "Apply".into(),
                    ButtonStyle::Primary,
                )?);
                leaves.push(leaf(apply, 26));
            }
            self.set_text_action_guards(scene, query, &guards)?;
            let layout = MeasuredLayout::measure(&LayoutNode::Strip {
                axis: crate::layout::StripAxis::Vertical,
                children: &leaves,
                gap: 2,
                stretch_child: list_index,
            })
            .map_err(|_| WidgetError::InvalidSelect)?;
            if let Some(shortcut) = palette {
                let preferred = LogicalSize {
                    width: 360,
                    ..layout.preferred()
                };
                self.layout_overlay_sized(
                    scene,
                    popup,
                    OverlayPlacement::Anchor(trigger),
                    layout,
                    preferred,
                    4,
                )?;
                self.bind_shortcut(opener, shortcut)?;
            } else {
                self.layout_overlay(scene, popup, OverlayPlacement::Anchor(trigger), layout)?;
            }
            select.filter(scene, self)?;
            Ok(select)
        })();
        let select = match result {
            Ok(select) => select,
            Err(error) => {
                if let Some(shortcut) = palette {
                    self.shortcuts.remove(&shortcut);
                }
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
        if let Some(bar) = select.bar {
            self.select_parts.insert(bar.chips, (trigger, Part::Chips));
            self.select_parts.insert(bar.clear, (trigger, Part::Clear));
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
            .filter(|s| s.palette.is_none() && scene.contains_node(node) && s.live(scene))?;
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
            if select.palette.is_some() {
                return Err(WidgetError::InvalidSelect);
            }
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
        self.replace_select_rows(scene, node, option_rows(options))
    }

    /// Replace choices and headings without resetting surviving selected keys.
    pub fn replace_select_rows(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        rows: Vec<ListRow>,
    ) -> Result<(), WidgetError> {
        let options = Options::new(rows)?;
        self.with_select(scene, node, |widgets, scene, select| {
            #[cfg(feature = "time-zones")]
            if select.time_zone {
                return Err(WidgetError::InvalidSelect);
            }
            if select.palette.is_some() {
                return Err(WidgetError::InvalidSelect);
            }
            select.selected.retain(|&key| options.choice(key).is_some());
            select.draft.retain(|&key| options.choice(key).is_some());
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
                field.suggestions = select.searchable.then_some(select.list);
                *widgets
                    .text_field_mut(select.query)
                    .ok_or(WidgetError::InvalidSelect)? = field;
                if widgets.open_anchored_popup(scene, node, select.popup)? {
                    // Reveal selection using the arranged viewport.
                    select.filter(scene, widgets)?;
                    if let Some(target) = select.fallback_focus(scene) {
                        widgets.focus_widget(scene, Some(target))?;
                    }
                }
                Ok(None)
            }
            Part::Apply if scene.modal_root() == Some(select.popup) => {
                widgets.select_accept(scene, node, select)
            }
            Part::Clear
                if scene.modal_root() == Some(select.popup)
                    && !widgets.suggestion_composition_active(select.list) =>
            {
                select.draft.clear();
                select.filter(scene, widgets)?;
                Ok(None)
            }
            _ => Ok(None),
        })
    }

    pub(super) fn select_list_message(
        &mut self,
        scene: &mut Scene,
        message: Option<WidgetMessage>,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let message = self.asset_list_message(scene, message)?;
        let message = self.tree_result_message(scene, message)?;
        let (list, row, toggled) = match message {
            Some(WidgetMessage::ListActivated { node, row }) => (node, row, None),
            Some(WidgetMessage::ListSelectionChanged {
                node,
                row,
                selected,
            }) => (node, row, Some(selected)),
            Some(WidgetMessage::ListSelected { node, .. })
                if matches!(
                    self.select_parts.get(&node),
                    Some((_, Part::List | Part::Chips))
                ) =>
            {
                return Ok(None);
            }
            _ => return Ok(message),
        };
        let Some(&(node, part @ (Part::List | Part::Chips))) = self.select_parts.get(&list) else {
            return Ok(message);
        };
        self.with_select(scene, node, |widgets, scene, select| {
            if scene.modal_root() != Some(select.popup)
                || widgets.suggestion_composition_active(list)
            {
                return Ok(None);
            }
            let Some(key) = widgets.list_row_key(list, row) else {
                return Ok(None);
            };
            if part == Part::Chips {
                if let Ok(index) = select.draft.binary_search(&key) {
                    select.draft.remove(index);
                    select.filter(scene, widgets)?;
                }
                return Ok(None);
            }
            if select
                .options
                .choice(key)
                .is_none_or(|row| row.kind != ListRowKind::Item)
            {
                return Ok(None);
            }
            if select.palette.is_some() {
                widgets.close_overlay(scene, select.popup)?;
                return Ok(Some(WidgetMessage::CommandInvoked {
                    node,
                    id: ControlId(key.0 as u32),
                }));
            }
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
            select.sync_bar(scene, widgets)?;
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
            if let Some(shortcut) = select.palette {
                self.shortcuts.remove(&shortcut);
            }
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
                .chain(
                    select
                        .bar
                        .into_iter()
                        .flat_map(|bar| [bar.chips, bar.clear]),
                )
            {
                self.by_node.remove(&node);
                self.forget_icons(node);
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
