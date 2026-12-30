//! I2. The same three placements grow, collide, save and replay at either size.
use plateau_engine::body::{Body, look};
use plateau_engine::edit::{SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, Actor, LayerChange, World, lives::Refusal};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::water::{WaterBasin, WaterBody};
use plateau_engine::{Limits, Material};
use std::path::Path;

const OAK: &str = "elements/modules/growing-oak.wasm";
const Y: f32 = 0.07;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn garden() -> WorldSave {
    let mut save = WorldSave::new("Garden", 1, vec![]);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 1 });
    let center = [20.0, Y, 24.0];
    save.water.push(WaterBody {
        id: 1, level: Y + 0.03, seed_point: center,
        basins: vec![WaterBasin { center, shape: Shape::Box { half: [0.2, 0.2, 0.2], round: 0.0 }, pad: 0.0 }],
        author: None,
    });
    save
}

fn open(save: WorldSave, size: f32) -> World {
    World::open(save, None, root(), Limits::default(), ModuleCheck::Strict, size).unwrap().0
}

fn apply(w: &mut World, action: Action) {
    let mut body = Body::of_size(1.7);
    body.feet = [20.0, 0.0, 26.0];
    let out = w.apply_settled(Actor { id: "ann", body: &mut body }, action);
    assert!(out.is_done(), "{out:?}");
}

fn plant(x: f32, params: Vec<f32>) -> Action {
    Action::Place {
        module: OAK.into(), pos: [x, Y, 24.0], yaw: 0.0, rot: None, scale: 1.0,
        fitted: false, opening: None, seed: Some(1), params,
    }
}

fn advance(w: &mut World, ticks: u32, group: u32) {
    for tick in (0..ticks).step_by(group as usize) {
        apply(w, Action::Advance { ticks: group.min(ticks - tick) });
    }
}

fn stage(w: &mut World, revision: u16) {
    let r = w.life(1).unwrap();
    assert_eq!(r.refusal, None, "{r:?}");
    assert_eq!(r.value.form, revision + 1);
    assert_eq!(r.value.state, plateau_sdk::life::counter(1, [0, 250, 3000][revision as usize]));
    assert_eq!(w.find(1).unwrap().params, [revision as f32]);
    let height = w.physics_of(1).unwrap().local_hi[1];
    let drawn = w.runtime.drawn_scene_of(1).unwrap();
    assert_eq!(drawn, w.runtime.local_scene_of(1).unwrap());
    assert!((height - [0.089, 0.25, 3.0][revision as usize]).abs() < 0.003);
    for size in [0.017, 1.7] {
        w.sync_viewer_size(size);
        let body = Body::standing(&mut w.combined(), [20.0, 4.0, 24.0], size).unwrap();
        assert_eq!(body.on, Some(Material::Wood));
        assert!((body.feet[1] as f32 - Y - height).abs() < 0.005, "{body:?} at {height}");
        for y in [0.06, 0.18, 1.0, 3.12] {
            let from = [20.0, Y + y, 24.4];
            let dir = [0.0, 0.0, -1.0];
            let hit = w.scene.raycast_placed_surface_material(from, dir, 0.6).filter(|h| h.3 == Material::Wood);
            let reach = look(&mut w.combined(), from.map(f64::from), dir, size, 0.6).unwrap();
            assert_eq!(hit.is_some(), y < height, "{size} at {y}");
            assert_eq!(reach.is_some(), hit.is_some(), "{size} at {y}");
            if let Some((id, distance, _, material)) = hit {
                assert_eq!((id, material), (1, Material::Wood));
                assert!((from[2] - reach.unwrap()[2] as f32 - distance).abs() < 0.004);
            }
        }
    }
}

#[test]
fn wet_and_dry_acorns_and_a_static_control_survive_restart() {
    let mut w = open(garden(), 1.7);
    apply(&mut w, plant(20.0, vec![]));
    apply(&mut w, plant(23.0, vec![]));
    apply(&mut w, plant(26.0, vec![2.0]));
    stage(&mut w, 0);
    let dry = w.runtime.drawn_scene_of(2).unwrap().clone();
    let mature = w.runtime.drawn_scene_of(3).unwrap().clone();
    let original = w.life(3).unwrap().clone();
    let mass = w.physics_of(1).unwrap().world_mass_kg;
    w.take_changes();
    advance(&mut w, 60, 4);
    stage(&mut w, 1);
    let shoot = w.physics_of(1).unwrap().world_mass_kg;
    assert!(shoot > mass);
    assert!(matches!(w.take_changes().layers.as_slice(), [LayerChange::Spawn { owner: 1, .. }]));
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("growing-oak-60.plateau");
    w.save(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), include_str!("corpus/smart/growing-oak-60.plateau"));
    let mut cold = open(WorldSave::load(&path).unwrap(), 0.017);
    stage(&mut cold, 1);
    advance(&mut cold, 60, 1);
    advance(&mut w, 60, 4);
    for world in [&mut w, &mut cold] {
        stage(world, 2);
        assert!(world.physics_of(1).unwrap().world_mass_kg > shoot);
        assert_eq!(world.life(1).unwrap().value.wake_at, None);
        assert_eq!(world.life(2).unwrap().value.wake_at, Some(180));
        assert_eq!(world.life(2).unwrap().value.form, 1);
        assert_eq!(world.life(3), Some(&original));
        assert_eq!(world.runtime.drawn_scene_of(1), Some(&mature));
        assert_eq!(world.runtime.drawn_scene_of(2), Some(&dry));
        assert_eq!(world.runtime.drawn_scene_of(3), Some(&mature));
    }
    // (A save says besides where those in the world stood.)
    let stood = cold.to_save().stood;
    assert_eq!(cold.to_save().to_text(), WorldSave { stood, ..w.to_save() }.to_text());
}

#[test]
fn a_tiny_off_the_probe_blocks_the_trunk_then_leaves() {
    let mut w = open(garden(), 1.7);
    apply(&mut w, plant(20.0, vec![]));
    advance(&mut w, 119, 4);
    stage(&mut w, 1);
    let old = w.runtime.drawn_scene_of(1).unwrap().clone();
    let mut tiny = Body::of_size(0.017);
    tiny.feet = [20.1, 0.2, 24.0];
    w.players.insert("bea".into(), tiny);
    w.take_changes();
    advance(&mut w, 1, 1);
    let r = w.life(1).unwrap();
    assert_eq!(r.refusal, Some(Refusal::Failed));
    assert_eq!((r.value.last, r.value.wake_at), (60, Some(180)));
    assert_eq!(w.runtime.drawn_scene_of(1), Some(&old));
    assert!(w.take_changes().layers.is_empty());
    assert_eq!(w.scene.raycast_placed_owner([20.0, 1.0, 24.4], [0.0, 0.0, -1.0], 0.6), None);
    w.players.remove("bea");
    advance(&mut w, 60, 4);
    stage(&mut w, 2);
    apply(&mut w, Action::Undo);
    apply(&mut w, Action::Redo);
    stage(&mut w, 2);
}

#[test]
fn an_off_axis_obstacle_or_a_neighbours_plot_stops_the_same_revision() {
    use plateau_engine::edit::Edit;
    use plateau_engine::rules::Plot;

    let mut blocked = garden();
    blocked.edits.push(Edit::add(Shape::Sphere { radius: 0.04 }, [20.1, 0.45, 24.0], 0.0, Material::Stone, 1.7));
    let mut w = open(blocked, 1.7);
    apply(&mut w, plant(20.0, vec![]));
    advance(&mut w, 120, 4);
    let r = w.life(1).unwrap();
    assert_eq!((r.value.form, r.value.last, r.refusal), (2, 60, Some(Refusal::Failed)));
    for solid in [true, false] {
        let mut w = open(garden(), 1.7);
        apply(&mut w, plant(20.0, vec![]));
        if solid {
            apply(&mut w, plant(20.15, vec![]));
            apply(&mut w, Action::Lock { id: 2, locked: true });
        } else {
            w.rules.set_plot(Plot {
                id: 1, name: "reserve".into(), lo: [20.4, 1.0, 23.8], hi: [20.6, 2.0, 24.2],
                owners: vec!["bea".into()], roles: Default::default(), visitor_policy: None,
            });
        }
        advance(&mut w, 120, 4);
        let r = w.life(1).unwrap();
        assert_eq!((r.value.form, r.value.last, r.refusal), (2, 60, Some(Refusal::Failed)));
        assert_eq!(w.find(1).unwrap().params, [1.0]);
        assert_eq!(w.physics_of(1).unwrap().local_hi[1], 0.25);
    }
}

/// The hand test, G30: a box about the whole oak, root to crown, was asked, so no one could stand
/// anywhere under it.
#[test]
fn who_stands_under_the_crown_but_not_in_its_wood_does_not_stop_the_oak() {
    // Off the trunk's middle, which is 0.17 m thick, one 1.2 m tall and so 0.18 m thick. (The lowest
    // boughs are at the heads of the taller, up to a metre out.)
    for (size, off, grows) in [(1.2, 0.6, true), (1.2, 0.3, false), (0.017, 0.25, true), (0.017, 0.12, false)] {
        for way in [[1.0f64, 0.0], [0.8, 0.6], [0.0, -1.0]] {
            let mut w = open(garden(), 1.7);
            apply(&mut w, plant(20.0, vec![]));
            // Another tree so low does not either, nor is it kept from growing itself later.
            apply(&mut w, plant(19.5, vec![]));
            advance(&mut w, 119, 4);
            let mut body = Body::of_size(size);
            body.feet = [20.0 + off * way[0], Y as f64, 24.0 + off * way[1]];
            w.players.insert("bea".into(), body);
            let read = w.reading(1, None).unwrap();
            assert_eq!(read.then.is_some_and(|t| t.is_ok()), grows, "{size} m tall, {off} m off along {way:?}");
        }
    }
}

#[test]
fn the_solo_clock_replays_the_walkers_pose_before_growth_even_on_a_cold_open() {
    use plateau_engine::live::{ActionLog, replay};
    let start = || WorldSave::from_text(include_str!("corpus/smart/growing-oak-60.plateau")).unwrap();
    let mut w = open(start(), 0.017);
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("growing-oak.jsonl");
    w.set_log(Some(ActionLog::create(&path).unwrap()));
    let mut tiny = Body::of_size(0.017);
    tiny.feet = [20.1, 0.2, 24.0];
    for form in [2, 3] {
        let ps = plateau_engine::PlayerState { feet: tiny.feet.map(|p| p as f32), size: tiny.size, ..Default::default() };
        for _ in 0..15 {
            w.tick(4.0 / 60.0, Actor { id: "ann", body: &mut tiny }, &ps, 0, 0);
        }
        assert_eq!(w.life(1).unwrap().value.form, form);
        tiny.feet[0] = 22.0;
    }
    w.set_log(None);
    let mut again = open(start(), 1.7);
    let lines = ActionLog::read(&path).unwrap();
    replay(&mut again, &lines[..15]).unwrap();
    assert_eq!(again.life(1).unwrap().refusal, Some(Refusal::Failed));
    replay(&mut again, &lines[15..]).unwrap();
    stage(&mut again, 2);
    assert_eq!(again.to_save(), w.to_save());
    assert!(again.players.is_empty());
}

#[test]
fn rollback_and_late_join_restore_the_whole_layer_once() {
    use plateau_engine::session::{Replica, Session};
    let mut w = open(garden(), 1.7);
    apply(&mut w, plant(20.0, vec![]));
    advance(&mut w, 119, 4);
    let before = w.state();
    advance(&mut w, 1, 1);
    stage(&mut w, 2);
    let expected = w.to_save();
    w.restore(&before).unwrap();
    stage(&mut w, 1);
    let mut session = Session::new(w);
    let joining = session.join("ann").unwrap();
    let mut replica = Replica::join("ann", &joining, root(), Limits::default()).unwrap();
    session.tick(1).unwrap();
    let lines = session.since(joining.seq).unwrap();
    replica.receive(&lines).unwrap();
    replica.receive(&lines).unwrap();
    assert_eq!(session.world().hash(), replica.world.hash());
    stage(&mut replica.world, 2);
    assert_eq!(replica.world.life(1), expected.lives.get(1));
    let mut late = session.world().checkpoint().unwrap().open(root(), Limits::default()).unwrap();
    stage(&mut late, 2);
    assert_eq!(late.hash(), session.world().hash());
}

