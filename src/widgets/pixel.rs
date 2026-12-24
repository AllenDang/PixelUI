//! Pixel-grid chrome, shared by controls and the desktop focus treatment.

use crate::{
    controls::{StepDirection, SteppedValue},
    raster::Canvas,
    scene::{PointPx, RectPx, Rgba},
};

pub(super) fn edge(value: i64) -> i32 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

pub(super) fn unit(scale: f64) -> i32 {
    scale.round().clamp(1., 8.) as i32
}

pub(super) fn tone(color: Rgba, delta: i16) -> Rgba {
    let adjust = |value: u8| (i16::from(value) + delta).clamp(0, 255) as u8;
    Rgba {
        red: adjust(color.red),
        green: adjust(color.green),
        blue: adjust(color.blue),
        alpha: color.alpha,
    }
}

pub(super) fn inset(area: RectPx, n: i32) -> RectPx {
    RectPx {
        left: area.left.saturating_add(n),
        right: area.right.saturating_sub(n),
        top: area.top.saturating_add(n),
        bottom: area.bottom.saturating_sub(n),
    }
}

// All widget painters use the same clipped rectangle operation.
pub(super) fn fill(canvas: &mut Canvas<'_>, area: RectPx, clip: RectPx, color: Rgba) {
    if let Some(part) = area.intersect(clip) {
        canvas.fill(part, color);
    }
}

/// One in four dots, pinned to the track rather than to the damage rectangle.
pub(super) fn stipple(
    canvas: &mut Canvas<'_>,
    bounds: RectPx,
    clip: RectPx,
    grid: i32,
    colors: [Rgba; 2],
) {
    let Some(clip) = bounds.intersect(clip) else {
        return;
    };
    canvas.fill(clip, colors[0]);
    let period = 2 * i64::from(grid);
    let first = |start: i32, low: i32| {
        let (start, low) = (i64::from(start), i64::from(low));
        low + (start - low).div_euclid(period) * period
    };
    for y in (first(clip.top, bounds.top)..i64::from(clip.bottom)).step_by(period as usize) {
        for x in (first(clip.left, bounds.left)..i64::from(clip.right)).step_by(period as usize) {
            fill(
                canvas,
                RectPx {
                    left: edge(x),
                    right: edge(x + i64::from(grid)),
                    top: edge(y),
                    bottom: edge(y + i64::from(grid)),
                },
                clip,
                colors[1],
            );
        }
    }
}

/// Crisp raised controls: a stepped black rim, highlight, bevel, and cast shadow.
pub(super) fn plate(
    canvas: &mut Canvas<'_>,
    bounds: RectPx,
    clip: RectPx,
    face: Rgba,
    grid: i32,
    pressed: bool,
) {
    let Some(clip) = bounds.intersect(clip) else {
        return;
    };
    let [ink, light, shade, cast] = [
        super::color(0, 0, 0),
        super::color(255, 255, 255),
        super::color(124, 124, 124),
        super::color(105, 101, 97),
    ];
    let w = i64::from(bounds.right) - i64::from(bounds.left);
    let h = i64::from(bounds.bottom) - i64::from(bounds.top);
    let g = grid.min((w.min(h) / 7) as i32);
    if g == 0 {
        canvas.fill(clip, face);
        return;
    }
    let band = |canvas: &mut Canvas<'_>, left_pad, right_pad, top, bottom, color| {
        fill(
            canvas,
            RectPx {
                left: bounds.left + left_pad,
                right: bounds.right - right_pad,
                top,
                bottom,
            },
            clip,
            color,
        );
    };
    let top = bounds.top + if pressed { g } else { 0 };
    let bottom = bounds.bottom - g;
    // The cast shadow stays put when the front face moves down on press.
    band(canvas, 2 * g, 2 * g, bottom - g, bounds.bottom, cast);
    band(canvas, 2 * g, 2 * g, top, bottom, ink);
    band(canvas, g, g, top + g, bottom - g, ink);
    band(canvas, 0, 0, top + 2 * g, bottom - 2 * g, ink);
    band(
        canvas,
        2 * g,
        2 * g,
        top + g,
        bottom - g,
        if pressed { shade } else { light },
    );
    band(
        canvas,
        g,
        g,
        top + 2 * g,
        bottom - 3 * g,
        if pressed { shade } else { light },
    );
    band(
        canvas,
        2 * g,
        2 * g,
        bottom - 2 * g,
        bottom - g,
        if pressed { light } else { shade },
    );
    band(canvas, 2 * g, 2 * g, top + 2 * g, bottom - 2 * g, face);
    if !pressed {
        band(
            canvas,
            2 * g,
            3 * g,
            bottom - 3 * g,
            bottom - 2 * g,
            tone(face, -25),
        );
    }
}

