//! Safe CPU raster primitives. Colors are byte-space premultiplied RGBA internally.

use std::{fmt, ops::Range};

use bytemuck::{Pod, TransparentWrapper, Zeroable, cast_slice, cast_slice_mut};

use crate::scene::{RectPx, Rgba};

#[cfg(all(
    feature = "widgets",
    not(all(
        not(feature = "pixel-font-zh-hans"),
        any(
            all(target_os = "macos", feature = "macos-native-text-experiment"),
            all(
                target_os = "linux",
                target_env = "gnu",
                feature = "linux-native-text-experiment"
            )
        )
    ))
))]
pub(crate) mod glyphs;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExtentPx {
    pub width: u32,
    pub height: u32,
}

impl ExtentPx {
    /// Physical pixel bounds at the origin, with exclusive right and bottom
    /// edges. Rejects dimensions that do not fit signed scene coordinates.
    pub fn bounds(self) -> Result<RectPx, RasterError> {
        Ok(RectPx {
            left: 0,
            top: 0,
            right: i32::try_from(self.width).map_err(|_| RasterError::ExtentTooLarge)?,
            bottom: i32::try_from(self.height).map_err(|_| RasterError::ExtentTooLarge)?,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

/// One premultiplied RGBA8 pixel. Raw fields are private to preserve alpha invariants.
#[derive(Clone, Copy, Default, PartialEq, Eq, TransparentWrapper)]
#[repr(transparent)]
pub struct Pixel(RasterWord);

// The native backing buffer and the ordinary CPU frame share the same word
// layout while painting. Keep the plain-bits type private: the public Pixel
// API still constructs only premultiplied colors.
#[derive(Clone, Copy, Default, PartialEq, Eq, Pod, Zeroable)]
#[repr(transparent)]
struct RasterWord {
    bits: u32,
}

impl fmt::Debug for Pixel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Pixel").field(&self.rgba()).finish()
    }
}

impl Pixel {
    pub const TRANSPARENT: Self = Self(RasterWord { bits: 0 });

    fn premultiplied(rgba: [u8; 4]) -> Self {
        Self(RasterWord {
            bits: u32::from_be_bytes(rgba),
        })
    }

    pub fn from_straight(color: Rgba) -> Self {
        let channels = u32::from_be_bytes([color.red, color.green, color.blue, 0]);
        Self(RasterWord {
            bits: scale_channels(channels, color.alpha) | u32::from(color.alpha),
        })
    }

    /// Returns `[premultiplied red, green, blue, alpha]`.
    pub fn rgba(self) -> [u8; 4] {
        self.0.bits.to_be_bytes()
    }

    fn over(self, dest: Self) -> Self {
        let alpha = self.0.bits as u8;
        match alpha {
            0 => dest,
            255 => self,
            _ => Self(RasterWord {
                // Both operands are premultiplied: each channel sum is
                // bounded by the resulting alpha (at most 255). Thus adding
                // the whole words cannot carry from one channel to another.
                bits: self.0.bits + scale_channels(dest.0.bits, 255 - alpha),
            }),
        }
    }

    #[inline]
    fn opaque_word(self, background: Rgb) -> u32 {
        // The canvas and ordinary opaque widget chrome use this path. Avoid building
        // a second premultiplied pixel just to pack its already-opaque RGB.
        if self.0.bits as u8 == 255 {
            return self.0.bits >> 8;
        }
        self.over(Self::premultiplied([
            background.red,
            background.green,
            background.blue,
            255,
        ]))
        .0
        .bits
            >> 8
    }
}

fn scale_channels(channels: u32, coverage: u8) -> u32 {
    const LANES: u32 = 0x00ff_00ff;
    let pair = |lanes: u32| {
        let biased = (lanes & LANES) * u32::from(coverage) + 0x0080_0080;
        // In each 16-bit lane the product is at most 65025. The bias and
        // correction fit without a carry and give (product + 127) / 255.
        ((biased + ((biased >> 8) & LANES)) >> 8) & LANES
    };
    (pair(channels >> 8) << 8) | pair(channels)
}

#[cfg(test)]
fn multiply(channel: u8, coverage: u8) -> u8 {
    ((u16::from(channel) * u16::from(coverage) + 127) / 255) as u8
}

/// Physical border thickness in source texels; the center must be at least one texel on each axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SliceInsetsPx {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RasterError {
    ExtentTooLarge,
    StrideTooSmall {
        minimum: usize,
        actual: usize,
    },
    PixelCountOverflow,
    SliceTooShort {
        minimum: usize,
        actual: usize,
    },
    InvalidInsets {
        extent: ExtentPx,
        insets: SliceInsetsPx,
    },
}

impl fmt::Display for RasterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for RasterError {}

#[derive(Clone, Copy)]
struct Layout {
    extent: ExtentPx,
    bounds: RectPx,
    stride: usize,
}

impl Layout {
    fn checked(extent: ExtentPx, stride: usize, len: usize) -> Result<Self, RasterError> {
        let bounds = extent.bounds()?;
        let width = extent.width as usize;
        let height = extent.height as usize;
        if stride < width {
            return Err(RasterError::StrideTooSmall {
                minimum: width,
                actual: stride,
            });
        }
        let minimum = if width == 0 || height == 0 {
            0
        } else {
            (height - 1)
                .checked_mul(stride)
                .and_then(|offset| offset.checked_add(width))
                .ok_or(RasterError::PixelCountOverflow)?
        };
        if minimum > len {
            return Err(RasterError::SliceTooShort {
                minimum,
                actual: len,
            });
        }
        Ok(Self {
            extent,
            bounds,
            stride,
        })
    }

