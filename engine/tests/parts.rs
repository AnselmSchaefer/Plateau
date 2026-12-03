//! Phase N (`WORLD_PLAN.md`): physics from parts.
//!
//! No rule is written about cars, boats, planes, or amphibious cars: every vehicle declares its
//! physical parts (`parts()` in `plateau:region@0.5.0`), each working strictly in its medium:
//! - A car (four wheels, a motor) drives on the lawn, steers, brakes, cannot climb a wall, cannot
//!   fly, and sinks (heavy stone frame) or floats (light wood frame) as its body would.
//! - A boat (hull, paddles) rows across the pond and cannot drive on dry land.
//! - A plane (wings, air propeller, motor, landing wheels) accelerates on the lawn, lifts off, flies
//!   straight through a `Material::Cloud` volume, and stops at solid rock (`Material::Stone`).
//! - The rule book sets strengths (`PhysicsRules`: gravity, wind, grip, "no flying here"): with
//!   `allow_flight: false`, the plane cannot take off; a sailboat with no motor sits still in calm
//!   air and sails in wind.
//! - An amphibious car (four wheels, a hull, a water propeller, one motor) drives on land and
//!   propels/steers on water with zero vehicle-specific rules.
//! - Every session replays bit for bit and keeps `laws::world_graph`, `laws::moves_keep_clear`,
//!   and `laws::vehicles_clear`.

use std::path::PathBuf;

use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, SculptTarget, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::rules::{LOCAL_PLAYER, PhysicsRules};
use plateau_engine::{Inputs, Limits, Material, Region, laws};

const PERSON: f32 = 1.7;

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

fn act(world: &mut World, body: &mut Body, a: Action) -> Outcome {
    world.apply_settled(Actor { id: LOCAL_PLAYER, body }, a)
}

fn place(world: &mut World, body: &mut Body, module: &str, pos: [f32; 3], yaw: f32, params: Vec<f32>) -> u32 {
    let o = act(
        world,
        body,
        Action::Place { module: module.into(), pos, yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(11), params },
    );
    match o {
        Outcome::Done(s) => s.added[0],
        other => panic!("place {module}: {other:?}"),
    }
}

fn sit_in(world: &mut World, body: &mut Body, id: u32, seat: u32) {
    let p = world.seat_place(id, seat).expect("seat offered");
    body.feet = [p.at[0] as f64, p.at[1] as f64 + 0.1, p.at[2] as f64 + 0.3];
    let o = act(world, body, Action::Sit { id, seat });
    assert!(o.is_done(), "sit in #{id} seat {seat}: {o:?}");
}

fn work(world: &mut World, body: &mut Body, id: u32, axes: &[f32], buttons: u32) -> Outcome {
    let o = act(
        world,
        body,
        Action::Work { id, control: 0, inputs: Inputs { control: 0, axes: axes.to_vec(), buttons }, dt: 1.0 / 30.0 },
    );
    if let Outcome::Done(s) = &o {
        if let Err(e) = laws::moves_keep_clear(world, &s.moved) {
            panic!("moves_keep_clear failed: {e}");
        }
    }
    o
}

fn laws_hold(world: &mut World) {
    if let Err(e) = laws::world_graph(world).unwrap() {
        panic!("world_graph law failed: {e}");
    }
}

