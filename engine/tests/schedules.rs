//! I1. The host checks deadlines, balances and effects independently of guest bytes.
use plateau_engine::body::Body;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::graph::Relation;
use plateau_engine::live::lives::{WAKES_PER_OWNER, WAKES_PER_TICK};
use plateau_engine::live::{Action, ActionLog, Actor, Gaze, Outcome, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::session::{Joining, Replica, Session};
use plateau_engine::{Limits, PlayerState};
use std::path::Path;

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn garden() -> WorldSave {
    let mut save = WorldSave::new("Garden", 1, vec![]);
    save.tiles.push(SavedTile {
        at: [0, 0],
        module: "areas/modules/garden.wasm".into(),
        seed: 1,
    });
    save
}

fn open(save: WorldSave) -> World {
    World::open(save, None, repo(), Limits::default(), ModuleCheck::Strict, 1.7).unwrap().0
}

fn plant(world: &mut World, body: &mut Body, params: Vec<f32>) -> u32 {
    place(world, body, "seed", params)
}

fn place(world: &mut World, body: &mut Body, name: &str, params: Vec<f32>) -> u32 {
    place_as(world, body, "ann", name, params)
}

fn place_as(world: &mut World, body: &mut Body, owner: &str, name: &str, params: Vec<f32>) -> u32 {
    let id = world.next_id;
    let action = Action::Place {
        module: format!("elements/modules/{name}.wasm"),
        // Side by side: past the first, lamps and seeds each in a row of their own.
        pos: [27.0 + id as f32 * 0.2, 0.0, match name { "lamp" if id > 1 => 48.8, "seed" if id > 1 => 48.4, _ => 48.0 }],
        yaw: 0.0,
        rot: None,
        scale: 1.0,
        fitted: false,
        opening: None,
        seed: Some(u64::from(id)),
        params,
    };
    let outcome = world.apply_settled(Actor { id: owner, body }, action);
    assert!(outcome.is_done(), "{outcome:?}");
    id
}

fn state_of(body: &Body) -> PlayerState {
    let feet = body.feet.map(|x| x as f32);
    PlayerState {
        feet,
        eye: feet,
        look: [0.0, 0.0, -1.0],
        velocity: [0.0; 3],
        size: body.size,
        grounded: true,
        holding_use: false,
        target: 0,
        aim: feet,
        spin: [0.0; 3],
    }
}

fn frames(world: &mut World, body: &mut Body, count: u32, group: u32) {
    let ps = state_of(body);
    for i in (0..count).step_by(group as usize) {
        world.tick((count - i).min(group) as f32 / 60.0, Actor { id: "ann", body }, &ps, 0, 0);
    }
}

#[test]
fn one_tick_before_germination_save_join_rollback_and_solo_replay_agree() {
    let mut w = open(garden());
    let mut body = Body::of_size(1.7);
    body.feet = [27.0, 0.0, 49.0];
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let log = dir.join("seed.jsonl");
    let path = dir.join("seed.plateau");
    w.set_log(Some(ActionLog::create(&log).unwrap()));
    let id = plant(&mut w, &mut body, vec![]);
    frames(&mut w, &mut body, 59, 4);
    let before = w.state();
    assert_eq!(w.clock, 59);
    assert_eq!(w.life(id).unwrap().value.wake_at, Some(60));
    w.save(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), include_str!("corpus/smart/seed-59.plateau"));
    let mut cold = open(WorldSave::load(&path).unwrap());
    let mut joined = w.checkpoint().unwrap().open(repo(), Limits::default()).unwrap();
    assert_eq!(joined.hash(), w.hash(), "{:?}", joined.unlike(&w));
    frames(&mut w, &mut body, 5, 4);
    w.set_log(None);
    let expected = w.life(id).unwrap().clone();
    assert_eq!(expected.value.state, [1, 1, 0]);
    assert_eq!(
        (expected.generation, expected.value.form, expected.value.last, expected.value.wake_at),
        (2, 2, 60, None)
    );
    frames(&mut cold, &mut body, 5, 1);
    assert_eq!(cold.life(id), Some(&expected));
    let mut again = open(garden());
    replay(&mut again, &ActionLog::read(&log).unwrap()).unwrap();
    let mut replayed = again.to_save();
    replayed.seal(repo()).unwrap();
    assert_eq!(replayed.to_text(), w.to_save().to_text());
    w.restore(&before).unwrap();
    for world in [&mut w, &mut joined] {
        world.apply(Actor { id: "ann", body: &mut body }, Action::Tick { ticks: 1 });
        assert_eq!(world.life(id), Some(&expected));
    }
    assert_eq!(joined.hash(), w.hash(), "{:?}", joined.unlike(&w));
}

