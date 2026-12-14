//! Side-by-side layout specimens. They participate in the window's layout,
//! not a fixed-width scroll area, so the same scene really reflows.

use super::{CLEAR, EMPTY, SPACE, WidgetHandler, label, leaf, panel_support::PanelNode};
use pixelui::controls::{ControlChange, ControlId, ControlKind, ControlSpec};
use pixelui::layout::{LayoutNode, SplitPosition, StripAxis};
use pixelui::scene::{NodeId, Rgba, Scene};
use pixelui::widgets::{
    LabelAlign, LabelFormat, LabelLayout, Splitter, Theme, Widget, WidgetError, WidgetMessage,
    Widgets,
};
use std::error::Error;

const FRONT_SWITCH: ControlId = ControlId(10_000);
const WARM: Rgba = Rgba {
    red: 131,
    green: 73,
    blue: 40,
    alpha: 255,
};
const OVERLAY: Rgba = Rgba {
    red: 105,
    green: 77,
    blue: 130,
    alpha: 185,
};
const TITLES: [&str; 7] = [
    "ROW / HORIZONTAL",
    "COLUMN / STACK",
    "STRIP / ONLY FLEX GROWS",
    "GRID / 3 COLS",
    "FLOW / RESIZE TO WRAP",
    "LAYER / SHARED BOUNDS",
    "SPLIT / DRAG DIVIDER",
];

