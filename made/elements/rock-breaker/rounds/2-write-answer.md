```rust
//! A rock breaker (`made/elements/rock-breaker/element.rs`).
//!
//! A squat four-wheeled machine of painted iron: one driver's seat, a wood-fed tank and motor
//! behind it, and a heavy steel pick on an arm out in front. It is a body the engine steps
//! (`parts`): four wheels on a motor that drives the rear pair, the front pair steering. While
//! someone works it from the seat, the arm rises and drops about once a second, and the engine
//! makes its worked `Hew` stroke there (`workings`): a hole half a metre across, paid from the
//! tank, which is filled again by feeding it wood.

use plateau_sdk::*;

/// Where the arm hinges on its front posts.
const PIVOT: Point = Point { x: 0.0, y: 1.05, z: -0.95 };
/// The pick's point, in the arm's own frame (about the pivot).
const PICK_TIP: Point = Point { x: 0.0, y: -0.82, z: -1.2 };
/// How far the arm rises between strokes (radians).
const LIFT: f32 = 0.55;
/// The mesh the arm is drawn with.
const ARM_MESH: u32 = 3;
/// The seat's top.
const SEAT: Point = Point { x: 0.0, y: 0.95, z: 0.3 };
/// Wheels: radius and hubs.
const WHEEL_R: f32 = 0.38;
const WHEEL_X: f32 = 0.78;
const WHEEL_Z: f32 = 0.75;
/// What the tank holds (joules): enough for a cellar of some forty cubic metres and the driving.
const TANK: f32 = 30_000_000.0;
/// What one stroke draws: a ball half a metre across is 0.065 m³, at well over 100 kJ a m³.
const STROKE_J: f32 = 12_000.0;

struct RockBreaker {
    seed: u64,
}

fn arm_rot(angle: f32) -> Quat {
    Quat::from_axis_angle(point(1.0, 0.0, 0.0), angle)
}

/// The arm's lift at `time`: up slowly for three quarters of a second, then down hard.
fn swing(time: f32) -> f32 {
    let p = time - time.floor();
    if p < 0.75 {
        LIFT * ease(p / 0.75)
    } else {
        LIFT * (1.0 - (p - 0.75) / 0.25)
    }
}

impl Element for RockBreaker {
    fn new(seed: u64) -> Self {
        RockBreaker { seed }
    }

    fn name(&self) -> &str {
        "Rock Breaker"
    }

    fn scene(&self) -> Scene {
        let mut rng = Seeds::of(self.seed, 3);
        // A little difference of paint between placements: an ochre, worn.
        let (pr, pg, pb) = (rng.next(195.0, 225.0) as u8, rng.next(140.0, 165.0) as u8, rng.next(55.0, 75.0) as u8);

        // Mesh 0: the body, solid: chassis, deck, engine, tank, seat, front posts.
        let mut body = MeshBuilder::new();
        body.tint(pr, pg, pb);
        body.cuboid(point(0.0, 0.56, 0.0), point(0.55, 0.17, 1.02), Material::Stone);
        // Axle beams under the chassis.
        body.tint(70, 68, 66);
        body.cuboid(point(0.0, WHEEL_R, -WHEEL_Z), point(0.68, 0.06, 0.07), Material::Stone);
        body.cuboid(point(0.0, WHEEL_R, WHEEL_Z), point(0.68, 0.06, 0.07), Material::Stone);
        // Engine and wood tank behind the seat.
        body.tint(pr, pg, pb);
        body.cuboid(point(0.0, 0.98, 0.78), point(0.45, 0.26, 0.24), Material::Stone);
        body.tint(90, 86, 82);
        body.sweep_tube(&[(point(-0.4, 1.0, 0.45), 0.17), (point(0.4, 1.0, 0.45), 0.17)], 12, true, Material::Stone);
        // Seat and its back.
        body.tint(150, 110, 70);
        body.cuboid(point(SEAT.x, SEAT.y - 0.06, SEAT.z), point(0.25, 0.06, 0.22), Material::Wood);
        body.cuboid(point(0.0, 1.18, SEAT.z + 0.2), point(0.24, 0.24, 0.04), Material::Wood);
        // Seat pedestal.
        body.tint(70, 68, 66);
        body.cuboid(point(0.0, 0.81, SEAT.z), point(0.12, 0.09, 0.12), Material::Stone);
        // Front posts carrying the arm's hinge.
        body.tint(pr, pg, pb);
        for s in [-1.0, 1.0] {
            body.cuboid(point(0.2 * s, 0.9, PIVOT.z), point(0.06, 0.2, 0.09), Material::Stone);
        }
        // A counterweight on the back.
        body.tint(60, 58, 56);
        body.cuboid(point(0.0, 0.62, 1.08), point(0.5, 0.2, 0.08), Material::Stone);

        // Mesh 1: the four wheels, solid.
        let mut wheels = MeshBuilder::new();
        for (x, z) in [(-WHEEL_X, -WHEEL_Z), (WHEEL_X, -WHEEL_Z), (-WHEEL_X, WHEEL_Z), (WHEEL_X, WHEEL_Z)] {
            wheels.tint(45, 44, 44);
            wheels.sweep_tube(&[(point(x - 0.13, WHEEL_R, z), WHEEL_R - 0.03), (point(x - 0.11, WHEEL_R, z), WHEEL_R), (point(x + 0.11, WHEEL_R, z), WHEEL_R), (point(x + 0.13, WHEEL_R, z), WHEEL_R - 0.03)], 16, true, Material::Stone);
            wheels.tint(pr, pg, pb);
            let out = if x < 0.0 { -1.0 } else { 1.0 };
            wheels.sweep_tube(&[(point(x + 0.13 * out, WHEEL_R, z), 0.16), (point(x + 0.15 * out, WHEEL_R, z), 0.12)], 10, true, Material::Stone);
        }

        // Mesh 2: trim, not solid: roll frame, chimney, levers, lamps.
        let mut trim = MeshBuilder::new();
        trim.tint(70, 68, 66);
        for s in [-1.0, 1.0] {
            trim.sweep_tube(&[(point(0.5 * s, 0.72, 0.05), 0.035), (point(0.5 * s, 1.95, 0.05), 0.035), (point(0.5 * s, 1.95, 0.6), 0.035), (point(0.5 * s, 1.24, 0.6), 0.035)], 6, true, Material::Stone);
        }
        trim.sweep_tube(&[(point(-0.5, 1.95, 0.05), 0.035), (point(0.5, 1.95, 0.05), 0.035)], 6, true, Material::Stone);
        trim.sweep_tube(&[(point(-0.5, 1.95, 0.6), 0.035), (point(0.5, 1.95, 0.6), 0.035)], 6, true, Material::Stone);
        // Chimney of the wood burner.
        trim.tint(40, 38, 38);
        trim.sweep_tube(&[(point(0.28, 1.2, 0.85), 0.06), (point(0.28, 2.05, 0.85), 0.06), (point(0.28, 2.12, 0.85), 0.09)], 8, true, Material::Stone);
        // Two levers before the seat.
        for s in [-1.0, 1.0] {
            trim.tint(60, 58, 56);
            trim.sweep_tube(&[(point(0.17 * s, 0.73, 0.0), 0.018), (point(0.17 * s, 1.12, -0.06), 0.016)], 6, true, Material::Stone);
            trim.tint(170, 40, 30);
            trim.ellipsoid(point(0.17 * s, 1.14, -0.065), point(0.035, 0.035, 0.035), 6, 4, Material::Stone);
        }
        // Lamps on the frame.
        trim.tint(255, 225, 150);
        for s in [-1.0, 1.0] {
            trim.ellipsoid(point(0.5 * s, 1.9, -0.0), point(0.06, 0.06, 0.04), 8, 5, Material::Sand);
        }

        // Mesh 3: the arm and its pick, about its hinge.
        let mut arm = MeshBuilder::new();
        arm.tint(80, 78, 76);
        arm.sweep_tube(&[(point(-0.26, 0.0, 0.0), 0.07), (point(0.26, 0.0, 0.0), 0.07)], 10, true, Material::Stone);
        arm.tint(pr, pg, pb);
        arm.sweep_tube(&[(point(0.0, 0.0, 0.0), 0.1), (point(0.0, -0.08, -0.6), 0.09), (point(0.0, -0.3, -1.12), 0.075)], 10, true, Material::Stone);
        // The pick head: a steel block and its point.
        arm.tint(120, 122, 128);
        arm.cuboid(point(0.0, -0.32, -1.2), point(0.11, 0.1, 0.13), Material::Stone);
        arm.tint(150, 152, 160);
        arm.cone(point(0.0, -0.4, PICK_TIP.z), PICK_TIP.y + 0.4, 0.1, 10, Material::Stone);

        let mut sc = SceneBuilder::new();
        let m_body = sc.add_mesh(body.build());
        let m_wheels = sc.add_mesh(wheels.build());
        let m_trim = sc.add_mesh(trim.build());
        let m_arm = sc.add_mesh(arm.build());
        let one = point(1.0, 1.0, 1.0);
        sc.place(m_body, point(0.0, 0.0, 0.0), Quat::IDENTITY, one, true);
        sc.place(m_wheels, point(0.0, 0.0, 0.0), Quat::IDENTITY, one, true);
        sc.place(m_trim, point(0.0, 0.0, 0.0), Quat::IDENTITY, one, false);
        sc.spawn(1, m_arm, PIVOT, arm_rot(LIFT), one, false);
        sc.build()
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: vec![Seat::new("driver's seat", SEAT, 0.0, 1.0, 2.4, 140.0)],
            controls: vec![Control::from_seat("levers", 0, point(0.0, 1.12, -0.06), 1.0, 2.4, &["drive", "steer"], &["brake"])],
            climbs: Vec::new(),
        }
    }

    fn parts(&self) -> Vec<Part> {
        vec![
            Part::wheel(point(-WHEEL_X, WHEEL_R, -WHEEL_Z), WHEEL_R).steers(0.45).brakes(),
            Part::wheel(point(WHEEL_X, WHEEL_R, -WHEEL_Z), WHEEL_R).steers(0.45).brakes(),
            Part::wheel(point(-WHEEL_X, WHEEL_R, WHEEL_Z), WHEEL_R).brakes(),
            Part::wheel(point(WHEEL_X, WHEEL_R, WHEEL_Z), WHEEL_R).brakes(),
            Part::motor(point(0.0, 0.98, 0.78), 7_000.0, 320.0, &[2, 3]),
        ]
    }

    fn workings(&self) -> Workings {
        let tip = PIVOT + PICK_TIP;
        Workings {
            strokes: vec![Stroke::new(1, "pick", Deed::Hew, tip, 0.25, 0.6, 60).worked(0, STROKE_J)],
            tank: Some(Tank::full(TANK, &[Material::Wood])),
            ..Workings::default()
        }
    }

    fn control(&mut self, inputs: &Inputs, _worker: &PlayerState, time: f32) -> Vec<Command> {
        let go = clamp(inputs.axis(0), -1.0, 1.0) * 0.6;
        let steer = clamp(inputs.axis(1), -1.0, 1.0);
        let brake = if inputs.button(0) { 1.0 } else { 0.0 };
        let go = if brake > 0.0 { 0.0 } else { go };
        vec![
            drive(0, 0.0, steer, brake),
            drive(1, 0.0, steer, brake),
            drive(2, go, 0.0, brake),
            drive(3, go, 0.0, brake),
            Command::SetTransform(instance(1, ARM_MESH, PIVOT, arm_rot(swing(time)), point(1.0, 1.0, 1.0), false)),
        ]
    }
}

element!(RockBreaker);
```