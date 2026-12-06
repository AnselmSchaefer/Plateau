# Making tiles, and fitting them into the landscape

How a tile (an *area*: 64 × 64 m of the world) is made by Claude, and how it is made to fit the
landscape around it. The worked example is the brook on seed 1 that runs through three tiles, each
made by its own agent (`made/brook-mill`, `made/brook-bridge`, `made/brook-reeds`;
`WORLD_PLAN.md`, phase T). Every prompt below is the one actually sent: each round's question and
answer are kept in `made/NAME/rounds/`.

## 1. What a tile is: one file, shape and logic together

A tile is **one Rust file, `area.rs`**, written against the SDK (`plateau_sdk`) and built to a
single `.wasm` file the engine runs with no host capabilities. There is no separate mesh asset
and no separate prompt for "the mesh" and "the logic": Claude writes one file, and the file has
both, split by the two layers of `ARCHITECTURE.md`.

| Part of `area.rs` | What it is | In the mill tile |
|---|---|---|
| `fn sample(p, view) -> Answer` | **The SDF layer.** The distance from a point to the nearest surface and that surface's material. The engine makes the ground's mesh, its physics and `reach` from these answers alone, so it can be dug and carved at any size. Ground, banks, rivers, rocks, caves. | The meadow on the landscape's height, the brook cut into it with sand and water, the hut's stone footing, the boulders, a dry-stone wall, six domed stepping stones, the crack into the mouse's larder |
| `fn scene() -> Scene` | **The procedural scene layer.** Triangle meshes built with `MeshBuilder` (`sweep_tube`, `lathe`, `extrude`, `cuboid`, raw `vertex`/`tri`…), placed or spawned as instances (`solid: true` to walk on), and lights. | The waterwheel (spawned with id 1, so it can turn), the miller's hut, the shaft, five willows, a lantern and two lights |
| `fn scatter() -> Vec<Scatter>` | Thin, repeated things scattered on materials: grass blades, flowers, reeds. | Blades, daisies and buttercups on grass, reeds on sand, sprigs on moss |
| `fn tick(dt, now)` | **Logic every step** (60 a second), answered with engine-checked `Command`s; `now.time` the world's time, `now.players` the players near (at most 8, nearest first). | `SetTransform` of the wheel, turning it with the world's clock |
| `fn interact(who, now)` | **Logic when a player presses F** (or right-clicks): `who` pressed, `now.players` are near. | Near the lantern: `SetLight` on or off and a `Say`. Near the wheel or on the knoll: a `Say` |
| `fn describe()` | Its name, its **places** (what each size comes to find), its borders. | "The mill meadow"; a place for the tiny, *the mouse's larder under the mill* |
| `fn new(seed)` | Reads `tile()` and `land()` (the landscape about its square) and precomputes. | Reads the landscape, places the stones across the brook's flow |

`make/GUIDE.md` tells Claude which layer each thing belongs to: carvable landforms and water in
`sample`, built and moving things in `scene`, behaviour in `tick`/`interact`.

## 2. Making a tile

```bash
# An area by itself (not on a landscape):
cargo run --release -p plateau-make --bin plateau -- make "<words>" --name NAME [--sketch MAP.png]

# A tile of a landscape (it fits the landscape at every edge, so its neighbours too):
cargo run --release -p plateau-make --bin plateau -- make "<words>" --name NAME \
    --landscape landscapes/seed-1-reach-64.landscape --at GX,GZ
```

`plateau make` asks Claude through the Claude Code command line, with your own login (not an API
key). One area is one Claude session, every round resumed in it:

```bash
claude -p "<the round's prompt>" --model claude-opus-5-5 --effort medium --output-format json \
    --system-prompt-file target/plateau-make/NAME/guide.md \
    --session-id <new uuid>            # round 1; later rounds: --resume <uuid>
    --tools "" --max-turns 2           # write and fix rounds: no tools at all
    # the look round instead: --tools Read --allowedTools Read --max-turns 40 --add-dir made/NAME/pictures
```

The loop (`make_on` in `make/src/lib.rs`):

1. **Write.** Claude is given the request and answers with the whole of `area.rs`.
2. **Build and judge.** The file is built to `.wasm` (rustc, `wasm32-unknown-unknown`, against the
   SDK alone), checked, and held to every law (sizes agree, rings agree, gates are real, no traps,
   NaNs unseen, distances never too long, surfaces have an inside, materials go down, and on a
   landscape, meets the landscape).
