# Linux native shell probe (development only)

This independent Rust workspace exercises native Linux protocols. Xlib and a native Wayland `xdg_toplevel`/SHM surface share a PixelUI `Scene`, `InputState`, CPU raster, and `DamageJournal`. The single toggle is a test fixture, not another widget library. Wayland waits for configure before attaching SHM and runs with `DISPLAY` unset.

```sh
export CARGO_TARGET_DIR=target/linux-shell-probe
manifest=tools/linux_native_shell/Cargo.toml
cargo test --locked --manifest-path "$manifest"
cargo build --locked --release --manifest-path "$manifest"
probe="$CARGO_TARGET_DIR/release/pixelui-linux-native-shell-probe"
python3 tools/linux_native_shell_smoke.py "$probe" \
  --log-dir target/gallery-size/linux-native-shell-smoke
python3 tools/linux_native_pair_smoke.py "$probe" \
  --log-dir target/gallery-size/linux-native-pair-smoke
```

The smoke requires Xvfb, nested Weston, xdotool and ImageMagick. It observes Tab/Return and Shift+Tab/Space activation through XKB on both backends, plus X11 pointer capture and resize, and native Wayland 2× buffer scale, pointer mapping, partial physical-pixel damage and no idle commits. A unit test also verifies retry after a failed submit. The Wayland path parses the compositor's keymap with the system libxkbcommon.

The Wayland presenter keeps at most two SHM buffers and rewrites a slot only after `wl_buffer.release`. It copies the current CPU shadow into the released slot and advertises only changed pixels. The external trace checks reuse and release ordering; this is not a throughput measurement.

The pair fixture opens two top-levels on one connection, each with its own scene, state, scale and presenter. Xvfb checks a key held across a focus change, an isolated resize, `WM_DELETE_WINDOW` and external destruction. Weston puts the two surfaces on different nested outputs; the test checks pointer/keyboard isolation, closes the focused peer with Escape, and confirms the survivor still repaints. Escape is a fixture command, not an IME or compositor-close test.

The optional GDBus transport fixture requires GIO headers (`libglib2.0-dev`), `pkg-config`, and a C compiler; the external check additionally uses `at-spi2-core`, `gir1.2-atspi-2.0` and system Python with PyGObject. Its app/window/toggle tree supports AT-SPI discovery, cache, role, checked/focused-state events, and action dispatch through the real retained toggle. A second X11 process tests native focus loss and restoration. It does not use GTK.

```sh
cargo build --locked --release --manifest-path "$manifest" --features atspi-transport
G_DEBUG=fatal-warnings dbus-run-session -- /usr/bin/python3 \
  tools/linux_gdbus_atspi_smoke.py "$probe"
```

`xim-probe` opens one XIC per X11 top-level and uses the existing `TextEditor` for UTF-8 commits and undo. This diagnostic uses server-owned preedit and logs its test document; it has no editable-field painting. The local Compose run needs Xlib's UTF-8 locale data. The Pinyin run additionally needs `fcitx5`, `fcitx5-remote`, Pinyin data (Debian: `fcitx5-chinese-addons`), and `xprop`.

```sh
cargo build --locked --release --manifest-path "$manifest" --features xim-probe
python3 tools/linux_native_xim_smoke.py "$probe" --log-dir target/gallery-size/xim-local
dbus-run-session -- python3 tools/linux_native_xim_smoke.py "$probe" \
  --engine fcitx5 --log-dir target/gallery-size/xim-fcitx
```

The Pinyin fixture verifies a real `你好` commit, one Ctrl–Z, no spill from an unfinished sequence when switching windows, and Escape clearing an unfinished sequence. This is not a production text widget, candidate anchoring, XIM reconnect or native Wayland IME certification.

For a private Gallery built with external AT-SPI, also check real password keys with Xlib headers (`libx11-dev`), `cc`, and `python3-xlib` installed. The audit loads only into the test Gallery on its disposable Xvfb; it records call categories, not key codes or text.

