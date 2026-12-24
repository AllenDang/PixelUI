use super::panel_support::PanelNode;
use pixelui::controls::{ControlChange, ControlId, ControlKind, ControlSpec};
use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::raster::{ExtentPx, Pixel};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene, SceneError};
use pixelui::widgets::{
    Image, List, OverlayKind, OverlayPlacement, PixelCanvas, TextRole, Theme, Widget, WidgetError,
    WidgetMessage, Widgets,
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
                "pixelui — Cinder Desk",
                [896, 512],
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
    let empty = rect(0, 0, 0, 0);
    let compact = root.is_some();
    let theme = Theme::default();
    let brand = caption(
        scene,
        widgets,
        root,
        if compact {
            "Lantern"
        } else {
            "PIXELUI  /  CINDER DESK"
        },
        theme.pressed,
    )?;
    let menu_button = node(scene, root, empty, true, true)?;
    widgets.bind(scene, menu_button, button(1, "MENU  >"))?;
    let canvas = node(scene, root, empty, true, true)?;
    widgets.bind(
        scene,
        canvas,
        Widget::PixelCanvas(if compact {
            PixelCanvas::centered(lantern()?, 7)?.with_scaled_initial_zoom()
        } else {
            PixelCanvas::centered(lantern()?, 16)?
        }),
    )?;
    let shelf = caption(
        scene,
        widgets,
        root,
        if compact { "ASSETS" } else { "ASSET SHELF" },
        theme.pressed,
    )?;
    let list = node(scene, root, empty, true, true)?;
    let assets = [
        "LANTERN", "EMBER", "GLASS", "HANDLE", "SHADE", "火光", "紋様", "빛",
    ];
    let rows = (0..64)
        .map(|i| format!("{:02}  {}", i + 1, assets[i % assets.len()]))
        .collect();
    widgets.bind(
        scene,
        list,
        Widget::List(List::new(if compact { 22 } else { 20 }, rows)?),
    )?;
    let swatch = node(scene, root, empty, true, false)?;
    let colors = palette();
    let mut swatches = Vec::with_capacity(16);
    swatches.extend(colors);
    swatches.extend(colors.into_iter().rev());
    widgets.bind(
        scene,
        swatch,
        Widget::Image(Image::new(
            ExtentPx {
                width: 8,
                height: 2,
            },
            swatches,
        )?),
    )?;
    let status = caption(
        scene,
        widgets,
        root,
        if compact {
            "Click to pick color"
        } else {
            "DRAG: PAN   WHEEL: ZOOM"
        },
        theme.pressed,
    )?;
    let engine = caption(
        scene,
        widgets,
        root,
        if compact { "NEAREST" } else { "CPU / NEAREST" },
        theme.pressed,
    )?;
    if compact {
        widgets.set_text_role(scene, brand, TextRole::Heading)?;
        widgets.set_text_role(scene, list, TextRole::Body)?;
        for node in [status, engine] {
            widgets.set_text_role(scene, node, TextRole::Hint)?;
        }
    }

    let menu = node(scene, None, rect(14, 36, 190, 102), false, false)?;
    let popup = node(scene, None, rect(14, 36, 190, 74), false, false)?;
    let dialog = node(scene, None, rect(14, 36, 190, 74), false, false)?;
    widgets.bind(scene, menu, Widget::Overlay(OverlayKind::Menu))?;
    widgets.bind(scene, popup, Widget::Overlay(OverlayKind::Popup))?;
    widgets.bind(scene, dialog, Widget::Overlay(OverlayKind::Dialog))?;
    let mut overlay_rows = [Vec::new(), Vec::new(), Vec::new()];
    for (group, parent, y, id, label) in [
        (0, menu, 42, 2, "OPEN DIALOG"),
        (0, menu, 72, 3, "OPEN POPUP"),
        (1, popup, 42, 4, "DISMISS POPUP"),
        (2, dialog, 42, 5, "CLOSE DIALOG"),
    ] {
        let child = node(scene, Some(parent), rect(20, y, 184, y + 26), true, true)?;
        widgets.bind(scene, child, button(id, label))?;
        overlay_rows[group].push(leaf(child, 164, 26));
    }
    if compact {
        for ((overlay, placement), rows) in [
            (menu, OverlayPlacement::Anchor(menu_button)),
            (popup, OverlayPlacement::Anchor(menu_button)),
            (dialog, OverlayPlacement::Center),
        ]
        .into_iter()
        .zip(&overlay_rows)
        {
            let layout = MeasuredLayout::measure(&LayoutNode::Column {
                children: rows,
                gap: 3,
            })?;
            widgets.layout_overlay(scene, overlay, placement, layout)?;
        }
    }

    let [total, drawing, side, height, listing] = if compact {
        // Keep the asset shelf readable at the narrowest Gallery width. The
        // strips assign the extra width and height to the actual canvas/list.
        [252, 143, 106, 152, 94]
    } else {
        [896, 717, 176, 456, 400]
    };
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Vertical,
        stretch_child: 1,
        gap: 3,
        children: &[
            LayoutNode::Strip {
                axis: StripAxis::Horizontal,
                stretch_child: 1,
                gap: 3,
                children: &[leaf(menu_button, 101, 28), leaf(brand, total - 104, 28)],
            },
            LayoutNode::Strip {
                axis: StripAxis::Horizontal,
                stretch_child: 0,
                gap: 3,
                children: &[
                    leaf(canvas, drawing, height),
                    LayoutNode::Strip {
                        axis: StripAxis::Vertical,
                        stretch_child: 1,
                        gap: 3,
                        children: &[
                            leaf(shelf, side, 24),
                            leaf(list, side, listing),
                            leaf(swatch, side, 26),
                        ],
                    },
                ],
            },
            LayoutNode::Strip {
                axis: StripAxis::Horizontal,
                stretch_child: 0,
                gap: 3,
                children: &[leaf(status, drawing, 22), leaf(engine, side, 22)],
            },
        ],
    })?;
    Ok((
        layout,
        Box::new(move |event, scene, widgets| {
            if let WidgetMessage::CanvasPicked { texel, .. } = event {
                widgets.set_label(
                    scene,
                    status,
                    if compact {
                        format!("Texel {},{}", texel.x, texel.y)
                    } else {
                        format!("PICKED {},{} · DRAG: PAN · WHEEL: ZOOM", texel.x, texel.y)
                    },
                )?;
            }
            if let WidgetMessage::Control(event) = event
                && event.change == ControlChange::Activated
            {
                match event.control {
                    ControlId(7001) => widgets.open_overlay(scene, menu)?,
                    ControlId(7002) => {
                        widgets.close_overlay(scene, menu)?;
                        widgets.open_overlay(scene, dialog)?;
                    }
                    ControlId(7003) => {
                        widgets.close_overlay(scene, menu)?;
                        widgets.open_overlay(scene, popup)?;
                    }
                    ControlId(7004) => widgets.close_overlay(scene, popup)?,
                    ControlId(7005) => widgets.close_overlay(scene, dialog)?,
                    _ => {}
                }
            }
            Ok(())
        }),
    ))
}

