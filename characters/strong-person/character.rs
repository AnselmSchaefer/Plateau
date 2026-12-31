//! A strong, slow person (1.85 m tall): broad shoulders and heavy arms, a bearded, weathered face, a
//! green work shirt with rolled sleeves under braces, a wide belt, canvas trousers and heavy boots.
//! Carries far heavier loads than a standard person and shoves what is in the way, at a deliberate
//! pace (`WORLD_PLAN.md`, phase L).
//!
//! The figure is jointed as the engine walks it: the pelvis is the body (`root`), the chest turns
//! above it (`chest`), the head on the neck (`neck`), each arm at shoulder and elbow, each leg at
//! hip, knee and ankle (the boots stay flat on the ground while planted). Everything is modelled in
//! metres for a 1.85 m body and scaled to the height asked (`character_params()[0]`, 1.4 to 2.4).

use plateau_sdk::character::*;
use plateau_sdk::*;

/// The height the figure is modelled at (metres).
const MODEL: f32 = 1.85;

struct StrongPerson {
    height: f32,
}

/// Colours (sRGB): the tint is the colour the engine draws.
const SKIN: (u8, u8, u8) = (196, 146, 112);
const HAIR: (u8, u8, u8) = (78, 50, 32);
const SHIRT: (u8, u8, u8) = (74, 104, 66);
const BRACES: (u8, u8, u8) = (120, 52, 38);
const BELT: (u8, u8, u8) = (64, 42, 26);
const BRASS: (u8, u8, u8) = (196, 158, 82);
const TROUSERS: (u8, u8, u8) = (112, 98, 76);
const BOOTS: (u8, u8, u8) = (58, 40, 28);
const EYE_WHITE: (u8, u8, u8) = (236, 232, 224);
const EYE_DARK: (u8, u8, u8) = (34, 30, 28);

/// The torso's rings, bottom to top: height, half-width, half-depth, and how far forward (-z) the
/// middle is. The chest is deep, the waist thick, the shoulders broad.
const TORSO: [(f32, f32, f32, f32); 7] = [
    (1.05, 0.165, 0.108, 0.000),
    (1.15, 0.178, 0.116, -0.006),
    (1.27, 0.205, 0.128, -0.012),
    (1.37, 0.226, 0.132, -0.008),
    (1.44, 0.222, 0.118, 0.000),
    (1.50, 0.150, 0.092, 0.004),
    (1.53, 0.078, 0.070, 0.006),
];

/// The torso's half-width, half-depth and middle at height `y`, between its rings.
fn torso_at(y: f32) -> (f32, f32, f32) {
    let first = TORSO[0];
    if y <= first.0 {
        return (first.1, first.2, first.3);
    }
    for w in TORSO.windows(2) {
        let (a, b) = (w[0], w[1]);
        if y <= b.0 {
            let t = (y - a.0) / (b.0 - a.0);
            return (mix(a.1, b.1, t), mix(a.2, b.2, t), mix(a.3, b.3, t));
        }
    }
    let last = TORSO[TORSO.len() - 1];
    (last.1, last.2, last.3)
}

impl Character for StrongPerson {
    fn new(_seed: u64) -> Self {
        let p = character_params();
        let h = if let Some(&v) = p.first() { clamp(v, 1.4, 2.4) } else { MODEL };
        Self { height: h }
    }

