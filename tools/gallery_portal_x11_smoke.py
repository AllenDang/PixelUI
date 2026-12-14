"""Verify real XDG GTK portal choices from the ordinary Gallery on disposable X11."""

import argparse
import os
import re
import subprocess
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from gallery_atspi_smoke import Atspi, find_named, set_enabled, wait_for
from gallery_wayland_smoke import terminate
from gallery_wayland_smoke import wait_for as wait_log
from gallery_x11_smoke import run, wait_window

TITLE = "pixelui — Desktop services"
OPEN_NAME = "像素 서울 東京 😀.txt"
SAVE_NAME = "前橋後 새 저장 😀.txt"


def press(gallery, label):
    def control():
        desktop = Atspi.get_desktop(0)
        for index in range(desktop.get_child_count()):
            app = desktop.get_child_at_index(index)
            if app.get_process_id() == gallery.pid:
                return find_named(app, label)
        return None

    button = wait_for(gallery, control, f"No external AT-SPI button {label!r}")
    if not Atspi.Action.do_action(button, 0):
        raise RuntimeError(f"AT-SPI action rejected by {label!r}")


def visible_dialogs(env, title):
    try:
        result = run(env, "search", "--onlyvisible", "--name", f"^{re.escape(title)}$")
    except subprocess.CalledProcessError:
        return []
    return result.splitlines()


def find_dialog(gallery, env, title):
    dialog = wait_for(
        gallery,
        lambda: next(iter(visible_dialogs(env, title)), None),
        f"The GTK portal did not map {title!r}",
    )
    run(env, "windowfocus", "--sync", dialog)
    return dialog


def wait_dialog_closed(gallery, env, title, dialog):
    # The portal response may reach the app before GTK unmaps the chooser.
    # In that interval it can still intercept a click intended for the panel.
    wait_for(
        gallery,
        lambda: dialog not in visible_dialogs(env, title),
        f"The GTK portal did not unmap {title!r}",
    )


def enter_path(gallery, env, dialog, path, trace, request_id):
    # xdotool's generated keymaps are not a reliable way to type supplementary
    # Unicode. Use the real X11 clipboard selection and the dialog's paste key.
    with subprocess.Popen(
        ["xclip", "-quiet", "-selection", "clipboard"],
        env=env,
        stdin=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    ) as owner:
        try:
            owner.stdin.write(str(path).encode())
            owner.stdin.close()
            for _ in range(40):
                check = subprocess.run(
                    ["xclip", "-selection", "clipboard", "-o"],
                    env=env,
                    capture_output=True,
                    timeout=3,
                    check=False,
                )
                if check.stdout == str(path).encode():
                    break
                time.sleep(0.04)
            else:
                raise RuntimeError(
                    "Could not offer the Unicode path on the X11 clipboard"
                )
            run(env, "windowfocus", "--sync", dialog)
            # WindowServer visibility may precede GTK's location entry and its
            # async directory model. Keep the selection owner through response.
            time.sleep(0.35)
            run(env, "key", "ctrl+l")
            time.sleep(0.25)
            run(env, "key", "--delay", "120", "ctrl+a", "ctrl+v")
            time.sleep(0.25)
            run(env, "key", "Return")
            wait_log(
                gallery,
                trace,
                lambda text: (
                    f'DialogId({request_id}) selected Some("{path.name}")' in text
                ),
                f"Gallery did not receive {path.name!r} from the real XDG portal",
            )
        finally:
            terminate(owner)


