//! A shovel in two pieces (`elements/shovel/element.rs`; ISLAND_PLAN.md, I5): an ash handle with a
//! grip and, in its socket, a stone blade that digs and can be taken out and another put in. Each
//! wears by itself: the blade by what it digs, the handle by every stroke.
//!
//! `params()[0]` says which piece this is: 0 the handle, which comes with its blade in, 1 a blade
//! alone. The id of the grip and of the blade's wear are those of the shovel made of one piece it was
//! before (`engine/tests/corpus/tools/shovel-2.rs`), so one in a hand is upgraded there.
//!
//! It lies along z, its blade towards -z, and is held a little before its middle.

use plateau_sdk::*;

struct Shovel {
    blade: bool,
}

/// How high above the ground the middle of the handle lies.
const LIES: f32 = 0.026;
/// Where the handle ends and the blade begins.
const NECK: f32 = -0.52;
/// What any blade and any handle made to the same measure fit by.
const FITS: &str = "tool-head/1";
const GRIP: u16 = 1;
const HANDLE: u16 = 1;
const EDGE: u16 = 2;

impl Shovel {
    /// The blade in its own metres: its socket end at z = 0, its point towards -z.
    fn blade() -> Scene {
        let mut b = MeshBuilder::new();
        b.tint(122, 128, 140);
        // A tread at the shoulders, narrowing to a rounded point.
        let plate = [(-0.105, 0.0), (0.105, 0.0), (0.11, -0.15), (0.085, -0.24), (0.035, -0.295), (-0.035, -0.295), (-0.085, -0.24), (-0.11, -0.15)];
        b.extrude(&plate, LIES - 0.008, LIES + 0.006, Material::Stone);
        // The tang that goes into the handle, and the ridge down from it.
        b.sweep_tube(&[(point(0.0, LIES, 0.055), 0.011), (point(0.0, LIES + 0.004, -0.02), 0.016), (point(0.0, LIES + 0.002, -0.16), 0.007)], 8, true, Material::Stone);
        let mut s = SceneBuilder::new();
        let m = s.add_mesh(b.build());
        s.place(m, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.build()
    }

    fn handle() -> Scene {
        let mut h = MeshBuilder::new();
        h.tint(196, 160, 112);
        h.sweep_tube(&[(point(0.0, LIES, NECK), 0.019), (point(0.0, LIES, NECK + 0.12), 0.017), (point(0.0, LIES, 0.10), 0.016), (point(0.0, LIES, 0.60), 0.016)], 10, true, Material::Wood);
        // The bar across its end.
        h.sweep_tube(&[(point(-0.06, LIES, 0.61), 0.015), (point(0.06, LIES, 0.61), 0.015)], 8, true, Material::Wood);
        // Where the hand goes, worn dark.
        let mut worn = MeshBuilder::new();
        worn.stiff(point(0.0, LIES, -0.10));
        worn.tint(150, 112, 74);
        worn.sweep_tube(&[(point(0.0, LIES, -0.17), 0.0168), (point(0.0, LIES, -0.03), 0.0168)], 10, true, Material::Wood);
        let mut s = SceneBuilder::new();
        let m = s.add_mesh(h.build());
        let w = s.add_mesh(worn.build());
        s.place(m, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.place(w, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        s.build()
    }
}

impl Element for Shovel {
    fn new(_seed: u64) -> Self {
        Shovel { blade: params().first().is_some_and(|&p| p >= 0.5) }
    }

    fn name(&self) -> &str {
        if self.blade { "Shovel Blade" } else { "Shovel" }
    }

    fn scene(&self) -> Scene {
        if self.blade { Self::blade() } else { Self::handle() }
    }

    fn gear(&self) -> Gear {
        let up = point(0.0, 1.0, 0.0);
        let (on, back) = (point(0.0, 0.0, -1.0), point(0.0, 0.0, 1.0));
        if self.blade {
            return Gear {
                wears: vec![Wear::new(EDGE, "blade", 60_000)],
                edges: vec![ToolEdge::new(1, "blade", Deed::Dig, point(0.0, LIES, -0.285), 30, EDGE)],
                plugs: vec![Plug::new(1, FITS, point(0.0, LIES, 0.0), back, up, 0.034)],
                ..Gear::default()
            };
        }
        Gear {
            grips: vec![Grip::new(GRIP, "handle", point(0.0, LIES, -0.10), on, point(1.0, 0.0, 0.0), 0.034)],
            wears: vec![Wear::new(HANDLE, "handle", 200_000)],
            sockets: vec![Socket::new(1, "socket", FITS, point(0.0, LIES, NECK), on, up, 0.034, 3.0).filled(1.0)],
            ..Gear::default()
        }
    }
}

element!(Shovel);
