//! An undershot water wheel (`elements/water-wheel/element.rs`; ISLAND_PLAN.md, I5): a paddled wheel
//! on an axle between two trestles that stand in the stream, its shaft reaching out to the bank.
//! What ends in line with the shaft's end is turned by it. How fast the stream runs, and so how
//! strongly the wheel turns, is the world's to say; the wheel says how wide its paddles are.
//!
//! `params()[0]` is how high its axle stands over its feet, in metres (0.6 to 4): set it so that the
//! paddles dip into the water. The shaft runs out along +x, the stream along z.

use plateau_sdk::*;

struct Wheel {
    axle: f32,
    turned: f32,
}

/// How far out its paddles reach, how wide and deep they are, and where the shaft ends.
const RADIUS: f32 = 1.1;
const WIDE: f32 = 0.5;
const PADDLE: f32 = 0.28;
const SHAFT_END: f32 = 2.6;
const SPOKES: u32 = 10;

impl Element for Wheel {
    fn new(_seed: u64) -> Self {
        Wheel { axle: clamp(param(&params(), 0, 1.4), 0.6, 4.0), turned: 0.0 }
    }

    fn name(&self) -> &str {
        "Water Wheel"
    }

    fn scene(&self) -> Scene {
        let hub = self.axle;
        let mut frame = MeshBuilder::new();
        frame.tint(128, 98, 68);
        // Two trestles, one on either side of the wheel.
        for side in [-1.0f32, 1.0] {
            let x = side * (WIDE * 0.5 + 0.16);
            for z in [-0.5f32, 0.5] {
                frame.sweep_tube(&[(point(x, 0.0, z), 0.06), (point(x, hub - 0.03, z * 0.12), 0.05)], 7, true, Material::Wood);
            }
            frame.sweep_tube(&[(point(x, hub * 0.4, -0.36), 0.035), (point(x, hub * 0.4, 0.36), 0.035)], 6, true, Material::Wood);
            frame.cuboid(point(x, hub, 0.0), point(0.05, 0.09, 0.12), Material::Wood);
        }
        // The shaft out to the bank.
        let mut shaft = MeshBuilder::new();
        shaft.tint(96, 78, 60);
        shaft.sweep_tube(&[(point(-0.52, hub, 0.0), 0.045), (point(SHAFT_END, hub, 0.0), 0.045)], 10, true, Material::Wood);
        // The wheel about its own axle: rims, spokes, paddles.
        let mut wheel = MeshBuilder::new();
        wheel.moving(point(0.0, 0.0, 0.0));
        wheel.tint(150, 116, 80);
        for side in [-1.0f32, 1.0] {
            let rim: Vec<(Point, f32)> = (0..=24).map(|k| {
                let a = TAU * k as f32 / 24.0;
                (point(side * WIDE * 0.42, (RADIUS - PADDLE) * sin(a), (RADIUS - PADDLE) * cos(a)), 0.03)
            }).collect();
            wheel.sweep_tube(&rim, 6, false, Material::Wood);
        }
        for k in 0..SPOKES {
            let a = TAU * k as f32 / SPOKES as f32;
            let (s, c) = (sin(a), cos(a));
            for side in [-1.0f32, 1.0] {
                let x = side * WIDE * 0.42;
                wheel.sweep_tube(&[(point(x, 0.0, 0.0), 0.028), (point(x, (RADIUS - 0.02) * s, (RADIUS - 0.02) * c), 0.022)], 5, true, Material::Wood);
            }
            // A paddle: a board across, seen from either side.
            let (near, far) = (RADIUS - PADDLE, RADIUS);
            let at = |r: f32| point(0.0, r * s, r * c);
            wheel.ribbon(&[(at(near), WIDE * 0.5, point(0.0, c, -s)), (at(far), WIDE * 0.5, point(0.0, c, -s))], Material::Wood);
        }
        let mut sc = SceneBuilder::new();
        let (f, s, w) = (sc.add_mesh(frame.build()), sc.add_mesh(shaft.build()), sc.add_mesh(wheel.build()));
        sc.place(f, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(s, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.spawn(1, w, point(0.0, hub, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.build()
    }

    fn gear(&self) -> Gear {
        let out = point(1.0, 0.0, 0.0);
        Gear {
            shafts: vec![Shaft::giving(1, "shaft", point(SHAFT_END, self.axle, 0.0), out)],
            wheel: Some(WaterWheel { at: point(0.0, self.axle, 0.0), axle: out, radius: RADIUS, area: 0.35 }),
            ..Gear::default()
        }
    }

    fn tick(&mut self, dt: f32, _now: &Now) -> Vec<Command> {
        // The world ties it to what turns it: the running water under it.
        if !relations().iter().any(|r| r.kind == "engine/turns" && r.outgoing && r.other == "terrain") {
            return Vec::new();
        }
        self.turned += dt * 1.6;
        vec![Command::SetTransform(instance(1, 2, point(0.0, self.axle, 0.0), Quat::from_axis_angle(point(1.0, 0.0, 0.0), self.turned), point(1.0, 1.0, 1.0), false))]
    }
}

element!(Wheel);
