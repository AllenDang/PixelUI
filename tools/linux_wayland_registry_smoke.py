"""Act as an independent transient-seat client in the nested Sway smoke."""

import re
import socket
import struct
from contextlib import contextmanager

from gallery_wayland_smoke import read_wayland_log, wait_for

HEADER = struct.Struct("=II")
MANAGER = b"ext_transient_seat_manager_v1\0"


@contextmanager
def transient_seat(path):
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
        client.settimeout(4)
        client.connect(str(path))
        with client.makefile("rb") as reader:

            def send(obj, opcode, payload=b""):
                client.sendall(
                    HEADER.pack(obj, (8 + len(payload)) << 16 | opcode) + payload
                )

            def until(*objects):
                while header := reader.read(8):
                    sender, tag = HEADER.unpack(header)
                    length = (tag >> 16) - 8
                    if length < 0 or length % 4:
                        raise RuntimeError(
                            "Invalid message length from nested compositor"
                        )
                    payload = reader.read(length)
                    if len(payload) != length:
                        raise RuntimeError("Truncated transient seat message")
                    if sender in objects:
                        yield sender, tag & 0xFFFF, payload
                    elif sender == 1 and tag & 0xFFFF == 0:
                        raise RuntimeError(f"Wayland rejected seat peer: {payload!r}")
                raise RuntimeError("Wayland closed the transient seat peer")

            send(1, 1, struct.pack("=I", 2))  # wl_display.get_registry
            send(1, 0, struct.pack("=I", 3))  # wl_display.sync
            events = until(2, 3)
            # The nested compositor advertises its globals before sync. Only
            # registry events are relevant before the seat object exists.
            for sender, opcode, payload in events:
                if sender == 3:
                    raise RuntimeError(
                        "Nested Sway did not advertise ext-transient-seat-v1"
                    )
                if opcode != 0:
                    continue
                name, length = HEADER.unpack_from(payload)
                if payload[8 : 8 + length] == MANAGER:
                    break
            events.close()
            interface = MANAGER.ljust((len(MANAGER) + 3) & ~3, b"\0")
            send(2, 0, HEADER.pack(name, len(MANAGER)) + interface + HEADER.pack(1, 4))
            send(4, 0, struct.pack("=I", 5))  # manager.create
            _, opcode, payload = next(until(5))
            if opcode != 0:
                raise RuntimeError("Sway did not allow creation of a transient seat")
            try:
                yield struct.unpack("=I", payload)[0]
            finally:
                send(5, 0)  # seat.destroy removes the wl_seat global
                send(4, 1)  # manager.destroy


def check_shared_registry(process, trace, compositor_socket):
    log = read_wayland_log(trace)
    count = log.count(".get_registry(")
    if count != 1:
        raise RuntimeError(f"Expected one Gallery get_registry request, got {count}")
    after = len(log)
    with transient_seat(compositor_socket) as seat:

        def attached(log):
            log = log[after:]
            proxy = re.search(
                rf'\.bind\({seat}, "wl_seat", 5, new id \[unknown\][@#](\d+)\)', log
            )
            if proxy and re.search(
                rf"\.get_data_device\(new id wl_data_device@\d+, wl_seat@{proxy[1]}\)",
                log,
            ):
                return f"wl_seat@{proxy[1]}"
            return None

        proxy = wait_for(
            process, trace, attached, "No transfer device on the new wl_seat"
        )
        after = len(read_wayland_log(trace))
    wait_for(
        process,
        trace,
        lambda log: f".global_remove({seat})" in log[after:]
        and f"{proxy}.release()" in log[after:],
        "Retired wl_seat did not release the transfer seat proxy",
    )
    print(
        f"Shared Wayland registry: one discovery; transient seat {seat} bound to a data device, then retired",
        flush=True,
    )
