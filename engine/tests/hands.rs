//! I5: a character's hand and a tool's grip, made by people who never met. The sequence of
//! `docs/ISLAND_TOOLS.md`, played in the world itself: a plain character and a shovel to look at, then a
//! hand, then a grip, then a use, then wear, then a blade that comes off.
mod ground;

use ground::*;
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, Parted, SculptTarget, World, replay};
use plateau_engine::physics::Tool;
use plateau_engine::{Edit, Material, Shape};

const ANN: &str = "ann";
const BEA: &str = "bea";
const HAND: u16 = 7;
const GRIP: u16 = 4;
const PERSON: f32 = 1.7;
const TINY: f32 = 0.017;
/// Open lawn, south of the brook.
const AT: [f32; 2] = [30.0, 44.0];

/// Ann on the lawn, a digger if `hand`, `size` tall, and shovel `module` before her feet.
fn with_shovel(save: plateau_engine::WorldSave, module: &str, hand: bool, size: f32) -> (World, u32) {
    let mut w = open(save);
    let body = stand(&mut w, AT[0], AT[1], if hand { PERSON } else { size });
    join(&mut w, ANN, body);
    if hand {
        become_as(&mut w, ANN, DIGGER, size);
    }
    let s = size / PERSON;
    // Where the ground is level for one her size: a tiny's shovel falls between blades of grass.
    let mut id = 0;
    for k in 0..40 {
        let x = AT[0] + 0.1 * k as f32;
        walk_to(&mut w, ANN, x, AT[1]);
        let y = w.body_of(ANN).unwrap().feet[1] as f32;
        id = place(&mut w, ANN, module, [x, y + 0.01 * s, AT[1] - 0.3 * s], s);
        if (w.find(id).unwrap().pos[1] - y).abs() < 0.2 * s {
            break;
        }
        done(&mut w, ANN, Action::Remove { id });
    }
    // Beside it, wherever it came to rest.
    for _ in 0..2 {
        let p = w.find(id).unwrap().transform().local_to_world_point([0.0, 0.92, 0.0]);
        walk_to(&mut w, ANN, p[0], p[2] + 0.3 * s);
        wait(&mut w, ANN, 1);
    }
    (w, id)
}

fn hold(id: u32) -> Action {
    Action::Hold { id, hand: HAND, grip: GRIP }
}

/// A place on the ground `ahead` of who stands there, in their heights.
fn ground_ahead(w: &mut World, who: &str, ahead: f32) -> [f32; 3] {
    let b = w.body_of(who).unwrap().clone();
    let [x, z] = [b.feet[0] as f32, b.feet[2] as f32 - ahead * b.size];
    [x, w.ground_height(x, z).unwrap(), z]
}

fn dig(w: &World, who: &str, id: u32, at: [f32; 3]) -> Action {
    Action::Use { id, stroke: 1, aim: toward(w, who, at) }
}

/// The way someone ahead is dug, a little further along each time, so no stroke meets the last.
fn next_place(w: &mut World, who: &str, k: u32) -> [f32; 3] {
    let mut p = ground_ahead(w, who, 0.45);
    let size = w.body_of(who).unwrap().size;
    p[0] += (k as f32 - 1.0) * 0.16 * size;
    p[1] = w.ground_height(p[0], p[2]).unwrap();
    p
}

