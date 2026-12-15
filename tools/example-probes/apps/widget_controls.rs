use pixelui::WindowOptions;
use pixelui::controls::{ControlId, ControlKind, ControlSpec, RadioGroup, SteppedValue};
use pixelui::desktop::{SceneWindow, WidgetWindow, run_interactive_windows};
use pixelui::layout::{LayoutNode, LogicalSize, MeasuredLayout, StripAxis};
use pixelui::raster::{ExtentPx, Pixel, SliceInsetsPx};
use pixelui::scene::{NodeSpec, RectPx, Rgba, Scene};
use pixelui::widgets::{
    Image, LabelFormat, LabelLayout, LabelOverflow, Skin, TextRole, Theme, Widget, WidgetMessage,
    Widgets,
};

fn build() -> Result<WidgetWindow, Box<dyn std::error::Error>> {
    let theme = Theme::default();
    let bounds = RectPx {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut scene = Scene::new(bounds)?;
    let mut widgets = Widgets::new(theme)?;
    let border = px(51, 32, 55);
    let bright = px(173, 139, 161);
    let dark = px(78, 48, 77);
    let face = px(127, 81, 111);
    let skin_pixels = (0..7)
        .flat_map(|y| {
            (0..7).map(move |x| {
                if (x == 0 || x == 6) && (y == 0 || y == 6) {
                    Pixel::TRANSPARENT
                } else if x == 0 || x == 6 || y == 0 || y == 6 {
                    border
                } else if x == 1 || y == 1 {
                    bright
                } else if x == 5 || y == 5 {
                    dark
                } else {
                    face
                }
            })
        })
        .collect();
    let skin = Skin::new(
        Image::new(
            ExtentPx {
                width: 7,
                height: 7,
            },
            skin_pixels,
        )?,
        SliceInsetsPx {
            left: 2,
            top: 2,
            right: 2,
            bottom: 2,
        },
    )?;
    let image = Image::new(
        ExtentPx {
            width: 8,
            height: 1,
        },
        vec![
            border,
            dark,
            face,
            bright,
            px(190, 101, 95),
            px(231, 144, 106),
            px(243, 181, 133),
            px(255, 220, 171),
        ],
    )?;
    let entries = [
        Widget::Label {
            text: String::from("PixelUI · 中文 / 日本語"),
        },
        Widget::Image(image),
        Widget::Control {
            id: ControlId(1),
            spec: ControlSpec {
                kind: ControlKind::Button(pixelui::controls::ButtonStyle::Secondary),
                enabled: true,
            },
            label: String::from("Action"),
            skin: Some(skin),
        },
        control(2, "显示网格", ControlKind::Check { checked: false }),
        control(
            3,
            "Nearest",
            ControlKind::Radio {
                group: RadioGroup(1),
                selected: true,
            },
        ),
        control(
            4,
            "Linear",
            ControlKind::Radio {
                group: RadioGroup(1),
                selected: false,
            },
        ),
        control(
            5,
            "Zoom",
            ControlKind::Slider(SteppedValue {
                min: 1,
                max: 5,
                step: 1,
                value: 2,
            }),
        ),
        Widget::Control {
            id: ControlId(6),
            spec: ControlSpec {
                kind: ControlKind::Button(pixelui::controls::ButtonStyle::Secondary),
                enabled: false,
            },
            label: String::from("Locked"),
            skin: None,
        },
    ];
    let mut layout = Vec::with_capacity(entries.len());
    for entry in entries {
        let interactive = matches!(entry, Widget::Control { .. });
        let label = matches!(entry, Widget::Label { .. });
        let fill = if label {
            theme.pressed
        } else {
            Rgba {
                red: 0,
                green: 0,
                blue: 0,
                alpha: 0,
            }
        };
        let node = scene.insert(NodeSpec {
            parent: None,
            bounds,
            fill,
            visible: true,
            hit_testable: interactive,
            focusable: interactive,
        })?;
        widgets.bind_managed(&scene, node, entry)?;
        if label {
            widgets.set_text_role(&mut scene, node, TextRole::Heading)?;
            widgets.format_label(
                &mut scene,
                node,
                LabelFormat {
                    layout: LabelLayout {
                        overflow: LabelOverflow::Ellipsis,
                        ..LabelLayout::default()
                    },
                    icon: None,
                },
            )?;
        }
        layout.push(LayoutNode::Leaf {
            node,
            preferred: LogicalSize {
                width: 170,
                height: 33,
            },
        });
    }
    let spare = || LayoutNode::Row {
        children: &[],
        gap: 0,
    };
    let gallery = LayoutNode::Strip {
        axis: StripAxis::Vertical,
        stretch_child: 1,
        gap: 0,
        children: &[
            LayoutNode::Grid {
                children: &layout,
                columns: 2,
                gap: 4,
            },
            spare(),
        ],
    };
    let layout = MeasuredLayout::measure(&LayoutNode::Strip {
        axis: StripAxis::Horizontal,
        stretch_child: 1,
        gap: 0,
        children: &[gallery, spare()],
    })?;
    let view = SceneWindow {
        options: WindowOptions {
            title: String::from("pixelui — Widgets"),
            width: 344,
            height: 144,
        },
        scene,
        layout: Some(layout),
        background: theme.workspace,
    };
    Ok(WidgetWindow { view, widgets })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    run_interactive_windows(vec![build()?], |message, _, _| {
        if let WidgetMessage::Control(event) = message {
            println!("{:?}", event.change);
        }
        Ok(())
    })?;
    Ok(())
}

fn control(id: u32, label: &str, kind: ControlKind) -> Widget {
    Widget::Control {
        id: ControlId(id),
        spec: ControlSpec {
            kind,
            enabled: true,
        },
        label: String::from(label),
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

#[test]
fn skinned_control_preflights_and_malformed_image_and_skin_are_rejected() {
    use pixelui::{
        controls::{ControlAction, ControlChange},
        raster::RasterError,
        widgets::WidgetError,
    };
    let WidgetWindow { view, mut widgets } = build()
        .and_then(|window| {
            window.validate()?;
            Ok(window)
        })
        .unwrap();
    let mut scene = view.scene;
    assert_eq!(
        widgets
            .perform(&mut scene, ControlId(1), ControlAction::Activate)
            .unwrap()
            .change,
        ControlChange::Activated
    );
    let one_pixel = ExtentPx {
        width: 1,
        height: 1,
    };
    assert!(matches!(
        Image::new(one_pixel, vec![Pixel::TRANSPARENT; 2]),
        Err(WidgetError::InvalidImage)
    ));
    let image = Image::new(one_pixel, vec![Pixel::TRANSPARENT]).unwrap();
    let no_center = SliceInsetsPx {
        left: 1,
        top: 0,
        right: 0,
        bottom: 0,
    };
    assert!(matches!(
        Skin::new(image, no_center),
        Err(WidgetError::Raster(RasterError::InvalidInsets { .. }))
    ));
}