#[test]
fn invalid_or_inconsistent_body_revisions_are_refused() {
    let mut w = open(garden(), 1.7);
    let mut body = Body::of_size(1.7);
    for revision in [-1.0, 0.5, 3.0] {
        let out = w.apply(Actor { id: "ann", body: &mut body }, plant(20.0, vec![revision]));
        assert!(!out.is_done());
        assert!(w.placed.is_empty() && w.runtime.is_empty());
    }
    let mut save = WorldSave::from_text(include_str!("corpus/smart/growing-oak-60.plateau")).unwrap();
    save.elements[0].params[0] = 2.0;
    let err = World::open(save, None, root(), Limits::default(), ModuleCheck::Strict, 1.7).err().unwrap();
    assert!(err.to_string().contains("body revision disagrees with form"));
}

/// Carve `edit` into the oak as Ann, the size of `body`.
fn carve_oak(w: &mut World, edit: plateau_engine::edit::Edit, mut body: Body) {
    use plateau_engine::live::SculptTarget;
    use plateau_engine::physics::Tool;
    let hit = edit.center;
    let out = w.apply_settled(Actor { id: "ann", body: &mut body }, Action::Sculpt { edit, hit, tool: Tool::Saw, target: SculptTarget::Element(1) });
    assert!(out.is_done(), "{out:?}");
    // Back where `apply` keeps her, out of the crown's way.
    let mut ann = Body::of_size(1.7);
    ann.feet = [20.0, 0.0, 26.0];
    w.players.insert("ann".into(), ann);
}

/// The first solid straight down from `y` over the old bough's tip, at either size.
fn below_tip(w: &mut World, size: f32) -> f64 {
    let from = [20.3125, (Y + 0.4) as f64, 24.0];
    look(&mut w.combined(), from, [0.0, -1.0, 0.0], size, 0.5).unwrap().unwrap()[1]
}

#[test]
fn a_notch_in_the_shoot_is_still_a_hollow_inside_the_grown_trunk() {
    use plateau_engine::edit::Edit;
    let mut w = open(WorldSave::from_text(include_str!("corpus/smart/growing-oak-60.plateau")).unwrap(), 0.017);
    let at = [20.015, Y + 0.18, 24.0];
    let mut tiny = Body::of_size(0.017);
    tiny.feet = [20.05, 0.24, 24.0];
    carve_oak(&mut w, Edit::carve(Shape::Sphere { radius: 0.006 }, at, 0.0, None, 0.017), tiny);
    let carved = w.find(1).unwrap().clone();
    assert!(carved.is_promoted() && !carved.local_edits.is_empty());
    let notch = look(&mut w.combined(), [20.05, at[1].into(), 24.0], [-1.0, 0.0, 0.0], 0.017, 0.1).unwrap().unwrap()[0];
    assert!(notch < 20.012, "{notch}");
    advance(&mut w, 60, 4);
    let mut cold = open(w.to_save(), 0.017);
    for world in [&mut w, &mut cold] {
        let r = world.life(1).unwrap();
        assert_eq!((r.refusal, r.value.form), (None, 3));
        let grown = world.find(1).unwrap();
        assert_eq!((&grown.params, &grown.local_edits, grown.promoted), (&vec![2.0], &carved.local_edits, carved.promoted));
        // The trunk grew around the shoot. The notch is a closed hollow in it:
        // air at its middle, wood a centimetre to either side, and from outside
        // a tiny meets the new bark.
        let middle = [at[0] - 0.003, at[1], at[2]];
        let points = [middle, [middle[0] - 0.01, middle[1], middle[2]], [middle[0] + 0.01, middle[1], middle[2]], [middle[0], middle[1] + 0.01, middle[2]]];
        let mut out = Vec::new();
        plateau_engine::Region::sample(&mut world.region, &points, 0.017, &mut out).unwrap();
        assert!(out[0].distance > 0.0, "{:?}", out[0]);
        assert!(out[1..].iter().all(|a| a.distance < 0.0 && a.material == Material::Wood), "{out:?}");
        assert!(look(&mut world.combined(), [20.4, middle[1].into(), 24.0], [-1.0, 0.0, 0.0], 0.017, 0.4).unwrap().unwrap()[0] > 20.15);
    }
}

#[test]
fn a_pruned_bough_stays_missing_when_the_sapling_grows_into_an_oak() {
    use plateau_engine::edit::Edit;
    let mut w = open(WorldSave::from_text(include_str!("corpus/smart/growing-oak-60.plateau")).unwrap(), 0.017);
    let tip = w.body_anchors(1).unwrap()[&7];
    assert_eq!(tip, [20.3125, Y + 0.1875, 24.0]);
    for size in [0.017, 1.7] {
        assert!((below_tip(&mut w, size) - f64::from(tip[1])).abs() < 0.002);
    }
    let mut ann = Body::of_size(1.7);
    ann.feet = [20.8, Y.into(), 24.0];
    carve_oak(&mut w, Edit::carve(Shape::Sphere { radius: 0.03 }, tip, 0.0, None, 1.7), ann);
    let pruned = w.find(1).unwrap().clone();
    assert!(pruned.is_promoted());
    // The tip is gone, and with it the seat it offered.
    assert!(!w.body_anchors(1).unwrap().contains_key(&7));
    for size in [0.017, 1.7] {
        assert!(below_tip(&mut w, size) < f64::from(Y) + 0.01);
    }
    let old_bounds = w.physics_of(1).unwrap();
    w.take_changes();
    advance(&mut w, 60, 4);
    let r = w.life(1).unwrap();
    assert_eq!((r.refusal, r.value.form), (None, 3));
    // Only the oak was made again: its one layer, and its solid where it was and is.
    let changes = w.take_changes();
    assert!(matches!(changes.layers.as_slice(), [LayerChange::Spawn { owner: 1, .. }]), "{:?}", changes.layers.len());
    let [(_, plateau_engine::live::Invalidation::Some { edits, bounds, water: None })] = changes.composed.as_slice() else {
        panic!("one targeted commit");
    };
    assert!(edits.is_empty());
    let tf = pruned.transform();
    assert_eq!(bounds.len(), 2);
    assert!(bounds.iter().all(|(t, _)| *t == tf));
    assert!(bounds[1].1.hi[1] > 3.0 && bounds[0].1.hi[1] < old_bounds.local_hi[1] + 0.01);
    let mut cold = open(w.to_save(), 1.7);
    for world in [&mut w, &mut cold] {
        let grown = world.find(1).unwrap();
        assert_eq!((&grown.params, &grown.local_edits), (&vec![2.0], &pruned.local_edits));
        assert_eq!(world.body_anchors(1).unwrap()[&7], [20.3125, Y + 1.125, 24.0]);
        for size in [0.017, 1.7] {
            assert!(below_tip(world, size) < f64::from(Y) + 0.01, "{size}");
            // The new wood stands, crown and all.
            let body = Body::standing(&mut world.combined(), [20.0, 4.0, 24.0], size).unwrap();
            assert_eq!(body.on, Some(Material::Wood));
            assert!((body.feet[1] as f32 - Y - 3.0).abs() < 0.01, "{body:?}");
        }
    }
    assert_eq!(cold.to_save().to_text(), w.to_save().to_text());
    // Undoing the cut after growth puts the old tip back on the grown oak.
    apply(&mut w, Action::Undo);
    assert!(!w.find(1).unwrap().is_promoted());
    assert_eq!(w.find(1).unwrap().params, [2.0]);
    assert!((below_tip(&mut w, 0.017) - f64::from(tip[1])).abs() < 0.002);
    apply(&mut w, Action::Redo);
    assert_eq!(w.find(1).unwrap().local_edits, pruned.local_edits);
    assert!(below_tip(&mut w, 0.017) < f64::from(Y) + 0.01);
}

fn platform(save: WorldSave, key: Option<f32>) -> World {
    platform_with(save, key, vec![])
}

fn platform_with(save: WorldSave, key: Option<f32>, params: Vec<f32>) -> World {
    use plateau_engine::graph::Node;
    let mut w = open(save, 1.7);
    apply(&mut w, plant(20.0, vec![1.0]));
    let pos = w.body_anchors(1).unwrap()[&7];
    assert_eq!(pos, [20.3125, Y + 0.1875, 24.0]);
    apply(&mut w, Action::Place {
        module: "elements/modules/branch-platform.wasm".into(), pos, yaw: 0.0, rot: None, scale: 1.0,
        fitted: false, opening: None, seed: Some(5), params,
    });
    assert_eq!(w.graph.supports_of(2), [Node::Element(1)]);
    if key == Some(7.0) {
        let tie = w.tie(&Node::Element(2), [20.33, 0.27, 24.0], &Node::Element(1), [20.0, 0.22, 24.0]).unwrap();
        apply(&mut w, tie);
    } else if let Some(value) = key {
        // Raw actions can carry arbitrary numbers. Growth must validate them.
        apply(&mut w, Action::Relate {
            kind: "branch-platform/mount".into(), from: Node::Element(2), to: Node::Element(1),
            values: vec![value], from_at: None, to_at: None,
        });
    }
    w.take_changes();
    w
}

fn on_tip(w: &mut World, height: f32) {
    use plateau_engine::graph::Node;
    let at = w.body_anchors(1).unwrap()[&7];
    assert_eq!(at, [20.3125, Y + height, 24.0]);
    let pl = w.find(2).unwrap();
    assert_eq!(pl.pos, at);
    let tf = pl.transform();
    assert_eq!(w.contacts_at(2, tf), [Node::Element(1)]);
    assert_eq!(w.graph.supports_of(2), [Node::Element(1)]);
    assert!(w.is_held_up(2));
    let eye = [at[0], at[1] + 0.05, at[2]];
    let (id, distance) = w.scene.raycast_placed_owner(eye, [0.0, -1.0, 0.0], 0.049).unwrap();
    assert_eq!(id, 2);
    assert!((distance - 0.036).abs() < 0.0001);
    let tiny = Body::standing(&mut w.combined(), eye.map(f64::from), 0.017).unwrap();
    assert_eq!(tiny.on, Some(Material::Wood));
    assert!((tiny.feet[1] as f32 - at[1] - 0.014).abs() < 0.001);
}

#[test]
fn the_deck_follows_its_anchor_across_a_restart() {
    let mut w = platform(garden(), Some(7.0));
    on_tip(&mut w, 0.1875);
    let old_deck = w.runtime.local_scene_of(2).unwrap().clone();
    let relations = w.to_save().relations;
    advance(&mut w, 59, 4);
    let mut cold = open(WorldSave::from_text(&w.to_save().to_text()).unwrap(), 0.017);
    let before = w.state();
    for world in [&mut w, &mut cold] {
        world.take_changes();
        advance(world, 1, 1);
        stage(world, 2);
        on_tip(world, 1.125);
        assert_eq!(world.runtime.local_scene_of(2), Some(&old_deck));
        assert_eq!(world.to_save().relations, relations);
        assert!(matches!(world.take_changes().layers.as_slice(), [
            LayerChange::Moved { owner: 2, .. }, LayerChange::Spawn { owner: 1, .. }
        ]));
        assert_eq!(world.scene.distance_to_solids_of(2, [20.3125, Y + 0.1875, 24.0], 0.05), None);
    }
    assert_eq!(w.to_save(), cold.to_save());
    on_tip(&mut open(w.to_save(), 1.7), 1.125);
    w.restore(&before).unwrap();
    on_tip(&mut w, 0.1875);
    use plateau_engine::session::{Replica, Session};
    let mut session = Session::new(w);
    let joined = session.join("ann").unwrap();
    let mut replica = Replica::join("ann", &joined, root(), Limits::default()).unwrap();
    session.tick(1).unwrap();
    let lines = session.since(joined.seq).unwrap();
    replica.receive(&lines).unwrap();
    replica.receive(&lines).unwrap();
    assert_eq!(replica.world.hash(), session.world().hash());
    on_tip(&mut replica.world, 1.125);
    let mut late = session.world().checkpoint().unwrap().open(root(), Limits::default()).unwrap();
    on_tip(&mut late, 1.125);
    assert_eq!(late.find(2), cold.find(2));
}

