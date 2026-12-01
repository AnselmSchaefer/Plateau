//! A fast, stocky badger (40 cm tall) built low to the ground, with strong digging claws and a
//! springing pounce (`WORLD_PLAN.md`, phase L).
//!
//! The mesh is articulated: four legs split at hip and knee (the clawed front paws ride the front
//! knees), a neck head, and a tail, so the renderer walks it with real leg movement like the
//! built-in figure.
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
        let mut pb = PartsBuilder::new();

        // Root: the broad, low grizzled-grey body and its darker belly.
        pb.tint(150, 148, 142);
        pb.ellipsoid(point(0.0, 0.20 * s, 0.02 * s), point(0.13 * s, 0.12 * s, 0.26 * s), 14, 10, Material::Stone);
        pb.tint(60, 56, 52);
        pb.ellipsoid(point(0.0, 0.15 * s, 0.02 * s), point(0.11 * s, 0.07 * s, 0.22 * s), 12, 8, Material::Soil);
        // A raised shoulder hump over the front legs and a fuller rump, as a badger's back is built.
        pb.tint(150, 148, 142);
        pb.ellipsoid(point(0.0, 0.225 * s, -0.07 * s), point(0.125 * s, 0.11 * s, 0.13 * s), 12, 8, Material::Stone);
        pb.ellipsoid(point(0.0, 0.195 * s, 0.14 * s), point(0.115 * s, 0.10 * s, 0.11 * s), 12, 8, Material::Stone);

        // Tail: its own joint, so it swishes as the badger trots. A fuller brush with a pale tip.
        pb.part(CharacterJoint::Tail, [0.0, 0.22 * s, 0.26 * s]);
        pb.tint(165, 160, 150);
        pb.capsule(point(0.0, 0.22 * s, 0.26 * s), point(0.0, 0.20 * s, 0.33 * s), 0.038 * s, 8, Material::Stone);
        pb.tint(232, 228, 220);
        pb.ellipsoid(point(0.0, 0.198 * s, 0.335 * s), point(0.030 * s, 0.030 * s, 0.030 * s), 8, 6, Material::Stone);

        // Neck: the white wedge head, snout, face stripes, nose, eyes, and ears, nodding ahead.
        // The neck hangs from the shoulders, so the head nods about its base, not its own centre.
        pb.part(CharacterJoint::Neck, [0.0, 0.20 * s, -0.20 * s]);
        pb.tint(240, 238, 232);
        pb.ellipsoid(point(0.0, 0.26 * s, -0.27 * s), point(0.075 * s, 0.070 * s, 0.10 * s), 12, 8, Material::Stone);
        pb.capsule(point(0.0, 0.245 * s, -0.35 * s), point(0.0, 0.225 * s, -0.42 * s), 0.030 * s, 10, Material::Stone);
        // The badger's two black face stripes, running from snout over the eyes to the ears.
        pb.tint(30, 28, 28);
        for &x in &[-0.040_f32, 0.040] {
            pb.capsule(point(x * s, 0.285 * s, -0.335 * s), point(x * 1.2 * s, 0.305 * s, -0.20 * s), 0.024 * s, 8, Material::Soil);
        }
        // Nose and eyes.
        pb.tint(20, 18, 18);
        pb.ellipsoid(point(0.0, 0.226 * s, -0.448 * s), point(0.019 * s, 0.016 * s, 0.014 * s), 8, 6, Material::Stone);
        for &x in &[-0.042_f32, 0.042] {
            pb.ellipsoid(point(x * s, 0.282 * s, -0.348 * s), point(0.010 * s, 0.009 * s, 0.008 * s), 6, 4, Material::Stone);
        }
        // Small white-tipped ears.
        pb.tint(235, 232, 225);
        for &x in &[-0.058_f32, 0.058] {
            pb.ellipsoid(point(x * s, 0.335 * s, -0.215 * s), point(0.022 * s, 0.020 * s, 0.012 * s), 8, 6, Material::Stone);
        }

        // Four short, powerful black legs (front pair at -z, the facing direction), each split
        // at the knee so it walks for real. Limb indices: 0 front-left, 1 front-right, 2 back-left,
        // 3 back-right (the renderer trots diagonal pairs 0+3 and 1+2). The front paws carry the
        // pale digging claws and ride their knees, so the hands move too.
        let legs = [
            (-0.09_f32, -0.13_f32, -0.1416_f32, -0.15_f32, 0.038_f32, true),  // front-left
            (0.09, -0.13, -0.1416, -0.15, 0.038, true),                        // front-right
            (-0.09, 0.15, 0.1616, 0.17, 0.040, false),                         // back-left
            (0.09, 0.15, 0.1616, 0.17, 0.040, false),                          // back-right
        ];
        for (i, &(x, hip_z, knee_z, foot_z, r_leg, front)) in legs.iter().enumerate() {
            let hip = [x * s, 0.13 * s, hip_z * s];
            let knee = [x * s, 0.075 * s, knee_z * s];
            let foot = [x * s, 0.035 * s, foot_z * s];
            pb.part(CharacterJoint::Hip(i as u32), hip);
            pb.tint(45, 42, 40);
            pb.capsule(point(hip[0], hip[1], hip[2]), point(knee[0], knee[1], knee[2]), r_leg * s, 8, Material::Soil);
            pb.part(CharacterJoint::Knee(i as u32), knee);
            pb.capsule(point(knee[0], knee[1], knee[2]), point(foot[0], foot[1], foot[2]), r_leg * s, 8, Material::Soil);
            if front {
                // Pale digging claws on the front paw (the badger's hand).
                pb.tint(215, 205, 180);
                pb.cuboid(point(x * s, 0.010 * s, -0.195 * s), point(0.030 * s, 0.010 * s, 0.022 * s), Material::Stone);
            }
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
            mesh: pb.build(),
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