def exercise(binary, env, fixtures, logs, native_input):
    existing = fixtures / OPEN_NAME
    existing.write_text("pixelui portal fixture\n", encoding="utf-8")
    saving = fixtures / SAVE_NAME
    trace = logs / "gallery.log"
    traffic = logs / "portal-dbus.log"
    with (
        trace.open("wb") as out,
        traffic.open("wb") as bus,
        subprocess.Popen(
            [
                "stdbuf",
                "-oL",
                "dbus-monitor",
                "--session",
                "interface='org.freedesktop.portal.FileChooser'",
                "interface='org.freedesktop.portal.Request'",
            ],
            stdout=bus,
            stderr=bus,
            env=env,
        ) as monitor,
        subprocess.Popen(
            [binary], cwd=fixtures, env=env, stdout=out, stderr=out
        ) as gallery,
    ):
        try:
            hub = wait_window(gallery, "PixelUI — Gallery", env)
            if native_input:
                run(
                    env,
                    "windowfocus",
                    "--sync",
                    hub,
                    "key",
                    "--delay",
                    "40",
                    *(["Tab"] * 12),
                    "Return",
                )
            else:
                press(gallery, "Clipboard & files")
            panel = wait_window(gallery, TITLE, env)

            def activate(label, x, y):
                if native_input:
                    run(
                        env,
                        "windowfocus",
                        "--sync",
                        panel,
                        "mousemove",
                        "--window",
                        panel,
                        str(x),
                        str(y),
                        "click",
                        "1",
                    )
                else:
                    press(gallery, label)

            activate("Open…", 45, 20)
            dialog = find_dialog(gallery, env, "Open Unicode file")
            enter_path(gallery, env, dialog, existing, trace, 1)
            wait_dialog_closed(gallery, env, "Open Unicode file", dialog)
            activate("Save as…", 220, 20)
            dialog = find_dialog(gallery, env, "Choose save path")
            enter_path(gallery, env, dialog, saving, trace, 2)
            wait_dialog_closed(gallery, env, "Choose save path", dialog)
            if saving.exists():
                raise RuntimeError(
                    "A chooser should return a path without writing the application file"
                )
            activate("Open…", 45, 20)
            dialog = find_dialog(gallery, env, "Open Unicode file")
            run(env, "key", "Escape")
            wait_log(
                gallery,
                trace,
                lambda text: "DialogId(1): no selection" in text,
                "Escape did not complete without a selected path",
            )
            wait_dialog_closed(gallery, env, "Open Unicode file", dialog)
            wait_log(
                monitor,
                traffic,
                lambda text: all(
                    term in text
                    for term in (
                        "member=OpenFile",
                        "member=SaveFile",
                        'string "x11:',
                        existing.as_uri(),
                        saving.as_uri(),
                        "member=Response",
                    )
                ),
                "The real FileChooser requests, parent and Unicode response URIs were not all observed",
            )
            if native_input:
                activate("Copy 前橋後", 45, 82)
                wait_log(
                    gallery,
                    trace,
                    lambda text: "copy: Ok(true)" in text,
                    "Gallery clipboard button did not copy",
                )
                copied = subprocess.check_output(
                    ["xclip", "-selection", "clipboard", "-o"], env=env, timeout=4
                )
                if copied != "前橋後".encode():
                    raise RuntimeError(
                        "An independent X11 client read the wrong Unicode selection"
                    )
                with subprocess.Popen(
                    ["xclip", "-quiet", "-selection", "clipboard"],
                    env=env,
                    stdin=subprocess.PIPE,
                    stderr=subprocess.DEVNULL,
                ) as owner:
                    try:
                        owner.stdin.write("像素 서울 東京 😀".encode())
                        owner.stdin.close()
                        time.sleep(0.15)
                        activate("Paste text", 220, 82)
                        wait_log(
                            gallery,
                            trace,
                            lambda text: "paste: Ok(true)" in text,
                            "Gallery did not paste from the separate X11 owner",
                        )
                    finally:
                        terminate(owner)
                print(
                    "X11: an independent client read the exact copied Unicode and Gallery accepted external paste",
                    flush=True,
                )
            print(
                "GTK XDG portal: Gallery Open and Save returned exact Unicode paths; Escape canceled; X11 parent observed",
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
        "--native-input",
        action="store_true",
        help="drive the experimental X11 runner without its pending AT-SPI adapter",
    )
    args = parser.parse_args()
    if not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
        parser.error("run from a disposable dbus-run-session")
    args.log_dir.mkdir(parents=True, exist_ok=True)
    binary = args.binary.resolve(strict=True)
    with (
        TemporaryDirectory(prefix="pixelui-gallery-portal-") as runtime,
        subprocess.Popen(
            [
                "Xvfb",
                "-screen",
                "0",
                "1100x800x24",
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
            root = Path(runtime)
            os.environ["DISPLAY"] = f":{display}"
            fixtures = root / "file fixtures"
            fixtures.mkdir()
            env = dict(
                os.environ,
                LC_ALL="C.UTF-8",
                XDG_RUNTIME_DIR=runtime,
                XDG_CURRENT_DESKTOP="GNOME",
                XDG_CONFIG_HOME=str(root / "config"),
                XDG_DATA_HOME=str(root / "data"),
                GDK_BACKEND="x11",
                GTK_USE_PORTAL="0",
                WINIT_UNIX_BACKEND="x11",
            )
            env.pop("WAYLAND_DISPLAY", None)
            env.pop("WAYLAND_SOCKET", None)
            subprocess.run(
                [
                    "dbus-update-activation-environment",
                    "DISPLAY",
                    "XDG_RUNTIME_DIR",
                    "XDG_CURRENT_DESKTOP",
                    "GDK_BACKEND",
                    "GTK_USE_PORTAL",
                    "LC_ALL",
                    "XDG_CONFIG_HOME",
                    "XDG_DATA_HOME",
                ],
                env=env,
                check=True,
                timeout=5,
            )
            if not args.native_input:
                set_enabled(env)
                Atspi.init()
            exercise(binary, env, fixtures, args.log_dir, args.native_input)
        finally:
            terminate(xvfb)


if __name__ == "__main__":
    main()