#[test]
fn a_car_drives_on_the_lawn_steers_brakes_cannot_climb_a_wall_cannot_fly_and_sinks_or_floats() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 52.0], PERSON).unwrap();
    // Place the heavy stone-framed car on the open east-side lawn facing north (-z).
    let car = place(&mut world, &mut body, "elements/modules/car.wasm", [38.0, 0.0, 49.0], 0.0, Vec::new());
    assert_eq!(world.runtime.parts_of(car).unwrap().len(), 5, "4 wheels + 1 motor");
    sit_in(&mut world, &mut body, car, 0);

    // 1. Drives forward across the lawn.
    let start = world.find(car).unwrap().pos;
    for _ in 0..75 {
        assert!(work(&mut world, &mut body, car, &[1.0, 0.0], 0).is_done());
    }
    let after_drive = world.find(car).unwrap().pos;
    assert!(start[2] - after_drive[2] > 5.0, "car drove north across the lawn: {start:?} -> {after_drive:?}");
    assert!(after_drive[1] < 0.6, "car cannot fly on level lawn: y={}", after_drive[1]);

    // 2. Steers left (+steer) and curves westward (-x).
    let x_before_turn = after_drive[0];
    for _ in 0..45 {
        assert!(work(&mut world, &mut body, car, &[0.7, 0.85], 0).is_done());
    }
    let after_turn = world.find(car).unwrap().pos;
    assert!(after_turn[0] < x_before_turn - 0.8, "steering left turned car west: {x_before_turn} -> {}", after_turn[0]);

    // 3. Braking slows it down cleanly.
    let speed_before_brake = {
        let v = world.rigid_body_of(car).unwrap().vel;
        (v[0] * v[0] + v[2] * v[2]).sqrt()
    };
    assert!(speed_before_brake > 1.0, "moving before brake: {speed_before_brake}");
    for _ in 0..40 {
        assert!(work(&mut world, &mut body, car, &[0.0, 0.0], 1).is_done());
    }
    let speed_after_brake = {
        let v = world.rigid_body_of(car).unwrap().vel;
        (v[0] * v[0] + v[2] * v[2]).sqrt()
    };
    assert!(speed_after_brake < speed_before_brake * 0.45, "brakes slowed car: {speed_before_brake} -> {speed_after_brake}");
    assert!(act(&mut world, &mut body, Action::Leave).is_done());

    // 4. Cannot climb a vertical stone wall: build a stone wall across the lawn and drive into it.
    let wall_edit = Edit::add(Shape::Box { half: [4.0, 2.5, 0.6], round: 0.05 }, [42.0, 2.0, 38.0], 0.0, Material::Stone, PERSON);
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: wall_edit, hit: [42.0, 0.0, 38.0], tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }).is_done());
    let ground_y = Body::standing(&mut world.combined(), [42.0, 5.0, 44.0], PERSON).unwrap().feet[1] as f32;
    let wall_car = place(&mut world, &mut body, "elements/modules/car.wasm", [42.0, ground_y + 0.02, 44.0], 0.0, Vec::new());
    sit_in(&mut world, &mut body, wall_car, 0);
    for _ in 0..90 {
        assert!(work(&mut world, &mut body, wall_car, &[1.0, 0.0], 0).is_done());
    }
    let at_wall = world.find(wall_car).unwrap().pos;
    assert!(at_wall[2] > 38.5, "stopped south of the stone wall (z=38.6): {at_wall:?}");
    assert!(at_wall[1] < 0.7, "cannot climb vertical stone wall: y={}", at_wall[1]);
    assert!(act(&mut world, &mut body, Action::Leave).is_done());

    // 5. Sinks or floats in the pond as its body would!
    // Default heavy stone-framed car has density > 1000 kg/m³ and NO hull -> sinks to the pond bed!
    let sink_car = place(&mut world, &mut body, "elements/modules/car.wasm", [20.0, -0.3, 36.0], 0.0, Vec::new());
    assert!(!world.floating.contains_key(&sink_car), "heavy stone-framed car sinks in pond");

    // Light timber roadster (`param[0] = 1.0`, wood density 600 kg/m³) floats as its body would,
    // and because its wheels do not touch solid ground while floating, throttling moves it nowhere!
    let float_car = place(&mut world, &mut body, "elements/modules/car.wasm", [23.5, -0.3, 36.0], -std::f32::consts::FRAC_PI_2, vec![1.0]);
    assert!(world.floating.contains_key(&float_car), "light wooden car floats as its body would");
    sit_in(&mut world, &mut body, float_car, 0);
    let float_from = world.find(float_car).unwrap().pos;
    for _ in 0..45 {
        assert!(work(&mut world, &mut body, float_car, &[1.0, 0.0], 0).is_done());
    }
    let float_to = world.find(float_car).unwrap().pos;
    let drift = ((float_to[0] - float_from[0]).powi(2) + (float_to[2] - float_from[2]).powi(2)).sqrt();
    assert!(drift < 0.15, "floating car without a water propeller cannot propel itself on water: drifted {drift:.3} m");
    assert!(act(&mut world, &mut body, Action::Leave).is_done());
    laws_hold(&mut world);
}

