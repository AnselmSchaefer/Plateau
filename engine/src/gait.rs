//! How a walking or running body's legs move, so its feet land and leave the ground where they
//! should (a stance foot stays put on the ground while the body passes over it, and no leg is
//! asked to reach further than it can). Lengths are in the body's own heights, as everywhere in
//! `body`.
//!
//! Each leg swings in the sagittal plane. Two-bone inverse
//! kinematics (`leg_ik`) gives the hip and knee turns that put the foot where the stride says.
//! Walking and running are one stride (`stride`) with a foot path (`foot`) through it; `walk` puts
//! them together for a body's legs.

use std::f32::consts::PI;
use crate::math::Exact;

use crate::math;

/// The angle whose cosine is `c` (0 to PI), from the engine's own `atan2`.
fn acos(c: f32) -> f32 {
    math::atan2((1.0 - c * c).most(0.0).sqrt(), c)
}

/// The leg length (hip height, in heights) of a person, the reference a stride is scaled from.
pub const PERSON_LEG: f32 = 0.53;

/// The most legs a gait moves (a quadruped).
pub const MOST_LEGS: usize = 4;

/// The shortest a step gets, as a share of a walking step: slower than this, steps stay this long
/// rather than come ever quicker as a body starts or stops.
pub const SHORTEST_STEP: f32 = 0.2;

/// How high a swinging foot lifts at most (its heel drawn up early in the swing, low again as it
/// comes through to land), as a share of the hip's height.
const CLEAR: f32 = 0.123;
/// Where a foot turns over as it pushes off, from its ankle, as shares of the hip's height: the
/// ball of the foot forward of the ankle, and the ankle above the ground (a person's 0.125 m and
/// 0.078 m on a leg 0.86 m long).
const BALL: f32 = 0.145;
const TOE: f32 = 0.09;
const HEEL: f32 = 0.065;
const ANKLE: f32 = 0.09;
/// Of where a stance foot goes under the body, the share forward of the hip: a foot lands nearer
/// under the body than it leaves behind it, pushing off.
const FRONT: f32 = 0.4;
/// How much shorter than straight a stance leg is held (a share of its length), so it is never
/// locked: a little walking, and much more in the middle of a running stance, where it gives.
const SOFT: f32 = 0.003;
const GIVE: f32 = 0.035;
/// The shortest hip height a rig is taken to have, and the farthest its leg may lean at rest
/// (radians). A rig outside these is held to them, so every turn stays finite.
const SHORTEST_LEG: f32 = 0.02;
const MOST_TILT: f32 = 0.6;

/// A stride: how far one full stride carries the body, and how the feet share it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stride {
    /// Heights the body travels in one full stride (two steps, a left and a right).
    pub cycle: f32,
    /// The share of the stride a foot spends on the ground (its stance).
    pub duty: f32,
    /// How far a stance foot sweeps from under the hip, forward or back (heights).
    pub reach: f32,
    /// How much of it is running (0 walking to 1): a quadruped walks one foot after another and
    /// trots in diagonal pairs (`limb_offset`).
    pub running: f32,
    /// Forward shift of the step on a grade, in heights.
    pub shift: f32,
}

/// A stride for a body whose legs are `leg` heights tall, `running` from 0 (walking) to 1 (running).
/// Stride length grows with leg length (short legs take shorter strides, so a badger trots where a
/// person strides), and a running foot is on the ground for less of each stride.
pub fn stride(leg: f32, running: f32) -> Stride {
    let r = running.clamp(0.0, 1.0);
    let cycle = (0.795 + 0.805 * r) * (leg.most(SHORTEST_LEG) / PERSON_LEG);
    let duty = 0.6 - 0.30 * r;
    // The stance foot covers exactly what the body covers while it is on the ground, so it does
    // not slide: duty * cycle = 2 * reach.
    let reach = 0.5 * duty * cycle;
    Stride { cycle, duty, reach, running: r, shift: 0.0 }
}

