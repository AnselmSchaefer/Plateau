//! An amphibious car (`elements/amphibian/element.rs`), WORLD_PLAN.md phase N: wheels, a hull and a
//! propeller, and no rule written for it. On land its wheels push and its propeller turns in air
//! (pushing next to nothing); in water its wheels touch nothing, its hull floats it, and its
//! propeller pushes: it drives, and it swims, because of what it is made of.
//!
//! Its parts: two front wheels that steer, two rear wheels, all braked; a closed hull (its tub, 3.1
//! m long); a propeller at its stern, turned as it steers (an outboard); and a motor (20 kW, 160 kg)
//! driving the rear wheels and the propeller. What it offers a character (phase M): a driver's seat
//! and a passenger's, and its wheel, worked from the driver's: `drive`, `steer` and `brake`, as the
//! car's.
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`): its tub and seats are solid; its wheels
//! and propeller are shown (ids 1 to 5).

use plateau_sdk::*;

struct Amphibian {
    seed: u64,
    roll: f32,
    spin: f32,
    steer: f32,
    worked: f32,
}

const WHEEL: f32 = 0.34;
const TRACK: f32 = 0.80;
const FRONT_Z: f32 = -1.05;
const REAR_Z: f32 = 1.05;
const STEERS: f32 = 0.5;
const SEAT_Y: f32 = 0.70;
const SEAT_X: f32 = 0.32;
const SEAT_Z: f32 = 0.25;
/// The propeller, below the stern, and how far it turns.
const PROP: Point = point(0.0, 0.40, 1.68);
const PROP_STEERS: f32 = 0.6;

fn wheel_at(k: u32) -> Point {
    let x = if k % 2 == 0 { -TRACK } else { TRACK };
    let z = if k < 2 { FRONT_Z } else { REAR_Z };
    point(x, WHEEL, z)
}

fn wheel_mesh() -> MeshData {
    let mut w = MeshBuilder::new();
    w.moving(point(0.0, 0.0, 0.0));
    w.tint(40, 40, 42);
    let mut tyre = Vec::new();
    for k in 0..=20 {
        let a = TAU * k as f32 / 20.0;
        tyre.push((point(0.0, (WHEEL - 0.08) * sin(a), (WHEEL - 0.08) * cos(a)), 0.08));
    }
    w.sweep_tube(&tyre, 6, false, Material::Wood);
    w.tint(200, 196, 180);
    w.ellipsoid(point(0.0, 0.0, 0.0), point(0.08, 0.17, 0.17), 10, 6, Material::Stone);
    w.build()
}

fn propeller_mesh() -> MeshData {
    let mut p = MeshBuilder::new();
    p.moving(point(0.0, 0.0, 0.0));
    p.tint(180, 150, 90);
    for k in 0..3 {
        let a = TAU * k as f32 / 3.0;
        p.capsule(point(0.0, 0.0, 0.0), point(0.15 * cos(a), 0.15 * sin(a), 0.0), 0.03, 5, Material::Wood);
    }
    p.ellipsoid(point(0.0, 0.0, 0.0), point(0.04, 0.04, 0.06), 6, 4, Material::Stone);
    p.build()
}

impl Element for Amphibian {
    fn new(seed: u64) -> Self {
        Amphibian { seed, roll: 0.0, spin: 0.0, steer: 0.0, worked: 0.0 }
    }

    fn name(&self) -> &str {
        "Amphibious Car"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 43);
        let paint = (180.0 + s.next(-20.0, 20.0)) as u8;
        let mut tub = MeshBuilder::new();
        // The tub: a floor, high sides, a raked bow, a transom; seats inside.
        tub.tint(paint / 3, paint / 2, paint);
        tub.cuboid(point(0.0, 0.40, 0.0), point(0.70, 0.06, 1.50), Material::Wood);
        for side in [-1.0f32, 1.0] {
            tub.cuboid(point(side * 0.68, 0.66, 0.0), point(0.04, 0.26, 1.52), Material::Wood);
        }
        tub.cuboid(point(0.0, 0.70, -1.30), point(0.66, 0.22, 0.24), Material::Wood);
        tub.cuboid(point(0.0, 0.66, 1.52), point(0.66, 0.26, 0.04), Material::Wood);
        tub.tint(200, 190, 170);
        for side in [-1.0f32, 1.0] {
            tub.cuboid(point(side * SEAT_X, SEAT_Y - 0.08, SEAT_Z), point(0.24, 0.08, 0.24), Material::Wood);
            tub.cuboid(point(side * SEAT_X, SEAT_Y + 0.20, SEAT_Z + 0.26), point(0.24, 0.24, 0.04), Material::Wood);
        }
        // Its axles, from hub to hub: what the wheels turn on.
        tub.tint(80, 74, 70);
        for z in [FRONT_Z, REAR_Z] {
            tub.capsule(point(-TRACK, WHEEL, z), point(TRACK, WHEEL, z), 0.03, 6, Material::Wood);
        }
        // The propeller's shaft, out through the transom.
        tub.capsule(point(0.0, PROP.y, 1.5), PROP, 0.025, 6, Material::Wood);
        let mut sc = SceneBuilder::new();
        let m_tub = sc.add_mesh(tub.build());
        let m_wheel = sc.add_mesh(wheel_mesh());
        let m_prop = sc.add_mesh(propeller_mesh());
        sc.place(m_tub, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        for k in 0..4u32 {
            sc.spawn(k + 1, m_wheel, wheel_at(k), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        }
        sc.spawn(5, m_prop, PROP, Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.build()
    }

    fn parts(&self) -> Vec<Part> {
        let mut parts: Vec<Part> = (0..4u32)
            .map(|k| {
                let w = Part::wheel(wheel_at(k), WHEEL).mass(15.0).brakes();
                if k < 2 { w.steers(STEERS) } else { w }
            })
            .collect();
        // 4: the tub, closed; 5: the propeller; 6: the motor.
        parts.push(Part::hull(point(0.0, 0.66, 0.0), point(0.72, 0.30, 1.55)));
        parts.push(Part::propeller(PROP, point(0.0, 0.0, -1.0), 0.16).steers(PROP_STEERS));
        parts.push(Part::motor(point(0.0, 0.62, -1.10), 20_000.0, 160.0, &[2, 3, 5]));
        parts
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: vec![
                Seat::new("driver's seat", point(-SEAT_X, SEAT_Y, SEAT_Z), 0.0, 1.0, 2.2, 160.0),
                Seat::new("passenger's seat", point(SEAT_X, SEAT_Y, SEAT_Z), 0.0, 1.0, 2.2, 160.0),
            ],
            controls: vec![Control::from_seat("wheel", 0, point(-SEAT_X, 1.02, -0.32), 1.0, 2.2, &["drive", "steer"], &["brake"])],
            climbs: Vec::new(),
        }
    }

    fn control(&mut self, inputs: &Inputs, player: &PlayerState, time: f32) -> Vec<Command> {
        let (go, steer) = (inputs.axis(0), inputs.axis(1));
        let dt = clamp(time - self.worked, 0.0, 0.1);
        self.worked = time;
        self.roll += -player.velocity.z * dt / WHEEL;
        self.spin += 40.0 * go * dt;
        self.steer = steer;
        // An outboard turns its push to the side it turns from: left, its stern swings right.
        let brake = if inputs.button(0) { 1.0 } else { 0.0 };
        let go = if brake > 0.0 { 0.0 } else { go };
        let mut out = vec![
            drive(2, go, 0.0, brake),
            drive(3, go, 0.0, brake),
            drive(0, 0.0, steer, brake),
            drive(1, 0.0, steer, brake),
            drive(5, go, -steer, 0.0),
        ];
        for k in 0..4u32 {
            let turn = if k < 2 { Quat::from_y(steer * STEERS) } else { Quat::IDENTITY };
            let rot = turn.mul(Quat::from_axis_angle(point(1.0, 0.0, 0.0), -self.roll));
            out.push(Command::SetTransform(instance(k + 1, 1, wheel_at(k), rot, point(1.0, 1.0, 1.0), false)));
        }
        let rot = Quat::from_y(-steer * PROP_STEERS).mul(Quat::from_axis_angle(point(0.0, 0.0, 1.0), self.spin));
        out.push(Command::SetTransform(instance(5, 2, PROP, rot, point(1.0, 1.0, 1.0), false)));
        out
    }
}

element!(Amphibian);
