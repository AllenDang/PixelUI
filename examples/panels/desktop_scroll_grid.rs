use super::panel_support::PanelNode;
use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
use pixelui::widgets::{
    GridItem, RowKey, ScrollArea, Theme, VirtualGrid, Widget, WidgetMessage, Widgets,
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
    let cards = (0..4_096)
        .map(|n| GridItem {
            key: RowKey(n),
            label: format!("TILE {n:04}"),
            swatch: Some(Rgba {
                red: (n * 47) as u8,
                green: (n * 19) as u8,
                blue: (n * 31) as u8,
                alpha: 255,
            }),
        })
        .collect();
    widgets.bind(
        scene,
        grid,
        Widget::VirtualGrid(Box::new(VirtualGrid::new(
            LogicalSize {
                width: 88,
                height: 58,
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
            text: "PAN THIS PANEL ON X AND Y".into(),
        },
    )?;
    widgets.bind(
        scene,
        selection,
        Widget::Label {
            text: "4,096 TILES · NO SELECTION".into(),
        },
    )?;
    let rows = [
        leaf(selection, 320, 24),
        leaf(grid, 320, 240),
        leaf(scroll, 320, 80),
    ];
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
                widgets.set_label(scene, selection, format!("SELECTED TILE {:04}", key.0))?;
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
