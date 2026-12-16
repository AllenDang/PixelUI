//! User-supplied assets only: no enumeration, decoding or I/O during selection.
use super::*;
use crate::text::{Edit, TextOptions};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub struct AssetItem {
    pub key: RowKey,
    pub label: String,
    pub kind: String,
    pub thumbnail: Option<Image>,
    pub preview: Option<Image>,
}

pub struct AssetSpec {
    pub items: Vec<AssetItem>,
    pub mode: ListSelectionMode,
    pub selected: Vec<RowKey>,
}

/// An application-supplied Unicode sequence. No built-in emoji data is required.
pub struct SymbolItem {
    pub key: RowKey,
    pub glyph: String,
    pub name: String,
    pub category: String,
    pub keywords: String,
}

pub(super) struct Symbols {
    pub(super) target: NodeId,
    glyphs: BTreeMap<RowKey, Arc<str>>,
    recent: Vec<RowKey>,
    only_recent: bool,
}

struct Entry {
    label: String,
    kind: String,
    search: String,
    thumb: Option<Arc<Image>>,
    preview: Option<Arc<Image>>,
}

struct Catalog {
    order: Vec<RowKey>,
    entries: BTreeMap<RowKey, Entry>,
    kinds: Vec<String>,
}

impl Catalog {
    fn new(items: Vec<AssetItem>) -> Result<Self, WidgetError> {
        if items.len() > 16_384 {
            return Err(WidgetError::InvalidPicker);
        }
        let mut order = Vec::with_capacity(items.len());
        let mut entries = BTreeMap::new();
        let mut kinds = BTreeSet::new();
        for item in items {
            Widgets::check_label(&item.label)?;
            Widgets::check_label(&item.kind)?;
            if item.label.is_empty() || item.kind.is_empty() || item.kind.len() > 128 {
                return Err(WidgetError::InvalidPicker);
            }
            kinds.insert(item.kind.clone());
            let search = format!("{} {}", item.label.to_lowercase(), item.kind.to_lowercase());
            let entry = Entry {
                label: item.label,
                kind: item.kind,
                search,
                thumb: item.thumbnail.map(Arc::new),
                preview: item.preview.map(Arc::new),
            };
            if entries.insert(item.key, entry).is_some() {
                return Err(WidgetError::InvalidPicker);
            }
            order.push(item.key);
        }
        Ok(Self {
            order,
            entries,
            kinds: kinds.into_iter().collect(),
        })
    }
}

pub(super) struct Asset {
    pub(super) saved: Vec<RowKey>,
    draft: Vec<RowKey>,
    cursor: Option<RowKey>,
    catalog: Catalog,
    mode: ListSelectionMode,
    pub(super) query: NodeId,
    pub(super) results: [NodeId; 2],
    kind: NodeId,
    view: NodeId,
    preview: NodeId,
    status: NodeId,
    type_filter: usize,
    grid: bool,
    pub(super) symbols: Option<Symbols>,
}

impl Asset {
    fn set_cursor(&mut self, key: RowKey, selected: Option<bool>) {
        if !self.catalog.entries.contains_key(&key) {
            return;
        }
        self.cursor = Some(key);
        if let Some(selected) = selected {
            if self.mode == ListSelectionMode::Single {
                self.draft.clear();
                self.draft.push(key);
            } else {
                match (self.draft.binary_search(&key), selected) {
                    (Ok(i), false) => {
                        self.draft.remove(i);
                    }
                    (Err(i), true) => self.draft.insert(i, key),
                    _ => {}
                }
            }
        }
    }

