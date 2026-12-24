//! Theme defaults, premultiplied images and nine-slice skins.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    pub workspace: Rgb,
    pub text: Rgba,
    pub muted_text: Rgba,
    pub surface: Rgba,
    pub pressed: Rgba,
    pub accent: Rgba,
    pub track: Rgba,
    pub disabled: Rgba,
    pub font_size: u16,
    pub padding: u16,
    /// Prefer native bitmap lettering. Mixed UI labels retain available bitmap
    /// glyphs and optically match the shaped fallback. Editable text is unchanged.
    pub pixel_text: bool,
}

impl Default for Theme {
    fn default() -> Self {
        Self::bitmap_studio()
    }
}

impl Theme {
    /// Cool chrome gray, warm panel gray, and tool gray for workspace composition.
    pub const MIST: Rgba = color(215, 220, 222);
    pub const OAT: Rgba = color(224, 222, 214);
    pub const SAGE: Rgba = color(214, 222, 216);
    /// Reserved for focus outlines; not a selection or button fill.
    pub const FOCUS: Rgba = color(164, 255, 52);
    /// Reserved for small warning indicators.
    pub const WARNING: Rgba = color(255, 244, 48);

    /// PixelUI's default retro studio palette.
    pub const fn bitmap_studio() -> Self {
        Self {
            workspace: Rgb {
                red: 128,
                green: 128,
                blue: 128,
            },
            text: color(0, 0, 0),
            muted_text: color(87, 88, 89),
            surface: color(255, 255, 255),
            pressed: color(171, 181, 187),
            accent: color(32, 32, 32),
            track: color(128, 128, 128),
            disabled: color(213, 213, 213),
            font_size: 12,
            padding: 7,
            pixel_text: true,
        }
    }
}

pub(super) const fn color(red: u8, green: u8, blue: u8) -> Rgba {
    Rgba {
        red,
        green,
        blue,
        alpha: 255,
    }
}

/// An owned, tightly packed premultiplied RGBA image.
pub struct Image {
    pub(super) extent: ExtentPx,
    pixels: Vec<Pixel>,
}

impl Image {
    pub fn new(extent: ExtentPx, pixels: Vec<Pixel>) -> Result<Self, WidgetError> {
        Pixmap::new(&pixels, extent, extent.width as usize)?;
        if extent.width == 0
            || extent.height == 0
            || u64::from(extent.width) * u64::from(extent.height) != pixels.len() as u64
        {
            return Err(WidgetError::InvalidImage);
        }
        Ok(Self { extent, pixels })
    }

    pub const fn extent(&self) -> ExtentPx {
        self.extent
    }

    pub fn pixels(&self) -> &[Pixel] {
        &self.pixels
    }

    pub(super) fn pixmap(&self) -> Result<Pixmap<'_>, RasterError> {
        Pixmap::new(&self.pixels, self.extent, self.extent.width as usize)
    }
}

pub struct Skin {
    pub(super) image: Image,
    pub(super) insets: SliceInsetsPx,
}

impl Skin {
    pub fn new(image: Image, insets: SliceInsetsPx) -> Result<Self, WidgetError> {
        let extent = image.extent;
        if u64::from(insets.left) + u64::from(insets.right) >= u64::from(extent.width)
            || u64::from(insets.top) + u64::from(insets.bottom) >= u64::from(extent.height)
        {
            return Err(RasterError::InvalidInsets { extent, insets }.into());
        }
        Ok(Self { image, insets })
    }
}

impl Skin {
    pub const fn image(&self) -> &Image {
        &self.image
    }

    pub const fn insets(&self) -> SliceInsetsPx {
        self.insets
    }
}