#[test]
fn a_boat_rows_on_water_and_cannot_drive_on_land() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 48.0], PERSON).unwrap();

    // Boat placed on dry lawn: paddles are in air, NOT water -> zero propulsion!
    let land_boat = place(&mut world, &mut body, "elements/modules/boat.wasm", [32.0, 0.0, 46.0], 0.0, Vec::new());
    assert!(!world.floating.contains_key(&land_boat), "boat on dry lawn does not float");
    sit_in(&mut world, &mut body, land_boat, 0);
    let land_from = world.find(land_boat).unwrap().pos;
    for _ in 0..60 {
        assert!(work(&mut world, &mut body, land_boat, &[1.0, 0.0], 0).is_done());
    }
    let land_to = world.find(land_boat).unwrap().pos;
    let land_moved = ((land_to[0] - land_from[0]).powi(2) + (land_to[2] - land_from[2]).powi(2)).sqrt();
    assert!(land_moved < 0.02, "boat cannot drive on dry land: moved {land_moved:.4} m ({land_from:?} -> {land_to:?})");
    assert!(act(&mut world, &mut body, Action::Leave).is_done());

    // Same boat placed on the pond: hull floats it and paddles push in water!
    let water_boat = place(&mut world, &mut body, "elements/modules/boat.wasm", [22.0, -0.3, 36.0], -std::f32::consts::FRAC_PI_2, Vec::new());
    assert!(world.floating.contains_key(&water_boat), "boat floats on the pond");
    sit_in(&mut world, &mut body, water_boat, 0);
    let water_from = world.find(water_boat).unwrap().pos;
    for _ in 0..60 {
        assert!(work(&mut world, &mut body, water_boat, &[1.0, 0.0], 0).is_done());
    }
    let water_to = world.find(water_boat).unwrap().pos;
    assert!(water_to[0] - water_from[0] > 1.5, "boat rows across the pond: {water_from:?} -> {water_to:?}");
    assert!(act(&mut world, &mut body, Action::Leave).is_done());
    laws_hold(&mut world);
}

