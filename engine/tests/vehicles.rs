//! Phase N (`WORLD_PLAN.md`): physics from parts. No rule is written about cars, boats or planes:
//! each is made of parts the engine knows, each pushing only in its medium. A car (four wheels, a
//! motor) drives on the lawn, cannot climb the garden's wall, cannot fly, and sinks in the pond; a
//! rowboat rows on the pond and goes nowhere on the lawn; a plane (wings, a propeller) takes off,
//! flies through a cloud, and not through rock; an amphibious car (wheels, a hull, a propeller)
//! drives across the lawn, swims across the pond and climbs out the far side; where the rule book
//! gives no lift, the plane only rolls. Nothing gains energy its parts and its medium did not give
//! it, nothing ends inside a solid, and a session replays bit for bit.

use std::f32::consts::FRAC_PI_2;
use std::path::PathBuf;

use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::graph::Node;
use plateau_engine::live::{Action, ActionLog, Actor, Driven, MOST_DRIVE_TICKS, Moved, Outcome, SETTLE_TICKS, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::rules::{Strengths};
use plateau_engine::vehicle::Medium;
use plateau_engine::{Inputs, Limits, Material, PartKind, PartSpec, Parts, laws};

/// The one player of a world played alone.
const LOCAL_PLAYER: &str = "local";

const PERSON: f32 = 1.7;
/// The garden's pond: its middle, and the water's level.
const POND: [f32; 2] = [22.0, 36.0];
const LEVEL: f32 = -0.3;
/// The inner face of the garden's east wall.
const EAST_WALL: f32 = 53.7;
/// Where a plane takes off, along the lawn (z): its wing tips clear of the south wall and the pond.
const RUNWAY: f32 = 46.0;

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

fn place_with(world: &mut World, body: &mut Body, module: &str, pos: [f32; 3], yaw: f32, scale: f32, params: Vec<f32>) -> u32 {
    let placed = act(world, LOCAL_PLAYER, body, Action::Place { module: module.into(), pos, yaw, rot: None, scale, fitted: false, opening: None, seed: Some(5), params });
    let id = match placed {
        Outcome::Done(s) => s.added[0],
        other => panic!("place {module}: {other:?}"),
    };
    settle_on_the_clock(world, body);
    id
}

/// What was placed or set down settles as the clock runs, as the window's frames run it: the
/// world driven until nothing is awake, or for as long as a body is let settle (`SETTLE_TICKS`).
fn settle_on_the_clock(world: &mut World, body: &mut Body) {
    for _ in 0..SETTLE_TICKS.div_ceil(MOST_DRIVE_TICKS) {
        if !world.vehicles_awake() {
            break;
        }
        act(world, LOCAL_PLAYER, body, Action::Drive { ticks: MOST_DRIVE_TICKS });
    }
}

fn place_scaled(world: &mut World, body: &mut Body, module: &str, pos: [f32; 3], yaw: f32, scale: f32) -> u32 {
    place_with(world, body, module, pos, yaw, scale, Vec::new())
}

fn place(world: &mut World, body: &mut Body, module: &str, pos: [f32; 3], yaw: f32) -> u32 {
    place_scaled(world, body, module, pos, yaw, 1.0)
}

/// Sits `body` in seat `seat` of `id`, from beside it.
fn sit(world: &mut World, body: &mut Body, id: u32, seat: u32) {
    let at = world.seat_place(id, seat).unwrap().at;
    let size = body.size;
    let r = size / PERSON;
    *body = Body::standing(&mut world.combined(), [at[0] as f64, at[1] as f64 + r as f64, at[2] as f64 + 0.6 * r as f64], size).unwrap();
    let o = act(world, LOCAL_PLAYER, body, Action::Sit { id, seat });
    assert!(o.is_done(), "sit: {o:?}");
}

fn work(world: &mut World, body: &mut Body, id: u32, axes: &[f32]) -> Outcome {
    work_holding(world, body, id, axes, 0)
}

fn work_holding(world: &mut World, body: &mut Body, id: u32, axes: &[f32], buttons: u32) -> Outcome {
    world.apply(Actor { id: LOCAL_PLAYER, body }, Action::Work { id, control: 0, inputs: Inputs { control: 0, axes: axes.to_vec(), buttons }, dt: 1.0 / 60.0 })
}

fn speed(world: &World, id: u32) -> f32 {
    world.vehicle(id).map_or(0.0, |v| (v.v[0] * v.v[0] + v.v[1] * v.v[1] + v.v[2] * v.v[2]).sqrt())
}

/// What a step of the world's clock did: what moved, and what each body gained and was given.
#[derive(Default)]
struct Steps {
    moved: Vec<Moved>,
    driven: Vec<Driven>,
}

/// Works `id` with `axes` and steps the world one tick, `n` times, keeping the laws of each step.
fn drive_for(world: &mut World, body: &mut Body, id: u32, n: u32, mut axes: impl FnMut(&mut World, u32) -> Vec<f32>, mut each: impl FnMut(&mut World, u32)) -> Steps {
    let mut steps = Steps::default();
    for k in 0..n {
        let a = axes(world, k);
        let w = work(world, body, id, &a);
        assert!(w.is_done(), "working it: {w:?}");
        if let Outcome::Done(s) = world.apply(Actor { id: LOCAL_PLAYER, body }, Action::Drive { ticks: 1 }) {
            if let Err(e) = laws::moved_by_parts(world, &s.driven) {
                panic!("tick {k}: {e}");
            }
            if let Err(e) = laws::moves_keep_clear(world, &s.moved) {
                panic!("tick {k}: {e}");
            }
            steps.moved.extend(s.moved);
            steps.driven.extend(s.driven);
        }
        each(world, k);
    }
    steps
}

fn laws_hold(world: &mut World) {
    if let Err(e) = laws::world_graph(world).unwrap() {
        panic!("{e}");
    }
}

fn pos(world: &World, id: u32) -> [f32; 3] {
    world.find(id).unwrap().pos
}

/// How far the body `id`'s lowest part (its wheels' feet) is above the ground under it.
fn above_ground(world: &mut World, id: u32) -> f32 {
    let tf = world.find(id).unwrap().transform();
    let parts = world.runtime.parts_of(id).unwrap().clone();
    let mut least = f32::INFINITY;
    for p in parts.parts.iter().filter(|p| p.kind == PartKind::Wheel) {
        let hub = tf.local_to_world_point(p.at);
        let ground = world.ground_height(hub[0], hub[2]).unwrap();
        least = least.min(hub[1] - p.size[0] * tf.scale - ground);
    }
    least
}

/// Its pitch (nose up positive), radians.
fn pitch(world: &World, id: u32) -> f32 {
    world.find(id).unwrap().transform().local_to_world_dir([0.0, 0.0, -1.0])[1].asin()
}

#[test]
fn a_car_drives_on_the_lawn_but_cannot_climb_the_wall_or_fly() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [42.0, 5.0, 46.0], PERSON).unwrap();
    // Facing east, toward the wall, on the lawn.
    let car = place(&mut world, &mut body, "elements/modules/car.wasm", [42.0, 0.5, 42.0], -FRAC_PI_2);
    assert_eq!(world.footing(car), Some(plateau_engine::live::Footing::Body), "a body of parts");
    assert!(world.vehicle(car).is_some_and(|v| !v.awake), "placed, it settles and sleeps");
    assert!(above_ground(&mut world, car).abs() < 0.06, "on its wheels: {}", above_ground(&mut world, car));
    laws_hold(&mut world);

    // Not worked, it stays where it is: nothing moves itself.
    let at = pos(&world, car);
    for _ in 0..30 {
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Drive { ticks: 2 });
    }
    assert!((pos(&world, car)[0] - at[0]).abs() < 1e-3, "parked, it does not creep");

    sit(&mut world, &mut body, car, 0);
    let from = pos(&world, car);
    let mut highest = 0.0f32;
    let mut fastest = 0.0f32;
    let steps = drive_for(&mut world, &mut body, car, 420, |_, _| vec![1.0, 0.0], |w, _| {
        highest = highest.max(above_ground(w, car));
        fastest = fastest.max(w.vehicle(car).map_or(0.0, |v| v.v[0]));
    });
    let to = pos(&world, car);
    assert!(to[0] - from[0] > 8.0, "it drove east: {from:?} → {to:?}");
    assert!(fastest > 4.0, "as fast as its wheels' grip and its motor let it: {fastest} m/s");
    assert!(to[0] + 1.5 < EAST_WALL + 0.02, "the wall stopped it: its nose at {}", to[0] + 1.5);
    assert!(highest < 0.12, "it never left the ground: {highest} m at most, and never climbed the wall");
    assert!(steps.driven.iter().map(|d| d.parts).sum::<f32>() > 1000.0, "its wheels did the work");
    // Seated, the driver went with it.
    let seat = world.seat_place(car, 0).unwrap();
    assert!((body.feet[0] as f32 - seat.at[0]).abs() < 1e-3);
    laws_hold(&mut world);

    // On open lawn, steered left, it turns left (north, from facing east).
    let free = place(&mut world, &mut body, "elements/modules/car.wasm", [34.0, 0.5, 46.0], -FRAC_PI_2);
    sit(&mut world, &mut body, free, 0);
    let yaw0 = world.find(free).unwrap().transform().local_to_world_dir([0.0, 0.0, -1.0]);
    drive_for(&mut world, &mut body, free, 150, |_, _| vec![1.0, 1.0], |_, _| {});
    let yaw1 = world.find(free).unwrap().transform().local_to_world_dir([0.0, 0.0, -1.0]);
    let turned = (yaw0[0] * yaw1[2] - yaw0[2] * yaw1[0]).asin();
    assert!(turned < -0.5, "turned left (toward -z): {yaw0:?} → {yaw1:?}");
    laws_hold(&mut world);
}