3. **Fix.** If it fails to build or breaks a law, Claude is told what broke, where, and how to
   fix it, and answers with the whole file again. This repeats until it keeps every law.
4. **Look.** Once it keeps every law, the engine draws pictures of it (from above, from the
   start at both sizes, at each place, a plan and a reach map). Claude reads them with its Read
   tool and answers with the file made better (or unchanged). The result must still keep every
   law.

What it leaves in `made/NAME/`: `area.rs` and `area.wasm` (the version that kept every law),
`pictures/`, `rounds/` (every question and answer, and each round's `.rs`), `log.md` (rounds,
time, cost), and on a landscape `landscape.txt` (which tile of which landscape).

Afterwards:

```bash
plateau check NAME            # area.rs edited by hand: built, judged again (as the same tile), pictured
cargo run --release -p plateau-play -- --landscape landscapes/seed-1-reach-64.landscape \
    --tile GX,GZ:made/NAME/area.wasm                       # walk it on the landscape
```

Several tiles can be made at once: each has its own work folder (`target/plateau-make/NAME`).

## 3. Fitting a tile into the landscape

**The landscape** (`engine/src/landscape.rs`) is made once from a seed:
`plateau landscape --seed 1 --reach 64` writes `landscapes/seed-1-reach-64.landscape` (8 km
across). It has noise worn by erosion, its pits filled, lakes in its hollows, rivers traced
to the sea, each a line of points with a width, a depth and a water level falling downstream, and
paths and roads routed from the garden by least cost (roads to the coast, the mountains and the
edges; paths to the lakes nearest), each a line of points with a width and a level. Where a road
crosses a river it is raised over the water onto a bridge, found again by the SDK from the road's
and the river's lines (`Land::bridges`). It is saved
as data, named by its hash, and made again from its seed when missing.

**A tile is given its part of it as pure data.** The host's `landscape` import
(`plateau:region@0.12.0`) gives the tile its *window*: 17 × 17 control points reaching 32 m past
its square, the stretches of rivers near it, the lakes that reach into it, and the paths and roads
that pass near (a tile built for any other version of the interface is refused, and built again
from its source). The SDK reads the
window (`plateau_sdk::Land`) with the same arithmetic as the engine:

