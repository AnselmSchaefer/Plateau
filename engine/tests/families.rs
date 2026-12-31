//! I5: what lives brings up its own young. A meadow in which each generation seeds the next, and no
//! more come than the first were stocked with; two families after the last place on a tile, the same
//! one having it on every machine; a border none is born across; and what a living thing is told of
//! where it stands.
use std::path::Path;

use plateau_engine::body::Body;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::rules::AreaPolicy;
use plateau_engine::session::{Replica, Session};
use plateau_engine::{Limits, PlayerState};

const FOXGLOVE: &str = "elements/modules/foxglove.wasm";
const PERSON: f32 = 1.7;
/// What the element says it is stocked with.
const STOCK: u64 = 24;

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn open(save: WorldSave) -> World {
    World::open(save, None, repo(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn save(tiles: &[[i32; 2]]) -> WorldSave {
    let mut save = WorldSave::new("Meadow", 3, vec![]);
    save.tiles.extend(tiles.iter().map(|&at| SavedTile { at, module: "areas/modules/garden.wasm".into(), seed: 3 }));
    // Summer, all the year of the test.
    save.rules.year = Some(400_000);
    save.clock = 60 * 100_000;
    save
}

fn act(w: &mut World, who: &str, action: Action) -> Outcome {
    let mut b = w.body_of(who).cloned().unwrap_or(Body { feet: [44.0, 0.0, 40.0], ..Body::of_size(PERSON) });
    w.apply_settled(Actor { id: who, body: &mut b }, action)
}

#[track_caller]
fn done(w: &mut World, who: &str, action: Action) -> Vec<u32> {
    match act(w, who, action) {
        Outcome::Done(s) => s.added,
        other => panic!("{other:?}"),
    }
}

/// A foxglove in flower, or a seedling, that wakes every `pace` ticks.
fn plant(w: &mut World, x: f32, z: f32, revision: f32, pace: f32) -> Action {
    let y = w.ground_height(x, z).unwrap();
    Action::Place { module: FOXGLOVE.into(), pos: [x, y, z], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: None, params: vec![revision, pace] }
}

/// The world's clock run for `ticks`, as a window runs it.
fn wait(w: &mut World, ticks: u32) {
    let mut b = w.body_of("ann").cloned().unwrap();
    for _ in 0..ticks.div_ceil(4) {
        w.tick(4.0 / 60.0, Actor { id: "ann", body: &mut b }, &PlayerState::default(), 0, 0);
        b = w.body_of("ann").cloned().unwrap();
    }
}

fn plants(w: &World) -> Vec<u32> {
    w.placed.iter().filter(|p| p.module == FOXGLOVE).map(|p| p.id).collect()
}

/// What all of them have in store together, and are bringing up.
fn store(w: &World) -> u64 {
    plants(w).iter().filter_map(|&id| w.life(id)).map(|r| r.value.stock + r.bears.iter().map(|b| b.stock + 1).sum::<u64>()).sum()
}

#[test]
fn each_generation_seeds_the_next_and_no_more_come_than_were_stocked() {
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("families.jsonl");
    let mut w = open(save(&[[0, 0]]));
    let start = w.to_save();
    w.set_log(Some(ActionLog::create(&file).unwrap()));
    act(&mut w, "ann", Action::Join);
    let two: Vec<u32> = [36.0, 37.0].map(|x| { let p = plant(&mut w, x, 46.0, 0.0, 60.0); done(&mut w, "ann", p)[0] }).into();
    assert_eq!(store(&w), 2 * STOCK);

    // Seedlings grow up, then bear; and those they bore do.
    let mut most_young = 0;
    for _ in 0..40 {
        wait(&mut w, 60);
        most_young = most_young.max(plants(&w).iter().filter(|&&id| !two.contains(&id) && w.life(id).unwrap().value.form == 3 && w.life(id).unwrap().value.stock < STOCK / 3 - 1).count());
        assert_eq!(plants(&w).len() as u64 - 2 + store(&w), 2 * STOCK, "{} of them and {} to come", plants(&w).len(), store(&w));
    }
    let all = plants(&w);
    assert!(all.len() > 8 && most_young > 0, "{} of them, {most_young} of the young ones bore in their turn", all.len());
    // In the end nothing more comes.
    for _ in 0..60 {
        wait(&mut w, 60);
    }
    let end = plants(&w).len();
    assert!(end as u64 <= 2 + 2 * STOCK, "{end}");
    for id in plants(&w) {
        assert_eq!(w.owner_of(id), Some("ann"));
        let pl = w.find(id).unwrap().clone();
        let ground = w.ground_height(pl.pos[0], pl.pos[2]).unwrap();
        assert!((pl.pos[1] - ground).abs() < 0.05, "it stands on the ground: {:?}, {ground}", pl.pos);
    }

    let kept = w.to_save().to_text();
    w.set_log(None);
    let mut again = open(start);
    replay(&mut again, &ActionLog::read(&file).unwrap()).unwrap();
    assert_eq!(again.to_save().to_text(), kept, "the same from the log");
}

#[test]
fn a_full_tile_takes_no_more_until_there_is_room_and_a_save_goes_on_from_there() {
    let mut s = save(&[[0, 0]]);
    s.rules.births = Some(5);
    let mut w = open(s);
    act(&mut w, "ann", Action::Join);
    for x in [36.0, 37.0] {
        let p = plant(&mut w, x, 46.0, 2.0, 60.0);
        done(&mut w, "ann", p);
    }
    wait(&mut w, 1200);
    assert_eq!(plants(&w).len(), 5, "as many as the rule book lets a tile hold");
    let held = store(&w);

    // Saved there and opened again it holds; then one is taken away, and one comes.
    let mut w = open(WorldSave::from_text(&w.to_save().to_text()).unwrap());
    act(&mut w, "ann", Action::Join);
    wait(&mut w, 600);
    assert_eq!(plants(&w).len(), 5);
    assert_eq!(store(&w), held, "none lost to a full tile");
    let last = *plants(&w).last().unwrap();
    done(&mut w, "ann", Action::Remove { id: last });
    wait(&mut w, 1200);
    assert_eq!(plants(&w).len(), 5);
    assert!(w.find(last).is_none());

    // Placed by hand there may be more than are born; paused, one bears none.
    for id in plants(&w) {
        act(&mut w, "ann", Action::Pause { id, paused: true });
    }
    let last = *plants(&w).last().unwrap();
    done(&mut w, "ann", Action::Remove { id: last });
    wait(&mut w, 1200);
    assert_eq!(plants(&w).len(), 4);
}

#[test]
fn two_families_after_the_last_place_have_the_same_winner_everywhere() {
    let mut s = save(&[[0, 0]]);
    s.rules.births = Some(5);
    let mut session = Session::new(open(s));
    session.hash_every = 1;
    let mut both: Vec<(Replica, Body)> = ["ann", "bea"]
        .iter()
        .map(|who| {
            let r = Replica::join(who, &session.join(who).unwrap(), repo(), Limits::default()).unwrap();
            (r, Body { feet: [44.0, 0.0, 40.0], ..Body::of_size(PERSON) })
        })
        .collect();
    let mut step = |session: &mut Session, both: &mut Vec<(Replica, Body)>, asked: Vec<(usize, Action)>| {
        for (k, action) in asked {
            let (r, body) = &mut both[k];
            let (asked, _) = r.act(body, action);
            session.submit(asked);
        }
        session.tick(4).unwrap();
        for (r, _) in both.iter_mut() {
            r.receive(&session.since(r.seq()).unwrap()).unwrap();
        }
        assert!(both.iter().all(|(r, _)| r.world.hash() == session.world().hash()));
    };
    step(&mut session, &mut both, vec![(0, Action::Join), (1, Action::Join)]);
    // Each two in flower, all waking in the same tick, and one place left on the tile.
    let mut asked = Vec::new();
    for (k, x) in [(0, 36.0), (1, 40.0), (0, 36.8), (1, 40.8)] {
        asked.push((k, plant(&mut open(save(&[[0, 0]])), x, 46.0, 2.0, 60.0)));
    }
    step(&mut session, &mut both, asked);
    assert_eq!(plants(session.world()).len(), 4);
    for _ in 0..40 {
        step(&mut session, &mut both, vec![]);
    }
    let all = plants(session.world());
    assert_eq!(all.len(), 5, "one was born");
    let winner = session.world().owner_of(all[4]).unwrap().to_string();
    // Whoever comes late has the same, and what waits waits there too.
    let late = Replica::join("cem", &session.join("cem").unwrap(), repo(), Limits::default()).unwrap();
    assert_eq!(late.world.hash(), session.world().hash());
    assert_eq!(late.world.owner_of(all[4]), Some(winner.as_str()));
    assert_eq!(store(&late.world), store(session.world()));
}

#[test]
fn nothing_is_born_in_a_shared_world_that_does_not_ask_for_it_nor_across_a_border() {
    for births in [None, Some(200)] {
        let mut s = save(&[[0, 0], [1, 0]]);
        s.rules.births = births;
        s.rules.set_area(AreaPolicy::owned([0, 0], "ann"));
        s.rules.set_area(AreaPolicy::owned([1, 0], "bea"));
        let mut w = open(s);
        act(&mut w, "ann", Action::Join);
        act(&mut w, "bea", Action::Join);
        for z in [40.0, 41.0, 42.0] {
            let p = plant(&mut w, 63.8, z, 2.0, 60.0);
            done(&mut w, "ann", p);
        }
        wait(&mut w, 2400);
        let on = |w: &World, side: bool| plants(w).iter().filter(|&&id| (w.find(id).unwrap().pos[0] > 64.0) == side).count();
        match births {
            None => assert_eq!(plants(&w).len(), 3),
            Some(_) => {
                assert!(on(&w, false) > 6, "{}", on(&w, false));
                assert_eq!(on(&w, true), 0, "none on bea's side of the border");
            }
        }
    }
}

/// The land under them given to another: they stand there, and bear no more.
#[test]
fn what_the_land_no_longer_lets_its_owner_place_is_not_born_there() {
    let mut s = save(&[[0, 0]]);
    s.rules.births = Some(200);
    s.rules.set_area(AreaPolicy::owned([0, 0], "ann"));
    let mut w = open(s);
    act(&mut w, "ann", Action::Join);
    act(&mut w, "bea", Action::Join);
    for x in [36.0, 37.0] {
        let p = plant(&mut w, x, 46.0, 2.0, 60.0);
        done(&mut w, "ann", p);
    }
    wait(&mut w, 300);
    let had = plants(&w).len();
    assert!(had > 2);
    let mut s = w.to_save();
    s.rules.set_area(AreaPolicy::owned([0, 0], "bea"));
    let mut w = open(s);
    act(&mut w, "ann", Action::Join);
    act(&mut w, "bea", Action::Join);
    let (all, waits) = (plants(&w), store(&w));
    wait(&mut w, 1200);
    assert_eq!((plants(&w), store(&w)), (all, waits), "none more, and what they had in store kept");
}

#[test]
fn a_living_thing_is_told_of_its_place() {
    use plateau_engine::wasm::life::Fact;
    let mut s = save(&[[0, 0]]);
    s.rules.year = Some(400);
    s.clock = 60 * 100;
    let mut w = open(s);
    act(&mut w, "ann", Action::Join);
    let p = plant(&mut w, 36.0, 46.0, 2.0, 36_000.0);
    let one = done(&mut w, "ann", p)[0];
    let read = |w: &World, need: Fact| w.sensed(one).into_iter().find(|s| s.1 == need).unwrap().2.unwrap();
    let (light, summer) = (read(&w, Fact::Light), read(&w, Fact::Warmth));
    assert!(light > 0.7, "in the open: {light}");
    assert!((15.0..25.0).contains(&summer), "{summer} °C");
    assert_eq!(read(&w, Fact::Kin), 0.0);
    let p = plant(&mut w, 37.0, 46.0, 0.0, 36_000.0);
    done(&mut w, "ann", p);
    assert_eq!(read(&w, Fact::Kin), 1.0);

    // A pillar beside it takes some of its sky.
    let y = w.ground_height(35.4, 46.0).unwrap();
    let pillar = done(&mut w, "ann", Action::Place { module: "elements/modules/pillar.wasm".into(), pos: [35.4, y, 46.0], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: vec![] })[0];
    assert!(read(&w, Fact::Light) < light, "{} from {light}", read(&w, Fact::Light));
    done(&mut w, "ann", Action::Remove { id: pillar });

    // What burns warms it; and winter comes.
    let y = w.ground_height(35.0, 46.0).unwrap();
    let log = done(&mut w, "ann", Action::Place { module: "elements/modules/log.wasm".into(), pos: [36.0, y, 44.8], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: vec![] })[0];
    let was = read(&w, Fact::Warmth);
    let mut hot = w.to_save();
    hot.conditions = serde_json::from_value(serde_json::json!({ log.to_string(): { "fire": { "by": "ann", "left": 50_000_000u64, "rate": 50_000u64 } } })).unwrap();
    let hot = open(hot);
    assert!(read(&hot, Fact::Warmth) > was + 2.0, "{} from {was}", read(&hot, Fact::Warmth));
    wait(&mut w, 60 * 200);
    assert!(w.season() > 0.7 && w.season() < 0.8);
    let winter = read(&w, Fact::Warmth);
    assert!(winter < 3.0, "{winter} °C");
}
