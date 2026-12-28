# I0 review · What a life costs and where it must survive

The largest part of the small island checkpoint is **character history**.
After two character changes and before placing anything, 1,343,122 of
1,368,989 JSON bytes belong to undo history. Keep compact references to the
definitions needed for a transition. A whole evaluated character or guest
memory image per revision would make even a short history expensive.

[Physical replay](ISLAND_BASELINE.md) · [Oak and lamp](ISLAND_LIVES.md) ·
[Equipment](ISLAND_TOOLS.md) · [House](ISLAND_HOUSE.md) ·
[Next milestone](../ISLAND_PLAN.md#i1--durable-lives-events-and-a-deterministic-scheduler)

## Baseline on 2026-12-17

Run `cargo run --locked --release -p plateau-engine --example island_costs`.
The [measurement program](../engine/examples/island_costs.rs) uses the carried
WASM, default fuel and memory limits and no renderer. Reference run on Linux
x86-64, Intel Core i5-11400H, Rust 1.99.1, release profile. Run it again on
the target machine before comparing elapsed times. No time appears in a
simulation decision or test expectation.

### Guest calls

With seed 5, empty params and one grounded person targeting instance 1,
construct the scene, tick 600 times at 60 Hz and interact immediately before
tick 301. Each call must return commands. Count geometry once per mesh.
Script bytes count the 1 KiB blocks containing nonzero data after the run.

| Definition | WASM bytes | Meshes, instances, lights | Vertices / indices | Tick fuel min / median / max | Interact fuel | Script bytes |
|---|---:|---|---:|---:|---:|---:|
| [Oak](../elements/tree/element.rs) | 56,562 | 2, 2, 0 | 714 / 4,032 | 2,210 / 2,213 / 2,287 | 2,135 | 75,776 |
| [Lantern](../elements/lantern/element.rs) | 60,919 | 2, 2, 1 | 142 / 624 | 2,456 / 2,469 / 3,222 | 2,347 | 18,432 |

These are today's animation and interaction callbacks. The draft lamp's
energy accounting and oak's growth are still reference rules. The
[Wasmtime bridge](../engine/src/wasm.rs) reports fuel for script calls.
The 100 million fuel allowance for describing a scene is a ceiling.
There is no measurement here of fuel spent rebuilding a growing body.

### World ticks and persistence

Start from [seed 1](../engine/tests/corpus/machines/island.plateau).
Replay the first two [actions](../engine/tests/corpus/machines/island.jsonl)
for both characters, then optionally the oak placement. For the third run,
place the lantern at the recorded bench site with the same seed. Apply one
`Action::Tick` at a time with drawing disabled. Discard 300 warm-up samples,
time 3,600 more and verify the clock advanced and no script stopped. Seal the
ordinary save and reopen the checkpoint under strict checks. Its world hash
must match. The history and script columns are components of the checkpoint.
The latter counts raw blocks before JSON encoding.

| Placements | Tick p50 / p95 in µs | Sealed save bytes | Checkpoint JSON bytes | History JSON bytes | Script bytes |
|---|---:|---:|---:|---:|---:|
| None | 1.177 / 1.207 | 1,157 | 1,368,989 | 1,343,122 | 17,408 |
| Oak | 2.181 / 2.272 | 1,394 | 1,472,226 | 1,343,522 | 93,184 |
| Oak and lantern | 3.623 / 3.744 | 1,636 | 1,498,162 | 1,343,924 | 111,616 |

The two `Become` entries retain [raw and capped character specs](../engine/src/live/characters.rs).
An `Arc` shares them within one process. Serialising history writes the data
again. Before adding upgrade history, measure a compact record of old and
new hashes, seed, params, caps and only the state needed to reverse the
transition. Check that the exact old definitions can still be resolved.
Keep guest memory for the current join protocol only. Reconstruct durable
lives from explicit facts on ordinary load.

Repeating the run during concurrent builds gave p50 / p95 times of 3.791 /
4.343 µs for zero placements, 6.626 / 7.265 µs for the oak and 6.923 /
12.480 µs for both. The fuel, geometry and byte counts matched exactly.

These times exclude networking, periodic hashes, drawing, chunk work and
checkpoint encoding. They cannot establish forest capacity. Remeasure with
a real lifecycle guest, cold instantiation, simultaneous wakes, blocked growth
and a split before fixing the global quotas in I1 and the forest targets in I8.

## Limits to carry into I1

- Preserve [load checks](../engine/src/check.rs), zero ambient capabilities,
  4 MiB module and 64 MiB guest memory ceilings. Keep finite-value, reference
  and scene validation on **every** body revision. One oak and one lantern
  use 856 vertices and 4,656 indices together. A permitted single scene can
  reach 200,000 vertices and 600,000 indices.
- Today's [runtime](../engine/src/compose.rs) charges actual fuel plus 2,000
  per tick call against a 2 million owner threshold. It tests the threshold
  before the next call. The last call may take the total over it and unowned
  elements have no owner threshold. Never infer a hard global cap from that
  rule. Keep the 2 million per-call limit. Reserve bounded work before entry
  and include unowned activity in global accounting.
- Start the lifecycle trial with 4,096 authored bytes, 32 forms, 64 active
  anchors, 16 observations, one wake at least one tick ahead and four
  voluntary children. The two example state records need three bytes each.
  Schedule by due tick, placement and sequence. Persist fair deferral and
  cancellation. Charge failed calls for work, preserve stock on refusal and
  limit retries. Add exact-boundary and one-over cases before enabling each
  limit. The current modules cannot exercise these draft interfaces.
- Count host samples, output bytes, graph changes, revisions and births
  separately from guest fuel. A few commands can touch a large solid. Test
  fairness and worst cases in the proposed schedules and limits suites
  alongside the [existing budgets](../engine/tests/budgets.rs).

## Where to carry placement and character changes

Paths below are relative to each crate's `src/`. A reader of a derived
body or mesh needs a refresh on commit even if it never decodes a save.

| Boundary | Readers and writers to review together |
|---|---|
| Guest contract | [Region WIT](../sdk/wit/region.wit), [character WIT](../sdk/wit-character/character.wit), SDK traits, exports, builders and bindings. Engine `check.rs`, `wasm.rs`, `character.rs` and `lib.rs` own version checks, ABI decoding and validated host values. Keep hand offers separate from climbing grip. |
| Definition and geometry | [compose.rs](../engine/src/compose.rs) owns `PlacedElement`, catalogs, compiled definitions, SDF entries, caches, drawn and live layers, scripts and offers. `world.rs` opens a static view. `scene.rs`, `mesh_sdf.rs`, `carved.rs`, `chunk.rs`, `scatter.rs`, `water.rs`, `site.rs` and `fit.rs` consume derived geometry. Key caches by the inputs that affect the body. Preserve scale, clips and local edits. |
| Ordinary world | [edit.rs](../engine/src/edit.rs) reads and writes placements, local edits, characters, returned items and relations. [modules.rs](../engine/src/modules.rs) locates, seals and verifies their definitions. [live/mod.rs](../engine/src/live/mod.rs) opens, reloads, spawns and saves. `live/land.rs` holds notices, returns and reserved IDs. Restore lives and pending work before any callback. |
| Characters and hands | `live/characters.rs`, `body.rs`, `gait.rs`, `rules.rs`, `pace.rs`, `live/seats.rs`, `live/objects.rs` and `live/vehicles.rs` apply caps, body changes, reach, load, seats, controls and movement. Revalidate holds against the current capped body and surviving material. |
| Physical consequences | `live/action.rs`, `moves.rs`, `falls.rs`, `openings.rs`, `parts.rs`, `features.rs`, `near.rs`, `routes.rs`, `rights.rs`, `stakes.rs` and `shared.rs` under `live/` resolve effects. `cut.rs`, `support.rs`, `physics.rs`, `graph.rs`, `live/relations.rs`, `live/declared.rs` and `laws.rs` account for material, links, claims, ancestry and consistency. Recheck composed support and protected space before commit. |
| Undo and return | [live/history.rs](../engine/src/live/history.rs) stores `Done` and `WorldAction`. Include both sides of placement, removal, cut, fall, send-back, put-back, character changes and grouped actions. Preserve graph deltas, ledger entries, deadlines and identities through selective undo and redo. Pause a returned life while it is off-map and invalidate its old queue entry. |
| Time and replay | [live/clock.rs](../engine/src/live/clock.rs), `live/moves.rs` and [live/log.rs](../engine/src/live/log.rs) have different solo and session inputs. Record one ordered cause for a press or wake. Avoid a second application through a recorded move. Retain clock, generations, sequence and retry state. |
| Rollback, joins and comparison | [live/state.rs](../engine/src/live/state.rs) owns `State`, `Live`, `Checkpoint`, restore, hash and divergence reporting. Current hashes omit the module table, most undo payloads and private guest memory. Include the durable definition identity, lives, projects, holds, schedules and sufficient undo state explicitly. [session.rs](../engine/src/session.rs) covers submissions, provisional IDs, predictions, authoritative lines, reconnect and late join. |
| Network | [files.rs](../net/src/files.rs) prepares the module manifest and cache. `talk.rs` transports `Do`, `Joined`, `Back` and `Lines`. `server.rs`, `client.rs`, `wander.rs`, `bin/server.rs` and `bin/replay.rs` need matching admission, limits and recovery. `shows.rs` broadcasts transient tool and placement previews only. Include dependencies used solely by history without making them freely placeable. |
| Play | [main.rs](../play/src/main.rs), `shared.rs`, `replay.rs`, `place.rs`, `sculpt.rs`, `carry.rs`, `beside.rs`, `figure.rs`, `scene.rs`, `chunks.rs`, `drive_tour.rs` and the terrain views read palettes, actions, bodies, holds, previews or changed layers. Use the same permissions in both camera views. Refresh collision and presentation together. |
| Authoring and inspection | [make/main.rs](../make/src/main.rs) reads saves for checking, fitting and placement. The judge and guides need the checked declarations and scenarios. [inspect/save.rs](../inspect/src/save.rs) independently parses selected text records. `history.rs`, `trace.rs`, `db.rs`, `query.rs`, `serve.rs` and `page.html` present actions and graph changes. Add explicit handling for returned lives, locked versions, character state, projects and refusals. |

### Two persistence failures from the review

1. The [house restart](ISLAND_HOUSE.md) exposed misaligned edit authors after
   anonymous strokes. The engine now restores the omitted slots on append.
2. A module used only by a returned item could disappear from the manifest.
   The [returned-item test](../engine/tests/phase_d.rs) checks that the
   module stays named even with no active placement. A rebuild while it is
   waiting must leave the saved hash intact. Strict open, reload and join
   must reject the substituted bytes. A dormant item needs no scene layer.

## Version decision

Keep `plateau:region@0.12.0`, `plateau:character@0.2.0`, `plateau-world 4`,
`plateau-log 2` and network version 2 for I0. Neither persistence correction
changes the representation. The JSON designs and draft WIT are test inputs
only. No compatibility reader or alternate live format is introduced.

For I1, replace the region contract and world format together when the first
durable guest lands. Add a character contract change in the same migration
if hand declarations land then. Otherwise leave its current bytes alone until
the declarations actually change. Version the action log and network protocol
when introducing incompatible causes, checkpoint or message layouts. Failure
to reconstruct an old state must stop loading before play.

Follow the [migration gates](../ISLAND_PLAN.md#contract-and-save-changes)
for the affected readers, rebuilt modules, kept saves and replays. Include the
house design's transitive pins and the partial project. Rebuild the design
hashes from the leaves upwards only after reviewing the new executable bytes.
