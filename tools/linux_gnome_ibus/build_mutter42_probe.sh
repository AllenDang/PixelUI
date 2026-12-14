#!/usr/bin/env bash
# Build stock and experimental shared libraries from the same Jammy source.
# Run inside a disposable container. This does not install either library.
set -euo pipefail
[[ -f /.dockerenv ]]
tools=$(cd -- "$(dirname -- "$0")" && pwd)
mkdir "$2"
output=$(realpath "$2")
cd -- "$1"
[[ $(dpkg-parsechangelog -S Version) == 42.9-0ubuntu9 ]]
touch ../.pixelui-mutter42-experiment
sha256sum src/wayland/meta-wayland-text-input.c >"$output/stock-source.txt"
cc -std=c11 -Wall -Wextra -Werror $(pkg-config --cflags glib-2.0) \
    "$tools/test_mutter42_offsets.c" -o "$output/offset-test" $(pkg-config --libs glib-2.0)
"$output/offset-test"
debian/rules override_dh_auto_configure
build=obj-x86_64-linux-gnu
lib=src/libmutter-10.so.0.0.0
ninja -C "$build" -j "${JOBS:-6}" "$lib"
install -D -m 755 "$build/$lib" "$output/stock/libmutter-10.so.0"
python3 "$tools/patch_mutter42.py" "$PWD"
sha256sum src/wayland/meta-wayland-text-input.c >"$output/patched-source.txt"
ninja -C "$build" -j "${JOBS:-6}" "$lib"
install -D -m 755 "$build/$lib" "$output/patched/libmutter-10.so.0"
sha256sum "$output"/{stock,patched}/libmutter-10.so.0