#[test]
fn joining_before_or_after_the_wake_and_redelivering_the_tick_agree() {
    let save = WorldSave::from_text(include_str!("corpus/smart/seed-59.plateau")).unwrap();
    let mut session = Session::new(open(save));
    session.hash_every = 1;
    let join = |session: &mut Session, who: &str| {
        let wire = serde_json::to_vec(&session.join(who).unwrap()).unwrap();
        let joining: Joining = serde_json::from_slice(&wire).unwrap();
        let replica = Replica::join(who, &joining, repo(), Limits::default()).unwrap();
        assert_eq!(replica.world.hash(), session.world().hash());
        (replica, joining.seq)
    };
    let (mut ann, before) = join(&mut session, "ann");
    let mut body = Body::of_size(1.7);
    body.feet = [27.0, 0.0, 49.0];
    session.submit(ann.act(&mut body, Action::Join).0).unwrap();
    session.tick(1).unwrap();
    let wire = serde_json::to_vec(&session.since(before).unwrap()).unwrap();
    let lines: Vec<_> = serde_json::from_slice(&wire).unwrap();
    ann.receive(&lines).unwrap();
    ann.receive(&lines).unwrap();

    // Bea catches up from the sleeping seed. Cal opens a fresh checkpoint.
    let (bea, previous) = join(&mut session, "bea");
    assert_eq!(previous, before);
    session.checkpoint_every = 0;
    let (cal, fresh) = join(&mut session, "cal");
    assert_eq!(fresh, session.seq());
    for replica in [ann, bea, cal] {
        assert_eq!(replica.world.hash(), session.world().hash());
        assert_eq!(replica.world.clock, 60);
        let record = replica.world.life(1).unwrap();
        assert_eq!(record.generation, 2);
        assert_eq!(record.value.state, [1, 1, 0]);
        assert_eq!(record.value.wake_at, None);
    }
}

#[test]
fn a_full_tick_defers_in_id_order_and_removal_cancels_the_wake() {
    let mut w = open(garden());
    let mut body = Body::of_size(0.017);
    let ids: Vec<_> = (0..WAKES_PER_TICK + 2)
        .map(|i| place_as(&mut w, &mut body, ["ann", "bea", "cal"][i % 3], "seed", vec![1.0]))
        .collect();
    assert!(w.apply_settled(Actor { id: "ann", body: &mut body }, Action::Remove { id: ids[0] }).is_done());
    frames(&mut w, &mut body, 1, 1);
    assert!(w.life(ids[0]).is_none());
    for id in &ids[1..=WAKES_PER_TICK] {
        assert_eq!(w.life(*id).unwrap().value.form, 2);
    }
    let last = *ids.last().unwrap();
    assert_eq!(w.life(last).unwrap().value.form, 1);
    let mut cold = open(WorldSave::from_text(&w.to_save().to_text()).unwrap());
    frames(&mut cold, &mut body, 1, 1);
    assert_eq!(cold.life(last).unwrap().value.last, 2);
}

#[test]
fn corrupt_state_deadlines_and_references_are_refused_before_reload() {
    let mut w = open(garden());
    let mut body = Body::of_size(1.7);
    plant(&mut w, &mut body, vec![3600.0]);
    let save = w.to_save().to_text();
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("bad-life.plateau");
    for (from, to) in [
        ("[1,0,0]", "[2,0,0]"),
        ("[1,0,0]", "[1,0,0,0]"),
        ("\"form\":1", "\"form\":99"),
        ("\"wake_at\":3600", "\"wake_at\":0"),
        ("life 1 ", "life 9 "),
        ("\"sequence\":1", "\"sequence\":2"),
    ] {
        let damaged = save.replace(from, to);
        assert_ne!(damaged, save);
        std::fs::write(&path, damaged).unwrap();
        assert!(w.reload(&path).is_err(), "{from}");
        assert_eq!(w.to_save().to_text(), save);
    }
}

#[test]
fn removing_and_undoing_a_germinated_seed_never_replants_it() {
    let mut w = open(garden());
    let mut body = Body::of_size(1.7);
    let id = plant(&mut w, &mut body, vec![1.0]);
    assert!(w.runtime.script_memories().is_empty());
    frames(&mut w, &mut body, 1, 1);
    let committed = w.life(id).unwrap().value.clone();
    assert!(w.apply_settled(Actor { id: "ann", body: &mut body }, Action::Remove { id }).is_done());
    assert!(w.life(id).is_none());
    let mut joined = w.checkpoint().unwrap().open(repo(), Limits::default()).unwrap();
    for world in [&mut w, &mut joined] {
        assert!(world.apply_settled(Actor { id: "ann", body: &mut body }, Action::Undo).is_done());
        assert_eq!(world.life(id).unwrap().value, committed);
    }
    assert_eq!(w.hash(), joined.hash());
}

