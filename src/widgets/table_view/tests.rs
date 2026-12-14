use super::*;
use crate::{
    scene::{NodeSpec, Scene},
    widgets::{TableColumn, TableRow},
};

#[test]
fn both_scroll_thumbs_follow_capture_to_their_endpoint() {
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 100,
        bottom: 110,
    };
    let mut scene = Scene::new(bounds).unwrap();
    let node = scene
        .insert(NodeSpec {
            parent: None,
            bounds,
            fill: super::super::color(0, 0, 0),
            visible: true,
            hit_testable: true,
            focusable: true,
        })
        .unwrap();
    let columns = vec![TableColumn {
        key: ColumnKey(1),
        label: "Name".into(),
        width: 200,
        min_width: 30,
        max_width: 300,
    }];
    let rows = (0..60)
        .map(|n| TableRow {
            key: RowKey(n),
            cells: vec![format!("Item {n}")],
        })
        .collect();
    let mut view = TableView::new(TableModel::new(columns, rows).unwrap(), 16).unwrap();
    let scale = 1.25;
    let sizes = view.geometry(bounds, scale);
    for bar in sizes.tracks.bars.iter().flatten() {
        let start = PointPx {
            x: bar.rect.left + 2,
            y: bar.rect.top + 2,
        };
        let end = match bar.axis {
            ScrollAxis::Vertical => PointPx {
                y: bar.rect.bottom + 20,
                ..start
            },
            ScrollAxis::Horizontal => PointPx {
                x: bar.rect.right + 20,
                ..start
            },
        };
        let event = |phase| Input::PointerButton {
            button: PointerButton::Primary,
            phase,
        };
        let pointer = |point, hit| TablePointer {
            point: Some(point),
            captured: true,
            hit,
            focus_version: 0,
        };
        assert_eq!(
            view.input(
                node,
                bounds,
                scale,
                event(Phase::Pressed),
                pointer(start, true)
            ),
            (false, None)
        );
        assert_eq!(
            view.input(
                node,
                bounds,
                scale,
                Input::PointerMoved { position: end },
                pointer(end, false)
            ),
            (true, None)
        );
        assert_eq!(
            view.input(
                node,
                bounds,
                scale,
                event(Phase::Released),
                pointer(end, false)
            ),
            (false, None)
        );
    }
    let offset = view.scroll.offset(sizes.size);
    assert_eq!(
        offset.x,
        sizes.size.content_width - u64::from(sizes.size.viewport.width)
    );
    assert_eq!(
        offset.y,
        sizes.size.content_height - u64::from(sizes.size.viewport.height)
    );
    assert_eq!(view.model.sort(), None);
    assert_eq!(view.cursor, None);
}

#[test]
fn bounded_column_edges_round_cumulative_width_without_drift() {
    let columns = (0..MAX_COLUMNS)
        .map(|n| TableColumn {
            key: ColumnKey(n as u32),
            label: format!("C{n}"),
            width: 17,
            min_width: 1,
            max_width: u16::MAX,
        })
        .collect();
    let mut view = TableView::new(TableModel::new(columns, Vec::new()).unwrap(), 16).unwrap();
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 800,
        bottom: 300,
    };
    let scale = 1.25;
    let g = view.geometry(bounds, scale);
    assert_eq!(g.bands().len(), MAX_COLUMNS);
    for (index, [left, right]) in g.bands().enumerate() {
        assert_eq!(left, (index as f64 * 17.0 * scale).round() as u32);
        assert_eq!(right, ((index + 1) as f64 * 17.0 * scale).round() as u32);
        assert_eq!(
            view.header_at(
                &g,
                PointPx {
                    x: left as i32,
                    y: 0
                },
                scale
            ),
            Some((ColumnKey(index as u32), false))
        );
    }
    assert!(view.model.resize_column(ColumnKey(0), u16::MAX).unwrap());
    let g = view.geometry(bounds, scale);
    let last = g.bands().last().unwrap();
    assert_eq!(g.size.content_width, u64::from(last[1]));
    assert_eq!(
        last[1],
        ((f64::from(u16::MAX) + 17.0 * (MAX_COLUMNS - 1) as f64) * scale).round() as u32
    );
}

