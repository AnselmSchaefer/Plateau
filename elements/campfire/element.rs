//! A campfire (ISLAND_PLAN.md, I5): a ring of stones with embers in it that never go out by themselves.
//! It gives off 25 kW, felt within 2 m. Dry wood left close to it catches fire; wood from a pond dries
//! first. Its stones do not burn.

use plateau_sdk::*;

struct Campfire {
    seed: u64,
}

impl Element for Campfire {
    fn new(seed: u64) -> Self {
        Campfire { seed }
    }

    fn name(&self) -> &str {
        "Campfire"
    }

    fn scene(&self) -> Scene {
        let mut r = Seeds::of(self.seed, 3);
        let mut ring = MeshBuilder::new();
        for k in 0..9 {
            let a = TAU * k as f32 / 9.0;
            let shade = (120.0 + r.next(-18.0, 18.0)) as u8;
            ring.tint(shade, shade, shade);
            ring.ellipsoid(point(0.36 * cos(a), 0.07, 0.36 * sin(a)), point(0.11, 0.08 + r.next(-0.01, 0.01), 0.10), 8, 5, Material::Stone);
        }
        let mut embers = MeshBuilder::new();
        embers.tint(255, 118, 44);
        embers.ellipsoid(point(0.0, 0.03, 0.0), point(0.24, 0.05, 0.24), 10, 5, Material::Leaf);
        embers.tint(255, 190, 80);
        for k in 0..5 {
            let a = TAU * k as f32 / 5.0;
            embers.cone(point(0.10 * cos(a), 0.05, 0.10 * sin(a)), 0.22 + r.next(0.0, 0.1), 0.05, 6, Material::Leaf);
        }
        let mut s = SceneBuilder::new();
        let (a, b) = (s.add_mesh(ring.build()), s.add_mesh(embers.build()));
        s.place(a, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.place(b, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        s.light(1, point(0.0, 0.4, 0.0), [1.0, 0.56, 0.24], 2.4, 9.0);
        s.build()
    }

    fn workings(&self) -> Workings {
        Workings { hearth: Some(Hearth::new(point(0.0, 0.2, 0.0), 25_000.0, 2.0)), tinder: Some(Tinder::new(2_000.0, 0.0, 1.0)), ..Workings::default() }
    }
}

element!(Campfire);
