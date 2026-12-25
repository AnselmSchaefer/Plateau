//! I5: heat, fire and what stops it. What is near a fire is warmed by how near it is, its water goes
//! first, and what burns is used up; water puts it out, and the line of another's land holds it.
mod ground;

use ground::*;
use plateau_engine::edit::Shape;
use plateau_engine::live::{Action, Outcome, World};
use plateau_engine::rules::{Plot, RolePolicy};
use plateau_engine::water::{WaterBasin, WaterBody};
use plateau_engine::{Material, WorldSave};

const ANN: &str = "ann";
const BEA: &str = "bea";
const PERSON: f32 = 1.7;
/// Where the fire is; one log lies a metre east of it, one a metre west, in water if there is any.
const FIRE: [f32; 2] = [30.0, 44.0];

fn wet(mut save: WorldSave) -> WorldSave {
    let center = [FIRE[0] - 1.1, 0.0, FIRE[1]];
    save.water.push(WaterBody {
        id: 1,
        level: 0.45,
        seed_point: center,
        basins: vec![WaterBasin { center, shape: Shape::Box { half: [0.5, 0.6, 1.4], round: 0.0 }, pad: 0.0 }],
        author: None,
    });
    save
}

fn with_logs(save: WorldSave) -> (World, u32, u32, u32) {
    let mut w = open(save);
    let body = stand(&mut w, FIRE[0], FIRE[1] + 3.0, PERSON);
    join(&mut w, ANN, body);
    let y = w.ground_height(FIRE[0], FIRE[1]).unwrap();
    let fire = place(&mut w, ANN, "campfire", [FIRE[0], y, FIRE[1]], 1.0);
    // Along z, side on to the fire.
    let turned = std::f32::consts::FRAC_PI_2;
    let dry = place_with(&mut w, ANN, "log", [FIRE[0] + 1.1, y + 0.02, FIRE[1]], turned, 1.0, vec![]);
    let west = place_with(&mut w, ANN, "log", [FIRE[0] - 1.1, y + 0.02, FIRE[1]], turned, 1.0, vec![]);
    (w, fire, dry, west)
}

/// The clock run until `id` is as `is` says, at most `seconds`: how many it took.
fn until(w: &mut World, seconds: u32, is: impl Fn(&World) -> bool) -> Option<u32> {
    for s in 0..seconds {
        if is(w) {
            return Some(s);
        }
        wait(w, ANN, 60);
    }
    None
}

#[test]
fn a_dry_log_burns_and_a_wet_one_does_not() {
    let (mut w, fire, dry, soaked) = with_logs(wet(garden()));
    let kg = w.weight_of(dry);
    let caught = until(&mut w, 240, |w| w.thing(dry).burning).expect("dry wood a metre from a fire takes fire");
    assert!(caught > 5, "not at once: {caught} s");
    assert!(!w.thing(soaked).burning && w.thing(soaked).hot == 0 && w.damp_of(soaked) == 1000, "{:?}", w.thing(soaked));
    wait(&mut w, ANN, 1200);
    let left = w.weight_of(dry);
    assert!(left < 0.99 * kg && left > 0.0, "it is used up as it burns: {left} of {kg}");
    // Half burnt it is opened again as it is.
    let mut again = reopened(&w);
    let her = w.body_of(ANN).cloned().unwrap();
    join(&mut again, ANN, her);
    assert_eq!(again.thing(dry), w.thing(dry));
    for w in [&mut w, &mut again] {
        wait(w, ANN, 600);
    }
    assert_eq!((again.thing(dry), again.thing(fire)), (w.thing(dry), w.thing(fire)));
    // To the end: it is gone, and nothing brings it back.
    until(&mut w, 2400, |w| w.find(dry).is_none()).expect("it burns up");
    assert!(w.find(soaked).is_some());
    let undone = act(&mut w, ANN, Action::Undo);
    assert!(undone.is_done() && w.find(dry).is_none(), "{undone:?}");
    laws_hold(&mut w);
}

#[test]
fn water_puts_out_what_burns() {
    let (mut w, _, dry, floats) = with_logs(wet(garden()));
    done(&mut w, ANN, Action::Remove { id: floats });
    until(&mut w, 240, |w| w.thing(dry).burning).unwrap();
    let burnt = |w: &World| w.thing(dry).burnt;
    wait(&mut w, ANN, 300);
    let p = w.find(dry).unwrap().pos;
    walk_to(&mut w, ANN, p[0] + 0.8, p[2]);
    done(&mut w, ANN, Action::Grab { id: dry });
    done(&mut w, ANN, Action::Drop { pos: [FIRE[0] - 1.1, 0.3, FIRE[1]], rot: [0.0, std::f32::consts::FRAC_1_SQRT_2, 0.0, std::f32::consts::FRAC_1_SQRT_2] });
    wait(&mut w, ANN, 60);
    let at = burnt(&w);
    assert!(!w.thing(dry).burning && at > 0, "{:?}", w.thing(dry));
    wait(&mut w, ANN, 1200);
    assert_eq!(burnt(&w), at, "out, it burns no further");
    laws_hold(&mut w);
}

