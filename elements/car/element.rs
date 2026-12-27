//! A small wooden car (`elements/car/element.rs`), WORLD_PLAN.md phase N: four wheels and a motor,
//! and no rule written about cars. It is made of parts (`parts`): two front wheels that steer, two
//! rear wheels its motor drives, all four braked, and the motor itself (18 kW, 260 kg of iron). The engine
//! does the rest: its wheels push only where they touch solid ground, as far as that ground's grip
//! allows, so it drives on the lawn, cannot climb a wall, cannot fly, and in water it sinks (it has
//! no hull: a wooden body and an iron motor displace less than they weigh). Given a first param of
//! 1 or more, its motor is a light one (60 kg): then it floats as its wooden body would, and its
//! wheels, touching nothing, cannot move it on the water.
//!
//! What it offers a character (phase M): a driver's seat and a passenger's, for a person (1 to 2.2
//! m), and its wheel, worked from the driver's seat: `drive` (-1 to 1) drives its rear wheels ahead
//! or back (pressed against the way it goes, they brake), `steer` turns its front wheels (left is
//! positive), and the `brake` button brakes all four.
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`): its floor, sides, bonnet, seats and boot
//! are solid; its wheels are shown (ids 1 to 4), turned as they steer and roll.

use plateau_sdk::*;

struct Car {
    seed: u64,
    /// Its motor's mass, kg (a first param of 1 or more makes it a light one).
    motor_kg: f32,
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

impl Car {
    fn wheel_at(k: u32) -> Point {
        let x = if k % 2 == 0 { -TRACK } else { TRACK };
        let z = if k < 2 { FRONT_Z } else { REAR_Z };
        point(x, WHEEL, z)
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
        let light = param(&params(), 0, 0.0) >= 1.0;
        Car { seed, motor_kg: if light { 60.0 } else { 260.0 }, roll: 0.0, steer: 0.0, worked: 0.0 }
    }

    fn name(&self) -> &str {
        "Wooden Car"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 41);
        let paint = (150.0 + s.next(-20.0, 20.0)) as u8;
        let mut body = MeshBuilder::new();
        // The floor, its sides, the bonnet over the motor, the boot behind: planks, not blocks.
        body.tint(120, 92, 66);
        body.cuboid(point(0.0, 0.36, 0.0), point(0.66, 0.03, 1.50), Material::Wood);
        body.tint(paint, (paint as f32 * 0.42) as u8, (paint as f32 * 0.30) as u8);
        for side in [-1.0f32, 1.0] {
            body.cuboid(point(side * 0.64, 0.58, 0.05), point(0.03, 0.19, 1.45), Material::Wood);
        }
        body.cuboid(point(0.0, 0.80, -1.08), point(0.61, 0.02, 0.42), Material::Wood);
        body.cuboid(point(0.0, 0.58, -1.48), point(0.61, 0.20, 0.02), Material::Wood);
        body.cuboid(point(0.0, 0.78, 1.18), point(0.61, 0.02, 0.32), Material::Wood);
        body.cuboid(point(0.0, 0.58, 1.48), point(0.61, 0.20, 0.02), Material::Wood);
        // The motor's grille, at the front.
        body.tint(70, 66, 64);
        body.cuboid(point(0.0, 0.58, -1.52), point(0.44, 0.14, 0.02), Material::Stone);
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
        let mut parts: Vec<Part> = (0..4u32)
            .map(|k| {
                let w = Part::wheel(Car::wheel_at(k), WHEEL).mass(15.0).brakes();
                if k < 2 { w.steers(STEERS) } else { w }
            })
            .collect();
        parts.push(Part::motor(point(0.0, 0.55, -1.05), 18_000.0, self.motor_kg, &[2, 3]));
        parts
    }

    fn affordances(&self) -> Affordances {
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
