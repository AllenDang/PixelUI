//! Inline and anchored pickers assembled from retained controls and layout.

use super::*;
use crate::{
    controls::{ButtonStyle, RadioGroup},
    layout::{LayoutNode, LogicalSize, MeasuredLayout, Scale, StripAxis},
    scene::NodeSpec,
};

#[cfg(feature = "text-widgets")]
mod asset;
#[cfg(feature = "text-widgets")]
pub use asset::{AssetItem, AssetSpec, SymbolItem};
mod color_popup;
pub(super) use color_popup::ColorTrack;
#[cfg(feature = "text-widgets")]
mod civil_input;
mod date_time;
#[cfg(feature = "text-widgets")]
pub use civil_input::CivilLimits;
#[cfg(feature = "text-widgets")]
mod font;
#[cfg(feature = "text-widgets")]
pub use font::FontValue;
mod gradient;
pub use gradient::{GradientStop, sample_gradient};
#[cfg(feature = "text-widgets")]
mod hex;
mod hsv;
#[cfg(feature = "text-widgets")]
mod number;
#[cfg(feature = "text-widgets")]
pub use number::NumberInputSpec;
mod popover;
mod range_slider;
pub use range_slider::RangeSliderSpec;
mod shortcut;
#[cfg(feature = "text-widgets")]
pub(super) use shortcut::format_shortcut;
mod span;
pub use span::{CivilPeriod, DateSpan};
#[cfg(feature = "text-widgets")]
mod tree;
#[cfg(feature = "text-widgets")]
pub use tree::{TreePickerMode, TreePickerSpec};

/// A picker to mount. Dates and times are civil values, not instants.
/// Color palettes are optional and may contain up to 12 named RGBA entries.
#[derive(Clone, Copy)]
pub enum PickerSpec<'a> {
    Date {
        value: CivilDate,
        week_start: Weekday,
    },
    Time(CivilTime),
    /// One anchored editor for a civil date and 24-hour time; Apply saves both.
    DateTime {
        date: CivilDate,
        time: CivilTime,
        week_start: Weekday,
    },
    /// Inline, inclusive range selection. A first activation starts a preview;
    /// the second commits ordered endpoints. Disabled days may lie between them.
    CalendarRange {
        value: Option<DateSpan>,
        /// Month to show when `value` is `None`, clamped to `min`/`max`.
        initial_month: CivilMonth,
        min: Option<CivilDate>,
        max: Option<CivilDate>,
        disabled_dates: &'a [CivilDate],
        disabled_weekdays: &'a [Weekday],
        week_start: Weekday,
    },
    DateRange {
        value: DateSpan,
        min: Option<CivilDate>,
        max: Option<CivilDate>,
        week_start: Weekday,
    },
    Period(CivilPeriod),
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
    /// An RGBA picker with Hex input, a saturation/value plane and HSV controls.
    #[cfg(feature = "text-widgets")]
    ColorStudio {
        value: Rgba,
        palette: &'a [(&'a str, Rgba)],
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerValue {
    Date(CivilDate),
    Time(CivilTime),
    DateTime {
        date: CivilDate,
        time: CivilTime,
    },
    CalendarRange(Option<DateSpan>),
    DateRange(DateSpan),
    Period(CivilPeriod),
    /// The committed color, not a preview.
    Color(Rgba),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickerChange {
    Date(CivilDate),
    Time(CivilTime),
    DateTime { date: CivilDate, time: CivilTime },
    CalendarRange(DateSpan),
    DateRange(DateSpan),
    Period(CivilPeriod),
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
    HourList,
    MinuteList,
    Channel(ColorChannel),
    Palette(Rgba),
    #[cfg(feature = "text-widgets")]
    Hex,
    #[cfg(feature = "text-widgets")]
    ColorFormat,
    Hsv(hsv::Axis),
    HsvPlane,
    #[cfg(feature = "text-widgets")]
    FontQuery,
    #[cfg(feature = "text-widgets")]
    FontFamily,
    #[cfg(feature = "text-widgets")]
    FontFace,
    #[cfg(feature = "text-widgets")]
    FontMono,
    #[cfg(feature = "text-widgets")]
    FontSize,
    #[cfg(feature = "text-widgets")]
    FontPreview,
    #[cfg(feature = "text-widgets")]
    AssetType,
    #[cfg(feature = "text-widgets")]
    AssetView,
    #[cfg(feature = "text-widgets")]
    AssetQuery,
    #[cfg(feature = "text-widgets")]
    AssetList,
    #[cfg(feature = "text-widgets")]
    AssetGrid,
    #[cfg(feature = "text-widgets")]
    AssetPreview,
    #[cfg(feature = "text-widgets")]
    TreeQuery,
    #[cfg(feature = "text-widgets")]
    TreeResults,
    #[cfg(feature = "text-widgets")]
    TreeBack,
    PeriodYear,
    PeriodList,
    #[cfg(feature = "text-widgets")]
    RangeField,
    #[cfg(feature = "text-widgets")]
    NumberField,
    #[cfg(feature = "text-widgets")]
    NumberStep(bool),
    SliderTrack,
    SliderHandle(bool),
    RecordShortcut,
    ClearShortcut,
    StopOffset,
    StopBrowse(bool),
    StopAdd,
    StopRemove,
    #[cfg(feature = "text-widgets")]
    CivilField,
    #[cfg(feature = "text-widgets")]
    CivilJump,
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
    bound_month: CivilMonth,
    value: CivilDate,
    week_start: Weekday,
}

struct Calendar {
    state: Date,
    nav: [LayoutNode<'static>; 3],
    cells: Vec<LayoutNode<'static>>,
}

fn calendar_rows<'a>(
    nav: &'a [LayoutNode<'a>; 3],
    cells: &'a [LayoutNode<'a>],
) -> [LayoutNode<'a>; 2] {
    [
        LayoutNode::Strip {
            axis: StripAxis::Horizontal,
            children: nav,
            gap: GAP,
            stretch_child: 1,
        },
        LayoutNode::Grid {
            children: cells,
            columns: 7,
            gap: 1,
        },
    ]
}

