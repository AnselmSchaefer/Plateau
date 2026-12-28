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
        let quad = Build { legs: vec![Leg::from_pivots([0.07, 0.17, -0.11], Some([0.07, 0.095, -0.11]), 0.4); 4], arms: 0, seat_drop: 0.2, arm: None };
        let legless = Build { legs: Vec::new(), arms: 2, seat_drop: 0.0, arm: None };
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

#[test]
fn the_heel_and_toe_match_ground_velocity_on_both_sides_of_contact() {
    use plateau_engine::gait::{foot_roll, stance};
    let leg = Leg::PERSON;
    for r in [0.0, 0.5, 1.0] {
        let st = stride(leg.hip, r);
        for at in [0.0, st.duty] {
            // Track the point touching the floor. At push-off the ankle itself
            // keeps moving up and forward as the shoe turns about the toe.
            let contact = |t: f32| {
                let (f, y, _) = step(&leg, TAU * t, st, 1.0);
                let (planted, u) = stance(TAU * t, st.duty);
                let (pitch, toe) = foot_roll(planted, u, 1.0, st);
                let (pivot, tip) = if at == 0.0 { (-0.065, 0.0) } else { (0.145, 0.09) };
                let forward = pivot * pitch.cos() + 0.09 * pitch.sin() + tip * toe.cos();
                let up = pivot * pitch.sin() + 0.09 * (1.0 - pitch.cos()) + tip * toe.sin();
                (f + leg.hip * forward, y + leg.hip * up)
            };
            let (f, y) = contact(at);
            assert!(y.abs() < 1e-5);
            for d in [0.0001, -0.0001] {
                let (next, up) = contact(at + d);
                assert!(((next - f) / d + st.cycle).abs() < 0.025, "horizontal snap at {at}, run {r}");
                assert!(((up - y) / d).abs() < 0.025, "vertical snap at {at}, run {r}");
            }
        }
    }
}

#[test]
fn the_walking_knee_yields_once_then_bends_through_push_off() {
    let legs = [Leg::PERSON; 2];
    let st = stride(legs[0].hip, 0.0);
    for i in 0..2 {
        let flex = |k: usize| {
            let phase = TAU * (k as f32 / 200.0 + 0.5 * i as f32);
            -walk(&legs, phase, st, 1.0).knee[i].to_degrees()
        };
        // A little give at heel strike, then a soft knee as the hip passes over it.
        assert!((5.0..16.0).contains(&flex(0)));
        assert!((15.0..24.0).contains(&flex(18)));
        assert!((6.0..15.0).contains(&flex(70)));
        for k in 21..68 {
            assert!(flex(k + 1) <= flex(k) + 0.05, "second dip at {k}");
        }
        // The trailing knee used to straighten again just before lift-off.
        for k in 90..138 {
            assert!(flex(k + 1) >= flex(k) - 0.05, "knee reversed at {k}");
        }
    }
}

mod terrain {
    use plateau_engine::body::Body;
    use plateau_engine::gait::{Leg, leg_foot};
    use plateau_engine::pose::{Build, Motion, pose};
    use plateau_engine::{Answer, Description, Material, Region, Result};
    use std::f32::consts::{FRAC_PI_2, TAU};

    struct Hill {
        grade: f32,
        cross: f32,
    }

    impl Region for Hill {
        fn describe(&mut self) -> Result<Description> {
            unreachable!()
        }

        fn sample(&mut self, points: &[[f32; 3]], _: f32, out: &mut Vec<Answer>) -> Result<()> {
            let length = (1.0 + self.grade * self.grade + self.cross * self.cross).sqrt();
            out.clear();
            out.extend(points.iter().map(|&[x, y, z]| Answer::new((y + z * self.grade - x * self.cross) / length, Material::Stone)));
            Ok(())
        }
    }

    #[test]
    fn each_leg_reaches_its_own_ground_at_every_size_and_heading() {
        let build = Build::person();
        for h in [1.7, 0.017] {
            let mut hill = Hill { grade: 0.3, cross: 0.2 };
            let b = Body::standing(&mut hill, [0.0, h as f64, 0.0], h).unwrap();
            for (yaw, grade, cross) in [(0.0, 0.3, 0.2), (FRAC_PI_2, -0.2, 0.3)] {
                // Stopped with one foot halfway through what was a swing.
                let mut m = Motion { phase: TAU * 0.8, ..Motion::default() };
                for _ in 0..30 {
                    m.follow_ground(&mut hill, &b, yaw, 1.0 / 60.0);
                }
                let p = pose(&build, &m);
                let leg = Leg::PERSON;
                for (i, x) in [(0, -0.075), (1, 0.075)] {
                    let (_, drop) = leg_foot(p.hip[i], p.knee[i], leg.thigh, leg.shin);
                    let height = b.feet[1] as f32 / h + leg.hip + p.lift - drop;
                    assert!((height - cross * x).abs() < 0.003);
                    assert!(((p.hip[i] + p.knee[i] + p.ankle[i]).tan() - grade).abs() < 0.025);
                    assert!((p.bank[i].tan() - cross).abs() < 0.04);
                }
                assert!(p.chest[0] * grade < 0.0 && p.chest[1] * cross < 0.0);
            }
        }
    }

