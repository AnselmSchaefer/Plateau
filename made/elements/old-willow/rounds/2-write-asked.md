Make this standalone composable Plateau element: An old weeping willow in full leaf, as a still, finished tree: it never grows, changes or needs water. A person can stand under its hanging branches, and its trunk and boughs are solid wood that can be sawn and carried.

## Its brief

This is agreed with whoever asked. It is held to every form and param by its name, and every test is run on it. None of it is yours to change: if a test seems wrong, make what it asks for.

```json
{
  "asked": "",
  "does": "An old weeping willow in full leaf, about seven metres tall: a thick, gnarled trunk with roots spreading at its foot, and heavy boughs arching out. Long leafy strands hang from them almost to the ground in a wide curtain. A person can step through the curtain and stand in the shade under the boughs. The trunk and boughs are solid wood that can be sawn through and carried off. It is still and finished: it never grows, never changes and needs no water.",
  "tests": {
    "cases": [
      {
        "name": "it stands whole, with room for a person under its boughs",
        "steps": [
          {
            "expect": {
              "alive": false,
              "solid": [
                [
                  0.0,
                  1.0,
                  0.0
                ]
              ],
              "open": [
                [
                  2.2,
                  0.9,
                  0.0
                ],
                [
                  2.2,
                  1.8,
                  0.0
                ],
                [
                  -2.2,
                  1.8,
                  0.0
                ],
                [
                  0.0,
                  1.8,
                  2.2
                ],
                [
                  0.0,
                  1.8,
                  -2.2
                ]
              ],
              "tall": [
                5.0,
                10.0
              ],
              "can": [
                "solid"
              ]
            }
          },
          {
            "guest": {
              "at": [
                2.2,
                0.0,
                0.0
              ],
              "size": 1.7,
              "stay": 5.0
            }
          },
          {
            "expect": {
              "solid": [
                [
                  0.0,
                  1.0,
                  0.0
                ]
              ],
              "tall": [
                5.0,
                10.0
              ]
            }
          }
        ]
      },
      {
        "name": "on dry ground it never changes",
        "steps": [
          {
            "wait": 60.0
          },
          {
            "expect": {
              "alive": false,
              "solid": [
                [
                  0.0,
                  1.0,
                  0.0
                ]
              ],
              "tall": [
                5.0,
                10.0
              ],
              "grew": [
                -0.01,
                0.01
              ]
            }
          }
        ]
      },
      {
        "name": "in a puddle it never changes either",
        "wet": true,
        "steps": [
          {
            "wait": 60.0
          },
          {
            "expect": {
              "alive": false,
              "solid": [
                [
                  0.0,
                  1.0,
                  0.0
                ]
              ],
              "tall": [
                5.0,
                10.0
              ],
              "grew": [
                -0.01,
                0.01
              ]
            }
          }
        ]
      },
      {
        "name": "its trunk can be sawn through and the tree carried off",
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
            "wait": 5.0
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
              "open": [
                [
                  0.0,
                  2.5,
                  0.0
                ]
              ],
              "tall": [
                0.3,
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