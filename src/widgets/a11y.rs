//! Project and route the retained tree; no separate authoritative widget state.

use super::table_view::ax::{self as table_ax, MAX_OWNER, TABLE_TAG};
use super::*;
use crate::node_map::NumericIndex;
use accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId as AxId, Rect, Role, ScrollUnit, Toggled,
    TreeId, TreeInfo, TreeUpdate,
};

const ROOT: AxId = AxId(0);
const ROW_TAG: u64 = 1 << 63;

#[cfg(all(target_os = "linux", feature = "linux-native-shell-experiment"))]
mod text_runs;

#[cfg(any(
    all(target_os = "linux", feature = "linux-native-shell-experiment"),
    all(target_os = "macos", feature = "macos-native-shell-experiment")
))]
mod text_value;

#[derive(Default)]
pub(super) struct AccessibleIdentities {
    by_node: Metadata<NodeId, AxId>,
    by_alias: Metadata<AxId, NodeId>,
}

impl Widgets {
    pub(in crate::widgets) fn renew_accessible_identity(
        &mut self,
        node: NodeId,
    ) -> Result<(), WidgetError> {
        self.renew_accessible_identities(std::iter::once(node))
    }

    pub(in crate::widgets) fn renew_accessible_identities(
        &mut self,
        nodes: impl ExactSizeIterator<Item = NodeId>,
    ) -> Result<(), WidgetError> {
        let first = NodeId::allocate_range(nodes.len() as u64)?;
        let identities = &mut self.accessible_identities;
        for (offset, node) in nodes.enumerate() {
            let alias = AxId(first + offset as u64);
            if let Some(old) = identities.by_node.get(&node) {
                identities.by_alias.remove(old);
            }
            identities.by_node.insert(node, alias);
            identities.by_alias.insert(alias, node);
        }
        Ok(())
    }

    fn accessible_id(&self, node: NodeId) -> AxId {
        self.accessible_identities
            .by_node
            .get(&node)
            .copied()
            .unwrap_or(AxId(node.a11y_number()))
    }

    fn resolve_accessible_id(&self, id: AxId) -> Option<NodeId> {
        if let Some(&node) = self.accessible_identities.by_alias.get(&id) {
            return Some(node);
        }
        let node = NodeId::from_a11y_number(id.0);
        // A rebound node's original ID is retired; removed aliases cannot name scene nodes.
        (!self.accessible_identities.by_node.contains_key(&node)).then_some(node)
    }

    /// Supply a semantic name for non-text widgets, or override the displayed label.
    pub fn set_accessible_name(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        name: String,
    ) -> Result<(), WidgetError> {
        if scene.widget_bounds(node).is_none()
            || !(self.by_node.contains_key(&node) || self.custom.contains_key(&node))
        {
            return Err(WidgetError::UnknownNode { node });
        }
        Self::check_label(&name)?;
        self.accessible_names.insert(node, name);
        scene.invalidate_content(node);
        Ok(())
    }

