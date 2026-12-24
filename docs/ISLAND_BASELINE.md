# I0 physical baseline · 2026-12-17

[Island plan](../ISLAND_PLAN.md#i0--world-foundation-review-and-contract-design)

These headless tests run the carried WASM in the engine. They record behaviour
before the Smart Element contracts change. The [window replay](#window-replay)
checks the same actions in the player.
A passing reproduction means the failure is still present. Replace its expectation
when fixing it and review the first differing action before keeping new hashes.

## Replay the oak and bench

Run from the repository root without `PLATEAU_KEEP`.

```sh
cargo test --release -p plateau-engine --test machines --test fit_params --test support
```

[Start](../engine/tests/corpus/machines/island.plateau) ·
[26 actions and outcomes](../engine/tests/corpus/machines/island.jsonl) ·
[Hashes](../engine/tests/corpus/machines/island.hashes) ·
[Final save](../engine/tests/corpus/machines/island-final.plateau) ·
[Test](../engine/tests/machines/island.rs)

The world uses `plateau-world 4`, `plateau-log 2`, `plateau:region@0.12.0`
and `plateau:character@0.2.0`. The final save pins the ground, both characters,
oak, bench and landscape by SHA-256. The landscape regenerates from island seed 1,
reach 32. Ann owns tile (21, 10) and Bea has the builder role. The session uses
world mode, element seed 5 and default parameters. The recorder supplies standing
positions directly, including the walk to the water. It tests carrying through
a change of position, without testing the route or input controls.

| Lines | Observation |
|---|---|
| 1–8 | Ann becomes a 1.85 m strong person and Bea a 1.7 cm tiny. Oak #1 becomes stump #2 and trunk #3. A second saw cut on #3 makes #4 and #5. |
| 9–13 | Ann carries #4 (103 kg), lays it flat in the sea and releases it. It floats. |
| 14–17 | Bea stands on the stump. A 2 cm diameter sphere centred 5 mm below the cap cuts 15 mm deep. A downward ray also checks intact wood 2 cm away. Undo restores the cap. Redo restores the hole and the line 15 hash. |
| 18–26 | Bench #6 offers two seats. Neither #7 nor #8 offers any. All five survivors belong to Ann. |

The replay compares each outcome and world hash, walks three sizes, samples the
field and checks chunk meshes. It writes a fresh sealed save, compares it byte
for byte with the recorded result, opens it with strict module checks and repeats
the graph, ownership, ancestry, buoyancy, seat and cavity checks. The cold world
writes the same save. A live session hash also covers transient state and history.

The first candidate shore, tile (19, 12), failed the world-mode join check.
At (1279, 768) the ground reported sea at −24 m where the landscape expected
dry land. [`the_seed_one_shore_currently_fails_its_own_join_check`](../engine/tests/landscape.rs)
reproduces the rejection. Investigate the shore tolerances before I8 populates
the island.

## Window replay

Build the release player and generate the [seed 1 landscape](../ISLAND_PLAN.md#normal-gates-and-island-launch).
From the repository root, use temporary saves so the player cannot overwrite
the recordings. The player starts on tile (0, 0), so supply ground there
as well as at the recorded claim (21, 10). The house starts with the soil
bank and staircase, just before the first carve.

```sh
work=$(mktemp -d)
cp engine/tests/corpus/machines/island.plateau "$work/island.plateau"
target/release/plateau-play areas/modules/ground.wasm \
  --tile 21,10:areas/modules/ground.wasm \
  --landscape landscapes/island-seed-1-reach-32.landscape \
  --save "$work/island.plateau" --player ann \
  --replay engine/tests/corpus/machines/island.jsonl

sed '/^sdf carve/,$d' engine/tests/corpus/house/partial.plateau > "$work/house.plateau"
target/release/plateau-play --save "$work/house.plateau" --player ann \
  --replay engine/tests/corpus/house/by-hand.jsonl
```

The island run showed the felled crown beside the stump on the shore. In
the first run the view jumped back to (0, 0) as the clock advanced. The
clock has no player and the logged coordinates are placeholders. The
[viewer](../play/src/replay.rs) now follows player actions and keeps the
view through clock and settling lines. The regression
`the_island_clock_leaves_the_view_at_the_cut_bench` uses the full recording.
After the fix, the view stayed beside the cut bench at (1348, 661) on
tile (21, 10) through the last two ticks. The HUD counted five elements.

The [house](ISLAND_HOUSE.md) finished with the green door above three stone
steps. The HUD counted seven terrain edits and two elements. It also showed
38.7 tonnes of spoil in the pack. Where tools are real (I5), a pack keeps no more spoil than its owner can carry.

These are scripted playbacks using a single local camera. The player runs
frames between actions and streams terrain as the viewpoint changes. Some
chunks were still arriving during the cuts. Use the headless tests for
per-action outcomes, the tiny cavity, exact hashes and graph consistency.

## Checkpoints and vehicle contacts

[Machine replays](../engine/tests/machines.rs) check the [graph laws](../engine/src/laws.rs)
at every recorded checkpoint. If a budgeted fall is in progress, keep the hash
at its original line and check the physics at the first settled line. This matters
for crowd lines 48 and 368. An unfinished recording fails. Checking the laws must
leave the live hash unchanged. The crowd, movers and wilds recordings and their
hashes were unchanged on re-recording.

Two small saves retain just the bodies from the first bad checkpoint in each case.

| Reproduction (I0) | Movers lines at I0 | Observed penetration at I0 | Since I2, 2026-12-20 |
|---|---|---|---|
| [`boat-car.plateau`](../engine/tests/corpus/machines/boat-car.plateau) | 320, 352, 624, 640, 656 | Boat #1 into car #4, then #4 into #1, 7.0–10.4 cm | [`the_rowboat_and_the_amphibious_car_come_apart`](../engine/tests/machines.rs): driven on, neither goes deeper, and they part within tolerance. |
| [`copter.plateau`](../engine/tests/corpus/machines/copter.plateau) | 880 through 976 every 16 lines, then 985 | Copter #6 into terrain, 7.5–8.1 cm | put there, it goes no deeper. Since I5 it is freed: [`the_quadcopter_is_freed_from_the_terrain`](../engine/tests/machines.rs). |

Two faults let them in. A step asked only the moving body's own points, so
the car stopped at its limit while the boat's bow lay between the car's
points. And a point already past the limit could go a little deeper every
step: the copter crept 8 cm into a stone ledge. Since I2 a
[step](../engine/src/live/vehicles.rs) also asks the moving body's solid
about every other vehicle's points, and refuses to take its deepest point
any deeper past 1.9 % of its size. Every recording now checks vehicle
clearance at every settled line, not only at checkpoints, and finds none
past tolerance. Only the movers recording changed.

I5 closed the rest, 2026-12-23. A body lodged past tolerance in something that is not
a vehicle is moved out of it, a four-hundredth of its size a tick, and never deeper into anything else.
A carved vehicle now asks what is left of it about other vehicles' points, as a whole one asks its
meshes ([`the_rowboat_and_a_carved_car_come_apart`](../engine/tests/machines.rs)). The outcomes of all
five earlier recordings are unchanged to the byte. The isolated poses stay as collision probes.

## I2 · Preserve existing work and occupants

| Reproduction (I0) | What happened at I0 | Since I2, 2026-12-20 |
|---|---|---|
| `widening_a_doorway_currently_erases_a_local_carve` | Widening a fitted doorway cleared the door's edits. A ray through the hole hit wood again. | [`widening_a_doorway_keeps_the_hole_carved_in_its_door`](../engine/tests/fit_params.rs): the hole stays where it was made. |
| `placing_a_hill_currently_buries_a_bench` | The middle seat plank ended inside solid ground. The bench still offered a seat. | [`a_hill_that_would_bury_a_bench_is_refused`](../engine/tests/support.rs) |
| `removing_a_lake_currently_restores_ground_around_a_tiny` | Removing the lake put the eyes of a tiny in the basin inside solid ground. | [`a_lake_is_not_taken_away_from_round_a_tiny_in_it`](../engine/tests/support.rs) |
| `a_notched_tree_currently_falls_into_a_neighbours_plot` | A directed saw cut was refused. A notch outside the plot tipped the same trunk into it. | [`a_notch_that_would_tip_a_tree_into_a_neighbours_plot_is_refused`](../engine/tests/support.rs) |

Refits, growth and native edits must pass the same checks before committing.

1. Stage the complete change on the composed surface, including what disappears
   when a carving or lake is removed. Reapply local edits in a verified frame.
   If a hole, missing part or attachment cannot be mapped, refuse the triggering
   change too.
2. Resolve support to rest in the staged world. Check the sweep of each changed
   solid, attached structure, rider and indirectly falling piece against both
   sizes of player, other solids, routes, protected plots and neighbouring claims.
   Check the entire sweep even if its endpoints lie outside a protected volume.
3. Commit geometry, graph, costs, undo and invalidation together. Otherwise
   retain the old state and report the blocking object, occupant or boundary.
   Budget exhaustion cannot authorise a partially checked change.

## I3 · Assign each surviving part once

[`the_same_bench_parted_by_a_saw_and_by_a_mask`](../engine/tests/support.rs)
starts twice with a locked bench, seed 7, in world mode with the material
economy on. It samples the clipped solid and local edits 25 mm below each seat.
The following are today's engine estimates, rounded. Displacement is the value
from `effective_displacement_m3`. Promoted pieces do not currently float.

| Piece | Wood under original seat anchors | Seats offered | Mass (kg) | Displacement (m³) |
|---|---|---:|---:|---:|
| Original | Both | 2 | 33.358 | 0.05560 |
| Saw, left | Left | 0 | 16.679 | 0.02780 |
| Saw, right | Right | 0 | 16.679 | 0.02780 |
| Mask, detached middle #3 | Neither | 2 | 33.358 | 0.05560 |
| Remaining ends #4 | Both | 0 | 24.429 | 0.04071 |
| Separated back #5 | Neither | 0 | 8.929 | 0.01488 |

The added-wood control puts a 19 cm radius sphere across the saw line.
Each half keeps only its side of the sphere. The test samples both sides and
allows 1 kg of variation in the combined voxel estimate. A later repair crosses
the saw line and survives reload. A second control undoes the first seat carve,
checks both seats and the original mass immediately, and seats another player.
Redo of either a cut or a carve must wait for that player to stand up.

Two trenches at local x = ±0.22 m separate the middle by mask. The remainder
splits again along a plane. Every survivor retains its owner and lock. Neither
run declares motors or controls. The saw yields no inventory. The trenches
credit 1.3478402 kg of wood while the reported masses total twice the original.

I3 must classify each connected piece from its remaining material after **all**
clips, masks and edits. The saw halves each retain one candidate seat anchor.
Only #4 retains candidate anchors after the trenches. Require intact supporting
wood across each seat footprint, clearance and stable support before enabling
sitting. A lost or ambiguous anchor disables its action. The detached middle
and back have no seats. Transfer a grip, joint, control or attachment to at most
one qualifying survivor, and disable actions missing any required part. Check
occupied seats before committing. Recompute mass and displacement per survivor.
Charge removed material once to inventory or waste and partition stored resources
once across the surviving IDs. Repeat the checks at each subsequent split.

**I3 verified outcome (`plateau-world 12`, 2026-12-21):**

| Piece | Wood under original seat anchors | Seats offered | Mass (kg) | Displacement (m³) |
|---|---|---:|---:|---:|
| Original | Both | 2 | 33.358 | 0.05560 |
| Saw, left | Left | 1 | 16.679 | 0.02780 |
| Saw, right | Right | 1 | 16.679 | 0.02780 |
| Mask, detached middle #3 | Neither | 0 | 3.574 | 0.00596 |
| Remaining ends #4 | Both | 2 | 18.408 | 0.03068 |
| Separated back #5 | Neither | 0 | 8.929 | 0.01488 |

The added-wood control puts a 19 cm radius sphere across the saw line.
Each half keeps only its side of the sphere. The test samples both sides and
allows 1 kg of variation in the combined voxel estimate. A later repair crosses
the saw line and survives reload. A second control undoes the first seat carve,
checks both seats and the original mass immediately, and seats another player.
Redo of either a cut or a carve must wait for that player to stand up.
