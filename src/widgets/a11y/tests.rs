use super::*;
use crate::{controls::ButtonStyle, scene::NodeSpec};

const VIEW: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 180,
    bottom: 80,
};

fn rect(top: i32, bottom: i32) -> RectPx {
    RectPx {
        top,
        bottom,
        ..VIEW
    }
}

fn add(
    scene: &mut Scene,
    parent: Option<NodeId>,
    bounds: RectPx,
    visible: bool,
    focusable: bool,
) -> NodeId {
    scene
        .insert(NodeSpec {
            parent,
            bounds,
            visible,
            focusable,
            hit_testable: focusable,
            fill: color(0, 0, 0),
        })
        .unwrap()
}

fn call(action: Action, node: AxId, data: Option<ActionData>) -> ActionRequest {
    ActionRequest {
        action,
        target_node: node,
        target_tree: TreeId::ROOT,
        data,
    }
}

#[cfg(feature = "text-widgets")]
#[test]
fn suggestion_ax_click_cannot_steal_focus_or_cancel_a_live_query_mark() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let query = add(&mut scene, None, rect(0, 26), true, true);
    let list = add(&mut scene, None, rect(26, 64), true, true);
    widgets
        .bind_managed(
            &scene,
            query,
            Widget::TextField(Box::new(TextField::search(128, "前".into()).unwrap())),
        )
        .unwrap();
    widgets
        .bind_managed(
            &scene,
            list,
            Widget::List(List::new(24, vec!["後".into()]).unwrap()),
        )
        .unwrap();
    widgets
        .bind_search_suggestions(&scene, query, list)
        .unwrap();
    widgets.focus_widget(&mut scene, Some(query)).unwrap();
    widgets.text_field_mut(query).unwrap().preedit("候選", None);
    let tree = widgets.ax_project(&mut scene, "Search", VIEW, 1.);
    let row = find(&tree, AxId(list.a11y_number())).unwrap().children()[0];
    assert!(!find(&tree, row).unwrap().supports_action(Action::Click));
    assert!(
        !find(&tree, AxId(list.a11y_number()))
            .unwrap()
            .supports_action(Action::Focus)
    );
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, row, None), 1.)
            .is_none()
    );
    use crate::input::{Input, InputState, Phase, PointerButton};
    let mut input = InputState::default();
    let pointer = |widgets: &mut Widgets, scene: &mut Scene, input: &mut InputState, event| {
        let route = input.apply_filtered(scene, event, |scene, node| {
            widgets.accepts_input_owner(scene, node)
        });
        widgets
            .dispatch(scene, event, route, input.pointer(), 1.)
            .unwrap()
    };
    pointer(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::WindowFocused { focused: true },
    );
    pointer(
        &mut widgets,
        &mut scene,
        &mut input,
        Input::PointerMoved {
            position: PointPx { x: 8, y: 30 },
        },
    );
    let click = |phase| Input::PointerButton {
        button: PointerButton::Primary,
        phase,
    };
    for phase in [Phase::Pressed, Phase::Released] {
        assert_eq!(
            pointer(&mut widgets, &mut scene, &mut input, click(phase)),
            None
        );
        assert_eq!(scene.focus(), Some(query));
        assert_eq!(scene.capture_owner(), None);
    }
    assert_eq!(scene.focus(), Some(query));
    assert_eq!(widgets.text_editor(query).unwrap().display().marked, "候選");
    assert!(widgets.text_field_mut(query).unwrap().cancel());
    let idle = widgets.ax_project(&mut scene, "Search", VIEW, 1.);
    assert!(find(&idle, row).unwrap().supports_action(Action::Click));
    assert!(
        find(&idle, AxId(list.a11y_number()))
            .unwrap()
            .supports_action(Action::Focus)
    );
    assert!(
        matches!(widgets.ax_action(&mut scene, call(Action::Click, row, None), 1.), Some(WidgetMessage::ListActivated { node, row: RowIndex(0) }) if node == list)
    );
    pointer(&mut widgets, &mut scene, &mut input, click(Phase::Pressed));
    assert!(
        matches!(pointer(&mut widgets, &mut scene, &mut input, click(Phase::Released)), Some(WidgetMessage::ListActivated { node, row: RowIndex(0) }) if node == list)
    );
}

#[cfg(feature = "text-widgets")]
#[test]
fn live_field_labels_update_independently_and_reject_foreign_rebinding() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let mut labeled = |label: &str, top| {
        let name = add(&mut scene, None, rect(top, top + 10), true, false);
        widgets
            .bind_managed(&scene, name, Widget::Label { text: label.into() })
            .unwrap();
        let field = add(&mut scene, None, rect(top + 10, top + 30), true, true);
        widgets
            .bind_managed(
                &scene,
                field,
                Widget::TextField(Box::new(
                    TextField::new(Default::default(), String::new()).unwrap(),
                )),
            )
            .unwrap();
        widgets.label_field(&mut scene, field, Some(name)).unwrap();
        (name, field)
    };
    let (first, a) = labeled("姓名", 0);
    let (_, b) = labeled("地址", 40);
    let read = |widgets: &mut Widgets, scene: &mut Scene, node: NodeId| {
        let projection = widgets.ax_project(scene, "Fields", VIEW, 1.);
        find(&projection, AxId(node.a11y_number()))
            .unwrap()
            .label()
            .unwrap()
            .to_owned()
    };
    assert_eq!(read(&mut widgets, &mut scene, a), "姓名");
    assert_eq!(read(&mut widgets, &mut scene, b), "地址");
    widgets.set_label(&mut scene, first, "全名".into()).unwrap();
    assert_eq!(read(&mut widgets, &mut scene, a), "全名");
    assert_eq!(read(&mut widgets, &mut scene, b), "地址");
    let mut other = Scene::new(VIEW).unwrap();
    let foreign = add(&mut other, None, VIEW, true, false);
    assert!(widgets.label_field(&mut scene, a, Some(foreign)).is_err());
    assert!(widgets.label_field(&mut scene, a, Some(b)).is_err());
    assert_eq!(read(&mut widgets, &mut scene, a), "全名");
    scene.remove(first).unwrap();
    assert_eq!(read(&mut widgets, &mut scene, a), "Text field");
}

