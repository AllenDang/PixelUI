//! Ordinary responsive workspace, with no service or native adapter feature.

mod ui;
use pixelui::{
    controls::{ControlChange, ControlId},
    desktop::{WidgetWindow, run_interactive_windows},
    input::Shortcut,
    layout::{LayoutNode, MeasuredLayout, SplitPosition, StripAxis},
    scene::{NodeId, Scene},
    widgets::{
        ColumnKey, GroupKind, OutlineItem, OutlineModel, OutlineView, OverlayKind,
        OverlayPlacement, RowKey, Splitter, TableColumn, TableModel, TableOrdering, TableRow,
        TableView, Theme, ToolbarItem, ToolbarSpec, Widget, WidgetError, WidgetMessage, Widgets,
    },
};
use std::error::Error;
use ui::{button, leaf, slot};

const REFRESH: ControlId = ControlId(1);
const SELECT: ControlId = ControlId(2);
const CLEAR: ControlId = ControlId(3);

pub(crate) struct Workspace {
    table: NodeId,
    grip: NodeId,
    status: NodeId,
}

fn rows(spec: &[(u64, &str)]) -> Vec<TableRow> {
    spec.iter()
        .map(|&(key, text)| TableRow {
            key: RowKey(key),
            cells: vec![text.into()],
        })
        .collect()
}

impl Workspace {
    pub(crate) fn event(
        &self,
        message: WidgetMessage,
        scene: &mut Scene,
        widgets: &mut Widgets,
    ) -> Result<(), WidgetError> {
        match message {
            WidgetMessage::Control(event) if event.change == ControlChange::Activated => {
                let result = match event.control {
                    REFRESH => widgets.replace_table_rows(
                        scene,
                        self.table,
                        rows(&[(300, "数量10"), (100, "数量100"), (200, "数量2")]),
                    ),
                    SELECT => widgets.set_table_selection(scene, self.table, Some(RowKey(200))),
                    CLEAR => widgets.set_table_selection(scene, self.table, None),
                    _ => return Ok(()),
                };
                match result {
                    Ok(true) => widgets.set_label(scene, self.status, "Updated".into()),
                    Ok(false) => Ok(()),
                    Err(error) => widgets.set_label(scene, self.status, format!("Table: {error}")),
                }
            }
            WidgetMessage::SplitChanged {
                node,
                leading_basis_points,
            } if node == self.grip => widgets.set_label(
                scene,
                self.status,
                format!("Split {}%", leading_basis_points / 100),
            ),
            _ => Ok(()),
        }
    }
}

fn toolbar(scene: &mut Scene, widgets: &mut Widgets) -> Result<NodeId, Box<dyn Error>> {
    let root = slot(scene, None, true, false)?;
    widgets.bind_managed(
        scene,
        root,
        Widget::Group {
            label: "Commands".into(),
            kind: GroupKind::Toolbar,
        },
    )?;
    let more = slot(scene, Some(root), true, true)?;
    widgets.bind_managed(scene, more, button(ControlId(4), "More"))?;
    let mut sources = Vec::new();
    for (id, label) in [(REFRESH, "Refresh"), (SELECT, "Select"), (CLEAR, "Clear")] {
        let node = slot(scene, Some(root), true, true)?;
        widgets.bind_managed(scene, node, button(id, label))?;
        sources.push((id, node));
    }
    let menu = slot(scene, None, false, false)?;
    widgets.bind_managed(scene, menu, Widget::Overlay(OverlayKind::Menu))?;
    let mut items = Vec::new();
    let mut leaves = Vec::new();
    for (id, source) in sources {
        let overflow = slot(scene, Some(menu), true, true)?;
        widgets.bind_managed(scene, overflow, Widget::CommandItem { id })?;
        items.push(ToolbarItem {
            button: source,
            overflow,
            width: 100,
        });
        leaves.push(leaf(overflow, 140, 26));
    }
    let menu_layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &leaves,
        gap: 0,
    })?;
    widgets.layout_overlay(scene, menu, OverlayPlacement::Anchor(more), menu_layout)?;
    widgets.bind_menu_button(scene, more, menu)?;
    widgets.bind_toolbar(
        scene,
        ToolbarSpec {
            root,
            more,
            items,
            more_width: 72,
            menu_width: 140,
            row_height: 26,
        },
    )?;
    widgets.bind_shortcut(REFRESH, Shortcut::new('r', false).unwrap())?;
    Ok(root)
}

