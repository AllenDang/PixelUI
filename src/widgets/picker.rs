//! Inline pickers assembled from the retained controls and layout engine.

use super::*;
use crate::{
    controls::{ButtonStyle, RadioGroup},
    layout::{LayoutNode, LogicalSize, MeasuredLayout, Scale, StripAxis},
    scene::NodeSpec,
};

#[cfg(feature = "text-widgets")]
mod hex;

/// A picker to mount. Dates and times are civil values, not instants.
/// Color palettes are optional and may contain up to 12 named RGBA entries.
#[derive(Clone, Copy)]
pub enum PickerSpec<'a> {
    Date {
        value: CivilDate,
        week_start: Weekday,
    },
    Time(CivilTime),
    Color {
        value: Rgba,
        palette: &'a [(&'a str, Rgba)],
    },
    /// An RGBA picker with a `#RRGGBB` / `#RRGGBBAA` editor for the draft.
    #[cfg(feature = "text-widgets")]
    ColorWithHex {
        value: Rgba,
        palette: &'a [(&'a str, Rgba)],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerValue {
    Date(CivilDate),
    Time(CivilTime),
    /// The committed color, not a preview.
    Color(Rgba),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerChange {
    Date(CivilDate),
    Time(CivilTime),
    Color(ColorChange),
}

/// The root of a mounted picker. Place only its `layout()` in the outer layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picker {
    pub node: NodeId,
    pub preferred: LogicalSize,
}

impl Picker {
    pub fn layout(self) -> LayoutNode<'static> {
        LayoutNode::Leaf {
            node: self.node,
            preferred: self.preferred,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) enum Part {
    Month(i32),
    Day(usize),
    Hour,
    Minute,
    Channel(ColorChannel),
    Palette(Rgba),
    #[cfg(feature = "text-widgets")]
    Hex,
    Apply,
    Cancel,
}

#[derive(Clone, Copy)]
struct Control {
    node: NodeId,
    id: ControlId,
}

struct Date {
    header: NodeId,
    navigation: [Control; 2],
    days: Vec<Control>,
    group: RadioGroup,
    shown: CivilMonth,
    value: CivilDate,
    week_start: Weekday,
}

struct Time {
    hour: Control,
    minute: Control,
    value: CivilTime,
}

struct Color {
    draft: ColorDraft,
    preview: NodeId,
    saved: NodeId,
    channels: Vec<(Control, ColorChannel)>,
    #[cfg(feature = "text-widgets")]
    hex: Option<hex::Hex>,
}

impl Color {
    fn sync_visual(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        widgets.set_swatch(scene, self.preview, self.draft.current())?;
        widgets.set_swatch(scene, self.saved, self.draft.committed())?;
        for &(control, channel) in &self.channels {
            widgets.perform(
                scene,
                control.id,
                ControlAction::SetValue(i32::from(channel.value(self.draft.current()))),
            )?;
        }
        Ok(())
    }
}

enum Model {
    Date(Date),
    Time(Time),
    Color(Color),
}

pub(super) struct Mounted {
    model: Model,
    layout: MeasuredLayout,
    arrangement: Option<(RectPx, Scale)>,
}

impl Mounted {
    pub(super) fn leaves(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.layout.leaf_nodes()
    }

    fn live(&self, scene: &Scene, node: NodeId) -> bool {
        scene.contains_node(node) && self.leaves().all(|leaf| scene.contains_node(leaf))
    }