#[test]
fn refreshed_list_rejects_a_retired_ax_row_and_activates_the_new_item_on_first_click() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let node = add(&mut scene, None, VIEW, true, true);
    let id = AxId(node.a11y_number());
    let rows = |keys: &[u64]| {
        keys.iter()
            .map(|&key| ListRow::item(RowKey(key), format!("筆記 {key}")))
            .collect()
    };
    widgets
        .bind(
            &scene,
            node,
            Widget::List(
                List::from_rows(16, rows(&[1, 2]))
                    .unwrap()
                    .with_ax_click_activation(),
            ),
        )
        .unwrap();
    let before = widgets.ax_project(&mut scene, "Notes", VIEW, 1.);
    let children = find(&before, id).unwrap().children();
    widgets
        .replace_list_rows(&mut scene, node, rows(&[3, 2]))
        .unwrap();
    let after = widgets.ax_project(&mut scene, "Notes", VIEW, 1.);
    let new = find(&after, id).unwrap().children();
    assert_ne!(new[0], children[0]);
    assert_eq!(new[1], children[1]);
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, children[0], None), 1.)
            .is_none()
    );
    assert!(widgets.list_selection(node).unwrap().is_empty());
    let Some(WidgetMessage::ListActivated { node: actual, row }) =
        widgets.ax_action(&mut scene, call(Action::Click, new[0], None), 1.)
    else {
        panic!("first click must activate")
    };
    assert_eq!(actual, node);
    assert_eq!(widgets.list_row_key(node, row), Some(RowKey(3)));
    assert_eq!(widgets.list_selected_keys(node).unwrap(), [RowKey(3)]);
}

#[test]
fn virtual_children_do_not_shift_the_parent_of_later_scene_siblings() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let root = add(&mut scene, None, VIEW, true, false);
    let modal = add(&mut scene, Some(root), VIEW, true, false);
    let list = add(&mut scene, Some(modal), rect(0, 32), true, true);
    let name = add(&mut scene, Some(modal), rect(32, 64), true, false);
    let outside = add(&mut scene, Some(root), VIEW, true, true);
    widgets
        .bind(
            &scene,
            list,
            Widget::List(List::new(16, vec!["First".into(), "Second".into()]).unwrap()),
        )
        .unwrap();
    widgets
        .bind(
            &scene,
            name,
            Widget::Label {
                text: "Name".into(),
            },
        )
        .unwrap();

    let ax = |node: NodeId| AxId(node.a11y_number());
    let update = widgets.ax_project(&mut scene, "Parent mapping", VIEW, 1.);
    assert_eq!(find(&update, ROOT).unwrap().children(), &[ax(root)]);
    assert_eq!(
        find(&update, ax(root)).unwrap().children(),
        &[ax(modal), ax(outside)]
    );
    assert_eq!(
        find(&update, ax(modal)).unwrap().children(),
        &[ax(list), ax(name)]
    );
    let children = find(&update, ax(list)).unwrap().children();
    assert_eq!(children.len(), 2);
    assert!(children.iter().all(|&id| find(&update, id).is_some()));
    assert_eq!(find(&update, ax(name)).unwrap().value(), Some("Name"));

    scene.set_focus(Some(outside)).unwrap();
    scene.set_modal(Some(modal)).unwrap();
    let scoped = widgets.ax_project(&mut scene, "Parent mapping", VIEW, 1.);
    assert_eq!(scoped.focus, ax(list));
    assert_eq!(find(&scoped, ROOT).unwrap().children(), &[ax(modal)]);
    assert_eq!(
        find(&scoped, ax(modal)).unwrap().children(),
        &[ax(list), ax(name)]
    );
    assert!(find(&scoped, ax(root)).is_none());
    assert!(find(&scoped, ax(outside)).is_none());
}

