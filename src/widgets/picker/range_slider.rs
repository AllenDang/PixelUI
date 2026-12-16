//! One range track with keyboard/AX proxies for its independent handles.
use super::*;
use crate::raster::Canvas;

pub struct RangeSliderSpec {
    pub label: String,
    pub min: i32,
    pub max: i32,
    pub step: u32,
    pub min_gap: u32,
    pub lower: i32,
    pub upper: i32,
}

impl RangeSliderSpec {
    fn gap(&self) -> i64 {
        (u64::from(self.min_gap).div_ceil(u64::from(self.step)) * u64::from(self.step)) as i64
    }

    fn valid_pair(&self, lower: i32, upper: i32) -> bool {
        self.step != 0
            && self.min < self.max
            && self.min <= lower
            && upper <= self.max
            && i64::from(upper) - i64::from(lower) >= self.gap()
            && [lower, upper, self.max]
                .into_iter()
                .all(|value| (i64::from(value) - i64::from(self.min)) % i64::from(self.step) == 0)
    }

    fn scalar(&self, value: i32) -> SteppedValue {
        SteppedValue {
            min: self.min,
            max: self.max,
            step: self.step,
            value,
        }
    }

    fn limit(&self, upper: bool) -> (i32, i32) {
        if upper {
            ((i64::from(self.lower) + self.gap()) as i32, self.max)
        } else {
            (self.min, (i64::from(self.upper) - self.gap()) as i32)
        }
    }
}

#[derive(Clone, Copy)]
struct Drag {
    upper: bool,
    offset: i32,
    press_x: i32,
    start_value: Option<i32>,
    capture: u64,
}

pub(super) struct RangeSlider {
    spec: RangeSliderSpec,
    track: NodeId,
    handles: [Control; 2],
    drag: Option<Drag>,
}

impl RangeSlider {
    pub(super) fn sync(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        for (control, value) in self
            .handles
            .into_iter()
            .zip([self.spec.lower, self.spec.upper])
        {
            widgets.perform(scene, control.id, ControlAction::SetValue(value))?;
        }
        widgets.set_label(
            scene,
            self.track,
            format!(
                "{}  {} – {}",
                self.spec.label, self.spec.lower, self.spec.upper
            ),
        )?;
        scene.invalidate_content(self.track);
        Ok(())
    }

    fn axis(&self, bounds: RectPx, scale: f64, theme: Theme) -> (RectPx, [i32; 2]) {
        let axis = super::super::pixel::slider_axis(bounds, scale, theme.padding);
        let centers = [self.spec.lower, self.spec.upper]
            .map(|value| super::super::pixel::slider_center(axis, self.spec.scalar(value)));
        (axis, centers)
    }

    fn grip(axis: RectPx, center: i32, grid: i32) -> RectPx {
        RectPx {
            left: center.saturating_sub(3 * grid),
            right: center.saturating_add(3 * grid + 1),
            top: axis.bottom.saturating_sub(13 * grid),
            bottom: axis.bottom.saturating_sub(grid),
        }
    }
}

impl Builder<'_> {
    fn range_slider(&mut self, spec: RangeSliderSpec) -> Result<Mounted, WidgetError> {
        let track = self.scene.insert(NodeSpec {
            parent: Some(self.root),
            bounds: EMPTY,
            fill: TRANSPARENT,
            visible: true,
            hit_testable: true,
            focusable: false,
        })?;
        self.widgets.bind_managed(
            self.scene,
            track,
            Widget::Label {
                text: String::new(),
            },
        )?;
        self.parts.push((track, Part::SliderTrack));
        let mut handle = |upper: bool, value: i32| -> Result<Control, WidgetError> {
            let id = self.allocate()?;
            let node = self.scene.insert(NodeSpec {
                parent: Some(self.root),
                bounds: EMPTY,
                fill: TRANSPARENT,
                visible: true,
                hit_testable: false,
                focusable: true,
            })?;
            let label = format!("{} {}", spec.label, if upper { "upper" } else { "lower" });
            self.widgets.bind(
                self.scene,
                node,
                Widget::Control {
                    id,
                    spec: ControlSpec {
                        enabled: true,
                        kind: ControlKind::Slider(spec.scalar(value)),
                    },
                    label,
                    skin: None,
                },
            )?;
            self.parts.push((node, Part::SliderHandle(upper)));
            Ok(Control { node, id })
        };
        let handles = [handle(false, spec.lower)?, handle(true, spec.upper)?];
        let leaves = [track, handles[0].node, handles[1].node].map(|node| LayoutNode::Leaf {
            node,
            preferred: LogicalSize {
                width: 200,
                height: 34,
            },
        });
        self.measure(
            Model::RangeSlider(RangeSlider {
                spec,
                track,
                handles,
                drag: None,
            }),
            &LayoutNode::Layer { children: &leaves },
        )
    }
}

