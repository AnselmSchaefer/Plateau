//! What is placed on uneven ground stands on its feet (docs/HAND_FINDINGS.md, G11).
use std::path::Path;

use plateau_engine::body::Body;
use plateau_engine::compose::{PlacementTransform, quat_rotate};
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::live::feet::Feet;
use plateau_engine::live::{Action, Actor, Outcome, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::{Limits, SIZES};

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
        assert_eq!((stands.pos, stands.rot), (tf.pos, tf.rot));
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
    assert_eq!(world.stand(&feet, [22.0, -0.3, 36.0], 0.0, 1.0, PERSON), None);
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
        let Some(tf) = world.stand(&feet, [33.633, -0.072, 44.261], 0.4, 1.0, PERSON) else {
            wrong.push(format!("{}: nothing under it", el.module));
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
        if rests && !fell.is_empty() {
            wrong.push(format!("{}: {fell:?}, leaning {:.2}, {:?} was {:?}", el.module, quat_rotate(tf.rot, [0.0, 1.0, 0.0])[1], world.find(id).unwrap().transform(), tf));
        }
        let mut body = Body::standing(&mut world.combined(), [30.0, 20.0, 50.0], PERSON).unwrap();
        world.apply_settled(Actor { id: "ann", body: &mut body }, Action::Remove { id });
    }
    assert!(stood > 10 && wrong.is_empty(), "{stood} stood; {wrong:#?}");
}