    fn span(self, y: i32, area: RectPx) -> Range<usize> {
        let offset = y as usize * self.stride;
        offset + area.left as usize..offset + area.right as usize
    }
}

/// Borrowed pixel source. `stride` is in pixels, not bytes.
pub struct Pixmap<'a> {
    pixels: &'a [Pixel],
    layout: Layout,
}

impl<'a> Pixmap<'a> {
    pub fn new(pixels: &'a [Pixel], extent: ExtentPx, stride: usize) -> Result<Self, RasterError> {
        Ok(Self {
            pixels,
            layout: Layout::checked(extent, stride, pixels.len())?,
        })
    }

    fn patch(&self, left: u32, top: u32, right: u32, bottom: u32) -> Self {
        let extent = ExtentPx {
            width: right - left,
            height: bottom - top,
        };
        let offset = top as usize * self.layout.stride + left as usize;
        let bounds = RectPx {
            left: 0,
            top: 0,
            right: extent.width as i32,
            bottom: extent.height as i32,
        };
        Self {
            pixels: &self.pixels[offset..],
            layout: Layout {
                extent,
                bounds,
                stride: self.layout.stride,
            },
        }
    }
}

/// Borrowed raster target. Drawing clips to its actual extent; row padding is not touched.
pub struct Canvas<'a> {
    pixels: &'a mut [Pixel],
    layout: Layout,
}

impl<'a> Canvas<'a> {
    pub fn new(
        pixels: &'a mut [Pixel],
        extent: ExtentPx,
        stride: usize,
    ) -> Result<Self, RasterError> {
        let layout = Layout::checked(extent, stride, pixels.len())?;
        Ok(Self { pixels, layout })
    }

    pub(crate) fn new_native_words(
        words: &'a mut [u32],
        extent: ExtentPx,
        stride: usize,
    ) -> Result<Self, RasterError> {
        let mut canvas = Self::native_target(words, extent, stride)?;
        canvas.clear(canvas.layout.bounds);
        Ok(canvas)
    }

