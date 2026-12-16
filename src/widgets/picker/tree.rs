//! A single keyed forest powers the expandable and successive-level views.
use super::*;
use crate::text::{Edit, TextOptions};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreePickerMode {
    Tree,
    Cascade,
}

pub struct TreePickerSpec {
    pub items: Vec<OutlineItem>,
    pub mode: TreePickerMode,
    pub allow_branches: bool,
    pub selected: Option<RowKey>,
}

pub(super) struct Tree {
    model: OutlineModel,
    mode: TreePickerMode,
    allow_branches: bool,
    saved: Option<RowKey>,
    draft: Option<RowKey>,
    parent: Option<RowKey>,
    pub(super) query: NodeId,
    results: NodeId,
    path: NodeId,
    back: Option<Control>,
    apply: ControlId,
}

fn forest(items: Vec<OutlineItem>) -> Result<OutlineModel, WidgetError> {
    if items.len() > 16_384 {
        return Err(WidgetError::InvalidPicker);
    }
    OutlineModel::new(items).map_err(|_| WidgetError::InvalidPicker)
}

fn path_to(model: &OutlineModel, key: RowKey) -> Vec<RowKey> {
    let mut keys = Vec::new();
    let mut next = Some(key);
    while let Some(key) = next {
        keys.push(key);
        next = model.parent(key);
    }
    keys.reverse();
    keys
}

fn path_label(model: &OutlineModel, key: RowKey) -> String {
    let mut label = String::new();
    for key in path_to(model, key) {
        let Some(item) = model.picker_item(key) else {
            break;
        };
        if !label.is_empty() {
            label.push_str(" / ");
        }
        if label.len() + item.label.len() > 240 {
            let end = item
                .label
                .floor_char_boundary(240_usize.saturating_sub(label.len()));
            label.push_str(&item.label[..end]);
            label.push('…');
            break;
        }
        label.push_str(&item.label);
    }
    label
}

impl Tree {
    fn eligible(&self, key: RowKey) -> bool {
        self.model.picker_item(key).is_some()
            && (self.allow_branches || !self.model.picker_branch(key))
    }

    pub(super) fn label(&self) -> String {
        self.saved
            .map_or("No selection".into(), |key| path_label(&self.model, key))
    }

    pub(super) fn sync(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        let query = widgets
            .text_editor(self.query)
            .ok_or(WidgetError::InvalidPicker)?
            .text()
            .trim()
            .to_lowercase();
        let search = !query.is_empty();
        let mut matches = BTreeSet::new();
        if search {
            for item in self.model.picker_items() {
                if item.label.to_lowercase().contains(&query) {
                    matches.insert(item.key);
                }
            }
        }
        let mut visible = matches.clone();
        if search && self.mode == TreePickerMode::Tree {
            for key in matches.iter().copied() {
                let mut parent = self.model.parent(key);
                while let Some(key) = parent {
                    if !visible.insert(key) {
                        break;
                    }
                    parent = self.model.parent(key);
                }
            }
        }
        let found = match self.mode {
            TreePickerMode::Tree => {
                let draft_path: BTreeSet<_> = self
                    .draft
                    .into_iter()
                    .flat_map(|key| path_to(&self.model, key))
                    .collect();
                let rows: Vec<_> = self
                    .model
                    .picker_items()
                    .iter()
                    .filter(|item| !search || visible.contains(&item.key))
                    .map(|item| OutlineItem {
                        key: item.key,
                        parent: item.parent,
                        label: item.label.clone(),
                        expanded: search || item.expanded || draft_path.contains(&item.key),
                    })
                    .collect();
                let count = rows.len();
                widgets.replace_picker_outline(scene, self.results, rows)?;
                if let Some(key) = self.draft.filter(|&key| {
                    widgets
                        .outline_model(self.results)
                        .and_then(|view| view.visible_index(key))
                        .is_some()
                }) {
                    widgets
                        .edit_outline(scene, self.results, OutlineAction::Select(key))
                        .map_err(|_| WidgetError::InvalidPicker)?;
                }
                count
            }
            TreePickerMode::Cascade => {
                let mut selected = None;
                let rows: Vec<_> = self
                    .model
                    .picker_items()
                    .iter()
                    .filter(|item| {
                        if search {
                            matches.contains(&item.key)
                        } else {
                            item.parent == self.parent
                        }
                    })
                    .map(|item| {
                        let mut label = if search {
                            path_label(&self.model, item.key)
                        } else {
                            item.label.clone()
                        };
                        if self.model.picker_branch(item.key) && label.len() < MAX_LABEL_BYTES - 5 {
                            label.push_str("  ›");
                        }
                        if self.draft == Some(item.key) {
                            selected = self.draft;
                        }
                        ListRow::item(item.key, label)
                    })
                    .collect();
                let count = rows.len();
                widgets.replace_list_rows(scene, self.results, rows)?;
                widgets.set_list_selection_keys(scene, self.results, selected.as_slice())?;
                count
            }
        };
        if let Some(back) = self.back {
            widgets.perform(
                scene,
                back.id,
                ControlAction::SetEnabled(self.parent.is_some() || search),
            )?;
        }
        widgets.perform(
            scene,
            self.apply,
            ControlAction::SetEnabled(self.draft.is_some()),
        )?;
        let path = if found == 0 {
            "No matches".into()
        } else if let Some(key) = self.parent.or(self.draft) {
            path_label(&self.model, key)
        } else {
            "Choose a path".into()
        };
        widgets.set_label(scene, self.path, path)
    }

