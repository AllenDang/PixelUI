# Historical Gallery size and backend comparisons

This is a record of past experiments, configurations and results, not the current build or acceptance guide. The former Q01G 1 MB gate was withdrawn. Historical pass/fail language refers to that old criterion only. The hard-gate script and staged Linux loader, dependency and compact Wayland variants were removed. Use [BUILD](../BUILD.md) and the private probe READMEs for current commands; Q01/Q02/Q03 and the native feature gates still apply.

## Whole-product baseline (macOS arm64)

All measurements use the same complete 12-panel Gallery, with `text-widgets,desktop-services,accessibility`, built-in English lettering, and **no** optional zh-Hans asset. No packer or external runtime artifact was used.

| Profile | Raw stripped bytes | `__TEXT,__text` | `__TEXT,__const` |
|---|---:|---:|---:|
| `release` (required) | 2,829,808 | 2,290,624 | 245,152 |
| `release-s` (comparison) | 2,285,568 | 1,743,732 | 236,668 |
| `release-z` (comparison) | 1,945,216 | 1,374,884 | 239,268 |

None satisfies Q01G. The alternate profiles are measurements, not new release criteria. Link maps are reproducible with `cargo rustc --locked --release --features text-widgets,desktop-services,accessibility --example gallery -- -C link-arg=-Wl,-map,<absolute-file>` and `size -m`. A conservative first-component symbol scan (surviving address/size pairs, excludes unnamed/inlined/pooled contributions) identifies 1,193,867 named bytes of text/font code/data in `release` and 643,430 in `release-z`. The largest named text families in `release` are `harfrust` (409,498), `skrifa` (259,724), `read_fonts` (173,425), `zeno` (147,924), and `cosmic_text` (101,568). This is attribution, **not** a claim that subtracting those numbers gives a usable binary. The graph has duplicate `skrifa`, `read-fonts`, and font-types generations; eliminating duplication alone is unlikely to close the 1,829,809-byte gap in `release`.

## Verified dependency deduplication

`cargo update --offline -p skrifa@0.44.0 --precise 0.40.0` unified the existing compatible ranges without downgrading `cosmic-text` or `swash`. The lockfile now resolves `skrifa` 0.40.0, `read-fonts` 0.37.0 and `font-types` 0.11.3 once each. The same complete default release measures **2,763,600 bytes**, down **66,208 bytes**. The opt-in face build is 10,127,952 bytes. The new `tools/gallery_size.py --include-zh-hans` builds the normal release, verifies asset presence/absence, emits file lengths and SHA-256, and exits **1** at this size as required. No release compiler options or feature coverage changed.

The deduplicated lockfile passed macOS (126 library, 8 prototype and 1 Gallery constructor tests), Linux-container (127 library tests), strict Clippy and Windows MSVC all-feature typechecking. These are not native cross-platform rendering certification. More than 1.76 MB still has to come out of the default artifact; the size gate remains open.

A separate local `cargo --config … build --release` experiment set `opt-level = "z"` only for `cosmic-text`, `fontdb`, `harfrust`, `read-fonts`, `skrifa`, `swash`, `unicode-bidi`, `unicode-linebreak`, `unicode-script`, `yazi`, and `zeno`. This left the rest of `release` unchanged and measured **2,272,352 bytes**. It neither meets Q01G nor proves the applicable performance budgets. The override is not in the manifest or default build.

## macOS CPU text candidate: first probe

`tools/core_text_probe.rs` is a standalone native experiment, not part of the Gallery. Reproduce:

```sh
MACOSX_DEPLOYMENT_TARGET=13.0 rustc --edition 2024 -O -C panic=abort -C strip=symbols \
  -D warnings tools/core_text_probe.rs -o target/core-text-probe
target/core-text-probe
```

On macOS arm64 the probe measured 377,568 bytes as an independent executable linked only against OS CoreFoundation, CoreText, CoreGraphics and libSystem. For `Edit 前橋後 서울 العربية 😀`, it produced 8 attributed runs, 22 non-missing glyphs, 4 wrapped lines and 2,400 nontransparent premultiplied pixels, including colored emoji. Two clipped Quartz bitmap renders were byte-identical to their regions of a full render. A native UTF-16 caret/hit check landed on a scalar boundary beside the surrogate-pair emoji. Selecting `bc א` in `abc אבג def` gave two disjoint visual spans, and an end-ellipsis line stayed within its specified width. These are bounded native CPU raster/shaping probes, not general Bidi-selection parity, an editor/IME pass, or recoverable Gallery bytes.

## Full Core Text candidate (not the normal Gallery)

A compile-time `macos-native-text-experiment` selects Core Text on macOS when the separate opt-in face is disabled. The entire Gallery still uses its normal components, models, input, IME, accessibility, desktop services and CPU compositor; only the private text implementation changes. The `pixelui-core-text` workspace crate is statically linked Rust source, not a shipped dynamic library. Its only dynamic imports added here are OS frameworks. The feature-off build and opt-in face still use cosmic-text; neither an alternate back end nor an alternate optimization profile has been promoted.

| Candidate profile | Raw stripped arm64 bytes | Qualified Q01G pass? |
|---|---:|---|
| `release` | 1,244,704 | No (over limit and experimental) |
| `release-s` | 997,104 | No (alternate profile and experimental) |
| `release-z` | 867,536 | No (alternate profile and experimental) |

Reproduce an alternate build without changing the default:

```sh
cargo build --locked --profile release-s --example gallery \
  --features text-widgets,desktop-services,accessibility,macos-native-text-experiment
stat -f '%z' target/release-s/examples/gallery
```

The candidate uses borrowed UTF-8 document projection with private UTF-16 indices, system fallback and Core Text wrapping/truncation. It returns caret, hit and per-run selection geometry through the same private backend boundary. Alpha compositing still happens in the PixelUI CPU renderer; a reuse test verifies that the bounded 256×32 scratch tile cannot retain pixels from the preceding draw. The retained editor still performs masking before shaping, bounds grapheme edits, owns undo, and computes the clipped physical IME candidate anchor.

Deterministic gates exercised both implementations: set focus across two fields, clear preedit without editing, move/resize a narrow field while preedit is horizontally scrolled, check the anchor at 1×/1.25×/2×, commit then undo once. These synthetic BasicIme events do not establish native attribution. Native-specific checks cover surrogate-index boundaries, narrow combining/ZWJ wrapping, mixed-direction highlight gaps and exact scratch-tile clearing; the common editor tests compare full/dirty repaint and password projections. The candidate typechecks for `x86_64-apple-darwin`; this is not native Intel certification. Strict Clippy ran separately on the candidate because `--all-features` also enables the optional face and thus selects the existing backend for the main crate.

WindowServer reported a release-z candidate hub, but the external probe could not bring it to the foreground to select the Text & composition panel. This is not a native IME or AT pass. The foreground `pan_v1 verify 1080p` likewise refused to qualify an unfocused client. A same-settings `release-s` passive 1080p pair verified all 120 states and then measured cosmic-text at 51.10/s, P95 55.96 ms, 111.19 MiB lifetime RSS, and Core Text at 51.03/s, P95 57.91 ms, 116.62 MiB lifetime RSS (2×, monitor reported 120 Hz). Neither pass is certifying; the passive measurements include presentation throttling. An earlier candidate passive-idle run measured 108.44 MiB sampled RSS, 0 presents, and 0.0346% one core, also not a Q02/Q03 pass. Raw size, local rendering tests and passive process measurements cannot justify changing the default profile or backend yet.

The native link maps for `release` and `release-z` have no surviving named cosmic-text, swash, harfrust, skrifa or read-fonts symbols. Core Text replaces that stack in the candidate, rather than adding it to the Gallery. A local mixed-optimization experiment (`pixelui` and its static text support at 3, other dependencies at `s` with winit/AccessKit/objc2 at `z`) grew the candidate to 1,389,776 bytes; this override was discarded.

Remaining: native CJK composition/cancellation, focus and candidate movement with the new glyph geometry; qualified repeat performance/profile comparisons; then default `--release` measurement and separate supported backend results for Windows, native X11 and native Wayland.

To reproduce the next manual comparison, build and run the ordinary editor (not a smoke mode) from a foreground session:

```sh
cargo run --locked --profile release-s --example s4_text_widgets \
  --features text-widgets,desktop-services,accessibility,macos-native-text-experiment
```

With Simplified Pinyin, compose in the single-line field, switch to the multiline field while composing, and confirm the old mark does not update the new field. In the multiline field cancel one composition with Escape, then commit `你好` and undo once with Cmd–Z. Check candidate bounds after resizing and when moving between normal/HiDPI displays if available. A manual result is a spot-check, not the full T1/T3 attribution matrix. The operator chose to defer this foreground check; it has not been counted as a pass.

The no-default-feature arm64 `release-z` seed remains **408,928 bytes** and does not resolve either the portable shaping stack or the experimental static crate. The standalone Gallery grammar consumer still compiles. Source-package listings verified that the support crate includes its Rust sources and that the core package excludes the font asset and `.DS_Store`; private source crates remain unpublished and the existing manifest/license metadata gate is still open.

## macOS AppKit shell comparison (ordinary `release` profile)

`examples/gallery_appkit/` attaches the ordinary hub and all 12 panel factories to independent AppKit windows without routing through `run_desktop_windows`. Its experimental flag keeps the same retained layout, input and widget state, the Core Text backend and the AccessKit platform adapter. No default was changed. These measurements use the same locked source revision, default optimization settings, arm64 floor and no optional face:

| Gallery route | Raw stripped bytes | Status |
|---|---:|---|
| Ordinary Gallery, incumbent shell and portable text | 2,697,536 | Q01G fails |
| Ordinary Gallery, incumbent shell and experimental Core Text | 1,178,608 | Comparison only |
| AppKit shell, Core Text, explicit NSView AX methods and native services | 991,888 | Experimental example below the cap; not Q01G |

The bounded dropdowns now keep scene insertion order as they are built; the table and reordered list share one concrete index sort while supplying their own ordering. This removes two live sort instantiations. AppKit `__text` shrank by 7,192 bytes, allowing the `__TEXT` segment to drop a 16 KiB page. Its ordinary-release artifact fell from **1,008,416** to **991,888** bytes (`091d61aea177af09fcc67f8e8b569c782c9ec1af72abe9024b1c678094a4cd19`). The ordinary Gallery fell by **16,512 bytes** but still fails (`target/gallery-size/shared-sort-q01g.json`); the exempt zh-Hans build is **10,078,400 bytes**. The live AppKit map still contains the AccessKit consumer and adapter and no named winit, softbuffer, cosmic-text, rfd or arboard symbols. No profile or default backend changed.

```sh
mkdir -p target/gallery-size
map="$PWD/target/gallery-size/gallery-appkit-shared-sort-release.map"
cargo rustc --locked --release --features macos-native-shell-experiment \
  --example gallery_appkit_experiment -- -C "link-arg=-Wl,-map,$map"
stat -f '%z' target/release/examples/gallery_appkit_experiment
python3 tools/gallery_link_map.py "$map" --forbid winit --forbid softbuffer \
  --forbid cosmic_text --forbid rfd --forbid arboard
```

The comparison paints directly into retained native XRGB words and hands Quartz an owned immutable image; a bitmap-context test checks colors, row order and lifetime after source writes. Region and failed-submit tests check that existing opaque words and stride padding stay intact. File requests create native Open/Save sheets attached to the originating NSWindow, and the scoped callback receives the selected `PathBuf` without writing it. Text clipboard validation is shared with the ordinary runners, but this comparison uses NSPasteboard directly. Drop parsing checks local file URLs without opening them. Its NSTextInputClient uses the production field's single UTF-16 replacement/undo transaction, with no context or mutation through the IME path for password fields. Unit tests exercise surrogate rejection, one undo, focus cancellation, Unicode URL decoding and sheet completion routing; they are not a real Finder drag, picker interaction or IME acceptance.

On the local macOS 26.6.2 session WindowServer saw one hub, but the foreground driver could not activate it. The new external AX driver (`tools/appkit_gallery_ax.swift.txt`) found no named AX hub in either the comparison or the pure AppKit NSWindow/NSButton control (`tools/appkit_gallery_native_control.swift.txt`). Hence no claim that 12 panels opened via external macOS input or AX. The earlier foreground Pinyin recheck is still deferred. Native chooser, AX and IME parity, resize/candidate anchoring and performance qualification remain open. Candidate tests passed **129 library + 3 example tests** and targeted strict Clippy; Intel macOS and Windows all-feature checks were typechecks only. Both native Linux transfer runners and X11 portal/clipboard passed regression after the clipboard handoff change.

Before the shared-sort change, the host suite passed 136 library, 3 AppKit shell and 5 Core Text tests, strict workspace Clippy, and Intel macOS and Windows typechecks. The 120-state offscreen oracle still returned `4a5a47d3d850b47c` at 1080p and 4K. The external AX rerun on the boxed AppKit candidate again returned `Gallery hub not found in native AX windows`; these tests do not certify native AX, IME or timing.

The shared-sort host suite passed 137 library, 3 AppKit example and 5 Core Text tests, and strict Clippy. A table test compares both directions to a stable reference over 8,192 rows with UTF-8 labels and ties; the dropdown test uses control IDs out of scene order. The AppKit candidate still needs native qualification before any backend selection: `launchctl managername` reported `Background`; using `launchctl asuser` to run both app and driver in the `Aqua` domain still failed AX discovery for both the candidate and the pure AppKit positive control. `ioreg -n Root -d1` reported `CGSSessionScreenIsLocked=Yes`. This run cannot distinguish product AX defects from a locked-session restriction, and does not replace a control rerun on the unlocked desktop.

### AppKit retained editing parity preparation

The shell no longer sends native editor commands only through the non-text widget router. Cocoa arrows/delete/Return and Command select/undo/redo/cut/copy/paste now use the retained field; Tab and suggestion navigation still use widget routing. The actual first responder of the key window, sheet state and close state gate keyboard mutations and focus updates. A focus transition clears a queued clipboard request before it can run on a restored field. Escape first cancels a native transaction, even with no visible mark. The native line-end selectors share the existing clipped visual-line geometry.

The complete experimental AppKit release at `target/gallery-size/gallery-appkit-editor-keys-final` is **991,888 bytes**, SHA-256 `f3af01c563f7721911e0dc37c9735898000e0ca2046e4f1ed7b97ee790b21f0f`, only 16 bytes above the preceding AppKit comparison. It declares macOS 13.0, imports only system libraries, and its link map reports no named incumbent window/text/service stack. WindowServer observed one hub on the exact release. The targeted build passed 149 library and four shell tests, strict Clippy, and an Intel macOS typecheck. The `--editor-keys` external probe compiles but was not run in a qualified foreground session. Locked default builds remain **2,697,520** (macOS arm64) and **7,208,512** (Linux x86-64); both gates return 1. No backend, default feature or profile changed.

## Linux x86-64 candidate and residual size (diagnostic)

The macOS foreground check is still deferred. To avoid treating macOS text results as a prediction for Linux, an independent GNU Linux experiment uses `linux-native-text-experiment` and the same native-text integration for the retained UI. Pango supplies UTF-8 hit/selection/wrap geometry with system fallback. Cairo writes a reusable 256×32 CPU tile; the existing compositor reads only the visible bytes in native channel order, without an extra converted buffer. Both X11 and native Wayland remain in the **same** ELF; AX, clipboard, native file selection, drag-and-drop and the selectable Gallery content stay enabled. The default backend, features and profiles did not change.

| Complete Linux Gallery, `release-z` comparison | Stripped file bytes |
|---|---:|
| Portable text, no opt-in asset | 5,232,576 |
| Pango/Cairo (opt-in experiment) | 3,771,440 |

This saves **1,461,136 bytes** against the same complete Gallery configuration and profile; it is not Q01G-compliant. The comparison uses Debian 12 x86-64 userspace in an arm64-hosted container. The Pango binary's highest imported glibc version is `2.34`. Its exact runtime sonames additionally include `libpango-1.0.so.0`, `libpangocairo-1.0.so.0`, `libgobject-2.0.so.0`, `libglib-2.0.so.0` and `libcairo.so.2`. These are **requirements of the experiment**, not files bundled with the app or new prerequisites of the standard build. Do not assume they are installed on every desktop. Pango 1.50 line getters are required; the older distribution test below used 1.50.6. Font availability remains a system property; the floor fixture installed distro `fonts-noto-cjk`.

```sh
cargo build --locked --profile release-z --example gallery \
  --features text-widgets,desktop-services,accessibility,linux-native-text-experiment
wc -c target/release-z/examples/gallery
python3 tools/gallery_x11_smoke.py target/release-z/examples/gallery
python3 tools/gallery_wayland_smoke.py target/release-z/examples/gallery --log-dir target/wayland-gallery
dbus-run-session -- python3 tools/gallery_atspi_smoke.py target/release-z/examples/gallery
```

The exact candidate ELF (`0b082b4be424d29180eb41aadf9c0a1dc616f9e76334b2be738614d0bd082be3`) opened all **12** independent panel windows on a clean Ubuntu 22.04/glibc 2.35 container under Xvfb. In separately nested Weston 9.0/Pixman the clients ran with `DISPLAY` removed: all 12 panel top-levels attached and committed real Wayland buffers. An out-of-process AT-SPI client in an isolated D-Bus session invoked the actual Gallery button and observed the extra window on X11. These are floor-runtime and external action smokes, not a native host performance, Wayland IME engine, GNOME/Plasma, file picker or screen-reader walkthrough. Tests: 120 candidate library tests, 3 Pango boundary tests (wrapping/surrogates or UTF-8 edges, disjoint Bidi selection and tile reuse), and strict candidate Clippy; standard Linux all-feature tests also passed with the default shaping backend.

The native candidate still has about 2.74 MB of `.text`, 0.42 MB of `.eh_frame`, and 0.17 MB of relocation entries. `tools/gallery_link_map.py` verifies that no **named** cosmic-text/swash/harfrust/skrifa/read-fonts text symbols survive; inlining and pooled data are not attributed. Major remaining named buckets are `zbus` (269,213 bytes), winit (244,690), PixelUI (192,464), `wayland_client` (133,429), `accesskit_unix` (94,117) and `x11_dl` (67,883). On this graph the `zbus` reverse tree goes through the Unix accessibility bridge, not the native file picker. Identical-code folding with lld `--icf=safe` did not shrink this binary. A text-only or profile-only pass on Linux is not supported by these measurements; future work must reduce the platform and accessibility implementations **while preserving** both backends and the real AT-SPI interface. The project still has no qualifying Windows or Linux Q01G build.

A freshly linked Linux `release-z` S0 seed with no default features is itself **1,523,992 bytes** and imports neither Pango nor Cairo. It is the ordinary seed, not a lower-bound proof for every design, but it shows why replacing only text is insufficient with the current native event/window graph. Both the portable and Pango `pan_v1` binaries passed the 120-state offscreen scalar oracle at 1080p and 4K with fingerprint `4a5a47d3d850b47c`. `tools/pan_v1.py` rejected the Linux `passive-measure` invocation (that path is deliberately AppKit-only). No Linux timing result was inferred or synthesized.

### Native window-layer investigation

