//! An outboard motor for a small boat (ISLAND_PLAN.md, I5). It clamps to a `transom`, and to nothing else:
//! it is no use to a car.

use plateau_sdk::*;

struct Outboard;

impl Element for Outboard {
    fn new(_seed: u64) -> Self {
        Outboard
    }

    fn name(&self) -> &str {
        "Outboard motor"
    }

    fn scene(&self) -> Scene {
        let mut m = MeshBuilder::new();
        m.tint(196, 60, 44);
        m.ellipsoid(point(0.0, 0.62, 0.0), point(0.12, 0.14, 0.18), 12, 8, Material::Wood);
        m.tint(70, 72, 78);
        m.capsule(point(0.0, 0.10, 0.0), point(0.0, 0.52, 0.0), 0.03, 8, Material::Stone);
        let mut s = SceneBuilder::new();
        let mesh = s.add_mesh(m.build());
        s.place(mesh, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.build()
    }

    fn parts(&self) -> Vec<Part> {
        vec![Part::motor(point(0.0, 0.62, 0.0), 3_000.0, 12.0, &[])]
    }

    fn workings(&self) -> Workings {
        Workings { plug: Some(Plug::new(1, "transom", point(0.0, 0.5, 0.0))), tank: Some(Tank::full(4.0e6, &[Material::Wood])), ..Workings::default() }
    }
}

element!(Outboard);
