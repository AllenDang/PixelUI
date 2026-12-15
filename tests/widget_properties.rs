#![cfg(feature = "widgets")]

use pixelui::{
    controls::{ButtonStyle, ControlAction, ControlChange, ControlId, ControlKind, ControlSpec},
    raster::{ExtentPx, Pixel},
    scene::{NodeId, NodeSpec, PointPx, Rgba, Scene},
    widgets::{
        ColumnKey, Image, PixelCanvas, Progress, RowKey, StatusKind, TableColumn, TableModel,
        TableRow, TableView, Theme, Widget, WidgetError, Widgets,
    },
};

fn fixture() -> (Scene, Widgets) {
    let scene = Scene::new(
        ExtentPx {
            width: 200,
            height: 100,
        }
        .bounds()
        .unwrap(),
    )
    .unwrap();
    (scene, Widgets::new(Theme::default()).unwrap())
}

fn node(scene: &mut Scene, interactive: bool) -> NodeId {
    scene
        .insert(NodeSpec {
            parent: None,
            bounds: ExtentPx {
                width: 100,
                height: 80,
            }
            .bounds()
            .unwrap(),
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
            visible: true,
            hit_testable: interactive,
            focusable: interactive,
        })
        .unwrap()
}

fn control(id: u32, kind: ControlKind) -> Widget {
    Widget::Control {
        id: ControlId(id),
        spec: ControlSpec {
            kind,
            enabled: true,
        },
        label: "Control".into(),
        skin: None,
    }
}

#[test]
fn bound_reads_follow_absolute_updates_and_reject_retired_or_wrong_nodes() {
    use pixelui::controls::RadioGroup;
    let (mut scene, mut widgets) = fixture();
    let a = node(&mut scene, true);
    let b = node(&mut scene, true);
    let check = node(&mut scene, true);
    let button = node(&mut scene, true);
    let group = RadioGroup(2);
    for (node, entry) in [
        (
            a,
            control(
                1,
                ControlKind::Radio {
                    group,
                    selected: true,
                },
            ),
        ),
        (
            b,
            control(
                2,
                ControlKind::Radio {
                    group,
                    selected: false,
                },
            ),
        ),
        (check, control(3, ControlKind::Check { checked: false })),
        (
            button,
            control(4, ControlKind::Button(ButtonStyle::Primary)),
        ),
    ] {
        widgets.bind_managed(&scene, node, entry).unwrap();
    }
    widgets
        .perform(&mut scene, ControlId(2), ControlAction::Activate)
        .unwrap();
    let binding = |scene: &Scene, widgets: &Widgets, node| {
        let Some(Widget::Control { spec, .. }) = widgets.widget(scene, node) else {
            panic!("missing control");
        };
        *spec
    };
    assert_eq!(
        binding(&scene, &widgets, a).kind,
        ControlKind::Radio {
            group,
            selected: false
        }
    );
    assert_eq!(
        binding(&scene, &widgets, b).kind,
        ControlKind::Radio {
            group,
            selected: true
        }
    );
    assert_eq!(widgets.clear_choice(&mut scene, group), Some(ControlId(2)));
    assert_eq!(
        binding(&scene, &widgets, b).kind,
        ControlKind::Radio {
            group,
            selected: false
        }
    );
    let set = |widgets: &mut Widgets, scene: &mut Scene| {
        widgets
            .perform(scene, ControlId(3), ControlAction::SetChecked(true))
            .unwrap()
            .change
    };
    assert_eq!(set(&mut widgets, &mut scene), ControlChange::Checked(true));
    let _ = scene.take_damage();
    assert_eq!(set(&mut widgets, &mut scene), ControlChange::Unchanged);
    assert!(scene.take_damage().is_none());
    assert!(
        widgets
            .set_button_style(&mut scene, ControlId(4), ButtonStyle::Destructive)
            .unwrap()
    );
    assert_eq!(
        binding(&scene, &widgets, button).kind,
        ControlKind::Button(ButtonStyle::Destructive)
    );
    assert!(
        widgets
            .set_status(&mut scene, button, StatusKind::Error)
            .is_err()
    );
    let (foreign, _) = fixture();
    assert!(widgets.widget(&foreign, button).is_none());
    scene.remove(button).unwrap();
    assert!(widgets.widget(&scene, button).is_none());
    assert!(
        matches!(widgets.set_button_style(&mut scene, ControlId(4), ButtonStyle::Primary), Err(WidgetError::UnknownNode { node }) if node == button)
    );
}

