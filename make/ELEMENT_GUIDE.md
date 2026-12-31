# Writing a standalone Plateau element

A Plateau **element** is a single Rust file (`element.rs`) that compiles to a standalone sandboxed
`.wasm` module and can be placed onto **any** existing Plateau area at **any** player size
(`tiny` to `person`) without recompiling the base area.

## Hybrid Layer Ownership (choose the right layer!)

- **Procedural `Scene` layer (`sdf_bounds() == None`)** — use this for discrete, crafted,
  interactive, or portable objects: trees, bridges, lanterns, cottages, benches, rafts, signs,
  contraptions, flowers, arches built of timber/metal, creatures.
  - Build raw custom meshes with `MeshBuilder` (`sweep_tube`, `ribbon`, `lathe`, `extrude`,
    `capsule`, `ellipsoid`, `cone`, `cuboid`, per-vertex RGB `tint`) and place/spawn them via
    `SceneBuilder`.
  - Set `solid: true` on walkable/collidable meshes (bridge decks, trunks, stairs, roofs). Keep
    collision meshes clean and moderate in triangle count; put thin decorative trim (`rails`,
    `leaves`, `chains`) on separate `solid: false` meshes, each part of them fastened (below).
  - Use `sc.spawn(id, ...)` (`id > 0`) for parts that move, animate, sway, toggle, or should be
    interactive (`F`) or cuttable/relocatable later.
- **Carvable SDF landform layer (`sdf_bounds() == Some(ElementBounds::new(lo, hi, blend))`)** — use
  this for organic earth/rock landforms meant to blend into terrain and be sculpted or hollowed
  (hills, boulders, mossy outcrops, rocky arches, caves).
  - Return tight local `lo..hi` bounds (within `[-64, 64]`, `lo < hi`) and an optional smooth blend
    width `blend` (`0.0..=32.0`, typically `0.2..=0.6` m).
  - **Every solid surface (plus `detail` roughness) MUST stay strictly inside `lo..hi`** so the SDF
    is positive on all six faces of `lo..hi` and never clips against its bounding box!
  - Distances must be **never too long** (`|grad d| <= 1.0`, scale down by `0.7..0.85` when adding
    `detail` roughness) and every surface must have an inside.
  - An SDF landform element may *also* emit a procedural `Scene` (e.g., a lantern perched on a
    rocky mound), and **scatter** what is thin and repeated over its own surface (`fn scatter(&self)
    -> Vec<Scatter>`, as an area does, `make/GUIDE.md`: moss sprigs on its mossy shoulders, ferns):
    placed by the engine within its bounds, at the viewer's own size, gone where it is dug.

### Landforms that take away: lakes, rivers, pits (`fn opens`, `plateau:region@0.8.0` on)

An SDF element adds to what it is placed on. One that should also **take away** (a lake's basin, a
river's channel, a pit, a cutting through a hill) says what space it opens:

```rust
fn opens(&self, p: Point, _view: &View) -> Option<f32> {
    Some(self.basin(p)) // how far `p` is from the space it opens, negative inside; never too long
}
```

- The engine carves that space out of the ground and everything made before it, smoothly by the
  element's `blend`, its walls left of what they were (soil, then stone, as the ground's strata
  say); then adds what `sample` answers, **not** blended: the water in the space it opened, a
  ring of sand at the water's edge. Answer the water as an area does, last, its own shape told
  apart from the sand under it (`Answer::new(sand, Material::Sand).with_water(water)`, `0.12.0`):
  below its level, out a metre past your rim into your sand (what you open is rounded there, and no
  air is to stand between), and down into what your sand coats, no farther
  (`max(max(outside_rim - 1.0, p.y - level), opened - SAND_DEEP)`), so it never stands in the air or
  inside the ground under your sand.
- Above its water, open the banks back at a slope (one in two: a cone,
  `(outside_rim - 2.0 * p.y) / 5f32.sqrt()`), cut off a little below the water (half the depth:
  the crease where it is cut then lies inside what it opens) and up to `bank` metres, so where the
  ground stands higher than the water the bank is a slope, not a wall. Take `bank` from the params:
  the engine measures how high the ground about it stands (`features::bank_to_ground`).
