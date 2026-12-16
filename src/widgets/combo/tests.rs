use super::*;

fn option(key: u64, label: &str) -> SelectOption {
    SelectOption {
        key: RowKey(key),
        label: label.into(),
    }
}

fn setup(mode: ComboMode) -> (Scene, Widgets, NodeId) {
    let mut scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 480,
        bottom: 320,
    })
    .unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let picker = widgets
        .mount_combo_box(
            &mut scene,
            None,
            ComboSpec {
                label: "Rendering backend".into(),
                options: vec![option(1, "Automatic")],
                mode,
                value: Some(ComboValue::Choice(RowKey(1))),
            },
        )
        .unwrap();
    scene
        .set_bounds(
            picker.node,
            RectPx {
                left: 20,
                top: 30,
                right: 195,
                bottom: 58,
            },
        )
        .unwrap();
    (scene, widgets, picker.node)
}

fn query(widgets: &mut Widgets, scene: &mut Scene, node: NodeId, text: &str) -> u64 {
    widgets
        .edit_text(scene, node, Edit::ReplaceAll(text))
        .unwrap();
    match widgets.combo_text_edited(scene, node).unwrap() {
        Some(WidgetMessage::ComboQuery {
            node: owner,
            revision,
        }) if owner == node => revision,
        message => panic!("expected a query, got {message:?}"),
    }
}

#[test]
fn strict_combo_keeps_editor_focus_and_rejects_late_and_duplicate_results() {
    let (mut scene, mut widgets, node) = setup(ComboMode::Strict);
    let old = query(&mut widgets, &mut scene, node, "r");
    let next = query(&mut widgets, &mut scene, node, "ra");
    assert!(next > old);
    assert!(
        !widgets
            .replace_combo_options(&mut scene, node, old, vec![option(2, "Wrong")])
            .unwrap()
    );
    assert_eq!(widgets.combo_key(&mut scene, node, Key::Enter), Some(None));
    assert_eq!(
        widgets.combo_value(&scene, node),
        Some(&ComboValue::Choice(RowKey(1)))
    );
    assert!(matches!(
        widgets.replace_combo_options(
            &mut scene,
            node,
            next,
            vec![option(2, "Duplicate"), option(2, "Duplicate")]
        ),
        Err(WidgetError::InvalidSelect)
    ));
    assert!(
        widgets
            .replace_combo_options(
                &mut scene,
                node,
                next,
                vec![option(3, "Ray trace"), option(4, "Raster")]
            )
            .unwrap()
    );
    assert_eq!(widgets.combo_key(&mut scene, node, Key::Down), Some(None));
    assert_eq!(widgets.combo_key(&mut scene, node, Key::Down), Some(None));
    assert_eq!(scene.focus(), Some(node));
    assert_eq!(widgets.text_editor(node).unwrap().text(), "ra");
    assert!(
        widgets
            .replace_combo_options(
                &mut scene,
                node,
                next,
                vec![option(4, "Raster"), option(3, "Ray trace")]
            )
            .unwrap()
    );
    assert_eq!(
        widgets.combo_key(&mut scene, node, Key::Enter),
        Some(Some(WidgetMessage::ComboChanged { node }))
    );
    assert_eq!(
        widgets.combo_value(&scene, node),
        Some(&ComboValue::Choice(RowKey(4)))
    );
    assert_eq!(widgets.text_editor(node).unwrap().text(), "Raster");
    assert!(
        !widgets
            .replace_combo_options(&mut scene, node, next, vec![])
            .unwrap()
    );
    let repeat = query(&mut widgets, &mut scene, node, "ra");
    assert!(repeat > next);
    assert!(
        !widgets
            .replace_combo_options(&mut scene, node, next, vec![])
            .unwrap()
    );
    scene.remove(node).unwrap();
    widgets.reflow_overlays(&mut scene, 1.).unwrap();
    assert!(
        !widgets
            .replace_combo_options(&mut scene, node, repeat, vec![])
            .unwrap()
    );
}

#[test]
fn free_text_requires_submit_and_preedit_cannot_publish_or_select() {
    let (mut scene, mut widgets, node) = setup(ComboMode::FreeText);
    query(&mut widgets, &mut scene, node, "Custom");
    widgets.text_field_mut(node).unwrap().preedit("拼", None);
    for key in [Key::Down, Key::Enter, Key::Escape] {
        assert_eq!(widgets.combo_key(&mut scene, node, key), Some(None));
    }
    assert_eq!(
        widgets.combo_value(&scene, node),
        Some(&ComboValue::Choice(RowKey(1)))
    );
    widgets.text_field_mut(node).unwrap().cancel();
    assert_eq!(
        widgets.combo_key(&mut scene, node, Key::Enter),
        Some(Some(WidgetMessage::ComboChanged { node }))
    );
    assert_eq!(
        widgets.combo_value(&scene, node),
        Some(&ComboValue::Text("Custom".into()))
    );
    query(&mut widgets, &mut scene, node, "discard");
    let _ = widgets.combo_key(&mut scene, node, Key::Escape);
    assert_eq!(widgets.text_editor(node).unwrap().text(), "Custom");
    assert_eq!(
        widgets.combo_value(&scene, node),
        Some(&ComboValue::Text("Custom".into()))
    );
}
