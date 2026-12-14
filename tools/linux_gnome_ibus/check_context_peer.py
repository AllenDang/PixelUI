"""Validate the staged winit experiment with a real input-method-v2 peer on Sway."""

import re
import subprocess
import sys
from functools import partial
from pathlib import Path

import linux_native_wayland_ime_smoke as harness
from gallery_wayland_smoke import terminate, wait_for
from gallery_x11_smoke import run
from linux_native_xim_smoke import command


def exercise(binary, logs, env, compositor, _widgets, peer, *_args, expiry_control=False, **_kwargs):
    if peer is None:
        raise RuntimeError("a compiled --replacement-peer is required")
    runtime = Path(env["XDG_RUNTIME_DIR"])
    socket = harness.wait_value(
        compositor, lambda: next((p for p in runtime.glob("wayland-*") if p.is_socket()), None), "No Wayland socket",
    )
    outer = harness.wait_value(
        compositor,
        lambda: re.search(r"(0x[\da-f]+)[^\n]*\b800x560\+", command(env, "xwininfo", "-root", "-children")),
        "No nested Sway output",
    )[1]
    run(env, "windowfocus", "--sync", outer)
    native = dict(env, WAYLAND_DISPLAY=socket.name, WAYLAND_DEBUG="client")
    native.pop("DISPLAY", None)
    log = logs / "client.log"
    peer_trace = logs / "peer.log"

    def read(path):
        return path.read_text(encoding="utf-8", errors="replace")

    with (
        log.open("wb") as app_out,
        peer_trace.open("wb") as peer_out,
        subprocess.Popen([peer], env=native, stdin=subprocess.PIPE, stdout=peer_out, stderr=peer_out) as engine,
        subprocess.Popen([binary], env=native, stdout=app_out, stderr=app_out) as app,
    ):
        def wait_log(path, value, start=0):
            wait_for(app, path, lambda text: value in text[start:], f"Missing {value!r}")

        def send(key):
            engine.stdin.write(key.encode("ascii"))
            engine.stdin.flush()

        def keys(*values):
            run(env, "key", "--delay", "150", *values)

        try:
            wait_log(log, 'zwp_text_input_v3@')
            wait_for(app, log, lambda text: re.search(r"wl_keyboard@\d+\.enter", text), "No keyboard focus")
            keys("Tab")
            wait_log(peer_trace, "context: 0 0 []")
            send("s")
            wait_log(log, 'committed NodeId(2) "Aé前後Z"')
            keys("Left", "Left")
            wait_log(peer_trace, "context: 6 6 [Aé前後Z]")
            if expiry_control:
                offset = len(read(log))
                send("d")
                wait_log(log, 'committed NodeId(2) "AéZ"', offset)
                trace = read(log)[offset:]
                deleted = re.search(r'\[([\d.]+)\].*\.delete_surrounding_text\(3, 3\)', trace)
                applied = re.search(r'\[([\d.]+)\].*\.set_surrounding_text\("AéZ", 3, 3\)', trace)
                if not deleted or not applied:
                    raise RuntimeError("missing standalone delete timing witnesses")
                delay_ms = float(applied[1]) - float(deleted[1])
                if not 40 <= delay_ms <= 2_000:
                    raise RuntimeError(f"standalone delete was not flushed by the bounded wait: {delay_ms:.1f} ms")
                print(f"Standalone delete flushed after {delay_ms:.1f} ms without more input")
                offset = len(read(peer_trace))
                keys("ctrl+z")
                wait_log(peer_trace, "context: 6 6 [Aé前後Z]", offset)
            send("r")
            wait_log(log, 'committed NodeId(2) "Aé界Z"')
            wait_log(peer_trace, "context: 6 6 [Aé界Z]")
            send("x")
            wait_log(log, 'commit_string("must not insert")')
            keys("ctrl+z")
            start = read(log).find('committed NodeId(2) "Aé界Z"')
            wait_log(log, 'committed NodeId(2) "Aé前後Z"', start)
            wait_log(peer_trace, "context: 6 6 [Aé前後Z]", read(peer_trace).find("context: 6 6 [Aé界Z]"))
            send("h")
            wait_log(peer_trace, "held activation serial:")
            after = len(read(peer_trace))
            keys("Tab")
            wait_log(peer_trace, "context: 0 0 []", after)
            send("l")
            wait_log(peer_trace, "late activation roundtrip complete")
            send("f")
            wait_for(app, log, lambda text: re.search(r'^committed NodeId\(3\) "[^"\n]*新界"$', text, re.MULTILINE), "Fresh second-field commit missing")
            edits = [line for line in read(log).splitlines() if line.startswith("committed ")]
            expected = [
                'committed NodeId(2) "Aé前後Z"',
                'committed NodeId(2) "Aé界Z"',
                'committed NodeId(2) "Aé前後Z"',
                'committed NodeId(3) "新界"',
            ]
            if expiry_control:
                expected[1:1] = ['committed NodeId(2) "AéZ"', 'committed NodeId(2) "Aé前後Z"']
            print(harness.late_activation_delivery(read(log), 0), flush=True)
            if edits != expected:
                raise RuntimeError(f"unexpected committed edits: {edits!r}")
            print("Atomic replacement, split-byte rejection, single undo, and fresh second-field control passed.")
        finally:
            terminate(app)
            terminate(engine)


if __name__ == "__main__":
    # Reuse the existing Xvfb/Sway session setup with a different app/observer.
    expiry_control = "--expiry-control" in sys.argv
    if expiry_control:
        sys.argv.remove("--expiry-control")
    harness.exercise = partial(exercise, expiry_control=expiry_control)
    harness.main()
