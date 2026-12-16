//! Integer-zoom pixel display, hit testing, and pan state.

use std::ops::ControlFlow;

use super::*;
use crate::raster::Canvas;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Texel {
    pub x: u32,
    pub y: u32,
}

/// A retained pixel image with integer zoom and pan. Pointer Click picks the
/// texel under the pointer; Enter and accessibility Click pick the texel at
/// the center of the visible canvas, if that point is on the image.
pub struct PixelCanvas {
    image: Image,
    zoom: u8,
    origin: PointPx,
    centered: bool,
    scale_initial_zoom: bool,
    drag: Option<(PointPx, bool)>,
}

/// Physical zoom and pan; the offset is from the viewport center if centered, otherwise its top-left.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CanvasView {
    pub zoom: u8,
    pub offset: PointPx,
    pub centered: bool,
}

impl PixelCanvas {
    pub const fn image(&self) -> &Image {
        &self.image
    }

    /// Read a source texel as straight RGBA, independent of zoom, pan and the background.
    /// Unpremultiplication is rounded; zero alpha returns transparent black.
    pub fn sample_color(&self, texel: Texel) -> Option<Rgba> {
        let extent = self.image.extent();
        if texel.x >= extent.width || texel.y >= extent.height {
            return None;
        }
        let index = texel.y as usize * extent.width as usize + texel.x as usize;
        let [red, green, blue, alpha] = self.image.pixels()[index].rgba();
        let channel = |premultiplied: u8| {
            let alpha = u16::from(alpha);
            (u16::from(premultiplied) * 255 + alpha / 2)
                .checked_div(alpha)
                .unwrap_or(0) as u8
        };
        Some(Rgba {
            red: channel(red),
            green: channel(green),
            blue: channel(blue),
            alpha,
        })
    }

    pub fn view(&self, scale: f64) -> Option<CanvasView> {
        (scale.is_finite() && scale > 0.).then(|| CanvasView {
            zoom: self.zoom_for_scale(scale),
            offset: self.origin,
            centered: self.centered,
        })
    }

    pub(super) fn replace_image(&mut self, image: Image) {
        self.image = image;
    }

    /// The image origin is relative to the viewport. Zoom is physical pixels per texel.
    pub fn new(image: Image, zoom: u8, origin: PointPx) -> Result<Self, WidgetError> {
        if !(1..=64).contains(&zoom) {
            return Err(WidgetError::InvalidZoom);
        }
        Ok(Self {
            image,
            zoom,
            origin,
            centered: false,
            scale_initial_zoom: false,
            drag: None,
        })
    }

    /// Start at the viewport center; panning is an offset from that center.
    /// Zoom still uses an integer number of physical pixels per texel.
    pub fn centered(image: Image, zoom: u8) -> Result<Self, WidgetError> {
        let mut canvas = Self::new(image, zoom, PointPx { x: 0, y: 0 })?;
        canvas.centered = true;
        Ok(canvas)
    }

    /// Scale the initial view with the display, rounding to integer physical
    /// pixels per texel. The first pan or zoom establishes a physical zoom
    /// that is then retained as the window moves between displays.
    pub fn with_scaled_initial_zoom(mut self) -> Self {
        self.scale_initial_zoom = true;
        self
    }

    fn zoom_for_scale(&self, scale: f64) -> u8 {
        if self.scale_initial_zoom {
            (f64::from(self.zoom) * scale).round().clamp(1., 64.) as u8
        } else {
            self.zoom
        }
    }

    pub(super) fn center_texel(
        &self,
        viewport: RectPx,
        visible: RectPx,
        scale: f64,
    ) -> Option<Texel> {
        let visible = viewport.intersect(visible)?;
        let center =
            |start: i32, end: i32| (i64::from(start) + i64::from(end)).div_euclid(2) as i32;
        self.hit_texel_at_scale(
            viewport,
            PointPx {
                x: center(visible.left, visible.right),
                y: center(visible.top, visible.bottom),
            },
            scale,
        )
    }

    pub fn hit_texel(&self, viewport: RectPx, pointer: PointPx) -> Option<Texel> {
        self.hit_texel_at_scale(viewport, pointer, 1.)
    }