fn press(id: u32, anchor: u32) -> Action {
    Action::Press {
        gaze: Gaze { look: [0.0, -0.8, -0.6], aim: [27.2, 0.1, 48.14], hit: (id, anchor), using: true },
    }
}

fn check_light(world: &World, id: u32, on: bool, charge: u64, due: Option<u64>) {
    let life = &world.life(id).unwrap().value;
    assert_eq!((life.form, life.stock, life.wake_at), (if on { 2 } else { 1 }, charge, due));
    assert_eq!(world.scene.lights.contains_key(&(id, 1)), on);
    assert_eq!(world.runtime.local_scene_of(id).unwrap().lights.len(), usize::from(on));
    if on {
        let local = world.runtime.local_scene_of(id).unwrap().lights[0];
        assert_eq!(world.scene.lights[&(id, 1)], world.find(id).unwrap().transform().transform_light(local));
    }
}

#[test]
fn the_work_lamp_sleeps_without_spending_and_its_last_charge_is_final() {
    let mut w = open(garden());
    let mut body = Body::of_size(1.7);
    body.feet = [27.2, 0.0, 49.0];
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lamp.jsonl");
    w.set_log(Some(ActionLog::create(&path).unwrap()));
    let id = place(&mut w, &mut body, "lamp", vec![]);
    check_light(&w, id, true, 300, Some(60));
    frames(&mut w, &mut body, 90, 4);
    check_light(&w, id, true, 240, Some(120));
    let before = w.state();
    let ps = state_of(&body);
    let answer = w.interact(Actor { id: "ann", body: &mut body }, &ps, id, 1);
    assert!(answer[0].said.as_deref().unwrap().contains("210 mJ"), "{answer:?}");
    check_light(&w, id, false, 210, None);
    let off = w.state();
    let mut saved = w.to_save();
    saved.seal(repo()).unwrap();
    let example = include_str!("corpus/smart/lamp-off.plateau");
    assert_eq!(saved.to_text(), example);
    let mut cold = open(WorldSave::from_text(example).unwrap());
    check_light(&cold, id, false, 210, None);
    let mut joined = w.checkpoint().unwrap().open(repo(), Limits::default()).unwrap();
    assert_eq!(w.hash(), joined.hash());
    for world in [&mut w, &mut cold, &mut joined] {
        frames(world, &mut body, 60, 3);
        check_light(world, id, false, 210, None);
        let outcome = world.apply(Actor { id: "ann", body: &mut body }, press(id, 1));
        assert!(outcome.is_done(), "{outcome:?}");
        check_light(world, id, true, 210, Some(210));
        frames(world, &mut body, 180, 4);
        check_light(world, id, true, 30, Some(360));
        frames(world, &mut body, 30, 1);
        check_light(world, id, false, 0, None);
        let empty = world.life(id).unwrap().clone();
        let outcome = world.apply(Actor { id: "ann", body: &mut body }, press(id, 1));
        assert!(matches!(outcome, Outcome::Denied(ref why) if why.contains("exhausted")), "{outcome:?}");
        assert_eq!(world.life(id), Some(&empty));
    }
    w.set_log(None);
    assert_eq!(w.hash(), joined.hash());
    let mut replayed = open(garden());
    replay(&mut replayed, &ActionLog::read(&path).unwrap()).unwrap();
    assert_eq!(w.to_save().to_text(), replayed.to_save().to_text());
    check_light(&replayed, id, false, 0, None);
    w.restore(&before).unwrap();
    check_light(&w, id, true, 240, Some(120));
    w.restore(&off).unwrap();
    check_light(&w, id, false, 210, None);
}

#[test]
fn the_switch_must_exist_and_be_within_the_actual_characters_reach() {
    let mut w = open(garden());
    let mut body = Body::of_size(1.7);
    body.feet = [27.2, 0.0, 49.0];
    let id = place(&mut w, &mut body, "lamp", vec![]);
    let unchanged = w.life(id).cloned();
    let wrong = w.apply(Actor { id: "ann", body: &mut body }, press(id, 2));
    assert!(matches!(wrong, Outcome::Denied(_)));
    body.feet[2] += 12.0;
    let far = w.apply(Actor { id: "ann", body: &mut body }, press(id, 1));
    assert!(matches!(far, Outcome::Denied(ref why) if why.contains("reach")));
    // From behind the lamp the solid shade blocks the switch.
    body.feet[2] = 47.7;
    let blocked = w.apply(Actor { id: "ann", body: &mut body }, press(id, 1));
    assert!(matches!(blocked, Outcome::Denied(ref why) if why.contains("obstructed")), "{blocked:?}");
    assert_eq!(w.life(id), unchanged.as_ref());
    check_light(&w, id, true, 300, Some(60));
    let save = w.to_save().to_text();
    for (from, to) in [("\"stock\":300", "\"stock\":301"), ("\"wake_at\":60", "\"wake_at\":61")] {
        let corrupted = save.replace(from, to);
        assert_ne!(corrupted, save);
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("bad-light.plateau");
        std::fs::write(&path, corrupted).unwrap();
        assert!(w.reload(&path).is_err());
        assert_eq!(w.to_save().to_text(), save);
        check_light(&w, id, true, 300, Some(60));
    }
}

