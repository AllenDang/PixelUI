use super::*;
use crate::{
    input::InputState,
    raster::Canvas,
    scene::{FocusDirection, NodeSpec},
};

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RectPx {
    RectPx {
        left,
        top,
        right,
        bottom,
    }
}
fn point(x: i32, y: i32) -> PointPx {
    PointPx { x, y }
}
fn node(
    scene: &mut Scene,
    parent: Option<NodeId>,
    bounds: RectPx,
    interactive: bool,
    visible: bool,
) -> NodeId {
    scene
        .insert(NodeSpec {
            parent,
            bounds,
            visible,
            focusable: interactive,
            hit_testable: interactive,
            fill: Rgba {
                alpha: 0,
                ..color(0, 0, 0)
            },
        })
        .unwrap()
}
fn key(key: Key, phase: Phase) -> Input {
    Input::Key { key, phase }
}
fn click(phase: Phase) -> Input {
    Input::PointerButton {
        button: PointerButton::Primary,
        phase,
    }
}

struct Test {
    scene: Scene,
    widgets: Widgets,
    input: InputState,
    scale: f64,
}
impl Test {
    fn new() -> Self {
        let mut test = Self {
            scene: Scene::new(rect(0, 0, 80, 80)).unwrap(),
            widgets: Widgets::new(Theme::default()).unwrap(),
            input: InputState::default(),
            scale: 1.,
        };
        test.dispatch(Input::WindowFocused { focused: true });
        test
    }
    fn dispatch(&mut self, event: Input) -> Option<WidgetMessage> {
        let route = self.input.apply(&mut self.scene, event);
        self.widgets
            .dispatch(
                &mut self.scene,
                event,
                route,
                self.input.pointer(),
                self.scale,
            )
            .unwrap()
    }
}

#[test]
fn splitter_drag_updates_the_same_layout_position_and_preserves_grab_offset() {
    use crate::layout::{LayoutNode, LogicalSize, MeasuredLayout, Scale, SplitPosition, StripAxis};
    let mut test = Test::new();
    let viewport = rect(0, 0, 80, 80);
    let container = node(&mut test.scene, None, viewport, false, true);
    let a = node(&mut test.scene, Some(container), viewport, false, true);
    let grip = node(&mut test.scene, Some(container), viewport, true, true);
    let b = node(&mut test.scene, Some(container), viewport, false, true);
    let position = SplitPosition::new(5_000).unwrap();
    test.widgets
        .bind(
            &test.scene,
            grip,
            Widget::Splitter(Splitter::new(
                container,
                StripAxis::Horizontal,
                position.clone(),
            )),
        )
        .unwrap();
    let children = [(a, 30), (grip, 8), (b, 30)].map(|(node, width)| LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height: 80 },
    });
    let layout = MeasuredLayout::measure(&LayoutNode::Split {
        axis: StripAxis::Horizontal,
        children: &children,
        position: &position,
        minimum: [10, 10],
    })
    .unwrap();
    let place = |scene: &mut Scene| {
        let arranged = layout
            .arrange(
                LogicalSize {
                    width: 80,
                    height: 80,
                },
                Scale::new(1.).unwrap(),
            )
            .unwrap();
        scene
            .apply_arrangement(viewport, arranged.iter().map(|p| (p.node, p.bounds)))
            .unwrap();
    };
    place(&mut test.scene);
    assert_eq!(test.scene.widget_bounds(grip), Some(rect(36, 0, 44, 80)));
    test.dispatch(Input::PointerMoved {
        position: point(39, 10),
    });
    test.dispatch(click(Phase::Pressed));
    assert_eq!(
        test.dispatch(Input::PointerMoved {
            position: point(57, 10)
        }),
        Some(WidgetMessage::SplitChanged {
            node: grip,
            leading_basis_points: 7500
        })
    );
    assert!(layout.needs_arrangement());
    place(&mut test.scene);
    assert_eq!(test.scene.widget_bounds(grip), Some(rect(54, 0, 62, 80)));
    assert_eq!(test.scene.capture_owner(), Some(grip));
    test.dispatch(click(Phase::Released));
    assert_eq!(test.scene.capture_owner(), None);
    assert_eq!(
        test.dispatch(Input::PointerMoved {
            position: point(63, 10)
        }),
        None
    );
    assert!(matches!(
        test.widgets.set_split_share(&mut test.scene, grip, 10001),
        Err(WidgetError::InvalidSplitShare)
    ));
    assert_eq!(position.basis_points(), 7500);
    position.set_basis_points(0).unwrap();
    place(&mut test.scene);
    test.scene.set_focus(Some(grip)).unwrap();
    assert_eq!(test.scene.widget_bounds(grip), Some(rect(10, 0, 18, 80)));
    assert_eq!(
        test.dispatch(Input::Key {
            key: Key::Right,
            phase: Phase::Pressed
        }),
        Some(WidgetMessage::SplitChanged {
            node: grip,
            leading_basis_points: 1889
        })
    );
    place(&mut test.scene);
    assert_eq!(test.scene.widget_bounds(grip), Some(rect(14, 0, 22, 80)));
}