#[test]
fn the_hand_and_the_grip_are_independent_at_both_sizes() {
    for size in [PERSON, TINY] {
        for (module, held, digs) in [("shovel-plain", false, false), ("shovel-held", true, false), ("shovel-digs", true, true), ("shovel", true, true), ("shovel-shaft", true, false)] {
            // No hand, no hold, whatever the shovel is; carrying it is another matter.
            let (mut w, id) = with_shovel(garden(), module, false, size);
            let why = refused(&mut w, ANN, hold(id));
            assert!(why.contains("no hand"), "{module}, {size}: {why}");
            done(&mut w, ANN, Action::Grab { id });
            assert!(w.strokes_of(ANN).is_empty());
            let at = ground_ahead(&mut w, ANN, 0.6);
            let a = dig(&w, ANN, id, at);
            refused(&mut w, ANN, a);

            let (mut w, id) = with_shovel(garden(), module, true, size);
            if !held {
                assert!(refused(&mut w, ANN, hold(id)).contains("no grip"));
                continue;
            }
            done(&mut w, ANN, hold(id));
            assert_eq!(w.in_hands(ANN), vec![(HAND, GRIP, id)]);
            assert_eq!(w.strokes_of(ANN).len(), usize::from(digs), "{module}");
            let at = next_place(&mut w, ANN, 1);
            let a = dig(&w, ANN, id, at);
            if digs {
                let before = w.edits.len();
                done(&mut w, ANN, a.clone());
                assert_eq!(w.edits.len(), before + 1, "one stroke, one edit");
                let e = *w.edits.edits().last().unwrap();
                assert!((e.shape.radius() - 0.1 * size / PERSON).abs() < 1e-6, "{module}, {size}: {:?}", e.shape);
                assert_eq!((e.tool, e.blend, e.material), (Tool::Shovel, 0.0, None));
            } else {
                refused(&mut w, ANN, a.clone());
            }
            laws_hold(&mut w);
            // Put down, it does nothing any more.
            let feet = w.body_of(ANN).unwrap().feet.map(|c| c as f32);
            done(&mut w, ANN, Action::Release { hand: HAND, pos: [feet[0] + 0.6 * size, feet[1] + 0.02 * size, feet[2]], rot: [0.0, 0.0, 0.0, 1.0] });
            assert!(w.strokes_of(ANN).is_empty());
            refused(&mut w, ANN, a);
            laws_hold(&mut w);
        }
    }
}

#[test]
fn a_refused_stroke_spends_nothing_and_a_stroke_takes_what_a_shovel_may() {
    let (mut w, id) = with_shovel(survival(), "shovel", true, PERSON);
    done(&mut w, ANN, hold(id));
    // Out of reach, at the sky, before its time, at what a shovel does not dig.
    assert!(refused(&mut w, ANN, Action::Use { id, stroke: 1, aim: [0.0, 1.0, 0.0] }).contains("within reach"));
    assert!(refused(&mut w, ANN, Action::Use { id, stroke: 9, aim: [0.0, -1.0, 0.0] }).contains("nothing of the kind"));
    let at = next_place(&mut w, ANN, 0);
    let a = dig(&w, ANN, id, at);
    done(&mut w, ANN, a);
    assert!(w.inventory(ANN).total_mass_kg() > 0.2, "what it dug is hers: {:?}", w.inventory(ANN));
    assert_eq!(w.thing(id).worn.get(&2), Some(&1));
    let at = next_place(&mut w, ANN, 2);
    let a = dig(&w, ANN, id, at);
    assert!(refused(&mut w, ANN, a.clone()).contains("not yet"));
    wait(&mut w, ANN, 30);
    done(&mut w, ANN, a);
    // A pillar of stone laid before her: the blade does not take it, and wears no more for trying.
    let feet = w.body_of(ANN).unwrap().feet.map(|c| c as f32);
    let stone = place(&mut w, ANN, "pillar", [feet[0] - 0.9, feet[1], feet[2]], 0.5);
    wait(&mut w, ANN, 30);
    let mid = w.find(stone).unwrap().pos;
    let a = dig(&w, ANN, id, [mid[0], mid[1] + 0.5, mid[2]]);
    assert!(refused(&mut w, ANN, a).contains("dig stone"));
    assert_eq!(w.thing(id).worn.get(&2), Some(&2));
    laws_hold(&mut w);
}

