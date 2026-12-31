//! The wooden car with its engine a piece of its own (`elements/motor-car/element.rs`; ISLAND_PLAN.md,
//! I5): the same car as `elements/car`, but that what drives its rear wheels stands on a bed before
//! the dashboard, open to the sky, and is lifted out and another put in. Without one, or once it has burnt what it holds, it goes
//! nowhere by itself. Whatever `fits` an engine bed as wide goes in, whoever made it.
//!
//! `params()[0]` says which piece this is: 0 the car, which comes with its engine in, 1 an engine alone.
//!
//! What it offers a character is what `elements/car` offers: a driver's seat and a passenger's, and
//! its wheel (`drive`, `steer`, `brake`).

use plateau_sdk::*;

struct Car {
    seed: u64,
    /// It is the engine alone.
    engine: bool,
    /// How far its wheels have rolled (radians), how far its front ones are steered, and when it was
    /// last worked (the player's time).
    roll: f32,
    steer: f32,
    worked: f32,
}

/// The wheels' radius, and where their hubs are: across (x), up (y), and the axles along (z).
const WHEEL: f32 = 0.34;
const TRACK: f32 = 0.80;
const FRONT_Z: f32 = -1.05;
const REAR_Z: f32 = 1.05;
/// How far the front wheels turn.
const STEERS: f32 = 0.5;
/// The seats' tops and where they are.
const SEAT_Y: f32 = 0.58;
const SEAT_X: f32 = 0.32;
const SEAT_Z: f32 = 0.25;
/// What any engine and any bed made to the same measure fit by; the bed's top, and how wide it is.
const FITS: &str = "engine-bed/1";
const BED: Point = point(0.0, 0.41, -1.05);
const BED_WIDE: f32 = 0.40;

impl Car {
    fn wheel_at(k: u32) -> Point {
        let x = if k % 2 == 0 { -TRACK } else { TRACK };
        let z = if k < 2 { FRONT_Z } else { REAR_Z };
        point(x, WHEEL, z)
    }

    /// The engine in its own metres, standing on its feet at y = 0, its front towards -z.
    fn engine() -> Scene {
        let mut e = MeshBuilder::new();
        e.tint(92, 88, 90);
        e.cuboid(point(0.0, 0.15, 0.03), point(0.17, 0.13, 0.22), Material::Stone);
        for side in [-1.0f32, 1.0] {
            e.cuboid(point(side * 0.17, 0.015, 0.0), point(0.03, 0.015, 0.24), Material::Stone);
        }
        // Its firebox door, before, and its chimney.
        e.tint(150, 96, 52);
        e.cuboid(point(0.0, 0.14, -0.20), point(0.09, 0.07, 0.02), Material::Stone);
        e.tint(70, 66, 68);
        e.capsule(point(0.10, 0.26, 0.10), point(0.10, 0.44, 0.10), 0.035, 8, Material::Stone);
        let mut s = SceneBuilder::new();
        let m = s.add_mesh(e.build());
        s.place(m, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        s.build()
    }
}

/// A wheel about its own axle (x): a tyre, a hub, five spokes.
fn wheel_mesh() -> MeshData {
    let mut w = MeshBuilder::new();
    w.moving(point(0.0, 0.0, 0.0));
    w.tint(46, 42, 40);
    let mut tyre = Vec::new();
    for k in 0..=20 {
        let a = TAU * k as f32 / 20.0;
        tyre.push((point(0.0, (WHEEL - 0.07) * sin(a), (WHEEL - 0.07) * cos(a)), 0.07));
    }
    w.sweep_tube(&tyre, 6, false, Material::Wood);
    w.tint(150, 120, 84);
    for k in 0..5 {
        let a = TAU * k as f32 / 5.0;
        w.capsule(point(0.0, 0.0, 0.0), point(0.0, 0.26 * sin(a), 0.26 * cos(a)), 0.025, 5, Material::Wood);
    }
    w.tint(96, 90, 86);
    w.ellipsoid(point(0.0, 0.0, 0.0), point(0.09, 0.07, 0.07), 8, 6, Material::Stone);
    w.build()
}

impl Element for Car {
    fn new(seed: u64) -> Self {
        Car { seed, engine: param(&params(), 0, 0.0) >= 0.5, roll: 0.0, steer: 0.0, worked: 0.0 }
    }

    fn name(&self) -> &str {
        if self.engine { "Car Engine" } else { "Motor Car" }
    }

