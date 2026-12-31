//! Phase G (`WORLD_PLAN.md`): support and falling. What no longer holds together comes apart, and
//! what nothing reaching the ground holds up falls: a trunk carved through drops its canopy; a notch
//! half through leaves the tree standing and a deeper one fells it; a felled tree lands on a bridge
//! beside it rather than through it; a log falls when its bridge is taken away, and into a hole dug
//! under it; two pieces resting only on each other are not held up; a cascade stops at its limit;
//! and every fall is undone with what set it off and replays bit for bit.

mod played;

#[path = "../../elements/bridge/element.rs"]
mod native_bridge;
#[path = "../../elements/pillar/element.rs"]
mod native_pillar;
#[path = "../../elements/tree/element.rs"]
mod native_tree;

use std::f32::consts::FRAC_PI_2;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use plateau_engine::atlas::Atlas;
use plateau_engine::body::{self, Body};
use plateau_engine::compose::{Composed, ComposedLog, SdfElementEntry, euler_quat, quat_rotate};
use plateau_engine::cut::{clip_scene, placement_pos_for_aim};
use plateau_engine::fastened::carve_parts;
use plateau_engine::edit::{Edit, EditLog, SavedTile, Shape, WorldSave};
use plateau_engine::graph::{Data, Node, Relation};
use plateau_engine::laws;
use plateau_engine::live::{Action, ActionLog, Actor, Footing, Outcome, SculptTarget, Summary, World, replay};
use plateau_engine::mesh_sdf::MeshSdf;
use plateau_engine::modules::{ModuleCheck, sha256_hex};
use plateau_engine::physics::Tool;
use plateau_engine::scene::{Combined, SceneWorld};
use plateau_engine::water::WaterLog;
use plateau_engine::{Limits, Material, Region, Wasm, chunk, hash, points_near};

const TINY: f32 = 0.017;
const PERSON: f32 = 1.7;
const TREE: &str = "elements/modules/tree.wasm";
const BRIDGE: &str = "elements/modules/bridge.wasm";
const PILLAR: &str = "elements/modules/pillar.wasm";
/// A spot on the garden's open lawn.
const LAWN: [f32; 3] = [38.0, 0.0, 50.0];
/// Where a bridge stands, west of the lawn.
const SPAN: [f32; 3] = [30.0, 0.0, 50.0];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("support").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn garden_save() -> WorldSave {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
    save
}

fn open(save: WorldSave) -> World {
    World::open(save, None, &repo_root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn person(world: &mut World) -> Body {
    Body::standing(&mut world.combined(), [LAWN[0] as f64 - 3.0, 40.0, LAWN[2] as f64], PERSON).unwrap()
}

/// Applies `action` and settles all it leaves (as the window does over its frames).
fn act(world: &mut World, body: &mut Body, action: Action) -> Outcome {
    world.apply_settled(Actor { id: "local", body }, action)
}

fn done(outcome: Outcome) -> Summary {
    match outcome {
        Outcome::Done(s) => s,
        other => panic!("not done: {other:?}"),
    }
}

fn place(world: &mut World, body: &mut Body, module: &str, pos: [f32; 3], yaw: f32) -> u32 {
    done(act(world, body, Action::Place { module: module.into(), pos, yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(7), params: Vec::new() })).added[0]
}

fn laws_hold(world: &mut World) {
    if let Err(e) = laws::world_graph(world).unwrap() {
        panic!("the world graph breaks a law: {e}\n{}", world.to_save().to_text());
    }
}

/// Where the trunk's bark is at height `y`, west and east, along `z` (looked for from either side).
fn trunk_at(world: &mut World, y: f32, z: f32) -> (f32, f32) {
    let mut c = world.combined();
    let west = body::look(&mut c, [LAWN[0] as f64 - 2.0, y as f64, z as f64], [1.0, 0.0, 0.0], PERSON, 4.0).unwrap().unwrap()[0] as f32;
    let east = body::look(&mut c, [LAWN[0] as f64 + 2.0, y as f64, z as f64], [-1.0, 0.0, 0.0], PERSON, 4.0).unwrap().unwrap()[0] as f32;
    (west, east)
}

/// Where the top of what is solid below `(x, z)` is, looking down.
fn top_at(world: &mut World, x: f32, z: f32) -> [f32; 3] {
    body::look(&mut world.combined(), [x as f64, 40.0, z as f64], [0.0, -1.0, 0.0], PERSON, 60.0).unwrap().unwrap().map(|c| c as f32)
}

/// How far from upright the element `id` stands: its own up's height (1 upright, 0 on its side).
fn upness(world: &World, id: u32) -> f32 {
    quat_rotate(world.find(id).unwrap().transform().rot, [0.0, 1.0, 0.0])[1]
}

/// A carve into the tree `tree` from the terrain's brush, aimed at it, with a saw.
fn carve(world: &mut World, body: &mut Body, tree: u32, edit: Edit, hit: [f32; 3]) -> Summary {
    done(act(world, body, Action::Sculpt { edit, hit, tool: Tool::Saw, target: SculptTarget::Terrain { aimed: Some(tree) } }))
}

/// A notch cut with a box from the east, `share` of the way through the trunk a metre up.
fn notch(world: &mut World, body: &mut Body, tree: u32, share: f32) -> Summary {
    let (west, east) = trunk_at(world, 1.0, LAWN[2]);
    let to = east - share * (east - west);
    let edit = Edit::carve(Shape::Box { half: [0.5, 0.06, 0.6], round: 0.0 }, [to + 0.5, 1.0, LAWN[2]], 0.01, None, PERSON);
    carve(world, body, tree, edit, [east, 1.0, LAWN[2]])
}

/// The tree chopped a metre up with a saw, pushed over east: (stump, trunk).
fn chop(world: &mut World, body: &mut Body, id: u32) -> (u32, u32, Summary) {
    let pos = world.find(id).unwrap().pos;
    let s = done(act(world, body, Action::Cut { id, hit: [pos[0], pos[1] + 0.9, pos[2]], dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) }));
    (s.added[0], s.added[1], s)
}

/// The element `id` picked up and set down flat (along z) on the lawn at `(x, z)`.
fn lay_flat(world: &mut World, body: &mut Body, id: u32, x: f32, z: f32) {
    done(act(world, body, Action::Grab { id }));
    let rot = euler_quat(0.0, FRAC_PI_2, 0.0);
    let aim = top_at(world, x, z);
    let at = placement_pos_for_aim(&world.physics_of(id).unwrap(), aim, rot, 1.0);
    done(act(world, body, Action::Drop { pos: at, rot }));
}

#[test]
fn a_trunk_carved_through_drops_its_canopy() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let tree = place(&mut world, &mut body, TREE, LAWN, 0.0);
    laws_hold(&mut world);
    let whole = world.to_save().to_text();

    // A ball carved right through the trunk at a metre and a half.
    let (west, east) = trunk_at(&mut world, 1.5, LAWN[2]);
    let ball = Edit::carve(Shape::Sphere { radius: 0.45 }, [0.5 * (west + east), 1.5, LAWN[2]], 0.05, None, PERSON);
    let s = carve(&mut world, &mut body, tree, ball, [west, 1.5, LAWN[2]]);
    assert_eq!(s.promoted, vec![tree]);
    assert_eq!(s.removed, vec![tree], "the tree is two pieces now");
    let (stump, canopy) = (s.added[0], s.added[1]);
    assert_eq!(s.fell, vec![canopy]);
    assert!(s.said.as_deref().is_some_and(|w| w.ends_with("Oak Tree fell")), "{:?}", s.said);
    assert_eq!(world.graph.derived_from(stump).map(|d| d.0), Some(tree));
    assert_eq!(world.graph.derived_from(canopy).map(|d| d.0), Some(tree));
    assert_eq!(world.footing(stump), Some(Footing::Rooted), "the stump keeps its roots");

    // The canopy dropped onto what is left of the trunk, as far as the gap was (some 0.76 m), and
    // took the carve with it.
    let fell = -world.find(canopy).unwrap().pos[1];
    assert!((0.6..0.9).contains(&fell), "it fell {fell} m");
    assert_eq!(world.graph.supports_of(canopy), vec![Node::Element(stump)]);
    assert_eq!(world.find(canopy).unwrap().local_edits.len(), 1, "the carve went with it");
    laws_hold(&mut world);

    // Undone, the tree is whole and stands; redone, it is carved and fallen again, exactly.
    let fallen = world.to_save().to_text();
    done(act(&mut world, &mut body, Action::Undo));
    assert_eq!(world.to_save().to_text(), whole);
    laws_hold(&mut world);
    done(act(&mut world, &mut body, Action::Redo));
    assert_eq!(world.to_save().to_text(), fallen);
    laws_hold(&mut world);
}

#[test]
fn a_notch_half_through_leaves_the_tree_standing_and_a_deeper_one_fells_it() {
    // Half through: it stands, one tree, carved.
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let tree = place(&mut world, &mut body, TREE, LAWN, 0.0);
    let s = notch(&mut world, &mut body, tree, 0.5);
    assert!(s.added.is_empty() && s.fell.is_empty(), "{s:?}");
    assert!(world.find(tree).is_some_and(|pl| pl.is_promoted()));
    assert_eq!(upness(&world, tree), 1.0);
    laws_hold(&mut world);

    // Four-fifths through: what is left cannot hold the crown over it. It breaks at the notch, the
    // notch closes, and the top goes over the way the notch faces (east), onto the lawn.
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let tree = place(&mut world, &mut body, TREE, LAWN, 0.0);
    let standing = world.to_save().to_text();
    let s = notch(&mut world, &mut body, tree, 0.8);
    assert_eq!(s.removed, vec![tree]);
    let (stump, top) = (s.added[0], s.added[1]);
    assert_eq!(s.fell, vec![top]);
    assert_eq!(world.footing(stump), Some(Footing::Rooted));
    assert!(upness(&world, top) < 0.5, "felled: its up is {}", upness(&world, top));
    let lean = quat_rotate(world.find(top).unwrap().transform().rot, [0.0, 1.0, 0.0]);
    assert!(lean[0] > 0.8, "it fell east, towards the notch: {lean:?}");
    assert!(world.graph.supports_of(top).contains(&Node::Terrain), "{:?}", world.graph.supports_of(top));
    laws_hold(&mut world);
    done(act(&mut world, &mut body, Action::Undo));
    assert_eq!(world.to_save().to_text(), standing, "undone, it stands uncarved");
}

#[test]
fn a_felled_tree_lands_on_a_neighbouring_bridge_rather_than_through_it() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let tree = place(&mut world, &mut body, TREE, LAWN, 0.0);
    // A bridge east of the tree, spanning east to west, where the tree will fall.
    let bridge = place(&mut world, &mut body, BRIDGE, [LAWN[0] + 3.6, 0.0, LAWN[2]], FRAC_PI_2);
    let deck = top_at(&mut world, LAWN[0] + 3.6, LAWN[2])[1];
    let (stump, trunk, s) = chop(&mut world, &mut body, tree);
    assert_eq!(s.fell, vec![trunk]);
    assert_eq!(world.falling.len(), 1, "the fall is shown, from where it began");
    let on = world.graph.supports_of(trunk);
    assert!(on.contains(&Node::Element(bridge)), "it rests on the bridge: {on:?}");
    assert!(on.contains(&Node::Element(stump)), "and on its stump: {on:?}");
    // Held up by the deck: it lies less flat than on the lawn, and over the deck's middle what is
    // seen first from above is the trunk, on the deck, not under it.
    assert!(upness(&world, trunk) > 0.2, "{}", upness(&world, trunk));
    world.finish_all_falls(None);
    let over = top_at(&mut world, LAWN[0] + 3.6, LAWN[2])[1];
    assert!(over > deck, "the trunk lies on the deck ({over} over {deck})");
    laws_hold(&mut world);
}

