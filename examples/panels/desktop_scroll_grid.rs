use super::panel_support::PanelNode;
use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
use pixelui::widgets::{
    GridItem, RowKey, ScrollArea, TextRole, Theme, VirtualGrid, Widget, WidgetMessage, Widgets,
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
                "PixelUI Scroll and Grid",
                [420, 378],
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
    let compact = root.is_some();
    let mut node = |parent: Option<NodeId>, input| {
        scene.panel_node(
            parent.or(root),
            bounds,
            [true, input, input],
            Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        )
    };
    let grid = node(None, true)?;
    let scroll = node(None, true)?;
    let clip = node(Some(scroll), false)?;
    let content = node(Some(clip), false)?;
    let remaining = node(Some(clip), false)?;
    let selection = node(None, false)?;
    let scroll_caption = node(None, false)?;
    let palette = [
        (115, 95, 122),
        (131, 104, 112),
        (117, 113, 99),
        (94, 112, 124),
        (132, 109, 94),
        (103, 116, 107),
    ];
    let cards = (0..4_096)
        .map(|n| {
            let (red, green, blue) = if compact {
                palette[(n * 5 / 2) as usize % palette.len()]
            } else {
                ((n * 47) as u8, (n * 19) as u8, (n * 31) as u8)
            };
            GridItem {
                key: RowKey(n),
                label: if compact {
                    format!("Tile {n:04}")
                } else {
                    format!("TILE {n:04}")
                },
                swatch: Some(Rgba {
                    red,
                    green,
                    blue,
                    alpha: 255,
                }),
            }
        })
        .collect();
    widgets.bind(
        scene,
        grid,
        Widget::VirtualGrid(Box::new(VirtualGrid::new(
            LogicalSize {
                width: if compact { 83 } else { 88 },
                height: if compact { 47 } else { 58 },
            },
            5,
            cards,
        )?)),
    )?;
    let inner = MeasuredLayout::measure(&LayoutNode::Column {
        children: &[leaf(content, 520, 34), leaf(remaining, 520, 406)],
        gap: 0,
    })?;
    widgets.bind(
        scene,
        scroll,
        Widget::ScrollArea(Box::new(ScrollArea::new(clip, inner))),
    )?;
    widgets.bind(
        scene,
        content,
        Widget::Label {
            text: if compact {
                "Origin (0, 0)                Midpoint                 Right edge"
            } else {
                "PAN THIS PANEL ON X AND Y"
            }
            .into(),
        },
    )?;
    widgets.bind(
        scene,
        selection,
        Widget::Label {
            text: if compact {
                "4,096 tiles · No selection"
            } else {
                "4,096 TILES · NO SELECTION"
            }
            .into(),
        },
    )?;
    if compact {
        widgets.bind(
            scene,
            scroll_caption,
            Widget::Label {
                text: "2D scroll · Drag bars".into(),
            },
        )?;
        widgets.bind(
            scene,
            remaining,
            Widget::Label {
                text: "Below the fold · Y 240".into(),
            },
        )?;
        for node in [scroll_caption, content, remaining, selection] {
            widgets.set_text_role(scene, node, TextRole::Hint)?;
        }
        widgets.set_text_role(scene, grid, TextRole::Body)?;
    }
    let mut rows = vec![
        leaf(selection, 320, 24),
        leaf(grid, 320, if compact { 106 } else { 240 }),
    ];
    if compact {
        rows.push(leaf(scroll_caption, 320, 19));
    }
    rows.push(leaf(scroll, 320, if compact { 50 } else { 80 }));
    let layout = MeasuredLayout::measure(&if root.is_some() {
        LayoutNode::Strip {
            axis: StripAxis::Vertical,
            stretch_child: 1,
            children: &rows,
            gap: 6,
        }
    } else {
        LayoutNode::Column {
            children: &rows,
            gap: 6,
        }
    })?;
    Ok((
        layout,
        Box::new(move |message, scene, widgets| {
            if let WidgetMessage::GridSelected { key, .. } = message {
                let text = if compact {
                    format!("Selected tile {:04}", key.0)
                } else {
                    format!("SELECTED TILE {:04}", key.0)
                };
                widgets.set_label(scene, selection, text)?;
            }
            Ok(())
        }),
    ))
}

fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}