#[cfg(all(target_os = "linux", feature = "linux-native-shell-experiment"))]
#[test]
fn linux_text_runs_and_replace_share_the_committed_editor() {
    use crate::text::{Edit, Selection, TextMode, TextOptions};
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let field = add(&mut scene, None, rect(0, 35), true, true);
    let password = add(&mut scene, None, rect(38, 72), true, true);
    let original = "A👩‍💻\n前e\u{301}\n";
    widgets
        .bind(
            &scene,
            field,
            Widget::TextField(Box::new(
                TextField::new(
                    TextOptions {
                        mode: TextMode::MultiLine,
                        max_document_bytes: 32,
                        ..TextOptions::default()
                    },
                    original.into(),
                )
                .unwrap(),
            )),
        )
        .unwrap();
    widgets
        .bind(
            &scene,
            password,
            Widget::TextField(Box::new(TextField::password(32, "private".into()).unwrap())),
        )
        .unwrap();
    widgets
        .edit_text(
            &mut scene,
            field,
            Edit::Select(Selection {
                anchor: original.len() - 1,
                caret: 1,
            }),
        )
        .unwrap();
    let id = AxId(field.a11y_number());
    let private = AxId(password.a11y_number());
    let tree = widgets.ax_project(&mut scene, "forms", VIEW, 1.);
    let parent = find(&tree, id).unwrap();
    assert!(parent.supports_action(Action::SetValue));
    let runs = parent.children();
    let selection = parent.text_selection().unwrap();
    assert_eq!(
        (selection.anchor.node, selection.anchor.character_index),
        (runs[1], 2)
    );
    assert_eq!(
        (selection.focus.node, selection.focus.character_index),
        (runs[0], 1)
    );
    assert_eq!(
        find(&tree, runs[0]).unwrap().character_lengths(),
        [1, 11, 1]
    );
    assert_eq!(find(&tree, runs[1]).unwrap().character_lengths(), [3, 3, 1]);
    assert_eq!(find(&tree, runs[2]).unwrap().value(), Some(""));
    let secret = find(&tree, private).unwrap();
    assert!(secret.children().is_empty() && secret.value().is_none());
    assert!(!secret.supports_action(Action::SetValue));

    let set = |id, value: &str| call(Action::SetValue, id, Some(ActionData::Value(value.into())));
    assert!(
        widgets
            .ax_action(&mut scene, set(private, "leak"), 1.)
            .is_none()
    );
    assert!(
        widgets
            .ax_action(&mut scene, set(id, &"a".repeat(33)), 1.)
            .is_none()
    );
    assert_eq!(widgets.text_editor(field).unwrap().text(), original);
    widgets
        .text_field_mut(field)
        .unwrap()
        .preedit("draft", None);
    let composing = widgets.ax_project(&mut scene, "forms", VIEW, 1.);
    let active = find(&composing, id).unwrap();
    assert!(active.is_read_only());
    assert_eq!(active.value(), Some(original));
    assert!(widgets.ax_action(&mut scene, set(id, "no"), 1.).is_none());
    widgets.text_field_mut(field).unwrap().cancel();
    assert!(
        matches!(widgets.ax_action(&mut scene, set(id, "새 값😀"), 1.), Some(WidgetMessage::TextChanged { node, .. }) if node == field)
    );
    assert_eq!(widgets.text_editor(field).unwrap().text(), "새 값😀");
    assert!(widgets.edit_text(&mut scene, field, Edit::Undo).unwrap());
    assert_eq!(widgets.text_editor(field).unwrap().text(), original);
    scene.set_visible(field, false).unwrap();
    assert!(
        widgets
            .ax_action(&mut scene, set(id, "hidden"), 1.)
            .is_none()
    );
    assert_eq!(widgets.text_editor(password).unwrap().text(), "private");
}

fn find(update: &TreeUpdate, id: AxId) -> Option<&Node> {
    update
        .nodes
        .iter()
        .find(|(key, _)| *key == id)
        .map(|(_, node)| node)
}

fn control_widget(id: u32, label: &str, kind: ControlKind, enabled: bool) -> Widget {
    Widget::Control {
        id: ControlId(id),
        spec: ControlSpec { kind, enabled },
        label: label.into(),
        skin: None,
    }
}

#[test]
fn icon_only_button_keeps_its_accessibility_name_and_click_action() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let node = add(&mut scene, None, VIEW, true, true);
    widgets
        .bind(
            &scene,
            node,
            control_widget(42, "", ControlKind::Button(ButtonStyle::Secondary), true),
        )
        .unwrap();
    widgets
        .set_accessible_name(&mut scene, node, "Search".into())
        .unwrap();
    widgets
        .set_icon(
            &mut scene,
            node,
            Some(IconStyle {
                icon: Icon::named("search").unwrap(),
                side: 16,
                tint: None,
            }),
        )
        .unwrap();
    let ax_id = AxId(node.a11y_number());
    let tree = widgets.ax_project(&mut scene, "Icons", VIEW, 1.);
    let button = find(&tree, ax_id).unwrap();
    assert_eq!(button.role(), Role::Button);
    assert_eq!(button.label(), Some("Search"));
    assert!(
        matches!(widgets.ax_action(&mut scene, call(Action::Click, ax_id, None), 1.), Some(WidgetMessage::Control(event)) if event.control == ControlId(42) && event.change == ControlChange::Activated)
    );
}

#[test]
fn outline_native_actions_hide_collapsed_descendants_and_restore_selection() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let node = add(&mut scene, None, VIEW, true, true);
    let root = RowKey(10);
    let child = RowKey(11);
    let items = vec![
        OutlineItem {
            key: root,
            parent: None,
            label: "Root".into(),
            expanded: true,
        },
        OutlineItem {
            key: child,
            parent: Some(root),
            label: "Leaf".into(),
            expanded: false,
        },
    ];
    widgets
        .bind(
            &scene,
            node,
            Widget::Outline(Box::new(
                OutlineView::new(OutlineModel::new(items).unwrap(), 20).unwrap(),
            )),
        )
        .unwrap();
    let id = AxId(node.a11y_number());
    let projected = widgets.ax_project(&mut scene, "Outline", VIEW, 1.25);
    let tree = find(&projected, id).unwrap();
    assert_eq!(tree.role(), Role::Tree);
    let (first, second) = (tree.children()[0], tree.children()[1]);
    assert_eq!(find(&projected, second).unwrap().level(), Some(2));
    assert_eq!(
        widgets.ax_action(&mut scene, call(Action::Click, second, None), 1.25),
        Some(WidgetMessage::OutlineChanged {
            node,
            change: OutlineChange::Selected(child)
        })
    );
    assert_eq!(
        widgets.ax_action(&mut scene, call(Action::Collapse, first, None), 1.25),
        Some(WidgetMessage::OutlineChanged {
            node,
            change: OutlineChange::Expanded {
                key: root,
                expanded: false,
                selection: Some(root)
            }
        })
    );
    let projected = widgets.ax_project(&mut scene, "Outline", VIEW, 1.25);
    assert_eq!(find(&projected, id).unwrap().children(), &[first]);
    assert_eq!(
        find(&projected, id).unwrap().active_descendant(),
        Some(first)
    );
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, second, None), 1.25)
            .is_none()
    );
}

