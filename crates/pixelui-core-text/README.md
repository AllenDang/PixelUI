# pixelui-core-text

Private, statically linked workspace support for the macOS CPU text experiment. The only runtime dependencies are the OS Core Foundation, Core Text and Core Graphics frameworks. No separate executable, dylib, font file or subprocess is built or shipped for this crate.

Native pointers and ownership rules stay behind this crate. The widget layer passes projected UTF-8 and uses projected byte offsets for caret, hit and selection; framework-owned editor state never holds a native context. Quartz rasterizes into a reusable 256×32 premultiplied RGBA tile. The regular PixelUI compositor blends the tile into the existing CPU target.

This is not a standalone consumer API or a release configuration. It is selected locally by `macos-native-text-experiment` on macOS without the opt-in font. See [the Gallery-size evidence](../../docs/evidence/Gallery-size.md). Nothing has been published. If selected for release, packaging verification must include this static source dependency.
