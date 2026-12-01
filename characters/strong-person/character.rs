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
        let mut pb = PartsBuilder::new();
        // Root: the broad torso, its blue work vest, and the belt at the waist.
        pb.tint(150, 96, 64);
        pb.capsule(point(0.0, 0.80 * s, 0.0), point(0.0, 1.38 * s, 0.0), 0.27 * s, 12, Material::Wood);
        pb.tint(64, 88, 128);
        pb.capsule(point(0.0, 0.98 * s, 0.0), point(0.0, 1.32 * s, 0.0), 0.283 * s, 12, Material::Wood);
        pb.tint(50, 36, 26);
        pb.ellipsoid(point(0.0, 0.84 * s, 0.0), point(0.285 * s, 0.035 * s, 0.195 * s), 12, 4, Material::Soil);

        // Neck & head, with cropped dark hair; the head nods on the neck at the top of the torso.
        pb.part(CharacterJoint::Neck, [0.0, 1.40 * s, 0.0]);
        pb.tint(222, 182, 150);
        pb.ellipsoid(point(0.0, 1.64 * s, 0.0), point(0.16 * s, 0.19 * s, 0.17 * s), 12, 10, Material::Wood);
        pb.tint(66, 44, 28);
        pb.ellipsoid(point(0.0, 1.69 * s, 0.01 * s), point(0.168 * s, 0.16 * s, 0.176 * s), 12, 8, Material::Wood);

        // Heavy arms: the shoulder takes the upper arm, the elbow the forearm and a big hand.
        for (i, side) in [-1.0_f32, 1.0].into_iter().enumerate() {
            let x = |v: f32| side * v * s;
            let shoulder = [x(0.33), 1.34 * s, 0.0];
            let elbow = [x(0.355), 1.09 * s, -0.02 * s];
            let hand = [x(0.36), 0.84 * s, -0.04 * s];
            pb.part(CharacterJoint::Shoulder(i as u32), shoulder);
            pb.tint(175, 118, 82);
            pb.capsule(point(shoulder[0], shoulder[1], shoulder[2]), point(elbow[0], elbow[1], elbow[2]), 0.095 * s, 10, Material::Wood);
            pb.part(CharacterJoint::Elbow(i as u32), elbow);
            pb.capsule(point(elbow[0], elbow[1], elbow[2]), point(hand[0], hand[1], hand[2]), 0.095 * s, 10, Material::Wood);
            pb.tint(200, 140, 100);
            pb.ellipsoid(point(hand[0], hand[1], hand[2]), point(0.09 * s, 0.09 * s, 0.09 * s), 10, 8, Material::Wood);
        }

        // Sturdy legs: the hip takes the thigh, the knee the shin, and dark leather boots the feet.
        for (i, side) in [-1.0_f32, 1.0].into_iter().enumerate() {
            let x = |v: f32| side * v * s;
            let hip = [x(0.15), 0.78 * s, 0.0];
            let knee = [x(0.14), 0.42 * s, 0.0];
            let foot = [x(0.135), 0.06 * s, 0.0];
            pb.part(CharacterJoint::Hip(i as u32), hip);
            pb.tint(86, 66, 52);
            pb.capsule(point(hip[0], hip[1], hip[2]), point(knee[0], knee[1], knee[2]), 0.105 * s, 10, Material::Soil);
            pb.part(CharacterJoint::Knee(i as u32), knee);
            pb.capsule(point(knee[0], knee[1], knee[2]), point(foot[0], foot[1], foot[2]), 0.105 * s, 10, Material::Soil);
            pb.tint(45, 34, 26);
            pb.cuboid(point(foot[0], 0.05 * s, -0.03 * s), point(0.11 * s, 0.055 * s, 0.14 * s), Material::Soil);
        }
        let r = h / PERSON;
        BodySpec {
            name: "Strong Person".into(),
            height: h,
            mass: 115.0 * r * r * r,
            eye: 0.92,
            shape: Shape::Capsule(0.18 * h),
            mesh: pb.build(),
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
