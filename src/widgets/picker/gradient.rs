//! Optional gradient extension of the compact color surface.
use super::*;

/// Stable stop identity and offset in thousandths (0 to 1000 inclusive).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GradientStop {
    pub key: RowKey,
    pub offset: u16,
    pub color: Rgba,
}

const END: u16 = 1000;
const MAX: usize = 16;

fn valid(stops: &[GradientStop]) -> bool {
    (2..=MAX).contains(&stops.len())
        && stops.iter().enumerate().all(|(index, stop)| {
            stop.offset <= END
                && stops[..index]
                    .iter()
                    .all(|other| other.key != stop.key && other.offset != stop.offset)
        })
}

/// Sample in straight, encoded sRGB with independent alpha. Interpolate between
/// adjacent stops and extend the end colors; round each component to the nearest byte.
/// Returns None unless there are 2–16 stops with distinct offsets and keys.
pub fn sample_gradient(stops: &[GradientStop], offset: u16) -> Option<Rgba> {
    if !valid(stops) {
        return None;
    }
    let mut sorted = stops.to_vec();
    sorted.sort_unstable_by_key(|stop| stop.offset);
    Some(sample_sorted(&sorted, offset))
}

pub(super) fn sample_sorted(stops: &[GradientStop], offset: u16) -> Rgba {
    let index = stops.partition_point(|stop| stop.offset < offset);
    if index == 0 {
        return stops[0].color;
    }
    if index == stops.len() {
        return stops[index - 1].color;
    }
    let (a, b) = (stops[index - 1], stops[index]);
    let span = u32::from(b.offset - a.offset);
    let t = u32::from(offset - a.offset);
    let lerp =
        |lo: u8, hi: u8| ((u32::from(lo) * (span - t) + u32::from(hi) * t + span / 2) / span) as u8;
    Rgba {
        red: lerp(a.color.red, b.color.red),
        green: lerp(a.color.green, b.color.green),
        blue: lerp(a.color.blue, b.color.blue),
        alpha: lerp(a.color.alpha, b.color.alpha),
    }
}

pub(super) struct Gradient {
    pub(super) saved: Vec<GradientStop>,
    pub(super) draft: Vec<GradientStop>,
    active: RowKey,
    next_key: u64,
    offset: Control,
    add: Control,
    remove: Control,
    caption: NodeId,
}

impl Gradient {
    fn index(&self) -> usize {
        self.draft
            .iter()
            .position(|stop| stop.key == self.active)
            .expect("active gradient stop")
    }

    fn color(&self) -> Rgba {
        self.draft[self.index()].color
    }

    pub(super) fn preview(&mut self, color: Rgba) {
        let index = self.index();
        self.draft[index].color = color;
    }

    pub(super) fn sync(&self, scene: &mut Scene, widgets: &mut Widgets) -> Result<(), WidgetError> {
        let index = self.index();
        let offset = self.draft[index].offset;
        widgets.perform(
            scene,
            self.offset.id,
            ControlAction::SetValue(i32::from(offset)),
        )?;
        scene.invalidate_content(self.offset.node);
        widgets.perform(
            scene,
            self.add.id,
            ControlAction::SetEnabled(self.draft.len() < MAX),
        )?;
        widgets.perform(
            scene,
            self.remove.id,
            ControlAction::SetEnabled(self.draft.len() > 2),
        )?;
        widgets.set_label(
            scene,
            self.caption,
            format!(
                "Stop {} of {} · {:.1}%",
                index + 1,
                self.draft.len(),
                f64::from(offset) / 10.
            ),
        )
    }

