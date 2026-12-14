use windows::{
    Win32::{
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::*,
        },
        System::Com::*,
    },
    core::{BOOL, w},
};
use windows_numerics::Vector2;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Apartment;
impl Apartment {
    fn open() -> windows::core::Result<Self> {
        // SAFETY: the main thread owns this apartment until all interfaces drop.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: this balances our single successful CoInitializeEx.
        unsafe {
            CoUninitialize();
        }
    }
}

struct Layouts {
    factory: IDWriteFactory,
    format: IDWriteTextFormat,
}
impl Layouts {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: live apartment; static NUL-terminated font family and locale.
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let format = factory.CreateTextFormat(
                w!("Segoe UI"),
                None,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                18.0,
                w!("en-US"),
            )?;
            Ok(Self { factory, format })
        }
    }
    fn layout(&self, text: &str, width: f32) -> windows::core::Result<IDWriteTextLayout> {
        let utf16: Vec<_> = text.encode_utf16().collect();
        // SAFETY: DirectWrite copies this UTF-16 slice; width/height are positive DIPs.
        unsafe {
            self.factory
                .CreateTextLayout(&utf16, &self.format, width, 200.0)
        }
    }
}

struct Tile {
    bitmap: IWICBitmap,
    target: ID2D1RenderTarget,
    brush: ID2D1SolidColorBrush,
    extent: (u32, u32),
}
impl Tile {
    fn new(width: u32, height: u32) -> windows::core::Result<Self> {
        // SAFETY: live apartment. Explicit software target with no HWND/DXGI surface;
        // both WIC and Direct2D use premultiplied BGRA at 96 DPI (1 DIP = 1 pixel).
        unsafe {
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let bitmap = wic.CreateBitmap(
                width,
                height,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapCacheOnLoad,
            )?;
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let properties = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let target = d2d.CreateWicBitmapRenderTarget(&bitmap, &properties)?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.9,
                    g: 0.6,
                    b: 0.3,
                    a: 1.0,
                },
                None,
            )?;
            Ok(Self {
                bitmap,
                target,
                brush,
                extent: (width, height),
            })
        }
    }

    fn render(
        &mut self,
        layout: Option<&IDWriteTextLayout>,
        origin: (f32, f32),
    ) -> windows::core::Result<Vec<u8>> {
        let (width, height) = self.extent;
        let stride = width * 4;
        let mut pixels = vec![0; (stride * height) as usize];
        // SAFETY: exclusive draw interval on live COM objects. CopyPixels uses
        // exactly width × height pixels with the declared byte stride.
        unsafe {
            self.target.BeginDraw();
            self.target.Clear(None);
            if let Some(layout) = layout {
                self.target.DrawTextLayout(
                    Vector2 {
                        X: origin.0,
                        Y: origin.1,
                    },
                    layout,
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                );
            }
            self.target.EndDraw(None, None)?;
            self.bitmap
                .CopyPixels(std::ptr::null(), stride, &mut pixels)?;
        }
        Ok(pixels)
    }
}

fn mixed_selection(layouts: &Layouts) -> Result<usize> {
    let layout = layouts.layout("abc אבג def", 200.0)?;
    let mut rects = [DWRITE_HIT_TEST_METRICS::default(); 12];
    let mut count = 0;
    // SAFETY: byte-independent UTF-16 range selects "bc א" (all BMP); both
    // output pointers refer to the initialized local buffers.
    unsafe {
        layout.HitTestTextRange(1, 4, 0.0, 0.0, Some(&mut rects), &mut count)?;
    }
    let rects = rects
        .get_mut(..count as usize)
        .ok_or("selection count exceeds buffer")?;
    rects.sort_by(|a, b| a.left.total_cmp(&b.left));
    if !rects
        .windows(2)
        .any(|pair| pair[0].left + pair[0].width + 0.25 < pair[1].left)
        || !rects.iter().any(|rect| rect.bidiLevel & 1 != 0)
    {
        return Err("selection did not have disjoint LTR/RTL visual ranges".into());
    }
    Ok(rects.len())
}

