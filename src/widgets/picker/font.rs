//! Font selection keeps system catalog identities separate from the editable draft.
use std::{
    collections::BTreeMap,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::text::{Edit, TextOptions};
use cosmic_text::{Attrs, Family, fontdb};

use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontValue {
    pub family: String,
    /// PostScript face name; an empty name requests the family's regular face.
    pub face: String,
    /// Logical pixels, 8–72.
    pub size: u16,
}

struct Face {
    key: RowKey,
    name: String,
    search: String,
    weight: fontdb::Weight,
    style: fontdb::Style,
    stretch: fontdb::Stretch,
    mono: bool,
}

struct FontFamily {
    key: RowKey,
    name: String,
    search: String,
    faces: Vec<Face>,
}

struct Catalog(Vec<FontFamily>);

impl Catalog {
    fn load() -> Arc<Self> {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(Self::from_faces(db.faces()))
    }

    fn from_faces<'a>(faces: impl Iterator<Item = &'a fontdb::FaceInfo>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let key = || RowKey(NEXT.fetch_add(1, Ordering::Relaxed));
        let mut families: BTreeMap<String, BTreeMap<String, Face>> = BTreeMap::new();
        for face in faces {
            let Some((family, _)) = face.families.first() else {
                continue;
            };
            let name = &face.post_script_name;
            if family.is_empty()
                || family.starts_with('.')
                || name.is_empty()
                || Widgets::check_label(family).is_err()
                || Widgets::check_label(name).is_err()
            {
                continue;
            }
            families
                .entry(family.clone())
                .or_default()
                .entry(name.clone())
                .or_insert_with(|| Face {
                    key: key(),
                    name: name.clone(),
                    search: name.to_lowercase(),
                    weight: face.weight,
                    style: face.style,
                    stretch: face.stretch,
                    mono: face.monospaced,
                });
        }
        let mut families: Vec<_> = families
            .into_iter()
            .map(|(name, faces)| {
                let mut faces: Vec<_> = faces.into_values().collect();
                faces.sort_by_key(|face| {
                    (
                        face.style != fontdb::Style::Normal,
                        face.weight.0.abs_diff(400),
                        face.stretch != fontdb::Stretch::Normal,
                    )
                });
                FontFamily {
                    key: key(),
                    search: name.to_lowercase(),
                    name,
                    faces,
                }
            })
            .collect();
        families.sort_by(|a, b| a.search.cmp(&b.search));
        if families.is_empty() {
            families.push(FontFamily {
                key: key(),
                name: "System default".into(),
                search: "system default".into(),
                faces: vec![Face {
                    key: key(),
                    name: "Regular".into(),
                    search: "regular".into(),
                    weight: fontdb::Weight::NORMAL,
                    style: fontdb::Style::Normal,
                    stretch: fontdb::Stretch::Normal,
                    mono: false,
                }],
            });
        }
        Self(families)
    }

    fn resolve(&self, value: &FontValue) -> FontValue {
        let family = self
            .0
            .iter()
            .find(|family| family.name == value.family)
            .or_else(|| {
                self.0
                    .iter()
                    .find(|family| family.name == "Arial" || family.name == "DejaVu Sans")
            })
            .unwrap_or(&self.0[0]);
        let face = family
            .faces
            .iter()
            .find(|face| face.name == value.face)
            .unwrap_or(&family.faces[0]);
        FontValue {
            family: family.name.clone(),
            face: face.name.clone(),
            size: value.size,
        }
    }
}

pub(super) struct Font {
    pub(super) saved: FontValue,
    draft: FontValue,
    catalog: Arc<Catalog>,
    pub(super) query: NodeId,
    family: NodeId,
    face: NodeId,
    preview: NodeId,
    mono: Control,
    size: Control,
    only_mono: bool,
}

impl Font {
    fn selected_family(&self) -> &FontFamily {
        self.catalog
            .0
            .iter()
            .find(|family| family.name == self.draft.family)
            .expect("resolved font family")
    }

