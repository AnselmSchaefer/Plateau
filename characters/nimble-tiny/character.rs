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
        let mut pb = PartsBuilder::new();
        // Root: the leaf-green climbing tunic.
        pb.tint(95, 165, 85);
        pb.capsule(point(0.0, 0.0065 * s, 0.0), point(0.0, 0.0122 * s, 0.0), 0.0021 * s, 10, Material::Moss);
        // A brown leather belt with a small pouch at the hip.
        pb.tint(92, 62, 36);
        pb.ellipsoid(point(0.0, 0.0074 * s, 0.0), point(0.00228 * s, 0.00045 * s, 0.00228 * s), 12, 4, Material::Soil);
        pb.tint(120, 80, 45);
        pb.cuboid(point(0.0013 * s, 0.0068 * s, -0.0017 * s), point(0.0006 * s, 0.0005 * s, 0.0005 * s), Material::Soil);
        // Neck: head & pointed cap, bobbing on the torso.
        pb.part(CharacterJoint::Neck, [0.0, 0.0128 * s, 0.0]);
        pb.tint(235, 198, 165);
        pb.ellipsoid(point(0.0, 0.0144 * s, 0.0), point(0.0019 * s, 0.0020 * s, 0.0019 * s), 10, 8, Material::Wood);
        // Two bright eyes on the face (the figure faces -z).
        pb.tint(30, 25, 25);
        for &x in &[-0.00068_f32, 0.00068] {
            pb.ellipsoid(point(x * s, 0.0147 * s, -0.0018 * s), point(0.00026 * s, 0.00026 * s, 0.00020 * s), 6, 4, Material::Wood);
        }
        pb.tint(215, 125, 45);
        pb.cone(point(0.0, 0.0156 * s, 0.0002 * s), 0.0022 * s, 0.0028 * s, 10, Material::Leaf);
        // Arms: shoulder takes the upper arm, the elbow the forearm and hand (i = 0 left, 1 right).
        for (i, side) in [-1.0_f32, 1.0].into_iter().enumerate() {
            let x = |v: f32| side * v * s;
            let shoulder = [x(0.0024), 0.0115 * s, 0.0];
            let elbow = [x(0.00255), 0.00935 * s, -0.0002 * s];
            let hand = [x(0.0027), 0.0072 * s, -0.0004 * s];
            pb.part(CharacterJoint::Shoulder(i as u32), shoulder);
            pb.tint(105, 175, 92);
            pb.capsule(point(shoulder[0], shoulder[1], shoulder[2]), point(elbow[0], elbow[1], elbow[2]), 0.00065 * s, 8, Material::Moss);
            pb.part(CharacterJoint::Elbow(i as u32), elbow);
            pb.capsule(point(elbow[0], elbow[1], elbow[2]), point(hand[0], hand[1], hand[2]), 0.00065 * s, 8, Material::Moss);
            // The hand itself, so the swing and the elbow bend show.
            pb.tint(235, 198, 165);
            pb.ellipsoid(point(hand[0], hand[1] - 0.0002 * s, hand[2]), point(0.0005 * s, 0.0005 * s, 0.0006 * s), 6, 4, Material::Wood);
        }
        // Legs: hip takes the thigh, the knee the shin and boot.
        for (i, side) in [-1.0_f32, 1.0].into_iter().enumerate() {
            let x = |v: f32| side * v * s;
            let hip = [x(0.0011), 0.0065 * s, 0.0];
            let knee = [x(0.0011), 0.0035 * s, 0.0];
            let foot = [x(0.0010), 0.0005 * s, 0.0];
            pb.part(CharacterJoint::Hip(i as u32), hip);
            pb.tint(110, 82, 58);
            pb.capsule(point(hip[0], hip[1], hip[2]), point(knee[0], knee[1], knee[2]), 0.00075 * s, 8, Material::Soil);
            pb.part(CharacterJoint::Knee(i as u32), knee);
            pb.capsule(point(knee[0], knee[1], knee[2]), point(foot[0], foot[1], foot[2]), 0.00075 * s, 8, Material::Soil);
            pb.cuboid(point(foot[0], 0.0006 * s, -0.00005 * s), point(0.00055 * s, 0.0005 * s, 0.0008 * s), Material::Soil);
        }
        let r = h / PERSON;
        BodySpec {
            name: "Nimble Tiny".into(),
            height: h,
            mass: 60.0 * r * r * r,
            eye: 0.90,
            shape: Shape::Capsule(0.14 * h),
            mesh: pb.build(),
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