    #[test]
    fn one_shoe_can_stand_a_step_below_the_other_without_tilting() {
        struct Step;
        impl Region for Step {
            fn describe(&mut self) -> Result<Description> {
                unreachable!()
            }

            fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
                out.clear();
                out.extend(points.iter().map(|&[x, y, _]| {
                    let floor = if x < 0.0 { -0.08 * size } else { 0.0 };
                    Answer::new(y - floor, Material::Stone)
                }));
                Ok(())
            }
        }

        let b = Body::of_size(1.7);
        let mut m = Motion::default();
        for _ in 0..30 {
            m.follow_ground(&mut Step, &b, 0.0, 1.0 / 60.0);
        }
        let p = pose(&Build::person(), &m);
        let leg = Leg::PERSON;
        for (i, floor) in [(0, -0.08), (1, 0.0)] {
            let (_, drop) = leg_foot(p.hip[i], p.knee[i], leg.thigh, leg.shin);
            assert!((leg.hip + p.lift - drop - floor).abs() < 0.002);
            assert!((p.hip[i] + p.knee[i] + p.ankle[i]).abs() < 0.001);
        }
        assert!(p.knee[1] < p.knee[0]);
    }

    #[test]
    fn the_hips_do_not_plunge_as_a_foot_passes_on_a_grade() {
        let build = Build::person();
        for grade in [-0.35_f32, 0.0, 0.35] {
            let mut hill = Hill { grade, cross: 0.0 };
            let mut b = Body::of_size(1.7);
            b.feet[1] = (0.09 * b.size * grade.abs()) as f64;
            for r in [0.0, 1.0] {
                let mut m = Motion::going(0.0, r);
                let mut low = f32::INFINITY;
                let mut high = f32::NEG_INFINITY;
                for k in -30..100 {
                    m.phase = TAU * k as f32 / 100.0;
                    m.follow_ground(&mut hill, &b, 0.0, 0.01);
                    if k >= 0 {
                        let lift = pose(&build, &m).lift;
                        low = low.min(lift);
                        high = high.max(lift);
                    }
                }
                assert!(high - low < 0.045, "grade {grade}, running {r}: {low}..{high}");
            }
        }
    }
}

#[test]
fn hands_follow_through_and_release_the_swing_for_a_handle() {
    use plateau_engine::pose::{Build, Motion, pose};
    let build = Build::person();
    for r in [0.0, 1.0] {
        let mut m = Motion::going(0.12, r);
        let back = pose(&build, &m);
        m.phase += TAU * 0.25;
        let passing = pose(&build, &m);
        m.phase += TAU * 0.25;
        let front = pose(&build, &m);
        assert!(back.shoulder[0][0] < passing.shoulder[0][0] && passing.shoulder[0][0] < front.shoulder[0][0]);
        assert!(front.elbow[0] > back.elbow[0] + 0.15);
        assert!(passing.wrist[0] < front.wrist[0].min(back.wrist[0]));
        assert!(front.inward[0] < 0.0 && front.inward[1] > 0.0);
        m.holding = 1.0;
        let held = pose(&build, &m);
        assert_eq!((held.wrist[0], held.inward[0], held.curl), (0.0, 0.0, 0.0));
    }
}

#[test]
fn the_person_narrows_their_steps_without_changing_their_standing_pose() {
    use plateau_engine::pose::{Build, Motion, pose};
    let build = Build::person();
    let leg = Leg::PERSON;
    for k in 0..100 {
        let phase = TAU * k as f32 / 100.0;
        for m in [
            Motion { phase, ..Motion::default() },
            Motion { air: 1.0, ..Motion::going(phase, 1.0) },
            Motion { sitting: 1.0, ..Motion::going(phase, 0.0) },
        ] {
            assert_eq!(m.person_leg_roll(&pose(&build, &m)), [0.0; 2]);
        }
        for (r, half_width) in [(0.0, 0.034), (1.0, 0.023)] {
            let m = Motion::going(phase, r);
            let p = pose(&build, &m);
            for (i, roll) in m.person_leg_roll(&p).into_iter().enumerate() {
                let (_, down) = leg_foot(p.hip[i], p.knee[i], leg.thigh, leg.shin);
                let side = if i == 0 { -1.0 } else { 1.0 };
                let width = 0.075 + side * down * roll.sin();
                assert!(width >= half_width - 0.001 && width < 0.06);
                let st = stride(leg.hip, r);
                if plateau_engine::gait::stance(phase + limb_offset(i, 2, r), st.duty).0 {
                    assert!((width - half_width).abs() < 0.001);
                }
            }
        }
    }
}