    fn visible_faces<'a>(
        &self,
        family: &'a FontFamily,
    ) -> impl Iterator<Item = &'a Face> + use<'a> {
        let mono = self.only_mono;
        family.faces.iter().filter(move |face| !mono || face.mono)
    }

    pub(super) fn sync(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        let query = widgets
            .text_editor(self.query)
            .ok_or(WidgetError::InvalidPicker)?
            .text()
            .trim()
            .to_lowercase();
        let active = self.selected_family();
        let mut selected = None;
        let mut rows: Vec<_> = self
            .catalog
            .0
            .iter()
            .filter(|&family| {
                self.visible_faces(family)
                    .any(|face| family.search.contains(&query) || face.search.contains(&query))
            })
            .map(|family| {
                if family.key == active.key {
                    selected = Some(family.key);
                }
                ListRow::item(family.key, &family.name)
            })
            .collect();
        if rows.is_empty() {
            rows.push(ListRow::section(RowKey(u64::MAX), "No matching fonts"));
        }
        widgets.replace_list_rows(scene, self.family, rows)?;
        widgets.set_list_selection_keys(scene, self.family, selected.as_slice())?;
        let mut selected = None;
        let mut rows: Vec<_> = self
            .visible_faces(active)
            .map(|face| {
                if face.name == self.draft.face {
                    selected = Some(face.key);
                }
                ListRow::item(face.key, &face.name)
            })
            .collect();
        if rows.is_empty() {
            rows.push(ListRow::section(RowKey(u64::MAX), "No matching faces"));
        }
        widgets.replace_list_rows(scene, self.face, rows)?;
        widgets.set_list_selection_keys(scene, self.face, selected.as_slice())?;
        widgets.perform(
            scene,
            self.mono.id,
            ControlAction::SetChecked(self.only_mono),
        )?;
        widgets.perform(
            scene,
            self.size.id,
            ControlAction::SetValue(i32::from(self.draft.size)),
        )?;
        scene.invalidate_content(self.preview);
        Ok(())
    }

    pub(super) fn revert(
        &mut self,
        scene: &mut Scene,
        widgets: &mut Widgets,
    ) -> Result<(), WidgetError> {
        self.draft.clone_from(&self.saved);
        self.only_mono = false;
        if widgets
            .text_editor(self.query)
            .is_some_and(|query| !query.text().is_empty())
        {
            widgets.edit_text(scene, self.query, Edit::ReplaceAll(""))?;
        }
        Ok(())
    }
}

impl Builder<'_> {
    fn font_editor(&mut self, value: FontValue, sample: &str) -> Result<Mounted, WidgetError> {
        static SYSTEM: OnceLock<Arc<Catalog>> = OnceLock::new();
        let catalog = SYSTEM.get_or_init(Catalog::load).clone();
        let saved = catalog.resolve(&value);
        let (family, family_leaf) = self.leaf(
            Widget::List(List::from_rows(24, vec![])?.with_ax_click_activation()),
            165,
            144,
        )?;
        let (face, face_leaf) = self.leaf(
            Widget::List(List::from_rows(24, vec![])?.with_ax_click_activation()),
            165,
            144,
        )?;
        let mut text = TextField::new(
            TextOptions {
                max_document_bytes: 512,
                ..TextOptions::default()
            },
            String::new(),
        )
        .map_err(WidgetError::Text)?;
        text.suggestions = Some(family);
        let (query, search_leaf) = self.leaf(Widget::TextField(Box::new(text)), 260, 28)?;
        for node in [family, face] {
            if let Some(Widget::List(view)) = self.widgets.by_node.get_mut(&node) {
                view.search = Some(query);
            }
        }
        let (caption, caption_leaf) = self.label("Find family or style", 260, 18)?;
        self.widgets.label_field(self.scene, query, Some(caption))?;
        #[cfg(feature = "accessibility")]
        {
            self.widgets
                .set_accessible_name(self.scene, family, "Families".into())?;
            self.widgets
                .set_accessible_name(self.scene, face, "Faces".into())?;
        }
        let (mono, mono_leaf) = self.control(
            Part::FontMono,
            "Monospace",
            ControlKind::Check { checked: false },
            165,
            27,
        )?;
        let (size, size_leaf) = self.control(
            Part::FontSize,
            "Size",
            ControlKind::Stepper(SteppedValue {
                min: 8,
                max: 72,
                step: 1,
                value: saved.size.into(),
            }),
            165,
            27,
        )?;
        let (preview, preview_leaf) = self.label(sample, 330, 90)?;
        self.parts.extend([
            (query, Part::FontQuery),
            (family, Part::FontFamily),
            (face, Part::FontFace),
            (preview, Part::FontPreview),
        ]);
        let commands: Vec<_> = self
            .parts
            .iter()
            .filter_map(|&(node, _)| self.widgets.control_parts(node).map(|(id, _, _)| id))
            .collect();
        self.widgets
            .set_text_action_guards(self.scene, query, &commands)?;
        let rows = [
            caption_leaf,
            search_leaf,
            LayoutNode::Row {
                children: &[family_leaf, face_leaf],
                gap: GAP,
            },
            LayoutNode::Row {
                children: &[mono_leaf, size_leaf],
                gap: GAP,
            },
            preview_leaf,
        ];
        self.measure(
            Model::Font(Box::new(Font {
                draft: saved.clone(),
                saved,
                catalog,
                query,
                family,
                face,
                preview,
                mono,
                size,
                only_mono: false,
            })),
            &LayoutNode::Column {
                children: &rows,
                gap: GAP,
            },
        )
    }
}

