//! A fast, stocky badger (40 cm tall) built low to the ground, with strong digging claws and a
//! springing pounce (`WORLD_PLAN.md`, phase L).
//!
//! Sculpted with `loft`: a long, low grizzled-grey body over a dark belly, a white wedge of a head
//! with the badger's two black stripes running from the snout over the eyes to the ears, small
//! white-tipped ears, short black legs, pale claws on the front paws, and a short brush of a tail.
//! The mesh is jointed as the engine walks a quadruped: four legs at hip, knee and ankle (the paws
//! stay flat while planted; it walks one foot after another and trots in pairs), the head on the
//! neck, the tail on its own joint.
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

/// Colours (sRGB): the tint is the colour the engine draws.
const BACK: (u8, u8, u8) = (124, 121, 115);
const FLANK: (u8, u8, u8) = (98, 95, 90);
const DARK: (u8, u8, u8) = (26, 25, 24);
const WHITE: (u8, u8, u8) = (238, 236, 230);
const CLAW: (u8, u8, u8) = (220, 208, 178);
const NOSE: (u8, u8, u8) = (22, 20, 20);

struct Badger {
    height: f32,
}

fn cp(x: f32, y: f32, z: f32) -> CharacterPoint {
    CharacterPoint { x, y, z }
}

/// The head's rings, back to front: how far forward (z), the middle's height, half-width and
/// half-height. A wedge that narrows to the snout.
const HEAD: [(f32, f32, f32, f32); 5] = [(-0.170, 0.218, 0.074, 0.068), (-0.230, 0.226, 0.072, 0.066), (-0.300, 0.214, 0.052, 0.046), (-0.370, 0.198, 0.030, 0.027), (-0.410, 0.190, 0.020, 0.018)];

