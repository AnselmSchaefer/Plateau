//! Phase M (`WORLD_PLAN.md`): seats, controls, and what a character can work. A bench is sat on; a
//! rowboat with two seats is rowed by working its oars, carrying who sits in it, and rocks its
//! passenger out when rowed hard while turning hard (a person is thrown, a strong grip holds); a
//! handcart is pushed by its handle and stops at whoever stands in its way; a tiny is refused a person's seat and told why; a character
//! made larger stands up; and all of it is logged and replays bit for bit.

use std::path::PathBuf;

use plateau_engine::body::Body;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::graph::{Kind, Node, Relation};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::rules::{AreaPolicy, RolePolicy};
use plateau_engine::{Inputs, Limits, SIZES, laws};

/// The one player of a world played alone.
const LOCAL_PLAYER: &str = "local";

const PERSON: f32 = 1.7;
const STRONG: &str = "characters/modules/strong-person.wasm";

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn garden() -> WorldSave {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save
}

fn open(save: WorldSave) -> World {
    World::open(save, None, &repo(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn act(world: &mut World, who: &str, body: &mut Body, a: Action) -> Outcome {
    world.apply_settled(Actor { id: who, body }, a)
}

fn place(world: &mut World, body: &mut Body, module: &str, pos: [f32; 3], yaw: f32) -> u32 {
    let placed = act(world, LOCAL_PLAYER, body, Action::Place { module: module.into(), pos, yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: Vec::new() });
    match placed {
        Outcome::Done(s) => s.added[0],
        other => panic!("place {module}: {other:?}"),
    }
}

fn denied(o: Outcome) -> String {
    match o {
        Outcome::Denied(why) => why,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

fn laws_hold(world: &mut World) {
    if let Err(e) = laws::world_graph(world).unwrap() {
        panic!("{e}");
    }
}

fn work(world: &mut World, who: &str, body: &mut Body, id: u32, axes: [f32; 2]) -> Outcome {
    act(world, who, body, Action::Work { id, control: 0, inputs: Inputs { control: 0, axes: axes.to_vec(), buttons: 0 }, dt: 1.0 / 30.0 })
}

#[test]
fn a_bench_is_sat_on_and_a_tiny_is_told_why_it_cannot() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], PERSON).unwrap();
    let bench = place(&mut world, &mut body, "elements/modules/bench.wasm", [32.0, 0.0, 42.6], 0.0);
    let offered = world.runtime.affordances_of(bench).unwrap();
    assert_eq!(offered.seats.len(), 2, "{offered:?}");

    // Out of reach first.
    body.feet = [32.0, body.feet[1], 47.0];
    assert!(denied(act(&mut world, LOCAL_PLAYER, &mut body, Action::Sit { id: bench, seat: 0 })).contains("out of reach"));
    // Beside it, a person sits.
    let seat = world.seat_place(bench, 0).unwrap();
    body.feet = [seat.at[0] as f64, body.feet[1], seat.at[2] as f64 - 0.5];
    assert!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Sit { id: bench, seat: 0 }).is_done());
    assert_eq!(world.seat_of(LOCAL_PLAYER), Some((bench, 0)));
    assert!(body.seat.is_some_and(|s| s.element == Some((bench, 0))));
    assert!((body.feet[1] as f32 - seat.at[1]).abs() < 1e-4, "on the seat's top");
    assert!(world.graph.contains(&Relation::seated_in(LOCAL_PLAYER, bench, 0)));
    laws_hold(&mut world);
    assert!(laws::seated_fits(&world, LOCAL_PLAYER, &body).is_ok());

    // Its other end is free; this one is taken.
    let mut tiny = Body::standing(&mut world.combined(), [seat.at[0] as f64 + 0.76, 5.0, seat.at[2] as f64 - 0.1], SIZES[0].1).unwrap();
    let taken = denied(act(&mut world, "tiny", &mut tiny, Action::Sit { id: bench, seat: 0 }));
    assert!(taken.contains("taken"), "{taken}");
    // A tiny under the bench finds it (the window looks a little way off, whatever the size), and is
    // told why the other end is not for them, not that there is nothing to sit on.
    let under = Body::standing(&mut world.combined(), [seat.at[0] as f64 + 0.6, 5.0, seat.at[2] as f64], SIZES[0].1).unwrap();
    assert!(world.seats_near(under.feet, SIZES[0].1).is_empty(), "nothing within its own height");
    assert!(world.seats_near(under.feet, 1.2).iter().any(|&(id, k, _)| (id, k) == (bench, 1)), "the bench a little way off");
    let why = denied(act(&mut world, "tiny", &mut tiny, Action::Sit { id: bench, seat: 1 }));
    assert!(why.contains("too small") && why.contains("1.00 m") && why.contains("1.7 cm"), "{why}");

    // Up again: standing beside it, on the ground.
    assert!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Leave).is_done());
    assert!(body.seat.is_none() && world.seat_of(LOCAL_PLAYER).is_none());
    assert!(laws::body_clear(&mut world.combined(), &body).unwrap().is_ok());
    assert!(matches!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Leave), Outcome::Unchanged(_)));
    laws_hold(&mut world);
}

