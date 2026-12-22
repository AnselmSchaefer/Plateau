# Plateau

An open world building game where tiny people (1.7 cm), people (1.7 m), and giants (17 m) share one
world. Each area and standalone composable element is a Rust program Claude writes from words and
an optional sketch, compiled to a single WebAssembly module and run in a strict Wasmtime sandbox.
Players can sculpt landforms at any scale, place standalone `.wasm` elements, chop and carry
physical objects across scales, and walk seamlessly from one area to the next.

- `CONCEPT.md`: the idea, the engine and the programs, the laws, and what it does not solve.
- `POC_PLAN.md`: the proof of concept, Steps 0–10.
- [Island plan](ISLAND_PLAN.md) and [half-dug house trial](docs/ISLAND_HOUSE.md).
  Inspect a saved construction project and replay its remaining steps offline.
- `POC_FINDINGS.md`: Step 10 summary — answers to the two PoC questions, full numbers, and next-stage architecture.
- `AGENTS.md`: core architectural invariants (Hybrid Layer Ownership, strict WASM sandboxing, bit-exact determinism).
- `docs/architecture.html` / `docs/architecture.png`: system architecture overview.
- `sdk/`: what areas and elements are written against — WIT world `plateau:region`
  (`sdk/wit/region.wit`, one version: a module built for another is refused and built again from
  its source), pre-generated bindings, `params()` (what a
  placement is given to fit its site), deterministic SDF math/noise, `MeshBuilder` /
  `SceneBuilder`, `Area` / `Element` traits, and `area!` / `element!` macros.
- `engine/`: renderer-agnostic engine — Wasmtime loader & validator (`check`, `wasm`), multi-area
  `Atlas` & C¹ border stitching (`atlas`), Surface Nets chunks & view-directed LOD rings (`chunk`,
  `rings`), multi-scale physics (`body`), reachability (`reach`), CPU ray-marched pictures & reach
  maps (`picture`), sketch parser (`sketch`), laws including `borders_match` (`laws`), scale-stamped
  SDF edit overlay & `.plateau` saves (`edit`), composable `.wasm` elements & lazy `Scene → SDF`
  promotion (`compose`, `mesh_sdf`), and watertight cutting / object physics (`cut`, `scene`).
- `make/`: `plateau` CLI — asks Claude to write areas (`make`, `--sketch`, `--beside SIDE:AREA`),
  standalone elements (`make-element`) or characters (`make-character`), compiles,
  verifies all laws, renders pictures & seam views, and checks pairs (`check`, `check-pair`,
  `check-element`). For an element or a character it offers a matching Gallery entry first, then
  asks for a brief with tests for you to change and agree to, and has it written and mended until it
  keeps them. `plateau gallery` keeps what was made in the local Gallery (`catalog/<sha256>/`):
  import, publish, search, inspect, preview, configure, place, remix and revise entries by hash,
  review what a remix changes and run its tests, and upgrade one placed thing or a character to it.
- `play/`: Bevy desktop client — multi-area walking at three sizes (`1`/`2`/`3`, `Q`/`E`), live
  multi-scale SDF sculpting (`B`), element placement (`P`, `/` to search the Gallery), chopping (`K`), carrying & rotating
  (`G`, `H`, `R`/`T`, wheel), undo/redo (`Z`/`Y`), and save/reload (`Ctrl+S`/`Ctrl+L`).
  Aim at a living element and press `Shift+I` to read its form, when that form began, its age and its next wake, and the Gallery entry it is made of.
  Aim at a thing you made and press `L` to look at the versions made from it, one after another
  (`Shift+L`: from the character you are): what each changes, how its tests went and what came of it
  on a copy of the world. `Enter` makes it so, `Esc` leaves it, undo takes it back.
  `--trial made/elements/NAME` sets a thing just made out in a world of its own, dry, in a puddle and
  under a stone, with the clock to stop and hurry (`,` and `.`) and what becomes of each told as it happens.
  For elements watching water, it also shows the last reading and any pending check.
  The [water gauge](elements/water-gauge/element.rs) checks its marks once a second in simulation time.
  The [cotton wick](elements/wick/element.rs) reacts when its tip gets wet or dries.
  Leave it in water for one second to soak it through.
  If an element you own stops after two failed wakes, aim at it and press `0` to retry once.
- `net/`: playing together — `plateau-server` (one world for everyone who comes in), the window's side
  of it (`plateau-play --connect`), and `plateau-bot` (a player no one plays).
- `areas/`: carried hand-written areas (`areas/garden/area.rs`, built via `areas/build.sh`).
- `elements/`: carried standalone composable `.wasm` elements (`tree`, `bridge`, `lantern`, `hill`,
  `boat`, `pillar`, `sign`, and `hobbit-door`, which makes itself for any opening from its site's
  params), built via `elements/build.sh`.
- `characters/`: carried characters (`nimble-tiny`, `strong-person`, and `plain-person`, which moves
  exactly as a player without a character does and is there to begin a character from), built via
  `characters/build.sh`.
- `made/`: Claude-generated areas (`pond-sketched` and `forest-beside-pond`, which the engine tests
  walk), the element `oak-hollow-door`, and the last test-set run (`results.md`; `plateau test-set`
  makes the five again).
