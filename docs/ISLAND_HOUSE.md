# I0 review · Finishing a half-dug house

Ann can dig the **back half of the room** next. The passage and front half
are already clear. Keep the three stone steps and the neighbour's reserved
space intact. The remaining work costs 900 labour ticks, six timber units and
seven stone units. Five of those stone units are already reserved for the post.
Ann can delegate the excavation and post. She has kept the door for herself.

[Project 12](../engine/tests/corpus/house/partial.json) ·
[Matching world save](../engine/tests/corpus/house/partial.plateau) ·
[House](../engine/tests/corpus/house/house.json) ·
[Entry](../engine/tests/corpus/house/entry.json) ·
[Assembly](../engine/tests/corpus/house/assembly.json) ·
[Resolved actions](../engine/tests/corpus/house/by-hand.jsonl)

Run `cargo test --locked --release -p plateau-engine --test construction`.
The [reference build](../engine/tests/construction.rs) uses a controlled
soil bank in the carried garden, seed 7. It exercises one room, one passage
and a fitted door. The larger three-room demonstration on island seed 1
remains in [the plan](../ISLAND_PLAN.md#the-hobbit-house).

## Site and work

The local origin is the centre of the sill at world (32, 0.6, 49) m.
Coordinates in the design are integer millimetres, +Y up, −Z into the hill.
The nested entry uses the same frame. The project binds the design to this
site and owner. Sharing the two design files transfers no player, placement
or project IDs. SHA-256 covers each exact file, including its final newline.
The house pins the entry, which pins the actual pillar and door WASM.

| Step | Prerequisite and native action | Completion evidence | New inputs | Labour ticks |
|---|---|---|---|---:|
| stairs | Survey the existing approach. No mutation. | Sample stone below and air above the treads at 0.2, 0.4 and 0.6 m. | None | 0 |
| passage | Keep the stairs. Carve a 1.2 × 2.2 × 2.2 m box. | Centre is clear. Leave 50 mm to the top tread. | Shovel | 360 |
| front | From the passage, carve the front 1.55 m of the 3.2 m wide room. | Centre is clear. Save here. | Shovel | 600 |
| back | From the front half, carve the last 1.55 m. | Centre is clear. The two cuts overlap by 100 mm. | Shovel | 600 |
| post | On the finished floor, place the carried pillar at (30.8, 0.6, 44.9) m. | Placement 1 is supported. The log records its terrain contact. | 5 stone | 180 |
| door | With the post in place, measure the entrance and fit the carried door. | Placement 2 has both `fills` and `attached_to` edges to terrain. | 6 timber and 2 stone | 120 |

The staircase is built into the bank with three previous stone stamps.
The protected box for the tiny home represents a survey constraint. The
fixture has no occupant there. Expand the entire design before testing cuts
against all protected volumes. Overlap with either reservation stops preview.

The three excavation actions use `Action::Sculpt`, a sharp box, body size
1.7 m and `Tool::Shovel`. They represent resolved construction operations.
A future equipped shovel stroke has its own much smaller [limit](ISLAND_TOOLS.md).
The native economy credits spoil once. At the save it has credited Ann
23,407.934 kg of soil. Keep that sampled yield separate from a design's
conservative volume bound, which counts overlaps and air. I5 must resolve
real digging time, hauling, reachable work positions and storage.

Both placements use `Action::Place`, seed 7. The pillar rests on the floor.
The door fits the opening directly in the bank. Looking at the back wall in
an early trial selected a wider cross-section inside the room. The test probes
the right jamb one metre in and checks that the fitted sill is within 25 cm
of the entrance plane and the measured width within 5 cm of 1.2 m. The
carried door follows the measured rectangular profile. A round entrance
needs a different cut.

## Who does the work?

The test compares byte-identical final saves across four routes **within
each policy**. The manual inputs are a scripted recording, generated from
the same physical operations and kept separately for offline replay. These
are engine trials without a Workshop interface or a human play session.

| Route | How each operation is chosen |
|---|---|
| Manual | Read the player's recorded native action directly. |
| Guided | Compare that action to the freshly resolved plan before applying it. |
| Automatic | Resolve each approved step from the design, including a new site measurement. |
| Mixed | Accept the stairs, delegate the passage and front, reopen, retry the completed step, dig the back by hand, delegate the post and fit the door by hand. |

Creative uses Workshop mode with the economy off. The six timber and seven
stone remain available and no labour is charged. Survival uses world mode
with the economy on. Its example bill consumes those supplies and 1,860
ticks (31 seconds at 60 Hz), including the 960 ticks already spent at the
save. Reservation is a hold on stock, never an additional debit. Both
policies use the same engine permissions and support checks. Removing a
tread stops the survey. Revoking Ann's build rights after excavation blocks
the post on every route and preserves the reservation, stock and progress.

Project progress, approvals, reservations, material units and labour are
test data beside the ordinary save. They are separate from physical mass
and the running world clock. I1 needs one durable transaction per project
and step, including its resolved action and cost. I2 must check actual
clearance, supporting contacts, reach, occupants and indirect effects.
I4 must recognise equivalent freehand results without relying on the
recording, pause on changed impact, and release unused reservations on
cancellation. I5 needs physical material and salvage accounting.

## Dismantle and refit

Grouping grants no physical support or ownership. The door is replaceable
as a complete fitted element. Remove it with `Action::Remove` and check its
graph edges are gone. Recover five timber and two stone, with one timber
lost to waste. Repeating the removal yields nothing. Refitting pauses one
timber short. With one new timber, spend the six timber, two stone and
120 ticks again. The new door receives a fresh ID and both connections.
The post and every terrain edit remain unchanged. The example charges no
extra labour for removal. A blocked replacement must be previewed before
the player agrees to take down a working door.

## Reject an unbounded design

The fixture permits four levels including the root, sixteen design occurrences,
32 steps, 32 m³ of excavation boxes, 3,600 labour ticks and 64 combined
material units. This house uses two levels, two designs, six steps, 27.632 m³,
1,860 ticks and 13 units. Count every occurrence even if its hash was seen
elsewhere. Use checked integer arithmetic. Require a single ordered chain
of unique step IDs here. Reject missing or cyclic dependencies and wrong
module bytes before doing work. These are review limits for a small build.
A Gallery importer must also bound encoded size, names, references and
allocation before decoding untrusted input.

## What restart exposed

When all earlier stamps were anonymous, the save omitted the authors list.
Appending a named stroke then credited the first old stamp. Restarting halfway
changed which edit carried Ann's name. [Recording authors](../engine/src/live/action.rs)
now fills the omitted positions before appending, including on redo.
[The focused regression](../engine/tests/world.rs) and the mixed build both
check attribution. The ordinary save format stays at version 4.

To deliberately re-record just this fixture after reviewing a change, run
`PLATEAU_KEEP=1 cargo test --release -p plateau-engine --test construction the_half_dug_room`.
Review both files and rerun the whole suite without the flag.