    /// Use the display scale when hit testing an opted-in initial view.
    pub fn hit_texel_at_scale(
        &self,
        viewport: RectPx,
        pointer: PointPx,
        scale: f64,
    ) -> Option<Texel> {
        if !viewport.contains(pointer) || !scale.is_finite() || scale <= 0. {
            return None;
        }
        let zoom = self.zoom_for_scale(scale);
        let (x, y) = self.screen_origin(viewport, zoom);
        let x = (i64::from(pointer.x) - x).div_euclid(i64::from(zoom));
        let y = (i64::from(pointer.y) - y).div_euclid(i64::from(zoom));
        (x >= 0
            && x < i64::from(self.image.extent.width)
            && y >= 0
            && y < i64::from(self.image.extent.height))
        .then_some(Texel {
            x: x as u32,
            y: y as u32,
        })
    }

    fn screen_origin(&self, viewport: RectPx, zoom: u8) -> (i64, i64) {
        let (x, y) = self.center_offset(viewport, zoom);
        (
            i64::from(viewport.left) + i64::from(self.origin.x) + x,
            i64::from(viewport.top) + i64::from(self.origin.y) + y,
        )
    }

    fn center_offset(&self, viewport: RectPx, zoom: u8) -> (i64, i64) {
        if !self.centered {
            return (0, 0);
        }
        (
            (i64::from(viewport.right.abs_diff(viewport.left))
                - i64::from(self.image.extent.width) * i64::from(zoom))
            .div_euclid(2),
            (i64::from(viewport.bottom.abs_diff(viewport.top))
                - i64::from(self.image.extent.height) * i64::from(zoom))
            .div_euclid(2),
        )
    }

    fn pan(&mut self, x: i64, y: i64, scale: f64) -> bool {
        let old = self.origin;
        self.origin = PointPx {
            x: pixel::edge(i64::from(old.x) + x),
            y: pixel::edge(i64::from(old.y) + y),
        };
        let changed = old != self.origin;
        if changed && self.scale_initial_zoom {
            self.zoom = self.zoom_for_scale(scale);
            self.scale_initial_zoom = false;
        }
        changed
    }

    fn zoom_at(&mut self, viewport: RectPx, point: PointPx, increase: bool, scale: f64) -> bool {
        let old = self.zoom_for_scale(scale);
        let next = if increase {
            old.saturating_mul(2).min(64)
        } else {
            (old / 2).max(1)
        };
        if old == next {
            return false;
        }
        let (x, y) = self.screen_origin(viewport, old);
        let relative_x = i64::from(point.x) - x;
        let relative_y = i64::from(point.y) - y;
        let transform =
            |relative: i64| relative - (relative * i64::from(next)).div_euclid(i64::from(old));
        let old_center = self.center_offset(viewport, old);
        let new_center = self.center_offset(viewport, next);
        self.pan(
            transform(relative_x) + old_center.0 - new_center.0,
            transform(relative_y) + old_center.1 - new_center.1,
            scale,
        );
        self.zoom = next;
        self.scale_initial_zoom = false;
        true
    }

    pub(super) fn paint(
        &self,
        canvas: &mut Canvas<'_>,
        viewport: RectPx,
        clip: RectPx,
        scale: f64,
        checker: [Rgba; 2],
    ) {
        let zoom = self.zoom_for_scale(scale);
        let (x, y) = self.screen_origin(viewport, zoom);
        canvas.blit_integer_over_checker(
            &self.image.pixmap().expect("validated Image"),
            (x, y),
            zoom,
            clip,
            checker,
        );
    }
}

