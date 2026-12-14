"""Exercise the GDBus native-shell probe through out-of-process AT-SPI."""

import argparse
import os
import subprocess
from pathlib import Path

from gallery_atspi_smoke import Atspi, find_named, set_enabled, wait_for
from gallery_wayland_smoke import terminate
from gallery_x11_smoke import run
from linux_native_shell_smoke import BACKGROUND, OFF, ON, TITLE, has_colors, wait_image


def exercise(binary, env):
    with subprocess.Popen([binary, "x11-atspi"], env=env) as shell:
        try:
            window = wait_image(
                shell,
                lambda: run(env, "search", "--onlyvisible", "--name", f"^{TITLE}$"),
                env,
                lambda data: has_colors(data, BACKGROUND, OFF),
                "No visible X11 shell",
            )

            def toggle():
                desktop = Atspi.get_desktop(0)
                for i in range(desktop.get_child_count()):
                    app = desktop.get_child_at_index(i)
                    if app.get_process_id() == shell.pid:
                        return find_named(app, "Toggle probe")
                return None

            node = wait_for(
                shell, toggle, "No external AT-SPI toggle in registered shell"
            )
            if node.get_role() != Atspi.Role.TOGGLE_BUTTON:
                raise RuntimeError("unexpected AT-SPI role")
            if Atspi.Action.get_n_actions(node) != 1:
                raise RuntimeError("toggle did not advertise one AT-SPI action")

            def checked():
                # Exercise the normal client state API with its cache enabled.
                return node.get_state_set().contains(Atspi.StateType.CHECKED)

            def focused():
                return node.get_state_set().contains(Atspi.StateType.FOCUSED)

            if focused() or not node.get_state_set().contains(
                Atspi.StateType.FOCUSABLE
            ):
                raise RuntimeError(
                    "toggle should initially be focusable but not focused"
                )

            for active, color in ((True, ON), (False, OFF)):
                if not Atspi.Action.do_action(node, 0):
                    raise RuntimeError("valid toggle action rejected")
                wait_image(
                    shell,
                    lambda: window,
                    env,
                    lambda data, expected=color: has_colors(data, BACKGROUND, expected),
                    "AT-SPI action did not repaint the real X11 button",
                )
                wait_for(
                    shell,
                    lambda expected=active: checked() == expected,
                    "AT-SPI checked state does not match the retained control",
                )
            run(env, "windowfocus", "--sync", window)
            run(env, "mousemove", "--window", window, "30", "24", "click", "1")
            wait_image(
                shell,
                lambda: window,
                env,
                lambda data: has_colors(data, BACKGROUND, ON),
                "Native pointer click did not update the AT-SPI fixture",
            )
            wait_for(
                shell,
                checked,
                "Pointer action did not update the external AT-SPI state",
            )
            wait_for(shell, focused, "Pointer press did not focus the accessible node")
            with subprocess.Popen([binary, "x11"], env=env) as other:
                try:

                    def other_window():
                        windows = run(
                            env, "search", "--onlyvisible", "--name", f"^{TITLE}$"
                        )
                        return next(
                            (
                                candidate
                                for candidate in windows.splitlines()
                                if candidate != window
                            ),
                            None,
                        )

                    unrelated = wait_for(
                        other, other_window, "No second X11 window to take focus"
                    )
                    run(env, "windowfocus", "--sync", unrelated)
                    wait_for(
                        shell,
                        lambda: not focused(),
                        "Lost window focus left the node focused",
                    )
                    run(env, "windowfocus", "--sync", window)
                    wait_for(shell, focused, "Focus restoration did not update AT-SPI")
                finally:
                    terminate(other)
            print(
                "GDBus: AT-SPI actions, pointer activation, and native focus loss/restoration matched retained state",
                flush=True,
            )
        finally:
            terminate(shell)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    if not os.getenv("DBUS_SESSION_BUS_ADDRESS"):
        parser.error("run from dbus-run-session")
    with subprocess.Popen(
        ["Xvfb", "-screen", "0", "900x650x24", "-nolisten", "tcp", "-displayfd", "1"],
        stdout=subprocess.PIPE,
        text=True,
    ) as xvfb:
        try:
            display = xvfb.stdout.readline().strip()
            if not display.isascii() or not display.isdecimal():
                raise RuntimeError("Xvfb did not supply a display number")
            os.environ["DISPLAY"] = ":" + display
            env = dict(os.environ)
            env.pop("WAYLAND_DISPLAY", None)
            env.pop("WAYLAND_SOCKET", None)
            set_enabled(env)
            Atspi.init()
            exercise(args.binary.resolve(strict=True), env)
        finally:
            terminate(xvfb)


if __name__ == "__main__":
    main()
