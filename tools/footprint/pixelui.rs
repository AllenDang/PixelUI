//! PixelUI fixture built by the unpublished integration-tools package.

mod workload;

use std::error::Error;

use pixelui::{
    WindowOptions,
    controls::{ButtonStyle, ControlChange, ControlId, ControlKind, ControlSpec},
    desktop::{
        SceneWindow, UiEvent, UiSendError, WidgetWindow, run_interactive_windows_with_messages,
        run_scene_windows,
    },
    raster::Rgb,
    scene::{NodeSpec, RectPx, Rgba, Scene},
    text::TextOptions,
    widgets::{TextField, Theme, Widget, WidgetError, WidgetMessage, Widgets},
};
use workload::{Case, HEIGHT, INPUT, LABEL, WIDTH};

const COUNTER: ControlId = ControlId(1);

fn view() -> Result<SceneWindow, Box<dyn Error>> {
    Ok(SceneWindow {
        options: WindowOptions {
            title: "PixelUI footprint".into(),
            width: WIDTH,
            height: HEIGHT,
        },
        scene: Scene::new(RectPx {
            left: 0,
            top: 0,
            right: (WIDTH * 2) as i32,
            bottom: (HEIGHT * 2) as i32,
        })?,
        layout: None,
        background: Rgb {
            red: 250,
            green: 250,
            blue: 250,
        },
    })
}

fn main() -> Result<(), Box<dyn Error>> {
    let case = Case::from_args()?;
    let mut view = view()?;
    if case == Case::Blank {
        return Ok(run_scene_windows(vec![view])?);
    }

    let mut widgets = Widgets::new(Theme {
        pixel_text: false,
        font_size: 14,
        text: Rgba {
            red: 25,
            green: 25,
            blue: 25,
            alpha: 255,
        },
        surface: Rgba {
            red: 240,
            green: 240,
            blue: 240,
            alpha: 255,
        },
        ..Theme::default()
    })?;
    let mut bind = |widget, interactive, top, height, width| {
        // The sampler requires an 800×600 window at exactly 2×. The fixture can use fixed bounds.
        let node = view.scene.insert(NodeSpec {
            parent: None,
            bounds: RectPx {
                left: 48,
                top: top * 2,
                right: (24 + width) * 2,
                bottom: (top + height) * 2,
            },
            fill: Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            },
            visible: true,
            hit_testable: interactive,
            focusable: interactive,
        })?;
        widgets.bind(&view.scene, node, widget)?;
        Ok::<_, WidgetError>(node)
    };
    bind(Widget::Label { text: LABEL.into() }, false, 24, 24, 220)?;
    let button = bind(
        Widget::Control {
            id: COUNTER,
            label: format!("Count {:06}", 0),
            skin: None,
            spec: ControlSpec {
                enabled: true,
                kind: ControlKind::Button(ButtonStyle::Primary),
            },
        },
        true,
        58,
        32,
        136,
    )?;
    bind(
        Widget::TextField(Box::new(TextField::new(
            TextOptions::default(),
            INPUT.into(),
        )?)),
        true,
        100,
        32,
        240,
    )?;

    let (mut clicks, mut ticks) = (0, 0u64);
    run_interactive_windows_with_messages(
        vec![WidgetWindow { view, widgets }],
        move |event, sender, scene, widgets| {
            match event {
                UiEvent::Ready if case == Case::Redraw => {
                    let sender = sender.clone();
                    workload::drive(move |value| {
                        !matches!(sender.try_send(value), Err(UiSendError::Closed(_)))
                    });
                    return Ok(());
                }
                UiEvent::Message(value) => ticks = value,
                UiEvent::Widget(WidgetMessage::Control(change))
                    if change.control == COUNTER && change.change == ControlChange::Activated =>
                {
                    clicks += 1
                }
                _ => return Ok(()),
            }
            widgets.set_label(scene, button, format!("Count {:06}", ticks + clicks))
        },
    )?;
    Ok(())
}
