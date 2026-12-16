use pixelui::{
    layout::MeasuredLayout,
    scene::{RectPx, Scene},
    widgets::{
        ComboMode, ComboSpec, ComboValue, ListRow, ListRowKind, ListSelectionMode, RowKey,
        SelectListSpec, SelectOption, Theme, WidgetMessage, Widgets,
    },
};

fn catalog_reply(
    message: WidgetMessage,
    scene: &mut Scene,
    widgets: &mut Widgets,
) -> Result<(), pixelui::widgets::WidgetError> {
    if let WidgetMessage::ComboQuery { node, revision } = message {
        let query = widgets
            .text_editor(node)
            .map(|field| field.text())
            .unwrap_or_default()
            .to_lowercase();
        let options = ["Automatic", "Raster"]
            .into_iter()
            .enumerate()
            .filter(|(_, label)| label.to_lowercase().contains(&query))
            .map(|(key, label)| SelectOption {
                key: RowKey(key as u64),
                label: label.into(),
            })
            .collect();
        widgets.replace_combo_options(scene, node, revision, options)?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 320,
        bottom: 240,
    })?;
    let mut widgets = Widgets::new(Theme::default())?;
    let first = ListRow::item(RowKey(1), "Ink");
    let second = ListRow::item(RowKey(2), "海蓝");
    let disabled = ListRow {
        key: RowKey(3),
        label: "Not installed".into(),
        kind: ListRowKind::Disabled,
    };
    let tags = widgets.mount_select_list(
        &mut scene,
        None,
        SelectListSpec {
            label: "Asset tags".into(),
            mode: ListSelectionMode::Multiple,
            searchable: true,
            rows: vec![
                ListRow::section(RowKey(9), "Paint"),
                first,
                second.clone(),
                disabled,
            ],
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
    widgets.replace_select_rows(&mut scene, tags.node, vec![second])?;
    assert_eq!(
        widgets.select_keys(&scene, tags.node),
        Some(&[RowKey(2)][..])
    );
    let render = widgets.mount_combo_box(
        &mut scene,
        None,
        ComboSpec {
            label: "Engine".into(),
            mode: ComboMode::FreeText,
            options: vec![],
            value: Some(ComboValue::Text("Custom".into())),
        },
    )?;
    assert_eq!(
        widgets.combo_value(&scene, render.node),
        Some(&ComboValue::Text("Custom".into()))
    );
    catalog_reply(
        WidgetMessage::ComboQuery {
            node: render.node,
            revision: 0,
        },
        &mut scene,
        &mut widgets,
    )?;
    Ok(())
}

#[test]
fn mount_searchable_tags_and_refresh_by_key() {
    main().unwrap();
}
