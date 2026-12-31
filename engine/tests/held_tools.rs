//! I5: a tool in a hand. One author's shovel to look at, another's that digs, a third's whose handle
//! and blade come apart, each upgraded where it is held; a saw no one had in mind; and characters who
//! know nothing of any of them.
mod guest;

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, SculptTarget, World, projects, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::session::{Replica, Session};
use plateau_engine::Limits;

const SHOVEL_1: &str = "elements/modules/shovel-1.wasm";
const SHOVEL_2: &str = "elements/modules/shovel-2.wasm";
const SHOVEL_3: &str = "elements/modules/shovel.wasm";
const SAW: &str = "elements/modules/saw.wasm";
const PLAIN: &str = "characters/modules/plain-person.wasm";
const STRONG: &str = "characters/modules/strong-person.wasm";
/// Where the hole of the design is.
const HOLE: [f32; 3] = [24.0, 0.0, 25.4];
/// What the step takes: three strokes of thirty ticks.
const TICKS: u32 = 90;

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

/// A folder with the carried modules these tests use and the two earlier shovels.
fn root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("held-tools");
        for m in ["areas/modules/garden.wasm", SHOVEL_3, SAW, "elements/modules/log.wasm", PLAIN, STRONG, "characters/modules/nimble-tiny.wasm"] {
            std::fs::create_dir_all(dir.join(m).parent().unwrap()).unwrap();
            std::fs::copy(repo().join(m), dir.join(m)).unwrap();
        }
        guest::build_element(&dir, "shovel-1", include_str!("corpus/tools/shovel-1.rs"));
        guest::build_element(&dir, "shovel-2", include_str!("corpus/tools/shovel-2.rs"));
        dir
    })
}

fn open(save: WorldSave) -> World {
    World::open(save, None, root(), Limits::default(), ModuleCheck::Strict, 1.7).unwrap().0
}

fn garden() -> World {
    let mut save = WorldSave::new("Tools", 1, vec![]);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 1 });
    open(save)
}

fn body() -> Body {
    Body { feet: [24.0, 0.0, 27.0], ..Body::of_size(1.7) }
}

fn act(w: &mut World, who: &str, action: Action) -> Outcome {
    let mut body = w.body_of(who).cloned().unwrap_or_else(body);
    w.apply_settled(Actor { id: who, body: &mut body }, action)
}

#[track_caller]
fn done(w: &mut World, action: Action) -> Vec<u32> {
    match act(w, "ann", action) {
        Outcome::Done(s) => s.added,
        other => panic!("{other:?}"),
    }
}

#[track_caller]
fn denied(w: &mut World, action: Action) -> String {
    match act(w, "ann", action) {
        Outcome::Denied(why) => why,
        other => panic!("expected a refusal: {other:?}"),
    }
}

fn place(module: &str, pos: [f32; 3], params: Vec<f32>) -> Action {
    Action::Place { module: module.into(), pos, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params }
}

fn wait(w: &mut World, ticks: u32) {
    for _ in 0..ticks.div_ceil(4) {
        act(w, "ann", Action::Advance { ticks: 4 });
    }
}

/// A stroke of the edge 1 of `piece` at `at`.
fn stroke(w: &World, piece: u32, at: [f32; 3]) -> Action {
    let eye = w.body_of("ann").cloned().unwrap_or_else(body).eye();
    Action::Use { piece, edge: 1, dir: [0, 1, 2].map(|a| at[a] - eye[a] as f32) }
}

#[track_caller]
fn dig(w: &mut World, (piece, at): (u32, [f32; 3])) -> Vec<u32> {
    let action = stroke(w, piece, at);
    done(w, action)
}

#[track_caller]
fn refused(w: &mut World, (piece, at): (u32, [f32; 3])) -> String {
    let action = stroke(w, piece, at);
    denied(w, action)
}

fn upgrade(w: &mut World, id: u32, module: &str) -> Result<Action, String> {
    let mut body = w.body_of("ann").cloned().unwrap_or_else(body);
    let up = w.try_upgrade(&Actor { id: "ann", body: &mut body }, Some(id), module, &[])?;
    Ok(Action::Upgrade { id: Some(id), module: module.into(), from: up.from, to: up.to, params: up.params })
}

/// A design of ann's with holes to dig at each of `at`, begun.
fn design(w: &mut World, id: u32, at: &[[f32; 3]]) {
    let steps = at.iter().enumerate().map(|(i, &c)| {
        let edit = Edit::carve(Shape::Box { half: [0.35, 0.25, 0.35], round: 0.05 }, c, 0.0, None, 1.7);
        let action = Action::Sculpt { edit, hit: c, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } };
        projects::Step { name: format!("hole-{i}"), delegated: false, cost: projects::Cost { ticks: TICKS, timber: 0, stone: 0 }, work: projects::Work::resolved(&action, None).unwrap() }
    });
    let plan = projects::Plan { id, blueprint: "a".repeat(64), origin: [24000, 0, 25400], turn: 0, size_mm: 1700, timber: 0, stone: 0, steps: steps.collect() };
    done(w, Action::StartProject { plan: plan.into() });
}

