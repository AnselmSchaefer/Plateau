//! A two-wheeled handcart (`elements/cart/element.rs`): a plank bed with low sides on an axle and
//! two spoked wheels, a little caster wheel at its front to stand on, and two shafts reaching back
//! to a handle bar.
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`, unrooted). Its bed, sides, shafts, the
//! caster's fork and the wheel rims are solid; the wheels' spokes and hubs are shown (ids 1 and 2)
//! and turn as it goes. What it offers a character (`affordances`, WORLD_PLAN.md phase M): its
//! handle, worked standing behind it by a person (1.2 to 2.4 m tall): `push` (-1 to 1) pushes it
//! ahead or pulls it back, `turn` turns it.
//!
//! Made of parts (`parts`, phase N): its two wheels, which no motor drives, so whoever works the
//! handle works them with their own strength (a person's sustained power, no faster than they
//! walk), turned by working one harder than the other, and chocked when no one does (braked: left
//! on a slope, it stays); and the caster, steered as it is turned. It
//! asks nothing of the world but that (`drive`): the engine rolls it over the ground as its wheels'
//! grip allows, stops it at what it meets, and brings whoever pushes it along.

use plateau_sdk::*;

struct Cart {
    seed: u64,
    /// How far its wheels have turned (radians), and when it was last worked (the player's time).
    roll: f32,
    worked: f32,
}

/// The caster: its wheel's radius and where it is (z).
const CASTER: f32 = 0.09;
const CASTER_Z: f32 = -0.56;
/// How much harder one wheel is worked than the other to turn it, and how far the caster steers.
const TURN_SHARE: f32 = 0.6;
const CASTER_STEERS: f32 = 0.6;

/// The wheels' radius and where their axle is (z), the bed's height, the handle (z, y).
const WHEEL: f32 = 0.3;
const AXLE_Z: f32 = 0.05;
const BED: f32 = 0.42;
const HANDLE: (f32, f32) = (1.02, 0.88);

impl Element for Cart {
    fn new(seed: u64) -> Self {
        Cart { seed, roll: 0.0, worked: 0.0 }
    }

    fn name(&self) -> &str {
        "Handcart"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 29);
        let mut body = MeshBuilder::new();
        let shade = |s: &mut Seeds| (176.0 + s.next(-12.0, 12.0)) as u8;
        // The bed and its low sides.
        for k in 0..4 {
            let x = (k as f32 - 1.5) * 0.16;
            let c = shade(&mut s);
            body.tint(c, (c as f32 * 0.8) as u8, (c as f32 * 0.6) as u8);
            body.cuboid(point(x, BED, -0.15), point(0.075, 0.022, 0.48), Material::Wood);
        }
        body.tint(150, 112, 80);
        for side in [-1.0f32, 1.0] {
            body.cuboid(point(side * 0.34, BED + 0.11, -0.15), point(0.018, 0.09, 0.48), Material::Wood);
        }
        body.cuboid(point(0.0, BED + 0.11, -0.62), point(0.34, 0.09, 0.018), Material::Wood);
        body.cuboid(point(0.0, BED + 0.11, 0.32), point(0.34, 0.09, 0.018), Material::Wood);
        // The caster's fork at its front, down from the bed to the little wheel's axle, and its
        // wheel (solid: the caster's rim is its rim).
        body.tint(90, 84, 80);
        for side in [-1.0f32, 1.0] {
            body.capsule(point(side * 0.045, BED - 0.02, CASTER_Z), point(side * 0.045, CASTER, CASTER_Z), 0.012, 5, Material::Stone);
        }
        body.tint(70, 64, 60);
        let mut tyre = Vec::new();
        for k in 0..=16 {
            let a = TAU * k as f32 / 16.0;
            tyre.push((point(0.0, CASTER + (CASTER - 0.02) * sin(a), CASTER_Z + (CASTER - 0.02) * cos(a)), 0.02));
        }
        body.sweep_tube(&tyre, 6, false, Material::Wood);
        // The axle under the bed.
        body.tint(90, 84, 80);
        body.capsule(point(-0.45, WHEEL, AXLE_Z), point(0.45, WHEEL, AXLE_Z), 0.025, 6, Material::Stone);
        // The rims: what it rolls on (round, so the same however far they have turned).
        body.tint(98, 70, 46);
        for side in [-1.0f32, 1.0] {
            let mut rim = Vec::new();
            for k in 0..=24 {
                let a = TAU * k as f32 / 24.0;
                rim.push((point(side * 0.44, WHEEL + (WHEEL - 0.028) * sin(a), AXLE_Z + (WHEEL - 0.028) * cos(a)), 0.028));
            }
            body.sweep_tube(&rim, 6, false, Material::Wood);
        }
        // Two shafts back from the bed to the handle bar.
        body.tint(160, 122, 86);
        for side in [-1.0f32, 1.0] {
            body.capsule(point(side * 0.26, BED, 0.2), point(side * 0.26, HANDLE.1, HANDLE.0 - 0.02), 0.025, 6, Material::Wood);
        }
        body.tint(110, 76, 50);
        body.capsule(point(-0.30, HANDLE.1, HANDLE.0), point(0.30, HANDLE.1, HANDLE.0), 0.028, 8, Material::Wood);

        // A wheel's hub and eight spokes, about its own axle (x): they turn as it goes.
        let wheel = || {
            let mut w = MeshBuilder::new();
            w.moving(point(0.0, 0.0, 0.0));
            w.tint(120, 92, 66);
            for k in 0..8 {
                let a = TAU * k as f32 / 8.0;
                w.capsule(point(0.0, 0.0, 0.0), point(0.0, 0.95 * WHEEL * sin(a), 0.95 * WHEEL * cos(a)), 0.012, 5, Material::Wood);
            }
            w.tint(80, 74, 70);
            w.ellipsoid(point(0.0, 0.0, 0.0), point(0.05, 0.045, 0.045), 8, 6, Material::Stone);
            w.build()
        };

        let mut sc = SceneBuilder::new();
        let m_body = sc.add_mesh(body.build());
        let m_wheel = sc.add_mesh(wheel());
        sc.place(m_body, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        for (id, side) in [(1u32, -1.0f32), (2, 1.0)] {
            sc.spawn(id, m_wheel, point(side * 0.44, WHEEL, AXLE_Z), Quat::IDENTITY, point(1.0, 1.0, 1.0), false);
        }
        sc.build()
    }

    fn affordances(&self) -> Affordances {
        Affordances { seats: Vec::new(), controls: vec![Control::standing("handle", point(0.0, HANDLE.1, HANDLE.0), 0.45, 1.2, 2.4, &["push", "turn"], &[])], climbs: Vec::new() }
    }

    fn parts(&self) -> Vec<Part> {
        vec![
            Part::wheel(point(-0.44, WHEEL, AXLE_Z), WHEEL).brakes(),
            Part::wheel(point(0.44, WHEEL, AXLE_Z), WHEEL).brakes(),
            Part::wheel(point(0.0, CASTER, CASTER_Z), CASTER).steers(CASTER_STEERS),
        ]
    }

    fn control(&mut self, inputs: &Inputs, player: &PlayerState, time: f32) -> Vec<Command> {
        let (push, turn) = (inputs.axis(0), inputs.axis(1));
        let dt = clamp(time - self.worked, 0.0, 0.1);
        self.worked = time;
        // Its wheels roll as far as it goes (its worker goes with it: their velocity is its own,
        // in its frame): forward (-z) turns them about -x.
        self.roll += -player.velocity.z * dt / WHEEL;
        // Turned left (counter-clockwise from above), its right wheel is worked harder.
        let mut out = vec![
            drive(0, clamp(push - TURN_SHARE * turn, -1.0, 1.0), 0.0, 0.0),
            drive(1, clamp(push + TURN_SHARE * turn, -1.0, 1.0), 0.0, 0.0),
            drive(2, 0.0, turn, 0.0),
        ];
        for (id, side) in [(1u32, -1.0f32), (2, 1.0)] {
            let rot = Quat::from_axis_angle(point(1.0, 0.0, 0.0), -self.roll);
            out.push(Command::SetTransform(instance(id, 1, point(side * 0.44, WHEEL, AXLE_Z), rot, point(1.0, 1.0, 1.0), false)));
        }
        out
    }
}

element!(Cart);
