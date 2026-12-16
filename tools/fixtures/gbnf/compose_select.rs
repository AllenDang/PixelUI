use pixelui::{
    layout::MeasuredLayout,
    scene::{RectPx, Scene},
    widgets::{ListSelectionMode, RowKey, SelectOption, SelectSpec, Theme, Widgets},
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 320,
        bottom: 240,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let first = SelectOption {
        key: RowKey(1),
        label: "Ink".into(),
    };
    let second = SelectOption {
        key: RowKey(2),
        label: "海蓝".into(),
    };
    let tags = widgets.mount_select(
        &mut scene,
        None,
        SelectSpec {
            label: "Asset tags".into(),
            mode: ListSelectionMode::Multiple,
            options: vec![first, second.clone()],
            selected: vec![RowKey(2)],
        },
    )?;
    let layout = MeasuredLayout::measure(&tags.layout())?;
    assert!(layout.preferred().width > 0);
    widgets.set_select_keys(&mut scene, tags.node, vec![RowKey(2), RowKey(1)])?;
    assert_eq!(
        widgets.select_keys(&scene, tags.node),
        Some(&[RowKey(1), RowKey(2)][..])
    );
    widgets.replace_select_options(&mut scene, tags.node, vec![second])?;
    assert_eq!(
        widgets.select_keys(&scene, tags.node),
        Some(&[RowKey(2)][..])
    );
    Ok(())
}

#[test]
fn mount_searchable_tags_and_refresh_by_key() {
    main().unwrap();
}
