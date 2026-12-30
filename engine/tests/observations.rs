//! I1. Real guest observations from an edited world, independent of the viewer.
mod made_wrong;

use std::path::{Path, PathBuf};

use plateau_engine::body::Body;
use plateau_engine::compose::PlacementTransform;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, SculptTarget, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::Tool;
use plateau_engine::session::{Replica, Session};
use plateau_engine::wasm::life::measure;
use plateau_engine::water::{WaterBasin, WaterBody};
use plateau_engine::{Limits, Material, Region};

fn setup(name: &str) -> (PathBuf, WorldSave) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("ground.wasm"), made_wrong::module(made_wrong::GROUND)).unwrap();
    std::fs::write(root.join("gauge.wasm"), include_bytes!("../../elements/modules/water-gauge.wasm")).unwrap();
    let mut save = WorldSave::new("Staff gauge", 1, vec![]);
    save.tiles.push(SavedTile { at: [0, 0], module: "ground.wasm".into(), seed: 1 });
    (root, save)
}

fn open(root: &Path, save: WorldSave, viewer: f32) -> World {
    World::open(save, None, root, Limits::default(), ModuleCheck::Strict, viewer).unwrap().0
}

fn place(module: &str, pos: [f32; 3], yaw: f32, scale: f32) -> Action {
    Action::Place {
        module: module.into(),
        pos,
        yaw,
        rot: None,
        scale,
        fitted: false,
        opening: None,
        seed: None,
        params: vec![],
    }
}

fn apply(world: &mut World, action: Action) {
    let mut body = Body::of_size(1.7);
    body.feet = [20.0, 0.0, 26.0];
    let outcome = world.apply_settled(Actor { id: "ann", body: &mut body }, action);
    assert!(outcome.is_done(), "{outcome:?}");
}

fn advance(world: &mut World, ticks: u32) {
    for tick in (0..ticks).step_by(4) {
        apply(world, Action::Advance { ticks: (ticks - tick).min(4) });
    }
}

fn reading(world: &World, id: u32, tick: u64, form: u16, marks: u16) {
    let r = world.life(id).unwrap();
    assert_eq!(r.refusal, None);
    assert_eq!((r.value.last, r.value.wake_at), (tick, Some(tick + 60)));
    assert_eq!(r.value.form, form, "{r:?}");
    assert_eq!(r.value.state, plateau_sdk::life::counter(1, marks));
}

#[test]
fn garden_gauges_keep_their_readings_across_a_restart() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut save = WorldSave::new("Garden", 1, vec![]);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 1 });
    let mut world = open(root, save.clone(), 1.7);
    let log = Path::new(env!("CARGO_TARGET_TMPDIR")).join("garden-gauges.jsonl");
    world.set_log(Some(ActionLog::create(&log).unwrap()));
    for pos in [[22.0, -0.61, 41.0], [22.0, 0.0, 44.0]] {
        apply(&mut world, place("elements/modules/water-gauge.wasm", pos, 0.0, 1.0));
    }
    // The solo frame path writes the clock lines that replay consumes.
    let mut body = Body::of_size(1.7);
    body.feet = [20.0, 0.0, 26.0];
    let ps = plateau_engine::PlayerState { feet: body.feet.map(|x| x as f32), size: body.size, ..Default::default() };
    let mut frame = |w: &mut World, ticks: u32| {
        w.tick(ticks as f32 / 60.0, Actor { id: "ann", body: &mut body }, &ps, 0, 0);
    };
    for _ in 0..29 {
        frame(&mut world, 4);
    }
    frame(&mut world, 3);
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("garden-gauges.plateau");
    world.save(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), include_str!("corpus/smart/garden-gauges.plateau"));
    let mut cold = open(root, WorldSave::load(&path).unwrap(), 1.7);
    // Both gauges have settled on the bank or pond floor by the first
    // wake. The bottom seven marks of the first are below the waterline.
    for w in [&mut world, &mut cold] {
        reading(w, 1, 60, 2, 0x007f);
        reading(w, 2, 60, 1, 0);
        frame(w, 1);
        reading(w, 1, 120, 2, 0x007f);
        reading(w, 2, 120, 1, 0);
    }
    world.set_log(None);
    let mut again = open(root, save, 1.7);
    replay(&mut again, &ActionLog::read(&log).unwrap()).unwrap();
    let mut replayed = again.to_save();
    replayed.seal(root).unwrap();
    assert_eq!(replayed.to_text(), world.to_save().to_text());
}

