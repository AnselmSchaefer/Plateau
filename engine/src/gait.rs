//! How a walking or running body's legs move, so its feet land and leave the ground where they
//! should (a stance foot stays put on the ground while the body passes over it, and no leg is
//! asked to reach further than it can). Lengths are in the body's own heights, as everywhere in
//! `body`: a leg is `thigh + shin` tall from hip to ground.
//!
//! The renderer's legs turn about x only, so a leg lies in the sagittal plane and two-bone inverse
//! kinematics (`leg_ik`) gives the hip and knee turns that put the foot where the stride says.
//! Walking and running are one stride (`stride`) with a foot path (`foot`) through it.

use std::f32::consts::PI;

use crate::math;

/// The angle whose cosine is `c` (0 to PI), from the engine's own `atan2`.
fn acos(c: f32) -> f32 {
    math::atan2((1.0 - c * c).max(0.0).sqrt(), c)
}

/// The leg length (hip height, in heights) of a person, the reference a stride is scaled from.
pub const PERSON_LEG: f32 = 0.53;

/// A stride: how far one full stride carries the body, and how the feet share it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stride {
    /// Heights the body travels in one full stride (two steps, a left and a right).
    pub cycle: f32,
    /// The share of the stride a foot spends on the ground (its stance).
    pub duty: f32,
    /// How far a stance foot sweeps from under the hip, forward or back (heights).
    pub reach: f32,
}

/// A stride for a body whose legs are `leg` heights tall, `running` from 0 (walking) to 1 (running).
/// Stride length grows with leg length (short legs take shorter strides, so a badger trots where a
/// person strides), and a running foot is on the ground for less of each stride.
pub fn stride(leg: f32, running: f32) -> Stride {
    let r = running.clamp(0.0, 1.0);
    let cycle = (0.9 + 0.8 * r) * (leg / PERSON_LEG);
    let duty = 0.55 - 0.2 * r;
    // The stance foot covers exactly what the body covers while it is on the ground, so it does
    // not slide: duty * cycle = 2 * reach.
    let reach = 0.5 * duty * cycle;
    Stride { cycle, duty, reach }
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

/// Two-bone leg inverse kinematics in the sagittal plane. `fwd` is the foot's forward offset from
/// the hip (forward positive) and `down` how far below the hip it is; `thigh` and `shin` are the
/// bone lengths. Returns the hip turn (about x, forward positive) and the knee turn (about x, relative
/// to the thigh; negative bends the shin back). A foot out of reach is reached as far as the leg
/// allows.
pub fn leg_ik(fwd: f32, down: f32, thigh: f32, shin: f32) -> (f32, f32) {
    let d2 = fwd * fwd + down * down;
    let d = d2.sqrt().clamp(1e-5, (thigh + shin).max(1e-5));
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
