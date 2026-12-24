Make this standalone composable Plateau element: A low timber wagon a person pushes by a handle, on four wheels, with a flat open bed two metres long and a small lip on each side, so that a log laid across or along it stays on it while it is pushed over grass.

## Its brief

This is agreed with whoever asked. It is held to every form and param by its name, and every test is run on it. None of it is yours to change: if a test seems wrong, make what it asks for.

```json
{
  "asked": "",
  "does": "A low timber wagon: a flat open bed of planks two metres long and about a metre wide, at knee height on four spoked wheels. A raised lip runs along each side and across each end, so a log laid along or across the bed is held in. A person standing at its T-handle pushes or pulls it over grass at a walking pace and turns it by leaning on the handle. A log can also be lashed to the bed (3, then 3), and then goes wherever the wagon goes.",
  "cannot": [
    {
      "asked": "a log stays on it whatever it is pushed over",
      "why": "a loose log rests only by its weight, and the engine moves it, so a hard jolt or a steep tip can slide it off",
      "instead": "lips on all four sides hold it in, and a lashed log goes with the wagon"
    }
  ],
  "tests": {
    "cases": [
      {
        "name": "it stands as a low open wagon that can be pushed",
        "steps": [
          {
            "expect": {
              "solid": [
                [
                  0.0,
                  0.52,
                  0.0
                ]
              ],
              "open": [
                [
                  0.0,
                  0.95,
                  0.0
                ]
              ],
              "tall": [
                0.5,
                1.4
              ],
              "can": [
                "solid",
                "moves",
                "control",
                "relations"
              ]
            }
          }
        ]
      },
      {
        "name": "it is the same wagon placed small for the tiny",
        "size": 0.017,
        "scale": 0.01,
        "steps": [
          {
            "wait": 2.0
          },
          {
            "expect": {
              "solid": [
                [
                  0.0,
                  0.52,
                  0.0
                ]
              ],
              "open": [
                [
                  0.0,
                  0.95,
                  0.0
                ]
              ],
              "can": [
                "solid",
                "moves",
                "control"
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