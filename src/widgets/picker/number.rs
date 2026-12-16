//! Exact fixed-point input. Editing and committed values stay separate.
use super::*;
use crate::text::{Edit, TextOptions};

/// All numeric fields are scaled by 10^decimals; 123 at two decimals is 1.23.
pub struct NumberInputSpec {
    pub label: String,
    pub unit: Option<String>,
    pub decimals: u8,
    pub min: i64,
    pub max: i64,
    pub step: i64,
    pub value: i64,
}

fn decimal_text(raw: i64, decimals: u8) -> String {
    let sign = if raw < 0 { "-" } else { "" };
    let raw = raw.unsigned_abs();
    if decimals == 0 {
        return format!("{sign}{raw}");
    }
    let scale = 10_u64.pow(decimals.into());
    let width = usize::from(decimals);
    format!("{sign}{}.{:0width$}", raw / scale, raw % scale)
}

fn parse_decimal(text: &str, decimals: u8) -> Option<i64> {
    let text = text.trim();
    let (digits, negative) = if let Some(digits) = text.strip_prefix('-') {
        (digits, true)
    } else {
        (text.strip_prefix('+').unwrap_or(text), false)
    };
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction))
            if decimals > 0 && !fraction.is_empty() && fraction.len() <= usize::from(decimals) =>
        {
            (whole, fraction)
        }
        Some(_) => return None,
        None => (digits, ""),
    };
    if (whole.is_empty() && fraction.is_empty())
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let whole = if whole.is_empty() {
        0
    } else {
        whole.parse::<i128>().ok()?
    };
    let fraction_value = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<i128>().ok()?
    };
    let atoms = whole
        .checked_mul(10_i128.pow(decimals.into()))?
        .checked_add(fraction_value * 10_i128.pow(u32::from(decimals) - fraction.len() as u32))?;
    i64::try_from(if negative { -atoms } else { atoms }).ok()
}

pub(super) struct Number {
    spec: NumberInputSpec,
    field: NodeId,
    hint: NodeId,
    step: [Control; 2],
}

impl Number {
    fn valid(&self, value: i64) -> bool {
        (self.spec.min..=self.spec.max).contains(&value)
    }

    fn read(&self, widgets: &Widgets) -> Option<i64> {
        parse_decimal(widgets.text_editor(self.field)?.text(), self.spec.decimals)
            .filter(|&value| self.valid(value))
    }

    pub(super) fn validation(
        &self,
        scene: &mut Scene,
        widgets: &mut Widgets,
    ) -> Result<(), WidgetError> {
        let typed = self.read(widgets);
        let label = if typed.is_none() {
            "Enter a number within limits"
        } else {
            self.spec.unit.as_deref().unwrap_or("")
        };
        widgets.set_label(scene, self.hint, label.into())?;
        for (control, possible) in self.step.into_iter().zip([
            typed.is_some_and(|n| n > self.spec.min),
            typed.is_some_and(|n| n < self.spec.max),
        ]) {
            widgets.perform(scene, control.id, ControlAction::SetEnabled(possible))?;
        }
        Ok(())
    }

    pub(super) fn sync(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        let text = decimal_text(self.spec.value, self.spec.decimals);
        if widgets
            .text_editor(self.field)
            .is_some_and(|field| field.text() != text)
        {
            widgets.edit_text(scene, self.field, Edit::ReplaceAll(&text))?;
        }
        self.validation(scene, widgets)
    }
}

impl Builder<'_> {
    fn number(&mut self, spec: NumberInputSpec) -> Result<Mounted, WidgetError> {
        let (caption, caption_leaf) = self.label(&spec.label, 178, 19)?;
        let editor = TextField::new(
            TextOptions {
                max_document_bytes: 64,
                ..Default::default()
            },
            decimal_text(spec.value, spec.decimals),
        )
        .map_err(WidgetError::Text)?;
        let (field, input) = self.leaf(Widget::TextField(Box::new(editor)), 112, 28)?;
        self.widgets.label_field(self.scene, field, Some(caption))?;
        let (minus, less) = self.control(Part::NumberStep(false), "−", button(), 32, 28)?;
        let (plus, more) = self.control(Part::NumberStep(true), "+", button(), 32, 28)?;
        #[cfg(feature = "accessibility")]
        {
            self.widgets
                .set_accessible_name(self.scene, minus.node, "Decrease".into())?;
            self.widgets
                .set_accessible_name(self.scene, plus.node, "Increase".into())?;
        }
        self.widgets
            .set_text_action_guards(self.scene, field, &[minus.id, plus.id])?;
        self.parts.push((field, Part::NumberField));
        let (hint, hint_leaf) = self.label(spec.unit.as_deref().unwrap_or(""), 178, 19)?;
        self.widgets
            .set_text_role(self.scene, hint, TextRole::Hint)?;
        self.measure(
            Model::Number(Box::new(Number {
                spec,
                field,
                hint,
                step: [minus, plus],
            })),
            &LayoutNode::Column {
                children: &[
                    caption_leaf,
                    LayoutNode::Strip {
                        axis: StripAxis::Horizontal,
                        children: &[input, less, more],
                        gap: 2,
                        stretch_child: 0,
                    },
                    hint_leaf,
                ],
                gap: 1,
            },
        )
    }
}

