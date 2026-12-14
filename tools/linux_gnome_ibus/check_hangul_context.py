"""Ask the shipped Fcitx5 Hangul engine to replace committed text in a native Wayland consumer."""

import re
import subprocess
from pathlib import Path

import linux_native_wayland_ime_smoke as harness
from gallery_wayland_smoke import terminate, wait_for
from gallery_x11_smoke import run
from linux_native_xim_smoke import command

BEFORE = "前|한자|後"
AFTER = "前|漢字|後"
PROFILE = """[Groups/0]
Name=Default
Default Layout=us
DefaultIM=hangul
[Groups/0/Items/0]
Name=keyboard-us
[Groups/0/Items/1]
Name=hangul
[GroupOrder]
0=Default
"""


def exercise(binary, logs, env, compositor, _widgets, peer, *_args, **_kwargs):
    if peer is not None:
        raise ValueError("use the installed Fcitx5 Hangul engine, not a deterministic peer")
    runtime = Path(env["XDG_RUNTIME_DIR"])
    socket = harness.wait_value(
        compositor,
        lambda: next((p for p in runtime.glob("wayland-*") if p.is_socket()), None),
        "No Sway Wayland socket",
    )
    outer = harness.wait_value(
        compositor,
        lambda: re.search(r"(0x[\da-f]+)[^\n]*\b800x560\+", command(env, "xwininfo", "-root", "-children")),
        "No nested Sway output",
    )[1]
    run(env, "windowfocus", "--sync", outer)
    native = dict(env, WAYLAND_DISPLAY=socket.name, WAYLAND_DEBUG="client")
    native.pop("DISPLAY", None)
    (runtime / "config/fcitx5/profile").write_text(PROFILE, encoding="utf-8")
    (logs / "versions.txt").write_text(command(
        native, "dpkg-query", "-W", "fcitx5", "fcitx5-hangul", "libhangul1", "sway", "wl-clipboard",
    ) + "\n", encoding="utf-8")
    app_log = logs / "client.log"
    engine_log = logs / "engine.log"
    mime = "text/plain;charset=utf-8"
    plain_env = {key: value for key, value in native.items() if key != "WAYLAND_DEBUG"}

    # Keep an independent owner alive until after the native Ctrl+V.
    with (
        app_log.open("wb") as app_out,
        engine_log.open("wb") as engine_out,
        subprocess.Popen(["wl-copy", "--foreground", "--type", mime], env=plain_env,
                         stdin=subprocess.PIPE, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as clip,
        subprocess.Popen(["fcitx5", "-D", "-r", "--enable=wayland", "--disable=xim"],
                         env=native, stdout=engine_out, stderr=engine_out) as engine,
        subprocess.Popen([binary], env=native, stdout=app_out, stderr=app_out) as app,
    ):
        def seen(proc, path, pattern, since=0):
            return wait_for(proc, path, lambda text: re.search(pattern, text[since:], re.MULTILINE), pattern)

        def keys(*sequence):
            run(env, "key", "--delay", "140", *sequence)

        try:
            clip.stdin.write(BEFORE.encode("utf-8"))
            clip.stdin.close()
            harness.wait_value(
                clip, lambda: command(plain_env, "wl-paste", "--no-newline", "--type", mime) == BEFORE,
                "The clipboard owner did not make the fixture available",
            )
            seen(engine, engine_log, r"zwp_input_method_manager_v2[@#]\d+\.get_input_method\(")
            seen(app, app_log, r"wl_keyboard[@#]\d+\.enter\(")
            keys("Tab", "ctrl+v")
            seen(app, app_log, rf'^committed NodeId\(2\) "{re.escape(BEFORE)}"$')
            keys("End", "Left", "Left")
            seen(engine, engine_log, rf'zwp_input_method_v2[@#]\d+\.surrounding_text\("{re.escape(BEFORE)}", 10, 10\)')
            command(plain_env, "fcitx5-remote", "-o")
            command(plain_env, "fcitx5-remote", "-s", "hangul")
            if command(plain_env, "fcitx5-remote", "-n") != "hangul":
                raise RuntimeError("Fcitx5 Hangul is not active")
            keys("F9", "1")
            seen(engine, engine_log, r"zwp_input_method_v2[@#]\d+\.delete_surrounding_text\(6, 0\)")
            seen(app, app_log, r"zwp_text_input_v3[@#]\d+\.delete_surrounding_text\(6, 0\)")
            seen(app, app_log, r'zwp_text_input_v3[@#]\d+\.commit_string\("漢字"\)')
            seen(app, app_log, rf'^committed NodeId\(2\) "{re.escape(AFTER)}"$')
            trace = app_log.read_text(encoding="utf-8")
            offset = trace.find(f'committed NodeId(2) "{AFTER}"')
            keys("ctrl+z")
            seen(app, app_log, rf'^committed NodeId\(2\) "{re.escape(BEFORE)}"$', offset)
            edits = [line for line in app_log.read_text(encoding="utf-8").splitlines() if line.startswith("committed ")]
            expected = [f'committed NodeId(2) "{text}"' for text in (BEFORE, AFTER, BEFORE)]
            if edits != expected:
                raise RuntimeError(f"expected one edit and one undo, got {edits!r}")
            print(f"Shipped Hangul: {BEFORE} → {AFTER} → {BEFORE} (one undo)", flush=True)
        finally:
            terminate(app)
            terminate(engine)
            terminate(clip)


if __name__ == "__main__":
    harness.exercise = exercise
    harness.main()