    pub(crate) fn ax_project(
        &self,
        scene: &mut Scene,
        title: &str,
        viewport: RectPx,
        scale: f64,
    ) -> TreeUpdate {
        let (scene, placed) = scene.accessibility_view();
        let mut root = Node::new(Role::Window);
        root.set_label(title);
        root.set_bounds(bounds(viewport));
        let mut nodes = vec![(ROOT, root)];
        let mut indices = NumericIndex::new();
        let overlay = scene.modal_root();
        let in_menu = overlay
            .and_then(|node| self.by_node.get(&node))
            .is_some_and(|widget| matches!(widget, Widget::Overlay(OverlayKind::Menu)));
        for (paint, spec) in placed {
            let id = paint.node;
            if self.toast_ax_decorative(id) {
                continue;
            }
            let parent = spec
                .parent
                .and_then(|parent| indices.get(&parent.storage_key()).copied())
                .unwrap_or(0_usize);
            let name = self.accessible_names.get(&id).map(String::as_str);
            let retained = self.by_node.get(&id);
            let mut widget = match retained {
                Some(Widget::Label { text }) => {
                    let mut label = Node::new(Role::Label);
                    label.set_value(name.unwrap_or(text));
                    label
                }
                Some(Widget::Separator) => Node::new(Role::GenericContainer),
                Some(Widget::Group { label, kind }) => named(
                    match kind {
                        GroupKind::Form => Role::Form,
                        GroupKind::Section => Role::Group,
                        GroupKind::TabStrip => Role::TabList,
                        GroupKind::TabPage => Role::TabPanel,
                        GroupKind::Toolbar => Role::Toolbar,
                    },
                    name.unwrap_or(label),
                ),
                Some(Widget::Image(_)) if name.is_none() => Node::new(Role::GenericContainer),
                Some(Widget::Progress { label, value }) => {
                    let mut node = named(Role::ProgressIndicator, name.unwrap_or(label));
                    node.set_min_numeric_value(0.);
                    node.set_max_numeric_value(value.total.into());
                    node.set_numeric_value(value.completed.into());
                    node
                }
                Some(Widget::Spinner { label }) => {
                    named(Role::ProgressIndicator, name.unwrap_or(label))
                }
                Some(Widget::Status { label, .. }) => named(Role::Status, name.unwrap_or(label)),
                Some(Widget::Swatch { label, color }) => {
                    let mut node = named(Role::ColorWell, name.unwrap_or(label));
                    node.set_color_value(accesskit::Color {
                        red: color.red,
                        green: color.green,
                        blue: color.blue,
                        alpha: color.alpha,
                    });
                    node.set_value(format!(
                        "#{:02X}{:02X}{:02X}{:02X}",
                        color.red, color.green, color.blue, color.alpha
                    ));
                    node
                }
                Some(Widget::Image(_)) => named(Role::Image, name.unwrap()),
                Some(Widget::PixelCanvas(canvas)) => {
                    let mut node = named(Role::Canvas, name.unwrap_or("Pixel canvas"));
                    if canvas
                        .center_texel(paint.layout_bounds, paint.bounds, scale)
                        .is_some()
                    {
                        node.add_action(Action::Click);
                    }
                    node
                }
                Some(Widget::Table(_)) => named(Role::Table, name.unwrap_or("Table")),
                Some(Widget::Outline(outline)) => {
                    let mut node = named(Role::Tree, name.unwrap_or("Outline"));
                    outline.ax_scroll_state(paint.layout_bounds, scale, &mut node);
                    node
                }
                Some(Widget::VirtualGrid(_)) => named(Role::Grid, name.unwrap_or("Grid")),
                Some(Widget::ScrollArea(area)) => {
                    let mut node = named(Role::ScrollView, name.unwrap_or("Scroll area"));
                    area.ax_state(&mut node, paint.layout_bounds, scale);
                    node
                }
                Some(Widget::Splitter(split)) => {
                    let mut node = named(Role::Splitter, name.unwrap_or("Pane divider"));
                    node.set_orientation(match split.axis {
                        crate::layout::StripAxis::Horizontal => accesskit::Orientation::Vertical,
                        crate::layout::StripAxis::Vertical => accesskit::Orientation::Horizontal,
                    });
                    split.ax_state(&mut node);
                    node
                }
                Some(Widget::List(list)) => {
                    let role = if self.is_select_chip_list(id) {
                        Role::Group
                    } else {
                        Role::ListBox
                    };
                    let mut node = named(role, name.unwrap_or("List"));
                    if list.is_multiple() {
                        node.set_multiselectable();
                    }
                    let (_, content, viewport) = list.dimensions(paint.layout_bounds, scale);
                    list.scroll
                        .ax_axis(&mut node, ScrollAxis::Vertical, content, viewport);
                    node
                }
                Some(Widget::Tooltip { text }) => named(Role::Tooltip, name.unwrap_or(text)),
                Some(Widget::Overlay(kind)) => {
                    let (role, default) = match kind {
                        OverlayKind::Dialog => (Role::Dialog, "Dialog"),
                        OverlayKind::Alert => (Role::AlertDialog, "Alert"),
                        OverlayKind::Sheet => (Role::Dialog, "Sheet"),
                        OverlayKind::Popup => (Role::Group, "Popup"),
                        OverlayKind::Menu => (Role::Menu, "Menu"),
                    };
                    #[cfg(feature = "text-widgets")]
                    let (role, default) = if let Some(&(trigger, select::Part::Popup)) =
                        self.select_parts.get(&id)
                        && let Some(select) = self.selects.get(&trigger)
                    {
                        (Role::Dialog, select.label.as_str())
                    } else {
                        (role, default)
                    };
                    let (role, default) = self
                        .picker_aliases
                        .get(&id)
                        .and_then(|&editor| self.picker_popover(editor))
                        .map_or((role, default), |entry| (Role::Dialog, entry.name.as_str()));
                    let mut node = named(role, name.unwrap_or(default));
                    if overlay == Some(id) {
                        node.set_modal();
                    }
                    node
                }
                #[cfg(feature = "text-widgets")]
                Some(Widget::TextField(field)) => {
                    let name = name.or_else(|| {
                        let label = field.label?;
                        scene.accessible_node(label)?;
                        match self.by_node.get(&label)? {
                            Widget::Label { text } if !text.is_empty() => Some(text.as_str()),
                            _ => None,
                        }
                    });
                    if field.is_password() {
                        named(Role::PasswordInput, name.unwrap_or("Password"))
                    } else {
                        let role = match field.editor().mode() {
                            _ if self.combos.get(&id).is_some() => Role::EditableComboBox,
                            _ if self.number_ax_spec(id).is_some() => Role::SpinButton,
                            _ if field.is_search() => Role::SearchInput,
                            crate::text::TextMode::SingleLine => Role::TextInput,
                            crate::text::TextMode::MultiLine => Role::MultilineTextInput,
                        };
                        let default_name = if field.is_search() {
                            "Search"
                        } else {
                            "Text field"
                        };
                        let mut node = named(role, name.unwrap_or(default_name));
                        node.set_value(field.editor().text());
                        if let Some(spec) = self.number_ax_spec(id) {
                            let factor = 10_f64.powi(i32::from(spec.decimals));
                            node.set_numeric_value(spec.value as f64 / factor);
                            node.set_min_numeric_value(spec.min as f64 / factor);
                            node.set_max_numeric_value(spec.max as f64 / factor);
                            node.set_numeric_value_step(spec.step as f64 / factor);
                            if let Some(unit) = &spec.unit {
                                node.set_description(unit.as_str());
                            }
                            if !field.composing() {
                                node.add_action(Action::Increment);
                                node.add_action(Action::Decrement);
                            }
                        }
                        if let Some(combo) = self.combos.get(&id) {
                            node.set_expanded(self.active_combo == Some(id));
                            node.set_has_popup(accesskit::HasPopup::Listbox);
                            let list_id = self.accessible_id(combo.list).0;
                            if self.active_combo == Some(id)
                                && list_id < MAX_OWNER
                                && let Some(Widget::List(view)) = self.by_node.get(&combo.list)
                                && let (Some(bounds), Some(clip), Some(row)) = (
                                    scene.widget_bounds(combo.list),
                                    scene.widget_clip(combo.list),
                                    view.selected,
                                )
                                && view.display_of(row).is_some_and(|index| {
                                    view.visible_rows(bounds, clip, scale)
                                        .range
                                        .contains(&(index as u64))
                                })
                            {
                                node.set_active_descendant(AxId(
                                    ROW_TAG | (list_id << 32) | row.0 as u64,
                                ));
                            }
                        }
                        #[cfg(all(
                            target_os = "macos",
                            feature = "macos-native-shell-experiment"
                        ))]
                        text_value::configure(&mut node, field);
                        if let Some(list) = field.suggestions
                            && scene.accessible_node(list).is_some()
                        {
                            node.set_has_popup(accesskit::HasPopup::Listbox);
                            node.push_controlled(self.accessible_id(list));
                        }
                        node
                    }
                }
                Some(Widget::Control { .. } | Widget::CommandItem { .. }) => {
                    let widget_node = id;
                    let (id, label, _) =
                        self.control_parts(widget_node).expect("registered control");
                    let Some(mut state) = self.controls.state(id) else {
                        continue;
                    };
                    state.enabled = self.accepts_input_owner(scene, widget_node);
                    let mut result = control(state, name.unwrap_or(label), in_menu);
                    if let Some(dropdown) = self.dropdowns.get(&id) {
                        result.set_role(Role::ComboBox);
                        result.set_has_popup(accesskit::HasPopup::Menu);
                        result.set_label(name.unwrap_or(&dropdown.name));
                        result.set_value(label);
                        result.set_expanded(overlay == Some(dropdown.spec.menu));
                    }
                    if let Some(&editor) = self.picker_aliases.get(&widget_node)
                        && let Some(entry) = self.picker_popover(editor)
                    {
                        if let Some(value) = self.picker_popup_value_text(editor) {
                            result.set_role(Role::ComboBox);
                            result.set_value(value);
                        }
                        result.set_label(name.unwrap_or(&entry.name));
                        result.set_has_popup(accesskit::HasPopup::Dialog);
                        result.set_expanded(overlay == Some(entry.popup));
                    }
                    #[cfg(feature = "text-widgets")]
                    if let Some(select) = self.selects.get(&widget_node) {
                        if select.palette.is_none() {
                            result.set_role(Role::ComboBox);
                            result.set_value(label);
                        }
                        result.set_has_popup(accesskit::HasPopup::Dialog);
                        result.set_label(name.unwrap_or(&select.label));
                        result.set_expanded(overlay == Some(select.popup));
                    }
                    result
                }
                None => self
                    .toast_ax_status(id)
                    .or_else(|| {
                        self.custom
                            .ax_node(id, name, spec.hit_testable || spec.focusable)
                    })
                    .unwrap_or_else(|| Node::new(Role::GenericContainer)),
            };
            if retained.is_none()
                && let Some(value) = self.calendar_range_accessible_value(id)
            {
                widget.set_role(Role::Group);
                widget.set_label(name.unwrap_or("Calendar range"));
                widget.set_value(value);
            }
            if let Some(spec) = self.tooltips.get(&id)
                && let Some(Widget::Tooltip { text }) = self.by_node.get(&spec.tip)
            {
                widget.set_tooltip(text);
            }
            if self.menu_buttons.contains_key(&id) {
                widget.set_has_popup(accesskit::HasPopup::Menu);
            }
            if self.context_menus.contains_key(&id) && overlay.is_none() && !widget.is_disabled() {
                widget.set_has_popup(accesskit::HasPopup::Menu);
                widget.add_action(Action::ShowContextMenu);
            }
            let input_allowed = self.accepts_input_owner(scene, id);
            if !input_allowed {
                widget.clear_actions();
                widget.set_disabled();
            }
            if spec.focusable && input_allowed && !widget.is_disabled() {
                widget.add_action(Action::Focus);
            }
            if let Some((grip, min, max)) =
                self.range_handle_geometry(id, paint.layout_bounds, scale)
            {
                widget.set_min_numeric_value(f64::from(min));
                widget.set_max_numeric_value(f64::from(max));
                if let Some(visible) = grip.intersect(paint.bounds) {
                    widget.set_bounds(bounds(visible));
                } else {
                    widget.set_bounds(bounds(paint.bounds));
                }
            } else {
                widget.set_bounds(bounds(paint.bounds));
            }
            let ax_id = self.accessible_id(id);
            let ax_owner = NodeId::from_a11y_number(ax_id.0);
            indices.insert(id.storage_key(), nodes.len());
            nodes[parent].1.push_child(ax_id);
            let index = nodes.len();
            nodes.push((ax_id, widget));
            match retained {
                #[cfg(all(target_os = "linux", feature = "linux-native-shell-experiment"))]
                Some(Widget::TextField(field)) => text_runs::project(&mut nodes, index, field),
                Some(Widget::Table(table)) => table.ax_children(
                    &mut nodes,
                    index,
                    ax_owner,
                    paint.layout_bounds,
                    paint.bounds,
                    scale,
                ),
                Some(Widget::VirtualGrid(grid)) => grid_cells(
                    &mut nodes,
                    index,
                    grid,
                    ax_owner,
                    paint.layout_bounds,
                    paint.bounds,
                    scale,
                ),
                Some(Widget::Outline(outline)) => outline_rows(
                    &mut nodes,
                    index,
                    outline,
                    ax_owner,
                    paint.layout_bounds,
                    paint.bounds,
                    scale,
                ),
                Some(Widget::List(list)) => rows(
                    &mut nodes,
                    index,
                    list,
                    ax_owner,
                    paint.layout_bounds,
                    paint.bounds,
                    (scale, input_allowed, self.is_select_chip_list(id)),
                ),
                _ => {}
            }
        }
        let focus = scene
            .focus()
            .filter(|&id| self.accepts_input_owner(scene, id))
            .filter(|id| indices.contains_key(&id.storage_key()))
            .map_or(ROOT, |id| self.accessible_id(id));
        let mut tree = TreeInfo::new(ROOT);
        tree.toolkit_name = Some("pixelui".into());
        tree.toolkit_version = Some(env!("CARGO_PKG_VERSION").into());
        TreeUpdate {
            tree: Some(tree),
            tree_id: TreeId::ROOT,
            nodes,
            focus,
        }
    }

    pub(crate) fn ax_action(
        &mut self,
        scene: &mut Scene,
        request: ActionRequest,
        scale: f64,
    ) -> Option<WidgetMessage> {
        if request.target_tree != TreeId::ROOT || request.target_node == ROOT {
            return None;
        }
        if request.target_node.0 & TABLE_TAG == TABLE_TAG {
            if request.action != Action::Click {
                return None;
            }
            let owner = table_ax::owner(request.target_node);
            let id = self.resolve_accessible_id(AxId(owner.a11y_number()))?;
            let spec = scene.accessible_node(id)?;
            let clip = scene.widget_clip(id)?;
            let Some(Widget::Table(table)) = self.by_node.get_mut(&id) else {
                return None;
            };
            let (changed, event) =
                table.ax_click(id, request.target_node, spec.bounds, clip, scale)?;
            let _ = scene.set_focus(Some(id));
            if changed {
                scene.invalidate_content(id);
            }
            return event;
        }
        if request.target_node.0 & ROW_TAG != 0 {
            let owner = AxId((request.target_node.0 & !ROW_TAG) >> 32);
            let list_node = self.resolve_accessible_id(owner)?;
            let row = RowIndex(request.target_node.0 as u32 as usize);
            let (spec, clip) = (
                scene.accessible_node(list_node)?,
                scene.widget_clip(list_node)?,
            );
            #[cfg(feature = "text-widgets")]
            if self.tree_result_composing(list_node) {
                return None;
            }
            if let Some(Widget::Outline(tree)) = self.by_node.get_mut(&list_node) {
                let action =
                    tree.rows(spec.bounds, clip, scale)
                        .find_map(|(source, item, _)| {
                            if tree.model().ax_row_id(source) != Some(row.0 as u32) {
                                return None;
                            }
                            match request.action {
                                Action::Click => Some(OutlineAction::Select(item.key)),
                                Action::Expand if item.expanded == Some(false) => {
                                    Some(OutlineAction::SetExpanded {
                                        key: item.key,
                                        expanded: true,
                                    })
                                }
                                Action::Collapse if item.expanded == Some(true) => {
                                    Some(OutlineAction::SetExpanded {
                                        key: item.key,
                                        expanded: false,
                                    })
                                }
                                _ => None,
                            }
                        })?;
                let (changed, event) = tree.apply(list_node, spec.bounds, scale, action);
                if changed {
                    scene.invalidate_content(list_node);
                }
                let _ = scene.set_focus(Some(list_node));
                #[cfg(feature = "text-widgets")]
                return self.tree_result_message(scene, event).ok().flatten();
                #[cfg(not(feature = "text-widgets"))]
                return event;
            }
            #[cfg(feature = "text-widgets")]
            if self.asset_grid_composing(list_node) {
                return None;
            }
            if let Some(Widget::VirtualGrid(grid)) = self.by_node.get_mut(&list_node) {
                let shape = grid.geometry(spec.bounds, scale);
                if request.action != Action::Click {
                    return None;
                }
                let source = grid.cells(shape, clip).find_map(|(index, _, _)| {
                    (grid.ax_row_id(index) == Some(row.0 as u32)).then_some(index)
                })?;
                let _ = scene.set_focus(Some(list_node));
                let (changed, event) = grid.select(list_node, shape, source);
                if changed {
                    scene.invalidate_content(list_node);
                }
                #[cfg(feature = "text-widgets")]
                {
                    let event = event.or_else(|| grid.asset_activation(list_node));
                    return self.asset_grid_message(scene, event, true).ok().flatten();
                }
                #[cfg(not(feature = "text-widgets"))]
                return event;
            }
            #[cfg(feature = "text-widgets")]
            if self.suggestion_composition_active(list_node) {
                // Do not retire the query's live mark by moving focus first.
                return None;
            }
            let Some(Widget::List(list)) = self.by_node.get_mut(&list_node) else {
                return None;
            };
            let visible = list.visible_rows(spec.bounds, clip, scale);
            if request.action != Action::Click
                || list.is_section(row)
                || list.is_disabled_row(row)
                || !list
                    .display_of(row)
                    .is_some_and(|index| visible.range.contains(&(index as u64)))
            {
                return None;
            }
            if self.key_press.is_some_and(|press| press.node == list_node) {
                self.key_press = None;
            }
            if self.list_press.is_some_and(|press| press.node == list_node)
                && self
                    .list_press
                    .take()
                    .is_some_and(|press| press.insertion.is_some())
            {
                scene.invalidate_content(list_node);
            }
            let _ = scene.set_focus(Some(list_node));
            if list.is_multiple() {
                scene.invalidate_content(list_node);
                let message = list.toggle_row(list_node, row);
                #[cfg(feature = "text-widgets")]
                return self.select_list_message(scene, message).ok().flatten();
                #[cfg(not(feature = "text-widgets"))]
                return message;
            }
            let activate = list.activate_on_ax_click;
            #[cfg(feature = "text-widgets")]
            let activate = activate || list.search.is_some();
            if list.selected.replace(row) != Some(row) {
                scene.invalidate_content(list_node);
                if !activate {
                    return Some(WidgetMessage::ListSelected {
                        node: list_node,
                        row,
                    });
                }
            }
            let message = Some(WidgetMessage::ListActivated {
                node: list_node,
                row,
            });
            let message = self.picker_list_message(scene, message);
            #[cfg(feature = "text-widgets")]
            {
                let message = self.combo_list_message(scene, message).ok()?;
                return self.select_list_message(scene, message).ok().flatten();
            }
            #[cfg(not(feature = "text-widgets"))]
            return message;
        }
        let node = self.resolve_accessible_id(request.target_node)?;
        let spec = scene.accessible_node(node)?;
        let control = self.enabled(node);
        if !self.accepts_input_owner(scene, node) {
            return None;
        }
        #[cfg(feature = "text-widgets")]
        if self.number_ax_spec(node).is_some()
            && matches!(request.action, Action::Increment | Action::Decrement)
        {
            return self
                .number_key(
                    scene,
                    node,
                    if request.action == Action::Increment {
                        Key::Up
                    } else {
                        Key::Down
                    },
                )
                .flatten();
        }
        if request.action == Action::ShowContextMenu && scene.modal_root().is_none() {
            let menu = *self.context_menus.get(&node)?;
            self.open_context_menu(scene, menu, None).ok()?;
            return None;
        }
        if request.action == Action::Focus {
            let _ = scene.set_focus(Some(node));
            return None;
        }
        if self.custom.contains_key(&node) {
            let message = self.custom.ax_event(
                scene,
                node,
                request.action,
                spec.hit_testable || spec.focusable,
            );
            return self.toast_button_message(scene, message).ok().flatten();
        }
        let widget = self.by_node.get_mut(&node);
        #[cfg(any(
            all(target_os = "linux", feature = "linux-native-shell-experiment"),
            all(target_os = "macos", feature = "macos-native-shell-experiment")
        ))]
        if let Some(Widget::TextField(field)) = widget {
            return match text_value::replace(field, scene, node, request)? {
                WidgetMessage::TextChanged { node, revision } => {
                    self.text_edit_message(scene, node, revision)
                }
                message => Some(message),
            };
        }
        if let Some(Widget::PixelCanvas(canvas)) = widget
            && request.action == Action::Click
        {
            let texel = canvas.center_texel(spec.bounds, scene.widget_clip(node)?, scale)?;
            return Some(WidgetMessage::CanvasPicked { node, texel });
        }
        if let Some(Widget::Splitter(split)) = widget {
            let value = match request.action {
                Action::Increment => split.relative_share(500)?,
                Action::Decrement => split.relative_share(-500)?,
                Action::SetValue => split.ax_set_share(match request.data? {
                    ActionData::NumericValue(value)
                        if value.fract() == 0. && (0. ..=10_000.).contains(&value) =>
                    {
                        value as u16
                    }
                    ActionData::Value(value) => value.parse().ok()?,
                    _ => return None,
                })?,
                _ => return None,
            };
            let event = split.change(node, value).ok().flatten()?;
            scene.invalidate_content(node);
            return Some(event);
        }
        if let Some(Widget::ScrollArea(area)) = widget {
            let page = matches!(request.data, Some(ActionData::ScrollUnit(ScrollUnit::Page)));
            if area.ax_scroll(spec.bounds, scale, request.action, page) {
                scene.invalidate_content(node);
            }
            return None;
        }
        if let Some(Widget::VirtualGrid(grid)) = widget {
            let page = matches!(request.data, Some(ActionData::ScrollUnit(ScrollUnit::Page)));
            if grid.ax_scroll(spec.bounds, scale, request.action, page) {
                scene.invalidate_content(node);
            }
            return None;
        }
        if let Some(Widget::Outline(outline)) = widget {
            let page = matches!(request.data, Some(ActionData::ScrollUnit(ScrollUnit::Page)));
            if outline.ax_scroll(spec.bounds, scale, request.action, page) {
                scene.invalidate_content(node);
            }
            return None;
        }
        if let Some(Widget::Table(table)) = widget {
            let page = matches!(request.data, Some(ActionData::ScrollUnit(ScrollUnit::Page)));
            if table.ax_scroll(spec.bounds, scale, request.action, page) {
                scene.invalidate_content(node);
            }
            return None;
        }
        if let Some(Widget::List(list)) = widget {
            let up = match request.action {
                Action::ScrollUp => true,
                Action::ScrollDown => false,
                _ => return None,
            };
            let (row, content, viewport) = list.dimensions(spec.bounds, scale);
            let delta = if matches!(request.data, Some(ActionData::ScrollUnit(ScrollUnit::Page))) {
                i64::from(viewport)
            } else {
                row as i64
            };
            if list
                .scroll
                .scroll(if up { -delta } else { delta }, content, viewport)
            {
                scene.invalidate_content(node);
            }
            return None;
        }
        let (id, kind) = control?;
        let action = match (request.action, kind) {
            (
                Action::Click,
                ControlKind::Button(_)
                | ControlKind::Link
                | ControlKind::Check { .. }
                | ControlKind::Toggle { .. }
                | ControlKind::Disclosure { .. }
                | ControlKind::Tab { .. }
                | ControlKind::Segment { .. }
                | ControlKind::Radio { .. },
            ) => ControlAction::Activate,
            (Action::Increment, ControlKind::Slider(_) | ControlKind::Stepper(_)) => {
                ControlAction::Step(StepDirection::Increase)
            }
            (Action::Decrement, ControlKind::Slider(_) | ControlKind::Stepper(_)) => {
                ControlAction::Step(StepDirection::Decrease)
            }
            (Action::SetValue, ControlKind::Slider(_) | ControlKind::Stepper(_)) => {
                let value = match request.data? {
                    ActionData::NumericValue(value)
                        if value.fract() == 0.
                            && value >= f64::from(i32::MIN)
                            && value <= f64::from(i32::MAX) =>
                    {
                        value as i32
                    }
                    ActionData::Value(text) => text.parse().ok()?,
                    _ => return None,
                };
                ControlAction::SetValue(value)
            }
            _ => return None,
        };
        if action == ControlAction::Activate {
            return self
                .activate(scene, node)
                .ok()
                .flatten()
                .and_then(|event| self.control_message(scene, event).ok().flatten());
        }
        self.emit(scene, id, action)
            .ok()
            .flatten()
            .and_then(|event| self.control_message(scene, event).ok().flatten())
    }
}