struct Time {
    hour: Control,
    minute: Control,
    value: CivilTime,
}

struct Color {
    draft: ColorDraft,
    swatches: Option<[NodeId; 2]>,
    channels: Vec<(Control, ColorChannel)>,
    #[cfg(feature = "text-widgets")]
    hex: Option<hex::Hex>,
    hsv: Option<hsv::Editor>,
    gradient: Option<Box<gradient::Gradient>>,
}

impl Color {
    fn edit(&mut self, edit: ColorEdit) -> ColorChange {
        let before = self.draft.current();
        let change = self.draft.apply(edit);
        if let Some(hsv) = &mut self.hsv {
            hsv.refresh(edit, before, self.draft.current());
        }
        change
    }

    fn sync_visual(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        if let Some([preview, saved]) = self.swatches {
            widgets.set_swatch(scene, preview, self.draft.current())?;
            widgets.set_swatch(scene, saved, self.draft.committed())?;
        }
        for &(control, channel) in &self.channels {
            widgets.perform(
                scene,
                control.id,
                ControlAction::SetValue(i32::from(channel.value(self.draft.current()))),
            )?;
            if self.swatches.is_none() && channel == ColorChannel::Alpha {
                // Its paint depends on the RGB draft as well as on the slider value.
                scene.invalidate_content(control.node);
            }
        }
        if let Some(hsv) = &self.hsv {
            hsv.sync(scene, widgets)?;
        }
        if let Some(gradient) = &self.gradient {
            gradient.sync(scene, widgets)?;
        }
        Ok(())
    }
}

enum Model {
    Date(Date),
    Time(Time),
    DateTime(date_time::DateTime),
    CalendarRange(Box<span::InlineRange>),
    Range(Box<span::DateRange>),
    Period(span::Period),
    Color(Color),
    #[cfg(feature = "text-widgets")]
    Font(Box<font::Font>),
    #[cfg(feature = "text-widgets")]
    Asset(Box<asset::Asset>),
    #[cfg(feature = "text-widgets")]
    Tree(Box<tree::Tree>),
    #[cfg(feature = "text-widgets")]
    Number(Box<number::Number>),
    RangeSlider(range_slider::RangeSlider),
    Recorder(shortcut::Recorder),
    #[cfg(feature = "text-widgets")]
    Civil(Box<civil_input::Civil>),
}