#[test]
fn a_rowboat_is_rowed_by_working_its_oars_carrying_who_sits_in_it() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [18.0, 40.0, 36.0], PERSON).unwrap();
    let boat = place(&mut world, &mut body, "elements/modules/boat.wasm", [22.0, -0.3, 36.0], -std::f32::consts::FRAC_PI_2);
    // Made of parts (a hull and its oars' blades), it floats as its hull displaces (phase N).
    assert_eq!(world.footing(boat), Some(plateau_engine::live::Footing::Body), "the boat is a body of parts");
    assert!(world.find(boat).unwrap().pos[1] < -0.3, "the boat floats in the pond");
    let offered = world.runtime.affordances_of(boat).unwrap().clone();
    assert_eq!((offered.seats.len(), offered.controls.len()), (2, 1));
    assert_eq!(offered.controls[0].axes, vec!["row".to_string(), "steer".to_string()]);

    // Not from the bank: the oars are worked from the rower's thwart.
    let rower = world.seat_place(boat, 0).unwrap();
    body.feet = [rower.at[0] as f64, rower.at[1] as f64 + 0.2, rower.at[2] as f64 + 0.6];
    let why = denied(work(&mut world, LOCAL_PLAYER, &mut body, boat, [1.0, 0.0]));
    assert!(why.contains("sit in") && why.contains("rower's thwart"), "{why}");

    // A passenger in the stern, the rower amidships.
    let stern = world.seat_place(boat, 1).unwrap();
    let mut guest = Body::standing(&mut world.combined(), [stern.at[0] as f64, stern.at[1] as f64 + 0.3, stern.at[2] as f64], PERSON).unwrap();
    assert!(act(&mut world, "guest", &mut guest, Action::Sit { id: boat, seat: 1 }).is_done());
    assert!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Sit { id: boat, seat: 0 }).is_done());
    assert_eq!(body.seat.and_then(|s| s.facing).map(|f| (f - rower.facing).abs() < 1e-5), Some(true), "faces the stern");
    let from = world.find(boat).unwrap().pos;
    let mut worked = false;
    for _ in 0..90 {
        let o = work(&mut world, LOCAL_PLAYER, &mut body, boat, [1.0, 0.0]);
        assert!(o.is_done(), "rowing: {o:?}");
        // The world's clock moves it, as its oars push (phase N).
        if let Outcome::Done(s) = act(&mut world, LOCAL_PLAYER, &mut body, Action::Drive { ticks: 2 }) {
            worked = true;
            if let Err(e) = laws::moves_keep_clear(&mut world, &s.moved) {
                panic!("{e}");
            }
        }
    }
    assert!(worked);
    let to = world.find(boat).unwrap().pos;
    assert!(to[0] > from[0] + 1.0, "rowed east: {from:?} → {to:?}");
    // The rower sits where the thwart now is; the passenger is still in the stern.
    let now = world.seat_place(boat, 0).unwrap();
    assert!((body.feet[0] as f32 - now.at[0]).abs() < 1e-3 && (body.feet[2] as f32 - now.at[2]).abs() < 1e-3, "{:?} vs {:?}", body.feet, now.at);
    assert_eq!(world.seat_of("guest"), Some((boat, 1)));
    assert_eq!(world.worker_of(boat).as_deref(), Some(LOCAL_PLAYER));
    assert!(world.graph.contains(&Relation::works(LOCAL_PLAYER, boat, 0)));
    // The guest cannot take the oars while the rower works them.
    assert!(denied(work(&mut world, "guest", &mut guest, boat, [1.0, 0.0])).contains("sit in"));
    laws_hold(&mut world);

    // Rowed hard while turning hard, it rocks: a person in the stern is thrown out.
    let o = work(&mut world, LOCAL_PLAYER, &mut body, boat, [1.0, 1.0]);
    let said = match o {
        Outcome::Done(s) => s.said.unwrap_or_default(),
        other => panic!("{other:?}"),
    };
    assert!(said.contains("guest was thrown out"), "{said}");
    assert_eq!(world.seat_of("guest"), None);
    laws_hold(&mut world);

    // A strong person, whose grip holds, is not.
    assert!(act(&mut world, "guest", &mut guest, Action::Become { module: STRONG.into(), params: Vec::new(), seed: None }).is_done());
    let stern = world.seat_place(boat, 1).unwrap();
    guest.feet = [stern.at[0] as f64, stern.at[1] as f64 + 0.1, stern.at[2] as f64];
    assert!(act(&mut world, "guest", &mut guest, Action::Sit { id: boat, seat: 1 }).is_done());
    assert!(work(&mut world, LOCAL_PLAYER, &mut body, boat, [1.0, 1.0]).is_done());
    assert_eq!(world.seat_of("guest"), Some((boat, 1)), "a strong grip holds on");

    // Picked up (carried), no one sits in it.
    assert!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Leave).is_done());
    laws_hold(&mut world);
}