    #[cfg(any(
        test,
        all(target_os = "macos", feature = "macos-native-shell-experiment"),
        all(
            target_os = "linux",
            target_env = "gnu",
            feature = "linux-native-shell-experiment"
        )
    ))]
    pub(crate) fn new_native_region(
        words: &'a mut [u32],
        extent: ExtentPx,
        stride: usize,
        area: RectPx,
    ) -> Result<Self, RasterError> {
        let mut canvas = Self::native_target(words, extent, stride)?;
        // Keep every raster operation inside damage: words outside it are
        // flattened pixels, not valid premultiplied blend destinations.
        canvas.layout.bounds = canvas.layout.bounds.intersect(area).unwrap_or(RectPx {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        });
        canvas.clear(canvas.layout.bounds);
        Ok(canvas)
    }

    fn native_target(
        words: &'a mut [u32],
        extent: ExtentPx,
        stride: usize,
    ) -> Result<Self, RasterError> {
        Self::new(Pixel::wrap_slice_mut(cast_slice_mut(words)), extent, stride)
    }

    /// Save a fully painted, tightly packed region without converting its alpha.
    /// Failure to reserve the cache has no effect on the frame.
    pub(crate) fn remember_native(&self, area: RectPx, saved: &mut Vec<u32>) -> bool {
        if area.intersect(self.layout.bounds) != Some(area) {
            return false;
        }
        let Some(length) = (area.right.abs_diff(area.left) as usize)
            .checked_mul(area.bottom.abs_diff(area.top) as usize)
        else {
            return false;
        };
        saved.clear();
        if saved.try_reserve_exact(length).is_err() {
            return false;
        }
        for y in area.top..area.bottom {
            saved.extend_from_slice(cast_slice(Pixel::peel_slice(
                &self.pixels[self.layout.span(y, area)],
            )));
        }
        true
    }

    /// Restore premultiplied words captured by `remember_native`.
    pub(crate) fn restore_native(&mut self, area: RectPx, saved: &[u32]) {
        assert_eq!(area.intersect(self.layout.bounds), Some(area));
        let width = area.right.abs_diff(area.left) as usize;
        assert_eq!(saved.len(), width * area.bottom.abs_diff(area.top) as usize);
        for (y, row) in (area.top..area.bottom).zip(saved.chunks_exact(width)) {
            Pixel::peel_slice_mut(&mut self.pixels[self.layout.span(y, area)])
                .copy_from_slice(cast_slice(row));
        }
    }

    pub(crate) fn finish_native_words(self, background: Rgb) {
        let area = self.layout.bounds;
        for y in area.top..area.bottom {
            for pixel in &mut self.pixels[self.layout.span(y, area)] {
                pixel.0.bits = pixel.opaque_word(background);
            }
        }
    }

    /// Replaces the area with transparent black; does not blend.
    pub fn clear(&mut self, area: RectPx) {
        if let Some(area) = self.layout.bounds.intersect(area) {
            for y in area.top..area.bottom {
                self.pixels[self.layout.span(y, area)].fill(Pixel::TRANSPARENT);
            }
        }
    }

    /// Source-over fill using a straight-alpha color.
    pub fn fill(&mut self, area: RectPx, color: Rgba) {
        let Some(area) = self.layout.bounds.intersect(area) else {
            return;
        };
        let pixel = Pixel::from_straight(color);
        match color.alpha {
            0 => {}
            255 => {
                for y in area.top..area.bottom {
                    self.pixels[self.layout.span(y, area)].fill(pixel);
                }
            }
            _ => {
                for y in area.top..area.bottom {
                    for dest in &mut self.pixels[self.layout.span(y, area)] {
                        *dest = pixel.over(*dest);
                    }
                }
            }
        }
    }

    #[cfg(all(
        not(feature = "pixel-font-zh-hans"),
        any(
            all(target_os = "macos", feature = "macos-native-text-experiment"),
            all(
                target_os = "linux",
                target_env = "gnu",
                feature = "linux-native-text-experiment"
            )
        )
    ))]
    pub(crate) fn composite_text_tile(
        &mut self,
        tile: RectPx,
        bytes: &[u8],
        stride: usize,
        [r, g, b, a]: [usize; 4],
    ) {
        let Some(area) = self.layout.bounds.intersect(tile) else {
            return;
        };
        let width = tile.right.abs_diff(tile.left) as usize;
        let rows = tile.bottom.abs_diff(tile.top) as usize;
        if width.checked_mul(4).is_none_or(|bytes| bytes > stride)
            || rows
                .checked_mul(stride)
                .is_none_or(|length| length > bytes.len())
        {
            return;
        }
        let left = area.left.abs_diff(tile.left) as usize * 4;
        let drawn = area.right.abs_diff(area.left) as usize * 4;
        for y in area.top..area.bottom {
            let start = y.abs_diff(tile.top) as usize * stride + left;
            let source = bytes[start..start + drawn].chunks_exact(4);
            for (dest, pixel) in self.pixels[self.layout.span(y, area)]
                .iter_mut()
                .zip(source)
            {
                let alpha = pixel[a];
                *dest = Pixel::premultiplied([
                    pixel[r].min(alpha),
                    pixel[g].min(alpha),
                    pixel[b].min(alpha),
                    alpha,
                ])
                .over(*dest);
            }
        }
    }

    /// Source-over nearest-neighbor blit, at destination pixel centers.
    /// Clipping never changes the source mapping; `clip` only limits the writes.
    pub fn blit_nearest(&mut self, source: &Pixmap<'_>, destination: RectPx, clip: RectPx) {
        let Some(area) = self
            .layout
            .bounds
            .intersect(destination)
            .and_then(|area| area.intersect(clip))
        else {
            return;
        };
        let extent = source.layout.extent;
        if extent.width == 0 || extent.height == 0 {
            return;
        }
        let horizontal =
            AxisSamples::new(extent.width, destination.left, destination.right, area.left);
        let mut vertical =
            AxisSamples::new(extent.height, destination.top, destination.bottom, area.top);
        for y in area.top..area.bottom {
            let start = vertical.take() * source.layout.stride;
            let row = &source.pixels[start..start + extent.width as usize];
            let mut x = horizontal;
            for dest in &mut self.pixels[self.layout.span(y, area)] {
                *dest = row[x.take()].over(*dest);
            }
        }
    }

    /// Composite an integer-zoom image over an opaque window-aligned 8px checkerboard.
    /// Each texel is composed once per checker color and the prepared row is reused across
    /// the source row's destination pixels. The stack tiles bound scratch storage on wide views.
    #[cfg(feature = "widgets")]
    pub(crate) fn blit_integer_over_checker(
        &mut self,
        source: &Pixmap<'_>,
        (x, y): (i64, i64),
        zoom: u8,
        clip: RectPx,
        checker: [Rgba; 2],
    ) {
        let Some(area) = self.layout.bounds.intersect(clip) else {
            return;
        };
        let zoom = i64::from(zoom);
        let colors = checker.map(Pixel::from_straight);
        let source_end = x + zoom * i64::from(source.layout.extent.width);
        let mut rows = [[Pixel::TRANSPARENT; 512]; 2];
        let mut left = i64::from(area.left);
        while left < i64::from(area.right) {
            let right = (left + rows[0].len() as i64).min(i64::from(area.right));
            let tile = RectPx {
                left: left as i32,
                right: right as i32,
                ..area
            };
            let mut built_for = None;
            for dst_y in tile.top..tile.bottom {
                let sy = (i64::from(dst_y) - y).div_euclid(zoom);
                let sy = (0..i64::from(source.layout.extent.height))
                    .contains(&sy)
                    .then_some(sy as usize);
                if built_for != Some(sy) {
                    built_for = Some(sy);
                    let mut current = left;
                    while current < right {
                        let (src, end) = match sy {
                            Some(sy) if (x..source_end).contains(&current) => {
                                let sx = (current - x) / zoom;
                                (
                                    source.pixels[sy * source.layout.stride + sx as usize],
                                    (x + (sx + 1) * zoom).min(right),
                                )
                            }
                            Some(_) if current < x => (Pixel::TRANSPARENT, x.min(right)),
                            _ => (Pixel::TRANSPARENT, right),
                        };
                        let pair = colors.map(|base| src.over(base));
                        while current < end {
                            let run = end.min((current / 8 + 1) * 8);
                            let parity = (current / 8) as usize & 1;
                            let offset = (current - left) as usize..(run - left) as usize;
                            rows[0][offset.clone()].fill(pair[parity]);
                            rows[1][offset].fill(pair[parity ^ 1]);
                            current = run;
                        }
                    }
                }
                self.pixels[self.layout.span(dst_y, tile)]
                    .copy_from_slice(&rows[(dst_y as usize / 8) & 1][..(right - left) as usize]);
            }
            left = right;
        }
    }

    /// Paints nine nonoverlapping nearest-neighbor patches. Corners keep their native
    /// size when they fit; undersized borders share the available space proportionally.
    pub fn blit_nine_slice(
        &mut self,
        source: &Pixmap<'_>,
        destination: RectPx,
        insets: SliceInsetsPx,
        clip: RectPx,
    ) -> Result<(), RasterError> {
        let extent = source.layout.extent;
        if u64::from(insets.left) + u64::from(insets.right) >= u64::from(extent.width)
            || u64::from(insets.top) + u64::from(insets.bottom) >= u64::from(extent.height)
        {
            return Err(RasterError::InvalidInsets { extent, insets });
        }
        let Some(clip) = self
            .layout
            .bounds
            .intersect(destination)
            .and_then(|area| area.intersect(clip))
        else {
            return Ok(());
        };
        let sx = [0, insets.left, extent.width - insets.right, extent.width];
        let sy = [0, insets.top, extent.height - insets.bottom, extent.height];
        let dx = destination_edges(
            destination.left,
            destination.right,
            insets.left,
            insets.right,
        );
        let dy = destination_edges(
            destination.top,
            destination.bottom,
            insets.top,
            insets.bottom,
        );
        for row in 0..3 {
            for column in 0..3 {
                let target = RectPx {
                    left: dx[column],
                    top: dy[row],
                    right: dx[column + 1],
                    bottom: dy[row + 1],
                };
                if target.intersect(clip).is_some() {
                    let patch = source.patch(sx[column], sy[row], sx[column + 1], sy[row + 1]);
                    self.blit_nearest(&patch, target, clip);
                }
            }
        }
        Ok(())
    }

    /// Composites the clipped area over an opaque background into `0x00RRGGBB` words.
    /// Destination extent must match the canvas; `stride` is in words.
    pub fn write_xrgb(
        &self,
        area: RectPx,
        background: Rgb,
        pixels: &mut [u32],
        stride: usize,
    ) -> Result<(), RasterError> {
        let output = Layout::checked(self.layout.extent, stride, pixels.len())?;
        if let Some(area) = self.layout.bounds.intersect(area) {
            for y in area.top..area.bottom {
                let output_row = &mut pixels[output.span(y, area)];
                let span = self.layout.span(y, area);
                for (out, pixel) in output_row.iter_mut().zip(&self.pixels[span]) {
                    *out = pixel.opaque_word(background);
                }
            }
        }
        Ok(())
    }
}

