//! A four-legged strider (`elements/strider/element.rs`), WORLD_PLAN.md phase N: a wooden body on
//! four legs a small motor drives, and no rule written about walking. Made of parts (`parts`): four
//! legs, one at each corner, each a foot that pushes along the ground as it is driven and holds
//! where it is not (it does not roll); and the motor (4 kW, 80 kg) that drives them. The engine does
//! the rest: its feet push only where they touch the ground, as far as its grip allows.
//!
//! What it offers a character (phase M): a saddle for a person (1 to 2.2 m), and its reins, worked
//! from the saddle: `walk` (-1 to 1) walks it ahead or back, `turn` turns it (left is positive: its
//! right legs are driven harder). Its legs are shown (ids 1 to 4), swinging as it walks.
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`): its body and saddle are solid.

use plateau_sdk::*;

struct Strider {
    seed: u64,
    /// How far its gait has gone (radians), and when it was last worked (the player's time).
    gait: f32,
    worked: f32,
}

/// Where its hips are (across, up, along) and how far its feet reach below them.
const HIP_X: f32 = 0.42;
const HIP_Y: f32 = 0.62;
const HIP_Z: f32 = 0.6;
const REACH: f32 = 0.62;
/// How much harder one side's legs are driven to turn it.
const TURN_SHARE: f32 = 0.7;

impl Strider {
    fn hip(k: u32) -> Point {
        let x = if k % 2 == 0 { -HIP_X } else { HIP_X };
        let z = if k < 2 { -HIP_Z } else { HIP_Z };
        point(x, HIP_Y, z)
    }
}

impl Element for Strider {
    fn new(seed: u64) -> Self {
        Strider { seed, gait: 0.0, worked: 0.0 }
    }

    fn name(&self) -> &str {
        "Strider"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 53);
        let mut body = MeshBuilder::new();
        let c = (150.0 + s.next(-14.0, 14.0)) as u8;
        body.tint(c, (c as f32 * 0.74) as u8, (c as f32 * 0.52) as u8);
        body.cuboid(point(0.0, 0.8, 0.0), point(0.5, 0.16, 0.78), Material::Wood);
        // Its head at the front, its saddle on top.
        body.tint(120, 88, 60);
        body.cuboid(point(0.0, 1.02, -0.86), point(0.16, 0.14, 0.14), Material::Wood);
        body.tint(110, 52, 40);
        body.cuboid(point(0.0, 1.0, 0.1), point(0.24, 0.04, 0.26), Material::Wood);
        // Its hips: what its legs swing on.
        for k in 0..4u32 {
            body.ellipsoid(Strider::hip(k), point(0.08, 0.08, 0.08), 8, 6, Material::Wood);
        }
        let leg = {
            let mut m = MeshBuilder::new();
            m.moving(point(0.0, 0.0, 0.0));
            m.tint(96, 72, 50);
            m.capsule(point(0.0, 0.0, 0.0), point(0.0, -REACH + 0.06, 0.0), 0.06, 6, Material::Wood);
            m.build()
        };
        let mut sc = SceneBuilder::new();
        let m_body = sc.add_mesh(body.build());
        let m_leg = sc.add_mesh(leg);
        sc.place(m_body, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        for k in 0..4u32 {
            sc.spawn(k + 1, m_leg, Strider::hip(k), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        }
        sc.build()
    }

    fn parts(&self) -> Vec<Part> {
        let mut parts: Vec<Part> = (0..4u32).map(|k| Part::leg(Strider::hip(k), REACH).mass(12.0)).collect();
        parts.push(Part::motor(point(0.0, 0.8, 0.0), 4_000.0, 80.0, &[0, 1, 2, 3]));
        parts
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: vec![Seat::new("saddle", point(0.0, 1.04, 0.1), 0.0, 1.0, 2.2, 160.0)],
            controls: vec![Control::from_seat("reins", 0, point(0.0, 1.2, -0.5), 1.0, 2.2, &["walk", "turn"], &[])],
            climbs: Vec::new(),
        }
    }

    fn control(&mut self, inputs: &Inputs, player: &PlayerState, time: f32) -> Vec<Command> {
        let (walk, turn) = (inputs.axis(0), inputs.axis(1));
        let dt = clamp(time - self.worked, 0.0, 0.1);
        self.worked = time;
        // Its gait goes as far as it walks (its rider's velocity is its own, in its frame).
        self.gait += -player.velocity.z * dt / (0.5 * REACH);
        let mut out = Vec::new();
        // Its right legs worked harder to turn left; walking flat out, its walk gives way to the turn
        // rather than the turn to the walk (else W and A together barely turn it).
        let (mut left, mut right) = (walk - TURN_SHARE * turn, walk + TURN_SHARE * turn);
        let over = max(left.abs(), right.abs()) - 1.0;
        if over > 0.0 {
            let back = if walk < 0.0 { -over } else { over };
            (left, right) = (clamp(left - back, -1.0, 1.0), clamp(right - back, -1.0, 1.0));
        }
        for k in 0..4u32 {
            let go = if k % 2 == 1 { right } else { left };
            out.push(drive(k, go, 0.0, 0.0));
            // Diagonal pairs swing together.
            let phase = if k == 0 || k == 3 { 0.0 } else { PI };
            let swing = 0.35 * sin(self.gait + phase);
            out.push(Command::SetTransform(instance(k + 1, 1, Strider::hip(k), Quat::from_axis_angle(point(1.0, 0.0, 0.0), swing), point(1.0, 1.0, 1.0), false)));
        }
        out
    }
}

element!(Strider);