#[test]
fn accessibility_preserves_other_rows_when_toggling_a_multiple_list_option() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let list = add(&mut scene, None, VIEW, true, true);
    widgets
        .bind(
            &scene,
            list,
            Widget::List(
                List::new(25, vec!["One".into(), "Two".into()])
                    .unwrap()
                    .with_selection_mode(ListSelectionMode::Multiple),
            ),
        )
        .unwrap();
    let id = AxId(list.a11y_number());
    let tree = widgets.ax_project(&mut scene, "Rows", VIEW, 1.);
    let node = find(&tree, id).unwrap();
    assert!(node.is_multiselectable());
    let first = node.children()[0];
    let second = node.children()[1];
    for (id, row, selected) in [(first, 0, true), (second, 1, true), (first, 0, false)] {
        assert_eq!(
            widgets.ax_action(&mut scene, call(Action::Click, id, None), 1.),
            Some(WidgetMessage::ListSelectionChanged {
                node: list,
                row: RowIndex(row),
                selected
            })
        );
    }
    let tree = widgets.ax_project(&mut scene, "Rows", VIEW, 1.);
    assert_eq!(find(&tree, first).unwrap().is_selected(), Some(false));
    assert_eq!(find(&tree, second).unwrap().is_selected(), Some(true));
    assert_eq!(find(&tree, id).unwrap().active_descendant(), Some(first));
}

#[test]
fn table_accessibility_sorts_visible_cells_and_keeps_selected_row_ids() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let id = add(&mut scene, None, VIEW, true, true);
    let sibling = add(&mut scene, None, rect(12, 38), true, false);
    let columns = vec![TableColumn {
        key: ColumnKey(5),
        label: "Name".into(),
        width: 80,
        min_width: 40,
        max_width: 180,
    }];
    let rows = [(72, "Sun"), (21, "Cloud"), (99, "Mist")]
        .into_iter()
        .map(|(key, text)| TableRow {
            key: RowKey(key),
            cells: vec![text.into()],
        })
        .collect();
    let model = TableModel::new(columns, rows).unwrap();
    widgets
        .bind(
            &scene,
            id,
            Widget::Table(Box::new(TableView::new(model, 16).unwrap())),
        )
        .unwrap();
    widgets
        .bind(
            &scene,
            sibling,
            Widget::Label {
                text: "After table".into(),
            },
        )
        .unwrap();
    let sibling = AxId(sibling.a11y_number());
    let id = AxId(id.a11y_number());
    let tree = widgets.ax_project(&mut scene, "Table", VIEW, 1.25);
    assert_eq!(find(&tree, ROOT).unwrap().children(), &[id, sibling]);
    assert_eq!(find(&tree, sibling).unwrap().value(), Some("After table"));
    let table = find(&tree, id).unwrap();
    assert_eq!(table.role(), Role::Table);
    assert_eq!(table.children().len(), 4);
    let header = find(&tree, table.children()[0]).unwrap().children()[0];
    let row = table.children()[1];
    let cell = find(&tree, row).unwrap().children()[0];
    assert_eq!(find(&tree, cell).unwrap().value(), Some("Sun"));
    assert!(matches!(
        widgets.ax_action(&mut scene, call(Action::Click, row, None), 1.25),
        Some(WidgetMessage::TableSelected {
            row: RowKey(72),
            ..
        })
    ));
    let input = crate::input::Input::Key {
        key: crate::input::Key::Enter,
        phase: crate::input::Phase::Pressed,
    };
    let node = NodeId::from_a11y_number(id.0);
    widgets
        .dispatch(
            &mut scene,
            input,
            crate::input::Routing {
                target: Some(node),
                focus: Some(node),
                focus_changed: false,
                released_capture: None,
            },
            None,
            1.25,
        )
        .unwrap();
    let tree = widgets.ax_project(&mut scene, "Table", VIEW, 1.25);
    assert_eq!(find(&tree, id).unwrap().active_descendant(), Some(header));
    scene.take_damage();
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, row, None), 1.25)
            .is_none()
    );
    assert!(scene.has_damage());
    let tree = widgets.ax_project(&mut scene, "Table", VIEW, 1.25);
    assert_eq!(find(&tree, id).unwrap().active_descendant(), Some(row));
    assert!(matches!(
        widgets.ax_action(&mut scene, call(Action::Click, header, None), 1.25),
        Some(WidgetMessage::TableSorted {
            sort: TableSort {
                direction: SortDirection::Ascending,
                ..
            },
            ..
        })
    ));
    let tree = widgets.ax_project(&mut scene, "Table", VIEW, 1.25);
    assert_eq!(find(&tree, ROOT).unwrap().children(), &[id, sibling]);
    assert_eq!(find(&tree, id).unwrap().children()[3], row);
    assert_eq!(find(&tree, row).unwrap().is_selected(), Some(true));
    assert_eq!(find(&tree, cell).unwrap().value(), Some("Sun"));
    scene.set_viewport(rect(0, 40)).unwrap();
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, row, None), 1.25)
            .is_none()
    );
}

