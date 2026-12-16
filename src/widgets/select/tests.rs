use super::*;
use crate::text::Edit;

fn setup() -> (Scene, Widgets) {
    let scene = Scene::new(RectPx {
        left: 0,
        top: 0,
        right: 640,
        bottom: 480,
    })
    .unwrap();
    (scene, Widgets::new(Theme::default()).unwrap())
}

fn entry(key: u64, label: &str) -> SelectOption {
    SelectOption {
        key: RowKey(key),
        label: label.into(),
    }
}

fn mount(scene: &mut Scene, widgets: &mut Widgets, mode: ListSelectionMode) -> Picker {
    let picker = widgets
        .mount_select(
            scene,
            None,
            SelectSpec {
                label: "Choose a palette".into(),
                mode,
                selected: vec![RowKey(1)],
                options: vec![entry(1, "Ember"), entry(2, "海蓝"), entry(3, "MIST")],
            },
        )
        .unwrap();
    scene
        .set_bounds(
            picker.node,
            RectPx {
                left: 20,
                top: 20,
                right: 200,
                bottom: 48,
            },
        )
        .unwrap();
    picker
}

fn trigger(scene: &mut Scene, widgets: &mut Widgets, node: NodeId) -> Option<WidgetMessage> {
    let event = widgets.activate(scene, node).unwrap().unwrap();
    widgets.control_message(scene, event).unwrap()
}

fn parts(widgets: &Widgets, picker: Picker) -> (NodeId, NodeId, NodeId, Option<NodeId>) {
    let select = widgets.selects.get(&picker.node).unwrap();
    (select.popup, select.query, select.list, select.apply)
}

fn filter(scene: &mut Scene, widgets: &mut Widgets, query: NodeId, text: &str) {
    widgets
        .edit_text(scene, query, Edit::ReplaceAll(text))
        .unwrap();
    assert!(widgets.refresh_select_query(scene, query));
}

#[test]
fn single_select_filters_unicode_and_commits_through_enter_once() {
    let (mut scene, mut widgets) = setup();
    let picker = mount(&mut scene, &mut widgets, ListSelectionMode::Single);
    let (popup, query, list, _) = parts(&widgets, picker);
    assert_eq!(trigger(&mut scene, &mut widgets, picker.node), None);
    assert_eq!(scene.modal_root(), Some(popup));
    assert_eq!(scene.focus(), Some(query));
    filter(&mut scene, &mut widgets, query, "  mIsT ");
    let Some(Widget::List(view)) = widgets.widget(&scene, list) else {
        panic!()
    };
    assert_eq!(view.item_count(), 1);
    assert_eq!(view.label(view.source_at(0).unwrap()), Some("MIST"));
    filter(&mut scene, &mut widgets, query, "蓝");
    assert_eq!(
        widgets.select_query_key(&mut scene, query, Key::Enter),
        Some(Some(WidgetMessage::SelectChanged { node: picker.node }))
    );
    assert_eq!(scene.modal_root(), None);
    assert_eq!(scene.focus(), Some(picker.node));
    assert_eq!(
        widgets.select_keys(&scene, picker.node),
        Some(&[RowKey(2)][..])
    );
    assert_eq!(
        widgets.select_query_key(&mut scene, query, Key::Enter),
        Some(None)
    );
    assert_eq!(trigger(&mut scene, &mut widgets, picker.node), None);
    assert_eq!(widgets.text_editor(query).unwrap().text(), "");
    assert_eq!(
        widgets.select_query_key(&mut scene, query, Key::Enter),
        Some(None)
    );
}

#[test]
fn multi_select_keeps_unshown_drafts_and_only_apply_commits() {
    let (mut scene, mut widgets) = setup();
    let picker = mount(&mut scene, &mut widgets, ListSelectionMode::Multiple);
    let (popup, query, list, apply) = parts(&widgets, picker);
    let apply = apply.unwrap();
    trigger(&mut scene, &mut widgets, picker.node);
    filter(&mut scene, &mut widgets, query, "海");
    assert_eq!(
        widgets.select_query_key(&mut scene, query, Key::Enter),
        Some(None)
    );
    filter(&mut scene, &mut widgets, query, "mist");
    assert_eq!(
        widgets.select_query_key(&mut scene, query, Key::Enter),
        Some(None)
    );
    assert_eq!(
        widgets.select_keys(&scene, picker.node),
        Some(&[RowKey(1)][..])
    );
    assert_eq!(
        widgets.select_query_key(&mut scene, query, Key::Escape),
        Some(None)
    );
    assert_eq!(scene.focus(), Some(picker.node));
    trigger(&mut scene, &mut widgets, picker.node);
    assert_eq!(widgets.list_selected_keys(list), Some(vec![RowKey(1)]));
    filter(&mut scene, &mut widgets, query, "海");
    widgets.select_query_key(&mut scene, query, Key::Enter);
    filter(&mut scene, &mut widgets, query, "mist");
    widgets.select_query_key(&mut scene, query, Key::Enter);
    assert_eq!(scene.modal_root(), Some(popup));
    assert_eq!(
        trigger(&mut scene, &mut widgets, apply),
        Some(WidgetMessage::SelectChanged { node: picker.node })
    );
    assert_eq!(
        widgets.select_keys(&scene, picker.node),
        Some(&[RowKey(1), RowKey(2), RowKey(3)][..])
    );
}

