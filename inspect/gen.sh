#!/usr/bin/env bash
# inspect/gen.sh (WORLD_PLAN.md, phase K): the code map, made from the code, never written by hand,
# into target/inspect/codemap.json, for `plateau-inspect load --code`:
#
# - the workspace's crates and which uses which: `cargo metadata`;
# - each crate's modules, what each says it is, and its types and functions with where they are:
#   rustdoc's JSON (made with private items, in a target folder of its own so the usual build is
#   left alone; JSON output is unstable in rustdoc, so it is asked with RUSTC_BOOTSTRAP=1 of the
#   pinned toolchain rather than of a nightly one);
# - which module uses which, the spans the traces are made of and where each is opened: the sources;
# - each concept of ARCHITECTURE.md's glossary placed on its module, and the two layers.
#
# `PLATEAU_INSPECT_SKIP="plateau-play"` leaves a crate's rustdoc out (its modules are still read
# from its sources). Then, for the showcase:
#   cargo run -p plateau-inspect -- load --code target/inspect/codemap.json --dir inspect/showcase
#   cargo run -p plateau-inspect -- serve
set -euo pipefail
cd "$(dirname "$0")/.."
out=target/inspect
mkdir -p "$out"
cargo metadata --no-deps --format-version 1 > "$out/metadata.json"

docs=()
for spec in "plateau-sdk --lib" "plateau-engine --lib" "plateau-make --lib" "plateau-play --bin plateau-play" "plateau-inspect --bin plateau-inspect"; do
  read -r package target name <<< "$spec"
  if [[ " ${PLATEAU_INSPECT_SKIP:-} " == *" $package "* ]]; then
    echo "gen.sh: $package's rustdoc left out" >&2
    continue
  fi
  echo "gen.sh: rustdoc of $package" >&2
  if RUSTC_BOOTSTRAP=1 cargo rustdoc -q -p "$package" "$target" ${name:+"$name"} --target-dir "$out/cargo" -- \
      -Z unstable-options --output-format json --document-private-items; then
    ident=$(echo "${name:-$package}" | tr - _)
    docs+=(--rustdoc "$out/cargo/doc/$ident.json")
  else
    echo "gen.sh: no rustdoc of $package; its modules are read from its sources" >&2
  fi
done

cargo run -q -p plateau-inspect -- codemap --metadata "$out/metadata.json" --architecture ARCHITECTURE.md \
  --root . "${docs[@]}" --out "$out/codemap.json"
