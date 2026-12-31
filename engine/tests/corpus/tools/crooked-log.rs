//! A crooked piece of timber another author made, with nothing said about it: bent, thicker at one
//! end, the stub of a bough on its side. Its first param of 1 makes the same shape of stone.

use plateau_sdk::*;

struct Crooked;

impl Element for Crooked {
    fn new(_seed: u64) -> Self {
        Crooked
    }

    fn name(&self) -> &str {
        "Crooked Timber"
    }

    fn scene(&self) -> Scene {
        let of = if param(&params(), 0, 0.0) >= 0.5 { Material::Stone } else { Material::Wood };
        let mut m = MeshBuilder::new();
        m.tint(120, 92, 70);
        m.sweep_tube(&[(point(-0.9, 0.14, 0.0), 0.14), (point(-0.2, 0.13, 0.05), 0.12), (point(0.4, 0.12, -0.02), 0.11), (point(0.9, 0.11, 0.03), 0.09)], 11, true, of);
        let mut bough = MeshBuilder::new();
        bough.tint(120, 92, 70);
        bough.sweep_tube(&[(point(-0.45, 0.20, 0.03), 0.045), (point(-0.55, 0.36, 0.05), 0.03)], 7, true, of);
        let mut s = SceneBuilder::new();
        let (a, b) = (s.add_mesh(m.build()), s.add_mesh(bough.build()));
        for k in [a, b] {
            s.place(k, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        }
        s.build()
    }
}

element!(Crooked);