impl Widgets {
    pub fn mount_font_picker(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        label: &str,
        sample: &str,
        value: FontValue,
    ) -> Result<Picker, WidgetError> {
        Self::check_label(sample)?;
        if !(8..=72).contains(&value.size) {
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
                    build.font_editor(value, sample)
                })
            },
        )
    }

    pub fn font_picker_value(&self, scene: &Scene, node: NodeId) -> Option<&FontValue> {
        let node = self.picker_editor(node);
        let picker = self
            .pickers
            .get(&node)
            .filter(|picker| picker.live(scene, node))?;
        match &picker.model {
            Model::Font(font) => Some(&font.saved),
            _ => None,
        }
    }

    /// Refresh installed faces; keep the chosen face when available, otherwise resolve a fallback.
    pub fn refresh_font_picker(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
    ) -> Result<(), WidgetError> {
        let editor = self.picker_editor(node);
        self.with_font(scene, editor, |font, _, _| {
            font.catalog = Catalog::load();
            font.saved = font.catalog.resolve(&font.saved);
            font.draft = font.catalog.resolve(&font.draft);
            Ok(())
        })?;
        self.sync_picker_popup_label(scene, editor)
    }

    pub(super) fn with_font<T>(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        action: impl FnOnce(&mut Font, &mut Scene, &mut Self) -> Result<T, WidgetError>,
    ) -> Result<T, WidgetError> {
        let mut picker = self
            .pickers
            .remove(&editor)
            .ok_or(WidgetError::UnknownNode { node: editor })?;
        let result = if picker.live(scene, editor)
            && let Model::Font(font) = &mut picker.model
        {
            action(font, scene, self).and_then(|value| {
                font.sync(scene, self)?;
                Ok(value)
            })
        } else {
            Err(WidgetError::InvalidPicker)
        };
        self.pickers.insert(editor, picker);
        result
    }

    pub(super) fn font_event(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        trigger: NodeId,
        popup: NodeId,
        part: Part,
        change: ControlChange,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let committed = self.with_font(scene, editor, |font, scene, widgets| {
            if widgets
                .text_field(font.query)
                .is_some_and(TextField::composing)
            {
                return Ok(None);
            }
            match (part, change) {
                (Part::Apply, ControlChange::Activated) => {
                    let changed = font.saved != font.draft;
                    font.saved.clone_from(&font.draft);
                    font.revert(scene, widgets)?;
                    Ok(Some(changed))
                }
                (Part::Cancel, ControlChange::Activated) => {
                    font.revert(scene, widgets)?;
                    Ok(Some(false))
                }
                (Part::FontMono, ControlChange::Checked(mono)) => {
                    font.only_mono = mono;
                    Ok(None)
                }
                (Part::FontSize, ControlChange::Value(size)) => {
                    font.draft.size = size.clamp(8, 72) as u16;
                    Ok(None)
                }
                _ => Ok(None),
            }
        })?;
        if let Some(changed) = committed {
            self.sync_picker_popup_label(scene, editor)?;
            self.close_overlay(scene, popup)?;
            return Ok(changed.then_some(WidgetMessage::FontChanged { node: trigger }));
        }
        Ok(None)
    }

    pub(super) fn dismiss_font(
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
        self.with_font(scene, editor, Font::revert)?;
        self.close_overlay(scene, popup)
    }

    pub(in crate::widgets) fn refresh_font_query(
        &mut self,
        scene: &mut Scene,
        query: NodeId,
    ) -> bool {
        let Some(&(editor, Part::FontQuery)) = self.picker_parts.get(&query) else {
            return false;
        };
        let _ = self.with_font(scene, editor, |_, _, _| Ok(()));
        true
    }

    pub(super) fn font_list_event(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        node: NodeId,
        row: RowIndex,
        part: Part,
    ) -> Option<()> {
        let opened = self
            .picker_popover(editor)
            .is_some_and(|popover| scene.modal_root() == Some(popover.popup));
        if !opened || self.suggestion_composition_active(node) {
            return None;
        }
        let key = self.list_row_key(node, row)?;
        self.with_font(scene, editor, |font, _, _| {
            let selected = match part {
                Part::FontFamily => font
                    .catalog
                    .0
                    .iter()
                    .find(|family| family.key == key)
                    .and_then(|family| {
                        font.visible_faces(family)
                            .next()
                            .map(|face| (family.name.clone(), face.name.clone()))
                    }),
                Part::FontFace => font
                    .visible_faces(font.selected_family())
                    .find(|face| face.key == key)
                    .map(|face| (font.draft.family.clone(), face.name.clone())),
                _ => None,
            };
            if let Some((family, face)) = selected {
                font.draft.family = family;
                font.draft.face = face;
            }
            Ok(())
        })
        .ok()
    }

    pub(in crate::widgets) fn picker_font_sample(&self, node: NodeId) -> Option<(u16, Attrs<'_>)> {
        let &(editor, Part::FontPreview) = self.picker_parts.get(&node)? else {
            return None;
        };
        let Model::Font(font) = &self.pickers.get(&editor)?.model else {
            return None;
        };
        let family = font.selected_family();
        let face = family
            .faces
            .iter()
            .find(|face| face.name == font.draft.face)?;
        let attrs = Attrs::new()
            .family(Family::Name(&family.name))
            .weight(face.weight)
            .style(face.style)
            .stretch(face.stretch);
        Some((font.draft.size, attrs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_keeps_exact_faces_and_uses_regular_when_the_requested_face_disappears() {
        let make = |name: &str, weight| fontdb::FaceInfo {
            id: fontdb::ID::dummy(),
            source: fontdb::Source::File("unused.ttf".into()),
            index: 0,
            families: vec![("Example".into(), fontdb::Language::English_UnitedStates)],
            post_script_name: name.into(),
            style: fontdb::Style::Normal,
            weight,
            stretch: fontdb::Stretch::Normal,
            monospaced: true,
        };
        let regular = make("Example-Regular", fontdb::Weight::NORMAL);
        let bold = make("Example-Bold", fontdb::Weight::BOLD);
        let catalog = Catalog::from_faces([&bold, &regular].into_iter());
        let saved = FontValue {
            family: "Example".into(),
            face: "Example-Bold".into(),
            size: 24,
        };
        assert_eq!(catalog.resolve(&saved), saved);
        let refresh = Catalog::from_faces([&regular].into_iter());
        assert_eq!(refresh.resolve(&saved).face, "Example-Regular");
        let empty = Catalog::from_faces(std::iter::empty());
        assert_eq!(empty.resolve(&saved).family, "System default");
    }
}