#[test]
fn captured_table_header_resizes_or_sorts_without_corrupting_row_selection() {
    let mut test = Test::new();
    test.scale = 1.25;
    let id = node(&mut test.scene, None, rect(0, 0, 80, 66), true, true);
    let columns = ["Name", "Kind"]
        .into_iter()
        .enumerate()
        .map(|(index, name)| TableColumn {
            key: ColumnKey(index as u32),
            label: name.into(),
            width: 40,
            min_width: 20,
            max_width: 100,
        })
        .collect();
    let rows = [(6, "Sun"), (3, "Cloud"), (10, "Mist")]
        .into_iter()
        .map(|(key, text)| TableRow {
            key: RowKey(key),
            cells: vec![text.into(), "Weather".into()],
        })
        .collect();
    let model = TableModel::new(columns, rows).unwrap();
    test.widgets
        .bind(
            &test.scene,
            id,
            Widget::Table(Box::new(TableView::new(model, 16).unwrap())),
        )
        .unwrap();
    let moved = |x, y| Input::PointerMoved {
        position: point(x, y),
    };
    test.dispatch(moved(9, 28));
    assert_eq!(
        test.dispatch(click(Phase::Pressed)),
        Some(WidgetMessage::TableSelected {
            node: id,
            row: RowKey(6)
        })
    );
    test.dispatch(click(Phase::Released));
    test.dispatch(moved(49, 10));
    test.dispatch(click(Phase::Pressed));
    test.dispatch(moved(62, 10));
    assert_eq!(test.dispatch(click(Phase::Released)), None);
    test.dispatch(moved(9, 9));
    test.dispatch(click(Phase::Pressed));
    assert_eq!(
        test.dispatch(click(Phase::Released)),
        Some(WidgetMessage::TableSorted {
            node: id,
            sort: TableSort {
                column: ColumnKey(0),
                direction: SortDirection::Ascending
            }
        })
    );
    let Widget::Table(view) = &test.widgets.by_node[&id] else {
        panic!("table not bound")
    };
    assert_eq!(view.model().columns()[0].width, 50);
    assert_eq!(view.model().columns()[1].width, 40);
    assert_eq!(view.model().display_index(RowKey(6)), Some(2));
    assert!(view.model().is_selected(RowKey(6)));
    assert_eq!(
        test.dispatch(key(Key::Up, Phase::Pressed)),
        Some(WidgetMessage::TableSelected {
            node: id,
            row: RowKey(10)
        })
    );
}

