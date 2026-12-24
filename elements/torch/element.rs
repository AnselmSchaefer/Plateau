//! A torch (ISLAND_PLAN.md, I5): tarred rag on a stick, burning as long as it is a torch. It gives off
//! 1.5 kW, felt within 60 cm, and stroke 1 holds its flame to a thing: wood that is dry takes fire after
//! a few seconds of it, wood that is damp steams first.

use plateau_sdk::*;

struct Torch;

impl Element for Torch {
    fn new(_seed: u64) -> Self {
        Torch
    }

    fn name(&self) -> &str {
        "Torch"
    }

    fn scene(&self) -> Scene {
        let mut stick = MeshBuilder::new();
        stick.tint(120, 84, 52);
        stick.capsule(point(0.0, 0.02, 0.0), point(0.0, 0.56, 0.0), 0.015, 8, Material::Wood);
        stick.tint(48, 40, 38);
        stick.ellipsoid(point(0.0, 0.60, 0.0), point(0.035, 0.06, 0.035), 10, 6, Material::Wood);
        let mut flame = MeshBuilder::new();
        flame.tint(255, 170, 60);
        flame.cone(point(0.0, 0.62, 0.0), 0.16, 0.04, 8, Material::Leaf);
        let mut s = SceneBuilder::new();
        let (a, b) = (s.add_mesh(stick.build()), s.add_mesh(flame.build()));
        s.place(a, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.place(b, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        s.light(1, point(0.0, 0.72, 0.0), [1.0, 0.62, 0.28], 1.6, 6.0);
        s.build()
    }

    fn workings(&self) -> Workings {
        Workings {
            grips: vec![Grip::new(1, "stick", point(0.0, 0.14, 0.0), point(0.0, 1.0, 0.0), 0.03)],
            strokes: vec![Stroke::new(1, "hold the flame to it", Deed::Kindle, point(0.0, 0.66, 0.0), 0.05, 0.3, 30)],
            hearth: Some(Hearth::new(point(0.0, 0.68, 0.0), 1_500.0, 0.6)),
            // The rag is soaked in tar: it burns by itself, and the stick is kept damp.
            tinder: Some(Tinder::new(400.0, 0.6, 1.0)),
            ..Workings::default()
        }
    }
}

element!(Torch);
