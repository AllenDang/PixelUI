# Run, verify, and stage PixelUI

The public examples are the **minimal native window**, a small **Quick Notes** app, and the **complete Gallery**. See the [implementation contract](IMPLEMENTATION_SPEC.md) for the v1 gates; local staging is not a release.

These instructions assume a repository checkout. The crates.io package includes the public examples and GBNF, but not the repository's CI, integration tests, or development tools.

The [AI-first API design review](AI_API_DESIGN.md) tracks whether ordinary Rust consumers can implement the intended behavior, separately from the grammar's generation checks.

## Policy

- Use `rustup`; `rust-toolchain.toml` pins Rust, Clippy and rustfmt. Both direct dependencies and all transitive versions are locked in `Cargo.lock`. Use `--locked`; refresh deliberately, then rerun applicable gates and size comparisons.
- No host-specific ISA flags (`target-cpu=native` etc.). Use the native build jobs in `.github/workflows/verification.yml`; the Linux release build host uses Ubuntu 22.04/glibc 2.35, and macOS uses an explicit deployment target of 13.0. Build each macOS architecture separately. Windows uses the native MSVC target.
- Direct runtime crates: `winit` and `softbuffer`, defaults disabled. Linux enables X11/Wayland and dynamically loads platform client libraries. Neither KMS nor client-side Adwaita theming is enabled; Wayland fallback window decorations may be minimal. No GPU renderer, asset or font bundled. Runtime desktop client libraries/compositor are host prerequisites, not part of the ZIP. `ldd` cannot show libraries loaded on demand, so retain the Linux window smoke on both window systems.
- S0 browser, mobile and other OS targets are not supported. The staging archives are test fixtures only; CI uploads size/linkage reports, not binaries. Shipping later requires license notices and real packaging evidence under S6.

