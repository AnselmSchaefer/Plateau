//! What really holds a thing up (`docs/FIX_PLAN.md`, group 2; the findings by their numbers in
//! `docs/HAND_FINDINGS.md`): once all has settled, whatever is loose rests on something the ground
//! bears without it, and asked again where it lies it stays (`everything_is_borne`). Each test does
//! what the tester did.

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
use std::path::PathBuf;

use plateau_engine::body::{Body, look};
use plateau_engine::compose::euler_quat;
use plateau_engine::physics::Tool;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::graph::Node;
use plateau_engine::laws;
use plateau_engine::live::{Action, Actor, Footing, Outcome, SculptTarget, Summary, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::{Limits, Material};

const PERSON: f32 = 1.7;
const LOG: &str = "elements/modules/log.wasm";
const LAKE: &str = "elements/modules/lake.wasm";
const PILLAR: &str = "elements/modules/pillar.wasm";

fn open() -> World {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
    World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn act(world: &mut World, body: &mut Body, action: Action) -> Outcome {
    world.apply_settled(Actor { id: "local", body }, action)
}

fn done(outcome: Outcome) -> Summary {
    match outcome {
        Outcome::Done(s) => s,
        other => panic!("not done: {other:?}"),
    }
}

fn place(world: &mut World, body: &mut Body, module: &str, pos: [f32; 3], scale: f32) -> u32 {
    done(act(world, body, Action::Place { module: module.into(), pos, yaw: 0.0, rot: None, scale, fitted: false, opening: None, seed: Some(7), params: Vec::new() })).added[0]
}

/// The element `id` picked up and let go of at `pos`.
fn carry_to(world: &mut World, body: &mut Body, id: u32, pos: [f32; 3], rot: [f32; 4]) {
    done(act(world, body, Action::Grab { id }));
    done(act(world, body, Action::Drop { pos, rot }));
}

/// The law of this file, and those of the world's graph.
fn everything_is_borne(world: &mut World, when: &str) {
    assert_eq!(world.unborne(), [], "{when}: nothing the ground bears holds these");
    if let Err(e) = laws::world_graph(world).unwrap().and_then(|_| laws::nothing_falls_further(world)) {
        panic!("{when}: a law is broken: {e}");
    }
}

/// A log laid with one end over a puddle too shallow, or too small, to float it (G46).
#[test]
fn a_trunk_half_over_a_puddle_lies_down() {
    for depth in [0.11f32, 0.6] {
        let mut world = open();
        let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
        let puddle = world.lake_at(LAKE, 42.0, 44.0, [0.5, 0.5], depth).expect("ground under the puddle");
        done(act(&mut world, &mut body, puddle));
        let lawn = world.ground_height(43.5, 44.0).unwrap();
        for up in [0.02f32, 0.4] {
            let log = place(&mut world, &mut body, LOG, [38.5, lawn + 0.02, 46.0], 1.0);
            carry_to(&mut world, &mut body, log, [42.8, lawn + up, 44.0], [0.0, 0.0, 0.0, 1.0]);
            let tf = world.find(log).unwrap().transform();
            assert_eq!(world.footing(log), Some(Footing::Loose), "it lies on the ground");
            assert!(tf.pos[1] < lawn + 0.05, "no higher than the lawn: {} over {lawn}", tf.pos[1]);
            everything_is_borne(&mut world, "laid over the puddle");
            done(act(&mut world, &mut body, Action::Remove { id: log }));
        }
    }
}

/// In water deep enough it floats as it did.
#[test]
fn a_log_in_the_pond_floats() {
    let mut world = open();
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    let log = place(&mut world, &mut body, LOG, [22.0, 0.2, 36.0], 1.0);
    assert_eq!(world.footing(log), Some(Footing::Floating));
    let y = world.find(log).unwrap().pos[1];
    assert!((-0.55..-0.45).contains(&y), "three fifths of its 32 cm under the water at -0.30: {y}");
}

/// A crown too big for the pond's depth, let go of over it any way round (G3): it tips over until it
/// lies on the bottom or floats, the water bearing its share.
#[test]
fn a_crown_laid_in_the_pond_does_not_stand_on_one_bough() {
    let mut world = open();
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    let lawn = world.ground_height(42.0, 44.0).unwrap();
    let tree = place(&mut world, &mut body, "elements/modules/tree.wasm", [42.0, lawn, 44.0], 1.0);
    let cut = Action::Cut { id: tree, hit: [42.0, lawn + 2.0, 44.0], dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) };
    let crown = *done(act(&mut world, &mut body, cut)).added.iter().max().unwrap();
    let from = world.state();
    for k in 0..12 {
        world.restore(&from).unwrap();
        let rot = euler_quat(0.0, k as f32 * FRAC_PI_2 / 3.0, 0.7 * k as f32);
        carry_to(&mut world, &mut body, crown, [22.0, 0.5, 36.0], rot);
        everything_is_borne(&mut world, "laid in the pond");
    }
}

/// A log let down where the water is too shallow to float it lies on the bottom, and can still be
/// paddled off it, out to where it floats.
#[test]
fn a_log_aground_is_paddled_off() {
    let mut world = open();
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    // A tiny, whom the log bears.
    let mut rower = Body::standing(&mut world.combined(), [36.0, 5.0, 47.0], 0.017).unwrap();
    let log = place(&mut world, &mut body, LOG, [22.0, -0.2, 36.0], 1.0);
    assert_eq!(world.footing(log), Some(Footing::Floating));
    let mut aground = 0;
    for k in 0..30 {
        // From the pond's middle to its shore, facing the way back.
        let x = 26.0 + 0.1 * k as f32;
        carry_to(&mut world, &mut body, log, [x, 0.0, 36.0], euler_quat(FRAC_PI_2, 0.0, 0.0));
        everything_is_borne(&mut world, "let down by the shore");
        if !world.floating.get(&log).is_some_and(|c| c.aground) {
            continue;
        }
        aground += 1;
        assert_eq!(world.footing(log), Some(Footing::Loose), "aground, it lies on the bottom");
        done(world.apply(Actor { id: "rower", body: &mut rower }, Action::Pilot { id: Some(log) }));
        for _ in 0..90 {
            world.apply(Actor { id: "rower", body: &mut rower }, Action::Steer { forward: 1.0, turn: 0.0, dt: 1.0 / 30.0 });
        }
        done(world.apply_settled(Actor { id: "rower", body: &mut rower }, Action::Pilot { id: None }));
        let now = world.find(log).unwrap().pos;
        assert_eq!(world.footing(log), Some(Footing::Floating), "paddled off from x {x} it floats, at {now:?}");
        everything_is_borne(&mut world, "paddled off");
    }
    assert!(aground > 0, "somewhere by the shore it lay on the bottom");
}

/// A felled oak costs more to work out than one action may ask, or could: the window settles it on in
/// the next frames. It is one fall, seen from its start to its end (G2).
#[test]
fn a_felled_oak_is_seen_to_tip_over() {
    let mut world = open();
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    let lawn = world.ground_height(42.0, 44.0).unwrap();
    let tree = place(&mut world, &mut body, "elements/modules/tree.wasm", [42.0, lawn, 44.0], 1.0);
    // One action works out one fall, and no more.
    world.fall_limit = 1;
    let from = world.state();
    let mut further = 0;
    for k in 0..8 {
        world.restore(&from).unwrap();
        let cut = Action::Cut { id: tree, hit: [42.0, lawn + 0.4 + 0.15 * k as f32, 44.0], dir: [0.9, 0.05 * k as f32, 0.3], tool: Tool::Saw, material: Some(Material::Wood) };
        let crown = *done(world.apply(Actor { id: "local", body: &mut body }, cut)).added.iter().max().unwrap();
        // How far from upright it is shown, frame by frame.
        let mut leans = Vec::new();
        while world.falling.iter().any(|f| f.id == crown) || world.unsettled() {
            if world.unsettled() {
                let was = world.find(crown).unwrap().transform();
                world.apply(Actor { id: "local", body: &mut body }, Action::Settle);
                further += (world.find(crown).unwrap().transform() != was) as usize;
            }
            world.tick_falling(1.0 / 60.0, &mut body);
            let shown = world.falling.iter().find(|f| f.id == crown).map_or_else(|| world.find(crown).unwrap().transform(), |f| f.sample());
            leans.push(shown.local_to_world_dir([0.0, 1.0, 0.0])[1].clamp(-1.0, 1.0).acos().to_degrees());
            assert!(leans.len() < 600, "it comes to rest");
        }
        assert!(leans[2] < 5.0, "near upright after a few frames: {leans:.0?}");
        assert!(leans.len() > 40, "seen for most of a second at least: {leans:.0?}");
        assert!(leans.windows(2).all(|w| (w[1] - w[0]).abs() < 10.0), "without a jump: {leans:.0?}");
        assert!(*leans.last().unwrap() > 45.0, "and lies in the end: {leans:.0?}");
        everything_is_borne(&mut world, "felled");
    }
    assert!(further > 0, "settling took one further");
}

/// The top of what is solid under `(x, z)`.
fn top_at(world: &mut World, x: f32, z: f32) -> [f32; 3] {
    look(&mut world.combined(), [x as f64, 12.0, z as f64], [0.0, -1.0, 0.0], PERSON, 30.0).unwrap().unwrap().map(|c| c as f32)
}

/// How far from upright the element `id` leans, in degrees.
fn lean(world: &World, id: u32) -> f32 {
    world.find(id).unwrap().transform().local_to_world_dir([0.0, 1.0, 0.0])[1].clamp(-1.0, 1.0).acos().to_degrees()
}

/// Sawn through while someone stands on it, a trunk over a ditch goes down with them: they hold none of
/// it up (G8).
#[test]
fn a_trunk_sawn_over_a_ditch_goes_down_with_who_stands_on_it() {
    let mut world = open();
    let mut body = Body::standing(&mut world.combined(), [38.0, 5.0, 44.0], PERSON).unwrap();
    let lawn = world.ground_height(42.0, 44.0).unwrap();
    let ditch = Edit::carve(Shape::Box { half: [1.3, 1.0, 1.5], round: 0.0 }, [42.0, lawn, 44.0], 0.0, None, PERSON);
    done(act(&mut world, &mut body, Action::Sculpt { edit: ditch, hit: [42.0, lawn, 44.0], tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }));
    let log = place(&mut world, &mut body, LOG, [38.5, lawn + 0.02, 47.0], 1.8);
    carry_to(&mut world, &mut body, log, [42.0, lawn, 44.0], [0.0, 0.0, 0.0, 1.0]);
    assert!(top_at(&mut world, 42.0, 44.0)[1] > lawn + 0.4, "it bridges the ditch");
    let from = world.state();
    for x in [41.6f32, 41.9, 42.1, 42.5] {
        world.restore(&from).unwrap();
        let mut sawyer = Body::standing(&mut world.combined(), [x as f64, lawn as f64 + 2.0, 44.0], PERSON).unwrap();
        assert!(sawyer.feet[1] > lawn as f64 + 0.4, "they stand on it");
        done(act(&mut world, &mut sawyer, Action::Join));
        let top = top_at(&mut world, 42.0, 44.2);
        let cut = Action::Cut { id: log, hit: [42.0, top[1], 44.1], dir: [0.0, -1.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) };
        let halves = done(act(&mut world, &mut sawyer, cut)).added;
        for id in halves {
            let tf = world.find(id).unwrap().transform();
            let mid = tf.local_to_world_point(world.physics_of(id).unwrap().local_center);
            assert!(mid[1] < lawn, "stood at {x}, half #{id} drops into the ditch: its middle at {mid:?}, the lawn at {lawn}");
        }
        everything_is_borne(&mut world, "sawn over the ditch");
    }
}

/// What lies on someone falls when they walk out from under it, though the clock is all that runs (G8).
#[test]
fn what_lay_on_someone_falls_as_they_walk_off() {
    let mut world = open();
    let mut body = Body::standing(&mut world.combined(), [42.0, 5.0, 44.0], PERSON).unwrap();
    done(act(&mut world, &mut body, Action::Join));
    let mut other = Body::standing(&mut world.combined(), [38.0, 5.0, 44.0], PERSON).unwrap();
    let lawn = world.ground_height(42.0, 44.0).unwrap();
    let put = Action::Place { module: LOG.into(), pos: [38.5, lawn + 0.02, 47.0], yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(7), params: Vec::new() };
    let log = done(world.apply_settled(Actor { id: "other", body: &mut other }, put)).added[0];
    done(world.apply_settled(Actor { id: "other", body: &mut other }, Action::Grab { id: log }));
    done(world.apply_settled(Actor { id: "other", body: &mut other }, Action::Drop { pos: [42.0, lawn + 1.8, 44.0], rot: [0.0, 0.0, 0.0, 1.0] }));
    assert_eq!(world.graph.supports_of(log), [Node::Player("local".into())], "it lies on their head");
    body.feet[0] += 3.0;
    world.apply(Actor { id: "local", body: &mut body }, Action::Advance { ticks: 1 });
    let mut frames = 0;
    while world.unsettled() {
        world.apply(Actor { id: "local", body: &mut body }, Action::Settle);
        frames += 1;
        assert!(frames < 100, "still settling");
    }
    let y = world.find(log).unwrap().pos[1];
    assert!(y < lawn + 0.1, "it fell to the lawn: at {y}, the lawn at {lawn}");
    everything_is_borne(&mut world, "walked off");
}

/// The tree `module` standing on the lawn, and the world with it.
fn with_tree(module: &str) -> (World, Body, u32, f32) {
    let mut world = open();
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    let lawn = world.ground_height(42.0, 44.0).unwrap();
    let tree = place(&mut world, &mut body, module, [42.0, lawn, 44.0], 1.0);
    (world, body, tree, lawn)
}

/// The trunk of `tree` sawn through `up` above its foot, towards `dir`.
fn saw(world: &mut World, body: &mut Body, tree: u32, up: f32, dir: [f32; 3]) -> Vec<u32> {
    let tf = world.find(tree).unwrap().transform();
    let hit = tf.local_to_world_point([0.0, up / tf.scale, 0.0]);
    done(act(world, body, Action::Cut { id: tree, hit, dir, tool: Tool::Saw, material: Some(Material::Wood) })).added
}

/// Something light lying on its boughs does not hold a sawn oak up: whichever way it is sawn it goes over,
/// and what lay on it comes down with it (G33).
#[test]
fn a_sawn_oak_goes_over_with_what_lies_on_its_boughs() {
    let (mut world, mut body, tree, lawn) = with_tree("elements/modules/tree.wasm");
    let mut light = Vec::new();
    for k in 0..24 {
        let (r, a) = (0.5 + 0.03 * k as f32, 2.4 * k as f32);
        let at = [42.0 + r * a.cos(), 0.0, 44.0 + r * a.sin()];
        let top = top_at(&mut world, at[0], at[2]);
        if top[1] < lawn + 1.0 {
            continue;
        }
        let log = place(&mut world, &mut body, LOG, [38.5, lawn + 0.01, 47.0], 0.15);
        carry_to(&mut world, &mut body, log, [at[0], top[1] + 0.02, at[2]], [0.0, 0.0, 0.0, 1.0]);
        if world.graph.supports_of(log) == [Node::Element(tree)] { light.push(log) } else { done(act(&mut world, &mut body, Action::Remove { id: log })); }
    }
    assert!(light.len() >= 3, "{} lie on its boughs", light.len());
    let from = world.state();
    for k in 0..8 {
        world.restore(&from).unwrap();
        let a = k as f32 * FRAC_PI_4;
        let top = *saw(&mut world, &mut body, tree, 0.5, [a.cos(), 0.0, a.sin()]).iter().max().unwrap();
        assert!(lean(&world, top) > 45.0, "sawn {k} eighths of a turn round it leans {:.0} degrees", lean(&world, top));
        for &id in &light {
            assert!(world.find(id).unwrap().pos[1] < lawn + 2.0, "#{id} came down with it");
        }
        everything_is_borne(&mut world, "the oak sawn");
    }
}

/// Wherever it is sawn a tree comes to two pieces, and the upper goes over (G42).
#[test]
fn a_tree_sawn_at_any_height_goes_over_in_one() {
    let step = std::env::var("PLATEAU_EVERY_CM").map_or(7, |_| 1);
    for (module, off) in [("elements/modules/tree.wasm", 0), ("made/elements/willow/element.wasm", 3)] {
        let (mut world, mut body, tree, _) = with_tree(module);
        let from = world.state();
        let mut wrong = Vec::new();
        for cm in (30 + off..=150).step_by(step) {
            world.restore(&from).unwrap();
            let pieces = saw(&mut world, &mut body, tree, 0.01 * cm as f32, [1.0, 0.0, 0.0]);
            let there: Vec<u32> = pieces.into_iter().filter(|&id| world.find(id).is_some()).collect();
            let top = *there.iter().max().unwrap();
            if there.len() != 2 || lean(&world, top) < 45.0 || !world.unborne().is_empty() {
                wrong.push(format!("{cm} cm: {:?}", there.iter().map(|&id| format!("{:.1} kg leans {:.0}", world.physics_of(id).unwrap().world_mass_kg, lean(&world, id))).collect::<Vec<_>>()));
            }
        }
        assert!(wrong.is_empty(), "{module}: {wrong:#?}");
    }
}

/// A felled tree sawn again and again: after each cut everything lies on something that is held without it
/// (G48, G21).
#[test]
fn a_felled_tree_sawn_to_pieces_leaves_nothing_hanging() {
    let seeds = std::env::var("PLATEAU_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(3u32);
    for seed in 1..=seeds {
        let (mut world, mut body, tree, _) = with_tree("elements/modules/tree.wasm");
        let mut next = seed.wrapping_mul(2_654_435_761);
        let mut random = move || {
            next = next.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (next >> 8) as f32 / (1u32 << 24) as f32
        };
        let mut pieces = saw(&mut world, &mut body, tree, 0.5, [1.0, 0.0, 0.0]);
        for n in 0..20 {
            pieces.retain(|&id| world.find(id).is_some());
            // The heavier, the likelier.
            let kg: Vec<f32> = pieces.iter().map(|&id| world.physics_of(id).unwrap().world_mass_kg).collect();
            let mut at = random() * kg.iter().sum::<f32>();
            let id = pieces.iter().zip(&kg).find(|(_, kg)| { at -= **kg; at <= 0.0 }).map_or(pieces[0], |(id, _)| *id);
            let (p, tf) = (world.physics_of(id).unwrap(), world.find(id).unwrap().transform());
            let hit = tf.local_to_world_point([0, 1, 2].map(|a| p.local_lo[a] + (0.2 + 0.6 * random()) * (p.local_hi[a] - p.local_lo[a])));
            let a = random() * 2.0 * std::f32::consts::PI;
            let cut = Action::Cut { id, hit, dir: [a.cos(), -0.3, a.sin()], tool: Tool::Saw, material: Some(Material::Wood) };
            if let Outcome::Done(s) = act(&mut world, &mut body, cut) {
                pieces.extend(s.added);
            }
            everything_is_borne(&mut world, &format!("seed {seed}, cut {n}, of #{id}"));
        }
    }
}

/// Undone while the settling still had falls to do, a change is undone whole: what then stands, stands as
/// it did, and redone it falls on.
#[test]
fn undone_in_the_middle_of_falling_nothing_hangs() {
    let (mut world, mut body, tree, _) = with_tree("elements/modules/tree.wasm");
    let first = saw(&mut world, &mut body, tree, 0.5, [1.0, 0.0, 0.0]);
    let trunk = *first.iter().max().unwrap();
    world.fall_limit = 1;
    let mid = world.find(trunk).unwrap().transform().local_to_world_point([0.0, 1.4, 0.0]);
    let cut = Action::Cut { id: trunk, hit: mid, dir: [0.0, -1.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) };
    let was = world.placed.clone();
    done(world.apply(Actor { id: "local", body: &mut body }, cut));
    assert!(world.unsettled(), "it has more to do than one action does");
    done(act(&mut world, &mut body, Action::Undo));
    assert_eq!(world.placed, was, "all is where it was");
    everything_is_borne(&mut world, "undone");
    done(act(&mut world, &mut body, Action::Redo));
    everything_is_borne(&mut world, "redone");
}

/// Taken up while it was still falling and set down elsewhere, a thing undone is back in its fall, not
/// left hanging where it was in it.
#[test]
fn taken_up_as_it_fell_and_undone_it_falls_on() {
    let (mut world, mut body, tree, lawn) = with_tree("elements/modules/tree.wasm");
    let trunk = *saw(&mut world, &mut body, tree, 0.5, [1.0, 0.0, 0.0]).iter().max().unwrap();
    let tf = world.find(trunk).unwrap().transform();
    let mid = tf.local_to_world_point([0.0, 1.4, 0.0]);
    world.fall_limit = 1;
    let cut = Action::Cut { id: trunk, hit: mid, dir: [0.0, -1.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) };
    let parts = done(world.apply(Actor { id: "local", body: &mut body }, cut)).added;
    assert!(world.unsettled(), "it has more to do than one action does");
    let mut tried = 0;
    let from = world.state();
    for id in parts {
        world.restore(&from).unwrap();
        world.fall_limit = 1;
        let at = world.find(id).unwrap().transform();
        world.take_held("local", id);
        if !world.held_by("local").is_some_and(|h| h.falling) {
            continue;
        }
        tried += 1;
        world.fall_limit = plateau_engine::live::FALL_LIMIT;
        done(act(&mut world, &mut body, Action::Drop { pos: [36.0, lawn + 0.3, 49.0], rot: at.rot }));
        done(act(&mut world, &mut body, Action::Undo));
        everything_is_borne(&mut world, "put back in its fall");
    }
    assert!(tried > 0, "one of them was still falling");
}

/// Put back where it was picked up, a thing lies as it did, though it was only placed there and never
/// settled: nothing is moved, and nothing more is there to undo. If what it lay on has gone meanwhile, it
/// falls.
#[test]
fn put_back_it_lies_as_it_did_or_falls_if_what_held_it_has_gone() {
    let mut world = open();
    let mut body = Body::standing(&mut world.combined(), [36.0, 40.0, 54.0], PERSON).unwrap();
    let lawn = top_at(&mut world, 36.0, 49.0);
    let foot = place(&mut world, &mut body, PILLAR, lawn, 0.5);
    let on = top_at(&mut world, 36.0, 49.0);
    let log = place(&mut world, &mut body, LOG, on, 0.5);
    let (lay, undoable) = (world.find(log).unwrap().transform(), world.history.undo.len());
    done(act(&mut world, &mut body, Action::Grab { id: log }));
    done(act(&mut world, &mut body, Action::Return));
    assert_eq!(world.find(log).unwrap().transform(), lay);
    assert_eq!(world.history.undo.len(), undoable, "putting it back is no change");

    done(act(&mut world, &mut body, Action::Grab { id: log }));
    done(act(&mut world, &mut body, Action::Remove { id: foot }));
    done(act(&mut world, &mut body, Action::Return));
    let fell = lay.pos[1] - world.find(log).unwrap().pos[1];
    assert!(fell > 0.5, "with the pillar gone it fell only {fell} m");
    everything_is_borne(&mut world, "put back in the air");
}

/// Aimed at water, what is rooted is put on its floor, where its foot is wet (G51: an oak stood on the
/// puddle and waited for ever); what floats is put on it.
#[test]
fn what_is_planted_in_water_stands_on_its_floor_and_what_floats_lies_on_it() {
    let mut world = open();
    let mut body = Body::standing(&mut world.combined(), [36.0, 5.0, 46.0], PERSON).unwrap();
    let puddle = world.lake_at(LAKE, 42.0, 44.0, [0.8, 0.8], 0.4).expect("ground under the puddle");
    done(act(&mut world, &mut body, puddle));
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    for (x, z) in [(42.0f64, 44.0f64), (22.0, 36.0)] {
        for (module, rooted) in [("tree", true), ("spreading-oak", true), ("growing-oak", true), ("log", false), ("boat", false)] {
            let module = format!("elements/modules/{module}.wasm");
            let el = plateau_engine::compose::CompiledElement::load(&module, &std::fs::read(root.join(&module)).unwrap(), Limits::default()).unwrap();
            let l = 1.25f32.sqrt();
            let (hit, up) = world.aimed_for(&el, [x + 1.0, 2.0, z], [-0.5 / l, -1.0 / l, 0.0], PERSON, 60.0).unwrap();
            let on = hit.map(|c| c as f32);
            let mut there = Vec::new();
            plateau_engine::Region::sample(&mut world.combined(), &[[on[0], on[1] + 0.03, on[2]]], PERSON, &mut there).unwrap();
            assert_eq!(there[0].material == Material::Water && there[0].distance < 0.0, rooted, "{module} aimed at ({x}, {z}) goes to {hit:?}");
            assert!(up[1] > 0.5, "{module}: {up:?}");
        }
    }
}
