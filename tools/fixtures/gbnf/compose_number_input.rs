use pixelui::{
    layout::MeasuredLayout,
    scene::{RectPx, Scene},
    widgets::{NumberInputSpec, Theme, WidgetMessage, Widgets},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 640,
        bottom: 480,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let field = widgets.mount_number_input(
        &mut scene,
        None,
        NumberInputSpec {
            label: "Stroke width".into(),
            unit: Some("px".into()),
            decimals: 2,
            min: 25,
            max: 2400,
            step: 25,
            value: 175,
        },
    )?;
    let _layout = MeasuredLayout::measure(&field.layout())?;
    widgets.set_number_value(&mut scene, field.node, 350)?;
    let message = WidgetMessage::NumberChanged {
        node: field.node,
        value: 350,
    };
    if let WidgetMessage::NumberChanged { node, value } = message {
        assert_eq!(widgets.number_value(&scene, node), Some(value));
    }
    assert!(
        widgets
            .set_number_value(&mut scene, field.node, 2401)
            .is_err()
    );
    assert_eq!(widgets.number_value(&scene, field.node), Some(350));
    Ok(())
}

#[test]
fn compose_exact_decimal_values() {
    main().unwrap();
}
