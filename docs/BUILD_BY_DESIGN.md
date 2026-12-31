# How the hillside house was made, and how things are to be built

**Decided 2026-12-26:** things are built like this house, by a design of predefined steps that can be approved, reversed, adjusted and
refined. They are not dug by hand with `B`. Digging by hand stays for special cases, to be defined much later in the
development of the game.

**Who does what (user, 2026-12-26):** the AI alone drives it: it measures the site, makes a rough design, then carries it out. The player says what is
wanted, and can approve, reverse, adjust and refine. They set no stroke and write no number.

| Stage | Who | How |
|---|---|---|
| Say what is wanted, and where | player | in the window: `F2`, point, `/` and words, `Enter`; or `plateau design` |
| Measure the site | AI | the ground, its layers and what stands there are measured and given to it |
| Rough design: the main shapes, about what it costs | AI | at most 16 steps, asked for once |
| Approve it | player | sees it see-through where it is to stand, the steps listed beside it. `Enter` agrees; `/` and words say what is to be otherwise |
| Exact design, tried on a copy and mended until every check holds | AI | once the rough one is agreed to |
| Approve | player | what it takes, and every check. Single steps can be left out |
| Build all steps | the game, by the approved design | `F3`, or `--delegate all`; no AI is needed for it |
| Look at what was built, and mend it | AI | `/` and `Enter` at the building, with words or without; it sees pictures of the finished building |

