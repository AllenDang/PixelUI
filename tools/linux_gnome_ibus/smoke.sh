#!/usr/bin/env bash
# Run only in the disposable test container; do not pass through a host display.
set -euo pipefail
[[ -f /.dockerenv && -n ${DBUS_SESSION_BUS_ADDRESS:-} ]]
mode=$1
[[ $mode == x11 || $mode == wayland ]]
variant=${4:-libpinyin}
engine=$variant
layout=us
mozc_layout=default
if [[ $variant == mozc-jis ]]; then
    engine=mozc-jp
    layout=jp
    mozc_layout=jp
fi
if [[ $variant == gtk-hangul ]]; then engine=hangul; fi
[[ $engine == libpinyin || $engine == mozc-jp || ( $mode == wayland && $engine == hangul ) ]]
mutter_libdir=${MUTTER_PROBE_LIBDIR:-}
if [[ -n $mutter_libdir ]]; then
    [[ $mode == wayland && $variant == hangul ]]
    [[ $(dpkg-query -W -f '${Version}' libmutter-10-0) == 42.9-0ubuntu9 ]]
    mutter_libdir=$(realpath "$mutter_libdir")
    [[ -f "$mutter_libdir/libmutter-10.so.0" ]]
fi
binary=$(realpath "$2")
mkdir "$3"
logs=$(realpath "$3")
work=$(mktemp -d)
export HOME="$work/home" XDG_RUNTIME_DIR="$work/run"
unset XDG_CONFIG_HOME XDG_CACHE_HOME XDG_DATA_HOME IBUS_USE_PORTAL IBUS_ADDRESS WAYLAND_SOCKET
export DISPLAY=:91 XDG_SESSION_TYPE="$mode" XDG_CURRENT_DESKTOP=GNOME DESKTOP_SESSION=gnome
export LC_ALL=C.UTF-8 LANG=C.UTF-8 XMODIFIERS=@im=ibus LIBGL_ALWAYS_SOFTWARE=1
mkdir -m 700 "$HOME" "$XDG_RUNTIME_DIR"
if [[ $engine == mozc-jp ]]; then
    mkdir -p "$HOME/.config/mozc"
    cat >"$HOME/.config/mozc/ibus_config.textproto" <<EOF
engines {
  name: "mozc-jp"
  longname: "Mozc"
  layout: "$mozc_layout"
  layout_variant: ""
  layout_option: ""
  rank: 80
}
EOF
    if [[ $variant == mozc-jp ]]; then
        printf 'active_on_launch: True\n' >>"$HOME/.config/mozc/ibus_config.textproto"
    fi
fi
if [[ $(id -u) == 0 ]]; then
    install -d -m 1777 /tmp/.X11-unix
    install -d /run/dbus
    # Run without a real logind session in this disposable container.
    rmdir /run/systemd/seats 2>/dev/null || true
else
    [[ -S /run/dbus/system_bus_socket && -w /tmp/.X11-unix ]]
fi
cleanup() {
    for child in $(jobs -p); do kill "$child" 2>/dev/null || true; done
    wait || true
    rm -rf "$work"
}
trap cleanup EXIT

wait_for() {
    for ((n=0; n<150; n++)); do
        "$@" && return 0
        sleep .1
    done
    printf 'Timed out: %s\n' "$*" >&2
    return 1
}

Xvfb "$DISPLAY" -screen 0 1440x1000x24 -nolisten tcp >"$logs/xvfb.log" 2>&1 &
if [[ ! -S /run/dbus/system_bus_socket ]]; then
    dbus-daemon --system --nofork --nopidfile >"$logs/system-dbus.log" 2>&1 &
fi
wait_for [ -S /run/dbus/system_bus_socket ]
wait_for xdpyinfo >/dev/null 2>&1
if [[ $variant == mozc-jis ]]; then setxkbmap -layout jp; fi
export WAYLAND_DISPLAY=pixelui-gnome
dbus-update-activation-environment DISPLAY WAYLAND_DISPLAY XDG_RUNTIME_DIR XMODIFIERS HOME
gsettings set org.gnome.desktop.input-sources sources "[('ibus', '$engine'), ('xkb', '$layout')]"
if [[ $engine == hangul ]]; then
    gsettings set org.freedesktop.ibus.engine.hangul initial-input-mode hangul
    gsettings set org.freedesktop.ibus.engine.hangul disable-latin-mode true
    export G_DBUS_DEBUG=message
