"""Exercise a Wayland-parented GTK portal with XWayland disabled in nested Sway."""

import argparse
import json
import os
import re
import subprocess
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from gallery_atspi_smoke import Atspi, set_enabled, window_node
from gallery_portal_x11_smoke import OPEN_NAME, SAVE_NAME, TITLE
from gallery_wayland_smoke import HUB, surfaces, terminate, wait_for
from gallery_x11_smoke import run
from linux_native_wayland_ime_smoke import wait_value


def call(env, *args):
    return subprocess.check_output(args, env=env, text=True, timeout=5)


def exercise(binary, logs, root, outer, sway, *, with_clipboard=False):
    native = dict(
        outer, GDK_BACKEND="wayland", GTK_USE_PORTAL="0", WAYLAND_DEBUG="client"
    )
    native.pop("DISPLAY")
    native["WAYLAND_DISPLAY"] = wait_value(
        sway,
        lambda: next((p.name for p in root.glob("wayland-*") if p.is_socket()), None),
        "No native display",
    )
    native["SWAYSOCK"] = str(
        wait_value(
            sway, lambda: next(root.glob("sway-ipc.*.sock"), None), "No Sway IPC"
        )
    )
    outer_window = wait_value(
        sway,
        lambda: re.search(
            r"(0x[\da-f]+)[^\n]*\b800x560\+",
            call(outer, "xwininfo", "-root", "-children"),
        ),
        "No nested compositor window",
    )[1]
    run(outer, "windowfocus", "--sync", outer_window)
    call(
        native,
        "dbus-update-activation-environment",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "XDG_CONFIG_HOME",
        "XDG_CURRENT_DESKTOP",
        "GDK_BACKEND",
        "GTK_USE_PORTAL",
        "LC_ALL",
    )
    if with_clipboard:
        set_enabled(native)
        Atspi.init()
    existing, saving = root / OPEN_NAME, root / SAVE_NAME
    existing.write_text("pixelui portal fixture\n", encoding="utf-8")
    trace, traffic = logs / "gallery.log", logs / "portal-dbus.log"
    with (
        traffic.open("wb") as wire,
        trace.open("wb") as log,
        subprocess.Popen(
            [
                "stdbuf",
                "-oL",
                "dbus-monitor",
                "--session",
                "interface='org.freedesktop.portal.FileChooser'",
                "interface='org.freedesktop.portal.Request'",
            ],
            env=native,
            stdout=wire,
            stderr=wire,
        ) as monitor,
        subprocess.Popen(
            [binary], cwd=root, env=native, stdout=log, stderr=log
        ) as gallery,
    ):

        def focus(title):
            expected_pid = gallery.pid if title in (HUB, TITLE) else None

            def locate():
                work = [json.loads(call(native, "swaymsg", "-t", "get_tree", "-r"))]
                while work:
                    node = work.pop()
                    pid = node.get("pid")
                    # XWayland is disabled here. A native xdg toplevel can have
                    # no app_id; its process and title still identify it.
                    if (
                        node.get("name") == title
                        and node.get("window") is None
                        and isinstance(pid, int)
                        and pid > 0
                        and (expected_pid is None or pid == expected_pid)
                    ):
                        return node["id"]
                    work.extend(node.get("nodes", []) + node.get("floating_nodes", []))
                return None

            node_id = wait_value(gallery, locate, f"No native window named {title!r}")
            response = json.loads(
                call(native, "swaymsg", "-r", f"[con_id={node_id}] focus")
            )
            if not all(item.get("success") for item in response):
                raise RuntimeError(f"Sway focus failed: {response}")
            time.sleep(0.18)

        def choose(path, request_id):
            with subprocess.Popen(
                ["wl-copy", "--foreground", str(path)], env=native
            ) as owner:
                try:
                    wait_value(
                        owner,
                        lambda: call(native, "wl-paste", "-n") == str(path),
                        "No Unicode selection",
                    )
                    run(outer, "key", "ctrl+l")
                    time.sleep(0.35)
                    run(outer, "key", "--delay", "100", "ctrl+a", "ctrl+v")
                    time.sleep(0.25)
                    run(outer, "key", "Return")
                    wait_for(
                        gallery,
                        trace,
                        lambda text: (
                            f'DialogId({request_id}) selected Some("{path.name}")'
                            in text
                        ),
                        f"Gallery did not receive {path.name!r}",
                    )
                finally:
                    terminate(owner)

        try:
            focus(HUB)
            run(outer, "key", "--delay", "50", *(["Tab"] * 12), "Return")
            focus(TITLE)
            run(outer, "key", "--delay", "80", "Tab", "Return")
            focus("Open Unicode file")
            choose(existing, 1)
            focus(TITLE)
            run(outer, "key", "--delay", "80", "Tab", "Return")
            focus("Choose save path")
            choose(saving, 2)
            if saving.exists():
                raise RuntimeError(
                    "A chooser must select a path without creating the file"
                )
            focus(TITLE)
            run(outer, "key", "--delay", "80", "shift+Tab", "Return")
            focus("Open Unicode file")
            run(outer, "key", "Escape")
            wait_for(
                gallery,
                trace,
                lambda text: "DialogId(1): no selection" in text,
                "Escape did not return no selection",
            )
            protocol = trace.read_text(encoding="utf-8", errors="replace")
            parents = surfaces(protocol, TITLE)
            exported = re.findall(
                r"\.export_toplevel\(new id (zxdg_exported_v2@\d+), (wl_surface@\d+)\)",
                protocol,
            )
            handles = set(
                re.findall(r'(zxdg_exported_v2@\d+)\.handle\("([^"]+)"\)', protocol)
            )
            tokens = {
                token
                for object_id, surface in exported
                if surface in parents
                for recorded, token in handles
                if recorded == object_id
            }
            if len(exported) != 3 or len(tokens) != 3:
                raise RuntimeError(
                    "The three chooser requests did not all export the services panel"
                )
            wait_for(
                monitor,
                traffic,
                lambda text: (
                    all(f'string "wayland:{token}"' in text for token in tokens)
                    and all(
                        item in text
                        for item in (
                            "member=OpenFile",
                            "member=SaveFile",
                            existing.as_uri(),
                            saving.as_uri(),
                            "member=Response",
                        )
                    )
                ),
                "No native parent handle or Unicode portal responses",
            )
            print(
                "GTK portal: native Wayland parent, exact Unicode Open/Save paths, Escape cancellation",
                flush=True,
            )
            if with_clipboard:
                focus(TITLE)
                run(outer, "key", "--delay", "80", "Tab", "Tab", "Return")
                window_node(gallery, TITLE, "Copied 前橋後")
                wait_value(
                    gallery,
                    lambda: call(native, "wl-paste", "-n") == "前橋後",
                    "Independent Wayland reader did not receive the application's selection",
                )
                value = "東京😀"
                with subprocess.Popen(
                    ["wl-copy", "--foreground", value], env=native
                ) as owner:
                    try:
                        wait_value(
                            owner,
                            lambda: call(native, "wl-paste", "-n") == value,
                            "No external clipboard source",
                        )
                        run(outer, "key", "--delay", "80", "Tab", "Return")
                        window_node(gallery, TITLE, f"Pasted: {value}")
                    finally:
                        terminate(owner)
                print(
                    "Native Wayland: independent copy and paste matched the exact Unicode values",
                    flush=True,
                )
        finally:
            terminate(gallery)
            terminate(monitor)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--log-dir", type=Path, required=True)
    parser.add_argument(
        "--check-clipboard",
        action="store_true",
        help="Also round-trip real Wayland clipboard text",
    )
    args = parser.parse_args()
    if os.getuid() == 0 or not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
        parser.error("run as non-root in a disposable dbus-run-session")
    logs = args.log_dir.resolve()
    logs.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(prefix="pixelui-wayland-portal-") as directory:
        root = Path(directory)
        (root / "config").mkdir()
        with subprocess.Popen(
            [
                "Xvfb",
                "-screen",
                "0",
                "1024x768x24",
                "-nolisten",
                "tcp",
                "-displayfd",
                "1",
            ],
            stdout=subprocess.PIPE,
            text=True,
        ) as xvfb:
            try:
                display = xvfb.stdout.readline().strip()
                if not display.isascii() or not display.isdecimal():
                    raise RuntimeError("Xvfb did not supply a display number")
                outer = dict(
                    os.environ,
                    DISPLAY=":" + display,
                    WLR_BACKENDS="x11",
                    WLR_RENDERER="pixman",
                    XDG_RUNTIME_DIR=directory,
                    XDG_CONFIG_HOME=str(root / "config"),
                    XDG_CURRENT_DESKTOP="sway",
                    LC_ALL="C.UTF-8",
                )
                for var in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "SWAYSOCK"):
                    outer.pop(var, None)
                config = root / "sway.cfg"
                config.write_text(
                    "xwayland disable\noutput * resolution 800x560\nfocus_follows_mouse no\n",
                    encoding="utf-8",
                )
                with (
                    (logs / "sway.log").open("wb") as output,
                    subprocess.Popen(
                        ["sway", "--unsupported-gpu", "--config", config],
                        env=outer,
                        stdout=output,
                        stderr=output,
                    ) as sway,
                ):
                    try:
                        exercise(
                            args.binary.resolve(strict=True),
                            logs,
                            root,
                            outer,
                            sway,
                            with_clipboard=args.check_clipboard,
                        )
                    finally:
                        terminate(sway)
            finally:
                terminate(xvfb)


if __name__ == "__main__":
    main()