#[test]
fn another_tool_works_in_the_same_hand() {
    // The pick breaks the stone the shovel would not; the saw cuts the log. The character is as it was.
    let (mut w, shovel) = with_shovel(garden(), "shovel", true, PERSON);
    let y = w.find(shovel).unwrap().pos[1];
    let pick = place(&mut w, ANN, "pick", [AT[0] + 0.4, y, AT[1] - 0.3], 1.0);
    let saw = place(&mut w, ANN, "hand-saw", [AT[0] - 0.4, y, AT[1] - 0.3], 1.0);
    let stone = place(&mut w, ANN, "pillar", [AT[0], y, AT[1] - 1.5], 0.5);
    let log = place(&mut w, ANN, "log", [AT[0], y + 0.05, AT[1] + 1.2], 1.0);
    done(&mut w, ANN, Action::Hold { id: pick, hand: HAND, grip: 1 });
    assert!(refused(&mut w, ANN, Action::Hold { id: saw, hand: HAND, grip: 1 }).contains("put it down first"));
    let p = w.find(stone).unwrap().pos;
    let a = Action::Use { id: pick, stroke: 1, aim: toward(&w, ANN, [p[0], p[1] + 0.6, p[2]]) };
    done(&mut w, ANN, a);
    assert_eq!(w.edits.edits().last().unwrap().tool, Tool::Pickaxe);
    let put = |x: f32| Action::Release { hand: HAND, pos: [AT[0] + x, y + 0.02, AT[1]], rot: [0.0, 0.0, 0.0, 1.0] };
    done(&mut w, ANN, put(0.8));
    done(&mut w, ANN, Action::Hold { id: saw, hand: HAND, grip: 1 });
    let p = w.find(log).unwrap().pos;
    let a = Action::Use { id: saw, stroke: 1, aim: toward(&w, ANN, [p[0] + 0.2, p[1] + 0.2, p[2]]) };
    let out = act(&mut w, ANN, a);
    let Outcome::Done(s) = &out else { panic!("{out:?}") };
    assert_eq!(s.removed, vec![log]);
    assert_eq!(w.thing(saw).worn.get(&1), Some(&1));
    laws_hold(&mut w);
}

/// Bea beside Ann, a digger too.
fn with_bea(w: &mut World) {
    let bea = stand(w, AT[0] + 1.5, AT[1], PERSON);
    join(w, BEA, bea);
    become_as(w, BEA, DIGGER, PERSON);
}

#[test]
fn one_hand_one_thing_one_holder() {
    let (mut w, id) = with_shovel(garden(), "shovel", true, PERSON);
    with_bea(&mut w);
    done(&mut w, ANN, Action::Lock { id, locked: true });
    assert!(!refused(&mut w, BEA, hold(id)).is_empty(), "Ann's, and locked");
    done(&mut w, ANN, hold(id));
    assert!(refused(&mut w, BEA, hold(id)).contains("hand already"));
    refused(&mut w, BEA, Action::Grab { id });
    refused(&mut w, BEA, Action::Cut { id, hit: [0.0; 3], dir: [1.0, 0.0, 0.0], tool: Tool::All, material: None });
    let at = next_place(&mut w, BEA, 1);
    let a = dig(&w, BEA, id, at);
    assert!(refused(&mut w, BEA, a).contains("hold"));
    // She leaves, and what she held lies where she stood.
    done(&mut w, ANN, Action::Depart);
    assert!(w.holder_of(id).is_none());
    assert!((w.find(id).unwrap().pos[0] - AT[0]).abs() < 1.0);
    laws_hold(&mut w);
}

fn shown(w: &mut World, id: Option<u32>, module: &str, parted: &[Parted]) -> Result<plateau_engine::live::Upgrade, String> {
    let mut body = w.body_of(ANN).cloned().unwrap();
    let before = w.hash();
    let out = w.try_upgrade_parted(&Actor { id: ANN, body: &mut body }, id, module, &[], parted);
    assert_eq!(w.hash(), before, "looking changes nothing");
    out
}

fn upgrade(w: &mut World, id: Option<u32>, module: &str, parted: Vec<Parted>) -> String {
    let u = shown(w, id, module, &parted).unwrap();
    done(w, ANN, Action::Upgrade { id, module: module.into(), from: u.from, to: u.to, params: u.params, parted })
}

fn blade(w: &mut World) -> Vec<Parted> {
    let module = element("shovel-blade");
    let sha256 = w.catalog.get_or_load(&module).unwrap().sha256.clone();
    vec![Parted { socket: 2, module, sha256 }]
}