/// The worn parts of `id`, each with how much it has done.
fn worn(w: &World, id: u32) -> Vec<(u16, u32)> {
    w.condition(id).map(|c| c.worn.iter().map(|(&k, &v)| (k, v)).collect()).unwrap_or_default()
}

fn depth(w: &mut World, at: [f32; 3]) -> f32 {
    let mut out = Vec::new();
    plateau_engine::Region::sample(&mut w.region, &[[at[0], at[1] - 0.15, at[2]]], 1.7, &mut out).unwrap();
    out[0].distance
}

#[test]
fn a_shovel_by_three_authors_is_upgraded_in_the_hand_and_digs_by_a_design() {
    let log = root().join("shovel.jsonl");
    let mut w = garden();
    let start = w.to_save();
    w.set_log(Some(ActionLog::create(&log).unwrap()));
    done(&mut w, Action::Join);
    done(&mut w, Action::Become { module: PLAIN.into(), params: vec![], seed: Some(1) });
    let shovel = done(&mut w, place(SHOVEL_1, [24.6, 0.0, 26.2], vec![]))[0];
    design(&mut w, 1, &[HOLE, [23.2, 0.0, 25.4]]);

    // The first is only to look at: it is carried, and no hand has hold of it.
    done(&mut w, Action::Grab { id: shovel });
    assert_eq!(w.held_by("ann").unwrap().hold, None);
    assert!(w.edges_in_hand("ann").is_empty());
    let why = refused(&mut w, (shovel, HOLE));
    assert!(why.contains("no grip"), "{why}");

    // The second has a grip and an edge: upgraded in the hands, one of them closes about it.
    let up = upgrade(&mut w, shovel, SHOVEL_2).unwrap();
    done(&mut w, up);
    let hold = w.held_by("ann").unwrap().hold.expect("held by its grip");
    assert_eq!((hold.hand, hold.grip), (1, 1));

    // Not where the design has nothing to dig, and no further than it goes.
    let why = refused(&mut w, (shovel, [25.2, 0.0, 26.0]));
    assert!(why.contains("design"), "{why}");
    let before = depth(&mut w, HOLE);
    dig(&mut w, (shovel, HOLE));
    assert!(matches!({ let again = stroke(&w, shovel, HOLE); act(&mut w, "ann", again) }, Outcome::Unchanged(_)), "one stroke at a time");
    wait(&mut w, 32);
    dig(&mut w, (shovel, HOLE));
    assert_eq!(depth(&mut w, HOLE), before, "two of three strokes dig nothing yet");
    assert_eq!((w.project(1).unwrap().completed(), w.project(1).unwrap().laboured()), (0, 60));
    // A stroke is undone with its wear, and done again.
    let two = worn(&w, shovel);
    done(&mut w, Action::Undo);
    assert_eq!(worn(&w, shovel), [(2, two[0].1 / 2)]);
    assert_eq!(w.project(1).unwrap().laboured(), 30);
    done(&mut w, Action::Redo);
    assert_eq!((worn(&w, shovel), w.project(1).unwrap().laboured()), (two.clone(), 60));
    wait(&mut w, 32);
    dig(&mut w, (shovel, HOLE));
    assert_eq!((w.project(1).unwrap().completed(), w.project(1).unwrap().laboured()), (1, 0));
    assert!(depth(&mut w, HOLE) > 0.05, "the third opens it");
    let old = worn(&w, shovel);
    assert_eq!(old, [(2, two[0].1 / 2 * 3)]);

    // Saved and opened while it is held, the same hand has the same grip.
    let mut w2 = open(WorldSave::from_text(&w.to_save().to_text()).unwrap());
    assert_eq!(w2.held_by("ann").unwrap().hold, Some(hold));
    assert_eq!(w2.to_save().to_text(), w.to_save().to_text());

    // The third comes in two pieces: the wear is the blade's, the handle is new.
    let up = upgrade(&mut w, shovel, SHOVEL_3).unwrap();
    let blade = done(&mut w, up)[0];
    let held = w.held_by("ann").unwrap();
    assert_eq!((held.id, held.with.as_slice(), held.hold), (shovel, &[blade][..], Some(hold)));
    assert_eq!(worn(&w, shovel), []);
    let share = |done: u32, of: u32| f64::from(done) / f64::from(of);
    let (gone, lasts) = w.worn(blade, 2).unwrap();
    assert!((share(gone, lasts) - share(old[0].1, 40_000)).abs() < 1e-4, "{gone} of {lasts}");
    w2 = open(WorldSave::from_text(&w.to_save().to_text()).unwrap());
    assert_eq!((w2.held_by("ann").unwrap().hold, w2.to_save().to_text()), (Some(hold), w.to_save().to_text()));

    // Its blade off, it is carried on and digs no more.
    let second = [23.2, 0.0, 25.4];
    done(&mut w, Action::Unfit { piece: blade });
    assert!(w.held_by("ann").unwrap().with.is_empty());
    assert_eq!(w.held_by("ann").unwrap().hold, Some(hold));
    assert!(w.edges_in_hand("ann").is_empty());
    assert!(refused(&mut w, (shovel, second)).contains("edge"));
    assert!(refused(&mut w, (blade, second)).contains("in your hand"));
    let (socket, plug) = w.socket_for(blade, shovel).unwrap();
    done(&mut w, Action::Fit { piece: blade, host: shovel, socket, plug });
    wait(&mut w, 32);
    dig(&mut w, (blade, second));
    assert_eq!(w.project(1).unwrap().laboured(), 30);
    let after = w.worn(blade, 2).unwrap().0;
    assert!(after > gone && worn(&w, shovel) == [(1, 30)], "each wears by itself: {after} {:?}", worn(&w, shovel));

    // The recording does the same, to the last tick of wear.
    let mut again = open(start);
    replay(&mut again, &ActionLog::read(&log).unwrap()).unwrap();
    assert_eq!(again.hash(), w.hash());
    assert_eq!(format!("{:?}", again.to_save().edits), format!("{:?}", w.to_save().edits));
    assert_eq!((again.worn(blade, 2), worn(&again, shovel)), (w.worn(blade, 2), worn(&w, shovel)));
}

