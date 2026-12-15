#!/usr/bin/env bash
# Run in an isolated Linux session/container. Weston uses Xvfb only for its outer display;
# both pixelui and the independent GTK drag source use native Wayland with DISPLAY unset.
set -euo pipefail
app=${1:?usage: wayland_services_diagnostic.sh /path/to/desktop_services}
log=${2:-target/wayland-diagnostic}
mode=${3:-standalone}
[[ $mode == standalone || $mode == gallery ]] || { printf 'Expected standalone or gallery\n' >&2; exit 2; }
offer_kind=${4:-local}
[[ $offer_kind == local || $offer_kind == remote || $offer_kind == retired || $offer_kind == overlap ]] || {
    printf 'Expected local, remote, retired, or overlap drop\n' >&2; exit 2;
}
if [[ ($offer_kind == retired || $offer_kind == overlap) && ($mode != gallery || $EUID == 0) ]]; then
    printf 'Run the retired/overlap Gallery controls as a non-root user with Sway\n' >&2; exit 2
fi
mkdir -p "$log"
runtime=$(mktemp -d)
export XDG_RUNTIME_DIR="$runtime" DISPLAY=:92 WAYLAND_DISPLAY=pixelui-test
pids=()
cleanup() {
    if [[ -n ${drop_app:-} ]]; then kill -CONT "$drop_app" 2>/dev/null || true; fi
    for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null || true; done
    wait || true
    rm -rf "$runtime"
}
trap cleanup EXIT
Xvfb "$DISPLAY" -screen 0 900x650x24 -nolisten tcp > "$log/xvfb.log" 2>&1 &
pids+=("$!")
for _ in {1..40}; do [[ -S /tmp/.X11-unix/X92 ]] && break; sleep .1; done
start_weston() {
    weston --backend=x11-backend.so --use-pixman --socket="$WAYLAND_DISPLAY" "$@" > "$log/weston.log" 2>&1 &
    compositor=$!
    pids+=("$compositor")
    for _ in {1..40}; do [[ -S $XDG_RUNTIME_DIR/$WAYLAND_DISPLAY ]] && break; sleep .1; done
}
open_gallery_services() {
    [[ $mode == gallery ]] || return 0
    xdotool key --delay 45 Tab Tab Tab Tab Tab Tab Tab Tab Tab Tab Tab Tab Return
    sleep .5
}
start_weston --shell=kiosk-shell.so --width=760 --height=450
win=$(awk '/x11 output/ { print $NF; exit }' "$log/weston.log")
xdotool windowfocus --sync "$win"
env -u DISPLAY WAYLAND_DEBUG=1 "$app" > "$log/clipboard.log" 2>&1 &
clipboard_app=$!
pids+=("$clipboard_app")
sleep 1
open_gallery_services
xdotool key --delay 60 Tab Tab Tab Return
sleep .4
xdotool key --delay 60 Tab Return
sleep .4
grep -q 'wl_data_device@.*\.set_selection(' "$log/clipboard.log"
grep -q 'copy: Ok(true)' "$log/clipboard.log"
grep -q 'paste: Ok(true)' "$log/clipboard.log"
test "$(env -u DISPLAY timeout 5s wl-paste -n)" = '前橋後'
printf 'Native Wayland clipboard: own paste succeeded; external wl-paste matched the CJK fixture.\n'
env -u DISPLAY wl-copy --foreground '東京😀' > "$log/clipboard-source.log" 2>&1 &
clipboard_source=$!
pids+=("$clipboard_source")
sleep .35
xdotool key Return
sleep .35
test "$(grep -c 'paste: Ok(true)' "$log/clipboard.log")" -eq 2
grep -q 'wl_data_offer@.*\.receive("text/plain' "$log/clipboard.log"
printf 'Native Wayland clipboard: app also received external text through the seat offer.\n'
kill "$clipboard_app" "$clipboard_source" "$compositor"
wait "$clipboard_app" "$clipboard_source" "$compositor" 2>/dev/null || true