    fn scene(&self) -> Scene {
        if self.engine {
            return Self::engine();
        }
        let mut s = Seeds::of(self.seed, 41);
        let paint = (150.0 + s.next(-20.0, 20.0)) as u8;
        let mut body = MeshBuilder::new();
        // The floor, its sides, the dashboard behind the engine, the boot behind: planks, not blocks.
        body.tint(120, 92, 66);
        body.cuboid(point(0.0, 0.36, 0.0), point(0.66, 0.03, 1.50), Material::Wood);
        body.tint(paint, (paint as f32 * 0.42) as u8, (paint as f32 * 0.30) as u8);
        for side in [-1.0f32, 1.0] {
            body.cuboid(point(side * 0.64, 0.58, 0.05), point(0.03, 0.19, 1.45), Material::Wood);
        }
        body.cuboid(point(0.0, 0.58, -0.68), point(0.61, 0.20, 0.02), Material::Wood);
        body.cuboid(point(0.0, 0.47, -1.48), point(0.61, 0.09, 0.02), Material::Wood);
        body.cuboid(point(0.0, 0.78, 1.18), point(0.61, 0.02, 0.32), Material::Wood);
        body.cuboid(point(0.0, 0.58, 1.48), point(0.61, 0.20, 0.02), Material::Wood);
        // The engine's bed: two bearers across the floor.
        body.tint(96, 74, 52);
        for z in [-0.17f32, 0.17] {
            body.cuboid(point(0.0, 0.40, BED.z + z), point(0.26, 0.012, 0.04), Material::Wood);
        }
        // Two seats and their backs.
        body.tint(176, 140, 96);
        for side in [-1.0f32, 1.0] {
            body.cuboid(point(side * SEAT_X, SEAT_Y - 0.08, SEAT_Z), point(0.24, 0.08, 0.24), Material::Wood);
            body.cuboid(point(side * SEAT_X, SEAT_Y + 0.22, SEAT_Z + 0.26), point(0.24, 0.26, 0.04), Material::Wood);
        }
        // Its axles, from hub to hub: what the wheels turn on.
        body.tint(80, 74, 70);
        for z in [FRONT_Z, REAR_Z] {
            body.capsule(point(-TRACK, WHEEL, z), point(TRACK, WHEEL, z), 0.03, 6, Material::Wood);
        }
        // The steering wheel before the driver, its column up from the bonnet (shown only).
        let mut trim = MeshBuilder::new();
        trim.stiff(point(-SEAT_X, 0.80, -0.70));
        trim.tint(60, 50, 44);
        let mut rim = Vec::new();
        for k in 0..=14 {
            let a = TAU * k as f32 / 14.0;
            rim.push((point(-SEAT_X + 0.16 * cos(a), 0.92 + 0.16 * sin(a) * 0.8, -0.32 + 0.16 * sin(a) * 0.6), 0.018));
        }
        trim.sweep_tube(&rim, 5, false, Material::Wood);
        trim.capsule(point(-SEAT_X, 0.92, -0.32), point(-SEAT_X, 0.80, -0.70), 0.02, 5, Material::Wood);

        let mut sc = SceneBuilder::new();
        let m_body = sc.add_mesh(body.build());
        let m_trim = sc.add_mesh(trim.build());
        let m_wheel = sc.add_mesh(wheel_mesh());
        sc.place(m_body, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(m_trim, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        for k in 0..4u32 {
            sc.spawn(k + 1, m_wheel, Car::wheel_at(k), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        }
        sc.build()
    }

    fn parts(&self) -> Vec<Part> {
        if self.engine {
            return Vec::new();
        }
        (0..4u32)
            .map(|k| {
                let w = Part::wheel(Car::wheel_at(k), WHEEL).mass(15.0).brakes();
                if k < 2 { w.steers(STEERS) } else { w }
            })
            .collect()
    }

    fn gear(&self) -> Gear {
        let (up, down, front) = (point(0.0, 1.0, 0.0), point(0.0, -1.0, 0.0), point(0.0, 0.0, -1.0));
        if self.engine {
            return Gear {
                plugs: vec![Plug::new(1, FITS, point(0.0, 0.0, 0.0), down, front, BED_WIDE)],
                engine: Some(Engine { watts: 18_000.0, holds: 64_000, starts: 32_000 }),
                ..Gear::default()
            };
        }
        Gear { sockets: vec![Socket::new(1, "engine bed", FITS, BED, up, front, BED_WIDE, 300.0).drives(&[2, 3]).filled(1.0)], ..Gear::default() }
    }

    fn affordances(&self) -> Affordances {
        if self.engine {
            return Affordances { seats: vec![], controls: vec![], climbs: vec![] };
        }
        Affordances {
            seats: vec![
                Seat::new("driver's seat", point(-SEAT_X, SEAT_Y, SEAT_Z), 0.0, 1.0, 2.2, 160.0),
                Seat::new("passenger's seat", point(SEAT_X, SEAT_Y, SEAT_Z), 0.0, 1.0, 2.2, 160.0),
            ],
            controls: vec![Control::from_seat("wheel", 0, point(-SEAT_X, 0.92, -0.32), 1.0, 2.2, &["drive", "steer"], &["brake"])],
            climbs: Vec::new(),
        }
    }

    fn control(&mut self, inputs: &Inputs, player: &PlayerState, time: f32) -> Vec<Command> {
        let (go, steer) = (inputs.axis(0), inputs.axis(1));
        let dt = clamp(time - self.worked, 0.0, 0.1);
        self.worked = time;
        // The player rides it: how fast they go is how fast it goes (its own frame, forward is -z).
        self.roll += -player.velocity.z * dt / WHEEL;
        self.steer = steer * STEERS;
        let brake = if inputs.button(0) { 1.0 } else { 0.0 };
        let go = if brake > 0.0 { 0.0 } else { go };
        let mut out = vec![drive(2, go, 0.0, brake), drive(3, go, 0.0, brake), drive(0, 0.0, steer, brake), drive(1, 0.0, steer, brake)];
        for k in 0..4u32 {
            let turn = if k < 2 { Quat::from_y(self.steer) } else { Quat::IDENTITY };
            let rot = turn.mul(Quat::from_axis_angle(point(1.0, 0.0, 0.0), -self.roll));
            out.push(Command::SetTransform(instance(k + 1, 2, Car::wheel_at(k), rot, point(1.0, 1.0, 1.0), false)));
        }
        out
    }
}

element!(Car);
