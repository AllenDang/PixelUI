//! Editable anchor and non-modal suggestion list, with application-owned async results.
use super::select::{Options, insert, leaf, option_rows};
use super::*;
use crate::{
    layout::{LayoutNode, LogicalSize, MeasuredLayout},
    text::{Edit, TextOptions},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComboMode {
    Strict,
    FreeText,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ComboValue {
    Choice(RowKey),
    Text(String),
}

pub struct ComboSpec {
    pub label: String,
    pub options: Vec<SelectOption>,
    pub mode: ComboMode,
    pub value: Option<ComboValue>,
}

pub(super) struct Combo {
    pub(super) popup: NodeId,
    pub(super) list: NodeId,
    status: NodeId,
    mode: ComboMode,
    options: Options,
    committed: Option<ComboValue>,
    display: String,
    revision: u64,
}

impl Combo {
    fn live(&self, scene: &Scene, field: NodeId) -> bool {
        [field, self.popup, self.list, self.status]
            .into_iter()
            .all(|node| scene.contains_node(node))
    }
}

impl Widgets {
    /// Mount an editable field with anchored suggestions. Down opens or highlights; Escape cancels.
    pub fn mount_combo_box(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        spec: ComboSpec,
    ) -> Result<Picker, WidgetError> {
        Self::check_label(&spec.label)?;
        if spec.label.is_empty() {
            return Err(WidgetError::InvalidSelect);
        }
        let options = Options::new(option_rows(spec.options))?;
        let display = match spec.value.as_ref() {
            Some(ComboValue::Choice(key)) => options
                .choice(*key)
                .ok_or(WidgetError::InvalidSelect)?
                .label
                .clone(),
            Some(ComboValue::Text(text)) if spec.mode == ComboMode::FreeText => {
                Self::check_label(text)?;
                text.clone()
            }
            Some(ComboValue::Text(_)) => return Err(WidgetError::InvalidSelect),
            None => String::new(),
        };
        let field = insert(scene, parent, true, true)?;
        let popup = match scene.insert(crate::scene::NodeSpec {
            parent: None,
            visible: false,
            focusable: false,
            ..scene.widget_spec(field).expect("new combo anchor")
        }) {
            Ok(node) => node,
            Err(error) => {
                let _ = scene.remove(field);
                return Err(error.into());
            }
        };
        let built = (|| {
            let list = insert(scene, Some(popup), true, true)?;
            let status = insert(scene, Some(popup), false, false)?;
            let mut editor = TextField::new(
                TextOptions {
                    max_document_bytes: MAX_LABEL_BYTES,
                    ..TextOptions::default()
                },
                display.clone(),
            )
            .map_err(WidgetError::Text)?;
            // The editor keeps focus on arrow navigation, but shares the usual IME list guard.
            editor.suggestions = Some(list);
            self.bind_managed(scene, field, Widget::TextField(Box::new(editor)))?;
            #[cfg(feature = "accessibility")]
            self.set_accessible_name(scene, field, spec.label)?;
            self.bind_managed(scene, popup, Widget::Overlay(OverlayKind::Popup))?;
            let mut view = List::from_rows(24, Vec::new())?.with_ax_click_activation();
            view.search = Some(field);
            self.bind_managed(scene, list, Widget::List(view))?;
            self.bind_managed(
                scene,
                status,
                Widget::Label {
                    text: "No matches".into(),
                },
            )?;
            self.set_text_role(scene, status, TextRole::Hint)?;
            let children = [leaf(list, 120), leaf(status, 26)];
            let results = MeasuredLayout::measure(&LayoutNode::Layer {
                children: &children,
            })
            .map_err(|_| WidgetError::InvalidSelect)?;
            self.layout_overlay_sized(
                scene,
                popup,
                OverlayPlacement::Anchor(field),
                results,
                LogicalSize {
                    width: 270,
                    height: 120,
                },
                3,
            )?;
            Ok(Combo {
                popup,
                list,
                status,
                mode: spec.mode,
                options,
                committed: spec.value,
                display,
                revision: 0,
            })
        })();
        let state = match built {
            Ok(state) => state,
            Err(error) => {
                let _ = scene.remove(popup);
                let _ = scene.remove(field);
                return Err(error);
            }
        };
        self.combo_lists.insert(state.list, field);
        self.combos.insert(field, state);
        Ok(Picker {
            node: field,
            preferred: LogicalSize {
                width: 176,
                height: 28,
            },
        })
    }

    /// Read the saved value, not the current field text or candidate highlight.
    pub fn combo_value(&self, scene: &Scene, node: NodeId) -> Option<&ComboValue> {
        let combo = self
            .combos
            .get(&node)
            .filter(|state| state.live(scene, node))?;
        combo.committed.as_ref()
    }

    /// Accept app-supplied results only for the active ComboQuery revision. Returns false if stale.
    pub fn replace_combo_options(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        revision: u64,
        options: Vec<SelectOption>,
    ) -> Result<bool, WidgetError> {
        let Some(combo) = self
            .combos
            .get(&node)
            .filter(|state| state.live(scene, node))
        else {
            return Ok(false);
        };
        if self.active_combo != Some(node)
            || combo.revision != revision
            || scene.modal_root().is_some()
        {
            return Ok(false);
        }
        let options = Options::new(option_rows(options))?;
        if !self.sync_combo_rows(scene, node, options.matches(""), true)? {
            self.dismiss_combo(scene)?;
            return Ok(false);
        }
        Ok(true)
    }

    fn sync_combo_rows(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        rows: Vec<ListRow>,
        keep_highlight: bool,
    ) -> Result<bool, WidgetError> {
        let combo = self
            .combos
            .get(&node)
            .ok_or(WidgetError::UnknownNode { node })?;
        let (popup, list, status) = (combo.popup, combo.list, combo.status);
        let height = (rows.len().min(5) as u32 * 24).max(24) + 6;
        let empty = rows.is_empty();
        self.overlay_layouts
            .get_mut(&popup)
            .ok_or(WidgetError::InvalidSelect)?
            .preferred
            .height = height;
        if !scene.reflow(|scene| self.place_overlay(scene, popup, self.dropdown_scale))? {
            return Ok(false);
        }
        self.replace_list_rows(scene, list, rows)?;
        if !keep_highlight {
            self.set_list_selection_keys(scene, list, &[])?;
            let bounds = scene
                .widget_bounds(list)
                .ok_or(WidgetError::UnknownNode { node: list })?;
            if let Some(Widget::List(view)) = self.by_node.get_mut(&list) {
                let (_, content, viewport) = view.dimensions(bounds, self.dropdown_scale);
                if view.scroll.set_offset(0, content, viewport) {
                    scene.invalidate_content(list);
                }
            }
        } else if let Some(Widget::List(view)) = self.by_node.get(&list)
            && let Some(key) = view.selected.and_then(|row| self.list_row_key(list, row))
        {
            self.set_list_selection_keys(scene, list, &[key])?;
        }
        if empty && scene.focus() == Some(list) {
            self.focus_widget(scene, Some(node))?;
        }
        scene.set_visible(list, !empty)?;
        scene.set_visible(status, empty)?;
        Ok(true)
    }

    /// Open with local matches; each document change invalidates the previous async request.
    pub(super) fn combo_text_edited(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let Some(combo) = self.combos.get(&node) else {
            return Ok(None);
        };
        if !combo.live(scene, node)
            || scene.modal_root().is_some()
            || scene.widget_clip(node).is_none()
        {
            return Ok(None);
        }
        if self.active_combo.is_some_and(|active| active != node) {
            self.dismiss_combo(scene)?;
        }
        let combo = self.combos.get(&node).expect("live combo");
        let popup = combo.popup;
        let text = self
            .text_editor(node)
            .ok_or(WidgetError::InvalidSelect)?
            .text();
        let rows = combo.options.matches(&text.trim().to_lowercase());
        self.focus_widget(scene, Some(node))?;
        self.active_combo = Some(node);
        if !self.sync_combo_rows(scene, node, rows, false)? {
            self.dismiss_combo(scene)?;
            return Ok(None);
        }
        scene.set_visible(popup, true)?;
        scene.invalidate_content(node);
        let combo = self.combos.get_mut(&node).expect("expanded combo");
        combo.revision = combo
            .revision
            .checked_add(1)
            .ok_or(WidgetError::InvalidSelect)?;
        Ok(Some(WidgetMessage::ComboQuery {
            node,
            revision: combo.revision,
        }))
    }

    fn accept_combo(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        row: Option<RowIndex>,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let combo = self
            .combos
            .get(&node)
            .ok_or(WidgetError::UnknownNode { node })?;
        let field = self.text_field(node).ok_or(WidgetError::InvalidSelect)?;
        if self.active_combo != Some(node) || field.composing() {
            return Ok(None);
        }
        let draft = field.editor().text();
        let Some(Widget::List(list)) = self.by_node.get(&combo.list) else {
            return Ok(None);
        };
        let choice = row.or(list.selected).or_else(|| {
            if combo.mode != ComboMode::Strict {
                return None;
            }
            let mut matches = (0..list.item_count())
                .filter_map(|i| list.source_at(i))
                .filter(|&row| list.label(row).is_some_and(|label| label == draft));
            let first = matches.next()?;
            matches.next().is_none().then_some(first)
        });
        let (value, display) = if let Some(row) = choice {
            let Some((key, label)) = self.list_row_key(combo.list, row).zip(list.label(row)) else {
                return Ok(None);
            };
            (ComboValue::Choice(key), label.to_owned())
        } else if combo.mode == ComboMode::FreeText && !draft.trim().is_empty() {
            (ComboValue::Text(draft.to_owned()), draft.to_owned())
        } else {
            return Ok(None);
        };
        let changed = combo.committed.as_ref() != Some(&value);
        let combo = self.combos.get_mut(&node).expect("active combo");
        combo.committed = Some(value);
        combo.display = display;
        self.dismiss_combo(scene)?;
        self.focus_widget(scene, Some(node))?;
        Ok(changed.then_some(WidgetMessage::ComboChanged { node }))
    }

    pub(crate) fn combo_key(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        key: Key,
    ) -> Option<Option<WidgetMessage>> {
        let node = self.combo_lists.get(&node).copied().unwrap_or(node);
        let list = self.combos.get(&node)?.list;
        if !matches!(key, Key::Enter | Key::Escape | Key::Up | Key::Down) {
            return None;
        }
        if self.text_field(node).is_some_and(TextField::composing) {
            return Some(None);
        }
        if key == Key::Escape {
            if self.active_combo != Some(node) {
                return None;
            }
            let _ = self.dismiss_combo(scene);
            let _ = self.focus_widget(scene, Some(node));
            return Some(None);
        }
        if key == Key::Enter {
            return Some(self.accept_combo(scene, node, None).ok().flatten());
        }
        let opened = if self.active_combo == Some(node) {
            None
        } else {
            self.combo_text_edited(scene, node).ok().flatten()
        };
        if self.active_combo == Some(node)
            && let Some(Widget::List(view)) = self.by_node.get(&list)
            && let Some(choice) = view.next_item(key == Key::Up)
            && let Some(row) = self.list_row_key(list, choice)
        {
            let _ = self.set_list_selection_keys(scene, list, &[row]);
            scene.invalidate_content(node);
        }
        Some(opened)
    }

    pub(super) fn combo_list_message(
        &mut self,
        scene: &mut Scene,
        message: Option<WidgetMessage>,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        match message {
            Some(WidgetMessage::ListActivated { node, row })
                if self.combo_lists.get(&node).is_some() =>
            {
                let field = *self.combo_lists.get(&node).expect("combo list");
                self.accept_combo(scene, field, Some(row))
            }
            Some(WidgetMessage::ListSelected { node, .. })
                if self.combo_lists.get(&node).is_some() =>
            {
                Ok(None)
            }
            _ => Ok(message),
        }
    }

    pub(super) fn dismiss_combo(&mut self, scene: &mut Scene) -> Result<(), WidgetError> {
        let Some(node) = self.active_combo.take() else {
            return Ok(());
        };
        let Some(combo) = self.combos.get(&node) else {
            return Ok(());
        };
        if scene.contains_node(combo.popup) {
            scene.set_visible(combo.popup, false)?;
        }
        if scene.contains_node(node) {
            let display = combo.display.clone();
            if let Some(field) = self.text_field_mut(node) {
                field.cancel();
                if field.editor().text() != display {
                    field
                        .apply(Edit::ReplaceAll(&display))
                        .map_err(WidgetError::Text)?;
                }
            }
            scene.invalidate_content(node);
        }
        Ok(())
    }

    pub(super) fn combo_check_focus(
        &mut self,
        scene: &mut Scene,
        input: Input,
        hit: Option<NodeId>,
    ) -> Result<(), WidgetError> {
        let Some(node) = self.active_combo else {
            return Ok(());
        };
        let Some(combo) = self.combos.get(&node) else {
            return self.dismiss_combo(scene);
        };
        let inside =
            |target| matches!(target, Some(target) if target == node || target == combo.list);
        let outside_press = matches!(
            input,
            Input::PointerButton {
                phase: Phase::Pressed,
                ..
            }
        ) && !inside(hit)
            && hit != Some(combo.popup);
        if outside_press || !inside(scene.focus()) || scene.modal_root().is_some() {
            self.dismiss_combo(scene)?;
        }
        Ok(())
    }

    pub(super) fn reflow_combos(
        &mut self,
        scene: &mut Scene,
        scale: f64,
    ) -> Result<(), WidgetError> {
        while let Some(node) = self
            .combos
            .iter()
            .find_map(|(&node, combo)| (!combo.live(scene, node)).then_some(node))
        {
            if self.active_combo == Some(node) {
                self.dismiss_combo(scene)?;
            }
            let combo = self.combos.remove(&node).expect("registered combo");
            self.combo_lists.remove(&combo.list);
            self.overlay_layouts.remove(&combo.popup);
            for member in [node, combo.popup, combo.list, combo.status] {
                if scene.contains_node(member) {
                    scene.remove(member)?;
                }
                self.by_node.remove(&member);
                self.forget_icons(member);
                self.text_roles.remove(&member);
                #[cfg(feature = "accessibility")]
                self.accessible_names.remove(&member);
            }
        }
        self.combo_check_focus(scene, Input::WindowFocused { focused: true }, None)?;
        if let Some(popup) = self
            .active_combo
            .and_then(|node| self.combos.get(&node))
            .map(|combo| combo.popup)
            && !self.place_overlay(scene, popup, scale)?
        {
            self.dismiss_combo(scene)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
