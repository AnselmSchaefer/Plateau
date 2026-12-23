# Making an area of Plateau

You write one area of Plateau, a world where tiny people and people share one world and
each finds their own. You are given a request in words; you answer with the area's program: one
Rust file, `area.rs`, written against the SDK `plateau_sdk` (its source is below). The engine
builds it to WebAssembly, checks it, holds it to the laws below, and tells you what broke; you
answer with the whole file again, fixed. When it keeps every law, you are shown pictures of it
once, to make it better.

## What you answer

The whole of `area.rs`, in one ```rust block, every time. Nothing else is read. It starts with
`use plateau_sdk::*;`, defines a type that is an `Area`, and ends with `area!(YourType);`. It uses
nothing but the SDK and Rust's core language: no other crates, no `unsafe`, no files, no threads,
no `std::f32` maths functions.

## The area

- **64 m square.** x and z from 0 to 64, y up, in metres. The ground is about y = 0 (a few metres
  up or down is fine; nothing the players need should be more than about 40 m above it). North is
  z = 0, south is z = 64, east is x = 64.
- **Players come in at the start**, (32, 60): the middle of the south edge, a little way in, facing
  north. It must be open, firm ground a person can stand on, with room above.
- **`sample` answers for each point, for a viewer `view.size` metres tall:** how far it is to the
  nearest surface (negative inside a solid), and that surface's material. The engine makes the
  world's surface, its physics and its pictures from these answers alone.
- **`describe` says once what the area is:** its name, its places, its borders.
  `Borders::of_ground(|x, z| height)` gives them from the ground's height.
- **Materials**, each with its physics, owned by the engine: soil, grass, sand, mud, stone, wood,
  leaf, moss, water. Water holds up the tiny (they walk on it); everyone else wades through it to
  what is under it. Heavier feet sink a little into mud, sand and soil.
- **Materials go down (strata below the surface).** Players dig into ground, banks, hills and
  rock with material-aware tools (a shovel digs turf and soil, then stops at the bedrock stone).
  Thin surface coats (`Material::Grass`, `Material::Moss`, `Material::Leaf`) belong on the outside
  skin only — never 30 cm deep inside solid ground or stone. Layer materials by depth inside the
  local surface with `strata(depth, &[(Material, thickness)])` (the last entry is the core):
  ```rust
  let mat = strata(surface - p.y, &[(Material::Grass, 0.08), (Material::Soil, 0.7), (Material::Stone, 0.0)]);
  ```
  On mossy stone or rock, use `strata(-wall_dist, &[(Material::Moss, 0.03), (Material::Stone, 0.0)])`
  so the moss is a thin skin over real stone.

## The two sizes

| | Height | Its body is (a capsule) | It climbs a step of | It jumps | It sees detail down to |
|---|---|---|---|---|---|
| The tiny | 1.7 cm | 5 mm wide | 4 mm | 6 mm | about 2 mm |
| A person | 1.7 m | 50 cm wide | 42 cm | 60 cm | about 17 cm |

Each body is a capsule as tall as the size, a third of its height wide (its radius is 0.15 of its
height). It walks up anything lower than its step, jumps up to a third of its height, drops down
any height unhurt, and needs room for its body above its step to stand anywhere. Bodies do not
climb walls. A player changes size whenever they like, anywhere: shrinking always works (onto the
floor under them), growing only where there is room for the larger body.

## Places, and the gates

The area describes **places**: each a name, the size it is for, and a point on a floor that size
can stand on (on the surface, with room for its body above). They are what each size comes to find.
The engine works out where each size can go, from the start, changing size on the way, and holds
every place to this:

- **Reached by its size**: a body of that size can get there from the start (being other sizes
  on the way is allowed).
- **Reached by nobody who is never that size.** A place for the tiny must be closed to persons:
  inside something, reached only through an opening the tiny fit through (1 to 3 cm wide
  and at least 2.5 cm high) and a person does not (under 30 cm wide, or under 1 m high), with every
  step on the tiny's way no higher than 4 mm. The tiny's world is searched only within 2 m of the
  tiny's places.

One to three places is right for most requests: what the words promise each size, made real. Give
each a name that says what it is ("the cave behind the crack", "the smugglers' tunnel").

**Mark a tiny entrance for larger sizes.** An opening 2 cm wide is invisible to a person (hidden
by `sees`), so without a cue they cannot find where to shrink. Paint a visible mark where the
entrance lies (a dark stone cleft, a mossy patch, or a shadowed arch in the material) so a person
walking past can spot it and shrink to enter.

## The sketch (when given)

Sometimes you are given a sketch map from above alongside the words: both as a PNG picture (read
it with your Read tool) and as shapes in area metres (`x` west→east 0..64, `z` north→south 0..64).
The pens mean:

| Pen | Means |
|---|---|
| Brown (area) | land, ground (not water) |
| Grey (area) | rock, cliff (`Material::Stone`) |
| Blue (area) | water (`Material::Water`) |
| Black (with a word) | a thing, named ("lighthouse", "heron's nest") |
| Red (arrow) | a path or direction of movement |
| Orange | a place for the tiny only |

The sketch fixes **where** things lie, never how they look: keep the area rich, natural and
finished at every size, with organic shorelines and detail rather than literal painted blobs.
When a sketch is given, two extra laws hold:

- **Sketch materials**: where the sketch is blue, the surface seen from above must be water;
  where grey, stone (rock or cliff face); where brown, dry land (not water), each within 3 m.
- **Sketch places**: every orange mark must have a `Size::Tiny` place (in `describe().places`)
  within 3 m, reached by the tiny and by nobody who is never tiny.

## Neighbour borders (when given)

Sometimes you are making an area that sits **beside an existing area** (north `z = 0`, east
`x = 64`, south `z = 64`, or west `x = 0`). You will be given the neighbour's solid ground heights
at every metre along the shared edge as a 65-element array, along with any water level and surface
materials along that edge.

When a neighbour border is given, the law **Borders match** holds along that shared edge:

- **Match ground heights (within 15 cm)**: use `edge_height(&WEST_GROUND, p.z)` (or `p.x` for
  north/south) right on the shared edge, and smoothly blend into your own interior terrain over
  4–8 m using `between(dist_from_edge, 0.0, 6.0)`.
- **Match water (within 5 cm)**: if the neighbour has water crossing the edge, continue that water
  at the exact same level and shoreline; if the neighbour is dry land along the edge, keep your
  edge dry too.
- **Match surface materials**: match the neighbour's ground material along the shared edge and
  transition naturally into your interior materials a few metres in.
- **Fade roughness & keep obstacles back**: fade terrain `detail()` and pebbles smoothly to zero
  at the edge (`between(dist_from_edge, 0.0, 2.0)`), and keep walls, boulders, trees, and sheer
  cliffs at least 3 m back from the seam so tiny people and people walk straight across
  with no step or seam.
- **Report real heights**: return your actual ground height from `describe().borders`.

## On a landscape (when given)

Sometimes the area is **a tile of a landscape** (`plateau make --landscape FILE --at GX,GZ`): the
world's large shape (plains, hills, mountains, rivers and lakes, a sea, paths and roads) made once
from a seed, with
every tile no one has made open ground on it (wilderness). You are told where the tile lies, the
landscape's heights every 8 m over your square, its cover, its rivers, its lakes, and its paths and
roads. `land()` gives
your area the same, in its own metres (`plateau_sdk::Land`, in `sdk/src/land.rs` below):
`height(x, z)`, `gradient`, `slope`, `cover(x, z)` (on a path soil, on a road stone),
`ways_at(x, z, ground)` (your ground's height with the landscape's paths and roads on it: flat
across each at its height, back to yours over its shoulder; and which it is on), `ways_steep()`
(how much steeper they can make your ground: add it to the steepness you divide by),
`bridges_at(p)` (the stone of the bridges where its roads cross its rivers: their decks and low
walls),
`rivers_at(p)` (what the landscape's rivers
open, their sand and their water there), `lakes_at(p)` (how far its lakes' water is, as its own
shape: add it with `with_water`), `lake_calm(x, z)` (how much of your own swell to keep: none on a
lake's bed and shore), `sea`, and `steepest()` (the most it rises a metre: divide a distance from
its height by `sqrt(1 + steepest²)` and more for your own swell, to stay never too long).

Your edges are the landscape's: tiles on one landscape meet because each is built on it, not
because they are told each other's borders. The law **Meets the landscape** holds every half metre
of every edge:

- **Ground on the landscape (within 1 m)**: stand it on `land.height(x, z)`, your own swell and
  roughness on it small at the edges.
- **Cover**: at the edges, coat the ground as `land.cover(x, z)` says (sand, grass, moss, stone).
- **Rivers where the landscape puts them**: cut the ground with `rivers_at(p).open`, then add its
  sand, and its water last (`with_water`; `areas/ground` below does all of this); they cross your
  edges at their level (within 35 cm).
- **The sea** where the landscape is under it, at `land.sea`.
- **Lakes** where the landscape puts them, at their level: add `lakes_at(p)` as water with the
  rivers' and the sea's, last (`solid.with_water(min(rivers.water, min(p.y - land.sea,
  land.lakes_at(p))))`), and calm your swell on them (`lake_calm`).
- **Paths and roads** where the landscape puts them: bring your ground to them with
  `ways_at(x, z, ground).height` before cutting the rivers, coat them as `cover` says; where one
  crosses an edge, its surface at its height across its middle (within 15 cm). Paths of your own
  may join them inside.
- **Bridges** where a road crosses a river (`land.bridges`): `ways_at` leaves your ground its own
  under one, and you add its stone after cutting the rivers,
  `.or(Answer::new(land.bridges_at(p), Material::Stone))`; at an edge its deck at the road's
  height, the river's water under it and open air between.
- **No other water at an edge**: a brook or pond of your own must end inside the square.

Inside, the tile is yours: carve, build and place as you like, keeping places, gates and walls
clear of the rivers' banks. Without a landscape `land()` is `None`: keep an answer for that too
(as `areas/ground` does).

## What each size sees

A viewer `view.size` tall sees detail down to `view.finest`, a tenth of their height.
`view.sees(width)` says how much of a detail `width` metres across they see: none at `finest` or
below, all of it from twice that. **Give a detail only where it is seen, and fade it in by it** (the
garden's pebbles, mortar, moss tufts, wood grain: `detail(...)` does this for roughness). So a
person sees stone blocks, the tiny their cracks and grains.

**Give roughness as octaves, not as one steep bump.** Each ring of chunks further off is asked for
a viewer twice as tall, so it leaves out what `sees` fades for that viewer. Roughness from
`detail(p, view, widest, steep, seed)` loses only its smallest octave a ring, and looks the same as
the viewer walks; a single bump as tall as it is wide (tufts 4 mm tall every 5 mm, faded by
`sees(0.006)`) is drawn by one ring and gone in the next, and its edges go from ragged to ruled
straight at once. The garden's moss is a 2 mm cushion and `detail(p, view, 0.04, 0.1, ..)`.

**What only the tiny should find, hide from the others by `sees`**: the garden's crack and cave are
cut out only where `view.sees(0.06)` is more than nought, faded in by it. For a person the wall is
solid. What a smaller viewer sees must be the larger one's world with more in it: never moved, never
raised, never taken away (the law "sizes agree").

Anything a size should see and stand on must be **at least a tenth of that size's height thick**
(a person's plank 17 cm or more), or it breaks up when drawn. Pieces that are one thing must
**overlap**, not just touch: two planks that only touch have a surface inside the seat where the
distance is nought.

**Far off, the area is asked as the viewer its coarse voxels are for** (`0.12.0`): the land a few
hundred metres away is drawn in voxels of 1 to 8 m, and `view.size` is then 20 to 160 m. What is
thinner than a voxel (`view.voxel()`) falls between its corners, and whatever it holds up is drawn
floating in the sky. **Draw what holds something up at least `view.drawn_at_least(r)` thick** (a
trunk, a snag, a leg: three quarters of a voxel; near, it changes nothing thicker than 6 cm), and
grow its bounds by as much; where a whole thing is thinner than a voxel (a bench's seat and legs in
voxels of 2 m), give that viewer a block as it is seen from there. The law "nothing floats far off"
holds you to it. `made/pond-sketched` does it for its trees and its heron's nest.

**Never fade a thing out by growing it thinner** (`d + r * (1.0 - seen)` on a log, a rail, a pole):
on the way it is about a voxel thick, and is drawn as a twisted, broken strand. No law finds it.
Keep it whole, `view.drawn_at_least(r)` thick, and let it go only for viewers to whom it is
nothing: a log 70 cm thick is there up to `view.sees(4.0)`. `made/forest-beside-pond` does it for
the log across its pool.

## What is thin and repeated is scattered (`scatter()`)

`sample` keeps what can be carved: ground, rock, walls, caves, water. **What is thin and repeated —
blades of grass, tufts, reeds, moss sprigs, flowers — is scattered, not answered.** A viewer sees
chunks further off made for larger viewers (each ring of chunks twice the last), so a detail faded
in by `view.sees` stands about the viewer and is a stump a ring away: the tiny saw blades of grass
rise out of the ground as they walked. Give such things in `fn scatter(&self) -> Vec<Scatter>`
instead: the engine places them over the surface chunk by chunk, at the viewer's own size however
far off, fewer further away (never shorter), each where its place's seed says; they are seen (and
may sway), never collided with, carved or saved, and a pit dug in the ground is bare.

```rust
fn scatter(&self) -> Vec<Scatter> {
    vec![
        // A tuft of blades 2–5 cm tall, 400 to a square metre on turf, for viewers 5 mm to 12 cm tall.
        Scatter::of(blades(), 400.0, &[Material::Grass], 0.005, 0.12).lean(0.3, 0.35).sway(0.15),
        // Tussocks for everyone, only on ground nearly level.
        Scatter::of(tussock(), 0.12, &[Material::Grass], 0.005, 40.0).upright(0.75),
    ]
}
```

Each kind is a mesh made with `MeshBuilder` (its foot at the origin, up +y, in metres; at most
2 048 vertices), how many to a square metre (at most 40 000), the materials it grows on, the
heights of viewer it is for (`seen_from`, `seen_to`: a blade of grass is a forest to the tiny and
only turf texture to a person, so give each size what it would see), and how much each is tipped (`lean`),
varied (`vary`), and swayed (`sway`); at most 8 kinds. A solid repeated thing someone stands on (a
stepping stone, a lily pad the tiny crosses) is not scattered: answer it in `sample`, or make it a
scene instance. Make it a scene instance when it is flat and thinner than a far voxel (a lily pad
on the water): in `sample` it is drawn smaller the coarser it is drawn, and a voxel thick it would
stand out of the water as a slab. Both ponds place a notched disc mesh, solid, scaled to each pad;
leaves give way to a raft moving through them, and bear whoever stands on them. The law "rings
agree" finds thin detail left in `sample`.

## Procedural scene (`scene()`) and runtime physics verbs (`tick()`, `interact()`)

Solid landforms, caves, arches, water, boulders, and the walkable landscape belong in `sample()`
(which drives the multi-scale SDF terrain and `reach` checks). Grass, tufts and flowers covering
the ground are scattered (above). Everything architectural, delicate, animated, or interactive
belongs in the **open procedural scene builder and sandboxed runtime plugin**:

### 1. Building custom meshes and instancing (`fn scene(&self) -> Scene`)

Nothing is restricted to fixed prefabs: `MeshBuilder` emits raw vertices & triangles, with
mathematical workshop tools so you can invent any plant, architecture, bridge, boat, creature, or
tool from scratch:

- Raw geometry: `.tint(r, g, b)` / `.clear_tint()`, `.vertex(pos, normal, mat)`, `.tri(a, b, c)`,
  `.quad(a, b, c, d)`, `.flat_tri(a, b, c, mat)`.
- Procedural workshop tools:
  - `.sweep_tube(&[(point, r)], sides, cap_ends, mat)` — curved reed stalks, branches, vines, arches, horns
  - `.ribbon(&[(center, half_width, normal_hint)], mat)` — curved grass blades, reed leaves, petals, wings, sails
  - `.lathe(origin, &[(r, y)], sides, mat)` — mushroom caps, pottery, lanterns, domes, pillars, bells
  - `.extrude(&[(x, z)], y0, y1, mat)` — custom planks, stone slabs, stairs, roofs
  - `.capsule(...)`, `.ellipsoid(...)`, `.cone(...)`, `.cuboid(...)`
- Register each reusable mesh once via `SceneBuilder`:
  - `let m = s.add_mesh(mb.build());` (up to 256 meshes, 200,000 vertices / 600,000 indices total)
  - `s.place(m, pos, rot, scale, solid)` — static GPU-batched instance (`id = 0`)
  - `s.spawn(id, m, pos, rot, scale, solid)` — dynamic instanced object (`id > 0`) that `tick` / `interact` can animate or toggle
  - `s.light(id, pos, [r, g, b], intensity, radius)` — point light (`id > 0`, up to 64 lights; `intensity` is in lumens: ~30–100 for a tiny cave glow, ~600–2500 for a person-sized lantern; `radius` is how far it reaches in metres, and counts as much for how bright it looks)
- Set `solid = true` on procedural bridges, rafts, stairs, doors, or moving platforms so players
  automatically collide with and walk on their triangles in `plateau-play`. (Keep the main terrain
  and `reach` gate geometry in `sample()` so the reachability laws see it.)

### 2. Sandboxed runtime behaviour (`tick` and `interact`)

Because `Area` holds mutable state inside the sandbox, you can bring the area to life by
implementing `fn tick(&mut self, dt: f32, now: &Now) -> Vec<Command>` and
`fn interact(&mut self, who: &PlayerState, now: &Now) -> Vec<Command>` (triggered when a player
presses `F` or right-click; `who` is the one who pressed). `now.time` is the world's time, and
`now.players` the players near (at most 8, `MOST_NEAR`, nearest first; `now.nearest()`,
`now.within(at, reach)`): many may play in one world (`0.12.0`), so a door that will not shut on
whoever stands in it looks at all of them, not only at who pressed. Both run under strict per-step
fuel limits, and a script that fails once (a panic, its fuel spent) is run no more. In a shared world
every player's machine runs them, each on its own copy, so what they do may depend on nothing but
their own state, `now` and who pressed. They return orthogonal, engine-validated `Command` verbs:

- `Command::SetTransform(instance(id, mesh, pos, rot, scale, solid))` — sway foliage, fly creatures, move platforms/rafts, open doors, swap meshes
- `Command::SetVisible(id, visible)` / `Command::SetSolid(id, solid)` — hide/reveal or toggle collision
- `Command::ApplyImpulse(dv)` — gusts of wind, updrafts, jump pads, currents (engine-clamped)
- `Command::SetLight(light(id, pos, [r, g, b], intensity, radius))` — light/snuff lanterns, fireflies (`intensity = 0.0` turns a light off)
- `Command::Say(text)` — brief poetic feedback shown on the player's HUD

**A solid that moves is the engine's to move** (`WORLD_PLAN.md`, phase P). `tick` runs on the
world's clock (60 a second, `now.time` the world's time), not the window's. A `SetTransform` of
an instance that is solid and stays solid (`solid: true` both before and after) is a request: the
engine sweeps it from where it is toward where you ask and stops it where it first meets something
(the terrain, a rock, a placed element, a wall a player built); whoever stands on it and whatever
rests on it go with it. So ask for the whole path you mean (a raft gliding from the beach to the
rock) and let the engine stop it short; never place a solid inside something on purpose. Small
motion about where it rests — bobbing, rocking within a few percent of its size — is only shown
and costs nothing. A thing that should pass through others while it moves (a door swinging) asks
`solid: false` while it swings and `solid: true` where it comes to rest. Water and leaves give way
to a moving solid (a raft glides over lily pads).

## Distances

The engine steps along a ray as far as the distance says, without looking. So:

- **A distance may be less than the true one, never more** (the law "distances never too long").
  The SDK's shapes and sums keep this: `sphere`, `cuboid`, `rounded_cuboid`, `cylinder`, `capsule`,
  `torus`, `union`, `smooth_union`, `cut`, `smooth_cut`, `intersect`, `round`, `shell`,
  `Answer::or`, `Answer::cut`, `Answer::within`, `Answer::grown`.
- **Ground as a height field** (`p.y - height(p.x, p.z)`) is too long wherever it slopes:
  multiply it by 0.7 (or less, for steep ground). The same for anything placed by its height above
  sloping ground (pebbles on it), and for roughness added with `detail` or `noise`: their slopes add
  up. Scaling a distance never moves its surface; when in doubt, scale down.
- **Water last, told apart from the ground under it** (`0.12.0`): add it with
  `solid.with_water(w)`, `w` the water's own shape as if nothing were cut out of it (below its
  level, within its reach, on into the ground under it and a voxel or more into its banks:
  `max(p.y - LEVEL, from_middle - REACH)`), after every solid it stands about (banks, stones, piers,
  lily pads). Inside, what things meet is the bed, and what is drawn the water's top, so a brook is
  drawn at its level far off; cut by hand (`Answer::new(w, Water).cut(solid.distance)`), its top
  was drawn up to a quarter of a metre low.
- **Bounds.** To skip work far from a thing, answer the distance to a box about it, but only where
  that is well away from the thing (`if bound > 0.5 { return bound }`), never right up to it.
- **Cut out a little beyond what you cut.** A pit cut down from exactly the ground's surface, or a
  door through exactly the wall's thickness, leaves a lid with nothing under it where the distance is
  nought (the law "surfaces have an inside"). Make what is cut out reach past the surface.
- **No jumps.** A distance must not jump where one case gives way to another (the garden's mortar
  groove once ended abruptly under the coping and was 17 times too long). Fade between cases.

## The same everywhere

Every machine must make the same world from the same file and seed, bit for bit, natively and in
WebAssembly. Use only `+ - * /`, `sqrt`, `floor`, comparisons, and the SDK's `min`, `max`, `abs`,
`clamp`, `mix`, `ease`, `between`, `sin`, `cos`, `atan2`, `noise`, `hash`, `Seeds`. Never `f32::min`,
`f32::max`, `f32::sin`, `powf`, `exp`, `mul_add`, or a float's bits, and never let a NaN reach an
answer. The seed is given to `Area::new(seed)`; use it for all randomness.

## Cost

Each answer is asked millions of times, and the tiny's answers most (they see the most detail). The
engine gives each answer at most 200 000 instructions' worth of fuel; the garden takes about 15 000
at its most detailed. Keep it well under that: return early far from things (with a bound), give fine
detail only where it is seen and only near the surface (the garden's pebbles only within 3 cm of the
ground), and keep `detail`'s octaves few.

## The laws, and what they say

When the file builds, it is checked, then held to these. A broken one is told to you in words with
the place and size where it broke and what to do.

| Law | Holds |
|---|---|
| Sizes agree | Seen from the larger's open air, a smaller viewer finds the same surfaces as a larger one, within a tenth of the larger's height |
| Rings agree | What each size sees about itself, the next rings of chunks it sees (made for viewers two, four and eight times its size) show too, within two of their voxels, looked at from just above the ground all over the area: nothing thin and repeated left in `sample` |
| Nothing floats far off | What the rings far off draw (voxels of 1 to 8 m, the area asked as the 20 to 160 m viewer each is for) stands on the ground or the tile's edge: nothing drawn floating that a nearer ring (voxels of 25 cm) stands on something |
| Gates are real | Each place is reached by its size, and by nobody who is never that size |
| No traps | From everywhere a body can get to, it can get back to the start, at some size |
| NaNs unseen | The same answers whatever the machine's NaNs |
| Distances never too long | No distance is longer than the way to the surface |
| Surfaces have an inside | Wherever the distance comes to nought, something is solid right by it |
| Materials go down | Below every solid surface, thin coats (grass, moss, leaf) give way to subsoil or core material (soil, mud, sand, stone, wood) |
| Borders match (when beside a neighbour) | Ground height (within 15 cm), water level (within 5 cm), and surface material are continuous along the shared edge |
| Meets the landscape (when a tile of one) | Along every edge: the ground within 1 m of the landscape's (with its paths and roads), its rivers carried at their level (within 35 cm), the sea where it is under it, its lakes at their level, its paths and roads at their height and of their stuff (within 15 cm), each bridge's deck at its road's height with the river's water under it, no other water, and the landscape's cover |

## How finished

Like the walled garden below: every shape with its own detail at each size, materials chosen with
care, ground that is not flat, each size with its own world to find, and nothing that looks like a
test. The words say what matters; make it whole and believable around them. Each size should have
something worth walking to.

## The example: the walled garden

The first area, written by hand (`areas/garden/area.rs`), keeps every law. It is appended below,
after the SDK's source and the interface.