fn lamp_before_deadline() -> (World, Body, u32) {
    let mut world = open(garden());
    let mut body = Body::of_size(1.7);
    body.feet = [27.2, 0.0, 49.0];
    let id = place(&mut world, &mut body, "lamp", vec![]);
    frames(&mut world, &mut body, 59, 4);
    (world, body, id)
}

fn check_cancelled(world: &World, id: u32) {
    check_light(world, id, false, 240, None);
    let lamp = world.life(id).unwrap();
    // A wake followed by a press would look identical but advance both counters.
    assert_eq!((lamp.generation, lamp.value.last, lamp.sequence), (2, 60, None));
    assert!(world.to_save().to_text().contains(&format!("clock {} 2\n", world.clock)));
}

#[test]
fn the_only_due_wake_loses_to_a_press_on_its_tick() {
    let (world, mut body, id) = lamp_before_deadline();
    let mut session = Session::new(world);
    session.hash_every = 1;
    let mut ann = Replica::join("ann", &session.join("ann").unwrap(), repo(), Limits::default()).unwrap();
    let mut bea = Replica::join("bea", &session.join("bea").unwrap(), repo(), Limits::default()).unwrap();
    let asked = ann.act(&mut body, press(id, 1)).0;
    session.tick_with_inputs(1, |submit| {
        assert!(submit(asked.clone()).is_some());
        assert!(submit(asked).is_none());
    }).unwrap();
    let lines = session.since(0).unwrap();
    assert_eq!(lines.iter().map(|l| l.action.name()).collect::<Vec<_>>(), ["begin_tick", "press", "tick"]);
    assert_eq!(session.world().clock, 60);
    check_cancelled(session.world(), id);

    // A packet boundary can fall between any two lines, even inside the tick.
    ann.receive(&lines[..1]).unwrap();
    let mut mid = ann.world.checkpoint().unwrap().open(repo(), Limits::default()).unwrap();
    assert_eq!(mid.hash(), ann.world.hash());
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lamp-boundary.plateau");
    assert!(mid.save(&path).unwrap_err().to_string().contains("finish the current tick"));
    let snapshot = mid.state();
    for line in &lines[1..] {
        assert_eq!(mid.apply_as(&line.player, line.action.clone()), line.outcome);
    }
    assert_eq!(mid.hash(), session.world().hash());
    mid.save(&path).unwrap();
    check_cancelled(&open(WorldSave::load(&path).unwrap()), id);
    mid.restore(&snapshot).unwrap();
    assert_eq!(mid.hash(), ann.world.hash());
    for replica in [&mut ann, &mut bea] {
        replica.receive(&lines).unwrap();
        replica.receive(&lines).unwrap();
        check_cancelled(&replica.world, id);
        assert_eq!(replica.world.hash(), session.world().hash());
    }
}

#[test]
fn a_solo_press_keeps_its_target_and_precedes_the_first_wake_in_a_grouped_frame_and_replay() {
    let (mut world, mut body, id) = lamp_before_deadline();
    let mut replayed = world.checkpoint().unwrap().open(repo(), Limits::default()).unwrap();
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lamp-deadline.jsonl");
    world.set_log(Some(ActionLog::create(&path).unwrap()));
    let Action::Press { gaze } = press(id, 1) else { unreachable!() };
    let mut inputs = vec![gaze];
    let ps = state_of(&body);
    world.tick_with_presses(0.5 / 60.0, Actor { id: "ann", body: &mut body }, &ps, gaze.hit, &mut inputs);
    assert_eq!(inputs, [gaze]);
    assert_eq!(world.clock, 59);
    let effects = world.tick_with_presses(3.5 / 60.0, Actor { id: "ann", body: &mut body }, &ps, (0, 0), &mut inputs);
    assert!(inputs.is_empty());
    assert!(effects[0].said.as_deref().unwrap().contains("240 mJ"));
    assert_eq!(world.clock, 63);
    check_cancelled(&world, id);
    world.set_log(None);
    replay(&mut replayed, &ActionLog::read(&path).unwrap()).unwrap();
    check_cancelled(&replayed, id);
    let mut expected = world.to_save();
    expected.seal(repo()).unwrap();
    assert_eq!(replayed.to_save().to_text(), expected.to_text());
}