/// Heights the body travels while the stride turns once, at `moving` (0 standing, 1 at walking pace
/// or faster). Below walking pace the steps are shorter (`walk` sweeps the feet `moving` as far),
/// so they come round sooner and a planted foot still keeps pace with the ground.
pub fn travel(stride: Stride, moving: f32) -> f32 {
    stride.cycle * moving.clamp(SHORTEST_STEP, 1.0)
}

/// How far ahead of the phase limb `i` of a body with `legs` legs is, `running` from 0 to 1: a
/// biped alternates; a quadruped (0 front left, 1 front right, 2 back left, 3 back right) walks one
/// foot at a time, each back foot followed by the front one on its side a quarter of a stride later
/// (back left, front left, back right, front right), and trots in diagonal pairs (0 with 3, 1 with
/// 2), turning from the one to the other as it speeds up.
pub fn limb_offset(i: usize, legs: usize, running: f32) -> f32 {
    if legs == MOST_LEGS {
        let r = running.clamp(0.0, 1.0);
        let walk = [0.25, 0.75, 0.0, 0.5][i % MOST_LEGS];
        let trot = [0.0, 0.5, 0.5, 0.0][i % MOST_LEGS];
        2.0 * PI * (walk + (trot - walk) * r)
    } else if i.is_multiple_of(2) {
        0.0
    } else {
        PI
    }
}

/// Where a foot is in its stride at `phase`: on the ground and how far through its stance (0 as it
/// lands to 1 as it leaves), or in the air and how far through its swing.
pub fn stance(phase: f32, duty: f32) -> (bool, f32) {
    let p = phase.rem_euclid(2.0 * PI) / (2.0 * PI);
    if p < duty { (true, p / duty) } else { (false, (p - duty) / (1.0 - duty)) }
}

/// How far forward a leg is at `phase`, from 1 (as it lands, foremost) to -1 (as it leaves the
/// ground, rearmost): in step with `foot`, but turning smoothly. Arms swing against it.
pub fn swing(phase: f32, duty: f32) -> f32 {
    let p = phase.rem_euclid(2.0 * PI) / (2.0 * PI);
    if p < duty { math::cos(PI * p / duty) } else { -math::cos(PI * (p - duty) / (1.0 - duty)) }
}

