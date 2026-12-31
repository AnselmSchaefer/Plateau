# Things by different people that work together

Milestone I5 of the [island plan](../ISLAND_PLAN.md). A hand holds a shovel its author never thought of. A
wheel by one author turns a saw by another, which cuts whatever wood lies on it. Fire burns what is of
wood, water puts it out, and a flower seeds itself as far as the world lets it. None of it asks whose
module anything is: a thing says what it is (`gear`, its materials, its life), and the engine does the rest.

What is here was built anew from `main` after I4, without the earlier trial of I5.

## Try it

```bash
cargo run --release -p plateau-play -- areas/modules/garden.wasm --save target/works.plateau
```

`P` places a thing (`/` finds it by name), `G` picks it up.

| Try | How |
|---|---|
| Dig with a shovel | Place `shovel`, begin a design that digs (`F2`), pick the shovel up. Hold the left button at what the step digs. Elsewhere it digs nothing, and says so. |
| Take its blade off | With the shovel in hand and aimed at nothing, `Shift+G`. Aim at a blade and `Shift+G` puts it in. |
| Saw a tree | Place `saw`, pick it up, hold the left button at the wood. `K` still chops. |
| Take a car's engine out | Place `motor-car`. `Shift+G` at its engine lifts it alone. Set it down, or `Shift+G` at the car puts it back. Without it the car rolls and does not drive. |
| Fuel it | `Shift+K` at the engine puts in 5 kg of wood. The corner says how much is left while you sit in it. |
| Let a stream saw | Place `river`, hang `water-wheel` in it, stand `saw-bench` at the end of its shaft, lay a `log` on the bed. Lift the wheel out and the saw stands. |
| Set fire, put it out | Place `torch`, hold it to a log for some seconds. Dip `pail` in water by a stroke at it, then a stroke at the fire. |
| Watch a flower seed itself | Place two `foxglove` beside one another, in the open. The second number it is given is how long it is between its wakes. |
| Be paid in timber | In a world whose save says `economy on`, in world mode (`U`): `Shift+K` puts a loose thing into the pack, and a house takes it from there. |

## The rules

**One body.** What is fitted in a socket, tied by a mount or built in goes along with what it is fastened
to: carried, set down, driven, cut free and weighed as one. There is one rule for it, not one for each
way of fastening ([fitted.rs](../engine/src/live/fitted.rs), [hands.rs](../engine/src/live/hands.rs)).

**A stroke is work.** It takes its edge's time, wears the edge as the hardness of what it meets, and wears
the handle too. On the ground it is labour at the step of its holder's own design, and when that is all
done the step is ([tools.rs](../engine/src/live/tools.rs)). No tool digs freely.

**A socket's parts have no other motor.** What an engine drives stands when the engine is out, empty or
too weak. An engine turns a quarter of what it burns into work; a kilogram of wood holds 16 MJ. A wheel
gives what the fall of its water gives it ([works.rs](../engine/src/live/works.rs)).

**Nothing is lost uncounted.** A log sawn up weighs what its pieces and the dust weigh. Burnt wood is off the
weight of what burns. Taken out, an engine takes its mass and its fuel along, once.

