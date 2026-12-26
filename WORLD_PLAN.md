# Plateau: a plan for a world that holds together

> Continue with [ISLAND_PLAN.md](ISLAND_PLAN.md) for Smart Elements, the AI Workshop
> and the Gallery. This document keeps the earlier design decisions and implementation record.

`POC_PLAN.md` answered whether Claude can make areas worth visiting at every size, and phases A–C
(2026-11-25) added rules, water, tools, buoyancy, and site-fitted elements. Each was built as its
own showcase. This plan joins them into one model, so that changing the world, physics consequences,
permissions, and fitting new elements all go through the same place and agree with each other.

Written 2026-11-26, from the review of the work of 2026-11-23 to 2026-11-25. About six to seven
weeks. Phases continue the lettering of A–C.

## What the review found

| # | Finding | Where |
|---|---|---|
| 1 | Every world change (sculpt, place, chop, carry, promote, buoyancy, rule and tool checks) lives in the Bevy crate; `look_and_ask` alone is ~1170 lines | `play/src/main.rs:921–2094`, `play/src/place.rs:33` (`WorldAction`) |
| 2 | `RuleBook` says it is enforced by the engine, but is only called from about eight sites in `play` | `engine/src/rules.rs`, `play/src/main.rs` |
| 3 | Saves name modules by absolute path, with no content hash; a rebuilt module silently replays old edits onto a different base | `engine/src/edit.rs` (`WorldSave`), e.g. `made/elements/oak-hollow-door/element.plateau` |
| 4 | Clicks skip stroke spacing, so identical stamps pile up in the log | `play/src/main.rs` (`spacing_ok`) |
| 5 | libm math where results are stored or will be synced | `physics.rs:356,416`, `compose.rs:252`, `body.rs:504` |
| 6 | Objects have no relations: a chopped stump and trunk don't know they were one tree, nothing knows what rests on what | `engine/src/compose.rs` (`PlacedElement`) |
| 7 | Chopping is a scripted 90° topple onto terrain only (through other objects); carving through a trunk with `B` leaves the canopy floating | `engine/src/cut.rs:400,432`, `play/src/main.rs:1560–1700` |
| 8 | Materials are surface labels; carving exposes whatever an area returns inside, and a carve may repaint walls with any material | `edit.rs:227`, `sdk` (`Answer`) |
| 9 | Tools check only the aimed point, not the brush volume; `Add` is not gated; the default tool is `All`; edits don't record their tool | `physics.rs:65`, `play/src/main.rs:1205–1215` |
| 10 | Fitting is door-shaped (`cavity_fit`, `ground_fit`); the site is baked into the prompt, so each opening needs a new Claude run (605 s), and widening it breaks the fit | `engine/src/fit.rs`, `engine/src/site.rs` (`describe_for_prompt`) |
| 11 | Sampling cost is CPU and WASM bound; placed SDF elements are looped linearly per batch | `engine/src/compose.rs:621` |
| 12 | Phases A–C are not recorded in `POC_PLAN.md`; no glossary or module map | — |

## Decisions to make first

| Decision | Recommendation | Why |
|---|---|---|
| Does terrain fall when undercut? | **No.** Terrain (SDF landforms) stays rigid; discrete objects (Scene elements, promoted or not) fall | Cheap and predictable; floating overhangs are acceptable; sand slump can come later |
| Does adding material cost material? | **A mode**: `workshop` keeps free building; `world` mode makes carving yield material (volume × density) and adding consume it | Keeps the sandbox for authors and closes the dig-to-build loop for play |
| Default tool | `Hands` in `world` mode, `All` only in `workshop` mode | Restrictions should be on unless switched off |
| Elements taking parameters | **Yes**: a new bounded, pure-data host import `params() -> list<f32>` in `plateau:region@0.2.0` | One door fits every opening and fitting runs again when the opening changes; no capability beyond data |
| Old saves | Keep reading `plateau-world 1`; write version 2 | Nothing made so far is lost |
| Graph database | **Not in the engine.** A small typed graph inside `plateau-engine`; a database only later for the gallery and server (Relate beside it, decided 2026-12-05: see after X) | Bit-exact, saved with the world, browser-portable |

## Order

```
D groundwork ─► E World::apply + log ─► F world graph ─► G support & falling
                    │                       ├─────────► I parametric elements & fit
                    │                       ├─────────► K inspector (needs E's log and F's graph)
                    │                       └─────────► O relations players define
                    ├─► H materials & tools (masked carve finished in J)
                    └─► J brick cache & performance (uses E's tracing spans)

The end goal (after J), on one way things move:
P one way things move ─► Q detail at the viewer's size ─► L characters players make (giant dropped) ─► M seats, controls, what a character works ─► N physics from parts
                                                                  ▲
                                   O relations players define (M's seats and controls are kinds of it)

Shared worlds (after N and O, and the cleanup before R: one contract, one save format):
R1 many hands, one process ─► R2 contract 0.12.0 ─► R3 sequencer ─► R5 over a network ─► R6 building side by side
                                                       R4 floats across machines ─┘

What was made, kept and used again (after I's parameters; the shared part after R5):
X catalog: objects, base characters, tools, surface materials ─► the gallery R names

Reviewed 2026-12-04 and 2026-12-05 (see there):
Y seeing far ─► S ground and features ─► T landscape, joins and edge

A demo (added 2026-12-15, after T and V):
Z an island to claim: the island's shape, forests, a map of who owns what
```

Decided 2026-12-05: what Y left that only areas can mend (trunks thinner than a far voxel lost,
far water drawn low) is mended with T's change to the contract, so areas are asked to change once.
(Not kept: T's lakes took `0.10.0` without them, as rivers ran buried under hollows' rims; the
mends wait for the next change, with R2's. Decided 2026-12-06: T's paths and roads take `0.11.0`
alone too, and R2 is `0.12.0`.)

D and E come first and block everything else. After E, H and J can run alongside F and G. K starts
once F's graph is saved; it is a separate project that only reads what the engine writes.

L to O are **the end goal** (stated 2026-11-28): a player makes their own character and its
capabilities, and changes them later; makes elements such as a car; the car meets the world, and
above all the character, in intricate ways (getting in, driving, not fitting, being thrown out).
Physics has clear rules (a car cannot fly or swim, a boat cannot drive, wheels must turn to move a
car, a car cannot pass through rock but a plane passes through a cloud), and most of them come from
parts put together, not from what a thing is called. L comes first; M needs L's characters; N
needs M's controls; O can start once F's graph is saved, and M's seats and controls are its kinds.

P comes before them all (added 2026-11-29, from a session played by hand): things already move in
five ways, each checking solids and carrying riders its own way or not at all, and the end goal is
things meeting one another. L to O build on P's one move instead of each inventing its own. Q
follows P (added 2026-11-29, played by hand): the tiny sees grass stand up only a hand's breadth
about them; with L's range of sizes every small character would. The giant is dropped in L
(decided 2026-11-29): L makes the sizes characters, two of them, not three.

---

### D. Groundwork (two or three days)

- **Saves that mean the same thing everywhere** (`engine/src/edit.rs`):
  - `plateau-world 2`: each `tile` and `element` record carries the module's content hash
    (BLAKE3 or SHA-256 of the `.wasm` bytes) next to a path relative to the save's root.
  - Loading checks the hash; a mismatch is refused with a clear message, or loaded only with
    `--accept-changed-modules`, which is reported in the HUD.
  - Version 1 saves still load; they are written back as version 2.
- **No duplicate stamps**: a stamp is skipped if it equals the previous one (same op, shape, centre,
  material) or lies within the spacing of the last stamp, click or hold.
- **Determinism**: replace `sin`, `cos`, `atan2`, `powf` in `physics.rs`, `compose.rs` and `body.rs`
  with the SDK's polynomial versions (as `site.rs` already does). Add a test that greps the engine's
  sources for libm calls outside `picture.rs`.
- **Record phases A–C** in `POC_PLAN.md` (what was built, what was found), as steps 0–9 are.

**Done when** a save made, the module rebuilt with a change, and loaded again is refused with the
module's name; a save carried to another directory loads; `engine/tests/edits.rs` round-trips v1 and
v2; the libm test passes.

*Done 2026-11-26 (not yet played by hand):*

- `engine/src/modules.rs`: `module <path> sha256 <hex>` records; `WorldSave::seal` (paths made
  relative to the root, hashes recorded, a hash kept for a module that can no longer be read) and
  `save_sealed`; `read_module` and `ElementCatalog::expect_hashes` refuse a changed module by name
  under `ModuleCheck::Strict`, or let it through and list it under `AcceptChanged`.
  `OpenWorld::open_checked` and `changed_modules`.
- `play`: a save opens on the areas it names unless others are given; every module is checked
  before anything loads (a reload is refused before the world shown is touched);
  `--accept-changed-modules` loads anyway and says which changed in the HUD; saves are sealed
  against the repository. `make` seals the saves it writes.
- Duplicate stamps dropped (the same edit as the last, on the terrain or in an element's frame).
- `engine/src/math.rs`: `sin`, `cos`, `atan2` (the SDK's), `log2`, `log10`, `exp2`, `pow`, from IEEE
  operations and bits only; used by `body` (walking, growing, sinking), `physics` (steering, bobbing),
  `compose` (yaw from a quaternion) and `rings`. Growing now ends at exactly the size asked for.
- Tests: `engine/tests/phase_d.rs` (8, the v1/v2 round trips among them, kept here rather than in
  `edits.rs`), and `math`'s own two.

Left: `powi` with whole exponents (squares, powers of two) is still the library's, exact in practice;
`sketch.rs`'s colour distances are made once, by `make`. The duplicates in the oak-hollow-door save
came from clicks whose aim did not move after carving into a promoted trunk, which suggests the aim
ray did not see that carve; looked at again in E, when the verbs move.

### E. Changes go through the engine: `World::apply` (one to one and a half weeks)

The engine owns the world and every change to it; `play/` turns input into actions and shows what
changed.

- **`engine/src/world.rs`**: grow `OpenWorld` into `World`, the one live world used by `play`, the
  tests, `site`, `fit` and `picture`. It holds the atlas, `ComposedLog`, `SceneWorld`,
  `ElementRuntime`, `ElementCatalog`, `RuleBook`, and the undo history.
- **`Action`** (engine): `Sculpt { op, shape, at, normal, material, tool }`, `Place { module, seed,
  tf }`, `Remove { id }`, `Cut { id, hit, dir, tool }`, `Grab { id }`, `Drop { at, rot }`,
  `Relocate { id, tf }`, `Pilot { forward, turn }`, `Interact { hit }`, `Undo`, `Redo`. Each carries
  the player (`id`, `size`, `feet`, `yaw`).
- **`World::apply(&mut self, player, Action) -> Result<Delta, Denial>`**: checks rules and tools,
  does the change, and runs its consequences (promotion, water expansion, buoyancy; falling in G).
- **`Delta`**: edits added or removed, elements spawned, removed or moved (with their Scene layers),
  water bodies changed, bounds to invalidate, messages for the player. Undo keeps the inverse
  `Delta`; `WorldAction` moves out of `play`.
- **Verbs in their own modules**: `engine/src/verbs/{sculpt,place,cut,carry,boat}.rs`, moved out of
  `look_and_ask` and tested headless.
- **`play/`**: input → `Action`; `Delta` → `Chunks::set_edits` invalidation, scene spawning, HUD.
  Ghosts and aiming stay in `play`.
- **`ARCHITECTURE.md`**: a glossary (site, cavity, opening, promoted, stamp size, after-edits,
  macro proxy, basin) and a module map (who owns what, which layer each concept is in). Linked from
  `AGENTS.md`. A script (`cargo-modules` or rustdoc JSON) writes the module list, so it cannot drift.
- **The world's log** (the inspector's data, phase K; written while the verbs move, not after):
  - **`tracing` spans** round each stage an action passes through: `apply`, the rule check, the
    tool check, promotion, the edit log, water expansion, buoyancy, chunk invalidation, and in
    `play` the workers' sampling and meshing. Exported as a Chrome trace (`--trace <file>`) and
    read in the Perfetto UI. They time, they never change a result: the same hashes with tracing
    on and off.
  - **An action log**: `World::apply` writes one JSON line per action (`--log <file>.jsonl`): a
    sequence number, the player (id, size, feet), the `Action`, then the `Delta` it gave or the
    `Denial` it met, and the world's revision before and after. Plain data in a versioned format
    (`plateau-log 1`), with ids matching the save's, so a log and its save read together.
  - **Replay**: a log applied to the save it started from gives the save it ended with, the same
    bits (`plateau replay <save> <log>`). This makes the log a test, not only a record.

**Done when** the PoC's showcase (place a tree, carve a tiny home into the trunk, chop it, carry it,
lay it down as a bridge, walk across it at each size, save, reload, same chunk hashes) runs in
`engine/tests/world.rs` through `World::apply` alone; `play` has no `rules.check` and no `Tool`
check; `look_and_ask` is under 300 lines; the game plays as before; the showcase's log replays to
its save bit for bit, and its chunk hashes are the same with tracing on and off.

*Slice 1 done 2026-11-26 (played by the tour, not yet by hand):*

- `engine/src/live/`: `World` owns the areas, the sculpting, water, rules, placed elements, their
  runtimes and scenes, the history (`WorldAction`, moved from `play`), and what is falling, floating,
  carried or piloted (by id, ordered, so every machine walks them alike). `World::open` checks every
  module the save names; `save` seals; `reload` checks before it replaces anything.
- `World::apply` for `Sculpt` (terrain or a placed element, the tool checked at the aimed point,
  the rule book, water flooding a carve, promotion, the same stamp dropped), `Place`, `Remove`,
  `Undo`, `Redo`: `Outcome::Done(Summary)`, `Denied(reason)` or `Unchanged`.
- The window learns what changed from `World::take_changes`: SDF snapshots with the chunks they make
  stale (`Invalidation`, owned, replacing `play`'s), elements' layers to make, move or take away,
  and words for the player. `play` keeps only input, aiming, ghosts and the carried item's look:
  `main.rs` 2615 → 1696 lines, `look_and_ask` ~1170 → 781.
- The action log: `--log <file>.jsonl`, `plateau-log 1`, one line an action with its player, outcome
  and revisions; `live::replay` applies a log and checks every outcome; `tracing` spans round
  `apply`, the rule and tool checks, promotion, water and commits.
- Tests: `engine/tests/world.rs` (4): the showcase's opening (place, hill, a tiny home in the trunk,
  a cave, undo, redo) through `apply` alone; refusals by tool and rule book; a log replayed onto
  its starting save gives the same save text and the same samples; save and reload.

*Slice 2 done 2026-11-26 (played by the tour, not yet by hand), and with it phase E:*

- Actions for objects (`engine/src/live/objects.rs`): `Cut` (rule book, tool and size checked, the
  cut plane, the topple decided and its rest found on terrain and water), `Grab`, `Drop`, `Return`,
  `Pilot`, `Steer`, `Interact`. `play` has no rule or tool check left.
- **Logical and shown, apart**: a topple is decided at the cut and ends before the next action
  (`finish_all_falls` at the start of `apply`), seen or not; elements settle unloaded; bobbing and
  a rider's weight are `World::animate`d and move no saved transform. So a session's log replays
  with no frames between its actions.
- `play --trace trace.json`: the engine's spans (`apply` and its stages, chunks made, `tick`) as
  Chrome trace events, through a layer of Bevy's own subscriber (`play/src/trace.rs`); the tour
  runs as fast with it.
- `look_and_ask` 195 lines: each mode its own handler (`measure_site`, `sculpt_input`,
  `place_input`, `chop_input`, `carry_input`, `history_input`); `main.rs` 2615 → ~1580 lines.
- `ARCHITECTURE.md` (crates, the two layers, how a change is made, words) and `docs/MODULES.md`,
  made from the code by `engine/tests/docs.rs` (each module's first sentence and what it uses,
  across crates), failing while stale.
