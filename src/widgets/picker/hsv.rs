//! Straight-RGB HSV editing; alpha stays on the RGBA draft.
use super::*;
use crate::{
    input::{Input, Key, Phase, PointerButton},
    raster::{ExtentPx, Pixel, Pixmap},
};

#[derive(Clone, Copy, Debug, PartialEq)]
struct Hsv {
    hue: f64,
    saturation: f64,
    value: f64,
}

impl Hsv {
    fn from_rgb(color: Rgba, previous_hue: f64) -> Self {
        let [red, green, blue] = [color.red, color.green, color.blue].map(f64::from);
        let max = red.max(green).max(blue);
        let min = red.min(green).min(blue);
        let delta = max - min;
        let hue = if delta == 0. {
            previous_hue
        } else {
            let sector = if max == red {
                (green - blue) / delta
            } else if max == green {
                (blue - red) / delta + 2.
            } else {
                (red - green) / delta + 4.
            };
            (sector * 60.).rem_euclid(360.)
        };
        Self {
            hue,
            saturation: if max == 0. { 0. } else { delta / max },
            value: max / 255.,
        }
    }

    fn rgb(self, alpha: u8) -> Rgba {
        let sector = self.hue / 60.;
        let chroma = self.value * self.saturation;
        let middle = chroma * (1. - (sector.rem_euclid(2.) - 1.).abs());
        let offset = self.value - chroma;
        let [red, green, blue] = match sector as u8 {
            0 => [chroma, middle, 0.],
            1 => [middle, chroma, 0.],
            2 => [0., chroma, middle],
            3 => [0., middle, chroma],
            4 => [middle, 0., chroma],
            _ => [chroma, 0., middle],
        }
        .map(|channel| ((channel + offset) * 255.).round() as u8);
        Rgba {
            red,
            green,
            blue,
            alpha,
        }
    }
}

pub(super) fn hue_at(unit: f64) -> Rgba {
    Hsv {
        hue: unit * 359.,
        saturation: 1.,
        value: 1.,
    }
    .rgb(255)
}

#[derive(Clone, Copy)]
pub(in crate::widgets) enum Axis {
    Hue,
    #[cfg(feature = "text-widgets")]
    Saturation,
    #[cfg(feature = "text-widgets")]
    Value,
}

impl Axis {
    fn read(self, hsv: Hsv) -> i32 {
        match self {
            Self::Hue => (hsv.hue.round() as i32).rem_euclid(360),
            #[cfg(feature = "text-widgets")]
            Self::Saturation => (hsv.saturation * 100.).round() as i32,
            #[cfg(feature = "text-widgets")]
            Self::Value => (hsv.value * 100.).round() as i32,
        }
    }

    fn set(self, hsv: &mut Hsv, value: i32) {
        match self {
            Self::Hue => hsv.hue = f64::from(value.clamp(0, 359)),
            #[cfg(feature = "text-widgets")]
            Self::Saturation => hsv.saturation = f64::from(value.clamp(0, 100)) / 100.,
            #[cfg(feature = "text-widgets")]
            Self::Value => hsv.value = f64::from(value.clamp(0, 100)) / 100.,
        }
    }
}

pub(super) struct Editor {
    plane: NodeId,
    axes: Vec<(Control, Axis)>,
    current: Hsv,
    saved: Hsv,
}

impl Editor {
    pub(super) fn plane(&self) -> NodeId {
        self.plane
    }

    pub(super) fn dirty(&self) -> bool {
        self.current != self.saved
    }

    pub(super) fn reset(&mut self, color: Rgba) {
        self.current = Hsv::from_rgb(color, self.saved.hue);
        self.saved = self.current;
    }

    pub(super) fn refresh(&mut self, edit: ColorEdit, before: Rgba, after: Rgba) {
        match edit {
            ColorEdit::Commit => self.saved = self.current,
            ColorEdit::Cancel => self.current = self.saved,
            _ if (Rgba {
                alpha: after.alpha,
                ..before
            }) != after =>
            {
                self.current = Hsv::from_rgb(after, self.current.hue);
            }
            _ => {}
        }
    }