export WAYLAND_DISPLAY=pixelui-dnd
if [[ $offer_kind == retired || $offer_kind == overlap ]]; then
    # The real compositor can send xdg_toplevel.close while the same app's
    # data-device queue has a drop waiting. Native Wayland, not XWayland.
    printf '%s\n' 'xwayland disable' 'output * resolution 900x650' \
        'focus_follows_mouse no' 'for_window [title=".*"] floating enable' > "$runtime/sway.cfg"
    env WLR_BACKENDS=x11 WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
        sway --unsupported-gpu --config "$runtime/sway.cfg" > "$log/sway.log" 2>&1 &
    pids+=("$!")
    shopt -s nullglob
    for _ in {1..60}; do
        sockets=("$runtime"/sway-ipc.*.sock)
        displays=("$runtime"/wayland-[0-9]*)
        win=$(xwininfo -root -children | awk '/900x650\+/ && $1 ~ /^0x/ {print $1; exit}')
        if (( ${#sockets[@]} && ${#displays[@]} )) && [[ -S ${displays[0]} && -n $win ]]; then break; fi
        sleep .1
    done
    shopt -u nullglob
    export SWAYSOCK=${sockets[0]} WAYLAND_DISPLAY=${displays[0]##*/}
    [[ -n $win ]] || { printf 'Could not find nested Sway X11 output\n' >&2; exit 1; }
else
    start_weston --width=900 --height=650
    win=$(awk '/x11 output/ { print $NF; exit }' "$log/weston.log")
fi
xdotool windowfocus --sync "$win"
env -u DISPLAY WAYLAND_DEBUG=1 "$app" > "$log/drop.log" 2>&1 &
drop_app=$!
pids+=("$drop_app")
sleep .6
import -window root -depth 8 "rgb:$log/before-panel.rgb"
open_gallery_services
import -window root -depth 8 "rgb:$log/with-panel.rgb"
start_drag_source() {
    env -u DISPLAY GDK_BACKEND=wayland NO_AT_BRIDGE=1 WAYLAND_DEBUG=1 PIXELUI_DROP_KIND="$offer_kind" \
        DROP_TITLE="$1" DROP_FILE="$2" DROP_RGB="$3" python3 - > "$log/$4.log" 2>&1 <<'PY' &
import gi
import os
from pathlib import Path

gi.require_version('Gtk', '3.0')
from gi.repository import Gtk, Gdk

file = Path(os.environ['XDG_RUNTIME_DIR'], os.environ['DROP_FILE'])
file.write_text('fixture', encoding='utf-8')
uri = file.as_uri()
if os.environ['PIXELUI_DROP_KIND'] == 'remote':
    uri = uri.replace('file://', 'file://remote.invalid', 1)
window = Gtk.Window(title=os.environ['DROP_TITLE'])
window.set_default_size(116, 92)
source = Gtk.Button(label='Drag file')
source.set_name('pixelui-drag-source')
style = Gtk.CssProvider()
style.load_from_data(('#pixelui-drag-source { background-image: none; background-color: #%s; }' % os.environ['DROP_RGB']).encode())
source.get_style_context().add_provider(style, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)
source.drag_source_set(Gdk.ModifierType.BUTTON1_MASK, [Gtk.TargetEntry.new('text/uri-list', 0, 1)], Gdk.DragAction.COPY)
source.connect('drag-data-get', lambda _widget, _context, selection, _info, _when: selection.set_uris([uri]))
window.add(source)
window.show_all()
Gtk.main()
PY
    pids+=("$!")
}
start_drag_source 'Local Wayland drop source' '前橋後.txt' e70cff drop-source
if [[ $offer_kind == overlap ]]; then
    start_drag_source 'Second Wayland drop source' '東京😀.txt' 02dbea drop-source-second
fi
sleep 1
if [[ $offer_kind == retired || $offer_kind == overlap ]]; then
    swaymsg '[title="^Local Wayland drop source$"] move position 708 30' > /dev/null
    if [[ $offer_kind == overlap ]]; then
        swaymsg '[title="^Second Wayland drop source$"] move position 708 265' > /dev/null
    fi
    sleep .2
fi
import -window root -depth 8 "rgb:$log/root.rgb"
read -r sx sy dx dy sx2 sy2 < <(python3 - "$log" "$mode" "$offer_kind" <<'PY'
import sys
from pathlib import Path
log = Path(sys.argv[1])
rgb = (log / 'root.rgb').read_bytes()
before = (log / 'before-panel.rgb').read_bytes()
panel = (log / 'with-panel.rgb').read_bytes()
colors = (b'\xe7\x0c\xff', bytes((103, 86, 104)))  # GTK source and Theme::default().surface
if sys.argv[3] == 'overlap':
    colors += (b'\x02\xdb\xea',)
coordinates = []
for is_target, color in enumerate(colors):
    pixels = [
        (i % 900, i // 900)
        for i in range(len(rgb)//3)
        if rgb[i*3:i*3+3] == color
        and (is_target != 1 or sys.argv[2] == 'standalone'
            or (panel[i*3:i*3+3] == color and before[i*3:i*3+3] != color))
    ]
    if not pixels:
        raise SystemExit(f'Fixture color missing on the expected surface: {color.hex()}')
    coordinates += pixels[len(pixels)//2]
print(*coordinates)
PY
)
drag_to_target() {
    local x=$1 y=$2
    xdotool mousemove "$x" "$y" mousedown 1
    sleep .15
    for step in {1..5}; do
        xdotool mousemove "$((x + (dx-x)*step/5))" "$((y + (dy-y)*step/5))"
        sleep .16
    done
    xdotool mousemove "$((dx+2))" "$dy"
    sleep .35
}
drag_to_target "$sx" "$sy"
if [[ $offer_kind == retired || $offer_kind == overlap ]]; then
    kill -STOP "$drop_app"
    xdotool mouseup 1
    for _ in {1..40}; do
        grep -q 'wl_data_source@.*\.dnd_drop_performed(' "$log/drop-source.log" && break
        sleep .05
    done
    grep -q 'wl_data_source@.*\.dnd_drop_performed(' "$log/drop-source.log"
    if [[ $offer_kind == retired ]]; then
        swaymsg '[title="^pixelui — Desktop services$"] kill' > "$log/close.json"
    else
        # Enter for the second independent source before the target can drain
        # the first Drop. Keep the second drag alive until it negotiates copy.
        drag_to_target "$sx2" "$sy2"
        grep -q 'wl_data_device@.*\.start_drag(' "$log/drop-source-second.log"
    fi
    kill -CONT "$drop_app"
    if [[ $offer_kind == overlap ]]; then
        for _ in {1..40}; do
            grep -q 'wl_data_offer@.*\.finish(' "$log/drop.log" && break
            sleep .05
        done
        xdotool mouseup 1
    fi
else
    xdotool mouseup 1
fi
sleep .5
grep -q 'wl_data_offer@.*\.receive("text/uri-list"' "$log/drop.log"
if [[ $offer_kind == remote || $offer_kind == retired ]]; then
    python3 "$(dirname "$0")/check_linux_gallery_transfer_trace.py" "$log" --expect-rejected-drop
    if grep -q 'drop:' "$log/drop.log"; then
        printf 'Rejected drop unexpectedly reached the model\n' >&2
        exit 1
    fi
    if [[ $offer_kind == retired ]]; then
        grep -q 'xdg_toplevel@.*\.close(' "$log/drop.log"
        kill -0 "$drop_app"  # closing the recipient did not close the hub
        printf 'Native Wayland drop: a queued local offer was destroyed without finish after recipient close.\n'
    fi
else
    args=()
    if [[ $offer_kind == overlap ]]; then
        # Sway 1.7 cancels the first GTK source when the second drag starts.
        # Reject its empty pipe; the unrelated second offer must still succeed.
        grep -q 'wl_data_source@.*\.cancelled(' "$log/drop-source.log"
        args=(--expected-drops 2 --cancelled-first)
    fi
    python3 "$(dirname "$0")/check_linux_gallery_transfer_trace.py" "$log" "${args[@]}"
    python3 - "$log/drop.log" "$offer_kind" <<'PY'
import re
import sys
from pathlib import Path

trace = Path(sys.argv[1]).read_text(encoding='utf-8', errors='replace')
names = ['前橋後.txt']
if sys.argv[2] == 'overlap':
    names = ['東京😀.txt']
finishes = list(re.finditer(r'-> (wl_data_offer@\d+)\.finish\(', trace))
delivered = [line for line in trace.splitlines() if line.startswith('drop: ')]
if delivered != [f'drop: Some("{name}")' for name in names] or len(finishes) != len(names):
    raise SystemExit('expected one ordered delivery and finish per local source')
for name, finish in zip(names, finishes, strict=True):
    if not 0 <= trace.find(f'drop: Some("{name}")') < finish.start():
        raise SystemExit('file callback did not precede its finish')
if sys.argv[2] == 'overlap':
    second_enter = re.search(r'wl_data_device@\d+\.enter\([^\n]*' + finishes[0][1] + r'\)', trace)
    first_receive = re.search(r'-> wl_data_offer@\d+\.receive\("text/uri-list"', trace)
    if second_enter is None or first_receive is None or second_enter.start() >= first_receive.start():
        raise SystemExit('second drag did not overlap the first pending receive')
    print('The second drag entered before the first receive; cancelled source was rejected, second source delivered.')
PY
    printf 'Native Wayland drop: GTK offered text/uri-list; the same filename reached pixelui as a PathBuf.\n'
fi
