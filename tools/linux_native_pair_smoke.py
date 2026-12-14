"""Verify two isolated retained windows on one X11 or Wayland connection."""

import argparse
import ctypes as c
import os
import re
import subprocess
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from gallery_wayland_smoke import surfaces, terminate, wait_for
from gallery_x11_smoke import run, wait_display
from linux_native_shell_smoke import (
    BACKGROUND,
    OFF,
    ON,
    TITLE,
    capture,
    has_colors,
    wait_image,
)

PEER = "PixelUI native shell peer"


def see(process, env, window, color):
    return wait_image(
        process,
        lambda: window,
        env,
        lambda data: has_colors(data, BACKGROUND, color),
        f"Expected color {color.hex()} in window {window}",
    )


def send_wm_delete(window, display_name):
    # Send the standard WM_DELETE_WINDOW message from a separate client to
    # our disposable X server. xdotool windowclose instead calls XDestroyWindow.
    class Message(c.Structure):
        _fields_ = [
            ("kind", c.c_int),
            ("serial", c.c_ulong),
            ("send_event", c.c_int),
            ("display", c.c_void_p),
            ("window", c.c_ulong),
            ("message_type", c.c_ulong),
            ("format", c.c_int),
            ("data", c.c_long * 5),
        ]

    class Event(c.Union):
        _fields_ = [("message", Message), ("pad", c.c_long * 24)]

    lib = c.CDLL("libX11.so.6")
    lib.XOpenDisplay.argtypes = (c.c_char_p,)
    lib.XOpenDisplay.restype = c.c_void_p
    lib.XCloseDisplay.argtypes = (c.c_void_p,)
    lib.XInternAtom.argtypes = (c.c_void_p, c.c_char_p, c.c_int)
    lib.XInternAtom.restype = c.c_ulong
    lib.XSendEvent.argtypes = (
        c.c_void_p,
        c.c_ulong,
        c.c_int,
        c.c_long,
        c.POINTER(Event),
    )
    display = lib.XOpenDisplay(display_name.encode())
    if not display:
        raise RuntimeError("No X11 display for WM_DELETE_WINDOW test")
    try:
        event = Event()
        event.message.kind = 33
        event.message.display = display
        event.message.window = int(window)
        event.message.message_type = lib.XInternAtom(display, b"WM_PROTOCOLS", 0)
        event.message.format = 32
        event.message.data[0] = lib.XInternAtom(display, b"WM_DELETE_WINDOW", 0)
        if not lib.XSendEvent(display, int(window), 0, 0, c.byref(event)):
            raise RuntimeError("Failed to send WM_DELETE_WINDOW to probe")
    finally:
        lib.XCloseDisplay(display)


def check_x11(binary, env):
    with subprocess.Popen([binary, "x11-pair"], env=env) as shell:
        try:

            def find(title):
                return wait_image(
                    shell,
                    lambda: run(env, "search", "--onlyvisible", "--name", f"^{title}$"),
                    env,
                    lambda pixels: has_colors(pixels, BACKGROUND, OFF),
                    f"Native X11 top-level {title} missing",
                )

            first, second = find(TITLE), find(PEER)
            run(env, "windowfocus", "--sync", first, "key", "Tab", "Return")
            see(shell, env, first, ON)
            run(
                env,
                "keydown",
                "space",
                "windowfocus",
                "--sync",
                second,
                "keyup",
                "space",
            )
            # Focus loss must cancel the first window's armed key, while a
            # release with no press in the second cannot activate its toggle.
            time.sleep(0.12)
            if not has_colors(capture(first, env), BACKGROUND, ON) or not has_colors(
                capture(second, env), BACKGROUND, OFF
            ):
                raise RuntimeError(
                    "A key pressed in one X11 window leaked across focus"
                )
            run(env, "key", "Tab", "Return")
            see(shell, env, second, ON)
            run(env, "windowsize", "--sync", second, "304", "176")
            wait_image(
                shell,
                lambda: second,
                env,
                lambda data: (
                    len(data) == 304 * 176 * 3 and has_colors(data, BACKGROUND, ON)
                ),
                "X11 second window did not repaint after resize",
            )
            if len(capture(first, env)) != 208 * 128 * 3:
                raise RuntimeError("X11 resize changed the other window's extent")
            send_wm_delete(second, env["DISPLAY"])
            deadline = time.monotonic() + 6
            while True:
                try:
                    run(env, "getwindowname", second)
                except subprocess.CalledProcessError:
                    break
                if time.monotonic() >= deadline:
                    raise RuntimeError("The peer survived WM_DELETE_WINDOW")
                time.sleep(0.04)
            run(env, "windowfocus", "--sync", first, "key", "Return")
            see(shell, env, first, OFF)
            run(env, "windowclose", first)
            if shell.wait(timeout=5) != 0:
                raise RuntimeError(
                    "X11 loop did not exit normally after the last window"
                )
            print(
                "X11: isolated focus and resize, WM_DELETE_WINDOW, survivor repainted, last DestroyNotify exited",
                flush=True,
            )
        finally:
            terminate(shell)


