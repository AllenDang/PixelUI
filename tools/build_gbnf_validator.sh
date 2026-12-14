#!/usr/bin/env bash
set -euo pipefail

# External build-only tooling; never linked or staged with pixelui.
revision=0a78c1a33c0ad28446f8ae33df7dde43aa2d6901
work=${1:-target/gbnf-tools}
source_dir="$work/llama.cpp-$revision"
mkdir -p "$work"
if [[ ! -f "$source_dir/CMakeLists.txt" ]]; then
    archive=$(mktemp)
    trap 'rm -f "$archive"' EXIT
    curl -fsSL --retry 2 "https://codeload.github.com/ggml-org/llama.cpp/tar.gz/$revision" -o "$archive"
    tar -xzf "$archive" -C "$work"
fi
cmake -S "$source_dir" -B "$work/build" \
    -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
    -DLLAMA_BUILD_TESTS=ON -DLLAMA_BUILD_EXAMPLES=OFF -DLLAMA_BUILD_TOOLS=OFF \
    -DLLAMA_BUILD_SERVER=OFF -DLLAMA_CURL=OFF \
    -DGGML_METAL=OFF -DGGML_ACCELERATE=OFF -DGGML_OPENMP=OFF -DGGML_NATIVE=OFF
cmake --build "$work/build" --target test-gbnf-validator --parallel 4
