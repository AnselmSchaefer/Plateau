//! Amphibious car (`elements/amphibian/element.rs`; WORLD_PLAN.md, phase N).
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`, unrooted). Combines four driven/braked
//! wheels (front pair steered), a watertight buoyant hull, a stern water propeller, and a single
//! motor feeding all of them (`drives = 0`). With zero land-vs-water rules anywhere in the engine
//! or module, its wheels drive it on the lawn (while the water prop in air does nothing) and its
//! hull floats it while its stern propeller drives and steers it across the pond (while its wheels
//! off the pond bed do nothing).

use plateau_sdk::*;

struct Amphibian {
    seed: u64,
    roll: f32,
    worked: f32,
}

const WHEEL_R: f32 = 0.34;
const TRACK_X: f32 = 0.82;
const FRONT_Z: f32 = -1.02;
const REAR_Z: f32 = 0.96;
const SEAT_Y: f32 = 0.58;
const PROP_Z: f32 = 1.54;
const PROP_Y: f32 = 0.14;

impl Element for Amphibian {
    fn new(seed: u64) -> Self {
        Amphibian { seed, roll: 0.0, worked: 0.0 }
    }

    fn name(&self) -> &str {
        "Amphibious Car"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 91);
        let mut body = MeshBuilder::new();

        // Watertight boat-shaped wooden hull (local y >= 0.0 so unrooted; low floor & pointed bow).
        let g = (146.0 + s.next(-10.0, 10.0)) as u8;
        body.tint(66, g, 138);
        // Flat keel floor & boat bow (-z) / stern transom (+z).
        body.cuboid(point(0.0, 0.28, 0.0), point(0.68, 0.08, 1.38), Material::Wood);
        body.cuboid(point(0.0, 0.52, -1.26), point(0.46, 0.24, 0.24), Material::Wood);
        body.cuboid(point(0.0, 0.54, 1.34), point(0.64, 0.26, 0.10), Material::Wood);
        // Side hull freeboard walls.
        body.cuboid(point(-0.68, 0.56, 0.04), point(0.07, 0.24, 1.26), Material::Wood);
        body.cuboid(point(0.68, 0.56, 0.04), point(0.07, 0.24, 1.26), Material::Wood);
        // Driver's bench & backrest.
        body.tint(198, 162, 118);
        body.cuboid(point(0.0, SEAT_Y - 0.04, 0.14), point(0.54, 0.05, 0.24), Material::Wood);
        body.cuboid(point(0.0, SEAT_Y + 0.20, 0.38), point(0.54, 0.22, 0.06), Material::Wood);

        // Four solid wheels standing down to y = 0.0.
        body.tint(44, 44, 48);
        for &(wx, wz) in &[(-TRACK_X, FRONT_Z), (TRACK_X, FRONT_Z), (-TRACK_X, REAR_Z), (TRACK_X, REAR_Z)] {
            let mut tire = Vec::new();
            for k in 0..=18 {
                let a = TAU * k as f32 / 18.0;
                tire.push((point(wx, WHEEL_R + (WHEEL_R - 0.055) * sin(a), wz + (WHEEL_R - 0.055) * cos(a)), 0.055));
            }
            body.sweep_tube(&tire, 6, false, Material::Wood);
        }

        // Mesh 1: Trim (windshield, gunwale rail, prop shaft).
        let mut trim = MeshBuilder::new();
        trim.tint(210, 214, 220);
        trim.capsule(point(-0.56, 0.80, -0.45), point(-0.56, 1.18, -0.35), 0.022, 6, Material::Stone);
        trim.capsule(point(0.56, 0.80, -0.45), point(0.56, 1.18, -0.35), 0.022, 6, Material::Stone);
        trim.capsule(point(-0.56, 1.18, -0.35), point(0.56, 1.18, -0.35), 0.022, 6, Material::Stone);
        trim.tint(112, 112, 118);
        trim.capsule(point(0.0, 0.32, 1.32), point(0.0, PROP_Y, PROP_Z), 0.026, 6, Material::Stone);

        // Mesh 2: Animated stern water propeller (id 1).
        let mut prop = MeshBuilder::new();
        prop.tint(214, 174, 72);
        prop.cuboid(point(0.0, 0.0, 0.0), point(0.05, 0.24, 0.02), Material::Stone);
        prop.cuboid(point(0.0, 0.0, 0.0), point(0.24, 0.05, 0.02), Material::Stone);

        let mut sc = SceneBuilder::new();
        let m_body = sc.add_mesh(body.build());
        let m_trim = sc.add_mesh(trim.build());
        let m_prop = sc.add_mesh(prop.build());
        sc.place(m_body, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        sc.place(m_trim, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.spawn(1, m_prop, point(0.0, PROP_Y, PROP_Z), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        sc.build()
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: vec![Seat::new("driver's seat", point(0.0, SEAT_Y, 0.14), 0.0, 1.0, 2.4, 200.0)],
            controls: vec![Control::from_seat("helm", 0, point(0.0, 0.88, -0.18), 1.0, 2.4, &["drive", "steer"], &["brake"])],
        }
    }

    fn parts(&self) -> Vec<Part> {
        vec![
            // 0..3: Four driven wheels (front steered, all braked).
            Part::wheel(point(-TRACK_X, WHEEL_R, FRONT_Z), WHEEL_R, true, true, true, 0.52),
            Part::wheel(point(TRACK_X, WHEEL_R, FRONT_Z), WHEEL_R, true, true, true, 0.52),
            Part::wheel(point(-TRACK_X, WHEEL_R, REAR_Z), WHEEL_R, true, false, true, 0.0),
            Part::wheel(point(TRACK_X, WHEEL_R, REAR_Z), WHEEL_R, true, false, true, 0.0),
            // 4: Buoyant watertight hull.
            Part::hull(point(0.0, 0.32, 0.0), 2.6, 0.95),
            // 5: Stern water propeller (pushes ONLY in water; vectored by `steer`).
            Part::propeller(point(0.0, PROP_Y, PROP_Z), point(0.0, 0.0, -1.0), 0.28, Medium::Water),
            // 6: One motor driving ALL driven parts (wheels on land, water propeller in water).
            Part::motor(26_000.0, 0),
        ]
    }

    fn control(&mut self, inputs: &Inputs, player: &PlayerState) -> Vec<Command> {
        let drive = inputs.axis(0);
        let steer = inputs.axis(1);
        let brake = if inputs.button(0) { 1.0 } else { 0.0 };
        let dt = clamp(player.time - self.worked, 0.0, 0.1);
        self.worked = player.time;
        self.roll += drive * 24.0 * dt;

        vec![
            Command::Drive(PartInput::effort(6, drive)),
            Command::Drive(PartInput::wheel(0, steer, brake)),
            Command::Drive(PartInput::wheel(1, steer, brake)),
            Command::Drive(PartInput::wheel(2, 0.0, brake)),
            Command::Drive(PartInput::wheel(3, 0.0, brake)),
            Command::Drive(PartInput::new(5, 0.0, steer, 0.0)),
            Command::SetTransform(instance(
                1,
                2,
                point(0.0, PROP_Y, PROP_Z),
                Quat::from_axis_angle(point(0.0, 0.0, 1.0), self.roll),
                point(1.0, 1.0, 1.0),
                false,
            )),
        ]
    }
}

element!(Amphibian);