pub(crate) fn build() -> Result<(WidgetWindow, Workspace), Box<dyn Error>> {
    let mut scene = ui::empty_scene()?;
    let theme = Theme::default();
    let mut widgets = Widgets::new(theme)?;
    let status = slot(&mut scene, None, true, false)?;
    widgets.bind_managed(
        &scene,
        status,
        Widget::Label {
            text: "Workspace".into(),
        },
    )?;
    let split_root = slot(&mut scene, None, true, false)?;
    let outline = slot(&mut scene, Some(split_root), true, true)?;
    let grip = slot(&mut scene, Some(split_root), true, true)?;
    let table = slot(&mut scene, Some(split_root), true, true)?;
    let model = OutlineModel::new(vec![OutlineItem {
        key: RowKey(1),
        parent: None,
        label: "Inventory".into(),
        expanded: false,
    }])?;
    widgets.bind_managed(
        &scene,
        outline,
        Widget::Outline(Box::new(OutlineView::new(model, 24)?)),
    )?;
    let column = ColumnKey(1);
    let mut model = TableModel::new(
        vec![TableColumn {
            key: column,
            label: "Quantity".into(),
            width: 120,
            min_width: 60,
            max_width: 640,
        }],
        rows(&[(200, "数量2"), (100, "数量10")]),
    )?;
    model.set_column_ordering(column, TableOrdering::Natural)?;
    let view = TableView::new(model, 26)?.try_with_stretched_column(column)?;
    widgets.bind_managed(&scene, table, Widget::Table(Box::new(view)))?;
    let bar = toolbar(&mut scene, &mut widgets)?;
    let position = SplitPosition::new(3300)?;
    let split_leaves = [
        leaf(outline, 120, 200),
        leaf(grip, 8, 200),
        leaf(table, 210, 200),
    ];
    let region = [
        leaf(split_root, 338, 200),
        LayoutNode::Split {
            axis: StripAxis::Horizontal,
            children: &split_leaves,
            position: &position,
            minimum: [76, 100],
        },
    ];
    let outer = [
        leaf(bar, 320, 30),
        leaf(status, 320, 22),
        LayoutNode::Layer { children: &region },
    ];
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Vertical,
        children: &outer,
        stretch_child: 2,
        gap: 4,
    })?;
    widgets.bind_managed(
        &scene,
        grip,
        Widget::Splitter(Splitter::for_layout(split_root, grip, &layout)?),
    )?;
    Ok((
        ui::window("Inventory", theme, scene, widgets, layout),
        Workspace {
            table,
            grip,
            status,
        },
    ))
}

pub(crate) fn main() -> Result<(), Box<dyn Error>> {
    let (window, app) = build()?;
    run_interactive_windows(vec![window], move |message, scene, widgets| {
        app.event(message, scene, widgets)
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pixelui::{
        controls::ControlAction,
        layout::{LogicalSize, Scale},
        widgets::{SortDirection, TableSort},
    };

    #[test]
    fn workspace_refresh_retains_identity_and_split_geometry_scales() {
        let (mut window, app) = build().unwrap();
        window.validate().unwrap();
        let layout = window.view.layout.as_ref().unwrap();
        let area = |width| {
            layout
                .arrange(
                    LogicalSize { width, height: 310 },
                    Scale::new(1.25).unwrap(),
                )
                .unwrap()
        };
        let wide = area(480);
        let narrow = area(260);
        let pane = |places: &[pixelui::layout::Placement]| {
            places.iter().find(|p| p.node == app.table).unwrap().bounds
        };
        assert!(pane(&wide).right > pane(&narrow).right);
        for p in wide {
            window.view.scene.set_bounds(p.node, p.bounds).unwrap();
        }
        let scene = &mut window.view.scene;
        let widgets = &mut window.widgets;
        widgets
            .set_table_selection(scene, app.table, Some(RowKey(200)))
            .unwrap();
        let sort = TableSort {
            column: ColumnKey(1),
            direction: SortDirection::Ascending,
        };
        widgets
            .set_table_sort(scene, app.table, Some(sort))
            .unwrap();
        let refresh = widgets
            .perform(scene, REFRESH, ControlAction::Activate)
            .unwrap();
        app.event(WidgetMessage::Control(refresh), scene, widgets)
            .unwrap();
        assert!(scene.contains_node(app.table));
        let table = widgets.table_model(app.table).unwrap();
        assert!(table.is_selected(RowKey(200)));
        assert_eq!(table.sort(), Some(sort));
        assert_eq!(
            table.visible_rows(0..3).map(|r| r.key).collect::<Vec<_>>(),
            [RowKey(200), RowKey(300), RowKey(100)]
        );
    }
}
