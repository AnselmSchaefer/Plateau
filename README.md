# Plateau

An open world building game where tiny people (1.7 cm), people (1.7 m), and giants (17 m) share one
world. Each area and standalone composable element is a Rust program Claude writes from words and
an optional sketch, compiled to a single WebAssembly module and run in a strict Wasmtime sandbox.
Players can sculpt landforms at any scale, place standalone `.wasm` elements, chop and carry
physical objects across scales, and walk seamlessly from one area to the next.

- `CONCEPT.md`: the idea, the engine and the programs, the laws, and what it does not solve.
- `POC_PLAN.md`: the proof of concept, Steps 0–10.
- [Island plan](ISLAND_PLAN.md), [the houses in the hill](docs/ISLAND_HOUSE.md) (a staircase built by
  hand, the house Claude designed about it, and how both are built again without a model) and
  [willows from words](docs/ISLAND_WILLOW.md) (three trees Claude wrote, what had to be mended, and a grove of them),
  and [things by different people that work together](docs/ISLAND_ECOSYSTEM.md) (tools in hands, engines, a saw a
  stream drives, fire, flowers that seed themselves).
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
  `plateau blueprint` keeps what was built by hand as a design and tries, begins, builds and goes on
  with one in a saved world; `plateau design` has one drawn up for a site.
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
  `Shift+0` pauses what lives, yours or on your land, and lets it go on.
  Holding something that grows (`P`), you see the most it may ever grow to as a box, and what limits it.
  A tool in your hand works with the left button: a shovel digs the steps of your own design, a saw cuts
  wood, a torch sets fire and a pail puts it out. `Shift+G` fits one thing to another (a blade in a
  handle, an engine in a car) or takes it off, and `Shift+K` puts wood into an engine or a loose thing
  into your pack. [What works together](docs/ISLAND_ECOSYSTEM.md).
  `F2` builds by a design ([how things are built](docs/BUILD_BY_DESIGN.md)), first what you are building
  already, then what you asked for, something new, and what the Gallery has (`Tab`: the next). It is
  seen see-through where it is to stand, its steps listed beside it (`Up` and `Down` choose one).
  Point at where something is to be, press `/`, say what you want and press `Enter`: Claude draws up a
  rough design on your own subscription (build `plateau` beside the game for it). `Enter` agrees to it,
  `/` and words say what is to be otherwise, of all of it or of the step chosen, and then it is drawn
  up exactly.
  `R` turns a design, `O` puts it where you have built some of it by hand, `Delete` leaves the step
  chosen out. `Enter` tries it on a copy of the world and says what it takes; `Enter` again begins it.
  Then `Enter` does the next step, `F4` looks whether you made it your own way, `F3` has all that is left
  done one step after another (and stops it again), and `Shift+F3` gives it up; what is built stays.
  `Delete` twice takes what is built down again from the step chosen on, `Shift+Delete` all of it, and
  what it cost comes back. `/` and `Enter` have what is built looked at and mended, or made otherwise
  in your words; only what differs is taken down and built again. `F2` leaves it, and what goes on by
  itself goes on. `Shift+F2` at something you built keeps all of it as a design of your own.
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

The Workshop checks for a Claude subscription before each prompt. To restrict spending to the plan,
[disable usage credits in Claude Settings → Usage](https://support.claude.com/en/articles/12429409-manage-usage-credits-for-paid-claude-plans).
A warning from Claude Code can arrive after a charge. Workshop logs show estimates at API prices.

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
# Reimporting the same bytes keeps the published tests. To replace them, edit tests.json and run
cargo run --release -p plateau-make --bin plateau -- gallery publish made/elements/NAME --update-tests
cargo run --release -p plateau-make --bin plateau -- gallery search light --kind element
cargo run --release -p plateau-make --bin plateau -- gallery inspect lantern
# A remix, and one placed thing given it: shown and tried on a copy, made only with --commit
cargo run --release -p plateau-make --bin plateau -- gallery remix tree --name my-oak
cargo run --release -p plateau-make --bin plateau -- gallery review made/elements/my-oak
cargo run --release -p plateau-make --bin plateau -- gallery upgrade my-oak --save WORLD.plateau --element 3 [--commit]
# Designs (docs/ISLAND_HOUSE.md): one drawn up in words for a site, around what stands there already, then
# (no model) what it comes to at another place, begun there, and built step by step
cargo run --release -p plateau-make --bin plateau -- design "<words>" --save WORLD.plateau --at X,Y,Z --turn 1 [--around hill-stairs] --name NAME
cargo run --release -p plateau-make --bin plateau -- blueprint preview made/blueprints/hillside-house --save WORLD.plateau --at X,Y,Z --turn 1 --pictures DIR
cargo run --release -p plateau-make --bin plateau -- gallery publish made/blueprints/hillside-house
cargo run --release -p plateau-make --bin plateau -- blueprint start made/blueprints/hillside-house --save WORLD.plateau --at X,Y,Z --turn 1 --delegate all
cargo run --release -p plateau-make --bin plateau -- blueprint build --save WORLD.plateau --project 1 [--steps K]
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
  in it: larger). `Shift+4` in it fences it: it is yours for good (four at most), and `Shift+4` in it
  twice more lets it go; `Shift+4` outside lets go of the one held for a while. `5` lets whom you look
  at build in it, or no longer. The server keeps plots, and where each player was, as it is started again. In land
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
  `F2` builds there as it does alone, and brings your own designs along.
- If the server is gone, the window stays and looks for it. Once it is back, what you did meanwhile is
  done there, and what could not be is said.
- A name is kept by the first who comes with it: their key is in `~/.config/plateau/key`.
- All options: the top of `net/src/bin/server.rs`.
