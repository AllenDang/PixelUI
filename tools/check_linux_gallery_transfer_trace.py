"""Check live Gallery clipboard and v3 copy-DnD traces from the GTK smoke."""

import argparse
from dataclasses import dataclass, field
from pathlib import Path

from check_linux_gallery_window_trace import LINE, object_arg
from gallery_wayland_smoke import read_wayland_log

UTF8 = '"text/plain;charset=utf-8"'
URI = '"text/uri-list"'
STAMP_PREFIX = '"application/x-pixelui-selection-'


@dataclass
class Offer:
    types: set[str] = field(default_factory=set)
    serial: str | None = None
    accepted: bool = False
    copy_only: bool = False
    action: str = "0"
    dropped: bool = False
    received: bool = False
    finished: bool = False


def check_trace(text, clipboard, reject_drop=False, expected_drops=1, *, cancelled_first=False):
    offers = {}
    selections = {}
    local_stamps = {}
    local_sources = set()
    drags = {}
    own_echo = own_send = external_received = completed_drop = 0
    cancelled = 0
    for index, line in enumerate(text.splitlines(), 1):
        match = LINE.fullmatch(line)
        if not match:
            continue
        request, obj, method, payload = match.groups()
        args = payload.split(", ")
        kind = obj.split("@", 1)[0]

        def need(condition, reason, *, row=index, trace_line=line):
            if not condition:
                raise ValueError(f"line {row}: {reason}: {trace_line}")

        if kind == "wl_data_source":
            if request and method == "offer" and payload.startswith(STAMP_PREFIX):
                local_stamps[obj] = payload
            elif not request and method == "send" and obj in local_sources:
                need(
                    len(args) == 2 and args[1].startswith("fd "),
                    "clipboard send has no fd",
                )
                own_send += args[0] == UTF8
        elif kind == "wl_data_device":
            if not request and method == "data_offer":
                offers[object_arg(payload)] = Offer()
            elif request and method == "set_selection" and args[0] in local_stamps:
                local_sources.add(args[0])
            elif not request and method == "selection":
                selections[obj] = payload
                if offer := offers.get(payload):
                    own_echo += any(
                        stamp in offer.types for stamp in local_stamps.values()
                    )
            elif not request and method == "enter":
                if offer := offers.get(args[-1]):
                    drags[obj] = offer
                    offer.serial = args[0]
            elif not request and method == "drop":
                if offer := drags.get(obj):
                    offer.dropped = True
            elif not request and method == "leave":
                drags.pop(obj, None)
        elif offer := offers.get(obj):
            if not request and method == "offer":
                offer.types.add(payload)
            elif request and method == "accept" and args[-1] == URI:
                need(
                    offer.serial == args[0] and URI in offer.types,
                    "accepted an unannounced URI or the wrong enter serial",
                )
                offer.accepted = True
            elif request and method == "set_actions":
                offer.copy_only = args == ["1", "1"]
            elif not request and method == "action":
                offer.action = payload
            elif request and method == "receive":
                need(len(args) == 2 and args[1].startswith("fd "), "receive has no fd")
                if clipboard:
                    need(
                        obj in selections.values(),
                        "received from a non-selection offer",
                    )
                    need(
                        not any(
                            stamp in offer.types for stamp in local_stamps.values()
                        ),
                        "own clipboard requested through a pipe",
                    )
                    need(
                        args[0] == UTF8 and UTF8 in offer.types,
                        "external receive lost the preferred UTF-8 MIME",
                    )
                    external_received += 1
                else:
                    need(
                        offer.dropped
                        and offer.accepted
                        and offer.copy_only
                        and offer.action == "1"
                        and args[0] == URI,
                        "URI receive is not a negotiated copy drop",
                    )
                    need(not offer.received, "one drop requested the same offer twice")
                    offer.received = True
            elif request and method == "finish":
                need(
                    offer.received and not offer.finished,
                    "finish before receive or duplicate finish",
                )
                offer.finished = True
            elif request and method == "destroy":
                if not clipboard and offer.received:
                    if reject_drop:
                        need(not offer.finished, "rejected drop reported a successful copy")
                    elif cancelled_first and completed_drop == 0:
                        need(not offer.finished, "compositor-cancelled first drop was finished")
                        cancelled += 1
                    else:
                        need(offer.finished, "destroy before finishing the copy")
                    completed_drop += 1
                del offers[obj]
    if clipboard:
        if not (own_echo and own_send and external_received):
            raise ValueError(
                "expected own source echo, external FD send, and external selection receive"
            )
        return f"own echo {own_echo}, UTF-8 FD send {own_send}, external UTF-8 receive {external_received}"
    outcome = "receive/destroy without finish" if reject_drop else "receive/finish/destroy"
    if completed_drop != expected_drops:
        raise ValueError(f"expected {expected_drops} negotiated copy/{outcome}, saw {completed_drop}")
    if cancelled_first and cancelled != 1:
        raise ValueError("missing cancelled first offer")
    count = "one" if completed_drop == 1 else str(completed_drop)
    return f"{count} URI copy/{outcome}" + (" (first offer cancelled)" if cancelled else "")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "logs", type=Path, help="directory produced by tools/wayland_services_diagnostic.sh"
    )
    parser.add_argument("--expect-rejected-drop", action="store_true")
    parser.add_argument("--expected-drops", type=int, default=1)
    parser.add_argument("--cancelled-first", action="store_true")
    args = parser.parse_args()
    for name in ("clipboard", "drop"):
        path = args.logs / f"{name}.log"
        try:
            summary = check_trace(read_wayland_log(path), name == "clipboard", args.expect_rejected_drop, args.expected_drops, cancelled_first=args.cancelled_first)
            print(f"Wayland {name}: {summary}")
        except ValueError as error:
            parser.error(f"{path}: {error}")


if __name__ == "__main__":
    main()
