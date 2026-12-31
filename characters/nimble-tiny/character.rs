//! A nimble tiny explorer (1.7 cm tall): lithe, quick for their size, and a climber of sheer walls.
//! A pointed orange cap over auburn hair, a belted leaf-green tunic with a short cape of leaf down
//! the back, a satchel on a strap, brown leggings and soft boots with curled toes
//! (`WORLD_PLAN.md`, phase L).
//!
//! The figure is jointed as the engine walks it: the pelvis is the body (`root`), the chest turns
//! above it (`chest`), the head on the neck (`neck`), each arm at shoulder and elbow, each leg at
//! hip, knee and ankle (the boots stay flat on the ground while planted). It is modelled in the
//! metres of a 1.7 m figure and scaled to the height asked (`character_params()[0]`, 1 to 4 cm).

use plateau_sdk::character::*;
use plateau_sdk::*;

/// The height the figure is modelled at (it is drawn `height / MODEL` of that).
const MODEL: f32 = 1.7;

struct NimbleTiny {
    height: f32,
}

/// Colours (sRGB): the tint is the colour the engine draws.
const SKIN: (u8, u8, u8) = (238, 196, 160);
const CHEEK: (u8, u8, u8) = (232, 160, 136);
const HAIR: (u8, u8, u8) = (150, 70, 34);
const CAP: (u8, u8, u8) = (222, 112, 46);
const TUNIC: (u8, u8, u8) = (104, 162, 72);
const CAPE: (u8, u8, u8) = (66, 120, 52);
const BELT: (u8, u8, u8) = (96, 62, 34);
const LEGGINGS: (u8, u8, u8) = (124, 90, 60);
const BOOTS: (u8, u8, u8) = (78, 58, 40);
const SATCHEL: (u8, u8, u8) = (150, 104, 60);
const EYE_WHITE: (u8, u8, u8) = (244, 240, 232);
const EYE_DARK: (u8, u8, u8) = (46, 72, 40);