The operator explicitly authorized experimental alternatives to the Linux winit window layer and the Unix AT-SPI transport. The production selections remain unchanged. The first independent [native shell](../../tools/linux_native_shell/README.md) contains both a direct Xlib path and an `xdg_toplevel`/SHM path through the existing Wayland client crates. It produced actual externally captured CPU checkerboards on Xvfb and nested Weston (Wayland client's `DISPLAY` unset; SHM attach/commit also observed). The stripped probe is **504,632 bytes** under its own `z`-optimized profile; SHA-256 `5208b839973d713bbdaf8e5775f476e7be42295dff79f2ea2d9d100c80571c16`. The separate workspace passed strict Clippy. This window/first-frame baseline is **not** the S0 production seed, a feature-reduced Gallery claimed as qualifying, or an estimate of guaranteed recoverable bytes.

The follow-up probe reuses PixelUI's `Scene`, `InputState`, CPU raster and `DamageJournal`. Xvfb verified outside-release capture, pointer activation, and resize to 304×176. Nested Weston verified native 2× SHM, coordinate-correct pointer activation, partial physical-pixel damage, and no further idle commits. A unit test verified failure/retry of damage submission. An optional X11 GIO/GDBus fixture registered through the real AT-SPI bus; a separate PyGObject AT-SPI client traversed the app/window/toggle tree, checked the role, invoked two actions, and observed checked-state changes and visible pixels for both bus actions and a native pointer click. It also verified accessible focus loss when another X11 process acquired keyboard focus, and restoration on return. This covers one static tree and one action, not editable text, virtual nodes, renderer performance or Wayland AT-SPI parity.

Both window paths also route native Tab and Shift+Tab through XKB into the retained focus path, and Return/Space into the same toggle, verified by an external keyboard/pixel check. This is navigation, not text input or an IME path.

The Wayland presenter now reuses up to two allocated SHM buffers, writes each slot only after `wl_buffer.release`, and uses a single whole-image upload in the ordinary case. The 2× smoke checks allocation count and release-before-reattach against the actual protocol stream and still checks pixel changes, clipped physical damage, and no idle commits.

The pair fixture opens two independently retained top-levels on the same connection. Three consecutive external runs passed X11 focus change while a key was held, isolated resize, `WM_DELETE_WINDOW`, survivor repaint and exit after native destruction of the last window. This test exposed an X11 race between an asynchronous `PutImage` and `DestroyNotify`; the standalone probe now accepts only `BadDrawable` for `PutImage` as a dropped frame on the destroyed target and delegates other X errors. Nested Weston on two outputs with `DISPLAY` unset proved two distinct native SHM surfaces, isolated pointer/keyboard activation, and survivor repaint after the peer closes. The Wayland close was keyboard-triggered through the fixture (Escape), not proof of the compositor-generated `xdg_toplevel.close` event.

Locked stripped `z` probe sizes (Linux x86-64 container): **585,752 bytes** base (`147fd950bf820932cc3bb30d07c2a7c178cfb8c7a93fa7f2dfe0da174fbc3374`), **597,024 bytes** with GDBus (`f0296b079c9d72d910adad6a80e649cbf43979a3c143fbcf440ac02c1adb1c88`), **628,992 bytes** with XIM (`7e2b9ca31fdb5951a4ad3dfad0c28311636d1681771ba3841a83c64b4223657f`), and **653,656 bytes** with Wayland text-input-v3 (`3111c3f812323d2cbab25c800894c6f8e6073d0826cce48f891ef1f2bf060b27`). These separate feature configurations are not a combined Gallery. Both default and all-feature probe graphs passed strict Clippy; GDBus smoke ran with fatal GLib warnings.

The optional XIM route creates one XIC per X11 top-level, lets Xlib filter native events, and applies each UTF-8 commit to PixelUI's existing `TextEditor`. Xvfb sent real keys through local Compose (`é`) and Fcitx5 5.0.21/Pinyin addon 5.0.16. The external smoke checked the exact document sequence for both windows: no spill after switching mid-composition, `你好` and one Ctrl–Z, and Escape cancel before a fresh `好`. This is the X11 server-owned-preedit fixture, not evidence for app-rendered marks, candidate anchoring, native Wayland, or a full real desktop T1/T3 pass.

The native Wayland fixture uses one text-input-v3 object for the seat. In the initial multi-object experiment Sway 1.7 continued delivering edits to the previous window's still-enabled object. The working implementation scopes the one seat object to the entered surface and commits disable/enable across focus changes. Two consecutive external runs on Sway/Pixman with Fcitx5 5.0.21 verified real preedit, unfinished composition discarded on focus switch, `你好` and one Ctrl–Z, Escape cancellation, and real compositor `xdg_toplevel.close` on both windows. XWayland was disabled and both app and IME had `DISPLAY` unset. Unit tests validate `done` serial ranges, bounded UTF-8 surrounding deletion + commit in one undo, and rejection of stale or mid-codepoint deletes. No real-engine deletion, GNOME/Plasma, editable-paint/candidate anchoring, or full T1/T2/T3 claim is made.

### Production retained text widgets on the experimental shell

`linux-native-shell-experiment` exposes only a hidden experimental frame adapter. Both it and the winit runner use the same layout, input dispatch, widget text updates, caret geometry and CPU paint code. The frame owns no incumbent window/surface. On-demand `DesktopAccess::open_window` now queues just validated retained data plus its callback; the production runner attaches native state afterward. The complete Pango comparison Gallery still opened all 12 panels in Xvfb after that change.

The stripped `widget-probe` ELF for both native window systems is **864,016 bytes** (`00a943ec1230e3868278a2ee8642dce56f80e60241bfa1363dd068931067440f`) in the independent `z` profile. An earlier build stored the whole production `Panel` and unintentionally retained winit/softbuffer drop paths; removing that ownership saved **89,168 bytes** (953,184 → 864,016). An ELF LLD map check found no named winit, softbuffer, cosmic-text, swash, harfrust or read-fonts contributions. The comparison binary paints real text fields but does **not** contain the full Gallery or its desktop services. Its byte count cannot pass Q01G.

On that exact ELF, external XIM Compose/Pinyin and two Sway/Fcitx5 runs verified native commits and undo against actual widget pixels, Escape, and switching between fields in one window and between windows. Native Wayland additionally verified drawn preedit, physical-to-logical candidate coordinate movement and compositor close. Two frame unit tests cover focus/caret geometry at 1×/2× and confirmed damage/retry. The widget route does not yet advertise surrounding text or sensitive input; real-engine deletion and native floor/desktop/performance certification remain open.

### Complete Gallery X11 portal control

`tools/gallery_portal_x11_smoke.py` ran against the **complete** Pango comparison Gallery (**3,772,464 bytes**, `release-z`, SHA-256 `354bac944734135bccd8a55b6325d48d608541b68ded9b7b7d854ec66bba99a1`). In three Xvfb runs an external AT-SPI client opened Clipboard & files and used the real GTK XDG portal to choose `像素 서울 東京 😀.txt` and the save path `前橋後 새 저장 😀.txt`, then canceled a new Open. The D-Bus trace verified the `x11:` parent and exact returned file URIs. The Save dialog returned a path, not an application write. This was not a sandbox document-export, Wayland/KDE portal, Finder drop, native screen reader, or full T4 pass. The container document portal could not mount FUSE; it returned ordinary host paths.

### Real Gallery factories on both native Linux shell candidates

`gallery-probe` builds two separate diagnostics from the ordinary Gallery's hub and 12 factories. Each window uses the same retained scene, widget paint and application callbacks. Unlike the earlier two-window probe, closing a window drops its callback and dynamically created windows receive distinct backend IDs. Neither diagnostic is a default or a substitute artifact for Q01G.

| Native Linux shell diagnostic (`z`, no external AX transport) | Stripped raw bytes | SHA-256 |
|---|---:|---|
| X11 | 1,118,320 | `599261be3c155c2ce84bfc513e0e5ff5058a8ca508cfc9bbbcf252f392ce7333` |
| Wayland | 1,389,888 | `262fb03391f6fd25ecc416dad900e5b2506e1bd4ae9ff7dd86296b11eaf048d8` |

On those artifacts, the external Xvfb driver mapped all 12 panels beside the hub. The X11 GTK portal returned exact Unicode Open and Save paths and an Escape cancellation with a real `x11:` parent; a separate X11 client read the exact copied CJK and the Gallery accepted external paste. Nested Weston with the client `DISPLAY` unset observed separate buffers for all 12 native Wayland top-levels. The Indicators spinner presented without input while enabled and stopped presenting when hidden. `wl-paste` read the exact Gallery CJK selection, and the Gallery accepted paste from a separate `wl-copy` owner offering CJK and emoji. A separate GTK client dropped `前橋後.txt` on the actual services panel as a `PathBuf`. The incumbent Wayland runner also passed clipboard and file-drop regression after splitting out the shared seat transfer object.

The same Wayland artifact passed the GTK portal separately in Sway 1.7/Pixman with XWayland disabled. For Open `像素 서울 東京 😀.txt`, Save `前橋後 새 저장 😀.txt` and Escape, the D-Bus trace used each exact `wayland:` handle exported for the services panel's `wl_surface`. The Save test did not create a file. This exposed Sway resending an XKB keymap with a shared file position: a second sequential read returned EOF. The candidate now reads at offset zero without changing that position; the regression test parses two duplicated descriptors with a nonzero shared offset. Nested portal success is not a GNOME or Plasma desktop certification.

The experimental frame's AX snapshot/action unit test verifies focus and mark cancellation, local printable input without native IME commits in the password field, and omission of the secret from the snapshot. It does not supply an external AT-SPI bridge.

The subsequent X11 candidate advertises XDND and handles direct copy-style `text/uri-list` transfers on live Gallery top-levels. It uses the same bounded local URI decoder as Wayland. An independent GTK3 source over Xvfb exercised actual pointer drag, XDND completion and the services callback: a remote URI was rejected, then `前橋後 서울 東京 😀.txt` arrived unchanged. The test uses the real Gallery with no in-app hooks. Proxy owners, INCR, path hover and a physical desktop session are not qualified. Both rebuilt `z` candidates mapped all 12 windows (Wayland also passed the spinner deadline check); their highest imported glibc version is `2.34`:

| Native Linux shell diagnostic (`z`, no external AX transport) | Stripped raw bytes | SHA-256 |
|---|---:|---|
| X11 with direct XDND | 1,079,304 | `e53648301043a5ae4c9a0c6e1037c9963c861ab70ac09556e680a7e73282e8ce` |
| Wayland | 1,229,840 | `ce3cc593b10f79645b415d1b270e331d6822f713f75bf0e73e9261604197038a` |

Neither is a default build. Full external AT-SPI, fractional scaling, surrounding-text and sensitive IME parity, real desktop validation and qualified performance remain open.

The shared-sort rebuilds measured **1,073,176** bytes for X11 (`f66c00264ae4509822567d7de9a34b9294a0ea5bc64d51d027dda15dc4bef83a`) and **1,223,728** for Wayland (`d9c4099f9c71c9d68f058230d3b1078af04f9c9cdd161e99f57209f0066a7f23`). Both passed the 12-window smoke again; X11 repeated the GTK Unicode drag/rejection and Wayland repeated the visible/hidden spinner check.

### Native Linux with the full upstream AT-SPI transport

`gallery-ax-probe` attaches `accesskit_unix::Adapter` directly to each configured native top-level. It exports the retained snapshot and sends actions back to the shared widget dispatcher, not to an independent demo model. A Unix socket wakes the display loop; an AX-only wake cancels a prepared Wayland read rather than blocking on a display event that did not arrive. Adapter identities are monotonic and removed with their top-level. X11 translates client bounds to the root; Wayland does not fabricate a screen origin. The earlier static GIO toggle probe is independent.

| Stripped Linux x86-64 diagnostic, independent `z` profile | Raw bytes |
|---|---:|
| X11 with upstream AT-SPI | 2,606,320 |
| Native Wayland with upstream AT-SPI | 2,759,776 |
| **One ELF**, both native backends and upstream AT-SPI | **2,894,448** |

The combined `pixelui-gallery-linux-experiment` selects native Wayland if advertised and never falls back to XWayland on a connection failure. SHA-256 `448e8506058a881a823b15b158846fa40c7e95a2343a4fd6ca5d720e71c07c07`, highest imported glibc symbol `2.34`. The exact ELF passed under Ubuntu 22.04/glibc 2.35 with Xvfb and nested Weston 9/Pixman. All 12 panels opened on each native backend in the source container. An external AT-SPI client opened the actual calendar, navigated from December 2026 to January 2027 without changing the old selection, then selected January 25 on both backends. X11 additionally verified AX focus, close/reopen and stale-action rejection. The combined ELF also passed GTK X11 Unicode Open/Save-path/Escape through AT-SPI, X11 Unicode drag and remote-URI rejection, and native Wayland external clipboard and GTK URI drop. The portal returned ordinary host paths (no FUSE export); these are not physical-desktop or screen-reader certifications.

The X11 live ELF map has no named winit, softbuffer or cosmic-text contributions. It attributes 269,824 bytes to `zbus`, 93,743 to `accesskit_unix`, 44,687 to `zvariant`, 36,545 to `accesskit_consumer` and 18,191 to `accesskit_atspi_common`, excluding inlined or unattributed code/data. These are attribution, not projected savings. The normal Linux x86-64 gate was measured under unchanged `--release`: **7,233,216 bytes**, Q01G exit 1 (`target/gallery-size/linux-default-q01g.json`). No candidate was promoted. Linux still requires size reductions, fractional-scale geometry, native IME parity, actual desktop-reader interactions and qualified performance.

### GIO transport on the same combined native Gallery

The opt-in `gallery-gio-probe` links a GDBus transport against the system GIO/GLib libraries. It reuses `accesskit_atspi_common` for native role/state, bounds and action semantics and the same UI-thread wake/dispatch channel as the upstream transport. The service publishes generation-keyed node records; reads own references across replacement, and retired paths reject actions. It exposes `Accessible`, `Application`, `Cache`, `Action`, basic `Component`, `Value` and `Selection`. It is **not** the previous static toggle fixture and does **not** replace the default backend.

| Same-source combined Gallery, stripped independent `z` profile | Raw bytes |
|---|---:|
| Upstream `accesskit_unix` + zbus | 2,894,448 |
| GIO with the interfaces above | 1,558,032 |

The observed difference is **1,336,416 bytes**, not a prediction of final parity savings. GIO candidate SHA-256 `4560ff7df5cacc92062829901babc2713221c73d11fd558b0a5269c65ded0eec`; highest imported glibc symbol `2.34`. The live ELF map contains no named `zbus`, `zvariant`, `accesskit_unix`, `winit`, `softbuffer` or `cosmic_text` sections. Unlike the upstream comparison, this artifact adds `libgio-2.0.so.0` as a system runtime requirement. No shipped helper library was split out.

The saved ELF opened all 12 panels in Xvfb and Weston. On both native backends, out-of-process AT-SPI navigated the calendar, changed a stepper through Value and read the dependent progress update, and selected/deselected an exact virtual list row through Selection. X11 also verified focus, actual close/reopen, stale-action rejection and clean process exit. Those AX tests passed with fatal GLib warnings on both the source container and Ubuntu 22.04/glibc 2.35/GLib 2.72.4. The extended X11 AX checks passed on the upstream reference too. Separately the GIO candidate passed X11 GTK Unicode drop and remote rejection, AT-SPI-driven Unicode Open/Save-path/Escape through the actual GTK portal, and native Wayland external clipboard and GTK drop. Nine native-shell unit tests passed, including a foreign record remaining readable after registry replacement and retirement.

Text/EditableText, richer relations, component and event coverage, and screen-reader parity remain open. Sandbox file export, physical GNOME/Plasma, fractional scaling, native IME and performance are not certified by these tests. The candidate is also **558,033 bytes above** the allowed maximum despite the reduced measured coverage. The ordinary Linux and macOS Gallery builds have not adopted it; this is not a Q01G pass.

### Native Xlib clipboard on the same combined Gallery

`gallery-xlib-clipboard-probe` supplies the same `DesktopAccess` operation with an Xlib clipboard owner. A separate connection and bounded worker keep selection handshakes off the UI dispatcher. The opt-in comparison keeps both native backends, the full Gallery and the GIO AX transport; Wayland keeps its existing seat clipboard.

| Same-source combined Gallery, stripped independent `z` profile | Raw bytes |
|---|---:|
| GIO + arboard clipboard | 1,558,032 |
| GIO + direct Xlib clipboard | 1,406,192 |

The measured difference was **151,840 bytes**. Direct ELF SHA-256 `04fe29f875f923aa6b5b6973bf1dc4bfdb0cc488384c49e6c505d3d22133ee07`; highest imported glibc symbol `2.34`. The live map (`target/gallery-size/linux-gallery-clipboard-xlib-map.json`) found no named `arboard`, `x11rb`, `x11rb_protocol`, `accesskit_unix`, `winit`, `softbuffer` or `cosmic_text`. This is not the default build or a Q01G pass.

An independent X11 peer verified `TARGETS`, `TIMESTAMP`, `MULTIPLE` with an invalid property, large UTF-8 transfers via `INCR` in both directions, an abandoned peer, oversize/timeout rejection, and Latin-1 fallback. The Gallery itself passed external Unicode copy/paste, GTK portal Open/Save-path/Cancel, direct XDND, and external AT-SPI calendar/Value/Selection; its Wayland clipboard/drop smoke still passed. See `target/gallery-size/xlib-clipboard-final.log`. This does not certify selection managers or a physical desktop.

### Native Wayland context and AT-SPI geometry/relations

On top of the direct Xlib clipboard route, the Linux candidate connects text-input-v3 context and versioned replacement to the [retained field](S4.md#native-wayland-retained-field-comparison) and adds GIO `Component.GetAccessibleAtPoint`, `GetLayer`, AccessKit-backed `Contains`, and `Accessible.GetRelationSet`. No synthetic Wayland screen origin is invented; a hit in undefined screen coordinates returns the standard AT-SPI null path. Search exposes its real suggestions relation while the list is visible and removes that target when the list is hidden.

This combined `z` comparison measured **1,415,984 bytes**, SHA-256 `94b89483fda826e0972b6d709b6959b1fde31333ea9c8070839edeb232d1d3ce`, with glibc imports through `2.34`. Xvfb and Weston external AT-SPI verified indicator geometry/hit testing, live/hidden relations, calendar, Value and Selection with `G_DEBUG=fatal-warnings`; the upstream reference passed the X11 checks too. Weston opened all 12 panels and verified spinner quiescence. Logs: `target/gallery-size/gallery-context-relations.log`; map: `target/gallery-size/linux-gallery-context-relations-map.json`. The usual `--release` size gate was rerun independently and still failed: **2,697,536 bytes** on macOS arm64 and **7,233,216 bytes** on Linux x86-64; the optional macOS zh-Hans build was **10,078,400 bytes** (exempt). No candidate was promoted.

That exact pre-mailbox ELF also passed the same X11 and Wayland AT-SPI checks on Ubuntu 22.04/glibc 2.35/GLib 2.72.4 (`target/gallery-size/gallery-context-relations-jammy.log`). This is a floor regression under Xvfb/Weston, not physical-desktop or screen-reader certification.

Replacing the candidate clipboard's two typed channels with a bounded one-request mailbox removed another **9,312 bytes**, for **1,406,672 bytes** in the independent `z` profile (SHA-256 `f8053c4be0f4337894188dbc82355d6db68d16e4c912fb2235f1abbd7df11aee`, glibc imports through `2.34`). A timed-out request cannot deliver its result to the next caller. The final ELF passed both 12-panel smokes, external AT-SPI, X11 Unicode portal/clipboard/drop, and Wayland clipboard/drop; the independent ICCCM peer also passed. See `target/gallery-size/gallery-clipboard-mailbox-{regression,services,native}.log`. At `CARGO_PROFILE_RELEASE_OPT_LEVEL=3` in the same experimental workspace it measured **1,922,064 bytes**; neither candidate number is the ordinary Gallery gate.

The updated ELF map parser reads lld's demangled symbol rows without double-counting aliases. The final `z` map names `std` (99,579 bytes), `gimli` (32,816), `addr2line` (12,977) and `miniz_oxide` (9,570), alongside the native shell, retained widgets and Wayland stack. These counts describe live named sections, not predicted savings; disabling diagnostics or cutting backend functionality is not a size pass. See `target/gallery-size/linux-gallery-clipboard-mailbox-map.json`.

The macOS experimental AppKit build still measured **991,888 bytes** after these changes (SHA-256 `1c9701997da6c4f39e88c55001ef71e55d496282854cea972d785f3850f8a9ee`). It is not promoted; the deferred foreground AppKit parity checks still apply. The 1080p and 4K offscreen raster oracles each matched all 120 states and checksum `4a5a47d3d850b47c`; that is a raster regression, not native performance qualification.

### Retained Linux AT-SPI text and deltas

The native experiment projects committed logical text runs from the retained editor. GIO exposes `Text` reads (scalar ranges, count, caret and read-only selection) and `EditableText.SetTextContents`; the same UI-thread edit handler validates the replacement and preserves one-step undo. The transport emits AccessKit's insert/delete, caret and text selection signals after publishing the new tree. Passwords advertise neither interface; preedit is not published and text replacement is rejected during a composition. No visual character boxes, selection setters or full EditableText parity are claimed. If AccessKit's `u8` unit lengths cannot describe a grapheme, the field keeps its normal value rather than publishing a split editing unit.

Xvfb and Weston clients subscribed to real AT-SPI text events, round-tripped CJK/Latin/emoji and empty text in the search field, checked the event payloads and scalar offsets, and verified that the password lacked both text interfaces. For `GetText`, the GIO route returns an exact requested scalar slice even inside a grapheme, without moving the caret there; the upstream control rounded that boundary. See `target/gallery-size/gallery-ax-text-specialized-external.log` and `target/gallery-size/gallery-ax-text-upstream.log`. Retained-model tests additionally cover hard lines, reversing the selection, edit bounds, active composition, hidden targets and undo.

The first text-reading build measured **1,416,976 bytes** in the independent `z` profile. Switching the AX wake mailbox to a shared FIFO and adding real text deltas brought it to **1,408,240**. Specializing the existing X11/Wayland startup for the Gallery (without removing any widget or native service) brought it to **1,407,696**. That is **1,024 bytes** above the previous **1,406,672** comparison with no `Text`/`EditableText`. Final SHA-256 `16a97c237a9f045ec1682e7e74c2c75b95d533d07858e71f4793bd157683a994`, glibc imports through `2.34`; map `target/gallery-size/linux-gallery-specialized-map.json`. Both ordinary `--release` reruns still failed Q01G with the same sizes above (`target/gallery-size/ax-text-{macos,linux}-q01g.json`). No default backend changed.

The same final SHA passed external text, calendar, Component, relation, Value and Selection checks under Xvfb/Weston on Ubuntu 22.04/glibc 2.35/GLib 2.72.4 (`target/gallery-size/gallery-ax-text-specialized-jammy.log`). X11 Unicode clipboard, portal and XDND, Wayland clipboard/drop and the separate Sway/Fcitx5 retained-field smoke also passed (`target/gallery-size/gallery-ax-text-services.log`). These do not certify physical readers, a real surrounding-delete request, fractional scale or native performance.

### Gallery build without standalone driver fixtures

The private Linux shell workspace now builds the standalone raster/toggle, shadow XIM and Wayland editors, and IME trace logging only with `shell-fixtures` (still enabled by default for the development probe). The full combined Gallery builds from the same source with `--no-default-features --features gallery-gio-probe,gallery-xlib-clipboard-probe --bin pixelui-gallery-linux-experiment` in **that workspace**. It still contains both native backends, all 12 panels, retained IME, clipboard, file services and external AX. This is not a feature variant of the ordinary Gallery gate.

| Same-source stripped Linux x86-64 Gallery | Raw bytes |
|---|---:|
| Standalone fixtures compiled into the workspace, independent `z` | 1,407,664 |
| Standalone fixtures omitted, independent `z` | **1,394,672** |
| Standalone fixtures omitted, explicit diagnostic `opt-level=3` | 1,909,320 |

The matched `z` difference was **12,992 bytes**. The final smaller ELF SHA-256 is `ded3d03e447a14d0445a37bf2112385af7a3532df7ec18f391d29c9581fc0db1`; GLIBC imports still top out at `2.34`. Named fixture frames, the shadow Wayland client and the fixture IME trace strings were absent. X11 and native Wayland opened all panels and passed external text/Component/relation/calendar/Value/Selection, X11 Unicode clipboard/portal/XDND and Wayland clipboard/drop (`target/gallery-size/gallery-fixture-free-final.log`). The standalone and fixture-free modes passed strict Linux Clippy. The full Gallery also passed the [real surrounding-delete wire test](S4.md#native-surrounding-delete-on-the-gallery). The ordinary gate still failed with **2,697,536** and **7,233,216 bytes** for macOS arm64 and Linux x86-64, respectively (`target/gallery-size/fixture-free-{macos,linux}-q01g.json`). No backend was promoted.

The same final SHA passed the X11 and Wayland AX suites and the 12-panel Wayland smoke on Ubuntu 22.04/glibc 2.35. See `target/gallery-size/gallery-fixture-free-jammy-final.log`. These runs do not establish physical desktop or reader parity.

## GIO file chooser on the same combined Linux Gallery

Private-workspace `gallery-gio-chooser-probe` replaces the candidate's `rfd` route, not the ordinary Gallery's chooser. It uses the system GIO already used by the AT-SPI experiment. A private D-Bus connection subscribes before sending a request, pins the responding portal owner, and matches the returned handle. It provides a native XID on X11 and retains an `xdg-foreign` export on Wayland until the request finishes. Open and Save use the existing local-file URI decoder; Zenity remains a fallback when the portal cannot start a request, not after cancellation, an accepted request, or an ambiguous method timeout.

| Full dual-backend Gallery | `rfd` | GIO chooser | Reduction |
| --- | ---: | ---: | ---: |
| Private workspace `z`, stripped raw bytes | 1,394,672 | **1,318,160** | 76,512 |
| Matched opt-level 3 override, stripped raw bytes | 1,909,352 | **1,802,552** | 106,800 |

The final `z` ELF, `target/gallery-size/linux-gallery-chooser-gio-final`, has SHA-256 `4f4758453dcacbe0cd54824dbf2865c1006afba6adfb9dee7327712c974c9f81` and imports GLIBC symbols through `2.34`. Its map has no named `rfd`, `arboard`, `x11rb`, `x11rb_protocol`, `accesskit_unix`, `winit`, `softbuffer` or `cosmic_text` entries. The final ELF passed the 12-panel X11/Wayland smoke, external AT-SPI, clipboard and drops, real GTK Open/Save/Cancel with native X11 and Wayland parents, and the Sway surrounding-delete wire probe. The standalone transport test also passed early signals, legacy handles, wrong paths, cancellation, owner loss, method timeout, and actual Zenity Open/Cancel. Logs: `gallery-chooser-gio-final-native.log`, `linux-gio-chooser-wire-timeout.log`, `gallery-chooser-final-build.log` and `gallery-chooser-opt3-final.log` under `target/gallery-size/`.

The ordinary locked release rerun still failed Q01G: **2,697,536** bytes on macOS arm64 and **7,233,216** bytes on Linux x86-64 (`gio-chooser-{macos,linux}-q01g.json`). The private candidate is **318,161** bytes over the largest eligible artifact and is not a Q01G pass. GTK and Zenity smoke are not physical GNOME/Plasma, assistive-technology, or sandbox-export qualification.

### Wayland toplevel bookkeeping

The same candidate now enters one shared geometry/input/IME transaction from the Wayland event handlers. Each toplevel owns its existing generation-checked transfer key, removing a second tree keyed by window ID. The active-window vector stores only live toplevels in increasing ID order; late protocol events still resolve by ID, not slot. A close unregisters the transfer key before destroying the surface.

| Full dual-backend Gallery change | Private workspace `z`, stripped raw bytes |
| --- | ---: |
| GIO chooser | 1,318,160 |
| Shared Wayland event transaction | 1,317,680 |
| Transfer key on the toplevel | 1,309,968 |
| Ordered active-window table | **1,295,248** |

The opt-level 3 override for the last row measured **1,769,688 bytes**. The final diagnostic ELF `target/gallery-size/linux-gallery-wayland-active` has SHA-256 `6d0cbf009653963ffc183d552b14a36936eb8b744a73b070822227f12bd55c5c` and imports GLIBC symbols through `2.34`. Ubuntu 22.04/glibc 2.35 exercised external AT-SPI on X11 and all 12 panels on Wayland (`target/gallery-size/gallery-wayland-active-jammy.log`). Strict candidate Clippy and the 13 all-feature shell tests passed. The ordinary locked build remained **2,697,536** and **7,233,216** bytes, respectively (`wayland-active-{macos,linux}-q01g.json`). Even the private `z` candidate still needs to lose **295,249** bytes to get below the cap.

The same SHA passed the local X11 panel/AX/drop suite (`gallery-wayland-active-native-retry.log`). The local services log (`gallery-wayland-active-local-services.log`) records X11 and Wayland real GTK chooser/clipboard regressions, Wayland GTK drop and UTF-8 surrounding replacement. The separate two-window fixture verified closing one window while the other repainted on both backends (`gallery-wayland-active-local-pair.log`).

### AT-SPI application root list

The GIO adapter now keeps the application child list in a sorted vector keyed by adapter ID rather than a tree. Snapshot completion can arrive out of order; the insertion rank remains the child-added signal index, republishing an existing root doesn't add a duplicate, and removing a root leaves the remaining order intact. The regression test pins all three cases. Per-node key namespaces, generation checks and routed actions are unchanged.

This reduced the complete candidate by **7,168** bytes in private `z` (**1,295,248 → 1,288,080**) and **9,152** bytes at opt-level 3 (**1,769,688 → 1,760,536**). The smaller ELF `target/gallery-size/linux-gallery-ax-roots` has SHA-256 `ef371731190eabba5f34a77de7d62e5bda8bd4b1aeed7441fd7b38ca14c781f1`, GLIBC symbol versions through `2.34`, and remains **288,081** bytes above the largest eligible artifact. No backend or release profile was changed for the ordinary Gallery.

On this SHA, local X11/Wayland 12-panel, external AT-SPI, clipboard, GTK portal/drop and deterministic surrounding-delete runs passed (`gallery-ax-roots-local.log`). Ubuntu 22.04/glibc 2.35 passed the X11 and Wayland AT-SPI checks and the full Wayland Gallery (`gallery-ax-roots-jammy.log`). Strict Clippy and 10 fixture-free/14 all-feature shell tests passed (`gallery-ax-roots-build.log`, `gallery-ax-roots-matrix.log`). The same ELF also passed the [real Fcitx5 Pinyin search check](S4.md#fcitx5-pinyin-on-the-actual-gallery-search). This remains headless evidence, not physical desktop or reader qualification.

### Shared Wayland transfer indexes and native line navigation

The incumbent and native comparison share the smaller Wayland transfer registry. It stores live surfaces by native address and seats in a compact list, instead of two hash tables. The surface generation remains part of the key; regression tests cover address reuse, removal with a stale key, and generation exhaustion. Clipboard serial and source lifetimes, drag negotiation, and native event queues are unchanged.

| Same full dual-backend Gallery | Private `z` | Opt-level 3 override |
| --- | ---: | ---: |
| Before changing the transfer registry | 1,288,080 | 1,760,536 |
| Compact surface and seat indexes | 1,283,824 | 1,750,776 |
| Plus native Home/End on X11 and Wayland | **1,285,072** | **1,752,952** |

The last build adds the missing named line navigation and shares caret placement with the production editor. Its ELF `target/gallery-size/linux-gallery-native-line-edges` has SHA-256 `b561271e357457592c9da9af15f718f3eb6a3f0225ebdca5a926d0dfac6feb64` and imports GLIBC symbols through `2.34`. The private candidate is **285,073** bytes over the largest eligible artifact. The ordinary locked release measured **2,697,536** bytes on macOS arm64 and **7,227,584** bytes on Linux x86-64; both fail Q01G (`fractional-line-edge-{macos,linux}-q01g.json`). Neither opt-level override nor the private candidate was promoted.

On the final candidate SHA, external AT-SPI, all 12 panels, clipboard, file drops and GTK portal round trips passed locally. Ubuntu 22.04/glibc 2.35 repeated external X11 and Wayland AT-SPI and all Wayland panels. The new navigation was exercised by X11 native keys and Wayland Fcitx5 at a 125% compositor output scale; see [the retained geometry evidence](S4.md#native-line-edges-and-125-output-scale). Logs: `gallery-native-line-edges-{native,jammy,build}.log`. These runs do not qualify physical readers or establish native 4K/idle performance.

### Shared ordered indexes and dense AT-SPI records

The private GIO adapter now reserves monotonic path numbers in an ordered record vector instead of a second hash table. Invisible placeholders can be referenced internally but cannot be queried as live objects. Closing or rebuilding an adapter retires its paths in one batch; an outstanding foreign query still owns its snapshot via `Arc`. Tests cover a selective batch removal, a query surviving replacement and retirement, and old AT-SPI actions rejected after 12 consecutive native Calendar close/reopen cycles.

The production retained scene, layout, control state, and virtual row directories now reuse the same numeric tree specialization. IDs stay typed at their model boundaries; controls use dense slots for their radio selection and widget-node link. Dropdowns still follow scene insertion order, rather than control registration order. Virtual selection and grid validation reuse a set specialization without narrowing row keys. Tests exercise sparse out-of-order control IDs, registration failure without slot drift, and a row key that would collide if truncated to 32 bits.

| Same full Linux dual-backend Gallery | Private `z` | Opt-level 3 override |
| --- | ---: | ---: |
| Baseline with native line edges | 1,285,072 | 1,752,952 |
| Dense AT-SPI records | 1,282,000 | 1,747,512 |
| Shared control and node indexes | 1,277,200 | — |
| Same slots for control-to-node linkage | 1,273,744 | 1,737,144 |
| Shared virtual row indexes and sets | **1,269,712** | **1,731,832** |

The final private ELF `target/gallery-size/linux-gallery-row-index` has SHA-256 `f04f5bbbff8159723e3c7f52fc08e121463bc60c6980965f46e4bcbb3a0d36ad` and imports GLIBC symbols through `2.34`. It passed full X11/Wayland panel and external AT-SPI checks, real GTK portals, clipboard/drop, deterministic Wayland surrounding replacement, and the [real X11 XIM](S4.md#native-x11-xim-on-the-actual-gallery) and 125% Sway/Fcitx5 cases. Ubuntu 22.04/glibc 2.35 repeated AX and all Wayland panels. Clippy, 140 macOS/144 Linux library tests, 11 fixture-free/15 all-feature shell tests, independent staged Gallery compilation, and the 1080p/4K offscreen oracle passed. See `target/gallery-size/gallery-row-index-{build,native,jammy,oracle,x11-ime}.log`.

The ordinary locked release remained over Q01G: **2,697,520** stripped bytes on macOS arm64 and **7,211,456** bytes on Linux x86-64 (`row-index-{macos,linux}-q01g.json`). The opt-in macOS face measured **10,061,872** bytes, exempt. The AppKit experiment remained **991,888** bytes; the locked-console/foreground parity findings are unchanged. The Linux private `z` candidate is still **269,713** bytes above the largest eligible artifact. No backend has been promoted, and neither private comparison counts as the default gate.

### Native wake counters and retained Wayland upload rows

The experimental AX route and the X11 clipboard worker now use the same nonblocking Linux `eventfd` implementation instead of two socket pairs. The descriptor carries only wakeups; requests remain queued separately. Tests saturate the counter and verify FIFO/window identity, and verify that a late clipboard result cannot complete the next caller's request. The full candidate still passes the independent ICCCM `MULTIPLE`/`TIMESTAMP`/bidirectional `INCR` peer test.

The Wayland renderer keeps two fixed SHM slots. Each slot repairs only the contiguous band of rows changed since it was last written, including damage accumulated while the slot was busy. A new or differently sized slot receives a full seed, and compositor damage remains relative to the last commit, not the selected slot. XKB symbol and modifier state are read once per key event and shared between local text, selection, and shortcut routing.

| Complete dual-backend Gallery | Private `z` | Opt-level 3 override | Result |
| --- | ---: | ---: | --- |
| Before this comparison | 1,269,712 | 1,731,832 | Baseline |
| Sorted per-adapter 128-bit AT-SPI directory | 1,272,624 | 1,736,216 | Reverted |
| Borrowed connection for Wayland submit requests | 1,270,416 | 1,733,368 | Reverted |
| Fixed slots and repair only stale rows | 1,269,712 | 1,731,960 | Retained |
| Plus shared XKB decoding | 1,269,648 | 1,731,992 | Retained |
| Plus shared wake counter | **1,268,784** | **1,731,104** | Retained |

`tools/linux_wayland_shm_trace.c` observed the unmodified Gallery binaries under nested Weston/Pixman. In the Indicators walkthrough, both artifacts made 15 SHM writes. The baseline wrote **36,720,000** bytes; the final candidate wrote **24,386,400**, with 11 partial writes (**33.59% fewer bytes** on this trace). This measures write traffic, not frame latency, RSS, or Q03. See `target/gallery-size/gallery-shm-trace-{row-index,shared-wake-final}/panel-01.log`.

The final candidate `target/gallery-size/linux-gallery-shared-wake-final` has SHA-256 `de5dbe9182b37d6ec6a812b5231b4a04ddd530a4a6e1d31bb377ae4f726a2a55` and GLIBC imports through `2.34`. The private `z` build still exceeds the largest eligible artifact by **268,785** bytes. The ordinary locked release rerun remained **2,697,520** bytes on macOS arm64 and **7,211,456** on Linux x86-64 (`wayland-decoded-{macos,linux}-q01g.json`). No default backend, profile, or publication changed.

The exact final SHA passed all 12 panels, external AT-SPI, native GTK chooser/clipboard/drop, the Wayland surrounding-delete peer and the Fcitx5 X11/Wayland tests; Ubuntu 22.04 repeated AX and the complete Wayland Gallery. Strict Clippy, 13 fixture-free and 17 all-feature shell tests, the independent X11 clipboard peer, and the two-window focus/resize/close fixtures passed. Logs: `gallery-shared-wake-native.log`, `gallery-shared-wake-jammy.log`, `gallery-shared-wake-x11-peer.log` and `gallery-shared-wake-final-build.log` under `target/gallery-size/`.

### Shared Wayland v1 wire objects and native fractional scaling

The private `gallery-fractional-probe` uses `wp_fractional_scale_v1` and `wp_viewporter` when both are advertised. A first version used generated typed dispatch for four small protocol objects. The retained version instead uses generated request opcodes and interface descriptors on the existing display backend. Callbacks only store the preference or the `xdg-foreign` export token; they never dispatch UI work. The GIO chooser shares this object lifecycle and no longer constructs a separate typed export queue. The export remains live through portal completion.

| Complete dual-backend Gallery | Private `z` | Opt-level 3 override |
| --- | ---: | ---: |
| Before, integer Wayland | 1,268,784 | 1,731,104 |
| Native fractional scale, typed objects | 1,290,672 | — |
| Native fractional scale, direct backend requests | 1,277,744 | 1,741,120 |
| Shared wire objects, integer Wayland control | **1,263,856** | **1,720,768** |
| Shared wire objects, native fractional scale | **1,271,184** | **1,729,408** |
| Plus direct SHM pool and buffer lifecycle | **1,263,440** | **1,717,856** |

The integer control isolates the shared chooser change: **−4,928** and **−10,336** bytes. Moving SHM pool creation and buffer release out of typed dispatch saved another **7,744** and **11,552** bytes versus the same fractional build. The release callback belongs to the exact buffer, so retiring one slot cannot release a different one. Two-slot ownership, row repairs and commit-relative damage are unchanged. The latest fractional `z` build saves **5,344** bytes against the earlier integer-only baseline while adding real fractional rendering. It still exceeds the Q01G maximum by **263,441** bytes. `target/gallery-size/linux-gallery-shared-wire-shm` has SHA-256 `b347d1ffe789e328780328af100cc2c8e808f9a0bbda45feefdab82eacdf022e` and GLIBC imports through `2.34`. The ordinary locked `release` Gallery size checks still fail: **2,697,520** bytes on macOS arm64 and **7,211,456** on Linux x86-64 (`shared-wire-{macos,linux}-q01g.json`). No default selection or profile changed.

The final ELF passed Fcitx5 on Sway 1.10.1 with protocol-level buffer/viewport checks, integer fallback on Sway 1.7, deterministic surrounding deletion, X11 XIM, native GTK Wayland parented chooser, and external clipboard/GTK URI drop. X11 and Ubuntu 22.04 Wayland each opened all 12 panels, and the Ubuntu floor ran external AX tests. Thirteen Wayland traces contained 187 SHM commits and 161 releases, with at most two buffers in flight per surface and no reattachment before release. The rebuilt standalone fixtures verified surviving-window repaint on both backends and independent X11 ICCCM clipboard behavior. Strict Clippy and 18 all-feature/14 fixture-free tests passed. Logs in `target/gallery-size/`: `gallery-shared-wire-shm-build.log` and `gallery-wire-shm-{sway,ime,native,transfer,jammy,ownership,fixture-live}.log`. This is a nested compositor and system service comparison, not physical desktop or Q03 qualification.

### Compact Wayland seat input and shared registry

The private shell and transfer layer now have a comparison using the same narrow keyboard/pointer event decoder. It keeps the generated wire descriptors, object identity, and `wayland-client` event queue. Keyboard, pointer, text-input-v3 and window configure handling stay in their original queue order. The AX, text and clipboard paths continue to use the retained widgets; the keyboard test verifies ownership of the original keymap descriptor and the pointer test covers signed fixed-point coordinates and unknown enum values.

The separate shared-registry comparison reuses the shell's registry for clipboard/drop discovery and forwards live seat additions/removals. Device events still have a separate queue, drained before a removed seat's proxies are released. Sway 1.10.1 plus an independent `ext_transient_seat_v1` client observed one `get_registry` request, a data-device bind on the added seat, then release when it was removed. The two-registry control failed the one-registry assertion.

| Complete fractional-scale Linux Gallery | Private `z` | Opt-level 3 override |
| --- | ---: | ---: |
| Direct SHM lifecycle | 1,263,440 | 1,717,856 |
| Plus narrow seat input | 1,257,168 | 1,706,880 |
| Plus one registry, with drain-before-retire | **1,251,248** | **1,692,128** |

The final `z` candidate saves **12,192** bytes versus the same full fractional-scale baseline and still needs **251,249** fewer bytes to meet Q01G. `target/gallery-size/linux-gallery-shared-registry-final` SHA-256: `f08644deb9cfaa811295be0e2bb79a9a1b5a52330c9f7a1a94e0b7cd0833f134`; GLIBC imports through `2.34`. The exact ELF passed all 12 panels on both backends, Ubuntu 22.04 external AT-SPI, native Wayland clipboard and GTK drop/chooser, and Fcitx5 including native 125% scaling plus the deterministic surrounding-delete peer. Strict Clippy and 138 Linux library, 18 all-feature shell, and 14 fixture-free shell tests passed. Logs: `target/gallery-size/gallery-shared-registry-final-{build,sway,jammy,native,ime}.log`. No default backend was selected or published; this remains a private diagnostic, not the default gate.

The ordinary locked `release` rerun after factoring discovery measured **2,697,520** bytes on macOS arm64 and **7,211,328** on Linux x86-64 (−128 bytes); both fail (`shared-registry-{macos,linux}-q01g.json`). The incumbent Wayland Gallery still passed external clipboard and GTK URI drop with the new shared initialization code (`gallery-shared-registry-incumbent.log`).

### Shared virtual viewport and accessibility placement

Table geometry stores up to 33 cumulative physical edges on the stack under the existing 32-column limit instead of allocating a vector per input, paint, or AX query. Virtual list, table, outline and grid ranges now derive from the intersected clip while preserving the unclipped origin. A scroll area computes its clamped translation once per layout, and AX borrows immutable cached scene placement without copying the paint sequence or recomputing the ancestor clip for each placed node.

| Complete fractional-scale Linux Gallery | Private `z` | Opt-level 3 override |
| --- | ---: | ---: |
| Shared native registry baseline | 1,251,248 | 1,692,128 |
| Stack column bands and common clipped tracks | 1,250,352 | 1,691,584 |
| Plus shared list/scroll geometry and borrowed AX placement | **1,249,840** | **1,695,648** |

The final comparison saves **1,408** bytes in `z` but adds **3,520** bytes in the opt-level 3 override. In three matched X11 AT-SPI table walkthroughs per opt-level 3 build, the median count of executable allocation requests (malloc/calloc/realloc; immediate system-library callers excluded) went from **13,911** to **13,887** to **13,875**. Median requested bytes fell from **4,706,033** to **4,704,546** to **4,701,522**. The opt-level 3 increase was retained because the change reduced allocation work on this walkthrough; these are not measurements of live memory, timing, or Q03. See `target/gallery-size/gallery-shared-viewport-alloc.log`.

The `z` candidate `target/gallery-size/linux-gallery-shared-viewport` SHA-256 is `430b4a6b23dfae6c098221b0b7a7ca265d8bf6b6b744ec775d2d7106d04b7703`; GLIBC imports through `2.34`. Ubuntu 22.04 external AT-SPI sorted the real Gallery table on X11 and Wayland and kept one selected row's identity and visible bounds. The same ELF passed all 12 panels on both backends, clipboard/drop and Wayland parented GTK chooser, and Fcitx5 at native 125% including live seat add/removal. Unit tests cover maximum-width and fractional column geometry, bit-exact full vs clipped table paint, clipped AX identity and saturated track spans. Strict Clippy and 144 macOS library/142 Linux library/14 fixture-free shell tests passed. Logs: `target/gallery-size/gallery-shared-viewport-{build,macos,jammy,sway,native}.log`.

The private build still needs **249,841** fewer bytes. The ordinary locked release remains over Q01G: **2,697,520** bytes for macOS arm64 and **7,213,888** for Linux x86-64 (+2,560). The opt-in macOS font remains **10,061,872** bytes and exempt. See `shared-viewport-{macos,linux}-q01g.json`. Neither the private profile nor the allocation observation is a pass.

The same-source AppKit experiment is still **991,888** bytes (`gallery-appkit-shared-viewport`, SHA-256 `0a5c1da07a546dcb14df72dac5e382f812bae56053427fc2c45ef8a9571ceab4`). Its three example tests passed, and the 120-frame offscreen `pan_v1` oracle still matched `4a5a47d3d850b47c` at both 1080p and 4K. Foreground IME/AX and Q03 remain unqualified; see `gallery-shared-viewport-appkit.log`.

Reproduce the local allocation smoke with `cc -O2 -fPIC -shared tools/linux_gallery_alloc_trace.c -o "$PWD/target/gallery-alloc-trace.so" -ldl`, then run `dbus-run-session -- /usr/bin/python3 tools/gallery_atspi_smoke.py BINARY --table --trace-alloc "$PWD/target/gallery-alloc-trace.so"`. The loader preloads it only into the disposable Gallery, and no library is distributed with the application.

### Sparse row selections and flat outline links

Selection stores sparse, nonempty machine words by stable source slot. Table paint and AX carry the source slot from the visible iterator, avoiding a key lookup just to check selection or form an AX identity. A keyed list still returns selections in display order after a move. Outline uses one array of first-child/next-sibling pairs and a virtual root instead of per-parent child vectors. Iterative traversal preserves sibling order, allows parents later in input, rejects cycles and preserves expansion when a branch is hidden. Its AX projection also carries the source slot directly.

| Complete dual-backend Linux Gallery | Private `z` | Opt-level 3 override |
| --- | ---: | ---: |
| Shared viewport baseline | 1,249,840 | 1,695,648 |
| Sparse selection words and table source slots | 1,248,880 | 1,694,976 |
| Add immutable sorted key directories | 1,252,240 | 1,696,832 (reverted; grew both builds) |
| Sparse selection plus flat outline links | **1,248,656** | **1,693,536** |

Three X11 runs per opt-level 3 build using `--selection --table --outline --trace-alloc` reduced median executable allocation requests from **27,486** to **26,932** and median requested bytes from **9,744,327** to **9,642,433**. The counts are requests, not live memory or Q03. Unit tests include sparse words at the ends of the source-slot range, keyed reordering across selection pages, a 30,000-node chain, cycles, and traversal after an intermediate subtree collapses. Ubuntu 22.04 exercised real outline collapse/reopen and rejected the retired AX leaf on both backends, as well as table sorting and virtual list selection.

The exact final `z` ELF `target/gallery-size/linux-gallery-flat-outline` (SHA-256 `d9febfd907098fb3da4b2dcfbd84f03dab65f8164861f1177208c9e92e33cddf`, GLIBC through `2.34`) passed all 12 panels, clipboard/drop/GTK chooser, and Sway Fcitx5 at native 125% with live seat churn. See `target/gallery-size/gallery-flat-outline-{linux,jammy,native,sway,alloc}.log`. The private ELF still needs **248,657** fewer bytes. Official locked `release` remains **2,697,520** bytes on macOS arm64 and **7,212,608** on Linux x86-64 (`flat-outline-{macos,linux}-q01g.json`); neither passes. The AppKit experiment is **991,872** bytes and passed its three example tests, but still lacks deferred foreground qualification and was not promoted.

### Shared Unix loader resolution

The private Linux build expanded one Unix resolver/error path for many typed imports. The `raw` experiment separates symbol address lookup from the typed size check in `libloading`; `batch` resolves the same ordered `dlib` symbols through a common loop, then constructs their original typed fields. `blob` uses the same checks and ordering with contiguous NUL-terminated names and size flags. It removes 47 `.rela.dyn` entries versus the pointer table. None of these variants changes the system library list or disables PIE. [The isolated driver](../../tools/linux_native_shell/experiments/loader/README.md) stages the original sources, applies small patches to pinned registry copies, and leaves both real lockfiles alone.

| Full Linux X11/Wayland Gallery | Private `z` | Opt-level 3 override |
| --- | ---: | ---: |
| Registry control after flat outline | 1,248,656 | 1,693,536 |
| Out-of-line typed helper in `dlib` | 1,250,128 | 1,690,784 (not retained) |
| Shared raw lookup | 1,242,736 | 1,678,720 |
| Shared raw lookup plus batched descriptors | 1,238,576 | 1,674,304 |
| Contiguous descriptor names | **1,235,888** | **1,672,544** |

The measured `z` ELF saves **12,768** raw bytes and is **235,889** bytes above the largest eligible Q01G artifact. Artifact `target/gallery-size/linux-gallery-loader-blob`: SHA-256 `d308bf2b33fcf0168c3c46d6246aa20817420e21a5d220c7f77f678e45130442`; GLIBC imports through `2.34`. The GNU ABI fixture passed functions, data, varargs, valid null IFUNC, malformed names, wrong sizes and first-missing-symbol behavior. An isolated rebuild also cut both profiles relative to its isolated batch build: **1,236,880 / 1,672,448** bytes versus **1,237,872 / 1,674,240**. Do not mix the isolated sizes with the table's in-place measurements. See `gallery-loader-isolated-{build-final,blob,api-final}.log` and `gallery-loader-elf-sections.log` in `target/gallery-size/`.

The exact blob ELF rejected an incomplete `libwayland-client.so.0` without calling its partial table or falling back to X11, then opened all 12 panels in an X11-only session with the same library on the search path. Ubuntu 22.04 opened all native Wayland panels and passed external AX, including table sorting and outline collapse/expand. Real GTK parented chooser and clipboard/drop worked. Sway Fcitx5 passed native 125% and seat add/remove; the X11 Fcitx5 run initially timed out during a parallel run, then the stock control and two serial runs of the same blob passed, as did the deterministic surrounding-delete test. Logs: `gallery-loader-blob-{build,jammy,services,sway,ime-serial}.log`. These are nested protocol checks, not physical desktop or Q03 qualification.

The ordinary locked `release` rerun remained **2,697,520** bytes on macOS arm64 and **7,212,608** on Linux x86-64 (`loader-experiment-{macos,linux}-q01g.json`); both fail. The experiment changes neither the default backend nor its dependencies and is not a release artifact.

### Compact Wayland toplevel and output events

The private `gallery-compact-wayland-shell-probe` keeps generated Wayland interfaces and the existing shell queue, but forwards only output `scale`/`done` and toplevel `configure`/`close` into the shell. This keeps configure-before-ack, focus and key/IME ordering, and output scale becomes active on `done` as before. The compositor's unused mode, geometry and capabilities data is still demarshaled by the system backend; it no longer needs a Rust typed event just to be discarded. Decoder tests distinguish `scale` from `done`, preserve signed configure dimensions, and reject malformed messages.

| Complete private Linux Gallery | `z` | Opt-level 3 override |
| --- | ---: | ---: |
| Stock dependencies and generated shell events | 1,248,656 | 1,693,536 |
| Stock dependencies and compact shell events | **1,244,496** | **1,687,328** |
| Isolated compact loader, generated shell events | 1,236,880 | 1,672,448 |
| Isolated compact loader and compact shell events | **1,232,016** | **1,666,208** |

The exact combined ELF `target/gallery-size/combined-loader-shell/gallery-blob-z` has SHA-256 `a1a90575b959bf20cebeadac27cf0cdc9773f7fb7f094804dbc799041f2d1762`, unchanged `DT_NEEDED` and GLIBC imports through `2.34`. Ubuntu 22.04 exercised both native backends and all panels, external AT-SPI, and native close/outline/table paths. The candidate also passed incomplete-Wayland-library rejection, GTK portal and drag/drop, Wayland clipboard, X11 Fcitx5 and deterministic surrounding delete, plus native fractional Wayland IME at 125% with seat add/remove. The stock-loader compact-shell artifact separately passed the integer 2× fallback on Sway 1.7. Strict all-feature shell Clippy and 20 tests, 16 fixture-free tests and 149 macOS root library tests passed. Logs: `gallery-compact-shell-{build,opt3,with-loader,clippy,integer}.log` and `gallery-compact-loader-{elf,jammy,sway,services,ime}.log`.

The same ELF also returned exact Unicode Open/Save paths and honored Escape through the GTK portal with the X11 window as parent (`gallery-compact-loader-portal-x11.log`).

This leaves the private combination **232,017 bytes** above the largest eligible artifact. It does not change the root Cargo build or qualify the default Gallery.

### Shared Wayland queue enqueue path

`wayland-client`'s protocol-specific queue callbacks no longer need their own copies of the queue lock, deque insertion and wake sequence. The isolated `wayland-client` patch chooses the existing typed callback before entering a shared enqueue routine for that queue's state; it preserves synchronous child-data construction, arrival order, the mutex scope, and wake/freeze behavior. An offline update of this dependency also changed Windows-only resolver entries, so the isolated driver changes only the pinned Wayland crate's source/checksum and has Cargo verify the resulting lock with `--locked`.

On the stock-loader compact-shell build, the same staging tree measured **1,245,008 → 1,241,840** `z` and **1,687,872 → 1,679,552** at opt-level 3. The exact `z` queue-only artifact `target/gallery-size/linux-gallery-queue-shared-z` (SHA-256 `714d2f8536d6ede41cda0c1b1151bf710f1ab3d51e62c9832a2a12358e77f9ef`) passed all Wayland panels with external AT-SPI on Ubuntu 22.04, external Wayland clipboard, drag/drop and the GTK chooser. Logs: `gallery-shared-queue-{build,final,jammy,services}.log`.

With the compact loader and compact shell events, the isolated driver produced **1,228,752** bytes `z` (−3,264) and **1,659,168** at opt-level 3 (−7,040). The exact combined ELF `target/gallery-size/combined-loader-queued-shell/gallery-blob-z`, SHA-256 `3342640a328010fa5305216ca837a06c4a049bfd9868e10ba211e4a76ff9a737`, keeps the system library list and GLIBC through `2.34`. It passed all panels and external AT-SPI on both Ubuntu 22.04 backends, incomplete-library rejection, clipboard/drop, GTK portal Open/Save/Escape with native window parents on both backends, X11 Fcitx5, Wayland surrounding replacement, native 125%/seat churn and integer fallback. Logs: `gallery-shared-queue-combined.log` and `gallery-queue-combined-{elf,jammy,services,sway,ime}.log`. The candidate still needs **228,753** fewer bytes, and none of the patches changes or qualifies the ordinary locked `release`.

### Single-read AT-SPI snapshots and text observer

The private GIO adapter first reuses the capabilities AccessKit already put in its cache record, rather than reopening the same node for each interface check. It still excludes password text and read-only editing. The isolated branch experiment reads a window tree once, walks the same filtered children in the same order, and assigns each child's sibling rank during traversal rather than recounting preceding siblings at each node. The observer comparison leaves non-text notification ownership with the existing GIO cache publisher. It runs the same AccessKit text insertion/removal, focus, caret and selection algorithms, without also constructing AccessKit's non-text notifications that this transport discards. The normal AccessKit adapter path is unchanged.

| Complete private Gallery with compact shell events, registry loader | `z` | Opt-level 3 |
| --- | ---: | ---: |
| Earlier GIO projection | 1,244,496 | 1,687,328 |
| Reuse cache capabilities | 1,243,600 | 1,682,656 |
| Project one branch under a single read lock | 1,242,544 | 1,677,888 |
| Branch projection plus text observer | **1,235,280** | **1,659,552** |

The branch fixture compares filtered parent, sibling rank, focus states and interface bits with individual AccessKit queries, covers transparently flattened and hidden nodes, retains action names and numeric bounds, and rejects a retired adapter. The X11 external smoke now requires caret and selection signals as well as the changed range and an unchanged document; the previous Gallery control passed the stronger check before testing the observer. Three matched opt-level 3 runs of `--selection --table --outline --trace-alloc` on Ubuntu 22.04 recorded median requests **26,883 → 25,413 → 24,385** and median requested bytes **9,641,338 → 9,582,551 → 9,528,389** across reuse, branch and observer respectively. These are executable allocation requests, not live memory or Q03. See `target/gallery-size/gallery-ax-{cached-interface-final,subtree,snapshot-alloc,cache-observer,observer-jammy,observer-sway}.log`.

With all the prior private Linux improvements, the isolated observer build is **1,219,312** bytes `z` (−9,440) and **1,629,600** at opt-level 3 (−29,568). `target/gallery-size/combined-loader-ax-observer/gallery-blob-z` has SHA-256 `ad875be938abd845d1e63a2371031d991d0fda574d723141e43d7c455816a1eb`, the same list of required system libraries and GLIBC imports through `2.34`. This exact ELF passed Ubuntu 22.04 on both backends, all panels, external text/caret/selection events, 12 Calendar reopenings with stale-action rejection, GTK Open/Save/Escape on both backends, native clipboard and drop, and incomplete-Wayland-library rejection. Fcitx5 XIM and native Wayland at 125% and integer fallback passed, as did the deterministic surrounding-delete peer. Strict all-feature shell Clippy and 21 shell tests, the isolated branch's 18 tests, and 7 upstream adapter tests passed. See `gallery-ax-observer-{combined,upstream-tests}.log` and `gallery-ax-combined-{elf,jammy,services,sway,ime}.log`.

The private candidate still needs **219,313** fewer bytes. The unchanged locked `release` gate measured **2,697,520** bytes on macOS arm64 and **7,212,608** on Linux x86-64 (`ax-snapshot-{macos,linux}-q01g.json`); both returned exit 1. These measurements do not qualify desktop hardware, Q03, or the default Gallery.

### Shared layout storage, streamed edges, and split snapshots

The production `MeasuredLayout` now stores immediate siblings in indexed spans of one node buffer and measured track sizes in one backing buffer. Layout arrangement streams track edges instead of allocating coordinate arrays for every row or column. Split nodes refer to a sampled position rather than owning another shared position handle. Responsive height, pane placement, and successful resize acknowledgement all use that one sample per split; a newer position is left pending. Four or fewer samples fit inline.

| Layout path on the full Gallery | Locked Linux `release` | Private Linux `z` / opt-level 3 (registry dependencies) |
| --- | ---: | ---: |
| Recursive allocation control | 7,212,608 | 1,243,600 / 1,682,656 |
| Contiguous nodes and tracks | 7,205,952 | 1,242,928 / 1,676,704 |
| Also stream track edges | 7,206,208 | 1,242,448 / 1,677,056 |
| Also sample split positions consistently | **7,207,232** | See exact combined candidate below |

The public-API [layout fixture](../../tools/layout_comparison.rs), built as an example in a disposable root, measured the same 534-leaf Grid/Flow/Split/Layer tree across all four versions. The 2,000-arrangement digest stayed `0bf6ddf306bee6da` and the 5,000-arrangement digest stayed `c2343372116f3ae4`. The executable allocation tracer measured **32,665 → 30,657 → 14,657 → 12,657** requests for the same 2,000 arrangements. Total requested bytes were **29,019,182 → 28,939,204 → 27,886,469 → 27,882,470**. On an external X11 calendar/list/table/outline walkthrough, the streaming stage reduced median requests **35,252 → 35,149** while requested bytes increased **14,002,124 → 14,018,556**; neither result measures live memory or Q03. See `gallery-layout-comparison-sampled.log` and `gallery-layout-stream-alloc.log` in `target/gallery-size/`.

The exact combined Linux ELF `target/gallery-size/combined-loader-layout-sampled/gallery-blob-z` is **1,217,456** bytes (−1,856), SHA-256 `b6b7788ad8da3399b9abbfcbdf68377eb420d07863fd768ff1a0a54f0771fd35`, and **1,625,312** bytes at opt-level 3 (−4,288). It retains the required system library list and GLIBC through `2.34`. Both backends passed all panels and external AX, GTK dialogs, clipboard/drop, Fcitx5 and deterministic surrounding replacement, with native 125% and integer fallback on Wayland. The ordinary Linux Gallery also opened all panels using native X11 and Wayland and passed external table/outline checks. The AppKit experiment stayed **991,872** bytes (SHA-256 `77c6b045c177080073daaee4bb9b88b4837800ca279a1c9a3dd844827652cafd`, three tests); it still has no foreground qualification. Locked macOS arm64 remained **2,697,520** bytes. Both ordinary gates returned exit 1; the private Linux ELF still needs **217,457** fewer bytes. See `layout-sampled-{macos,linux}-q01g.json` and `gallery-layout-sampled-{elf,combined,jammy,sway,ime,services,incumbent-final,appkit}.log`.

Strict root Clippy and **151 macOS / 157 Linux** tests passed. New fixtures check mixed-layout edges and preorder at 125%, sample stability after another owner moves a split, retained dirtiness on overflow, and address the heap-sample path with five independent splits. Both offscreen `pan_v1` oracles matched all 120 states and `4a5a47d3d850b47c`. The staged Gallery grammar consumer still compile-checks. None of this qualifies native performance or changes the default backend.

### Shared Wayland window requests and proxy lookup

The private request encoder uses the existing libwayland backend and generated interface descriptors directly for window creation, metadata, configure acknowledgements, ping replies, SHM submission and teardown. Typed event dispatch and its ordering are unchanged. A locally rejected commit cannot be treated as a submitted frame or leave a buffer marked busy; a queued commit still requires the exact release event. The remaining typed requests share file-descriptor erasure and submission after encoding. A second isolated patch shares proxy interface checks, version and queue-data lookup across generated clients. The registry versions and protocol ABI are unchanged.

| Complete private dual-backend Gallery | `z` | Opt-level 3 |
| --- | ---: | ---: |
| Registry dependencies, typed window requests | 1,242,288 | 1,678,784 |
| Registry dependencies, compact window requests | 1,233,104 | 1,658,368 |
| Previous combined layout-sampled candidate | 1,217,456 | 1,625,312 |
| Combined, compact window requests | 1,208,368 | 1,606,560 |
| Also share typed request submission | 1,203,376 | 1,587,168 |
| Also share proxy lookup | **1,197,552** | **1,570,496** |
| Clean isolated rebuild of the latter | **1,197,200** | **1,570,496** |

The [trace checker](../../tools/check_linux_gallery_window_trace.py) accepted 13 logs from the exact smallest candidate: 26 windows, 44 matching configure acknowledgements, 194 SHM submits, 168 releases, two matching pongs, and two native closes. Its negative fixtures reject missing or mismatched acknowledgements, busy-buffer reuse, damage outside the SHM extent and role destruction out of order. A native libwayland client-side test also checks that proxy resolution rejects the wrong interface, preserves a live object's version and queue data, and handles null and retired objects as before. See `gallery-shared-proxies-final-trace.log` and `gallery-shared-proxies-tests.log` in `target/gallery-size/`.

The exact ELF `target/gallery-size/combined-loader-shared-proxies-final/gallery-blob-z`, SHA-256 `2d2980f05cc8a058e019e4d2e94d2c5f067f8304f4ffee0850ad7ff0ba476d45`, retains the system library list and GLIBC through `2.34`. It passed both Ubuntu 22.04 backends, all panels, external AT-SPI including caret and selection events and stale-action rejection, both native GTK parents with Unicode Open/Save/Escape, clipboard/drop including Wayland FD transfers, incomplete-library rejection, X11 Fcitx5, native Wayland 125% plus integer fallback, and deterministic surrounding replacement. A separate two-window fixture verified surviving-window repaint and independent native input. Strict shell Clippy, **22** all-feature and **19** patched fixture-free Rust tests, and **13** Python tests passed. Logs: `gallery-shared-proxies-final-{jammy,sway,services,ime,elf}.log`, `gallery-shared-proxies-combined-final.log`, `gallery-compact-requests-{final-clippy,pair}.log`.

This private artifact saves **20,256** bytes from the previous combined candidate, but still needs **197,201** fewer bytes to meet the threshold. The locked ordinary Gallery is unchanged at **2,697,520** bytes on macOS arm64 and **7,207,232** bytes on Linux x86-64, both gate failures (`shared-proxies-{macos,linux}-q01g.json`). No default platform, runtime dependency or release profile has changed.

### Queue-owned Wayland clipboard and file drops

The opt-in transfer adapter retains the same typed Wayland queue and classifies each announced offer as a selection or drag by its actual proxy identity. Only supported MIME types, the exact matching local source, and the negotiated action are stored; there is no per-offer mutex. The drop target carries the surface generation from `enter`, so reusing that native pointer cannot redirect a delayed drop. Both adapters still use the bounded pipe readers/writers and now stream validated paths into the delivery queue without an intermediate list. Tests cover the UTF-8 MIME priority, copy-only negotiation, stale target generations, the URI limit, a stalled peer and an abandoned reader.

| Complete Linux Gallery | Stripped bytes |
| --- | ---: |
| Registry dependencies, existing transfer adapter, private `z` / opt-level 3 | 1,233,040 / 1,659,040 |
| Registry dependencies, compact transfer before streamed path delivery | 1,222,576 / 1,642,336 |
| Previous isolated combination | 1,197,200 / 1,570,496 |
| Isolated combination with compact transfer and streamed paths | **1,186,448 / 1,555,552** |
| Ordinary locked `release` with existing adapter | 7,207,616 |
| Ordinary winit Gallery with compact transfer explicitly enabled | 7,190,208 |

The exact combined `z` ELF `target/gallery-size/combined-loader-compact-transfer/gallery-blob-z`, SHA-256 `fe00902c340a79d1d64a7e6f1bbeadbf8a0494702aa001369ba40ce79add9400`, retains the same system library list and GLIBC through `2.34`. It passed the 12 panels on both Ubuntu 22.04 backends, external AX including stale-action and text checks, incomplete-library rejection, GTK portals with native parents, native clipboard and drop, Fcitx5 XIM/Wayland, native 125%, integer fallback, transient seat retirement and the deterministic surrounding replacement. The wire checker verified own clipboard echo without self-receive, two UTF-8 FD sends, one external UTF-8 receive, and exactly one negotiated URI copy ending in finish before destroy. That checker also passed both regular-winit binaries, where the adapter is a guest of the existing host Wayland connection rather than sharing the private shell loop. See `gallery-compact-transfer-combined-{elf,jammy,sway,ime,services,window-trace}.log` and `gallery-incumbent-compact-transfer-{services,trace}.log` in `target/gallery-size/`.

The private `z` improvement is **10,752** bytes; it still needs **186,449** fewer bytes. The ordinary Linux executable grew **384** bytes versus the prior default build; the explicitly enabled winit comparison is **17,408** bytes smaller than the current default but is not the default. The normal macOS arm64 gate stayed **2,697,520** bytes. Both ordinary checks failed (`compact-transfer-{macos,linux}-q01g.json`). Strict Clippy, **162 Linux / 151 macOS** library tests, **22** private shell tests and **16** Python tests passed. No promotion or physical desktop/Q03 qualification is claimed.

### Rejected table projection and paint-buffer comparison

The comparison shared the visible row projection between paint and accessibility, culled horizontal columns before walking the body, and retained full cell geometry for text layout and stable AX column identities. Both the translated-edge and borrowed-edge variants passed the fractional, collapsed-column, clipped repaint, and stale header-action cases. A follow-on comparison reused the text painter's string buffer for the sorted column label and numeric stepper, without changing their text.

| Complete Gallery, same feature set per column | Ordinary Linux `release` | Isolated Linux `z` / opt-level 3 |
| --- | ---: | ---: |
| Control | 7,207,616 | 1,186,448 / 1,555,552 |
| Translated table edges | 7,208,256 | 1,186,448 / 1,556,832 |
| Borrowed table edges | 7,208,384 | not measured |
| Translated edges with shared label buffer | 7,211,712 | 1,187,280 / 1,558,624 |

In five paired macOS offscreen runs of 10,000 submits on a horizontally scrolled 32-column table with a stepper, both builds emitted checksum `d6f6b8069193681b`. Median times were 289.8 → 287.0 ms for narrow damage and 1,742.5 → 1,734.3 ms for full damage; these small differences do not establish a performance win. The experiments were reverted and all 151 macOS library tests passed again. Reports and logs are under `target/gallery-size/` (`table-{viewport,borrowed,decorated}-linux-q01g.json`, `gallery-table-{viewport,decorated}-combined.log`, `table-comparison-macos.log`).

### Shared Wayland event argument decoding

In the disposable pins, generated **client** event parsers on `wayland-scanner` 0.31.11 share argument iteration, cleanup and lossy UTF-8 conversion in `wayland-client` 0.31.15. They retain the original typed tuple matching, argument order, nullable-string behavior, error reporting and proxy resolution. This does not change server generation, queue scheduling or FD ownership. Two decoder unit tests cover inline and spilled storage, an unread FD closing on drop, empty input, and Unicode/invalid-UTF-8 conversion.

| Complete private Linux Gallery | `z` | Opt-level 3 |
| --- | ---: | ---: |
| Queue-owned transfer control | 1,186,448 | 1,555,552 |
| Shared event decoder | **1,185,392** | **1,552,160** |

Reproduce the final row with the transfer control switches and `PIXELUI_LOADER_SHARED_DECODE=1` (it includes shared resolve and send). The `z` ELF at `target/gallery-size/combined-loader-shared-decode-final/gallery-blob-z`, SHA-256 `989123291539ef549de2eb2d2ffdf8138190d8313827f4c182d7540b87143196`, retains the same `DT_NEEDED` entries and imports GLIBC through `2.34`. On that exact ELF, Ubuntu 22.04 opened all 12 panels on both native backends and passed external AT-SPI, including text, table, outline and stale Calendar actions. Native Wayland clipboard and GTK drop passed the independent transfer trace, including the UTF-8 FD paths and a negotiated URI receive/finish/destroy. Sway with Fcitx5 passed 150/120 native scale, candidate relocation, a transient seat, and Pinyin commit/undo. The deterministic peer separately passed two-sided replacement, invalid-range rejection and one undo. The corrected window trace invocation checked 13 logs: 26 windows, 44 acks, 195 submits, 169 releases, two pongs and two native closes.

The same ELF rejected an incomplete Wayland runtime without fallback, then opened all 12 X11 panels with no Wayland display. The GTK portal confirmed the native Wayland parent and exact Unicode Open/Save paths plus Escape cancellation. The fixture-free combined build passed 19 shell tests; the Python suite passed 16 tests. Both real lockfiles still select registry dependencies.

The private `z` saving is **1,056 bytes**, leaving **185,393** to remove. The ordinary locked default still fails on macOS arm64 (**2,697,520**) and Linux x86-64 (**7,207,616**). The separate macOS zh-Hans size is **10,061,872** (exempt). Reports and native logs are `target/gallery-size/shared-decode-{macos,linux}-q01g.json` and `target/gallery-size/gallery-shared-decode-*.log`. Neither staging patches nor nested runs qualify the default executable, physical desktops or Q03.

### Compact Wayland protocol metadata

On the shared-decoder candidate, every generated Rust message previously retained separate pointers for its name, signature and typed arguments, as well as any child interface. This isolated patch pools those values per request/event list and indexes them using compact records. Lookup reconstructs the same typed descriptor, with no allocation. Lists too small to amortize the header or too large for checked offsets keep the wide descriptors. The original C tables, protocol opcodes, typed event validation and system bindings are not replaced.

| Complete private Linux Gallery | `z` bytes | Opt-level 3 bytes |
| --- | ---: | ---: |
| Matched control, shared decoder with registry metadata | 1,186,160 | 1,552,160 |
| Table pools with 16-bit indices | 1,177,936 | 1,543,872 |
| 8-bit signature/interface offsets, 16-bit name offsets | **1,176,304** | **1,542,624** |

The final ELF removes **202 relative relocations** (2,940 → 2,738) and reduces `.data.rel.ro` from 50,520 to 42,328 bytes, without changing `DT_NEEDED` or raising the highest GLIBC import (`2.34`). Whole-file bytes are the gate metric; the section changes are attribution. The `z` build saves **9,856 bytes** versus its matched control and is still **176,305 bytes** above the largest eligible file. Enable `PIXELUI_LOADER_COMPACT_METADATA=1` alongside the shared decoder and existing candidate switches to reproduce it.

The [metadata fixture](../../tools/linux_native_shell/experiments/loader/README.md) matches complete stock and compact descriptor output, including generic `new_id`, nullable arguments, pointer identity for the typed child, versions, FD/array arguments, destructor flags and out-of-range opcodes. Six metadata-only scanner tests pass, including table overflow fallback and the updated golden snapshot. Standalone scanner Clippy with `-D warnings` still reports two existing `collapsible_match` diagnostics in untouched `parse.rs`; the stock scanner produces the identical diagnostics.

On the exact `z` ELF `target/gallery-size/combined-loader-compact-metadata-u8/gallery-blob-z` (SHA-256 `9abdec4afdc2e3c6eee5ee303868ae1c87a44d03285c5130b187aeb028e0a4a1`), Ubuntu 22.04 opened all 12 panels on both backends and passed external AT-SPI. Native Wayland clipboard and GTK drag/drop passed the transfer trace, GTK Open/Save/Cancel passed with both native parents, and the partial Wayland-library control rejected the incomplete runtime without falling back. The exact build also passed real Fcitx5 via XIM and on Sway at native 150/120 and integer fallback, a transient seat, deterministic surrounding replacement and the 13-trace configure/ack/release checker. Fixture-free shell tests passed 19/19. These tests do not certify a physical desktop or Q03.

A separate staged build of the ordinary winit example used only the backend/scanner metadata patches, without the private shell, loader, or shared decoder. It measured **7,195,712** bytes (−12,800 from 7,208,512) in `release`; `.rela.dyn` fell from 267,912 to 261,552 bytes. The exact comparison ELF (`b706be01c6485ebff8172cba85407f3a397cd7363c452c2dd68b4b3bc788ae62`) retained its system library list and GLIBC `2.35`, opened all 12 panels on both Ubuntu 22.04 backends, and passed the established external table/outline/relation checks. The artifact is `target/gallery-size/ordinary-compact-metadata/gallery`, with evidence in `gallery-ordinary-compact-metadata-{elf,native}.log`.

The repository's `build_ordinary_metadata.sh` separately reproduced **7,195,712** bytes in a fresh staging path; the two SHA-256 digests differ, so this is size reproducibility, not bit-for-bit reproducibility.

Both real lockfiles still select registry crates, and the normal locked Gallery still fails on macOS arm64 (**2,697,520**) and Linux (**7,208,512**). Logs and reports are `target/gallery-size/gallery-compact-metadata-*.log` and `target/gallery-size/compact-metadata-{macos,linux}-q01g.json`.

### Shared native Wayland type tables

The optional C scanner comparison shares immutable type-pointer slices per interface. It reuses equal subslices and overlapping tails, retains NULL slots for primitive arguments, and emits no `types` relocation for a message with zero wire arguments. A generic `new_id` reserves its string, version and ID slots before any following typed argument. [libwayland's `wl_message` documentation](https://manpages.debian.org/trixie/libwayland-doc/wl_message.3.en.html) defines the slots in signature order; the build keeps the original names, signatures, opcode order, native structs and object types.

| Complete Linux comparison (not default) | With compact Rust metadata | Also sharing C type tables |
| --- | ---: | ---: |
| Private X11 + Wayland Gallery, `z` | 1,176,304 | **1,174,768** |
| Private X11 + Wayland Gallery, opt-level 3 | 1,542,624 | **1,540,928** |
| Winit Gallery example, ordinary `release` with staged pins | 7,195,712 | **7,193,152** |

The private `z` result saves **1,536 bytes** and 64 relative relocations (2,738 → 2,674), leaving **174,769 bytes** to remove. The winit comparison saves 2,560 bytes and 100 relative relocations from its previous staged build. Both retain their control's list of system libraries and highest GLIBC imports (`2.34` private, `2.35` winit). Enable `PIXELUI_LOADER_SHARED_C_TYPES=1` to build the combined metadata comparison. Both real lockfiles stay on registry crates.

The scanner passes eight tests. The stock/compact comparison also checks the emitted C signatures and confirms that all nonempty type slots in the shared build lie within the actual immutable pools, preserving typed references, expanded generic slots and empty messages. Exact private `z` ELF `target/gallery-size/combined-loader-shared-c-types/gallery-blob-z`, SHA-256 `8c562abaf2d791f241e924e8cf87ff8c609857ca22021ae22679def162347452`, opened all 12 panels on both Ubuntu 22.04 backends with external AT-SPI, passed the partial-library control, clipboard/drag-and-drop, the native Wayland GTK parent round trips, Fcitx5 at 150/120, transient seat retirement, and the deterministic surrounding replacement. The 13 native traces included 44 acks, 194 submits, 168 releases, two pongs and two closes. These are nested protocol checks, not a physical desktop or performance pass. See `target/gallery-size/gallery-shared-c-types-*.log` and `gallery-ordinary-shared-c-types-*.log`.

The ordinary winit comparison `target/gallery-size/ordinary-shared-c-types/gallery` (SHA-256 `ea1ea294878d01aca2285f2ccfb0dc3a51db7fdea1a0f8e6c2fc4a876bdb4858`) also opened all 12 panels on both Ubuntu 22.04 backends and passed the incumbent table, outline and relation checks. It is still a staged dependency comparison, not a default gate result.

## Shared clipped glyph compositing on the default renderer

Portable labels and editable text share Swash glyph-cache lookup and paint only the rows and columns intersecting both the dirty clip and the actual canvas. Coverage masks keep Swash's original text color/coverage rule, color glyphs keep their RGBA values, and both still use the same premultiplied source-over math. Shaping, decorations, editor geometry, selection and preedit ordering remain unchanged. The differential checks compare mixed-script text against the upstream per-pixel callback and separately exercise color/coverage extrema, padded stride, clipping, and malformed image length.

| Complete Gallery route | macOS arm64 release | Linux x86-64 release |
| --- | ---: | ---: |
| Ordinary control | 2,697,520 | 7,207,616 |
| Portable text shares a per-pixel callback only (comparison) | 2,697,520 | 7,207,360 |
| Shared clipped glyph rows (retained for paint throughput) | **2,697,520** | **7,208,512** |
| Experimental Core Text, incumbent window shell | 1,162,080 | — |
| Experimental Core Text, AppKit shell | 991,872 | — |

In seven paired offscreen runs on the macOS host, 250 warm-cache mixed-script paints took a median **125.33 → 41.49 ms** under full damage and **26.23 → 5.28 ms** under a 40-pixel-wide clip. Both paths shaped the same retained buffer and produced identical pixels. This isolates the glyph path, not whole-application FPS or Q03. To repeat, stage [the diagnostic](../../tools/glyph_rows_comparison.rs) as `src/widgets/text_backend/cosmic/benchmark.rs` in a disposable checkout and append `#[cfg(test)] #[path = "cosmic/benchmark.rs"] mod benchmark;` to `src/widgets/text_backend/cosmic.rs`. Run `cargo test --locked --release --features text-widgets,desktop-services,accessibility --lib warm_glyph_raster_comparison -- --nocapture` with a target directory separate from the main checkout.

Both experimental macOS binaries still declare deployment target 13.0 and import only system libraries/frameworks. Neither replaces the ordinary Gallery, and the AppKit build still lacks foreground qualification. On Ubuntu 22.04 the ordinary Linux binary opened all 12 X11 and Wayland panels and preserved the established Calendar, table, outline and relation checks. Paired controls reproduced two separate incumbent AX gaps before and after the raster change: X11 did not expose the search editor's Text/EditableText interfaces, and Wayland's Component response reported a screen origin. These are not parity passes.

The ordinary build still fails Q01G on both hosts. The size reporter now rejects Cargo artifact metadata that reports an alternate optimization/debug profile, and tests enforce the exclusive byte boundary and separate zh-Hans report. A fresh private Pango build measured **1,186,320 / 1,552,160** (`z` / opt-level 3). The `z` link map shows no named portable glyph engine; its extra 928 bytes versus the earlier private reference are not a measurement of the clipped renderer's cost. Logs and JSON under `target/gallery-size/glyph-rows-*` preserve the paired builds, full/dirty tests, both raster oracles, and staged grammar check.

The exact rebuilt private `z` ELF (`ef1aa367a9a73292beb4179ca8eb5439cde783443107e20adc75cae5ca5bd709`) passed the stronger external AT-SPI text and Component checks on Ubuntu 22.04, including the Wayland check for no invented screen origin. This confirms the difference between the two window stacks, not physical desktop acceptance. Strict Clippy ran on macOS and Linux; all-feature library tests passed **153 / 164**. Intel macOS and Windows Gallery checks were cross-target typechecks only.

### Plain-label dispatch and shared clipped fills

Portable label attributes specify plain text with an optional font-family override; no caller can attach a run color or decoration. `FontEngine::draw_label` uses the label ink directly and no longer instantiates the upstream rich-text decoration renderer. Color emoji still carry their own RGBA pixels, and retained selection/preedit painting is unchanged. The mixed-script differential checks the same shaped buffer against the upstream pixel callback for wrap, ellipsis and clipping, including the opt-in font-family path. Widget chrome also shares the clipped rectangle fill entry point rather than inlining it in each drawing branch.

| Complete Gallery, ordinary locked release | macOS arm64 | Linux x86-64 |
| --- | ---: | ---: |
| Control | 2,664,496 | 7,175,360 |
| Plain-label dispatch | 2,664,496 | 7,173,056 |
| Also share clipped fills | 2,664,496 | 7,169,344 |

The exact Linux binaries still opened the full 12-panel Gallery under both nested X11 and Wayland. The portable 1080p/4K scalar oracle and the library tests with and without the optional font passed. The default feature set did not change; the optional macOS zh-Hans build remains **10,028,848 bytes** (not subject to Q01G). See `target/gallery-size/plain-label-raster/` and `target/gallery-size/clipped-fill-seam/`.

## Shared cold constructors on the default Gallery

The retained `Scene::new` and `Widgets::new` are now kept out of line. The whole Gallery still uses the same public factory calls and retained state; there is no implicit pooled lifetime, state reuse, or change to validation. The opt-level 3 private link map now has one named implementation of each initializer.

| Complete Gallery route | Before (bytes) | Shared constructors (bytes) |
| --- | ---: | ---: |
| Ordinary macOS arm64 `release` | 2,697,520 | 2,697,520 |
| Ordinary Linux x86-64 `release` | 7,208,512 | **7,202,624** |
| Private Linux `z`, with shared C type tables | 1,174,768 | **1,174,192** |
| Private Linux opt-level 3, with shared C type tables | 1,540,928 | **1,534,688** |
| Experimental macOS AppKit `release` | 991,888 | 991,888 |

The ordinary Linux release saves **5,888 bytes** and remains over Q01G. In seven paired macOS trials, constructing the hub and all 12 panel factories 120 times took a median **177.49 → 179.19 ms**. This measures constructor work only and does not qualify interactive performance. To repeat it, copy [the construction probe](../../tools/gallery_construct_comparison.rs) into `examples/` alongside `gallery.rs` in each disposable tree, build `--locked --release --features text-widgets,desktop-services,accessibility --example gallery_construct_comparison`, then run each resulting probe with argument `120`.

The exact private `z` artifact `target/gallery-size/combined-loader-cold-constructors/gallery-blob-z`, SHA-256 `d9e68372fa9d7eef33da456e4e2dba2313077f5edf2e154938209304391987e5`, still needs **174,193 bytes** removed. It retains the native library list and GLIBC `2.34`. Both it and the exact ordinary Linux release opened all 12 panels on both Ubuntu 22.04 backends; the private ELF also passed external editable text, stale Calendar action rejection, GTK portal, clipboard/drop and native 125% Fcitx5 with the deterministic surrounding-replacement control. AppKit mapped a hub but still has no qualified foreground result. Strict Clippy passed on macOS and Linux; 153/164 all-feature library tests, both 120-state raster oracles, and the independent staged grammar passed. Evidence is under `target/gallery-size/cold-constructors-*`. Neither an experimental backend nor an alternate profile counts as a default pass.

The first concurrent XIM run timed out waiting for the second window's commit of `好`. The shared-C control and two serial reruns of the same final SHA then passed the same external cross-window Fcitx5, cancel and undo assertions. This does not explain the concurrent timeout; see `cold-constructors-xim-serial.log`.

## Shared numeric indexes and AX widget lookups

The scene and widget stores now insert fresh identities through the same numeric-tree operation as layout, controls, and virtual rows. Sparse selection still stores only nonempty words in ordered keys. The accessibility projector reuses its retained widget lookup when adding virtual children and resolves the active menu once per projection. A new regression covers synthesized children before a real sibling, preserved native focus, and reparenting at a modal boundary.

| Complete Gallery route | Cold constructors | Shared insertion and AX lookup | Also outline numeric operations (retained) |
| --- | ---: | ---: | ---: |
| Ordinary macOS arm64 `release` | 2,697,520 | 2,681,008 | **2,664,496** |
| Ordinary Linux x86-64 `release` | 7,202,624 | 7,198,400 | **7,177,792** |
| Private Linux `z` | 1,174,192 | **1,173,360** | 1,175,248 |
| Private Linux opt-level 3 | 1,534,688 | 1,528,896 | **1,504,704** |
| Experimental AppKit `release` | 991,888 | — | **958,864** |

The outlined searches and updates share implementation but keep the same ordered tree, mutation checks, and asymptotic cost. In seven paired macOS trials using [the layout probe](../../tools/layout_comparison.rs), median time for 12,000 measures was **212.53 → 198.86 ms**, and median time for 12,000 arrangements was **75.58 → 74.66 ms**. Both digests stayed identical (`1705ca5216db82a5`, `1f94e5208106533f`). The 120-iteration construction medians were **171.03 → 172.55 ms**. These isolated measurements are not Q03. The private `z` size regressed in this step, but the ordinary builds and private opt-level 3 build all shrank. The separate ancestor-stack projection was reverted: median AT-SPI walkthrough allocation requests fell only **24,340 → 24,327**, requested bytes **9,531,102 → 9,525,824**, and the private ELFs grew by 1,664 bytes (`z`) and 704 bytes (opt-level 3).

The best measured private `z` control remains `target/gallery-size/combined-loader-shared-index-ax/gallery-blob-z` (SHA-256 `48551bee3b81d1770048e8b54287abe9b6588df404420c7f8d925e5dbdab4c1c`), **173,361 bytes** above the strict ceiling. The retained implementation's exact `z` ELF is `target/gallery-size/combined-loader-outlined-numeric-index/gallery-blob-z` (`ff204f7c3875a1d1449527982f72361dcda686a385f97253e2d8d84911396418`). Both Linux profiles preserve the same runtime imports and GLIBC `2.34`. The retained private ELF passed all 12 panels under native X11 and Wayland on Ubuntu 22.04, external editable text and stale Calendar action rejection, real Fcitx5 on both backends (Wayland at 150/120), deterministic replacement, Wayland clipboard/drop and GTK portal paths. All 13 Wayland traces passed: 44 acks, 194 submits, 168 releases, two pongs and two closes. The ordinary Linux release opened all 12 panels on both backends and passed its incumbent AX smoke; this does not close the incumbent Text/Component differences.

The same private ELF also returned the exact Unicode GTK Open/Save paths through its X11 parent, canceled with Escape, delivered the local GTK drop once and rejected the remote URI. The incomplete Wayland library control rejected Wayland startup without silently falling back, while all 12 X11 panels still opened. See `outlined-numeric-index-x11-services.log` and `outlined-numeric-index-loader-native.log`.

An early X11 run exited `no X11 display` before mapping. The shared fixture now verifies a client connection after reading `-displayfd`, before launching the test application; the identical private ELF then passed. Unit probes cover connection failure and timeout before success, deadline expiry, and early Xvfb exit. No product retry was added. The AppKit ELF still targets macOS 13 and mapped a window, but foreground parity is deferred. Clean macOS/Linux verification passed 157/165 all-feature library tests, strict Clippy, both 120-state offscreen raster oracles, and the independent staged Gallery grammar. The macOS opt-in Chinese font is exempt and measured **10,045,360** bytes. Logs: `target/gallery-size/{shared-index-ax,ax-ancestor-stack,outlined-numeric-index}-*`. The ordinary Q01G command still exits 1 on both tested targets; no backend was promoted.

## AppKit initial-window parity and shared wake posting

The opt-in shell now accepts the initial set of windows through the retained host instead of a Gallery-specific single frame. It verifies widget bindings before dimensions as the ordinary desktop runner does, reports the index of a zero-sized window, and does not show any initial window until the initial set has been prepared. One already-boxed app callback owns initial-window events; a window opened by `DesktopAccess` still has its own callback. Dialog completions use the originating frame and cannot queue another dialog from that completion. Preflight streams validated retained frames into native slots without allocating a second window list.

| arm64 complete `release` comparison | Raw bytes |
| --- | ---: |
| Core Text with incumbent window shell | 1,129,056 |
| AppKit single-window control from the same staged tree | 958,864 |
| AppKit initial-window support, inlined wake posting | 975,392 |
| AppKit initial-window support, one out-of-line wake routine | **958,880** |

The wake change saves **1,176 bytes of `__TEXT,__text`** and brings the link back under the preceding 16 KiB segment boundary; raw size falls **16,512 bytes** from the multi-window control. Both native text comparisons retain macOS 13.0 and their previous system imports. The exact full AppKit artifact `target/gallery-size/appkit-window-set-wake/appkit` (SHA-256 `e879b688de20d7a9c5f0afb7167152da2b534b05a136f8e46d98245a0ce9ec0e`) mapped a window. The independent [two-window fixture](../../tools/appkit_window_set_smoke.rs) mapped two top-levels under the same startup path. Neither result requires foreground access or establishes foreground parity. Unit tests pin empty/late-size failures, invalid-binding precedence, one initial callback across closed initial windows, dialog completion and an independent child callback. The host passed 153 targeted library tests, four AppKit example tests, five Core Text crate tests and strict Clippy. See `target/gallery-size/appkit-window-set-*.log`.

The unchanged normal feature set remains **2,664,496** bytes on macOS arm64 and **7,178,176** bytes on Linux x86-64 (+384 versus the last Linux build); both `--locked --release` gates fail. The exact ordinary Linux build mapped all 12 panels on both Ubuntu 22.04 backends and passed the incumbent AX smoke. Ordinary macOS still selects portable text, and the optional Chinese font variant remains **10,045,360** bytes. No gate was waived and nothing was promoted or packaged.

## Shared retained input dispatch in the ordinary runner

The winit handler now translates ordinary focus, pointer, wheel, and unhandled keyboard events to `Input` before a single shared dispatch. The IME, editor-key and shortcut paths keep their original priority and early returns. Resize, scale, and file events retain their native handling. The callback still runs after the originating event. No default feature, lockfile or platform backend changed.

| Complete `--locked --release` route | Before | Shared dispatch | Also share window lookup and loop errors (reverted) |
| --- | ---: | ---: | ---: |
| Default macOS arm64 | 2,664,496 | **2,664,496** | 2,664,496 |
| Default Linux x86-64 | 7,178,176 | **7,178,048** | 7,178,304 |
| Core Text with incumbent macOS window shell (experimental) | 1,129,056 | **1,129,056** | 1,129,056 |

The test that forced the entire event handler out of line left raw size unchanged on both targets and added 172 bytes of `__TEXT,__text` in the Core Text comparison, so it was also reverted. Neither ordinary build passes Q01G. Both the previous and retained Linux builds passed the new `tools/gallery_atspi_smoke.py --x11-wheel --table` check: real pointer motion, wheel-down hiding the first virtual row, wheel-up restoring its AT-SPI object path, and a native click selecting its original key. Accessible object wrappers can be recreated after scrolling; the check asserts the object path and underlying selection, not wrapper reuse.

The exact retained Linux artifact `target/gallery-size/window-event-common-dispatch/gallery-linux`, SHA-256 `ddc57491d148f5fa0dd30698c7f823945317c76f4a4c85d84af9018188525827`, opened all 12 panels on both Ubuntu 22.04 backends. External tests verified Calendar across a year boundary and stale action rejection after 12 reopenings, table and outline state, and search relations. Wayland passed bidirectional clipboard, GTK drop and the URI receive/finish/destroy trace. The native X11 test received the exact Unicode GTK filename once and no file for a remote URI, although the incumbent still acknowledged that remote transfer. The first GTK container lacked `libxkbcommon-x11-0`; the X11 test passed in the container with both GTK and that runtime. Its fixture now waits for Xvfb connectivity and surfaces startup stderr instead of just the exit code. These are nested checks, not T4. See `target/gallery-size/window-event-{common-dispatch,routed,outlined}` and `window-event-native*.log`.

The retained source passed **160 / 165** all-feature library tests, strict Clippy, the two 120-state raster oracles, and Intel macOS and Windows typechecks. The 128-byte Linux saving does not change the remaining size or platform-qualification work.

An ordinary relink with an lld map reproduced the exact tested SHA and raw size. The map attributes **1,215,842 named bytes** to the portable shaping, font and glyph crates (`harfrust`, `skrifa`, `zeno`, `read_fonts`, `cosmic_text`, `swash`, `fontdb`, `yazi`). It attributes **676,552 named bytes** to `zbus`, `zvariant`, and `accesskit_unix`, separately from the AccessKit model, and **342,752** to `winit`. These are live symbol attributions, not independently subtractable savings. See `target/gallery-size/window-event-common-dispatch/gallery-linux-attribution.json`.

## Separate GIO transport from the Linux native window owner

The prototype GIO transport no longer takes a `NativeWidgetFrame` or the shell's mailbox route. Its window receives an AccessKit action handler, a request for the initial snapshot, and a lazy `TreeUpdate` projection with focus/change state. The native shell still supplies these and owns its event loop. The action handler moves to AccessKit only when the first valid tree arrives; an inactive bus does not ask the platform to project a tree. Cache ordering, platform bounds, text deltas and retirement rules are unchanged. The staged branch/observer patches apply with GNU `patch --fuzz=0` to the same pins.

| Complete private dual-backend comparison | `z` bytes | Opt-level 3 bytes |
| --- | ---: | ---: |
| Matched pre-separation control | 1,174,096 | 1,504,704 |
| Separate window and transport inputs | 1,174,672 | 1,504,992 |

This costs 576/288 bytes in the two private builds; it is groundwork for comparing GIO with the incumbent window owner without substituting the retained UI. The GLIBC ceiling remains `2.34` and both import lists are unchanged. The exact private `z` ELF `target/gallery-size/gio-adapter-seam-candidate/gallery-blob-z` (SHA-256 `9db4a219b8589b8af3328db4e8224bac3b665cf37c059f8be654f448a7afcc01`) and its matched control each opened all 12 panels on both nested Ubuntu 22.04 backends and passed AT-SPI text, numeric, selection, geometry, relations and stale-window action checks. The so-tested candidate also passed X11/Wayland GTK Open/Save/Cancel, clipboard and drops, Fcitx5 XIM, native Wayland 150/120, and the deterministic replacement peer. Thirteen Wayland traces verified 26 windows, 44 acks, 195 submits, 169 releases, two pongs and two closes.

The stock private build passed 23 all-feature library tests and strict Clippy; the isolated patched build passed 20 fixture-free tests. This does not change the default dependency graph or qualify the GIO implementation for T4. See `target/gallery-size/gio-adapter-seam-*.log`.

## GIO with the ordinary winit window owner (staged Linux comparison)

The [staged comparison](../../tools/linux_native_shell/experiments/winit-gio/README.md) builds the ordinary public-API `examples/gallery.rs` under locked `release`. In the disposable candidate, GIO replaces the upstream Unix bus adapter, while winit, softbuffer, the CPU painter and the clipboard/file services stay in place. The bridge queues typed AX requests by native window ID on the same winit event loop. The candidate also projects the retained editor's committed text; it is not a transport-only change to the exported AX interfaces. Only the disposable graph and lock are changed, and all surviving registry pins are checked.

| Full Linux x86-64 Gallery, ordinary winit shell | Upstream AX transport | Staged GIO transport | Difference |
| --- | ---: | ---: | ---: |
| Ordinary portable text | 7,178,048 | **5,100,584** | −2,077,464 |
| Separate experimental Pango/Cairo text comparison | 5,299,760 | **3,220,192** | −2,079,568 |

The portable control reproduced the exact prior default SHA (`ddc57491d148f5fa0dd30698c7f823945317c76f4a4c85d84af9018188525827`). The checked portable candidate is `target/gallery-size/winit-gio-checked/candidate`, SHA-256 `586c5447d1986894467693d29d041656b84c2b8030bead7a522942775b3aa8ac`. Its highest GLIBC import remains `2.35`; it adds system GIO, GObject and GLib. The lock and link map contain no `zbus` or `accesskit_unix`. The Pango pair is a separate measurement with the existing native CPU text feature enabled on both sides; its candidate (SHA-256 `8db5df6b4c4c29cec53b865c9b5ed65f0d2d77a69c06756223085c85e0298dce`, GLIBC `2.34`) has no named portable glyph engine. This separates the two size factors; even their combination remains well above 1 MB with winit.

Both checked GIO text variants opened all 12 panels on both Ubuntu 22.04 backends and passed external editable-text, move/hit-test, table, outline and relation checks. With portable text, the candidate also rejected stale Calendar actions across 12 reopenings, restored native Home/Shift+End selection, and selected the same logical row after a mouse wheel round trip while rejecting the retired AT-SPI path. The ordinary control reproduced the missing X11 Text interface and invented Wayland Component screen origin; the checked candidate passed both stronger checks. Unicode GTK Open/Save/Cancel passed with X11 and Wayland parents, as did clipboard and drops. The nested Wayland portal fixture identifies native windows by process and title rather than requiring an optional `app_id`; it passed with both control and candidate. The staged Rust build passed 148 retained library tests, seven bridge tests and strict Clippy.

On the unpatched winit candidate, Fcitx5 did not acquire an active Pinyin context after either AX-requested focus or native pointer focus (`state='0', engine=''`), even with a bounded readiness check. The private native shell passed the same probes. Restoring focus to the replacement XIC for the already focused native window made pointer-driven composition pass, but the AX-driven cross-window case still inserted literal `hao ` instead of `好`. Resynchronizing the retained owner after the AX action alone did not help and was reverted. The second winit patch makes queued IME work wake the X11 loop and drains it even when focus changed in a user-event or redraw callback, without requiring a following native input event.

The resulting **5,101,448-byte** staged ELF in `target/gallery-size/winit-gio-xim-drain/candidate` (SHA-256 `d578bdf9cba8383848a715c3c1d3d0faf6dba3edbfc958530e38654ce2939c57`, GLIBC `2.35`) passed two runs each with AX and pointer focus: real Fcitx5 commit, one undo, cross-window isolation, and Escape cancel. That exact ELF also passed all 12 nested panels on both Linux backends and the stronger AT-SPI checks, including the retired virtual row path check. The two winit patches are disposable pin changes, not a change to incumbent IME. Dynamic reader deactivation/reconnection, more complete Text geometry, the rest of the IME matrix, physical qualification and Q02/Q03 remain open. See `target/gallery-size/winit-gio-{comparison,checked,pango}` and `winit-gio-*.log`.

The optional `tools/linux_native_xim_smoke.py --password-boundary` check passed with both the private native shell and the staged winit XIM drain build through both focus routes. It starts Search preedit, focuses Password and returns to Search; only the fresh `好` is committed and one undo clears it. It types nothing into Password and therefore does not prove native sensitive-input handling or that a password key never reaches an input method. A trial using `fcitx5-remote` state as a proxy for XIC detachment could not establish that, so this assertion is not part of the test.

## Shared default label painting call (ordinary release)

`TextPainter::line` now shares one out-of-line call for the default label layout across simple widget painters. There are no changes to layout, clipping, font resolution, or renderer. The locked default Linux x86-64 release shrank from **7,178,048 to 7,177,280 bytes** (−768, SHA-256 `69ae838178cb8d2b637005fef9955548f557b50e8cc41947f22a5345e48eb16b`); the macOS arm64 size is unchanged at **2,664,496 bytes**. Both rejected the strict threshold. The exact Linux variant passed all 12 panels on both nested backends with incumbent AX checks. All-feature library tests passed on macOS (160, fresh target) and Linux (165), as did strict all-target Clippy and the staged Gallery consumer grammar check. The portable 1080p and 4K offscreen checks produced the existing 120-state scalar oracle fingerprint `4a5a47d3d850b47c`; that is not a timing qualification. See `target/gallery-size/paint-line-shared/`.

## Shared native Linux chooser dispatch and virtual AX geometry

The experimental Linux `NativeDesktopHost` shares one retained chooser dispatch body between X11 and Wayland. The external shell still passes a one-shot callback and owns parent handles, focus restoration, and transport. The shared body leaves clipboard/drop capability tied to the backend's selection support and keeps dialog completion scoped to the initiating frame. The unit test sends a Unicode selection through both wrappers, including a Wayland frame without clipboard support, and verifies focus, a single completion and rejection of immediate dialog requeueing.

| Full Linux x86-64 native-shell diagnostic | `z` bytes | opt-level 3 bytes |
| --- | ---: | ---: |
| Matched control before sharing the chooser body | 1,175,376 | 1,505,440 |
| Shared chooser body only | 1,174,864 | 1,505,152 |
| Plus shared virtual AX projection and geometry | **1,173,872** | **1,503,264** |

The exact chooser comparison ELFs retained the same imports through GLIBC `2.34`. Both `z` ELFs opened all 12 panels on both nested backends and passed external AT-SPI checks, real GTK Portal Open/Save and Escape with X11 and Wayland parents, and Fcitx5 XIM plus the Search-to-Password composition boundary. See `target/gallery-size/native-shared-callback-{build,runtime}.log`.

Lists, tables, outlines, grids and scroll areas now share the same AX axis-range helper. Tables append virtual AX nodes into the final snapshot rather than growing a second node vector; tables and grids reuse one geometry calculation for container ranges and clipped children. Tests cover independent axes, the visible grid at fractional scale, row identity after sort, and a scene sibling after table children grow the snapshot vector. Seven alternating macOS trials of [the Gallery table projection probe](../../tools/ax_table_projection_comparison.rs), with isolated build targets, preserved node counts `[51, 27, 83]` and snapshot digest `ee9c173687935021`. In each 30,000-projection trial, allocation requests dropped **3,730,000 → 3,670,000**, and requested allocation bytes including reallocation dropped **1,156,390,000 → 921,110,000** (−20.3%). Median elapsed time was **142.71 → 132.85 ms** with counting enabled; this is not RSS, frame latency, or a Q03 result.

The locked ordinary Linux artifact is now **7,175,872 bytes** (−1,408 from the preceding default, SHA-256 `cb2309e539e5f5ef457cb26d6c6a56d7cdd2e3b17187e35d1dc80742b4ee0761`); arm64 macOS is still **2,664,496 bytes**. The combined private `z` ELF is SHA-256 `ac702ee723df7cf01a0fe9b6363efa53de2dc7fcdae5a83b20ab176b588699f0`. The comparison is under `target/gallery-size/native-ax-geometry/`. Neither ordinary build passes Q01G, and no private pins, profiles or backends were promoted.

The final default and private ELFs opened all 12 panels on nested X11 and native Wayland and passed the corresponding external AX checks. The private ELF also passed the Fcitx5 native Wayland 150/120 path, transient seat check, deterministic two-sided replacement and native XIM with same-window composition isolation. macOS passed 161 library tests; Linux passed 167. Strict all-target Clippy, the staged consumer grammar check, and compile-only x86-64 macOS and Windows checks passed. None of these substitute for physical desktop qualification.

## Same-source macOS runner comparison and AppKit close regression

The [independent consumer probe](../../tools/macos_appkit_runner/README.md) compiles the exact `examples/gallery.rs` and its panel source files through the same public model types and `run_desktop_windows` signature. In one branch the entry point uses the incumbent winit window owner; in the other branch a disposable facade routes that entry point to the existing AppKit shell. Both branches use Core Text, the same locked registry sources, ordinary `release`, and minos `13.0`. This is not a change to the library's backend selection.

| Full Gallery (matched consumer, stripped Mach-O) | winit + Core Text | AppKit + Core Text |
| --- | ---: | ---: |
| macOS arm64 | 1,145,584 | **975,392** |
| macOS x86-64 | 1,260,548 | **1,083,288** |

The AppKit maps contain no named winit, softbuffer, `accesskit_winit`, arboard, rfd, or portable glyph engine. The arm64 AppKit SHA-256 is `88328d11680efc0b00821f787a5fa4473236d651aaa5f9818025be2fa9b86f19`; the x86-64 SHA-256 is `bde3986fe47443cb55e691961f0b17ebc82f879f78831119badf4d4c833ad81e`. The arm64 pair passed typed startup-error precedence, construction of the 12 independent panels, strict Clippy and native mapping of the hub and the separate two-window probe. The x86-64 pair was cross-linked and mapped under Rosetta, not executed on native Intel hardware. The AppKit runner now propagates `SceneAppError` directly, including main-thread rejection.

A separate timer-driven AppKit probe retained the first NSView through `NSWindow.close` and queried its actual in-process `accessibilityChildren`. The negative control exposed one AX child before and **one after** close (`Some((1, 1))`). The fixed native adapter stops queries, actions and notifications at `windowWillClose`, even if AppKit still retains the view. The regression verified live AX before closing, none afterward, a surviving second window, and normal return after closing the last window. This does not establish external AX activation or fix foreground Calendar discovery on the locked console.

The real locked arm64 default measurement remained **2,664,496 bytes** and exited 1; zh-Hans remained separate at **10,045,360 bytes**. See `target/gallery-size/appkit-exact-consumer-ax-close{,-intel}` and `appkit-exact-default-gate.json`. Neither facade build counts toward Q01G; the x86-64 candidate is also above the raw threshold. Foreground IME, AX, T4 and Q03 remain unqualified.

### AppKit projected UTF-16 candidate geometry

The small AppKit runner now implements the first logical line fragment for `NSTextInputClient.firstRectForCharacterRange:actualRange:`. It queries the same retained layout used for painting, supports a zero-width insertion point, translates physical pixels to screen coordinates, and rejects invalid UTF-16 ranges rather than returning an unrelated caret. The opt-in zh-Hans route queries its portable shaping runs instead. Password, modal and logically closed views do not return document geometry; an editor that opts out of context only supplies the unattributed caret anchor.

A native selector probe on a hidden NSView passed for both Core Text and portable zh-Hans, and failed with the previous caret-only selector. Pure tests cover soft and hard line breaks, mixed-direction extents, preedit projection and Unicode validation. All 39 initial pixel/AX frames match the saved control (`9d313f20eb1939110ab4db429ba277605d806dba3a1132e8a42edb1585782d56`). The same-source candidate remains **975,392 bytes** on arm64 (SHA-256 `fb4231617012cc2032c0c924e6e2f7acb8ed0cdc530d6e5a4c1d1d634c234ed1`) and is **1,083,288 bytes** on x86-64 (+4,104, cross-linked). Both still target macOS 13.0. The real arm64 default gate still exits 1 at **2,664,496 bytes**; `pixel-font-zh-hans` is reported separately at **10,028,848 bytes**. See `target/gallery-size/appkit-first-rect/`. This change is not a foreground IME, real-engine reconversion, or default-backend qualification.

### AppKit committed AX value editing

The same-source AppKit candidate now advertises `SetValue` on non-password text fields when no native composition is active. It shares the retained whole-value transaction with the private Linux adapter. Requests during composition, against passwords, or with an oversized value do not mutate the editor; the committed value remains readable during composing. Valid changes produce one `TextChanged` and one undo unit. The AppKit range and selection AX APIs are not advertised by this change.

The hidden native `NSView` probe used real Cocoa `accessibilityValue`, `isAccessibilitySelectorAllowed:`, and `setAccessibilityValue:` methods. It passed on Core Text and portable zh-Hans, including provisional text, modal and password guards, and rejected a control without the setter advertisement. Thirty-nine initial frames kept their pixel fingerprints and AX node counts; only AX metadata in the two editor panels changed. The complete AppKit `release` comparison remains **975,392 bytes** on arm64 (SHA-256 `26226ac9e3a2603b2d34cf1a2bb806162f80546b44308934d2523db6b460c141`) and **1,083,288 bytes** on x86-64. This is in-process Cocoa verification with the console locked, not VoiceOver, Calendar discovery, or foreground qualification.

The Linux helper extraction preserved the existing logical-run policy. The complete private ELF measured **1,168,688 bytes** `z` (−480 versus the prior INCR candidate, SHA-256 `5c5147e567d108a81493296eb914b0c539d7e00a2c56a2b2a8692836ee04fd9a`) and **1,494,968 bytes** opt-level 3. The exact `z` ELF passed both nested 12-panel routes, external AT-SPI Unicode editing and password isolation, and incremental XDND. Both locked default size gates were rerun and still exit 1 at **2,664,496 bytes** on macOS arm64 and **7,175,360 bytes** on Linux. See `target/gallery-size/appkit-ax-value/`; no backend or dependency override was promoted.

## Packed alpha arithmetic on the ordinary CPU renderer

`src/raster.rs` uses independent 16-bit lanes to scale two byte channels per multiplication, shared by straight-to-premultiplied conversion and source-over. Whole-word addition is exact because each premultiplied output channel is bounded by the output alpha; it cannot carry into its neighbor. Transparent and opaque source fast paths, sampling, clipped bounds, native word layout and painter semantics are unchanged. Tests exhaustively checked every byte × coverage product and every source/destination alpha pair against scalar rounding.

Nine interleaved [offscreen comparisons](../../tools/raster_pairs_comparison.rs) per mode used the same clipped buffer, varying alpha, sampling and 160 operations in independent release builds. The fill and nearest-blit digests were identical across variants and architectures (`ae74eb30e4433d8b` and `904a53cf0c63a136`).

| Matched local median | Scalar control | Packed final |
| --- | ---: | ---: |
| arm64 fill | 44.36 ms | 20.42 ms |
| arm64 nearest blit | 224.33 ms | 145.98 ms |
| x86-64 under Rosetta, fill | 79.28 ms | 16.61 ms |
| x86-64 under Rosetta, nearest blit | 240.15 ms | 166.50 ms |

These are local kernel timings, not native Intel or Q03 results. Both the portable and Core Text 1080p/4K scalar oracles verified all 120 states with unchanged fingerprint `4a5a47d3d850b47c`. macOS passed 163 library tests and Linux passed 169; strict all-target Clippy and Windows compile-only passed. The exact ordinary and private Linux ELFs opened all 12 panels on nested X11 and Wayland with external AX checks. The checked AppKit arm64 candidate passed the same-source preflight, mapping and native AX close probe.

| Full locked Gallery artifact | Previous raw bytes | Packed raw bytes |
| --- | ---: | ---: |
| Ordinary macOS arm64 | 2,664,496 | 2,664,496 |
| Ordinary Linux x86-64 | 7,175,872 | 7,175,360 |
| Same-source staged AppKit arm64 | 975,392 | 975,392 |
| Same-source staged AppKit x86-64 | 1,083,288 | 1,079,192 |
| Private Linux `z` | 1,173,872 | 1,174,064 |
| Private Linux opt-level 3 | 1,503,264 | 1,501,504 |

On the staged Intel artifact, source-over alone reduced `__text` from 954,304 to 953,104 bytes. Reusing the packed scaling for straight color reduced it again to 952,608 with the same raw total and similar timings. Intel assemblies are cross-links; no defaults, compiler profiles or target floors changed. See `target/gallery-size/raster-pairs-compare/paired.log`, `raster-packed-final/`, and `raster-premul-appkit-x86_64/`. Both ordinary size reports rejected Q01G.

The separate locked-console 1080p passive Core Text run used the real winit/AppKit presentation path and the same raster inputs. A serial control/candidate pair measured **52.23 → 52.10** valid submissions/s, **3.224 → 2.948 ms** raster P95, and **51.564 → 52.681 ms** ready-to-submit-return P95. This is not evidence of an end-to-end improvement or qualification. Earlier interleaved passive runs overlapped compilation and are retained for reproduction, not used for the serial comparison. See `raster-packed-final/passive/clean-{control,candidate}`.

### Rejected staged selector-table variants

Two throwaway `accesskit_macos` 0.27.3 copies replaced its 54 selector comparisons without cutting any roles or actions. A lazy table of interned selectors reduced Intel text by 1,520 bytes but grew the raw Mach-O by **4,096 bytes**. A NUL-terminated-byte lookup using entries grouped by length avoided the pointer table. It saved **3,984 text bytes** but only **16 raw bytes** on Intel and no raw bytes on arm64; the stage did not change deployment settings or unrelated pins. Unit checks covered all names plus unknown variants. The byte lookup exactly matched all **5,280 predicate decisions** (54 real selectors plus one unknown on 96 nodes) against the incumbent native AX adapter over five real Gallery snapshots, and passed the AppKit close probe. Neither patch was adopted: the raw gain does not justify an extra dependency variant. See `target/gallery-size/appkit-selector-{table,bytes,inventory}/`.

## Shared native frame preparation before confirmation

`NativeWidgetFrame::submit` now calls one out-of-line preparation path for layout, damage clipping, retained painting and final pixel conversion. Only the thin native-send callback stays generic. The prepared frame borrows its exact surface words and damage plan; on submission error the plan is dropped without confirmation and damage remains pending. The new regression checks a wholly clipped expose, a failed submit, then a resize that must repaint the entire new surface and return to zero idle presents. The existing failed-submit pixel retry test still passes.

| Full locked Gallery | Previous raw bytes | Shared preparation |
| --- | ---: | ---: |
| Ordinary macOS arm64 | 2,664,496 | 2,664,496 |
| Ordinary Linux x86-64 | 7,175,360 | 7,175,360 |
| Private Linux `z` | 1,174,064 | **1,172,176** |
| Private Linux opt-level 3 | 1,501,504 | **1,500,864** |
| Same-source staged AppKit arm64 | 975,392 | 975,392 |
| Same-source staged AppKit x86-64 | 1,079,192 | 1,079,184 |

The Linux map has one `prepare_submit` implementation for X11 and Wayland. The exact private `z` SHA-256 `e8065499d0cf2d255a072f57f602bde3ffa886514cdcfa83d1a17454107a89e0` and the ordinary ELF both opened all 12 panels on both nested backends and passed the corresponding external AX checks. The private artifact passed native-parent GTK Open/Save/Cancel on both backends and X11 Fcitx5 including the same-window Password boundary. Twelve Wayland protocol logs verified 24 windows, 60 acks, 156 submits and 132 releases. The exact arm64 AppKit build passed typed preflight, mapping and the AX close regression. The [initial projection probe](../../tools/gallery_initial_projection.rs) matched native frame pixels and AX snapshots for the hub and all 12 panels at 1×, 1.25× and 2×; macOS passed 164 library tests, Linux 170, and strict Clippy passed. See `target/gallery-size/native-submit-seam/`. These are headless correctness results, not platform or latency qualification.

Seven alternating runs of the same offscreen probe took median **60.03 → 60.66 ms** for 39 first frames and AX snapshots (including process launch), with identical output. This is a local startup check, not a Q03 throughput or latency measurement.

### Native retained frames paint in place inside damage

`NativeWidgetFrame` now uses one owned word buffer on both native experiments. A damaged area is cleared, painted as premultiplied RGBA, and flattened in place; the canvas itself clips all raster operations to that area. Already-flattened words outside damage and stride padding remain untouched. A failed send still cannot confirm the damage journal, and a repeated translucent expose matches a fresh full render. The Wayland SHM buffers, busy/release rules and age repairs are unchanged.

With the same complete private Linux Gallery and staged pins on both sides, `z` shrank **1,166,608 → 1,165,168 bytes** and opt-level 3 shrank **1,484,568 → 1,483,160 bytes**. The exact `z` ELF SHA-256 is `e97bb3246fab9857f36f372ee8c337249cf8739592198721bff67ed5a0413db3`; its needed libraries and GLIBC 2.34 imports were unchanged. Both Linux builds matched all 39 initial pixel/AX projections. The patched ELF passed the nested X11 and Wayland panel sweeps and external AX, bounded incremental XDND, non-root GTK portal Open/Save/Cancel with native parents, and native Fcitx5 plus the Wayland 150/120 and deterministic replacement checks. The 13 traces checked 26 windows, 68 acks, 195 submits, 169 releases, two pongs and two closes. The AppKit same-source sizes remain **975,392 / 1,083,288 bytes** for arm64 / x86-64, and the arm64 lifecycle fixture passed.

The [offscreen repaint comparison](../../tools/native_frame_repaint_comparison.rs) exercises three real Gallery panels, at 1.25×, either repainting the full frame or repeatedly exposing a 220×120 rectangle. All hashes matched, including untouched areas. The table uses nine alternating trials of 25 paints per panel, summing the three panel timings; peak RSS is the median child `wait4` result in the Linux amd64 guest, not physical-desktop Q03.

| Extent and repaint | Time before → after | Peak RSS before → after |
| --- | ---: | ---: |
| 1080p full | 132.28 → 127.12 ms | 35,608 → 27,656 KiB |
| 1080p clip | 2.09 → 2.13 ms | 35,656 → 27,560 KiB |
| 4K full | 535.92 → 521.56 ms | 84,200 → 51,840 KiB |
| 4K clip | 2.04 → 1.86 ms | 84,128 → 51,760 KiB |

See `target/gallery-size/native-in-place-xrgb/`. The official locked Gallery remains **2,664,496 bytes** on macOS arm64 and **7,169,344 bytes** on Linux x86-64; both still fail Q01G. No experimental shell, dependency patch or profile has been selected for the default.

## Isolated sharing of cold Gallery constructors

A disposable source-only experiment put the duplicated empty scene setup and window assembly for all 13 Gallery factories, and 14 equivalent node insertions, behind common Rust functions. It retained each panel implementation, used the same public PixelUI API, and did not change the profile or dependency pins. The 39 initial pixel/AX snapshots were byte-identical in the paired probe (listing SHA-256 `9d313f20eb1939110ab4db429ba277605d806dba3a1132e8a42edb1585782d56`). Seven warm trials of 120 complete Gallery constructions had local medians **161.27 → 162.26 ms**; this is not runtime performance qualification.

The staged Intel AppKit artifact moved **1,079,192 → 1,070,992 bytes**, and a staged ordinary Linux release moved **7,175,360 → 7,170,112 bytes** (SHA-256 `c7789b3cf826a9626c28489174fe851c9145e64b1d06c7a402da502a4d28143f`). Both arm64 builds' raw sizes were unchanged. The Linux prototype opened all 12 panels on nested X11 and Wayland and passed the incumbent AT-SPI probes. The Mac builds mapped the hub on arm64 and on x86-64 under Rosetta. The prototype was not adopted as written because it only worked with the combined example. See `target/gallery-size/gallery-shared-factory/` for that comparison.

### Shared factories in the ordinary Gallery and standalone examples

All 12 panel implementations now live in `examples/panels/`, with one ordinary Rust construction helper for the common empty scene, node insertion, and measured window assembly. Cargo example names and the `widgets`-only standalone routes are unchanged. The hub and the individual entry points import the same implementation. `tools/gallery_source.py` inlines each module and the helper once for a one-file consumer. The existing panel grammar rules (including zoom, Unicode filename, title and negative API probes) remain in place; the checker compiles the Gallery and all 12 single-file panel consumers independently of the examples directory.

| Complete stripped Gallery | Before | After |
| --- | ---: | ---: |
| Ordinary macOS arm64, locked release | 2,664,496 | 2,647,984 |
| Ordinary Linux x86-64, locked release | 7,169,344 | 7,164,096 |
| Same-source AppKit arm64 | 975,392 | 975,392 |
| Same-source AppKit x86-64 | 1,083,288 | 1,075,096 |
| Private Linux `z` with the same staged pins | 1,165,168 | 1,163,856 |
| Private Linux opt-level 3 with the same staged pins | 1,483,160 | 1,477,944 |

The before/after projection probes used separate Cargo targets: all 39 initial pixel/AX rows matched (SHA-256 `22054c53b068d8c67e14b1402f0287ad9461f681eccc2ad361157d3e101b5524`). Twelve alternating construction runs of 120 complete sets per trial measured **161.85 → 162.05 ms** median, not native startup latency. Further forced outlining of scene insert, widget bind and layout measure gave no arm64 raw gain in a separate trial and was not adopted.

The ordinary Linux ELF SHA-256 `9bdc7be4207ac63468f03037eb1f209742a65f066779532b8402dc53297523be` opened all panels on nested X11 and Wayland and passed the incumbent external calendar, table, outline and relation probes. Private Linux ELF SHA-256 `a7d40a8fd4dc39ef802d74713eae4158e4b4db1e411a07abeabce376726f246d` also passed editable AX, incremental XDND, native-parent Unicode dialogs, and X11 Fcitx5. The X11 fixture now waits for the exact previous chooser to unmap, not just the D-Bus response, before clicking the panel again; three native-pointer reruns passed including Cancel. The arm64 AppKit lifecycle fixture passed and the x86-64 hub mapped under Rosetta. Strict all-target Clippy and the Windows Gallery cross-target check passed.

Both official defaults still **fail Q01G**; no backend, dependency pin, profile or acceptance criterion was changed. The separately reported macOS zh-Hans artifact is **10,028,848 bytes**. See `target/gallery-size/standalone-panel-factories/` for the matched comparisons, gate results and nested runtime logs.

## Private Linux runner accepts multiple initial windows

The experimental X11 and Wayland shell now accept the public runner's initial window set and callback signature. The complete set is validated in the same order as the public runner: widget bindings, then window sizes. Initial windows share one callback; a requested child owns only its scoped callback. The separate `pixelui-linux-runner-lifecycle` consumer proved both native routes via external AT-SPI: activate A, close A, activate B and observe the shared counter advance, close B, activate its surviving child and observe the scoped counter, then close the child and observe the runner return. The retained preflight and dispatch tests passed on Linux and macOS; the private Linux shell passed its 23 library tests and strict Clippy.

With the existing private profile and staged pins, the full Linux Gallery measured **1,173,648 bytes** at `z` (+1,472) and **1,502,208 bytes** at opt-level 3 (+1,344). The `z` ELF (SHA-256 `c642e8a58560db766f18e0297880871e0b0f4b33a8e89e275983b48bea7fcb5e`, GLIBC 2.34 import floor) opened all panels on X11 and Wayland, passed external AT-SPI, both GTK portal parent routes with Unicode Open/Save/Cancel, and X11 Fcitx5 commit/undo/cancel and the Search-to-Password composition boundary. Wayland verification observed 24 windows, 60 acks, 158 submits and 134 releases in 12 traces. These nested and headless tests do not substitute for physical desktop checks.

The unmodified default runner still measures **2,664,496 bytes** on macOS arm64 and **7,175,360 bytes** on Linux x86-64; both locked release gates exited 1. The separately reported macOS zh-Hans artifact is **10,028,848 bytes**. See `target/gallery-size/linux-runner-startup/` for the raw size reports and runtime logs. No backend was promoted.

## Defer presentation state until a scoped window is attached

`DesktopAccess::open_window` now queues the checked public `WidgetWindow` and its scoped callback, not a partially initialized widget presenter. It still rejects an occupied queue, zero size and a dead widget binding synchronously in that order. Only the runner materializes presentation state after the callback is done; the ordinary runner shares that constructor between initial windows and children. On arm64 macOS `PendingWindow` shrank **3,112 → 1,288 bytes** without changing the size of a live panel, or initializing a font painter earlier.

Before/after ordinary runner fixtures exercised both native X11 and Wayland through external AT-SPI: close A, interact with B using the same initial handler, close B, then invoke the child's scoped handler and let the runner return on its close. The root unit test also checks a removed widget binding, one-shot queuing and the retained first handler. The exact ordinary Linux Gallery (`576fb470e5aaa298746b37f228bc9239e482872d65666f19909ea04f3d4fe4c2`) opened all 12 panels on both nested backends and passed the incumbent calendar/table/outline/relations and X11 GTK portal path checks. Arm64 AppKit still maps and passes its in-process AX/IME geometry and close fixtures. These are not a physical-desktop qualification.

The independent [lifecycle fixture builder](../../tools/stage_desktop_runner_lifecycle.py) changes only the runner import in the shared scenario, preserves the normal release profile, and checks the resolved pins after pruning unused dependencies. Its own locked release passed the same close and callback tests on both nested backends. For example, on an X11 test host with the toolkit described in the Linux smoke setup:

```sh
python3 tools/stage_desktop_runner_lifecycle.py target/runner-lifecycle-winit
cargo build --locked --release --manifest-path target/runner-lifecycle-winit/Cargo.toml
dbus-run-session -- python3 tools/linux_runner_lifecycle_smoke.py \
  target/runner-lifecycle-winit/target/release/pixelui-desktop-lifecycle-fixture x11
```

| Complete Gallery, matched flags | Before | With deferred child presentation |
| --- | ---: | ---: |
| Ordinary macOS arm64 `--locked --release` | 2,647,984 | 2,647,984 |
| Ordinary Linux x86-64 `--locked --release` | 7,164,096 | 7,162,816 |
| Private Linux `z` | 1,163,856 | 1,162,800 |
| Private Linux opt-level 3 | 1,477,944 | 1,477,304 |
| Same-source AppKit arm64 | 975,392 | 975,392 |

The private `z` ELF (`753da0e29858d2df1e214d0a367b2f44962c9507ab310c11ec3b844d08be4c4a`) passed the stronger external AT-SPI tests and 12-panel sweep on both nested backends. Twelve Wayland traces checked 24 windows, 60 acks, 159 submits and 135 releases.

Two separate unadopted experiments shared lazy painter initialization without changing storage, or put the painter in a lazy heap slot. The shared call did not reduce ordinary raw size. The heap slot reduced the arm64 live-panel struct from 3,568 to 1,888 bytes but still allocates a 1,688-byte painter on first use and adds indirection. It saved 768 Linux executable bytes and no arm64 raw bytes; that trade-off was not taken. Both formal default gates still fail, and macOS zh-Hans remains **10,028,848 bytes**. Logs and artifact hashes: `target/gallery-size/shared-desktop-delivery/`.

## Shared fixed-version Wayland bindings

The compact request path now shares encoding and validation for the compositor, SHM, xdg shell and text-input-v3 manager binds. The tests preserve first matching global selection and missing-versus-too-old errors. Shell ping stays on the shell queue; the probe uses mandatory XRGB8888 and did not use the additional SHM format announcements. The seat, output, and clipboard/drop discovery paths were not changed.

With identical private profiles and staged pins, the full dual-backend Gallery fell from **1,173,648 to 1,167,568 bytes** at `z` (−6,080), and from **1,502,208 to 1,493,600 bytes** at opt-level 3 (−8,608). Imports and the GLIBC 2.34 import floor matched. The exact `z` ELF, SHA-256 `8f495438df75d528fdfd51c1b422a2948cff24feb0ee2474c2079522ccdd1421`, passed the 12-panel X11 and Wayland sweeps, external AX, Wayland GTK Unicode Open/Save/Cancel, real Fcitx5 at 150/120 with a single registry and transient seat, and deterministic two-sided UTF-8 replacement. Thirteen Wayland traces showed 26 windows, 68 acks, 194 submits, 168 releases, two pongs and two closes. The shell passed 24 tests and strict Clippy. See `target/gallery-size/linux-runner-fixed-bind/`; neither private build counts toward Q01G.

### Shared Xlib reads and bounded incremental XDND

The private X11 shell shares one Xlib property reader between XDND and the clipboard thread. It preserves the requested atom, protocol-byte limit, format-32 expansion to native longs, Xlib allocation lifetime and delete-on-read behavior. An Xvfb-backed unit test covers exact/partial replies, type mismatch, width and empty-property cleanup. The reader-only paired build measured **1,167,536 bytes** `z` (−32) and **1,493,024** opt-level 3 (−576).

For incremental drops, the X11 shell now uses the same unmapped requestor constructor as the clipboard worker. Each drop owns its requestor and one 250 ms deadline; the event loop can service other native work between chunks. The sink rechecks the selection owner, caps the entire payload at 1 MiB and delivers only after the INCR terminator. A separate python-xlib peer delivered the exact Unicode filename, rejected oversized hints/streams, wrong chunk type, ownership changes and timeout, then verified that a late reply on the retired requestor did not affect the next drop. The reader-only artifact failed the new requestor-isolation assertion. Real GTK XDND separately delivered one local file and rejected a remote URI. Proxy owners and hover are not implemented by this adapter.

The full private candidate with recovery and INCR measured **1,169,168 bytes** `z` (+1,632 from the reader-only build) and **1,494,968** opt-level 3 (+1,944). The exact `z` ELF (SHA-256 `83686f44d0a59a2fa1ec1c73ac14df2a2eb031d0914a47b4525bdb6d846be447`, GLIBC 2.34 imports) passed both nested 12-panel backends, external AT-SPI, native GTK XDND, X11 portal and Fcitx5 checks. The independent clipboard worker passed both INCR directions, `MULTIPLE`/`TIMESTAMP`, abandoned peers, limits and Latin-1 fallback. See `target/gallery-size/x11-property-seam/` and `target/gallery-size/x11-xdnd-incr/`. The default gates were rerun and still fail; no backend was promoted.

## Shared Wayland leaf shell event queue

The isolated `PIXELUI_LOADER_LEAF_EVENTS=1` path uses one `wayland-client` queue callback for `xdg_wm_base`, `xdg_surface`, `xdg_toplevel`, and `wl_surface`. The shell receives the backend's original object IDs, opcodes and arguments, keeping ping/configure serials and output membership. A stale close does not run against another window. The backend may supply an inert null ID for a retired output; the decoder preserves that typed-path behavior while rejecting a wrong non-null interface. Interfaces that create objects through events cannot register leaf callbacks. Buffer releases, registry discovery, input, text-input, and the separate transfer queue still use their original routes.

| Complete private dual-backend Gallery | Control | Shared leaf receive |
| --- | ---: | ---: |
| `z` | 1,162,800 | 1,156,400 |
| Opt-level 3 | 1,477,304 | 1,470,776 |

The matched `z` link maps name **17 → 13** typed `queue_callback` instances (**35,470 → 29,340** named bytes). This attribution is not an additional saving to subtract from the artifact. System library imports and GLIBC `2.34` symbol requirements match. The final ELF SHA-256 is `c804f02baf02214bf72baec844b1418ce2c9bf08e2a732b7bedbae06a8f1dfa4`.

The fully combined staged shell passed **25** tests; the minimal leaf-plus-stock-descriptor configuration passed **22** (one existing Xvfb-dependent test was ignored in each). The new queue test mixes typed and leaf messages on the same frozen queue, then checks FIFO dispatch and one wake on thaw. Decoder checks cover malformed shapes, signed configure sizes, exact serials, an inert output, and rejection of child-creating interfaces. The exact final ELF passed both 12-panel nested backends with external AT-SPI, incremental XDND, both native GTK portal parents, X11 Fcitx5, Wayland native 150/120 anchoring, and deterministic surrounding replacement. Both nested routes also ran on Ubuntu 22.04/glibc 2.35. Thirteen Wayland traces checked 26 windows, 68 acks, 194 submits, 168 releases, two pongs and two closes. See `target/gallery-size/wayland-leaf-queue/`.

Nothing in the default runner or its lockfile changed. The official locked release checks remain **2,647,984 bytes** on macOS arm64 and **7,162,816 bytes** on Linux x86-64; both fail Q01G. The private `z` candidate is still **156,401 bytes** above the largest eligible artifact and is not a passing default or a physical desktop qualification.

## Shared Wayland pointer and keyboard events

The staged `PIXELUI_LOADER_LEAF_SEAT_EVENTS=1|ids` variants reuse the same shell event queue for `wl_pointer` and `wl_keyboard` and decode through `SeatWire`. Both avoid reconstructing the sender proxy. `ids` additionally compares generation-aware surface IDs instead of reconstructing the focus target proxy. Text-input and transfers keep their original routes. Each staged variant passed 26 library tests (one existing Xvfb-dependent test ignored); these check keyboard FD ownership and wrong senders, and `ids` also checks stale keymap cleanup after keyboard replacement.

Running a real wheel-and-click table test first failed on the previous typed input control as well as the leaf candidate. The row selected on pointer-down, but processing its quiet release in the same native batch overwrote the pending widget message with `None`. A retained regression test reproduced exactly that failure. The production dispatch now leaves the pending message intact when a focused input produces no message. The corrected typed control, `ids` candidate, and locked default Linux build all scrolled away from row zero, restored it and selected it with a native click, verified by the Gallery's public status and external AT-SPI. No pointer or keyboard protocol workaround was needed for the fix.

| Complete private dual-backend Gallery (with the fix) | Typed seat control | Leaf seat with IDs |
| --- | ---: | ---: |
| `z` | 1,156,464 | 1,154,480 |
| Opt-level 3 | 1,470,104 | 1,465,368 |

The exact `ids` `z` ELF (`a774a769e593b610984500f288bfd5bd33ce84e11e51f8252a953a25536fbb72`) kept the same shared-library imports and GLIBC 2.34 maximum symbol requirement. It passed nested X11/Wayland panels, external AX, incremental XDND, both GTK portal parents and exact Unicode clipboard exchange with independent Wayland clients. It repeated the nested panel and Wayland pointer checks on Ubuntu 22.04/glibc 2.35. A combined service run had an XIM Password pointer-focus timeout; separate typed and `ids` reruns both passed Fcitx5 commit/undo/Escape and Search-to-Password focus isolation. They did not type sensitive keys. Native Wayland 150/120 Fcitx5 and the deterministic surrounding replacement peer also passed. Thirteen Wayland traces had 26 windows, 68 acks, 209 submits, 182 releases, two pongs and two closes. No physical desktop qualification is claimed.

The fix passed 162 retained tests each on arm64 macOS and Linux x86-64, macOS strict Clippy and Windows Gallery type-check. Default locked releases measure **2,647,984 bytes** on macOS arm64, **3,002,296 bytes** on macOS x86-64 (cross-build), and **7,162,944 bytes** on Linux x86-64; the optional zh-Hans build is **10,028,848 bytes** on arm64. All three measured default gates fail. The staged seat variant is not a default build and remains 154,481 bytes above the largest eligible size. Artifacts and logs: `target/gallery-size/wayland-leaf-seat/`.

## Default softbuffer XRGB cache comparison

The ordinary runner usually keeps a premultiplied CPU image and flattens it when copying a damage or buffer-age repair into softbuffer. An isolated source comparison kept native XRGB words in that same allocation instead: damage was temporarily cleared and painted as premultiplied pixels, then flattened in place. Only that area was a blend destination. A second variant fused flattening and copying when the buffer needed exactly the current scene change. Neither variant changed the AppKit age-zero direct renderer, submit ordering, profile, dependency pins, or Gallery panels.

The translucent two-buffer regression matched a fresh full raster through age-zero, age-one, age-two, unconfirmed and no-change transitions. The ordinary flat candidate also passed Xvfb and nested Weston 12-panel checks, the native table wheel/click check, and the 120-state offscreen scalar oracle at 1080p and 4K (fixture `4a5a47d3d850b47c`). The fused version matched the same age-repair regression. In nine rotated offscreen trials per case, median conversion-and-copy milliseconds per frame were:

| Case | Premultiplied | XRGB cache | XRGB with fused write |
| --- | ---: | ---: | ---: |
| 1080p full paint and repair | 3.723 | 4.277 | 3.796 |
| 1080p clipped paint, full repair | 2.642 | 0.260 | 0.249 |
| 4K full paint and repair | 14.489 | 16.720 | 14.783 |
| 4K clipped paint, full repair | 10.460 | 0.744 | 0.740 |
| 4K expose without paint | 10.418 | 0.653 | 0.639 |

These synthetic translucent frames isolate conversion cost; they are not native latency or Q03 results. The flat path saved no raw bytes (arm64 **2,647,984**, Linux **7,162,944**). The fused path brought full-frame cost close to the control, but the locked Linux binary grew to **7,163,712** bytes (+768). Neither variant was adopted for the size gate. The source snapshots, exact binaries, traces, test and size logs are under `target/gallery-size/default-xrgb-cache/`.

## Shared ordinary desktop submit

The ordinary runner now shares the `present_with_damage` call for a repaired region and an unchanged-buffer resubmit. For the pinned softbuffer 0.4.8, X11, Wayland and Win32 implement `present()` by forwarding a full-size rectangle, and the Core Graphics backend ignores damage. Thus the no-repair case passes a full-size rectangle on those targets but still performs no CPU repair. Other targets keep the existing call. Zero-size handling, buffer-age history, raster format, and confirmation after successful submit are unchanged.

`tools/gallery_x11_smoke.py --check-expose` overwrites a region on its own Gallery hub in a disposable Xvfb, requests an actual X server `Expose`, and checks restoration against the original bytes. Both the control and the exact updated Linux artifact restored the same region on four events and opened all 12 panels. The updated artifact also passed the native Wayland panel sweep, wheel/pointer selection through external AT-SPI, and spinner idle check. The retained suites passed 165 tests on macOS arm64 and 171 on Linux x86-64 (different feature sets); macOS strict Clippy, Windows type-check, and the standalone grammar consumers passed.

With the unchanged locked release profile, Linux x86-64 fell from **7,162,944 to 7,162,176 bytes**. macOS stayed at **2,647,984 bytes** on arm64 and **3,002,296 bytes** on x86-64; their hubs mapped on arm64 and under Rosetta respectively. A Windows x86-64 cross-link against the cached MSVC SDK measured **2,946,560 bytes**; this is not a native Windows run. None pass Q01G. See `target/gallery-size/shared-default-submit/` for exact hashes, build records and runtime logs.

## X11 private key routing and shared editor commands

The private X11 runner now bypasses both XIM key entry points on the focused Password field and uses XKB plus the retained local editor. The earlier compact `z` ELF admitted six calls to `XFilterEvent` during three synthetic Password keystrokes; the repaired ELF made none and restored the mask after local Backspace. This candidate traded size for required parity: **1,154,480 → 1,155,408 bytes**. It passed both nested backends, the real GTK portal parents, fractional Wayland Fcitx5, deterministic surrounding replacement, and 26 staged shell tests (one existing Xvfb-dependent test ignored). See [the scoped proof and limitations](S4.md#native-x11-xim-on-the-actual-gallery) and `target/gallery-size/native-xim-password/`.

The ordinary winit runner, private AppKit runner and local private X11 editor now share normalized editor-command handling. The key-isolated control failed the new native Ctrl+A assertion; the shared implementation passed it without routing shortcuts through XIM, exporting password text, or retaining password undo history. Actual default Linux X11 before/after fixtures passed Search undo/redo and Password selection/no-history; the updated default also passed the 12-panel nested X11/Wayland sweeps. Staged AppKit remained **975,392 bytes** and passed hidden Cocoa value, text geometry and native close fixtures. The private dual-backend `z` ELF is **1,155,120 bytes** (SHA-256 `148f995793c860453496c57c93d267b92d156f95353ea1285b7cb9b594b4eee9`), not an eligible default build.

With the same locked release profile, the ordinary Linux x86-64 artifact fell **7,162,176 → 7,161,664 bytes**. The Windows x86-64 MSVC cross-link fell **2,946,560 → 2,946,048 bytes**. macOS arm64 stayed at **2,647,984 bytes**; the Intel cross-build grew **3,002,296 → 3,002,304 bytes**. None pass Q01G; no backend or profile was promoted. See `target/gallery-size/shared-editor-commands/` for exact artifacts and logs.

## macOS Objective-C binding consolidation comparison

The pinned macOS Gallery links two Objective-C binding generations. AccessKit 0.27.3 and winit 0.30.13 use `objc2` 0.5.3; softbuffer and desktop service dependencies already use 0.6.5. Two isolated copies of the same complete consumer compared using the existing 0.6.5 pins for AccessKit alone and then for both macOS adapters. The second case left no 0.5.3 path in the macOS dependency tree or link map. Registry pins outside the staged adapters and the macOS 13.0 deployment floor were unchanged.

| Full arm64 Gallery (raw stripped bytes) | Pinned control | AX bindings only | AX and winit bindings |
| --- | ---: | ---: | ---: |
| Ordinary renderer | 2,647,984 | 2,648,240 | 2,648,432 |
| Diagnostic winit/Core Text renderer | 1,129,056 | 1,129,312 | 1,129,472 |

The Core Text controls' Mach-O `__text` section fell from **912,764 to 904,000 to 893,740 bytes**, but neither complete stripped file became smaller. Section changes are attribution, not savings to subtract from the raw file. The full staged winit port also still emits migration warnings; none were suppressed for this comparison. Neither patch is adopted or eligible for Q01G.

Both AX graphs passed the eight upstream subclass/KVO lifetime cases and an actual in-process Cocoa role, Unicode value and setter, attributed UTF-16 range, numeric value, button action and retired-node fixture. The staged Gallery hubs mapped. The new [hidden winit text-client fixture](../../tools/macos_winit_text_client/README.md) passed against stock and staged winit: two native windows and an exact mark, candidate rectangle, UTF-8 preedit and attributed Unicode commit delivered only to the original window. A negative pinned build that sent the selectors to the other window failed on the window IDs despite delivering the same text sequence. This is selector ABI and event routing evidence, not a foreground Pinyin, external reader, file service or Q03 qualification. Patches, locks, binary hashes, maps and exact results are in `target/gallery-size/macos-objc2-unified/`.

## Compact AccessKit property storage

The [optional AccessKit 0.25.2 patch](../../tools/linux_native_shell/experiments/loader/accesskit-bitmap.diff) replaces a byte-per-property slot map with a presence bitmap and stores values in property-ID order. Bounds, relations, text, actions, serde keys and serialized order stay unchanged. Clearing removes an entry rather than retaining a vacant slot. On arm64 `Node` is 56 bytes instead of 128. The unchanged and patched upstream sources each passed 359 tests with the upstream lock and `schemars`, including a 4,096-step dense-oracle replay across all property IDs, clone/clear checks and byte-identical Unicode JSON. The separate four-bit map experiment preserved append-only property slots and tested fallback to the wide map.

| Complete staged Gallery | Unchanged AccessKit | Bitmap properties | Difference |
| --- | ---: | ---: | ---: |
| Same-source AppKit arm64 | 975,392 | 958,864 | −16,528 |
| Same-source AppKit x86-64 | 1,079,184 | 1,075,080 | −4,104 |
| Private Linux `z` | 1,167,568 | 1,169,424 | +1,856 |
| Private Linux opt-level 3 | 1,493,600 | 1,487,072 | −6,528 |

Merely outlining property readers and writers gave 975,376 bytes on arm64 and 1,075,088 on x86-64. The bitmap append fast path stayed at 958,864 on arm64; the four-bit map measured 975,376. AppKit arm64/x86-64 still link for macOS 13.0. The exact bitmap artifacts mapped the Gallery hub (x86-64 under Rosetta), and the arm64 lifecycle probe verified retirement of AX after native close while another window survived. All 39 initial pixel/AX projections matched the control. The private Linux `z` bitmap ELF (SHA-256 `433f19f4ce1dc489c100f6ed6e6f9bc425d0f7687f3f73e6642f8fa2b6a93ca2`, GLIBC 2.34 imports) passed the complete nested X11 and Wayland Gallery sweeps, external AT-SPI including retired Calendar actions and Unicode/password checks, and native Wayland GTK Open/Save/Cancel.

In 12 rotated pairs per variant, the real table probe projected 30,000 snapshots per trial. The node counts `[51, 27, 83]`, digest `ee9c173687935021` and allocation request count 3,670,000 matched. Requested bytes fell from **921,110,000** to **605,030,000** with either bitmap layout and to **745,510,000** with the four-bit map. Median elapsed times were **124.09 ms** unchanged, **136.04 ms** bitmap, **133.48 ms** bitmap with append fast path, and **127.41 ms** four-bit map. This is not RSS or Q03. The bitmap size gain on macOS is accompanied by slower projection and a Linux `z` size regression, so none of these representations replaces the default.

See `target/gallery-size/accesskit-property-sharing/` and `target/gallery-size/linux-accesskit-bitmap/`. Both real locked release gates were rerun and still fail: **2,664,496 bytes** on macOS arm64 and **7,175,360 bytes** on Linux x86-64. These local dependency comparisons are not default-gate evidence or foreground qualification.

## AccessKit Consumer shared payloads and bounded scratch

The isolated `PIXELUI_LOADER_AX_STATE=shared` experiment on AccessKit Consumer 0.39.3 gives the committed and next snapshots shared immutable node payloads. Parent/index metadata remains snapshot-local; old readers and removal callbacks retain the correct payload even after an edit. `bounded` also reuses the child-validation set and three notification sets, discarding any set whose capacity exceeds 1,024 IDs at the end of an update. The scratch sets are local while validating or calling observers, so an unwind does not leave stale scratch entries on the tree. No role, text content, update validation, or native transport was removed.

| Complete stripped Gallery | Control | Shared payload | Shared payload + bounded scratch |
| --- | ---: | ---: | ---: |
| Same-source AppKit arm64 | 975,392 | 975,392 | 975,392 |
| Same-source AppKit x86-64 | 1,083,288 | 1,075,056 | 1,083,256 |
| Private Linux `z` | 1,168,688 | 1,166,832 | 1,168,208 |
| Private Linux opt-level 3 | 1,494,968 | 1,486,968 | 1,489,240 |

Using [the real table producer and consumer together](../../tools/ax_tree_update_comparison.rs), 12 rotated rounds per variant sampled 15,000 updates per trial. Callback counts and digests matched, including 280,000 additions, 524,949 updates and 279,968 removals during the resize cycle. Requested bytes below count allocation traffic, not live memory or RSS. The scratch-only diagnostic (no shared payload) linked at **991,920 bytes** on arm64; its size increase kept it out of the reusable loader switches.

| Variant | Stable median ms | Stable requested bytes | Resize median ms | Resize requested bytes |
| --- | ---: | ---: | ---: | ---: |
| Control | 172.775 | 441,405,000 | 243.036 | 613,845,100 |
| Shared payload | 182.291 | 441,405,000 | 228.738 | 682,096,780 |
| Shared + bounded scratch | 172.544 | 409,185,000 | 202.030 | 596,449,704 |
| Scratch only | 164.488 | 409,185,000 | 211.459 | 528,198,024 |

Upstream and differential tests passed (217 control, 218 shared, 220 bounded), including immutable old snapshots, oversized scratch eviction and callback unwind. The real loader's bounded test-only path passed 17 tests (one requiring Xvfb was ignored). Both exact private Linux `z` ELFs passed the 12-panel X11 and Wayland sweeps, external AT-SPI including stale Calendar actions, text and focus, and incremental XDND. The shared ELF SHA-256 is `bd0c18f5821288260cb56962d7ad9dc3c90f11fcfc5c77493f30cecb8d2c137b`; bounded is `4de18fb6c162204add6e7374abbd54385a6586680cfe5af1494a6860457e199b`. The bounded ELF repeated the panel and external AX checks on Ubuntu 22.04/glibc 2.35. Arm64 AppKit passed the native main-thread close, AX value and text geometry fixtures; its 39 initial pixel/AX projections matched the control byte-for-byte. The bounded x86-64 hub mapped under Rosetta. See `target/gallery-size/ax-shared-payload/`.

These are disposable dependency comparisons and local timings, not Q03 or desktop qualification. Both official defaults still fail Q01G at **2,664,496 bytes** on macOS arm64 and **7,175,360 bytes** on Linux x86-64. No default pin or backend was changed.

## Windows x86-64 cross-linked baseline (diagnostic)

The complete Gallery was cross-linked on macOS using Rust 1.95, `cargo-xwin` 0.24.2, LLVM lld-link, and the MSVC Windows SDK. This was not run on Windows, does not establish native floor/IME/UIA compatibility, and cannot replace the platform gate. The ordinary profile yielded **3,107,328 bytes**; `release-z` yielded **2,137,088 bytes**. The first stripped `.exe` still imports `VCRUNTIME140.dll` and UCRT API sets. A separate `-C target-feature=+crt-static` comparison removed those imports, but increased ordinary release to **3,225,600 bytes** (+118,272); the flag has not been adopted.

A fresh cross-link of the shared numeric-index change yields **2,961,920 bytes** (SHA-256 `344c959ee0459cff5fd78e51d0da102eccc7cfcfe1464c4e17c78a08bf982d1e`). A matched disposable build reverting only the out-of-line `NumericIndex` wrapper to the B-tree alias yields **2,984,960 bytes**; both have identical import lists. This isolates **23,040 bytes**, not the full difference from the older baseline. See `target/gallery-size/outlined-numeric-index-cross-{cached,pair}.log`. The Intel macOS check type-checked the Gallery only. Neither cross-target result is native acceptance.

```sh
cargo xwin rustc --locked --release --xwin-arch x86_64 \
  --target x86_64-pc-windows-msvc --example gallery \
  --features text-widgets,desktop-services,accessibility \
  -- -C "link-arg=/lldmap:$PWD/target/gallery-size/windows-release.lldmap"
python3 tools/gallery_link_map.py target/gallery-size/windows-release.lldmap
```

The COFF live `.text` attribution finds **1,213,860 named bytes** across portable shaping/raster/font crates (`cosmic_text`, `harfrust`, `read_fonts`, `skrifa`, `swash`, `zeno`, `yazi`, `fontdb`, `ttf_parser`) in `release`, and **752,738** in `release-z`. This excludes unnamed or ambiguously folded text and does not estimate recoverable bytes. The Windows route also needs a smaller CPU text implementation; font-stack savings alone do not explain the entire gap.

The independent [DirectWrite/WIC probe](../../tools/windows_text_probe/README.md) links its software-only Windows text sample with static CRT under its own `z` profile: **222,720 bytes**, SHA-256 `9d135e9c2df45810be81cd1b72c6548ff934e02ef43d4d8a27bbb18f5844b6a3`, strict Windows-target Clippy passed. Wine 11.0 traces report `HitTestTextPosition` and `HitTestTextRange` as `E_NOTIMPL` stubs. The WIC bitmap allocation reached Direct2D's `CreateWicBitmapRenderTarget`, which returned `E_FAIL`. No native Windows text, clip, performance or size parity is verified. Do not select this backend on Wine or cross-build evidence; Windows 10/11 must run the ordinary probe before integration.