    fn sync(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        let mut set = |control: Control, value| {
            widgets
                .perform(scene, control.id, ControlAction::SetValue(value))
                .map(|_| ())
        };
        match &self.model {
            Model::Date(date) => date.sync(scene, widgets),
            Model::Time(time) => {
                set(time.hour, i32::from(time.value.hour()))?;
                set(time.minute, i32::from(time.value.minute()))
            }
            Model::Color(color) => {
                color.sync_visual(scene, widgets)?;
                #[cfg(feature = "text-widgets")]
                if let Some(hex) = color.hex {
                    hex.reset(scene, widgets, color.draft.current())?;
                }
                Ok(())
            }
        }
    }
}

impl Date {
    fn sync(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        widgets.set_label(
            scene,
            self.header,
            format!("{:04}-{:02}", self.shown.year(), self.shown.month()),
        )?;
        let mut selected = None;
        for (cell, day) in self.days.iter().zip(self.shown.cells(self.week_start)) {
            scene.set_visible(cell.node, day.is_some())?;
            if let Some(day) = day {
                widgets.set_label(scene, cell.node, day.day().to_string())?;
                if day == self.value {
                    selected = Some(cell.id);
                }
            }
        }
        if let Some(id) = selected {
            widgets.perform(scene, id, ControlAction::Activate)?;
        } else {
            widgets.clear_choice(scene, self.group);
        }
        for (control, delta) in self.navigation.into_iter().zip([-1, 1]) {
            widgets.perform(
                scene,
                control.id,
                ControlAction::SetEnabled(self.shown.checked_add_months(delta).is_some()),
            )?;
        }
        Ok(())
    }
}

const TRANSPARENT: Rgba = Rgba {
    red: 0,
    green: 0,
    blue: 0,
    alpha: 0,
};
const EMPTY: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};
const GAP: u32 = 2;

struct Builder<'a> {
    widgets: &'a mut Widgets,
    scene: &'a mut Scene,
    root: NodeId,
    parts: Vec<(NodeId, Part)>,
}