impl Widgets {
    pub fn mount_range_slider(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        spec: RangeSliderSpec,
    ) -> Result<Picker, WidgetError> {
        Self::check_label(&spec.label)?;
        if spec.label.is_empty()
            || spec.label.len() > MAX_LABEL_BYTES - 32
            || !spec.valid_pair(spec.lower, spec.upper)
        {
            return Err(WidgetError::InvalidPicker);
        }
        self.mount_picker_body(scene, parent, None, |build| build.range_slider(spec))
    }

    pub fn range_slider_value(&self, scene: &Scene, node: NodeId) -> Option<(i32, i32)> {
        let picker = self
            .pickers
            .get(&node)
            .filter(|picker| picker.live(scene, node))?;
        let Model::RangeSlider(slider) = &picker.model else {
            return None;
        };
        Some((slider.spec.lower, slider.spec.upper))
    }

    pub fn set_range_slider_value(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        lower: i32,
        upper: i32,
    ) -> Result<(), WidgetError> {
        self.with_range_slider(scene, node, |slider, scene, _| {
            if !slider.spec.valid_pair(lower, upper) {
                return Err(WidgetError::InvalidPicker);
            }
            (slider.spec.lower, slider.spec.upper) = (lower, upper);
            if scene.capture_owner() == Some(slider.track) {
                scene.set_capture(None)?;
            }
            slider.drag = None;
            Ok(())
        })
    }

    fn with_range_slider<T>(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        action: impl FnOnce(&mut RangeSlider, &mut Scene, &mut Self) -> Result<T, WidgetError>,
    ) -> Result<T, WidgetError> {
        let mut picker = self
            .pickers
            .remove(&node)
            .ok_or(WidgetError::UnknownNode { node })?;
        let result = if picker.live(scene, node)
            && let Model::RangeSlider(slider) = &mut picker.model
        {
            action(slider, scene, self).and_then(|value| {
                slider.sync(scene, self)?;
                Ok(value)
            })
        } else {
            Err(WidgetError::InvalidPicker)
        };
        self.pickers.insert(node, picker);
        result
    }

    pub(super) fn range_slider_handle(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        upper: bool,
        value: i32,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        self.with_range_slider(scene, node, |slider, _, _| {
            let (min, max) = slider.spec.limit(upper);
            let slot = if upper {
                &mut slider.spec.upper
            } else {
                &mut slider.spec.lower
            };
            let next = value.clamp(min, max);
            let changed = *slot != next;
            *slot = next;
            Ok(changed.then_some(WidgetMessage::RangeSliderChanged {
                node,
                lower: slider.spec.lower,
                upper: slider.spec.upper,
            }))
        })
    }

