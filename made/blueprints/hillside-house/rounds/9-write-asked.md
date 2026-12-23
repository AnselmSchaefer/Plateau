Draw up a Plateau blueprint: A home in the hill for one, behind the steps I built. You come up the steps and over the landing to a round door. Behind it a short hall, and then one good room under the turf: a stone hearth with a chimney that comes out in the grass, a bed in a nook with a wooden edge, a long shelf, a bench by the fire, and a window beside the door that looks down the hill to the sea. A stone floor, and lamps enough to see by. From outside there should be only a stone front with the door and the window in it, and the chimney, and grass over all the rest. I build it myself, so no more digging than it needs.

It is built by someone 1700 mm tall (`builder`).

## The site

The ground's height above the origin, in mm, each metre. `x` goes across, `z` into the ground behind the origin (less) and before it (more); `-`: no ground.

```
     z\x  -8000  -7000  -6000  -5000  -4000  -3000  -2000  -1000      0   1000   2000   3000   4000   5000   6000   7000   8000
  -16000  12560  12750  12980  13220  13410  13590  13680  13780  13850  13920  14000  14060  14130  14190  14330  14470  14600
  -15000  11400  11590  11820  12000  12250  12390  12530  12560  12620  12780  12740  12820  12900  12950  13050  13140  13360
  -14000  10250  10470  10700  10860  11080  11200  11270  11400  11470  11470  11520  11580  11690  11720  11830  12010  12190
  -13000   9160   9390   9560   9740   9940  10030  10050  10220  10270  10280  10340  10380  10490  10530  10670  10830  11060
  -12000   8200   8360   8490   8600   8800   8940   8900   9040   9100   9200   9210   9200   9240   9400   9590   9780   9840
  -11000   7170   7280   7460   7560   7750   7870   7890   7970   8010   8070   8100   8140   8120   8320   8460   8610   8750
  -10000   6170   6310   6430   6580   6750   6830   6890   6970   7030   6990   7080   7090   7070   7280   7390   7500   7650
   -9000   5240   5430   5530   5660   5790   5830   5890   5980   6050   6030   6030   6090   6110   6220   6330   6430   6570
   -8000   4410   4570   4680   4780   4900   4980   5010   5060   5090   5090   5100   5100   5140   5250   5360   5420   5550
   -7000   3690   3770   3870   3970   4050   4130   4130   4160   4200   4190   4190   4210   4240   4320   4360   4420   4540
   -6000   3030   3080   3140   3140   3260   3320   3310   3400   3370   3340   3310   3300   3430   3420   3440   3530   3590
   -5000   2350   2380   2400   2430   2500   2530   2560   2560   2530   2560   2490   2480   2510   2600   2630   2670   2790
   -4000   1780   1760   1780   1800   1810   1830   1850   1800   1790   1800   1760   1710   1690   1800   1830   1890   1980
   -3000   1350   1260   1270   1300   1240   1230   1230   1090   1070   1020   1080   1050    960   1020   1080   1150   1220
   -2000    880    790    740    700    660    630    620    550    500    470    410    390    340    350    410    500    590
   -1000    540    390    320    270    230    160    140      0      0    450   -100   -140   -180   -170   -120    -10     30
       0    150     40    -40   -110   -200   -210   -280      0      0      0   -530   -580   -590   -620   -590   -540   -400
    1000    -60   -230   -330   -450   -520   -550   -570   -680   -600   -760   -850   -890   -940   -940   -940   -930   -810
    2000   -270   -450   -570   -680   -740   -790   -790   -920   -800  -1050  -1120  -1180  -1280  -1230  -1250  -1210  -1180
    3000   -460   -590   -710   -870   -930   -970  -1000  -1120  -1230  -1320  -1420  -1470  -1480  -1490  -1460  -1460  -1440
    4000   -660   -790   -860   -910  -1000  -1100  -1190  -1290  -1390  -1480  -1540  -1610  -1660  -1670  -1670  -1700  -1700
    5000   -790   -920   -980  -1030  -1120  -1220  -1320  -1370  -1480  -1620  -1690  -1730  -1790  -1870  -1870  -1890  -1890
    6000   -860   -980  -1080  -1170  -1250  -1310  -1390  -1440  -1560  -1760  -1820  -1900  -1970  -2080  -2070  -2050  -1990
    7000   -940  -1020  -1120  -1250  -1360  -1410  -1500  -1550  -1680  -1780  -1930  -2040  -2070  -2140  -2170  -2150  -2120
```

