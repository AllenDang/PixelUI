"""Exercise clipboard shortcuts against independent Linux clipboard peers."""

import os
import re
import signal
import subprocess
from contextlib import ExitStack

from gallery_wayland_smoke import terminate


def exercise_clipboard_shortcuts(app, env, keys, document, wait, *, wayland_trace=None):
    if wayland_trace is not None:
        offer = ["wl-copy", "--foreground", "--type", "text/plain;charset=utf-8"]
        request = ["wl-paste", "--no-newline"]
    else:
        offer = ["xclip", "-quiet", "-selection", "clipboard", "-in"]
        request = ["xclip", "-selection", "clipboard", "-out"]

    def clipboard_equals(expected):
        try:
            result = subprocess.run(
                request, env=env, capture_output=True, timeout=2, check=False
            )
        except subprocess.TimeoutExpired:
            return False
        return result.returncode == 0 and result.stdout == expected.encode()

    with ExitStack() as clean:

        def seed(value):
            peer = subprocess.Popen(
                offer,
                env=env,
                stdin=subprocess.PIPE,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            clean.callback(terminate, peer)
            peer.stdin.write(value.encode())
            peer.stdin.close()
            wait(
                app,
                lambda: clipboard_equals(value),
                "The independent clipboard did not publish its value",
            )

        value = "前橋 서울 😀"
        seed(value)
        keys("ctrl+a", "ctrl+v")
        document(value)
        seed("clipboard before Copy")
        keys("ctrl+a", "ctrl+c")
        wait(
            app,
            lambda: clipboard_equals(value),
            "Ctrl+C did not publish the selected document",
        )
        document(value)
        seed("clipboard before Cut")
        keys("ctrl+x")
        document("")
        wait(
            app,
            lambda: clipboard_equals(value),
            "Ctrl+X did not publish the selected document",
        )
        keys("ctrl+z")
        document(value)
        if wayland_trace is not None:
            seed("clipboard before queued Cut")
            # Queue multiple ordinary key events at the compositor before the
            # Gallery's event loop can read them; do not change native focus.
            os.kill(app.pid, signal.SIGSTOP)
            try:
                keys("ctrl+a", "ctrl+x", "1")
            finally:
                os.kill(app.pid, signal.SIGCONT)
            document("1")
            wait(
                app,
                lambda: clipboard_equals(value),
                "Queued Cut did not copy the original selection",
            )
            print("Queued Wayland Cut preceded the following digit", flush=True)
            seed("old external offer before queued Cut and Paste")
            offset = len(wayland_trace.read_bytes())
            os.kill(app.pid, signal.SIGSTOP)
            try:
                keys("ctrl+a", "ctrl+x", "ctrl+v", "2")
            finally:
                os.kill(app.pid, signal.SIGCONT)
            document("12")
            wait(app, lambda: clipboard_equals("1"), "Queued Paste did not preserve the preceding local clipboard write")
            cut_trace = wayland_trace.read_bytes()[offset:]
            # Linux evdev KEY_X = 45; the final parameter is Pressed = 1.
            presses = re.findall(rb"wl_keyboard@\d+\.key\((\d+), \d+, 45, 1\)", cut_trace)
            writes = re.findall(rb"wl_data_device@\d+\.set_selection\(wl_data_source@\d+, (\d+)\)", cut_trace)
            if len(writes) != 1 or set(presses) != set(writes):
                raise RuntimeError(f"Cut did not use its own key serial: press {presses}, write {writes}")
            print("Queued Wayland Cut/Paste reused the local write before echo, using the Cut press serial", flush=True)
    print(
        "Native editor shortcuts pasted, copied and cut exact external Unicode text; one undo restored the cut",
        flush=True,
    )


def exercise_search_keys(app, keys, document, wait, submissions, *, hold_return=None):
    before = int(submissions())
    if hold_return is None:
        # SearchSubmitted uses the same pending slot as TextChanged. Two
        # presses in one display batch must run two real Gallery callbacks.
        os.kill(app.pid, signal.SIGSTOP)
        try:
            keys("Return", "Return")
        finally:
            os.kill(app.pid, signal.SIGCONT)
        expected = (before + 2) % 11
    else:
        hold_return()
        wait(app, lambda: submissions() == (before + 1) % 11, "Holding Return did not submit exactly once")
        keys("Return")
        expected = (before + 2) % 11
    wait(
        app,
        lambda: submissions() == expected,
        "Search did not deliver all Enter callbacks",
    )
    if hold_return is not None:
        print("Held X11 Return submitted once; a fresh press submitted again", flush=True)
    keys("Escape")
    document("")
    print("Idle Search submitted Enter and cleared on Escape", flush=True)
