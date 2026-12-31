//! A hand saw (`elements/saw/element.rs`; ISLAND_PLAN.md, I5): a stone-toothed blade in a wooden
//! handle, one piece. Whoever has a hand for its grip saws with it, whatever they are; it asks
//! nothing else of them. It lies flat along z, the blade towards -z.

use plateau_sdk::*;

struct Saw;

const LIES: f32 = 0.018;

impl Element for Saw {
    fn new(_seed: u64) -> Self {
        Saw
    }

    fn name(&self) -> &str {
        "Hand Saw"
    }

    fn scene(&self) -> Scene {
        let mut blade = MeshBuilder::new();
        blade.tint(150, 156, 166);
        // The back straight, the other side slanting to the point, and teeth all along it.
        let edge = |z: f32| -0.040 + 0.055 * (-z);
        let mut flat = |shape: &[(f32, f32)]| {
            blade.extrude(shape, LIES - 0.004, LIES + 0.004, Material::Stone);
        };
        flat(&[(0.045, 0.0), (0.045, -0.40), (edge(-0.40), -0.40), (edge(0.0), 0.0)]);
        for i in 0..16 {
            let z = -(i as f32) * 0.025;
            flat(&[(edge(z), z), (edge(z - 0.025), z - 0.025), (edge(z - 0.0125) - 0.012, z - 0.0125)]);
        }
        let mut handle = MeshBuilder::new();
        handle.tint(134, 84, 52);
        handle.sweep_tube(&[(point(0.03, LIES, -0.02), 0.016), (point(0.03, LIES, 0.05), 0.017), (point(0.0, LIES, 0.10), 0.017), (point(-0.05, LIES, 0.11), 0.016)], 10, true, Material::Wood);
        let mut s = SceneBuilder::new();
        let (b, h) = (s.add_mesh(blade.build()), s.add_mesh(handle.build()));
        for m in [b, h] {
            s.place(m, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        }
        s.build()
    }

    fn gear(&self) -> Gear {
        Gear {
            grips: vec![Grip::new(1, "handle", point(0.03, LIES, 0.04), point(0.0, 0.0, -1.0), point(0.0, 1.0, 0.0), 0.034)],
            wears: vec![Wear::new(1, "teeth", 40_000)],
            edges: vec![ToolEdge::new(1, "teeth", Deed::Saw, point(0.0, LIES, -0.20), 90, 1)],
            ..Gear::default()
        }
    }
}

element!(Saw);
