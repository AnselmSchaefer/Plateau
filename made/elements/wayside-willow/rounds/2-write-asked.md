Make this standalone composable Plateau element: It grows in dry ground as well as in wet: it no longer waits for water. All else stays as it is, how fast it grows and what becomes of it when it is sawn.

## Its brief

This is agreed with whoever asked. It is held to every form and param by its name, and every test is run on it. None of it is yours to change: if a test seems wrong, make what it asks for.

```json
{
  "asked": "",
  "does": "A weeping willow planted as a cutting that grows in dry ground just as it does with its foot in water. Every `patience` seconds it grows one stage: first a slender young willow, then a full weeping willow about 3.2 m tall, whose long leafy strands hang almost to the ground and can be walked through. The tiny can climb the trunk of the young and the full willow. Sawn down low, its rooted stump puts up fresh shoots after the next step, wet or dry, and the piece sawn off is only wood.",
  "params": [
    {
      "name": "patience",
      "low": 1.0,
      "high": 60.0,
      "initial": 2.0,
      "means": "seconds between its growth steps"
    }
  ],
  "forms": [
    {
      "name": "a cutting",
      "when": "planted"
    },
    {
      "name": "a young willow",
      "when": "a cutting has grown one step"
    },
    {
      "name": "a weeping willow",
      "when": "a young willow has grown one step"
    },
    {
      "name": "a willow stump",
      "when": "a young or weeping willow is sawn down low; the rooted piece left standing becomes this"
    },
    {
      "name": "a sprouting stump",
      "when": "a willow stump has grown one step"
    }
  ],
  "tests": {
    "cases": [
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
      },
      {
        "name": "in dry ground the cutting grows into a young willow, then a weeping willow",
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
        "name": "a young willow in dry ground grows into a weeping willow",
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
            "wait": 3.0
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
        "name": "sawn low in dry ground, its stump sprouts and what was cut off is only wood",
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
        "name": "the young willow sawn down in dry ground sprouts from its stump",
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
    ],
    "changed": [
      {
        "name": "in dry ground the cutting waits",
        "why": "it no longer waits for water: in dry ground the cutting now grows as fast as in wet ground"
      },
      {
        "name": "a young willow in dry ground grows no further",
        "why": "in dry ground a young willow now grows into a weeping willow"
      },
      {
        "name": "sawn low in dry ground, its stump waits",
        "why": "in dry ground a sawn stump now sprouts just as a wet one does"
      }
    ]
  }
}
```

## What it is made from

Begin from this source, and change what the brief asks for and nothing else:

