# Run, verify, and stage PixelUI

The public examples are the **minimal native window** and the **complete Gallery**. See the [implementation contract](IMPLEMENTATION_SPEC.md) for the v1 gates; local staging is not a release.

## Policy

- Use `rustup`; `rust-toolchain.toml` pins Rust, Clippy and rustfmt. Both direct dependencies and all transitive versions are locked in `Cargo.lock`. Use `--locked`; refresh deliberately, then rerun applicable gates and size comparisons.
- No host-specific ISA flags (`target-cpu=native` etc.). Use the native build jobs in `.github/workflows/s0.yml`; the Linux release build host uses Ubuntu 22.04/glibc 2.35, and macOS uses an explicit deployment target of 13.0. Build each macOS architecture separately. Windows uses the native MSVC target.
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

The [strict warnings matrix](evidence/Warnings.md) also covers the full Gallery, all features, font-off native text, and standalone platform probes. Run the applicable cells when changing feature-gated code; `--all-features` alone does not select every backend.

The minimal example opens a 640×400 logical-pixel window and runs until it is closed. There is no in-app test mode. The external package runner observes the default binary for up to 20 s and terminates its own child process. It checks native window visibility on macOS/Win32/X11 and actual top-level buffer submission in the Wayland trace. Visibility is not a pixel-correctness assertion.

## Compare package size and smoke an unpacked staging archive

Requires Python 3 (standard library only); macOS uses `otool`, Linux `ldd` and `readelf`, Windows Visual Studio Build Tools with `vswhere` and `dumpbin`. Use `python` in place of `python3` if that is the local executable.

```sh
python3 tools/s0_release.py build
python3 tools/s0_release.py smoke
# On Linux (Xvfb + Xauth + xwininfo + Weston with the headless Pixman backend):
bash tools/s0_linux_smoke.sh
```

The tool builds `release` (`3`), `release-s` and `release-z` with the same strip, fat LTO, one codegen unit and abort-on-panic settings. Reports and archives go under `target/s0/`: `sizes.json`, `features.txt`, `imports-*.txt`, `release*.zip`. The unpacked smoke defaults to the smallest executable and supports an explicit archive path. This only selects the smallest **seed**; rerun size tests after dependency changes and apply the Q03 performance gate before choosing the v1 release profile.

## Validate API usage GBNF

[`docs/api/pixelui.gbnf`](api/pixelui.gbnf) is the only consumer contract. It generates a complete Rust application and includes its Cargo and feature setup. The other GBNF files are internal regression fixtures, not prerequisites. Build the pinned reference validator with CMake and a C++ compiler, then use **Python 3.11 or newer** to check accepted and rejected outputs, compile standalone public consumers, and run the headless probes:

```sh
bash tools/build_gbnf_validator.sh
python3 tools/check_api_grammar.py target/gbnf-tools/build/bin/test-gbnf-validator
```

Pass `--canonical-only` to skip internal fixtures or `--consumer path/to/main.rs` to validate and compile a fresh output. After changing a panel or covered public call, run `python3 tools/pixelui_grammar.py --write`; the checker rejects a stale canonical file. See [A06 verification](evidence/A06.md). The validator, grammar, and fixtures are not required at runtime.

## Internal probes and legacy fixtures

Stage-specific consumers (such as `s1_ime`, `s2_scene`, the standalone panel launchers, and the private AppKit comparison) live in the unpublished [`tools/example-probes`](../tools/example-probes/README.md) package. Its README gives their `--bin` commands and explains how to reproduce older evidence. The default `cargo run` still opens the native seed; with `--features widgets` it still opens the Cinder Desk workbench.

### Optional Simplified Chinese pixel font

```sh
cargo run --locked --release --features text-widgets,desktop-services,accessibility,pixel-font-zh-hans --example gallery
```

Without `pixel-font-zh-hans`, the built-in 5×7 glyphs cover Latin UI lettering and common punctuation such as `&`, `…`, and `·`. A label containing an unsupported character is shaped as a whole with system fonts.

`pixel-font-zh-hans` implies `widgets`; neither `widgets` nor the default build implies it. With the feature on, pixel-themed labels containing Latin or Han characters, including ASCII-only English and numbers, prefer the same Fusion Pixel 12px proportional `zh-Hans` face. Missing glyphs can use system faces. This setting is intended for Simplified Chinese UI; a Han character alone does not identify its language. It does not change editable text, native IME, or OS chrome.

