use pixelui::{
    input::{Input, Key, Phase, PointerButton},
    raster::{ExtentPx, Pixel, Pixmap},
    scene::{PointPx, RectPx},
    widgets::{
        CustomAccessibility, CustomEvent, CustomPaint, CustomResponse, CustomRole, CustomWidget,
        Image, WidgetError,
    },
};

use super::chrome::{BLACK, WHITE, unit};

const WIDTH: i32 = 432;
const HEIGHT: i32 = 282;
pub(super) const SIZE: ExtentPx = ExtentPx {
    width: WIDTH as u32,
    height: HEIGHT as u32,
};
pub(super) const PREVIEW: ExtentPx = ExtentPx {
    width: 150,
    height: 98,
};
use std::sync::LazyLock;
static INK: LazyLock<Pixel> = LazyLock::new(|| Pixel::from_straight(BLACK));
static PAPER: LazyLock<Pixel> = LazyLock::new(|| Pixel::from_straight(WHITE));

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tool {
    Hand,
    Zoom,
    Eyedropper,
    Eraser,
    Pencil,
    Brush,
}

pub(super) struct Document {
    pixels: Vec<Pixel>,
    undo: Option<(Vec<Pixel>, bool)>,
    pub dirty: bool,
    pub revision: u64,
    pub brush_size: i32,
    pub show_grid: bool,
    pub tool: Tool,
    pub foreground_black: bool,
    pub zoom: i32,
    pub offset: PointPx,
    viewport: [i32; 2],
    last: Option<PointPx>,
    stroke_base: Option<(Vec<Pixel>, bool)>,
}

impl Default for Document {
    fn default() -> Self {
        Self {
            pixels: sample(),
            undo: None,
            dirty: false,
            revision: 0,
            brush_size: 3,
            show_grid: false,
            tool: Tool::Hand,
            foreground_black: true,
            zoom: 1,
            offset: PointPx { x: 0, y: 0 },
            viewport: [WIDTH, HEIGHT],
            last: None,
            stroke_base: None,
        }
    }
}

impl Document {
    pub fn new_blank(&mut self) {
        self.load(vec![*PAPER; (WIDTH * HEIGHT) as usize]);
    }

    pub fn revert(&mut self) {
        self.load(sample());
    }

    pub fn reset_view(&mut self) {
        self.zoom = 1;
        self.offset = PointPx { x: 0, y: 0 };
    }