    pub(super) fn apply(
        &mut self,
        scene: &Scene,
        widgets: &Widgets,
        part: Part,
        change: ControlChange,
        alpha: u8,
    ) -> Option<Rgba> {
        match (part, change) {
            (Part::Hsv(axis), ControlChange::Value(value)) => axis.set(&mut self.current, value),
            (Part::HsvPlane, ControlChange::Activated) => {
                self.current = widgets.custom_widget::<Plane>(scene, self.plane)?.hsv;
            }
            _ => return None,
        }
        Some(self.current.rgb(alpha))
    }

    pub(super) fn sync(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        for &(control, axis) in &self.axes {
            widgets.perform(
                scene,
                control.id,
                ControlAction::SetValue(axis.read(self.current)),
            )?;
        }
        if widgets
            .custom_widget::<Plane>(scene, self.plane)
            .is_some_and(|plane| plane.hsv != self.current)
        {
            widgets.edit_custom(scene, self.plane, |plane: &mut Plane| {
                plane.set(self.current)
            });
        }
        Ok(())
    }
}

const SIZE: u32 = 65;
const EXTENT: ExtentPx = ExtentPx {
    width: SIZE,
    height: SIZE,
};
const BLACK: Rgba = Rgba {
    alpha: 255,
    ..TRANSPARENT
};
const WHITE: Rgba = Rgba {
    red: 255,
    green: 255,
    blue: 255,
    alpha: 255,
};

struct Plane {
    gradient: Vec<Pixel>,
    hsv: Hsv,
}

impl Plane {
    fn new(hsv: Hsv) -> Self {
        let mut plane = Self {
            gradient: vec![Pixel::TRANSPARENT; (SIZE * SIZE) as usize],
            hsv,
        };
        plane.update_gradient();
        plane
    }

    fn set(&mut self, hsv: Hsv) {
        let hue_changed = self.hsv.hue != hsv.hue;
        self.hsv = hsv;
        if hue_changed {
            self.update_gradient();
        }
    }

    fn update_gradient(&mut self) {
        let last = f64::from(SIZE - 1);
        for y in 0..SIZE {
            for x in 0..SIZE {
                let hsv = Hsv {
                    hue: self.hsv.hue,
                    saturation: f64::from(x) / last,
                    value: f64::from(SIZE - 1 - y) / last,
                };
                self.gradient[(y * SIZE + x) as usize] = Pixel::from_straight(hsv.rgb(255));
            }
        }
    }
}

fn outline(paint: &mut CustomPaint<'_, '_>, rect: RectPx, color: Rgba) {
    for edge in [
        RectPx {
            bottom: rect.top.saturating_add(1),
            ..rect
        },
        RectPx {
            top: rect.bottom.saturating_sub(1),
            ..rect
        },
        RectPx {
            right: rect.left.saturating_add(1),
            ..rect
        },
        RectPx {
            left: rect.right.saturating_sub(1),
            ..rect
        },
    ] {
        paint.fill(edge, color);
    }
}

impl CustomWidget for Plane {
    fn paint(&self, paint: &mut CustomPaint<'_, '_>) {
        let bounds = paint.bounds();
        let image = Pixmap::new(&self.gradient, EXTENT, SIZE as usize).expect("fixed HSV texture");
        paint.blit_nearest(&image, bounds);
        if paint.focused() {
            outline(paint, bounds, WHITE);
        }
        let at = |start: i32, end: i32, fraction: f64| {
            let offset =
                (f64::from(end.abs_diff(start).saturating_sub(1)) * fraction).round() as i64;
            (i64::from(start) + offset) as i32
        };
        let x = at(bounds.left, bounds.right, self.hsv.saturation);
        let y = at(bounds.top, bounds.bottom, 1. - self.hsv.value);
        let radius = (4. * paint.scale()).round().clamp(2., 12.) as i32;
        for (radius, color) in [(radius, BLACK), (radius - 1, WHITE)] {
            outline(
                paint,
                RectPx {
                    left: x.saturating_sub(radius),
                    top: y.saturating_sub(radius),
                    right: x.saturating_add(radius + 1),
                    bottom: y.saturating_add(radius + 1),
                },
                color,
            );
        }
    }