#[test]
fn a_bound_table_refresh_preserves_surviving_ax_cells_and_rejects_retired_rows() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let node = add(&mut scene, None, VIEW, true, true);
    let ax = AxId(node.a11y_number());
    let col = ColumnKey(1);
    let mut model = TableModel::new(
        vec![TableColumn {
            key: col,
            label: "版本".into(),
            width: 80,
            min_width: 40,
            max_width: 180,
        }],
        vec![],
    )
    .unwrap();
    model
        .set_column_ordering(col, TableOrdering::Natural)
        .unwrap();
    widgets
        .bind_managed(
            &scene,
            node,
            Widget::Table(Box::new(TableView::new(model, 16).unwrap())),
        )
        .unwrap();
    let row = |key, value: &str| TableRow {
        key: RowKey(key),
        cells: vec![value.into()],
    };
    widgets
        .replace_table_rows(&mut scene, node, vec![row(1, "10"), row(2, "2")])
        .unwrap();
    let original = widgets.ax_project(&mut scene, "Versions", VIEW, 1.25);
    let children = find(&original, ax).unwrap().children();
    let (removed, kept) = (children[1], children[2]);
    let cell = find(&original, kept).unwrap().children()[0];
    let header = find(&original, children[0]).unwrap().children()[0];
    widgets
        .set_table_selection(&mut scene, node, Some(RowKey(2)))
        .unwrap();
    assert!(matches!(
        widgets.ax_action(&mut scene, call(Action::Click, header, None), 1.25),
        Some(WidgetMessage::TableSorted { .. })
    ));
    assert_eq!(
        widgets.table_model(node).unwrap().display_index(RowKey(2)),
        Some(0)
    );
    scene.take_damage();
    assert!(
        widgets
            .replace_table_rows(&mut scene, node, vec![row(2, "3"), row(2, "4")])
            .is_err()
    );
    assert!(
        widgets
            .set_table_cell(&mut scene, node, RowKey(2), ColumnKey(99), "3")
            .is_err()
    );
    assert_eq!(scene.take_damage(), None);
    widgets
        .replace_table_rows(&mut scene, node, vec![row(3, "100"), row(2, "3")])
        .unwrap();
    let updated = widgets.ax_project(&mut scene, "Versions", VIEW, 1.25);
    let children = find(&updated, ax).unwrap().children();
    assert_eq!(children[1], kept);
    assert_ne!(children[2], removed);
    assert_eq!(find(&updated, kept).unwrap().is_selected(), Some(true));
    assert_eq!(find(&updated, cell).unwrap().value(), Some("3"));
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, removed, None), 1.25)
            .is_none()
    );
    assert!(widgets.table_model(node).unwrap().is_selected(RowKey(2)));
}

#[test]
fn tab_selection_and_disclosure_use_native_roles_and_typed_actions() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let bar = add(&mut scene, None, rect(0, 50), true, false);
    let first = add(&mut scene, Some(bar), rect(1, 23), true, true);
    let second = add(&mut scene, Some(bar), rect(25, 48), true, true);
    let disclosure = add(&mut scene, None, rect(51, 79), true, true);
    let group = crate::controls::RadioGroup(1);
    widgets
        .bind(
            &scene,
            bar,
            Widget::Group {
                label: "Pages".into(),
                kind: GroupKind::TabStrip,
            },
        )
        .unwrap();
    widgets
        .bind(
            &scene,
            first,
            control_widget(
                1,
                "Overview",
                ControlKind::Tab {
                    group,
                    selected: true,
                },
                true,
            ),
        )
        .unwrap();
    widgets
        .bind(
            &scene,
            second,
            control_widget(
                2,
                "Settings",
                ControlKind::Tab {
                    group,
                    selected: false,
                },
                true,
            ),
        )
        .unwrap();
    widgets
        .bind(
            &scene,
            disclosure,
            control_widget(
                3,
                "Advanced",
                ControlKind::Disclosure { expanded: false },
                true,
            ),
        )
        .unwrap();
    let (bar, first, second, disclosure) = (
        AxId(bar.a11y_number()),
        AxId(first.a11y_number()),
        AxId(second.a11y_number()),
        AxId(disclosure.a11y_number()),
    );
    assert!(matches!(
        widgets.ax_action(&mut scene, call(Action::Click, second, None), 1.),
        Some(WidgetMessage::Control(WidgetEvent {
            change: ControlChange::Selected { .. },
            ..
        }))
    ));
    assert!(matches!(
        widgets.ax_action(&mut scene, call(Action::Click, disclosure, None), 1.),
        Some(WidgetMessage::Control(WidgetEvent {
            change: ControlChange::Expanded(true),
            ..
        }))
    ));
    let tree = widgets.ax_project(&mut scene, "Navigation", VIEW, 1.);
    assert_eq!(find(&tree, bar).unwrap().role(), Role::TabList);
    assert_eq!(find(&tree, first).unwrap().is_selected(), Some(false));
    let selected = find(&tree, second).unwrap();
    assert_eq!(selected.role(), Role::Tab);
    assert_eq!(selected.is_selected(), Some(true));
    let expanded = find(&tree, disclosure).unwrap();
    assert_eq!(expanded.role(), Role::DisclosureTriangle);
    assert_eq!(expanded.is_expanded(), Some(true));
}

#[cfg(feature = "text-widgets")]
#[test]
fn password_accessibility_exposes_a_role_and_name_but_not_the_value() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let field = add(&mut scene, None, rect(2, 26), true, true);
    widgets
        .bind(
            &scene,
            field,
            Widget::TextField(Box::new(TextField::password(20, "secret".into()).unwrap())),
        )
        .unwrap();
    let id = AxId(field.a11y_number());
    let tree = widgets.ax_project(&mut scene, "Editor", VIEW, 1.);
    let password = find(&tree, id).unwrap();
    assert_eq!(password.role(), Role::PasswordInput);
    assert_eq!(password.label(), Some("Password"));
    assert_eq!(password.value(), None);
    assert!(!password.supports_action(Action::SetValue));
}

