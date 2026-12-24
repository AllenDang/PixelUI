use pixelui::{
    input::{Input, Key, Phase, PointerButton},
    raster::{ExtentPx, Pixel, Pixmap},
    scene::{RectPx, Rgba},
    widgets::{
        CustomAccessibility, CustomAction, CustomEvent, CustomPaint, CustomResponse, CustomRole,
        CustomWidget, Theme, Widgets,
    },
};
use std::sync::LazyLock;
pub(super) const CAUTION: Rgba = Theme::WARNING;
pub(super) const MIST: Rgba = Theme::MIST;
pub(super) const OAT: Rgba = Theme::OAT;
pub(super) const SAGE: Rgba = Theme::SAGE;
pub(super) const GRID_INK: Rgba = rgb(112, 117, 117);

const fn rgb(red: u8, green: u8, blue: u8) -> Rgba {
    Rgba {
        red,
        green,
        blue,
        alpha: 255,
    }
}

pub(super) const BLACK: Rgba = gray(0);
pub(super) const WHITE: Rgba = gray(255);

const fn gray(level: u8) -> Rgba {
    Rgba {
        red: level,
        green: level,
        blue: level,
        alpha: 255,
    }
}

pub(super) fn unit(scale: f64) -> i32 {
    scale.round().clamp(1., 8.) as i32
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RectPx {
    RectPx {
        left,
        top,
        right,
        bottom,
    }
}

fn inset(b: RectPx, n: i32) -> RectPx {
    rect(b.left + n, b.top + n, b.right - n, b.bottom - n)
}

fn outline(paint: &mut CustomPaint<'_, '_>, b: RectPx, grid: i32, ink: Rgba, face: Rgba) {
    paint.fill(b, ink);
    paint.fill(inset(b, grid), face);
}

// Repeating the tile, rather than stretching a pattern image, preserves the
// dot pitch on resize and makes a damaged rectangle agree with a full repaint.
fn pattern(paint: &mut CustomPaint<'_, '_>, bounds: RectPx, dense: bool) {
    const SIDE: usize = 32;
    static TILES: LazyLock<[[Pixel; SIDE * SIDE]; 2]> = LazyLock::new(|| {
        std::array::from_fn(|dense| {
            std::array::from_fn(|i| {
                let (x, y) = (i % SIDE, i / SIDE);
                let dot = if dense == 1 {
                    (x + y) % 2 == 0
                } else {
                    x % 2 == 0 && y % 2 == 0
                };
                Pixel::from_straight(if dense == 1 {
                    gray(if dot { 113 } else { 148 })
                } else if dot {
                    BLACK
                } else {
                    WHITE
                })
            })
        })
    });
    let Some(clip) = bounds.intersect(paint.clip()) else {
        return;
    };
    let tile = SIDE as i32 * unit(paint.scale());
    let pixmap = Pixmap::new(
        &TILES[usize::from(dense)],
        ExtentPx {
            width: SIDE as u32,
            height: SIDE as u32,
        },
        SIDE,
    )
    .expect("fixed tile");
    // Pattern widgets call this on their full bounds, so CustomPaint clips the last tile.
    let top = bounds.top + (clip.top - bounds.top).div_euclid(tile) * tile;
    let left = bounds.left + (clip.left - bounds.left).div_euclid(tile) * tile;
    for y in (top..clip.bottom).step_by(tile as usize) {
        for x in (left..clip.right).step_by(tile as usize) {
            paint.blit_nearest(&pixmap, rect(x, y, x + tile, y + tile));
        }
    }
}

pub(super) type Mask = &'static [u16];

fn icon_edge(dot: i32, scale: f64) -> i32 {
    (f64::from(dot) * (scale * Widgets::PIXEL_STUDIO_SCALE).clamp(1., 64.)).round() as i32
}

fn mask(paint: &mut CustomPaint<'_, '_>, bits: Mask, bounds: RectPx, ink: Rgba) {
    // Snap per edge, so 1.5× masks are sharp without rounding up to 2×.
    let scale = paint.scale();
    let edge = |dot| icon_edge(dot, scale);
    let x = bounds.left + (bounds.right - bounds.left - edge(12)).div_euclid(2);
    let y = bounds.top + (bounds.bottom - bounds.top - edge(bits.len() as i32)).div_euclid(2);
    for (row, &bits) in bits.iter().enumerate() {
        for col in 0..12 {
            if bits & (0x800 >> col) != 0 {
                let row = row as i32;
                paint.fill(
                    rect(
                        x + edge(col),
                        y + edge(row),
                        x + edge(col + 1),
                        y + edge(row + 1),
                    ),
                    ink,
                );
            }
        }
    }
}

pub(super) const APPLE: Mask = &[
    0x010, 0x020, 0x040, 0x1b8, 0x3f0, 0x7e0, 0x7e0, 0x7f0, 0x3f8, 0x3f0, 0x160,
];
pub(super) const CLOSE: Mask = &[
    0, 0x7fe, 0x402, 0x402, 0x402, 0x402, 0x402, 0x402, 0x402, 0x7fe, 0,
];
pub(super) const ZOOM_BOX: Mask = &[
    0, 0x7fe, 0x422, 0x422, 0x422, 0x7e2, 0x402, 0x402, 0x402, 0x7fe, 0,
];
pub(super) const GROW: Mask = &[
    0, 0x7e0, 0x420, 0x43e, 0x422, 0x422, 0x7e2, 0x022, 0x022, 0x03e, 0,
];
pub(super) const LEFT: Mask = &[
    0, 0x080, 0x180, 0x280, 0x4fe, 0x802, 0x4fe, 0x280, 0x180, 0x080, 0,
];
pub(super) const RIGHT: Mask = &[
    0, 0x010, 0x018, 0x014, 0x7f2, 0x801, 0x7f2, 0x014, 0x018, 0x010, 0,
];
pub(super) const UP: Mask = &[
    0, 0x040, 0x0a0, 0x110, 0x208, 0x7fc, 0x208, 0x208, 0x208, 0x3f8, 0,
];
pub(super) const DOWN: Mask = &[
    0, 0x3f8, 0x208, 0x208, 0x208, 0x7fc, 0x208, 0x110, 0x0a0, 0x040, 0,
];

// Row-major: marquee, ellipse, lasso, wand, hand, zoom, crop, type,
// bucket, gradient, line, eyedropper, eraser, pencil, airbrush, brush,
// stamp, smudge, blur, sharpen. Original one-bit redraws, not screenshot crops.
pub(super) const TOOLS: [Mask; 20] = [
    &[0xefa, 0x802, 0, 0x802, 0x802, 0, 0x802, 0x802, 0xefa],
    &[
        0x0e0, 0x318, 0x400, 0x004, 0x804, 0x800, 0x004, 0x408, 0x318, 0x0e0,
    ],
    &[
        0x1f8, 0x606, 0x802, 0x80c, 0x870, 0xb80, 0x900, 0x600, 0x600, 0xa00,
    ],
    &[
        0x500, 0x200, 0x510, 0x080, 0x140, 0x060, 0x030, 0x018, 0x00c, 0x006, 0x003,
    ],
    &[
        0x0a0, 0x150, 0x154, 0x954, 0xaa4, 0xc24, 0x804, 0x408, 0x208, 0x110, 0x110,
    ],
    &[
        0x3e0, 0x410, 0x808, 0x808, 0x808, 0x818, 0x438, 0x3dc, 0x00e, 0x007, 0x003,
    ],
    &[
        0x208, 0x210, 0xff0, 0x220, 0x240, 0x280, 0x300, 0x2fc, 0x010, 0x010, 0x010,
    ],
    &[
        0xffe, 0x842, 0x840, 0x040, 0x040, 0x040, 0x040, 0x040, 0x040, 0x1f0,
    ],
    &[
        0x100, 0x180, 0x1c0, 0x220, 0x410, 0x824, 0x446, 0x28a, 0x10e, 0x008,
    ],
    &[0, 0xfab, 0xfb4, 0xfab, 0xfb4, 0xfab, 0xfb4, 0xfab, 0xfb4, 0],
    &[
        0x800, 0x400, 0x200, 0x100, 0x080, 0x040, 0x020, 0x010, 0x008, 0x004, 0x002,
    ],
    &[
        0x006, 0x00f, 0x01f, 0x03e, 0x04c, 0x098, 0x110, 0x220, 0x440, 0x880, 0xf00,
    ],
    &[
        0, 0x03e, 0x042, 0x086, 0x10a, 0x212, 0x424, 0x848, 0xff0, 0xfe0, 0,
    ],
    &[
        0x00c, 0x012, 0x026, 0x04c, 0x084, 0x108, 0x110, 0x220, 0x240, 0x380, 0x200,
    ],
    &[
        0x006, 0x00e, 0x01c, 0x038, 0x070, 0x0e0, 0x1c0, 0x290, 0x4c0, 0x904, 0x2a0,
    ],
    &[
        0x012, 0x024, 0x024, 0x048, 0x090, 0x120, 0x140, 0x280, 0x500, 0x600, 0xc00,
    ],
    &[
        0x0e0, 0x110, 0x110, 0x0e0, 0x040, 0x1f0, 0x208, 0x7fc, 0x402, 0x7fe, 0,
    ],
    &[
        0x190, 0x292, 0x252, 0x252, 0x22a, 0x426, 0x4cc, 0x580, 0x900, 0xa00, 0xc00,
    ],
    &[
        0x040, 0x040, 0x0a0, 0x110, 0x110, 0x208, 0x404, 0x404, 0x404, 0x208, 0x1f0,
    ],
    &[
        0x040, 0x040, 0x0a0, 0x0a0, 0x110, 0x110, 0x208, 0x208, 0x404, 0x404, 0x7fc,
    ],
];

pub(super) enum Chrome {
    Desktop,
    MenuBar,
    Frame,
    GridEdge,
    Grip,
    Title,
    Track { vertical: bool, position: i32 },
    Swatch(bool),
    Symbol(Mask),
    Tray(Rgba),
    Mark(Option<Rgba>),
}

impl CustomWidget for Chrome {
    fn paint(&self, paint: &mut CustomPaint<'_, '_>) {
        let b = paint.bounds();
        let g = unit(paint.scale());
        match *self {
            Self::Desktop => pattern(paint, b, true),
            Self::MenuBar => {
                paint.fill(b, WHITE);
                paint.fill(rect(b.left, b.bottom - g, b.right, b.bottom), BLACK);
                for [left, right, y] in [
                    [b.left, b.left + 3 * g, b.top],
                    [b.right - 3 * g, b.right, b.top],
                    [b.left, b.left + g, b.top + g],
                    [b.right - g, b.right, b.top + g],
                ] {
                    paint.fill(rect(left, y, right, y + g), BLACK);
                }
            }
            Self::Frame => outline(paint, b, g, BLACK, WHITE),
            Self::Tray(face) => outline(paint, b, g, BLACK, face),
            Self::Mark(Some(ink)) => {
                let side = icon_edge(7, paint.scale())
                    .min(b.right - b.left)
                    .min(b.bottom - b.top);
                let x = b.left + (b.right - b.left - side) / 2;
                let y = b.top + (b.bottom - b.top - side) / 2;
                outline(paint, rect(x, y, x + side, y + side), g, BLACK, ink);
            }
            Self::Mark(None) => {}
            Self::GridEdge => {
                paint.fill(rect(b.right - g, b.top, b.right, b.bottom), BLACK);
                paint.fill(rect(b.left, b.bottom - g, b.right, b.bottom), BLACK);
            }
            Self::Grip => pattern(paint, b, false),
            Self::Title => {
                paint.fill(b, WHITE);
                let center = b.left + (b.right - b.left) / 2;
                let mid_y = b.top + (b.bottom - b.top) / 2;
                let caption = icon_edge(67, paint.scale());
                for i in -3..3 {
                    let y = mid_y + (i * 2 + 1) * g;
                    paint.fill(rect(b.left, y, center - caption, y + g), BLACK);
                    paint.fill(rect(center + caption, y, b.right, y + g), BLACK);
                }
                paint.fill(rect(b.left, b.bottom - g, b.right, b.bottom), BLACK);
            }
            Self::Track { vertical, position } => {
                pattern(paint, b, false);
                let (start, end) = if vertical {
                    (b.top, b.bottom)
                } else {
                    (b.left, b.right)
                };
                let size = icon_edge(12, paint.scale()).min(end - start);
                let at = start
                    + ((i64::from(end - start - size) * i64::from(position.clamp(0, 100))) / 100)
                        as i32;
                let thumb = if vertical {
                    rect(b.left, at, b.right, at + size)
                } else {
                    rect(at, b.top, at + size, b.bottom)
                };
                outline(paint, thumb, g, BLACK, WHITE);
                let edge = if vertical {
                    rect(b.left, b.top, b.left + g, b.bottom)
                } else {
                    rect(b.left, b.top, b.right, b.top + g)
                };
                paint.fill(edge, BLACK);
            }
            Self::Swatch(black) => {
                outline(paint, b, g, BLACK, WHITE);
                let side =
                    icon_edge(27, paint.scale()).min((b.right - b.left).min(b.bottom - b.top));
                let (x, y) = ((b.right + b.left - side) / 2, (b.bottom + b.top - side) / 2);
                outline(
                    paint,
                    rect(x, y, x + side, y + side),
                    g,
                    BLACK,
                    if black { BLACK } else { WHITE },
                );
            }
            Self::Symbol(bits) => mask(paint, bits, b, BLACK),
        }
    }
}

pub(super) struct Button {
    pub name: &'static str,
    pub bits: Mask,
    pub code: Option<u32>,
    pub selected: bool,
    pointer: bool,
    key: Option<Key>,
}

impl Button {
    pub fn new(name: &'static str, bits: Mask, code: Option<u32>, selected: bool) -> Self {
        Self {
            name,
            bits,
            code,
            selected,
            pointer: false,
            key: None,
        }
    }

    fn activate(&self) -> CustomResponse {
        self.code
            .map_or(CustomResponse::Ignored, |code| CustomResponse::Emit {
                code,
                changed: true,
            })
    }
}

impl CustomWidget for Button {
    fn paint(&self, paint: &mut CustomPaint<'_, '_>) {
        let b = paint.bounds();
        let g = unit(paint.scale());
        let pressed = self.selected || self.pointer || self.key.is_some();
        paint.button_face(pressed, self.code.is_some());
        // Face descends one pixel; keep the icon optically centered above the shadow.
        let offset = if pressed { 0 } else { g };
        let content = RectPx {
            top: b.top - offset,
            bottom: b.bottom - offset,
            ..b
        };
        let ink = if self.code.is_some() {
            BLACK
        } else {
            gray(108)
        };
        mask(paint, self.bits, content, ink);
    }

    fn event(&mut self, event: CustomEvent) -> CustomResponse {
        match event {
            CustomEvent::Input(input) => match input.input {
                Input::PointerButton {
                    button: PointerButton::Primary,
                    phase: Phase::Pressed,
                } if input.hit => {
                    self.pointer = true;
                    CustomResponse::Changed
                }
                Input::PointerButton {
                    button: PointerButton::Primary,
                    phase: Phase::Released,
                } if std::mem::take(&mut self.pointer) => {
                    if input.hit {
                        self.activate()
                    } else {
                        CustomResponse::Changed
                    }
                }
                Input::Key {
                    key: key @ (Key::Enter | Key::Space),
                    phase: Phase::Pressed,
                } if input.focused => {
                    self.key = Some(key);
                    CustomResponse::Changed
                }
                Input::Key {
                    key,
                    phase: Phase::Released,
                } if self.key == Some(key) => {
                    self.key = None;
                    self.activate()
                }
                _ => CustomResponse::Ignored,
            },
            CustomEvent::Accessibility(CustomAction::Activate) => self.activate(),
            CustomEvent::CaptureLost if std::mem::take(&mut self.pointer) => {
                CustomResponse::Changed
            }
            CustomEvent::FocusLost if self.key.take().is_some() => CustomResponse::Changed,
            _ => CustomResponse::Ignored,
        }
    }

    fn accessibility(&self) -> Option<CustomAccessibility<'_>> {
        self.code.map(|_| CustomAccessibility {
            name: self.name,
            role: CustomRole::Button,
        })
    }
}
