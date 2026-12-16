use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::scene::{NodeId, NodeSpec, RectPx, Rgba, Scene};
#[cfg(feature = "text-widgets")]
use pixelui::widgets::CivilLimits;
use pixelui::widgets::{
    CivilDate, CivilMonth, CivilPeriod, CivilTime, DateSpan, PickerChange, PickerSpec, TextRole,
    Theme, Weekday, Widget, WidgetError, WidgetMessage, Widgets,
};

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (window, handler) = build()?;
    run_interactive_windows(vec![window], handler)?;
    Ok(())
}

type DemoHandler =
    Box<dyn FnMut(WidgetMessage, &mut Scene, &mut Widgets) -> Result<(), WidgetError>>;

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
    let mut date = CivilDate::new(CivilMonth::new(2026, 12)?, 15)?;
    let mut time = CivilTime::new(9, 0)?;
    let compact = root.is_some();
    let date_time = if compact {
        Some(widgets.mount_picker_popup(
            scene,
            root,
            "Date & time",
            PickerSpec::DateTime {
                date,
                time,
                week_start: Weekday::Monday,
            },
        )?)
    } else {
        None
    };
    let date_spec = PickerSpec::Date {
        value: date,
        week_start: Weekday::Monday,
    };
    let calendar = if compact {
        widgets.mount_picker_popup(scene, root, "Date", date_spec)?
    } else {
        widgets.mount_picker(scene, root, date_spec)?
    };
    let clock_spec = PickerSpec::Time(time);
    let clock = if compact {
        widgets.mount_picker_popup(scene, root, "Time", clock_spec)?
    } else {
        widgets.mount_picker(scene, root, clock_spec)?
    };
    let readout = scene.insert(NodeSpec {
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
        hit_testable: false,
        focusable: false,
    })?;
    widgets.bind_managed(
        scene,
        readout,
        Widget::Label {
            text: display(date, time, compact),
        },
    )?;
    widgets.set_text_role(scene, readout, TextRole::Hint)?;
    let rows = [
        calendar.layout(),
        clock.layout(),
        LayoutNode::Leaf {
            node: readout,
            preferred: LogicalSize {
                width: 216,
                height: if compact { 22 } else { 30 },
            },
        },
    ];
    #[cfg(feature = "time-zones")]
    let zone = compact
        .then(|| widgets.mount_time_zone_picker(scene, root, "Time zone", Some("Europe/London")))
        .transpose()?;
    #[cfg(feature = "time-zones")]
    let zone_status = if zone.is_some() {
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
            hit_testable: false,
            focusable: false,
        })?;
        widgets.bind_managed(
            scene,
            node,
            Widget::Label {
                text: zone_readout("Europe/London", date, time),
            },
        )?;
        widgets.set_text_role(scene, node, TextRole::Hint)?;
        Some(node)
    } else {
        None
    };
    #[cfg(feature = "text-widgets")]
    let exact = if compact {
        let dates = Some(DateSpan {
            start: CivilDate::new(date.month(), 5)?,
            end: CivilDate::new(CivilMonth::new(2027, 2)?, 15)?,
        });
        let disabled = [
            CivilDate::new(date.month(), 16)?,
            CivilDate::new(CivilMonth::new(2027, 1)?, 2)?,
        ];
        let times = Some((CivilTime::new(8, 30)?, CivilTime::new(18, 0)?));
        Some([
            widgets.mount_civil_picker(
                scene,
                root,
                "Exact date",
                date_spec,
                CivilLimits {
                    dates,
                    disabled_dates: &disabled,
                    ..Default::default()
                },
            )?,
            widgets.mount_civil_picker(
                scene,
                root,
                "Exact time",
                clock_spec,
                CivilLimits {
                    times,
                    ..Default::default()
                },
            )?,
            widgets.mount_civil_picker(
                scene,
                root,
                "Schedule",
                PickerSpec::DateTime {
                    date,
                    time,
                    week_start: Weekday::Monday,
                },
                CivilLimits {
                    dates,
                    times,
                    disabled_dates: &disabled,
                },
            )?,
        ])
    } else {
        None
    };
    let layout = if let Some(date_time) = date_time {
        let [date_only, time_only, readout] = rows;
        let span = widgets.mount_picker_popup(
            scene,
            root,
            "Date range",
            PickerSpec::DateRange {
                value: DateSpan {
                    start: CivilDate::new(date.month(), 12)?,
                    end: date,
                },
                min: Some(CivilDate::new(date.month(), 5)?),
                max: Some(CivilDate::new(CivilMonth::new(2027, 1)?, 15)?),
                week_start: Weekday::Monday,
            },
        )?;
        let week = widgets.mount_picker_popup(
            scene,
            root,
            "ISO week",
            PickerSpec::Period(CivilPeriod::IsoWeek {
                year: 2026,
                week: 12,
            }),
        )?;
        let quarter = widgets.mount_picker_popup(
            scene,
            root,
            "Quarter",
            PickerSpec::Period(CivilPeriod::Quarter {
                year: 2026,
                quarter: 4,
            }),
        )?;
        #[cfg(feature = "text-widgets")]
        let exact_row = exact.unwrap()[..2]
            .iter()
            .map(|picker| picker.layout())
            .collect::<Vec<_>>();
        let children = [
            date_time.layout(),
            date_only,
            time_only,
            readout,
            span.layout(),
            week.layout(),
            quarter.layout(),
            #[cfg(feature = "text-widgets")]
            LayoutNode::Row {
                children: &exact_row,
                gap: 2,
            },
            #[cfg(feature = "text-widgets")]
            exact.unwrap()[2].layout(),
            #[cfg(feature = "time-zones")]
            zone.unwrap().layout(),
            #[cfg(feature = "time-zones")]
            LayoutNode::Leaf {
                node: zone_status.unwrap(),
                preferred: LogicalSize {
                    width: 216,
                    height: 22,
                },
            },
        ];
        MeasuredLayout::measure(&LayoutNode::Column {
            children: &children,
            gap: 3,
        })?
    } else {
        MeasuredLayout::measure(&LayoutNode::Strip {
            axis: StripAxis::Vertical,
            children: &rows,
            gap: 3,
            stretch_child: 0,
        })?
    };
    Ok((
        layout,
        Box::new(move |message, scene, widgets| {
            match message {
                WidgetMessage::PickerChanged {
                    node,
                    change: PickerChange::Date(value),
                } if node == calendar.node => date = value,
                WidgetMessage::PickerChanged {
                    node,
                    change: PickerChange::Time(value),
                } if node == clock.node => time = value,
                WidgetMessage::PickerChanged {
                    node,
                    change:
                        PickerChange::DateTime {
                            date: selected,
                            time: clock,
                        },
                } if date_time.is_some_and(|picker| node == picker.node) => {
                    date = selected;
                    time = clock;
                }
                #[cfg(feature = "text-widgets")]
                WidgetMessage::PickerChanged { node, change }
                    if exact.is_some_and(|pickers| {
                        pickers.iter().any(|picker| picker.node == node)
                    }) =>
                {
                    match change {
                        PickerChange::Date(value) => date = value,
                        PickerChange::Time(value) => time = value,
                        PickerChange::DateTime {
                            date: next,
                            time: clock,
                        } => {
                            date = next;
                            time = clock;
                        }
                        _ => return Ok(()),
                    }
                }
                #[cfg(feature = "time-zones")]
                WidgetMessage::SelectChanged { node }
                    if zone.is_some_and(|picker| picker.node == node) => {}
                _ => return Ok(()),
            }
            #[cfg(feature = "time-zones")]
            if let (Some(zone), Some(status)) = (zone, zone_status)
                && let Some(name) = widgets.time_zone_value(scene, zone.node)
            {
                widgets.set_label(scene, status, zone_readout(name, date, time))?;
            }
            widgets.set_label(scene, readout, display(date, time, compact))
        }),
    ))
}

#[cfg(feature = "time-zones")]
fn zone_readout(zone: &str, date: CivilDate, time: CivilTime) -> String {
    use pixelui::widgets::{LocalTimeResolution, resolve_local_time, time_zone_data_version};
    let state = match resolve_local_time(zone, date, time) {
        Some(LocalTimeResolution::Unique(_)) => "One UTC instant",
        Some(LocalTimeResolution::Gap) => "Gap · local time skipped",
        Some(LocalTimeResolution::Fold { .. }) => "Fold · choose an occurrence",
        None => "Time cannot be resolved",
    };
    format!("{state} · {}", time_zone_data_version())
}

fn display(date: CivilDate, time: CivilTime, compact: bool) -> String {
    format!(
        "{}{:04}-{:02}-{:02} {:02}:{:02}",
        if compact { "" } else { "Selected " },
        date.month().year(),
        date.month().month(),
        date.day(),
        time.hour(),
        time.minute()
    )
}
