```json
{
  "does": "A slender silver birch, four metres tall, standing on a flared root foot. Its white, black-flecked trunk rises straight and clear of branches to about two and a half metres, then thins into a small, airy crown of drooping twigs and pale green leaves. A person can saw through it low down and carry off the trunk as one long, round, straight piece of timber, leaving a short stump in the ground.",
  "cannot": [],
  "tests": {
    "cases": [
      {
        "name": "it stands four metres tall on a solid trunk",
        "scale": 1,
        "steps": [
          { "expect": { "tall": [3.4, 4.6], "solid": [[0, 1.0, 0], [0, 2.0, 0]], "open": [[0.6, 1.0, 0], [0, 1.0, 0.6]], "can": ["solid"] } }
        ]
      },
      {
        "name": "a person saws it off low and the trunk comes away whole",
        "scale": 1,
        "size": 1.7,
        "steps": [
          { "cut": { "at": [0, 0.6, 0] } },
          { "expect": { "tall": [0.3, 1.1], "solid": [[0, 0.3, 0]] } },
          { "expect": { "piece": 1, "alive": false, "can": ["solid"] } },
          { "take": 1 },
          { "expect": { "tall": [0.3, 1.1], "open": [[0, 2.0, 0]] } }
        ]
      },
      {
        "name": "a tiny cannot saw through its trunk",
        "scale": 1,
        "size": 0.017,
        "steps": [
          { "refused": { "cut": { "at": [0, 0.6, 0] } } },
          { "expect": { "tall": [3.4, 4.6], "solid": [[0, 2.0, 0]] } }
        ]
      }
    ]
  }
}
```