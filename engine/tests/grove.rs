//! I5: what lives seeds what lives after it, and a grove comes to an end of its growing. Generations of a
//! wildflower, two families after one place, and the world's rules over both.
mod ground;

use ground::*;
use plateau_engine::live::{Action, Outcome, World};
use plateau_engine::rules::{AreaPolicy, RolePolicy};
use plateau_engine::{Limits, WorldSave};

const ANN: &str = "ann";
const BEA: &str = "bea";
const PERSON: f32 = 1.7;
/// The lawn south of the garden's brook.
const LAWN: [f32; 2] = [32.0, 36.5];

/// The dampest place on the brook's south bank with as damp a one a metre east of it.
fn damp(w: &mut World) -> [f32; 2] {
    let mut best = (0.0, LAWN);
    for i in 0..12 {
        for k in 0..14 {
            let (x, z) = (28.0 + 0.7 * i as f32, 32.0 + 0.4 * k as f32);
            let mut at = |x: f32| {
                let y = w.ground_height(x, z).unwrap();
                let mut out = Vec::new();
                plateau_engine::Region::sample(&mut w.region, &[[x, y + 0.03, z]], PERSON, &mut out).unwrap();
                if out[0].material == plateau_engine::Material::Water { 0.0 } else { w.moisture_at(0, [x, y, z]).unwrap() }
            };
            let least = at(x).min(at(x + 1.0)).min(at(x + 1.2));
            if least > best.0 {
                best = (least, [x, z]);
            }
        }
    }
    assert!(best.0 > 0.45, "{best:?}");
    best.1
}

fn with_ann(save: WorldSave, at: [f32; 2]) -> World {
    let mut w = open(save);
    let body = stand(&mut w, at[0], at[1] + 9.0, PERSON);
    join(&mut w, ANN, body);
    w
}

fn sow(w: &mut World, who: &str, name: &str, x: f32, z: f32) -> u32 {
    let y = w.ground_height(x, z).unwrap();
    let out = act(w, who, Action::Place { module: element(name), pos: [x, y, z], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: None, params: vec![] });
    match out {
        Outcome::Done(s) => s.added[0],
        other => panic!("{name}: {other:?}"),
    }
}

fn living(w: &World) -> Vec<u32> {
    w.placed.iter().map(|p| p.id).filter(|&id| w.life(id).is_some_and(|r| r.ended.is_none())).collect()
}

fn generations(w: &World) -> u32 {
    w.placed.iter().filter_map(|p| w.life(p.id)?.family).map(|f| f.generation).max().unwrap_or(0)
}

#[test]
fn the_weather_is_worked_out_from_the_world_alone() {
    let mut w = with_ann(garden(), LAWN);
    let at = |w: &mut World, x: f32, z: f32| [x, w.ground_height(x, z).unwrap() + 0.1, z];
    let (open_, wall) = (at(&mut w, 30.0, 44.0), at(&mut w, 30.0, 50.0));
    // The first of spring: nought of the year gone, twelve degrees.
    assert_eq!((w.season(), w.warmth([0.0; 3])), (0.0, 12.0));
    let sun = w.light_at(0, open_).unwrap();
    assert!((sun - 0.65).abs() < 1e-3, "open sky: {sun}");
    // Under a house it is darker.
    let y = wall[1] - 0.1;
    let roof = place(&mut w, ANN, "bridge", [wall[0], y + 0.4, wall[2]], 1.0);
    let p = w.find(roof).unwrap().pos;
    let shade = w.light_at(0, [p[0], p[1] + 0.05, p[2]]).unwrap();
    assert!(shade < sun, "{shade} and {sun}");
    let d = damp(&mut w);
    let (near, far) = (at(&mut w, d[0], d[1]), at(&mut w, 30.0, 58.0));
    let (near, far) = (w.moisture_at(0, near).unwrap(), w.moisture_at(0, far).unwrap());
    assert!(near > far + 0.1 && far < 0.35, "by the brook {near}, away from it {far}");
    // A quarter of a year on it is summer, warmer and lighter; three quarters, winter.
    let mut save = w.to_save();
    save.modules.clear();
    save.rules.year = Some(1);
    save.clock = 900;
    let summer = open(save.clone());
    save.clock = 2700;
    let winter = open(save);
    assert!((summer.warmth([0.0; 3]) - 24.0).abs() < 0.1 && winter.warmth([0.0; 3]).abs() < 0.1);
    assert!(summer.light_at(0, open_).unwrap() > sun && winter.light_at(0, open_).unwrap() < sun);
}

