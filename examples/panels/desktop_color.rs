use super::panel_support::PanelNode;
use pixelui::controls::{
    ButtonStyle, ControlAction, ControlChange, ControlId, ControlKind, ControlSpec, SteppedValue,
};
use pixelui::desktop::{WidgetWindow, run_interactive_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout};
use pixelui::scene::{NodeId, RectPx, Rgba, Scene};
use pixelui::widgets::{
    ColorChange, ColorChannel, ColorDraft, ColorEdit, TextRole, Theme, Widget, WidgetMessage,
    Widgets,
};

const INITIAL: Rgba = Rgba {
    red: 197,
    green: 93,
    blue: 61,
    alpha: 255,
};
const CHANNELS: [(ControlId, ColorChannel, &str); 4] = [
    (ControlId(3001), ColorChannel::Red, "Red"),
    (ControlId(3002), ColorChannel::Green, "Green"),
    (ControlId(3003), ColorChannel::Blue, "Blue"),
    (ControlId(3004), ColorChannel::Alpha, "Opacity"),
];
const PALETTE: [(ControlId, &str, Rgba); 2] = [
    (ControlId(3005), "Ember", INITIAL),
    (
        ControlId(3006),
        "Mist",
        Rgba {
            red: 150,
            green: 201,
            blue: 255,
            alpha: 128,
        },
    ),
];
const ACCEPT: ControlId = ControlId(3007);
const CANCEL: ControlId = ControlId(3008);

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
                "PixelUI — Color picker",
                [280, 228],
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
    let mut leaf = |widget, width, interactive| -> Result<_, Box<dyn std::error::Error>> {
        let node = scene.panel_node(
            root,
            bounds,
            [true, interactive, interactive],
            Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
        )?;
        widgets.bind(scene, node, widget)?;
        Ok((
            node,
            LayoutNode::Leaf {
                node,
                preferred: LogicalSize {
                    width,
                    height: if root.is_some() { 27 } else { 30 },
                },
            },
        ))
    };
    let (draft, preview) = leaf(
        Widget::Swatch {
            label: "Draft".into(),
            color: INITIAL,
        },
        140,
        false,
    )?;
    let (saved, committed) = leaf(
        Widget::Swatch {
            label: if root.is_some() { "Saved" } else { "Committed" }.into(),
            color: INITIAL,
        },
        140,
        false,
    )?;
    let swatches = [preview, committed];
    let mut rows = vec![LayoutNode::Row {
        children: &swatches,
        gap: 0,
    }];
    for (id, channel, name) in CHANNELS {
        rows.push(
            leaf(
                control(
                    id,
                    name,
                    ControlKind::Slider(SteppedValue {
                        min: 0,
                        max: 255,
                        step: 1,
                        value: i32::from(channel.value(INITIAL)),
                    }),
                ),
                280,
                true,
            )?
            .1,
        );
    }
    let palette = [
        leaf(
            control(
                PALETTE[0].0,
                PALETTE[0].1,
                ControlKind::Button(ButtonStyle::Secondary),
            ),
            140,
            true,
        )?
        .1,
        leaf(
            control(
                PALETTE[1].0,
                PALETTE[1].1,
                ControlKind::Button(ButtonStyle::Secondary),
            ),
            140,
            true,
        )?
        .1,
    ];
    rows.push(LayoutNode::Row {
        children: &palette,
        gap: 0,
    });
    let decisions = [
        leaf(
            control(ACCEPT, "Apply", ControlKind::Button(ButtonStyle::Primary)),
            140,
            true,
        )?
        .1,
        leaf(
            control(
                CANCEL,
                "Cancel",
                ControlKind::Button(ButtonStyle::Secondary),
            ),
            140,
            true,
        )?
        .1,
    ];
    rows.push(LayoutNode::Row {
        children: &decisions,
        gap: 0,
    });
    if root.is_some() {
        widgets.set_text_role(scene, draft, TextRole::Hint)?;
        widgets.set_text_role(scene, saved, TextRole::Hint)?;
    }
    let layout = MeasuredLayout::measure(&LayoutNode::Column {
        children: &rows,
        gap: 3,
    })?;
    let mut color = ColorDraft::new(INITIAL);
    Ok((
        layout,
        Box::new(move |message, scene, widgets| {
            let WidgetMessage::Control(event) = message else {
                return Ok(());
            };
            let edit = match event.change {
                ControlChange::Value(value) => {
                    let Some((_, channel, _)) =
                        CHANNELS.into_iter().find(|&(id, _, _)| id == event.control)
                    else {
                        return Ok(());
                    };
                    let Ok(value) = u8::try_from(value) else {
                        return Ok(());
                    };
                    ColorEdit::SetChannel { channel, value }
                }
                ControlChange::Activated if event.control == ACCEPT => ColorEdit::Commit,
                ControlChange::Activated if event.control == CANCEL => ColorEdit::Cancel,
                ControlChange::Activated => {
                    let Some((_, _, color)) =
                        PALETTE.into_iter().find(|&(id, _, _)| id == event.control)
                    else {
                        return Ok(());
                    };
                    ColorEdit::Pick(color)
                }
                _ => return Ok(()),
            };
            match color.apply(edit) {
                ColorChange::Committed(value) => widgets.set_swatch(scene, saved, value)?,
                ColorChange::Preview(value) | ColorChange::Cancelled(value) => {
                    widgets.set_swatch(scene, draft, value)?;
                    for (id, channel, _) in CHANNELS {
                        widgets.perform(
                            scene,
                            id,
                            ControlAction::SetValue(i32::from(channel.value(value))),
                        )?;
                    }
                }
            }
            Ok(())
        }),
    ))
}

fn control(id: ControlId, name: &str, kind: ControlKind) -> Widget {
    Widget::Control {
        id,
        spec: ControlSpec {
            enabled: true,
            kind,
        },
        label: name.into(),
        skin: None,
    }
}
