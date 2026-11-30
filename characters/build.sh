#!/bin/bash
# Builds each standalone character of characters/ (characters/<name>/character.rs) to WebAssembly
# using the exact same pinned toolchain, SDK rlib, fixed flags, and path remapping as elements/build.sh.
# Outputs into characters/modules/<name>.wasm (or the folder given).
set -euo pipefail
cd "$(dirname "$0")/.."
into=$(realpath "${1:-characters/modules}")
mkdir -p "$into"
out=$(mktemp -d "${TMPDIR:-/tmp}/characters.XXXXXX")
trap 'rm -rf "$out"' EXIT
fixed=(--edition 2024 --target wasm32-unknown-unknown -O -C codegen-units=1 -C panic=abort -C strip=debuginfo)
rustc "${fixed[@]}" --crate-type rlib --crate-name plateau_sdk --remap-path-prefix "$PWD/sdk=/sdk" \
    "$PWD/sdk/src/lib.rs" -o "$out/libplateau_sdk.rlib"
for dir in characters/*/; do
    [ -f "$dir/character.rs" ] || continue
    name=$(basename "$dir")
    mkdir -p "$out/$name"
    rustc --crate-name character "${fixed[@]}" --crate-type cdylib -C link-arg=--max-memory=67108864 \
        --remap-path-prefix "$PWD/characters/$name=/character" --extern plateau_sdk="$out/libplateau_sdk.rlib" \
        "$PWD/characters/$name/character.rs" -o "$out/$name/character.wasm"
    cp "$out/$name/character.wasm" "$into/$name.wasm"
    echo "$into/$name.wasm: $(wc -c < "$into/$name.wasm") bytes"
done
