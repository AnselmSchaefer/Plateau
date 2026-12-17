//! I1. Only the compiled seed knows what the three bytes mean.
use plateau_engine::body::Body;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, World, lives::WAKES_PER_TICK, replay};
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
    let id = world.next_id;
    let action = Action::Place {
        module: "elements/modules/seed.wasm".into(),
        pos: [27.0 + id as f32 * 0.2, 0.0, 48.0],
        yaw: 0.0,
        rot: None,
        scale: 1.0,
        fitted: false,
        opening: None,
        seed: Some(u64::from(id)),
        params,
    };
    let outcome = world.apply_settled(Actor { id: "ann", body }, action);
    assert!(outcome.is_done(), "{outcome:?}");
    id
}

fn frames(world: &mut World, body: &mut Body, count: u32, group: u32) {
    let feet = body.feet.map(|x| x as f32);
    let ps = PlayerState {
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
    };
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
    let ids: Vec<_> = (0..WAKES_PER_TICK + 2).map(|_| plant(&mut w, &mut body, vec![1.0])).collect();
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