#[test]
fn multiple_list_keeps_selection_independent_of_cursor_and_ignores_cross_row_release() {
    let mut test = Test::new();
    test.scale = 1.25;
    let id = node(&mut test.scene, None, rect(0, 0, 50, 48), true, true);
    test.widgets
        .bind(
            &test.scene,
            id,
            Widget::List(
                List::new(10, (0..20).map(|n| format!("Row {n}")).collect())
                    .unwrap()
                    .with_selection_mode(ListSelectionMode::Multiple),
            ),
        )
        .unwrap();
    let moved = |y| Input::PointerMoved {
        position: point(5, y),
    };
    test.dispatch(moved(3));
    assert_eq!(test.dispatch(click(Phase::Pressed)), None);
    test.dispatch(moved(19));
    assert_eq!(test.dispatch(click(Phase::Released)), None);
    assert_eq!(test.widgets.list_selection(id), Some(vec![]));
    for (y, row) in [(3, 0), (27, 2)] {
        test.dispatch(moved(y));
        test.dispatch(click(Phase::Pressed));
        assert_eq!(
            test.dispatch(click(Phase::Released)),
            Some(WidgetMessage::ListSelectionChanged {
                node: id,
                row: RowIndex(row),
                selected: true
            })
        );
    }
    assert_eq!(test.dispatch(key(Key::Down, Phase::Pressed)), None);
    assert_eq!(
        test.widgets.list_selection(id),
        Some(vec![RowIndex(0), RowIndex(2)])
    );
    test.dispatch(key(Key::Space, Phase::Pressed));
    assert_eq!(
        test.dispatch(key(Key::Space, Phase::Released)),
        Some(WidgetMessage::ListSelectionChanged {
            node: id,
            row: RowIndex(3),
            selected: true
        })
    );
    test.dispatch(key(Key::Space, Phase::Pressed));
    assert_eq!(
        test.dispatch(key(Key::Space, Phase::Released)),
        Some(WidgetMessage::ListSelectionChanged {
            node: id,
            row: RowIndex(3),
            selected: false
        })
    );
    test.dispatch(key(Key::Enter, Phase::Pressed));
    assert_eq!(
        test.dispatch(key(Key::Enter, Phase::Released)),
        Some(WidgetMessage::ListActivated {
            node: id,
            row: RowIndex(3)
        })
    );
    assert_eq!(
        test.widgets.list_selection(id),
        Some(vec![RowIndex(0), RowIndex(2)])
    );
}

#[test]
fn sectioned_list_reorders_by_key_without_changing_selected_identity() {
    let mut test = Test::new();
    let list = node(&mut test.scene, None, rect(0, 0, 60, 67), true, true);
    let rows = [
        (1, "A", ListRowKind::Section),
        (3, "First", ListRowKind::Item),
        (2, "B", ListRowKind::Section),
        (7, "Second", ListRowKind::Item),
    ]
    .into_iter()
    .map(|(key, label, kind)| ListRow {
        key: RowKey(key),
        label: label.into(),
        kind,
    })
    .collect();
    test.widgets
        .bind(
            &test.scene,
            list,
            Widget::List(List::from_rows(15, rows).unwrap()),
        )
        .unwrap();
    test.scene.set_focus(Some(list)).unwrap();
    for row in [1, 3] {
        assert_eq!(
            test.dispatch(key(Key::Down, Phase::Pressed)),
            Some(WidgetMessage::ListSelected {
                node: list,
                row: RowIndex(row)
            })
        );
    }
    assert_eq!(
        test.widgets
            .move_list_row(&mut test.scene, list, RowKey(7), Some(RowKey(3)))
            .unwrap(),
        Some(WidgetMessage::ListReordered {
            node: list,
            row: RowKey(7),
            before: Some(RowKey(3))
        })
    );
    assert_eq!(test.widgets.list_selection(list), Some(vec![RowIndex(3)]));
    assert_eq!(
        test.widgets.list_row_key(list, RowIndex(3)),
        Some(RowKey(7))
    );
    test.dispatch(Input::PointerMoved {
        position: point(4, 5),
    });
    assert_eq!(test.dispatch(click(Phase::Pressed)), None);
    assert_eq!(test.dispatch(click(Phase::Released)), None);
    test.dispatch(Input::PointerMoved {
        position: point(4, 20),
    });
    assert_eq!(test.dispatch(click(Phase::Pressed)), None);
    assert_eq!(
        test.dispatch(click(Phase::Released)),
        Some(WidgetMessage::ListActivated {
            node: list,
            row: RowIndex(3)
        })
    );
    assert!(
        test.widgets
            .move_list_row(&mut test.scene, list, RowKey(2), None)
            .is_err()
    );
}