#[test]
fn a_refused_press_leaves_the_wake_due_and_two_valid_presses_run_in_order() {
    for anchors in [&[2][..], &[1, 1][..]] {
        let (world, mut body, id) = lamp_before_deadline();
        let mut session = Session::new(world);
        let mut ann = Replica::join("ann", &session.join("ann").unwrap(), repo(), Limits::default()).unwrap();
        session.tick_with_inputs(3, |submit| {
            for &anchor in anchors {
                submit(ann.act(&mut body, press(id, anchor)).0).unwrap();
            }
        }).unwrap();
        let lines = session.since(0).unwrap();
        assert_eq!(lines.len(), anchors.len() + 2);
        if anchors.len() == 1 {
            assert!(matches!(lines[1].outcome, Outcome::Denied(_)));
        } else {
            assert!(lines[1].outcome.said().unwrap().contains("off"));
            assert!(lines[2].outcome.said().unwrap().contains("on"));
        }
        let world = session.world();
        assert_eq!(world.clock, 62);
        check_light(world, id, true, 240, Some(120));
        let lamp = world.life(id).unwrap();
        assert_eq!((lamp.generation, lamp.value.last, lamp.sequence), (1 + anchors.len() as u64, 60, Some(2)));
        ann.receive(&lines).unwrap();
        assert_eq!(ann.world.hash(), world.hash());
    }
}

#[test]
fn a_cancelled_wake_leaves_the_owners_last_slot_for_another_placement() {
    let mut world = open(garden());
    let mut body = Body::of_size(1.7);
    body.feet = [27.2, 0.0, 49.0];
    let id = place(&mut world, &mut body, "lamp", vec![]);
    let seeds: Vec<_> = (0..WAKES_PER_OWNER).map(|_| plant(&mut world, &mut body, vec![60.0])).collect();
    frames(&mut world, &mut body, 59, 4);
    let Action::Press { gaze } = press(id, 1) else { unreachable!() };
    let ps = state_of(&body);
    world.tick_with_presses(1.0 / 60.0, Actor { id: "ann", body: &mut body }, &ps, gaze.hit, &mut vec![gaze]);
    check_light(&world, id, false, 240, None);
    for seed in seeds {
        assert_eq!(world.life(seed).unwrap().value.last, 60);
    }
}

#[test]
fn a_press_can_replace_a_due_wake_and_retransmission_cannot_bill_two_clients_twice() {
    // The global limit leaves the last wake due at the boundary. A press
    // sequenced here must settle that interval exactly once and cancel it.
    let mut world = open(garden());
    let mut body = Body::of_size(1.7);
    for i in 0..WAKES_PER_TICK {
        place_as(&mut world, &mut body, ["bea", "cal"][i % 2], "seed", vec![60.0]);
    }
    let id = place(&mut world, &mut body, "lamp", vec![]);
    let at = world.find(id).unwrap().pos;
    body.feet = [at[0] as f64, 0.0, at[2] as f64 + 1.0];
    frames(&mut world, &mut body, 59, 4);
    let mut session = Session::new(world);
    session.hash_every = 1;
    let mut ann = Replica::join("ann", &session.join("ann").unwrap(), repo(), Limits::default()).unwrap();
    let mut bea = Replica::join("bea", &session.join("bea").unwrap(), repo(), Limits::default()).unwrap();
    session.submit(ann.act(&mut body, Action::Join).0).unwrap();
    session.tick(1).unwrap();
    let due = session.since(0).unwrap();
    ann.receive(&due).unwrap();
    bea.receive(&due).unwrap();
    check_light(session.world(), id, true, 300, Some(60));
    let asked = ann.act(&mut body, press(id, 1)).0;
    session.submit(asked.clone()).unwrap();
    assert!(session.submit(asked).is_none());
    check_light(session.world(), id, false, 240, None);
    assert_eq!(session.world().life(id).unwrap().generation, 2);
    session.tick(1).unwrap();
    let all = session.since(0).unwrap();
    for replica in [&mut ann, &mut bea] {
        replica.receive(&all).unwrap();
        replica.receive(&all).unwrap();
        check_light(&replica.world, id, false, 240, None);
        assert_eq!(replica.world.hash(), session.world().hash());
    }
}