/// The window's `O` places by a rotation, the rest by a yaw, and a deck may be turned (`R`) first.
/// A lift turns nothing, so what is stored of the deck's orientation is kept to the bit.
#[test]
fn a_deck_set_down_at_any_turn_rises_as_it_lay() {
    use plateau_engine::compose::yaw_quat;
    use plateau_engine::graph::Node;
    let yaws = (0..24).map(|k| k as f32 * std::f32::consts::PI / 12.0);
    let turns = yaws.flat_map(|yaw| [(yaw, None), (0.0, Some(yaw_quat(yaw)))]);
    let mut left = Vec::new();
    for (yaw, rot) in turns {
        let mut w = open(garden(), 1.7);
        apply(&mut w, plant(20.0, vec![1.0]));
        let pos = w.body_anchors(1).unwrap()[&7];
        apply(&mut w, Action::Place {
            module: "elements/modules/branch-platform.wasm".into(), pos, yaw, rot, scale: 1.0,
            fitted: false, opening: None, seed: Some(5), params: vec![],
        });
        let tie = w.tie(&Node::Element(2), pos, &Node::Element(1), [20.0, 0.22, 24.0]).unwrap();
        apply(&mut w, tie);
        let lay = w.find(2).unwrap().transform();
        advance(&mut w, 60, 4);
        if w.find(1).unwrap().params != [2.0] {
            left.push((yaw, rot, w.life(1).unwrap().refusal));
            continue;
        }
        let deck = w.find(2).unwrap().transform();
        assert_eq!((deck.pos, deck.rot, deck.scale), ([pos[0], Y + 1.125, pos[2]], lay.rot, lay.scale), "{yaw} {rot:?}");
    }
    assert!(left.is_empty(), "{} not lifted: {left:#?}", left.len());
}

#[test]
fn a_stone_only_in_the_middle_of_the_lift_stalls_both_layers() {
    use plateau_engine::edit::Edit;
    let mut save = garden();
    // Beyond the trunk, below the new bough and above the old deck.
    save.edits.push(Edit::add(Shape::Sphere { radius: 0.012 }, [20.35, 0.68, 24.03], 0.0, Material::Stone, 1.7));
    let mut control = open(save.clone(), 1.7);
    apply(&mut control, plant(20.0, vec![1.0]));
    advance(&mut control, 60, 4);
    stage(&mut control, 2);
    let mut w = platform(save, Some(7.0));
    let old = w.to_save();
    advance(&mut w, 60, 4);
    let r = w.life(1).unwrap();
    assert_eq!((r.value.form, r.value.last, r.value.wake_at, r.refusal), (2, 0, Some(120), Some(Refusal::Failed)));
    assert_eq!(w.to_save().elements, old.elements);
    assert_eq!(w.to_save().relations, old.relations);
    assert!(w.take_changes().layers.is_empty());
    on_tip(&mut w, 0.1875);
    on_tip(&mut open(w.to_save(), 0.017), 0.1875);
}

#[test]
fn contact_alone_bad_keys_and_locks_never_authorize_a_lift() {
    for key in [None, Some(3.0), Some(7.5), Some(7.0)] {
        let mut w = platform(garden(), key);
        if key == Some(7.0) {
            apply(&mut w, Action::Lock { id: 2, locked: true });
        }
        advance(&mut w, 60, 4);
        assert_eq!(w.life(1).unwrap().refusal, Some(Refusal::Failed));
        on_tip(&mut w, 0.1875);
        if key == Some(7.0) {
            apply(&mut w, Action::Lock { id: 2, locked: false });
            advance(&mut w, 60, 4);
            stage(&mut w, 2);
            on_tip(&mut w, 1.125);
        }
    }
}

#[test]
fn redoing_the_platform_and_tie_restores_the_higher_contact() {
    let mut w = platform(garden(), Some(7.0));
    advance(&mut w, 60, 4);
    on_tip(&mut w, 1.125);
    let after = w.to_save();
    apply(&mut w, Action::Undo);
    apply(&mut w, Action::Undo);
    assert!(w.find(2).is_none());
    apply(&mut w, Action::Redo);
    apply(&mut w, Action::Redo);
    on_tip(&mut w, 1.125);
    assert_eq!(w.to_save(), after);
}

/// Carve `edit` into the deck (placement 2) as a tiny standing beside it.
fn carve_deck(w: &mut World, edit: plateau_engine::edit::Edit) {
    // Between the house and the rope.
    carve_deck_from(w, [0.02, 0.0], edit);
}

/// Carves the deck from where a tiny stands on it, `at` from its middle.
fn carve_deck_from(w: &mut World, at: [f32; 2], edit: plateau_engine::edit::Edit) {
    use plateau_engine::live::SculptTarget;
    use plateau_engine::physics::Tool;
    let [x, y, z] = w.find(2).unwrap().pos;
    let mut tiny = Body::standing(&mut w.combined(), [(x + at[0]).into(), f64::from(y) + 0.05, (z + at[1]).into()], 0.017).unwrap();
    assert_eq!(tiny.on, Some(Material::Wood));
    let hit = edit.center;
    let out = w.apply_settled(Actor { id: "ann", body: &mut tiny }, Action::Sculpt { edit, hit, tool: Tool::Saw, target: SculptTarget::Element(2) });
    assert!(out.is_done(), "{out:?}");
    stand_back(w);
}

/// Ann walks back to where `apply` keeps her, out of the crown's way: what
/// rested on her where she stood is shaken.
fn stand_back(w: &mut World) {
    let mut ann = Body::of_size(1.7);
    ann.feet = [20.0, 0.0, 26.0];
    w.apply_settled(Actor { id: "ann", body: &mut ann }, Action::Walk { velocity: [0.0; 3], on: Some(Material::Grass), gaze: Default::default() });
}

/// The world's surface about a notch at `at`, seen by `size`: air in its
/// middle, wood of the deck on both sides along X.
fn notch_at(w: &mut World, at: [f32; 3], size: f32) {
    let points = [at, [at[0] - 0.005, at[1] - 0.004, at[2]], [at[0] + 0.005, at[1] - 0.004, at[2]]];
    let mut out = Vec::new();
    plateau_engine::Region::sample(&mut w.region, &points, size, &mut out).unwrap();
    assert!(out[0].distance > 0.0, "{size}: {out:?}");
    assert!(out[1..].iter().all(|a| a.distance < 0.0), "{size}: {out:?}");
}

#[test]
fn a_carved_platform_rises_with_its_notch_at_either_size() {
    use plateau_engine::edit::Edit;
    let mut w = platform(garden(), Some(7.0));
    let [x, y, z] = w.find(2).unwrap().pos;
    // A tiny's 2 mm notch in the deck's top, well east of its seat.
    let notch = [x + 0.045, y + 0.014, z];
    carve_deck(&mut w, Edit::carve(Shape::Sphere { radius: 0.002 }, notch, 0.0, None, 0.017));
    let carved = w.find(2).unwrap().clone();
    assert!(carved.is_promoted() && carved.local_edits.len() == 1);
    assert!(w.is_held_up(2));
    assert_eq!(w.reading(1, None).unwrap().then, Some(Ok("mature oak".into())));
    let relations = w.to_save().relations;
    advance(&mut w, 59, 4);
    let state = w.state();
    let mut cold = open(WorldSave::from_text(&w.to_save().to_text()).unwrap(), 0.017);
    let lift = 1.125 - 0.1875;
    let risen = [notch[0], notch[1] + lift, notch[2]];
    for world in [&mut w, &mut cold] {
        advance(world, 1, 1);
        stage(world, 2);
        let deck = world.find(2).unwrap();
        assert_eq!(deck.pos, world.body_anchors(1).unwrap()[&7]);
        assert_eq!((&deck.local_edits, deck.promoted), (&carved.local_edits, carved.promoted));
        assert_eq!(world.to_save().relations, relations);
        assert!(world.is_held_up(2));
        for size in [0.017, 1.7] {
            notch_at(world, risen, size);
        }
        // Where the notch was is open air: nothing of the deck stayed behind.
        let mut out = Vec::new();
        plateau_engine::Region::sample(&mut world.region, &[[notch[0] + 0.005, notch[1] - 0.004, notch[2]]], 0.017, &mut out).unwrap();
        assert!(out[0].distance > 0.0, "{out:?}");
        // A tiny stands on the raised deck beside the notch.
        let tiny = Body::standing(&mut world.combined(), [f64::from(x) + 0.02, f64::from(risen[1]) + 0.05, z.into()], 0.017).unwrap();
        assert_eq!(tiny.on, Some(Material::Wood));
        assert!((tiny.feet[1] as f32 - risen[1]).abs() < 0.001, "{tiny:?}");
    }
    assert_eq!(w.to_save(), cold.to_save());
    // The lift is clock work: undoing the notch afterwards takes it from the raised deck.
    apply(&mut w, Action::Undo);
    assert!(w.find(2).unwrap().local_edits.is_empty());
    assert_eq!(w.find(2).unwrap().pos, w.body_anchors(1).unwrap()[&7]);
    apply(&mut w, Action::Redo);
    notch_at(&mut w, risen, 0.017);
    w.restore(&state).unwrap();
    use plateau_engine::session::{Replica, Session};
    let mut session = Session::new(w);
    let joined = session.join("ann").unwrap();
    let mut replica = Replica::join("ann", &joined, root(), Limits::default()).unwrap();
    session.tick(1).unwrap();
    let lines = session.since(joined.seq).unwrap();
    replica.receive(&lines).unwrap();
    replica.receive(&lines).unwrap();
    assert_eq!(replica.world.hash(), session.world().hash());
    let mut late = session.world().checkpoint().unwrap().open(root(), Limits::default()).unwrap();
    for world in [&mut replica.world, &mut late] {
        assert_eq!(world.find(2), cold.find(2));
        notch_at(world, risen, 0.017);
    }
}

#[test]
fn a_deck_carved_at_its_seat_or_by_the_terrain_waits() {
    use plateau_engine::edit::Edit;
    use plateau_engine::live::SculptTarget;
    use plateau_engine::physics::Tool;
    let waits = |w: &mut World, why: &str| {
        assert_eq!(w.reading(1, None).unwrap().then, Some(Err(why.into())));
        let old = w.to_save();
        w.take_changes();
        advance(w, 60, 4);
        assert!(w.take_changes().layers.is_empty());
        let cold = open(w.to_save(), 0.017);
        for world in [&*w, &cold] {
            assert_eq!(world.life(1).unwrap().refusal, Some(Refusal::Failed));
            assert_eq!(world.to_save().elements, old.elements);
            assert_eq!(world.to_save().relations, old.relations);
            assert!(world.is_held_up(2));
        }
    };
    // A notch under the deck's west end takes the wood it sat on at the anchor.
    let mut w = platform(garden(), Some(7.0));
    let seat = w.find(2).unwrap().pos;
    carve_deck(&mut w, Edit::carve(Shape::Sphere { radius: 0.002 }, [seat[0] + 0.001, seat[1], seat[2]], 0.0, None, 0.017));
    waits(&mut w, "Branch platform does not sit where it is mounted");

    // A stroke on the terrain carves the deck where it stands. It is the
    // terrain's: it would stay behind when the deck rose.
    let mut w = platform(garden(), Some(7.0));
    let [x, y, z] = w.find(2).unwrap().pos;
    let at = [x + 0.05, y + 0.014, z];
    let edit = Edit::carve(Shape::Sphere { radius: 0.003 }, at, 0.0, None, 0.017);
    let mut tiny = Body::of_size(0.017);
    tiny.feet = [x as f64 + 0.07, y.into(), z.into()];
    let out = w.apply_settled(Actor { id: "ann", body: &mut tiny }, Action::Sculpt { edit, hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: Some(2) } });
    assert!(out.is_done(), "{out:?}");
    stand_back(&mut w);
    assert!(w.find(2).unwrap().is_promoted() && w.find(2).unwrap().local_edits.is_empty());
    waits(&mut w, "the ground was dug into where Branch platform on it is, or would go");

    // A deck carved by itself, then a terrain carve in the air where it goes.
    let mut w = platform(garden(), Some(7.0));
    carve_deck(&mut w, Edit::carve(Shape::Sphere { radius: 0.002 }, [x + 0.045, y + 0.014, z], 0.0, None, 0.017));
    let above = [x + 0.03, y + 0.5, z];
    apply(&mut w, Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.05 }, above, 0.0, None, 1.7), hit: above, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } });
    waits(&mut w, "the ground was dug into where Branch platform on it is, or would go");
}

