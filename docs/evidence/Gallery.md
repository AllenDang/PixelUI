# Gallery integration evidence

## Current single-window Gallery

The public Gallery groups all 12 component sections in six retained tabs, with a seventh **Layout** tab. The Layout page compares every container in the window's actual layout tree: shrinking the window reflows `Flow`, retains the `Grid` column count, and changes the flexible child of `Strip`. A toggle shows the shared `Layer` rectangle, and the split divider moves two live panes. `tests/gallery_tabs.rs` checks those geometry and state changes, plus single-window construction, keyboard selection, editor retention, and overlays. These are retained-frame tests, not external AX, native IME or desktop-services qualification.

Component panes now fill the page and reflow to the actual body width. List, table, canvas, calendar, and large editor regions also consume extra height while short controls stay compact. The Gallery tests compare a 1120×680 layout with a 426×350 layout, check wrapped tabs and narrow-panel overflow, and preserve the focused editor's contents through resize. The scroll-area tests also check coupled bars, clamped offsets, and fractional-scale rounding. Current previews are under `target/responsive-check/`.

The Layout lab passed retained tests on macOS arm64, strict Clippy, an MSVC cross-typecheck, and the 58-source locked grammar check. `target/layout-check/layout-{wide,narrow}.png` captures the same lab at 834 and 600 logical pixels wide; `F6` moves to a second row while the grid stays at three columns.

Before adding the Layout tab, the ordinary Linux example showed six distinct body rasters on the same 834×478 X11 window in Xvfb; nested Sway reported one native `xdg_shell` window and acknowledged/submitted its buffers. Those logs are under `target/gallery-tabs/`.

## Historical multi-window Gallery

The checks below tested the original launcher. Reproduce window-title and multi-window workflows with the private `gallery_windows` probe from [`tools/example-probes`](../../tools/example-probes/README.md), which shares the component factories with the tabbed Gallery.

The ordinary `gallery` example starts one native hub. Its 12 buttons open the same page factories and callbacks as the standalone demos through the public `DesktopAccess::open_window`. Each new window owns its own model and handler, uses the normal renderer, and is created after the initiating callback returns. The hub does not allocate all page scenes up front. No diagnostic flag or in-app smoke hook is involved.

| Panels | Catalog coverage |
|---|---|
| Controls & status; Calendar & time; Color & opacity | C01-01–08: formatted text/icon, separator, buttons, choices, sliders/stepper, progress/loading/status, dropdown, bounded calendar/time and color draft |
| Text & composition; Search & password | C01-02 and C01-09–11: link, single/multiline CJK editing, secure masking, search query and suggestions |
| Tabs & forms; Tables; Outline & inspector; Scroll & lazy tiles | C01-12–19: forms/groups/disclosure, adaptive layouts, dual-axis clipping, keyed lists/tables/trees, tabs/stack/split and a virtual grid |
| Commands & overlays | C01-20–23: shared command IDs, context/nested menu and More, tooltip, anchored popover, confirmation and sheet |
| Pixel canvas & image; Clipboard & files | C01-24–25: pan/zoom/pick, native Unicode clipboard, native Open/Save and `PathBuf` drops with a visible result |

The first complete release build used `cargo build --locked --release --features text-widgets,desktop-services,accessibility --example gallery` on macOS arm64. `release` uses LTO and `strip = "symbols"` in the manifest. These are raw, uncompressed Mach-O file lengths, not bundle or archive sizes:

| Variant | Bytes | SHA-256 |
|---|---:|---|
| Built-in English pixel lettering, system fallback | **2,829,808** | `c9c69bbc7e0042408dd6ff465f02e7951b08c1f23f3ecd529418ed8ff4d43c71` |
| Opt-in `pixel-font-zh-hans` | 10,210,688 | `9fc4e39289c9e0728e8d28dbcf8419659d2ef443528c9af2ad80946a1d7f1a1f` |

These historical measurements are inventory only. There is no separate Gallery size gate; Q01 still applies to shipped release artifacts. These binaries are not a T4, IME, or release certification.

- Deterministic verification: 126 macOS and 127 Linux library tests, the 8 macOS AppKit prototype tests, and the Gallery factory construction test. Strict all-feature/all-target Clippy, no-default-feature check, and an all-feature Windows MSVC typecheck passed. The staged `gallery.gbnf` accepted an ordinary single-source consumer, which Cargo checked in a separate crate using only public APIs.
- `tools/gallery_x11_smoke.py` launched the ordinary Gallery twice per panel family (default and opt-in variants). In a disposable Xvfb display on the Linux x86-64 container, real Tab/Return events opened all 12 named native X11 child windows beside the hub for both variants. This is input/window smoke, not native hardware, external AT, native Wayland, or every component interaction.
- macOS WindowServer reported the ordinary stripped hub. The external `appkit_gallery.swift.txt` keyboard probe could not activate the process in this session, even when launched in a local `.app` bundle; its fallback pointer run did not establish a new window. Do not count AppKit panel activation, external assistive technology, full picker locale behavior, or IME attribution as passing from these runs. Actual composition and native desktop-service gaps stay tracked separately in [S4](S4.md) and [S5](S5.md).

## Recheck after retiring the Gallery-only size gate

The complete release Gallery still uses winit, softbuffer, the default portable shaping stack, and `text-widgets,desktop-services,accessibility`. Only diagnostic plumbing and code-size-only choices were removed: patched Linux dependency builds, alternate compact Wayland input/transfer/request encoders, forced inlining barriers, and type-erased row sorting. Shared panel factories, retained storage and raster improvements, native correctness fixes, and functional probe builds remain. The private shell now uses generated Wayland requests and the normal SCTK transfer adapter; its per-buffer release callback and shared registry remain in place.

- Locked `--release` builds: macOS arm64 SHA-256 `9c2fb3b22baccf7699813e60507b60e35228fea31deee00b94fbeb8a73650d9b` (native hub mapped), Linux x86-64 SHA-256 `341acc09381f5e96405749f7dd6b2f17ed5bf1de9b917f7afab11be0b01f1fb7` (all 12 panels mapped on Xvfb and committed on native nested Weston). X11 Expose restored identical pixel bytes; Weston verified pointer selection after table scroll, calendar and list AT-SPI actions, and stopping the hidden spinner.
- Locked all-feature/all-target workspace tests: 169 macOS and 175 Linux library cases, plus the example and backend crate fixtures. macOS strict Clippy, Windows MSVC all-feature check, 30 Python tests, and 13 independent Gallery/standalone grammar consumers passed.
- Unpatched private Linux build: 24 tests passed, one ignored; a regression catches invalid NUL window metadata before the generated request encoder. The final Wayland sweep verified the external AX tree, two-way Unicode clipboard, Unicode GTK drop, and 13 protocol traces with matching configure/ack, ping/pong, and buffer ownership. The [S4 restart retest](S4.md#late-wayland-composition-after-re-enabling-search) keeps the Sway 1.7 failure visible.

Logs are under `target/cleanup/`. Nested displays and cross-typechecking do not certify physical desktops, real-engine reconversion, or performance. No packaging or release was performed.
