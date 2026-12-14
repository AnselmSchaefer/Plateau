//! V (`WORLD_PLAN.md`): the tiny and the person together, and keeping the tiny's work safe. What
//! another's things rest on is carried, cut, shoved or taken away only with their leave, however
//! many things lie between.

use std::path::PathBuf;

use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::graph::Node;
use plateau_engine::live::{Action, Actor, Outcome, SculptTarget, World, stake_at};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::rules::{AreaPolicy, Plot, RolePolicy};
use plateau_engine::{Limits, Region, laws};

const PERSON: f32 = 1.7;
const TINY: f32 = 0.017;
const ANN: &str = "ann";
const BEA: &str = "bea";
const CAL: &str = "cal";
const LOG: &str = "elements/modules/log.wasm";
const PILLAR: &str = "elements/modules/pillar.wasm";

fn open(save: WorldSave) -> World {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

/// The walled garden: cal's land, where everyone may build.
fn garden() -> World {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save.mode = WorldMode::Workshop;
    save.rules.set_area(AreaPolicy { visitor_policy: RolePolicy::full(), border_guard: 0.0, spawn_guard: 0.0, ..AreaPolicy::owned([0, 0], CAL) });
    open(save)
}

fn act(world: &mut World, who: &str, body: &mut Body, action: Action) -> Outcome {
    world.apply_settled(Actor { id: who, body }, action)
}

fn done(world: &mut World, who: &str, body: &mut Body, action: Action) -> Vec<u32> {
    match act(world, who, body, action.clone()) {
        Outcome::Done(s) => s.added,
        other => panic!("{who}: {action:?}: {other:?}"),
    }
}

fn refused(world: &mut World, who: &str, body: &mut Body, action: Action, because: &str) {
    match act(world, who, body, action.clone()) {
        Outcome::Denied(why) => assert!(why.contains(because), "{who}: {action:?} refused, but for: {why}"),
        other => panic!("{who} may: {action:?}: {other:?}"),
    }
}

fn place(module: &str, pos: [f32; 3], scale: f32) -> Action {
    Action::Place { module: module.into(), pos, yaw: 0.0, rot: None, scale, fitted: false, opening: None, seed: Some(5), params: Vec::new() }
}

/// A log ann laid on the lawn, a tiny's house (a pillar of a hundredth of its size) on it, and a
/// second tiny house on the first: ann may not carry, cut, shove or take away the log, nor cal the
/// lower house, while bea's things rest on them; with bea's leave, ann may.
#[test]
fn what_a_tiny_s_house_rests_on_is_moved_only_with_their_leave() {
    let mut world = garden();
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 48.0], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [40.0, 40.0, 50.0], TINY).unwrap();
    let mut cal = Body::standing(&mut world.combined(), [42.0, 40.0, 48.0], PERSON).unwrap();
    for (who, body) in [(ANN, &mut ann), (BEA, &mut bea), (CAL, &mut cal)] {
        done(&mut world, who, body, Action::Join);
    }
    let lawn = ann.feet[1] as f32;
    let log = done(&mut world, ANN, &mut ann, place(LOG, [40.0, lawn + 0.3, 50.0], 1.0))[0];
    let top = world.find(log).unwrap().pos[1] + 0.5;
    let house = done(&mut world, BEA, &mut bea, place(PILLAR, [40.0, top, 50.0], 0.01))[0];
    assert!(world.graph.supports_of(house).contains(&Node::Element(log)), "bea's house rests on the log: {:?}", world.graph.supports_of(house));
    let upper = world.find(house).unwrap().pos[1] + 0.03;
    let attic = done(&mut world, BEA, &mut bea, place(PILLAR, [40.0, upper, 50.0], 0.01))[0];
    assert!(world.graph.supports_of(attic).contains(&Node::Element(house)), "the second rests on the first: {:?}", world.graph.supports_of(attic));

    let at = world.find(log).unwrap().pos;
    refused(&mut world, ANN, &mut ann, Action::Grab { id: log }, BEA);
    refused(&mut world, ANN, &mut ann, Action::Cut { id: log, hit: at, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: None }, BEA);
    refused(&mut world, ANN, &mut ann, Action::Remove { id: log }, BEA);
    refused(&mut world, CAL, &mut cal, Action::Remove { id: log }, BEA);
    // Bea's own things are hers: she takes away her attic, though it rests on her house.
    done(&mut world, BEA, &mut bea, Action::Remove { id: attic });
    assert!(world.find(log).is_some() && world.find(house).is_some());
    laws_hold(&mut world);

    // Bea holds a plot a step off (none is held about another's things) and lets ann build in it:
    // then ann may.
    bea = Body::standing(&mut world.combined(), [41.0, 40.0, 51.0], TINY).unwrap();
    let stake = stake_at(&bea, None);
    done(&mut world, BEA, &mut bea, stake);
    done(&mut world, BEA, &mut bea, Action::Welcome { who: ANN.into(), may: true });
    refused(&mut world, CAL, &mut cal, Action::Remove { id: log }, BEA);
    let took = act(&mut world, ANN, &mut ann, Action::Grab { id: log });
    assert!(took.is_done(), "with bea's leave, ann takes up the log: {took:?}");
    laws_hold(&mut world);
}

