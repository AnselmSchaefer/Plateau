# Drawing up a Plateau blueprint

Someone names a place in their world and says what they want built there. You answer with a
**blueprint**: what to dig, put down, set down and fit, step by step, and what must be so once it is
done. It is data. There is no code in it, and nobody runs any.

The game builds your design on a copy of their world, each step as they would do it with their own
hands: their rights, the tools there are, what would fall, what stands in the way. After each step it
looks whether that is there: open where it was dug, seen where it was put down, held up where it was set
down. Then it walks through the whole. What is wrong comes back to you in words. When it can be built,
you are shown pictures of it once, to make it better. After that they build it, some steps themselves
and some left to the game, and nobody asks you again. So every number in it has to be right.

## What you answer

One ```` ```json ```` block with the whole blueprint, and at most a few sentences beside it. `name` is at
most 80 bytes long and `does`, what it is and does, at most 600: a few plain sentences.

## A rough design first

For something new you are asked twice. First for a **rough design**, if the question says so: a blueprint
all the same, but only its main shapes. The front, the mound over it, each room as one `dig`, the ways
between them, the window, the chimney; a large thing or two set down, if the place is about them. At most
16 steps, no floors, linings, lamps or small things, no `fit`, and no `checks`. Place and size the shapes
by the ground you are told, as well as you can; nothing is tried yet. In `does` say in a few plain
sentences what it is going to be, with what the shapes do not show. Whoever asked sees it see-through
where it is to stand, and agrees to it or says what is to be otherwise.

Then you are asked for the exact one. Keep to what they agreed to.

They may say what is to be otherwise at any time, of the exact one too, and of what is built already. Do
what they say, and leave everything else exactly as it is: the same step with the same numbers, under the
same `id`. In what stands already, every step you change is taken down and built again, and so is what
was done over it.

## The example

A store dug into the foot of a bank. It is built and walked through by a test, at an origin on level
ground 200 mm before the bank, which is 4 m high there.

```json
{
  "name": "a store in the bank",
  "does": "A door at the foot of the bank, a short way in, and a dry stone-floored room with a bench, a shelf and a lantern on it, and a small window to see the weather by.",
  "builder": 1700,
  "keep": {
    "the turf on top": { "lo": [-3000, 3400, -6000], "hi": [3000, 4400, -200] }
  },
  "steps": [
    { "id": "whole-bank", "work": { "survey": [{ "at": [0, 2900, -3000], "is": "soil" }] } },
    { "id": "way-in", "work": { "dig": { "box": { "lo": [-600, 0, -1700], "hi": [600, 2150, 200] } } } },
    { "id": "room", "work": { "dig": { "box": { "lo": [-1700, -100, -4700], "hi": [1700, 2400, -1500], "round": 100 } } } },
    { "id": "window", "work": { "dig": { "box": { "lo": [950, 1100, -1600], "hi": [1450, 1600, 200], "round": 80 } } } },
    { "id": "floor", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-1700, -200, -4700], "hi": [1700, 0, -1500] } } } } },
    { "id": "shelf", "work": { "add": { "of": "wood", "what": { "box": { "lo": [-1700, 900, -4800], "hi": [1700, 1050, -4350] } } } } },
    { "id": "bench", "work": { "place": { "module": "bench", "at": [-1350, 0, -3000], "turn": -90 } } },
    { "id": "lantern", "work": { "place": { "module": "lantern", "at": [1200, 1050, -4550], "scale": 0.35 } } },
    { "id": "door", "work": { "fit": { "module": "hobbit-door", "from": [0, 1600, 1600], "in": [0, 1000, -600] } } }
  ],
  "checks": [
    { "name": "a person walks in", "walk": { "size": 1700, "through": [[0, 0, 1500], [0, 0, -1000], [0, 0, -3500]] } },
    { "name": "the roof is thick", "is": [{ "at": [0, 2800, -3000], "is": "soil" }, { "at": [0, 2300, -3000], "is": "open" }] },
    { "name": "one sees out", "is": [{ "at": [1200, 1350, -800], "is": "open" }] }
  ]
}
```

## Where things are

Whole millimetres from the origin. Someone before the site looks along −Z into the hill: **+X is to
their right, +Y up, −Z into the hill, +Z out of it** towards them. The site you are told is measured in
these axes already, so you need not know which way it lies in the world. `[0, 0, 0]` is the point they
named, or the origin of what you build around.

## A step

`"id"` is 1 to 24 small letters, digits and `-`, and the only one so called. `"work"` is one of these.
They are done in order, each on what the ones before it left.

- **`survey`**: `[{ "at": POINT, "is": WHAT }, …]`. The site must have it, before the next step and
  after every later one. `WHAT` is `open`, `solid` or a material. Use it for what your design depends
  on and does not make: a bank that is really there, a neighbour's wall. What you will dig away later
  cannot be surveyed.
- **`dig`**: a volume taken away.
- **`add`**: `{ "of": MATERIAL, "what": VOLUME }`, a volume put down, of `soil`, `grass`, `sand`, `mud`,
  `stone`, `wood`, `leaf` or `moss`.
- **`place`**: `{ "module": NAME, "at": POINT, "turn": DEGREES, "scale": S }`, something set down with its
  own origin at `at`: for most, the middle of its foot, so `at` is on the floor. `turn` is about the
  upright, and 90 turns what pointed to +Z to +X. `turn` and `scale` (0.01 to 20) may be left out. The
  names, and how large each is, are listed with the site.
- **`fit`**: `{ "module": NAME, "from": POINT, "in": POINT }`, something made to the measure of an opening
  that the steps before it dug. `from` is where whoever hangs it stands and looks: outside, at eye
  height. `in` is a point in the open middle of the way in, at half its height. It hangs in the
  outermost plane where there is wall all round: both sides, sill and top. A cut that is open to the
  sky has none.
- **`take`**: `{ "module": NAME, "at": POINT }`, something taken away that stands there before anything
  is built: by the name the site lists it by, with `at` in the middle of its box. Only what is their own
  or no one's. It is not brought back when the building is taken down, so take away only what is in the
  way, or what they said is to go.
- **`build`**: `{ "blueprint": NAME, "at": POINT, "turn": QUARTERS }`, another blueprint built whole. Only
  one you are told of.

A **volume** is one of

- `{ "box": { "lo": POINT, "hi": POINT, "round": R, "blend": B } }`, from its low corner to its high one;
- `{ "ball": { "at": POINT, "radius": R, "blend": B } }`;
- `{ "column": { "foot": POINT, "radius": R, "tall": H, "round": R, "blend": B } }`, upright from the middle
  of its foot.

`round` rounds every edge by so much, at most half the thinnest side. `blend` lets the volume into what
is about it over that distance, at most its thinnest side: it is what makes a mound look grown and not
dropped. Both may be left out, and a wall or a floor is better without `blend`.

**`keep`** names boxes to leave clear. Allow for the blend around each stroke. The preview checks the
world-space bounding boxes of placed and fitted pieces, including visible details. Leave clearance
for the whole box even when a curved or rotated piece leaves parts of it empty.

## What must be so at the end: `checks`

Each has a `name` in plain words, and `is` (points, as in a survey), a `walk`, or both. At least one
check is a `walk` by whoever builds it, from outside, on the ground before the site, to the farthest
place in it anyone is to go.

`"through"` lists places on the floor. The game stands someone `size` mm tall at the first and has them
walk to each next in a straight line. They open a door that shuts their way once, and step up what they
can. They do not walk round anything: put a place at every turn, and nothing on the lines between.
Check what would spoil it if it were wrong: that there is a roof, that a window is open, that a bed is
where someone can stand beside it.

## What holds, and what fits

- **Earth and stone stay where they are.** A ceiling needs no posts. Leave at least 400 mm over a room,
  more where people walk above.
- **What is set down must stand on something**, a floor, a shelf, the ground. Put the floor in first.
- **Someone 1700 mm tall** is about 510 wide and steps up at most 425; a comfortable stair rises 200 for
  each 400. They need ways at least 900 wide and 2000 high. A door's frame takes about 100 off each side
  and the top, so dig its opening at least 1100 wide and 2150 high. Everything goes with their height:
  someone 17 mm tall needs a hundredth of it.
- **A round way in** is a box as wide as it is high, rounded by half of that. The door fits an opening
  of any outline. Its floor is a trough: put a flat one in behind the door.
- **One step is dug with one tool.** A shovel digs earth, a pickaxe earth and stone, a saw wood. The game
  chooses, but none digs through wood and earth at once. So dig first and put wood down after.
- **Dig through a surface, never up to it.** A cut that ends level with the open leaves a skin there as
  thin as paper, which is seen and shuts the way: a window that ends in the plane of the wall it goes
  through, a flue as high as its stack, a way in that starts where the bank does. Let every cut reach
  100 mm or more past what it opens into. Two rooms with a wall between them leave it 200 thick.
- **What is dug takes away what was put there before it, and what is put down fills what is open.** Put
  into ground that is solid already, even level with it, it leaves that as it was and is not seen. So dig
  a floor's depth first and fill that: the room above is dug 100 mm below its floor. Dig a room larger
  than it is to be and line it, or put a mound up and dig through it.
- **Where the hill is too low over what you want to dig**, heap earth or stone on the place first, let in
  with `blend`, and dig into that. A house in a gentle slope begins with its front: a bank of stone or
  earth put up before the hill, that the way in goes through.
- **Ground is drawn in pieces of about a twenty-fifth of the builder's height** (62 mm for a person).
  What stands free and is thinner than 150 mm is ragged or gone: shelves, walls, bed boards, the edge of
  a roof. What only lies on other ground, as a floor does, may be 100.
- **It is dark in there.** Light comes in where it is open, and from what gives light. One lantern at its
  own size lights a room; one made small enough for a shelf lights what is about it, so set several.
  What goes out by itself, as it is said of some, leaves it dark soon after. A window is a small hole dug
  through to the outside, 300 mm across or more.
- **Cost.** A cubic metre dug is 60 ticks of work and one put down 120, a thing set down 90 and more. Wood
  is counted in units of 75 kg (0.125 m³) and stone in units of 500 kg (0.23 m³), each step's last one
  whole; earth, turf and moss are what is dug and cost only the work. They pay for it: do not put down
  what nobody sees.
- **Limits.** 64 steps, with those of what you `build`. 256 m³ dug and filled, counted by the box about
  each stroke, however much of it is air or is dug twice: a mound over a whole house uses up most of it.
  36,000 ticks; 256 units of wood and stone together; everything within 64 m of the origin.

## How finished

It should be a place someone wants to live in, made for this hill and no other:

- Follow the ground. Rooms go in where it is high enough to cover them. The front looks where the hill
  looks. Nothing hangs in the air before it, and no edge of it is cut off by the slope.
- Give every room a reason and something in it: a hearth of stone with a niche and a flue, a bed that is
  a wooden box in a nook, a table, a shelf, a bench that looks at something.
- Vary it. A round door, a low nook off a high room, a step down, a domed ceiling (a ball), a stone
  floor here and a wooden one there.
- From outside it is seen first: a front, not a hole. A lintel, a sill, a mound over the roof, a path.
- What you are asked to build around was there first and is someone's own work. Take its lines up.