#[test]
fn a_worn_out_blade_digs_no_more_and_another_goes_in() {
    let mut w = garden();
    done(&mut w, Action::Join);
    let made = done(&mut w, place(SHOVEL_3, [24.6, 0.0, 26.2], vec![0.0]));
    let (shovel, old) = (made[0], made[1]);
    let new = done(&mut w, place(SHOVEL_3, [23.6, 0.0, 26.4], vec![1.0]))[0];
    design(&mut w, 1, &[HOLE]);
    // As a save has it that was dug with for hours.
    let mut save = w.to_save().to_text();
    let of = w.worn(old, 2).unwrap().1;
    save.push_str(&format!("condition {old} {{\"worn\":{{\"2\":{of}}}}}\n"));
    w = open(WorldSave::from_text(&save).unwrap());
    done(&mut w, Action::Grab { id: shovel });
    let why = refused(&mut w, (old, HOLE));
    assert!(why.contains("worn out"), "{why}");
    // Another version of it is no new blade.
    assert_eq!(w.worn(old, 2), Some((of, of)));
    done(&mut w, Action::Unfit { piece: old });
    done(&mut w, Action::Fit { piece: new, host: shovel, socket: 1, plug: 1 });
    dig(&mut w, (new, HOLE));
    // A blade that is fitted falls with nothing and is taken off by picking it up.
    done(&mut w, Action::Drop { pos: [24.6, 0.0, 26.2], rot: [0.0, 0.0, 0.0, 1.0] });
    assert_eq!(w.fitted_in(new), Some((shovel, 1)));
    done(&mut w, Action::Grab { id: new });
    done(&mut w, Action::Drop { pos: [23.4, 0.0, 26.0], rot: [0.0, 0.0, 0.0, 1.0] });
    assert_eq!(w.fitted_in(new), None);
}

#[test]
fn what_would_lose_the_grip_or_the_wear_is_refused_and_leaves_all_as_it_was() {
    let mut w = garden();
    done(&mut w, Action::Join);
    let shovel = done(&mut w, place(SHOVEL_2, [24.6, 0.0, 26.2], vec![]))[0];
    design(&mut w, 1, &[HOLE]);
    done(&mut w, Action::Grab { id: shovel });
    let why = upgrade(&mut w, shovel, SHOVEL_1).unwrap_err();
    assert!(why.contains("no such grip"), "{why}");
    dig(&mut w, (shovel, HOLE));
    done(&mut w, Action::Drop { pos: [24.6, 0.0, 26.2], rot: [0.0, 0.0, 0.0, 1.0] });
    let before = w.hash();
    let why = upgrade(&mut w, shovel, SHOVEL_1).unwrap_err();
    assert!(why.contains("as new"), "{why}");
    let why = upgrade(&mut w, shovel, SAW).unwrap_err();
    assert!(why.contains("as new"), "{why}");
    assert_eq!(w.hash(), before);
}