pub(super) fn button_face(theme: super::Theme, pressed: bool, enabled: bool, hot: bool) -> Rgba {
    match (enabled, pressed, hot) {
        (false, _, _) => theme.disabled,
        (true, true, _) => theme.pressed,
        (true, false, true) => tone(theme.surface, -33),
        _ => tone(theme.surface, -57),
    }
}

pub(super) fn studio_focus(canvas: &mut Canvas<'_>, bounds: RectPx, clip: RectPx, scale: f64) {
    let grid = unit(scale);
    let b = inset(bounds, grid);
    if b.right.saturating_sub(b.left) <= 2 * grid || b.bottom.saturating_sub(b.top) <= 2 * grid {
        return;
    }
    let ink = super::Theme::FOCUS;
    for edge in [
        RectPx {
            bottom: b.top + grid,
            ..b
        },
        RectPx {
            top: b.bottom - grid,
            ..b
        },
        RectPx {
            right: b.left + grid,
            ..b
        },
        RectPx {
            left: b.right - grid,
            ..b
        },
    ] {
        fill(canvas, edge, clip, ink);
    }
}

pub(super) fn marker(
    canvas: &mut Canvas<'_>,
    bounds: RectPx,
    clip: RectPx,
    pitch: f64,
    colors: [Rgba; 3],
    radio: bool,
    marked: bool,
) {
    let [rim, face, ink] = colors;
    let origin = |x: i32, y: i32| {
        (
            bounds
                .left
                .saturating_add((f64::from(x) * pitch).round() as i32),
            bounds
                .top
                .saturating_add((f64::from(y) * pitch).round() as i32),
        )
    };
    let row = |canvas: &mut Canvas<'_>, y, first, end, color| {
        let ((left, top), (right, bottom)) = (origin(first, y), origin(end, y + 1));
        fill(
            canvas,
            RectPx {
                left,
                top,
                right,
                bottom,
            },
            clip,
            color,
        );
    };
    if radio {
        for (y, first) in [3, 2, 1, 0, 0, 0, 1, 2, 3].into_iter().enumerate() {
            row(canvas, y as i32, first, 9 - first, rim);
            if (1..8).contains(&y) {
                row(canvas, y as i32, first + 1, 8 - first, face);
            }
        }
        if marked {
            for (y, first) in [(2, 4), (3, 3), (4, 2), (5, 3), (6, 4)] {
                row(canvas, y, first, 9 - first, ink);
            }
        }
    } else {
        fill(canvas, bounds, clip, rim);
        let ((left, top), (right, bottom)) = (origin(1, 1), origin(8, 8));
        fill(
            canvas,
            RectPx {
                left,
                top,
                right,
                bottom,
            },
            clip,
            face,
        );
        if marked {
            for (y, first, end) in [(2, 6, 8), (3, 5, 7), (4, 2, 6), (5, 2, 5), (6, 3, 4)] {
                row(canvas, y, first, end, ink);
            }
        }
    }
}

/// Same horizontal interval for the drawn slider grip center and pointer routing.
pub(super) fn slider_axis(bounds: RectPx, scale: f64, padding: u16) -> RectPx {
    let grid = unit(scale);
    let width = bounds.right.saturating_sub(bounds.left).max(1);
    let pad = (f64::from(padding) * scale).round() as i32;
    let margin = pad.max(3 * grid).min((width - 1) / 2);
    RectPx {
        left: bounds.left.saturating_add(margin),
        right: bounds.right.saturating_sub(margin),
        ..bounds
    }
}