#[test]
fn removing_a_bridge_drops_the_log_lying_on_it_and_the_fall_is_undone_with_it() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let bridge = place(&mut world, &mut body, BRIDGE, SPAN, 0.0);
    let tree = place(&mut world, &mut body, TREE, LAWN, 0.0);
    let (_, trunk, _) = chop(&mut world, &mut body, tree);
    // Along the bridge, its middle on the deck's crown.
    done(act(&mut world, &mut body, Action::Grab { id: trunk }));
    let rot = euler_quat(0.0, FRAC_PI_2, 0.0);
    let aim = top_at(&mut world, SPAN[0], SPAN[2]);
    let at = placement_pos_for_aim(&world.physics_of(trunk).unwrap(), aim, rot, 1.0);
    done(act(&mut world, &mut body, Action::Drop { pos: at, rot }));
    assert_eq!(world.graph.supports_of(trunk), vec![Node::Element(bridge)]);
    let laid = world.to_save().to_text();

    let s = done(act(&mut world, &mut body, Action::Remove { id: bridge }));
    assert_eq!(s.fell, vec![trunk]);
    assert_eq!(world.graph.supports_of(trunk), vec![Node::Terrain]);
    assert!(world.find(trunk).unwrap().pos[1] < at[1] - 0.2, "it fell to the ground");
    laws_hold(&mut world);
    let fallen = world.to_save().to_text();
    done(act(&mut world, &mut body, Action::Undo));
    assert_eq!(world.to_save().to_text(), laid, "the bridge back, the log on it");
    done(act(&mut world, &mut body, Action::Redo));
    assert_eq!(world.to_save().to_text(), fallen);
}

#[test]
fn terrain_dug_from_under_a_log_lets_it_fall_into_the_hole() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let tree = place(&mut world, &mut body, TREE, LAWN, 0.0);
    let (_, trunk, _) = chop(&mut world, &mut body, tree);
    let (x, z) = (LAWN[0] - 8.0, LAWN[2] - 4.0);
    lay_flat(&mut world, &mut body, trunk, x, z);
    assert_eq!(world.graph.supports_of(trunk), vec![Node::Terrain]);
    let before = world.find(trunk).unwrap().pos;

    // A pit dug under the whole of it, wider than it is long.
    let ground = top_at(&mut world, x, z)[1];
    let pit = Edit::carve(Shape::Sphere { radius: 3.6 }, [x, ground - 2.0, z], 0.2, None, PERSON);
    let s = done(act(&mut world, &mut body, Action::Sculpt { edit: pit, hit: [x, ground, z], tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }));
    assert_eq!(s.fell, vec![trunk]);
    let after = world.find(trunk).unwrap().pos;
    assert!(after[1] < before[1] - 1.0, "it fell into the pit: {before:?} to {after:?}");
    assert_eq!(world.graph.supports_of(trunk), vec![Node::Terrain], "it rests on the pit's floor");
    laws_hold(&mut world);
}

#[test]
fn two_pieces_resting_only_on_each_other_are_not_held_up() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let tree = place(&mut world, &mut body, TREE, LAWN, 0.0);
    let (_, trunk, _) = chop(&mut world, &mut body, tree);
    lay_flat(&mut world, &mut body, trunk, LAWN[0] - 8.0, LAWN[2] - 4.0);
    // Cut in two where it lies: both halves lie on the lawn, neither held up by the other alone.
    let middle = {
        let pl = world.find(trunk).unwrap();
        pl.transform().local_to_world_point(world.physics_of(trunk).unwrap().local_center)
    };
    let s = done(act(&mut world, &mut body, Action::Cut { id: trunk, hit: middle, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) }));
    let (a, b) = (s.added[0], s.added[1]);
    for piece in [a, b] {
        assert!(world.graph.supports_of(piece).contains(&Node::Terrain), "#{piece} rests on {:?}", world.graph.supports_of(piece));
    }
    laws_hold(&mut world);

    // Written behind `apply`'s back as resting only on each other, the law sees through it...
    for (piece, other) in [(a, b), (b, a)] {
        world.unrelate(&Relation::rests_on(piece, Node::Terrain));
        world.relate(Relation::rests_on(piece, Node::Element(other)));
    }
    let cycle = laws::none_unsupported(&world);
    assert!(cycle.as_ref().is_err_and(|e| e.contains("nothing it rests on reaches the ground")), "{cycle:?}");
    // ...and the next action finds what they really rest on: the lawn, so neither falls.
    let s = done(act(&mut world, &mut body, Action::Interact { at: middle }));
    assert!(s.fell.is_empty());
    for piece in [a, b] {
        assert!(world.graph.supports_of(piece).contains(&Node::Terrain));
    }
    laws_hold(&mut world);
}

/// What `World::grounded` answered before it spread up once: every loose element asked again, round
/// after round, until none changed.
fn grounded_round_by_round(world: &World) -> std::collections::BTreeSet<u32> {
    let mut grounded = std::collections::BTreeSet::new();
    let mut loose = Vec::new();
    for pl in &world.placed {
        match world.footing(pl.id) {
            Some(Footing::Loose) => loose.push(pl.id),
            Some(_) => {
                grounded.insert(pl.id);
            }
            None => {}
        }
    }
    let holds: Vec<(u32, Node)> = world.graph.relations().filter(|r| world.graph.holds_up(r.kind)).filter_map(|r| r.from.element().map(|f| (f, r.to))).collect();
    loop {
        let before = grounded.len();
        for &id in &loose {
            if !grounded.contains(&id)
                && holds.iter().any(|(f, to)| {
                    *f == id
                        && match to {
                            // A player's body stands of itself (decided 2026-12-13).
                            Node::Terrain | Node::Object(..) | Node::Player(_) => true,
                            Node::Element(x) => grounded.contains(x),
                            _ => false,
                        }
                })
            {
                grounded.insert(id);
            }
        }
        if grounded.len() == before {
            return grounded;
        }
    }
}

#[test]
fn what_reaches_the_ground_is_found_as_it_was_round_by_round() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let bridge = place(&mut world, &mut body, BRIDGE, SPAN, 0.0);
    let standing = place(&mut world, &mut body, TREE, [LAWN[0] + 6.0, 0.0, LAWN[2] + 6.0], 0.0);
    let tree = place(&mut world, &mut body, TREE, LAWN, 0.0);
    let (_, trunk, _) = chop(&mut world, &mut body, tree);
    lay_flat(&mut world, &mut body, trunk, LAWN[0] - 8.0, LAWN[2] - 4.0);
    let middle = {
        let pl = world.find(trunk).unwrap();
        pl.transform().local_to_world_point(world.physics_of(trunk).unwrap().local_center)
    };
    let s = done(act(&mut world, &mut body, Action::Cut { id: trunk, hit: middle, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) }));
    let (a, b) = (s.added[0], s.added[1]);
    assert_eq!(world.grounded(), grounded_round_by_round(&world), "as played");
    let loose: Vec<u32> = world.placed.iter().map(|p| p.id).filter(|&id| world.footing(id) == Some(Footing::Loose)).collect();
    assert!(loose.contains(&a) && loose.contains(&b), "{loose:?}");

    // Written behind `apply`'s back, as the law's own test does: a stack whose top was written
    // first, a ring of two, a ring held up from outside, and what rests on a rooted tree.
    let rest_only_on = |world: &mut World, id: u32, on: Node| {
        for was in world.graph.supports_of(id) {
            world.unrelate(&Relation::rests_on(id, was));
        }
        world.relate(Relation::rests_on(id, on));
    };
    for (a_on, b_on) in [
        (Node::Element(b), Node::Element(bridge)),
        (Node::Element(b), Node::Element(a)),
        (Node::Element(b), Node::Element(standing)),
        (Node::Element(bridge), Node::Element(a)),
        (Node::Element(9999), Node::Terrain),
        (Node::Player("local".into()), Node::Element(a)),
    ] {
        rest_only_on(&mut world, a, a_on.clone());
        rest_only_on(&mut world, b, b_on.clone());
        assert_eq!(world.grounded(), grounded_round_by_round(&world), "{a} on {a_on}, {b} on {b_on}");
    }
}

#[test]
fn a_cascade_stops_at_its_limit_and_goes_on_with_the_next_action() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let bridge = place(&mut world, &mut body, BRIDGE, SPAN, 0.0);
    // Three stone pillars stood on the deck.
    let mut pillars = Vec::new();
    for dz in [-1.5, 0.0, 1.5] {
        // Its deck is an arch: on the highest of it under the pillar's foot.
        let on = [-0.3, -0.15, 0.0, 0.15, 0.3].map(|d| top_at(&mut world, SPAN[0], SPAN[2] + dz + d)).into_iter().fold([0.0f32, f32::MIN, 0.0], |a, b| if b[1] > a[1] { b } else { a });
        let p = place(&mut world, &mut body, PILLAR, [SPAN[0], on[1] + 0.045, SPAN[2] + dz], 0.0);
        assert_eq!(world.graph.supports_of(p), vec![Node::Element(bridge)], "pillar #{p} stands on the bridge");
        pillars.push(p);
    }
    laws_hold(&mut world);

    world.fall_limit = 2;
    // With a reserve to protect, the third pillar cannot be left unchecked.
    // Even a reserve outside the first two sweeps needs a complete verdict.
    world.rules.set_plot(plateau_engine::rules::Plot {
        id: 1, name: "reserve".into(), owners: vec!["bea".into()],
        lo: [42.0, -1.0, 40.0], hi: [44.0, 1.0, 42.0], roles: Default::default(), visitor_policy: None,
    });
    let before = world.hash();
    let out = act(&mut world, &mut body, Action::Remove { id: bridge });
    assert!(matches!(&out, Outcome::Denied(s) if s.contains("support budget")), "{out:?}");
    assert_eq!(world.hash(), before);
    world.rules.plots.clear();
    let s = done(world.apply(Actor { id: "local", body: &mut body }, Action::Remove { id: bridge }));
    assert_eq!(s.fell.len(), 2, "two fall with the bridge: {:?}", s.fell);
    let left = laws::none_unsupported(&world);
    assert!(left.as_ref().is_err_and(|e| e.contains("rests on nothing")), "one is left standing on nothing: {left:?}");
    // It is not forgotten: the next action, whatever it is, lets the last one fall.
    assert!(world.unsettled());
    let s = done(act(&mut world, &mut body, Action::Interact { at: SPAN }));
    assert_eq!(s.fell.len(), 1);
    for p in &pillars {
        assert_eq!(world.graph.supports_of(*p), vec![Node::Terrain], "pillar #{p}");
    }
    laws_hold(&mut world);
}

/// A session of falls (a deep notch, a tree felled onto a bridge, the bridge taken away) written to
/// the action log and replayed onto the save it began from gives the same world, every outcome as
/// it was, its graph deltas and falls too.
#[test]
fn a_session_of_falls_replays_bit_for_bit() {
    let dir = scratch("replay");
    let log_path = dir.join("session.jsonl");
    let start = garden_save();
    let mut world = open(start.clone());
    world.set_log(Some(ActionLog::create(&log_path).unwrap()));
    let mut body = person(&mut world);

    let tree = place(&mut world, &mut body, TREE, LAWN, 0.0);
    assert!(!notch(&mut world, &mut body, tree, 0.8).fell.is_empty());
    let other = place(&mut world, &mut body, TREE, [LAWN[0], 0.0, LAWN[2] + 8.0], 0.0);
    let bridge = place(&mut world, &mut body, BRIDGE, [LAWN[0] + 3.6, 0.0, LAWN[2] + 8.0], FRAC_PI_2);
    let (_, trunk, s) = chop(&mut world, &mut body, other);
    assert_eq!(s.fell, vec![trunk]);
    assert!(world.graph.supports_of(trunk).contains(&Node::Element(bridge)));
    let s = done(act(&mut world, &mut body, Action::Remove { id: bridge }));
    assert_eq!(s.fell, vec![trunk], "taken away, the bridge lets the trunk down");
    done(act(&mut world, &mut body, Action::Undo));
    done(act(&mut world, &mut body, Action::Redo));
    laws_hold(&mut world);
    world.set_log(None);

    let log = ActionLog::read(&log_path).unwrap();
    assert!(log.iter().filter(|l| matches!(&l.outcome, Outcome::Done(s) if !s.fell.is_empty())).count() >= 3);
    let mut replayed = open(start);
    replay(&mut replayed, &log).unwrap();
    assert_eq!(replayed.to_save().to_text(), world.to_save().to_text());
    assert_eq!(replayed.graph, world.graph);
}