#[test]
fn every_generation_seeds_the_next_within_its_bounds() {
    let mut save = garden();
    save.rules.family = Some(9);
    let mut w = with_ann(save, LAWN);
    let d = damp(&mut w);
    let (a, b) = (sow(&mut w, ANN, "wildflower", d[0], d[1]), sow(&mut w, ANN, "wildflower", d[0] + 1.2, d[1] + 0.4));
    let homes: Vec<[f32; 3]> = [a, b].iter().map(|&id| w.find(id).unwrap().pos).collect();
    let mut most = 0;
    for minute in 0..14 {
        wait(&mut w, ANN, 3600);
        for first in [a, b] {
            assert!(w.family_of(first).len() <= 9, "minute {minute}: {:?}", w.family_of(first));
        }
        most = most.max(living(&w).len());
        for id in living(&w) {
            let f = w.life(id).unwrap().family.unwrap();
            let home = if f.first == a { homes[0] } else { homes[1] };
            let p = w.find(id).unwrap().pos;
            let d = ((p[0] - home[0]).powi(2) + (p[2] - home[2]).powi(2)).sqrt();
            assert!(d <= 10.01, "#{id}, of the {}th generation, is {d} m from the first", f.generation);
            assert_eq!(w.owner_of(id), Some(ANN));
        }
    }
    assert!(generations(&w) >= 3, "{} generations, {} at most", generations(&w), most);
    assert!(w.find(a).is_none() && w.find(b).is_none(), "the first have gone back into the ground");
    laws_hold(&mut w);
    // Opened halfway, it goes on the same, seed for seed.
    let mut again = reopened(&w);
    let her = w.body_of(ANN).cloned().unwrap();
    join(&mut again, ANN, her);
    for w in [&mut w, &mut again] {
        wait(w, ANN, 7200);
    }
    assert_eq!(again.sealed_save().unwrap().to_text(), w.sealed_save().unwrap().to_text());
}

#[test]
fn alone_a_flower_leaves_no_seed_and_another_kind_in_flower_will_do() {
    let mut w = with_ann(garden(), LAWN);
    let d = damp(&mut w);
    let lone = sow(&mut w, ANN, "wildflower", d[0], d[1]);
    wait(&mut w, ANN, 9000);
    assert!(w.find(lone).is_none() && living(&w).is_empty(), "it flowered, faded and was gone");
    let (flower, clover) = (sow(&mut w, ANN, "wildflower", d[0], d[1]), sow(&mut w, ANN, "clover", d[0] + 1.0, d[1]));
    wait(&mut w, ANN, 7200);
    let of = |w: &World, first: u32| w.placed.iter().filter(|p| w.life(p.id).and_then(|r| r.family).is_some_and(|f| f.first == first && f.generation > 0)).count();
    assert!(of(&w, flower) + of(&w, clover) > 0, "each knew the other by the one word both use");
    laws_hold(&mut w);
}

#[test]
fn in_the_dark_or_the_dry_nothing_comes_up() {
    // Clover wants damper ground than the lawn away from the brook is.
    let mut w = with_ann(garden(), [30.0, 46.0]);
    let d = damp(&mut w);
    let dry = sow(&mut w, ANN, "clover", 30.0, 58.0);
    let damp = sow(&mut w, ANN, "clover", d[0], d[1]);
    wait(&mut w, ANN, 1000);
    let form = |w: &mut World, id| w.reading(id, None).unwrap().stage;
    assert_eq!((form(&mut w, dry).as_str(), form(&mut w, damp).as_str()), ("seedling", "flowering"));
    let r = w.reading(dry, None).unwrap();
    assert!(r.measures.iter().any(|(f, v)| f.name() == "moisture" && v.is_some_and(|v| v < 0.35)), "{r:?}");
}

/// One tile, its owner Ann and Bea let build on it, and only so many places left. The rule book says things
/// may seed by themselves.
fn shared_ground(grove: u32) -> WorldSave {
    let mut save = garden();
    save.rules.set_area(AreaPolicy { visitor_policy: RolePolicy::full(), border_guard: 0.0, spawn_guard: 0.0, ..AreaPolicy::owned([0, 0], ANN) });
    save.rules.seeding = Some(1);
    save.rules.grove = Some(grove);
    save
}

