```json
{
  "does": "A squat four-wheeled rock breaker, painted iron on a heavy chassis, with one driver's seat behind a steel arm that carries a heavy pick out in front. One person sits in it and drives it slowly over rough grass and stony ground. While they work it, the pick swings down about once a second and hews a hole half a metre across out of rock or earth in front of it, enough to cut a room out of a cliff. It runs on a tank of its own that holds enough to dig a whole cellar, and it is filled again by feeding it wood.",
  "cannot": [
    { "asked": "burns wood", "why": "there is no heat or fire here", "instead": "its tank is filled by feeding it wood, and the motor and the pick draw on it until it is empty" },
    { "asked": "the noise of a pick on rock", "why": "an element makes no sound", "instead": "the arm visibly rises and drops with each stroke" },
    { "asked": "hews any solid rock", "why": "the engine decides what each stroke may take, by its material, its owner and the world's rule book", "instead": "it hews wherever the world lets a pick break stone and earth" }
  ],
  "tests": {
    "cases": [
      {
        "name": "it is a machine one can sit in, drive and hew with",
        "scale": 1,
        "steps": [
          { "expect": { "tall": [1.0, 3.5], "can": ["seat", "control", "moves", "hew", "tank", "solid"] } }
        ]
      },
      {
        "name": "placed small, it is still a whole machine",
        "scale": 0.25,
        "size": 0.4,
        "steps": [
          { "expect": { "tall": [1.0, 3.5], "can": ["seat", "control", "moves", "hew", "tank"] } }
        ]
      },
      {
        "name": "standing still, it stays whole and in one form",
        "scale": 1,
        "steps": [
          { "wait": 10 },
          { "expect": { "alive": false, "grew": [-0.05, 0.05], "can": ["hew", "tank"] } }
        ]
      }
    ]
  }
}
```