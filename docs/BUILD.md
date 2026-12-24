# Run, verify, and stage PixelUI

The public examples are the **minimal native window**, **Quick Notes**, **Components**, and the **Gallery**. See the [implementation contract](IMPLEMENTATION_SPEC.md) for the v1 gates; a local build is not a release qualification.

These instructions assume a repository checkout. The crates.io package includes the public examples and GBNF, but not the repository's CI, integration tests, or development tools.

The [AI-first API design review](AI_API_DESIGN.md) tracks whether ordinary Rust consumers can implement the intended behavior, separately from the grammar's generation checks.

## Policy

- Use `rustup`; `rust-toolchain.toml` pins Rust, Clippy and rustfmt. Both direct dependencies and all transitive versions are locked in `Cargo.lock`. Use `--locked`; refresh deliberately, then rerun applicable gates and size comparisons.
- No host-specific ISA flags (`target-cpu=native` etc.). Use the native build jobs in `.github/workflows/verification.yml`; the Linux release build host uses Ubuntu 22.04/glibc 2.35, and macOS uses an explicit deployment target of 13.0. Build each macOS architecture separately. Windows uses the native MSVC target.
- Windowing and CPU presentation use `winit` and `softbuffer` with their dependency defaults disabled. Linux enables X11/Wayland and dynamically loads platform client libraries. Neither KMS nor client-side Adwaita theming is enabled; Wayland fallback window decorations may be minimal. No GPU renderer, asset or font bundled. Runtime desktop client libraries/compositor are host prerequisites, not part of the ZIP. `ldd` cannot show libraries loaded on demand, so retain the Linux window smoke on both window systems.
- Browser, mobile and other OS targets are not supported. Release packaging and native acceptance are separate from the build and unit-test jobs.

## Verify and run

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked
cargo build --release --locked --example gallery
cargo run --locked --release --example minimal
```

The [CI workflow](../.github/workflows/verification.yml) checks the workspace on Windows, macOS and Linux, with and without `perf-tools`, and builds the Gallery in release mode. The tests do not certify native-window, screen-reader or IME behavior; use the [native acceptance matrix](IMPLEMENTATION_SPEC.md#test-matrix) for that.

The minimal example opens a 640×400 logical-pixel window and runs until it is closed.

## Choose a runner for an ordinary Rust app

Widgets, text editing (including IME), desktop services, and accessibility require no Cargo feature flags on supported targets. `perf-tools` is the only opt-in PixelUI Cargo feature; it is for performance diagnostics.

| Intent | Runner or API |
|---|---|
| Blank native window | `run_blank_window` ([minimal](../examples/minimal.rs)) |
| Present a retained scene without a callback | `desktop::run_scene_windows` |
| Typed buttons, lists, dialogs inside the scene, canvas and other widgets | `desktop::run_interactive_windows` |
| Background results from Tokio or threads | `desktop::run_interactive_windows_with_messages` |
| Editable text and IME | `desktop::run_interactive_windows` |
| Native picker, file drops or system clipboard | `desktop::run_desktop_windows` |
| Native accessibility projection | Use `Widgets::set_accessible_name` for a custom spoken name |
| Standalone document editing without a window | No runner; use `text::TextEditor` |

`run_widget_windows` is a compatibility runner that delivers **only** `WidgetEvent` control changes. Use `run_interactive_windows` for the full `WidgetMessage` stream. Programmatic calls such as `perform` and `edit_text` return synchronously; they do not replay a user event to the callback.

### Send a background result to the UI

Keep the native runner on the main thread. Clone its window-local `UiSender<T>` into a task. `try_send` wakes the UI even when idle; the callback receives `UiEvent::Message(T)` with that window's scene and widgets. `Ready` is sent when the window opens or resumes, and carries a sender for that lifetime. `UiEvent::Widget` carries ordinary widget messages.

For example, given one `WidgetWindow` and its `status_node`, enable Tokio's `rt-multi-thread` and `time` features in your app:

```rust,ignore
use pixelui::desktop::{UiEvent, run_interactive_windows_with_messages};