#[test]
fn whoever_has_a_hand_for_its_grip_saws_with_a_saw_they_never_heard_of() {
    for (character, size) in [(None, 1.7), (Some(PLAIN), 1.7), (Some(STRONG), 1.9)] {
        let mut w = garden();
        done(&mut w, Action::Join);
        if let Some(c) = character {
            done(&mut w, Action::Become { module: c.into(), params: vec![size], seed: Some(1) });
        }
        let saw = done(&mut w, place(SAW, [24.6, 0.0, 26.2], vec![]))[0];
        let log = done(&mut w, place("elements/modules/log.wasm", [24.0, 0.0, 25.2], vec![]))[0];
        done(&mut w, Action::Grab { id: saw });
        // It saws no soil.
        let why = refused(&mut w, (saw, [25.0, 0.0, 26.2]));
        assert!(why.contains("ground"), "{why}");
        let at = w.find(log).unwrap().pos;
        let pieces = dig(&mut w, (saw, [at[0] + 0.3, at[1] + 0.1, at[2]]));
        assert!(pieces.len() >= 2 && w.find(log).is_none(), "{pieces:?}");
        assert!(w.worn(saw, 1).unwrap().0 > 0);
        // What it is tied to its holder by is no one's name: a tiny one's hand does not close about it.
        done(&mut w, Action::Drop { pos: [24.6, 0.0, 26.4], rot: [0.0, 0.0, 0.0, 1.0] });
    }
    let mut w = garden();
    done(&mut w, Action::Join);
    let saw = done(&mut w, place(SAW, [24.0, 0.0, 26.2], vec![]))[0];
    let mut save = w.to_save();
    save.seal(root()).unwrap();
    done(&mut w, Action::Become { module: "characters/modules/nimble-tiny.wasm".into(), params: vec![0.8], seed: Some(1) });
    if act(&mut w, "ann", Action::Grab { id: saw }).is_done() {
        assert_eq!(w.held_by("ann").unwrap().hold, None);
    }
}

#[test]
fn every_replica_and_a_late_joiner_have_the_same_hold_and_the_same_wear() {
    let mut w = garden();
    let shovel = done(&mut w, place(SHOVEL_3, [24.6, 0.0, 26.2], vec![0.0]))[0];
    let blade = w.goes_along(shovel)[0];
    let mut session = Session::new(w);
    session.hash_every = 1;
    let mut ann = Replica::join("ann", &session.join("ann").unwrap(), root(), Limits::default()).unwrap();
    let mut me = body();
    let mut do_it = |session: &mut Session, ann: &mut Replica, action: Action| {
        let (asked, guess) = ann.act(&mut me, action);
        if let Some(g) = guess {
            assert!(g.is_done(), "{g:?}");
        }
        session.submit(asked);
        session.tick(4).unwrap();
        ann.receive(&session.since(0).unwrap()).unwrap();
        assert_eq!(ann.world.hash(), session.world().hash());
    };
    do_it(&mut session, &mut ann, Action::Join);
    let mut plan = garden();
    design(&mut plan, 9, &[HOLE]);
    let plan = plan.project(9).unwrap().plan.clone();
    do_it(&mut session, &mut ann, Action::StartProject { plan });
    do_it(&mut session, &mut ann, Action::Grab { id: shovel });
    let go = stroke(&ann.world, blade, HOLE);
    do_it(&mut session, &mut ann, go);
    assert_eq!(session.world().project(9).unwrap().laboured(), 30);
    let bea = Replica::join("bea", &session.join("bea").unwrap(), root(), Limits::default()).unwrap();
    assert_eq!(bea.world.hash(), session.world().hash());
    assert_eq!(bea.world.held_by("ann"), session.world().held_by("ann"));
    assert_eq!(bea.world.worn(blade, 2), session.world().worn(blade, 2));
    assert!(bea.world.worn(blade, 2).unwrap().0 > 0);
}

#[test]
fn what_someone_who_is_not_there_held_is_put_down_before_others_come() {
    let mut w = garden();
    done(&mut w, Action::Become { module: PLAIN.into(), params: vec![], seed: Some(1) });
    let shovel = done(&mut w, place(SHOVEL_3, [24.6, 0.0, 26.2], vec![0.0]))[0];
    let blade = w.goes_along(shovel)[0];
    done(&mut w, Action::Grab { id: shovel });
    let mut w = open(WorldSave::from_text(&w.to_save().to_text()).unwrap());
    assert!(w.held_by("ann").is_some());
    w.put_down_for_the_absent();
    assert!(w.held_by("ann").is_none() && !w.is_held(blade));
    let at = w.find(shovel).unwrap().pos;
    let away = [0, 2].map(|k| at[k] - body().feet[k] as f32);
    assert!(away[0].hypot(away[1]) < 2.0 && w.stands(shovel), "{at:?}");
    // Back again, she takes it up where it lies.
    done(&mut w, Action::Grab { id: shovel });
    assert!(w.held_by("ann").unwrap().hold.is_some());
}
