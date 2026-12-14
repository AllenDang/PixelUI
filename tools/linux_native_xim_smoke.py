"""Drive native XIM commits over Xvfb, optionally with Fcitx5 Pinyin."""

import argparse
import os
import subprocess
import time
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from gallery_wayland_smoke import terminate, wait_for
from gallery_x11_smoke import run, wait_display
from linux_native_pair_smoke import PEER, send_wm_delete
from linux_native_shell_smoke import (
    BACKGROUND,
    OFF,
    TITLE,
    capture,
    has_colors,
    wait_image,
)

PROFILE = """[Groups/0]
Name=Default
Default Layout=us
DefaultIM=pinyin
[Groups/0/Items/0]
Name=keyboard-us
[Groups/0/Items/1]
Name=pinyin
[GroupOrder]
0=Default
"""


def command(env, *args):
    return subprocess.run(
        args, env=env, capture_output=True, text=True, timeout=5, check=True
    ).stdout.strip()


@contextmanager
def input_method(engine, env, logs):
    if engine == "local":
        yield
        return
    config = Path(env["XDG_CONFIG_HOME"]) / "fcitx5"
    config.mkdir(parents=True)
    (config / "profile").write_text(PROFILE, encoding="utf-8")
    with (
        (logs / "fcitx5.log").open("wb") as log,
        subprocess.Popen(
            ["fcitx5", "-D", "-r", "--enable=xim"], env=env, stdout=log, stderr=log
        ) as server,
    ):
        try:
            deadline = time.monotonic() + 8
            while "@server=fcitx" not in command(env, "xprop", "-root", "XIM_SERVERS"):
                if time.monotonic() >= deadline or server.poll() is not None:
                    raise RuntimeError("Fcitx5 did not register an XIM server on Xvfb")
                time.sleep(0.08)
            yield
        finally:
            terminate(server)


def activate_pinyin(env):
    # Native window focus and the XIC's focus are delivered asynchronously.
    # Do not send test keys until the engine confirms an active Pinyin context.
    deadline = time.monotonic() + 3
    while True:
        command(env, "fcitx5-remote", "-o")
        command(env, "fcitx5-remote", "-s", "pinyin")
        state = command(env, "fcitx5-remote")
        engine = command(env, "fcitx5-remote", "-n")
        if state == "2" and engine == "pinyin":
            return
        if time.monotonic() >= deadline:
            raise RuntimeError(
                f"Fcitx5 Pinyin was not active: state={state!r}, engine={engine!r}"
            )
        time.sleep(0.05)


def audit_password_keys(app, env, password, keys, calls, atspi, wait):
    from Xlib import X, display

    if not {ord("F"), ord("L")} <= set(calls.read_bytes()):
        raise RuntimeError("Search did not exercise both native XIM key boundaries")
    interfaces = {name.rsplit(".", 1)[-1] for name in password.get_interfaces()}
    if interfaces & {"Text", "EditableText"}:
        raise RuntimeError("Password exposed an accessible text interface")
    rect = atspi.Component.get_extents(password, atspi.CoordType.SCREEN)
    if rect.width < 50 or rect.height < 10:
        raise RuntimeError("No visible native Password field to sample")
    connection = display.Display(env["DISPLAY"])
    root = connection.screen().root

    def image():
        return root.get_image(
            rect.x + 3,
            rect.y + 3,
            rect.width - 6,
            rect.height - 6,
            X.ZPixmap,
            0xFFFFFFFF,
        ).data

    before = calls.stat().st_size

    def expect_local():
        unexpected = calls.read_bytes()[before:]
        if unexpected:
            raise RuntimeError(
                f"Password key routing crossed XIM: {unexpected.count(b'F')} filter, "
                f"{unexpected.count(b'L')} lookup call(s)"
            )

    try:
        keys("End")
        initial = image()
        keys("ctrl+g")
        expect_local()
        if image() != initial:
            raise RuntimeError("A modified shortcut changed the password mask")
        keys("g", "space", "j")
        expect_local()
        masked = wait(
            app,
            lambda: (pixels := image()) != initial and pixels,
            "Private printable keys did not update the masked field",
        )
        keys("BackSpace", "BackSpace", "BackSpace")
        wait(
            app,
            lambda: image() == initial,
            "Private Backspace did not restore the initial mask",
        )
        keys("a", "b", "c")
        wait(
            app,
            lambda: image() == masked,
            "Equal-length password inputs rendered different pixels",
        )
        keys("BackSpace", "BackSpace", "BackSpace")
        wait(
            app,
            lambda: image() == initial,
            "Second edit did not restore the initial mask",
        )
        keys("ctrl+a")
        selected = wait(
            app,
            lambda: (pixels := image()) != initial and pixels,
            "Ctrl+A did not select the masked document",
        )
        keys("ctrl+c", "ctrl+x")
        if image() != selected:
            raise RuntimeError("Private copy or cut mutated the selected password")
        keys("BackSpace")
        cleared = wait(
            app,
            lambda: (pixels := image()) not in (initial, selected) and pixels,
            "Backspace did not clear the private selection",
        )
        keys("ctrl+z", "ctrl+shift+z")
        if image() != cleared:
            raise RuntimeError("Private editing retained an undo or redo history")
        keys("d", "e", "m", "o")  # Restore this fixture's original synthetic value.
        wait(app, lambda: image() == initial, "Could not restore the original mask")
        expect_local()
    finally:
        connection.close()
    print(
        "X11 Password: native keys and editor shortcuts changed only the mask, with no XIM key calls",
        flush=True,
    )


