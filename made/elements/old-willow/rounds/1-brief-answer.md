```json
{
  "does": "An old weeping willow in full leaf, about seven metres tall: a thick, gnarled trunk with roots spreading at its foot, and heavy boughs arching out. Long leafy strands hang from them almost to the ground in a wide curtain. A person can step through the curtain and stand in the shade under the boughs. The trunk and boughs are solid wood that can be sawn through and carried off. It is still and finished: it never grows, never changes and needs no water.",
  "cannot": [],
  "tests": {
    "cases": [
      {
        "name": "it stands whole, with room for a person under its boughs",
        "scale": 1,
        "size": 1.7,
        "steps": [
          {
            "expect": {
              "alive": false,
              "can": ["solid"],
              "tall": [5, 10],
              "solid": [[0, 1, 0]],
              "open": [[2.2, 0.9, 0], [2.2, 1.8, 0], [-2.2, 1.8, 0], [0, 1.8, 2.2], [0, 1.8, -2.2]]
            }
          },
          { "guest": { "at": [2.2, 0, 0], "size": 1.7, "stay": 5 } },
          { "expect": { "tall": [5, 10], "solid": [[0, 1, 0]] } }
        ]
      },
      {
        "name": "on dry ground it never changes",
        "scale": 1,
        "steps": [
          { "wait": 60 },
          { "expect": { "alive": false, "grew": [-0.01, 0.01], "tall": [5, 10], "solid": [[0, 1, 0]] } }
        ]
      },
      {
        "name": "in a puddle it never changes either",
        "scale": 1,
        "wet": true,
        "steps": [
          { "wait": 60 },
          { "expect": { "alive": false, "grew": [-0.01, 0.01], "tall": [5, 10], "solid": [[0, 1, 0]] } }
        ]
      },
      {
        "name": "its trunk can be sawn through and the tree carried off",
        "scale": 1,
        "steps": [
          { "cut": { "at": [0, 0.6, 0] } },
          { "expect": { "piece": 1, "alive": false, "can": ["solid"] } },
          { "take": 1 },
          { "wait": 5 },
          { "expect": { "tall": [0.3, 1.5], "open": [[0, 2.5, 0]], "solid": [[0, 0.3, 0]] } }
        ]
      }
    ]
  }
}
```