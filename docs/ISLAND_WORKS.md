# What things do with each other

I5 of the [island plan](../ISLAND_PLAN.md). A tool in a hand, an engine in a car, a fire by a log, a wheel in
a stream, a flower among flowers: each was made by someone who knew nothing of the other. What each **says of
itself** is data in its module (`workings`, and a character's `hands`). What comes of the two together is the
engine's, measured in the world.

## Try it

In the window, in a world of your own (`cargo run --release -p plateau-play -- areas/modules/garden.wasm`):

| To | Do |
|---|---|
| have hands | play as **Digger** (`J` until it says so), or any character that has some |
| hold a tool | aim at it, `Shift+G`. Again, aiming at nothing with a grip, puts it down |
| use it | the left button, as long as it is held down. The `HAND` line says what is in the hand and how worn |
| take a part off, or fit one | `Shift+F` on it; carrying the part (`G`), `Shift+F` on what it goes on |
| fill a tank | `Shift+F` on it with wood in the pack |
| join two shafts | `3` on one, `3` on the other. `Shift+3` parts them |
| read a thing | `Shift+I`: wear, tank, heat, damp, what a mill cut and wasted, what a plant found and why its seed came to nothing |
| pause a whole family | `Alt+Shift+0` on one of it |

Things to place (`P`): *Iron shovel*, a shaft and a blade apart, a pick, a hand saw, a torch, a campfire, a
roadster, its chassis with a petrol, a steam and an outboard engine beside it, an excavator, a water wheel, a
saw bench, a wildflower and a clover. The sources are in [elements/](../elements), each a page long.

## Hands and tools

`Hold { id, hand, grip }` writes a relation, `holds`, from a player to a thing. The world lets it be if the
grip is no thicker than the hand opens, the thing no heavier than the hand holds, both in reach, and it might
be picked up at all. One hand holds one thing, and one thing is in one hand. Held, a thing is where the palm
is, touches nothing and falls when it is let go or its holder leaves.

`Use { id, stroke, aim }` is one stroke. The engine casts it from the tool's working end the way the player
aims. A dig is an ordinary terrain edit, a cut an ordinary cut: the same checks of material, size, plots and
owners, undone as one with its wear. A refused stroke costs nothing. The next must wait as long as the tool
says, wherever the tool goes meanwhile and whoever holds it.

- What wears is a part. A worn blade digs no more, and the shovel is held and carried as before.
- A part comes off by itself (`Unfit`) if its author made it a thing of its own. Its wear goes with it.
- An upgrade may take a tool **apart**: `Upgrade` with `parted` gives one shovel its later version, a shaft,
  and puts the blade on it, with the wear it had. The hand keeps its hold.

In a world with `real-tools 1` the belt's own shovel, pick and saw do nothing: only what is held, or a
machine someone sits in. The spoil a pack cannot carry is left out of it.

## Assemblies

A thing with a **plug** goes in a **socket** that names the same word, at the same scale, if it is no heavier
than the socket bears (`Fit`, relation `fitted_to`). It is then part of what it is on: it goes where that
goes, weighs on it, and its motor drives the parts the socket names, from its own tank. Taken out it is itself
again, with the fuel it had. Weight and fuel are each kept once, by the thing they are of. A swap that does not
fit is refused before anything is touched.

## Fire

Every half second (`Action::Toil`, logged only while there is something to do), each source of heat warms
what is near it, by how near it is and how much of it there is.

1. A thing in water takes no heat, and one burning goes out.
2. Its damp goes first: 2.26 MJ a kilogram of water. Nothing damper than three tenths burns.
3. It takes fire at what its module says, or 250 degrees if it is of wood, leaf or moss.
4. It burns 0.03 kg a second for each square metre of it, and gives a third of that heat to what is near.
5. Its weight goes as it burns. What does not burn is left. A living thing is dead when a quarter has.

Fire goes only where the fire's owner might have cut. It stops at the line of another's plot, tile or lock,
until its owner lets them. `fire 0` in the rule book: nothing burns. Burning is the clock's and no one's to
undo.

A dry log a metre from the campfire takes fire after about three quarters of a minute. The one lying in water a
metre the other way never does.

## What the place is like

| Input | Unit | From | Asked |
|---|---|---|---|
| season | 0 to 1 of a year | the clock, over the rule book's `year` (48 minutes) | when a life wakes |
| warmth | degrees | the season, 12 ± 12, less 6.5 a kilometre up | when a life wakes, and each half second by what is warm |
| light | 0 to 1 | the season's sun, by how many of five rays to the sky are clear for 12 m | when a life wakes |
| moisture | 0 to 1 | water within 4 m in the ground, or the season's rain | when a life wakes |
| kin | a count | living things within 8 m in a form of the same name, at most 64 | when a life wakes |
| heat | joules | everything burning or lit within its reach, at most 32 sources | every half second |
| running water | watts | how far its surface falls across the wheel, and how much of the blades is in it | every half second while a shaft is coupled |

**Nothing of the first five is kept in a save or a log.** Each is worked out from the clock, the ground and what
stands there, in the engine's own maths, so a replay finds the same. The heat, damp and burning of a thing are
kept with it (`thing` lines), as are its tank and its wear.

There is no wind-blown pollen and no weather that differs from day to day: rain is a matter of the season.
Decay is what an author does with season, moisture and time; the wildflower goes back into the ground when it
is spent.

## Seeding

A plant earns a reserve, a hundred a second in full light on wet ground. Its module may ask for births; the
world grants one only if

- the reserve pays for it (one refused is not paid for),
- there is dry-topped earth there and room for all it may grow to,
- its parent's owner might plant there **now**: the rule book, plots, routes, locks and quotas,
- it stands within the family's spread of the family's **first**,
- the family, the tile and the share of the tile that may be wild are not full (`family 24`, `grove 48`,
  `grove-room 50`).

A cut, a sale or a move frees no place but its own. In a world several play in, nothing seeds unless the rule
book says `seeding 1`. Births come in the order of the wakes that ask, so two families after the last place come
to the same end on every machine.

## A mill

A wheel gives what running water gives it. A shaft carries that to what it is coupled to. The saw bench keeps
the work until there is enough for the next cut, and cuts **whatever lies in its bed** and is of wood, leaf or
moss, at the world's own cut: no name is asked. A log of two metres comes out as four lengths. The kerf is
counted, and what went in is what came out and the waste, to a hundredth. With the shaft parted it stands with
the wood half cut. In a shared world it cuts only what its owner might.

## Made by three who never met

A real model was asked three times, each time for one thing, and shown nothing but the
[guide](../make/ELEMENT_GUIDE.md) and the contract it quotes: a birch to be sawn for timber, a low wagon to push
timber on, and a saw that cuts wood into 40 cm billets by a shaft. None was told of the others.

| Made | Rounds | Its writer's time | At the API's prices | Repairs |
|---|---|---|---|---|
| [birch](../made/elements/birch) | 2 | 75 s | $1.60 | none |
| [timber-wagon](../made/elements/timber-wagon) | 2 | 83 s | $0.27 | none |
| [billet-saw](../made/elements/billet-saw) | 2 | 59 s | $0.21 | none |

They ran on the subscription; the prices are what the API would ask, not what was charged. The first round
is the brief and the tests to pass, the second the element. Words, answers and tests lie beside each.

`what_three_made_apart_works_together` in [`mill.rs`](../engine/tests/mill.rs) puts them in one world, with a
river and a water wheel of a fourth's. The birch is sawn through at 2.1 m and at 0.4 m. The 1.7 m between, 62 kg
of it, is laid on the wagon, held there by its weight alone, and pushed over the grass. Laid in the saw's bed,
it is cut by the wheel. Let go after the first cut the saw stands, and coupled again it goes on: three cuts,
four billets, and the weight of them and of the waste is the weight that went in.

What the writers said cannot be done: an element is not told that its shaft turns, so a saw's blade does not
spin; what a cut wastes is counted and not left lying; a mill knows what lies in it by material and size, so
it would cut a chair as well. The same three show that it can work, not how often it would.

## A house of real things

In a world with `real-tools 1`, a design (`F2`) is built of what is there:

- **Digging** takes a tool in the hand with that many strokes left in it, or a machine of one's own within 8 m
  with that much in its tank. It takes the time those strokes take.
- **Timber and stone** are brought (`F6`): out of the pack, or a thing of one's own taken apart for what it is
  made of. A step that wants more says how much and changes nothing.
- What is done stays done. Out of timber, a house waits; fell a tree and go on.

[`worksite.rs`](../engine/tests/worksite.rs) builds the [I0 room](ISLAND_HOUSE.md#the-room-in-the-bank) both
ways. In a creative world it takes no time and nothing from the pack. In the other the shovel in Ann's hand
would dig the passage had it a hundred blades, so an excavator digs it, on more than half a megajoule of its
tank. The post takes three tonnes of stone in two goes. Three logs are too little for the door: saved there and
opened again, five steps stand and none is asked for twice. She fells an oak with the saw in her hand, brings
its trunk and a few logs, and hangs the door. The ground is the same in both worlds.

The [three-room house](ISLAND_HOUSE.md) on the seed 1 hill is built so too
([`hillside.rs`](../make/tests/hillside.rs): `the_house_is_built_of_real_things_with_a_machine_a_player_had_made`).
Its rock is broken by a [rock breaker](../made/elements/rock-breaker) a model made from two sentences (two
rounds, 78 s, no repair, $0.91 at the API's prices).

| | Creative | Survival (`real-tools 1`) |
|---|---|---|
| Steps, of which the stairs were there | 48, 9 | 48, 9 |
| World time | none | 23 minutes, 3.5 of it building and the rest digging |
| Digging | none | 15 MJ of the breaker's 30 MJ of wood |
| Stone | none | 70 t, brought as 30 pillars |
| Timber | none | 1.4 t, brought as 18 logs |

The timber runs out at the bed. Saved there and opened again, it asks for the same 225 kg, and goes on when they
are there. Last, a pick in Ann's hand goes on in the bedroom's back wall (it leaves the wooden shelf be), and
a shovel in the turf before the house.
The pillars and logs are set out by the test and taken apart where they lie: nobody hauled 70 tonnes. Of what
the breaker digs, all but a pack's worth is left lying.

## The exit tests of I5

| Asked | Shown by |
|---|---|
| A held, worn shovel given separate handle and blade wear; the hand keeps its grip through a reload; blade off: carried, no digging; blade on: one dig; compared with a replay | [`hands.rs`](../engine/tests/hands.rs): `one_held_worn_shovel_is_given_a_blade_that_comes_off` |
| Another tool in the same hand | `another_tool_works_in_the_same_hand` |
| An engine out of a car with its fuel, another in, one that does not fit refused | [`assembly.rs`](../engine/tests/assembly.rs) |
| A dry and a submerged log by the same fire | [`fire.rs`](../engine/tests/fire.rs): `a_dry_log_burns_and_a_wet_one_does_not` |
| A line stops fire, and births | `fire_stops_at_the_line_of_anothers_land`; [`grove.rs`](../engine/tests/grove.rs): `where_several_play_nothing_seeds_unless_the_rules_say_so_nor_over_anothers_line` |
| Every generation seeds the next; two families after one place; the same for one who comes late | `every_generation_seeds_the_next_within_its_bounds`, `two_families_after_the_last_place_come_to_the_same_on_every_replica`; over sockets, [`together.rs`](../net/tests/together.rs): `a_held_worn_tool_and_a_full_grove_are_the_same_for_one_who_comes_late` |
| An unusual log, no name asked; the shaft parted, it stands; every gram counted | [`mill.rs`](../engine/tests/mill.rs) |
| The Hobbit house with a held tool and a player-made machine, timber out and brought again | [`hillside.rs`](../make/tests/hillside.rs): `the_house_is_built_of_real_things_with_a_machine_a_player_had_made`; the one room, [`worksite.rs`](../engine/tests/worksite.rs) |
| Tree, cart and machine by different creators, driven by a wheel | `what_three_made_apart_works_together` |
| All of it on other machines | [`machines.rs`](../engine/tests/machines.rs): `what_things_do_with_each_other_on_every_machine` |