#[test]
fn an_unlit_lamp_stays_dark_when_moved_removed_and_put_back() {
    let mut w = open(WorldSave::from_text(include_str!("corpus/smart/lamp-off.plateau")).unwrap());
    let mut body = Body::of_size(1.7);
    body.feet = [27.2, 0.0, 49.0];
    let mut tf = w.find(1).unwrap().transform();
    tf.pos[0] += 1.0;
    assert!(w.relocate_placed(1, tf, None));
    check_light(&w, 1, false, 210, None);
    let second = place(&mut w, &mut body, "lamp", vec![]);
    check_light(&w, second, true, 300, Some(150));
    assert!(w.apply_settled(Actor { id: "ann", body: &mut body }, Action::Remove { id: 1 }).is_done());
    assert!(w.apply_settled(Actor { id: "ann", body: &mut body }, Action::Undo).is_done());
    check_light(&w, 1, false, 210, None);
    check_light(&w, second, true, 300, Some(150));
}

#[test]
fn one_owners_backlog_cannot_block_a_neighbour_or_lose_priority_on_restart() {
    let mut w = open(garden());
    let mut body = Body::of_size(1.7);
    // Lower ID but later deadline than all of Ann's other seeds.
    let newer = plant(&mut w, &mut body, vec![2.0]);
    let old: Vec<_> = (0..2 * WAKES_PER_OWNER).map(|_| plant(&mut w, &mut body, vec![1.0])).collect();
    let neighbour = place_as(&mut w, &mut body, "bea", "seed", vec![1.0]);
    let deferred = w.life(old[WAKES_PER_OWNER]).unwrap().clone();
    frames(&mut w, &mut body, 1, 1);
    assert_eq!(w.life(neighbour).unwrap().value.last, 1);
    assert_eq!(w.life(old[WAKES_PER_OWNER]), Some(&deferred));
    for (i, &id) in old.iter().enumerate() {
        assert_eq!(w.life(id).unwrap().value.last, u64::from(i < WAKES_PER_OWNER));
    }

    let before = w.state();
    let mut cold = open(WorldSave::from_text(&w.to_save().to_text()).unwrap());
    let mut joined = w.checkpoint().unwrap().open(repo(), Limits::default()).unwrap();
    frames(&mut w, &mut body, 2, 2);
    w.restore(&before).unwrap();
    for world in [&mut w, &mut cold, &mut joined] {
        frames(world, &mut body, 1, 1);
        assert_eq!(world.life(newer).unwrap().value.wake_at, Some(2));
        for &id in &old[WAKES_PER_OWNER..] {
            assert_eq!(world.life(id).unwrap().value.last, 2);
        }
        frames(world, &mut body, 1, 1);
        assert_eq!(world.life(newer).unwrap().value.last, 3);
    }
    assert_eq!(w.hash(), joined.hash());
    assert_eq!(w.to_save().to_text(), cold.to_save().to_text());
}

#[test]
fn a_transfer_moves_the_original_wake_to_the_new_owners_allowance() {
    let mut world = open(garden());
    let mut body = Body::of_size(1.7);
    for _ in 0..WAKES_PER_OWNER {
        plant(&mut world, &mut body, vec![1.0]);
    }
    let id = plant(&mut world, &mut body, vec![1.0]);
    let record = world.life(id).cloned();
    world.unrelate(&Relation::owned_by(id, "ann"));
    world.relate(Relation::owned_by(id, "bea"));
    assert_eq!(world.life(id), record.as_ref());
    let mut cold = open(WorldSave::from_text(&world.to_save().to_text()).unwrap());
    for w in [&mut world, &mut cold] {
        frames(w, &mut body, 1, 1);
        assert_eq!(w.life(id).unwrap().value.last, 1);
    }
    assert_eq!(world.to_save().to_text(), cold.to_save().to_text());
}

#[test]
#[ignore = "local timing of scheduled WASM work, independent of simulation decisions"]
fn measure_scheduled_work() {
    use std::time::Instant;

    for name in ["seed", "lamp", "water-gauge"] {
        let mut world = open(garden());
        let mut body = Body::of_size(1.7);
        for i in 0..WAKES_PER_TICK {
            place_as(&mut world, &mut body, ["ann", "bea"][i % 2], name, vec![]);
        }
        frames(&mut world, &mut body, 59, 4);
        let before = world.state();
        let mut times = Vec::new();
        let mut counts = None;
        for _ in 0..51 {
            world.restore(&before).unwrap();
            let start = Instant::now();
            let (outcome, work) = plateau_engine::wasm::life::measure(|| {
                world.apply(Actor { id: "ann", body: &mut body }, Action::Advance { ticks: 1 })
            });
            times.push(start.elapsed());
            assert_eq!(work.sample_points, if name == "water-gauge" { 16 * WAKES_PER_TICK as u64 } else { 0 });
            assert_eq!(*counts.get_or_insert(work), work);
            assert!(outcome.is_done());
            for id in 1..=WAKES_PER_TICK as u32 {
                assert_eq!(world.life(id).unwrap().value.last, 60);
            }
        }
        times.sort();
        println!("{name}: {WAKES_PER_TICK} wakes, median {:?}, p95 {:?}, {:?}", times[25], times[48], counts.unwrap());
    }
}