#[test]
fn a_torch_kindles_by_hand_and_damp_wood_steams_first() {
    let mut w = open(garden());
    let body = stand(&mut w, FIRE[0], FIRE[1], PERSON);
    let y = body.feet[1] as f32;
    join(&mut w, ANN, body);
    become_as(&mut w, ANN, DIGGER, PERSON);
    let torch = place(&mut w, ANN, "torch", [FIRE[0], y + 0.02, FIRE[1] - 0.4], 1.0);
    let log = place(&mut w, ANN, "log", [FIRE[0], y + 0.05, FIRE[1] - 1.0], 1.0);
    let p = w.find(torch).unwrap().transform().local_to_world_point([0.0, 0.14, 0.0]);
    walk_to(&mut w, ANN, p[0], p[2] + 0.3);
    done(&mut w, ANN, Action::Hold { id: torch, hand: 7, grip: 1 });
    let p = w.find(log).unwrap().pos;
    let mut strokes = 0;
    while !w.thing(log).burning {
        let aim = toward(&w, ANN, [p[0], p[1] + 0.2, p[2]]);
        let said = done(&mut w, ANN, Action::Use { id: torch, stroke: 1, aim });
        strokes += 1;
        assert!(strokes < 200, "{said}");
        wait(&mut w, ANN, 30);
    }
    assert!(strokes > 3, "{strokes}");
    // Stone does not burn.
    let stone = place(&mut w, ANN, "pillar", [p[0] - 1.5, y, p[2]], 0.5);
    let q = w.find(stone).unwrap().pos;
    walk_to(&mut w, ANN, q[0], q[2] + 1.0);
    let aim = toward(&w, ANN, [q[0], q[1] + 0.5, q[2]]);
    assert!(refused(&mut w, ANN, Action::Use { id: torch, stroke: 1, aim }).contains("does not burn"));
}

/// Ann's fire a step from the line of Bea's plot: her own log burns, Bea's across the line does not, until
/// Bea lets her. A world whose rule book says no fire has none.
#[test]
fn fire_stops_at_the_line_of_anothers_land() {
    let mut save = free_for_all(garden());
    save.rules.plots.push(Plot {
        id: 1,
        name: "Bea's".into(),
        lo: [FIRE[0] + 0.5, -2.0, FIRE[1] - 3.0],
        hi: [FIRE[0] + 4.0, 4.0, FIRE[1] + 3.0],
        owners: vec![BEA.into()],
        roles: Default::default(),
        visitor_policy: Some(RolePolicy::tiny_visitor()),
    });
    let mut w = open(save);
    let (ann, bea) = (stand(&mut w, FIRE[0], FIRE[1] + 3.0, PERSON), stand(&mut w, FIRE[0] + 3.0, FIRE[1] + 2.0, PERSON));
    join(&mut w, ANN, ann);
    join(&mut w, BEA, bea);
    let y = w.ground_height(FIRE[0], FIRE[1]).unwrap();
    place(&mut w, ANN, "campfire", [FIRE[0], y, FIRE[1]], 1.0);
    let turned = std::f32::consts::FRAC_PI_2;
    let hers = place_with(&mut w, BEA, "log", [FIRE[0] + 1.1, y + 0.02, FIRE[1]], turned, 1.0, vec![]);
    let own = place_with(&mut w, ANN, "log", [FIRE[0] - 1.1, y + 0.02, FIRE[1]], turned, 1.0, vec![]);
    until(&mut w, 240, |w| w.thing(own).burning).expect("her own burns");
    wait(&mut w, ANN, 1200);
    assert!(w.thing(hers).is_empty(), "{:?}", w.thing(hers));
    w.rules.plots[0].visitor_policy = Some(RolePolicy::full());
    until(&mut w, 240, |w| w.thing(hers).burning).expect("let in, it burns hers too");
    w.rules.fire = Some(0);
    wait(&mut w, ANN, 60);
    assert!(!w.thing(hers).burning && !w.thing(own).burning);
    laws_hold(&mut w);
}