let runtime = tokio::runtime::Builder::new_multi_thread().enable_time().build()?;
let handle = runtime.handle().clone();
run_interactive_windows_with_messages(vec![window], move |event, sender, scene, widgets| {
    match event {
        UiEvent::Ready => {
            let sender = sender.clone();
            handle.spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                let _ = sender.try_send(String::from("Loaded"));
            });
        }
        UiEvent::Message(text) => widgets.set_label(scene, status_node, text)?,
        UiEvent::Widget(_) => {}
    }
    Ok(())
})?;
```

The example discards missed updates. For results you need to keep, handle `UiSendError::Full(T)` (64 pending messages per window) and `Closed(T)` explicitly. Accepted messages can still be discarded if the window closes first. Do not borrow `Scene` or `Widgets` into the task, or block the UI thread waiting for it. This runner does not expose native file dialogs, drops, or managed clipboard callbacks.

For an existing AppKit host that needs UTF-16 conversion without a PixelUI runner, use [`text::appkit::Client`](../src/text/appkit.rs). It translates marked/committed ranges and owns the editor; it does not install an `NSTextInputClient` or a native IME. `allow_context: false` denies `substring` requests but does not redact owner-side `snapshot` or `committed` reads.

Start with [`examples/quick_notes.rs`](../examples/quick_notes.rs), a hand-written single-file app using only public APIs. Create scene nodes, bind ordinary widgets with `Widgets::bind_managed`, measure their layout, and run the window with its typed handler. Quick Notes appends to an initially empty keyed list without rebinding, clears the draft only after the list update succeeds, and returns focus to the same editor. The app and editor both have an intentional byte limit here because the note itself is the display label.

Enter in the field, the Add button and Ctrl/Command+S all invoke the same app command. A live IME transaction, including one without visible marked text, defers submission rather than clearing the draft.

For editable fields, use `Widgets::label_field` to project an existing visible label as the field's accessible name. The [offscreen Quick Notes test](../tests/quick_notes_ime.rs) covers the projected name and routed Add action, not a screen reader or the system bridge.

For explicit actions such as Open or Save that must not take focus away from a composing editor, use `Widgets::set_text_action_guards`. Guarding an action does not give it the field's Enter binding or intercept explicit `perform` calls.

```sh
cargo check --locked --example quick_notes
cargo test --locked --example quick_notes # headless handler test
cargo run --locked --example quick_notes
```

The offscreen test fixtures also demonstrate a [responsive workspace](../tests/fixtures/workspace.rs), a [tile catalog](../tests/fixtures/catalog.rs), and [two-window file handling](../tests/fixtures/files.rs). Run their integration tests with `cargo test --workspace --locked`; they do not open native windows or file pickers.

At startup `WidgetWindow::validate` rejects foreign layout leaves, duplicate bounds writers (including toolbar, overlay, dropdown, tooltip and scroll content) and incompatible tracked splitters. Only the owning writer should place each leaf. Prefer `Splitter::for_layout` for a measured divider; use the raw `Splitter::new` when the application owns its geometry. For coupled tab or disclosure state, use `Widgets::bind_tab_pages` or `Widgets::bind_disclosure_content`; raw `PageDeck` remains useful for independent navigation.

For a custom CPU presenter, combine `Scene`, `Canvas` and `DamageJournal` in physical pixels. Keep unsent damage, and call `FramePlan::confirm` only after a successful submit.

| Widget task | Small source to start from |
|---|---|
| Choose an export format, show progress, or display a busy indicator | [Indicators and export dropdown](../examples/panels/desktop_indicators.rs) |
| Overflow a command bar, open a submenu or sheet, or attach hover and keyboard Help | [Commands panel](../examples/panels/desktop_commands.rs) |
| Scroll in both axes or reflow a tiled collection | [Scroll and grid panel](../examples/panels/desktop_scroll_grid.rs) |
| Sort and refresh a keyed table without losing selection | [Responsive workspace](../tests/fixtures/workspace.rs) |
| Move a selected list item by key, or inspect an outline while expanding a branch | [Navigation panel](../examples/panels/desktop_navigation.rs), [outline panel](../examples/panels/desktop_outline.rs) |
| Copy and paste Unicode with a visible fallback when unavailable | [Desktop services panel](../examples/panels/desktop_services.rs) |
| Preview and apply a swatch, or edit a civil date and time | [Color panel](../examples/panels/desktop_color.rs), [calendar panel](../examples/panels/desktop_calendar.rs) |
| Display or sample a pixel canvas | [Drawing panel](../examples/panels/pixel_canvas.rs) |
| Compose breadcrumbs, rich text, disclosure and toasts | [Components](../examples/components.rs) |

The panels are shared Gallery factories, not standalone files. These links are discovery aids, not native behavior tests.

## Compare release profile size

Build the same Gallery workload before comparing profiles:

```sh
cargo build --locked --release --example gallery
cargo build --locked --profile release-s --example gallery
cargo build --locked --profile release-z --example gallery
```

The binaries are under `target/{release,release-s,release-z}/examples/`. Compare stripped executable sizes and linked dependencies, then test the profiles that meet the [release requirements](IMPLEMENTATION_SPEC.md#budgets-and-measurement).

## Validate API usage GBNF

[`docs/api/pixelui.gbnf`](api/pixelui.gbnf) is the only consumer file. Give the model the complete file as **text** plus its task; decoders normally ignore GBNF comments, which contain the public signatures, target and opt-in diagnostic requirements, and wiring recipes. If the decoder supports GBNF, also pass that same file as its constraint. Four starters cover common tasks; `compose-app` uses actual PixelUI exports in the first import and ordinary Rust for the rest. It does not type-check Rust.

CI currently checks that the canonical GBNF exists and compiles the Rust examples and fixtures. It does not run a GBNF parser or reconcile the signature index against rustdoc; the former private validation tools are not in this checkout. Keep the inventory in sync when changing the public API.

## Repository layout

The default `cargo run` opens the minimal window. To run a specific demo, use `cargo run --example <name>`.

The Gallery entry point is `examples/gallery.rs`. Its panel catalog and layout live in `examples/gallery/`, including `bitmap_studio.rs`; the other demos live in `examples/panels/`. In the library, `src/desktop/` separates the event loop, native input, and presentation; `src/widgets/` separates registry types, input, state, and painting; `src/layout/` separates measurement and arrangement.

### Pixel lettering and system fonts

The default theme keeps the bundled [Aseprite and Fusion Pixel strikes](../src/widgets/fonts/README.md) unchanged for labels they fully cover. For mixed labels, PixelUI shapes the full line, then applies the original Aseprite glyphs and advances to supported Latin and number clusters. The system font matches their apparent size and weight and uses a short coverage ramp at actual display resolution. This keeps labels visually consistent without collapsing dense strokes and marks into large dots or changing script joining and bidirectional order.

Compare the [Canvas asset shelf](images/gallery-canvas-type.png) and [World Scripts](images/gallery-world-type.png) under **Inputs → Text & Forms**. Font coverage and regional glyph forms depend on the system fonts and locale. No large or script-specific fonts are bundled. On minimal Linux systems, install the Noto Sans families for the scripts you need (for example, `fonts-noto-core` and `fonts-noto-cjk` on Debian or Ubuntu). Editable text, IME, styled rich text and explicit font previews keep their own rendering paths.

Short system-font labels in the pixel theme reuse their shaped layout (up to 192 labels, 96 UTF-8 bytes each per painter). Color, position and damage do not invalidate this relative layout.

### Publish and redistribute

Release distributions should include the [bundled font notices](../src/widgets/fonts/README.md) for both Aseprite (CC BY 4.0) and Fusion Pixel (OFL). Verify the crate before publishing:

```sh
cargo publish --dry-run --locked -p pixelui
cargo publish --locked -p pixelui
```

## Run the complete Gallery

```sh
cargo run --locked --release --example gallery
```

The Gallery uses the standard winit/softbuffer runner and opens on **Studio**. Choose a category in the same window, then a workspace when the category has more than one:

| Category | Workspaces and demos |
|---|---|
| **Studio** | Bitmap Studio, the default pixel editing workspace. |
| **Inputs** | **Controls** has buttons, feedback and date/time pickers; **Text & Forms** has text editing, IME, search and form controls. |
| **Data** | **Tables & Trees** puts the table beside the outline inspector; **Tiles & Scroll** gives the tile grid and two-axis viewport the full width. |
| **Interface** | **Tabs & Pages** demos nested navigation and disclosure; **Menus** has the toolbar, menu bar and dialogs; **Layout** has live layout specimens; **Patterns** combines components in an asset workspace. |
| **Canvas** | Pixel canvas and image tools beside the color mixer. |
| **Desktop** | Native clipboard, file dialogs and drops, and screen color sampling where supported. |

The Gallery remembers each category's last workspace and keeps the demos' state when you switch. Click a tab, or focus it with Tab and press Enter. Tab rows can wrap at narrow widths, and individual panes scroll without making the navigation scroll away.

In **Interface → Layout**, shrink the window to compare `Flow` wrapping with fixed-column `Grid` or drag the split divider. In **Interface → Patterns**, try pagination, disclosure, the movable inspector, and the toast together.

The shared implementations live in [`examples/panels/`](../examples/panels/).

### Bitmap Studio

This is the default Gallery screen. Return to it at any time with the **Studio** tab; switching tabs retains your current image and tools.

![Bitmap Studio in the Gallery, with its pixel canvas, tool palette, and navigator](images/bitmap-studio.png)

[Typography close-up](images/studio-type-detail.png) · [Focused Pencil button](images/studio-focus.png) · [Shared style in Inputs → Controls](images/gallery-controls.png)

Bitmap Studio keeps the menus, two-column tool palette, striped document title, and dithered scrollbars of the [1990 Photoshop 1.0 monochrome workspace](https://www.versionmuseum.com/history-of-adobe-photoshop). The [1.0.7 reference](https://guidebookgallery.org/apps/photoshop/107-mac/) shows the original toolbox and menus. The document remains a 432 × 282 one-bit bitmap; the sample is PixelUI's own lantern artwork.

- **Top:** create a blank image or undo/redo one edit with the toolbar (`⌘/Ctrl+N`, `⌘/Ctrl+Z`).
- **Left / center:** pick a tool and edit the canvas. The Hand drags the view, the wheel or Zoom tool magnifies, and the Eyedropper samples black or white.
- **Right:** click the live navigator to center on a region, change magnification, toggle the pixel grid (shown at 4× and above), or set black/white ink and 1–9 px brush/eraser size.
- **Bottom:** see the active tool hint and whether the document has edits. New, Revert, and Close Document ask before discarding edits. It is an in-memory demo, not a replacement for Photoshop; file I/O is not implemented.

Phosphor green `#A4FF34` is reserved for the outline of the focused control or canvas. It never fills a button or denotes tool selection. Warning yellow `#FFF430` marks unsaved edits and discard confirmation. Together they have a 5% pixel budget; tests check full frames in normal, modal, compact, and Retina layouts. The neutrals are cool Mist `#D7DCDE` for the command bar, warm Oat `#E0DED6` for the inspector, and soft Sage `#D6DED8` for tools and status.

The whole library defaults to `Theme::bitmap_studio()`. Shared controls use the stepped black rim, bright bevel, and hard shadow. Studio's controls and hit targets remain at 150% of their original dimensions, independent of document zoom. The bitmap type rounds to whole device-pixel dots: at 1× density a 1.5× font request uses 2 × 2 dots; at Retina density it uses 3 × 3 dots.

## Performance diagnostics

`perf-tools` enables the internal `pan_v1` oracle and frame instrumentation. To run the in-tree offscreen checks:

```sh
cargo test --locked -p pixelui --features perf-tools --lib desktop::pan_v1
```

This is not a Q03 performance run. The timed workload and native acceptance criteria are specified in the [implementation contract](IMPLEMENTATION_SPEC.md#budgets-and-measurement); the former private measurement harness is not in this checkout.