The dependency-free [resource crate](../crates/pixelui-font-zh-hans/README.md) holds the only bundled face and its OFL notices. The core source archive and feature-off binaries omit the font. Include the resource crate's `OFL.txt` and `LICENSES/` in font-enabled binary distributions. For a future registry release, make the resource crate available before packaging `pixelui`; neither has been uploaded. See [size and rendered comparison](evidence/S3.md#optional-simplified-chinese-pixel-font).

The two opt-in native text backends also use versioned first-party crates, `pixelui-core-text` and `pixelui-pango-text`. A future source release needs all three first-party dependencies available to the normalized manifest before the root crate can be verified. Check that graph with a disposable local registry at S6; a path build or package file listing does not verify it. No remote registry upload is part of the local validation.

## Run the complete Gallery

```sh
cargo run --locked --release --features text-widgets,desktop-services,accessibility --example gallery
```

Six tabs group the 12 component sections. Each page fills its available width and height; tables, trees, the drawing canvas, and the multiline editor get additional room instead of making every control taller. At narrow sizes the tab strip wraps, and panels below their usable width or height can be scrolled. Page state survives a tab switch.

The **Layout** tab compares `Row`, `Column`, `Strip`, `Grid`, `Flow`, `Layer`, and `Split` using visible `Leaf` boxes. Shrink the window to see `Flow` wrap while `Grid` keeps its column count, compare the `Strip` widths, toggle the front layer, or drag the split divider. Click a tab or focus it with Tab and press Enter.

The shared implementations live in [`examples/panels/`](../examples/panels/). `python3 tools/gallery_source.py` emits the tabbed Gallery as one Rust file; `catalog-app` / `all-panels` in the [canonical GBNF](api/pixelui.gbnf) also generates the tabbed layout. Append `,pixel-font-zh-hans` for the optional face. Native IME and desktop-service limits are unchanged. [Earlier Gallery evidence](evidence/Gallery.md) used the multi-window launcher, now the private `gallery_windows` probe.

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
python3 tools/s6_sizes.py
```

`oracle` is an offscreen correctness diagnostic. A native `measure` or `idle` run first verifies all 120 states inside the real window. Keep it focused, fully visible, and on a suitable display; the runner does not shrink the client area or continue timing if the diagnostic window loses focus. Use `4k` for an exact 3840×2160 native client when that display mode is available. `pan_v1.py` currently samples macOS/Linux processes; the Rust probe emits raw native timing on all backends. Repeat timed runs three times for each qualifying session and size; this does not establish the hardware/session requirement by itself.

See [the fixture pin, measurements, and unpassed gates](evidence/Performance.md). `s6_sizes.py` builds the complete Gallery by default and writes local comparison ZIPs and separate feature/import reports under `target/q01/gallery/`. Add `--example s4_text_widgets` to repeat the older editor-preview comparison, or `--offline` to require a populated Cargo cache. Neither set is a distributed v1 package; check the import report for required runtimes outside the archive.

## External AppKit desktop checks

```sh
cargo build --locked --manifest-path tools/example-probes/Cargo.toml --target-dir target \
  --profile release-z --features text-widgets,desktop-services,accessibility \
  --bin s4_text_widgets --bin s5_desktop --bin s3_widgets
mkdir -p target/appkit-t4
swiftc -O -framework AppKit -framework CoreGraphics -framework ApplicationServices - \
  -o target/appkit-t4/appkit_t4 < tools/appkit_t4.swift.txt
target/appkit-t4/appkit_t4 "$PWD/target/release-z/s5_desktop" \
  "$PWD/target/release-z/s4_text_widgets"
```

Requires permitted external AX and event posting in the current native session; it does not request permissions. Use a test clipboard the tool can snapshot and avoid other clipboard activity during the test. The probe covers exact Unicode round-trip and native Cancel. Positive Open/Save and file dragging require separate cases; see [S5 evidence](evidence/S5.md#appkit-external-t4-follow-up).

### Opt-in AppKit startup comparison

Build `gallery_appkit_experiment` from the [private probe manifest](../tools/example-probes/README.md) to compare the opt-in AppKit runner. It uses the same initial-window-set rules as `run_desktop_windows`: one app callback for all initial windows, independent callbacks for windows opened later, and validation before any native window is shown.

The separate [AppKit runner harness](../tools/macos_appkit_runner/README.md) checks two mapped top-levels from outside the process. This does not certify input, accessibility, IME, file services, or interactive performance.

For the same-source comparison, run `bash tools/macos_appkit_runner/build.sh target/appkit-runner-arm64`. It builds the unchanged Gallery as an independent consumer through the same public runner signature, with winit/Core Text and with AppKit. Separate fixtures check preflight, native close, and stale in-process AX on a retained view. See [the probe documentation](../tools/macos_appkit_runner/README.md). The probe does not change or certify the shipped runner.
