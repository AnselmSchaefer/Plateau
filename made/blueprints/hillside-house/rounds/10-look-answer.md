I looked at all the pictures. The stone front, round door, window, chimney and grass cover look as you asked, and so does the room with its hearth, bed nook, shelf and lanterns. Two things were wrong, and I've changed both:

- **The hall walls were bare grass and earth.** The hall is dug through the grass mound and the hill's top layers of grass and soil, so walking in you saw green walls. I now dig the hall a little wider and higher first, fill that with stone, and dig the hall again through it, so the hall is stone-lined all the way to the room. This costs about 48 more units of stone (roughly 75 → 123) and some more work, still well within the limits. I didn't line the lantern niche in the hall wall, so its far end may still show earth.
- **The window was a bare square in the wall.** I added a stone sill under it that sticks out 150 mm from the front. It is 150 mm thick, so it won't draw ragged.

This version hasn't been built or checked yet.

```json
{
  "name": "a home behind the hill-stairs",
  "does": "Up the steps and over the landing to a stone front with a lintel over a round door, and a window with a sill. A short stone-lined hall with a lantern in a niche leads to one room under the turf: stone floor, a small dome, a raised stone hearth in a niche with a mantel and a flue up to a stone chimney in the grass, a bench by the fire, a box bed with a wooden edge in a low nook, a long shelf on the back wall, and lanterns. Grass over all the rest.",
  "builder": 1700,
  "keep": {
    "the hillside behind the room": { "lo": [-2000, 3600, -10000], "hi": [2000, 7000, -9200] }
  },
  "steps": [
    { "id": "hill-stairs", "work": { "build": { "blueprint": "13aa30ea967dc835da54b2808a84aed6cc60fa07312fd6187b4bf6112a868294", "at": [0, 0, 0] } } },
    { "id": "whole-hill", "work": { "survey": [{ "at": [0, 4000, -8500], "is": "solid" }, { "at": [2600, 2000, -8000], "is": "stone" }] } },
    { "id": "porch-mouth", "work": { "dig": { "box": { "lo": [-1100, 0, -2300], "hi": [1100, 1300, -1910] } } } },
    { "id": "front-ground", "work": { "dig": { "box": { "lo": [-2000, -100, -3200], "hi": [2000, 1300, -2000] } } } },
    { "id": "wall-left", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2000, -100, -3200], "hi": [-1100, 2700, -2000] } } } } },
    { "id": "wall-right", "work": { "add": { "of": "stone", "what": { "box": { "lo": [1100, -100, -3200], "hi": [2000, 2700, -2000] } } } } },
    { "id": "wall-door", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-1100, -100, -3200], "hi": [1100, 2700, -2500] } } } } },
    { "id": "lintel", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-1000, 2250, -2550], "hi": [1000, 2450, -2350], "round": 40 } } } } },
    { "id": "window-sill", "work": { "add": { "of": "stone", "what": { "box": { "lo": [1400, 850, -2100], "hi": [1900, 1000, -1850], "round": 30 } } } } },
    { "id": "porch-floor", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-1100, -100, -2500], "hi": [1100, 0, -2000] } } } } },
    { "id": "mound", "work": { "add": { "of": "grass", "what": { "box": { "lo": [-1800, 700, -5600], "hi": [1800, 3000, -3200], "round": 600, "blend": 500 } } } } },
    { "id": "turf-on-wall", "work": { "add": { "of": "grass", "what": { "box": { "lo": [-2000, 2700, -3400], "hi": [2000, 2900, -2600], "round": 90 } } } } },
    { "id": "bank-left", "work": { "add": { "of": "grass", "what": { "box": { "lo": [-3000, 0, -3600], "hi": [-1900, 2700, -2300], "round": 550, "blend": 500 } } } } },
    { "id": "bank-right", "work": { "add": { "of": "grass", "what": { "box": { "lo": [1900, 0, -3600], "hi": [3000, 2700, -2300], "round": 550, "blend": 500 } } } } },
    { "id": "chimney-hole", "work": { "dig": { "box": { "lo": [-2700, 3000, -7000], "hi": [-1900, 4800, -6200] } } } },
    { "id": "chimney-stack", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2700, 3000, -7000], "hi": [-1900, 4700, -6200] } } } } },
    { "id": "hall-shell", "work": { "dig": { "box": { "lo": [-850, -300, -5800], "hi": [850, 2400, -3100], "round": 400 } } } },
    { "id": "hall-lining", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-850, -300, -5800], "hi": [850, 2400, -3100], "round": 400 } } } } },
    { "id": "hall", "work": { "dig": { "box": { "lo": [-650, -300, -5900], "hi": [650, 2200, -2000], "round": 650 } } } },
    { "id": "hall-niche", "work": { "dig": { "box": { "lo": [-1050, 900, -4400], "hi": [-450, 1550, -3800], "round": 100 } } } },
    { "id": "room", "work": { "dig": { "box": { "lo": [-2000, -100, -9000], "hi": [2000, 2400, -5800], "round": 200 } } } },
    { "id": "dome", "work": { "dig": { "ball": { "at": [0, 1500, -7400], "radius": 1300 } } } },
    { "id": "bed-nook", "work": { "dig": { "box": { "lo": [1700, 200, -8800], "hi": [3100, 1500, -6700], "round": 200 } } } },
    { "id": "hearth-niche", "work": { "dig": { "box": { "lo": [-2600, -100, -7200], "hi": [-1800, 1300, -6000], "round": 100 } } } },
    { "id": "window", "work": { "dig": { "box": { "lo": [1450, 1000, -5900], "hi": [1850, 1500, -1850] } } } },
    { "id": "flue", "work": { "dig": { "column": { "foot": [-2300, 1100, -6600], "radius": 180, "tall": 3800 } } } },
    { "id": "room-floor", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2000, -100, -9000], "hi": [2000, 0, -5800] } } } } },
    { "id": "hall-floor", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-650, -300, -5800], "hi": [650, 0, -2000] } } } } },
    { "id": "hearthstone", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2600, -100, -7200], "hi": [-1700, 200, -6000] } } } } },
    { "id": "mantel", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2100, 1300, -7300], "hi": [-1600, 1460, -5900] } } } } },
    { "id": "bed-boards", "work": { "add": { "of": "wood", "what": { "box": { "lo": [2000, 200, -8800], "hi": [3100, 350, -6700] } } } } },
    { "id": "mattress", "work": { "add": { "of": "moss", "what": { "box": { "lo": [2000, 350, -8750], "hi": [3050, 450, -6750] } } } } },
    { "id": "bed-edge", "work": { "add": { "of": "wood", "what": { "box": { "lo": [1850, 0, -8800], "hi": [2000, 650, -6700] } } } } },
    { "id": "shelf", "work": { "add": { "of": "wood", "what": { "box": { "lo": [-1700, 1300, -9100], "hi": [1500, 1460, -8600] } } } } },
    { "id": "bench", "work": { "place": { "module": "elements/modules/bench.wasm", "sha256": "dde304c05cf723fdbe5f32ba06132daa11e5bd4b7ba0c4d51cc1355c7a8715de", "at": [-1000, 0, -6600], "turn": 90.0 } } },
    { "id": "hall-lantern", "work": { "place": { "module": "lantern", "at": [-850, 900, -4100], "turn": 90, "scale": 0.25 } } },
    { "id": "mantel-lantern", "work": { "place": { "module": "lantern", "at": [-1800, 1460, -6600], "turn": 90, "scale": 0.3 } } },
    { "id": "shelf-lantern", "work": { "place": { "module": "lantern", "at": [1100, 1460, -8800], "scale": 0.3 } } },
    { "id": "bed-lantern", "work": { "place": { "module": "lantern", "at": [1600, 0, -6400], "turn": 90, "scale": 0.45 } } },
    { "id": "door", "work": { "fit": { "module": "elements/modules/hobbit-door.wasm", "sha256": "df36356a6e1cd84129947e1bfdf932bc24c55e034df7fd14b86df86e9bd3fad2", "from": [0, 1600, -1000], "in": [0, 1100, -3000] } } }
  ],
  "checks": [
    { "name": "one comes up the steps, through the door and to the bedside", "walk": { "size": 1700, "through": [[0, -1000, 2500], [0, 0, -1200], [0, 0, -3000], [0, 0, -6400], [1500, 0, -7600]] } },
    { "name": "nothing stands between the landing and the porch", "is": [
      { "at": [0, 300, -2000], "is": "open" }, { "at": [-800, 300, -2000], "is": "open" },
      { "at": [800, 300, -2000], "is": "open" }, { "at": [0, 300, -2050], "is": "open" } ] },
    { "name": "the hall and the room have earth over them", "is": [
      { "at": [0, 2600, -5000], "is": "solid" }, { "at": [0, 2000, -5000], "is": "open" },
      { "at": [0, 2700, -6200], "is": "solid" }, { "at": [0, 2300, -6200], "is": "open" } ] },
    { "name": "the hall is lined with stone", "is": [
      { "at": [-720, 1500, -4600], "is": "stone" }, { "at": [720, 1500, -4600], "is": "stone" },
      { "at": [0, 2300, -4600], "is": "stone" } ] },
    { "name": "the hall lantern has its niche", "is": [
      { "at": [-850, 1500, -4100], "is": "open" }, { "at": [-850, 850, -4100], "is": "solid" } ] },
    { "name": "the dome is open over the middle of the room", "is": [{ "at": [0, 2700, -7400], "is": "open" }] },
    { "name": "one sees out of the window", "is": [
      { "at": [1650, 1250, -3000], "is": "open" }, { "at": [1650, 1250, -2000], "is": "open" } ] },
    { "name": "the window has a stone sill", "is": [{ "at": [1650, 925, -1950], "is": "stone" }] },
    { "name": "the chimney draws through a stone stack", "is": [
      { "at": [-2300, 2500, -6600], "is": "open" }, { "at": [-2300, 4700, -6600], "is": "open" },
      { "at": [-2600, 4400, -6600], "is": "stone" } ] },
    { "name": "the bed is soft and has room over it", "is": [
      { "at": [2600, 400, -7700], "is": "moss" }, { "at": [2600, 1000, -7700], "is": "open" } ] },
    { "name": "the floors are stone", "is": [
      { "at": [0, -50, -7400], "is": "stone" }, { "at": [0, -50, -4000], "is": "stone" },
      { "at": [0, -50, -2200], "is": "stone" } ] },
    { "name": "the front is stone", "is": [
      { "at": [1800, 2000, -2100], "is": "stone" }, { "at": [-1800, 2000, -2100], "is": "stone" },
      { "at": [0, 2500, -2600], "is": "stone" }, { "at": [0, 2350, -2450], "is": "stone" } ] }
  ]
}
```