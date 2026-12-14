use pixelui::controls::{
    ButtonStyle, ControlAction, ControlChange, ControlId, ControlKind, ControlSpec, SteppedValue,
};
use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::scene::{NodeId, NodeSpec, RectPx, Rgba, Scene};
use pixelui::widgets::{
    CivilDate, CivilMonth, CivilTime, Theme, Weekday, Widget, WidgetError, WidgetMessage, Widgets,
};

const PREVIOUS: ControlId = ControlId(2001);
const NEXT: ControlId = ControlId(2002);
const HOUR: ControlId = ControlId(2003);
const MINUTE: ControlId = ControlId(2004);
const FIRST_DAY: u32 = 2100;
const WEEK_START: Weekday = Weekday::Monday;

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (window, handler) = build()?;
    run_interactive_windows(vec![window], handler)?;
    Ok(())
}

type DemoHandler = Box<
    dyn FnMut(
        pixelui::widgets::WidgetMessage,
        &mut Scene,
        &mut Widgets,
    ) -> Result<(), pixelui::widgets::WidgetError>,
>;

pub fn build() -> Result<(WidgetWindow, DemoHandler), Box<dyn std::error::Error>> {
    let theme = Theme::default();
    let (mut scene, mut widgets) = super::panel_support::setup(theme)?;
    let (layout, handler) = mount(&mut scene, &mut widgets, None)?;
    Ok((
        WidgetWindow {
            view: super::panel_support::view(
                "PixelUI — Calendar",
                [316, 309],
                scene,
                layout,
                theme.workspace,
            ),
            widgets,
        },
        handler,
    ))
}

pub fn mount(
    scene: &mut Scene,
    widgets: &mut Widgets,
    root: Option<NodeId>,
) -> Result<(MeasuredLayout, DemoHandler), Box<dyn std::error::Error>> {
    let mut shown = CivilMonth::new(2026, 12)?;
    let mut selected = CivilDate::new(shown, 15)?;
    let mut time = CivilTime::new(9, 0)?;
    let mut leaf = |widget, width, height| -> Result<_, Box<dyn std::error::Error>> {
        let interactive = matches!(widget, Widget::Control { .. });
        let node = scene.insert(NodeSpec {
            parent: root,
            bounds: RectPx {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
            visible: true,
            hit_testable: interactive,
            focusable: interactive,
        })?;
        widgets.bind(scene, node, widget)?;
        Ok((
            node,
            LayoutNode::Leaf {
                node,
                preferred: LogicalSize { width, height },
            },
        ))
    };
    let before = leaf(
        control(
            PREVIOUS,
            "Prev",
            ControlKind::Button(ButtonStyle::Secondary),
        ),
        48,
        29,
    )?
    .1;
    let after = leaf(
        control(NEXT, "Next", ControlKind::Button(ButtonStyle::Secondary)),
        48,
        29,
    )?
    .1;
    let (header, month_leaf) = leaf(text_label(), 216, 29)?;
    let nav = [before, month_leaf, after];
    let mut grid = Vec::new();
    for label in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"] {
        grid.push(leaf(Widget::Label { text: label.into() }, 43, 25)?.1);
    }
    let mut dates = Vec::new();
    for cell in 0..42 {
        let (node, item) = leaf(
            control(
                ControlId(FIRST_DAY + cell),
                "",
                ControlKind::Button(ButtonStyle::Secondary),
            ),
            43,
            29,
        )?;
        dates.push(node);
        grid.push(item);
    }
    let (readout, selection) = leaf(text_label(), 313, 30)?;
    let clock = [
        leaf(control(HOUR, "Hour", number(23, time.hour())), 154, 30)?.1,
        leaf(
            control(MINUTE, "Minute", number(59, time.minute())),
            154,
            30,
        )?
        .1,
    ];
    let rows = [
        LayoutNode::Row {
            children: &nav,
            gap: 2,
        },
        LayoutNode::Grid {
            children: &grid,
            columns: 7,
            gap: 2,
        },
        LayoutNode::Row {
            children: &clock,
            gap: 2,
        },
        selection,
    ];
    let layout = MeasuredLayout::measure(&if root.is_some() {
        LayoutNode::Strip {
            axis: StripAxis::Vertical,
            stretch_child: 1,
            children: &rows,
            gap: 3,
        }
    } else {
        LayoutNode::Column {
            children: &rows,
            gap: 3,
        }
    })?;
    let calendar = CalendarView {
        header,
        cells: dates,
        readout,
    };
    calendar.update(scene, widgets, shown, selected, time)?;
    Ok((
        layout,
        Box::new(move |message, scene, widgets| {
            let WidgetMessage::Control(event) = message else {
                return Ok(());
            };
            match (event.control, event.change) {
                (PREVIOUS, ControlChange::Activated) => {
                    shown = shown.checked_add_months(-1).unwrap_or(shown)
                }
                (NEXT, ControlChange::Activated) => {
                    shown = shown.checked_add_months(1).unwrap_or(shown)
                }
                (HOUR, ControlChange::Value(value)) => {
                    if let Ok(next) = CivilTime::new(value as u8, time.minute()) {
                        time = next;
                    }
                }
                (MINUTE, ControlChange::Value(value)) => {
                    if let Ok(next) = CivilTime::new(time.hour(), value as u8) {
                        time = next;
                    }
                }
                (ControlId(key), ControlChange::Activated)
                    if (FIRST_DAY..FIRST_DAY + 42).contains(&key) =>
                {
                    if let Some(date) = shown.cells(WEEK_START)[(key - FIRST_DAY) as usize] {
                        selected = date;
                    }
                }
                _ => return Ok(()),
            }
            calendar.update(scene, widgets, shown, selected, time)
        }),
    ))
}