#[test]
fn a_car_sinks_in_the_pond_where_an_amphibious_car_floats() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 36.0], PERSON).unwrap();
    let car = place(&mut world, &mut body, "elements/modules/car.wasm", [POND[0] - 2.0, 0.5, POND[1]], 0.0);
    let amph = place(&mut world, &mut body, "elements/modules/amphibian.wasm", [POND[0] + 1.0, 0.5, POND[1]], 0.0);
    // The car is heavier than what it displaces: down to the pond's bed, under water.
    let bed = world.ground_height(POND[0] - 2.0, POND[1]).unwrap();
    assert!(bed < LEVEL - 0.8, "the pond is deep there: its bed at {bed}");
    let c = pos(&world, car);
    assert!(above_ground(&mut world, car) < 0.08, "the car rests on the bed: {c:?}, {} above it", above_ground(&mut world, car));
    assert_eq!(world.medium_at([c[0], c[1] + 0.5, c[2]], 1.7), Medium::Water, "under water");
    // The amphibious car's hull floats it, its wheels off the bed.
    let a = pos(&world, amph);
    assert!(above_ground(&mut world, amph) > 0.15, "it floats: {a:?}, {} above the bed", above_ground(&mut world, amph));
    let top = world.find(amph).unwrap().transform().local_to_world_point([0.0, 0.96, 0.0]);
    assert!(top[1] > LEVEL + 0.15, "its tub rides above the water: {top:?}");
    // Each comes to rest, and sleeps (the floating one once it has glided to a stop: a hull loses
    // its way slowly, lengthwise).
    for k in 0..120 {
        if world.vehicle(car).is_some_and(|v| !v.awake) && world.vehicle(amph).is_some_and(|v| !v.awake) {
            break;
        }
        assert!(k < 119, "still moving: {:?} {:?}", world.vehicle(car), world.vehicle(amph));
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Drive { ticks: 16 });
    }
    laws_hold(&mut world);
}

/// How far the body `id` is from upright: its up's height (1 upright, -1 upside down).
fn upright(world: &World, id: u32) -> f32 {
    world.find(id).unwrap().transform().local_to_world_dir([0.0, 1.0, 0.0])[1]
}

#[test]
fn a_tiny_s_car_and_boat_come_to_rest_as_a_person_s_do() {
    // Played by hand, 2026-12-12: placed at a tiny's size (a hundredth of a person's), a car came to
    // rest upside down and a rowboat in a lake laid at that size on its side, neither ever still, and
    // each frame stepped them both again. Under the world's whole gravity their springs rang ten
    // times as fast as a person's car's, and the steps overshot; now everything is in proportion.
    const TINY: f32 = 0.01;
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [29.0, 5.0, 46.0], 0.017).unwrap();
    let at = |world: &mut World, x: f32, z: f32| [x, world.ground_height(x, z).unwrap(), z];
    let lawn = at(&mut world, 30.3, 46.0);
    let car = place_scaled(&mut world, &mut body, "elements/modules/car.wasm", lawn, 0.0, TINY);
    let lake = world.lay_open("elements/modules/lake.wasm", 30.0, 46.4, 0.0, TINY, Vec::new()).expect("a lake laid");
    let Outcome::Done(laid) = act(&mut world, LOCAL_PLAYER, &mut body, lake) else { panic!("the lake is laid") };
    let level = world.find(laid.added[0]).unwrap().pos;
    let boat = place_scaled(&mut world, &mut body, "elements/modules/boat.wasm", level, 0.0, TINY);
    let shore = at(&mut world, 29.85, 46.4);
    let beside = place_scaled(&mut world, &mut body, "elements/modules/car.wasm", shore, 0.0, TINY);
    // Each comes to rest (the boat once it has glided to a stop, as a person's does).
    for _ in 0..120 {
        if !world.vehicles_awake() {
            break;
        }
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Drive { ticks: 16 });
    }
    for (id, what) in [(car, "the car on the lawn"), (boat, "the boat on the lake"), (beside, "the car by the lake")] {
        assert!(upright(&world, id) > 0.95, "{what} is upright: up {:.2}", upright(&world, id));
        assert!(world.vehicle(id).is_some_and(|v| !v.awake), "{what} is still: {:?}", world.vehicle(id));
    }
    let b = pos(&world, boat);
    assert_eq!(world.medium_at([b[0], level[1] - 0.002, b[2]], 0.017), Medium::Water, "the boat floats in the lake");
    assert!(!world.vehicles_awake(), "nothing is left for each frame to step");
    laws_hold(&mut world);
}

#[test]
fn a_tiny_s_car_drives_boat_rows_and_copter_lifts_off() {
    // At tiny scale (s = 0.01), `s³ = 1e-6`: an unscaled mass floor of `1e-3 kg` inflated light
    // vehicles (boats, copters, cars) by 2x–10x while their parts still pushed at `s⁴`, grounding a
    // tiny copter and sinking light hulls deeper than in proportion.
    const TINY: f32 = 0.01;
    const TINY_HEIGHT: f32 = 0.017;
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [29.0, 5.0, 46.0], TINY_HEIGHT).unwrap();
    let at = |world: &mut World, x: f32, z: f32| [x, world.ground_height(x, z).unwrap(), z];

    // 1. Tiny car drives forward on the lawn.
    let lawn = at(&mut world, 30.3, 46.0);
    let car = place_scaled(&mut world, &mut body, "elements/modules/car.wasm", lawn, 0.0, TINY);
    sit(&mut world, &mut body, car, 0);
    let from = pos(&world, car);
    drive_for(&mut world, &mut body, car, 180, |_, _| vec![1.0, 0.0], |_, _| {});
    let to = pos(&world, car);
    let moved = ((to[0] - from[0]).powi(2) + (to[2] - from[2]).powi(2)).sqrt();
    assert!(moved > 0.05 && upright(&world, car) > 0.9, "tiny car drove {moved:.3} m, upright {:.2}", upright(&world, car));
    act(&mut world, LOCAL_PLAYER, &mut body, Action::Leave);

    // 2. Tiny rowboat rows on the garden's pond.
    let boat = place_scaled(&mut world, &mut body, "elements/modules/boat.wasm", [POND[0], LEVEL, POND[1]], 0.0, TINY);
    sit(&mut world, &mut body, boat, 0);
    let b_from = pos(&world, boat);
    drive_for(&mut world, &mut body, boat, 180, |_, _| vec![1.0, 0.0], |_, _| {});
    let b_to = pos(&world, boat);
    let rowed = ((b_to[0] - b_from[0]).powi(2) + (b_to[2] - b_from[2]).powi(2)).sqrt();
    assert!(rowed > 0.01 && upright(&world, boat) > 0.9, "tiny boat rowed {rowed:.4} m, upright {:.2}", upright(&world, boat));
    act(&mut world, LOCAL_PLAYER, &mut body, Action::Leave);

    // 3. Tiny quadcopter lifts off cleanly under scaled gravity and uninflated mass.
    let pad = at(&mut world, 30.8, 46.0);
    let copter = place_scaled(&mut world, &mut body, "elements/modules/copter.wasm", pad, 0.0, TINY);
    sit(&mut world, &mut body, copter, 0);
    let c_from = pos(&world, copter);
    fly_for(&mut world, &mut body, copter, 180, [1.0, 0.0, 0.0], |_| {});
    let c_to = pos(&world, copter);
    assert!(c_to[1] - c_from[1] > 0.02, "tiny copter lifted off: {:.4} → {:.4}", c_from[1], c_to[1]);
    laws_hold(&mut world);
}

#[test]
fn an_amphibious_car_drives_and_swims_with_no_rule_written_for_it() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [34.0, 5.0, 36.0], PERSON).unwrap();
    // On the lawn east of the pond, facing west, into it.
    let amph = place(&mut world, &mut body, "elements/modules/amphibian.wasm", [34.0, 0.5, POND[1]], FRAC_PI_2);
    sit(&mut world, &mut body, amph, 0);
    let mut floated = false;
    let steps = drive_for(&mut world, &mut body, amph, 900, |_, _| vec![1.0, 0.0], |w, _| {
        let p = pos(w, amph);
        let deep = (p[0] - POND[0]).abs() < 2.5;
        if deep && above_ground(w, amph) > 0.15 {
            floated = true;
        }
    });
    assert!(steps.driven.iter().any(|d| d.parts > 0.0), "its parts did the work");
    let to = pos(&world, amph);
    assert!(floated, "over the middle of the pond its wheels touched nothing: it floated");
    assert!(to[0] < POND[0] - 7.0, "it crossed the pond and climbed out the far side: {to:?}");
    assert!(above_ground(&mut world, amph) < 0.08, "on its wheels again: {to:?}");
    assert!((to[2] - POND[1]).abs() < 2.0, "it kept its way across: {to:?}");
    laws_hold(&mut world);
}