/// Where a foot is in its stride at `phase` (0 to 2 PI; the foot is planted for the first `duty`
/// of it, sweeping from forward to back under the body, then swings forward through the air).
/// Returns the foot's forward offset from the hip (forward positive) and how far it lifts off
/// the ground (heights). `clear` is the most it lifts.
pub fn foot(phase: f32, duty: f32, reach: f32, clear: f32) -> (f32, f32) {
    let p = phase.rem_euclid(2.0 * PI) / (2.0 * PI);
    if p < duty {
        (reach * (1.0 - 2.0 * p / duty), 0.0)
    } else {
        let u = (p - duty) / (1.0 - duty);
        (-reach + 2.0 * reach * u, clear * math::sin(PI * u))
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Pitch of the foot and of the toe relative to the ground (positive toes up).
/// In a walk the heel rises over the ball, then the forefoot rolls over the
/// toe. Both keep rotating through lift-off so the knee can swing through.
pub fn foot_roll(planted: bool, u: f32, moving: f32, stride: Stride) -> (f32, f32) {
    let r = stride.running;
    let heel = (0.22 - 0.10 * r) * moving;
    if planted && u < 0.55 {
        return (heel * (1.0 - smooth(u / 0.25)), 0.0);
    }

    // Use one clock either side of lift-off. On this clock stance ends at
    // 0.6 even when the fraction of time spent planted changes with pace.
    let p = if planted { 0.6 * u } else { 0.6 + 0.6 * u * (1.0 - stride.duty) / stride.duty };
    let rise = smooth((p - 0.33) / 0.32) * (0.54 + 0.46 * smooth((p - 0.46) / 0.21));
    let toe = -0.58 * (1.0 - r) * moving * smooth((p - 0.455) / 0.21) * (1.0 - smooth((p - 0.64) / 0.16));
    let run = if planted { smooth((u - 0.55) / 0.45) } else { 1.0 };
    let push = -moving * (1.08 * rise * (1.0 - r) + 1.09 * run * r);
    let pitch = if planted { push } else { push + (heel - push) * smooth(u / 0.87) };
    (pitch, toe)
}

/// Ankle displacement (up, forward) about the heel on landing or the ball
/// and toe at push-off. The toe stays fixed as the ball leaves the ground.
fn rocker(leg: &Leg, roll: f32, toe: f32) -> (f32, f32) {
    let pivot = if roll > 0.0 { -HEEL } else { BALL } * leg.hip;
    let ankle = ANKLE * leg.hip;
    let forefoot = TOE * leg.hip;
    let (s, c) = (math::sin(roll), math::cos(roll));
    let up = -pivot * s - ankle * (1.0 - c) - forefoot * math::sin(toe);
    let ahead = pivot * (1.0 - c) - ankle * s + forefoot * (1.0 - math::cos(toe));
    (up, ahead)
}

/// Two-bone leg inverse kinematics in the sagittal plane. `fwd` is the foot's forward offset from
/// the hip (forward positive) and `down` how far below the hip it is; `thigh` and `shin` are the
/// bone lengths. Returns the hip turn (about x, forward positive, from straight down) and the knee
/// turn (about x, relative to the thigh; negative bends the shin back). A foot out of reach is
/// reached as far as the leg allows.
pub fn leg_ik(fwd: f32, down: f32, thigh: f32, shin: f32) -> (f32, f32) {
    let d2 = fwd * fwd + down * down;
    let d = d2.sqrt().clamp(1e-5, (thigh + shin).most(1e-5));
    // Knee: the interior angle of the triangle hip-knee-foot, and the bend is what is left of PI.
    let cos_inner = ((thigh * thigh + shin * shin - d * d) / (2.0 * thigh * shin)).clamp(-1.0, 1.0);
    let knee = -(PI - acos(cos_inner));
    // Hip: the direction to the foot (from straight down, forward positive), plus the angle the
    // thigh sits off that direction, which the bend pushes forward.
    let cos_off = ((thigh * thigh + d * d - shin * shin) / (2.0 * thigh * d)).clamp(-1.0, 1.0);
    let hip = math::atan2(fwd, down) + acos(cos_off);
    (hip, knee)
}

/// Where a leg's foot lands for a hip turn and knee turn: the forward offset and the drop from the
/// hip (the inverse of `leg_ik`, for checking it).
pub fn leg_foot(hip: f32, knee: f32, thigh: f32, shin: f32) -> (f32, f32) {
    let (sh, ch) = (math::sin(hip), math::cos(hip));
    let a = hip + knee;
    let (sa, ca) = (math::sin(a), math::cos(a));
    (thigh * sh + shin * sa, thigh * ch + shin * ca)
}

/// One leg as it stands at rest, in the body's own heights. At rest it is straight.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Leg {
    /// How high the hip stands above the ground.
    pub hip: f32,
    /// Hip to knee.
    pub thigh: f32,
    /// Knee to the ground.
    pub shin: f32,
    /// How far the leg leans forward from straight down at rest (radians).
    pub tilt: f32,
    /// Whether it bends at a knee.
    pub knee: bool,
}

impl Leg {
    /// The built-in person's legs: hip, knee and ankle 0.925, 0.475 and 0.066 m up on a body 1.7 m
    /// tall (the leg ends at the ankle, the foot kept flat below it).
    pub const PERSON: Leg = Leg { hip: 0.859 / 1.7, thigh: 0.450 / 1.7, shin: 0.409 / 1.7, tilt: 0.0, knee: true };

    /// A rig's leg from its hip and knee pivots (metres, feet at y = 0, facing -z) on a body
    /// `height` metres tall. The knee says which way the straight leg leans and where it bends.
    pub fn from_pivots(hip: [f32; 3], knee: Option<[f32; 3]>, height: f32) -> Leg {
        Leg::from_pivots_with_ankle(hip, knee, None, height)
    }

    /// The same, the leg ending at its `ankle` pivot (if it has one) rather than on the ground: a
    /// foot below the ankle is kept flat (`pose`), so the leg reaches only to the ankle.
    pub fn from_pivots_with_ankle(hip: [f32; 3], knee: Option<[f32; 3]>, ankle: Option<[f32; 3]>, height: f32) -> Leg {
        let h = height.most(1e-4);
        let floor = ankle.map_or(0.0, |a| a[1].clamp(0.0, 0.5 * hip[1].most(0.0)));
        let up = ((hip[1] - floor) / h).most(SHORTEST_LEG);
        // From the hip to the knee: down, and forward (the body faces -z).
        let (down, fwd) = knee.map_or((0.0, 0.0), |k| ((hip[1] - k[1]) / h, (hip[2] - k[2]) / h));
        let to_knee = (down * down + fwd * fwd).sqrt();
        let tilt = if to_knee > 1e-4 { math::atan2(fwd, down).clamp(-MOST_TILT, MOST_TILT) } else { 0.0 };
        let length = up / math::cos(tilt);
        let thigh = if knee.is_some() { to_knee.clamp(0.1 * length, 0.9 * length) } else { 0.5 * length };
        Leg { hip: up, thigh, shin: length - thigh, tilt, knee: knee.is_some() }
    }

    /// The straight leg's length.
    pub fn length(&self) -> f32 {
        self.thigh + self.shin
    }

    /// Where the foot rests, forward of the hip.
    pub fn rest(&self) -> f32 {
        self.hip * math::sin(self.tilt) / math::cos(self.tilt)
    }
}

/// What the legs do at one moment: each leg's hip and knee turns from rest (about x), and how far
/// the body sinks to let them reach (heights, never above 0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Walk {
    pub hip: [f32; MOST_LEGS],
    pub knee: [f32; MOST_LEGS],
    pub dip: f32,
}