    pub(super) fn sync(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        let query = widgets
            .text_editor(self.query)
            .ok_or(WidgetError::InvalidPicker)?
            .text()
            .trim()
            .to_lowercase();
        let filter = self
            .type_filter
            .checked_sub(1)
            .and_then(|i| self.catalog.kinds.get(i));
        let mut rows = Vec::new();
        let mut cells = Vec::new();
        let mut thumbs = BTreeMap::new();
        let mut glyphs = BTreeMap::new();
        let mut selected = Vec::new();
        let mut cursor = None;
        let order = self
            .symbols
            .as_ref()
            .filter(|symbols| symbols.only_recent)
            .map_or(self.catalog.order.as_slice(), |symbols| {
                symbols.recent.as_slice()
            });
        for &key in order {
            let item = &self.catalog.entries[&key];
            if !item.search.contains(&query) || filter.is_some_and(|kind| *kind != item.kind) {
                continue;
            }
            rows.push(ListRow::item(key, &item.label));
            cells.push(GridItem {
                key,
                label: item.label.clone(),
                swatch: None,
            });
            if let Some(image) = &item.thumb {
                thumbs.insert(key, Arc::clone(image));
            }
            if let Some(glyph) = self
                .symbols
                .as_ref()
                .and_then(|symbols| symbols.glyphs.get(&key))
            {
                glyphs.insert(key, Arc::clone(glyph));
            }
            if self.draft.binary_search(&key).is_ok() {
                selected.push(key);
            }
            if self.cursor == Some(key) {
                cursor = Some(key);
            }
        }
        let found = rows.len();
        let [list, grid] = self.results;
        widgets.replace_list_rows(scene, list, rows)?;
        widgets.set_list_selection_keys(scene, list, &selected)?;
        if self.mode == ListSelectionMode::Multiple
            && let Some(key) = cursor
        {
            widgets.keep_asset_list_cursor(scene, list, key)?;
        }
        widgets.replace_grid_items(scene, grid, cells)?;
        widgets.set_grid_selection(scene, grid, cursor.or_else(|| selected.first().copied()))?;
        if let Some(Widget::VirtualGrid(grid)) = widgets.by_node.get_mut(&grid) {
            grid.set_asset_marks(
                thumbs,
                self.draft.clone(),
                self.mode == ListSelectionMode::Multiple,
            );
            grid.set_symbol_glyphs(glyphs);
        }
        scene.invalidate_content(grid);
        widgets.set_label(
            scene,
            self.kind,
            format!(
                "{} ›",
                filter.map_or(
                    if self.symbols.is_some() {
                        "All categories"
                    } else {
                        "All types"
                    },
                    String::as_str
                )
            ),
        )?;
        widgets.set_label(
            scene,
            self.view,
            match &self.symbols {
                Some(symbols) if symbols.only_recent => "Show catalog",
                Some(_) => "Show recent",
                None if self.grid => "Show list",
                None => "Show grid",
            }
            .into(),
        )?;
        widgets.set_label(
            scene,
            self.status,
            if let Some(symbols) = &self.symbols {
                if found == 0 && symbols.only_recent {
                    "No matching recent symbols".into()
                } else if found == 0 {
                    "No matching symbols".into()
                } else {
                    format!("{found} symbols · choose one to insert")
                }
            } else if found == 0 {
                format!("No assets · {} selected", self.draft.len())
            } else {
                format!("{found} assets · {} selected", self.draft.len())
            },
        )?;
        scene.set_visible(list, !self.grid)?;
        scene.set_visible(grid, self.grid)?;
        self.sync_preview(scene, widgets)
    }

    fn sync_preview(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        let item = self.cursor.and_then(|key| self.catalog.entries.get(&key));
        widgets.set_label(
            scene,
            self.preview,
            item.map_or("Preview", |item| item.label.as_str()).into(),
        )?;
        scene.invalidate_content(self.preview);
        Ok(())
    }

    fn revert(&mut self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        self.draft.clone_from(&self.saved);
        self.cursor = self.saved.first().copied();
        self.type_filter = 0;
        if let Some(symbols) = &mut self.symbols {
            symbols.only_recent = false;
        }
        if widgets
            .text_editor(self.query)
            .is_some_and(|field| !field.text().is_empty())
        {
            widgets.edit_text(scene, self.query, Edit::ReplaceAll(""))?;
        }
        self.sync(scene, widgets)
    }
}

