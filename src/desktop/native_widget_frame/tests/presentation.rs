use super::*;

#[test]
fn nested_editor_spends_wheel_delta_before_its_scroll_area() {
    use crate::{scene::PointPx, text::TextMode, widgets::ScrollArea};
    let extent = ExtentPx {
        width: 140,
        height: 100,
    };
    let bounds = extent.bounds().unwrap();
    let mut scene = Scene::new(bounds).unwrap();
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme).unwrap();
    let mut add = |parent, focusable| {
        scene
            .insert(NodeSpec {
                parent,
                bounds,
                visible: true,
                focusable,
                hit_testable: true,
                fill: Rgba {
                    red: 0,
                    green: 0,
                    blue: 0,
                    alpha: 0,
                },
            })
            .unwrap()
    };
    let area = add(None, true);
    let clip = add(Some(area), false);
    let text = add(Some(clip), true);
    let below = add(Some(clip), false);
    let leaves = [(text, 64), (below, 200)].map(|(node, height)| LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width: 200, height },
    });
    let layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &leaves,
        gap: 0,
    })
    .unwrap();
    widgets
        .bind(
            &scene,
            area,
            Widget::ScrollArea(Box::new(ScrollArea::new(clip, layout))),
        )
        .unwrap();
    let field = TextField::new(
        TextOptions {
            mode: TextMode::MultiLine,
            ..TextOptions::default()
        },
        "line\n".repeat(20),
    )
    .unwrap();
    widgets
        .bind(&scene, text, Widget::TextField(Box::new(field)))
        .unwrap();
    let mut frame = NativeWidgetFrame::new(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: "nested editor".into(),
                width: 140,
                height: 100,
            },
            scene,
            layout: None,
            background: theme.workspace,
        },
        widgets,
    })
    .unwrap();
    frame.resize(extent, 1.).unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    frame.model.scene.set_focus(Some(text)).unwrap();
    frame
        .edit(Edit::Select(crate::text::Selection {
            caret: 0,
            anchor: 0,
        }))
        .unwrap();
    frame
        .input(
            Input::PointerMoved {
                position: PointPx { x: 25, y: 22 },
            },
            false,
        )
        .unwrap();
    let before = submit(&mut frame);
    let initial = frame.model.scene.widget_bounds(text).unwrap();
    frame
        .input(
            Input::Scroll {
                delta_x_px: 0,
                delta_y_px: 8,
            },
            false,
        )
        .unwrap();
    assert_ne!(submit(&mut frame), before, "the text must scroll");
    assert_eq!(
        frame.model.scene.widget_bounds(text),
        Some(initial),
        "the parent must not also scroll"
    );
    frame
        .input(
            Input::Scroll {
                delta_x_px: 11,
                delta_y_px: 0,
            },
            false,
        )
        .unwrap();
    submit(&mut frame);
    assert_eq!(
        frame.model.scene.widget_bounds(text).unwrap().left,
        initial.left - 11
    );
    frame
        .input(
            Input::Scroll {
                delta_x_px: 0,
                delta_y_px: i32::MAX,
            },
            false,
        )
        .unwrap();
    submit(&mut frame);
    assert!(
        frame.model.scene.widget_bounds(text).unwrap().top < initial.top,
        "the parent must receive the clamped vertical remainder"
    );
}

#[test]
fn passive_release_does_not_erase_the_pressed_table_row_event() {
    use crate::widgets::{ColumnKey, RowKey, TableColumn, TableModel, TableRow, TableView};
    let extent = ExtentPx {
        width: 160,
        height: 100,
    };
    let bounds = extent.bounds().unwrap();
    let mut scene = Scene::new(bounds).unwrap();
    let node = scene
        .insert(NodeSpec {
            parent: None,
            bounds,
            visible: true,
            focusable: true,
            hit_testable: true,
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        })
        .unwrap();
    let model = TableModel::new(
        vec![TableColumn {
            key: ColumnKey(1),
            label: "Name".into(),
            width: 100,
            min_width: 40,
            max_width: 140,
        }],
        vec![TableRow {
            key: RowKey(7),
            cells: vec!["First".into()],
        }],
    )
    .unwrap();
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme).unwrap();
    widgets
        .bind(
            &scene,
            node,
            Widget::Table(Box::new(TableView::new(model, 23).unwrap())),
        )
        .unwrap();
    let mut frame = NativeWidgetFrame::new(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: "Table release fixture".into(),
                width: extent.width,
                height: extent.height,
            },
            scene,
            layout: None,
            background: theme.workspace,
        },
        widgets,
    })
    .unwrap();
    frame.resize(extent, 1.).unwrap();
    frame
        .input(Input::WindowFocused { focused: true }, false)
        .unwrap();
    frame
        .input(
            Input::PointerMoved {
                position: PointPx { x: 20, y: 35 },
            },
            false,
        )
        .unwrap();
    let input = |phase| Input::PointerButton {
        button: crate::input::PointerButton::Primary,
        phase,
    };
    frame.input(input(Phase::Pressed), false).unwrap();
    let selected = |pending: &Option<WidgetMessage>| matches!(pending, Some(WidgetMessage::TableSelected { node: table, row: RowKey(7) }) if *table == node);
    assert!(
        selected(&frame.widgets.pending),
        "press did not select the row"
    );

    // A Wayland queue may process both edges before the app callback runs.
    frame.input(input(Phase::Released), false).unwrap();
    assert!(
        selected(&frame.widgets.pending.take()),
        "release erased the queued selection"
    );
    frame
        .input(
            Input::PointerMoved {
                position: PointPx { x: 21, y: 35 },
            },
            false,
        )
        .unwrap();
    assert!(frame.widgets.pending.is_none());
}

