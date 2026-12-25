# I0 review · Give a held shovel a new use

At [tick 60](../engine/tests/corpus/smart/held.json), Ann's hand 7 holds
placement 31 at grip 4. She has just dug once. Her shovel can dig again at
tick 90. Adding wear now gives it zero damage and keeps that deadline. Bea's
shovel 32 still uses the same definition Ann started with.

**Since I5 the live game does this**, with real modules: see [what things do with each other](ISLAND_WORKS.md) and
[hands.rs](../engine/tests/hands.rs). This page is the review that came first. Three things came out otherwise.
Effort units were dropped: a tool's time between strokes is what holds it back, and its wear. A blade's
material is not adjustable by its author. A spare is not consumed from a count: another blade, a thing of
its own, is fitted.

Run `cargo test --locked --release -p plateau-engine --test redefinitions`.
The [tests](../engine/tests/redefinitions.rs) use a small Rust model for
the proposed equipment and upgrade rules. They open the real garden WASM,
cast a ray, apply native terrain actions, check the resulting surface and
compare saves after a restart. The character and tool declarations are data
fixtures.

## Which pairs work?

Each line in [characters](../engine/tests/corpus/smart/characters.jsonl) or
[shovels](../engine/tests/corpus/smart/shovels.jsonl) stands for one immutable
definition. The example pins SHA-256 of each line without the line ending,
and of the complete [blade material file](../engine/tests/corpus/smart/blade.json)
including its final newline. The labels below are for reading the examples.
Real definitions will pin the checked module bytes. Restoring a missing hash
must fail even when a newer revision has the same name.

| Shovel in file order | Plain character | Character with hand 7 |
|---|---|---|
| Decorative | No hand | No grip |
| Add grip 4 on handle 1 | No hand | Hold and release |
| Add dig at blade 2 | No hand | Hold, release and dig |
| Add wear | No hand | Two strokes wear out the blade |
| Split the parts | No hand | A broken shovel keeps its grip. One spare restores digging. |

`the_hand_and_the_grip_are_independent_at_both_sizes` runs all 20 pairings.
`adding_a_hand_then_a_grip_then_an_action_keeps_the_same_placement` derives
the tick 60 snapshot from the plain character and the decorative copy. The
first stroke costs three of Ann's twelve effort units and yields material
through the world's inventory.

### A hand is a relationship

- Stable IDs are nonzero and local to their kind. The grip belongs to the
  surviving handle. Dig requires that grip and the surviving blade. The
  character's existing climbing grip is independent of hand offers.
- The example uses one free hand and one required hand. Align the grip frame
  with the hand frame. For the fixed test pose the character faces −Z, the
  hand is half a body height above the feet and 0.35 heights forward, and
  the blade points down along −Y. I5 must compute these frames from the
  equipped poses and check pickup reach, clear space and legal release.
- Hand opening is 45 mm and grip diameter is 32 mm at unit scale. Scale the
  hand by character height / 1.7 m and the grip by the placement scale.
  The tool weighs 0.5 kg of handle plus 0.0005 m³ of blade times its density,
  scaled by placement scale cubed. Both the hand's 5 kg limit scaled by the
  character ratio cubed and the body's current strength must suffice. A tiny
  can use a tiny shovel. Shrinking while holding a full-size shovel fails the
  load check. A live size change must check before committing.
- The snapshot scopes the hold to one player. Keep one link per occupied
  hand and check the placement and grip again on every use. The example
  permits only the owner's item. Shared play also needs exclusive occupancy,
  locks, borrowing rights and total carried load. Dropping clears the link.
  General carry and camera mode supply no link.

## Resolve one stroke

These are provisional limits for the examples. The world supplies the
physical rules and validates the data before applying an action.

