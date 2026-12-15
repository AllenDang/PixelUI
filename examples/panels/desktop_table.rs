use super::panel_support::PanelNode;
use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
use pixelui::widgets::{
    ColumnKey, LabelFormat, LabelLayout, LabelOverflow, RowKey, TableColumn, TableModel, TableRow,
    TableView, TextRole, Theme, Widget, WidgetMessage, Widgets,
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
    let widths = if root.is_some() {
        [77, 52, 62]
    } else {
        [160, 130, 95]
    };
    let columns = ["Name", "Kind", "Group"]
        .into_iter()
        .zip(widths)
        .enumerate()
        .map(|(index, (name, width))| TableColumn {
            key: ColumnKey(index as u32),
            label: name.into(),
            width,
            min_width: 48,
            max_width: if root.is_some() { 2048 } else { 300 },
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
            text: if root.is_some() {
                "Enter: headers · Space: sort · ± resize"
            } else {
                "Enter: headers | Space: sort | +/-: width"
            }
            .into(),
        },
    )?;
    let mut view = TableView::new(model, 23)?;
    if root.is_some() {
        view = view.with_stretched_column(ColumnKey(0));
    }
    widgets.bind(scene, table, Widget::Table(Box::new(view)))?;
    if root.is_some() {
        widgets.set_text_role(scene, header, TextRole::Hint)?;
        widgets.set_text_role(scene, table, TextRole::Body)?;
        widgets.format_label(
            scene,
            header,
            LabelFormat {
                layout: LabelLayout {
                    overflow: LabelOverflow::Wrap,
                    ..LabelLayout::default()
                },
                icon: None,
            },
        )?;
    }
    let width = if root.is_some() { 402 } else { 440 };
    let hint_height = if root.is_some() { 34 } else { 29 };
    let children = [
        (header, hint_height),
        (table, if root.is_some() { 140 } else { 260 }),
    ]
    .map(|(node, height)| LayoutNode::Leaf {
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