fn caret(layouts: &Layouts) -> Result<()> {
    let layout = layouts.layout("A😀BC", 200.0)?;
    let mut before = 0.0;
    let mut after = 0.0;
    let mut top = 0.0;
    let mut metric = DWRITE_HIT_TEST_METRICS::default();
    // SAFETY: positions 1 and 3 are the UTF-16 boundaries of the emoji; output
    // structures are fully sized and initialized for each COM call.
    unsafe {
        layout.HitTestTextPosition(1, false, &mut before, &mut top, &mut metric)?;
        layout.HitTestTextPosition(3, false, &mut after, &mut top, &mut metric)?;
        if after <= before || metric.height <= 0.0 {
            return Err("empty emoji caret interval".into());
        }
        for (fraction, expected) in [(0.15, 1), (0.85, 3)] {
            let mut trailing = BOOL(0);
            let mut inside = BOOL(0);
            layout.HitTestPoint(
                before + (after - before) * fraction,
                top + metric.height * 0.5,
                &mut trailing,
                &mut inside,
                &mut metric,
            )?;
            let hit = metric.textPosition + if trailing.as_bool() { metric.length } else { 0 };
            if !inside.as_bool() || hit != expected {
                return Err(format!("UTF-16 boundary expected {expected}, hit {hit}").into());
            }
        }
    }
    Ok(())
}

pub fn exercise() -> Result<()> {
    let _apartment = Apartment::open()?;
    let layouts = Layouts::new()?;
    match std::env::args().nth(1).as_deref() {
        Some("caret") => check_caret(&layouts),
        Some("bidi") => check_bidi(&layouts),
        Some("raster") => raster(&layouts),
        None => {
            check_caret(&layouts)?;
            check_bidi(&layouts)?;
            raster(&layouts)
        }
        _ => Err("usage: pixelui-windows-text-probe [caret|bidi|raster]".into()),
    }
}

fn check_caret(layouts: &Layouts) -> Result<()> {
    caret(layouts).map_err(|error| format!("DirectWrite UTF-16 hit test: {error}"))?;
    println!("DirectWrite: both UTF-16 emoji boundary hits matched");
    Ok(())
}

fn check_bidi(layouts: &Layouts) -> Result<()> {
    let count =
        mixed_selection(layouts).map_err(|error| format!("DirectWrite Bidi hit test: {error}"))?;
    println!("DirectWrite: {count} disjoint selection components");
    Ok(())
}

fn raster(layouts: &Layouts) -> Result<()> {
    let mixed = layouts.layout("Edit 前橋後 서울 العربية 😀 — Latin wrapping words", 125.0)?;
    let mut metrics = DWRITE_TEXT_METRICS::default();
    // SAFETY: out pointer refers to the metrics structure of the right type.
    unsafe {
        mixed.GetMetrics(&mut metrics)?;
    }
    if metrics.lineCount < 2 || metrics.width <= 0.0 {
        return Err("mixed layout did not wrap".into());
    }
    let mut full =
        Tile::new(160, 120).map_err(|error| format!("creating WIC software target: {error}"))?;
    let reference = full
        .render(Some(&mixed), (3.0, 2.0))
        .map_err(|error| format!("drawing to WIC software target: {error}"))?;
    let ink = reference
        .chunks_exact(4)
        .filter(|pixel| pixel[3] != 0)
        .count();
    if ink < 100
        || reference
            .chunks_exact(4)
            .any(|p| p[0].max(p[1]).max(p[2]) > p[3])
    {
        return Err("unexpected premultiplied BGRA coverage".into());
    }
    let mut tile = Tile::new(64, 32)?;
    for (left, top) in [(0, 0), (37, 19)] {
        let clipped = tile.render(Some(&mixed), (3.0 - left as f32, 2.0 - top as f32))?;
        for row in 0..32 {
            let i = ((top + row) * 160 + left) * 4;
            if clipped[row * 256..(row + 1) * 256] != reference[i..i + 256] {
                return Err(format!(
                    "clipped CPU glyph tile changed pixels at row {row} (origin {left},{top})"
                )
                .into());
            }
        }
    }
    if tile.render(None, (0.0, 0.0))?.iter().any(|&byte| byte != 0) {
        return Err("reused WIC tile retained previous glyph pixels".into());
    }
    println!(
        "WIC software raster: {} wrapped lines, {ink} nontransparent pixels, matching clipped tiles and clean reuse",
        metrics.lineCount
    );
    Ok(())
}
