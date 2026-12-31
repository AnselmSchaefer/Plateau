# Properties that come later, with fire as the first

**A proposal; what of it is decided is marked, and nothing of it is built.** Asked for by the user on 2026-12-31, after the
[stand-in for fire](ISLAND_ECOSYSTEM.md#fire-parked) turned out not to be what was meant.

## What the user wants

- Whoever begins a world may not have thought of fire. Things of wood and paper are there and do not react to it.
- Later people want fire. They bring **the contract for wood** up to date: it burns up, and water puts it out.
- The contract says how things relate and act on each other, and what that looks like. Fire may be a component of
  its own. It copies itself along the wood, eats it away slowly, and goes out by itself once no wood is left
  and none is near enough to spread to.
- Physics follows: a stone resting on the wood falls once the wood is gone.
- Mixed structures get a simple rule first. A house with a lot of wood collapses to rubble, which then
  disappears. If only the furniture is of wood, the furniture goes and the house stands. To be refined later.

## What there is already

| Needed | Today |
|---|---|
| Old things know they are of wood | Yes. Every face of a thing names its material, so none need be built again |
| Rules added as data | For relations only: a module or a world's rule book [declares a kind](../engine/src/live/declared.rs) by its properties, not code |
| Wood eaten away | A thing can be carved in its own frame. Not tried with many small bites, one after another |
| What rests on it falls | Yes, for things. A piece that loses its hold falls too |
| Something that copies itself within bounds | Yes: [births](../engine/src/live/births.rs), held by a cap for each tile |
| New materials, such as paper | No. The eleven are fixed in the engine; as data they are planned in [WORLD_PLAN.md](../WORLD_PLAN.md), phase X |
| A house that collapses | No. Walls built by a design are strokes in the ground layer, and the ground never falls |

## The proposal

**1. The rule is data, with a version.** `wood 1` says nothing of fire. `wood 2` adds: can be eaten by `fire`, how
fast, what is left (char, ash or nothing). It is not written into the engine, as today's stand-in is.

**2. Rules name properties, not pairs.** Fire eats whatever is `burnable`. Water puts out whatever is `quenched by
wet`. Paper then only has to say it is burnable, and nobody writes "fire and paper". With pairs, each new material
would need a rule for every other.

**3. The WIT contract changes once.** A module gets a way to declare properties and reactions, as it declares kinds of
relation now. Fire, rot or rust after that are data and need no new WIT version. The WIT cannot carry each rule itself:
a new version of it means every module has to be built again.

**4. The engine does the effects, from a short list:** eat away, spread, wet, put out, leave behind. It bounds each of
them. A property made of these needs no engine work; an effect of a new sort still does.

**5. Fire is a component.** Its module says how it looks and what it eats. The engine keeps where it burns, as cells on the thing
it is on, and carves them away. The cost follows the cells that burn, not the size of the thing. A flame has no
origin: a torch, a hearth and lightning all put the same one there.

**6. Mixed structures, first rule.** Counted is what the structure itself is built of (its design's steps), never what
stands in it:

- At least half of it wood, by volume: once half of that wood is burnt, it collapses to rubble, which disappears after a while.
- Less than half: it stands, and only its burnt parts are missing.
- Furniture is things of their own. It burns by itself and does not count.

The half is a first guess.

## Decided by the user (2026-12-31)

- **When a world adopts `wood 2`, it holds for all the wood already there**, and a tile's owner may decline it for their land.
  This does not go against the word of 2026-12-29 (nothing that exists is made to follow a newer standard): how a thing is
  *made* stays as it is, its module, its shape and its version. How wood *behaves* belongs to the world.
- **There has to be a test where the look and feel is checked.** See [below](#the-look-and-feel).
- **Own things and the catalogue** (the user's rule, which settles how free a maker is; "catalogue" is the Gallery):
  - *People can add their own custom objects to the world.* Such a thing has to keep a basic contract: it does not disturb other
    players, its growth is limited, and there is **one of it, no copy**. By default it **does not interact with things of the catalogue**.
    So people have a reason to add it to the catalogue.
  - *In the catalogue a stricter contract and changing rules apply.* People can use its things again and share them. The details of
    a material and how it behaves are defined there as well.
  - *Everything in the world as it begins is defined in the catalogue*: lakes, trees, water lilies and so on.
- **The world's owner has the say about new materials.** Agreed before the rule above. Since materials belong to the catalogue, it now
  means: which entries and materials of the catalogue a world lets in.

## Own things and the catalogue

What follows from that rule. **The rule is the user's; the details here are proposed.**

| | Own thing | Thing of the catalogue |
|---|---|---|
| How many | One | As many as the world allows |
| Contract | Basic: safe, bounded, does nothing to others | Stricter: that, and what its materials and its category ask |
| Materials | Look and weight only | Behave as defined: burn, are sawn, rot |
| With other things | It is solid, stands on them and floats or sinks by its weight. Nothing more | All the catalogue defines: fire, tools, fitting, fuel, planting |
| New rules, such as fire | Never reach it | Reach it once the world adopts them |
| Shared and used again | No | Yes |
| Whose word counts | Its maker's | Its maker's within the contract, then the world's |

- **The metal car can be made at once.** As an own thing it looks like metal, has its weight, and drives. Nothing burns or saws it.
  Metal is defined when the car, or anything else of metal, goes into the catalogue.
- **A chair of wood that does not burn** needs no rule of its own: as an own thing it does not burn, and in the catalogue wood burns.
- **Going into the catalogue changes nothing about how it is made.** It is the same module by its hash. The check says what is missing
  ("its seat is of wood: how thick is it?"), and from then on the one that stands there takes part in everything.
- **One can see which is which.** Looked at, it says "Ann's own, not in the catalogue". Otherwise a chair that the fire passes by
  looks like a fault.
- **No copy** also means: it bears no young, no design builds it, and undoing its removal brings back the same one.

**The world as it begins** is not like that yet. There are entries for lakes, rivers, hills and trees
(`elements/`), but the walled garden is one module: its ground, wall, pond, water lilies and bench are one piece, and none can be told from
the rest. The wild land is one module too. Each of these has to become an entry of its own, set down on plain ground. Small
plants need one entry for each *kind* and not for each blade, or a meadow would be too much to reckon.

**Still open:**

- *Whether an own thing is solid.* Proposed: yes, for people and things alike. If it met nothing of the catalogue at all, a car could not stand on the
  ground, which is of the catalogue too, and people would walk through a house.
- *Where an own thing may stand.* Decided on 2026-12-06: what is not in the Gallery stands only on its maker's own land. Proposed: that stays, and is most of
  "does not disturb other players".
- *Two own things by one maker*, a lantern and its hook: whether they may work together. Proposed: no, to begin with.

**What it takes in the engine.** Most of a material is numbers already (`material_props` in
[physics.rs](../engine/src/physics.rs)). But the eleven are fixed in the engine and in the WIT contract, some rules ask for one by its
name ("is it stone?") where they should ask for a property, and the pack has room for these eleven only. They become the first
entries of a table, with the numbers they have now, so nothing behaves otherwise on that day. This goes on from "surface materials
as data" in [WORLD_PLAN.md](../WORLD_PLAN.md), phase X.

| Material | As data alone | Needs the engine once, then every material can have it |
|---|---|---|
| Metal | Weight, hardness, look, does not burn | Rust and melting |
| Paper | Light, soft, burns fast | Nothing for a first version |
| Glass | Weight, hardness | Being seen through, and shattering |
| Textile | Weight, look, burns | Hanging and folding; until then it is stiff |

## The look and feel

The stand-in for fire passed every test by script and was still not what was meant. So here the look comes first:

1. **One burning log, before anything is built on it.** The user watches it in the game: it catches where the flame touches, is eaten
   away, chars, the stone on it falls, and it goes out. Only when they say it is right does the rest follow.
2. **Pictures of the same log** at the start, a quarter, half and three quarters burnt, and at the end, made by script from fixed places.
   They are kept and compared at every later change, so it cannot get worse unseen.
3. **The same again** for water on the fire, for the house that collapses, and for a new material (the metal car
   beside the wooden one).
4. **By hand, with questions:** can one tell what burns, what will burn next, and that it is going out? Does it go too fast or too slow?
   Is it plain why the stone fell? What the user answers is written down with the pictures.

A step counts as done when the user has seen it, not when its tests pass.

## How to prove it

In a small world that does not know fire, with an old log, a stone lying on it, a pail of water and two houses:

1. A flame is held to the log. Nothing happens.
2. The world adopts `wood 2`. The log's module is the same, by its hash.
3. The flame takes hold where it touches, spreads, and the log grows visibly less. The stone falls.
4. A second log near by catches; one farther off does not. The fire goes out by itself.
5. Water stops it half way, and what is left of the log keeps its eaten shape.
6. The wooden house collapses. The stone house loses only its furniture.
7. **A second property, rot, is added as data alone.** If that needs a change to the engine, only fire was built, and not
   properties that can come later.

8. **A car of metal in a world that knows only wood and stone.** As an own thing it stands and drives at once, a flame does nothing to it, and a
   second one is refused. The same car put into the catalogue, with metal defined: its wooden seat burns out and its body stands.

The order: the burning log for its look and feel (steps 3 to 5, on one log), then materials as a table, then steps 1 to 5 on that,
then 7 and 8, then the starting world taken apart into entries, and the houses last, since they need the ground layer to be able to fall.
