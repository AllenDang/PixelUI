"""Check native retained frames, click capture, resize, and integer DPI in isolation."""

import argparse
import os
import re
import subprocess
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from gallery_wayland_smoke import surfaces, terminate, wait_for
from gallery_x11_smoke import run

TITLE = "PixelUI native shell probe"
BACKGROUND = bytes.fromhex("59495d")
OFF = bytes.fromhex("b96955")
ON = bytes.fromhex("40a876")


def capture(window, env):
    return subprocess.run(
        ["import", "-window", window, "-depth", "8", "rgb:-"],
        env=env,
        check=True,
        capture_output=True,
        timeout=3,
    ).stdout


def wait_image(process, target, env, predicate, description):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline and process.poll() is None:
        try:
            if window := target():
                pixels = capture(window, env)
                if predicate(pixels):
                    return window
        except subprocess.CalledProcessError:
            pass
        time.sleep(0.04)
    raise RuntimeError(f"{description}; process status {process.poll()}")


def has_colors(data, first, second):
    return data.count(first) > 100 and data.count(second) > 100


def check_keyboard(proc, env, window):
    run(env, "key", "Return")
    time.sleep(0.12)
    if not has_colors(capture(window, env), BACKGROUND, OFF):
        raise RuntimeError("Return activated a control before it took keyboard focus")
    run(env, "key", "Tab", "Return")
    wait_image(
        proc,
        lambda: window,
        env,
        lambda data: has_colors(data, BACKGROUND, ON),
        "Tab/Return did not focus and activate the retained button",
    )
    run(env, "key", "shift+Tab", "space")
    wait_image(
        proc,
        lambda: window,
        env,
        lambda data: has_colors(data, BACKGROUND, OFF),
        "Shift+Tab/Space did not activate the retained button",
    )


def check_x11(binary, env):
    with subprocess.Popen([binary, "x11"], env=env) as x11:
        try:
            window = wait_image(
                x11,
                lambda: run(env, "search", "--onlyvisible", "--name", f"^{TITLE}$"),
                env,
                lambda data: has_colors(data, BACKGROUND, OFF),
                "X11 did not show the first retained frame",
            )
            run(env, "windowfocus", "--sync", window)
            check_keyboard(x11, env, window)
            run(env, "mousemove", "--window", window, "30", "24", "mousedown", "1")
            run(env, "mousemove", "--window", window, "160", "90", "mouseup", "1")
            time.sleep(0.12)
            if not has_colors(capture(window, env), BACKGROUND, OFF):
                raise RuntimeError("release outside the captured button changed it")
            run(env, "mousemove", "--window", window, "30", "24", "click", "1")
            wait_image(
                x11,
                lambda: window,
                env,
                lambda data: has_colors(data, BACKGROUND, ON),
                "X11 click did not route through the retained button",
            )
            run(env, "windowsize", "--sync", window, "304", "176")

            def grown(data):
                inside = (45 * 304 + 125) * 3
                edge = (172 * 304 + 300) * 3
                return (
                    len(data) == 304 * 176 * 3
                    and data[inside : inside + 3] == ON
                    and data[edge : edge + 3] == BACKGROUND
                )

            wait_image(
                x11,
                lambda: window,
                env,
                grown,
                "X11 resize did not arrange and repaint new pixels",
            )
            print(
                "X11: keyboard activation, outside-release capture, click, and resize to 304×176",
                flush=True,
            )
        finally:
            terminate(x11)