pub(super) struct Lab {
    hint: NodeId,
    titles: Vec<NodeId>,
    row: Vec<LayoutNode<'static>>,
    column: Vec<LayoutNode<'static>>,
    strip: [LayoutNode<'static>; 3],
    grid: Vec<LayoutNode<'static>>,
    flow: Vec<LayoutNode<'static>>,
    layers: [LayoutNode<'static>; 2],
    toggle: NodeId,
    split_bounds: NodeId,
    panes: [LayoutNode<'static>; 3],
    position: SplitPosition,
}

impl Lab {
    pub(super) fn mount(
        scene: &mut Scene,
        widgets: &mut Widgets,
        root: NodeId,
    ) -> Result<(Self, WidgetHandler), Box<dyn Error>> {
        let theme = Theme::default();
        let hint = label(
            scene,
            widgets,
            Some(root),
            "Resize the window. Boxes are Leaf nodes with preferred sizes.",
            theme.pressed,
        )?;
        let titles = TITLES
            .into_iter()
            .map(|title| label(scene, widgets, Some(root), title, theme.pressed))
            .collect::<Result<_, _>>()?;
        let row = tiles(
            scene,
            widgets,
            root,
            theme.surface,
            &[("R1", 42, 30), ("R2", 54, 30), ("R3", 66, 30)],
        )?;
        let column = tiles(
            scene,
            widgets,
            root,
            theme.surface,
            &[("C1", 150, 18), ("C2", 150, 20), ("C3", 150, 24)],
        )?;
        // Make the grow-only middle cell visible even without reading its title.
        let strip = [
            leaf(
                label(scene, widgets, Some(root), "FIX 1", theme.surface)?,
                60,
                30,
            ),
            leaf(label(scene, widgets, Some(root), "FLEX", WARM)?, 96, 30),
            leaf(
                label(scene, widgets, Some(root), "FIX 2", theme.surface)?,
                60,
                30,
            ),
        ];
        let grid = tiles(
            scene,
            widgets,
            root,
            theme.surface,
            &[
                ("G1", 60, 24),
                ("G2", 70, 24),
                ("G3", 60, 24),
                ("G4", 60, 24),
                ("G5", 70, 24),
                ("G6", 60, 24),
            ],
        )?;
        let flow = tiles(
            scene,
            widgets,
            root,
            theme.surface,
            &[
                ("F1", 60, 24),
                ("F2 WIDE", 90, 24),
                ("F3", 60, 24),
                ("F4 WIDE", 100, 24),
                ("F5", 62, 24),
                ("F6 WIDE", 106, 24),
            ],
        )?;

        let back = label(scene, widgets, Some(root), "BACK", WARM)?;
        let front = label(scene, widgets, Some(root), "FRONT", OVERLAY)?;
        widgets.format_label(
            scene,
            front,
            LabelFormat {
                icon: None,
                layout: LabelLayout {
                    align: LabelAlign::Right,
                    ..LabelLayout::default()
                },
            },
        )?;
        let toggle = scene.panel_node(Some(root), EMPTY, [true, true, true], CLEAR)?;
        widgets.bind(
            scene,
            toggle,
            Widget::Control {
                id: FRONT_SWITCH,
                label: "Show front layer".into(),
                skin: None,
                spec: ControlSpec {
                    enabled: true,
                    kind: ControlKind::Toggle { checked: true },
                },
            },
        )?;

        let split_bounds = scene.panel_node(Some(root), EMPTY, [true, false, false], CLEAR)?;
        let left_pane = label(
            scene,
            widgets,
            Some(split_bounds),
            "LEFT PANE",
            theme.surface,
        )?;
        let divider = scene.panel_node(Some(split_bounds), EMPTY, [true, true, true], CLEAR)?;
        let right_pane = label(scene, widgets, Some(split_bounds), "RIGHT PANE", WARM)?;
        let position = SplitPosition::new(5_800)?;
        widgets.bind(
            scene,
            divider,
            Widget::Splitter(Splitter::new(
                split_bounds,
                StripAxis::Horizontal,
                position.clone(),
            )),
        )?;
        let lab = Self {
            hint,
            titles,
            row,
            column,
            strip,
            grid,
            flow,
            layers: [leaf(back, 220, 43), leaf(front, 220, 43)],
            toggle,
            split_bounds,
            panes: [
                leaf(left_pane, 152, 68),
                leaf(divider, 11, 68),
                leaf(right_pane, 120, 68),
            ],
            position,
        };
        let handler: WidgetHandler = Box::new(move |message, scene, _| {
            if let WidgetMessage::Control(event) = message
                && event.control == FRONT_SWITCH
                && let ControlChange::Checked(visible) = event.change
            {
                scene
                    .set_visible(front, visible)
                    .map_err(WidgetError::Scene)?;
            }
            Ok(())
        });
        Ok((lab, handler))
    }

    // Compose the live specimens while their child slices are in scope. The
    // result is measured into the same arena as the rest of the Gallery.
    pub(super) fn with_layout<R>(&self, measure: impl FnOnce(LayoutNode<'_>) -> R) -> R {
        let title = |n: usize| leaf(self.titles[n], 0, 23);
        let row_demo = [title(0), row(&self.row, 4)];
        let column_demo = [
            title(1),
            LayoutNode::Column {
                children: &self.column,
                gap: 4,
            },
        ];
        let strip_demo = [
            title(2),
            LayoutNode::Strip {
                axis: StripAxis::Horizontal,
                children: &self.strip,
                stretch_child: 1,
                gap: 4,
            },
        ];
        let grid_demo = [
            title(3),
            LayoutNode::Grid {
                columns: 3,
                children: &self.grid,
                gap: 4,
            },
        ];
        let flow_demo = [
            title(4),
            LayoutNode::Flow {
                children: &self.flow,
                column_gap: 4,
                row_gap: 4,
            },
        ];
        let layer_demo = [
            title(5),
            LayoutNode::Layer {
                children: &self.layers,
            },
            leaf(self.toggle, 150, 24),
        ];
        let same_bounds = [
            leaf(self.split_bounds, 0, 0),
            LayoutNode::Split {
                axis: StripAxis::Horizontal,
                children: &self.panes,
                position: &self.position,
                minimum: [56, 56],
            },
        ];
        let split_demo = [
            title(6),
            LayoutNode::Layer {
                children: &same_bounds,
            },
        ];

        let stacks = [card(&row_demo), card(&column_demo), card(&strip_demo)];
        let wrapping = [card(&grid_demo), card(&flow_demo)];
        let interactive = [card(&layer_demo), card(&split_demo)];
        let rows = [
            leaf(self.hint, 0, 24),
            row(&stacks, 8),
            row(&wrapping, 8),
            row(&interactive, 8),
            SPACE,
        ];
        measure(LayoutNode::Strip {
            axis: StripAxis::Vertical,
            children: &rows,
            stretch_child: rows.len() - 1,
            gap: 8,
        })
    }
}

fn tiles(
    scene: &mut Scene,
    widgets: &mut Widgets,
    root: NodeId,
    fill: Rgba,
    specs: &[(&str, u32, u32)],
) -> Result<Vec<LayoutNode<'static>>, WidgetError> {
    specs
        .iter()
        .map(|&(name, width, height)| {
            Ok(leaf(
                label(scene, widgets, Some(root), name, fill)?,
                width,
                height,
            ))
        })
        .collect()
}

fn row<'a>(children: &'a [LayoutNode<'a>], gap: u32) -> LayoutNode<'a> {
    LayoutNode::Row { children, gap }
}

fn card<'a>(children: &'a [LayoutNode<'a>]) -> LayoutNode<'a> {
    LayoutNode::Strip {
        axis: StripAxis::Vertical,
        children,
        stretch_child: 1,
        gap: 3,
    }
}