pub(super) fn lantern() -> Result<Image, WidgetError> {
    // Original artwork. One character represents one texel, never a font glyph.
    let rows = [
        "...+...................",
        ".....+...####..........",
        "........#oooo#.........",
        ".......#o#..#o#....+...",
        ".......#o#..#o#........",
        "......##o####o##.......",
        ".....#ooooooocc#.......",
        "....################...",
        "....#cGppppppppGoc#....",
        "....#cGpaapappGocc#....",
        "....#cGpaFFaapGocc#....",
        "....#cGpaFFFapGocc#....",
        "....#cGppFFFppGocc#....",
        "....#cGpppapppGocc#....",
        "....#cGGGGGGGGGocc#....",
        "....################...",
        ".....#ooooooooocc#.....",
        "......############..+..",
        "...+...................",
    ];
    let [outline, bronze, ash, glass, flame, gold, pearl, lens] = palette();
    let pixels = rows
        .iter()
        .flat_map(|row| row.bytes())
        .map(|symbol| match symbol {
            b'#' => outline,
            b'o' => bronze,
            b'c' => ash,
            b'p' => glass,
            b'a' => flame,
            b'G' => gold,
            b'F' | b'+' => pearl,
            _ => lens,
        })
        .collect();
    Image::new(
        ExtentPx {
            width: rows[0].len() as u32,
            height: rows.len() as u32,
        },
        pixels,
    )
}

fn palette() -> [Pixel; 8] {
    [
        px(45, 29, 45),
        px(178, 94, 84),
        px(114, 65, 87),
        px(241, 176, 101),
        px(255, 205, 129),
        px(227, 134, 96),
        px(255, 242, 189),
        Pixel::TRANSPARENT,
    ]
}

fn caption(
    scene: &mut Scene,
    widgets: &mut Widgets,
    root: Option<NodeId>,
    text: &str,
    fill: Rgba,
) -> Result<NodeId, Box<dyn std::error::Error>> {
    let node = scene.panel_node(root, rect(0, 0, 0, 0), [true, false, false], fill)?;
    widgets.bind(scene, node, Widget::Label { text: text.into() })?;
    Ok(node)
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RectPx {
    RectPx {
        left,
        top,
        right,
        bottom,
    }
}

fn node(
    scene: &mut Scene,
    parent: Option<NodeId>,
    bounds: RectPx,
    visible: bool,
    interactive: bool,
) -> Result<NodeId, SceneError> {
    scene.panel_node(
        parent,
        bounds,
        [visible, interactive, interactive],
        Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
    )
}

fn button(id: u32, label: &str) -> Widget {
    Widget::Control {
        id: ControlId(7000 + id),
        spec: ControlSpec {
            enabled: true,
            kind: ControlKind::Button(pixelui::controls::ButtonStyle::Secondary),
        },
        label: label.into(),
        skin: None,
    }
}

fn px(red: u8, green: u8, blue: u8) -> Pixel {
    Pixel::from_straight(Rgba {
        red,
        green,
        blue,
        alpha: 255,
    })
}

fn leaf(node: NodeId, width: u32, height: u32) -> LayoutNode<'static> {
    LayoutNode::Leaf {
        node,
        preferred: LogicalSize { width, height },
    }
}