/// The torso's rings, bottom to top: height, half-width, half-depth, and how far forward (-z) the
/// middle is. Slim, with a straight back.
const TORSO: [(f32, f32, f32, f32); 7] = [
    (0.96, 0.138, 0.094, 0.000),
    (1.06, 0.144, 0.098, -0.004),
    (1.18, 0.160, 0.104, -0.008),
    (1.29, 0.170, 0.100, -0.004),
    (1.36, 0.158, 0.088, 0.002),
    (1.41, 0.100, 0.068, 0.006),
    (1.44, 0.054, 0.050, 0.008),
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

impl Character for NimbleTiny {
    fn new(_seed: u64) -> Self {
        let p = character_params();
        let h = if let Some(&v) = p.first() { clamp(v, 0.01, 0.04) } else { TINY };
        Self { height: h }
    }

    fn body(&self) -> BodySpec {
        let h = self.height;
        let s = h / MODEL;
        let at = |x: f32, y: f32, z: f32| point(x * s, y * s, z * s);
        let piv = |x: f32, y: f32, z: f32| [x * s, y * s, z * s];
        let mut pb = PartsBuilder::new();
        let tint = |pb: &mut PartsBuilder, c: (u8, u8, u8)| {
            pb.tint(c.0, c.1, c.2);
        };

        // The pelvis (the body itself): leggings, the tunic's skirt flaring over them, the satchel.
        tint(&mut pb, LEGGINGS);
        pb.loft(&[(at(0.0, 0.78, 0.0), 0.120 * s, 0.084 * s), (at(0.0, 0.86, 0.0), 0.140 * s, 0.092 * s), (at(0.0, 0.98, 0.0), 0.138 * s, 0.092 * s)], 14, true, Material::Soil);
        tint(&mut pb, TUNIC);
        pb.loft(
            &[(at(0.0, 0.99, 0.0), 0.146 * s, 0.100 * s), (at(0.0, 0.88, 0.0), 0.162 * s, 0.114 * s), (at(0.0, 0.76, 0.004), 0.184 * s, 0.132 * s)],
            16,
            false,
            Material::Leaf,
        );
        tint(&mut pb, BELT);
        pb.loft(&[(at(0.0, 0.955, 0.0), 0.150 * s, 0.104 * s), (at(0.0, 0.995, 0.0), 0.148 * s, 0.102 * s)], 16, false, Material::Soil);
        tint(&mut pb, SATCHEL);
        pb.loft(&[(at(0.165, 0.80, 0.02), 0.030 * s, 0.070 * s), (at(0.170, 0.93, 0.02), 0.030 * s, 0.075 * s)], 8, true, Material::Soil);
        pb.loft(&[(at(0.170, 0.905, 0.02), 0.034 * s, 0.078 * s), (at(0.170, 0.94, 0.02), 0.034 * s, 0.078 * s)], 8, true, Material::Soil);

        // The chest, turning above the waist: the tunic, the satchel's strap across it, and a
        // short cape of leaf down the back.
        pb.part(CharacterJoint::Chest, piv(0.0, 0.98, 0.0));
        tint(&mut pb, TUNIC);
        let rings: Vec<(Point, f32, f32)> = TORSO.iter().map(|&(y, w, d, z)| (at(0.0, y, z), w * s, d * s)).collect();
        pb.loft(&rings, 18, true, Material::Leaf);
        tint(&mut pb, SATCHEL);
        let mut strap = Vec::new();
        for k in 0..=6 {
            let t = k as f32 / 6.0;
            let (y, x) = (mix(1.38, 0.99, t), mix(-0.12, 0.15, t));
            let (w, d, z) = torso_at(y);
            let q = (1.0 - (x / w) * (x / w)).max(0.05).sqrt();
            strap.push((at(x, y, z - d * q - 0.006), 0.010 * s));
        }
        pb.sweep_tube(&strap, 6, true, Material::Soil);
        tint(&mut pb, CAPE);
        pb.ribbon(
            &[
                (at(0.0, 1.42, 0.080), 0.120 * s, point(0.0, 0.3, 1.0)),
                (at(0.0, 1.27, 0.125), 0.160 * s, point(0.0, 0.2, 1.0)),
                (at(0.0, 1.10, 0.160), 0.165 * s, point(0.0, 0.15, 1.0)),
                (at(0.0, 0.95, 0.185), 0.100 * s, point(0.0, 0.1, 1.0)),
                (at(0.0, 0.87, 0.195), 0.012 * s, point(0.0, 0.1, 1.0)),
            ],
            Material::Leaf,
        );

        // The head on its neck: a round face with big eyes, auburn hair, and the pointed cap
        // leaning back.
        pb.part(CharacterJoint::Neck, piv(0.0, 1.43, 0.0));
        tint(&mut pb, SKIN);
        pb.loft(&[(at(0.0, 1.40, 0.006), 0.046 * s, 0.046 * s), (at(0.0, 1.50, 0.0), 0.042 * s, 0.042 * s)], 10, false, Material::Wood);
        pb.ellipsoid(at(0.0, 1.570, -0.004), at(0.104, 0.124, 0.110), 18, 14, Material::Wood);
        pb.ellipsoid(at(0.0, 1.522, -0.026), at(0.084, 0.070, 0.082), 14, 10, Material::Wood);
        pb.ellipsoid(at(0.0, 1.545, -0.110), at(0.014, 0.018, 0.016), 8, 6, Material::Wood);
        for side in [-1.0f32, 1.0] {
            // Ears a little pointed, and rosy cheeks.
            pb.loft(&[(at(0.098 * side, 1.56, 0.010), 0.010 * s, 0.022 * s), (at(0.130 * side, 1.61, 0.030), 0.004 * s, 0.008 * s)], 6, true, Material::Wood);
            tint(&mut pb, CHEEK);
            pb.ellipsoid(at(0.060 * side, 1.535, -0.085), at(0.022, 0.014, 0.010), 8, 4, Material::Wood);
            tint(&mut pb, EYE_WHITE);
            pb.ellipsoid(at(0.040 * side, 1.580, -0.093), at(0.022, 0.018, 0.012), 10, 6, Material::Stone);
            tint(&mut pb, EYE_DARK);
            pb.ellipsoid(at(0.040 * side, 1.578, -0.103), at(0.012, 0.013, 0.005), 8, 4, Material::Stone);
            tint(&mut pb, HAIR);
            pb.capsule(at(0.020 * side, 1.612, -0.100), at(0.060 * side, 1.616, -0.090), 0.006 * s, 6, Material::Soil);
            tint(&mut pb, SKIN);
        }
        tint(&mut pb, HAIR);
        pb.ellipsoid(at(0.0, 1.590, 0.030), at(0.112, 0.118, 0.100), 16, 12, Material::Soil);
        for side in [-1.0f32, 1.0] {
            pb.ellipsoid(at(0.090 * side, 1.500, 0.040), at(0.032, 0.060, 0.048), 10, 8, Material::Soil);
        }
        tint(&mut pb, CAP);
        pb.loft(
            &[
                (at(0.0, 1.615, 0.004), 0.118 * s, 0.122 * s),
                (at(0.0, 1.680, 0.018), 0.096 * s, 0.100 * s),
                (at(0.0, 1.750, 0.050), 0.058 * s, 0.060 * s),
                (at(0.0, 1.800, 0.110), 0.026 * s, 0.026 * s),
                (at(0.0, 1.810, 0.170), 0.006 * s, 0.006 * s),
            ],
            14,
            true,
            Material::Leaf,
        );
        pb.loft(&[(at(0.0, 1.605, 0.004), 0.124 * s, 0.128 * s), (at(0.0, 1.635, 0.006), 0.122 * s, 0.126 * s)], 14, true, Material::Leaf);

        // Slim arms: the shoulder takes the tunic's sleeve, the elbow the bare forearm and hand.
        for (i, side) in [-1.0f32, 1.0].into_iter().enumerate() {
            let x = |v: f32| v * side;
            pb.part(CharacterJoint::Shoulder(i as u32), piv(x(0.165), 1.36, 0.0));
            tint(&mut pb, TUNIC);
            pb.ellipsoid(at(x(0.166), 1.330, 0.0), at(0.050, 0.050, 0.052), 10, 8, Material::Leaf);
            pb.loft(&[(at(x(0.175), 1.34, 0.0), 0.050 * s, 0.050 * s), (at(x(0.184), 1.10, 0.008), 0.046 * s, 0.044 * s)], 10, true, Material::Leaf);
            pb.part(CharacterJoint::Elbow(i as u32), piv(x(0.184), 1.09, 0.008));
            tint(&mut pb, SKIN);
            pb.loft(&[(at(x(0.184), 1.10, 0.008), 0.036 * s, 0.035 * s), (at(x(0.188), 0.87, 0.0), 0.026 * s, 0.024 * s)], 10, true, Material::Wood);
            pb.ellipsoid(at(x(0.189), 0.825, -0.006), at(0.022, 0.044, 0.034), 8, 6, Material::Wood);
            pb.capsule(at(x(0.180), 0.845, -0.030), at(x(0.177), 0.815, -0.040), 0.010 * s, 6, Material::Wood);
        }

        // Legs: the hip takes the thigh, the knee the shin and the boot's cuff, the ankle the soft
        // boot with its curled toe (heel at +z, toe at -z).
        for (i, side) in [-1.0f32, 1.0].into_iter().enumerate() {
            let x = 0.078 * side;
            pb.part(CharacterJoint::Hip(i as u32), piv(x, 0.86, 0.0));
            tint(&mut pb, LEGGINGS);
            pb.loft(&[(at(x, 0.87, 0.0), 0.068 * s, 0.070 * s), (at(x, 0.66, -0.004), 0.058 * s, 0.060 * s), (at(x, 0.47, 0.0), 0.046 * s, 0.048 * s)], 12, true, Material::Soil);
            pb.part(CharacterJoint::Knee(i as u32), piv(x, 0.46, 0.0));
            pb.loft(&[(at(x, 0.48, 0.0), 0.047 * s, 0.048 * s), (at(x, 0.34, 0.008), 0.044 * s, 0.050 * s), (at(x, 0.20, 0.004), 0.034 * s, 0.036 * s)], 12, true, Material::Soil);
            tint(&mut pb, BOOTS);
            pb.loft(&[(at(x, 0.23, 0.004), 0.046 * s, 0.048 * s), (at(x, 0.19, 0.004), 0.044 * s, 0.046 * s), (at(x, 0.08, 0.004), 0.040 * s, 0.042 * s)], 12, true, Material::Soil);
            pb.part(CharacterJoint::Ankle(i as u32), piv(x, 0.075, 0.0));
            pb.loft(
                &[
                    (at(x, 0.052, 0.040), 0.036 * s, 0.046 * s),
                    (at(x, 0.050, -0.010), 0.040 * s, 0.048 * s),
                    (at(x, 0.040, -0.090), 0.036 * s, 0.036 * s),
                    (at(x, 0.034, -0.150), 0.022 * s, 0.022 * s),
                    (at(x, 0.060, -0.190), 0.008 * s, 0.008 * s),
                ],
                12,
                true,
                Material::Soil,
            );
        }
        let r = h / PERSON;
        BodySpec { name: "Nimble Tiny".into(), height: h, mass: 60.0 * r * r * r, eye: 0.92, shape: Shape::Capsule(0.14 * h), mesh: pb.build() }
    }

    fn capabilities(&self) -> Capabilities {
        let h = self.height;
        let r = h / PERSON;
        Capabilities { walk: 1.25 * h, run: 3.4 * h, swim: 0.9 * h, jump: 0.55 * h, strength: 900.0 * r * r * r, reach: 3.2 * h, grip: 0.95 }
    }

    fn hands(&self) -> Vec<Hand> {
        let s = self.height / PERSON;
        // The right one first: it takes a tool that either could.
        [(1, 1, 1.0f32), (2, 0, -1.0)]
            .map(|(id, limb, side)| Hand::new(id, limb, [0.189 * side * s, 0.815 * s, -0.02 * s], [0.0, 0.0, -1.0], [side, 0.0, 0.0], 0.042 * s, 4e+00 * s * s * s))
            .into()
    }

    fn abilities(&self) -> Vec<Ability> {
        vec![Ability { name: "wall-climb".into(), verb: Verb::Climb(0.95) }, Ability { name: "spring-leap".into(), verb: Verb::Leap(1.35) }]
    }
}

character!(NimbleTiny);