#[test]
fn a_rowboat_rows_on_the_pond_but_cannot_drive_on_the_lawn() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [18.0, 40.0, 36.0], PERSON).unwrap();
    let afloat = place(&mut world, &mut body, "elements/modules/boat.wasm", [POND[0], LEVEL, POND[1]], -FRAC_PI_2);
    let ashore = place(&mut world, &mut body, "elements/modules/boat.wasm", [40.0, 0.5, 20.0], -FRAC_PI_2);
    for (boat, label) in [(afloat, "on the pond"), (ashore, "on the lawn")] {
        sit(&mut world, &mut body, boat, 0);
        let from = pos(&world, boat);
        let steps = drive_for(&mut world, &mut body, boat, 180, |_, _| vec![1.0, 0.0], |_, _| {});
        let to = pos(&world, boat);
        let went = ((to[0] - from[0]).powi(2) + (to[2] - from[2]).powi(2)).sqrt();
        let given: f32 = steps.driven.iter().map(|d| d.parts).sum();
        if boat == afloat {
            assert!(to[0] - from[0] > 1.0, "{label}, its oars row it east: {from:?} → {to:?}");
            assert!(given > 50.0, "{label}, the oars did the work: {given} J");
        } else {
            assert!(went < 0.02, "{label}, its oars push air: it went {went} m");
            assert!(given.abs() < 5.0, "{label}, its oars gave it next to nothing: {given} J");
        }
        assert!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Leave).is_done());
    }
    laws_hold(&mut world);
}

/// A lake laid on the lawn opens a basin in it (`elements/lake`): what drives and floats meets the
/// basin's bed and banks, not the lawn that was there (bodies of parts once asked the ground without
/// what an element opens in it, and drove over the water on grass that was gone).
#[test]
fn a_car_sinks_into_a_lake_laid_on_the_lawn_and_a_rowboat_floats_on_it() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [34.0, 5.0, 46.0], PERSON).unwrap();
    let lawn = world.ground_height(42.0, 44.0).unwrap();
    let lake = world.lake_at("elements/modules/lake.wasm", 42.0, 44.0, [6.0, 4.0], 1.6).expect("ground under the lake");
    let level = match &lake {
        Action::Place { pos, .. } => pos[1],
        _ => unreachable!(),
    };
    assert!(act(&mut world, LOCAL_PLAYER, &mut body, lake).is_done());
    let bed = world.ground_height(42.0, 44.0).unwrap();
    assert!(bed < level - 1.4 && bed < lawn - 1.0, "the basin's bed, under its water: {bed} (water at {level}, the lawn was at {lawn})");

    let car = place(&mut world, &mut body, "elements/modules/car.wasm", [44.5, level + 0.5, 44.0], 0.0);
    let c = pos(&world, car);
    assert!(c[1] < level - 0.8, "the car sank into the basin: {c:?}, the water at {level}, its bed at {bed}");
    assert!(above_ground(&mut world, car).abs() < 0.08, "it rests on the bed: {} above it", above_ground(&mut world, car));
    assert_eq!(world.medium_at([c[0], c[1] + 0.5, c[2]], 1.7), Medium::Water, "under water");

    let boat = place(&mut world, &mut body, "elements/modules/boat.wasm", [39.5, level, 44.0], 0.0);
    let b = pos(&world, boat);
    assert!((b[1] - level).abs() < 0.4, "the rowboat floats on the lake: {b:?}, the water at {level}");
    sit(&mut world, &mut body, boat, 0);
    let from = pos(&world, boat);
    drive_for(&mut world, &mut body, boat, 180, |_, _| vec![1.0, 0.0], |_, _| {});
    let to = pos(&world, boat);
    assert!(((to[0] - from[0]).powi(2) + (to[2] - from[2]).powi(2)).sqrt() > 0.8, "rowed on it: {from:?} → {to:?}");
    assert!((to[1] - level).abs() < 0.4, "still afloat: {to:?}");
    laws_hold(&mut world);
}

/// Who rides a body of parts goes where it goes, and is stopped where it is stopped: a bar of
/// stone over the pond, high enough for the rowboat's hull and too low for its rower, lets the bow
/// under it and stops the boat at the rower's head (the rower once passed through the stone).
#[test]
fn a_rower_is_not_rowed_through_stone_too_low_for_them() {
    // The bar across the pond, east of the boat: its underside a metre above the boat's keel as it
    // floats (its gunwales about 0.65 m), the rower's crown about 1.5 m.
    let bar_x = POND[0] + 2.5;
    let mut save = garden();
    save.edits.push(Edit::add(Shape::Box { half: [0.2, 0.15, 2.5], round: 0.02 }, [bar_x, LEVEL + 1.0, POND[1]], 0.0, Material::Stone, PERSON));
    let mut world = open(save);
    let mut body = Body::standing(&mut world.combined(), [18.0, 40.0, 36.0], PERSON).unwrap();
    let boat = place(&mut world, &mut body, "elements/modules/boat.wasm", [POND[0], LEVEL, POND[1]], -FRAC_PI_2);
    sit(&mut world, &mut body, boat, 0);
    let mut furthest = f32::MIN;
    drive_for(&mut world, &mut body, boat, 600, |_, _| vec![1.0, 0.0], |w, _| furthest = furthest.max(w.seat_place(boat, 0).unwrap().at[0]));
    let face = bar_x - 0.2;
    let reach = 0.15 * PERSON;
    // Pressed into it no deeper than any point of a body pushed back by what it touches.
    assert!(furthest + reach < face + 0.1, "the rower's head stopped at the stone: their seat came to x = {furthest}, its face at {face}");
    let to = pos(&world, boat);
    assert!(to[0] > POND[0] + 0.8, "the boat was rowed until the bow was under the bar: {to:?}");
    laws_hold(&mut world);
}

/// Flies the plane `id` east with `body` at its stick: full throttle; nose up to about 12° at take
/// off, then held near level once `cruise` m above the ground (as a pilot would). What `each` sees.
fn fly(world: &mut World, body: &mut Body, id: u32, ticks: u32, cruise: f32, mut each: impl FnMut(&mut World, u32)) -> Steps {
    let mut last = 0.0f32;
    drive_for(
        world,
        body,
        id,
        ticks,
        |w, _| {
            let speed = w.vehicle(id).map_or(0.0, |v| v.v[0]);
            let up = above_ground(w, id);
            let want = if speed < 9.0 { 0.0 } else if up < cruise { 0.24 } else { 0.03 };
            let p = pitch(w, id);
            let rate = p - last;
            last = p;
            vec![1.0, 0.0, ((want - p) * 4.0 - rate * 30.0).clamp(-1.0, 1.0)]
        },
        |w, k| each(w, k),
    )
}

#[test]
fn a_plane_flies_through_a_cloud_and_not_through_rock() {
    let mut world = open(garden());
    // Beside its wingtip, not under its tail: a body settling as the clock runs rests on whoever
    // stands under it.
    let mut body = Body::standing(&mut world.combined(), [15.0, 5.0, 54.0], PERSON).unwrap();
    // The runway: the lawn north of the garden's south wall (its wings 12.8 m from tip to tip), west
    // to east; a cloud over its far end, and a pillar of stone, three times the size of the one
    // carried, in the way beyond it.
    let plane = place(&mut world, &mut body, "elements/modules/plane.wasm", [15.0, 0.5, RUNWAY], -FRAC_PI_2);
    let cloud = place(&mut world, &mut body, "elements/modules/cloud.wasm", [44.5, -1.1, RUNWAY], 0.0);
    let rock = place_scaled(&mut world, &mut body, "elements/modules/pillar.wasm", [51.5, 0.0, RUNWAY], 0.0, 3.0);
    assert_eq!(world.medium_at([44.5, 2.0, RUNWAY], 1.7), Medium::Cloud, "the cloud is cloud");
    assert_eq!(world.footing(cloud), Some(plateau_engine::live::Footing::Ground));
    sit(&mut world, &mut body, plane, 0);
    // How high it came by its wings, before the cloud slowed it and the rock threw it back.
    let mut flew = 0.0f32;
    let mut through_cloud: Option<f32> = None;
    let mut after_cloud = 0.0f32;
    let mut fastest = 0.0f32;
    let mut at_last = 0.0f32;
    let steps = fly(&mut world, &mut body, plane, 420, 2.5, |w, _| {
        let p = pos(w, plane);
        if through_cloud.is_none() {
            flew = flew.max(above_ground(w, plane));
        }
        fastest = fastest.max(speed(w, plane));
        at_last = speed(w, plane);
        let middle = w.find(plane).unwrap().transform().local_to_world_point([0.0, 1.0, -0.4]);
        if w.medium_at(middle, 1.7) == Medium::Cloud {
            through_cloud.get_or_insert(p[0]);
        }
        if let Some(x) = through_cloud {
            after_cloud = after_cloud.max(p[0] - x);
        }
    });
    assert!(flew > 0.4, "it flew: its wheels {flew} m above the ground at most");
    assert!(through_cloud.is_some(), "it flew into the cloud");
    assert!(after_cloud > 3.0, "and on through it: {after_cloud} m on");
    assert!(steps.driven.iter().any(|d| d.within == "cloud"), "in cloud, as the world says");
    assert!(steps.moved.iter().any(|m| m.met == Some(Node::Element(rock))), "it met the rock");
    assert!(at_last < 0.2 * fastest, "and the rock stopped it: {at_last} m/s at last, {fastest} at most");
    laws_hold(&mut world);
}

