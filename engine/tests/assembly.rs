//! I5: a car whose engine comes out. The roadster is one thing with a motor and a tank; made over, it is
//! two, and between them they have what it had, once.
mod ground;

use ground::*;
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, Parted, World, replay};
use plateau_engine::{Inputs, Material, WorldSave};

const ANN: &str = "ann";
const PERSON: f32 = 1.7;
const AT: [f32; 3] = [30.0, 0.0, 42.0];

/// Ann beside a car of `module` on the lawn.
fn with_car(save: WorldSave, module: &str) -> (World, u32) {
    let mut w = open(save);
    let body = stand(&mut w, AT[0] + 2.0, AT[2], PERSON);
    let y = body.feet[1] as f32;
    join(&mut w, ANN, body);
    let car = place(&mut w, ANN, module, [AT[0], y + 0.05, AT[2]], 1.0);
    wait(&mut w, ANN, 60);
    (w, car)
}

/// How far the car goes in a second and a half, Ann at its wheel, pressing on, `way` ahead or back: she
/// gets in and out again.
fn driven(w: &mut World, car: u32, way: f32) -> f32 {
    let from = w.find(car).unwrap().pos;
    walk_to(w, ANN, from[0] - 1.3, from[2] + 0.25);
    done(w, ANN, Action::Sit { id: car, seat: 0 });
    let inputs = Inputs { control: 0, axes: vec![way, 0.0], buttons: 0 };
    let out = act(w, ANN, Action::Work { id: car, control: 0, inputs, dt: 1.0 / 60.0 });
    assert!(!matches!(out, Outcome::Denied(_)), "{out:?}");
    wait(w, ANN, 90);
    done(w, ANN, Action::Leave);
    wait(w, ANN, 180);
    let to = w.find(car).unwrap().pos;
    ((to[0] - from[0]).powi(2) + (to[2] - from[2]).powi(2)).sqrt()
}

/// Everything the car and what is fitted on it hold, in joules, and weigh, in kg.
fn whole(w: &World, car: u32) -> (u64, f32) {
    let of = w.assembly_of(car);
    (of.iter().filter_map(|&id| w.tank_left(id)).sum(), w.loaded_kg(car))
}

fn parted(w: &mut World, socket: u16, name: &str) -> Vec<Parted> {
    let module = element(name);
    let sha256 = w.catalog.get_or_load(&module).unwrap().sha256.clone();
    vec![Parted { socket, module, sha256 }]
}

fn make_over(w: &mut World, car: u32) -> u32 {
    let parted = parted(w, 1, "roadster-engine");
    let module = element("roadster-chassis");
    let mut body = w.body_of(ANN).cloned().unwrap();
    // Without the engine it would weigh less than it did, and lose what is in the tank: refused.
    let bare = w.try_upgrade_parted(&Actor { id: ANN, body: &mut body }, Some(car), &module, &[], &[]).unwrap_err();
    assert!(bare.contains("no tank"), "{bare}");
    let shown = w.try_upgrade_parted(&Actor { id: ANN, body: &mut body }, Some(car), &module, &[], &parted).unwrap();
    done(w, ANN, Action::Upgrade { id: Some(car), module, from: shown.from, to: shown.to, params: vec![], parted });
    w.fitted_on(car)[0].1
}