impl Builder<'_> {
    fn asset_editor(
        &mut self,
        catalog: Catalog,
        spec: (ListSelectionMode, Vec<RowKey>),
        symbols: Option<Symbols>,
    ) -> Result<Mounted, WidgetError> {
        let (mode, selected) = spec;
        let mut field = TextField::new(
            TextOptions {
                max_document_bytes: 512,
                ..TextOptions::default()
            },
            String::new(),
        )
        .map_err(WidgetError::Text)?;
        let (list, list_leaf) = self.leaf(
            Widget::List(
                List::from_rows(24, vec![])?
                    .with_selection_mode(mode)
                    .with_ax_click_activation(),
            ),
            320,
            144,
        )?;
        let (grid, grid_leaf) = self.leaf(
            Widget::VirtualGrid(Box::new(VirtualGrid::new(
                LogicalSize {
                    width: 101,
                    height: if symbols.is_some() { 57 } else { 68 },
                },
                3,
                vec![],
            )?)),
            320,
            144,
        )?;
        field.suggestions = symbols.is_none().then_some(list);
        let (query, query_leaf) = self.leaf(Widget::TextField(Box::new(field)), 320, 27)?;
        if let Some(Widget::List(view)) = self.widgets.by_node.get_mut(&list) {
            view.search = Some(query);
        }
        let (caption, caption_leaf) = self.label(
            if symbols.is_some() {
                "Search symbols"
            } else {
                "Search assets"
            },
            320,
            18,
        )?;
        self.widgets.label_field(self.scene, query, Some(caption))?;
        #[cfg(feature = "accessibility")]
        if symbols.is_some() {
            self.widgets
                .set_accessible_name(self.scene, grid, "Symbols".into())?;
        }
        let (kind, kind_leaf) = self.control(Part::AssetType, "All types", button(), 176, 26)?;
        let (view, view_leaf) = self.control(Part::AssetView, "Show grid", button(), 144, 26)?;
        let (status, status_leaf) = self.label("", 320, 18)?;
        let (preview, preview_leaf) =
            self.label("Preview", 320, if symbols.is_some() { 24 } else { 91 })?;
        self.parts.extend([
            (list, Part::AssetList),
            (grid, Part::AssetGrid),
            (query, Part::AssetQuery),
            (preview, Part::AssetPreview),
        ]);
        let guards: Vec<_> = self
            .parts
            .iter()
            .filter_map(|&(node, _)| self.widgets.control_parts(node).map(|(id, _, _)| id))
            .collect();
        self.widgets
            .set_text_action_guards(self.scene, query, &guards)?;
        let rows = [
            caption_leaf,
            query_leaf,
            LayoutNode::Row {
                children: &[kind_leaf, view_leaf],
                gap: GAP,
            },
            LayoutNode::Layer {
                children: &[list_leaf, grid_leaf],
            },
            status_leaf,
            preview_leaf,
        ];
        self.measure(
            Model::Asset(Box::new(Asset {
                cursor: selected.first().copied(),
                saved: selected.clone(),
                draft: selected,
                catalog,
                mode,
                query,
                results: [list, grid],
                kind: kind.node,
                view: view.node,
                preview,
                status,
                type_filter: 0,
                grid: symbols.is_some(),
                symbols,
            })),
            &LayoutNode::Column {
                children: &rows,
                gap: GAP,
            },
        )
    }
}

impl Widgets {
    /// Mount an asset catalog without scanning or opening files. Apply commits keys.
    pub fn mount_asset_picker(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        label: &str,
        spec: AssetSpec,
    ) -> Result<Picker, WidgetError> {
        let catalog = Catalog::new(spec.items)?;
        let mut keys = spec.selected;
        keys.sort_unstable();
        if keys.windows(2).any(|pair| pair[0] == pair[1])
            || !keys.iter().all(|key| catalog.entries.contains_key(key))
            || (keys.len() > 1 && spec.mode == ListSelectionMode::Single)
        {
            return Err(WidgetError::InvalidPicker);
        }
        self.mount_anchored_picker(
            scene,
            parent,
            label,
            popover::PopupOptions {
                footer: true,
                saved_time: None,
                minimum_width: 210,
            },
            |widgets, scene, clip, footer| {
                widgets.mount_picker_body(scene, Some(clip), footer, |build| {
                    build.asset_editor(catalog, (spec.mode, keys), None)
                })
            },
        )
    }