    fn body(&self) -> BodySpec {
        let h = self.height;
        let s = h / MODEL;
        // Everything below in model metres, scaled to the body asked.
        let at = |x: f32, y: f32, z: f32| point(x * s, y * s, z * s);
        let piv = |x: f32, y: f32, z: f32| [x * s, y * s, z * s];
        let mut pb = PartsBuilder::new();
        let tint = |pb: &mut PartsBuilder, c: (u8, u8, u8)| {
            pb.tint(c.0, c.1, c.2);
        };

        // The pelvis (the body itself): trousers up to the waist, and the belt.
        tint(&mut pb, TROUSERS);
        pb.loft(
            &[(at(0.0, 0.86, 0.0), 0.145 * s, 0.100 * s), (at(0.0, 0.93, 0.0), 0.172 * s, 0.112 * s), (at(0.0, 1.00, 0.0), 0.174 * s, 0.112 * s), (at(0.0, 1.07, 0.0), 0.166 * s, 0.108 * s)],
            16,
            true,
            Material::Leaf,
        );
        tint(&mut pb, BELT);
        pb.loft(&[(at(0.0, 1.03, 0.0), 0.178 * s, 0.116 * s), (at(0.0, 1.085, 0.0), 0.175 * s, 0.114 * s)], 16, false, Material::Soil);
        tint(&mut pb, BRASS);
        pb.cuboid(at(0.0, 1.058, -0.118), at(0.028, 0.022, 0.008), Material::Stone);

        // The chest, turning above the waist: the shirt, and the braces over the shoulders.
        pb.part(CharacterJoint::Chest, piv(0.0, 1.07, 0.0));
        tint(&mut pb, SHIRT);
        let rings: Vec<(Point, f32, f32)> = TORSO.iter().map(|&(y, w, d, z)| (at(0.0, y, z), w * s, d * s)).collect();
        pb.loft(&rings, 18, true, Material::Leaf);
        tint(&mut pb, BRACES);
        for side in [-1.0f32, 1.0] {
            let x = 0.085 * side;
            let mut path = Vec::new();
            // Down the front from the shoulder, and down the back, each just over the shirt.
            for &y in &[1.08, 1.18, 1.28, 1.38, 1.45] {
                let (w, d, z) = torso_at(y);
                let k = (1.0 - (x / w) * (x / w)).max(0.05).sqrt();
                path.push((at(x, y, z - d * k - 0.006), 0.012 * s));
            }
            path.push((at(x * 1.25, 1.505, 0.0), 0.012 * s));
            for &y in &[1.45, 1.38, 1.28, 1.18, 1.08] {
                let (w, d, z) = torso_at(y);
                let k = (1.0 - (x / w) * (x / w)).max(0.05).sqrt();
                path.push((at(x, y, z + d * k + 0.006), 0.012 * s));
            }
            pb.sweep_tube(&path, 6, true, Material::Soil);
        }

        // The head on its neck: a broad face, a short beard, cropped hair.
        pb.part(CharacterJoint::Neck, piv(0.0, 1.52, 0.0));
        tint(&mut pb, SKIN);
        pb.loft(&[(at(0.0, 1.48, 0.008), 0.064 * s, 0.062 * s), (at(0.0, 1.62, 0.0), 0.058 * s, 0.058 * s)], 12, false, Material::Wood);
        pb.ellipsoid(at(0.0, 1.705, -0.004), at(0.098, 0.122, 0.110), 18, 14, Material::Wood);
        pb.ellipsoid(at(0.0, 1.648, -0.030), at(0.084, 0.068, 0.082), 14, 10, Material::Wood);
        // Nose, and ears.
        pb.ellipsoid(at(0.0, 1.690, -0.110), at(0.017, 0.030, 0.022), 8, 6, Material::Wood);
        for side in [-1.0f32, 1.0] {
            pb.ellipsoid(at(0.097 * side, 1.700, 0.006), at(0.016, 0.032, 0.022), 8, 6, Material::Wood);
        }
        // Eyes under heavy brows.
        for side in [-1.0f32, 1.0] {
            tint(&mut pb, EYE_WHITE);
            pb.ellipsoid(at(0.036 * side, 1.718, -0.094), at(0.016, 0.011, 0.009), 8, 6, Material::Stone);
            tint(&mut pb, EYE_DARK);
            pb.ellipsoid(at(0.036 * side, 1.718, -0.101), at(0.008, 0.008, 0.004), 6, 4, Material::Stone);
            tint(&mut pb, HAIR);
            pb.capsule(at(0.016 * side, 1.738, -0.103), at(0.058 * side, 1.743, -0.093), 0.008 * s, 6, Material::Soil);
        }
        // Cropped hair over the crown and back, and the beard along the jaw and chin.
        tint(&mut pb, HAIR);
        pb.ellipsoid(at(0.0, 1.752, 0.014), at(0.104, 0.090, 0.116), 18, 12, Material::Soil);
        pb.ellipsoid(at(0.0, 1.628, -0.048), at(0.088, 0.060, 0.074), 14, 10, Material::Soil);
        pb.capsule(at(-0.032, 1.668, -0.106), at(0.032, 1.668, -0.106), 0.010 * s, 6, Material::Soil);

        // Heavy arms: the shoulder takes the sleeve and upper arm, the elbow the rolled cuff, the
        // bare forearm and a big hand. Limb 0 is the left (-x), 1 the right.
        for (i, side) in [-1.0f32, 1.0].into_iter().enumerate() {
            let x = |v: f32| v * side;
            pb.part(CharacterJoint::Shoulder(i as u32), piv(x(0.212), 1.462, 0.0));
            tint(&mut pb, SHIRT);
            pb.ellipsoid(at(x(0.216), 1.425, 0.0), at(0.068, 0.066, 0.072), 12, 8, Material::Leaf);
            pb.loft(
                &[(at(x(0.232), 1.44, 0.0), 0.072 * s, 0.072 * s), (at(x(0.242), 1.30, 0.004), 0.068 * s, 0.064 * s), (at(x(0.248), 1.18, 0.010), 0.058 * s, 0.056 * s)],
                12,
                true,
                Material::Leaf,
            );
            pb.part(CharacterJoint::Elbow(i as u32), piv(x(0.248), 1.175, 0.010));
            pb.loft(&[(at(x(0.249), 1.205, 0.010), 0.064 * s, 0.062 * s), (at(x(0.250), 1.145, 0.008), 0.063 * s, 0.061 * s)], 12, true, Material::Leaf);
            tint(&mut pb, SKIN);
            pb.loft(
                &[(at(x(0.249), 1.17, 0.010), 0.055 * s, 0.052 * s), (at(x(0.252), 1.06, 0.002), 0.054 * s, 0.048 * s), (at(x(0.255), 0.935, -0.004), 0.034 * s, 0.031 * s)],
                12,
                true,
                Material::Wood,
            );
            pb.ellipsoid(at(x(0.256), 0.878, -0.010), at(0.028, 0.056, 0.046), 10, 8, Material::Wood);
            pb.ellipsoid(at(x(0.256), 0.820, -0.016), at(0.024, 0.036, 0.040), 10, 6, Material::Wood);
            pb.capsule(at(x(0.244), 0.900, -0.042), at(x(0.240), 0.862, -0.058), 0.014 * s, 6, Material::Wood);
        }

        // Sturdy legs: the hip takes the thigh, the knee the shin and the boot's shaft, the ankle
        // the boot's foot (heel at +z, toe at -z).
        for (i, side) in [-1.0f32, 1.0].into_iter().enumerate() {
            let x = 0.098 * side;
            pb.part(CharacterJoint::Hip(i as u32), piv(x, 0.96, 0.0));
            tint(&mut pb, TROUSERS);
            pb.loft(
                &[(at(x, 0.97, 0.0), 0.094 * s, 0.098 * s), (at(x * 1.02, 0.75, -0.004), 0.082 * s, 0.086 * s), (at(x * 1.02, 0.53, 0.0), 0.064 * s, 0.067 * s)],
                14,
                true,
                Material::Leaf,
            );
            pb.part(CharacterJoint::Knee(i as u32), piv(x * 1.02, 0.51, 0.0));
            pb.loft(
                &[(at(x * 1.02, 0.54, 0.0), 0.065 * s, 0.067 * s), (at(x * 1.02, 0.38, 0.008), 0.062 * s, 0.068 * s), (at(x * 1.02, 0.26, 0.004), 0.054 * s, 0.056 * s)],
                14,
                true,
                Material::Leaf,
            );
            tint(&mut pb, BOOTS);
            pb.loft(&[(at(x * 1.02, 0.28, 0.004), 0.060 * s, 0.062 * s), (at(x * 1.02, 0.10, 0.004), 0.054 * s, 0.056 * s)], 14, true, Material::Soil);
            pb.part(CharacterJoint::Ankle(i as u32), piv(x * 1.02, 0.09, 0.0));
            pb.loft(
                &[
                    (at(x * 1.02, 0.065, 0.050), 0.046 * s, 0.056 * s),
                    (at(x * 1.02, 0.060, -0.010), 0.054 * s, 0.058 * s),
                    (at(x * 1.02, 0.050, -0.110), 0.052 * s, 0.046 * s),
                    (at(x * 1.02, 0.038, -0.180), 0.036 * s, 0.032 * s),
                ],
                14,
                true,
                Material::Soil,
            );
        }
        let r = h / PERSON;
        BodySpec { name: "Strong Person".into(), height: h, mass: 115.0 * r * r * r, eye: 0.92, shape: Shape::Capsule(0.18 * h), mesh: pb.build() }
    }

    fn capabilities(&self) -> Capabilities {
        let h = self.height;
        let r = h / PERSON;
        Capabilities { walk: 0.55 * h, run: 1.45 * h, swim: 0.45 * h, jump: 0.25 * h, strength: 3800.0 * r * r * r, reach: 3.1 * h, grip: 0.15 }
    }

    fn hands(&self) -> Vec<Hand> {
        let s = self.height / PERSON;
        // The right one first: it takes a tool that either could.
        [(1, 1, 1.0f32), (2, 0, -1.0)]
            .map(|(id, limb, side)| Hand::new(id, limb, [0.256 * side * s, 0.84 * s, -0.016 * s], [0.0, 0.0, -1.0], [side, 0.0, 0.0], 0.055 * s, 1e+01 * s * s * s))
            .into()
    }

    fn abilities(&self) -> Vec<Ability> {
        vec![Ability { name: "heavy-shove".into(), verb: Verb::Shove(4.5) }]
    }
}

character!(StrongPerson);