#[test]
fn more_owners_than_slots_and_unowned_objects_follow_the_same_order_as_a_full_scan() {
    use std::collections::BTreeMap;

    let mut world = open(garden());
    let mut body = Body::of_size(1.7);
    let mut waiting = Vec::new();
    for i in 0..(2 * WAKES_PER_TICK + WAKES_PER_OWNER) {
        let owner = format!("p{i}");
        let due = if i < WAKES_PER_OWNER + 1 { 1 } else { 1 + (i % 2) as u64 };
        let id = place_as(&mut world, &mut body, &owner, "seed", vec![due as f32]);
        if i < WAKES_PER_OWNER + 1 {
            world.unrelate(&Relation::owned_by(id, &owner));
        }
        waiting.push((due, id, world.owner_of(id).map(str::to_owned)));
    }
    waiting.sort();
    for tick in 1..=4 {
        let mut counts = BTreeMap::new();
        let mut served = 0;
        frames(&mut world, &mut body, 1, 1);
        waiting.retain(|(due, id, owner)| {
            let count = counts.entry(owner.clone()).or_insert(0);
            let record = world.life(*id).unwrap();
            if *due <= tick && served < WAKES_PER_TICK && *count < WAKES_PER_OWNER {
                served += 1;
                *count += 1;
                assert_eq!(record.value.last, tick, "placement {id}");
                false
            } else {
                assert_eq!(record.value.wake_at, Some(*due), "placement {id}");
                true
            }
        });
    }
    assert!(waiting.is_empty());
}

#[test]
fn the_switch_and_drying_wick_cancel_both_deadlines_in_solo_replay_and_a_session() {
    let mut world = open(garden());
    let mut body = Body::of_size(1.7);
    body.feet = [27.2, 0.0, 49.0];
    let lamp = place(&mut world, &mut body, "lamp", vec![]);
    let wick = world.next_id;
    let wet = Action::Place {
        module: "elements/modules/wick.wasm".into(),
        pos: [22.0, -0.61, 41.0], yaw: 0.0, rot: None, scale: 1.0,
        fitted: false, opening: None, seed: Some(1), params: vec![],
    };
    assert!(world.apply_settled(Actor { id: "ann", body: &mut body }, wet).is_done());
    frames(&mut world, &mut body, 59, 4);
    assert_eq!(world.life(wick).unwrap().value.wake_at, Some(60));
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let path = dir.join("wick-59.plateau");
    let log = dir.join("wick-dry.jsonl");
    world.save(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), include_str!("corpus/smart/wick-59.plateau"));
    let mut replayed = open(WorldSave::load(&path).unwrap());
    world.set_log(Some(ActionLog::create(&log).unwrap()));
    body.feet = [22.0, -0.3, 42.0];
    for action in [Action::Grab { id: wick }, Action::Drop { pos: [22.0, 0.0, 44.0], rot: [0.0, 0.0, 0.0, 1.0] }] {
        let out = world.apply_settled(Actor { id: "ann", body: &mut body }, action);
        assert!(out.is_done(), "{out:?}");
    }
    assert_eq!(world.life(wick).unwrap().immersion.unwrap().check_at, Some(60));
    let mut session = Session::new(world.checkpoint().unwrap().open(repo(), Limits::default()).unwrap());
    session.hash_every = 1;
    let mut ann = Replica::join("ann", &session.join("ann").unwrap(), repo(), Limits::default()).unwrap();
    body.feet = [27.2, 0.0, 49.0];
    let asked = ann.act(&mut body, press(lamp, 1)).0;
    session.tick_with_inputs(1, |submit| { submit(asked); }).unwrap();
    let lines = session.since(0).unwrap();
    ann.receive(&lines[..2]).unwrap();
    assert_eq!(ann.world.life(wick).unwrap().value.form, 2);
    check_light(&ann.world, lamp, false, 240, None);
    ann.receive(&lines).unwrap();
    ann.receive(&lines).unwrap();
    assert_eq!(ann.world.hash(), session.world().hash());

    let Action::Press { gaze } = press(lamp, 1) else { unreachable!() };
    let ps = state_of(&body);
    world.tick_with_presses(4.0 / 60.0, Actor { id: "ann", body: &mut body }, &ps, gaze.hit, &mut vec![gaze]);
    world.set_log(None);
    assert_eq!(std::fs::read_to_string(&log).unwrap(), include_str!("corpus/smart/wick-dry.jsonl"));
    replay(&mut replayed, &ActionLog::read(&log).unwrap()).unwrap();
    // (A save says besides where those in the world stood.)
    let stood = replayed.to_save().stood;
    assert_eq!(WorldSave { stood, ..world.to_save() }.to_text(), replayed.to_save().to_text());
    for w in [&world, &replayed, session.world()] {
        check_light(w, lamp, false, 240, None);
        let r = w.life(wick).unwrap();
        assert_eq!((r.value.form, r.value.last, r.value.wake_at, r.generation), (1, 60, None, 2));
        assert_eq!(r.value.state, [1, 0, 0]);
        assert_eq!(r, ann.world.life(wick).unwrap());
    }
}

