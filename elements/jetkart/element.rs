//! A jet kart (`elements/jetkart/element.rs`), WORLD_PLAN.md phase N: a low wooden platform on three
//! free wheels, pushed by a jet, and no rule written about jets. Made of parts (`parts`): two rear
//! wheels and a steered front one, none driven (they only roll, and brake), a jet at its tail
//! pushing it forward wherever it breathes (air, cloud or mist: under water it pushes nothing), and
//! the motor (16 kW, 40 kg) that drives the jet.
//!
//! What it offers a character (phase M): a seat for a person (1 to 2.2 m) and its wheel, worked from
//! it: `thrust` (0 to 1), `steer` (left is positive), and the `brake` button.
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`): its platform, seat and jet are solid; its
//! wheels are shown (ids 1 to 3), turned as they steer and roll.

use plateau_sdk::*;

struct JetKart {
    seed: u64,
    roll: f32,
    worked: f32,
}

const WHEEL: f32 = 0.2;
const STEERS: f32 = 0.45;

impl JetKart {
    fn wheel_at(k: u32) -> Point {
        match k {
            0 => point(0.0, WHEEL, -0.85),
            1 => point(-0.5, WHEEL, 0.6),
            _ => point(0.5, WHEEL, 0.6),
        }
    }
}

impl Element for JetKart {
    fn new(seed: u64) -> Self {
        JetKart { seed, roll: 0.0, worked: 0.0 }
    }

    fn name(&self) -> &str {
        "Jet kart"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 67);
        let mut body = MeshBuilder::new();
        let c = (168.0 + s.next(-12.0, 12.0)) as u8;
        body.tint(c, (c as f32 * 0.78) as u8, (c as f32 * 0.56) as u8);
        body.cuboid(point(0.0, 0.3, 0.0), point(0.42, 0.05, 0.95), Material::Wood);
        body.tint(120, 60, 44);
        body.cuboid(point(0.0, 0.45, 0.25), point(0.24, 0.1, 0.22), Material::Wood);
        body.cuboid(point(0.0, 0.62, 0.46), point(0.24, 0.16, 0.03), Material::Wood);
        // The jet at its tail: a stone pod.
        body.tint(86, 84, 82);
        body.capsule(point(0.0, 0.52, 0.78), point(0.0, 0.52, 1.12), 0.13, 10, Material::Stone);
        // The struts down to its three hubs.
        for k in 0..3u32 {
            let hub = JetKart::wheel_at(k);
            body.capsule(point(0.76 * hub.x, 0.3, hub.z), hub, 0.03, 6, Material::Stone);
        }
        let wheel = {
            let mut w = MeshBuilder::new();
            w.moving(point(0.0, 0.0, 0.0));
            w.tint(54, 50, 48);
            w.capsule(point(-0.05, 0.0, 0.0), point(0.05, 0.0, 0.0), WHEEL, 10, Material::Wood);
            w.build()
        };
        let mut sc = SceneBuilder::new();
        let m_body = sc.add_mesh(body.build());
        let m_wheel = sc.add_mesh(wheel);
        sc.place(m_body, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        for k in 0..3u32 {
            sc.spawn(k + 1, m_wheel, JetKart::wheel_at(k), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        }
        sc.build()
    }

    fn parts(&self) -> Vec<Part> {
        let mut parts: Vec<Part> = (0..3u32)
            .map(|k| {
                let w = Part::wheel(JetKart::wheel_at(k), WHEEL).mass(6.0).brakes();
                if k == 0 { w.steers(STEERS) } else { w }
            })
            .collect();
        parts.push(Part::jet(point(0.0, 0.52, 1.2), point(0.0, 0.0, -1.0)).mass(20.0));
        parts.push(Part::motor(point(0.0, 0.4, 0.7), 16_000.0, 40.0, &[3]));
        parts
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: vec![Seat::new("seat", point(0.0, 0.55, 0.25), 0.0, 1.0, 2.2, 140.0)],
            controls: vec![Control::from_seat("wheel", 0, point(0.0, 0.7, -0.2), 1.0, 2.2, &["thrust", "steer"], &["brake"])],
            climbs: Vec::new(),
        }
    }

    fn control(&mut self, inputs: &Inputs, player: &PlayerState, time: f32) -> Vec<Command> {
        let (thrust, steer) = (clamp(inputs.axis(0), 0.0, 1.0), inputs.axis(1));
        let dt = clamp(time - self.worked, 0.0, 0.1);
        self.worked = time;
        self.roll += -player.velocity.z * dt / WHEEL;
        let brake = if inputs.button(0) { 1.0 } else { 0.0 };
        let mut out = vec![drive(3, thrust, 0.0, 0.0), drive(0, 0.0, steer, brake), drive(1, 0.0, 0.0, brake), drive(2, 0.0, 0.0, brake)];
        for k in 0..3u32 {
            let turn = if k == 0 { Quat::from_y(steer * STEERS) } else { Quat::IDENTITY };
            let rot = turn.mul(Quat::from_axis_angle(point(1.0, 0.0, 0.0), -self.roll));
            out.push(Command::SetTransform(instance(k + 1, 1, JetKart::wheel_at(k), rot, point(1.0, 1.0, 1.0), false)));
        }
        out
    }
}

element!(JetKart);
