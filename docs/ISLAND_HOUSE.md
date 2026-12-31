# The houses in the hill

Two houses say how building by a design works. **The hillside house** is the I4 trial: Ann builds a
staircase by hand on the seed 1 island, a model draws up a house around it, and it is built, some of it
by her and some for her, twice. **The room in the bank** is the small reference from I0 that every way of
building is measured against.

![The hillside house, built](../made/blueprints/hillside-house/pictures/built-outside.png)

[The staircase](../made/blueprints/hill-stairs/blueprint.json) ·
[The house](../made/blueprints/hillside-house/blueprint.json) ·
[What it comes to](../made/blueprints/hillside-house/report.md) ·
[How it was drawn up](../made/blueprints/hillside-house/log.md) ·
[Its site](../made/blueprints/hillside-house/site.plateau) ·
[The whole of it replayed](../make/tests/hillside.rs) ·
[What the writer is told](../make/BLUEPRINT_GUIDE.md)

## Build it

No step of this asks a model or needs a network. From the repository root:

```bash
plateau() { cargo run --release -q -p plateau-make --bin plateau -- "$@"; }
mkdir -p target/house
cp made/blueprints/hillside-house/site.plateau target/house/hill.plateau
plateau gallery publish made/blueprints/hill-stairs
plateau gallery publish made/blueprints/hillside-house
at="--save target/house/hill.plateau --player ann"
plateau blueprint preview made/blueprints/hillside-house $at --at -246,56.04,724 --turn 1 --pictures target/house
plateau blueprint start made/blueprints/hillside-house $at --at -246,56.04,724 --turn 1 --delegate all
plateau blueprint build $at --project 1 --steps 20      # and again without --steps, whenever you like
plateau blueprint status $at --project 1
```

To see it, stand before it in the window. A log of one line says where, for the hill is 760 m from where
the island begins:

```bash
cat > target/house/stand.jsonl <<'END'
{"log":"plateau-log 2"}
{"seq":1,"player":{"id":"ann","feet":[-240.5,57,725.2],"size":1.7,"yaw":1.35},"action":"Undo","outcome":{"Unchanged":"nothing to undo"},"clock":0,"revision":[1,1]}
END
cargo run --release -p plateau-play -- $at --replay target/house/stand.jsonl --replay-until 1
```

There `F2` does all of the above by hand: point, `R` turns it, `O` puts it where some of it stands
already, `Enter` tries it and `Enter` again begins it. Then `Enter` does the next step, `F4` looks whether
you made it your own way, and `F3` delegates the rest. If a changed site requires a different
operation or price, building stops. Review the new estimate, press `Enter` to accept it, then
press `F3` to resume. Press `Esc` to dismiss the estimate.

## How it came about

The staircase is eight strokes and a lantern of Ann's own: a landing and a bed dug, a floor, three treads,
a flat stone at the foot and a low wall to sit on. `plateau blueprint capture` keeps them as a design,
without who or where she was.

Ann is the test's player. All she does goes through the same actions as any player's, but a script sends
them: nobody at a keyboard has built with this yet.

The house was asked for in these words, written for this trial and kept with leave
([asked.json](../made/blueprints/hillside-house/asked.json)): *a home in the hill for one, behind the steps
I built … a round door, a short hall, one good room under the turf, a stone hearth with a chimney that
comes out in the grass, a bed in a nook, a long shelf, a bench by the fire, a window that looks down the
hill to the sea … no more digging than it needs.*

`plateau design` shows a model the site, measured in the design's own axes, and builds what comes back on
a copy of the world. What is wrong goes back in words, and once it can be built, pictures of it do.

| Rounds | What came of them |
|---|---|
| 1–4 | Written, and mended three times: too long a description, too much digging, a chimney without its stone. Then it could be built: 38 steps. |
| 5–8 | Shown pictures of it. Then again, once the tool could tell skins (below), and shown it once more: 45 steps. |
| 9–11 | The lamps burn five seconds. Lanterns instead, a stone lining in the hall, a sill: 48 steps, 12 checks. |

Eleven rounds and five repairs took 1,177 s of the writer's time. They are worth $4.64 at the API's
prices. They used a subscription. Actual charges are unknown. Every
[question and answer](../made/blueprints/hillside-house/rounds/) is kept.

## What it comes to