fn named(role: Role, label: &str) -> Node {
    let mut node = Node::new(role);
    node.set_label(label);
    node
}

fn bounds(rect: RectPx) -> Rect {
    Rect::new(
        rect.left.into(),
        rect.top.into(),
        rect.right.into(),
        rect.bottom.into(),
    )
}

fn control(state: ControlSpec, label: &str, in_menu: bool) -> Node {
    let role = match (state.kind, in_menu) {
        (ControlKind::Button(_) | ControlKind::Link, true) => Role::MenuItem,
        (ControlKind::Check { .. } | ControlKind::Toggle { .. }, true) => Role::MenuItemCheckBox,
        (ControlKind::Radio { .. } | ControlKind::Segment { .. }, true) => Role::MenuItemRadio,
        (ControlKind::Button(_), false) => Role::Button,
        (ControlKind::Link, false) => Role::Link,
        (ControlKind::Check { .. }, false) => Role::CheckBox,
        (ControlKind::Radio { .. } | ControlKind::Segment { .. }, false) => Role::RadioButton,
        (ControlKind::Toggle { .. }, false) => Role::Switch,
        (ControlKind::Disclosure { .. }, _) => Role::DisclosureTriangle,
        (ControlKind::Tab { .. }, _) => Role::Tab,
        (ControlKind::Slider(_), _) => Role::Slider,
        (ControlKind::Stepper(_), _) => Role::SpinButton,
    };
    let mut node = named(role, label);
    match state.kind {
        ControlKind::Button(_) | ControlKind::Link => {}
        ControlKind::Disclosure { expanded } => node.set_expanded(expanded),
        ControlKind::Tab { selected, .. } => node.set_selected(selected),
        ControlKind::Check { checked }
        | ControlKind::Toggle { checked }
        | ControlKind::Segment {
            selected: checked, ..
        }
        | ControlKind::Radio {
            selected: checked, ..
        } => {
            node.set_toggled(if checked {
                Toggled::True
            } else {
                Toggled::False
            });
        }
        ControlKind::Slider(slider) | ControlKind::Stepper(slider) => {
            node.set_numeric_value(slider.value.into());
            node.set_min_numeric_value(slider.min.into());
            node.set_max_numeric_value(slider.max.into());
            node.set_numeric_value_step(slider.step.into());
        }
    }
    if !state.enabled {
        node.set_disabled();
    } else if matches!(state.kind, ControlKind::Slider(_) | ControlKind::Stepper(_)) {
        for action in [Action::Increment, Action::Decrement, Action::SetValue] {
            node.add_action(action);
        }
    } else {
        node.add_action(Action::Click);
    }
    node
}