/// Played by hand (2026-11-27): bowls dug with a person's brush round an oak's foot carved its base
/// and roots away (a terrain carve cuts the elements it reaches), yet it stood on, rooted by the
/// shape of its meshes, and nothing carved into it afterwards could fell it. Its roots holding in
/// nothing, it is `uprooted` and falls; its pieces have no roots either; undone, it stands again.
#[test]
fn a_tree_whose_foot_is_dug_away_falls_and_stays_uprooted() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let tree = place(&mut world, &mut body, TREE, LAWN, 0.0);
    let standing = world.to_save().to_text();
    let mut fell_at = None;
    let rim = [(1.3f32, 0.0f32), (-1.3, 0.0), (0.0, 1.3), (0.0, -1.3), (0.9, 0.9), (-0.9, -0.9), (0.9, -0.9), (-0.9, 0.9)];
    for (k, (dx, dz)) in rim.into_iter().enumerate() {
        let at = [LAWN[0] + dx, 0.0, LAWN[2] + dz];
        let bowl = Edit::carve(Shape::Sphere { radius: 1.28 }, at, 0.45, None, PERSON);
        let s = done(act(&mut world, &mut body, Action::Sculpt { edit: bowl, hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }));
        if s.fell.contains(&tree) && fell_at.is_none() {
            assert!(world.graph.contains(&Relation::uprooted(tree)), "it fell because its roots hold in nothing");
            assert_eq!(world.footing(tree), Some(Footing::Loose));
            fell_at = Some(k);
        }
        laws_hold(&mut world);
    }
    assert!(fell_at.is_some(), "dug round, the tree fell");
    for pl in world.placed.clone() {
        assert_eq!(world.footing(pl.id), Some(Footing::Loose), "#{} is no longer rooted", pl.id);
        assert!(world.graph.contains(&Relation::uprooted(pl.id)), "#{} has no roots", pl.id);
    }
    assert!(world.to_save().to_text().contains("rel uprooted "), "saved, it stays uprooted");
    for _ in rim {
        done(act(&mut world, &mut body, Action::Undo));
    }
    assert_eq!(world.to_save().to_text(), standing, "undone, it stands rooted again");
    laws_hold(&mut world);
}

/// Carving a ring of four trenches around the middle of a bridge deck leaves a central plank
/// island surrounded on all four sides at the same height, so no single plane can part it from the
/// outer bridge frame. The component mask (`support::mask_boxes`) splits them cleanly, the island
/// drops straight through the hole onto the lawn, decorative rails stay only on the frame, and
/// save/reload and undo/redo round-trip bit for bit.
#[test]
fn a_ring_cut_island_in_a_bridge_deck_splits_by_component_mask_and_drops_through() {
    let dir = scratch("ring_bridge");
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let bridge = place(&mut world, &mut body, BRIDGE, SPAN, 0.0);
    let deck_y = top_at(&mut world, SPAN[0], SPAN[2])[1];
    assert!(deck_y > 0.35, "bridge deck at {deck_y}");
    laws_hold(&mut world);

    // Four trenches framing a central plank island (west, east, north, south).
    let trenches = [
        Edit::carve(Shape::Box { half: [0.09, 0.25, 0.62], round: 0.01 }, [SPAN[0] - 0.42, 0.42, SPAN[2]], 0.01, None, PERSON),
        Edit::carve(Shape::Box { half: [0.09, 0.25, 0.62], round: 0.01 }, [SPAN[0] + 0.42, 0.42, SPAN[2]], 0.01, None, PERSON),
        Edit::carve(Shape::Box { half: [0.51, 0.25, 0.09], round: 0.01 }, [SPAN[0], 0.42, SPAN[2] - 0.58], 0.01, None, PERSON),
        Edit::carve(Shape::Box { half: [0.51, 0.25, 0.09], round: 0.01 }, [SPAN[0], 0.42, SPAN[2] + 0.58], 0.01, None, PERSON),
    ];
    for (k, edit) in trenches[..3].iter().enumerate() {
        let s = done(act(&mut world, &mut body, Action::Sculpt { edit: *edit, hit: edit.center, tool: Tool::Saw, target: SculptTarget::Terrain { aimed: Some(bridge) } }));
        assert!(s.removed.is_empty() && s.fell.is_empty(), "trench {k} leaves the island joined: {s:?}");
        laws_hold(&mut world);
    }
    let before_close = world.to_save().to_text();

    // Closing the fourth trench parts the island with no separating plane: component mask splits it.
    let fourth = trenches[3];
    let s = done(act(&mut world, &mut body, Action::Sculpt { edit: fourth, hit: fourth.center, tool: Tool::Saw, target: SculptTarget::Terrain { aimed: Some(bridge) } }));
    assert_eq!(s.removed, vec![bridge], "the bridge is two pieces now");
    assert_eq!(s.added.len(), 2);
    let (frame, island) = (s.added[0], s.added[1]);
    assert_eq!(s.fell, vec![island], "the surrounded island dropped");
    assert_eq!(world.graph.parent_of(frame), Some((bridge, Data::Split)));
    assert_eq!(world.graph.parent_of(island), Some((bridge, Data::Split)));
    assert!(world.find(frame).unwrap().clips.is_empty() && world.find(island).unwrap().clips.is_empty(), "non-planar mask split, no clip planes");
    assert!(!world.find(frame).unwrap().local_edits.is_empty() && !world.find(island).unwrap().local_edits.is_empty());
    assert_eq!(world.footing(frame), Some(Footing::Rooted), "the bridge frame stays rooted");
    assert_eq!(world.footing(island), Some(Footing::Loose));
    assert!(world.graph.contains(&Relation::uprooted(island)));
    assert_eq!(world.graph.supports_of(island), vec![Node::Terrain], "the island landed on the lawn beneath");
    assert!(world.find(island).unwrap().pos[1] < -0.20, "island dropped: {:?}", world.find(island).unwrap().pos);

    // Through the hole at the bridge's middle, the top surface is now the fallen island near the
    // lawn, while the side deck beam still stands at deck height.
    let hole_y = top_at(&mut world, SPAN[0], SPAN[2])[1];
    let side_y = top_at(&mut world, SPAN[0] + 0.68, SPAN[2])[1];
    assert!(hole_y < deck_y - 0.20, "hole dropped from {deck_y} to {hole_y}");
    assert!((side_y - deck_y).abs() < 0.12, "side beam still stands at {side_y} (deck was {deck_y})");

    // Decorative rails stayed on the outer frame and were culled from the inner island.
    let frame_trim = world.runtime.local_scene_of(frame).unwrap().instances.iter().filter(|i| !i.solid).count();
    let island_trim = world.runtime.local_scene_of(island).unwrap().instances.iter().filter(|i| !i.solid).count();
    assert_eq!(frame_trim, 1, "outer frame keeps its handrails");
    assert_eq!(island_trim, 0, "inner island carries no phantom handrails");
    laws_hold(&mut world);

    // Undo and redo round-trip bit-exactly (checked before `save` seals `world.modules`).
    let split_text = world.to_save().to_text();
    assert!(split_text.contains(&format!("rel derived_from {frame} {bridge} split")));
    assert!(split_text.contains(&format!("rel derived_from {island} {bridge} split")));
    done(act(&mut world, &mut body, Action::Undo));
    assert_eq!(world.to_save().to_text(), before_close);
    laws_hold(&mut world);
    done(act(&mut world, &mut body, Action::Redo));
    assert_eq!(world.to_save().to_text(), split_text);
    laws_hold(&mut world);

    // Save/reload round-trip preserves the mask, graph, and SDF samples bit-exactly.
    let save_path = dir.join("ring_bridge.plateau");
    world.save(&save_path).unwrap();
    let mut reopened = open(WorldSave::load(&save_path).unwrap());
    assert_eq!(reopened.graph, world.graph);
    assert_eq!(reopened.placed, world.placed);
    let probe = points_near([SPAN[0], 0.2, SPAN[2]], 1.2, 2000, 19);
    let (mut a, mut b) = (Vec::new(), Vec::new());
    world.combined().sample(&probe, PERSON, &mut a).unwrap();
    reopened.combined().sample(&probe, PERSON, &mut b).unwrap();
    assert_eq!(hash(&a), hash(&b));
    laws_hold(&mut reopened);
}

/// An interlocking mortise-and-tenon cut across a stone pillar has no separating plane at any
/// angle: the component mask parts them, the upper piece settles into the lower socket, and a
/// subsequent planar cut on one of the masked pieces keeps every graph law.
#[test]
fn an_interlocking_mortise_and_tenon_cut_splits_by_mask_and_survives_a_further_cut() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let ground = top_at(&mut world, LAWN[0], LAWN[2]);
    let pillar = place(&mut world, &mut body, PILLAR, ground, 0.0);
    laws_hold(&mut world);

    // U-shaped mortise-and-tenon cut: shoulders at y = 1.22, deep pocket down to y = 0.62 in the
    // middle (x in [-0.14, 0.14]), connected by two vertical slots at x = +/- 0.22.
    let cuts = [
        Edit::carve(Shape::Box { half: [0.16, 0.07, 0.50], round: 0.01 }, [LAWN[0] - 0.34, ground[1] + 1.22, LAWN[2]], 0.01, None, PERSON),
        Edit::carve(Shape::Box { half: [0.16, 0.07, 0.50], round: 0.01 }, [LAWN[0] + 0.34, ground[1] + 1.22, LAWN[2]], 0.01, None, PERSON),
        Edit::carve(Shape::Box { half: [0.06, 0.35, 0.50], round: 0.01 }, [LAWN[0] - 0.20, ground[1] + 0.92, LAWN[2]], 0.01, None, PERSON),
        Edit::carve(Shape::Box { half: [0.06, 0.35, 0.50], round: 0.01 }, [LAWN[0] + 0.20, ground[1] + 0.92, LAWN[2]], 0.01, None, PERSON),
        Edit::carve(Shape::Box { half: [0.22, 0.07, 0.50], round: 0.01 }, [LAWN[0], ground[1] + 0.62, LAWN[2]], 0.01, None, PERSON),
    ];
    let mut split = None;
    for edit in cuts {
        let target = world.placed.last().unwrap().id;
        let s = done(act(&mut world, &mut body, Action::Sculpt { edit, hit: edit.center, tool: Tool::Pickaxe, target: SculptTarget::Terrain { aimed: Some(target) } }));
        if !s.added.is_empty() {
            split = Some(s);
            break;
        }
        laws_hold(&mut world);
    }
    let s = split.expect("the mortise-and-tenon cut parts the pillar");
    let (lower, upper) = (s.added[0], s.added[1]);
    assert_eq!(world.graph.parent_of(lower), Some((pillar, Data::Split)));
    assert_eq!(world.graph.parent_of(upper), Some((pillar, Data::Split)));
    assert!(s.fell.contains(&upper), "upper tenon settled onto lower socket: {s:?}");
    assert!(world.graph.supports_of(upper).contains(&Node::Element(lower)), "rests in socket: {:?}", world.graph.supports_of(upper));
    laws_hold(&mut world);

    // A further planar cut on the upper masked piece keeps all world-graph laws.
    let pos = world.find(upper).unwrap().pos;
    let s2 = done(act(&mut world, &mut body, Action::Cut {
        id: upper,
        hit: [pos[0], pos[1] + 1.55, pos[2]],
        dir: [1.0, 0.0, 0.0],
        tool: Tool::Pickaxe,
        material: Some(Material::Stone),
    }));
    assert_eq!(s2.added.len(), 2);
    laws_hold(&mut world);
    done(act(&mut world, &mut body, Action::Undo));
    done(act(&mut world, &mut body, Action::Undo));
    laws_hold(&mut world);
}

