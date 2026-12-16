use pixelui::{
    layout::MeasuredLayout,
    scene::{RectPx, Scene},
    widgets::{
        CivilDate, CivilLimits, CivilMonth, CivilTime, DateSpan, PickerSpec, PickerValue, Theme,
        Weekday, Widgets,
    },
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 640,
        bottom: 480,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let month = CivilMonth::new(2027, 1)?;
    let start = CivilDate::new(month, 4)?;
    let blocked = CivilDate::new(month, 5)?;
    let end = CivilDate::new(month, 31)?;
    let morning = CivilTime::new(9, 0)?;
    let value = PickerValue::DateTime {
        date: start,
        time: morning,
    };
    let picker = widgets.mount_civil_picker(
        &mut scene,
        None,
        "Appointment",
        PickerSpec::DateTime {
            date: start,
            time: morning,
            week_start: Weekday::Monday,
        },
        CivilLimits {
            dates: Some(DateSpan { start, end }),
            times: Some((morning, CivilTime::new(17, 30)?)),
            disabled_dates: &[blocked],
        },
    )?;
    let _layout = MeasuredLayout::measure(&picker.layout())?;
    assert!(
        widgets
            .set_picker_value(
                &mut scene,
                picker.node,
                PickerValue::DateTime {
                    date: blocked,
                    time: morning
                }
            )
            .is_err()
    );
    assert!(
        widgets
            .set_picker_value(
                &mut scene,
                picker.node,
                PickerValue::DateTime {
                    date: start,
                    time: CivilTime::new(18, 0)?
                }
            )
            .is_err()
    );
    assert_eq!(widgets.picker_value(&scene, picker.node), Some(value));
    widgets.set_picker_value(
        &mut scene,
        picker.node,
        PickerValue::DateTime {
            date: end,
            time: morning,
        },
    )?;
    Ok(())
}

#[test]
fn reject_invalid_assignment_without_resetting_the_value() {
    main().unwrap();
}