struct CalendarView {
    header: NodeId,
    cells: Vec<NodeId>,
    readout: NodeId,
}

impl CalendarView {
    fn update(
        &self,
        scene: &mut Scene,
        widgets: &mut Widgets,
        month: CivilMonth,
        selected: CivilDate,
        time: CivilTime,
    ) -> Result<(), WidgetError> {
        widgets.set_label(
            scene,
            self.header,
            format!("{:04}-{:02}", month.year(), month.month()),
        )?;
        for (node, date) in self.cells.iter().copied().zip(month.cells(WEEK_START)) {
            scene
                .set_visible(node, date.is_some())
                .map_err(WidgetError::Scene)?;
            if let Some(date) = date {
                let suffix = if date == selected { "*" } else { "" };
                widgets.set_label(scene, node, format!("{}{suffix}", date.day()))?;
            }
        }
        widgets.perform(
            scene,
            PREVIOUS,
            ControlAction::SetEnabled(month.checked_add_months(-1).is_some()),
        )?;
        widgets.perform(
            scene,
            NEXT,
            ControlAction::SetEnabled(month.checked_add_months(1).is_some()),
        )?;
        let chosen = selected.month();
        widgets.set_label(
            scene,
            self.readout,
            format!(
                "Selected {:04}-{:02}-{:02} {:02}:{:02}",
                chosen.year(),
                chosen.month(),
                selected.day(),
                time.hour(),
                time.minute()
            ),
        )
    }
}

fn text_label() -> Widget {
    Widget::Label {
        text: String::new(),
    }
}

fn number(max: i32, value: u8) -> ControlKind {
    ControlKind::Stepper(SteppedValue {
        min: 0,
        max,
        step: 1,
        value: i32::from(value),
    })
}

fn control(id: ControlId, label: &str, kind: ControlKind) -> Widget {
    Widget::Control {
        id,
        spec: ControlSpec {
            enabled: true,
            kind,
        },
        label: label.into(),
        skin: None,
    }
}