impl Model {
    fn calendar(&self) -> Option<&Date> {
        match self {
            Self::Date(date) => Some(date),
            Self::DateTime(value) => Some(&value.calendar),
            Self::CalendarRange(value) => Some(&value.calendar),
            Self::Range(value) => Some(&value.calendar),
            #[cfg(feature = "text-widgets")]
            Self::Civil(value) => value.calendar.as_ref(),
            _ => None,
        }
    }
}

pub(super) struct Mounted {
    model: Model,
    layout: MeasuredLayout,
    arrangement: Option<(RectPx, Scale)>,
    popover: Option<popover::Popover>,
}

impl Mounted {
    pub(super) fn leaves(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.layout.leaf_nodes()
    }

    fn live(&self, scene: &Scene, node: NodeId) -> bool {
        scene.contains_node(node)
            && self.popover.as_ref().is_none_or(|entry| entry.live(scene))
            && self.leaves().all(|leaf| scene.contains_node(leaf))
    }

    fn sync(&mut self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        let mut set = |control: Control, value| {
            widgets
                .perform(scene, control.id, ControlAction::SetValue(value))
                .map(|_| ())
        };
        match &mut self.model {
            Model::Date(date) => date.sync(scene, widgets),
            Model::Time(time) => {
                set(time.hour, i32::from(time.value.hour()))?;
                set(time.minute, i32::from(time.value.minute()))
            }
            Model::DateTime(value) => value.sync(scene, widgets),
            Model::CalendarRange(value) => value.sync(scene, widgets),
            Model::Range(value) => value.sync(scene, widgets, true),
            Model::Period(value) => value.sync(scene, widgets),
            Model::RangeSlider(value) => value.sync(scene, widgets),
            Model::Recorder(value) => value.sync(scene, widgets),
            #[cfg(feature = "text-widgets")]
            Model::Civil(value) => value.sync(scene, widgets),
            #[cfg(feature = "text-widgets")]
            Model::Number(value) => value.sync(scene, widgets),
            #[cfg(feature = "text-widgets")]
            Model::Font(value) => value.sync(scene, widgets),
            #[cfg(feature = "text-widgets")]
            Model::Asset(value) => value.sync(scene, widgets),
            #[cfg(feature = "text-widgets")]
            Model::Tree(value) => value.sync(scene, widgets),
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
    fn edit(&mut self, part: Part, change: ControlChange) -> Option<CivilDate> {
        match (part, change) {
            (Part::Month(delta), ControlChange::Activated) => {
                if let Some(month) = self.shown.checked_add_months(delta) {
                    self.shown = month;
                }
                None
            }
            (Part::Day(index), ControlChange::Selected { .. }) => {
                let new = self.shown.cells(self.week_start)[index]?;
                if self.value == new {
                    return None;
                }
                self.value = new;
                Some(new)
            }
            _ => None,
        }
    }

    fn sync(&mut self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        self.sync_grid(scene, widgets, Some(self.value), |_| true, |_| true)
    }

    fn sync_grid(
        &mut self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        marked: Option<CivilDate>,
        allows_day: impl Fn(CivilDate) -> bool,
        allows_month: impl Fn(CivilMonth) -> bool,
    ) -> Result<(), WidgetError> {
        if self.bound_month != self.shown {
            // Day nodes survive a month change, but no longer represent the dates that armed them.
            let owns_day = |node| self.days.iter().any(|cell| cell.node == node);
            if widgets.pressed.is_some_and(|press| owns_day(press.node)) {
                widgets.set_pressed(scene, None);
            }
            if scene.capture_owner().is_some_and(owns_day) {
                scene.set_capture(None)?;
            }
            if widgets.key_press.is_some_and(|press| owns_day(press.node)) {
                widgets.set_key_press(scene, None);
            }
            if widgets.hovered_control.is_some_and(owns_day) {
                widgets.set_hovered_control(scene, None);
            }
            self.bound_month = self.shown;
        }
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
                let enabled = allows_day(day);
                if widgets.enabled(cell.node).is_some() != enabled {
                    widgets.perform(scene, cell.id, ControlAction::SetEnabled(enabled))?;
                }
                if enabled && marked == Some(day) {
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
                ControlAction::SetEnabled(
                    self.shown
                        .checked_add_months(delta)
                        .is_some_and(&allows_month),
                ),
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
        self.widgets.allocate_picker_control()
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
        let interactive = matches!(
            widget,
            Widget::Control { .. } | Widget::List(_) | Widget::VirtualGrid(_) | Widget::Outline(_)
        );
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
            popover: None,
        })
    }

    fn calendar(&mut self, value: CivilDate, week_start: Weekday) -> Result<Calendar, WidgetError> {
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
        Ok(Calendar {
            state: Date {
                header,
                navigation: [prev, next],
                days,
                group,
                shown: value.month(),
                bound_month: value.month(),
                value,
                week_start,
            },
            nav: navigation,
            cells: columns,
        })
    }

    fn date(&mut self, value: CivilDate, week_start: Weekday) -> Result<Mounted, WidgetError> {
        let Calendar { state, nav, cells } = self.calendar(value, week_start)?;
        let rows = calendar_rows(&nav, &cells);
        self.measure(
            Model::Date(state),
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
        footer: Option<[Control; 2]>,
        #[cfg(feature = "text-widgets")] with_hex: bool,
        #[cfg(feature = "text-widgets")] with_hsv: bool,
    ) -> Result<Mounted, WidgetError> {
        if let Some([apply, _]) = footer {
            return self.color_popup(value, palette, apply);
        }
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
            rows.push(LayoutNode::Strip {
                axis: StripAxis::Horizontal,
                stretch_child: 1,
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
        #[cfg(feature = "text-widgets")]
        let studio_palette = with_hsv.then(|| self.color_palette(palette)).transpose()?;
        #[cfg(feature = "text-widgets")]
        if let Some(entries) = &studio_palette
            && !entries.is_empty()
        {
            rows.push(LayoutNode::Grid {
                children: entries,
                columns: 2,
                gap: 0,
            });
        }
        #[cfg(feature = "text-widgets")]
        let hsv = if with_hsv {
            let (editor, leaves) = self.hsv(value)?;
            rows.extend(leaves);
            Some(editor)
        } else {
            None
        };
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
        #[cfg(feature = "text-widgets")]
        let entries = if with_hsv {
            Vec::new()
        } else {
            self.color_palette(palette)?
        };
        #[cfg(not(feature = "text-widgets"))]
        let entries = self.color_palette(palette)?;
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
        let (_apply, decisions) = self.color_actions()?;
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
                swatches: Some([preview, saved]),
                channels,
                #[cfg(feature = "text-widgets")]
                hex,
                #[cfg(feature = "text-widgets")]
                hsv,
                #[cfg(not(feature = "text-widgets"))]
                hsv: None,
                gradient: None,
            }),
            &LayoutNode::Column {
                children: &rows,
                gap: 3,
            },
        )
    }

    fn color_palette(
        &mut self,
        palette: &[(&str, Rgba)],
    ) -> Result<Vec<LayoutNode<'static>>, WidgetError> {
        palette
            .iter()
            .map(|&(name, value)| {
                self.control(Part::Palette(value), name, button(), 140, 27)
                    .map(|(_, leaf)| leaf)
            })
            .collect()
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
    pub(super) fn allocate_picker_control(&mut self) -> Result<ControlId, WidgetError> {
        loop {
            let raw = self
                .next_picker_id
                .ok_or(crate::scene::SceneError::IdsExhausted)?;
            self.next_picker_id = raw.checked_sub(1);
            let id = ControlId(raw);
            if self.state(id).is_none() {
                return Ok(id);
            }
        }
    }

    fn check_picker_spec(spec: PickerSpec<'_>) -> Result<(), WidgetError> {
        match spec {
            PickerSpec::DateRange {
                value, min, max, ..
            } if !value.valid(min, max) => return Err(WidgetError::InvalidPicker),
            PickerSpec::Period(value) if !value.valid() => return Err(WidgetError::InvalidPicker),
            _ => {}
        }
        let palette = match spec {
            PickerSpec::Color { palette, .. } => palette,
            #[cfg(feature = "text-widgets")]
            PickerSpec::ColorWithHex { palette, .. } | PickerSpec::ColorStudio { palette, .. } => {
                palette
            }
            _ => &[],
        };
        if palette.len() > 12 {
            return Err(WidgetError::InvalidPicker);
        }
        for (label, _) in palette {
            Self::check_label(label)?;
        }
        Ok(())
    }

    /// Mount an inline date, calendar range, time or color editor, or an anchored editor.
    /// `DateTime`, `DateRange` and `Period` are anchored; use `mount_picker_popup`
    /// to name their trigger.
    pub fn mount_picker(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        spec: PickerSpec<'_>,
    ) -> Result<Picker, WidgetError> {
        let label = match spec {
            PickerSpec::DateTime { .. } => Some("Date & time"),
            PickerSpec::DateRange { .. } => Some("Date range"),
            PickerSpec::Period(_) => Some("Period"),
            _ => None,
        };
        if let Some(label) = label {
            return self.mount_picker_popup(scene, parent, label, spec);
        }
        Self::check_picker_spec(spec)?;
        self.mount_picker_editor(scene, parent, spec, None)
    }

    fn mount_picker_editor(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        spec: PickerSpec<'_>,
        footer: Option<[Control; 2]>,
    ) -> Result<Picker, WidgetError> {
        self.mount_picker_body(scene, parent, footer, |build| match spec {
            PickerSpec::Date { value, week_start } => build.date(value, week_start),
            PickerSpec::Time(value) => build.time(value),
            PickerSpec::DateTime {
                date,
                time,
                week_start,
            } => build.date_time(date, time, week_start),
            PickerSpec::CalendarRange {
                value,
                initial_month,
                min,
                max,
                disabled_dates,
                disabled_weekdays,
                week_start,
            } => build.calendar_range(
                value,
                initial_month,
                week_start,
                span::RangeLimits::new(min, max, disabled_dates, disabled_weekdays),
            ),
            PickerSpec::DateRange {
                value,
                min,
                max,
                week_start,
            } => build.date_range(value, min, max, week_start),
            PickerSpec::Period(value) => build.period(value),
            PickerSpec::Color { value, palette } => build.color(
                value,
                palette,
                footer,
                #[cfg(feature = "text-widgets")]
                false,
                #[cfg(feature = "text-widgets")]
                false,
            ),
            #[cfg(feature = "text-widgets")]
            PickerSpec::ColorWithHex { value, palette } => {
                build.color(value, palette, footer, true, false)
            }
            #[cfg(feature = "text-widgets")]
            PickerSpec::ColorStudio { value, palette } => {
                build.color(value, palette, footer, true, true)
            }
        })
    }

    fn mount_picker_body(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        footer: Option<[Control; 2]>,
        build_body: impl FnOnce(&mut Builder<'_>) -> Result<Mounted, WidgetError>,
    ) -> Result<Picker, WidgetError> {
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
            parts: footer.map_or_else(Vec::new, |[apply, cancel]| {
                vec![(apply.node, Part::Apply), (cancel.node, Part::Cancel)]
            }),
        };
        let built = build_body(&mut build);
        let parts = build.parts;
        let picker = match built.and_then(|mut picker| {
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
        if let Some(date) = picker.model.calendar() {
            self.picker_groups.insert(date.group, ());
        }
        self.pickers.insert(node, picker);
        self.layout_bindings_dirty = true;
        Ok(Picker { node, preferred })
    }

    pub fn picker_value(&self, scene: &Scene, node: NodeId) -> Option<PickerValue> {
        let node = self.picker_editor(node);
        let picker = self
            .pickers
            .get(&node)
            .filter(|picker| picker.live(scene, node))?;
        Some(match &picker.model {
            Model::Date(date) => PickerValue::Date(date.value),
            Model::Time(time) => PickerValue::Time(
                picker
                    .popover
                    .as_ref()
                    .and_then(|entry| entry.saved_time)
                    .unwrap_or(time.value),
            ),
            Model::DateTime(value) => PickerValue::DateTime {
                date: value.saved.0,
                time: value.saved.1,
            },
            Model::CalendarRange(value) => PickerValue::CalendarRange(value.value()),
            Model::Range(value) => PickerValue::DateRange(value.saved),
            Model::Period(value) => PickerValue::Period(value.saved),
            Model::Color(color) if color.gradient.is_some() => return None,
            Model::Color(color) => PickerValue::Color(color.draft.committed()),
            Model::RangeSlider(_) | Model::Recorder(_) => return None,
            #[cfg(feature = "text-widgets")]
            Model::Civil(value) => value.saved,
            #[cfg(feature = "text-widgets")]
            Model::Font(_) | Model::Asset(_) | Model::Tree(_) | Model::Number(_) => return None,
        })
    }

    /// Update a color picker's draft without saving or enqueueing a message.
    /// Returns `Some(Preview(..))` only when the straight RGBA draft changes.
    pub fn preview_picker_color(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        value: Rgba,
    ) -> Result<Option<ColorChange>, WidgetError> {
        let node = self.picker_editor(node);
        let mut picker = self
            .pickers
            .remove(&node)
            .ok_or(WidgetError::UnknownNode { node })?;
        let result = (|| {
            if !picker.live(scene, node) {
                return Err(WidgetError::UnknownNode { node });
            }
            let Model::Color(color) = &mut picker.model else {
                return Err(WidgetError::IncompatibleProperty { node });
            };
            #[cfg(feature = "text-widgets")]
            if color.hex.is_some_and(|hex| hex.composing(self)) {
                return Err(WidgetError::Text(crate::text::TextError::CompositionActive));
            }
            let changed = color.draft.current() != value;
            let change = color.edit(ColorEdit::Pick(value));
            if let Some(gradient) = &mut color.gradient {
                gradient.preview(value);
            }
            picker.sync(scene, self)?;
            Ok(changed.then_some(change))
        })();
        self.pickers.insert(node, picker);
        if result.is_ok() {
            self.sync_picker_popup_label(scene, node)?;
        }
        result
    }

    /// Replace a value synchronously without emitting a user event. Resets a color draft.
    pub fn set_picker_value(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        value: PickerValue,
    ) -> Result<(), WidgetError> {
        let node = self.picker_editor(node);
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
                    if let Some(entry) = &mut picker.popover {
                        entry.saved_time = Some(value);
                    }
                    Ok(())
                }
                (Model::DateTime(value), PickerValue::DateTime { date, time }) => {
                    value.reset(date, time);
                    Ok(())
                }
                (Model::CalendarRange(range), PickerValue::CalendarRange(value)) => {
                    let changed = range.value() != value;
                    range.reset(self, value).map(|()| {
                        if changed {
                            scene.invalidate_content(node);
                        }
                    })
                }
                #[cfg(feature = "text-widgets")]
                (Model::Range(range), PickerValue::DateRange(_)) if range.composing(self) => {
                    Err(WidgetError::Text(crate::text::TextError::CompositionActive))
                }
                (Model::Range(range), PickerValue::DateRange(value)) => range.reset(value),
                (Model::Period(period), PickerValue::Period(value)) => period.reset(value),
                #[cfg(feature = "text-widgets")]
                (Model::Civil(editor), _) if editor.composing(self) => {
                    Err(WidgetError::Text(crate::text::TextError::CompositionActive))
                }
                #[cfg(feature = "text-widgets")]
                (Model::Civil(editor), value) => editor.reset(value),
                #[cfg(feature = "text-widgets")]
                (Model::Color(color), PickerValue::Color(_))
                    if color.hex.is_some_and(|hex| hex.composing(self)) =>
                {
                    Err(WidgetError::Text(crate::text::TextError::CompositionActive))
                }
                (Model::Color(color), PickerValue::Color(value)) if color.gradient.is_none() => {
                    color.draft = ColorDraft::new(value);
                    if let Some(hsv) = &mut color.hsv {
                        hsv.reset(value);
                    }
                    Ok(())
                }
                _ => Err(WidgetError::IncompatibleProperty { node }),
            }
            .and_then(|()| picker.sync(scene, self))
        } else {
            Err(WidgetError::UnknownNode { node })
        };
        self.pickers.insert(node, picker);
        if result.is_ok() {
            self.sync_picker_popup_label(scene, node)?;
        }
        result
    }