#[test]
fn the_far_end_of_a_plank_sweeps_a_reserve_outside_the_entire_oak() {
    use plateau_engine::rules::Plot;
    let reserve = Plot {
        id: 1, name: "reserve".into(), lo: [20.30, 0.65, 25.0], hi: [20.32, 0.70, 25.03],
        owners: vec!["bea".into()], roles: Default::default(), visitor_policy: None,
    };
    for (span, protected) in [(0.0, true), (1.0, false), (1.0, true)] {
        let mut w = platform_with(garden(), Some(7.0), vec![span]);
        assert_eq!(w.graph.declared_of(&plateau_engine::graph::Node::Element(2)).count(), 1);
        if protected {
            w.rules.set_plot(reserve.clone());
        }
        advance(&mut w, 60, 4);
        if protected && span > 0.0 {
            assert_eq!(w.life(1).unwrap().refusal, Some(Refusal::Failed));
            assert!(w.take_changes().layers.is_empty());
            on_tip(&mut w, 0.1875);
        } else {
            stage(&mut w, 2);
            on_tip(&mut w, 1.125);
        }
    }
}

const ROPE: f32 = 0.195;

/// The sapling, its tied deck, a rope hooked over the deck's east end and a
/// house on its west half: placements 1 to 4, all Ann's unless `house_by`.
fn assembly(save: WorldSave, house_by: &str) -> World {
    let mut w = platform(save, Some(7.0));
    let deck = w.find(2).unwrap().pos;
    let top = deck[1] + 0.014;
    for (module, pos, params, by) in [
        ("hanging-rope", [deck[0] + 0.059, top - ROPE, deck[2]], vec![ROPE], "ann"),
        ("tiny-house", [deck[0] - 0.03, top, deck[2]], vec![], house_by),
    ] {
        let mut body = Body::of_size(1.7);
        body.feet = [20.0, 0.0, 26.0];
        let out = w.apply_settled(Actor { id: by, body: &mut body }, Action::Place {
            module: format!("elements/modules/{module}.wasm"), pos, yaw: 0.0, rot: None, scale: 1.0,
            fitted: false, opening: None, seed: Some(3), params,
        });
        assert!(out.is_done(), "{module}: {out:?}");
    }
    use plateau_engine::graph::Node;
    for id in [3, 4] {
        assert_eq!(w.graph.supports_of(id), [Node::Element(2)], "{id}");
        assert!(w.is_held_up(id));
    }
    w.take_changes();
    w
}

/// Where each of the deck, rope and house is, and the rope's hold.
fn places(w: &World) -> Vec<[f32; 3]> {
    let mut at: Vec<[f32; 3]> = (2..=4).map(|id| w.find(id).unwrap().pos).collect();
    let holds = w.scene.holds_near([20.36, 0.0, 23.99], [20.38, 2.0, 24.01]);
    let [rope] = holds.as_slice() else { panic!("{holds:?}") };
    at.extend([rope.low, rope.high]);
    at
}

fn climb(w: &mut World, size: f32, from: [f64; 3], forward: f32, seconds: f32) -> Body {
    use plateau_engine::body::Intent;
    let mut body = Body::standing(&mut w.combined(), from, size).unwrap();
    body.yaw = std::f32::consts::FRAC_PI_2;
    for _ in 0..(seconds * 60.0) as usize {
        body.step(&mut w.combined(), Intent { forward, ..Intent::default() }, 1.0 / 60.0).unwrap();
    }
    body
}

#[test]
fn a_tiny_climbs_the_rope_onto_the_deck_and_a_person_finds_no_hold() {
    let mut w = assembly(garden(), "ann");
    let deck = w.find(2).unwrap().pos;
    let top = deck[1] + 0.014;
    let tiny = climb(&mut w, 0.017, [20.379, 0.2, 24.0], 1.0, 25.0);
    assert_eq!(tiny.on, Some(Material::Wood), "{tiny:?}");
    assert!((tiny.feet[1] as f32 - top).abs() < 0.002, "{tiny:?} on a deck at {top}");
    // Walked on west across the deck until the house's east wall stopped it.
    assert!(((tiny.feet[0] as f32) - (deck[0] - 0.01 + tiny.radius())).abs() < 0.0005, "{tiny:?}");
    // Without the rope's hold the same tiny stays on the ground.
    let mut bare = assembly(garden(), "ann");
    apply(&mut bare, Action::Remove { id: 3 });
    let stuck = climb(&mut bare, 0.017, [20.379, 0.2, 24.0], 1.0, 25.0);
    assert!((stuck.feet[1] as f32) < Y + 0.01, "{stuck:?}");
    // The rope is not made for a person.
    let person = Body::standing(&mut w.combined(), [20.39, 0.5, 24.0], 1.7).unwrap();
    assert!(!person.holding(&mut w.combined()).unwrap());
    let mut low = Body::of_size(0.017);
    low.feet = [20.376, (top - 0.1).into(), 24.0];
    assert!(low.holding(&mut w.combined()).unwrap());
}