#[test]
fn where_there_is_no_lift_a_plane_only_rolls() {
    let mut save = garden();
    save.rules.strengths = Strengths { lift: 0.0, ..Strengths::default() };
    // The rule book's strengths are saved, and read back the same.
    let text = save.to_text();
    assert!(text.contains("strengths gravity 9.81 wind 0 0 0 grip 1 lift 0"), "{text}");
    assert_eq!(WorldSave::from_text(&text).unwrap().rules.strengths, save.rules.strengths);
    let mut world = open(save);
    let mut body = Body::standing(&mut world.combined(), [12.0, 5.0, 46.0], PERSON).unwrap();
    let plane = place(&mut world, &mut body, "elements/modules/plane.wasm", [15.0, 0.5, RUNWAY], -FRAC_PI_2);
    sit(&mut world, &mut body, plane, 0);
    let mut flew = 0.0f32;
    fly(&mut world, &mut body, plane, 300, 2.5, |w, _| flew = flew.max(above_ground(w, plane)));
    assert!(flew < 0.3, "no lift here: it rolled, {flew} m above the ground at most");
    assert!(pos(&world, plane)[0] > 30.0, "its propeller still pushed it along");
    laws_hold(&mut world);
}

#[test]
fn parts_are_checked_on_load() {
    let wheel = PartSpec { kind: PartKind::Wheel, at: [0.0; 3], axis: [1.0, 0.0, 0.0], size: [0.3, 0.0, 0.0], mass: 10.0, power: 0.0, drives: 0, steers: 0.4, brakes: true };
    let motor = PartSpec { kind: PartKind::Motor, power: 5000.0, drives: 1, axis: [0.0, 1.0, 0.0], size: [0.0; 3], ..wheel };
    assert!(Parts { parts: vec![wheel, motor] }.check().is_ok());
    let hull = PartSpec { kind: PartKind::Hull, size: [1.0, 0.3, 1.0], ..wheel };
    let drives_hull = PartSpec { drives: 1, ..motor };
    assert!(Parts { parts: vec![hull, drives_hull] }.check().unwrap_err().to_string().contains("nothing drives"));
    assert!(Parts { parts: vec![wheel, PartSpec { drives: 1 << 5, ..motor }] }.check().is_err(), "a motor driving a part it has not");
    assert!(Parts { parts: vec![PartSpec { power: 10.0, ..wheel }] }.check().is_err(), "only a motor has power");
    assert!(Parts { parts: vec![PartSpec { at: [f32::NAN, 0.0, 0.0], ..wheel }] }.check().is_err());
    assert!(Parts { parts: vec![PartSpec { axis: [0.0; 3], ..wheel }] }.check().is_err(), "no axis");
    assert!(Parts { parts: vec![wheel; 33] }.check().is_err(), "too many");
    assert!(Parts { parts: vec![PartSpec { power: 3e6, ..motor }, wheel] }.check().is_err(), "too strong");
}

#[test]
fn driving_rowing_and_flying_replay_bit_for_bit() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("vehicles-replay");
    std::fs::create_dir_all(&dir).unwrap();
    let log_path = dir.join("session.jsonl");
    let _ = std::fs::remove_file(&log_path);
    let mut world = open(garden());
    let start = world.to_save();
    world.set_log(Some(ActionLog::create(&log_path).unwrap()));
    let mut body = Body::standing(&mut world.combined(), [34.0, 5.0, 36.0], PERSON).unwrap();
    let amph = place(&mut world, &mut body, "elements/modules/amphibian.wasm", [34.0, 0.5, POND[1]], FRAC_PI_2);
    sit(&mut world, &mut body, amph, 0);
    drive_for(&mut world, &mut body, amph, 240, |_, k| vec![1.0, if k > 120 { 0.4 } else { 0.0 }], |_, _| {});
    assert!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Leave).is_done());
    // Let it come to rest, as the window's clock would.
    for _ in 0..60 {
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Drive { ticks: 4 });
    }
    let mut expected = world.to_save();
    expected.seal(&repo()).unwrap();
    let at = world.find(amph).unwrap().transform();
    world.set_log(None);

    let mut replayed = open(start);
    let lines = ActionLog::read(&log_path).unwrap();
    assert!(lines.iter().any(|l| l.action.name() == "drive") && lines.iter().any(|l| l.action.name() == "work"));
    replay(&mut replayed, &lines).expect("every logged outcome comes out the same");
    let mut actual = replayed.to_save();
    actual.seal(&repo()).unwrap();
    assert_eq!(actual.to_text(), expected.to_text(), "the same world, bit for bit");
    let again = replayed.find(amph).unwrap().transform();
    assert_eq!(again.pos.map(f32::to_bits), at.pos.map(f32::to_bits));
    assert_eq!(again.rot.map(f32::to_bits), at.rot.map(f32::to_bits));
}



#[test]
fn brakes_slow_a_car_and_a_light_one_floats_but_cannot_swim() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [30.0, 5.0, 46.0], PERSON).unwrap();
    let car = place(&mut world, &mut body, "elements/modules/car.wasm", [30.0, 0.5, 46.0], -FRAC_PI_2);
    sit(&mut world, &mut body, car, 0);
    drive_for(&mut world, &mut body, car, 120, |_, _| vec![1.0, 0.0], |_, _| {});
    let before = speed(&world, car);
    assert!(before > 2.5, "under way: {before} m/s");
    // The brake held (its first button): its wheels slow it, as their grip lets them.
    for _ in 0..40 {
        assert!(work_holding(&mut world, &mut body, car, &[0.0, 0.0], 1).is_done());
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Drive { ticks: 1 });
    }
    let after = speed(&world, car);
    assert!(after < 0.3 * before, "braked: {before} → {after} m/s");
    assert!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Leave).is_done());

    // With a light motor (its first param), it weighs less than its wooden body displaces.
    let light = place_with(&mut world, &mut body, "elements/modules/car.wasm", [POND[0], 0.5, POND[1]], 0.0, 1.0, vec![1.0]);
    assert!(above_ground(&mut world, light) > 0.05, "the light car floats, low, its wheels off the bed: {} above it", above_ground(&mut world, light));
    sit(&mut world, &mut body, light, 0);
    let from = pos(&world, light);
    drive_for(&mut world, &mut body, light, 150, |_, _| vec![1.0, 0.0], |_, _| {});
    let to = pos(&world, light);
    let went = ((to[0] - from[0]).powi(2) + (to[2] - from[2]).powi(2)).sqrt();
    assert!(went < 0.15, "its wheels touch nothing on the water: it went {went} m");
    laws_hold(&mut world);
}

#[test]
fn a_sailboat_lies_still_in_calm_air_and_the_wind_fills_its_sail() {
    let mut save = garden();
    // Wind from the west on this tile alone, as the rule book may say for one tile.
    save.rules.set_strengths([0, 0], Strengths { wind: [6.0, 0.0, 0.0], ..Strengths::default() });
    let text = save.to_text();
    assert!(text.contains("strengths 0 0 gravity 9.81 wind 6 0 0 grip 1 lift 1"), "{text}");
    let again = WorldSave::from_text(&text).unwrap();
    assert_eq!(again.rules.strengths_at([10.0, 0.0, 10.0]).wind, [6.0, 0.0, 0.0]);
    assert_eq!(again.rules.strengths_at([70.0, 0.0, 10.0]).wind, [0.0; 3], "another tile keeps the world's");

    for (label, save) in [("calm", garden()), ("windy", save)] {
        let mut world = open(save);
        let mut body = Body::standing(&mut world.combined(), [18.0, 40.0, 36.0], PERSON).unwrap();
        // Facing east, its sail square across it.
        let boat = place(&mut world, &mut body, "elements/modules/sailboat.wasm", [POND[0] - 3.0, LEVEL, POND[1]], -FRAC_PI_2);
        let from = pos(&world, boat);
        for _ in 0..90 {
            world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Drive { ticks: 2 });
        }
        let to = pos(&world, boat);
        if label == "calm" {
            assert!(!world.vehicles_awake(), "{label}: it sleeps");
            assert!((to[0] - from[0]).abs() < 0.05, "{label}: it lies still: {from:?} → {to:?}");
        } else {
            assert!(world.vehicles_awake(), "{label}: the wind keeps it going");
            assert!(to[0] - from[0] > 1.0, "{label}: the wind pushed it east: {from:?} → {to:?}");
        }
        laws_hold(&mut world);
    }
}

#[test]
fn a_body_saved_while_it_moves_goes_on_as_it_went() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [30.0, 5.0, 46.0], PERSON).unwrap();
    let car = place(&mut world, &mut body, "elements/modules/car.wasm", [30.0, 0.5, 46.0], -FRAC_PI_2);
    sit(&mut world, &mut body, car, 0);
    drive_for(&mut world, &mut body, car, 90, |_, _| vec![1.0, 0.0], |_, _| {});
    assert!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Leave).is_done());
    // Let go, it rolls on; saved now, it is saved moving.
    let text = world.to_save().to_text();
    let line = text.lines().find(|l| l.starts_with("body ")).expect("a body record");
    assert!(line.starts_with(&format!("body {car} vel ")), "{line}");
    let mut again = open(WorldSave::from_text(&text).unwrap());
    let (v, w) = (world.vehicle(car).unwrap().v, world.vehicle(car).unwrap().w);
    assert_eq!(again.vehicle(car).map(|b| (b.v, b.w, b.awake)), Some((v, w, true)), "it goes on as it went");
    // Both roll on alike, to rest.
    let mut other = body.clone();
    for _ in 0..60 {
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Drive { ticks: 4 });
        again.apply(Actor { id: LOCAL_PLAYER, body: &mut other }, Action::Drive { ticks: 4 });
    }
    assert_eq!(pos(&world, car).map(f32::to_bits), pos(&again, car).map(f32::to_bits));
    assert!(!world.to_save().to_text().contains("\nbody "), "at rest, it is not saved moving");
}

