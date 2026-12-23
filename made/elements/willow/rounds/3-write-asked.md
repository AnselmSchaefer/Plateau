Make this standalone composable Plateau element: A weeping willow that loves water. It is planted as a cutting and grows, first into a slender young tree and then into a full willow with long branches hanging almost to the ground, but only while its foot stands in water. In dry ground it waits. If it is sawn down low, its stump sprouts again while it is wet, and what was cut off is only wood. A tiny can climb its trunk.

## Its brief

This is agreed with whoever asked. It is held to every form and param by its name, and every test is run on it. None of it is yours to change: if a test seems wrong, make what it asks for.

```json
{
  "asked": "",
  "does": "A willow cutting planted in the ground. While its foot stands in water it grows one step at a time, first into a slender young willow and then into a full weeping willow about 3.6 m tall. Its long leafy branches hang almost to the ground. You can walk through them; only the wood is solid. In dry ground it waits where it is. If it is sawn down low, its rooted stump puts up fresh shoots once its foot is wet. What was sawn off is only wood. A tiny can climb the trunk of the young willow and the full willow.",
  "params": [
    {
      "name": "patience",
      "low": 1.0,
      "high": 60.0,
      "initial": 2.0,
      "means": "seconds between its growth steps while its foot is wet"
    }
  ],
  "forms": [
    {
      "name": "a cutting",
      "when": "planted"
    },
    {
      "name": "a young willow",
      "when": "a cutting whose foot was wet for one step"
    },
    {
      "name": "a weeping willow",
      "when": "a young willow whose foot was wet for one more step"
    },
    {
      "name": "a willow stump",
      "when": "a young or full willow sawn through, the rooted piece that stays standing"
    },
    {
      "name": "a sprouting stump",
      "when": "a willow stump whose foot was wet for one step, with what was sawn off taken away"
    }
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
          {
            "expect": {
              "form": "a cutting",
              "tall": [
                0.1,
                0.7
              ]
            }
          },
          {
            "wait": 12.0
          },
          {
            "expect": {
              "form": "a cutting",
              "alive": true,
              "tall": [
                0.1,
                0.7
              ]
            }
          }
        ]
      },
      {
        "name": "with its foot in water it grows into a young willow, then a weeping willow",
        "wet": true,
        "scale": 0.5,
        "steps": [
          {
            "expect": {
              "form": "a cutting",
              "tall": [
                0.1,
                0.7
              ]
            }
          },
          {
            "wait": 3.0
          },
          {
            "expect": {
              "form": "a young willow",
              "tall": [
                0.8,
                2.3
              ],
              "can": [
                "climb",
                "solid"
              ]
            }
          },
          {
            "wait": 3.0
          },
          {
            "expect": {
              "form": "a weeping willow",
              "tall": [
                2.4,
                3.9
              ],
              "can": [
                "climb",
                "solid"
              ]
            }
          },
          {
            "wait": 6.0
          },
          {
            "expect": {
              "form": "a weeping willow",
              "tall": [
                2.4,
                3.9
              ]
            }
          }
        ]
      },
      {
        "name": "a young willow in dry ground grows no further",
        "scale": 0.5,
        "params": {
          "body revision": 1.0
        },
        "steps": [
          {
            "expect": {
              "form": "a young willow",
              "can": [
                "climb"
              ]
            }
          },
          {
            "wait": 12.0
          },
          {
            "expect": {
              "form": "a young willow",
              "tall": [
                0.8,
                2.3
              ]
            }
          }
        ]
      },
      {
        "name": "sawn low and wet, its stump sprouts and what was cut off is only wood",
        "wet": true,
        "scale": 0.5,
        "params": {
          "body revision": 2.0
        },
        "steps": [
          {
            "expect": {
              "form": "a weeping willow"
            }
          },
          {
            "cut": {
              "at": [
                0.0,
                0.3,
                0.0
              ]
            }
          },
          {
            "expect": {
              "form": "a willow stump",
              "alive": true
            }
          },
          {
            "expect": {
              "piece": 1,
              "alive": false
            }
          },
          {
            "take": 1
          },
          {
            "wait": 4.0
          },
          {
            "expect": {
              "form": "a sprouting stump",
              "grew": [
                0.05,
                1.5
              ]
            }
          }
        ]
      },
      {
        "name": "sawn low in dry ground, its stump waits",
        "scale": 0.5,
        "params": {
          "body revision": 2.0
        },
        "steps": [
          {
            "cut": {
              "at": [
                0.0,
                0.3,
                0.0
              ]
            }
          },
          {
            "expect": {
              "form": "a willow stump",
              "alive": true
            }
          },
          {
            "expect": {
              "piece": 1,
              "alive": false
            }
          },
          {
            "take": 1
          },
          {
            "wait": 4.0
          },
          {
            "expect": {
              "form": "a willow stump"
            }
          }
        ]
      },
      {
        "name": "the young willow sawn down sprouts from its stump while wet",
        "wet": true,
        "scale": 0.5,
        "params": {
          "body revision": 1.0
        },
        "steps": [
          {
            "cut": {
              "at": [
                0.0,
                0.15,
                0.0
              ]
            }
          },
          {
            "expect": {
              "form": "a willow stump"
            }
          },
          {
            "expect": {
              "piece": 1,
              "alive": false
            }
          },
          {
            "take": 1
          },
          {
            "wait": 4.0
          },
          {
            "expect": {
              "form": "a sprouting stump",
              "grew": [
                0.05,
                1.5
              ]
            }
          }
        ]
      }
    ]
  }
}
```

Answer with the whole of `element.rs` in one ```rust block.