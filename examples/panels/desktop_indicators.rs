use super::panel_support::PanelNode;
use pixelui::controls::{
    ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec, RadioGroup, SteppedValue,
};
use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
#[cfg(feature = "text-widgets")]
use pixelui::widgets::NumberInputSpec;
use pixelui::widgets::{
    DropdownSpec, Icon, IconStyle, LabelAlign, LabelFormat, LabelLayout, LabelOverflow,
    OverlayKind, Progress, StatusKind, TextRole, Theme, Widget, WidgetMessage, Widgets,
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
                "PixelUI — Indicators",
                [240, 289],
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
    let theme = Theme::default();
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let compact = root.is_some();
    let headline = make_node(scene, root, bounds, false)?;
    widgets.bind(
        scene,
        headline,
        Widget::Label {
            text: if compact {
                "Values and status"
            } else {
                "DESKTOP CONTROLS AND PROGRESS INDICATORS"
            }
            .into(),
        },
    )?;
    // Original app artwork, specified directly in Rust instead of an image asset.
    let spark = Icon::from_pattern(&[
        ".....#.....",
        ".....#.....",
        ".....#.....",
        "....###....",
        "...#####...",
        "###########",
        "...#####...",
        "....###....",
        ".....#.....",
        ".....#.....",
        ".....#.....",
    ])
    .expect("valid icon pattern");
    widgets.set_icon(
        scene,
        headline,
        Some(IconStyle {
            icon: spark,
            side: 16,
            tint: Some(theme.accent),
        }),
    )?;
    widgets.format_label(
        scene,
        headline,
        LabelFormat {
            layout: LabelLayout {
                align: LabelAlign::Center,
                overflow: LabelOverflow::Wrap,
            },
            icon: None,
        },
    )?;
    let amount = ControlId(1001);
    let loading = ControlId(1002);
    let stepper = make_node(scene, root, bounds, true)?;
    let toggle = make_node(scene, root, bounds, true)?;
    let progress = make_node(scene, root, bounds, false)?;
    let spinner = make_node(scene, root, bounds, false)?;
    widgets.bind(
        scene,
        spinner,
        Widget::Spinner {
            label: "Loading".into(),
        },
    )?;
    let status = make_node(scene, root, bounds, false)?;
    widgets.bind(
        scene,
        status,
        Widget::Status {
            label: if compact {
                "Large disabled"
            } else {
                "Large size unavailable"
            }
            .into(),
            kind: StatusKind::Warning,
        },
    )?;
    let rule = make_node(scene, root, bounds, false)?;
    widgets.bind(scene, rule, Widget::Separator)?;
    scene.set_visible(spinner, false)?;
    widgets.bind(
        scene,
        stepper,
        Widget::Control {
            id: amount,
            spec: ControlSpec {
                enabled: true,
                kind: ControlKind::Stepper(SteppedValue {
                    min: 0,
                    max: 100,
                    step: 5,
                    value: 35,
                }),
            },
            label: String::from("Amount"),
            skin: None,
        },
    )?;
    widgets.bind(
        scene,
        toggle,
        Widget::Control {
            id: loading,
            spec: ControlSpec {
                enabled: true,
                kind: ControlKind::Toggle { checked: false },
            },
            label: if compact {
                "Show loading"
            } else {
                "Show loading indicator"
            }
            .into(),
            skin: None,
        },
    )?;
    widgets.bind(
        scene,
        progress,
        Widget::Progress {
            label: String::from("Completion"),
            value: Progress {
                completed: 35,
                total: 100,
            },
        },
    )?;
    let segment = |(i, label): (usize, &str)| -> Result<_, Box<dyn std::error::Error>> {
        let node = make_node(scene, root, bounds, i != 2)?;
        widgets.bind(
            scene,
            node,
            Widget::Control {
                id: ControlId(1003 + i as u32),
                spec: ControlSpec {
                    enabled: i != 2,
                    kind: ControlKind::Segment {
                        group: RadioGroup(1001),
                        selected: i == 0,
                    },
                },
                label: label.into(),
                skin: None,
            },
        )?;
        Ok(LayoutNode::Leaf {
            node,
            preferred: LogicalSize {
                width: 80,
                height: 32,
            },
        })
    };
    let segments = ["Small", "Medium", "Large"]
        .into_iter()
        .enumerate()
        .map(segment)
        .collect::<Result<Vec<_>, _>>()?;
    let format = ControlId(1006);
    let formats = RadioGroup(1002);
    let picker = make_node(scene, root, bounds, true)?;
    widgets.bind(
        scene,
        picker,
        Widget::Control {
            id: format,
            spec: ControlSpec {
                enabled: true,
                kind: ControlKind::Button(ButtonStyle::Secondary),
            },
            label: "Export format".into(),
            skin: None,
        },
    )?;
    widgets.set_icon(
        scene,
        picker,
        Some(IconStyle {
            icon: Icon::named("export").unwrap(),
            side: 16,
            tint: None,
        }),
    )?;
    let menu = scene.panel_node(
        None,
        bounds,
        [false, true, false],
        Rgba {
            red: 0,
            green: 0,
            blue: 0,
            alpha: 0,
        },
    )?;
    widgets.bind(scene, menu, Widget::Overlay(OverlayKind::Menu))?;
    for (index, label) in ["PNG", "BMP", "WebP"].into_iter().enumerate() {
        let enabled = index != 1;
        let option = scene.panel_node(
            Some(menu),
            bounds,
            [true, enabled, enabled],
            Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        )?;
        widgets.bind(
            scene,
            option,
            Widget::Control {
                id: ControlId(1007 + index as u32),
                spec: ControlSpec {
                    enabled,
                    kind: ControlKind::Radio {
                        group: formats,
                        selected: index == 0,
                    },
                },
                label: label.into(),
                skin: None,
            },
        )?;
        widgets.set_icon(
            scene,
            option,
            Some(IconStyle {
                icon: Icon::named("image").unwrap(),
                side: 14,
                tint: None,
            }),
        )?;
    }
    widgets.bind_dropdown(
        scene,
        DropdownSpec {
            trigger: format,
            menu,
            group: formats,
            row_height: 26,
        },
    )?;
    if compact {
        widgets.set_text_role(scene, headline, TextRole::Hint)?;
    }
    let [
        stepper,
        toggle,
        progress_leaf,
        spinner_leaf,
        status_leaf,
        picker_leaf,
    ] = [stepper, toggle, progress, spinner, status, picker].map(|node| LayoutNode::Leaf {
        node,
        preferred: LogicalSize {
            width: 240,
            height: if compact { 28 } else { 32 },
        },
    });
    let status_layers = [status_leaf, spinner_leaf];
    let mut children = vec![
        LayoutNode::Leaf {
            node: headline,
            preferred: LogicalSize {
                width: 240,
                height: if compact { 24 } else { 36 },
            },
        },
        stepper,
        toggle,
        progress_leaf,
        LayoutNode::Row {
            children: &segments,
            gap: 0,
        },
        picker_leaf,
        LayoutNode::Leaf {
            node: rule,
            preferred: LogicalSize {
                width: 240,
                height: 4,
            },
        },
    ];
    if compact {
        children.push(LayoutNode::Layer {
            children: &status_layers,
        });
        #[cfg(feature = "text-widgets")]
        {
            let stroke = widgets.mount_number_input(
                scene,
                root,
                NumberInputSpec {
                    label: "Stroke width".into(),
                    unit: Some("px · Enter to set".into()),
                    decimals: 2,
                    value: 175,
                    min: 25,
                    max: 2400,
                    step: 25,
                },
            )?;
            children.push(stroke.layout());
        }
    } else {
        children.extend(status_layers);
    }
    if compact {
        let range = widgets.mount_range_slider(
            scene,
            root,
            pixelui::widgets::RangeSliderSpec {
                label: "Export levels".into(),
                min: 0,
                max: 100,
                step: 5,
                min_gap: 12,
                lower: 20,
                upper: 80,
            },
        )?;
        children.push(range.layout());
    }
    let layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &children,
        gap: 3,
    })?;
    Ok((
        layout,
        Box::new(move |event, scene, widgets| {
            if let WidgetMessage::Control(event) = event
                && event.control == amount
                && let ControlChange::Value(value) = event.change
            {
                widgets.set_progress(
                    scene,
                    progress,
                    Progress {
                        completed: value as u32,
                        total: 100,
                    },
                )?;
            }
            if let WidgetMessage::Control(event) = event
                && event.control == loading
                && let ControlChange::Checked(visible) = event.change
            {
                scene
                    .set_visible(spinner, visible)
                    .map_err(pixelui::widgets::WidgetError::Scene)?;
                if compact {
                    scene
                        .set_visible(status, !visible)
                        .map_err(pixelui::widgets::WidgetError::Scene)?;
                }
            }
            Ok(())
        }),
    ))
}

fn make_node(
    scene: &mut Scene,
    root: Option<NodeId>,
    bounds: RectPx,
    interactive: bool,
) -> Result<NodeId, pixelui::scene::SceneError> {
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
}