pub(super) fn slider(
    canvas: &mut Canvas<'_>,
    axis: RectPx,
    clip: RectPx,
    slider: SteppedValue,
    grid: i32,
    colors: [Rgba; 3],
    active: bool,
) -> i32 {
    let [surface, track, accent] = colors;
    let y = axis.bottom.saturating_sub(6 * grid);
    let center = slider_center(axis, slider);
    let rail = RectPx {
        top: y.saturating_sub(2 * grid),
        bottom: y.saturating_add(2 * grid),
        ..axis
    };
    fill(canvas, rail, clip, tone(surface, -45));
    fill(
        canvas,
        RectPx {
            top: y.saturating_sub(grid),
            bottom: y.saturating_add(grid),
            ..rail
        },
        clip,
        track,
    );
    fill(
        canvas,
        RectPx {
            right: center,
            top: y.saturating_sub(grid),
            bottom: y.saturating_add(grid),
            ..rail
        },
        clip,
        accent,
    );
    let grip = RectPx {
        left: center.saturating_sub(3 * grid),
        right: center.saturating_add(3 * grid + 1),
        top: y.saturating_sub(5 * grid),
        bottom: y.saturating_add(4 * grid),
    };
    plate(canvas, grip, clip, accent, grid, active);
    fill(
        canvas,
        RectPx {
            left: center,
            right: center.saturating_add(grid),
            top: y.saturating_sub(2 * grid),
            bottom: y.saturating_add(grid),
        },
        clip,
        tone(accent, -38),
    );
    grip.top
}

pub(super) fn slider_center(axis: RectPx, slider: SteppedValue) -> i32 {
    let left = axis.left;
    let end = axis.right.saturating_sub(1).max(left);
    let width = u64::from(end.abs_diff(left));
    let span = (i64::from(slider.max) - i64::from(slider.min)).max(1) as u64;
    let value = (i64::from(slider.value) - i64::from(slider.min)) as u64;
    let product = width * value;
    edge(i64::from(left) + (product / span + u64::from(product % span * 2 >= span)) as i64)
}

pub(super) fn color_slider(
    canvas: &mut Canvas<'_>,
    axis: RectPx,
    clip: RectPx,
    slider: SteppedValue,
    grid: i32,
    surface: Rgba,
    track: super::picker::ColorTrack<'_>,
) -> i32 {
    let black = Rgba {
        red: 0,
        green: 0,
        blue: 0,
        alpha: 255,
    };
    let white = Rgba {
        red: 255,
        green: 255,
        blue: 255,
        alpha: 255,
    };
    let y = axis.bottom.saturating_sub(6 * grid);
    let rail = RectPx {
        top: y.saturating_sub(4 * grid),
        bottom: y.saturating_add(4 * grid),
        ..axis
    };
    fill(canvas, rail, clip, tone(surface, -45));
    let inside = RectPx {
        top: rail.top.saturating_add(grid),
        bottom: rail.bottom.saturating_sub(grid),
        ..rail
    };
    if let Some(visible) = inside.intersect(clip) {
        let width = f64::from(
            axis.right
                .saturating_sub(axis.left)
                .saturating_sub(1)
                .max(1),
        );
        let pitch = 3 * grid;
        let opacity = !matches!(track, super::picker::ColorTrack::Hue);
        for x in visible.left..visible.right {
            let dx = x.saturating_sub(axis.left);
            let strip = RectPx {
                left: x,
                right: x + 1,
                ..inside
            };
            if opacity {
                let odd = dx / pitch % 2 != 0;
                let shades = [tone(surface, -40), tone(surface, 40)];
                let middle = inside.top.saturating_add(pitch);
                fill(
                    canvas,
                    RectPx {
                        bottom: middle,
                        ..strip
                    },
                    clip,
                    shades[usize::from(odd)],
                );
                fill(
                    canvas,
                    RectPx {
                        top: middle,
                        ..strip
                    },
                    clip,
                    shades[usize::from(!odd)],
                );
            }
            fill(canvas, strip, clip, track.sample(f64::from(dx) / width));
        }
    }
    let center = slider_center(axis, slider);
    let grip = RectPx {
        left: center.saturating_sub(2 * grid),
        right: center.saturating_add(2 * grid + 1),
        top: rail.top,
        bottom: rail.bottom,
    };
    fill(canvas, grip, clip, black);
    fill(canvas, inset(grip, grid), clip, white);
    grip.top
}