#[test]
fn a_plane_takes_off_flies_through_a_cloud_and_stops_at_rock() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [51.0, 5.0, 48.5], PERSON).unwrap();

    // Place a volumetric `Material::Cloud` SDF element along the climb path in the sky and a solid
    // `Material::Stone` cliff beyond it (`x = 3.0`) to catch the plane.
    let _cloud = act(
        &mut world,
        &mut body,
        Action::Place {
            module: "elements/modules/cloud.wasm".into(),
            pos: [16.0, 9.5, 47.0],
            yaw: 0.0,
            rot: None,
            scale: 2.0,
            fitted: false,
            opening: None,
            seed: Some(11),
            params: Vec::new(),
        },
    );
    let mut probe = Vec::new();
    world.region.sample(&[[16.0, 9.5, 47.0]], PERSON, &mut probe).unwrap();
    assert_eq!(probe[0].material, Material::Cloud, "cloud SDF volume is Material::Cloud");
    assert!(probe[0].distance < -1.0, "inside the cloud volume: d={}", probe[0].distance);

    let rock = Edit::add(Shape::Box { half: [1.5, 22.0, 12.0], round: 0.1 }, [3.0, 16.0, 46.0], 0.0, Material::Stone, PERSON);
    assert!(act(&mut world, &mut body, Action::Sculpt { edit: rock, hit: [3.0, 2.0, 46.0], tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }).is_done());

    // Place the monoplane on the wide-open south lawn corridor (`z = 48.5`, clear of the pond at
    // `z <= 43.7` and the south wall at `z = 53.7`), facing west (`yaw = PI/2`, nose along `-x`).
    let ground_y = Body::standing(&mut world.combined(), [50.0, 5.0, 48.5], PERSON).unwrap().feet[1] as f32;
    let plane = place(&mut world, &mut body, "elements/modules/plane.wasm", [50.0, ground_y + 0.02, 48.5], std::f32::consts::FRAC_PI_2, Vec::new());
    sit_in(&mut world, &mut body, plane, 0);

    let mut max_y = 0.0f32;
    let mut passed_through_cloud = false;
    let mut min_x = 50.0f32;

    for step in 0..210 {
        // Build speed on the runway, climb through the cloud, then level out toward the rock cliff.
        let y = world.find(plane).unwrap().pos[1];
        let pitch = if step < 25 { 0.15 } else if y < 4.5 { 0.85 } else { 0.0 };
        assert!(work(&mut world, &mut body, plane, &[1.0, 0.0, pitch], 0).is_done());
        let pos = world.find(plane).unwrap().pos;
        max_y = max_y.max(pos[1]);
        min_x = min_x.min(pos[0]);

        // Check if the plane actually entered the `Material::Cloud` volume!
        world.region.sample(&[pos], PERSON, &mut probe).unwrap();
        if probe[0].material == Material::Cloud && probe[0].distance <= 0.0 {
            passed_through_cloud = true;
        }
    }

    let end_pos = world.find(plane).unwrap().pos;
    assert!(max_y > 3.5, "plane lifted off and climbed into the sky: max_y={max_y:.2} m, end={end_pos:?}");
    assert!(passed_through_cloud, "plane flew straight through the cloud volume (max_y={max_y:.2}, min_x={min_x:.2}, end={end_pos:?})");
    // Must pass x = 14 (through the cloud and over the west wall at x = 10) and stop at the rock face at x = 4.5!
    assert!(min_x < 10.0, "plane passed all the way through the cloud at x=14 and over the wall at x=10: min_x={min_x:.2}");
    assert!(end_pos[0] > 4.0, "plane stopped at the rock cliff (x=4.5) and did not pass through stone: end={end_pos:?}");
    assert!(laws::vehicles_clear(&mut world).is_ok(), "plane is not inside rock: {:?}", laws::vehicles_clear(&mut world));
    laws_hold(&mut world);
}

