# Writing a Plateau character (`plateau:character@0.1.0`)

A Plateau **character** is a single Rust file (`character.rs`) that compiles to a standalone
sandboxed `.wasm` module (`plateau:character@0.1.0`). What a character can do is **bounded data**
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
        let mut mb = MeshBuilder::new();
        // Build a stylized character mesh in local metres: feet at y = 0, facing -z, +y up.
        mb.tint(190, 140, 100);
        mb.capsule(point(0.0, 0.25, 0.0), point(0.0, h - 0.25, 0.0), 0.24, 12, Material::Wood);
        BodySpec {
            name: "Wanderer".into(),
            height: h,
            mass: 75.0,
            eye: 0.93,
            shape: Shape::Capsule(0.15 * h),
            mesh: to_character_mesh(mb.build()),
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
| `mesh` | `<= 16 384` vertices, `<= 49 152` indices | Non-empty visual mesh, feet at `y = 0`. |
| `walk` | `0.05*h ..= 4.0*h` m/s | Standard person: `0.8 * h` (`1.36` m/s). |
| `run` | `walk ..= 8.0*h` m/s | Standard person: `2.4 * h` (`4.08` m/s). |
| `swim` | `0.0 ..= 4.0*h` m/s | Standard person: `0.6 * h`. |
| `jump` | `0.0 ..= 1.5*h` m | Standard person: `0.35 * h`. |
| `strength` | `0.0 ..= 6000.0 * (height / 1.7)^3` kg | Max carry mass. Standard person: `1400 kg` at `1.7 m`. |
| `reach` | `0.5*h ..= 6.0*h` m | Standard: `3.0 * h`. |
| `grip` | `0.0 ..= 1.0` | `0.0` normal slopes; `>= 0.5` climbs steep walls (`0.95` near-vertical). |
| `abilities` | `<= 8` named abilities | `Verb::Climb(0..=1)`, `Verb::Shove(0..=10*h/1.7)`, `Verb::Leap(1..=2)`. |

## Determinism & Sandbox

- Zero host capabilities except `seed` and `character_params()`.
- Use only `plateau_sdk` math (`sin`, `cos`, `atan2`, `min`, `max`, `abs`, `clamp`, `mix`, `Seeds`).
- Never call `std::f32` transcendental functions (`sin`, `cos`, `powf`, `exp`, `min`, `max`, `clamp`).
