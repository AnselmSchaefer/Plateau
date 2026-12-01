```rust
//! A fast, stocky badger (40 cm tall) built low to the ground, with strong digging claws and a
//! springing pounce (`WORLD_PLAN.md`, phase L).
//!
//! Digging is not a module verb: the engine owns sculpting, and a character only sets how far it
//! reaches and how much it can move. This badger gets a long reach for its size, a strong carry,
//! and claw grip for steep burrow walls, so the engine's SDF carving works well at its scale.
//!
//! Optional `character_params()`: `[height_m]`, clamped to `0.2..=0.8` (default `0.4`).

use plateau_sdk::character::*;
use plateau_sdk::*;

/// Reference badger height the mesh is modelled at (metres).
const BADGER: f32 = 0.4;
/// Reference person height the engine's mass/strength caps scale from (metres).
const REF_HEIGHT: f32 = 1.7;

struct Badger {
    height: f32,
}

fn cp(x: f32, y: f32, z: f32) -> CharacterPoint {
    CharacterPoint { x, y, z }
}

impl Character for Badger {
    fn new(_seed: u64) -> Self {
        let p = character_params();
        let h = if let Some(&v) = p.first() { clamp(v, 0.2, 0.8) } else { BADGER };
        Self { height: h }
    }

    fn body(&self) -> BodySpec {
        let h = self.height;
        let s = h / BADGER;
        let mut mb = MeshBuilder::new();

        // Short, powerful black legs (front pair at -z, the facing direction).
        mb.tint(45, 42, 40);
        for &x in &[-0.09_f32, 0.09] {
            mb.capsule(point(x * s, 0.035 * s, -0.15 * s), point(x * s, 0.13 * s, -0.13 * s), 0.038 * s, 8, Material::Soil);
            mb.capsule(point(x * s, 0.035 * s, 0.17 * s), point(x * s, 0.13 * s, 0.15 * s), 0.040 * s, 8, Material::Soil);
        }

        // Pale digging claws on the front paws.
        mb.tint(215, 205, 180);
        for &x in &[-0.09_f32, 0.09] {
            mb.cuboid(point(x * s, 0.010 * s, -0.195 * s), point(0.030 * s, 0.010 * s, 0.022 * s), Material::Stone);
        }

        // Broad, low grizzled-grey body.
        mb.tint(150, 148, 142);
        mb.ellipsoid(point(0.0, 0.20 * s, 0.02 * s), point(0.13 * s, 0.12 * s, 0.26 * s), 14, 10, Material::Stone);
        // Darker belly underneath.
        mb.tint(60, 56, 52);
        mb.ellipsoid(point(0.0, 0.15 * s, 0.02 * s), point(0.11 * s, 0.07 * s, 0.22 * s), 12, 8, Material::Soil);

        // Short stubby tail.
        mb.tint(165, 160, 150);
        mb.capsule(point(0.0, 0.22 * s, 0.26 * s), point(0.0, 0.20 * s, 0.33 * s), 0.030 * s, 8, Material::Stone);

        // White wedge-shaped head and snout.
        mb.tint(240, 238, 232);
        mb.ellipsoid(point(0.0, 0.26 * s, -0.27 * s), point(0.075 * s, 0.070 * s, 0.10 * s), 12, 8, Material::Stone);
        mb.capsule(point(0.0, 0.245 * s, -0.35 * s), point(0.0, 0.225 * s, -0.42 * s), 0.030 * s, 10, Material::Stone);

        // The badger's two black face stripes, running from snout over the eyes to the ears.
        mb.tint(30, 28, 28);
        for &x in &[-0.040_f32, 0.040] {
            mb.capsule(point(x * s, 0.285 * s, -0.335 * s), point(x * 1.2 * s, 0.305 * s, -0.20 * s), 0.024 * s, 8, Material::Soil);
        }
        // Nose and eyes.
        mb.tint(20, 18, 18);
        mb.ellipsoid(point(0.0, 0.226 * s, -0.448 * s), point(0.019 * s, 0.016 * s, 0.014 * s), 8, 6, Material::Stone);
        for &x in &[-0.042_f32, 0.042] {
            mb.ellipsoid(point(x * s, 0.282 * s, -0.348 * s), point(0.010 * s, 0.009 * s, 0.008 * s), 6, 4, Material::Stone);
        }

        // Small white-tipped ears.
        mb.tint(235, 232, 225);
        for &x in &[-0.058_f32, 0.058] {
            mb.ellipsoid(point(x * s, 0.335 * s, -0.215 * s), point(0.022 * s, 0.020 * s, 0.012 * s), 8, 6, Material::Stone);
        }

        // Collision: rear body, front body, and head balls. Feet at y = 0.
        let shape = Shape::Balls(vec![
            Ball { center: cp(0.0, 0.15 * s, 0.12 * s), radius: 0.15 * s },
            Ball { center: cp(0.0, 0.15 * s, -0.10 * s), radius: 0.15 * s },
            Ball { center: cp(0.0, 0.26 * s, -0.32 * s), radius: 0.09 * s },
        ]);

        let r = h / REF_HEIGHT;
        BodySpec {
            name: "Badger".into(),
            height: h,
            // About 12 kg at 40 cm (cap: 1000 * r^3 = 13 kg).
            mass: 920.0 * r * r * r,
            eye: 0.70,
            shape,
            mesh: to_character_mesh(mb.build()),
        }
    }

    fn capabilities(&self) -> Capabilities {
        let h = self.height;
        let r = h / REF_HEIGHT;
        Capabilities {
            // Quick trot, fast for its size.
            walk: 1.6 * h,
            // A sprint near the cap (8 * h).
            run: 7.5 * h,
            swim: 1.2 * h,
            // A strong spring (cap 1.5 * h).
            jump: 0.9 * h,
            // Very strong for its size: about 59 kg at 40 cm (cap 6000 * r^3 = 78 kg).
            strength: 4500.0 * r * r * r,
            // Long digging reach so it can carve burrows ahead of itself.
            reach: 3.5 * h,
            // Claws grip steep earth banks but not sheer walls.
            grip: 0.35,
        }
    }

    fn abilities(&self) -> Vec<Ability> {
        let h = self.height;
        vec![
            Ability { name: "pounce".into(), verb: Verb::Leap(1.6) },
            Ability { name: "burrow-claws".into(), verb: Verb::Climb(0.5) },
            // Shoulders loose earth and debris aside (cap: 10 * h / 1.7).
            Ability { name: "earth-shove".into(), verb: Verb::Shove(7.0 * h / REF_HEIGHT) },
        ]
    }
}

character!(Badger);
```

The interface has no "dig" verb, so the module cannot dig directly. Only `climb`, `shove` and `leap` exist, and carving belongs to the engine's SDF edit layer. To make the badger good at digging, I gave it:
- a long `reach` (3.5 × height)
- a strong carry
- claw grip for burrow walls
- an "earth-shove" to push debris aside

That way the engine's own carving works well at badger scale.