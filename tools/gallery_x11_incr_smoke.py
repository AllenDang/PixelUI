"""Exercise XDND INCR with an independent X11 source on a disposable server."""

import argparse
import os
import subprocess
import time
from pathlib import Path
from tempfile import TemporaryDirectory

from gallery_x11_drop_smoke import NAME, stop
from gallery_x11_smoke import run, wait_display, wait_window
from linux_xlib_clipboard_smoke import receive
from Xlib import X, Xatom, display, protocol

LIMIT = 1_048_576


class Source:
    def __init__(self, connection, target):
        self.connection = connection
        self.target = connection.create_resource_object("window", int(target))
        self.window = self.helper()
        atom = connection.intern_atom
        self.selection = atom("XdndSelection")
        self.uri = atom("text/uri-list")
        self.types = atom("XdndTypeList")
        self.copy = atom("XdndActionCopy")
        self.status = atom("XdndStatus")
        self.finished = atom("XdndFinished")
        self.incr = atom("INCR")
        self.clock = atom("_PIXELUI_XDND_FIXTURE_CLOCK")
        self.serial = 0

    def helper(self):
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

    def send(self, name, *args):
        words = [self.window.id, *args]
        self.target.send_event(
            protocol.event.ClientMessage(
                window=self.target,
                client_type=self.connection.intern_atom(name),
                data=(32, words + [0] * (5 - len(words))),
            )
        )
        self.connection.flush()

    def stamp(self):
        self.serial += 1
        self.window.change_property(self.clock, Xatom.INTEGER, 32, [self.serial])
        self.connection.flush()
        return receive(
            self.connection,
            lambda ev: (
                ev.type == X.PropertyNotify
                and ev.window == self.window
                and ev.atom == self.clock
            ),
        ).time

    def start(self):
        timestamp = self.stamp()
        self.window.set_selection_owner(self.selection, timestamp)
        if self.connection.get_selection_owner(self.selection) != self.window:
            raise RuntimeError("Could not own XdndSelection on the server")
        self.window.change_property(
            self.types, Xatom.ATOM, 32, [Xatom.STRING, self.uri]
        )
        self.send("XdndEnter", (5 << 24) | 1)
        self.send("XdndPosition", 0, (210 << 16) | 120, timestamp, self.copy)
        reply = self.message(self.status)
        if reply[0] != self.target.id or not reply[1] & 1 or reply[4] != self.copy:
            raise RuntimeError(f"Native target refused the XDND copy: {reply!r}")
        self.send("XdndDrop", 0, timestamp)
        request = receive(
            self.connection,
            lambda ev: ev.type == X.SelectionRequest and ev.owner == self.window,
        )
        if (
            request.selection != self.selection
            or request.target != self.uri
            or request.time != timestamp
            or request.property == X.NONE
        ):
            raise RuntimeError("Unexpected XDND selection request")
        if request.requestor == self.target:
            raise RuntimeError("Expected each conversion to get an isolated requestor")
        request.requestor.change_attributes(
            event_mask=X.PropertyChangeMask | X.StructureNotifyMask
        )
        return request

    def message(self, kind):
        ev = receive(
            self.connection,
            lambda ev: (
                ev.type == X.ClientMessage
                and ev.window == self.window
                and ev.client_type == kind
            ),
        )
        wire_format, words = ev.data
        if wire_format != 32:
            raise RuntimeError("Invalid XDND reply format")
        return words

    def notify(self, window, request):
        window.send_event(
            protocol.event.SelectionNotify(
                time=request.time,
                requestor=request.requestor,
                selection=request.selection,
                target=request.target,
                property=request.property,
            )
        )
        self.connection.flush()

    def header(self, request, hint):
        request.requestor.change_property(request.property, self.incr, 32, [hint])
        self.notify(request.requestor, request)

    def ack(self, request):
        receive(
            self.connection,
            lambda ev: (
                ev.type == X.PropertyNotify
                and ev.window == request.requestor
                and ev.atom == request.property
                and ev.state == X.PropertyDelete
            ),
        )

    def chunk(self, request, payload, kind=None):
        request.requestor.change_property(
            request.property, self.uri if kind is None else kind, 8, payload
        )
        self.connection.flush()

    def finish(self, request, expected):
        words = self.message(self.finished)
        if (
            words[0] != self.target.id
            or bool(words[1] & 1) != expected
            or words[2] != (self.copy if expected else X.NONE)
        ):
            raise RuntimeError(
                f"Unexpected XdndFinished, expected {expected}: {words!r}"
            )
        receive(
            self.connection,
            lambda ev: ev.type == X.DestroyNotify and ev.window == request.requestor,
        )