/// Lets the body `id` settle where it is (no one working it), `n` drives of two ticks.
fn settle_for(world: &mut World, body: &mut Body, id: u32, n: u32) {
    world.wake(id);
    for _ in 0..n {
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut *body }, Action::Drive { ticks: 2 });
    }
}

#[test]
fn who_sits_in_a_boat_weighs_where_they_sit() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [18.0, 40.0, 36.0], PERSON).unwrap();
    // Facing east: its bow east, its stern west.
    let boat = place(&mut world, &mut body, "elements/modules/boat.wasm", [POND[0], LEVEL, POND[1]], -FRAC_PI_2);
    let empty = pitch(&world, boat);
    // In the stern thwart, its stern goes down and its bow up.
    sit(&mut world, &mut body, boat, 1);
    settle_for(&mut world, &mut body, boat, 240);
    let stern = pitch(&world, boat);
    assert!(stern - empty > 0.02, "trimmed by the stern: its bow up {:.1}° (empty {:.1}°)", stern.to_degrees(), empty.to_degrees());
    assert!(act(&mut world, LOCAL_PLAYER, &mut body, Action::Leave).is_done());
    // At the oars, nearer its middle, it trims less.
    sit(&mut world, &mut body, boat, 0);
    settle_for(&mut world, &mut body, boat, 240);
    let oars = pitch(&world, boat);
    assert!((oars - empty).abs() < 0.5 * (stern - empty), "at its oars it lies nearer level: {:.1}° (in the stern {:.1}°)", oars.to_degrees(), stern.to_degrees());
    laws_hold(&mut world);
}

#[test]
fn a_carved_car_still_drives_taking_its_carving_along() {
    use plateau_engine::edit::{Edit, Shape};
    use plateau_engine::live::SculptTarget;
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [42.0, 5.0, 46.0], PERSON).unwrap();
    // Facing east, on the lawn.
    let car = place(&mut world, &mut body, "elements/modules/car.wasm", [36.0, 0.5, 42.0], -FRAC_PI_2);
    let at = pos(&world, car);
    // A ball carved into its north side, as one carves the terrain: it is promoted, carved.
    let side = plateau_engine::body::look(&mut world.combined(), [at[0] as f64, at[1] as f64 + 0.6, at[2] as f64 - 3.0], [0.0, 0.0, 1.0], PERSON, 4.0).unwrap().unwrap()[2] as f32;
    let edit = Edit::carve(Shape::Sphere { radius: 0.15 }, [at[0], at[1] + 0.6, side + 0.05], 0.02, None, PERSON);
    let carved = world.apply_settled(
        Actor { id: LOCAL_PLAYER, body: &mut body },
        Action::Sculpt { edit, hit: [at[0], at[1] + 0.6, side], tool: plateau_engine::physics::Tool::Saw, target: SculptTarget::Terrain { aimed: Some(car) } },
    );
    assert!(carved.is_done(), "{carved:?}");
    assert!(world.find(car).unwrap().is_promoted(), "carved, it is promoted");
    assert!(world.is_vehicle(car), "and a body of parts still");
    // Where the ball was carved, in the car's own frame.
    let centre = [at[0], at[1] + 0.6, side + 0.05];
    let local = world.find(car).unwrap().transform().world_to_local_point(centre);
    let solid_at = |world: &mut World, p: [f32; 3]| {
        let mut out = Vec::new();
        plateau_engine::Region::sample(&mut world.combined(), &[p], PERSON, &mut out).unwrap();
        out[0].distance
    };
    assert!(solid_at(&mut world, centre) > 0.0, "carved out of its side");
    laws_hold(&mut world);

    // Driven east, it goes, and its carving with it: a ball out of its side where it now is.
    sit(&mut world, &mut body, car, 0);
    let from = pos(&world, car);
    drive_for(&mut world, &mut body, car, 240, |_, _| vec![1.0, 0.0], |_, _| {});
    let to = pos(&world, car);
    assert!(to[0] - from[0] > 4.0, "it drove east: {from:?} → {to:?}");
    let pl = world.find(car).unwrap().clone();
    assert!(!pl.local_edits.is_empty(), "the carve went with it, as its own");
    let hole = pl.transform().local_to_world_point(local);
    assert!(solid_at(&mut world, hole) > 0.0, "its side carved where it now is: {hole:?}");
    // And none is left where it was: what the carve took out of it, it took along.
    assert!(solid_at(&mut world, centre) > 0.0 && (hole[0] - centre[0]).abs() > 3.0);
    assert!(above_ground(&mut world, car) < 0.12, "on its wheels: {}", above_ground(&mut world, car));
    laws_hold(&mut world);
}

/// How far the body `id`'s lowest point of its solid is above the ground under its middle.
fn height_over_ground(world: &mut World, id: u32) -> f32 {
    let p = pos(world, id);
    p[1] - world.ground_height(p[0], p[2]).unwrap()
}

#[test]
fn a_strider_walks_on_its_legs() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    // Facing east, on the lawn.
    let strider = place(&mut world, &mut body, "elements/modules/strider.wasm", [36.0, 0.5, 42.0], -FRAC_PI_2);
    assert_eq!(world.footing(strider), Some(plateau_engine::live::Footing::Body));
    let parts = world.runtime.parts_of(strider).unwrap().clone();
    assert_eq!(parts.parts.iter().filter(|p| p.kind == PartKind::Leg).count(), 4, "four legs");
    // Not worked, it stands where it is.
    let at = pos(&world, strider);
    for _ in 0..30 {
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Drive { ticks: 2 });
    }
    assert!((pos(&world, strider)[0] - at[0]).abs() < 1e-3, "standing, it does not creep");
    assert!(height_over_ground(&mut world, strider).abs() < 0.15, "on its feet: {}", height_over_ground(&mut world, strider));
    sit(&mut world, &mut body, strider, 0);
    let from = pos(&world, strider);
    let steps = drive_for(&mut world, &mut body, strider, 300, |_, _| vec![1.0, 0.0], |_, _| {});
    let to = pos(&world, strider);
    assert!(to[0] - from[0] > 2.0, "it walked east: {from:?} → {to:?}");
    assert!(steps.driven.iter().map(|d| d.parts).sum::<f32>() > 100.0, "its legs did the work");
    assert!(height_over_ground(&mut world, strider).abs() < 0.2, "on its feet still: {}", height_over_ground(&mut world, strider));
    // Turned left (its right legs driven harder), it turns left: north, from facing east.
    let yaw0 = world.find(strider).unwrap().transform().local_to_world_dir([0.0, 0.0, -1.0]);
    drive_for(&mut world, &mut body, strider, 320, |_, _| vec![0.3, 1.0], |_, _| {});
    let yaw1 = world.find(strider).unwrap().transform().local_to_world_dir([0.0, 0.0, -1.0]);
    let turned = (yaw0[0] * yaw1[2] - yaw0[2] * yaw1[0]).asin();
    assert!(turned < -0.3, "turned left: {yaw0:?} → {yaw1:?}");
    laws_hold(&mut world);
}

#[test]
fn a_quadcopter_rises_on_its_rotors_and_not_where_nothing_lifts() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    let copter = place(&mut world, &mut body, "elements/modules/copter.wasm", [36.0, 0.5, 40.0], 0.0);
    assert_eq!(world.runtime.parts_of(copter).unwrap().parts.iter().filter(|p| p.kind == PartKind::Rotor).count(), 4);
    let ground = height_over_ground(&mut world, copter);
    sit(&mut world, &mut body, copter, 0);
    let tilt_of = |w: &World| {
        let up = w.find(copter).unwrap().transform().local_to_world_dir([0.0, 1.0, 0.0]);
        up[1].clamp(-1.0, 1.0).acos()
    };
    // Its lever pushed up (W) and held: up off the lawn, and level as it goes.
    let mut tilt = 0.0f32;
    fly_for(&mut world, &mut body, copter, 240, [1.0, 0.0, 0.0], |w| tilt = tilt.max(tilt_of(w)));
    let high = height_over_ground(&mut world, copter);
    assert!(high - ground > 3.0, "it rose on its rotors: {ground} → {high} m");
    assert!(tilt < 0.3, "level as it rose: tilted {tilt} rad at most");
    // Turned left (A), the pair of rotors leaning left worked harder: it turns left, still level.
    let ahead = |w: &World| w.find(copter).unwrap().transform().local_to_world_dir([0.0, 0.0, -1.0]);
    let (a0, mut tilt) = (ahead(&world), 0.0f32);
    fly_for(&mut world, &mut body, copter, 120, [0.0, 1.0, 0.0], |w| tilt = tilt.max(tilt_of(w)));
    let a1 = ahead(&world);
    let turned = (a0[0] * a1[2] - a0[2] * a1[0]).asin();
    assert!(turned < -0.3, "it turned left: {a0:?} → {a1:?} ({turned} rad)");
    assert!(tilt < 0.3, "level as it turned: tilted {tilt} rad at most");
    // Let go of the turn, it stops turning about where it was turned to.
    fly_for(&mut world, &mut body, copter, 180, [0.0, 0.0, 0.0], |_| {});
    let a2 = ahead(&world);
    fly_for(&mut world, &mut body, copter, 60, [0.0, 0.0, 0.0], |_| {});
    let a3 = ahead(&world);
    let still = (a2[0] * a3[2] - a2[2] * a3[0]).asin().abs();
    assert!(still < 0.1, "it stopped turning: {still} rad in a second");
    // The up arrow (pitch below nought, a stick pushed): nose down, and it gathers way forward.
    let along = |w: &World| {
        let f = ahead(w);
        let v = w.vehicle(copter).unwrap().v;
        v[0] * f[0] + v[2] * f[2]
    };
    let before = along(&world);
    fly_for(&mut world, &mut body, copter, 120, [0.0, 0.0, -1.0], |_| {});
    let gained = along(&world) - before;
    assert!(gained > 0.5, "the up arrow took it forward: {before} → {} m/s", along(&world));
    // Its lever pulled down (S) and held: its rotors stop, it comes down and rests on its skids.
    // It falls from high up and lands hard, and sinks a little into the lawn before it rises out
    // and stands (a contact that gives under a hard landing): it is looked at once it has stood.
    fly_for(&mut world, &mut body, copter, 900, [-1.0, 0.0, 0.0], |_| {});
    let down = height_over_ground(&mut world, copter);
    assert!((down - ground).abs() < 0.3, "back on the lawn: {down} m (it stood at {ground})");
    laws_hold(&mut world);
    // Where the rule book lets nothing lift, its rotors lift nothing.
    world.rules.strengths = Strengths { lift: 0.0, ..world.rules.strengths };
    fly_for(&mut world, &mut body, copter, 240, [1.0, 0.0, 0.0], |_| {});
    assert!((height_over_ground(&mut world, copter) - ground).abs() < 0.3, "no lift, no rising: {}", height_over_ground(&mut world, copter));
    laws_hold(&mut world);
}

