//! A pickaxe (ISLAND_PLAN.md, I5): another tool for the same hand. Its grip is its own, and so is what it
//! does: stroke 1 breaks a ball of stone or earth 7 cm across its middle, slower than a shovel digs.
//! Its head, part 1, lasts 120 strokes.

use plateau_sdk::*;

struct Pick;

impl Element for Pick {
    fn new(_seed: u64) -> Self {
        Pick
    }

    fn name(&self) -> &str {
        "Pickaxe"
    }

    fn scene(&self) -> Scene {
        let mut haft = MeshBuilder::new();
        haft.tint(150, 112, 74);
        haft.capsule(point(0.0, 0.02, 0.0), point(0.0, 0.86, 0.0), 0.018, 10, Material::Wood);
        let mut head = MeshBuilder::new();
        head.tint(104, 106, 112);
        head.sweep_tube(
            &[(point(0.0, 0.72, -0.27), 0.004), (point(0.0, 0.83, -0.12), 0.018), (point(0.0, 0.86, 0.0), 0.026), (point(0.0, 0.83, 0.12), 0.018), (point(0.0, 0.72, 0.27), 0.004)],
            8,
            true,
            Material::Stone,
        );
        let mut s = SceneBuilder::new();
        for part in [haft, head] {
            let mesh = s.add_mesh(part.build());
            s.place(mesh, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        }
        s.build()
    }

    fn workings(&self) -> Workings {
        Workings {
            grips: vec![Grip::new(1, "haft", point(0.0, 0.18, 0.0), point(0.0, 1.0, 0.0), 0.036)],
            strokes: vec![Stroke::new(1, "break stone", Deed::Hew, point(0.0, 0.72, -0.27), 0.07, 0.3, 45).wears(1, 120)],
            ..Workings::default()
        }
    }
}

element!(Pick);