| | There already | To do | Work | Timber | Stone |
|---|---:|---:|---:|---:|---:|
| Behind Ann's stairs | 9 steps | 39 | 208.5 s | 19 | 140 |
| On another hill, stairs and all | 1 | 47 | 239.5 s | 20 | 170 |

One unit of timber is 75 kg and one of stone 500 kg, each step's last one whole. The one step found done
on the other hill is the chimney's hole: the rock is bare there, and a hole for stone in stone is as good
as filled. (Since
2026-12-27 all sides of a stroke are looked at (G58), and the turf left in one corner of that hole is found: 48 steps, 240.7 s.)

[The replay](../make/tests/hillside.rs) runs the whole of it on a machine with only the Gallery:

1. The preview shows what is there, what it takes and that all 12 checks are kept, and the save is the
   same file after it.
2. Ann keeps eleven steps for herself: the bed and its nook, the shelf, the bench, the lanterns and the
   door. The rest is delegated. Twenty steps are done, and she stops.
3. The folder it was drawn up in is deleted, and the Gallery's index. The save and the Gallery's entries
   are all that is left. It goes on, and stops at `bed-nook`, which is hers.
4. She digs the nook by hand in two goes and a little rougher than it was drawn. After the first it is not
   there yet, and she is told what is still in the way. After the second it counts.
5. The digging after it is done for her, and she does each of her steps. All 12 checks are kept.
6. The same design is begun on another hill, wholly delegated, and built in one go. Taken from the ground
   again, each in its own axes, the two houses are the same step by step, but for the nook she dug her own
   way and the hole that was not needed.

Without a network (`unshare -rn`) the house builds in under a second.

## What the window showed

Pictures and checks passed before anyone had stood in it. Standing in it found this, and each is now told
to whoever draws up the next one, or put right for everyone:

- **Skins.** A cut that ends level with a surface left a sheet as thin as paper there, seen and solid: the
  window and the flue were shut by one. The estimate names the step and the side
  (`it stops at …, level with the open beyond, and leaves a skin there`).
- **Lamps that go out.** The carried work lamp burns five seconds on a charge. The estimate runs the clock
  on and says so.
- **Lamps no one saw.** The window drew a light at its true lumens, exposed for the day: a lantern added
  less than a hundredth of the shade's light. It now shows ([`LAMPS`](../play/src/scene.rs)), by day and at
  every size.
- **The wrong way round.** `O` found some of the digs in the open air before the hill, and put the house
  there. It now goes by what the player made.

## How a design is built

[`plateau_engine::blueprint`](../engine/src/blueprint.rs) reads the design: whole millimetres from an
origin, +Y up, −Z into the hill, no code, no player and no site. A step surveys, digs, puts down, places,
fits to an opening, or builds another design by its hash. `estimate` builds it on a copy of the world as
the player's own actions, so that their rights, whose things would fall and what each step costs are the
world's own answer. It ends in a plan that pins every operation, and in what is wrong with it.

[`plateau_engine::live::projects`](../engine/src/live/projects.rs) does the plan. Four actions go through
`World::apply` like any other, and are logged, replayed, undone and sent to other players as such:

| Action | What it does |
|---|---|
| `StartProject` | Begins an approved plan: its steps in order, which of them may be done without their owner, and what each costs. |
| `BuildStep` | Does the next step, or finds it done. Only a success leaves a receipt. A second try changes nothing. |
| `ReviseProject` | Agrees anew to what is left, once the site has changed. What is done stays as it was approved. |
| `CancelProject` | Gives up the rest and what was held for it. What is built stays. |

The save (`plateau-world 17`) keeps each whole operation with the module's hash, so what was agreed to is
what is done, and the engine needs no design to do it. The design is asked again only to see whether the
site has changed since. A step its owner did in their own way counts once what it asks for is there, to
within ten centimetres for a person. Ordinary placements also match the seed and resolved settings.
A fitted door can be measured by hand in the same opening. If work counted as present disappears
before its receipt, the owner must approve a new estimate to replace it. A receipt names the thing it set down, and outlives it: a retry never
hangs a second door.

**Limits.** A design is at most 64 KiB, with others nested four deep and sixteen in all. Counted out it has
at most 64 steps, 256 m³ of strokes, 36,000 ticks and 256 units of timber and stone, all within 64 m of
its origin. A world keeps 64 projects, each a record of at most 64 KiB with at most 64 survey points.