fn grid_cells(
    nodes: &mut Vec<(AxId, Node)>,
    index: usize,
    grid: &VirtualGrid,
    parent: NodeId,
    layout: RectPx,
    clip: RectPx,
    scale: f64,
) {
    let shape = grid.geometry(layout, scale);
    grid.ax_state(&mut nodes[index].1, shape);
    let id = parent.a11y_number();
    if id >= MAX_OWNER {
        return;
    }
    for (source, item, area) in grid.cells(shape, clip) {
        let Some(area) = area.intersect(clip) else {
            continue;
        };
        let Some(child) = grid.ax_row_id(source) else {
            continue;
        };
        let child_id = AxId(ROW_TAG | (id << 32) | u64::from(child));
        let mut child = named(Role::GridCell, &item.label);
        child.set_bounds(bounds(area));
        child.set_row_index(source / shape.columns);
        child.set_column_index(source % shape.columns);
        let selected = grid.selected() == Some(item.key);
        child.set_selected(grid.is_chosen(item.key));
        child.add_action(Action::Click);
        nodes[index].1.push_child(child_id);
        if selected {
            nodes[index].1.set_active_descendant(child_id);
        }
        nodes.push((child_id, child));
    }
}

fn outline_rows(
    nodes: &mut Vec<(AxId, Node)>,
    index: usize,
    tree: &OutlineView,
    parent: NodeId,
    layout: RectPx,
    clip: RectPx,
    scale: f64,
) {
    let id = parent.a11y_number();
    if id >= MAX_OWNER {
        return;
    }
    for (source, row, area) in tree.rows(layout, clip, scale) {
        let Some(source) = tree.model().ax_row_id(source) else {
            continue;
        };
        let Some(area) = area.intersect(clip) else {
            continue;
        };
        let child_id = AxId(ROW_TAG | (id << 32) | u64::from(source));
        let mut child = named(Role::TreeItem, row.label);
        child.set_bounds(bounds(area));
        child.set_selected(row.selected);
        child.set_level((row.depth as usize).saturating_add(1));
        child.add_action(Action::Click);
        if let Some(expanded) = row.expanded {
            child.set_expanded(expanded);
            child.add_action(if expanded {
                Action::Collapse
            } else {
                Action::Expand
            });
        }
        nodes[index].1.push_child(child_id);
        if row.selected {
            nodes[index].1.set_active_descendant(child_id);
        }
        nodes.push((child_id, child));
    }
}

