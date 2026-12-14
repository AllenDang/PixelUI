# pixelui-font-zh-hans

Optional asset-only crate for `pixelui`. It exposes the **unmodified** Fusion Pixel 12px proportional Simplified Chinese face as static TrueType bytes. It has no dependencies, build script, system installation step, or network fetch during build.

- Upstream: [TakWolf/fusion-pixel-font, release `2026.11.10`](https://github.com/TakWolf/fusion-pixel-font/releases/tag/2026.11.10).
- [Release archive](https://github.com/TakWolf/fusion-pixel-font/releases/download/2026.11.10/fusion-pixel-font-12px-proportional-ttf-v2026.11.10.zip) SHA-256: `aa6b4da3f80d95af45f41d74b37db0fa3a832d7f428adeb7234b4758d50bbae9`.
- Member: `fusion-pixel-12px-proportional-zh_hans.ttf` (7,316,996 bytes), SHA-256 `7e93fedda2c55bb37badb2262aaf43b08e3cb5976a0e3de2d90986ce59fe902e`.
- License: [SIL OFL 1.1](OFL.txt). The upstream archive's inherited notices are kept under [`LICENSES/`](LICENSES/). Distributions that opt in and redistribute the font should include `OFL.txt` and the `LICENSES/` tree. Do not sell the font on its own.

Only the `zh-Hans` face is included. This crate does not contain the other locale variants or the upstream build tools.
