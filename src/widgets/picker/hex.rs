use super::*;
use crate::text::{Edit, Revision, TextOptions};

const HINT: &str = "#RRGGBB or #RRGGBBAA";
const INVALID: &str = "Invalid hex: 6 or 8 digits";

fn parse(text: &str) -> Option<Rgba> {
    let digits = text.trim().strip_prefix('#')?;
    if !matches!(digits.len(), 6 | 8) || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |index| u8::from_str_radix(&digits[index..index + 2], 16).ok();
    Some(Rgba {
        red: byte(0)?,
        green: byte(2)?,
        blue: byte(4)?,
        alpha: if digits.len() == 8 { byte(6)? } else { 255 },
    })
}

fn format(color: Rgba) -> String {
    let Rgba {
        red,
        green,
        blue,
        alpha,
    } = color;
    format!("#{red:02X}{green:02X}{blue:02X}{alpha:02X}")
}

#[derive(Clone, Copy)]
pub(super) struct Hex {
    pub(super) field: NodeId,
    hint: NodeId,
    apply: ControlId,
}

impl Hex {
    pub(super) fn composing(self, widgets: &Widgets) -> bool {
        widgets
            .text_field(self.field)
            .is_some_and(TextField::composing)
    }

    pub(super) fn read(self, widgets: &Widgets) -> Option<Rgba> {
        parse(widgets.text_editor(self.field)?.text())
    }

    pub(super) fn reset(
        self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        color: Rgba,
    ) -> Result<(), WidgetError> {
        let text = format(color);
        if widgets
            .text_editor(self.field)
            .is_some_and(|editor| editor.text() != text)
        {
            widgets.edit_text(scene, self.field, Edit::ReplaceAll(&text))?;
        }
        self.validate(scene, widgets, true)
    }

    fn validate(
        self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        valid: bool,
    ) -> Result<(), WidgetError> {
        widgets.set_label(
            scene,
            self.hint,
            (if valid { HINT } else { INVALID }).into(),
        )?;
        widgets.perform(scene, self.apply, ControlAction::SetEnabled(valid))?;
        Ok(())
    }
}

pub(super) struct Entry {
    pub(super) fields: [LayoutNode<'static>; 2],
    field: NodeId,
    hint: NodeId,
}

impl Entry {
    pub(super) fn hint(&self) -> LayoutNode<'static> {
        LayoutNode::Leaf {
            node: self.hint,
            preferred: LogicalSize {
                width: 280,
                height: 17,
            },
        }
    }
}

impl Builder<'_> {
    pub(super) fn hex_entry(&mut self, value: Rgba) -> Result<Entry, WidgetError> {
        let (label, caption) = self.label("Hex", 38, 27)?;
        let editor = TextField::new(
            TextOptions {
                max_document_bytes: 64,
                ..TextOptions::default()
            },
            format(value),
        )
        .map_err(WidgetError::Text)?;
        let (field, leaf) = self.leaf(Widget::TextField(Box::new(editor)), 240, 27)?;
        self.widgets.label_field(self.scene, field, Some(label))?;
        let (hint, _) = self.label(HINT, 280, 17)?;
        self.widgets
            .set_text_role(self.scene, hint, TextRole::Hint)?;
        Ok(Entry {
            fields: [caption, leaf],
            field,
            hint,
        })
    }

    pub(super) fn bind_hex(&mut self, entry: &Entry, apply: Control) -> Result<Hex, WidgetError> {
        let commands: Vec<_> = self
            .parts
            .iter()
            .filter_map(|&(node, _)| self.widgets.control_parts(node).map(|(id, _, _)| id))
            .collect();
        self.widgets
            .bind_text_submit(self.scene, entry.field, Some(apply.id))?;
        self.widgets
            .set_text_action_guards(self.scene, entry.field, &commands)?;
        self.parts.push((entry.field, Part::Hex));
        Ok(Hex {
            field: entry.field,
            hint: entry.hint,
            apply: apply.id,
        })
    }
}

