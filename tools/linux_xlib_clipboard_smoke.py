"""Exercise the real X11 clipboard worker against an independent python-xlib peer."""

import argparse
import os
import select
import subprocess
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from Xlib import X, Xatom, display, protocol

LIMIT = 1_048_576
PAYLOAD = ("前橋後 서울 東京 😀 é\n" * 12_000).encode()


def receive(connection, match, timeout=3):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        while connection.pending_events():
            event = connection.next_event()
            if match(event):
                return event
        remaining = max(0, deadline - time.monotonic())
        select.select([connection.fileno()], [], [], remaining)
    raise RuntimeError("Timed out waiting for an X11 selection event")


class Peer:
    def __init__(self, connection):
        self.connection = connection
        atom = connection.intern_atom
        self.clip = atom("CLIPBOARD")
        self.utf8 = atom("UTF8_STRING")
        self.incr = atom("INCR")
        self.targets = atom("TARGETS")
        self.timestamp = atom("TIMESTAMP")
        self.multiple = atom("MULTIPLE")
        self.pair = atom("ATOM_PAIR")
        self.data = atom("_TEST_PIXELUI_DATA")
        self.extra = atom("_TEST_PIXELUI_EXTRA")
        self.bad = atom("_TEST_PIXELUI_UNKNOWN_ENCODING")

    def window(self):
        return self.connection.screen().root.create_window(
            0,
            0,
            1,
            1,
            0,
            X.CopyFromParent,
            X.InputOutput,
            X.CopyFromParent,
            event_mask=X.PropertyChangeMask | X.StructureNotifyMask,
        )

    def convert(self, window, target):
        window.convert_selection(self.clip, target, self.data, X.CurrentTime)
        self.connection.flush()
        reply = receive(
            self.connection,
            lambda ev: ev.type == X.SelectionNotify and ev.requestor == window,
        )
        if (
            reply.selection != self.clip
            or reply.target != target
            or reply.property != self.data
        ):
            raise RuntimeError("SelectionNotify did not match the requested conversion")

    def get(self, window, atom):
        value = window.get_full_property(atom, X.AnyPropertyType)
        if value is None:
            raise RuntimeError("The clipboard property is absent")
        return value

    def multiple_request(self, window):
        window.change_property(
            self.data,
            self.pair,
            32,
            [
                self.timestamp,
                self.extra,
                self.bad,
                self.bad,
                self.timestamp,
                0x7FFFFFEE,
                self.timestamp,
                self.extra,
            ],
        )
        self.convert(window, self.multiple)
        pairs = self.get(window, self.data)
        if pairs.property_type != self.pair or list(pairs.value) != [
            self.timestamp,
            self.extra,
            self.bad,
            X.NONE,
            self.timestamp,
            X.NONE,
            self.timestamp,
            X.NONE,
        ]:
            raise RuntimeError(
                "MULTIPLE did not preserve the success/failure pair results"
            )
        stamp = self.get(window, self.extra)
        if (
            stamp.property_type != Xatom.INTEGER
            or len(stamp.value) != 1
            or stamp.value[0] == 0
        ):
            raise RuntimeError(
                "The clipboard owner did not expose an X server timestamp"
            )

    def read_chunks(self, window):
        self.convert(window, self.utf8)
        header = self.get(window, self.data)
        if header.property_type != self.incr or list(header.value) != [len(PAYLOAD)]:
            raise RuntimeError(
                "Expected a real INCR reply for the large UTF-8 selection"
            )
        result = bytearray()
        while len(result) <= len(PAYLOAD):
            window.delete_property(self.data)
            self.connection.flush()
            receive(
                self.connection,
                lambda ev: (
                    ev.type == X.PropertyNotify
                    and ev.window == window
                    and ev.atom == self.data
                    and ev.state == X.PropertyNewValue
                ),
            )
            chunk = self.get(window, self.data)
            if chunk.property_type != self.utf8 or chunk.format != 8:
                raise RuntimeError("Wrong INCR chunk type")
            if not len(chunk.value):
                window.delete_property(self.data)
                self.connection.flush()
                return bytes(result)
            result.extend(chunk.value)
        raise RuntimeError("Clipboard owner exceeded its advertised length")

    def owner(self, window):
        window.set_selection_owner(self.clip, X.CurrentTime)
        if self.connection.get_selection_owner(self.clip) != window:
            raise RuntimeError("Could not become the independent clipboard owner")

    def request(self, owner):
        return receive(
            self.connection,
            lambda ev: ev.type == X.SelectionRequest and ev.owner == owner,
        )

    def response(self, request, data, fmt, kind):
        prop = X.NONE
        if data is not None:
            prop = request.property
            request.requestor.change_property(prop, kind, fmt, data)
        request.requestor.send_event(
            protocol.event.SelectionNotify(
                time=request.time,
                requestor=request.requestor,
                selection=request.selection,
                target=request.target,
                property=prop,
            )
        )
        self.connection.flush()

    def offer_chunks(self, request, payload, hint, expected_to_fit):
        request.requestor.change_attributes(
            event_mask=X.PropertyChangeMask | X.StructureNotifyMask
        )
        self.response(request, [hint], 32, self.incr)
        for start in range(0, len(payload) + 1, 61_131):
            event = receive(
                self.connection,
                lambda ev: (
                    ev.window == request.requestor
                    and (
                        ev.type == X.DestroyNotify
                        or (
                            ev.type == X.PropertyNotify
                            and ev.atom == request.property
                            and ev.state == X.PropertyDelete
                        )
                    )
                    if ev.type in (X.PropertyNotify, X.DestroyNotify)
                    else False
                ),
            )
            if event.type == X.DestroyNotify:
                if expected_to_fit:
                    raise RuntimeError("Requestor disappeared during valid INCR")
                return
            request.requestor.change_property(
                request.property, self.utf8, 8, payload[start : start + 61_131]
            )
            self.connection.flush()
        if expected_to_fit and len(payload) % 61_131:
            receive(
                self.connection,
                lambda ev: (
                    ev.type == X.PropertyNotify
                    and ev.window == request.requestor
                    and ev.atom == request.property
                    and ev.state == X.PropertyDelete
                ),
            )
            request.requestor.change_property(request.property, self.utf8, 8, b"")
            self.connection.flush()