fn two_in(save: WorldSave) -> World {
    let mut world = open(save);
    let (a, b) = (stand(&mut world, LAWN[0] - 3.0, LAWN[1] + 6.0, PERSON), stand(&mut world, LAWN[0] + 3.0, LAWN[1] + 6.0, PERSON));
    join(&mut world, ANN, a);
    join(&mut world, BEA, b);
    world
}

#[test]
fn two_families_after_the_last_place_come_to_the_same_on_every_replica() {
    let mut save = shared_ground(1);
    save.modules.clear();
    let mut s = two_in(save);
    let d = damp(&mut s);
    // Two pairs, Ann's and Bea's, in flower together; one place on the tile for all their seed.
    let mut firsts = Vec::new();
    for (who, x) in [(ANN, -1.0), (BEA, 1.0)] {
        for dz in [0.0, 1.2] {
            firsts.push(sow(&mut s, who, "wildflower", d[0] + x, d[1] + dz));
        }
    }
    let early = s.checkpoint().unwrap();
    let mut other = early.open(repo(), Limits::default()).unwrap();
    let run = |w: &mut World, ticks: u32| {
        for _ in 0..ticks / 4 {
            w.apply(plateau_engine::live::Actor { id: "", body: &mut plateau_engine::body::Body::of_size(PERSON) }, Action::Tick { ticks: 4 });
        }
    };
    // As the clock goes on, until the place is taken.
    let mut won = None;
    for _ in 0..90 {
        for w in [&mut s, &mut other] {
            run(w, 120);
        }
        assert_eq!(s.hash(), other.hash(), "{:?}", s.unlike(&other));
        assert!(s.grove_on([0, 0]).count <= 1);
        if won.is_none() {
            won = s.placed.iter().filter_map(|p| s.life(p.id)?.family.filter(|f| f.generation == 1)).map(|f| f.first).next();
        }
        if won.is_some() {
            break;
        }
    }
    let won = won.expect("one of them came first");
    assert!(firsts.contains(&won));
    let lost: Vec<String> = firsts.iter().filter_map(|&id| s.unborn(id).map(str::to_string)).collect();
    // Whoever comes late sees the winner, no place left, and what was paused paused.
    let owner = s.owner_of(won).unwrap().to_string();
    done(&mut s, &owner, Action::Pause { id: won, paused: true, family: true });
    done(&mut other, &owner, Action::Pause { id: won, paused: true, family: true });
    let late = s.checkpoint().unwrap().open(repo(), Limits::default()).unwrap();
    assert_eq!((late.hash(), late.grove_on([0, 0]).count), (s.hash(), 1), "{lost:?}");
    let paused: Vec<bool> = late.family_of(won).iter().map(|&id| late.life(id).unwrap().paused.is_some()).collect();
    assert!(!paused.is_empty() && paused.iter().all(|p| *p), "{paused:?}");
}

#[test]
fn a_cut_or_a_new_owner_gives_a_family_no_more_room() {
    let mut save = shared_ground(3);
    save.rules.family = Some(4);
    let mut w = open(save);
    for (who, x) in [(ANN, -4.0), (BEA, 4.0)] {
        let body = stand(&mut w, LAWN[0] + x, LAWN[1] + 6.0, PERSON);
        join(&mut w, who, body);
    }
    let d = damp(&mut w);
    let firsts = [sow(&mut w, ANN, "wildflower", d[0], d[1]), sow(&mut w, ANN, "wildflower", d[0] + 1.0, d[1])];
    let mut seen = 0;
    for _ in 0..40 {
        wait(&mut w, ANN, 600);
        seen = seen.max(w.grove_on([0, 0]).count);
        assert!(w.grove_on([0, 0]).count <= 3 && firsts.iter().all(|&f| w.family_of(f).len() <= 4));
        // A child cut through is no longer counted, and what is left of it seeds nothing.
        if let Some(id) = living(&w).into_iter().find(|&id| w.life(id).unwrap().family.unwrap().generation > 0 && w.reading(id, None).unwrap().stage == "flowering") {
            let p = w.find(id).unwrap().pos;
            let before = w.grove_on([0, 0]).count;
            let out = act(&mut w, ANN, Action::Cut { id, hit: [p[0], p[1] + 0.2, p[2]], dir: [1.0, 0.0, 0.0], tool: plateau_engine::Tool::All, material: None });
            if out.is_done() {
                assert_eq!(w.grove_on([0, 0]).count, before - 1);
                reopened(&w);
                break;
            }
        }
    }
    assert!(seen > 0);
}

