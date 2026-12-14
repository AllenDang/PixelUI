use super::panel_support::PanelNode;
use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
use pixelui::widgets::{
    ColumnKey, RowKey, TableColumn, TableModel, TableRow, TableView, Theme, Widget, WidgetMessage,
    Widgets,
};

pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (window, handler) = build()?;
    run_interactive_windows(vec![window], handler)?;
    Ok(())
}

type DemoHandler = Box<
    dyn FnMut(
        pixelui::widgets::WidgetMessage,
        &mut Scene,
        &mut Widgets,
    ) -> Result<(), pixelui::widgets::WidgetError>,
>;

pub fn build() -> Result<(WidgetWindow, DemoHandler), Box<dyn std::error::Error>> {
    let theme = Theme::default();
    let (mut scene, mut widgets) = super::panel_support::setup(theme)?;
    let (layout, handler) = mount(&mut scene, &mut widgets, None)?;
    Ok((
        WidgetWindow {
            view: super::panel_support::view(
                "PixelUI — Table",
                [440, 291],
                scene,
                layout,
                theme.workspace,
            ),
            widgets,
        },
        handler,
    ))
}

pub fn mount(
    scene: &mut Scene,
    widgets: &mut Widgets,
    root: Option<NodeId>,
) -> Result<(MeasuredLayout, DemoHandler), Box<dyn std::error::Error>> {
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut make_node = |interactive| {
        scene.panel_node(
            root,
            bounds,
            [true, interactive, interactive],
            Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        )
    };
    let header = make_node(false)?;
    let table = make_node(true)?;
    let columns = [("Name", 160), ("Kind", 130), ("Group", 95)]
        .into_iter()
        .enumerate()
        .map(|(index, (name, width))| TableColumn {
            key: ColumnKey(index as u32),
            label: name.into(),
            width,
            min_width: 55,
            max_width: 300,
        })
        .collect();
    let rows = (0..2048)
        .map(|n| TableRow {
            key: RowKey(n),
            cells: vec![
                format!("Entry {:04}", 2048 - n),
                if n % 3 == 0 {
                    "Draft".into()
                } else {
                    "Asset".into()
                },
                format!("Group {}", n % 8),
            ],
        })
        .collect();
    let model = TableModel::new(columns, rows)?;
    widgets.bind(
        scene,
        header,
        Widget::Label {
            text: "Enter: headers | Space: sort | +/-: width".into(),
        },
    )?;
    widgets.bind(
        scene,
        table,
        Widget::Table(Box::new(TableView::new(model, 23)?)),
    )?;
    let width = if root.is_some() { 402 } else { 440 };
    let children = [(header, 29), (table, 260)].map(|(node, height)| LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    });
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Vertical,
        stretch_child: 1,
        gap: 2,
        children: &children,
    })?;
    Ok((
        layout,
        Box::new(move |event, scene, widgets| {
            match event {
                WidgetMessage::TableSelected { node, row } if node == table => {
                    widgets.set_label(scene, header, format!("Selected row key {}", row.0))?;
                }
                WidgetMessage::TableSorted { node, sort } if node == table => {
                    widgets.set_label(
                        scene,
                        header,
                        format!("Column {} · {:?}", sort.column.0 + 1, sort.direction),
                    )?;
                }
                _ => {}
            }
            Ok(())
        }),
    ))
}