def exercise(binary, env, peer):
    with TemporaryDirectory() as folder:
        fixture = Path(folder, "payload.txt")
        fixture.write_bytes(PAYLOAD)
        with subprocess.Popen(
            [binary, "x11-clipboard-write", fixture],
            env=env,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        ) as child:
            try:
                if (
                    not select.select([child.stdout], [], [], 3)[0]
                    or child.stdout.readline() != b"clipboard ready\n"
                ):
                    raise RuntimeError("Clipboard writer did not start")
                # Kill one requestor after its initial INCR offer. A different
                # requestor must still reach the same app-wide clipboard owner.
                abandoned = peer.window()
                peer.convert(abandoned, peer.utf8)
                abandoned.destroy()
                peer.connection.sync()
                receiver = peer.window()
                peer.multiple_request(receiver)
                if peer.read_chunks(receiver) != PAYLOAD:
                    raise RuntimeError(
                        "Independent INCR reader did not recover exact UTF-8"
                    )
                receiver.destroy()
                _, errors = child.communicate(input=b"\n", timeout=3)
                if child.returncode:
                    raise RuntimeError(f"Clipboard writer failed: {errors!r}")
            finally:
                if child.poll() is None:
                    child.kill()

    independent = peer.window()
    peer.owner(independent)
    cases = (
        ("large", PAYLOAD, len(PAYLOAD), None),
        ("oversized after small hint", b"x" * (LIMIT + 1234), 12, b"ClipboardLimit"),
        ("oversized hint", b"", LIMIT + 1, b"ClipboardLimit"),
        ("no reply", None, 0, b"ClipboardTransfer"),
        ("legacy Latin-1", b"caf\xe9", 0, None),
    )
    for case, data, hint, expected_error in cases:
        with subprocess.Popen(
            [binary, "x11-clipboard-read"],
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        ) as child:
            try:
                request = peer.request(independent)
                if case == "legacy Latin-1":
                    while request.target != Xatom.STRING:
                        peer.response(request, None, 0, 0)
                        request = peer.request(independent)
                    peer.response(request, data, 8, Xatom.STRING)
                elif case == "oversized hint":
                    request.requestor.change_attributes(
                        event_mask=X.StructureNotifyMask
                    )
                    peer.response(request, [hint], 32, peer.incr)
                elif data is not None:
                    peer.offer_chunks(request, data, hint, expected_error is None)
                value, errors = child.communicate(timeout=3)
                if expected_error is None:
                    expected = "café".encode() if case == "legacy Latin-1" else PAYLOAD
                    if child.returncode or value != expected:
                        raise RuntimeError(
                            f"Clipboard read failed ({case}): {child.returncode}, {errors!r}"
                        )
                elif not child.returncode or value or expected_error not in errors:
                    raise RuntimeError(
                        f"Expected rejection ({case}), got {child.returncode} {errors!r}"
                    )
            finally:
                if child.poll() is None:
                    child.kill()
    print(
        "X11 clipboard verified ICCCM MULTIPLE/TIMESTAMP, both INCR directions, abandoned peer, oversized and stalled transfer rejection, and Latin-1 fallback"
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("probe", type=Path)
    binary = parser.parse_args().probe.resolve(strict=True)
    with subprocess.Popen(
        ["Xvfb", "-screen", "0", "800x600x24", "-nolisten", "tcp", "-displayfd", "1"],
        stdout=subprocess.PIPE,
        text=True,
    ) as xvfb:
        try:
            number = xvfb.stdout.readline().strip()
            if not number.isdecimal():
                raise RuntimeError("No disposable X server")
            env = dict(os.environ, DISPLAY=":" + number)
            connection = display.Display(env["DISPLAY"])
            try:
                exercise(binary, env, Peer(connection))
            finally:
                connection.close()
        finally:
            xvfb.terminate()


if __name__ == "__main__":
    main()
