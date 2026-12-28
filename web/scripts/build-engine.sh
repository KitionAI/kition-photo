#!/bin/sh
# Builds the Photo engine (bindings/wasm) to WebAssembly into public/engine, where the
# editor loads it from its own package. Needs wasm-pack.
set -eu
web="$(cd "$(dirname "$0")/.." && pwd)"
repo="$(cd "$web/.." && pwd)"
if toolchain="$(rustc --print sysroot 2>/dev/null)" && [ -d "$toolchain/lib" ]; then
  export DYLD_FALLBACK_LIBRARY_PATH="$toolchain/lib${DYLD_FALLBACK_LIBRARY_PATH:+:$DYLD_FALLBACK_LIBRARY_PATH}"
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$repo/target}"
cd "$repo"
# 128-bit SIMD (every browser Kition supports runs it: Chromium 91+, Safari 16.4+, Firefox 89+): the
# compositor's and the filters' loops work on four values at a time. IEEE float lanes give the same
# results as the scalar code. Added here because RUSTFLAGS, which a package build sets, take the
# place of any a Cargo config names.
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-C target-feature=+simd128"
wasm-pack build bindings/wasm --target web --release --no-typescript --out-dir "$web/public/engine"
rm -f "$web/public/engine/.gitignore" "$web/public/engine/package.json"
# The files the kit brings that are not in the engine (kit.json `resources`), and their lock, where a
# page reads them that no host keeps them for: the fonts type is drawn with, each once an image needs
# it (crates/support/text/src/package.rs), and the Type tool's other families (web/src/fonts/).
node "${KITION_BASE_DIR:-$repo/../kition-base}/tools/resources.mjs" folder --kit "$repo" --out "$web/public"