#[test]
fn where_several_play_nothing_seeds_unless_the_rules_say_so_nor_over_anothers_line() {
    // How many were born of two of Ann's in flower, where each stood, and why others did not.
    let run = |seeding: Option<u32>, fenced: bool| {
        let mut save = shared_ground(48);
        save.rules.seeding = seeding;
        let mut w = open(save);
        let d = damp(&mut w);
        if fenced {
            // A strip two metres wide is Ann's to plant in. East and west of it are Bea's plots.
            w.rules.areas[0].owners = vec!["cal".into()];
            for (id, lo, hi) in [(1, 0.0, d[0] - 0.5), (2, d[0] + 1.5, 64.0)] {
                w.rules.plots.push(plateau_engine::rules::Plot {
                    id, name: "Bea's".into(), lo: [lo, -5.0, 0.0], hi: [hi, 10.0, 64.0], owners: vec![BEA.into()], roles: Default::default(),
                    visitor_policy: Some(RolePolicy::floor()),
                });
            }
        }
        for (who, x) in [(ANN, -4.0), (BEA, 4.0)] {
            let body = stand(&mut w, LAWN[0] + x, LAWN[1] + 6.0, PERSON);
            join(&mut w, who, body);
        }
        let ids = [sow(&mut w, ANN, "wildflower", d[0], d[1]), sow(&mut w, ANN, "wildflower", d[0] + 1.0, d[1])];
        let (mut born, mut why) = (std::collections::BTreeMap::new(), std::collections::BTreeSet::new());
        for _ in 0..40 {
            wait(&mut w, ANN, 300);
            for p in &w.placed {
                if w.life(p.id).and_then(|r| r.family).is_some_and(|f| f.generation > 0) {
                    born.insert(p.id, p.pos[0] - d[0]);
                }
            }
            why.extend(ids.iter().chain(born.keys()).filter_map(|&id| w.unborn(id)).map(str::to_string));
        }
        (born, why)
    };
    let (born, why) = run(None, false);
    assert!(born.is_empty() && why.iter().any(|w| w.contains("nothing seeds by itself")), "{born:?}: {why:?}");
    let (born, _) = run(Some(1), false);
    assert!(!born.is_empty());
    let (born, why) = run(Some(1), true);
    assert!(!born.is_empty() && born.values().all(|x| (-0.5..=1.5).contains(x)), "{born:?}");
    assert!(why.iter().any(|w| w.contains("Bea's")), "{why:?}");
}

#[test]
fn an_idle_world_asks_nothing_of_the_clock() {
    let mut w = with_ann(garden(), LAWN);
    let d = damp(&mut w);
    place(&mut w, ANN, "shovel", [d[0], 0.1, d[1] + 3.0], 1.0);
    assert!(!w.toils());
    let out = act(&mut w, ANN, Action::Toil { steps: 1 });
    assert!(matches!(out, Outcome::Unchanged(_)), "{out:?}");
}

#[test]
fn cutting_a_first_generation_seeding_plant_reopens_cleanly() {
    let mut w = with_ann(garden(), LAWN);
    let d = damp(&mut w);
    let first = sow(&mut w, ANN, "wildflower", d[0], d[1]);
    // Wait until it flowers so it is tall enough to cut cleanly.
    for _ in 0..30 {
        if w.reading(first, None).is_some_and(|r| r.stage == "flowering") {
            break;
        }
        wait(&mut w, ANN, 300);
    }
    let p = w.find(first).unwrap().pos;
    done(&mut w, ANN, Action::Cut { id: first, hit: [p[0], p[1] + 0.2, p[2]], dir: [1.0, 0.0, 0.0], tool: plateau_engine::Tool::All, material: None });
    // Surviving fragments inherit `first` with `generation: 0` even though `id != first`; save must reopen.
    let again = reopened(&w);
    assert_eq!(again.placed.len(), w.placed.len());
}