    /// Mount a symbol grid that inserts one exact Unicode sequence into `target`.
    pub fn mount_symbol_picker(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        label: &str,
        target: NodeId,
        items: Vec<SymbolItem>,
    ) -> Result<Picker, WidgetError> {
        if !scene.contains_node(target) || self.text_field(target).is_none() || items.len() > 16_384
        {
            return Err(WidgetError::InvalidPicker);
        }
        let mut glyphs = BTreeMap::new();
        let mut assets = Vec::with_capacity(items.len());
        let mut keywords = Vec::with_capacity(items.len());
        for item in items {
            Self::check_label(&item.keywords)?;
            if item.glyph.is_empty()
                || item.glyph.len() > 128
                || item.glyph.chars().any(char::is_control)
            {
                return Err(WidgetError::InvalidPicker);
            }
            glyphs.insert(item.key, Arc::<str>::from(item.glyph));
            keywords.push((item.key, item.keywords));
            assets.push(AssetItem {
                key: item.key,
                label: item.name,
                kind: item.category,
                thumbnail: None,
                preview: None,
            });
        }
        let mut catalog = Catalog::new(assets)?;
        for (key, keywords) in keywords {
            let entry = catalog
                .entries
                .get_mut(&key)
                .expect("catalog validated keys");
            entry.search = format!(
                "{} {} {}",
                entry.search,
                glyphs[&key],
                keywords.to_lowercase()
            );
        }
        let symbols = Symbols {
            target,
            glyphs,
            recent: Vec::new(),
            only_recent: false,
        };
        self.mount_anchored_picker(
            scene,
            parent,
            label,
            popover::PopupOptions {
                footer: true,
                saved_time: None,
                minimum_width: 210,
            },
            |widgets, scene, clip, footer| {
                if let Some([insert, _]) = footer {
                    widgets.set_label(scene, insert.node, "Insert".into())?;
                }
                widgets.mount_picker_body(scene, Some(clip), footer, |build| {
                    build.asset_editor(
                        catalog,
                        (ListSelectionMode::Single, Vec::new()),
                        Some(symbols),
                    )
                })
            },
        )
    }

    pub(in crate::widgets) fn symbol_trigger_blocked(
        &self,
        scene: &Scene,
        trigger: NodeId,
    ) -> bool {
        let Some(&editor) = self.picker_aliases.get(&trigger) else {
            return false;
        };
        matches!(self.pickers.get(&editor).map(|picker| &picker.model), Some(Model::Asset(asset)) if asset.symbols.as_ref().is_some_and(|symbols| !scene.contains_node(symbols.target) || self.text_field(symbols.target).is_none_or(TextField::composing)))
    }

    pub fn asset_picker_keys(&self, scene: &Scene, node: NodeId) -> Option<&[RowKey]> {
        let node = self.picker_editor(node);
        let picker = self
            .pickers
            .get(&node)
            .filter(|picker| picker.live(scene, node))?;
        match &picker.model {
            Model::Asset(asset) if asset.symbols.is_none() => Some(&asset.saved),
            _ => None,
        }
    }

    pub fn replace_asset_items(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        items: Vec<AssetItem>,
    ) -> Result<(), WidgetError> {
        let catalog = Catalog::new(items)?;
        let node = self.picker_editor(node);
        self.with_asset(scene, node, |asset, scene, widgets| {
            if asset.symbols.is_some() {
                return Err(WidgetError::InvalidPicker);
            }
            asset.saved.retain(|key| catalog.entries.contains_key(key));
            asset.draft.retain(|key| catalog.entries.contains_key(key));
            asset.cursor = asset.cursor.filter(|key| catalog.entries.contains_key(key));
            asset.type_filter = 0;
            asset.catalog = catalog;
            asset.sync(scene, widgets)
        })?;
        self.sync_picker_popup_label(scene, node)
    }