def exercise_gallery(
    binary,
    engine,
    env,
    logs,
    *,
    pointer_focus=False,
    password_boundary=False,
    audit=None,
    clipboard_shortcuts=False,
):
    from gallery_atspi_smoke import Atspi, find_window, press, set_enabled, window_node
    from gallery_atspi_smoke import wait_for as wait_ax
    from gallery_x11_smoke import wait_window

    os.environ["DISPLAY"] = env["DISPLAY"]
    set_enabled(env)
    Atspi.init()
    app_env = env.copy()
    if audit is not None:
        library, calls = audit
        app_env.update(LD_PRELOAD=str(library), PIXELUI_XIM_ROUTE_AUDIT=str(calls))
    with (
        (logs / "gallery.log").open("wb") as trace,
        subprocess.Popen([binary], env=app_env, stdout=trace, stderr=trace) as app,
    ):
        try:
            hub = "PixelUI — Gallery"
            title = "PixelUI — Text forms"
            hub_window = wait_window(app, hub, env)
            press(window_node(app, hub, "Search & password"))
            forms = wait_window(app, title, env)
            run(env, "windowfocus", "--sync", forms)
            search = window_node(app, title, "Search")
            if not Atspi.EditableText.set_text_contents(search, "") or (
                not pointer_focus and not Atspi.Component.grab_focus(search)
            ):
                raise RuntimeError("Cannot prepare the Gallery search editor")

            def document(value, field=search):
                try:
                    wait_ax(
                        app,
                        lambda: Atspi.Text.get_text(field, 0, -1) == value,
                        f"Wrong XIM Gallery document; expected {value!r}",
                    )
                except RuntimeError as error:
                    if app.poll() is not None:
                        raise
                    actual = Atspi.Text.get_text(field, 0, -1)
                    raise RuntimeError(f"{error}; actual {actual!r}") from error

            def keys(*sequence):
                run(env, "key", "--delay", "90", *sequence)

            def focus(window, field):
                run(env, "windowfocus", "--sync", window)
                if pointer_focus:
                    run(env, "windowraise", window)
                    rect = Atspi.Component.get_extents(field, Atspi.CoordType.SCREEN)
                    if rect.width <= 0 or rect.height <= 0:
                        raise RuntimeError(
                            "Cannot position the pointer in the XIM editor"
                        )
                    run(
                        env,
                        "mousemove",
                        str(rect.x + rect.width // 2),
                        str(rect.y + rect.height // 2),
                    )
                    run(env, "click", "1")
                elif not Atspi.Component.grab_focus(field):
                    raise RuntimeError("Cannot focus the target XIM editor")
                wait_ax(
                    app,
                    lambda: field.get_state_set().contains(Atspi.StateType.FOCUSED),
                    "Gallery XIM editor is not focused",
                )

            editors = None
            if engine == "fcitx5":
                editor_title = "PixelUI — Text fields"
                press(window_node(app, hub, "Text & composition"))
                editors = wait_window(app, editor_title, env)

                def title_input():
                    window = find_window(app, editor_title)
                    if window is None:
                        return None
                    for i in range(window.get_child_count()):
                        child = window.get_child_at_index(i)
                        if (
                            any(
                                name.endswith(".EditableText") or name == "EditableText"
                                for name in child.get_interfaces()
                            )
                            and Atspi.Text.get_text(child, 0, -1) == "PixelUI 中文"
                        ):
                            return child
                    return None

                second = wait_ax(
                    app,
                    title_input,
                    "The actual Gallery title editor did not export text",
                )
                if not Atspi.EditableText.set_text_contents(second, ""):
                    raise RuntimeError("Cannot clear the Gallery title editor")
                document("", second)

            document("")
            focus(forms, search)
            if engine == "fcitx5":
                activate_pinyin(env)
                keys("n", "i")
                document("")
                focus(editors, second)
                activate_pinyin(env)
                keys("h", "a", "o", "space")
                document("好", second)
                document("")
                keys("ctrl+z")
                document("", second)
                focus(forms, search)
                activate_pinyin(env)
                keys("n", "i")
                keys("h", "a", "o", "space")
                document("你好")
                document("", second)
            else:
                keys("Multi_key", "apostrophe", "e")
                document("é")
            keys("ctrl+z")
            document("")
            if engine == "fcitx5":
                keys("n", "i", "Escape", "h", "a", "o", "space")
                document("好")
                keys("ctrl+z")
                document("")

            if password_boundary:
                password = window_node(app, title, "Password")
                keys("n", "i")
                document("")
                focus(forms, password)
                document("")
                if audit is not None:
                    audit_password_keys(app, env, password, keys, calls, Atspi, wait_ax)
                focus(forms, search)
                activate_pinyin(env)
                keys("h", "a", "o", "space")
                document("好")
                keys("ctrl+z")
                document("")
                print(
                    "X11 Fcitx5 did not carry Search preedit across same-window Password focus",
                    flush=True,
                )

            if clipboard_shortcuts:
                from gallery_clipboard_shortcuts import (
                    exercise_clipboard_shortcuts,
                    exercise_search_keys,
                )

                exercise_clipboard_shortcuts(app, env, keys, document, wait_ax)
                submissions = window_node(app, title, "Submissions")
                exercise_search_keys(
                    app, keys, document, wait_ax,
                    lambda: Atspi.Value.get_current_value(submissions),
                    hold_return=lambda: run(env, "keydown", "Return", "sleep", "1.1", "keyup", "Return"),
                )

            if editors is not None:
                send_wm_delete(editors, env["DISPLAY"])
            send_wm_delete(forms, env["DISPLAY"])
            send_wm_delete(hub_window, env["DISPLAY"])
            if app.wait(timeout=6) != 0:
                raise RuntimeError("Gallery did not close normally after XIM input")
            print(
                f"X11 Gallery {engine}: native XIM commit and one undo verified through external AT-SPI"
                + (
                    "; window focus isolated composition and Escape canceled Pinyin"
                    if engine == "fcitx5"
                    else ""
                ),
                flush=True,
            )
        finally:
            terminate(app)


def exercise(binary, engine, env, logs, widgets):
    trace = logs / "xim.log"
    with (
        trace.open("wb") as out,
        subprocess.Popen(
            [binary, "x11-widget" if widgets else "x11-xim"],
            stdout=out,
            stderr=out,
            env=env,
        ) as shell,
    ):
        try:

            def find(title):
                return wait_image(
                    shell,
                    lambda: run(env, "search", "--onlyvisible", "--name", f"^{title}$"),
                    env,
                    lambda pixels: (
                        len(set(pixels)) > 8
                        if widgets
                        else has_colors(pixels, BACKGROUND, OFF)
                    ),
                    f"XIM fixture did not map {title}",
                )

            primary, peer = find(TITLE), find(PEER)

            def select(window, y):
                run(env, "mousemove", "--window", window, "45", str(y), "click", "1")
                time.sleep(0.12)

            def screenshot(window):
                return capture(window, env) if widgets else None

            def check_pixels(window, baseline, dirty):
                if baseline is None:
                    return

                def expected_frame(pixels):
                    if not dirty:
                        return pixels == baseline
                    return (
                        sum(a != b for a, b in zip(pixels, baseline, strict=True)) >= 30
                    )

                wait_image(
                    shell,
                    lambda: window,
                    env,
                    expected_frame,
                    "Retained widget pixels did not change on commit or restore on undo",
                )

            expected = []

            def focus(window):
                run(env, "windowfocus", "--sync", window)
                time.sleep(0.15)
                if widgets:
                    select(window, 34)
                if engine == "fcitx5":
                    activate_pinyin(env)

            def keys(*sequence):
                run(env, "key", "--delay", "65", *sequence)

            def verify(title, value):
                expected.append(f'XIM {title}: "{value}"')
                wait_for(
                    shell,
                    trace,
                    lambda text: (
                        [line for line in text.splitlines() if line.startswith("XIM ")]
                        == expected
                    ),
                    f"Expected exact per-window edit history: {expected}",
                )

            focus(primary)
            keys(*(("Multi_key", "apostrophe") if engine == "local" else ("n", "i")))
            focus(peer)
            peer_empty = screenshot(peer)
            keys(
                *(
                    ("Multi_key", "apostrophe", "e")
                    if engine == "local"
                    else ("h", "a", "o", "space")
                )
            )
            verify(PEER, "é" if engine == "local" else "好")
            check_pixels(peer, peer_empty, True)
            keys("ctrl+z")
            verify(PEER, "")
            check_pixels(peer, peer_empty, False)
            focus(primary)
            first_empty = screenshot(primary)
            keys(
                *(
                    ("Multi_key", "apostrophe", "e")
                    if engine == "local"
                    else ("n", "i", "h", "a", "o", "space")
                )
            )
            verify(TITLE, "é" if engine == "local" else "你好")
            check_pixels(primary, first_empty, True)
            keys("ctrl+z")
            verify(TITLE, "")
            check_pixels(primary, first_empty, False)
            if engine == "fcitx5":
                keys("n", "i", "Escape", "h", "a", "o", "space")
                verify(TITLE, "好")
                keys("ctrl+z")
                verify(TITLE, "")
            if widgets and engine == "fcitx5":
                keys("n", "i")
                select(primary, 93)
                notes_empty = screenshot(primary)
                keys("h", "a", "o", "space")
                verify(TITLE, "好")
                check_pixels(primary, notes_empty, True)
                keys("ctrl+z")
                verify(TITLE, "")
                check_pixels(primary, notes_empty, False)
            send_wm_delete(peer, env["DISPLAY"])
            send_wm_delete(primary, env["DISPLAY"])
            if shell.wait(timeout=6) != 0:
                raise RuntimeError("The XIM session did not shut down normally")
            actual = [
                line
                for line in trace.read_text(encoding="utf-8").splitlines()
                if line.startswith("XIM ")
            ]
            if actual != expected:
                raise RuntimeError(
                    f"Unexpected late XIM edits after focus or close: {actual}"
                )
            print(
                f"XIM {engine}: focus isolation and one undo per commit verified"
                + (
                    "; Escape canceled Pinyin without committing"
                    if engine == "fcitx5"
                    else ""
                )
                + (
                    "; widget repaint and same-window field focus verified"
                    if widgets and engine == "fcitx5"
                    else ""
                ),
                flush=True,
            )
        finally:
            terminate(shell)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--log-dir", type=Path, required=True)
    parser.add_argument("--engine", choices=("local", "fcitx5"), default="local")
    parser.add_argument(
        "--widgets",
        action="store_true",
        help="exercise the retained widget panel, not the standalone text model",
    )
    parser.add_argument(
        "--gallery",
        action="store_true",
        help="exercise the actual Gallery search through external AT-SPI",
    )
    parser.add_argument(
        "--pointer-focus",
        action="store_true",
        help="focus Gallery text fields with the native X11 pointer instead of AX actions",
    )
    parser.add_argument(
        "--password-boundary",
        action="store_true",
        help="check that Search composition does not cross same-window Password focus",
    )
    parser.add_argument(
        "--audit-password-keys",
        action="store_true",
        help="Check native test keys and masked pixels without logging key data (requires C compiler)",
    )
    parser.add_argument("--clipboard-shortcuts", action="store_true", help="Use xclip peers to check the real editor chords")
    args = parser.parse_args()
    if (args.gallery or args.engine == "fcitx5") and not os.environ.get(
        "DBUS_SESSION_BUS_ADDRESS"
    ):
        parser.error("run Fcitx5 or the Gallery check in an isolated dbus-run-session")
    if args.gallery and args.widgets:
        parser.error("choose either the Gallery or the isolated widget fixture")
    if args.clipboard_shortcuts and not args.gallery:
        parser.error("--clipboard-shortcuts requires --gallery")
    if args.pointer_focus and not args.gallery:
        parser.error("--pointer-focus requires --gallery")
    if args.password_boundary and not (args.gallery and args.engine == "fcitx5"):
        parser.error("--password-boundary requires --gallery --engine fcitx5")
    if args.audit_password_keys and not args.password_boundary:
        parser.error("--audit-password-keys requires --password-boundary")
    args.log_dir.mkdir(parents=True, exist_ok=True)
    binary = args.binary.resolve(strict=True)
    with (
        TemporaryDirectory(prefix="pixelui-native-xim-") as root,
        subprocess.Popen(
            [
                "Xvfb",
                "-screen",
                "0",
                "950x650x24",
                "-nolisten",
                "tcp",
                "-displayfd",
                "1",
            ],
            stdout=subprocess.PIPE,
            text=True,
        ) as x11,
    ):
        try:
            display = x11.stdout.readline().strip()
            if not display.isascii() or not display.isdecimal():
                raise RuntimeError("Xvfb did not return a display")
            directory = Path(root)
            audit = None
            if args.audit_password_keys:
                library = directory / "xim-route-audit.so"
                source = Path(__file__).with_name("linux_xim_route_audit.c")
                subprocess.run(
                    [
                        "cc",
                        "-shared",
                        "-fPIC",
                        "-Wall",
                        "-Wextra",
                        "-Werror",
                        str(source),
                        "-ldl",
                        "-o",
                        str(library),
                    ],
                    check=True,
                )
                calls = args.log_dir.resolve() / "xim-route-calls.bin"
                calls.write_bytes(b"")
                audit = (library, calls)
            env = dict(
                os.environ,
                DISPLAY=f":{display}",
                LC_ALL="C.UTF-8",
                XMODIFIERS=f"@im={args.engine if args.engine == 'local' else 'fcitx'}",
                XDG_RUNTIME_DIR=root,
                XDG_CONFIG_HOME=str(directory / "config"),
                XDG_CACHE_HOME=str(directory / "cache"),
                XDG_DATA_HOME=str(directory / "data"),
            )
            env.pop("WAYLAND_DISPLAY", None)
            env.pop("WAYLAND_SOCKET", None)
            wait_display(x11, env)
            with input_method(args.engine, env, args.log_dir):
                if args.gallery:
                    exercise_gallery(
                        binary,
                        args.engine,
                        env,
                        args.log_dir,
                        pointer_focus=args.pointer_focus,
                        password_boundary=args.password_boundary,
                        audit=audit,
                        clipboard_shortcuts=args.clipboard_shortcuts,
                    )
                else:
                    exercise(binary, args.engine, env, args.log_dir, args.widgets)
        finally:
            terminate(x11)


if __name__ == "__main__":
    main()
