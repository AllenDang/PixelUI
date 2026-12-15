# GNOME/IBus nested consumer probe

This development-only probe covers IBus **Intelligent Pinyin** on Ubuntu 22.04. It uses a public-API PixelUI fixture with two empty text fields and logs only their synthetic edits. Do not enter real user text. X11 uses GNOME Shell on Xvfb; native Wayland uses nested GNOME Shell, with XWayland disabled and no `DISPLAY` in the consumer. Both use a fresh container, HOME and D-Bus session. Neither qualifies physical hardware or reconversion.

The stager copies the ordinary Rust `fixture.rs` rather than depending on the usage grammar. Its headless test checks the editor IDs already expected by the trace readers; native qualification is separate.

Prepare the fixture on Linux x86-64 with Rust 1.95.0. Build against glibc 2.35 or compatible imports (the run below will fail to launch an incompatible binary):

```sh
probe=target/ime-qualification/fixture-repro
PYTHONPATH=tools python3 tools/linux_gnome_ibus/stage_fixture.py "$probe"
cargo metadata --format-version 1 --filter-platform x86_64-unknown-linux-gnu \
  --manifest-path "$probe/Cargo.toml" >/dev/null
PYTHONPATH=tools python3 - "$probe/Cargo.lock" <<'PY'
import sys
from pathlib import Path
from consumer_lock import check_pins
check_pins(Path("Cargo.lock").read_text(), Path(sys.argv[1]).read_text(), "pixelui-ime-boundary")
PY
cargo build --locked --target-dir target/ime-qualification/build --manifest-path "$probe/Cargo.toml"
```

Build the disposable Jammy image and run both modes with fresh log directories. Do not mount an X11 socket, Wayland socket, credentials, or HOME into the container:

```sh
docker build --platform linux/amd64 -t pixelui-gnome-ibus:local tools/linux_gnome_ibus
for backend in x11 wayland; do
  docker run --rm --network none --platform linux/amd64 -v "$PWD:/work" -w /work \
    pixelui-gnome-ibus:local dbus-run-session -- bash tools/linux_gnome_ibus/smoke.sh \
      "$backend" target/ime-qualification/build/debug/pixelui-ime-boundary \
      "target/ime-qualification/repro-$backend"
done
```

A successful run compares the entire edit sequence, including one whole Unicode commit and one undo per field, an in-place Escape that makes no edit, and no duplicate insertion. The Wayland capture separately provides actual preedit/commit packets and the surface-local cursor rectangles. See [S4 evidence](../../docs/evidence/S4.md) for the observed package versions and limits. An engine listing, changed global engine, or successful launch is not a tested commit.

### Mozc in the same native sessions

Install the stock `ibus-mozc` and `mozc-server` packages in the image. Run the ordinary boundary fixture through `smoke.sh` as a **non-root** user with writable logs. In the disposable container, prepare `/tmp/.X11-unix` (mode `1777`), a local system D-Bus socket, and the test user before `runuser ... dbus-run-session`. Keep the host display and bus disconnected. The test mode (fourth argument to `smoke.sh`) is `mozc-jis` on Ubuntu 22.04: it uses a Japanese keyboard layout and presses `Zenkaku_Hankaku` to enter Hiragana. Use `mozc-jp` on Debian 13 for its supported `active_on_launch` configuration, not on the older Jammy package.

The fixture verifies the Japanese candidate/preedit on Wayland, exact commits in both fields, cancellation, and a single undo in each field. This is not a reconversion test.

## Isolated winit context experiment

This is **not the shipping dependency graph**. Copy the exact resolved winit 0.30.13 from your Cargo cache before patching. Do not patch a shared Cargo cache. The patch checks exact source anchors; Cargo resolves the local override only for the staged fixture.