#[test]
fn a_handcart_is_pushed_by_its_handle() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 46.0], PERSON).unwrap();
    // Facing north (its front at -z), on the lawn.
    let cart = place(&mut world, &mut body, "elements/modules/cart.wasm", [32.0, 0.0, 42.0], 0.0);
    let handle = world.control_place(cart, 0).unwrap();
    assert!(handle.offer.seat.is_none());
    // Too far: told to come closer.
    let why = denied(work(&mut world, LOCAL_PLAYER, &mut body, cart, [1.0, 0.0]));
    assert!(why.contains("out of reach"), "{why}");
    // Behind its handle.
    let behind = Body::standing(&mut world.combined(), [handle.at[0] as f64, 5.0, handle.at[2] as f64 + 0.35], PERSON).unwrap();
    body.feet = behind.feet;
    let from = world.find(cart).unwrap().pos;
    let feet_from = body.feet;
    // Its wheels' turn in its own frame (the angle between two, radians): they turn as it goes, not
    // only when it is stopped (its moves once put them back as first made).
    let wheel = |world: &World| {
        let r = world.find(cart).unwrap().transform().rot;
        let w = world.scene.dynamic[&(cart, 1)].instance.rot;
        plateau_engine::compose::quat_mul(plateau_engine::compose::quat_conj(r), w)
    };
    let apart = |a: [f32; 4], b: [f32; 4]| 2.0 * (a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]).abs().min(1.0).acos();
    // Made of parts (phase N): two wheels its pusher works with their own strength, and a caster.
    assert!(world.is_vehicle(cart), "a body of parts");
    let mut rolled = 0.0f32;
    let mut fastest = 0.0f32;
    for _ in 0..45 {
        let before = wheel(&world);
        // The world's clock runs on, as the window runs it each frame.
        world.tick(1.0 / 30.0, Actor { id: LOCAL_PLAYER, body: &mut body }, &plateau_engine::PlayerState::default(), 0, 0);
        let o = work(&mut world, LOCAL_PLAYER, &mut body, cart, [1.0, 0.0]);
        assert!(o.is_done(), "{o:?}");
        rolled += apart(before, wheel(&world));
        fastest = fastest.max(world.vehicle(cart).map_or(0.0, |v| (v.v[0] * v.v[0] + v.v[2] * v.v[2]).sqrt()));
    }
    let to = world.find(cart).unwrap().pos;
    assert!(from[2] - to[2] > 0.8, "pushed north: {from:?} → {to:?}");
    assert!(feet_from[2] - body.feet[2] > 0.8, "whoever pushes goes with it: {feet_from:?} → {:?}", body.feet);
    // Its wheels roll as far as it goes; it goes no faster than its pusher walks.
    let went = from[2] - to[2];
    assert!((rolled * 0.3 - went).abs() < 0.25 * went, "its wheels rolled {:.2} m as it went {went:.2} m", rolled * 0.3);
    assert!(fastest <= 1.05 * body.walk_speed(), "no faster than its pusher walks: {fastest} m/s");
    // Pulled back, it slows, stops, and comes back.
    let mut north = world.find(cart).unwrap().pos[2];
    for _ in 0..75 {
        world.tick(1.0 / 30.0, Actor { id: LOCAL_PLAYER, body: &mut body }, &plateau_engine::PlayerState::default(), 0, 0);
        assert!(work(&mut world, LOCAL_PLAYER, &mut body, cart, [-1.0, 0.0]).is_done());
        north = north.min(world.find(cart).unwrap().pos[2]);
    }
    assert!(world.find(cart).unwrap().pos[2] > north + 0.2, "pulled back south: from {north} to {:?}", world.find(cart).unwrap().pos);
    let (into, of) = world.depth_in_solids(plateau_engine::live::Mover::Element(cart)).unwrap();
    assert!(into < 0.05, "{into} into {of:?}");
    assert!(laws::body_clear(&mut world.combined(), &body).unwrap().is_ok());
    laws_hold(&mut world);
    // A tiny cannot work a person's handle, and is told why.
    let mut tiny = Body::standing(&mut world.combined(), [body.feet[0], 5.0, body.feet[2]], SIZES[0].1).unwrap();
    let why = denied(work(&mut world, "tiny", &mut tiny, cart, [1.0, 0.0]));
    assert!(why.contains("too small") && why.contains("1.20 m"), "{why}");
    assert!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Leave).is_done());
    assert_eq!(world.worker_of(cart), None);
}

