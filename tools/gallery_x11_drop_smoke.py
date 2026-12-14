"""Send a real GTK XDND copy into the services panel on disposable X11."""

import argparse
import os
import subprocess
import sys
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from gallery_x11_smoke import run, wait_display, wait_window

SOURCE = "Independent GTK XDND source"
NAME = "前橋後 서울 東京 😀.txt"


def gtk_source(uri):
    import gi

    gi.require_version("Gtk", "3.0")
    gi.require_version("Gdk", "3.0")
    from gi.repository import Gdk, Gtk

    window = Gtk.Window(title=SOURCE)
    window.move(970, 220)
    window.set_default_size(150, 90)
    button = Gtk.Button(label="Drag local file")
    button.drag_source_set(
        Gdk.ModifierType.BUTTON1_MASK,
        [Gtk.TargetEntry.new("text/uri-list", 0, 1)],
        Gdk.DragAction.COPY,
    )

    def data_get(_widget, _context, selection, _info, _timestamp):
        selection.set_uris([uri])
        print("GTK offered URI", flush=True)

    button.connect("drag-data-get", data_get)
    button.connect(
        "drag-failed", lambda *_: print("GTK drop rejected", flush=True) or False
    )
    button.connect(
        "drag-end",
        lambda _w, ctx: print(
            f"GTK drag completed: {Gdk.drag_drop_succeeded(ctx)}", flush=True
        ),
    )
    window.add(button)
    window.show_all()
    Gtk.main()


def stop(process):
    if process.poll() is None:
        process.terminate()
        process.wait(timeout=5)


def exercise_drag(env, target, uri, trace):
    with (
        trace.open("wb") as output,
        subprocess.Popen(
            [sys.executable, __file__, "--source", uri],
            env=env,
            stdout=output,
            stderr=output,
        ) as source,
    ):
        try:
            drag = run(
                env, "search", "--sync", "--onlyvisible", "--name", f"^{SOURCE}$"
            )
            # Drag across the source's threshold before leaving its top-level.
            run(env, "mousemove", "--window", drag, "60", "42", "mousedown", "1")
            for x in [50, 35, 10]:
                run(env, "mousemove", "--window", drag, str(x), "42")
                time.sleep(0.12)
            for x in [400, 320, 210]:
                run(env, "mousemove", "--window", target, str(x), "120")
                time.sleep(0.18)
            run(env, "mouseup", "1")
            deadline = time.monotonic() + 3
            while time.monotonic() < deadline and source.poll() is None:
                report = trace.read_text(encoding="utf-8")
                if "GTK offered URI" in report and "GTK drag completed" in report:
                    return "GTK drag completed: True" in report
                time.sleep(0.05)
            raise RuntimeError(
                f"GTK did not complete an XDND transfer:\n{trace.read_text()}"
            )
        finally:
            stop(source)


def exercise(binary, env, require_reject_ack):
    with TemporaryDirectory() as folder:
        path = Path(folder, NAME)
        path.write_text("local fixture", encoding="utf-8")
        log = Path(folder, "gallery.log")
        with (
            log.open("wb") as output,
            subprocess.Popen([binary], env=env, stdout=output, stderr=output) as app,
        ):
            try:
                try:
                    hub = wait_window(app, "PixelUI — Gallery", env)
                except RuntimeError as error:
                    raise RuntimeError(
                        f"{error}:\n{log.read_text(errors='replace')[-4000:]}"
                    ) from error
                run(env, "windowfocus", "--sync", hub)
                time.sleep(0.25)
                run(env, "key", "--delay", "55", *(["Tab"] * 12), "Return")
                target = wait_window(app, "pixelui — Desktop services", env)
                trace = Path(folder, "gtk.log")
                accepted_remote = exercise_drag(
                    env, target, "file://remote.invalid/tmp/no.txt", trace
                )
                if (
                    require_reject_ack and accepted_remote
                ) or "drop: " in log.read_text(encoding="utf-8"):
                    raise RuntimeError(
                        f"Remote file URI was not rejected:\n{trace.read_text()}\n{log.read_text()}"
                    )
                if not exercise_drag(env, target, path.as_uri(), trace):
                    raise RuntimeError("GTK reported a failed Unicode drop")
                expected = f'drop: Some("{NAME}")'
                deadline = time.monotonic() + 3
                while time.monotonic() < deadline and app.poll() is None:
                    drops = [
                        line
                        for line in log.read_text(encoding="utf-8").splitlines()
                        if line.startswith("drop: ")
                    ]
                    if drops == [expected]:
                        ack = f"remote XDND success reply: {accepted_remote}"
                        print(
                            f"X11 GTK delivered the exact local filename: {NAME}; {ack}; one callback"
                        )
                        return
                    time.sleep(0.05)
                raise RuntimeError(
                    f"No exact X11 drop (exit {app.poll()}):\n{log.read_text()}"
                )
            finally:
                stop(app)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument(
        "--allow-remote-ack",
        action="store_true",
        help="Incumbent X11 may ack a remote URI without delivering it",
    )
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    with subprocess.Popen(
        ["Xvfb", "-screen", "0", "1280x900x24", "-nolisten", "tcp", "-displayfd", "1"],
        stdout=subprocess.PIPE,
        text=True,
    ) as server:
        try:
            number = server.stdout.readline().strip()
            if not number.isdecimal():
                raise RuntimeError("Xvfb did not supply a display number")
            env = dict(
                os.environ, DISPLAY=":" + number, GDK_BACKEND="x11", NO_AT_BRIDGE="1"
            )
            env.pop("WAYLAND_DISPLAY", None)
            env.pop("WAYLAND_SOCKET", None)
            wait_display(server, env)
            exercise(binary, env, not args.allow_remote_ack)
        finally:
            stop(server)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--source":
        gtk_source(sys.argv[2])
    else:
        main()