```sh
dbus-run-session -- /usr/bin/python3 tools/linux_native_xim_smoke.py "$gallery" \
  --gallery --engine fcitx5 --pointer-focus --password-boundary --audit-password-keys \
  --log-dir target/gallery-size/xim-private-keys
```

The control Search field must exercise both XIM key entry points. Password must update its mask without either call, then restore it on Backspace and remain absent from external AT-SPI text. See [X11 XIM evidence](../../docs/evidence/S4.md#native-x11-xim-on-the-actual-gallery).

To test Ctrl+A/V/C/X in the real Search editor, add `--clipboard-shortcuts` to the XIM Gallery run (`xclip` required) or to the real-Fcitx5 Wayland Gallery run below (`wl-copy`/`wl-paste` required). Independent clipboard owners seed and read exact Unicode; one undo must restore the cut. The service-button smoke alone does not cover these key routes.
The Wayland variant queues Cut with both a following keystroke and a following Paste. It checks the clipboard contents, final document, and that the Cut press serial is used rather than a later key's serial. It also queues two Search submissions in the same display batch and checks that both callbacks ran. X11 holds Return, then presses it again; only the fresh presses submit. Both native variants verify that Escape clears an idle query.

The private shell binds clipboard and file-transfer events on the same queue as keyboard events and replays them in wire order. The Linux library's headless shared-queue peer covers Paste before and after a focus crossing with different clipboard owners; pending file deliveries still wait until the batch has processed any closes.

`text-v3-probe` uses one Wayland text-input object for the seat, with separate retained editor documents and focus epochs. The smoke runs Sway with the Pixman renderer nested in Xvfb. Both the app and Fcitx5 run with `DISPLAY` unset and Sway's XWayland disabled. Run as a non-root user with Sway, Fcitx5 Pinyin, `swaymsg` and `xwininfo` installed:

```sh
cargo build --locked --release --manifest-path "$manifest" --features text-v3-probe
dbus-run-session -- python3 tools/linux_native_wayland_ime_smoke.py "$probe" \
  --log-dir target/gallery-size/wayland-ime-fcitx
```

This verifies real preedit and commit batches, focus switch and Escape cancellation, one undo per commit, and compositor-issued close. The surrounding-text deletion checks are deterministic unit tests, not a positive real-engine deletion case. The fixture exposes no text field layout or candidate anchoring guarantee.

`widget-probe` adds `x11-widget` and `wayland-widget`, which use the production `TextField`, caret geometry and CPU painter through the experimental frame adapter. Install the distro Pango/Cairo libraries and CJK fallback fonts in addition to the smoke dependencies above.

```sh
cargo build --locked --release --manifest-path "$manifest" --features widget-probe
dbus-run-session -- python3 tools/linux_native_xim_smoke.py "$probe" \
  --engine fcitx5 --widgets --log-dir target/gallery-size/widget-xim
dbus-run-session -- python3 tools/linux_native_wayland_ime_smoke.py "$probe" \
  --widgets --log-dir target/gallery-size/widget-wayland-ime
```

In `--widgets` mode the external tests require visible text repaint and exact undo pixels and switch between real fields in the same window. The Wayland test checks that the actual cursor rectangle follows the focused field and that Fcitx5 sees committed UTF-8 context and directional byte selection. The retained field handles versioned delete/commit in deterministic tests; Fcitx5 did not send a positive surrounding-delete batch in the smoke. This is not the full Gallery or a sensitive IME/fractional-scale qualification.

For a real compositor wire test of surrounding deletion, build the deterministic peer (no keyboard grab) using the `protocol/input-method-unstable-v2.xml` in the [wlroots 0.15.1 source](https://sources.debian.org/src/wlroots/0.15.1-6/protocol/). These generated files stay under `target/`:

```sh
dir=target/wayland-ime-peer
mkdir -p "$dir"
xml=/path/to/wlroots-0.15.1/protocol/input-method-unstable-v2.xml
wayland-scanner client-header "$xml" "$dir/input-method-v2.h"
wayland-scanner private-code "$xml" "$dir/input-method-v2.c"
cc -std=c11 -Wall -Wextra -Werror -I"$dir" tools/linux_wayland_ime_peer.c \
  "$dir/input-method-v2.c" -o "$dir/peer" $(pkg-config --cflags --libs wayland-client)
dbus-run-session -- python3 tools/linux_native_wayland_ime_smoke.py "$probe" \
  --replacement-peer "$dir/peer" --log-dir "$dir/widget"
```

To test the actual Gallery, pass its GIO binary in place of `$probe` and add `--gallery`. That variant reads the committed search document via external AT-SPI, including after the deliberately invalid delete and undo. It also verifies Wayland deactivates and exports no context on password focus. Run these tests as a non-root user. The peer verifies the protocol against real retained fields, not shipping-engine reconversion or sensitive-input IME support.

To probe a late submission from the input method's previous activation, add `--probe-ime-restart` alongside `--replacement-peer`. It compares Search → Password → Search with a fresh Unicode commit. On Sway 1.7 this reports the known retagged old composition and exits nonzero; on Sway 1.10.1 the late text is suppressed and the fresh control succeeds. Run separately without `--replacement-peer` to drive Fcitx5 Pinyin and verify ordinary restart behavior. See [S4 attribution and limits](../../docs/evidence/S4.md#late-wayland-composition-after-re-enabling-search).

## Real Gallery factories (diagnostic)

```sh
cargo build --locked --release --manifest-path "$manifest" --features gallery-probe
x11="$CARGO_TARGET_DIR/release/pixelui-gallery-x11-experiment"
wayland="$CARGO_TARGET_DIR/release/pixelui-gallery-wayland-experiment"
python3 tools/gallery_x11_smoke.py "$x11"
python3 tools/gallery_x11_drop_smoke.py "$x11"
dbus-run-session -- python3 tools/gallery_portal_x11_smoke.py "$x11" \
  --native-input --log-dir target/gallery-size/native-x11-portal
python3 tools/gallery_wayland_smoke.py "$wayland" --check-spinner \
  --log-dir target/gallery-size/native-wayland-gallery
dbus-run-session -- bash tools/wayland_services_diagnostic.sh "$wayland" \
  target/gallery-size/native-wayland-services gallery
# As a non-root user, with Sway, xwininfo and the GTK portal installed:
dbus-run-session -- python3 tools/gallery_portal_wayland_smoke.py "$wayland" \
  --log-dir target/gallery-size/native-wayland-portal
```

The real Gallery factories reuse the incumbent public callbacks and open all 12 panels without replacing the hub. The X11 drop smoke drives a separate GTK3/PyGObject source over Xvfb; it checks rejection of a remote file URI and an exact Unicode filename delivered to the services panel. The experimental sink handles direct and ICCCM `INCR` `text/uri-list` copy selections, with a 1 MiB cap and one 250 ms deadline. It does not support proxy selection owners or file hover. The X11 portal smoke also needs the GTK XDG portal backend and `xclip`. On Wayland the clipboard, URI drop and portal smokes need `wl-clipboard` and GTK/PyGObject. The Wayland portal runs in nested Sway with XWayland disabled and checks the exported parent of the services window. Both variants use the retained tooltip/spinner scheduler. The Wayland spinner smoke checks that a visible spinner presents without input and that a hidden spinner stops. The `gallery-probe` binaries above omit an external AX transport; they are not the normal Gallery.

`/usr/bin/python3 tools/gallery_x11_incr_smoke.py BINARY` uses a separate python-xlib source on Xvfb to verify the incremental handshake and exactly one delivery after the zero-length terminator. It also covers oversized hints, aggregate overflow, malformed chunks, selection-owner handoff, timeout and late replies to an expired requestor. The independent clipboard peer still exercises both INCR directions and ICCCM `MULTIPLE` and `TIMESTAMP`.

### Combined native Gallery with upstream AT-SPI (diagnostic)

```sh
cargo build --locked --release --manifest-path "$manifest" --features gallery-ax-probe \
  --bin pixelui-gallery-linux-experiment
combined="$CARGO_TARGET_DIR/release/pixelui-gallery-linux-experiment"
dbus-run-session -- python3 tools/gallery_atspi_smoke.py "$combined" --calendar --numeric --selection
dbus-run-session -- python3 tools/gallery_wayland_smoke.py "$combined" \
  --log-dir target/gallery-size/native-wayland-atspi --check-atspi --check-spinner
```

This build uses one ELF for X11 and native Wayland. It attaches the upstream Unix AT-SPI adapter directly to the retained widget frame; it is not the earlier C/GIO toggle fixture. The AT-SPI smokes need `at-spi2-core`, `python3-gi`, its Atspi typelib and D-Bus.

### GIO transport comparison

Rebuild the same `pixelui-gallery-linux-experiment` binary with `--features gallery-gio-probe` in place of `gallery-ax-probe`. This selects GDBus for the native shell and needs `pkg-config` and GIO development headers (`libglib2.0-dev` on Debian/Ubuntu). Run the same AX smokes above. It shares AccessKit's Unix model and verifies real retained calendar actions, numeric edits and virtual-list selection on both backends. It does not yet provide full AT-SPI parity.

With the GIO variant, add `--component --relations` to the X11 AT-SPI smoke and `--check-component --check-relations` to the Wayland smoke. They check bounds, retained hit testing, layer, the absent Wayland screen origin, and a real relation that vanishes when the search suggestions are hidden.

Add `--text` (X11) or `--check-text` (Wayland) to assert the retained Unicode document, whole-field replacement, text change signals, exact scalar slicing and password isolation. The GIO text coverage is partial: visual character geometry, text selection mutation and other EditableText methods are not present. The upstream adapter is still available as a comparison.

The GIO transport accepts a request for the first snapshot, a typed AccessKit action handler, and a lazy tree projection with focus/change state. `WindowAdapter` supplies these from the existing shell and retained frame; the transport no longer depends on either. The same application name backs the AccessKit context and exported root. This is an internal seam for comparing the transport with another window owner, not a change to the default Linux adapter.

### Xlib clipboard comparison

Combine `gallery-gio-probe,gallery-xlib-clipboard-probe` to exercise the candidate's Xlib clipboard instead of arboard. Run `tools/linux_xlib_clipboard_smoke.py` against the `pixelui-linux-native-shell-probe` binary built with `gallery-xlib-clipboard-probe` to exercise independent clipboard peers, including ICCCM `INCR` in both directions. The Wayland backend keeps the same seat clipboard. This is not a default selection or a physical desktop qualification.

Use `--no-default-features --features gallery-gio-probe,gallery-xlib-clipboard-probe --bin pixelui-gallery-linux-experiment` to build just the Gallery, without the standalone driver fixtures. The Xlib peer smoke needs Python Xlib (`python3-xlib` on Debian/Ubuntu). Use `G_DEBUG=fatal-warnings` for AX-only tests, not for headless portal services that warn about absent RTKit or PipeWire.

### Multiple initial windows and scoped callbacks

The private `gallery_linux::run_desktop_windows` accepts the same windows and callback as the public runner. It checks the complete initial set before opening a display; initial windows share the application callback, and `DesktopAccess::open_window` gives the child its own. Native X11 prepares all initial windows before mapping them. Native Wayland uses the same registration path for initial and requested windows, with monotonically increasing IDs.

```sh
cargo build --locked --manifest-path tools/linux_native_shell/Cargo.toml \
  --no-default-features --features gallery-gio-probe --bin pixelui-linux-runner-lifecycle
# Use the lifecycle binary from the private crate's Cargo target directory.
dbus-run-session -- /usr/bin/python3 tools/linux_runner_lifecycle_smoke.py BINARY x11
dbus-run-session -- /usr/bin/python3 tools/linux_runner_lifecycle_smoke.py BINARY wayland
```

The separately compiled consumer is driven by external AT-SPI under Xvfb X11 and headless Sway (non-root, XWayland disabled). It checks shared mutable state across initial windows, child survival after both initial windows are closed, a scoped action, and return after the last native close. It is not a desktop qualification.

### GIO file chooser comparison

Add `gallery-gio-chooser-probe` to the two features above for a same-factory Gallery using the system GIO portal transport instead of `rfd`. Keep `libglib2.0-dev`, a working portal/backend, and `zenity` for the fallback. Run `dbus-run-session -- /usr/bin/python3 tools/linux_gio_chooser_smoke.py --native-zenity` from the repo root for the isolated transport and Xvfb fallback checks; the `gallery_portal_{x11,wayland}_smoke.py` scripts use actual GTK portals. See [measured size and coverage](../../docs/evidence/Gallery-size.md#gio-file-chooser-on-the-same-combined-linux-gallery). This is not a default backend or qualification.

### Native fractional-scale comparison

Add `gallery-fractional-probe` to the fixture-free Gallery build to enable `wp_fractional_scale_v1` with `wp_viewporter`. Without both globals the private shell keeps its integer buffer path. On a non-root nested Sway with those protocols and Fcitx5 Pinyin installed, run `dbus-run-session -- /usr/bin/python3 tools/linux_native_wayland_ime_smoke.py BINARY --gallery --resize-fractional --native-fractional --log-dir LOGS`. The smoke correlates the exact Text forms surface, preferred scale, viewport, committed SHM size and candidate rectangle. Omit `--native-fractional` when checking the integer fallback on an older compositor. See [the matched size comparison](../../docs/evidence/Gallery-size.md#shared-wayland-v1-wire-objects-and-native-fractional-scaling).

### Wayland registry, window and transfer traces

The private Gallery reuses its shell registry for clipboard/drop discovery while keeping a separate transfer queue. On nested Sway advertising `ext_transient_seat_manager_v1`, add `--shared-registry` to the Gallery IME smoke above. It requires one registry request and verifies a temporary seat's data-device bind and removal.

`python3 tools/check_linux_gallery_window_trace.py --require-roundtrips LOGS/panel-*.log SWAY/text-input-v3.log` checks matching configure/ack and ping/pong, commit order, bounded SHM damage, exact-buffer release and native teardown. `python3 tools/check_linux_gallery_transfer_trace.py LOGS` checks paste without an own-source `receive` request, external UTF-8 pipe transfers and a negotiated GTK URI copy with finish before destruction. Collect transfer logs with `dbus-run-session -- bash tools/wayland_services_diagnostic.sh BINARY LOGS gallery`.

### Wayland SHM upload accounting

For an optional Linux-only diagnostic, compile `tools/linux_wayland_shm_trace.c` with `cc -fPIC -shared -o "$PWD/target/libpixelui-shm-trace.so" tools/linux_wayland_shm_trace.c -ldl`. Set `LD_PRELOAD` to that full path only when launching the disposable test. Run `dbus-run-session -- /usr/bin/python3 tools/gallery_wayland_smoke.py BINARY --check-spinner --check-component --log-dir LOGS`. `LOGS/panel-01.log` records `shm-upload written full-size offset` for the Gallery's SHM memfds. The preload is not shipped; this accounts for bytes written, not timing or certified performance. See [the matched comparison](../../docs/evidence/Gallery-size.md#native-wake-counters-and-retained-wayland-upload-rows).