impl Widgets {
    /// Updates pan/zoom through the same retained damage path as physical input.
    pub fn position_canvas(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        zoom: u8,
        origin: PointPx,
    ) -> Result<bool, WidgetError> {
        if !(1..=64).contains(&zoom) {
            return Err(WidgetError::InvalidZoom);
        }
        if scene.widget_bounds(node).is_none() {
            return Err(WidgetError::UnknownNode { node });
        }
        let Some(Widget::PixelCanvas(canvas)) = self.by_node.get_mut(&node) else {
            return Err(WidgetError::NotCanvas { node });
        };
        if !canvas.centered
            && !canvas.scale_initial_zoom
            && canvas.zoom == zoom
            && canvas.origin == origin
        {
            return Ok(false);
        }
        canvas.zoom = zoom;
        canvas.origin = origin;
        canvas.centered = false;
        canvas.scale_initial_zoom = false;
        scene.invalidate_content(node);
        Ok(true)
    }

    pub(super) fn cancel_drag(&mut self) {
        if let Some(node) = self.canvas_drag.take()
            && let Some(Widget::PixelCanvas(canvas)) = self.by_node.get_mut(&node)
        {
            canvas.drag = None;
        }
    }
}

impl Widgets {
    pub(super) fn canvas_input(
        &mut self,
        scene: &mut Scene,
        node: NodeId,
        bounds: RectPx,
        scale: f64,
        event: Input,
        hit: Option<PointPx>,
    ) -> ControlFlow<Option<WidgetMessage>> {
        let Some(Widget::PixelCanvas(canvas)) = self.by_node.get_mut(&node) else {
            return ControlFlow::Continue(());
        };
        let changed = match event {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } => {
                if scene.capture_owner() == Some(node)
                    && let Some(p) = hit
                {
                    canvas.drag = Some((p, false));
                    self.canvas_drag = Some(node);
                }
                false
            }
            Input::PointerMoved { position } => {
                if let Some((last, moved)) = canvas.drag {
                    let changed = canvas.pan(
                        i64::from(position.x) - i64::from(last.x),
                        i64::from(position.y) - i64::from(last.y),
                        scale,
                    );
                    canvas.drag = Some((position, moved || position != last));
                    changed
                } else {
                    false
                }
            }
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            } => {
                self.canvas_drag = None;
                if let Some((down, false)) = canvas.drag.take()
                    && let Some(point) = hit.filter(|&p| p == down)
                    && let Some(texel) = canvas.hit_texel_at_scale(bounds, point, scale)
                {
                    return ControlFlow::Break(Some(WidgetMessage::CanvasPicked { node, texel }));
                }
                false
            }
            Input::Scroll {
                delta_x_px,
                delta_y_px,
            } => {
                let zoom = delta_y_px != 0
                    && hit
                        .is_some_and(|point| canvas.zoom_at(bounds, point, delta_y_px < 0, scale));
                if zoom {
                    scene.invalidate_content(node);
                }
                self.scroll_ancestor(
                    scene,
                    node,
                    scale,
                    delta_x_px,
                    if zoom { 0 } else { delta_y_px },
                );
                return ControlFlow::Break(
                    zoom.then_some(WidgetMessage::CanvasViewChanged { node }),
                );
            }
            Input::Key {
                key,
                phase: Phase::Pressed,
            } => match key {
                Key::Left => canvas.pan(-8, 0, scale),
                Key::Right => canvas.pan(8, 0, scale),
                Key::Enter => {
                    let texel = scene
                        .widget_clip(node)
                        .and_then(|clip| canvas.center_texel(bounds, clip, scale));
                    return ControlFlow::Break(
                        texel.map(|texel| WidgetMessage::CanvasPicked { node, texel }),
                    );
                }
                Key::Up => canvas.pan(0, -8, scale),
                Key::Down => canvas.pan(0, 8, scale),
                Key::ZoomIn | Key::ZoomOut => canvas.zoom_at(
                    bounds,
                    PointPx {
                        x: ((i64::from(bounds.left) + i64::from(bounds.right)) / 2) as i32,
                        y: ((i64::from(bounds.top) + i64::from(bounds.bottom)) / 2) as i32,
                    },
                    key == Key::ZoomIn,
                    scale,
                ),
                _ => false,
            },
            _ => false,
        };
        if changed {
            scene.invalidate_content(node);
            return ControlFlow::Break(Some(WidgetMessage::CanvasViewChanged { node }));
        }
        ControlFlow::Continue(())
    }
}

#[cfg(test)]
mod tests;
