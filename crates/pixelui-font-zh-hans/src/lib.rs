//! Unmodified Fusion Pixel 12px proportional Simplified Chinese font data.

#![no_std]
#![deny(unsafe_code)]

/// The family name declared in the font's OpenType name table.
pub const FAMILY: &str = "Fusion Pixel 12px Prop zh-Hans";

/// Font bytes for one face, not a collection. Does not load or install a system font.
pub static TTF: &[u8] = include_bytes!("../assets/fusion-pixel-12px-proportional-zh_hans.ttf");
