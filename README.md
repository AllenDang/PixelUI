# pixelui

A retained-mode Rust UI toolkit for pixel art tools and other pixel-oriented desktop apps. It paints its own widgets in native windows on Windows, macOS, and Linux (X11 and Wayland), with no GPU renderer required.

**Built for AI coding agents.** The design goal is simple: give an agent your UI requirements and [one GBNF file](docs/api/pixelui.gbnf), and it can build a working interface in plain Rust. The file includes API signatures, feature flags, and wiring recipes. Give the agent the full file as text, including comments; using it as a generation constraint is optional. It is not a runtime dependency.

- **Crisp pixels.** The CPU renderer redraws on demand, tracks dirty regions, and keeps canvas pixels sharp with nearest-neighbor sampling and integer zoom in physical pixels.
- **Desktop widgets in a pixel theme.** Compose layouts, menus, tables, trees, and canvases. Opt into Unicode text editing with native IME integration, clipboard and file dialogs, or AccessKit accessibility.

## Find the grammar in a Cargo project

The crate includes `docs/api/pixelui.gbnf`. From your app, run `cargo metadata --format-version 1` and find the resolved `pixelui` dependency in `packages`. Open `docs/api/pixelui.gbnf` relative to the directory containing its `manifest_path`. For crates.io releases, you can also browse `https://docs.rs/crate/pixelui/<version>/source/docs/api/pixelui.gbnf` using the resolved version.

Adding the dependency does not tell an agent to read the file. Ask it explicitly, or put this in your app's `AGENTS.md`:

> Before writing or changing pixelui code, use `cargo metadata --format-version 1` to locate the resolved `pixelui` package and read its `docs/api/pixelui.gbnf` in full, including comments.

## Try it

From this checkout, with Rust installed via `rustup`:

```sh
# A small editable notes app
cargo run --locked --features text-widgets --example quick_notes

# The interactive widget gallery
cargo run --locked --release --features text-widgets,desktop-services,accessibility --example gallery
```

Start with the [minimal window](examples/minimal.rs) or [Quick Notes](examples/quick_notes.rs). See the [build guide](docs/BUILD.md) for feature flags and platform notes.

Pixelui is in development; native IME and desktop integration are not yet fully verified across all target configurations.

PixelUI is [MIT licensed](LICENSE). The optional Simplified Chinese font is separately licensed under SIL OFL 1.1.
