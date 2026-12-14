"""Drive Pinyin or a deterministic input-method-v2 peer on disposable Sway."""

import argparse
import json
import math
import os
import re
import subprocess
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from gallery_wayland_smoke import read_wayland_log, surfaces, terminate, wait_for
from gallery_x11_smoke import run
from linux_native_pair_smoke import PEER
from linux_native_shell_smoke import TITLE, capture
from linux_native_xim_smoke import PROFILE, command

PRIMARY_ID = "org.pixelui.native-shell-probe"
PEER_ID = "org.pixelui.native-shell-peer"


def wait_value(process, get, description):
    deadline = time.monotonic() + 8
    while process.poll() is None and time.monotonic() < deadline:
        try:
            if result := get():
                return result
        except subprocess.CalledProcessError:
            pass
        time.sleep(0.05)
    raise RuntimeError(f"{description}; process status={process.poll()}")


def viewport_commit(log, after, surface):
    """Find a committed 125% SHM buffer for exactly this wl_surface."""
    scale = re.search(
        rf"\.get_fractional_scale\(new id (wp_fractional_scale_v1@\d+), {re.escape(surface)}\)",
        log,
    )
    viewport = re.search(
        rf"\.get_viewport\(new id (wp_viewport@\d+), {re.escape(surface)}\)", log
    )
    if not scale or not viewport:
        return None
    messages = re.finditer(
        rf"({surface}|{scale[1]}|{viewport[1]}|wl_shm_pool@\d+)\.(\w+)\(([^)\n]*)\)",
        log,
    )
    preferred = logical = buffer_scale = attached = None
    buffers = {}
    for event in messages:
        obj, method, args = event.groups()
        if obj == scale[1] and method == "preferred_scale":
            preferred = args if event.start() >= after else None
        elif obj == viewport[1] and method == "set_destination":
            logical = tuple(map(int, args.split(", ")))
        elif obj == surface:
            if method == "set_buffer_scale":
                buffer_scale = args
            elif method == "attach":
                attached = args.split(", ", 1)[0]
            elif method == "commit":
                physical = buffers.get(attached)
                if (
                    event.start() >= after
                    and preferred == "150"
                    and buffer_scale == "1"
                    and logical
                    and all(dimension > 0 for dimension in logical)
                    and physical
                    == tuple((dimension * 150 + 60) // 120 for dimension in logical)
                ):
                    return logical, physical
                attached = None
        elif method == "create_buffer" and (
            dimensions := re.match(r"new id (wl_buffer@\d+), 0, (\d+), (\d+),", args)
        ):
            buffers[dimensions[1]] = (int(dimensions[2]), int(dimensions[3]))
    return None


def late_activation_delivery(trace, start):
    """Distinguish suppression, a partial batch, and a delivered v3 serial."""
    late = re.search(
        r'(zwp_text_input_v3[@#]\d+)\.commit_string\("pixelui-old-activation"\)',
        trace[start:],
    )
    if not late:
        return "Sway did not forward late text"
    wire = re.escape(late[1])
    tail = start + late.end()
    end = re.search(rf'{wire}\.(?:done\((\d+)\)|commit_string\("新界"\))', trace[tail:])
    if not end or end[1] is None:
        return "Sway forwarded late text without completing its batch"
    preceding = trace[: tail + end.start()]
    creation = preceding.rfind(f"new id {late[1]}")
    commits = len(
        re.findall(rf"->\s+{wire}\.commit\(\)", preceding[max(0, creation) :])
    )
    serial = int(end[1])
    attribution = "current" if serial == commits & 0xFFFFFFFF else "stale"
    return f"Sway delivered late text with {attribution} v3 done({serial}) after {commits} client commits"


def exercise(
    binary,
    logs,
    env,
    compositor,
    widgets,
    replacement_peer=None,
    gallery=False,
    resize_fractional=False,
    native_fractional=False,
    shared_registry=False,
    probe_ime_restart=False,
    clipboard_shortcuts=False,
):
    runtime = Path(env["XDG_RUNTIME_DIR"])
    socket = wait_value(
        compositor, lambda: next(runtime.glob("sway-ipc.*.sock"), None), "No Sway IPC"
    )
    wl = wait_value(
        compositor,
        lambda: next((p for p in runtime.glob("wayland-*") if p.is_socket()), None),
        "No Wayland socket",
    )
    outer = wait_value(
        compositor,
        lambda: re.search(
            r"(0x[\da-f]+)[^\n]*\b800x560\+",
            command(env, "xwininfo", "-root", "-children"),
        ),
        "Could not find nested wlroots X11 output",
    )[1]
    run(env, "windowfocus", "--sync", outer)
    native = dict(
        env, WAYLAND_DISPLAY=wl.name, SWAYSOCK=str(socket), WAYLAND_DEBUG="client"
    )
    native.pop("DISPLAY", None)
    if gallery:
        from gallery_atspi_smoke import Atspi, press, set_enabled, window_node
        from gallery_atspi_smoke import wait_for as wait_ax

        set_enabled(native)
        Atspi.init()
    engine_log = logs / (
        "replacement-peer.log" if replacement_peer else "fcitx-wayland.log"
    )
    trace = logs / "text-input-v3.log"
    with (
        engine_log.open("wb") as eout,
        trace.open("wb") as out,
        subprocess.Popen(
            (
                [replacement_peer]
                if replacement_peer
                else ["fcitx5", "-D", "-r", "--enable=wayland", "--disable=xim"]
            ),
            env=native,
            stdin=subprocess.PIPE if replacement_peer else None,
            stdout=eout if replacement_peer else None,
            stderr=eout,
        ) as engine,
        subprocess.Popen(
            (
                [binary]
                if gallery
                else [binary, "wayland-widget" if widgets else "wayland-ime"]
            ),
            env=native,
            stdout=out,
            stderr=out,
        ) as shell,
    ):
        try:
            wait_for(
                engine,
                engine_log,
                lambda text: re.search(
                    r"zwp_input_method_manager_v2@\d+\.get_input_method\(", text
                ),
                "Input method did not bind input-method-v2 on native Wayland",
            )
            if gallery:
                press(window_node(shell, "PixelUI — Gallery", "Search & password"))
                search = window_node(shell, "PixelUI — Text forms", "Search")
                if not Atspi.EditableText.set_text_contents(search, ""):
                    raise RuntimeError(
                        "Could not initialize the Gallery search fixture"
                    )
                wait_ax(
                    shell,
                    lambda: Atspi.Text.get_character_count(search) == 0,
                    "Gallery search did not clear",
                )
                if not Atspi.Component.grab_focus(search):
                    raise RuntimeError("Could not focus the Gallery search fixture")
                if shared_registry:
                    from linux_wayland_registry_smoke import check_shared_registry

                    check_shared_registry(shell, trace, wl)
            else:
                wait_for(
                    shell,
                    trace,
                    lambda text: surfaces(text, TITLE) and surfaces(text, PEER),
                    "Both native editable fixtures did not map",
                )

            def sway(request):
                response = json.loads(command(native, "swaymsg", "-r", request))
                if not all(item.get("success") for item in response):
                    raise RuntimeError(f"Sway command failed: {response}")

            def locate(app_id):
                tree = json.loads(command(native, "swaymsg", "-t", "get_tree", "-r"))
                pending = [tree]
                while pending:
                    node = pending.pop()
                    if node.get("app_id") == app_id:
                        return (
                            node["rect"]["x"] + node["window_rect"]["x"],
                            node["rect"]["y"] + node["window_rect"]["y"],
                        )
                    pending.extend(node.get("nodes", []))
                    pending.extend(node.get("floating_nodes", []))
                raise RuntimeError(f"No Sway tree node for {app_id}")

            def select(app_id, notes=False):
                x, y = locate(app_id)
                run(
                    env,
                    "mousemove",
                    "--window",
                    outer,
                    str(x + 45),
                    str(y + (93 if notes else 34)),
                    "click",
                    "1",
                )
                time.sleep(0.15)

            def pixels(app_id, notes=False):
                if not widgets:
                    return None
                x, y = locate(app_id)
                image = capture(outer, env)
                if len(image) != 800 * 560 * 3:
                    raise RuntimeError("Unexpected nested surface extent")
                top = y + (78 if notes else 26)
                return b"".join(
                    image[(800 * row + x + 5) * 3 : (800 * row + x + 130) * 3]
                    for row in range(top, top + 22)
                )

            def check_pixels(app_id, baseline, changed, notes=False):
                if baseline is None:
                    return

                def expected_frame():
                    current = pixels(app_id, notes)
                    if not changed:
                        return current == baseline
                    return (
                        sum(a != b for a, b in zip(current, baseline, strict=True))
                        >= 30
                    )

                wait_value(
                    shell,
                    expected_frame,
                    "Widget pixels did not reflect the retained text transaction",
                )

            def activate(app_id):
                sway(f"[app_id=^{app_id}$] focus")
                time.sleep(0.18)
                if widgets:
                    select(app_id)
                enable_pinyin()

            def enable_pinyin():
                command(native, "fcitx5-remote", "-o")
                command(native, "fcitx5-remote", "-s", "pinyin")
                if command(native, "fcitx5-remote", "-n") != "pinyin":
                    raise RuntimeError("Fcitx5 Pinyin was not the current engine")

            def keys(*sequence):
                run(env, "key", "--delay", "90", *sequence)

            def engine_context(text, caret, anchor, after=0):
                record = rf'zwp_input_method_v2@\d+\.surrounding_text\("{re.escape(text)}", {caret}, {anchor}\)'
                return (
                    wait_for(
                        engine,
                        engine_log,
                        lambda log: re.search(record, log[after:]),
                        "Fcitx5 did not receive the committed context and byte selection",
                    ).end()
                    + after
                )

            expected = []

            def verify(title, document):
                expected.append(f'Wayland IME {title}: "{document}"')
                wait_for(
                    shell,
                    trace,
                    lambda text: (
                        [
                            line
                            for line in text.splitlines()
                            if line.startswith("Wayland IME ")
                        ]
                        == expected
                    ),
                    f"Wrong native batch history; expected {expected}",
                )

            def close():
                if gallery:
                    sway('[app_id="^org.pixelui.gallery$"] kill')
                else:
                    sway(f"[app_id=^{PEER_ID}$] kill")
                    sway(f"[app_id=^{PRIMARY_ID}$] kill")
                if shell.wait(timeout=6) != 0:
                    raise RuntimeError(
                        "Native Wayland client did not shut down normally"
                    )
                text = read_wayland_log(trace)
                if [
                    line
                    for line in text.splitlines()
                    if line.startswith("Wayland IME ")
                ] != expected:
                    raise RuntimeError("Unexpected late Wayland edit")
                if (
                    not re.search(r"zwp_text_input_v3@\d+\.done\(", text)
                    or len(re.findall(r"xdg_toplevel@\d+\.close\(", text)) != 2
                ):
                    raise RuntimeError(
                        "No real protocol batch or compositor close evidence"
                    )
                return text

            def exercise_password_focus():
                password = window_node(shell, "PixelUI — Text forms", "Password")
                interfaces = {
                    name.rsplit(".", 1)[-1] for name in password.get_interfaces()
                }
                if interfaces & {"Text", "EditableText"}:
                    raise RuntimeError(
                        "Gallery password exposed an accessible text interface"
                    )
                start = len(trace.read_text(encoding="utf-8"))
                before = len(engine_log.read_text(encoding="utf-8"))
                if not Atspi.Component.grab_focus(password):
                    raise RuntimeError("Could not focus the Gallery password field")
                wait_for(
                    engine,
                    engine_log,
                    lambda text: re.search(
                        r"zwp_input_method_v2@\d+\.deactivate\(", text[before:]
                    ),
                    "Password focus did not deactivate the native input method",
                )
                before_keys = len(trace.read_text(encoding="utf-8"))
                keys("x", "BackSpace")
                wait_for(
                    shell,
                    trace,
                    lambda text: (
                        len(
                            re.findall(r"wl_keyboard[@#]\d+\.key\(", text[before_keys:])
                        )
                        >= 4
                    ),
                    "Gallery did not receive local key presses on password focus",
                )
                return start

            if gallery and not replacement_peer:

                def document(value):
                    wait_ax(
                        shell,
                        lambda: Atspi.Text.get_text(search, 0, -1) == value,
                        f"Wrong Gallery document after Fcitx5 input; expected {value!r}",
                    )

                def start_mark():
                    fence = len(trace.read_text(encoding="utf-8", errors="replace"))
                    keys("n", "i")
                    wait_for(
                        shell,
                        trace,
                        lambda text: re.search(
                            r'zwp_text_input_v3@\d+\.preedit_string\("ni",',
                            text[fence:],
                        ),
                        "Pinyin did not send fresh preedit to the Gallery search",
                    )
                    document("")

                enable_pinyin()
                start_mark()
                keys("h", "a", "o", "space")
                document("你好")
                committed = engine_context("你好", 6, 6)
                keys("shift+Left")
                selected = engine_context("你好", 3, 6, committed)
                keys("ctrl+z")
                document("")
                engine_context("", 0, 0, selected)

                start_mark()
                keys("Escape", "h", "a", "o", "space")
                document("好")
                keys("ctrl+z")
                document("")
                # Real-engine control: a normal Pinyin activation must not
                # carry its preedit or surrounding text across Password.
                start_mark()
                private_start = exercise_password_focus()
                before_reenable = len(engine_log.read_text(encoding="utf-8"))
                if (
                    ".set_surrounding_text("
                    in trace.read_text(encoding="utf-8")[private_start:]
                ):
                    raise RuntimeError(
                        "Password focus sent surrounding text to the compositor"
                    )
                if not Atspi.Component.grab_focus(search):
                    raise RuntimeError("Could not re-enter Search after Password")
                engine_context("", 0, 0, before_reenable)
                enable_pinyin()
                keys("h", "a", "o", "space")
                document("好")
                keys("ctrl+z")
                document("")
                print(
                    "Native Wayland Fcitx5: Password deactivated Pinyin; Search restarted without the old mark",
                    flush=True,
                )
                if resize_fractional:

                    def fence():
                        return len(trace.read_text(encoding="utf-8", errors="replace"))

                    def field_rect():
                        return Atspi.Component.get_extents(
                            search, Atspi.CoordType.WINDOW
                        )

                    def candidate(after):
                        def presented():
                            log = read_wayland_log(trace)[after:]
                            anchors = re.findall(
                                r"zwp_text_input_v3@\d+\.set_cursor_rectangle\((-?\d+), (-?\d+), (\d+), (\d+)\)",
                                log,
                            )
                            if not anchors:
                                return None
                            x, y, width, height = map(int, anchors[-1])
                            field = field_rect()
                            # Convert the enclosing physical AX field to surface
                            # units with outward rounding, as the adapter does.
                            sx, sy = axes
                            if (
                                width > 0
                                and height > 0
                                and math.floor(field.x / sx) <= x
                                and x + width <= math.ceil((field.x + field.width) / sx)
                                and math.floor(field.y / sy) <= y
                                and y + height
                                <= math.ceil((field.y + field.height) / sy)
                            ):
                                return x, y, width, height
                            return None

                        return wait_value(
                            shell,
                            presented,
                            "No surface-local candidate inside the scaled AX field",
                        )

                    unscaled_width = field_rect().width
                    resized = fence()
                    sway("output * scale 1.25")
                    outputs = json.loads(
                        command(native, "swaymsg", "-t", "get_outputs", "-r")
                    )
                    if not any(
                        output["active"] and output["scale"] == 1.25
                        for output in outputs
                    ):
                        raise RuntimeError(
                            "Sway did not apply the fractional output scale"
                        )
                    (field_surface,) = surfaces(
                        read_wayland_log(trace), "PixelUI — Text forms"
                    )
                    if native_fractional:
                        logical, physical = wait_for(
                            shell,
                            trace,
                            lambda text: viewport_commit(text, resized, field_surface),
                            "No native 150/120 preferred scale, viewport destination and matching SHM commit for Text forms",
                        )
                        axes = tuple(
                            px / units
                            for px, units in zip(physical, logical, strict=True)
                        )
                        print(
                            f"Native fractional-scale-v1: 150/120, surface {logical}, buffer {physical}, buffer scale 1",
                            flush=True,
                        )
                    else:
                        wait_for(
                            shell,
                            trace,
                            lambda text: (
                                f"{field_surface}.set_buffer_scale(2)" in text[resized:]
                            ),
                            "The actual Text forms surface did not submit a new 2× buffer",
                        )
                        wait_value(
                            shell,
                            lambda: (
                                unscaled_width < field_rect().width < 2 * unscaled_width
                            ),
                            "The scaled field kept its old logical width",
                        )
                        axes = (2.0, 2.0)

                    # Stay below the production search field's 256-byte limit.
                    long_line = " ".join(["wide"] * 34)
                    if not Atspi.EditableText.set_text_contents(search, long_line):
                        raise RuntimeError(
                            "Cannot seed the horizontally scrolling search field"
                        )
                    document(long_line)
                    end_context = engine_context(
                        long_line, len(long_line), len(long_line)
                    )
                    left_fence = fence()
                    keys("Home")
                    home_context = engine_context(long_line, 0, 0, end_context)
                    left = candidate(left_fence)
                    right_fence = fence()
                    keys("End")
                    engine_context(
                        long_line, len(long_line), len(long_line), home_context
                    )
                    right = candidate(right_fence)
                    if right[0] <= left[0]:
                        raise RuntimeError(
                            f"Candidate did not follow the scrolled caret: {left} → {right}"
                        )
                    keys("n", "i", "h", "a", "o", "space")
                    document(long_line + "你好")
                    candidate(right_fence)
                    keys("ctrl+z")
                    document(long_line)
                    print(
                        f"Native Wayland 125%: Text forms resized, scroll moved the surface-local candidate {left} → {right}, commit/undo passed",
                        flush=True,
                    )

                if clipboard_shortcuts:
                    from gallery_clipboard_shortcuts import (
                        exercise_clipboard_shortcuts,
                        exercise_search_keys,
                    )

                    exercise_clipboard_shortcuts(shell, native, keys, document, wait_ax, wayland_trace=trace)
                    submissions = window_node(shell, "PixelUI — Text forms", "Submissions")
                    exercise_search_keys(shell, keys, document, wait_ax, lambda: Atspi.Value.get_current_value(submissions))

                close()
                print(
                    "Native Wayland Gallery Fcitx5: preedit excluded from AX, Unicode commit, directional byte selection, Escape and one undo verified",
                    flush=True,
                )
                return

            if replacement_peer:
                if not gallery:
                    sway(f"[app_id=^{PRIMARY_ID}$] focus")
                    select(PRIMARY_ID)
                    primary_empty = pixels(PRIMARY_ID)

                def replaced(value):
                    if gallery:
                        wait_ax(
                            shell,
                            lambda: Atspi.Text.get_text(search, 0, -1) == value,
                            f"Wrong Gallery document after native batch; expected {value!r}",
                        )
                    else:
                        verify(TITLE, value)

                observed = 0

                def context(document, caret):
                    nonlocal observed
                    line = f"context: {caret} {caret} [{document}]\n"
                    observed = (
                        wait_for(
                            engine,
                            engine_log,
                            lambda text: text.find(line, observed) + 1,
                            f"Input method did not see {line.strip()}",
                        )
                        + len(line)
                        - 1
                    )

                def peer_command(value):
                    engine.stdin.write(value)
                    engine.stdin.flush()

                context("", 0)
                peer_command(b"s")
                replaced("Aé前後Z")
                if not gallery:
                    check_pixels(PRIMARY_ID, primary_empty, True)
                context("Aé前後Z", 10)
                keys("Left", "Left")
                context("Aé前後Z", 6)
                peer_command(b"r")
                replaced("Aé界Z")
                context("Aé界Z", 6)
                peer_command(b"x")
                wait_for(
                    shell,
                    trace,
                    lambda text: (
                        '.commit_string("must not insert")' in text
                        and ".delete_surrounding_text(1, 0)" in text
                    ),
                    "Compositor did not deliver the rejected UTF-8 batch",
                )
                keys("ctrl+z")
                replaced("Aé前後Z")
                context("Aé前後Z", 6)
                if probe_ime_restart:
                    peer_command(b"h")
                    wait_for(
                        engine,
                        engine_log,
                        lambda text: "held activation serial:" in text,
                        "Input method did not pin the pre-switch serial",
                    )
                password_trace_start = None
                password_trace_end = None
                if gallery:
                    password_trace_start = exercise_password_focus()
                    if probe_ime_restart:
                        # Restore Search as a new IME activation with an empty
                        # committed context. The peer still holds the old serial.
                        if not Atspi.EditableText.set_text_contents(search, ""):
                            raise RuntimeError(
                                "Could not reset the restarted Search fixture"
                            )
                        replaced("")
                        password_trace_end = len(trace.read_text(encoding="utf-8"))
                        if not Atspi.Component.grab_focus(search):
                            raise RuntimeError(
                                "Could not re-enter Search after Password"
                            )
                        context("", 0)
                        restart = len(trace.read_text(encoding="utf-8"))
                        peer_command(b"l")
                        wait_for(
                            engine,
                            engine_log,
                            lambda text: "late activation roundtrip complete" in text,
                            "Compositor did not round-trip the old IME request",
                        )
                        # A fresh commit on the same peer is a positive control
                        # and proves the receiver processed the earlier traffic.
                        peer_command(b"f")

                        def after_fresh_commit():
                            value = Atspi.Text.get_text(search, 0, -1)
                            return value if value and value.endswith("新界") else None

                        observed_doc = wait_ax(
                            shell,
                            after_fresh_commit,
                            "Current activation did not receive a fresh commit",
                        )
                        delivery = late_activation_delivery(
                            trace.read_text(encoding="utf-8"), restart
                        )
                        if observed_doc != "新界":
                            raise RuntimeError(
                                "An old IME activation changed the reopened Search document; "
                                + delivery
                            )
                        print(
                            "Native Wayland restart: "
                            + delivery
                            + "; current activation committed Unicode",
                            flush=True,
                        )
                text = close()
                if ".delete_surrounding_text(3, 3)" not in text:
                    raise RuntimeError(
                        "The document changed without a native delete request"
                    )
                if (
                    password_trace_start is not None
                    and ".set_surrounding_text("
                    in text[password_trace_start:password_trace_end]
                ):
                    raise RuntimeError(
                        "Password focus sent surrounding text to the compositor"
                    )
                print(
                    "Native Wayland: two-sided UTF-8 replacement, invalid-range rejection and one undo verified"
                    + (" in the full Gallery" if gallery else " in the widget fixture"),
                    flush=True,
                )
                return

            activate(PRIMARY_ID)
            primary_empty = pixels(PRIMARY_ID)
            keys("n", "i")
            wait_for(
                shell,
                trace,
                lambda text: f'Wayland mark {TITLE}: "ni"' in text,
                "Pinyin did not send preedit through text-input-v3",
            )
            check_pixels(PRIMARY_ID, primary_empty, True)
            activate(PEER_ID)
            peer_empty = pixels(PEER_ID)
            keys("h", "a", "o", "space")
            verify(PEER, "好")
            check_pixels(PEER_ID, peer_empty, True)
            keys("ctrl+z")
            verify(PEER, "")
            check_pixels(PEER_ID, peer_empty, False)
            activate(PRIMARY_ID)
            primary_empty = pixels(PRIMARY_ID)
            keys("n", "i", "h", "a", "o", "space")
            verify(TITLE, "你好")
            check_pixels(PRIMARY_ID, primary_empty, True)
            if widgets:
                committed = engine_context("你好", 6, 6)
                keys("shift+Left")
                selected = engine_context("你好", 3, 6, committed)
            keys("ctrl+z")
            verify(TITLE, "")
            if widgets:
                engine_context("", 0, 0, selected)
            check_pixels(PRIMARY_ID, primary_empty, False)
            keys("n", "i", "Escape", "h", "a", "o", "space")
            verify(TITLE, "好")
            keys("ctrl+z")
            verify(TITLE, "")
            if widgets:
                keys("n", "i")
                select(PRIMARY_ID, notes=True)
                notes_empty = pixels(PRIMARY_ID, notes=True)
                keys("h", "a", "o", "space")
                verify(TITLE, "好")
                check_pixels(PRIMARY_ID, notes_empty, True, notes=True)
                keys("ctrl+z")
                verify(TITLE, "")
                check_pixels(PRIMARY_ID, notes_empty, False, notes=True)
            text = close()
            if widgets:
                ys = [
                    int(y)
                    for y in re.findall(
                        r"\.set_cursor_rectangle\(\d+, (\d+), \d+, \d+\)", text
                    )
                ]
                if not ys or max(ys) - min(ys) < 25:
                    raise RuntimeError(
                        "Wayland candidate anchor did not follow the focused field"
                    )
            print(
                "Native Wayland Fcitx5: preedit, focus switch, Escape, CJK commit/undo and compositor close verified"
                + (
                    "; widget pixels, candidate anchor and UTF-8 surrounding selection verified"
                    if widgets
                    else ""
                ),
                flush=True,
            )
        finally:
            terminate(shell)
            terminate(engine)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--log-dir", type=Path, required=True)
    parser.add_argument(
        "--widgets",
        action="store_true",
        help="use the production retained text widgets",
    )
    parser.add_argument(
        "--replacement-peer",
        type=Path,
        help="use a compiled deterministic input-method-v2 peer instead of Fcitx5",
    )
    parser.add_argument(
        "--gallery",
        action="store_true",
        help="verify the real Gallery search via external AT-SPI",
    )
    parser.add_argument(
        "--resize-fractional",
        action="store_true",
        help="also move Gallery search to 125% output scale and pin the scrolled candidate geometry",
    )
    parser.add_argument(
        "--native-fractional",
        action="store_true",
        help="require fractional-scale-v1 plus viewporter, not integer SHM fallback",
    )
    parser.add_argument(
        "--shared-registry",
        action="store_true",
        help="require one registry request and hot-plug a transient Wayland seat",
    )
    parser.add_argument(
        "--probe-ime-restart",
        action="store_true",
        help="Send a stale input-method-v2 commit after restarting the Gallery Search activation",
    )
    parser.add_argument("--clipboard-shortcuts", action="store_true", help="Use wl-clipboard peers to check the real editor chords")
    args = parser.parse_args()
    if args.shared_registry and not args.gallery:
        parser.error("--shared-registry requires --gallery")
    if args.probe_ime_restart and not (args.gallery and args.replacement_peer):
        parser.error("--probe-ime-restart requires --gallery --replacement-peer")
    if args.clipboard_shortcuts and (not args.gallery or args.replacement_peer):
        parser.error("--clipboard-shortcuts requires --gallery with the real Fcitx5 engine")
    if args.native_fractional and not args.resize_fractional:
        parser.error("--native-fractional requires --resize-fractional")
    if args.resize_fractional and (not args.gallery or args.replacement_peer):
        parser.error(
            "--resize-fractional requires --gallery with the real Fcitx5 engine"
        )
    if os.getuid() == 0 or not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
        parser.error("run as a non-root user in dbus-run-session")
    args.log_dir.mkdir(parents=True, exist_ok=True)
    with (
        TemporaryDirectory(prefix="pixelui-wayland-ime-") as root,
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
                raise RuntimeError("Xvfb did not return a display")
            runtime = Path(root)
            env = dict(
                os.environ,
                DISPLAY=f":{display}",
                LC_ALL="C.UTF-8",
                XDG_RUNTIME_DIR=root,
                XDG_CONFIG_HOME=str(runtime / "config"),
                XDG_CACHE_HOME=str(runtime / "cache"),
                XDG_DATA_HOME=str(runtime / "data"),
                WLR_BACKENDS="x11",
                WLR_RENDERER="pixman",
                WLR_LIBINPUT_NO_DEVICES="1",
            )
            for variable in ("WAYLAND_DISPLAY", "WAYLAND_SOCKET", "SWAYSOCK"):
                env.pop(variable, None)
            if args.replacement_peer is None:
                fcitx = runtime / "config" / "fcitx5"
                fcitx.mkdir(parents=True)
                (fcitx / "profile").write_text(PROFILE, encoding="utf-8")
            config = runtime / "sway.cfg"
            config.write_text(
                "xwayland disable\noutput * resolution 800x560\nfocus_follows_mouse no\n",
                encoding="utf-8",
            )
            with (
                (args.log_dir / "sway.log").open("wb") as log,
                subprocess.Popen(
                    ["sway", "--unsupported-gpu", "--config", str(config)],
                    stdout=log,
                    stderr=log,
                    env=env,
                ) as sway,
            ):
                try:
                    exercise(
                        args.binary.resolve(strict=True),
                        args.log_dir,
                        env,
                        sway,
                        args.widgets or args.replacement_peer is not None,
                        (
                            args.replacement_peer.resolve(strict=True)
                            if args.replacement_peer
                            else None
                        ),
                        args.gallery,
                        args.resize_fractional,
                        args.native_fractional,
                        args.shared_registry,
                        probe_ime_restart=args.probe_ime_restart,
                        clipboard_shortcuts=args.clipboard_shortcuts,
                    )
                finally:
                    terminate(sway)
        finally:
            terminate(xvfb)


if __name__ == "__main__":
    main()