impl Builder<'_> {
    fn allocate(&mut self) -> Result<ControlId, WidgetError> {
        loop {
            let raw = self
                .widgets
                .next_picker_id
                .ok_or(crate::scene::SceneError::IdsExhausted)?;
            self.widgets.next_picker_id = raw.checked_sub(1);
            let id = ControlId(raw);
            if self.widgets.state(id).is_none() {
                return Ok(id);
            }
        }
    }

    fn group(&mut self) -> Result<RadioGroup, WidgetError> {
        loop {
            let group = RadioGroup(self.allocate()?.0);
            if !self.widgets.by_node.keys().any(|node| {
                self.widgets
                    .control_parts(*node)
                    .and_then(|(id, _, _)| self.widgets.state(id))
                    .is_some_and(|spec| {
                        spec.kind
                            .choice()
                            .is_some_and(|(existing, _)| existing == group)
                    })
            }) {
                return Ok(group);
            }
        }
    }

    fn leaf(
        &mut self,
        widget: Widget,
        width: u32,
        height: u32,
    ) -> Result<(NodeId, LayoutNode<'static>), WidgetError> {
        let interactive = matches!(widget, Widget::Control { .. });
        #[cfg(feature = "text-widgets")]
        let interactive = interactive || matches!(widget, Widget::TextField(_));
        let node = self.scene.insert(NodeSpec {
            parent: Some(self.root),
            bounds: EMPTY,
            fill: TRANSPARENT,
            visible: true,
            hit_testable: interactive,
            focusable: interactive,
        })?;
        self.widgets.bind_managed(self.scene, node, widget)?;
        Ok((
            node,
            LayoutNode::Leaf {
                node,
                preferred: LogicalSize { width, height },
            },
        ))
    }

    fn control(
        &mut self,
        part: Part,
        label: &str,
        kind: ControlKind,
        width: u32,
        height: u32,
    ) -> Result<(Control, LayoutNode<'static>), WidgetError> {
        let id = self.allocate()?;
        let (node, leaf) = self.leaf(
            Widget::Control {
                id,
                spec: ControlSpec {
                    enabled: true,
                    kind,
                },
                label: label.into(),
                skin: None,
            },
            width,
            height,
        )?;
        self.parts.push((node, part));
        Ok((Control { node, id }, leaf))
    }

    fn label(
        &mut self,
        text: &str,
        width: u32,
        height: u32,
    ) -> Result<(NodeId, LayoutNode<'static>), WidgetError> {
        let (node, leaf) = self.leaf(Widget::Label { text: text.into() }, width, height)?;
        self.widgets.format_label(
            self.scene,
            node,
            LabelFormat {
                layout: LabelLayout {
                    align: LabelAlign::Center,
                    ..LabelLayout::default()
                },
                icon: None,
            },
        )?;
        Ok((node, leaf))
    }

    fn measure(&self, model: Model, tree: &LayoutNode<'_>) -> Result<Mounted, WidgetError> {
        Ok(Mounted {
            model,
            layout: MeasuredLayout::measure(tree).map_err(|_| WidgetError::InvalidPicker)?,
            arrangement: None,
        })
    }

    fn date(&mut self, value: CivilDate, week_start: Weekday) -> Result<Mounted, WidgetError> {
        let group = self.group()?;
        let (prev, left) = self.control(Part::Month(-1), "Prev", button(), 48, 24)?;
        let (next, right) = self.control(Part::Month(1), "Next", button(), 48, 24)?;
        let (header, title) = self.label("", 86, 24)?;
        self.widgets
            .set_text_role(self.scene, header, TextRole::Heading)?;
        let navigation = [left, title, right];
        let weekdays = ["M", "T", "W", "T", "F", "S", "S"];
        let mut columns = Vec::with_capacity(49);
        let mut days = Vec::with_capacity(42);
        for index in 0..7 {
            columns.push(
                self.label(weekdays[(index + week_start as usize) % 7], 30, 17)?
                    .1,
            );
        }
        for index in 0..42 {
            let (control, leaf) = self.control(
                Part::Day(index),
                "",
                ControlKind::Segment {
                    group,
                    selected: false,
                },
                30,
                24,
            )?;
            days.push(control);
            columns.push(leaf);
        }
        let rows = [
            LayoutNode::Strip {
                axis: StripAxis::Horizontal,
                children: &navigation,
                gap: GAP,
                stretch_child: 1,
            },
            LayoutNode::Grid {
                children: &columns,
                columns: 7,
                gap: 1,
            },
        ];
        self.measure(
            Model::Date(Date {
                header,
                navigation: [prev, next],
                days,
                group,
                shown: value.month(),
                value,
                week_start,
            }),
            &LayoutNode::Strip {
                axis: StripAxis::Vertical,
                children: &rows,
                gap: GAP,
                stretch_child: 1,
            },
        )
    }

    fn time(&mut self, value: CivilTime) -> Result<Mounted, WidgetError> {
        let (hour, hours) = self.control(
            Part::Hour,
            "Hr",
            ControlKind::Stepper(range(23, value.hour())),
            100,
            28,
        )?;
        let (minute, minutes) = self.control(
            Part::Minute,
            "Min",
            ControlKind::Stepper(range(59, value.minute())),
            100,
            28,
        )?;
        self.measure(
            Model::Time(Time {
                hour,
                minute,
                value,
            }),
            &LayoutNode::Row {
                children: &[hours, minutes],
                gap: GAP,
            },
        )
    }

    fn color_actions(&mut self) -> Result<(Control, [LayoutNode<'static>; 2]), WidgetError> {
        let (apply, leaf) = self.control(
            Part::Apply,
            "Apply",
            ControlKind::Button(ButtonStyle::Primary),
            140,
            27,
        )?;
        let cancel = self.control(Part::Cancel, "Cancel", button(), 140, 27)?.1;
        Ok((apply, [leaf, cancel]))
    }

    fn color(
        &mut self,
        value: Rgba,
        palette: &[(&str, Rgba)],
        #[cfg(feature = "text-widgets")] with_hex: bool,
    ) -> Result<Mounted, WidgetError> {
        let (preview, draft) = self.leaf(
            Widget::Swatch {
                label: "Draft".into(),
                color: value,
            },
            140,
            27,
        )?;
        let (saved, committed) = self.leaf(
            Widget::Swatch {
                label: "Saved".into(),
                color: value,
            },
            140,
            27,
        )?;
        let swatches = [draft, committed];
        let mut rows = vec![LayoutNode::Row {
            children: &swatches,
            gap: 0,
        }];
        #[cfg(feature = "text-widgets")]
        let hex_entry = with_hex.then(|| self.hex_entry(value)).transpose()?;
        #[cfg(feature = "text-widgets")]
        if let Some(entry) = &hex_entry {
            rows.push(LayoutNode::Row {
                children: &entry.fields,
                gap: GAP,
            });
            rows.push(entry.hint());
        }
        // Keep the editor and its actions together even when the pane has to scroll.
        #[cfg(feature = "text-widgets")]
        let early_actions = with_hex.then(|| self.color_actions()).transpose()?;
        #[cfg(feature = "text-widgets")]
        let hex_action_index = rows.len();
        let mut channels = Vec::with_capacity(4);
        for (channel, label) in [
            (ColorChannel::Red, "Red"),
            (ColorChannel::Green, "Green"),
            (ColorChannel::Blue, "Blue"),
            (ColorChannel::Alpha, "Opacity"),
        ] {
            let (control, leaf) = self.control(
                Part::Channel(channel),
                label,
                ControlKind::Slider(range(255, channel.value(value))),
                280,
                27,
            )?;
            channels.push((control, channel));
            rows.push(leaf);
        }
        let mut entries = Vec::with_capacity(palette.len());
        for &(name, value) in palette {
            entries.push(
                self.control(Part::Palette(value), name, button(), 140, 27)?
                    .1,
            );
        }
        if !entries.is_empty() {
            rows.push(LayoutNode::Grid {
                children: &entries,
                columns: 2,
                gap: 0,
            });
        }
        #[cfg(feature = "text-widgets")]
        let early = early_actions.is_some();
        #[cfg(feature = "text-widgets")]
        let (apply, decisions) = match early_actions {
            Some(actions) => actions,
            None => self.color_actions()?,
        };
        #[cfg(not(feature = "text-widgets"))]
        let (_, decisions) = self.color_actions()?;
        #[cfg(feature = "text-widgets")]
        let hex = hex_entry
            .as_ref()
            .map(|entry| self.bind_hex(entry, apply))
            .transpose()?;
        let actions = LayoutNode::Row {
            children: &decisions,
            gap: 0,
        };
        #[cfg(feature = "text-widgets")]
        let action_index = if early { hex_action_index } else { rows.len() };
        #[cfg(not(feature = "text-widgets"))]
        let action_index = rows.len();
        rows.insert(action_index, actions);
        self.measure(
            Model::Color(Color {
                draft: ColorDraft::new(value),
                preview,
                saved,
                channels,
                #[cfg(feature = "text-widgets")]
                hex,
            }),
            &LayoutNode::Column {
                children: &rows,
                gap: 3,
            },
        )
    }
}

