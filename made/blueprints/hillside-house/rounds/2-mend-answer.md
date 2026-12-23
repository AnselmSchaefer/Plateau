I shortened `does` to about 400 bytes, under the 600 limit. The rest of the blueprint is unchanged.

```json
{
  "name": "a home behind the hill-stairs",
  "does": "Up the steps and over the landing to a stone front with a round door and a window. A short round hall leads to one room under the turf: stone floor, a small dome, a raised stone hearth in a niche with a mantel and a flue up to a stone chimney in the grass, a bench by the fire, a box bed with a wooden edge in a low nook, a long shelf on the back wall, and three lamps. Grass over all the rest.",
  "builder": 1700,
  "keep": {
    "the hillside over the back of the room": { "lo": [-2000, 3600, -8500], "hi": [2000, 6500, -7000] }
  },
  "steps": [
    { "id": "hill-stairs", "work": { "build": { "blueprint": "hill-stairs", "at": [0, 0, 0] } } },
    { "id": "whole-hill", "work": { "survey": [{ "at": [0, 3300, -6200], "is": "solid" }, { "at": [2600, 2000, -6400], "is": "stone" }] } },
    { "id": "front-ground", "work": { "dig": { "box": { "lo": [-1400, -100, -2800], "hi": [1400, 1200, -2000] } } } },
    { "id": "wall-left", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2400, -100, -2800], "hi": [-1100, 2700, -2000] } } } } },
    { "id": "wall-right", "work": { "add": { "of": "stone", "what": { "box": { "lo": [1100, -100, -2800], "hi": [2400, 2700, -2000] } } } } },
    { "id": "wall-door", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-1100, -100, -2800], "hi": [1100, 2700, -2500] } } } } },
    { "id": "mound", "work": { "add": { "of": "soil", "what": { "box": { "lo": [-3200, 0, -6000], "hi": [3200, 3000, -2700], "round": 900, "blend": 600 } } } } },
    { "id": "turf", "work": { "add": { "of": "grass", "what": { "box": { "lo": [-3300, 0, -6100], "hi": [3300, 3100, -2600], "round": 1000, "blend": 600 } } } } },
    { "id": "chimney-stack", "work": { "add": { "of": "stone", "what": { "column": { "foot": [-2300, 2900, -5200], "radius": 380, "tall": 1100 } } } } },
    { "id": "porch", "work": { "dig": { "box": { "lo": [-1100, 0, -2500], "hi": [1100, 4500, -2000] } } } },
    { "id": "hall", "work": { "dig": { "box": { "lo": [-650, -300, -4700], "hi": [650, 2200, -2000], "round": 650 } } } },
    { "id": "room", "work": { "dig": { "box": { "lo": [-2000, -100, -7600], "hi": [2000, 2400, -4000], "round": 200 } } } },
    { "id": "dome", "work": { "dig": { "ball": { "at": [0, 1400, -6000], "radius": 1500 } } } },
    { "id": "bed-nook", "work": { "dig": { "box": { "lo": [1700, 200, -7400], "hi": [3100, 1500, -5300], "round": 200 } } } },
    { "id": "hearth-niche", "work": { "dig": { "box": { "lo": [-2600, -100, -5800], "hi": [-1800, 1300, -4600], "round": 100 } } } },
    { "id": "window", "work": { "dig": { "box": { "lo": [1450, 1000, -4100], "hi": [1850, 1500, -2000] } } } },
    { "id": "flue", "work": { "dig": { "column": { "foot": [-2300, 1100, -5200], "radius": 180, "tall": 3100 } } } },
    { "id": "room-floor", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2000, -100, -7600], "hi": [2000, 0, -4000] } } } } },
    { "id": "hall-floor", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-1100, -300, -4700], "hi": [1100, 0, -2000] } } } } },
    { "id": "hearthstone", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2600, -100, -5800], "hi": [-1700, 200, -4600] } } } } },
    { "id": "mantel", "work": { "add": { "of": "stone", "what": { "box": { "lo": [-2100, 1300, -5900], "hi": [-1600, 1460, -4500] } } } } },
    { "id": "bed-boards", "work": { "add": { "of": "wood", "what": { "box": { "lo": [2000, 200, -7400], "hi": [3100, 350, -5300] } } } } },
    { "id": "mattress", "work": { "add": { "of": "moss", "what": { "box": { "lo": [2000, 350, -7350], "hi": [3050, 450, -5350] } } } } },
    { "id": "bed-edge", "work": { "add": { "of": "wood", "what": { "box": { "lo": [1850, 0, -7400], "hi": [2000, 650, -5300] } } } } },
    { "id": "shelf", "work": { "add": { "of": "wood", "what": { "box": { "lo": [-1700, 1300, -7700], "hi": [1500, 1460, -7200] } } } } },
    { "id": "bench", "work": { "place": { "module": "bench", "at": [-1000, 0, -5200], "turn": 90 } } },
    { "id": "mantel-lamp", "work": { "place": { "module": "lamp", "at": [-1800, 1460, -5200] } } },
    { "id": "shelf-lamp", "work": { "place": { "module": "lamp", "at": [1100, 1460, -7400] } } },
    { "id": "bed-lamp", "work": { "place": { "module": "lamp", "at": [1650, 0, -5000] } } },
    { "id": "door", "work": { "fit": { "module": "hobbit-door", "from": [0, 1600, -1000], "in": [0, 1100, -3200] } } }
  ],
  "checks": [
    { "name": "one comes up the steps, through the door and to the bedside", "walk": { "size": 1700, "through": [[0, -1000, 2500], [0, 0, -1200], [0, 0, -3200], [0, 0, -5000], [1500, 0, -6400]] } },
    { "name": "the hall and the room have earth over them", "is": [{ "at": [0, 2600, -3300], "is": "solid" }, { "at": [0, 2000, -3300], "is": "open" }, { "at": [0, 2800, -4500], "is": "solid" }, { "at": [0, 2300, -4500], "is": "open" }] },
    { "name": "the dome is open over the middle of the room", "is": [{ "at": [0, 2750, -6000], "is": "open" }] },
    { "name": "one sees out of the window", "is": [{ "at": [1650, 1250, -3000], "is": "open" }, { "at": [1650, 1250, -2050], "is": "open" }] },
    { "name": "the chimney draws through a stone stack", "is": [{ "at": [-2300, 2500, -5200], "is": "open" }, { "at": [-2300, 3700, -5200], "is": "open" }, { "at": [-2620, 3500, -5200], "is": "stone" }] },
    { "name": "the bed is soft and has room over it", "is": [{ "at": [2600, 400, -6400], "is": "moss" }, { "at": [2600, 1000, -6400], "is": "open" }] },
    { "name": "the floors are stone", "is": [{ "at": [0, -50, -6000], "is": "stone" }, { "at": [0, -50, -3300], "is": "stone" }, { "at": [0, -50, -2200], "is": "stone" }] },
    { "name": "the front is stone", "is": [{ "at": [1800, 2000, -2100], "is": "stone" }, { "at": [-1800, 2000, -2100], "is": "stone" }, { "at": [0, 2500, -2600], "is": "stone" }] }
  ]
}
```