use pixelui::{
    layout::{LayoutNode, MeasuredLayout},
    scene::{RectPx, Rgba, Scene},
    widgets::{CivilDate, CivilMonth, CivilTime, PickerSpec, PickerValue, Theme, Weekday, Widgets},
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
    let date_picker = widgets.mount_picker(
        &mut scene,
        None,
        PickerSpec::Date {
            value: day,
            week_start: Weekday::Monday,
        },
    )?;
    let clock = widgets.mount_picker(&mut scene, None, PickerSpec::Time(time))?;
    let color = widgets.mount_picker(
        &mut scene,
        None,
        PickerSpec::Color {
            value: ink,
            palette: &[("Ink", ink)],
        },
    )?;
    let layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &[date_picker.layout(), clock.layout(), color.layout()],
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
    Ok(())
}

#[test]
fn assemble_and_update_three_pickers_without_a_window() {
    main().unwrap();
}