/// The hand test, G32: whoever walked at the rope a millimetre or two to its side slid past it.
#[test]
fn a_tiny_who_walks_towards_the_rope_a_little_beside_it_is_drawn_to_it_and_climbs() {
    use plateau_engine::body::Intent;
    let mut w = assembly(garden(), "ann");
    let deck = w.find(2).unwrap().pos;
    let rope = [deck[0] + 0.059, deck[2]];
    let mut failed = Vec::new();
    // From the open side: under the deck they climb and stop beneath it.
    for k in -2..=2 {
        let a = k as f32 * std::f32::consts::FRAC_PI_4 * 0.9;
        for beside in [0.0f32, 0.001, 0.002, 0.004, 0.008, -0.002, -0.008] {
            let (out, across) = ([a.cos(), a.sin()], [-a.sin(), a.cos()]);
            let from = [0, 1].map(|i| rope[i] + 0.05 * out[i] + beside * across[i]);
            let mut tiny = Body::standing(&mut w.combined(), [from[0].into(), 0.2, from[1].into()], 0.017).unwrap();
            // Straight on, never turned.
            tiny.yaw = out[0].atan2(out[1]);
            let mut high = 0.0f32;
            for _ in 0..1500 {
                high = high.max(tiny.feet[1] as f32);
                tiny.step(&mut w.combined(), Intent { forward: 1.0, ..Intent::default() }, 1.0 / 60.0).unwrap();
            }
            // From the side they may walk on past the deck once they are up.
            if high < deck[1] {
                failed.push(format!("from {:.0} degrees, {:.0} mm beside it: up to {high}, the deck at {}", a.to_degrees(), 1000.0 * beside, deck[1]));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

#[test]
fn letting_go_halfway_up_the_rope_slides_down_at_walking_pace() {
    use plateau_engine::body::Intent;
    let mut w = assembly(garden(), "ann");
    let mut tiny = Body::of_size(0.017);
    tiny.feet = [20.376, 0.2, 24.0];
    let mut fastest = 0.0f32;
    for _ in 0..600 {
        tiny.step(&mut w.combined(), Intent::default(), 1.0 / 60.0).unwrap();
        fastest = fastest.max(-tiny.velocity[1]);
    }
    assert!(fastest <= tiny.walk_speed() + 1e-6, "{fastest}");
    assert!(fastest > 0.5 * tiny.walk_speed(), "{fastest}");
    assert!(tiny.on.is_some() && (tiny.feet[1] as f32) < Y + 0.01, "{tiny:?}");
}

#[test]
fn the_deck_rope_and_house_rise_together_across_a_restart() {
    let mut w = assembly(garden(), "ann");
    let before = places(&w);
    let relations = w.to_save().relations;
    advance(&mut w, 59, 4);
    let mut cold = open(WorldSave::from_text(&w.to_save().to_text()).unwrap(), 0.017);
    let state = w.state();
    let lift = 1.125 - 0.1875;
    for world in [&mut w, &mut cold] {
        world.take_changes();
        advance(world, 1, 1);
        stage(world, 2);
        on_tip(world, 1.125);
        let after = places(world);
        for (a, b) in before.iter().zip(&after) {
            assert_eq!((a[0], a[2]), (b[0], b[2]));
            assert!((b[1] - a[1] - lift).abs() < 1e-5, "{a:?} to {b:?}");
        }
        assert_eq!(world.to_save().relations, relations);
        assert!(matches!(world.take_changes().layers.as_slice(), [
            LayerChange::Moved { owner: 2, .. }, LayerChange::Moved { owner: 3, .. }, LayerChange::Moved { owner: 4, .. },
            LayerChange::Spawn { owner: 1, .. }
        ]));
        for id in [3, 4] {
            assert!(world.is_held_up(id));
        }
    }
    assert_eq!(w.to_save(), cold.to_save());
    let lifted = places(&w);
    assert_eq!(places(&open(w.to_save(), 1.7)), lifted);
    // The clock is not undone, but the house put back goes where the deck now is.
    apply(&mut w, Action::Undo);
    assert!(w.find(4).is_none());
    apply(&mut w, Action::Redo);
    assert_eq!(places(&w), lifted);
    assert!(w.is_held_up(4));
    w.restore(&state).unwrap();
    assert_eq!(places(&w), before);
    use plateau_engine::session::{Replica, Session};
    let mut session = Session::new(w);
    let joined = session.join("ann").unwrap();
    let mut replica = Replica::join("ann", &joined, root(), Limits::default()).unwrap();
    session.tick(1).unwrap();
    replica.receive(&session.since(joined.seq).unwrap()).unwrap();
    assert_eq!(replica.world.hash(), session.world().hash());
    assert_eq!(places(&replica.world), lifted);
    let late = session.world().checkpoint().unwrap().open(root(), Limits::default()).unwrap();
    assert_eq!(places(&late), lifted);
}

#[test]
fn a_carved_house_rises_on_the_deck_with_its_window() {
    use plateau_engine::edit::Edit;
    use plateau_engine::live::SculptTarget;
    use plateau_engine::physics::Tool;
    let mut w = assembly(garden(), "ann");
    let house = w.find(4).unwrap().pos;
    let before = places(&w);
    // A tiny cuts a window through the house's east wall from the deck.
    let window = [house[0] + 0.02, house[1] + 0.012, house[2]];
    let mut tiny = Body::standing(&mut w.combined(), [f64::from(house[0]) + 0.045, f64::from(house[1]) + 0.02, house[2].into()], 0.017).unwrap();
    assert_eq!(tiny.on, Some(Material::Wood));
    let edit = Edit::carve(Shape::Sphere { radius: 0.003 }, window, 0.0, None, 0.017);
    let out = w.apply_settled(Actor { id: "ann", body: &mut tiny }, Action::Sculpt { edit, hit: window, tool: Tool::Saw, target: SculptTarget::Element(4) });
    assert!(out.is_done(), "{out:?}");
    // Standing on the deck, she holds none of it up: only her being in the way stops growth.
    assert!(w.graph.supports_of(4).iter().all(|n| !matches!(n, plateau_engine::graph::Node::Player(_))));
    assert_eq!(w.reading(1, None).unwrap().then, Some(Err("someone stands where it will grow".into())));
    let mut person = Body::of_size(1.7);
    person.feet = [20.0, 0.0, 26.0];
    w.apply_settled(Actor { id: "ann", body: &mut person }, Action::Walk { velocity: [0.0; 3], on: Some(Material::Grass), gaze: Default::default() });
    let carved = w.find(4).unwrap().clone();
    assert!(carved.is_promoted() && carved.local_edits.len() == 1);
    assert_eq!(w.reading(1, None).unwrap().then, Some(Ok("mature oak".into())));
    advance(&mut w, 60, 4);
    stage(&mut w, 2);
    on_tip(&mut w, 1.125);
    let lift = 1.125 - 0.1875;
    for (a, b) in before.iter().zip(&places(&w)) {
        assert!((b[1] - a[1] - lift).abs() < 1e-5, "{a:?} to {b:?}");
    }
    assert_eq!(w.find(4).unwrap().local_edits, carved.local_edits);
    assert!(w.is_held_up(4));
    let risen = [window[0], window[1] + lift, window[2]];
    let mut cold = open(w.to_save(), 0.017);
    for world in [&mut w, &mut cold] {
        let mut out = Vec::new();
        plateau_engine::Region::sample(&mut world.region, &[risen, window], 0.017, &mut out).unwrap();
        assert!(out.iter().all(|a| a.distance > 0.0), "{out:?}");
    }
}

fn stalled(w: &mut World, old: &WorldSave) {
    let r = w.life(1).unwrap();
    assert_eq!((r.value.form, r.refusal), (2, Some(Refusal::Failed)), "{r:?}");
    assert_eq!(w.to_save().elements, old.elements);
    assert_eq!(w.to_save().relations, old.relations);
    assert!(w.take_changes().layers.is_empty());
    on_tip(w, 0.1875);
}

#[test]
fn a_stone_in_the_ropes_way_or_a_tiny_on_it_stalls_the_whole_assembly() {
    use plateau_engine::edit::Edit;
    // Under the deck's new place, east of its end: only the rope sweeps it.
    let mut save = garden();
    save.edits.push(Edit::add(Shape::Sphere { radius: 0.0025 }, [20.373, 0.6, 24.0], 0.0, Material::Stone, 1.7));
    let mut w = assembly(save.clone(), "ann");
    let old = w.to_save();
    advance(&mut w, 60, 4);
    stalled(&mut w, &old);
    // Without the rope the same stone leaves room for the deck and house.
    let mut w = assembly(save, "ann");
    apply(&mut w, Action::Remove { id: 3 });
    advance(&mut w, 60, 4);
    stage(&mut w, 2);
    on_tip(&mut w, 1.125);

    let mut w = assembly(garden(), "ann");
    let old = w.to_save();
    let mut tiny = Body::of_size(0.017);
    tiny.feet = [20.376, 0.15, 24.0];
    assert!(tiny.holding(&mut w.combined()).unwrap());
    w.players.insert("bea".into(), tiny);
    advance(&mut w, 60, 4);
    stalled(&mut w, &old);
    w.players.remove("bea");
    advance(&mut w, 60, 4);
    stage(&mut w, 2);
    on_tip(&mut w, 1.125);
}

#[test]
fn another_owners_house_on_the_deck_stalls_growth_until_it_is_taken_away() {
    let mut w = assembly(garden(), "bea");
    assert_eq!(w.owner_of(4), Some("bea"));
    let old = w.to_save();
    advance(&mut w, 60, 4);
    stalled(&mut w, &old);
    let mut body = Body::of_size(1.7);
    body.feet = [20.0, 0.0, 26.0];
    assert!(w.apply_settled(Actor { id: "bea", body: &mut body }, Action::Remove { id: 4 }).is_done());
    advance(&mut w, 60, 4);
    stage(&mut w, 2);
    on_tip(&mut w, 1.125);
    let rope = old.elements.iter().find(|e| e.id == 3).unwrap().pos[1];
    assert!((w.find(3).unwrap().pos[1] - rope - 0.9375).abs() < 1e-5);
}

#[test]
fn the_trunk_offers_the_tiny_a_hold_that_rises_with_its_fork() {
    let mut w = open(garden(), 1.7);
    apply(&mut w, plant(20.0, vec![]));
    assert!(w.scene.holds_near([19.0, 0.0, 23.0], [21.0, 4.0, 25.0]).is_empty());
    advance(&mut w, 60, 4);
    let trunk = |w: &World| {
        let holds = w.scene.holds_near([19.0, 0.0, 23.0], [21.0, 4.0, 25.0]);
        let [hold] = holds.as_slice() else { panic!("{holds:?}") };
        // The trunk's ends are no place to mount a deck: inside wood where
        // the root and bough overlap it. Only the tip is offered.
        assert_eq!(w.body_anchors(1).unwrap().keys().copied().collect::<Vec<_>>(), [7]);
        *hold
    };
    let sapling = trunk(&w);
    assert_eq!(sapling.low, [20.0, Y - 0.2, 24.0]);
    assert!((sapling.high[1] - Y - 0.1515).abs() < 1e-6);
    let tiny = climb(&mut w, 0.017, [20.03, 0.3, 24.0], 1.0, 6.0);
    assert!((tiny.feet[1] as f32) > Y + 0.1, "{tiny:?}");
    assert!(!Body::standing(&mut w.combined(), [20.2, 0.5, 24.0], 1.7).unwrap().holding(&mut w.combined()).unwrap());
    let state = w.state();
    advance(&mut w, 60, 4);
    stage(&mut w, 2);
    let oak = trunk(&w);
    assert_eq!(oak.low, sapling.low);
    assert!((oak.high[1] - Y - 1.008).abs() < 1e-6);
    assert_eq!(trunk(&open(w.to_save(), 0.017)), oak);
    w.restore(&state).unwrap();
    assert_eq!(trunk(&w), sapling);
}

/// The hand test, G31: the grown trunk began 5.5 cm over the planting point, and a tiny on the ground
/// met only the acorn's knob under it.
#[test]
fn a_tiny_on_the_ground_climbs_the_grown_trunk_from_any_side_and_on_a_slope() {
    use plateau_engine::body::Intent;
    use plateau_engine::edit::Edit;
    // On the lawn, and on the side of a mound where it falls by a half.
    let slope = 0.5f32.atan();
    let mound = Edit::add(Shape::Sphere { radius: 3.0 }, [20.0 - 3.0 * slope.sin(), Y + 0.3 - 3.0 * slope.cos(), 24.0], 0.0, Material::Soil, 1.7);
    for (up, edits) in [(0.0, vec![]), (0.3, vec![mound])] {
        let mut save = garden();
        save.edits = edits;
        save.water[0].level += up;
        save.water[0].seed_point[1] += up;
        save.water[0].basins[0].center[1] += up;
        // Wet at its foot alone: a tiny floats, and would not get past the edge of a puddle that stands up.
        save.water[0].basins[0].shape = Shape::Sphere { radius: 0.02 };
        let mut w = open(save, 1.7);
        apply(&mut w, Action::Place {
            module: OAK.into(), pos: [20.0, Y + up, 24.0], yaw: 0.0, rot: None, scale: 1.0,
            fitted: false, opening: None, seed: Some(1), params: vec![],
        });
        for revision in [1, 2] {
            advance(&mut w, 60, 4);
            let read = w.reading(1, None).unwrap();
            assert_eq!(w.life(1).unwrap().value.form, revision + 1, "{up} m up: {read:?}");
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                let off = [0.09, 0.24][usize::from(revision) - 1];
                let from = [20.0 + off * a.cos(), 24.0 + off * a.sin()];
                let over = Y + up + 0.06 - if up > 0.0 { 0.5 * off * a.cos() } else { 0.0 };
                let mut tiny = Body::standing(&mut w.combined(), [from[0].into(), over.into(), from[1].into()], 0.017).unwrap();
                let began = tiny.feet[1] as f32;
                // Towards its middle: forward is (-sin, -cos) of the yaw.
                tiny.yaw = a.cos().atan2(a.sin());
                for _ in 0..1080 {
                    tiny.step(&mut w.combined(), Intent { forward: 1.0, ..Intent::default() }, 1.0 / 60.0).unwrap();
                }
                assert!(tiny.feet[1] as f32 > began.max(Y + up) + 0.06, "{up} m up, stage {revision}, from side {k}, {began}: {tiny:?}");
            }
        }
    }
}

/// So of everything that grows and is kept here, whoever made it.
#[test]
fn whatever_grows_stands_in_the_ground_at_every_stage() {
    let modules = std::fs::read_dir(root().join("elements/modules")).unwrap().map(|e| e.unwrap().path());
    let made = std::fs::read_dir(root().join("made/elements")).unwrap().map(|e| e.unwrap().path().join("element.wasm"));
    let mut growing = 0;
    for path in modules.chain(made).filter(|p| p.extension().is_some_and(|x| x == "wasm")) {
        let el = plateau_engine::compose::CompiledElement::load(path.display().to_string(), &std::fs::read(&path).unwrap(), Limits::default()).unwrap();
        growing += usize::from(el.grows());
        for seed in [1, 2, 77] {
            if let Err(why) = plateau_engine::laws::foot_in_the_ground(&el, seed, &[]).unwrap() {
                panic!("{}, seed {seed}: {why}", path.display());
            }
        }
    }
    assert!(growing >= 3, "only {growing} grow");
}

/// Into the solid ground, but not into what was dug under it.
#[test]
fn an_oak_does_not_grow_into_a_tunnel_under_it() {
    use plateau_engine::edit::Edit;
    for (deep, grows) in [(0.13, false), (0.6, true)] {
        let mut w = open(garden(), 1.7);
        apply(&mut w, plant(20.0, vec![]));
        advance(&mut w, 119, 4);
        stage(&mut w, 1);
        // Beside the acorn's root, which goes 20 cm down: a tiny's tunnel, 6 cm wide.
        let tunnel = Edit::carve(Shape::Box { half: [0.6, 0.03, 0.03], round: 0.0 }, [20.0, Y - deep, 24.09], 0.0, None, 0.017);
        apply(&mut w, Action::Sculpt { edit: tunnel, hit: tunnel.center, tool: plateau_engine::physics::Tool::All, target: plateau_engine::live::SculptTarget::Terrain { aimed: None } });
        let read = w.reading(1, None).unwrap().then.unwrap();
        assert_eq!(read.is_ok(), grows, "{deep} m deep: {read:?}");
        if let Err(why) = read {
            assert!(format!("{why:#}").contains("there is a hollow in the ground where it will grow"), "{why:#}");
        }
    }
}

#[test]
fn a_house_taken_away_before_the_lift_comes_back_on_the_raised_deck() {
    use plateau_engine::graph::Node;
    let lift = 1.125 - 0.1875;
    // Its placement undone, or the house removed, then the oak grows and the
    // house is put back: on the deck where it now is, not in the air below.
    for removed in [false, true] {
        let mut w = assembly(garden(), "ann");
        let house = w.find(4).unwrap().pos;
        apply(&mut w, if removed { Action::Remove { id: 4 } } else { Action::Undo });
        assert!(w.find(4).is_none());
        advance(&mut w, 60, 4);
        stage(&mut w, 2);
        apply(&mut w, if removed { Action::Undo } else { Action::Redo });
        let pl = w.find(4).unwrap().clone();
        assert_eq!((pl.pos[0], pl.pos[2]), (house[0], house[2]));
        assert!((pl.pos[1] - house[1] - lift).abs() < 1e-5, "removed {removed}: {:?} from {house:?}", pl.pos);
        assert_eq!(w.graph.supports_of(4), [Node::Element(2)]);
        assert!(w.contacts_at(4, pl.transform()).contains(&Node::Element(2)));
        // Undone again and redone, it stays on the raised deck.
        apply(&mut w, Action::Undo);
        apply(&mut w, Action::Redo);
        assert_eq!(w.find(4).unwrap().pos, pl.pos);
    }
}

#[test]
fn the_rope_lends_no_grip_to_a_stone_wall_beside_it() {
    use plateau_engine::edit::Edit;
    // A stone wall west of the rope's south side, clear of the rope.
    let mut save = garden();
    save.edits.push(Edit::add(Shape::Box { half: [0.004, 0.08, 0.012], round: 0.0 }, [20.362, 0.12, 24.018], 0.0, Material::Stone, 1.7));
    let mut w = assembly(save, "ann");
    let from = [20.374, 0.2, 24.012];
    let start = Body::standing(&mut w.combined(), from, 0.017).unwrap();
    assert!(start.holding(&mut w.combined()).unwrap());
    // Pressed west into the stone with the rope at its side: no climb.
    let tiny = climb(&mut w, 0.017, from, 1.0, 7.0);
    assert!((tiny.feet[1] as f32) < Y + 0.01, "{tiny:?}");
    assert!(tiny.holding(&mut w.combined()).unwrap(), "{tiny:?}");
    assert!((tiny.feet[0] as f32) < 20.371, "{tiny:?} never reached the wall");
}

#[test]
fn a_cut_beside_the_deck_lets_it_rise_and_one_in_its_way_stalls_it() {
    use plateau_engine::edit::Edit;
    use plateau_engine::live::lives::Next;
    // Into the side of the bough's flat tip, below the deck: not in its way.
    // Then into the top, under the deck's edge, where it would leave.
    for (at, radius, rises) in [([0.2725, 0.178, 0.0], 0.004, true), ([0.3425, 0.1875, 0.02], 0.003, false)] {
        let mut w = platform(garden(), Some(7.0));
        let at = [20.0 + at[0], Y + at[1], 24.0 + at[2]];
        let mut tiny = Body::of_size(0.017);
        tiny.feet = [20.3825, (Y + 0.1875).into(), 24.0];
        carve_oak(&mut w, Edit::carve(Shape::Sphere { radius }, at, 0.0, None, 0.017), tiny);
        assert!(w.find(1).unwrap().is_promoted());
        assert!(w.is_held_up(2));
        let edits = w.find(1).unwrap().local_edits.clone();
        let reading = w.reading(1, None).unwrap();
        assert_eq!(reading.next, Next::Wake(60));
        if rises {
            assert_eq!(reading.then, Some(Ok("mature oak".into())));
            advance(&mut w, 60, 4);
            assert_eq!(w.life(1).unwrap().refusal, None);
            on_tip(&mut w, 1.125);
            assert_eq!(w.find(1).unwrap().local_edits, edits);
            on_tip(&mut open(w.to_save(), 0.017), 1.125);
        } else {
            assert_eq!(reading.then, Some(Err("it was dug into, or added to, where Branch platform would be lifted".into())));
            let old = w.to_save();
            advance(&mut w, 60, 4);
            assert_eq!(w.life(1).unwrap().refusal, Some(Refusal::Failed));
            assert_eq!(w.to_save().elements, old.elements);
            on_tip(&mut w, 0.1875);
            assert_eq!(w.reading(1, None).unwrap().next, Next::Retry(120));
        }
    }
}

#[test]
fn reading_a_tree_names_its_stage_water_next_wake_and_what_stops_it() {
    use plateau_engine::live::lives::{Next, Reading};
    let mut w = open(garden(), 1.7);
    apply(&mut w, plant(20.0, vec![]));
    apply(&mut w, plant(23.0, vec![]));
    apply(&mut w, plant(26.0, vec![2.0]));
    let before = w.to_save().to_text();
    let read = |stage: &str, since, updated, wet: Option<bool>, next, then: Option<Result<&str, &str>>| Reading {
        stage: stage.into(), born: 0, since, updated, probes: wet.map_or(vec![], |wet| vec![(false, Some(wet)), (true, Some(false))]), next,
        then: then.map(|t| t.map(str::to_owned).map_err(str::to_owned)), thirsts: wet == Some(false),
    };
    assert_eq!(w.reading(1, None), Some(read("acorn", 0, 0, Some(true), Next::Wake(60), Some(Ok("sapling")))));
    assert_eq!(w.reading(2, None), Some(read("acorn", 0, 0, Some(false), Next::Wake(60), Some(Ok("acorn")))));
    assert_eq!(w.reading(3, None), Some(read("mature oak", 0, 0, None, Next::Asleep, None)));
    assert_eq!(w.to_save().to_text(), before);
    advance(&mut w, 119, 4);
    assert_eq!(w.reading(1, None), Some(read("sapling", 60, 60, Some(true), Next::Wake(120), Some(Ok("mature oak")))));
    // The dry acorn has been an acorn since it was planted. Its wake at 60
    // left it one: an update, and not the start of its stage.
    assert_eq!(w.reading(2, None), Some(read("acorn", 0, 60, Some(false), Next::Wake(120), Some(Ok("acorn")))));
    // A tiny in the crown's way, off the author's probe: the engine's own check says so.
    let mut tiny = Body::of_size(0.017);
    tiny.feet = [20.1, 0.2, 24.0];
    w.players.insert("bea".into(), tiny);
    let blocked = Some(Err("bea stands where it will grow"));
    assert_eq!(w.reading(1, None), Some(read("sapling", 60, 60, Some(true), Next::Wake(120), blocked)));
    advance(&mut w, 1, 1);
    assert_eq!(w.reading(1, None), Some(read("sapling", 60, 60, Some(true), Next::Retry(180), blocked)));
    w.players.remove("bea");
    assert_eq!(w.reading(1, None), Some(read("sapling", 60, 60, Some(true), Next::Retry(180), Some(Ok("mature oak")))));
    assert_eq!(open(w.to_save(), 0.017).reading(1, None), w.reading(1, None).clone());
}

/// When its life began and when its stage began, as `w.life(id)` keeps them.
fn began(w: &World, id: u32) -> (u64, u64) {
    let r = w.life(id).unwrap();
    (r.born, r.since)
}

#[test]
fn each_stage_keeps_when_it_began_and_the_oak_its_age() {
    let mut w = open(garden(), 1.7);
    advance(&mut w, 10, 1);
    apply(&mut w, plant(20.0, vec![]));
    apply(&mut w, plant(23.0, vec![]));
    apply(&mut w, plant(26.0, vec![2.0]));
    assert_eq!([1, 2, 3].map(|id| began(&w, id)), [(10, 10); 3]);
    // Grouped and single ticks agree, and a dry wake keeps its stage's start.
    let mut fast = open(w.to_save(), 1.7);
    advance(&mut w, 60, 1);
    advance(&mut fast, 60, 4);
    assert_eq!(fast.to_save(), w.to_save());
    assert_eq!(w.life(2).unwrap().value.last, 70);
    assert_eq!([1, 2, 3].map(|id| began(&w, id)), [(10, 70), (10, 10), (10, 10)]);
    // A wake refused for a tiny in the crown's way is no new stage.
    let mut tiny = Body::of_size(0.017);
    tiny.feet = [20.1, 0.2, 24.0];
    w.players.insert("bea".into(), tiny);
    advance(&mut w, 60, 1);
    assert!(w.life(1).unwrap().refusal.is_some());
    assert_eq!(began(&w, 1), (10, 70));
    w.players.remove("bea");
    // Halfway through, a restart keeps both ticks.
    let mut cold = open(WorldSave::from_text(&w.to_save().to_text()).unwrap(), 0.017);
    for world in [&mut w, &mut cold] {
        advance(world, 60, 4);
        stage(world, 2);
        assert_eq!(began(world, 1), (10, 190));
        let r = world.reading(1, None).unwrap();
        assert_eq!((r.stage.as_str(), world.clock - r.born, r.since, r.updated), ("mature oak", 180, 190, 190));
    }
    assert_eq!(cold.to_save().to_text(), w.to_save().to_text());
    // A planting undone and redone keeps its age: the record comes back as it was.
    let kept = w.life(3).unwrap().clone();
    apply(&mut w, Action::Undo);
    assert!(w.life(3).is_none());
    advance(&mut w, 5, 1);
    apply(&mut w, Action::Redo);
    assert_eq!(began(&w, 3), (10, 10));
    assert_eq!(w.life(3).unwrap().value, kept.value);
}

#[test]
fn a_stage_that_begins_before_its_life_or_after_its_update_is_refused() {
    let text = include_str!("corpus/smart/growing-oak-60.plateau");
    for (from, to) in [(r#""born":0,"since":60"#, r#""born":61,"since":60"#), (r#""born":0,"since":60"#, r#""born":0,"since":61"#)] {
        assert!(text.contains(from));
        let save = WorldSave::from_text(&text.replacen(from, to, 1));
        assert!(save.err().unwrap().to_string().contains("invalid lifecycle record for #1"));
    }
}

#[test]
fn a_pruned_oak_grows_once_through_rollback_a_replica_and_a_late_join() {
    use plateau_engine::edit::Edit;
    use plateau_engine::session::{Replica, Session};
    let mut w = open(WorldSave::from_text(include_str!("corpus/smart/growing-oak-60.plateau")).unwrap(), 0.017);
    let mut ann = Body::of_size(1.7);
    ann.feet = [20.8, Y.into(), 24.0];
    carve_oak(&mut w, Edit::carve(Shape::Sphere { radius: 0.03 }, [20.3125, Y + 0.1875, 24.0], 0.0, None, 1.7), ann);
    advance(&mut w, 59, 4);
    let before = w.state();
    advance(&mut w, 1, 1);
    let expected = w.to_save();
    assert_eq!(expected.elements[0].params, [2.0]);
    w.restore(&before).unwrap();
    assert_eq!(w.find(1).unwrap().params, [1.0]);
    assert!(below_tip(&mut w, 0.017) < f64::from(Y) + 0.01);
    let mut session = Session::new(w);
    let joining = session.join("ann").unwrap();
    let mut replica = Replica::join("ann", &joining, root(), Limits::default()).unwrap();
    session.tick(1).unwrap();
    let lines = session.since(joining.seq).unwrap();
    replica.receive(&lines).unwrap();
    replica.receive(&lines).unwrap();
    assert_eq!(session.world().hash(), replica.world.hash());
    let mut late = session.world().checkpoint().unwrap().open(root(), Limits::default()).unwrap();
    assert_eq!(late.hash(), session.world().hash());
    for world in [&mut replica.world, &mut late] {
        assert_eq!(world.find(1), expected.elements.first());
        assert_eq!(world.life(1), expected.lives.get(1));
        assert!(below_tip(world, 0.017) < f64::from(Y) + 0.01);
        assert_eq!(world.body_anchors(1).unwrap()[&7], [20.3125, Y + 1.125, 24.0]);
    }
}

#[test]
fn a_terrain_carve_where_the_bough_will_grow_stalls_the_deck_instead_of_stranding_it() {
    use plateau_engine::edit::Edit;
    use plateau_engine::live::SculptTarget;
    use plateau_engine::physics::Tool;
    let mut w = platform(garden(), Some(7.0));
    // Carved beside the deck, so carves since then shape the oak.
    let mut tiny = Body::of_size(0.017);
    tiny.feet = [20.3825, (Y + 0.1875).into(), 24.0];
    carve_oak(&mut w, Edit::carve(Shape::Sphere { radius: 0.004 }, [20.2725, Y + 0.178, 24.0], 0.0, None, 0.017), tiny);
    // Then a stroke on the terrain, in the air where the new tip will be.
    // It never touches the sapling, but it cuts the bough that grows there.
    let seat = [20.3125, Y + 1.125, 24.0];
    let terrain = |edit| Action::Sculpt { edit, hit: seat, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } };
    apply(&mut w, terrain(Edit::add(Shape::Sphere { radius: 0.03 }, seat, 0.0, Material::Stone, 1.7)));
    apply(&mut w, terrain(Edit::carve(Shape::Sphere { radius: 0.12 }, seat, 0.0, None, 1.7)));
    assert_eq!(w.reading(1, None).unwrap().then, Some(Err("it was dug into where Branch platform is mounted".into())));
    let old = w.to_save();
    advance(&mut w, 60, 4);
    assert_eq!(w.life(1).unwrap().refusal, Some(Refusal::Failed));
    assert_eq!(w.to_save().elements, old.elements);
    on_tip(&mut w, 0.1875);
}

#[test]
fn a_terrain_stroke_that_prunes_the_sapling_lets_it_grow() {
    use plateau_engine::edit::Edit;
    use plateau_engine::live::SculptTarget;
    use plateau_engine::physics::Tool;
    let mut w = open(garden(), 1.7);
    apply(&mut w, plant(20.0, vec![1.0]));
    let tip = [20.3125, Y + 0.1875, 24.0];
    let edit = Edit::carve(Shape::Sphere { radius: 0.03 }, tip, 0.0, None, 1.7);
    apply(&mut w, Action::Sculpt { edit, hit: tip, tool: Tool::All, target: SculptTarget::Terrain { aimed: Some(1) } });
    let carved = |w: &World| w.to_save().relations.iter().any(|r| r.kind == plateau_engine::graph::Kind::CarvedInto);
    assert!(carved(&w) && w.find(1).unwrap().is_promoted());
    assert_eq!(w.reading(1, None).unwrap().then, Some(Ok("mature oak".into())));
    advance(&mut w, 60, 4);
    assert_eq!(w.life(1).unwrap().refusal, None);
    assert_eq!(w.find(1).unwrap().params, [2.0]);
    assert!(carved(&w));
    assert!(below_tip(&mut w, 0.017) < f64::from(Y) + 0.01);
    assert_eq!(w.body_anchors(1).unwrap()[&7], [20.3125, Y + 1.125, 24.0]);
}

#[test]
fn reading_counts_the_solo_window_s_body_as_the_scheduler_does() {
    use plateau_engine::live::lives::Next;
    let mut w = open(WorldSave::from_text(include_str!("corpus/smart/growing-oak-60.plateau")).unwrap(), 0.017);
    // A tiny in the crown's way on a cold solo open: no Join, never in `players`.
    let mut tiny = Body::of_size(0.017);
    tiny.feet = [20.1, 0.2, 24.0];
    let ps = plateau_engine::PlayerState { feet: tiny.feet.map(|p| p as f32), size: tiny.size, ..Default::default() };
    for _ in 0..14 {
        w.tick(4.0 / 60.0, Actor { id: "ann", body: &mut tiny }, &ps, 0, 0);
    }
    assert_eq!(w.clock, 116);
    assert!(w.players.is_empty());
    let before = w.hash();
    let reading = w.reading(1, Some(("ann", &tiny))).unwrap();
    assert_eq!((reading.next, reading.then), (Next::Wake(120), Some(Err("someone stands where it will grow".into()))));
    assert!(w.players.is_empty());
    assert_eq!(w.hash(), before);
    w.tick(4.0 / 60.0, Actor { id: "ann", body: &mut tiny }, &ps, 0, 0);
    assert_eq!(w.life(1).unwrap().refusal, Some(Refusal::Failed));
}

/// Carve `edit` into placement `id` as a tiny standing on the deck at `at` along X from its seat.
fn carve_from_deck(w: &mut World, id: u32, at: f32, edit: plateau_engine::edit::Edit) -> plateau_engine::live::Outcome {
    use plateau_engine::live::SculptTarget;
    use plateau_engine::physics::Tool;
    let [x, y, z] = w.find(2).unwrap().pos;
    let mut tiny = Body::standing(&mut w.combined(), [f64::from(x + at), f64::from(y) + 0.05, z.into()], 0.017).unwrap();
    assert_eq!(tiny.on, Some(Material::Wood));
    let hit = edit.center;
    let out = w.apply_settled(Actor { id: "ann", body: &mut tiny }, Action::Sculpt { edit, hit, tool: Tool::Saw, target: SculptTarget::Element(id) });
    stand_back(w);
    out
}

/// `at` is `lift` above `from`, but for the rounding of what turned with its deck.
fn raised_by(at: [f32; 3], from: [f32; 3], lift: f32) {
    assert_eq!((at[0], at[2]), (from[0], from[2]));
    assert!((at[1] - from[1] - lift).abs() < 1e-5, "{from:?} came to {at:?}");
}

#[test]
fn undoing_a_notch_that_tipped_the_rope_puts_it_back_on_the_raised_deck() {
    use plateau_engine::edit::Edit;
    use plateau_engine::graph::Node;
    // Hooked over the end of the deck's walk, 10 cm out to the side: where the notch lets it hang
    // plumb, its foot swings in under the walk, and not under the bough, which could not grow up
    // through it.
    let mut w = platform_with(garden(), Some(7.0), vec![0.1]);
    let [x, y, z] = w.find(2).unwrap().pos;
    let (end, long) = (z + 0.144, 0.15);
    apply(&mut w, Action::Place {
        module: "elements/modules/hanging-rope.wasm".into(), pos: [x, y + 0.014 - long, end + 0.004], yaw: -std::f32::consts::FRAC_PI_2, rot: None, scale: 1.0,
        fitted: false, opening: None, seed: Some(3), params: vec![long],
    });
    assert_eq!(w.graph.supports_of(3), [Node::Element(2)]);
    let rope = w.find(3).unwrap().clone();
    carve_deck_from(&mut w, [0.0, 0.11], Edit::carve(Shape::Sphere { radius: 0.003 }, [x, y + 0.014, end - 0.008], 0.0, None, 0.017));
    // The notch shook the deck: the rope settled again, tipped to hang plumb, still on it.
    let tipped = w.find(3).unwrap().clone();
    assert!(tipped.rot.is_some() && tipped.pos != rope.pos, "{tipped:?}");
    assert_eq!(w.graph.supports_of(3), [Node::Element(2)]);
    advance(&mut w, 60, 4);
    stage(&mut w, 2);
    let lift = 1.125 - 0.1875;
    assert!((w.find(3).unwrap().pos[1] - tipped.pos[1] - lift).abs() < 1e-5);
    // Undone, the notch takes the tip with it: the rope hangs as it did,
    // where the deck now is, and touches it.
    apply(&mut w, Action::Undo);
    assert!(w.find(2).unwrap().local_edits.is_empty());
    let back = w.find(3).unwrap().clone();
    assert_eq!((back.pos[0], back.pos[2], back.rot), (rope.pos[0], rope.pos[2], rope.rot));
    assert!((back.pos[1] - rope.pos[1] - lift).abs() < 1e-5, "{back:?}");
    assert_eq!(w.graph.supports_of(3), [Node::Element(2)]);
    assert!(w.contacts_at(3, back.transform()).contains(&Node::Element(2)));
    apply(&mut w, Action::Redo);
    raised_by(w.find(3).unwrap().pos, tipped.pos, lift);
}

#[test]
fn a_rope_whose_hook_is_carved_away_is_not_lifted() {
    use plateau_engine::edit::Edit;
    use plateau_engine::graph::Node;
    let hook = |w: &World| {
        let [x, y, z] = w.find(3).unwrap().pos;
        [x, y + ROPE + 0.002, z]
    };
    // One blended stroke reaches past its 2 mm sphere and through the hook:
    // asked about as it is made, the rope comes off the deck and falls.
    let mut w = assembly(garden(), "ann");
    let [x, y, z] = hook(&w);
    assert!(carve_from_deck(&mut w, 3, 0.035, Edit::carve(Shape::Sphere { radius: 0.002 }, [x - 0.005, y, z], 0.018, None, 0.017)).is_done());
    assert!(!w.graph.supports_of(3).contains(&Node::Element(2)));
    let fallen = w.find(3).unwrap().pos;
    assert!(fallen[1] < Y + 0.05, "{fallen:?}");
    // It lies on the grass in the crown's way.
    assert_eq!(w.reading(1, None).unwrap().then, Some(Err("Hanging rope is where it will grow".into())));
    advance(&mut w, 60, 4);
    assert_eq!(w.find(3).unwrap().pos, fallen);

    // Three small strokes, each too small to be asked about, take the hook.
    // The graph still says the rope rests on the deck. It no longer touches
    // it, and the step waits rather than lift a rope through the air.
    let mut w = assembly(garden(), "ann");
    let [x, y, z] = hook(&w);
    for dx in [0.002, 0.006, 0.010] {
        assert!(carve_from_deck(&mut w, 3, 0.035, Edit::carve(Shape::Sphere { radius: 0.002 }, [x - dx, y, z], 0.0, None, 0.017)).is_done());
    }
    let rope = w.find(3).unwrap().clone();
    assert_eq!(w.graph.supports_of(3), [Node::Element(2)]);
    assert!(!w.contacts_at(3, rope.transform()).contains(&Node::Element(2)));
    assert_eq!(w.reading(1, None).unwrap().then, Some(Err("Hanging rope no longer lies on Branch platform".into())));
    let old = w.to_save();
    w.take_changes();
    advance(&mut w, 60, 4);
    stalled(&mut w, &old);
}

#[test]
fn water_at_the_seat_holds_no_deck() {
    use plateau_engine::edit::Edit;
    let mut w = platform(garden(), Some(7.0));
    let seat = w.find(2).unwrap().pos;
    carve_deck(&mut w, Edit::carve(Shape::Sphere { radius: 0.002 }, [seat[0] + 0.001, seat[1], seat[2]], 0.0, None, 0.017));
    assert_eq!(w.reading(1, None).unwrap().then, Some(Err("Branch platform does not sit where it is mounted".into())));
    // Water put back where the wood was is no seat. Its underside a micrometre
    // above the anchor touches it, and reaches no lower than the deck did.
    let water = Shape::Box { half: [0.002, 0.001, 0.002], round: 0.0 };
    carve_deck(&mut w, Edit::add(water, [seat[0] + 0.001, seat[1] + 0.001 + 1e-6, seat[2]], 0.0, Material::Water, 0.017));
    assert_eq!(w.find(2).unwrap().local_edits.len(), 2);
    assert_eq!(w.reading(1, None).unwrap().then, Some(Err("Branch platform does not sit where it is mounted".into())));
    let old = w.to_save();
    advance(&mut w, 60, 4);
    assert_eq!(w.life(1).unwrap().refusal, Some(Refusal::Failed));
    assert_eq!(w.to_save().elements, old.elements);
}


/// The garden whose rule book gives each growing body `cm` of room along every axis.
fn roomy(cm: u32) -> WorldSave {
    let mut save = garden();
    save.rules.growth_room = Some(cm);
    save
}

/// The oak's room as its author asks for it, as planted unturned at scale 1.
const MATURE: [[f32; 3]; 2] = [[-1.56, -0.2, -1.53], [1.56, 3.7, 1.53]];

#[test]
fn an_oak_that_fills_its_room_exactly_grows_into_it() {
    let mut w = open(roomy(370), 1.7);
    apply(&mut w, plant(20.0, vec![]));
    assert_eq!(w.life(1).unwrap().room, Some(MATURE));
    advance(&mut w, 120, 4);
    stage(&mut w, 2);
    let reach = w.reach(1).unwrap();
    assert!((0..3).all(|a| MATURE[0][a] <= reach[0][a] && reach[1][a] <= MATURE[1][a]), "{reach:?}");
    // Its leaves reach the top of its room, within a float of it.
    assert!(MATURE[1][1] - reach[1][1] < 1e-6, "{reach:?}");
    // The engine's 4 m and a larger rule leave the author's room as it asked.
    let mut free = open(garden(), 1.7);
    apply(&mut free, plant(20.0, vec![]));
    assert_eq!(free.life(1).unwrap().room, Some(MATURE));
}

#[test]
fn a_crown_of_scenery_a_centimetre_over_parks_the_oak_and_leaves_its_deck() {
    let mut w = platform(roomy(369), Some(7.0));
    apply(&mut w, plant(23.0, vec![]));
    assert_eq!(w.life(1).unwrap().room, Some([[-1.56, -0.2, -1.53], [1.56, 3.69, 1.53]]));
    let mut room = platform(roomy(370), Some(7.0));
    apply(&mut room, plant(23.0, vec![]));
    let sapling = w.life(1).unwrap().clone();
    let deck = w.find(2).unwrap().pos;
    let drawn = w.runtime.drawn_scene_of(1).unwrap().clone();
    let mass = w.physics_of(1).unwrap().world_mass_kg;
    w.take_changes();
    advance(&mut w, 60, 4);
    advance(&mut room, 60, 4);
    // With a centimetre more it grows, and only its leaves pass 3.69 m: its wood stays below.
    assert_eq!(room.life(1).unwrap().value.form, 3);
    assert!(room.physics_of(1).unwrap().local_hi[1] < 3.1);
    let r = w.life(1).unwrap();
    assert_eq!(r.refusal, Some(Refusal::OutOfRoom));
    assert_eq!((r.value.form, r.value.wake_at, r.value.stock, &r.value.state), (2, None, sapling.value.stock, &sapling.value.state));
    assert_eq!((r.born, r.since, r.room), (sapling.born, sapling.since, sapling.room));
    // The deck, the oak's collision and its neighbour are as they were.
    on_tip(&mut w, 0.1875);
    assert_eq!(w.find(2).unwrap().pos, deck);
    assert_eq!(w.runtime.drawn_scene_of(1), Some(&drawn));
    assert_eq!(w.physics_of(1).unwrap().world_mass_kg, mass);
    let neighbour = |w: &World| w.life(3).map(|r| (r.value.clone(), r.born, r.since, r.refusal, r.generation));
    assert_eq!(neighbour(&w), neighbour(&room));
    let why = "Growing oak would grow to 3.7 m. Its room here is 3.69 m, as far as this world lets a thing grow.";
    let told: Vec<_> = w.take_changes().told.into_iter().filter_map(|t| t.said.map(|s| (t.player, s))).collect();
    assert_eq!(told, [("ann".to_owned(), format!("{why} It has stopped growing."))]);
    let reading = w.reading(1, None).unwrap();
    assert_eq!((reading.next, reading.then), (plateau_engine::live::lives::Next::Stopped, Some(Err(why.to_owned()))));
    // Parked: no retry comes, across a restart too.
    let mut cold = open(WorldSave::from_text(&w.to_save().to_text()).unwrap(), 0.017);
    for world in [&mut w, &mut cold] {
        advance(world, 240, 4);
        let r = world.life(1).unwrap();
        assert_eq!((r.value.form, r.refusal, r.value.wake_at), (2, Some(Refusal::OutOfRoom), None));
    }
    // The owner may ask again: the same check refuses it again.
    let generation = w.life(1).unwrap().generation;
    apply(&mut w, Action::Reactivate { id: 1, generation });
    advance(&mut w, 1, 1);
    let r = w.life(1).unwrap();
    assert_eq!((r.value.form, r.refusal, r.value.wake_at), (2, Some(Refusal::OutOfRoom), None));
}

#[test]
fn an_oak_planted_mature_must_fit_its_room_as_planted() {
    let mut w = open(roomy(369), 1.7);
    let mut body = Body::of_size(1.7);
    body.feet = [20.0, 0.0, 26.0];
    let out = w.apply(Actor { id: "ann", body: &mut body }, plant(26.0, vec![2.0]));
    assert!(!out.is_done());
    assert!(format!("{out:?}").contains("Growing oak would grow to 3.7 m. Its room here is 3.69 m, as far as this world lets a thing grow."), "{out:?}");
    assert!(w.placed.is_empty() && w.life(1).is_none());
    // A sapling fits the same room. An acorn's root fills 20 cm exactly, and 19 cm is too few.
    apply(&mut w, plant(20.0, vec![1.0]));
    let mut tight = open(roomy(20), 1.7);
    apply(&mut tight, plant(20.0, vec![]));
    let mut tighter = open(roomy(19), 1.7);
    let out = tighter.apply(Actor { id: "ann", body: &mut body }, plant(20.0, vec![]));
    assert!(format!("{out:?}").contains("Growing oak would root 0.2 m deep. Its room here is 0.19 m, as far as this world lets a thing grow."), "{out:?}");
}

#[test]
fn a_save_cannot_give_a_growing_body_more_room_or_take_it_away() {
    let text = include_str!("corpus/smart/growing-oak-60.plateau");
    let room = r#""room":[[-1.56,-0.2,-1.53],[1.56,3.7,1.53]]"#;
    assert_eq!(text.matches(room).count(), 3);
    for (to, why) in [
        (r#""room":[[-1.56,-0.2,-1.53],[1.56,4.5,1.53]]"#, "invalid lifecycle record for #1"),
        (r#""room":[[-1.56,-0.2,-1.53],[-1.6,3.7,1.53]]"#, "invalid lifecycle record for #1"),
        ("", "invalid growth room on #1"),
    ] {
        let to = if to.is_empty() { String::new() } else { format!(",{to}") };
        let edited = text.replacen(&format!(",{room}"), &to, 1);
        let err = match WorldSave::from_text(&edited) {
            Err(e) => e,
            Ok(save) => World::open(save, None, root(), Limits::default(), ModuleCheck::Strict, 1.7).err().unwrap(),
        };
        assert!(format!("{err:#}").contains(why), "{err:#}");
    }
}

#[test]
fn a_carve_that_takes_leaves_off_keeps_the_same_anchor_and_growth_across_reload() {
    use plateau_engine::edit::Edit;
    let mut w = platform(garden(), Some(7.0));
    let before = w.runtime.local_scene_of(1).unwrap().clone();
    let mut ann = Body::of_size(1.7);
    ann.feet = [20.8, Y.into(), 24.0];
    // The leaves go with the wood they are fastened in, well clear of the seat.
    let cut = Shape::Box { half: [0.011, 0.014, 0.025], round: 0.0 };
    carve_oak(&mut w, Edit::carve(cut, [20.004, Y + 0.236, 24.0], 0.0, None, 1.7), ann);
    let mut cold = open(WorldSave::from_text(&w.to_save().to_text()).unwrap(), 1.7);
    let cut_scene = cold.runtime.local_scene_of(1).unwrap();
    assert_ne!(cut_scene, &before);
    assert_eq!(w.runtime.local_scene_of(1), Some(cut_scene));
    assert_eq!(w.runtime.drawn_scene_of(1), cold.runtime.drawn_scene_of(1));
    assert_eq!(w.body_anchors(1).unwrap(), cold.body_anchors(1).unwrap());
    assert_eq!(w.reading(1, None).unwrap().then, Some(Ok("mature oak".into())));
    apply(&mut w, Action::Undo);
    assert_eq!(w.runtime.local_scene_of(1), Some(&before));
    apply(&mut w, Action::Redo);
    assert_eq!(w.runtime.local_scene_of(1), Some(cut_scene));
    assert_eq!(w.to_save(), cold.to_save());
    for world in [&mut w, &mut cold] {
        advance(world, 60, 4);
        on_tip(world, 1.125);
    }
    assert_eq!(w.to_save(), cold.to_save());
}

#[test]
fn redoing_a_notch_undone_before_growth_tips_the_rope_on_the_raised_deck() {
    use plateau_engine::edit::Edit;
    use plateau_engine::graph::Node;
    let mut w = assembly(garden(), "ann");
    let rope = w.find(3).unwrap().clone();
    let [x, y, z] = w.find(2).unwrap().pos;
    carve_deck(&mut w, Edit::carve(Shape::Sphere { radius: 0.002 }, [x + 0.045, y + 0.014, z], 0.0, None, 0.017));
    let tipped = w.find(3).unwrap().clone();
    assert!(tipped.rot.is_some() && tipped.pos != rope.pos);
    apply(&mut w, Action::Undo);
    assert_eq!(w.find(3).unwrap().pos, rope.pos);
    advance(&mut w, 60, 4);
    stage(&mut w, 2);
    let lift = 1.125 - 0.1875;
    let raised = w.find(3).unwrap().clone();
    for _ in 0..2 {
        apply(&mut w, Action::Redo);
        let after = w.find(3).unwrap().clone();
        raised_by(after.pos, tipped.pos, lift);
        assert_eq!(after.rot, tipped.rot);
        assert_eq!(w.graph.supports_of(3), [Node::Element(2)]);
        assert!(w.contacts_at(3, after.transform()).contains(&Node::Element(2)));
        apply(&mut w, Action::Undo);
        assert_eq!(w.find(3), Some(&raised));
    }
}

#[test]
fn a_rope_waits_when_the_deck_is_carved_away_under_its_hook() {
    use plateau_engine::edit::Edit;
    use plateau_engine::graph::Node;
    // The extended planks make a 15 mm carve too small to trigger immediate settling.
    let mut w = platform_with(garden(), Some(7.0), vec![1.0]);
    let [x, y, z] = w.find(2).unwrap().pos;
    apply(&mut w, Action::Place {
        module: "elements/modules/hanging-rope.wasm".into(), pos: [x + 0.059, y + 0.014 - ROPE, z],
        yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(3), params: vec![ROPE],
    });
    let rope = w.find(3).unwrap().clone();
    assert!(w.contacts_at(3, rope.transform()).contains(&Node::Element(2)));
    carve_deck(&mut w, Edit::carve(Shape::Sphere { radius: 0.015 }, [x + 0.050, y + 0.011, z], 0.0, None, 0.017));
    assert_eq!(w.graph.supports_of(3), [Node::Element(2)]);
    assert!(!w.contacts_at(3, rope.transform()).contains(&Node::Element(2)));
    assert_eq!(w.reading(1, None).unwrap().then, Some(Err("Hanging rope no longer lies on Branch platform".into())));
    let old = w.to_save();
    w.take_changes();
    advance(&mut w, 60, 4);
    assert_eq!(w.life(1).unwrap().refusal, Some(Refusal::Failed));
    assert_eq!(w.to_save().elements, old.elements);
    assert_eq!(w.to_save().relations, old.relations);
    assert!(w.take_changes().layers.is_empty());

    // A taller viewer sees a solid proxy for a half-size deck. That proxy
    // must not restore the missing contact for the growth check.
    let mut small = old;
    for pl in &mut small.elements[1..] {
        pl.scale = 0.5;
        pl.pos = [0, 1, 2].map(|i| [x, y, z][i] + (pl.pos[i] - [x, y, z][i]) * 0.5);
    }
    for size in [0.017, 3.4] {
        let mut world = open(small.clone(), size);
        let tf = world.find(3).unwrap().transform();
        assert!(!world.contacts_at(3, tf).contains(&Node::Element(2)), "{size}");
    }
}

#[test]
fn an_owners_retry_of_a_stopped_oak_survives_a_save_before_the_next_tick() {
    use plateau_engine::live::lives::Next;
    let mut w = platform(roomy(369), Some(7.0));
    advance(&mut w, 60, 4);
    assert_eq!(w.life(1).unwrap().refusal, Some(Refusal::OutOfRoom));
    let generation = w.life(1).unwrap().generation;
    apply(&mut w, Action::Reactivate { id: 1, generation });
    let text = w.to_save().to_text();
    let mut cold = open(WorldSave::from_text(&text).unwrap(), 1.7);
    assert_eq!(cold.life(1), w.life(1));
    assert_eq!(cold.reading(1, None).unwrap().next, Next::Retry(61));
    for world in [&mut w, &mut cold] {
        advance(world, 1, 1);
        let r = world.life(1).unwrap();
        assert_eq!((r.refusal, r.value.wake_at, r.generation), (Some(Refusal::OutOfRoom), None, generation + 2));
    }
    assert_eq!(w.to_save(), cold.to_save());
    // A retry can be overdue under load, but an owner cannot schedule a later tick.
    let bad = text.replacen(r#""wake_at":61"#, r#""wake_at":62"#, 1);
    assert!(WorldSave::from_text(&bad).unwrap_err().to_string().contains("invalid lifecycle record for #1"));
}
