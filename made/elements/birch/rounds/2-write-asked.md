Make this standalone composable Plateau element: A birch tree with a straight, slender trunk that reaches from the ground well up into a small crown, so that a person can saw it off low down and use the trunk as a long round piece of timber. Four metres tall.

## Its brief

This is agreed with whoever asked. It is held to every form and param by its name, and every test is run on it. None of it is yours to change: if a test seems wrong, make what it asks for.

```json
{
  "asked": "",
  "does": "A slender silver birch, four metres tall, standing on a flared root foot. Its white, black-flecked trunk rises straight and clear of branches to about two and a half metres, then thins into a small, airy crown of drooping twigs and pale green leaves. A person can saw through it low down and carry off the trunk as one long, round, straight piece of timber, leaving a short stump in the ground.",
  "tests": {
    "cases": [
      {
        "name": "it stands four metres tall on a solid trunk",
        "steps": [
          {
            "expect": {
              "solid": [
                [
                  0.0,
                  1.0,
                  0.0
                ],
                [
                  0.0,
                  2.0,
                  0.0
                ]
              ],
              "open": [
                [
                  0.6,
                  1.0,
                  0.0
                ],
                [
                  0.0,
                  1.0,
                  0.6
                ]
              ],
              "tall": [
                3.4,
                4.6
              ],
              "can": [
                "solid"
              ]
            }
          }
        ]
      },
      {
        "name": "a person saws it off low and the trunk comes away whole",
        "steps": [
          {
            "cut": {
              "at": [
                0.0,
                0.6,
                0.0
              ]
            }
          },
          {
            "expect": {
              "solid": [
                [
                  0.0,
                  0.3,
                  0.0
                ]
              ],
              "tall": [
                0.3,
                1.1
              ]
            }
          },
          {
            "expect": {
              "piece": 1,
              "alive": false,
              "can": [
                "solid"
              ]
            }
          },
          {
            "take": 1
          },
          {
            "expect": {
              "open": [
                [
                  0.0,
                  2.0,
                  0.0
                ]
              ],
              "tall": [
                0.3,
                1.1
              ]
            }
          }
        ]
      },
      {
        "name": "a tiny cannot saw through its trunk",
        "size": 0.017,
        "steps": [
          {
            "refused": {
              "cut": {
                "at": [
                  0.0,
                  0.6,
                  0.0
                ]
              }
            }
          },
          {
            "expect": {
              "solid": [
                [
                  0.0,
                  2.0,
                  0.0
                ]
              ],
              "tall": [
                3.4,
                4.6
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