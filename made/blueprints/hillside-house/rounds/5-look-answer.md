Everything you asked for is there and each check passes. Looking at the pictures, I made three changes:

- **Gap at the back of the landing:** a 0.5 m strip of earth was still showing between the landing and the porch, right where the steps you built meet my digging. It looks like a lip across the way in. A thin dig 50 mm deep now clears it. It reaches 50 mm into the landing's open air but never goes below its floor or touches its stone. I've added a check that the gap is open. If the game counts digging into that air as touching your steps, this step will be refused and I'll need to take it out again.
- **Bare wall ends:** the stone front stood out like a block, with plain grey ends sticking out of the slope. A grass bank on each side now covers the ends, so only the front face shows, as you asked.
- **Earth between wall and mound:** a strip of grass now fills the seam between the top of the front wall and the mound behind it. It stops behind the door's porch, so the porch stays open to the sky and the door still hangs where it is.

The room, hall, hearth, bed nook, shelf, window and chimney are unchanged.

```json
{
  "name": "a home behind the hill-stairs",
  "does": "Up the steps and over the landing to a stone front with a round door and a window. A short round hall leads to one room under the turf: stone floor, a small dome, a raised stone hearth in a niche with a mantel and a flue up to a stone chimney in the grass, a bench by the fire, a box bed with a wooden edge in a low nook, a long shelf on the back wall, and three lamps. Grass over all the rest.",
  "builder": 1700,
  "keep": {
    "the hillside behind the room": { "lo": [-2000, 3600, -10000], "hi": [2000, 7000, -9200] }
  },
  "steps": [
    { "id": "hill-stairs", "work": { "build": { "blueprint": "hill-stairs", "at": [0, 0, 0] } } },
    { "id": "whole-hill", "work": { "survey": [{ "at": [0, 4000, -8500], "is": "solid" }, { "at": [2600, 2000, -8000], "is": "stone" }] } },
    { "id": "front-ground", "work": { "dig": { "box": { "lo": [-2000, -100, -3200], "hi": [2000, 1300, -2000] } } } },
    { "id": "wall-left", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2000, -100, -3200], "hi": [-1100, 2700, -2000] } } } } },
    { "id": "wall-right", "work": { "add": { "of": "stone", "what": { "box": { "lo": [1100, -100, -3200], "hi": [2000, 2700, -2000] } } } } },
    { "id": "wall-door", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-1100, -100, -3200], "hi": [1100, 2700, -2500] } } } } },
    { "id": "porch-floor", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-1100, -100, -2500], "hi": [1100, 0, -2000] } } } } },
    { "id": "porch-mouth", "work": { "dig": { "box": { "lo": [-1100, 0, -2100], "hi": [1100, 1300, -1950] } } } },
    { "id": "mound", "work": { "add": { "of": "grass", "what": { "box": { "lo": [-1800, 700, -5600], "hi": [1800, 3000, -3200], "round": 600, "blend": 500 } } } } },
    { "id": "turf-on-wall", "work": { "add": { "of": "grass", "what": { "box": { "lo": [-2000, 2700, -3400], "hi": [2000, 2900, -2600], "round": 90 } } } } },
    { "id": "bank-left", "work": { "add": { "of": "grass", "what": { "box": { "lo": [-3000, 0, -3600], "hi": [-1900, 2700, -2300], "round": 600, "blend": 500 } } } } },
    { "id": "bank-right", "work": { "add": { "of": "grass", "what": { "box": { "lo": [1900, 0, -3600], "hi": [3000, 2700, -2300], "round": 600, "blend": 500 } } } } },
    { "id": "chimney-hole", "work": { "dig": { "box": { "lo": [-2700, 3000, -7000], "hi": [-1900, 4800, -6200] } } } },
    { "id": "chimney-stack", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2700, 3000, -7000], "hi": [-1900, 4700, -6200] } } } } },
    { "id": "hall", "work": { "dig": { "box": { "lo": [-650, -300, -5900], "hi": [650, 2200, -2000], "round": 650 } } } },
    { "id": "room", "work": { "dig": { "box": { "lo": [-2000, -100, -9000], "hi": [2000, 2400, -5800], "round": 200 } } } },
    { "id": "dome", "work": { "dig": { "ball": { "at": [0, 1500, -7400], "radius": 1300 } } } },
    { "id": "bed-nook", "work": { "dig": { "box": { "lo": [1700, 200, -8800], "hi": [3100, 1500, -6700], "round": 200 } } } },
    { "id": "hearth-niche", "work": { "dig": { "box": { "lo": [-2600, -100, -7200], "hi": [-1800, 1300, -6000], "round": 100 } } } },
    { "id": "window", "work": { "dig": { "box": { "lo": [1450, 1000, -5900], "hi": [1850, 1500, -2000] } } } },
    { "id": "flue", "work": { "dig": { "column": { "foot": [-2300, 1100, -6600], "radius": 180, "tall": 3600 } } } },
    { "id": "room-floor", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2000, -100, -9000], "hi": [2000, 0, -5800] } } } } },
    { "id": "hall-floor", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-650, -300, -5800], "hi": [650, 0, -2000] } } } } },
    { "id": "hearthstone", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2600, -100, -7200], "hi": [-1700, 200, -6000] } } } } },
    { "id": "mantel", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2100, 1300, -7300], "hi": [-1600, 1460, -5900] } } } } },
    { "id": "bed-boards", "work": { "add": { "of": "wood", "what": { "box": { "lo": [2000, 200, -8800], "hi": [3100, 350, -6700] } } } } },
    { "id": "mattress", "work": { "add": { "of": "moss", "what": { "box": { "lo": [2000, 350, -8750], "hi": [3050, 450, -6750] } } } } },
    { "id": "bed-edge", "work": { "add": { "of": "wood", "what": { "box": { "lo": [1850, 0, -8800], "hi": [2000, 650, -6700] } } } } },
    { "id": "shelf", "work": { "add": { "of": "wood", "what": { "box": { "lo": [-1700, 1300, -9100], "hi": [1500, 1460, -8600] } } } } },
    { "id": "bench", "work": { "place": { "module": "bench", "at": [-1000, 0, -6600], "turn": 90 } } },
    { "id": "mantel-lamp", "work": { "place": { "module": "lamp", "at": [-1800, 1460, -6600] } } },
    { "id": "shelf-lamp", "work": { "place": { "module": "lamp", "at": [1100, 1460, -8800] } } },
    { "id": "bed-lamp", "work": { "place": { "module": "lamp", "at": [1650, 0, -6400] } } },
    { "id": "door", "work": { "fit": { "module": "hobbit-door", "from": [0, 1600, -1000], "in": [0, 1100, -3000] } } }
  ],
  "checks": [
    { "name": "one comes up the steps, through the door and to the bedside", "walk": { "size": 1700, "through": [[0, -1000, 2500], [0, 0, -1200], [0, 0, -3000], [0, 0, -6400], [1500, 0, -7600]] } },
    { "name": "nothing stands between the landing and the porch", "is": [{ "at": [0, 300, -2000], "is": "open" }, { "at": [-800, 300, -2000], "is": "open" }, { "at": [800, 300, -2000], "is": "open" }] },
    { "name": "the hall and the room have earth over them", "is": [{ "at": [0, 2600, -5000], "is": "solid" }, { "at": [0, 2000, -5000], "is": "open" }, { "at": [0, 2700, -6200], "is": "solid" }, { "at": [0, 2300, -6200], "is": "open" }] },
    { "name": "the dome is open over the middle of the room", "is": [{ "at": [0, 2700, -7400], "is": "open" }] },
    { "name": "one sees out of the window", "is": [{ "at": [1650, 1250, -3000], "is": "open" }, { "at": [1650, 1250, -2050], "is": "open" }] },
    { "name": "the chimney draws through a stone stack", "is": [{ "at": [-2300, 2500, -6600], "is": "open" }, { "at": [-2300, 4500, -6600], "is": "open" }, { "at": [-2600, 4400, -6600], "is": "stone" }] },
    { "name": "the bed is soft and has room over it", "is": [{ "at": [2600, 400, -7700], "is": "moss" }, { "at": [2600, 1000, -7700], "is": "open" }] },
    { "name": "the floors are stone", "is": [{ "at": [0, -50, -7400], "is": "stone" }, { "at": [0, -50, -4000], "is": "stone" }, { "at": [0, -50, -2200], "is": "stone" }] },
    { "name": "the front is stone", "is": [{ "at": [1800, 2000, -2100], "is": "stone" }, { "at": [-1800, 2000, -2100], "is": "stone" }, { "at": [0, 2500, -2600], "is": "stone" }] }
  ]
}
```