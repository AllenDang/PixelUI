use super::pixel::{fill, inset, marker, plate, slider, slider_axis, tone, unit};
use super::text_backend::FontEngine;
use super::*;
use crate::{raster::Canvas, scene::FillRect};

pub(crate) struct TextPainter {
    pub(super) backend: FontEngine,
    editor: text_field::EditorPainter,
}

impl TextPainter {
    pub(crate) fn new() -> Self {
        let backend = FontEngine::new();
        let mut backend = backend;
        Self {
            editor: text_field::EditorPainter::new(&mut backend),
            backend,
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn trim_raster_cache(&mut self) {
        // Keep system font matching and editor layout so typing after a pause remains warm.
        self.backend.trim_raster_cache();
    }

    pub(super) fn line(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        area: RectPx,
        clip: RectPx,
        style: (f32, Rgba, bool, f64),
    ) {
        self.label_text(canvas, text, area, clip, style, LabelLayout::default());
    }

    fn label_text(
        &mut self,
        canvas: &mut Canvas<'_>,
        text: &str,
        area: RectPx,
        clip: RectPx,
        style: (f32, Rgba, bool, f64),
        layout: LabelLayout,
    ) {
        let Some(clip) = area.intersect(clip) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let (size, ink, bitmap, scale) = style;
        if bitmap
            && super::bitmap::studio_formatted(
                canvas,
                text,
                area,
                clip,
                (ink, f64::from(size) / 8., false),
                layout,
            )
        {
            return;
        }
        if bitmap && super::bitmap::formatted(canvas, text, area, clip, (size, ink, scale), layout)
        {
            return;
        }
        if bitmap && !text.is_ascii() {
            self.backend.draw_studio_caption(
                canvas,
                text,
                area,
                clip,
                (ink, bitmap::StudioType::new(f64::from(size) / 8., false)),
                layout,
            );
        } else {
            self.backend
                .draw_label(canvas, text, area, clip, style, layout);
        }
    }
}

#[cfg(test)]
#[test]
fn shaped_label_wraps_and_leaves_no_layout_state_in_a_following_label() {
    let area = RectPx {
        left: 0,
        top: 0,
        right: 66,
        bottom: 100,
    };
    let mut painter = TextPainter::new();
    let extent = ExtentPx {
        width: 66,
        height: 100,
    };
    let mut pixels = vec![Pixel::TRANSPARENT; 6600];
    let mut canvas = Canvas::new(&mut pixels, extent, 66).unwrap();
    let style = (12., color(225, 195, 255), false, 1.);
    let text = "A VERY LONG LINE OF TEXT";
    painter.label_text(
        &mut canvas,
        text,
        area,
        area,
        style,
        LabelLayout {
            align: LabelAlign::Right,
            overflow: LabelOverflow::Wrap,
        },
    );
    assert!(painter.backend.label_metrics().0 >= 2);
    painter.label_text(
        &mut canvas,
        text,
        area,
        area,
        style,
        LabelLayout {
            align: LabelAlign::Left,
            overflow: LabelOverflow::Ellipsis,
        },
    );
    assert!(painter.backend.label_metrics().1 <= 66.);
    painter.line(&mut canvas, text, area, area, style);
    assert!(painter.backend.label_metrics().1 > 66.);
}

#[cfg(test)]
#[test]
fn mixed_asset_rows_keep_the_exact_english_prefix_at_each_dpi() {
    let mut painter = TextPainter::new();
    let ink = color(0, 0, 0);
    let prefix = "06  ";
    for scale in [1_f32, 1.25, 2.] {
        let extent = ExtentPx {
            width: (106. * scale).round() as u32,
            height: (22. * scale).round() as u32,
        };
        let area = extent.bounds().unwrap();
        let strike = bitmap::StudioType::new(f64::from(12. * scale) / 8., false);
        let prefix_width = prefix
            .chars()
            .map(|c| strike.advance(c).unwrap() as usize)
            .sum::<usize>();
        let digits_width = prefix_width - 2 * strike.advance(' ').unwrap() as usize;
        let stride = extent.width as usize;
        let mut draw = |text: &str, clip| {
            let mut frame = vec![Pixel::TRANSPARENT; stride * extent.height as usize];
            painter.line(
                &mut Canvas::new(&mut frame, extent, stride).unwrap(),
                text,
                area,
                clip,
                (12. * scale, ink, true, f64::from(scale)),
            );
            frame
        };
        let english = draw("06  GLASS", area);
        for text in ["06  火光", "06  紋様", "06  빛", "06  Русский", "06  हिन्दी"]
        {
            let full = draw(text, area);
            // Indic pre-base marks may overhang into the blank separating the
            // columns, but the original number glyphs must still be identical.
            let fixed_width = if text.ends_with("हिन्दी") {
                digits_width
            } else {
                prefix_width
            };
            for (latin, mixed) in english.chunks_exact(stride).zip(full.chunks_exact(stride)) {
                assert_eq!(
                    &latin[..fixed_width],
                    &mixed[..fixed_width],
                    "{text} at {scale}×"
                );
            }
            assert!(
                full.chunks_exact(stride)
                    .any(|row| row[prefix_width..].iter().any(|p| *p != Pixel::TRANSPARENT)),
                "missing suffix: {text}"
            );
            let damage = RectPx {
                left: 3,
                top: 5,
                right: area.right - 7,
                bottom: area.bottom - 3,
            };
            for (i, painted) in draw(text, damage).into_iter().enumerate() {
                let point = PointPx {
                    x: (i % stride) as i32,
                    y: (i / stride) as i32,
                };
                assert_eq!(
                    painted,
                    if damage.contains(point) {
                        full[i]
                    } else {
                        Pixel::TRANSPARENT
                    }
                );
            }
        }
    }
}

impl TextPainter {
    pub(crate) fn editor_anchor(
        &mut self,
        field: &mut TextField,
        bounds: RectPx,
        clip: RectPx,
        theme: Theme,
        scale: f64,
    ) -> Option<RectPx> {
        let layout = self
            .editor
            .layout(&mut self.backend, field, bounds, theme, scale)?;
        let anchor = layout.anchor(clip);
        field.remember_scroll(layout.offset());
        anchor
    }

    pub(crate) fn editor_hit(
        &mut self,
        field: &TextField,
        bounds: RectPx,
        point: PointPx,
        theme: Theme,
        scale: f64,
    ) -> Option<usize> {
        self.editor
            .layout(&mut self.backend, field, bounds, theme, scale)?
            .hit_point(point)
    }

    pub(crate) fn editor_motion(
        &mut self,
        field: &TextField,
        bounds: RectPx,
        motion: TextMotion,
        theme: Theme,
        scale: f64,
    ) -> Option<usize> {
        self.editor
            .layout(&mut self.backend, field, bounds, theme, scale)?
            .motion(field.editor().selection().caret, motion)
    }

    pub(crate) fn editor_scroll(
        &mut self,
        field: &TextField,
        bounds: RectPx,
        delta: (i32, i32),
        theme: Theme,
        scale: f64,
    ) -> Option<EditorWheel> {
        Some(
            self.editor
                .layout(&mut self.backend, field, bounds, theme, scale)?
                .wheel(delta.0, delta.1),
        )
    }
}

pub(crate) struct EditorWheel {
    pub offset: (i32, i32),
    pub remaining: (i32, i32),
}

impl Widgets {
    pub(crate) fn paint(
        &self,
        item: &FillRect,
        clip: RectPx,
        scale: f64,
        canvas: &mut Canvas<'_>,
        text: &mut TextPainter,
        (focused, scene): (bool, Option<&Scene>),
    ) -> Result<(), WidgetError> {
        let theme = self.text_theme(item.node);
        let bounds = item.layout_bounds;
        let Some(clip) = bounds.intersect(clip) else {
            return Ok(());
        };
        let Some(widget) = self.by_node.get(&item.node) else {
            self.custom.paint(
                item.node,
                CustomPaint {
                    canvas,
                    bounds,
                    clip,
                    scale,
                    focused,
                    text,
                    theme,
                },
            );
            return Ok(());
        };
        if self
            .range_handle_geometry(item.node, bounds, scale)
            .is_some()
        {
            return Ok(());
        }
        let grid = unit(scale);
        let control_scale = self.control_scale(scale);
        let font = f32::from(theme.font_size) * scale as f32;
        let pad = ((f64::from(theme.padding) * scale).round() as i32).max(3 * grid);
        let contents = RectPx {
            left: bounds.left.saturating_add(pad),
            right: bounds.right.saturating_sub(pad),
            ..bounds
        };
        let typography = |ink| (font, ink, theme.pixel_text, scale);
        let node_icon = self.icons.get(&item.node).copied();
        let paint_icon = |canvas: &mut Canvas<'_>, area, clip, appearance, icon_only| {
            node_icon.map_or(area, |icon| {
                icon.paint_label(canvas, area, clip, scale, appearance, icon_only)
            })
        };
        match widget {
            Widget::Label { text: label } => {
                let mut area = contents;
                if let Some(bottom) = self.paint_range_track(item.node, canvas, bounds, clip, scale)
                {
                    area.bottom = bottom;
                }
                let mut layout = LabelLayout::default();
                if let Some(format) = self.label_formats.get(&item.node) {
                    layout = format.layout;
                    if let Some(icon) = &format.icon
                        && node_icon.is_none()
                        && let Some((rect, left)) = icon.place(area, scale)
                    {
                        canvas.blit_nearest(&icon.image.pixmap()?, rect, clip);
                        area.left = left;
                    }
                }
                area = paint_icon(canvas, area, clip, (theme.text, true), label.is_empty());
                if let Some((size, attrs)) = self.picker_font_sample(item.node) {
                    if let Some(clip) = clip.intersect(area) {
                        text.backend.draw_shaped_label(
                            canvas,
                            label,
                            area,
                            clip,
                            (f32::from(size) * scale as f32, theme.text, attrs, None),
                            layout,
                        );
                    }
                    return Ok(());
                }
                if let Some(image) = self.asset_preview(item.node) {
                    let split = area
                        .bottom
                        .saturating_sub((font * 1.34).ceil() as i32)
                        .max(area.top);
                    super::grid::draw_image_fit(
                        canvas,
                        image,
                        RectPx {
                            bottom: split,
                            ..area
                        },
                        clip,
                    );
                    text.label_text(
                        canvas,
                        label,
                        RectPx { top: split, ..area },
                        clip,
                        typography(theme.text),
                        layout,
                    );
                    return Ok(());
                }
                text.label_text(canvas, label, area, clip, typography(theme.text), layout);
            }
            Widget::Group { label, kind } => {
                fill(canvas, bounds, clip, tone(theme.surface, -17));
                if matches!(kind, GroupKind::Form | GroupKind::Section)
                    && (!label.is_empty() || node_icon.is_some())
                {
                    let bottom = bounds
                        .top
                        .saturating_add((font * 1.5).ceil() as i32 + grid)
                        .min(bounds.bottom);
                    let area = paint_icon(
                        canvas,
                        RectPx { bottom, ..contents },
                        clip,
                        (theme.text, true),
                        label.is_empty(),
                    );
                    text.line(canvas, label, area, clip, typography(theme.text));
                }
            }
            Widget::Separator => {
                let top = ((i64::from(bounds.top) + i64::from(bounds.bottom) - i64::from(grid)) / 2)
                    .max(i64::from(bounds.top)) as i32;
                let rule = RectPx {
                    top,
                    bottom: top.saturating_add(grid),
                    ..contents
                };
                fill(canvas, rule, clip, theme.track);
            }
            Widget::TextField(field) => {
                plate(canvas, bounds, clip, theme.surface, grid, true);
                if let Some(icon) = field.icon()
                    && let Some((_, Some(rect))) = field.areas(bounds, theme, scale)
                {
                    icon.paint(canvas, rect, clip, theme.text, true);
                }
                if let Some(layout) =
                    text.editor
                        .layout(&mut text.backend, field, bounds, theme, scale)
                {
                    layout.paint(canvas, clip, theme, focused, &mut text.backend);
                }
            }
            Widget::Progress { label, value } => {
                let top = pixel::progress(
                    canvas,
                    contents,
                    clip,
                    grid,
                    [theme.surface, theme.accent],
                    *value,
                );
                let area = paint_icon(
                    canvas,
                    RectPx {
                        bottom: top,
                        ..contents
                    },
                    clip,
                    (theme.text, true),
                    label.is_empty(),
                );
                text.line(canvas, label, area, clip, typography(theme.text));
            }
            Widget::Spinner { label } => {
                let left = pixel::spinner(
                    canvas,
                    contents,
                    clip,
                    grid,
                    [theme.track, theme.accent],
                    self.spinner_step,
                );
                let area = paint_icon(
                    canvas,
                    RectPx { left, ..contents },
                    clip,
                    (theme.text, true),
                    false,
                );
                text.line(canvas, label, area, clip, typography(theme.text));
            }
            Widget::Status { label, kind } => {
                let (symbol, ink) = match kind {
                    StatusKind::Info => ("i", theme.text),
                    StatusKind::Success => ("+", theme.text),
                    StatusKind::Warning | StatusKind::Error => ("!", theme.text),
                    StatusKind::Empty => ("-", theme.muted_text),
                };
                if matches!(kind, StatusKind::Warning | StatusKind::Error) {
                    let middle =
                        pixel::edge((i64::from(bounds.top) + i64::from(bounds.bottom)) / 2);
                    fill(
                        canvas,
                        RectPx {
                            left: bounds.left.saturating_add(grid),
                            right: bounds.left.saturating_add(3 * grid),
                            top: middle.saturating_sub(3 * grid),
                            bottom: middle.saturating_add(3 * grid),
                        },
                        clip,
                        Theme::WARNING,
                    );
                }
                let area = if node_icon.is_some() {
                    paint_icon(canvas, contents, clip, (ink, true), label.is_empty())
                } else {
                    let left = contents
                        .left
                        .saturating_add((font.max(8.) as i32).saturating_add(3 * grid));
                    text.line(
                        canvas,
                        symbol,
                        RectPx {
                            right: left,
                            ..contents
                        },
                        clip,
                        typography(ink),
                    );
                    RectPx { left, ..contents }
                };
                text.line(canvas, label, area, clip, typography(theme.text));
            }
            Widget::Swatch { label, color } => {
                let left = pixel::swatch(canvas, contents, clip, grid, theme.surface, *color);
                let area = paint_icon(
                    canvas,
                    RectPx { left, ..contents },
                    clip,
                    (theme.text, true),
                    false,
                );
                text.line(canvas, label, area, clip, typography(theme.text));
            }
            Widget::Image(image) => canvas.blit_nearest(&image.pixmap()?, bounds, clip),
            Widget::Overlay(OverlayKind::Menu) => {
                fill(canvas, bounds, clip, theme.text);
                fill(canvas, inset(bounds, grid), clip, theme.surface);
            }
            Widget::Overlay(_) => plate(canvas, bounds, clip, theme.surface, grid, false),
            Widget::Tooltip { text: label } => {
                plate(canvas, bounds, clip, Theme::OAT, grid, false);
                let area = paint_icon(canvas, contents, clip, (theme.text, true), label.is_empty());
                text.line(canvas, label, area, clip, typography(theme.text));
            }
            Widget::Table(table) => {
                table.paint(canvas, bounds, clip, scale, (theme, focused), text)
            }
            Widget::Outline(outline) => outline.paint(
                canvas,
                bounds,
                clip,
                scale,
                (theme, self.item_icons.get(&item.node)),
                text,
            ),
            Widget::Splitter(split) => split.paint(canvas, bounds, clip, scale, theme),
            Widget::VirtualGrid(grid) => grid.paint(
                canvas,
                bounds,
                clip,
                scale,
                (theme, self.item_icons.get(&item.node)),
                text,
            ),
            Widget::ScrollArea(area) => area.paint(canvas, bounds, clip, scale, theme),
            Widget::PixelCanvas(view) => view.paint(
                canvas,
                bounds,
                clip,
                scale,
                [tone(theme.surface, -40), tone(theme.surface, -27)],
            ),
            Widget::List(list) => {
                canvas.fill(clip, theme.surface);
                let visible = list.visible_rows(bounds, clip, scale);
                let chips = self.is_select_chip_list(item.node);
                let icons = self.item_icons.get(&item.node);
                for index in visible.range.clone() {
                    let row = visible.rect(bounds, index);
                    let Some(row_index) = list.source_at(index as usize) else {
                        continue;
                    };
                    let section = list.is_section(row_index);
                    let selected = list.is_selected(row_index);
                    let label = list.label(row_index).expect("live list row");
                    if chips {
                        pixel::plate(
                            canvas,
                            inset(row, grid),
                            clip,
                            theme.surface,
                            grid,
                            selected,
                        );
                    } else if section {
                        fill(canvas, row, clip, tone(theme.surface, -24));
                    } else if selected {
                        fill(canvas, row, clip, theme.pressed);
                        let stripe = RectPx {
                            left: row.left.saturating_add(3 * grid),
                            right: row.left.saturating_add(5 * grid).min(row.right),
                            top: row.top.saturating_add(2 * grid),
                            bottom: row.bottom.saturating_sub(2 * grid),
                        };
                        fill(canvas, stripe, clip, theme.accent);
                    } else if index % 2 != 0 {
                        fill(canvas, row, clip, tone(theme.surface, -7));
                    }
                    let label = if chips {
                        format!("× {label}").into()
                    } else {
                        std::borrow::Cow::Borrowed(label)
                    };
                    let enabled = !list.is_disabled_row(row_index);
                    let ink = if section {
                        theme.accent
                    } else if enabled {
                        theme.text
                    } else {
                        theme.muted_text
                    };
                    let area = RectPx {
                        left: contents.left,
                        right: contents.right,
                        ..row
                    };
                    let area = icons
                        .and_then(|icons| {
                            self.list_row_key(item.node, row_index)
                                .and_then(|key| icons.get(&key))
                        })
                        .map_or(area, |style| {
                            style.paint_label(
                                canvas,
                                area,
                                clip,
                                scale,
                                (ink, enabled),
                                label.is_empty(),
                            )
                        });
                    text.line(canvas, &label, area, clip, typography(ink));
                    if focused && (chips || list.is_multiple()) && list.selected == Some(row_index)
                    {
                        pixel::focus(canvas, row, clip, scale, theme.text);
                    }
                }
                if let Some(slot) = self
                    .list_press
                    .filter(|press| press.node == item.node)
                    .and_then(|press| press.insertion)
                {
                    let y = list.insertion_y(slot, bounds, scale);
                    let bottom = y.saturating_add(grid).min(bounds.bottom);
                    fill(
                        canvas,
                        RectPx {
                            top: y.saturating_sub(grid).max(bounds.top),
                            bottom,
                            ..bounds
                        },
                        clip,
                        theme.accent,
                    );
                }
                let seam = RectPx {
                    left: bounds.right.saturating_sub(grid),
                    ..bounds
                };
                fill(canvas, seam, clip, tone(theme.surface, -29));
            }
            Widget::Control { .. } | Widget::CommandItem { .. } => {
                let (id, label, skin) = self.control_parts(item.node).expect("registered control");
                let spec = self
                    .controls
                    .state(id)
                    .expect("bound control has a semantic model");
                let pressed = self.pressed.filter(|press| press.node == item.node);
                let down = spec.enabled
                    && (pressed.is_some_and(|press| press.step.is_none())
                        || self.key_press.is_some_and(|press| press.node == item.node));
                let heading = self.menu_bar(item.node).is_some();
                let menu_row = scene
                    .and_then(|scene| self.placement_scope(scene, item.node))
                    .is_some_and(|root| {
                        matches!(
                            self.by_node.get(&root),
                            Some(Widget::Overlay(OverlayKind::Menu))
                        )
                    });
                let flat_menu = heading || menu_row;
                let active_menu = if heading {
                    self.overlay.and_then(|root| self.menu_bar_heading(root)) == Some(item.node)
                } else {
                    self.hovered_control == Some(item.node)
                };
                let reverse = flat_menu && spec.enabled && (active_menu || down);
                let selected = matches!(
                    spec.kind,
                    ControlKind::Radio { selected: true, .. }
                        | ControlKind::Segment { selected: true, .. }
                        | ControlKind::Tab { selected: true, .. }
                );
                let engaged = spec.enabled && (down || selected);
                let mut face = pixel::button_face(
                    theme,
                    engaged,
                    spec.enabled,
                    self.hovered_control == Some(item.node),
                );
                if flat_menu {
                    face = if reverse { theme.text } else { theme.surface };
                    let row = if heading {
                        bounds
                    } else {
                        RectPx {
                            left: bounds.left.saturating_add(grid),
                            right: bounds.right.saturating_sub(grid),
                            ..bounds
                        }
                    };
                    fill(canvas, row, clip, face);
                } else {
                    if spec.enabled && !engaged && skin.is_none() {
                        use crate::controls::ButtonStyle;
                        face = match spec.kind {
                            ControlKind::Button(ButtonStyle::Primary) => tone(theme.surface, -36),
                            ControlKind::Button(ButtonStyle::Destructive) => Theme::OAT,
                            _ if self.picker_range_day(item.node) => Theme::SAGE,
                            _ => face,
                        };
                    }
                    plate(canvas, bounds, clip, face, grid, engaged);
                }
                if let Some(skin) = skin
                    && spec.enabled
                    && !down
                {
                    canvas.blit_nine_slice(&skin.image.pixmap()?, bounds, skin.insets, clip)?;
                }
                let ink = if reverse {
                    theme.surface
                } else if spec.enabled {
                    if spec.kind == ControlKind::Link {
                        theme.accent
                    } else {
                        theme.text
                    }
                } else {
                    theme.muted_text
                };
                let mut area = contents;
                match spec.kind {
                    ControlKind::Check { checked }
                    | ControlKind::Radio {
                        selected: checked, ..
                    } => {
                        let height = i64::from(bounds.bottom) - i64::from(bounds.top);
                        let pitch = control_scale
                            .clamp(1., 64.)
                            .min((height as f64 / 9.).max(1.));
                        let side = (9. * pitch).round() as i32;
                        let top = bounds
                            .top
                            .saturating_add(((height - i64::from(side)).max(0) / 2) as i32);
                        let icon = RectPx {
                            left: contents.left,
                            top,
                            right: contents.left.saturating_add(side),
                            bottom: top.saturating_add(side),
                        };
                        marker(
                            canvas,
                            icon,
                            clip,
                            pitch,
                            [
                                if spec.enabled { ink } else { theme.track },
                                if flat_menu { face } else { theme.surface },
                                ink,
                            ],
                            matches!(spec.kind, ControlKind::Radio { .. }),
                            checked,
                        );
                        area.left = icon.right.saturating_add(3 * grid);
                    }
                    ControlKind::Toggle { checked } => {
                        let on = if spec.enabled {
                            theme.accent
                        } else {
                            theme.track
                        };
                        area.left = pixel::toggle(
                            canvas,
                            contents,
                            clip,
                            grid,
                            [theme.track, on, ink],
                            checked,
                        );
                    }
                    ControlKind::Stepper(value) => {
                        let parts = pixel::stepper_parts(bounds, control_scale);
                        for (direction, button, at_limit) in [
                            (
                                StepDirection::Decrease,
                                parts.minus,
                                value.value == value.min,
                            ),
                            (
                                StepDirection::Increase,
                                parts.plus,
                                value.value == value.max,
                            ),
                        ] {
                            let active = spec.enabled && !at_limit;
                            let armed = active
                                && pressed.is_some_and(|press| press.step == Some(direction));
                            let step_face = pixel::button_face(theme, armed, active, false);
                            plate(canvas, button, clip, step_face, grid, armed);
                            text.label_text(
                                canvas,
                                if direction == StepDirection::Increase {
                                    "+"
                                } else {
                                    "−"
                                },
                                button,
                                clip,
                                typography(if active { ink } else { theme.muted_text }),
                                LabelLayout {
                                    align: LabelAlign::Center,
                                    overflow: LabelOverflow::Clip,
                                },
                            );
                        }
                        let sep = if label.is_empty() { "" } else { " " };
                        fill(canvas, inset(parts.number, grid), clip, theme.text);
                        fill(
                            canvas,
                            inset(parts.number, 2 * grid),
                            clip,
                            if spec.enabled {
                                theme.surface
                            } else {
                                theme.disabled
                            },
                        );
                        let number =
                            paint_icon(canvas, parts.number, clip, (ink, spec.enabled), false);
                        text.label_text(
                            canvas,
                            &format!("{label}{sep}{}", value.value),
                            number,
                            clip,
                            typography(ink),
                            LabelLayout {
                                align: LabelAlign::Center,
                                overflow: LabelOverflow::Clip,
                            },
                        );
                        return Ok(());
                    }
                    ControlKind::Slider(value) => {
                        let axis = slider_axis(bounds, scale, theme.padding);
                        let accent = if spec.enabled {
                            theme.accent
                        } else {
                            theme.track
                        };
                        area.bottom = if let Some(track) = self.picker_color_track(item.node) {
                            pixel::color_slider(canvas, axis, clip, value, grid, face, track)
                        } else {
                            slider(
                                canvas,
                                axis,
                                clip,
                                value,
                                grid,
                                [face, theme.track, accent],
                                down,
                            )
                        };
                    }
                    ControlKind::Segment { selected, .. } | ControlKind::Tab { selected, .. } => {
                        if selected {
                            let base = inset(bounds, grid);
                            let stripe = RectPx {
                                top: base.bottom.saturating_sub(2 * grid).max(base.top),
                                ..base
                            };
                            fill(
                                canvas,
                                stripe,
                                clip,
                                if spec.enabled {
                                    theme.accent
                                } else {
                                    theme.track
                                },
                            );
                        }
                    }
                    ControlKind::Disclosure { expanded } => {
                        let left = area
                            .left
                            .saturating_add((font.max(8.) as i32).saturating_add(3 * grid));
                        text.line(
                            canvas,
                            if expanded { "v" } else { ">" },
                            RectPx {
                                right: left.min(area.right),
                                ..area
                            },
                            clip,
                            typography(ink),
                        );
                        area.left = left;
                    }
                    ControlKind::Button(_) | ControlKind::Link => {
                        if down && !flat_menu {
                            area.left = area.left.saturating_add(grid);
                            area.top = area.top.saturating_add(grid);
                            area.bottom = area.bottom.saturating_add(grid);
                        }
                        if spec.kind == ControlKind::Link {
                            area.right = pixel::link_arrow(canvas, area, clip, grid, ink);
                        } else if self.dropdowns.contains_key(&id)
                            || self.picker_aliases.contains_key(&item.node)
                        {
                            area.right = pixel::menu_chevron(canvas, area, clip, grid, ink);
                        }
                        if let Some(color) = self
                            .picker_popup_swatch(item.node)
                            .or_else(|| self.picker_palette_swatch(item.node))
                        {
                            area.left =
                                pixel::swatch(canvas, area, clip, grid, theme.surface, color);
                        }
                    }
                }
                if let Some(clip) = inset(bounds, grid).intersect(clip) {
                    let is_segment = matches!(spec.kind, ControlKind::Segment { .. });
                    if is_segment {
                        area = inset(bounds, 2 * grid);
                    }
                    area = paint_icon(canvas, area, clip, (ink, spec.enabled), label.is_empty());
                    let centered_button = !flat_menu
                        && matches!(spec.kind, ControlKind::Button(_) | ControlKind::Tab { .. })
                        && node_icon.is_none();
                    if is_segment || centered_button {
                        text.label_text(
                            canvas,
                            label,
                            area,
                            clip,
                            typography(ink),
                            LabelLayout {
                                align: LabelAlign::Center,
                                overflow: LabelOverflow::Clip,
                            },
                        );
                    } else if theme.pixel_text
                        && !flat_menu
                        && matches!(spec.kind, ControlKind::Check { .. })
                    {
                        let size = f64::from(font) / 8.;
                        let layout = LabelLayout::default();
                        if !bitmap::studio_formatted(
                            canvas,
                            label,
                            area,
                            clip,
                            (ink, size, true),
                            layout,
                        ) {
                            if label.is_ascii() {
                                text.line(canvas, label, area, clip, typography(ink));
                            } else {
                                text.backend.draw_studio_caption(
                                    canvas,
                                    label,
                                    area,
                                    clip,
                                    (ink, bitmap::StudioType::new(size, true)),
                                    layout,
                                );
                            }
                        }
                    } else {
                        text.line(canvas, label, area, clip, typography(ink));
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn paint_focus(
        &self,
        canvas: &mut Canvas<'_>,
        bounds: RectPx,
        clip: RectPx,
        scale: f64,
    ) {
        pixel::studio_focus(canvas, bounds, clip, scale);
    }
}