fn wicks_on_lawn(owners: &[&str]) -> (World, Body) {
    let mut world = open(garden());
    let mut body = Body::of_size(1.7);
    body.feet = [27.0, 0.0, 49.0];
    for owner in owners {
        place_as(&mut world, &mut body, owner, "wick", vec![]);
    }
    // A wick settling from its placement pose compares once.
    frames(&mut world, &mut body, 4, 4);
    (world, body)
}

fn flood_lawn(world: &mut World) {
    use plateau_engine::edit::Shape;
    use plateau_engine::live::Invalidation;
    use plateau_engine::water::{WaterBasin, WaterBody, WaterLog};
    let center = [30.0, 0.1, 48.0];
    let basin = WaterBasin { center, shape: Shape::Box { half: [3.0, 0.5, 0.3], round: 0.0 }, pad: 0.0 };
    let water = WaterLog::from_bodies(vec![WaterBody {
        id: 1, level: 0.5, seed_point: center, basins: vec![basin], author: None,
    }]).unwrap();
    let bounds = world.water.diff_bounds(&water);
    world.water = std::sync::Arc::new(water);
    world.commit(Invalidation::Some { edits: vec![], bounds: vec![], water: bounds });
}

#[test]
fn a_flood_shares_the_wake_limits_and_keeps_deferred_checks_in_order() {
    use plateau_engine::wasm::life::measure;
    let mut owners = vec!["ann"; 10];
    owners.extend(["bea"; 8]);
    owners.push("cal");
    let (mut world, mut body) = wicks_on_lawn(&owners);
    flood_lawn(&mut world);
    let at = world.clock + 1;
    let (_, first) = measure(|| frames(&mut world, &mut body, 1, 1));
    assert_eq!(first.sample_points, 16);
    for id in 1..=19 {
        let record = world.life(id).unwrap();
        let deferred = matches!(id, 9 | 10 | 19);
        assert_eq!(record.immersion.unwrap().check_at, deferred.then_some(at));
        assert_eq!(record.value.form, if deferred { 1 } else { 2 });
    }
    let mut cold = open(world.to_save());
    for w in [&mut world, &mut cold] {
        let (_, second) = measure(|| frames(w, &mut body, 1, 1));
        assert_eq!(second.sample_points, 3);
        for id in 1..=19 {
            let committed = at + u64::from(matches!(id, 9 | 10 | 19));
            let record = w.life(id).unwrap();
            assert_eq!((record.generation, record.value.last, record.value.wake_at), (2, committed, Some(committed + 60)));
        }
        let (_, idle) = measure(|| frames(w, &mut body, 58, 4));
        assert_eq!(idle.sample_points, 0);
    }
    assert_eq!(world.to_save().to_text(), cold.to_save().to_text());
}

#[test]
#[ignore = "local timing of water invalidation and delivery"]
fn measure_immersion_work() {
    use plateau_engine::wasm::life::measure;
    use std::time::Instant;
    let (mut world, mut body) = wicks_on_lawn(&["ann", "bea"].repeat(8));
    let before = world.state();
    let mut detection = Vec::new();
    let mut delivery = Vec::new();
    let mut counts = None;
    for _ in 0..51 {
        world.restore(&before).unwrap();
        let start = Instant::now();
        let (_, detect) = measure(|| flood_lawn(&mut world));
        detection.push(start.elapsed());
        let start = Instant::now();
        let (_, deliver) = measure(|| frames(&mut world, &mut body, 1, 1));
        delivery.push(start.elapsed());
        assert_eq!(detect, Default::default());
        assert_eq!(deliver.sample_points, 16);
        assert_eq!(*counts.get_or_insert(deliver), deliver);
        for id in 1..=16 {
            assert_eq!(world.life(id).unwrap().value.form, 2);
        }
    }
    for (name, mut times) in [("flood and invalidate", detection), ("deliver", delivery)] {
        times.sort();
        println!("{name}: median {:?}, p95 {:?}", times[25], times[48]);
    }
    println!("16 edges: {:?}", counts.unwrap());
}
