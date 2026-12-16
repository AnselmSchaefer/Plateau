//! The gait's laws: a leg's inverse kinematics reaches the foot it is asked for, a stance foot
//! covers exactly the ground the body does (so it does not slide, however slowly the body goes),
//! no stride asks a leg to reach past its length, arms swing in step with the feet, and a body
//! standing still stands as its rig was built.

use plateau_engine::gait::{Leg, PERSON_LEG, SHORTEST_STEP, foot, leg_foot, leg_ik, limb_offset, step, stride, swing, travel, walk};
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

/// The built-in person, the badger's leaning legs (front forward, back backward), and a stub.
fn rigs() -> Vec<Vec<Leg>> {
    let badger = |x: f32, hip_z: f32, knee_z: f32| Leg::from_pivots([x, 0.13, hip_z], Some([x, 0.075, knee_z]), 0.4);
    let stub = Leg::from_pivots([0.1, 0.2, 0.0], Some([0.1, 0.1, 0.0]), 1.7);
    vec![
        vec![Leg::PERSON; 2],
        vec![badger(-0.09, -0.13, -0.1416), badger(0.09, -0.13, -0.1416), badger(-0.09, 0.15, 0.1616), badger(0.09, 0.15, 0.1616)],
        vec![stub; 2],
    ]
}

fn shortest(legs: &[Leg]) -> f32 {
    legs.iter().map(|l| l.hip).fold(f32::MAX, f32::min)
}

/// Where each foot of `legs` is as `walk` turns them: forward of its hip, and above the ground.
fn feet(legs: &[Leg], phase: f32, running: f32, moving: f32) -> Vec<(f32, f32)> {
    let w = walk(legs, phase, stride(shortest(legs), running), moving);
    legs.iter()
        .enumerate()
        .map(|(i, l)| {
            let (fwd, down) = leg_foot(w.hip[i] + l.tilt, w.knee[i], l.thigh, l.shin);
            (fwd, l.hip + w.dip - down)
        })
        .collect()
}

#[test]
fn standing_still_is_the_rig_at_rest() {
    for legs in rigs() {
        for k in 0..20 {
            let w = walk(&legs, TAU * k as f32 / 20.0, stride(shortest(&legs), 0.0), 0.0);
            assert!(w.dip.abs() < 1e-4, "a standing body does not sink: {}", w.dip);
            for i in 0..legs.len() {
                assert!(w.hip[i].abs() < 3e-3 && w.knee[i].abs() < 3e-3, "leg {i} should rest: {} {}", w.hip[i], w.knee[i]);
            }
        }
    }
}

#[test]
fn planted_feet_stay_on_the_ground_and_no_foot_goes_below_it() {
    for legs in rigs() {
        for &running in &[0.0_f32, 0.5, 1.0] {
            let st = stride(shortest(&legs), running);
            for &moving in &[SHORTEST_STEP, 0.5, 1.0] {
                for k in 0..200 {
                    let phase = TAU * k as f32 / 200.0;
                    for (i, &(_, height)) in feet(&legs, phase, running, moving).iter().enumerate() {
                        let planted = (phase + limb_offset(i, legs.len(), running)).rem_euclid(TAU) / TAU < st.duty;
                        // A planted foot's ankle is as far up as its heel has risen, pushing off.
                        let (_, rise, _) = step(&legs[i], phase + limb_offset(i, legs.len(), running), st, moving);
                        assert!(height > -2e-3, "foot {i} below the ground at {phase}: {height}");
                        assert!(!planted || (height - rise).abs() < 2e-3, "planted foot {i} off the ground at {phase}: {height} (its heel up {rise})");
                    }
                }
            }
        }
    }
}

#[test]
fn a_planted_foot_keeps_pace_with_the_ground_at_every_speed() {
    for legs in rigs() {
        for &running in &[0.0_f32, 1.0] {
            let st = stride(shortest(&legs), running);
            for &moving in &[SHORTEST_STEP, 0.5, 1.0] {
                for i in 0..legs.len() {
                    // Early in leg i's stance; the body then goes a little way on.
                    let phase = 0.2 * st.duty * TAU - limb_offset(i, legs.len(), running);
                    let gone = 0.05 * travel(st, moving);
                    let turned = TAU * gone / travel(st, moving);
                    let before = feet(&legs, phase, running, moving)[i].0;
                    let after = feet(&legs, phase + turned, running, moving)[i].0;
                    // Forward of the body it falls back by exactly what the body went.
                    assert!((before - after - gone).abs() < 2e-3, "leg {i} slid {} (moving {moving})", before - after - gone);
                }
            }
        }
    }
}

