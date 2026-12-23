# I0 review · An oak and a lamp on the same clock

At tick 59 both placements have work due at 60. The lamp asked first. The oak
runs first because its placement ID is lower. The oak becomes a sapling, then
the lamp pays for one second of light. Reopening the world at 59 must give the
same result even if the lamp loads first.

[Draft WIT](../engine/tests/corpus/smart/lifecycle.wit) ·
[Tick 59 snapshot](../engine/tests/corpus/smart/restart.json) ·
[Inputs and expected records](../engine/tests/corpus/smart/transitions.json) ·
[Reference tests](../engine/tests/smart.rs)

Run `cargo test --locked --release -p plateau-engine --test smart`. The WIT
parser checks the draft against the carried region types. Two small Rust
functions stand in for authored rules and host validation. The tests scan two
rows each tick, use a recorded occupancy result and compare exact state bytes.

I1 now runs [the lamp](../elements/lamp/element.rs) in a compiled guest
against this trace. The [saved lamp](../engine/tests/corpus/smart/lamp-off.plateau)
is off at tick 90 with 210 mJ left. The engine independently checks its
debit and the light's ID, position, colour, power and radius.
The [live seed](../elements/seed/element.rs) exercises the bounded queue,
[ordinary save](../engine/tests/corpus/smart/seed-59.plateau), checkpoints
and session replay in [schedules](../engine/tests/schedules.rs). Its form
changes at tick 60 while its shell stays the same size. I2 will check the
physical growth proposed here.