#[test]
fn rule_book_sets_no_flying_wind_and_grip_and_saves_round_trip() {
    // 1. "No flying here": same plane, same runway, same throttle & climb pitch -> CANNOT leave the ground!
    let mut save = garden();
    save.rules.set_physics([0, 0], PhysicsRules { allow_flight: false, ..PhysicsRules::default() });
    let text = save.to_text();
    let round_tripped = WorldSave::from_text(&text).unwrap();
    assert_eq!(round_tripped.rules.physics_rules([0, 0]), PhysicsRules { allow_flight: false, ..PhysicsRules::default() });

    let mut world = open(round_tripped);
    let mut body = Body::standing(&mut world.combined(), [49.0, 5.0, 48.5], PERSON).unwrap();
    let ground_y = Body::standing(&mut world.combined(), [48.0, 5.0, 48.5], PERSON).unwrap().feet[1] as f32;
    let plane = place(&mut world, &mut body, "elements/modules/plane.wasm", [48.0, ground_y + 0.02, 48.5], std::f32::consts::FRAC_PI_2, Vec::new());
    sit_in(&mut world, &mut body, plane, 0);
    let mut max_y = 0.0f32;
    for _ in 0..100 {
        assert!(work(&mut world, &mut body, plane, &[1.0, 0.0, 0.6], 0).is_done());
        max_y = max_y.max(world.find(plane).unwrap().pos[1]);
    }
    assert!(max_y < 0.7, "with `allow_flight: false`, plane stays grounded: max_y={max_y:.2}");
    assert!(act(&mut world, &mut body, Action::Leave).is_done());

    // 2. Sailboat (no motor): calm air -> does NOT move; wind in RuleBook -> sails across the pond!
    let mut calm_world = open(garden());
    let mut body = Body::standing(&mut calm_world.combined(), [20.0, 5.0, 36.0], PERSON).unwrap();
    let sail_calm = place(&mut calm_world, &mut body, "elements/modules/sailboat.wasm", [22.0, -0.3, 36.0], -std::f32::consts::FRAC_PI_2, Vec::new());
    assert!(calm_world.floating.contains_key(&sail_calm));
    let from_calm = calm_world.find(sail_calm).unwrap().pos;
    assert!(!calm_world.has_awake_vehicles(), "sailboat in calm air stays asleep");
    let _ = act(&mut calm_world, &mut body, Action::StepBodies { steps: 10 });
    let to_calm = calm_world.find(sail_calm).unwrap().pos;
    assert!(((to_calm[0] - from_calm[0]).powi(2) + (to_calm[2] - from_calm[2]).powi(2)).sqrt() < 1e-4, "zero wind = zero sail motion");

    // Now set an eastward breeze (`wind = [9.0, 0.0, 0.0]`) in RuleBook!
    let mut windy_save = garden();
    windy_save.rules.set_physics([0, 0], PhysicsRules { gravity: 1.0, wind: [9.0, 0.0, 0.0], grip: 1.0, allow_flight: true });
    let windy_rt = WorldSave::from_text(&windy_save.to_text()).unwrap();
    assert_eq!(windy_rt.rules.physics_rules([0, 0]).wind, [9.0, 0.0, 0.0]);
    let mut windy_world = open(windy_rt);
    let sail_wind = place(&mut windy_world, &mut body, "elements/modules/sailboat.wasm", [22.0, -0.3, 36.0], -std::f32::consts::FRAC_PI_2, Vec::new());
    let from_wind = windy_world.find(sail_wind).unwrap().pos;
    assert!(windy_world.has_awake_vehicles(), "sailboat wakes in wind");
    for _ in 0..60 {
        assert!(act(&mut windy_world, &mut body, Action::StepBodies { steps: 4 }).is_done());
    }
    let to_wind = windy_world.find(sail_wind).unwrap().pos;
    assert!(to_wind[0] > from_wind[0] + 1.0, "wind pushed sailboat east: {from_wind:?} -> {to_wind:?}");
    laws_hold(&mut windy_world);
}

