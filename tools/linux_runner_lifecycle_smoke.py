"""Drive a desktop runner's shared and scoped callbacks through external AT-SPI."""

import argparse
import json
import os
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

from gallery_atspi_smoke import (
    Atspi,
    find_window,
    press,
    set_enabled,
    wait_for,
    window_node,
)
from gallery_wayland_smoke import terminate
from gallery_x11_smoke import wait_display, wait_window
from linux_native_pair_smoke import send_wm_delete

A = "Runner fixture A"
B = "Runner fixture B"
CHILD = "Runner fixture child"


def exercise(binary, env, native_window, close):
    with subprocess.Popen([binary], env=env) as process:
        try:
            first = native_window(process, A)
            second = native_window(process, B)
            if first == second:
                raise RuntimeError("Initial windows shared a native identity")
            window_node(process, A, "Waiting")
            window_node(process, B, "Waiting")
            press(window_node(process, A, "Advance"))
            window_node(process, A, "Shared 1")
            window_node(process, B, "Waiting")
            close(first)
            wait_for(
                process,
                lambda: find_window(process, A) is None,
                "First AX window survived close",
            )
            press(window_node(process, B, "Advance"))
            window_node(process, B, "Shared 2")
            child = native_window(process, CHILD)
            if child in (first, second):
                raise RuntimeError("Child reused an initial window's native identity")
            close(second)
            wait_for(
                process,
                lambda: find_window(process, B) is None,
                "Second AX window survived close",
            )
            press(window_node(process, CHILD, "Advance"))
            window_node(process, CHILD, "Scoped 1")
            close(child)
            if process.wait(timeout=8) != 0:
                raise RuntimeError("Runner failed after the final native close")
        finally:
            terminate(process)


def x11(binary, env):
    with subprocess.Popen(
        ["Xvfb", "-screen", "0", "1024x768x24", "-nolisten", "tcp", "-displayfd", "1"],
        stdout=subprocess.PIPE,
        text=True,
    ) as server:
        try:
            display = server.stdout.readline().strip()
            if not display.isascii() or not display.isdecimal():
                raise RuntimeError("Xvfb did not supply a display")
            env["DISPLAY"] = f":{display}"
            wait_display(server, env)
            exercise(
                binary,
                env,
                lambda proc, title: wait_window(proc, title, env),
                lambda window: send_wm_delete(window, env["DISPLAY"]),
            )
        finally:
            terminate(server)


def wayland(binary, env, root):
    config = root / "sway.cfg"
    config.write_text(
        "xwayland disable\noutput HEADLESS-1 resolution 1000x740\n", encoding="utf-8"
    )
    sway_env = dict(
        env, WLR_BACKENDS="headless", WLR_RENDERER="pixman", WLR_LIBINPUT_NO_DEVICES="1"
    )
    log = root / "sway.log"
    with (
        log.open("wb") as stream,
        subprocess.Popen(
            ["sway", "--unsupported-gpu", "--config", config],
            env=sway_env,
            stdout=stream,
            stderr=stream,
        ) as compositor,
    ):
        try:

            def socket(pattern):
                return wait_for(
                    compositor,
                    lambda: next(root.glob(pattern), None),
                    f"No Sway socket {pattern}",
                )

            env["WAYLAND_DISPLAY"] = socket("wayland-[0-9]").name
            env["SWAYSOCK"] = str(socket("sway-ipc.*.sock"))

            def command(*args):
                return json.loads(
                    subprocess.check_output(
                        ["swaymsg", "-r", *args], env=env, timeout=6
                    )
                )

            def find_node(process, title):
                def scan():
                    pending = [command("-t", "get_tree")]
                    while pending:
                        node = pending.pop()
                        if node.get("pid") == process.pid and node.get("name") == title:
                            return node["id"]
                        pending.extend(node.get("nodes", ()))
                        pending.extend(node.get("floating_nodes", ()))
                    return None

                return wait_for(process, scan, f"No native Wayland window {title}")

            def close(window):
                if not all(
                    item.get("success") for item in command(f"[con_id={window}] kill")
                ):
                    raise RuntimeError(f"Sway did not close window {window}")

            exercise(binary, env, find_node, close)
        except Exception:
            print(log.read_text(errors="replace"))
            raise
        finally:
            terminate(compositor)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("backend", choices=("x11", "wayland"))
    args = parser.parse_args()
    if not os.getenv("DBUS_SESSION_BUS_ADDRESS"):
        parser.error("run via dbus-run-session")
    binary = args.binary.resolve(strict=True)
    env = os.environ.copy()
    for name in ("DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "SWAYSOCK"):
        env.pop(name, None)
    with TemporaryDirectory(prefix="pixelui-runner-lifecycle-") as runtime:
        env["XDG_RUNTIME_DIR"] = runtime
        set_enabled(env)
        Atspi.init()
        if args.backend == "x11":
            x11(binary, env)
        else:
            wayland(binary, env, Path(runtime))
    print(
        f"{args.backend}: initial windows shared one callback; scoped child survived and final close returned"
    )


if __name__ == "__main__":
    main()
