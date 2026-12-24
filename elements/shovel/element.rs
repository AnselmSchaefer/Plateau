//! The digging shovel that wears: its blade, part 2, lasts 40 strokes. Worn out it still has its grip,
//! and is carried and held as before; it digs no more.

use plateau_sdk::*;

struct Shovel;

/// The ash shaft and its handle: from the blade's collar to the top, 1.1 m up.
fn shaft() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.tint(196, 158, 112);
    m.capsule(point(0.0, 0.30, 0.0), point(0.0, 1.08, 0.0), 0.016, 10, Material::Wood);
    m.tint(142, 100, 66);
    m.capsule(point(-0.06, 1.10, 0.0), point(0.06, 1.10, 0.0), 0.018, 8, Material::Wood);
    m
}

/// The blade: a flat iron plate 30 cm long, its edge at the bottom, and the collar about the shaft.
fn blade() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.tint(128, 132, 140);
    m.cuboid(point(0.0, 0.15, 0.0), point(0.09, 0.15, 0.006), Material::Stone);
    m.tint(92, 96, 104);
    m.capsule(point(0.0, 0.26, 0.0), point(0.0, 0.36, 0.0), 0.022, 8, Material::Stone);
    m
}

impl Element for Shovel {
    fn new(_seed: u64) -> Self {
        Shovel
    }

    fn name(&self) -> &str {
        "Iron shovel"
    }

    fn scene(&self) -> Scene {
        let mut s = SceneBuilder::new();
        for part in [shaft(), blade()] {
            let mesh = s.add_mesh(part.build());
            s.place(mesh, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        }
        s.build()
    }

    fn workings(&self) -> Workings {
        Workings {
            grips: vec![Grip::new(4, "handle", point(0.0, 0.92, 0.0), point(0.0, -1.0, 0.0), 0.032)],
            strokes: vec![Stroke::new(1, "dig", Deed::Dig, point(0.0, 0.0, 0.0), 0.1, 0.3, 30).wears(2, 40)],
            ..Workings::default()
        }
    }
}

element!(Shovel);