#[test]
fn a_tree_burnt_too_far_is_dead_and_what_is_paused_or_stone_takes_no_harm() {
    let mut save = garden();
    save.water.push(WaterBody {
        id: 1, level: 0.03, seed_point: [FIRE[0] + 0.9, 0.0, FIRE[1]],
        basins: vec![WaterBasin { center: [FIRE[0] + 0.9, 0.0, FIRE[1]], shape: Shape::Box { half: [0.1, 0.1, 0.1], round: 0.0 }, pad: 0.0 }],
        author: None,
    });
    let mut w = open(save);
    let body = stand(&mut w, FIRE[0], FIRE[1] + 3.0, PERSON);
    join(&mut w, ANN, body);
    let y = w.ground_height(FIRE[0], FIRE[1]).unwrap();
    let stone = place(&mut w, ANN, "pillar", [FIRE[0] - 1.0, y, FIRE[1]], 0.5);
    let oak = place_with(&mut w, ANN, "growing-oak", [FIRE[0] + 0.9, y, FIRE[1]], 0.0, 0.6, vec![2.0]);
    place(&mut w, ANN, "campfire", [FIRE[0], y, FIRE[1]], 1.0);
    until(&mut w, 900, |w| w.thing(oak).burning).expect("the oak takes fire");
    until(&mut w, 3000, |w| w.life(oak).is_none_or(|r| r.ended.is_some())).expect("and dies of it");
    let generation = w.life(oak).map(|r| r.generation);
    if let Some(generation) = generation {
        assert!(matches!(act(&mut w, ANN, Action::Reactivate { id: oak, generation }), Outcome::Denied(why) if why.contains("lives no longer")));
        reopened(&w);
    }
    assert!(w.thing(stone).burnt == 0 && !w.thing(stone).burning);
    assert_eq!(w.physics_of(stone).unwrap().dominant_material, Material::Stone);
}

#[test]
fn burning_host_drops_fitted_part_and_tiny_torch_scales_watts() {
    // Iron blade fitted on wooden shaft: when the shaft burns up, the iron blade settles cleanly.
    let mut w = open(garden());
    let body = stand(&mut w, FIRE[0], FIRE[1] + 3.0, PERSON);
    join(&mut w, ANN, body);
    let y = w.ground_height(FIRE[0], FIRE[1]).unwrap();
    let shaft = place(&mut w, ANN, "shovel-shaft", [FIRE[0] + 0.7, y + 0.02, FIRE[1]], 1.0);
    let blade = place(&mut w, ANN, "shovel-blade", [FIRE[0] + 1.1, y + 0.02, FIRE[1]], 1.0);
    let socket = w.workings_of(shaft).unwrap().sockets[0].id;
    done(&mut w, ANN, Action::Fit { id: blade, to: shaft, socket });
    place(&mut w, ANN, "campfire", [FIRE[0], y, FIRE[1]], 1.0);
    until(&mut w, 2400, |w| w.find(shaft).is_none()).expect("wooden shaft burns up");
    assert!(w.find(blade).is_some() && w.fitted_to(blade).is_none());
    laws_hold(&mut w);

    // A tiny (0.2x) torch delivers scale^2 (4%) of a full-size torch's kindling energy.
    let kindle_once = |scale: f32| {
        let mut w = open(garden());
        let body = stand(&mut w, FIRE[0], FIRE[1], PERSON);
        let y = body.feet[1] as f32;
        join(&mut w, ANN, body);
        become_as(&mut w, ANN, DIGGER, PERSON);
        let torch = place(&mut w, ANN, "torch", [FIRE[0], y + 0.02, FIRE[1] - 0.3], scale);
        let log = place(&mut w, ANN, "log", [FIRE[0], y + 0.05, FIRE[1] - 0.9], 1.0);
        // Dry log so heat goes straight into temperature rise (`thing.hot`).
        let mut save = w.to_save();
        save.modules.clear();
        save.things.entry(log).or_default().damp = Some(0);
        let her = w.body_of(ANN).cloned().unwrap();
        let mut w = open(save);
        join(&mut w, ANN, her);
        let grip_at = w.workings_of(torch).unwrap().grips[0].at;
        let p = w.find(torch).unwrap().transform().local_to_world_point(grip_at);
        walk_to(&mut w, ANN, p[0], p[2] + 0.25);
        done(&mut w, ANN, Action::Hold { id: torch, hand: 7, grip: 1 });
        let q = w.find(log).unwrap().pos;
        walk_to(&mut w, ANN, q[0], q[2] + 0.5);
        let aim = toward(&w, ANN, [q[0], q[1] + 0.2, q[2]]);
        done(&mut w, ANN, Action::Use { id: torch, stroke: 1, aim });
        w.thing(log).hot
    };
    let full_hot = kindle_once(1.0);
    let small_hot = kindle_once(0.2);
    assert!(full_hot > 0 && small_hot > 0 && small_hot * 10 < full_hot, "full={full_hot}, small={small_hot}");
}