#[test]
fn keyed_list_moves_selected_rows_across_sparse_selection_pages() {
    let mut test = Test::new();
    let node = node(&mut test.scene, None, rect(0, 0, 60, 67), true, true);
    let rows = (0..192)
        .map(|index| ListRow {
            key: RowKey(u64::MAX - index),
            label: format!("File {index}"),
            kind: ListRowKind::Item,
        })
        .collect();
    let mut list = List::from_rows(15, rows)
        .unwrap()
        .with_selection_mode(ListSelectionMode::Multiple);
    for index in [2, 65, 130] {
        assert!(matches!(
            list.toggle_row(node, RowIndex(index)),
            Some(WidgetMessage::ListSelectionChanged { selected: true, .. })
        ));
    }
    test.widgets
        .bind(&test.scene, node, Widget::List(list))
        .unwrap();
    assert_eq!(
        test.widgets.list_selection(node),
        Some(vec![RowIndex(2), RowIndex(65), RowIndex(130)])
    );
    let moved = RowKey(u64::MAX - 130);
    test.widgets
        .move_list_row(&mut test.scene, node, moved, Some(RowKey(u64::MAX)))
        .unwrap();
    assert_eq!(
        test.widgets.list_selection(node),
        Some(vec![RowIndex(130), RowIndex(2), RowIndex(65)])
    );
    assert_eq!(test.widgets.list_row_key(node, RowIndex(130)), Some(moved));
}

#[test]
fn list_clips_paint_and_shares_scaled_hit_and_scroll() {
    for scale in [1., 1.25, 2.] {
        let mut test = Test::new();
        test.scale = scale;
        let row = (8. * scale) as i32;
        let clip = rect(2, 2, 5, 2 + row + 1);
        let parent = node(&mut test.scene, None, clip, false, true);
        let list = node(
            &mut test.scene,
            Some(parent),
            rect(2, 2, 60, 2 + 2 * row),
            true,
            true,
        );
        test.widgets
            .bind(
                &test.scene,
                list,
                Widget::List(List::new(8, (0..6).map(|i| i.to_string()).collect()).unwrap()),
            )
            .unwrap();
        test.dispatch(Input::PointerMoved {
            position: point(3, 3),
        });
        test.dispatch(Input::Scroll {
            delta_x_px: 0,
            delta_y_px: 2 * row,
        });
        let selected = test.dispatch(click(Phase::Pressed));
        assert_eq!(
            selected,
            Some(WidgetMessage::ListSelected {
                node: list,
                row: RowIndex(2)
            })
        );
        test.dispatch(click(Phase::Released));
        test.dispatch(key(Key::Down, Phase::Pressed));
        test.dispatch(key(Key::Enter, Phase::Pressed));
        assert_eq!(
            test.dispatch(key(Key::Enter, Phase::Released)),
            Some(WidgetMessage::ListActivated {
                node: list,
                row: RowIndex(3)
            })
        );
        let item = *test
            .scene
            .paint_commands()
            .find(|item| item.node == list)
            .unwrap();
        let mut pixels = vec![Pixel::TRANSPARENT; 80 * 80];
        let mut canvas = Canvas::new(
            &mut pixels,
            ExtentPx {
                width: 80,
                height: 80,
            },
            80,
        )
        .unwrap();
        test.widgets
            .paint(
                &item,
                clip,
                scale,
                &mut canvas,
                &mut TextPainter::new(),
                (false, None),
            )
            .unwrap();
        assert_eq!(
            pixels[2 * 80 + 3],
            Pixel::from_straight(Theme::default().surface)
        );
        assert_eq!(
            pixels[(clip.bottom as usize - 1) * 80 + 3],
            Pixel::from_straight(Theme::default().pressed)
        );
        assert_eq!(pixels[clip.bottom as usize * 80 + 3], Pixel::TRANSPARENT);
        test.dispatch(Input::PointerMoved {
            position: point(20, 3),
        });
        assert_eq!(test.dispatch(click(Phase::Pressed)), None);
    }
}