| Input | Resolution |
|---|---|
| Target material | The dig operation uses the engine's `Tool::Shovel` and its earthy class of soil, grass, mud, sand and moss. [Native brush checks](../engine/src/physics.rs) handle mixed material, shrinking or masking where allowed. A direct stone hit fails. |
| Blade material | Start from `material_props(Stone)`. Accept density at 900–1100 thousandths of the base, friction at 750–1250 thousandths of base grip and hardness 3–4. Reject a changed base or out-of-range value. The fixture resolves to 2090 kg/m³, friction about 0.72 and hardness 3. It keeps stone's material class. |
| Reach | The first surface on the blade ray must be within tool length (1–1200 mm local), hand reach (1200 mm scaled) and current body reach. The fixture length is 1000 mm. |
| Size | Accept a local radius of 1–150 mm. Scale by placement and cap at 150 mm times the character ratio. This shovel cuts a 100 mm radius for a person and 1 mm for a tiny. Stamp at body size. |
| Rate and effort | Accept 15–600 simulation ticks between uses and 3–30 effort units per stroke. This shovel asks for 30 ticks and three units. Check arithmetic before mutation. The deadline follows the tool through release and upgrade. |

The author declares dig once. The host resolves the hit and constructs one
spherical `Edit::carve` with zero blend and no repaint, then submits
`Action::Sculpt` against terrain through [World::apply](../engine/src/live/action.rs)
and settles it. The module supplies no target coordinates, brush mask, mode,
inventory delta or terrain callback. No generation service participates.

Stage effort, wear and the next deadline first. Keep them only on a successful
edit. `a_refused_stroke_spends_nothing` compares the entire example snapshot
and native save across denials, including a protected garden and a stone
surface. The two limit tests reject invalid stroke parameters, material
substitution and values outside the physical bounds. Only density contributes
to tool mass here. Contact friction and wear from material hardness still
need physical tests before use in gameplay.

## Revise one copy

An authored change creates a new hash. Ordinary use, damage and replacement
change state under the same hash. Preview on a copy and retain the prior
definition, state and links. On commit check the target ID, owner, expected
old hash and current state again. Recompute the conversion if anything
changed after preview. Record both hashes and the validated transition once.
Cancellation discards the preview. Undo restores the prior snapshot under
normal history and ownership rules. Never rerun initialisation to undo.

| Tick | Expected result for placement 31 |
|---|---|
| 60 | Refuse removing the busy hand or grip. Install whole-tool wear with damage 0. Retrying with the previous hash is stale. An early stroke is still refused. |
| 90 | Dig once. Map the one damage unit to blade 2, the only wearing part in this design. Handle 1 starts at 0. Keep grip 4, effort 6 and deadline 120. Reject a conversion that discards wear. Save and reopen. |
| 120 | The next stroke breaks the blade. Compare the reopened and uninterrupted saves and equipment records. In a separate trial, break it before splitting the parts. Both paths preserve the missing head. |
| 150 | The handle alone can be released and held. Digging fails. Consume one spare, reset blade damage alone, then dig once. Three edits since tick 60 leave zero effort. Release removes the action immediately. |

`upgrade_one_held_copy_split_its_wear_restart_break_and_replace` also
checks Bea's full record. The example uses a separate equipment snapshot
beside the native save. I1 needs durable records and replay, I4 an atomic
upgrade action with history, and I5 an equipment action that commits the
stroke and its costs together.

### A home on a carved oak

`the_home_needs_its_anchor_in_the_wood_that_survived` opens the
[seed 1 final save](../engine/tests/corpus/machines/island-final.plateau).
Ann's stump 2 still has its saw plane and a tiny's 2 cm cavity. For this
review, add a proposed home 40 attached at anchor 8, 5 cm to one side of
the cavity centre at the same depth. The attachment is a test input.

A revision can add a wetness check due in 60 ticks while retaining the
same clipped body, transform, edits, ownership and attachment. The trial
samples the actual composed wood at tiny scale. Refuse an absent anchor,
a point in the cavity, a point above the cut or even a sound point that
would move the house. Leave the save unchanged. No growth credits or
missing crown return. I2 must check full support, swept volume, occupants
and claims before a body change. I4 must repeat this with two real oak
definitions and a placed home.

New artwork, dimensions within bounds and new responses using permitted
operations can stay in authored definitions. Equipping, spending a spare,
committing a selected upgrade and coupling a stroke to wear need engine
operations. A new material class or a new way to break rock needs a
physical rule and tests before authors can request it.