#[test]
fn a_character_made_larger_stands_up_and_a_carried_seat_is_left() {
    let mut world = open(garden());
    // The garden is theirs, and the porter builds in it: so the porter may carry their bench (in
    // the wilderness, only one's own).
    world.rules.set_area(AreaPolicy::owned([0, 0], LOCAL_PLAYER).with_role("builder", RolePolicy::builder(), &["porter"]));
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], PERSON).unwrap();
    let bench = place(&mut world, &mut body, "elements/modules/bench.wasm", [32.0, 0.0, 42.6], 0.0);
    let seat = world.seat_place(bench, 0).unwrap();
    body.feet = [seat.at[0] as f64, body.feet[1], seat.at[2] as f64 - 0.5];
    assert!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Sit { id: bench, seat: 0 }).is_done());
    // Becoming a strong person 2.3 m tall: too tall for the bench (up to 2.2 m), they stand up.
    let became = act(&mut world, LOCAL_PLAYER, &mut body, Action::Become { module: STRONG.into(), params: vec![2.3], seed: None });
    let said = match became {
        Outcome::Done(s) => s.said.unwrap_or_default(),
        other => panic!("{other:?}"),
    };
    assert!(said.contains("stood up") && said.contains("too tall"), "{said}");
    assert!(world.seat_of(LOCAL_PLAYER).is_none() && body.seat.is_none());
    laws_hold(&mut world);

    // Sat in again as yourself, then the bench carried off by a strong one: no one sits in it.
    assert!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Unbecome).is_done());
    body.feet = [seat.at[0] as f64, body.feet[1], seat.at[2] as f64 - 0.5];
    assert!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Sit { id: bench, seat: 1 }).is_done());
    let mut porter = Body::standing(&mut world.combined(), [32.0, 5.0, 41.6], PERSON).unwrap();
    assert!(act(&mut world, "porter", &mut porter, Action::Become { module: STRONG.into(), params: Vec::new(), seed: None }).is_done());
    assert!(act(&mut world, "porter", &mut porter, Action::Grab { id: bench }).is_done());
    assert!(world.seat_of(LOCAL_PLAYER).is_none(), "carried, no one sits in it");
    assert!(denied(act(&mut world, LOCAL_PLAYER, &mut body, Action::Sit { id: bench, seat: 0 })).contains("carried"));
    // The sitter's body stands where the seat was, once it acts.
    world.follow_seat(LOCAL_PLAYER, &mut body);
    assert!(body.seat.is_none());
    laws_hold(&mut world);
}

