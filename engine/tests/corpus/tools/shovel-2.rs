//! The same shovel by a second author: a grip and an edge, all of it worn as one.

use plateau_sdk::*;

struct Shovel;

const LIES: f32 = 0.026;
const NECK: f32 = -0.52;

impl Element for Shovel {
    fn new(_seed: u64) -> Self {
        Shovel
    }

    fn name(&self) -> &str {
        "Shovel"
    }

    fn scene(&self) -> Scene {
        let mut b = MeshBuilder::new();
        b.tint(122, 128, 140);
        let plate = [(-0.105, 0.0), (0.105, 0.0), (0.11, -0.15), (0.085, -0.24), (0.035, -0.295), (-0.035, -0.295), (-0.085, -0.24), (-0.11, -0.15)].map(|(x, z)| (x, z + NECK));
        b.extrude(&plate, LIES - 0.008, LIES + 0.006, Material::Stone);
        let mut h = MeshBuilder::new();
        h.tint(196, 160, 112);
        h.sweep_tube(&[(point(0.0, LIES, NECK - 0.02), 0.019), (point(0.0, LIES, NECK + 0.12), 0.017), (point(0.0, LIES, 0.60), 0.016)], 10, true, Material::Wood);
        let mut s = SceneBuilder::new();
        for mesh in [b.build(), h.build()] {
            let m = s.add_mesh(mesh);
            s.place(m, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        }
        s.build()
    }

    fn gear(&self) -> Gear {
        Gear {
            grips: vec![Grip::new(1, "handle", point(0.0, LIES, -0.10), point(0.0, 0.0, -1.0), point(1.0, 0.0, 0.0), 0.034)],
            wears: vec![Wear::new(2, "edge", 40_000)],
            edges: vec![ToolEdge::new(1, "edge", Deed::Dig, point(0.0, LIES, NECK - 0.285), 30, 2)],
            ..Gear::default()
        }
    }
}

element!(Shovel);