This file says exactly how the house was made, taken from the records that were kept, and how to make the next one the same way. The
house was made before there was a rough design. What is left to do is said in [What is still missing](#what-is-still-missing).

- The design itself: [blueprint.json](../made/blueprints/hillside-house/blueprint.json)
- What it costs: [report.md](../made/blueprints/hillside-house/report.md)
- Every question and answer: [rounds/](../made/blueprints/hillside-house/rounds/), summed up in [log.md](../made/blueprints/hillside-house/log.md)
- Rules for whoever draws a design: [BLUEPRINT_GUIDE.md](../make/BLUEPRINT_GUIDE.md)
- How the engine does it, and the trial: [ISLAND_HOUSE.md](ISLAND_HOUSE.md)

## In short

1. **Site.** Choose the place and measure the ground there.
2. **Words.** Say in plain words what is wanted.
3. **Design.** Claude draws it roughly, and the player agrees to that. Then Claude writes the whole thing as a list of steps with exact numbers, and as checks that must hold at the end.
4. **Trial.** The game builds it on a copy of the world. What is wrong goes back in words, and the design is mended.
5. **Look.** Once it can be built, pictures of it are looked at and the design is made better.
6. **Approve.** The player sees the outline, the cost and the checks, and agrees or does not.
7. **Build.** Step by step, by the player or by the game. Each step can be undone.
8. **Make it better.** What is built is looked at, or the player says what is to be otherwise. Only what differs is built again.

Nothing in the player's world changes before 7.

## How this house was prepared

The records are of 22 and 23 December 2026. Nobody dug this house by hand. The staircase before it was set by a script
that stands for a player ("Ann"), with eight exact strokes and a lantern.

### 1. The site

A slope above the west shore of the seed 1 island. The origin of the design is the front edge of the landing, at world (-246, 56.04, 724), a
quarter turn (`--turn 1`). The world as it was is kept in `site.plateau`, so that every trial starts from the same ground.

All numbers in a design are whole millimetres from that origin, seen by someone standing before the hill:

- **+X** to the right, **+Y** up, **−Z** into the hill, **+Z** out towards you.

### 2. The staircase kept as a design

What stood there was kept as a design of its own, `hill-stairs`, so that the house could be made around it:

```bash
plateau blueprint capture --save WORLD.plateau --player ann --from X,Y,Z --to X,Y,Z --at -246,56.04,724 --turn 1 --name hill-stairs
```

`--from` and `--to` are two corners of a box about all of it. In the window, `Shift+F2` at something you built does the same.

### 3. The words

> A home in the hill for one, behind the steps I built. You come up the steps and over the landing to a round door. Behind it a short hall, and then one good room under the turf: a stone hearth with a chimney that comes out in the grass, a bed in a nook with a wooden edge, a long shelf, a bench by the fire, and a window beside the door that looks down the hill to the sea. A stone floor, and lamps enough to see by. From outside there should be only a stone front with the door and the window in it, and the chimney, and grass over all the rest. I build it myself, so no more digging than it needs.

The command, as [asked.json](../made/blueprints/hillside-house/asked.json) records what it was given (the exact line typed was not kept):

```bash
plateau design "A home in the hill for one, behind the steps I built. …" \
  --save WORLD.plateau --at -246,56.04,724 --turn 1 --around hill-stairs --player ann --name hillside-house
```

### 4. What Claude was given

The [first question](../made/blueprints/hillside-house/rounds/1-write-asked.md) had everything needed to draw exact numbers without
seeing the world:

- the words, and how tall the builder is (1700 mm);
- the height of the ground each metre, 8 m to each side, 16 m into the hill and 7 m before it;
- what the ground is made of, layer by layer: 100 mm grass, 700 mm soil, then stone;
- the nine steps of the staircase, which must stay as they are;
- the things there are to set down, with their sizes and weights;
- pictures of the site.

What it saw from that decided the house: the hill is only about 500 mm high right behind the landing, too low for a door. So a stone
front and a mound of turf come first, and the room lies 4 m further in, where there is enough earth above it.

### 5. The eleven rounds

| Round | What was wrong or seen | What changed |
|---:|---|---|
| 1 | The description was too long. | shortened |
| 2 | More than 256 m³ dug and filled. | smaller volumes |
| 3 | A check for stone at the chimney looked where there was nothing. | put right |
| 4 | **It can be built:** 38 steps, 8 checks. | |
| 5 | Pictures: a strip of earth between landing and porch, bare ends of the walls, a seam above the wall. | `porch-mouth`, two grass banks, `turf-on-wall`. One was rounded too much and was refused. |
| 6, 7 | The window and the flue ended level with the open and left a skin as thin as paper. | both cut right through: 42 steps |
| 8 | Pictures: soil still before the door, a dark hall, a plain front. | `porch-mouth` moved earlier, a niche with a lamp, a lintel: 45 steps |
| 9 | The lamps went out after 5 seconds. | lanterns instead |
| 10 | Pictures: green earth walls in the hall, a bare window. | stone lining, a window sill. A check no longer fitted. |
| 11 | **It can be built:** 48 steps, 12 checks. | |

In all 1,177 s of Claude's time. **The first draft could not be built, and the first one that could was not good yet.** The trial and the
pictures made the house.

## The 48 steps

In this order, each on what the ones before it left. In all **208.5 s of work, 19 timber and 140 stone**; the first nine cost nothing
where the stairs stand already. The materials are in whole units: 75 kg of timber, 500 kg of stone.

### A. What is there already: the stairs

Nothing of the house may touch them. They are the first step of the design, so on another hill they are built too.

| # | Step | Does | Where (mm) | Work (s) | Material |
|---:|---|---|---|---:|---|
| 1 | `hill-stairs.dig-1` | dig | box [-1100, -200, -2000] to [1100, 2400, 100] | 0 |  |
| 2 | `hill-stairs.dig-2` | dig | box [-1000, -800, 100] to [1000, 1000, 2000] | 0 |  |
| 3 | `hill-stairs.put-3` | put stone | box [-1100, -700, -2000] to [1100, 0, 0] | 0 |  |
| 4 | `hill-stairs.put-4` | put stone | box [-900, -1300, 0] to [900, -200, 400] | 0 |  |
| 5 | `hill-stairs.put-5` | put stone | box [-900, -1300, 400] to [900, -400, 800] | 0 |  |
| 6 | `hill-stairs.put-6` | put stone | box [-900, -1300, 800] to [900, -600, 1200] | 0 |  |
| 7 | `hill-stairs.put-7` | put stone | box [-700, -1300, 1200] to [700, -800, 2000] | 0 |  |
| 8 | `hill-stairs.put-8` | put stone | box [800, 0, -1900] to [1100, 450, -100] | 0 |  |
| 9 | `hill-stairs.lantern-9` | set down | lantern at [-850, 0, -300], turned -21.2° | 0 |  |

### B. Check that the hill is what the design relies on

Nothing is changed. If the rock is not there, the work stops here.

| # | Step | Does | Where (mm) | Work (s) | Material |
|---:|---|---|---|---:|---|
| 10 | `whole-hill` | check | solid at [0, 4000, -8500]; stone at [2600, 2000, -8000] | 0 |  |

### C. The front

First the ground is taken away, then stone is put in. The walls, the lintel and the sill make a face for the house.

| # | Step | Does | Where (mm) | Work (s) | Material |
|---:|---|---|---|---:|---|
| 11 | `porch-mouth` | dig | box [-1100, 0, -2300] to [1100, 1300, -1910] | 1.1 |  |
| 12 | `front-ground` | dig | box [-2000, -100, -3200] to [2000, 1300, -2000] | 6.7 |  |
| 13 | `wall-left` | put stone | box [-2000, -100, -3200] to [-1100, 2700, -2000] | 6.1 | 14 stone |
| 14 | `wall-right` | put stone | box [1100, -100, -3200] to [2000, 2700, -2000] | 6.1 | 14 stone |
| 15 | `wall-door` | put stone | box [-1100, -100, -3200] to [1100, 2700, -2500] | 8.6 | 19 stone |
| 16 | `lintel` | put stone | box [-1000, 2250, -2550] to [1000, 2450, -2350], round 40 | 0.2 | 1 stone |
| 17 | `window-sill` | put stone | box [1400, 850, -2100] to [1900, 1000, -1850], round 30 | 0.1 | 1 stone |
| 18 | `porch-floor` | put stone | box [-1100, -100, -2500] to [1100, 0, -2000] | 0.2 | 1 stone |

### D. The hill over it

The hill is too low behind the landing. Grass is heaped up first, so that there is something to dig the hall through.

| # | Step | Does | Where (mm) | Work (s) | Material |
|---:|---|---|---|---:|---|
| 19 | `mound` | put grass | box [-1800, 700, -5600] to [1800, 3000, -3200], round 600, blend 500 | 39.8 |  |
| 20 | `turf-on-wall` | put grass | box [-2000, 2700, -3400] to [2000, 2900, -2600], round 90 | 1.3 |  |
| 21 | `bank-left` | put grass | box [-3000, 0, -3600] to [-1900, 2700, -2300], round 550, blend 500 | 7.7 |  |
| 22 | `bank-right` | put grass | box [1900, 0, -3600] to [3000, 2700, -2300], round 550, blend 500 | 7.7 |  |

### E. The chimney from outside

A hole, then a block of stone in it. The flue is cut through it later.

| # | Step | Does | Where (mm) | Work (s) | Material |
|---:|---|---|---|---:|---|
| 23 | `chimney-hole` | dig | box [-2700, 3000, -7000] to [-1900, 4800, -6200] | 1.2 |  |
| 24 | `chimney-stack` | put stone | box [-2700, 3000, -7000] to [-1900, 4700, -6200] | 2.2 | 5 stone |

### F. The hall

Dug too large, filled with stone, and dug again smaller: that is how a tunnel gets a stone lining.

| # | Step | Does | Where (mm) | Work (s) | Material |
|---:|---|---|---|---:|---|
| 25 | `hall-shell` | dig | box [-850, -300, -5800] to [850, 2400, -3100], round 400 | 12.4 |  |
| 26 | `hall-lining` | put stone | box [-950, -300, -5850] to [950, 2500, -3150], round 400 | 28.7 | 64 stone |
| 27 | `hall` | dig | box [-650, -300, -5900] to [650, 2200, -2000], round 650 | 12.7 |  |
| 28 | `hall-niche` | dig | box [-1050, 900, -4400] to [-450, 1550, -3800], round 100 | 0.2 |  |

### G. The rooms and openings

The large room first, then what opens off it. The window and the flue go right through to the open air.

| # | Step | Does | Where (mm) | Work (s) | Material |
|---:|---|---|---|---:|---|
| 29 | `room` | dig | box [-2000, -100, -9000] to [2000, 2400, -5800], round 200 | 32.0 |  |
| 30 | `dome` | dig | ball at [0, 1500, -7400], radius 1300 | 9.2 |  |
| 31 | `bed-nook` | dig | box [1700, 200, -8800] to [3100, 1500, -6700], round 200 | 3.8 |  |
| 32 | `hearth-niche` | dig | box [-2600, -100, -7200] to [-1800, 1300, -6000], round 100 | 1.4 |  |
| 33 | `window` | dig | box [1450, 1000, -5900] to [1850, 1500, -1850] | 0.8 |  |
| 34 | `flue` | dig | column, foot [-2300, 1100, -6600], radius 180, 3800 tall | 0.4 |  |

### H. Floors

The rooms were dug 100 to 300 mm too deep, and the stone fills that.

| # | Step | Does | Where (mm) | Work (s) | Material |
|---:|---|---|---|---:|---|
| 35 | `room-floor` | put stone | box [-2000, -100, -9000] to [2000, 0, -5800] | 2.6 | 6 stone |
| 36 | `hall-floor` | put stone | box [-650, -300, -5800] to [650, 0, -2000] | 3.0 | 7 stone |
| 37 | `hearthstone` | put stone | box [-2600, -100, -7200] to [-1700, 200, -6000] | 0.6 | 2 stone |

### I. Built-in furniture

| # | Step | Does | Where (mm) | Work (s) | Material |
|---:|---|---|---|---:|---|
| 38 | `mantel` | put stone | box [-2100, 1300, -7300] to [-1600, 1460, -5900] | 0.2 | 1 stone |
| 39 | `bed-boards` | put wood | box [2000, 200, -8800] to [3100, 350, -6700] | 0.7 | 3 timber |
| 40 | `mattress` | put moss | box [2000, 350, -8750] to [3050, 450, -6750] | 0.4 |  |
| 41 | `bed-edge` | put wood | box [1850, 0, -8800] to [2000, 650, -6700] | 0.4 | 2 timber |
| 42 | `shelf` | put wood | box [-1700, 1300, -9100] to [1500, 1460, -8600] | 0.5 | 3 timber |

### J. Loose things

Only now, because each needs a floor or a shelf under it.

| # | Step | Does | Where (mm) | Work (s) | Material |
|---:|---|---|---|---:|---|
| 43 | `bench` | set down | bench at [-1000, 0, -6600], turned 90° | 1.5 | 1 timber |
| 44 | `hall-lantern` | set down | lantern at [-850, 900, -4100], turned 90°, scale 0.25 | 1.5 | 1 timber 1 stone |
| 45 | `mantel-lantern` | set down | lantern at [-1800, 1460, -6600], turned 90°, scale 0.3 | 1.5 | 1 timber 1 stone |
| 46 | `shelf-lantern` | set down | lantern at [1100, 1460, -8800], scale 0.3 | 1.5 | 1 timber 1 stone |
| 47 | `bed-lantern` | set down | lantern at [1600, 0, -6400], turned 90°, scale 0.45 | 1.5 | 1 timber 1 stone |

### K. The door

Last. It is measured to the opening that the steps before it made.

| # | Step | Does | Where (mm) | Work (s) | Material |
|---:|---|---|---|---:|---|
| 48 | `door` | fit | hobbit-door into the opening at [0, 1100, -3000], seen from [0, 1600, -1000] | 1.8 | 6 timber 1 stone |

### The twelve checks at the end

| Check | Must be so (mm) |
|---|---|
| one comes up the steps, through the door and to the bedside | someone 1700 mm tall walks through [0, -1000, 2500], [0, 0, -1200], [0, 0, -3000], [0, 0, -6400], [1500, 0, -7600] |
| nothing stands between the landing and the porch | open at [0, 300, -2000]; open at [-800, 300, -2000]; open at [800, 300, -2000]; open at [0, 300, -2050] |
| the hall and the room have earth over them | solid at [0, 2600, -5000]; open at [0, 2000, -5000]; solid at [0, 2700, -6200]; open at [0, 2300, -6200] |
| the hall is lined with stone | stone at [-720, 1500, -4600]; stone at [720, 1500, -4600]; stone at [0, 2300, -4600] |
| the hall lantern has its niche | open at [-850, 1500, -4100]; solid at [-850, 850, -4100] |
| the dome is open over the middle of the room | open at [0, 2700, -7400] |
| one sees out of the window | open at [1650, 1250, -3000]; open at [1650, 1250, -2000] |
| the window has a stone sill | stone at [1650, 925, -1950] |
| the chimney draws through a stone stack | open at [-2300, 2500, -6600]; open at [-2300, 4700, -6600]; stone at [-2600, 4400, -6600] |
| the bed is soft and has room over it | moss at [2600, 400, -7700]; open at [2600, 1000, -7700] |
| the floors are stone | stone at [0, -50, -7400]; stone at [0, -50, -4000]; stone at [0, -50, -2200] |
| the front is stone | stone at [1800, 2000, -2100]; stone at [-1800, 2000, -2100]; stone at [0, 2500, -2600]; stone at [0, 2350, -2450] |

One box must stay untouched: the hillside behind the room, [-2000, 3600, -10000] to [2000, 7000, -9200].

## Building the next one

From the repository root, with `plateau` as in the hand test (`target/release/plateau`):

```bash
W="--save WORLD.plateau --player NAME"
P="--at X,Y,Z --turn 0"          # the origin; 0 to 3 quarter turns

# 1. The ground, in the design's own axes
plateau blueprint survey $W $P

# 2. A rough design, about where it is to stand. Add --around REF to build around something that is there.
plateau design "what is wanted, in plain words" $W $P --name my-house
plateau design --on my-house "what is to be otherwise"          # as often as you like
plateau design --on my-house --approve                          # agreed to: it is drawn up exactly

# 3. What it comes to, with pictures. The world is not touched.
plateau blueprint preview made/blueprints/my-house $W $P --pictures target/my-house

# 4. Keep it in the Gallery
plateau gallery publish made/blueprints/my-house

# 5. Begin it and build it (or do this in the window, below)
plateau blueprint start made/blueprints/my-house $W $P --delegate all      # --without STEP,STEP leaves some out
plateau blueprint build $W --project 1 --steps 10     # again for the next ten; without --steps, all
plateau blueprint status $W --project 1

# 6. Make it better, or take it down
plateau design --project 1 $W                          # looked at as it stands, and mended
plateau design --project 1 $W "the shelf lower"        # or made otherwise in words
plateau gallery publish made/blueprints/my-house       # the better version too
plateau blueprint change made/blueprints/my-house $W --project 1          # what that takes; with --yes it is begun
plateau blueprint down $W --project 1 --from shelf     # from that step on; without --from, all of it
```

Never run these on a world that is open in the window. What is asked for in the window and what is asked for here are the same
folders in `made/blueprints/`.

In the window, `F2` shows what you are building, what you asked for, something new, the designs of the Gallery and what you built
(`Tab`: the next).

| Key | Does |
|---|---|
| `/`, words, `Enter` | asks for something new where you point, or for what is shown, or the step chosen, to be made otherwise |
| `Enter` | agrees to a rough design; tries an exact one there, and then begins it; does the next step; has a building made into its better version |
| `Up`, `Down` | choose a step, which is seen by its box |
| `Delete` | leaves the step chosen out, or in again; of a building, pressed twice, takes it down from that step on (`Shift+Delete`: all of it) |
| `R`, `O` | turn a design; put it where some of it stands already |
| `F3`, `F4` | the game builds the rest, or stops; look whether you made the next step yourself |
| `Shift+F3`, `Esc` | give the project up, and what is built stays; leave what was tried |

### The order that works

1. Check what the design relies on.
2. Take away the ground for the front, then put up the front.
3. Heap up earth where the hill is too low.
4. Dig rooms from large to small. To line one: dig it too large, fill it, dig it again.
5. Cut windows and flues at least 100 mm past the surface.
6. Floors, then built-in furniture, then loose things.
7. Doors last.
8. End with checks, one of them a walk from outside to the farthest corner.

The sizes to keep to (ways, doors, steps, the thinnest wall) are in [BLUEPRINT_GUIDE.md](../make/BLUEPRINT_GUIDE.md).

## Approve, reverse, adjust, refine

| | How | Limits |
|---|---|---|
| **Approve** | The rough design as a see-through ghost, then the exact one with the work, the materials, what is there already and every check. Single steps can be left out; a check that was only so with them is dropped, and it says so. If the site changes later, building stops until what is left is agreed to again. | A step of a design that is built within another cannot be left out alone. |
| **Reverse** | `Ctrl+Z` takes back one step at a time, `Ctrl+Y` does it again. `Delete` takes the building down from a step on, or all of it, also after the game was closed. What it cost comes back. | What was there before, or was made by hand, is not the building's and stays. |
| **Adjust, refine** | In words, at any stage: the rough design, the exact one, a single step, or the finished building. The design that stands is compared with the new one. What differs is taken down, with what rests on it, and built anew. The rest stays. | One thing is drawn up at a time. |

Nobody has to write a number. `blueprint.json` can still be changed by hand: copy its folder first and give it a new `name`, then preview
it, or have a building changed into it (`plateau blueprint change`).

## In a shared world

All of it works the same there. A design is tried on a copy of that world, by its rules, and its steps are asked of the server like
everything else one does. Two things are different:

- **What may be set down is what the server has.** A design that sets down something else says so before it is begun, and which
  step it is. Leave that out, or say what is to be there instead.
- **One's own designs come along.** `F2` brings them into the folder of that world, and what is drawn up or kept there is
  brought back, so that it is there alone as well (`play/src/workshop.rs`).

What is drawn up is drawn up on the machine of whoever asked, by their own subscription, never by the server.

## What is still missing

Nothing that was planned. The question of digging with a shovel is settled in I5: a shovel in a hand digs the steps of
one's own design, a stroke at a time, and nothing else ([ISLAND_ECOSYSTEM.md](ISLAND_ECOSYSTEM.md)).
