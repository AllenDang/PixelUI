use pixelui::{
    layout::LogicalSize,
    scene::{NodeId, NodeSpec, RectPx, Rgba, Scene},
    widgets::{
        ColumnKey, GridItem, List, ListRow, OutlineAction, OutlineItem, OutlineModel, OutlineView,
        RowKey, SortDirection, TableColumn, TableModel, TableOrdering, TableRow, TableSort,
        TableView, Theme, VirtualGrid, Widget, WidgetError, Widgets,
    },
};
use std::error::Error;

const VIEWPORT: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 320,
    bottom: 240,
};

fn bind(scene: &mut Scene, widgets: &mut Widgets, widget: Widget) -> Result<NodeId, WidgetError> {
    let node = scene.insert(NodeSpec {
        parent: None,
        bounds: VIEWPORT,
        fill: Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
        visible: true,
        hit_testable: true,
        focusable: true,
    })?;
    widgets.bind_managed(scene, node, widget)?;
    Ok(node)
}

fn row(key: RowKey, name: &str) -> TableRow {
    TableRow {
        key,
        cells: vec![name.into()],
    }
}

fn exercise() -> Result<(), Box<dyn Error>> {
    let (a, b) = (RowKey(10), RowKey(20));
    let name = ColumnKey(1);
    let mut scene = Scene::new(VIEWPORT)?;
    let mut widgets = Widgets::new(Theme::default())?;
    let column = TableColumn {
        key: name,
        label: "File".into(),
        width: 90,
        min_width: 40,
        max_width: 160,
    };
    let mut model = TableModel::new(vec![column], vec![row(a, "File 10"), row(b, "File 2")])?;
    model.set_column_ordering(name, TableOrdering::Natural)?;
    let view = TableView::new(model, 20)?.try_with_stretched_column(name)?;
    let table = bind(&mut scene, &mut widgets, Widget::Table(Box::new(view)))?;
    let list = bind(
        &mut scene,
        &mut widgets,
        Widget::List(List::from_rows(
            20,
            vec![ListRow::item(a, "File 10"), ListRow::item(b, "File 2")],
        )?),
    )?;
    let tile = |key, label: &str| GridItem {
        key,
        label: label.into(),
        swatch: None,
    };
    let grid = VirtualGrid::new(
        LogicalSize {
            width: 80,
            height: 40,
        },
        4,
        vec![tile(a, "File 10"), tile(b, "File 2")],
    )?;
    let grid = bind(
        &mut scene,
        &mut widgets,
        Widget::VirtualGrid(Box::new(grid)),
    )?;
    let leaf = OutlineItem {
        key: b,
        parent: Some(a),
        label: "File 2".into(),
        expanded: false,
    };
    let branch = OutlineItem {
        key: a,
        parent: None,
        label: "Folder".into(),
        expanded: true,
    };
    let outline = OutlineView::new(OutlineModel::new(vec![branch, leaf])?, 20)?;
    let outline = bind(&mut scene, &mut widgets, Widget::Outline(Box::new(outline)))?;

    widgets.set_table_selection(&mut scene, table, Some(b))?;
    widgets.set_list_selection_keys(&mut scene, list, &[b])?;
    widgets.set_grid_selection(&mut scene, grid, Some(b))?;
    widgets.edit_outline(&mut scene, outline, OutlineAction::Select(b))?;
    widgets.set_table_sort(
        &mut scene,
        table,
        Some(TableSort {
            column: name,
            direction: SortDirection::Ascending,
        }),
    )?;
    widgets.replace_table_rows(&mut scene, table, vec![row(a, "File 11"), row(b, "File 3")])?;
    widgets.move_list_row(&mut scene, list, b, Some(a))?;
    widgets.replace_grid_items(
        &mut scene,
        grid,
        vec![tile(b, "File 3"), tile(a, "File 11")],
    )?;
    let model = widgets.table_model(table).unwrap();
    assert_eq!(model.display_index(b), Some(0));
    assert!(model.is_selected(b));
    assert_eq!(widgets.list_selected_keys(list), Some(vec![b]));
    assert_eq!(widgets.grid_selection(grid), Some(b));
    assert_eq!(widgets.outline_model(outline).unwrap().selected(), Some(b));
    widgets.edit_outline(
        &mut scene,
        outline,
        OutlineAction::SetExpanded {
            key: a,
            expanded: false,
        },
    )?;
    assert_eq!(widgets.outline_model(outline).unwrap().selected(), Some(a));
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    exercise()
}

#[test]
fn selection_survives_refresh_and_collapse() {
    exercise().unwrap();
}