fn rows(
    nodes: &mut Vec<(AxId, Node)>,
    index: usize,
    list: &List,
    parent: NodeId,
    layout: RectPx,
    clip: RectPx,
    (scale, input_allowed, chips): (f64, bool, bool),
) {
    let id = parent.a11y_number();
    // Reserve separate list/table row namespaces; once the owner field is exhausted,
    // retain the container and scrolling instead of reusing virtual identities.
    if id >= MAX_OWNER {
        return;
    }
    let visible = list.visible_rows(layout, clip, scale);
    for row in visible.range.clone() {
        let area = visible.rect(layout, row);
        let Some(area) = area.intersect(clip) else {
            continue;
        };
        let Some(row_index) = list.source_at(row as usize) else {
            continue;
        };
        let section = list.is_section(row_index);
        let label = list.label(row_index).expect("live list row");
        let mut child = if chips {
            named(Role::Button, &format!("Remove {label}"))
        } else {
            named(
                if section {
                    Role::Heading
                } else {
                    Role::ListBoxOption
                },
                label,
            )
        };
        child.set_bounds(bounds(area));
        if !section {
            if !chips {
                child.set_selected(list.is_selected(row_index));
            }
            if input_allowed && !list.is_disabled_row(row_index) {
                child.add_action(Action::Click);
            } else {
                child.set_disabled();
            }
        }
        let child_id = AxId(ROW_TAG | (id << 32) | row_index.0 as u64);
        nodes[index].1.push_child(child_id);
        if list.selected == Some(row_index) {
            nodes[index].1.set_active_descendant(child_id);
        }
        nodes.push((child_id, child));
    }
}

#[cfg(test)]
mod tests;