fn destination_edges(start: i32, end: i32, near: u32, far: u32) -> [i32; 4] {
    let size = u64::from(start.abs_diff(end));
    let total = u64::from(near) + u64::from(far);
    let (near, far) = if size < total {
        let near = size * u64::from(near) / total;
        (near, size - near)
    } else {
        (u64::from(near), u64::from(far))
    };
    [
        start,
        (i64::from(start) + near as i64) as i32,
        (i64::from(end) - far as i64) as i32,
        end,
    ]
}

/// Advances by exact integer fractions instead of dividing for every output pixel.
#[derive(Clone, Copy)]
struct AxisSamples {
    index: u64,
    remainder: u64,
    step: u64,
    step_remainder: u64,
    denominator: u64,
}

impl AxisSamples {
    fn new(source_len: u32, start: i32, end: i32, clipped_start: i32) -> Self {
        let denominator = 2 * u64::from(start.abs_diff(end));
        let step = 2 * u64::from(source_len);
        // Distances on the destination can span all of i32; source length is at most i32::MAX.
        let initial = (2 * u64::from(start.abs_diff(clipped_start)) + 1) * u64::from(source_len);
        Self {
            index: initial / denominator,
            remainder: initial % denominator,
            step: step / denominator,
            step_remainder: step % denominator,
            denominator,
        }
    }

    fn take(&mut self) -> usize {
        let index = self.index as usize;
        self.index += self.step;
        self.remainder += self.step_remainder;
        if self.remainder >= self.denominator {
            self.index += 1;
            self.remainder -= self.denominator;
        }
        index
    }
}

#[cfg(test)]
mod tests;
