# pixelui

A retained-mode Rust UI toolkit for pixel art tools and other pixel-oriented desktop apps. It paints its own widgets in native windows on Windows, macOS, and Linux (X11 and Wayland), with no GPU renderer required.

**Built for AI coding agents.** The design goal is simple: give an agent your UI requirements and [one GBNF file](docs/api/pixelui.gbnf), and it can build a working interface in plain Rust. The file includes API signatures, platform notes, and wiring recipes. Give the agent the full file as text, including comments; using it as a generation constraint is optional. It is not a runtime dependency.

- **Crisp pixels.** The CPU renderer redraws on demand, tracks dirty regions, and keeps canvas pixels sharp with nearest-neighbor sampling and integer zoom in physical pixels.
- **Desktop widgets in a pixel theme.** Compose layouts, menus, tables, trees, and canvases. Use Unicode text editing with native IME integration, clipboard and file dialogs, and AccessKit accessibility on supported platforms.

## Quick start

Use Rust 1.95 or later. Add [pixelui](https://crates.io/crates/pixelui) to your app's `Cargo.toml`:

```toml
[dependencies]
pixelui = "0.5"
```

Put this in `src/main.rs` and run `cargo run` on your desktop:

```rust
fn main() -> Result<(), Box<dyn std::error::Error>> {
    pixelui::run_blank_window(pixelui::WindowOptions::default())
}
```

This opens a native window. Widgets and editable text with IME need no Cargo feature flags. [Quick Notes](examples/quick_notes.rs) shows a complete app with editable text.

When upgrading from PixelUI 0.3, remove the old PixelUI feature names from your manifest. `perf-tools` is the only remaining Cargo feature, and is only for diagnostics.

## Find the grammar in a Cargo project

The crate includes `docs/api/pixelui.gbnf`. From your app, run `cargo metadata --format-version 1` and find the resolved `pixelui` dependency in `packages`. Open `docs/api/pixelui.gbnf` relative to the directory containing its `manifest_path`. For crates.io releases, you can also browse `https://docs.rs/crate/pixelui/<version>/source/docs/api/pixelui.gbnf` using the resolved version.

Adding the dependency does not tell an agent to read the file. Ask it explicitly, or put this in your app's `AGENTS.md`:

> Before writing or changing pixelui code, use `cargo metadata --format-version 1` to locate the resolved `pixelui` package and read its `docs/api/pixelui.gbnf` in full, including comments.

## Try the examples from this repository

From this checkout, with Rust installed via `rustup`:

```sh
# A small editable notes app
cargo run --locked --example quick_notes

# The component gallery, opening on Bitmap Studio
cargo run --locked --release --example gallery

# Retained composites: pagination, disclosure, rich text, floating panels, and toasts
cargo run --locked --example components
```

The Gallery opens in [Bitmap Studio](docs/BUILD.md#bitmap-studio), a one-bit pixel editor inspired by Photoshop 1.0. Use the tabs in the same window to explore **Inputs**, **Data**, **Interface**, **Canvas**, and **Desktop**. Find date and time pickers under **Inputs → Controls**, and search and editing demos under **Inputs → Text & Forms**.

Try the asset workspace in **Interface → Patterns**, the in-window menu bar in **Interface → Menus**, or pixel editing and color tools in **Canvas**. See the [Gallery guide](docs/BUILD.md#run-the-complete-gallery) for the full map.

Bitmap Studio's beveled controls and Aseprite bitmap lettering are the default PixelUI look, not a separate window or theme option.

The Gallery shows [built-in and custom monochrome icons](docs/WIDGET_RUNTIME_API.md#icons) on labels, controls, menus, and search fields.

See the [CPUI comparison](docs/COMPONENT_CATALOG.md#cpui-comparison) for equivalent controls and the new retained composites.

See the [build guide](docs/BUILD.md) for runner choices and platform notes.

Pixelui is in development; native IME and desktop integration are not yet fully verified across all target configurations.

PixelUI is [MIT licensed](LICENSE). The bundled Latin bitmap strikes have [separate font notices](src/widgets/fonts/README.md).