fn button() -> ControlKind {
    ControlKind::Button(ButtonStyle::Secondary)
}
fn range(max: i32, value: u8) -> SteppedValue {
    SteppedValue {
        min: 0,
        max,
        step: 1,
        value: i32::from(value),
    }
}

impl Widgets {
    /// Mount a retained picker under `parent` and return a leaf for the caller's layout.
    /// It owns its children and uses private command IDs. Remove or hide its root as a unit.
    pub fn mount_picker(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        spec: PickerSpec<'_>,
    ) -> Result<Picker, WidgetError> {
        let palette = match spec {
            PickerSpec::Color { palette, .. } => palette,
            #[cfg(feature = "text-widgets")]
            PickerSpec::ColorWithHex { palette, .. } => palette,
            _ => &[],
        };
        if palette.len() > 12 {
            return Err(WidgetError::InvalidPicker);
        }
        for (label, _) in palette {
            Self::check_label(label)?;
        }
        let node = scene.insert(NodeSpec {
            parent,
            bounds: EMPTY,
            fill: TRANSPARENT,
            visible: true,
            hit_testable: false,
            focusable: false,
        })?;
        let mut build = Builder {
            widgets: self,
            scene,
            root: node,
            parts: Vec::new(),
        };
        let built = match spec {
            PickerSpec::Date { value, week_start } => build.date(value, week_start),
            PickerSpec::Time(value) => build.time(value),
            PickerSpec::Color { value, palette } => build.color(
                value,
                palette,
                #[cfg(feature = "text-widgets")]
                false,
            ),
            #[cfg(feature = "text-widgets")]
            PickerSpec::ColorWithHex { value, palette } => build.color(value, palette, true),
        };
        let parts = build.parts;
        let picker = match built.and_then(|picker| {
            picker.sync(scene, self)?;
            Ok(picker)
        }) {
            Ok(picker) => picker,
            Err(err) => {
                let _ = scene.remove(node);
                return Err(err);
            }
        };
        let preferred = picker.layout.preferred();
        for (child, part) in parts {
            self.picker_parts.insert(child, (node, part));
        }
        if let Model::Date(date) = &picker.model {
            self.picker_groups.insert(date.group, ());
        }
        self.pickers.insert(node, picker);
        self.layout_bindings_dirty = true;
        Ok(Picker { node, preferred })
    }

