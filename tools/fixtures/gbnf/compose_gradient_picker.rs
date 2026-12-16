use pixelui::{
    layout::MeasuredLayout,
    scene::{RectPx, Rgba, Scene},
    widgets::{GradientStop, RowKey, Theme, WidgetMessage, Widgets, sample_gradient},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 640,
        bottom: 480,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let stops = vec![
        GradientStop {
            key: RowKey(1),
            offset: 0,
            color: Rgba {
                red: 255,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        },
        GradientStop {
            key: RowKey(2),
            offset: 1000,
            color: Rgba {
                red: 0,
                green: 0,
                blue: 255,
                alpha: 255,
            },
        },
    ];
    let picker = widgets.mount_gradient_picker(&mut scene, None, "Gradient", stops)?;
    let _layout = MeasuredLayout::measure(&picker.layout())?;
    let event = WidgetMessage::GradientChanged { node: picker.node };
    if let WidgetMessage::GradientChanged { node } = event {
        let saved = widgets.gradient_stops(&scene, node).unwrap();
        assert_eq!(sample_gradient(saved, 500).unwrap().alpha, 128);
    }
    Ok(())
}

#[test]
fn compose_gradient_stops() {
    main().unwrap();
}