/// Builds `garden`, `tree`, `bridge`, and `pillar` into `into` at the given rustc opt-level (`"0"`
/// for `-O0`), mirroring `areas/build.sh` and `elements/build.sh`.
fn build_o0_world_root(root: &Path) {
    let repo = repo_root();
    let out = root.join("build");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::create_dir_all(root.join("areas/modules")).unwrap();
    std::fs::create_dir_all(root.join("elements/modules")).unwrap();
    let fixed = [
        "--edition", "2024",
        "--target", "wasm32-unknown-unknown",
        "-C", "opt-level=0",
        "-C", "codegen-units=1",
        "-C", "panic=abort",
    ];
    let rlib = out.join("libplateau_sdk.rlib");
    let status = std::process::Command::new("rustc")
        .args(fixed)
        .args(["--crate-type", "rlib", "--crate-name", "plateau_sdk"])
        .arg(repo.join("sdk/src/lib.rs"))
        .arg("-o")
        .arg(&rlib)
        .status()
        .unwrap();
    assert!(status.success(), "building plateau_sdk at -O0 failed");

    let build_mod = |src: PathBuf, dest: PathBuf| {
        let status = std::process::Command::new("rustc")
            .args(fixed)
            .args(["--crate-name", "area", "--crate-type", "cdylib", "-C", "link-arg=--max-memory=67108864", "--extern"])
            .arg(format!("plateau_sdk={}", rlib.display()))
            .arg(&src)
            .arg("-o")
            .arg(&dest)
            .status()
            .unwrap();
        assert!(status.success(), "building {} at -O0 failed", src.display());
    };
    build_mod(repo.join("areas/garden/area.rs"), root.join("areas/modules/garden.wasm"));
    for name in ["tree", "bridge", "pillar"] {
        build_mod(repo.join(format!("elements/{name}/element.rs")), root.join(format!("elements/modules/{name}.wasm")));
    }
}

/// Runs the representative Phase G fall scenarios (carved trunk drop, notch break & tip, felled
/// tree landing on bridge, bridge removal cascade, and non-planar ring-cut mask split) against the
/// world root `root` with `limits`, returning the final save text, action log text, SDF sample
/// hashes at every fall site (at tiny and person scale), chunk hashes, and the live world.
fn run_fall_suite(root: &Path, limits: Limits, log_path: &Path) -> (String, String, Vec<u64>, Vec<u64>, World) {
    let mut world = World::open(garden_save(), None, root, limits, ModuleCheck::Strict, PERSON).unwrap().0;
    world.set_log(Some(ActionLog::create(log_path).unwrap()));
    let mut body = person(&mut world);

    // 1. Trunk carved through -> canopy drops onto stump.
    let t1 = place(&mut world, &mut body, TREE, LAWN, 0.0);
    let (w1, e1) = trunk_at(&mut world, 1.5, LAWN[2]);
    let ball = Edit::carve(Shape::Sphere { radius: 0.45 }, [0.5 * (w1 + e1), 1.5, LAWN[2]], 0.05, None, PERSON);
    assert!(!carve(&mut world, &mut body, t1, ball, [w1, 1.5, LAWN[2]]).fell.is_empty());

    // 2. Deep notch -> breaks and tips east onto the lawn.
    let t2_pos = [LAWN[0], 0.0, LAWN[2] - 8.0];
    let t2 = place(&mut world, &mut body, TREE, t2_pos, 0.0);
    let (w2, e2) = trunk_at(&mut world, 1.0, t2_pos[2]);
    let to = e2 - 0.8 * (e2 - w2);
    let cut_notch = Edit::carve(Shape::Box { half: [0.5, 0.06, 0.6], round: 0.0 }, [to + 0.5, 1.0, t2_pos[2]], 0.01, None, PERSON);
    assert!(!carve(&mut world, &mut body, t2, cut_notch, [e2, 1.0, t2_pos[2]]).fell.is_empty());

    // 3. Tree chopped onto neighbouring bridge, then bridge removed so trunk falls to lawn.
    let t3_pos = [LAWN[0], 0.0, LAWN[2] + 8.0];
    let t3 = place(&mut world, &mut body, TREE, t3_pos, 0.0);
    let b3 = place(&mut world, &mut body, BRIDGE, [t3_pos[0] + 3.6, 0.0, t3_pos[2]], FRAC_PI_2);
    let (_, trunk3, s3) = chop(&mut world, &mut body, t3);
    assert_eq!(s3.fell, vec![trunk3]);
    let s_rem = done(act(&mut world, &mut body, Action::Remove { id: b3 }));
    assert_eq!(s_rem.fell, vec![trunk3]);

    // 4. Ring-cut bridge deck -> non-planar component mask split & drop through hole.
    let b4 = place(&mut world, &mut body, BRIDGE, SPAN, 0.0);
    for edit in [
        Edit::carve(Shape::Box { half: [0.09, 0.25, 0.62], round: 0.01 }, [SPAN[0] - 0.42, 0.42, SPAN[2]], 0.01, None, PERSON),
        Edit::carve(Shape::Box { half: [0.09, 0.25, 0.62], round: 0.01 }, [SPAN[0] + 0.42, 0.42, SPAN[2]], 0.01, None, PERSON),
        Edit::carve(Shape::Box { half: [0.51, 0.25, 0.09], round: 0.01 }, [SPAN[0], 0.42, SPAN[2] - 0.58], 0.01, None, PERSON),
        Edit::carve(Shape::Box { half: [0.51, 0.25, 0.09], round: 0.01 }, [SPAN[0], 0.42, SPAN[2] + 0.58], 0.01, None, PERSON),
    ] {
        done(act(&mut world, &mut body, Action::Sculpt { edit, hit: edit.center, tool: Tool::Saw, target: SculptTarget::Terrain { aimed: Some(b4) } }));
    }

    world.finish_all_falls(None);
    laws_hold(&mut world);
    world.set_log(None);

    let sites = [LAWN, t2_pos, t3_pos, SPAN];
    let mut sdf_hashes = Vec::new();
    let mut out = Vec::new();
    for (idx, &site) in sites.iter().enumerate() {
        let pts = points_near([site[0], 0.6, site[2]], 2.0, 1500, 100 + idx as u32);
        for size in [TINY, PERSON] {
            world.combined().sample(&pts, size, &mut out).unwrap();
            sdf_hashes.push(hash(&out));
        }
    }
    let chunk_keys = [
        chunk::Key::new(-3, [9, 0, 12]),  // around LAWN (38, 0, 50) at person level (-3 -> 4 m chunks)
        chunk::Key::new(-3, [7, 0, 12]),  // around SPAN (30, 0, 50)
    ];
    let chunk_hashes: Vec<u64> = laws::chunk_hashes(&mut world.region, &chunk_keys).unwrap().into_iter().map(|(_, h)| h).collect();
    let save_text = world.to_save().to_text();
    let log_text = std::fs::read_to_string(log_path).unwrap();
    (save_text, log_text, sdf_hashes, chunk_hashes, world)
}

fn native_element_scene(module: &str, seed: u64) -> plateau_engine::Scene {
    match module {
        TREE => played::Native(native_tree::played(seed)).scene().unwrap(),
        BRIDGE => played::Native(native_bridge::played(seed)).scene().unwrap(),
        PILLAR => played::Native(native_pillar::played(seed)).scene().unwrap(),
        other => panic!("unexpected element module {other}"),
    }
}

/// Phase G determinism done-when: the fall scenarios produce bit-identical saves, action logs,
/// graph deltas, SDF samples, and chunk hashes:
/// 1. across `-O` and `-O0` `.wasm` modules and canonical NaNs vs native NaNs;
/// 2. between `.wasm` modules and the area & elements played natively;
/// 3. against kept cross-build hashes (verified under both `-O` release and `-O0` debug builds of
///    the engine).
#[test]
fn falls_and_hashes_match_natively_as_modules_and_across_o_and_o0() {
    let dir = scratch("determinism");
    let o0_root = dir.join("o0_root");
    build_o0_world_root(&o0_root);

    // 1. Every module used in falls matches its native source bit for bit, at both -O and -O0.
    let lawn_pts = points_near([LAWN[0], 0.5, LAWN[2]], 8.0, 2000, 77);
    let mut native_garden = played::area("garden", 7);
    let mut g_native = Vec::new();
    for size in [TINY, PERSON] {
        native_garden.sample(&lawn_pts, size, &mut g_native).unwrap();
        let h_nat = hash(&g_native);
        for (label, path) in [("-O", repo_root().join("areas/modules/garden.wasm")), ("-O0", o0_root.join("areas/modules/garden.wasm"))] {
            let mut w = Wasm::new(&std::fs::read(&path).unwrap(), 7, Limits::default()).unwrap();
            let mut out = Vec::new();
            w.sample(&lawn_pts, size, &mut out).unwrap();
            assert_eq!(hash(&out), h_nat, "garden {label} at {size} m");
        }
    }
    for module in [TREE, BRIDGE, PILLAR] {
        let nat_scene = native_element_scene(module, 7);
        for (label, root) in [("-O", repo_root()), ("-O0", o0_root.clone())] {
            let mut w = Wasm::new(&std::fs::read(root.join(module)).unwrap(), 7, Limits::default()).unwrap();
            assert_eq!(w.scene().unwrap(), nat_scene, "{module} {label} scene matches native bit for bit");
        }
    }

    // 2. Full fall suite: -O modules == canonical NaNs == -O0 modules.
    let (save_o, log_o, sdf_o, chunks_o, world_o) = run_fall_suite(&repo_root(), Limits::default(), &dir.join("log_o.jsonl"));
    let (save_nan, log_nan, sdf_nan, chunks_nan, _) =
        run_fall_suite(&repo_root(), Limits { canonical_nans: true, ..Limits::default() }, &dir.join("log_nan.jsonl"));
    let (save_o0, log_o0, sdf_o0, chunks_o0, _) = run_fall_suite(&o0_root, Limits::default(), &dir.join("log_o0.jsonl"));

    assert_eq!(save_o, save_nan, "canonical NaNs match default Limits");
    assert_eq!(log_o, log_nan);
    assert_eq!(sdf_o, sdf_nan);
    assert_eq!(chunks_o, chunks_nan);

    assert_eq!(save_o, save_o0, "-O and -O0 .wasm modules give identical saves");
    assert_eq!(log_o, log_o0, "-O and -O0 .wasm modules give identical action logs");
    assert_eq!(sdf_o, sdf_o0, "-O and -O0 .wasm modules give identical SDF hashes");
    assert_eq!(chunks_o, chunks_o0, "-O and -O0 .wasm modules give identical chunk hashes");

    // 3. Native world (native garden + native element scenes / MeshSdfs) matches WASM world
    //    bit for bit across all fall sites and chunk hashes.
    let mut native_sdf_entries = Vec::new();
    let mut native_scene_world = SceneWorld::default();
    for pl in &world_o.placed {
        let raw = native_element_scene(&pl.module, pl.seed);
        let clipped = clip_scene(&raw, &pl.clips);
        let local_scene = if pl.is_promoted() && !pl.local_edits.is_empty() {
            MeshSdf::from_solid_scene(&clipped).and_then(|s| carve_parts(&clipped, &s, &pl.local_edits)).unwrap_or_else(|| clipped.clone())
        } else {
            clipped.clone()
        };
        native_scene_world.add_layer_filtered(pl.id, &local_scene, Some(pl.transform()), pl.is_promoted());
        if pl.is_promoted()
            && let Some(msdf) = MeshSdf::from_solid_scene(&clipped)
        {
            native_sdf_entries.push(SdfElementEntry::from_promoted_mesh(pl.clone(), Arc::new(msdf)));
        }
    }
    let native_log = Arc::new(ComposedLog::new_with_water(
        Arc::new(EditLog::from_edits(world_o.edits.edits().to_vec()).unwrap()),
        native_sdf_entries,
        Arc::new(WaterLog::from_bodies(world_o.water.bodies().to_vec()).unwrap()),
        0,
    ));
    let mut native_composed = Composed::new(Atlas::single(played::area("garden", 7)), native_log);
    let sites = [LAWN, [LAWN[0], 0.0, LAWN[2] - 8.0], [LAWN[0], 0.0, LAWN[2] + 8.0], SPAN];
    let mut native_sdf_hashes = Vec::new();
    let mut out = Vec::new();
    for (idx, &site) in sites.iter().enumerate() {
        let pts = points_near([site[0], 0.6, site[2]], 2.0, 1500, 100 + idx as u32);
        for size in [TINY, PERSON] {
            Combined { region: &mut native_composed, world: &native_scene_world }.sample(&pts, size, &mut out).unwrap();
            native_sdf_hashes.push(hash(&out));
        }
    }
    assert_eq!(native_sdf_hashes, sdf_o, "native garden + native elements match WASM world bit for bit");
    let chunk_keys = [chunk::Key::new(-3, [9, 0, 12]), chunk::Key::new(-3, [7, 0, 12])];
    let native_chunks: Vec<u64> = laws::chunk_hashes(&mut native_composed, &chunk_keys).unwrap().into_iter().map(|(_, h)| h).collect();
    assert_eq!(native_chunks, chunks_o, "native chunk hashes match WASM chunk hashes bit for bit");

    // 4. Cross-build golden digest: verified bit-identical whether `plateau-engine` itself is
    //    built with `-O` (`--release`), dev (`opt-level=1`), or `-O0` (`-C opt-level=0`).
    //    Made again 2026-11-28: an element's cells are made in its own frame (`cells_of`), a tip
    //    turns up to 15° a step, and settling has a budget (`SETTLE_BUDGET`, the rest settled by
    //    `Action::Settle`), so where pieces come to rest moved a little. Made again the same day:
    //    a cut's push is given once, not again when a fall goes on in a later settle. And again: a
    //    tip asks every point that moves (not only what goes down), and what hangs over an edge
    //    stopped as it starts to turn slides off. Made again 2026-11-30 (phase L): the giant was
    //    dropped (`LARGEST` 34 → 3.4 m, `garden.wasm` rebuilt without its giant place). The log's
    //    made again 2026-12-06 (R1): `plateau-log 2` keeps the world's clock on each line; the
    //    save, the SDF and the chunks the same, and the log replayed onto that same save. The save's
    //    made again 2026-12-14 (V): `plateau-world 4` heads it; the log, the SDF and the chunks the
    //    same. I1 and I2 bumped the save header; I3 (`plateau-world 12`) computes surviving edited
    //    bounds and mass for carved/masked descendants, keeping the action log identical. I4 bumped
    //    the header twice (`plateau-world 14`), and with the old one the save's hash is the old one.
    //    Made again 2026-12-27 (hand test, group 2): pieces come to rest elsewhere, so all four
    //    differ (the SDF and the chunks are asked with the pieces in them); the lawn's stayed. Group 3 bumped the
    //    header (`plateau-world 15`), and with the old one the save's hash is the old one. So did group 5
    //    (`plateau-world 16`). Made again 2026-12-30 (hand test, group 8): what falls slides and tips otherwise,
    //    so the save and what is asked about two of the pieces differ; the log and the chunks are the same.
    //    Made again 2026-12-31 (group 9): the boxes that part the ring from its island end at the cells'
    //    faces, no longer rounded and a third of a cell beyond, and a carved piece's bounds hold its thin
    //    ends too, so the first crown lies 7 mm lower; the log is the same.
    //    I5 bumped the header (`plateau-world 17`), and with the old one the save's hash is the old one.
    const KEPT_SAVE_SHA: &str = "9aa06ff77cf2b9b7e34d8c9aff96cf324517a801b6003abe626c712c90aadbdc";
    const KEPT_LOG_SHA: &str = "d1a101a572d542ce085f4fd0e633bead1636a32ad3f62dca29731788e0a82cd4";
    const KEPT_SDF: [u64; 8] = [
        0x65fb_42a0_1641_d996,
        0x1e58_a88d_e060_4da1,
        0x3516_e82f_2e51_1482,
        0xb5f4_58fc_dacb_46e3,
        0xb893_d4bc_a087_582d,
        0x972e_b194_03d9_1cc4,
        0x4135_d6a6_76b3_eddc,
        0xc49b_01b1_e588_8976,
    ];
    const KEPT_CHUNKS: [u64; 2] = [0xa14f_82ed_b890_2b42, 0x4949_c785_4aaf_3d40];

    let save_sha = sha256_hex(save_o.as_bytes());
    let log_sha = sha256_hex(log_o.as_bytes());
    if std::env::var_os("PLATEAU_KEEP").is_some() {
        eprintln!("FALL_SUITE_SAVE_SHA = {save_sha}");
        eprintln!("FALL_SUITE_LOG_SHA  = {log_sha}");
        eprintln!("FALL_SUITE_SDF      = {sdf_o:016x?}");
        eprintln!("FALL_SUITE_CHUNKS   = {chunks_o:016x?}");
    } else {
        assert_eq!(save_sha, KEPT_SAVE_SHA, "fall suite save hash changed across build");
        assert_eq!(log_sha, KEPT_LOG_SHA, "fall suite action log hash changed across build");
        assert_eq!(sdf_o, KEPT_SDF, "fall suite SDF hashes changed across build");
        assert_eq!(chunks_o, KEPT_CHUNKS, "fall suite chunk hashes changed across build");
    }
}