#[test]
fn menu_arrows_and_dismiss_restore_focus_and_dialog_does_not_dismiss_outside() {
    let mut t = Test::new();
    let invoker = node(&mut t.scene, None, rect(1, 1, 10, 10), true, true);
    let menu = node(&mut t.scene, None, rect(12, 12, 40, 40), false, false);
    let item_a = node(&mut t.scene, Some(menu), rect(12, 12, 40, 20), true, true);
    let item_b = node(&mut t.scene, Some(menu), rect(12, 22, 40, 30), true, true);
    let dialog = node(&mut t.scene, None, rect(10, 10, 40, 60), true, false);
    t.scene.step_focus(FocusDirection::Forward);
    t.widgets
        .bind(&t.scene, menu, Widget::Overlay(OverlayKind::Menu))
        .unwrap();
    t.widgets
        .bind(&t.scene, dialog, Widget::Overlay(OverlayKind::Dialog))
        .unwrap();
    t.widgets.open_overlay(&mut t.scene, menu).unwrap();
    assert_eq!(t.scene.focus(), Some(item_a));
    t.dispatch(key(Key::Down, Phase::Pressed));
    assert_eq!(t.scene.focus(), Some(item_b));
    assert!(matches!(
        t.widgets.open_overlay(&mut t.scene, dialog),
        Err(WidgetError::OverlayBusy)
    ));
    t.dispatch(Input::PointerMoved {
        position: point(1, 1),
    });
    assert_eq!(
        t.dispatch(click(Phase::Pressed)),
        Some(WidgetMessage::OverlayDismissed {
            node: menu,
            kind: OverlayKind::Menu
        })
    );
    assert_eq!(t.dispatch(click(Phase::Released)), None);
    assert_eq!(t.scene.focus(), Some(invoker));
    t.widgets.open_overlay(&mut t.scene, dialog).unwrap();
    assert_eq!(t.dispatch(click(Phase::Pressed)), None);
    assert_eq!(t.scene.modal_root(), Some(dialog));
    assert_eq!(
        t.dispatch(key(Key::Escape, Phase::Pressed)),
        Some(WidgetMessage::OverlayDismissed {
            node: dialog,
            kind: OverlayKind::Dialog
        })
    );
    assert_eq!(t.scene.focus(), Some(invoker));
    t.widgets.open_overlay(&mut t.scene, menu).unwrap();
    t.scene.set_viewport(rect(0, 0, 5, 5)).unwrap();
    t.widgets.reconcile_overlay(&mut t.scene);
    t.scene.set_viewport(rect(0, 0, 80, 80)).unwrap();
    assert!(t.scene.widget_clip(menu).is_none());
}

#[test]
fn canvas_samples_integer_texels_and_captured_drag_does_not_pick() {
    let mut t = Test::new();
    let bounds = rect(10, 10, 75, 70);
    let node = node(&mut t.scene, None, bounds, true, true);
    let red = Pixel::from_straight(color(225, 22, 20));
    let blue = Pixel::from_straight(color(15, 130, 225));
    let image = Image::new(
        ExtentPx {
            width: 2,
            height: 1,
        },
        vec![red, blue],
    )
    .unwrap();
    t.widgets
        .bind(
            &t.scene,
            node,
            Widget::PixelCanvas(PixelCanvas::new(image, 8, point(-5, 0)).unwrap()),
        )
        .unwrap();
    let probe = point(13, 12);
    t.dispatch(Input::PointerMoved { position: probe });
    t.dispatch(click(Phase::Pressed));
    assert_eq!(
        t.dispatch(click(Phase::Released)),
        Some(WidgetMessage::CanvasPicked {
            node,
            texel: Texel { x: 1, y: 0 }
        })
    );
    t.dispatch(Input::Scroll {
        delta_x_px: 0,
        delta_y_px: -1,
    });
    let Widget::PixelCanvas(view) = &t.widgets.by_node[&node] else {
        panic!()
    };
    assert_eq!(view.hit_texel(bounds, probe), Some(Texel { x: 1, y: 0 }));
    let mut pixels = vec![Pixel::TRANSPARENT; 80 * 80];
    let mut canvas = Canvas::new(
        &mut pixels,
        ExtentPx {
            width: 80,
            height: 80,
        },
        80,
    )
    .unwrap();
    view.paint(
        &mut canvas,
        bounds,
        rect(11, 10, 14, 20),
        1.,
        [color(39, 29, 48), color(59, 49, 68)],
    );
    assert_eq!(pixels[12 * 80 + 12], red);
    assert_eq!(pixels[12 * 80 + 13], blue);
    assert_eq!(pixels[12 * 80 + 14], Pixel::TRANSPARENT);
    t.dispatch(click(Phase::Pressed));
    t.dispatch(Input::PointerMoved {
        position: point(2, 3),
    });
    t.dispatch(Input::PointerMoved { position: probe });
    assert_eq!(t.dispatch(click(Phase::Released)), None);
}

