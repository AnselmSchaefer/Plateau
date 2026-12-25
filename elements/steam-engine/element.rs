//! A little steam engine (ISLAND_PLAN.md, I5), by someone who never saw the roadster: 5 kW, slow and
//! heavy, with a boiler that takes wood, leaves or moss. It knows of an `engine-mount` and no more.

use plateau_sdk::*;

struct Steam;

impl Element for Steam {
    fn new(_seed: u64) -> Self {
        Steam
    }

    fn name(&self) -> &str {
        "Steam engine"
    }

    fn scene(&self) -> Scene {
        let mut m = MeshBuilder::new();
        m.tint(154, 92, 58);
        m.capsule(point(0.0, 0.15, -0.14), point(0.0, 0.15, 0.14), 0.13, 14, Material::Stone);
        m.tint(58, 58, 62);
        m.capsule(point(0.0, 0.26, -0.12), point(0.0, 0.34, -0.12), 0.035, 10, Material::Stone);
        m.cuboid(point(0.0, 0.015, 0.0), point(0.16, 0.015, 0.22), Material::Stone);
        let mut s = SceneBuilder::new();
        let mesh = s.add_mesh(m.build());
        s.place(mesh, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.build()
    }

    fn parts(&self) -> Vec<Part> {
        vec![Part::motor(point(0.0, 0.15, 0.0), 5_000.0, 60.0, &[])]
    }

    fn workings(&self) -> Workings {
        Workings {
            plug: Some(Plug::new(1, "engine-mount", point(0.0, 0.0, 0.0))),
            tank: Some(Tank { holds: 20.0e6, begins: 4.0e6, burns: materials(&[Material::Wood, Material::Leaf, Material::Moss]) }),
            shaft: Some(Shaft::new(1, point(0.2, 0.15, 0.0), 0.6)),
            ..Workings::default()
        }
    }
}

element!(Steam);
