//! Phase P (`WORLD_PLAN.md`): one way things move. The pond's raft, started by a script, is swept
//! by the world and stopped at the rock's shelf, carrying the person aboard; a log on a rowed
//! boat goes with it and is left at a stone too low to pass under; what falls meets the raft; a
//! wall sculpted across the raft's way stops it; and a session riding the raft replays bit for bit.

use std::path::PathBuf;

use plateau_engine::body::{Body, Intent};
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::graph::{Node, Relation};
use plateau_engine::live::{Action, ActionLog, Actor, MOST_DRIVE_TICKS, Mover, Outcome, SETTLE_TICKS, SculptTarget, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::{Limits, Material, PlayerState, laws};

const PERSON: f32 = 1.7;
const RAFT: Mover = Mover::Object { owner: 0, id: 100 };
const HZ: f32 = 60.0;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("moves").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn pond_save() -> WorldSave {
    let mut save = WorldSave::new("The pond, sketched", 7, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "made/pond-sketched/area.wasm".into(), seed: 7 }];
    save
}

fn garden_save() -> WorldSave {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
    save
}

fn open(save: WorldSave) -> World {
    World::open(save, None, &repo_root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn act(world: &mut World, body: &mut Body, action: Action) -> Outcome {
    world.apply_settled(Actor { id: "local", body }, action)
}

fn done(o: Outcome) -> plateau_engine::live::Summary {
    match o {
        Outcome::Done(s) => s,
        other => panic!("not done: {other:?}"),
    }
}

fn player(body: &Body, target: u32) -> PlayerState {
    let feet = body.feet.map(|c| c as f32);
    let eye = body.eye().map(|c| c as f32);
    PlayerState { feet, eye, look: [0.0, -0.3, -1.0], velocity: body.velocity, size: body.size, grounded: body.on.is_some(), holding_use: false, target, aim: feet, spin: [0.0; 3] }
}

/// A frame as the window runs it: the scripts on the world's clock, then the body stepped.
fn frame(world: &mut World, body: &mut Body) {
    let ps = player(body, 0);
    world.tick(1.0 / HZ, Actor { id: "local", body: &mut *body }, &ps, 0, 0);
    body.step(&mut world.combined(), Intent::default(), 1.0 / HZ).unwrap();
}

fn raft_pos(world: &World) -> [f32; 3] {
    world.pose_of(RAFT).unwrap().pos
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// A person standing on the raft, as it was moored.
fn aboard(world: &mut World) -> Body {
    let at = raft_pos(world);
    let mut body = Body::standing(&mut world.combined(), [at[0] as f64 + 0.3, at[1] as f64 + 2.0, at[2] as f64 + 0.2], PERSON).unwrap();
    for _ in 0..30 {
        body.step(&mut world.combined(), Intent::default(), 1.0 / HZ).unwrap();
    }
    assert_eq!(world.standing_on(body.feet, body.size), Some(RAFT), "the person stands on the raft at {:?}", body.feet);
    body
}

/// `F` on the raft.
fn push_off(world: &mut World, body: &mut Body) {
    assert!(act(world, body, Action::Interact { at: body.feet.map(|c| c as f32) }).is_done());
    let ps = player(body, 100);
    let said: Vec<String> = world.interact(Actor { id: "local", body: &mut *body }, &ps, 0, 100).into_iter().filter_map(|a| a.said).collect();
    assert!(said.iter().any(|s| s.contains("raft")), "the raft was pushed off: {said:?}");
}

fn clear_of_solids(world: &mut World, what: Mover) {
    let span = 2.5;
    let (into, of) = world.depth_in_solids(what).unwrap();
    assert!(into <= 0.02 * span, "{what:?} is {into} m into {of:?}");
}

#[test]
fn the_raft_carries_the_person_across_and_stops_at_the_shelf() {
    let mut world = open(pond_save());
    let start = raft_pos(&world);
    let mut body = aboard(&mut world);
    push_off(&mut world, &mut body);
    for k in 0..(14.0 * HZ) as usize {
        frame(&mut world, &mut body);
        // Whoever stood on it before a move stands on it after (nothing blocked them).
        assert_eq!(world.standing_on(body.feet, body.size), Some(RAFT), "the person fell off the raft at frame {k}: {:?}", body.feet);
        if k % 60 == 0
            && let Err(e) = laws::objects_clear(&mut world)
        {
            panic!("frame {k}: {e}");
        }
    }
    let end = raft_pos(&world);
    let travelled = flat(start, end);
    eprintln!("raft from {start:?} to {end:?}: {travelled} m; body at {:?}", body.feet);
    clear_of_solids(&mut world, RAFT);
    assert!(travelled > 6.0, "the raft went across: {travelled} m");
    assert_eq!(world.standing_on(body.feet, body.size), Some(RAFT), "the person is still aboard at {:?}", body.feet);
}


/// Where the element `id` reaches, up and down, in the world.
fn heights(world: &World, id: u32) -> (f32, f32) {
    let pl = world.find(id).unwrap();
    let tf = pl.transform();
    let (lo, hi) = world.physics_of(id).unwrap().rotated_y_extents(tf.rot, tf.scale);
    (tf.pos[1] + lo, tf.pos[1] + hi)
}

fn place(world: &mut World, body: &mut Body, module: &str, pos: [f32; 3], yaw: f32) -> u32 {
    let id = done(act(world, body, Action::Place { module: module.into(), pos, yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(7), params: Vec::new() })).added[0];
    // A body of parts settles as the clock runs, as the window's frames run it (`SETTLE_AT_ONCE`).
    for _ in 0..SETTLE_TICKS.div_ceil(MOST_DRIVE_TICKS) {
        if !world.vehicles_awake() {
            break;
        }
        act(world, body, Action::Drive { ticks: MOST_DRIVE_TICKS });
    }
    id
}

fn laws_hold(world: &mut World) {
    if let Err(e) = laws::world_graph(world).unwrap() {
        panic!("the world graph breaks a law: {e}\n{}", world.to_save().to_text());
    }
}

/// A log laid across a boat on the garden's pond goes with the boat as it is rowed east, and is
/// left at a bar of stone the boat passes under and the log does not.
#[test]
fn a_log_on_a_paddled_boat_goes_with_it_and_is_left_at_a_low_stone() {
    let mut world = open(garden_save());
    let mut body = Body::standing(&mut world.combined(), [18.0, 40.0, 36.0], PERSON).unwrap();
    let boat = place(&mut world, &mut body, "elements/modules/boat.wasm", [22.0, -0.3, 36.0], -std::f32::consts::FRAC_PI_2);
    assert!(world.find(boat).unwrap().pos[1] < -0.3, "the boat floats");
    let at = world.find(boat).unwrap().pos;
    let (_, boat_top) = heights(&world, boat);
    // Across the boat behind who rows, let down onto it from above.
    let log = place(&mut world, &mut body, "elements/modules/log.wasm", [at[0] - 0.6, boat_top + 0.6, at[2]], std::f32::consts::FRAC_PI_2);
    assert!(world.graph.contains(&Relation::rests_on(log, Node::Element(boat))), "the log rests on the boat: {:?}", world.graph.supports_of(log));
    let (log_low, log_top) = heights(&world, log);
    laws_hold(&mut world);

    // A bar of stone across the pond, a metre and a half east: above the boat's gunwale, below the
    // log's top. Open in the middle, where the rower's head goes (who rides is stopped as what
    // carries them is): the log's ends, a metre either side of the boat's middle, meet it.
    let bar_low = 0.5 * (boat_top.max(log_low) + log_top);
    let bars = [-1.0f32, 1.0].map(|side| Edit::add(Shape::Box { half: [0.2, 0.4, 1.1], round: 0.0 }, [at[0] + 1.5, bar_low + 0.4, at[2] + side * 1.85], 0.0, Material::Stone, PERSON));
    for bar in bars {
        done(act(&mut world, &mut body, Action::Sculpt { edit: bar, hit: bar.center, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }));
    }
    let bar = bars[0];
    assert!(world.graph.contains(&Relation::rests_on(log, Node::Element(boat))));

    // Aboard, on the rower's thwart, rowed east: its oars push, the world's clock moves it (phase N).
    let thwart = world.seat_place(boat, 0).unwrap().at;
    body.feet = [thwart[0] as f64, thwart[1] as f64 + 0.2, thwart[2] as f64 + 0.5];
    done(act(&mut world, &mut body, Action::Sit { id: boat, seat: 0 }));
    let (log_from, boat_from) = (world.find(log).unwrap().pos, world.find(boat).unwrap().pos);
    let mut left = false;
    let mut carried = false;
    for _ in 0..150 {
        let inputs = plateau_engine::Inputs { control: 0, axes: vec![1.0, 0.0], buttons: 0 };
        done(act(&mut world, &mut body, Action::Work { id: boat, control: 0, inputs, dt: 1.0 / 30.0 }));
        let o = act(&mut world, &mut body, Action::Drive { ticks: 2 });
        if let Outcome::Done(s) = &o {
            for m in &s.moved {
                carried |= m.carried.contains(&Node::Element(log));
                left |= m.left.contains(&Node::Element(log));
            }
            if let Err(e) = laws::moves_keep_clear(&mut world, &s.moved) {
                panic!("a move left something in a solid: {e}");
            }
        }
    }
    let (log_to, boat_to) = (world.find(log).unwrap().pos, world.find(boat).unwrap().pos);
    eprintln!("boat {boat_from:?} → {boat_to:?}; log {log_from:?} → {log_to:?}");
    assert!(carried, "the log went with the boat");
    assert!(log_to[0] > log_from[0] + 0.5, "the log was carried east: {log_from:?} → {log_to:?}");
    assert!(left, "the log was left at the bar");
    assert!(log_to[0] < bar.center[0], "the log stayed west of the bar: {log_to:?}");
    assert!(boat_to[0] > bar.center[0] + 0.3, "the boat passed under the bar: {boat_to:?}");
    assert!(!world.graph.contains(&Relation::rests_on(log, Node::Element(boat))), "the log no longer rests on the boat");
    clear_of_solids(&mut world, Mover::Element(boat));
    clear_of_solids(&mut world, Mover::Element(log));
    laws_hold(&mut world);
}

/// A log let fall over the pond's raft lands on it, not through it, and rests on it.
#[test]
fn what_falls_meets_the_raft() {
    let mut world = open(pond_save());
    let raft = raft_pos(&world);
    let mut body = Body::standing(&mut world.combined(), [raft[0] as f64 + 3.0, 40.0, raft[2] as f64 + 3.0], PERSON).unwrap();
    let log = place(&mut world, &mut body, "elements/modules/log.wasm", [raft[0], raft[1] + 1.5, raft[2]], 0.3);
    let (low, _) = heights(&world, log);
    eprintln!("log rests on {:?}, its bottom at {low}", world.graph.supports_of(log));
    assert!(world.graph.supports_of(log).contains(&Node::Object(0, 100)), "the log rests on the raft: {:?}", world.graph.supports_of(log));
    assert!(low > raft[1] + 0.05, "on the raft's deck, not through it: {low} over {}", raft[1]);
    clear_of_solids(&mut world, Mover::Element(log));
    laws_hold(&mut world);
    // Saved, its rest names the raft, and reads back.
    let text = world.to_save().to_text();
    assert!(text.contains(&format!("rel rests_on {log} obj:0:100")), "{text}");
    assert_eq!(WorldSave::from_text(&text).unwrap().to_text(), text);
}

/// A wall of stone sculpted across the raft's way: the script asks the raft on into it, and the
/// world stops it at the wall.
#[test]
fn a_script_asking_a_solid_into_a_wall_is_stopped_at_the_wall() {
    let mut world = open(pond_save());
    let mut body = aboard(&mut world);
    let wall = Edit::add(Shape::Box { half: [3.0, 0.8, 0.2], round: 0.0 }, [34.7, -0.3, 37.0], 0.0, Material::Stone, PERSON);
    done(act(&mut world, &mut body, Action::Sculpt { edit: wall, hit: wall.center, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }));
    push_off(&mut world, &mut body);
    for _ in 0..(12.0 * HZ) as usize {
        frame(&mut world, &mut body);
    }
    let end = raft_pos(&world);
    eprintln!("raft stopped at {end:?}");
    assert!(end[2] > 37.2 + 0.9, "stopped north of the wall (z = 36.8 to 37.2): {end:?}");
    assert!(end[2] < 41.0, "but it did set off: {end:?}");
    clear_of_solids(&mut world, RAFT);
    assert_eq!(world.standing_on(body.feet, body.size), Some(RAFT), "the person is still aboard");
}

/// A ride on the raft, logged: replayed onto the save it began from, the same world, bit for bit,
/// without the pond's script; saved, the raft is where it was left, and reads back there.
#[test]
fn a_ride_on_the_raft_replays_bit_for_bit() {
    let dir = scratch("ride");
    let log_path = dir.join("session.jsonl");
    let start = pond_save();
    let mut world = open(start.clone());
    world.set_log(Some(ActionLog::create(&log_path).unwrap()));
    let mut body = aboard(&mut world);
    push_off(&mut world, &mut body);
    for _ in 0..(14.0 * HZ) as usize {
        frame(&mut world, &mut body);
    }
    world.set_log(None);
    let log = ActionLog::read(&log_path).unwrap();
    let moves = log.iter().filter(|l| l.action.name() == "move").count();
    assert!(moves > 50, "the ride is logged move by move: {moves}");
    assert!(log.iter().all(|l| l.outcome.is_done()), "only moves that moved are logged");
    let text = world.to_save().to_text();
    assert!(text.contains("object 0 100 pos"), "where the raft rests is saved: {text}");

    let mut replayed = open(start.clone());
    replay(&mut replayed, &log).unwrap();
    assert_eq!(replayed.to_save().to_text(), text);
    assert_eq!(replayed.pose_of(RAFT), world.pose_of(RAFT));

    // Opened again, the raft is where it was left.
    let again = open(WorldSave::from_text(&text).unwrap());
    assert_eq!(again.pose_of(RAFT), world.pose_of(RAFT));

    // The kept session (`tests/corpus/raft-ride.jsonl`) replays too.
    let kept = repo_root().join("engine/tests/corpus/raft-ride.jsonl");
    if std::env::var_os("PLATEAU_KEEP").is_some() {
        std::fs::copy(&log_path, &kept).unwrap();
    }
    let kept_log = ActionLog::read(&kept).unwrap();
    let mut from_kept = open(start);
    replay(&mut from_kept, &kept_log).unwrap();
    let rode = kept_log.iter().filter_map(|l| match &l.outcome {
        Outcome::Done(s) => Some(s.moved.iter().filter(|m| m.carried.contains(&Node::Player("local".into()))).count()),
        _ => None,
    });
    assert!(rode.sum::<usize>() > 50, "the person rode the raft");
}

/// A script cannot put a solid where there is no room by making it passable, moving it, and making
/// it solid again: the world makes it solid only where it is clear (phase P, review of 2026-12-03).
#[test]
fn a_script_cannot_make_a_solid_inside_the_ground_by_unsolidifying_it_first() {
    use plateau_engine::Command;
    let mut world = open(pond_save());
    let body = Body::standing(&mut world.combined(), [20.0, 5.0, 20.0], PERSON).unwrap();
    let key = (0, 100);
    let at = world.scene.dynamic[&key].instance;
    assert!(at.solid);
    // Passable, a metre down into the beach, solid again: the scene asks the world.
    let sunk = plateau_engine::Instance { pos: [at.pos[0], at.pos[1] - 1.0, at.pos[2]], ..at };
    let applied = world.scene.apply_for(0, &[Command::SetSolid(100, false), Command::SetTransform(sunk), Command::SetSolid(100, true)], None);
    assert_eq!(applied.solidify, vec![key], "becoming solid is asked of the world");
    assert!(!world.scene.dynamic[&key].instance.solid, "and it stays passable meanwhile");
    world.solidify_asked(&body, applied.solidify.iter().copied().collect());
    assert!(!world.scene.dynamic[&key].instance.solid, "no room in the ground: still passable");
    // Shown and moved as one command, solid, it is asked the same.
    let applied = world.scene.apply_for(0, &[Command::SetTransform(plateau_engine::Instance { solid: true, ..sunk })], None);
    assert_eq!(applied.solidify, vec![key]);
    // Back where it was moored, it may be solid again.
    let applied = world.scene.apply_for(0, &[Command::SetTransform(at)], None);
    world.solidify_asked(&body, applied.solidify.iter().copied().collect());
    assert!(world.scene.dynamic[&key].instance.solid, "clear where it was moored: solid again");
    // Hidden, moved into the ground and shown again: passable until the world allows it.
    let applied = world.scene.apply_for(0, &[Command::SetVisible(100, false), Command::SetTransform(sunk), Command::SetVisible(100, true)], None);
    world.solidify_asked(&body, applied.solidify.iter().copied().collect());
    assert!(!world.scene.dynamic[&key].instance.solid, "shown again inside the ground, it is not solid");
}
