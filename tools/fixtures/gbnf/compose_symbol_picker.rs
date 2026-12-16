use pixelui::{
    layout::MeasuredLayout,
    scene::{NodeSpec, RectPx, Rgba, Scene},
    widgets::{RowKey, SymbolItem, TextField, Theme, Widget, Widgets},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 640,
        bottom: 480,
    };
    let mut scene = Scene::new(bounds)?;
    let mut widgets = Widgets::new(Theme::default())?;
    let target = scene.insert(NodeSpec {
        bounds,
        parent: None,
        visible: true,
        focusable: true,
        hit_testable: true,
        fill: Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
    })?;
    widgets.bind_managed(
        &scene,
        target,
        Widget::TextField(Box::new(TextField::search(256, String::new())?)),
    )?;
    let picker = widgets.mount_symbol_picker(
        &mut scene,
        None,
        "Symbols",
        target,
        vec![SymbolItem {
            key: RowKey(0),
            glyph: "👩‍💻".into(),
            name: "Technologist".into(),
            category: "People".into(),
            keywords: "coder developer".into(),
        }],
    )?;
    let _layout = MeasuredLayout::measure(&picker.layout())?;
    assert!(widgets.asset_picker_keys(&scene, picker.node).is_none());
    Ok(())
}

#[test]
fn compose_symbol_grid() {
    main().unwrap();
}