impl Widgets {
    pub(crate) fn text_edit_message(
        &mut self,
        scene: &mut Scene,
        field: NodeId,
        revision: Revision,
    ) -> Option<WidgetMessage> {
        let Some(&(node, Part::Hex)) = self.picker_parts.get(&field) else {
            return Some(WidgetMessage::TextChanged {
                node: field,
                revision,
            });
        };
        let mut picker = self.pickers.remove(&node)?;
        let result = if picker.live(scene, node)
            && let Model::Color(color) = &mut picker.model
        {
            self.preview_hex(scene, color)
        } else {
            Ok(None)
        };
        self.pickers.insert(node, picker);
        result
            .ok()
            .flatten()
            .map(|change| WidgetMessage::PickerChanged { node, change })
    }

    fn preview_hex(
        &mut self,
        scene: &mut Scene,
        color: &mut Color,
    ) -> Result<Option<PickerChange>, WidgetError> {
        let Some(hex) = color.hex.filter(|hex| !hex.composing(self)) else {
            return Ok(None);
        };
        let value = hex.read(self);
        hex.validate(scene, self, value.is_some())?;
        let Some(value) = value.filter(|&value| value != color.draft.current()) else {
            return Ok(None);
        };
        let change = color.edit(ColorEdit::Pick(value));
        // Keep the user's spelling and caret until they apply, cancel, or use another control.
        color.sync_visual(scene, self)?;
        Ok(Some(PickerChange::Color(change)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_six_or_eight_ascii_hex_digits_after_hash() {
        let value = Rgba {
            red: 0x12,
            green: 0xAB,
            blue: 0,
            alpha: 0x80,
        };
        assert_eq!(parse(" \t#12aB0080 "), Some(value));
        assert_eq!(
            parse("#12AB00"),
            Some(Rgba {
                alpha: 255,
                ..value
            })
        );
        assert_eq!(format(value), "#12AB0080");
        for invalid in [
            "",
            "#",
            "#FF",
            "#1234567",
            "#123456789",
            "123456",
            "#12Ａ4",
            "#-22334",
            "#12 456",
            "＃123456",
        ] {
            assert_eq!(parse(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn setting_a_picker_color_is_atomic_during_composition_and_recovers_invalid_input() {
        let mut scene = Scene::new(RectPx {
            left: 0,
            top: 0,
            right: 320,
            bottom: 480,
        })
        .unwrap();
        let mut widgets = Widgets::new(Theme::default()).unwrap();
        let initial = parse("#123456").unwrap();
        let replacement = parse("#00FACE80").unwrap();
        let picker = widgets
            .mount_picker(
                &mut scene,
                None,
                PickerSpec::ColorWithHex {
                    value: initial,
                    palette: &[],
                },
            )
            .unwrap();
        let Model::Color(color) = &widgets.pickers.get(&picker.node).unwrap().model else {
            panic!()
        };
        let hex = color.hex.unwrap();
        widgets
            .text_field_mut(hex.field)
            .unwrap()
            .preedit("12", None);
        assert!(matches!(
            widgets.set_picker_value(&mut scene, picker.node, PickerValue::Color(replacement)),
            Err(WidgetError::Text(crate::text::TextError::CompositionActive))
        ));
        assert_eq!(
            widgets.picker_value(&scene, picker.node),
            Some(PickerValue::Color(initial))
        );
        assert_eq!(hex.read(&widgets), Some(initial));
        widgets.text_field_mut(hex.field).unwrap().cancel();

        widgets
            .edit_text(&mut scene, hex.field, Edit::ReplaceAll("#12"))
            .unwrap();
        let revision = widgets.text_editor(hex.field).unwrap().revision();
        assert_eq!(
            widgets.text_edit_message(&mut scene, hex.field, revision),
            None
        );
        assert!(!widgets.state(hex.apply).unwrap().enabled);
        widgets
            .set_picker_value(&mut scene, picker.node, PickerValue::Color(replacement))
            .unwrap();
        assert_eq!(
            widgets.picker_value(&scene, picker.node),
            Some(PickerValue::Color(replacement))
        );
        assert_eq!(widgets.text_editor(hex.field).unwrap().text(), "#00FACE80");
        assert!(widgets.state(hex.apply).unwrap().enabled);
    }
}
