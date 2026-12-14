#!/usr/bin/env bash
# Build a separate, unpublished consumer; never change pixelui's locked graph.
set -euo pipefail
here=$(cd -- "$(dirname -- "$0")" && pwd)
repo=$(cd -- "$here/../.." && pwd)
if [[ $(uname -s) != Darwin || $# -lt 1 || $# -gt 2 ]]; then
    printf 'usage on macOS: %s OUTPUT_DIR [LOCAL_WINIT_0_30_13_SOURCE]\n' "$0" >&2
    exit 2
fi
mkdir -p "$1"
out=$(cd -- "$1" && pwd)
stage=$(mktemp -d "$out/winit-text-client.XXXXXXXX")
mkdir -p "$stage/src" "$stage/.cargo"
cp -- "$here/Cargo.toml.in" "$stage/Cargo.toml"
cp -- "$here/main.rs" "$stage/src/main.rs"
cp -- "$repo/rust-toolchain.toml" "$stage/"
cp -- "$repo/.cargo/config.toml" "$stage/.cargo/"
if [[ $# == 2 ]]; then
    python3 - "$stage/Cargo.toml" "$2" <<'PY'
import json
import sys
import tomllib
from pathlib import Path

manifest, source = map(Path, sys.argv[1:])
source = source.resolve(strict=True)
with (source / "Cargo.toml").open("rb") as reader:
    package = tomllib.load(reader)["package"]
if (package["name"], package["version"]) != ("winit", "0.30.13"):
    raise SystemExit("expected a local copy of pinned winit 0.30.13")
with manifest.open("a") as writer:
    writer.write(f"\n[patch.crates-io]\nwinit = {{ path = {json.dumps(str(source), ensure_ascii=False)} }}\n")
PY
fi
cd "$stage"
export CARGO_TARGET_DIR="$stage/build"
cargo generate-lockfile --offline
cargo build --locked --offline
python3 - "$CARGO_TARGET_DIR/debug/pixelui-winit-ime-bridge" <<'PY'
import subprocess
import sys
subprocess.run([sys.argv[1]], check=True, timeout=20)
PY
printf 'Fixture build and lockfile: %s\n' "$stage"