/// The exit tests of I5's tools, on one placement: a plain character and a shovel to look at, made over
/// step by step, one thing at a time; worn, parted, broken, mended; compared with a second shovel no one
/// touched, a world opened halfway, and the log played again.
#[test]
fn one_held_worn_shovel_is_given_a_blade_that_comes_off() {
    let log_path = std::env::temp_dir().join(format!("plateau-hands-{}.jsonl", std::process::id()));
    let mut w = open(garden());
    let body = stand(&mut w, AT[0], AT[1], PERSON);
    let y = body.feet[1] as f32;
    let start = w.sealed_save().unwrap();
    w.set_log(Some(ActionLog::create(&log_path).unwrap()));
    join(&mut w, ANN, body);
    done(&mut w, ANN, Action::Become { module: "characters/modules/plain-person.wasm".into(), params: vec![], seed: Some(1) });
    let id = place(&mut w, ANN, "shovel-plain", [AT[0], y + 0.01, AT[1] - 0.6], 1.0);
    let other = place(&mut w, ANN, "shovel-plain", [AT[0] + 1.0, y + 0.01, AT[1] - 0.6], 1.0);
    let untouched = |w: &World| (w.find(other).cloned(), w.thing(other), w.owner_of(other).map(str::to_string));
    let was = untouched(&w);

    // A hand, a grip, a use: each lets one thing more, and none anticipates the next.
    refused(&mut w, ANN, hold(id));
    upgrade(&mut w, None, DIGGER, vec![]);
    refused(&mut w, ANN, hold(id));
    upgrade(&mut w, Some(id), &element("shovel-held"), vec![]);
    done(&mut w, ANN, hold(id));
    assert!(w.strokes_of(ANN).is_empty());
    upgrade(&mut w, Some(id), &element("shovel-digs"), vec![]);
    let at = next_place(&mut w, ANN, 0);
    let a = dig(&w, ANN, id, at);
    done(&mut w, ANN, a);
    assert!(w.thing(id).worn.is_empty(), "it does not wear");

    // Wear, begun at nought; a version without the grip in her hand, or a character without the hand, is
    // refused while she holds it.
    upgrade(&mut w, Some(id), &element("shovel"), vec![]);
    assert!(shown(&mut w, Some(id), &element("shovel-plain"), &[]).unwrap_err().contains("put it down first"));
    assert!(shown(&mut w, None, "characters/modules/plain-person.wasm", &[]).unwrap_err().contains("put it down first"));
    let at = next_place(&mut w, ANN, 2);
    let a = dig(&w, ANN, id, at);
    assert!(refused(&mut w, ANN, a.clone()).contains("not yet"), "the wait is kept through the upgrade");
    wait(&mut w, ANN, 30);
    done(&mut w, ANN, a);
    assert_eq!(w.thing(id).worn.get(&2), Some(&1));

    // Its blade a thing of its own. The wear goes with the blade; without a blade to go with, refused.
    assert!(shown(&mut w, Some(id), &element("shovel-shaft"), &[]).unwrap_err().contains("would forget"));
    let kg = w.loaded_kg(id);
    let parted = blade(&mut w);
    upgrade(&mut w, Some(id), &element("shovel-shaft"), parted);
    let head = w.fitted_on(id)[0].1;
    assert_eq!((w.thing(head).worn.get(&2), w.thing(id).worn.get(&2)), (Some(&1), None));
    assert!((w.loaded_kg(id) - kg).abs() < 1e-3, "{} and {kg}", w.loaded_kg(id));
    assert_eq!(w.in_hands(ANN), vec![(HAND, GRIP, id)], "the same hand, the same grip");
    assert_eq!(w.owner_of(head), Some(ANN));
    laws_hold(&mut w);

    // Opened again, the hand holds it still, and the next stroke is the same.
    let mut again = reopened(&w);
    assert_eq!(again.in_hands(ANN), vec![(HAND, GRIP, id)]);
    assert_eq!(again.thing(head), w.thing(head));
    let her = w.body_of(ANN).unwrap().clone();
    join(&mut again, ANN, her);
    for w in [&mut w, &mut again] {
        wait(w, ANN, 30);
        let at = next_place(w, ANN, 4);
        let a = dig(w, ANN, head, at);
        done(w, ANN, a);
    }
    assert_eq!(again.edits.edits(), w.edits.edits());
    assert_eq!((again.thing(head), again.thing(id)), (w.thing(head), w.thing(id)));
    assert_eq!(w.thing(id).worn.get(&GRIP), Some(&1), "the grip wears now, apart from the blade");

    // The blade taken off: the shaft is held and carried as ever, and digs nothing.
    done(&mut w, ANN, Action::Unfit { id: head });
    assert_eq!(w.held_by(ANN).map(|h| h.id), Some(head));
    assert_eq!(w.in_hands(ANN), vec![(HAND, GRIP, id)]);
    assert!(w.strokes_of(ANN).is_empty());
    let at = next_place(&mut w, ANN, 5);
    for id in [id, head] {
        let a = dig(&w, ANN, id, at);
        refused(&mut w, ANN, a);
    }
    done(&mut w, ANN, Action::Drop { pos: [AT[0] + 0.7, y + 0.02, AT[1] + 0.5], rot: [0.0, 0.0, 0.0, 1.0] });
    laws_hold(&mut w);
    // Another put on, and one stroke with it: the wear is its own, the old blade's kept.
    let spare = place(&mut w, ANN, "shovel-blade", [AT[0] + 0.3, y + 0.01, AT[1] + 0.6], 1.0);
    done(&mut w, ANN, Action::Fit { id: spare, to: id, socket: 2 });
    let edits = w.edits.len();
    let at = next_place(&mut w, ANN, 5);
    let a = dig(&w, ANN, spare, at);
    done(&mut w, ANN, a);
    assert_eq!(w.edits.len(), edits + 1);
    assert_eq!((w.thing(spare).worn.get(&2), w.thing(head).worn.get(&2)), (Some(&1), Some(&2)));
    assert_eq!(untouched(&w), was, "the other shovel is as it was");
    laws_hold(&mut w);

    // Played again from its log, the world is the same.
    w.set_log(None);
    let mut played = open(start);
    replay(&mut played, &ActionLog::read(&log_path).unwrap()).unwrap();
    assert_eq!(played.sealed_save().unwrap().to_text(), w.sealed_save().unwrap().to_text());
    let _ = std::fs::remove_file(&log_path);
}