    fn load(&mut self, pixels: Vec<Pixel>) {
        self.pixels = pixels;
        self.undo = None;
        self.stroke_base = None;
        self.dirty = false;
        self.revision = self.revision.wrapping_add(1);
        self.reset_view();
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn center_on(&mut self, x: i32, y: i32) {
        self.offset.x = (WIDTH / 2 - x) * self.zoom;
        self.offset.y = (HEIGHT / 2 - y) * self.zoom;
        self.pan(0, 0);
    }

    pub fn can_undo(&self) -> bool {
        self.undo.is_some()
    }

    pub fn thumbnail(&self) -> Result<Image, WidgetError> {
        let pixels = (0..PREVIEW.height)
            .flat_map(|y| {
                (0..PREVIEW.width).map(move |x| {
                    let src_x = x * SIZE.width / PREVIEW.width;
                    let src_y = y * SIZE.height / PREVIEW.height;
                    self.pixels[(src_y * SIZE.width + src_x) as usize]
                })
            })
            .collect();
        Image::new(PREVIEW, pixels)
    }

    fn replace(&mut self, pixels: Vec<Pixel>) {
        if pixels != self.pixels {
            self.undo = Some((std::mem::replace(&mut self.pixels, pixels), self.dirty));
            self.changed();
        }
    }

    pub fn undo(&mut self) {
        if let Some((previous, was_dirty)) = &mut self.undo {
            std::mem::swap(&mut self.pixels, previous);
            std::mem::swap(&mut self.dirty, was_dirty);
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub fn fill(&mut self, foreground: bool) {
        let black = foreground && self.foreground_black;
        self.replace(vec![if black { *INK } else { *PAPER }; self.pixels.len()]);
    }

    pub fn invert(&mut self) {
        self.replace(
            self.pixels
                .iter()
                .map(|&pixel| if pixel == *INK { *PAPER } else { *INK })
                .collect(),
        );
    }

    pub fn flip(&mut self, horizontal: bool) {
        let rows = self.pixels.chunks_exact(WIDTH as usize);
        let pixels = if horizontal {
            rows.flat_map(|row| row.iter().rev().copied()).collect()
        } else {
            rows.rev().flatten().copied().collect()
        };
        self.replace(pixels);
    }

    pub fn pan(&mut self, x: i32, y: i32) {
        self.offset.x =
            (self.offset.x.saturating_add(x)).clamp(-WIDTH * self.zoom, WIDTH * self.zoom);
        self.offset.y =
            (self.offset.y.saturating_add(y)).clamp(-HEIGHT * self.zoom, HEIGHT * self.zoom);
    }

    fn origin(&self, [width, height]: [i32; 2]) -> PointPx {
        PointPx {
            x: (width - WIDTH * self.zoom).div_euclid(2) + self.offset.x,
            y: (height - HEIGHT * self.zoom).div_euclid(2) + self.offset.y,
        }
    }

    pub fn zoom_at(&mut self, increase: bool, at: Option<PointPx>) -> bool {
        let next = if increase {
            self.zoom * 2
        } else {
            self.zoom / 2
        }
        .clamp(1, 16);
        if next == self.zoom {
            return false;
        }
        let [width, height] = self.viewport;
        let at = at.unwrap_or(PointPx {
            x: width / 2,
            y: height / 2,
        });
        let origin = self.origin(self.viewport);
        let old = self.zoom;
        self.zoom = next;
        self.offset.x =
            at.x - (at.x - origin.x) * next / old - (width - WIDTH * next).div_euclid(2);
        self.offset.y =
            at.y - (at.y - origin.y) * next / old - (height - HEIGHT * next).div_euclid(2);
        self.pan(0, 0);
        true
    }

    fn texel(&self, point: PointPx) -> PointPx {
        let origin = self.origin(self.viewport);
        PointPx {
            x: (point.x - origin.x).div_euclid(self.zoom),
            y: (point.y - origin.y).div_euclid(self.zoom),
        }
    }

    fn stroke(&mut self, start: PointPx, end: PointPx) -> bool {
        let start = self.texel(start);
        let end = self.texel(end);
        let dx = end.x - start.x;
        let dy = end.y - start.y;
        let steps = dx.abs().max(dy.abs()).max(1);
        let radius = if matches!(self.tool, Tool::Brush | Tool::Eraser) {
            self.brush_size / 2
        } else {
            0
        };
        let ink = if self.tool != Tool::Eraser && self.foreground_black {
            *INK
        } else {
            *PAPER
        };
        let mut changed = false;
        for step in 0..=steps {
            let x = start.x + dx * step / steps;
            let y = start.y + dy * step / steps;
            for y in (y - radius).max(0)..=(y + radius).min(HEIGHT - 1) {
                for x in (x - radius).max(0)..=(x + radius).min(WIDTH - 1) {
                    let pixel = &mut self.pixels[(y * WIDTH + x) as usize];
                    changed |= *pixel != ink;
                    *pixel = ink;
                }
            }
        }
        if changed {
            if let Some(before) = self.stroke_base.take() {
                self.undo = Some(before);
            }
            self.changed();
        }
        changed
    }

    fn begin(&mut self, point: PointPx) -> CustomResponse {
        match self.tool {
            Tool::Zoom => {
                if self.zoom_at(true, Some(point)) {
                    view_changed()
                } else {
                    CustomResponse::Handled
                }
            }
            Tool::Eyedropper => {
                let texel = self.texel(point);
                if (0..WIDTH).contains(&texel.x) && (0..HEIGHT).contains(&texel.y) {
                    self.foreground_black =
                        self.pixels[(texel.y * WIDTH + texel.x) as usize] == *INK;
                    return view_changed();
                }
                CustomResponse::Handled
            }
            Tool::Hand => {
                self.last = Some(point);
                CustomResponse::Handled
            }
            Tool::Pencil | Tool::Eraser | Tool::Brush => {
                self.stroke_base = Some((self.pixels.clone(), self.dirty));
                self.last = Some(point);
                if self.stroke(point, point) {
                    view_changed()
                } else {
                    CustomResponse::Handled
                }
            }
        }
    }
}

fn view_changed() -> CustomResponse {
    CustomResponse::Emit {
        code: 0,
        changed: true,
    }
}

impl CustomWidget for Document {
    fn paint(&self, paint: &mut CustomPaint<'_, '_>) {
        let bounds = paint.bounds();
        let grid = unit(paint.scale());
        let origin = self.origin([
            (bounds.right - bounds.left) / grid,
            (bounds.bottom - bounds.top) / grid,
        ]);
        let left = bounds.left + origin.x * grid;
        let top = bounds.top + origin.y * grid;
        paint.fill(bounds, BLACK);
        let pixmap =
            Pixmap::new(&self.pixels, SIZE, WIDTH as usize).expect("fixed document extent");
        paint.blit_nearest(
            &pixmap,
            RectPx {
                left,
                top,
                right: left + WIDTH * self.zoom * grid,
                bottom: top + HEIGHT * self.zoom * grid,
            },
        );
        if self.show_grid && self.zoom >= 4 {
            let image = RectPx {
                left,
                top,
                right: left + WIDTH * self.zoom * grid,
                bottom: top + HEIGHT * self.zoom * grid,
            };
            if let Some(clip) = image.intersect(paint.clip()) {
                let pitch = self.zoom * grid;
                let ink = super::chrome::GRID_INK;
                for x in (clip.left + (left - clip.left).rem_euclid(pitch)..clip.right)
                    .step_by(pitch as usize)
                {
                    paint.fill(
                        RectPx {
                            left: x,
                            right: x + 1,
                            ..clip
                        },
                        ink,
                    );
                }
                for y in (clip.top + (top - clip.top).rem_euclid(pitch)..clip.bottom)
                    .step_by(pitch as usize)
                {
                    paint.fill(
                        RectPx {
                            top: y,
                            bottom: y + 1,
                            ..clip
                        },
                        ink,
                    );
                }
            }
        }
    }

    fn event(&mut self, event: CustomEvent) -> CustomResponse {
        let CustomEvent::Input(event) = event else {
            if matches!(event, CustomEvent::CaptureLost | CustomEvent::FocusLost) {
                self.last = None;
                self.stroke_base = None;
            }
            return CustomResponse::Ignored;
        };
        let grid = unit(event.scale);
        let bounds = event.bounds;
        self.viewport = [
            (bounds.right - bounds.left) / grid,
            (bounds.bottom - bounds.top) / grid,
        ];
        let point = event.pointer.map(|p| PointPx {
            // Cap captured motion at the document edge, including when the pointer leaves the window.
            x: (p.x.clamp(bounds.left, bounds.right) - bounds.left) / grid,
            y: (p.y.clamp(bounds.top, bounds.bottom) - bounds.top) / grid,
        });
        match event.input {
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Pressed,
            } if event.hit => point.map_or(CustomResponse::Handled, |point| self.begin(point)),
            Input::PointerMoved { .. } if event.captured => {
                let Some(point) = point else {
                    return CustomResponse::Ignored;
                };
                let Some(last) = self.last.replace(point) else {
                    self.last = None;
                    return CustomResponse::Ignored;
                };
                if self.tool == Tool::Hand {
                    self.pan(point.x - last.x, point.y - last.y);
                    view_changed()
                } else if self.stroke(last, point) {
                    view_changed()
                } else {
                    CustomResponse::Handled
                }
            }
            Input::PointerButton {
                button: PointerButton::Primary,
                phase: Phase::Released,
            } => {
                self.last = None;
                self.stroke_base = None;
                CustomResponse::Handled
            }
            Input::Scroll { delta_y_px, .. } if delta_y_px != 0 => {
                if self.zoom_at(delta_y_px < 0, point) {
                    view_changed()
                } else {
                    CustomResponse::Handled
                }
            }
            Input::Key {
                key: Key::ZoomIn | Key::ZoomOut,
                phase: Phase::Pressed,
            } if event.focused => {
                if self.zoom_at(
                    matches!(
                        event.input,
                        Input::Key {
                            key: Key::ZoomIn,
                            ..
                        }
                    ),
                    None,
                ) {
                    view_changed()
                } else {
                    CustomResponse::Handled
                }
            }
            _ => CustomResponse::Ignored,
        }
    }

    fn accessibility(&self) -> Option<CustomAccessibility<'_>> {
        Some(CustomAccessibility {
            name: "Document canvas",
            role: CustomRole::Canvas,
        })
    }
}

fn sample() -> Vec<Pixel> {
    // Render the repository's own lantern in the two-tone dither of the reference.
    let lantern = super::super::pixel_canvas::lantern().expect("built-in artwork");
    let extent = lantern.extent();
    let pitch = 12;
    let margin = [
        (WIDTH - extent.width as i32 * pitch) / 2,
        (HEIGHT - extent.height as i32 * pitch) / 2,
    ];
    let bayer = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
        .map(|(x, y)| {
            let u = (x - margin[0]).div_euclid(pitch);
            let v = (y - margin[1]).div_euclid(pitch);
            if !(0..extent.width as i32).contains(&u) || !(0..extent.height as i32).contains(&v) {
                return *INK;
            }
            let [r, g, b, _] =
                lantern.pixels()[(v as u32 * extent.width + u as u32) as usize].rgba();
            let luminance = (u16::from(r) * 3 + u16::from(g) * 6 + u16::from(b)) / 10;
            if luminance > bayer[y as usize % 4][x as usize % 4] * 16 + 7 {
                *PAPER
            } else {
                *INK
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stroke_is_continuous_and_undo_reverts_the_whole_gesture() {
        let mut doc = Document::default();
        doc.new_blank();
        doc.tool = Tool::Pencil;
        let p = PointPx { x: 10, y: 10 };
        doc.begin(p);
        assert!(doc.stroke(p, PointPx { x: 20, y: 10 }));
        assert!(
            doc.pixels[(10 * WIDTH + 10) as usize..=(10 * WIDTH + 20) as usize]
                .iter()
                .all(|&pixel| pixel == *INK)
        );
        doc.undo();
        assert!(doc.pixels.iter().all(|&pixel| pixel == *PAPER));
    }

    #[test]
    fn zoom_keeps_pointer_over_the_same_texel() {
        let mut doc = Document::default();
        doc.pan(45, -30);
        let at = PointPx { x: 100, y: 120 };
        let texel = doc.texel(at);
        assert!(doc.zoom_at(true, Some(at)));
        assert_eq!(doc.texel(at), texel);
    }
}