    fn reset(&mut self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        self.draft = self.saved;
        self.parent = self.saved.and_then(|key| self.model.parent(key));
        clear_query(scene, widgets, self.query)?;
        self.sync(scene, widgets)
    }
}

fn clear_query(scene: &mut Scene, widgets: &mut Widgets, query: NodeId) -> Result<(), WidgetError> {
    if widgets
        .text_editor(query)
        .is_some_and(|field| !field.text().is_empty())
    {
        widgets.edit_text(scene, query, Edit::ReplaceAll(""))?;
    }
    Ok(())
}

impl Builder<'_> {
    fn tree_editor(
        &mut self,
        model: OutlineModel,
        mode: TreePickerMode,
        allow_branches: bool,
        selected: Option<RowKey>,
    ) -> Result<Mounted, WidgetError> {
        if selected.is_some_and(|key| {
            model.picker_item(key).is_none() || (!allow_branches && model.picker_branch(key))
        }) {
            return Err(WidgetError::InvalidPicker);
        }
        let (results, result_leaf) = match mode {
            TreePickerMode::Tree => self.leaf(
                Widget::Outline(Box::new(OutlineView::new(forest(vec![])?, 24)?)),
                320,
                168,
            )?,
            TreePickerMode::Cascade => self.leaf(
                Widget::List(List::from_rows(24, vec![])?.with_ax_click_activation()),
                320,
                168,
            )?,
        };
        let mut editor = TextField::new(
            TextOptions {
                max_document_bytes: 512,
                ..TextOptions::default()
            },
            String::new(),
        )
        .map_err(WidgetError::Text)?;
        editor.suggestions = (mode == TreePickerMode::Cascade).then_some(results);
        let (query, query_leaf) = self.leaf(Widget::TextField(Box::new(editor)), 320, 27)?;
        if let Some(Widget::List(view)) = self.widgets.by_node.get_mut(&results) {
            view.search = Some(query);
        }
        let (caption, caption_leaf) = self.label("Find in tree", 320, 19)?;
        self.widgets.label_field(self.scene, query, Some(caption))?;
        let (path, path_leaf) = self.label("Choose a path", 320, 22)?;
        let back = (mode == TreePickerMode::Cascade)
            .then(|| self.control(Part::TreeBack, "Back", button(), 320, 26))
            .transpose()?;
        let mut rows = vec![caption_leaf, query_leaf, path_leaf];
        let (back, back_leaf) = back.unzip();
        rows.extend(back_leaf);
        rows.push(result_leaf);
        self.parts
            .extend([(query, Part::TreeQuery), (results, Part::TreeResults)]);
        let apply = self
            .parts
            .iter()
            .find_map(|&(node, part)| {
                matches!(part, Part::Apply)
                    .then(|| self.widgets.control_parts(node).map(|(id, _, _)| id))
                    .flatten()
            })
            .ok_or(WidgetError::InvalidPicker)?;
        let guards: Vec<_> = self
            .parts
            .iter()
            .filter_map(|&(node, _)| self.widgets.control_parts(node).map(|(id, _, _)| id))
            .collect();
        self.widgets
            .set_text_action_guards(self.scene, query, &guards)?;
        let parent = selected.and_then(|key| model.parent(key));
        self.measure(
            Model::Tree(Box::new(Tree {
                model,
                mode,
                allow_branches,
                saved: selected,
                draft: selected,
                parent,
                query,
                results,
                path,
                back,
                apply,
            })),
            &LayoutNode::Column {
                children: &rows,
                gap: GAP,
            },
        )
    }
}