fi
{
    getconf GNU_LIBC_VERSION
    uname -m
    dpkg-query -W -f '${Package} ${Version}\n' gnome-shell ibus ibus-libpinyin 'libmutter-[0-9]*' xvfb
    if [[ $engine == hangul ]]; then dpkg-query -W ibus-hangul libhangul1; fi
    if [[ $engine == mozc-jp ]]; then dpkg-query -W ibus-mozc mozc-server; fi
    sha256sum "$binary"
} >"$logs/environment.txt"

if [[ $mode == wayland ]]; then
    openbox >"$logs/host-wm.log" 2>&1 &
    shell=(gnome-shell)
    if [[ -n $mutter_libdir ]]; then shell=(env "LD_LIBRARY_PATH=$mutter_libdir" gnome-shell); fi
    "${shell[@]}" --wayland --nested --no-x11 --wayland-display "$WAYLAND_DISPLAY" >"$logs/gnome-shell.log" 2>&1 &
    unset G_DBUS_DEBUG
    wm=$!
    wait_for [ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]
    window=$(timeout 12s xdotool search --sync --onlyvisible --pid "$wm")
    window=${window%%$'\n'*}
    xdotool windowactivate --sync "$window"
    wait_for grep -q 'GNOME Shell started' "$logs/gnome-shell.log"
    if [[ -n $mutter_libdir ]]; then
        grep -F -- "$mutter_libdir/libmutter-10.so.0" "/proc/$wm/maps" >"$logs/mutter-mapped.txt"
        sha256sum "$mutter_libdir/libmutter-10.so.0" >>"$logs/environment.txt"
    fi
    xdotool key Escape
    sleep .4
    env -u DISPLAY WAYLAND_DEBUG=1 "$binary" >"$logs/app.stdout" 2>"$logs/app.trace" &
    wait_for grep -q 'xdg_surface.*ack_configure' "$logs/app.trace"
else
    unset WAYLAND_DISPLAY
    gnome-shell --x11 --replace >"$logs/gnome-shell.log" 2>&1 &
    xim_available() { xprop -root XIM_SERVERS | grep -q '@server=ibus'; }
    wait_for xim_available
    xprop -root XIM_SERVERS >"$logs/xim.txt"
    "$binary" >"$logs/app.stdout" 2>"$logs/app.trace" &
    app=$!
    window=$(timeout 12s xdotool search --sync --onlyvisible --pid "$app" --name 'PixelUI IME boundary')
    window=${window%%$'\n'*}
fi