#[test]
fn probes_follow_the_pose_and_edited_water_at_the_deadline() {
    let (root, mut save) = setup("gauge-water");
    // Three marks on a doubled gauge rotated toward +X. The narrow column
    // misses both the gauge origin and the unrotated or unscaled sites.
    let center = [20.1, 0.2, 24.0];
    save.water.push(WaterBody {
        id: 1,
        level: 0.35,
        seed_point: center,
        basins: vec![WaterBasin {
            center,
            shape: Shape::Box { half: [0.018, 0.2, 0.018], round: 0.0 },
            pad: 0.0,
        }],
        author: None,
    });
    let mut w = open(&root, save, 1.7);
    let pos = [20.0, 0.0, 24.0];
    let yaw = std::f32::consts::FRAC_PI_2;
    apply(&mut w, place("gauge.wasm", pos, yaw, 2.0));
    reading(&w, 1, 0, 2, 0b111);
    apply(&mut w, place("gauge.wasm", [21.0, 0.0, 24.0], 0.0, 1.0));
    reading(&w, 2, 0, 1, 0);
    // Move the dry gauge to exactly the old wet pose and the wet one away.
    assert!(w.relocate_placed(1, PlacementTransform::new([22.0, 0.0, 24.0], yaw, 2.0), None));
    assert!(w.relocate_placed(2, PlacementTransform::new(pos, yaw, 2.0), None));
    let (_, idle) = measure(|| advance(&mut w, 59));
    let edit = Edit::add(Shape::Sphere { radius: 0.015 }, center, 0.0, Material::Stone, 1.7);
    apply(&mut w, Action::Sculpt { edit, hit: center, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } });
    reading(&w, 2, 0, 1, 0);
    let path = root.join("before.plateau");
    w.save(&path).unwrap();
    let mut cold = open(&root, WorldSave::load(&path).unwrap(), 0.017);
    let mut session = Session::new(w.checkpoint().unwrap().open(&root, Limits::default()).unwrap());
    let mut replica = Replica::join("ann", &session.join("ann").unwrap(), &root, Limits::default()).unwrap();
    assert_eq!(idle.sample_points, 0);
    let (_, work) = measure(|| advance(&mut cold, 1));
    assert_eq!(work.sample_points, 32);
    assert!(work.lifecycle_fuel > 0 && work.sample_fuel > 0);
    advance(&mut w, 4);
    session.tick(1).unwrap();
    let lines = session.since(0).unwrap();
    replica.receive(&lines).unwrap();
    replica.receive(&lines).unwrap();
    assert_eq!(replica.world.hash(), session.world().hash());
    for world in [&w, &cold, &replica.world] {
        reading(world, 1, 60, 1, 0);
        reading(world, 2, 60, 2, 0b101);
    }
}

#[test]
fn a_probe_beyond_the_atlas_is_missing_until_the_site_exists() {
    let (root, save) = setup("gauge-edge");
    let mut world = open(&root, save, 1.7);
    apply(&mut world, place("gauge.wasm", [24.0, 0.0, 63.98], 0.0, 1.0));
    reading(&world, 1, 0, 3, 0);
    let mut across = world.to_save();
    across.tiles.push(SavedTile { at: [0, 1], module: "ground.wasm".into(), seed: 2 });
    let mut extended = open(&root, across, 1.7);
    reading(&extended, 1, 0, 3, 0);
    let (_, missing) = measure(|| advance(&mut world, 60));
    let (_, seam) = measure(|| advance(&mut extended, 60));
    assert_eq!((missing.sample_points, seam.sample_points), (0, 32));
    reading(&world, 1, 60, 3, 0);
    reading(&extended, 1, 60, 1, 0);
}

