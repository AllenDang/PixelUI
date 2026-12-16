use pixelui::{
    layout::MeasuredLayout,
    scene::{RectPx, Scene},
    widgets::{AssetItem, AssetSpec, ListSelectionMode, RowKey, Theme, WidgetMessage, Widgets},
};

fn icon() -> AssetItem {
    AssetItem {
        key: RowKey(1),
        label: "Folder".into(),
        kind: "Icon".into(),
        thumbnail: None,
        preview: None,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 640,
        bottom: 480,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let picker = widgets.mount_asset_picker(
        &mut scene,
        None,
        "Project assets",
        AssetSpec {
            items: vec![icon()],
            mode: ListSelectionMode::Multiple,
            selected: vec![RowKey(1)],
        },
    )?;
    let _layout = MeasuredLayout::measure(&picker.layout())?;
    widgets.replace_asset_items(&mut scene, picker.node, vec![icon()])?;
    let message = WidgetMessage::AssetChanged { node: picker.node };
    if let WidgetMessage::AssetChanged { node } = message {
        assert_eq!(
            widgets.asset_picker_keys(&scene, node),
            Some(&[RowKey(1)][..])
        );
    }
    widgets.replace_asset_items(&mut scene, picker.node, vec![])?;
    assert_eq!(
        widgets.asset_picker_keys(&scene, picker.node),
        Some(&[][..])
    );
    Ok(())
}

#[test]
fn resolve_project_assets_by_key_without_opening_files() {
    main().unwrap();
}