pub(super) struct StepperParts {
    pub(super) minus: RectPx,
    pub(super) number: RectPx,
    pub(super) plus: RectPx,
}

impl StepperParts {
    pub(super) fn direction(&self, point: PointPx) -> Option<StepDirection> {
        if self.minus.contains(point) {
            Some(StepDirection::Decrease)
        } else if self.plus.contains(point) {
            Some(StepDirection::Increase)
        } else {
            None
        }
    }
}

pub(super) fn stepper_parts(bounds: RectPx, scale: f64) -> StepperParts {
    let inner = inset(bounds, unit(scale));
    let width = inner.right.saturating_sub(inner.left).max(0);
    let cap = (scale * 24.).round().max(1.) as i32;
    let cap = cap.min(width / 3);
    StepperParts {
        minus: RectPx {
            right: inner.left.saturating_add(cap),
            ..inner
        },
        plus: RectPx {
            left: inner.right.saturating_sub(cap),
            ..inner
        },
        number: RectPx {
            left: inner.left.saturating_add(cap),
            right: inner.right.saturating_sub(cap),
            ..inner
        },
    }
}

pub(super) fn toggle(
    canvas: &mut Canvas<'_>,
    area: RectPx,
    clip: RectPx,
    grid: i32,
    colors: [Rgba; 3],
    checked: bool,
) -> i32 {
    let [rail, on, handle] = colors;
    let height = area.bottom.saturating_sub(area.top).max(0);
    let side = (8 * grid).min(height);
    let top = area.top.saturating_add((height - side) / 2);
    let right = area.left.saturating_add(side * 2);
    let track = RectPx {
        left: area.left,
        top,
        right,
        bottom: top.saturating_add(side),
    };
    plate(
        canvas,
        track,
        clip,
        if checked { on } else { rail },
        grid,
        true,
    );
    let x = if checked {
        right.saturating_sub(side)
    } else {
        area.left
    };
    let grip = inset(
        RectPx {
            left: x,
            right: x.saturating_add(side),
            ..track
        },
        grid * 2,
    );
    fill(canvas, grip, clip, handle);
    right.saturating_add(grid * 3)
}

pub(super) fn progress(
    canvas: &mut Canvas<'_>,
    area: RectPx,
    clip: RectPx,
    grid: i32,
    colors: [Rgba; 2],
    value: super::Progress,
) -> i32 {
    let top = area.bottom.saturating_sub(grid * 5).max(area.top);
    let track = RectPx { top, ..area };
    let [surface, accent] = colors;
    fill(canvas, track, clip, tone(surface, -43));
    let inner = inset(track, grid);
    if inner.intersect(track).is_some() {
        let width = u64::from(inner.right.abs_diff(inner.left));
        let filled = (width * u64::from(value.completed) / u64::from(value.total)) as i64;
        let bar = RectPx {
            right: edge(i64::from(inner.left) + filled),
            ..inner
        };
        fill(canvas, bar, clip, accent);
    }
    top
}

pub(crate) fn focus(canvas: &mut Canvas<'_>, bounds: RectPx, clip: RectPx, scale: f64, ink: Rgba) {
    let grid = unit(scale);
    let inside = inset(bounds, 4 * grid);
    let w = inside.right.saturating_sub(inside.left);
    let h = inside.bottom.saturating_sub(inside.top);
    let arm = if w.min(h) < 20 * grid { 4 } else { 6 };
    let len = (arm * grid).min(w / 2).min(h / 2);
    if len < grid {
        return;
    }
    for (left, top) in [
        (inside.left, inside.top),
        (inside.right - len, inside.top),
        (inside.left, inside.bottom - len),
        (inside.right - len, inside.bottom - len),
    ] {
        let horizontal_y = if top == inside.top {
            top
        } else {
            inside.bottom - grid
        };
        let vertical_x = if left == inside.left {
            left
        } else {
            inside.right - grid
        };
        fill(
            canvas,
            RectPx {
                left,
                top: horizontal_y,
                right: left + len,
                bottom: horizontal_y + grid,
            },
            clip,
            ink,
        );
        fill(
            canvas,
            RectPx {
                left: vertical_x,
                top,
                right: vertical_x + grid,
                bottom: top + len,
            },
            clip,
            ink,
        );
    }
}