## Verify and run

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
cargo run --locked --release --example minimal
```

The [CI workflow](../.github/workflows/verification.yml) also checks the full Gallery, all features, and standalone platform probes. Run the applicable checks when changing feature-gated code.

The minimal example opens a 640×400 logical-pixel window and runs until it is closed. There is no in-app test mode. The external package runner observes the default binary for up to 20 s and terminates its own child process. It checks native window visibility on macOS/Win32/X11 and actual top-level buffer submission in the Wayland trace. Visibility is not a pixel-correctness assertion.

## Choose a runner for an ordinary Rust app

| Intent | Cargo features | Runner |
|---|---|---|
| Blank native window | None | `run_blank_window` ([minimal](../examples/minimal.rs)) |
| Present a retained scene without a callback | None | `desktop::run_scene_windows` ([two scenes](../tools/example-probes/apps/native_scene.rs)) |
| Typed buttons, lists, dialogs inside the scene, canvas and other widgets | `widgets` | `desktop::run_interactive_windows` |
| Background results from Tokio or threads | `widgets` | `desktop::run_interactive_windows_with_messages` |
| Editable text and IME | `text-widgets` | `desktop::run_interactive_windows` |
| Native picker, file drops or system clipboard | `desktop-services` (also `text-widgets` for retained editors) | `desktop::run_desktop_windows` |
| Native accessibility projection | add `accessibility` | Use `Widgets::set_accessible_name` for a custom spoken name |
| Standalone document editing with no widgets or window | `text-edit` | No runner; use `text::TextEditor` ([Unicode edit and undo](../tools/example-probes/apps/text_editor.rs)) |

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

The example discards missed updates. For results you need to keep, handle `UiSendError::Full(T)` (64 pending messages per window) and `Closed(T)` explicitly. Accepted messages can still be discarded if the window closes first. Do not borrow `Scene` or `Widgets` into the task, or block the UI thread waiting for it. See the [two-window thread example](../tools/fixtures/gbnf/compose_ui_sender.rs) for a version without Tokio. This runner does not expose native file dialogs, drops, or managed clipboard callbacks.

For an existing AppKit host that needs UTF-16 conversion without a PixelUI runner, enable `appkit-client` and use [`text::appkit::Client`](../tools/api-consumers/appkit_client.rs). It translates marked/committed ranges and owns the editor; it does not install an `NSTextInputClient` or a native IME. `allow_context: false` denies `substring` requests but does not redact owner-side `snapshot` or `committed` reads. Ordinary editable widgets only need `text-widgets`; the native comparison features are not required to enable input or accessibility.

Start with [`examples/quick_notes.rs`](../examples/quick_notes.rs), a hand-written single-file app using only public APIs. Create scene nodes, bind ordinary widgets with `Widgets::bind_managed`, measure their layout, and run the window with its typed handler. Quick Notes appends to an initially empty keyed list without rebinding, clears the draft only after the list update succeeds, and returns focus to the same editor. The app and editor both have an intentional byte limit here because the note itself is the display label.

Enter in the field, the Add button and Ctrl/Command+S all invoke the same app command. A live IME transaction, including one without visible marked text, defers submission rather than clearing the draft.

For editable fields, use `Widgets::label_field` to project an existing visible label as the field's accessible name. The `accessibility` feature enables the bridge; the [offscreen Quick Notes test](../tests/quick_notes_ime.rs) covers the projected name and routed Add action, not a screen reader or the system bridge.

For explicit actions such as Open or Save that must not take focus away from a composing editor, use `Widgets::set_text_action_guards`. Guarding an action does not give it the field's Enter binding or intercept explicit `perform` calls.

```sh
cargo check --locked --features text-widgets --example quick_notes
cargo test --locked --features text-widgets --example quick_notes # headless handler test
cargo run --locked --features text-widgets,accessibility --example quick_notes
```

For more public-API examples, see the [responsive workspace](../tools/api-consumers/workspace.rs), [tile catalog](../tools/api-consumers/catalog.rs), and [two-window files](../tools/api-consumers/files.rs). The catalog uses only `widgets`: bind tabs and a disclosure to their content, then refresh a `VirtualGrid` by key without rebinding or replaying `GridSelected`. `python3 tools/check_api_consumers.py` stages these and the smaller runner, editor and surface recipes as separate Cargo workspaces, verifies the repository's dependency pins, then runs locked checks and tests. It does not launch a window or open files from a picker.

At startup `WidgetWindow::validate` rejects foreign layout leaves, duplicate bounds writers (including toolbar, overlay, dropdown, tooltip and scroll content) and incompatible tracked splitters. Only the owning writer should place each leaf. Prefer `Splitter::for_layout` for a measured divider; use the raw `Splitter::new` when the application owns its geometry. For coupled tab or disclosure state, use `Widgets::bind_tab_pages` or `Widgets::bind_disclosure_content`; raw `PageDeck` remains useful for independent navigation.

For a custom CPU presenter, the feature-free [surface consumer](../tools/api-consumers/surface.rs) combines `Scene`, `Canvas`, `Pixmap`, nine-slice clipping and `DamageJournal` in physical pixels. It simulates buffer reuse and an abandoned submit: keep unsent damage, and call `FramePlan::confirm` only after a successful submit. The example does not choose or qualify a native backend.

| Widget task | Small source to start from |
|---|---|
| Choose an export format, show progress, or display a busy indicator | [Indicators and export dropdown](../examples/panels/desktop_indicators.rs) |
| Overflow a command bar, open a submenu or sheet, or attach hover and keyboard Help | [Commands panel](../examples/panels/desktop_commands.rs) |
| Scroll in both axes or reflow a tiled collection | [Scroll and grid panel](../examples/panels/desktop_scroll_grid.rs) |
| Sort and refresh a keyed table without losing selection | [Responsive workspace](../tools/api-consumers/workspace.rs) |
| Move a selected list item by key, or inspect an outline while expanding a branch | [Navigation panel](../examples/panels/desktop_navigation.rs), [outline panel](../examples/panels/desktop_outline.rs) |
| Copy and paste Unicode with a visible fallback when unavailable | [Desktop services panel](../examples/panels/desktop_services.rs) |
| Preview and apply a swatch, or edit a civil date and time | [Color panel](../examples/panels/desktop_color.rs), [calendar panel](../examples/panels/desktop_calendar.rs) |
| Display or sample a pixel canvas | [Drawing panel](../examples/panels/pixel_canvas.rs) |
| Format a heading, show an image, or use a nine-slice control skin | [Locked styled controls recipe](../tools/example-probes/apps/widget_controls.rs) |

The panels are shared Gallery factories, not standalone files. Use the [panel probes](../tools/example-probes/README.md) to see how to wrap them in a small application. These links are discovery aids, not native behavior tests.

## Compare package size and smoke an unpacked staging archive

Requires Python 3 (standard library only); macOS uses `otool`, Linux `ldd` and `readelf`, Windows Visual Studio Build Tools with `vswhere` and `dumpbin`. Use `python` in place of `python3` if that is the local executable.

```sh
python3 tools/seed_release.py build
python3 tools/seed_release.py smoke
# On Linux (Xvfb + Xauth + xwininfo + Weston with the headless Pixman backend):
bash tools/seed_linux_smoke.sh
```

The tool builds `release` (`3`), `release-s` and `release-z` with the same strip, fat LTO, one codegen unit and abort-on-panic settings. Reports and archives go under `target/seed-release/`: `sizes.json`, `features.txt`, `imports-*.txt`, `release*.zip`. The unpacked smoke defaults to the smallest executable and supports an explicit archive path. This only selects the smallest **seed**; rerun size tests after dependency changes and apply the Q03 performance gate before choosing the v1 release profile.

## Validate API usage GBNF

[`docs/api/pixelui.gbnf`](api/pixelui.gbnf) is the only consumer file. Give the model the complete file as **text** plus its task; decoders normally ignore GBNF comments, which contain the public signatures, feature/target gates and wiring recipes. If the decoder supports GBNF, also pass that same file as its constraint. Four starters cover common tasks; `compose-app` uses actual PixelUI exports in the first import and ordinary Rust for the rest. It does not type-check Rust.

Build the pinned reference validator with CMake and a C++ compiler; then use **Python 3.11 or newer**. The gate validates positive and negative programs, compiles each positive with isolated locked pins, and runs headless assertions for composed sources on the host:

```sh
bash tools/build_gbnf_validator.sh
python3 tools/check_api_grammar.py target/gbnf-tools/build/bin/test-gbnf-validator
```

Pass `--consumer path/to/main.rs` (repeatable) for fresh output, with `--consumer-features widgets,text-widgets` (or `''` for none) for non-starter sources. `--target x86_64-pc-windows-msvc` runs compile checks only. Run `python3 tools/gbnf_public_api.py check` to compare the API index with a fresh rustdoc inventory for your platform. CI checks each target family.

After public API changes, capture the current inventory on macOS, Linux GNU and Windows MSVC using `python3 tools/gbnf_public_api.py snapshot --out target/api-PLATFORM.json` (or add `--target <triple>` for cross-typechecking), then merge and regenerate:

```sh
python3 tools/gbnf_public_api.py merge target/api-{macos,linux,windows}.json --out target/api-reference.txt
python3 tools/pixelui_grammar.py --reference target/api-reference.txt --write
```

For starter, composition rule or recipe edits without API changes, run `python3 tools/pixelui_grammar.py --write`. The API inventory lists signatures and feature/target gates; keep usage guidance in the recipes instead of copying rustdoc into every entry. The 96 KiB guard applies to the whole file. Neither the grammar nor any of its tools is a runtime dependency.

## Internal probes and legacy fixtures

Stage-specific consumers (such as `native_ime_probe`, `retained_scene`, the standalone panel launchers, and the private AppKit comparison) live in the unpublished [`tools/example-probes`](../tools/example-probes/README.md) package. Its README gives their `--bin` commands. The default `cargo run` still opens the native seed; with `--features widgets` it still opens the Cinder Desk workbench.

Run `python3 tools/check_headless_probes.py` to check the standalone panel sources and run the window-free Rust probes. These check runtime/model behavior independently of the grammar; they do not launch any of the native panel apps.

The editable Gallery is split into its panel catalog (`examples/gallery.rs`), workspace layout (`examples/gallery/workspace.rs`), node helpers and independent `examples/panels/` modules. It is not embedded in the grammar. In the library, `src/desktop/` separates the event loop, native input, and presentation; `src/widgets/` separates registry types, input, state, and painting; `src/layout/` separates measurement and arrangement.

### Optional Simplified Chinese pixel font

```sh
cargo run --locked --release --features text-widgets,desktop-services,accessibility,pixel-font-zh-hans --example gallery
```

Without `pixel-font-zh-hans`, the built-in 5×7 glyphs cover Latin UI lettering and common punctuation such as `&`, `…`, and `·`. A label containing an unsupported character is shaped as a whole with system fonts.

`pixel-font-zh-hans` implies `widgets`; neither `widgets` nor the default build implies it. With the feature on, pixel-themed labels containing Latin or Han characters, including ASCII-only English and numbers, prefer the same Fusion Pixel 12px proportional `zh-Hans` face. Missing glyphs can use system faces. This setting is intended for Simplified Chinese UI; a Han character alone does not identify its language. It does not change editable text, native IME, or OS chrome.

The dependency-free [resource crate](../crates/pixelui-font-zh-hans/README.md) holds the only bundled face and its OFL notices. The core source archive and feature-off binaries omit the font. Include the resource crate's `OFL.txt` and `LICENSES/` in font-enabled binary distributions. For a registry release, publish the resource crate before `pixelui`.

### Publish the crates

Use a clean checkout and verify each package before uploading. Publish the optional font first only if its required version is not already on crates.io. If it is already available, skip the first two commands.

```sh
cargo publish --dry-run --manifest-path crates/pixelui-font-zh-hans/Cargo.toml
cargo publish --manifest-path crates/pixelui-font-zh-hans/Cargo.toml
# Wait until the font version is available in the crates.io index.
cargo publish --dry-run --locked -p pixelui
cargo publish --locked -p pixelui
```

To dry-run both packages before the font is on crates.io, use a disposable checkout. In its root `[workspace]`, remove the `exclude` entry and add `"crates/pixelui-font-zh-hans"` to `members`. Then run `cargo publish --dry-run --all-features --locked --allow-dirty -p pixelui-font-zh-hans -p pixelui`. Do not commit that workspace change.

## Run the complete Gallery

```sh
cargo run --locked --release --features text-widgets,desktop-services,accessibility --example gallery
```

Choose a category, then a workspace when the category has more than one:

| Category | Workspaces and demos |
|---|---|
| **Inputs** | **Controls** has buttons, feedback and date/time pickers; **Text & Forms** has text editing, IME, search and form controls. |
| **Data** | **Tables & Trees** puts the table beside the outline inspector; **Tiles & Scroll** gives the tile grid and two-axis viewport the full width. |
| **Interface** | **Tabs & Pages** demos nested navigation and disclosure; **Menus** has the toolbar, menu bar and dialogs; **Layout** has live layout specimens; **Patterns** combines components in an asset workspace. |
| **Canvas** | Pixel canvas and image tools beside the color mixer. |
| **Desktop** | Native clipboard, file dialogs and drops, and screen color sampling where supported. |

The Gallery remembers each category's last workspace and keeps the demos' state when you switch. Click a tab, or focus it with Tab and press Enter. Tab rows can wrap at narrow widths, and individual panes scroll without making the navigation scroll away.

In **Interface → Layout**, shrink the window to compare `Flow` wrapping with fixed-column `Grid` or drag the split divider. In **Interface → Patterns**, try pagination, disclosure, the movable inspector, and the toast together.

The shared implementations live in [`examples/panels/`](../examples/panels/). Append `,pixel-font-zh-hans` for the optional face.

## Reproduce `pan-v1` and the Q01 size comparison

These are development-only tools, not switches on a demo or files to include in a runtime archive.

```sh
cargo build --locked --manifest-path tools/example-probes/Cargo.toml --target-dir target \
  --profile release-z --features perf-tools --bin pan_v1