    pub(in crate::widgets) fn range_pointer(
        &mut self,
        scene: &mut Scene,
        event: Input,
        route: Routing,
        pointer: Option<PointPx>,
        scale: f64,
    ) -> Result<Option<Option<WidgetMessage>>, WidgetError> {
        let Some(track) = route.target else {
            return Ok(None);
        };
        let Some(&(node, Part::SliderTrack)) = self.picker_parts.get(&track) else {
            return Ok(None);
        };
        let Some(Mounted {
            model: Model::RangeSlider(slider),
            ..
        }) = self.pickers.get_mut(&node)
        else {
            return Ok(None);
        };
        let (Some(point), Some(bounds)) = (pointer, scene.widget_bounds(track)) else {
            return Ok(None);
        };
        let (axis, centers) = slider.axis(bounds, scale, self.theme);
        let drag = match event {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } if scene.capture_owner() == Some(track) => {
                let distance = centers.map(|center| center.abs_diff(point.x));
                let upper = if centers[0] == centers[1] {
                    point.x >= centers[0]
                } else {
                    distance[1] < distance[0]
                };
                let center = centers[usize::from(upper)];
                let on_grip = RangeSlider::grip(axis, center, super::super::pixel::unit(scale))
                    .contains(point);
                let offset = if on_grip {
                    point.x.saturating_sub(center)
                } else {
                    0
                };
                let drag = Drag {
                    upper,
                    offset,
                    press_x: point.x,
                    start_value: on_grip.then_some(if upper {
                        slider.spec.upper
                    } else {
                        slider.spec.lower
                    }),
                    capture: scene.capture_version(),
                };
                slider.drag = Some(drag);
                scene.set_focus(Some(slider.handles[usize::from(upper)].node))?;
                Some(drag)
            }
            Input::PointerMoved { .. } if scene.capture_owner() == Some(track) => slider
                .drag
                .filter(|drag| drag.capture == scene.capture_version()),
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            } => slider.drag.take().filter(|drag| {
                route.released_capture == Some(track)
                    && drag.capture.wrapping_add(1) == scene.capture_version()
            }),
            _ => None,
        };
        if let Some(drag) = drag {
            let x = point.x.saturating_sub(drag.offset);
            let value = drag
                .start_value
                .filter(|_| point.x == drag.press_x)
                .unwrap_or_else(|| {
                    super::super::control_input::slider_value_at(
                        slider.spec.scalar(slider.spec.min),
                        axis,
                        x,
                    )
                });
            return self
                .range_slider_handle(scene, node, drag.upper, value)
                .map(Some);
        }
        Ok(None)
    }

    pub(crate) fn range_handle_geometry(
        &self,
        node: NodeId,
        bounds: RectPx,
        scale: f64,
    ) -> Option<(RectPx, i32, i32)> {
        let &(owner, Part::SliderHandle(upper)) = self.picker_parts.get(&node)? else {
            return None;
        };
        let Model::RangeSlider(slider) = &self.pickers.get(&owner)?.model else {
            return None;
        };
        let (axis, centers) = slider.axis(bounds, scale, self.theme);
        let (min, max) = slider.spec.limit(upper);
        Some((
            RangeSlider::grip(
                axis,
                centers[usize::from(upper)],
                super::super::pixel::unit(scale),
            ),
            min,
            max,
        ))
    }

    pub(in crate::widgets) fn paint_range_track(
        &self,
        node: NodeId,
        canvas: &mut Canvas<'_>,
        bounds: RectPx,
        clip: RectPx,
        scale: f64,
    ) -> Option<i32> {
        let &(owner, Part::SliderTrack) = self.picker_parts.get(&node)? else {
            return None;
        };
        let Model::RangeSlider(slider) = &self.pickers.get(&owner)?.model else {
            return None;
        };
        use super::super::pixel::{fill, plate, tone, unit};
        let theme = self.theme;
        let grid = unit(scale);
        let (axis, centers) = slider.axis(bounds, scale, theme);
        fill(canvas, bounds, clip, theme.surface);
        let rail = RectPx {
            top: axis.bottom.saturating_sub(9 * grid),
            bottom: axis.bottom.saturating_sub(5 * grid),
            ..axis
        };
        fill(canvas, rail, clip, theme.track);
        fill(
            canvas,
            RectPx {
                left: centers[0],
                right: centers[1].saturating_add(1),
                ..rail
            },
            clip,
            theme.accent,
        );
        for center in centers {
            plate(
                canvas,
                RangeSlider::grip(axis, center, grid),
                clip,
                tone(theme.surface, 29),
                grid,
                false,
            );
        }
        Some(axis.bottom.saturating_sub(13 * grid))
    }
}
