```json
{
  "does": "A willow cutting, a thin wand of wood with a few leaves, planted in the ground. While its foot stands in water it grows one stage at each step: first into a slender young willow about a person's height, then into a full weeping willow about 3.6 m tall. The full willow has a broad crown whose long, thin leafy branches hang in a curtain almost to the ground. You can walk through the branches; only the wood is solid. In dry ground it waits at its stage for as long as it stays dry, and it grows again as soon as its foot is wet. If it is sawn down low, the rooted stump stays a willow stump. Once its foot is wet, it puts up a ring of fresh leafy shoots. What was sawn off is only wood: it never grows, wet or dry. A tiny can climb the trunk of the young willow and the full willow, from the root collar up to where the crown branches out.",
  "params": [
    { "name": "patience", "low": 1, "high": 60, "initial": 2, "means": "seconds between its growth steps while its foot is wet" }
  ],
  "forms": [
    { "name": "a cutting", "when": "planted" },
    { "name": "a young willow", "when": "a cutting whose foot was wet for one step" },
    { "name": "a weeping willow", "when": "a young willow whose foot was wet for one more step" },
    { "name": "a willow stump", "when": "a young or full willow sawn through, the rooted piece that stays standing" },
    { "name": "a sprouting stump", "when": "a willow stump whose foot was wet for one step, with what was sawn off taken away" }
  ],
  "cannot": [
    {
      "asked": "loves water, as a willow that seeks it out",
      "why": "an element senses water only at its own foot. Once it is placed it takes or pours no water, so it cannot reach toward water nearby or drink a pond lower",
      "instead": "it grows only while water stands at its foot and waits unchanged where the ground is dry"
    }
  ],
  "tests": {
    "cases": [
      {
        "name": "in dry ground the cutting waits",
        "scale": 0.5,
        "steps": [
          { "expect": { "form": "a cutting", "tall": [0.1, 0.7] } },
          { "wait": 12 },
          { "expect": { "form": "a cutting", "tall": [0.1, 0.7], "alive": true } }
        ]
      },
      {
        "name": "with its foot in water it grows into a young willow, then a weeping willow",
        "scale": 0.5,
        "wet": true,
        "steps": [
          { "expect": { "form": "a cutting", "tall": [0.1, 0.7] } },
          { "wait": 3 },
          { "expect": { "form": "a young willow", "tall": [0.8, 2.3], "can": ["climb", "solid"] } },
          { "wait": 3 },
          { "expect": { "form": "a weeping willow", "tall": [2.4, 3.9], "can": ["climb", "solid"] } },
          { "wait": 6 },
          { "expect": { "form": "a weeping willow", "tall": [2.4, 3.9] } }
        ]
      },
      {
        "name": "a young willow in dry ground grows no further",
        "scale": 0.5,
        "params": { "body revision": 1 },
        "steps": [
          { "expect": { "form": "a young willow", "can": ["climb"] } },
          { "wait": 12 },
          { "expect": { "form": "a young willow", "tall": [0.8, 2.3] } }
        ]
      },
      {
        "name": "sawn low and wet, its stump sprouts and what was cut off is only wood",
        "scale": 0.5,
        "wet": true,
        "params": { "body revision": 2 },
        "steps": [
          { "expect": { "form": "a weeping willow" } },
          { "cut": { "at": [0, 0.3, 0] } },
          { "expect": { "form": "a willow stump", "alive": true } },
          { "expect": { "piece": 1, "alive": false } },
          { "take": 1 },
          { "wait": 4 },
          { "expect": { "form": "a sprouting stump", "grew": [0.05, 1.5] } }
        ]
      },
      {
        "name": "sawn low in dry ground, its stump waits",
        "scale": 0.5,
        "params": { "body revision": 2 },
        "steps": [
          { "cut": { "at": [0, 0.3, 0] } },
          { "expect": { "form": "a willow stump", "alive": true } },
          { "expect": { "piece": 1, "alive": false } },
          { "take": 1 },
          { "wait": 4 },
          { "expect": { "form": "a willow stump" } }
        ]
      },
      {
        "name": "the young willow sawn down sprouts from its stump while wet",
        "scale": 0.5,
        "wet": true,
        "params": { "body revision": 1 },
        "steps": [
          { "cut": { "at": [0, 0.15, 0] } },
          { "expect": { "form": "a willow stump" } },
          { "expect": { "piece": 1, "alive": false } },
          { "take": 1 },
          { "wait": 4 },
          { "expect": { "form": "a sprouting stump", "grew": [0.05, 1.5] } }
        ]
      }
    ]
  }
}
```