//! A saw bench driven by a shaft (`elements/saw-bench/element.rs`; ISLAND_PLAN.md, I5): a long bed of
//! two rails with a frame saw across it. A log laid on the rails, along them, is drawn to the blade
//! and sawn into pieces as long as `params()[0]` says (0.1 to 1 m, 0.4 if it is not given), which come off its far
//! end. It says where its bed, its blade and its shaft are; what may be sawn, how long that takes and
//! what becomes dust is the world's.
//!
//! The bed runs along z and what is on it is drawn towards -z. Its shaft comes in from -x.

use plateau_sdk::*;

struct Bench {
    piece: f32,
    turned: f32,
}

/// The rails' top, how far either way they run, how far apart, and how high the shaft comes in.
const TOP: f32 = 0.62;
const FAR: f32 = -0.45;
const NEAR: f32 = 2.15;
const RAIL: f32 = 0.17;
const SHAFT: f32 = 0.40;
const SHAFT_END: f32 = -0.62;
/// Where the sash with the blade hangs, half way down its stroke.
const SASH: Point = point(0.0, 0.86, 0.0);
const STROKE: f32 = 0.10;

impl Element for Bench {
    fn new(_seed: u64) -> Self {
        Bench { piece: clamp(param(&params(), 0, 0.4), 0.1, 1.0), turned: 0.0 }
    }

    fn name(&self) -> &str {
        "Saw Bench"
    }

    fn scene(&self) -> Scene {
        let mut frame = MeshBuilder::new();
        frame.tint(160, 124, 84);
        for x in [-RAIL, RAIL] {
            frame.cuboid(point(x, TOP - 0.04, 0.5 * (FAR + NEAR)), point(0.035, 0.04, 0.5 * (NEAR - FAR)), Material::Wood);
        }
        for z in [FAR + 0.06, 0.62, NEAR - 0.06] {
            for x in [-RAIL, RAIL] {
                frame.cuboid(point(x * 1.25, 0.5 * (TOP - 0.08), z), point(0.03, 0.5 * (TOP - 0.08), 0.035), Material::Wood);
            }
            frame.cuboid(point(0.0, TOP - 0.12, z), point(RAIL * 1.25, 0.03, 0.025), Material::Wood);
        }
        // The posts the sash runs in, wide enough apart for a log that lies on one rail alone, and the
        // beam over them.
        frame.tint(132, 98, 64);
        for x in [-0.46f32, 0.46] {
            frame.cuboid(point(x, 0.70, 0.0), point(0.035, 0.70, 0.05), Material::Wood);
        }
        frame.cuboid(point(0.0, 1.43, 0.0), point(0.50, 0.03, 0.05), Material::Wood);
        // The shaft that comes in, and the crank it turns.
        let mut shaft = MeshBuilder::new();
        shaft.tint(96, 78, 60);
        shaft.sweep_tube(&[(point(SHAFT_END, SHAFT, 0.0), 0.04), (point(-0.05, SHAFT, 0.0), 0.04)], 10, true, Material::Wood);
        // The sash: two stiles, two cross pieces, the blade between them, its teeth towards what comes.
        let mut sash = MeshBuilder::new();
        // In the one post it runs in, wherever on its stroke it is.
        sash.moving(point(0.46, 0.0, 0.0));
        sash.tint(118, 88, 58);
        for x in [-0.39f32, 0.39] {
            sash.cuboid(point(x, 0.0, 0.0), point(0.02, 0.42, 0.02), Material::Wood);
        }
        for y in [-0.40f32, 0.40] {
            sash.cuboid(point(0.0, y, 0.0), point(0.39, 0.02, 0.02), Material::Wood);
        }
        sash.tint(158, 164, 172);
        sash.cuboid(point(0.0, 0.0, 0.0), point(0.37, 0.05, 0.002), Material::Stone);
        let mut sc = SceneBuilder::new();
        let (f, s, b) = (sc.add_mesh(frame.build()), sc.add_mesh(shaft.build()), sc.add_mesh(sash.build()));
        sc.place(f, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(s, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        // Only shown: what is sawn goes through it.
        sc.spawn(1, b, SASH, Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.build()
    }

    fn gear(&self) -> Gear {
        Gear {
            shafts: vec![Shaft::taking(1, "shaft", point(SHAFT_END, SHAFT, 0.0), point(-1.0, 0.0, 0.0))],
            mills: vec![Mill {
                id: 1,
                name: "saw".into(),
                shaft: 1,
                low: point(-0.42, TOP - 0.02, FAR),
                high: point(0.42, TOP + 0.75, NEAR + 0.3),
                blade: point(0.0, TOP + 0.2, 0.0),
                along: point(0.0, 0.0, -1.0),
                kerf: 0.004,
                length: self.piece,
                watts: 1500.0,
            }],
            ..Gear::default()
        }
    }

    fn tick(&mut self, dt: f32, _now: &Now) -> Vec<Command> {
        // While something turns it, the sash goes up and down.
        if !relations().iter().any(|r| r.kind == "engine/turns" && !r.outgoing) {
            return Vec::new();
        }
        self.turned += dt * 9.0;
        let at = SASH + point(0.0, STROKE * sin(self.turned), 0.0);
        vec![Command::SetTransform(instance(1, 2, at, Quat::IDENTITY, point(1.0, 1.0, 1.0), false))]
    }
}

element!(Bench);