fn laws_hold(world: &mut World) {
    if let Err(e) = laws::world_graph(world).unwrap() {
        panic!("the world graph breaks a law: {e}");
    }
}

/// How far the ground's surface is from each of `pts`, as the world now has it.
fn ground_at(world: &mut World, pts: &[[f32; 3]]) -> Vec<f32> {
    let mut out = Vec::new();
    world.region.sample(pts, TINY, &mut out).unwrap();
    out.iter().map(|a| a.distance).collect()
}

/// A tiny's reserve on the lawn (bea's plot, where others may sculpt only at a tiny's size): ann's
/// spade, a person's, dug beside it carves about it and leaves it as it was, to the bit; dug into
/// it, it is refused. Saved and opened again, the ground is the same.
#[test]
fn a_person_s_spade_beside_a_tiny_s_reserve_digs_about_it() {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save.mode = WorldMode::Workshop;
    save.rules.set_area(AreaPolicy { visitor_policy: RolePolicy::full(), border_guard: 0.0, spawn_guard: 0.0, ..AreaPolicy::owned([0, 0], CAL) });
    let mut world = open(save);
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 48.0], PERSON).unwrap();
    let lawn = Body::standing(&mut world.combined(), [40.0, 40.0, 50.0], PERSON).unwrap().feet[1] as f32;
    let (lo, hi) = ([40.0, lawn - 0.1, 50.0], [40.2, lawn + 0.1, 50.2]);
    world.rules.set_plot(Plot {
        id: 1,
        name: "bea-reserve".into(),
        lo,
        hi,
        owners: vec![BEA.into()],
        builders: Vec::new(),
        builder_policy: RolePolicy::builder(),
        visitor_policy: Some(RolePolicy::tiny_visitor()),
    });
    // Points through the reserve, and about where the spade goes in.
    let inside: Vec<[f32; 3]> = (0..64).map(|k| [lo[0] + 0.2 * (k % 4) as f32 / 3.0, lo[1] + 0.2 * (k / 16) as f32 / 3.0, lo[2] + 0.2 * ((k / 4) % 4) as f32 / 3.0]).collect();
    let before = ground_at(&mut world, &inside);
    let at = [39.75, lawn, 50.1];
    let dig = |at: [f32; 3]| Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.4 }, at, 0.05, None, PERSON), hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } };

    refused(&mut world, ANN, &mut ann, dig([40.1, lawn, 50.1]), "plot");
    let below = [at[0] - 0.15, lawn - 0.2, at[2]];
    assert!(ground_at(&mut world, &[below])[0] < -0.1, "below the lawn is ground");
    match act(&mut world, ANN, &mut ann, dig(at)) {
        Outcome::Done(_) => {}
        other => panic!("ann digs beside the reserve: {other:?}"),
    }
    assert!(ground_at(&mut world, &[below])[0] > 0.0, "the spade dug where it went in");
    let after = ground_at(&mut world, &inside);
    // Ground stays ground and air air; where the nearest surface was in the reserve, the same to the
    // bit (deeper in, the hole beside it may now be nearer: what is there is not changed for it).
    for (k, p) in inside.iter().enumerate() {
        assert_eq!(before[k] < 0.0, after[k] < 0.0, "at {p:?}: {} before, {} after", before[k], after[k]);
        let depth = (0..3).map(|a| (p[a] - lo[a]).min(hi[a] - p[a])).fold(f32::MAX, f32::min);
        if before[k].abs() < depth {
            assert_eq!(before[k].to_bits(), after[k].to_bits(), "at {p:?}: {} before, {} after", before[k], after[k]);
        }
    }
    let kept = inside.iter().enumerate().filter(|&(k, p)| before[k].abs() < (0..3).map(|a| (p[a] - lo[a]).min(hi[a] - p[a])).fold(f32::MAX, f32::min)).count();
    assert!(kept >= 8, "the surface in the reserve was asked at {kept} points");
    let spare = world.to_save().edits.last().and_then(|e| e.spare).expect("the stroke spares the reserve");
    assert!(spare.holds(lo, hi) && !spare.contains(at), "{spare:?}");

    // Saved and opened again: the same ground, the reserve and the hole.
    let text = world.to_save().to_text();
    assert!(text.contains(" spare "), "the save keeps what the stroke spared");
    let mut again = open(WorldSave::from_text(&text).unwrap());
    assert_eq!(ground_at(&mut again, &inside).iter().map(|d| d.to_bits()).collect::<Vec<_>>(), after.iter().map(|d| d.to_bits()).collect::<Vec<_>>());
    assert_eq!(ground_at(&mut again, &[at])[0].to_bits(), ground_at(&mut world, &[at])[0].to_bits());
}
