```rust
//! A low timber wagon pushed by a T-handle (`elements/timber-wagon/element.rs`).
//!
//! Procedural `Scene` layer: a flat plank bed two metres long and a metre wide at knee height,
//! with a lip on all four sides. The bed sits on two beams over four spoked wheels. Its wheels are
//! `Part::wheel`s worked by whoever stands at the handle with their own strength, so it goes no
//! faster than they walk. The front pair steers. A log can be lashed to the bed (`lashed`, which
//! moves with the wagon). The wheels' meshes turn as it rolls and steer as it turns.

use plateau_sdk::*;

/// The wheels' radius, and where their hubs are (front pair first: forward is -z).
const WHEEL_R: f32 = 0.22;
const HUBS: [Point; 4] = [
    Point { x: -0.42, y: WHEEL_R, z: -0.7 },
    Point { x: 0.42, y: WHEEL_R, z: -0.7 },
    Point { x: -0.42, y: WHEEL_R, z: 0.7 },
    Point { x: 0.42, y: WHEEL_R, z: 0.7 },
];
/// How far the front wheels turn, in radians.
const STEERS: f32 = 0.45;
/// The bed: its underside and top, half its width and half its length.
const BED_LO: f32 = 0.48;
const BED_HI: f32 = 0.56;
const HALF_W: f32 = 0.5;
const HALF_L: f32 = 1.0;
/// The lip's height above the bed and its thickness.
const LIP: f32 = 0.12;
const LIP_T: f32 = 0.05;
/// Where the handle's crossbar is.
const GRIP: Point = Point { x: 0.0, y: 0.95, z: 1.42 };

struct TimberWagon {
    seed: u64,
    /// How far each wheel has rolled (radians about its axle).
    roll: f32,
    /// How far the front wheels are turned (radians).
    steer: f32,
    /// When `control` last moved them (the world's clock), if it has.
    last: Option<f32>,
}

fn wheel_mesh() -> MeshData {
    let mut m = MeshBuilder::new();
    // Wooden felloe, closed round.
    m.tint(150, 112, 74);
    let ring = |r: f32, t: f32| -> Vec<(Point, f32)> {
        (0..=20).map(|i| {
            let a = i as f32 * TAU / 20.0;
            (point(0.0, sin(a) * r, cos(a) * r), t)
        }).collect()
    };
    m.sweep_tube(&ring(WHEEL_R - 0.03, 0.026), 6, false, Material::Wood);
    // Iron tyre.
    m.tint(70, 68, 66);
    m.sweep_tube(&ring(WHEEL_R - 0.008, 0.012), 6, false, Material::Stone);
    // Hub and eight spokes.
    m.tint(120, 90, 60);
    m.capsule(point(-0.045, 0.0, 0.0), point(0.045, 0.0, 0.0), 0.045, 8, Material::Wood);
    m.tint(160, 122, 82);
    for i in 0..8 {
        let a = i as f32 * TAU / 8.0;
        m.sweep_tube(&[(point(0.0, 0.0, 0.0), 0.013), (point(0.0, sin(a) * (WHEEL_R - 0.04), cos(a) * (WHEEL_R - 0.04)), 0.01)], 5, true, Material::Wood);
    }
    m.build()
}

impl TimberWagon {
    fn wheel_pose(&self, k: usize) -> Instance {
        let spin = Quat::from_axis_angle(point(1.0, 0.0, 0.0), self.roll);
        let rot = if k < 2 { Quat::from_y(self.steer).mul(spin) } else { spin };
        instance(1 + k as u32, 3, HUBS[k], rot, point(1.0, 1.0, 1.0), false)
    }
}

impl Element for TimberWagon {
    fn new(seed: u64) -> Self {
        TimberWagon { seed, roll: 0.0, steer: 0.0, last: None }
    }

    fn name(&self) -> &str {
        "Timber Wagon"
    }

    fn scene(&self) -> Scene {
        let mut rng = Seeds::of(self.seed, 3);

        // Mesh 0: the solid body: plank bed, lips on all four sides, two long beams beneath.
        let mut body = MeshBuilder::new();
        for i in 0..5 {
            let x = -0.4 + 0.2 * i as f32;
            let shade = rng.next(-14.0, 14.0);
            body.tint((176.0 + shade) as u8, (138.0 + shade) as u8, (96.0 + shade * 0.6) as u8);
            let half_x = if i == 0 || i == 4 { 0.1 } else { 0.098 };
            body.cuboid(point(x, 0.5 * (BED_LO + BED_HI), 0.0), point(half_x, 0.5 * (BED_HI - BED_LO), HALF_L), Material::Wood);
        }
        body.tint(150, 112, 74);
        for side in [-1.0, 1.0] {
            // Side lips, along the bed's long edges.
            body.cuboid(
                point(side * (HALF_W - LIP_T * 0.5), BED_HI + LIP * 0.5, 0.0),
                point(LIP_T * 0.5, LIP * 0.5, HALF_L),
                Material::Wood,
            );
            // End lips, across each end.
            body.cuboid(
                point(0.0, BED_HI + LIP * 0.5, side * (HALF_L - LIP_T * 0.5)),
                point(HALF_W - LIP_T, LIP * 0.5, LIP_T * 0.5),
                Material::Wood,
            );
        }
        body.tint(128, 96, 64);
        for side in [-1.0, 1.0] {
            body.cuboid(point(side * 0.25, BED_LO - 0.035, 0.0), point(0.045, 0.035, HALF_L - 0.04), Material::Wood);
        }

        // Mesh 1: the running gear, not solid (the wheels' parts meet the ground): axles and
        // the blocks that hang them from the beams.
        let mut gear = MeshBuilder::new();
        for z in [-0.7, 0.7] {
            gear.tint(80, 76, 72);
            gear.sweep_tube(&[(point(-0.47, WHEEL_R, z), 0.028), (point(0.47, WHEEL_R, z), 0.028)], 6, true, Material::Stone);
            gear.tint(128, 96, 64);
            gear.cuboid(point(0.0, 0.5 * (WHEEL_R + BED_LO - 0.07), z), point(0.34, 0.5 * (BED_LO - 0.07 - WHEEL_R) + 0.02, 0.04), Material::Wood);
        }

        // Mesh 2: the T-handle at the back (+z), where whoever pushes stands.
        let mut handle = MeshBuilder::new();
        handle.tint(160, 124, 84);
        handle.sweep_tube(&[(point(0.0, BED_LO, HALF_L - 0.1), 0.035), (point(0.0, 0.62, HALF_L + 0.12), 0.032), (GRIP, 0.03)], 7, true, Material::Wood);
        handle.cuboid(point(0.0, BED_LO - 0.02, HALF_L - 0.25), point(0.05, 0.03, 0.2), Material::Wood);
        handle.tint(120, 88, 58);
        handle.sweep_tube(&[(GRIP + point(-0.3, 0.0, 0.0), 0.026), (GRIP + point(0.3, 0.0, 0.0), 0.026)], 7, true, Material::Wood);

        let mut sc = SceneBuilder::new();
        let m_body = sc.add_mesh(body.build());
        let m_gear = sc.add_mesh(gear.build());
        let m_handle = sc.add_mesh(handle.build());
        let m_wheel = sc.add_mesh(wheel_mesh());
        let one = point(1.0, 1.0, 1.0);
        sc.place(m_body, point(0.0, 0.0, 0.0), Quat::IDENTITY, one, true);
        sc.place(m_gear, point(0.0, 0.0, 0.0), Quat::IDENTITY, one, false);
        sc.place(m_handle, point(0.0, 0.0, 0.0), Quat::IDENTITY, one, false);
        for (k, hub) in HUBS.iter().enumerate() {
            sc.spawn(1 + k as u32, m_wheel, *hub, Quat::IDENTITY, one, false);
        }
        sc.build()
    }

    fn parts(&self) -> Vec<Part> {
        vec![
            Part::wheel(HUBS[0], WHEEL_R).steers(STEERS).brakes(),
            Part::wheel(HUBS[1], WHEEL_R).steers(STEERS).brakes(),
            Part::wheel(HUBS[2], WHEEL_R).brakes(),
            Part::wheel(HUBS[3], WHEEL_R).brakes(),
        ]
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: Vec::new(),
            controls: vec![Control::standing("handle", GRIP, 0.9, 1.2, 2.4, &["push", "steer"], &["brake"])],
            climbs: Vec::new(),
        }
    }

    fn control(&mut self, inputs: &Inputs, worker: &PlayerState, time: f32) -> Vec<Command> {
        let (go, turn) = (clamp(inputs.axis(0), -1.0, 1.0), clamp(inputs.axis(1), -1.0, 1.0));
        let brake = if inputs.button(0) { 1.0 } else { 0.0 };
        let go = if brake > 0.0 { 0.0 } else { go };
        let mut cmds = vec![
            drive(0, go, turn, brake),
            drive(1, go, turn, brake),
            drive(2, go, 0.0, brake),
            drive(3, go, 0.0, brake),
        ];

        // Turn the wheels' meshes as the wagon rolls, by as long as the clock has moved.
        let dt = match self.last {
            Some(t) => clamp(time - t, 0.0, 0.25),
            None => 0.0,
        };
        self.last = Some(time);
        if dt > 0.0 {
            // Forward is -z: a wheel rolling that way turns its top toward -z.
            self.roll += worker.velocity.z * dt / WHEEL_R;
            if self.roll > TAU || self.roll < -TAU {
                self.roll -= TAU * (self.roll / TAU).floor();
            }
            self.steer = mix(self.steer, turn * STEERS, clamp(dt * 8.0, 0.0, 1.0));
        }
        for k in 0..4 {
            cmds.push(Command::SetTransform(self.wheel_pose(k)));
        }
        cmds
    }

    fn declares(&self) -> Vec<RelationKind> {
        vec![RelationKind::new("lashed", ends::ELEMENT, ends::ELEMENT)
            .cardinality(Cardinality::OnePerFrom)
            .holds_up()
            .moves_with()
            .stays_moved()]
    }

    fn interact(&mut self, _p: &PlayerState, _now: &Now) -> Vec<Command> {
        let lashed = relations().iter().filter(|r| r.is("lashed") && !r.outgoing).count();
        let text = if lashed > 0 {
            format!("{} lashed to the bed. Take the handle to push it.", if lashed == 1 { "One thing is".to_string() } else { format!("{lashed} things are") })
        } else {
            "Take the handle to push it. Lash a log to the bed with 3, then 3.".to_string()
        };
        vec![Command::Say(text)]
    }
}

element!(TimberWagon);
```