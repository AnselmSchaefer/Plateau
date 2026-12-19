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
    assert_eq!(cold.to_save().to_text(), w.to_save().to_text());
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
            apply(&mut w, plant(20.5, vec![]));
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

#[test]
fn a_local_notch_survives_the_denied_revision_and_restart() {
    use plateau_engine::edit::Edit;
    use plateau_engine::live::SculptTarget;
    use plateau_engine::physics::Tool;

    let mut w = open(WorldSave::from_text(include_str!("corpus/smart/growing-oak-60.plateau")).unwrap(), 0.017);
    let at = [20.015, Y + 0.18, 24.0];
    let edit = Edit::carve(Shape::Sphere { radius: 0.006 }, at, 0.0, None, 0.017);
    let mut tiny = Body::of_size(0.017);
    tiny.feet = [20.05, 0.24, 24.0];
    let outcome = w.apply_settled(Actor { id: "ann", body: &mut tiny }, Action::Sculpt { edit, hit: at, tool: Tool::Saw, target: SculptTarget::Element(1) });
    assert!(outcome.is_done(), "{outcome:?}");
    let carved = w.find(1).unwrap().clone();
    assert!(carved.is_promoted() && !carved.local_edits.is_empty());
    let surface = |w: &mut World| {
        look(&mut w.combined(), [20.05, at[1].into(), 24.0], [-1.0, 0.0, 0.0], 0.017, 0.1).unwrap().unwrap()[0]
    };
    let notch = surface(&mut w);
    assert!(notch < 20.012, "{notch}");
    advance(&mut w, 60, 4);
    let mut cold = open(w.to_save(), 0.017);
    for world in [&mut w, &mut cold] {
        assert_eq!(world.life(1).unwrap().refusal, Some(Refusal::Failed));
        assert_eq!(world.find(1), Some(&carved));
        assert_eq!(surface(world), notch);
    }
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

#[test]
fn a_carved_platform_keeps_its_local_cut_and_its_lower_support() {
    use plateau_engine::edit::Edit;
    use plateau_engine::live::SculptTarget;
    use plateau_engine::physics::Tool;

    let mut w = platform(garden(), Some(7.0));
    let [x, y, z] = w.find(2).unwrap().pos;
    let hit = [x + 0.045, y + 0.014, z];
    let edit = Edit::carve(Shape::Sphere { radius: 0.002 }, hit, 0.0, None, 0.017);
    let mut tiny = Body::of_size(0.017);
    tiny.feet = [x as f64 + 0.07, y.into(), z.into()];
    let out = w.apply_settled(Actor { id: "ann", body: &mut tiny }, Action::Sculpt {
        edit, hit, tool: Tool::Saw, target: SculptTarget::Element(2),
    });
    assert!(out.is_done(), "{out:?}");
    let old = w.to_save();
    assert_eq!(w.find(2).unwrap().local_edits.len(), 1);
    assert!(w.is_held_up(2));
    w.take_changes();
    advance(&mut w, 60, 4);
    assert!(w.take_changes().layers.is_empty());
    let cold = open(w.to_save(), 0.017);
    for world in [&w, &cold] {
        assert_eq!(world.life(1).unwrap().refusal, Some(Refusal::Failed));
        assert_eq!(world.to_save().elements, old.elements);
        assert_eq!(world.to_save().relations, old.relations);
        assert!(world.is_held_up(2));
    }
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
