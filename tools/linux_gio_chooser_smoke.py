"""Isolated native Gallery chooser transport regression; run under dbus-run-session."""

import ctypes
import os
import re
import shlex
import subprocess
import sys
import time
from pathlib import Path
from tempfile import TemporaryDirectory

PORTAL = "org.freedesktop.portal.Desktop"
DESKTOP = "/org/freedesktop/portal/desktop"
CHOOSER = "org.freedesktop.portal.FileChooser"
REQUEST = "org.freedesktop.portal.Request"
TITLE = "像素 chooser 😀"
SUGGESTION = "前橋後 😀.txt"
PARENT = "x11:41bc"
URI = "file:///tmp/%E5%89%8D%E6%A9%8B%23.txt"


def serve(mode):
    import gi

    gi.require_version("Gio", "2.0")
    from gi.repository import Gio, GLib

    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    result = bus.call_sync(
        "org.freedesktop.DBus",
        "/org/freedesktop/DBus",
        "org.freedesktop.DBus",
        "RequestName",
        GLib.Variant("(su)", (PORTAL, 4)),
        None,
        Gio.DBusCallFlags.NONE,
        1000,
        None,
    )
    if result.unpack() != (1,):
        raise RuntimeError("Mock chooser did not own the disposable portal name")
    methods = "".join(
        f'<method name="{name}"><arg type="s" direction="in"/>'
        '<arg type="s" direction="in"/><arg type="a{sv}" direction="in"/>'
        '<arg type="o" direction="out"/></method>'
        for name in ("OpenFile", "SaveFile")
    )
    spec = Gio.DBusNodeInfo.new_for_xml(
        f'<node><interface name="{CHOOSER}">{methods}</interface></node>'
    )
    loop = GLib.MainLoop()
    unanswered = []

    def choose(conn, sender, _path, _iface, method, params, invocation):
        parent, title, options = params.unpack()
        expected = "SaveFile" if mode == "legacy" else "OpenFile"
        valid = (
            method == expected
            and parent == PARENT
            and title == TITLE
            and options.get("modal") is True
            and re.fullmatch(
                r"[0-9a-f]{8}(?:_[0-9a-f]{4}){3}_[0-9a-f]{12}",
                options.get("handle_token", ""),
            )
            and (
                options.get("current_name") == SUGGESTION
                if method == "SaveFile"
                else options.get("multiple") is False
            )
        )
        if not valid:
            invocation.return_dbus_error(
                "org.freedesktop.DBus.Error.InvalidArgs", "Fixture options differ"
            )
            return
        if mode == "silent":
            unanswered.append(invocation)
            return
        root = f"{DESKTOP}/request/{sender[1:].replace('.', '_')}"
        path = (
            f"{root}/legacy"
            if mode == "legacy"
            else f"{root}/{options['handle_token']}"
        )

        def respond(handle, code, uri):
            conn.emit_signal(
                None if mode == "fast" else sender,
                handle,
                REQUEST,
                "Response",
                GLib.Variant("(ua{sv})", (code, {"uris": GLib.Variant("as", [uri])})),
            )

        # The unrelated success must not select a file or complete the wait.
        respond(f"{root}/unrelated", 0, "file:///tmp/wrong")
        if mode != "lost":
            respond(path, 1 if mode == "cancel" else 0, URI)
        invocation.return_value(GLib.Variant("(o)", (path,)))
        if mode == "lost":
            GLib.timeout_add(30, loop.quit)

    bus.register_object(DESKTOP, spec.interfaces[0], choose, None, None)
    print("ready", flush=True)
    loop.run()


def client(library, save):
    gio = ctypes.CDLL(library)
    choose = gio.pixelui_gallery_choose
    choose.argtypes = (ctypes.c_char_p,) * 3 + (ctypes.POINTER(ctypes.c_int),)
    choose.restype = ctypes.c_void_p
    gio.g_free.argtypes = (ctypes.c_void_p,)
    gio.g_free.restype = None
    uri = ctypes.c_int()
    result = choose(
        PARENT.encode(),
        TITLE.encode(),
        SUGGESTION.encode() if save else None,
        ctypes.byref(uri),
    )
    if not result:
        print("none")
    else:
        try:
            sys.stdout.buffer.write(
                (b"uri:" if uri.value else b"path:") + ctypes.string_at(result) + b"\n"
            )
        finally:
            gio.g_free(result)