- `sketches/`: paint palette (`plateau.gpl`) and example sketches (`headland.png`, `pond.png`).
- `spike/`: Step 0 spike and benchmarks (`spike/RESULTS.md`).

```bash
./areas/build.sh && ./elements/build.sh                                    # rebuild carried areas & elements
cargo test --workspace --exclude plateau-play

# Walk a single area (or two stitched side by side!)
cargo run --release -p plateau-play -- made/pond-sketched/area.wasm
cargo run --release -p plateau-play -- made/pond-sketched/area.wasm --east made/forest-beside-pond/area.wasm

# The island (WORLD_PLAN.md, Z): made once from its seed, then walked from its middle
cargo run --release -p plateau-make --bin plateau -- landscape --seed 1 --reach 32 --shape island
cargo run --release -p plateau-play -- areas/modules/ground.wasm --landscape landscapes/island-seed-1-reach-32.landscape

# Generate or verify areas and standalone elements with Claude
cargo run --release -p plateau-make --bin plateau -- make "<words>" [--sketch sketches/pond.png] [--beside west:pond-sketched]
cargo run --release -p plateau-make --bin plateau -- check-pair pond-sketched east forest-beside-pond
# An element: its brief first (made/elements/NAME/brief.json and tests.json, yours to change), then the
# making of it, then a walk about it in a world of its own (`.` begins and hurries the clock)
cargo run --release -p plateau-make --bin plateau -- make-element "<words>" --name NAME
cargo run --release -p plateau-make --bin plateau -- make-element --brief NAME
cargo run --release -p plateau-play -- --trial made/elements/NAME
# The same from a Gallery entry, held to its tests too
cargo run --release -p plateau-make --bin plateau -- make-element "<what to change>" --from tree --name my-oak

# The local Gallery (ISLAND_PLAN.md, I4): what was made, kept by hash, found and used again
cargo run --release -p plateau-make --bin plateau -- gallery import --all
cargo run --release -p plateau-make --bin plateau -- gallery search light --kind element
cargo run --release -p plateau-make --bin plateau -- gallery inspect lantern
# A remix, and one placed thing given it: shown and tried on a copy, made only with --commit
cargo run --release -p plateau-make --bin plateau -- gallery remix tree --name my-oak
cargo run --release -p plateau-make --bin plateau -- gallery review made/elements/my-oak
cargo run --release -p plateau-make --bin plateau -- gallery upgrade my-oak --save WORLD.plateau --element 3 [--commit]
```

## Playing together at home

One machine keeps the world, every other comes in over the home network; nothing is hosted elsewhere.
All of them need this repository at the same commit (a server and a window that differ say so).

```bash
# On the machine that keeps the world (an old PC without a screen will do; a Raspberry Pi 4 for a small one):
cargo run --release -p plateau-net --bin plateau-server -- areas/modules/garden.wasm --listen 0.0.0.0:7528 --public ann

# On each machine with a window (the server's name or address on the network, and a name for yourself):
cargo run --release -p plateau-play -- --connect potato --player ann

# A player no one plays, to try it out, or for a machine without a screen:
cargo run --release -p plateau-net --bin plateau-bot -- potato --name pi
```

- `4` holds a plot about you, where no one else builds until ten minutes after you last did (`4` again
  in it: larger; `Shift+4`: let it go); `5` lets whom you look at build in it, or no longer. In land
  of your own (your plot, or a plot or tile you own), `Shift+Z` takes back what another last changed
  where you aim. `6` locks a thing of yours, so no one else moves, carries or cuts it (`6` again
  lets it be). On a tile you own, `7` gives whom you look at its `builder` role (they build there as
  you do; `7` again takes it back), and `Shift+7` opens it to everyone, or closes it again. `U` there
  sets the tile's own mode (workshop or world, for you and those you give roles; `Shift+U` the world's).
  Another's thing on your land is not taken away: `6` aimed at it gives notice, and ten minutes of
  play later `6` sends it back to them (`Shift+6` takes the notice back); `8` puts down what was sent
  back to you. `9` claims the wild tile you stand on, if it borders the world's land (four at most);
  on your own tile, `9` makes whom you look at its owner with you; `Shift+9` gives up your share.
  Nothing is placed in a river's channel or on a path, on anyone's land (boats and rafts are);
  `6` aimed at something standing in one moves it to the bank, whoever's it is.
  `Enter` talks to those within 30 m. You see what the others aim and carry, in the colour of their shirt.
- The world is kept in `target/saves/shared-garden.plateau` (`--save <file>` for another), every minute
  and as the server stops (Ctrl+C); started again, it goes on from there. A save of your own can be
  shared the same way: `plateau-server my-world.plateau`.
- `--public ann`: the areas are ann's, and everyone may dig, build and cut there. Without it, two in a
  world may place things and take up their own, but not dig: no one owns the land.
- `--password <word>` asks for one (`plateau-play --connect … --password <word>`). What is sent is not
  encrypted: keep it to a network you trust, and do not open the port to the internet.
- Only elements and characters the server has can be placed; after building new ones, start it again.
- A name is kept by the first who comes with it: their key is in `~/.config/plateau/key`.
- All options: the top of `net/src/bin/server.rs`.
