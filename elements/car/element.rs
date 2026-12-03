//! Four-wheeled motor car (`elements/car/element.rs`; WORLD_PLAN.md, phase N).
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`, unrooted). Declares four driven/braked
//! wheels (front pair steered) and one motor in `parts()`. Because it declares NO hull and NO
//! wings/rotor, it drives on solid ground (as far as material grip allows), cannot climb vertical
//! walls, cannot fly, and sinks (default heavy stone-framed chassis) or floats (light wood chassis
//! when `param[0] >= 0.5`) as its body's own mass and volume dictate.

use plateau_sdk::*;

struct MotorCar {
    seed: u64,
    light_wood: bool,
    roll: f32,
    worked: f32,
}

const WHEEL_R: f32 = 0.34;
const TRACK_X: f32 = 0.78;
const FRONT_Z: f32 = -1.05;
const REAR_Z: f32 = 1.05;
const SEAT_Y: f32 = 0.56;

impl Element for MotorCar {
    fn new(seed: u64) -> Self {
        let p = params();
        let light_wood = param(&p, 0, 0.0) >= 0.5;
        MotorCar { seed, light_wood, roll: 0.0, worked: 0.0 }
    }

    fn name(&self) -> &str {
        if self.light_wood { "Timber Roadster" } else { "Motor Car" }
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 41);
        let chassis_mat = if self.light_wood { Material::Wood } else { Material::Stone };

        // Mesh 0: Solid chassis, floorpan, hood, fenders, bench seat, and four solid wheel tires.
        // Local y >= 0.0 so it is unrooted and stands cleanly on its four tires.
        let mut body = MeshBuilder::new();
        // Lower chassis rails & heavy frame.
        body.tint(92, 96, 104);
        body.cuboid(point(0.0, 0.38, 0.0), point(0.62, 0.10, 1.48), chassis_mat);
        // Hood / engine bay up front (-z).
        let r = (178.0 + s.next(-10.0, 10.0)) as u8;
        body.tint(r, 76, 62);
        body.cuboid(point(0.0, 0.64, -0.92), point(0.58, 0.20, 0.54), chassis_mat);
        // Side doors & rear deck (+z).
        body.cuboid(point(-0.60, 0.60, 0.20), point(0.06, 0.18, 0.66), Material::Wood);
        body.cuboid(point(0.60, 0.60, 0.20), point(0.06, 0.18, 0.66), Material::Wood);
        body.cuboid(point(0.0, 0.62, 1.12), point(0.58, 0.20, 0.36), Material::Wood);
        // Driver's bench & backrest.
        body.tint(128, 86, 54);
        body.cuboid(point(0.0, SEAT_Y - 0.04, 0.18), point(0.52, 0.05, 0.24), Material::Wood);
        body.cuboid(point(0.0, SEAT_Y + 0.22, 0.42), point(0.52, 0.24, 0.06), Material::Wood);

        // Axles and solid outer tire treads (y = 0.0..2*WHEEL_R).
        body.tint(58, 58, 62);
        body.capsule(point(-TRACK_X, WHEEL_R, FRONT_Z), point(TRACK_X, WHEEL_R, FRONT_Z), 0.04, 6, chassis_mat);
        body.capsule(point(-TRACK_X, WHEEL_R, REAR_Z), point(TRACK_X, WHEEL_R, REAR_Z), 0.04, 6, chassis_mat);
        body.tint(44, 44, 48);
        for &(wx, wz) in &[(-TRACK_X, FRONT_Z), (TRACK_X, FRONT_Z), (-TRACK_X, REAR_Z), (TRACK_X, REAR_Z)] {
            let mut tire = Vec::new();
            for k in 0..=20 {
                let a = TAU * k as f32 / 20.0;
                tire.push((point(wx, WHEEL_R + (WHEEL_R - 0.055) * sin(a), wz + (WHEEL_R - 0.055) * cos(a)), 0.055));
            }
            body.sweep_tube(&tire, 6, false, Material::Wood);
        }

        // Mesh 1: Non-solid windshield frame, headlamps, steering column.
        let mut trim = MeshBuilder::new();
        trim.tint(195, 198, 204);
        trim.capsule(point(-0.54, 0.82, -0.36), point(-0.54, 1.24, -0.26), 0.022, 6, Material::Stone);
        trim.capsule(point(0.54, 0.82, -0.36), point(0.54, 1.24, -0.26), 0.022, 6, Material::Stone);
        trim.capsule(point(-0.54, 1.24, -0.26), point(0.54, 1.24, -0.26), 0.022, 6, Material::Stone);
        trim.tint(245, 232, 175);
        for side in [-0.42f32, 0.42] {
            trim.ellipsoid(point(side, 0.66, -1.48), point(0.09, 0.09, 0.05), 8, 6, Material::Stone);
        }
        trim.tint(70, 70, 74);
        trim.capsule(point(0.0, 0.64, -0.38), point(0.0, 0.90, -0.14), 0.024, 6, Material::Stone);

        // Mesh 2: Animated spoked wheel hub (ids 1..=4).
        let mut wheel = MeshBuilder::new();
        wheel.tint(210, 174, 118);
        for k in 0..6 {
            let a = TAU * k as f32 / 6.0;
            wheel.capsule(point(0.0, 0.0, 0.0), point(0.0, (WHEEL_R - 0.06) * sin(a), (WHEEL_R - 0.06) * cos(a)), 0.018, 5, Material::Wood);
        }
        wheel.tint(120, 122, 128);
        wheel.ellipsoid(point(0.0, 0.0, 0.0), point(0.07, 0.07, 0.07), 8, 6, Material::Stone);

        let mut sc = SceneBuilder::new();
        let m_body = sc.add_mesh(body.build());
        let m_trim = sc.add_mesh(trim.build());
        let m_wheel = sc.add_mesh(wheel.build());
        sc.place(m_body, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(m_trim, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        for (id, (wx, wz)) in [
            (1u32, (-TRACK_X, FRONT_Z)),
            (2, (TRACK_X, FRONT_Z)),
            (3, (-TRACK_X, REAR_Z)),
            (4, (TRACK_X, REAR_Z)),
        ] {
            sc.spawn(id, m_wheel, point(wx, WHEEL_R, wz), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        }
        sc.build()
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: vec![Seat::new("driver's seat", point(0.0, SEAT_Y, 0.16), 0.0, 1.0, 2.4, 200.0)],
            controls: vec![Control::from_seat("wheel", 0, point(0.0, 0.90, -0.14), 1.0, 2.4, &["drive", "steer"], &["brake"])],
        }
    }

    fn parts(&self) -> Vec<Part> {
        vec![
            // 0, 1: Front steered, driven, braked wheels.
            Part::wheel(point(-TRACK_X, WHEEL_R, FRONT_Z), WHEEL_R, true, true, true, 0.52),
            Part::wheel(point(TRACK_X, WHEEL_R, FRONT_Z), WHEEL_R, true, true, true, 0.52),
            // 2, 3: Rear driven, braked wheels.
            Part::wheel(point(-TRACK_X, WHEEL_R, REAR_Z), WHEEL_R, true, false, true, 0.0),
            Part::wheel(point(TRACK_X, WHEEL_R, REAR_Z), WHEEL_R, true, false, true, 0.0),
            // 4: Motor feeding all driven wheels (`drives = 0`).
            Part::motor(28_000.0, 0),
        ]
    }

    fn control(&mut self, inputs: &Inputs, player: &PlayerState) -> Vec<Command> {
        let drive = inputs.axis(0);
        let steer = inputs.axis(1);
        let brake = if inputs.button(0) { 1.0 } else { 0.0 };
        let dt = clamp(player.time - self.worked, 0.0, 0.1);
        self.worked = player.time;
        self.roll += drive * 8.0 * dt;

        let mut out = vec![
            Command::Drive(PartInput::effort(4, drive)),
            Command::Drive(PartInput::wheel(0, steer, brake)),
            Command::Drive(PartInput::wheel(1, steer, brake)),
            Command::Drive(PartInput::wheel(2, 0.0, brake)),
            Command::Drive(PartInput::wheel(3, 0.0, brake)),
        ];
        let spin = Quat::from_axis_angle(point(1.0, 0.0, 0.0), -self.roll);
        let front_rot = Quat::from_y(steer * 0.52).mul(spin);
        for (id, (wx, wz), rot) in [
            (1u32, (-TRACK_X, FRONT_Z), front_rot),
            (2, (TRACK_X, FRONT_Z), front_rot),
            (3, (-TRACK_X, REAR_Z), spin),
            (4, (TRACK_X, REAR_Z), spin),
        ] {
            out.push(Command::SetTransform(instance(id, 2, point(wx, WHEEL_R, wz), rot, point(1.0, 1.0, 1.0), false)));
        }
        out
    }
}

element!(MotorCar);