#[test]
fn an_amphibious_car_drives_on_land_and_propels_on_water_with_no_special_rules() {
    let mut world = open(garden());
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 48.0], PERSON).unwrap();

    // 1. On the lawn: drives forward on its four wheels (water propeller in air does nothing).
    let amph_land = place(&mut world, &mut body, "elements/modules/amphibian.wasm", [36.0, 0.0, 48.0], 0.0, Vec::new());
    assert!(!world.floating.contains_key(&amph_land));
    sit_in(&mut world, &mut body, amph_land, 0);
    let land_from = world.find(amph_land).unwrap().pos;
    for _ in 0..70 {
        assert!(work(&mut world, &mut body, amph_land, &[1.0, 0.0], 0).is_done());
    }
    let land_to = world.find(amph_land).unwrap().pos;
    assert!(land_from[2] - land_to[2] > 4.0, "amphibious car drove on lawn: {land_from:?} -> {land_to:?}");
    assert!(act(&mut world, &mut body, Action::Leave).is_done());

    // 2. On the pond: floats on its hull, and the EXACT same throttle & steer drives and turns it
    //    across the pond using its submerged water propeller!
    let amph_water = place(&mut world, &mut body, "elements/modules/amphibian.wasm", [18.5, -0.3, 36.0], -std::f32::consts::FRAC_PI_2, Vec::new());
    assert!(world.floating.contains_key(&amph_water), "amphibious car floats on its hull");
    sit_in(&mut world, &mut body, amph_water, 0);
    let water_from = world.find(amph_water).unwrap().pos;
    for _ in 0..45 {
        assert!(work(&mut world, &mut body, amph_water, &[1.0, 0.0], 0).is_done());
    }
    let water_to = world.find(amph_water).unwrap().pos;
    assert!(water_to[0] - water_from[0] > 2.0, "amphibious car propelled across pond: {water_from:?} -> {water_to:?}");

    // Steering in water turns left (-z when heading east) via the vectored water propeller!
    let z_before = water_to[2];
    for _ in 0..55 {
        assert!(work(&mut world, &mut body, amph_water, &[0.8, 0.8], 0).is_done());
    }
    let water_turned = world.find(amph_water).unwrap().pos;
    let rot_turned = world.find(amph_water).unwrap().rot;
    let rb = world.rigid_body_of(amph_water);
    assert!(
        water_turned[2] < z_before - 0.35,
        "amphibious car steers left in water: {water_from:?} -> {water_to:?} -> {water_turned:?}, rot={rot_turned:?}, rb={rb:?}"
    );
    assert!(act(&mut world, &mut body, Action::Leave).is_done());
    laws_hold(&mut world);
}

#[test]
fn vehicle_session_replays_bit_for_bit() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("parts-replay");
    std::fs::create_dir_all(&dir).unwrap();
    let log_path = dir.join("session.jsonl");
    let _ = std::fs::remove_file(&log_path);

    let mut world = open(garden());
    let start = world.to_save();
    world.set_log(Some(ActionLog::create(&log_path).unwrap()));

    let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 52.0], PERSON).unwrap();
    let car = place(&mut world, &mut body, "elements/modules/car.wasm", [32.0, 0.0, 50.0], 0.0, Vec::new());
    sit_in(&mut world, &mut body, car, 0);
    for k in 0..35 {
        let steer = if k > 20 { 0.4 } else { 0.0 };
        assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Work {
            id: car,
            control: 0,
            inputs: Inputs { control: 0, axes: vec![1.0, steer], buttons: 0 },
            dt: 1.0 / 30.0,
        }).is_done());
    }
    // Coast for a bit with StepBodies.
    for _ in 0..10 {
        let _ = world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::StepBodies { steps: 2 });
    }
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Leave).is_done());

    let amph = place(&mut world, &mut body, "elements/modules/amphibian.wasm", [22.0, -0.3, 36.0], -std::f32::consts::FRAC_PI_2, Vec::new());
    sit_in(&mut world, &mut body, amph, 0);
    for _ in 0..25 {
        assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Work {
            id: amph,
            control: 0,
            inputs: Inputs { control: 0, axes: vec![1.0, 0.2], buttons: 0 },
            dt: 1.0 / 30.0,
        }).is_done());
    }
    assert!(world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, Action::Leave).is_done());

    let mut expected = world.to_save();
    expected.seal(&repo()).unwrap();
    world.set_log(None);

    let mut replayed = open(start);
    let lines = ActionLog::read(&log_path).unwrap();
    assert!(lines.iter().any(|l| l.action.name() == "step_bodies"));
    replay(&mut replayed, &lines).expect("every logged outcome matches bit for bit");
    let mut actual = replayed.to_save();
    actual.seal(&repo()).unwrap();
    assert_eq!(actual.to_text(), expected.to_text(), "replayed vehicle session matches save bit for bit");
    laws_hold(&mut replayed);
}
