//! A shovel to look at (ISLAND_PLAN.md, I5): an ash shaft and an iron blade, solid, 1.1 m tall. It can
//! be carried as any thing can. It says nothing of a grip, so no hand holds it, and nothing of a use.

use plateau_sdk::*;

struct Plain;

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

impl Element for Plain {
    fn new(_seed: u64) -> Self {
        Plain
    }

    fn name(&self) -> &str {
        "Shovel"
    }

    fn scene(&self) -> Scene {
        let mut s = SceneBuilder::new();
        for part in [shaft(), blade()] {
            let mesh = s.add_mesh(part.build());
            s.place(mesh, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        }
        s.build()
    }
}

element!(Plain);
