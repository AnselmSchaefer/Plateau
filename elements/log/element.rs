//! Standalone felled log (`elements/log/element.rs`).
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`, unrooted: it lies on `y >= 0`): a barked
//! timber 2 m long and 32 cm thick along X, its sawn ends pale (`Material::Wood`, `solid: true`).
//! Something to carry, lay across a ditch, or load onto a boat (`WORLD_PLAN.md`, phase P: what
//! rests on a mover goes with it, and is left where it is stopped).

use plateau_sdk::*;

struct Log {
    seed: u64,
}

impl Element for Log {
    fn new(seed: u64) -> Self {
        Log { seed }
    }

    fn name(&self) -> &str {
        "Felled Log"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 41);
        let r = 0.16 + s.next(-0.01, 0.01);
        let mut bark = MeshBuilder::new();
        bark.tint(150, 118, 88);
        bark.capsule(point(-0.84, r, 0.0), point(0.84, r, 0.0), r, 12, Material::Wood);
        // Two knots of broken branches, only to look at.
        let mut knots = MeshBuilder::new();
        knots.tint(128, 100, 72);
        let k = s.next(-0.4, 0.4);
        knots.stiff(point(k, 2.0 * r - 0.04, 0.0));
        knots.capsule(point(k, 2.0 * r - 0.02, 0.0), point(k + 0.06, 2.0 * r + 0.1, 0.04), 0.035, 6, Material::Wood);
        let mut sc = SceneBuilder::new();
        let m_bark = sc.add_mesh(bark.build());
        let m_knots = sc.add_mesh(knots.build());
        sc.place(m_bark, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(m_knots, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.build()
    }
}

element!(Log);
