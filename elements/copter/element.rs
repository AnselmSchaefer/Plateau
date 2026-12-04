//! A one-seat quadcopter (`elements/copter/element.rs`), WORLD_PLAN.md phase N: a light frame on
//! skids, four rotors, a motor, and no rule written about flying. Made of parts (`parts`): four
//! rotors at the ends of its arms, each lifting along its axis as hard as its share of the motor's
//! power and the air about it let it (`∛(2ρAP²)` hovering: barely any in water, none where the rule
//! book says nothing lifts), and the motor (90 kW, 110 kg) that drives them.
//!
//! What it offers a character (phase M): a seat in its middle for a person (1 to 2.2 m), and its
//! stick, worked from it: `lift` moves its collective lever (W up, S down; let go, it stays where it
//! was left, so it hovers once the lever is where it holds its weight), `turn` (A left), `pitch`
//! (the up arrow noses it down and it goes forward, as a plane's stick pushed). Its rotors lean a
//! little round its middle, each diagonal pair the other way (`CANT`), so working one pair harder
//! than the other turns it, as a real one's counter-turning rotors do; the pairs being diagonal, it
//! neither rolls nor pitches for it. It keeps itself level as a flight controller does, and nothing
//! in the engine does it for it: which way is up it reads from its rider (their eye over their feet,
//! in its own frame), and it works the rotors on the low side harder, as far as it tilts and as
//! fast. Its rotor blades are shown (ids 1 to 4), spun as they are worked.
//!
//! Played by hand (the vehicles tour, 2026-12-04): `lift` had been the throttle itself, so W climbed
//! flat out and letting go dropped it; `turn` worked its left and right rotors unevenly, which only
//! rolls it (and its levelling took that back); the arrows pitched it the other way from the plane.
//!
//! Pure procedural `Scene` layer (`sdf_bounds() == None`): its frame, arms, seat and skids are solid.

use plateau_sdk::*;

struct Copter {
    seed: u64,
    spin: f32,
    worked: f32,
    /// How it leaned when last worked (the world's up across and along it), to tell how fast.
    leaned: (f32, f32),
    /// Where its collective lever is (0 to 1): how hard its rotors are all worked.
    collective: f32,
    /// How long it has been turned (seconds, left above nought) and not yet stopped turning.
    yawed: f32,
    /// How fast it was leaning when last told (across and along a second): worked twice in one
    /// tick of the world's clock (by a key and by the clock), the second time has no time to tell.
    rate: (f32, f32),
}

/// Where its rotors are (across and along from its middle, and up), and how wide.
const ARM: f32 = 1.25;
const ROTOR_Y: f32 = 1.05;
const ROTOR: f32 = 1.0;
/// How far the stick's pitch works its rotors unevenly, and its turn each diagonal pair.
const TRIM: f32 = 0.15;
const TURN_TRIM: f32 = 0.2;
/// How far each rotor leans round its middle (radians), and how fast the lever moves (a second).
const CANT: f32 = 0.2;
const LEVER: f32 = 0.5;
/// How much of its rotors' power its lever works at the top: the rest is kept to steer and level
/// it, so a turn or a lean is as strong with the lever up as down.
const HEADROOM: f32 = 0.8;
/// For how much of as long as it was turned it turns back, let go of the turn.
const COUNTER: f32 = 0.55;
const COUNTER_LOW: f32 = 0.35;
/// How hard it levels itself: for how far it leans, and how fast.
const LEVEL: f32 = 2.5;
const LEVEL_RATE: f32 = 0.6;

impl Copter {
    fn rotor_at(k: u32) -> Point {
        let x = if k % 2 == 0 { -ARM } else { ARM };
        let z = if k < 2 { -ARM } else { ARM };
        point(x, ROTOR_Y, z)
    }

    /// Whether rotor `k` is of the pair that leans to turn it left (its front left and back right).
    fn turns_left(k: u32) -> bool {
        k == 0 || k == 3
    }

