//! A hand saw (ISLAND_PLAN.md, I5): stroke 1 cuts a placed thing of wood through, once in two seconds.
//! Its blade, part 1, lasts 60 cuts.

use plateau_sdk::*;

struct HandSaw;

impl Element for HandSaw {
    fn new(_seed: u64) -> Self {
        HandSaw
    }

    fn name(&self) -> &str {
        "Hand saw"
    }

    fn scene(&self) -> Scene {
        let mut blade = MeshBuilder::new();
        blade.tint(176, 180, 188);
        blade.extrude(&[(-0.05, 0.0), (0.05, 0.0), (0.02, 0.55), (-0.04, 0.55)], -0.001, 0.001, Material::Stone);
        let mut handle = MeshBuilder::new();
        handle.tint(150, 96, 56);
        handle.capsule(point(-0.05, 0.0, -0.05), point(0.06, 0.0, -0.05), 0.016, 8, Material::Wood);
        handle.capsule(point(-0.05, 0.0, -0.05), point(-0.03, 0.0, 0.02), 0.013, 8, Material::Wood);
        handle.capsule(point(0.06, 0.0, -0.05), point(0.03, 0.0, 0.02), 0.013, 8, Material::Wood);
        let mut s = SceneBuilder::new();
        for part in [blade, handle] {
            let mesh = s.add_mesh(part.build());
            s.place(mesh, point(0.0, 0.02, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        }
        s.build()
    }

    fn workings(&self) -> Workings {
        Workings {
            grips: vec![Grip::new(1, "handle", point(0.0, 0.02, -0.05), point(0.0, 0.0, 1.0), 0.032)],
            strokes: vec![Stroke::new(1, "saw", Deed::Saw, point(0.0, 0.02, 0.3), 0.05, 0.3, 120).wears(1, 60)],
            ..Workings::default()
        }
    }
}

element!(HandSaw);
