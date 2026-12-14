"""Require native Wayland buffer commits for the hub and each real Gallery panel."""

import argparse
import os
import re
import subprocess
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from gallery_x11_smoke import TITLES, run

HUB = "PixelUI — Gallery"


def surfaces(trace, title):
    matches = set()
    for xdg, surface in re.findall(
        r"get_xdg_surface\(new id (xdg_surface@\d+), (wl_surface@\d+)\)", trace
    ):
        for top in re.findall(
            rf"{xdg}\.get_toplevel\(new id (xdg_toplevel@\d+)\)", trace
        ):
            if f'{top}.set_title("{title}")' in trace and re.search(
                rf"{surface}\.attach\(wl_buffer@\d+,[^\n]*\).*?{surface}\.commit\(\)",
                trace,
                re.DOTALL,
            ):
                matches.add(surface)
    return matches


def read_wayland_log(path):
    text = path.read_text(encoding="utf-8", errors="replace")
    # libwayland's newer queue-aware logger prints protocol object IDs with
    # '#'; older floors print '@'. Keep offsets stable when matching fences.
    return re.sub(r"\b((?:ext|wl|wp|xdg|zxdg|zwlr|zwp)_\w+)#(?=\d+\b)", r"\1@", text)


def wait_for(process, path, predicate, detail):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline and process.poll() is None:
        trace = read_wayland_log(path)
        if result := predicate(trace):
            return result
        time.sleep(0.04)
    raise RuntimeError(f"{detail}; process status={process.poll()}, see {path}")


def terminate(proc):
    if proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def check_spinner(gallery, log, surface, outer):
    def submitted():
        return len(
            re.findall(rf"{surface}\.attach\(wl_buffer@\d+,", read_wayland_log(log))
        )

    time.sleep(0.3)
    before = submitted()
    run(outer, "key", "--delay", "65", "Tab", "Tab", "Return")
    wait_for(
        gallery,
        log,
        lambda _: submitted() >= before + 6,
        "No timer-driven spinner frames",
    )
    run(outer, "key", "Return")
    time.sleep(0.35)
    stopped = submitted()
    time.sleep(0.45)
    if submitted() != stopped:
        raise RuntimeError("The hidden spinner continued to present idle frames")
    print(
        "Native Wayland: visible spinner presented without input; hidden spinner stopped presenting",
        flush=True,
    )


