"""Open each Gallery panel with real X11 keyboard events on a disposable X server."""

import argparse
import os
import subprocess
import time
from pathlib import Path

TITLES = (
    "PixelUI — Indicators",
    "PixelUI — Commands",
    "PixelUI — Calendar",
    "PixelUI — Color picker",
    "PixelUI — Text fields",
    "PixelUI — Text forms",
    "PixelUI — Navigation",
    "PixelUI — Table",
    "PixelUI — Outline",
    "PixelUI Scroll and Grid",
    "pixelui — Cinder Desk",
    "pixelui — Desktop services",
)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument(
        "--check-expose",
        action="store_true",
        help="Use python-xlib to verify X server exposure repairs on the private Xvfb",
    )
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with subprocess.Popen(
        ["Xvfb", "-screen", "0", "1280x900x24", "-nolisten", "tcp", "-displayfd", "1"],
        stdout=subprocess.PIPE,
        text=True,
    ) as server:
        try:
            display = server.stdout.readline().strip()
            if not display.isascii() or not display.isdecimal():
                raise RuntimeError("Xvfb did not supply a display number")
            env = dict(os.environ, DISPLAY=":" + display, WINIT_UNIX_BACKEND="x11")
            env.pop("WAYLAND_DISPLAY", None)
            env.pop("WAYLAND_SOCKET", None)
            wait_display(server, env)
            for index, title in enumerate(TITLES):
                with subprocess.Popen([str(binary)], env=env) as gallery:
                    try:
                        hub = wait_window(gallery, "PixelUI — Gallery", env)
                        run(env, "windowfocus", "--sync", hub)
                        time.sleep(
                            0.25
                        )  # Wait for initial arrangement after native mapping.
                        if index == 0 and args.check_expose:
                            check_expose(gallery, env, hub)
                        run(
                            env,
                            "key",
                            "--delay",
                            "40",
                            *(["Tab"] * (index + 1)),
                            "Return",
                        )
                        next_window = wait_window(gallery, title, env)
                        if hub == next_window or hub != wait_window(
                            gallery, "PixelUI — Gallery", env
                        ):
                            raise RuntimeError(
                                "Expected a second window, not a replacement hub"
                            )
                        print(
                            f"{index + 1:02d}: {title} mapped beside the hub",
                            flush=True,
                        )
                    finally:
                        if gallery.poll() is None:
                            gallery.terminate()
        finally:
            if server.poll() is None:
                server.terminate()


def check_expose(gallery, env, hub):
    from Xlib import X, display

    connection = display.Display(env["DISPLAY"])
    window = connection.create_resource_object("window", int(hub))
    area = (24, 40, 83, 47)

    def capture():
        return window.get_image(*area, X.ZPixmap, 0xFFFFFFFF).data

    try:
        expected = capture()
        if len(set(expected)) < 3:
            raise RuntimeError(
                "Gallery had not rendered when the exposure target was sampled"
            )
        gc = window.create_gc(foreground=0xFF00FF)
        for _ in range(4):
            # Disturb server-side pixels on this fixture's own window, then
            # request a real Expose without changing the retained model.
            window.fill_rectangle(gc, *area)
            connection.sync()
            if capture() == expected:
                raise RuntimeError("Xvfb did not overwrite the exposure target")
            window.clear_area(*area, exposures=True)
            connection.flush()
            deadline = time.monotonic() + 4
            while gallery.poll() is None:
                if capture() == expected:
                    break
                if time.monotonic() >= deadline:
                    raise RuntimeError(
                        "X11 Expose did not restore the original pixel bytes"
                    )
                time.sleep(0.01)
            else:
                raise RuntimeError(
                    f"Gallery exited while processing Expose: {gallery.returncode}"
                )
    finally:
        connection.close()
    print("Four real X11 Expose events restored identical pixel bytes", flush=True)


def run(env, *args):
    return subprocess.run(
        ["xdotool", *args],
        env=env,
        text=True,
        check=True,
        capture_output=True,
        timeout=5,
    ).stdout.strip()


def wait_display(server, env):
    # -displayfd can be readable before a separate client can connect to
    # the local socket, especially on an emulated Linux host.
    deadline = time.monotonic() + 5
    while server.poll() is None and (left := deadline - time.monotonic()) > 0:
        try:
            ready = subprocess.run(
                ["xdotool", "getdisplaygeometry"],
                env=env,
                timeout=min(left, 2),
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                check=False,
            )
            if ready.returncode == 0:
                return
        except subprocess.TimeoutExpired:
            pass
        time.sleep(0.05)
    raise RuntimeError(
        f"Xvfb {env['DISPLAY']} never accepted a connection; exit status: {server.poll()}"
    )


def wait_window(process, title, env):
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline and process.poll() is None:
        try:
            for window in run(
                env, "search", "--onlyvisible", "--name", "."
            ).splitlines():
                if (
                    run(env, "getwindowpid", window) == str(process.pid)
                    and run(env, "getwindowname", window) == title
                ):
                    return window
        except subprocess.CalledProcessError:
            pass
        time.sleep(0.04)
    raise RuntimeError(
        f"No mapped {title!r} window; Gallery exit status: {process.poll()}"
    )


if __name__ == "__main__":
    main()