    fn action(&mut self, part: Part, change: ControlChange) {
        let index = self.index();
        match (part, change) {
            (Part::StopOffset, ControlChange::Value(value)) => {
                let min = index.checked_sub(1).map_or(0, |i| self.draft[i].offset + 1);
                let max = self
                    .draft
                    .get(index + 1)
                    .map_or(END, |stop| stop.offset - 1);
                self.draft[index].offset = value.clamp(i32::from(min), i32::from(max)) as u16;
            }
            (Part::StopBrowse(next), ControlChange::Activated) => {
                let i = if next {
                    (index + 1) % self.draft.len()
                } else {
                    (index + self.draft.len() - 1) % self.draft.len()
                };
                self.active = self.draft[i].key;
            }
            (Part::StopAdd, ControlChange::Activated) if self.draft.len() < MAX => {
                let offset = std::iter::once(0)
                    .chain(self.draft.iter().map(|stop| stop.offset))
                    .zip(
                        self.draft
                            .iter()
                            .map(|stop| stop.offset)
                            .chain(std::iter::once(END)),
                    )
                    .max_by_key(|&(a, b)| b - a)
                    .map_or(0, |(a, b)| a + (b - a) / 2);
                let offset = if self.draft.iter().any(|stop| stop.offset == offset) {
                    (0..=END)
                        .find(|offset| !self.draft.iter().any(|stop| stop.offset == *offset))
                        .expect("free offset")
                } else {
                    offset
                };
                let color = sample_sorted(&self.draft, offset);
                while self
                    .draft
                    .iter()
                    .chain(&self.saved)
                    .any(|stop| stop.key == RowKey(self.next_key))
                {
                    self.next_key = self.next_key.wrapping_add(1);
                }
                self.active = RowKey(self.next_key);
                self.next_key = self.next_key.wrapping_add(1);
                self.draft.insert(
                    self.draft.partition_point(|stop| stop.offset < offset),
                    GradientStop {
                        key: self.active,
                        offset,
                        color,
                    },
                );
            }
            (Part::StopRemove, ControlChange::Activated) if self.draft.len() > 2 => {
                self.draft.remove(index);
                self.active = self.draft[index.min(self.draft.len() - 1)].key;
            }
            _ => {}
        }
    }
}

impl Builder<'_> {
    pub(super) fn gradient(
        &mut self,
        stops: Vec<GradientStop>,
    ) -> Result<(Gradient, [LayoutNode<'static>; 6]), WidgetError> {
        let first = stops[0];
        let (caption, title) = self.label("Gradient stops", 240, 19)?;
        let (offset, track) = self.control(
            Part::StopOffset,
            "Stop offset",
            ControlKind::Slider(SteppedValue {
                min: 0,
                max: i32::from(END),
                step: 1,
                value: i32::from(first.offset),
            }),
            240,
            26,
        )?;
        let (_, back) = self.control(Part::StopBrowse(false), "Previous", button(), 60, 24)?;
        let (_, next) = self.control(Part::StopBrowse(true), "Next", button(), 60, 24)?;
        let (add, add_leaf) = self.control(Part::StopAdd, "Add stop", button(), 60, 24)?;
        let (remove, remove_leaf) = self.control(Part::StopRemove, "Remove", button(), 60, 24)?;
        Ok((
            Gradient {
                draft: stops.clone(),
                saved: stops,
                active: first.key,
                next_key: 0,
                offset,
                add,
                remove,
                caption,
            },
            [title, track, back, next, add_leaf, remove_leaf],
        ))
    }
}

impl Widgets {
    /// Mount a separate transactional gradient editor reusing the compact color controls.
    pub fn mount_gradient_picker(
        &mut self,
        scene: &mut Scene,
        parent: Option<NodeId>,
        label: &str,
        mut stops: Vec<GradientStop>,
    ) -> Result<Picker, WidgetError> {
        if !valid(&stops) {
            return Err(WidgetError::InvalidPicker);
        }
        stops.sort_unstable_by_key(|stop| stop.offset);
        self.mount_anchored_picker(
            scene,
            parent,
            label,
            popover::PopupOptions {
                footer: true,
                saved_time: None,
                minimum_width: 214,
            },
            |widgets, scene, clip, footer| {
                let [apply, _] = footer.ok_or(WidgetError::InvalidPicker)?;
                widgets.mount_picker_body(scene, Some(clip), footer, |build| {
                    build.color_surface(stops[0].color, &[], apply, Some(stops))
                })
            },
        )
    }