#[test]
fn stepper_switch_and_progress_publish_the_same_retained_state() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let stepper = add(&mut scene, None, rect(2, 25), true, true);
    let switch = add(&mut scene, None, rect(26, 50), true, true);
    let progress = add(&mut scene, None, rect(51, 79), true, false);
    widgets
        .bind(
            &scene,
            stepper,
            control_widget(
                1,
                "Amount",
                ControlKind::Stepper(SteppedValue {
                    min: 0,
                    max: 20,
                    value: 5,
                    step: 5,
                }),
                true,
            ),
        )
        .unwrap();
    widgets
        .bind(
            &scene,
            switch,
            control_widget(2, "Details", ControlKind::Toggle { checked: false }, true),
        )
        .unwrap();
    widgets
        .bind(
            &scene,
            progress,
            Widget::Progress {
                label: "Status".into(),
                value: Progress {
                    completed: 1,
                    total: 8,
                },
            },
        )
        .unwrap();
    let stepper_id = AxId(stepper.a11y_number());
    let switch_id = AxId(switch.a11y_number());
    let progress_id = AxId(progress.a11y_number());
    assert!(matches!(
        widgets.ax_action(&mut scene, call(Action::Increment, stepper_id, None), 1.),
        Some(WidgetMessage::Control(WidgetEvent {
            change: ControlChange::Value(10),
            ..
        }))
    ));
    assert!(matches!(
        widgets.ax_action(&mut scene, call(Action::Click, switch_id, None), 1.),
        Some(WidgetMessage::Control(WidgetEvent {
            change: ControlChange::Checked(true),
            ..
        }))
    ));
    let tree = widgets.ax_project(&mut scene, "Indicators", VIEW, 1.);
    let stepper = find(&tree, stepper_id).unwrap();
    assert_eq!(stepper.role(), Role::SpinButton);
    assert_eq!(stepper.numeric_value(), Some(10.));
    let switch = find(&tree, switch_id).unwrap();
    assert_eq!(switch.role(), Role::Switch);
    assert_eq!(switch.toggled(), Some(Toggled::True));
    let progress = find(&tree, progress_id).unwrap();
    assert_eq!(progress.role(), Role::ProgressIndicator);
    assert_eq!(progress.numeric_value(), Some(1.));
    assert_eq!(progress.max_numeric_value(), Some(8.));
    assert!(!progress.supports_action(Action::Click));
}

#[test]
fn tree_names_focus_states_and_actions_come_from_one_model() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let node = add(&mut scene, None, rect(2, 25), true, true);
    let disabled = add(&mut scene, None, rect(26, 45), true, true);
    let node_id = AxId(node.a11y_number());
    let disabled_id = AxId(disabled.a11y_number());
    widgets
        .bind(
            &scene,
            node,
            control_widget(
                1,
                "Visible text",
                ControlKind::Check { checked: false },
                true,
            ),
        )
        .unwrap();
    widgets
        .bind(
            &scene,
            disabled,
            control_widget(
                2,
                "Disabled",
                ControlKind::Button(crate::controls::ButtonStyle::Destructive),
                false,
            ),
        )
        .unwrap();
    widgets
        .set_accessible_name(&mut scene, node, "显示网格".into())
        .unwrap();
    widgets.ax_action(&mut scene, call(Action::Focus, node_id, None), 1.);
    let update = widgets.ax_project(&mut scene, "pixelui", VIEW, 1.);
    let checkbox = find(&update, node_id).unwrap();
    assert_eq!(checkbox.role(), Role::CheckBox);
    assert_eq!(checkbox.label(), Some("显示网格"));
    assert_eq!(checkbox.toggled(), Some(Toggled::False));
    assert_eq!(update.focus, node_id);
    assert!(checkbox.supports_action(Action::Click));
    assert!(
        !find(&update, disabled_id)
            .unwrap()
            .supports_action(Action::Click)
    );
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, disabled_id, None), 1.)
            .is_none()
    );
    assert!(matches!(
        widgets.ax_action(&mut scene, call(Action::Click, node_id, None), 1.),
        Some(WidgetMessage::Control(WidgetEvent {
            change: ControlChange::Checked(true),
            ..
        }))
    ));
    assert_eq!(
        find(
            &widgets.ax_project(&mut scene, "pixelui", VIEW, 1.),
            node_id
        )
        .unwrap()
        .toggled(),
        Some(Toggled::True)
    );
}

#[test]
fn modal_clipping_and_removed_targets_are_not_exposed_or_actionable() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let invoker = add(&mut scene, None, rect(0, 30), true, true);
    let menu = add(&mut scene, None, rect(40, 70), false, false);
    let item = add(&mut scene, Some(menu), rect(40, 85), true, true);
    let invoker_id = AxId(invoker.a11y_number());
    let item_id = AxId(item.a11y_number());
    widgets
        .bind(
            &scene,
            invoker,
            control_widget(
                1,
                "Open",
                ControlKind::Button(crate::controls::ButtonStyle::Secondary),
                true,
            ),
        )
        .unwrap();
    widgets
        .bind(&scene, menu, Widget::Overlay(OverlayKind::Menu))
        .unwrap();
    widgets
        .bind(
            &scene,
            item,
            control_widget(
                2,
                "Action",
                ControlKind::Button(crate::controls::ButtonStyle::Primary),
                true,
            ),
        )
        .unwrap();
    scene.set_focus(Some(invoker)).unwrap();
    widgets.open_overlay(&mut scene, menu).unwrap();
    let tree = widgets.ax_project(&mut scene, "pixelui", VIEW, 1.);
    assert!(find(&tree, invoker_id).is_none());
    let item_node = find(&tree, item_id).unwrap();
    assert_eq!(tree.focus, item_id);
    assert_eq!(item_node.role(), Role::MenuItem);
    assert_eq!(item_node.bounds(), Some(bounds(rect(40, 70))));
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, invoker_id, None), 1.)
            .is_none()
    );
    scene.remove(item).unwrap();
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, item_id, None), 1.)
            .is_none()
    );
    widgets.close_overlay(&mut scene, menu).unwrap();
    assert_eq!(
        widgets.ax_project(&mut scene, "pixelui", VIEW, 1.).focus,
        invoker_id
    );
}

