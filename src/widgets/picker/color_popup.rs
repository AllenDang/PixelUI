use super::*;

pub(in crate::widgets) enum ColorTrack<'a> {
    Hue,
    Opacity(Rgba),
    Gradient(&'a [GradientStop]),
}

impl ColorTrack<'_> {
    pub(in crate::widgets) fn sample(&self, unit: f64) -> Rgba {
        match *self {
            Self::Hue => hsv::hue_at(unit),
            Self::Opacity(rgb) => Rgba {
                alpha: (unit * 255.).round() as u8,
                ..rgb
            },
            Self::Gradient(stops) => gradient::sample_sorted(stops, (unit * 1000.).round() as u16),
        }
    }
}

impl Builder<'_> {
    pub(super) fn color_popup(
        &mut self,
        value: Rgba,
        palette: &[(&str, Rgba)],
        _apply: Control,
    ) -> Result<Mounted, WidgetError> {
        self.color_surface(value, palette, _apply, None)
    }

    pub(super) fn color_surface(
        &mut self,
        value: Rgba,
        palette: &[(&str, Rgba)],
        _apply: Control,
        stops: Option<Vec<GradientStop>>,
    ) -> Result<Mounted, WidgetError> {
        let mut rows = Vec::new();
        let (gradient, stop_buttons) = if let Some(stops) = stops {
            let (gradient, [title, track, buttons @ ..]) = self.gradient(stops)?;
            rows.extend([title, track]);
            (Some(Box::new(gradient)), Some(buttons))
        } else {
            (None, None)
        };
        if let Some(buttons) = &stop_buttons {
            rows.push(LayoutNode::Row {
                children: buttons,
                gap: 2,
            });
        }
        let (hsv, tracks) = self.hsv_popup(value)?;
        let (alpha, opacity) = self.control(
            Part::Channel(ColorChannel::Alpha),
            "Opacity",
            ControlKind::Slider(range(255, value.alpha)),
            240,
            25,
        )?;
        rows.extend(tracks);
        rows.push(opacity);
        #[cfg(feature = "text-widgets")]
        let exact = self.popup_color_entry(value)?;
        #[cfg(feature = "text-widgets")]
        {
            rows.push(LayoutNode::Strip {
                axis: StripAxis::Horizontal,
                children: &exact.fields,
                gap: GAP,
                stretch_child: 1,
            });
            rows.push(exact.hint());
        }
        let entries = self.color_palette(palette)?;
        if !entries.is_empty() {
            rows.push(LayoutNode::Grid {
                children: &entries,
                columns: 2,
                gap: GAP,
            });
        }
        #[cfg(feature = "text-widgets")]
        let hex = Some(self.bind_hex(&exact, _apply)?);
        self.measure(
            Model::Color(Color {
                draft: ColorDraft::new(value),
                swatches: None,
                channels: vec![(alpha, ColorChannel::Alpha)],
                #[cfg(feature = "text-widgets")]
                hex,
                hsv: Some(hsv),
                gradient,
            }),
            &LayoutNode::Column {
                children: &rows,
                gap: 3,
            },
        )
    }
}

impl Widgets {
    pub(in crate::widgets) fn picker_color_track(&self, node: NodeId) -> Option<ColorTrack<'_>> {
        let &(owner, part) = self.picker_parts.get(&node)?;
        let Model::Color(color) = &self.pickers.get(&owner)?.model else {
            return None;
        };
        if color.swatches.is_some() {
            return None;
        }
        match part {
            Part::Hsv(hsv::Axis::Hue) => Some(ColorTrack::Hue),
            Part::Channel(ColorChannel::Alpha) => Some(ColorTrack::Opacity(color.draft.current())),
            Part::StopOffset => color
                .gradient
                .as_ref()
                .map(|g| ColorTrack::Gradient(&g.draft)),
            _ => None,
        }
    }

    pub(in crate::widgets) fn picker_palette_swatch(&self, node: NodeId) -> Option<Rgba> {
        let &(owner, Part::Palette(value)) = self.picker_parts.get(&node)? else {
            return None;
        };
        self.picker_popover(owner).map(|_| value)
    }
}