    /// Rotor `k`'s axis: up, leant round its middle, to the left for one pair, to the right for the
    /// other (the way a turn left about +y moves it, `up × at`).
    fn rotor_axis(k: u32) -> Point {
        let at = Copter::rotor_at(k);
        let n = (at.x * at.x + at.z * at.z).sqrt();
        let side = if Copter::turns_left(k) { 1.0 } else { -1.0 };
        let (t, c) = (side * sin(CANT) / n, cos(CANT));
        point(at.z * t, c, -at.x * t)
    }

    /// How rotor `k`'s blades are turned to lie across its leaning axis.
    fn rotor_tilt(k: u32) -> Quat {
        let a = Copter::rotor_axis(k);
        let n = (a.z * a.z + a.x * a.x).sqrt().max(1e-6);
        Quat::from_axis_angle(point(a.z / n, 0.0, -a.x / n), CANT)
    }
}

impl Element for Copter {
    fn new(seed: u64) -> Self {
        Copter { seed, spin: 0.0, worked: 0.0, leaned: (0.0, 0.0), collective: 0.0, yawed: 0.0, rate: (0.0, 0.0) }
    }

    fn name(&self) -> &str {
        "Quadcopter"
    }

    fn scene(&self) -> Scene {
        let mut s = Seeds::of(self.seed, 61);
        let mut frame = MeshBuilder::new();
        let c = (170.0 + s.next(-12.0, 12.0)) as u8;
        frame.tint(c, (c as f32 * 0.8) as u8, (c as f32 * 0.6) as u8);
        // Its seat pod, two skids under it, and four arms out to the rotors' hubs. The pod ends
        // short of the sitter's knees, so their legs hang in front of it, not through it.
        frame.cuboid(point(0.0, 0.55, 0.03), point(0.4, 0.12, 0.33), Material::Wood);
        frame.cuboid(point(0.0, 0.8, 0.28), point(0.32, 0.18, 0.04), Material::Wood);
        frame.tint(80, 76, 72);
        for side in [-1.0f32, 1.0] {
            frame.cuboid(point(side * 0.45, 0.05, 0.0), point(0.05, 0.05, 0.72), Material::Wood);
            for z in [-0.35f32, 0.35] {
                frame.capsule(point(side * 0.45, 0.04, z), point(side * 0.3, 0.45, z), 0.025, 5, Material::Wood);
            }
        }
        for k in 0..4u32 {
            let r = Copter::rotor_at(k);
            frame.capsule(point(0.0, 0.62, 0.0), point(r.x, ROTOR_Y - 0.06, r.z), 0.04, 6, Material::Wood);
            frame.ellipsoid(point(r.x, ROTOR_Y - 0.04, r.z), point(0.07, 0.07, 0.07), 8, 6, Material::Stone);
        }
        let blades = {
            let mut m = MeshBuilder::new();
            m.tint(60, 58, 56);
            m.cuboid(point(0.0, 0.0, 0.0), point(ROTOR, 0.012, 0.06), Material::Wood);
            m.build()
        };
        let mut sc = SceneBuilder::new();
        let m_frame = sc.add_mesh(frame.build());
        let m_blades = sc.add_mesh(blades);
        sc.place(m_frame, point(0.0, 0.0, 0.0), Quat::IDENTITY, point(1.0, 1.0, 1.0), true);
        for k in 0..4u32 {
            sc.spawn(k + 1, m_blades, Copter::rotor_at(k), Copter::rotor_tilt(k), point(1.0, 1.0, 1.0), false);
        }
        sc.build()
    }

