#!/bin/sh
# Builds the shipped extensions into storage/extensions/<id>/server.wasm.
# Needs a Rust toolchain with the wasm32-wasip2 target (rustup target add wasm32-wasip2); CARGO picks its cargo.
set -eu
cd "$(dirname "$0")"

"${CARGO:-cargo}" build --release --target wasm32-wasip2 -j "${JOBS:-4}" "$@"
OUT="${CARGO_TARGET_DIR:-target}/wasm32-wasip2/release"
for dir in */; do
    id="${dir%/}"
    [ -f "$dir/extension.json" ] || continue
    dest="../storage/extensions/$id"
    mkdir -p "$dest"
    cp "$dir/extension.json" "$dest/"
    for file in "$dir"client.js "$dir"style.css "$dir"lang.*.yml; do
        if [ -f "$file" ]; then cp "$file" "$dest/"; fi
    done
    crate=$(echo "$id" | tr - _)
    if [ -f "$OUT/$crate.wasm" ]; then cp "$OUT/$crate.wasm" "$dest/server.wasm"; fi
done