#[test]
fn composition_and_invalid_replacements_do_not_change_selection() {
    let (mut scene, mut widgets) = setup();
    let picker = mount(&mut scene, &mut widgets, ListSelectionMode::Multiple);
    let (popup, query, list, apply) = parts(&widgets, picker);
    trigger(&mut scene, &mut widgets, picker.node);
    assert!(matches!(
        widgets.replace_select_options(
            &mut scene,
            picker.node,
            vec![entry(1, "duplicate"), entry(1, "unchanged")]
        ),
        Err(WidgetError::InvalidSelect)
    ));
    assert!(matches!(
        widgets.set_select_keys(&mut scene, picker.node, vec![RowKey(8)]),
        Err(WidgetError::InvalidSelect)
    ));
    widgets.text_field_mut(query).unwrap().preedit("拼", None);
    assert!(!widgets.accepts_input_owner(&scene, list));
    assert!(!widgets.accepts_input_owner(&scene, apply.unwrap()));
    assert_eq!(
        widgets.select_query_key(&mut scene, query, Key::Enter),
        Some(None)
    );
    assert_eq!(
        widgets.select_query_key(&mut scene, query, Key::Escape),
        Some(None)
    );
    assert_eq!(scene.modal_root(), Some(popup));
    assert_eq!(
        widgets.select_keys(&scene, picker.node),
        Some(&[RowKey(1)][..])
    );
    widgets.text_field_mut(query).unwrap().cancel();
    widgets
        .replace_select_options(
            &mut scene,
            picker.node,
            vec![entry(2, "海蓝"), entry(1, "Amber")],
        )
        .unwrap();
    assert_eq!(widgets.list_selected_keys(list), Some(vec![RowKey(1)]));
    assert_eq!(trigger(&mut scene, &mut widgets, apply.unwrap()), None);
}

#[test]
fn empty_results_cannot_activate_and_removing_the_anchor_retires_the_popup() {
    let (mut scene, mut widgets) = setup();
    let picker = mount(&mut scene, &mut widgets, ListSelectionMode::Single);
    let (popup, query, list, _) = parts(&widgets, picker);
    trigger(&mut scene, &mut widgets, picker.node);
    filter(&mut scene, &mut widgets, query, "not found");
    assert!(scene.widget_clip(list).is_none());
    assert_eq!(
        widgets.select_query_key(&mut scene, query, Key::Enter),
        Some(None)
    );
    assert_eq!(scene.modal_root(), Some(popup));
    assert_eq!(
        widgets.select_keys(&scene, picker.node),
        Some(&[RowKey(1)][..])
    );
    scene.remove(picker.node).unwrap();
    widgets.reflow_overlays(&mut scene, 1.).unwrap();
    assert_eq!(scene.modal_root(), None);
    assert!(!scene.contains_node(popup));
    assert!(!scene.contains_node(query));
    assert!(widgets.select_keys(&scene, picker.node).is_none());
}

#[test]
fn opening_reveals_a_selected_row_and_filtering_scrolls_new_results_to_top() {
    let (mut scene, mut widgets) = setup();
    let picker = mount(&mut scene, &mut widgets, ListSelectionMode::Single);
    let (_, query, list, _) = parts(&widgets, picker);
    let options = (0..40)
        .map(|i| entry(i + 10, &format!("option {i:02}")))
        .collect();
    widgets
        .replace_select_options(&mut scene, picker.node, options)
        .unwrap();
    widgets
        .set_select_keys(&mut scene, picker.node, vec![RowKey(33)])
        .unwrap();
    trigger(&mut scene, &mut widgets, picker.node);
    let bounds = scene.widget_bounds(list).unwrap();
    let clip = scene.widget_clip(list).unwrap();
    let Some(Widget::List(view)) = widgets.widget(&scene, list) else {
        panic!()
    };
    assert!(view.visible_rows(bounds, clip, 1.).range.contains(&23));
    filter(&mut scene, &mut widgets, query, "option 1");
    let Some(Widget::List(view)) = widgets.widget(&scene, list) else {
        panic!()
    };
    assert_eq!(view.visible_rows(bounds, clip, 1.).range.start, 0);
}