- **Keep every distance exact or a true lower bound.** A loose bound (a scaled ellipsoid, an
  approximated ellipse) breaks "surfaces have an inside" or "never too long"; a sharp edge or
  crease reads short beside it; a shape open upwards (a channel's column) reads short in the air
  above it unless something caps it there. Use an exact rim (a stadium: a segment's distance less a
  radius), round joins with `smooth_union`, and give water a lid (below its level, near it).
- **A level that changes along a course must be one continuous level**, not each stretch's own
  (the water dips in a ring about each joint). `plateau_sdk::Channel` (what `elements/river` and
  the landscape's rivers are carved with) takes the lowest of each stretch's level raised by a
  slope for each metre it is farther than the nearest: continuous, and its steepness known, so its
  distance can be divided by it. A channel along a course of your own: `Channel::along(width,
  depth, bank, course)`, then `nearest(p)` (or `at(p)`, cheaper, bounded outside its box) for
  what it opens, its water and its sand.
- Keep the sand at the water's edge **within 2 m across** of the water (`SAND_WIDE`): the engine
  measures the ground that far out (`features::SHORE`), and sand reaching farther stands above
  grass that dips there.
- The engine places a lake with its origin at the water's surface, below the lowest the ground is
  about its rim (`World::lake_at`, params `[rx, rz, depth, bank]`), and a river along a course
  measured from the ground, each point no higher than the one before and flowing downhill
  (`World::river_along`, params `[width, depth, bank, x, y, z, ...]`, up to 20 points within 63 m of
  its origin). Any element that opens, laid by hand too, is placed by `World::lay_open`, which finds its rim from
  its own `opens`, and gives a lake's or a river's params their `bank`. See `elements/lake` and `elements/river`.
- Answer `Some` at every point or `None` at every point, whatever the params.
- What it opens must be within its bounds, as everything it answers is.

## What is fastened to what (`plateau:region@0.17.0` on; required)

Players saw, carve, fell and carry what you make, and only you know what of it hangs on what. The
solids that do not move are your element's **body** and say nothing. **Every mesh that is not solid,
and every solid your script moves, says where it is fastened**: begin each part of it with one call,
at a point *inside* the solid it sits on (a law checks that it is), then build the part.

```rust
let mut leaves = MeshBuilder::new();
for b in &boughs {
    leaves.stiff(b.tip); // a cluster of leaves: goes with the wood that keeps `tip`
    leaves.ellipsoid(b.tip, point(0.4, 0.3, 0.4), 8, 6, Material::Leaf);
    leaves.hanging(b.low); // a strand, built pointing down (-y) from there
    leaves.ribbon(&[(b.low, 0.01, along), (b.low - point(0.0, 0.6, 0.0), 0.004, along)], Material::Leaf);
}
let mut leaf = MeshBuilder::new();
leaf.moving(point(0.0, 1.0, 0.0)); // a door's leaf: one part, at its hinge, spawned solid with id 1
leaf.cuboid(point(0.5, 1.0, 0.0), point(0.5, 1.0, 0.04), Material::Wood);
let mut knob = MeshBuilder::new();
knob.moving(point(0.0, 1.0, 0.0)).on(1); // moved by your script with the leaf, fastened to it
```

- `stiff(at)`: moss, trim, stones, clusters of leaves. `hanging(at)`: strands, tassels, a rope's loose
  end; the engine lets it hang straight down however the element lies or is carried, and lies it along
  the ground. `moving(at)`: what `SetTransform` moves, the whole mesh as one part.
- `.on(id)`: fastened to the moving solid of that id instead of the body.
- A part goes **whole** with the piece that keeps its point, and is gone if the point is carved away.
  So make many small parts, each at its own twig: not one mesh of leaves fastened at the trunk.
- A moving solid is carved on its own and goes on moving, its hole with it.
- Put a part's point well inside the wood (a tube's middle line, a bough's end drawn back by its
  radius), not on its skin.
- A mesh you place many times (one leaf, `place`d on every twig) says it once, in its own frame: the
  point is asked where each instance puts it.

## Coordinate System & Multi-Scale Design

- Author in **element-local metres** centered around `(0.0, 0.0, 0.0)` with the base resting at
  `y = 0.0` (sink foundations/roots/ramps slightly below `y = 0.0`, e.g. down to `-0.20`, so the
  element seats cleanly on sloped or uneven terrain without floating!).
- Write at natural **person scale** (e.g. a lantern ~2.2 m tall, a bridge ~4.5 m long, a tree ~5 m
  tall, a hill ~4–6 m wide). The engine automatically scales, rotates (`yaw`), and translates your
  element when placed by a tiny player (`0.01x`) or a person (`1.0x`).
- In `tick(dt, player)` and `interact(player)`, `player` (`feet`, `eye`, `look`, `velocity`, `aim`,
  `size`, `target`) is **already transformed into your element's local coordinates**, and any
  `SetTransform`, `SetLight`, or `ApplyImpulse` commands you emit are automatically transformed back
  into world space and scoped to your element alone.

## Determinism & Sandbox Rules

- Use **only** `plateau_sdk` math (`sin`, `cos`, `atan2`, `min`, `max`, `abs`, `clamp`, `mix`,
  `noise`, `detail`, `Seeds`, `Quat`). Never call `f32::sin`, `f32::min`, `f32::max`, `f32::clamp`,
  `powf`, `exp`, or `to_bits`.
- Zero host capabilities except `seed` (passed to `Element::new(seed)`). Use `Seeds::of(seed, k)`
  for subtle organic variation between placements.
- Stay well within engine caps (`<= 256` meshes, `<= 200_000` vertices, `<= 600_000` indices,
  `<= 16_384` instances, `<= 64` lights, `<= 256` commands per tick).

## Fitting a measured site (when a site is given)

When authoring for a measured site (`plateau make-element "<words>" --site FILE.site` or `--at X,Y,Z`),
every measurement in the prompt is already converted into your element's **local metres** so the
measuring player is **1.7 m tall** in your coordinate system (`+X` right, `+Y` up, `+Z` facing out
toward whoever approaches). The engine scales, rotates, and translates your element into the world
via `site.frame`.

### Params: one element for every site like it

The numbers in the prompt are also given to your element when it runs, as `params()` (call it once,
in `new`). Write the element from them, not from numbers copied out of the prompt. Then the same
element fits every site like the one it was made for: any opening, of any shape and size. It is
given them once, when it is placed: an opening dug wider later leaves the element as it is.

`params()` is empty when the element is placed for no site. Then make a sensible default, such as
the shape the prompt describes. Read each number with `param(&p, index, default)`. Lengths are in
local metres, like the prompt's:

| Index | Param |
|---|---|
| 0 | 1 if there is an opening, else 0 (and every number after it is 0) |
| 1, 2 | the opening's width and height |
| 3 | how high its middle is above the sill; the radii below are measured from `(0, this, 0)` |
| 4 | how deep it goes along `-Z` |
| 5 | 1 if it goes on through, open behind |
| 6 | the least wall beyond the outline at the rim |
| 7 | roundness: 1 for a circle, less the less round it is |
| 8 | headroom: how far it is from floor to ceiling inside |
| 9 | 1 if a 1.7 m tall body walks in through it |
| 10 to 57 | 48 distances from the middle to the outline, in the rim's plane. The `k`th is at the angle `a = k / 48` of a turn, anticlockwise from straight right, so its point is `(r cos a, middle + r sin a, 0)`. Together they are the same outline as `OPENING` |
| 58 to 61 | room to swing, in radians: how far a leaf that fills the opening turns before it meets the wall or the ground. Hung at its left edge (seen from outside) inwards and outwards, then hung at its right edge inwards and outwards |

For example, `elements/hobbit-door/element.rs` (below) builds its frame, leaf and trim along these
48 radii.

### Fitting an opening

When the site has a measured cavity/opening (such as a carved cave, tunnel, or hollowed tree trunk):

- **Use procedural `Scene` meshes (`sdf_bounds() == None`)** — never an SDF landform that would fill
  the carved opening back in.
- **Origin & rim plane**: `(0, 0, 0)` lies on the opening's sill (bottom-center) in the rim plane
  `z = 0`. The surrounding wall lies at `z <= 0`; open air outside is `z > 0`.
- **Static solid frame (`id = 0`, `solid = true`)**: trace the opening's outline (from the params'
  radii; `const OPENING: [(f32, f32); 48]` in the prompt is the same outline) around the rim in `z = 0` (spanning slightly in and out, e.g. `z = -0.20..0.12`). Its outer
  edge MUST overlap into the surrounding wall by **1% to 35%** of the opening's mean radius (aim for
  **6% to 12%**) all the way around, with no floating gaps and without burying the inner edge inside
  the wall. The floor edge may be left to a sill or the bottom of a door leaf (within 5% of mean radius).
- **Non-solid decorative trim (`solid = false`)**: keep surround stones, molding, iron straps, hinges,
  handles, and small ornaments on separate `solid = false` meshes so collision stays clean.
