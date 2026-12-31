# Plan for fixing what the hand test found

The findings are in [HAND_FINDINGS.md](HAND_FINDINGS.md) (G1–G67, common causes R1–R3). This file says in which order they are
fixed, and what "done" means. One session per group, one after another: many of the fixes touch the same files of the engine.

The first round (groups 0 to 7) is done. **What is to be done now is the second round, groups 8 to 13: at the end of this file.**

**To start a session:** "Do group 9 of `docs/FIX_PLAN.md`."

## Order

| Group | What | Findings | State |
|---|---|---|---|
| 0 | No one can come in after a dig | G63 | done 2026-12-26 |
| 1 | **R3**, whether a thing fits | G54, G56; beside them G55, G62 | done 2026-12-26 |
| 2 | **R2**, what really holds a thing up | G48, G46, G8, G33, G42, G21; beside them G2, G3 | done 2026-12-27 |
| 3 | **R1**, what is fastened to what; doors | G7, G39, G44, G6, G40; beside them G36, G37, G38 | done 2026-12-27 |
| 4 | Building by design | G57, G59, G60, G58; `BUILD_BY_DESIGN.md`, "What is still missing" | done 2026-12-27 |
| 5 | Shared worlds | G64, G65, G66, G67, G61, G53; left over from 4: a step that takes away, designs in a shared world | done 2026-12-27 |
| 6 | Other important ones | G51, G24, G31, G25, G28, G49, G20, G32, G43, G18, G19; beside them G27, G30 | done 2026-12-27 |
| 7 | Small ones, and the hand test itself | G1, G4, G5, G9–G17, G22, G23, G26, G29, G34, G35, G41, G45, G47, G50, G52, Q1, S2–S6, D1–D29; beside them G68 | done 2026-12-28 |

Why so:

- **1 before 2 and 3:** the smallest of the common causes, and what is wanted is decided. A thing set down in a free place is
  also what the other two start from.
- **2 before 3:** 3 changes what is cut and what falls. It is easier to tell right from wrong once falling is right.
- **3 changes the contract** (`plateau:region`): every module is built again. So everything that needs a new contract goes in here.
- **5 changes the save format** for G66 and G67. Both in one change. With them, left over from 4: a step of a design that takes away
  something set down, and building by a design in a shared world.

## Decided by the user

- A cause that several findings share is solved at the cause, for every element, with a check that keeps it solved. No single cases.
- **G54:** no sizes in between. One grows to the size asked for, or not at all: "not enough space to grow to normal size".
- **G40:** what was made keeps its shape. Only what flows, as a lake, adapts.
- **G44:** hanging leaves point down, however the wood lies.
- **R1:** as proposed there: an element says where each of its parts is fastened and how, and the engine goes by it.
- **G38:** a door swings away from who opens it if there is room, else to the other side, and only if neither side is free through the soil.
- **G66:** a fence and its guests are still there after a restart of the server. There are two kinds, one for a while and one for good; the
  player chooses: `Shift` with the fence key makes it one for good, its posts look different, and the same key from inside lets it go.
- **G67:** everyone comes back where they last stood.
- **G31:** the trunk grows into the ground: a rooted tree may grow into the solid ground beneath it, but never into a tunnel, a body or
  another thing. For every tree that grows, not the oak alone.
- **G16:** oars and rotor blades do not pass through things, but through what gives way: water, cloud, leaves and the like.
- **I2:** things are built by a design of steps that can be approved, reversed, adjusted and refined, which the AI drives alone. Not by
  digging with `B`.
- **The rough design** the player approves is a see-through ghost of the whole building where it is to stand, with its steps listed
  beside it.

## Still to be decided, before the group is begun

- Nothing.

## How a group is done

1. Work on the branch `hand-test-fixes`. The other checkout, `plateau-oak`, belongs to other work.
2. For each finding, first see it fail: replay the recording named there. What is not named is in `target/hand/keep/`: the `.rs` files
   are examples to be copied to `engine/examples/zz_<name>.rs`, run with
   `cargo run --release -p plateau-engine --example zz_<name>`, and removed again.