/// Works `id`'s control with `axes` and runs the world's clock a sixtieth of a second, `n` times, as
/// the window does: what it asks of its parts is asked on the world's clock (a lever moved for so
/// long), and its body is driven by it.
fn fly_for(world: &mut World, body: &mut Body, id: u32, n: u32, axes: [f32; 3], mut each: impl FnMut(&mut World)) {
    for _ in 0..n {
        let w = work(world, body, id, &axes);
        assert!(w.is_done(), "working it: {w:?}");
        world.tick(1.0 / 60.0, Actor { id: LOCAL_PLAYER, body: &mut *body }, &plateau_engine::PlayerState::default(), 0, 0);
        each(world);
    }
}

/// Whatever drives on wheels, put on the lawn turned each way, so that some creep back as the ground falls:
/// at full throttle it gets going (two cars on a shared lawn crept back at full throttle for good, found by
/// `net/tests/together.rs`, 2026-12-31).
#[test]
fn what_creeps_back_gets_going() {
    let mut driven = std::collections::BTreeSet::new();
    let mut stuck = Vec::new();
    for el in open(garden()).catalog.discover() {
        for (k, at) in (0..8).flat_map(|k| [[38.0, 48.0], [47.0, 45.3]].map(|at| (k, at))) {
            let mut world = open(garden());
            let mut body = Body::standing(&mut world.combined(), [36.0, 3.0, 50.0], PERSON).unwrap();
            let ground = world.ground_height(at[0], at[1]).unwrap();
            let put = Action::Place { module: el.module.clone(), pos: [at[0], ground, at[1]], yaw: k as f32 * 0.5 * FRAC_PI_2, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(7), params: Vec::new() };
            let Outcome::Done(done) = act(&mut world, LOCAL_PLAYER, &mut body, put) else { continue };
            let id = done.added[0];
            let Some(parts) = world.runtime.parts_of(id).cloned() else { break };
            let wheels = parts.parts.iter().enumerate().any(|(k, p)| p.kind == PartKind::Wheel && parts.motors_of(k).next().is_some());
            let seat = world.runtime.affordances_of(id).and_then(|a| a.controls.first().and_then(|c| c.seat));
            let (true, Some(seat)) = (wheels, seat) else { break };
            sit(&mut world, &mut body, id, seat);
            // Let go of, it creeps the way the ground falls.
            drive_for(&mut world, &mut body, id, 40, |_, _| vec![0.0, 0.0], |_, _| {});
            let from = pos(&world, id);
            drive_for(&mut world, &mut body, id, 60, |_, _| vec![1.0, 0.0], |_, _| {});
            let to = pos(&world, id);
            let gone = ((to[0] - from[0]).powi(2) + (to[2] - from[2]).powi(2)).sqrt();
            if gone < 0.5 {
                stuck.push(format!("{} at {at:?}, turned {k} eighths: {gone:.3} m in a second", el.name));
            }
            driven.insert(el.name.clone());
        }
    }
    println!("{driven:?}");
    assert!(driven.len() >= 2 && stuck.is_empty(), "of {driven:?}: {stuck:#?}");
}

#[test]
fn a_jet_kart_is_pushed_by_its_jet_and_its_free_wheels_only_roll() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    // Facing east, on the lawn.
    let kart = place(&mut world, &mut body, "elements/modules/jetkart.wasm", [36.0, 0.5, 42.0], -FRAC_PI_2);
    let parts = world.runtime.parts_of(kart).unwrap().clone();
    assert!(parts.parts.iter().any(|p| p.kind == PartKind::Jet));
    assert!(parts.parts.iter().filter(|p| p.kind == PartKind::Wheel).all(|p| p.power == 0.0), "its wheels are driven by nothing");
    sit(&mut world, &mut body, kart, 0);
    let from = pos(&world, kart);
    let mut fastest = 0.0f32;
    let steps = drive_for(&mut world, &mut body, kart, 240, |_, _| vec![1.0, 0.0], |w, _| fastest = fastest.max(speed(w, kart)));
    let to = pos(&world, kart);
    assert!(to[0] - from[0] > 4.0, "its jet pushed it east: {from:?} → {to:?}");
    assert!(fastest > 1.5, "{fastest} m/s");
    assert!(steps.driven.iter().map(|d| d.parts).sum::<f32>() > 200.0, "its jet did the work");
    assert!(above_ground(&mut world, kart) < 0.1, "on its wheels: {}", above_ground(&mut world, kart));
    // Braked, it stops.
    for _ in 0..240 {
        work_holding(&mut world, &mut body, kart, &[0.0, 0.0], 1);
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Drive { ticks: 1 });
    }
    assert!(speed(&world, kart) < 0.1, "braked to a stop: {} m/s", speed(&world, kart));
    laws_hold(&mut world);
}

/// Placing a body of parts high above the lawn spends at most `SETTLE_AT_ONCE` during `Place`,
/// leaving it awake to finish settling over subsequent `Action::Drive` ticks, and replays bit for bit.
#[test]
fn a_placed_vehicle_settles_within_budget_and_finishes_on_the_clock() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("vehicles-bounded-settle");
    std::fs::create_dir_all(&dir).unwrap();
    let log_path = dir.join("session.jsonl");
    let _ = std::fs::remove_file(&log_path);
    let mut world = open(garden());
    let start = world.to_save();
    world.set_log(Some(ActionLog::create(&log_path).unwrap()));
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 46.0], PERSON).unwrap();
    let place_action = Action::Place {
        module: "elements/modules/car.wasm".into(),
        pos: [36.0, 3.0, 46.0],
        yaw: 0.0,
        rot: None,
        scale: 1.0,
        fitted: false,
        opening: None,
        seed: Some(5),
        params: Vec::new(),
    };
    let placed = world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, place_action);
    let car = match placed {
        Outcome::Done(s) => s.added[0],
        other => panic!("place car: {other:?}"),
    };
    // Dropped from 3 m up, it cannot finish settling within `SETTLE_AT_ONCE`, so it stays awake.
    assert!(world.vehicle(car).is_some_and(|v| v.awake), "car stayed awake after bounded initial settle");
    for _ in 0..SETTLE_TICKS.div_ceil(MOST_DRIVE_TICKS) {
        if !world.vehicles_awake() {
            break;
        }
        world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Drive { ticks: MOST_DRIVE_TICKS });
    }
    assert!(!world.vehicles_awake(), "car finished settling on the clock");
    assert!(above_ground(&mut world, car).abs() < 0.1, "rests on the lawn: {}", above_ground(&mut world, car));
    let mut expected = world.to_save();
    expected.seal(&repo()).unwrap();
    let at = world.find(car).unwrap().transform();
    world.set_log(None);

    let mut replayed = open(start);
    let lines = ActionLog::read(&log_path).unwrap();
    replay(&mut replayed, &lines).expect("every logged outcome comes out the same");
    let mut actual = replayed.to_save();
    actual.seal(&repo()).unwrap();
    assert_eq!(actual.to_text(), expected.to_text(), "bounded settle + clock drives replay bit for bit");
    let again = replayed.find(car).unwrap().transform();
    assert_eq!(again.pos.map(f32::to_bits), at.pos.map(f32::to_bits));
    assert_eq!(again.rot.map(f32::to_bits), at.rot.map(f32::to_bits));
    laws_hold(&mut world);
}

/// A row of `axes` that keeps a rowboat rowed ahead.
fn rowed(_: &mut World, _: u32) -> Vec<f32> {
    vec![1.0, 0.0]
}

