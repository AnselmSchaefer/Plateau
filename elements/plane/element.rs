//! Light timber monoplane (`elements/plane/element.rs`; WORLD_PLAN.md, phase N).
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`, unrooted). Declares a nose air propeller
//! powered by a motor, left and right lifting wings, horizontal tail elevator, vertical rudder,
//! and three unpowered landing wheels. Accelerates along the lawn on its wheels, lifts off when
//! airspeed builds wing lift above weight, flies through `Material::Cloud` volumes, stops at solid
//! rock, and stays grounded when the area's rule book sets `allow_flight: false`.

use plateau_sdk::*;

struct Monoplane {
    seed: u64,
    spin: f32,
    worked: f32,
}

const SEAT_Y: f32 = 0.62;
const PROP_Z: f32 = -1.78;
const PROP_Y: f32 = 0.90;

impl Element for Monoplane {
    fn new(seed: u64) -> Self {
        Monoplane { seed, spin: 0.0, worked: 0.0 }
    }

    fn name(&self) -> &str {
        "Timber Monoplane"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 73);
        let mut body = MeshBuilder::new();

        // Slender light timber/canvas ultralight frame (y >= 0.0 so unrooted; low solid volume keeps
        // empty mass ~130 kg so it lifts off cleanly inside a 64 m meadow!).
        let shade = (208.0 + s.next(-10.0, 10.0)) as u8;
        body.tint(shade, (shade as f32 * 0.85) as u8, (shade as f32 * 0.62) as u8);
        // Open tubular fuselage spine & light cockpit floor.
        body.capsule(point(0.0, 0.86, -1.62), point(0.0, 0.92, 2.25), 0.11, 8, Material::Wood);
        body.cuboid(point(0.0, 0.58, 0.15), point(0.28, 0.035, 0.36), Material::Wood);
        body.cuboid(point(0.0, 0.82, -1.20), point(0.22, 0.14, 0.42), Material::Leaf);

        // Thin fabric-covered high main wings (Material::Leaf keeps mass realistic like doped canvas).
        body.tint(238, 226, 192);
        body.cuboid(point(0.0, 1.18, -0.15), point(3.65, 0.018, 0.78), Material::Leaf);
        // Horizontal tailplane & vertical fin.
        body.cuboid(point(0.0, 0.96, 2.20), point(1.15, 0.015, 0.32), Material::Leaf);
        body.cuboid(point(0.0, 1.28, 2.22), point(0.015, 0.32, 0.28), Material::Leaf);

        // Landing gear struts and three small wheels (bottom at y = 0.0).
        body.tint(96, 78, 60);
        body.capsule(point(-0.24, 0.58, -0.45), point(-0.75, 0.24, -0.45), 0.02, 5, Material::Wood);
        body.capsule(point(0.24, 0.58, -0.45), point(0.75, 0.24, -0.45), 0.02, 5, Material::Wood);
        body.capsule(point(0.0, 0.86, 2.05), point(0.0, 0.16, 2.05), 0.016, 5, Material::Wood);
        body.tint(46, 46, 50);
        for &(wx, wy, wz, r) in &[(-0.75f32, 0.24f32, -0.45f32, 0.24f32), (0.75, 0.24, -0.45, 0.24), (0.0, 0.16, 2.05, 0.16)] {
            let mut wheel = Vec::new();
            for k in 0..=14 {
                let a = TAU * k as f32 / 14.0;
                wheel.push((point(wx, wy + (r - 0.025) * sin(a), wz + (r - 0.025) * cos(a)), 0.025));
            }
            body.sweep_tube(&wheel, 5, false, Material::Leaf);
        }

        // Mesh 1: Non-solid wing struts, cockpit coaming, nose spinner.
        let mut trim = MeshBuilder::new();
        trim.tint(128, 92, 62);
        trim.capsule(point(-0.30, 0.62, -0.15), point(-1.75, 1.15, -0.15), 0.02, 6, Material::Wood);
        trim.capsule(point(0.30, 0.62, -0.15), point(1.75, 1.15, -0.15), 0.02, 6, Material::Wood);
        trim.tint(182, 62, 52);
        trim.ellipsoid(point(0.0, PROP_Y, PROP_Z + 0.08), point(0.14, 0.14, 0.20), 8, 6, Material::Wood);

        // Mesh 2: Animated two-blade wooden propeller (id 1, non-solid).
        let mut prop = MeshBuilder::new();
        prop.tint(164, 114, 72);
        prop.cuboid(point(0.0, 0.0, 0.0), point(0.06, 0.74, 0.02), Material::Wood);
        prop.tint(224, 198, 86);
        prop.cuboid(point(0.0, 0.68, 0.0), point(0.055, 0.08, 0.022), Material::Wood);
        prop.cuboid(point(0.0, -0.68, 0.0), point(0.055, 0.08, 0.022), Material::Wood);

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
            seats: vec![Seat::new("cockpit", point(0.0, SEAT_Y, 0.15), 0.0, 1.0, 2.4, 160.0)],
            controls: vec![Control::from_seat("stick", 0, point(0.0, 0.85, -0.15), 1.0, 2.4, &["throttle", "yaw", "pitch"], &["brake"])],
        }
    }

    fn parts(&self) -> Vec<Part> {
        vec![
            // 0: Nose air propeller (works ONLY in air/cloud/mist).
            Part::propeller(point(0.0, PROP_Y, PROP_Z), point(0.0, 0.0, -1.0), 0.78, Medium::Air),
            // 1: Motor driving ONLY the air propeller (bit 0).
            Part::motor(95_000.0, 1 << 0),
            // 2, 3: Left and right main lifting wings (total 16.4 m², balanced just aft of CoM at z=0.40 for pitch stability).
            Part::wing(point(-1.85, 1.18, 0.42), point(0.0, 1.0, 0.0), 8.2, 1.4),
            Part::wing(point(1.85, 1.18, 0.42), point(0.0, 1.0, 0.0), 8.2, 1.4),
            // 4: Horizontal tail elevator (symmetric airfoil, pitches nose up/down).
            Part::wing(point(0.0, 0.96, 2.20), point(0.0, 1.0, 0.0), 1.6, 1.0),
            // 5: Vertical tail fin / rudder (yaws left/right & weathervanes).
            Part::wing(point(0.0, 1.28, 2.22), point(1.0, 0.0, 0.0), 1.1, 1.0),
            // 6, 7, 8: Passive unpowered landing gear wheels.
            Part::wheel(point(-0.75, 0.24, -0.45), 0.24, false, false, true, 0.0),
            Part::wheel(point(0.75, 0.24, -0.45), 0.24, false, false, true, 0.0),
            Part::wheel(point(0.0, 0.16, 2.05), 0.16, false, true, false, 0.45),
        ]
    }

    fn control(&mut self, inputs: &Inputs, player: &PlayerState) -> Vec<Command> {
        let throttle = clamp(inputs.axis(0), 0.0, 1.0);
        let yaw = inputs.axis(1);
        let pitch = inputs.axis(2);
        let brake = if inputs.button(0) { 1.0 } else { 0.0 };
        let dt = clamp(player.time - self.worked, 0.0, 0.1);
        self.worked = player.time;
        self.spin += (2.0 + 34.0 * throttle) * dt;

        // Elevator pitch authority (negative effort on tail pushes tail down -> nose up)
        // plus gentle flap camber assist on climb.
        let elev = clamp(-pitch * 0.75, -1.0, 1.0);
        let flap = clamp(pitch * 0.55 + 0.12, -0.35, 0.75);

        vec![
            Command::Drive(PartInput::effort(1, throttle)),
            Command::Drive(PartInput::effort(2, flap)),
            Command::Drive(PartInput::effort(3, flap)),
            Command::Drive(PartInput::effort(4, elev)),
            Command::Drive(PartInput::effort(5, yaw)),
            Command::Drive(PartInput::wheel(6, 0.0, brake)),
            Command::Drive(PartInput::wheel(7, 0.0, brake)),
            Command::Drive(PartInput::wheel(8, -yaw, 0.0)),
            Command::SetTransform(instance(
                1,
                2,
                point(0.0, PROP_Y, PROP_Z),
                Quat::from_axis_angle(point(0.0, 0.0, 1.0), self.spin),
                point(1.0, 1.0, 1.0),
                false,
            )),
        ]
    }
}

element!(Monoplane);