3. Write a test that does what the tester did and fails. Then the fix. The test needs nothing from `target/`.
4. Replay the recording with the fix. What comes out otherwise must be what was meant to.
5. A change of the contract or the save format goes by `AGENTS.md`, "One contract".

**Never `cargo clean`** until group 7 is done: recordings and pictures are in `target/hand` and `target/shots`, and not in git.

## A group is done when

- all tests pass (`cargo test --release --workspace --exclude plateau-play`), and clippy as in CI;
- the game and the server are built again (`cargo build --release -p plateau-play -p plateau-net`);
- its findings say **fixed**, with how, and the table above says **done**;
- it is committed on `hand-test-fixes`, not pushed;
- the user has a short list of what to try by hand. (Decided 2026-12-26: all of it is tried at the end, not between the groups.)

## To try by hand at the end

What each group left to be tried in the window, once group 7 is done.

- **1:** grow in the gap by the stairs and in a covered hole; the bed's lamp (0.45x) on the low shelf, its red ghost and the words; a log's end in a
  wall lies beside it; become tiny while `F3` builds, and grow back; `P` on the Spreading oak says "0.6x, as large as it may be".
- **2:** a crown and a log in the pond and in a puddle, a log aground paddled off; felling an oak (seen tipping over); sawing over a ditch while
  standing on the trunk; sawing a felled tree to pieces; an oak with deck, rope and house sawn; a willow sawn low; undo while something
  falls; `Return` of a thing after what it held up fell.
- **3:** a willow felled, carried and laid down, its strands hang; `K` on a bough or its leaves; a hole sawn in a door's leaf, open and shut; a
  doorway widened, then dug free; a round door opened from outside and inside; the ghost and the placed door from different aims; a
  lantern's head hangs when it is tilted.
- **4:** the lintel seen from 10 to 40 m and while walking closer (grass, digging by a house, frame rate near much building); three stacked blocks
  kept with `Shift+F2` from the side and the top, and built again; the same kept twice says so; a block 10 cm off counts; a design that takes
  away wood; something small asked for in words (`F2`, `/`), its ghost looked at outside and from above, changed in words, agreed to; one step left
  out, built; taken down from a step on, once also after closing the game; the shelf of a finished house changed; `/` and `Enter` without
  words on a finished building.
- **5:** a fence for good (`Shift+4`: how it looks, the words, twice lets go), its guests, both after the server was started again; everyone back where
  they stood; the server stopped and started while someone digs (the window stays, comes back, says what is kept or lost); alone, too, one starts
  where one last saved; "red oak" and "seed" searched alone and together; dug beside a log or bench over stone (as large as the ball, the thing
  whole, what is undercut falls); the ball smaller on a mossy hill with stone; `F2` in a shared world: try, begin, `F3`, words with `/`, keep with
  `Shift+F2`, two building at once; a design that takes away something set down.
- **6:** the amphibious car driven hard into the rowboat's side, and backed out; the copter flown into the wall's top, the lever down; an oak, a
  willow and a log set down in a puddle and in the pond (the ghosts of the first two stand on the floor); a stone dug away over a sapling, then
  `0`; standing under the crown to be while it grows; the grown oak on a slope, climbed by a tiny from the lawn; a tunnel dug under a sapling (it
  does not grow, and says why); a tiny on the rope, not aiming well; `F9` in a trial at 64x; undo of a stroke in a trial with puddles; the
  island recording to its end, then walking; a tree sawn apart, each piece aimed at with `K`; `plateau gallery inspect willow`.