#[test]
fn scroll_view_places_child_for_the_same_scene_clip_and_hit() {
    let viewport = rect(10, 10, 30, 30);
    let mut scroll = ScrollView::default();
    assert!(scroll.scroll(19, 64, 20));
    let clipped_child = scroll.place_child(viewport, 64, rect(0, 12, 10, 28));
    assert_eq!(clipped_child, rect(10, 3, 20, 19));
    let mut scene = Scene::new(rect(0, 0, 80, 80)).unwrap();
    let root = node(&mut scene, None, viewport, false, true);
    let child = node(&mut scene, Some(root), clipped_child, true, true);
    assert_eq!(scene.hit_test(point(11, 8)), None);
    assert_eq!(scene.hit_test(point(11, 10)), Some(child));
    assert!(scroll.scroll(i64::MAX, 64, 20));
    assert_eq!(scroll.offset(64, 20), 44);
    assert_eq!(scroll.offset(19, 20), 0);
}

#[test]
fn centered_canvas_keeps_zoom_pinned_and_moves_with_resized_bounds() {
    let mut t = Test::new();
    let bounds = rect(10, 10, 70, 70);
    let canvas = node(&mut t.scene, None, bounds, true, true);
    let image = Image::new(
        ExtentPx {
            width: 2,
            height: 1,
        },
        vec![Pixel::TRANSPARENT; 2],
    )
    .unwrap();
    let view = PixelCanvas::centered(image, 8).unwrap();
    let anchor = point(42, 38);
    let texel = Some(Texel { x: 1, y: 0 });
    assert_eq!(view.hit_texel(bounds, anchor), texel);
    t.widgets
        .bind(&t.scene, canvas, Widget::PixelCanvas(view))
        .unwrap();
    t.dispatch(Input::PointerMoved { position: anchor });
    t.dispatch(Input::Scroll {
        delta_x_px: 0,
        delta_y_px: -1,
    });
    let Widget::PixelCanvas(view) = &t.widgets.by_node[&canvas] else {
        panic!()
    };
    assert_eq!(view.hit_texel(bounds, anchor), texel);
    assert_eq!(view.hit_texel(rect(10, 10, 90, 70), point(52, 38)), texel);
    assert!(
        t.widgets
            .position_canvas(&mut t.scene, canvas, 16, point(0, 0))
            .unwrap()
    );
    let Widget::PixelCanvas(view) = &t.widgets.by_node[&canvas] else {
        panic!()
    };
    assert_eq!(view.hit_texel(bounds, point(26, 12)), texel);
}

#[test]
fn scroll_area_wheel_over_child_and_thumb_drag_reposition_clipped_content() {
    use crate::layout::{LayoutNode, LogicalSize, MeasuredLayout};
    let mut t = Test::new();
    let outer = rect(5, 10, 65, 60);
    let area = node(&mut t.scene, None, outer, true, true);
    let clip = node(&mut t.scene, Some(area), outer, false, true);
    let child = node(&mut t.scene, Some(clip), outer, true, true);
    let layout = MeasuredLayout::measure(&LayoutNode::Leaf {
        node: child,
        preferred: LogicalSize {
            width: 240,
            height: 200,
        },
    })
    .unwrap();
    t.widgets
        .bind(
            &t.scene,
            area,
            Widget::ScrollArea(Box::new(ScrollArea::new(clip, layout))),
        )
        .unwrap();
    let reflow = |t: &mut Test| t.widgets.reflow_scroll_areas(&mut t.scene, 1.).unwrap();
    reflow(&mut t);
    let body = rect(5, 10, 58, 53);
    assert_eq!(t.scene.widget_clip(child), Some(body));
    assert_eq!(t.scene.hit_test(point(60, 20)), Some(area));
    t.scene.take_damage();
    t.dispatch(Input::PointerMoved {
        position: point(20, 20),
    });
    t.dispatch(Input::Scroll {
        delta_x_px: 25,
        delta_y_px: 43,
    });
    reflow(&mut t);
    assert_eq!(t.scene.widget_bounds(child), Some(rect(-20, -33, 220, 167)));
    assert_eq!(t.scene.take_damage(), Some(outer));
    t.dispatch(Input::PointerMoved {
        position: point(60, 52),
    });
    t.dispatch(click(Phase::Pressed));
    t.dispatch(Input::PointerMoved {
        position: point(75, 79),
    });
    t.dispatch(click(Phase::Released));
    reflow(&mut t);
    assert_eq!(t.scene.widget_bounds(child), Some(rect(-20, -147, 220, 53)));
    assert_eq!(t.scene.capture_owner(), None);
}