    fn event(&mut self, event: CustomEvent) -> CustomResponse {
        let CustomEvent::Input(event) = event else {
            return CustomResponse::Ignored;
        };
        let mut hsv = self.hsv;
        match event.input {
            Input::PointerMoved { .. }
            | Input::PointerButton {
                button: PointerButton::Primary,
                ..
            } if event.captured => {
                let Some(point) = event.pointer else {
                    return CustomResponse::Ignored;
                };
                let unit = |p: i32, start: i32, end: i32| {
                    let span = (i64::from(end) - i64::from(start) - 1).max(1);
                    let offset = (i64::from(p) - i64::from(start)).clamp(0, span);
                    offset as f64 / span as f64
                };
                hsv.saturation = unit(point.x, event.bounds.left, event.bounds.right);
                hsv.value = 1. - unit(point.y, event.bounds.top, event.bounds.bottom);
            }
            Input::Key {
                key,
                phase: Phase::Pressed,
            } if event.focused => match key {
                Key::Left => hsv.saturation = (hsv.saturation - 0.01).max(0.),
                Key::Right => hsv.saturation = (hsv.saturation + 0.01).min(1.),
                Key::Down => hsv.value = (hsv.value - 0.01).max(0.),
                Key::Up => hsv.value = (hsv.value + 0.01).min(1.),
                _ => return CustomResponse::Ignored,
            },
            _ => return CustomResponse::Ignored,
        }
        if hsv == self.hsv {
            return CustomResponse::Handled;
        }
        self.hsv = hsv;
        CustomResponse::Emit {
            code: 0,
            changed: true,
        }
    }

    fn accessibility(&self) -> Option<CustomAccessibility<'_>> {
        Some(CustomAccessibility {
            name: "Saturation and value plane",
            role: CustomRole::Canvas,
        })
    }
}

