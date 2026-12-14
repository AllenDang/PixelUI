"""Observe the shipped demo from outside; no smoke-mode code in the application."""

import ctypes as ct
import plistlib
import re
import subprocess
import sys
import time


def macos_window(pid, minimum=1):
    cg = ct.CDLL("/System/Library/Frameworks/CoreGraphics.framework/CoreGraphics")
    cf = ct.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
    pointer = ct.c_void_p
    cg.CGWindowListCopyWindowInfo.argtypes = (ct.c_uint32, ct.c_uint32)
    cg.CGWindowListCopyWindowInfo.restype = pointer
    cf.CFPropertyListCreateData.argtypes = (
        pointer,
        pointer,
        ct.c_ulong,
        ct.c_ulong,
        pointer,
    )
    cf.CFPropertyListCreateData.restype = pointer
    cf.CFDataGetBytePtr.argtypes, cf.CFDataGetBytePtr.restype = (pointer,), pointer
    cf.CFDataGetLength.argtypes, cf.CFDataGetLength.restype = (pointer,), ct.c_long
    cf.CFRelease.argtypes, cf.CFRelease.restype = (pointer,), None

    def ready():
        listing = cg.CGWindowListCopyWindowInfo(1, 0)  # On-screen windows only.
        if not listing:
            return False
        try:
            data = cf.CFPropertyListCreateData(
                None, listing, 200, 0, None
            )  # Binary plist.
            if not data:
                return False
            try:
                windows = plistlib.loads(
                    ct.string_at(cf.CFDataGetBytePtr(data), cf.CFDataGetLength(data))
                )
            finally:
                cf.CFRelease(data)
        finally:
            cf.CFRelease(listing)
        return (
            sum(
                w.get("kCGWindowOwnerPID") == pid and w.get("kCGWindowLayer") == 0
                for w in windows
            )
            >= minimum
        )

    return ready


def windows_window(pid):
    from ctypes import wintypes as w

    api = ct.WinDLL("user32", use_last_error=True)
    callback = ct.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    api.EnumWindows.argtypes, api.EnumWindows.restype = (callback, w.LPARAM), w.BOOL
    api.GetWindowThreadProcessId.argtypes = (w.HWND, ct.POINTER(w.DWORD))
    api.IsWindowVisible.argtypes = (w.HWND,)
    api.GetWindowTextW.argtypes = (w.HWND, w.LPWSTR, ct.c_int)

    def ready():
        found = False

        @callback
        def inspect(hwnd, _):
            nonlocal found
            owner = w.DWORD()
            api.GetWindowThreadProcessId(hwnd, ct.byref(owner))
            if owner.value == pid and api.IsWindowVisible(hwnd):
                title = ct.create_unicode_buffer(32)
                api.GetWindowTextW(hwnd, title, len(title))
                found |= title.value == "pixelui"
            return True

        if not api.EnumWindows(inspect, 0):
            raise ct.WinError(ct.get_last_error())
        return found

    return ready


def x11_window():
    # The smoke script gives this app an isolated Xvfb display, so title is unique.
    tree = subprocess.check_output(["xwininfo", "-root", "-tree"], text=True, timeout=3)
    for window in re.findall(r'^\s*(0x[0-9a-fA-F]+) "pixelui":', tree, re.MULTILINE):
        info = subprocess.check_output(
            ["xwininfo", "-id", window], text=True, timeout=3
        )
        if "Map State: IsViewable" in info:
            return True
    return False


def wayland_submitted(trace):
    for xdg, surface in re.findall(
        r"get_xdg_surface\(new id (xdg_surface@\d+), (wl_surface@\d+)\)", trace
    ):
        if f"{xdg}.get_toplevel(" in trace and re.search(
            rf"{surface}\.attach\(wl_buffer@\d+,[^\n]*\).*?{surface}\.commit\(\)",
            trace,
            re.DOTALL,
        ):
            return True
    return False


def observe(binary, env, *, macos_windows=1):
    log = binary.parent / "window.log"
    wayland = sys.platform == "linux" and bool(
        env.get("WAYLAND_DISPLAY") or env.get("WAYLAND_SOCKET")
    )
    if wayland:
        env = {**env, "WAYLAND_DEBUG": "client"}
    with (
        log.open("wb") as stderr,
        subprocess.Popen(
            [binary],
            cwd=binary.parent,
            env=env,
            stdout=subprocess.DEVNULL,
            stderr=stderr,
        ) as proc,
    ):
        try:
            if sys.platform == "darwin":
                ready = macos_window(proc.pid, minimum=macos_windows)
                method = f"AppKit mapped windows (at least {macos_windows})"
            elif sys.platform == "win32":
                ready, method = windows_window(proc.pid), "Win32 visible window"
            elif wayland:

                def ready():
                    return wayland_submitted(log.read_text(errors="replace"))

                method = "Wayland top-level buffer submission"
            else:
                ready, method = x11_window, "X11 viewable window"
            deadline = time.monotonic() + 20
            while time.monotonic() < deadline and proc.poll() is None:
                if ready():
                    time.sleep(0.25)
                    if proc.poll() is None:
                        return method
                    break
                time.sleep(0.05)
            raise RuntimeError(
                f"{method} not sustained (exit={proc.poll()}):\n{log.read_text(errors='replace')[-4000:]}"
            )
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait()