#[test]
fn list_children_scroll_and_slider_set_value_respects_lattice() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let list = add(&mut scene, None, rect(0, 20), true, true);
    let slider = add(&mut scene, None, rect(35, 75), true, true);
    let list_id = AxId(list.a11y_number());
    let slider_id = AxId(slider.a11y_number());
    widgets
        .bind(
            &scene,
            list,
            Widget::List(List::new(10, vec!["前".into(), "中".into(), "後".into()]).unwrap()),
        )
        .unwrap();
    widgets
        .bind(
            &scene,
            slider,
            control_widget(
                4,
                "Zoom",
                ControlKind::Slider(SteppedValue {
                    min: 0,
                    max: 8,
                    step: 2,
                    value: 0,
                }),
                true,
            ),
        )
        .unwrap();
    let update = widgets.ax_project(&mut scene, "pixelui", VIEW, 1.);
    let first = find(&update, list_id).unwrap().children()[0];
    assert!(matches!(
        widgets.ax_action(&mut scene, call(Action::Click, first, None), 1.),
        Some(WidgetMessage::ListSelected {
            row: RowIndex(0),
            ..
        })
    ));
    widgets.ax_action(&mut scene, call(Action::ScrollDown, list_id, None), 1.);
    let scrolled = widgets.ax_project(&mut scene, "pixelui", VIEW, 1.);
    assert!(find(&scrolled, first).is_none());
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, first, None), 1.)
            .is_none()
    );
    assert!(
        widgets
            .ax_action(
                &mut scene,
                call(
                    Action::SetValue,
                    slider_id,
                    Some(ActionData::NumericValue(3.))
                ),
                1.
            )
            .is_none()
    );
    assert!(matches!(
        widgets.ax_action(
            &mut scene,
            call(
                Action::SetValue,
                slider_id,
                Some(ActionData::NumericValue(4.))
            ),
            1.
        ),
        Some(WidgetMessage::Control(WidgetEvent {
            change: ControlChange::Value(4),
            ..
        }))
    ));
}

#[test]
fn changing_an_ancestor_clip_resolves_list_rows_with_stable_ids() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let parent = add(&mut scene, None, rect(7, 18), true, false);
    let list = add(&mut scene, Some(parent), rect(0, 30), true, true);
    let list_id = AxId(list.a11y_number());
    widgets
        .bind(
            &scene,
            list,
            Widget::List(List::new(10, vec!["One".into(), "Two".into(), "Three".into()]).unwrap()),
        )
        .unwrap();
    let first = widgets.ax_project(&mut scene, "pixelui", VIEW, 1.5);
    let [old, stay] = find(&first, list_id)
        .unwrap()
        .children()
        .try_into()
        .unwrap();
    assert_eq!(
        find(&first, old).unwrap().bounds(),
        Some(bounds(rect(7, 15)))
    );
    assert_eq!(
        find(&first, stay).unwrap().bounds(),
        Some(bounds(rect(15, 18)))
    );
    scene.set_bounds(parent, rect(15, 26)).unwrap();
    let moved = widgets.ax_project(&mut scene, "pixelui", VIEW, 1.5);
    assert_eq!(find(&moved, list_id).unwrap().children(), &[stay]);
    assert_eq!(
        find(&moved, stay).unwrap().bounds(),
        Some(bounds(rect(15, 26)))
    );
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, old, None), 1.5)
            .is_none()
    );
}

#[test]
fn virtual_grid_reflows_stable_cells_and_rejects_offscreen_actions() {
    use crate::layout::LogicalSize;
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let grid = add(&mut scene, None, VIEW, true, true);
    let root = AxId(grid.a11y_number());
    let items = (0..10_000)
        .map(|n| GridItem {
            key: RowKey(n + 100),
            label: format!("Tile {n}"),
            swatch: None,
        })
        .collect();
    let model = VirtualGrid::new(
        LogicalSize {
            width: 40,
            height: 20,
        },
        4,
        items,
    )
    .unwrap();
    widgets
        .bind(&scene, grid, Widget::VirtualGrid(Box::new(model)))
        .unwrap();
    let update = widgets.ax_project(&mut scene, "grid", VIEW, 1.);
    let state = find(&update, root).unwrap();
    assert_eq!(state.column_count(), Some(4));
    assert_eq!(state.row_count(), Some(2500));
    assert_eq!(state.scroll_x(), None);
    assert_eq!(state.scroll_y(), Some(0.));
    assert_eq!(state.scroll_y_max(), Some(59_916.));
    assert!(!state.supports_action(Action::ScrollUp));
    assert!(state.supports_action(Action::ScrollDown));
    assert_eq!(state.children().len(), 16);
    let fourth = state.children()[3];
    assert!(matches!(
        widgets.ax_action(&mut scene, call(Action::Click, fourth, None), 1.),
        Some(WidgetMessage::GridSelected {
            key: RowKey(103),
            ..
        })
    ));
    let resized = widgets.ax_project(&mut scene, "grid", VIEW, 1.25);
    assert_eq!(find(&resized, root).unwrap().column_count(), Some(3));
    assert_eq!(find(&resized, root).unwrap().row_count(), Some(3334));
    let cell = find(&resized, fourth).unwrap();
    assert_eq!(cell.row_index(), Some(1));
    assert_eq!(cell.column_index(), Some(0));
    assert_eq!(cell.is_selected(), Some(true));
    widgets.ax_action(
        &mut scene,
        call(
            Action::ScrollDown,
            root,
            Some(ActionData::ScrollUnit(ScrollUnit::Page)),
        ),
        1.25,
    );
    let after = widgets.ax_project(&mut scene, "grid", VIEW, 1.25);
    let state = find(&after, root).unwrap();
    assert_eq!(state.scroll_y(), Some(80.));
    assert_eq!(state.scroll_y_max(), Some(99_935.));
    assert!(state.supports_action(Action::ScrollUp));
    assert!(find(&after, fourth).is_none());
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, fourth, None), 1.25)
            .is_none()
    );
}

