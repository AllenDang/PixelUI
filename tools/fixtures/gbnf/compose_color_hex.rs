use pixelui::{
    layout::MeasuredLayout,
    scene::{RectPx, Rgba, Scene},
    widgets::{PickerSpec, PickerValue, Theme, Widgets},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 320,
        bottom: 400,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let ink = Rgba {
        red: 22,
        green: 55,
        blue: 89,
        alpha: 255,
    };
    let mist = Rgba { alpha: 128, ..ink };
    let picker = widgets.mount_picker(
        &mut scene,
        None,
        PickerSpec::ColorWithHex {
            value: ink,
            palette: &[("Mist", mist)],
        },
    )?;
    let layout = MeasuredLayout::measure(&picker.layout())?;
    assert_eq!(layout.preferred(), picker.preferred);
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::Color(ink))
    );
    widgets.set_picker_value(&mut scene, picker.node, PickerValue::Color(mist))?;
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::Color(mist))
    );
    Ok(())
}

#[test]
fn mount_and_replace_a_hex_color_picker() {
    main().unwrap();
}