**Fire** is a stand-in ([parked](#fire-parked)). It heats what it touches until that catches, sooner the thinner it is and never while it is wet; it
goes out in water. It keeps who lit it, and harms nothing they might not take away themselves: not
another's, not what is locked, not across a border ([fire.rs](../engine/src/live/fire.rs)).

**Young** cost their parent's store, so one plant never leaves more than it was stocked with. They are born
on the ground, with room, where their parent's owner might plant them now, and while the tile holds fewer
than its limit. A refusal gives back what it took. Of two after one place the one that asked first has it,
then the one with the lower number, the same everywhere ([births.rs](../engine/src/live/births.rs)). In a
shared world none are born until its rule book says how many.

**Building is paid for** where a world counts material: 75 kg of wood is a unit of timber, 500 kg of stone one
of stone, out of the owner's pack and into the house. What is dug is its digger's; what they cannot carry
of it lies where it was dug, and weighs nothing on them.

**What cannot be undone**: what goes by itself (saws, fires, births), fuel put in, fire set and put out.
`Z` passes over them. It refuses to give back what the pack no longer holds.

## What a wake is told

| Fact | Unit | From | How often |
|---|---|---|---|
| `Season` | share of the year, 0 to 1 | the world's clock and the rule book's `year` | at the wake alone |
| `Light` | share of open sky, 0 to 1 | nine rays through what stands about it, up to 24 m | at the wake alone |
| `Warmth` | degrees | the season, how high it is, fires within 8 m | at the wake alone |
| `Damp` | 0 to 1 | how near water is, within 4 m | at the wake alone |
| `Kin` | how many | living things of the same module within 8 m | at the wake alone |

None of it is saved or logged: a replay has the same clock, land and things, and reads the same.

## The rule book

One line each in a save, all optional.

| Line | What it does | Without it |
|---|---|---|
| `births 12` | how many of what brings up young a tile holds before no more are born; `births 0` for none | 64 alone, 0 in a shared world |
| `year 3600` | how many seconds of play a year is | 14,400 (four hours) |
| `economy on` | material is counted in world mode | nothing is counted |

## Where each exit test is shown

| The plan asks | Shown by |
|---|---|
| A held, worn shovel upgraded to a handle and a blade that wear apart; the same hand through a reload; no digging without the blade; one dug again; the same from the log | `a_shovel_by_three_authors_is_upgraded_in_the_hand_and_digs_by_a_design` in [held_tools.rs](../engine/tests/held_tools.rs) |
| A character works a tool neither knew of | `whoever_has_a_hand_for_its_grip_saws_with_a_saw_they_never_heard_of`, the same file |
| An engine out, another's in, mass and fuel once, a wrong one refused | `an_engine_is_taken_out_of_a_car_and_another_authors_put_in` in [assemblies.rs](../engine/tests/assemblies.rs) |
| Bodies stuck in things, carved vehicles | `the_quadcopter_comes_out_of_the_ledge` and `a_carved_car_keeps_a_rowboat_out` in [machines.rs](../engine/tests/machines.rs) |
| A dry and a wet log at the same flame | `a_flame_sets_a_dry_log_on_fire_and_not_one_in_the_water` in [fire.rs](../engine/tests/fire.rs) |
| A border stops damage | `a_fire_does_no_harm_across_a_border_nor_to_what_is_anothers`, the same file |
| A border stops births | `nothing_is_born_in_a_shared_world_that_does_not_ask_for_it_nor_across_a_border` in [families.rs](../engine/tests/families.rs) |
| Two seeds after one place, the same winner on every replica and for a late joiner | `two_families_after_the_last_place_have_the_same_winner_everywhere`, the same file |
| Every generation seeds the next; cut and reloaded at the limit | `each_generation_seeds_the_next_and_no_more_come_than_were_stocked` and `a_full_tile_takes_no_more_until_there_is_room_and_a_save_goes_on_from_there`, the same file |
| A log on a cart, a wheel that drives a saw, an unusual log, no power, waste counted | `a_stream_saws_a_log_up_and_all_of_it_is_accounted_for` and `anything_of_wood_is_sawn_and_nothing_of_stone_and_only_while_something_turns_the_saw` in [works.rs](../engine/tests/works.rs) |
| The house by shovel, both modes compared, out of timber, supplied and finished | `a_house_is_dug_with_a_shovel_and_finished_with_timber_a_stream_sawed` in [homestead.rs](../engine/tests/homestead.rs) |

The house in numbers: 1,960 ticks of work, six timber and seven stone in either mode. In workshop mode it takes
none of it. In world mode the passage alone took a dozen strokes of the shovel, and the door waited for three
units of timber, which logs sawn by the stream made up.

## Fire: parked

The user looked at the burning log on 2026-12-31 and it is not what was meant: *the fire should consume the
wood, so it is a trait*, and, *it relates to the interaction of a material (like wood) with a flame, which
could come from a different origin and "infects" the wood*. It is to be worked out in a session of its own.

What is there now: a burning thing loses weight in the numbers alone. It keeps its whole shape, flames are
drawn on top of it, and at the end it is gone at once. The rules of what is wet, whose a thing is and where a
border stops a fire are tested and can be kept.

A proposal that takes fire as the first of the *properties that come later* is in
[EVOLVING_PROPERTIES.md](EVOLVING_PROPERTIES.md). To be decided there:

- What a trait is, and who has it: the material, the thing made of it, the flame, or both sides.
- Where a flame comes from (a torch, a hearth, an engine, lightning) and how it passes on, the same way from
  each. Whether an engine's fuel is the same rule.
- How the wood is eaten: from where the flame touches it, with what is left charred and what loses its hold
  falling, at a cost bounded by what is burning and not by the size of the thing.
- Whether other pairs of materials follow the same rule: water and earth, rot and wood.

## Limits

- **The authors are ours.** The different creators of the plan are different files of one session, held
  apart by using the guides and the contract only. Nobody outside has made any of it yet.
- **By hand it is untried.** The tests are scripts. What it is like at a keyboard is for the
  [hand test](HAND_TEST_I5.pdf).
- The house of the demonstration is the small one of the garden, not the hillside house of seed 1.
- Nothing that lives dies of itself, in the cold or of age. A drought, a disease or a frost has nothing
  to act with.
- There is no night. `Light` is how open a place is.
- An engine is fuelled with wood only.
- A thing set down by hand is made of nothing, in every world. Only what a design builds, what is added to
  the ground and what is burnt are paid for.
