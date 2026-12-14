"""Check the private Linux Gallery's xdg/SHM requests in WAYLAND_DEBUG logs."""

import argparse
from collections import Counter
from dataclasses import dataclass, field
from pathlib import Path
import re

from gallery_wayland_smoke import read_wayland_log

LINE = re.compile(
    r"^\[[^\]]+\]\s*(?:\{[^}]*\}\s*)?(?:(->)\s+)?((?:wl|xdg)_\w+@\d+)\.(\w+)\((.*)\)\s*$"
)


@dataclass
class Window:
    wm: str
    toplevel: str = ""
    title: bool = False
    app_id: bool = False
    initial: bool = False
    configures: list[int] = field(default_factory=list)
    acked: bool = False
    scaled: bool = False
    pending: str | None = None
    damaged: bool = False
    role_destroyed: bool = False
    xdg_destroyed: bool = False


def object_arg(arg):
    return arg.strip().removeprefix("new id ")


def check(trace):
    windows = {}
    xdg = {}
    toplevel = {}
    buffers = {}
    busy = {}
    pings = set()
    counts = Counter()
    for line_number, line in enumerate(trace.splitlines(), 1):
        match = LINE.fullmatch(line)
        if not match:
            continue
        request, obj, method, payload = match.groups()
        args = payload.split(", ")
        kind = obj.split("@", 1)[0]

        def need(condition, reason):
            if not condition:
                raise ValueError(f"line {line_number}: {reason}: {line}")

        if kind == "xdg_wm_base":
            if request and method == "get_xdg_surface":
                role, surface = map(object_arg, args)
                need(
                    surface not in windows and role not in xdg, "reused live window ID"
                )
                windows[surface] = Window(obj)
                xdg[role] = surface
            elif not request and method == "ping":
                pings.add((obj, payload))
            elif request and method == "pong":
                need((obj, payload) in pings, "pong does not match a server ping")
                pings.remove((obj, payload))
                counts["pongs"] += 1
            elif request and method == "destroy":
                need(
                    not any(window.wm == obj for window in windows.values()),
                    "shell destroyed before its surfaces",
                )
            continue

        if obj in xdg:
            window = windows[xdg[obj]]
            if request and method == "get_toplevel":
                role = object_arg(args[0])
                need(
                    not window.toplevel and role not in toplevel,
                    "reused live toplevel ID",
                )
                window.toplevel = role
                toplevel[role] = xdg[obj]
            elif not request and method == "configure":
                need(window.initial, "configure before initial commit")
                window.configures.append(int(payload))
            elif request and method == "ack_configure":
                serial = int(payload)
                need(
                    serial in window.configures,
                    "ack does not match an outstanding configure",
                )
                del window.configures[: window.configures.index(serial) + 1]
                window.acked = True
                counts["acks"] += 1
            elif request and method == "destroy":
                need(window.role_destroyed, "xdg surface destroyed before its toplevel")
                window.xdg_destroyed = True
                del xdg[obj]
            continue

        if obj in toplevel:
            window = windows[toplevel[obj]]
            if request and method == "set_title":
                window.title = bool(payload.strip('"'))
            elif request and method == "set_app_id":
                window.app_id = bool(payload.strip('"'))
            elif request and method == "destroy":
                window.role_destroyed = True
                del toplevel[obj]
            continue

        if kind == "wl_shm_pool" and request and method == "create_buffer":
            buffer = object_arg(args[0])
            need(buffer not in buffers, "reused live SHM buffer ID")
            buffers[buffer] = (int(args[2]), int(args[3]))
        elif obj in buffers:
            if not request and method == "release":
                need(obj in busy, "release without an in-flight buffer")
                del busy[obj]
                counts["releases"] += 1
            elif request and method == "destroy":
                del buffers[obj]
                busy.pop(obj, None)
        elif obj in windows and request:
            window = windows[obj]
            if method == "set_buffer_scale":
                need(
                    window.pending is None and int(payload) > 0,
                    "bad buffer scale ordering",
                )
                window.scaled = True
            elif method == "attach":
                buffer = object_arg(args[0])
                need(
                    window.acked and not window.configures,
                    "attach before configure ack",
                )
                need(
                    window.scaled and window.pending is None,
                    "attach without scale or with a pending buffer",
                )
                need(
                    buffer in buffers and buffer not in busy,
                    "attached a missing or busy SHM buffer",
                )
                need(args[1:] == ["0", "0"], "unexpected attach offset")
                window.pending = buffer
            elif method == "damage_buffer":
                need(window.pending is not None, "damage before attach")
                x, y, width, height = map(int, args)
                extent_x, extent_y = buffers[window.pending]
                need(
                    x >= 0
                    and y >= 0
                    and width > 0
                    and height > 0
                    and x + width <= extent_x
                    and y + height <= extent_y,
                    "damage outside SHM buffer",
                )
                window.damaged = True
            elif method == "commit":
                if not window.initial:
                    need(
                        window.toplevel
                        and window.title
                        and window.app_id
                        and window.pending is None,
                        "initial commit missing window metadata or carrying a buffer",
                    )
                    window.initial = True
                    counts["windows"] += 1
                else:
                    need(
                        window.pending is not None and window.damaged,
                        "SHM commit without attach and damage",
                    )
                    busy[window.pending] = obj
                    need(
                        sum(owner == obj for owner in busy.values()) <= 2,
                        "more than two in-flight buffers for one window",
                    )
                    window.pending = None
                    window.damaged = window.scaled = False
                    counts["submits"] += 1
            elif method == "destroy":
                need(window.xdg_destroyed, "surface destroyed before its xdg role")
                need(
                    obj not in busy.values(),
                    "surface destroyed before retiring its busy buffers",
                )
                del windows[obj]
                counts["closes"] += 1
    if not counts["windows"] or not counts["submits"]:
        raise ValueError("expected at least one complete window/submit sequence")
    return counts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("traces", type=Path, nargs="+")
    parser.add_argument(
        "--require-roundtrips",
        action="store_true",
        help="also require ping/pong, release and native close evidence",
    )
    args = parser.parse_args()
    totals = Counter()
    for path in args.traces:
        try:
            totals.update(check(read_wayland_log(path)))
        except ValueError as error:
            parser.error(f"{path}: {error}")
    if args.require_roundtrips and not all(
        totals[key] for key in ("pongs", "releases", "closes")
    ):
        parser.error("expected matched server pings, buffer releases and native closes")
    print(
        f"Wayland requests: {len(args.traces)} trace(s), "
        + ", ".join(f"{key}={totals[key]}" for key in sorted(totals))
    )


if __name__ == "__main__":
    main()