/// Played by hand (2026-11-27): after chopping an oak, sculpting at the stump's root or the grass
/// right beside it previously hit the fallen trunk's wider AABB along the camera ray and promoted
/// the fallen trunk instead of sculpting the stump or terrain. `scene_element_at` asks the exact
/// surface at the aimed point, and `promote_overlapping_scene_elements` checks exact solid
/// distance, so the fallen trunk is never hijacked.
#[test]
fn aiming_at_a_stumps_root_or_the_grass_beside_it_never_targets_the_fallen_trunk() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let tree = place(&mut world, &mut body, TREE, LAWN, 0.0);
    let (stump, trunk, _) = chop(&mut world, &mut body, tree);
    world.finish_all_falls(None);
    laws_hold(&mut world);

    // Aim directly at the stump's west side near the base: must resolve to the stump, not the fallen trunk.
    let (west, _) = trunk_at(&mut world, 0.35, LAWN[2]);
    let stump_hit = [west, 0.35, LAWN[2]];
    assert_eq!(world.scene_element_at(stump_hit, PERSON), Some(stump));

    // Aim at the grass 1.0 m west of the stump (clear of the roots and of the east-fallen trunk):
    // must resolve to terrain (`None`), and carving there promotes only the stump (which the
    // 1.28 m sphere reaches), leaving the fallen trunk untouched.
    let grass_hit = top_at(&mut world, LAWN[0] - 1.1, LAWN[2]);
    assert_eq!(world.scene_element_at(grass_hit, PERSON), None);
    let bowl = Edit::carve(Shape::Sphere { radius: 1.0 }, grass_hit, 0.25, None, PERSON);
    let s = done(act(&mut world, &mut body, Action::Sculpt {
        edit: bowl,
        hit: grass_hit,
        tool: Tool::All,
        target: SculptTarget::Terrain { aimed: None },
    }));
    assert_eq!(s.promoted, vec![stump], "only the stump is touched by the carve near its root");
    assert!(!world.find(trunk).unwrap().is_promoted(), "the fallen trunk behind the stump stays untouched");
    // Once promoted, aiming back at the stump still resolves to the stump.
    let stump_east = body::look(&mut world.combined(), [LAWN[0] as f64 + 1.2, 0.45, LAWN[2] as f64], [-1.0, 0.0, 0.0], PERSON, 2.0).unwrap().unwrap().map(|c| c as f32);
    assert_eq!(world.scene_element_at(stump_east, PERSON), Some(stump));
    laws_hold(&mut world);
}

#[test]
fn clipped_element_meshes_stay_watertight_across_single_and_chained_cuts() {
    use plateau_engine::cut::{ClipPlane, clip_scene};
    use plateau_engine::mesh_sdf::MeshSdf;

    let count_boundary = |sc: &plateau_engine::Scene| -> (usize, usize) {
        let quant = |p: [f32; 3]| -> [i64; 3] {
            [
                (p[0] as f64 * 10_000.0).round() as i64,
                (p[1] as f64 * 10_000.0).round() as i64,
                (p[2] as f64 * 10_000.0).round() as i64,
            ]
        };
        let mut open = 0usize;
        let mut nonman = 0usize;
        for inst in &sc.instances {
            if !inst.solid {
                continue;
            }
            let mesh = &sc.meshes[inst.mesh as usize];
            let mut edges: std::collections::BTreeMap<([i64; 3], [i64; 3]), usize> = std::collections::BTreeMap::new();
            for tri in mesh.indices.as_chunks::<3>().0 {
                let ps = [
                    quant(mesh.vertices[tri[0] as usize].pos),
                    quant(mesh.vertices[tri[1] as usize].pos),
                    quant(mesh.vertices[tri[2] as usize].pos),
                ];
                if ps[0] == ps[1] || ps[1] == ps[2] || ps[2] == ps[0] {
                    continue;
                }
                for (u, v) in [(ps[0], ps[1]), (ps[1], ps[2]), (ps[2], ps[0])] {
                    let key = if u < v { (u, v) } else { (v, u) };
                    *edges.entry(key).or_default() += 1;
                }
            }
            open += edges.values().filter(|&&c| c == 1).count();
            nonman += edges.values().filter(|&&c| c > 2).count();
        }
        (open, nonman)
    };

    let mut catalog = plateau_engine::compose::ElementCatalog::new(repo_root(), Limits::default());
    let tree = catalog.get_or_load(TREE).unwrap();
    let raw = tree.compiled.instantiate(218).unwrap().scene().unwrap();
    assert_eq!(count_boundary(&raw), (0, 0), "unclipped tree must be watertight");

    // Exact single-cut and double-cut clip planes from live play-testing (including short ~3 mm
    // quad-diagonal cut segments and multi-tube bough+trunk intersections).
    let y_lo = ClipPlane::new([0.0, -1.0, 0.0], -1.3417867);
    let y_hi = ClipPlane::new([0.0, 1.0, 0.0], 1.3417867);
    let diag_a = ClipPlane::new([0.81644994, -0.321231, -0.47981268], -0.3965153);
    let diag_b = diag_a.flipped();
    let diag_c = ClipPlane::new([0.7221242, -0.66356444, -0.19549656], -1.6637183);

    for (label, planes) in [
        ("stump", vec![y_lo]),
        ("upper", vec![y_hi]),
        ("upper_a", vec![y_hi, diag_a]),
        ("upper_b", vec![y_hi, diag_b]),
        ("triple", vec![y_hi, diag_b, diag_c]),
    ] {
        let clipped = clip_scene(&raw, &planes);
        let (open, nonman) = count_boundary(&clipped);
        assert_eq!((open, nonman), (0, 0), "{label} must stay watertight (no open/non-manifold edges)");

        // Promoted MeshSdf must stay Lipschitz-safe (|grad d| <= 1.15) at TINY scale with no
        // open-cap inside/outside sign flips.
        let msdf = MeshSdf::from_solid_scene(&clipped).expect("clipped piece keeps solid mesh");
        let lo = msdf.lo();
        let hi = msdf.hi();
        let mid = [0, 1, 2].map(|a| 0.5 * (lo[a] + hi[a]));
        let rad = [0, 1, 2].map(|a| 0.6 * (hi[a] - lo[a])).into_iter().fold(0.0f32, f32::max);
        let eps = 0.001f32;
        let mut max_grad = 0.0f32;
        for p in points_near(mid, rad, 400, 17) {
            let d0 = msdf.sample(p, f32::INFINITY).unwrap().distance;
            let dx = (msdf.sample([p[0] + eps, p[1], p[2]], f32::INFINITY).unwrap().distance - d0) / eps;
            let dy = (msdf.sample([p[0], p[1] + eps, p[2]], f32::INFINITY).unwrap().distance - d0) / eps;
            let dz = (msdf.sample([p[0], p[1], p[2] + eps], f32::INFINITY).unwrap().distance - d0) / eps;
            max_grad = max_grad.max((dx * dx + dy * dy + dz * dz).sqrt());
        }
        assert!(max_grad <= 1.15, "{label} promoted MeshSdf must stay Lipschitz-safe, got |grad|={max_grad:.3}");
    }

    // Bridge deck & piers also stay watertight under tilted cuts.
    let bridge = catalog.get_or_load(BRIDGE).unwrap();
    let raw_bridge = bridge.compiled.instantiate(11).unwrap().scene().unwrap();
    for plane in [
        ClipPlane::new([1.0, 0.0, 0.0], 0.35),
        ClipPlane::new([0.0, 1.0, 0.0], 0.18),
        ClipPlane::new([0.6, 0.8, 0.0], 0.12),
    ] {
        let a = clip_scene(&raw_bridge, &[plane]);
        let b = clip_scene(&raw_bridge, &[plane.flipped()]);
        assert_eq!(count_boundary(&a), (0, 0), "bridge +half must stay watertight");
        assert_eq!(count_boundary(&b), (0, 0), "bridge -half must stay watertight");
    }
}