#[test]
fn nested_list_gives_its_ancestor_the_unused_axis_and_clamped_remainder() {
    use crate::layout::{LayoutNode, LogicalSize, MeasuredLayout};
    let mut t = Test::new();
    let outer = rect(5, 10, 95, 60);
    let area = node(&mut t.scene, None, outer, true, true);
    let clip = node(&mut t.scene, Some(area), outer, false, true);
    let list = node(&mut t.scene, Some(clip), outer, true, true);
    let below = node(&mut t.scene, Some(clip), outer, false, false);
    let children = [(list, 40), (below, 80)].map(|(node, height)| LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width: 160, height },
    });
    let layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &children,
        gap: 0,
    })
    .unwrap();
    t.widgets
        .bind(
            &t.scene,
            list,
            Widget::List(List::new(20, vec!["entry".into(); 4]).unwrap()),
        )
        .unwrap();
    t.widgets
        .bind(
            &t.scene,
            area,
            Widget::ScrollArea(Box::new(ScrollArea::new(clip, layout))),
        )
        .unwrap();
    t.widgets.reflow_scroll_areas(&mut t.scene, 1.).unwrap();
    t.dispatch(Input::PointerMoved {
        position: point(20, 22),
    });
    t.dispatch(Input::Scroll {
        delta_x_px: 25,
        delta_y_px: 50,
    });
    let Widget::List(child) = &t.widgets.by_node[&list] else {
        panic!()
    };
    assert_eq!(child.scroll.offset(80, 40), 40);
    t.widgets.reflow_scroll_areas(&mut t.scene, 1.).unwrap();
    assert_eq!(t.scene.widget_bounds(list), Some(rect(-20, 0, 140, 40)));
}

#[test]
fn a_nested_canvas_uses_vertical_zoom_but_passes_horizontal_wheel() {
    use crate::layout::{LayoutNode, LogicalSize, MeasuredLayout};
    let mut t = Test::new();
    let outer = rect(5, 10, 95, 60);
    let area = node(&mut t.scene, None, outer, true, true);
    let clip = node(&mut t.scene, Some(area), outer, false, true);
    let canvas = node(&mut t.scene, Some(clip), outer, true, true);
    let layout = MeasuredLayout::measure(&LayoutNode::Leaf {
        node: canvas,
        preferred: LogicalSize {
            width: 160,
            height: 120,
        },
    })
    .unwrap();
    let image = Image::new(
        ExtentPx {
            width: 1,
            height: 1,
        },
        vec![Pixel::TRANSPARENT],
    )
    .unwrap();
    t.widgets
        .bind(
            &t.scene,
            canvas,
            Widget::PixelCanvas(PixelCanvas::new(image, 8, point(0, 0)).unwrap()),
        )
        .unwrap();
    t.widgets
        .bind(
            &t.scene,
            area,
            Widget::ScrollArea(Box::new(ScrollArea::new(clip, layout))),
        )
        .unwrap();
    t.widgets.reflow_scroll_areas(&mut t.scene, 1.).unwrap();
    let bounds = t.scene.widget_bounds(canvas).unwrap();
    let corner = point(6, 11);
    let Widget::PixelCanvas(child) = &t.widgets.by_node[&canvas] else {
        panic!()
    };
    assert_eq!(child.hit_texel(bounds, corner), Some(Texel { x: 0, y: 0 }));
    t.dispatch(Input::PointerMoved {
        position: point(20, 22),
    });
    t.dispatch(Input::Scroll {
        delta_x_px: 25,
        delta_y_px: 10,
    });
    let Widget::PixelCanvas(child) = &t.widgets.by_node[&canvas] else {
        panic!()
    };
    assert_eq!(child.hit_texel(bounds, corner), None);
    t.widgets.reflow_scroll_areas(&mut t.scene, 1.).unwrap();
    assert_eq!(t.scene.widget_bounds(canvas), Some(rect(-20, 10, 140, 130)));
}