def transfers(source, uri, drops):
    request = source.start()
    source.header(request, LIMIT + 1)
    source.finish(request, False)

    request = source.start()
    source.header(request, 0)
    source.ack(request)
    source.chunk(request, uri, kind=Xatom.STRING)
    source.finish(request, False)

    request = source.start()
    source.header(request, len(uri))
    source.ack(request)
    source.chunk(request, uri)
    source.ack(request)
    replacement = source.helper()
    replacement.set_selection_owner(source.selection, source.stamp())
    if source.connection.get_selection_owner(source.selection) != replacement:
        raise RuntimeError("Could not replace the INCR selection owner")
    source.chunk(request, b"")
    source.finish(request, False)
    replacement.destroy()

    # The INCR header is not an upper bound. Reject an aggregate overflow even
    # when each data property fits and the source used a plausible small hint.
    request = source.start()
    source.header(request, 1)
    source.ack(request)
    block = b"x" * (64 * 1024)
    for _ in range(LIMIT // len(block)):
        source.chunk(request, block)
        source.ack(request)
    source.chunk(request, b"!")
    source.finish(request, False)

    # A stalled stream can contain a complete-looking URI. It must not deliver
    # without a terminator, and its requestor is retired on the deadline.
    stalled = source.start()
    source.header(stalled, len(uri))
    source.ack(stalled)
    source.chunk(stalled, uri)
    source.ack(stalled)
    source.finish(stalled, False)
    assert not drops(), "a failed or unterminated transfer delivered a file"

    # A late notification from the abandoned transfer precedes the real reply.
    request = source.start()
    if request.requestor == stalled.requestor:
        raise RuntimeError("The new drop reused the expired requestor")
    source.notify(source.target, stalled)
    source.header(request, len(uri))
    source.ack(request)
    for start in range(0, len(uri), 7):
        source.chunk(request, uri[start : start + 7])
        source.ack(request)
    assert not drops(), "INCR delivered before its zero-length terminator"
    source.chunk(request, b"")
    source.finish(request, True)


def exercise(binary, env):
    with TemporaryDirectory() as scratch:
        path = Path(scratch, NAME)
        path.touch()
        log = Path(scratch, "gallery.log")
        with (
            log.open("wb") as output,
            subprocess.Popen([binary], env=env, stdout=output, stderr=output) as app,
        ):
            try:
                hub = wait_window(app, "PixelUI — Gallery", env)
                run(env, "windowfocus", "--sync", hub)
                run(env, "key", "--delay", "55", *(["Tab"] * 12), "Return")
                target = wait_window(app, "pixelui — Desktop services", env)
                connection = display.Display(env["DISPLAY"])
                try:

                    def drops():
                        return [
                            line
                            for line in log.read_text(errors="replace").splitlines()
                            if line.startswith("drop: ")
                        ]

                    source = Source(connection, target)
                    transfers(source, (path.as_uri() + "\r\n").encode("ascii"), drops)
                    deadline = time.monotonic() + 3
                    while (
                        not drops()
                        and time.monotonic() < deadline
                        and app.poll() is None
                    ):
                        time.sleep(0.02)
                    if drops() != [f'drop: Some("{NAME}")']:
                        raise RuntimeError(
                            f"Expected one exact local file after XDND completion: {drops()!r}"
                        )
                    print(
                        "XDND INCR: bounded stream and exact Unicode file; timeout, stale reply, wrong type and overflow rejected"
                    )
                finally:
                    connection.close()
            finally:
                stop(app)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    binary = parser.parse_args().binary.resolve(strict=True)
    with subprocess.Popen(
        ["Xvfb", "-screen", "0", "1280x900x24", "-nolisten", "tcp", "-displayfd", "1"],
        stdout=subprocess.PIPE,
        text=True,
    ) as server:
        try:
            number = server.stdout.readline().strip()
            if not number.isascii() or not number.isdecimal():
                raise RuntimeError("Xvfb did not supply its display number")
            env = dict(os.environ, DISPLAY=":" + number, NO_AT_BRIDGE="1")
            env.pop("WAYLAND_DISPLAY", None)
            env.pop("WAYLAND_SOCKET", None)
            wait_display(server, env)
            exercise(binary, env)
        finally:
            stop(server)


if __name__ == "__main__":
    main()