def check_wayland(binary, env, directory):
    config = directory / "weston-pair.ini"
    config.write_text(
        "[output]\nname=screen0\napp-ids=org.pixelui.native-shell-probe\n"
        "[output]\nname=screen1\napp-ids=org.pixelui.native-shell-peer\n",
        encoding="utf-8",
    )
    log = directory / "weston-pair.log"
    with (
        log.open("wb") as stderr,
        subprocess.Popen(
            [
                "weston",
                "--backend=x11-backend.so",
                "--use-pixman",
                "--shell=kiosk-shell.so",
                f"--config={config.resolve()}",
                "--socket=pair-only",
                "--width=320",
                "--height=200",
                "--scale=2",
                "--output-count=2",
            ],
            env=env,
            stdout=stderr,
            stderr=stderr,
        ) as weston,
    ):
        try:

            def host_windows(text):
                ids = re.findall(r"x11 output[^\n]*window id\s+(\d+)", text)
                return ids if len(ids) == 2 else None

            first, second = wait_for(
                weston, log, host_windows, "Missing separate Weston output windows"
            )
            run(
                env,
                "windowmove",
                "--sync",
                first,
                "10",
                "10",
                "windowmove",
                "--sync",
                second,
                "380",
                "10",
            )
            run(env, "windowfocus", "--sync", first)
            native = dict(env, WAYLAND_DISPLAY="pair-only", WAYLAND_DEBUG="client")
            native.pop("DISPLAY", None)
            trace = directory / "wayland-pair.log"
            with (
                trace.open("wb") as out,
                subprocess.Popen(
                    [binary, "wayland-pair"], env=native, stderr=out
                ) as shell,
            ):
                try:

                    def client_windows(text):
                        first_ids, second_ids = (
                            surfaces(text, TITLE),
                            surfaces(text, PEER),
                        )
                        return (
                            (next(iter(first_ids)), next(iter(second_ids)))
                            if len(first_ids) == len(second_ids) == 1
                            else None
                        )

                    surface_a, surface_b = wait_for(
                        shell,
                        trace,
                        client_windows,
                        "Two native SHM surfaces not observed",
                    )
                    if surface_a == surface_b:
                        raise RuntimeError("Two native top-levels shared a wl_surface")
                    see(shell, env, first, OFF)
                    see(shell, env, second, OFF)
                    run(env, "mousemove", "--window", first, "42", "36", "click", "1")
                    see(shell, env, first, ON)
                    if not has_colors(capture(second, env), BACKGROUND, OFF):
                        raise RuntimeError(
                            "The first Wayland click changed the peer window"
                        )
                    run(
                        env,
                        "windowfocus",
                        "--sync",
                        second,
                        "mousemove",
                        "--window",
                        second,
                        "42",
                        "36",
                        "click",
                        "1",
                    )
                    see(shell, env, second, ON)
                    run(env, "key", "Return")
                    see(shell, env, second, OFF)
                    if not has_colors(capture(first, env), BACKGROUND, ON):
                        raise RuntimeError(
                            "The peer's Wayland key changed the first window"
                        )
                    run(env, "key", "Escape")
                    wait_for(
                        shell,
                        trace,
                        lambda text: f"{surface_b}.destroy()" in text,
                        "Peer did not close on Escape",
                    )
                    run(
                        env,
                        "windowfocus",
                        "--sync",
                        first,
                        "mousemove",
                        "--window",
                        first,
                        "42",
                        "36",
                        "click",
                        "1",
                    )
                    see(shell, env, first, OFF)
                    run(env, "key", "Escape")
                    if shell.wait(timeout=5) != 0:
                        raise RuntimeError(
                            "Wayland loop did not exit normally after closing the last surface"
                        )
                    print(
                        "Wayland: separate native SHM top-levels, isolated focus and clicks, surviving surface repainted",
                        flush=True,
                    )
                finally:
                    terminate(shell)
        finally:
            terminate(weston)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--log-dir", type=Path, required=True)
    args = parser.parse_args()
    args.log_dir.mkdir(parents=True, exist_ok=True)
    binary = args.binary.resolve(strict=True)
    with (
        TemporaryDirectory(prefix="pixelui-shell-pair-") as runtime,
        subprocess.Popen(
            [
                "Xvfb",
                "-screen",
                "0",
                "1000x650x24",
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
                raise RuntimeError("Xvfb did not supply its display number")
            os.environ["DISPLAY"] = f":{display}"
            env = dict(os.environ, XDG_RUNTIME_DIR=runtime)
            env.pop("WAYLAND_DISPLAY", None)
            env.pop("WAYLAND_SOCKET", None)
            wait_display(xvfb, env)
            check_x11(binary, env)
            check_wayland(binary, env, args.log_dir)
        finally:
            terminate(xvfb)


if __name__ == "__main__":
    main()
