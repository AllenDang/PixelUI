use pixelui::{
    WindowOptions,
    desktop::{SceneWindow, WidgetWindow},
    input::{Input, Key, Phase, PointerButton},
    layout::{LayoutNode, LogicalSize, MeasuredLayout},
    scene::{NodeSpec, PointPx, RectPx, Rgba, Scene},
    widgets::{
        CustomAccessibility, CustomAction, CustomEvent, CustomPaint, CustomResponse, CustomRole,
        CustomWidget, Theme, WidgetMessage, Widgets,
    },
};
use std::error::Error;

const INK: Rgba = Rgba {
    red: 236,
    green: 169,
    blue: 84,
    alpha: 255,
};
const TRACK: Rgba = Rgba {
    red: 71,
    green: 61,
    blue: 81,
    alpha: 255,
};
const VIEW: RectPx = RectPx {
    left: 0,
    top: 0,
    right: 200,
    bottom: 90,
};

pub struct WaveScrubber(u8);

fn lane(bounds: RectPx) -> RectPx {
    let top = (i64::from(bounds.top) + i64::from(bounds.bottom)) / 2;
    let pad = (i64::from(bounds.bottom) - i64::from(bounds.top)) / 4;
    RectPx {
        top: (top - pad) as i32,
        bottom: (top + pad) as i32,
        ..bounds
    }
}

impl CustomWidget for WaveScrubber {
    fn paint(&self, paint: &mut CustomPaint<'_, '_>) {
        let lane = lane(paint.bounds());
        paint.fill(lane, TRACK);
        let width = i64::from(lane.right) - i64::from(lane.left);
        for (index, amount) in [2, 4, 7, 5, 3, 6, 2, 3].into_iter().enumerate() {
            let x = i64::from(lane.left) + width * (index as i64 * 2 + 1) / 16;
            let y = i64::from(lane.top)
                + (i64::from(lane.bottom) - i64::from(lane.top)) * (8 - amount) / 16;
            paint.fill(
                RectPx {
                    left: x as i32,
                    right: (x + 2).min(i64::from(lane.right)) as i32,
                    top: y as i32,
                    bottom: lane.bottom,
                },
                TRACK_BRIGHT,
            );
        }
        let x = i64::from(lane.left) + (width - 1).max(0) * i64::from(self.0) / 100;
        paint.fill(
            RectPx {
                left: x as i32,
                right: (x + 2).min(i64::from(lane.right)) as i32,
                ..lane
            },
            INK,
        );
    }

    fn hit_test(&self, point: PointPx, bounds: RectPx, _: f64) -> bool {
        lane(bounds).contains(point)
    }

    fn event(&mut self, event: CustomEvent) -> CustomResponse {
        let value = match event {
            CustomEvent::Accessibility(CustomAction::Increment) => {
                self.0.saturating_add(5).min(100)
            }
            CustomEvent::Accessibility(CustomAction::Decrement) => self.0.saturating_sub(5),
            CustomEvent::Input(event) => match event.input {
                Input::PointerMoved { .. }
                | Input::PointerButton {
                    button: PointerButton::Primary,
                    phase: Phase::Pressed,
                } if event.captured => {
                    let Some(point) = event.pointer else {
                        return CustomResponse::Ignored;
                    };
                    let width =
                        (i64::from(event.bounds.right) - i64::from(event.bounds.left) - 1).max(1);
                    let dx = i64::from(point.x) - i64::from(event.bounds.left);
                    (dx.clamp(0, width) * 100 / width) as u8
                }
                Input::Key {
                    key: Key::Right,
                    phase: Phase::Pressed,
                } => self.0.saturating_add(5).min(100),
                Input::Key {
                    key: Key::Left,
                    phase: Phase::Pressed,
                } => self.0.saturating_sub(5),
                Input::Scroll { delta_y_px, .. } if delta_y_px != 0 => {
                    let next =
                        u8::try_from((i32::from(self.0) + delta_y_px.signum() * 5).clamp(0, 100))
                            .unwrap();
                    if next == self.0 {
                        return CustomResponse::Ignored;
                    }
                    next
                }
                _ => return CustomResponse::Ignored,
            },
            _ => return CustomResponse::Ignored,
        };
        if self.0 == value {
            return CustomResponse::Handled;
        }
        self.0 = value;
        CustomResponse::Emit {
            code: SEEK,
            changed: true,
        }
    }

    fn accessibility(&self) -> Option<CustomAccessibility<'_>> {
        Some(CustomAccessibility {
            name: "Wave position",
            role: CustomRole::Slider {
                min: 0.,
                max: 100.,
                value: self.0.into(),
            },
        })
    }
}

const SEEK: u32 = 1;
fn seek_request(message: WidgetMessage, scene: &Scene, widgets: &Widgets) -> Option<u8> {
    let WidgetMessage::Custom { node, code: SEEK } = message else {
        return None;
    };
    Some(widgets.custom_widget::<WaveScrubber>(scene, node)?.0)
}

const TRACK_BRIGHT: Rgba = Rgba {
    red: 125,
    green: 102,
    blue: 130,
    alpha: 255,
};

pub fn build() -> Result<WidgetWindow, Box<dyn Error>> {
    let theme = Theme::default();
    let mut scene = Scene::new(VIEW)?;
    let node = scene.insert(NodeSpec {
        parent: None,
        bounds: VIEW,
        fill: Rgba { alpha: 0, ..TRACK },
        visible: true,
        hit_testable: true,
        focusable: true,
    })?;
    let mut widgets = Widgets::new(theme)?;
    widgets.bind_custom(&mut scene, node, WaveScrubber(25))?;
    let layout = MeasuredLayout::measure(&LayoutNode::Leaf {
        node,
        preferred: LogicalSize {
            width: 200,
            height: 90,
        },
    })?;
    let window = WidgetWindow {
        view: SceneWindow {
            options: WindowOptions {
                title: "Wave scrubber".into(),
                width: 200,
                height: 90,
            },
            scene,
            layout: Some(layout),
            background: theme.workspace,
        },
        widgets,
    };
    window.validate()?;
    Ok(window)
}

pub fn main() -> Result<(), Box<dyn Error>> {
    pixelui::desktop::run_interactive_windows(vec![build()?], |message, scene, widgets| {
        if let Some(position) = seek_request(message, scene, widgets) {
            println!("Seek to {position}%");
        }
        Ok(())
    })?;
    Ok(())
}

#[test]
fn typed_owner_edit_uses_the_same_retained_value() {
    let mut window = build().unwrap();
    let scene = &mut window.view.scene;
    let id = scene.hit_test(PointPx { x: 9, y: 45 }).unwrap();
    assert_eq!(
        window
            .widgets
            .custom_widget::<WaveScrubber>(scene, id)
            .unwrap()
            .0,
        25
    );
    scene.take_damage();
    assert_eq!(
        window
            .widgets
            .edit_custom::<WaveScrubber, _>(scene, id, |scrubber| {
                scrubber.0 = 60;
                scrubber.0
            }),
        Some(60)
    );
    assert_eq!(scene.take_damage(), Some(VIEW));
}