- Tests: `engine/tests/world.rs` (6): the whole showcase (a tree placed, a tiny's home carved in
  it, chopped, the trunk carried and laid flat as a bridge, stood on, the move undone and redone,
  the session's log replayed to the same save and samples), a boat paddled across the pond and
  replayed; `engine/tests/tracing.rs`: the same session traced and not gives the same world, and
  the spans are there (alone in its binary: tracing's interest is process-wide).

Short of the done-when: walking across the laid bridge is checked by standing on it at a person's
size, not walked at each size; nothing yet played by hand.

### F. A world graph (one week)

Objects know what they come from, rest on, belong to, and fill.

- **`engine/src/graph.rs`**: nodes are placed elements and the base areas (later: an element's
  declared parts). Edges are typed, kept in ordered maps with stable ids:
  - `derived_from(piece, original, cut)`: written by `Cut`;
  - `rests_on(a, b | terrain)`: written by `Drop`, settling and falling, from real contacts;
  - `owned_by(node, player)`: chopped pieces inherit the original's owner, not the cutter;
  - then `attached_to`, `fills(element, opening)`, `carved_into(edit, node)`, `flooded_by(basin,
    edit)`.
- **Changes as graph edits**: `Delta` reports edges added and removed; undo restores them.
- **Saved**: `rel <kind> <from> <to> [data]` lines in `plateau-world 2`.
- **Rules through the graph**: `CutCarryPolicy::OwnOnly` uses `owned_by`, so a piece cut from
  someone else's tree stays theirs.
- **Laws** (`engine/src/laws.rs`):
  - every `rests_on` edge is a real contact, within a tolerance of the smaller object's size;
  - no object is unsupported (no `rests_on`, not rooted, not floating);
  - every piece made by a cut has `derived_from`;
  - the graph round-trips through the save exactly.
- **Context for Claude**: `SiteContext::describe_for_prompt` adds the site's neighbourhood ("inside
  oak #12, owned by …, a carved tunnel, 3 m from the pond's edge").

**Done when** `engine/tests/graph.rs`: chopping gives two pieces linked to the original; a log laid
on a bridge rests on it; ownership survives a chop by another player; every law passes on the
showcase world; saves round-trip.

*Slice 1 done 2026-11-26 (headless tests only; not yet played by hand):*

- `engine/src/graph.rs`: nodes are the terrain, placed elements by id (an original that was cut
  keeps its id, never given out again) and players; relations `derived_from` (with the piece's
  side of the cut), `rests_on`, `owned_by`, at most one of a kind between two nodes, in a
  `BTreeMap`. `GraphDelta` (added, removed) undoes and redoes.
- Saved as `rel <kind> <from> <to> [data]` after the elements (`rel derived_from 3 1 clip …`,
  `rel rests_on 3 terrain`, `rel owned_by 3 @local`); refused if they name an element not in the
  save (but for a piece's original), name one twice, or come in a `plateau-world 1` save. A save
  with no `rel` records (made before the graph) is given one when opened: owners from who placed
  each element, `rests_on` from contacts.
- Written by `World::apply` only, through a journal (`live/relations.rs`): every action's delta is
  in its `Summary` (so the action log carries it and `replay` checks it), kept with its undo, and
  reverted by it. `Place` writes `owned_by` and `rests_on`; `Remove` takes the element's relations
  and what rested on it; **a cut now makes two new pieces** (the stump is no longer the original's
  id), each `derived_from` the original and owned by its owner, not the cutter, the top piece
  resting where its fall ends; `Drop` rests the element on what it touches there and frees what
  rested on it. A carried element keeps its relations until set down.
- `rests_on` from real contacts (`World::contacts_at`): up to 512 points of the element's solid
  meshes, at a transform, asked of the terrain (areas and sculpting, no water: a floating thing
  rests on nothing) and of each other element alone (scene solids, or the SDF entry of a landform
  or promoted one); a contact is a point within 5 % of the smaller one's size with the surface
  below it. `Footing` says what needs holding up: ground, rooted, afloat, carried, or loose.
- The rule book asks the graph: `rules::Action::{CutOrCarry, RemoveElement, SculptElement}` take
  `owner` (from `owned_by`) instead of the placer.
- Laws (`laws::world_graph`): `rests_are_contacts`, `none_unsupported`, `cuts_are_derived`,
  `graph_round_trips`.
- Tests: `engine/tests/graph.rs` (5): a chop gives a stump and a trunk derived from the tree, the
  cut's delta undone and redone exactly; a trunk laid on a bridge rests on the bridge (not the lawn),
  undone onto the lawn, the law failing when it is moved behind `apply`'s back, and loose (law
  failing, as it should until G) when the bridge is removed; Bob chops Alice's tree and the pieces
  stay hers, so under `own` he cannot carry them and she can; the showcase (bridge, tree, a tiny's
  home, a hill, a chop, the trunk laid on the bridge) keeps every law at each step, saves and opens
  with the same graph and text, its log replays to the same graph, and its save stripped of `rel`
  records derives the same owners and rests; bad `rel` records are refused.

Played by hand the same day: a short log set down on a bridge over a flooded channel sank through
the deck to the water, because buoyancy asks only the terrain and water (a phase E fault, not the
graph's). Now, when buoyancy would move something down while it rests on another element, the
support wins, and a rider's weight doesn't press it down either (`settle_buoyancy_for`, `animate`);
`a_log_laid_on_a_bridge_over_water_stays_on_the_bridge`, from the session's own channel and bridge.
Logs played before this fix replay only up to such a drop.

Short of the done-when: nothing. Relations go stale when the world changes under them without the
element moving (terrain carved from under a log, water rising round it): G's support check is what
should mend them; until then the laws say so.

*Slice 2 done 2026-11-26 (headless tests only; not yet played by hand):*

- New nodes: the terrain's edits (`edit:4`, by place in the edit log) and water bodies
  (`water:2`). New relations: `attached_to` and `fills` (with the `Opening` it was measured at:
  target, normal, size, enough to measure it again in I), `carved_into`, `flooded_by`.
- `Action::Place` takes `opening` and `seed` (both optional, so older logs still read). A fitted
  place `fills` and is `attached_to` its host (`World::host_at`: the terrain or SDF element solid
  just behind the opening's wall, else the scene element whose mesh it is), asked before the
  element is there. Being attached holds an element up (`none_unsupported`). `play`'s fitted snap
  carries its opening; **`make --place` now places through `World::apply`** (owned by `local`, the
  seed it was judged with, its fill and rests; `--accept-changed-modules` passes through).
- A terrain carve is `carved_into` the terrain if there was any within it and every SDF element it
  reaches inside, with those it promotes; a carve that floods writes `flooded_by` for every basin
  newly filled (a dry carve it joins too). Undo reverts them with the water.
- Leaving or moving: an element takes with it what rested on, was attached to or filled it; set
  down elsewhere, it no longer fills or hangs from what it did. History stays (`derived_from`,
  `carved_into` to elements gone).
- **A site's neighbourhood** (`live/near.rs`, `World::neighbourhood`): what the site is in
  (with its owner, its lineage of cuts, how it was carved, what holds it up), whether an opening
  there is filled already and by what, the carves round about (how many, at what size, into what),
  water let in through them, and up to eight elements near by, in the site's local metres.
  `SiteContext::near`, saved as `near` lines in `.site` files and given to Claude in
  `describe_for_prompt` ("Round about, in the world"); filled by `play`'s `I`.
- Laws: `relations_are_whole` (every end there, or history; whatever fills is attached).
- Tests: `engine/tests/graph.rs` (8, two new): a hobbit door placed into a tiny's home bored in an
  oak fills it and hangs from the oak, the site naming the oak, its owner and carving, and once the
  door is in, the door and what it fills; the site file keeps its neighbourhood; taken off and
  undone; saved and reopened. A terrain carve aimed at a tree is carved into the tree, a cave into
  the terrain; the hand-played channel floods and is `flooded_by` its dig, undone and redone
  exactly; a site at its edge names the carves and the water; saved and reopened.

Not yet: element parts (`part_of`); re-measuring an opening when an edit changes it (I).

### G. Support and falling (one to one and a half weeks)

When a tree's trunk is removed, the tree falls.

- **What is still connected** (`engine/src/support.rs`): after any `Delta` that touches an object
  (a carve into it, a cut, a removed supporter), voxelise the object in its own frame, 32–64 cells
  along its longest axis, from its promoted SDF or solid Scene meshes, and flood fill from its
  anchor (roots below ground, or its `rests_on` contacts).
- **Split**: each part no longer connected becomes a new placed element with `derived_from`. Planes
  (`clips`) cannot describe an arbitrary part, so add a component mask: the part's own baked
  `MeshSdf`, or carve edits of the rest, kept with it.
- **Fall**: if a part's centre of mass is outside its support footprint, it tips about the support
  edge; otherwise it drops straight down. Where it lands is found against terrain **and** other
  objects (`Combined` without itself), then buoyancy settles it. Animated as `tick_falling` already
  is, but driven by the engine.
- **Chain reactions**: whatever `rests_on` a part that moved is checked again, through the graph,
  with a fixed depth and count per `Delta` so one action cannot cascade without end.
- **Chopping becomes a cut plus a support check**: `K`'s planar cut stays, and the scripted 90°
  topple is replaced by the general fall. A notch that leaves enough cross-section (by mass and
  lever arm) keeps the tree standing.
- **Determinism**: voxelising, flood fill, centre of mass, and the fall use IEEE arithmetic and
  SDK math only; `Delta`s hash the same on every machine.

**Done when** `engine/tests/support.rs`:
- a trunk carved through with `B` drops its canopy;
- a notch half through leaves the tree standing; a deeper one fells it;
- a felled tree lands on a neighbouring bridge rather than through it;
- removing a bridge drops the log lying on it;
- a cascade stops at its limit;
- the same results and hashes natively and as modules, and at `-O` and `-O0`.

*Slice 1 done 2026-11-27 (headless tests only; not yet played by hand):*

- **`engine/src/support.rs`**, the arithmetic alone: a grid of cells over an element's own box
  (48 along its longest side, at most 48³), its parts joined face to face, numbered in order; a
  plane between a part and the rest (the world's up first, then the element's axes and the twelve
  between them, half way across the widest gap); and `overhang`, whether a centre of mass stands
  over the points that hold it, asked along sixteen directions, with a grip (a share of the
  section's width it may overhang by: `SECTION_GRIP` 0.25 for a cross-section, none for a body on
  its contacts).
- **`engine/src/live/falls.rs`**, after every action but undo, redo and paddling
  (`World::settle_support`), in at most `MAX_ROUNDS` rounds:
  - **mended**: each loose element the action may have shaken (the terrain carved or raised round
    it, what it rested on moved, cut or taken away) rests on what it now touches;
  - **come apart**: an element carved (a terrain stroke at least half a cell, or a stroke into the
    element) or cut is made into cells from the SDF the world has of it (its meshes clipped, its
    own carving, the terrain's carves since it was promoted, sampled in blocks of four so clear
    space is not asked); a part not joined to what holds it up (its roots in the ground, what it
    rests on or hangs from) comes away along a plane between them, as a cut makes pieces: the
    original retired, two new pieces `derived_from` it, owned by its owner, the rest keeping what it
    hung from, what rested on, hung from or filled it found again;
  - **broken**: where it still holds together, at up to twelve heights each carve reached, the
    cross-section there is sampled 24 by 24 and asked whether it holds the cells above it; a notch
    half through holds, about three-fifths and deeper breaks there along a level plane, the part
    above tipping first over the hinge the section left;
  - **fallen**: every loose element nothing reaching the ground holds up (`World::grounded`: resting
    on or attached to the terrain or to something grounded; two pieces resting only on each other
    are not), its rests found again first, and every piece unsteady or pushed, lowest first: it drops
    straight down until a point meets something, then tips over the edge its centre of mass
    overhangs (or the way a chop pushed it), turning about that edge with steps no larger than the
    nearest thing allows, until something going down meets it, up to a quarter turn at a time, up
    to eight times; then water settles it. It meets the terrain without water and every other
    element (scene solids by their meshes, SDF ones by their fields). A falling body is its surface
    cells, each a ball as deep as it lies inside; a carved field, which says less than the distance
    near the carve's lip, is only met where a point moved on a little is in it. A promoted piece
    that falls takes the terrain's carves into it along as its own. What rested on it is asked
    next round.
  - At most `World::fall_limit` falls an action (`FALL_LIMIT` = 24); what is left falls with the
    next action. Each split and fall is in the action's undo (`WorldAction::Fell`, and
    `WorldAction::Many` for the several changes one action makes) and its outcome
    (`Summary::fell`, "…; Oak Tree fell").
- **A chop is a cut plus the support check**: both pieces stay where the tree stood; the top is
  pushed over the way the player faces and falls as anything falls (onto the lawn, the stump's edge,
  a bridge), not through other things; the scripted 90° topple and its ground probe are gone (the
  free `cut::toppled_transform` is kept for its own test). A lying log's pieces are still nudged
  apart.
- **A fall is shown, not kept**: the element is where it comes to rest at once (as saves and later
  actions see it); `FallingElement` (with the edge it tipped over, if it did) eases it from where
  it was, and `tick_falling` and `finish_all_falls` move only what is shown.
- **Fixed on the way** (phase F): an element asked alone (contacts, hosts, carves) is asked with the
  terrain's carves made since it entered the SDF, so a stump carved through is carved; a field is
  touched from above where a point let down by the tolerance is in it; a carved element's contacts
  come from its cells, not its meshes (which do not know its carving); placed elements are kept in
  order of id, so undoing a removal saves as before.
- **Uprooted** (played by hand the same day: bowls dug round an oak's foot carved its base and roots
  away, as a terrain carve cuts what it reaches, yet it stood on, rooted by its meshes, and nothing
  carved into it after could fell it): an element rooted by its shape whose cells no longer touch
  the terrain (checked when it is carved or cut, or the terrain near it is carved) is
  `uprooted` (a relation to the terrain, saved and undone like any other), so it is loose and
  falls; pieces cut or broken from it are uprooted too. A part held up stays with the element
  however many parts are held (a root the cells see apart from its trunk no longer comes away as a
  second stump), and a part comes away along a level plane whenever one parts it, so leaves go
  with the top. `a_tree_whose_foot_is_dug_away_falls_and_stays_uprooted`, from the session's bowls.
- Laws: `none_unsupported` now asks `grounded` (and says when something rests only on what does not
  reach the ground); `rests_are_contacts` ends a fall still shown first.
- Tests: `engine/tests/support.rs` (9, the ninth from the hand-played session above): a ball carved through a trunk drops the canopy 0.76 m onto
  its carved stump, undone and redone to the same save; a notch half through stands, four-fifths
  breaks and the top falls east, towards the notch, onto the lawn; a chopped tree lands on a bridge
  beside it, held up by the deck; a bridge removed drops the log lying on it, undone and redone to
  the same save; a pit dug under a log lets it fall to the pit's floor; a lying log cut in two lies on
  the lawn, and written as two pieces resting on each other alone, the law says so and the next
  action mends it; three pillars on a bridge with a limit of two fall two, then one; and a session
  of falls replays bit for bit. `graph.rs`: a chopped trunk rests on the lawn and its stump's edge;
  a log on a removed bridge falls (no longer "loose until G").

*Slice 2 done 2026-11-27 (headless tests only; not yet played by hand), and with it phase G:*

- **Component mask for non-planar splits** (`support::mask_boxes`, `live::falls`, `graph`, `cut`):
  where no single `separating_plane` parts two disconnected components (a ring cut around an island
  in a bridge deck, an interlocking mortise-and-tenon cut), `mask_boxes` greedily covers the other
  part's cells (merging empty cells not 26-adjacent to the kept part into large slabs via a 3D
  prefix sum, capped at `MAX_MASK_BOXES = 128`) as element-local rounded `Op::Carve` boxes (`pad =
  0.30 * cell`, `round = pad`, `blend = 0`) appended to each piece's `local_edits` (`el-sdf` in
  `plateau-world 2`). Both pieces are promoted and linked by `rel derived_from <piece> <orig> split`
  (`graph::Data::Split`); `cuts_are_derived` and `live::near` (`Graph::parent_of`) walk both planar
  and masked splits; `cut::cull_non_solid_by_mask` (clamped to the solid AABB) keeps handrails,
  leaves and lights only on the piece they belong to; `World::grab` clears `phys.rooted` on
  `uprooted` pieces; and `show_falls` skips flashing the uncarved parent mesh for masked splits.
  Persists cleanly in `plateau-world 2`, round-trips through save/reload, and undoes/redoes
  bit-exactly via `WorldAction::CutElement`.
- **Cross-build and native-vs-module determinism** (`engine/tests/support.rs`):
  `falls_and_hashes_match_natively_as_modules_and_across_o_and_o0` compiles `garden`, `tree`,
  `bridge` and `pillar` at `-O0` alongside the carried `-O` `.wasm` modules and their native Rust
  sources (`areas/played` and `elements/*/element.rs`), runs the full Phase G fall suite (carved
  trunk drop, deep notch break & tip, felled tree on bridge + bridge removal, ring-cut bridge
  component-mask split), and verifies bit-identical saves, action logs, SDF sample hashes, and
  chunk hashes across `-O` modules, `-O0` modules, `canonical_nans: true`, native execution, and
  kept cross-build golden digests (verified with `plateau-engine` itself built in `dev`,
  `--release` (`-O`), and `-C opt-level=0` (`-O0`)).
- **Tests**: `engine/tests/support.rs` (12, three new) and `support` unit test (3, one new):
  `a_ring_cut_island_in_a_bridge_deck_splits_by_component_mask_and_drops_through`,
  `an_interlocking_mortise_and_tenon_cut_splits_by_mask_and_survives_a_further_cut`, and
  `falls_and_hashes_match_natively_as_modules_and_across_o_and_o0`.

Deliberately scoped (not blocking G's done-when):
- Strokes smaller than half a cell (`worth_asking`: `radius < 0.5 * world_span / CELLS`, e.g. a
  tiny tunnelling into a person-size oak) do not re-voxelise the element on each stroke because a
  single sub-half-cell gap cannot clear a cell centre in the 48-cell grid; any larger stroke or
  cross-section cut checks it.
- Deliberate `Drop` / `Place` where an object touches a support keeps the player's aimed placement
  without auto-rolling (so laid log bridges stay flat as aimed); loose objects placed or dropped in
  mid-air (touching nothing) fall and balance automatically via `settle_support`, and anything
  carried is left until set down (as in F).
- Falling bodies use their 48-cell surface balls (~13 cm for a person-size oak) while cross-section
  breaks sample the exact SDF on a 24×24 slice — fast, deterministic, and within G's 32–64 cell
  spec.

### H. Materials and tools (one week; the masked carve is finished in J)

A shovel stops at the rock.

- **Materials below the surface**: an SDK helper for layers by depth below the local surface
  (`strata(depth, &[(Material, thickness)])`); a `GUIDE.md` rule; a new law, **materials go
  down**: below every surface reached, at a few depths, the material is plausible (no grass 30 cm
  down, an author-declared core material). Carried areas that break it are fixed and their hashes
  written again.
- **A carve may not repaint walls** in `world` mode; in `workshop` mode it may.
- **Tools check the whole brush**: before a carve, sample a 3³–5³ grid inside the brush at the
  stamp's size. Any disallowed material refuses the stroke, or shrinks the brush until it fits,
  with a message naming the material.
- **`Add` is gated**: by tool, and in `world` mode by carried material.
- **Edits record their tool**: `Edit::tool`, saved, so a server or replay can check every edit
  again.
- **Material economy** (`world` mode): carving yields material by volume × density into the
  player's inventory; adding uses it; carrying weight counts it.
- **Masked carve** (`Op::Carve { only: MaterialMask }`): removes only the allowed materials.
  Analytic CSG gives distances that are too long at material boundaries (breaking `never_too_long`),
  so this is done on the brick cache (J); until then the brush check above stands in. *(Done in J:
  `Edit::only` with its `MaskField`.)*

**Done when** `engine/tests/tools.rs`: a shovel aimed at moss over a stone core is refused or
shrunk; a saw cannot raise stone in `world` mode; replaying a save checks every edit's tool; every
carried area keeps "materials go down".

*Done 2026-11-27 (headless tests only; not yet played by hand; masked carve remains for J):*

- **Materials below the surface**: `plateau_sdk::strata(depth, &[(Material, thickness)])`
  (deterministic SDK math only, documented in `make/GUIDE.md`); new law `laws::materials_go_down`
  (16×16 downward grid + seeded rays probing 30 cm / 60 cm / 1.2 m along the inward normal, refusing
  thin surface coats `Grass`, `Moss`, `Leaf` deep inside solid, wired into `engine/tests/laws.rs`
  and `make::judge_with_neighbors`). `areas/garden/area.rs` (lawn `Grass → Soil → Stone`, pond shore
  `Mud → Soil → Stone`, mossy wall `Moss 3 cm → Stone`) and `elements/hill/element.rs` updated,
  rebuilt (`./areas/build.sh`, `./elements/build.sh`), and `areas/garden/hashes.txt` updated.
- **Whole-brush tool check** (`physics::check_carve_brush`, `physics::Tool::can_add`): samples a
  `5×5×5` cell-centered grid inside the brush at `edit.stamp_size` against `Region` + exact
  `MeshSdf`s of overlapping unpromoted scene elements. Any disallowed solid material refuses the
  stroke or shrinks the brush toward `hit` (`[0.75, 0.50, 0.35, 0.25]`) until it fits, naming the
  blocking material; `Op::Add` is gated by `Tool::can_add`.
- **Edits record their tool** (`edit::Edit::tool`, `Tool::save_name` / `from_name`): persisted as
  `tool <name>` in `plateau-world 2` (backward-compatible with v1/older saves omitting it, which
  default to `Tool::All`). `live::verify_save_edits` replays every `sdf` and non-mask `el-sdf` edit
  chronologically against its base area(s) and placed elements to check every edit's recorded tool
  and mode rules.
- **World vs workshop mode & material economy** (`physics::WorldMode`, `physics::Inventory`,
  `Action::SetMode`): persisted as `mode world` and `inv <player> <mat> <kg>` in `plateau-world 2`
  (legacy saves default to `Workshop`). In `world` mode: default tool is `Hands`; `Tool::All` is
  refused; carves may not repaint walls (`material: Some(_)` disallowed); carving yields material
  (volume × density) into the player's `Inventory`; `Add` consumes carried material; carrying weight
  (`cut::check_carry_with_load`, `World::carry_speed_factor`, `World::can_still_hold`, boat rider
  load) counts the pack; undo/redo reverts and reapplies inventory deltas bit-exactly (`Done::inventory`).
- **`play/`**: defaults fresh sessions to `world` mode (`--mode world|workshop`, `--workshop`, `U`
  toggles via `Action::SetMode`, `N` cycles `world.next_tool(...)`), shows mode, tool, pack weight &
  selected material stock in HUD, and delegates all carry-weight/tool checks to `World`.
- **Tests**: `engine/tests/tools.rs` (7): `strata` unit/determinism; every carried area keeps
  `materials_go_down`; shovel aimed at moss over stone core refused at person scale and shrunk at
  tiny scale (plus lawn over bedrock and `MossyHill`); saw refused raising stone in `world` mode,
  wall repainting refused in `world` mode & allowed in `workshop` mode, dig-to-build consumption and
  undo/redo; carrying weight counting carried material pack (slowing pace and blocking heavy log
  grab); save & action-log replay verifying every edit's tool (catching 5 tampered cases) and
  canonical-NaN determinism; legacy v1 save backward compatibility. `engine/tests/laws.rs` adds
  `grass_thirty_centimetres_underground_breaks_materials_go_down`.

*Review fixes 2026-11-27:*

- **A stroke is checked against only what it changes** (`physics::BrushTarget`): a terrain stroke
  against the SDF layer plus the exact solids of unpromoted elements it reaches; a stroke on an
  element against that element alone, in its own frame (`World::element_brush`), so the ground
  under a trunk neither stops a saw nor goes into the pack. Only cells inside a solid (signed
  distance `<= 0`) count; the base areas' own scene meshes are never carved and no longer count.
- **`Add` pays for what it turns to its material**, not only for open cells (`estimate_add_mass_kg`
  follows `Edit::apply`), so repainting ground with an add is no longer free; adds are tool-gated
  only in `world` mode.
- **Inventory journal records what was applied** (a debit clamps at empty), so undo gives back no
  more than was taken.
- **`SetMode` needs the world's owner** (`RuleBook::check_world`: owner of every claimed area).
- **Each edit records its mode** (`Edit::mode`, ` mode world` in `plateau-world 2`, absent =
  workshop): `verify_save_edits` checks each edit under the mode it was made in; terrain edits
  against the base areas, SDF landforms and earlier edits; element edits in the element's own
  frame against it and its earlier edits (wherever it was carried since); mask boxes recognised on
  every piece descended from a split.
- **`World::carry_physics`** (uprooted means not rooted) is shared by `grab` and `can_still_hold`.
- **Made areas held to "materials go down"**: the areas the engine tests walk (`pond-sketched`,
  `forest-beside-pond`) layer their coats by depth (`deepen`, by hand, shapes unchanged); the
  others, made before the law, were removed (`plateau test-set` makes the five again).

### I. Parametric elements and general fit (one to one and a half weeks)

One element fits every site it is made for, and keeps fitting.

- **`plateau:region@0.2.0`**: `host.params() -> list<f32>`, at most 64 values, validated as
  finite on load, given per placement and saved with it. `0.1.0` modules keep working (no params).
  `engine/src/check.rs` allows the new import; the WIT bindings are made again and carried in the
  SDK.
- **Sites become params**: `SiteContext` gives a fixed, documented vector (opening width, height,
  roundness, depth, outline radii at 8 spokes, floor drop, wall thickness). `ELEMENT_GUIDE.md`
  teaches Claude to read it.
- **Fitting again**: a `fills(element, opening)` edge; when an edit changes the opening, the site is
  measured again and the element re-spawned with new params; if it no longer passes `cavity_fit`,
  the player is told.
- **More fit laws** (`engine/src/fit.rs`):
  - `span_fit`: a bridge's ends rest on both banks, and its deck carries each size it is meant for;
  - `wall_fit`: a shelf or sign meets a wall over its back face;
  - `style_fit`: the element's materials and colours, against those sampled round the site, within
    a tolerance or noted for the `look` round.
- **`check-element`** judges an element over a range of params (the site's and others nearby), not
  one.

**Done when** the hobbit door, made once, fits three different openings by params alone, and fits
again after the cave is widened; a bridge passes `span_fit` across two gaps; `make/tests/make.rs`
covers param ranges.

*Done 2026-11-28:*

- **`plateau:region@0.2.0`** (`sdk/wit/region.wit`): `host.params() -> list<f32>`. The engine writes
  the list into memory the module allocates (`wasm::give_params`). `check` accepts imports from
  either host version, refuses a module that asks both, and `check::reads_params` tells whether a
  module asks for its params at all.
  - Params are checked: at most 64 (`wasm::MOST_PARAMS`), each finite.
  - They are given per placement (`PlacedElement::params`, `Action::Place { params }`) and saved
    as ` params N v…`.
  - Every cache of an element's instance, mesh SDF and bounds is keyed by its params
    (`CompiledElement::sdf_bounds_for`).
  - SDK: `params()`, `param`, `native::with_params`. The carried areas and elements are rebuilt;
    the made ones stay `0.1.0` and still load.
- **Sites become params** (`SiteContext::params`, `site::P_*`): 58 numbers.
  - Width, height, middle, depth, through, wall, roundness, headroom and walkable, then all 48
    outline radii.
  - This departs from the planned 8 spokes: a square doorway's corners fall between 8 (or 16)
    spokes, and its frame then leaves a gap there.
  - `ELEMENT_GUIDE.md` ("Params") gives the table, and a test holds it to the constants. The
    site's prompt says the numbers are the element's `params()`.
- **The hobbit door makes itself for any opening** from its params: frame, leaf, trim and stones
  follow the 48 radii. Given none, it is the round door as before.
  - `fit::fit_to_site` first places an element where the site is, given the site's params. If that
    fits, it is placed so; otherwise it falls back to `fit_transform`, given no params.
  - Play's `O` and `make --place` give the params.
- **Fitting again** (`live/refit.rs`): after a terrain sculpt, each element that `fills` an opening
  the stroke reached is re-checked. The opening is measured again without the element, in both the
  scene and the SDF.
  - An element placed with params is given the new site's params where the new site is, and is
    made again whole. Any carve the stroke promoted it for goes with the old opening.
  - The refit is undone and redone with the stroke (`WorldAction::Refit`).
  - Anything that then fails `cavity_fit` is told of in the outcome, for example a door fitted by
    scale alone in an opening that outgrew it.
- **More fit laws** (`engine/src/fit.rs`):
  - `span_fit`: both ends rest on the banks, there is a gap under the middle (lower than the banks,
    or water), nothing rises through the deck, and each size walks across. The deck's width is
    checked first.
  - `wall_fit`: the back meets the wall over at least ¾ of it, neither standing off nor sunk in.
    It comes with a carried `sign` element.
  - `style_fit`: measures materials only (a site measures no colours), and is a note for the
    `look` round, never a failure.
  - `plateau --fit` gains `span` and `wall`.
- **`check-element` and `make-element` judge over a range**: an element that reads params is
  held, given their params, to four openings beside its site's (`OTHER_OPENINGS`: 15% wider,
  narrower, higher, lower; `SiteContext::varied`). One that reads none is noted to fit its own
  opening alone. Notes (`Judged::notes`) go into the `look` round.
- Tests: `engine/tests/params.rs`, `fit_params.rs`, `span.rs`, `wall.rs`, and a param-range test
  in `make/tests/make.rs`.
  - One door fits a round tunnel, a square doorway and a tiny's low arch by params alone. It fits
    each again once widened, and the old params no longer fit the widened one.
  - The bridge spans a person's ditch and a tiny's.

*Still open in I:*

- Refitting follows terrain sculpts only, not element sculpts or falls.
- A cut element (with clips) is not made again.
- Each stroke near a filled opening costs a measure and a `cavity_fit`.
- The bridge takes no params: a ground site measures no gap to span.
- Play's placement ghost still shows the element as it is given no params.
- No browser host is in this repo; when one exists it must give `params` as `wasm.rs` does.

*Played by hand 2026-11-28 (phases D–I; the session's log replayed headless to find causes):*

- **Fixed: far lawns showed soil, walls blotches of stone** (since H's strata). A chunk vertex took
  the material of the solid corner nearest it, up to a voxel deep, under coats thinner than a
  coarse voxel (grass 8 cm, moss 3 cm). `chunk::surface_materials` asks the material just beneath
  the surface where the vertex lies; flat lawn now shows no soil at any level to 50 cm voxels
  (23–59% before).
- **Fixed: a shovel cut a timber bridge**: the whole-brush grid (5³, 22 cm apart for a person)
  missed its deck, and the stroke promoted and cut it. `physics::thin_blocked` asks each unpromoted
  element's exact distance on a 9³ grid with half a cell's slack. Test:
  `a_shovel_never_cuts_a_thin_wooden_deck_it_reaches`, with the played bridge and stroke.
- **Fixed: `F` at a fitted door worked only sometimes**: what `F` targets was cast from the body's
  eyes, not the crosshair's ray from behind (`Player::pivot` now serves both); a scene object
  behind the SDF layer (an oak's uncarved triangles) is not targeted; and if what is targeted does
  nothing with `F`, what is near is asked (`ElementRuntime::interact`).
- **Fixed: what was set down was never asked how it stands**, and what had roots by its shape stayed
  rooted wherever it was carried (a half stump stood tilted on a root). `Drop` now uproots what it
  carried and puts it in `pending.unsteady`; a trunk laid with a bough down now tips onto its end.
  Test: `what_is_set_down_tilted_with_roots_is_uprooted_and_tips_over`.
- **Fixed: the graphics card ran out of memory** after a carved bridge was cut a dozen times
  (4.3 M triangles, 3.8 M of them elements). `carved::keep_outside` divided every original
  triangle near a stroke down to a cell (1 mm on a small piece), so 216 plank triangles became
  538 k, and cut pieces up to 1.2 M. It now divides only triangles the kept part's edge may cross
  (a distance bound at the middle, and the reach's ball about the triangle). The played session
  replays to 358 k in all (from 4.5 M). Test: `a_bridge_carved_many_times_stays_light` (500 k
  before, 117 k now; the rest is the remade surface's 1.6 cm grid, for J).
- **Fixed: a pickaxe on a bridge's stone footing sliced the planks beside it**: the same thin-solid
  check now also asks the element being sculpted (its solid as carved so far).
- **Explained, open**: a felled top rose 1.36 m when the bridge it rested on was removed: buoyancy
  (it lay half under water, held only by resting on the bridge). It looked wrong because the
  canopy is not solid: it weighs nothing and touches nothing, so crowns hang in the air and pass
  through stumps. Whether the canopy counts for mass and resting (staying walk-through) is to decide.
- **Decided: the economy is off unless a world switches it on** (`economy on` in the save's rule
  book, `RuleBook::economy`, `World::counts_material`). Without it, `world` mode keeps the tools'
  rules, but digging removes material and building makes it; nothing is carried or weighs. Test:
  `without_the_economy_material_is_not_counted_but_tools_still_are`. What follows is why.
- **The pack (with the economy on).** In `world` mode everything dug is carried (4.6 t after a while: speed at its
  35% floor, every grab refused). A cap does not work: one person's stroke digs about as much as a
  person carries (≈1 t; a tiny's 2.3 g against 1.4 g), so brush size, yield and capacity must be
  balanced together, or the pack made weightless, or the excess left as a heap.

*Played by hand again 2026-11-28 (after J; `--replay <log>` plays a log again in the window):*

- **Fixed: a pickaxe dug the planks of a bridge once it was carved**: the thin-solid check asked
  only unpromoted elements; a promoted one is in the SDF layer, where the brush grid misses its
  planks again. `physics::NearSolid` gives every element a stroke reaches, promoted or not (with
  what carves it), to `thin_blocked`. Test: `a_shovel_never_cuts_a_thin_wooden_deck_it_reaches`.
- **Fixed: a tree felled toward the pond stood on its crown**: a fall that ran out of budget went
  on in the next settle with the cut's push given again, and tipped on over the crown. A push is
  given once. Test: `a_tree_felled_toward_the_pond_lies_on_its_side`.
- **Fixed: the pond's water showed darker patches with straight edges**: water was shaded as a
  hollow under the lily pads' distance bound (a slab 10 cm over the whole pond), on the finer
  chunks only. Water is not shaded.
- **Fixed: blotches on walls, on some stretches and not others**: the shading of a chunk's
  vertices (`chunk::shade`), on the finest chunks only (measured first on a coarser level, and
  taken for the sun's shadows, which got a 4096 map and more bias; seen again). Its nearest ask,
  0.8 of a voxel out, fell on the wall's step from its rough face to a bound 5 cm short, 10 cm out,
  each vertex one side or the other (0.6 or 0.9). Shading is now asked from 2.4 voxels out.
- **Open: "not responding" while digging fast with a big brush**: not in the engine (a 4.7 m
  stroke takes 0.2 ms); not reproduced replaying the session that kept its log. The window now
  prints any part of a frame that takes over a second (`play/src/hang.rs`), and a log already there
  is kept (the new one is `name-2.jsonl`).
- **Fixed: wood set down on the wall was left in it**, 8 cm where the carried ghost was, and 24 cm
  after tipping off its top: a tip asked only what went down, and a log's end swung across into the
  wall's face. `Drop` now lifts what it sets down out of the terrain and SDF elements
  (`World::lifted_clear`); a tip asks every point that moves; and what hangs over an edge, stopped
  as it starts to turn (leaning on the face below), slides off the way it overhangs (`slid`). Test:
  `a_log_set_down_on_a_wall_is_not_left_in_it`.
- **Fixed: a stump's piece set down in the pond stood on the water**: the area's water stops a fall
  at its surface (as ground), and water then floats what may float; but nothing whose shape has
  roots was floated, even pulled up and carried. Water now asks `carry_physics` (rooted only while
  its roots hold). Test: `a_stump_pulled_up_and_set_down_in_the_pond_goes_into_the_water`.
- **Open: pieces set down on unpromoted pieces still overlap 1–6 cm**: a scene element's meshes
  give an unsigned distance, so `lifted_clear` cannot tell it is inside them.
- **Explained**: the triangles that stay at 450–550 k are the chunks'; the carved elements' share
  (the "scene" count, the levels of J) was 2 k in that session. A tiny among carvings drew 1.17 M
  (the chunks' still: J's "simplify flat regions" is not done).
- **Fixed: `O` at a square doorway in an oak showed a "round opening"**: the Oak Hollow Door (made
  for one round opening, no params) could not fit it, and the window then snapped it to the site it
  was made for and showed that site. Measured headless, the opening is square-cornered, 2.6 × 2.6
  cm, and the parametric hobbit door fits it. Aimed at an opening, `O` now says why it cannot fit;
  only aimed at nothing does it snap to an element's own site.
- **Fixed: signs stood off the wall**: hung with a plain click (upright where aimed). `O` aimed at a
  wall now hangs what has a flat back there, by the site's frame, if `wall_fit` holds (else why).
- **Changed**: the workshop's tool is shown as "Any (no limits)", not "Workshop".
- **Open: a dug lawn seen from a little way off showed brown, straight-edged shapes beyond the dig**,
  gone near. Measured headless after the same strokes (and 47 undos), each level shows as much bare
  ground as there is (8–15% against 13.4%), and undo invalidates as a stroke does; not found.
  `--replay <log> --replay-until N` plays a log to `N` and leaves the window to play, to look.

### J. Brick cache and performance (one to one and a half weeks)

- **Measure first**: per frame, chunk build time split into WASM sampling, edits, elements and
  meshing; triangles and draw calls by size. Written to `tour.txt` as in step 2.
  *Done 2026-11-29:* `plateau_engine::spent` (per thread, added to by `Composed::sample` and
  `chunk::make_with`; `Made::spent`), summed by `play` and written per stop with the meshes drawn.
  The garden tour: asking the area's module is 70–90% of a chunk (2–10 ms), meshing about 1 ms.
  A person's stroke on the lawn makes 8 chunks again (31 ms one after another, 5 ms the slowest):
  on the ten chunk threads, well inside 20 ms, so the base area is not kept in bricks (below).
- **Sparse bricks**: per chunk level, 8³ blocks of baked distance and material, sampled once from
  the base area. Edits re-bake only the bricks they touch; the edit list stays the save format, and
  bricks are a cache made again from it (same bits).
  *Done as far as needed:* the edits are baked into bricks (step 3 below, `edit::Bake`); the base
  area is not, as measuring showed it unneeded for the target: a person's stroke makes 8 chunks
  again, 5 ms the slowest, on ten threads (see "Measure first").
- **Masked carve** (from H) on bricks: exact at material boundaries, so `never_too_long` holds.
  *Done 2026-11-29:* `Edit::only` (a `Mask` of materials; saved as `only moss,soil,…`). Its
  `MaskField` is baked on a grid over its bounds (33 points a side at most) from the areas and the
  edits before it, applied exactly (`Edited`, not the bake): a distance to the boundary of open
  space or an allowed material, crossings found along each grid edge by halving, a quarter of a
  cell taken off and never below a hundredth of a cell where it may not take. The carve then takes
  `max(its shape, the field)`: an intersection of distances never too long, carved, is never too
  long. Kept beside the log by edit (`EditLog::push_masked`, `mask`), in the undo history for redo,
  and made again when a save is opened or verified (`from_edits_baking`). The tool check takes the
  rest of what it reaches (`BrushCheck::Masked`) where it shrank before, on terrain with no placed
  element in reach (the field is made without them); verifying, a masked carve may take only what
  its tool may. Test: `shovel_aimed_at_moss_over_stone_takes_the_moss_and_leaves_the_stone` (the
  wall's moss and the lawn's soil go, the stone stays; distances change no faster than the point
  moves; the save read back answers the same to the bit).
  *Played by hand 2026-11-29:* a tiny digging the mossy rock by the pond stopped the window for
  4.7–8.7 s at seven strokes, each a masked carve (found with the inspector: `plateau inspect spans
  apply`, all of it in `mask`). The field asked, for each of its 36,000 grid points, the cells about
  it ring by ring for the nearest crossing, all 16 rings where none was within reach. Now found in a
  k-d tree of the crossings (and every grid edge halved at once, a batch a step): the same field to
  the bit, the session's 104 actions replayed in 1.2 s (were 45). Test:
  `the_tiny_pickaxe_session_replays_with_its_masked_carves` (`tests/corpus/tiny-pickaxe-in-rock.jsonl`).
- **Placed SDF elements indexed**: a BVH over `sdf_elements` like the edit log's, keeping their
  chronological order.
  *Done 2026-11-29, more simply:* what each element cost a batch was not finding it but a pass
  over the batch's answers (the farthest any point said the surface was), made again for every
  element. `Composed::sample` now keeps that farthest distance until the edits or an element change
  the answers, so an element far off costs one bounds test; order is kept, as edits and smooth
  unions between elements need it. Counted (`compose::element_work`): 20 hills far off 1.005 a
  point, 200 hills 1.049 (it was a pass per element: 20 and 200). A BVH would save the bounds
  tests too, which matters only at thousands of elements. Test:
  `many_elements_far_off_cost_a_sample_what_a_few_do`.
- **Triangles**: simplify flat regions per chunk (the tiny's 350–535k), keeping seams matched.
  *Done 2026-11-29:* `chunk::simplify`: a vertex whose faces lie in one plane (2°) and whose
  neighbours are all drawn alike (material, normal within 3.6°, shading within 0.04) is collapsed
  onto one of them (no face turning over or out of the plane, the link condition kept); the two
  outer layers of cells never move, so chunks meet exactly. The tour's tiny: 1.29 M → 1.0 M
  triangles at the crack, 0.89 M → 0.53 M on the pond. Tests:
  `flat_stretches_are_drawn_with_fewer_triangles_and_the_surface_stays` (a twentieth of a voxel),
  `neighbouring_chunks_of_a_level_meet_without_a_seam`.
- **Look, cheaply**: per-material textures projected from three sides, screen-space ambient
  occlusion, sky and fog that scale with size. Stylised and coherent, not photoreal.
  *Done 2026-11-29:* each vertex carries its material (`ATTRIBUTE_UV_1`, chunks and elements
  alike), and `surface.wesl` draws a pattern for it projected from the three sides: specks for
  soil and mud, blades for grass, a fine grain for sand, cracks and a mottle for stone, grain for
  wood, blotches for moss and leaves; in the renderer's units and repeating with the grain, so
  each viewer sees them at their own size. Screen-space ambient occlusion (low), and the fog's
  distance a share of the viewer's height (`draw`), as before.

**Done when** the tiny holds ≥ 90 FPS on the GTX 1650 on `pond-sketched`; a person-size stroke
re-meshes its chunks in under 20 ms; 200 promoted trees cost no more per sample than 20 did; every
law and hash still holds.

*Where it stands, 2026-11-29:* a person's stroke makes its 8 chunks again in 5 ms the slowest, on
ten threads; 200 SDF elements cost a sample what 20 do (counted); every law and kept hash holds.
Frame rate on this machine's GTX 1650: the garden's tiny 87–148 frames a second with screen-space
ambient occlusion and the patterns (117 at the crack), `pond-sketched` drawing fewer triangles than
the garden at every stop (374–833 k against 528 k–1.28 M); the compositor held most tour runs to
60 when the window was not shown, so `pond-sketched` is not yet measured unthrottled. *Measured
unthrottled 2026-11-29 (the tour shown, again with `--trace`):* the tiny 180 at the crack, 172 in
the cave, 181 on the pond, 138 running along the wall; people and giants 165–252: **the frame-rate
target holds**. (A first run read 57 for the person in the reeds and 96–132 for the tiny; it was
made while the engine and its tests were being compiled on the same machine.) Still seen: the two
running stops' worst frames, 26 ms, with choosing and placing chunks up to 10.5 ms in a frame
while a tiny runs; the engine's `tick` is never over 0.9 ms. *Looked into 2026-11-29:* measured
apart headless, a running tiny's frame chose its 1,290 chunks in 0.006 ms, sorted them in 0.7 ms
(twice when running: where it is and where it will be), chose what to show in 0.3 ms, and made 64
finished chunks Bevy's meshes in 0.5 ms; so most of the 10.5 ms is elsewhere. The sort now scores
each chunk once (it scored both at every comparison), and each part of a frame's chunk work is a
span of `play`'s (`chunks`: `rings_open`, `chunks_update` with `chunks_choose`, `chunks_take`,
`chunks_show`, `chunks_evict`; `chunks_place`, `scene_sync`), read with `plateau inspect spans
chunks`. The traced tour: a frame's chunk work 0.5 ms at the median and over 5.7 ms one frame in a
hundred, the time in whichever part was running (`chunks_evict` 9.4 ms with nothing to evict,
5,544 chunks kept of 12,000), always while every chunk thread was making a chunk: the frame waited
for a core. The chunk threads (as many as the cores less two, beside Bevy's) now run at a lower
priority (`CHUNK_NICENESS`, Linux), taking what the frame leaves. The next tour: frames whose chunk
work passed 3 ms 253 → 155, one in a hundred over 5.7 → 4.0 ms, `chunks_show` over 3 ms 65 → 15
and `chunks_evict` 19 → 4; the running stops' worst frames 28.7 → 16.0 ms (a person) and 24.6 →
23.5 ms (the tiny, whose chunk work is now 7.2 ms at most); chunks made as fast (9.0 ms each, no
frame with a hole), every stop 138–251 frames a second.
Left from
the steps above: baking an element's own edits (tried; kept by element instead), a BVH over
elements for settling. Far points outside the bake are bounded (step 3, 2026-11-29).

#### What is seen stays put (from the session played by hand 2026-11-29)

Standing still, the band under the garden wall's coping came and went; from afar a line showed on
the bench. Four causes, each measured in the garden, and fixed:

- **Where one looked chose the levels.** Each level's block was shifted 0.45 of its width along
  the view: turning on the spot moved the lines between levels across the wall (25 cm and 50 cm
  voxels, 14 times in a turn of 120° and back). The blocks are now about the body alone
  (`Rings::wanted_open`; the view only orders what is made first).
- **Each level shaded differently.** `chunk::shade` reached a share of each level's own viewer,
  from the vertex; under the coping a person saw 0.84 on 3 cm voxels, 1.0 on 25 cm. Now one reach
  for the viewer (`chunk::make_for`, 0.36 of their height, never under a voxel), from the surface
  under each vertex; every level agrees within 0.07. `play` makes its chunks for the viewer's
  level and makes them again, each shown meanwhile, when the viewer grows or shrinks. Contact
  shading is the renderer's: screen-space ambient occlusion (low; MSAA off, FXAA on), the same at
  every level and every size. Test: `every_level_a_viewer_sees_is_shaded_alike`.
- **The sun's shadows were biased away.** Bevy's normal bias is in texels of each cascade; at 3.2
  it moved what was asked 15 cm off a wall 20–66 m away, past the coping's 10 cm, so its shadow
  showed only within 20 m. It had been raised for blotches that were the chunks' own shading.
  Now 1.0, with Gaussian filtering; no acne in the tour's views.
- **The world slid under the shadow maps.** Everything was drawn about the eye each frame, so
  Bevy's whole-texel cascades could not hold edges still while walking. The world is now drawn
  about an origin that moves only when the eye is 64 renderer units from it (`Player::recentre`),
  and the camera moves within it.

And skirts no longer come out of what is thinner than two voxels (the bench's line):
`chunk::skirt` asks the area how deep the solid is beneath each end.

Still seen, by design: detail finer than a level's voxel (the 15 cm coping on 25 cm voxels) is
not drawn by that level; where the levels meet is now fixed while one stands or turns.

#### Bounded cost under heavy play (from the session played by hand 2026-11-28)

Players will carve, cut and pile things up all the time. **The rule: what an action costs follows
what it touches, never how much happened before it** (how many edits a thing has had, how many
pieces lie near it, how fine the smallest stroke ever was). The played session (a bridge dug round
with 378 strokes, then cut a dozen times) broke it in four places; measured by replaying its log
under tracing spans (`carve*`, `fall`, `tip`, `obstacle_distances`, `entry_distances`, …):

| Where | Grew with | Before | Done 2026-11-28 | After |
|---|---|---|---|---|
| Drawing a carved element | triangles near any edit, divided to a cell | 4.5 M triangles, GPU out of memory | divide only where the kept edge crosses (`keep_outside`) | 358 k |
| A stroke beside a carved element | its edit count; the finest stroke ever made | 0.2–2.9 s (309 bricks) | bricks asked of the edits that reach them; grid bound to the maker's size (`CELLS_PER_STAMP`) | 0.1–0.3 s (18–37 bricks) |
| A cut | the piece's whole carve history, made again | up to 3.2 s | grid no finer than a piece's length ÷ 24 | up to 1.2 s |
| Settling after a cut | every nearby piece, at every tipping step | up to 1.8 s | pieces whose bounds are no nearer than what was met are not asked (exact: the session replays identically) | up to 1.0 s |

Still to do, in order:

1. **Drawing never holds up an action.** A carved element's mesh is made on a worker, as chunks are,
   and swapped in when ready (the old one shown meanwhile). It is not part of the world's state, so
   determinism is untouched; strokes and cuts then cost their physics alone.
   *Done 2026-11-28:* `ElementRuntime::carve_in_background` (`CarveWorker`: its own thread and
   `Carver` caches; a job superseded by a newer one for the same element is skipped unmade, and a
   result is shown only for the generation still wanted). `World::take_changes` hands finished
   carvings on as `LayerChange::Spawn`; `wait_for_carvings` for tests. A piece of a cut or a planar
   split shows its original's drawing clipped by its plane until its own is made (`show_meanwhile`).
   `play` turns it on; tests and tools stay synchronous. Played session: worst stroke 324 → 67 ms,
   actions over 100 ms 80 → 15, all actions 27.8 → 11.8 s; cuts (≈1.2 s) are now settling's (4).
   Test: `carvings_made_in_the_background_end_as_those_made_at_once`.
2. **A cut reuses its parent's bricks.** A piece is carved from its parent's source with its clip
   planes as part of the field, so only bricks a plane crosses are made again: a cut costs its cut
   face, not its history. Pieces keep only the edits that reach them.
   *Done 2026-11-28:* `Carving` holds the module's uncut solid and the piece's `clips` apart
   (`World::carving_of`); the field applies the planes, then the edits, as physics does. A brick is
   asked of, and kept by, only the planes that come within `CLIP_REACH` (3) cells of it: a brick no
   plane comes near is its original's, kept for every piece. A tree carved up its trunk and chopped:
   each piece makes 8 of its original's 18 bricks again, and is drawn exactly as made afresh. The
   played session's heaviest cuts carve in half the time (cut 647: 279 → 137 ms). `source_of` now
   keys by `params` (it ignored them: two fitted doors of one module and seed shared bricks).
   Test: `a_piece_is_drawn_from_its_originals_bricks_made_again_only_along_the_cut`.
   Not done: pieces of a mask split (`Data::Split`) still carry all their original's edits and
   make their carving whole. *Done 2026-11-29:* a piece's carving leaves out the carves that no
   longer reach its bounds (`World::carving_of`; adds kept); test
   `a_piece_is_carved_only_by_the_edits_that_reach_it`.
3. **Edits are compacted.** Past a number of edits, an element's (and a region's) edits are baked into
   sparse bricks of distance and material (the bricks above), so a sample costs the same after
   1,000 strokes as after 10. Saves keep the edits; bricks are a cache made again from them.
   *Done 2026-11-28, for the terrain's edits* (a synthetic dig of 2,000 strokes in four metres
   square, `engine/tests/budgets.rs`):
   - **Kept by place** (`edit::Spatial`): each edit in the cells of a grid of its own size, adds and
     carves apart; adding or undoing one no longer builds an index of them all. A batch is asked
     in clusters of 64 nearby points, each given the edits within how far its points are into the
     air (adds) or the solid (carves), applied in order and passed over at once when out of reach,
     widened and asked again if a distance grew past that: bit-exact with every edit in order
     (`apply_batch_reference`; test `edits_asked_by_place_answer_as_every_edit_in_order_does`, and
     every kept hash unchanged).
   - **Baked** (`edit::Bake`, `EditLog::rebaked`): past `BAKE_STEP + BAKE_KEEP` (192) edits, all but
     the last 64–192 are baked, in steps of 128, into sparse bricks (8 cells a side, a cell a
     twentieth of who made the edits there) holding the area and what the baked edits made of it at
     each point. A sample in a brick takes the area as asked (at its own size: a tiny keeps the
     area's detail) plus the interpolated change, then the edits since; a brick near an element
     placed among the baked edits is not used (`Composed`), nor is one beyond its points. Of the
     edit list alone, baked by `World::commit`: played, replayed, opened or undone to, the same to
     the bit (moving on, the bricks there are given the new edits, which is the same as making them
     from the start). Near the surface within 1.9 cm of exact (cell 6.25 cm). Tests:
     `engine/tests/bake.rs`.
   - Measured, 500 → 2,000 strokes: a stroke 0.16 → 0.18 ms (was 0.27 → 0.84), 2,000 points in
     the dug place 1.65 → 1.75 ms, a second's walk there 4.0 → 9.3 ms (was 2.5 → 17.8), four chunks
     over it 57 → 72 ms (much of it the dug ground's own new surface).
   - Not done: points far from the surface (deep under a dug place, high over it) outside every
     brick still ask the edits within their distance, as an exact distance must (2,000 such points
     3.2 → 9.4 ms over the same range); a lower bound there (the area's distance, or the bricks',
     whichever is nearer) would bound them too. An element's own edits (`local_edits`) are kept by
     place but not baked.
     *Done 2026-11-29:* a point in no brick and farther from the surface than half the size it is
     asked at (`EXACT_WITHIN_A_SIZE`: past the shading's reach, 0.36, and a voxel) is not asked the
     baked edits but cut to how near they could bring it (`Bake::gap`), if that is farther too: the
     nearest of where they reach in a brick (each brick's cover, their influence clipped to it), or
     of a brick and its cell, whichever is farther, found in two small trees over the bricks. Outside
     its shape an edit takes no point across the surface nor nearer than its shape and blend, smooth
     or masked, so the cut is never too long and on the side every edit puts it, whatever the order
     and the elements between; what is drawn and shaded asks only points within the exact reach,
     and is as before. Then the edits since the bake, exactly. The dig of 2,000 strokes: about 5,000
     points far under and over it ask 58 edits a point after 500 strokes and 40 after 2,000 (were
     238 and 927), 4.9 and 4.6 ms (were 11 and 34). Points in that reach but still outside every
     brick (a thin shell about a dug place, as far from it as the shading reaches) are asked
     exactly, as before. Tests: `a_long_dig_asks_no_more_of_its_edits_late_than_early` (now far
     points too), `far_from_a_baked_dig_a_point_is_on_its_side_and_never_too_long`.
   - *Found and fixed 2026-11-29:* a tiny digging the terrain stopped the world for 15.6 s at the
     192nd stroke and 12.4 s at the 320th: the bake's cell was a twentieth of the maker, and a
     tiny's stroke (three quarters of their height) needed 470 bricks. The cell is now no finer than
     a quarter of the stroke's radius (`BAKE_CELLS_A_RADIUS`): 0.55 s and 0.34 s, about 12 bricks a
     stroke; a person's strokes keep their cells. Test: `a_tiny_dig_is_baked_in_few_bricks`.
   - *Tried 2026-11-29:* baking an element's own edits the same way (on its solid): the piece of an
     oak a tiny had dug stopped for 22 s at its bake. Not kept. Kept instead: each element's edits
     as a log kept by element and moved on (`World::local_log`, not made again at every commit),
     and asked of a whole batch of points at once in `Composed`, not one at a time.
4. **Settling has a budget.** Tipping advances by the clearance a broad phase finds (fewer, larger
   steps), and obstacle queries go through a BVH over elements, so cost follows contacts, not pile
   size; `FALL_LIMIT` stays as the hard stop.
   *Done 2026-11-28* (played session, carving drawn in the background: all actions 10.9 → 2.8 s,
   cuts 6.5 → 0.5 s, worst cut 1.13 s → 124 ms, no frame of settling after it over 41 ms):
   - `tip` asks only the points that go down as it turns, and only as far as a whole step's turn
     reaches; `touching` skips elements whose bounds are beyond reach of every point. Both exact
     (the session's 655 outcomes unchanged).
   - Cells are made in the element's own frame and kept by what they are made of (the element
     wherever it stands, and the terrain's carves that reach it), across actions up to
     `MAX_KEPT_CELLS`: a piece tipping is not made into cells again at each pose it passes, nor all
     of them at every terrain stroke anywhere.
   - A tip turns up to 15° a step (was 5°): the step is still at most 0.9 of the clearance, so
     nothing is passed through.
   - **`SETTLE_BUDGET`**: settling counts the points it asks (deterministic, not timed). Out of
     budget, a fall stops where it has safely got to (part of a tip, part of a drop), and that and
     what has not yet fallen are carried over (`World::unsettled`). `Action::Settle` settles them
     further; `play` sends one each frame while any is left. Logged like any action, so replays hold;
     its changes are undone and redone with the action they continue (`Done::continues`).
     `World::apply_settled` settles all at once, for tests and tools. The fall suite's kept hashes
     were made again (same on `-O`, dev and `-O0`). Test:
     `settling_left_for_later_settles_and_is_undone_with_its_action`.
   - Not done: a BVH over elements. Elements are found by a scan of bounds, which costs little next
     to asking them; it matters at thousands of elements near one another, and the budget bounds a
     frame either way.
5. **Elements have levels of detail.** A carved element is drawn for the size class that sees it
   (tiny, person, giant), chosen by distance like chunks, within a triangle budget per element.
   *Done 2026-11-28:* `Carver::carve_at(scene, carving, level)`: each level doubles the grid's cell
   (bricks are kept per cell, so levels share nothing and spoil nothing), to no coarser than a
   sixth of the element along. Never more than `MAX_CARVED_TRIANGLES` (60,000): past it, the next
   level. `World::set_view(eye, size)` (`play` calls it each frame) draws each carved element at
   the level its distance in viewer heights asks (finest within 8 heights, a level coarser at each
   doubling, `MAX_LEVEL` 3), with a quarter's hysteresis so it does not flicker at the line; a tiny
   close to a person's carving sees it finest, a giant far coarser. Redrawn in the background like
   any carving. Test: `a_carved_element_is_drawn_in_its_budget_and_coarser_far_away` (a bridge
   carved 120 times: 37,862 triangles nearest, 6,101 farthest).
   *Played by hand 2026-11-29:* a tiny sawed 330 strokes of 12.75 mm into a cut piece of an oak.
   Its grid was no finer than the original tree's length ÷ 1024 (7.8 mm, three cells across a
   stroke), and at stroke 260 the whole piece passed the budget and went a level coarser all over
   (15.6 mm): pits drawn as a few flat facets where the tiny stood. Each stroke made the finest
   level's bricks, then threw them away. *Done:* the grid is bound to the strokes and their maker
   (`FINEST_ALONG` 16,384: 2 mm here), and each brick is drawn at the level its own distance
   from the eye asks (`Carver::carve_seen`; finest within 4 viewer heights, `BRICK_FINEST_WITHIN`),
   a coarser brick standing for eight finer. Over budget, the rings about the eye narrow first
   (`RING_SHRINKS`), then every brick goes a level coarser; each source remembers how far it had
   to go, and the remade surface is counted before anything is kept. Where bricks of two levels
   meet, skirts hung into the solid close the seam. `set_view` draws a carved element again once
   the eye has moved a viewer height. Kept triangles ask only the edits near them. The session's
   last strokes: 551 → 164 ms each (made in the background in `play`), near the eye a 2 mm grid
   all along, within the budget. Test: `a_long_dig_is_drawn_finest_about_the_eye_within_the_budget`.
6. **Budgets are laws.** A heavy-play corpus (sessions like this one, kept as logs and replayed) holds
   every action under a time budget and every element under a triangle budget, so growth is caught
   by tests, not by playing.
   *Done 2026-11-28* (`engine/tests/budgets.rs`), counted rather than timed, so they hold on every
   machine and in a debug build:
   - `the_carved_bridge_session_keeps_every_budget`: the session that ran the graphics card out of
     memory (`engine/tests/corpus/carved-bridge-cut.jsonl`, 655 actions) played again as the window
     plays it: every element within `MAX_CARVED_TRIANGLES` and all within 600,000 at every stroke
     and cut (now 53,010 and 97,468 at most; were 1.2 M and 4.5 M), no action's settling past its
     budget (20,692 points at most).
   - `a_long_dig_asks_no_more_of_its_edits_late_than_early`: 2,000 strokes in one place; near its
     surface a point asks 48.9 edits after 500 and 48.0 after 2,000 (`edit::edits_asked`, a count
     per thread). Unbaked it was 186 and 680, and the test fails so.
   - `a_long_dig_asks_no_more_of_its_edits_late_than_early` holds far points outside the bake
     too (step 3). Not held to a budget: wall time (kept out of tests, as it differs by machine;
     the tracing spans measure it).

### K. The inspector (one to one and a half weeks)

A separate project, `inspect/`, in which a person (and, by its command line, an agent) can follow
how the SDK, engine, `play` and `make` work together, and why the world is as it is.

- **Read only, outside the engine's dependencies**: it reads files the engine and tools write and
  links nothing of theirs at run time, so the engine keeps its invariants (no Bevy, no host
  capabilities, determinism) whatever the inspector does.
- **Inputs, all made, none written by hand**:
  - the code map: crates, modules, public types and their dependencies, from `cargo metadata` and
    rustdoc JSON, with each concept of `ARCHITECTURE.md`'s glossary placed on its module
    (`inspect/gen.sh`, run in CI so it never drifts);
  - E's action log (`plateau-log 1`) and Chrome traces;
  - F's world graph, read from `plateau-world 2` saves.
- **Storage**: SQLite (recursive queries for walking the graph), filled by `plateau inspect load`.
  A graph database only if queries across many worlds are wanted later, at the gallery and server
  stage.
- **Views** (a local web page, a graph library such as Cytoscape.js; nothing served beyond
  `localhost`):
  1. **Architecture**: crates and modules, which depends on which, where each concept lives, and
     which layer (SDF or Scene) it belongs to.
  2. **An action's path**: one log line, with the stages its trace passed through in order (input,
     rules, tool, promotion, edit log, water, invalidation, sampling, meshing), each linked to its
     code, and what its `Delta` changed.
  3. **An object's history**: one object's timeline: placed, carved, cut (`derived_from`),
     carried, fell, landed on (`rests_on`), owned by, each step linked to its log line and save
     records.
  4. **A world's graph**: objects and their relations at any revision, stepping through the log.
- **For agents, a command line over the same data**: `plateau inspect why <id>` (an object's
  history as text), `plateau inspect trace <seq>` (an action's path), `plateau inspect owns
  <module>` (what a module owns and who calls it).

**Done when** the showcase's save and log load; its trunk's history shows planted, carved, cut, carried
and laid as a bridge, each linked to its log line; the carve's path shows every stage it passed
through in order; the code map is made by `inspect/gen.sh` with nothing written by hand; and
`plateau inspect why` gives an agent the same history as text.

*First slice done 2026-11-29 (the done-when met; read, not yet used by hand on a played session):*

- **The engine's side**: an action's `apply` span names its line of the log (`seq`,
  `ActionLog::next_seq`), and the stages are spans of their own: `edit_log` (terrain and element),
  `promote` (also when a carve into an element promotes it), and a chunk's `chunk_sample`,
  `chunk_mesh`, `chunk_shade`, `chunk_simplify`, `chunk_skirt` beside `tool`, `rules`, `water`,
  `commit`, `bake`, `support`. Nothing else changed: every kept hash holds.
- **The showcase kept** (`inspect/showcase/`, made by `engine/tests/showcase.rs`, `PLATEAU_KEEP=1`
  to write again): a tree placed, a hill raised, a tiny's home carved into the trunk, a cave dug, a
  shovel refused, the tree chopped, the trunk carried and laid down, undone and redone; the save it
  began from and ended with, its log, and a Chrome trace with the chunks each action made stale made
  again at a person's levels, as `play` would. The test fails if the saves or log made are not the
  ones kept, and checks every line has its `apply` span.
- **`inspect/` (`plateau-inspect`)**, a crate that links nothing of Plateau's (SQLite through
  `rusqlite`, `tiny_http`, `serde_json`): it reads saves (`save`), logs (`history`: what happened
  to each object, in words, following who holds what from `Grab` to `Drop`) and traces (`trace`:
  nested by time on each thread; inside an `apply`, that action's; after it, until the next, what
  followed from it), into one store (`db`), and answers from it (`query`):
  - `plateau inspect why 3`: the trunk, from its original on: placed (log 1), carved by a tiny with
    a saw and promoted (3), a shovel's cut refused (5), cut into #2 and #3 (6), cut from #1, fell,
    carried (7), laid down (8), undone and redone (9, 10), with every relation each line added or
    took away (`+rests_on #3 the terrain`), and what holds now.
  - `plateau inspect trace 3`: the carve's path: `apply` → `mesh_sdf` → `tool` → `rules` →
    `edit_log` → `promote` → `carve` (12 bricks) → `commit` → `bake` → `support`, each with its time
    and where it is opened (`engine/src/live/action.rs:541`), then the 39 chunks it made stale made
    again (sampling 122 ms, meshing 13 ms, shading 47 ms).
  - `plateau inspect owns live::falls`: its doc, the concepts placed on it, its types, functions and
    constants, the spans it opens, what it uses and who uses it.
  - `serve`: four views on `127.0.0.1` (Cytoscape.js): the crates and modules coloured by layer, a
    glossary word lighting where it lives, a module clicked saying what it owns; an action's path;
    an object's history; the world's graph at any line, by a slider (the end save's relations with
    later lines undone).
- **The code map, made by `inspect/gen.sh`** (`plateau inspect gen`), nothing written by hand:
  crates and what each is built with (`cargo metadata`); modules, docs, types and functions with
  their lines (rustdoc JSON with private items, asked with `RUSTC_BOOTSTRAP=1` of the pinned
  toolchain in `target/inspect/cargo`; 3.5 min the first time, for `play`'s Bevy); which module
  uses which and the 56 places spans are opened (the sources); all 41 glossary words placed on their
  modules (every place found); the two layers from `ARCHITECTURE.md`. Written to `target/`, never
  kept, so it cannot drift; the inspector's tests make one from the sources alone.
- Tests: `inspect` (11): the trunk's history in order, each step by its line; the carve's stages in
  order, each linked to its code, then its chunks; the graph at any line; the save, log and trace
  readers; places, uses and the glossary of the code map.

*Second slice 2026-11-29:* `play` opens an `input` span on a frame that may act (a key pressed, a
button held, a boat steered, settling left over), with the keys and buttons, about the `apply` it
asks; the inspector counts what holds an action as that action's, its first stage (`input` →
`apply` → …), and a span of that name holding no action as no action's. `plateau inspect spans
NAME [--top N]`: the longest spans of a name, each with its log line and what it holds, by name
(on the pond tour's trace: the slowest chunk 362 ms on a worker, 246 of it sampling).

*Used on a session played by hand 2026-11-29* (a tiny digging by the pond, 104 actions, 184,160
spans): `spans apply` named the stalls' stage at once (`mask`), and `trace 103` read `input` (the
`X` key) → `apply` → … → `mask` 8.7 s, then the 17 chunks it made stale. Not done: queries across
many worlds (no need yet).

---

### P. One way things move (one week; before L)

Played by hand 2026-11-29 on `pond-sketched`: a person stood on the raft and pressed `F`; the raft
glided off to the other end of the pond, the person stayed where they were and fell into the water;
the raft came to rest 5 cm inside the stone of the mossy rock's shelf. Investigated:

- The raft is the area's own solid scene object (`made/pond-sketched/area.rs:249`); `F` starts it,
  and the area's `tick` sends a `SetTransform` each frame along a straight line (`area.rs:350`). The
  engine puts it where it is told (`scene.rs`, `apply_for`): against nothing, carrying nothing.
  `Body::step` collides with where solids are, knowing nothing of the ground moving under it.
- The motion is in `tick`, outside `World::apply`: `Action::Interact` only asks the rule book, the
  script is called apart from it. Neither the log nor the save holds the raft's journey.
- It is one of five ways things move, each with its own rules:

| How it moves | Checked against | Carries what is on it |
|---|---|---|
| A script's `SetTransform` (areas and elements) | nothing | nothing |
| A boat paddled (`Steer`, `physics::step_floating_move`) | water depth and one probe at the bow, the terrain alone | its pilot alone |
| Falls and tips (`live/falls`) | the terrain and placed elements, not an area's own solids | nothing moves along; what rested on it falls after |
| Set down (`Drop`, `World::place_to_set_down`) | everything solid: pushed out the nearest free way, or it stays in the hand | — |
| Bobbing (`animate`) | shown only | — |

So "nothing enters a solid" and "what stands on a thing goes with it" hold in some paths and not
others, and a script breaks both freely. `AGENTS.md` asks for `Command` verbs to be engine-clamped.

- **One move** (`World::move_solid(what, to)`): every mover goes through it (a script's
  `SetTransform` of a solid, `Steer`, a fall's step, a set-down). Swept from where it is toward
  where it is asked, against the terrain, every element and every solid scene object (an area's
  too), it stops at first contact: a script asks, the engine decides. The raft stops at the shelf.
- **What rests on it goes with it**: a body standing on it (a contact as `standing_on_placed`, for
  any solid, an area's objects too) and the elements resting on it (`rests_on`, followed through the
  graph: a log on a boat), by the same move and turn, each swept in its turn. What is blocked is
  left, and falls as anything does. `Steer`'s carrying of its pilot becomes this.
- **A body in the way** is pushed if it may be (as `ApplyImpulse` is clamped), or the mover stops.
- **Scripted motion on the world's clock**: a solid's motion that a script starts (`F` on the raft)
  is stepped by the world at a fixed rate, deterministically, within a budget per frame as settling
  is; started by a logged action and advanced by logged steps (as `Action::Settle` carries settling
  over), so a session riding the raft replays bit for bit. Where a moved solid rests is saved.
  Motion only shown (bobbing, swaying reeds) stays shown only.
- **In the graph**: a body or element carried is `rests_on` the mover while it rides; the inspector
  shows a ride as one history ("stood on the raft, carried 11 m, left at the shelf").
- **Laws**, kept by every test world: nothing a move leaves is inside a solid (past a tolerance of
  its size); a rider standing on a mover before a move stands on it after, unless blocked; a moved
  solid's place replays.

**Done when** `engine/tests/moves.rs`: the pond's raft, started with a person on it, carries them
across and stops at the rock's shelf with no part in the stone, the person still aboard; a log laid
on a paddled boat goes with it and is left on the shore when the boat meets a stone too low to pass
under; a falling piece meets an area's solid object (the raft) rather than passing through; a
script asking a solid into a wall is stopped at the wall; the session played by hand
(`tests/corpus/`) replays bit for bit, and the inspector tells the ride.

*Done 2026-11-29 (headless tests only; not yet played by hand):* `live::moves`.

- **The one move** `World::move_solid(Mover, Pose, rider, aboard)`: a `Mover` is a placed element
  or a scene's solid object (`Mover::Object { owner, id }`: the pond's raft is `(0, 100)`). Swept
  from where it is toward where it is asked, a step at a time (as far as every one of its points is
  known to be clear, `0.9` of it, at least half a stop), against `World::solid_distances`: the
  terrain without the world's water, every SDF element, every placed scene element's exact solid
  (`MeshSdf`, signed), every solid of an area's own scene (`SceneWorld::area_solids_overlapping`,
  each area's solid meshes made exact solids once, at load), and a body in the way. A point within
  a stop (1 % of the mover's size) of something that would go deeper than it was as it set off, or
  a quarter of a stop, stops the move (`sweep`): a raft the pond moored 1.4 cm into its beach is not
  stuck there, and no move ever takes a point further in. A move goes at most its own size and
  turns at most half a radian (the rest is reached by later moves). What gives way is no obstacle
  (`gives_way`: water, and leaves — the raft glides over the lily pads; a body still stands on
  them). Its points: every corner of its solid meshes and the corners of their faces split along
  their longest edges to the points' spacing (`surface_points`), so a log's long thin faces are met
  all along it; a carved element by its cells, as falls ask it.
- **What rests on it goes with it**: the body standing on it (`World::standing_on`: an area's object
  or a placed element), and every element resting on it alone, or on what rides it, followed through
  the graph (`riders_of`), each moved as what it rests on moved and swept in its turn. What is
  stopped is left where it was stopped, its `rests_on` taken, and settles (falls, floats) with the
  move; what rests on it and on something else is asked again where it now is. A body in the way is
  pushed along if it has room there; else the mover stops at it.
- **Scripts on the world's clock**: `World::tick(dt, actor, ps, …)` runs the areas' and elements'
  `tick` at `TICK_HZ` (60), at most `TICKS_PER_FRAME` (4) a frame, with the world's time
  (`World::clock`). A script's `SetTransform` of a solid instance that stays solid is no longer made
  by the scene (`SceneWorld::defer_solid_moves`): within its band about where the solid rests (half
  a percent of its size across, five up and down, 0.05 rad turned) it is only shown
  (`LiveInstance::shown`, drawn by `play`, never collided with); beyond it, it is asked of
  `World::apply` as `Action::Move { moves }` (each `Asked { what, to }`) and so logged, and the log
  replays the motion without the script. A move refused at once is not logged; while the script
  asks the same refused place, it is not asked again. `F` on the raft is `Action::Interact`, then
  the script's own `interact` (`World::interact`, with the actor, for what it asks of solids).
- `Steer` paddles through the same move (`step_floating_move` says where the water takes the boat;
  the move sweeps it there, carrying its pilot and what is aboard). Water's floor is looked for
  under the water, not above it (a bar of stone over the pond is no floor), and lily pads are not
  floors or bows' walls (`physics::probe_solid_floor_y`): the garden's boat had stopped at the
  first pad. Something let down onto water is not let down through what is above the water
  (`World::blocked_going_to`): a log placed over the raft fell onto it, not through it to float.
- Falls meet the areas' objects (`obstacle_distances`: their exact solids, signed, as fields), and
  contacts find them (`touching`): what rests on the raft `rests_on obj:0:100` (`Node::Object`),
  held up as by the terrain (`grounded`). A set-down is lifted out of every placed element's exact
  solid and the areas' objects (`lifted_clear`), not only out of the fields. `solid_points` (what
  falls and contacts touch with) is `surface_points` now: a two-metre log across a boat touches its
  gunwales, not only the water beyond them.
- **Summary**: `moved` (`Moved { what, from, to, met, carried, left, pushed }`). **Saved**: `object
  <owner> <id> pos … rot … scale …` for each area object not where its scene put it; opened or
  reloaded, it is put back there. **Inspector**: `history::rides` (a rider carried by one mover over
  consecutive moves, as one history), `plateau inspect rides`, and a `rode` event in each element's
  history: "@local stood on the area's object 100 (lines 2 to 555), carried 10.34 m from (33.20,
  -0.31, 41.60) to (36.47, -0.32, 31.79); still aboard; the area's object 100 stopped where it met
  the terrain".
- **Laws** (`laws`): `moves_keep_clear` (every solid an outcome moved and everything it carried is
  no further into anything than `MOVE_TOLERANCE`, 2 % of its size), `objects_clear` (in
  `world_graph`, kept by every test world: every area object moved rests clear). The rider staying
  aboard is asked frame by frame in `moves.rs`.
- `engine/tests/moves.rs`: the raft, pushed off with a person aboard, goes 10.3 m and stops at the
  shelf, clear of the stone, the person aboard every frame; a felled log (a new element,
  `elements/log`) let down across the garden's boat rests on it, is carried 0.97 m as the boat is
  paddled east and left at a bar of stone sculpted over the pond above the gunwale and below the
  log's top, falls into the water and floats there while the boat goes on under the bar to the
  shore; a log let fall over the raft rests on it; a wall sculpted across the raft's way stops it
  north of the wall; a ride logged replays bit for bit (the save's `object` record too), and opened
  again the raft is where it was left. The kept session `tests/corpus/raft-ride.jsonl` is that
  ride made headless, not played by hand.
- Not done: a fall's step carries nothing (what rested on what falls falls after it, as before);
  bodies are not graph nodes, so a body's ride is in the `Moved`s, not a `rests_on`; an element's
  own scripted solid parts move through the move but are not saved; scale asked by a script is
  shown, never made. Falls (`live/falls`, against `obstacle_distances`) and set-downs
  (`lifted_clear`) do not go through `move_solid`: they meet the same solids by their own paths, so
  "every mover goes through it" holds for scripts, `Steer` and `Shove` only. Script-moved solids are
  not in undo (an undo after a ride undoes what fell, not the ride).
- *Review of 2026-12-03:* a script could still put a solid anywhere by making it passable (`SetSolid`
  false, or hidden), moving it, and making it solid again. Becoming collided with is now the
  world's to allow (`Applied::solidify`, `World::solidify_asked`): only where it is clear of every
  solid (past `MOVE_TOLERANCE`) and of the player; else it stays passable and waits, asked again as
  it or the player moves (a door shut on someone in its doorway is solid once they step out).
  `moves.rs` `a_script_cannot_make_a_solid_inside_the_ground_by_unsolidifying_it_first`. The door
  fitting rig, a scene of its own, does not defer.

### Q. Detail at the viewer's size (one to one and a half weeks; after P, before L)

Played by hand 2026-11-29 on `pond-sketched`: the tiny saw blades of grass stand up only close by;
a little further off they were stumps, and new blades rose out of the ground as the tiny walked.
Investigated:

- Each ring of chunks about a viewer is asked for as a viewer of its own level would see it
  (`Key::asked`, `chunk::level_size`): the tiny's own ring (voxels of 1 mm) reaches about 10 cm,
  six of their heights; the next is asked for a 3.9 cm viewer, the one after for 7.8 cm.
- The pond grows its blades in `sample` and fades them by `view.sees(0.005)` (`area.rs:1021`): full
  in the tiny's ring, 28% of their height in the next (the stumps), none beyond.
- So what is a forest to the tiny counts as detail finer than a viewer sees one ring out. Right for
  a person's or a giant's world (each ring shows what its viewer would see, and `sizes_agree`
  holds), wrong for the tiny. And it breaks `AGENTS.md`'s layer rule: thin, repeated details
  (grass blades, reeds, flowers) belong to the scene layer, not to `sample`.

- **A scatter layer**: an area or element declares, as data, what it scatters (`scatter()` in
  `plateau:region`: a mesh made with `MeshBuilder`, how dense, on which materials and slopes, at
  which sizes of viewer, how it leans and varies), checked and capped on load as scenes are. The
  engine places the instances chunk by chunk about the viewer, at the viewer's own size whatever
  the ring, on the surface the chunk found, seeded by place, so the same on every machine;
  thinned with distance (fewer, not shorter), faded in over a ring rather than popping, drawn
  instanced. What the terrain carves away takes its scatter with it (a chunk made again makes its
  scatter again).
- **Not solid, not carved**: scatter is seen (and may sway), never collided with or saved; a solid
  repeated thing stays a scene instance.
- **The pond and the garden move their blades, reeds and flowers to it**; `make/GUIDE.md` tells
  Claude to scatter what is thin and repeated and to keep `sample` for what can be carved. A law:
  a made area's `sample` holds no detail thinner than its finest level's voxel for the sizes it is
  played at, measured, as `sizes_agree` is.
- **Budgets**: instances drawn about a viewer within a number (a tiny's meadow, a person's), and
  the frame rate of J kept (≥ 90 for the tiny on `pond-sketched`).

**Done when** the tiny on `pond-sketched`'s meadow sees blades standing at their full height out
to where the chunks end, thinning with distance, none rising out of the ground as they walk (the
tour's frames compared as they move); carving the meadow takes its blades; a person sees the same
meadow as grass, not as stumps; every kept hash of what is carved holds; the tour holds ≥ 90 frames
a second for the tiny.

*Done 2026-11-29 (headless tests and the tour; not yet played by hand; the frame rate not measured
on mains):*

- **`plateau:region@0.3.0`**: an optional export `scatter: func() -> list<scatter>`; a `scatter` is
  a `mesh-data` (its foot at the origin, up +y), a density a square metre, the materials it grows on
  (bits), how upright the ground must be, the heights of viewer it is for, lean, vary and sway. The
  host is 0.2.0's (`check::HOST`, `HOST_0_2`, `HOST_0_1`: all three load; a `0.2.0` module scatters
  nothing). Read and capped by `wasm::Wasm::scatter` (at most 8 kinds, 2 048 vertices and 6 144
  indices each, a density up to 40 000, every number in range: `Scatter::check`). The SDK:
  `Area::scatter`, `Element::scatter`, `Scatter::of(mesh, density, on, from, to)` with
  `.lean(..)`, `.upright(..)`, `.sway(..)`; bindings made again.
- **`scatter`** (engine): `Scatters::of_tiles` (each area's kinds on its own tile, seeded by place);
  `kinds_for` adds a placed landform's kinds over its bounds (`CompiledElement::scatter`,
  `SdfElementEntry::scatter`). `place`: a grid of cells a kind's density gives, one candidate a
  cell at a place its numbers say, on every upward surface of the chunk under it that is upright
  enough and of a material it grows on, in the chunk's own space (so neighbours never both place
  one), at the viewer's own size (`viewer`, their finest level: a chunk asked for a 3.9 cm viewer
  still scatters the tiny's blades), never within a voxel of a carve (a dug pit is bare, whatever
  its material: the pond's turf is grass eight centimetres down). Thinning (`thinned`): every one
  out to `FULL_HEIGHTS` (16) of the viewer's height or the thing's, then about an eighth each time
  a ring's distance doubles, chosen down a tree of the grid's cells four to one, so a farther ring
  keeps a subset of a nearer one's, each where it was, the same turn and size. `MOST_A_CHUNK`
  (4 096). `chunk::make_scattered`; `Made::scattered`, `scatter_kinds`.
- **`play`**: the chunk workers make chunks scattered for the viewer they are shaded for, and add
  each placed thing's mesh to the chunk's own (`chunks::scatter_into`): it fades in and out with its
  chunk (the 4×4 dithered cross-fade, so what a nearer ring adds fades in about what it keeps) and
  casts shadows; the surface material is now lit on whichever face is seen (`double_sided`). Sway is
  kept as data, not yet drawn. The tour has three stops in the meadow (outside the garden's wall):
  `tiny-in-the-meadow`, `tiny-walking-in-the-meadow`, `person-in-the-meadow`.
- **The pond** gives its blades (tufts of three, 400 a square metre, for viewers 5 mm to 12 cm),
  tussocks and wildflowers (for everyone) as scatter; its `sample` no longer grows blades, and its
  scene no longer places tussocks and flowers (the reeds stay scene instances: the pond's script
  sways them). **The garden** scatters blades for the tiny and daisies for the tiny and a person
  (it had none); its sample and kept hashes are unchanged. **The hill** element scatters moss
  sprigs for the tiny and ferns for a person on its mossy shoulders.
- **The law `rings_agree`** (`laws`, run by `plateau check`, `make/GUIDE.md`): for each size a
  player is and its next three rings, rays from just above the ground all over the area (a 16×16
  grid of spots found from above, not only the described places as `sizes_agree` looks), each a
  ball the ring's voxel wide, as the viewer's own level and the ring's see it; a stop one sees the
  other must see within two of the ring's voxels. The pond before Q broke it ("a tiny sees, at
  their own level, a surface that the ring of chunks 2 out from them does not: 1.8 cm"); the pond
  and the garden now keep it, and `plateau check pond-sketched` keeps every law.
- `engine/tests/scatter.rs`: the tiny on the meadow sees blades in every ring out to the coarsest,
  as tall as at their feet, 400 a square metre out to 1.5 m, then 96, 5.8, 1.2, 0.1 …; as the tiny
  walks toward a spot its chunk is made at levels −4, −5, −6, −7, −11 and every blade a coarser one
  had is in the finer at the same place, turn and size, its foot within two voxels, more about it
  (none rises); a pit dug in the meadow has no blades; a person's rings hold tussocks and flowers
  and no blades, and the pond keeps `rings_agree`; all a tiny's wanted chunks in the meadow hold
  7 148 (at most 100 in one); a placed hill scatters its own sprigs within its bounds; an area
  answering blades in `sample` breaks the law. Every kept hash holds (the garden's; the pond keeps
  none); the corpus sessions replay (`tiny-pickaxe-in-rock`, by the pond, too).
- **Frame rate**: measured this time on battery, the GTX 1650 held by its driver to 20 W (`SW Power
  Cap`, 99 % busy), so every stop ran at a third of what was measured on mains (the tiny 172–181
  then). Under the same cap, the same tour with the pond before Q against the pond with scatter:
  the tiny at the crack 56 → 54 frames a second, in the cave 54 → 55, in the meadow 54 → 53,
  walking there 46 → 45, running along the wall 45 → 45; triangles 827 k → 876 k at the crack.
  Scattering costs about what the blades in `sample` did; ≥ 90 on mains is expected, not measured.
  (A first version kept a quarter each ring and placed 33 000 about the tiny, 1.24 M triangles, 10 %
  slower: thinned to an eighth.)
- Not done: sway drawn (a vertex shader); scatter on promoted (carved) scene elements; the tour's
  frames compared automatically (the engine test does it for the placed blades). Scatter is merged
  into each chunk's mesh, not drawn instanced as first planned, and the budget is per chunk
  (`MOST_A_CHUNK`), not per viewer.
- *Review of 2026-12-03:* a chunk over `MOST_A_CHUNK` was cut off where the count ran out (filled
  from one corner); it is now thinned a step further down the tree until it fits, evenly
  (`scatter::tests::a_chunk_over_its_most_is_thinned_evenly_not_cut_off_at_one_side`).

### L. Characters players make (two weeks; the giant dropped)

A character is made as an element is: a sandboxed `.wasm` module, by a player with Claude, and
changed later. What it can do is bounded data the engine reads; what it does with it is the
engine's physics, never the module's.

- **`plateau:character@0.2.0`** (WIT): `body()` (height, mass, a capsule or a few balls for
  collision, its mesh as **parts hanging from joints** — `root`, `chest`, `neck`, `tail`, and
  `shoulder`/`elbow`/`hip`/`knee` limbs indexed 0 left, 1 right, 0..=3 for a quadruped — so the
  renderer turns a made character's legs and hands every frame exactly as it does the built-in
  figure's), `capabilities()` (walk, run and swim speeds, jump height, strength as the
  mass it carries, reach, grip; at most a fixed number, each finite and in range, checked on load
  as element outputs are) and `abilities()` (named, each made of the engine's verbs: a tiny's
  climb is a grip on steep ground, a strong person's shove an impulse). No host capability beyond its seed
  and params.
- **Sizes become a range**: `Body` takes its height and capabilities from the character, not from
  `Size` (`CONCEPT.md`'s open question, decided for a range); what the tiny and the person do today
  become two made characters.
- **The giant is dropped first** (decided 2026-11-29), before any character is made for it: the
  `Size::Giant` size, `3` and its tour stops, the giant's laws and kept hashes (`sizes_agree` asked
  of two sizes), the rings' coarsest levels kept only as far as a person needs, the giant's
  abilities and caps, and what areas, elements, `make/GUIDE.md` and `CONCEPT.md` say of
  it (about a hundred places in the engine, `play`, `make` and the SDK; a dozen areas and elements).
  Areas made for three sizes keep working: what they give a giant is simply never asked.
- **The rule book caps capabilities** per area (`RuleBook`: most height, speed, strength, which
  abilities), as it caps sculpting today; a character beyond a cap is held to it there.
- **Changing it later**: `Action::Become { character, params }`, logged and undone like any action.
  Everything the character is part of is asked again, as a refit is (`live/refit.rs`): what it
  carries it may no longer hold, a seat it may no longer fit; a body with no room to grow is
  refused, as today.
- **In the graph**: players' nodes become characters' (`plays_as(player, character)`); ownership
  stays the player's.
- **Saved**: `character @player module sha256 params …`.
- **Laws**: capabilities within their caps; a body never inside a solid after a change; a
  character's log replays.

**Done when** the giant is gone (no `Giant` left, every law and kept hash holding for two sizes);
two characters made with `plateau make-character` (a nimble tiny that climbs, a strong slow person)
are played and swapped mid-session; carrying and speed follow their strength; a character grown too
large for where it stands is refused; the session replays bit for bit.

*Done (2026-11-30).*
- **The giant dropped**: `Size` is now `[Tiny, Person]`, `LARGEST = 3.4`, `rings::COARSEST = -1`,
  `3` and giant tour stops removed, `areas/garden/area.rs` rebuilt with all tiny/person hashes
  bit-identical; older 3-size `.wasm` areas skip discriminant `2` on `describe`, and older saves
  with `"giant"` in `RolePolicy` decode cleanly as `Person`.
- **Characters players make**: `sdk/wit-character/character.wit` (`plateau:character@0.2.0`),
  generated `sdk/src/character_bindings.rs`, `sdk/src/character.rs` (`Character` trait + `character!`
  macro); `engine/src/character.rs` (`check_character`, `CompiledCharacter`, `CharacterCatalog`,
  `CapabilityCaps`); `BodyProfile` + vertical wall climbing + `Body::fits_dimensions` in `body.rs`;
  `check_carry_with_strength` in `cut.rs`; per-tile `caps` in `RuleBook`; `Node::Character` and
  `Kind::PlaysAs` in `graph.rs`; `character @player <module> sha256 <hex> [seed] [params]` in
  `WorldSave` and `modules::seal`; `Action::Become` with room checks, seat/held-item/boat refitting,
  undo/redo, and bit-exact replay in `live/characters.rs`; `laws::{character_within_caps, body_clear,
  character_nans_unseen}`; `plateau make-character` / `check-character` + `make/CHARACTER_GUIDE.md`;
  two carried characters (`characters/modules/nimble-tiny.wasm`, `characters/modules/strong-person.wasm`)
  cycled via `J` or `--character` in `play/`. Verified in `engine/tests/characters.rs` and
  `make/tests/make.rs`.
- **Made characters move their limbs for real** (decided with the badger review): `mesh-data` is a
  list of `part`s, each with a `joint` and a `pivot`; `play/src/figure.rs` builds one entity per
  joint under `CustomFigure` and drives them from the same `Pose` as the built-in figure (biped
  alternate legs, quadruped trots diagonal pairs 0+3 / 1+2; knees bend, arms counter-swing, tails
  swish). The nimble tiny and the strong person (2 hips + 2 knees + 2 shoulders + 2 elbows + neck)
  and the badger (4 hips + 4 knees with the clawed front paws on the front knees, neck head, tail)
  are built with `PartsBuilder`. Engine validates part count, limb indices, pivots, and the same
  vertex/index caps across all parts.
- **One gait** (`engine/src/gait.rs`): each foot follows a path through its stride, and two-bone leg
  inverse kinematics from the rig's hip and knee pivots plants it; the body sinks only as far as the
  farthest-reaching leg needs. The built-in figure walks on it too. `BodySpec::{rig, legs,
  seat_drop}` say where parts hang and how a character stands and sits. The interface is
  `plateau:character@0.2.0`; a module made for `0.1.0` is refused with a note to build it again.

*Review of 2026-12-03 (P, Q and L against this plan; the characters played by hand):*

- **Back to yourself**: `J` went from the built-in figure to the made characters and never back.
  `Action::Unbecome` makes the player themself again, as tall as before they became any character
  (`ActiveCharacter::own`, saved as `character … own <metres>`); `J` goes round yourself, each
  module, yourself again, and goes on past one refused for want of room. Undone and redone as
  `Become` is (`WorldAction::Become { before, after: Option<…>, before_size, after_size }`).
- **Undo kept**: undoing or redoing a change of character where the old body has no room was
  `Denied`, which dropped it from history for good; it is `Unchanged` now, kept for when there is
  room. A redo into a body of balls asks for room as becoming one does.
- **Caps where the body stands**: a character was held to the caps of the tile where it became one,
  and a load always used tile `[0, 0]`. `ActiveCharacter` keeps what its module asked (`raw`) and the
  tile it is held to; `World::hold_to_caps` holds it again as it walks into another tile (asked by
  `apply` before every action, so a replayed log meets the same caps, and by the window every
  frame). A height cap shrinks its mesh, pivots and shove with it. Law `characters_within_caps`,
  kept by every world (`world_graph`).
- **A character is as tall as it is made**: the size keys grew a made character's profile (strength
  by the cube) outside `World::apply`, its caps and its log; `Body::grow_to` now refuses a body with
  a character, and the window says to press `J`.
- **Every capability does something**: `reach` scales how far the window lets a character sculpt,
  place, chop, grab and shove; `swim` is its pace in water deep enough to swim (or held up on it);
  the `shove` ability is `Action::Shove { id, way }` (`X`): a loose element given the ability's speed,
  less as it outweighs the character's strength, slides until friction stops it, through the one
  move, and is undone as a relocation.
- **Pose in the engine** (`engine/src/pose.rs`): `Motion` (eased from the body's motion) and
  `pose(build, motion)` give every joint's turn; `play` draws the built-in figure and made
  characters from it. Feet turn at a new `ankle(i)` joint (added to `0.2.0`; old modules never send
  it) and stay flat while planted, landing on the heel and pushing off from the toes; the chest
  turns against the hips, leans into a run and over the planted foot; the head stays level; arms
  swing against the legs, bent more running; a quadruped walks one foot after another and trots in
  pairs (`gait::limb_offset` with `Stride::running`), nods, swings its tail, and lies down on a seat.
- **Looks**: a character's vertex is drawn its tint (it was the material's dark base colour times
  the tint, and the ground's grain: skin was drawn as bark). `MeshBuilder::loft` (elliptical rings
  along a path) shapes torsos, heads and animal bodies. The nimble tiny, the strong person and the
  badger are sculpted again (jointed chest, faces, hands, boots or paws on ankles).
  `plateau look-character NAME` draws a character's sheet with `plateau_engine::look` (on the CPU:
  standing, walking, running, jumping, sitting; side, front, three-quarters), and `plateau
  make-character` shows Claude its sheet once to make it better, as an area is shown its pictures.
  `plateau-play --characters-tour FOLDER` photographs each character standing, walking and running.
- **The giant's leftovers**: `made/pond-sketched` and `made/forest-beside-pond` still named
  `Size::Giant`, so `plateau check` no longer built them; their giant places are gone and both keep
  every law again. `make/GUIDE.md` no longer tells Claude of giants.

### M. Seats, controls, and what a character can work (one and a half weeks)

An element says, as data, what it offers a character; the engine matches the two and carries what
each does to the other. Neither module calls the other.

- **Affordances** (`affordances()` in `plateau:region`, beside `params`): seats (where, facing, the
  heights and masses they fit), controls (named axes and buttons, where they are reached from),
  handles, doors. Checked on load.
- **Matching**: a character takes a seat it fits and reaches a control it can reach (`reach`,
  height); a control may ask for a key (`owned_by`, or a declared kind, O). A tiny does not reach a
  person's pedals unless the element offers a tiny's cockpit; the engine says why.
- **Actions**: `Sit { id, seat }`, `Work { id, inputs }`, `Leave`. While a character works an
  element's controls, its `Intent` goes to the element (`control(inputs)` → commands the engine
  clamps), not to `Body::step`. Today's boat (`Pilot`, `Steer`) becomes the first element so worked.
- **Both ways**: an element tells who sits in it what befalls them (`Command::Jolt { seat,
  impulse }`); the character's module says what it does about it (holds on, is thrown out), within
  the engine's clamps.
- **In the graph**: `seated_in(character, element, seat)` and `works(character, element)`: held up
  by it, moving with it, ended when it is cut apart or the character no longer fits (L's change).
- **Laws**: whoever sits fits their seat; no one sits in what is being carried; a worked element
  is worked by one character at a time.

**Done when** a bench is sat on, a rowboat with two seats is rowed by working its oars (no `Pilot`
left), and a cart is pushed by its handle; a tiny is refused a person's seat and told why; a
character made larger stands up; all of it logged and replayed.

*Done 2026-12-03 (headless tests and a tour in the real renderer; not yet played by hand):*

- **`plateau:region@0.4.0`** (`sdk/wit/region.wit`): an element may export `affordances()` — seats
  (`name`, the top `at`, which way the one sitting `facing`, the heights it fits `shortest` to
  `tallest`, the `heaviest` it holds) and controls (`name`, worked from a `seat` or standing within
  `reach` of `at`, for heights `shortest` to `tallest`, at most 4 named `axes` and 8 `buttons`) —
  and `control(inputs, player)`, called each step a control is worked, returning commands. Two new
  commands, clamped: `propel(forward, turn)` (the element asks to be moved in its own frame:
  `MOST_PROPEL`, `MOST_TURN_RATE`) and `jolt(seat, impulse)` (told to whoever sits there,
  `MAX_IMPULSE`). Modules built for `0.3.0`, `0.2.0` and `0.1.0` keep loading (they offer
  nothing). Read and checked on load (`Affordances::check`: at most 8 seats and 8 controls, every
  number finite and in range, a control's seat one it offers); the SDK's `Seat::new`,
  `Control::from_seat`, `Control::standing`, `Inputs::axis`; `make/ELEMENT_GUIDE.md` tells Claude.
  An area may export them too; only an element's are used yet. A piece cut from an element offers
  nothing (half a bench is no bench).
- **Matching** (`live/seats.rs`): `Sit { id, seat }` takes a seat if it is offered (not carried),
  free, within about a body's height, and fits the character (its height, its weight at the
  element's scale; what floats must still float with them aboard); `Work { id, control, inputs, dt }`
  works a control if the character's height is within its range, from its seat (they must sit in
  it) or standing within its reach, and no one else works it; `Leave` gets up (beside the seat, the
  way it faces, if there is room, else on it) and lets go. Every refusal says why: "too small for
  Garden Bench's left end: it fits 1.00 m to 2.20 m, and you are 1.7 cm"; "you are too small to work
  Handcart's handle: it is for 1.20 m to 2.40 m". Logged and replayed (`Work` each step, as
  `Steer` was); a body follows its seat after every action and every frame (`World::follow_seat`).
- **What a worked element does**: `propel` moves the whole element through the one move (P),
  carrying whoever sits in it or works it: afloat as the water lets it (the paddle stroke of
  `step_floating_move`), on the ground slid over it as a shove is (`World::slide`, now shared with
  `Shove`). `jolt`: the sitter holds on if `|impulse| <= (1.2 + 5 × grip) × √height` (their
  character's grip or climb), else is thrown out with it — decided from the character's data, not
  by calling its module (the plan's "the character's module says what it does about it" became its
  declared grip; a character interface export can come with N).
- **The boat** (`elements/boat`): two seats on its thwarts (the rower amidships facing the stern, a
  passenger in the stern facing the bow), its oars worked from the rower's thwart (`row`, `steer`),
  swept and dipped as they are rowed; rowed hard while turning hard it jolts its passenger. `play`
  no longer pilots: `C` sits (in the nearest seat that takes the player, else on whatever is at
  knee height), W/S A/D work the seat's control, `C`/`Space` get up. `Pilot` and `Steer` stay as
  actions only so logs made before M replay. **The bench** (`elements/bench`): two seats, for 1 to
  2.2 m. **The handcart** (`elements/cart`): its handle worked standing (`push`, `turn`); `F` takes
  hold (stepping behind it), and the figure walks with it, both hands on the handle (`pose::Motion
  ::holding`); its rims are solid and its spokes turn.
- **In the graph**: `seated_in` and `works` (a player → the element, with `seat k` / `control k`),
  ended by `Leave`, by the element removed, cut apart or picked up (`unseat_from` in
  `remove_placed` and `take_held`), and by the character no longer fitting (`Become`'s refit: "stood
  up (too tall for Garden Bench's left end …)").
- **Laws**: `seats_hold` (kept by every world in `world_graph`: a seat sat in is offered, one sitter
  to a seat and a seat to a sitter, none in what is carried; a control worked is offered, one worker
  to an element, a seated control worked from its seat) and `seated_fits` (the sitter's body fits).
- `engine/tests/seats.rs`: a bench is sat on and a tiny is told why it cannot (and that one end is
  taken); the rowboat is rowed 1 m and more by its oars, the rower on the thwart wherever it goes,
  the passenger aboard, a person in the stern thrown out by a hard turn and a strong person not;
  the handcart pushed 0.8 m north by its handle with its pusher, a tiny refused the handle; a
  character made 2.3 m tall stands up from the bench, and a bench picked up leaves no one in it; a
  session of sitting, rowing and pushing replays bit for bit. `plateau-play --seats-tour FOLDER`
  photographs sitting on the bench, rowing, and pushing the cart.
- Not done: an area's own seats (the garden's great bench is sat on by its knee-height surface, as
  before); a jolt for an element's sitter who is not the actor is decided as a person's if they have
  no character; doors as affordances (the hobbit door still opens by `interact`); keys on controls
  (`owned_by` or O's declared kinds).

### N. Physics from parts (two weeks)

No rule is written about cars or boats. An element is made of parts the engine knows, each pushing
only in the medium it is in; what it can and cannot do follows.

- **Fixed laws, kept by the engine**: no force but gravity, contact, buoyancy, and what parts make;
  each part works only in its medium; solids block; limits follow from a part's size, the
  element's mass and what it touches.
- **Media**: air everywhere, water (today's), and volumes that are not solid (cloud, mist) as
  materials with a density and a drag; every material gains a grip.
- **Parts** (declared as data, `parts()`): wheel (radius, driven, steered, braked: pushes only where
  it touches solid ground, as far as grip allows), hull (what it displaces floats it: today's
  buoyancy), paddle and propeller (push only in water), wing and rotor (lift only moving through
  air), sail (wind), leg, jet; a motor's power fed to the parts it drives. The element's
  `control()` (M) sets the inputs; the engine works out what the parts do.
- **A body for each such element**: a rigid body stepped at a fixed rate, deterministically, within
  a budget per frame as settling is (`SETTLE_BUDGET`), meeting the terrain and every element as
  falls do.
- **The rule book sets strengths, not laws**: gravity, wind, grip; "no flying here".
- **Laws**: nothing moves itself without a part working in its medium; nothing enters a solid; a
  vehicle's session replays bit for bit.

**Done when** a car (four wheels, a motor) drives on the lawn, cannot climb a wall, cannot fly, and
sinks or floats as its body would; a boat rows but cannot drive; a plane (wings, a propeller) flies
through a cloud and not through rock; an amphibious car made of wheels, a hull and a propeller does
both with no rule written for it; every run replays bit for bit.

*Done 2026-12-03 (headless tests; not yet played by hand). Two implementations were made and
joined into this one (the judgements at the end of this list).*

- **`plateau:region@0.5.0`** (`sdk/wit/region.wit`): an element may export `parts()`, at most 32,
  each a `part-kind` (wheel, hull, paddle, propeller, wing, rotor, sail, leg, jet, motor) with where
  it is, its axis, its size, what it weighs, a motor's power and the parts it drives, how far it
  steers and whether it brakes; its `control` works them with `drive(part, throttle, steer,
  brake)`, clamped, kept until asked again. Checked on load (`Parts::check`: only a motor has power,
  and drives only what can be driven). A new material, `cloud`, not solid. Modules of `0.4.0` and
  before keep loading (made of no parts). A second vapor, `mist` (thinner than cloud). The SDK's `Part::wheel`, `hull`, `paddle`, `propeller`,
  `wing`, `rotor`, `sail`, `leg`, `jet`, `motor` and `drive`; `make/ELEMENT_GUIDE.md` tells Claude.
- **A body for each such element** (`live::vehicles`, its arithmetic in `vehicle`): stepped by
  `Action::Drive { ticks }` (asked by `World::tick` for the ticks its clock ran, logged; two steps a
  tick, 120 Hz), within `DRIVE_BUDGET` points an action (the rest owed to the next), asleep once
  nothing of it moved a few millimetres in a third of a second with nothing asked of its parts.
  Placed or set down, it settles at once (`SETTLE_TICKS`). Its mass and centre come from its meshes
  (each material's density; faces taken as their normals face, as the SDK's cuboids wind two of
  theirs inward) and its parts. It meets the terrain and every element through `solid_distances`
  (distances divided by how fast they grow, as an area's are allowed to be short: on raw ones, a car
  floated 10 cm over the lawn), its wheels and legs by contacts of their own (in water, the bed
  found straight below: water answers only how far its surface is). A step that would leave a point
  deeper in a solid than 1.2 % of its size, and deeper than it was, is not taken and what drove it in
  is taken away; a step is cut shorter where a point would cross more than its room. Its footing is
  `Footing::Body`: support and falling, and the buoyancy of before, leave it to its own physics.
  What rides it goes with it at the end of each drive (the one move's `carry_along`).
- **Media**: air, water (the areas' and the world's), cloud (`Material::Cloud`: 1.3 kg/m³, eight
  times air's drag) and mist (1.25 kg/m³, three times), each answered at the part's own point; every material gained a `grip` and a
  `drag`. Bodies, moves, falls, contacts, meshing, tools and reach take cloud and mist as not solid
  (`Material::is_solid`). A shell of planks displaces where its surface is (its floor floats low,
  its sides above), a solid where it is.
- **What each part does** (`vehicle`): a wheel is a spring under its hub with a friction circle (its
  ground's grip × the rule book's), driven by its power over its speed, braked (or braking when
  driven against the way it goes), rolling a little against itself, held against sliding sideways
  and down a slope only as far as it bears the body's weight; a leg holds as it walks. A hull is
  3 × 2 × 3 cells displacing water, slowed across far more than along. A paddle is pushed by a
  hand's power (strong slowly, then as fast as it goes) no harder than its medium holds a blade:
  in air, next to nothing. A propeller or rotor pushes `∛(2ρAP²)` standing and `P/v` moving (a small
  water propeller barely pushes in air); a jet only where it breathes; a wing lifts as a thin wing to
  a stall at about 15° (a lift of 1.4), then as a flat plate, with its drag and its flap; a sail is
  pushed by the wind on its normal. A motor's power is shared among the parts it drives that are
  asked to work; a part no motor drives is worked by whoever works the element (2 W a kg of them,
  times their strength). With no one working it, nothing is driven and what brakes is braked.
- **The rule book sets strengths, not laws** (`rules::Strengths`, saved as `strengths …` for the
  world and `strengths <gx> <gz> …` for a tile of its own, `strengths_at`): gravity, the wind, grip
  and lift. "No flying here" is `lift 0`: a wing lifts nothing, whatever it is on. A body with a
  sail where the wind blows never sleeps.
- **Saved moving**: a body awake when saved is saved with its velocity and spin (`body <id> vel …
  spin …`), and goes on as it went when opened; one at rest is not recorded.
- **Elements**: the car (four wheels, an 18 kW motor of 260 kg driving the rear two, front steering,
  a brake button: it sinks; given a light motor by its first param, it floats low and its wheels
  cannot move it on the water), the amphibian (the same with a closed hull and a propeller that turns
  as it steers), the sailboat (a hull, a sail trimmed by its sheet, and a rudder that is a fin: a wing
  in the water; no motor), the ultralight (two wings with ailerons, a tailplane, a fin, a propeller, three wheels, a
  30 kW motor; its stick has a third axis, pitch), the low cloud (a landform of cloud), and the
  rowboat made again of a hull and its oars' blades (its `propel` gone). A shove gives a body of
  parts its push as velocity.
- **Laws**: `moved_by_parts` (each drive, a body gains no more energy than its parts and its medium
  gave it, but for its contacts' springs) and `bodies_clear` (kept by every world, `world_graph`).
- **Play**: the clock drives; letting go of the keys works a control once more with nothing held
  (the motor stops); the arrow keys are a third axis (the plane's pitch), Shift the first button (a
  car's brake); the status line shows how fast one goes.
- `engine/tests/vehicles.rs`: the car drives more than 8 m on the lawn and past 4 m/s, stops at the
  east wall without climbing it (never 12 cm off the ground), turns left when steered left, and does
  not creep parked; it sinks to the pond's bed where the amphibious car floats, and both come to rest
  and sleep; the amphibious car drives across the lawn, floats across the pond on its propeller and
  climbs out the far side; the rowboat rows more than a metre on the pond and nowhere on the lawn;
  the plane takes off, flies into the cloud and through it, and a pillar of stone stops it; with no
  lift it only rolls; brakes slow the car, and a light car floats but its wheels cannot move it on
  the water; a sailboat lies still in calm air and its sail carries it in a tile's wind (saved and
  read back); a body saved moving goes on as it went, bit for bit; malformed parts are refused; a
  session replays bit for bit. Every step keeps `moved_by_parts` and `moves_keep_clear`. Phase M's
  rowing tests drive the clock as the window does.
- **Joined from two implementations** (2026-12-03). The other (`engine/src/parts.rs`, `StepBodies`)
  moved its bodies through the one move's sweep, with fallbacks (stepped up, turned only, slid only),
  and held them up by cancelling the force into the ground. Kept from it: `mist`, bodies saved moving,
  strengths per tile, the sailboat and the wind keeping it awake, a car light enough to float, a
  brake button, and its scenes as tests. Not kept, as rules written about kinds of things rather
  than following from parts: a propeller declaring the medium it works in (here its push follows from
  the medium's density); wheels that stop working past a fixed slope (here grip and the contact
  decide, and a wall stops what its body meets); "no flying" switching propellers and jets off once
  airborne (here it is a strength: lift); upright-holding torques, and a special case for anything with
  wings. Nor its mass at the middle of its bounds (a plane sat on its tail), its body stepped twice a
  frame while it was driven (by `Work` and by the clock), its steps counted from the frame's length
  rather than the world's clock, or a hull as a volume without a shape (it could not right itself
  without a torque written for it). Its interface took a record for each kind of part; this one
  keeps one record read as its kind says, written through the SDK's builders (`Part::wheel(…)`),
  which give an author the same typed shape.
- Not done at first (all finished 2026-12-04, below "N and O, finished"): legs, rotors and jets
  made no element; the handcart `propel`led; a carved (promoted) body of parts no longer moved; a
  body of parts met a player in its way and did not push them; who sat in it weighed at its middle,
  not their seat. Momentum saved and strengths per tile came with the joining, above.

### O. Relations players define (one week)

The graph's kinds (`graph::Kind`) are closed today, each answering fixed questions in code (does it
hold up, may it join these, does it go when its end moves, is it history). Players may add kinds of
their own, each declaring its answers; the engine handles every kind by those answers alone.

- **Two tiers**: engine kinds (`rests_on`, `derived_from`, `carved_into`, `uprooted`, …) are facts
  only the engine writes, so laws such as `rests_are_contacts` keep holding; declared kinds
  (namespaced, `module/name`) are declared by an element module or a world's rule book.
- **A declared kind is properties, not code**: endpoints (element, character, terrain); cardinality
  (one per from, one per to, many); holds up; moves with; on a cut (each piece keeps it, the piece
  with its anchor, or it ends); on removal or moving (ends, or stays as history); acyclic; a few
  bounded numbers or a short token of data.
- **Written through `apply`**: `Relate { kind, to, data }` and `Unrelate`, checked against the
  declaration and capped per element and per world, journaled into the action's `GraphDelta` (so
  logged, undone, replayed).
- **Read by elements**: an element's `tick` and `interact` are given its relations; the rule book
  may ask them as it asks `owned_by`.
- **Saved**: `relkind module/name …` once, then `rel module/name a b [data]`.
- **Laws**: every declared kind's properties hold (cardinality, acyclic, endpoints); no declared
  kind writes an engine kind.

**Done when** a rope tethers a raft (moves with) and ends when cut, a crank powers a lantern (kept
by the piece with its socket when cut), both declared by their modules; saves round-trip, logs
replay, and an engine kind declared by a module is refused.

*Done 2026-12-04 (headless tests; `3` to tie and `Shift+3` to untie in the window, not yet played
by hand).*

- **`plateau:region@0.6.0`** (`sdk/wit/region.wit`): an element may export `declares()`, at most 8
  `relation-kind`s, each a bare name (the engine names it `<module>/<name>`, after the module's
  file) and its properties: the sorts each end may be (bits: element, an area's object, a
  character, the terrain), a cardinality (many, one per from, one per to, one to one), holds up,
  moves with, acyclic, what a cut does (ends, each piece keeps it, the piece holding its anchor
  keeps it), whether it stays when an end is taken away or moved, and how many numbers it carries
  (at most 4). A new host import, `relations()`, answers the relations of declared kinds the
  element is an end of, as they are now (its kind, whether it is the `from`, the other end as a
  save names it, its numbers): asked in `tick`, `interact` or `control`, so their signatures stay
  as they were (*judgement*: the plan said tick and interact are given them; an import asked when
  wanted changes no export, and an element that asks nothing pays nothing). Modules of `0.5.0`
  and before keep loading (they declare nothing). The SDK's `RelationKind::new(…)` and its
  builders, `ends::…`, `relations()`, `Relation::is`; `make/ELEMENT_GUIDE.md` tells Claude.
- **Two tiers** (`graph::Kind::Declared(KindName)`, `graph::Declaration`): the engine's kinds stay
  closed and only the engine writes them; declared kinds are `module/name` (an inline name, so a
  `Kind` stays a plain value), declared by a module when it is loaded (`CompiledElement::kinds`)
  and into the world's graph when it is spawned, or by the rule book (`world/name`,
  `World::declare_world_kind`). A name whose bare part is an engine kind's, or one naming another
  module's, is refused; a kind declared again otherwise (a module changed) refuses the module; at
  most 64 kinds a world.
- **Written through `apply`**: `Action::Relate { kind, from, to, values, from_at, to_at }` and
  `Action::Unrelate { kind, from, to }` (*judgement*: `from` is named, not the actor's target, so
  a log line says all a change needs; the window resolves aiming), checked against the
  declaration (`Graph::check`: ends, numbers, anchors only on an element's end) and its laws
  (`Graph::admits`: cardinality, acyclic), each end there (an element placed and not carried, an
  area's object), the rule book (who may cut or carry an element may tie it), and the caps (16
  declared relations an end, 4 096 a world); journaled into the action's `GraphDelta`, so
  reported, undone and redone (`WorldAction::Related`), logged and replayed.
- **The engine handles every kind by its properties alone**: support asks `Graph::holds_up` (what
  a declared kind holds up is held up, and is asked again when it begins or ends, or its `to`
  moves); the one move's `riders_of` asks `Graph::moves_with` (a loose or floating element tied so
  goes with what it is tied to, swept in its turn; tied, not resting, it no longer rests on what
  it left, and floats where it is brought); a cut (`objects::cut`, and a part come away in
  `falls`) carries each declared relation of the original to its pieces as `on_cut` says, the
  anchor's piece found by the pieces' clips in the original's frame
  (`carry_declared_through_cut`); a removal ends it or keeps it as history (`Graph::leaving`; ids
  kept as history are given to nothing new); being carried and set down, or falling, ends it or
  not (`on_move`, in `unrelate_moved`).
- **Read by elements**: each live element is shown its relations again after the graph's declared
  relations change (`Graph::declared_revision`, not saved or compared) and when it is spawned.
  The rule book does not yet ask them (it may declare kinds, and asks `owned_by` as before).
- **Saved**: `relkind <name> from <ends> to <ends> <cardinality> [holds_up] [moves_with]
  [acyclic] cut <how> remove <how> move <how> values <n>` once, before the relations; then `rel
  <name> <from> <to> [values …] [from_at x y z] [to_at x y z]`. Read back, each relation is
  checked against its kind (`Graph::from_save`).
- **Laws**: `declared_relations_hold` (every declared relation keeps its declaration, its
  cardinality and acyclicity, and the caps; no declared kind is an engine kind), in
  `world_graph`; `relations_are_whole` keeps an end gone as history where the kind says so.
- **Elements**: the rope (`rope/tether`: element to element or an area's object, one per rope,
  moves with, ends when cut, stays when carried; it floats), the hand crank (`crank/powers`:
  element to element, one crank to a thing powered, kept by the piece holding its socket; its
  handle turns while it powers anything); the post lantern burns brighter and steady while powered.
- **Play**: `3` takes one end of a tie (the element aimed at, where), `3` again ties it to the
  element aimed at, or the ground (`World::tie`: the first kind declared by the first's module,
  then the second's, then the rule book's, that may join them; anchored where each was aimed);
  `Shift+3` unties the first declared relation of what is aimed at.
- `engine/tests/relations.rs`: a rope floating in the garden's pond, tied to the rowboat, is towed
  as it is rowed (within a quarter of the boat's way) and stays afloat; cut through, the tether
  ends and the boat rows on without its pieces. A crank powers a post lantern (its light 160 only
  then; its handle turns); refused are a kind no one declared, an engine kind, an end the
  declaration does not allow, numbers it does not carry, and a second crank for the same lantern;
  the lantern sawn through, its foot (holding the socket) keeps the relation, then the crank sawn
  through, its foot; undone and redone; untied and undone; taken away, the relation goes. A rule
  book's acyclic kind of `each` refuses leading back, is kept by each piece of a cut with its
  numbers, and by the original as history. Saves round-trip (`relkind`, `rel` with anchors) and a
  session with tying, rowing, powering, cutting and undoing replays bit for bit. Modules declaring
  `rests_on`, `owned_by`, another's kind, or a kind with no ends are refused; a save's rule book
  declaring `rests_on` is refused.
- Not done at first (all finished 2026-12-04, below): the rule book asking declared relations in
  its rules; an element writing relations itself; a tie's length (a tether was rigid);
  `moves_with` toward a character; anchors in the falls' masked split (the first piece kept them).

### N and O, finished (2026-12-04)

*Done 2026-12-04 (headless tests; the sled, strider, quadcopter and jet kart not yet played by
hand).*

- **`plateau:region@0.7.0`**: a `relation-kind` gains `length` (its first number is how long the
  tie is; it fits the record's old padding, so the record stays 24 bytes), and two commands,
  `relate(tie)` and `unrelate(tie)` (`tie`: a kind, whether the element is its `from`, the other end
  as a save names it or `@` for whoever asked, numbers). Modules of `0.6.0` and `0.5.0` load as
  they did (no lengths, no ties written). The SDK's `RelationKind::length()`, `relate(…)`,
  `unrelate(…)`.
- **An element writes relations itself** (`DeclaredState::ask_ties`): only of its own module's
  kinds (a bare name is its own; another module's is refused), asked in `tick` or `interact`
  (*judgement*: not in `control`, whose commands steer a body; a seat's control that ties would
  come with a reason to), each made an `Action::Relate`/`Unrelate` of the player who asked (`@`
  is them; in `tick`, the player whose step it is), so the rule book and the caps check it as theirs and it
  is logged, undone and replayed with the rest. A refusal is said once.
- **The rule book asks declared relations** (`rules::Given`, `RuleBook::grants`): `grant <kind>`
  in a save's rule book lets whoever an element is tied to by that kind (element to character,
  either way) remove, cut, carry, sculpt or tie it as its owner may (`world/lent_to`: a thing
  lent).
  The kind must be declared and join an element and a character, else the save is refused.
  *Judgement*: a grant names a kind rather than a rule written about relations; the rule book
  stays a list of who may do what, and what a relation means is still its properties.
- **A tie's length** (`Declaration::length`; only with `moves_with`, at least one number; saved as
  `length`; a negative length refused): slack, the `from` stays where it is; taut, it is drawn
  after its `to` by as much as the tie is too long, over the ground (or along the water), through
  the one move's slide and its laws. Of two ties to the same thing, a rigid one wins, then the
  shortest.
- **`moves_with` toward a character**: allowed for a lengthed kind only (a rigid tie to a
  character would be carrying, which is the hand's). When a player moves (`tick` with them in
  it), each tie to them that is taut becomes `Action::Draw` (*judgement*: an action rather than a
  rider of the player's move, so the draw is checked, swept and logged as a move of the element
  is, and a log line says it; logged only when it moved something).
- **Anchors in a masked split** (`falls`, `Parting::Mask`): each piece's anchors are found by the
  piece's label of the nearest solid cell (`support::Grid::part_at`), as a plane split finds them
  by clips (`carry_declared_through_cut` takes a `holder`).
- **Legs, rotors and jets made into elements**: the strider (four legs, a motor, saddle and reins),
  the quadcopter (four rotors and a stick; *judgement*: its levelling is in its control, from the
  rider's eye over their feet, as a pilot's hand is, not a torque the engine writes for anything
  with rotors), the jet kart (a jet pushing three free, braked wheels; the front one steers).
- **The handcart of parts**: two wheels worked by hand (`by_hand`, braked when parked, so it does
  not roll away while settling) and a caster wheel that steers (*judgement*: a caster for its leg,
  so it rolls on its three wheels rather than dragging). Whoever works it standing walks with it:
  it is driven no faster than their walking pace (`Ctx::pace`: a part worked by hand pushes less as
  the cart nears it), and they are carried along with it.
- **A carved body of parts moves** (`step_vehicle` on a promoted element): its carving is taken
  along (`falls::take_carves`), its touching points only where it is still solid
  (`falls::carved_keeps`). Its mass is still its parts' (the volume carved away is not taken from
  it).
- **It pushes a player in its way** (`push_body_aside`): a player its sweep meets is pushed aside
  horizontally by as far as it went and how deep it met them, while they fit there and are clear;
  where they cannot go, it stops and stays as it was (`moves_keep_clear` and `body_clear` hold).
- **Who sits weighs at their seat** (`vehicle::Build::loaded`): each rider's and a standing
  worker's mass is added where they are, moving the centre of mass and the inertia (parallel
  axes), so a boat sat in at its stern sits lower there.
- `engine/tests/relations.rs`: a sled's lead taken by `F` (the sled's own `relate`), slack it
  stays, taut it is drawn after its holder (never much farther than its lead) resting on the lawn,
  let go it stays; undone, held again; logged and replayed bit for bit. A visitor may not take the
  lead of a sled that is not theirs; `grant world/lent_to` and the sled lent to them, they may (a
  third player still may not); the grant round-trips in the save; grants of a kind no one declared,
  or one joining no character, refused. A 3 m lead to a boat draws only once taut, a -1 length
  refused. `engine/tests/seats.rs`: the handcart rolls its wheels about as far as it goes, no faster
  than its pusher walks, and pulls back; it pushes a player in its way, never into anything, and
  stops at them once a pillar leaves them no room. `engine/tests/vehicles.rs`: weight at the stern lowers the stern; a carved car
  drives on with its carving; the strider walks and turns; the quadcopter rises on its rotors and
  not where lift is nought; the jet kart is pushed by its jet and its wheels only roll.
- Not done: a carved body's mass less what was carved; ties asked in `control`; a thin part's few
  touching points can let it sink into the ground on a hard landing (the quadcopter's skids are
  broad for that); the four new elements played by hand; no test of its own for anchors in a
  masked split or for an element asking another module's kind (both refused or kept by code read,
  not by a scene).

### Played: the vehicles tour (2026-12-04)

`plateau-play --vehicles-tour <folder> --behind` (`play/src/drive_tour.rs`) puts each new thing on
the garden's lawn and works it in the window's own frames and clock, as the keys would (the axes W/S,
A/D and the arrows give; worked while held and once more as let go, as the window does), a screenshot
and a line of `tour.txt` a leg: how far it went, how high, how far it leans and turned, the frame
rate. Not played by a hand on the keys: driven as one would, and looked at.

- **Found and mended**:
  - *A control ran only when a key changed.* The window works a control while a key is held and
    once as it is let go; between, a body of parts kept what its parts were last asked. A
    controller in an element (the quadcopter's levelling) did not run between presses, and nothing
    could hold a hover or stop a turn. Now, while someone works a body of parts, the world works its
    control again with what they last held each time its clock steps it (`World::poll_controls`, in
    `Action::Drive`; the inputs are `Work`'s, kept in `held_inputs`, so a log replays it). Bodies of
    parts only (the rowboat, its oars paddles, is one); what only `propel`s is worked as before.
  - *The quadcopter's stick*: `lift` was the throttle itself, so W climbed flat out (63 m in seven
    seconds) and letting go dropped it; now W and S move a lever that stays where it is left. `turn`
    worked its left and right rotors unevenly, which only rolls it, and its levelling took that back:
    it did not turn at all; now each diagonal pair of rotors leans a little round its middle the
    other way, and a turn works one pair harder. The up arrow pitched its nose up (the plane's
    pushes it down); now as the plane. It levels on what it last saw when worked twice in a tick (the
    second call has no time to tell a rate by). Its motor 90 kW (60 could not lift it with room left
    to steer: `HEADROOM`).
  - *The strider* barely turned with W and A held (its right legs were already flat out): now its
    walk gives way to the turn (0.30 rad in 3 s at a walk, from 0.17).
  - *The tour itself* set walking before the window's input did, which cleared it: the sled was never
    led on the first run. Ordered after `look_and_ask`.
  - *A rider shook in their seat* (seen by hand afterwards): the window showed a layer's moves
    (`show_world_changes`) before the clock ran (`step`), so on every frame a tick ran, a body of
    parts was drawn a tick behind its own blades and its rider, and with them the frame after; the
    clock ticks 60 times a second and frames come at 140, so it went a tick, none, a tick, none,
    none; and the eye, eased up as for a step, fell behind a climbing quadcopter and caught up by
    jumps. Now the changes are shown after the clock ran; what the clock moved
    (`LayerChange::Moved`'s `ticked`) is drawn between its last two ticks
    (`World::tick_fraction`, `scene::Motion`), its parts, lights and rider with it, the rider's eye
    not eased; a figure sat in something leans and turns with its seat (drawn upright, its legs
    went through the quadcopter's floor as it pitched). Measured in the tour's frames: the rider 0.0
    mm from its seat frame to frame in every seat, from tens of millimetres back and forth. The
    quadcopter's pod ends short of the sitter's knees (its weight kept in the motor, balanced as
    before). Only drawn: the world, its log and its replay are as they were.
  - *A hard landing sinks in*: the quadcopter, let fall from 180 m, lands at 55 m/s and is 5.5 cm
    into the lawn for a while before it rises out and stands (the law holds once it has). Not
    mended; a contact that gives under a hard landing.
- **Seen working**: the handcart pushed 3.4 m in 3 s at walking pace, turned left 1.3 rad, pulled
  back; the sled's lead taken by `F`, led 5.2 m with its lead's length (1.6 m) between them, let go
  and left; the strider walked 7.3 m in 4 s on its legs; the quadcopter lifted, climbed with its lever
  left halfway, turned left 1.25 rad and, let go, coasted 0.84 rad more and stopped, flew forward on
  the up arrow, and with its lever down fell from 55 m and stood on its skids; the jet kart pushed 4.6 m in 3 s by its jet,
  steered left 1.4 rad, braked.
- Not done: a body is told which way is up, not how fast it turns, so the quadcopter stops a turn by
  turning back for a share of as long as it turned (`COUNTER`, a pilot's rule of thumb, 96 % of the
  turn taken away; a gust's turn is not) — a body's own turning told to its control is for
  `0.8.0`; with the lever left anywhere the quadcopter climbs or sinks, so a hover is found by
  tapping W and S; nothing breaks or hurts on landing (the quadcopter fell 55 m onto the lawn at
  some 30 m/s and stood on its skids, its rider in the seat); the strider stands leaning 0.2 rad with its rider in the saddle. (One run fell to 60 frames a
  second for its second half; the last held 136–286 throughout.)

### Cleanup before R: one contract, one save format (2026-12-06)

Decided 2026-12-06: there are no players yet, so nothing made needs to keep loading as it was
built. Eleven versions of `plateau:region` were linked side by side (`HOST_0_1` to `HOST_0_10` and
`HOST`), the laws judged a tile by the version it was built for, saves of version 1 were still
read, and places and caps meant for the giant were skipped or mapped. R puts the same log on many
machines; every old path would have been one more to keep bit for bit. Now (`AGENTS.md`, "One
contract"):

- **One interface**: the engine gives `plateau:region@0.11.0` alone (`check::HOST`, one list of
  imports). A module built for another is refused, saying which version it was built for and to
  build it again from its source. Gone: the per-version linking in `wasm.rs`, what each gave of
  the landscape (`Given`), relation kinds without `length` (`before_0_7`), `check::reads_ways`
  and the `ways` flag of `laws::meets_the_landscape` / `joins_broken` (every tile is judged with
  the paths, roads and bridges; the garden too, which is posted, never refused).
- **One save format**: `plateau-world 2` alone; any other version is refused with what is read.
  `WorldSave::version` is gone. The oak door's site world, the last save of version 1, rewritten
  (its garden named relative to the root, not by an absolute path) and sealed with its modules'
  hashes.
- **Rebuilt from source**: every module in `made/` that was built for an older interface (the oak
  door on `0.1.0`; the badger, `pond-sketched` and `forest-beside-pond` on `0.3.0`; the three brook
  tiles on `0.10.0`) compiled against today's SDK unchanged, and keeps every law under
  `plateau check` / `check-element` / `check-character`; the brook tiles are now held to the
  paths and roads too, and meet them (none crosses them). Every picture made again, and the
  badger's sheet, came out the same to the byte. The carried elements and characters were built
  again too (they were a step behind the SDK since the bridges).
- **The giant's last traces**: a module's place for a giant is refused (the interface has no such
  size), a rule book's `giant` cap is refused, and the giant's pictures left in `made/` deleted.
- **Tests**: those that asked that old modules and saves still load are replaced by ones that ask
  that they are refused (`params.rs`, `phase_d.rs`); the 0.9.0 and 0.10.0 ground modules deleted;
  "a tile built for 0.10 is judged without its ways" replaced by a tile told of no ways being
  refused for the road it does not carry. `ground-before-bridges.wasm` (was
  `ground-0.11.0-fords.wasm`) is kept: it is refused at the next interface change, and its part
  of the bridges test is then to be made another way.
- **Notes stripped**: the "Since 0.x.0" notes in `region.wit` and the version tags in the SDK's
  and engine's comments (the bindings made again from the WIT).

Not changed: the paper (`docs/paper/`), a record of the contract as it was (`0.7.0`); a sketch's
retired purple pen is still ignored (`pond-sketched`'s sketch has it); a save without a graph
still has one derived on opening (tests and hand-made saves write none).

### R. Shared worlds: many players building side by side (planned 2026-12-04; about five to seven weeks)

The goal: several players share one world and build, carve, carry and drive next to each other,
each change seen by all. The PoC's core choices are what a shared world needs; what is missing is
that the engine still assumes one player. So: first many players in one process, no network; then
a server in front of the same `World::apply` that only puts actions in order; then the ordered log
over a network.

**What already fits**

- **One door**: every change is `World::apply(Actor { id, body }, Action)`, checked by the rule
  book, logged (`Logged`: seq, player, action, outcome, revisions), and a log replays bit for bit.
  The same actions in the same order give the same world on every machine: a replicated state
  machine.
- **Only small things travel**: modules are deterministic WASM, named by hash; a world is a seed,
  edits and placed elements (`WorldSave`). No meshes or terrain need to be sent.
- **The rule book was made for several players**: owners, builders and visitors, plots, scale caps,
  `CutCarryPolicy`, `owned_by` in the graph (`engine/src/rules.rs`: "enforced by the engine /
  authoritative server"); edits record their tool so a server can check them.
- **Conflicts already refused**: a seat taken, a control someone else works (`Denied`); the graph
  has a node per player (`Node::Player`); inventories are per player.
- **Headless**: `plateau-engine` does not depend on Bevy, so it can run as a server.
- **Drawing between ticks** (the vehicles tour's rider fix, `scene::Motion`) is the interpolation
  a network client needs.

**Where it still assumes one player**

| # | What | Where |
|---|---|---|
| 1 | One carried element for the whole world | `World::held: Option<Held>` (`engine/src/live/mod.rs`) |
| 2 | Undo takes back the last change, whoever made it: one player's `Z` undoes another's bridge | `World::undo` (`engine/src/live/action.rs`), `History` |
| 3 | Scripts see one player: every area and element is ticked with the one `PlayerState`; the contract's `tick` and `interact` take one `player-state` | `World::tick` (`live/moves.rs`), `sdk/wit/region.wit` |
| 4 | A script's own state (a lantern swinging) is not logged, only the moves it asks for | `runtime.tick_all`, `ask_moves` |
| 5 | Player bodies live in the window, not the world: others are not solid to vehicles, doors or seats | `Body::step` in `play/src/main.rs` (`step`) |
| 6 | The clock runs on the local frame's time; the log keeps only `Drive { ticks }` | `World::tick(dt, …)` |
| 7 | `LOCAL_PLAYER` (`"local"`) is assumed in places | `engine/src/rules.rs` and callers |

**The shape: one server orders, every client replays**

- **Server**: the engine, headless. It takes actions from clients, checks them with the rule book,
  numbers them, applies them, and sends each `Logged` line to everyone. It owns the clock: it
  issues `Drive { ticks }` and runs the scripts.
- **Clients**: apply the same lines in the same order and so hold the same world; every so many
  lines they compare a world hash with the server's, so a divergence shows at once. Joining is a
  save and the log since it. Modules are fetched by hash, checked, and run in each client's own
  sandbox.
- **One's own actions at once**: a client applies its own sculpt or place before the server
  answers; if the server put something before it, the client goes back to the last line it had
  confirmed and replays (cheap: actions are small, and each costs only what it touches).
- **Motion**: vehicles replicate from their logged inputs (`Work`; the control polled from
  `held_inputs` each tick, phase N's leftovers); one's own walking is the client's, as in most
  games, the server checking it could be (speed, solids) with the same `Body::step`; others are
  drawn between their last two states, as bodies of parts are.
- **Conflicts**: the server's order decides. The second grab of one log is refused; a carve and an
  add at one spot happen in its order; plots keep builds apart; undo takes back only one's own
  changes, and is refused when someone built on them (the support and relation graph tells).
- *Not chosen*: pure lockstep (only inputs travel, every client simulates everything at the same
  tick) stalls on the slowest player and makes each simulate the whole world; the server streaming
  state throws away that only actions travel.

**Steps** (each tested without a network first)

- **R1. Many hands, one process** (one and a half weeks): a carried element per player
  (`held: BTreeMap<player, Held>`); undo and redo per player (a change undone only by its author,
  refused when another's change rests on it or relates to it); player bodies in the world
  (`World::players`), solid to what moves and to each other; `World::tick` with every player.
  **The wilderness tier** (decided 2026-12-06; the rest of who may do what is V's): a tile no one
  owns gives every player A (walk, fly, swim, drive and ride; work doors, seats and controls;
  pick up and put down one's own things) and placing, within a quota; no sculpting, no water
  changed, no cutting or removing what is not one's own; no longer `AreaPolicy::open`'s full
  rights. Places keep routes passable (V, "The wilderness"). A world played alone is its
  player's: they own every tile no one claimed, so playing alone loses nothing. `LOCAL_PLAYER`
  (`"local"`) stops being assumed (table above, row 7).
  **A player who leaves** (decided 2026-12-06): what they carry is put down where they are and
  falls as anything falls (G); nothing is sent anywhere. A vehicle they drive stops where it is.
  What is left stays its owner's, locked or not as it was (V, "Locks").
  **No pushing** (decided 2026-12-06): a player is pushed by nothing, not by another player,
  nor by what anyone drives or moves; a mover that meets a player stops at them (N's
  `push_body_aside` goes, for the push by leave V names later). A world played alone too.
  *Done when* two scripted players build side by side (one carves a cave while the other places a
  bridge beside it; one carries a log while the other flies the quadcopter over it), each undoes
  only their own, their joint log replays bit for bit, and the laws hold throughout; and in the
  wilderness both walk, fly and drive, each places a tree and picks their own up again, and a
  carve, a water change, a cut of a wild tree or of the other's tree, and a tree placed in a
  river's boat channel are refused.
- **R2. The contract, `0.12.0`** (half a week; `0.8.0` was taken by S's `opens`, `0.9.0` by T's
  `landscape`, `0.10.0` by its lakes and `0.11.0` by its paths and roads; with the angular velocity
  phase N left for it, and Y's two mends): `tick` and `interact` are given the players near (at
  most 8, nearest first), `interact` also who pressed. It replaces `0.11.0` (one contract, see
  "Cleanup before R"): every module is built again on it, none kept on the old. *Done when* a door
  opens for whichever of two players walks up, and every carried and made module is rebuilt on
  `0.12.0` and keeps its laws.
- **R3. A sequencer, in one process** (one week; done 2026-12-10, below): `Session::submit(player, action) -> seq`; two
  `World`s fed the same lines stay hash-equal (a world hash every N lines); joining from a save and
  a log's tail; a client's guessed action rolled back and replayed when the order differs. *Done
  when* three simulated clients with random delays and conflicting actions (two grabs of one log,
  carving where another builds) end hash-equal with the sequencer, and every refusal is the same
  on every replica.
- **R4. The engine's floats across machines** (half a week; before R5 is relied on; done
  2026-12-10, below): WASM is
  bit-exact by design, but the engine's own physics is native Rust on x86, ARM and in the browser.
  A CI job replays one recorded session on two architectures (and `-O`/`-O0`) and compares
  hashes. If it fails and cannot be fixed (fused multiply-add, libm, ordering), fall back to the
  server correcting clients with snapshots of what diverged.
- **R5. Over a network** (one and a half weeks; done 2026-12-11 but for the try on two machines,
  below): a `plateau-server` binary; a transport
  (WebSocket, later QUIC); modules fetched by hash; per player a limit on actions a second and on
  module fuel a tick, so one player cannot make the world slow for the rest. *Done when* two
  windows on two machines build in one world, drive past each other, and a third joins late and
  sees the same.
- **R6. Building side by side** (one week; done 2026-12-11, below): claims while building (a plot held for a while); others'
  tools, previews and carried things seen; `Say` heard by those near. *Done when* two players
  each building a hut a few metres apart cannot spoil each other's without leave, and see each
  other work.
- **Later, at scale**: servers by 64 m tiles, each player sent only what is near them, and things
  that cross tiles (a vehicle driven out) handed over.

**Decided early** (2026-12-06; each was the recommendation, agreed)

| Decision | Decided | Why |
|---|---|---|
| Who runs the scripts | Decided 2026-12-06: every client runs them (they are deterministic; R2 gives them every player); the server's hash catches divergence | Nothing per tick needs sending; a script's state stays local |
| Undo in a shared world | Decided 2026-12-06: only one's own changes, refused when another's rests on or relates to them | Undoing what another built upon is griefing |
| Who may load a new module into a shared world | Decided 2026-12-06: anyone, where they may place, if it is in the gallery: it entered after the checks (`plateau check` on the server) and the game admin's approval (X). A module not in the gallery only by a tile's owner, on their own tile | A module runs on every player's machine; most things players use should come from the gallery, and an owner still tries what they just made |
| Who walks a body | Decided 2026-12-06: the client, checked by the server | Walking must answer at once; checking is cheap |

### R1, done: many hands, one process (2026-12-06)

The engine no longer assumes one player (rows 1, 2, 5 and 7 of the table above; row 6 in part).
Tested by `engine/tests/shared.rs`.

- **Players in the world** (`live::shared`): a player is in the world from their first action
  (`Action::Join` does nothing else) until `Action::Depart`. Their body is kept in
  `World::players`. What the world does to a body between that player's actions (carried by what
  they stand on, moved with their seat) is marked and handed back with `World::take_moved`, which
  the window asks each frame. A world is *played alone* while at most one player is in it.
- **Solid to each other, pushed by nothing**: a player walks in `World::walking`, which reads
  every other body as solid. Every mover (`move_solid`, `step_vehicle`) is stopped by every body
  except those it carries, so the handcart now stops at whoever stands in its way
  (`seats.rs`, rewritten). N's `push_body_aside` and the push branch of `move_solid` are gone.
  Players standing on a mover go with it, and a seated player follows their seat. A `Drive`
  works every player's control with what they hold at it and their own body.
  `World::tick` draws every player's taut ties.
- **One carried element each**: `World::held` and `World::piloting` are keyed by player
  (`held_by`, `is_held`, `held_ids`). A grab is refused while one is already carrying something,
  and refused for what someone else carries.
- **Undo and redo per player** (`live::history`, `World::undo` / `redo`):
  - Each `Done` keeps its `author`. Undo takes back the player's own last change (with what
    settled after it), wherever it falls among others' changes. Each player has their own redo
    stack.
  - A terrain stroke taken out of the middle of the edit log (`EditLog::remove`) shifts every
    later edit index down by one. Every place that names an edit index is renumbered:
    `after_edits`, `promoted`, kept actions, graph `Node::Edit`, `edit_authors`. Redone, the
    stroke goes to the end of the log.
  - An undo is refused while:
    - another player carries one of its elements;
    - a relation other than `owned_by` joins another player to one of them;
    - another player made a later change whose reach (`Reach`: its elements, its boxes) meets it.
  - A new change drops what it meets from the other players' redo stacks.
- **The wilderness tier**: land no one claimed is wilderness while two or more play. It uses
  `RolePolicy::wilderness()` (`RuleBook::check_in(.., shared)`, `World::in_wilderness`):
  - Allowed: going and working anywhere, placing elements up to person size within `WILD_QUOTA`
    (32 a player there), and cutting and carrying one's own.
  - Refused: sculpting, water changes, placing landforms, and cutting, carrying or removing what
    is not one's own (a wild element, no one's, included).
  - Places and put-downs keep routes passable (`World::blocks_route`). A solid of the element
    may not enter a river's channel (its water's width, from its bed to `ROWER_HEADROOM`, 1.2 m,
    over its water) or a path's or road's width up to `HEAD_HEIGHT` (2 m) over it.
  - The world's mode switches only when no wilderness is shared.
  - Played alone, every unclaimed tile is the player's, as before.
- **A player who departs** (`Action::Depart`):
  - What they carry is put down at their feet and falls.
  - They get up from their seat. A vehicle no one works is parked: a quadcopter's rotors stop and
    it comes down where it was left.
  - What they own stays theirs.
- **`LOCAL_PLAYER` gone** from the engine. `play` and `make` keep their own `"local"` as the
  default `--player`.
- **The clock is logged** (`plateau-log 2`): a quadcopter's controller is told the time by the
  world's clock, which only `World::tick` moved, so a flight did not replay. Each line now keeps
  `clock`, and `replay` sets it.
  - The kept logs (`engine/tests/corpus/`, `inspect/showcase/`) were rewritten with `"clock":0`,
    which is how they replayed before.
  - The fall suite's log hash was re-pinned after replaying its log (its save, SDF and chunk
    hashes are unchanged).
  - `replay` keeps a body per player.
- **Done when, as tested** (`shared.rs`):
  - In the garden (ann's, bea building), ann carves a cave in two strokes. Bea places a bridge
    beside it and carves a pit of her own.
  - Ann carries a log while bea flies the quadcopter up over her.
  - Ann's undo takes her second stroke out from among bea's changes, and her redo puts it last.
    Bea undoes her copter, her pit (now among ann's) and her bridge, and redoes the bridge.
  - Bea hangs a lantern in ann's cave, so ann's undo is refused until bea takes hers back.
  - Their joint log replays bit for bit, and the laws hold throughout.
  - On a landscape's ground beside a river, ann and bea walk, then each places a sapling and
    picks their own up again; bea flies and ann drives.
  - Refused there: bea grabbing, cutting or removing ann's sapling; ann cutting the wild tree;
    a carve; a water add; a tree in the river's channel.
  - Bea departs from the hovering copter, which comes down where she left it. Ann departs with
    her sapling in her arms, and it is put down where she stood.
  - A third test: a player walking into another stops at them, and the other is not moved.

Not done, and where it goes:

- Falls are not yet stopped by players' bodies (a log dropped onto someone passes through them).
  This needs the same bodies in `solid_distances` for falls; for V, with stepping on a tiny.
  **Done 2026-12-13** (below): what falls onto someone rests on them, whatever their size.
- Lakes and piers are not yet asked by `blocks_route`. That is V's.
- Scripts still see one `PlayerState` (row 3: done in R2, below), and a script's own state is
  still not logged (row 4).
- The reach of a change is conservative (boxes), so an undo near another's later change may be
  refused where nothing of theirs rests on it.

### R2, done: the contract, `0.12.0` (2026-12-06)

`plateau:region@0.12.0` replaces `0.11.0` (one contract): every carried module was built again on
it (`areas/build.sh`, `elements/build.sh`, `characters/build.sh`), every made one checked again
(the five areas keep every law, the new one too; `badger` and `oak-hollow-door` theirs, the door's
save resealed on the rebuilt garden and tree). Tested by `engine/tests/shared.rs` (the door) and
`engine/tests/far.rs` (the mends).

- **Scripts see every player near** (row 3): `tick(dt, time, players)` and `interact(time, who,
  players)`; `time` left `player-state` and is its own argument (`control(inputs, time, worker)`
  too). `players` are the players near, at most 8 (`MOST_NEAR`), nearest first (stable, by squared
  distance: from the element's middle for an element, from the tile's middle across the ground for
  a tile; `nearest`), each in the script's own frame (an element's: its metres, turned). In the
  SDK, `Now { time, players }` with `nearest()` and `within(at, reach)`; `Area::tick(dt, &Now)`,
  `Area::interact(&who, &Now)`, the same for elements. The hobbit door and the oak hollow's door
  will not shut on anyone standing in them ("Someone is standing in the doorway"), the forest's
  doors open for any tiny near. *Done when* held: `a_door_opens_for_whichever_of_two_players_walks_up`.
- **The angular velocity N left for it**: `player-state.spin`, how fast what a control works turns
  (radians a second about its own axes; nought on foot). The quadcopter stops a turn let go of by
  working against `spin.y` (`HOLD`), and levels itself by how fast the world's up leans in its
  frame (`up × spin`), not by guessing (its `yawed`/`COUNTER` and finite differences are gone);
  its tests hold as they were.
- **Y's mend: a far chunk asked as the viewer it is**: `chunk::level_size` is no longer held to
  `LARGEST`, but to `FARTHEST` (160 m, twenty of the coarsest ring's voxels of 8 m); an area or
  element is asked from 0.0085 to 160 m (`wasm.rs`). In the SDK, `View::voxel()` and
  `View::drawn_at_least(r)` (three quarters of a voxel, so a corner of every layer falls inside).
  The law **nothing floats far off** (`laws::nothing_floats_far`, in `plateau check`): at voxels of
  1 to 8 m over the whole tile, what is drawn (solid or water) is joined corner to corner as the mesh
  joins it, and every piece reaches the bottom or the tile's edge, unless it floats as a ring of
  25 cm sees it too (`stands_finer`: the pond's heron, on legs of the `Scene` layer). It found Y's
  trunk (and 18 more pieces) in the pond, a tree in the forest and the garden's tall bench; mended
  in the areas: the pond's trees and heron's nest thickened far off (their bounds grown as much),
  the forest's trunks, the bench a block in voxels of 2 m and more. The rings of 0.125 to 0.5 m are
  now asked as 2.5, 5 and 10 m see (were 2.5, 3.4, 3.4): `rings_agree` holds on every area as it is.
- **Y's mend: water told apart from the ground under it**: `answer` gained `water`, how far the
  water's own shape is (below its level, within its reach, on into the ground under it and a voxel
  or more into its banks; 10⁹, `DRY`, where none is). `distance` is what things meet, as before;
  the engine draws the nearer of the two (`Answer::drawn`: the mesher's corners, its coarse pass,
  materials, shading, skirts), so a brook's top is drawn at its level however coarse the voxels
  (it was up to a quarter of a metre low). In the SDK, `Answer::with_water(w)` adds water last, the
  solid cut out of it; `or`, `cut`, `within` carry `water` (what is cut out is open, not drawn
  full). `Land::lakes_at(p)` and a river's water (`Channel::nearest`) are their own shapes now,
  a river's reaching a metre into its banks and down into its bed as far as its sand. The engine
  carries it through edits (a carve opens it), its water bodies, elements (scaled; what one opens
  cut out of the water about it), baked bricks and the atlas's blend at a join (a dry tile counted
  as what it draws). Every area adds its water last.
- **Found, left**: an edit or element *added* in water is still the water's where the water's
  distance is the longer (a small stone placed in a brook reads as water inside); it was so before
  (the water's distance was then cut short by the bed), and is for the `Combined` rule of what is
  solid before what is not, with its laws.

### R3, done: a sequencer, in one process (2026-12-10)

`engine/src/session.rs`: a `Session` orders, every `Replica` applies the same lines. Tested by
`engine/tests/session.rs`. No network and no window yet: what goes between them (`Submission`,
`Line`, `Joining`) is data, for R5 to carry.

- **A line** is one action in its place: its number, who asked (and which of their submissions it
  answers), the action, what came of it. Refused actions are lines too, so every replica refuses
  them alike. The session settles what a change leaves falling at once, as lines of its own: no
  one's change comes between another's and its falls.
- **The clock is the session's** (table above, rows 4 and 6): `Action::Tick { ticks }` runs every
  script on every replica, told of every player as the world has them; what they ask (moves, ties,
  bodies of parts, what is drawn after a player) is done inside that one line, and is no one's to
  undo. In a world no one is in, time stands still. Two more actions carry what a window used to
  tell the scripts itself: `Walk` (where a player is, how fast, what they look at) and `Press`
  (`F`, the scripts' answer part of it). What a script does to a player (an impulse, words) is told
  to whoever pressed or stood nearest (`Changes::told`), for their own window to do. The window
  played alone still runs the clock by its frames (`World::tick`), and its logs read as before.
- **One's own changes at once**: `Replica::act` makes the change in the player's own copy and
  guesses the line. If the next line is that line, nothing is done again. If not, the world is put
  back (`World::restore`), the lines that came applied, and what is unanswered guessed again, once
  however many lines came. Other players' walking, the most frequent line, is applied under the
  guesses without undoing them. Not guessed: what runs a script (`Work`, `Press`), so driving and
  `F` answer after the round trip.
- **`World::state`, `restore`, `hash`** (`live::state`): everything a later action can depend on,
  saved or not (each player's undo, what is carried, bodies, vehicles and held controls, what
  scripts did to their layers, the clock). Strokes, water and history are shared, not copied. In
  a world of 400 things and 2,000 strokes: a state 0.1 ms, a stroke 0.9 ms, put back 0.3 ms, a hash
  2 ms; none of them grows with how much was ever done but the hash, every 64 lines.
- **An element just made** has no certain id until its line is back (another's may have taken the
  number): a submission that names one says whose submission made it, and the session puts its true
  id in. What one sets down and takes up again at once is one's own, whoever came first.
- **Where a walker is**: a client's word of where they stand is older than what the world has
  carried them since. Each line says how much of that carrying it counted (`Carried`), and the rest
  is added: one walks about on a cart another pushes, however late the lines.
- **Joining late**: a `Checkpoint` (a sealed save, what a save does not keep, the history, every
  script's memory: 85 KB of it for the garden, a lantern and a quadcopter) and the lines since. A
  module keeps nothing but its memory: one with more than the stack's global that can change is
  refused on load (`check`).
- **A connection that fails**: each joining has a number of its own (`Joining::epoch`), and what was
  sent before it is ignored. The session takes a player's submissions only in the order they were
  asked, each once: after a break, a client asks for the lines it missed (`Session::since`; a gap is
  told apart from a copy gone wrong, `Diverged::is_gap`), then sends again all that is unanswered
  (`Replica::unanswered`). Only if the lines are no longer kept does it join anew. What is malformed
  (a number that is none, a module outside the world's folder) is refused, and its line can still be
  read by everyone.
- **Done when, as tested**: three simulated clients with random delays grab one log in the same
  moment, carve where another builds, and undo what was built on since; every copy ends hash-equal
  with the session's world, every refusal is the same on each, and the session's log replays to the
  same world. The same holds for random sessions of three players doing whatever near each other,
  one more joining halfway from data alone (three in the suite; thirty longer ones with
  `cargo test --release --test session -- --ignored many`).

Found by it, and mended:

- **Bobbing was not only shown**: an action met a floating log where the window had it bobbing, so a
  world looked at came out otherwise than its replay. What bobs is laid at its rest before each
  action.
- **An `f64` in a log did not always read back to the same bits** (`serde_json` without
  `float_roundtrip`): a body's feet, now and then, off in the last place.
- **Settling could go on without end**: two pieces tipping each other over, a little further with
  every `Settle`; or one whose question alone costs more than the budget, asking it again each time.
  A window settled every frame for ever; a session would never have come to the next line. One
  element falls, or runs out of budget falling, at most 16 times by one change
  (`MOST_FALLS_OF_ONE`), then stays.
- A fall's end left an element's layer turned by its angle worked out again, not as its record has
  it, off in the last place: a world opened from its save was not quite the world played.
- A script that failed once (a trap, its fuel spent) was run again on whatever its memory then was;
  it is now run no more.

Left, and where it goes:

- **One whose connection is gone stays in the world**, with what they carry and where they sit, and
  the clock runs on for them: a session is not told. R5, with the transport: after a while, `Depart`
  asked for them (today only by joining as them first).
- **No window plays in a session yet**: R5, with the transport. It should take `Told`, walk its body
  with `Replica::take_moved`, and open every replica for the same viewer size (which promoted
  elements the very large still collide with, `World::sync_viewer_size`, is part of the world).
- **A topple is cut short by the next line**, as it always was by the next action: with a `Tick`
  several times a second it is hardly seen. A window must draw falls by itself. R5.
- **Where a client says it walked is believed** if it is a place at all: speed and solids are to be
  checked by the session ("Who walks a body", decided above). R5, with the limits on actions a second
  and fuel a tick.
- **A checkpoint stops the session** while it is made (0.2 s for 400 things: every script's memory
  is read): at most once every 256 lines, and only when someone joins. R5 may take it from a replica
  of its own.
- **One heavy change holds up everyone**: a log cut or carved in a pile of carved logs takes 0.4 to
  1 s (the cells and contacts of every piece, `SETTLE_BUDGET` counting each point alike though a
  carved piece's cost more). Alone it is a frame that hangs; in a session every player waits for it,
  and a replica that guessed it makes it again at each batch of lines until it is answered. To be
  made cheaper before strangers share a world (R5): first the cost itself, then lines that cannot
  meet a guess applied under it, as walking is.
- **Steering with a round trip's delay**: the script of one control could be copied and run ahead.
  After R5, if it is felt.

### R4, done: the engine's floats across machines (2026-12-10)

The engine comes to the same, to the bit, on x86 and on ARM, optimized and not. Replicas may be built
on; the fallback (the server correcting clients with snapshots) is not needed.

- **Recordings** (`engine/tests/machines.rs`, `tests/corpus/machines/`): three sessions kept as they
  were recorded on x86, optimized: a crowd of three cutting, carving, stacking and undoing (159
  falls); seven vehicles on grass, on water, in the air and in wind; a landscape with its river let
  into a trench, trees felled, characters, and the tools' rules. A machine plays them again: every
  line's outcome must be the one written down, and the world's hash every 16 lines, so the first
  action that differs is named. Besides, what no log holds: three landscapes made from their seeds,
  bodies of three sizes walking, the chunks drawn. After a change to the engine they are made again
  with `PLATEAU_KEEP=1`.
- **Checked here** on x86 optimized and not (`-O0`), and on ARM under `qemu-aarch64`, every engine
  test there too. **In CI**
  (`.github/workflows/machines.yml`): every engine test on x86 and ARM runners, the recordings
  without optimizing on both and on a Mac, and the lint below.
- **Found, and closed before it did harm**: Rust's `max` and `min` leave open which of `0.0` and
  `-0.0` they give, and machines differ: `0.0.max(-0.0)` is `-0.0` on x86 and `0.0` on ARM, and on x86 a constant nought
  comes out otherwise with and without optimizing. `signum`, `atan2` and a save's text make a
  difference of a sign's. The engine used them in 453 places; it now has its own, `least` and `most`
  (`math::Exact`), which say. `engine/clippy.toml` refuses Rust's in the engine. No recording
  came out otherwise for it: played on ARM with Rust's own, all were still the same. It is a
  difference no test would have promised to find, not one that was met.

Left:

- **Windows** is not in CI: the tests compare files by their text, and its paths and line ends are
  to be looked at first. Before R5 is played on it.
- **The browser**: wasmtime does not run there, so the engine does not yet either (`0.2.0`'s risk,
  above). Its floats would be WebAssembly's, exact by design.

### R5, done: over a network (2026-12-11)

`plateau-server` keeps a world, `plateau-play --connect host --player name` plays in it,
`plateau-bot` plays in it without a window (crate `net/`; `ARCHITECTURE.md`, "Over a network"; how to
do it at home: `README.md`). Everything runs at home; nothing is hosted elsewhere.

- **Tried**: over real connections, two who build and drive, a third who joins late, the server
  stopped and started (`net/tests/together.rs`, whose copies are held against the server's to the bit);
  two windows on one machine, driving, carrying, digging, changing size and character, the server lost
  and back (by hand, through the keyboard). **Not yet**: two windows on two machines, which is what R5
  is done when. That is the old PC and the laptop's to try.
- **No one slows the rest**: asks are queued for each player and served in turn (40 a second, 80 at
  once, 35% of the server's time); a player's scripts have 2,000,000 fuel a tick between them, those
  that do not get their turn waiting for the next tick (the owner's of an element, not who looks at it).
- **Walking is checked** (`pace`): how far in how long, and that nothing solid was passed through. Not
  seen: hanging in the air, or claiming a size there is no room for.
- **Settling made cheaper** (left by R3): the worst cut of a pile 2.1 s before, 0.5 s now; the crowd's
  recording 23 s before, 8 s now; every line and hash as it was.
- **In the window**: what lines move, twenty a second, is drawn evenly between them; falls are drawn by
  the window; the others are seen walking, sitting and as what they have become, their names over them
  and what they carry named.
- **Digging together needs an owner**: land no one claimed is wilderness while two play (decided
  2026-12-06), where no one digs. `--public <name>` makes the made areas that player's, and public (V's
  preset), until V lets a player claim one in the game.
- **CI**: the new crate's tests and lint run on x86 for every pull request. The Mac's recordings run weekly
  and when asked, no longer on each (its runners were waited for longest).

Left, and where it goes:

- **Windows** is untested, as before. **The browser** too.
- **Not encrypted**, and a password is no more than a word at the door: for a home network. Before
  strangers come: encryption, and the server's own look at what each sends in all.
- **`F` and driving answer after a round trip** (the home network's, and up to 50 ms until the next
  line): to be judged by hand first, as R3 left it.
- **A car wedged into a wall** costs its server 2 to 7 ms a line, of 50: bounded, and more on an old PC.
- **Three things stop the server for everyone while they are done**, as one thread does all that
  touches the world: the checkpoint for who comes late (0.2 s for 400 things and 2000 strokes, which
  R3 left too), the save every minute, and reading a file and its hash for who has it not (a
  landscape may be 128 MB). The files never change once the server runs, so a connection's own thread
  can give them, which is the first and easiest; the checkpoint and the save want a copy of the world
  to be made from. Before worlds grow large or many come and go.
- **New modules into a running world**: X. **What others aim and hold in hand**: R6.

### R6, done: building side by side (2026-12-11)

- **A plot while one builds** (`live::stakes`): `4` holds the ground about the player, 8.5 m wide for a
  person (again in it: larger, up to 17 m; a tiny's is a hundredth of that). No one else digs, places,
  fells, floods or takes away in it, the land's owner neither, though they may end it. `5` lets
  someone in. It lapses ten minutes after anyone who may last built there, so nothing has to be given
  back, and is lost when the server stops. It gives its holder no right the land does not. One each,
  none over another's plot or about another's things.
- **Seen at work** (`net::shows`, `play::beside`): the brush, what is about to be placed, what is
  carried and where it would go, each in its player's colour; over their head what they are at. It goes
  by the server beside the lines, the latest only, and is no part of the world.
- **Heard**: `Enter` types; it is heard within 30 m, over the head and in the corner. What a script
  says to one player those within 8 m hear too.
- **Tried**: the "done when" over real connections (`two_build_huts_side_by_side_and_see_each_other_work`),
  random plots among the random sessions, and a window beside two bots that hold a plot, build and
  carry (`plateau-play --connect … --tour <folder>`). **Not yet** by two people at two machines, as R5.

Left, and where it goes:

- **What falls into a plot** because what held it up elsewhere was taken away, or is pushed in by a
  vehicle, is not kept out (a tree felled towards it is). **A vehicle standing in a plot** may be driven
  off: locks are V's.
- **No one is told** they were let into a plot but by the line the window shows as they come near.
- **Land held for good**, and by more than one: V.
- The window's font has only plain letters: ä is shown as ae, and other scripts as `?`.

### Reviewed 2026-12-04: what a world is made of, how it looks, and the two sizes together

Seven questions, answered against the code as it is; each answer is a phase below (S to W). Where
it says *today*, that is what the code does now.

| Question | Today | Phase |
|---|---|---|
| What is a new 64 m area at first; are lakes and rivers in it or added later? | An area is code an agent writes (`area.rs`, `sample`): terrain, lake and walls in one module; no blank start | S |
| Seeing far (played 2026-12-05) | Ground drawn only within about 48 m (the coarsest ring, half-metre voxels, a 96 m block); leaves, blades and flags drawn at any distance, so far tiles show crowns floating in the sky | Y |
| Bigger, more detailed terrain than a tile; mountains, relief | Tiles on a grid, blended a few metres at their edges (`atlas.rs`), borders matched by asking the agent; the coarsest level half a metre, about 40 m of height | T |
| The world's edge | Past the last tile the nearest tile is asked, and answers whatever its code gives outside 0 to 64 (the garden hides it behind walls) | T |
| More real pictures; a hand that grabs | Surface nets coloured per vertex, procedural patterns (`surface.wesl`), FXAA, no textures; a figure of jointed primitives; `G` takes a whole element at a distance | U |
| Who owns what, who may do what where | A rule book per tile (owners, builders, visitors; plots; size caps; cut and carry; border and spawn guards; character caps per tile); no way to make a tile, no limits | V |
| Shrinking and growing; the tiny's world | A size change over a second (`CHANGE_SECONDS`), each level's chunks asked again and swapped in by a dithered fade, so whole worlds are seen rebuilt; grass flat ribbons nothing collides with (`scatter.rs`) | W |
| The tiny and the person together; keeping the tiny's work safe | One player; nobody else's body is in the world; nothing shows a person where a tiny is | V (after R) |

S and W give the most for what they cost; T is one piece of work for terrain and edge; V needs R's
bodies in the world and its server. Y comes first (added 2026-12-05): a world one sees 48 m of
looks empty whatever is made in it.

```
Y seeing far ─► S ground and features ─► T landscape, joins and edge
W changing size, the tiny's world        (alongside S)
U how it looks; a hand that grabs        (alongside; the hand after L's characters)
R1 many hands ─► V ownership, the tiny and the person together
```

### Y. Seeing far (one week; before S)

Added 2026-12-05, from three areas joined and flown over (the pond, the forest, the windmill): a
player should see as far as the land goes, not a blue wall about 50 m off.

**Today**

- The ground is drawn in rings about the player, each level's voxels twice the last's; the
  coarsest (`rings::COARSEST`, half a metre) has a block of 96 m, so ground is drawn about 48 m
  out, and past it nothing. The fog (`DistanceFog`) is set for 400 m.
- The `Scene` layer (leaves, blades, flags, the mill's sails) is drawn at every distance, so a
  forest past 48 m is crowns in the sky with no trunks or ground under them.

**What**

- **Coarser rings**: levels of 1, 2, 4 and 8 m voxels, each block twice the last (192 m, 384 m,
  768 m, 1.5 km). Each adds about as many chunks as one level does now, so what is seen grows
  twice as far for each step and the cost by a step. Made last, after what is near; kept in the
  brick cache (J).
- **Areas asked at those sizes**: `view.sees` already fades detail by the viewer; a coarse level is
  a viewer metres tall. The law `rings_agree` is asked up to the coarsest ring, so an area answers
  sensibly from far off (no hollows that open at 8 m, nothing that floats).
- **Past the rings**: each tile's height and colour on a grid (a metre or two apart), made once
  from its module and cached by its hash, drawn as one mesh a tile: everything made, to the edge
  of what is made. T's landscape draws what lies beyond.
- **The `Scene` layer by distance**: what is drawn far off agrees with the ground: small things
  (blades, flowers, lanterns) fade out with the ring that would hold them; large ones (trees, the
  mill) are drawn coarse (fewer triangles, or one picture facing the viewer), never without the
  ground they stand on.
- **The fog and the sky** at the horizon, by the player's size: a tiny sees less far (a tiny's
  world is large to them), a person to the horizon.

**Done when** standing in the pond's tile, the windmill and the forest are seen whole with the
ground under them, nothing drawn floats, the frame rate on the GTX 1650 on mains stays at its
target, and the chunks a frame makes do not grow by more than the new rings add.

**Begun 2026-12-05.** The coarser rings: `rings::COARSEST` from half a metre to 8 m (four levels
more, a block of 1.5 km); the camera's far plane past them (400 km drawn: reverse infinite depth,
so it only culls); the fog by size (`seen_to`: 800 m for a person, 250 m for the tiny; was 300 m).
A tour of it (`--far-tour <folder>`, on the pond, the forest east and the windmill north):

| Stop | Chunks shown, before → after | Frames a second, before → after |
|---|---|---|
| Person in the forest, looking north-west | 112 → 128 | 51 → 49 |
| Person at the pond's north edge, looking at the windmill | 203 → 215 | 50 → 51 |
| Tiny in the meadow, looking east | 367 → 379 | 51 → 53 |
| Person on the windmill's lookout, 15 m up | (new) 146 | 61 |

The frame rates are the same within noise. From the pond the windmill was its sails over an empty hill and is now its tower, its
hill and the terraced cliff behind it; from the lookout the forest's tile is seen whole. The scatter
tests now ask only the rings within the pond's one tile (`WITHIN_A_TILE`): the new rings lie past
it.

Then played from the windmill's lookout, looking south over the pond: its brook drawn empty,
and the trunk of the tree before the pond missing under its crown.
- **Water drawn as its bed**: a vertex's material is that of the solid corner nearest it, unless
  the area says otherwise just under the surface; water was never taken from there. A brook 30 cm
  deep under voxels of a metre had no corner in its water and was drawn as mud in stripes, and the
  pond's shallows as a ring of bed. Now a vertex is water where the area says water both at it and
  just under it (a log in a pond stays wood). Seen too: the water's surface is drawn up to a
  quarter of a metre low in coarse voxels, as inside a brook an area's distance is to the bed just
  below, not to the water's top (`a.or(b)` is short inside); left.
- **The trunk, left** (mended in R2, 2026-12-06: the first of the ways below, with its law): a trunk 0.76 m across fell between the corners of voxels of a metre (from
  1 m up; its foot, branches and crown drawn), but only where it stands between them: the two
  trees at half metres (34, 5.5) and (59.5, 31) lost theirs, those at whole metres have a corner
  inside and kept theirs. Tried in the mesher and taken out again (`keep_thin`): corners near a
  surface the grid does not see looked past it and were taken inside. Each version fixed one thing
  and spoiled another: all four corners about a trunk taken drew it 1.3 m across, then only the
  nearest one sized by its thickness drew it right (0.59 m for 0.6), but mounds smaller than a
  voxel grew lumps, and two neighbouring chunks decided their shared corners differently (the law
  that chunks meet without a seam broke). The mesher cannot tell a trunk from a lump without
  guessing. Ways that do not guess:
  - **ask a far chunk as the viewer it is**: today an area is asked at most as `LARGEST` (3.4 m)
    sees (`chunk::level_size`), so it never learns it is drawn in voxels of 1 to 8 m; asked as
    that viewer, an area draws its own thin things as it wishes for it (a trunk a voxel thick, as
    `View::sees` already fades detail), and a law checks that nothing a coarse ring draws floats
    where a fine one stands it on something;
  - **trees as `Scene` things**, as the layer rule says of trees meant to be felled and carried:
    meshes are drawn whole at every distance.

Left of Y:
- **The `Scene` layer by distance**: an area's static scene is one merged mesh a tile
  (`scene::spawn_layer`), so small things cannot fade alone; to be split by size and place
  (cells of 16 m, each with Bevy's `VisibilityRange`). Nothing is seen floating now that the
  ground is drawn under it, so this is for the cost (triangles), measured once worlds are larger.
- **Cached tiles past the rings**: not needed while every world is smaller than the rings'
  1.5 km. On a landscape (T), past the rings the landscape is drawn from its own heights instead.
- **Lily pads fade by shrinking** (found 2026-12-12): the pond's (`made/pond-sketched`, `lilies`)
  and the garden's (`areas/garden`) are drawn smaller the coarser they are drawn, and are all but
  gone from about 12 m off. The forest's log, bushes and boulders and the heron's eggs were mended
  by keeping them whole (`View::drawn_at_least`, until `view.sees(4.0)`), but a pad is a thin disc
  on the water: at least a voxel thick it would stand out of it as a slab 0.75 m deep in voxels of
  a metre. So they become `Scene` things, flat at every distance, with the `Scene` layer by
  distance above. The smaller things that still shrink (pebbles, tufts, paving lines, a few
  millimetres to two centimetres) are finer than any far voxel, and are left.
  *Done* (2026-12-13): `ab65582` had kept the garden's whole through level −3, so from there they
  went at once rather than shrinking (played: "the pond plants disappear in the distance"). Both
  ponds' pads are now solid `Scene` instances, a notched disc scaled to each pad (and their veins,
  not solid), placed where `sample` drew them; solid, as a whole tile's (tier 2 in
  `play/src/scene.rs`), they are drawn at every distance. An area's solid whose mesh is all of what
  gives way (`Material::gives_way`: leaf, water, cloud, mist) is passed through by a move
  (`SceneWorld::area_solid_gives_way`), so the pond's raft glides over them as before; a body stands
  on them and what falls rests on them, as on the leaves of `sample`. The tour stops
  `person-south-of-the-pond` and `person-far-south-of-the-pond`.
  Found with it: a fall out of budget part way through a tip or a drop took the stop for meeting
  something, and slid or slipped off a snag as well, asking its whole body twice more past the
  budget (the carved bridge's session, 22,986 points in one action); it now goes on later.
- **The tiny's moss straight a ring off** (played 2026-12-13, mended): the garden wall's moss
  tufts, one octave 4 mm tall faded by `sees(0.006)`, were drawn by the ring 9 to 19 cm from the
  tiny and by none further off, so the moss's edges along the mortar were ragged on one side of
  that ring and ruled straight on the other. Now a 2 mm cushion and roughness in octaves
  (`detail`), of which each ring further off leaves out only the smallest (`make/GUIDE.md`). The
  tour stops `tiny-before-the-crack-21-cm-off` and `-19-cm-off`.
- *What is seen past the last tile*: done with T (2026-12-05): wilderness about the made tiles,
  and the landscape drawn kilometres out, with the sea.

### S. A new area: ground, features, edits (one and a half weeks)

A new area is not a flat green plane, nor one module with everything in it, but three layers:

- **Ground**: gently rolling by default (a few metres of relief from the world's seed), with a
  proper surface (grass over soil over stone, as `strata` gives) and grass scattered on it.
  Sculpted as now (the SDF edit log). Made by the engine from data, not by an agent each time.
- **Features**, added when wanted and taken away again: a lake, a river, a hill, a cliff, a
  ridge, each an element with parameters (phase I's `params()`): a lake is a basin carved into the
  ground and water filled to a level; a river a path (up to 64 numbers) carving a channel, with
  water along it; a hill an added SDF. Elements, so they go through `World::apply` (rules, undo,
  the log, borders) and an agent can make new kinds on request.
- **Edits**: the players' sculpting and placing, over both.
- Hand-made areas (the garden) stay as they are, for places made with care.
- Water flows nowhere today (it fills and spreads). A river is still water with a current: the
  water says which way it goes and how fast, and what is in it is pushed (`vehicle::Medium` with a
  velocity). Later.

**Done when** a new area is made from nothing but a seed, a lake and a river are placed on it and
taken away again, their borders with a neighbour match, and a log of it replays bit for bit.

**Done 2026-12-05** (`engine/tests/features.rs`):

- **An element that takes away** (contract `plateau:region@0.8.0`; `0.7.0` modules still load):
  a new export `opens(points, size)`: how far each point is from the space the element opens,
  `None` if it opens nothing. The engine (`Composed`) carves that space out of what is there,
  smoothly by its blend, its walls keeping the ground's strata (soil, then stone), then adds what
  it answers, not blended (water, sand). An element that opens is asked about points inside the
  ground as well as outside (its skip test is by the answer's size, not its sign).
- **The ground** (`areas/ground`): gently rolling, a few metres of relief, made from where it lies
  in the world (an area in a world is now given its tile, `params = [gx, gz]`, `sdk::tile()`), so
  two tiles meet to the bit without being told each other's borders; grass over soil over stone,
  blades and daisies scattered. Keeps all the area laws.
- **A lake** (`elements/lake`, params `[rx, rz, depth, bank]`): a basin with a rounded bed under
  an exact rim (a stadium), its banks cut back at one in two up to `bank` above the water, water to
  its rim, a ring of sand at the water's edge with reeds on it. `World::lake_at` sets its water
  15 cm below the lowest the ground is about its rim (out to 2 m across) and its bank as high as
  the ground about it needs.
- **A river** (`elements/river`, params `[width, depth, bank, x, y, z, ...]`, up to 20 points):
  a channel along a course, each point's water no higher than the one before and no stretch
  steeper than one in four; banks, water and sand as the lake's. `World::river_along` lays a
  course drawn on the ground: downhill whichever way it was drawn; its levels the lowest the
  ground is along it and across its shore and past its ends, smoothed toward an even fall; its
  bank measured both sides. One element across a tile's edge, so both sides are the same river.
- **Any other element that opens** is placed by `World::lay_open`, which finds its rim from its own
  `opens` (play places one so, with its catalog's params).
- **The test**: two tiles of ground meet at every edge; a lake and a river (across x = 64) laid on
  them, their water below their rims and spilling nowhere, the laws kept about them (and, searched
  harder, `--ignored`, ten looks of 4000 rays); taken away again, the ground the same to the bit;
  undone and redone; the session's log replayed onto where it began, the same to the bit.

What the laws found, each a shape kept short of exact (now in `make/ELEMENT_GUIDE.md`): a scaled
ellipsoid's bound (an inside missing at the shore), an approximated ellipse (up to seven times too
long), the crease where the banks were cut off at the water (cut at half the depth now), a step in
the sand's top where stretches met, a sharp sand lip. The pictures found two more: the river's
water read 0.5 m away 10 m above it (its channel is open upwards; shadows crept over it and drew a
dark band beside it; given a lid), and sand standing above grass that dipped past where the ground
was measured (sand held to 2 m across, the ground measured across all of it). And a ring in the river's
water about each joint: each stretch held the water below its own level carried on past its end,
within 3 m of it, so the water dipped inside a circle there and stepped up at its edge (the sand's
top likewise). Now one level along the course: each stretch's, raised for each metre it is
farther than the nearest by at least as steeply as the course falls between any two of its points,
the lowest of them; continuous, and no steeper than a known bound.

Left of S:
- **Water flows nowhere**: a river stands, sloping, as laid. A current (the water says which way
  and how fast, `vehicle::Medium` with a velocity) later.
- **What stood on the ground**: placing or removing an element that opens does not shake what is
  supported there (an element on a lake's site does not fall in). *Placing, done 2026-12-14*
  (below "Fixed 2026-12-14"); removing one, and placing a landform that adds (a hill laid over a
  bench buries it), not yet.
- **Laying a river in play**: play lays any element that opens with `lay_open` (its rim's level,
  the catalog's params), so a lake gets its default bank of 4 m and a river its default bend; no
  way yet to draw a course. `lay_open` does not measure a bank.
- **Cut banks are bare**: where a bank cuts deep into rising ground it shows stone (the lake's
  high side), no grass grows back.
- **Hills, cliffs, ridges as features**: the hill is an element already (it adds); the others
  wait for T's courses (a ridge is a course).

### T. The landscape, its joins, and the world's edge (two and a half weeks)

- **A landscape layer above the tiles**: relief at large scale (mountains, valleys, the courses
  of rivers) as one function or height map across many tiles: made once from a seed (noise and
  erosion, by a generator or an agent) or from real elevation data, saved as hashed data.
- **Tiles add detail on it**: a host import (`landscape(x, z)`, pure data, like `params()`) gives
  an area the landscape's height and slope where it is, so borders match because both are built
  on the same landscape, not because the agent was asked to match them.
- **Joins: what crosses from one tile to the next is the landscape's** (added 2026-12-05). Today
  a border is the ground's height every metre along an edge and one water level (`Edge`); the
  law compares neighbours (`plateau check-pair`), `plateau make --beside` gives the agent a
  neighbour's border, and where two meet anyway they are blended 1.5 m either side (`SEAM_HALF`).
  A brook can end at an edge, sand meet grass in a line, a path stop. With the landscape:
  - **Ground**: heights and slopes match by construction (both tiles read the one landscape).
  - **Courses**: rivers, brooks, roads, paths, ridges, walls and coasts are lines in the landscape
    (points, each with a width, depth or height, a water level, a material), not drawn in one
    tile. A tile is given the courses in its square (`courses()`, pure data, as `landscape`) and
    must carry each where the landscape puts it; a tile may add courses that stay within it.
  - **Cover**: the ground's material from the landscape (grass, sand, rock, scree, snow, by height,
    slope and wetness), so two sides of an edge are of the same stuff.
  - **Water**: lakes and the sea are the landscape's, each one level; a river's level falls along
    its course.
  - **The law, at every edge**: heights within a tolerance, each course met by the neighbour at
    the same place, width and level, the same cover. Run by `plateau make` and `plateau check`,
    and when tiles are put side by side (the window, a save, the server): a warning in workshop
    mode, refused in world mode.
  - **Making against it**: `plateau make` gives the agent the landscape's heights, courses and cover
    for its square, not a neighbour's code; a tile can be made before its neighbours.
  - **Areas made before the landscape** (the garden, the pond, the forest) keep their borders and
    are blended as now; a join that breaks the law is shown where it is.
- **Far off**: Y's coarser rings and cached tiles draw what is made; past them, the landscape is
  drawn from its own height map, kilometres out.
- **With the landscape's change to the contract** (added 2026-12-05, from Y): two things the far
  rings showed that only an area can mend, taken with it so areas are asked to change once:
  a far chunk asked as the viewer it is (not at most `LARGEST`), so an area draws its own thin
  things for it (Y's trunk), with a law that nothing a coarse ring draws floats; and water told
  apart from the ground under it inside (an area's distance inside a brook is to its bed, so its
  surface is drawn low in coarse voxels).
- **The edge**: never a wall. About the made tiles lies **wilderness**: tiles made from the
  landscape and the world's seed, open to walk in, built in only once claimed (V); beyond it, the
  landscape drawn coarse under sky and fog. If the world must end, the landscape ends it as land
  does (a sea, mountains).

**Done when** a person walks from the garden into wilderness and sees a mountain range three
kilometres off, two neighbouring tiles made by two agents meet without being told each other's
borders, a river from the landscape runs through three tiles made by three agents without a step
at either edge, a tile whose brook ends at an edge is refused in world mode, and nothing is asked
of a tile outside 0 to 64.

*Begun 2026-12-05 (played only by the land tour, `--land-tour`):*

- **The landscape** (`engine/src/landscape.rs`, `plateau landscape [--seed N] [--reach TILES]`):
  control points every 8 m (`SPACING`) over `2 × reach` tiles, read as a uniform cubic B-spline,
  the same arithmetic in the engine (`Landscape::height`) and the SDK (`Land::height`). Made from
  gradient noise (a rise held near nought at the middle, a southward tilt, hills, ridged
  mountains 1.7 to 2.9 km north, a coast 1.9 to 3.3 km south), worn by 24 rounds of implicit
  stream-power erosion and slumping, its pits filled (priority flood) so every drop reaches the
  sea; rivers traced where the area drained passes 0.15 km², thinned to courses (points, width
  from the area drained, a level per point carried downstream through the network so a course and
  its tributary meet at one level). Seed 1, reach 64: 8 km across, −124 to 777 m, 171 rivers,
  made in 6.2 s, 4.3 MB (`landscapes/` is not kept: a save names its seed, reach and hash, and it
  is made again when missing and checked against the hash).
- **The contract, `plateau:region@0.9.0`**: `landscape() -> option<land>`, the tile's window (17
  × 17 control points reaching 32 m past its square, and the stretches of the courses near it, in
  its own metres); pure data, like `params`. `plateau_sdk::Land`: `height`, `gradient`, `slope`,
  `steepest`, `cover` (sand on the shore, stone where steep or above 380 m, moss above 260 m,
  grass), `rivers_at`; `Channel`, the river element's channel taken into the SDK and carved the
  same in both (an element's answers unchanged to the bit: `exact`, while the ground's
  `rivers_at` uses `at`, bounded outside each channel's box).
- **Ground on the landscape** (`areas/ground`): the landscape's height with the smaller swell
  and roughness on it, coated as it covers it, its rivers carved with water in them, the sea
  where it is lower; without a landscape, as it was, to the bit.
- **Wilderness** (`atlas::Wild`): every tile of the landscape no one made is the ground made on
  it, when asked and let go (at most `WILD_KEPT`, 96); two wild tiles are not blended (they are
  one ground); nothing is asked of a tile more than `SEAM_HALF` outside its square (the test
  counts). The made tiles keep their own scatter; the wilderness scatters the ground's.
- **Far off** (`play/src/far.rs`): past the rings, the landscape drawn from its own heights in
  squares of 256 m (16 m a step, coloured by its cover), each hidden while wholly inside the
  rings, and the sea a plane to 60 km; fog drawn back to 9 km for a person (about 250 m for the
  tiny). From the garden the mountains stand 2 to 3 km north over the wilderness; from the peak
  (730 m) the land to the coast and the sea.
- **Joins: `laws::meets_the_landscape`**: every half metre of every edge of a tile that reads the
  landscape (`check::reads_landscape`): ground within 1 m of the landscape's, each river crossing
  met by water within 35 cm of its level, the sea where the landscape is under it, no other water,
  the landscape's cover (5 % of spots excepted). Run by `plateau make`/`check` on a landscape and
  by `World::open`: in world mode a world with a tile that breaks it is not opened; in workshop
  mode it opens and the join is shown in the HUD near the tile (`World::broken_joins`). The
  garden, which does not read the landscape, is blended as before. `areas/brook-off-the-edge`, a
  tile made wrong on purpose, is refused; the ground passes on plain, river, coast and mountain
  tiles and on every tile a long river crosses.
- **Making against it**: `plateau make "<words>" --landscape FILE --at GX,GZ` tells the agent
  where the tile lies, what it must keep at its edges, and the landscape over its square
  (heights and cover every 8 m, its rivers' points and levels); the guide now carries
  `sdk/src/land.rs` and `areas/ground`. It is judged and pictured as that tile, and
  `made/NAME/landscape.txt` keeps which, for `plateau check`. Tested with a stand-in (a brook off
  the edge sent back under the law, the ground kept), not yet with Claude.
- **Lakes** (2026-12-05): the landscape's hollows held none (rivers were traced over them as
  filled), and a river through a hollow kept the hollow floor's level downstream: on seed 1, one
  spot of rivers in fourteen ran under the ground by more than its banks are cut, as far as 260 m
  (a tunnel through the rim). Now every hollow of the smooth surface at least 1.5 m deep holds a
  lake 0.7 m below where it spills (more than a tile's swell lifts its ground); its region is the
  hollow and two control points about it, and where the region's edge is lower than a metre over
  the lake (down the valley it spills into) the ground is raised into a dam, so the lake is held by
  ground all round. A river in a lake runs at the lake's level, and on from it: 12 spots in 36 680
  under the ground by more than their banks (the worst 30 m, one steep stretch). Seed 1: 265
  lakes, the largest 0.9 km² in the mountains; made in 8 s (was 6). A landscape file is version 2
  (its lakes); one made before is made again from its seed, its hash another.
  - **The contract, `plateau:region@0.10.0`**: `land` has `lakes` (each a level and the window's
    control points its region holds). A module of 0.9.0 is given the landscape without them
    (`check::HOST_0_9`; `engine/tests/modules/ground-0.9.0.wasm`).
  - **The SDK**: `Land::lake_at` (which lake and how much within, read across each cell from its
    corners; water where over nine tenths: `LAKE_EDGE`), `lakes_at(p, ground)` (the water's
    distance), `lake_calm` (none of a tile's own swell on a lake's bed and shore: the plain's lake
    beds are nearly flat, and swell lifted half of them out of the water), sand on a lake's shore
    to half a metre above it; a river's sand kept under a lake's water. The same arithmetic in the
    engine (`landscape::lake_in_cell`, `Landscape::cover`).
  - **The ground** fills them; **the law** holds a tile to them at its edges (water at the lake's
    level within its region; dry ground only where the landscape is not half a metre under it);
    **far off** they are drawn flat at their levels; **`plateau make`** tells the agent of the
    lakes about its square, and the guide of `lakes_at` and `lake_calm`.
  - The land tour stands on the shore of the lake nearest the garden (`person-on-a-lake-shore`),
    looking across it. Tests: `a_hollow_holds_a_lake_held_by_ground_all_round_and_rivers_run_at_
    its_level_not_under_its_rim`, `the_ground_fills_a_lake_to_its_level_and_tiles_meet_across_it`,
    `a_tile_built_for_0_9_is_given_the_landscape_without_its_lakes`.
- **Three tiles by three agents, one brook through them** (2026-12-06): on seed 1, the brook of
  course 125 (4.2 m wide, 470 m north-west of the garden) runs west through (-4, -5), (-5, -5)
  and (-6, -5). Each tile made by its own `plateau make --landscape --at`, side by side, none told
  another's code or borders: `brook-mill` (a waterwheel beside a miller's hut, stepping stones;
  2 rounds), `brook-bridge` (a stone footbridge, a willow, a fisher's seat; 3 rounds, once sent
  back for a gate), `brook-reeds` (reeds, an otter's holt, a path of flat stones; 4 rounds, sent
  back twice, first under `meets the landscape` among others). All keep every law, and again on the landscape remade
  with the lake mend below. At both joins: the brook's water the same from either side to a
  centimetre and at its course's level, the ground within 3 and 8 cm, the material the same every
  half metre of the edge. Opened together in world mode (which refuses a broken join). The land
  tour, given made tiles (`--tile`), stands at each join of two a river crosses, twelve metres
  upstream on its bank, looking down it across the join
  (`person-where-a-river-crosses-from-GX,GZ-to-GX,GZ`).
- **A river into a lake from lower** (mended 2026-12-06): a river from a shallow hollow upstream
  that is no lake came into a lake below its level and ran through it and over its dam so, a step
  of water where it came in and where it left (seed 1: five lakes, up to 29 cm). Now such a lake is
  lowered to the river's level and every river in it with it, passed on downstream again until
  nothing is lowered (levels only fall, so it ends); its dam stays a metre over its first level.
  Seed 1: the five lakes 17 to 29 cm lower, ten courses changed, no river in a lake off its level.
  Test: `a_river_in_a_lake_is_at_its_level_and_comes_into_it_from_no_lower` (fails on the old).
- **Joins shown where they break** (2026-12-05): the law finds every place an edge breaks, not
  only the first (`laws::joins_broken`, each break with its places in the world;
  `meets_the_landscape` is its first). `World::open` keeps them for each tile
  (`World::broken_joins`), the garden's too: a tile made before the landscape is judged, and
  blended as before, never refused. The window puts a post at each place (`play/src/joins.rs`):
  red for a tile made on the landscape, amber for one made before it; shown on a tour too, hidden
  with the flags (M); the HUD near the tile says how many and the first's why. The land tour
  begins outside the first broken join (`person-outside-a-broken-join`): the garden's north edge,
  79 places, the first its ground 1.04 m above the landscape's. Tests: the brook's posts
  only on its east edge; the garden opened in world mode, posted on its edges.
- **A river's shape** (mended 2026-12-05, seen across the river nearest the garden): a bar of
  sand stood across the water where one course ends and the next begins (the river widening) or
  a tributary flows in: each channel coated what it opened with sand, and the end of one lies in
  the other's water. Now `Land::rivers_at` coats what the rivers open together
  (`Channel::parts`); an element's channel by itself is unchanged. And a bank cut into higher
  ground showed soil: the ground's strata were counted down from the surface before it was cut;
  now from the surface as carved, rounding and all, so the banks keep the ground's coat. Tests:
  `where_a_river_widens_or_another_flows_in_its_water_is_open`,
  `a_river_of_the_landscape_keeps_the_grounds_coat_on_its_banks` (both fail on the old ground).
- **Paths and roads** (2026-12-06, contract `0.11.0`): the landscape's first lines that are not
  rivers. Routed from the garden by least cost over its control points (16 moves, a knight's
  among them, the cells between checked): a step dearer the steeper past its kind's grade, none
  steeper than its steepest (a road 0.22, a path 0.5); a river dear to cross (a road 400, a path
  80) and its bank to walk; the cost wandering with noise (up to 2.2 times), so a way bends as
  one walked does; along a way three tenths as dear, so a later way joins an earlier one and leaves it
  where it must. Roads go to the coast, up toward the mountains (120 m above the garden) and out
  to the east, west and south edges; paths to the lakes nearest the garden (at least 40 cells,
  within 3 km), to the dry ground beside their water. Then smoothed (no corner cut across a
  slope), a road's level the mean of its ground eased in from where it joins, cut into the ground
  no more than 0.8 m (none at a ford), its climb at most 1 in 4; a path on the ground.
  - Each a line of points with a kind, a width (a road 4 m of stone, a path 1.6 m of soil) and a
    level. The ground is brought to it flat across its width and back to its own over its
    shoulder (3 m, 2 m) with a smoothstep, in the engine (`landscape::ways_surface`) and the SDK
    (`Land::ways_at`) alike; `Land::ways_steep` bounds how much steeper that makes the ground, for
    a tile's distance. The cover is soil or stone on them.
  - **The contract** `0.11.0` gives a tile the ways near its square in its `land`; a tile of
    `0.10.0` is given the record without them and of `0.9.0` without lakes too, and the law judges
    each by what it was given (`check::reads_ways`). **The law** holds a way crossing an edge to
    its level within 15 cm across its middle, of its material; **the ground** carries them;
    **far off** they are drawn as strips (`play/far.rs`); **`plateau make`** tells the agent of
    the ways through its square (the cover map marks `=` a road and `-` a path), the guide of
    `ways_at` and `ways_steep`. The landscape's file is at version 3.
  - Seed 1, reach 64: 4 roads and 5 paths, 16.0 km of ways, the landscape made in 11.3 s. The
    land tour stands on the first road 250 m from the garden
    (`person-on-the-road-from-the-garden`) and 20 m before the end of the first path, looking at
    its lake (`person-on-a-path-to-a-lake`). The three brook tiles, made on `0.10.0`, still open
    in world mode, judged without ways. Tests: `roads_run_from_the_garden_to_the_coast_and_paths_
    to_lakes_and_both_keep_off_the_water`, `a_way_crosses_tiles_at_its_height_and_of_its_stuff_
    and_the_tiles_meet_it`, `a_tile_built_for_0_10_is_given_the_landscape_without_its_ways_and_
    judged_without_them`.
- **Bridges** (2026-12-06): a road crossed a river by fording it, the river's channel cut through
  its embankment, a gap in the road. Now where a road crosses a river it is raised to 2.4 m over
  the water (`DECK_RISE`), ramped up at its climb, and stands on a stone deck 0.6 m thick with a
  low wall (0.6 m) along each side; under it the road's ground is not built up (it is cut down to
  it, as anywhere), so the river's banks run under the deck, and it is brought back to the road
  over 3 m at each end (`ABUTMENT`). Every road crossing at least 1.2 m over the water is a bridge
  (`landscape::bridges`; the SDK's `Land::bridges` finds the same from a tile's window), so the
  contract is unchanged: no field says where one is. How far the deck reaches is found each way
  along the road from the crossing, up to 30 m: past the last place the river's channel, as wide
  as it opens at the road's height there, comes within half the road's width and 0.5 m of it, and
  1 m more (`deck_reach`); first made symmetric from the crossing's angle, it fell short where a
  road turns to run beside the river just after crossing it. Where a path meets a road, the road's
  surface is kept (the paths are laid on the ground before the roads; a path ending on a road's
  ramp pulled it 12 cm down).
  - **The SDK**: `Land::bridges`, `Land::bridges_at(p)` (the stone, to add after cutting the
    rivers), `ways_at` not building up under a span; `ways_steep` counts each bridge's abutments.
    **The ground** lays them; **the law** holds a deck at an edge to the road's height, of stone,
    and across the river's middle the river's water under it with open air between;
    **`plateau make`** tells the agent of the bridges about its square, the guide of `bridges_at`.
    The landscape's file is at version 4 (its roads' levels changed).
  - Seed 1, reach 64: 3 bridges, no road fords. The land tour stands on the deck of the one
    nearest the garden (`person-on-a-bridge`, 1 km west) and on its river's bank 16 m downstream
    looking back up at it (`person-below-a-bridge`). The three brook tiles (`0.10.0`) still open in
    world mode. Test: `a_road_crosses_a_river_on_a_bridge_the_river_running_under_it_and_the_tiles_
    meet_it` (seed 7 reach 40, and seed 24 reach 16, whose bridge lies on a tile's edge, its deck
    and the water under it on the edge; the ground as it was before, kept as
    `engine/tests/modules/ground-0.11.0-fords.wasm`, is refused there from both sides).
  - Seen: the walls' tops are lumpy, with a speck or two where the mesh misses them (a distance
    kept short by 0.8 along a bending road); a deck is one flat slab, no arch or piers.
- **Measured** (the land tour, on mains): 113 frames a second in the garden looking north, 158 in
  the wilderness, 190 for the tiny there, 147 across a river, 180 on the coast, 194 on the peak;
  chunks 5 to 7 ms each (the area 4 to 6 of it), about a thousand made on arrival in 0.5 to 1 s.

Left of T:
- **The contract's two mends from Y** (done in R2, 2026-12-06): a far chunk asked as the viewer it is (the trunk Y lost),
  with the law that nothing a coarse ring draws floats; water told apart from the ground under it
  inside. Not begun: they change what every area answers, so the made tiles are to be edited, not
  only rebuilt; taken with R2's `0.12.0` so they are edited once (no shim is needed either way
  since the cleanup before R: one contract).
- **Lines other than rivers, paths and roads**: ridges, walls, coasts as lines of the landscape;
  wetness in the cover; ways between tiles made by players, not only from the garden.
- **Bridges, left**: paths still ford (on the ground at the river, its channel cut through them):
  a footbridge of wood where one crosses a wide river; a deck's walls smoothed and an arch or
  piers under a long one.
- **Lakes, left**: the plain's lakes are wide and shallow, much of their hollows a sand flat.

### U. How it looks; a hand that grabs (two weeks; the hand after L)

All of the pictures are the window's (`play/`): the engine stays renderer-agnostic, and modules
give material parameters and small procedural images (bounded, like meshes), never files.

- **Materials**: a set for each `Material` (colour, normal and roughness maps), projected onto the
  SDF meshes from three sides, finer detail faded in by the viewer's size (the tiny sees wood's
  grain, as `view.sees` gives detail).
- **Light**: temporal antialiasing for FXAA, ambient occlusion, sky and atmosphere, water drawn as
  water (refraction, colour by depth, foam at the shore), later Bevy's global illumination.
- **Growing things**: real tapered blades with thickness, wind, translucent leaves.
- **Characters**: skinned meshes over a skeleton, posed by the pose system as now.
- **A hand that grabs**:
  - hands with fingers in the skeleton, and two-bone arm IK;
  - **grips** offered by elements beside seats and controls (`Affordances`): where, along which
    axis, how wide, whole hand or pinch;
  - the engine closes each finger until it meets the element's own solid (the exact solids the
    engine has of placed elements);
  - what is held moves with the hand (a `moves_with` relation to the character, as N and O
    finished), its weight in the arm's pose and the walker's pace (`carry_speed_factor`).

**Done when** the garden seen at both sizes is compared before and after (wood, stone, grass,
water), and a person picks up a lantern by its handle, the fingers about it, carries it and sets it
down, replayed from its log.

### U, begun: the person made in Blender, a walk like a person's (2026-12-16)

U's "Characters" item, for the built-in figure; the made characters are drawn as before.

- **A skinned person** (`play/src/figure.glb`, `play/src/figure.rs`): made in Blender with MPFB
  from MakeHuman's CC0 assets (`play/figure/make_figure.py`, how in `play/figure/README.md`),
  1.72 m, in place of the figure of capsules and spheres. Its skeleton's chest, neck, shoulders,
  elbows, wrists, fingers, hips, knees, ankles and toes are turned by the engine's `Pose`, about
  the figure's own axes whatever each bone's rest (`figure::Bone`). The t-shirt is its own
  material, dyed the player's colour in a shared world.
- **A walk and a run** (`engine/src/gait.rs`, `pose.rs`): the stance foot lands nearer under the
  body and rolls from heel to ball; the swinging foot draws its heel up early and comes through low;
  the knee yields once and bends through push-off; the hips bob 4 cm; the arms swing less, the
  stance narrows in motion. `engine/tests/gait.rs` holds each (planted feet keep pace with the
  ground at every speed, heel and toe match its velocity on both sides of contact, no foot below
  it).
- **Each foot fits the ground** (`Body::footholds`, `pose::Ground`, `Pose::follow_ground`): the
  ground under each shoe is cast for as walking casts it, and the pose leans and bends to it on
  slopes and steps. It is the look alone: nothing of it is in the world's state, its log or its
  hashes, so `machines.rs` is not recorded again.
- Not yet: the hand that grabs (grips in `Affordances`, fingers closed on the element's solid,
  what is held moving with the hand); made characters skinned; the materials and light of U.

### V. Who owns what; the tiny and the person together (two weeks; after R1, the server part after R5)

- **Making a tile**: whoever makes a new tile owns it; it must border tiles already made (the
  world grows joined); a quota for each player, larger with play; a cost in world mode, if the
  world's rule book says; a tile unused for long goes back to wilderness. The one who runs the
  world sets these in its rule book; on a shared server, the server holds to them (R).
- **Who may do what, in three tiers** (decided 2026-12-06). Each tier is a `RolePolicy`
  (visit, interact, the largest size that may sculpt, place and change water, cut and carry):
  - **A, the floor, everywhere** (from R1): walk, fly, swim, drive and ride; work doors, seats and
    controls; pick up and put down one's own things. Nothing that changes the land. No tile gives
    less: an owner cannot wall a tile off (`visit: false` goes for tiles); one who wants privacy
    closes a house with doors, not the land. The wilderness gives A and placing (below).
  - **B, building**: place elements; sculpt and change water up to a size; cut and carry others'
    things as the tile's cut and carry rule says; grow trees. A **public** tile gives everyone
    A + B (a preset of `visitor_policy`).
  - **C, the owner's alone, never granted**: change the tile's rule book or its module; sculpt
    within the border guard (where joins are judged); undo others' edits on the tile (from the
    log); take away others' things, only after notice. Co-owning is a second owner, not a grant.
  - **What others get, D, the owner says**: `visitor_policy` for everyone (always A at least),
    and **named roles** for chosen players: `roles: name → (policy, members)` replaces the one
    `builders` list and `builder_policy`, so an owner gives some players "friend" (D) and others
    "builder" (A + B), and names roles of their own.
  - **The world caps every tile**: no tile grants more than the world's rule book allows (sizes,
    water, characters).
  - **Mode per tile** (decided 2026-12-06): `WorldMode` moves from the world to the tile. A shared
    world is in `world` mode everywhere, the wilderness too; a tile's owner may set their own tile
    to `workshop` for themselves and the roles they name (free building there touches nothing
    outside it). Setting it is C.
  - **Placing costs no material** (decided 2026-12-06), in either mode: the quota limits it in
    the wilderness, the tile's rules elsewhere.
  - **Plots the same way**: a `Plot` (a volume claimed inside a tile) has its own owners and
    roles; a tile's owner leases one (a tiny home in another's tree, as
    `RolePolicy::tiny_visitor` means), and the plot's owner rules it as above.
  - What a visitor places is the visitor's, kept by the cut and carry rules; an owner takes it
    away only after notice.
- **Locks** (decided 2026-12-06): a thing's owner may lock it, and then no one else moves,
  carries or cuts it, on any tile; unlocked, others may move it as the tile's cut and carry rule
  says (in the wilderness: carry and put down, never cut or keep). A lock is the thing's, saved
  with it, and stays when its owner leaves. Two things stand above it: a tile's owner still takes
  away others' things on their tile after notice (C), and anything in a course's clear volume,
  locked or not, may be moved by anyone to the nearest place outside it, so a lock never blocks a
  route. Locked things count against their owner's quota as any other.
- **The wilderness: add, never take away** (decided 2026-12-06). Where two strangers may meet,
  nothing one does can spoil what another made:
  - **Placing only** (a tree, a bench, a bridge): no sculpting, no water changed, no cutting or
    removing anything but one's own (the wild trees made from the seed stay). A placed element is
    saved with the world (`WorldSave::elements`), not with the tile under it, so the wilderness
    keeps it though its tiles are made again from the seed; nothing new is saved.
  - **A quota per player** in the wilderness (elements or volume), and person-sized at most, so
    no one fills it with what no one else may take away. The server's order decides two places
    at one spot; the second is refused (it overlaps).
  - **Routes kept passable**: each course has a volume that must stay clear (a river its boat
    channel, from its bed to the water and a seated rower's headroom above; a road or path its
    width to head height). A place is refused only where a solid of it enters that volume: a bridge
    whose deck spans above the channel and whose ends rest on the banks passes, piers too if a
    boat's width stays open; a tree in the river or a wall across the road does not. The ends rest
    on the banks as they are (no sculpting): a ramp comes with the element.
  - **A crossing is the world's once placed**: a placed thing whose solids span a course is
    common; its placer cannot take it back (others rely on it, as R1's undo is refused when
    another's change rests on it). It counts against the placer's quota, so a river is not
    littered with bridges.
  - **When land is claimed**: others' things on it stay theirs; the new owner may send them back
    to their placers' inventories after notice (never destroyed); where claiming makes a new tile
    and the ground changes under them, what is left unsupported goes back to its placer.
  - **Courses stay passable on claimed land too** (they are the landscape's and run on to the
    next tile; a right of way, as on real rivers): A lets everyone row, swim, walk or drive along
    them on every tile. The tile's module is held to it by the laws already (a tile carries each
    course it is given, under its bridges too: `laws.rs`, `Channel`); in play, every action is,
    on any tile and by its owner too: a place, a sculpt that adds ground, or a water change that
    puts a solid or dry ground into a course's clear volume is refused. An owner builds beside,
    over (with the headroom) and along a course, reshapes its banks, may replace a common
    crossing with their own, and never leaves the course blocked. **No private waters**
    (decided 2026-12-06): a pond, lake or brook that starts and ends inside one tile is as open
    to boats and swimmers as a river that runs on.
  - **Wanted for it**: a bridge whose span is a parameter (I); today's `elements/bridge` spans a
    fixed 4.8 m, too short for most rivers.
  - **Not now**: a crossing a player made becoming a path in the landscape (the world shows a way
    to it) changes the landscape after tiles were built on it.
- **Canals and wider rivers** (decided 2026-12-06):
  - **Now, on one's own tile, by digging**: an owner sculpts and changes water there, and a carve
    joined to water already fills to its level (`fills`, a `WaterBody`). A channel dug off the
    river, or its banks cut back, fill. The river may be branched or widened, never blocked (its
    clear volume, above); it cannot be drained (water flows nowhere yet, it stands at a level). A
    canal stops at the tile's border unless the neighbour digs on.
  - **Later, after V: across the wilderness, as a course added to the landscape**. Sculpting
    there would break "add, never take away", so a canal is not dug but laid: a world action
    gives its line, width and depth and where it joins water. The engine checks that it joins
    water and stands at that water's level where it joins; that the ground stays above that level
    all along (else it spills; locks and embankments later); that it crosses none of others'
    things; and where it crosses a road or path it is bridged, as T bridges roads over rivers.
    Wild tiles are made again from the landscape, so they take it at once (the cached ones along
    it made again); a claimed tile was built and judged on the landscape as it was, so the canal
    stops at its border unless its owner agrees, and the tile is then judged again. Once laid, a
    canal is common and stays, as a crossing does. Widening a river is the same: its width
    changed at some of its points.
  - **Who may lay one**: anyone, within a length quota per player, with the leave of the owner
    of every claimed tile it touches; the world's rule book may narrow it (to its owner alone).
  - **What it costs**: the courses added kept in the save (a new save format, under "One
    contract" a bump and nothing kept), and the wild tiles along a canal made again.
- **Decided in V** (2026-12-14): raw wilderness is claimed as it is and changed later; placed
  trees do not grow, for now.
- **Seeing each other**: a tiny is 1.7 cm; a person is shown a mark where one is, the same size on
  the screen whatever the distance (as `flags.rs` draws flags). A tiny sees a person as a giant:
  characters are drawn in more detail the smaller the viewer (skin, shoes, laces near to).
- **Stepping on a tiny**: with bodies in the world (R1) a person's feet are solids that move, and
  they stop at a tiny as at anyone (no pushing, R1); nothing is crushed (there is no harm, and
  none is added). A person near tiny players is shown them and slowed, so a tiny underfoot is
  seen before it stops them.
- **Later: pushing by leave** (decided 2026-12-06; after V): players may come to push and be
  pushed, and so meet each other directly, but only with the pushed one's leave (a relation they
  grant, O, and may take back), never by default.
- **Keeping the tiny's work safe**:
  - a **tiny reserve** (a plot or a tile's policy with person-sized sculpting and placing
    refused), as the rule book can say already;
  - a person's brush through a protected volume **carves about it** (the masked carve, H and J),
    not refused whole;
  - protected volumes **shown** to whoever holds a tool (a person cannot see the tiny's work);
  - what others' things rest on is carried or cut only with their leave (the support graph knows
    what rests on what);
  - an owner may undo, within their own plot, what others did there (from the log).

**Done when** two players, one tiny and one a person, share a tile: the person sees where the tiny
is, walks into them and is stopped, cannot carve into the tiny's reserve (their brush carves
about it), cannot carry the log the tiny's house rests on, and the tiny's owner undoes a stray edit
in their plot.

### V, begun: keeping the tiny's work safe (2026-12-14)

V's done-when, in the engine first; tested by `engine/tests/together.rs`.

- **What another's things rest on is moved only with their leave** (`World::others_rest_on`):
  grabbing, cutting, shoving or taking away an element, or carving into it, is refused while
  something of another player's rests on it or hangs from it, through any number of things
  between (up the support graph, at most 256 asked). Leave is being let into their plot (R6's `5`)
  or building where they own a plot or a tile (`World::has_leave`). One's own things are one's own:
  bea takes away her attic though it rests on her house. In the test, ann cannot carry, cut or take
  away her own log while bea's tiny house stands on it, nor cal, the land's owner; let into bea's
  plot, ann carries it off. Not yet: the land's owner taking it away after notice (C).
- **A brush carves about a reserve** (`Edit::spare`, `World::spare_needed`): a stroke on the
  ground that would be refused only because it reaches, from outside, into one plot where its
  maker may not sculpt (the rule book's, or one another holds) is made less that plot, grown by
  its blend: its shape is its own and the box's outside (`max(brush, -box)`). The box is part of
  the edit, saved as ` spare x y z x y z` in its record, so a save and a replay make the same
  hole. Refused still: a stroke whose middle is in the plot, or that reaches into two. R6 changes
  with it: a dig from outside reaching into another's held plot was refused, and is now dug about
  it (`stakes.rs`, `two_huts_side_by_side_and_neither_spoils_the_others`). In the test,
  ann's spade (a person's) dug beside bea's reserve: inside it, ground stays ground and air air, and
  wherever the nearest surface was in it, the field is the same to the bit; saved and opened
  again, the same.
- `machines.rs`'s crowd recorded again: 17 of its grabs, cuts and removals are now refused for
  want of leave. `docs/MODULES.md` made again.
- The save's sdf record gains `spare`, optional; saves without it read as before, so the save
  format's version is not bumped (asked of the user).
- Found with it: a plot's name is written as one word of the save's record, and a name with a
  space in it (`bea's reserve`) is not read back.
- **The owner takes back what another made in their land** (`Action::TakeBack { at }`, `World::take_back`):
  the latest change of another's whose reach holds `at`, with the changes of theirs it continued,
  undone as its author's undo would (`World::undo_group`), where `at` is in land the taker owns and
  the author does not (`World::own_land`: a plot of the rule book, the tile, or the plot the taker
  holds). Refused if any of its reach lies outside that land, or for the reasons its author's undo
  would be, but for the author being kept out of the land now (`undo_refused_by`). What is taken
  back is no one's to redo. In the test, bea takes back ann's hole and pillar in her yard, not ann's
  hole across its edge nor her log outside it; cal, the tile's owner, takes back the log; ann's own
  undo then finds only the hole across the edge. `Shift+Z` in the window (with a tool or Ctrl),
  aimed.
- **The person sees where the tiny is** (`play/src/figure.rs`, `tiny_marks`): a ring in their
  shirt's colour about each other player smaller than a quarter of the viewer, within forty of the
  viewer's heights, the same size on the screen at any distance and seen through what stands
  between (a person sees no tiny otherwise).
- **Reserves shown to whoever holds a tool** (`play/src/beside.rs`, `reserves`): each plot of the
  rule book where the player may not sculpt at their size is drawn as an orange box (edges and a
  faint fill) while they hold the brush, place, or carry.
- V's done-when is met; to be played in two windows (`MANUAL_CHECKS.md`). Left of V: tiers and
  named roles, locks (done below), the land's owner taking away others' things after notice, the
  wilderness's routes kept, making a tile.

### V: who may do what, set in play (2026-12-14)

The tiers, named roles, the world's cap and locks; tested by `engine/tests/rights.rs`.

- **The floor, everywhere** (tier A): `RolePolicy` loses `visit` and `interact`, and
  `CutCarryPolicy` its `None`: no tile or plot walls anyone off, keeps them from working doors,
  seats and controls, or from picking up, putting down, cutting and taking away their own things.
  `RolePolicy::floor` (was `read_only`) is that alone; the rule book's `Visit` and `Interact` are
  gone (never refused, so never asked).
- **Named roles** (D): a tile's and a plot's `roles: name → (policy, members)` replace `builders`
  and `builder_policy`. A player has what everyone is given there (`visitor_policy`) and what each
  of their roles gives, joined (the larger of each: `RolePolicy::join`). Leave among another's
  things (`has_leave`) is being given any role in their land. At most 16 roles, 256 players each.
- **Changing the rule is the owner's alone** (C): `Action::Rule { land, change }` (`live::rights`),
  `land` a tile or a plot, `change` what everyone is given (`Visitors`: a public tile is
  `RolePolicy::builder`), a role named, given anew or taken away (`Role`), or a player given a role
  or no longer (`Member`). Only an owner of that land may; a tile's owner does not rule a plot in it
  (the plot's owner does). Not undone as a change of the world's: it is set again. In the window
  (`play/src/beside.rs`): `7` gives whom one looks at the tile's `builder` role (naming it if it is
  not) or takes it back; `Shift+7` opens the tile to everyone or closes it again.
- **The world caps every tile**: the rule book's `cap` (saved as `cap <policy>`) is the most any
  tile or plot gives anyone, its owners too; an owner is refused giving more.
- **Locks**: `PlacedElement::locked`, set by its owner alone (`Action::Lock`, `6` in the window).
  Locked, no one else grabs, carries, cuts, shoves, carves, takes away, paddles or works its
  controls, on any tile, the land's owner neither; whom a granted kind joins to it may, as its owner
  may (phase O). Its pieces, cut by its owner, are locked as it was. Seats are still the floor:
  others sit in a locked boat, and do not row it.
- **Save format `plateau-world 3`** (one contract: bumped, not read alongside): `policy <gx> <gz>
  owners <list> visitor <policy> border <m> spawn <m>` and `plot <id> <name> lo … hi … owners
  <list> visitor <policy|none>`, each followed by ` role <name> <policy> <members>` for each role; a
  policy is `sculpt,place,water,cut` (sizes or `none`; `own` or `any`); `cap <policy>`; an element's
  ` locked`. The kept saves (`engine/tests/corpus`, `inspect/showcase`, the oak door's) rewritten,
  their builders given a `builder` role of what builders had.
- Left of V: `WorldMode` per tile (the owner's to set, C); the land's owner taking away others'
  things after notice (C, and the one thing above a lock); a course's clear volume above a lock;
  courses kept passable on claimed land; making a tile (border, quota, lapse); co-owners added in
  play. The first, second, fourth and fifth are done in the next section.

### V: the land's owner, notice, and making a tile (2026-12-14)

Mode per tile, sending another's thing back after notice, courses passable everywhere, and claiming
wilderness; tested by `engine/tests/land.rs`.

- **Mode per tile**: `AreaPolicy::mode` (`None`: the world's), set by its owner alone
  (`RuleChange::Mode`, on a tile, not a plot). It holds for its owners and whom they give a role
  there (`AreaPolicy::mode_for`), and only for what lies wholly in that tile (`World::mode_at`): a
  stroke across its edge, and a visitor, build as the world does. A stroke records the mode it was
  made in (`Edit::mode`), so its replay does not depend on the rule. In the window `U` sets the
  tile's mode where one stands on a tile of one's own, else the world's (`Shift+U` always the
  world's); the tool follows the mode where one stands (`World::tool_where`), and the HUD says
  "on this tile" when it is not the world's. Saved as ` mode <name>` in the tile's `policy` record.
- **Notice, then sent back** (C): no one takes away another's thing outright (`Remove` is refused,
  the land's owner too, unless a granted kind joins them to it). The land's owner (a tile's, or a
  plot's) gives notice on it (`Action::Notice`, `6` aimed at it; `Shift+6` takes it back); it runs
  **10 minutes of the world's clock** (decided 2026-12-14; the rule book's `notice-for <s>` sets
  another), and runs only while the world is played. Once run out, `Action::SendBack` (`6` again)
  takes it away as it was and keeps it aside for its owner (`World::returned_to`), never destroyed;
  not while it is carried, paddled, sat in, or another's thing rests on it, nor once it is no longer
  on the actor's land. Its owner puts it down again (`Action::PutBack`, `8`) where placing it would
  be allowed; both are undone and redone as any change. Notices on one's things, one's own notices
  and what was sent back are shown in the HUD. This is the one thing above a lock.
- **Courses passable everywhere**: a river's channel, a path's and a road's clear volume are kept
  on every tile, owned or not, played alone or not: nothing is placed, dropped or left in them, and
  no stroke adds ground into them (`stroke_blocks_route`; water and carving may). Landforms (SDF
  elements) placed into a course are not yet checked.
- **Making a tile** (decided 2026-12-14: claimed as it stands): `Action::Claim { tile }` (`9`, on
  the tile one stands on) makes one of the world's tiles, or wild land within its landscape, the
  actor's as it is: no one's yet, joined to land made or claimed (four sides), within their quota
  (`claims <n>`, 4 unless set). What others placed on it stays theirs; its new owner sends it back
  after notice. `Action::Unclaim` (`Shift+9`) gives it back; with no owner left it is the wilderness
  again, its roles and mode with it. Where the rule book sets `lapse <s>`, a claimed tile not built
  on (a change made standing on it, by an owner or role holder) for that long goes back to the
  wilderness; off unless set. Giving a claimed tile an area module is left for later (it changes
  the atlas while played).
- **Kept**: notices, what was sent back and when each tile lapses are part of the world's state
  (`live::Keeping`, R3's `State`) and of its save, by the time left: `notice <id> <by> <left>`,
  `returned <player> element …`, `lapse-left <gx> <gz> <left>`. Still `plateau-world 4` (not yet
  merged when these were added).
- Left of V: a course's clear volume above a lock; landforms placed into a course; water changes and
  shoves into courses; claiming in world mode costing something; co-owners added in play; giving a
  claimed tile an area module. All but the last are done in the next section.

### V finished: routes above locks, crossings, co-owners, quotas grown by play (2026-12-14)

The rest of V's list; tested by `engine/tests/land.rs` (ten tests in all). The route rules moved
to `live::routes`.

- **Landforms are asked as things are**: a landform placed (an SDF element: a hill) is sampled
  alone, as it would stand, at the points of its box in a route's clear volume; ground of its own
  there (not its water) refuses it, on every tile.
- **Craft are not in a river's way**: a thing that moves as a body (parts), is worked from aboard
  (controls), or floats (not rooted, of a material lighter than water) is placed, dropped and left
  in a river's channel: a boat, a raft, a log. A tree, a stone pillar, a hill are refused there.
- **Shoves**: a shove that would leave a thing in a route's clear volume puts it, and what rides
  it, back where they were and is refused; one in a route already may be shoved about, or out.
- **Water changes**: water only fills (a carve joined to water fills to its level; water is never
  drained), so no water change puts dry ground or a solid in a route: nothing to refuse.
- **Above a lock** (`Action::Clear`, `6` aimed at it): what stands in a route all the same (it
  fell there, was there before, was carried by water) anyone moves to the nearest place beside it
  where it stands in none: out from the route's middle, either side, on the ground there. Locked
  or not, anyone's; refused while carried, paddled or sat in. Not a change of anyone's to undo.
- **A crossing in the wilderness is everyone's** (`World::common_crossing`): a thing whose box
  reaches past a river's channel on both banks and above its water, standing in the wilderness, is
  not taken up, cut, shoved, carved, taken away or undone by anyone, its placer too; it counts
  against its placer's quota still. On claimed land a crossing is the land's, as anything there:
  its owner may replace it.
- **Taking back keeps** (`Shift+Z`): what another placed in one's land, taken back, is kept aside
  for them (`returned_to`), as a thing sent back is, and put down again with `8`. Only a placement
  is kept; an edit taken back is undone.
- **Co-owners** (`RuleChange::Owner { who, may }`, `9` looking at someone on a tile of one's own):
  an owner makes another an owner beside them (at most 16; one made owner holds no role there as
  well). No owner puts out another: each gives up their own share (`Shift+9`), and the last owner
  gives the land back instead.
- **Quotas grow with play**: the rule book's `wild <n>` (things in the wilderness, 32 unless set;
  was `WILD_QUOTA`) and `claims <n>` grow by a quarter of `wild` and one tile for each `grow
  <seconds>` a player has played (in the world while its clock runs as an action, `Action::Tick`,
  as a shared world's does: a window's own frames are not logged, so they do not count); off unless
  set. Time played is kept in `State` and the save (`played <player> <seconds>`). `machines.rs`
  recorded again: its logs are the same line for line, its state hashes now hold time played
  (with the count switched off, the old hashes held).
- **A claim may cost** (`claim-cost <material> <kg>`): in world mode, where material is counted,
  claiming takes that much from the claimer's pack, and is refused without it.
- **A person is slowed near a tiny** (`play/src/figure.rs`, `pace_near_tiny`): within six of their
  heights of a player smaller than a quarter of them, a person goes at down to 0.3 of their pace
  and does not run (a window's own: the session refuses no one for going slower).
- **Decided**: placed trees do not grow (not now; a parameter grown by the clock later, I). Raw
  wilderness is claimed as it is (above).
- Not in V: a tiny seeing a person in more detail (characters drawn finer the smaller the viewer:
  rendering, W); giving a claimed tile an area module (it changes the atlas while played: with
  canals, after V); piers between which a boat passes (a bridge is placed as a craft today).

### W. Changing size, and the tiny's world (one and a half weeks)

- **Made first, then shown**: when a size change is asked, every chunk of the size it goes to is
  made before it begins (a short gathering is enough), and the two are faded once; today they are
  swapped in level by level while it changes.
- **Morphed, not swapped**: each vertex goes from where the coarser level has it to where the
  finer has it, so the surface changes shape and does not jump.
- **The camera bridges it**: a dolly zoom, and a depth of field that grows as one shrinks (shallow
  focus reads as small), with fog between the two sets.
- **Grass the tiny meets**: near a tiny, blades are drawn in 3D and bend from its body (in the
  shader); the stems near it are solid to it (still placed by seed and place, so the same on every
  machine); later the tiny climbs them.
- **Small things in three dimensions**: thicker blades, translucent; pebbles and grains as stones
  the tiny stands on and walks round.
- **The tiny's physics**: air holds it back (a tiny falls gently); it climbs what is rough, as an
  insect does.

**Done when** shrinking and growing in the garden shows no chunk swapped while it changes (seen in
the window's frames, as the vehicles tour measured), and a tiny walking on the lawn is held back by
stems and bends the blades it passes.

### W, begun: a size made first, then shown; blades bowed (2026-12-14)

The first of W's list, in the window (`play/`); measured by the size tour (`--size-tour <folder>`,
`play/src/main.rs`): shrinking and growing at the garden's crack, in the meadow and south of the
pond, each change's line in `tour.txt` saying how long it waited, how many chunks it made first,
and in how many frames chunks were swapped from asking until the stop was measured, with a picture
halfway through it.

- **A chunk is kept for the viewer it is shaded for** (`chunks.rs`, `Slot`: its key and the
  viewer's finest level). Before, a change of the viewer's finest level made every chunk kept stale
  and made again, so a change from the person to the tiny, through ten levels, made the world again
  ten times, each shown as it came. Now the two sizes' chunks are kept side by side, and when the
  level changes those of the new viewer are shown in place of the others, all in one cross-fade.
- **Gathered first**: a size asked for (`1`, `2`, `Q`, `E`) waits until every chunk of it about
  where the eye will be is made (`Player::gathering`, `Chunks::gathered`), at most 2.5 s
  (`GATHER_AT_MOST`; the rest then come as they are made). The HUD says "about to shrink to …".
- **One set while it changes** (`Player::seen`, `held`): while the body changes, the chunks shown
  are the smaller size's, about the eye where it was at that size when it began: shrinking, the
  tiny's from the first frame; growing, the tiny's until the last, then the person's. (Following the
  body, the tiny's chunks went with it as it was moved growing out of the crack, and were swapped
  in fifteen frames.)
- Measured (GTX 1650, on mains), before and after:

  | Stop | Before: frames with swaps (chunks), while changing | After | Waited first |
  |---|---|---|---|
  | person shrinking at the crack | 14 (751), 5 | 1 (469), 1 | 1.7 s, 1296 chunks |
  | tiny growing at the crack | 12 (378), 10 | 2 (198), 1 | none: kept |
  | person shrinking in the meadow | 17 (599), 5 | 1 (375), 1 | 0.8 s, 1264 chunks |
  | tiny growing in the meadow | 8 (334), 7 | 1 (129), 0 | none: kept |
  | person shrinking south of the pond | 17 (676), 5 | 1 (442), 1 | 0.85 s, 1236 chunks |

  Before, most of a shrink's swaps came after it ended: the tiny's world was still being made. The
  crack's second frame after is three chunks, swapped with none made; not yet found.
- **Blades bow away from bodies** (`surface.wesl`, `surface_prepass.wesl`, `bent`): the surface
  material has its own vertex stages now (Bevy's, without morphs and skins). A scattered thing's
  vertex carries its height above its foot as its colour's alpha, below nought (`chunks.rs`; the
  ground's is 1, and the material is opaque, so nothing else reads it); within the body's width
  (`body::RADIUS`) of a body's feet it is tipped about its foot by 1.3 radians, less out to two and
  a half widths, and only where its foot is about the body's feet. The bodies are the viewer's own
  and the three nearest others' (`Materials::sync_pushers`, `surface::PUSHERS`). The prepass bows
  them alike: SSAO asks for a depth prepass, and where the two differed the blade was cut out of the
  depth and the sky showed through it (found trying a wider reach in one of the two). The tiny
  touches few blades on the meadow (they stand a centimetre or two apart, and none within 1.2 cm of
  where the tour stands it); with the reach made four times wider to see it, the blades about it
  lean away and their shadows with them. The size tour's last two stops: the tiny standing and
  walking there, seen from behind with `--behind`.
- Not yet: the wait itself (shrinking waits 0.8 to 1.7 s; keeping the other size's chunks made
  while walking would end it, for twice the chunk work); the rest of W: morphing, the camera, stems
  solid to the tiny (the engine's, so replays and other machines agree), small things in three
  dimensions, the tiny's physics.

### X. A catalog of what was made (two weeks; the shared catalog after R5)

Added 2026-12-05. What an agent makes (an object, a base character, a tool, a surface material, a
feature) is kept, found again and used again, not made anew each time it is wanted; making the
oak door took 605 s.

**Today**

- Elements Claude made are folders (`made/elements/<name>/`: `element.rs`, `element.wasm`,
  `log.md` with the prompt, `rounds/`, `pictures/`); characters likewise (`made/characters/<name>/`,
  with `look.png`); the carried ones are `elements/modules/*.wasm`.
- The palette (`Tab`, `play/src/place.rs`) lists those folders by path; nothing finds a thing by
  what it is, what it fits, or who made it.
- Saves already name each module with its SHA-256 (`ElementCatalog`, `CharacterCatalog`,
  `expect_hashes`), but load it by path: a moved or renamed folder breaks a save.
- Tools are a fixed enum (`Tool`: `All`, `Saw`, `Pickaxe`, `Shovel`, `Hands`) and surface materials
  another (`Material`, eleven); neither can be made by an agent.
- `plateau make` asks Claude from nothing each time; it does not look first for what was made.

**An entry**

- **Named by its hash**: the module's SHA-256 is the entry; the path is only where it is kept.
  The source (`.rs`) is kept beside the module, so it can be read, changed and built again.
- **A manifest**, written by `plateau make` and checked against the module:
  - kind (object, character, tool, material, feature, area), name, a sentence describing it, tags;
  - the prompt it was made from, the agent and model, the rounds, when, who asked;
  - the laws it keeps (`plateau check`, run again when it enters);
  - its parameters (phase I's `params()`): names, ranges, defaults, what each means;
  - what it offers (seats, controls, grips: `Affordances`), the sizes it was made for, its
    materials, its mass and bounds;
  - pictures, at the sizes it was made for;
  - **lineage**: new, a variant of, or a fix of another entry (its hash).
- An entry never changes: a fix is a new entry with `fix of` set. A save keeps the exact entry it
  was made with; a newer fix is offered, not forced (as `ModuleCheck::AcceptChanged` today).

**The kinds**

- **Objects**: elements as now.
- **Base characters**: character modules; a player's own character starts from one, by its
  parameters or as a variant, and keeps its lineage.
- **Tools as data**: a tool is an element held by its grip (U), and a rule the engine clamps: which
  materials it cuts, carves or adds, the brush's shape and largest size, at which sizes it may be
  used, how fast. The five tools today become the first five entries; `Tool` becomes a table the
  rule book can name entries of.
- **Surface materials as data**: a material is one of the engine's material bases (the eleven
  today: earth, stone, wood, leaf, liquid, cloud, …) whose physics the engine knows, with
  properties within clamped ranges (density, friction, hardness, which tools work it) and its look
  (colour, roughness, U's small procedural images). A world saves its table of materials (number to
  entry hash), so a material's number stays the same on every machine and a log replays bit for
  bit. An area still answers with a material's number, from the world's table.
- **Features and areas**: S's lake, river and hill, and whole areas, kept the same way.

**Using it**

- **In the window**: the palette becomes the catalog: search by name, tag and kind; filtered to
  what fits (the player's size, the site, by parameters); pictures; recently used first.
- **In `plateau make`**: the catalog is searched first, and the agent is given the closest
  entries. It answers with one of three: use one as it is with parameters; make a variant from its
  source; or make a new one. The guides (`make/GUIDE.md`, `ELEMENT_GUIDE.md`,
  `CHARACTER_GUIDE.md`) gain a step: look in the catalog first.
- **Saves load by hash** from the catalog, so a moved folder no longer matters; a save whose entry
  is missing says which (name and hash), not a path.
- **What is used**: how often an entry is placed and kept is counted, to rank the search later.

**Kept and shared**

- **Locally**: `catalog/<sha256>/` (module, source, manifest, pictures), with an index for the
  search (SQLite, as K's inspector uses). The made folders and carried modules are imported once,
  their `log.md` as the manifest's start.
- **Shared** (after R5): the server keeps a catalog; a world's save pulls what it lacks by hash and
  checks the hash, and every entry runs in the same sandbox, so sharing needs no trust beyond it.
  This is the gallery R names (decided 2026-12-06): an entry enters it after the checks
  (`plateau check` / `check-element` / `check-character` on the server) and then the game
  admin's approval (the admin approves only what passed the checks, and also takes an entry
  down: Risks); once in, anyone may place it wherever they may place, the wilderness too. A
  module not in the gallery is loaded only by a tile's owner, on their own tile (to try what
  they just made). A world's rule book may name which entries, kinds or tags are allowed in it.

**Done when** the carried elements, the oak door and the badger are in the catalog with manifests
and pictures; a save loads after its folders are renamed; the palette finds the lantern by "light";
asking `plateau make` for "a wooden door for a round opening" offers the oak door with parameters
instead of a new run; and an agent makes a new material (ice: slippery, light) and a new tool (a
small chisel that carves only stone, at the tiny's size), both enter the catalog, are used in a
world, and its log replays bit for bit.

### Z. An island to claim: a demo (one to one and a half weeks; after T and V)

Added 2026-12-15, asked for as a demo: players come to a predefined island surrounded by sea, with
rivers, lakes and forests on it, and claim it tile by tile (64 × 64 m, V's `9`). Most of it is
there: T's landscape (rivers, lakes, ways, bridges, the sea, drawn kilometres out), wilderness made
of `areas/ground` on it, and V's claiming (joined to land made or claimed, a quota, kept across
restarts, lapse, cost, roles, modes, co-owners). Played today on the mainland (README, the
garden on `landscapes/seed-1-reach-64.landscape` with `--landscape`). Three things are missing:

- **An island.** The landscape has one shape (`landscape::shape`: mountains north, a coast south).
  A second, chosen when it is made (`plateau landscape --shape island`): land rising out of the sea
  on every side, a peak or ridge inland, its rivers running out to every shore, the first tiles on
  a plain near the middle. The shape is kept in the landscape's file and its hash, so its format
  goes up a version (`plateau-landscape 5`) and the kept landscapes and saves that name one are made
  again (one contract). One island made and kept in `landscapes/` for the demo, so it always starts
  the same.
- **Forests.** Wilderness is grass and daisies only; trees are elements (`elements/tree`), placed one
  by one. The landscape gains woods as cover (by height, wetness and distance from water and ways,
  thinned at the edges), and a wild tile's trees are chosen from it and the world's seed, so two
  servers with one seed grow the same forest. Trees are cuttable, carriable things (the Scene layer,
  AGENTS.md), but hundreds to a tile cannot each be an element in the graph: a forest's trees are
  drawn from the landscape until one is touched (cut, carried, built against), and only then made a
  placed element, as a tile is kept only once it is changed. A tile claimed keeps its trees.
- **A map of who owns what.** Today a tile's owner is read only standing on it (the HUD). A map
  (`M`): the landscape from above (as `Landscape::picture`), the tiles made, claimed (each owner's
  shirt colour) and wild, where the players are, and which tiles one may claim from here (joined,
  within the quota).

**Done when** two players come to the island from its shore, walk through a forest to a river,
each claim tiles joined to the first (the map showing them in their colours), one cuts a tree on
their tile and builds with it, and after the server is stopped and started again the claims, the
cut tree and the untouched forest are as they were.

### Z, begun: the island (2026-12-16)

- **A landscape's shape** (`landscape::Shape`, `Spec::shape`): `mainland` as before, or `island`
  (`plateau landscape --shape island`). The island (`landscape::island`): the mainland's low rise
  and plain about the middle, where the first tiles are made; the land falling gently outward to
  every shore; hills; a peak with worn ridges about 650 m off the middle (which way, by the seed);
  a coast about 1.5 km out, wandering in headlands, bays and coves; the sea floor falling away past
  it, and the sea out past the landscape's edges. Its rivers run off the peak and the plain to
  every shore. Its roads go from the middle toward the peak and to the shore four ways (its edges
  are sea, where the mainland's ran to them).
- **The demo's island**: seed 1, reach 32 (4 km square): 3 km across, up to 239 m, 20 rivers,
  11 lakes, 5 roads and 6 paths, 2 bridges (`landscapes/island-seed-1-reach-32.png`). Made again
  from its spec whenever it is missing, so it always starts the same.
- **One contract**: the shape is in the landscape's file and its hash (`plateau-landscape 5`, a
  byte after `reach`) and in a save's `landscape` record (` shape <name>` before ` wild`), so the
  save format is `plateau-world 4`: every kept save rewritten, `machines.rs` recorded again (its
  logs the same line for line; its state hashes hold the save's text, and so its version), the
  landscapes it keeps by hash now with their shape, the island among them.
- Not yet: playing on it in the window and on a server; forests; the map.

### Z reviewed (2026-12-16): tiles, free sculpting, and a tiny's home in a person's wall

Asked with Z: are the building blocks and the 64 m tiles used well, is free digging and sculpting
a good idea in a shared world, and how does a tiny make a home in a wall a person built?

**What a 64 m tile does today** (five jobs at once):

1. the extent of one area module (`areas/garden`, or `areas/ground` on the landscape);
2. what is claimed and owned (V: `Claim`, quotas, lapse, roles, mode);
3. where joins are judged (`meets_the_landscape`, the border guard);
4. what is made and let go (`atlas::Wild`, chunks);
5. later, what a server holds (R, "at scale": servers by tiles).

Jobs 2 to 5 fit it well: 64 m is a person's unit (a garden, a farmstead), and claims, joins and
servers keep cost per tile. Job 1 no longer does: on the island every tile is `areas/ground` on
the landscape, and "giving a claimed tile an area module" is still open because it changes the
atlas while played. **Decision proposed: a tile has no module of its own in a shared world.** A
tile is the landscape, the ground made on it, and the owned things laid on it (features, elements,
edits). Hand-made area modules (the garden) stay for curated places, set by the world's owner, not
claimed. For the tiny, a 64 m tile is 6.4 km of its own size: the tiny's unit is the plot, not the
tile.

**What free sculpting costs in a shared world**:

- **It is the one verb V barely governs.** Everything V built (locks, notice and sending back,
  what rests on what, routes, crossings, quotas, keeping) is about things with an owner and a box.
  A stroke is anonymous: it can only be undone or taken back, not locked, moved, resized, lent or
  sent back.
- **Its cost follows history.** Every stroke stays in the edit log, every client replays it, and a
  tiny's strokes are a hundred times finer than a person's (bricks at 2 cm). That breaks "cost
  follows what an action touches" (J) and "hundreds of players" (R).
- **The scales fight.** One person-sized stroke is a million tiny-sized volumes; `Edit::spare`,
  masked carves, reserves shown, and leave asked up the support graph exist only to fence it in.
- **It marks the land.** Scars and blobs show far (Y draws far); a tile's edge is guarded but its
  look is not.

**Proposed: the land is shaped by pieces, not strokes** (world mode):

- **Features are the verbs**: parametric elements that add or open (S's hill, lake and river
  already; with them a terrace, a cutting, an embankment, a cave, a cellar, a tunnel, a ditch, a
  burrow). Each is one record with an owner and a box, so V's rules hold for it as they hold for
  anything; it is placed, resized by its parameters, locked, lent, sent back, and taken away to
  the bit (S showed a lake removed leaves the ground the same to the bit). Its cost is its box.
- **The brush stays, bounded**: free in workshop mode on one's own tile, as now; in world mode only
  inside one's own feature or plot (to finish the inside of one's burrow), within a stroke budget
  per plot. The wilderness stays "add, never take away".
- **Digging still yields material** (H's economy): a feature that opens pays out its volume, one
  that adds takes it.

**A tiny's home in a person's wall**:

1. **The person builds the wall**: a placed element, an SDF piece (a dry-stone wall, an earth bank)
   thick enough to live in (40 cm is 24 of the tiny's heights).
2. **The wall's owner offers lodgings**: a plot held by the element, in its own frame, so it moves
   with the wall; given to a named tiny (a role) or to any tiny (`RolePolicy::tiny_visitor`).
   Optionally the wall is made with **nooks**: places on its face offered for a door, as seats and
   grips are offered (`Affordances`), so the person chooses where tinies may live.
3. **The tiny places a burrow**: an element that opens (a mouth, a passage, one to three rooms, by
   its parameters), fitted to the wall's face as the hobbit door fits an opening; the round door
   then fits the burrow's mouth. The engine holds it to its host: it opens only the wall's solid,
   stays inside the lodging, and leaves a shell of the wall on every side (it never breaks through
   the far face or the top).
4. **The tiny furnishes it** with tiny elements, and may shape the inside with a tiny brush,
   clipped to the burrow.
5. **The rules already there hold**: the wall is not carried, cut or shoved while the tiny's home
   rests in it, without their leave (`World::others_rest_on`); its owner gives notice, and the
   burrow goes back to the tiny's pack, the wall whole again; carried with leave, the home goes
   with it.

New in the engine for it: a plot held by an element (in its frame); the inset rule (an opening
that opens only its host, with a shell); a burrow element; nooks offered (optional). To check
first: an opening applied to a Scene element (not an SDF one) needs it applied in the element's
own frame, as `el-sdf` strokes are.

### Decided 2026-12-05: the graph with many players, and Relate

With many players the world graph grows (every placed thing, player, relation, what rests on
what, who owns what), and the questions asked of it grow more than it does. Asked whether an
in-memory graph database should hold it: **Relate** (Neo4j Labs; Rust; an embedded, in-memory
property graph with Cypher queries, a WASM build for browsers, a write-ahead log and Parquet
checkpoints; Apache-2.0).

- **The world's truth stays the engine's typed graph** (`engine/src/graph.rs`). Every replica
  computes it bit for bit from the ordered log (R); it is saved and hashed with the world, and its
  every change goes through `World::apply`. Relate states no guarantee of order or of the same
  result on every machine, its stored form is not part of a save's hash, and it allows one writer a
  process: it cannot be the state replicas agree on, nor need it be.
- **Size is not the hard part**: a million relations are a few hundred megabytes in the engine's
  maps. What grows is asking (what rests on this, what did this player build, what may this
  player touch here). In the engine: indexes by tile, kind and owner, each action asking only about
  what it touches (bounded cost), and later the graph split by tile as R's servers are. (Asked
  again 2026-12-12, below: the indexes were not there yet.)
- **Relate beside it, for asking**: fed from the log in its order (each `Logged` action's changes
  to the graph written as Cypher), read-only to everything else:
  - the inspector (K) queries it in Cypher instead of SQLite, in the browser through its WASM;
  - the server (R5) keeps one for questions across worlds and players: everything a player built,
    which worlds use a catalog entry (X), what a removed entry would break, moderation;
  - the window may ask it the player's own questions (where did I leave the cart, what of mine is
    in this tile).
- **A spike first** (two days, before K's storage is built): replay a long log of heavy play into
  Relate; measure what each action costs to write and what the common questions cost to answer,
  against the engine's own indexes. If it is fast and the same for the same log on two machines,
  whether it could hold more is asked again then.

### Decided 2026-12-12: the graph asks only about what an action touches; Relate asked again

Asked again, with hundreds of players as the aim (R, "Later, at scale"), and the worry that a
graph's questions grow faster than the graph.

**What the graph cost** (as it stood at `6c1b577`): nothing in it is exponential. Every walk keeps
what it has seen, so a node is visited once; only listing every path would blow up, and nothing
does. But it had no index: a relation was found by `(kind, from)` alone, and some thirty places
(`from_node` and `to_node` among them) went through every relation in the world to answer about
one node. So the cost was the whole world's, at each question:

| Where | Cost | Why |
|---|---|---|
| `to_node`, `declared_of`, and scans of `relations()` in `live/` | every relation, a question | no index by `to`, nor by node |
| `World::grounded` (`live/falls.rs`) | loose elements × holding relations × rounds, over the whole world, at each settle | asked for everything, not for what lost its support; a stack in a bad order takes one round a level |
| `Graph::admits`, an acyclic kind | nodes × relations | each step of the walk read every relation |
| `World::restore` | the whole graph copied | `graph.clone()` for every guess of R3 |

None of it is exponential; all of it grows with what was ever built anywhere, which bounded cost
(J) forbids, and which servers by tile cannot have: a tile must answer about itself.

**Relate again** (released by Neo4j Labs in November 2026, experimental, made first as memory for
AI agents): **not in the engine, nor for its questions**. Its Cypher makes the one exponential
question easy to ask (`-[:RESTS_ON*]->`, every path); "what rests on 7" through a planned query is
far slower than an index read, every time things settle; the 2026-12-05 reasons stand (no order
promised, not in the save's hash, one writer). And a copy of it for each guess costs no less. It
stays where 2026-12-05 put it, fed from the log and read only: the inspector, the server's
questions across worlds and players, a player's own questions. Its spike gains two conditions:
every query bounded (paths of a fixed most length, a time limit), and SQLite's recursive queries
measured beside it.

**The work, in the engine** (each keeps the world bit for bit as it was: the same answers in the
same order, so `engine/tests/machines.rs` needs no new record):

1. **Indexes**: beside `(kind, from, to)`, the graph keeps `(from, kind, to)` and
   `(to, kind, from)`, made by the same `add` and `remove`, and a count of declared relations. Each
   question names its node and reads its range; the scans of `relations()` in `live/` go.
   *Done when* no question about one node reads a relation that does not end on it (a test counts
   what a question reads in a graph of 10 000 relations), and the tests and `machines.rs` pass
   unchanged. **Done 2026-12-12**: `Graph::out_of`, `into_node`, `touching`, `of_kind`,
   `of_kinds` and `get`; `from_node` and `to_node` read their range; `graph::tests` asks each
   question of the indexes and of every relation in turn, and counts what it reads (a node's
   support: at most 2 of 11 000; put back to a scan, 11 214). `World::find` halves `placed`, which
   was kept in order of id already, instead of reading it through.
2. **Support asked where it was lost**: `grounded` is asked only of what rests, through any number
   of levels, on what changed, and stops at what still reaches the ground some other way. *Done
   when* a settle in a world of 2 000 elements reads only the stack it shook, and a tall stack
   placed top first settles in one pass. **Half done 2026-12-12**: `grounded` spreads up once from
   what stands of itself (`into_node`), so it reads each element and relation once, in one pass
   however tall the stack, and answers as the rounds did (`support.rs`,
   `what_reaches_the_ground_is_found_as_it_was_round_by_round`). It still asks the whole world:
   a settle moves every loose element nothing holds up, anywhere, and asking only the shaken
   stack changes that, so it waits for a record of `machines.rs` made on purpose.

**Measured after 1 and 2** (four bots, 40 s, a server on the same machine): the slowest frame
still grows to about 2.1 s, in all four at once, as before. The graph was not what made them
wait. Profiled (2026-12-12, `PLATEAU_SPANS=1 plateau-bot …`, `net/src/spans.rs`), one bot's 40 s:

| Span | Time | |
|---|---|---|
| `step_vehicle` (all within it) | 11.5 s | 93% of what applying lines cost; 30 `solid_distances` a tick |
| `solid_distances` (its own) | 10.7 s | 59 000 asked; 0.09 ms each early, 0.4 ms late |
| `spawn_placed` | 3.2 s | a body of parts placed is stepped until it sleeps, at once: up to 1.1 s in one frame |
| `guess` | 2.3 s | one's own driving stepped again after each line that put it back |
| `state`, `restore`, `hash` | 25 ms | the copies and hashes of a guess: nothing yet |

So what made every replica wait together is **bodies of parts stepped on every replica**: each
vehicle anyone drives or places, wherever it is. A distance asked grows dearer as more is built
where it drives (each placed solid's mesh field asked at every point near it; all four bots
build about one spot), and a vehicle placed settles in one frame. The graph, the copies and the
hashes matter only at sizes these worlds do not have yet. What follows from it (not yet done):

- **Placing settles a little a frame**: `settle_vehicle` within a budget, the rest at the next
  ticks, as falls already are (`SETTLE_BUDGET`). **Done 2026-12-12**: `SETTLE_AT_ONCE` (a tenth of
  `DRIVE_BUDGET`, 24 000 points; a settle asked 50 000 to 75 000, and up to 400 000 when it never
  slept in its 360 ticks), then awake for the clock's drives. Four bots again: the slowest frame
  76 to 113 ms, where it was 0.4 to 2.1 s; a bot's own driving stepped again 0.3 s, where it was
  2.3 s (a guessed place no longer settled 360 ticks each time). What stays is the stepping itself:
  a third of each bot's time, on every replica. A body placed now settles before one's eyes, and
  rests on whoever stands under it (the plane's test stood its player under the tail).
  `machines.rs`'s movers recorded again.
- **Asking fewer and cheaper distances**: a vehicle's points asked against what is near each, not
  every solid near all of them; the base area kept in bricks after all where bodies of parts go
  (J measured it for drawing only); one's own driving not stepped again when a line only walks.
  **First part done 2026-12-12**: a body's step asks what is solid exactly only as far as an
  answer is read (`far`: four times its way in the step, or twice its widest wheel, not its whole
  span); beyond, every answer comes to the same, and `machines.rs`'s movers replay unchanged.
  Measured by span inside `solid_distances`, four bots, 40 s: placed solids' exact distances
  17.4 s → 2.9 s (the lookups and the search for what is near cost nothing: 41 and 12 ms), a
  body's step 3.9 → 2.8 ms, applying lines 36.6 → 25.5 s. What is left is the terrain: the base
  area's module asked at every point, every step (`dry_terrain`, 8.3 s, 70 µs a step's points),
  which bricks would answer; and one's own driving stepped again, now 1 s.
  **Bricks tried, not kept (2026-12-12).** A far-field cache: the area asked at the corners of a
  grid of a sixteenth of the body's size, a point spared where its corner's distance less the way
  to it is past `far`. A third of the points were spared, and no time: replaying one four-bot
  session (`plateau-replay`, next) took 5.9 s with it and without it. It was also unsound. An
  area promises only never to answer *longer* than the truth (`never_too_long`), and nothing about
  how its answers change from point to point. So a corner shows the truth is far, not that the
  area says so at the point. A spared point could read `far` on a replica that had cached the
  corner, and nearer on one that had not (one joined later, or rolled back): two replicas, two
  outcomes. A cache physics reads must give what asking gives, or be what physics always reads (a
  field interpolated from bricks, the same on every replica whatever it has cached). The second
  changes what a body feels: a wheel's contact is a gradient over a quarter of its radius, finer
  than a brick's cell at a sixteenth of a car. It is a choice of its own, not taken here.
  Kept from it: past `far` every answer is `far` (`solid_distances_marked`'s `beyond`), and a
  step's answers are asked out to the whole step's way, as they are read again as the next round's
  room (they were asked for the round's way and read for longer, so what was past `far` was
  read: capping it alone changed the movers). Replays unchanged.
  **Measured by replay, not by bots**: four bots and a server on one laptop share four cores, and a
  run differs from the next by a third. `plateau-replay <save> <log>` applies a server's `--log`
  onto the save it began from (copied before the server wrote over it), with `PLATEAU_SPANS`. The
  session (3,235 lines, 40 s of four bots): 5.9 s, of which `step_vehicle` 5.3 s. Asking the river
  one bot placed is 2.5 s (17,074 asks, 150 µs each: its module asked twice a point, for what it is
  and what it opens; its bounds, 62 × 42 m, hold every car). The area is 1.4 s, placed meshes 0.6 s.
  So what is solid where bodies go is dear because of what the SDF layer has *there* (an
  element's module is dearer than the area's), not the area alone. Next, in order of what it buys:
  by tile (below); the cars' points asked against what is near each point, not the batch's
  bounds; an element's module asked once a point for both answers.
  **Against the laptop (2026-12-13)**: four bots here, the server on the Lenovo, 60 s. All four
  agreed with it to the end (another CPU). The slowest frames were 0.6–0.7 s again, nearly all of it
  placed meshes: the Lenovo's save keeps all that every session built. Each mesh ask cost 4.5 times
  what it did in a fresh world.
  **A crowded world, replayed** (two sessions of four bots, the second logged from the first's
  save: 31 placed, among them 4 lakes and a river, 14 bodies of parts; 1,379 lines). All of the
  following are exact: every line comes out as logged, and the movers replay unchanged.

  | Step | Replayed |
  |---|---|
  | As it was | 52 s (`entry_distances` 28 s, `placed_meshes` 16 s) |
  | A point already in something asks a mesh only how deep it is in it (it asked every mesh about it with no bound, triangle by triangle: 56% of mesh asks were such points, 99.9% of them outside the mesh's box) | 35.6 s (meshes 2.3 s) |
  | Over an empty region (`Region::empty`, an element asked alone) what an element opens is not asked: it opens nothing there | 31.5 s |
  | An element's module instance kept from one ask to the next (`ElementInstances`; made afresh, 14 µs an ask, 510 000 asks) | **16.6 s** (elements 6.1 s) |

  The same was in falling (`falls.rs`, a mesh asked with no bound). An instance is kept by its
  module too, not only its seed and params: an id is given again after a guess is put back.
  What is left: the elements 6.1 s, the area 3.9 s, meshes 2.2 s, a body's own step 2.2 s.
  Points against what is near each point would spare only 4% of the elements' points here (the
  lakes' bounds hold the cars).
  **Against the laptop again** (the same four bots, 60 s, its save fuller still: twice the element
  asks), all four agreeing to the end:

  | | Before (`7db3660`) | After (`17b21c6`) |
  |---|---|---|
  | The slowest frame in play | 590–690 ms | 107–203 ms, once 407 ms |
  | Frames over 250 ms, four bots | 17 | 7 (3 of them coming in: 125 steps caught up at once) |
  | A body's step | 6.8 ms | 3.1 ms |
  | A mesh ask / an element ask | 193 / 78 µs | 59 / 26 µs |
  | Lines a bot got through | ~2,400 | ~3,800 |

  What is slowest now is what the world has built: the lakes and rivers about the cars, 191 ms of
  the 407. That grows with what is built where bodies go; by tile is what bounds it per player.
- **By tile** (R, "Later, at scale"): a replica steps only the bodies near its player. This is the
  one that holds at hundreds.
3. **Guesses copied cheaply**: a guess's copy of the world shares what it did not change (maps
   that share their unchanged parts, or the guess's own deltas undone). Not the graph alone:
   `World::state` copies every placed element (each with its carves), the history and the rule
   book too, and `State::hash`, which replicas compare every so many lines, writes and hashes the
   whole save. *Done when* a guess in a world of 100 000 relations and 10 000 elements costs what
   it changed, and a replica's hash is kept up as changes come (by tile) rather than made again.
4. **By tile** (with R's servers): each tile's graph its own; a relation across a border (a bridge
   on two tiles) kept on both sides and changed on both together.


The pond with the forest east of it and the windmill (made 2026-11-23, rebuilt from git for it,
not border-matched) north of it; the quadcopter flown over them, the rowboat rowed under the
windmill's bridge.

- **Ground ends about 48 m off**; far trees are crowns in the sky. Phase Y.
- **The windmill meets the pond in a step**: it was made alone. Joins in T, the load check with it.
- **Under the bridge the camera showed its stone from inside.** The arch's underside is about a
  metre above the water at its top (y = 0.41); a seated rower's eye was at about 0.5: the head was
  in the stone, and the camera, kept clear by one ray (`body::look`) only, stood in it too. Fixed:
  the camera is kept 0.2 m (at a person's size) from every surface, as a ball
  (`body::clear_along`); an eye in stone backs the camera out along the look, else up
  (`body::inside_solid`, `body::way_out`): under the middle of the windmill's arch, 5.7 m back.
  Tests: `engine/tests/camera.rs`.
- **A rider went through stone.** What a vehicle sweeps was its parts, not who rides it: the
  boat passed under an arch too low for its rower. **Fixed 2026-12-13** (below): whoever sits in a
  body of parts is among the points it touches by, so the boat stops at the arch. Ducking, if a
  character can, or being knocked out of the seat ("not fitting, being thrown out") are not done.

### Fixed 2026-12-13: what bodies of parts ask, who rides them, and falls onto players

Three bugs left by R and N, each with a test.

- **Vehicles see what an element opens** (`vehicles.rs`,
  `a_car_sinks_into_a_lake_laid_on_the_lawn_and_a_rowboat_floats_on_it`). A body of parts asked
  the area without its SDF elements (`dry_terrain_distances`), then each element alone
  (`entry_distances`), and took the nearest. Nearest-of cannot open anything: the lawn under a
  lake stayed where it was, and a car drove on grass that was gone, over the water. Now physics
  asks one field, as walking and the eye do: `Composed::sample_marked` asks the area, the edits and
  every SDF element in order, without the world's water, leaving out what the mover is and what is
  carried, and says which element answered each point. So a lake's basin is opened in the ground, a
  hill is blended into it, and a carve made after an element is carved into both. `ground_below` (a
  wheel's floor in water) asks the same field. A lake's water gives way as an area's does: its
  answer says how far the water's surface is, and the floor is found straight below.
  Still nearest-of: falls (`obstacle_distances`) and what touches what (`touching`). A log falling
  on a lake's cut bank rests on the bank as it was before the lake. Next, the same field there.
  *Done 2026-12-14*, below.
- **Who rides is stopped with what carries them** (`a_rower_is_not_rowed_through_stone_too_low_for_them`).
  Each sitter is nine points of the body's own, from the seat to the crown (`SITTING`, 0.6 of their
  height), as wide as a body (`seats.rs`, `sitters_points`; `Build::carrying`). A stone bar between
  the rowboat's gunwale and its rower's head lets the bow under it and stops the boat at the head
  (before, the rower was rowed 3.2 m through it). `moves.rs`'s low stone, which the boat used to
  carry its rower through, now leaves room for the head.
- **What falls onto someone rests on them** (decided with the user: any size, a tiny too; `shared.rs`,
  `a_log_dropped_onto_someone_rests_on_them_until_they_step_away`). Falls ask the players' bodies
  as fields (`World::body_distances`: the balls a body collides as). `rests_on` may end on a player,
  and anything touching a body from above or the side rests on it. A body stands of itself
  (`grounded`). When a player's body is anywhere else than where the world last knew it (moved by
  their window between lines, or by the action), or they change size or leave, what rests on them
  is shaken (`World::shake_off`), and a walk line that shook something counts as done, so it
  settles. Not done: a body moved by the world (standing on a mover, following a seat) does not
  shake what rests on it; undoing the walk that shook something undoes the fall too.
- `machines.rs` recorded again (crowd, movers, wilds): in the crowd a piece of cut pillar now
  rests on bea beside it, the movers carry their sitters, and in the wilds the treetop ann cuts
  toward her swings round her and lies on the ground beside her, not on its stump.


### Fixed 2026-12-14: falls meet one field; laying a lake shakes what stood there

Left by "Fixed 2026-12-13": falls and contacts still asked the ground without what an element
opens in it, and each element alone. Test: `support.rs`,
`what_stood_where_a_lake_is_laid_floats_or_sinks_into_it` (a log and a stone pillar on the lawn, a
lake laid under them: the log floats on its water, the pillar sinks to its bed; before, both stayed
on grass that was gone).

- **Falls ask one field** (`obstacle_distances`): the areas, the edits and every SDF element as
  one (`World::field_distances`, through `solid_field`, as vehicles ask), not the terrain and each
  element alone and the nearest taken. A lake's basin is opened in the lawn, and the crease where
  a hill is blended into it is filled. A root's hold and a support's anchor ask the terrain as the
  world has it, with what is opened in it (`terrain_field`).
- **Contacts ask each support alone, then the field** (`touching`). In one field whichever is
  nearest hides the others: a cut piece on the lawn beside its other half touched only the half
  (tried first; it changed the crowd from line 117 on). So the terrain (with what is opened in it)
  and each SDF element are asked alone, as before; then a point none of them touched is asked of
  the whole field, and touches whichever answers it there: the blended crease a fall now stops
  on (a lantern's root came to rest in it and rested on nothing), or a landform it is buried in.
- **Laying an element that opens shakes what stood there** (`World::shaken_by_opening`): every
  loose element in its bounds rests on what it now touches and falls if nothing holds it; every
  rooted one is asked whether its roots still hold.
- **What was carved rests on what it now touches** (found by the laws on the crowd's recording): a
  carve into an element mended what rested on it, never what it rested on, so half a felled log
  carved away from its other half still rested on it.
- `machines.rs`'s crowd recorded again (the movers and the wilds replay unchanged). Replayed with
  `laws::world_graph` every 16 lines: the crowd breaks a law at 3 checks (at `HEAD` 6), each once
  and gone by the next: something loose left to settle by the next line. (Recorded again with V's
  leave, below: 2, the one at line 48 that `HEAD` has too, and a log left resting on cal whom the
  world moved, as "Fixed 2026-12-13" left.) The movers break one at
  13 (`HEAD` 10): a boat and the amphibious car 7 to 10 cm into each other, and the quadcopter
  8 cm into the terrain; vehicles, not falls, and as recorded before this change.
- Not done: removing an element that opens (what stood in a lake's basin is left inside the ground
  given back); placing a landform that adds over what stands there (a hill laid over a bench buries
  it, which now rests on the hill); `host_at` and `carved_by_edit` still ask nearest-of.

## Measures

| Measure | Target |
|---|---|
| World changes outside `World::apply` | None (no `rules.check`, `Tool`, or `WorldAction` in `play`) |
| Showcase world played headless | Place, carve, chop, carry, bridge, walk, save, reload, same hashes |
| Unsupported objects after any action | None (law) |
| Tool refusals | Every disallowed material in the brush, not only the aimed point |
| Sites fitted per Claude run | Any number, by params |
| Frame rate, tiny, GTX 1650 | ≥ 90 FPS |
| Determinism | Every `Delta`, fall and save the same on every machine, `-O` and `-O0` |
| The log | Every action logged; a log replays to its save bit for bit; tracing changes no hash |
| Following a change | Any object's history and any action's path shown by the inspector, from made data only |
| Things meeting things | Nothing moved ends inside a solid; what stands on a mover goes with it (laws, P) |
| Shared worlds | Clients fed the same lines stay hash-equal with the server, across architectures; each player undoes only their own (R) |
| A new area | Made from a seed; features placed and taken away; borders match without asking (S, T) |
| Changing size | No chunk swapped while the size changes (W) |
| Seeing far | Everything made seen with the ground under it to 1.5 km; nothing drawn floats; frame rate at target (Y) |
| Joins | Every course the landscape draws crosses each edge it meets without a step; a join that breaks the law refused in world mode (T) |
| Detail at the viewer's size | Nothing thin and repeated in `sample` (`rings_agree`); scattered things full height in every ring, at most `MOST_A_CHUNK` a chunk (Q) |
| What was made, used again | Every made thing found by kind, tag and fit; a save loads by hash, not path; `plateau make` looks in the catalog first (X) |

## Risks

- **E is a large move** of working code. Do it verb by verb, with the showcase test written first
  and kept green after each verb moves.
- **Splitting arbitrary parts** (G) needs a representation beyond clip planes; baked `MeshSdf`s per
  part may grow saves. Keep a part's mask as carve edits where possible.
- **"Materials go down"** may make carried areas fail and need re-authoring by Claude.
- **`0.2.0`** is the first interface change since step 1; the browser host must follow it.
- **Bricks** add memory per chunk; bound the cache and evict by distance.
- **R4 may fail** (it did not, 2026-12-10): if the engine's native floats differ between machines, replicas diverge and the
  server must send corrections; measure it before building on replicas.
- **Coarse rings** (Y) ask areas at sizes they were never asked at; carried areas may need
  re-authoring where they answer nonsense from 8 m voxels (hollows that open, walls that vanish).
- **The landscape layer** (T) is a new contract input: areas made before it do not know it, and
  meet the landscape only by blending.
- **Textures and skinned characters** (U) make the window heavier; the frame rate is measured on
  the GTX 1650 on mains, as before.
- **Undo per player** (R1) touches every `WorldAction`'s undo: which later changes rest on an
  earlier one must be known, not guessed.
- **Materials as data** (X) touch what every area answers and every physics rule that names a
  material; keep the engine's bases fixed and only their properties open, within clamped ranges.
- **A shared catalog** (X) is code from others on every machine: the sandbox bounds what it can do,
  not what it shows; the gallery needs a way to take an entry down (worlds that use it keep it, by
  hash).

## Open questions

- Should promoted trees also tip when pushed by a giant, beyond falling when unsupported?
- Does water drain when a dam below its level is removed (today water only expands)?
- Do element parts (`part_of`) come from elements declaring them, or from connected components?
- In a shared world, who owns a creature or vehicle that leaves the area it was made in?
- Does a player's character (L) travel with them between worlds, and whose rule book caps it?
- Who may put an entry in a shared catalog, and may its maker limit who uses it (X)?
- When a catalog entry is fixed, are worlds that use it offered the fix, or only new placements (X)?
- When a rider does not fit where their vehicle goes (a rower under a low arch), does the vehicle
  stop, the rider duck, or the rider fall out, and who says which: the character or the element?