#[test]
fn a_blade_wears_out_and_the_strokes_are_undone_with_their_wear() {
    let (mut w, id) = with_shovel(garden(), "shovel", true, PERSON);
    done(&mut w, ANN, hold(id));
    for k in 0..40 {
        let feet = w.body_of(ANN).unwrap().feet;
        let (x, z) = (feet[0] as f32 - 0.7 + 0.2 * (k % 8) as f32, feet[2] as f32 - 0.5 - 0.2 * (k / 8) as f32);
        let at = [x, w.ground_height(x, z).unwrap(), z];
        let a = dig(&w, ANN, id, at);
        let out = act(&mut w, ANN, a);
        assert!(out.is_done(), "stroke {k}: {out:?}");
        wait(&mut w, ANN, 30);
    }
    assert!(w.is_worn_out(id, 2) && w.strokes_of(ANN).is_empty());
    let at = next_place(&mut w, ANN, 1);
    let a = dig(&w, ANN, id, at);
    assert!(refused(&mut w, ANN, a).contains("worn out"));
    let edits = w.edits.len();
    done(&mut w, ANN, Action::Undo);
    assert_eq!((w.edits.len(), w.thing(id).worn.get(&2)), (edits - 1, Some(&39)));
    done(&mut w, ANN, Action::Redo);
    assert_eq!((w.edits.len(), w.thing(id).worn.get(&2)), (edits, Some(&40)));
    // Put down, taken up in the arms: worn or not, it is a thing like others.
    let feet = w.body_of(ANN).unwrap().feet.map(|c| c as f32);
    done(&mut w, ANN, Action::Release { hand: HAND, pos: [feet[0] + 0.5, feet[1] + 0.02, feet[2] + 0.5], rot: [0.0, 0.0, 0.0, 1.0] });
    done(&mut w, ANN, Action::Grab { id });
    laws_hold(&mut w);
}

