//! A torch: a stick wound with shavings and pitch at one end, alight. Held to what burns it sets it on
//! fire (`Deed::Kindle`); how soon, and what of it burns, is the world's to say. Its winding burns
//! down with use.
//!
//! It lies along z, its flame towards -z, on a square collar and a square butt, so it does not roll.

use plateau_sdk::*;

struct Torch;

const LIES: f32 = 0.028;
const HEAD: Point = Point { x: 0.0, y: LIES, z: -0.30 };
const WINDING: u16 = 1;

impl Element for Torch {
    fn new(_seed: u64) -> Self {
        Torch
    }

    fn name(&self) -> &str {
        "Torch"
    }

    fn scene(&self) -> Scene {
        let mut b = MeshBuilder::new();
        b.tint(150, 112, 74);
        b.sweep_tube(&[(point(0.0, LIES, 0.28), 0.014), (point(0.0, LIES, -0.24), 0.016)], 10, true, Material::Wood);
        b.tint(70, 60, 48);
        b.ellipsoid(HEAD, point(0.027, 0.027, 0.075), 10, 7, Material::Wood);
        b.tint(112, 84, 58);
        b.cuboid(point(0.0, LIES, -0.21), point(0.032, LIES, 0.012), Material::Wood);
        b.cuboid(point(0.0, 0.5 * (LIES + 0.014), 0.265), point(0.024, 0.5 * (LIES + 0.014), 0.016), Material::Wood);
        let mut flame = MeshBuilder::new();
        flame.stiff(HEAD);
        flame.tint(255, 176, 58);
        flame.ellipsoid(HEAD + point(0.0, 0.03, -0.05), point(0.020, 0.052, 0.024), 8, 6, Material::Cloud);
        let mut s = SceneBuilder::new();
        let (stick, fire) = (s.add_mesh(b.build()), s.add_mesh(flame.build()));
        s.place(stick, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.place(fire, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        s.light(1, HEAD + point(0.0, 0.08, -0.05), [1.0, 0.62, 0.24], 60.0, 7.0);
        s.build()
    }

    fn gear(&self) -> Gear {
        Gear {
            grips: vec![Grip::new(1, "stick", point(0.0, LIES, 0.12), point(0.0, 0.0, -1.0), point(1.0, 0.0, 0.0), 0.03)],
            wears: vec![Wear::new(WINDING, "winding", 20_000)],
            edges: vec![ToolEdge::new(1, "flame", Deed::Kindle, point(0.0, LIES, -0.37), 60, WINDING)],
            ..Gear::default()
        }
    }
}

element!(Torch);
