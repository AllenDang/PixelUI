use pixelui::{
    layout::MeasuredLayout,
    scene::{RectPx, Scene},
    widgets::{OutlineItem, RowKey, Theme, TreePickerMode, TreePickerSpec, WidgetMessage, Widgets},
};

fn nodes(leaf_parent: RowKey) -> Vec<OutlineItem> {
    vec![
        OutlineItem {
            key: RowKey(1),
            parent: None,
            label: "Images".into(),
            expanded: true,
        },
        OutlineItem {
            key: RowKey(2),
            parent: None,
            label: "Archives".into(),
            expanded: false,
        },
        OutlineItem {
            key: RowKey(3),
            parent: Some(leaf_parent),
            label: "Lantern".into(),
            expanded: false,
        },
    ]
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 640,
        bottom: 480,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let field = widgets.mount_tree_picker(
        &mut scene,
        None,
        "Asset path",
        TreePickerSpec {
            items: nodes(RowKey(1)),
            mode: TreePickerMode::Cascade,
            allow_branches: false,
            selected: Some(RowKey(3)),
        },
    )?;
    let _layout = MeasuredLayout::measure(&field.layout())?;
    let message = WidgetMessage::TreePickerChanged { node: field.node };
    if let WidgetMessage::TreePickerChanged { node } = message {
        assert_eq!(
            widgets.tree_picker_path(&scene, node),
            Some(vec![RowKey(1), RowKey(3)])
        );
    }
    widgets.replace_tree_picker_items(&mut scene, field.node, nodes(RowKey(2)))?;
    assert_eq!(
        widgets.tree_picker_path(&scene, field.node),
        Some(vec![RowKey(2), RowKey(3)])
    );
    Ok(())
}

#[test]
fn move_a_selection_without_losing_its_identity() {
    main().unwrap();
}
