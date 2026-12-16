//! How a walking or running body's legs move, so its feet land and leave the ground where they
//! should (a stance foot stays put on the ground while the body passes over it, and no leg is
//! asked to reach further than it can). Lengths are in the body's own heights, as everywhere in
//! `body`.
//!
//! The renderer's legs turn about x only, so a leg lies in the sagittal plane and two-bone inverse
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
const CLEAR: f32 = 0.14;
/// Where a foot turns over as it pushes off, from its ankle, as shares of the hip's height: the
/// ball of the foot forward of the ankle, and the ankle above the ground (a person's 0.13 m and
/// 0.075 m on a hip 0.83 m up).
const BALL: f32 = 0.157;
const ANKLE: f32 = 0.09;
/// Of where a stance foot goes under the body, the share forward of the hip: a foot lands nearer
/// under the body than it leaves behind it, pushing off.
const FRONT: f32 = 0.4;
/// How much shorter than straight a stance leg is held (a share of its length), so it is never
/// locked: a little walking, and much more in the middle of a running stance, where it gives.
const SOFT: f32 = 0.008;
const GIVE: f32 = 0.05;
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
}

/// A stride for a body whose legs are `leg` heights tall, `running` from 0 (walking) to 1 (running).
/// Stride length grows with leg length (short legs take shorter strides, so a badger trots where a
/// person strides), and a running foot is on the ground for less of each stride.
pub fn stride(leg: f32, running: f32) -> Stride {
    let r = running.clamp(0.0, 1.0);
    let cycle = (0.82 + 0.88 * r) * (leg.most(SHORTEST_LEG) / PERSON_LEG);
    let duty = 0.6 - 0.27 * r;
    // The stance foot covers exactly what the body covers while it is on the ground, so it does
    // not slide: duty * cycle = 2 * reach.
    let reach = 0.5 * duty * cycle;
    Stride { cycle, duty, reach, running: r }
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

/// How a foot rolls as it goes through its stride (radians, toes up positive), `moving` as it walks:
/// it lands on its heel, toes up, lies flat through the middle of its stance, rolls over the ball
/// of the foot as it pushes off (its heel rising), and swings through with its toes coming up again
/// to land.
pub fn foot_roll(planted: bool, u: f32, moving: f32, running: f32) -> f32 {
    let heel = (0.25 - 0.1 * running) * moving;
    let toes = (0.85 + 0.25 * running) * moving;
    if planted {
        heel * (1.0 - u / 0.2).most(0.0) - toes * smooth((u - 0.55) / 0.45)
    } else {
        -toes + (toes + heel) * smooth(u / 0.7)
    }
}

/// How far a planted foot's ankle is raised and carried forward (heights) as it rolls over the ball
/// of the foot, its toes turned down by `toes` radians: the foot stays where it is on the ground
/// and turns about its ball.
pub fn heel_rise(leg: &Leg, toes: f32) -> (f32, f32) {
    let (b, a) = (BALL * leg.hip, ANKLE * leg.hip);
    let (s, c) = (math::sin(toes.most(0.0)), math::cos(toes.most(0.0)));
    (b * s - a * (1.0 - c), b * (1.0 - c) + a * s)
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
    /// The built-in person's legs: hip, knee and ankle 0.91, 0.48 and 0.08 m up on a body 1.7 m
    /// tall (the leg ends at the ankle, the foot kept flat below it).
    pub const PERSON: Leg = Leg { hip: 0.83 / 1.7, thigh: 0.43 / 1.7, shin: 0.40 / 1.7, tilt: 0.0, knee: true };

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
/// (`heel_rise`). A swinging foot is drawn up at the heel early, low again as it comes through,
/// and eased from where it left to where it lands.
pub fn step(leg: &Leg, phase: f32, stride: Stride, moving: f32) -> (f32, f32, f32) {
    let m = moving.clamp(0.0, 1.0);
    let r = stride.running;
    let reach = stride.reach * m;
    let (planted, u) = stance(phase, stride.duty);
    let rise = |u: f32| heel_rise(leg, -foot_roll(true, u, m, r));
    let (lift_end, ahead_end) = rise(1.0);
    let front = FRONT * (2.0 * reach - ahead_end);
    let rest = leg.rest() * (1.0 - m);
    if planted {
        let (ground, _) = foot(phase, stride.duty, reach, 0.0);
        let (lift, ahead) = rise(u);
        let soft = (SOFT + GIVE * r * math::sin(PI * u)) * m;
        (rest + ground - reach + front + ahead, lift, soft)
    } else {
        let rear = front - 2.0 * reach + ahead_end;
        let clear = CLEAR * (1.0 + 1.5 * r) * leg.hip * m;
        // Up early (`6.75 u (1 - u)²` is 1 a third of the way), down to land.
        let bump = 6.75 * u * (1.0 - u) * (1.0 - u);
        let lift = lift_end * (1.0 - smooth(u / 0.5)) + clear * bump;
        (rest + rear + (front - rear) * smooth(u), lift, SOFT * m)
    }
}

/// The first `MOST_LEGS` of `legs` at `phase` of `stride`, `moving` from 0 (standing, as at rest)
/// to 1 (at walking pace or faster). The hip sinks only as far as the farthest-reaching leg needs,
/// so every planted foot is on the ground (its heel as far up as it has risen). A leg without a
/// knee swings stiff.
pub fn walk(legs: &[Leg], phase: f32, stride: Stride, moving: f32) -> Walk {
    let legs = &legs[..legs.len().min(MOST_LEGS)];
    let mut out = Walk::default();
    let mut feet = [(0.0_f32, 0.0_f32); MOST_LEGS];
    for (i, leg) in legs.iter().enumerate() {
        let (fwd, lift, soft) = step(leg, phase + limb_offset(i, legs.len(), stride.running), stride, moving);
        let most = 0.95 * leg.length();
        let fwd = fwd.clamp(-most, most);
        feet[i] = (fwd, lift);
        let length = leg.length() * (1.0 - soft);
        out.dip = out.dip.least((length * length - fwd * fwd).most(0.0).sqrt() + lift - leg.hip);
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