#[test]
fn an_engine_comes_out_of_a_car_with_its_fuel_and_another_goes_in() {
    let path = std::env::temp_dir().join(format!("plateau-assembly-{}.jsonl", std::process::id()));
    let mut w = open(garden());
    let start = w.sealed_save().unwrap();
    w.set_log(Some(ActionLog::create(&path).unwrap()));
    let body = stand(&mut w, AT[0] + 2.0, AT[2], PERSON);
    let y = body.feet[1] as f32;
    join(&mut w, ANN, body);
    let car = place(&mut w, ANN, "roadster", [AT[0], y + 0.05, AT[2]], 1.0);
    wait(&mut w, ANN, 60);
    assert!(driven(&mut w, car, 1.0) > 1.0);
    let (fuel, kg) = whole(&w, car);
    assert!(fuel < 12_000_000, "it ran on its tank: {fuel}");

    let engine = make_over(&mut w, car);
    let (after, now_kg) = whole(&w, car);
    assert_eq!((after, w.tank_left(car), w.tank_left(engine)), (fuel, None, Some(fuel)), "the fuel once, in the engine");
    assert!((now_kg - kg).abs() < 0.02 * kg, "{now_kg} and {kg}");
    laws_hold(&mut w);
    assert!(driven(&mut w, car, -1.0) > 1.0, "it drives as it did");
    let left = w.tank_left(engine).unwrap();
    assert!(left < fuel);

    // Out it comes: too heavy for anyone but her at 1.7 m, carried, set down, and the car stands.
    let p = w.find(car).unwrap().pos;
    walk_to(&mut w, ANN, p[0] - 1.6, p[2]);
    done(&mut w, ANN, Action::Unfit { id: engine });
    if w.held_by(ANN).is_some() {
        let b = w.body_of(ANN).unwrap().feet.map(|c| c as f32);
        done(&mut w, ANN, Action::Drop { pos: [b[0] - 1.0, b[1] + 0.1, b[2]], rot: [0.0, 0.0, 0.0, 1.0] });
    }
    laws_hold(&mut w);
    let went = driven(&mut w, car, 1.0);
    // The lawn is not quite level: with no brake on, it rolls a little.
    assert!(went < 0.6, "no engine, no drive: {went} m");
    assert_eq!(w.tank_left(engine), Some(left), "beside the car it burns nothing");

    // What fits a boat does not fit a car, and leaves both as they were.
    let p = w.find(car).unwrap().pos;
    walk_to(&mut w, ANN, p[0] - 1.6, p[2]);
    let b = w.body_of(ANN).unwrap().feet.map(|c| c as f32);
    let outboard = place(&mut w, ANN, "outboard", [b[0], b[1] + 0.05, b[2] + 1.0], 1.0);
    let why = refused(&mut w, ANN, Action::Fit { id: outboard, to: car, socket: 1 });
    assert!(why.contains("transom") && why.contains("engine-mount"), "{why}");
    let large = place(&mut w, ANN, "steam-engine", [b[0], b[1] + 0.05, b[2] - 1.0], 1.5);
    assert!(refused(&mut w, ANN, Action::Fit { id: large, to: car, socket: 1 }).contains("times as large"));

    // Someone else's engine, made for the same mount, drives it again without the car being touched.
    let steam = place(&mut w, ANN, "steam-engine", [b[0] - 0.6, b[1] + 0.05, b[2]], 1.0);
    let was = w.find(car).cloned();
    done(&mut w, ANN, Action::Fit { id: steam, to: car, socket: 1 });
    assert_eq!(w.find(car).cloned(), was);
    assert!(refused(&mut w, ANN, Action::Fit { id: engine, to: car, socket: 1 }).contains("take it off first"));
    laws_hold(&mut w);
    let again = reopened(&w);
    assert_eq!((again.fitted_on(car), again.tank_left(steam)), (vec![(1, steam)], w.tank_left(steam)));
    let went = driven(&mut w, car, -1.0);
    assert!(went > 0.5, "{went} m, {:?} J left, {:?}", w.tank_left(steam), w.placed.iter().map(|p| (w.element_name(p.id), p.pos)).collect::<Vec<_>>());
    assert_eq!(w.tank_left(engine), Some(left));

    w.set_log(None);
    let mut played = open(start);
    replay(&mut played, &ActionLog::read(&path).unwrap()).unwrap();
    assert_eq!(played.sealed_save().unwrap().to_text(), w.sealed_save().unwrap().to_text());
    std::fs::remove_file(&path).ok();
}

#[test]
fn making_over_and_taking_out_are_undone_in_turn() {
    let (mut w, car) = with_car(garden(), "roadster");
    driven(&mut w, car, 1.0);
    let before = (whole(&w, car), w.element_name(car));
    let engine = make_over(&mut w, car);
    let p = w.find(car).unwrap().pos;
    walk_to(&mut w, ANN, p[0] - 1.6, p[2]);
    done(&mut w, ANN, Action::Unfit { id: engine });
    if w.held_by(ANN).is_some() {
        assert!(matches!(act(&mut w, ANN, Action::Undo), Outcome::Denied(_)), "not while she carries it");
        done(&mut w, ANN, Action::Return);
        laws_hold(&mut w);
    }
    while w.fitted_to(engine).is_none() {
        done(&mut w, ANN, Action::Undo);
    }
    laws_hold(&mut w);
    done(&mut w, ANN, Action::Undo);
    assert!(w.find(engine).is_none());
    let after = (whole(&w, car), w.element_name(car));
    assert_eq!((after.0.0, after.1), (before.0.0, before.1));
    laws_hold(&mut w);
    done(&mut w, ANN, Action::Redo);
    assert_eq!((w.fitted_to(engine), whole(&w, car).0), (Some((car, 1)), before.0.0));
    laws_hold(&mut w);
}