#[test]
fn arms_swing_in_step_with_the_feet() {
    for &running in &[0.0_f32, 1.0] {
        let st = stride(PERSON_LEG, running);
        let mut last = swing(0.0, st.duty);
        for k in 0..=1000 {
            let p = TAU * k as f32 / 1000.0;
            let s = swing(p, st.duty);
            assert!((s - last).abs() < 0.02, "the swing jumps at {p}");
            last = s;
        }
        // Foremost, under the hip, and rearmost as the foot is.
        for (p, want) in [(0.0, 1.0), (0.5 * st.duty, 0.0), (st.duty, -1.0), (0.5 * (1.0 + st.duty), 0.0)] {
            let s = swing(p * TAU, st.duty);
            let (f, _) = foot(p * TAU, st.duty, st.reach, 0.1);
            assert!((s - want).abs() < 1e-2 && (f / st.reach - want).abs() < 1e-2, "at {p}: swing {s}, foot {f}");
        }
    }
}

#[test]
fn a_degenerate_rig_still_moves_with_finite_turns() {
    let rigs = [
        // Hip and knee on one point, on the ground; the knee below the ground; the knee above the hip.
        Leg::from_pivots([0.0, 0.0, 0.0], Some([0.0, 0.0, 0.0]), 1.0),
        Leg::from_pivots([0.0, 0.5, 0.0], Some([0.0, -0.1, 0.0]), 1.0),
        Leg::from_pivots([0.0, 0.2, 0.0], Some([0.0, 0.9, 0.4]), 1.0),
        // No knee at all.
        Leg::from_pivots([0.0, 0.5, 0.0], None, 1.0),
    ];
    for leg in rigs {
        assert!(leg.thigh > 0.0 && leg.shin > 0.0, "{leg:?}");
        let st = stride(leg.hip, 0.0);
        assert!(travel(st, 0.0) > 0.0);
        for k in 0..50 {
            for moving in [0.0, 0.3, 1.0] {
                let w = walk(&[leg; 2], TAU * k as f32 / 50.0, st, moving);
                assert!(w.dip.is_finite() && w.dip <= 0.0);
                assert!(w.hip.iter().chain(&w.knee).all(|a| a.is_finite()), "{leg:?} {w:?}");
            }
        }
    }
}

/// The engine's pose (`plateau_engine::pose`): a planted foot lies flat on the ground in the middle
/// of its stance (its ankle undoes the hip's and knee's turns), a quadruped walks one foot after
/// another and trots in diagonal pairs, and every turn of every pose is finite.
mod pose {
    use plateau_engine::gait::{Leg, limb_offset, stance, stride};
    use plateau_engine::pose::{Build, Motion, pose};
    use std::f32::consts::{PI, TAU};

    #[test]
    fn a_planted_foot_lies_flat_in_the_middle_of_its_stance() {
        let build = Build::person();
        for &running in &[0.0f32, 1.0] {
            let st = stride(Leg::PERSON.hip, running);
            for k in 0..64 {
                let phase = TAU * k as f32 / 64.0;
                let p = pose(&build, &Motion::going(phase, running));
                for i in 0..2 {
                    let (planted, u) = stance(phase + limb_offset(i, 2, running), st.duty);
                    if planted && (0.25..0.55).contains(&u) {
                        let tilt = p.hip[i] + p.knee[i] + p.ankle[i];
                        assert!(tilt.abs() < 1e-3, "foot {i} tilted {tilt} at {phase} (running {running})");
                    }
                }
            }
        }
    }

    #[test]
    fn a_quadruped_walks_one_foot_at_a_time_and_trots_in_pairs() {
        let walk: Vec<f32> = (0..4).map(|i| limb_offset(i, 4, 0.0) / TAU).collect();
        let mut sorted = walk.clone();
        sorted.sort_by(f32::total_cmp);
        for w in sorted.windows(2) {
            assert!((w[1] - w[0] - 0.25).abs() < 1e-5, "a walk is four beats: {walk:?}");
        }
        let trot: Vec<f32> = (0..4).map(|i| limb_offset(i, 4, 1.0)).collect();
        assert!((trot[0] - trot[3]).abs() < 1e-5 && (trot[1] - trot[2]).abs() < 1e-5 && (trot[0] - trot[1]).abs() > PI - 1e-4, "{trot:?}");
    }

    #[test]
    fn every_pose_is_finite() {
        let quad = Build { legs: vec![Leg::from_pivots([0.07, 0.17, -0.11], Some([0.07, 0.095, -0.11]), 0.4); 4], arms: 0, seat_drop: 0.2 };
        let legless = Build { legs: Vec::new(), arms: 2, seat_drop: 0.0 };
        for build in [Build::person(), quad, legless] {
            for k in 0..32 {
                let phase = TAU * k as f32 / 32.0;
                for m in [
                    Motion::going(phase, 0.0),
                    Motion::going(phase, 1.0),
                    Motion { phase, air: 1.0, up: true, ..Motion::default() },
                    Motion { phase, sitting: 1.0, ..Motion::default() },
                ] {
                    let p = pose(&build, &m);
                    let all = [p.lift].into_iter().chain(p.body).chain(p.chest).chain(p.neck).chain(p.hip).chain(p.knee).chain(p.ankle).chain(p.elbow).chain(p.tail);
                    assert!(all.into_iter().all(f32::is_finite));
                }
            }
        }
    }
}
