//! The gait's laws: a leg's inverse kinematics reaches the foot it is asked for, a stance foot
//! covers exactly the ground the body does (so it does not slide), and no stride asks a leg to
//! reach past its length.

use plateau_engine::gait::{foot, leg_foot, leg_ik, stride, PERSON_LEG};
use std::f32::consts::TAU;

#[test]
fn leg_ik_reaches_every_foot_within_its_length() {
    let (thigh, shin) = (0.27, 0.26);
    let mut worst: f32 = 0.0;
    for i in -20..=20 {
        for j in 0..=20 {
            let fwd = i as f32 * 0.01;
            let down = 0.1 + j as f32 * 0.01;
            if (fwd * fwd + down * down).sqrt() > (thigh + shin) * 0.99 {
                continue;
            }
            let (hip, knee) = leg_ik(fwd, down, thigh, shin);
            let (f, d) = leg_foot(hip, knee, thigh, shin);
            worst = worst.max((f - fwd).abs()).max((d - down).abs());
            assert!(hip.is_finite() && knee.is_finite());
        }
    }
    assert!(worst < 1e-3, "IK missed a reachable foot by {worst}");
}

#[test]
fn a_straight_leg_is_straight_and_an_unreachable_foot_is_reached_as_far_as_possible() {
    let (hip, knee) = leg_ik(0.0, 0.53, 0.27, 0.26);
    assert!(hip.abs() < 1e-3 && knee.abs() < 2e-2, "standing leg should be near straight: {hip} {knee}");
    let (hip, knee) = leg_ik(2.0, 0.0, 0.1, 0.1);
    assert!(hip.is_finite() && knee.is_finite());
    let (f, d) = leg_foot(hip, knee, 0.1, 0.1);
    assert!((f * f + d * d).sqrt() <= 0.2 + 1e-3, "reach must not exceed the leg");
}

#[test]
fn a_stance_foot_covers_exactly_the_ground_the_body_does() {
    for &leg in &[0.2_f32, 0.325, PERSON_LEG, 0.6] {
        for &r in &[0.0_f32, 0.5, 1.0] {
            let s = stride(leg, r);
            // Over one stride the body moves `cycle` heights, and the foot sweeps `2 * reach` in
            // its stance (`duty` of the stride), so the foot's slope in the body frame is -cycle.
            assert!((s.duty * s.cycle - 2.0 * s.reach).abs() < 1e-6);
            assert!(s.reach < leg, "a stance foot must stay within the leg (leg {leg}, run {r})");
            let d = 1e-3;
            let (f0, _) = foot(0.2 * TAU, s.duty, s.reach, 0.1);
            let (f1, _) = foot(0.2 * TAU + d * TAU, s.duty, s.reach, 0.1);
            let slope = (f1 - f0) / (d * s.cycle);
            assert!((slope + 1.0).abs() < 1e-2, "stance should slide back at the body's pace: slope {slope}");
        }
    }
}

#[test]
fn the_foot_lifts_only_in_the_air_and_comes_round_back_to_its_start() {
    let s = stride(PERSON_LEG, 0.0);
    let clear = 0.1;
    for k in 0..100 {
        let p = TAU * k as f32 / 100.0;
        let (f, lift) = foot(p, s.duty, s.reach, clear);
        assert!(f.abs() <= s.reach + 1e-6);
        assert!(lift >= 0.0 && lift <= clear + 1e-6);
        if p / TAU < s.duty {
            assert!(lift == 0.0, "the foot is on the ground during its stance");
        }
    }
    let (start, _) = foot(0.0, s.duty, s.reach, clear);
    let (end, lift_end) = foot(TAU - 1e-4, s.duty, s.reach, clear);
    assert!((start - end).abs() < 1e-2 && lift_end < 1e-2, "the stride closes on itself");
}

#[test]
fn running_strides_are_longer_and_spend_less_time_on_the_ground() {
    let walk = stride(PERSON_LEG, 0.0);
    let run = stride(PERSON_LEG, 1.0);
    assert!(run.cycle > walk.cycle && run.duty < walk.duty);
    // A short-legged body takes a shorter stride than a person at the same running fraction.
    assert!(stride(0.325, 0.0).cycle < walk.cycle);
}

/// The walk as the renderer drives it: two legs (or four in diagonal pairs), the hip at the height
/// the farthest-reaching leg allows, and each foot's stride. Every stance foot must land on the
/// ground, and every leg must be able to reach its foot.
#[test]
fn planted_feet_reach_the_ground_at_every_moment_of_a_walk_and_a_run() {
    for &(thigh, shin) in &[(0.27_f32, 0.26_f32), (0.13, 0.12), (0.2, 0.2)] {
        let leg = thigh + shin;
        for &r in &[0.0_f32, 1.0] {
            let st = stride(leg, r);
            let clear = 0.2 * leg;
            let offs = [0.0, std::f32::consts::PI];
            for k in 0..200 {
                let phase = TAU * k as f32 / 200.0;
                let feet: Vec<(f32, f32)> = offs.iter().map(|o| foot(phase + o, st.duty, st.reach, clear)).collect();
                let hip_h = feet.iter().fold(leg, |h, &(f, _)| h.min((leg * leg - f * f).max(0.0).sqrt()));
                for (&(fwd, lift), _) in feet.iter().zip(offs.iter()) {
                    let (hip, knee) = leg_ik(fwd, hip_h - lift, thigh, shin);
                    let (f, d) = leg_foot(hip, knee, thigh, shin);
                    assert!((f - fwd).abs() < 2e-3, "foot forward {f} vs {fwd} at phase {phase}");
                    assert!((hip_h - d - lift).abs() < 2e-3, "foot height off at phase {phase}");
                    if lift == 0.0 {
                        assert!((hip_h - d).abs() < 2e-3, "planted foot {d} should be {hip_h} below the hip");
                    }
                }
            }
        }
    }
}
