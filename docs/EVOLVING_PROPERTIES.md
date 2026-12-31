# Properties that come later, with fire as the first

**A proposal, not decided and nothing of it built.** Asked for by the user on 2026-12-31, after the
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

## To be decided by the user

**Whom does `wood 2` hold for?** It was decided on 2026-12-29 that nothing that exists is made to follow a newer standard unless
its owner wants it. Here old wood is meant to begin to burn. The proposal parts the two:

- **How a thing is made** stays as it is: its module, its shape and its version.
- **How a material behaves** belongs to the world. The world's owner, or its people by consensus, adopts `wood 2`, and
  from then on it holds for all wood there.
- **A tile's owner may decline it** for their land. Fire already stops at a border.

The other way is to ask the owner of each thing. Then a burning house could stand full of old furniture that does
not burn, and nobody could tell which does by looking.

## New materials

Asked by the user the same day: should materials be fixed in the engine, or change over time, so that somebody can bring
glass, textile or metal? And should what a new thing may be made of be restricted? **Proposed, not decided:**

**Materials become data; the kinds of behaviour stay in the engine.** Most of a material is numbers already
(`material_props` in [physics.rs](../engine/src/physics.rs): weight, hardness, grip, drag). What the engine has to know is
the family: hard, fibrous, loose, liquid, airy. A new material names its family, its numbers, its look and
its properties (`burnable`, `quenched by wet`). This goes on from "surface materials as data" in
[WORLD_PLAN.md](../WORLD_PLAN.md), phase X.

| Material | As data alone | Needs the engine once |
|---|---|---|
| Metal | Weight, hardness, look, does not burn | Rust and melting |
| Paper | Light, soft, burns fast | Nothing for a first version |
| Glass | Weight, hardness | Being seen through, and shattering |
| Textile | Weight, look, burns | Hanging and folding; until then it is stiff |

What the engine learns for one of them, every later material can use.

**Making one is free, within limits:**

1. *Numbers stay within the range of the family.* No metal without weight, nothing that no tool can work.
2. *It says what it is worked with*, or its family does. So nothing is stuck in a world for good.
3. *Near doubles are shown first*: whoever wants "steel" sees the metals there are. It is advice, not a ban.
4. *The world decides what it lets in.* Its owner admits a material, and a tile's owner may refuse it on their land. A thing brings
   its materials along; if one is not admitted, the thing is refused and it is said why.
5. *Where material is counted, it must come from somewhere*: dug, grown or made from others. Otherwise a thing of gold is free.
6. *A material is fixed by version*, as everything in the catalogue is. A world saves its table of materials, so
   all who play in it reckon with the same numbers.

**What it takes:** the eleven are an enum in the engine and in the WIT contract, and some rules ask for a material by its name
(the tools ask "is it stone?"). Those have to ask for a property instead. The pack and the masks have room for the
eleven, or sixteen, only. The eleven become the first entries of the table, with the numbers they have now, so nothing behaves
otherwise on the day of the change.

**The order:** the table first, then fire on it. `burnable` is then a line in the table from the start, and paper
can be part of the proof.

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

Steps 1 to 5 come first, step 7 next, and the houses last, since they need the ground layer to be able to fall.
Paper joins in as soon as materials are data.
