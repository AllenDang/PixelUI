use pixelui::{
    layout::MeasuredLayout,
    raster::{ExtentPx, Pixel},
    scene::{NodeId, NodeSpec, RectPx, Rgba, Scene},
    widgets::{
        ColorChange, Image, PickerSpec, PickerValue, PixelCanvas, Texel, Theme, Widget,
        WidgetError, WidgetMessage, Widgets,
    },
};

fn sample_pick(
    event: WidgetMessage,
    scene: &mut Scene,
    widgets: &mut Widgets,
    picker: NodeId,
) -> Result<Option<ColorChange>, WidgetError> {
    let WidgetMessage::CanvasPicked { node, texel } = event else {
        return Ok(None);
    };
    let Some(Widget::PixelCanvas(canvas)) = widgets.widget(scene, node) else {
        return Ok(None);
    };
    let Some(color) = canvas.sample_color(texel) else {
        return Ok(None);
    };
    widgets.preview_picker_color(scene, picker, color)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 360,
        bottom: 600,
    };
    let mut scene = Scene::new(bounds)?;
    let mut widgets = Widgets::new(Theme::default())?;
    let paint = Rgba {
        red: 255,
        green: 0,
        blue: 0,
        alpha: 128,
    };
    let saved = Rgba {
        red: 0,
        green: 0,
        blue: 0,
        alpha: 255,
    };
    let source = Image::new(
        ExtentPx {
            width: 1,
            height: 1,
        },
        vec![Pixel::from_straight(paint)],
    )?;
    let canvas = scene.insert(NodeSpec {
        parent: None,
        visible: true,
        hit_testable: true,
        focusable: true,
        bounds,
        fill: saved,
    })?;
    widgets.bind_managed(
        &mut scene,
        canvas,
        Widget::PixelCanvas(PixelCanvas::centered(source, 8)?),
    )?;
    let picker = widgets.mount_picker_popup(
        &mut scene,
        None,
        "Brush color",
        PickerSpec::ColorStudio {
            value: saved,
            palette: &[("Ink", saved), ("Paint", paint)],
        },
    )?;
    let _layout = MeasuredLayout::measure(&picker.layout())?;
    let event = WidgetMessage::CanvasPicked {
        node: canvas,
        texel: Texel { x: 0, y: 0 },
    };
    assert_eq!(
        sample_pick(event, &mut scene, &mut widgets, picker.node)?,
        Some(ColorChange::Preview(paint))
    );
    assert_eq!(
        widgets.picker_value(&scene, picker.node),
        Some(PickerValue::Color(saved))
    );
    Ok(())
}

#[test]
fn sampling_updates_only_the_draft() {
    main().unwrap();
}
