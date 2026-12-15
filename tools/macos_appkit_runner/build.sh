#!/usr/bin/env bash
# Compare exactly the same consumer source, never change or qualify the real default.
set -euo pipefail
here=$(cd -- "$(dirname -- "$0")" && pwd)
repo=$(cd -- "$here/../.." && pwd)
[[ $(uname -s) == Darwin ]] || { echo 'The AppKit fixture builds on macOS' >&2; exit 2; }
mkdir -p "${1:?usage: build.sh OUTPUT_DIR [TARGET]}"
out=$(cd -- "$1" && pwd)
cd "$repo"
host=$(rustc -vV | awk '/^host:/ { print $2 }')
target=${2:-$host}
case "$target" in aarch64-apple-darwin|x86_64-apple-darwin) ;; *) exit 2 ;; esac
stage=$(mktemp -d "$out/stage.XXXXXXXX")
mkdir "$stage/core"
tar --exclude=target --exclude=.DS_Store -cf - Cargo.toml Cargo.lock rust-toolchain.toml .cargo src examples crates \
    tools/example-probes/apps/gallery_appkit \
    | tar -C "$stage/core" -xf -
python3 "$here/stage.py" stage "$stage/core" "$stage/consumer"
cd "$stage/consumer"
cp -R "$stage/core/.cargo" .
cp "$stage/core/rust-toolchain.toml" .
export CARGO_NET_OFFLINE=true
# Never reuse root or another staged source's Cargo fingerprints.
export CARGO_TARGET_DIR="$stage/build"
cargo metadata --offline --format-version 1 --filter-platform "$target" --features appkit > /dev/null
python3 "$here/stage.py" check "$stage/core" "$stage/consumer"
cp Cargo.lock "$out/consumer.lock"

for route in control appkit; do
    flags=(--no-default-features)
    deny=(--forbid cosmic_text --forbid swash --forbid harfrust)
    if [[ $route == appkit ]]; then
        flags+=(--features appkit)
        deny+=(--forbid winit --forbid softbuffer --forbid accesskit_winit --forbid arboard --forbid rfd)
    fi
    artifacts=$out/$route
    mkdir -p "$artifacts/windows"
    cargo rustc --locked --release --target "$target" "${flags[@]}" --example gallery \
        -- -C "link-arg=-Wl,-map,$artifacts/gallery.map"
    install -m755 "$CARGO_TARGET_DIR/$target/release/examples/gallery" "$artifacts/gallery"
    wc -c "$artifacts/gallery"
    shasum -a 256 "$artifacts/gallery"
    xcrun vtool -show-build "$artifacts/gallery"
    otool -L "$artifacts/gallery"
    python3 "$repo/tools/gallery_link_map.py" "${deny[@]}" "$artifacts/gallery.map" > "$artifacts/attribution.json"
    if [[ $target == "$host" ]]; then
        cargo test --locked --target "$target" "${flags[@]}" --all-targets
        cargo clippy --locked --target "$target" "${flags[@]}" --all-targets -- -D warnings
        cargo build --locked --release --target "$target" "${flags[@]}" --example window_set
        install -m755 "$CARGO_TARGET_DIR/$target/release/examples/window_set" "$artifacts/windows/window_set"
        PYTHONPATH="$repo/tools" python3 - "$artifacts" <<'PY'
import os
import sys
from pathlib import Path
from seed_window_probe import observe
out = Path(sys.argv[1])
print(observe(out / "gallery", os.environ.copy()), flush=True)
print(observe(out / "windows/window_set", os.environ.copy(), macos_windows=2), flush=True)
PY
    fi
    if [[ $route == appkit && $target == "$host" ]]; then
        cargo clippy --locked --target "$target" --features lifecycle --example window_lifecycle -- -D warnings
        cargo build --locked --release --target "$target" --features lifecycle --example window_lifecycle
        install -m755 "$CARGO_TARGET_DIR/$target/release/examples/window_lifecycle" "$artifacts/windows/window_lifecycle"
        python3 - "$artifacts/windows/window_lifecycle" <<'PY'
import subprocess
import sys
subprocess.run([sys.argv[1]], check=True, timeout=20)
PY
    fi
done
python3 "$here/stage.py" check "$stage/core" "$stage/consumer"
cmp "$stage/core/Cargo.lock" "$repo/Cargo.lock"
