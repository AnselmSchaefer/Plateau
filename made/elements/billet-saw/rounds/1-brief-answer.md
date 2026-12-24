```json
{
  "does": "A sturdy waist-high wooden trestle with a long open bed and a circular saw at its middle. Lay a piece of wood lengthwise in the bed, up to two and a half metres long. While its shaft is coupled to something that turns, such as a water wheel up to two metres off, it cuts the wood into billets forty centimetres long. Without a turning shaft it stands still, and so does whatever lies in it.",
  "cannot": [
    { "asked": "cuts only logs and timber", "why": "a mill knows what lies in its bed by material and size alone", "instead": "anything made of wood that fits the bed is cut into billets, a wooden chair as well as a log" },
    { "asked": "turns the saw blade visibly as it cuts", "why": "an element is not told whether its shaft is turning", "instead": "the blade sits ready at the bed's middle, and the cut billets show the work" },
    { "asked": "a sound of sawing and sawdust flying", "why": "there is no sound, and the waste of each cut is not left as anything", "instead": "each cut wastes a thin kerf of the wood's length" }
  ],
  "tests": {
    "cases": [
      {
        "name": "it stands as a waist-high bed that mills by a shaft",
        "scale": 1,
        "steps": [
          { "expect": { "can": ["mill", "shaft", "solid"], "tall": [0.6, 1.6], "open": [[0, 2.2, 0]] } }
        ]
      },
      {
        "name": "a tiny finds the same machine at its own size",
        "scale": 0.01,
        "size": 0.017,
        "steps": [
          { "wait": 2 },
          { "expect": { "can": ["mill", "shaft", "solid"], "tall": [0.6, 1.6] } }
        ]
      }
    ]
  }
}
```