# Findings of the hand test (I0–I4)

What was found while going through `docs/HAND_TEST.pdf`, kept so that any session can pick it up.

- **Tested:** `main` at `807cebf` (PRs #53 and #54 in), release build of 2026-12-24.
- **Agreed:** nothing is fixed until the test round is over. It was over on 2026-12-26. In which order
  things are fixed: [FIX_PLAN.md](FIX_PLAN.md).
- **Second round:** 2026-12-28 to 2026-12-30, on `main` at `9dc367e`, by `docs/HAND_TEST_FIXES.html`: G69 to G106. Their order, and all a new session needs: FIX_PLAN.md,
  "Second round".
- **Evidence:** recordings in `target/hand/<session>.jsonl`, pictures in `target/shots/`. Neither is
  in git: no `cargo clean` before the findings are dealt with.
- **Machine:** laptop with touchpad (two-finger click is the right button), Spanish keyboard.
- `island-i5` was begun before this test and has the same code where a finding says so.

Status: **open**, **fixed** (with the commit), or **no fault**.

## Faults in the game

### G1. The shovel eats into stone, a little more with each stroke — fixed 2026-12-27

- **Step:** 1.11. **Seen:** 2026-12-24, pictures `1798111186.png` and `1798111344.png`; strokes in
  `target/hand/1.jsonl`, seq 54521 to 57678.
- **Expected:** soil is taken, the stone 0.7 m down is laid bare and left whole. The game says so
  too: "Shovel leaves the stone and takes the rest".
- **Measured** by replaying the strokes (all 54 outcomes the same) against an untouched garden: stone
  taken up to 0.71 m deep, 22.5 m³. In one spot, 8 strokes take 0.76 m (brush 1.275 m) or 1.68 m
  (2.19 m). The first stroke takes only 0.02 to 0.07 m.
- **Cause:** `Edit::apply_masked` (`engine/src/edit.rs:380`) blends the masked stroke with
  `smooth_cut` over the edit's `blend`. Where the stone is already bare, the ground's surface and the
  mask's edge lie together, and the blend takes about a quarter of its width beyond both. With
  `blend: 0`, 8 strokes take 0.05 to 0.06 m at most. `island-i5` has the same code.
- **Fix wanted:** round edges in the soil as now, but nothing beyond the mask. A test that repeats
  overlapping strokes over a stone layer, with both brush sizes. Recorded hashes may change
  (`engine/tests/machines.rs`, `PLATEAU_KEEP=1`), as may kept saves with masked strokes.
- **Fixed:** the stroke is cut round first, and what its carver cannot take is put back after
  (`Edit::apply_masked`), so nothing beyond the mask is blended away. The strokes of the session take 0 m³ of
  stone now, where they took 22.5. Stone once bare refuses the shovel in words. Test:
  `a_shovel_leaves_stone_whole_however_often_it_digs_there` (`engine/tests/tools.rs`), both brush sizes.

### G2. A felled oak is on the ground at once instead of tipping over — fixed 2026-12-27

- **Step:** 2.6. **Seen:** 2026-12-24, picture `1798112193.png` (the end only); `target/hand/2.jsonl`,
  seq 9332 to 9336.
- **Expected:** the crown tips over the stump's edge, faster and faster, in a little over a second.
- **Measured** by replaying the cut: it begins a fall shown for 1.12 s, turning by about 87 degrees. The
  fall costs more than one action may ask (`SETTLE_BUDGET`), so the window sends `Action::Settle` in the
  next frames. The first `Settle`, one tick later, ends the shown fall, and only the small rest is
  eased: 0.73 s begun and ended the same way, then 0.83 s for the last 27 cm down.
- **Cause:** `World::make` (`engine/src/live/action.rs:697`) calls `finish_all_falls` before every
  action, `Settle` too, so that a world replayed without frames comes out the same. `show_falls`
  (`engine/src/live/falls.rs`) then begins again from where the first fall ended. Where the result
  is does not change, only what is shown. `island-i5` has the same call.
- **Fix wanted:** a `Settle` carries on the fall being shown, from where it is drawn to the new end,
  without touching what the world holds or the log. A test that cuts an oak, settles it as the
  window does and asks that it is still shown near upright after a tick or two.
- **Fixed:** falls still being shown are laid down in the world before an action and carried on after it (`lay_down_falls`,
  `carry_on_falls`), so a `Settle` goes on with the one fall, from where it is drawn. The log and the result are the same as before.
  Test: `a_felled_oak_is_seen_to_tip_over` (`engine/tests/holds.rs`).

### G3. A crown laid in the pond stands stiffly on one bough, its trunk in the air — fixed 2026-12-27, see R2

- **Step:** 2.10. **Seen:** 2026-12-24, picture `1798112370.png`; `target/hand/2.jsonl`, seq 20169.
- **Expected:** it lies in the water as far as the pond lets it, trunk down in or on the water.
- **Measured** by replaying it: water at -0.30 m, bed under it at -0.98 m (0.7 m of water). The crown
  (346 kg, 0.58 m3 of wood) should be 60 % of its 3.0 m height under water, 1.8 m, so it cannot float
  free: it is let down until its lowest bough tip meets the bed. There it stays, the sawn end 0.6 to
  1.1 m **above** the water. The game still counts it as afloat.
- **Cause:** `settle_buoyancy_for` (`engine/src/live/mod.rs:1641`) only sets the height. Nothing in the
  water tips a body, as a fall on land does (`falls.rs`), even where it touches at one point.
  For comparison, a 51 kg piece sawn from the same crown floats as it should, lying in the water
  (seq 25500, picture `1798112450.png`): what fails is only a body too big for the depth.
  Leaves are not solid: they reach 1 m into the bed and hold nothing up. `island-i5`: not looked at.
- **Fix wanted, to be decided:** let what touches the bed tip as on land, with the water bearing its
  share; perhaps also turn what floats free to lie at rest. Bigger than G1 and G2.
- **Fixed:** what cannot float free for want of depth is not afloat: it falls and tips as on land, the water bearing its share of the
  weight (`engine/src/live/afloat.rs`). A log lying so in water can still be paddled off. What floats free is not turned. Tests:
  `a_crown_laid_in_the_pond_does_not_stand_on_one_bough` (any way round), `a_log_aground_is_paddled_off`.

### G4. On floating wood, a tiny's figure bobs twice as far as the wood — fixed 2026-12-27

- **Step:** beside 2.10 to 2.13 (not in the list). **Seen:** 2026-12-24, pictures `1798112726.png` and
  `1798112729.png` (above the wood), `1798112727.png` (waist deep in it); `target/hand/2.jsonl`, seq
  41650 to 43150.
- **Expected:** the feet stay on the wood as it goes up and down.
- **Measured** with the same wood in the same place: the wood goes up and down by 13 mm, the body with it
  to a tenth of a millimetre, but the figure is **drawn** 26 mm up and down. A tiny is 17 mm tall. A
  person has the same fault, too small to see.
- **Cause:** the bob is counted twice. `animate_with_load` (`engine/src/live/mod.rs`) already moves the
  body's feet with the wood; `riding` (`play/src/main.rs:1018`) then shifts figure and eye again, from
  where the wood rests to where it is drawn. `island-i5` has the same code.
- **Fix wanted:** shift the figure only by what the body has not been moved by already. Falls and what
  the clock moves need the shift as it is; only bobbing is doubled. A test with a tiny on a bobbing log.
- **Fixed:** who stands on what bobs has been carried with it already, so figure and eye are drawn moved only from where it is shown (`World::bobbed`, `riding`); falls
  and what the clock moves as before. `engine/tests/window.rs`, `a_tiny_on_a_bobbing_log_goes_as_far_as_the_log`.

### G5. A tiny walking over water to floating wood sinks under it — fixed 2026-12-27

- **Step:** as G4. **Seen:** 2026-12-24, pictures `1798112751.png`, `1798112752.png`, `1798112755.png`;
  `target/hand/2.jsonl`, seq 43210 to 44170 and earlier (from 37321, down to 15 cm deep).
- **Expected:** the water holds a tiny up as far as the wood, which it then steps onto or stops at.
- **Measured** by walking a tiny there: at 3 cm from the wood the water stops holding it, and it comes to
  rest under the wood, 3.3 cm below the surface.
- **Cause:** `Combined::sample` (`engine/src/scene.rs:1244`): at a point in water, a solid within
  `(size * 0.08).most(0.03)` answers **instead of** the water. The 3 cm least is nearly two heights of a
  tiny, so all about the wood there is neither water nor wood. It is there so that a person wading
  stands on a sunken deck. `island-i5` has the same line.
- **Fix wanted:** for who floats, keep the water unless the solid is really nearer (or go by size
  without the 3 cm). A test that walks a tiny from open water to a log, and one that a person still
  stands on a sunken deck. Look also at lily pads, piers and boats, which the same line serves.
  Movement changes, so recorded hashes may too.
- **Fixed:** for whom the water holds up, a solid in it answers only where it is nearer than the water's
  surface (`Combined::sample`); whoever wades stands on a sunken deck as before. Test:
  `a_tiny_walks_over_the_water_to_a_floating_log` (`engine/tests/water.rs`).

### G6. `K` on a bough saws the whole tree through at that height — fixed 2026-12-27, see R1

- **Step:** 2.14. **Seen:** 2026-12-24, picture `1798112944.png`; `target/hand/2.jsonl`, seq 54117 and
  54783: aimed at boughs half a metre from the trunk, 3.1 m up; both cuts are level planes through all.
- **Expected:** the bough aimed at comes down, the tree stays (also an exit test of I3 in
  `ISLAND_PLAN.md`: "cut high, low, sideways and through a branch").
- **Cause:** `choose_cut_plane` (`engine/src/cut.rs:606`) always cuts across the longest side of the
  **whole** element, wherever one aims. The I3 test of a branch
  (`the_complete_trunk_branch_stump_and_root_sequence_and_resprouting`) carves with the brush instead,
  with a box no window offers, so it never met this. `island-i5` has the same function.
- **The brush as a way round:** the saw with `B` does take a bough off with a brush of 15 cm (all 5 of
  this oak's boughs, tried outside the window), but a person's smallest is 34 cm: at 35 cm a piece came
  down from 1 of 5, else the brush ate the bough or left nothing that fell.
- **Fix wanted, to be decided:** cut across the part aimed at (the bough's own direction, only what
  hangs on it), and a smaller brush for a person. A test that aims `K` at a bough as the window does.
- **Fixed:** `K` asks first whether what one aims at (or what the leaves aimed at hang on) is a limb that comes off by itself
  (`engine/src/limb.rs`, `World::limb_at`): it is sawn across where it leaves the wood that bears it, falls away from there, and the tree
  stays as it is. The stem, or what holds the thing up, is sawn as before. A piece too small to be a thing is refused, in words. The
  person's brush is as it was. Test: `sawing_a_bough_takes_the_bough_off_and_leaves_the_tree` (`engine/tests/parts.rs`), on three kinds of tree.

### G7. Leaves below a cut stay hanging in the air — fixed 2026-12-27, see R1

- **Step:** 2.14. **Seen:** as G6: a flat green disc beside the bare trunk, with its shadow on the lawn.
- **Expected:** leaves go with the wood they grow on, or fall.
- **Cause:** the leaves are one mesh that is not solid, cut by the same plane as the wood. The underside
  of a leaf cluster that hangs below the plane stays with the stump, though the bough that bore it has
  gone. Nothing asks whether leaves still touch wood of their piece.
- **Fix wanted:** give each cluster of leaves to the piece that holds the wood nearest to it, and drop
  what has none near. A test with a cut just under the crown.
- **Seen again, far plainer, at 7.2 (2026-12-25):** picture `1798222144.png`; `target/hand/7-2.jsonl`, seq 13330: a willow
  sawn at 0.86 m. Its strands hang nearly to the ground, so the lower end of 91 strands, all below the cut, stays with
  the stump: a ring of green blades in the air, up to 1.36 m from its wood, their upper parts gone with the crown.
  **So this is important now**, and must go by what a leaf hangs from (its upper end), not by the wood
  nearest to it: a strand cut in two is no use to either piece. Whole strands go with the crown. Replay:
  `target/hand/keep/g43-aim-and-leaves.rs` with `g42-willow.jsonl`.
- **Fixed:** each leaf cluster and each strand says where it is fastened, and goes whole with the piece that keeps that point, or goes
  with the wood carved away there. Tests: `no_leaf_stays_in_the_air_when_its_tree_is_sawn`, and for every element
  `whatever_is_cut_its_parts_stay_whole_with_the_piece_they_are_fastened_to` (`engine/tests/parts.rs`).

### G8. A sawn piece is held up by the person standing on it, and stays up when they leave — fixed 2026-12-27, see R2

- **Step:** 2.21. **Seen:** 2026-12-24, pictures `1798113403.png` (before), `1798113457.png` (after the
  cut, a person of 1.7 m on the piece), `1798113554.png` (after a restart, nobody on it);
  `target/hand/2.jsonl`, cut at seq 83775, `Settle` at 83777, 83779, 83781. The list says to saw from
  the bank; the user stood on the trunk.
- **Expected:** both halves drop into the ditch, whoever stands on them.
- **Measured (replay):** half 24 (113 kg) lies on the ditch floor, right. Half 25 (144 kg) touches the
  ground only at the bank (x 45.93 to 46.17) while its middle is at x 45.51, over the ditch; its sawn
  end hangs about 50 cm above the floor. The same cut made from the bank: its middle comes to rest
  29 cm lower (-0.01 m, not 0.28 m).
- **Cause:** the graph has `RestsOn(25, Player("local"))`: the body on top counts as a support. The rule
  against this in `engine/src/live/relations.rs:399` (a point counts only if, let down, it is no
  further from the body) lets some points through here; which ones was not looked at.
- **It does not drop on stepping off:** in the replay it hangs on while only `Advance` lines follow, and
  falls with the next other action (a `Walk` was tried). `World::shake_off` is called from `make`
  only, which `Advance` does not pass through (`engine/src/live/action.rs:640`). The save keeps the
  place but not the relation to the player, so after a restart nothing is left to shake it.
- **Fix wanted:** someone standing on a piece never holds it up; and what did rest on a body is shaken
  when the body moves on a clock step too. A test that saws a trunk over a ditch while standing on it,
  and one that steps out from under a piece with only `Advance` after. `island-i5` not looked at.
- **Fixed:** someone standing on a thing holds none of it up; what falls onto someone rests on them, and is asked again when they move
  or are gone, on a clock step too. Two more causes were behind it. The upright sawn faces of the halves counted as something to lie on;
  how level a face is, is now asked. And a piece could slide into its neighbour, because only the ground was asked on the way. Tests:
  `a_trunk_sawn_over_a_ditch_goes_down_with_who_stands_on_it`, `what_lay_on_someone_falls_as_they_walk_off`.

### G9. Pebbles stay hanging in the air where the shovel lowered the lawn — fixed 2026-12-27

- **Step:** 2.22, as a tiny at the edge of the ditch. **Seen:** 2026-12-24, picture `1798113554.png`: three
  pebbles over the lawn, each with its shadow below it. A tuft of grass at the edge of the ditch seems to
  hover too (not measured).
- **Expected:** a pebble goes with the soil it lies in, or lies on the lowered ground.
- **Measured (`2.plateau`, a square of 30 cm at 44.67, 39.67, at the size of the tiny):** no lump over air
  without the ditch, three with it, all stone, with 2.5 to 5.5 mm of air under them.
- **Cause:** the garden's pebbles (`ground`, `areas/garden/area.rs:221`) are stone in the terrain itself, 4
  to 12 mm in radius, half sunk. The shovel takes soil and leaves stone (`Edit::only`), so the soft rim of
  the brush (`blend`, here 32 cm wide) lowers the lawn under them. Loose terrain does not fall.
- **Fix wanted, to be decided:** a shovel takes stones much smaller than its brush along with the soil.
  To be done together with G1: once the shovel leaves stone whole, more and larger pebbles would hang.
- **Fixed:** so decided. A stone no wider than a quarter of the brush, with no rock under it, goes with the
  soil it lies in (`small_lumps`, `loosened` in `engine/src/edit.rs`). Test:
  `no_pebble_hangs_where_the_shovel_lowered_the_lawn` (`engine/tests/tools.rs`).

### G10. Sitting, the thighs come through the t-shirt — fixed 2026-12-28

- **Step:** 3.1. **Seen:** 2026-12-24, picture `1798113927.png`, a person on the garden bench: the hem hangs
  straight down as when standing, runs in between the thighs, and the jeans stick out through it. The
  hands also hover over the seat and the thigh instead of resting on them.
- **Expected:** the hem lies on the lap.
- **Cause, likely (not checked in the model):** the lower edge of the shirt follows the trunk only, not the
  thighs, in the skin weights of `play/src/figure.glb` (made by `play/figure/make_figure.py`).
- **Fix wanted:** give the hem part of the thighs' weights, or a shape for sitting. Only looks: nothing in
  the world's state changes.
- **Fixed:** the t-shirt has two bones of its own at its hem (`play/figure/lap.py`, run on `figure.glb` after
  `make_figure.py`), turned up as far as the thigh under each holds the cloth (`figure::lap`), and a seated
  body's hands are laid on its thighs, palms down, wherever the thighs are (`pose::Arm::on_lap`, for made
  characters from their own arms). Test: `the_hem_lies_on_the_lap_and_hangs_down_when_he_stands`; pictures.

### G11. A bench placed on uneven lawn hovers at one end and is sunk in at the other — fixed 2026-12-28

- **Step:** 3.1. **Seen:** 2026-12-24, picture `1798113983.png` (left end, from the front);
  `target/hand/3.jsonl`, `Place` at seq 4090, yaw 0, at 33.633, -0.072, 44.261.
- **Expected:** it stands on its legs: leaning with the lawn, or level with no leg in the air.
- **Measured (replay):** the legs at the end seen on the left (x 34.31) end 6.2 cm (front) and 4.4 cm (back)
  above the lawn, those at the other end (x 32.95) are 7 cm in it. The lawn falls 13 cm along the bench.
- **Cause:** an element is placed upright with its origin at the point aimed at (`World::place`,
  `engine/src/live/action.rs:1379`), whatever is under its feet, and placing asks no support: `Settle`
  has nothing to do. So it `rests_on` the terrain by the end that is sunk in.
- **Fix wanted, to be decided:** set down what is unrooted on the ground under its feet: turned to the
  slope where that is gentle, else on its highest foot, then let fall as a dropped thing is. The ghost
  shows the same. A test that places a bench on a slope and measures under each leg.
- **Fixed:** what is loose is stood on its feet before it is placed (`World::stand`, `engine/src/live/feet.rs`):
  turned as the ground under them slopes, up to 1 in 2; steeper, or where its weight would not be held,
  upright on its highest foot, as it does not fall by itself. The ghost, the others' view of it and the
  click all use it; aimed at water or a wall it goes where it is aimed. The `Place` says the turn, so
  old recordings replay as they were. Tests `engine/tests/standing.rs`: the tester's bench on its four
  legs (within 3.5 cm, was ±7), and every loose element on that slope, asked again, stays.

### G12. A cut level with a face leaves that face on the other piece as a flat sheet, which weighs 27 kg — fixed 2026-12-27

- **Step:** 3.3. **Seen:** 2026-12-24, picture `1798114096.png`; `target/hand/3.jsonl`, second cut at seq
  14727 (`Settle` to 14735): bench sawn through the middle, then one half (2) sawn again, aimed at the seat.
- **Expected:** the seat stays with its legs; the other piece is the back alone.
- **Measured (replay):** the cut is level at 0.46 m, exactly the top of the seat. The lower piece 4 (seat
  and legs) is right, 11.81 kg. Piece 5 is the back **and** the top faces of the three planks, 0.30 m²
  without any thickness. It says 31.53 kg; the half was 16.17 kg, so it should be about 4.4 kg. Piece 5
  lies through the seat of piece 4: the sheet passes through it, and 0.1 litre of real wood is shared too.
  Pieces 3 and 4 only look crossed: they share nothing.
- **Cause:**
  - The plane: `choose_cut_plane` cuts through the point aimed at, across the longest side. The half is
    taller (0.91 m) than long (0.77 m), so the cut is level (as in G6), and any aim at a flat top gives a
    plane in that face.
  - The sheet: `clip_component_one_plane` (`engine/src/cut.rs:1053`) keeps a triangle whose three corners
    lie in the plane, for both pieces, also when nothing of that part is beyond the plane
    (`has_strict_inside` only guards the cap).
  - The weight: `ObjectPhysics::compute` (`engine/src/cut.rs:132`) sums volumes from the origin, which holds
    for closed meshes only: 0.30 m² x 0.46 m / 3 x 600 kg/m³ = 27 kg too much.
- **In the window too (3.5):** carried, piece 5 reads 32 kg and piece 4 12 kg (`Grab` at seq 19751 and 21566),
  together 44 instead of 16. Pictures `1798114175.png` (the sheet from the side, seen by a tiny) and
  `1798114250.png` (the pieces side by side).
- **This is the fault suspected as S1** (33 to 35 kg from a half of 17 kg).
- **Fix wanted:** keep nothing of a part that has nothing beyond the plane, and faces in the plane only
  with the piece they close. A test that cuts a box in its top face, and one that the pieces of any cut
  weigh together what the whole did. Then look again whether the pieces still end up in each other.
- **Fixed:** a face level with the cut stays with the piece whose solid it closes, and what has nothing
  beyond the plane leaves nothing there (`clip_component_one_plane`, `nothing_beyond` in `engine/src/cut.rs`).
  Replayed, the pieces weigh 16.17 kg together, as the half did, and share no wood. The test over every element
  (`the_pieces_of_any_cut_weigh_what_the_whole_did`, `engine/tests/cuts.rs`: cut level with its faces and between
  them) found more, mended too: a ring sawn across had its hole filled (the round door's frame came out 340 kg
  heavier), a wheel's tyre was left open, and pieces under a cubic centimetre were weighed by their box. The
  bench: `a_bench_sawn_level_with_its_seat_leaves_the_seat_with_its_legs`.

### G13. Sitting on a low seat, the feet go through the floor (boat, tipped bench) — fixed 2026-12-28

- **Step:** 3.4. **Seen:** 2026-12-24, pictures `1798114336.png` (one foot in the lawn) and
  `1798114347.png` (both), a person on each half of the sawn bench. A half has two legs left and lies
  tipped on its sawn end, which is right; its seat is then only about 20 cm above the lawn.
- **Again at 3.6, where it always shows:** picture `1798114521.png`, on the rowboat's rower's seat: both
  shoes are gone through the floor boards. The seat is 0.475 m high, the floor 0.22 m
  (`elements/boat/element.rs`), so 25 cm; the pose sits as on the bench (46 cm). The hands are not on the
  oars either (standing still; not looked at while rowing).
- **Expected:** the feet stay on the ground, the knees bend more.
- **Cause:** the figure leans with its seat (`play/src/figure.rs:431`), and its feet are fitted to the ground
  only when it does not sit (`b.seat.is_none()`, `play/src/figure.rs:546`).
- **Fix wanted:** fit the feet to the ground when sitting too. Only looks. Can go with G10.
- **Fixed:** whoever sits has the floor under each foot looked for from their seat down, in the frame the seat
  leans in (`pose::Motion::follow_floor`, `Body::floors`): the feet stand on it, a little further out and
  the knees higher the lower the seat is, and hang over one too far below. For made characters and the
  other players too. Rower's seat: soles 17 cm in the boards before, on them now. Test:
  `the_feet_of_one_who_sits_low_stand_on_the_floor` (three bodies, boat and bench).

### G14. `C` always takes the board on the ground, never the seat on legs next to it — fixed 2026-12-27

- **Step:** after 3.5. **Seen:** 2026-12-24, picture `1798114423.png`: seat piece 4 sawn again (seq 32683)
  into 6 (two legs with a strip of seat 19.5 cm wide, 5 kg) and 7 (a board 57 cm wide, no legs).
  `Sit` at seq 33035 and 33478 both went to 7; at 33478 the person stood **on** piece 6, 1.6 m from there.
- **Cause, two things:**
  - The bench declares two seats, each one point. A piece keeps a seat only if it holds that point
    (`revalidate_affordances`, `engine/src/cut.rs:802`); the point (x -0.38) is on the board. So piece 6
    offers no seat, as made.
  - `C` first tries every offered seat within 1.7 m of the feet (`play/src/main.rs:2182`), and only if there
    is none sits down on what is at knee height. Neither the aim nor what one stands at counts.
- **To be decided:** whether so narrow a strip should be a seat. Whichever way, `C` should prefer what is
  aimed at, or nearest in front, and not carry the player 1.6 m to a board behind them.
- **Fixed:** `C` means the seat of what is aimed at, else the nearest before one or within arm's length, never one further off behind (`World::seats_meant`); else what is at knee
  height. What was decided while fixing: so narrow a strip offers no seat of its own. `the_seat_meant_is_aimed_at_or_before_one`.

### G15. The pond stands inside the amphibious car, and in the rowboat when it tips — fixed 2026-12-27

- **Step:** 3.6. **Seen:** 2026-12-24, picture `1798114568.png`; `target/hand/3.jsonl`, `Place` at seq 48345,
  nobody in it. The rowboat beside it is dry.
- **Expected:** a hull that floats is dry inside.
- **Measured (replay):** at rest the water stands at 0.566 m of the car's own height, inside as outside; its
  floor is at 0.46 m. So 10 cm of water over the floor, more with a driver.
- **Cause:** the pond's surface goes on through whatever floats in it; nothing takes the water out of a hull.
  Its weight is right: it floats by its `Part::hull` (`elements/amphibian/element.rs:114`), closed, so it does
  not fill or sink. The rowboat only looks dry because its floor boards were laid above its water line
  (0.22 m against 0.14 m, `elements/boat/element.rs:65`).
- **The rowboat too:** picture `1798114615.png`, the person standing in the bow: it dips, as it should, and
  the pond covers the floor there. The floor has 8 cm to spare, so about 3 degrees of tilt are enough.
- **Fix wanted, to be decided:** take the water out of what a hull encloses, for drawing and for `sample` (a
  passenger wades else), which serves every boat a player makes; or only lift this car's floor over its
  water line, which is quick but helps neither the tipped rowboat nor the next hull.
- **Fixed:** the first. What a hull's walls and floor enclose is found from its element's solid, within its
  `Part::hull` (`engine/src/hull.rs`): no water stands there for who sits in it (`Combined::sample`), and none
  is drawn there (`play/src/surface.wesl`, the four nearest hulls), however it tips. Test over every element
  that has a hull: `no_water_stands_in_a_hull` (`engine/tests/water.rs`).

### G16. Oars and rotor blades pass through things — fixed 2026-12-28

- **Step:** 3.7. **Seen:** 2026-12-24, picture `1798114615.png`: the port oar's blade reaches into the
  stern of the amphibious car.
- **Cause:** oars are shown only, "never solid" (`elements/boat/element.rs`, meshes 2 and 3), as are the
  car's wheels and propeller. Only the hulls bump. The copter's rotor blades go through the garden wall in
  the same way (3.10, `1798115070.png`).
- **To be decided:** leave it, or let an oar lift or fold where something is in its way (only looks).
- **Fixed:** decided by the user (2026-12-27): they do not, but through water, cloud and leaves. The disc a
  rotor or a propeller sweeps is of its body as to what is about it (`vehicle::blades`): it stops at a
  wall, and one put down through something presses itself out. An oar gives way: with anything solid in
  its way it is shown lifted or swung about its oarlock by as little as clears it
  (`World::oars_aside`, `engine/src/live/oars.rs`); its boat goes where its hull goes, as before. Tests
  `a_rotor_stops_at_a_wall`, `an_oar_gives_way_to_what_is_in_its_way` (`engine/tests/vehicles.rs`).

### G17. A boat that runs into another craft stops dead and does not move it — fixed 2026-12-28

- **Step:** 3.7. **Seen:** 2026-12-24, picture `1798114690.png`; `target/hand/3.jsonl`, rowing from about seq
  61094: the boat reaches the side of the amphibious car at about seq 61700 and stands still at
  20.19, 36.60 from then on, though rowed on. No line after that moves the car (element 9).
- **Expected:** the hit car, afloat with nobody in it, is pushed off and drifts; the boat loses speed.
- **By the masses in the log** (boat with rower 611 kg, car 941 kg): stuck together, both would go on
  with 0.39 of the boat's speed, about 0.2 m/s from 0.6.
- **Cause, made so:** a step that would go into another body "is not taken, and what it was moving into it
  with is taken away" (`engine/src/live/vehicles.rs:16`). It goes nowhere: the other body is a wall, and is
  not even woken. `push_vehicle` (`:307`) exists, but only `Shove` uses it (`engine/src/live/objects.rs:282`).
- **What holds here:** the boat's bow does not go through the car (but see G18, the other way round).
- **Fix wanted:** hand the push taken away to the other body by their masses, at the point of contact (so it
  turns too), and wake it; the same for what floats and is no craft (a log). It changes what recordings
  give: `engine/tests/machines.rs` is recorded again. Whose craft it is may matter in shared worlds (V).
- **Fixed:** what a body of parts goes toward and meets is given its share of the push where they meet, by
  how heavy the two are, turns with it, and wakes (`Struck`, `World::push_struck`); what is afloat and no
  craft (a log) drifts on and slows. It is a wall as before to one who may not carry it off (locked,
  another's where that is kept), and to what goes away from it. Replayed, the tester's boat goes from
  0.72 to 0.32 m/s and the car is pushed 0.66 m. Tests `a_boat_pushes_off_the_craft_it_runs_into`,
  `a_boat_pushes_off_a_log_afloat`, `a_locked_craft_is_not_pushed_off`. The recordings of
  `engine/tests/machines.rs` are made again.

### G18. The amphibious car driven into the rowboat is stuck in it for good — fixed 2026-12-27

- **Step:** 3.8. **Seen:** 2026-12-24, picture `1798114909.png`; `target/hand/3.jsonl`, full ahead into the
  boat's side from about seq 90622; the car last moved at seq 90741. Reverse at 90807, 90967, 91195, 94394
  and more does nothing, without the brake.
- **Expected:** it stops, or pushes the boat (G17), and reverse takes it away.
- **Measured (replay, the same place to the millimetre):** the car's nose is 6 degrees down and in the boat's
  side: the lower edge of the boat's side is up to 11 cm inside the car's bow, the car's bow up to 4 cm
  inside the boat. So the hulls do go into each other here, against 3.7 and I0.
- **What frees it (replay):** reverse for 10 s does not; getting out, waiting and trying again does not;
  rowing the boat away, back or on, does; removing the boat does.
- **Cause, as far as seen:** each `Drive` from then on gives `parts` 0 and `medium` 0, so no step is taken at
  all (`World::advance`, `engine/src/live/vehicles.rs:812`). A step is taken whole or not: the water pushes
  the ducked nose up into the boat, that part of the step is refused, and the way back with it. Not looked
  at: how it got 11 cm deep past `PEN_HARD` (1.9 % of its size, 6 cm). Perhaps the bodies' points (`others`)
  are too few along the boat's lower edge.
- **To reproduce:** `target/hand/keep/g18-stuck.jsonl` (the lines up to the stuck place) and `g18-stuck.rs`
  (put it in `engine/examples/` and give it the file). `target/` is not in git: make a test of it first.
- **Fix wanted:** a body in another can always leave the way it takes no deeper, sliding along what it
  touches; the edge asked densely enough that it does not get so deep. With G17.
- **Fixed:** a step refused is tried again with what goes into things taken away at all the points that stop it at once, so a body slides along what
  it touches and can leave the way it came (`World::advance`). The other body's points are asked closer together (4 % of its size), and push
  back like its own: the car was only kept from going deeper there, so the water pinned it on the boat's edge. And a point that is through more
  than half of a thin hull is pushed back the way it came, not on through it (`met`, `engine/src/live/vehicles.rs`). 192 rams, a car and
  a boat against the boat from all sides, all come free; the edge goes 9.4 cm in at the most, before 22 cm. Tests:
  `a_car_driven_into_a_rowboat_backs_out_of_it` (the pose of this recording), `a_car_that_rams_a_rowboat_can_always_back_off`. That the other
  craft gives way is G17, still open.

### G19. The copter hangs in the air from one arm caught in the top of the garden wall — fixed 2026-12-27

- **Step:** 3.10. **Seen:** 2026-12-24, pictures `1798115108.png` and `1798115120.png` (hanging),
  `1798115070.png` and `1798115091.png` (first touches); `target/hand/3.jsonl`, still at 37.40, 1.52, 8.19
  from seq 115052 on. The top line says 0.6 to 1.1 m/s meanwhile, though it does not move.
- **Expected:** touching the wall, it stops or slides along it; with the lever down it tips off and falls.
- **Measured (replay, the same place):** the hub at the end of one arm (local 1.25, 0.94, -1.25) is 4.4 cm in
  the stone of the wall's top, nothing else touches. Held for 6 s each: `S`, both arrows, turning and
  getting out move it by 0 to 20 cm at most and it hangs again; `W` lifts it off within 3 s.
- **Cause:** as G18: the step is refused whole (`parts` 0, `medium` 0 in each `Drive`), so one small part of
  it in something holds all of it, against its weight too. The list calls "one that is wedged in may stay
  wedged" no fault; hanging in the air from 4 cm is one.
- **To reproduce:** `target/hand/keep/g19-copter.jsonl` and `g19-copter.rs`, as in G18 (here with the
  `Advance` lines: the copter's lever reads the clock).
- **Fix wanted:** with G18. Speed shown should be nought when no step is taken.
- **Fixed:** with G18: the copter tips off the wall and falls. When a body cannot move at all, its speed is nought, and so is what the top line says.
  Test: `a_copter_caught_by_one_arm_tips_off_the_wall`, the lever down, turned, and left alone.

### G20. After the island recording the person walks at a tiny's pace — fixed 2026-12-27

- **Step:** 3.11. **Seen:** 2026-12-24, picture `1798115457.png`; `target/hand/r1.jsonl` from seq 403 on: with
  the keys held, 5.8 cm a second. The person looks stuck.
- **Expected:** the Strong Person (1.85 m) walks at 1.02 m/s and runs at 2.68 m/s.
- **Cause (confirmed by replaying with one body, as the window does):** the window has one body for all the
  players of a recording. In line 2 bea becomes the Nimble Tiny, which gives that body the tiny's profile;
  `follow` (`play/src/replay.rs:61`) then puts back only ann's place, size and yaw. The body handed over is
  1.85 m tall with the tiny's walk (2.1 cm/s), run (5.8 cm/s) and radius (2.4 mm instead of 33 cm), so it
  may also slip into gaps. Only a recording with several characters does this: the hill house one does not.
- **Way round:** `J` twice (Badger, then yourself, 1.70 m): walks 1.36 m/s, checked from the same spot.
- **Fix wanted:** while replaying, give the body the profile of the line's own player each time
  (`World::sync_body_profile`, `engine/src/live/characters.rs:95`), with a test on this recording.
- **Fixed:** while replaying, the window's body is the line's player's own, with the character they play (`follow`, `play/src/replay.rs`). Test:
  `the_window_is_each_player_of_a_recording_with_their_own_character`, on the island recording.

### G21. A felled crown stays up on one bough after the piece it leaned on is carried off — fixed 2026-12-27, see R2

- **Step:** 3.12. **Seen:** 2026-12-24, picture `1798115703.png`: the island's oak, its short trunk level in
  the air.
- **Expected:** with the middle piece of the trunk gone, the crown tips until its trunk is on the ground.
- **Measured (replay of `engine/tests/corpus/machines/island.jsonl`):** crown 5 (325 kg) touches the ground
  with one bough tip only, at x 1355.35; its middle is at x 1354.07, 1.28 m to the trunk's side of that. The
  sawn end is 47 to 78 cm up. Leaves are not solid and reach 67 cm into the ground. Settling 12 times
  more changes nothing. Picked up and put down at the same place it does tip: sawn end 1 to 23 cm up.
- **Cause:** after the second cut (line 8) it leaned, 2.8 cm off, against the middle piece 4, which lay on the
  stump. The graph only has 4 resting on 5, not 5 leaning on 4. Piece 4 is then carried 36 m off (lines 9 to
  11). `drop_held` (`engine/src/live/objects.rs:143`) moves it with `release_held` first and calls
  `shaken` after, and `shaken` (`falls.rs:345`) looks for neighbours around the piece's **new** place. So what
  leaned on it at the old place is never asked again. `depart` (`shared.rs:618`) has the same order.
- **To reproduce:** `target/hand/keep/g21-crown.rs`.
- **Fix wanted:** ask the neighbours of the old place, best already when the piece is picked up. A test on
  this recording: after line 11 the crown stands on more than one point under its middle. The fix changes
  what the recording comes to, so its kept hash must be replayed and pinned again.
- **Fixed:** what a thing held up, or was leaned on by, is asked again as soon as it is picked up. Picked up in the middle of its own fall
  and undone, it falls on. Set back with `Return` it lies as it did, or, if something changed there
  meanwhile, is asked again how it stands, from the nearest free place. Tests:
  `put_back_it_lies_as_it_did_or_falls_if_what_held_it_has_gone`,
  `a_felled_tree_sawn_to_pieces_leaves_nothing_hanging`, `taken_up_as_it_fell_and_undone_it_falls_on`; the kept `island.jsonl` is recorded again.

### G22. Taking a picture wipes the line one wanted to picture — fixed 2026-12-27

- **Step:** 4.1. **Seen:** 2026-12-24, picture `1798121544.png`: only `screenshot: …` at the top left.
- **Cause:** `F12` tells its path with `player.say` (`play/src/main.rs:2854`), and there is room for one
  message only, so it replaces the reading of `Shift+I`, which stays 4 s, before the picture is taken.
- **Fix wanted:** print the path to the terminal, or say it after the picture is taken, under the other line.
- **Seen again at 7.3 (2026-12-25):** `Shift+I` at the willow, then `F12`: picture `1798222331.png` shows no reading.
- **Fixed:** the path is said once the picture is taken, below what is read then, and printed in the terminal; the picture shows the reading (`Player::note`).

### G23. A wick taken out of the pond goes on soaking while it is carried — fixed 2026-12-28

- **Step:** 4.8. **Seen:** in the recording only, `target/hand/4.jsonl`, wick 11: placed at tick 35471, picked
  up half a second later (35502), put down on the lawn at 35577.
- **Expected:** taken out before a second is over, it dries without having soaked (`elements/wick/element.rs`).
- **Measured (replay):** at tick 35532, in the hands, it becomes "soaked" (count 1). On the lawn it reads
  "dry", so only the count shows it.
- **Cause:** what is carried stays at its old place for the engine until it is set down. G21 has to do with
  the same: what leaned on it hears of it only then.
- **Fix wanted, to be decided:** a carried thing senses nothing, or senses where it is held.
- **Fixed:** what is carried is in no water and against nothing, whatever is where it was picked up
  (`World::observations`), and hears of it the tick it is picked up; a save, which has no hands, has it
  feel again where it lies. Test: `a_wick_taken_out_of_the_water_dries_in_the_hands`.

### G24. With the stone dug away the oak still does not grow: "growth probe budget exceeded" — fixed 2026-12-27

- **Step:** 5.5 and 5.6. **Seen:** 2026-12-24, picture `1798123683.png`; `target/hand/5.jsonl`, two strokes of
  1.08 m (seq 12488 and 12584), then `0` six times, refused each time.
- **Expected:** the stone gone, the sapling grows up after `0`, as step 5.6 says.
- **Measured (replay):** no stone is left at any of 588,000 points, 4 cm apart. But where it was the world's
  distance to the nearest surface is as little as 3.1 cm, in clear air. The same with a stroke of 1.3 m or
  more: at least 5.7 cm, and it grows.
- **Cause:** `clear_ground` (`engine/src/live/growth.rs:522`) proves the new wood's boxes free by that distance,
  halving each box it is not sure of, 2,048 askings at most. Where an added thing is carved away
  again the distance stays small although nothing is there, so the boxes get tiny and the askings run out.
- **Fix wanted:** a carve that leaves nothing of a thing should not leave its trace in the distance; or the
  small boxes are asked for being inside, not for how far. And words a player understands instead of
  "growth probe budget exceeded". A test: the trial's stone taken away by these two strokes, then the oak grows.
- **To reproduce:** `target/hand/keep/g24-trial.plateau`, `g24-trial.jsonl`, `g24-stone.rs`.
- **Fixed:** growing asks whether the new wood is in anything, not how far it is from it, so a carved-away stone leaves no trace
  (`engine/src/live/clearance.rs`). In this recording the oak grows. The reasons are words a player understands. Test:
  `an_oak_grows_where_a_stone_was_carved_away_by_hand`, the two strokes in the trial.

### G25. Undoing a stroke empties the trial's puddles — fixed 2026-12-27

- **Step:** 5.5, found while looking into G24 (replay, not seen by hand).
- **Measured:** one `Undo` of a carve in the air leaves no water body in the world (2 before, 0 after). Both
  puddles are gone, and the sapling waits for water for ever, with no reason shown.
- **Cause:** undo works all water out again from the edits (`WaterLog::recompute_from_edits`,
  `engine/src/water.rs:428`, called at `engine/src/live/action.rs:1512`). Water that no edit made, such as
  the puddles the trial writes into its world, is forgotten. Ponds of an area are not kept there.
- **Fix wanted:** begin from the water the world was opened with. A test: carve and undo in a trial.
- **Fixed:** undo and redo begin from the water that no stroke made (`WaterLog::given`, `engine/src/water.rs`). Test:
  `undoing_a_stroke_leaves_the_puddles_it_did_not_make`.

### G26. Dug beside a puddle on a slope, the water spreads and stands above the lawn like a block — fixed 2026-12-27

- **Step:** 5.7. **Seen:** 2026-12-24, picture `1798124144.png`; `target/hand/5.jsonl`, seq 128337: a stroke of
  34 cm meant for the oak's trunk met the ground at the puddle's edge.
- **Expected:** water fills the hole up to its lowest rim, and no more.
- **Measured:** the puddle's level is 0.113 m. The lawn about the hole is at -0.056 to -0.088 m, so the water
  stands 17 to 20 cm above it with upright sides. It reaches 51 cm from the hole's middle, the hole 34 cm.
- **Cause:** what is dug by water becomes a basin at that water's level (`WaterLog::flood_from_seed`,
  `engine/src/water.rs`), its shape the stroke's widened by its blend and 15 % of its radius (`from_edit`), to
  close the seam in a level pond. Nothing asks whether the ground about it is as high as the water. In
  `WORLD_PLAN.md`: "water flows nowhere today". The trial's puddles show the same from the start (S3):
  a level box set into a slope.
- **Fix wanted:** a basin holds water only up to the lowest ground on its rim. Not looked into: whether an
  outlet dug from the garden's pond down a slope does the same.
- **Fixed:** each stroke holds water only up to the lowest ground on its rim, or to the water in the hole it
  runs over into (`WaterLog::flood_from_seed`, `levels` in `engine/src/water.rs`), so an outlet dug down a
  slope holds a lower pool at each stroke. Water still flows nowhere: a pond keeps its level however much is
  let out. The trial's puddle (S3) is dug into the ground, its water level with the lowest of its edge; it had
  also been measured from 100 m up, up to 10 cm too high. Test:
  `a_hole_dug_beside_a_puddle_on_a_slope_holds_water_to_its_lower_edge` (`engine/tests/water.rs`).

### G27. For a second a trial says "growth needs a rooted body" of an oak that is rooted — fixed 2026-12-27

- **Step:** 5.8. **Seen:** 2026-12-24, picture `1798124220.png`: at 2376.7 s the sapling under the stone, as the
  *other* oak was felled; 1.2 s later its true reason is back.
- **Cause:** `plan_growth` (`engine/src/live/growth.rs:376`) gives the one reason for several things, among
  them that the world is still settling (`unsettled`).
- **Fix wanted:** no reason shown while the world settles, or its own.
- **Fixed:** while something falls or comes to rest, that is the reason it gives: "something is still falling or coming to rest" (`plan_growth`).

### G28. `F9` in a trial begins again, but keeps the clock running, and as fast as before — fixed 2026-12-27

- **Step:** 5.9. **Seen:** 2026-12-24, `target/hand/5.jsonl`, `F9` at seq 179768, 200812, 207974, 209309 and 209513.
  With the clock at 4x the oak was full grown half a second after it, and the tester tried again and again.
- **Worse at 64x** (picture `1798124928.png`): `F9` then seems dead. By the log it began again each of more than ten
  times, but at 3,840 ticks a second the oak is full grown within a few frames.
- **Expected:** as when the trial is opened: set out afresh, the clock stopped, so nothing is missed.
- **Cause:** the speed is set when the trial is opened only (`play/src/trial.rs:78`). `F9` puts the world back, and
  `ask` (line 100) clears what was told, but not `speed`. `.` then goes one step faster still.
- **Fix wanted:** beginning again sets the speed to what it is on opening.
- **Fixed:** `F9` sets the clock's speed back to what it was when the trial was opened (`Trial::again`, `play/src/trial.rs`). Tested there.

### G29. `R` after `O` does not turn the platform, it loses its fit — fixed 2026-12-27

- **Step:** 5.14. **Seen:** 2026-12-24, pictures `1798124711.png` and `1798124928.png`, both decks alike;
  `target/hand/5.jsonl`, the second placed at seq 217386 without any turn.
- **Later** the tester did turn it by `R`, `R`, `O`, click (seq 970698).
- **Not known:** what was pressed the first time, keys are not in the log. By the code `R`, `R`, `O`, click turns it; `R` before `P` or after the click
  does nothing to it, and `R` after `O` throws the fit away (`play/src/main.rs:1340`).
- **Fix wanted:** `R` and `T` turn a fitted deck about its anchor, and the line says by how much. Fitted, it does not
  show the turn now.
- **Fixed:** `R` and `T` turn what is mounted at an anchor about it, and the line shows the turn (`PlaceMode::turn`); what is fitted to an opening or hung on a wall is let go of by them,
  as before. `a_snap_is_turned_about_its_anchor_and_let_go_of_once_placed`.

### G30. The oak does not grow while anyone stands anywhere under its crown to be — fixed 2026-12-27

- **Step:** 5.15. **Seen:** 2026-12-24, pictures `1798125478.png` to `1798125609.png`; `target/hand/5.jsonl`: `0` at
  seq 980473, 0.64 m from the trunk's middle, refused ("growth space occupied"); at seq 980839, 2.98 m off, it grew.
- **Right in it:** it never grew through the tester, tiny or person.
- **Measured:** a person must be 1.05 to 1.15 m from the trunk's middle, 1.35 to 1.5 m on a diagonal; a tiny 0.8 to
  0.9 m, on a diagonal 1.05 to 1.15 m. The ground under the boughs stays free, so nearer would do.
- **Cause:** `occupied_except` (`engine/src/live/growth.rs:27`) asks for one box about the whole grown oak, from root
  to crown.
- **Fix wanted:** ask piece by piece, as `clear_ground` does with `solid_pieces`. And say who or what is in the way:
  "growth space occupied" does not tell the tester to step back. The words go once there is room (at 101.8 s in the
  trial), but nothing says to press `0` then.
- **Fixed:** the new wood is asked for itself, not a box about it, so one may stand under the crown beside the trunk; and it says who or what is in the
  way (`engine/src/live/clearance.rs`). Test: `who_stands_under_the_crown_but_not_in_its_wood_does_not_stop_the_oak`.

### G31. The grown oak's trunk hangs above the ground on its thin root, and a tiny cannot climb it — fixed 2026-12-27

- **Step:** 5.16 and 5.18, `grove.plateau`. **Seen:** 2026-12-24 (two pictures in the chat, none in `target/shots/`).
  Known since 2026-12-21, thread "Audit Main and Assess Next Steps"; its mending was begun there, never finished.
- **Cause:** the grown trunk, 34 cm wide, begins 5.5 cm above the planting point (`elements/growing-oak/element.rs:99`),
  on the acorn's knob of about 8 cm. On a slope the gap is wider downhill. A tiny can touch only the knob, and meets
  the trunk's underside above it. It begins there because growth may not push new wood into the ground ("growth
  meets terrain", `engine/src/live/growth.rs:542`); begun at ground level it ran out of probes (see G24).
- **Begun, not finished:** the checkout `/home/anselm/Projects/plateau-oak`, branch `oak-trunk-reaches-ground`, on the
  old `fb59111`, **uncommitted**. It helps only the sapling (a flare a tiny can climb from the ground); the grown
  trunk is as it was. By that thread 42 of 44 growth tests pass, and `engine/tests/growth.rs` there still has
  leftovers (`rand_print`, `TRACE`). Its patch still applies to `main` (checked, not applied), but the module and
  both saves must be built and pinned again.
- **To be decided, asked on 2026-12-21 and not answered:** (1, recommended) a rooted tree may grow into the solid
  ground beneath it, never into a tunnel, a body or another thing; (2) a tiny may climb a hold within reach without
  touching the wood; (3) bury the full trunk's foot from the planting on.
- **Decided by the user, 2026-12-27:** (1).
- **Test wanted:** a tiny on the ground climbs the grown trunk.
- **Fixed:** as decided, (1): what is rooted may grow into the solid ground at its foot, never into a hollow, a body or another thing
  (`engine/src/live/clearance.rs`). The oak's and both willows' trunks begin 19 cm under the ground at every stage, the sapling's shoot too, and their
  hold reaches down to the ground. A new law asks it of everything that grows (`laws::foot_in_the_ground`, in `plateau check-element`). Tests:
  `a_tiny_on_the_ground_climbs_the_grown_trunk_from_any_side_and_on_a_slope`, `whatever_grows_stands_in_the_ground_at_every_stage`,
  `an_oak_does_not_grow_into_a_tunnel_under_it`. The modules are new: a save made with the old oak, as `target/hand/grove.plateau`, wants
  `--accept-changed-modules`.

### G32. A tiny has to meet a rope to about a millimetre, or slides past it — fixed 2026-12-27

- **Step:** 5.18, in `target/hand/rope.plateau` (sapling with deck, rope and house, the oak paused). **Seen by hand:**
  2026-12-24, `target/hand/5c.jsonl`: at the rope from about tick 1500, on it for good only at tick 6982: some 90
  seconds and 16 slips (one from 8 cm up), then up in 14 s and on to the deck.
- **Measured** with the engine: a tiny set 5 cm from the rope, `W` held, never turned. Straight at it, it is on the deck after 18 s. From the
  east, 1 mm to the side is already too much; from 45 degrees and from the side 1 mm works, 2 mm does not.
  It slides round the rope and walks on, though the rope offers its hold there (`holding`). From under the deck
  (west) it climbs and stops beneath it.
- **Cause, as far as read:** the hold reaches 1 cm, but climbing also needs the body pressed against something solid,
  and a round rope 4 mm thick turns the body aside (`engine/src/body.rs`, about line 425). Not looked into further.
- **Fix wanted:** whoever walks towards a hold within its reach is drawn to it and climbs. This touches option 2
  of G31, but keep to holds, so that nobody climbs air.
- **Fixed:** who walks forward towards a hold within reach is drawn to it (`Body::step`), and climbs. Only to holds, so nobody climbs air. Test:
  `a_tiny_who_walks_towards_the_rope_a_little_beside_it_is_drawn_to_it_and_climbs`.

### G33. A sawn oak stays standing on its stump, held by the 44 g deck on its bough — fixed 2026-12-27, see R2

- **Step:** 5.20, done in `target/hand/rope.plateau` after the oak had grown. **Seen:** 2026-12-24, picture
  `1798126605.png`; `target/hand/5c.jsonl`, seq 14295 and 14582: sawn through at 0.45 and 0.82 m, both times it stands.
- **Expected:** a sawn tree goes over the way one faces (`WORLD_PLAN.md:407`), and what rests on it with it.
- **Measured (replay):** the top, 68 kg, leans 0.9 degrees and stops; after the second cut (56 kg) 6 degrees. With
  rope and house taken off before the cut it is the same; with the deck off too, it falls right over (83 degrees). In
  `grove.plateau`, sawn from eight sides at 0.5 m: from five it falls, facing +x, -x and (-x, +z) it stops at 11, 2
  and 4 degrees.
- **Then for good:** with the deck taken away afterwards the top still stands. The push of a cut is given
  once, and at rest on its broad cut it does not lean over its edge.
- **Cause:** `fall` (`engine/src/live/falls.rs:1277`) turns the tree alone, and its `tip` stops at the first thing it
  meets, whatever that weighs. The deck lies on the bough: if that end rises, it meets the deck at once. Growth moves
  such riders along (`assemblies`), a fall does not.
- **Also:** the message says "Growing oak fell" of a lean of 1 degree.
- **Fix wanted, to be decided:** what rests on or is tied to a falling thing goes with it, or at least is pushed aside
  if it is light; and a push that was stopped is kept until what stopped it has gone. Test: the oak
  with deck, rope and house sawn from eight sides, down from each.
- **To reproduce:** `target/hand/keep/g33-saw.rs` (with `rope.plateau` and `g33-saw.jsonl` there) and
  `g33-eight-ways.rs`.
- **Fixed:** what only a loose thing on it, or beside it, would stop in its fall takes that along, if it does not stand without it. A push
  that is stopped is not the end: the piece is asked again without it, so nothing stays leaning in the air. Test:
  `a_sawn_oak_goes_over_with_what_lies_on_its_boughs`.

### G34. A lake placed on a slope leaves the turf hanging over its bank like a roof — fixed 2026-12-27

- **Step:** 6.2, as a tiny. **Seen:** 2026-12-25, pictures `1798218585.png` and `1798218607.png`;
  `target/hand/6.jsonl`, seq 17968: a lake at 0.01x at 34.461, 46.199.
- **Expected:** the bank is cut back up to the grass, open to the sky.
- **Measured** (lawn level bare, before the lake): the bank is cut to 3.2 cm above the water, the lawn on the
  upper side stands 3.5 to 4.9 cm above it. What is left is a roof up to 1.5 cm thick over a gap up to 2.9 cm
  high, 69 cm² in all. The lake before it (seq 15283), on flatter lawn, has none. Laid at 0.01x at six places
  in the garden, three have such a roof.
- **Cause:** placed by hand a lake gets no params (`play/src/main.rs:1484`, `World::lay_open`,
  `engine/src/live/features.rs:61`), so its `bank` is always the element's 4 m times its scale, less the blend.
  Only `World::lake_at`, which the game does not call, measures how high the bank must be (`bank_to_ground`).
  The tinier the lake, the more often it shows, as small lumps of the lawn are then steep hills to it.
  The same can happen at full size where the ground rises more than 3.2 m; not seen or measured apart.
- **Tried in a replay:** the same lake with `bank` 6, 8 or 12 has no roof at all.
- **Fix wanted:** `lay_open` measures the bank as `lake_at` does, at the lake's scale (`bank_to_ground` steps by
  1 m and knows no scale) and turn. Where even the highest bank (12) does not reach the grass: refuse. A test:
  a lake at 0.01x on sloping lawn, no ground above air about it.
- **To try again:** `target/hand/keep/g34-lake.rs` and `g34-lake.jsonl`.
- **Fixed:** so, for a lake or a river laid by hand at any scale and turn (`World::lay_open`); where the highest
  bank would not reach the grass the game says so and lays nothing. Test:
  `a_lake_laid_on_a_slope_is_open_to_the_sky` (`engine/tests/water.rs`).

### G35. A gap runs all round a lake between its water and its sand — fixed 2026-12-27

- **Step:** beside 6.3, as a tiny. **Seen:** 2026-12-25, pictures `1798219209.png` and `1798219258.png`: the
  water ends in an upright side, a dark crack between it and the sand (lake at 0.25x, seq 27781).
- **Expected:** the water reaches the sand.
- **Measured** across the straight side: at the water's level the water ends 6 cm (for a lake at 1x) short of
  the sand; the gap narrows downward and closes about 10 cm down. The same at 1x, 0.25x and 0.01x, times the
  scale: 1.5 cm wide and 2.5 cm deep at the lake seen, nearly as wide as a tiny is tall.
- **Cause:** `elements/lake/element.rs`: the water stops exactly at the rim (`outside_rim`), but where the
  basin meets the bank what is opened is rounded (`smooth_union`, `JOIN_ROUND` 0.3) and so reaches farther
  out than the rim; the sand (`SAND_PROUD`, 3 cm) fills only part of that.
- **Fix wanted:** let the water run out past the rim into the sand, which it is cut by anyway (`with_water`);
  not tried. Rivers have their own shape (`channel.exact`), not measured: look at them too. A test: at the water's level, no air
  between water and shore.
- **To try again:** `target/hand/keep/g35-gap.rs`.
- **Fixed:** a lake's water runs on a metre past its rim, into its sand, as a river's always has (no gap there).
  Test: `the_water_of_a_lake_and_a_river_reaches_its_sand` (`engine/tests/water.rs`).

### G36. The ghost of a fitted door shows the door as it is for no hole: too small, not where it will be — fixed 2026-12-27

- **Step:** 6.7. **Seen:** 2026-12-25, pictures `1798219624.png` and `1798219639.png` (ghost),
  `1798219644.png` (placed); `target/hand/6.jsonl`, seq 59664, 60989 and 61750.
- **Expected:** the ghost fills the hole just as the door will.
- **Measured:** the hole is 3.18 m wide, the door placed fills it. The ghost is the door made for no hole:
  frame 2.26 m wide, standing on the sill, so it hangs low in the hole with a wide gap above.
- **Cause:** known (`WORLD_PLAN.md`, "Still open in I"). `preview_mesh_for` (`play/src/place.rs:357`) shows
  `CompiledElement::preview_scene`, the scene given no params, kept by module alone. The snap knows the
  right ones (`FittedSnap::params`), but only the click uses them. `island-i5` is the same.
- **Fix wanted:** make the ghost's scene with the snap's params, once per fit (`O`), kept until the fit
  changes. The bridge and all else that takes params gain by it. The document says a green ghost: a fitted
  one is yellow, see D18.
- **Fixed:** the ghost is made with the params of the fit (`preview_mesh_for`, `play/src/place.rs`), kept by module and params, and others
  in a shared world see the same one. Test: `the_ghost_is_made_for_the_hole_it_fits` (`play/src/place.rs`).

### G37. Where in the hole one aims decides how deep and how turned the door is fitted — fixed 2026-12-27

- **Step:** 6.7. **Seen:** `target/hand/6.jsonl`: one round hole, tried three times from the same place.
- **Measured:** aimed at the roof on the right (seq 59664) and at the left side (61750): door at the front (z 37.5),
  facing out. Aimed at the right side (60989; picture `1798219624.png`): 1.5 m farther in (z 36.0) and
  turned by 39 degrees, "1.30 m deep, you do not fit in". The tester took that one back.
- **Perhaps:** the hole was carved with two spheres; where they meet there is a narrower place inside, which
  is also a rim. Not looked into.
- **Wanted, to be decided:** the rim nearest the player, or facing them, first.
- **Found:** in a hole made of balls the opening was measured across the way one looked, so that aim turned it, and the narrow place between
  two balls was taken for a rim.
- **Fixed:** the opening is the hole's mouth, squared to the wall round it (`across_the_wall`, `engine/src/site.rs`), wherever in the hole
  one aims. Test: `wherever_in_a_hole_one_aims_the_door_goes_to_its_mouth` (`engine/tests/fit_params.rs`).

### G38. Opened from outside, the round door swings into the soil beside the hole — fixed 2026-12-27

- **Step:** 6.8. **Seen:** 2026-12-25, pictures `1798219910.png` (part of the way) and `1798219913.png`
  (open); `target/hand/6.jsonl`, seq 76258 to 77970.
- **The tester's view:** better that it opens through the soil than that it is blocked, but not perfect.
  So: never let the door just refuse to open.
- **Measured** (the leaf turned by hand in a replay, its surface against the soil): inwards it touches the soil from
  about 10 degrees on; 13 % of it is in the soil at 45 degrees, 76 % at 90, 89 % when open (100 degrees), up to 74 cm
  deep. **Outwards nothing is in the soil at any angle.**
- **Cause:** made so. The door always swings away from who opens it (`interact`, `elements/hobbit-door/element.rs`),
  and the leaf is not solid while it swings, so that it shoves nobody and never sticks (`make/GUIDE.md`,
  "A solid that moves"). Nobody asks whether there is room on that side. The leaf is 3 m wide, the hole a ball.
- **Fix wanted, to be decided:** (1, recommended) swing away from who opens it if there is room, else to the other
  side, and only if neither has room through the soil as now. The door sees nothing of the world but its
  params: `P_DEPTH` alone may do (hole 2.84 m deep, leaf 3 m: outwards), but does not tell that a hole is round;
  better a measure of the room on each side given with the params. (2) leave it: with a room dug behind the
  door (6.13) it may have the room it needs.
- **To try again:** `target/hand/keep/g38-door.rs` and `g38-door.jsonl`.
- **Decided by the user (2026-12-27):** away from who opens it if there is room, else to the other side, and only if neither side is free
  through the soil.
- **Fixed:** the site measures how far a leaf has room to swing inwards and outwards, and gives it with the params (58 and 59,
  `make/ELEMENT_GUIDE.md`); the round door goes by it. It is measured when the door is placed: a room dug behind it later changes
  nothing. Test: `a_door_opens_to_the_side_that_has_room` (`engine/tests/parts.rs`).

### G39. A door carved with the saw never opens again; carved open, it is suddenly shut and plain — fixed 2026-12-27, see R1

- **Step:** 6.10. **Seen:** 2026-12-25, pictures `1798220125.png` and `1798220164.png`: the door stood open, one
  stroke at its frame, and it is shut, a plain green disc with no planks, hinges or knob ("not the
  original door"). `target/hand/6.jsonl`, seq 89466.
- **Expected:** a notch where one carved, all else as it was: open, with its trim, and `F` still works.
- **Measured** in a replay, with the door's script run:
  - Before: leaf and trim both turned 100 degrees, the doorway free. After the stroke: the doorway filled, the trim still
    turned 100 degrees (out of sight in the soil, see G38). That is why the door looks plain.
  - `F` afterwards says "The door swings open" and "shut", but only the trim swings. The leaf stays in
    the doorway, however often one presses. **The same if the door is carved while shut**, so 6.12 fails as well.
  - Undo brings the old door back, shut. If leaf and trim are then apart, one `F` puts them together.
- **Cause:** the first carve makes one solid of all the solid parts (`set_promoted`, `CompiledElement::build_mesh_sdf_scoped`,
  `engine/src/compose.rs`), taken from the scene as the element was made: the leaf shut. Its moving instance
  is gone from the scene, so the script's `SetTransform` for it finds nothing. What is not solid (the trim)
  keeps its place (`readd_layer`). So it goes for every scripted thing with a solid moving part.
- **Fix wanted:** a carve belongs to the part it hits and turns with it: each moving solid part keeps a solid of
  its own, at its own place, the carves in the part's frame. Till then at least: refuse to carve a thing with solid moving parts,
  and say why (vehicles' `parts` are treated apart already). Tests: carve an open door, it stays open;
  carve a shut one, `F` frees the doorway.
- **Look also at:** the shovel or "Any" beside a door. A terrain carve that reaches it promotes it too
  (`promote_overlapping_scene_elements`), by which it would stop working in the same way. Not tried.
- **To try again:** `target/hand/keep/g39-saw-door.rs` and `g39-saw-door.jsonl`.
- **Fixed:** a moving part keeps a solid of its own and is carved in its own frame (`part_edits`, `el-part` in a save), so the hole swings with
  the leaf, and trim over the hole goes. Test: `a_carved_door_still_opens_and_shuts_and_its_hole_swings_with_it` (`engine/tests/parts.rs`).

### G40. A door changes its shape by itself when one digs beside it — not wanted (decided 2026-12-25), fixed 2026-12-27

- **Step:** 6.11. **Seen:** 2026-12-25, picture `1798220373.png`; `target/hand/6.jsonl`, seq 103624 to 103836.
- **Decided by the user:** fitting again by itself makes sense for a lake or other material that flows, **not for
  doors**. A made thing keeps the shape it was given.
- **Measured** in a replay: `X` was held for 4 s, which carved 26 times: 11 strokes met the soil, 15 the door
  (the crosshair was on it). After each stroke in the soil the door was made again for the new outline: from 3.18 m
  wide to 3.76 m, moved by up to 26 cm down and 18 cm sideways, its edge going into every bay of the digging (radii 1.59 m all
  round before, 1.40 to 2.36 m after). New wood came from nothing. The strokes in the door stayed holes.
- **Where:** `World::refit_openings` (`engine/src/live/refit.rs`), called after every terrain sculpt
  (`engine/src/live/action.rs:828`); the lines on "Fitting again" in `WORLD_PLAN.md` (phase I) and
  `ISLAND_PLAN.md` (I2, "Refit") describe it as wanted: change them with it.
- **Fix wanted:**
  - A thing is fitted once, when it is placed. Digging beside it leaves its shape and place alone, and a gap is
    a gap. The stroke is not refused either because the door "no longer fits".
  - What no longer touches anything falls, as other things do. (Not looked into: whether an `attached_to` door
    does so now.)
  - To be decided: fitting again when **asked**, by aiming at the door and pressing `O`.
  - The tests that hold the old way (`widening_a_doorway_keeps_the_hole_carved_in_its_door`, `engine/tests/fit_params.rs`) change with it.
  - Not in this decision, to be asked: a bridge whose bank is dug away. The same rule seems right.
- **Lakes, the other half of the wish:** a placed lake does not follow the ground today. Its bank and level are set once
  (G34). Digging at its edge should let the water into the hole as far as its level reaches (see G26).
- **Brush:** held `X` carves about six times a second, going from soil to door and back as the crosshair does. In the workshop
  nothing holds it back. Perhaps a stroke begun in the soil should leave made things alone until the key is let go.
- **To try again:** `target/hand/keep/g40-refit.rs` with `g40-refit.jsonl` as its argument.
- **Fixed:** a thing is fitted once, when it is placed; `refit.rs` is gone, only lakes adapt. What was fitted and touches nothing any more
  comes loose and falls (`World::comes_off`). Tests: `a_door_keeps_its_shape_and_place_when_its_doorway_is_widened`,
  `widening_a_doorway_keeps_the_hole_carved_in_its_door`, `a_door_that_touches_nothing_any_more_falls` (`engine/tests/fit_params.rs`).

### G41. After a sign is hung on a wall with `O`, its ghost stays there and no longer follows the cursor — fixed 2026-12-27

- **Step:** 6.14. **Seen:** 2026-12-25, pictures `1798220684.png` and `1798220689.png`; `target/hand/6.jsonl`, seq
  120586 and 122250.
- **Expected:** as after a fitted door: once placed, the ghost follows the cursor again.
- **Cause** (read in the code): `place_input` (`play/src/main.rs:1481` to 1487) lets go of the snap after a click only
  `if was_fitted`, and that is `opening.is_some()`. A thing hung on a wall is a snap without an opening
  (`FittedSnap { opening: None, .. }`), so it is kept. A second click would place a second sign in the same place.
  The same for a thing snapped to a site of its own that has no opening. `island-i5` has the same lines.
- **It has happened:** seq 128076 put a second sign (13) in exactly the place of the one before (12), one inside
  the other, and nothing refused it.
- **Till then:** `R` then `T`, or the wheel, let go of it. The tester found `O` a second time does too: that hangs it anew
  where one now aims, and lets go only where nothing can hang.
- **Fix wanted:** let go of any snap once it is placed. A test beside those of `PlaceMode`.
- **Fixed:** any snap is let go of once it is placed (`PlaceMode::placed`); the same test.

### G42. Sawn low, the willow stays upright on its stump and bits of its crown fall off instead — fixed 2026-12-27, see R2

- **Step:** 7.2. **Seen:** 2026-12-25, picture `1798221963.png`; `target/hand/7-2.jsonl`, seq 882 and 2278 (sawn at 0.48
  and 0.47 m: fails), 1578 and 2022 (0.78 and 0.71 m: falls right over).
- **Expected:** a sawn tree goes over as one, wherever it is sawn.
- **Measured (replay):** sawn at 0.47 m: a stump of 18 kg, 104 kg of trunk and crown standing upright on it (0 degrees),
  and two bits of the crown of 1 and 3 kg loose. At 0.40 to 0.99 m in steps of 1 cm: 56 of 60 cuts fell it, the four at 0.47,
  0.48, 0.49 and 0.52 m did not. Higher up also at 1.57, 1.92 and 1.99 m (steps of 7 cm).
- **Cause, two faults together:**
  1. **Whole wood seen as broken.** After a cut the piece is made into cells to see whether it still holds together
     (`support::Grid`, 48 cells along the longest side: about 7 cm each). The limbs' ends are 3 to 5 cm thick.
     Whether the row of cells through them is unbroken depends on where the grid begins, and that on the height of the cut.
  2. **The push goes to the wrong piece.** A cut pushes the upper piece over (`pushed`, `engine/src/live/objects.rs:82`).
     If that comes apart first, `settle_support` hands the push to the part that came off
     (`pushed.insert(part, p)`, `engine/src/live/falls.rs:1508`): a twig of 1 kg. The trunk gets none and stands on its
     level cut. `island-i5` has the same lines.
- **Fix wanted:** the push goes on to both, or to the heavier one; and thin wood is joined by its own mesh or finer
  cells where it is thinner than a cell. Test: willow and oak sawn at every centimetre from 0.3 to 1.5 m: two pieces, the
  upper one down. G33 has the same look (it stands on its cut) from another cause.
- **To try again:** `target/hand/keep/g42-willow.rs` (with `sweep` as argument for the heights) and `g42-willow.jsonl`.
- **Fixed:** before a part is told to have come off, wood thinner than a cell is looked for between it and the rest, in finer cells
  (`Grid::join_thin`, `engine/src/support.rs`); and the push goes on to both pieces. Test:
  `a_tree_sawn_at_any_height_goes_over_in_one` (`PLATEAU_EVERY_CM=1` asks every centimetre).

### G43. After a tree came apart, `K` aimed at the trunk saws a twig elsewhere instead — fixed 2026-12-27

- **Step:** 7.2, after G42. **Seen:** in the recording, 2026-12-25: `target/hand/7-2.jsonl`, seq 2443, and six more from 8191 to 9658. The
  tester aimed at the standing trunk (104 kg, #24); each time the twig #23 (1.4 kg, high in the crown) was cut and
  "chopped Weeping willow" said. They could not saw that trunk any more.
- **Measured (replay):** the ray of seq 8191 goes to the trunk at 0.77 m; `raycast_placed_sdf` gives #23, whose wood is at 3.2 m.
- **Cause:** a piece parted by masks keeps its whole parent's shape and box (`sdf_bounds_of`), and `raycast_placed_sdf`
  (`engine/src/live/mod.rs:1021`) takes the piece whose **box** the ray meets first, not the one whose wood it meets.
  Both pieces have nearly the same box. `K` (`chop_input`, `play/src/main.rs:1690`) asks it which piece, and asks
  the world only for the point. Carrying, removing and shoving (`raycast_placed_hit`) ask it as well.
- **Fix wanted:** go along the ray to the wood itself and tell whose it is. A test: two pieces parted by masks, each aimed
  at, each found.
- **Fixed:** the ray goes to the wood itself, and whose wood it meets first is the piece (`World::raycast_placed_sdf`); sawing, carrying, removing and
  shoving all ask it. Test: `of_two_pieces_carved_apart_the_one_aimed_at_is_found`. (The recording itself comes out otherwise since G42.)

### G44. The strands of a felled willow stick out sideways, stiff, instead of hanging down — fixed 2026-12-27, see R1

- **Step:** 7.2, after the cut. **Seen:** 2026-12-25, pictures `1798222188.png` and `1798222331.png`; `target/hand/7-2.jsonl`,
  seq 13330. The trunk lies beside its stump and all its strands lie level with it, like the teeth of a comb.
- **Expected (the user):** the leaves follow gravity, however the tree lies.
- **Cause:** the strands are one mesh, made pointing down in the tree's own frame, and turned with the tree as
  one stiff thing. Nothing in the contract says that a mesh hangs, nor from where (`Instance`, `engine/src/lib.rs:435`:
  mesh, place, turn, size, solid or not). The same must happen when a willow is carried or placed tilted.
- **Fix wanted:** not for the willow alone, see R1 below.
- **Fixed:** strands are *hanging* parts. However their wood lies, is carried or falls, they point down from where they are fastened, and lie
  along the ground where it is nearer than their length (`engine/src/hanging.rs`; for looks only). So does a lantern's head.
  Test: `what_hangs_hangs_down_however_its_tree_lies` (`engine/tests/parts.rs`).

### G45. A trial says "in a puddle: gone" of a tree whose stump still stands in the puddle — fixed 2026-12-27

- **Step:** 7.3. **Seen:** 2026-12-25, picture `1798222331.png`: "in a puddle: gone", while further down
  "Weeping willow #42: a willow stump, stopped: unsupported attachment" tells of the same tree's stump.
- **Cause:** a cut makes new things with new numbers. `Trial::ask` (`play/src/trial.rs:140`) knows only the number of what was set out
  and calls it gone; the pieces are told by number, not by where they stand. A test there wants it so.
- **Fix wanted:** follow what was set out into its pieces: "in a puddle: sawn, its stump is a willow stump, stopped: ...".
- **Fixed:** what is set out is followed into its pieces: "in a puddle: in 2 pieces, one is oak stump", "what is left of it is …", and "gone" only when nothing of it is left.
  Its box about it goes with the piece that lives. `a_thing_is_set_out_and_what_becomes_of_it_is_told`.

### G46. A trunk laid with one end over a puddle floats on it, in the air — fixed 2026-12-27, see R2

- **Step:** 7.5. **Seen:** in the recording only, 2026-12-25; `target/hand/7-2.jsonl`, seq 56950. The tester laid the willow's trunk
  with its crown (88 kg, about 4 m long) back beside the stump; the trial's puddle there is 1 m wide and 11 cm deep.
- **Expected:** it comes down until it lies on the ground, the puddle's edge or the stump.
- **Measured (replay):** it counts as floating: its nearest wood is 4 cm above the ground and 6 cm from the stump, it
  rests on nothing, and stays so. Small here, but it hangs at whatever height the sum below gives.
- **Cause:** `compute_buoyancy` (`engine/src/physics.rs:799`) looks for water at five points of the thing's box. **One** wet point
  is enough, and all of it floats as if all of it lay in water deep enough. That most of it is over dry ground, and what
  of its wood is under water, is not asked. A floating thing is then not asked what it rests on.
- **Fix wanted:** count only the water its wood is really in; if that does not carry its weight it lies on what is
  under it, wet or not. Look at **G3** with it (a crown standing stiffly in the pond), perhaps the same sum.
  Tests: a trunk half over a puddle lies down; a log in the pond floats as before.
- Replay: `target/hand/keep/g46-puddle-float.rs` with `g46-willow.jsonl`.
- **Fixed:** the points of its wood are asked whether they are in water, not five of its box; water that does not carry all of it bears its
  share, and the ground the rest (`engine/src/live/afloat.rs`). Tests: `a_trunk_half_over_a_puddle_lies_down`, `a_log_in_the_pond_floats`.

### G47. `F` at a lamp that cannot shine, or beside its switch, does nothing and says nothing — fixed 2026-12-27

- **Step:** 7.7. **Seen:** 2026-12-25, picture `1798223465.png`; `target/hand/7b.jsonl`. The tester pressed `F` many times on four lamps cut
  in two (first at seq 6198) and thought the lamps broken. No word came.
- **What happens (replay, `target/hand/keep/g47-lamp.rs`):** the cut parts base and bulb. The base keeps the energy as a
  "powered base" and can never light again, the top has none. Made so (`elements/lamp/element.rs`, `partition`), and right:
  the wire is cut. But the red switch is still on it and looks as if it worked.
- **The same with a whole lamp:** at seq 2739 to 3117 `F` was pressed five times at lamp 2, switched off with 174 mJ left, and
  nothing came of it: four of the five were aimed about 9 cm beside the switch, at the post. At the switch itself
  it goes on again ("on, 174 mJ left").
- **Seen beside it:** a cut at the switch's height leaves half a red switch on both pieces. Solved by R1 (a part goes whole).
- **Fix wanted:** `F` always answers: "its bulb is cut off", "no energy in this part", "aim at the red switch". Not
  for the lamp alone: whatever is used and cannot do anything says why. A lamp may also take `F` anywhere on it.
- **Fixed:** a press that nothing answers is answered by the world (`World::why_no_use`): what is aimed at is now something that can no longer be used, a piece that does nothing by itself,
  a handle a step off, or that there is nothing here to use. What has a switch takes `F` wherever it is aimed at (`World::would_use`). `a_press_is_always_answered`.

### G48. A sawn log hangs in the air, held up by two small pieces that hang on it — fixed 2026-12-27, see R2

- **Step:** 7.10, sawing the felled oak again and again. **Seen:** 2026-12-25, picture `1798223690.png`; `target/hand/7b.jsonl`, cuts at seq
  23575 to 25065.
- **Expected:** the log tips off its stump and lies on the ground.
- **Measured (replay):** log 29 (169 kg, 1.7 m) touches the stump only at its edge, at z 43.5, with its middle at z 42.8:
  70 cm beyond it. At its free end hang two pieces, 35 (22 kg) and 39 (2.4 kg), 75 cm and more above the ground.
  They touch nothing but the log and each other. For the game the log rests on stump, 35 and 39; 35 on the log and 39;
  39 on the log and 35. **So each holds the others up.** With 35 and 39 taken away the log falls at once.
- **Cause:** (1) `grounded` (`engine/src/live/falls.rs:295`) asks only whether some way through "rests on" leads to the
  ground, not whether what holds a thing is itself held without it; `fall` then takes all it touches as places
  to stand on. (2) `touching` (`engine/src/live/relations.rs:305`) takes a slanting sawn face for one to rest on: 35 touches
  the log at 1.00 to 1.11 m, near its own top, above its middle (0.91 m).
- **Beside it:** piece 38 of the crown (40 kg) is left with nothing under it in the graph and no longer falls,
  after nine `Settle` in a row had moved it. Perhaps the most one thing may fall (`MOST_FALLS_OF_ONE`); not looked into. It is so in the save as well
  (`target/hand/7.plateau`), where 36 still "rests on" the player, who has long gone: G8.
- Replay: `target/hand/keep/g48-logs.rs` with `g48-logs.jsonl`.
- **Fixed:** by the rule under R2: a touch bears a thing only if what is touched stands without it (`borne_without`), and only on a face
  not steeper than 60 degrees. Piece 38 beside it: a fall that brings a piece lower no longer counts toward the most it may fall. Test:
  `a_felled_tree_sawn_to_pieces_leaves_nothing_hanging`; tried besides on two trees, 25 seeds of 20 cuts each: nothing left in the air.

### G49. After a change of the contract the Gallery no longer knows its entries by name — fixed 2026-12-27

- **Step:** 8.1, found before the tester got there, 2026-12-25. `plateau gallery inspect willow` says "2 Gallery entries answer to
  "willow": name one by its hash"; the same for `leave`, `review wayside-willow` and `remix tree`. Three of the five
  commands of 8.1 and the remix before 8.11 fail as printed.
- **Cause:** `catalog/` keeps the old build of each thing beside the new one; the old is "needs rebuilding" and cannot be used,
  but `resolve` (`engine/src/gallery.rs:727`) counts it for a name as well, and does not say which of the two is which.
- **Fix wanted:** a name means the entry that can be used, if there is only one; the old one is found by its hash. A test with
  an entry that is refused beside one that is not.
- **Fixed:** a name means the entry that can be used, if there is only one; the old one goes by its hash, and is marked "needs rebuilding" where
  several are named (`engine/src/gallery.rs`). Test: `a_name_means_the_entry_that_can_be_used_and_the_old_one_goes_by_its_hash`.

### G50. A review says "kept test" of tests it has just called new — fixed 2026-12-27

- **Step:** 8.1. **Seen:** the tester's terminal, 2026-12-25: `plateau gallery review de12293ef313` lists four tests under "adds test" and
  the same four again under "kept test", beside three "removes test".
- **Cause:** "kept" is meant as "the thing passes it", but beside "adds" and "removes" it reads as "was there before".
- **Fix wanted:** "passes test", or "passes all 7 of its tests" in one line; the window (8.2) says it so already.
- **Fixed:** "passes test …", and in the window "it passes all 4 of its tests".

### G51. A plant placed in water stands on the water, not in it, and so never grows — fixed 2026-12-27

- **Step:** 8.7 to 8.9. **Seen:** 2026-12-25, pictures `1798224912.png` and `1798224956.png`; `target/hand/8b.jsonl`, seq 11783. A
  half-size oak was placed in the middle of the trial's puddle and made a Spreading oak. Two minutes later, part of them
  at 4x, it was still "an old oak".
- **Expected:** its foot on the puddle's floor, in the water; after a second "an oak with a new bough".
- **Measured (replay):** its foot is at 0.181 m, the water's surface at 0.175. The oak asks for water just above its
  foot and finds none. Put on the puddle's floor instead (0.125 m, where the trial's own tree stood), all else the same, the bough
  grows after 1 s.
- **Cause:** what is placed goes where the look meets something (`place_input`, `play/src/main.rs:1354`, `body::look`), and that
  meets the water's surface. Right for a boat or a log, wrong for what is planted.
- **No reason is given:** "an old oak", nothing more. The module answers a dry foot with "stay as you are", not with "waits
  for water" (`elements/spreading-oak/element.rs`, `respond`); on the copy too: "10 s on it is an old oak".
- **Fix wanted:** what is rooted goes to the floor under the water, and its ghost shows it there; what floats stays on top. For
  everything rooted, not by name. And a growing thing that waits says what for. Tests: a plant placed in a puddle and in the
  pond has a wet foot; a log placed there floats.
- Replay: `target/hand/keep/g51-oak-on-water.rs` with `g51-oak.jsonl`; the oak set right: `g51-oak-in-water.plateau`.
- **Fixed:** what is rooted is aimed at the floor under the water, its ghost too, and what floats at the water's top (`World::aimed_for`); for everything
  rooted, not by name. And what grows and has a dry foot says so: "it grows with its foot in water, and that is dry". Tests:
  `what_is_planted_in_water_stands_on_its_floor_and_what_floats_lies_on_it`, `what_waits_for_water_says_so`.

### G52. A new version that differs in colour only cannot be told from the old one before `Enter` — fixed 2026-12-27

- **Step:** 8.12. **Seen:** 2026-12-25, picture `1798225488.png`: "VERSION 1 of 2: Oak Tree to my-oak", and the tester looks for the
  rusty top in vain.
- **Cause:** the version looked at is drawn as a see-through green ghost, 0.4 % larger, over the old tree, which stays
  (`play/src/place.rs:391`): the ghost has none of the colours of the thing. And the review lists only the changed
  name; that its shape or colours changed is said nowhere, there nor in `plateau gallery review`.
- **Fix wanted:** while a version is looked at, the thing itself is shown as it would be, in its colours, with the old one
  hidden (and a sign that it is only looked at). The review says "looks different: colours" or "shape" when the meshes are not the same.
- **Fixed:** the version is drawn in its own colours where the thing stands, which is not drawn meanwhile, in a green frame that says it is only looked at (`refine::show`; one that was
  carved is drawn with the ground, and the version over it). The review begins with "looks different: its shape", "its colours" or both. `a_version_in_other_colours_looks_different`.

### G53. Searched by the very name it shows, a thing does not come first — fixed 2026-12-27

- **Step:** 8.13. **Seen:** 2026-12-25, pictures `1798225575.png` and `1798225594.png`; `target/hand/8c.jsonl`, seq 16412 to 18102. "red oak" finds
  6; the first, chosen at once, is "Growing oak". The tester placed four of them, took the acorns for the Red Oak and
  wondered that it was a seedling.
- **Cause:** the search reads the entry's own name (`my-oak`), tags, what it can do and its description, but not the name the thing
  calls itself (`Query::score`, `engine/src/gallery.rs:420`). So nothing answers "red", all oaks are equal for "oak", and
  the alphabet decides: growing-oak before my-oak. The window shows only "Red Oak", never "my-oak".
- **Fix wanted:** the name shown counts as much as the entry's name, and one that answers all the words comes before one that
  answers a part. The place line also says when the first answer lacks a word ("no thing is called red oak"). Test: my-oak,
  named Red Oak, comes first for "red oak".
- **Seen beside it (G22 again):** what `Shift+L` says was wiped by `F12` in `1798225612.png`.
- **Fixed:** the name a thing shows counts as much as its entry's, and what answers every word comes before what answers a part
  (`Query::rank`, `engine/src/gallery.rs`; `plateau gallery search` and the offer before something new is made go by the same). Where nothing
  answers all of the words the place line says so, and which word the first answer lacks. Tests: `the_fixtures_are_found_by_what_they_are_and_what_they_do`
  (`make/tests/gallery.rs`), `the_palette_is_searched_through_the_gallery` (`play/src/place.rs`).

### G54. Growing stops half way, at a size nobody asked for — fixed 2026-12-26, see R3

- **Step:** beside 9.8. **Seen:** 2026-12-26, pictures `1798274904.png` (in the gap) and `1798274918.png` (walking about outside, 39.6 cm
  tall); `target/hand/9-2.jsonl`, seq 7618 to 7637. A tiny of 17 mm in the gap between the stairs and the hill asked to be a person and
  became 39.6 cm tall. It stayed so until it asked again in the open (seq 8519).
- **Decided by the tester (2026-12-26):** no sizes in between. One grows to the size asked for, or not at all and is told "not enough space
  to grow to normal size". Where the person would outgrow the hole and there is space above it, growing is right.
- **Cause:** `change_size` (`engine/src/body.rs:856`) asks for room at each size on the way and stops at the first that has none, keeping
  the size it had got to. Nobody asks beforehand whether the size wanted has room.
- **Measured** (`target/hand/keep/g54-grow.rs`, with `g54-hill.plateau` and `g54-grow.jsonl`): the gap is about 27 cm deep, 10 cm wide and
  open above. A person 1.7 m tall **has** room on that very spot (it stands over the gap); one of 40 cm has not, it would have to be
  11 cm higher. So by the rule above this is a case where growing should have gone all the way.
- **Fix wanted, one rule for every change of size:** before it begins, look for where the body of the size *asked for* has room: where it
  stands, else lifted or moved a little, with a clear way there. If there is such a place, it grows all the way and is carried
  there; if there is none, nothing changes and it says so. Sizes on the way never decide. `Q`/`E` ask for a size too, so the same rule
  holds. Becoming a character asks for its full size already (`room_for`, `engine/src/live/characters.rs:134`): one
  check for both. If the way closes while it grows, it goes back to the size it had.
- **Tests:** this gap (grows to 1.7 m); a covered cave (stays 17 mm, is told so); and over many places and sizes: after a change of size
  the body has either the old size or the one asked for. `the_tiny_in_the_cave_cannot_grow_and_grow_in_the_open`
  (`engine/tests/walking.rs:112`) asks for today's behaviour (grown to the cave's roof, under 27 cm) and has to ask for 17 mm instead.
- **Already assumed elsewhere:** the check of what each size can reach in an area counts "growing where the larger fits"
  (`engine/src/reach.rs:16`), which is the rule wanted, not what the body does.
- **Fixed:** `Body::grow_to` asks `Body::room_for` first: the nearest place, up to its own height above or three of its radii aside, where
  the body of the size asked for is clear, with a free way there. It is carried there as it grows; without one nothing changes and the window
  says "not enough space to grow to normal size". If the room is taken while it grows and there is no other, it is as small again as it was.
  Becoming a character, and being oneself again, ask the same. Tests: `engine/tests/fits.rs` (this gap, with and without a lid; walled in
  while growing; many places and sizes), and the cave of `engine/tests/walking.rs` asks for 17 mm. In the replay the tiny is 1.7 m tall, over
  the gap.

### G55. Changing size stops the building, with words nobody understands — fixed 2026-12-26

- **Step:** 9.8. **Seen:** 2026-12-26, `target/hand/9-2.jsonl`, seq 5926. While `F3` built, the tester became tiny; the next step (`hall-floor`)
  was refused with "project mode or builder size changed" and the building stopped at 35 of 48. The panel was closed, so the `BUILD:` lines went too.
- **Cause:** a step is only done at the size it was planned for (`engine/src/live/projects.rs:686`); that is meant, but not said so.
- **Not lost:** as a person again it goes on (tried by replay: `hall-floor` and `hearthstone` done).
- **Fix wanted:** say "this was planned for a person of 1.7 m: grow back to go on", and keep it paused rather than ended. Whether what is done
  by itself needs its owner's size at all is to be decided.
- **Fixed:** it says "this was planned for a person 1.70 m tall: grow to that size to go on". What is built by itself waits meanwhile
  (said once, and in the panel), and goes on by itself once the size is right again. Test:
  `what_was_built_by_hand_is_kept_and_built_again_some_by_hand_and_the_rest_by_itself` (`play/src/build.rs`). Still to be decided: whether
  it needs its owner's size at all.

### G56. A lamp set down where it does not fit goes up through the ceiling into the rock — fixed 2026-12-26, see R3

- **Step:** beside 9.12. **Seen:** 2026-12-26, picture `1798275382.png` (the shelf, no lamp); `target/hand/9-2.jsonl`, seq 22482. The largest
  lamp in the house (the bed's, 0.45x) was set down on the shelf and was gone. "placed Post Lantern down" was all that was said. The tester dug
  26 holes after it, some from the top of the hill down through ceiling and floor.
- **Measured** (`target/hand/keep/g56-lamp.rs`, with `g54-hill.plateau` and `g56-lamp.jsonl`): from the shelf (57.50) to the ceiling (58.44) are
  94 cm; the lamp stands about 1.02 m above its foot. Asked for at 57.57, it was put at **59.64**: 1.2 m above the ceiling, wholly inside the
  rock, the turf at 61.3. `Ctrl+Z` brings it back.
- **Cause:** `lifted_clear` (`engine/src/live/falls.rs:1244`) lifts what is set into something straight up by as far as it is in, four times, up to twice
  its size. It is meant for a log a few centimetres in a wall. It never asks whether the way up is free, nor whether the thing is clear at
  the end: here it stopped after four tries, still in the rock. `drop_held` (`engine/src/live/objects.rs:134`) takes what it gets.
- **Fix wanted:** see R3. Here: "no room for the lamp there: 94 cm, it needs 1.02 m", it stays in the hand, and the ghost is red
  before one lets go. The same for all who call `lifted_clear` (also `characters.rs:209` and `shared.rs:611`).
- **Tests:** this shelf; a log 7 cm in a wall still comes out; and every carried element of the Gallery set down at many places in a room:
  it is where it was asked for (but for a small lift) and in nothing, or still in the hand.
- **Fixed:** `lifted_clear` is gone. `World::place_to_set_down` (`engine/src/live/setting.rs`) pushes the thing out of what it is in the
  nearest way, aside or up, and takes that only if it is then in nothing and got there without going through anything. Else it says "no
  room for Post Lantern there: 94.0 cm high, it needs 1.02 m", and the thing stays in the hand. The ghost stands where the thing
  will, and is red with those words where there is no room. Who leaves a shared world with something in the hand where there is no room
  for it: it goes back to where it was picked up. Tests: `engine/tests/fits.rs` (this shelf; the log 7 cm in a wall; everything in
  `elements/modules` that can be carried, at twelve places in a low room each).
- **Replayed:** the lamp stays in the hand. Of the 49 times something was set down in `2.jsonl`, `3.jsonl`, `7b.jsonl` and
  `g63-all.jsonl` none is refused now, and all but two came out where they did before: one 33 cm lower and one 3 cm aside, both nearer to
  where it was asked for.

### G57. The stone over the door is missing from 10 m away and appears as one comes closer — fixed 2026-12-27

- **Step:** 9.11. **Seen:** 2026-12-26, pictures `1798275299.png` (10.4 m from the front: no lintel) and `1798275301.png` (6.9 m: there).
- **Cause, measured** (`target/hand/keep/g57-lintel.rs`): land and strokes are drawn in cells that double in width with the distance. The
  lintel is 20 cm high and stands 15 cm out of the wall. In cells of 6 and 12.5 cm it is there (out to x -248.36); in cells of 25 cm it is
  gone (the wall's face, -248.50), falling between their corners. The window sill, 15 cm, survives by luck of where it lies.
- **Why so near:** the 12.5 cm cells reach 12 m on average, but their block moves in steps of 8 m. Seen from x -238.0 it ended at x -248,
  40 cm before the lintel; from -241.5 it ends at -256. So the change to 25 cm comes anywhere from about 8 to 16 m (`engine/src/rings.rs`).
- **Seen beside it:** from afar the corners of the two front walls are ragged, and even out, too, as one comes closer.
- **Fix wanted, for all strokes:** nothing a player built may vanish while it is still plainly to be seen. Either a chunk with strokes
  thinner than two of its cells is made in finer cells (detail goes where something small was built), or a stroke is drawn at least a cell
  thick for a far viewer, as areas already do with their thin things (`chunk::level_size`). The first keeps the shape and is to be tried
  first; its cost is to be measured on the kept recordings. Carved things (a niche, a slit) need the same.
- **Tests:** this lintel at every level up to where it is a few pixels high; and beams, slabs and slits of many sizes laid at
  many places on the grid: each is there at every distance at which it is larger than some pixels.
- **Fixed 2026-12-27:** what a player built is not lost between the corners of a chunk's cells (`engine/src/lost.rs`, `chunk::make_or_finer`). A chunk
  with strokes in it asks whether something they left, as thick as 0.4 of its cells or thicker, lies between its corners; if so it is made of
  parts with cells half as wide, and those again, twice at most. That goes for what is put down and for what is carved (a slit, a niche). The parts
  are kept, so a stroke makes only those it reaches again. The lintel and the sill are there, and as deep as they are, at every level out to
  cells of 50 cm. Cost, on the kept hill with the house: 5 to 35 % more work for all chunks together. Tests: `engine/tests/lost.rs`.

### G58. How exact a block must be that one sets by hand changes with where it stands — fixed 2026-12-27

- **Step:** found while 9.19 was tried beforehand without a window, 2026-12-26 (`target/hand/keep/g58-blocks.rs`). The rule is 10 cm for a person (`NEAR`).
  A block of 58 cm set 11 to 14 cm too low is refused, but one 15 or 17 cm too low counts; sideways up to 17 cm counts. From 20 cm on all are refused.
- **Cause, likely:** `points_within` (`engine/src/live/projects.rs:348`) keeps the points that lie at least `near` inside the shape. The outermost
  ones lie at exactly `near`, so rounding decides whether they are asked, and then the next ones further in are the outermost.
- **Fix wanted:** keep those points whatever the rounding (a hair's allowance). Test: one block at many places on the grid is
  taken up to 10 cm off, and refused beyond, in every direction alike.
- **Fixed 2026-12-27:** a hair's allowance in `points_within`, so the outermost points are asked wherever the block lies. Up to 10 cm off counts, from
  11 cm on none does, up, down and sideways alike. Test: `a_block_counts_as_near_as_the_rule_says_wherever_it_lies`.

### G59. A design cannot take away wood — fixed 2026-12-27

- **Step:** none; found 2026-12-26 while trying how a finished house can be changed (`docs/BUILD_BY_DESIGN.md`). A design that takes down the
  wooden shelf and puts it up lower is refused: "no one tool digs through wood: dig each in a step of its own", though there is only wood.
- **Cause:** `tool_for` (`engine/src/blueprint.rs:999`) tries the shovel and the pickaxe, and any tool only in the workshop. The saw is never tried,
  though `make/BLUEPRINT_GUIDE.md` says the game chooses it for wood.
- **Fix wanted:** try the saw as well. Test: a design in World mode that takes away a wooden shelf and nothing else.
- **Fixed 2026-12-27:** the saw is tried after the shovel and the pickaxe. Test: `a_design_takes_away_wood`.

### G60. A design kept with `Shift+F2` goes into the ground when it is built again — fixed 2026-12-27

- **Step:** 9.18, 9.19. **Seen:** 2026-12-26, picture `1798276143.png` (the three blocks); `target/hand/9b.jsonl`, seq 7473 and 7994. The tester kept
  three stacked blocks as a design and began it on the lawn. The first step was "there already, and counts", nothing was to be seen, and they
  "didn't get an outcome".
- **Cause:** the design's origin is the very point the `+` is on when it is kept (`keep`, `play/src/build.rs:427`), here 1.4 m above the grass on the
  second block. When it is built, that point is laid on the ground aimed at. So the first block lay from 2.05 to 0.93 m under the lawn, wholly in
  rock, which counts as stone that is there.
- **Measured** (`target/hand/keep/g60-keep.rs`, with `g60-blocks.jsonl`): kept with the `+` at the foot of the lowest block, the same three stand on
  the lawn as they should, and none is there already.
- **Fix wanted:** the origin of a kept design is on the ground it stands on, under its middle, wherever one aimed. And for every design: a step that
  puts something down and is wholly hidden in the ground is told in the estimate ("put-1 would be wholly underground"), not passed as "there
  already" without a word. Tests: the same thing kept from its foot, its side and its top gives the same design.
- **Seen beside it:** kept twice, it is there twice (`local-1`, `local-2`), the same but for the name. The second time again two were kept
  (`local-3`, `local-4`), so what `Shift+F2` says is easily missed; the same thing kept again should say that it is kept already.
- **Fixed 2026-12-27:** a kept design has its origin on the ground as it was before its owner built there, under its middle, wherever one aimed
  (`blueprint::standing`). The estimate says of a step that would lie wholly in stone or earth that was there already that nothing of it is
  seen; so a design drawn up by Claude is sent back with that, too. The same thing kept again, from any side, says "that is kept already, as
  NAME" and is not kept twice. Tests: `what_is_kept_stands_on_the_ground_wherever_on_it_one_points`, `what_is_dug_into_a_hill_is_set_down_by_the_hill`,
  and the play test of building.

### G61. In a shared world the search does not know the Gallery: "nothing answers seed" — fixed 2026-12-27

- **Step:** 10.6. **Seen:** 2026-12-26, picture `1798277278.png`. Bea searched "seed"; the seed is there, but it calls itself "Sleeping
  acorn". Alone, the same search finds it, by its entry's name in the Gallery.
- **Cause:** a joined window has a folder of its own with only the files the server sent (`of_world`, `net/src/files.rs:64`), and the Gallery's
  entries are not among them. So the search is left with the names things show (`PlaceMode::search`, `play/src/place.rs`).
- **Fix wanted:** the server sends the entries (name, tags, what it does) of the elements it offers, and the search is the same alone and
  together. With G53 it is one thing: every name a thing has counts, shown or not. Test: "seed" has the same first answer in both.
- **Fixed:** the server sends what its Gallery says of what may be placed (`files::rows_of`), and the window searches that as it searches its own.
  Test: `what_may_be_placed_is_found_by_the_same_words_together` (`net/tests/together.rs`).

### G62. The Spreading oak is offered at a size at which it can never be placed — fixed 2026-12-26

- **Step:** 10.3. **Seen:** 2026-12-26, picture `1798277066.png`; `target/hand/10.jsonl`, seq 13279 to 13696: five tries in five places, each "Spreading oak would
  grow to 6.384 m. Its room here is 4 m, as far as anything may grow."
- **Cause:** at scale 1 it is larger than anything may grow, wherever it stands. The message says "here", so the tester tried elsewhere;
  while aiming, the window says only that it "may grow to 4 m".
- **Fix wanted:** say it while aiming, and what would do ("too large at 1.00x: at most 0.62x"); better, no element passes the check
  whose own size can't be placed by a person.
- **Fixed:** whatever grows is offered no larger than it could be planted (`World::most_scale`), and the line says "scale 0.61x, as large
  as it may be". The exact number is the tree's own, with the seed it would get. The tree itself and the check are left as they were: at a
  smaller scale it can be planted. Test: `what_grows_is_shown_its_room_where_it_is_aimed_and_nothing_else_is` (`play/src/bounds.rs`).

### G63. Once someone has dug in a shared world, no one can come in any more — fixed 2026-12-26

- **Step:** 10.7. **Seen:** 2026-12-26, bea's terminal: "plateau-play: a script's memory is 2031616 bytes, not 2097152", and no window.
- **Measured (replay, `target/hand/keep/g63-join.rs` with `g63-start.plateau`, `g63-all.jsonl`):** joining works until bea's first dig (seq 18464) and at no
  time after it. The garden's module holds 31 pages of 64 KiB on the server, 32 in a world newly opened from the same save.
- **Cause:** who joins opens the world from the save, and only then gives each module the memory it has on the server. Opening asks the
  garden for more points at once than the server ever did, so its memory is already the larger, and a module's memory can grow but not
  shrink: `set_memory` (`engine/src/wasm.rs:553`) refuses. It can happen with every module with a script, areas and elements alike.
- **Fix wanted:** the memory is given to a module made anew, which starts small, never to one that has already worked. Just accepting the
  larger one is not enough: the two copies could then grow differently and come apart.
- **Tests:** in a world played on for a while (dig, cut, place, each at least once), someone can come in after every single action.
- **Fixed:** `set_memory` makes the module anew where its memory is already the larger. Test: `one_can_come_in_after_every_change`
  (`engine/tests/session.rs`), which failed before with this very message. In the replay of the whole recording someone can come in
  at every point looked at, and every outcome is the same as before.

### G64. With something lying near, the same dig makes a hole half as wide — fixed 2026-12-27

- **Step:** 10.7. **Seen:** 2026-12-26, picture `1798277431.png`; `target/hand/10.jsonl`, seq 30773. Ann's hole is smaller than the ball shown.
- **Cause:** there is stone 0.8 m under the lawn. Where nothing lies near, the shovel takes everything but the stone; with a thing in
  reach, here the pieces of willow, the whole brush is shrunk until it touches no stone: from 1.28 m to 0.64 m (`may_mask`, `engine/src/live/action.rs`, about line 1106).
- **Measured** (`target/hand/keep/g64-brush.rs`): the same stroke with nothing near is 1.28 m wide and stops at the stone.
- **Why nobody knows:** the reason is one line for a moment, and the ball shown stays 1.28 m. Digging by hand weighs less now (I2).
- **Fix wanted:** what lies near does not decide the size of a hole; and the ball shown is the hole one gets.
- **Fixed:** a tool leaves what it may not cut, whole, and takes the rest: stone in the ground as before, and now also a log or a bench beside the
  hole (`World::beside`, `engine/src/live/action.rs`). The hole is as large as the ball, whatever lies near; what is left hanging over it falls. If
  that would be another's, digging is refused ("would remove support from bea's Tiny house"), where before the shovel took a smaller
  bite. Only beside a placed hill or lake whose ground the tool can't dig is a stroke still made smaller, and then the ball shown is that small and
  the line says so: the window asks the engine for the very stroke it would make (`World::stroke_shown`). Test:
  `what_lies_near_does_not_decide_how_large_a_hole_is` (`engine/tests/tools.rs`).

### G65. What is done while the server is gone is promised to be sent, and is lost when the server was started again — fixed 2026-12-27

- **Step:** 10.8. **Seen:** 2026-12-26, picture `1798277737.png`: "THE SERVER IS LOST, looked for since 42 s: what you do is sent once it is back". Ann had
  dug meanwhile: her window has 3 strokes, the world kept by the server 2 (`target/hand/keep/g63-stopped.plateau`).
- **Cause:** a server started again does not know who was in, so it answers "you were gone too long: come in again" (`net/src/client.rs:501`),
  and the window starts anew with what the server has. What was not yet answered goes with the old window. The promise only holds
  for a short break of the line, with the same server.
- **Seen beside it:** after 60 s without a server the window closes, and all it says is in the terminal. The tester, who had been told that it
  comes back by itself, could not know that it was still waiting.
- **Fix wanted:** a window that comes in again sends what was not answered, or, where that can't be, says what is lost ("1 stroke was not kept").
  And without a server the window stays, says so, and offers to try again.
- **Fixed:** the window stays however long the server is gone, and looks for it by itself. Coming in again, it asks once more for what was not
  answered, and for what the server had answered and lost as it broke down before it saved; each from where the player stood, by the rules, and never on
  another thing that goes by the same number now. Then it says how much of it is there and what is not, and why (`net/src/left.rs`). Test:
  `a_server_started_again_has_the_plots_the_players_and_what_was_done_meanwhile` (`net/tests/together.rs`).

### G66. A plot is gone when the server was started again — works as made, but **not wanted** (decided 2026-12-26); fixed 2026-12-27

- **Step:** 10.8. **Seen:** 2026-12-26, picture `1798277794.png`: Ann is back, her holes, logs and willow are there, her fence is not.
- **Cause:** plots are left out of the save on purpose, "as the clock they run by is not" in it (`engine/src/live/stakes.rs`, top). Since then the
  clock is saved (`clock`, format `plateau-world 14`), so the reason is gone.
- **Why it matters:** after a restart anyone may dig in what was protected a minute before, and nothing tells its holder.
- **Decided by the user, 2026-12-26:** a fence and its guests are still there after a restart. And there are two kinds, as the player chooses:
  one for a while, as now, and one for good.
- **How:** plots for a while are saved with their guests and run on by the saved clock (a change of the save format). For good there is already
  the rule book's `Plot` (`engine/src/rules.rs`), which is saved; what is missing is a key that makes one of the plot held, a fence that
  looks different, and a way to let it go.
- **Decided by the user, 2026-12-27:** `Shift` with the fence key makes the plot one stands in one for good, its posts look different, and the
  same key from inside lets it go.
- **Fixed:** the save keeps the plots with their guests (`stake`, format `plateau-world 16`), and those for a while run on by its clock. `Shift+4` in one's
  plot fences it for good, at most four of them; `Shift+4` twice in it lets it go. Not by the rule book's `Plot`, as proposed above: that one says who owns
  the land and gives rights, a fence only keeps others out, and whoever owns the land may still end it. Tests: `a_plot_is_there_when_the_world_is_opened_again`,
  `a_few_plots_are_held_for_good_and_one_while_building` (`engine/tests/stakes.rs`), and the one of G65.

### G67. After a restart of the server everyone stands at the gate again, not where they were — fixed 2026-12-27

- **Step:** 10.8. **Seen:** 2026-12-26, `target/hand/10b.jsonl`, `10c.jsonl`: Ann left at (31.8, 51.6) and Bea at (33.4, 51.0), both by the holes; they came
  back at (32.0, 63.2) and (33.1, 58.9), outside the wall.
- **Decided by the user, 2026-12-26:** everyone comes back where they last stood.
- **How:** the save keeps where each player stood and how large they were; if that place is no longer free, the nearest that is.
- **Fixed:** so (`stood` in the save, `engine/src/live/stood.rs`). It holds for whoever left and comes back, too, and for a game alone.
  Tests: `who_comes_back_stands_where_they_last_stood` (`engine/tests/stakes.rs`), and the one of G65.

### G68. The Gallery offers builds the engine refuses, and the commands that name them fail — fixed 2026-12-28

- **Step:** 8.1. **Seen:** 2026-12-28, going through the document's own commands: `plateau gallery leave willow` and
  `review wayside-willow` said "the area's module is refused: it gives workings, which the engine does not use".
- **Cause:** the Gallery on this machine holds builds from a time when the contract was still being changed: they name
  the same `plateau:region@0.16.0` and give a function this engine does not know. `Manifest::refusal` looked only at the name.
- **Fixed:** the bytes themselves are looked at whenever a manifest is read (`gallery::unfit`), so such an entry
  "needs rebuilding", and a name, the palette and `L` pass it over. A search shows what works here first. Test
  `a_name_does_not_mean_a_module_the_engine_refuses_though_it_names_the_same_contract` (`make/tests/gallery.rs`).
  `plateau gallery import --all` was run here, so the Gallery has the builds of today beside the old ones.

### G69. The amphibious car driven over a log stops with the log up through its floor, and does not get free — open (second round)

- **Step:** beside 1.4 of `docs/HAND_TEST_FIXES.html`, not a step of its own. **Seen:** 2026-12-28, picture `1798480374.png` (the log's
  end shows inside the car, by the driver's feet); `target/hand/fix1.jsonl`, clock 66975 to 71477.
- **Expected:** the car rides over the log, pushes it, or stops at it. The log is never inside, and the car can always leave.
- **Measured (replay, no difference from the recording; `target/hand/keep/r2-fix1-car-on-log.rs`):** the log (2 m, 32 cm thick) lies at
  the edge of the hole of 1.4. The car runs up it from seq 104143; for a moment (104189 to 104195) the log reaches the middle of
  the 12 cm floor, then it is free. The car comes down past it, goes back at it from about seq 104278, and from 104423 the log stays in the floor. From
  seq 105171 the log's top is above the floor, 8 cm above it at the picture (seq 108435). Ahead (104965 to 105905), back (from 106005) and,
  after getting out and in again, back and steering (111375 to 112690) move it by centimetres and never out; the tester took
  the car away with undo (seq 112934). The log did not move at all in all this.
- **Like G18**, whose fix was tested car against boat only (`a_car_driven_into_a_rowboat_backs_out_of_it`). The cause is not looked into.
  To be asked first: whether a loose log is pushed on land at all, and whether "back the way it came" (`met`, `engine/src/live/vehicles.rs`)
  holds for a floor 12 cm thick with a round thing under it.
- **Seen again:** 2026-12-29, `fix4.jsonl`: the car drives over the log on the bank (G78), 6 cm into the floor again (seq 76573 to 77070),
  this time it got away. **Cause, by the code (not proved by a change):** only bodies of parts and what is **afloat** are asked with their
  own points against the hull (`others` in `step_vehicle`), and only they are pushed (`may_strike`), both in `engine/src/live/vehicles.rs`.
  A log on land is met by the car's own few points alone, and is a wall. The same cause as G77 and G78.
- **Fix wanted:** a rule for any body against any loose thing, not for this pair (see G18): a hull is never passed through, and what
  is in it can always leave.

### G70. Sitting, the t-shirt and the jeans go through each other, and its hem reaches to the hands — fixed 2026-12-30 (second round), looks

- **Step:** beside session 1 (belongs to 3.1). **Seen:** 2026-12-28 by the user, in the amphibious car, from the side; picture
  `target/hand/keep/r2-g70-shirt.png`. The hem lies on the lap since G10, but its front end looks cut off, a pale jagged strip, and
  comes up between and over the fingers.
- **Expected:** a whole hem on the lap, the hands on top of it.
- **Cause, likely (not checked in the model):** hem and hands are laid on the thigh each for itself: `figure::lap` turns the hem to lie on it, and
  `Arm::on_lap` (`engine/src/pose.rs`) puts the hand over the thigh without knowing of the cloth between them. The test of G10
  asks only that the thigh does not come through. Only looks.
- **Seen again at 3.1:** 2026-12-29 by the user on the garden bench, `1798545100.png` and `1798545122.png` (`target/hand/keep/r2-g70-bench-front.png`, `r2-g70-bench-side.png`), and
  worse than first noted, so 3.1 fails and G10 is not wholly fixed: at the outer side of the thigh and hip the jeans come through the shirt in two large
  patches, the shirt is seen again below them, and its front end lies out by the hands.
- **Cause, by the code:** the hem is a stiff flap 17 cm long, turned about one hinge for each thigh (`figure::lap`, `play/figure/lap.py`), up to the thigh's own angle. So it lies stretched
  out along the thigh instead of gathering, and nothing asks about the cloth at the side of the hip.
- **Worse on a low seat:** 2026-12-29 by the user on a half of the sawn bench, seat 21 cm lower (`fix3.jsonl`, seq 11037; `1798545272.png`, `target/hand/keep/r2-g70-low-seat.png`): the hem stands up from
  the lap as a stiff pointed flap, against the hands and through the fingers. **Cause, reckoned from the formula:** `figure::lap` turns the hem further than the thigh as soon as the
  hip bends beyond about 90 degrees. On a common seat (hip 86) it lies 1 degree under the thigh, on one 10 cm lower 9 over it, on one 20 cm lower (hip about
  109) 21 over it. The test of G10 (`the_hem_lies_on_the_lap_and_hangs_down_when_he_stands`) asks "no further than the thigh" only up to 92 degrees.
- **Fix wanted, by the user:** as a real t-shirt does, it wrinkles at the waist when one sits: the hem stays near the hip, in folds, not out on the thigh. So a shape of its own for
  sitting (blended in as the hip bends) rather than a flap. Checked from the front, the side and above, at every seat height: no jeans outside the shirt, no shirt in the hands.

- **Seen again:** 2026-12-30 by the user in the quadcopter's seat (`target/hand/keep/r2-g70-quad-side.png`, `r2-g70-quad-side2.png`): "it should just curl at the waist, not go along the legs".
- **Fixed:** the hem has no hinges any more. It goes with the pelvis alone, and the t-shirt has a shape (a morph target) for each of seven turns of a thigh, on each side, made by
  `play/figure/hem.py` (which takes the place of `lap.py`): what hangs lower than the thigh lets it is pushed up and lies in folds round the waist, 6 mm off the jeans. `figure::hem` shows
  the two shapes next to how each thigh is turned, so it gathers as one sits down and hangs again as one stands. Tests: `the_hem_goes_from_shape_to_shape_as_the_thighs_turn`,
  `the_figure_has_every_shape_of_the_hem`. Looked at from the front, the side and above on the bench and in the rowboat (its seat is low), in `--seats-tour`, which has these views now;
  `target/hand/keep/r2-g70-fixed.png`. Not seen in the game: hips bent beyond about 115 degrees (in the model the hem stands a little off the thigh there).

### G71. Lily pads show inside a craft that floats over them — open, small, for later (second round)

- **Step:** beside session 1 (belongs to 4.1). **Seen:** 2026-12-28 by the user: a pad lies on the floor of the amphibious car, behind the
  driver's seat; picture `target/hand/keep/r2-g71-lilypad.png`.
- **Expected:** nothing of the pond's is inside a hull: the pad is pushed aside or goes under it.
- **What holds here:** G15 takes the water out of a hull, but the pads are no water: they are things of the garden's scene that stay
  where they are (`Garden::scene`, `areas/garden/area.rs`), 8 mm thick and solid so that a tiny can cross on them. Why the hull does not
  meet them, though they are solid, is not looked into.
- **Seen again:** 2026-12-29 in session 4, in the car and in the rowboat (`1798534390.png`, `1798534291.png`). See G76, which wants the same rule.
- **Decided by the user (2026-12-30):** they give way: a pad drifts aside as a boat comes, and still carries a tiny. A general rule for what floats on water, not one for this garden's pads. With G76.

### G72. The second bough sawn off a tree takes a copy of another bough's leaves with it — fixed 2026-12-31

- **Step:** 2.2. **Seen:** 2026-12-28 by the user, pictures `1798483081.png`, `1798483114.png`; `target/hand/fix2.jsonl`, cuts at seq 5861,
  7449, 8500 and 10618: each the second bough of its tree, each time two tufts come down. The first bough (4347, 10192) is right every time.
- **Again 2026-12-29** by the user ("two pieces fall down for one cut"), `target/hand/keep/r2-g72-two-tufts.png`; `fix2-2.jsonl`, seq 23429, the second bough of the
  first oak: with it came the same tuft too many, at (-1.08, 4.35, -0.64), which the tree keeps too. The first bough (seq 23338) was right.
- **Expected:** the bough comes down with its own leaves, once.
- **Measured (replay, no difference; `target/hand/keep/r2-fix2-tufts-and-water.rs`, `r2-fix2-causes.rs`):** the tuft too many is always that of the
  bough at (-1.08, 4.35, -0.64) in the oak's frame. The tree **keeps** it too: it is there twice. That bough's end lies outside the boxes as
  well, so by the same reckoning a bit of its wood is copied too (not measured apart).
- **Cause:** what comes off has everything taken from it "beyond what was looked at" (`masks`, `engine/src/limb.rs`), out to the bounds of
  the solid and two cells more. Once a tree has been carved, its bounds are those of the cells counted in it
  (`ObjectPhysics::compute_edited`, `engine/src/cut.rs`), and thin bough ends fall between the cells: they begin at x -0.84 where the bough goes on
  beyond -1.08. So the boxes end at x -0.98, and what is outside them stays with **both** pieces. Uncut, the bounds are the mesh's own: right.
- **Fix wanted:** what comes off keeps only what is within what was looked at, however large the whole is said to be; and bounds that hold all
  the solid. A test over every element: after any row of cuts each part (leaf, strand) is in one piece only, and the pieces weigh no more
  than the whole.
- **Asked of every element** (rows of up to five cuts, the old engine): it was not the oak's alone. 598 things wrong: 406 times wood outside the bounds its piece said it had, 71 times wood in two pieces,
  45 times a part twice, 69 times a weight that did not add up (a plane's pieces weighed 390 kg, the plane 164).
- **Fixed, four causes:** (1) a carved thing's bounds hold all that is left of its surface, not only the cells counted in it (`reached_by_surface`, `engine/src/cut.rs`). (2) The boxes each of two pieces leaves
  to the other fit together exactly: every cell with any wood in it is given to one of the two (`Grid::share_out`), and the boxes end at the cells' faces (`mask_boxes`, `engine/src/support.rs`; `limb.rs`). They
  used to be a third of a cell larger, and what no cell saw stayed with both. The same for what comes apart by a carve. (3) A piece is weighed part by part, each plank or bough counted by itself (`MeshSdf::left_by`), so
  pieces weigh together what the whole did. (4) A twig's end the cells see apart from its crown goes with what it is nearest to (`parting`, `engine/src/live/falls.rs`). Besides: what is asked whether it would be
  buried is asked only where there still is wood; a bough sawn off counted the whole tree's (`live::buried`).
- **Tests:** `engine/tests/sawing.rs`: every element, each bit of it in one piece only after any row of cuts, within its bounds, and the weights add up; an oak's second bough comes down with its own leaves.
  In the replay of `fix2-2.jsonl` the second bough brings its own tuft alone; so do the four of `fix2.jsonl`.

### G73. A forked trunk sinks to the bottom, a plain piece lies on the water nearly dry — open (second round)

- **Step:** 2.6. **Seen:** 2026-12-28 by the user, pictures `1798483396.png` (only a bough shows), `1798483519.png` to `1798483642.png` (the plain
  piece); `target/hand/fix2.jsonl`.
- **Expected:** wood of 600 kg/m3 floats with six tenths of it under water, whatever its shape, if the water is deep enough.
- **Measured (replay):**

  | Piece | Weight | Its wood under water | Should be | Room |
  |---|---|---|---|---|
  | 43, forked, no leaves (seq 22459, 26400) | 185 kg | 93 %, 91 % | 60 % | 0.53 m and 0.39 m higher it floats, with 0.45 m of water or more under it |
  | 51, the crown (seq 34500, 39809) | 224 kg | 81 % | 60 % | 0.2 m higher, 0.30 m under it |
  | 49, crown and trunk (seq 29700, 33300) | 364 kg | 60 %, 68 % | 60 % | nearly right |
  | 50, a plain piece of trunk (seq 34500) | 141 kg | 12 % | 60 % | 0.19 m too high |

- **Cause:** `compute_buoyancy` (`engine/src/physics.rs`) goes by the box, not by the wood: (1) the draught is 60 % of the **height** of the box, so a
  bough standing up pushes the trunk down by six tenths of its own length, to the bottom, where it is then "aground"; (2) a lying piece whose
  box is wide, low and less than 55 % full is taken for a hollow hull (`effective_displacement_m3`) and floats like an empty boat.
- **Fix wanted:** the height at which the wood under water displaces what the thing weighs, asked of its solid; a hollow hull only where there
  is one (`hull.rs` finds what walls and floor enclose since G15). Test over every element and its pieces: afloat, water displaced = weight.
- **It also changes as the piece is turned** (session 4, 2026-12-29; `target/hand/keep/r2-fix4-turned-log.rs`): the 90 kg log floats 60 % under
  water while it lies along x or z (0, 5 and 90 degrees), and a person on it sinks it. From 10 to 75 degrees it floats 14 to 19 % under,
  and the person presses it down by 1 to 3 cm only. `effective_displacement_m3` takes the box along the **world's** axes, which is wide and
  half empty round a log lying across them, so it passes for a hollow hull. That is why log 8 of `fix4.jsonl` came up by 13 cm in the
  moment the car first turned it (seq 77739, y -0.496 to -0.369) and no longer went down under the tester.

### G74. The saw's brush takes the turf off the lawn — open, small (second round)

- **Step:** beside 2.10. **Seen:** 2026-12-28 by the user, picture `1798483672.png`; `target/hand/fix2.jsonl`, seq 42009 and 42061, saw in hand and the brush on (`B`),
  right click. "Saw leaves the soil and takes the rest": patches of lawn gone, 4 to 9 cm deep (replay).
- **Expected:** a saw does nothing to the ground, and says to take the shovel.
- **Cause:** `Grass` is among what a saw cuts (`fibrous`, `engine/src/physics.rs`), and the top of a lawn is that same `Grass`.
- **Fix wanted:** in the ground (the SDF layer) the saw takes wood and leaves only; what grows as a thing of its own it cuts as before.

### G75. `K` at the stub of a bough already sawn off saws the whole tree through — fixed 2026-12-31

- **Step:** beside 2.2. **Seen:** in the recording only, `target/hand/fix2.jsonl`, seq 5042 and 5391, both undone at once: aimed at the stub left by the first
  bough (0.30 and 0.41 m from the middle of the trunk, 3.1 and 3.2 m up), the whole crown came off (186 and 175 kg).
- **Cause, likely:** a stub is too short to be a limb (`section`, `engine/src/limb.rs`), so the cut across the whole is taken instead. As G6.
- **Confirmed 2026-12-29** in a replay of `fix2-2.jsonl` (0 of 25843 differences; `target/hand/keep/r2-g75-stub.rs`), not by hand: after the user's two boughs, each
  of the two stubs was sawn at five places, 5 to 30 cm in from its cut end. All ten times the tree was sawn through at that height, and the whole crown (82 to
  174 kg) came off.
- **Fix wanted:** aimed at a stub, the stub comes off, or it says that too little would.
- **Fixed:** what ends sooner than a limb would, and is borne by something thicker, is the stub of one: it is cut where it leaves what bears it, or a little farther out if that does not come off by itself (`section`,
  `goes_on`, `engine/src/limb.rs`). Aimed at the face of the cut or at an edge it is found too. If nothing would come off it says "too little would come off — aim nearer the stem", and the whole is not sawn
  through. A stump on its roots is no stub, for it is much beside what bears it: it is sawn as before. So is a bough that lies on the piece sawn off it (that took it for what holds it up).
  With it, a bough aimed at in its last stretch comes off at its fork.
- **Tests:** `the_stub_of_a_limb_comes_off_as_the_limb_did`, `engine/tests/sawing.rs`, over every element. In the replay of `fix2-2.jsonl` nine of the ten aims take the
  stub off (2.8 to 6 kg) and the crown stays; the tenth, 22 cm from the trunk's middle, is at the trunk itself and saws it through. Seq 5042 and 5391 of `fix2.jsonl` take the stub (3.3 and 4.1 kg). Two of the nine
  stubs lie still on their own sawn face, which is flat enough to lie on, till they are picked up.

### G76. Lily pads carry a person, and do not give way to one — open (second round)

- **Step:** 4.1. **Seen:** 2026-12-29 by the user, picture `1798534411.png` ("on leaf", feet at -0.281, the water at -0.300); `target/hand/fix4.jsonl`,
  clock 25200 to 25800.
- **Expected:** a leaf carries a tiny. A person goes through, and the pad is pushed aside or under.
- **Cause:** a body stands on every solid of the scene, whoever it is (`Combined::sample`, `engine/src/scene.rs`). For what falls there is
  a rule already: leaves carry only what is no larger than they are (`area_solid_gives_way_to`). A player's body is not asked by it.
- **Fix wanted:** that one rule for a body too, and with G71: what is larger than a pad moves it aside.
- **Seen again:** 2026-12-30 by the user, while trying group 8, pictures `target/hand/keep/r2-g76-on-leaf.png` (a person "on leaf" at 25.941, -0.280, 38.610, both feet on one pad) and
  `r2-g76-beside.png` (wading at 26.202, 35.221, a pad against the hip that does not move): a person can stand on the pads as a tiny can, and cannot push them aside.

### G77. A floating log that a car touches is no longer afloat: it stands still in the water, and goes through the car — open (second round)

- **Step:** 4.5, 4.6, with the car. **Seen:** 2026-12-29 by the user, pictures `1798534792.png` (standing on it, it does not go down),
  `1798534824.png` (through side and bow; `target/hand/keep/r2-g77-log-in-car.png`); `target/hand/fix4.jsonl`, clock 47289 to 55367.
- **Expected:** it drifts off, goes down under who steps on it, and never goes through a hull.
- **Measured (replay, 0 differences; `target/hand/keep/r2-fix4-logs-and-oars.rs`):** the car pushes log 8 off as it should from seq 77739. At
  seq 77829 the two touch, and the log is taken out of what floats. It stays at 19.782, -0.347, 38.707 from then on, though nothing bears
  it (74 cm of water under it) and nobody can push it or press it down. The car goes up to 22 cm into it (bow, seq 83201). Only when
  another log was placed (seq 94657) was it looked at again, and it floated.
- **Cause:** `settle_buoyancy_for` (`engine/src/live/mod.rs`): what touches another element and would float lower than it is now is taken as
  borne by that element ("a bridge over a channel") and set `Dry`. Here a car's side touches it, the difference is under 1 mm, and nobody
  asks whether the car **bears** it, nor looks again once the car is gone. Not afloat, it is a wall (`may_strike`), and its points are not
  asked against the hull (`others`), so the hull goes into it, see G69.
- **Fix wanted:** borne is only what stands on something (as `how_afloat` asks it); what touches from the side floats on. What is neither
  afloat nor borne must not stay so: a check over all elements. The hull part with G69.

### G78. A log pushed onto the bank cannot be pushed any more — open (second round)

- **Step:** beside 4.5. **Seen:** 2026-12-29 by the user; `target/hand/fix4.jsonl`, seq 32854: log 3, pushed by the car, comes to lie at 16.27, 39.54
  in 2.6 cm of water (under `LEAST_DEPTH`), on the ground.
- **The user asks** whether this is right. It is not: a 90 kg log on a wet bank should give way to a car of 940 kg, slower than in water.
- **Cause:** a vehicle pushes only other vehicles and what is afloat (`may_strike`); all else is a wall. `G` still carries the log off; whether `X`
  moves it was not tried.
- **Fix wanted:** one rule with G69: anything loose which the driver may move is pushed, by its weight and how well the ground holds it.

### G79. The oars never touch the water — open (second round)

- **Step:** 4.3, 4.4. **Seen:** 2026-12-29 by the user, picture `1798534291.png`.
- **Measured (replay):** over the whole time rowed (clock 13916 to 22164) no blade tip comes lower than 7 mm **above** the water (asked every 7 ticks); in the two pictures 6 to 12 cm above.
- **Cause:** two in `elements/boat/element.rs`. The blade is made 26 cm over the keel, and the boat lies only 16 cm deep. And in `control` the
  dip has the wrong sign: it lifts the blade by up to 19 cm in the pull. What pushes the boat is not the blade shown but its part,
  18 cm under the water (`BLADE_Y`), so it rows all the same.
- **Fix wanted:** the blade goes in where its part is, in the pull, and comes out on the way back. A check over all elements: what a part
  shows is where the part is.

### G80. An oar goes through a person — open (second round)

- **Step:** 4.4, 4.6. **Seen:** 2026-12-29 by the user, picture `1798534390.png` (`target/hand/keep/r2-g80-oar.png`): the car lies against the boat, the boat's
  oar reaches over the bow into the car, and its blade is in the driver's left leg (replay, seq 28587: blade 69 to 80 cm over the car's
  zero, over the driver's seat's front edge, the seat at 70 cm).
- **Cause:** `World::oars_aside` (`engine/src/live/oars.rs`) asks the terrain and the elements, not the players (it hands on no bodies). The
  car was asked and is not in the way: the oar passes over its bow.
- **Fix wanted:** ask the players too, but for the one who rows, who holds the oars. How one sits must count (legs), not only an upright body.

### G81. Made tiny in deep water, one goes under and comes up only after two seconds — open, small (second round)

- **Step:** 4.9. **Seen:** 2026-12-29 by the user, pictures `1798535344.png` to `1798535347.png`; `target/hand/fix4.jsonl`, seq 144321 and 145299.
- **Measured (recording, 60 ticks a second):** wading at 24.38, 36.28 with the feet on the bed, 95 cm under the water. Shrinking takes 1 s, and the feet stay
  on the bed, so the eyes go under after about 0.2 s. Only a body under 5 cm is held up by the water (`FLOATS_BELOW`, `engine/src/body.rs`), from
  0.7 s on; it then rises 51 cm a second and is at the top after 2.3 s. Growing again it goes down to the bed the same way, but its head stays out.
- **As it was made:** the list says so itself in 4.9 ("you rise to the top in about four seconds"). The user finds it odd.
- **Decided by the user (2026-12-30):** one does not go under: the water carries whoever shrinks up as they get smaller, the eyes over the water. The list (4.9) changes with it.

### G82. Seen from under water, the lily pads are torn into strips — open, small (second round)

- **Step:** 4.9. **Seen:** 2026-12-29 in the tester's pictures `1798535345.png` and `1798535346.png`. The water itself is one surface, without tiles or
  strips (S6 holds).
- **Cause, likely:** a pad's underside lies exactly in the water's surface (`Garden::scene`, `areas/garden/area.rs`: placed at `LEVEL`, made from 0 up), so the two
  are drawn at the same depth and either wins, dot by dot. Only looks.
- **Fix wanted:** the pad reaches a little under the water, as a leaf that floats does.

### G83. The copter still hangs at the garden wall, now by the edge of a rotor — fixed 2026-12-30

- **Step:** 4.12. **Seen:** 2026-12-29 by the user ("much better, but still can get stuck"), pictures `1798535666.png`, `1798535675.png`, `1798535685.png`
  (`target/hand/keep/r2-g83-copter.png`); `target/hand/fix4.jsonl`, clock 100471 to the end.
- **Expected:** as G19: it tips off and falls, or slides down. It never hangs there.
- **Measured (replay, 0 differences; `target/hand/keep/r2-g83-copter.rs`):** it comes along the wall at 9 m/s and stops dead at 51.63, 2.72, 30.81, leaning 31
  degrees. From then on no step is taken. The only things that touch are three or four points on the rim of **one** rotor's disc, 5 cm in the rounded
  top edge of the wall. With `S` (clock 101303 to 101350) it drops one metre and hangs again at 51.76, 1.73, 30.71, there too by one rim only. The tester gets
  out at 101819, and it still hangs there 33 s later, by then **asleep**. Tried from the first place (replay): left alone 8 s, nothing; `W` lifts nothing, it
  moves 35 cm and hangs again.
- **Cause:** the three points are pushed three ways at once: one up, one down, one back off the wall. No step suits all three, so each is refused
  whole and the speed set to nought (`advance`, `engine/src/live/vehicles.rs`), as in G19. There it was the hub at the end of an arm; since G16 the disc a rotor
  sweeps is solid too, and it has the same fault. The rule that lets a blade go that is too far in (`LODGED`, 5.5 cm for the copter) misses it by 4 mm.
- **Fix wanted:** a blade may stop a body going further in, but never bear its weight: what is held by blades alone must slip off. No body
  goes to sleep that nothing bears from below: a check over all elements, together with the one of G77.
- **Fixed:** what only its blades hold lets go of them (`advance`, `borne`, `engine/src/live/vehicles.rs`): where every way it is pushed is refused, or it is still and neither a wheel, a
  corner of it nor water bears it from below, the discs that stop it are for that step as those it has gone through (`LODGED`), and press it out softly. So it slips off within a second or two, and held so it
  never falls asleep. A blade still stops it going further in. The same check found a second one: a strider on its back stood 60 cm over the ground, for a leg held in every direction; now it reaches down only, and
  has no ring of points about its hip as a wheel has (with it, it still stood 3 cm over the ground).
  The recording, played on with the fix, went otherwise earlier on, so the place itself is kept as a world.
  Tests: `a_copter_caught_by_a_rotors_rim_slips_off_the_wall` (`engine/tests/machines.rs`), `nothing_hangs_at_a_wall_by_its_blades` (`engine/tests/vehicles.rs`: every body of parts thrown at the wall, 84 throws), `turned_over_a_vehicle_lies_on_its_own_solid`
  (every one on its back and on either side). The half that belongs to G77 is group 10.

### G84. A door fitted into a round hole looks untidy at its edge — open, only looks (second round)

- **Step:** 5.2. **Seen:** 2026-12-29 by the user, picture `1798536223.png` (`target/hand/keep/r2-g84-door.png`); `target/hand/fix5.jsonl`, seq 6134.
- **What is seen:** of the ring of 16 stones round the frame only some show, with gaps between; dark holes with ragged edges between frame and soil, at the top
  left and the top right; a jagged strip of soil between frame and stones.
- **Cause of the missing stones:** the door stands 13.6 cm behind the face of the soil (its rim at z 42.864, the face at 43.0). Each stone reaches 11.5 to 15 cm
  out, by chance (`out`, `elements/hobbit-door/element.rs`), so only about four in ten come through, and by 1.4 cm at most. The frame reaches 12 cm and stays behind
  the face too. Why the fitting puts it so deep is not looked into.
- **The dark holes, likely:** the soil is drawn in triangles coarser than the round edge of the hole. Not measured.
- **Also** after the cuts of 5.3 and the digging of 5.4 (`1798536465.png`): two cuts side by side leave thin splinters of the frame between them, and a stone that was in the soil
  stands out over the hole. Right by the rules (a made thing stays as it is), but untidy: an example for I3.
- **Fix wanted:** the engine's part, for all that is fitted into an opening: its face lies on the wall's face, and what covers the joint reaches over
  the edge of the hole. The rest see I3.

### G85. A door swings through the person before it — not wanted (decided 2026-12-29), open (second round)

- **Step:** 5.2. **Seen:** 2026-12-29 by the user, picture `1798536288.png` (`target/hand/keep/r2-g85-door-swing.png`); `target/hand/fix5.jsonl`, seq 10021 to 10397: opened
  and shut twice with the person 1.2 m before it, in the leaf's way.
- **Decided by the user:** the door opens only until it reaches the person. Once they have stepped aside, `F` again swings it fully open.
- **Cause:** made so. While it swings, the leaf is not solid (`make/GUIDE.md`, "A solid that moves", names the door as the example), so it goes through
  everybody. `interact` (`elements/hobbit-door/element.rs`) only looks whether someone stands **in the doorway**, and only when it is to shut. And `F` always turns
  about: open to shut, shut to open.
- **Fix wanted:** what swings stops at a body, for every door, gate and lid and not for this door alone: the leaf stays solid to people, and
  stops at them rather than pushing them (`moves.rs` pushes a body along that has room). The guide changes with it. A leaf stopped on its way knows it:
  the next `F` goes on opening. By the measures here it would stop about a third of the way open.
- **Decided by the user (2026-12-30):** (1) shutting follows the same rule: it stops at a person and goes on at the next `F`; (2) if the person still stands there at the next `F`, the door
  goes back the other way.

### G86. A sign once taken down can never be hung on a wall again — open (second round)

- **Step:** 5.5 and after (reported as 5.6). **Seen:** 2026-12-29 by the user, picture `1798537248.png` (`target/hand/keep/r2-g86-sign.png`);
  `target/hand/fix5.jsonl`, seq 58016 to 68898: hung with `O` (58016, right), taken in the hand (58539), then set down against the wall and
  elsewhere again and again: refused three times ("no room"), once laid flat on top of the wall (63041), four times fallen to the ground.
- **Cause 1, the window:** `O` is asked only while something **new** is placed (`place_input`, `play/src/main.rs`). What is carried
  (`carry_input`) knows only `H`, `R`/`T` and the wheel, so nothing turns its back to the wall.
- **Cause 2, the engine:** with `O` alone it would fall all the same. Nothing writes down that the sign is fastened: `Place` relates `attached_to` only for what fills
  an opening, so the hung sign has no such relation, and stays up only because a new thing is not asked whether anything bears it. `drop_held`
  (`engine/src/live/objects.rs`) always asks. Measured: the sign grabbed and set down at exactly the pose it had hung in falls at once
  (`target/hand/keep/r2-g86-sign.rs`; replay with 0 differences). Put back with right-click / `X` it hangs again, being not asked.
- **Follows from it by the code, not tried:** a sign on a wall that is dug away stays in the air.
- **Fix wanted:** hung on a wall is a relation the engine knows (`attached_to` the wall, found by `wall_fit`), the same for a new thing and a carried
  one: `O` while carrying hangs it where one aims, or says why not; it holds while the wall is there and falls when it goes. For everything with a
  flat back, not for the sign alone. Close to G83: nothing stays up unless something bears it.
- **Until then:** right-click while carrying puts it back where it was picked up; or take it away and place a new one with `O`.

### G87. A lantern laid on a shelf has its head inside the stone — fixed 2026-12-30

- **Step:** 5.8. **Seen:** 2026-12-29 by the user and in the picture `1798537342.png` (`target/hand/keep/r2-g87-lamp-head.png`): the post lies on the shelf, of the head
  only the glow shows.
- **Measured** (`target/hand/keep/r2-g87-lamp.rs`): the ring it hangs in is 1.3 cm above the shelf, the head reaches 18 cm below the shelf's floor.
  The user saw it too, laid down a second time (seq 71700, `1798537355.png`): the same, 1.1 cm above and 18 cm below; the post itself lies on the shelf, not in it.
- **Cause:** the head hangs straight down however the post lies (G44, right), but asks nothing of what is under it. Strands of leaves do: they are laid along
  the ground (`hanging::shown`). What is moved by a script is left out of that (`hanging::taken`) and only turned upright (`play/src/scene.rs`).
- **Fix wanted:** the same rule for all that hangs: it lies on what it meets, here on its side beside the arm's end.
- **Fixed:** what hangs stiff in itself lies on what is under it (`Hung::laid`, `engine/src/hanging.rs`): turned about the point it hangs from until none of it is in the ground, on its side and lifted by its own
  half width where that is nearer than it is long. The window asks the ground under it as it does for strands (`hang`, `play/src/scene.rs`). In the hand and high up it hangs straight down as before.
  Test: `a_stiff_part_that_hangs_lies_on_what_is_under_it` (`engine/tests/parts.rs`), over every element that has such a part. To be looked at in the window.

### G88. A new tree can be placed with its trunk in a wall — fixed 2026-12-30

- **Step:** 5.11. **Seen:** 2026-12-29, asked about by the user, in picture `1798537669.png` (`target/hand/keep/r2-g88-oak-in-block.png`);
  `target/hand/fix5.jsonl`, seq 88455: an oak at 0.39x placed at the very corner of the soil block.
- **Measured** (`target/hand/keep/r2-fix5-oaks.rs`; replay with 0 differences): 92 of the 152 points of its solid wood (above 20 cm) are in the soil, up to 41 cm deep,
  and of the trunk below 80 cm 9 of 16, up to 11 cm. Of the five oaks it is the only one so; one other has 6 of 174 in the stone block, 4 cm at most (a bough), and in
  three some of the leaves are in a block.
- **Cause:** a new thing is not asked whether there is room. What is **carried** is ("no room for Post Lantern there …", `place_to_set_down`, R3); `place`
  (`engine/src/live/action.rs`) asks only about rules, routes and landforms.
- **Fix wanted:** one rule for both, the same words, the ghost red. What is meant to be in the ground (roots, a foot, a door fitted into a hole) does not count against it. **Decided by the user (2026-12-30):**
  no trunk in a wall; only solid wood counts, leaves may touch it.
- **Beside it, very small:** the wheel's scale stays when another element is chosen: after the lake at 0.25x the oak too was offered at 0.25x. The test list
  does not say to turn the wheel up again. Recommended, not asked yet: each element starts at its own size.
- **Fixed:** what is newly placed is asked for room as what is set down is, in the same words (`World::room_for_new`, `engine/src/live/setting.rs`; asked by `Action::Place`, so in a shared world too): none of its
  solid may be in anything by more than a hundredth of its size. Not counted: roots, what of it is no higher than the ground comes up on a slope (a trunk's foot, a bridge's ends in the banks), a door in its opening, a step of a design. The ghost is red and the reason stands in
  the corner; a click then only says it. Test: `no_trunk_is_placed_in_a_wall` (`engine/tests/fits.rs`), over every rooted element; its leaves may be in the wall.
- **Beside it:** each element is offered at its own size, whatever the wheel gave the one before (`PlaceMode::select`).

### G89. A lake laid beside a lake is laid deep down and drains the first — open (second round)

- **Step:** beside 5.10. **Seen:** 2026-12-29 in the recording, `target/hand/fix5.jsonl`, not reported: with a lake at 0.25x at 41.2, 46.4 (seq 84677, water at -0.19 m), a
  second 4.5 m off (94014) got its water at -0.62 m, a third touching the first (94476) at -1.05 m, its banks cut back 2.3 m up; undone by the user at once.
- **Measured** (`target/hand/keep/r2-g89-lakes.rs`; replay with 0 differences): the third takes the first one's water away: where that stood 40 cm deep there is
  air down to its bed, but for scraps of water along its edge. On the same spots without a lake the second would lie at -0.13 m, the third at -0.19 m; from 6.3 m off on, the
  first changes nothing.
- **Cause:** a lake is laid below the lowest ground about its rim (`lay_open`, `open_rim`, `engine/src/live/features.rs`), and that is asked through
  water (`ground_height`): the lowest "ground" is the first lake's bed.
- **Fix wanted:** where water stands about the rim, its level counts, not its bed: a lake touching another has the same level and joins it. What is
  laid never takes the water of what is there; where the levels cannot agree it is refused with the reason. The same for rivers.

### G90. A bench sawn in two: one half slides 41 cm sideways over the other — fixed 2026-12-30

- **Step:** 3.2. **Seen:** 2026-12-29 by the user ("the two pieces slide into each other"), picture `1798545154.png` (`target/hand/keep/r2-g90-bench.png`);
  `target/hand/fix3.jsonl`, `Cut` at seq 4710, `Settle` 4712 and 4714: the bench sawn through the middle.
- **Expected:** each half has its two legs at its outer end, so each tips towards the cut until its cut end lies on the grass, about where it stood.
- **Measured** (`target/hand/keep/r2-g90-bench.rs`; replay with 0 differences): the left half tips by about 8 degrees and is stopped with its cut end some 29 cm above the grass. The right half does not tip at
  all: upright on its legs it moves 41 cm to the left and 8 cm back, its seat over the other's, the rails of the two backs side by side. They
  hardly share any wood (9 cm³, 5 mm deep), but it looks like one pushed into the other. Each is then noted as resting on the other.
- **Cause:** sawn with no gap, the two lean on each other at the top as soon as they tip. A body stopped as it starts to tip **slides the way it
  overhangs** (`slid` in `fall`, `engine/src/live/falls.rs`), a tenth of its size at a time and up to six times: here five times. That is meant for a log hung over
  a wall's top, which so comes off the edge. Here it takes a half standing on level ground on top of its neighbour.
- **Fix wanted:** what stands on its feet and is stopped by its neighbour does not slide towards it. It gives way the other way, and only as far as it needs to turn, as real halves
  push their feet apart. The slide over an edge stays for what hangs over one. And two pieces that hold only each other up are not at rest (compare G83). To be checked on
  all elements, sawn through the middle: no piece ends up farther off than it must to lie down, and none over the other.
- **Fixed:** what is stopped beside it, by something it does not stand on, never slides towards that (`stopped_beside`, `engine/src/live/falls.rs`). If that would not stand without it, or has itself just given way,
  it goes back, as far as it comes over it in turning and no farther (`gives_way`), and so does the other. The bench: 20 cm the one, 15 cm the other, both with their cut ends on the grass. The slide over an edge stays.
  And only what stands on its cut is pushed over the way it was sawn: the half beside a cut from above was thrown over its own legs.
  Test: `what_is_sawn_through_the_middle_lies_where_it_stood` (`engine/tests/holds.rs`), every element sawn through the middle.

### G91. A bench on a slope often stands level with its feet in the air — fixed 2026-12-30

- **Step:** 3.5. **Seen:** 2026-12-29 in picture `1798545681.png` (`target/hand/keep/r2-g91-benches.png`), not reported; `target/hand/fix3.jsonl`, seq 35604: a bench at 44.46, 47.78 on the wide mound, yaw 0.
  Then reported by the user ("works for some positions, not all"), `1798545734.png` (yaw 60), `1798545736.png` (yaw 0) and `1798545738.png` (yaw 315; `target/hand/keep/r2-g91-ghost-*.png`).
  The bench of seq 35768 at 43.31, 45.97 leans as it should.
- **Measured** (`target/hand/keep/r2-fix3-lean.rs`): the slope there is 23 degrees, less than the 27 a thing is turned to. Across its short side the bench would fall over
  backwards, so it is put upright on its highest foot, as decided with G11; one foot is 43 cm over the ground. Turned by 30 degrees or more it leans there too, all feet within 3 cm.
  Where the list aims, 43.5, 45, it leans whichever way it is turned.
- **How often** (`target/hand/keep/r2-g91-far-side.rs`): on the wide mound, wherever it slopes more than 1 in 7, in 8 turns each: 1018 of 4032 are put level, a quarter. It begins at about 13 degrees,
  half of what the rule of G11 speaks of: the bench is heavier at its back, and falls over backwards from about 14 degrees on. On the line the user looked along, yaw 60 and 0 stand level
  with a foot 27 to 42 cm up from 2.6 m off on, yaw 315 leans. Only at 13 of the 504 places does no turn hold.
- **So made as decided with G11, but it hovers**, and nothing says why. **Decided by the user (2026-12-30):** nothing is placed hovering. The ghost is red and says "it would fall over
  here: turn it (R)" or "too steep here", as a carried thing without room does. Goes with G83 and G90: nothing stays up unless something bears it. That it does not stand is shown by the lake of seq 45392: as the ground near it changed, the hovering bench was asked and fell on its back. Step 3.6 would then change too.
- **Fixed:** what stands by itself is placed where it stands, or not at all (`World::place_for`, `stand`, `engine/src/live/feet.rs`): "it would fall over here: turn it (R)" if it would stand turned another way, else "too steep
  here"; the ghost is red. What stands by itself nowhere, on level ground neither (a rope, the acorn, the water gauge), is put upright as before. A `Place` itself is only asked for room, not whether it stays: a
  design, or a script, may set down what the next step holds.
  Test: `nothing_is_placed_hovering_or_in_a_hill` (`engine/tests/standing.rs`), every element that stands by itself, over two mounds.

### G92. On steep ground a bench is placed half inside the hill — fixed 2026-12-30

- **Step:** 3.6. **Seen:** 2026-12-29 by the user, picture `1798546026.png` (`target/hand/keep/r2-g92-bench-in-mound.png`, the bench on the left); `target/hand/fix3.jsonl`, seq 54908: a bench at 0.88x at
  40.42, 41.94 on the side of the small steep mound (45 degrees there).
- **Expected:** steeper than it is turned to, it stands upright on its highest foot (G11), or is refused (G91).
- **Measured** (`target/hand/keep/r2-fix3-steep.rs`, replay with 0 differences; `r2-g92-no-answer.rs`): two feet are 39 and 44 cm in the soil, the other two about 1 m in the air; 8 of its 54 litres of wood are in the hill. The other two benches on that
  mound share nothing with it: one leans on all four feet, one stands level, a foot up to 55 cm in the air (G91).
- **Cause:** `World::stand` (`engine/src/live/feet.rs`) looks for the ground under each foot from a little above what a slope of 1 in 2 would need. Where the hill is steeper that place is already
  inside it; that is taken for "something is in its way" and there is no answer at all. The window then puts the bench upright at the very point aimed at (`ask_stand`,
  `play/src/place.rs`), as meant for walls. All over that mound in 8 turns each: no answer in 872 of 3816, a foot up to 70 cm deep.
- **Fix wanted:** with G88 and G91 one rule for whatever is newly placed: it has room, nothing solid of it is in the ground, and it stands by itself; else the ghost is red and says why. No answer
  is a no, never "as aimed".
- **Fixed:** with G91. A place already in the hill is told apart from a wall by the way out of it, and is "too steep", and no answer is a no: nothing is put "as aimed" any more. The same test.

### G93. Whoever falls is drawn in rapid jerks — open (second round)

- **Step:** beside session 6. **Seen:** 2026-12-29 by the user, as a person or the camera falls: "rapid zig zag movements".
- **Expected:** a fall is one smooth movement, at every size and frame rate, seen from within and from behind.
- **Measured** (`target/hand/keep/r2-g93-fall.py`: the recorded feet of `target/hand/fix6.jsonl`, and the camera's rule worked out over them at 60 frames a second; the recording holds no frame times,
  so the camera's figures are worked out, not recorded). Two faults, one on the other:
  1. **Uneven steps, at every size.** From frame to frame the body falls by turns too little and too much: 2.96, 4.95, 3.64 cm; 4.84, 7.77, 5.52 cm. The same sideways: 5.9 cm as a rule, now and then
     3.0 or 8.9. So it is there in walking too, only less plain.
  2. **The camera lags and snaps, mostly for a tiny.** Seq 8458 to 8637, 0.6 m down at 1.7 cm tall: in 35 of 179 frames the camera jumps onto the body, between them it falls behind by up to a third of
     its height, to and fro every 2 to 4 frames. In the other tiny falls 12 of 115, 14 of 35 and 13 of 112. For a person not once in the recorded falls (up to 1.7 m); worked out, it begins in a drop of
     somewhere between 10 and 30 m.
- **Cause:** `step` (`play/src/main.rs`). (1) The body goes in whole steps of 1/120 s and is drawn where the last one left it; what is left of the frame's time (`player.owed`) is not drawn. A frame thus shows
  2 steps, but at times 1 or 3. (2) The camera's height is eased after the body, as meant for stairs, but only while it is less than half a body height behind; beyond that it is put on the body at once,
  and the easing begins anew. The figure is drawn at the feet without easing (`play/src/figure.rs`), so in a fall figure and camera also move against each other.
- **Fix wanted:** one place that says where the body is *drawn*: between its last two steps, by the time left over; figure, camera and what is carried all take it from there. The easing is for
  steps and stairs underfoot only, never for a fall, and never ends in a jump. For looks only: the engine's steps and the recordings stay as they are.
- **Check wanted:** falls, stairs and walking, at every size and at 30, 60, 144 and uneven frame rates: the movement drawn per second never goes back and forth, and camera and figure stay together in a fall.

### G94. Water in a new hole stands 7 mm lower than the puddle it opens onto — open (second round, small)

- **Step:** 7.6. **Seen:** 2026-12-29 in the replay of `target/hand/fix7.jsonl` (seq 16582; `target/hand/keep/r2-fix7.rs`), not by the user: nothing of it shows in the picture (`1798547154.png`).
- **Expected:** water that is joined stands at one height.
- **Measured:** the puddle at -8.96 cm, the hole beside it at -9.64 cm, with a sheer step of 7 mm between them where they meet. Nothing to a person, but almost half as high as a tiny.
- **Cause:** the hole is filled to the lowest place on its rim, as it should be (`levels`, `engine/src/water.rs`), but water that was there from the beginning, such as a trial's puddles, "stands where it stood"
  and does not go down with it.
- **Fix wanted:** what is joined stands level, whoever let the water in. To be solved with G89 (a lake beside a lake), where the same is wanted.

### G95. The stump of a felled oak says "waits: unsupported attachment" — fixed 2026-12-30

- **Step:** 7.7. **Seen:** 2026-12-29, picture `1798547187.png`: at 170.2 s "oak stump, waits: unsupported attachment", a second later "something is in its way (occupied)", which is right: the felled crown lies on it.
- **Expected:** words that say what is the matter (as G27 and G30 wanted of theirs).
- **Cause:** `assemblies` (`engine/src/live/growth.rs`) stops at the first thing that rests on the stump and is not mounted there, before it is asked what is in the way. Its other refusals too are the engine's own words
  ("missing rider", "a cut rider waits").
- **Fix wanted:** say it for whoever plays, by name: "waits: Growing oak lies on it"; and look through all the reasons for growth to wait at once, not this one alone.
- **Seen again:** 2026-12-29, step 12.2, `target/hand/keep/r2-g95-willow.png`: the willow's stump "stopped: unsupported attachment" as long as the felled tree lay with its sawn end on it
  (it `rests_on` the stump); with the tree carried away it said "nothing is in its way now". So plain words would be "the felled tree still lies on it".
- **Fixed:** "waits: Growing oak lies on it". And where a place it needs is taken: "Growing oak is where it will grow", or "the ground is" (was still "something is in its way (occupied)", seen again 2026-12-30). Every reason growth has to wait is told by the names of things (`assemblies`, `plan_lift`, `plan_growth`, `engine/src/live/growth.rs`): what lies on it, is fixed to it, was
  cut, is another's, has no free way up; that its roots are not in the ground, or it is locked. Tests: `engine/tests/trials.rs`, `growth.rs`.

### G96. The deck of a felled oak stays in the air on the side of its bough, held by nothing — fixed 2026-12-30

- **Step:** 8.4. **Seen:** 2026-12-29 by the user, picture `1798547755.png` (`target/hand/keep/r2-g96-deck.png`): "the deck stayed attached, the rest came down". `target/hand/fix8.jsonl`, seq 11628.
- **Expected:** by the list, that oak, deck, rope and house all come down. The oak did (G33 is mended), rope and house lie on the lawn.
- **Measured** (`target/hand/keep/r2-fix8.rs`, replay with 0 differences): the deck went over with the oak, keeping its exact place on the bough, and is now 97 degrees from upright, 0.97 m up. It is
  no longer mounted: that relation is gone since the cut, only "rests on the oak" is left. Nothing is under it: moved straight down in the measurement it gets free of the oak at once and touches nothing of it
  60 cm down. Still `World::stands`, `none_unsupported` and `nothing_falls_further` all call it settled, and it was there still 54 s later.
- **Cause, two things:** (1) the deck's mount is declared to end when either end is cut (`cut ends`), wherever the cut is, here 40 cm below the bough. (2) So it should have dropped, but `fall`
  (`engine/src/live/falls.rs`) takes what neither stands nor drops for "held between faces too steep to lie on", even if there is but one face and nothing opposite. Not traced: why the
  asking for its drop finds none; most likely its body, touching the bough along its whole face, counts as caught on it.
- **Decided by the user (2026-12-30):** what is mounted stays mounted as long as the piece it is mounted on keeps that place (`on_cut` by anchor, as I3 has it for others). Then the deck goes down with its bough as here, but is
  really fastened, and falls when its bough is sawn off or it is untied. Rope and house, only laid on, fall off as now.
- **Fix wanted in any case:** wedged is only what is held from two sides; what lies against one steep face falls. The laws have to ask that too, or they pass over it.
- **Check wanted:** every element that can be mounted or laid on another, the lower one felled eight ways: each thing is fastened, or borne from below, or on the ground.

- **Not a finding, decided by the user (2026-12-30):** soil put on a door with the shovel stays on it as a lump (`fix5.jsonl`, seq 22238 and 22394, undone). Not to be
  mended, since `B` goes from players (I4).
- **The cause of (2), traced:** the deck's flat underside stood against the bough's sawn end, and the points of it just over that end's rim counted as standing on the rim. They were over its middle, so it was taken for hung up
  by them and at rest.
- **Fixed:** (1) a mount goes with the piece that keeps its place, whichever end is cut (`on_cut(OnCut::Anchor)` in `elements/branch-platform`, rebuilt; `carry_declared_through_cut`), and stays as that piece falls
  (`bring_down`), whichever way that falls (see below). The bough sawn off takes it along; untied, it falls. A growing stump that keeps a deck and was cut waits, and says so. (2) A thing stands on
  something only where, let down, it comes into it on a face that level (`comes_in`, `engine/src/live/relations.rs`): just over the rim of an upright face it does not. (3) What lies against faces on one side of it only is not wedged: it goes off them and falls (`away_from`, `slide_off_snag`,
  `falls.rs`); so does what is stopped as it tips by something no farther out than its own weight. The laws ask by the same fall, so they see it too.
  Test: `what_is_on_what_is_felled_goes_with_it_or_comes_down` (`engine/tests/holds.rs`): the deck, rope and house on every body with an anchor, felled eight ways, untied, and the bough sawn off.
- **Tried by hand again (2026-12-30, `target/hand/fixg8-oak.jsonl`, `fixg8-oak-2.jsonl`):** of five cuts the deck stayed on in three and came off in two (seq 764 and 4623), by which side was sawn: where the oak fell onto
  the deck, its place came to be in the ground, and it was let go of. Against the user's decision above. **Fixed:** what is fastened to a thing is of its body as that falls (`with_tied`, `Graph::tied_to`), so the oak comes to lie on
  its deck; the two rest on what either touches, and neither falls by itself (`bears_it`). Untied, the oak is asked again too. The test above now wants the deck on its piece in every one of the eight ways; the user's five cuts and 48 more, at four
  heights and twelve sides, keep it as well.
- **Seen beside it, open, small:** in one of these (seq 4623) the tiny house goes down close along the stump by 3 mm a settling and takes 122 of them, some two seconds. It comes to lie rightly.

### G97. Black spots at the foot of a wall that stands flush in the hole dug for it — open (second round), only looks

- **Step:** 9.4. **Seen:** 2026-12-29, picture `target/hand/keep/r2-g97-spots.png` (`fix 9b`): one black spot left and one right of the door, between the wall's
  foot and the grass, some 10 to 20 cm wide.
- **It is no hole.** The ground is whole there and one stands on it as elsewhere. The surface drawn there has normals that point into the ground, so it is lit
  from behind (`target/hand/keep/r2-g97-map.rs`: in cells of 6 cm just at z 722.4 to 722.6 and z 725.65 to 725.95, the two places in the picture).
- **Cause:** `front-ground` digs a hole and `wall-left` and `wall-right` fill it, with the same front face to the hundredth of a millimetre (x -248.0). Between the
  two the engine reckons a surface that is not there: along the plane the ground is solid by 0.008 mm only. If that plane also lies on the grid of the chunk's corners, the
  surface is taken to run along it for a few triangles where the grass meets the wall (`net` and `sharpen`, `engine/src/chunk.rs`).
- **How often** (`target/hand/keep/r2-g97-flush.rs`: a hole filled by a block, on 36 slopes, only the visible foot counted): flush and on the grid, wrong on 35 of 36 slopes,
  some 50 cm² each; flush and on half a cell, on 9; flush and beside the grid (13 mm), on none; standing out by 1 to 5 cm, on 0 to 3, under 1 cm² in all.
  Plans are given in round numbers, so it is to be expected with other buildings too.
- **Fix wanted, for all strokes:** a seam between two strokes that touch is no surface. Either the distance is reckoned as solid through where what is added touches what is there
  (`Op::Add`, `engine/src/edit`), or a chunk does not take a corner as near to the surface as this for a place where it runs. Moving the walls of this one plan is no fix.
  The first changes what the engine computes: `engine/tests/machines.rs` is then to be recorded again.
- **Tests:** the kept trial as a law: blocks flush in their holes, on and off the grid, on many slopes and at every level: no triangle's normal points into the solid.
  G84's dark holes round the door may be related; not measured.

### G98. A daisy one stands on is drawn five times as wide as it is — open (second round), only looks

- **Step:** beside 9.4. **Seen:** 2026-12-29, pictures `target/hand/keep/r2-g98-a.png` and `r2-g98-b.png` (`fix 9b`): a large pale thing between the shoes. The tester:
  it happens when stepping on a plant. That is right.
- **Measured** (`target/hand/keep/r2-g98-daisy.rs`, the daisy at -243.475, 724.987): some 4 cm wide by itself, drawn 18.3 x 17.9 cm where the tester stood
  (`fix9b.jsonl`, seq 26982 to 29563, and 22973 to 23575: 1 to 3 cm from its foot); 5 to 11 cm wide with the body 5 to 25 cm off.
- **Cause:** what grows near a body is bowed away from it (`bent`, `play/src/surface.wesl`, and the same in `surface_prepass.wesl`), but each corner by itself: its
  direction and strength are reckoned from where that corner is, not from the plant's foot. Under the middle of the body every petal goes its own way, up to 8 cm
  outward. A corner carries only its height above the foot (`to_bevy_with_scatter`, `play/src/chunks.rs`), so the shader does not know where the foot is.
- **Fix wanted, for all that is scattered:** a plant bows as one, about its foot: one direction and one strength for all its corners, so each corner has to carry
  where its foot is. It then lies down whole, at its own size. Straight under the body the direction is any, but one (by its seed, or the way one walks).
- **Test:** every kind of scattered plant, with bodies at many distances and sizes: bowed, no two of its corners are further apart than they were, within a tenth.

### G99. A saved world whose own tile is not at (0, 0) is opened as another — open (second round), small

- **Found:** 2026-12-29, while looking into G98. `fix9` and `fix9b` have one tile, (-4, 11). The window takes a save's tiles only if one of them is at (0, 0)
  (`save_tiles` in `open_own`, `play/src/main.rs`); else it opens the garden at (0, 0) and leaves the save's tiles out, without a word. Tile (-4, 11) was wilderness then:
  same ground (0 differences in the replay), but other flowers, and the engine's own opening of the same file shows another world than the window does.
- **Not tried:** what is written when such a world is saved; by the code the tiles it was opened with, so its own would be lost.
- **Fix wanted:** a save is opened with its own tiles, wherever they lie; the module named on the command line, or the garden, only where a save has none.
- **Test:** a save with one tile away from (0, 0), opened by the window's own way and saved again, has the same tiles.

### G100. A design just kept has the name of an older one, and `F2` offers the older one first — open (second round)

- **Step:** 10.3. **Seen:** 2026-12-29, picture `target/hand/keep/r2-g100-local-1.png` (`1798556296.png`); `fix10.jsonl`, seq 14058 to 17225. The tester kept three blocks of
  58 cm side by side ("kept as local-1, 3 steps", `1798556176.png`), chose `local-1` and had three blocks of 1.12 m built, one behind the other and the first under the lawn.
- **Cause:** there are two designs called `local-1`. What was built is the one of the first round (`6bf7067d...`, the buried design of G60, kept 2026-12-26 with the origin still
  wrong); the new one is `e154d031...`, and it is right: three blocks side by side, their feet 6 to 8 cm in the ground as they were set. `keep` (`play/src/build.rs`) looks for a free name in
  `made/blueprints/` only. The folder of the old one was removed at the end of its session, as the test list said, but its entry in the Gallery (`catalog/`) stayed, and
  `F2` lists the Gallery. The list has nothing by which to tell two of one name apart, and sorts them by their hash, so which comes first is chance.
- **Seen beside it:** the first step of the old design lay wholly underground and was passed as there already (seq 14131).
- **Fix wanted:** a name is free only if neither the folder nor the Gallery has it. And where two designs do have one name (another's, or a newer version), the
  list says which is which: when it was kept and by whom, the newest first. Is a design taken away, it goes from both places; there is to be one command or key for that.
- **Tests:** a design kept, its folder removed, another kept: another name; two of one name in the Gallery: the list tells them apart, the newer first.
- **For the test list:** its last line of session 10 removes the folder only, which is how this came about. The five entries `local-1` to `local-4` were taken out of the
  Gallery on 2026-12-29 with the user's leave and lie in `target/hand/keep/r2-g100-designs/`. Two other names are there twice as well:
  `hill-stairs` and `a home behind the hill-stairs`, each in two versions that the list does not tell apart.

### G101. `F4` says "there is nothing instead of stone at (30.63, -0.03, 46.60)" — open (second round), small, only words

- **Step:** 10.4. **Seen:** 2026-12-29, pictures `target/hand/keep/r2-g101-words.png` and `1798557565.png`. The refusal itself is right (blocks 30 and 11 cm off), but the
  sentence is hard to understand, gives a place in the world nobody can find, and is the same for 30 cm as for 11 cm off.
- **Fix wanted:** plain words with what to do, as "your block is 11 cm too far to the right: it may be 10 cm off at most"; if there is no block near, "no stone is there yet".
  The missing part could show in the outline. With G95: look through all such messages.

### G102. Beside a hole dug by a person, the pebbles stand in ragged pits — open (second round), only seen as a tiny

- **Step:** 1.1. **Seen:** 2026-12-29 by the user ("the mud shows distortions"), as a tiny on the bank of the pond beside three strokes of the shovel:
  `target/hand/keep/r2-g102-pits-a.png`, `r2-g102-pits-b.png`. No pebble hangs in the air any more, so G9 itself is right.
- **Expected:** a pebble sits in the soil without a gap, or is gone and the ground is closed over it.
- **Measured (replay of `fix1-2.jsonl`, 0 of 5086 differences; `target/hand/keep/r2-g102-pit.rs`, a strip of 1.2 x 1.7 m):** where the soft rim of the
  brush lowered the soil by 0.2 to 2 mm, 8 of 8 pebbles are partly eaten away (26 to 82 % of the stone is left) and stand in a pit up to 6 mm wide and
  4 mm deep. Where it was lowered by more, all pebbles are gone; 4 of them, all at 6 to 7 mm, left an empty pit. Four more have a small gap though the soil above their middle was
  not lowered.
- **Cause:** the mending of G9 (`loosened`, `LOOSE` = 3, `engine/src/edit.rs`): a loose stone is taken three times as fast as the soil, **from all sides, from below too**.
  So in the rim it shrinks inside its bed, and the bed stays open. The walls are ragged because the distance jumps there, from up to 6 mm of air to 0.5 mm of
  soil within 1.5 mm (`r2-g102-walls.rs`): the soil's own distance still counts from the old surface, not from the wall of the pit. So where the surface runs
  between two points of the grid is guessed wrong.
- **Not explained:** the pale blue patch in the empty pit beside the figure (first picture). There is no water there; perhaps a hole in the drawn surface.
- **Fix wanted, general:** a loose stone goes **whole or not at all**: with it goes its bed, filled up with the soil around it; what stays is not touched. Then
  nothing can shrink in its bed, and no pebble hangs either. Check over all areas with loose stones, at several depths of the rim: no air under the new
  surface that was not there before.

### G103. A server started again writes over its recording, and says that the areas are no longer ann's — open (second round), small

- **Step:** 13.4. **Seen:** 2026-12-30, the user's terminal and `target/hand/fix13.jsonl`.
- **The recording:** the server started with the same `--log` begins the file anew, so all that was recorded before the restart is gone (`ActionLog::create` in
  `net/src/server.rs`). The window does better: it takes the next free name (`fix1-2.jsonl`, `play/src/main.rs`).
- **The words:** "0 of its areas are ann's now: everyone may dig, build and cut there". It counts only what was newly given (`make_public`, `net/src/bin/server.rs`). The area
  is still ann's, as the save shows.
- **Fix wanted:** the server takes the next free name too, by the same function. And it says what is so: "its area is ann's".

### G104. While the server is gone, the others stand frozen where they last were, and nothing says so — open (second round); the tester saw one of them not at all

- **Step:** 13.4. **Seen:** 2026-12-30 by the user: "bea sees ann but ann doesn't see bea when the server is down". No picture from the break; `1798617846.png` and
  `1798617852.png` are from half a minute after it, and there each sees the other.
- **Measured (`target/hand/keep/r2-g104-down.rs`, a server and two players without windows, stopped four times, standing and walking, for 10 s each):** both copies keep
  both players all the time. The other stays where they last were as the server went, wherever they walk meanwhile. So that bea was **gone** from ann's window
  could not be made to happen again.
- **Likely, not known:** ann did not move in the break and so was where bea saw her. If bea walked, ann had her at her old place, perhaps out of view. To be asked of the
  user: was bea nowhere, or somewhere else, and did ann's top lines say "with bea" or "alone here"?
- **Fix wanted:** while the server is gone, the others are shown as not reachable (pale, "last seen here"), the same way in every window. That one can't know where they
  are is right; that it looks as if they stood there is not.

### G105. On a slope the other players' feet hang in the air; only one's own are fitted to the ground — open (second round)

- **Step:** beside 13.4. **Seen:** 2026-12-30 by the user, both windows at once, `target/hand/keep/r2-g105-feet.png`: ann on a round heap of soil. In ann's window
  one leg is bent and each shoe lies on the slope; in bea's window ann stands with both legs straight, and one shoe is in the air.
- **Expected:** everyone sees a person stand in the same way.
- **Cause (read in the code):** the ground under the shoes is looked for only for one's own figure (`follow_ground`, called once in `animate`, `play/src/figure.rs`). For the
  others it is done only when they sit (`sits`). Where ann stands is the same in both windows; only how the legs are drawn differs. It is not in the
  recording and touches nobody's game.
- **Fix wanted:** the same call for every figure near enough for its feet to be seen (`FEET_SEEN`, as for those who sit), so one rule for all figures. Six places are
  looked at for each figure and frame, so what it costs with many players near is to be measured. Player-made characters are not fitted at all today,
  not even one's own: to be done with it, if their legs allow.

### G106. Looking up while sitting, the camera is inside one's own body — open (second round), small, looks

- **Seen:** 2026-12-30 in a picture of the user's from the quadcopter's seat (`target/hand/keep/r2-g70-quad-inside.png`), sent without a word about it: the t-shirt from within, the hole of its
  neck and the inside of the head.
- **Cause, by the code (not tried):** in third person the camera goes back along the look (`frame`, `play/src/main.rs`), so looking up it comes down behind the eye, and in a seat that is into the
  trunk. One's own figure is hidden by the distance alone (`player.back > 0.6`, `figure::animate`), not by whether the camera is in it.
- **Fix wanted:** hide it whenever the camera is inside the body's own room, or keep the camera out of that. Belongs to group 11.

## Common causes

The user, 2026-12-25: these are to be solved **in a lasting way, not one by one**. So where findings share
a cause, solve the cause. What follows is a proposal, to be worked out before any of it is coded.

### R1. The engine does not know what is fastened to what — fixed 2026-12-27

An element is a bag of meshes, some solid. When it is cut, carved, felled or turned, the engine guesses from
planes and boxes what belongs together. Hence **G7** (lower halves of leaves stay behind), **G44** (strands stiff)
and **G39** (the door's leaf becomes one with its frame, its trim stays behind).

- **What an element would say:** of each part that is not the main body, **where it is fastened** (a point on a
  solid part) and **how**: *stiff* (moss, trim, knots, round leaf clusters), *hanging* (strands, tassels,
  loose rope ends) or *moving* (a door's leaf on its hinge). Many alike, such as strands, each have a point of their own.
- **What the engine would do, alone and for every element:**
  1. A part goes, whole, with the piece that keeps the point it is fastened at. It is never cut in two by a
     plane that only passes through its leaves.
  2. If that point is cut or carved away, the part goes too. Nothing is left in the air.
  3. A hanging part points down in the world, however its piece lies, is carried or falls. Where the ground is
     nearer than its length it lies along the ground, not through it. For looks only: it
     bears nothing, and play does not depend on it (`ISLAND_PLAN.md`, "Presentation").
  4. A moving part keeps its own solid and is carved in its own frame, so it goes on moving.
- **What keeps it so:** `plateau check-element` tries it on every element: sawn at many heights, laid on its
  side, carved. It fails if a part is left without wood, a strand is cut from its upper end, or a hanging one does
  not point down. A part that says nothing of where it is fastened is refused, so new elements cannot bring it back.
- **Cost:** a change of the contract (SDK, `region.wit`, engine, drawing, guide), so by `AGENTS.md` a new version,
  every module built again and the elements with leaves or trim changed. One piece of work, not a small one.
- **Helped by it, but needing work of their own:** **G6** (a bough known as a part can be sawn across by itself) and
  **G42** (what holds what is known, not read off 7 cm cells; the push is a fault apart). **G43** is not
  solved by it: aiming must go by the wood, not the box.
- **Fixed:** by that proposal, agreed 2026-12-27: contract `plateau:region@0.16.0`, saves `plateau-world 15`. An element says of each mesh that is not
  its body `stiff`, `hanging` or `moving`, and where (`make/ELEMENT_GUIDE.md`, "What is fastened to what";
  `engine/src/fastened.rs`). `check-element` refuses an element that does not say it, or whose parts are not fastened in its wood, and
  `engine/tests/parts.rs` saws, carves and lays down every element.

### R2. "Held up" is asked of one thing at a time, by touch alone — fixed 2026-12-27

Whether a thing stands is told from what it touches, not from what really bears it. Hence **G48** (pieces hold each other
up), **G46** (one wet point carries a whole trunk) and **G8** (the person on top holds the log). **G33** (a 44 g
deck stops a falling tree), **G42** (the push goes to the wrong piece) and **G21** (what leaned is not asked again) belong
to the same work: what happens to a pile when one thing in it changes.

- **One rule for every loose thing:** a touch bears it only if
  1. it is from below, on a face not too steep to lie on;
  2. what it touches is borne by the ground **without it** (counted from the ground up, never in a ring);
  3. water bears only what is in it, and a body on top bears nothing.

  With its middle not over such touches, it falls. Two things leaning on each other, each with a foot on the ground, still stand.
- **What keeps it so:** a law checked after every settling in the tests, on all kept recordings: no loose thing at rest
  without such a bearing. And a test that saws a felled tree at random twenty times and then looks for anything in the air.
- **Cost:** the kept hashes change where something now falls that hung before. The work must stay with what an action touches.
- **Fixed:** by that rule (`engine/src/live/falls.rs`, `afloat.rs`, `relations.rs`). Two laws keep it so, `none_unsupported` and
  `nothing_falls_further` (asked again how it stands, nothing that has settled moves; `engine/src/laws.rs`). They are asked in
  `engine/tests/holds.rs` and over the recordings of `engine/tests/machines.rs`. The hashes were recorded and pinned again.
- **Found since, sawing a felled tree at random sixty times over (group 3), and fixed:** a piece caught on a corner stayed there (it now goes
  level off it); a sawn limb was not seen to be what jams another; a settling out of budget was taken for one at rest; and two that
  jam each other went to and fro without end (the second time, the one takes the other along).
- **Not in it:** a thing that is only *placed* stays as it was placed until something near it changes. Asked at once, a rope slid off its deck
  and a lamp tipped over. R1 did not change that: an element says how its own parts are fastened, not how it is fastened to the world.

### R3. Whether a thing fits is not asked of the thing as it will be, where it will be — fixed 2026-12-26

**G54** (a body stops growing at a size nobody asked for) and **G56** (a lamp goes through the ceiling) are one fault: the engine starts,
and takes whatever comes out.

- **One question for all:** "where, as near as can be to here, does this fit whole, and is the way there free?" Asked of a body that changes
  size or character, and of a thing set down, before anything changes. The answer is a place, or a reason in words with the
  numbers. Without a place nothing changes.
- **What keeps it so:** a law checked in the tests after every such action, on all kept recordings: what was moved or grown is in
  nothing solid deeper than the usual tolerance, and has the size asked for or the one it had.
- **Fixed:** `Body::room_for` for bodies, `World::place_to_set_down` for things. The law is in `engine/tests/fits.rs`, over many places,
  sizes and elements made there, since the recordings are not in git. See G54 and G56.

## Mistakes in the hand-test document

All (D1 to D29) put right in `docs/HAND_TEST.html` on 2026-12-28 and printed to the PDF again: where a finding
below was worked around in a step and has since been fixed, the step says what is seen now. New there: session 11,
what was mended, and in "Set up once" the line that takes what is built into the Gallery (G68). The copter's lever (D11)
is as it was, and the step says so.

- **D1, step 1.9:** `J` goes through **five**: Nimble Tiny, Plain Person, Strong Person, **Badger**
  (`made/characters/badger`), yourself. The Badger stays in the game.
- **D2, step 8.14:** after the first `J`, **four** more to be yourself again, not three.
- **D3, touchpad:** the list assumes a mouse. Say: left click is one finger, right click two fingers,
  the wheel two fingers sliding; `X` also carves while the brush is on.
- **D4, function keys:** `F2`, `F3`, `F4`, `F5`, `F9` and `F12` may need `Fn` on a laptop. The first
  `F12` in step 1.6 made no picture; soon after, the Windows key was dead. On some HP Victus models a
  plain `F12` (or `F10`) is the key's lock, so that press probably turned it on (not confirmed). The
  list should warn of it, and name `Print` as another way to take a picture.
- **D5, step 1.14:** plain `Z` / `Y` work only while the brush (`B`), placing (`P`) or carrying is on;
  `Ctrl+Z` / `Ctrl+Y` always do. The step should say so. See Q1.
- **D6, keyboard layout:** the search key is the *character* `/` (`Shift+7` on a Spanish keyboard).
  The brush-size keys `[` `]` are *places* on the keyboard: the two keys right of `P`.

- **D7, step 2.12:** the log weighs 89 kg, not 93. The halves came to 46.3 and 42.9 kg, exactly the
  whole log's 89.3 kg: the game is right.
- **D9, steps 2.19 and 2.20:** a ditch 2 m wide is too wide for the 2 m log and barely narrower than a
  trunk piece. Say about 1.2 m, which with a 60 cm brush also stays above the stone.
- **D8, step 2.14:** as printed it cannot come true (G6). Leave it out until that is fixed.
- **D10, step 3.7:** "They bump and come apart" promises more than the game does: the boat stops (G17).
- **D11, step 3.9:** "Let go and it holds about its height" is wrong. `W` and `S` move a lever that stays where
  it is left (`elements/copter/element.rs`): let go after `W`, it goes on climbing until the lever is put
  back with `S`. By hand it went to 28 m and then to 130 m. To be decided too: whether a copter should hold
  its height when let go, as most would expect.

- **D12, step 4.5:** "In the pond its marks are coloured" is wrong: the gauge looks the same wet and dry
  (`elements/water-gauge/element.rs`), only `Shift+I` tells.
- **D13, steps 4.5 and 4.7:** at the very edge both read "dry", rightly: the gauge's lowest mark is 5 cm above its
  foot, the wick's tip 12 cm. Seen by hand: gauge 4 and wick 8 in the recording. Say "where the water is
  at least 20 cm deep".

- **D14, step 5.5:** until G24 is fixed, say: brush of about 1.5 m, two strokes; and no `Ctrl+Z` in a trial (G25).

- **D15, step 5.7:** a person's smallest brush is 34 cm in radius and the trunk about 20 cm thick, so the stroke
  fells the oak (seen: seq 127024, "Growing oak fell"; the same 40 and 80 cm up in a replay). Say: as a tiny
  (`1`), whose brushes are 3 mm to 4 cm. A stroke of 3.4 mm left the oak standing in a replay.

- **D16, steps 5.9, 5.14, 5.15 and 7.5:** until G28 is fixed, say: press `,` until the line says `the clock stopped`,
  *then* `F9`, then `.` once.

- **D17, step 5.18:** cannot be done in `grove.plateau`. The grown trunk cannot be climbed from the ground (G31), and the
  rope is 19.5 cm long and hangs from the raised deck: its foot is about 95 cm up. Use a world with the
  sapling, where the rope reaches the grass: `target/hand/rope.plateau` was made for it (not in git; should
  go beside the other saves).

- **D18, step 6.7:** it says a round **green** ghost. The ghost of a fitted thing is yellow (`place_ghost`,
  `play/src/place.rs`); green is one not fitted. The door in it is green, though.

- **D19, step 6.9:** aimed at the frame itself, the shovel says `Shovel cannot dig wood — switch to Saw` (seq 87577), which is
  right and clearer. `Shovel stopped at wood inside brush …` comes when one aims at the soil beside it and
  the brush reaches the frame (seq 87686). The step must say where to aim, and name both.

- **D20, step 6.11:** says "one stroke", but not that a held `X` goes on carving; and what it calls right (the frame
  grows by itself) is no longer wanted (G40). The step goes, or becomes "the door stays as it is".
- **D21, steps 7.6 and 7.7:** 7.7 says one piece may shine, "the one with the base". Neither can: wherever the post is cut, the
  bulb is parted from the energy. The tester tried five lamps for it. It should say "neither shines any more". And 7.6
  should say to aim at the **red switch**.
- **D22, steps 8.1 and 8.11:** the names in the commands do not work here (G49). With hashes they do, tried 2026-12-25:
  `willow` is `90653daf06c3`, `wayside-willow` `de12293ef313`, `tree` `faf32495d128`. The list was printed without the
  commands having been run on this machine's `catalog/`.
- **D23, step 8.4:** the willow in the puddle is full grown by then, so pausing it shows nothing but the word "paused"; the tester
  was not sure it had worked. Better on a cutting that is still growing (with the clock slowed).
- **D24, steps 8.13 and 8.14:** 8.13 should say to press `Tab` until the place line says "Red Oak" (G53). 8.14 does not say what
  `Shift+L` is for: other versions of the character one is, as `L` is for a thing; the tester had to ask.
- **D25, session 8 as a whole:** the tester found it "a bit confusing". It jumps between terminal and window, and has four worlds
  and three trees of nearly one name (Oak Tree, Spreading oak, Red Oak, and the Growing oak found by mistake). Better one thing taken
  through all of it: find, look at, try, upgrade, undo, then make one's own; and say first what the session is about.
- **D26, step 9.1:** says "three stone steps"; there are four and a landing (picture `1798274377.png`).
- **D27, steps 9.16 to 9.19:** "about 60 cm" is not what the window shows: it shows the radius, 34 cm at the smallest, which makes a block of
  58 cm. And with `F2` off (9.19) the outline is gone, so it can't be built "where the outline showed it": say on which side of the first block it goes.
- **D28, step 9.17:** "aim at one of them" gives a buried design (G60). Until that is fixed: aim at the foot of the lowest block, where it meets the grass.
- **D29, step 10.6:** asks for a "seed", which the window calls "Sleeping acorn" (G61), and for growing in the pond, which can't happen (G51); the
  first of three willows, "Old Weeping Willow", never grows at all. Take a lamp instead: both windows see it go out at the same time.

## Open questions

- **Q1, plain `Z` / `Y`** (fixed 2026-12-27: they always work, as the help line says)**:** the bottom help line says "Z/Y undo/redo" without "only with a tool out",
  which misled the tester. Either say it there, or let plain `Z` / `Y` always work. Still to be
  confirmed: that plain `Z` does work with the SCULPT line showing (`play/src/main.rs:1814`).

## Ideas and questions from the test

The numbers I1 to I5 here are ideas, not the milestones I1 to I5 of `ISLAND_PLAN.md`.

- **I1, plants that clone themselves (2026-12-24, at 4.1):** a strawberry sends out runners, each roots as a
  new plant, and one clone could cover the whole floor. Read in `island-i5` (not merged), not tried:
  - Bounded: 24 living of one family, 32 m at most from its first, 48 seeded things on a tile, half the
    tile's ground, 4 births a tick (`engine/src/live/births.rs`, `rules.rs`, `workings.rs`). Nothing seeds
    where several play unless the rule book says `seeding 1`. Endless generations are tested.
  - Missing: a runner that joins mother and child. A birth is a thing of its own, with no relation between.
  - To check: `grove_on` and `family_of` leave out what has `ended`. A burnt plant's wood stands on (`Dead`)
    and a cut one's pieces lie on, uncounted, so burn-and-regrow may pile up things. The plan says occupied
    space stays charged until it is freed (`ISLAND_PLAN.md`, "Repeated effects").
  - A floor covered by one clone would need ground cover kept as a patch per tile, not a thing per plant (I8).

- **I2, building by design is the way to build (decided by the user, 2026-12-26):** in predefined steps that can be approved, reversed, adjusted and
  refined, as the hillside house was. Not by hand with `B`, except in special cases to be defined much later. How it was done, what works
  and what is missing: `docs/BUILD_BY_DESIGN.md`. Findings about digging by hand (G1, G9 and others) weigh less after this.

- **I3, an AI that tidies up what looks untidy (wish of the user, 2026-12-29, at 5.2; for a later session):** visual flaws as in G84 are to be cleaned up so that a
  thing looks clean by itself. Not planned yet. To start from:
  - What a rule can do, a rule should: flush with the wall, no gap at a joint. That holds for every element, costs nothing and is the same on every machine.
  - The AI for what no rule sees: it is shown pictures of the place from near and says what is wrong, as `plateau` shows Claude pictures of an area it has made.
    What it changes are ordinary actions or a new version of the element, so they can be undone and replayed. By I2 the player approves them.
  - To be decided: whether it runs by itself after placing and building or when asked; how much it may change (joints only, or the thing itself; G40: a made
    thing keeps its shape); whose model calls these are (on the subscription, never billed by the API).

- **I4, no `B` for players (the user, 2026-12-29, at 5.3; for the further development, goes on from I2):** "I think we have to get rid of B for players." Who can
  carve doors, wood and stone makes little fragments, and each would have to follow the rules of a thing of its own: fall, be picked up, float. Unless there is an
  obvious way for them to become things of their own once they are off what they came from, the complexity may be too high.
  - **What there is today:** a part carved off that is large enough does become a thing of its own (own weight, falls, can be carried, `derived_from` what it
    was; `engine/src/live/partition.rs`, `falls.rs`). Three cases do not: **crumbs**, under a hundredth of the thing or a few cells, stay with it
    and may hang in the air (`coming_away`); **loose ground** never falls, by decision (`WORLD_PLAN.md`, "Does terrain fall when undercut? No"); and thin
    splinters still joined to it stay (5.3, `1798536438.png`). G72 to G74 are of the same kind: what a cut leaves is where it goes wrong.
  - **Decided by the user (2026-12-29):** the brush (`B`, add and carve) goes from players, and the saw's `K` stays: one straight cut normally gives two whole
    pieces and no crumbs. The engine keeps carving, since the steps of a design are made of it; there each step can be checked for crumbs before
    it is approved. Not to be done during the test.
  - **Digging stays possible, but otherwise (the user's idea, to be discussed after the test):** not with a few geometric shapes, which can leave soil hanging.
    Perhaps a tool with which the player **outlines** the dig, and the AI is responsible for the digging itself. The same for caves and tunnels.
  - **Decided by the user (2026-12-30):** the held shovel of the island plan's milestone I5 digs only for the steps of a design, never freely. Digging by an outline comes
    after the fixes and before the shared Gallery (`ISLAND_PLAN.md`, "Where it stands and what comes next").
  - **To be asked then:** how one outlines a cave or a tunnel, which has no outline on the ground (its mouth, its way, its end?); whether every dig needs the
    AI, or the engine works out a plain pit from its outline and depth; the check that no ground is left hanging, which either needs; what a tiny
    outlines at its size; whether the workshop mode (`U`) keeps `B`.
  - **Changes with it:** core requirement 2 in `AGENTS.md` (sculpting and digging stay, but not by hand), digging in `ISLAND_PLAN.md` (I5),
    `docs/BUILD_BY_DESIGN.md`.
  - **For the test:** findings about `B` alone (G74) weigh less from here on, and so do steps that only try the brush.

- **I5, agreed standards for categories of things (the user, 2026-12-29, after session 12; for the further development):** for players to add things (car, tree,
  boat, copter, brick house, pond) there should be a minimum contract, agreed by consensus, of the traits and behaviours of each category. What keeps the
  standard is easy to add and fits the world. Who wants a new category in the category catalogue has its standard contract reviewed.
  - **What there is today:** one WIT contract for every element (`sdk/wit/region.wit`): seats, controls, holds, parts, how parts are fastened, kinds of relation.
    The Gallery reads from the module what it offers (`capabilities`: seat, control, climb, opens ...), and an entry can carry tests, to which a remix
    is held too (`trial::Tests`, `revision::inherit`). Tags are free words: nothing says what a "boat" must be able to do.
  - **Claude's proposal, not decided:** the WIT stays one for all, and a category is **data** on top of it: the traits it asks for, and tests that are run (a boat:
    has a seat and a control, floats level with one aboard, moves when worked, is dry inside). A WIT can say only that a function is there, not that
    a thing floats. Standards are made of small **traits** (floats, seats someone, can be sawn), so that an amphibian keeps two, and trait has to fit
    trait, not every category every other. The engine never asks for the category: what a thing does goes on following from its parts (phase N).
    Standards are fixed by version (`boat 1`, `boat 2`); what keeps none may still be made, and is called unsorted.
  - **The user, the same day: it could be as simple as** "a house has to be within certain dimensions and can be owned by one or more people". So a standard
    starts with a few plain rules: how large, who may own it. Tests like those above come only where a category needs them.
  - **Asked by the user, the same day: would a standard say "can be destroyed by a passing hurricane"?** Claude's proposal, not decided: three questions, three places.
    *Whether it breaks* follows from the thing (weight, the face it shows the wind, how it is fastened), the same rule for all, never from its category. *What it
    must stand* may be in the standard, as a number that is tried ("a house stands in 30 m/s"). *Whether storms may destroy at all* is for the rule book of the
    world or the tile, as with who may cut what. Today: a wind in the rule book (`Strengths::wind`, at most 60 m/s each way, does not change by itself), which pushes
    sails and things with parts; not houses or trees, and nothing breaks by a load. A house built by a design could be built again by it.
  - **The user's example of a good rule, the same day: "has a roof that is fitted so no rain can come in".** It says what is wanted, not how it is made, and can be tried:
    lines from the sky, straight and slanting, must not reach the floor of the rooms, but for a strip at doors and windows; where one does, the place is shown.
    Worked out by the engine, no AI needed. Needs: that the game knows what a room is and what belongs to the house (as for size and owner); how fine a
    crack counts, by the size of who lives there. There is no rain in the game yet; the check does not need it.
  - **Decided by the user (2026-12-29): how standards grow.** Step by step: start with a few rules, adjust them as findings and issues turn up. By consensus.
    And **nothing that exists is made to follow**: a thing keeps the version of the catalogue it was made by, and is brought to a newer one only if its owner wants it.
    Goes with what is planned for entries (`WORLD_PLAN.md`, X: a newer fix is offered, not forced). Claude's proposal for the way, not decided: a finding, a
    proposed rule, a run of it over all that exists (how many would no longer keep it), agreement, a new version.
    **To be solved first:** a thing can keep its standard only while the engine still runs it, and today a module built for an older contract is refused (`AGENTS.md`,
    "One contract", until the catalog, X). Mendings of the engine itself (as G72) reach everything, old things too.
  - **Missing for it:** the tests know waiting, sawing, carving, pressing, a guest and a stone, but not sitting, working a control, deep water, or meeting another thing.
    A brick house is a design today and a pond an element that opens the ground: a category must be able to hold either.
  - **To be decided:** who agrees (until there are players, the admin, as the Gallery's approval was decided 2026-12-06; votes later?); whether a standard only
    recommends or is needed to enter the shared Gallery; how many examples a new category must bring.

## Suspected before the test, to be confirmed by it

- **S1, step 3.5:** a sawn bench half, sawn again, may give a piece heavier than itself (33 to 35 kg
  from about 17 kg). Seen only without a window. **Confirmed at 3.3: G12.**
- **S2, step 2.2** (fixed 2026-12-27: all the window writes goes through `beside::plain`, which has "deg" for it and "-" for a dash)**:** the degree sign after "yaw" shows as a box. **Confirmed:** picture `1798114250.png`, after yaw and tilt. The `PACK`
  line has the same box for its long dash (`play/src/main.rs:2748`), picture `1798115917.png` (3.14).
- **S3** (fixed 2026-12-27, see G26)**:** the trial's puddle looks like a blue slab lying on the ground (`engine/src/trial.rs:429`). See G26.
- **S4** (fixed 2026-12-27: the text stands on a dark ground, with a shadow)**:** the white text at the top left is hard to read over pale rock.
- **S5** (fixed 2026-12-28: a crown's few flat faces are lit as the round thing they stand for but shaded each other as flat ones; where one turns from the sun its shadow is now asked at the round thing's skin, `surface.wesl`; before and after compared in pictures)**:** fine slanting stripes on the shaded facets of an oak's leaves, seen in picture
  `1798112450.png` (2026-12-24), much like the shadow lines PR #53 cleared from coarse ground. Not
  looked into.
- **S6** (fixed 2026-12-28: they were the chunks' skirts; from level water a chunk's edge now goes on along the water, `chunk::skirt`; test `nothing_hangs_down_from_level_water`. Still so: under water only its top is drawn, not the pond's floor, so below there is the sky's colour)**:** from under water, a tiny sees the pond's surface as a grid of dark tiles with torn strips
  hanging between them, pictures `1798112751.png` and `1798112755.png`, and in the trial's
  puddle `1798125478.png` and `1798125493.png`. Perhaps the edges (skirts) of
  the water's chunks. Not looked into.

## Progress

| Session | State |
|---|---|
| 1 | done 2026-12-24; 1.14 to 1.18 also seen in the recording and the save (`F9` took back 2 strokes, 4 came back after a restart) |
| 2 | done 2026-12-24; 2.22 went well (all was where it had been after the restart). 2.19 to 2.21 done, see G8; 2.15 to 2.18 seen in the recording and pictures (hole 2.5 cm wide, closed and opened again, a tiny 12 mm down in it, grown back on top of the stump, 0 mm in the wood). Walking out of the hole not tried |
| 3 | done 2026-12-24; 3.13 and 3.14 ok (`r2.jsonl`: up the steps, door opened at seq 865, in and out, PACK 38.7 t at 35 %); 3.12 the crown see G21, nothing else reported; 3.11 plays and hands over, but see G20; 3.10 see G19; 3.9 flies, see D11; 3.8 swims, leaves the water, drives on the lawn and back (seq 81240 to 90622), but see G18; 3.7 the boat stops at the car, see G16 and G17; 3.6 ok (boat), see G13 and G15; 3.4 one seat on each half (seq 29649 and 30355), see G13; 3.5 done, see G12; 3.1 see G10 and G11, 3.2 refused as it should, 3.3 halves of 16.17 and 17.18 kg (right), the second cut see G12 |
| 4 | done 2026-12-24; 4.10 went well (`4b.jsonl`); 4.1 to 4.9 done and right by replaying the recording (`4.jsonl`, `4-2.jsonl`): seed after 60 ticks; lamp 2 out after 300 ticks, lamp 3 300 in all over several presses; gauge 7 wet to dry within 18 ticks of being set down; wick 9 soaked after 60 ticks; lamp 12 saved with 240 left, out 300 ticks after it was placed. 4.6 only wet to lawn, not dry to pond; 4.8 see G23. Not looked into: placed in the shallows, the gauge is called "floating - step aboard" |
| 5 | done 2026-12-24; 5.19 right (the save: deck, rope and house in their places, the tie kept); 5.20 fails: G33; the paused oak of `rope.plateau`, let go on, grew and lifted deck, rope and house 93.75 cm, right; 5.18 right on the rope (in `rope.plateau`; stood on the deck), but see G32, and G31 for the trunk; 5.15 right: the sapling waited, then grew once the tester stood clear, see G30; 5.14 right the second time (seq 970698: turned 30 degrees, lifted 93.75 cm, the turn the same to the last figure; picture `1798125217.png`), the first see G29; 5.10 to 5.13 right: deck on anchor 7, waits until tied, then the oak grows to full size with it (picture `1798124711.png`); 5.9 see G28; 5.8 right: the top (73 kg) lies 5 m off and never sprouts, picture `1798124220.png`; the stump "lives no more", rightly, as the 34 cm stroke of 5.7 had cut it from its root (0.1 kg left in the ground, the stump 8.1 kg loose). The same cut on an oak nobody dug at gives a living "oak stump" (replay). 5.7 itself not done as a tiny, see D15 and G26; 5.6 fails: G24; 5.1 to 5.3 right by the `TRIAL` lines (puddle: mature oak at 2.1 s; dry: acorn; stone: stopped at 3.2 s) |
| 6 | done 2026-12-25; 6.1 right (hill refused three times, "would bury Garden Bench", then placed farther off, seq 8003 to 8745); 6.2 right: grown to a person at the lake twice (seq 19397, 25664), free to walk off, never shut in, but see G34 for the overhang; 6.3 right: lake at 0.25x (seq 27781, water 40 cm deep), the pillar (2540 kg) on the bed, the log (75 kg) floats, goes down about 20 cm under the person each time they stand on it and comes up again when they step off (three times, seq 28402 to 29344); beside it G35; 6.4 to 6.6 right (soil block seq 53507, hole seq 56517 and 57263); 6.7 fits, but see G36 and G37; 6.8 right: door placed (seq 61750), opens and shuts, but see G38. 6.9 right, both messages seen, see D19; 6.10 fails: G39. 6.11 does as it was made to (frame grown, notch kept), but the user does not want it: G40; 6.12 left out, fails by G39. 6.13 done otherwise: the 27 strokes were not undone; the tester cut their way through the door and dug a room behind it in the workshop (seq 114042 to 114904), said nothing against it; walking in through a working door, and the door opening outwards, not tried. 6.14 right: signs flat on the garden wall (seq 120586, 122250, 129554; 128076 is a double), but see G41. 6.15 right: five undone and made again in the same steps (seq 136902 to 137682); the save is what the recording gives when replayed, and opened and saved again it is the same to the letter (door with 26 cuts, 21 strokes, three signs with the double one, lakes, log, pillar). Thin pale edges on the right of the frame in `1798219644.png` are the stones round it, most of them inside the soil: looks only |
| 7 | done 2026-12-25; 7.1 nothing reported against it; 7.2 right at 0.71, 0.78 and 0.86 m, but leaves stay in the air: G7, and those of the felled crown stick out stiffly: G44; fails at 0.47: G42 and G43; 7.3 right (the stump "stopped: unsupported attachment", picture `1798222144.png`); 7.4 right: the trunk carried 4.5 m off (seq 54319), `0` at the stump (seq 55004), a sprouting stump within 0.1 s, the trunk stayed dead (replay); 7.5 right: laid back beside the stump (seq 56950), then `F9` began the trial again and the window went on, but see G46; 7.6 right (`7b.jsonl`, seq 3365: "Saw cannot cut stone — switch to Pickaxe"); 7.7 right: two pieces each time, neither shines, nothing doubled, but see G47 and D21; 7.8 done several times with undo between (seq 21140 to 23575): the second time the oak came to rest on stump, ground and bench (seq 21793), nothing reported against it; 7.9 right by the recording: stood on stump and log as a person (seq 29600 to 30400) and as a tiny (30000, 30600 to 31600), never fell through; 7.10 sawn into many pieces, see G48; pieces stacked (`7b.jsonl`, seq 42313: 39 on 35); 7.11 right: small pieces pulled from the hanging log and it fell (35968 to 35984), log pulled away and the piece on it fell (47396); 7.12 eight times `Ctrl+Z`, right (48217 to 48396), no `Ctrl+Y` in the recording: not tried here, was right at 6.15; 7.13 right: all 20 things where the replayed recording has them, and the same after the restart (`7b-2.jsonl`) |
| 8 | done 2026-12-25; 8.1 right with hashes (the tester's terminal), see G49, G50 and D22; the commands of 8.11 up to `review` tried beforehand outside the window: right; 8.2 right (`1798224432.png`); 8.3 right: upgraded (`8.jsonl`, seq 6074), a weeping willow in dry ground about 3 s later; 8.4 right: paused, let go on, paused again (seq 7161, 7697, 8470, `1798224527.png`), see D23; 8.5 the willow taken away (seq 9905), nothing reported left behind; 8.6 not in the recording (a refusal leaves no line), nothing reported against it; 8.7 the oak stands on the water: G51; 8.8 right (seq 13763); 8.9 fails by G51, upgraded with the notch kept (seq 15311), no bough; right with the oak in the water (replay), and by hand in `target/hand/8b-oak.plateau` (`8d.jsonl`, seq 1200: the bough came "a second or two" after `Enter`, no fault: the module waits 60 ticks, the work itself is 0.1 s for the upgrade and 0.03 s for the bough in the replay); 8.10 the old oak came back with `Ctrl+Z` (seq 33355), making it anew not tried; 8.11 right by the tester's terminal (2 tests kept, "Oak Tree -> Red Oak", published as `0b214d4dc4ae`); 8.12 `my-oak` is offered first (`1798225488.png`), see G52; no upgrade in the recording by seq 23490; 8.13 fails: G53; 8.14 became Nimble Tiny (seq 18774), what `Shift+L` said is not in the picture, yourself again at seq 25068; 8.13 then the Red Oak found and placed by `Tab` (seq 31887); the tester says ok. Not in any recording: `Enter` for the Red Oak in 8.12, and `Ctrl+Y` of an upgrade (8.10; right in the replay of 8.9). `made/elements/my-oak` still there |
| 9 | done 2026-12-26; 9.1, 9.2 and 9.5 right (`9.jsonl`, seq 5696; `1798274377.png`): 48 steps, laid exactly on the site's own origin and turn (-246.0, 56.04, 724.0; 1), 0 of 48 done, the nine steps of the stairs at no cost; 9.3 seen by its outcome only; the lines of the estimate (9.4) not pictured; 9.6 and 9.7 right (seq 11078 to 13314, nine steps found, then built); 9.8 right as far as it went, see G55; 9.9 right (saved at 13 edits, closed, `9-2.jsonl` went on at `lintel`); see also G54; 9.10 right (48 of 48, seq 15732, the last 13 with `Enter`); 9.11 right from near (`1798275242.png`, `1798275301.png`), from afar see G57; 9.12 right (door opened, in the room at seq 16652); 9.13 sat on the bench, light leaks not yet reported; 9.14 lamps moved and three niches dug (seq 20746 to 23582), see G56; 9.15 right: saved at 10:00 with 66 strokes and 7 things, all there after the restart (`9-3.jsonl`), the lamp of G56 still in the rock; 9.16 to 9.18 tried beforehand without a window up to the keeping of the design: right, but by hand see G60 (`9b.jsonl`); kept again from its foot all is right: outline on the lawn (`1798276421.png`), first block with `Enter`, the rest with `F3` (seq 17681 to 18473, `1798276444.png`), a second project given up after one block, which stays (seq 20907, `1798276500.png`); 9.19 left out: building by hand is no longer the way (I2); 9.13 no light leaks reported |
| 10 | done 2026-12-26; after the last restart bea placed a car and ann saw it (both windows: 12 elements) (`10.jsonl`); 10.1 right (pictures `1798276950.png`, `1798276954.png`); 10.2 right (seq 7142, 8.50 m); 10.3 right: digging and placing refused inside (seq 9256 to 10648), placed outside (11089), the oak refused to be felled into the plot (14972, 15974) and felled the other way (16220), see G62; 10.4 right: allowed (17975), bea dug (18464), taken back (19581), refused (19720); 10.5 right: locked (21255), let go and carried by bea (22068), locked again, `G` and `K` refused (22774, 23129); 10.6 see G61 and D29; bea left (27937), ann felled a log and a willow and dug (29441, 30077, 30773), see G64; bea could not come in again: 10.7 fails by G63; 10.8 the server stopped and kept the world, ann's window waited as it should (`1798277737.png`), see G65; ann back in the restarted world (`10b.jsonl`), all there but the plot: G66; bea in too (seq 1669), so 10.7 right after a restart; 10.6 right with a lamp: lit at tick 62652, out at 62952, 300 ticks, in both windows at once by the tester; 10.8 right the second time (`10c.jsonl`): both windows came back by themselves in the same world at the same tick, 65565, see G67; 10.9 no window ever said its copy came apart (none of the terminals shown) |

### Second round (`docs/HAND_TEST_FIXES.html`, step numbers of that list)

| Session | State |
|---|---|
| 1 | done 2026-12-29 (`fix1.jsonl`, `fix1-2.jsonl`); 1.1 right by the tester, no pebble hangs in the air, dug on the bank of the pond instead of the lawn, but see G102; 1.2 right (stone bare 78 cm down after two strokes, then refused ten times with the words why); 1.3 right by the recording (two strokes back, two again, seq 4833 to 5389; whether the hand was empty is not recorded); 1.4 right (`1798479610.png`, seq 20830: the hole is 2.8 m wide for a ball of 2.55 m, the soft edge added; the log whole, still borne by the lawn); 1.5 right (what was read of the log is in the same picture); 1.6 right by pictures from sessions 10 and 12 (`1798559223.png`: "yaw 345 deg", no empty box, and the lines easy to read on their dark ground, `1798556604.png` also with the pale wall behind them); beside the steps: G69, and small ones for later: G70, G71 |
| 2 | done 2026-12-28 (`fix2.jsonl`); the tester: most fixes worked. 2.1 nothing reported; 2.2 right for the first bough, the second see G72, a stub see G75; 2.3 nothing reported; 2.4 right (`1798483212.png`: pieces on each other, none hangs); 2.5 right (seq 16499: the piece on it fell as 34 was taken); 2.6 the crown does not stand on a bough with its trunk in the air (`1798483486.png`), but see G73; 2.7 right (seq 68785: over in one, all 151 leaves and strands with the crown, a stump of 49 kg; `1798484123.png`); 2.8 right (`1798484150.png`, `1798484184.png`: the strands hang straight and lie along the ground); 2.9 right (seq 72369, 72593: the trunk aimed at is sawn each time, nothing doubled, nothing unborne); 2.10 the log lay in the ditch, not across it; 2.11 right: both halves in the ditch and the tester with them (seq 48878, `1798483780.png`), nothing left unborne; beside the steps G74. Tried again 2026-12-29 for G75 (`fix2-2.jsonl`): first only the use key or right click, which shakes the tree; then two boughs with `K`: the first right, the second see G72. G75 confirmed by replay |
| 3 | done 2026-12-29 (`fix3.jsonl`); 3.1 fails by the shirt, see G70, the hands lie on the thighs, the feet look right as far as the text on the screen lets one see; 3.2 first cut made (seq 4710), the halves slide over each other, see G90; second cut right (seq 10129, replayed with 0 differences, `target/hand/keep/r2-fix3-pieces.rs`): seat 12.7 kg and back 4.7 kg, together the 17.4 kg of the half, no sheet on either (weights by the replay, not read by hand); 3.3 right as to the feet, on the lawn with the seat 21 cm lower (`1798545272.png`), the shirt worse, see G70; 3.4 by the recording right: from between the two benches the tester sat on the new one (seq 16033) and then on the sawn half (16387), one after the other; which was aimed at is not recorded; from about 12:56 to 12:59 the left click was gone while carrying (`G` put things down): no finding, the computer's touchpad was at fault, see below the table; 3.5 right where the list aims and at seq 35768 (`1798545681.png`: it leans with the mound), but fails in a quarter of the places and turns on the same mound: level, feet in the air, see G91; 3.6 fails: of three benches on the steep mound (`1798546026.png`) one stands level as the list says, but with a foot 55 cm up (seq 55282, G91), one leans rightly near the top (56119), one is 44 cm in the hill (54908), see G92; 3.7 right, and praised by the user (seq 45392, `1798545856.png`; replayed with 0 differences, `target/hand/keep/r2-fix3-lake.rs`): the hill is cut back down to the lake at 0.25x, no ground hangs over it anywhere (8100 columns asked), and the bench on the mound goes down 5 cm with its ground and stands on all four feet again; the hovering bench of G91 falls over backwards at the same time, as it should have from the start; 3.8 right in the one place pictured as a tiny (`1798545871.png`): water, sand and grass meet without a gap |
| 4 | done 2026-12-29 (`fix4.jsonl`, replayed with 0 differences); 4.1 no water in boat and car, but pads: G71, G76; 4.2 right (`1798534291.png`); 4.3 right by the recording (the car goes from 33.6 to 31.9 and turns); 4.4 fails: G79, G80; 4.5 right with the boat (log 3 from 19.5 to 16.9), with the car see G77, G78; 4.6 right by the recording: the car gets away from the rowboat; 4.7 stops at the wood and does not sink (`1798534524.png`; "not enough space to grow" there is right, the log is over the tiny); 4.8 right (`1798534935.png`: on the wood, which goes up and down by 3 cm); 4.9 the water from below is one surface, but see G81 and G82; 4.10 right (`1798535427.png`: "now dry, last reading dry"; in the pond 20 ticks, seq 152694 to 152723, then 86 ticks in the hand: together more than the 60 it needs to soak, so it did not go on soaking); 4.11 right (`1798535622.png`, clock 97754 to 98600: against the south wall it stops, the blades stay out); 4.12 much better by the tester's word (set down with its skids on the wall it stood, and flew off again, clock 95532 to 96192), but fails by G83; 4.13 right (`1798535776.png`: the copter is in the crown at 45.3, 4.7, 35.2, its blades and arms through the leaves) |
| 5 | done 2026-12-29 (`fix5.jsonl`); 5.1 placed once without `O` in the air (seq 4311) and undone, then fitted, in the mouth of the hole and square to it (seq 6134); 5.2 right: it opens towards the tester and shuts (seq 10021 to 10397), but through them, see G85; looks see G84; 5.3 right (`1798536406.png`, `1798536438.png`; two cuts, seq 15091 and 15208, then opened and shut, 15963 and 16243): the notch swings with the leaf and is there when it is shut, planks, straps and knob stay; 5.4 right as to the digging (`1798536465.png`; seq 17532, 17626, 19331, 19428, replayed with 0 differences, `target/hand/keep/r2-fix5-door.rs`): the soil goes, the door's place, shape and cuts are the same to the last figure, the shovel refuses the wood (19229); it opens and shuts after the digging too (the user; seq 97697 and 97789); 5.5 right for a new sign (seq 58016: hung on the wall, upright, its back to it), but never again once taken down, see G86; 5.6 right by the user: the head hangs straight down when the lantern is tilted; 5.7 right (`1798537321.png`; seq 70062: "no room for Post Lantern there: 94.0 cm high, it needs 1.08 m", red, still in the hand); 5.8 right as to the room: laid flat it goes in and stays (seq 70732), but its head is in the stone, see G87; 5.9 right for the lower piece (`1798537472.png`; cut seq 77531, the upper piece fell beside it): "Brass work lamp is a powered base now: it can no longer be used"; the words at the upper piece and at the lawn are not in a picture; in a lamp cut the same way the engine says "this piece of Brass work lamp does nothing by itself" and "there is nothing here to use" (a test of its own); 5.10: the lake lies on free lawn at 41.2, 46.4 with nothing hanging over it (seq 84677, `1798537592.png`); near the block it is refused (`1798537778.png`): "the ground about it rises too steeply: its banks would not reach the grass"; lakes beside lakes: G89; 5.11 right: "scale 0.67x, as large as it may be" (`1798537621.png`; the exact figure is each tree's own), placed at its largest, 0.65x, on free lawn (seq 89125) and still standing 10 s later in the replay, 4 m tall; first offered at 0.25x, the wheel's setting from the lake; four more at 0.39x, one of them in the block, see G88 |
| 6 | done 2026-12-29 (`fix6.jsonl`, read, not replayed); 6.1 right by the recording: grown in the open gap the tester ends on top of the block (feet at 1.7 m), beside the lidded block on the lawn; 6.2 right (`1798546299.png`: under the lid "not enough space to grow to normal size", still tiny); beside the steps G93 |
| 7 | done 2026-12-29 (`fix7.jsonl`, replayed with 0 differences, `target/hand/keep/r2-fix7.rs`; the user: completed, nothing reported against it); 7.1 right (`1798546989.png`: the water lies about 15 cm below the lawn, earth showing at its edge); 7.2 right by the recording (begun again with `F9` four times in all, the clock from 0, then at 1x); 7.3 right (`1798547017.png`: grown to 3.7 m with the tester under its crown; the first time they stood in its way, as the list foresees); 7.4 right (`1798547100.png`; stone away, back and away again, seq 12953 to 13436, the puddle full); 7.5 right (seq 14622, `1798547121.png`); 7.6 right (`1798547154.png`: the water 10 cm below the ground beside it, nowhere above the lawn), a small one beside it: G94; 7.7 right: "growth needs a rooted body" does not come (`1798547187.png`), other words that say as little do: G95; 7.8 and 7.9 right by the recording and the replay, no picture: the deck sits exactly on the end of the branch, turned by 30 degrees (`R` twice), and is still there 10 s later |
| 8 | done 2026-12-29 (`fix8.jsonl`, replayed with 0 differences, `target/hand/keep/r2-fix8.rs`); 8.1 right by the recording: the first time the tester went round the rope 16 mm off, out of its reach of 10 mm, the second time they were drawn to it from 12 mm and climbed onto the deck (at the top 2 cm down again once, never off it); 8.2 right by the recording: deck, rope and house rise together by 93.75 cm; 8.3 right by the recording: as a tiny up the trunk from the ground, 17 cm at a stretch, and down again; 8.4 the oak falls over with all on it, rope and house on the lawn, but the deck see G96. The puddle that stands over the lawn with a sheer side in `1798547535.png` is the prepared world's, a square of level water set on sloping ground, not the game's |
| 9 | done 2026-12-29 (`fix9.jsonl` and `fix9b.jsonl`, replayed with 0 differences, `target/hand/keep/r2-fix9.rs`; the user: done, looks good); 9.1 right by the recording: no step is built in the 22 s as a tiny (clock 2602 to 3901; the words on the screen are not recorded); 9.2 right: `wall-left` follows 1.5 s after the tester is a person again; 9.3 right: stopped after 18 of 48 steps, grown twice in the gap (seq 6948 and 7894), both times to 1.70 m, set on the stair beside it (up 40 and 60 cm) and clear of stone and hill; the way up may pass through the edge of a stair, as sizes on the way do not decide (G54); 9.4 walked backwards from 17.6 m to about 89 m off with the house in view, and back to the door; the tester: it looks good, but for two black spots at the foot of the walls, see G97; beside the steps: through the door, onto the roof, as a tiny down the chimney into the hearth, and grown there onto the bench, clear; a daisy drawn far too large under the feet, see G98 (and G99) |
| 10 | done 2026-12-29 (`fix10.jsonl`, read, not replayed); 10.1 right (three blocks in one row, `1798556176.png`); 10.2 the first time right (the same picture: "kept as local-1, 3 steps"), the second time not known: the tester is not sure what was said, but nothing was kept twice; 10.3 fails: the `local-1` of the first round was built, see G100; done again with the new one it is right (`1798556604.png`, seq 35917 to 36200: three blocks of 58 cm in a row as they were set, their feet 6 to 8 cm in the lawn, none there already); begun a third time (seq 90124) for the rest: 10.4 right (`1798557565.png`: a block 30 cm off does not count, seq 91650; one 11 cm off neither, `1798557612.png`, seq 93830; the words see G101); 10.5 right (`1798557647.png`: 5 cm off to the side and 5 along, "it is there already, and counts", seq 95805 and 96544); 10.6 right (`1798557674.png`: `put-3` built by itself, seq 97183, finished) |
| 11 | done 2026-12-29 (`r1.jsonl`, replayed with 0 differences, `target/hand/keep/r2-fix11.rs`; no picture); 11.1 right by the replay: the crown lies on the sand, 72 degrees from upright, the stump stands, the trunk floats in the sea 35 m off, where the recording carries it (it lies 60 cm thick, some 3 to 5 cm out of the water at its top); nothing is unborne and nothing would fall further; 11.2 right: 1.02 m/s walking and 2.68 running, just what the Strong Person's own numbers say (G20 was 5.8 cm/s); beside the steps the tester carried the crown (325 kg) and half of the bench elsewhere, both came to lie |
| 12 | done 2026-12-29 (`fix12.jsonl`, replayed with 0 differences, `target/hand/keep/r2-fix12.rs`); 12.1 right (run without the tester: none refused, none asks for a hash, seven times "passes test", none both new and kept); 12.2 right (`1798558435.png`: "in a puddle: in 2 pieces, one is a willow stump", never "gone"; the tree fell away from the tester, its sawn end on the stump, its crown on the ground), the reason given see G95; 12.3 right (`1798558571.png`, seq 8912: it lies on the ground from 25 cm beside the water on, its sawn end some 20 cm out over the puddle's edge, none of it in the water or held by it); 12.4 right by the recording (`fix12b.jsonl`, seq 2272, `target/hand/keep/r2-fix12b.rs`: the oak at 0.58x planted on the floor under the water; no picture of the ghost itself); 12.5 right (`1798558676.png`, `1798558705.png`: "it passes all 5 of its tests", then "an oak with a new bough" at 53.2 s); 12.6 right (`1798559153.png`: "looks different: its colours", in a green frame, the top ball rust-brown before `Enter`; the list's own `sed` line colours that one ball only, not the whole crown); 12.7 right (`1798559223.png`: "PLACE: Red Oak" first of 6; upgraded at seq 5370 of `fix12c.jsonl`); 12.8 done by the tester, and both `my-oak` entries taken out of the Gallery (`target/hand/keep/r2-my-oak/`) |
| 13 | done 2026-12-30 (`target/hand/keep/r2-fix13.plateau`, `r2-fix13-after-restart.jsonl`; what came before the restart is not recorded, see G103); 13.1 right (`1798617123.png`: "Sleeping acorn"); 13.2 right, with bea's plot instead of ann's (the same picture and `1798617125.png`: "your plot, for good", and ann reads that only bea builds there); 13.3 right (`1798617305.png`: ann had dug twice, bea came in and stood at 32.790, 47.338 as before); 13.4 in part: both windows came back by themselves, and what ann did meanwhile (soil added, seq 2) and all four holes are there; but the server was gone for about 12 s, not for over a minute, and from bea nothing done meanwhile arrived, so done again: gone for about 3 minutes (09:00:15 to 09:03:32), both windows came back by themselves, all of the 5 changes by ann and the 4 holes by bea are there (`r2-fix13-second-restart.jsonl`), three undos by bea took back only what bea had done, and both windows show the same 14 changes (`1798617846.png`, `1798617852.png`), but see G104; 13.5 right (both to the millimetre where they were, ann only 20 cm higher on the soil that ann added; the fence is there, `1798617482.png`, `1798617484.png`) |

Not the game's, 2026-12-29: the left click was gone during session 3. The game takes `G` and the left click for the same thing while one carries (`carry_input`, `play/src/main.rs`), and
no click came in. The touchpad's left button was stuck: the system took it for held down with no finger on it, so no new press counted, until its driver was started anew at 12:59:26 (found in another
session). It still worked in the game at the `Place` of seq 15235, about half a minute before the first `Grab`. Should it come back with the touchpad in order, it is to be looked into again.