    fn parts(&self) -> Vec<Part> {
        let mut parts: Vec<Part> = (0..4u32).map(|k| Part::rotor(Copter::rotor_at(k), Copter::rotor_axis(k), ROTOR).mass(8.0)).collect();
        // The motor is heavier by what the pod lost when it was cut short of the sitter's knees,
        // and forward by as much, so it is balanced as it was.
        parts.push(Part::motor(point(0.0, 0.51, -0.075), 90_000.0, 138.0, &[0, 1, 2, 3]));
        parts
    }

    fn affordances(&self) -> Affordances {
        Affordances {
            seats: vec![Seat::new("seat", point(0.0, 0.67, 0.0), 0.0, 1.0, 2.2, 140.0)],
            controls: vec![Control::from_seat("stick", 0, point(0.0, 0.9, -0.35), 1.0, 2.2, &["lift", "turn", "pitch"], &[])],
        }
    }

    fn control(&mut self, inputs: &Inputs, player: &PlayerState) -> Vec<Command> {
        let (lift, asked, pitch) = (inputs.axis(0), inputs.axis(1), inputs.axis(2));
        let dt = clamp(player.time - self.worked, 0.0, 0.1);
        self.worked = player.time;
        // It cannot feel itself turn (it is told which way is up, not how fast it turns), and in air
        // little stops a turn but its leaning rotors meeting the air as they go round: let go of
        // the turn, it turns the other way for a share of as long as it was turned (`COUNTER`, as a
        // pilot learns it), so it stops about where it was turned to.
        let turn = if asked != 0.0 {
            // The harder its rotors work, the more their leaning meets the air as it turns, and
            // the less it takes to stop it.
            self.yawed += (COUNTER + COUNTER_LOW * (1.0 - self.collective)) * asked * dt;
            asked
        } else if self.collective > 0.0 && abs(self.yawed) > 1e-4 {
            let back = if self.yawed > 0.0 { -1.0 } else { 1.0 };
            let step = min(abs(self.yawed), dt);
            self.yawed -= -back * step;
            if step < dt { back * step / dt.max(1e-6) } else { back }
        } else {
            self.yawed = 0.0;
            0.0
        };
        self.collective = clamp(self.collective + LEVER * lift * dt, 0.0, 1.0);
        self.spin += 40.0 * self.collective * dt;
        // Which way is up, in its own frame: its rider's eye over their feet. Leaning nose down,
        // the world's up leans toward its tail (+z); its right side down, toward its left (-x).
        let up = player.eye - player.feet;
        let n = (up.x * up.x + up.y * up.y + up.z * up.z).sqrt().max(1e-6);
        let (across, along) = (up.x / n, up.z / n);
        if dt > 0.0 {
            self.rate = ((across - self.leaned.0) / dt, (along - self.leaned.1) / dt);
            self.leaned = (across, along);
        }
        let (rate_across, rate_along) = self.rate;
        // Its low side's rotors worked harder: its front ones when nose down, its right ones when
        // right side down.
        let front_more = LEVEL * along + LEVEL_RATE * rate_along;
        let right_more = -(LEVEL * across + LEVEL_RATE * rate_across);
        let mut out = Vec::new();
        for k in 0..4u32 {
            let right = k % 2 == 1;
            let front = k < 2;
            // Nose down (the up arrow, pitch below nought): its back rotors harder; turned left: the
            // pair that leans left.
            let trim = TURN_TRIM * (if Copter::turns_left(k) { turn } else { -turn })
                + TRIM * (if front { pitch } else { -pitch })
                + if front { front_more } else { -front_more }
                + if right { right_more } else { -right_more };
            let go = if self.collective > 0.0 { clamp(HEADROOM * self.collective + trim, 0.0, 1.0) } else { 0.0 };
            out.push(drive(k, go, 0.0, 0.0));
            let a = if right { self.spin } else { -self.spin };
            out.push(Command::SetTransform(instance(k + 1, 1, Copter::rotor_at(k), Copter::rotor_tilt(k).mul(Quat::from_y(a)), point(1.0, 1.0, 1.0), false)));
        }
        out
    }
}

element!(Copter);
