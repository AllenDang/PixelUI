use pixelui::{
    layout::MeasuredLayout,
    scene::{RectPx, Scene},
    widgets::{RangeSliderSpec, Theme, WidgetMessage, Widgets},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 640,
        bottom: 480,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let slider = widgets.mount_range_slider(
        &mut scene,
        None,
        RangeSliderSpec {
            label: "Export levels".into(),
            min: 0,
            max: 100,
            step: 5,
            min_gap: 12,
            lower: 20,
            upper: 80,
        },
    )?;
    let _layout = MeasuredLayout::measure(&slider.layout())?;
    assert!(
        widgets
            .set_range_slider_value(&mut scene, slider.node, 50, 60)
            .is_err()
    );
    assert_eq!(
        widgets.range_slider_value(&scene, slider.node),
        Some((20, 80))
    );
    widgets.set_range_slider_value(&mut scene, slider.node, 50, 65)?;
    let event = WidgetMessage::RangeSliderChanged {
        node: slider.node,
        lower: 50,
        upper: 65,
    };
    if let WidgetMessage::RangeSliderChanged { node, lower, upper } = event {
        assert_eq!(
            widgets.range_slider_value(&scene, node),
            Some((lower, upper))
        );
    }
    Ok(())
}

#[test]
fn compose_atomic_range() {
    main().unwrap();
}