#[test]
fn sitting_rowing_and_pushing_replay_bit_for_bit() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("seats-replay");
    std::fs::create_dir_all(&dir).unwrap();
    let log_path = dir.join("session.jsonl");
    let _ = std::fs::remove_file(&log_path);
    let mut world = open(garden());
    let start = world.to_save();
    world.set_log(Some(ActionLog::create(&log_path).unwrap()));
    let mut body = Body::standing(&mut world.combined(), [18.0, 40.0, 36.0], PERSON).unwrap();
    let boat = place(&mut world, &mut body, "elements/modules/boat.wasm", [22.0, -0.3, 36.0], -std::f32::consts::FRAC_PI_2);
    let rower = world.seat_place(boat, 0).unwrap();
    body.feet = [rower.at[0] as f64, rower.at[1] as f64 + 0.2, rower.at[2] as f64 + 0.4];
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Sit { id: boat, seat: 0 }).is_done());
    for k in 0..40 {
        let steer = if k > 25 { 0.5 } else { 0.0 };
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Work { id: boat, control: 0, inputs: Inputs { control: 0, axes: vec![1.0, steer], buttons: 0 }, dt: 1.0 / 30.0 });
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Drive { ticks: 2 });
    }
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Leave).is_done());
    let cart = place(&mut world, &mut body, "elements/modules/cart.wasm", [32.0, 0.0, 42.0], 0.0);
    let handle = world.control_place(cart, 0).unwrap();
    body = Body::standing(&mut world.combined(), [handle.at[0] as f64, 5.0, handle.at[2] as f64 + 0.35], PERSON).unwrap();
    for _ in 0..20 {
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Work { id: cart, control: 0, inputs: Inputs { control: 0, axes: vec![1.0, 0.3], buttons: 0 }, dt: 1.0 / 30.0 });
    }
    world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Leave);
    let mut expected = world.to_save();
    expected.seal(&repo()).unwrap();
    world.set_log(None);

    let mut replayed = open(start);
    let lines = ActionLog::read(&log_path).unwrap();
    assert!(lines.iter().any(|l| l.action.name() == "work") && lines.iter().any(|l| l.action.name() == "sit"));
    replay(&mut replayed, &lines).expect("every logged outcome comes out the same");
    let mut actual = replayed.to_save();
    actual.seal(&repo()).unwrap();
    assert_eq!(actual.to_text(), expected.to_text(), "the same world, bit for bit");
    // Saved and read back, the graph keeps its seats and controls.
    assert!(!replayed.graph.relations().any(|r| matches!(r.kind, Kind::SeatedIn | Kind::Works)), "all left");
    let rec = Relation::seated_in(LOCAL_PLAYER, boat, 1).to_record();
    assert_eq!(Relation::parse_record(&rec, 1).unwrap(), Relation::seated_in(LOCAL_PLAYER, boat, 1));
    assert_eq!(Relation::parse_record(&Relation::works("a", cart, 0).to_record(), 1).unwrap().to, Node::Element(cart));
}

#[test]
fn a_handcart_stops_at_whoever_stands_in_its_way() {
    let mut world = open(garden());
    let mut bob = Body::standing(&mut world.combined(), [32.0, 5.0, 46.0], PERSON).unwrap();
    // Facing north (its front at -z), on the lawn; bob at its handle.
    let cart = place(&mut world, &mut bob, "elements/modules/cart.wasm", [32.0, 0.0, 42.0], 0.0);
    let handle = world.control_place(cart, 0).unwrap();
    bob.feet = Body::standing(&mut world.combined(), [handle.at[0] as f64, 5.0, handle.at[2] as f64 + 0.35], PERSON).unwrap().feet;
    // Another in its way, a little ahead of its front.
    let mut me = Body::standing(&mut world.combined(), [32.0, 5.0, 40.6], PERSON).unwrap();
    let me_from = me.feet;
    let from = world.find(cart).unwrap().pos;
    let mut met = from;
    for k in 0..90 {
        assert!(work(&mut world, "bob", &mut bob, cart, [1.0, 0.0]).is_done());
        let before = world.find(cart).unwrap().pos;
        if let Outcome::Done(s) = world.apply(Actor { id: LOCAL_PLAYER, body: &mut me }, Action::Drive { ticks: 2 }) {
            assert!(s.moved.iter().all(|m| m.pushed.is_empty()), "no one is pushed (R1)");
            if let Err(e) = laws::moves_keep_clear(&mut world, &s.moved) {
                panic!("{e}");
            }
        }
        let after = world.find(cart).unwrap().pos;
        if k == 30 {
            met = after;
        }
        // Bob walks with it (his own window would move him: the world keeps the actor's body).
        bob.feet[0] += (after[0] - before[0]) as f64;
        bob.feet[2] += (after[2] - before[2]) as f64;
        assert!(laws::body_clear(&mut world.combined(), &me).unwrap().is_ok(), "the cart came into them at {:?}", me.feet);
    }
    // It went until it met them, and stopped there; they stood where they stood.
    let to = world.find(cart).unwrap().pos;
    assert!(from[2] - to[2] > 0.05, "it went some way first: {from:?} → {to:?}");
    // Pushed on against them, it only edges along their round side.
    assert!(met[2] - to[2] < 0.15, "stopped at them: {met:?} → {to:?}");
    assert_eq!([me.feet[0], me.feet[2]], [me_from[0], me_from[2]], "a player is pushed by nothing");
    let (into, of) = world.depth_in_solids(plateau_engine::live::Mover::Element(cart)).unwrap();
    assert!(into < 0.05, "{into} into {of:?}");
    laws_hold(&mut world);
}