    pub fn picker_value(&self, scene: &Scene, node: NodeId) -> Option<PickerValue> {
        let picker = self
            .pickers
            .get(&node)
            .filter(|picker| picker.live(scene, node))?;
        Some(match &picker.model {
            Model::Date(date) => PickerValue::Date(date.value),
            Model::Time(time) => PickerValue::Time(time.value),
            Model::Color(color) => PickerValue::Color(color.draft.committed()),
        })
    }

    /// Replace a value synchronously without emitting a user event. Resets a color draft.
    pub fn set_picker_value(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        value: PickerValue,
    ) -> Result<(), WidgetError> {
        let mut picker = self
            .pickers
            .remove(&node)
            .ok_or(WidgetError::UnknownNode { node })?;
        let result = if picker.live(scene, node) {
            match (&mut picker.model, value) {
                (Model::Date(date), PickerValue::Date(value)) => {
                    date.shown = value.month();
                    date.value = value;
                    Ok(())
                }
                (Model::Time(time), PickerValue::Time(value)) => {
                    time.value = value;
                    Ok(())
                }
                #[cfg(feature = "text-widgets")]
                (Model::Color(color), PickerValue::Color(_))
                    if color.hex.is_some_and(|hex| hex.composing(self)) =>
                {
                    Err(WidgetError::Text(crate::text::TextError::CompositionActive))
                }
                (Model::Color(color), PickerValue::Color(value)) => {
                    color.draft = ColorDraft::new(value);
                    Ok(())
                }
                _ => Err(WidgetError::IncompatibleProperty { node }),
            }
            .and_then(|()| picker.sync(scene, self))
        } else {
            Err(WidgetError::UnknownNode { node })
        };
        self.pickers.insert(node, picker);
        result
    }