#[test]
fn parting_the_blade_is_undone_and_done_again_with_the_wear_where_it_belongs() {
    let (mut w, id) = with_shovel(garden(), "shovel", true, PERSON);
    done(&mut w, ANN, hold(id));
    let at = next_place(&mut w, ANN, 1);
    let a = dig(&w, ANN, id, at);
    done(&mut w, ANN, a);
    let feet = w.body_of(ANN).unwrap().feet.map(|c| c as f32);
    done(&mut w, ANN, Action::Release { hand: HAND, pos: [feet[0] + 0.5, feet[1] + 0.02, feet[2] + 0.5], rot: [0.0, 0.0, 0.0, 1.0] });
    let before = (w.placed.len(), w.thing(id).worn);
    let parted = blade(&mut w);
    upgrade(&mut w, Some(id), &element("shovel-shaft"), parted);
    let head = w.fitted_on(id)[0].1;
    done(&mut w, ANN, Action::Undo);
    assert_eq!((w.placed.len(), w.thing(id).worn), before);
    assert!(w.find(head).is_none() && w.element_name(id) == "Iron shovel");
    laws_hold(&mut w);
    done(&mut w, ANN, Action::Redo);
    assert_eq!(w.fitted_on(id), vec![(2, head)]);
    assert_eq!((w.thing(head).worn.get(&2), w.thing(id).worn.get(&2)), (Some(&1), None));
    laws_hold(&mut w);
}

#[test]
fn a_stroke_stops_at_a_plot_that_is_not_hers() {
    let (mut w, id) = with_shovel(free_for_all(garden()), "shovel", true, PERSON);
    with_bea(&mut w);
    // The ground before Ann is Bea's while she builds.
    let at = next_place(&mut w, ANN, 1);
    done(&mut w, ANN, hold(id));
    done(&mut w, BEA, Action::Stake { at, half: 1.0 });
    let a = dig(&w, ANN, id, at);
    let why = refused(&mut w, ANN, a.clone());
    assert!(why.contains("bea"), "{why}");
    done(&mut w, BEA, Action::Welcome { who: ANN.into(), may: true });
    done(&mut w, ANN, a);
}

/// A rule book may ask for real tools: the belt then digs nothing, and the shovel in the hand does.
#[test]
fn where_real_tools_are_asked_the_belt_digs_nothing() {
    let mut save = survival();
    save.rules.real_tools = Some(1);
    let (mut w, id) = with_shovel(save, "shovel", true, PERSON);
    let at = next_place(&mut w, ANN, 1);
    let edit = Edit::carve(Shape::Sphere { radius: 0.1 }, at, 0.0, None, PERSON);
    assert!(refused(&mut w, ANN, Action::Sculpt { edit, hit: at, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } }).contains("tool in your hand"));
    done(&mut w, ANN, hold(id));
    let a = dig(&w, ANN, id, at);
    done(&mut w, ANN, a);
    assert!(w.inventory(ANN).get(Material::Grass) + w.inventory(ANN).get(Material::Soil) > 0.0);
}

/// Set, dropped or let go at one's own feet, a thing lifts them onto itself, and is not held to lie on
/// whoever stood there.
#[test]
fn what_is_put_where_one_stands_lies_on_no_one() {
    let come = || {
        let mut w = open(garden());
        let body = stand(&mut w, AT[0], AT[1], PERSON);
        join(&mut w, ANN, body);
        become_as(&mut w, ANN, DIGGER, PERSON);
        let feet = w.body_of(ANN).unwrap().feet.map(|c| c as f32);
        (w, feet)
    };
    for (module, grip) in [("shovel", GRIP), ("pick", 1)] {
        let (mut w, f) = come();
        place(&mut w, ANN, module, [f[0], f[1] + 0.02, f[2]], 1.0);
        assert!(w.body_of(ANN).unwrap().feet[1] as f32 > f[1] + 0.5, "she stands on it");
        laws_hold(&mut w);
        for held in [false, true] {
            let (mut w, f) = come();
            let id = place(&mut w, ANN, module, [f[0] + 0.5, f[1] + 0.02, f[2]], 1.0);
            let (pos, rot) = ([f[0], f[1] + 0.05, f[2]], [0.0, 0.0, 0.0, 1.0]);
            done(&mut w, ANN, if held { Action::Hold { id, hand: HAND, grip } } else { Action::Grab { id } });
            done(&mut w, ANN, if held { Action::Release { hand: HAND, pos, rot } } else { Action::Drop { pos, rot } });
            laws_hold(&mut w);
        }
    }
}

