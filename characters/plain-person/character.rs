//! A plain person (1.7 m tall): what a player is before they become anyone, as a character to begin
//! from. It walks, runs, swims, jumps, reaches and carries exactly as a player without a character
//! does at the same height, and can do nothing else. A remix changes what it wants different and
//! leaves the rest as it is.
//!
//! The figure is a simple one, jointed as the engine walks it: the body (trousers to the waist),
//! the chest, the head on its neck, each arm at shoulder and elbow, each leg at hip, knee and
//! ankle. It is modelled in metres for a 1.7 m body and scaled to the height asked
//! (`character_params()[0]`, 0.01 to 2.4).

use plateau_sdk::character::*;
use plateau_sdk::*;

struct PlainPerson {
    height: f32,
}

/// Colours (sRGB): the tint is the colour the engine draws.
const SKIN: (u8, u8, u8) = (205, 160, 128);
const HAIR: (u8, u8, u8) = (52, 44, 40);
const SHIRT: (u8, u8, u8) = (222, 222, 216);
const TROUSERS: (u8, u8, u8) = (72, 96, 134);
const SHOES: (u8, u8, u8) = (58, 60, 70);

impl Character for PlainPerson {
    fn new(_seed: u64) -> Self {
        let height = character_params().first().map_or(PERSON, |&v| clamp(v, 0.01, 2.4));
        Self { height }
    }