pub(super) fn link_arrow(
    canvas: &mut Canvas<'_>,
    area: RectPx,
    clip: RectPx,
    grid: i32,
    ink: Rgba,
) -> i32 {
    let left = area.right.saturating_sub(5 * grid);
    let top = edge((i64::from(area.top) + i64::from(area.bottom) - i64::from(5 * grid)) / 2);
    if let Some(clip) = area.intersect(clip) {
        for (dx, dy) in [
            (2, 0),
            (3, 0),
            (4, 0),
            (3, 1),
            (4, 1),
            (2, 2),
            (4, 2),
            (1, 3),
            (0, 4),
        ] {
            let x = left.saturating_add(dx * grid);
            let y = top.saturating_add(dy * grid);
            fill(
                canvas,
                RectPx {
                    left: x,
                    top: y,
                    right: x.saturating_add(grid),
                    bottom: y.saturating_add(grid),
                },
                clip,
                ink,
            );
        }
    }
    left.saturating_sub(2 * grid)
}

pub(super) fn swatch(
    canvas: &mut Canvas<'_>,
    area: RectPx,
    clip: RectPx,
    grid: i32,
    base: Rgba,
    color: Rgba,
) -> i32 {
    let pitch = (4 * grid)
        .min(area.bottom.saturating_sub(area.top).max(0) / 2)
        .min(area.right.saturating_sub(area.left).max(0) / 4);
    if pitch == 0 {
        return area.left;
    }
    let top = edge((i64::from(area.top) + i64::from(area.bottom)) / 2).saturating_sub(pitch);
    let right = area.left.saturating_add(4 * pitch);
    let dark = tone(base, -40);
    let light = tone(base, 40);
    for row in 0..2 {
        for col in 0..4 {
            let left = area.left.saturating_add(col * pitch);
            let top = top.saturating_add(row * pitch);
            let cell = RectPx {
                left,
                top,
                right: left.saturating_add(pitch),
                bottom: top.saturating_add(pitch),
            };
            fill(
                canvas,
                cell,
                clip,
                if (row + col) % 2 == 0 { dark } else { light },
            );
            fill(canvas, cell, clip, color);
        }
    }
    right.saturating_add(3 * grid)
}

pub(super) fn spinner(
    canvas: &mut Canvas<'_>,
    area: RectPx,
    clip: RectPx,
    grid: i32,
    colors: [Rgba; 2],
    step: u8,
) -> i32 {
    let pitch = (3 * grid)
        .min(area.bottom.saturating_sub(area.top).max(0) / 3)
        .min(area.right.saturating_sub(area.left).max(0) / 3);
    if pitch == 0 {
        return area.left;
    }
    let top = edge((i64::from(area.top) + i64::from(area.bottom) - i64::from(3 * pitch)) / 2);
    let size = (2 * grid).min(pitch);
    for (i, (dx, dy)) in [
        (1, 0),
        (2, 0),
        (2, 1),
        (2, 2),
        (1, 2),
        (0, 2),
        (0, 1),
        (0, 0),
    ]
    .into_iter()
    .enumerate()
    {
        let left = area.left.saturating_add(dx * pitch);
        let top = top.saturating_add(dy * pitch);
        let led = RectPx {
            left,
            top,
            right: left.saturating_add(size),
            bottom: top.saturating_add(size),
        };
        fill(
            canvas,
            led,
            clip,
            colors[usize::from(i == usize::from(step))],
        );
    }
    area.left.saturating_add(3 * pitch + 3 * grid)
}

pub(super) fn menu_chevron(
    canvas: &mut Canvas<'_>,
    area: RectPx,
    clip: RectPx,
    grid: i32,
    ink: Rgba,
) -> i32 {
    let left = area.right.saturating_sub(5 * grid);
    let top = edge((i64::from(area.top) + i64::from(area.bottom) - i64::from(3 * grid)) / 2);
    if let Some(clip) = area.intersect(clip) {
        for row in 0..3 {
            let y = top.saturating_add(row * grid);
            fill(
                canvas,
                RectPx {
                    left: left.saturating_add(row * grid),
                    right: area.right.saturating_sub(row * grid),
                    top: y,
                    bottom: y.saturating_add(grid),
                },
                clip,
                ink,
            );
        }
    }
    left.saturating_sub(2 * grid)
}
