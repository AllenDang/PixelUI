use pixelui::{
    layout::{LayoutNode, MeasuredLayout},
    scene::{RectPx, Rgba, Scene},
    widgets::{
        CivilDate, CivilMonth, CivilPeriod, CivilTime, DateSpan, PickerSpec, PickerValue, Theme,
        Weekday, Widgets,
    },
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 320,
        bottom: 600,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let day = CivilDate::new(CivilMonth::new(2028, 2)?, 29)?;
    let time = CivilTime::new(9, 0)?;
    let ink = Rgba {
        red: 42,
        green: 52,
        blue: 62,
        alpha: 255,
    };
    let date_picker = widgets.mount_picker_popup(
        &mut scene,
        None,
        "Date",
        PickerSpec::Date {
            value: day,
            week_start: Weekday::Monday,
        },
    )?;
    let clock = widgets.mount_picker_popup(&mut scene, None, "Time", PickerSpec::Time(time))?;
    let appointment = widgets.mount_picker_popup(
        &mut scene,
        None,
        "Appointment",
        PickerSpec::DateTime {
            date: day,
            time,
            week_start: Weekday::Monday,
        },
    )?;
    let color = widgets.mount_picker_popup(
        &mut scene,
        None,
        "Color",
        PickerSpec::Color {
            value: ink,
            palette: &[("Ink", ink)],
        },
    )?;
    let layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &[
            date_picker.layout(),
            clock.layout(),
            appointment.layout(),
            color.layout(),
        ],
        gap: 2,
    })?;
    assert!(layout.preferred().height > clock.preferred.height);
    assert_eq!(
        widgets.picker_value(&scene, date_picker.node),
        Some(PickerValue::Date(day))
    );
    assert_eq!(
        widgets.picker_value(&scene, color.node),
        Some(PickerValue::Color(ink))
    );
    let later = CivilTime::new(10, 30)?;
    widgets.set_picker_value(&mut scene, clock.node, PickerValue::Time(later))?;
    assert_eq!(
        widgets.picker_value(&scene, clock.node),
        Some(PickerValue::Time(later))
    );
    widgets.set_picker_value(
        &mut scene,
        appointment.node,
        PickerValue::DateTime {
            date: day,
            time: later,
        },
    )?;
    assert_eq!(
        widgets.picker_value(&scene, appointment.node),
        Some(PickerValue::DateTime {
            date: day,
            time: later
        })
    );
    let span = DateSpan {
        start: CivilDate::new(day.month(), 1)?,
        end: day,
    };
    let picker = widgets.mount_picker_popup(
        &mut scene,
        None,
        "Date range",
        PickerSpec::DateRange {
            value: span,
            min: Some(span.start),
            max: None,
            week_start: Weekday::Monday,
        },
    )?;
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::DateRange(span))
    );
    for period in [
        CivilPeriod::Month(day.month()),
        CivilPeriod::Year(2026),
        CivilPeriod::Quarter {
            year: 2026,
            quarter: 4,
        },
        CivilPeriod::IsoWeek {
            year: 2020,
            week: 53,
        },
    ] {
        let picker =
            widgets.mount_picker_popup(&mut scene, None, "Period", PickerSpec::Period(period))?;
        assert_eq!(
            widgets.picker_value(&scene, picker.node),
            Some(PickerValue::Period(period))
        );
    }
    Ok(())
}

#[test]
fn assemble_and_update_pickers_without_a_window() {
    main().unwrap();
}