target/release-z/pan_v1 fixture target/pan-v1.rgba
target/release-z/pan_v1 oracle 1080p
target/release-z/pan_v1 oracle 4k
python3 tools/pan_v1.py target/release-z/pan_v1 measure 1080p target/pan-v1/run-1
python3 tools/pan_v1.py target/release-z/pan_v1 idle 1080p target/pan-v1/idle-1
python3 tools/runtime_sizes.py
```

`oracle` is an offscreen correctness diagnostic. A native `measure` or `idle` run first verifies all 120 states inside the real window. Keep it focused, fully visible, and on a suitable display; the runner does not shrink the client area or continue timing if the diagnostic window loses focus. Use `4k` for an exact 3840×2160 native client when that display mode is available. `pan_v1.py` currently samples macOS/Linux processes; the Rust probe emits raw native timing on all backends. Repeat timed runs three times for each qualifying session and size; this does not establish the hardware/session requirement by itself.

`runtime_sizes.py` builds the complete Gallery by default and writes local comparison ZIPs and separate feature/import reports under `target/q01/gallery/`. Add `--example text_editing` to measure the editor preview, or `--offline` to require a populated Cargo cache. These are local fixtures, not distributed packages; check the import report for required runtimes outside the archive.

## Compare macOS physical footprint

On an unlocked macOS desktop with enough room on a 2× display, and a local CPUI checkout beside PixelUI:

```sh
python3 tools/footprint_probe.py --runs 3 --output target/footprint-baseline
```

The runner builds each fixture with its toolkit's release profile. The CPUI checkout is read-only; the runner builds a small peer under `target/footprint-build/`. Use `--cpui /path/to/cpui` to select a different checkout. It uses Swift to locate a 2× display; `--at x,y` skips detection and uses explicit global logical coordinates. Leave the windows focused and unobstructed, and keep the pointer outside the probe while it runs.

Each toolkit runs the same 800×600 logical window, first with no widgets, then with a Chinese label, a counter button, and an editable Chinese string. The redraw case changes the counter at a targeted 60 Hz. The runner checks native geometry (1600×1200 at 2×), focus/occlusion, zero steady presents for idle, and sustained presents for redraw. It reports the process's startup high-water at 2 seconds for idle workloads and the median and maximum of five once-per-second samples starting at 6 seconds. A mixed-DPI startup that presents at another size before reaching the target is flagged; don't compare that startup peak directly.

Output is macOS `footprint`'s physical footprint in MiB, **not** RSS or a Q03 result. PixelUI's probe uses `perf-tools` and its normal native scene presenter (no widgets in the blank case); the comparison does not isolate accessibility, font libraries, or other dependencies. See `summary.json`, per-run `samples.json`, and `trace.log` under the output directory.

### A/B the experimental IOSurface presenter

```sh
python3 tools/footprint_probe.py --pixelui-ab --runs 3 --output target/footprint-iosurface-ab
```

This builds one PixelUI binary with `macos-iosurface-experiment`, changes only the presenter between processes, and checks the actual backend in the trace. CPUI isn't needed. Add `--case blank` to run just the blank-window gate. The same geometry, visibility and frame-count qualification applies to both variants.

For an individual winit scene/widget runner, the experiment requires both the Cargo feature and `PIXELUI_MACOS_PRESENTER=iosurface`. Without that setting it still uses softbuffer. The experiment paints into a bounded pool of IOSurfaces, keeps only the displayed one after three idle seconds, and releases the contents once occluded. It does not change the separate `run_blank_window` quick-start path or the native shell experiments.

To verify the acquired pixels on macOS before comparing memory, build the `pan_v1` probe with `--features perf-tools,macos-iosurface-experiment` (see the build command above) and run `PIXELUI_MACOS_PRESENTER=iosurface target/release-z/pan_v1 verify 1080p`. This exercises the real backend against the existing 120-state raster oracle; it does not establish the Q03 performance criteria.

## External AppKit desktop checks

```sh
cargo build --locked --manifest-path tools/example-probes/Cargo.toml --target-dir target \
  --profile release-z --features text-widgets,desktop-services,accessibility \
  --bin text_editing --bin desktop_services --bin widget_controls