**What it is made of.** Where a world counts material (`economy on`), a project's timber and stone come
out of its owner's pack, 75 kg and 500 kg a unit, as they are put to it. It may be begun with less than it
takes. The next step it lacks something for waits, and says how much; `Enter` puts that to it once the pack
holds it, and nothing done is done again. What is left goes back into the pack when it is given up, and
what is taken down goes back to the project. Elsewhere it is only an account, and costs no one anything.
A shovel in a hand digs its steps, a stroke at a time, for as long as they take ([I5](ISLAND_ECOSYSTEM.md)).

**Not yet.** In a shared world nothing is built by a design from the window. Done by a key or for its
owner, a step takes no time in the world. What is set down by hand, without a design, costs nothing in
any world. A step made by hand in the owner's own way is paid for twice where material is counted, by
the hand and by the project, unless it is estimated again before it counts.

## The room in the bank

[The room](../engine/tests/corpus/house/house.json) and its [post and door](../engine/tests/corpus/house/entry.json),
a design within it, are dug into a soil bank in the carried garden, seed 7, behind three stone steps that
are there. Its [save](../engine/tests/corpus/house/partial.plateau) is stopped halfway, with the front half
clear. To go on with it and ask what happened:

```bash
house=engine/tests/corpus/house
sed -n '1p;7,$p' $house/project.jsonl > target/house/resume.jsonl
cargo run -q -p plateau-inspect -- load --db target/house/view.db --start $house/partial.plateau --log target/house/resume.jsonl
cargo run -q -p plateau-inspect -- project 12 --db target/house/view.db
cargo run -q -p plateau-inspect -- why 2 --db target/house/view.db
cargo run -q -p plateau-net --bin plateau-replay -- $house/partial.plateau target/house/resume.jsonl --root .
```

`project 12` reads the save: the back half is next, 1,004 ticks are spent, and 847 ticks and six stone are
held for it and the post. `why 2` finds the door in the log: `for project #12, step entry.door`.

| Step | What it is | Ticks | Supplies |
|---|---|---:|---|
| `stairs` | Survey: stone under each tread and open air above it. No mutation. | 0 | |
| `passage` | Dig 1.2 × 2.2 × 2.2 m. | 349 | |
| `front` | Dig the front half of a room 3.2 m wide. The save stops here. | 655 | |
| `back` | Dig the back half. The two cuts overlap by 100 mm. | 655 | |
| `entry.post` | Set the carried pillar on the finished floor. | 192 | 6 stone |
| `entry.door` | Measure the opening and fit the carried door. | 109 | 6 timber, 1 stone |

[The construction tests](../engine/tests/construction.rs) build it four ways, in Workshop and in World
mode, and compare every step with [what a hand did there](../engine/tests/corpus/house/by-hand.jsonl)
before any of this existed.

| Route | How each step is done |
|---|---|
| Named | By its name alone. The save has all it takes, without the design. |
| Guided | As the design says it now, by its owner. |
| Delegated | As the design says it now, without them. |
| Mixed | Some of each, across a restart, with the last step tried again after it. |

All four end in the same ground, joints, soil credit and bill. In Workshop mode nothing is charged. The
tests also hold that

- a missing or damaged tread stops the next step, before the work and after it;
- a cut that would drop a neighbour's tiny house 40 cm is refused, by hand or by a project, and leaves
  all as it was. A shovel stops at the house's wood;
- a stroke cut short by a tool or a lock earns no receipt;
- rights taken back halfway stop every route, and what was held and done stays;
- undo, redo, a late joiner and a replica rolled back keep one set of receipts;
- the door can be taken down and hung again by hand without touching the room. The receipt stays spent,
  so the project gives no second one.

A survey sees only its points: damage between them can go unseen.

Its first restart showed a save that lost whose stroke was whose where older strokes had no author. They
are kept apart since, and [a test](../engine/tests/world.rs) holds that.

To record this fixture again after a change you have looked at, run
`PLATEAU_KEEP=1 cargo test --release -p plateau-engine --test construction the_half_dug_room` and read what
changed. `by-hand.jsonl` is not written again: it is what the rest is held to.
(On 2026-12-27 a site began to say how far a leaf has room to swing: those four numbers were added to the end of its
door's params, and nothing else.)