def native_fallback(script, library, root):
    with subprocess.Popen(
        ["Xvfb", "-screen", "0", "1024x768x24", "-nolisten", "tcp", "-displayfd", "1"],
        stdout=subprocess.PIPE,
        text=True,
    ) as xvfb:
        try:
            display = xvfb.stdout.readline().strip()
            if not display.isascii() or not display.isdecimal():
                raise RuntimeError("Xvfb did not supply a display")
            env = dict(
                os.environ,
                DISPLAY=f":{display}",
                GDK_BACKEND="x11",
                DBUS_SESSION_BUS_ADDRESS=f"unix:path={root / 'missing'}",
            )
            for name in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "G_DEBUG"):
                env.pop(name, None)
            selected = root / "real-zenity.txt"
            selected.touch()
            for pick in (True, False):
                with subprocess.Popen(
                    [sys.executable, str(script), "client", str(library), "open"],
                    stdout=subprocess.PIPE,
                    env=env,
                ) as child:
                    try:

                        def xdotool(*args):
                            return subprocess.check_output(
                                ["xdotool", *args], env=env, timeout=8
                            ).strip()

                        window = (
                            xdotool(
                                "search", "--sync", "--onlyvisible", "--name", TITLE
                            )
                            .splitlines()[0]
                            .decode()
                        )
                        xdotool("windowfocus", "--sync", window)
                        # Visible GTK chrome can precede realization of its entry.
                        time.sleep(0.4)
                        if pick:
                            xdotool("key", "ctrl+l")
                            time.sleep(0.25)
                            xdotool("key", "ctrl+a")
                            xdotool("type", "--clearmodifiers", str(selected))
                            time.sleep(0.25)
                            xdotool("key", "Return")
                        else:
                            xdotool("key", "Escape")
                        output, _ = child.communicate(timeout=8)
                        expected = f"path:{selected}\n".encode() if pick else b"none\n"
                        if child.returncode != 0 or output != expected:
                            raise RuntimeError(f"Real Zenity returned {output!r}")
                    finally:
                        if child.poll() is None:
                            child.kill()
            print(
                "Native Zenity: actual chooser returned a file and respected Cancel",
                flush=True,
            )
        finally:
            xvfb.terminate()


def exercise(with_native=False):
    if not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
        raise SystemExit("run in a disposable dbus-run-session")
    script = Path(__file__).resolve()
    source = script.parent / "linux_native_shell" / "src" / "portal_chooser.c"
    with TemporaryDirectory(prefix="pixelui-chooser-") as tmp:
        root = Path(tmp)
        library = root / "chooser.so"
        flags = shlex.split(
            subprocess.check_output(
                ["pkg-config", "--cflags", "--libs", "gio-2.0"], text=True
            )
        )
        subprocess.run(
            [
                "cc",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-shared",
                "-fPIC",
                str(source),
                "-o",
                str(library),
                *flags,
            ],
            check=True,
        )
        marker = root / "fallback.log"
        sentinel = root / "zenity"
        sentinel.write_text(
            '#!/bin/sh\nprintf "%s\\n" "$@" > "$PIXELUI_ZENITY_LOG"\nprintf "/tmp/前橋 😀.txt\\n"\n',
            encoding="utf-8",
        )
        sentinel.chmod(0o700)
        env = dict(
            os.environ,
            PATH=str(root) + os.pathsep + os.environ["PATH"],
            PIXELUI_ZENITY_LOG=str(marker),
        )

        def request(kind, environment):
            return subprocess.check_output(
                [sys.executable, str(script), "client", str(library), kind],
                env=environment,
                timeout=9,
            )

        for mode in ("fast", "legacy", "cancel", "lost", "silent"):
            with subprocess.Popen(
                [sys.executable, str(script), "service", mode], stdout=subprocess.PIPE
            ) as peer:
                try:
                    from select import select

                    if (
                        not select([peer.stdout], [], [], 5)[0]
                        or peer.stdout.readline() != b"ready\n"
                    ):
                        raise RuntimeError("Mock portal did not become ready")
                    chosen = request("save" if mode == "legacy" else "open", env)
                    expected = (
                        f"uri:{URI}\n" if mode in ("fast", "legacy") else "none\n"
                    ).encode()
                    if chosen != expected or marker.exists():
                        raise RuntimeError(
                            f"{mode}: wrong chooser result {chosen!r} or unexpected fallback"
                        )
                finally:
                    if peer.poll() is None:
                        peer.terminate()
                    peer.wait(timeout=3)

        chosen = request(
            "save", dict(env, DBUS_SESSION_BUS_ADDRESS=f"unix:path={root / 'missing'}")
        )
        args = marker.read_text(encoding="utf-8").splitlines()
        if chosen != "path:/tmp/前橋 😀.txt\n".encode() or args != [
            "--no-markup",
            "--file-selection",
            f"--title={TITLE}",
            "--save",
            "--confirm-overwrite",
            f"--filename={SUGGESTION}",
        ]:
            raise RuntimeError(
                f"Malformed fallback invocation {args!r} or result {chosen!r}"
            )
        print(
            "Chooser: early/legacy response, wrong-path isolation, cancel, owner loss, timeout and Zenity fallback verified",
            flush=True,
        )
        if with_native:
            native_fallback(script, library, root)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "service":
        serve(sys.argv[2])
    elif len(sys.argv) == 4 and sys.argv[1] == "client":
        client(sys.argv[2], sys.argv[3] == "save")
    elif sys.argv[1:] in ([], ["--native-zenity"]):
        exercise("--native-zenity" in sys.argv)
    else:
        raise SystemExit("usage: linux_gio_chooser_smoke.py [--native-zenity]")