/// Rowed into an empty amphibious car afloat (the tester's: G17), a boat does not stop at it as at a
/// wall: the car is pushed off, the two go on together by how heavy they are, and nothing is gained.
#[test]
fn a_boat_pushes_off_the_craft_it_runs_into() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [36.0, 20.0, 46.0], PERSON).unwrap();
    let car = place(&mut world, &mut body, "elements/modules/amphibian.wasm", [22.0, LEVEL - 0.1, 34.0], FRAC_PI_2);
    let boat = place(&mut world, &mut body, "elements/modules/boat.wasm", [22.0, LEVEL - 0.1, 39.0], 0.0);
    sit(&mut world, &mut body, boat, 0);
    let from = pos(&world, car);
    let (mut fastest, mut met) = (0.0f32, None);
    let steps = drive_for(&mut world, &mut body, boat, 420, rowed, |w, k| {
        if met.is_none() {
            fastest = fastest.max(speed(w, boat));
            if speed(w, car) > 0.02 {
                met = Some((k, 0.0, 0.0));
            }
        } else if let Some(m) = met.as_mut().filter(|m| m.0 + 20 == k) {
            (m.1, m.2) = (speed(w, boat), speed(w, car));
        }
    });
    let (at, boat_then, car_then) = met.expect("the car never moved");
    println!("met at {at}: {fastest} m/s, then {boat_then} and {car_then}; car from {from:?} to {:?}", pos(&world, car));
    assert!(boat_then < 0.75 * fastest && boat_then > 0.1 * fastest, "the boat loses some of its speed: {boat_then} of {fastest}");
    assert!(car_then < fastest, "none is gained: {car_then} of {fastest}");
    assert!(from[2] - pos(&world, car)[2] > 0.3, "pushed on: {from:?} to {:?}", pos(&world, car));
    let last = pos(&world, boat);
    assert!(39.0 - last[2] > 1.5, "the boat goes on: {last:?}");
    assert!(steps.moved.iter().any(|m| m.what == Node::Element(boat) && m.pushed.contains(&Node::Element(car))));
    // Let be, both come to rest.
    settle_for(&mut world, &mut body, boat, 900);
    laws_hold(&mut world);
}

/// A log afloat, run into at its end, is pushed off and turned, and stops in the water by itself.
#[test]
fn a_boat_pushes_off_a_log_afloat() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [36.0, 20.0, 46.0], PERSON).unwrap();
    let log = place(&mut world, &mut body, "elements/modules/log.wasm", [22.6, LEVEL + 0.1, 35.5], 0.0);
    let boat = place(&mut world, &mut body, "elements/modules/boat.wasm", [22.0, LEVEL - 0.1, 39.0], 0.0);
    sit(&mut world, &mut body, boat, 0);
    let (from, turned) = (pos(&world, log), world.find(log).unwrap().transform().rot);
    drive_for(&mut world, &mut body, boat, 420, rowed, |_, _| {});
    let to = world.find(log).unwrap().transform();
    println!("log {from:?} {turned:?} to {to:?}; boat {:?}", pos(&world, boat));
    assert!(from[2] - to.pos[2] > 0.3, "pushed on: {from:?} to {to:?}");
    assert!((from[1] - to.pos[1]).abs() < 0.1, "it floats as it did");
    laws_hold(&mut world);
}

/// Another's craft, in a world where that may not be taken, is a wall to who rows into it.
#[test]
fn a_locked_craft_is_not_pushed_off() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [36.0, 20.0, 46.0], PERSON).unwrap();
    let theirs = Action::Place { module: "elements/modules/amphibian.wasm".into(), pos: [22.0, LEVEL - 0.1, 34.0], yaw: FRAC_PI_2, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: vec![] };
    let car = match act(&mut world, "ann", &mut body, theirs) {
        Outcome::Done(s) => s.added[0],
        other => panic!("{other:?}"),
    };
    settle_on_the_clock(&mut world, &mut body);
    let boat = place(&mut world, &mut body, "elements/modules/boat.wasm", [22.0, LEVEL - 0.1, 39.0], 0.0);
    let o = act(&mut world, "ann", &mut body, Action::Lock { id: car, locked: true });
    assert!(o.is_done(), "{o:?}");
    sit(&mut world, &mut body, boat, 0);
    let from = pos(&world, car);
    drive_for(&mut world, &mut body, boat, 420, rowed, |_, _| {});
    assert!((from[2] - pos(&world, car)[2]).abs() < 0.05, "{from:?} to {:?}", pos(&world, car));
}

/// A quadcopter's rotors are as solid as the discs they sweep: flown at the garden's wall, they stop at
/// it (they went a metre into it: G16), and through a cloud or leaves they go.
#[test]
fn a_rotor_stops_at_a_wall() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [36.0, 20.0, 46.0], PERSON).unwrap();
    let copter = place(&mut world, &mut body, "elements/modules/copter.wasm", [50.0, 0.3, 40.0], -FRAC_PI_2);
    sit(&mut world, &mut body, copter, 0);
    let parts = world.runtime.parts_of(copter).unwrap().clone();
    let discs = plateau_engine::vehicle::blades(&parts);
    let mut farthest = f32::MIN;
    let mut deepest = 0.0f32;
    fly_for(&mut world, &mut body, copter, 90, [1.0, 0.0, 0.0], |_| {});
    fly_for(&mut world, &mut body, copter, 22, [-1.0, 0.0, 0.0], |_| {});
    fly_for(&mut world, &mut body, copter, 600, [0.0, 0.0, -0.4], |w| {
        let tf = w.find(copter).unwrap().transform();
        let pts: Vec<[f32; 3]> = discs.iter().map(|p| tf.local_to_world_point(p.0)).collect();
        farthest = pts.iter().fold(farthest, |m, p| m.max(p[0]));
        let mut out = Vec::new();
        plateau_engine::Region::sample(&mut w.region, &pts, PERSON, &mut out).unwrap();
        deepest = out.iter().filter(|a| a.material.is_solid()).fold(deepest, |m, a| m.min(a.distance));
    });
    println!("as far as {farthest}, {deepest} in; at {:?}", pos(&world, copter));
    assert!((EAST_WALL - 0.4..EAST_WALL + 0.2).contains(&farthest), "it came to the wall and no further: {farthest}");
    assert!(deepest > -0.08, "its rotors went {deepest} into it");
    let up = |w: &World, id: u32| w.find(id).unwrap().transform().local_to_world_dir([0.0, 1.0, 0.0])[1];
    assert!(up(&world, copter) > 0.9, "it does not tumble over it: {}", up(&world, copter));
    // Put down with its rotors against the summerhouse's wall (the tester's, G19), it rises from there.
    let mut body = Body::standing(&mut world.combined(), [22.0, 20.0, 27.0], PERSON).unwrap();
    let by = place(&mut world, &mut body, "elements/modules/copter.wasm", [18.38972, 0.0461, 23.884964], 0.0);
    println!("by the wall it stands at {:?}, up {}", pos(&world, by), up(&world, by));
    sit(&mut world, &mut body, by, 0);
    let from = pos(&world, by);
    fly_for(&mut world, &mut body, by, 100, [1.0, 0.0, 0.0], |_| {});
    fly_for(&mut world, &mut body, by, 120, [0.0, 0.0, 0.0], |_| {});
    let to = pos(&world, by);
    println!("then {to:?}, up {}", up(&world, by));
    assert!(to[1] > from[1] + 0.5 && up(&world, by) > 0.9, "{from:?} to {to:?}");
}

/// An oar goes through nothing (G16): with its boat beside another craft or at the bank it is lifted or
/// swung clear of it, and over open water it is as it is rowed.
#[test]
fn an_oar_gives_way_to_what_is_in_its_way() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [36.0, 20.0, 46.0], PERSON).unwrap();
    let boat = place(&mut world, &mut body, "elements/modules/boat.wasm", [22.0, LEVEL - 0.1, 37.0], 0.0);
    let at = pos(&world, boat);
    assert!(world.oars_aside(at, 30.0).is_empty(), "over open water: {:?}", world.oars_aside(at, 30.0));
    let car = place(&mut world, &mut body, "elements/modules/amphibian.wasm", [24.1, LEVEL - 0.1, 37.0], 0.0);
    world.clock += 60;
    let began = std::time::Instant::now();
    let aside = world.oars_aside(at, 30.0);
    println!("{aside:?} in {:?}", began.elapsed());
    assert_eq!(aside.keys().copied().collect::<Vec<_>>(), [(boat, 2)], "the starboard one alone, over #{car}");
    // Turned so, no point of it is in the car.
    let live = &world.scene.dynamic[&(boat, 2)];
    let oar = live.instance;
    let mesh = world.runtime.local_scene_of(boat).unwrap().meshes[oar.mesh as usize].clone();
    let points = |turn: [f32; 4]| -> Vec<[f32; 3]> {
        let rot = plateau_engine::compose::quat_mul(turn, oar.rot);
        // Along each of its faces' edges, too: a hull is thin.
        let at = |i: u32| plateau_engine::compose::PlacementTransform::with_rot(oar.pos, rot, 1.0).local_to_world_point(mesh.vertices[i as usize].pos);
        mesh.indices.chunks(3).flat_map(|t| (0..=60).map(move |k| k as f32 / 60.0).map(move |s| [0, 1, 2].map(|a| at(t[0])[a] * (1.0 - s) + at(t[1])[a] * s))).collect()
    };
    let within = |world: &mut World, pts: &[[f32; 3]]| {
        let mut out = Vec::new();
        plateau_engine::Region::sample(&mut world.combined(), pts, PERSON, &mut out).unwrap();
        out.iter().filter(|a| a.distance < 0.0 && a.material.is_solid()).count()
    };
    let (as_rowed, turned) = (points([0.0, 0.0, 0.0, 1.0]), points(aside[&(boat, 2)]));
    let tf = world.find(car).unwrap().transform();
    let solid = world.catalog.mesh_sdf_of(&world.find(car).unwrap().clone()).unwrap().unwrap();
    let in_car = |pts: &[[f32; 3]]| pts.iter().filter(|p| solid.sample(tf.world_to_local_point(**p), 1.0).is_some_and(|a| a.distance < 0.0)).count();
    assert!(in_car(&as_rowed) > 0 && in_car(&turned) == 0, "{} of its points in the car, turned {}", in_car(&as_rowed), in_car(&turned));
    assert_eq!(within(&mut world, &turned), 0);
}