    fn with_asset<T>(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        action: impl FnOnce(&mut Asset, &mut Scene, &mut Self) -> Result<T, WidgetError>,
    ) -> Result<T, WidgetError> {
        let mut picker = self
            .pickers
            .remove(&editor)
            .ok_or(WidgetError::UnknownNode { node: editor })?;
        let result = if picker.live(scene, editor)
            && let Model::Asset(asset) = &mut picker.model
        {
            action(asset, scene, self)
        } else {
            Err(WidgetError::InvalidPicker)
        };
        self.pickers.insert(editor, picker);
        result
    }

    pub(super) fn asset_event(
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
        if matches!(part, Part::Apply)
            && self.pickers.get(&editor).is_some_and(
                |picker| matches!(&picker.model, Model::Asset(asset) if asset.symbols.is_some()),
            )
        {
            return self.apply_symbol(scene, editor, popup);
        }
        let committed = self.with_asset(scene, editor, |asset, scene, widgets| {
            if widgets
                .text_field(asset.query)
                .is_some_and(TextField::composing)
            {
                return Ok(None);
            }
            match part {
                Part::Apply => {
                    let changed = asset.saved != asset.draft;
                    asset.saved.clone_from(&asset.draft);
                    asset.revert(scene, widgets)?;
                    Ok(Some(changed))
                }
                Part::Cancel => {
                    asset.revert(scene, widgets)?;
                    Ok(Some(false))
                }
                Part::AssetType => {
                    asset.type_filter = (asset.type_filter + 1) % (asset.catalog.kinds.len() + 1);
                    asset.sync(scene, widgets)?;
                    Ok(None)
                }
                Part::AssetView => {
                    if let Some(symbols) = &mut asset.symbols {
                        symbols.only_recent = !symbols.only_recent;
                        asset.type_filter = 0;
                        asset.sync(scene, widgets)?;
                        return Ok(None);
                    }
                    asset.grid = !asset.grid;
                    if let Some(field) = widgets.text_field_mut(asset.query) {
                        field.suggestions = (!asset.grid).then_some(asset.results[0]);
                    }
                    asset.sync(scene, widgets)?;
                    Ok(None)
                }
                _ => Ok(None),
            }
        })?;
        if let Some(changed) = committed {
            self.sync_picker_popup_label(scene, editor)?;
            self.close_overlay(scene, popup)?;
            return Ok(changed.then_some(WidgetMessage::AssetChanged { node: trigger }));
        }
        Ok(None)
    }

    fn apply_symbol(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        popup: NodeId,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let target = self.with_asset(scene, editor, |asset, scene, widgets| {
            let Some(symbols) = &mut asset.symbols else {
                return Ok(None);
            };
            if widgets
                .text_field(asset.query)
                .is_some_and(TextField::composing)
            {
                return Ok(None);
            }
            let Some(&key) = asset.draft.first() else {
                return Ok(None);
            };
            let target = symbols.target;
            let Some(glyph) = symbols.glyphs.get(&key) else {
                return Ok(None);
            };
            let edited = match widgets.edit_text(scene, target, Edit::Insert(glyph)) {
                Ok(changed) => changed,
                Err(
                    WidgetError::Text(_)
                    | WidgetError::UnknownNode { .. }
                    | WidgetError::NotTextField { .. },
                ) => {
                    widgets.set_label(
                        scene,
                        asset.status,
                        "Cannot insert into the target field".into(),
                    )?;
                    return Ok(None);
                }
                Err(error) => return Err(error),
            };
            symbols.recent.retain(|&recent| recent != key);
            symbols.recent.insert(0, key);
            symbols.recent.truncate(24);
            asset.revert(scene, widgets)?;
            Ok(Some((target, edited)))
        })?;
        let Some((target, edited)) = target else {
            return Ok(None);
        };
        self.close_overlay(scene, popup)?;
        if scene.widget_clip(target).is_some() {
            let _ = self.focus_widget(scene, Some(target));
        }
        if edited && let Some(revision) = self.text_editor(target).map(|editor| editor.revision()) {
            return Ok(self.text_edit_message(scene, target, revision));
        }
        Ok(None)
    }

