# Writing a Plateau character (`plateau:character@0.2.0`)

A Plateau **character** is a single Rust file (`character.rs`) that compiles to a standalone
sandboxed `.wasm` module (`plateau:character@0.2.0`). What a character can do is **bounded data**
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
        pb.tint(190, 140, 100);
        pb.capsule(point(0.0, 0.25, 0.0), point(0.0, h - 0.25, 0.0), 0.24, 12, Material::Wood);
        pb.part(CharacterJoint::Neck, [0.0, h - 0.18, 0.0]);
        pb.tint(220, 180, 150);
        pb.ellipsoid(point(0.0, h - 0.08, 0.0), point(0.14, 0.15, 0.14), 10, 8, Material::Wood);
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

## Articulated parts (limbs that really move)

`mesh` is a list of parts, each hanging from a joint. The renderer turns every joint each frame
from the body's motion alone — walking, running, airborne, seated — exactly as it does the
built-in figure's joints:

- `root` — no joint; the part turns with the whole body only (a static character is one `root` part; `to_character_mesh(mb.build())` wraps a flat mesh this way).
- `chest`, `neck` — torso lean and head nod. `neck` and the shoulders hang from `chest` if there is
  a `chest` part, else from the body.
- `shoulder(i)` / `elbow(i)` — arms and hands: `i` = 0 left, 1 right. The elbow's part is the
  forearm and hand, so a bent elbow visibly moves the hand.
- `hip(i)` / `knee(i)` — legs: `i` = 0 left, 1 right for a biped; a quadruped uses 0..=3
  (0 front-left, 1 front-right, 2 back-left, 3 back-right) and trots in diagonal pairs (0 with 3,
  1 with 2). `knee(i)` hangs from `hip(i)`; the shin and foot (or paw and claws) ride the knee.
  Build each leg straight at rest, with the hip pivot, the knee pivot and the foot on one line (it
  may lean a little forward or back) and the sole at `y = 0`: the engine plants the feet from those
  two pivots. A character with hips is moved by its legs alone; one without any hops and sways as a
  whole.
- `tail` — swishes while moving.

Each part's `pivot` is the joint's position in character-local metres; its vertices stay in the
same character-local coordinates as a flat mesh, and the renderer rotates them about the pivot.
`part` closes the part being built; the tint stays as set. Sitting, a character is lowered until the
underside of its `root` and `chest` parts rests on the seat.
Limb indices must be `< 8`, and each pivot's `y` must be within the character's height.

## Determinism & Sandbox

- Zero host capabilities except `seed` and `character_params()`.
- Use only `plateau_sdk` math (`sin`, `cos`, `atan2`, `min`, `max`, `abs`, `clamp`, `mix`, `Seeds`).
- Never call `std::f32` transcendental functions (`sin`, `cos`, `powf`, `exp`, `min`, `max`, `clamp`).