/// Played by hand (2026-11-27): chopping an oak left the fallen trunk resting on top of the stump;
/// digging a pit through the stump's lower trunk split the upper stump loose, yet `meets()` used
/// unsigned mesh proximity without checking motion direction, so the trunk resting *above* the
/// severed stump froze it floating in mid-air with no support. Stepping along the fall direction
/// lets the severed stump drop into the pit and the trunk follow it.
#[test]
fn a_severed_stump_under_a_fallen_trunk_drops_into_the_pit_instead_of_floating() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let site = [31.919285, 0.018911324, 45.120136];
    let tree = place(&mut world, &mut body, TREE, site, 0.0);
    let s = done(act(&mut world, &mut body, Action::Cut {
        id: tree,
        hit: [31.896683, 1.7236083, 45.340374],
        dir: [0.406281, -0.30029318, -0.86299455],
        tool: Tool::All,
        material: Some(Material::Wood),
    }));
    let (stump, trunk) = (s.added[0], s.added[1]);
    assert!(world.graph.supports_of(trunk).contains(&Node::Element(stump)), "trunk rests on stump");
    laws_hold(&mut world);

    // Dig a pit through the stump's lower trunk — splits off the upper stump right under `trunk`.
    let pit1 = Edit::carve(Shape::Sphere { radius: 1.2750001 }, [31.55847, -0.06082036, 45.93107], 0.44625002, None, PERSON);
    let s1 = done(act(&mut world, &mut body, Action::Sculpt {
        edit: pit1,
        hit: [31.55847, -0.06082036, 45.93107],
        tool: Tool::All,
        target: SculptTarget::Terrain { aimed: None },
    }));
    assert!(!s1.fell.is_empty(), "severed upper stump and trunk must fall");
    laws_hold(&mut world);

    // Dig out the remaining root beneath — everything loose must rest on solid support, nothing floating.
    let pit2 = Edit::carve(Shape::Sphere { radius: 1.2750001 }, [31.753262, -0.6693301, 44.828728], 0.44625002, None, PERSON);
    let _s2 = done(act(&mut world, &mut body, Action::Sculpt {
        edit: pit2,
        hit: [31.753262, -0.6693301, 44.828728],
        tool: Tool::All,
        target: SculptTarget::Terrain { aimed: None },
    }));
    for pl in &world.placed {
        if world.footing(pl.id) == Some(plateau_engine::live::Footing::Loose) {
            assert!(!world.graph.supports_of(pl.id).is_empty(), "loose #{} must not float unsupported", pl.id);
        }
    }
    laws_hold(&mut world);
}

/// Settling has a budget (`SETTLE_BUDGET`): an action that would ask more leaves the rest for later
/// (`World::unsettled`), and `Action::Settle` (sent by the window each frame) settles it further.
/// Played by hand (2026-11-28), one cut into a pile of carved pieces took most of a second, all of
/// it settling. One undo takes the action back with all its settling, one redo brings both, and the
/// log, settles and all, replays to the same world.
#[test]
fn settling_left_for_later_settles_and_is_undone_with_its_action() {
    let dir = scratch("settle_later");
    let log_path = dir.join("session.jsonl");
    let start = garden_save();
    let mut world = open(start.clone());
    world.set_log(Some(ActionLog::create(&log_path).unwrap()));
    let mut body = person(&mut world);
    let tree = place(&mut world, &mut body, TREE, LAWN, 0.0);
    let standing = world.to_save().to_text();

    // A notch four-fifths through: the top breaks off and goes over, more than one action's worth.
    let notch_at = |world: &mut World| {
        let (_, east) = trunk_at(world, 1.0, LAWN[2]);
        [east, 1.0, LAWN[2]]
    };
    let at = notch_at(&mut world);
    let (west, east) = trunk_at(&mut world, 1.0, LAWN[2]);
    let deep = 0.8 * (east - west);
    let cut = Edit::carve(Shape::Box { half: [deep * 0.5, 0.12, 0.6], round: 0.01 }, [east - deep * 0.5 + 0.02, 1.0, LAWN[2]], 0.0, None, PERSON);
    let s = done(world.apply(Actor { id: "local", body: &mut body }, Action::Sculpt { edit: cut, hit: at, tool: Tool::Saw, target: SculptTarget::Terrain { aimed: Some(tree) } }));
    assert!(world.unsettled(), "the fall is left for later: {s:?}");
    let mut frames = 0;
    while world.unsettled() {
        world.apply(Actor { id: "local", body: &mut body }, Action::Settle);
        frames += 1;
        assert!(frames < 100, "settling ends");
    }
    assert!(matches!(world.apply(Actor { id: "local", body: &mut body }, Action::Settle), Outcome::Unchanged(_)), "nothing more to settle");
    laws_hold(&mut world);
    let settled = world.to_save().to_text();
    assert!(world.find(tree).is_none(), "the tree broke");

    // One undo: the tree stands whole; one redo: broken and at rest, as it was.
    done(world.apply(Actor { id: "local", body: &mut body }, Action::Undo));
    assert_eq!(world.to_save().to_text(), standing);
    done(world.apply(Actor { id: "local", body: &mut body }, Action::Redo));
    assert_eq!(world.to_save().to_text(), settled);
    world.set_log(None);

    let log = ActionLog::read(&log_path).unwrap();
    assert_eq!(log.iter().filter(|l| l.action == Action::Settle).count(), frames + 1);
    let mut again = open(start);
    replay(&mut again, &log).unwrap();
    assert_eq!(again.to_save().to_text(), settled);
}

/// Played by hand (2026-11-28): a tree felled toward the pond tipped over the stump, then, its push
/// given again when its fall went on in the next frame (out of budget), on over its crown into the
/// water, and stood on it, trunk up. Its push is given once: it lies on its side, as on the lawn.
#[test]
fn a_tree_felled_toward_the_pond_lies_on_its_side() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    for x in [29.0f32, 30.0, 31.0] {
        let ground = body::look(&mut world.combined(), [x as f64, 5.0, 36.0], [0.0, -1.0, 0.0], PERSON, 20.0).unwrap().unwrap();
        let at = [x, ground[1] as f32, 36.0];
        let tree = place(&mut world, &mut body, TREE, at, 0.0);
        // Sawn a metre up, from the shore's side, the saw going on towards the water.
        let s = done(act(&mut world, &mut body, Action::Cut { id: tree, hit: [at[0] + 0.257, at[1] + 1.042, at[2]], dir: [-0.903, -0.421, 0.084], tool: Tool::Saw, material: Some(Material::Wood) }));
        let top = *s.added.iter().max().unwrap();
        let tf = world.find(top).unwrap().transform();
        let (o, u) = (tf.local_to_world_point([0.0; 3]), tf.local_to_world_point([0.0, 1.0, 0.0]));
        let up = [u[0] - o[0], u[1] - o[1], u[2] - o[2]];
        assert!(up[1].abs() < 0.5 && up[0] < -0.8, "felled at x {x}, its top lies on its side towards the water, its up now {up:?}");
        laws_hold(&mut world);
        world.apply(Actor { id: "local", body: &mut body }, Action::Undo);
        world.apply(Actor { id: "local", body: &mut body }, Action::Undo);
    }
}

/// How far the element `id` is in the ground (the terrain and every SDF element), its solid
/// sampled on a 40³ grid over its bounds.
fn sunk_into_ground(world: &mut World, id: u32) -> f32 {
    let pl = world.find(id).unwrap().clone();
    let sdf = world.catalog.mesh_sdf_of(&pl).unwrap().unwrap();
    let edits = world.carving_of(&pl).map(|c| c.edits).unwrap_or_default();
    let tf = pl.transform();
    let (lo, hi) = tf.world_bounds(sdf.bounds());
    let n = 40;
    let mut pts = Vec::new();
    for x in 0..n {
        for y in 0..n {
            for z in 0..n {
                let p = [0, 1, 2].map(|k| lo[k] + (hi[k] - lo[k]) * ([x, y, z][k] as f32 + 0.5) / n as f32);
                let lp = tf.world_to_local_point(p);
                if sdf.sample(lp, f32::INFINITY).map(|a| edits.iter().fold(a, |a, e| e.apply(lp, a))).is_some_and(|a| a.distance < 0.0) {
                    pts.push(p);
                }
            }
        }
    }
    let mut out = Vec::new();
    world.region.sample(&pts, PERSON, &mut out).unwrap();
    out.iter().filter(|a| a.material != Material::Water).map(|a| -a.distance).fold(0.0, f32::max)
}

/// Played by hand (2026-11-28): a log set down on the garden wall's top was left 8 cm in it, where
/// the carried ghost was (and, tipped off it, swung its end into the wall's face, which a tip did
/// not ask: only what went down). Set down, it is lifted out of what it was in; tipped, every point
/// that moves is asked.
#[test]
fn a_log_set_down_on_a_wall_is_not_left_in_it() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let at = [14.76564f32, -0.15142554, 39.836823];
    let tree = place(&mut world, &mut body, TREE, at, 0.0);
    let s = done(act(&mut world, &mut body, Action::Cut { id: tree, hit: [at[0] + 0.257, at[1] + 1.042, at[2]], dir: [0.903, -0.421, 0.084], tool: Tool::Saw, material: Some(Material::Wood) }));
    let top = *s.added.iter().max().unwrap();
    // Its trunk sawn off below the crown: the log.
    let tf = world.find(top).unwrap().transform();
    let s = done(act(&mut world, &mut body, Action::Cut { id: top, hit: tf.local_to_world_point([0.0, 2.2, 0.0]), dir: tf.local_to_world_dir([0.0, 1.0, 0.0]), tool: Tool::Saw, material: Some(Material::Wood) }));
    let log = *s.added.iter().min().unwrap();
    body.feet = [12.6, 0.06, 35.8];
    done(act(&mut world, &mut body, Action::Grab { id: log }));
    // As it was set down by hand, on the west wall's top.
    done(act(&mut world, &mut body, Action::Drop { pos: [10.9537325, 2.7096775, 35.79154], rot: [0.612077, -0.35406458, 0.35406455, 0.61207706] }));
    let sunk = sunk_into_ground(&mut world, log);
    assert!(sunk < 0.02, "the log is {sunk} m into the wall");
    laws_hold(&mut world);
}

/// Played by hand (2026-11-28): a quarter of a stump, roots and all, set down in the pond stood on
/// the water's surface, where its fall stopped: water floated nothing whose shape has roots, even
/// pulled up. Pulled up, it floats, partly under.
#[test]
fn a_stump_pulled_up_and_set_down_in_the_pond_goes_into_the_water() {
    let mut world = open(garden_save());
    let mut body = person(&mut world);
    let at = [14.76564f32, -0.15142554, 39.836823];
    let off = |d: [f32; 3]| [at[0] + d[0], at[1] + d[1], at[2] + d[2]];
    let tree = place(&mut world, &mut body, TREE, at, 0.0);
    let s = done(act(&mut world, &mut body, Action::Cut { id: tree, hit: off([0.257, 1.042, 0.0]), dir: [0.903, -0.421, 0.084], tool: Tool::Saw, material: Some(Material::Wood) }));
    let stump = *s.added.iter().min().unwrap();
    // Its stump sawn down its length, and one half of it again, as by hand.
    let s = done(act(&mut world, &mut body, Action::Cut { id: stump, hit: off([0.0009, 0.8064, 0.2741]), dir: [-0.1002823, -0.757842, -0.64468527], tool: Tool::Saw, material: Some(Material::Wood) }));
    let half = *s.added.iter().min().unwrap();
    let s = done(act(&mut world, &mut body, Action::Cut { id: half, hit: off([0.038, 1.0009, 0.2602]), dir: [-0.082678124, -0.68892086, -0.7201058], tool: Tool::Saw, material: Some(Material::Wood) }));
    let piece = s.added.iter().copied().find(|&id| matches!(world.apply(Actor { id: "local", body: &mut body }, Action::Grab { id }), Outcome::Done(_))).expect("a quarter is carried");
    assert!(world.physics_of(piece).unwrap().rooted, "its shape has roots");
    for (x, deep) in [(17.43f32, false), (21.0, true)] {
        done(act(&mut world, &mut body, Action::Drop { pos: [x, 0.236, 35.95], rot: [0.0, 0.60066324, 0.0, 0.79950213] }));
        let pl = world.find(piece).unwrap().clone();
        let sdf = world.catalog.mesh_sdf_of(&pl).unwrap().unwrap();
        let tf = pl.transform();
        let (lo, hi) = tf.world_bounds(sdf.bounds());
        let (mut inside, mut under) = (0, 0);
        let n = 30;
        for i in 0..n {
            for j in 0..n {
                for k in 0..n {
                    let p = [0, 1, 2].map(|a| lo[a] + (hi[a] - lo[a]) * ([i, j, k][a] as f32 + 0.5) / n as f32);
                    if sdf.sample(tf.world_to_local_point(p), f32::INFINITY).is_some_and(|a| a.distance < 0.0) {
                        inside += 1;
                        under += (p[1] < -0.3) as usize;
                    }
                }
            }
        }
        let share = under as f32 / inside as f32;
        assert!(share > 0.05, "at x {x}: {:.0}% of it under the water's level, its lowest at {}", 100.0 * share, lo[1]);
        if deep {
            assert!(world.floating.contains_key(&piece), "at x {x}, in deep water, it floats");
        }
        laws_hold(&mut world);
        done(act(&mut world, &mut body, Action::Grab { id: piece }));
    }
}