#[test]
fn production_widget_pixels_only_present_damage_and_retry_a_failed_commit_frame() {
    let (mut frame, _) = fixture();
    tab(&mut frame);
    let before = submit(&mut frame);
    assert_eq!(before.len(), 20_000);
    assert!(
        submit(&mut frame).is_empty(),
        "idle scene submitted a frame"
    );
    assert!(frame.commit("café"));
    let mut failed = None;
    let result = frame.submit(None, |_, pixels, damage| {
        assert_ne!(pixels, before);
        failed = Some((pixels.to_vec(), damage));
        Err(std::io::Error::other("rejected native submit").into())
    });
    assert!(matches!(result, Err(SceneAppError::Surface(_))));
    let (pixels, damage) = failed.unwrap();
    frame
        .submit(None, |_, words, area| {
            assert_eq!(words, pixels);
            assert_eq!(area, damage);
            Ok(())
        })
        .unwrap();
    assert!(frame.edit(Edit::Undo).unwrap());
    assert_eq!(submit(&mut frame), before);
}

#[test]
fn clipped_expose_is_a_noop_and_a_failed_submit_cannot_age_a_resized_surface() {
    let (mut frame, _) = fixture();
    assert!(!submit(&mut frame).is_empty());
    let clipped = RectPx {
        left: -4,
        top: -4,
        right: -1,
        bottom: -1,
    };
    frame
        .submit(Some(clipped), |_, _, _| {
            panic!("fully clipped expose presented")
        })
        .unwrap();
    assert!(frame.pending_damage.is_none());

    let small = RectPx {
        left: 1,
        top: 2,
        right: 5,
        bottom: 7,
    };
    let result = frame.submit(Some(small), |_, _, area| {
        assert_eq!(area, small);
        Err(std::io::Error::other("not committed").into())
    });
    assert!(matches!(result, Err(SceneAppError::Surface(_))));
    assert_eq!(frame.pending_damage, Some(small));

    let resized = ExtentPx {
        width: 181,
        height: 91,
    };
    frame.resize(resized, 1.).unwrap();
    frame
        .submit(None, |extent, words, area| {
            assert_eq!(extent, resized);
            assert_eq!(area, resized.bounds().unwrap());
            assert_eq!(words.len(), 181 * 91);
            Ok(())
        })
        .unwrap();
    assert!(submit(&mut frame).is_empty());
}

#[test]
fn repeated_translucent_expose_matches_a_fresh_full_frame() {
    let extent = ExtentPx {
        width: 23,
        height: 19,
    };
    let viewport = extent.bounds().unwrap();
    let patch = RectPx {
        left: 6,
        top: 3,
        right: 16,
        bottom: 13,
    };
    let foreground = RectPx {
        left: 0,
        top: 9,
        right: 20,
        bottom: 16,
    };
    let mut scene = Scene::new(viewport).unwrap();
    for (bounds, fill) in [
        (
            viewport,
            Rgba {
                red: 51,
                green: 150,
                blue: 83,
                alpha: 133,
            },
        ),
        (
            foreground,
            Rgba {
                red: 218,
                green: 48,
                blue: 110,
                alpha: 81,
            },
        ),
    ] {
        scene
            .insert(NodeSpec {
                parent: None,
                bounds,
                visible: true,
                focusable: false,
                hit_testable: false,
                fill,
            })
            .unwrap();
    }
    let theme = Theme::default();
    let mut frame = NativeWidgetFrame::new(WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: "translucent".into(),
                width: extent.width,
                height: extent.height,
            },
            scene,
            layout: None,
            background: theme.workspace,
        },
        widgets: Widgets::new(theme).unwrap(),
    })
    .unwrap();
    frame.resize(extent, 1.).unwrap();
    let full = submit(&mut frame);
    assert_ne!(full[0], full[11 * extent.width as usize]);
    for _ in 0..3 {
        frame
            .submit(Some(patch), |size, words, area| {
                assert_eq!(size, extent);
                assert_eq!(area, patch);
                assert_eq!(words, full);
                Ok(())
            })
            .unwrap();
    }
    assert!(submit(&mut frame).is_empty());
}