impl Widgets {
    pub fn mount_number_input(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        spec: NumberInputSpec,
    ) -> Result<Picker, WidgetError> {
        Self::check_label(&spec.label)?;
        if let Some(unit) = &spec.unit {
            Self::check_label(unit)?;
        }
        if spec.label.is_empty()
            || spec.decimals > 9
            || spec.step <= 0
            || !(spec.min..=spec.max).contains(&spec.value)
        {
            return Err(WidgetError::InvalidPicker);
        }
        self.mount_picker_body(scene, parent, None, |build| build.number(spec))
    }

    pub fn number_value(&self, scene: &Scene, node: NodeId) -> Option<i64> {
        let picker = self
            .pickers
            .get(&node)
            .filter(|picker| picker.live(scene, node))?;
        match &picker.model {
            Model::Number(number) => Some(number.spec.value),
            _ => None,
        }
    }

    pub fn set_number_value(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        value: i64,
    ) -> Result<(), WidgetError> {
        self.with_number(scene, node, |number, scene, widgets| {
            if !number.valid(value) {
                return Err(WidgetError::InvalidPicker);
            }
            if widgets
                .text_field(number.field)
                .is_some_and(TextField::composing)
            {
                return Err(WidgetError::Text(crate::text::TextError::CompositionActive));
            }
            number.spec.value = value;
            number.sync(scene, widgets)
        })
    }

    fn with_number<T>(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        action: impl FnOnce(&mut Number, &mut Scene, &mut Self) -> Result<T, WidgetError>,
    ) -> Result<T, WidgetError> {
        let mut picker = self
            .pickers
            .remove(&node)
            .ok_or(WidgetError::UnknownNode { node })?;
        let result = if picker.live(scene, node)
            && let Model::Number(number) = &mut picker.model
        {
            action(number, scene, self)
        } else {
            Err(WidgetError::InvalidPicker)
        };
        self.pickers.insert(node, picker);
        result
    }

    pub(super) fn number_action(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        key: Key,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        self.with_number(scene, node, |number, scene, widgets| {
            if widgets
                .text_field(number.field)
                .is_some_and(TextField::composing)
            {
                return Ok(None);
            }
            if key == Key::Escape {
                number.sync(scene, widgets)?;
                return Ok(None);
            }
            let Some(value) = number.read(widgets) else {
                return Ok(None);
            };
            let next = match key {
                Key::Enter => value,
                Key::Up => value.saturating_add(number.spec.step).min(number.spec.max),
                Key::Down => value.saturating_sub(number.spec.step).max(number.spec.min),
                _ => return Ok(None),
            };
            let changed = next != number.spec.value;
            number.spec.value = next;
            number.sync(scene, widgets)?;
            Ok(changed.then_some(WidgetMessage::NumberChanged { node, value: next }))
        })
    }

    pub(crate) fn number_key(
        &mut self,
        scene: &mut Scene,
        field: NodeId,
        key: Key,
    ) -> Option<Option<WidgetMessage>> {
        let &(node, Part::NumberField) = self.picker_parts.get(&field)? else {
            return None;
        };
        if !matches!(key, Key::Enter | Key::Escape | Key::Up | Key::Down) {
            return None;
        }
        Some(self.number_action(scene, node, key).ok().flatten())
    }

    pub(in crate::widgets) fn number_edited(&mut self, scene: &mut Scene, field: NodeId) -> bool {
        let Some(&(node, Part::NumberField)) = self.picker_parts.get(&field) else {
            return false;
        };
        let _ = self.with_number(scene, node, |number, scene, widgets| {
            number.validation(scene, widgets)
        });
        true
    }

    #[cfg(feature = "accessibility")]
    pub(in crate::widgets) fn number_ax_spec(&self, field: NodeId) -> Option<&NumberInputSpec> {
        let &(node, Part::NumberField) = self.picker_parts.get(&field)? else {
            return None;
        };
        let Model::Number(number) = &self.pickers.get(&node)?.model else {
            return None;
        };
        Some(&number.spec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsing_is_exact_across_signed_extrema_and_rejects_over_precision() {
        for value in [i64::MIN, i64::MAX, -1001, -1, 0, 10_001] {
            for decimals in [0, 2, 9] {
                assert_eq!(
                    parse_decimal(&decimal_text(value, decimals), decimals),
                    Some(value)
                );
            }
        }
        assert_eq!(parse_decimal("+.5", 2), Some(50));
        assert_eq!(parse_decimal("-0.01", 2), Some(-1));
        for invalid in [
            "NaN",
            "1e3",
            "1.001",
            "--1",
            "1.",
            "１２",
            "92233720368547758.08",
        ] {
            assert_eq!(parse_decimal(invalid, 2), None, "{invalid}");
        }
    }
}
