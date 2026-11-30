//! A nimble tiny explorer (1.7 cm tall) who moves quickly for their size and climbs steep walls
//! (`WORLD_PLAN.md`, phase L).

use plateau_sdk::character::*;
use plateau_sdk::*;

struct NimbleTiny {
    height: f32,
}

impl Character for NimbleTiny {
    fn new(_seed: u64) -> Self {
        let p = character_params();
        let h = if let Some(&v) = p.first() { clamp(v, 0.01, 0.04) } else { TINY };
        Self { height: h }
    }

    fn body(&self) -> BodySpec {
        let h = self.height;
        let s = h / TINY;
        let mut mb = MeshBuilder::new();
        // Legs & boots
        mb.tint(110, 82, 58);
        mb.capsule(point(-0.0012 * s, 0.0005 * s, 0.0), point(-0.0010 * s, 0.0065 * s, 0.0), 0.00075 * s, 8, Material::Soil);
        mb.capsule(point(0.0012 * s, 0.0005 * s, 0.0), point(0.0010 * s, 0.0065 * s, 0.0), 0.00075 * s, 8, Material::Soil);
        // Leaf-green climbing tunic & arms
        mb.tint(95, 165, 85);
        mb.capsule(point(0.0, 0.0065 * s, 0.0), point(0.0, 0.0122 * s, 0.0), 0.0021 * s, 10, Material::Moss);
        mb.tint(105, 175, 92);
        mb.capsule(point(-0.0024 * s, 0.0115 * s, 0.0), point(-0.0027 * s, 0.0072 * s, -0.0004 * s), 0.00065 * s, 8, Material::Moss);
        mb.capsule(point(0.0024 * s, 0.0115 * s, 0.0), point(0.0027 * s, 0.0072 * s, -0.0004 * s), 0.00065 * s, 8, Material::Moss);
        // Head & pointed cap
        mb.tint(235, 198, 165);
        mb.ellipsoid(point(0.0, 0.0144 * s, 0.0), point(0.0019 * s, 0.0020 * s, 0.0019 * s), 10, 8, Material::Wood);
        mb.tint(215, 125, 45);
        mb.cone(point(0.0, 0.0156 * s, 0.0002 * s), 0.0022 * s, 0.0028 * s, 10, Material::Leaf);
        let r = h / PERSON;
        BodySpec {
            name: "Nimble Tiny".into(),
            height: h,
            mass: 60.0 * r * r * r,
            eye: 0.90,
            shape: Shape::Capsule(0.14 * h),
            mesh: to_character_mesh(mb.build()),
        }
    }

    fn capabilities(&self) -> Capabilities {
        let h = self.height;
        let r = h / PERSON;
        Capabilities {
            walk: 1.25 * h,
            run: 3.4 * h,
            swim: 0.9 * h,
            jump: 0.55 * h,
            strength: 900.0 * r * r * r,
            reach: 3.2 * h,
            grip: 0.95,
        }
    }

    fn abilities(&self) -> Vec<Ability> {
        vec![
            Ability { name: "wall-climb".into(), verb: Verb::Climb(0.95) },
            Ability { name: "spring-leap".into(), verb: Verb::Leap(1.35) },
        ]
    }
}

character!(NimbleTiny);
