#!/usr/bin/env bash
# Non-root KWin in a disposable Xvfb and session bus. Pass a staged Hangul fixture only.
set -euo pipefail
[[ -f /.dockerenv && $(id -u) -ne 0 && -n ${DBUS_SESSION_BUS_ADDRESS:-} ]]
binary=$(realpath "$1")
logs=$(realpath "$2")
{ getconf GNU_LIBC_VERSION; dpkg-query -W kwin-wayland fcitx5 fcitx5-hangul libhangul1; sha256sum "$binary"; } >"$logs/environment.txt"
work=$(mktemp -d)
export HOME="$work/home" XDG_RUNTIME_DIR="$work/run" DISPLAY=:93 LC_ALL=C.UTF-8 LANG=C.UTF-8
export XDG_SESSION_TYPE=wayland LIBGL_ALWAYS_SOFTWARE=1 XDG_CURRENT_DESKTOP=KDE
export PIXELUI_TEST_FCITX_LOG="$logs/fcitx.trace"
mkdir -m 700 "$HOME" "$XDG_RUNTIME_DIR"
mkdir -p "$HOME/.config/fcitx5"
cleanup() { for child in $(jobs -p); do kill "$child" 2>/dev/null || true; done; wait || true; rm -rf "$work"; }
trap cleanup EXIT
cat >"$HOME/.config/fcitx5/profile" <<'EOF'
[Groups/0]
Name=Default
Default Layout=us
DefaultIM=hangul
[Groups/0/Items/0]
Name=keyboard-us
[Groups/0/Items/1]
Name=hangul
[GroupOrder]
0=Default
EOF
cat >"$work/fcitx-wrapper" <<'EOF'
#!/usr/bin/env bash
exec env -u DISPLAY WAYLAND_DEBUG=client fcitx5 -D -r --enable=wayland --disable=xim >"$PIXELUI_TEST_FCITX_LOG" 2>&1
EOF
chmod +x "$work/fcitx-wrapper"
wait_for() {
    for ((n=0; n<150; n++)); do "$@" && return 0; sleep .1; done
    printf 'Timed out: %s\n' "$*" >&2; return 1
}
Xvfb "$DISPLAY" -screen 0 1280x900x24 -nolisten tcp >"$logs/xvfb.log" 2>&1 &
wait_for xdpyinfo >/dev/null 2>&1
openbox >"$logs/host-wm.log" 2>&1 &
kwin_wayland --x11-display "$DISPLAY" --width 800 --height 560 --socket pixelui-kwin \
    --inputmethod "$work/fcitx-wrapper" --no-lockscreen --no-global-shortcuts --no-kactivities >"$logs/kwin.log" 2>&1 &
kwin=$!
wait_for [ -S "$XDG_RUNTIME_DIR/pixelui-kwin" ]
outer=$(timeout 12s xdotool search --sync --onlyvisible --pid "$kwin")
outer=${outer%%$'\n'*}
xdotool windowactivate --sync "$outer"
WAYLAND_DISPLAY=pixelui-kwin WAYLAND_DEBUG=client env -u DISPLAY "$binary" >"$logs/app.stdout" 2>"$logs/app.trace" &
wait_for grep -q 'wl_keyboard.*enter(' "$logs/app.trace"
xdotool key Tab
wait_for grep -Fq 'set_surrounding_text("前|한자|後", 14, 14)' "$logs/app.trace"
xdotool key --delay 180 End Left Left
wait_for grep -Fq 'set_surrounding_text("前|한자|後", 10, 10)' "$logs/app.trace"
wait_for grep -Fq 'surrounding_text("前|한자|後", 10, 10)' "$logs/fcitx.trace"
fcitx5-remote -o
fcitx5-remote -s hangul
[[ $(fcitx5-remote -n) == hangul ]]
xdotool key --delay 220 F9 1
wait_for grep -Eq 'zwp_input_method_context_v1[@#][0-9]+\.delete_surrounding_text\(-6, 6\)' "$logs/fcitx.trace"
wait_for grep -Fq 'delete_surrounding_text(6, 0)' "$logs/app.trace"
wait_for grep -Fq 'commit_string("漢字")' "$logs/app.trace"
wait_for grep -Fxq 'committed NodeId(2) "前|漢字|後"' "$logs/app.trace"
xdotool key ctrl+z
wait_for grep -Fxq 'committed NodeId(2) "前|한자|後"' "$logs/app.trace"
grep '^committed ' "$logs/app.trace" > "$logs/edits.txt"
diff -u - "$logs/edits.txt" <<'EOF'
committed NodeId(2) "前|漢字|後"
committed NodeId(2) "前|한자|後"
EOF
printf 'KWin nested: exact Hanja replacement and one undo\n'
