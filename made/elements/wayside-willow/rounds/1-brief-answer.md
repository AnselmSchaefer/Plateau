```json
{
  "does": "A weeping willow planted as a cutting that grows in dry ground just as it does with its foot in water. Every `patience` seconds it grows one stage: first a slender young willow, then a full weeping willow about 3.2 m tall, whose long leafy strands hang almost to the ground and can be walked through. The tiny can climb the trunk of the young and the full willow. Sawn down low, its rooted stump puts up fresh shoots after the next step, wet or dry, and the piece sawn off is only wood.",
  "params": [
    { "name": "patience", "low": 1, "high": 60, "initial": 2, "means": "seconds between its growth steps" }
  ],
  "forms": [
    { "name": "a cutting", "when": "planted" },
    { "name": "a young willow", "when": "a cutting has grown one step" },
    { "name": "a weeping willow", "when": "a young willow has grown one step" },
    { "name": "a willow stump", "when": "a young or weeping willow is sawn down low; the rooted piece left standing becomes this" },
    { "name": "a sprouting stump", "when": "a willow stump has grown one step" }
  ],
  "cannot": [],
  "tests": {
    "cases": [
      {
        "name": "in dry ground the cutting grows into a young willow, then a weeping willow",
        "scale": 0.5,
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
        "name": "a young willow in dry ground grows into a weeping willow",
        "scale": 0.5,
        "params": { "body revision": 1 },
        "steps": [
          { "expect": { "form": "a young willow", "can": ["climb"] } },
          { "wait": 3 },
          { "expect": { "form": "a weeping willow", "tall": [2.4, 3.9] } }
        ]
      },
      {
        "name": "sawn low in dry ground, its stump sprouts and what was cut off is only wood",
        "scale": 0.5,
        "params": { "body revision": 2 },
        "steps": [
          { "cut": { "at": [0, 0.3, 0] } },
          { "expect": { "form": "a willow stump", "alive": true } },
          { "expect": { "piece": 1, "alive": false } },
          { "take": 1 },
          { "wait": 4 },
          { "expect": { "form": "a sprouting stump", "grew": [0.05, 1.5] } }
        ]
      },
      {
        "name": "the young willow sawn down in dry ground sprouts from its stump",
        "scale": 0.5,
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
    ],
    "changed": [
      { "name": "in dry ground the cutting waits", "why": "it no longer waits for water: in dry ground the cutting now grows as fast as in wet ground" },
      { "name": "a young willow in dry ground grows no further", "why": "in dry ground a young willow now grows into a weeping willow" },
      { "name": "sawn low in dry ground, its stump waits", "why": "in dry ground a sawn stump now sprouts just as a wet one does" }
    ]
  }
}
```