#[test]
fn fixed_select_skips_headings_and_disabled_options_without_a_query() {
    let (mut scene, mut widgets) = setup();
    let picker = widgets
        .mount_select_list(
            &mut scene,
            None,
            SelectListSpec {
                label: "Fixed".into(),
                rows: vec![
                    ListRow::section(RowKey(1), "Category"),
                    ListRow {
                        key: RowKey(2),
                        label: "Unavailable".into(),
                        kind: ListRowKind::Disabled,
                    },
                    ListRow::item(RowKey(3), "Ready"),
                ],
                mode: ListSelectionMode::Single,
                selected: vec![],
                searchable: false,
            },
        )
        .unwrap();
    scene
        .set_bounds(
            picker.node,
            RectPx {
                left: 20,
                top: 20,
                right: 180,
                bottom: 49,
            },
        )
        .unwrap();
    trigger(&mut scene, &mut widgets, picker.node);
    let (_, query, list, _) = parts(&widgets, picker);
    assert!(scene.widget_clip(query).is_none());
    assert_eq!(scene.focus(), Some(list));
    let Some(Widget::List(view)) = widgets.widget(&scene, list) else {
        panic!()
    };
    let (heading, disabled, item) = (
        view.source_at(0).unwrap(),
        view.source_at(1).unwrap(),
        view.source_at(2).unwrap(),
    );
    assert_eq!(view.next_item(false), Some(item));
    for row in [heading, disabled] {
        assert_eq!(
            widgets
                .select_list_message(
                    &mut scene,
                    Some(WidgetMessage::ListActivated { node: list, row })
                )
                .unwrap(),
            None
        );
    }
    assert_eq!(
        widgets
            .select_list_message(
                &mut scene,
                Some(WidgetMessage::ListActivated {
                    node: list,
                    row: item
                })
            )
            .unwrap(),
        Some(WidgetMessage::SelectChanged { node: picker.node })
    );
    assert_eq!(
        widgets.select_keys(&scene, picker.node),
        Some(&[RowKey(3)][..])
    );
}

#[test]
fn refreshed_multi_select_keeps_unavailable_values_removable_and_rejects_stale_chips() {
    let (mut scene, mut widgets) = setup();
    let picker = mount(&mut scene, &mut widgets, ListSelectionMode::Multiple);
    trigger(&mut scene, &mut widgets, picker.node);
    let select = widgets.selects.get(&picker.node).unwrap();
    let bar = select.bar.unwrap();
    let apply = select.apply.unwrap();
    let first = |widgets: &Widgets, scene: &Scene| match widgets.widget(scene, bar.chips) {
        Some(Widget::List(list)) => list.source_at(0).unwrap(),
        _ => panic!(),
    };
    let stale = first(&widgets, &scene);
    widgets
        .replace_select_rows(
            &mut scene,
            picker.node,
            vec![
                ListRow {
                    key: RowKey(1),
                    label: "Ember (offline)".into(),
                    kind: ListRowKind::Disabled,
                },
                ListRow::item(RowKey(2), "Sea"),
            ],
        )
        .unwrap();
    assert_eq!(
        widgets.select_keys(&scene, picker.node),
        Some(&[RowKey(1)][..])
    );
    assert_eq!(first(&widgets, &scene), stale);
    let event = |row| {
        Some(WidgetMessage::ListActivated {
            node: bar.chips,
            row,
        })
    };
    widgets
        .select_list_message(&mut scene, event(stale))
        .unwrap();
    widgets
        .set_select_keys(&mut scene, picker.node, vec![RowKey(2)])
        .unwrap();
    assert_ne!(first(&widgets, &scene), stale);
    widgets
        .select_list_message(&mut scene, event(stale))
        .unwrap();
    assert_eq!(trigger(&mut scene, &mut widgets, apply), None);
    assert_eq!(
        widgets.select_keys(&scene, picker.node),
        Some(&[RowKey(2)][..])
    );
}