address_file() {
    [[ -d "$HOME/.config/ibus/bus" ]] && [[ -n $(find "$HOME/.config/ibus/bus" -maxdepth 1 -type f -print -quit) ]]
}
wait_for address_file
bus_file=$(find "$HOME/.config/ibus/bus" -maxdepth 1 -type f -print -quit)
IBUS_ADDRESS=$(grep '^IBUS_ADDRESS=' "$bus_file")
export IBUS_ADDRESS=${IBUS_ADDRESS#IBUS_ADDRESS=}
[[ $IBUS_ADDRESS == unix:* ]]
enable_engine() {
    gdbus call --address "$IBUS_ADDRESS" --dest org.freedesktop.IBus --object-path /org/freedesktop/IBus \
        --method org.freedesktop.IBus.SetGlobalEngine "$engine" >/dev/null
    [[ $(ibus engine) == "$engine" ]]
}
if [[ $mode == x11 ]]; then enable_engine; fi

sleep 2
xdotool key Escape
sleep 1
xdotool windowactivate --sync "$window"
if [[ $mode == wayland ]] && ! grep -q 'wl_keyboard.*enter(' "$logs/app.trace"; then
    xdotool getwindowgeometry --shell "$window" > "$logs/host-window.txt"
    width=$(awk -F= '$1 == "WIDTH" { print $2 }' "$logs/host-window.txt")
    height=$(awk -F= '$1 == "HEIGHT" { print $2 }' "$logs/host-window.txt")
    xdotool mousemove --window "$window" "$((width / 2))" "$((height / 2))" click 1
    wait_for grep -q 'wl_keyboard.*enter(' "$logs/app.trace"
fi
if [[ $variant != gtk-hangul ]]; then xdotool key --delay 180 Tab; fi
if [[ $mode == wayland && $variant != gtk-hangul ]]; then
    sleep .3
    if ! grep -q 'zwp_text_input_v3.*enable(' "$logs/app.trace"; then
        xdotool key --delay 180 Tab
    fi
fi
sleep .4
if [[ $variant == gtk-hangul ]]; then
    enable_engine
    xdotool key Right
    wait_for grep -q '^GTK caret 5$' "$logs/app.stdout"
    xdotool key Left
    wait_for grep -q "'前|한자|後'.*uint32 4, uint32 4" "$logs/app.stdout"
    xdotool key --delay 350 F9 1
    wait_for grep -q '^GTK committed "前|漢字|後"$' "$logs/app.stdout"
    printf 'GTK direct IBus control: exact conversion with character offsets\n'
    exit 0
fi
if [[ $engine == hangul ]]; then
    enable_engine
    xdotool key --delay 160 End Left Left
    wait_for grep -q 'set_surrounding_text("前|한자|後", 10, 10)' "$logs/app.trace"
    xdotool key --delay 350 F9 1
    wait_for grep -q 'zwp_text_input_v3.*delete_surrounding_text(6, 0)' "$logs/app.trace"
    wait_for grep -q 'zwp_text_input_v3.*commit_string("漢字")' "$logs/app.trace"
    wait_for grep -q '^committed NodeId(2) "前|漢字|後"$' "$logs/app.trace"
    xdotool key ctrl+z
    wait_for grep -q '^committed NodeId(2) "前|한자|後"$' "$logs/app.trace"
    grep '^committed ' "$logs/app.trace" >"$logs/edits.txt"
    diff -u - "$logs/edits.txt" <<'EOF'
committed NodeId(2) "前|漢字|後"
committed NodeId(2) "前|한자|後"
EOF
    printf 'Shipped IBus Hangul: exact replacement and one undo\n'
    exit 0
fi
if [[ $engine == mozc-jp ]]; then
    enable_engine
    if [[ $variant == mozc-jis ]]; then
        xdotool key Zenkaku_Hankaku
        sleep .4
    fi
    xdotool key --delay 150 n i h o n space
    if [[ $mode == wayland ]]; then
        wait_for grep -q 'preedit_string("日本"' "$logs/app.trace"
    fi
    ! grep -q '^committed ' "$logs/app.trace"
    xdotool key Return
    wait_for grep -Fxq 'committed NodeId(2) "日本"' "$logs/app.trace"
    xdotool key ctrl+z
    wait_for grep -Fxq 'committed NodeId(2) ""' "$logs/app.trace"
    xdotool key --delay 150 n i Escape
    xdotool key --delay 150 Tab k a Return
    wait_for grep -Fxq 'committed NodeId(3) "か"' "$logs/app.trace"
    xdotool key ctrl+z
    wait_for grep -Fxq 'committed NodeId(3) ""' "$logs/app.trace"
    grep '^committed ' "$logs/app.trace" >"$logs/edits.txt"
    diff -u - "$logs/edits.txt" <<'EOF'
committed NodeId(2) "日本"
committed NodeId(2) ""
committed NodeId(3) "か"
committed NodeId(3) ""
EOF
    printf 'GNOME %s IBus Mozc: exact Japanese commits and one undo per field\n' "$mode"
    exit 0
fi
xdotool key --delay 120 1 BackSpace
wait_for grep -q '^committed .* ""$' "$logs/app.trace"
if [[ $mode == wayland ]]; then enable_engine; fi
xdotool key --delay 120 n i h a o
sleep .5
if [[ $mode == wayland ]]; then
    wait_for grep -q 'preedit_string("你好"' "$logs/app.trace"
fi
test "$(grep -c '^committed ' "$logs/app.trace")" = 2
xdotool key space
wait_for grep -q '^committed .* "你好"$' "$logs/app.trace"
xdotool key ctrl+z
sleep .4
xdotool key --delay 120 n i Escape
sleep .4
test "$(grep -c '^committed ' "$logs/app.trace")" = 4
xdotool key --delay 180 Tab
sleep .45
xdotool key --delay 120 n i h a o space
sleep .65
xdotool key ctrl+z
sleep .45

grep '^committed ' "$logs/app.trace" >"$logs/edits.txt"
diff -u - "$logs/edits.txt" <<'EOF'
committed NodeId(2) "1"
committed NodeId(2) ""
committed NodeId(2) "你好"
committed NodeId(2) ""
committed NodeId(3) "你好"
committed NodeId(3) ""
EOF
if [[ $mode == wayland ]]; then
    grep 'zwp_text_input_v3.*\(commit_string\|preedit_string\|set_cursor_rectangle\|set_surrounding_text\)' \
        "$logs/app.trace" >"$logs/text-input.txt"
fi
printf 'GNOME %s IBus Pinyin: exact commit, cancellation, focus, and one undo per field\n' "$mode"