#[test]
fn release_hold_undo_cannot_put_two_things_in_one_hand_and_redo_release_works() {
    let (mut w, a) = with_shovel(garden(), "shovel", true, PERSON);
    let y = w.body_of(ANN).unwrap().feet[1] as f32;
    let b = place(&mut w, ANN, "shovel", [AT[0] + 0.35, y + 0.02, AT[1] - 0.5], 1.0);
    done(&mut w, ANN, hold(a));
    let pos = [AT[0] - 0.35, y + 0.05, AT[1] - 0.6];
    done(&mut w, ANN, Action::Release { hand: HAND, pos, rot: [0.0, 0.0, 0.0, 1.0] });
    // Now hold B in the same hand: undoing A's release must be refused so hand 7 never holds two things.
    done(&mut w, ANN, hold(b));
    let why = refused(&mut w, ANN, Action::Undo);
    assert!(why.contains("put it down first"), "{why}");
    laws_hold(&mut w);
    // Putting B down, undoing B's release puts B back in hand 7, and redoing sets B back down.
    let pos_b = [AT[0] + 0.45, y + 0.05, AT[1] - 0.6];
    done(&mut w, ANN, Action::Release { hand: HAND, pos: pos_b, rot: [0.0, 0.0, 0.0, 1.0] });
    done(&mut w, ANN, Action::Undo);
    assert_eq!(w.in_hands(ANN), vec![(HAND, GRIP, b)]);
    laws_hold(&mut w);
    done(&mut w, ANN, Action::Redo);
    assert!(w.in_hands(ANN).is_empty());
    laws_hold(&mut w);
}

#[test]
fn fill_refused_while_another_holds_and_tiny_amount_refused() {
    let mut save = survival();
    let mut pack = plateau_engine::Inventory::new();
    pack.add(Material::Wood, 2.0);
    save.inventories.insert(ANN.into(), pack);
    save.inventories.insert(BEA.into(), pack);
    let mut w = open(save);
    let body = stand(&mut w, AT[0], AT[1], PERSON);
    let y = body.feet[1] as f32;
    join(&mut w, ANN, body);
    with_bea(&mut w);
    let engine = place(&mut w, ANN, "steam-engine", [AT[0] + 0.5, y + 0.05, AT[1] - 0.5], 1.0);
    // Drain tank partially so there is room.
    let mut save = w.to_save();
    save.modules.clear();
    save.things.entry(engine).or_default().left = Some(0);
    let ann_b = w.body_of(ANN).cloned().unwrap();
    let bea_b = w.body_of(BEA).cloned().unwrap();
    let mut w = open(save);
    join(&mut w, ANN, ann_b);
    join(&mut w, BEA, bea_b);
    // Tiny amount rounding to 0 J must be refused without deducting inventory.
    let before = w.inventory(ANN).get(Material::Wood);
    let why = refused(&mut w, ANN, Action::Fill { id: engine, material: Material::Wood, kg: 1e-10 });
    assert!(why.contains("too little"), "{why}");
    assert_eq!(w.inventory(ANN).get(Material::Wood), before);
    // While Ann carries the engine, Bea cannot fill it.
    done(&mut w, ANN, Action::Grab { id: engine });
    let why = refused(&mut w, BEA, Action::Fill { id: engine, material: Material::Wood, kg: 0.5 });
    assert!(why.contains("someone else has"), "{why}");
    done(&mut w, ANN, Action::Return);
    laws_hold(&mut w);
}
