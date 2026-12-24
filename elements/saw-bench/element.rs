//! A saw bench (ISLAND_PLAN.md, I5): a bed 3 m long at the height of a hip, and a blade over it. What of
//! wood is laid in the bed is cut into lengths of half a metre, as long as something turns its shaft: it
//! does not ask what the wood was. Each cut wastes a centimetre of it. With nothing on its shaft it is a
//! table.

use plateau_sdk::*;

struct Bench;

impl Element for Bench {
    fn new(_seed: u64) -> Self {
        Bench
    }

    fn name(&self) -> &str {
        "Saw bench"
    }

    fn scene(&self) -> Scene {
        let mut m = MeshBuilder::new();
        m.tint(168, 128, 88);
        m.cuboid(point(0.0, 0.52, 0.0), point(1.5, 0.03, 0.34), Material::Wood);
        m.tint(128, 96, 66);
        // Rails, so that what is round stays.
        for z in [-0.31f32, 0.31] {
            m.cuboid(point(0.0, 0.62, z), point(1.5, 0.07, 0.03), Material::Wood);
        }
        for x in [-1.35f32, 1.35] {
            for z in [-0.28f32, 0.28] {
                m.cuboid(point(x, 0.15, z), point(0.05, 0.34, 0.05), Material::Wood);
            }
        }
        let mut saw = MeshBuilder::new();
        saw.tint(184, 188, 196);
        saw.lathe(point(0.0, 0.0, 0.0), &[(0.0, -0.004), (0.28, -0.004), (0.28, 0.004), (0.0, 0.004)], 24, Material::Stone);
        saw.tint(120, 90, 60);
        let mut s = SceneBuilder::new();
        let (a, b) = (s.add_mesh(m.build()), s.add_mesh(saw.build()));
        s.place(a, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.spawn(1, b, point(-1.0, 1.20, 0.0), Quat::from_axis_angle(point(0.0, 0.0, 1.0), PI / 2.0), point(1.0, 1.0, 1.0), false);
        s.build()
    }

    fn workings(&self) -> Workings {
        Workings {
            mill: Some(Mill::new(1, "saw", point(0.0, 0.75, 0.0), point(1.5, 0.22, 0.28), &[Material::Wood, Material::Leaf, Material::Moss], 0.5).cuts(0.01, 40_000.0)),
            shaft: Some(Shaft::new(1, point(-1.5, 0.9, 0.0), 2.5)),
            ..Workings::default()
        }
    }
}

element!(Bench);