def check_wayland(binary, env, directory):
    compositor_log = directory / "weston.log"
    with (
        compositor_log.open("wb") as out,
        subprocess.Popen(
            [
                "weston",
                "--backend=x11-backend.so",
                "--use-pixman",
                "--shell=kiosk-shell.so",
                "--socket=probe-only-wayland",
                "--width=360",
                "--height=240",
                "--scale=2",
            ],
            stdout=out,
            stderr=out,
            env=env,
        ) as compositor,
    ):
        try:
            outer = wait_for(
                compositor,
                compositor_log,
                lambda text: re.search(r"x11 output[^\n]*window id\s+(\d+)", text),
                "Weston did not map a window",
            )[1]
            run(env, "windowfocus", "--sync", outer)
            native = dict(
                env, WAYLAND_DISPLAY="probe-only-wayland", WAYLAND_DEBUG="client"
            )
            native.pop("DISPLAY", None)
            trace = directory / "wayland.log"
            with (
                trace.open("wb") as stderr,
                subprocess.Popen(
                    [binary, "wayland"], env=native, stderr=stderr
                ) as wayland,
            ):
                try:
                    wait_for(
                        wayland,
                        trace,
                        lambda text: (
                            surfaces(text, TITLE) and ".set_buffer_scale(2)" in text
                        ),
                        "No native Wayland 2× SHM commit",
                    )
                    wait_image(
                        wayland,
                        lambda: outer,
                        env,
                        lambda data: has_colors(data, BACKGROUND, OFF),
                        "No visible Wayland retained frame",
                    )
                    check_keyboard(wayland, env, outer)
                    prior = trace.read_text(encoding="utf-8", errors="replace")
                    run(env, "mousemove", "--window", outer, "42", "36", "click", "1")
                    wait_image(
                        wayland,
                        lambda: outer,
                        env,
                        lambda data: has_colors(data, BACKGROUND, ON),
                        "Wayland 2× pointer input did not hit the retained button",
                    )
                    log = trace.read_text(encoding="utf-8", errors="replace")
                    if not re.search(
                        r"\.damage_buffer\(16, 16, \d+, \d+\)", log[len(prior) :]
                    ):
                        raise RuntimeError(
                            "Wayland button submitted no partial physical-pixel damage"
                        )
                    commits = log.count(".commit()")
                    time.sleep(0.25)
                    if (
                        trace.read_text(encoding="utf-8", errors="replace").count(
                            ".commit()"
                        )
                        != commits
                    ):
                        raise RuntimeError(
                            "Wayland shell submitted again without a change"
                        )
                    allocations = re.findall(
                        r"\.create_buffer\(new id wl_buffer@\d+, 0, 720, 480,", log
                    )
                    if not 1 <= len(allocations) <= 2:
                        raise RuntimeError("did not reuse the stable 2× SHM slots")
                    busy = set()
                    attaches = 0
                    for line in log.splitlines():
                        if attached := re.search(r"\.attach\(wl_buffer@(\d+),", line):
                            key = attached[1]
                            if key in busy:
                                raise RuntimeError(
                                    "committed a buffer before its release"
                                )
                            busy.add(key)
                            attaches += 1
                        elif released := re.search(
                            r"wl_buffer@(\d+)\.release\(\)", line
                        ):
                            busy.discard(released[1])
                    if attaches < 4:
                        raise RuntimeError("not enough commits to verify buffer reuse")
                    print(
                        "Wayland: native 2× SHM reuse after release, keyboard activation, click, partial damage, and no idle commits",
                        flush=True,
                    )
                finally:
                    terminate(wayland)
        finally:
            terminate(compositor)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--log-dir", type=Path, required=True)
    args = parser.parse_args()
    args.log_dir.mkdir(parents=True, exist_ok=True)
    with (
        TemporaryDirectory(prefix="pixelui-native-shell-") as runtime,
        subprocess.Popen(
            [
                "Xvfb",
                "-screen",
                "0",
                "900x650x24",
                "-nolisten",
                "tcp",
                "-displayfd",
                "1",
            ],
            stdout=subprocess.PIPE,
            text=True,
        ) as xvfb,
    ):
        try:
            display = xvfb.stdout.readline().strip()
            if not display.isascii() or not display.isdecimal():
                raise RuntimeError("Xvfb did not supply a display number")
            env = dict(os.environ, DISPLAY=":" + display, XDG_RUNTIME_DIR=runtime)
            env.pop("WAYLAND_DISPLAY", None)
            env.pop("WAYLAND_SOCKET", None)
            binary = args.binary.resolve(strict=True)
            check_x11(binary, env)
            check_wayland(binary, env, args.log_dir)
        finally:
            terminate(xvfb)


if __name__ == "__main__":
    main()