#[test]
fn an_empty_tank_stands_and_wood_fills_it() {
    let mut save = survival();
    save.inventories.insert(ANN.into(), {
        let mut i = plateau_engine::Inventory::new();
        i.add(Material::Wood, 2.0);
        i.add(Material::Stone, 5.0);
        i
    });
    let (w, car) = with_car(save, "roadster");
    // Run dry by hand: what a tank holds is a number of the save's.
    let mut save = w.to_save();
    save.things.entry(car).or_default().left = Some(0);
    save.modules.clear();
    let her = w.body_of(ANN).cloned().unwrap();
    let mut w = open(save);
    join(&mut w, ANN, her);
    assert!(driven(&mut w, car, -1.0) < 0.2);
    let p = w.find(car).unwrap().pos;
    walk_to(&mut w, ANN, p[0] - 1.6, p[2]);
    assert!(refused(&mut w, ANN, Action::Fill { id: car, material: Material::Stone, kg: 1.0 }).contains("does not run on stone"));
    assert!(refused(&mut w, ANN, Action::Fill { id: car, material: Material::Wood, kg: 2.9 }).contains("not enough wood"));
    done(&mut w, ANN, Action::Fill { id: car, material: Material::Wood, kg: 1.5 });
    assert_eq!(w.tank_left(car), Some(6_000_000));
    assert!((w.inventory(ANN).get(Material::Wood) - 0.5).abs() < 1e-3);
    done(&mut w, ANN, Action::Undo);
    assert_eq!((w.tank_left(car), w.inventory(ANN).get(Material::Wood)), (Some(0), 2.0));
    done(&mut w, ANN, Action::Redo);
    assert!(driven(&mut w, car, 1.0) > 1.0);
    assert!(w.tank_left(car).unwrap() < 6_000_000);
    // What has run since cannot be had back.
    assert!(matches!(act(&mut w, ANN, Action::Undo), Outcome::Unchanged(why) if why.contains("run on it since")));
}

#[test]
fn unfit_into_arms_return_undo_redo_and_remove_with_fitted_refused() {
    let mut w = open(garden());
    let body = stand(&mut w, AT[0], AT[1], PERSON);
    let y = body.feet[1] as f32;
    join(&mut w, ANN, body);
    let shaft = place(&mut w, ANN, "shovel-shaft", [AT[0], y + 0.02, AT[1] - 0.5], 1.0);
    let blade = place(&mut w, ANN, "shovel-blade", [AT[0] + 0.4, y + 0.02, AT[1] - 0.5], 1.0);
    let socket = w.workings_of(shaft).unwrap().sockets[0].id;
    done(&mut w, ANN, Action::Fit { id: blade, to: shaft, socket });
    // Cannot remove a host while a part is fitted on it.
    let why = refused(&mut w, ANN, Action::Remove { id: shaft });
    assert!(why.contains("take it off first"), "{why}");
    // Light part comes off into arms; Undo refused while carried; Return grounds it cleanly.
    w.take_changes();
    done(&mut w, ANN, Action::Unfit { id: blade });
    assert!(
        w.take_changes().layers.iter().any(|l| matches!(l, plateau_engine::live::LayerChange::Despawn { owner } if *owner == blade)),
        "unfitting a drawn fitted part into arms must despawn its host-attached layer"
    );
    assert!(w.held_by(ANN).is_some_and(|h| h.id == blade), "blade is carried in arms");
    assert!(matches!(act(&mut w, ANN, Action::Undo), Outcome::Denied(_)));
    done(&mut w, ANN, Action::Return);
    assert!(w.held_by(ANN).is_none() && !w.graph.supports_of(blade).is_empty());
    laws_hold(&mut w);
    // Undo refits blade back onto shaft (clearing its rests_on); Redo puts it back in arms.
    done(&mut w, ANN, Action::Undo);
    assert_eq!(w.fitted_to(blade), Some((shaft, socket)));
    laws_hold(&mut w);
    w.take_changes();
    done(&mut w, ANN, Action::Redo);
    assert!(
        w.take_changes().layers.iter().any(|l| matches!(l, plateau_engine::live::LayerChange::Despawn { owner } if *owner == blade)),
        "redoing an in-arms unfit must despawn its host-attached layer"
    );
    assert!(w.fitted_to(blade).is_none() && w.held_by(ANN).is_some_and(|h| h.id == blade));
    laws_hold(&mut w);
    done(&mut w, ANN, Action::Return);
    laws_hold(&mut w);
}

#[test]
fn heavy_unfit_refused_into_anothers_staked_plot() {
    let save = free_for_all(garden());
    let (mut w, car) = with_car(save, "roadster");
    let engine = make_over(&mut w, car);
    let p = w.find(car).unwrap().pos;
    // Bea stakes a plot east of Ann's car covering where Ann (`yaw = 0`, `beside` is east) would set the engine down.
    let bea = stand(&mut w, p[0] + 5.0, p[2], PERSON);
    join(&mut w, "bea", bea);
    done(&mut w, "bea", Action::Stake { at: [p[0] + 4.5, p[1], p[2]], half: 2.5 });
    // Ann already carries something in her arms, so `Unfit` must set the engine down beside her (into Bea's plot) -> refused.
    let box_id = place(&mut w, ANN, "shovel", [p[0] + 1.4, p[1] + 0.02, p[2] + 0.4], 1.0);
    walk_to(&mut w, ANN, p[0] + 1.6, p[2]);
    done(&mut w, ANN, Action::Grab { id: box_id });
    let why = refused(&mut w, ANN, Action::Unfit { id: engine });
    assert!(!why.is_empty());
    assert_eq!(w.fitted_to(engine), Some((car, 1)), "refused unfit leaves engine fitted");
    done(&mut w, ANN, Action::Return);
    laws_hold(&mut w);
}