/// Where the end of leg `leg` is at `phase` of `stride` (forward of the hip, and above the ground,
/// in heights), `moving` from 0 to 1, and how much shorter than straight it is held there.
///
/// A planted foot keeps pace with the ground (`foot`), landing `FRONT` of the way forward of the
/// hip; as it pushes off it rolls over its ball, its ankle raised and carried forward
/// (`rocker`). A swinging foot is drawn up at the heel early, low again as it comes through,
/// and eased from where it left to where it lands.
pub fn step(leg: &Leg, phase: f32, stride: Stride, moving: f32) -> (f32, f32, f32) {
    let m = moving.clamp(0.0, 1.0);
    let r = stride.running;
    let reach = stride.reach * m;
    let (planted, u) = stance(phase, stride.duty);
    let (roll, toe) = foot_roll(planted, u, m, stride);
    let (mut lift, ahead) = rocker(leg, roll, toe);
    let (last_roll, last_toe) = foot_roll(true, 1.0, m, stride);
    let (_, ahead_end) = rocker(leg, last_roll, last_toe);
    let soft = SOFT + 0.005 * r;
    let front = (FRONT + 0.037 * (1.0 - r)) * (2.0 * reach - ahead_end) + stride.shift * m;
    let rest = leg.rest() * (1.0 - m);
    if planted {
        let load = math::sin(PI * u);
        let soft = (soft + GIVE * r * load * load) * m;
        (rest + front - 2.0 * reach * u + ahead, lift, soft)
    } else {
        // Match ground speed at both ends of swing. The heel still travels back just
        // after toe-off, and the foot is already coming back under us when it lands.
        let v = 1.0 - u;
        let tangent = stride.cycle * m * (1.0 - stride.duty);
        let tenth = |x: f32| {
            let x2 = x * x;
            let x4 = x2 * x2;
            x4 * x4 * x2
        };
        let landing = tenth(u);
        let back = tangent * (u * tenth(v) - v * landing * (r + (1.0 - r) * landing));
        let fwd = front - 2.0 * reach * (1.0 - smooth(u)) - back + ahead;
        // Once clear, ease to the next heel strike. Otherwise changing the pivot
        // from ball to heel in midair puts a kink in the knee's recovery.
        let (heel, _) = foot_roll(true, 0.0, m, stride);
        lift += (rocker(leg, heel, 0.0).0 - lift) * smooth((u - 0.35) / 0.30) * (1.0 - r);
        let clear = CLEAR * (0.62 + 1.88 * r) * leg.hip * m;
        let bump = u * u * v * v * (24.0 * v + 4.0);
        (rest + fwd, lift + clear * bump, soft * m)
    }
}

