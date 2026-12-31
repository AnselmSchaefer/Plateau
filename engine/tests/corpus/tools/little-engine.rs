//! Another author's engine, made from the shared words alone: it fits any `engine-bed/1` as wide, and
//! is weaker and lighter than the one the motor car comes with. Its first param of 1 makes it one for
//! a bed of another make, which it does not fit.

use plateau_sdk::*;

struct Little;

impl Element for Little {
    fn new(_seed: u64) -> Self {
        Little
    }

    fn name(&self) -> &str {
        "Little Engine"
    }

    fn scene(&self) -> Scene {
        let mut e = MeshBuilder::new();
        e.tint(60, 92, 120);
        e.cuboid(point(0.0, 0.10, 0.0), point(0.16, 0.10, 0.12), Material::Stone);
        let mut s = SceneBuilder::new();
        let m = s.add_mesh(e.build());
        s.place(m, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.build()
    }

    fn gear(&self) -> Gear {
        let fits = if param(&params(), 0, 0.0) >= 0.5 { "engine-bed/2" } else { "engine-bed/1" };
        Gear {
            plugs: vec![Plug::new(7, fits, point(0.0, 0.0, 0.0), point(0.0, -1.0, 0.0), point(0.0, 0.0, -1.0), 0.40)],
            engine: Some(Engine { watts: 6_000.0, holds: 9_000, starts: 3_000 }),
            ..Gear::default()
        }
    }
}

element!(Little);