What it is of, down from its surface at x = 0:

- at z = -12000: stone from there on
- at z = -8000: stone from there on
- at z = -5000: 100 mm of grass, 700 mm of soil, stone from there on
- at z = -2000: 100 mm of grass, 700 mm of soil, stone from there on
- at z = 0: 400 mm of stone, 100 mm of grass, 700 mm of soil, stone from there on
- at z = 3000: 100 mm of grass, 700 mm of soil, stone from there on

What stands there, each by the box about it:

- Post Lantern: [-1230, -180, -585] to [-565, 2260, 231], their own

## What it goes around

hill-stairs is built there already, by hand, at this very origin. Three stone steps up to a landing let into a slope, with a post lantern at its left and a low wall to sit on at its right, for a way in behind it.

```
{"id":"dig-1","work":{"dig":{"box":{"hi":[1100,2400,100],"lo":[-1100,-200,-2000]}}}}
{"id":"dig-2","work":{"dig":{"box":{"hi":[1000,1000,2000],"lo":[-1000,-800,100]}}}}
{"id":"put-3","work":{"add":{"of":"stone","what":{"box":{"hi":[1100,0,0],"lo":[-1100,-700,-2000]}}}}}
{"id":"put-4","work":{"add":{"of":"stone","what":{"box":{"hi":[900,-200,400],"lo":[-900,-1300,0]}}}}}
{"id":"put-5","work":{"add":{"of":"stone","what":{"box":{"hi":[900,-400,800],"lo":[-900,-1300,400]}}}}}
{"id":"put-6","work":{"add":{"of":"stone","what":{"box":{"hi":[900,-600,1200],"lo":[-900,-1300,800]}}}}}
{"id":"put-7","work":{"add":{"of":"stone","what":{"box":{"hi":[700,-800,2000],"lo":[-700,-1300,1200]}}}}}
{"id":"put-8","work":{"add":{"of":"stone","what":{"box":{"hi":[1100,450,-100],"lo":[800,0,-1900]}}}}}
{"id":"lantern-9","work":{"place":{"at":[-850,0,-300],"module":"lantern","seed":3,"turn":-21.243999481201172}}}
```

Make it the first step of yours, so that it is found there, and built first where it is not: `{"id": "hill-stairs", "work": {"build": {"blueprint": "hill-stairs", "at": [0, 0, 0]}}}`. What it made must still be there when everything is built: nothing of yours may dig into it.

## What there is to set down or fit

By these names, and nothing else:

- `amphibian`: An amphibious car: wheels, a hull and a propeller, and no rule written for it. [-720, 340, -1540] to [720, 1140, 1560] about its own origin, 721 kg, control, moves, one sitting in it looks to -Z
- `bench`: A garden bench: a long plank seat on two pairs of legs, with a slatted back, all of wood. [-800, 0, -204] to [800, 911, 271] about its own origin, 33 kg, one sitting in it looks to -Z
- `boat`: Standalone procedural wooden rowboat. [-692, 0, -1630] to [692, 645, 1627] about its own origin, 536 kg, control, moves, one sitting in it looks to +Z
- `branch-platform`: A tiny deck. [-55, 0, -45] to [55, 14, 45] about its own origin, 0 kg
- `bridge`: Standalone walkable arched timber footbridge. [-880, -320, -2660] to [880, 479, 2660] about its own origin, 1977 kg
- `car`: A small wooden car: four wheels and a motor, and no rule written about cars. [-670, 330, -1540] to [670, 1060, 1500] about its own origin, 379 kg, control, moves, one sitting in it looks to -Z
- `cart`: A two-wheeled handcart: a plank bed with low sides on an axle and two spoked wheels, a little caster wheel at its front to stand on, and two shafts reaching bac [-468, 3, -647] to [468, 908, 1048] about its own origin, 38 kg, control, moves
- `copter`: A one-seat quadcopter: a light frame on skids, four rotors, a motor, and no rule written about flying. [-1320, 0, -1320] to [1320, 1080, 1320] about its own origin, 135 kg, control, moves, one sitting in it looks to -Z
- `crank`: A hand crank on a post: a generator to power things. [-160, -160, -160] to [160, 1155, 160] about its own origin, 99 kg, moves
- `growing-oak`: A rooted acorn. [-41, -200, -39] to [41, 89, 39] about its own origin, 0 kg, grows, lifecycle
- `hanging-rope`: A rope for the tiny, hooked over the edge of what it hangs from. [-12, 0, -2] to [2, 194, 2] about its own origin, 0 kg, climb
- `hobbit-door`: Standalone door in a frame, round unless made for an opening. [-1130, -240, -200] to [1130, 2180, 120] about its own origin, 473 kg, moves
- `jetkart`: A jet kart: a low wooden platform on three free wheels, pushed by a jet, and no rule written about jets. [-420, 250, -950] to [420, 780, 1250] about its own origin, 180 kg, control, moves, one sitting in it looks to -Z
- `lamp`: A charged brass work lamp. [-180, 0, -180] to [180, 560, 180] about its own origin, 35 kg, lifecycle, moves, use, light from [0, 390, 0] that goes out by itself after 5 s
- `lantern`: Standalone interactive swaying post lantern. [-220, -180, -220] to [220, 2260, 484] about its own origin, 137 kg, moves, light from [0, 1750, 460]
- `log`: Standalone felled log. [-996, 0, -156] to [996, 311, 156] about its own origin, 81 kg
- `pillar`: Standalone carved stone cairn / pillar. [-452, -10, -427] to [428, 2050, 453] about its own origin, 2540 kg
- `plane`: A wood-and-fabric ultralight: wings and a propeller, and no rule written about flying. [-6400, 7, -2130] to [6400, 2080, 3900] about its own origin, 164 kg, control, moves, one sitting in it looks to -Z
- `rope`: A hank of rope, to tie things together. [-701, 0, -57] to [621, 100, 57] about its own origin, 6 kg
- `sailboat`: A small sailboat: a hull, a sail and a rudder, and no motor. [-590, 0, -1450] to [590, 600, 1450] about its own origin, 307 kg, control, moves, one sitting in it looks to -Z
- `seed`: I1's seed germinates once after a fixed delay. [-38, 0, -38] to [38, 92, 38] about its own origin, 0 kg, lifecycle
- `sign`: Standalone wooden sign for a wall. [-500, -300, -10] to [500, 300, 50] about its own origin, 22 kg
- `sled`: A hand sled with a lead rope, pulled along by whoever takes its lead. [-280, 4, -662] to [280, 261, 550] about its own origin, 14 kg
- `spreading-oak`: A remix of the oak tree: the same oak, and over wet ground it goes on to put out one more bough, low and to the east, with its leaves. [-1383, -262, -1259] to [1249, 4451, 1308] about its own origin, 721 kg, grows, lifecycle
- `strider`: A four-legged strider: a wooden body on four legs a small motor drives, and no rule written about walking. [-500, 640, -1000] to [500, 1160, 780] about its own origin, 327 kg, control, moves, one sitting in it looks to -Z
- `tiny-house`: A one-room house for the tiny, 4 cm square and 3.4 cm to the ridge. [-23, 0, -23] to [23, 34, 23] about its own origin, 0 kg
- `tree`: Standalone procedural oak tree element. [-1383, -262, -1259] to [1249, 4451, 1308] about its own origin, 721 kg, moves
- `water-gauge`: A staff gauge with sixteen enamel marks. [-52, 0, -25] to [52, 860, 33] about its own origin, 4 kg, lifecycle
- `wick`: A cotton wick on a glazed stand. [-100, 0, -70] to [100, 568, 135] about its own origin, 6 kg, lifecycle
- `oak-hollow-door`: Cozy carved woodland arch doorway fitted to an oak hollow opening. [-1475, -130, -1514] to [1434, 2914, 313] about its own origin, 2558 kg, moves, light from [540, 2095, -1380]
- `old-willow`: An old weeping willow in full leaf. [-2754, -300, -2521] to [2813, 7304, 2740] about its own origin, 2721 kg
- `willow`: A weeping willow that grows only while its foot stands in water. [-71, -201, -82] to [73, 360, 44] about its own origin, 0 kg, grows, lifecycle