    pub(super) fn picker_event(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        part: Part,
        change: ControlChange,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let Some(mut picker) = self.pickers.remove(&node) else {
            return Ok(None);
        };
        let mut outcome = None;
        if picker.live(scene, node) {
            #[cfg(feature = "text-widgets")]
            if let Model::Color(color) = &picker.model
                && let Some(hex) = color.hex
                && (hex.composing(self)
                    || (matches!(part, Part::Apply) && hex.read(self).is_none()))
            {
                self.pickers.insert(node, picker);
                return Ok(None);
            }
            outcome = match (&mut picker.model, part, change) {
                (Model::Date(date), Part::Month(delta), ControlChange::Activated) => {
                    if let Some(month) = date.shown.checked_add_months(delta) {
                        date.shown = month;
                    }
                    None
                }
                (Model::Date(date), Part::Day(index), ControlChange::Selected { .. }) => {
                    date.shown.cells(date.week_start)[index]
                        .filter(|&new| new != date.value)
                        .map(|new| {
                            date.value = new;
                            PickerChange::Date(new)
                        })
                }
                (
                    Model::Time(time),
                    part @ (Part::Hour | Part::Minute),
                    ControlChange::Value(value),
                ) => {
                    let value = u8::try_from(value).ok().and_then(|value| match part {
                        Part::Hour => CivilTime::new(value, time.value.minute()).ok(),
                        _ => CivilTime::new(time.value.hour(), value).ok(),
                    });
                    value.filter(|&value| value != time.value).map(|value| {
                        time.value = value;
                        PickerChange::Time(value)
                    })
                }
                (Model::Color(color), part, change) => {
                    let edit = match (part, change) {
                        (Part::Channel(channel), ControlChange::Value(value)) => {
                            u8::try_from(value)
                                .ok()
                                .map(|value| ColorEdit::SetChannel { channel, value })
                        }
                        (Part::Palette(value), ControlChange::Activated) => {
                            Some(ColorEdit::Pick(value))
                        }
                        (Part::Apply, ControlChange::Activated) => Some(ColorEdit::Commit),
                        (Part::Cancel, ControlChange::Activated) => Some(ColorEdit::Cancel),
                        _ => None,
                    };
                    let before = color.draft.current();
                    edit.map(|edit| color.draft.apply(edit))
                        .filter(|&change| change != ColorChange::Preview(before))
                        .map(PickerChange::Color)
                }
                _ => None,
            };
            let sync = picker.sync(scene, self);
            self.pickers.insert(node, picker);
            sync?;
        } else {
            self.pickers.insert(node, picker);
        }
        Ok(outcome.map(|change| WidgetMessage::PickerChanged { node, change }))
    }

    pub(super) fn picker_escape(
        &mut self,
        scene: &mut Scene,
        target: Option<NodeId>,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let Some(&(node, _)) = target.and_then(|target| self.picker_parts.get(&target)) else {
            return Ok(None);
        };
        if self.pickers.get(&node).is_some_and(|p| match &p.model {
            Model::Color(color) => {
                #[cfg(feature = "text-widgets")]
                if let Some(hex) = color.hex {
                    if hex.composing(self) {
                        return false;
                    }
                    if hex.read(self).is_none() {
                        return true;
                    }
                }
                color.draft.current() != color.draft.committed()
            }
            _ => false,
        }) {
            return self.picker_event(scene, node, Part::Cancel, ControlChange::Activated);
        }
        Ok(None)
    }

    pub(super) fn reflow_pickers(
        &mut self,
        scene: &mut Scene,
        scope: Option<NodeId>,
        scale: f64,
    ) -> Result<(), WidgetError> {
        if self.pickers.is_empty() {
            return Ok(());
        }
        let logical = |size: u32| (f64::from(size) / scale).round() as u32;
        let layout_scale = Scale::new(scale).map_err(|_| WidgetError::InvalidPicker)?;
        for (&node, picker) in self.pickers.iter_mut() {
            if Self::scope_for(&self.by_node, scene, node) != scope {
                continue;
            }
            let Some(bounds) = scene.widget_bounds(node) else {
                continue;
            };
            // Hidden tabs can become visible without a resize. Keep their children laid out.
            if picker.arrangement == Some((bounds, layout_scale)) {
                continue;
            }
            let viewport = LogicalSize {
                width: logical(bounds.right.abs_diff(bounds.left)),
                height: logical(bounds.bottom.abs_diff(bounds.top)),
            };
            let mut placements = picker
                .layout
                .arrange(viewport, layout_scale)
                .map_err(|_| WidgetError::InvalidPicker)?;
            placements.retain(|p| scene.contains_node(p.node));
            scene.arrange_scrolled_children(
                node,
                placements.iter().map(|p| {
                    (
                        p.node,
                        RectPx {
                            left: bounds.left.saturating_add(p.bounds.left),
                            top: bounds.top.saturating_add(p.bounds.top),
                            right: bounds.left.saturating_add(p.bounds.right),
                            bottom: bounds.top.saturating_add(p.bounds.bottom),
                        },
                    )
                }),
            )?;
            picker.arrangement = Some((bounds, layout_scale));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
