use pixelui::{
    layout::MeasuredLayout,
    scene::{RectPx, Scene},
    widgets::{FontValue, Theme, WidgetMessage, Widgets},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 640,
        bottom: 480,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let font = widgets.mount_font_picker(
        &mut scene,
        None,
        "Font",
        "PixelUI 123",
        FontValue {
            family: "Arial".into(),
            face: String::new(),
            size: 24,
        },
    )?;
    let _layout = MeasuredLayout::measure(&font.layout())?;
    widgets.refresh_font_picker(&mut scene, font.node)?;
    let event = WidgetMessage::FontChanged { node: font.node };
    if let WidgetMessage::FontChanged { node } = event {
        let selected = widgets.font_picker_value(&scene, node).unwrap();
        assert!(!selected.family.is_empty());
        assert_eq!(selected.size, 24);
    }
    Ok(())
}

#[test]
fn font_catalog_resolves_a_public_selection() {
    main().unwrap();
}