## What it looks like

Read them with your Read tool, before you draw anything up:

- `made/blueprints/hillside-house/pictures/before-outside.png`: before, from before it
- `made/blueprints/hillside-house/pictures/before-above.png`: before, from above, looking down into the hill

## What there is of it

```json
{
  "name": "a home behind the hill-stairs",
  "does": "Up the steps and over the landing to a stone front with a lintel over a round door, and a window. A short round hall with a lamp in a niche leads to one room under the turf: stone floor, a small dome, a raised stone hearth in a niche with a mantel and a flue up to a stone chimney in the grass, a bench by the fire, a box bed with a wooden edge in a low nook, a long shelf on the back wall, and lamps. Grass over all the rest.",
  "builder": 1700,
  "keep": {
    "the hillside behind the room": {
      "lo": [
        -2000,
        3600,
        -10000
      ],
      "hi": [
        2000,
        7000,
        -9200
      ]
    }
  },
  "steps": [
    {
      "id": "hill-stairs",
      "work": {
        "build": {
          "blueprint": "13aa30ea967dc835da54b2808a84aed6cc60fa07312fd6187b4bf6112a868294",
          "at": [
            0,
            0,
            0
          ]
        }
      }
    },
    {
      "id": "whole-hill",
      "work": {
        "survey": [
          {
            "at": [
              0,
              4000,
              -8500
            ],
            "is": "solid"
          },
          {
            "at": [
              2600,
              2000,
              -8000
            ],
            "is": "stone"
          }
        ]
      }
    },
    {
      "id": "porch-mouth",
      "work": {
        "dig": {
          "box": {
            "lo": [
              -1100,
              0,
              -2300
            ],
            "hi": [
              1100,
              1300,
              -1910
            ]
          }
        }
      }
    },
    {
      "id": "front-ground",
      "work": {
        "dig": {
          "box": {
            "lo": [
              -2000,
              -100,
              -3200
            ],
            "hi": [
              2000,
              1300,
              -2000
            ]
          }
        }
      }
    },
    {
      "id": "wall-left",
      "work": {
        "add": {
          "of": "stone",
          "what": {
            "box": {
              "lo": [
                -2000,
                -100,
                -3200
              ],
              "hi": [
                -1100,
                2700,
                -2000
              ]
            }
          }
        }
      }
    },
    {
      "id": "wall-right",
      "work": {
        "add": {
          "of": "stone",
          "what": {
            "box": {
              "lo": [
                1100,
                -100,
                -3200
              ],
              "hi": [
                2000,
                2700,
                -2000
              ]
            }
          }
        }
      }
    },
    {
      "id": "wall-door",
      "work": {
        "add": {
          "of": "stone",
          "what": {
            "box": {
              "lo": [
                -1100,
                -100,
                -3200
              ],
              "hi": [
                1100,
                2700,
                -2500
              ]
            }
          }
        }
      }
    },
    {
      "id": "lintel",
      "work": {
        "add": {
          "of": "stone",
          "what": {
            "box": {
              "lo": [
                -1000,
                2250,
                -2550
              ],
              "hi": [
                1000,
                2450,
                -2350
              ],
              "round": 40
            }
          }
        }
      }
    },
    {
      "id": "porch-floor",
      "work": {
        "add": {
          "of": "stone",
          "what": {
            "box": {
              "lo": [
                -1100,
                -100,
                -2500
              ],
              "hi": [
                1100,
                0,
                -2000
              ]
            }
          }
        }
      }
    },
    {
      "id": "mound",
      "work": {
        "add": {
          "of": "grass",
          "what": {
            "box": {
              "lo": [
                -1800,
                700,
                -5600
              ],
              "hi": [
                1800,
                3000,
                -3200
              ],
              "round": 600,
              "blend": 500
            }
          }
        }
      }
    },
    {
      "id": "turf-on-wall",
      "work": {
        "add": {
          "of": "grass",
          "what": {
            "box": {
              "lo": [
                -2000,
                2700,
                -3400
              ],
              "hi": [
                2000,
                2900,
                -2600
              ],
              "round": 90
            }
          }
        }
      }
    },
    {
      "id": "bank-left",
      "work": {
        "add": {
          "of": "grass",
          "what": {
            "box": {
              "lo": [
                -3000,
                0,
                -3600
              ],
              "hi": [
                -1900,
                2700,
                -2300
              ],
              "round": 550,
              "blend": 500
            }
          }
        }
      }
    },
    {
      "id": "bank-right",
      "work": {
        "add": {
          "of": "grass",
          "what": {
            "box": {
              "lo": [
                1900,
                0,
                -3600
              ],
              "hi": [
                3000,
                2700,
                -2300
              ],
              "round": 550,
              "blend": 500
            }
          }
        }
      }
    },
    {
      "id": "chimney-hole",
      "work": {
        "dig": {
          "box": {
            "lo": [
              -2700,
              3000,
              -7000
            ],
            "hi": [
              -1900,
              4800,
              -6200
            ]
          }
        }
      }
    },
    {
      "id": "chimney-stack",
      "work": {
        "add": {
          "of": "stone",
          "what": {
            "box": {
              "lo": [
                -2700,
                3000,
                -7000
              ],
              "hi": [
                -1900,
                4700,
                -6200
              ]
            }
          }
        }
      }
    },
    {
      "id": "hall",
      "work": {
        "dig": {
          "box": {
            "lo": [
              -650,
              -300,
              -5900
            ],
            "hi": [
              650,
              2200,
              -2000
            ],
            "round": 650
          }
        }
      }
    },
    {
      "id": "hall-niche",
      "work": {
        "dig": {
          "box": {
            "lo": [
              -1050,
              900,
              -4400
            ],
            "hi": [
              -450,
              1550,
              -3800
            ],
            "round": 100
          }
        }
      }
    },
    {
      "id": "room",
      "work": {
        "dig": {
          "box": {
            "lo": [
              -2000,
              -100,
              -9000
            ],
            "hi": [
              2000,
              2400,
              -5800
            ],
            "round": 200
          }
        }
      }
    },
    {
      "id": "dome",
      "work": {
        "dig": {
          "ball": {
            "at": [
              0,
              1500,
              -7400
            ],
            "radius": 1300
          }
        }
      }
    },
    {
      "id": "bed-nook",
      "work": {
        "dig": {
          "box": {
            "lo": [
              1700,
              200,
              -8800
            ],
            "hi": [
              3100,
              1500,
              -6700
            ],
            "round": 200
          }
        }
      }
    },
    {
      "id": "hearth-niche",
      "work": {
        "dig": {
          "box": {
            "lo": [
              -2600,
              -100,
              -7200
            ],
            "hi": [
              -1800,
              1300,
              -6000
            ],
            "round": 100
          }
        }
      }
    },
    {
      "id": "window",
      "work": {
        "dig": {
          "box": {
            "lo": [
              1450,
              1000,
              -5900
            ],
            "hi": [
              1850,
              1500,
              -1850
            ]
          }
        }
      }
    },
    {
      "id": "flue",
      "work": {
        "dig": {
          "column": {
            "foot": [
              -2300,
              1100,
              -6600
            ],
            "radius": 180,
            "tall": 3800
          }
        }
      }
    },
    {
      "id": "room-floor",
      "work": {
        "add": {
          "of": "stone",
          "what": {
            "box": {
              "lo": [
                -2000,
                -100,
                -9000
              ],
              "hi": [
                2000,
                0,
                -5800
              ]
            }
          }
        }
      }
    },
    {
      "id": "hall-floor",
      "work": {
        "add": {
          "of": "stone",
          "what": {
            "box": {
              "lo": [
                -650,
                -300,
                -5800
              ],
              "hi": [
                650,
                0,
                -2000
              ]
            }
          }
        }
      }
    },
    {
      "id": "hearthstone",
      "work": {
        "add": {
          "of": "stone",
          "what": {
            "box": {
              "lo": [
                -2600,
                -100,
                -7200
              ],
              "hi": [
                -1700,
                200,
                -6000
              ]
            }
          }
        }
      }
    },
    {
      "id": "mantel",
      "work": {
        "add": {
          "of": "stone",
          "what": {
            "box": {
              "lo": [
                -2100,
                1300,
                -7300
              ],
              "hi": [
                -1600,
                1460,
                -5900
              ]
            }
          }
        }
      }
    },
    {
      "id": "bed-boards",
      "work": {
        "add": {
          "of": "wood",
          "what": {
            "box": {
              "lo": [
                2000,
                200,
                -8800
              ],
              "hi": [
                3100,
                350,
                -6700
              ]
            }
          }
        }
      }
    },
    {
      "id": "mattress",
      "work": {
        "add": {
          "of": "moss",
          "what": {
            "box": {
              "lo": [
                2000,
                350,
                -8750
              ],
              "hi": [
                3050,
                450,
                -6750
              ]
            }
          }
        }
      }
    },
    {
      "id": "bed-edge",
      "work": {
        "add": {
          "of": "wood",
          "what": {
            "box": {
              "lo": [
                1850,
                0,
                -8800
              ],
              "hi": [
                2000,
                650,
                -6700
              ]
            }
          }
        }
      }
    },
    {
      "id": "shelf",
      "work": {
        "add": {
          "of": "wood",
          "what": {
            "box": {
              "lo": [
                -1700,
                1300,
                -9100
              ],
              "hi": [
                1500,
                1460,
                -8600
              ]
            }
          }
        }
      }
    },
    {
      "id": "bench",
      "work": {
        "place": {
          "module": "elements/modules/bench.wasm",
          "sha256": "dde304c05cf723fdbe5f32ba06132daa11e5bd4b7ba0c4d51cc1355c7a8715de",
          "at": [
            -1000,
            0,
            -6600
          ],
          "turn": 90.0
        }
      }
    },
    {
      "id": "hall-lamp",
      "work": {
        "place": {
          "module": "elements/modules/lamp.wasm",
          "sha256": "9d30a42d8ce5c5a6d7b6cd6f1375e18d866cf18217d6bf6de00e48ac31565232",
          "at": [
            -850,
            900,
            -4100
          ]
        }
      }
    },
    {
      "id": "mantel-lamp",
      "work": {
        "place": {
          "module": "elements/modules/lamp.wasm",
          "sha256": "9d30a42d8ce5c5a6d7b6cd6f1375e18d866cf18217d6bf6de00e48ac31565232",
          "at": [
            -1800,
            1460,
            -6600
          ]
        }
      }
    },
    {
      "id": "shelf-lamp",
      "work": {
        "place": {
          "module": "elements/modules/lamp.wasm",
          "sha256": "9d30a42d8ce5c5a6d7b6cd6f1375e18d866cf18217d6bf6de00e48ac31565232",
          "at": [
            1100,
            1460,
            -8800
          ]
        }
      }
    },
    {
      "id": "bed-lamp",
      "work": {
        "place": {
          "module": "elements/modules/lamp.wasm",
          "sha256": "9d30a42d8ce5c5a6d7b6cd6f1375e18d866cf18217d6bf6de00e48ac31565232",
          "at": [
            1650,
            0,
            -6400
          ]
        }
      }
    },
    {
      "id": "door",
      "work": {
        "fit": {
          "module": "elements/modules/hobbit-door.wasm",
          "sha256": "df36356a6e1cd84129947e1bfdf932bc24c55e034df7fd14b86df86e9bd3fad2",
          "from": [
            0,
            1600,
            -1000
          ],
          "in": [
            0,
            1100,
            -3000
          ]
        }
      }
    }
  ],
  "checks": [
    {
      "name": "one comes up the steps, through the door and to the bedside",
      "walk": {
        "size": 1700,
        "through": [
          [
            0,
            -1000,
            2500
          ],
          [
            0,
            0,
            -1200
          ],
          [
            0,
            0,
            -3000
          ],
          [
            0,
            0,
            -6400
          ],
          [
            1500,
            0,
            -7600
          ]
        ]
      }
    },
    {
      "name": "nothing stands between the landing and the porch",
      "is": [
        {
          "at": [
            0,
            300,
            -2000
          ],
          "is": "open"
        },
        {
          "at": [
            -800,
            300,
            -2000
          ],
          "is": "open"
        },
        {
          "at": [
            800,
            300,
            -2000
          ],
          "is": "open"
        },
        {
          "at": [
            0,
            300,
            -2050
          ],
          "is": "open"
        }
      ]
    },
    {
      "name": "the hall and the room have earth over them",
      "is": [
        {
          "at": [
            0,
            2600,
            -5000
          ],
          "is": "solid"
        },
        {
          "at": [
            0,
            2000,
            -5000
          ],
          "is": "open"
        },
        {
          "at": [
            0,
            2700,
            -6200
          ],
          "is": "solid"
        },
        {
          "at": [
            0,
            2300,
            -6200
          ],
          "is": "open"
        }
      ]
    },
    {
      "name": "the hall lamp has its niche",
      "is": [
        {
          "at": [
            -850,
            1500,
            -4100
          ],
          "is": "open"
        },
        {
          "at": [
            -850,
            850,
            -4100
          ],
          "is": "solid"
        }
      ]
    },
    {
      "name": "the dome is open over the middle of the room",
      "is": [
        {
          "at": [
            0,
            2700,
            -7400
          ],
          "is": "open"
        }
      ]
    },
    {
      "name": "one sees out of the window",
      "is": [
        {
          "at": [
            1650,
            1250,
            -3000
          ],
          "is": "open"
        },
        {
          "at": [
            1650,
            1250,
            -2000
          ],
          "is": "open"
        }
      ]
    },
    {
      "name": "the chimney draws through a stone stack",
      "is": [
        {
          "at": [
            -2300,
            2500,
            -6600
          ],
          "is": "open"
        },
        {
          "at": [
            -2300,
            4700,
            -6600
          ],
          "is": "open"
        },
        {
          "at": [
            -2600,
            4400,
            -6600
          ],
          "is": "stone"
        }
      ]
    },
    {
      "name": "the bed is soft and has room over it",
      "is": [
        {
          "at": [
            2600,
            400,
            -7700
          ],
          "is": "moss"
        },
        {
          "at": [
            2600,
            1000,
            -7700
          ],
          "is": "open"
        }
      ]
    },
    {
      "name": "the floors are stone",
      "is": [
        {
          "at": [
            0,
            -50,
            -7400
          ],
          "is": "stone"
        },
        {
          "at": [
            0,
            -50,
            -4000
          ],
          "is": "stone"
        },
        {
          "at": [
            0,
            -50,
            -2200
          ],
          "is": "stone"
        }
      ]
    },
    {
      "name": "the front is stone",
      "is": [
        {
          "at": [
            1800,
            2000,
            -2100
          ],
          "is": "stone"
        },
        {
          "at": [
            -1800,
            2000,
            -2100
          ],
          "is": "stone"
        },
        {
          "at": [
            0,
            2500,
            -2600
          ],
          "is": "stone"
        },
        {
          "at": [
            0,
            2350,
            -2450
          ],
          "is": "stone"
        }
      ]
    }
  ]
}
```

It can be built there, and would not look as it is meant to: 

- the step "hall-lamp": its light goes out by itself after 5 s
- the step "mantel-lamp": its light goes out by itself after 5 s
- the step "shelf-lamp": its light goes out by itself after 5 s
- the step "bed-lamp": its light goes out by itself after 5 s

Answer with the whole blueprint again, put right, in one ```json block.