#[test]
fn display_content_and_table_width_can_change_without_rebinding() {
    let (mut scene, mut widgets) = fixture();
    let table = node(&mut scene, true);
    let canvas = node(&mut scene, true);
    let progress = node(&mut scene, false);
    let status = node(&mut scene, false);
    let column = ColumnKey(7);
    let model = TableModel::new(
        vec![TableColumn {
            key: column,
            label: "Name".into(),
            width: 30,
            min_width: 15,
            max_width: 60,
        }],
        vec![TableRow {
            key: RowKey(2),
            cells: vec!["A".into()],
        }],
    )
    .unwrap();
    let img = |width| {
        Image::new(
            ExtentPx { width, height: 1 },
            vec![Pixel::TRANSPARENT; width as usize],
        )
        .unwrap()
    };
    for (node, entry) in [
        (
            table,
            Widget::Table(Box::new(
                TableView::new(model, 16)
                    .unwrap()
                    .try_with_stretched_column(column)
                    .unwrap(),
            )),
        ),
        (
            canvas,
            Widget::PixelCanvas(PixelCanvas::centered(img(1), 4).unwrap()),
        ),
        (
            progress,
            Widget::Progress {
                label: "Done".into(),
                value: Progress {
                    completed: 0,
                    total: 4,
                },
            },
        ),
        (
            status,
            Widget::Status {
                label: "Update".into(),
                kind: StatusKind::Error,
            },
        ),
    ] {
        widgets.bind_managed(&scene, node, entry).unwrap();
    }
    widgets
        .set_table_selection(&mut scene, table, Some(RowKey(2)))
        .unwrap();
    assert!(
        widgets
            .set_table_column_width(&mut scene, table, column, 100)
            .unwrap()
    );
    assert_eq!(widgets.table_model(table).unwrap().columns()[0].width, 60);
    assert!(widgets.table_model(table).unwrap().is_selected(RowKey(2)));
    assert!(
        widgets
            .set_table_column_width(&mut scene, table, ColumnKey(8), 10)
            .is_err()
    );
    widgets.set_image(&mut scene, canvas, img(2)).unwrap();
    let Some(Widget::PixelCanvas(value)) = widgets.widget(&scene, canvas) else {
        panic!("missing canvas");
    };
    let view = value.view(1.25).unwrap();
    assert!(view.centered);
    assert_eq!((view.zoom, value.image().pixels().len()), (4, 2));
    widgets
        .position_canvas(&mut scene, canvas, 7, PointPx { x: -5, y: 7 })
        .unwrap();
    let Some(Widget::PixelCanvas(value)) = widgets.widget(&scene, canvas) else {
        panic!("missing canvas");
    };
    assert_eq!(value.view(1.25).unwrap().offset, PointPx { x: -5, y: 7 });
    widgets
        .set_progress(
            &mut scene,
            progress,
            Progress {
                completed: 3,
                total: 4,
            },
        )
        .unwrap();
    assert!(matches!(
        widgets.widget(&scene, progress),
        Some(Widget::Progress {
            value: Progress {
                completed: 3,
                total: 4
            },
            ..
        })
    ));
    assert!(
        !widgets
            .set_status(&mut scene, status, StatusKind::Error)
            .unwrap()
    );
}
