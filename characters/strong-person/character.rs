//! A strong, slow person (1.85 m tall) with broad shoulders who carries far heavier loads than a
//! standard person and shoves obstacles, at a deliberate pace (`WORLD_PLAN.md`, phase L).

use plateau_sdk::character::*;
use plateau_sdk::*;

struct StrongPerson {
    height: f32,
}

impl Character for StrongPerson {
    fn new(_seed: u64) -> Self {
        let p = character_params();
        let h = if let Some(&v) = p.first() { clamp(v, 1.4, 2.4) } else { 1.85 };
        Self { height: h }
    }

    fn body(&self) -> BodySpec {
        let h = self.height;
        let s = h / 1.85;
        let mut mb = MeshBuilder::new();
        // Sturdy legs & boots
        mb.tint(86, 66, 52);
        mb.capsule(point(-0.15 * s, 0.06 * s, 0.0), point(-0.13 * s, 0.78 * s, 0.0), 0.105 * s, 10, Material::Soil);
        mb.capsule(point(0.15 * s, 0.06 * s, 0.0), point(0.13 * s, 0.78 * s, 0.0), 0.105 * s, 10, Material::Soil);
        // Broad torso & heavy arms
        mb.tint(150, 96, 64);
        mb.capsule(point(0.0, 0.80 * s, 0.0), point(0.0, 1.38 * s, 0.0), 0.27 * s, 12, Material::Wood);
        mb.tint(175, 118, 82);
        mb.capsule(point(-0.33 * s, 1.34 * s, 0.0), point(-0.36 * s, 0.84 * s, -0.04 * s), 0.095 * s, 10, Material::Wood);
        mb.capsule(point(0.33 * s, 1.34 * s, 0.0), point(0.36 * s, 0.84 * s, -0.04 * s), 0.095 * s, 10, Material::Wood);
        // Head
        mb.tint(222, 182, 150);
        mb.ellipsoid(point(0.0, 1.64 * s, 0.0), point(0.16 * s, 0.19 * s, 0.17 * s), 12, 10, Material::Wood);
        let r = h / PERSON;
        BodySpec {
            name: "Strong Person".into(),
            height: h,
            mass: 115.0 * r * r * r,
            eye: 0.92,
            shape: Shape::Capsule(0.18 * h),
            mesh: to_character_mesh(mb.build()),
        }
    }

    fn capabilities(&self) -> Capabilities {
        let h = self.height;
        let r = h / PERSON;
        Capabilities {
            walk: 0.55 * h,
            run: 1.45 * h,
            swim: 0.45 * h,
            jump: 0.25 * h,
            strength: 3800.0 * r * r * r,
            reach: 3.1 * h,
            grip: 0.15,
        }
    }

    fn abilities(&self) -> Vec<Ability> {
        vec![Ability { name: "heavy-shove".into(), verb: Verb::Shove(4.5) }]
    }
}

character!(StrongPerson);
