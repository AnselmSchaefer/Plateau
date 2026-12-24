# Writing a Plateau character (`plateau:character@0.3.0`)

A Plateau **character** is a single Rust file (`character.rs`) that compiles to a standalone
sandboxed `.wasm` module (`plateau:character@0.3.0`). What a character can do is **bounded data**
the engine reads; what it does with it is the engine's physics, never the module's.

## Structure

Implement `plateau_sdk::character::Character` and finish with `character!(MyCharacter);`:

```rust
use plateau_sdk::*;
use plateau_sdk::character::*;

struct MyCharacter {
    seed: u64,
    params: Vec<f32>,
}

impl Character for MyCharacter {
    fn new(seed: u64) -> Self {
        Self { seed, params: character_params() }
    }

    fn body(&self) -> BodySpec {
        let h = 1.7;
        let mut pb = PartsBuilder::new();
        // Build the character in local metres: feet at y = 0, facing -z, +y up. Geometry added
        // goes into the current part; `part(joint, pivot)` closes it and starts a new one
        // hanging from `joint` at `pivot`, so the renderer can turn that part like a real limb.
        // The pelvis is the body (`root`); the chest turns above the waist.
        pb.tint(70, 80, 110);
        pb.loft(&[(point(0.0, 0.80, 0.0), 0.15, 0.10), (point(0.0, 0.98, 0.0), 0.16, 0.10)], 14, true, Material::Leaf);
        pb.part(CharacterJoint::Chest, [0.0, 0.98, 0.0]);
        pb.tint(170, 60, 50);
        pb.loft(
            &[(point(0.0, 0.96, 0.0), 0.15, 0.10), (point(0.0, 1.20, -0.01), 0.19, 0.12), (point(0.0, 1.38, 0.0), 0.20, 0.11), (point(0.0, 1.45, 0.0), 0.07, 0.06)],
            16,
            true,
            Material::Leaf,
        );
        pb.part(CharacterJoint::Neck, [0.0, 1.44, 0.0]);
        pb.tint(225, 180, 150);
        pb.ellipsoid(point(0.0, 1.58, 0.0), point(0.10, 0.12, 0.11), 14, 10, Material::Wood);
        // ... arms at `shoulder(i)` / `elbow(i)`, legs at `hip(i)` / `knee(i)` / `ankle(i)`.
        BodySpec {
            name: "Wanderer".into(),
            height: h,
            mass: 75.0,
            eye: 0.93,
            shape: Shape::Capsule(0.15 * h),
            mesh: pb.build(),
        }
    }

    fn capabilities(&self) -> Capabilities {
        let h = 1.7;
        Capabilities {
            walk: 0.8 * h,
            run: 2.4 * h,
            swim: 0.6 * h,
            jump: 0.35 * h,
            strength: 1400.0,
            reach: 3.0 * h,
            grip: 0.0,
        }
    }

    fn abilities(&self) -> Vec<Ability> {
        vec![]
    }
}

character!(MyCharacter);
```

## Bounds checked on load

