//! The roadster's engine as a thing of its own (ISLAND_PLAN.md, I5): 12 kW, its own block and tank. It fits
//! an `engine-mount`, and does nothing on the ground beside one.

use plateau_sdk::*;

struct Engine;

/// The engine block as it stood in the car, its foot at 0.41 m there and here on the ground.
fn engine() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.tint(84, 88, 96);
    m.cuboid(point(0.0, 0.11, 0.0), point(0.20, 0.11, 0.22), Material::Stone);
    m.tint(60, 62, 68);
    for k in 0..4 {
        m.capsule(point(-0.12 + 0.08 * k as f32, 0.22, 0.0), point(-0.12 + 0.08 * k as f32, 0.29, 0.0), 0.025, 8, Material::Stone);
    }
    m
}

impl Element for Engine {
    fn new(_seed: u64) -> Self {
        Engine
    }

    fn name(&self) -> &str {
        "Roadster engine"
    }

    fn scene(&self) -> Scene {
        let mut s = SceneBuilder::new();
        let mesh = s.add_mesh(engine().build());
        s.place(mesh, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.build()
    }

    fn parts(&self) -> Vec<Part> {
        vec![Part::motor(point(0.0, 0.14, 0.0), 12_000.0, 40.0, &[])]
    }

    fn workings(&self) -> Workings {
        Workings { plug: Some(Plug::new(1, "engine-mount", point(0.0, 0.0, 0.0))), tank: Some(Tank::full(12.0e6, &[Material::Wood])), ..Workings::default() }
    }
}

element!(Engine);