    fn body(&self) -> BodySpec {
        let h = self.height;
        let s = h / PERSON;
        let at = |x: f32, y: f32, z: f32| point(x * s, y * s, z * s);
        let ring = |x: f32, y: f32, z: f32, wide: f32, deep: f32| (at(x, y, z), wide * s, deep * s);
        let mut pb = PartsBuilder::new();
        let tint = |pb: &mut PartsBuilder, c: (u8, u8, u8)| {
            pb.tint(c.0, c.1, c.2);
        };

        // The body: the trousers' top.
        tint(&mut pb, TROUSERS);
        pb.loft(&[ring(0.0, 0.80, 0.0, 0.125, 0.085), ring(0.0, 0.88, 0.0, 0.150, 0.098), ring(0.0, 0.99, 0.0, 0.138, 0.090)], 14, true, Material::Leaf);

        // The chest, turning above the waist.
        pb.part(CharacterJoint::Chest, [0.0, 0.98 * s, 0.0]);
        tint(&mut pb, SHIRT);
        pb.loft(
            &[
                ring(0.0, 0.93, 0.0, 0.152, 0.100),
                ring(0.0, 1.08, -0.004, 0.146, 0.096),
                ring(0.0, 1.26, -0.008, 0.176, 0.108),
                ring(0.0, 1.36, 0.0, 0.168, 0.092),
                ring(0.0, 1.42, 0.004, 0.070, 0.062),
            ],
            16,
            true,
            Material::Leaf,
        );

        // The head on its neck.
        pb.part(CharacterJoint::Neck, [0.0, 1.40 * s, 0.0]);
        tint(&mut pb, SKIN);
        pb.loft(&[ring(0.0, 1.38, 0.004, 0.052, 0.050), ring(0.0, 1.50, 0.0, 0.048, 0.048)], 10, false, Material::Wood);
        pb.ellipsoid(at(0.0, 1.575, -0.004), at(0.080, 0.112, 0.094), 16, 12, Material::Wood);
        pb.ellipsoid(at(0.0, 1.560, -0.098), at(0.012, 0.022, 0.016), 6, 5, Material::Wood);
        tint(&mut pb, HAIR);
        pb.ellipsoid(at(0.0, 1.612, 0.016), at(0.088, 0.088, 0.098), 16, 10, Material::Soil);
        for side in [-1.0f32, 1.0] {
            pb.ellipsoid(at(0.030 * side, 1.585, -0.090), at(0.010, 0.008, 0.007), 6, 4, Material::Stone);
        }

        // Arms: limb 0 is the left (-x), 1 the right.
        for (i, side) in [-1.0f32, 1.0].into_iter().enumerate() {
            let x = |v: f32| v * side;
            pb.part(CharacterJoint::Shoulder(i as u32), [x(0.178) * s, 1.335 * s, 0.0]);
            tint(&mut pb, SHIRT);
            pb.loft(&[ring(x(0.176), 1.365, 0.0, 0.050, 0.054), ring(x(0.196), 1.27, 0.0, 0.054, 0.054), ring(x(0.206), 1.17, 0.002, 0.050, 0.048)], 10, true, Material::Leaf);
            tint(&mut pb, SKIN);
            pb.loft(&[ring(x(0.206), 1.18, 0.002, 0.040, 0.040), ring(x(0.212), 1.07, 0.006, 0.036, 0.036)], 10, true, Material::Wood);
            pb.part(CharacterJoint::Elbow(i as u32), [x(0.212) * s, 1.075 * s, 0.006 * s]);
            pb.loft(&[ring(x(0.212), 1.095, 0.006, 0.036, 0.036), ring(x(0.216), 0.97, 0.0, 0.034, 0.032), ring(x(0.218), 0.85, -0.004, 0.024, 0.022)], 10, true, Material::Wood);
            pb.ellipsoid(at(x(0.218), 0.795, -0.010), at(0.020, 0.062, 0.036), 10, 8, Material::Wood);
        }

        // Legs, and the shoes, flat on the ground.
        for (i, side) in [-1.0f32, 1.0].into_iter().enumerate() {
            let x = 0.082 * side;
            pb.part(CharacterJoint::Hip(i as u32), [x * s, 0.88 * s, 0.0]);
            tint(&mut pb, TROUSERS);
            pb.loft(&[ring(x, 0.89, 0.0, 0.078, 0.084), ring(x, 0.68, -0.002, 0.068, 0.072), ring(x, 0.47, 0.0, 0.053, 0.056)], 12, true, Material::Leaf);
            pb.part(CharacterJoint::Knee(i as u32), [x * s, 0.47 * s, 0.0]);
            pb.loft(&[ring(x, 0.50, 0.0, 0.054, 0.057), ring(x, 0.33, 0.008, 0.052, 0.056), ring(x, 0.08, 0.004, 0.044, 0.050)], 12, true, Material::Leaf);
            pb.part(CharacterJoint::Ankle(i as u32), [x * s, 0.08 * s, 0.0]);
            tint(&mut pb, SHOES);
            pb.loft(
                &[ring(x, 0.052, 0.050, 0.036, 0.046), ring(x, 0.052, -0.020, 0.043, 0.050), ring(x, 0.040, -0.110, 0.043, 0.036), ring(x, 0.030, -0.170, 0.028, 0.024)],
                12,
                true,
                Material::Soil,
            );
        }
        let r = h / PERSON;
        BodySpec { name: "Plain Person".into(), height: h, mass: 75.0 * r * r * r, eye: 0.93, shape: Shape::Capsule(0.15 * h), mesh: pb.build() }
    }

    fn capabilities(&self) -> Capabilities {
        let h = self.height;
        let r = h / PERSON;
        Capabilities { walk: 0.8 * h, run: 2.4 * h, swim: 0.6 * h, jump: 0.35 * h, strength: 1400.0 * r * r * r, reach: 3.0 * h, grip: 0.0 }
    }

    fn hands(&self) -> Vec<Hand> {
        let s = self.height / PERSON;
        // The right one first: it takes a tool that either could.
        [(1, 1, 1.0f32), (2, 0, -1.0)]
            .map(|(id, limb, side)| Hand::new(id, limb, [0.23 * side * s, 0.748 * s, -0.034 * s], [0.0, 0.0, -1.0], [side, 0.0, 0.0], 0.045 * s, 5e+00 * s * s * s))
            .into()
    }

    fn abilities(&self) -> Vec<Ability> {
        Vec::new()
    }
}

character!(PlainPerson);