Every field must be finite and within engine limits (an area's `RuleBook` may cap them further):

| Field | Range | Notes |
|---|---|---|
| `height` | `0.0085 ..= 3.4` m | Tiny (`0.017` m) to tall (`3.4` m). |
| `mass` | `> 0.0` ..= `1000.0 * (height / 1.7)^3` kg | Reference person is `75 kg` at `1.7 m`. |
| `eye` | `0.5 ..= 0.98` | Fraction of `height`. |
| `shape` | `Capsule(r)` with `0.05*h ..= 0.45*h`, or `Balls` (1..=8) | Feet at `y = 0`. |
| `mesh` | `<= 24` parts, together `<= 16 384` vertices and `<= 49 152` indices | The visual mesh as parts, feet at `y = 0`. |
| `walk` | `0.05*h ..= 4.0*h` m/s | Standard person: `0.8 * h` (`1.36` m/s). |
| `run` | `walk ..= 8.0*h` m/s | Standard person: `2.4 * h` (`4.08` m/s). |
| `swim` | `0.0 ..= 4.0*h` m/s | Standard person: `0.6 * h`. |
| `jump` | `0.0 ..= 1.5*h` m | Standard person: `0.35 * h`. |
| `strength` | `0.0 ..= 6000.0 * (height / 1.7)^3` kg | Max carry mass. Standard person: `1400 kg` at `1.7 m`. |
| `reach` | `0.5*h ..= 6.0*h` m | Standard: `3.0 * h`. |
| `grip` | `0.0 ..= 1.0` | `0.0` normal slopes; `>= 0.5` climbs steep walls (`0.95` near-vertical). |
| `abilities` | `<= 8` named abilities | `Verb::Climb(0..=1)`, `Verb::Shove(0..=10*h/1.7)`, `Verb::Leap(1..=2)`. |

| `hands` | `<= 4`, each with an ID of its own, not nought | `opening` `0.001*h ..= 0.1*h`, `reach` `0.01*h ..= 1.5*h`, `load` at most its `strength`. None unless you give some; see below. |

## Hands (what it can hold; I5)

A character carries a thing in its arms (`G`) without any of this. To **hold** a tool and use it, it needs a
hand:

```rust
fn hands(&self) -> Vec<Hand> {
    let s = self.height / 1.7; // its height over a person's
    vec![Hand {
        id: 7,
        name: "right hand".into(),
        limb: 1,                                                       // the elbow it ends: `elbow(1)`
        at: CharacterPoint { x: 0.24 * s, y: 0.98 * s, z: -0.30 * s }, // its palm as it holds something
        opening: 0.045 * s,                                            // the thickest grip it closes about
        reach: 1.3 * s,                                                // how far from the palm it takes one up
        load: 25.0 * s * s * s,                                        // the most it holds, in kg
    }]
}
```

Put the palm before the hip, where a bent arm brings it: the engine draws the arm of `limb` bent to it and
the tool in it. Any tool with a grip no thicker than `opening` and no heavier than `load` is held by it,
whoever made either, and the tool alone says what it does. The `id` is for good: after an upgrade the hand of
the same ID goes on holding what it held. See the [digger](../characters/digger/character.rs).

## Articulated parts (limbs that really move)

`mesh` is a list of parts, each hanging from a joint. The engine poses every joint each frame from
the body's motion alone (`plateau_engine::pose`) — standing, walking, running, airborne, seated —
exactly as it does the built-in figure's joints:

- `root` — no joint; the part is the body itself (the pelvis of a biped, the trunk of a quadruped).
  A static character is one `root` part (`to_character_mesh(mb.build())` wraps a flat mesh this way).
- `chest` — the upper body above the waist: it leans into a run, turns against the hips and sways
  over the planted foot. `neck` and the shoulders hang from `chest` if there is a `chest` part, else
  from the body. Give a biped one: a torso in `root` alone cannot turn.
- `neck` — the head: it stays level as the chest leans, and nods with a quadruped's steps.
- `shoulder(i)` / `elbow(i)` — arms and hands: `i` = 0 left, 1 right. The elbow's part is the
  forearm and hand, so a bent elbow visibly moves the hand. Arms swing against the legs, bent more
  running.
- `hip(i)` / `knee(i)` / `ankle(i)` — legs: `i` = 0 left, 1 right for a biped; a quadruped uses
  0..=3 (0 front-left, 1 front-right, 2 back-left, 3 back-right), walks one foot after another and
  trots in diagonal pairs (0 with 3, 1 with 2). `knee(i)` hangs from `hip(i)`, `ankle(i)` from
  `knee(i)`. Put the shin on the knee and the foot (or paw and claws) on the ankle: the engine
  keeps a foot flat on the ground while it is planted, landing on its heel and pushing off from its
  toes. Build each leg straight at rest, the hip, knee and ankle pivots on one line (it may lean a
  little forward or back) and the sole at `y = 0`: the engine plants the feet from those pivots.
  A character with hips is moved by its legs alone; one without any hops and sways as a whole.
- `tail` — swings side to side as it goes, rises as it runs.

Each part's `pivot` is the joint's position in character-local metres; its vertices stay in the
same character-local coordinates as a flat mesh, and the engine rotates them about the pivot.
`part` closes the part being built; the tint stays as set. Seated, a biped is lowered until the
underside of its `root` and `chest` parts rests on the seat, thighs along it and hands on its knees;
a quadruped lies down on it, its front legs reaching forward and its back legs tucked under.
Limb indices must be `< 8`, and each pivot's `y` must be within the character's height.

## Sculpting it well

- **The tint is the colour.** A character's vertex is drawn the colour of its tint (sRGB), lit by
  the sun and the sky; its material says only what it is made of. Choose real colours: skin, cloth,
  leather, fur.
- **`loft` shapes bodies.** `pb.loft(&[(center, across, other), ...], sides, cap_ends, material)`
  passes a smooth tube through rings whose half-width (`across`, level to the side of the path) and
  half-height (`other`) change along it: a torso from the waist up (deep at the chest, narrow at the
  neck, each ring a little forward or back), a tapering limb, an animal's long body or a wedge of a
  head along `-z`. Use `ellipsoid` for heads, hands and joints, `capsule` and `sweep_tube` for thin
  things (straps, braces, claws), `ribbon` for sheets (a cape, an ear, a leaf).
- **Proportions.** Model in metres for one height and scale everything by `height / that`. A person
  is about seven and a half heads tall: hips at 0.53 of the height, knees at 0.28, ankles at 0.05,
  shoulders at 0.8; a little folk's head is larger. Overlap parts a little at the joints so no gap
  opens as they turn.
- **Faces read from a distance.** Eyes (a white and a dark bead), brows, a nose, ears, hair or a hat
  over the crown and back of the head; on an animal its markings (a badger's stripes, a fox's
  white chin).
- **See it.** `plateau look-character NAME` draws its sheet (`look.png` beside `character.rs`): it
  standing, walking, running, jumping and sitting, from its side, the front and three-quarters, as
  the engine poses it and the game draws it. `plateau check-character NAME` checks the laws.

## The brief (`brief.json`)

Asked for a character, you are first asked for its **brief** and no Rust: what it will do, for
whoever asked to read, change and agree to. Afterwards you are given it back and asked for
`character.rs`, which is held to every test in it. Answer with one ```` ```json ```` block:

```json
{
  "does": "A stout miner who walks slowly, carries three times what others can and shoves boulders aside.",
  "cannot": [{ "asked": "digs with a pickaxe in his hand", "why": "a hand holds no tools yet", "instead": "he is drawn with one on his back" }],
  "tests": {
    "cases": [
      { "name": "slow and strong", "steps": [{ "walk": 3 }, { "expect": { "tall": [1.3, 1.5], "went": [2, 3.2], "carries": [4000, 5000], "can": ["shove"] } }] }
    ]
  }
}
```

`does` is a few sentences, at most 600 bytes, on what whoever meets it sees. `cannot` names everything asked for that no
character here does, so that it is never left out quietly. The tests are those of the next section. Leave
room in every number.

## Beginning from a plain person, and tests

[`characters/plain-person`](../characters/plain-person/character.rs) walks, runs, swims, jumps,
reaches and carries exactly as a player without a character does. Remix it
(`plateau gallery remix plain-person --name NAME`) to change one thing about a player and keep the rest.

Put what the character does in `tests.json` beside `character.rs`. It is run when the character is
published and before a player is upgraded to it. The form and the rules for a remix are those of
[an element's tests](ELEMENT_GUIDE.md#tests-it-is-held-to-testsjson), with these differences: a character
can `walk` ahead some seconds and is not carved, and `expect` takes `tall` (metres), `went` (metres
across the ground since it began), `carries` (kg) and `can`, each number as `[least, most]`.

```json
{
  "cases": [
    { "name": "slow, and far stronger than a plain person",
      "steps": [{ "walk": 3 }, { "expect": { "went": [2.5, 3.3], "carries": [4500, 5500], "can": ["shove"] } }] }
  ]
}
```

## Determinism & Sandbox

- Zero host capabilities except `seed` and `character_params()`.
- Use only `plateau_sdk` math (`sin`, `cos`, `atan2`, `min`, `max`, `abs`, `clamp`, `mix`, `Seeds`).
- Never call `std::f32` transcendental functions (`sin`, `cos`, `powf`, `exp`, `min`, `max`, `clamp`).
