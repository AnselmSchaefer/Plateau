//! I5: fire. The same flame sets a dry log on fire and not one in the water; what burns grows lighter
//! and is gone; water puts it out; and it harms nothing of another's, nor crosses into their land.
use std::path::Path;

use plateau_engine::body::Body;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::rules::AreaPolicy;
use plateau_engine::{Limits, PlayerState};

const TORCH: &str = "elements/modules/torch.wasm";
const PAIL: &str = "elements/modules/pail.wasm";
const LOG: &str = "elements/modules/log.wasm";
const RIVER: &str = "elements/modules/river.wasm";
const PILLAR: &str = "elements/modules/pillar.wasm";
const PERSON: f32 = 1.7;
/// A log laid along z.
const ALONG: f32 = std::f32::consts::FRAC_PI_2;

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn open(save: WorldSave) -> World {
    World::open(save, None, repo(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn garden(tiles: &[[i32; 2]]) -> World {
    let mut save = WorldSave::new("Fire", 3, vec![]);
    save.tiles.extend(tiles.iter().map(|&at| SavedTile { at, module: "areas/modules/garden.wasm".into(), seed: 3 }));
    open(save)
}

fn body(at: [f64; 3]) -> Body {
    Body { feet: at, ..Body::of_size(PERSON) }
}

/// `who` does `action` where they are, or from `at`.
fn act(w: &mut World, who: &str, at: Option<[f64; 3]>, action: Action) -> Outcome {
    let mut b = at.map(body).or_else(|| w.body_of(who).cloned()).expect("somewhere");
    w.apply_settled(Actor { id: who, body: &mut b }, action)
}

#[track_caller]
fn done(w: &mut World, who: &str, at: Option<[f64; 3]>, action: Action) -> Vec<u32> {
    match act(w, who, at, action) {
        Outcome::Done(s) => s.added,
        other => panic!("{other:?}"),
    }
}

fn place(module: &str, pos: [f32; 3], yaw: f32) -> Action {
    Action::Place { module: module.into(), pos, yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: vec![] }
}

/// The world's clock run for `seconds`, as a window runs it.
fn wait(w: &mut World, seconds: f32) {
    let mut b = w.body_of("ann").cloned().unwrap();
    for _ in 0..(seconds * 15.0) as u32 {
        w.tick(4.0 / 60.0, Actor { id: "ann", body: &mut b }, &PlayerState::default(), 0, 0);
        b = w.body_of("ann").cloned().unwrap();
    }
}

/// Strokes with the edge of `tool` at the middle of `id`, each when the last is over, until one is
/// refused, it burns, or there were `most`: what the last came to.
fn strokes(w: &mut World, tool: u32, id: u32, most: usize) -> Outcome {
    let mut last = Outcome::Unchanged(String::new());
    for _ in 0..most {
        let eye = w.body_of("ann").unwrap().eye();
        let at = middle(w, id);
        last = act(w, "ann", None, Action::Use { piece: tool, edge: 1, dir: [0, 1, 2].map(|a| at[a] - eye[a] as f32) });
        if !last.is_done() || w.burning(id).is_some() {
            break;
        }
        wait(w, 1.1);
    }
    last
}

fn middle(w: &World, id: u32) -> [f32; 3] {
    let p = w.physics_of(id).unwrap();
    w.find(id).unwrap().transform().local_to_world_point(p.local_center)
}

fn kg(w: &World, id: u32) -> f32 {
    w.physics_of(id).unwrap().world_mass_kg
}

fn beside(w: &mut World, x: f32, z: f32) -> [f64; 3] {
    [x.into(), w.ground_height(x, z).unwrap().into(), z.into()]
}

/// Ann with `tool` in her hand, standing at `at`.
fn with_tool(w: &mut World, tool: &str, at: [f64; 3]) -> u32 {
    let y = w.ground_height(at[0] as f32 + 0.5, at[2] as f32).unwrap();
    let id = done(w, "ann", Some(at), place(tool, [at[0] as f32 + 0.5, y + 0.03, at[2] as f32], 0.0))[0];
    done(w, "ann", None, Action::Grab { id });
    id
}

#[test]
fn a_flame_sets_a_dry_log_on_fire_and_not_one_in_the_water() {
    let mut w = garden(&[[0, 0]]);
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("fire.jsonl");
    let start = w.to_save();
    w.set_log(Some(ActionLog::create(&file).unwrap()));
    let lawn = w.ground_height(36.0, 46.0).unwrap();
    let at = beside(&mut w, 38.0, 44.0);
    act(&mut w, "ann", Some(at), Action::Join);
    let river = place(RIVER, [36.0, lawn - 0.12, 46.0], 0.0);
    let Action::Place { module, pos, .. } = river else { unreachable!() };
    done(&mut w, "ann", None, Action::Place { module, pos, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: vec![2.4, 0.6, 1.0, 0.0, 0.0, -8.0, 0.0, 0.0, 8.0] });
    let wet = done(&mut w, "ann", None, place(LOG, [36.0, lawn - 0.4, 46.0], 0.0))[0];
    let y = w.ground_height(40.5, 46.0).unwrap();
    let dry = done(&mut w, "ann", None, place(LOG, [40.5, y, 46.0], 0.0))[0];
    let by = beside(&mut w, 38.6, 46.0);
    let torch = with_tool(&mut w, TORCH, by);
    let whole = kg(&w, dry);

    // The same strokes at each.
    let out = strokes(&mut w, torch, wet, 12);
    assert!(matches!(&out, Outcome::Denied(why) if why.contains("wet")), "{out:?}");
    assert!(w.burning(wet).is_none() && w.condition(wet).is_none());
    strokes(&mut w, torch, dry, 12);
    assert!(w.burning(dry).is_some(), "{:?}", w.condition(dry));
    assert!(w.condition(torch).unwrap().worn[&1] > 0, "the torch burns down with use");

    // It grows lighter by what burns, and from the save it burns on.
    wait(&mut w, 20.0);
    let c = w.condition(dry).unwrap().clone();
    assert!(c.burnt > 0 && (kg(&w, dry) + c.burnt as f32 / 1e6 - whole).abs() < 1e-3 * whole, "{} + {} mg of {whole}", kg(&w, dry), c.burnt);
    assert!((c.fire.as_ref().unwrap().left + c.burnt) as f32 / 1e6 - whole < 1e-3 * whole);
    let again = open(WorldSave::from_text(&w.to_save().to_text()).unwrap());
    assert_eq!(again.condition(dry), Some(&c));

    // In the end it is gone, and no one can have it back.
    for _ in 0..200 {
        if w.find(dry).is_none() {
            break;
        }
        wait(&mut w, 10.0);
    }
    assert!(w.find(dry).is_none() && w.find(wet).is_some());
    assert_eq!(w.fires().count(), 0);

    let kept = w.to_save().to_text();
    w.set_log(None);
    let mut again = open(start);
    replay(&mut again, &ActionLog::read(&file).unwrap()).unwrap();
    assert_eq!(again.to_save().to_text(), kept, "the same from the log");
}

#[test]
fn fire_spreads_to_what_it_touches_and_a_pail_of_water_puts_it_out() {
    let mut w = garden(&[[0, 0]]);
    let lawn = w.ground_height(36.0, 46.0).unwrap();
    let at = beside(&mut w, 38.6, 44.0);
    act(&mut w, "ann", Some(at), Action::Join);
    done(&mut w, "ann", None, Action::Place { module: RIVER.into(), pos: [36.0, lawn - 0.12, 46.0], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: vec![2.4, 0.6, 1.0, 0.0, 0.0, -8.0, 0.0, 0.0, 8.0] });
    let logs: Vec<u32> = [40.0, 40.42, 43.0].map(|x| {
        let y = w.ground_height(x, 46.0).unwrap();
        done(&mut w, "ann", None, place(LOG, [x, y, 46.0], ALONG))[0]
    }).into();
    let y = w.ground_height(39.4, 46.0).unwrap();
    let stone = done(&mut w, "ann", None, place(PILLAR, [39.4, y, 47.0], 0.0))[0];
    let by = beside(&mut w, 38.6, 46.0);
    let pail = with_tool(&mut w, PAIL, by);
    let empty = strokes(&mut w, pail, logs[0], 1);
    assert!(matches!(&empty, Outcome::Denied(why) if why.contains("empty")), "{empty:?}");
    let eye = w.body_of("ann").unwrap().eye();
    let water = [36.6, lawn - 0.12, 46.0];
    done(&mut w, "ann", None, Action::Use { piece: pail, edge: 1, dir: [0, 1, 2].map(|a| water[a] - eye[a] as f32) });
    assert!(w.condition(pail).unwrap().filled);
    let y = w.ground_height(38.0, 45.0).unwrap();
    done(&mut w, "ann", None, Action::Drop { pos: [38.0, y, 45.0], rot: [0.0, 0.0, 0.0, 1.0] });

    let torch = with_tool(&mut w, TORCH, by);
    strokes(&mut w, torch, logs[0], 12);
    assert!(w.burning(logs[0]).is_some());
    let mut waited = 0;
    while w.burning(logs[1]).is_none() {
        waited += 1;
        assert!(waited < 30, "it does not spread to the log beside it");
        wait(&mut w, 1.0);
    }
    assert!(w.burning(logs[2]).is_none() && w.burning(stone).is_none(), "nor to one two metres off, nor to stone");

    // One of the two sawn through: each half burns on, of the same wood.
    let c = w.condition(logs[1]).unwrap().clone();
    done(&mut w, "ann", None, Action::Return);
    let hit = middle(&w, logs[1]);
    let cut = act(&mut w, "ann", None, Action::Cut { id: logs[1], hit, dir: [0.0, -1.0, 0.0], tool: plateau_engine::Tool::Saw, material: None });
    let Outcome::Done(cut) = cut else { panic!("{cut:?}") };
    let halves: u64 = cut.added.iter().map(|&id| { let c = w.condition(id).unwrap(); c.burnt + c.fire.as_ref().unwrap().left }).sum();
    let all = c.burnt + c.fire.unwrap().left;
    assert!(halves.abs_diff(all) < 10, "{halves} mg of {all}");

    // The pail: out, wet, and it does not burn again at once.
    done(&mut w, "ann", None, Action::Grab { id: pail });
    let (m, e) = (middle(&w, logs[0]), w.body_of("ann").unwrap().eye());
    done(&mut w, "ann", None, Action::Use { piece: pail, edge: 1, dir: [0, 1, 2].map(|a| m[a] - e[a] as f32) });
    assert!(w.burning(logs[0]).is_none() && !w.condition(pail).unwrap().filled);
    wait(&mut w, 10.0);
    assert!(w.burning(logs[0]).is_none(), "though what burns lies against it");
}

#[test]
fn a_fire_does_no_harm_across_a_border_nor_to_what_is_anothers() {
    let mut w = garden(&[[0, 0], [1, 0]]);
    let mut save = w.to_save();
    save.rules.set_area(AreaPolicy::owned([0, 0], "ann"));
    save.rules.set_area(AreaPolicy::owned([1, 0], "bea"));
    w = open(save);
    let at = beside(&mut w, 62.6, 44.5);
    act(&mut w, "ann", Some(at), Action::Join);
    let there = beside(&mut w, 65.6, 44.5);
    act(&mut w, "bea", Some(there), Action::Join);
    // Side by side across the border; and one of ann's own on her side.
    let put = |w: &mut World, who: &str, x: f32| {
        let y = w.ground_height(x, 46.0).unwrap();
        done(w, who, None, place(LOG, [x, y + 0.1, 46.0], ALONG))[0]
    };
    let (own, first, beas) = (put(&mut w, "ann", 63.42), put(&mut w, "ann", 63.82), put(&mut w, "bea", 64.2));
    let torch = with_tool(&mut w, TORCH, at);
    let refused = strokes(&mut w, torch, beas, 1);
    assert!(matches!(refused, Outcome::Denied(_)), "{refused:?}");
    strokes(&mut w, torch, first, 12);
    assert!(w.burning(first).is_some());
    wait(&mut w, 60.0);
    assert!(w.burning(own).is_some(), "it spreads to her own");
    assert!(w.burning(beas).is_none() && w.condition(beas).is_none(), "and not to bea's, as near");
}