impl Builder<'_> {
    #[cfg(feature = "text-widgets")]
    pub(super) fn hsv(
        &mut self,
        initial: Rgba,
    ) -> Result<(Editor, [LayoutNode<'static>; 4]), WidgetError> {
        let hsv = Hsv::from_rgb(initial, 0.);
        let (hue, hue_leaf) = self.hsv_slider(hsv, Axis::Hue, "Hue", 359)?;
        let (plane, plane_leaf) = self.hsv_plane(hsv, 96)?;
        let (saturation, saturation_leaf) =
            self.hsv_slider(hsv, Axis::Saturation, "Saturation", 100)?;
        let (value, value_leaf) = self.hsv_slider(hsv, Axis::Value, "Value", 100)?;
        Ok((
            Editor {
                plane,
                axes: vec![
                    (hue, Axis::Hue),
                    (saturation, Axis::Saturation),
                    (value, Axis::Value),
                ],
                current: hsv,
                saved: hsv,
            },
            [hue_leaf, plane_leaf, saturation_leaf, value_leaf],
        ))
    }

    pub(super) fn hsv_popup(
        &mut self,
        initial: Rgba,
    ) -> Result<(Editor, [LayoutNode<'static>; 2]), WidgetError> {
        let hsv = Hsv::from_rgb(initial, 0.);
        let (plane, plane_leaf) = self.hsv_plane(hsv, 128)?;
        let (hue, hue_leaf) = self.hsv_slider(hsv, Axis::Hue, "Hue", 359)?;
        Ok((
            Editor {
                plane,
                axes: vec![(hue, Axis::Hue)],
                current: hsv,
                saved: hsv,
            },
            [plane_leaf, hue_leaf],
        ))
    }

    fn hsv_plane(
        &mut self,
        hsv: Hsv,
        height: u32,
    ) -> Result<(NodeId, LayoutNode<'static>), WidgetError> {
        let plane = self.scene.insert(NodeSpec {
            parent: Some(self.root),
            bounds: EMPTY,
            fill: TRANSPARENT,
            visible: true,
            hit_testable: true,
            focusable: true,
        })?;
        self.widgets
            .bind_custom(self.scene, plane, Plane::new(hsv))?;
        self.parts.push((plane, Part::HsvPlane));
        Ok((
            plane,
            LayoutNode::Leaf {
                node: plane,
                preferred: LogicalSize { width: 240, height },
            },
        ))
    }

    fn hsv_slider(
        &mut self,
        hsv: Hsv,
        axis: Axis,
        label: &str,
        max: i32,
    ) -> Result<(Control, LayoutNode<'static>), WidgetError> {
        self.control(
            Part::Hsv(axis),
            label,
            ControlKind::Slider(SteppedValue {
                min: 0,
                max,
                step: 1,
                value: axis.read(hsv),
            }),
            280,
            25,
        )
    }
}

impl Widgets {
    pub(in crate::widgets) fn picker_primitive_message(
        &mut self,
        scene: &mut Scene,
        message: Option<WidgetMessage>,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        if let Some(WidgetMessage::Custom { node, .. }) = message
            && let Some(&(owner, Part::HsvPlane)) = self.picker_parts.get(&node)
        {
            return self.picker_event(scene, owner, Part::HsvPlane, ControlChange::Activated);
        }
        Ok(message)
    }

    #[cfg(feature = "text-widgets")]
    pub(in crate::widgets) fn picker_plane_composing(&self, scene: &Scene, node: NodeId) -> bool {
        let Some(&(owner, Part::HsvPlane)) = self.picker_parts.get(&node) else {
            return false;
        };
        let Some(Mounted {
            model: Model::Color(color),
            ..
        }) = self.pickers.get(&owner)
        else {
            return false;
        };
        color
            .hex
            .is_some_and(|hex| scene.focus() == Some(hex.field) && hex.composing(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_rgb_roundtrip_and_achromatic_hue_retention() {
        for red in [0, 1, 103, 128, 254, 255] {
            for green in [0, 2, 100, 180, 255] {
                for blue in [0, 3, 132, 200, 255] {
                    let color = Rgba {
                        red,
                        green,
                        blue,
                        alpha: 91,
                    };
                    let hsv = Hsv::from_rgb(color, 137.);
                    assert_eq!(hsv.rgb(color.alpha), color);
                    if red == green && red == blue {
                        assert_eq!(hsv.hue, 137.);
                    }
                }
            }
        }
    }

    #[test]
    fn default_gradient_matches_opaque_sv_corners() {
        let plane = Plane::new(Hsv {
            hue: 120.,
            saturation: 0.,
            value: 0.,
        });
        let at = |x, y| plane.gradient[(y * SIZE + x) as usize];
        assert_eq!(at(0, 0), Pixel::from_straight(WHITE));
        assert_eq!(at(SIZE - 1, 0).rgba(), [0, 255, 0, 255]);
        assert_eq!(at(0, SIZE - 1), Pixel::from_straight(BLACK));
        assert_eq!(at(SIZE - 1, SIZE - 1), Pixel::from_straight(BLACK));
    }

    #[test]
    #[cfg(feature = "text-widgets")]
    fn studio_captures_plane_drag_without_saving_and_escape_restores_hue_and_hex() {
        use crate::input::InputState;
        let bounds = RectPx {
            left: 0,
            top: 0,
            right: 400,
            bottom: 600,
        };
        let mut scene = Scene::new(bounds).unwrap();
        let mut widgets = Widgets::new(Theme::default()).unwrap();
        let initial = Rgba {
            red: 128,
            green: 128,
            blue: 128,
            alpha: 64,
        };
        let picker = widgets
            .mount_picker(
                &mut scene,
                None,
                PickerSpec::ColorStudio {
                    value: initial,
                    palette: &[],
                },
            )
            .unwrap();
        scene.set_bounds(picker.node, bounds).unwrap();
        widgets.reflow_pickers(&mut scene, None, 1.).unwrap();
        let Model::Color(color) = &widgets.pickers.get(&picker.node).unwrap().model else {
            panic!()
        };
        let editor = color.hsv.as_ref().unwrap();
        let (plane, hue, field) = (editor.plane, editor.axes[0].0.id, color.hex.unwrap().field);
        scene.set_focus(Some(field)).unwrap();
        widgets.text_field_mut(field).unwrap().preedit("a", None);
        assert!(!widgets.accepts_input_owner(&scene, plane));
        widgets.text_field_mut(field).unwrap().cancel();

        let hue_event = widgets
            .emit(&mut scene, hue, ControlAction::SetValue(120))
            .unwrap()
            .unwrap();
        assert_eq!(
            widgets.control_message(&mut scene, hue_event).unwrap(),
            None
        );
        assert_eq!(widgets.text_editor(field).unwrap().text(), "#80808040");

        let mut input = InputState::default();
        let send = |widgets: &mut Widgets, scene: &mut Scene, input: &mut InputState, event| {
            let route = input.apply_with_hits(
                scene,
                event,
                |s, n| widgets.accepts_input_owner(s, n),
                |fill, point| widgets.custom_hit(fill, point, 1.),
            );
            widgets
                .dispatch(scene, event, route, input.pointer(), 1.)
                .unwrap()
        };
        let rect = scene.widget_bounds(plane).unwrap();
        send(
            &mut widgets,
            &mut scene,
            &mut input,
            Input::WindowFocused { focused: true },
        );
        send(
            &mut widgets,
            &mut scene,
            &mut input,
            Input::PointerMoved {
                position: PointPx {
                    x: rect.right - 1,
                    y: rect.top,
                },
            },
        );
        let primary = |phase| Input::PointerButton {
            button: PointerButton::Primary,
            phase,
        };
        let green = Rgba {
            green: 255,
            alpha: 64,
            ..BLACK
        };
        assert_eq!(
            send(
                &mut widgets,
                &mut scene,
                &mut input,
                primary(Phase::Pressed)
            ),
            Some(WidgetMessage::PickerChanged {
                node: picker.node,
                change: PickerChange::Color(ColorChange::Preview(green))
            })
        );
        assert_eq!(widgets.text_editor(field).unwrap().text(), "#00FF0040");
        send(
            &mut widgets,
            &mut scene,
            &mut input,
            Input::PointerMoved {
                position: PointPx {
                    x: rect.right + 2,
                    y: rect.bottom + 5,
                },
            },
        );
        assert_eq!(widgets.text_editor(field).unwrap().text(), "#00000040");
        assert_eq!(
            send(
                &mut widgets,
                &mut scene,
                &mut input,
                primary(Phase::Released)
            ),
            None
        );
        assert_eq!(
            widgets.picker_value(&scene, picker.node),
            Some(PickerValue::Color(initial))
        );
        let key = |key| Input::Key {
            key,
            phase: Phase::Pressed,
        };
        assert!(send(&mut widgets, &mut scene, &mut input, key(Key::Up)).is_some());
        assert_eq!(
            send(&mut widgets, &mut scene, &mut input, key(Key::Escape)),
            Some(WidgetMessage::PickerChanged {
                node: picker.node,
                change: PickerChange::Color(ColorChange::Cancelled(initial))
            })
        );
        assert_eq!(widgets.text_editor(field).unwrap().text(), "#80808040");
        assert_eq!(
            widgets.state(hue).unwrap().kind,
            ControlKind::Slider(SteppedValue {
                min: 0,
                max: 359,
                step: 1,
                value: 0
            })
        );
    }
}