mkdir -p target/appkit-t4
swiftc -O -framework AppKit -framework CoreGraphics -framework ApplicationServices - \
  -o target/appkit-t4/appkit_t4 < tools/appkit_t4.swift.txt
target/appkit-t4/appkit_t4 "$PWD/target/release-z/desktop_services" \
  "$PWD/target/release-z/text_editing"
```

Requires permitted external AX and event posting in the current native session; it does not request permissions. Use a test clipboard the tool can snapshot and avoid other clipboard activity during the test. The probe covers exact Unicode round-trip and native Cancel. Positive Open/Save and file dragging require separate cases.

### Opt-in AppKit startup comparison

Build `gallery_appkit_experiment` from the [private probe manifest](../tools/example-probes/README.md) to compare the opt-in AppKit runner. It uses the same initial-window-set rules as `run_desktop_windows`: one app callback for all initial windows, independent callbacks for windows opened later, and validation before any native window is shown.

The separate [AppKit runner harness](../tools/macos_appkit_runner/README.md) checks two mapped top-levels from outside the process. This does not certify input, accessibility, IME, file services, or interactive performance.

For the same-source comparison, run `bash tools/macos_appkit_runner/build.sh target/appkit-runner-arm64`. It builds the unchanged Gallery as an independent consumer through the same public runner signature on winit and AppKit. Both use the same text renderer. Separate fixtures check preflight, native close, and stale in-process AX on a retained view. See the [probe documentation](../tools/macos_appkit_runner/README.md).
