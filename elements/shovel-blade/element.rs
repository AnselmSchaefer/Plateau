//! The other piece: the blade, which fits a `tool-head` and digs there. Part 2, as it was in the shovel
//! it came from, lasts 40 strokes; a worn one is taken off and another put on.

use plateau_sdk::*;

struct Blade;

/// The blade: a flat iron plate 30 cm long, its edge at the bottom, and the collar about the shaft.
fn blade() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.tint(128, 132, 140);
    m.cuboid(point(0.0, 0.15, 0.0), point(0.09, 0.15, 0.006), Material::Stone);
    m.tint(92, 96, 104);
    m.capsule(point(0.0, 0.26, 0.0), point(0.0, 0.36, 0.0), 0.022, 8, Material::Stone);
    m
}

impl Element for Blade {
    fn new(_seed: u64) -> Self {
        Blade
    }

    fn name(&self) -> &str {
        "Shovel blade"
    }

    fn scene(&self) -> Scene {
        let mut s = SceneBuilder::new();
        let mesh = s.add_mesh(blade().build());
        s.place(mesh, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.build()
    }

    fn workings(&self) -> Workings {
        Workings {
            strokes: vec![Stroke::new(1, "dig", Deed::Dig, point(0.0, 0.0, 0.0), 0.1, 0.3, 30).wears(2, 40)],
            plug: Some(Plug::new(1, "tool-head", point(0.0, 0.30, 0.0))),
            ..Workings::default()
        }
    }
}

element!(Blade);