| `Land::` | Gives |
|---|---|
| `height(x, z)`, `gradient`, `slope`, `steepest()` | The landscape's ground |
| `cover(x, z)` | Its material: sand on shores, stone where steep or high, moss, grass |
| `rivers_at(p)` | What its rivers open, their sand and their water |
| `lakes_at(p)`, `lake_calm(x, z)` | Its lakes' water as its own shape (add it last, `with_water`), and how much of the tile's own swell to keep on their beds and shores |
| `ways_at(x, z, ground)`, `ways_steep()` | Its paths and roads: the ground brought to each (flat across it, back to the tile's own over its shoulder; not built up under a bridge), and how much steeper that makes the ground |
| `bridges`, `bridges_at(p)` | Where its roads cross its rivers, and the stone of each bridge: a deck under the road and a low wall along each side, added after the rivers are cut |
| `sea` | The sea's level |

**Neighbours meet because both are built on it**, not because either is told the other's
borders. A tile is free inside its square; at its edges the law **meets the landscape**
(`laws::meets_the_landscape`) holds it, every half metre of every edge:

- ground within 1 m of the landscape's height;
- the landscape's cover (5 % of spots excepted), soil on a path and stone on a road;
- every river crossing an edge met by water within 35 cm of its level;
- the sea where the landscape is under it, its lakes at their level;
- every path and road crossing an edge met by its surface within 15 cm of its level across its
  middle, of its material;
- no other water: a brook or pond of the tile's own ends inside the square.

The law is run three times:
- by `plateau make` every round, sent back to Claude in words when broken (below);
- by `plateau check`;
- by the world when it opens (`World::open`). In world mode a tile that breaks it is refused. In
  workshop mode it opens, with a post at each place a join breaks (red, or amber for a tile made
  before the landscape).

Tiles no one made are **wilderness**: the ground (`areas/ground`) made on the landscape there.

### Choosing tiles

For the brook I looked for a river near the garden that crosses three tiles in a straight line,
with no lake or sea in them: course 125 (4.2 m wide) through (-4, -5), (-5, -5), (-6, -5),
about 470 m north-west of the garden. Then three agents, started together:

```bash
L=landscapes/seed-1-reach-64.landscape
plateau make "A meadow where the brook turns a small wooden waterwheel beside a miller's hut, and stepping stones the tiny can cross." \
    --name brook-mill   --landscape $L --at -4,-5 &
plateau make "An old stone footbridge over the brook, a willow leaning over the water, and a fisher's seat on the bank." \
    --name brook-bridge --landscape $L --at -5,-5 &
plateau make "Reeds and rushes along the brook, an otter's holt dug into its bank, and a path of flat stones beside the water." \
    --name brook-reeds  --landscape $L --at -6,-5 &
```

| Tile | Rounds | Took | Claude Code's reckoning |
|---|---|---|---|
| brook-mill | write, look | 14 min | $2.50 |
| brook-bridge | write (broke: gates are real), fix, look | 9 min | $3.05 |
| brook-reeds | write (broke: materials go down, meets the landscape, gates are real), fix (broke: gates are real), fix, look | 16 min | $4.10 |

Checked afterwards: at both joins the brook's water was the same from either side to a centimetre
and at its course's level. The ground differed by 3 and 8 cm, and the material was the same every
half metre. The three open together in world mode. To see them:

```bash
cargo run --release -p plateau-play -- --landscape landscapes/seed-1-reach-64.landscape --mode world \
  --tile -4,-5:made/brook-mill/area.wasm --tile -5,-5:made/brook-bridge/area.wasm \
  --tile -6,-5:made/brook-reeds/area.wasm [--land-tour FOLDER]
```

## 4. The prompts

### The system prompt: the guide

Every round's instructions are the **guide** (`guide()` in `make/src/lib.rs`), written to
`target/plateau-make/NAME/guide.md` and given with `--system-prompt-file` in place of Claude
Code's own. It is about 165 KB, made of:

1. `make/GUIDE.md`: what to answer, the area, the two sizes, places and gates, the sketch,
   neighbour borders, *on a landscape*, what each size sees, scatter, *procedural scene and
   runtime verbs* (`scene`, `tick`, `interact`, the `Command`s), distances, determinism, cost, the
   laws, how finished;
2. `sdk/src/lib.rs`: the SDK;
3. `sdk/src/mesh.rs`: `MeshBuilder` and `SceneBuilder`;
4. `sdk/wit/region.wit`: the contract with the engine;
5. `areas/garden/area.rs`: the walled garden, a whole example area;
6. `sdk/src/land.rs`: the landscape as a tile reads it;
7. `areas/ground/area.rs`: open ground, on a landscape or not, the example of fitting one.

Read `make/GUIDE.md` for its words; it is what teaches Claude the layers and the verbs. The
prompts below are only what changes from area to area.

### Round 1: write

Made by `make_on`, with the landscape part from `OnLand::describe_for_prompt`. Sent to
`brook-mill` (`made/brook-mill/rounds/1-write-asked.md`), word for word. (The brook was made on
0.10.0, and rebuilt on 0.11.0 unchanged, as it has no path or road crossing it. Since 0.11.0 the
list of rules has one more, before the one on water of its own:

> - Carry the landscape's paths and roads where it puts them: bring your ground to them with
>   `land.ways_at(x, z, ground).height` (your ground's height there in, theirs out: flat across
>   each at its height, back to yours over its shoulder; before you cut the rivers), and coat it
>   as `land.cover(x, z)` says (soil on a path, stone on a road), as `areas/ground` does. Where one
>   crosses your edge, its surface is at its height across its middle (within 0.15 m). Divide your
>   ground's distance by `sqrt(1 + (land.steepest() + 1 + land.ways_steep())²)` so it stays never
>   too long. Paths of your own may join them.

the heights are the ground with its ways, the cover map marks a road `=` and a path `-`, and a
list follows it of the paths and roads through the square.)

````text
Make this area: A meadow where the brook turns a small wooden waterwheel beside a miller's hut, and stepping stones the tiny can cross.

This area is the tile at (-4, -5) of a landscape: its corner is at x = -256, z = -320 of the world, and `land()` gives you the landscape about its square, in your own metres (`plateau_sdk::Land`). Its edges are the landscape's: tiles on one landscape meet because each is built on it, not because they are told each other's borders. The law `meets the landscape` holds you to it, every half metre of every edge:

- Stand the ground on `land.height(x, z)`: swell and roughness of your own on it, but within 1.00 m of it at your edges.
- Coat it as `land.cover(x, z)` says at your edges (sand, grass, moss or stone); inside, as you like.
- Carry the landscape's rivers where it puts them: `land.rivers_at(p)` gives what they open, their sand and their water (cut the ground with `open`, then add the sand and the water, as `areas/ground` does). They cross your edges at its level.
- Where the landscape is under the sea (`land.sea`, y = -24.0 m), water at that level.
- Fill the landscape's lakes to their level: `land.lakes_at(p)` is their water's own shape; add it with the rivers' and the sea's, last, after every solid (`solid.with_water(min(rivers.water, min(p.y - land.sea, land.lakes_at(p))))`), and keep none of your own swell on a lake's bed and shore (`land.lake_calm(x, z)`), as `areas/ground` does.
- Water of your own (a brook, a pond) must end inside your square: none may reach an edge where the landscape has no river, lake or sea. Places, gates and walls keep clear of rivers' banks and lakes' shores.

The landscape's height every 8 m over your square (x across, z down, metres):

```
         x=0    x=8   x=16   x=24   x=32   x=40   x=48   x=56   x=64
z=0     -1.7   -1.7   -1.7   -1.8   -1.8   -1.9   -1.9   -1.8   -1.8
z=8     -1.7   -1.7   -1.7   -1.7   -1.8   -1.8   -1.8   -1.8   -1.8
z=16    -1.7   -1.7   -1.7   -1.7   -1.8   -1.8   -1.8   -1.8   -1.9
z=24    -1.7   -1.7   -1.7   -1.7   -1.8   -1.8   -1.8   -1.8   -1.9
z=32    -1.8   -1.8   -1.8   -1.8   -1.8   -1.8   -1.8   -1.8   -1.9
z=40    -1.9   -1.9   -1.8   -1.9   -1.9   -1.9   -1.8   -1.8   -1.9
z=48    -1.9   -1.9   -1.9   -1.9   -1.9   -1.9   -1.8   -1.8   -1.8
z=56    -1.9   -1.9   -1.9   -1.9   -1.8   -1.8   -1.8   -1.8   -1.8
z=64    -1.9   -1.9   -1.9   -1.8   -1.8   -1.8   -1.8   -1.7   -1.8
```

Its cover every 8 m (G grass, S sand, M moss, R stone, W the sea or a lake):

```
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
```

Its rivers through your square (`land.rivers_at` carves them; each point is x, z, and the water's level there):

- a river 4.2 m wide and 0.7 m deep: (56.0, 40.0, -2.74) → (40.0, 47.5, -2.78) → (24.0, 48.5, -2.79) → (8.0, 53.0, -2.82) → (0.0, 53.0, -2.85) → (-16.0, 48.5, -3.08)

No lake of the landscape reaches your square.

Answer with the whole of `area.rs` in one ```rust block.
````

The other two differ only in the request, the tile, the heights, and the river's points (in
each tile's own metres). The same brook is in all three, its levels continuing from one to the
next:

- `brook-bridge`, tile (-5, -5), corner x = -320: `(72.0, 53.0, -2.82) → (64.0, 53.0, -2.85) →
  (48.0, 48.5, -3.08) → (40.0, 48.0, -3.21) → (8.0, 47.5, -3.66) → (0.0, 45.5, -3.77)`
- `brook-reeds`, tile (-6, -5), corner x = -384: `(72.0, 47.5, -3.66) → (64.0, 45.5, -3.77) →
  (32.0, 34.5, -4.19) → (24.0, 33.0, -4.28) → (0.0, 39.5, -4.60) → (-8.0, 40.0, -4.68)`

Where the mill's brook leaves at x = 0 (level -2.85), the bridge's comes in at x = 64 at the same
level. That shared level is what makes the join, not anything one agent was told of another.

### A fix round: the laws it broke

Sent to `brook-reeds` after its first answer (`rounds/2-laws-asked.md`):

```text
It builds, but it breaks these laws:

- **materials go down**: materials do not go down: at (47.43, -3.24, 29.41) (30.0 cm inside the grass surface at (47.51, -2.96, 29.47)), the material is still grass (2 of 410 solid surfaces failed; seed 1). Thin surface coats (grass, moss, leaf) must give way to subsoil or core material (soil, mud, sand, stone, wood) with depth; layer materials with `strata(depth, &[(Material::Grass, 0.08), (Material::Soil, 0.7), (Material::Stone, 0.0)])`.
- **meets the landscape**: along the east edge (x = 64), 12 of 95 dry stations are not of the landscape's cover (at z = 54.5 m, the landscape covers it with grass, this tile with mud). Coat the ground as `land().cover` says.
- **gates are real**: a gate is not real: "the otter's holt in the bank", meant for a tiny person, is not reached by them from the start, even changing size on the way: out from it, there are 43841 places a tiny person can stand, and none of them is one a person can come to, shrink and walk from: the way in is shut.

Answer with the whole of `area.rs` again, fixed, in one ```rust block. Keep what is right; change what the laws found.
```

### The look round: pictures

Sent to `brook-mill` once it kept every law (`rounds/2-look-asked.md`). This round may use the
Read tool, on the pictures folder only:

```text
It builds and keeps every law. These are pictures of it, as the engine draws it (read them with your Read tool; start with `over-the-area.png`, `plan.png`, `reach.png`, and each place's view and reach map):

- `.../made/brook-mill/pictures/over-the-area.png`: the whole area from above its south edge
- `.../made/brook-mill/pictures/tiny-at-the-start.png`: standing at the start, looking north into the area, as a tiny person sees it
- `.../made/brook-mill/pictures/person-at-the-start.png`: standing at the start, looking north into the area, as a person sees it
- `.../made/brook-mill/pictures/tiny-the-mouse-s-larder-under-the-mill.png`: a place you describe, looked at from near it, as a tiny person sees it
- `.../made/brook-mill/pictures/plan.png`: the whole area, straight down, north at the top, cut away a little above it
- `.../made/brook-mill/pictures/reach.png`: the whole area's reach map: tinted orange where only those who have been tiny get to; left as it is where anyone gets; greyed where nobody stands at these heights, darkened where nobody stands at all; each place ringed in its size's colour
- `.../made/brook-mill/pictures/plan-tiny-the-mouse-s-larder-under-the-mill.png`: the place tiny-the-mouse-s-larder-under-the-mill, straight down, north at the top, cut away a little above it
- `.../made/brook-mill/pictures/reach-tiny-the-mouse-s-larder-under-the-mill.png`: the place tiny-the-mouse-s-larder-under-the-mill's reach map: tinted orange where only those who have been tiny get to; left as it is where anyone gets; greyed where nobody stands at these heights, darkened where nobody stands at all; each place ringed in its size's colour

Look at them as the one who asked for it would. Does it look like what was asked? Is each size's world worth walking: the tiny's and a person's? Is anything missing, wrong, too plain, or broken up? Then answer with the whole of `area.rs` again, made better, in one ```rust block, keeping every law. If it is already as good as you can make it, answer with it unchanged.
```

## 5. What came back

Claude's answers are in `made/NAME/rounds/N-*-answer.md`, the kept file in `made/NAME/area.rs`.
The mill's, in outline (the shape and the logic as written by Claude from the prompts above):

```rust
use plateau_sdk::*;

impl Area for Mill {
    fn new(seed: u64) -> Mill { /* reads tile() and land(); lays six stones across the brook */ }

    fn describe(&self) -> Description {
        Description {
            name: "The mill meadow".into(),
            places: vec![Place::new("the mouse's larder under the mill", Size::Tiny, /* by the footing's crack */)],
            borders: Borders::of_ground(|x, z| self.height(x, z)),
        }
    }

    // The SDF layer: the meadow on the landscape, the brook cut with `land.rivers_at`, coated as
    // `land.cover` says, in strata; then the footing, boulders, wall, the larder, the stones,
    // and the landscape's sea and lakes unioned as water.
    fn sample(&self, p: Point, view: &View) -> Answer { /* … */ }

    // The scene layer: meshes made with MeshBuilder.
    fn scene(&self) -> Scene {
        let mut s = SceneBuilder::new();
        let wheel = s.add_mesh(wheel_mesh());
        s.spawn(1, wheel, /* on its hub */, Quat::IDENTITY, one, false);   // id 1: tick turns it
        let hut = s.add_mesh(hut_mesh());
        s.place(hut, /* on the footing */, Quat::IDENTITY, one, true);     // solid: walk in it
        /* the shaft, five willows, the lantern, two lights */
        s.build()
    }

    // The logic.
    fn tick(&mut self, _dt: f32, now: &Now) -> Vec<Command> {
        let rot = Quat::from_axis_angle(point(0.0, 0.0, 1.0), -0.5 * now.time);
        vec![Command::SetTransform(instance(1, 0, point(WHEEL.x, self.hub, WHEEL.z), rot, point(1.0, 1.0, 1.0), false))]
    }

    fn interact(&mut self, player: &PlayerState, _now: &Now) -> Vec<Command> {
        /* by the lantern: SetLight on or off, and Say; by the wheel or on the knoll: Say */
    }

    fn scatter(&self) -> Vec<Scatter> { /* blades, daisies, buttercups, reeds on sand, sprigs on moss */ }
}

area!(Mill);
```