    pub(super) fn picker_event(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        part: Part,
        change: ControlChange,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        if matches!(part, Part::RecordShortcut | Part::ClearShortcut) {
            return if change == ControlChange::Activated {
                self.recorder_button(scene, node, matches!(part, Part::RecordShortcut))
            } else {
                Ok(None)
            };
        }
        if let Part::SliderHandle(upper) = part {
            return if let ControlChange::Value(value) = change {
                self.range_slider_handle(scene, node, upper, value)
            } else {
                Ok(None)
            };
        }
        #[cfg(feature = "text-widgets")]
        if let Part::NumberStep(up) = part {
            return if change == ControlChange::Activated {
                self.number_action(scene, node, if up { Key::Up } else { Key::Down })
            } else {
                Ok(None)
            };
        }
        if self.picker_popover(node).is_some() {
            return self.popup_editor_event(scene, node, part, change);
        }
        self.inline_picker_event(scene, node, part, change)
    }

    fn inline_picker_event(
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
                (Model::Date(date), part, change) => {
                    date.edit(part, change).map(PickerChange::Date)
                }
                (Model::DateTime(value), part, change) => {
                    value.calendar.edit(part, change);
                    None
                }
                (Model::CalendarRange(range), part, change) => match range.edit(self, part, change)
                {
                    Ok(value) => value.map(|span| {
                        scene.invalidate_content(node);
                        PickerChange::CalendarRange(span)
                    }),
                    Err(error) => {
                        self.pickers.insert(node, picker);
                        return Err(error);
                    }
                },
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
                (Model::Color(color), part @ (Part::Hsv(_) | Part::HsvPlane), change) => {
                    let before = color.draft.current();
                    // This edit is already in HSV; don't round-trip from the quantized RGB.
                    color
                        .hsv
                        .as_mut()
                        .and_then(|hsv| hsv.apply(scene, self, part, change, before.alpha))
                        .filter(|&value| value != before)
                        .map(|value| PickerChange::Color(color.draft.apply(ColorEdit::Pick(value))))
                }
                #[cfg(feature = "text-widgets")]
                (Model::Color(color), Part::ColorFormat, ControlChange::Activated) => {
                    if let Some(entry) = &mut color.hex {
                        entry.toggle();
                    }
                    None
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
                    edit.map(|edit| color.edit(edit))
                        .filter(|&change| change != ColorChange::Preview(before))
                        .map(PickerChange::Color)
                }
                _ => None,
            };
            if let Some(PickerChange::Color(ColorChange::Preview(value))) = outcome
                && let Model::Color(color) = &mut picker.model
                && let Some(gradient) = &mut color.gradient
            {
                gradient.preview(value);
                outcome = None;
            }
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
    ) -> Result<Option<Option<WidgetMessage>>, WidgetError> {
        let Some(&(node, _)) = target.and_then(|target| self.picker_parts.get(&target)) else {
            return Ok(None);
        };
        if self.picker_popover(node).is_some() {
            return Ok(None);
        }
        if let Some(picker) = self.pickers.get(&node)
            && picker.live(scene, node)
            && match &picker.model {
                Model::CalendarRange(range) => range.pending(),
                Model::Color(color) => (|| {
                    #[cfg(feature = "text-widgets")]
                    if let Some(hex) = color.hex {
                        if hex.composing(self) {
                            return false;
                        }
                        if hex.read(self).is_none() {
                            return true;
                        }
                    }
                    color.hsv.as_ref().is_some_and(hsv::Editor::dirty)
                        || color.draft.current() != color.draft.committed()
                })(),
                _ => false,
            }
        {
            let calendar_range = matches!(picker.model, Model::CalendarRange(_));
            self.set_key_press(scene, None);
            if calendar_range {
                let owns_part = |child| {
                    self.picker_parts
                        .get(&child)
                        .is_some_and(|&(owner, _)| owner == node)
                };
                if scene.capture_owner().is_some_and(owns_part) {
                    scene.set_capture(None)?;
                }
                if self.pressed.is_some_and(|press| owns_part(press.node)) {
                    self.set_pressed(scene, None);
                }
            }
            return self
                .picker_event(scene, node, Part::Cancel, ControlChange::Activated)
                .map(Some);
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
