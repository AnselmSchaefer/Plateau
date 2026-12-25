Make this standalone composable Plateau element: A rock breaker: a small sturdy machine on four wheels that one person sits in and drives slowly over rough grass, with a heavy steel pick on an arm at its front that hews rooms out of solid rock, half a metre at a stroke, about a stroke a second. It burns wood from a tank of its own, big enough for a whole cellar.

## Its brief

This is agreed with whoever asked. It is held to every form and param by its name, and every test is run on it. None of it is yours to change: if a test seems wrong, make what it asks for.

```json
{
  "asked": "",
  "does": "A squat four-wheeled rock breaker, painted iron on a heavy chassis, with one driver's seat behind a steel arm that carries a heavy pick out in front. One person sits in it and drives it slowly over rough grass and stony ground. While they work it, the pick swings down about once a second and hews a hole half a metre across out of rock or earth in front of it, enough to cut a room out of a cliff. It runs on a tank of its own that holds enough to dig a whole cellar, and it is filled again by feeding it wood.",
  "cannot": [
    {
      "asked": "burns wood",
      "why": "there is no heat or fire here",
      "instead": "its tank is filled by feeding it wood, and the motor and the pick draw on it until it is empty"
    },
    {
      "asked": "the noise of a pick on rock",
      "why": "an element makes no sound",
      "instead": "the arm visibly rises and drops with each stroke"
    },
    {
      "asked": "hews any solid rock",
      "why": "the engine decides what each stroke may take, by its material, its owner and the world's rule book",
      "instead": "it hews wherever the world lets a pick break stone and earth"
    }
  ],
  "tests": {
    "cases": [
      {
        "name": "it is a machine one can sit in, drive and hew with",
        "steps": [
          {
            "expect": {
              "tall": [
                1.0,
                3.5
              ],
              "can": [
                "seat",
                "control",
                "moves",
                "hew",
                "tank",
                "solid"
              ]
            }
          }
        ]
      },
      {
        "name": "placed small, it is still a whole machine",
        "size": 0.4,
        "scale": 0.25,
        "steps": [
          {
            "expect": {
              "tall": [
                1.0,
                3.5
              ],
              "can": [
                "seat",
                "control",
                "moves",
                "hew",
                "tank"
              ]
            }
          }
        ]
      },
      {
        "name": "standing still, it stays whole and in one form",
        "steps": [
          {
            "wait": 10.0
          },
          {
            "expect": {
              "alive": false,
              "grew": [
                -0.05,
                0.05
              ],
              "can": [
                "hew",
                "tank"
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