impl Widgets {
    pub fn mount_tree_picker(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        label: &str,
        spec: TreePickerSpec,
    ) -> Result<Picker, WidgetError> {
        let model = forest(spec.items)?;
        self.mount_anchored_picker(
            scene,
            parent,
            label,
            popover::PopupOptions {
                footer: true,
                saved_time: None,
                minimum_width: 180,
            },
            |widgets, scene, clip, footer| {
                widgets.mount_picker_body(scene, Some(clip), footer, |build| {
                    build.tree_editor(model, spec.mode, spec.allow_branches, spec.selected)
                })
            },
        )
    }

    /// Committed path from root to choice. An empty path means no choice yet.
    pub fn tree_picker_path(&self, scene: &Scene, node: NodeId) -> Option<Vec<RowKey>> {
        let editor = self.picker_editor(node);
        let picker = self
            .pickers
            .get(&editor)
            .filter(|picker| picker.live(scene, editor))?;
        let Model::Tree(tree) = &picker.model else {
            return None;
        };
        Some(
            tree.saved
                .map_or_else(Vec::new, |key| path_to(&tree.model, key)),
        )
    }

    pub fn replace_tree_picker_items(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        items: Vec<OutlineItem>,
    ) -> Result<(), WidgetError> {
        let editor = self.picker_editor(node);
        self.with_tree(scene, editor, |tree, scene, widgets| {
            if items.len() > 16_384 {
                return Err(WidgetError::InvalidPicker);
            }
            tree.model
                .replace_items(items)
                .map_err(|_| WidgetError::InvalidPicker)?;
            tree.saved = tree.saved.filter(|&key| tree.eligible(key));
            tree.draft = tree.draft.filter(|&key| tree.eligible(key));
            tree.parent = tree.parent.filter(|&key| tree.model.picker_branch(key));
            tree.sync(scene, widgets)
        })?;
        self.sync_picker_popup_label(scene, editor)
    }

    fn with_tree<T>(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        action: impl FnOnce(&mut Tree, &mut Scene, &mut Self) -> Result<T, WidgetError>,
    ) -> Result<T, WidgetError> {
        let mut picker = self
            .pickers
            .remove(&editor)
            .ok_or(WidgetError::UnknownNode { node: editor })?;
        let result = if picker.live(scene, editor)
            && let Model::Tree(tree) = &mut picker.model
        {
            action(tree, scene, self)
        } else {
            Err(WidgetError::InvalidPicker)
        };
        self.pickers.insert(editor, picker);
        result
    }

    pub(super) fn tree_event(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        trigger: NodeId,
        popup: NodeId,
        part: Part,
        change: ControlChange,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        if change != ControlChange::Activated {
            return Ok(None);
        }
        let committed = self.with_tree(scene, editor, |tree, scene, widgets| {
            if widgets
                .text_field(tree.query)
                .is_some_and(TextField::composing)
            {
                return Ok(None);
            }
            match part {
                Part::Apply => {
                    let changed = tree.saved != tree.draft;
                    tree.saved = tree.draft;
                    tree.reset(scene, widgets)?;
                    Ok(Some(changed))
                }
                Part::Cancel => {
                    tree.reset(scene, widgets)?;
                    Ok(Some(false))
                }
                Part::TreeBack => {
                    let searching = widgets
                        .text_editor(tree.query)
                        .is_some_and(|query| !query.text().is_empty());
                    if searching {
                        clear_query(scene, widgets, tree.query)?;
                    } else {
                        tree.parent = tree.parent.and_then(|key| tree.model.parent(key));
                    }
                    tree.sync(scene, widgets)?;
                    if scene.widget_clip(tree.results).is_some() {
                        widgets.focus_widget(scene, Some(tree.results))?;
                    }
                    Ok(None)
                }
                _ => Ok(None),
            }
        })?;
        if let Some(changed) = committed {
            self.sync_picker_popup_label(scene, editor)?;
            self.close_overlay(scene, popup)?;
            return Ok(changed.then_some(WidgetMessage::TreePickerChanged { node: trigger }));
        }
        Ok(None)
    }

