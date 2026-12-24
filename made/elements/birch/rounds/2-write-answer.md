```rust
//! A slender silver birch, four metres tall (`made/elements/birch/element.rs`).
//!
//! A procedural `Scene` element. The trunk is one solid, round and straight from its flared root
//! foot (sunk a little below `y = 0`) up into a small crown. Its lowest part is darker, furrowed
//! bark, and the rest is white with black lenticels. Branches, hanging twigs and leaves are
//! decoration and not solid. Only the trunk and its root foot collide. A saw that goes across it
//! low down therefore takes off one long, round, straight piece of timber, and leaves a short
//! stump in the ground.

use plateau_sdk::*;

struct Birch {
    seed: u64,
}

/// The trunk's profile: (height, radius), from the sunk root foot to the tip.
const PROFILE: [(f32, f32); 13] = [
    (-0.20, 0.17),
    (-0.05, 0.15),
    (0.10, 0.12),
    (0.30, 0.105),
    (0.60, 0.098),
    (1.00, 0.094),
    (1.50, 0.090),
    (2.00, 0.085),
    (2.50, 0.075),
    (2.90, 0.060),
    (3.30, 0.042),
    (3.60, 0.026),
    (3.85, 0.012),
];

/// The trunk's radius at height `y`, read along the profile.
fn radius_at(y: f32) -> f32 {
    if y <= PROFILE[0].0 {
        return PROFILE[0].1;
    }
    for k in 0..PROFILE.len() - 1 {
        let (y0, r0) = PROFILE[k];
        let (y1, r1) = PROFILE[k + 1];
        if y <= y1 {
            return mix(r0, r1, (y - y0) / (y1 - y0));
        }
    }
    PROFILE[PROFILE.len() - 1].1
}

impl Birch {
    /// How far the trunk's axis has drifted at height `y`. This is a faint, seeded bow of at most
    /// a few centimetres at the top, so it still reads as straight timber.
    fn axis(&self, y: f32) -> Point {
        let mut rng = Seeds::of(self.seed, 7);
        let lx = rng.next(-0.05, 0.05);
        let lz = rng.next(-0.05, 0.05);
        let t = max(y, 0.0) / 4.0;
        point(lx * t * t, y, lz * t * t)
    }

    fn trunk_knots(&self, from: f32, to: f32) -> Vec<(Point, f32)> {
        let mut knots = vec![(self.axis(from), radius_at(from))];
        for &(y, r) in PROFILE.iter() {
            if y > from + 1e-4 && y < to - 1e-4 {
                knots.push((self.axis(y), r));
            }
        }
        knots.push((self.axis(to), radius_at(to)));
        knots
    }
}

impl Element for Birch {
    fn new(seed: u64) -> Self {
        Birch { seed }
    }

    fn name(&self) -> &str {
        "Silver Birch"
    }

    fn scene(&self) -> Scene {
        let mut rng = Seeds::of(self.seed, 1);

        // Mesh 0, solid: the trunk and its root foot. This is the timber.
        let mut wood = MeshBuilder::new();
        // Dark, rough base bark.
        wood.tint(118, 110, 102);
        wood.sweep_tube(&self.trunk_knots(-0.20, 0.55), 12, true, Material::Wood);
        // White birch bark above.
        wood.tint(238, 235, 226);
        wood.sweep_tube(&self.trunk_knots(0.45, 3.85), 12, true, Material::Wood);
        // A flared foot of short roots that sink into the ground.
        wood.tint(110, 100, 90);
        let roots = 5;
        let turn = rng.next(0.0, TAU);
        for i in 0..roots {
            let a = turn + i as f32 * TAU / roots as f32 + rng.next(-0.25, 0.25);
            let (c, s) = (cos(a), sin(a));
            let reach = rng.next(0.26, 0.38);
            wood.sweep_tube(
                &[
                    (point(c * 0.06, 0.08, s * 0.06), 0.06),
                    (point(c * reach * 0.55, -0.02, s * reach * 0.55), 0.045),
                    (point(c * reach, -0.16, s * reach), 0.02),
                ],
                7,
                true,
                Material::Wood,
            );
        }

        // Mesh 1, not solid: black lenticels and flecks on the white bark.
        let mut flecks = MeshBuilder::new();
        flecks.tint(42, 40, 38);
        for _ in 0..110 {
            let y = rng.next(0.55, 3.2);
            let a = rng.next(0.0, TAU);
            let r = radius_at(y) + 0.003;
            let w = rng.next(0.012, 0.045);
            let half = rng.next(0.003, 0.008);
            let centre = self.axis(y);
            let mut knots = Vec::with_capacity(3);
            for t in [-1.0f32, 0.0, 1.0] {
                let ang = a + t * w / r;
                let (c, s) = (cos(ang), sin(ang));
                knots.push((centre + point(c * r, 0.0, s * r), half, point(c, 0.0, s)));
            }
            flecks.ribbon(&knots, Material::Wood);
        }

        // Mesh 2, not solid: branches and drooping twigs.
        // Mesh 3, not solid: pale green leaves.
        let mut twigs = MeshBuilder::new();
        twigs.tint(92, 72, 60);
        let mut leaves = MeshBuilder::new();
        let up = point(0.0, 1.0, 0.0);
        let branches = 10;
        let spin = rng.next(0.0, TAU);
        for i in 0..branches {
            let y0 = 2.35 + i as f32 * 0.13 + rng.next(-0.04, 0.04);
            let a = spin + i as f32 * 2.4 + rng.next(-0.3, 0.3);
            let dir = point(cos(a), 0.0, sin(a));
            let len = max(0.25, 0.85 - (y0 - 2.35) * 0.4) * rng.next(0.85, 1.1);
            let start = self.axis(y0) + dir * (radius_at(y0) * 0.5);
            let mid = start + dir * (len * 0.5) + up * (len * 0.4);
            let end = start + dir * len + up * (len * 0.3);
            twigs.sweep_tube(&[(start, 0.026), (mid, 0.016), (end, 0.006)], 6, true, Material::Wood);

            // Twigs hang from the middle and the end of each branch.
            for (k, from) in [mid, end].into_iter().enumerate() {
                let side = point(-dir.z, 0.0, dir.x) * rng.next(-0.12, 0.12);
                let drop = rng.next(0.35, 0.6) * if k == 0 { 0.8 } else { 1.0 };
                let p1 = from + dir * 0.08 + side * 0.5 - up * (drop * 0.3);
                let p2 = from + dir * 0.13 + side - up * drop;
                twigs.sweep_tube(&[(from, 0.006), (p1, 0.004), (p2, 0.002)], 4, false, Material::Wood);
                for (j, at) in [from, p1, p2, (p1 + p2) * 0.5].into_iter().enumerate() {
                    let g = 190 + ((i * 7 + j * 11 + k * 5) % 40) as u8;
                    leaves.tint(150, g, 90);
                    let rr = rng.next(0.08, 0.13);
                    leaves.ellipsoid(at + point(0.0, -0.02, 0.0), point(rr, rr * 0.75, rr), 6, 4, Material::Leaf);
                }
            }
        }
        // A light tuft about the leader's tip.
        leaves.tint(168, 220, 104);
        let top = self.axis(3.82);
        leaves.ellipsoid(top + point(0.0, 0.03, 0.0), point(0.16, 0.14, 0.16), 7, 5, Material::Leaf);
        for i in 0..4 {
            let a = spin + i as f32 * TAU / 4.0;
            let at = self.axis(3.55) + point(cos(a) * 0.16, 0.0, sin(a) * 0.16);
            leaves.ellipsoid(at, point(0.12, 0.09, 0.12), 6, 4, Material::Leaf);
        }

        let mut sc = SceneBuilder::new();
        let m_wood = sc.add_mesh(wood.build());
        let m_flecks = sc.add_mesh(flecks.build());
        let m_twigs = sc.add_mesh(twigs.build());
        let m_leaves = sc.add_mesh(leaves.build());
        let one = point(1.0, 1.0, 1.0);
        let o = point(0.0, 0.0, 0.0);
        sc.place(m_wood, o, Quat::IDENTITY, one, true);
        sc.place(m_flecks, o, Quat::IDENTITY, one, false);
        sc.place(m_twigs, o, Quat::IDENTITY, one, false);
        sc.place(m_leaves, o, Quat::IDENTITY, one, false);
        sc.build()
    }
}

element!(Birch);
```