/// A log set down where two others lie on each other, found by chance (R3): the two tipped each
/// other over without end, a little further with every `Settle`, so a session never came to the
/// next change (and a window settled every frame for ever). Each falls so often, and then stays.
#[test]
fn pieces_that_tip_each_other_over_come_to_rest() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let save = WorldSave::load(&root.join("engine/tests/corpus/tipping-for-ever.plateau")).unwrap();
    let mut world = World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, 1.7).unwrap().0;
    let cal = |feet: [f64; 3]| plateau_engine::live::LoggedPlayer { id: "cal".into(), feet, size: 1.7, yaw: 0.0, carried: None };
    let log = world.find(4).unwrap().pos.map(|c| c as f64);
    assert!(world.apply_as(&cal(log), Action::Grab { id: 4 }).is_done());
    let down = Action::Drop { pos: [38.938892, -0.11038062, 44.9904], rot: [0.0, 0.0, 0.0, 0.99999964] };
    let stands = cal([42.4387, 0.02594, 48.591]);
    assert!(world.apply_as(&stands, down).is_done());
    let mut settles = 0;
    while world.unsettled() {
        world.apply_as(&stands, Action::Settle);
        settles += 1;
        assert!(settles < 4 * plateau_engine::live::MOST_FALLS_OF_ONE, "still settling");
    }
    assert_eq!(world.unborne(), [], "nothing the ground bears holds these");
    // The rest of the pile was left as an older engine let it lie: asked once, it too is at rest.
    for _ in 0..4 {
        world.ask_all_again();
    }
    assert_eq!(world.ask_all_again(), [], "asked again, these went on falling");
    if let Err(e) = laws::world_graph(&mut world).unwrap() {
        panic!("{e}");
    }
}

/// A log cut among others, found by chance (R3): what one of its pieces asks before it may fall
/// costs more than one action may (`SETTLE_BUDGET`), so it asked the same again with every `Settle`.
#[test]
fn a_piece_that_asks_more_than_the_budget_comes_to_rest() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let save = WorldSave::load(&root.join("engine/tests/corpus/asking-for-ever.plateau")).unwrap();
    let mut world = World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, 1.7).unwrap().0;
    let bea = plateau_engine::live::LoggedPlayer { id: "bea".into(), feet: [42.0166, 0.026546, 50.33024], size: 1.7, yaw: 0.0, carried: None };
    let cut = Action::Cut { id: 2, hit: [40.228798, 0.8, 45.6552], dir: [1.0, 0.0, 0.0], tool: Tool::All, material: Some(Material::Wood) };
    assert!(world.apply_as(&bea, cut).is_done());
    let mut settles = 0;
    while world.unsettled() {
        world.apply_as(&bea, Action::Settle);
        settles += 1;
        assert!(settles < 4 * plateau_engine::live::MOST_FALLS_OF_ONE, "still settling");
    }
    assert_eq!(world.unborne(), [], "nothing the ground bears holds these");
    assert_eq!(world.ask_all_again(), [], "asked again, these went on falling");
    if let Err(e) = laws::world_graph(&mut world).unwrap() {
        panic!("{e}");
    }
}

/// What falls meets what is solid as one field, as walking and vehicles do, and laying an element
/// that opens the ground shakes what stood there: a log and a stone pillar on the lawn, a lake laid
/// under them, and the log floats on its water and the pillar sinks to its bed. (Falls asked the
/// ground without what an element opens in it, so both stayed on grass that was gone; and laying
/// the lake did not ask them: `WORLD_PLAN.md`, "Fixed 2026-12-13" and "Left of S".)
#[test]
fn what_stood_where_a_lake_is_laid_floats_or_sinks_into_it() {
    let mut world = open(garden_save());
    let mut body = Body::standing(&mut world.combined(), [34.0, 5.0, 46.0], PERSON).unwrap();
    let lawn = world.ground_height(42.0, 44.0).unwrap();
    let log = place(&mut world, &mut body, "elements/modules/log.wasm", [41.0, lawn + 0.5, 45.2], 0.0);
    let pillar = place(&mut world, &mut body, PILLAR, [44.0, lawn, 44.0], 0.0);
    let tree = place(&mut world, &mut body, TREE, [42.0, lawn, 44.0], 0.0);
    assert_eq!(world.footing(log), Some(Footing::Loose), "the log lies on the lawn");
    assert_eq!(world.footing(tree), Some(Footing::Rooted), "the tree is rooted in the lawn");
    let lake = world.lake_at("elements/modules/lake.wasm", 42.0, 44.0, [6.0, 4.0], 1.6).expect("ground under the lake");
    let level = match &lake {
        Action::Place { pos, .. } => pos[1],
        _ => unreachable!(),
    };
    done(act(&mut world, &mut body, lake));
    let bed = world.ground_height(44.0, 44.0).unwrap();
    let y = world.find(log).unwrap().pos[1];
    assert_eq!(world.footing(log), Some(Footing::Floating), "the log floats on the lake (at {y}, the water at {level}, the lawn was at {lawn}); it rests on {:?}", world.graph.supports_of(log));
    let p = world.find(pillar).unwrap().pos[1];
    assert!(p < bed + 0.5, "the pillar sank to the lake's bed: its foot at {p}, the bed at {bed}, the water at {level}, the lawn was at {lawn}");
    assert_ne!(world.footing(tree), Some(Footing::Rooted), "the lake opened under the tree and uprooted it");
    laws_hold(&mut world);
}

/// I2 (I0's `placing_a_hill_currently_buries_a_bench`): a landform that would bury a bench is
/// refused, by name, and the bench keeps its seats. A hill laid clear of it is not; undone, it is
/// not redone over a tiny who has come to stand there, until she leaves.
#[test]
fn a_hill_that_would_bury_a_bench_is_refused() {
    let mut save = garden_save();
    save.rules.set_area(plateau_engine::rules::AreaPolicy::owned([0, 0], "local"));
    let mut world = open(save);
    let mut body = person(&mut world);
    let id = place(&mut world, &mut body, "elements/modules/bench.wasm", LAWN, 0.0);
    // The middle plank, measured against the ground alone to exclude the bench itself.
    let plank = |world: &World| world.find(id).unwrap().transform().local_to_world_point([0.0, 0.435, 0.0]).map(f64::from);
    let before = plank(&world);
    assert!(!body::inside_solid(&mut world.region, before, TINY).unwrap());
    let hash = world.hash();
    let hill = |at: [f32; 3]| Action::Place { module: "elements/modules/hill.wasm".into(), pos: at, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(7), params: Vec::new() };
    let said = match act(&mut world, &mut body, hill(LAWN)) {
        Outcome::Denied(why) => why,
        other => panic!("the hill was laid over the bench: {other:?}"),
    };
    assert!(said.contains("would bury Garden Bench"), "{said}");
    assert_eq!(world.hash(), hash, "nothing changed");
    let after = plank(&world);
    assert!(!body::inside_solid(&mut world.region, after, TINY).unwrap());
    assert!(world.seat_place(id, 0).is_some());

    // Laid where the bench is not, then undone; not laid again over a tiny who came there since.
    let away = [LAWN[0], 0.0, LAWN[2] - 12.0];
    let laid = done(act(&mut world, &mut body, hill(away))).added[0];
    done(act(&mut world, &mut body, Action::Undo));
    assert!(world.find(laid).is_none());
    let mut tiny = Body::of_size(TINY);
    tiny.feet = [away[0] as f64, world.ground_height(away[0], away[2]).unwrap() as f64, away[2] as f64];
    done(world.apply_settled(Actor { id: "tiny", body: &mut tiny }, Action::Join));
    let said = match act(&mut world, &mut body, Action::Redo) {
        Outcome::Denied(why) => why,
        other => panic!("the hill was redone over the tiny: {other:?}"),
    };
    assert!(said.contains("would bury tiny"), "{said}");
    assert!(world.find(laid).is_none());
    done(world.apply_settled(Actor { id: "tiny", body: &mut tiny }, Action::Depart));
    done(act(&mut world, &mut body, Action::Redo));
    assert!(world.find(laid).is_some());
    laws_hold(&mut world);
}

/// I2 (I0's `removing_a_lake_currently_restores_ground_around_a_tiny`): a lake is not taken away,
/// nor its laying undone, while the ground it held back would close round a tiny swimming in it.
/// Once she has left, it is.
#[test]
fn a_lake_is_not_taken_away_from_round_a_tiny_in_it() {
    let mut world = open(garden_save());
    let mut owner = person(&mut world);
    let lake = world.lake_at("elements/modules/lake.wasm", 42.0, 44.0, [6.0, 4.0], 1.6).unwrap();
    let id = done(act(&mut world, &mut owner, lake)).added[0];
    let bed = world.ground_height(42.0, 44.0).unwrap();
    let mut tiny = Body::of_size(TINY);
    tiny.feet = [42.0, bed as f64 + 0.1, 44.0];
    done(world.apply_settled(Actor { id: "tiny", body: &mut tiny }, Action::Join));
    let eye = world.body_of("tiny").unwrap().eye();
    assert!(!body::inside_solid(&mut world.combined(), eye, TINY).unwrap());
    let hash = world.hash();
    for action in [Action::Remove { id }, Action::Undo] {
        let said = match act(&mut world, &mut owner, action) {
            Outcome::Denied(why) => why,
            other => panic!("the lake went from round the tiny: {other:?}"),
        };
        assert!(said.contains("would bury tiny"), "{said}");
        assert_eq!(world.hash(), hash, "nothing changed");
    }
    let eye = world.body_of("tiny").unwrap().eye();
    assert!(!body::inside_solid(&mut world.combined(), eye, TINY).unwrap());
    assert!(world.find(id).is_some());

    done(world.apply_settled(Actor { id: "tiny", body: &mut tiny }, Action::Depart));
    done(act(&mut world, &mut owner, Action::Remove { id }));
    assert!(world.find(id).is_none());
}