#[test]
fn refreshing_grid_tiles_keeps_selected_key_and_rejects_a_removed_ax_target() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let node = add(&mut scene, None, VIEW, true, true);
    let grid = VirtualGrid::new(
        crate::layout::LogicalSize {
            width: 40,
            height: 24,
        },
        2,
        vec![],
    )
    .unwrap();
    widgets
        .bind_managed(&scene, node, Widget::VirtualGrid(Box::new(grid)))
        .unwrap();
    let items = |keys: &[u64]| {
        keys.iter()
            .map(|&key| GridItem {
                key: RowKey(key),
                label: format!("格 {key}"),
                swatch: None,
            })
            .collect()
    };
    widgets
        .replace_grid_items(&mut scene, node, items(&[1, 2]))
        .unwrap();
    widgets
        .set_grid_selection(&mut scene, node, Some(RowKey(2)))
        .unwrap();
    let id = AxId(node.a11y_number());
    let before = widgets.ax_project(&mut scene, "Grid", VIEW, 1.25);
    let old = find(&before, id).unwrap().children();
    scene.take_damage();
    assert!(
        widgets
            .replace_grid_items(&mut scene, node, items(&[1, 1]))
            .is_err()
    );
    assert!(
        widgets
            .set_grid_selection(&mut scene, node, Some(RowKey(3)))
            .is_err()
    );
    assert_eq!(scene.take_damage(), None);
    widgets
        .replace_grid_items(&mut scene, node, items(&[2, 3]))
        .unwrap();
    let after = widgets.ax_project(&mut scene, "Grid", VIEW, 1.25);
    let children = find(&after, id).unwrap().children();
    assert_eq!(children[0], old[1]);
    assert_ne!(children[1], old[0]);
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, old[0], None), 1.25)
            .is_none()
    );
    assert_eq!(widgets.grid_selection(node), Some(RowKey(2)));
    assert!(matches!(
        widgets.ax_action(&mut scene, call(Action::Click, children[1], None), 1.25),
        Some(WidgetMessage::GridSelected { key: RowKey(3), .. })
    ));
}

#[test]
fn refreshing_outline_preserves_live_branch_state_and_reveals_reparented_selection() {
    let mut scene = Scene::new(VIEW).unwrap();
    let mut widgets = Widgets::new(Theme::default()).unwrap();
    let node = add(&mut scene, None, VIEW, true, true);
    let branch = |key, parent: Option<u64>, expanded| OutlineItem {
        key: RowKey(key),
        parent: parent.map(RowKey),
        label: format!("節 {key}"),
        expanded,
    };
    let rows = || {
        vec![
            branch(1, None, true),
            branch(2, Some(1), false),
            branch(3, None, false),
            branch(4, Some(3), false),
        ]
    };
    widgets
        .bind_managed(
            &scene,
            node,
            Widget::Outline(Box::new(
                OutlineView::new(OutlineModel::new(rows()).unwrap(), 14).unwrap(),
            )),
        )
        .unwrap();
    widgets
        .edit_outline(&mut scene, node, OutlineAction::Select(RowKey(2)))
        .unwrap();
    let id = AxId(node.a11y_number());
    let before = widgets.ax_project(&mut scene, "Outline", VIEW, 1.);
    let old = find(&before, id).unwrap().children();
    scene.take_damage();
    assert!(
        widgets
            .replace_outline_items(
                &mut scene,
                node,
                vec![branch(1, Some(3), true), branch(3, Some(1), true)]
            )
            .is_err()
    );
    assert_eq!(scene.take_damage(), None);
    widgets
        .replace_outline_items(
            &mut scene,
            node,
            vec![
                branch(3, None, true),
                branch(2, Some(3), false),
                branch(5, None, false),
            ],
        )
        .unwrap();
    let after = widgets.ax_project(&mut scene, "Outline", VIEW, 1.);
    let children = find(&after, id).unwrap().children();
    assert_eq!(children[0], old[2]);
    assert_eq!(
        find(&after, children[0]).unwrap().is_expanded(),
        Some(false)
    );
    assert_eq!(
        widgets.outline_model(node).unwrap().selected(),
        Some(RowKey(3))
    );
    assert!(
        widgets
            .ax_action(&mut scene, call(Action::Click, old[0], None), 1.)
            .is_none()
    );
    widgets
        .edit_outline(
            &mut scene,
            node,
            OutlineAction::SetExpanded {
                key: RowKey(3),
                expanded: true,
            },
        )
        .unwrap();
    let opened = widgets.ax_project(&mut scene, "Outline", VIEW, 1.);
    assert_eq!(find(&opened, id).unwrap().children()[1], old[1]);
}
