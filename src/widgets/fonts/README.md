# PixelUI Latin 10 and 12

These compact tables are Latin UI subsets of the two independently drawn
proportional Fusion Pixel strikes by TakWolf and contributors. They contain no
CJK glyphs. Glyph masks, bearings and advances are extracted from the original
BDFs without resampling. The subsets use the name **PixelUI Latin**.

Source: [Fusion Pixel release 2026.11.10](https://github.com/TakWolf/fusion-pixel-font/releases/tag/2026.11.10), `fusion-pixel-font-{10,12}px-proportional-bdf-v2026.11.10.zip`, members `fusion-pixel-{10,12}px-proportional-latin.bdf`.

Regenerate from a checkout with the two extracted Latin BDFs:

```sh
python3 tools/generate_latin_strikes.py \
  fusion-pixel-10px-proportional-latin.bdf \
  fusion-pixel-12px-proportional-latin.bdf
```

Redistribute [OFL.txt](OFL.txt) and the [inherited license notices](LICENSES/)
with binaries that include these tables.

## Aseprite bitmap UI strikes

PixelUI's default theme uses **Aseprite Font** and **Aseprite Mini**, © 2001–2023 David Capello, under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Source: [Aseprite `data/fonts`](https://github.com/aseprite/aseprite/tree/main/data/fonts), as bundled with Aseprite 1.3.18. The PNG sprite sheets were converted to compact one-bit Latin UI subsets with their original glyph advances and pixel grids; a few supplemental symbols were drawn for the Studio menus. Retain the [original copyright and license notice](LICENSES/aseprite-font.txt) with redistribution.

To regenerate, run `python3 tools/generate_aseprite_strikes.py <aseprite-data/fonts>` using Pillow. The Rust renderer does not need Pillow, PNG loading, the Aseprite application, or an installed system font for these glyphs.