```sh
p=target/ime-qualification/context-repro
mkdir -p "$p/project"
touch "$p/.pixelui-ime-experiment"
cp -R /path/to/cargo/registry/src/INDEX/winit-0.30.13 "$p/winit"
chmod -R u+w "$p/winit"
cp -R Cargo.toml Cargo.lock rust-toolchain.toml src crates examples "$p/project/"
python3 tools/linux_gnome_ibus/patch_winit.py "$p/winit"
python3 tools/linux_gnome_ibus/patch_pixelui.py "$p/project"
PYTHONPATH=tools python3 tools/linux_gnome_ibus/stage_fixture.py "$p/consumer" --experiment "$p"
cargo metadata --format-version 1 --filter-platform x86_64-unknown-linux-gnu \
  --manifest-path "$p/consumer/Cargo.toml" >/dev/null
cargo build --locked --target-dir "$p/build" --manifest-path "$p/consumer/Cargo.toml"
```

Run the resulting binary with `smoke.sh` as above. For real native delete/commit packet coverage with a **deterministic engine peer**, compile the existing [replacement peer](../linux_native_shell/README.md), then run on Sway 1.10.1 with disposable Xvfb and D-Bus (as a non-root user with a writable HOME):

```sh
PYTHONPATH=tools dbus-run-session -- python3 tools/linux_gnome_ibus/check_context_peer.py \
  "$p/build/debug/pixelui-ime-boundary" --replacement-peer /path/to/peer --log-dir "$p/sway"
```

The preceding compositor version 1.7 is a known red control: it can stamp a prior activation's text with the current client commit serial. The patch cannot distinguish such retagged traffic from a current batch. A deterministic peer alone cannot certify a shipping engine or a desktop.

## Shipping-engine Hanja probes

For the separate bounded pairing experiment, run `defer_winit_ime.py "$p/winit"` **after** `patch_winit.py` and **before** building the staged consumers. Do not also apply `coalesce_winit_ime.py`; that alternative reproduces the same-dispatch-only comparison. Both are lab policies, not proposed defaults. With the bounded variant, pass `--expiry-control` to `check_context_peer.py` to exercise an unpaired delete that must flush without more input.

Build the seeded consumer in addition to the ordinary boundary consumer:

```sh
PYTHONPATH=tools python3 tools/linux_gnome_ibus/stage_fixture.py "$p/seeded" --experiment "$p" --seed-hangul
cargo metadata --format-version 1 --filter-platform x86_64-unknown-linux-gnu \
  --manifest-path "$p/seeded/Cargo.toml" >/dev/null
cargo build --locked --target-dir "$p/build" --manifest-path "$p/seeded/Cargo.toml"
```

- **Sway 1.10.1:** install Debian's `fcitx5`, `fcitx5-hangul`, `wl-clipboard`, `xvfb`, `x11-utils` and `xdotool` in a disposable Debian 13 image. Run `PYTHONPATH=tools dbus-run-session -- python3 tools/linux_gnome_ibus/check_hangul_context.py "$p/build/debug/pixelui-ime-boundary" --log-dir "$p/fcitx"` as a non-root user. It pastes committed test text from an independent Wayland clipboard owner.
- **GNOME:** add `ibus-hangul` to the GNOME image. Use the same `smoke.sh` container command with a Debian 13 image for GNOME 48 or an Ubuntu 22.04 image for the floor comparison; pass the seeded `pixelui-ime-hangul` executable, a new log directory, and `hangul` as the final argument. Ubuntu 22.04 is expected to fail the native conversion; `gtk-hangul` with `gtk_hangul_control.py` and the stock `ibus-gtk3` module is its positive control, not a PixelUI backend.
- **KWin 6.3.6:** use Debian 13 with `kwin-wayland`, `openbox`, Mesa GLX/DRI, and the Fcitx5/Xvfb packages above. In a disposable container only, remove `cap_sys_nice` from its copy of `/usr/bin/kwin_wayland` if it cannot start under the container's capability ceiling. With Xvfb's socket directory at mode `1777`, create a writable log directory and run `dbus-run-session -- bash tools/linux_gnome_ibus/kwin_hangul_smoke.sh "$p/build/debug/pixelui-ime-hangul" "$p/kwin"` as a non-root user. KWin starts the shipping Fcitx5 child itself. No XWayland or host display is passed through.

These are development-only native protocol tests with synthetic document text, not physical desktop or packaged app qualification.