```rust
//! A weeping willow that grows only while its foot stands in water (`made/elements/willow`).
//!
//! It is planted as a cutting. Each wet step, `patience` seconds apart, adds wood: first a
//! slender young willow, then a full weeping willow about 3.2 m tall to its wood. Its long leafy
//! strands hang almost to the ground. They are not solid, so you walk through them; only the
//! trunk and the full willow's limbs are solid. In dry ground it wakes, finds its foot dry and
//! waits. Sawn down low, the rooted stump keeps its root anchors and, once its foot is wet, puts
//! up fresh shoots from its side below the cut. The piece sawn off keeps no root, so it is only
//! wood. The tiny can climb the trunk of the young and the full willow, from the root collar to
//! its top.
//!
//! Each stage keeps every earlier instance, unchanged and in order, its leaves included, and adds
//! its own after them. A stump's new shoots and their leaves come last of all, after every
//! instance it had when it was sawn. New wood always lies above the ground; only the cutting's
//! first form reaches below it.
use plateau_sdk::{life::*, *};

struct Willow(u64);

/// The root's lowest point: its bottom cap's centre (anchor 3).
const ROOT_TIP: Point = Point { x: 0.0, y: -0.2, z: 0.0 };
/// The root collar: the root's top cap and the stem's foot (anchor 1, where the climb begins).
const COLLAR: Point = Point { x: 0.0, y: 0.03, z: 0.0 };
/// The collar knot's bottom pole (anchor 4): a stump without it has lost its root.
const NECK: Point = Point { x: 0.0, y: -0.03, z: 0.0 };
/// The young willow's top cap and the full willow's top cap (anchor 2, where the climb ends).
const YOUNG_TOP: Point = Point { x: 0.0, y: 1.6, z: 0.0 };
const FULL_TOP: Point = Point { x: 0.0, y: 2.9, z: 0.0 };
/// The highest body revision: the forms are 0 to 6.
const LAST: f32 = 6.0;

// Revisions: 0 a cutting, 1 a young willow, 2 a weeping willow, 3 a willow stump (of a young
// willow), 4 a sprouting stump (of a young willow), 5 a willow stump (of a full willow), 6 a
// sprouting stump (of a full willow).
fn base_stage(rev: u32) -> u32 {
    match rev {
        1 | 3 | 4 => 1,
        2 | 5 | 6 => 2,
        _ => 0,
    }
}

fn sprouted(rev: u32) -> bool {
    matches!(rev, 4 | 6)
}

fn wakes(rev: u32) -> bool {
    matches!(rev, 0 | 1 | 3 | 5)
}

fn trunk(rev: u32) -> Vec<Climb> {
    match rev {
        1 => vec![Climb::new("trunk", COLLAR, YOUNG_TOP, 0.1, 0.0085, 0.1)],
        2 => vec![Climb::new("trunk", COLLAR, FULL_TOP, 0.28, 0.0085, 0.1)],
        _ => vec![],
    }
}

fn along(a: Point, b: Point, t: f32) -> Point {
    a + (b - a) * t
}

fn outward(p: Point) -> Point {
    let l = p.flat_length();
    if l < 1e-3 { point(1.0, 0.0, 0.0) } else { point(p.x / l, 0.0, p.z / l) }
}

/// One hanging strand of leaves: from `top` down `len` metres, drifting a little outward.
fn strand(m: &mut MeshBuilder, top: Point, len: f32, out: Point, width: f32) {
    let n = 6;
    let mut knots = Vec::with_capacity(n + 1);
    for k in 0..=n {
        let t = k as f32 / n as f32;
        let drift = 0.12 * t * (2.0 - t);
        let p = top + point(out.x * drift, -len * t, out.z * drift);
        knots.push((p, width * (1.0 - 0.7 * t), out));
    }
    m.ribbon(&knots, Material::Leaf);
}

/// A small willow leaf at `at`, pointing out along angle `a` and up.
fn leaf(m: &mut MeshBuilder, at: Point, a: f32, long: f32) {
    let (c, s) = (cos(a), sin(a));
    let dir = point(c * 0.6, 0.8, s * 0.6);
    let n = point(-c * 0.8, 0.6, -s * 0.8);
    m.ribbon(&[(at, 0.002, n), (at + dir * (long * 0.5), long * 0.15, n), (at + dir * long, 0.001, n)], Material::Leaf);
}

// The solids, each kept by every later stage.

fn cutting_wood() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.tint(150, 120, 80);
    m.sweep_tube(&[(ROOT_TIP, 0.008), (point(0.01, -0.1, 0.005), 0.012), (COLLAR, 0.018)], 8, true, Material::Wood);
    m.ellipsoid(point(0.0, 0.0, 0.0), point(0.024, 0.03, 0.024), 8, 5, Material::Wood);
    for i in 0..3 {
        let a = 0.5 + i as f32 * TAU / 3.0;
        let (c, s) = (cos(a), sin(a));
        m.sweep_tube(&[(point(0.0, -0.05, 0.0), 0.006), (point(0.08 * c, -0.14, 0.08 * s), 0.003)], 6, true, Material::Wood);
    }
    m.tint(170, 158, 92);
    m.sweep_tube(&[(COLLAR, 0.017), (point(0.005, 0.2, 0.0), 0.014), (point(0.01, 0.36, 0.003), 0.011)], 8, true, Material::Wood);
    m
}

/// The young willow's solid wood: its trunk alone, one piece however it is sawn.
fn young_wood() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.tint(150, 138, 96);
    m.sweep_tube(
        &[
            (point(0.0, 0.04, 0.0), 0.07),
            (point(0.006, 0.45, 0.004), 0.055),
            (point(-0.008, 0.9, 0.006), 0.042),
            (point(0.006, 1.3, -0.004), 0.03),
            (YOUNG_TOP, 0.016),
        ],
        10,
        true,
        Material::Wood,
    );
    m
}

/// The young willow's slender twigs: drawn, not solid, as its leaves are.
fn young_twigs(seed: u64) -> Vec<[(Point, f32); 4]> {
    let mut rng = Seeds::of(seed, 11);
    (0..5)
        .map(|i| {
            let a = 0.7 + i as f32 * TAU / 5.0 + rng.next(-0.2, 0.2);
            let h = 0.9 + 0.13 * i as f32 + rng.next(-0.04, 0.04);
            let r = rng.next(0.45, 0.58);
            let (c, s) = (cos(a), sin(a));
            [
                (point(0.0, h, 0.0), 0.02),
                (point(0.4 * r * c, h + 0.2, 0.4 * r * s), 0.014),
                (point(0.75 * r * c, h + 0.18, 0.75 * r * s), 0.01),
                (point(r * c, h + 0.06, r * s), 0.006),
            ]
        })
        .collect()
}

fn full_limbs(seed: u64) -> Vec<[(Point, f32); 5]> {
    let mut rng = Seeds::of(seed, 12);
    (0..7)
        .map(|i| {
            let a = 0.3 + i as f32 * TAU / 7.0 + rng.next(-0.25, 0.25);
            let h = 1.7 + 0.15 * i as f32 + rng.next(-0.05, 0.05);
            let r = rng.next(1.2, 1.45);
            let (c, s) = (cos(a), sin(a));
            [
                (point(0.0, h, 0.0), 0.075),
                (point(0.25 * r * c, h + 0.32, 0.25 * r * s), 0.055),
                (point(0.55 * r * c, h + 0.5, 0.55 * r * s), 0.038),
                (point(0.82 * r * c, h + 0.48, 0.82 * r * s), 0.025),
                (point(r * c, h + 0.3, r * s), 0.014),
            ]
        })
        .collect()
}

fn full_wood(seed: u64) -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.tint(128, 112, 90);
    m.sweep_tube(
        &[
            (point(0.0, 0.05, 0.0), 0.2),
            (point(0.0, 0.3, 0.0), 0.16),
            (point(0.0, 0.9, 0.0), 0.14),
            (point(0.03, 1.6, 0.02), 0.12),
            (point(0.0, 2.2, 0.0), 0.09),
            (FULL_TOP, 0.05),
        ],
        12,
        true,
        Material::Wood,
    );
    m.tint(138, 120, 94);
    for l in full_limbs(seed) {
        m.sweep_tube(&l, 8, true, Material::Wood);
    }
    m
}

/// A stump's fresh shoots: out of its side below any low cut, then up, clear of the old trunk.
fn sprout_wood() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.tint(150, 160, 80);
    m.sweep_tube(
        &[
            (point(0.02, 0.06, 0.0), 0.028),
            (point(0.13, 0.12, 0.0), 0.024),
            (point(0.25, 0.32, 0.02), 0.018),
            (point(0.31, 0.62, 0.03), 0.013),
            (point(0.33, 0.95, 0.03), 0.008),
        ],
        8,
        true,
        Material::Wood,
    );
    m.sweep_tube(
        &[
            (point(-0.02, 0.07, 0.01), 0.022),
            (point(-0.12, 0.14, 0.03), 0.019),
            (point(-0.22, 0.34, 0.06), 0.014),
            (point(-0.27, 0.6, 0.08), 0.009),
        ],
        8,
        true,
        Material::Wood,
    );
    m
}

// The leaves and twigs, never solid.

fn cutting_leaves(m: &mut MeshBuilder) {
    m.tint(165, 205, 95);
    for i in 0..6 {
        let a = i as f32 * 2.4;
        let at = point(0.008, 0.25 + 0.02 * i as f32, 0.002);
        leaf(m, at, a, 0.06);
    }
}

fn young_leaves(m: &mut MeshBuilder, seed: u64) {
    let mut rng = Seeds::of(seed, 21);
    for b in young_twigs(seed) {
        m.tint(160, 145, 88);
        m.sweep_tube(&b, 6, true, Material::Wood);
        for j in 0..6 {
            let seg = j % 3;
            let t = rng.next(0.3, 1.0);
            let p = along(b[seg].0, b[seg + 1].0, t);
            let bottom = rng.next(0.3, 0.6);
            let g = rng.next(175.0, 215.0) as u8;
            m.tint(140, g, 85);
            if p.y - bottom > 0.1 {
                strand(m, p, p.y - bottom, outward(p), 0.02);
            }
        }
        m.tint(150, 200, 90);
        m.ellipsoid(b[2].0 + point(0.0, 0.04, 0.0), point(0.14, 0.09, 0.14), 8, 5, Material::Leaf);
    }
    m.tint(160, 205, 95);
    m.ellipsoid(YOUNG_TOP, point(0.2, 0.14, 0.2), 8, 5, Material::Leaf);
    for i in 0..6 {
        let a = i as f32 * TAU / 6.0 + 0.3;
        let p = point(0.12 * cos(a), 1.5, 0.12 * sin(a));
        strand(m, p, rng.next(0.6, 0.9), outward(p), 0.018);
    }
}

fn full_leaves(m: &mut MeshBuilder, seed: u64) {
    let mut rng = Seeds::of(seed, 31);
    for l in full_limbs(seed) {
        for j in 0..13 {
            let seg = 1 + j % 3;
            let t = rng.next(0.0, 1.0);
            let p = along(l[seg].0, l[seg + 1].0, t) + point(rng.next(-0.06, 0.06), -0.02, rng.next(-0.06, 0.06));
            let bottom = rng.next(0.12, 0.45);
            let width = rng.next(0.018, 0.028);
            let g = rng.next(170.0, 215.0) as u8;
            m.tint(rng.next(125.0, 160.0) as u8, g, 80);
            if p.y - bottom > 0.1 {
                strand(m, p, p.y - bottom, outward(p), width);
            }
        }
        m.tint(145, 195, 88);
        m.ellipsoid(l[2].0, point(0.32, 0.2, 0.32), 10, 6, Material::Leaf);
        m.ellipsoid(l[3].0, point(0.26, 0.16, 0.26), 10, 6, Material::Leaf);
    }
    m.tint(160, 205, 95);
    m.ellipsoid(point(0.0, 3.0, 0.0), point(0.45, 0.32, 0.45), 10, 6, Material::Leaf);
    for i in 0..10 {
        let a = i as f32 * TAU / 10.0 + 0.2;
        let p = point(0.3 * cos(a), 2.9, 0.3 * sin(a));
        let bottom = rng.next(0.8, 1.2);
        m.tint(140, rng.next(175.0, 210.0) as u8, 85);
        strand(m, p, p.y - bottom, outward(p), 0.022);
    }
}

fn sprout_leaves() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.tint(170, 220, 100);
    let shoots: [(Point, Point); 2] = [
        (point(0.25, 0.32, 0.02), point(0.33, 0.95, 0.03)),
        (point(-0.22, 0.34, 0.06), point(-0.27, 0.6, 0.08)),
    ];
    for (k, (a, b)) in shoots.iter().enumerate() {
        for i in 0..6 {
            let t = 0.15 + 0.16 * i as f32;
            leaf(&mut m, along(*a, *b, t), i as f32 * 2.3 + k as f32, 0.07);
        }
    }
    m
}

fn shape(seed: u64, rev: u32) -> Scene {
    let base = base_stage(rev);
    let mut sc = SceneBuilder::new();
    let mut add = |m: MeshBuilder, solid: bool| {
        let i = sc.add_mesh(m.build());
        sc.place(i, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), solid);
    };
    add(cutting_wood(), true);
    if base >= 1 {
        add(young_wood(), true);
    }
    if base >= 2 {
        add(full_wood(seed), true);
    }
    let mut leaves = MeshBuilder::new();
    match base {
        0 => cutting_leaves(&mut leaves),
        1 => young_leaves(&mut leaves, seed),
        _ => full_leaves(&mut leaves, seed),
    }
    add(leaves, false);
    // A stump's shoots come after every instance it had when it was sawn, so nothing it lost
    // to the saw is given to them.
    if sprouted(rev) {
        add(sprout_wood(), true);
        add(sprout_leaves(), false);
    }
    sc.build()
}

impl Element for Willow {
    fn new(seed: u64) -> Self {
        Willow(seed)
    }
    fn name(&self) -> &str {
        "Weeping willow"
    }
    fn lifecycle(&self) -> Option<&dyn Lifecycle> {
        Some(self)
    }
    fn scene(&self) -> Scene {
        shape(self.0, param(&params(), 0, 0.0) as u32)
    }
    fn affordances(&self) -> Affordances {
        Affordances { seats: vec![], controls: vec![], climbs: trunk(param(&params(), 0, 0.0) as u32) }
    }
}

/// Ticks between its steps: `patience` seconds.
fn patience_ticks(p: &[f32]) -> u64 {
    let s = clamp(param(p, 1, 2.0), 1.0, 60.0);
    (s * 60.0 + 0.5).floor() as u64
}

fn stage(rev: u32, tick: u64, wait: u64) -> Result<Start, Failure> {
    let mark = *[36u16, 166, 325, 16, 96, 30, 96].get(rev as usize).ok_or(Failure::UnknownForm)?;
    let value = Life { form_id: rev as u16 + 1, state: counter(1, mark) };
    let wake_at = if wakes(rev) { Some(tick.checked_add(wait).ok_or(Failure::BadDeadline)?) } else { None };
    Ok(Start { value, wake_at })
}

impl Lifecycle for Willow {
    fn describe_forms(&self) -> Definition {
        let growing = |id, name: &str| Form {
            id,
            name: name.into(),
            events: Subscriptions::default(),
            probes: vec![Probe { id: 1, at: point(0.0, 0.015, 0.0), need: Fact::Wet, required: true }],
        };
        let resting = |id, name: &str| Form { id, name: name.into(), events: Subscriptions::default(), probes: vec![] };
        Definition {
            forms: vec![
                growing(1, "a cutting"),
                growing(2, "a young willow"),
                resting(3, "a weeping willow"),
                growing(4, "a willow stump"),
                resting(5, "a sprouting stump"),
                growing(6, "a willow stump"),
                resting(7, "a sprouting stump"),
            ],
            parameters: vec![
                Parameter { id: 1, name: "body revision".into(), low: 0.0, high: LAST, initial: 0.0 },
                Parameter { id: 2, name: "patience".into(), low: 1.0, high: 60.0, initial: 2.0 },
            ],
            // Every seed's limbs reach at most 1.45 m out; strands drift 0.18 m beyond, puffs
            // 0.35 m. The crown's top puff reaches 3.32 m; the root goes down to 0.2 m.
            mature: Some(MatureSize { lo: point(-1.95, -0.22, -1.95), hi: point(1.95, 3.85, 1.95) }),
        }
    }

    fn initial(&self, input: DefinitionInput, _: u16, now: Context) -> Result<Start, Failure> {
        if now.revision > 2 {
            return Err(Failure::UnknownForm);
        }
        stage(now.revision, now.tick, patience_ticks(&input.params))
    }

    fn validate_life(&self, input: DefinitionInput, current: Life) -> Result<(), Failure> {
        let r = param(&input.params, 0, 0.0);
        if !(r >= 0.0 && r <= LAST) || r.floor() != r {
            return Err(Failure::BadState);
        }
        let expected = stage(r as u32, 0, 1)?.value;
        if current.form_id != expected.form_id || current.state != expected.state {
            return Err(Failure::BadState);
        }
        Ok(())
    }

    fn respond(&self, input: DefinitionInput, _: Life, cause: Cause, now: Context) -> Result<Proposal, Failure> {
        if !matches!(cause, Cause::Wake) {
            return Err(Failure::BadReference);
        }
        if !wakes(now.revision) {
            return Err(Failure::BadState);
        }
        let wet = now.samples.iter().find(|o| o.probe_id == 1).and_then(|o| o.value).ok_or(Failure::Unavailable)?;
        let next = if wet { now.revision + 1 } else { now.revision };
        Ok(Proposal {
            next: stage(next, now.tick, patience_ticks(&input.params))?,
            spend: 0,
            revise_body: wet,
            commands: vec![],
            births: vec![],
        })
    }

    fn describe_body(&self, input: DefinitionInput, current: Life, revision: u32) -> Result<Body, Failure> {
        let seed = input.seed;
        self.validate_life(input, current)?;
        let mut anchors = vec![Anchor { id: 3, at: ROOT_TIP, part_id: None }, Anchor { id: 4, at: NECK, part_id: None }];
        let climbs = trunk(revision);
        if let Some(c) = climbs.first() {
            let high = c.high;
            anchors.push(Anchor { id: 1, at: COLLAR, part_id: None });
            anchors.push(Anchor { id: 2, at: high, part_id: None });
        }
        let climb_anchors = climbs.iter().map(|_| (1, 2)).collect();
        Ok(Body {
            shape: shape(seed, revision),
            parts: vec![],
            part_ids: vec![],
            anchors,
            offers: Affordances { seats: vec![], controls: vec![], climbs },
            seat_anchors: vec![],
            control_anchors: vec![],
            climb_anchors,
        })
    }

    fn partition(&self, input: DefinitionInput, current: Life, _: Separation, pieces: Vec<Fragment>, now: Context) -> Result<Vec<Survivor>, Failure> {
        // Only the rooted piece still standing lives on: a cutting stays a cutting, a willow
        // becomes a stump. What was sawn off has no root and is only wood. A stump that has
        // already sprouted, sawn again, is only wood too.
        let stump = match current.form_id {
            1 => 0,
            2 | 4 => 3,
            3 | 6 => 5,
            _ => return Ok(vec![]),
        };
        let wait = patience_ticks(&input.params);
        let mut out = Vec::new();
        for frag in pieces {
            if frag.supported && frag.anchors.contains(&3) && frag.anchors.contains(&4) && frag.mass_kg >= 0.005 {
                out.push(Survivor { index: frag.index, next: stage(stump, now.tick, wait)?, stock: 0 });
            }
        }
        Ok(out)
    }
}

element!(Willow);
```

Answer with the whole of `element.rs` in one ```rust block.