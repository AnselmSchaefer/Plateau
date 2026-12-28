//! A wood-and-fabric ultralight (`elements/plane/element.rs`), WORLD_PLAN.md phase N: wings and a
//! propeller, and no rule written about flying. Its wings lift only moving through what they are in
//! (air, cloud: so it flies through a cloud), its propeller pushes as hard as the air lets it, and
//! the engine keeps it out of everything solid (so not through rock). Where the rule book gives no
//! lift ("no flying here"), its wings lift nothing and it only rolls.
//!
//! Its parts: a left and a right wing (their ailerons), a tailplane (its elevator), a fin (its
//! rudder), a propeller at its nose, a nose wheel that steers and two main wheels, all braked, and a
//! motor (30 kW, 40 kg) driving the propeller. What it offers a character (phase M): a pilot's
//! seat, for a person (1 to 2.2 m), and its stick, worked from it: `throttle` (0 to 1: pulled back,
//! idle), `turn` (left is positive: it banks and yaws that way), and `pitch` (positive: nose up).
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`): its frame, seat, wings and tail are
//! solid (fabric is `leaf`: light); its propeller is shown (id 1), spinning with the throttle.

use plateau_sdk::*;

struct Plane {
    spin: f32,
    worked: f32,
}

/// The wings: their half span, chord, where their middles are (y, z), and how far ailerons turn.
const SPAN: f32 = 6.4;
const CHORD: f32 = 2.0;
const WING_Y: f32 = 1.55;
const WING_Z: f32 = -0.25;
const AILERON: f32 = 0.22;
/// The wings' incidence: their up tilted back so they meet the air rising a little, level.
const INCIDENCE: f32 = 0.09;
/// The tail: where it is (z), its tailplane's span and chord, its fin's height, and how far the
/// elevator and the rudder turn; the elevator's trim (radians, for its cruising pitch).
const TAIL_Z: f32 = 3.3;
const TAIL_SPAN: f32 = 3.4;
const TAIL_CHORD: f32 = 1.2;
const FIN: f32 = 1.1;
const ELEVATOR: f32 = 0.35;
const RUDDER: f32 = 0.35;
const TRIM: f32 = -0.08;
/// The propeller, at the nose.
const PROP: Point = point(0.0, 0.95, -2.15);
const PROP_R: f32 = 0.85;
const SEAT: Point = point(0.0, 0.62, -0.55);

impl Element for Plane {
    fn new(_seed: u64) -> Self {
        Plane { spin: 0.0, worked: 0.0 }
    }

    fn name(&self) -> &str {
        "Ultralight"
    }

    fn scene(&self) -> Scene {
        let mut frame = MeshBuilder::new();
        // The keel of the frame from the nose to the tail, and the struts up to the wing.
        frame.tint(150, 116, 80);
        frame.capsule(point(0.0, 0.55, -2.0), point(0.0, 0.95, TAIL_Z), 0.04, 6, Material::Wood);
        frame.capsule(point(0.0, 0.95, -2.0), point(0.0, 0.55, -2.0), 0.05, 6, Material::Wood);
        for side in [-1.0f32, 1.0] {
            frame.capsule(point(0.0, 0.55, -0.9), point(side * 1.4, WING_Y - 0.03, WING_Z), 0.03, 5, Material::Wood);
            frame.capsule(point(0.0, 0.55, 0.3), point(side * 1.4, WING_Y - 0.03, WING_Z + 0.4), 0.03, 5, Material::Wood);
            // The main wheels' legs.
            frame.capsule(point(0.0, 0.55, 0.15), point(side * 0.9, 0.30, 0.15), 0.03, 5, Material::Wood);
        }
        frame.capsule(point(0.0, 0.55, -1.6), point(0.0, 0.25, -1.6), 0.03, 5, Material::Wood);
        // The pilot's seat, and the motor's block behind the propeller.
        frame.tint(176, 140, 96);
        frame.cuboid(point(SEAT.x, SEAT.y - 0.05, SEAT.z), point(0.24, 0.05, 0.24), Material::Wood);
        frame.cuboid(point(SEAT.x, SEAT.y + 0.3, SEAT.z + 0.28), point(0.24, 0.3, 0.03), Material::Wood);
        frame.tint(80, 76, 72);
        frame.cuboid(point(0.0, 0.95, -1.95), point(0.16, 0.14, 0.18), Material::Leaf);
        // The propeller's shaft.
        frame.capsule(point(0.0, PROP.y, -1.95), PROP, 0.03, 6, Material::Wood);
        // The fabric: wings, tailplane, fin (thin, and light).
        let mut fabric = MeshBuilder::new();
        fabric.tint(236, 226, 196);
        fabric.cuboid(point(0.0, WING_Y, WING_Z), point(SPAN, 0.008, 0.5 * CHORD), Material::Leaf);
        fabric.cuboid(point(0.0, 0.98, TAIL_Z), point(0.5 * TAIL_SPAN, 0.015, 0.5 * TAIL_CHORD), Material::Leaf);
        fabric.tint(200, 60, 50);
        fabric.cuboid(point(0.0, 0.98 + 0.5 * FIN, TAIL_Z + 0.1), point(0.015, 0.5 * FIN, 0.45), Material::Leaf);
        // The wheels (solid: it stands on them).
        let mut wheels = MeshBuilder::new();
        wheels.tint(50, 46, 44);
        for (x, z, r) in [(-0.9f32, 0.15f32, 0.3f32), (0.9, 0.15, 0.3), (0.0, -1.6, 0.25)] {
            let mut tyre = Vec::new();
            for k in 0..=16 {
                let a = TAU * k as f32 / 16.0;
                tyre.push((point(x, r + (r - 0.05) * sin(a), z + (r - 0.05) * cos(a)), 0.05));
            }
            wheels.sweep_tube(&tyre, 6, false, Material::Wood);
        }
        // The propeller (shown, spinning).
        let mut prop = MeshBuilder::new();
        prop.moving(point(0.0, 0.0, 0.0));
        prop.tint(190, 150, 96);
        for k in 0..2 {
            let a = PI * k as f32;
            prop.capsule(point(0.0, 0.0, 0.0), point(PROP_R * cos(a), PROP_R * sin(a), 0.0), 0.045, 5, Material::Wood);
        }
        let mut sc = SceneBuilder::new();
        let m_frame = sc.add_mesh(frame.build());
        let m_fabric = sc.add_mesh(fabric.build());
        let m_wheels = sc.add_mesh(wheels.build());
        let m_prop = sc.add_mesh(prop.build());
        sc.place(m_frame, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(m_fabric, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(m_wheels, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.spawn(1, m_prop, PROP, Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.build()
    }

    fn parts(&self) -> Vec<Part> {
        vec![
            // 0, 1: the left and right wings (their ailerons); 2: the tailplane (its elevator);
            // 3: the fin (its rudder: its up is across).
            Part::wing(point(-0.5 * SPAN, WING_Y, WING_Z), point(0.0, cos(INCIDENCE), sin(INCIDENCE)), SPAN, CHORD).steers(AILERON),
            Part::wing(point(0.5 * SPAN, WING_Y, WING_Z), point(0.0, cos(INCIDENCE), sin(INCIDENCE)), SPAN, CHORD).steers(AILERON),
            Part::wing(point(0.0, 0.98, TAIL_Z), point(0.0, 1.0, 0.0), TAIL_SPAN, TAIL_CHORD).steers(ELEVATOR),
            Part::wing(point(0.0, 0.98 + 0.5 * FIN, TAIL_Z + 0.1), point(1.0, 0.0, 0.0), FIN, 0.9).steers(RUDDER),
            // 4: the propeller; 5: the nose wheel; 6, 7: the main wheels; 8: the motor.
            Part::propeller(PROP, point(0.0, 0.0, -1.0), PROP_R),
            Part::wheel(point(0.0, 0.25, -1.6), 0.25).steers(0.4).brakes().mass(5.0),
            Part::wheel(point(-0.9, 0.30, 0.15), 0.30).brakes().mass(6.0),
            Part::wheel(point(0.9, 0.30, 0.15), 0.30).brakes().mass(6.0),
            Part::motor(point(0.0, 0.95, -1.95), 30_000.0, 40.0, &[4]),
        ]
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: vec![Seat::new("pilot's seat", SEAT, 0.0, 1.0, 2.2, 140.0)],
            controls: vec![Control::from_seat("stick", 0, point(0.0, 1.0, -0.95), 1.0, 2.2, &["throttle", "turn", "pitch"], &[])],
            climbs: Vec::new(),
        }
    }

    fn control(&mut self, inputs: &Inputs, player: &PlayerState, time: f32) -> Vec<Command> {
        let (throttle, turn, pitch) = (clamp(inputs.axis(0), 0.0, 1.0), inputs.axis(1), inputs.axis(2));
        let dt = clamp(time - self.worked, 0.0, 0.1);
        self.worked = time;
        self.spin += 60.0 * throttle * dt;
        // Turning left, the right wing lifts more (left aileron up), the rudder swings the nose left,
        // the nose wheel steers left. Nose up, the elevator lifts the tail less.
        let elevator = clamp(TRIM / ELEVATOR - pitch, -1.0, 1.0);
        vec![
            drive(0, 0.0, -turn, 0.0),
            drive(1, 0.0, turn, 0.0),
            drive(2, 0.0, elevator, 0.0),
            drive(3, 0.0, turn, 0.0),
            drive(4, throttle, 0.0, 0.0),
            drive(5, 0.0, turn, 0.0),
            Command::SetTransform(instance(1, 3, PROP, Quat::from_axis_angle(point(0.0, 0.0, 1.0), self.spin), point(1.0, 1.0, 1.0), false)),
        ]
    }
}

element!(Plane);
