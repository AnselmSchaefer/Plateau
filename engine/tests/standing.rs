//! What is placed on uneven ground stands on its feet (docs/HAND_FINDINGS.md, G11).
use std::path::Path;

use plateau_engine::body::Body;
use plateau_engine::compose::{PlacementTransform, quat_rotate};
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::feet::{Feet, New};
use plateau_engine::live::SculptTarget;
use plateau_engine::physics::Tool;
use plateau_engine::live::{Action, Actor, Outcome, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::{Limits, Material, SIZES};

const PERSON: f32 = SIZES[1].1;

fn garden() -> World {
    let mut save = WorldSave::new("Garden", 7, vec![]);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    World::open(save, None, root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn put(world: &mut World, module: &str, at: PlacementTransform) -> u32 {
    let mut body = Body::standing(&mut world.combined(), [30.0, 20.0, 50.0], PERSON).unwrap();
    let action = Action::Place { module: module.into(), pos: at.pos, yaw: 0.0, rot: Some(at.rot), scale: at.scale, fitted: false, opening: None, seed: None, params: vec![] };
    match world.apply_settled(Actor { id: "ann", body: &mut body }, action) {
        Outcome::Done(s) => s.added[0],
        other => panic!("{other:?}"),
    }
}

/// How high each of the bench's four feet is over the ground, where it stands.
fn under_the_legs(world: &mut World, tf: PlacementTransform) -> Vec<f32> {
    let scene = &world.catalog.get("elements/modules/bench.wasm").unwrap().preview_scene.clone();
    let mut corners: Vec<[f32; 3]> = Vec::new();
    for i in scene.instances.iter().filter(|i| i.solid) {
        for v in &scene.meshes[i.mesh as usize].vertices {
            let r = quat_rotate(i.rot, [0, 1, 2].map(|a| v.pos[a] * i.scale[a]));
            corners.push([0, 1, 2].map(|a| i.pos[a] + r[a]));
        }
    }
    let ends = [(-1.0, -1.0), (-1.0, 1.0), (1.0, -1.0), (1.0, 1.0f32)];
    ends.map(|(x, z)| {
        let foot = corners.iter().filter(|p| p[1] < 0.02).max_by(|a, b| (x * a[0] + z * a[2]).total_cmp(&(x * b[0] + z * b[2]))).unwrap();
        let p = tf.local_to_world_point(*foot);
        p[1] - world.ground_height(p[0], p[2]).unwrap()
    })
    .to_vec()
}

/// The tester's bench, on a lawn that falls 13 cm along it: turned with the lawn, none of its legs is
/// in the ground nor in the air; and there it stays.
#[test]
fn a_bench_on_a_slope_stands_on_its_four_legs() {
    let mut world = garden();
    let bench = world.catalog.get_or_load("elements/modules/bench.wasm").unwrap();
    let feet = Feet::of(&bench, 1, &[]).unwrap().unwrap();
    for yaw in [0.0, 0.7, 1.57, 2.6] {
        let at = [33.633, -0.072, 44.261];
        let as_aimed = under_the_legs(&mut world, PlacementTransform::new(at, yaw, 1.0));
        if yaw == 0.0 {
            assert!(as_aimed.iter().any(|h| *h > 0.04) && as_aimed.iter().any(|h| *h < -0.04), "the lawn slopes there: {as_aimed:?}");
        }
        let began = std::time::Instant::now();
        let tf = world.stand(&feet, at, yaw, 1.0, PERSON).unwrap();
        println!("asked in {:?}", began.elapsed());
        let over = under_the_legs(&mut world, tf);
        assert!(over.iter().all(|h| (-0.01..0.035).contains(h)), "turned by {yaw}: {over:?}");
        let id = put(&mut world, "elements/modules/bench.wasm", tf);
        let stands = world.find(id).unwrap().transform();
        // (Its turn is brought to unit length once more as it is put there: the last bit.)
        assert!(stands.pos == tf.pos && stands.rot.iter().zip(tf.rot).all(|(a, b)| (a - b).abs() < 1e-6), "{stands:?} as {tf:?}");
        // Asked again whether it is held up, as when something under it changes, it does not stir.
        let fell = world.ask_all_again();
        assert!(fell.is_empty(), "turned by {yaw}: {fell:?}");
        let mut body = Body::standing(&mut world.combined(), [30.0, 20.0, 50.0], PERSON).unwrap();
        world.apply_settled(Actor { id: "ann", body: &mut body }, Action::Remove { id });
    }
}

/// A log put on the pond is put on the water, not on the floor under it.
#[test]
fn what_is_put_on_water_floats() {
    let mut world = garden();
    let log = world.catalog.get_or_load("elements/modules/log.wasm").unwrap();
    let feet = Feet::of(&log, 1, &[]).unwrap().unwrap();
    assert_eq!(world.stand(&feet, [22.0, -0.3, 36.0], 0.0, 1.0, PERSON), Ok(PlacementTransform::new([22.0, -0.3, 36.0], 0.0, 1.0)));
}

/// Everything that is not rooted, ground, or moving by itself: put there, none of it is sunk in the lawn
/// and its weight is held up where it touches.
#[test]
fn every_loose_element_stands_on_a_slope() {
    let mut world = garden();
    let mut wrong = Vec::new();
    let mut stood = 0;
    for el in world.catalog.discover() {
        let Some(feet) = Feet::of(&el, world.next_seed(), &[]).unwrap() else { continue };
        // As it is turned, or another way.
        let Some(tf) = (0..12).find_map(|k| world.stand(&feet, [33.633, -0.072, 44.261], 0.4 + std::f32::consts::FRAC_PI_6 * k as f32, 1.0, PERSON).ok()) else {
            wrong.push(format!("{}: it stands no way", el.module));
            continue;
        };
        stood += 1;
        let mut lowest = (f32::MAX, f32::MAX);
        for i in el.preview_scene.instances.iter().filter(|i| i.solid) {
            for v in &el.preview_scene.meshes[i.mesh as usize].vertices {
                let r = quat_rotate(i.rot, [0, 1, 2].map(|a| v.pos[a] * i.scale[a]));
                let p = tf.local_to_world_point([0, 1, 2].map(|a| i.pos[a] + r[a]));
                if p[1] < tf.pos[1] + 0.8 {
                    let over = p[1] - world.ground_height(p[0], p[2]).unwrap_or(-9.0);
                    lowest = (lowest.0.min(over), 0.0);
                }
            }
        }
        if !(-0.03..0.02).contains(&lowest.0) {
            wrong.push(format!("{}: {:.3} over the ground", el.module, lowest.0));
        }
        let id = put(&mut world, &el.module, tf);
        let fell = world.ask_all_again();
        // What stands nowhere by itself (it hangs, is stuck in, or rolls) is put there upright.
        let rests = !["hanging-rope", "rope", "seed", "water-gauge"].iter().any(|n| el.module.contains(&format!("/{n}.")));
        if rests && fell.iter().any(|(_, by)| *by > 1e-3) {
            wrong.push(format!("{}: {fell:?}, leaning {:.2}, {:?} was {:?}", el.module, quat_rotate(tf.rot, [0.0, 1.0, 0.0])[1], world.find(id).unwrap().transform(), tf));
        }
        let mut body = Body::standing(&mut world.combined(), [30.0, 20.0, 50.0], PERSON).unwrap();
        world.apply_settled(Actor { id: "ann", body: &mut body }, Action::Remove { id });
    }
    assert!(stood > 10 && wrong.is_empty(), "{stood} stood; {wrong:#?}");
}

/// Two mounds on the lawn, the one wide, the other steep, and wherever on them and however turned something is
/// to be placed: where it may be it stands, none of it in the ground nor its feet in the air, and stays; else
/// one is told that it would fall over (G91: a bench stood level, a foot half a metre up) or that it is too
/// steep (G92: it was put half inside the hill). Every element that stands by itself.
#[test]
fn nothing_is_placed_hovering_or_in_a_hill() {
    let mut world = garden();
    let mut body = Body::standing(&mut world.combined(), [30.0, 20.0, 50.0], PERSON).unwrap();
    let lawn = [world.ground_height(44.0, 46.0).unwrap(), world.ground_height(36.0, 46.0).unwrap()];
    for (at, radius) in [([44.0, lawn[0] - 5.6, 46.0], 7.0), ([36.0, lawn[1] - 0.5, 46.0], 2.2)] {
        let edit = Edit::add(Shape::Sphere { radius }, at, 0.3, Material::Soil, PERSON);
        let done = world.apply_settled(Actor { id: "ann", body: &mut body }, Action::Sculpt { edit, hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } });
        assert!(done.is_done(), "{done:?}");
    }
    let (mut stood, mut turned, mut steep, mut wrong) = (0, 0, 0, Vec::new());
    for el in world.catalog.discover() {
        let new = New::of(&el, 7, &[]).unwrap();
        let sticks = ["hanging-rope", "rope", "seed", "water-gauge"].iter().any(|n| el.module.contains(&format!("/{n}.")));
        if new.feet.is_none() || sticks {
            continue;
        }
        let from = world.state();
        for k in 0..36 {
            let (a, wide) = (2.4 * k as f32, k % 3 != 0);
            let r = if wide { 0.6 + 0.09 * k as f32 } else { 0.4 + 0.045 * k as f32 };
            let (x, z) = (if wide { 44.0 } else { 36.0 } + r * a.cos(), 46.0 + r * a.sin());
            let at = [x, world.ground_height(x, z).unwrap(), z];
            let slope = [[0.2, 0.0], [0.0, 0.2]].map(|[dx, dz]| (world.ground_height(x + dx, z + dz).unwrap() - world.ground_height(x - dx, z - dz).unwrap()) / 0.4);
            let slope = slope[0].hypot(slope[1]);
            let yaw = 0.8 * (k % 8) as f32;
            let tf = match world.place_for(&new, at, yaw, 1.0, PERSON) {
                Ok(tf) => tf,
                Err(why) if why == "it would fall over here: turn it (R)" => {
                    turned += 1;
                    let another = (0..24).any(|k| world.place_for(&new, at, yaw + k as f32 * 0.2618, 1.0, PERSON).is_ok());
                    if slope < 0.1 { wrong.push(format!("{}: {why}, on a slope of {slope:.2}", el.name)); }
                    if !another { println!("{}: no turn has room at {at:?}", el.name); }
                    continue;
                }
                Err(why) => {
                    steep += 1;
                    if slope < 0.15 || !(why == "too steep here" || why.starts_with("no room for ") || why.starts_with("nothing is under it")) {
                        wrong.push(format!("{}: {why}, on a slope of {slope:.2}", el.name));
                    }
                    continue;
                }
            };
            stood += 1;
            let id = put(&mut world, &el.module, tf);
            let span = world.physics_of(id).unwrap().world_span;
            let over = |world: &mut World, tf: PlacementTransform| {
                let corners = el.preview_scene.instances.iter().filter(|i| i.solid).flat_map(|i| el.preview_scene.meshes[i.mesh as usize].vertices.iter().map(move |v| plateau_engine::scene::instance_local_to_world(v.pos, i)));
                corners.map(|p| tf.local_to_world_point(p)).map(|p| p[1] - world.ground_height(p[0], p[2]).unwrap()).fold(f32::INFINITY, f32::min)
            };
            let low = over(&mut world, tf);
            // In nothing, and a little lower it would be in the ground.
            let lower = PlacementTransform { pos: [tf.pos[0], tf.pos[1] - 0.06 * span, tf.pos[2]], ..tf };
            if low < -0.03 * span.max(1.0) || world.place_to_set_down(id, lower) == Ok(lower) {
                wrong.push(format!("{}: {low:.3} over the ground at {at:?} turned by {yaw}, slope {slope:.2}", el.name));
            }
            // A log balanced on a steep mound's top may roll off it.
            let fell = world.ask_all_again();
            if slope < 0.5 && fell.iter().any(|(_, by)| *by > 0.08 * span) {
                wrong.push(format!("{}: asked again it goes on, {fell:?}, at {at:?} turned by {yaw}, slope {slope:.2}", el.name));
            }
            world.restore(&from).unwrap();
        }
    }
    println!("{stood} stood, {turned} to be turned, {steep} too steep");
    assert!(stood > 100 && turned > 5 && steep > 10 && wrong.is_empty(), "{stood} stood, {turned} to be turned, {steep} too steep; {wrong:#?}");
}

/// What is long, or made of boxes, on the top of a small steep mound, turned every way: where it may be put, it
/// stays. (Its weight was thought to be where the faces of its boxes, wound either way, said: a saw bench
/// put down there toppled at once.)
#[test]
fn what_is_put_on_a_small_mound_does_not_topple() {
    let mut world = garden();
    let mut body = Body::standing(&mut world.combined(), [30.0, 20.0, 50.0], PERSON).unwrap();
    let at = [36.0, world.ground_height(36.0, 46.0).unwrap() - 0.5, 46.0];
    let edit = Edit::add(Shape::Sphere { radius: 2.2 }, at, 0.3, Material::Soil, PERSON);
    assert!(world.apply_settled(Actor { id: "ann", body: &mut body }, Action::Sculpt { edit, hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }).is_done());
    let from = world.state();
    let (mut stood, mut wrong) = (0, Vec::new());
    for name in ["saw-bench", "bench", "sign", "crank"] {
        let module = format!("elements/modules/{name}.wasm");
        let el = world.catalog.get_or_load(&module).unwrap();
        let new = New::of(&el, 7, &[]).unwrap();
        for k in 0..18 {
            let (a, r) = (2.4 * k as f32, 0.09 * k as f32);
            let (x, z) = (36.0 + r * a.cos(), 46.0 + r * a.sin());
            let at = [x, world.ground_height(x, z).unwrap(), z];
            for turn in 0..6 {
                let Ok(tf) = world.place_for(&new, at, turn as f32 * std::f32::consts::FRAC_PI_3, 1.0, PERSON) else { continue };
                put(&mut world, &module, tf);
                stood += 1;
                let fell = world.ask_all_again();
                if fell.iter().any(|(_, by)| *by > 0.1) {
                    wrong.push(format!("{name} at {at:.2?}, turned {turn} sixths: {fell:.2?}"));
                }
                world.restore(&from).unwrap();
            }
        }
    }
    assert!(stood > 60 && wrong.is_empty(), "{stood} stood; {wrong:#?}");
}
