#!/usr/bin/env bash
set -euo pipefail

if (($# > 1)); then
    echo "Usage: $0 [archive.zip]" >&2
    exit 2
fi

xvfb-run -a env -u WAYLAND_DISPLAY -u WAYLAND_SOCKET python3 tools/seed_release.py smoke "$@"

runtime=$(mktemp -d)
weston_pid=
cleanup() {
    if [[ -n "$weston_pid" ]]; then
        kill "$weston_pid" 2>/dev/null || true
        wait "$weston_pid" 2>/dev/null || true
    fi
    rm -rf -- "$runtime"
}
trap cleanup EXIT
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