- **7:** session 11 of `HAND_TEST.pdf` goes through these and those above. Of this group: the shovel over stone (left whole) and through
  pebbles (gone with the soil); a bench on a slope, and on one too steep to lean with; a bench, a rowboat and a sawn-off seat sat on, looked at
  from the front (feet on what is under them, the shirt's hem on the lap, the hands on the thighs); a rowboat rowed along the amphibious car
  (the oars give way) and into a floating log (it is pushed off); the copter's rotor against the wall and into a crown (stopped, let through); a
  tiny walking over the pond to floating wood; a hull that tips, dry inside; a lake on a gentle slope and on a steep one (refused, with why);
  a wick taken out of the pond, dry in the hands; the pond from below (a tiny let rise in the deep); a crown's shaded side; `Z` and `Y` with
  nothing in hand; `F12` (the words stay); `F` at a lamp that cannot shine; `L` on an oak whose version differs only in colour.

# Second round (groups 8 to 13)

Written 2026-12-30, at the end of the user's second round of testing, for a session that knows nothing of it. The user went through all 13 sessions of
`docs/HAND_TEST_FIXES.html` (step numbers as "8.4" mean that list) on `main` at `9dc367e`. Most of the first round's fixes hold. What was found is in
[HAND_FINDINGS.md](HAND_FINDINGS.md), **G69 to G106** (next free: G107), each with what was seen, measured, its cause where known, and the fix wanted; the table under
"Second round" there says how each step went. Nothing of it is fixed. No engine or window code was changed in the test.

## Order

| Group | What | Findings | State |
|---|---|---|---|
| 8 | What holds and what falls; whether there is room | G96, G95, G90, G83, G91, G92, G88, G87 | done 2026-12-30, and tried by the user the same day: good, but for G76 (group 10) |
| 9 | Sawing | G72, G75 | done 2026-12-31 |
| then | Milestone I5 of the island plan, built anew on `island-i5-anew`: [what it is](ISLAND_ECOSYSTEM.md) | none | built 2026-12-31, to be tried by hand: [the list](HAND_TEST_I5.pdf) |
| 10 | Water and what floats | G77, G73, G69, G78, G79, G71, G76, G82, G81, G89, G94 | open |
| 11 | People, and what moves by them | G85, G80, G93, G105, G106 (G70 done 2026-12-30) | open |
| 12 | How ground and plants look | G102, G97, G98, G84, G74 | open |
| 13 | Saving, names and messages | G100, G86, G99, G104, G103, G101 | open |

- **8 and 9 first** (proposed to the user, who did not object): the most noticeable in play, and the standards for categories (idea I5) build on them.
- **Milestone I5 between 9 and 10** (agreed with the user, 2026-12-30): it is built and drifts away from `main`, and 10, 11 and 13 will likely change much of the same code. (Since then the user set that
  branch aside and had it built anew.) What comes after group 13 is in `ISLAND_PLAN.md`, "Where it stands and what comes next".
- **What likely shares a cause:** G96, G90 and G83 (`falls.rs` takes what touches one steep face for wedged); G91, G92, G88 and G87 (what is *placed* is not asked for room and
  footing as what is *carried* is); G72 and G75 (`limb.rs`); G71 and G76 (what gives way on the water). To be made sure of, not taken for granted.
- **G74 weighs least:** it is about the brush `B`, which goes from players (I4). G102 stays worth it: the steps of a design carve with the same code.

## Decided by the user in the second round

In the findings too, at each number.

- **G96:** what is mounted stays mounted as long as the piece it is mounted on keeps that place: the deck goes down with its bough, really fastened, and comes off when that
  bough is sawn off or it is untied. What was only laid on falls off. Nothing hangs in the air in any case.
- **G91:** nothing is placed hovering. The ghost is red and says "it would fall over here: turn it (R)" or "too steep here". So step 3.6 of the list changes (the bench on
  the small steep mound is refused, no longer set upright): change it there, in `.html` and `.pdf`. This takes the place of what was decided with G11.
- **G88:** no trunk in a wall; only solid wood counts, leaves may touch it. What is meant to be in the ground (roots, a foot, a fitted door) does not count.
- **G85:** a door opens only until it reaches a person; once they have stepped aside the next `F` opens it fully. The same as it shuts. If they still stand there at the next `F`,
  it goes back the other way. For every door, gate and lid; `make/GUIDE.md` changes with it.
- **G71, G76:** lily pads drift aside as a boat comes, and still carry a tiny. A person goes through. A rule for all that floats, not for this garden.
- **G81:** who shrinks in deep water does not go under. Step 4.9 of the list changes.
- **G70:** the shirt should wrinkle at the waist as one sits. Done 2026-12-30.
- **Soil on a door** stays on it as a lump: not to be mended.

**Told to the user, who did not object:** each element is offered at its own size, not at the scale left from the one before (small, beside G88).

**Still open with the user, not in the way:** G104, whether bea was gone from ann's window or only stood elsewhere. Mend it as written there either way.

## How it is done

As in the first round ("How a group is done", "A group is done when" above), with these differences:

1. On the branch **`hand-test-fixes-2`**, made from `main` on 2026-12-30, not `hand-test-fixes`. These notes and `docs/HAND_TEST_FIXES.html`/`.pdf` are its first commit.
   `sketches/build.html` in the working tree is not of this work: leave it.
2. Recordings: `target/hand/fixN*.jsonl`. If `fixN.jsonl` was there already the window took `fixN-2.jsonl`; the finding names the right one. They start from
   `target/hand-fixes/N.plateau` (session 7 and the trials: `target/trials/<name>.plateau`).
3. What was measured is in `target/hand/keep/r2-*.rs`, named at each finding. Copied to `engine/tests/zz_<name>.rs` (`r2-g104-down.rs`: `net/tests/`), run with
   `LOGF=$PWD/target/hand/<recording>.jsonl cargo test --release -p plateau-engine --test zz_<name> -- --nocapture`, and removed again. `r2-tool-sum2.py <recording>` lists what
   was done in a recording but walking and the clock.
4. The test first: it fails as the user saw it, over **every** element it can be asked of, not the oak or the bench alone.
5. **Never `cargo clean`** until group 13 is done: recordings, pictures and measurements are in `target/`, and not in git.

Not run in the test: the whole test suite. Run it once on the branch before the first change, to know where it stands.

## To try by hand after the second round

- **8:** a bench on the wide mound, turned with `R` until it is red and until it is not (3.5), and on the small steep one (3.6); an oak aimed at the foot of a wall and beside it, its leaves in it; the wheel turned down for a lake,
  then `Tab` to an oak (its own size); a bench sawn in two (3.2); the oak with deck, rope and house felled from several sides (8.4), its bough sawn off, the deck untied with `Shift+3`; the copter flown into the wall's top and left
  there (4.12), and turned over beside it (its rotors go into the grass); the strider on its back; the lantern laid on the shelf (5.8) and on a slope: its head lies beside the arm's end; the middle oak of the trial cut (7.7). The deck of `fix 8` is of before: the grown oak with a new one is `fix g8-oak`, a strider and a
  copter on their backs `fix g8-tip` (`target/hand-fixes/scenes-g8.rs` makes both).
- **9:** three boughs of one oak sawn off, one after the other, each looked at as it comes down (its own leaves, once) and the crown after it (no other tuft gone or doubled); then each stub with `K`, once from the
  side and once at the pale face of the cut (the stub comes off at the trunk, the crown stays); a stub so short that nothing would come off (it says so); a willow's bough and its stub; a stump, aimed at from above (it is still sawn
  through); a bench and a plane sawn several times, the pieces picked up (they weigh together what the whole did).

## Afterwards

To be talked about with the user before anything of it is planned or built; all in `HAND_FINDINGS.md`, "Ideas and questions from the test" (these I3 to I5 are ideas, not the milestones of `ISLAND_PLAN.md`):

- **I4:** `B` goes from players, `K` stays; digging by an outline, done by the AI.
- **I3:** an AI that tidies up what looks untidy.
- **I5:** agreed standards for categories of things. The user's own rules for a house: a size that suits who lives there, one or more owners, a roof that lets no rain in. They grow step by
  step, by consensus, and nobody has to update what exists.