/// I2 (I0's `a_notched_tree_currently_falls_into_a_neighbours_plot`): a notch that would tip a
/// trunk into a neighbour's plot is refused as the directed cut is, and leaves the world as it was.
/// The same notch from the other side tips it away from the plot; with the neighbour's leave, the
/// first one is made.
#[test]
fn a_notch_that_would_tip_a_tree_into_a_neighbours_plot_is_refused() {
    use plateau_engine::rules::{AreaPolicy, RolePolicy};
    let setup = || {
        let mut save = garden_save();
        save.rules.set_area(AreaPolicy::owned([0, 0], "local").with_role("builder", RolePolicy::builder(), &["neighbour"]));
        let mut world = open(save);
        let mut body = person(&mut world);
        let tree = place(&mut world, &mut body, TREE, LAWN, 0.0);
        let mut neighbour = Body::standing(&mut world.combined(), [44.5, 5.0, 50.0], PERSON).unwrap();
        let stake = plateau_engine::live::stake_at(&neighbour, None);
        done(world.apply_settled(Actor { id: "neighbour", body: &mut neighbour }, stake));
        (world, body, tree, neighbour)
    };
    let (mut world, mut body, tree, _) = setup();
    let cut = Action::Cut { id: tree, hit: [38.0, 1.0, 50.0], dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) };
    assert!(matches!(act(&mut world, &mut body, cut), Outcome::Denied(why) if why.contains("neighbour")));

    let hash = world.hash();
    let (west, east) = trunk_at(&mut world, 1.0, LAWN[2]);
    let to = east - 0.8 * (east - west);
    let from_east = Edit::carve(Shape::Box { half: [0.5, 0.06, 0.6], round: 0.0 }, [to + 0.5, 1.0, LAWN[2]], 0.01, None, PERSON);
    let refused = act(&mut world, &mut body, Action::Sculpt { edit: from_east, hit: [east, 1.0, LAWN[2]], tool: Tool::Saw, target: SculptTarget::Terrain { aimed: Some(tree) } });
    match &refused {
        Outcome::Denied(why) => assert!(why.contains("would fall into another's plot") && why.contains("neighbour"), "{why}"),
        other => panic!("the trunk fell into the plot: {other:?}"),
    }
    assert_eq!(world.hash(), hash, "the world is as it was");
    assert!(world.find(tree).is_some_and(|pl| pl.local_edits.is_empty() && pl.clips.is_empty()), "the tree stands whole");
    assert!(!world.unsettled());
    laws_hold(&mut world);

    // From the west, it tips west, away from the plot.
    let to = west + 0.8 * (east - west);
    let from_west = Edit::carve(Shape::Box { half: [0.5, 0.06, 0.6], round: 0.0 }, [to - 0.5, 1.0, LAWN[2]], 0.01, None, PERSON);
    let s = carve(&mut world, &mut body, tree, from_west, [west, 1.0, LAWN[2]]);
    assert_eq!(s.fell.len(), 1, "{s:?}");
    let top = world.find(s.fell[0]).unwrap().transform().local_to_world_point([0.0, 3.5, 0.0]);
    assert!(top[0] < LAWN[0], "the crown lies west: {top:?}");
    let stake = world.stake_of("neighbour").unwrap();
    assert!(!stake.contains(top));
    laws_hold(&mut world);

    // Given leave, the notch from the east is made and the trunk lies in the plot.
    let (mut world, mut body, tree, mut neighbour) = setup();
    done(world.apply_settled(Actor { id: "neighbour", body: &mut neighbour }, Action::Welcome { who: "local".into(), may: true }));
    let s = notch(&mut world, &mut body, tree, 0.8);
    assert_eq!(s.fell, vec![s.added[1]]);
    let stake = world.stake_of("neighbour").unwrap();
    let at = world.find(s.added[1]).unwrap().transform().local_to_world_point([0.0, 3.5, 0.0]);
    assert!(stake.contains(at), "trunk at {at:?}, plot {stake:?}");
    laws_hold(&mut world);
}

/// I0 control for I3. Check what wood survives beneath each original seat against
/// what the piece offers, and what the engine charges for carrying and buoyancy.
#[test]
fn the_same_bench_parted_by_a_saw_and_by_a_mask() {
    use plateau_engine::physics::{WorldMode, effective_displacement_m3};

    for mask in [false, true] {
        let mut save = garden_save();
        save.mode = WorldMode::World;
        save.rules.economy = true;
        let mut world = open(save);
        let mut body = person(&mut world);
        let bench = place(&mut world, &mut body, "elements/modules/bench.wasm", LAWN, 0.0);
        done(act(&mut world, &mut body, Action::Lock { id: bench, locked: true }));
        let tf = world.find(bench).unwrap().transform();
        let seats = world.runtime.affordances_of(bench).unwrap().seats.clone();
        assert_eq!(seats.len(), 2);

        // Mass (kg), effective displacement (m³), offered seats, surviving seat anchors.
        // Sample the clipped solid with this piece's edits, excluding all neighbours.
        let measure = |world: &World, id| {
            assert_eq!(world.owner_of(id), Some("local"));
            assert!(world.is_locked(id));
            assert!(world.runtime.parts_of(id).is_none());
            let offers = world.runtime.affordances_of(id).unwrap();
            assert!(offers.controls.is_empty());
            let pl = world.find(id).unwrap();
            let sdf = MeshSdf::from_solid_scene(world.runtime.local_scene_of(id).unwrap()).unwrap();
            let anchors = [0, 1].map(|i| {
                let [x, y, z] = seats[i].at;
                let p = [x, y - 0.025, z];
                let wood = sdf.sample(p, 2.0).unwrap();
                pl.local_edits.iter().fold(wood, |a, e| e.apply(p, a)).distance < 0.0
            });
            let phys = world.physics_of(id).unwrap();
            // As the bench stood, however the piece came to lie: a hull is told by how it lies.
            let displacement = effective_displacement_m3(&phys, tf.rot, pl.scale);
            (phys.world_mass_kg, displacement, offers.seats.len(), anchors)
        };
        let whole = measure(&world, bench);
        assert_eq!(whole, (33.358013, 0.055596724, 2, [true, true]));
        assert!(world.inventory("local").is_empty());
        if mask {
            // Leave a short middle section between two trenches. The rest then
            // breaks again, separating the back from the two ends of the seat.
            for x in [-0.22, 0.22] {
                let centre = tf.local_to_world_point([x, 0.435, 0.0]);
                let edit = Edit::carve(Shape::Box { half: [0.05, 0.09, 0.26], round: 0.0 }, centre, 0.0, None, PERSON);
                done(act(&mut world, &mut body, Action::Sculpt { edit, hit: centre, tool: Tool::Saw, target: SculptTarget::Element(bench) }));
            }
            assert_eq!(world.placed.len(), 3);
            assert_eq!(world.graph.parent_of(3), Some((bench, Data::Split)));
            for id in [4, 5] {
                assert!(matches!(world.graph.parent_of(id), Some((2, Data::Cut(_)))));
            }
            // I3: each mask-parted and cut descendant carries only its surviving wood's
            // mass, displacement, and seats (no double-counting, no phantom seats). (Counted plank by
            // plank since group 9: of points 5 mm apart, 4.07, 20.80 and 6.09 kg.)
            let m3 = measure(&world, 3);
            let m4 = measure(&world, 4);
            let m5 = measure(&world, 5);
            assert_eq!(m3, (4.3692455, 0.0072820797, 0, [false, false]));
            assert_eq!(m4, (20.255388, 0.03375898, 2, [true, true]));
            assert_eq!(m5, (6.531893, 0.010886489, 0, [false, false]));
            assert!(m3.0 + m4.0 + m5.0 < whole.0, "total surviving mass must stay below whole");
            assert!(m3.1 + m4.1 + m5.1 < whole.1, "total surviving displacement must stay below whole");
            assert_eq!(world.inventory("local").get(Material::Wood), 1.3478402);
            assert_eq!(world.inventory_mass_kg("local"), 1.3478402);
        } else {
            let hit = tf.local_to_world_point([0.0, 0.435, 0.0]);
            let cut = Action::Cut { id: bench, hit, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) };
            let pieces = done(act(&mut world, &mut body, cut)).added;
            assert_eq!(pieces.len(), 2);
            assert_eq!(measure(&world, pieces[0]), (16.679022, 0.027798366, 1, [true, false]));
            assert_eq!(measure(&world, pieces[1]), (16.67902, 0.02779837, 1, [false, true]));
            assert!(world.inventory("local").is_empty());
        }
        laws_hold(&mut world);
    }
}


/// Only the falling crown reaches the protected ground. The stroke itself
/// finishes inside the builder's area. No later Settle can escape the check.
#[test]
fn a_falling_crown_respects_rule_book_plots_and_claimed_tiles() {
    use plateau_engine::rules::{AreaPolicy, Plot, RolePolicy};
    for tile in [false, true] {
        let mut save = garden_save();
        let pos = if tile {
            save.tiles = [0, 1].map(|x| SavedTile { at: [x, 0], module: "areas/modules/ground.wasm".into(), seed: 7 }).into();
            save.edits.push(Edit::add(Shape::Box { half: [9.0, 4.0, 6.0], round: 0.0 }, [64.0, 1.0, 32.0], 0.0, Material::Soil, PERSON));
            save.rules.set_area(AreaPolicy::owned([0, 0], "local"));
            save.rules.set_area(AreaPolicy::owned([1, 0], "bea"));
            [60.5, 5.0, 32.0]
        } else {
            save.rules.set_plot(Plot {
                id: 1, name: "tiny-reserve".into(), owners: vec!["bea".into()],
                lo: [41.5, -1.0, 48.0], hi: [44.0, 3.0, 52.0], roles: Default::default(), visitor_policy: None,
            });
            LAWN
        };
        let mut w = open(save);
        let mut body = person(&mut w);
        body.feet = [pos[0] as f64 - 2.0, pos[1] as f64, pos[2] as f64];
        let tree = place(&mut w, &mut body, TREE, pos, 0.0);
        let cut = Action::Cut {
            id: tree, hit: [pos[0], pos[1] + 0.9, pos[2]], dir: [1.0, 0.0, 0.0],
            tool: Tool::Saw, material: Some(Material::Wood),
        };
        let before = w.hash();
        let out = w.apply(Actor { id: "local", body: &mut body }, cut.clone());
        assert!(matches!(&out, Outcome::Denied(s) if s.contains(if tile { "area (1, 0)" } else { "tiny-reserve" })), "{tile}: {out:?}");
        assert!(!w.unsettled());
        assert_eq!(w.hash(), before);
        let restricted = w.rules.clone();
        if tile {
            w.rules.set_area(AreaPolicy::owned([1, 0], "bea").with_role("builders", RolePolicy::builder(), &["local"]));
        } else {
            // No boundary at all on the original fall. Its path still
            // matters if the reserve is created after undo.
            w.rules.plots.clear();
        }
        let s = done(act(&mut w, &mut body, cut));
        assert!(!s.fell.is_empty());
        laws_hold(&mut w);
        let landed = w.to_save();
        done(act(&mut w, &mut body, Action::Undo));
        let permitted = std::mem::replace(&mut w.rules, restricted);
        let before = w.hash();
        w.take_changes();
        let out = act(&mut w, &mut body, Action::Redo);
        assert!(matches!(&out, Outcome::Denied(s) if s.contains(if tile { "area (1, 0)" } else { "tiny-reserve" })), "{tile}: {out:?}");
        assert_eq!(w.hash(), before);
        assert!(w.take_changes().is_empty());
        w.rules = permitted;
        done(act(&mut w, &mut body, Action::Redo));
        assert_eq!(w.to_save(), landed);
        laws_hold(&mut w);
    }
}

#[test]
fn an_unreadable_ground_sample_does_not_authorise_burial() {
    let mut save = garden_save();
    save.rules.set_area(plateau_engine::rules::AreaPolicy::owned([0, 0], "local"));
    let mut w = open(save);
    let mut body = person(&mut w);
    done(act(&mut w, &mut body, Action::Join));
    // Inject a viewer size the WASM sampler must reject. No broken module
    // or change to the sandbox limits is needed to exercise the error path.
    let mut visitor = Body::of_size(plateau_engine::SMALLEST / 2.0);
    visitor.feet = LAWN.map(f64::from);
    done(w.apply_settled(Actor { id: "visitor", body: &mut visitor }, Action::Join));
    let before = w.hash();
    let out = act(&mut w, &mut body, Action::Place {
        module: "elements/modules/hill.wasm".into(), pos: LAWN, yaw: 0.0, rot: None, scale: 1.0,
        fitted: false, opening: None, seed: Some(7), params: vec![],
    });
    assert!(matches!(&out, Outcome::Denied(s) if s.contains("cannot check burial")), "{out:?}");
    assert_eq!(w.hash(), before);
    assert!(!body::inside_solid(&mut w.region, [38.0, 0.5, 50.0], PERSON).unwrap());
}
