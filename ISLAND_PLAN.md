# Plateau — The island of Smart Elements

**Successor to [WORLD_PLAN.md](WORLD_PLAN.md) · Updated 2026-12-23 · Proposed implementation plan**

A player finds a strange tree on the island, climbs it, takes a cutting and follows its
Gallery link. They ask AI for a variety whose roots hold a riverbank and whose branches
can support a tiny house. They try it through several seasons in the Workshop, publish
it and go away. Another player can plant it in a different world, without the author,
the AI service or Blender being present.

A second player builds a wooden staircase by hand. They ask AI to design a house
inside the hill around it, delegate the excavation, fit a door themselves and later
dig a secret room with a shovel. They save the design for someone else's hillside.

**Players decide how much to delegate, even halfway through a build.** Prove both
the growing oak and the [Hobbit house](#the-hobbit-house) in a playable world
before calling the architecture complete.

## Where it stands and what comes next (agreed with the user, 2026-12-30)

I0 to I4 are in `main`. I5 is built anew on `island-i5-anew` (2026-12-31); the first trial of it (branch `island-i5`, pull
request #55) is set aside. The hand test of I0 to I4 and its fixes came in between ([fix plan](docs/FIX_PLAN.md)). The order from here:

1. Group 9 of the fix plan (sawing), done 2026-12-31. It mends how things are cut apart, and I5 builds on that.
2. [I5](#i5--an-ecosystem-of-independently-authored-objects), then the user tries it by hand. Fire, and materials that
   players bring, are [a session of their own](docs/EVOLVING_PROPERTIES.md).
3. Groups 10 to 13 of the fix plan.
4. Talk with the user about the ideas from the hand test ([fix plan, "Afterwards"](docs/FIX_PLAN.md#afterwards)) and
   write what follows here anew.
5. Digging by an outline: the player outlines the dig, the AI digs. It takes the place of the brush (`B`) and is the
   first, small part of [I9](#i9--large-construction-projects), at one site.
6. [I7](#i7--shared-gallery-and-a-second-player), the shared Gallery, with the standards for categories of things. First:
   an entry must go on working when the engine changes.
7. [I8](#i8--a-forest-that-fits-the-island), the forest.
8. The rest of I9: tunnels and projects over several plots.

[I6](#i6--optional-blender-workflow) (Blender) is set aside: it is optional, and nothing waits for it.

**A held shovel digs only in the steps of a design**, never freely (the user, 2026-12-30). Free digging would bring
back the loose fragments for which the brush goes from players. Where the text below has a player dig by hand, this holds.

The "ideas" I1 to I5 in [HAND_FINDINGS.md](docs/HAND_FINDINGS.md) are other things than the milestones I1 to I5 here.

## Release map

| Playable result | Required milestones | Proof |
|---|---|---|
| A living object | I0 baseline → I1 state and time → I2 growth → I3 descendants | Cut a growing oak twice, reload, and see only viable roots resprout. |
| A creator can reuse it | I4 local Gallery and Workshop | Generate a willow and play with two versions offline. |
| A player can take over any build | I0 blueprint design → I1–I3 components → I4 local construction → I5 tools | Build around a handmade staircase, delegate excavation, then extend the house by shovel. |
| A creator can refine what already exists | I0 capability design → I4 selective upgrades → I5 tool use | Teach an existing character to hold a shovel, then add digging and wear to that shovel in separate revisions. |
| Two players can share it | I5 interactions and I7 shared Gallery, both after I4 | Two independently authored objects work together in a recorded session. |
| An artist can supply the shape | I6 after I4, optional | The same lifecycle runs on imported geometry without Blender installed. |
| A populated, editable island | I8 forest and I9 construction projects | Bound the work of a forest and protect an occupied home during excavation. |

[Design specification](#design-specification) · [Implementation order and acceptance tests](#implementation-order-and-acceptance-tests) · [Test and release discipline](#test-and-release-discipline) · [Shared demonstration](#the-demonstration-that-closes-the-first-shared-release)

## How to use this plan

[CONCEPT.md](CONCEPT.md) explains why the two sizes share one physical world.
[WORLD_PLAN.md](WORLD_PLAN.md) remains the engineering record for D–Z. Keep its phase
names in existing code and tests. Use the numbered milestones below for new work.
[ARCHITECTURE.md](ARCHITECTURE.md), [AGENTS.md](AGENTS.md) and the code describe the
current implementation. Everything below the baseline is a design or acceptance
criterion until demonstrated. Mark a milestone complete with the change, test names,
recording or save, and observations from play. Record surprises and revise the next
milestone here.

- Bring X's local catalog and reuse into the first playable release. The Gallery is
  how players find, try, inspect, adapt and publish creations.
- Keep Z's seed 1 island, 64 m claims and wilderness. Add a small working grove before
  mass forests. The ownership map, broader ecology and visual polish can follow.
- Keep the physical, ownership and networking work from E–W. The brush restrictions
  discussed under “Z reviewed” remain a proposal. Preserve digging at either size.
- The next demonstration runs in `plateau-play` and the headless engine against the
  same modules. A drawing tool can illustrate an idea. Acceptance requires a real
  object in a saved, replayable world.

## Baseline on the island branch

| Already available | Starting point and gap |
|---|---|
| A prompt can become checked Rust and a standalone WASM element. Areas also accept a sketch. Elements have parameters, fitting, scenes, tick, interaction, controls, parts and declared relations. | [Element guide](make/ELEMENT_GUIDE.md), [builder and judge](make/src/lib.rs), [SDK](sdk/src/lib.rs). The judge smoke-tests behaviour. It needs repeatable multi-step scenarios and evidence for Gallery claims. |
| A procedural [oak](elements/tree/element.rs) has a solid trunk, foliage, wind and a response to touch. | The oak has no durable age, growth rule or authored behaviour for its descendants. Keep it as a control alongside the new fixture. |
| [Saw cuts](engine/src/live/objects.rs) and [loss of support](engine/src/live/falls.rs) already produce new IDs, ownership and ancestry. | [Composition](engine/src/compose.rs) clips or masks the original. Plane-clipped placements lose their affordances and mechanical parts. Both split paths need the same way to assign new behaviour to surviving material. |
| [Characters](engine/src/character.rs) have strength, reach and climbing grip. [Carrying](engine/src/live/objects.rs) checks load. [Tools](engine/src/physics.rs) include a shovel mode. | A usable hand, a grip on a particular item and the action that item enables still need a shared contract. Camera choice must never grant an ability. |
| [World saves](engine/src/edit.rs), [live state and checkpoints](engine/src/live/state.rs), [the clock](engine/src/live/clock.rs) and [sessions](engine/src/session.rs) preserve the seed's next wake. | Extend that agreement to player events, resource debits and physical changes. Ordinary scripts still use guest memory in join checkpoints. |
| The [placement palette](play/src/place.rs) discovers files. Saves check module hashes. | Resolve by immutable content across machines. Add search, in-world inspection, safe trials, remix provenance and server admission. |
| Ground, water, terrain edits, fitted elements, claims and roles already work together. | Exercise them on the [seed 1 island](#normal-gates-and-island-launch). A growing branch, newly detached root or autonomous machine must respect the same boundaries as a player's action. |

## Design specification

### 1. One creation, many lives

A **Smart Element** is an independently placeable program that describes its geometry,
physical parts, capabilities and responses to the world. One executable is one
self-contained `.wasm`. The program may describe several **forms**, each with its own
behaviour. Form names belong to the author. Adding a willow, fungus, door or walking
machine must require no new engine enum.

| Identity | Kept by | Meaning |
|---|---|---|
| Definition | Gallery | SHA-256 of exact module bytes, contract, available forms, parameter schema and declarations. A remix is a new definition when the bytes change. |
| Placement | World | Stable ID, definition hash, seed, parameters, transform, size, owner, locks, relationships and local modifications. Two oaks from the same package live independently. |
| Current life | World, on that placement | Form, bounded authored state, geometry revision, named anchors, last simulation tick and pending work. A sapling keeps its ID when it becomes mature. |
| Descendant | World | A detached piece or offspring has its own ID and state. Preserve its origin, geometry and inherited rights. A log cut in the world does not automatically become a public Gallery entry. |

The original Gallery definition stays pristine. Inspecting a cut log should show
both “from this oak” and “made from this Gallery version”. Placing another copy starts
from its chosen seed and initial parameters. Sharing a particular lived-in object or
assembly, with other players' attachments, needs separate consent and is deferred.
Players can share a [blueprint](#blueprints-and-assemblies) of the design without
transferring the original possessions or their history.

### 2. Author the response, let the world decide the outcome

| The module supplies | The engine owns |
|---|---|
| Meshes, materials, solid parts, optional Blender-derived shapes, grips and attachment sites | Bounds, collision, reach, support, mass and what can be carried at each size |
| Root anchors and resistance, breakable joints, a proposed form for a fragment | Contact with soil, strength and tools, the actual split, inherited rights and settling |
| Combustibility, moisture, response to heat, a charred appearance | Available fuel, heat exposure, transfer between objects, limits on spread and damage permissions |
| Growth rule, desired dimensions, times to wake, proposal to produce a seed | Simulation time, available resources, space, collision with occupants, quotas and child IDs |
| Controls and requests to move, relate or transfer work | The one movement path, common physical units, allowed relationships and enforcement through `World::apply` |

Keep the engine vocabulary small. A tree can offer a grip that a character made by
another author can use. A cart can carry the resulting timber by contact and weight.
A motor and a mill can exchange work through a shared connection. Extend the vocabulary
when two independent creations need the same physical interaction. Keep species,
growth curves, recipes, appearance and exceptional behaviour in the modules.

Players who never use AI can still climb, build, carve, operate, carry and combine
everything. The game should show an available action and explain a refusal in terms
of reach, weight, tool, ownership, required support or another concrete condition.

#### Evolving existing characters and objects

Start with as little detail as the creator needs. A plain character can explore,
and a shovel can begin as scenery. Later, ask the Workshop to “give this character
a working hand” or “let me dig with this shovel”. Keep the existing design and
show which properties, parts, actions and tests the change adds, replaces or
removes. Allow changes to passive properties, ongoing behaviour and deliberate
actions independently. A creator need not anticipate every future use.

Let a creator refine just one part. A first shovel may have a single durability
value. A later one can track the handle and blade separately. Give each new
part a stable ID, define how it inherits prior wear and keep the original grip
ID attached to the handle. Show the mapping before applying it. Adding detail
must never silently repair damage, restore a missing part or break a valid hold.

Use the same matching rules for independently authored characters and items.
The character offers a named hand with a pose, reach and load limit. The item
offers a compatible grip, its local frame and the hands it requires. The world
records which hand holds which existing placement. An action can then require
that relationship, particular surviving parts and a valid target. Resolve these
requirements by capability and stable part ID, never by model name or appearance.

| Independent revision | What changes for the player |
|---|---|
| Plain character and decorative shovel | No hand use in either camera view. Existing general carry and Workshop controls remain separate from equipping an item. |
| Add one usable hand to the character | The character can hold compatible items. The decorative shovel still lacks a grip. |
| Add a handle grip to the shovel | The character can pick it up, carry it and put it down. Holding it alone grants no digging action. A character without a usable hand cannot equip it. |
| Give the blade a dig action | While held, a stroke at the blade requests one bounded native terrain edit. Check reach, soil, effort and plot rights. Refuse digging into stone or a protected plot. |
| Add blade wear and a replaceable head | Preserve the handle and grip. Initialise wear once. A missing head disables digging while the handle remains carryable. Repair restores digging. The character needs no revision. |

Derive the available actions again when equipment, parts or permissions change.
Check them at use time, including in first person. Dropping the shovel removes
its dig action immediately. General carrying cannot satisfy a hand requirement.

Use the same approach for an inert oak that later gains growth, then moisture
sensitivity and finally different responses on individual branches. Keep earlier
behaviour as a regression test unless the creator explicitly changes it. Optional
detail adds work only where used. A decorative shovel needs no recurring tick.

**How a revision takes effect.** Use parameters for changes the definition already
supports. For new logic, remix permitted source or an editable base template into
one checked WASM per revised character or element. Provide a template for the
plain player. Keep the parent hash and a reviewable change list. Publishing leaves
existing players, placements and other worlds pinned to their chosen versions.
An owner may preview and apply a revision to a selected character or placement.

Trial the change on a copy. Map old state, parts, anchors and pending work by
stable ID, supply defaults for additions and account for removed data. Preserve
identity, ownership, edits, resources and valid links. Recheck body fit, occupied
hands, permissions and world limits. If removing a hand would strand a held item,
ask the player to put it down first. Refuse an unmappable change without mutation.
Commit an approved change as one replayable action with the target ID, expected
old hash, new hash and validated state transition. Keep both versions for undo
and replay. A character upgrade cannot give its owner new world privileges.

### 3. Proposed contract and execution model

Extend [region.wit](sdk/wit/region.wit), the SDK's `Element` trait and macro, the
generated bindings, [load checks](engine/src/check.rs) and [Wasmtime bridge](engine/src/wasm.rs)
together. These are illustrative interfaces. Agree on the wire types and failure
cases in I0 before changing the contract.

Review the separate [character interface](sdk/wit-character/character.wit) alongside
the element interface. Keep character capabilities bounded data. Define shared
units, stable identifiers and checked requirements for offers and actions. New
combinations of existing verbs should need only new definitions. A genuinely new
physical operation requires an engine rule and tests before modules can request it.

```text
describe_forms()                       -> forms, parameters, capabilities, observation needs
initial(seed, params, form)            -> durable state, wake request
describe_body(form, state, geometry)   -> scene, physical parts, anchors, offers
respond(form, state, event, context)   -> proposed state, effects, wake request
partition(form, state, fragments)      -> one proposed form and state per surviving fragment
```

- Use defaults for inert elements in the current SDK. Keep existing scene, control,
  interaction and animation hooks. Give each authoritative change one route. A
  button press or a clock step cannot apply an effect through two callbacks.
- Declare stable, module-local IDs for forms, parts and anchors. Separate geometry
  inputs from behavioural state. Rust helpers encode and decode a small versioned
  state record in canonical byte order. Reject unknown forms, bad lengths, invalid
  values and inconsistent references before committing. Never persist pointers,
  renderer handles or a Wasmtime heap as the long-term object format.
- Evaluate lifecycle calls from explicit inputs in a clean or equivalently reset
  guest. A failed call cannot leave hidden mutable state that affects its next answer.
  A warm instance, a recreated one and one restored on another machine must agree.
  Keep cosmetic animation separate from facts that affect play.
- Supply a bounded, read-only snapshot in the element's local frame. Initial events
  cover use, wake, cut, separation, attach, detach, immersion and loss of support.
  Add impact and heat with their physical systems. Give the guest only the facts
  needed for that event. A request to sense nearby water or light cannot enumerate
  the world or read another module's private state.
- Start with simulation time, ground contact, water exposure and nearby occupied
  space. Specify units, sample sites, order and missing values. Add season, sunlight,
  soil moisture, temperature and compatible neighbours as independently testable
  inputs. A module that requires an unavailable input must explain that at placement.
- Keep effects narrow. Reuse existing commands where they apply. Add a request to
  change form, revise a body, schedule a wake or produce a child of a declared form.
  A scene instance ID controls part of one drawing. Creating a world object requires
  a checked world action with a new identity, permissions and costs.

**Commit rule.** From an ordered action, capture the facts, call the guest, validate
the entire proposed change, stage affected bodies and graph edges, then commit state,
resources, geometry, schedules and history together. Run support and falling through
the existing bounded settling path. A rejected proposal leaves the previous object
usable. Report the reason and debit only execution budgets. Failed growth or
reproduction must never consume the player's materials. A mandatory physical break
can fall back to ordinary inert fragments if the guest cannot classify them. Never
let a guest trap cancel gravity or duplicate a parent.

### 4. The growing oak as the first specification by example

A creator asks for a tree that starts as an acorn, grows when watered, can be climbed
and cut, and resprouts only while living roots remain. A second creator wants a tree
that stays the size they planted it. Both choices belong in the Gallery.

| Event | Required result |
|---|---|
| Plant and wait | Age, moisture and energy progress on world time. The author chooses the curve, desired mature size and stages within the [world's growth limits](#bounding-autonomous-changes). A dry seed waits. A static variety requests no growth updates. |
| Sapling becomes an oak | Rebuild at meaningful growth thresholds. Recompute the solid trunk, branch supports, mass, grips and bounds. A tiny and a person see the same object and can reach different places. |
| Prune, climb or build on it | Removed branches stay missing. A house moves with its surviving branch anchor if the move is legal. A blocked move stalls that growth step. A lost anchor runs the graph's detach and support rules. |
| Cut below the crown | Retire the parent. The root-bearing piece remains grounded where supported. The crown-bearing trunk falls, can be cut again and can be carried if light enough. A detached branch loses grips belonging to the missing trunk. |
| Cut the stump from its roots | Only the detached wood is free to float. Try the roots with a tiny, a person and a stronger character. Pulling succeeds only when force overcomes remaining anchorage and permissions allow it. |
| Hollow the stump or log | A tiny can excavate a 2 cm cavity. The cavity survives transport, save, reload and subsequent permitted changes. A player or home inside must be protected during movement and growth. |
| Apply heat or immerse | Wet and dry wood react differently. Burning consumes available material. Ash or charcoal is limited by the input. In water, shape, displacement and material determine buoyancy. |
| Reproduce or die | A mature oak can spend resources to drop a viable acorn. It can become an independent sapling where allowed. A dead tree ceases growing. Detached timber cannot also spend the parent's growth reserve. |

**How to split.** Use the actual cut plane or connected-component mask. Compute the
surviving material, local bounds, anchor membership and support of each fragment in
a stable order. Ask the module to classify those fragments. Never infer “roots” from
the lower half of a rotated log. Keep the source shape at separation, seed, clips,
masks and local carves so the result fits the break exactly. A response can change
behaviour and add permitted detail. It cannot replace a sliver with a full log.
Give the engine a ledger for mass and resources. A split can distribute only
what survived, including recorded waste. Growth and reproduction require a
bounded source such as water, nutrients and an allowance for photosynthesis.
Keep the first source model simple and measurable in the wet and dry plots.
Resolve ties at the cut deterministically, transfer only valid connections and
revalidate every grip, seat and part against its survivor.
Repeated cuts work on the remaining piece.

**How to grow.** The first version uses discrete body revisions. Rebuild only the
changed placement. Test the occupied volume swept between revisions, including
attached riders and structures. Reuse the movement, rights, route, reserve and
support checks. Invalidate the union of old and new bounds for collision, reach,
carving, rendering and caches. Reject stale asynchronous mesh results by revision.
Start by freezing growth of a modified region whose cuts or attachments cannot be
preserved. Allow unaffected regions to keep growing once their stable anchors and
edit mapping have tests. A blocked oak may try later. It cannot heal a player's
tunnel or grow through a neighbour's wall.

### 5. Time, persistence and scale

Use the engine's integer simulation tick (currently 60 Hz). No guest reads a real
clock. The Workshop can advance the same clock quickly. A running server continues
while a player is away. For the first release a stopped world pauses. Wall-clock
catch-up would require an explicit, recorded policy.

| Work | When to run it |
|---|---|
| Continuous | Active controls, moving mechanisms and other genuinely continuous behaviour, within the existing per-tick budgets |
| Scheduled | Germination, growth or decay at a specific future tick. A tree may ask to wake in six game hours. |
| Event-driven | Cut, immersion, use, attachment, impact or an environmental threshold crossing. Wake only subscribed objects. |
| Presentation | Wind in leaves, distant detail and interpolation. Camera position and frame rate cannot change the simulation. |

Keep a queue ordered by due tick, stable ID and event sequence. Process world actions
in session order. Sample context at a specified point in the tick. Order concurrent
requests for the same space or resource, rechecking after each commit. Child events
wait until at least the next tick. Persist pending work, cancellation generations,
deferred work order and any fairness cursor. Bound event fan-out and retries per
object, owner and world. Collapse equivalent notifications only when their semantics
permit it. A sleeping object should require neither per-frame polling nor a resident
WASM instance.

For distant trees, compute elapsed growth analytically only when the author can
demonstrate equality with stepped updates over the same recorded inputs. Otherwise
process scheduled events normally. Do not fast-forward a drought as six wet months.
Keep untouched forest placements reproducible from landscape seed, position and
definition hash. Give each a stable identity. Materialise its record before any
persistent interaction or autonomous change. Persist removals so felled trees cannot
reappear when a tile reloads.

Persist the world clock and the facts needed for the next event in ordinary saves,
live snapshots, checkpoints and hashes. Restore clocks before scheduling. Include
pending resources, ancestry, edits, anchors and durable state. Keep cache contents
out of hashes. Use one transition function for solo and sessions. Record the ordered
cause and verify its effects on replay. Replaying a tick must never also apply its
outputs a second time. Replicas wait for authority on lifecycle changes. Undo a cut
and its consequences together when permitted. Refuse an undo that would erase
another player's subsequent work. Undo never rewinds the whole island clock.

### 6. Workshop, Blender and the Gallery

**Find or make.** Inspect an object under the cursor or describe one in the
Workshop. Search the local Gallery by name, tags, capability, size, site and license.
Offer an existing item with parameters, a permitted remix or a new creation. A
parameter change such as initial age or maximum height should need no model call.
A different growth rule may warrant new code. Keep the creator in control of which
route to take.

**Agree on observable behaviour.** Turn the request into a short brief with examples,
parameters, expected transformations and tests before generating Rust. For “a willow
that grows near water”, plant two copies with the same seed in wet and dry plots.
Advance equal time, measure the growth difference, cut both and check which fragments
can regrow. Show unsupported requests explicitly. AI cannot add a new law of physics
by describing one in a manifest.

**Build and try.** Extend `plateau make-element` and `plateau check-element`. Supply
the SDK guide, selected site facts, permitted source and test failures. Build with
the pinned toolchain in an isolated work directory with only approved inputs,
bounded resources and no network or credentials. Keep generation separate from
compilation and execution. Do not execute generated host scripts or arbitrary
build hooks. Limit repair rounds and expose the last diagnostics. Failed drafts
stay private. A passing draft opens in a disposable world with time controls,
both player sizes, water, obstacles, tools and an event inspector. The creator
can edit, retry or discard it before placing or publishing.

**Optional Blender input.** Start with a data-only export of a model via GLB.
Normalise units, axes, transforms and winding. Map named parts, pivots, solids,
decoration and anchor markers into SDK mesh data. Let the creator confirm what
AI inferred. Check material mapping, scale, counts, finite values and collision
before embedding the validated data in the same WASM build. Reject unsupported
features with a specific explanation. Begin with static meshes and discrete growth
stages. Investigate rigs and morphs later. Keep editable source as optional
authoring material. Never execute Blender scripts from a Gallery upload. A player
needs only the checked module to use it.

**Publish a version.** Keep `catalog/<sha256>/` with the module or blueprint, manifest,
pictures at both sizes, short replayable trial and check report. Record the author,
license, parent hash, allowed reuse, contract, compiler and SDK revision, parameter
ranges and units, forms, sizes, bounds, materials, capabilities and measured costs.
Keep source for reproducible builds and authorised remixing. Make prompt history
private by default. Label author descriptions separately from properties observed
in versioned tests. A publisher cannot grant a capability by editing a tag.

**Capture a build.** Select the pieces and excavation boundaries, choose an origin
and preview exactly what will be shared. Turn a handmade staircase, a carved room
or a working machine into a blueprint without AI. Offer to parameterise it for
another slope or character size. Export only authorised design data. Replace
references to the original site with named requirements. Exclude occupants,
inventory, private state, ownership and unrelated edits. If two edits cannot be
separated safely, ask the player to narrow the selection or redraw the volume.

Index materials, tools, characters, Smart Elements, assemblies and terrain designs
in the Gallery. Store reusable assembly and terrain designs as blueprints. Offer
behaviour extensions such as wear or regrowth as permitted revisions compiled
into the target's checked WASM. Show dependencies, reuse rights and required work
before placement.

**Use it again.** Rebuild the local search index from the entries. Resolve saves by
hash even if the original folder was renamed. Keep metadata revisions separate
from executable identity. Check the bytes on every load. A missing version names
the exact entry needed. Never silently substitute the latest version. A migration
is an explicit operation on a copy with a preview of changed states, anchors, cuts
and dependants. Preserve the old world if it fails.

**Share it.** A server checks the exact artifact and runs its own tests before
administrator approval. World rules still decide who can place or operate it and
where. Keep private trials on the maker's own permitted land. Transfer missing
approved bytes by hash before applying a placement or joining a world that needs
them. Test offline use from cache. Delisting ends discovery and new placements
while retaining pinned versions for existing worlds. Quarantine an unsafe version
with an explicit load refusal and recovery path. Show attribution and permitted
remix actions from any descendant.

### 7. The island and native construction

Keep two geometry owners. Terrain, water and carvable landforms use `Region::sample`,
`Edited<R>`, indexed, scale-stamped SDF edits and targeted chunk invalidation.
Discrete trees, tools, machines, buildings and portable pieces start in procedural
`Scene` geometry. Solids collide through `Combined`. Retain the existing promotion
path for carving a particular object in its own frame. Rendering, `Body::step` and
`reach` must observe the same result. Placing an element never rebuilds the base area.

| Scale of change | Player experience and checks |
|---|---|
| Local work | Dig, carve, build, cut, carry or place immediately, subject to the active mode, tools, mass, inventory and permissions. A tiny can still dig a tiny passage. |
| Construction | Fit, attach and assemble reusable pieces. Use native point, line and outline tools where helpful. Record one understandable operation and its consequences. |
| Landscape engineering | Preview a large tunnel or diverted channel. Estimate affected volume, materials, water, supports, routes, plots, tiny reserves and work. Show affected owners and blockers before a decision. |

Classify impact by the full affected volume, consequences and accumulated work,
including repeated small actions. A narrow cut can remove a critical support.
Recheck at commit and at each bounded stage of a long project. Reserve costs,
record progress, support stopping safely and account for completed excavation.
A project crossing someone else's land waits for the required rights. An invented
excavator submits the same requests and pays the same costs as a person. Workshop
mode may accelerate a trial within its permitted area. Terrain editing never needs AI.

#### Blueprints and assemblies

| Concept | What it records | Example |
|---|---|---|
| Smart Element | One sandboxed WASM definition with its own shape, capabilities and responses | A door that opens or a working engine |
| Blueprint | Immutable, declarative instructions for making something, with site requirements and material estimates | Excavate a room, frame the opening and fit the door |
| Project | One use of a blueprint at a site, with an owner, approved scope, progress and costs | The room is dug and the door still needs timber |
| Assembly | A group of actual placements with stable IDs, physical connections and optional coordinating behaviour | The frame, hinges and door can be repaired separately |

A blueprint has a local origin, dimensions and parameters, named anchors, volumes
to preserve and ordered steps with prerequisites. A step names its target, required
inputs and observable completion condition. It may add or remove a volume, reuse
an existing piece, place a new one, fit it or connect parts. Pin definitions and
nested blueprints by hash. Reject cycles, missing dependencies and excessive
expanded depth, step count, volume or cost before starting. A blueprint contains
no executable code. An assembly can use a checked Smart Element as its controller.

A car can start as one Smart Element or be assembled from a chassis, engine,
steering, seats and wheels. A later revision can turn the engine into a removable
placement. Map its state, mass and connections once and retire the original
internal part in the same transaction. Removing it disables drive. Replacing it
with a compatible engine restores drive without rebuilding the car. Grouping
pieces grants no ownership or physical attachment by itself.

#### From design to work

1. **Survey and preview.** Players can sketch a design, reuse one or ask AI to
   adapt it using permitted site measurements. Show a transparent overlay of
   cuts, additions, supports and protected spaces, with material quantities,
   work estimates and conflicts. Let the player change dimensions or materials
   and approve only selected stages. A preview has no world effects.
2. **Choose who does each step.** Work freehand, follow the overlay, delegate
   selected steps or approve the entire build. The engine can complete approved
   work without further manual strokes where world rules allow. Pause between
   operations, take over by hand, revise the remaining plan or hand it back.
   Recognise a hand-built step by its result, including support and fit.
3. **Use one physical path.** Resolve approved steps into bounded native
   [world actions](engine/src/live/action.rs) through `World::apply`. A shovel
   stroke and a planned excavation both subtract from the composed SDF. Carve
   a portable object in its local frame. AI may specify complex volumes. The
   engine applies edits and regenerates affected meshes. Never overwrite the
   existing mesh or regenerate the base area to complete a plan.
4. **Recheck and record.** Validate reach, tools, support, occupants, rights
   and resources at execution. Commit each operation with its cost and progress
   exactly once. Record resolved operations for deterministic replay without AI.
   If a player changes the site, remeasure remaining work, preserve completed
   steps and require renewed approval for changed impact or cost. Pause on
   conflicts. Cancellation releases unused reservations and leaves completed
   work in place. Apply normal undo rules to any requested reversal.

World rules set the price of execution. In a **creative** world a player may
authorise instant construction with supplied materials. In a **survival** world
the same plan needs real wood, stone, tools, time and labour. Players can use
timber from a felled oak, salvage a beam or put an excavator to work. Count
an existing beam once. Charge only for new work and account for spoil, recovered
material and waste. Neither mode bypasses protected land or occupant checks.
Switching between a shovel and a machine changes throughput and cost. It never
requires an AI call.

#### The Hobbit house

Ask for three rooms in an existing hillside, with a round wooden door, fireplace,
chimney and windows facing the lake. Keep the handmade staircase and a nearby
tiny dwelling. Have the Workshop propose excavation volumes, stone foundations,
timber supports and floors, fitted openings, furniture and a bill of materials.
Sequence temporary supports wherever digging first would cause a collapse.

**Acceptance demonstration.** On seed 1, delegate the entrance and two rooms,
dig part of the third by hand, then resume automatic work. Fit the door manually.
Disconnect AI, reload, widen the bedroom with a shovel and add a secret passage.
Walk through at both sizes. Verify collision, reach, supports, retained edits,
material totals and the neighbours' safety. Capture the finished design and fit
it to a second hill. Require a fresh survey and new identities. The original
home, its owners and contents stay where they were.

### 8. Limits and failure behaviour

Retain one sandboxed module per executable definition with zero host capabilities. No filesystem,
network, host clock, threads or ambient randomness. Supply only versioned data.
Keep `wasmparser` checks, Wasmtime fuel and memory caps, checked ABI reads and
finite, bounded scene and command outputs. Validate every runtime revision and
descendant as strictly as initial creation. Keep Bevy in `play/`. Guests use
`plateau_sdk` math and noise. Engine computations use `math`, `least` and `most`.

I0 should measure the following **provisional** additional limits against the oak and
a second unrelated module before freezing them. Keep them in engine constants,
with tests at the limit and one beyond it.

| Resource | First trial limit | On exhaustion |
|---|---|---|
| Authored durable state | 4 KiB per live placement | Refuse the new state before allocation or mutation |
| Forms and anchors | 32 forms per definition, 64 active anchors per placement | Refuse an invalid declaration or revision |
| Observation results | 16 local samples or neighbours per callback | Stable truncation with an explicit incomplete flag |
| Scheduled work | One replaceable wake per placement, minimum delay one tick | Coalesce wake requests, reject invalid deadlines |
| Voluntary offspring | At most 4 per response, subject to tighter world, plot and owner limits | Refuse excess before spending resources. Physical fragments have separate split budgets. |

Meter work done on behalf of guests as well as guest instructions. Include sensing,
new geometry, graph updates, retries and child creation. Set measured global and
per-owner ceilings for callbacks, state bytes, queued events, birth rate, descendants,
live bodies and rebuilds per tick. No unbounded queue or chain of same-tick calls.
Use deterministic work counts for simulation decisions. Use elapsed time for
profiling only. Expose denied actions and exhausted budgets in the inspector.

#### Bounding autonomous changes

**A world left running must stay playable even if a module never decides to stop.**
Fuel limits one call. Even cheap calls can add up to a forest that fills the
island. Before enabling any autonomous effect, define what it can change, where,
how fast and how much can accumulate. The engine measures the result and refuses
effects without such a rule. Apply this to generated and handwritten modules,
including ones that passed every Workshop trial.

The [trial oak](elements/growing-oak/element.rs) stops at 3 m. Independently,
the [host](engine/src/wasm/life.rs) advances staged revisions one form at a time
through at most 32 forms. [Growth checks](engine/src/live/growth.rs) already
limit the revised solid span to 4 m. Keep those protections while adding three
checks on what the world would contain after each action.

| What must stay bounded | Proposed rule |
|---|---|
| One placement | At planting, take the tightest of the requested mature dimensions and the engine, world, site and player limits. Fix the resulting box relative to the planting point in world metres. Check all transformed geometry, including roots and non-solid foliage, at placement and every revision. Growing a centimetre at a time never moves the box. |
| A whole grove | Limit total footprint and live population per tile, owner and world. Reserve a share of each tile for players, including in the wilderness. For the trial, sum each tree's horizontal bounding rectangle clipped to each touched tile, rounding outwards on a fixed grid. Count overlapping crowns separately. Protect routes, homes and reserves even when capacity remains. |
| Repeated effects | Limit the rate of new growth, births and other work by simulation tick. Time can replenish a rate allowance. Occupied space stays charged until actually freed. Give lasting effects such as automated excavation a finite approved area and total work allowance across all steps. |

Show the maximum reach and permitted spread before planting. A maximum grants
no reservation. Recheck rights, current occupancy and the full sweep of riders
at commit. Update each affected tile's usage atomically with the action, in
session and wake order. A tree cannot spend a neighbour's spare capacity.
Keep descendants inside the approved spread area and share the original family's
population and space limits across generations. Splitting, replanting, changing
owner or upgrading a definition must account for surviving pieces and cannot
silently grant more room. Require fresh permission to expand the area.

On a hard limit, reject the whole proposal and park that placement's autonomous
work. Players can still climb, cut or remove the tree in its last accepted form.
Show the reason, for example “Tree would grow to 3.01 m. This site allows 3 m.”
Keep bounded retries for temporary obstructions. Let the owner or world operator
pause a whole lineage and resume it through the same checks. Persist limits,
usage that cannot be derived, and pauses through saves, joins and replay.

## Implementation order and acceptance tests

I0 records the baseline and design examples. I1–I4 deliver the first local creation loop. I5–I7
prove that independent creations can live together and be shared. I8–I9 address
island scale and major landscape interventions. Each milestone includes negative
tests, replay and a demonstration before closing it.

### I0 · World foundation review and contract design

**I0 review complete, 2026-12-17.** The baseline keeps the current contracts
and saves. The tests below reproduce the relevant [world behaviours](WORLD_PLAN.md)
and exercise proposed changes in reference models. I1 starts the live implementation.

**Record the physical baseline (F–I, N, O and R).**

- [x] Record seed 1 with a person and a tiny. Place the existing oak, cut twice,
  carry a piece, float it, carve a 2 cm cavity, undo, redo, save, reopen and
  replay. Cut a [bench](elements/bench/element.rs) as a second control and record
  what happens to its two seats. Keep input versions and baseline expectations.
- [x] Add permanent [world graph checks](engine/src/laws.rs) alongside the
  [machine replays](engine/tests/machines.rs). Compare hashes at every recorded
  checkpoint and check physical consistency after settling. Track the known
  boat/car overlap and quadcopter penetration with isolated reproductions.
  Fail on new violations.
- [x] Reproduce a refit (`live/refit.rs`, taken out on 2026-12-27) erasing a local carve, a hill
  burying a bench and a removed lake restoring ground around an occupant. Specify
  the I2 rule for refits, growth and native edits, including indirect falls
  across a boundary.
- [x] Compare a saw cut with separation through a carved mask. Specify which
  declared parts, anchors and actions survive on each connected piece. Record
  mass, displacement, resources, ownership and locks before and after each split.
  I3 must account for hollowed material and prevent duplicate capabilities that
  depend on a single surviving part.

[Physical baseline, 2026-12-17](docs/ISLAND_BASELINE.md) ·
[Seed 1 recording](engine/tests/machines/island.rs) ·
[Final save](engine/tests/corpus/machines/island-final.plateau)

The headless tests reproduce today's failures. Resolve shared collision faults
before I2 and any vehicle-specific remainder in I5. I2 must check the composed
surface, swept space, attachments and neighbouring claims. Preserve work and
occupants or refuse the whole change.

The same bench lost both seats after sawing and offered both on a
detached middle piece after carving. That piece also kept the whole bench's
mass. Check every future form against the material that actually survived.
The [oak and lamp examples](docs/ISLAND_LIVES.md) now cover the first contract
review. The [character and shovel review](docs/ISLAND_TOOLS.md) follows one
held copy through an upgrade, breakage and repair. The [house review](docs/ISLAND_HOUSE.md)
checks a restart during excavation and replacement of a fitted door.

**Design the contracts for change (L, U and X).**

- [x] Write the new wire records and canonical state examples as design fixtures.
  Walk a growing tree and a non-tree example, a lamp that consumes stored energy,
  through the same transitions. Specify units, indices, failure codes, budgets,
  simulation time, durable state, wake order and cold restart behaviour.
- [x] Model the [character and shovel revisions](#evolving-existing-characters-and-objects)
  as independent fixtures. Specify hand and grip matching, hold, release, use,
  breakage and repair. Distinguish an authored revision from a state change
  during play. Include a plain player, an inert prop and an unchanged second copy.
- [x] Define how the world resolves a tool's allowed materials, action size,
  rate and cost, plus material density, friction and hardness. Keep the physical
  bases and bounds in the engine. Pin creator-defined values by hash for replay.
  Show how the shovel requests an existing SDF edit without gaining unrestricted
  access to terrain or requiring AI during play.
- [x] Specify selected upgrades, defaults, state conversion, rollback and
  refusal. Walk through adding wear to an already held shovel, removing a busy
  hand and upgrading a carved oak with a home attached. Preserve the old version
  for other users. Document which changes require a new engine operation.

[Equipment snapshot at tick 60](engine/tests/corpus/smart/held.json) ·
[Executable examples](engine/tests/redefinitions.rs) ·
[Limits and migration rules](docs/ISLAND_TOOLS.md)

The reference model passes all 20 character, shovel and size combinations.
It uses native garden strokes and the saved island stump. Equipment, the
home attachment and upgrades remain test fixtures. The existing machine
recordings replay unchanged.

**Review construction and budgets.**

- [x] Before changing the WASM contracts, write a canonical house blueprint,
  a partially completed project and an assembly with one replaceable part.
  Map each step to native actions, prerequisites, completion checks, material
  quantities, labour and salvage. Set limits on expanded nested designs.
  Compare manual, guided, mixed and automatic builds under both world policies.
- [x] Measure callback fuel, geometry sizes, saved bytes and current tick cost.
  Inventory every reader of placement and character data, including histories,
  returned objects, inspector, checkpoints and network messages. Review element,
  character and save version changes together.

[Half-dug house](docs/ISLAND_HOUSE.md#the-room-in-the-bank) ·
[Project 12 in its save](engine/tests/corpus/house/partial.plateau) ·
[Construction tests](engine/tests/construction.rs) ·
[Costs and reader review](docs/ISLAND_REVIEW.md) ·
[Measurement program](engine/examples/island_costs.rs)

All four scripted routes finish with the same save within each policy. Dig
the back half next. Keep the stone steps and the tiny home's reserved space.
Survival still needs 956 labour ticks, six timber and seven stone, including
six stone reserved for the post. The I0 bill was drawn up by hand. Since I4 the engine reckons it.
The seed 1 house with real tools, occupants and hauling remains an I5 test.

Two character changes account for 1,343,122 bytes of undo history in a
1,368,989-byte checkpoint. Measure compact history before adding upgrade
records. The review also fixed attribution after anonymous edits and kept
returned modules pinned. Neither fix changes a contract or the save format.

**Window replay, 2026-12-17.** The [26 island actions and five house actions](docs/ISLAND_BASELINE.md#window-replay)
ran in the release player. Clock lines had moved the camera to the origin.
After the [viewer fix](play/src/replay.rs) the last view stayed beside the
split bench. The green door appeared above all three treads. The pack still
held 38.7 tonnes of excavated soil. (Since I5 what no one could carry lies where it was
dug, still theirs, and does not weigh on them.)

**Local checks.** All 69 non-player workspace targets completed across resumed
runs (550 passed, four ignored). The release player passed 23 tests. The
release machine and network suites passed seven each. A parallel debug
driving test exceeded its 30-second limit under load. Both network runs
passed serially with the original limit. The machine recordings were
regenerated and replayed without a diff. The regenerated seed 1 landscape
matched the recorded SHA-256. Cross-machine confirmation remains with CI.

**Exit tests.** Existing recordings replay unchanged. Each known physical failure
has a named reproduction and a milestone for its fix. From saved data alone a
reviewer can predict the oak's and lamp's next events and explain which character
can hold or use each shovel version. Given a half-dug room and a handmade
staircase, identify the next legal step, what must be preserved and what remains
to pay. Every missing behaviour has a failing or pending test. Review these
examples before changing either WASM interface.

### I1 · Durable lives, events and a deterministic scheduler

Depends on I0. Work in `sdk/`, `engine/src/{check,wasm,compose,edit}.rs`,
`engine/src/live/{action,moves,clock,state,log,history}.rs` and `session.rs`.

**I1 local verification, 2026-12-18.** The first live element is the
[sleeping acorn](elements/seed/element.rs). Open the [tick 59 save](engine/tests/corpus/smart/seed-59.plateau)
and advance one tick. Placement 1 changes from dormant to germinated, keeps its
shell and goes to sleep. Its guest is discarded after every call.

The [brass work lamp](elements/lamp/element.rs) starts with 300 mJ. The
[tick 90 save](engine/tests/corpus/smart/lamp-off.plateau) keeps it switched
off with 210 mJ left. In the garden, face the red switch at (27.2, 0.11, 48.14)
from the positive Z side and press F. It should light for 210 ticks. To try
this without overwriting the recording, run

```bash
mkdir -p target/saves
cp engine/tests/corpus/smart/lamp-off.plateau target/saves/try-lamp.plateau
cargo run --release -p plateau-play -- --save target/saves/try-lamp.plateau
```

The [garden gauges save](engine/tests/corpus/smart/garden-gauges.plateau)
opens one tick before both gauges read again. From the south bank of the
pond, look for the striped staffs at (22, 41) and (22, 44) in X and Z.
Aim at each and press `Shift+I`. The first stands in water up to the eighth
mark. The second stands on dry ground.

```bash
mkdir -p target/saves
cp engine/tests/corpus/smart/garden-gauges.plateau target/saves/try-gauges.plateau
cargo run --release -p plateau-play -- --save target/saves/try-gauges.plateau
```

- [x] Replace the region contract and save format. Add inert SDK defaults, checked
  form and parameter declarations, versioned counter helpers, bounded authored
  state, and clean calls for initialization, validation and state-only responses.
  The extra `validate-life` export checks a saved record without starting it again.
- [x] Run state-only wakes from the solo and session clocks, keep their order and
  cancellation in saves, hashes, checkpoints and undo. Show form, next wake and
  last refusal in the save inspector. See [schedules](engine/tests/schedules.rs),
  [lamp trace](engine/tests/smart.rs) and [failure cases](engine/tests/smart_limits.rs).
- [x] Connect the lamp's placement balance, use anchor and light to the world.
  Check reach and obstruction using the actual switch. Check the debit,
  deadline and light command independently of authored bytes. Restore the light
  from the committed form. Show the balance and last commit in the inspector.
- [ ] Connect the body and partition exports as I2 and I3 introduce their
  physical checks. Refuse unsupported effects in the meantime.
- [x] Limit scheduled wakes to eight per owner and sixteen per tick worldwide.
  Count failed calls. Keep deferred work in order across a restart, rollback,
  late join and ownership change. Measure the seed and lamp at the global limit.
- [x] Let the owner retry a stopped element after two refused wakes. Aim at it
  and press `0` to queue one more attempt. Check stale and duplicate requests,
  save, replay, the owner limit and a late join in [smart_limits](engine/tests/smart_limits.rs).
- [x] Deliver bounded local water readings at placement and on wakes and uses.
  Check wet, dry and unavailable points and measure fuel and sample counts.
  See the [water gauge](elements/water-gauge/element.rs) and
  [observation tests](engine/tests/observations.rs).
- [x] Subscribe fixed bodies to immersion at one required water probe. Index
  sleeping sites, coalesce changes and measure detection and delivery under
  the existing wake limits. See the [cotton wick](elements/wick/element.rs).
- [x] Use the same switch transition for solo play, logged presses and sessions.
  Check a press and duplicate delivery on two clients at a deferred wake's deadline.
- [x] Give switch presses priority over scheduled work at the same tick, even
  when the lamp is the only placement due. Check cancellation, refusal and
  multiple presses in order across grouped frames, replay and two replicas.
- [x] Order immersion events after player input and before ordinary wakes
  within each admitted batch. Check simultaneous deadlines and duplicate
  packets in [schedules](engine/tests/schedules.rs).
- [x] Persist project IDs, blueprint hashes, site bindings, approved scope,
  step progress, reservations and costs. Track assembly membership, component
  IDs and graph connections. Restart between steps and retry the last operation.
  Verify no duplicate placement, excavation, debit or reward.

**Local checks for construction.** The [half-dug house](engine/tests/corpus/house/partial.plateau)
keeps project 12, its approved steps and its bill. The [recorded inputs](engine/tests/corpus/house/project.jsonl)
finish the back room, place the post and fit the door. Reopening before each
retry kept seven terrain edits, two placements and exactly the soil credit
of the manual build. All four routes matched the reference after every step
in both modes. A late join, duplicate delivery, rollback, undo and redo kept
the same receipts and graph links. The [house guide](docs/ISLAND_HOUSE.md)
shows how to inspect and replay the remaining work. Survey and design
expansion used fixtures until I4. Labour ticks and materials are design units
until the physical work in I5.

**Local checks for the seed.** The session test starts at tick 59. Ann receives
the tick twice, Bea joins through the older checkpoint and its subsequent lines,
and Cal opens a fresh checkpoint. All three match the server's hash at tick 60
with one germination and no pending wake. Solo replay records elapsed ticks even
on otherwise idle frames. During window replay the log owns the clock until
control returns to the player.

**Local checks for the lamp.** The world test runs to exhaustion after a
restart, a checkpoint join and solo replay. The lamp keeps its balance through
a move and removal followed by undo. The two replicas agree when the first 16
wakes fill the tick and a press cancels the last wake. With only the lamp due,
a press at tick 60 leaves 240 mJ, generation 2 and no wake. A refused press
leaves the wake to run. A second guest accepts
its own unpaid burn, changed light ID, excess brightness and missing deadline.
The host refuses all four. An interactive playthrough is still pending.

**Local checks for reactivation.** Nine lamps belonging to Ann failed twice.
Ann requested retries in reverse ID order. Reloading before the wakes kept
all nine dark. Lamps 1–8 lit at tick 122 with 178 mJ each. Lamp 9 followed
at tick 123 with 177 mJ. The replay matched the final world hash. A separate
session checked duplicate delivery and a join between the request and its
wake. A guest that trapped again stayed stopped. Reproduce the saves and log
under `target/tmp/reactivate` with

```bash
cargo test --locked -p plateau-engine --test smart_limits reactivation_shares
cargo run --locked -p plateau-net --bin plateau-replay -- \
  target/tmp/reactivate/parked.plateau target/tmp/reactivate/retry.jsonl --root target/tmp/reactivate
```

**Local checks for water.** Aim at a gauge and press `Shift+I` to see its
last committed form and next wake. Each of its 16 marks has a probe. Moving
a doubled, rotated gauge into a narrow column and filling the second mark
with stone left marks 1 and 3 wet at tick 60. A restart at 59 with a tiny
viewer, grouped frames and a replica receiving the tick twice agreed.
Removing a placed lake dried the gauge on its next wake. Beyond a finite
atlas the gauge reported `incomplete` until a new tile supplied dry land.
Required readings outside the atlas refused placement or triggered a retry.
The [authoring guide](make/ELEMENT_GUIDE.md#reading-water) lists the trial
limits. The gauge uses the existing region interface.

**Local checks for immersion.** The [tick 59 save](engine/tests/corpus/smart/wick-59.plateau)
starts one tick before a wet wick would soak through and a lamp would spend
energy. The [recorded inputs](engine/tests/corpus/smart/wick-dry.jsonl) move
the wick onto the bank and switch the lamp off at tick 60. The wick dries
with zero completed soaks. The lamp keeps 240 mJ. Neither has a timer left.
Grouped solo frames, replay and a replica receiving the same tick twice agree.
Aim at the wick and press `Shift+I` to see the last reading and pending check.

```bash
cargo run --locked -p plateau-net --bin plateau-replay -- \
  engine/tests/corpus/smart/wick-59.plateau engine/tests/corpus/smart/wick-dry.jsonl --root .
```

Flooding 19 wicks admitted eight each for Ann and Bea on the first tick.
Ann's two remaining wicks and Cal's one followed on the next tick, even
after a restart. The next 58 ticks sampled no points. In 51 release runs
with 16 wicks, detecting the changed basin and marking sites took 6.71 µs
at the median and 14.26 µs at the 95th percentile, with no guest calls.
Delivery took 2.01 ms and 2.28 ms respectively for 16 samples, 49,568
lifecycle fuel and 309,856 sampling fuel. Reproduce with

```bash
cargo test --locked --release -p plateau-engine --test schedules measure_immersion_work -- --ignored --nocapture --test-threads=1
```

**A rollback found in multiplayer.** A player stepped out from under a
gauge. A second player's client updated the walker's position in its
rollback snapshot but kept the old support link. A later rollback brought
the link back and the next step disagreed with the server. Only unchanged
walks now use that shortcut. The [session regression](engine/tests/session.rs)
reproduces the same problem with a log and forces a rollback on that step.

**Local checks for scheduling.** A full scan of 40 placements with more owners
than slots gave the same order as the indexed queue. A neighbour progressed
while another owner's calls trapped. In 51 release runs on this machine,
each group of 16 wakes in the garden used identical fuel and sample counts.

| Element | Median | 95th percentile | Lifecycle fuel | Sampling fuel | Points sent to guests |
|---|---:|---:|---:|---:|---:|
| Seed | 1.28 ms | 1.54 ms | 52,656 | 0 | 0 |
| Lamp | 1.34 ms | 1.51 ms | 52,608 | 0 | 0 |
| Water gauge | 2.03 ms | 2.42 ms | 68,288 | 1,224,256 | 256 |

These measure one `Advance` at tick 60, excluding setup, rollback, ordinary
scripts and drawing. Seams and overlapping SDF elements can require more
queries per point. The scheduler uses counts for every decision. Reproduce with

```bash
cargo test --locked --release -p plateau-engine --test schedules measure_scheduled_work -- --ignored --nocapture --test-threads=1
```

All carried modules rebuilt. All seven creations in `made/`, the seed, lamp,
gauge and wick passed their checks. The 17 kept saves use version 7 and all
34 module references match. All 17 opened under strict module checks.
Version 7 replaces version 6 and stores construction projects alongside the
water readings and pending comparisons.

The workspace run excluding the player passed 600 tests with six ignored.
Release runs passed all 26 player tests, eight network integration tests,
11 construction tests, 27 support tests and seven machine tests. Clippy
passed for the engine, player, network and inspector with warnings denied.
The rebuilt seed 1 landscape and its preview matched their original SHA-256
hashes. After replay, the save version changed the world hashes in four
machine recordings and the support save digest. The action logs, terrain
samples and chunk hashes stayed the same.
Cross-machine confirmation remains with CI. Interactive checks are still pending.

**Exit tests.** Save one tick before germination. Restart, join late, evict and
recreate the guest, and replay with different frame grouping. Each run produces one
germination and the same durable state. Switch the lamp off and prove it spends no
energy while asleep. A rejected or trapped response cannot leak a mutation. Duplicate
notifications, a removed parent with a queued wake and a wake storm stay bounded.

### I2 · Physical growth and stable attachments

Depends on I1. Add a carried `elements/growing-oak/` fixture and extend composition,
scene collision, movement, graph updates, carving and `play/` presentation.

- [x] Plant two seeds in a controlled wet and dry site. Add time, water and
  occupancy inputs, a reproducible growth curve and discrete solid revisions.
  Keep a third mature tree static through parameters.
- [x] Give the oak a stable branch anchor. Move one attached platform with it.
  Block the step for a rider, a locked deck, a stone midway through the lift
  or a reserve that only the moving attachment would enter.
- [x] Offer climbable anchors. Attach a rope and tiny dwelling. Exercise
  both a legal move and a blocked one with the whole assembly.
- [x] Preserve pruning and local edits, rebuild affected objects only and expose
  moisture, stage, blocking reason and next wake during Workshop trials.
- [x] Record when each stage began, and expose the object's age.
- [x] Enforce [growth limits](#bounding-autonomous-changes) at planting and
  revision. Test an exact fit, a centimetre over after several legal steps,
  an oversized initial mature form and a crown made entirely of scenery.
  Verify refusal leaves the deck, collision, stock and neighbouring lives intact.
- [x] Close I0's refit, terrain occupancy and shared collision cases. Verify
  reach, support and permissions after settling, including across plot edges.
- [x] Execute a small fixed room plan through native actions. Preserve a
  pre-existing staircase, fit a door and extend the room by hand. Block a
  conflicting cut near a tiny dwelling before it can remove support.

**First controlled trial, 2026-12-19.** The [growing oak](elements/growing-oak/element.rs)
uses the existing lifecycle interface. At the [tick 60 save](engine/tests/corpus/smart/growing-oak-60.plateau),
one wet seed has a 25 cm shoot. It reaches 3 m at tick 120. The dry
seed keeps asking for water, while the mature control never wakes.
[Growth tests](engine/tests/growth.rs) compare the scene, mass, rays and
standing height at both sizes. They exercise single and grouped ticks,
restart, solo replay, rollback, undo, redo and a late join.

**Branch trial.** The [platform](elements/branch-platform/element.rs) rests on
anchor 7. Its declared tie carries that ID across saves. In the
[tick 119 recording](engine/tests/corpus/machines/grove.plateau) a tiny
stands on the deck. The tick 120 wake leaves the oak, support and deck
where they were. After the tiny [walks away](engine/tests/corpus/machines/grove.jsonl),
the tick 180 retry raises the deck 93.75 cm. The old bough remains as a step.
The [machine test](engine/tests/machines.rs) also records walks, terrain samples
and chunks. In the window, use [the fitting and tying controls](make/ELEMENT_GUIDE.md#supporting-a-platform-and-what-rides-it)
to attach another deck.

The [growth tests](engine/tests/growth.rs) also check a tiny off the author's
probe, a locked neighbour and a plot boundary. A stone midway through the
lift misses both endpoints and the new wood. It blocks the deck and oak
together. A longer deck sweeps a reserve beyond the crown. The same deck
can rise on unrestricted land, and the short deck clears the reserve.
A local cut in either the sapling or the deck survives refusal and restart.
Undo and redo after growth put the platform back on the higher tip.

Replay the blocked step and retry with

```bash
cargo run --locked -p plateau-net --bin plateau-replay -- \
  engine/tests/corpus/machines/grove.plateau engine/tests/corpus/machines/grove.jsonl --root .
```

The [body check](engine/src/live/growth.rs) accepts additive material on a
rooted placement and one same-owner rigid attachment. Conservative bounds
can block a clear gap between branches. Carved bodies keep their edits and
wait. Metered growth, climbing and multiple attachments remain pending.

All 13 growth tests and eight machine tests passed locally in release.
The replay matched all 18 lines. Both elements passed `check-element`,
the 27 play tests passed and engine Clippy passed with warnings denied.
Interactive play and confirmation on other machines remain pending.

**Rope and house trial, 2026-12-19.** `plateau:region@0.14.0` adds a
`climb` offer: a straight hold between two points for bodies of given
heights. A body within reach climbs it at walking pace while it presses
toward it, whatever its own grip, and slides down no faster than it
walks. A staged body names each hold's two anchors, and neither is a
place to mount anything. The oak offers its
trunk to the tiny from anchor 1, the root's top cap, to anchor 2, where
the bough leaves the trunk. Anchor 2 rises from 15 cm to 1 m with growth.
The [hanging rope](elements/hanging-rope/element.rs) hooks over the deck's
east end. The [tiny house](elements/tiny-house/element.rs) stands on its
west half. A tiny climbs the rope from the grass, steps onto the deck and
walks to the house's wall. A person beside the rope finds no hold.

Growth now lifts the tied rider and everything riding it as one
assembly. It checks each member's sweep and moves all or none. At the
tick 120 wake the deck, rope and house rise 93.75 cm together. A stone
that only the rope would sweep stalls the oak and the whole assembly.
Without the rope the same stone lets it grow. A tiny holding the rope
also stalls it until they let go. Bea's house on Ann's deck stalls growth
until Bea takes it away: growth moves only what the oak's owner owns.
Undo and redo put the house back on the raised deck, whether its
placement was undone, or it was removed, before or after the lift.
The [grove recording](engine/tests/corpus/machines/grove.plateau) now
carries the rope and house, and its replay checks both rise.

Surprises. Anchors must lie on the mesh surface, because the check is
unsigned. Tube cap centres give exact points. A rope that ends within 5 %
of its length above the ground also rests on the terrain and stays behind.
Clock steps are not undone, so growth now moves the positions history
keeps: those of each lifted member, and those of anything absent that
history would put back on one, however far down the chain.

Review fixes, 2026-12-19. A review of this trial found four faults, each
now covered by a test that fails without its fix. A house whose
placement was undone, or which was removed, before the lift came back
93.75 cm below the raised deck, still listed as resting on it: growth
now moves the positions history keeps. Assemblies tied at different
anchors were not checked against each other, because every moving
member was left out of the occupancy check: their sweeps may no longer
meet. A rope gave full grip against any wall near it, so a tiny climbed
stone beside the rope: a hold now helps only a body pressing toward it.
The trunk's two hold anchors were also offered as places to snap a deck,
inside the wood: the ends of holds are no longer mount points, so the
oak offers only anchor 7.

Results. 21 growth tests, 11 construction tests and 27 play tests pass.
The whole workspace run, play included, passed 651 tests in 74 targets.
The grove replay matched its log on all 18 lines. Every carried module was
rebuilt. Each area, element and character in `made/` passed its check
again. Kept saves, the house fixtures and machine hashes were recorded
again. Clippy passed with warnings denied. The forest's west seam
pictures changed when they were made again, but a build of the previous
commit draws the same pictures, so the change was already there.
Interactive play and other machines remain unconfirmed.

**Pruning and reading trial, 2026-12-19.** A carved oak now grows. Its
edits stay in its own frame and shape each new revision as they shaped the
old one. The [growth plan](engine/src/live/growth.rs) checks a revision
without changing anything. The commit then installs it and cannot fail.
For a carved body the plan builds the new solid. The commit invalidates
only the old and new bounds of that one placement.
A person cuts the tip off the sapling's bough. Anchor 7 goes with it, and
nothing can be mounted there. At tick 120 the oak matures. The old tip stays
missing at both sizes, the new bough offers anchor 7 at 1.125 m and the
crown stands 3 m high. The step changes one layer and makes one commit,
bounded by the oak's old and new solids. Undo after growth puts the tip
back on the mature oak, and redo cuts it again. A tiny's 6 mm notch in the
shoot becomes a closed hollow inside the new trunk. Its middle is air, with
wood a centimetre to either side. The pruned oak grows once through
rollback, a replica that receives the line twice, and a late join.

An edit on the oak that reaches an anchor or a rider's sweep stalls the
lift, because the wood it rested on has changed. A notch in the side of the
flat tip, below the deck, lets the deck rise. A notch under the deck's edge
stalls it. A carved rider still waits. Its seat is checked against drawn
solids, and a carved body hides those from a small viewer. The check could
then differ by viewer, so this needs an SDF seat test before carved riders
can move. A saw cut still retires the oak. Resprouting the pieces is I3.

`World::reading` reports the stage, the tick of the last committed update,
each probe's value now, the next wake or retry, and a dry run of that wake. The dry run uses
the scheduler's own check at the wake's tick and returns either the stage it
would commit or the reason it would be refused, such as "growth space
occupied", "an edit on the body reaches anchor 7's way" or "a carved rider
waits". The dry run counts the window's player where they stand, as the
scheduler does on a solo world they have not joined. Reading leaves the
world, its players included, as it was, and needs no save change. Shift+I in
`plateau-play` shows it, for example: *Growing oak - sapling, updated 59
ticks ago (tick 60), next wake at 120, now wet, now space clear, then mature oak*.

Surprises. No record keeps when a stage began. The last update is not that
tick: a dry acorn's wake at 60 leaves it an acorn and still counts as an
update. Age stays open above. It needs the module's state or a save change. The water gauge has 16 probes, so the window summarises them by
kind. A trunk that grows around a notch encloses it. A tunnel made in the
terrain before the oak was carved does not shape it, so new wood could fill
such a tunnel if it is in open air within the oak's bounds. No test covers that yet.
Holds still come from the module and ignore carves through the trunk.

Review fixes, 2026-12-19. A review found four faults, each now covered by a
test that fails without its fix. The edits checked against a lift came from
the sapling's bounds, so a terrain carve in the air where the new bough
would grow cut the tip after the lift and left the deck on nothing: edits
are now taken against the revision's own bounds
(`a_terrain_carve_where_the_bough_will_grow_stalls_the_deck_instead_of_stranding_it`).
A terrain stroke that touched the sapling left a `carved into` relation,
which growth refused as an attachment. It is a record, not a tie
(`a_terrain_stroke_that_prunes_the_sapling_lets_it_grow`). The reading left
out a solo player not yet in the world's players, whom the scheduler counts,
so it promised growth the next wake refused
(`reading_counts_the_solo_window_s_body_as_the_scheduler_does`). And it
called the last update the start of the stage. It now says *updated*, and
the dry acorn's reading pins that.

Results. Five new growth tests: `a_pruned_bough_stays_missing_when_the_sapling_grows_into_an_oak`,
`a_notch_in_the_shoot_is_still_a_hollow_inside_the_grown_trunk`,
`a_cut_beside_the_deck_lets_it_rise_and_one_in_its_way_stalls_it`,
`a_pruned_oak_grows_once_through_rollback_a_replica_and_a_late_join` and
`reading_a_tree_names_its_stage_water_next_wake_and_what_stops_it`, and the
three review tests above. The old notch test, which expected a refusal, was
replaced. Three play tests
pin the new reading. No module, contract or save format changed, and the
machine hashes were not recorded again. The whole workspace, including play,
passed 658 tests in 74 targets. Engine and net Clippy passed with warnings
denied. The module map was made again for the solids that growth and routes
now build. Interactive play and other machines remain unconfirmed.

**Carved riders trial, 2026-12-19.** A carved deck, rope or house now rises
with the oak. Its seat at the anchor is measured on its own solid and edits,
which every viewer shares, not on what is drawn of it. Its sweep includes
anything added to it. A tiny cuts a 2 mm notch in the deck's top, east of
its seat. At tick 120 the deck rises 93.75 cm with the notch, which is air
at both sizes, with wood on either side. Nothing of the deck stays behind.
A tiny stands beside the notch on the raised deck. Restart, a replica
receiving the tick twice and a late join agree. Undoing the notch after
the lift takes it from the raised deck. A window cut through the tiny
house's wall rises with the deck, rope and house.

Three carved decks still wait, each with its reason in the reading. A notch
under the deck's west end takes the wood it sat on: *rider is not seated at
the anchor*. A terrain stroke that carved the deck stays where it was dug,
so the deck would leave it behind, and a terrain carve in the air on the
deck's way would cut it there: *a terrain carve reaches a carved rider*.
Bringing terrain carves along, as a fall or a driven body does, would leave
the stroke's undo removing a carve the deck now keeps. A cut rider waits
for I3.

Surprise. A tiny standing on the deck while she carved the house became
something the deck rests on. The reading named it: *an attachment is joined
to something that stays*. Walking off cleared it. Contact with a body does
not yet tell above from below. The test walks her off. The shared
collision trial below fixed the cause.

Results. `a_carved_platform_rises_with_its_notch_at_either_size`,
`a_deck_carved_at_its_seat_or_by_the_terrain_waits` and
`a_carved_house_rises_on_the_deck_with_its_window` replace the test that
expected a carved deck to wait. All 30 growth tests pass. The engine's 56
release test targets passed 563 tests with six ignored, the machine
recordings replayed unchanged and the 17 network tests passed. Engine Clippy
passed with warnings denied. No module, contract or save format changed.
Interactive play and other machines remain unconfirmed.

Review fixes, 2026-12-19. A review of the carved riders found three faults,
each now covered by a test that fails without its fix. A notch in the deck
tipped the rope, still hooked on. After the lift, undoing the notch put the
rope back 93.75 cm below the deck it was recorded on, because history was
lifted only where it named a member's current place. Growth now replays the
supports back through the undo stack. Each recorded place lifts if the rope
rested on the tied rider at its seat then, or on something that did
(`undoing_a_notch_that_tipped_the_rope_puts_it_back_on_the_raised_deck`).
A 2 mm carve with an 18 mm blend went through the rope's hook without
asking whether the rope still hung there. The graph kept it on the deck,
and growth lifted it through the air. The check now counts the blend. Three
plain 2 mm strokes, each still too small to be asked about, do the same, so
growth now also requires each carved member to touch what it is recorded
as resting on: *a carved rider no longer touches 2*
(`a_rope_whose_hook_is_carved_away_is_not_lifted`). Water added where the
deck's seat was carved away counted as a seat. The seat must now be solid
(`water_at_the_seat_holds_no_deck`). Redo entries are still lifted only
where they name a member's current place. All 33 growth tests pass. The
engine's 56 release targets passed 566 tests with six ignored, the machine
recordings replayed unchanged and the 17 network tests passed. Engine Clippy
passed with warnings denied.

**Stage and age trial, 2026-12-20.** Each life record now keeps two ticks
the host owns: `born`, when the element was planted or placed, and `since`,
when its current form began. Its age is the clock less `born`. A module
needs no state of its own for either. A wake that keeps the form keeps
`since`, as does a refused step, its retry and an owner's reactivation.
Undoing and redoing the planting brings the record back with both ticks.
Opening a save refuses a record whose stage begins before its life or
after its last update. This changes the save format, so it is now
`plateau-world 8`, which refuses version 7 with the usual message.

`World::reading` returns both ticks. Shift+I now reads, for example,
*Growing oak - sapling since tick 60, 60 ticks old, next wake at 120*. It
names a later update only when one kept the stage: *Growing oak - acorn
since tick 0, 60 ticks old, updated 0 ticks ago (tick 60)*.

Results. `each_stage_keeps_when_it_began_and_the_oak_its_age` plants
three oaks at tick 10. Single and grouped ticks give the same save, the dry
acorn stays an acorn since 10, and a tiny in the crown leaves the sapling
since 70 through its refusal. A cold open halfway agrees: the oak matures
at 190, 180 ticks old. Undone and redone, the mature control still
counts its age from tick 10. `a_stage_that_begins_before_its_life_or_after_its_update_is_refused`
covers both bad records. The six kept saves with lives were made again by
the tests that write them, and each changed only by the two ticks. The
machine recordings were made again with `PLATEAU_KEEP=1`. Their logs did
not change, only the save header and the world hashes. The fall suite's
log, SDF and chunk hashes held, and only its save SHA was pinned again. The
whole workspace, play included, passed 665 tests in 74 targets. The grove
replay matched all 18 lines. Rebuilt areas, elements and characters came
out byte for byte the same, and every creation in `made/` passed its check.
Engine and net Clippy passed with warnings denied. Interactive play and
other machines remain unconfirmed.

**Growth room trial, 2026-12-20.** `plateau:region@0.15.0` adds `mature`
to a lifecycle definition: the box, in the body's own metres before its
placement's scale and turn, that every form's whole shape stays inside,
solid or not. A staged body must declare one, and only a staged body may.
The [oak](elements/growing-oak/element.rs) asks for (-1.56, -0.2, -1.53)
to (1.56, 3.7, 1.53), its widest crown for any seed and its leaves' top.
The world's rule book adds `growth-room <cm>`. At planting the
[host](engine/src/live/room.rs) fixes the placement's room in world metres
from the planting point: the declared box as placed, cut to the engine's
4 m and the world's rule along every axis. The life record keeps it, so
`plateau-world 9` replaces version 8. A later rule moves no room.

Planting is refused if the first form leaves its room. Each revision
checks the whole new shape against the room before anything else. A step
out of it refuses with `Refusal::OutOfRoom`, parks without an automatic retry
and tells the owner, for example *Growing oak would grow to 3.7 m. Its
room here is 3.69 m. It has stopped growing.* The owner's retry runs the
same check. Shift+I reads *… stopped, now wet, now space clear, refused:
Growing oak would grow to 3.7 m. Its room here is 3.69 m.* Opening a save
refuses a room beyond 4 m, an empty room, a staged life without one and
an out-of-room retry scheduled beyond the next tick.

Results. `an_oak_that_fills_its_room_exactly_grows_into_it`: with
`growth-room 370` the oak matures, its leaves within a float of its
room's top. `a_crown_of_scenery_a_centimetre_over_parks_the_oak_and_leaves_its_deck`:
with 369 cm the sapling and its deck grow legally until the mature step,
which is refused. A centimetre more lets the same oak grow, and its wood
stays below 3.1 m, so only its leaves, which are scenery, stop it. The
refused oak keeps its form, state, stock, ages and room, and the deck,
drawn shape, mass and seat stay as they were. The neighbouring acorn's
life matches a world with the larger room. It stays parked through 240
more ticks and a restart. `an_oak_planted_mature_must_fit_its_room_as_planted`
refuses a mature oak at 369 cm. It also takes an acorn whose root fills
20 cm exactly and refuses it at 19 cm. `a_save_cannot_give_a_growing_body_more_room_or_take_it_away`
covers the saved room, and two new
[malformed declarations](engine/tests/smart_limits.rs) refuse a room
asked for by a body that never grows and a bad option tag. A play test
reads the parked sapling. Every carried module was rebuilt and every
creation in `made/` checked and rebuilt. Kept saves, house fixtures and
character pins were made again. Machine recordings were re-recorded with
unchanged logs, and the fall suite's save SHA was pinned again. The whole
workspace, play included, passed 670 tests in 74 targets. The grove replay matched all 18 lines.
Engine, net and SDK Clippy passed with warnings denied.

**Carving and retry review, 2026-12-20.** Four [growth tests](engine/tests/growth.rs)
cover the following cases.

- A box cut removes the same leaves during play, after undo and redo,
  and on reopening. Anchor validation compares the original stage with
  the module's scene. The deck rises equally in both worlds.
- Carving the deck out from under a hook stalls the lift even if the rope
  is untouched. Both viewer sizes check the edited surface for contact.
- Undo a notch before growth and redo it afterwards. The rope tips on
  the raised deck. Each player's redo stack now follows support changes
  forward from the current world, just as undo follows them backward.
- A save made after the owner asks a stopped oak to retry opens with
  that one request pending. The next tick checks the original room again.

The release workspace passed 674 tests in 74 targets, with six ignored.
All 43 growth tests passed. Re-recording the machine sessions left every
fixture unchanged. The grove replay matched all 18 lines. Engine, net and
SDK Clippy passed with warnings denied.

Open. The room is per placement. Grove and population limits, a plot's
own limit, player limits, rates, the preview before planting and pausing a
lineage belong to I3–I5's items. A room is checked by the corners of each
mesh's box, which is conservative for turned instances.

**Occupancy and refit trial, 2026-12-20.** Three of I0's four
[preservation faults](docs/ISLAND_BASELINE.md#i2--preserve-existing-work-and-occupants)
now refuse the whole change, and the fourth keeps the work.

- [Burial](engine/src/live/buried.rs). Laying a landform, taking one away,
  adding soil and undoing a carve each build the field as they would leave
  it before changing anything. Each player in reach is checked at mid-body
  and eye. Each solid element in reach is checked at up to 512 surface points.
  A point that was clear and would end up 1 cm, or 5 % of the element's least
  extent, inside solid ground refuses the change: *Mossy Hill would bury
  Garden Bench*, *taking Lake away would bury tiny*. Redo and undo of a
  landform get the same check. An undo leaves out what its own group puts
  back, so a tree that fell into a dug bowl stands again as the bowl fills.
  Whoever lays a landform or adds soil is still lifted onto it.
- Indirect falls. When another player holds a plot, the world is kept before
  a sculpt, cut, removal, grab, placement, drop, shove or put-back. Each fall
  it sets off is checked by the box from where it began to where it rested,
  then, as a directed cut is, by its height laid along the way it started to
  lean. A tip is made a few steps at a time, so the rest would otherwise land
  in a later Settle. Sweeping into another's plot puts the world back
  (`World::restore`) and refuses: *Oak Tree would fall into another's plot*.
- Refit. A door made again for its widened
  doorway keeps its local carving where it was made in the world, in its new
  frame, and enters the field after the widening stroke, so that stroke does
  not cut it. A stroke that cannot be carried leaves the door unchanged.
  (Superseded on 2026-12-27: a door is made for its doorway once and is not
  made again, `docs/HAND_FINDINGS.md`, G40.)

Results. `a_hill_that_would_bury_a_bench_is_refused`,
`a_lake_is_not_taken_away_from_round_a_tiny_in_it`,
`a_notch_that_would_tip_a_tree_into_a_neighbours_plot_is_refused` and
`widening_a_doorway_keeps_the_hole_carved_in_its_door` replace I0's four
`currently_` reproductions. The refused changes leave the world hash
unchanged. A notch from the far side tips the trunk away, and with the
neighbour's leave the first notch fells it into the plot. The hole stays air
after undo, redo and reopening. Two older tests did what is now refused.
In the session test, Bea now builds the stone block while Ann is away, and
Ann rejoins inside it. In the shared test, Ann's cave undo is still refused
first because Bea built on it, and the burial check runs after that check.
Of the machine recordings, only the random crowd changed. At line 111 Cal's
hill would bury Ann, and nine more refusals follow. Lines 57–110 differ only
in the SDF revision the log records for information. The whole workspace,
play included, passed 674 tests in 74 targets, with six ignored. Engine and
net Clippy passed with warnings denied. No contract, module or save format
changed. Interactive play and other machines remain unconfirmed.

The follow-up below covers settling across plot and tile boundaries.
Burial still ignores elements carried or falling, and refuses burying one's
own things too, which an earth-sheltered house will need to revisit.

**Shared collision trial, 2026-12-20.** I0's two vehicle faults and the
contact found in the carved-oak trial.

- [Vehicle steps](engine/src/live/vehicles.rs). A step asked only the
  moving body's points. The car stopped at its own limit, 3.7 cm into the
  boat, while the boat's bow lay 7 cm into the car between the car's points.
  A step now also asks the moving body's mesh solid about the points of every
  other vehicle it could reach in the drive, and a refused step takes away
  the motion that closed over them. A point already past the 1.2 % limit
  could also go a little deeper each step. A step may no longer take the
  body's deepest point deeper past 1.9 % of its size, just within the law's
  2 %. At 1.6 % the boat in `a_log_on_a_paddled_boat_goes_with_it_and_is_left_at_a_low_stone`
  stuck under the log it had left at the bar: its stern's corner rides 1.6 %
  into the log as it slips out. A body already deeper may move any way that
  takes that point no deeper.
- [Contacts with bodies](engine/src/live/relations.rs). A point touching a
  player counted as resting on them, even when the player stood on it. It
  now counts unless, let down, it is further from them. Side contact still
  holds, as `World::shake_off` expects.

Results. Every recording now checks vehicle clearance at every settled line,
not only at checkpoints, and finds none past tolerance. Only the movers
recording changed: the vehicles end near where they did, the copter on its
ledge instead of ploughing down it. The two isolated I0 poses are kept as
probes. Driven on, the boat and car never go deeper and come apart within
tolerance (`the_rowboat_and_the_amphibious_car_come_apart`). The copter goes
no deeper (since I5 `the_quadcopter_comes_out_of_the_ledge`) but stays lodged
7.5 cm into a thin stone slab, whose middle any way out crosses.
`a_carved_house_rises_on_the_deck_with_its_window` now reads *growth space
occupied* while the tiny stands on the deck, and the deck rests on no one.
The whole workspace, play included, passed 674 tests in 74 targets, with six
ignored. Engine and net Clippy passed with warnings denied. No contract,
module or save format changed. Interactive play and other machines remain
unconfirmed.

Closed by I5: a lodged body is freed, and a carved vehicle's own solid, its
cells, is asked about other vehicles' points too. Open: non-vehicle elements
are kept out of vehicles only by the vehicle's own points, as the law asks.

**Preservation follow-up, 2026-12-20.** The original room trial checked
the stairs in its test driver. Without that check the live project issued
all six receipts even with a tread missing. A delegated cut beneath another
builder’s tiny house on the bank also received credit as the house fell 40 cm.

- [Project surveys](engine/src/live/projects.rs) now record material and air
  probes at millimetre offsets from the site. The three treads each have two
  probes. The engine checks them at survey time and before and after each
  later operation, including after reload. The probes only cover the sampled
  points. The [house guide](docs/ISLAND_HOUSE.md) describes the limits.
  `plateau-world 10` replaces version 9. The WASM interface is unchanged.
- [Construction tests](engine/tests/construction.rs) exercise a missing tread,
  damage after the survey and an approved cut that would take out a tread.
  A second test places a real tiny house. Both the freehand and project cut
  are refused if they would make it fall without its owner’s leave.
- [Falling bodies](engine/src/live/falls.rs) follow their drops, slides and
  turns through held plots, rule-book plots and claimed tiles under the
  initiating player’s rights. Guarded operations check up to 32 settling
  passes before publishing the result. Unresolved work at the limit refuses
  the action. Ordinary unguarded falls can still span several frames.
  [Support tests](engine/tests/support.rs) include crossing a boundary with
  and without permission, a cascade past its limit and a failed WASM sample
  during a burial check.
- (Superseded on 2026-12-27, as above.) Door refits refuse the triggering edit when
  measuring, mapping, fitting or rebuilding fails. The scale-only door in
  [the refit test](engine/tests/fit_params.rs) used to leave a 42.7 cm gap
  after widening. The doorway and its door now keep the original world hash.

All 19 kept saves opened under strict module checks. Rebuilding the carried
modules and checking all seven creations in `made/` left their bytes unchanged.
Of the machine action logs, only `crowd` changed. At line 77 a cut would
remove support from Bea’s pillar. Later cuts would disturb Cal’s lantern and
Bea’s bench. In the session test a builder already had leave to dig under
Ann’s logs. Checking those falls in advance broke the delivery of separate
settling lines. The guard now uses the same permission check as the fall.

The release workspace run passed 678 tests with six ignored. Clippy passed
for the engine, network and inspector with warnings denied. Cross-machine
replay still awaits CI.

**Room by hand trial, 2026-12-20.** The fixed plan and the tiny home now
share one world. [`the_fixed_room_is_built_and_extended_by_hand_beside_a_tiny_home`](engine/tests/construction.rs)
starts with Bea's house in the hollow the blueprint reserves for it, 30 cm
east of the room. Her tunnel reaches it from the bank's east face. Ann then
completes all six steps by hand through `BuildStep`. She extends the room
with two ordinary shovel strokes, made outside the project.

- A 35 cm east alcove stops 5 cm short of the hollow. A 75 cm west alcove
  widens the room on the other side.
- A sunken alcove through the hollow would remove the house's floor. The
  shovel stops at the house's wood and makes a 62.5 cm stroke that leaves
  the house standing. The test undoes that stroke. In Workshop mode, the
  whole-box `Tool::All` cut is refused with the world hash unchanged.
- After every stroke the survey still finds the treads. The pillar stays
  held up, and the door keeps its `fills` and `attached_to` relations. The
  house stays where it was, resting on terrain.
- In World mode the extensions credit Ann's soil, and the project keeps its
  six receipts.
- The world reopens from its save unchanged and replays from its log to the
  same hash, in both modes.

Only the test was added. No engine code, contract, module or save format
changed. A shovel cannot reach the support check here, because it stops at
the wood first. Workshop's whole-box tool is the one cut that does. The
interactive walk-through in `play/` is still unconfirmed.

**Final review, 2026-12-20.** Four additional cases exposed differences
between a live operation, a survey and an operation restored from history.

- [Support](engine/tests/support.rs) records the crown's path even on open
  ground. After undo, a new reserve or a revoked builder role on the next
  tile blocks redo. Restoring permission restores the same landing.
  [Shared history](engine/tests/shared.rs) checks that a later settling
  line can veto the whole group before its first edit.
- [Construction](engine/tests/construction.rs) checks that a builder role
  cannot override the tiny house's lock. A freehand cut, a delegated cut
  and redo all leave the house standing. Unlocking it allows the retry.
- A stone pillar centred on a stair tread enclosed its air probe. The
  nearest triangle was still 2 cm away. Surveys now check signed distances
  inside live solid meshes. The same point can confirm stone or reject air.
- Redo checks the builder size on the reservation, survey and excavation.
  A tiny cannot redo a person's dig. The person can still retry it.

The swept boxes live in undo history. These fixes leave the save format
and WASM interface unchanged.

**Exit tests.** Fast and ordinary clock advancement agree. At every stage compare
the visible trunk with reach and collision from both sizes. Save halfway and compare
the final scene, anchors and state with uninterrupted growth. A blocked revision
leaves no invisible collision, lost attachment, buried player or filled cavity.

### I3 · Independent descendants

Depends on I2. Implement one partition operation for `live/objects.rs` and
`live/falls.rs`. Integrate `cut`, `support`, `live/declared`, graph, physics,
water, carrying, ownership and history.

- [x] Exercise the complete trunk, branch, stump and root sequence. Reassign
  capabilities using retained anchors. Handle repeated cuts and an unanticipated
  split through a promoted object's local edit mask.
- [x] Preserve rigid shape, cuts, resource totals and ancestry. Apply owner,
  lock, quota and connection rules to each result. Validate fallback fragments.
- [x] Split a tree at its growth limit. Verify that felling still works, both
  pieces remain accounted for and the stump gains no extra growth allowance.
- [x] Teach the growing oak to resprout only from its viable rooted portion.
  Prove the same protocol works for the lamp, whose detached casing cannot use
  the energy retained by its power source.
- [x] Build a support from felled timber. Dismantle, recover and reuse it.
  Distinguish releasing a joint from breaking a part. Check support, rights,
  remaining material and connections after replacement, undo and replay.

**Done, 2026-12-21.** Both `World::cut` (`live/objects.rs`) and `World::split`
(`live/falls.rs`) now route through one unified `World::partition_element`
(`live/partition.rs`) on `plateau:region@0.15.0` and `plateau-world 12`.
The save records which instances existed at the cut (`clip-at`). If an object
already has local additions, a bounded `el-sdf` cut mask partitions those too.
Later repair strokes can cross the plane. Undo, redo and reload preserve this order.

- `ObjectPhysics::compute_edited` (`engine/src/cut.rs`) recomputes surviving mass,
  volume, and tight bounds across local carves and component masks without
  double-counting; `revalidate_affordances` checks seats (3-point hip footprint +
  headroom clearance + upright/grounded check in `live/seats.rs`), controls
  (remapped seat + non-cut part preservation for carved vehicles), and climbs
  against surviving material. Occupied seats and controls block cuts, splits, and
  carves (`seat_in_use`), including redo. Undoing the first carve restores the
  original physics and seats immediately.
- `World::partition_element` invokes the guest `partition` callback with surviving
  anchors (using connected-component tie-breaking on mask splits for thin tips
  such as roots), surviving mass, and support state, enforcing stock conservation,
  inherited growth `room`, shape preservation, and switch/bulb presence, falling
  back to inert fragments on any guest trap or invalid proposal. Staged forms must
  agree with independent scene and affordance exports, inherit their grips and
  place every declared anchor on the surviving piece.
- `elements/growing-oak/element.rs` requires the root tip (`3`) and neck (`4`).
  Short and tall stump and resprout forms (`4..=11`) distinguish which pieces
  retain a climb. New wood must touch the edited stump and fit its inherited room.
  `elements/lamp/element.rs` adds `describe-body` anchors and `partition`,
  retaining settled remaining stock only on the fragment holding
  the power source (`"powered base"`, form `3` when bulb/switch are severed).
- [Descendants](engine/tests/descendants.rs) exercises the complete trunk, mask-split
  branch, low stump, 2 cm hollow, root cut, re-sawn carried log, pond flotation,
  two-size carrying, strength/permission root pulling, parked `growth-room` split,
  lamp mid-stem and hood cuts, SDK-built `partition` guests with valid controls,
  duplicated stock, unknown forms, traps, changed scenes, invalid grips and
  misplaced anchors. It also covers severed `OnCut::Anchor` relations, occupied
  seats, local additions and repairs, low root cuts, felled-timber `branch-platform/mount` dismantle/recover/reuse vs break,
  and session disconnect during settling + undo/redo/reload replay. Updated the I0
  bench control in [support.rs](engine/tests/support.rs) and the island recording
  in [machines/island.rs](engine/tests/machines/island.rs) to assert surviving
  seats and non-double-counted mass/displacement.

**Exit tests.** Cut high, low, sideways and through a branch. Saw a carried log
again after setting it down. Verify support, carrying at both sizes, flotation,
pulling and resprouting. Reject a duplicated energy reserve and invalid child
grip. Undo and redo the split, disconnect during settling and replay after reload.
The children never restore the entire tree or share mutable state.

### I4 · Local Gallery and AI Workshop

Depends on I1–I3 for release. Begin indexing existing modules during I1. Extend
`make/`, `engine/src/modules.rs`, `play/src/place.rs` and in-world inspection.

- [x] Import the current oak, fitted door and a character as search fixtures.
  Resolve executable bytes by hash. Implement inspect, search, preview, configure,
  place, remix and private publication. Rebuild the index without losing entries.
- [x] Let the creator refine a character or an existing object in the Workshop.
  Show the proposed changes, run inherited and new tests, preview a selected
  upgrade and commit or cancel it. Upgrade one carved static oak to a growing
  variant while a second stays static. Verify both after undo, redo and reload.
- [x] Implement the brief, scenario runner, build, judge, bounded repair and trial
  flow. Update [the authoring guide](make/ELEMENT_GUIDE.md). Keep a scripted
  writer for CI, following [the existing tests](make/tests/make.rs).
- [x] Preview the enforced bounds and run an unattended trial with abundant
  resources. Show which limit stopped growth and how to pause or remove the tree.
- [x] Run a real AI authoring trial for a water-loving willow and an independently
  prompted non-growing variant. Retain the prompts with permission, sources,
  validation reports, repair count, elapsed time, cost and reproducible artifacts.
- [x] Capture a handmade staircase as a blueprint. Ask AI to design the
  hillside house around it. Implement site preview, cost estimates, guided
  building, partial delegation and full local execution. Pause, finish a step
  by hand and resume offline. Compare a second build using the saved blueprint.

**Local Gallery done, 2026-12-21.** No contract or save change: still
`plateau:region@0.15.0`, `plateau:character@0.2.0` and `plateau-world 12`.

- `engine/src/gallery.rs` keeps an entry in `catalog/<sha256>/`: the module under its
  own stem (so its relations keep their names), `source.rs`, `pictures/`, a private
  prompt and `manifest.json`. The manifest keeps the author's `Authored` words apart
  from `Observed`, which is made again from the bytes (`observe`: capabilities such as
  `seat`, `climb`, `light`, `grows`, `carvable`; sizes, declared params, forms,
  materials, bounds, mass, relations, a character's facts). `verify` finds a claim
  edited by hand, and a tag never grants a capability. `revise` writes a new metadata
  revision and keeps the old one in `revisions/`. Invalid metadata options leave
  the entry untouched. Search compares `index.json` with the current entries, so it
  recovers from stale metadata, damaged indexes and repaired modules. Broken
  folders are reported and left out of the results.
- **Pinned artifacts.** Every entry records its contract and stays `experimental`.
  One built for another contract is listed as needing a rebuild and refused with that
  message, so no old bytes are reinterpreted.
- **Resolve by hash.** `modules::exact_bytes` serves saves, `ElementCatalog`,
  `CharacterCatalog`, play's first tile and the server's file list. A module whose
  folder was renamed, or whose path now holds other bytes, is read from the entry with
  the recorded hash, never a later one. A missing entry names the hash it needs.
  Gallery paths pin the executable even on first placement. Palette scans keep
  the versions already loaded by the world, including unsaved placements.
- `plateau gallery` (`make/src/gallery.rs`) can `import` (`--all` checks each carried
  and made module), `publish` (private to this machine, with a `lineage.json` naming
  the parent), `search`, `inspect`, `preview` (whole, tiny's eyes, person's eyes),
  `configure` (by declared name, within range), `place`
  (through `World::apply`, named `catalog/<sha256>/<stem>.wasm`), `remix` (only if
  reuse allows and the source was kept), `describe`, `index` and `verify`.
  Import and publication run the area laws with any saved sketch, neighbours and
  landscape. Element previews load both SDF and scene geometry in a disposable world.
  `make-element` and `make-character` offer a matching entry before asking a model
  (`--new` makes one anyway). Characters use `plateau-play --character`. A remix
  is offered only when the author allows it and the source is available.
- In `plateau-play`, the palette also lists Gallery elements, deduplicated by hash.
  `/` searches it, best first, and `Tab` cycles through the results. `Shift+I` names
  the aimed element's entry, author, license, reuse and parent.
- [make/tests/gallery.rs](make/tests/gallery.rs) covers fixtures found by light,
  door, oak, kind, capability, size and license; private prompts; reimports; index
  loss and corruption; prefix and ambiguity; tampered bytes and claims; a world reopened
  after its door, badger and garden folders were renamed or replaced; configured
  placement; a metadata revision and a fix that leave the placed oak on its hash; and
  a remix built with the pinned toolchain and published with its parent, while
  use-only and sourceless entries and failing drafts are refused. `play/src/place.rs`
  tests that search and chat each handle their own Enter key.

Surprises and gaps for the next items:

- `picture` drew only solid geometry, so previews showed the oak's trunk without its
  crown. The willow trial below put that right.
- Only lifecycle elements name their parameters (`describe-forms`). Elements that read
  free `params()`, such as the hobbit door's site params, cannot be configured by name
  yet. Named params for every element is a contract change for the Workshop item.
- Bytes alone do not tell an area from an element. `import` takes the kind from where
  the module lies, and `publish` of a loose module assumes an element.
- `net::files::is_character` still decides by folder. A Gallery character would be
  offered to the server as an element. Fix it with server admission (I7) at the latest.
- An entry records the repository's toolchain when it entered. Rebuilding its source
  to the same hash is not yet checked. Do that before entries stop being experimental.

**Selective upgrades done, 2026-12-22.** No contract or save change. One new action,
`Action::Upgrade`, names the target, the hashes of both versions and the params.

- **One thing changes** (`engine/src/live/upgrade.rs`). The owner gives a placement, or the
  character they are, another version of its module. `World::try_upgrade` works out the
  whole upgrade first and changes nothing. A version with the same solids keeps carving,
  cuts, ties and owner. One of another shape is accepted only where nothing was carved,
  cut, tied or rested on. A life is carried by form ID, and stock and room never grow.
  A static thing that gains a life begins it at the upgrade. Anything that cannot be
  carried over refuses the upgrade and leaves the world as it was.
- **Undo** puts the earlier version back where the thing is by then. **Redo** works the
  upgrade out again. Both check the recorded hashes. Replay, rollback, a guessing client
  and a late joiner all come to the same world.
- **What it changes** (`engine/src/revision.rs`) is told from the two modules' bytes:
  properties, parts, actions and tests added, replaced or removed.
- **Tests** (`engine/src/trial.rs`) are data in `tests.json`: a site, steps and what must
  then be so. They are kept in the entry's authored metadata and run at publication and
  before an upgrade. A remix is held to its parent's tests. It must name any it changes or
  drops, with a reason that is shown with the change.
- **A copy first.** `revision::propose` runs the tests, then opens a copy of the world, makes
  the upgrade, watches it for 10 s, undoes it and redoes it. Only versions made from
  what the thing is are offered.
- `plateau gallery review` shows a remix's changes and test results before it is published.
  `plateau gallery upgrade` shows a proposal for a saved world, with pictures of the copy
  if asked, and writes the save only with `--commit`. In `plateau-play`, `L` looks at the
  versions of the aimed thing and `Shift+L` at those of one's character. The proposal is
  worked out beside the window, with the outcome as a ghost. `Enter` commits, `Esc` cancels.
- **The plain player's template** is `characters/plain-person`. A test holds it to a player
  without a character, bit for bit, at three heights.
- `elements/spreading-oak` is a remix of the oak with the same trunk. In
  [engine/tests/upgrades.rs](engine/tests/upgrades.rs) and
  [make/tests/gallery.rs](make/tests/gallery.rs) one of two carved oaks becomes it and
  grows a bough over wet ground. The other keeps its bytes, shape and mass. Both are
  checked after undo, redo and reload.

Surprises and limits:

- **A growing oak cannot be full size.** Its room must fit in 4 m each way, so the oak's
  own tests failed on the remix until they were run at half size. The change list now
  shows the room a growing element asks for.
- A relation is named after its module's file. A remix published under another name does
  not know the old ties, so those must be ended first.
- Landforms are not upgraded. They are part of the land and can be sculpted or placed again.
- Undoing the change from static to growing loses what grew. Redo begins the life again.
- A growing body has no moving pieces, so the spreading oak neither sways nor rustles.
  The change list says so (`removes property moves`).
- In a shared world only modules on the server's list can be used. The server does not list
  unplaced Gallery entries yet (I7).
- Tests could not press a switch, cut or bring a second player. The next item added that.

**Brief, tests, repair and trial done, 2026-12-22.** No contract or save change. The test
format gained steps and expectations. Those written before still read the same.

- **Agree first** (`make/src/brief.rs`). `plateau make-element "<words>"` and
  `make-character` ask for a brief and no Rust: what it will do, its params and forms by name,
  what of the request nothing here can do, and tests. It is printed and left in the made folder
  as `brief.json` and `tests.json` for whoever asked to change. `--brief NAME` goes on from
  there, `--yes` does so at once. A brief is refused if a test expects what no element is ever
  seen to do, or if no test, its own or inherited, comes to one of its forms.
- **Scenario runner** (`engine/src/trial.rs`). Besides waiting and carving, a test can saw a
  thing through and ask about each piece, take a piece away, press an instance, have another
  player stand somewhere for a while, put a stone in the way and require that something is
  refused. It can ask whether a piece is alive, how much it grew, whether it is lit and what it
  offers in its present form. What was seen after each step is kept and told with whatever broke.
  A step that could not be tried at all is not taken for a refusal.
- **Build** (`make/src/compile.rs`). The compiler runs in the thing's own folder with an empty
  environment and limits on time, memory and file size. A source that would have it read another
  file is refused, first by its words and then by rustc's own list of what it read. That list is
  checked after a failed build too, since an error message can quote a file.
- **Repair** (`make/src/workshop.rs`). One loop now makes elements and characters. It judges by the
  laws, the brief's names and the tests, and sends back what broke at most three times. If nothing
  keeps the brief, the last draft stays in the folder with what was last said of it and no module,
  so it can be neither placed nor published. `--brief NAME` goes on from it, or from what was
  changed by hand. Nothing made or agreed to is begun over.
- **A changed rule** is `--from REF|NAME`: the writer gets the entry's source and tests, and the
  result is a remix that keeps its parent in `lineage.json` and is held to its tests. Made from a
  draft that is not published yet, it takes over that draft's tests, since no entry keeps them.
- **Trial.** `plateau-play --trial made/elements/NAME` sets the thing out in a world of its own: in
  dry ground, in a puddle and, if it grows, under a stone, at the scale of its first test. Every tool
  and both sizes are at hand. `,` and `.` slow and hurry the clock up to 64 times, `F9` begins
  again, and what each copy is, what stops it and what became of it are told as it happens.
- **Without a model.** `Scripted` answers from a list, and `--writer script --script FOLDER` from
  files. [make/tests/workshop.rs](make/tests/workshop.rs) takes a request through a bad brief, a
  brief changed by hand, a draft that grows in the dry, one that does not build and a right one,
  then publishes it and offers it to the next request. A second draft fails until the limit and is
  gone on with, a third is a remix, a fourth a character. CI runs these in a job of its own
  (`making`).

Surprises and limits:

- A trunk left lying on its stump keeps it from sprouting, and after two tries it stops for good
  until its owner asks again. A test takes the trunk away first (`take`).
- The compiler is limited and watched, not shut in by the operating system. It runs nothing of what
  it compiles.
- Doors and other moving parts can be pressed, but a test cannot yet ask where a moved part is, sit
  in a seat or work a control.
- A free-standing element is shown to the writer in words only. The one look at pictures is for
  areas, characters and elements made for a site.
- A real model first went through it in the willow trial below.

**Growth limits, pause and the unattended trial done, 2026-12-22.** `plateau-world 13`
replaces version 12: a life keeps the tick it was paused at.

- **Seen before planting.** Holding something that grows, a player sees the room it would be
  planted with as a box about the ghost, and in words how tall, wide and deep it may grow and
  which limit cuts each: the size its author gave it, this world's `growth-room` or the engine's
  4 m (`live::room::Bounds`). `plateau gallery place` and `inspect` say the same. The box is the room
  the engine goes on to hold it to.
- **What stopped it.** A refused step now names its limit. The 4 m span of what is solid used to
  be refused as "outside the local trial volume" and tried again. It is now a limit like the
  others, told in plain words, and stops the body at once.
- **Left alone.** `trial::left_alone` puts four copies in puddles with nobody by and runs the
  clock. `plateau gallery leave REF --minutes 60` does an hour in half a second. Every living thing
  made in the Workshop is left alone for ten minutes before it is kept, and `report.md` says what
  it came to. [engine/tests/limits.rs](engine/tests/limits.rs) does this with a stalk that never decides
  to stop: its author's size, a world's rule and the engine each stop it in turn, and an hour
  later it has cost one call for each form and one refusal.
- **Pause and remove.** `Action::Pause` holds a living thing as it is. Its owner asks, or an owner
  of the land it stands on. Its time stands still, so an hour's pause is not an hour's growth. It
  survives a save, a join, a rollback, a cut and an upgrade. `Shift+0` pauses and resumes in the
  game. Every unattended trial also pauses one, lets it go on and takes all of them away, and fails
  if anything is left.

Limits: a pause holds one thing and what is cut from it. Pausing a whole lineage comes with
reproduction (I5), as do limits on how many trees a tile may hold.

**The hillside house done, 2026-12-23.** `plateau-world 14` replaces version 13: a project keeps
its operations whole. A design is data under a contract of its own, `plateau:blueprint@1`. The
[house document](docs/ISLAND_HOUSE.md) shows the trial and how to run it.

- **A design** (`engine/src/blueprint.rs`) is steps in whole millimetres from an origin: survey, dig,
  put down, place, fit to an opening, or build another design by its hash. It says what no step may
  reach into and what must be so at the end, down to a walk through it. It is counted out whole before
  anything is tried. A cycle, a missing piece and a size past the limits are refused then.
- **Capture.** `plateau blueprint capture`, or `Shift+F2` in the window, keeps what a player built by
  hand in a box as a design. Only what is wholly theirs goes in, and what was left out is said.
- **Preview.** The design is built on a copy of the world as the player's own actions. That tells what
  stands there already, what each step costs, whose things or rights are in the way, which checks are
  kept and how it would look. The world is not touched.
- **Building.** The owner says which steps may be done without them. A step they do in their own way
  counts once what it asks for is there. A changed site stops the work until what is left is agreed
  to anew. Given up, what is built stays. `plateau blueprint` does all of it on a save, and `F2` in the
  window, there also one step after another at the pace of the work.
- **The trial.** On the seed 1 island Ann builds eight strokes of stairs and a lantern. `plateau design`
  showed a model the site and had it draw a house around them, in eleven rounds with five repairs:
  1,177 s of its time, worth $4.64 at the API's prices on a subscription.
  Actual charges are unknown. The house is 48 steps with twelve checks. Behind her stairs nine steps are there already
  and the rest takes 208.5 s of work, 19 timber and 140 stone.
- **Offline.** [make/tests/hillside.rs](make/tests/hillside.rs) replays all of it without a model or a
  network. She keeps eleven steps for herself and the rest is done for her. It stops after twenty steps,
  and the folder it was drawn up in and the Gallery's index are deleted. It goes on from the save. She
  digs the bed's nook her own way, and it counts. The same design then builds a second house on
  another hill. Captured again, the two are the same step by step, but for her nook and a hole that
  was not needed in bare rock.
- [engine/tests/blueprints.rs](engine/tests/blueprints.rs) and
  [make/tests/blueprints.rs](make/tests/blueprints.rs) cover the rest: another's work left out of a
  capture, a taken step revoked or changed halfway, a design from a scripted writer, and refusals.

Surprises and limits:

- Pictures and checks passed before anyone stood in the house. The window showed cuts that left a skin
  as thin as paper across the window and the flue, lamps that burn five seconds, and lamplight drawn
  too weakly to be seen by day. The estimate now tells the first two before anything is built. The
  third was the viewer's, and is mended for every lamp.
- Work and supplies are the project's own account. They are not paid from what a player carries and take
  no time in the world. (Since I5 a shovel in a hand does take it, and where material is counted the
  timber and stone come out of the pack.)
- In a shared world nothing is built by a design from the window yet.
- Ann is the test's player, moved by a script. Nobody at a keyboard has built with it yet.
- A design cannot be stretched. It has no named dimensions to change in the preview, only its place,
  its quarter turns and who does which step.

**The willow trial done, 2026-12-23.** No contract or save change. The
[willow document](docs/ISLAND_WILLOW.md) has the words, the records and how to see the trees.

- **Three trees from words**, by a real model: a willow that grows only with its foot in water, an old one
  that never grows, asked for on its own, and a remix of the first that grows in the dry as well. Eleven
  rounds and four repairs took 933 s of the writer's time. Their estimated API price is $5.17. Actual charges are unknown.
  The command checks the subscription before each request and stops when the CLI reports extra usage (`make/src/claude.rs`).
- **Kept whole** in `made/elements/`: each question and answer, the brief, the tests, the reports and the
  log. The sources are as the model wrote them, and build to the same modules again.
- **Repairs.** Two rules about sawing were not in the guide and cost three of the four. A cut is kept
  against places in the shape's list, so new wood goes after everything that was cut. The saw goes across
  the longest way of a thing. The guide has both now.
- **The grove** ([make/tests/willows.rs](make/tests/willows.rs)): asked for again, each is offered without a
  model. Planted, saved, its folders renamed and the index deleted, the grove opens as the same world. When
  the remix is published, the willows that stand keep their hash, and one of them alone is given the
  changed rule and grows on.
- **Pictures** draw what is seen but is not solid, with its shade, and have all of a thing in the frame.
  What grows is pictured grown too (`grown.png`).

Surprises and limits:

- New wood was tried against the ground as one box about trunk and crown, so nothing with a crown grew on a
  slope. Each piece that hangs together now has its own box.
- An entry was described by its source's comment, and the words it was made from did not find it. Now its
  brief describes it.
- One run of each shows that the loop closes, not how often. No one but whoever looks judges how a
  free-standing element looks: its writer is told what broke in words.

**Exit tests.** A matching request reuses an entry without a model call. A changed
rule produces a traceable remix. Run a deliberately broken draft through correction
and a permanently failing draft through the retry limit. Rename source folders,
clear the index and reopen a saved grove offline. Publish a new revision and show
that previously placed trees still use the old hash. Complete the local loop without
hand-editing generated Rust or adding engine knowledge of willow trees.

**Passed, 2026-12-23.** The [willow document](docs/ISLAND_WILLOW.md#the-exit-tests-of-i4) says where each is
shown: [willows.rs](make/tests/willows.rs) for the grove and its sources, [workshop.rs](make/tests/workshop.rs)
for a draft broken on purpose and one that never comes right. CI runs both, without a model.

### I5 · An ecosystem of independently authored objects

**Built, 2026-12-31,** anew from `main` and without the first trial of it. [How it works, how to try it and
where each test is](docs/ISLAND_ECOSYSTEM.md). Things are built by a design the AI draws up and the player
approves ([how](docs/BUILD_BY_DESIGN.md)), so a held shovel digs the steps of a design and never freely.

Depends on I3 and I4. Use the Workshop for authoring trials. Introduce observations and physical
interactions in small increments, each with a working producer and consumer.

- [x] Have different creators extend the plain character and decorative shovel
  through the I0 sequence. Implement hand attachment, tool and material data,
  and validated use. Show the held item in first and third person. Repeat with
  a different compatible tool without changing the character.
- [x] Close any vehicle-specific overlap cases from I0.
- [x] Refine a car into an assembly with a removable engine. Test drive,
  detachment and compatible replacement. Check that the old engine's mass
  and fuel appear exactly once and that an incompatible swap leaves it intact.
- [x] Run the [Hobbit house demonstration](#the-hobbit-house) with the actual
  shovel and a player-made machine. Compare creative and survival costs.
  Exhaust the timber supply, replenish it and finish without redoing work.
  (With the small house of the garden. The one on the seed 1 hill is for the hand test.)
- [ ] Add heat exposure, material consumption, extinguishing and damage policy.
  (**Parked by the user, 2026-12-31**, for a session of its own:
  [what is open](docs/ISLAND_ECOSYSTEM.md#fire-parked). What is there is a stand-in.)
- [x] Then add environmental inputs needed for seasonal growth, decay and pollination.
  Define the source, units, sampling frequency and replay data for each.
  (Growth and pollination use them. Nothing decays: no element may take itself away.)
- [x] Add limited reproduction within the same module. Validate a birth against
  the parent's resources, target site, owner, population cap and rule book. Make
  natural reproduction opt-in in shared worlds. Recheck on ownership changes.
- [x] Run a grove where every generation seeds the next. Race two families for
  the last space on a tile. Cut, transfer and reload at the limit. Verify the
  same winner, remaining capacity and paused descendants on a late joiner.
- [x] Have different creators make a tree, cart and processing machine using only
  the shared documentation. First move a log on the cart. Then demonstrate a
  waterwheel driving the machine to turn timber into smaller useful pieces.
  (The creators are separate files of one session, held to the guides. No one outside has made one yet.)

**Exit tests.** Upgrade a held, worn shovel to separate handle and blade wear.
The same hand keeps its grip through reload. Remove the blade and verify that
carrying still works and digging stops. Replace it and dig once. Compare the
terrain edit and wear with replay. A dry and a submerged log react differently to the same exposure.
A tile boundary stops unauthorised damage and births. Two seeds competing for one
site produce the same winner on every replica. Process an unusual log without
checking its module name. Disconnect power and show the machine stops. Account
for consumed and produced material, including waste.

**Passed by script, 2026-12-31**, not yet by hand. The dry and the wet log pass with the stand-in for fire.
[Where each is shown](docs/ISLAND_ECOSYSTEM.md#where-each-exit-test-is-shown).

### I6 · Optional Blender workflow

**Set aside (2026-12-30).** Nothing waits for it.

Depends on I2 and I4. Independent of I5 and optional for public reuse.

- [ ] Build the data-only importer in the authoring tools. Provide an example
  with named trunk, crown, roots and grips, a mapping preview and size report.
- [ ] Generate behaviour from the same brief for procedural and imported versions.
  Make a headless trial and compare capabilities and physical results.

**Exit tests.** Both versions can be climbed, cut and placed from the Gallery on a
machine without Blender. Verify correct units and orientation after conversion.
Reject a missing anchor, duplicate part ID, oversized mesh, bad index or unsupported
animation without publishing a partial entry. Reimporting unchanged canonical input
with the same pinned tools produces the same module hash.

### I7 · Shared Gallery and a second player

**Changed (2026-12-30).** Before anything is shared: older entries must stay loadable when the engine changes
([contract and save changes](#contract-and-save-changes)). The standards for categories of things belong here (idea I5 in
[HAND_FINDINGS.md](docs/HAND_FINDINGS.md)), after they are talked through with the user.

**Decided by the user (2026-12-31):** anyone may add things of their own to a world, by a basic contract, one of each and without
effect on what is in the Gallery. In the Gallery a stricter contract holds, materials are defined there, and everything a world begins
with comes from it ([own things and the catalogue](docs/EVOLVING_PROPERTIES.md#own-things-and-the-catalogue)).
Players who neither program nor own a thing can find what is odd about it and refine it, in the game ([how, proposed](docs/REFINING_BY_PLAYERS.md)).

Depends on I4. Require I5 for the full ecological demonstration. Build on
`plateau-net`, the existing sequencer and the rights tests. Keep discovery,
artifact transfer and approval separate from simulation messages.

- [ ] Add submission, server-side checks, moderation, per-world policies, bounded
  transfer and caching. Verify the executable independently of the search index.
- [ ] Exercise simultaneous interactions, late joins, disconnection, replay,
  permission changes, updates and delisting on a real server.
- [ ] Race a tool upgrade against a pickup. Reject stale or unauthorised changes.
  A late joiner must see the same holder, definition hashes, wear and actions.
- [ ] Share a nested blueprint with a second player. Check admission of every
  dependency. Have one player finish a beam while another delegates the same
  step. Verify one beam, one charge and identical progress after reconnect.
- [ ] Run the two-player demonstration below with fresh client caches and retain
  the session log, checkpoints, hashes and journal of player-visible outcomes.

**Exit tests.** An approved willow works on a second machine without generation.
Wrong bytes, a missing artifact, a disallowed entry or an incompatible contract
produce clear failures before mutation. Two players trying to cut the same tree
cannot collect it twice. A late joiner sees the same pieces, schedule and occupants.
A world pinned to an earlier approved definition still opens after an update.

### I8 · A forest that fits the island

**After I7 (2026-12-30).** It starts with what I5 left: a birth looks at every life in the world.

Depends on I2 and I3 for initial measurements, I5 and I7 for release.

- [ ] Compare 1, 1,000 and 100,000 potential trees at fixed seed and input trace.
  Measure empty island, dormant forest, clustered wakes, concurrent cuts and
  reproduction at quota. Separate simulation costs from camera and rendering costs.
- [ ] Share compiled modules and meshes where possible. Add a spatial index and
  deterministic promotion of wild trees. Resolve collisions and support even
  before first touch. Carry stable identities through claims and streaming.
- [ ] Add Z's map of claims, showing permitted building, protected areas and
  proposed project footprints. Inspect a tree to find its Gallery entry.

**Exit tests.** A dormant stand makes zero idle lifecycle calls. Changing camera,
viewer size or tile load order never changes its simulation hash. One cut creates
records only for touched objects and related work. Claim, leave, restart and return
without duplicate trees. Record peak memory, resident guests, work per tick, p50
and p95 tick time, save size, join bytes and time. Set the reference machine and
numeric ceilings from I0 before optimising. Require bounded queues, fair progress
and sustained 60 simulation ticks per second on the agreed active workload.
Use [budget tests](engine/tests/budgets.rs) for deterministic work limits.

### I9 · Large construction projects

**Split (2026-12-30).** First, before I7: digging by an outline at one site, a cave or a tunnel too, dug by the AI, with
nothing left hanging. How one outlines what has no outline on the ground is open (idea I4 in
[HAND_FINDINGS.md](docs/HAND_FINDINGS.md)). Last, after I8: what crosses several tiles and owners, as below.

Depends on I5's local construction demonstration and I7. Can proceed
independently of full forest population.

- [ ] Use existing SDF features and indexed edits for a tunnel preview crossing
  several tiles. Split work into bounded regions under one project ID. Give
  players and machines the same preview, authority checks and progress record.
- [ ] Extend the house project's impact checks, reservations, pause, cancellation
  and resumption across tile boundaries. Distinguish undoable work from later
  changes owned by others. Bound cumulative work across nested blueprints.

**Exit tests.** A tiny digs a 2 cm cave, then a person proposes a tunnel across
the same hillside. A protected home and a change of permission after preview both
block the conflicting work. Confirm an authorised alternative, restart mid-project
and compare charges, terrain, water, reach and support with uninterrupted work.
Repeat with a player-authored machine. No extra privileges follow from automation.

## Test and release discipline

### Automated evidence

Keep test data and expected outcomes beside the relevant crate. The new suite names
in this table are proposed. Use real compiled WASM for integration checks. Keep
the AI writer scripted in CI and the live generation trial a separately recorded
acceptance exercise.

| Proposed suite | Coverage and comparison |
|---|---|
| `engine/tests/smart.rs` | Table-driven form, event, state and revision cases. Multiple seeds, min/default/max parameters, both sizes and a size change mid-interaction. Compare durable data and the next response after restoration. |
| `engine/tests/redefinitions.rs` | Pair characters with and without a usable hand with each shovel revision. Test both sizes, one edit per valid stroke, no edit on denial, retained wear, broken parts, busy hands, stale upgrades, untouched copies and replay after reload. |
| `engine/tests/descendants.rs` | Plane and mask splits, resource conservation, ancestry, retained anchors, permissions, fallback, occupied objects and undo. Cross-check existing support, graph, relations, tools and rights tests. |
| `engine/tests/construction.rs` | Compare manual, guided, delegated and mixed builds against the same room, support and access requirements. Replay each trace to its own exact hashes. Verify single charges, salvage, changed sites, partial work, cancellation, occupied cavities, component swaps and offline restart. |
| `make/tests/blueprints.rs` | Capture permitted handmade work, preview without mutation, fit to another site and resolve nested hashes offline. Reject cycles, oversized expansion, missing dependencies and unauthorised content. |
| `engine/tests/schedules.rs` | Same-tick ordering, cancellation, long sleeps, clock boundaries, owner fairness, quota exhaustion and cold versus warm guests. Compare a stepped reference run to any accelerated path. |
| `engine/tests/smart_limits.rs` | Invalid declarations, non-finite output, unsupported imports, bad or oversized state, traps, fuel exhaustion, excess births and repeated failures. Verify atomicity and that unrelated objects progress. |
| `make/tests/gallery.rs` | Reuse, parameter adjustment, generation, repair, rejected claims, explicit remix permissions, clean rebuild, index recovery, exact hash lookup and optional Blender conversion. |
| `net/tests/gallery.rs` | Empty caches, missing or rejected bytes, two clients, concurrent edits, late join, reconnect, rollback and restart. Compare session hashes at the same sequence number. |
| Existing `engine/tests/machines.rs` | Keep a short lifecycle recording with a growth conflict, a split, a new owner, a pending wake and a restart. Compare outcomes, state hashes and affected chunk hashes across CI machines and builds. |

Report the first differing tick, event, owner, placement ID, form, definition hash
and expected versus actual outcome. Check conservation against an engine ledger.
A matching screenshot alone cannot establish that an object is still usable.

### Contract and save changes

The engine gives `plateau:region@0.17.0`, `plateau:character@0.3.0`, `plateau:blueprint@1` and reads `plateau-world 17`. While the single-contract rule applies, replace
a changed contract or format and bump its version in the same change. Update WIT, `check::HOST`, SDK
bindings, host decoding, save readers and writers, tools, fixtures and documentation
as applicable. Reject an old version with a rebuild message. No compatibility shim.

1. Run `./areas/build.sh`, `./elements/build.sh` and `./characters/build.sh`.
2. Run `plateau check <name>`, `plateau check-element <name>` and
   `plateau check-character <name>` for every corresponding creation in `made/`.
   Rewrite all kept saves. Review the rebuilt bytes and every changed reference.
3. Replay the affected cases and inspect differences before re-pinning any hashes.
   For changed engine computations run
   `PLATEAU_KEEP=1 cargo test --release -p plateau-engine --test machines`,
   inspect the diff and rerun without the flag. Keep the cross-machine checks in
   [machines.yml](.github/workflows/machines.yml), including the NaN and chunk laws.
4. Regenerate the module map when it changes with
   `PLATEAU_KEEP=1 cargo test -p plateau-engine --test docs`. Run the normal gates
   below and record the results against the milestone.

**Before I4 accepts permanent Gallery entries**, demonstrate the policy for running
pinned artifacts across future releases. Preserve a matching checked engine and
contract for a pinned world or prove an equivalent supported execution path.
Keep the single live contract per engine. A content hash alone cannot make old
bytes executable. Keep entries experimental until an older fixture opens, plays
and saves again without reinterpreting it under a new contract.

### Normal gates and island launch

Run the focused crate tests on each change. Run the full gates at milestone close.
The following commands exist today.

```bash
cargo test --workspace --exclude plateau-play
cargo test --release -p plateau-play
cargo test --release -p plateau-engine --test machines
cargo test --release -p plateau-net --test together
cargo run --release -p plateau-make --bin plateau -- landscape --seed 1 --reach 32 --shape island
cargo run --release -p plateau-play -- areas/modules/ground.wasm \
  --landscape landscapes/island-seed-1-reach-32.landscape
```

### The demonstration that closes the first shared release

Use the actual Workshop, Gallery, game window and server. Retain the checked module,
seed, parameters, initial save, action log, final save and a short capture at each
size. Record which steps needed help from a developer.

1. A player asks for a willow that grows near water, can be climbed and resprouts
   only from living roots. Inspect the proposed tests, generate it and try a dry
   plot and a wet one. Change initial age without regenerating.
2. Publish the checked definition. Another player discovers it from the first tree,
   places a copy on their claim and attaches a tiny platform. Accelerate a trial
   in the Workshop and observe a legal growth step and a blocked one.
3. Climb down, clear occupied attachments safely, cut the tree and divide the
   fallen trunk. Move one log by cart, float one and set another across a gap.
   Walk across it as a tiny. Hollow the stump and verify the opening survives
   reloading. Separate the roots and try to extract them at different strengths.
4. Let a viable rooted piece regrow and an independent acorn germinate. Save before
   a scheduled change. Restart the server and join late. Both clients agree on
   the next growth step, each descendant's capabilities and who owns it.
5. Remix the willow into a non-growing variety. Place both versions together.
   Disconnect the authoring service and reopen the island using cached modules.
   Confirm that the original still grows and the variant stays the same size.

**After the I2 engine trials.** The room and tiny dwelling now share one
trial. The oak still waits when it would lift another owner's attachment.
Explicit consent for that lift remains a follow-up. Check the feel of the
rope, the trunk holds and a carved deck's lift by hand at both sizes.
I3 starts with partitioning a cut tree.
