//! The iron shovel in two pieces, this one its shaft: the same grip 4, which wears too now (400
//! strokes), and socket 2 for whatever fits a `tool-head`. Without a head it is a stick with a handle:
//! it is held, and does nothing.

use plateau_sdk::*;

struct Shaft;

/// The ash shaft and its handle: from the blade's collar to the top, 1.1 m up.
fn shaft() -> MeshBuilder {
    let mut m = MeshBuilder::new();
    m.tint(196, 158, 112);
    m.capsule(point(0.0, 0.30, 0.0), point(0.0, 1.08, 0.0), 0.016, 10, Material::Wood);
    m.tint(142, 100, 66);
    m.capsule(point(-0.06, 1.10, 0.0), point(0.06, 1.10, 0.0), 0.018, 8, Material::Wood);
    m
}

impl Element for Shaft {
    fn new(_seed: u64) -> Self {
        Shaft
    }

    fn name(&self) -> &str {
        "Tool shaft"
    }

    fn scene(&self) -> Scene {
        let mut s = SceneBuilder::new();
        let mesh = s.add_mesh(shaft().build());
        s.place(mesh, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.build()
    }

    fn workings(&self) -> Workings {
        Workings {
            grips: vec![Grip::new(4, "handle", point(0.0, 0.92, 0.0), point(0.0, -1.0, 0.0), 0.032).lasts(400)],
            sockets: vec![Socket::new(2, "collar", "tool-head", point(0.0, 0.30, 0.0), 5.0)],
            ..Workings::default()
        }
    }
}

element!(Shaft);