/// The head's middle height, half-width and half-height at `z`, between its rings.
fn head_at(z: f32) -> (f32, f32, f32) {
    for w in HEAD.windows(2) {
        let (a, b) = (w[0], w[1]);
        if z >= b.0 {
            let t = ((z - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
            return (mix(a.1, b.1, t), mix(a.2, b.2, t), mix(a.3, b.3, t));
        }
    }
    let last = HEAD[HEAD.len() - 1];
    (last.1, last.2, last.3)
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
        let at = |x: f32, y: f32, z: f32| point(x * s, y * s, z * s);
        let piv = |x: f32, y: f32, z: f32| [x * s, y * s, z * s];
        let mut pb = PartsBuilder::new();
        let tint = |pb: &mut PartsBuilder, c: (u8, u8, u8)| {
            pb.tint(c.0, c.1, c.2);
        };

        // The body (root): long and low, broadest behind the shoulders, over a dark belly.
        tint(&mut pb, BACK);
        pb.loft(
            &[
                (at(0.0, 0.200, 0.270), 0.040 * s, 0.036 * s),
                (at(0.0, 0.200, 0.225), 0.098 * s, 0.084 * s),
                (at(0.0, 0.196, 0.120), 0.134 * s, 0.104 * s),
                (at(0.0, 0.198, 0.000), 0.140 * s, 0.108 * s),
                (at(0.0, 0.204, -0.100), 0.128 * s, 0.100 * s),
                (at(0.0, 0.210, -0.170), 0.100 * s, 0.084 * s),
                (at(0.0, 0.214, -0.205), 0.074 * s, 0.066 * s),
            ],
            18,
            true,
            Material::Stone,
        );
        tint(&mut pb, FLANK);
        pb.loft(&[(at(0.0, 0.178, 0.200), 0.090 * s, 0.070 * s), (at(0.0, 0.172, 0.0), 0.136 * s, 0.090 * s), (at(0.0, 0.178, -0.170), 0.096 * s, 0.072 * s)], 16, true, Material::Stone);
        tint(&mut pb, DARK);
        pb.loft(&[(at(0.0, 0.142, 0.180), 0.080 * s, 0.050 * s), (at(0.0, 0.130, 0.0), 0.118 * s, 0.058 * s), (at(0.0, 0.150, -0.190), 0.070 * s, 0.050 * s)], 16, true, Material::Soil);

        // The tail: a short brush, pale at its tip.
        pb.part(CharacterJoint::Tail, piv(0.0, 0.205, 0.255));
        tint(&mut pb, FLANK);
        pb.loft(&[(at(0.0, 0.205, 0.250), 0.034 * s, 0.030 * s), (at(0.0, 0.200, 0.300), 0.030 * s, 0.026 * s), (at(0.0, 0.190, 0.340), 0.016 * s, 0.014 * s)], 10, true, Material::Stone);
        tint(&mut pb, WHITE);
        pb.ellipsoid(at(0.0, 0.189, 0.342), at(0.016, 0.014, 0.016), 8, 6, Material::Stone);

        // The head on its neck: white, a black stripe over each eye from the snout to the ear, a
        // black nose, black beads of eyes, small ears tipped with white.
        pb.part(CharacterJoint::Neck, piv(0.0, 0.212, -0.185));
        tint(&mut pb, WHITE);
        let rings: Vec<(Point, f32, f32)> = HEAD.iter().map(|&(z, y, w, hh)| (at(0.0, y, z), w * s, hh * s)).collect();
        pb.loft(&rings, 16, true, Material::Stone);
        // Its jaw and throat, dark beneath.
        tint(&mut pb, DARK);
        pb.loft(&[(at(0.0, 0.180, -0.170), 0.060 * s, 0.040 * s), (at(0.0, 0.176, -0.260), 0.040 * s, 0.030 * s), (at(0.0, 0.180, -0.330), 0.020 * s, 0.016 * s)], 12, true, Material::Soil);
        for side in [-1.0f32, 1.0] {
            // The stripe, on the head's surface, a little way to the side of its crown.
            let mut stripe = Vec::new();
            for k in 0..=6 {
                let z = mix(-0.385, -0.170, k as f32 / 6.0);
                let (y, w, hh) = head_at(z);
                let across: f32 = 0.52;
                let up = (1.0 - across * across).sqrt();
                stripe.push((at(side * (across * w + 0.002), y + up * hh + 0.003, z), (0.32 * w + 0.002) * s, 0.010 * s));
            }
            tint(&mut pb, DARK);
            pb.loft(&stripe, 8, true, Material::Soil);
            // The eye, in the stripe.
            let (y, w, hh) = head_at(-0.300);
            tint(&mut pb, NOSE);
            pb.ellipsoid(at(side * 0.62 * w, y + 0.62 * hh, -0.300), at(0.009, 0.008, 0.009), 8, 6, Material::Stone);
            // The ear: rounded, dark, its rim white.
            tint(&mut pb, DARK);
            pb.ellipsoid(at(side * 0.058, 0.272, -0.180), at(0.020, 0.022, 0.010), 10, 6, Material::Soil);
            tint(&mut pb, WHITE);
            pb.ellipsoid(at(side * 0.060, 0.284, -0.178), at(0.018, 0.010, 0.010), 10, 6, Material::Stone);
        }
        tint(&mut pb, NOSE);
        pb.ellipsoid(at(0.0, 0.192, -0.420), at(0.020, 0.016, 0.012), 10, 6, Material::Stone);

        // Four short, powerful legs (front pair at -z, the way it faces): 0 front-left, 1
        // front-right, 2 back-left, 3 back-right; each at hip, knee and ankle, the paw on the
        // ankle (with pale digging claws on the front ones).
        let legs = [(-0.072_f32, -0.110_f32, true), (0.072, -0.110, true), (-0.074, 0.140, false), (0.074, 0.140, false)];
        for (i, &(x, z, front)) in legs.iter().enumerate() {
            let thick = if front { 0.040 } else { 0.044 };
            pb.part(CharacterJoint::Hip(i as u32), piv(x, 0.170, z));
            tint(&mut pb, DARK);
            pb.loft(&[(at(x, 0.190, z), (thick + 0.012) * s, (thick + 0.018) * s), (at(x, 0.130, z), thick * s, (thick + 0.006) * s), (at(x, 0.100, z), (thick - 0.006) * s, (thick - 0.004) * s)], 10, true, Material::Soil);
            pb.part(CharacterJoint::Knee(i as u32), piv(x, 0.095, z));
            pb.loft(&[(at(x, 0.105, z), (thick - 0.006) * s, (thick - 0.004) * s), (at(x, 0.040, z), (thick - 0.012) * s, (thick - 0.010) * s)], 10, true, Material::Soil);
            pb.part(CharacterJoint::Ankle(i as u32), piv(x, 0.035, z));
            pb.loft(
                &[(at(x, 0.024, z + 0.020), 0.026 * s, 0.022 * s), (at(x, 0.022, z - 0.010), 0.030 * s, 0.022 * s), (at(x, 0.016, z - 0.040), 0.026 * s, 0.015 * s)],
                10,
                true,
                Material::Soil,
            );
            if front {
                tint(&mut pb, CLAW);
                for k in [-1.0f32, 0.0, 1.0] {
                    let cx = x + k * 0.014;
                    pb.capsule(at(cx, 0.012, z - 0.044), at(cx, 0.005, z - 0.068), 0.004 * s, 5, Material::Stone);
                }
            }
        }

        // Collision: rear body, front body, and head balls. Feet at y = 0.
        let shape = Shape::Balls(vec![
            Ball { center: cp(0.0, 0.15 * s, 0.12 * s), radius: 0.15 * s },
            Ball { center: cp(0.0, 0.15 * s, -0.10 * s), radius: 0.15 * s },
            Ball { center: cp(0.0, 0.22 * s, -0.32 * s), radius: 0.09 * s },
        ]);

        let r = h / REF_HEIGHT;
        BodySpec {
            name: "Badger".into(),
            height: h,
            // About 12 kg at 40 cm (cap: 1000 * r^3 = 13 kg).
            mass: 920.0 * r * r * r,
            eye: 0.62,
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