    pub(super) fn dismiss_asset(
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
        self.with_asset(scene, editor, Asset::revert)?;
        self.close_overlay(scene, popup)
    }

    pub(in crate::widgets) fn refresh_asset_query(
        &mut self,
        scene: &mut Scene,
        query: NodeId,
    ) -> bool {
        let Some(&(editor, Part::AssetQuery)) = self.picker_parts.get(&query) else {
            return false;
        };
        let _ = self.with_asset(scene, editor, |asset, scene, widgets| {
            asset.sync(scene, widgets)
        });
        true
    }

    pub(in crate::widgets) fn asset_list_message(
        &mut self,
        scene: &mut Scene,
        message: Option<WidgetMessage>,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let (node, row, action) = match message {
            Some(WidgetMessage::ListSelected { node, row }) => (node, row, None),
            Some(WidgetMessage::ListSelectionChanged {
                node,
                row,
                selected,
            }) => (node, row, Some(Some(selected))),
            Some(WidgetMessage::ListActivated { node, row }) => (node, row, Some(None)),
            _ => return Ok(message),
        };
        let Some(&(editor, Part::AssetList)) = self.picker_parts.get(&node) else {
            return Ok(message);
        };
        if let Some(key) = self.list_row_key(node, row) {
            self.update_asset_pick(scene, editor, key, action)?;
        }
        Ok(None)
    }

    pub(in crate::widgets) fn asset_grid_message(
        &mut self,
        scene: &mut Scene,
        message: Option<WidgetMessage>,
        activate: bool,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let Some(WidgetMessage::GridSelected { node, key }) = message else {
            return Ok(message);
        };
        let Some(&(editor, Part::AssetGrid)) = self.picker_parts.get(&node) else {
            return Ok(message);
        };
        self.update_asset_pick(scene, editor, key, activate.then_some(None))?;
        Ok(None)
    }

    fn update_asset_pick(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        key: RowKey,
        action: Option<Option<bool>>,
    ) -> Result<(), WidgetError> {
        if self
            .picker_popover(editor)
            .is_none_or(|popover| scene.modal_root() != Some(popover.popup))
        {
            return Ok(());
        }
        self.with_asset(scene, editor, |asset, scene, widgets| {
            if widgets
                .text_field(asset.query)
                .is_some_and(TextField::composing)
            {
                return Ok(());
            }
            let selected = action.map(|selected| {
                selected.unwrap_or_else(|| asset.draft.binary_search(&key).is_err())
            });
            asset.set_cursor(key, selected);
            if action.is_some() {
                asset.sync(scene, widgets)
            } else {
                asset.sync_preview(scene, widgets)
            }
        })
    }

    pub(in crate::widgets) fn asset_grid_composing(&self, node: NodeId) -> bool {
        let Some(&(editor, Part::AssetGrid)) = self.picker_parts.get(&node) else {
            return false;
        };
        matches!(self.pickers.get(&editor).map(|picker| &picker.model), Some(Model::Asset(asset)) if self.text_field(asset.query).is_some_and(TextField::composing))
    }

    pub(in crate::widgets) fn asset_preview(&self, node: NodeId) -> Option<&Image> {
        let &(editor, Part::AssetPreview) = self.picker_parts.get(&node)? else {
            return None;
        };
        let Model::Asset(asset) = &self.pickers.get(&editor)?.model else {
            return None;
        };
        let item = asset.catalog.entries.get(&asset.cursor?)?;
        item.preview.as_deref().or(item.thumb.as_deref())
    }
}