def exercise(
    binary,
    directory,
    runtime,
    x_display,
    with_spinner,
    with_atspi=False,
    with_component=False,
    with_relations=False,
    with_text=False,
    with_table=False,
    with_outline=False,
    with_table_pointer=False,
    wheel_retires_path=False,
):
    outer = dict(os.environ, DISPLAY=":" + x_display, XDG_RUNTIME_DIR=runtime)
    outer.pop("WAYLAND_DISPLAY", None)
    outer.pop("WAYLAND_SOCKET", None)
    nested = dict(outer, WAYLAND_DISPLAY="pixelui-gallery", WAYLAND_DEBUG="client")
    nested.pop("DISPLAY", None)
    nested.pop("WINIT_UNIX_BACKEND", None)
    log = directory / "weston.log"
    with (
        log.open("wb") as stderr,
        subprocess.Popen(
            [
                "weston",
                "--backend=x11-backend.so",
                "--shell=kiosk-shell.so",
                "--use-pixman",
                "--socket=pixelui-gallery",
                "--width=900",
                "--height=680",
            ],
            env=outer,
            stdout=stderr,
            stderr=stderr,
        ) as compositor,
    ):
        try:
            window = wait_for(
                compositor,
                log,
                lambda trace: re.search(r"x11 output[^\n]*window id\s+(\d+)", trace),
                "Weston did not create an outer Xvfb window",
            )[1]
            run(outer, "windowfocus", "--sync", window)
            if with_atspi:
                from gallery_atspi_smoke import (
                    Atspi,
                    calendar_transition,
                    component_control,
                    numeric_control,
                    outline_control,
                    press,
                    relations_control,
                    selection_control,
                    set_enabled,
                    table_control,
                    table_wheel_control,
                    text_control,
                    window_node,
                )

                set_enabled(nested)
                Atspi.init()
            for index, title in enumerate(TITLES):
                trace = directory / f"panel-{index + 1:02d}.log"
                with (
                    trace.open("wb") as out,
                    subprocess.Popen(
                        [binary], env=nested, stderr=out, stdout=out
                    ) as gallery,
                ):
                    try:
                        hub = wait_for(
                            gallery,
                            trace,
                            lambda text: surfaces(text, HUB),
                            "No hub buffer",
                        )
                        time.sleep(0.25)
                        calendar_via_ax = with_atspi and title == "PixelUI — Calendar"
                        if calendar_via_ax:
                            press(window_node(gallery, HUB, "Calendar & time"))
                        else:
                            run(
                                outer,
                                "key",
                                "--delay",
                                "40",
                                *(["Tab"] * (index + 1)),
                                "Return",
                            )
                        panel = wait_for(
                            gallery,
                            trace,
                            lambda text, expected=title, known=hub: (
                                surfaces(text, expected) - known
                            ),
                            f"No independent native Wayland buffer for {title!r}",
                        )
                        print(
                            f"{index + 1:02d}: {title} committed a separate Wayland buffer",
                            flush=True,
                        )
                        if index == 0 and with_atspi:
                            numeric_control(gallery)
                        if index == 0 and with_component:
                            component_control(gallery, screen=False)
                        if calendar_via_ax:
                            calendar_transition(gallery)
                            print(
                                "Native Wayland AT-SPI opened the calendar and selected a date across the year boundary",
                                flush=True,
                            )
                        if title == "PixelUI — Text forms" and with_text:
                            text_control(gallery)
                        if title == "PixelUI — Text forms" and with_relations:
                            relations_control(gallery)
                        if title == "PixelUI — Navigation" and with_atspi:
                            selection_control(gallery)
                        if title == "PixelUI — Table" and with_table_pointer:
                            table_wheel_control(
                                gallery,
                                outer,
                                window,
                                retires_path=wheel_retires_path,
                                weston_kiosk=True,
                            )
                        if title == "PixelUI — Table" and with_table:
                            table_control(gallery)
                        if title == "PixelUI — Outline" and with_outline:
                            outline_control(gallery, lambda key: run(outer, "key", key))
                        if index == 0 and with_spinner:
                            check_spinner(gallery, trace, panel.pop(), outer)
                    finally:
                        terminate(gallery)
        finally:
            terminate(compositor)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--log-dir", type=Path, required=True)
    parser.add_argument("--check-spinner", action="store_true")
    parser.add_argument(
        "--check-atspi",
        action="store_true",
        help="Open and manipulate the calendar via the external AT-SPI bus",
    )
    parser.add_argument(
        "--check-component",
        action="store_true",
        help="Check AX hit testing without a Wayland screen origin",
    )
    parser.add_argument(
        "--check-relations",
        action="store_true",
        help="Verify live search-to-suggestions relations",
    )
    parser.add_argument(
        "--check-text",
        action="store_true",
        help="Verify Unicode text and password isolation",
    )
    parser.add_argument(
        "--check-table",
        action="store_true",
        help="Sort the real Gallery table via AT-SPI",
    )
    parser.add_argument(
        "--check-table-pointer",
        action="store_true",
        help="Wheel and click the real table through the nested Wayland pointer",
    )
    parser.add_argument(
        "--wheel-retires-path",
        action="store_true",
        help="Require the old row object's retirement when the AX adapter uses new paths",
    )
    parser.add_argument(
        "--check-outline",
        action="store_true",
        help="Check native outline keys and external AX visibility",
    )
    args = parser.parse_args()
    if args.wheel_retires_path and not args.check_table_pointer:
        parser.error("--wheel-retires-path requires --check-table-pointer")
    if (
        args.check_component
        or args.check_relations
        or args.check_text
        or args.check_table
        or args.check_table_pointer
        or args.check_outline
    ):
        args.check_atspi = True
    if args.check_atspi and not os.getenv("DBUS_SESSION_BUS_ADDRESS"):
        parser.error("--check-atspi requires dbus-run-session")
    args.log_dir.mkdir(parents=True, exist_ok=True)
    with (
        TemporaryDirectory(prefix="pixelui-weston-") as runtime,
        subprocess.Popen(
            [
                "Xvfb",
                "-screen",
                "0",
                "1280x900x24",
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
            exercise(
                args.binary.resolve(strict=True),
                args.log_dir,
                runtime,
                display,
                args.check_spinner,
                args.check_atspi,
                args.check_component,
                args.check_relations,
                args.check_text,
                args.check_table,
                args.check_outline,
                args.check_table_pointer,
                args.wheel_retires_path,
            )
        finally:
            terminate(xvfb)


if __name__ == "__main__":
    main()