    /// Committed stops in increasing offset order. Draft edits are private.
    pub fn gradient_stops(&self, scene: &Scene, node: NodeId) -> Option<&[GradientStop]> {
        let node = self.picker_editor(node);
        let picker = self.pickers.get(&node).filter(|p| p.live(scene, node))?;
        let Model::Color(color) = &picker.model else {
            return None;
        };
        Some(&color.gradient.as_ref()?.saved)
    }

    pub(super) fn is_gradient(&self, editor: NodeId) -> bool {
        matches!(self.pickers.get(&editor).map(|p| &p.model), Some(Model::Color(color)) if color.gradient.is_some())
    }

    pub(super) fn gradient_event(
        &mut self,
        scene: &mut Scene,
        editor: NodeId,
        part: Part,
        change: ControlChange,
    ) -> Result<Option<WidgetMessage>, WidgetError> {
        let Some(mut picker) = self.pickers.remove(&editor) else {
            return Ok(None);
        };
        let result: Result<_, WidgetError> = (|| {
            let Model::Color(color) = &mut picker.model else {
                return Ok(None);
            };
            #[cfg(feature = "text-widgets")]
            if let Some(hex) = color.hex
                && (hex.composing(self)
                    || (matches!(part, Part::Apply) && hex.read(self).is_none()))
            {
                return Ok(None);
            }
            let Some(gradient) = &mut color.gradient else {
                return Ok(None);
            };
            let mut changed = false;
            let closed = match (part, change) {
                (Part::Apply, ControlChange::Activated) => {
                    changed = gradient.saved != gradient.draft;
                    gradient.saved.clone_from(&gradient.draft);
                    true
                }
                (Part::Cancel, ControlChange::Activated) => {
                    gradient.draft.clone_from(&gradient.saved);
                    true
                }
                _ => {
                    gradient.action(part, change);
                    false
                }
            };
            if !gradient
                .draft
                .iter()
                .any(|stop| stop.key == gradient.active)
            {
                gradient.active = gradient.draft[0].key;
            }
            let value = gradient.color();
            if color.draft.current() != value {
                color.draft = ColorDraft::new(value);
                if let Some(hsv) = &mut color.hsv {
                    hsv.reset(value);
                }
            }
            picker.sync(scene, self)?;
            Ok(Some((closed, changed)))
        })();
        self.pickers.insert(editor, picker);
        let Some((closed, changed)) = result? else {
            return Ok(None);
        };
        let entry = self.picker_popover(editor).expect("gradient popup");
        let (popup, trigger) = (entry.popup, entry.trigger);
        if closed {
            self.sync_picker_popup_label(scene, editor)?;
            self.close_overlay(scene, popup)?;
        }
        Ok(changed.then_some(WidgetMessage::GradientChanged { node: trigger }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interpolates_straight_rgba_not_premultiplied_and_extends_ends() {
        let low = Rgba {
            red: 255,
            green: 0,
            blue: 0,
            alpha: 0,
        };
        let high = Rgba {
            red: 0,
            green: 0,
            blue: 255,
            alpha: 255,
        };
        let mut stops = [
            GradientStop {
                key: RowKey(5),
                offset: 800,
                color: high,
            },
            GradientStop {
                key: RowKey(1),
                offset: 200,
                color: low,
            },
        ];
        assert_eq!(sample_gradient(&stops, 0), Some(low));
        assert_eq!(sample_gradient(&stops, 1000), Some(high));
        assert_eq!(
            sample_gradient(&stops, 500),
            Some(Rgba {
                red: 128,
                green: 0,
                blue: 128,
                alpha: 128
            })
        );
        stops[0].offset = stops[1].offset;
        assert_eq!(sample_gradient(&stops, 500), None);
    }
}