/// Turned over on the lawn, or laid on a side, a vehicle lies on its own solid (or a wheel's rim), not on what its
/// parts would reach the other way up: a strider on its back stood 4 cm over the grass on its legs' reach.
#[test]
fn turned_over_a_vehicle_lies_on_its_own_solid() {
    let mut world = open(garden());
    let mut body = Body::of_size(PERSON);
    body.feet = [30.0, 0.0, 44.0];
    let (mut turned, mut wrong) = (0, Vec::new());
    for el in world.catalog.discover() {
        let put = Action::Place { module: el.module.clone(), pos: [44.0, 0.3, 40.0], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: vec![] };
        let Outcome::Done(put) = act(&mut world, LOCAL_PLAYER, &mut body, put) else { continue };
        let id = put.added[0];
        let save = world.to_save();
        let vehicle = world.is_vehicle(id);
        let span = world.physics_of(id).map_or(0.0, |p| p.world_span);
        act(&mut world, LOCAL_PLAYER, &mut body, Action::Remove { id });
        if !vehicle {
            continue;
        }
        for lean in [std::f32::consts::PI, 0.5 * std::f32::consts::PI, -0.5 * std::f32::consts::PI] {
            let mut save = save.clone();
            save.bodies = vec![plateau_engine::SavedBody { id, v: [0.0, -0.1, 0.0], w: [0.0; 3] }];
            let (s, c) = (f32::sin(0.5 * lean), f32::cos(0.5 * lean));
            save.elements.iter_mut().find(|e| e.id == id).unwrap().set_transform(plateau_engine::compose::PlacementTransform::with_rot([44.0, 0.2 + 0.8 * span, 40.0], [0.0, 0.0, -s, c], 1.0));
            let mut w = open(save);
            w.wake(id);
            for _ in 0..1800 / MOST_DRIVE_TICKS {
                act(&mut w, LOCAL_PLAYER, &mut body, Action::Drive { ticks: MOST_DRIVE_TICKS });
                if !w.vehicle(id).unwrap().awake {
                    break;
                }
            }
            turned += 1;
            let at = w.find(id).unwrap().transform();
            // Over each face of its solid, round the rim of each wheel, and at each foot.
            let scene = w.runtime.local_scene_of(id).unwrap().clone();
            let mut pts = Vec::new();
            for i in scene.instances.iter().filter(|i| i.solid) {
                let mesh = &scene.meshes[i.mesh as usize];
                for t in mesh.indices.as_chunks::<3>().0 {
                    let q = t.map(|k| at.local_to_world_point(plateau_engine::scene::instance_local_to_world(mesh.vertices[k as usize].pos, i)));
                    pts.extend((0..=8).flat_map(|a| (0..=8 - a).map(move |b| (a as f32 / 8.0, b as f32 / 8.0))).map(|(a, b)| [0, 1, 2].map(|k| q[0][k] + a * (q[1][k] - q[0][k]) + b * (q[2][k] - q[0][k]))));
                }
            }
            for p in w.runtime.parts_of(id).unwrap().parts.iter().filter(|p| p.kind == PartKind::Wheel) {
                let hub = at.local_to_world_point(p.at);
                pts.extend((0..16).map(|k| at.local_to_world_dir([0.0, f32::cos(k as f32 * std::f32::consts::FRAC_PI_8), f32::sin(k as f32 * std::f32::consts::FRAC_PI_8)])).map(|d| [0, 1, 2].map(|a| hub[a] + p.size[0] * d[a])));
            }
            pts.extend(w.runtime.parts_of(id).unwrap().parts.iter().filter(|p| p.kind == PartKind::Leg).map(|p| at.local_to_world_point([p.at[0], p.at[1] - p.size[0], p.at[2]])));
            let mut there = Vec::new();
            plateau_engine::Region::sample(&mut w.region, &pts, PERSON, &mut there).unwrap();
            let gap = there.iter().map(|a| a.distance).fold(f32::INFINITY, f32::min);
            if gap > 0.004 * span {
                wrong.push(format!("{} turned {lean:.2}: {:.1} cm over the ground ({:.1} % of it), up {:.2}, awake {}", el.name, 100.0 * gap, 100.0 * gap / span, upright(&w, id), w.vehicle(id).unwrap().awake));
            }
        }
    }
    assert!(turned > 20 && wrong.is_empty(), "{turned} turned over; {wrong:#?}");
}

/// Thrown at the garden's wall any way round, every body that moves by its parts comes to rest, borne from
/// below: none hangs there by what its blades sweep (G83), nor in the air.
#[test]
fn nothing_hangs_at_a_wall_by_its_blades() {
    let mut world = open(garden());
    let mut body = Body::of_size(PERSON);
    body.feet = [30.0, 0.0, 44.0];
    let (mut thrown, mut wrong) = (0, Vec::new());
    for el in world.catalog.discover() {
        let put = Action::Place { module: el.module.clone(), pos: [44.0, 0.3, 40.0], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: vec![] };
        let Outcome::Done(put) = act(&mut world, LOCAL_PLAYER, &mut body, put) else { continue };
        let id = put.added[0];
        if !world.is_vehicle(id) {
            act(&mut world, LOCAL_PLAYER, &mut body, Action::Remove { id });
            continue;
        }
        let blades = world.runtime.parts_of(id).unwrap().parts.iter().filter(|p| matches!(p.kind, PartKind::Rotor | PartKind::Propeller)).count();
        let reach = 0.5 * world.physics_of(id).unwrap().world_span;
        let save = world.to_save();
        act(&mut world, LOCAL_PLAYER, &mut body, Action::Remove { id });
        let leans = if blades > 1 { vec![0.5, 1.1, 1.6, 2.2, 3.1] } else { vec![0.5, 1.6] };
        for (lean, high, yaw) in leans.iter().flat_map(|&l| [(l, 1.7, 0.0), (l, 2.7, 0.8), (l, 2.7, 2.0), (l, 3.3, 3.9)]) {
            let mut save = save.clone();
            save.bodies = vec![plateau_engine::SavedBody { id, v: [6.0, 0.0, 0.0], w: [0.0; 3] }];
            // Its side towards the wall's inner face or its rounded top, and leaning towards it.
            let turn = plateau_engine::compose::euler_quat(yaw, 0.0, 0.0);
            let (s, c) = (f32::sin(0.5 * lean), f32::cos(0.5 * lean));
            let pl = save.elements.iter_mut().find(|e| e.id == id).unwrap();
            pl.set_transform(plateau_engine::compose::PlacementTransform::with_rot([EAST_WALL - 1.3 * reach, high, 30.8], plateau_engine::compose::quat_mul([0.0, 0.0, -s, c], turn), 1.0));
            let mut w = open(save);
            w.wake(id);
            for _ in 0..1200 / MOST_DRIVE_TICKS {
                act(&mut w, LOCAL_PLAYER, &mut body, Action::Drive { ticks: MOST_DRIVE_TICKS });
                if !w.vehicle(id).unwrap().awake {
                    break;
                }
            }
            thrown += 1;
            let at = w.find(id).unwrap().transform();
            let on_wheels = w.runtime.parts_of(id).unwrap().parts.clone().iter().any(|p| {
                let hub = at.local_to_world_point(p.at);
                let reach = 1.05 * p.size[0] * at.local_to_world_dir([0.0, 1.0, 0.0])[1].max(if p.kind == PartKind::Wheel { 1.0 } else { 0.0 });
                p.kind.touches_ground() && { let mut a = Vec::new(); plateau_engine::Region::sample(&mut w.region, &[[hub[0], hub[1] - reach, hub[2]]], PERSON, &mut a).unwrap(); a[0].distance <= 0.0 }
            });
            // Or a corner of it is on something: a little lower, it would be in it.
            let scene = &el.preview_scene;
            let corners = scene.instances.iter().filter(|i| i.solid).flat_map(|i| scene.meshes[i.mesh as usize].vertices.iter().map(move |v| plateau_engine::scene::instance_local_to_world(v.pos, i)));
            let lower: Vec<[f32; 3]> = corners.map(|p| at.local_to_world_point(p)).map(|p| [p[0], p[1] - 0.03 * reach, p[2]]).collect();
            let mut there = Vec::new();
            plateau_engine::Region::sample(&mut w.region, &lower, PERSON, &mut there).unwrap();
            let held = on_wheels || there.iter().any(|a| a.distance <= 0.0);
            if !held {
                wrong.push(format!("{} leaning {lean} at {high}, turned {yaw}: at {:.2?}, up {:.2}, awake {}, borne {held}", el.name, at.pos, upright(&w, id), w.vehicle(id).unwrap().awake));
            }
        }
    }
    assert!(thrown > 50 && wrong.is_empty(), "{thrown} thrown; {wrong:#?}");
}