/// Where the sole of a seated body's foot `i` is, in the world.
fn sole(build: &plateau_engine::pose::Build, motion: &plateau_engine::pose::Motion, body: &Body, turned: [f32; 4], i: usize) -> [f64; 3] {
    let p = plateau_engine::pose::pose(build, motion);
    let leg = &build.legs[i];
    let (ahead, below) = plateau_engine::gait::leg_foot(p.hip[i], p.knee[i], leg.thigh, leg.shin);
    let side = if i == 0 { -0.07 } else { 0.07 };
    let from = plateau_engine::compose::quat_rotate(turned, [side, leg.hip + p.lift - below, -ahead]);
    let seat = body.seat.unwrap().at;
    [0, 1, 2].map(|a| seat[a] + (from[a] * body.size) as f64)
}

/// The findings G13: on a rower's seat 25 cm over the boards, the shoes went through them. Whoever sits,
/// built-in or made, has both soles on the floor under them, or hanging over it, never in it.
#[test]
fn the_feet_of_one_who_sits_low_stand_on_the_floor() {
    use plateau_engine::pose::{Build, Motion};
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], PERSON).unwrap();
    let boat = place(&mut world, &mut body, "elements/modules/boat.wasm", [32.0, 0.0, 42.0], 0.0);
    let bench = place(&mut world, &mut body, "elements/modules/bench.wasm", [36.0, 0.0, 44.0], 0.0);
    let mut builds = vec![("the person".to_string(), PERSON, Build::person())];
    for name in ["strong-person", "plain-person"] {
        let bytes = std::fs::read(repo().join(format!("characters/modules/{name}.wasm"))).unwrap();
        let spec = plateau_engine::character::CompiledCharacter::load(name, &bytes, Limits::default()).unwrap().eval(1, &[]).unwrap();
        builds.push((name.into(), spec.body.height, Build::of(&spec.body)));
    }
    for (id, low) in [(boat, true), (bench, false)] {
        let seat = world.seat_place(id, 0).unwrap();
        // Both stand level.
        let half = 0.5 * seat.facing;
        let turned = [0.0, half.sin(), 0.0, half.cos()];
        for (name, size, build) in &builds {
            let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 46.0], *size).unwrap();
            let at = seat.at.map(f64::from);
            body.feet = at;
            body.seat = Some(plateau_engine::body::Seat { at, stood: at, element: Some((id, 0)), facing: Some(seat.facing) });
            let mut motion = Motion { sitting: 1.0, ..Motion::default() };
            let before = sole(build, &motion, &body, turned, 0);
            for _ in 0..120 {
                motion.follow_floor(&mut world.combined(), build, &body, turned, 1.0 / 60.0);
            }
            for i in 0..2 {
                let foot = sole(build, &motion, &body, turned, i);
                // The floor straight under it, found from its seat's height.
                let from = [foot[0] as f32, seat.at[1] + 0.02, foot[2] as f32];
                let floor = match world.scene.raycast_placed_surface(from, [0.0, -1.0, 0.0], 2.0) {
                    Some((_, t, _)) if low => from[1] - t,
                    _ => Body::standing(&mut world.combined(), [foot[0], 5.0, foot[2]], 0.1).unwrap().feet[1] as f32,
                };
                let over = foot[1] as f32 - floor;
                eprintln!("{name} on {id}: foot {i} {over:.3} over the floor, before {:.3}", before[1] as f32 - floor);
                if low {
                    assert!(before[1] as f32 - floor < -0.1, "the boat's boards are where the feet hung: {before:?}");
                    assert!(over.abs() < 0.03, "{name}: foot {i} is {over:.3} m over the boards");
                } else {
                    assert!(over > -0.03, "{name}: foot {i} is {over:.3} m over the lawn");
                }
            }
        }
    }
}