#[test]
fn clipped_scrolled_table_repaints_identical_pixels() {
    use crate::raster::{ExtentPx, Pixel};
    let columns = (0..3)
        .map(|n| TableColumn {
            key: ColumnKey(n),
            label: format!("Column {n}"),
            width: 60,
            min_width: 20,
            max_width: 100,
        })
        .collect();
    let rows = (0..20)
        .map(|n| TableRow {
            key: RowKey(n),
            cells: vec![format!("Row {n}"), "Second".into(), "Third".into()],
        })
        .collect();
    let mut view = TableView::new(TableModel::new(columns, rows).unwrap(), 16).unwrap();
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 120,
        bottom: 100,
    };
    let clip = RectPx {
        left: 3,
        top: 44,
        right: 95,
        bottom: 70,
    };
    let extent = ExtentPx {
        width: 120,
        height: 100,
    };
    let scale = 1.25;
    let size = view.geometry(bounds, scale).size;
    assert!(view.scroll.scroll(size, 31, 55));
    let mut text = TextPainter::new();
    let paint = |area, text: &mut TextPainter| {
        let mut pixels = vec![Pixel::TRANSPARENT; 120 * 100];
        let mut canvas = Canvas::new(&mut pixels, extent, 120).unwrap();
        view.paint(
            &mut canvas,
            bounds,
            area,
            scale,
            (Theme::default(), false),
            text,
        );
        pixels
    };
    let full = paint(bounds, &mut text);
    let partial = paint(clip, &mut text);
    for (i, pixel) in partial.into_iter().enumerate() {
        let point = PointPx {
            x: (i % 120) as i32,
            y: (i / 120) as i32,
        };
        assert_eq!(
            pixel,
            if clip.contains(point) {
                full[i]
            } else {
                Pixel::TRANSPARENT
            },
            "{point:?}"
        );
    }
}

#[test]
fn keyboard_can_sort_and_resize_a_revealed_column_without_losing_the_selected_row() {
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 95,
        bottom: 110,
    };
    let mut scene = Scene::new(bounds).unwrap();
    let node = scene
        .insert(NodeSpec {
            parent: None,
            bounds,
            fill: super::super::color(0, 0, 0),
            visible: true,
            hit_testable: true,
            focusable: true,
        })
        .unwrap();
    let columns = (1..=3)
        .map(|i| TableColumn {
            key: ColumnKey(i),
            label: format!("Column {i}"),
            width: 40,
            min_width: 36,
            max_width: 44,
        })
        .collect();
    let rows = ["Zulu", "Alpha"]
        .into_iter()
        .enumerate()
        .map(|(i, label)| TableRow {
            key: RowKey(i as u64),
            cells: vec![label.into(); 3],
        })
        .collect();
    let mut table = TableView::new(TableModel::new(columns, rows).unwrap(), 16).unwrap();
    let version = std::cell::Cell::new(0);
    let key = |view: &mut TableView, key, phase| {
        view.input(
            node,
            bounds,
            1.,
            Input::Key { key, phase },
            TablePointer {
                point: None,
                captured: false,
                hit: false,
                focus_version: version.get(),
            },
        )
    };
    let press = |view: &mut TableView, k| key(view, k, Phase::Pressed);
    assert!(matches!(
        press(&mut table, Key::Down).1,
        Some(WidgetMessage::TableSelected { row: RowKey(0), .. })
    ));
    press(&mut table, Key::Space);
    assert!(
        press(&mut table, Key::Enter).0,
        "Enter must focus the header"
    );
    assert_eq!(key(&mut table, Key::Space, Phase::Released), (false, None));
    press(&mut table, Key::Space);
    version.set(1);
    assert_eq!(key(&mut table, Key::Space, Phase::Released), (false, None));
    press(&mut table, Key::Space);
    assert!(press(&mut table, Key::Right).0);
    assert!(press(&mut table, Key::Right).0);
    assert_eq!(key(&mut table, Key::Space, Phase::Released), (false, None));
    let size = table.geometry(bounds, 1.).size;
    assert!(table.scroll.offset(size).x > 0);
    assert!(press(&mut table, Key::Space).1.is_none());
    let (_, message) = key(&mut table, Key::Space, Phase::Released);
    assert!(matches!(
        message,
        Some(WidgetMessage::TableSorted {
            sort: TableSort {
                column: ColumnKey(3),
                direction: SortDirection::Ascending
            },
            ..
        })
    ));
    assert_eq!(table.model.display_index(RowKey(0)), Some(1));
    assert!(press(&mut table, Key::ZoomIn).0);
    assert_eq!(table.model.columns()[2].width, 44);
    assert!(!press(&mut table, Key::ZoomIn).0);
    assert!(press(&mut table, Key::ZoomOut).0);
    assert_eq!(table.model.columns()[2].width, 36);
    assert!(table.model.is_source_selected(0));
    assert_eq!(table.cursor, Some(RowKey(0)));
    assert_eq!(press(&mut table, Key::Down), (true, None));
    assert!(matches!(
        press(&mut table, Key::Up).1,
        Some(WidgetMessage::TableSelected { row: RowKey(1), .. })
    ));
}
