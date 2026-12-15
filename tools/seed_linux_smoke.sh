#!/usr/bin/env bash
set -euo pipefail

if (($# > 1)); then
    echo "Usage: $0 [archive.zip]" >&2
    exit 2
fi

runtime=$(mktemp -d)
x11_pid=
weston_pid=
cleanup() {
    if [[ -n "$x11_pid" ]]; then
        kill "$x11_pid" 2>/dev/null || true
        wait "$x11_pid" 2>/dev/null || true
    fi
    if [[ -n "$weston_pid" ]]; then
        kill "$weston_pid" 2>/dev/null || true
        wait "$weston_pid" 2>/dev/null || true
    fi
    rm -rf -- "$runtime"
}
trap cleanup EXIT

# Let Xvfb choose a free display and signal readiness on the same socket as the
# working Gallery probe. This server is private to the job and has no TCP listener.
Xvfb -screen 0 1280x900x24 -nolisten tcp -displayfd 3 \
    3>"$runtime/display" >"$runtime/xvfb.log" 2>&1 &
x11_pid=$!
for ((attempt = 0; attempt < 100; attempt++)); do
    [[ -s "$runtime/display" ]] && break
    kill -0 "$x11_pid" 2>/dev/null || break
    sleep 0.1
done
if ! read -r display <"$runtime/display" || [[ ! "$display" =~ ^[0-9]+$ ]]; then
    tail -60 "$runtime/xvfb.log" >&2
    exit 1
fi
if ! env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET -u XAUTHORITY \
    DISPLAY=":$display" python3 tools/seed_release.py smoke "$@"; then
    tail -60 "$runtime/xvfb.log" >&2
    exit 1
fi

export XDG_RUNTIME_DIR="$runtime"
log="$runtime/weston.log"
weston --no-config --backend=headless-backend.so --use-pixman \
    --socket=pixelui-seed --idle-time=0 >"$log" 2>&1 &
weston_pid=$!
for ((attempt = 0; attempt < 100; attempt++)); do
    [[ -S "$runtime/pixelui-seed" ]] && break
    kill -0 "$weston_pid" 2>/dev/null || break
    sleep 0.1
done
if [[ ! -S "$runtime/pixelui-seed" ]] || ! env -u DISPLAY -u WAYLAND_SOCKET \
    WAYLAND_DISPLAY=pixelui-seed python3 tools/seed_release.py smoke "$@"; then
    tail -60 "$log" >&2
    exit 1
fi