The [water gauge](../elements/water-gauge/element.rs) reads the edited world
at placement and every 60 ticks. [Observation tests](../engine/tests/observations.rs)
exercise movement, a removable lake, a blocked mark, tile boundaries, guest
isolation and a cold restart. See the [authoring limits](../make/ELEMENT_GUIDE.md#reading-water).

## Read the snapshot

The JSON is an annotated example of the durable fields. The labels `oak` and
`lamp` identify the example rules below. A real record joins its placement by
ID to the exact module hash, seed, parameters, owner, transform, edits and
graph. These examples use seed 1 and empty parameters. The world supplies one
wet root site and an initially clear growing space.

| Field | Proposed meaning |
|---|---|
| `tick`, `last` | Unsigned 64-bit counts of 1/60 s. End of the last completed world tick and last successful response respectively. A stopped clock accumulates no debt. |
| `id`, `form` | Nonzero world placement ID (u32) and definition-local form ID (u16). Changing form preserves the placement. |
| `state` | WIT byte list in decimal. These schemas have exactly three bytes, version 1 followed by an unsigned little-endian 16-bit value. Reject trailing data, unknown versions and inconsistent values. |
| `stock` | Engine-owned u64 balance. Placement provides two growth credits or 300 mJ. The unit and allowed costs belong to the checked definition and world policy. No conversion between these examples. |
| `revision` | u32 geometry revision starting at zero. Increment only when a validated replacement body commits. A light change leaves it alone. |
| `born`, `since` | Host-kept u64 ticks: when the life began (planting or placement) and when its current form began. Age is the clock less `born`. A response that keeps the form, a refusal and a retry keep `since`. Undo and redo of the placement keep both. Added in I2 with `plateau-world 8`. |
| `room` | A staged body's room: world-metre offsets `[lo, hi]` from its planting point, fixed at planting as the tightest of its definition's `mature` size as placed, the engine's 4 m and the world's `growth-room`. Every form's whole shape stays inside it. A step that would leave it is refused as `OutOfRoom` and parks without an automatic retry. Added in I2 with `plateau-world 9`. |
| `paused` | The tick an owner, of the placement or of its land, held it at, or absent. While it is there no wake is queued, no water is watched and a lit light is dark. Let go on, `last` and the due tick move by as long as it was held. A cut, an upgrade, undo and a save keep it. Added in I4 with `plateau-world 14`. |
| `generation`, `wake` | u64 cancellation generation and either null or a pair of u64 values, due tick and insertion sequence. Each replacement or cancellation advances the generation. Queue entries carry that generation. |
| `next_sequence` | Next unused positive world sequence, persisted even when the queue is empty. Never reuse a cancelled sequence. |
| `refusal` | Null on success or the host's last reason for refusing scheduled work. A denied player action can report its reason to the caller without touching the placement. |

### Two definitions

**Oak.** Forms 1, 2 and 3 mean seed, sapling and mature tree. State stores
height in local millimetres, respectively 0, 250 and 3000. The final bytes
are `[1,184,11]`. Probe 1 measures wetness at the root, local (0, 0, 0).
A dry wake leaves the body and stock alone and asks again in 60 ticks. A wet
wake requests one stage, one body revision and a debit of one credit. The
world checks the swept space including attachments. A blocked change spends
nothing. At maturity the oak sleeps.

**Lamp.** Forms 1 and 2 mean off and lit. State stores the total mJ already
burned. While lit, charge one mJ per elapsed tick, capped by the remaining
balance. A wake or press settles the interval since `last` exactly once.
A press toggles the switch at anchor 1. An empty lamp cannot turn on. A lit
lamp asks to wake after the lesser of 60 ticks and its remaining mJ at this
rate. An off lamp has no wake. Light 1 is on only in form 2. Derive its initial
appearance from the form on reload. During play use the existing light command
for a change. Never charge for reconstructing the appearance.

| Tick | Ordered input and result |
|---|---|
| 0–59 | Schedule lamp #20 with sequence 1 and oak #10 with sequence 2. Both sleep until tick 60. Save at 59. |
| 60 | Wet seed germinates. Its next wake gets sequence 3. Lamp burns 60 mJ and gets sequence 4. Both are due at 120. |
| 90 | Press #20. Burn another 30 mJ, switch off with 210 left and cancel sequence 4. |
| 120 | Space is occupied. Only #10 wakes. The host refuses growth and schedules one retry at 180. The oak keeps its last commit at 60 and its remaining credit. |
| 150 | Press #20. Turn on with the same 210 mJ and set `last` to 150. |
| 180 | Space clears. The oak spends its last credit, reaches revision 2 and sleeps. |
| 210, 270, 330 | The lamp burns 60 mJ each time. With 30 left it asks for a shorter interval. |
| 360–600 | Burn the last 30 mJ. Both sleep with zero balance. Another press is refused. |

## Wire rules for review

Use the WIT declaration order and canonical ABI for calls. Only the small
authored record uses the byte encoding above. No ABI pointers or guest heap
bytes go into the durable record. Run each authoritative call with clean guest
state, the same definition input and only the stated context.

- Parameter, form, probe, anchor and part IDs are nonzero u16 values unique within their
  kind and stable across revisions. Send finite parameter values in declaration
  order, filling defaults first and checking bounds. Preserve the region's zero-based indices
  for mesh, seat, control and drive references. Parallel ID and anchor lists
  match their target lists in length and order. Reject missing references.
- Positions are local metres at scale 1, +Y up, forward −Z. Rotation, light,
  material, part and command units follow the current region contract. A probe
  gives a boolean or missing value. Sample by increasing probe ID. Truncate
  optional results with `incomplete` set. Missing required inputs refuse the
  operation. Unknown wetness cannot be treated as dry.
- Check every proposal against the current world, including permissions,
  body and graph changes and the actual cost of effects. The host computes
  debits independently. Authored bytes cannot mint resources. Subtract spend
  and all child allocations together with checked arithmetic.
- For a mandatory break the engine supplies connected pieces in stable order
  with zero-based indices, surviving anchors and parts, mass in kg and support.
  Require one result per index and no duplicated anchors or resources. Missing
  or invalid classifications fall back to inert pieces with engine-owned shape
  and rights. See the [bench counterexample](ISLAND_BASELINE.md#i3--assign-each-surviving-part-once).

### What a wet reading means

The host transforms the current form's local points by the placement's
logical pose and scale. The sampling size comes from the placement's saved
stamp size, clamped to the player size range. The viewer can change size
without changing a reading. Clean guests sample the nearby tiles and their
seams, terrain edits, other SDF elements and hydrostatic water. The sensing
element itself is excluded. A point is wet when the resulting material is
water and the signed distance is strictly negative.

A point outside a finite atlas or a non-finite answer is unavailable.
Wilderness can supply readings beyond made tiles. A trap or malformed batch
fails the event. The guest decides which facts to keep in its state. Opening
a save validates that state and restores the deadline without sampling again.

### Immersion subscriptions

The [wick](../elements/wick/element.rs) watches one required wet probe. The
host keeps its last delivered reading and the earliest pending check tick in
the saved life record. A spatial index of subscribed points is rebuilt
from those records and the placements. Terrain edits, SDF bounds and changed
water basins mark nearby points. Moving a subscribed placement marks its own
point. A pending point leaves the index until it has been checked.

The check compares the final level with the last delivered one. A dip and
return between checks produces no callback. A failed check preserves the
previous reading and uses the ordinary retry policy. On retry the host takes
a fresh reading. An unavailable reading never counts as drying.

The [tick 59 save](../engine/tests/corpus/smart/wick-59.plateau) and
[recorded actions](../engine/tests/corpus/smart/wick-dry.jsonl) cover a
wick and lamp due together. The player moves the wick to dry ground, then
switches the lamp off at tick 60. The wick dries with zero completed soaks.
The lamp keeps 240 mJ. Neither placement has a timer left.

### Order and recovery

For a switch press, the solo window and the server open the first simulation
tick in their next batch with `BeginTick`. The clock advances once. Each
`Press` runs in order at that time, then `Advance` (solo) or `Tick` (session)
selects the wakes and finishes the batch. Its tick count includes the open
tick. A refused press leaves the old wake eligible. With no switch input,
the clock line still runs the entire batch on its own.

The open tick is part of replica hashes, rollback and checkpoints, so a client
can receive the lines in separate packets. The engine allows ordinary saves
only between ticks. A later press cannot change a completed wake.

1. Advance one simulation tick. Apply player actions in session order before
   scheduled work. A press on a deadline can therefore cancel the old wake.
   Process ticks individually even if a frame contains several.
2. Select by (due tick, placement ID, insertion sequence). Each placement
   competes once at the earlier of its check and wake. Within the selected
   batch, process pending water checks first, preserving queue order within
   each group. A changed reading delivers one immersion event in place of
   the wake. An unchanged reading allows a due wake through using the same
   sample. With no wake due, it leaves the generation unchanged. Drop entries whose
   placement disappeared or generation changed. Take the local snapshot just
   before each call, after all earlier commits. A child or replacement deadline
   must be at least one tick in the future.
3. Validate and stage the full response. Commit state, stock, body, graph and
   wake together. For the occupied oak, discard the proposal, record the
   refusal and replace the consumed wake once at tick + 60. A second consecutive
   refusal parks the oak until a new explicit activation. A trap cannot run again
   in the same tick.
4. Save at a tick boundary. Restore the clock, sequence counter and validated
   lives before rebuilding queue entries. Do not call `initial` on restore.
   Replay ordered causes once. State snapshots used for comparison are never
   additional input events.

### Retrying a failed wake

When the second wake fails, the owner can aim at the placement and press `0`.
The logged `Reactivate` action names the placement and the generation the owner
saw. The world checks ownership, that generation and the absence of a pending
wake. Only a record stopped by a failed wake qualifies. An exhausted counter,
a healthy sleeping seed and a switched-off lamp cannot be restarted this way.

The action queues one wake for the next tick with a fresh sequence and
generation. The usual owner and world limits apply. The last refusal stays
on the record until a successful response, so a failed lamp stays dark even
if the world reopens before its turn. A success settles elapsed time from
the last commit. Another failure stops the element immediately. The old
request can never schedule an attempt on this new generation.

An owner can also retry a body that stopped at its growth limit. The record
keeps `OutOfRoom` while the retry is queued. A save can carry that wake for
the next tick, or an overdue wake if the scheduler was busy. The same room
check applies when it runs, and another refusal leaves no wake scheduled.

### Failure codes and provisional budgets

The enum order in the draft assigns the following zero-based discriminants.

| Code | Meaning |
|---|---|
| 0–2 | `unknown-form`, `bad-state`, `bad-reference` reject invalid records or IDs. |
| 3–5 | `unavailable` means missing input, `bad-deadline` means invalid time or sequence, `exhausted` means insufficient stock. |
| 6–7 | `occupied` and `forbidden` distinguish physical conflicts from missing rights. |
| 8–9 | `over-budget` rejects excess work or output. `trapped` discards a failed guest call. |

Trial ceilings are 4096 authored bytes per placement, 32 forms per definition,
64 active anchors, 16 observations, one pending wake and four voluntary births
per response. Bound lengths before allocation. Keep the existing Wasmtime memory,
scene, command and impulse limits. Start by charging `respond` to the current
runtime fuel budget and body building to the scene budget. Charge failed calls
for execution only. The reference trace needs two callbacks, one revision and
one probe at its busiest tick. These are fixture counts. Measure real fuel and
host work before setting per-owner and global limits.

The trace has no deferred work. I1 allows eight scheduled wakes per owner and
sixteen across the world per tick. Unowned placements share one allowance.
Water checks and failed calls count toward both limits. A deferred wake keeps its original
deadline, sequence and generation, so a save needs no separate fairness cursor.
The ownership graph determines which allowance applies when work resumes.
Removing the placement cancels its wake. Moving it to another owner preserves
the key. Today's session clock stops when no players are present.