- **Movable doors, shutters, and gates (if a leaf fills the opening)**:
  - Spawn the solid leaf with `id > 0` (`solid = true`), overlapping slightly past the frame's inner
    edge so no light or sightlines leak around the rim when shut (at most 3% keyhole opening in the
    interior, zero gaps beside the rim).
  - On `interact(player)` (`F` with crosshair aimed at the leaf or standing before it), animate the
    leaf open within **4 seconds** (`solid = false` while it swings, so it never shoves the player).
    It swings away from whoever opens it if there is room on that side, else to the other (params 58
    to 61), and with room on neither, away from them through the soil: it never just stays shut. If
    the bare opening is walkable, the open doorway MUST leave clear walkable passage for a `1.7 m`
    tall (`0.51 m` wide) body. Pressing `F` again must shut it tightly again.

### Fitting open ground, slopes, and shorelines

When the site has no opening (a slope, clearing, cliff edge, or pond shore):

- Use the provided `7×7` local ground height grid (in local `y`) to seat foundations, posts, walls,
  or ramps into the terrain in every dry quarter of your element's footprint so nothing floats or is
  buried. Over water (docks, piers, bridges), structures may extend out above the surface cleanly.

## Seats, controls, and what a character can work (optional)

An element may say, as data, what it offers a character (`plateau:region@0.4.0` on): seats to sit in
and controls to work. The engine matches a character to them (its height and weight, its reach)
and refuses with a reason (a tiny is told a person's bench is for 1 to 2.2 m). Nothing is called
between modules: while a character works a control, the engine calls your `control` each step with
its inputs, and does what your commands ask, clamped.

```rust
fn affordances(&self) -> Affordances {
    Affordances {
        // name, the seat's top (element metres), which way the one sitting faces (radians about +y
        // from -z), heights it fits (m), heaviest (kg).
        seats: vec![Seat::new("rower's thwart", point(0.0, 0.47, -0.25), PI, 1.0, 2.4, 160.0)],
        // Worked from seat 0 (or `Control::standing(name, at, reach, shortest, tallest, ..)` for a
        // handle), with named axes (-1 to 1, at most 4) and buttons (at most 8).
        controls: vec![Control::from_seat("oars", 0, point(0.0, 0.6, -0.25), 1.0, 2.4, &["row", "steer"], &[])],
        climbs: Vec::new(),
    }
}

fn control(&mut self, inputs: &Inputs, player: &PlayerState, time: f32) -> Vec<Command> {
    // `Propel((forward, turn))` asks the engine to move the whole element in its own frame (metres
    // a second along -z, radians a second): afloat as water lets it, over the ground as a shove;
    // stopped at what it meets, carrying who sits in it or holds its handle. `Jolt((seat, impulse))`
    // tells whoever sits in a seat what befalls them: they hold on or are thrown out as their grip
    // lets them. Animate your own parts (oars, wheels) with `SetTransform` of dynamic instances.
    vec![Command::Propel((2.8 * inputs.axis(0), 1.6 * inputs.axis(1)))]
}
```

At most 8 seats and 8 controls; every number finite and in range; a control's seat one you offer.
A piece cut from an element offers nothing (half a bench is no bench).

### Holds to climb by (`plateau:region@0.14.0` on)

A rope, a ladder or a trunk can offer a hold: a straight run from a low point up to a high one,
in your element's metres, for characters of the heights you name. A body whose axis comes within
`reach` of the run climbs it at its walking pace while it presses toward the run and against
something solid, whatever its own grip. The hold lends no grip to a wall beside it: a tiny pressed
into stone with the rope at its side climbs no higher than its own grip lets it. While it holds on
it slides down no faster than it walks. The hold goes wherever the element
goes and is gone while it is carried or once it is cut apart.

```rust
// name, low end, high end, reach (m), shortest and tallest (m, at least 0.0085).
climbs: vec![Climb::new("rope", point(0.0, 0.004, 0.0), point(0.0, 0.195, 0.0), 0.01, 0.0085, 0.1)],
```

The high end must be above the low end, the run at most 16 m long, the reach above 0 and at most
1 m, and at most 8 climbs an element. Make the solid you climb reach the place you climb to: the
[hanging rope](../elements/hanging-rope/element.rs) ends level with the deck it hooks over, so a
tiny at the top steps across onto it. Size it for the bodies it can bear: that rope is for the
tiny only, and a person standing beside it finds no hold.

## Tools, sockets, shafts and engines: `gear` (`plateau:region@0.17.0` on; optional)

A thing says what of it is held, what works, what wears, what is fitted in it and what drives it; the
engine does the holding, the digging, the wearing and the driving, with whatever anyone else made that
says the same. Leave `gear` out of anything that is only to be looked at or carried.

```rust
const FITS: &str = "tool-head/1";
fn gear(&self) -> Gear {
    let (up, on, back) = (point(0.0, 1.0, 0.0), point(0.0, 0.0, -1.0), point(0.0, 0.0, 1.0));
    if self.blade { // params()[0] is 1: the blade alone, its tang at the origin
        return Gear {
            wears: vec![Wear::new(2, "blade", 60_000)],
            edges: vec![ToolEdge::new(1, "blade", Deed::Dig, point(0.0, 0.026, -0.285), 30, 2)],
            plugs: vec![Plug::new(1, FITS, point(0.0, 0.026, 0.0), back, up, 0.034)],
            ..Gear::default()
        };
    }
    Gear {
        grips: vec![Grip::new(1, "handle", point(0.0, 0.026, -0.10), on, point(1.0, 0.0, 0.0), 0.034)],
        wears: vec![Wear::new(1, "handle", 200_000)],
        sockets: vec![Socket::new(1, "socket", FITS, point(0.0, 0.026, -0.52), on, up, 0.034, 3.0).filled(1.0)],
        ..Gear::default()
    }
}
```

- **Ids are not 0, each once among its own sort, and kept from one version to the next.** By them a
  player's hold, the wear and what is fitted are still there after an upgrade; a version that drops one
  that is in use is refused where it would lose it.
- **`Grip`**: where a hand closes, which way the handle runs out of the thumb side, which way its front
  looks, how thick it is. A person's hand closes about 4.5 cm and holds 5 kg by a grip; a thing with
  no grip is carried and works nothing.
- **`ToolEdge`**: `Deed::Dig` (soil, grass, sand, mud, moss), `Pick` (stone too), `Saw` (wood), `Kindle`
  (sets fire to what burns), `Douse` (puts a fire out). It lies on a solid of the element's hard
  enough for it. `rest` is the ticks one stroke takes, 15 to 600. A shovel digs only where a design
  of its holder's has something to dig.
- **`Wear`**: `lasts` in ticks of work in what is as soft as earth; harder things wear it as much
  faster, and the engine holds it to what its material bears. One no edge wears, a handle, is worn by
  every stroke.
- **`Socket` and `Plug`** fit when `takes` is `fits`, letter for letter, and the widths agree. What is
  fitted is one thing with its host until it is taken off: carried, driven, burnt and weighed as it.
  `.filled(p)` puts one of this same module in from the start, made with `p` as its first param.
  `.drives(&[..])` names the parts an engine there turns: they have no other motor, so without it the
  car rolls and does not drive.
- **`Engine { watts, holds, starts }`**, in kilojoules: wood gives 16 MJ a kilogram, and players put it
  in by hand. **`WaterWheel`** gives what the stream it hangs in gives it: none in still water.
- **`Shaft::giving` and `Shaft::taking`** are coupled when their ends stand in one line within a hand of
  one another, whoever made either. **`Mill`** saws whatever wood lies on its bed into pieces and
  makes dust; give it the shaft it is driven by.

See [the shovel](../elements/shovel/element.rs), [the motor car](../elements/motor-car/element.rs),
[the water wheel](../elements/water-wheel/element.rs), [the saw bench](../elements/saw-bench/element.rs) and
[the torch](../elements/torch/element.rs).

### Fire

You do nothing for a thing to burn: what is of wood, leaves, grass or moss does, whoever made it, the
sooner the thinner it is, and never while it is wet. It is lighter as it burns and gone when it is burnt.
A flame that is only drawn (a lamp's) sets nothing alight.

## What moves it: parts (optional; vehicles, boats, aircraft)

An element that moves under its own power says what it is made of (`plateau:region@0.5.0`,
`fn parts`), and the engine makes it a body it steps: gravity, what it touches, what it is in
(buoyancy, drag), and what each part does in its own medium. No rule is written about cars or
boats; never fake motion with `SetTransform` of the whole thing. What each part does:

- `Part::wheel(hub, radius)` (`.steers(radians)`, `.brakes()`): pushes only where it touches solid
  ground, as far as that ground's grip allows (no wheel climbs a wall, none pushes on water).
- `Part::hull(middle, half_extents)`: a closed volume; water floats it as much as it displaces.
  Without a hull, only the solid of your meshes displaces (a wooden car with an iron motor sinks).
  What its walls and floor enclose stays dry, however it tips: give it a floor, sides and both ends
  of solid mesh about the middle of the box.
- `Part::paddle(blade, area)`: pushed by whoever works the element, as strong as they are; much in
  water, next to nothing in air. `Part::propeller(at, axis, radius)` and `Part::rotor(at, axis,
  radius)` push as hard as the medium's density lets them (a small water propeller barely pushes
  in air). `Part::jet(at, axis)`: only where it breathes (air, cloud). The disc a propeller or a
  rotor sweeps is solid to what is about it (ground, walls, boughs; not water, cloud or leaves):
  hold it clear of the ground it stands on. An oar is what your script turns nearest its paddle,
  an instance of its own with its oarlock as its origin: with something in its way it is shown
  lifted or swung about that.
- `Part::wing(at, up, span, chord)` lifts only moving through air (or cloud; a hydrofoil in water);
  `.steers` turns its flap (aileron, elevator, rudder: a fin's `up` is across). Tilt `up` back a
  little for incidence (a rudder is a fin in the water: a wing whose `up` is across). `Part::sail(at,
  area)` is pushed by the rule book's wind, along its normal (`.axis`), trimmed by `.steers`.
- `Part::leg(hip, reach)`: a foot `reach` below its hip that pushes along the ground as it is
  driven and holds where it is not (it does not roll); a motor's legs walk (the strider).
- `Part::motor(at, watts, kg, &[parts it drives])`: its power is shared among the parts it drives
  that are asked to work. `.mass(kg)` on any part adds weight where it is.
- A driven part no motor drives (a handcart's wheels, oars) is worked by whoever works the element,
  with their own strength; worked at a handle on foot, it goes no faster than they walk, and they
  walk with it. Who sits in it weighs where their seat is (a boat sits low by the stern with
  someone in the stern thwart).

Your `control` works them with `drive(part, throttle, steer, brake)` (throttle -1 to 1, steer -1
to 1 of its `steers`, brake 0 to 1); a part keeps what it was asked until asked again, and with no
one working the element, nothing is driven and what brakes is braked. `Propel` is not heeded for an
element with parts. The engine keeps it out of every solid. Keep wings thin and light (fabric is
`Material::Leaf`), its mass where it truly is (the engine finds your meshes' centre of mass), and its
wheels' hubs a radius above `y = 0`.

```rust
fn parts(&self) -> Vec<Part> {
    vec![
        Part::wheel(point(-0.8, 0.34, -1.05), 0.34).steers(0.5).brakes(),
        Part::wheel(point(0.8, 0.34, -1.05), 0.34).steers(0.5).brakes(),
        Part::wheel(point(-0.8, 0.34, 1.05), 0.34).brakes(),
        Part::wheel(point(0.8, 0.34, 1.05), 0.34).brakes(),
        Part::motor(point(0.0, 0.55, -1.05), 18_000.0, 260.0, &[2, 3]),
    ]
}

fn control(&mut self, inputs: &Inputs, _player: &PlayerState, _time: f32) -> Vec<Command> {
    let (go, steer) = (inputs.axis(0), inputs.axis(1));
    vec![drive(2, go, 0.0, 0.0), drive(3, go, 0.0, 0.0), drive(0, 0.0, steer, 0.0), drive(1, 0.0, steer, 0.0)]
}
```

At most 32 parts; every number finite and in range; only a motor has power, and drives only
wheels, paddles, propellers, rotors, legs and jets. A cloud is a landform of `Material::Cloud`
(`Material::Mist` for a thinner one): not solid, it slows what flies through it. A control's first
button is held with Shift in the window: make it a brake.

Nothing holds it upright or level for you: a body on rotors, or on two wheels, keeps its balance as
its own `control` keeps it. Which way is up, in your own frame, is your rider's `eye - feet`, and how fast it turns is
`worker.spin` (radians a second about each of your own axes, `y` a turn left, `0.12.0`): the
quadcopter levels itself by both, working the rotors on its low side harder, and stops a turn let
go of by working against `spin.y`. Make what it lands or
stands on broad (a flat skid, not a thin rod).

While someone works it, your `control` is called again with what they hold each time the world's
clock steps it (keys held or not: a stick is held, not pressed), so a controller in it runs all the
time; measure time by the `time` it is given (`control(inputs, worker, time)`), which may not have
moved since the last call (then change nothing that counts time). Keys are -1, 0 or 1: give a vehicle that must hold a level (a rotor's
lift) a lever that stays where it is left (W and S move it), not a throttle that drops when let go.
A rotor's axis turns nothing about itself: to turn a body on rotors, lean each diagonal pair a
little round its middle the other way (`Part::rotor(at, axis, radius)` with a tilted axis) and work
one pair harder. You are told which way is up, not how fast you turn: a turn let go goes on unless
your control turns it back (the quadcopter turns back for a share of as long as it was turned).
Steer the way the window's keys mean: A is left (axis 1 above nought), the up arrow pushes a stick
(axis 2 below nought: nose down).

## What it can be tied to: relations it declares (optional; ropes, wires, chains)

An element may declare kinds of relation (`plateau:region@0.6.0` on, `fn declares`): what it can be
tied, fixed or joined to, as properties the engine keeps, never code. Each is named bare
(`tether`); the engine puts your module's name before it (`rope/tether`). The engine's own kinds
(`rests_on`, `derived_from`, `owned_by`, `attached_to`, `fills`, `seated_in`, `works`, ...) are
the engine's alone: declaring one refuses your module.

```rust
fn declares(&self) -> Vec<RelationKind> {
    vec![RelationKind::new("tether", ends::ELEMENT, ends::ELEMENT | ends::OBJECT)
        .cardinality(Cardinality::OnePerFrom) // one thing to a rope
        .moves_with()                          // it goes where what it is tied to is moved
        .stays_moved()]                        // carried off or fallen, it stays tied
}
```

- **Ends** (`ends::ELEMENT`, `OBJECT` (an area's own solid, the pond's raft), `CHARACTER`,
  `TERRAIN`): what each end may be.
- **Cardinality**: `Many`, `OnePerFrom`, `OnePerTo` (a lantern powered by one crank), `OneToOne`.
- `.holds_up()`: the `from` (an element) is held up by its `to`, as if attached to it.
- `.moves_with()`: the `from` (an element, loose or afloat) goes with its `to` wherever the world
  moves it (rowed, pushed, driven), swept as anything moved is.
- `.acyclic()`: no chain of it leads back where it began.
- `.on_cut(OnCut::Ends | Each | Anchor)`: cut apart, an end's relation ends, each piece keeps it
  (`Each`, only for `Many`), or the piece holding its anchor keeps it (`Anchor`: the player fixes
  it where they aim, in each element's own frame; a crank's socket).
- `.stays_removed()`, `.stays_moved()`: when an end is taken away (kept as history) or carried off
  or falls; else it ends.
- `.values(n)`: each relation of it carries `n` numbers (at most 4).
- `.length()` (`0.7.0` on): its first number is the tie's length in metres: what `moves_with` goes
  with its `to` only once farther from it than that, drawn back to it (a sled's lead, a towed
  raft); without it, a tie is rigid. Only a kind of some length may move with a character (`to`
  may be `ends::CHARACTER`): who holds it draws it after them, over the ground.

Players tie (`3` in the window: aim at one, then at the other or the ground) and untie
(`Shift+3`); the engine checks each against your declaration and caps (16 a thing, 4 096 a
world), logs it, undoes it, saves it. Read what you are in, as it is now, with `relations()` in
`tick`, `interact` or `control`: each `Relation` has its `kind` (`r.is("powers")`), whether you are
its `from` (`outgoing`), the `other` end (`terrain`, `7`, `@name`, `obj:0:100`) and its `values`.
A lantern burns brighter while `relations().iter().any(|r| r.is("powers") && !r.outgoing)`.
At most 8 kinds a module.

An element may write its own relations (`0.7.0` on), of its own module's kinds only, itself one
end: `relate("lead", "@", &[1.6])` from `tick` or `interact` (`@` is the player whose interact or
tick it is; any other end as `relations()` names it), and `unrelate("lead", "@name")`. The engine
checks it as that player's tie (whoever may carry it may tie it) and writes it as theirs, logged and
undone; refused, the player is told why. In `control` it is not done. The sled takes its own lead:

```rust
fn interact(&mut self, p: &PlayerState, _now: &Now) -> Vec<Command> {
    match relations().into_iter().find(|r| r.is("lead") && r.outgoing) {
        Some(r) if r.other.starts_with('@') => vec![unrelate("lead", &r.other)],
        Some(_) => Vec::new(),
        None => vec![relate("lead", "@", &[1.6])],
    }
}
```

A world's rule book may let a declared kind joining an element to a character count as owning it
(`grant world/lent_to`): who it is lent to may then cut, carry and tie it where only its owner may.

## Skeleton

```rust
use plateau_sdk::*;

struct MyElement {
    seed: u64,
    active: bool,
}

impl Element for MyElement {
    fn new(seed: u64) -> Self {
        MyElement { seed, active: false }
    }

    fn name(&self) -> &str {
        "My Element"
    }

    fn scene(&self) -> Scene {
        let mut m = MeshBuilder::new();
        m.cuboid(point(0.0, 0.5, 0.0), point(0.5, 0.5, 0.5), Material::Wood);
        let mut sc = SceneBuilder::new();
        let mesh = sc.add_mesh(m.build());
        sc.spawn(1, mesh, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.build()
    }

    fn interact(&mut self, p: &PlayerState, _now: &Now) -> Vec<Command> {
        if p.target == 1 {
            self.active = !self.active;
            return vec![Command::Say("Activated!".into())];
        }
        Vec::new()
    }
}

element!(MyElement);
```

## Durable state and wakes (I1)

See [the acorn](../elements/seed/element.rs) for a complete state-only element.
Return `Some(self)` from `Element::lifecycle` and implement `life::Lifecycle`.
The first declared form is the default starting form. Give each form and parameter a
unique nonzero ID within its kind. Missing trailing parameters take their
declared defaults. The world supplies the same values when rebuilding the scene.

Each callback starts in a fresh guest. Keep the facts needed for the next event
in at most 4096 bytes. Check the version, exact length and values in
`validate_life`. For one integer, use `counter` and `read_counter`. Use
`now.tick` for time at 60 ticks per second. A wake is an absolute tick strictly
after this one. Return `None` to sleep indefinitely. Reload validates the record
and restores the deadline without calling `initial`.

For timer-only behaviour use a fixed `scene`, no subscriptions, zero spend and no
commands. The world discards the guest after building the scene. Both this
path and the switched light below require no births,
`stocked: 0` and `revise_body: false`. For ordinary scripts using `tick`, `interact` or
`control`, leave `lifecycle` at its default.

If a wake traps or the world refuses the proposal, the host keeps the last
committed state and tries again after 60 ticks. A second failure stops the
timer. The placement owner can aim at it and press `0` for one more attempt.
The retry checks for a pending immersion change before delivering an
ordinary `Cause::Wake`. Use `now.tick - now.last_commit`
to account for the full interval, including delays.

### Reading water

The [water gauge](../elements/water-gauge/element.rs) stores a bit for each
submerged mark. Aim at it and press `Shift+I` to read its form (`dry`, `wet`
or `incomplete`) and the tick of the reading. Its next wake takes a fresh
reading even if someone moved the gauge or changed the ground.

Declare `Probe { id, at, need: Fact::Wet, required }` in each form that
needs a reading. Use unique nonzero IDs per form and local coordinates in
metres. Keep each offset within 4 m of the origin both before and after
placement scaling. The host samples the starting form for `initial` and the
current form for `respond`. A probe alone schedules no events.

Each form can declare up to 32 probes. The host keeps all required probes
(at most 16), then the lowest optional IDs up to 16 readings in total.
`now.samples` arrives in increasing ID order. Match by ID. A point inside
water gives `Some(true)`, a dry point gives `Some(false)` and an unavailable
optional point gives `None`. Check `now.incomplete` for missing or omitted
readings. An unavailable required point refuses placement or the current
event. A form can also request `Fact::Occupied` at a point under the same
limits. It sees solid terrain, area solids, other placements and players.
Scene and player bounds are conservative, so a clear point can flag as
occupied near an irregular shape. An immersion subscription still requires
one wet probe alone.

### Season, light, warmth, damp and kin

These are measured, and only as the element wakes: `sample.reading` holds the number and
`sample.value` is `None`.

| `need` | what `reading` is |
|---|---|
| `Fact::Season` | how much of the year is gone, 0 to 1, from the first day of spring: summer begins at 0.25. A year is four hours of play unless the world says otherwise. |
| `Fact::Light` | how much of the open sky is seen from the point, 0 to 1 |
| `Fact::Warmth` | degrees: about 22 in high summer and -2 in the depth of winter at the height of nought, less higher up, more by a fire |
| `Fact::Damp` | 1 at water, 0 four metres from any |
| `Fact::Kin` | how many others from the same module live within eight metres |

Every hour of the day is alike: there is no night. Nothing tells you when one changes, so wake now and
then to look, as seldom as what you do with it lets you: a plant once a minute is plenty.

### Young of its own

A living element may ask for others of its own module: `births: vec![Birth { form_id, at, stock }]`, at
most four a wake, `at` in its own metres and within 24 m of it. Each falls straight down from there and
is born where it comes to lie if that is ground, it has room, its parent's owner might plant it there and
the tile takes more. `form_id` is the form it begins in, and it gets the parent's own parameters but for `body
revision`, which is that form's.

`Definition.stocked` is how many may ever come of one put down by hand, whatever comes of its young: each
birth takes one out of `now.stock`, and `stock` of it on top for young of its own. Share it out and stop
waking when it is empty. A birth the world refuses is not lost: what it took is back in `now.stock` at
the next wake. `stocked: 0` for whatever has none, which is nearly everything.

A world of one player lets 64 to a tile live of what brings up young; a shared one lets none be born
until its rule book says how many (`births 12`). Do not count on it. See
[the foxglove](../elements/foxglove/element.rs): it flowers where it is light and warm, and casts seed only
where another stands near.

### Growing a rooted element (I2 trial)

The [growing oak](../elements/growing-oak/element.rs) has three forms. Try
the [garden at tick 60](../engine/tests/corpus/smart/growing-oak-60.plateau).
The sapling at (20, 0.07, 24) has one wet second left to grow. The acorn
three metres east needs water. The mature oak six metres east has no timer.
Aim at each with `Shift+I` to read its stage, the tick that stage began,
its age and its next wake. The host keeps both ticks, so a module needs no
state of its own to know them.

For this trial, declare a first parameter named exactly `body revision`,
with default and low 0 and high one less than the number of forms. The
integer is the form's position in declaration order. Form IDs remain
author-defined. The oak starts at 0 by default, or at 2 for a static
mature tree. The host passes the selected form to `initial` and its index
in `now.revision`. Only wakes can advance these bodies.

A staged body must also declare its `mature` size, and nothing else may:
`Some(MatureSize { lo, hi })`, a box in its own metres around its origin,
before the placement's scale and turn. Every form's whole shape must fit
inside it, solid or not: roots, trunk, leaves and other scenery. Declare
the largest any seed can grow. The oak asks for (-1.56, -0.2, -1.53) to
(1.56, 3.7, 1.53), its crown's widest leaves and its top.

At planting the host fixes the placement's room. It is that box as placed,
cut to the engine's 4 m and the world's `growth-room` (in centimetres)
along every axis, in world metres from the planting point. The room never
moves as the body grows, and a rule changed later leaves it as it was. A
planting whose first form leaves its room is refused. A growth step that
would leave it is refused, and the body stops growing at once with no
retry. So is one that would make what is solid of it longer than 4 m from end
to end, roots and all. Its owner is told why and by which limit, for example
*Growing oak would grow to 3.7 m. Its room here is 3.69 m, as far as this
world lets a thing grow.* Players can still climb, cut or remove
it. The owner may ask for a retry, which runs the same check.

A player sees that room before planting, as a box about the ghost, with how
tall, wide and deep the body may grow and what limits each. Your module need
not stop by itself, but a body that ends in a form with no wake costs nothing
once it is grown. `plateau gallery leave made/elements/NAME --minutes 60` leaves
four copies alone in puddles for an hour of the world's clock and says what
they came to, and `report.md` says it of ten minutes.

An owner, of the body or of the land it stands on, can **pause** anything with a
life (`Shift+0`). Nothing wakes it then and its time stands still: let go on, it
has as long to its next wake as it had left, and `now.tick - now.last_commit`
does not count the pause. Keep times in your state as how long is left, never as
the tick something is due, which a pause does not move.

On a growth step, request the next form and set `revise_body` to true.
The host validates the next state with the incremented parameter and calls
`describe_body` in a fresh guest. Return exactly the shape that `scene`
builds for that seed and parameter. Only the anchor list may also be populated.
Keep every previous solid instance and its mesh unchanged, in order, and
append at least one new solid. Decorative foliage can change freely, until the
body is sawn. A cut is kept against the instances there were when the body next
grows: it trims whatever stands in one of those places of the list, new wood too.
So a stump that sprouts keeps every instance it had, its leaves included (the cut
has already taken them off), and adds the new wood and leaves after them all.
A trunk stands in the ground: begin it at least half as deep under `y = 0` as it is
wide to one side, or 18 cm (the oak's, 17 cm to each side, at -0.19), at every stage, or on a
slope its underside shows and nobody small meets its wood; `check-element` asks that
(`foot in the ground`). New wood may grow into the solid ground under the body, never
into a tunnel there, into ground beside or above it, or into anyone or anything else.
Use static instances, no lights, switches, parts, seats, controls or commands. Holds to climb by are allowed: give each one's two anchors in
`climb_anchors`, in the same order as `offers.climbs`, with its low and
high ends exactly at those anchors (a trunk's low end at its foot in the ground, to be
taken from downhill too), and offer the same holds from
`affordances` for the same parameters. The trial permits 24,576 indices across instances, a 4 m solid
span and 2,048 terrain probes per revision.

The host checks the full solid bounds even when the guest's own point
is clear, and the whole shape against its room first. It tests the added solids against the edited ground
(a box about each mesh, then, if that is not clear, about each piece of it that hangs together), checks
placement rights, routes and stakes, and refuses growth on cut,
carried or locked objects, during unsettled work or where materials
are metered. A carved body grows with its edits kept: a notch or a
removed bough stays as it was cut. A refusal keeps the old shape, parameters and state. The
ordinary wake retry policy applies.

#### Supporting a platform and what rides it

A staged body can offer up to 64 anchors. Give each a unique, nonzero
`u16` ID, a local point on the surface of its solid geometry (a vertex
such as a tube's cap centre is exact) and `part_id: None`. Keep the
same ID when the support moves. The oak's anchor 7 sits on a flat tip
18.75 cm above its base as a sapling and 1.125 m up at maturity. The
lower tip survives as a step. Anchor 1 is the root's top cap and
anchor 2 the bough's first cap, where it leaves the trunk: the trunk
is a hold for the tiny between them, which rises with the fork. An
anchor that ends a hold is no place to mount anything, so the oak
offers only anchor 7 to snap or tie a deck to.

The [branch platform](../elements/branch-platform/element.rs) has its origin
on the underside of its middle bearer. Its optional first parameter extends
a pair of approach planks by up to 1 m each. This keeps the deck balanced
while testing a plot edge beyond the crown. It declares its mount this way.

```rust
RelationKind::new("mount", ends::ELEMENT, ends::ELEMENT)
    .cardinality(Cardinality::OnePerFrom).acyclic().holds_up().moves_with().on_cut(OnCut::Anchor).values(1)
```

The properties select this behaviour. Keep the defaults for removing and
moving. Cut apart, the piece that keeps the place it is mounted at keeps the
tie: a deck goes down with its bough as the tree is felled, still fastened. The single number is the support's stable ID.
The two optional hit points stay empty. The platform must also physically
rest on the support. A loose object placed there without a tie blocks growth.

To try the controls at leisure, aim at the mature control in the garden.
Read its anchor with `Shift+I`. In `P` mode select **Branch platform** with
`Tab`, aim at the oak and press `O`. Check the snapped preview and click
to place. Press `3` on the deck, then `3` on the oak. Use `Shift+3` on
the deck to untie it. To see the growth step, replay the
[occupied branch recording](../ISLAND_PLAN.md#i2--physical-growth-and-stable-attachments).

The tied rider and everything riding it make one assembly, which moves
by the anchor's translation as a whole: what rests on the deck alone, or
on what rests on it, and what is tied to it by a kind that moves with it.
The [hanging rope](../elements/hanging-rope/element.rs) hooks over the
deck's east end and the [tiny house](../elements/tiny-house/element.rs)
stands on its west half. Every member must be a static, loose scene owned
by the oak's owner, uncut, with no seats or controls, and no relation to
anything that stays behind. A member carved in its own frame keeps its
notches and windows as it rises. One a terrain stroke carved still waits,
as does one with a terrain carve in its path: such a carve stays where it
was dug. The tied rider must still touch its anchor, measured on its
carved solid, and in solid material: a notch under the seat stalls the
step. When either side of a contact has been carved, the host checks that
the two still touch. Cutting the deck away under a rope's hook stalls the
lift just as cutting away the hook does. Another player's house on the
deck stalls the step until it is taken away. Growth moves only what its
owner owns. For each member the host checks a box enclosing its
entire translation against retained wood, terrain, other solids, players,
claims, routes and stakes, and the new wood must clear its destination.
A tiny on the rope or on the deck stalls the step, as does a stone in the
rope's path that misses the deck. A missing anchor, a change of
orientation, a blocked path or an uncertain clearance also stalls it. The
assembly stays on the old wood until a wake can commit the full move.
Assemblies tied at different anchors move by different amounts, so no
member's box may meet another assembly's on the way. Growth is clock
work and is not undone: a member put back by undo or redo, or something
taken off the deck before the lift and put back after it, returns on the
deck where it now is.

### Responding when water reaches a point

The [cotton wick](../elements/wick/element.rs) sleeps until its tip gets wet.
It then asks for a wake 60 ticks later. Drying on or before that deadline
cancels the soak. A fully soaked wick sleeps until its tip dries.

Set `events.immersion` on each interested form. Give that form exactly one
required `Fact::Wet` probe. Handle `Cause::Immersion(true)` on entry and
`Cause::Immersion(false)` on exit. The boolean matches `now.samples[0]`.
Use `initial` to decide what to do when placed in water. Subscribing to a new
point establishes a baseline without firing an extra event.

Return the complete next state and deadline. An immersion event takes the
place of a simultaneous wake. To keep an earlier timer, remember its deadline
in your state and request it again if it is still in the future. Multiple
changes before the check produce one comparison with the latest water level.
A brief dip that ends before the check can therefore go unobserved.

### A switch with a finite charge

The [brass work lamp](../elements/lamp/element.rs) demonstrates the first
checked effect. Declare two forms, lit first and dark second. Both subscribe
to `use_item`. Give the scene one fixed light and a visible non-solid switch
instance with the same nonzero ID in the u16 range. The engine uses the
switch's world bounds to check reach and line of sight.

A new placement receives 300 mJ. While lit, spend one mJ per tick since
`now.last_commit`, capped at `now.stock`. Schedule the next wake after
the smaller of 60 ticks and the remaining charge. An off light sleeps and
spends nothing. Every accepted event returns a single `SetLight` matching
the declared light, with intensity zero when dark. The host checks the
balance, deadline, form and command together. A failed wake suppresses
the light while the host retries or parks the record.

## The brief (`brief.json`)

Asked for an element, you are first asked for its **brief** and no Rust: what it will do, for
whoever asked to read, change and agree to. Afterwards you are given it back and asked for
`element.rs`. The element is then held to every form, param and test in it, and you cannot change it.
Answer with one ```` ```json ```` block:

```json
{
  "does": "A cutting that grows into a willow while its foot is wet, and waits where it is dry.",
  "params": [{ "name": "patience", "low": 1, "high": 60, "initial": 2, "means": "seconds between its steps" }],
  "forms": [
    { "name": "a cutting", "when": "planted" },
    { "name": "a willow", "when": "its foot was wet for one step" }
  ],
  "cannot": [
    { "asked": "weeps real tears", "why": "an element pours no water", "instead": "its leaves hang to the ground" }
  ],
  "tests": {
    "cases": [
      { "name": "in dry ground it waits", "scale": 0.5, "steps": [{ "wait": 9 }, { "expect": { "form": "a cutting" } }] },
      { "name": "in a puddle it grows", "scale": 0.5, "wet": true,
        "steps": [{ "wait": 3 }, { "expect": { "form": "a willow", "grew": [0.5, 3] } }] }
    ]
  }
}
```

- **`does`**: three or four sentences, at most 600 bytes, on what whoever comes upon it sees. Not how
  it is made. Every other text of a brief is as short: one sentence.
- **`params`** and **`forms`**: only for an element with a life (`Lifecycle`), by exactly the names,
  ranges and first values `describe-forms` will declare. Leave both out for anything else. Name the
  forms the request is about; the element may have more. Do not list a growing body's
  `body revision`, though a test may give it.
- **`cannot`**: everything asked for that nothing here does. Never leave it out quietly, and never
  write a test that only seems to show it. There is no weather, no night and no
  decay, no sound and no harm to players. Nothing that lives dies by itself. A tool does one of the
  five deeds of `gear` and no other. An element takes or pours no water once it is placed, makes no
  other elements but young of its own, and knows others only by the relations it declares and by what
  it is fitted to.
- **`tests`**: as in the next section. Every form is come to in at least one, of these or of what it
  is made from. Show the difference a rule makes: the same element where it holds and where it does not, for as long. Leave room in
  every number for a shape you have not drawn yet.
- Growth, wakes and charges go by the world's clock. Choose steps of seconds so they can be watched;
  a test runs at most 600.

## Tests it is held to (`tests.json`)

What the element does is in `tests.json` beside `element.rs`. Each test runs in a world of its
own when the element is made, checked and published, and again before anything placed is upgraded to
it. One that breaks stops all of these. When yours breaks one, you are told what was seen after each
step. (Asked for `element.rs` alone, answer with that alone.) Points, radii and heights are in the
element's own metres, at scale one.

```json
{
  "cases": [
    {
      "name": "over wet ground it puts out a bough",
      "wet": true,
      "scale": 0.5,
      "steps": [
        { "expect": { "form": "an old oak", "open": [[1.4, 1.83, 0]] } },
        { "carve": { "at": [0, 1, 0.26], "radius": 0.12 } },
        { "wait": 3 },
        { "expect": { "form": "an oak with a new bough", "solid": [[1.4, 1.83, 0]] } }
      ]
    },
    {
      "name": "its stump sprouts, what was sawn off does not",
      "wet": true,
      "scale": 0.5,
      "steps": [
        { "cut": { "at": [0, 0.55, 0] } },
        { "expect": { "piece": 1, "alive": false } },
        { "take": 1 },
        { "wait": 3 },
        { "expect": { "form": "a sprouting stump", "grew": [0.01, 0.5] } }
      ]
    }
  ]
}
```

- **The site** is open ground, with a puddle about its foot if `wet`. `scale` is how large it is
  placed (1), `size` how tall whoever tries it is (1.7), `params` what it is given, by name.
- **Steps**, in order:
  - `{ "wait": SECONDS }` of the world's clock.
  - `{ "carve": { "at": POINT, "radius": R } }`: a ball out of it.
  - `{ "cut": { "at": POINT } }`: sawn through there. What still stands is piece 0 and goes on being
    "it"; each part that comes off is the next piece. `"piece": N` saws one of those again. On a limb
    (a bough, less than half of the whole beyond it), the saw goes across the limb, and only that comes
    off. Else it goes straight across the longest way of what is solid of it, and no nearer to either
    end than a seventh of that length: a tree whose wood is wider than it is tall is sawn down its middle.
  - `{ "take": N }`: that piece taken away. A trunk left lying on its stump keeps it from growing, and
    so does each bough that came off as a piece of its own.
  - `{ "press": ID }`: `F` on the instance of that id (`sc.spawn(ID, …)`), from within reach.
  - `{ "guest": { "at": POINT, "size": METRES, "stay": SECONDS } }`: another player comes, stands
    there that long and goes.
  - `{ "block": { "at": POINT, "radius": R } }`: a ball of stone there, for it to grow against.
  - `{ "refused": STEP }`: a `carve`, `cut`, `take`, `press` or `block` that is tried and must be
    refused, as a tiny's saw on a thick trunk is (`"size": 0.017`). One that cannot be tried, such as
    a press on an instance it does not show, breaks the test.
  - `{ "expect": … }`, at least one.
- **`expect`** any of: `form` (the name of the form it is in), `alive` (whether it has a life at all),
  `solid` and `open` (points), `tall` (`[least, most]`, by its solids), `grew` (how much taller than
  when it was placed, or last carved or cut), `lit` (whether it gives light) and `can` (what it
  offers now: `carvable`, `climb`, `control`, `grows`, `lifecycle`, `light`, `moves`, `opens`,
  `relations`, `seat`, `solid`, `use`). `"piece": N` asks one of its pieces.

A growing element's whole room must fit in 4 m each way from where it stands, so test a large one
at a scale it can be placed at.

**A remix keeps what its parent did.** It is held to its parent's tests as well as its own. To
change or leave out one of them, name it and say why. The reason is shown to whoever looks at the
upgrade:

```json
{ "cases": [], "changed": [{ "name": "it stands whole in wet ground", "why": "it is a willow now, and leans" }] }
```

`plateau gallery review made/elements/NAME` shows what the remix changes and runs all of its tests.
`plateau check-element NAME` builds it and runs them too, and leaves what was seen in `report.md`.

A module is made of its one source file and the SDK. `include_str!`, `include_bytes!`, `include!` and
`#[path]` are refused, and `env!` finds nothing.

**To let a placed thing keep its carving,** draw its first form with the same solids, corner for
corner and in the same order, as [the spreading oak](../elements/spreading-oak/element.rs) does with
the oak's trunk. A version of another shape can only be given to a thing nobody carved, cut or tied
anything to. Keep the module's file name too if it declares relations: they are named after it.