#[test]
fn wilderness_supplies_readings_without_any_nearby_made_tile() {
    use plateau_engine::edit::SavedLandscape;
    use plateau_engine::landscape::{Landscape, Shape, Spec};
    let (root, mut save) = setup("gauge-wild");
    std::fs::write(root.join("ground.wasm"), include_bytes!("../../areas/modules/ground.wasm")).unwrap();
    let land = Landscape::make(Spec { seed: 1, reach: 16, shape: Shape::Mainland });
    std::fs::write(root.join("test.landscape"), land.encode()).unwrap();
    save.landscape = Some(SavedLandscape {
        path: "test.landscape".into(),
        sha256: land.hash(),
        spec: land.spec,
        wild: "ground.wasm".into(),
    });
    let mut world = open(&root, save, 1.7);
    apply(&mut world, place("gauge.wasm", [96.0, 0.08, 24.0], 0.0, 1.0));
    let (_, work) = measure(|| advance(&mut world, 60));
    assert_eq!(work.sample_points, 16);
    reading(&world, 1, 60, 1, 0);
}

#[test]
fn readings_are_independent_of_previous_area_calls() {
    let (root, save) = setup("gauge-isolation");
    // This hostile area refuses a batch of sixteen after a previous query
    // at y = -80, or after any previous batch of sixteen in the same guest.
    let answer = format!(r#"{}
        (if (i32.eq (local.get $count) (i32.const 16)) (then
            (if (i32.and (i32.eqz (local.get $i)) (i32.load (i32.const 640))) (then unreachable))
            (i32.store (i32.const 640) (i32.const 1))))
        (if (f32.eq (f32.load offset=4 (local.get $p)) (f32.const -80)) (then
            (i32.store (i32.const 640) (i32.const 1))))"#, made_wrong::GROUND);
    std::fs::write(root.join("ground.wasm"), made_wrong::module(&answer)).unwrap();
    let mut world = open(&root, save, 1.7);
    world.region.sample(&[[20.0, -80.0, 24.0]], 1.7, &mut Vec::new()).unwrap();
    apply(&mut world, place("gauge.wasm", [20.0, 0.0, 24.0], 0.0, 1.0));
    reading(&world, 1, 0, 1, 0);
    advance(&mut world, 60);
    reading(&world, 1, 60, 1, 0);
}

#[test]
fn a_placed_lake_contributes_until_removed() {
    let (root, save) = setup("gauge-lake");
    std::fs::write(root.join("lake.wasm"), include_bytes!("../../elements/modules/lake.wasm")).unwrap();
    let mut world = open(&root, save, 1.7);
    let pos = [20.0, 0.0, 24.0];
    apply(&mut world, place("gauge.wasm", pos, 0.0, 1.0));
    reading(&world, 1, 0, 1, 0);
    apply(&mut world, place("lake.wasm", [20.0, 0.225, 24.0], 0.0, 1.0));
    assert!(world.relocate_placed(1, PlacementTransform::new(pos, 0.0, 1.0), None));
    advance(&mut world, 60);
    reading(&world, 1, 60, 2, 0b1111);
    world.remove_placed(2).unwrap();
    advance(&mut world, 60);
    reading(&world, 1, 120, 1, 0);
}

fn wick_world(name: &str) -> (PathBuf, World) {
    let (root, mut save) = setup(name);
    std::fs::write(root.join("wick.wasm"), include_bytes!("../../elements/modules/wick.wasm")).unwrap();
    let center = [20.0, 0.12, 24.1];
    save.water.push(WaterBody {
        id: 1, level: 0.15, seed_point: center,
        basins: vec![WaterBasin {
            center, shape: Shape::Box { half: [0.06, 0.06, 0.06], round: 0.0 }, pad: 0.0,
        }],
        author: None,
    });
    let mut world = open(&root, save, 1.7);
    apply(&mut world, place("wick.wasm", [21.0, 0.0, 24.0], 0.0, 1.0));
    (root, world)
}

fn move_wick(world: &mut World, x: f32) {
    assert!(world.relocate_placed(1, PlacementTransform::new([x, 0.0, 24.0], 0.0, 1.0), None));
}

fn wick(world: &World, tick: u64, form: u16, count: u16) {
    let r = world.life(1).unwrap();
    assert_eq!(r.refusal, None);
    assert_eq!((r.value.last, r.value.form), (tick, form), "{r:?}");
    assert_eq!(r.value.state, plateau_sdk::life::counter(1, count));
    assert_eq!(r.value.wake_at, (form == 2).then_some(tick + 60));
    let site = r.immersion.unwrap();
    assert_eq!((site.wet, site.check_at), (form != 1, None));
}

#[test]
fn immersion_compares_once_after_moves_and_beats_a_simultaneous_wake() {
    let (root, mut world) = wick_world("wick-pending");
    wick(&world, 0, 1, 0);
    let clean = world.state();
    move_wick(&mut world, 20.0);
    move_wick(&mut world, 21.0);
    let (_, unchanged) = measure(|| advance(&mut world, 1));
    assert_eq!((unchanged.sample_points, unchanged.lifecycle_fuel), (1, 0));
    wick(&world, 0, 1, 0);
    assert_eq!(world.life(1).unwrap().generation, 1);
    move_wick(&mut world, 20.0);
    let pending = world.state();
    world.restore(&clean).unwrap();
    let (_, idle) = measure(|| advance(&mut world, 100));
    assert_eq!(idle, Default::default());
    world.restore(&pending).unwrap();
    assert_eq!(world.life(1).unwrap().immersion.unwrap().check_at, Some(2));
    advance(&mut world, 1);
    wick(&world, 2, 2, 0);
    advance(&mut world, 59);
    move_wick(&mut world, 21.0);
    let path = root.join("deadline.plateau");
    world.save(&path).unwrap();
    let mut cold = open(&root, WorldSave::load(&path).unwrap(), 0.017);
    let mut session = Session::new(world.checkpoint().unwrap().open(&root, Limits::default()).unwrap());
    session.hash_every = 1;
    let mut ann = Replica::join("ann", &session.join("ann").unwrap(), &root, Limits::default()).unwrap();
    session.tick(1).unwrap();
    let lines = session.since(0).unwrap();
    ann.receive(&lines).unwrap();
    ann.receive(&lines).unwrap();
    let bea = Replica::join("bea", &session.join("bea").unwrap(), &root, Limits::default()).unwrap();
    for replica in [&ann, &bea] {
        assert_eq!(replica.world.hash(), session.world().hash());
        wick(&replica.world, 62, 1, 0);
    }
    let (_, work) = measure(|| advance(&mut cold, 4));
    assert_eq!(work.sample_points, 1);
    assert_eq!(cold.life(1), session.world().life(1));
    assert_eq!(cold.life(1).unwrap().generation, 3);
    move_wick(&mut cold, 20.0);
    advance(&mut cold, 61);
    wick(&cold, 126, 3, 1);
    let (_, idle) = measure(|| advance(&mut cold, 120));
    assert_eq!(idle, Default::default());
}

#[test]
fn only_a_change_at_the_subscribed_site_can_wake_a_wick() {
    let (_, mut world) = wick_world("wick-sculpt");
    move_wick(&mut world, 20.0);
    advance(&mut world, 1);
    wick(&world, 1, 2, 0);
    let stone = |center| {
        let edit = Edit::add(Shape::Sphere { radius: 0.015 }, center, 0.0, Material::Stone, 1.7);
        Action::Sculpt { edit, hit: center, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }
    };
    apply(&mut world, stone([20.0, 0.12, 25.1]));
    let (_, idle) = measure(|| advance(&mut world, 1));
    assert_eq!(idle, Default::default());
    apply(&mut world, stone([20.0, 0.12, 24.1]));
    let (_, work) = measure(|| advance(&mut world, 1));
    assert_eq!(work.sample_points, 1);
    wick(&world, 3, 1, 0);
    apply(&mut world, Action::Undo);
    advance(&mut world, 1);
    wick(&world, 4, 2, 0);
    move_wick(&mut world, 21.0);
    apply(&mut world, Action::Remove { id: 1 });
    let (_, gone) = measure(|| advance(&mut world, 70));
    assert_eq!(gone, Default::default());
    apply(&mut world, Action::Undo);
    advance(&mut world, 1);
    wick(&world, 75, 1, 0);
}

#[test]
fn unavailable_immersion_retries_and_never_reports_a_false_exit() {
    let (root, mut world) = wick_world("wick-missing");
    move_wick(&mut world, 20.0);
    advance(&mut world, 1);
    move_wick(&mut world, 65.0);
    advance(&mut world, 1);
    let refused = world.life(1).unwrap();
    assert_eq!(refused.refusal, Some(plateau_engine::live::lives::Refusal::Failed));
    assert!(refused.immersion.unwrap().wet);
    assert_eq!((refused.value.last, refused.value.wake_at), (1, Some(62)));
    let mut cold = open(&root, world.to_save(), 1.7);
    move_wick(&mut cold, 21.0);
    let (_, idle) = measure(|| advance(&mut cold, 59));
    assert_eq!(idle, Default::default());
    advance(&mut cold, 1);
    wick(&cold, 62, 1, 0);
}

#[test]
fn a_save_cannot_invent_a_subscription_or_delay_a_pending_check() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let wick = include_str!("corpus/smart/wick-59.plateau");
    let gauge = include_str!("corpus/smart/garden-gauges.plateau");
    let site = r#","immersion":{"wet":true,"check_at":null}"#;
    for text in [wick.replace(site, ""), gauge.replacen(r#""refusal":null"#, &format!(r#""refusal":null{site}"#), 1)] {
        let save = WorldSave::from_text(&text).unwrap();
        let error = World::open(save, None, root, Limits::default(), ModuleCheck::Strict, 1.7).err().unwrap();
        assert!(error.to_string().contains("invalid immersion subscription"), "{error:#}");
    }
    for at in [0, 61, u64::MAX] {
        let invalid = wick.replace(r#""check_at":null"#, &format!(r#""check_at":{at}"#));
        assert!(WorldSave::from_text(&invalid).is_err());
    }
}

#[test]
fn a_parked_site_ignores_changes_until_its_owner_reactivates_it() {
    let (root, mut world) = wick_world("wick-reactivate");
    move_wick(&mut world, 65.0);
    advance(&mut world, 61);
    let stopped = world.life(1).unwrap().clone();
    assert_eq!(stopped.refusal, Some(plateau_engine::live::lives::Refusal::Failed));
    assert_eq!(stopped.value.wake_at, None);
    move_wick(&mut world, 20.0);
    let path = root.join("parked.plateau");
    world.save(&path).unwrap();
    world.reload(&path).unwrap();
    let (_, idle) = measure(|| advance(&mut world, 60));
    assert_eq!(idle, Default::default());
    assert_eq!(world.life(1), Some(&stopped));
    apply(&mut world, Action::Reactivate { id: 1, generation: stopped.generation });
    advance(&mut world, 1);
    wick(&world, 122, 2, 0);
}

/// The findings G23: what is carried stays, for the engine, where it was picked up, and a wick taken
/// out of the pond in time soaked in the hands.
#[test]
fn a_wick_taken_out_of_the_water_dries_in_the_hands() {
    let (root, mut world) = wick_world("wick-carried");
    move_wick(&mut world, 20.0);
    advance(&mut world, 1);
    wick(&world, 1, 2, 0);
    advance(&mut world, 29);
    world.take_held("ann", 1);
    // Saved out of the hands it lies in the water again, and feels that.
    let saved = world.to_save();
    assert_eq!(saved.lives.get(1).unwrap().immersion.unwrap().check_at, Some(31));
    advance(&mut world, 1);
    wick(&world, 31, 1, 0);
    advance(&mut world, 120);
    wick(&world, 31, 1, 0);
    let mut held = open(&root, world.to_save(), 1.7);
    advance(&mut held, 1);
    wick(&held, 152, 2, 0);
    // Put back into the water it is wet; set down beside it, it stays dry.
    let back = world.release_held("ann", PlacementTransform::new([21.0, 0.0, 24.0], 0.0, 1.0), true, None);
    assert_eq!(back, Some(1));
    advance(&mut world, 1);
    wick(&world, 31, 1, 0);
    world.take_held("ann", 1);
    advance(&mut world, 1);
    world.release_held("ann", PlacementTransform::new([20.0, 0.0, 24.0], 0.0, 1.0), true, None);
    advance(&mut world, 1);
    wick(&world, 154, 2, 0);
}