    pub(super) fn dismiss_tree(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        popup: NodeId,
        query: NodeId,
        escape: bool,
    ) -> Result<(), WidgetError> {
        if let Some(field) = self.text_field_mut(query).filter(|field| field.composing()) {
            if escape {
                return Ok(());
            }
            field.cancel();
        }
        self.with_tree(scene, editor, Tree::reset)?;
        self.close_overlay(scene, popup)
    }

    pub(in crate::widgets) fn refresh_tree_query(
        &mut self,
        scene: &mut Scene,
        query: NodeId,
    ) -> bool {
        let Some(&(editor, Part::TreeQuery)) = self.picker_parts.get(&query) else {
            return false;
        };
        let _ = self.with_tree(scene, editor, |tree, scene, widgets| {
            tree.sync(scene, widgets)
        });
        true
    }

    pub(in crate::widgets) fn tree_result_composing(&self, node: NodeId) -> bool {
        let Some(&(editor, Part::TreeResults)) = self.picker_parts.get(&node) else {
            return false;
        };
        matches!(self.pickers.get(&editor).map(|picker| &picker.model), Some(Model::Tree(tree)) if self.text_field(tree.query).is_some_and(TextField::composing))
    }

    pub(in crate::widgets) fn tree_result_message(
        &mut self,
        scene: &mut Scene,
        message: Option<WidgetMessage>,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let (node, action) = match message {
            Some(WidgetMessage::OutlineChanged { node, change }) => (node, Some((false, change))),
            Some(WidgetMessage::ListActivated { node, row }) => (
                node,
                self.list_row_key(node, row)
                    .map(|key| (true, OutlineChange::Selected(key))),
            ),
            Some(WidgetMessage::ListSelected { node, .. }) => (node, None),
            _ => return Ok(message),
        };
        let Some(&(editor, Part::TreeResults)) = self.picker_parts.get(&node) else {
            return Ok(message);
        };
        if self.tree_result_composing(node)
            || self
                .picker_popover(editor)
                .is_none_or(|popover| scene.modal_root() != Some(popover.popup))
        {
            return Ok(None);
        }
        if let Some((browse, change)) = action {
            self.with_tree(scene, editor, |tree, scene, widgets| {
                match change {
                    OutlineChange::Selected(key) => {
                        if tree.eligible(key) {
                            tree.draft = Some(key);
                            widgets.perform(scene, tree.apply, ControlAction::SetEnabled(true))?;
                        }
                        if browse && tree.model.picker_branch(key) {
                            tree.parent = Some(key);
                            clear_query(scene, widgets, tree.query)?;
                            return tree.sync(scene, widgets);
                        }
                        let path = tree
                            .draft
                            .or(tree.parent)
                            .map_or("Choose a leaf".into(), |key| path_label(&tree.model, key));
                        widgets.set_label(scene, tree.path, path)?;
                    }
                    OutlineChange::Expanded { key, expanded, .. } => {
                        if widgets
                            .text_editor(tree.query)
                            .is_some_and(|query| query.text().trim().is_empty())
                        {
                            tree.model
                                .apply(OutlineAction::SetExpanded { key, expanded })
                                .map_err(|_| WidgetError::InvalidPicker)?;
                        }
                    }
                    OutlineChange::Unchanged => {}
                }
                Ok(())
            })?;
        }
        Ok(None)
    }
}