/// The first `MOST_LEGS` of `legs` at `phase` of `stride`, `moving` from 0 (standing, as at rest)
/// to 1 (at walking pace or faster). The hips yield with each step and sink enough for both legs,
/// so every planted foot is on the ground (its heel as far up as it has risen). A leg without a
/// knee swings stiff.
pub fn walk(legs: &[Leg], phase: f32, stride: Stride, moving: f32) -> Walk {
    walk_on(legs, phase, stride, moving, [0.0; MOST_LEGS], 0.0)
}

/// As `walk`, with each foot's ground height relative to the body, in body heights.
pub(crate) fn walk_on(legs: &[Leg], phase: f32, stride: Stride, moving: f32, ground: [f32; MOST_LEGS], floor: f32) -> Walk {
    let legs = &legs[..legs.len().min(MOST_LEGS)];
    let mut out = Walk::default();
    if legs.len() == 2 {
        // Lowest during weight acceptance when walking, at mid-stance when running.
        // Settle into the step before the reach constraint would force a sudden dip.
        let r = stride.running;
        let low = math::cos(2.0 * (phase - PI * (0.022 + 0.298 * r)));
        let depth = 0.022 + 0.037 * r + (0.015 + 0.007 * r) * low;
        out.dip = floor.least(0.0) - legs[0].hip.least(legs[1].hip) * depth * moving.clamp(0.0, 1.0);
    }
    let mut feet = [(0.0_f32, 0.0_f32); MOST_LEGS];
    for (i, leg) in legs.iter().enumerate() {
        let (fwd, lift, soft) = step(leg, phase + limb_offset(i, legs.len(), stride.running), stride, moving);
        let most = 0.95 * leg.length();
        let fwd = fwd.clamp(-most, most);
        let lift = lift + ground[i];
        feet[i] = (fwd, lift);
        let length = leg.length() * (1.0 - soft);
        let limit = (length * length - fwd * fwd).most(0.0).sqrt() + lift - leg.hip;
        // Round the minimum from below. Weight transfers gradually between legs
        // without ever asking either knee to straighten past its limit.
        let width = (0.016 + 0.039 * stride.running) * leg.hip * moving.clamp(0.0, 1.0);
        let overlap = (width - (out.dip - limit).abs()).most(0.0);
        out.dip = out.dip.least(limit) - 0.25 * overlap * overlap / width.most(1e-6);
    }
    for (i, leg) in legs.iter().enumerate() {
        let (fwd, lift) = feet[i];
        let down = leg.hip + out.dip - lift;
        let (hip, knee) = if leg.knee { leg_ik(fwd, down, leg.thigh, leg.shin) } else { (math::atan2(fwd, down), 0.0) };
        out.hip[i] = hip - leg.tilt;
        out.knee[i] = knee;
    }
    out
}
