//! V (`WORLD_PLAN.md`): the tiny and the person together, and keeping the tiny's work safe. What
//! another's things rest on is carried, cut, shoved or taken away only with their leave, however
//! many things lie between.

use std::path::PathBuf;

use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, SavedTile, Shape, Spare, WorldSave};
use plateau_engine::graph::Node;
use plateau_engine::live::{Action, Actor, Outcome, SculptTarget, World, stake_at};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::rules::{AreaPolicy, Plot, RolePolicy};
use plateau_engine::{Limits, Material, Region, laws};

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

/// A log ann laid on the lawn, ann's own plinth on the log, and bea's tiny house (a pillar of a
/// hundredth of its size) on the plinth: ann may not carry, cut, shove, carve (directly or via
/// terrain), or take away the log (through ann's own plinth) while bea's house rests on it, nor
/// redo removing an item once bea builds on it; adding to the log is allowed; with bea's leave
/// (either a rule-book builder role or `Action::Welcome` into her stake), ann may move it.
#[test]
fn what_a_tiny_s_house_rests_on_is_moved_only_with_their_leave() {
    let mut world = garden();
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 48.0], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [40.0, 40.0, 49.0], TINY).unwrap();
    let mut cal = Body::standing(&mut world.combined(), [42.0, 40.0, 48.0], PERSON).unwrap();
    for (who, body) in [(ANN, &mut ann), (BEA, &mut bea), (CAL, &mut cal)] {
        done(&mut world, who, body, Action::Join);
    }
    let lawn = ann.feet[1] as f32;
    let log = done(&mut world, ANN, &mut ann, place(LOG, [40.0, lawn + 0.3, 50.0], 1.0))[0];
    let top = world.find(log).unwrap().pos[1] + 0.5;
    // Transitive stack: ann's plinth rests on ann's log, and bea's house rests on ann's plinth.
    let plinth = done(&mut world, ANN, &mut ann, place(PILLAR, [40.0, top, 50.0], 0.05))[0];
    assert!(world.graph.supports_of(plinth).contains(&Node::Element(log)), "ann's plinth rests on the log: {:?}", world.graph.supports_of(plinth));
    let plinth_top = world.find(plinth).unwrap().pos[1] + 0.16;
    let house = done(&mut world, BEA, &mut bea, place(PILLAR, [40.0, plinth_top, 50.0], 0.01))[0];
    assert!(world.graph.supports_of(house).contains(&Node::Element(plinth)), "bea's house rests on ann's plinth: {:?}", world.graph.supports_of(house));

    let at = world.find(log).unwrap().pos;
    done(&mut world, ANN, &mut ann, Action::Become { module: "characters/modules/strong-person.wasm".into(), params: Vec::new(), seed: None });
    done(&mut world, CAL, &mut cal, Action::Become { module: "characters/modules/strong-person.wasm".into(), params: Vec::new(), seed: None });
    refused(&mut world, ANN, &mut ann, Action::Grab { id: log }, "what rests on it");
    refused(&mut world, ANN, &mut ann, Action::Cut { id: log, hit: at, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: None }, BEA);
    refused(&mut world, ANN, &mut ann, Action::Shove { id: log, way: [1.0, 0.0] }, BEA);
    refused(&mut world, ANN, &mut ann, Action::Remove { id: log }, BEA);
    refused(&mut world, CAL, &mut cal, Action::Remove { id: log }, ANN);
    refused(&mut world, CAL, &mut cal, Action::Remove { id: plinth }, BEA);
    // Carving the log (directly or via a terrain brush) is refused; adding to it is allowed.
    let carve_el = Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.15 }, at, 0.02, None, PERSON), hit: at, tool: Tool::All, target: SculptTarget::Element(log) };
    refused(&mut world, ANN, &mut ann, carve_el, BEA);
    let carve_terrain = Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.4 }, at, 0.02, None, PERSON), hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: Some(log) } };
    refused(&mut world, ANN, &mut ann, carve_terrain, BEA);
    assert!(!world.find(log).unwrap().is_promoted(), "refused terrain carve rolled back promotion");
    let add_el = Action::Sculpt { edit: Edit::add(Shape::Sphere { radius: 0.05 }, [at[0] + 0.4, at[1], at[2]], 0.01, Material::Wood, PERSON), hit: at, tool: Tool::All, target: SculptTarget::Element(log) };
    done(&mut world, ANN, &mut ann, add_el);
    done(&mut world, ANN, &mut ann, Action::Undo);
    laws_hold(&mut world);

    // Redoing a carve is also refused once another's thing rests on it transitively (through an
    // intermediate piece whose placement did not trim ann's redo stack).
    let spare_log = done(&mut world, ANN, &mut ann, place(LOG, [44.0, lawn + 0.3, 50.0], 1.0))[0];
    let spare_top = world.find(spare_log).unwrap().pos[1] + 0.5;
    let spare_plinth = done(&mut world, ANN, &mut ann, place(PILLAR, [44.0, spare_top, 50.0], 0.05))[0];
    assert!(world.graph.supports_of(spare_plinth).contains(&Node::Element(spare_log)));
    let side = [world.find(spare_log).unwrap().pos[0] + 0.4, world.find(spare_log).unwrap().pos[1], world.find(spare_log).unwrap().pos[2]];
    done(&mut world, ANN, &mut ann, Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.08 }, side, 0.01, None, PERSON), hit: side, tool: Tool::All, target: SculptTarget::Element(spare_log) });
    done(&mut world, ANN, &mut ann, Action::Undo);
    let stop = world.find(spare_plinth).unwrap().pos[1] + 0.16;
    let on_spare = done(&mut world, BEA, &mut bea, place(PILLAR, [44.0, stop, 50.0], 0.01))[0];
    assert!(world.graph.supports_of(on_spare).contains(&Node::Element(spare_plinth)));
    refused(&mut world, ANN, &mut ann, Action::Redo, BEA);
    // Rule-book builder role on one of bea's plots grants leave; revoking it removes leave.
    refused(&mut world, CAL, &mut cal, Action::Shove { id: spare_plinth, way: [1.0, 0.0] }, BEA);
    world.rules.set_plot(Plot {
        id: 9,
        name: "bea-workshop".into(),
        lo: [50.0, -1.0, 50.0],
        hi: [51.0, 1.0, 51.0],
        owners: vec![BEA.into()],
        builders: vec![CAL.into()],
        builder_policy: RolePolicy::builder(),
        visitor_policy: None,
    });
    assert!(act(&mut world, CAL, &mut cal, Action::Grab { id: spare_plinth }).is_done(), "cal has leave as builder of bea's plot");
    done(&mut world, CAL, &mut cal, Action::Return);
    world.rules.plots.retain(|p| p.id != 9);
    done(&mut world, BEA, &mut bea, Action::Remove { id: on_spare });
    refused(&mut world, CAL, &mut cal, Action::Remove { id: plinth }, BEA);

    // Bea holds a plot a step off (none is held about another's things) and lets ann build in it:
    // then ann may.
    bea = Body::standing(&mut world.combined(), [41.0, 40.0, 51.0], TINY).unwrap();
    let stake = stake_at(&bea, None);
    done(&mut world, BEA, &mut bea, stake);
    done(&mut world, BEA, &mut bea, Action::Welcome { who: ANN.into(), may: true });
    refused(&mut world, CAL, &mut cal, Action::Remove { id: plinth }, BEA);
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
/// spade, a person's, dug beside it carves about it and leaves it (and any tiny scene house inside
/// it) as it was; `Op::Add` also spares it; forged client `edit.spare` and brushes overlapping two
/// protected plots are refused; saved and opened again, the ground is the same; and in World mode
/// the spared carve's material yield is not inflated.
#[test]
fn a_person_s_spade_beside_a_tiny_s_reserve_digs_about_it() {
    let mut world = garden();
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 48.0], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [40.1, 40.0, 50.1], TINY).unwrap();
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
    // Bea places a tiny scene house inside her reserve: ann's spade beside the reserve must neither
    // promote nor carve it.
    let tiny_house = done(&mut world, BEA, &mut bea, place(PILLAR, [40.1, lawn, 50.1], 0.01))[0];
    // Points through the reserve, and about where the spade goes in.
    let inside: Vec<[f32; 3]> = (0..64).map(|k| [lo[0] + 0.2 * (k % 4) as f32 / 3.0, lo[1] + 0.2 * (k / 16) as f32 / 3.0, lo[2] + 0.2 * ((k / 4) % 4) as f32 / 3.0]).collect();
    let before = ground_at(&mut world, &inside);
    let at = [39.75, lawn, 50.1];
    let dig = |at: [f32; 3]| Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.4 }, at, 0.05, None, PERSON), hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } };

    refused(&mut world, ANN, &mut ann, dig([40.1, lawn, 50.1]), "plot");
    // A forged caller-supplied `edit.spare` (without blend margin, centered in the plot) is ignored and refused.
    let forged = Action::Sculpt {
        edit: Edit { spare: Some(Spare { lo, hi }), ..Edit::carve(Shape::Sphere { radius: 0.4 }, [40.1, lawn, 50.1], 0.2, None, PERSON) },
        hit: [40.1, lawn, 50.1],
        tool: Tool::All,
        target: SculptTarget::Terrain { aimed: None },
    };
    refused(&mut world, ANN, &mut ann, forged, "plot");

    let below = [at[0] - 0.15, lawn - 0.2, at[2]];
    assert!(ground_at(&mut world, &[below])[0] < -0.1, "below the lawn is ground");
    match act(&mut world, ANN, &mut ann, dig(at)) {
        Outcome::Done(_) => {}
        other => panic!("ann digs beside the reserve: {other:?}"),
    }
    assert!(!world.find(tiny_house).unwrap().is_promoted(), "tiny's house inside reserve must not be promoted");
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
    assert!(spare.holds_grown(lo, hi, 0.05) && !spare.contains(at), "{spare:?}");

    // `Op::Add` beside the reserve also spares it.
    let add_at = [40.45, lawn, 50.1];
    let mound = Action::Sculpt { edit: Edit::add(Shape::Sphere { radius: 0.4 }, add_at, 0.05, Material::Soil, PERSON), hit: add_at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } };
    done(&mut world, ANN, &mut ann, mound);
    let after_add = ground_at(&mut world, &inside);
    for (k, p) in inside.iter().enumerate() {
        assert_eq!(before[k] < 0.0, after_add[k] < 0.0, "after add at {p:?}: {} before, {} after", before[k], after_add[k]);
    }
    assert!(world.to_save().edits.last().and_then(|e| e.spare).is_some());

    // A brush overlapping two protected plots cannot be spared with a single box and is refused.
    world.rules.set_plot(Plot {
        id: 2,
        name: "bea-reserve-2".into(),
        lo: [39.2, lawn - 0.1, 50.0],
        hi: [39.4, lawn + 0.1, 50.2],
        owners: vec![BEA.into()],
        builders: Vec::new(),
        builder_policy: RolePolicy::builder(),
        visitor_policy: Some(RolePolicy::tiny_visitor()),
    });
    refused(&mut world, ANN, &mut ann, dig([39.7, lawn, 50.1]), "plot");

    // Saved and opened again: the same ground, the reserve and the edits.
    let text = world.to_save().to_text();
    assert!(text.contains(" spare "), "the save keeps what the stroke spared");
    let mut again = open(WorldSave::from_text(&text).unwrap());
    assert_eq!(ground_at(&mut again, &inside).iter().map(|d| d.to_bits()).collect::<Vec<_>>(), after_add.iter().map(|d| d.to_bits()).collect::<Vec<_>>());
    assert_eq!(ground_at(&mut again, &[at])[0].to_bits(), ground_at(&mut world, &[at])[0].to_bits());

    // In World mode, carving a sliver beside a protected plot yields strictly less than carving an
    // identical unspared sphere in open ground.
    let mut w_spared = garden();
    w_spared.mode = WorldMode::World;
    w_spared.rules.economy = true;
    w_spared.rules.set_plot(Plot {
        id: 1,
        name: "big-reserve".into(),
        lo: [40.0, lawn - 2.0, 48.0],
        hi: [44.0, lawn + 2.0, 52.0],
        owners: vec![BEA.into()],
        builders: Vec::new(),
        builder_policy: RolePolicy::builder(),
        visitor_policy: Some(RolePolicy::tiny_visitor()),
    });
    let mut a1 = Body::standing(&mut w_spared.combined(), [38.0, 40.0, 50.0], PERSON).unwrap();
    let dig_w = Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.5 }, [39.85, lawn - 0.1, 50.0], 0.02, None, PERSON), hit: [39.85, lawn, 50.0], tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } };
    done(&mut w_spared, ANN, &mut a1, dig_w.clone());
    let spared_kg: f32 = Material::ALL.iter().map(|&m| w_spared.inventory(ANN).get(m)).sum();

    let mut w_open = garden();
    w_open.mode = WorldMode::World;
    w_open.rules.economy = true;
    let mut a2 = Body::standing(&mut w_open.combined(), [38.0, 40.0, 50.0], PERSON).unwrap();
    done(&mut w_open, ANN, &mut a2, dig_w);
    let open_kg: f32 = Material::ALL.iter().map(|&m| w_open.inventory(ANN).get(m)).sum();
    assert!(spared_kg > 0.0 && spared_kg < open_kg * 0.75, "spared yield {spared_kg} kg should be well below unspared {open_kg} kg");
}

/// Bea's yard (her plot in cal's garden, where anyone may build): what ann made in it, bea takes
/// back, and ann cannot redo it; a hole ann dug across its edge, and the log ann laid outside, are
/// not bea's to take back; the log, in cal's tile, is cal's.
#[test]
fn a_plot_s_owner_takes_back_what_another_made_in_it() {
    let mut world = garden();
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 48.0], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [41.0, 40.0, 51.0], TINY).unwrap();
    let mut cal = Body::standing(&mut world.combined(), [36.0, 40.0, 46.0], PERSON).unwrap();
    for (who, body) in [(ANN, &mut ann), (BEA, &mut bea), (CAL, &mut cal)] {
        done(&mut world, who, body, Action::Join);
    }
    let lawn = Body::standing(&mut world.combined(), [42.0, 40.0, 50.0], PERSON).unwrap().feet[1] as f32;
    world.rules.set_plot(Plot {
        id: 1,
        name: "bea-yard".into(),
        lo: [40.0, lawn - 2.0, 48.0],
        hi: [44.0, lawn + 4.0, 52.0],
        owners: vec![BEA.into()],
        builders: Vec::new(),
        builder_policy: RolePolicy::builder(),
        visitor_policy: Some(RolePolicy::full()),
    });
    let dig = |at: [f32; 3]| Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.4 }, at, 0.05, None, PERSON), hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } };
    let take_back = |at: [f32; 3]| Action::TakeBack { at };
    let (hole, across, outside) = ([42.0, lawn, 50.0], [40.1, lawn, 49.0], [36.0, lawn + 0.3, 50.0]);
    let below = |p: [f32; 3]| [p[0], lawn - 0.2, p[2]];

    done(&mut world, ANN, &mut ann, dig(hole));
    let pillar = done(&mut world, ANN, &mut ann, place(PILLAR, [43.0, lawn + 0.05, 51.0], 0.2))[0];
    done(&mut world, ANN, &mut ann, dig(across));
    let log = done(&mut world, ANN, &mut ann, place(LOG, outside, 1.0))[0];
    assert!(ground_at(&mut world, &[below(hole)])[0] > 0.0, "ann dug the hole");
    laws_hold(&mut world);

    refused(&mut world, BEA, &mut bea, take_back(across), "beyond your land");
    refused(&mut world, BEA, &mut bea, take_back(outside), "not your land");
    assert!(matches!(act(&mut world, ANN, &mut ann, take_back(hole)), Outcome::Unchanged(_)), "ann's own are hers to undo, not take back");
    // The hole was not ann's latest: what she made after it does not meet it.
    done(&mut world, BEA, &mut bea, take_back(hole));
    assert!(ground_at(&mut world, &[below(hole)])[0] < 0.0, "the lawn is whole again");
    let at = world.find(pillar).unwrap().pos;
    done(&mut world, BEA, &mut bea, take_back(at));
    assert!(world.find(pillar).is_none(), "the pillar is taken back");
    match act(&mut world, BEA, &mut bea, take_back(hole)) {
        Outcome::Unchanged(_) => {}
        other => panic!("nothing more of ann's is there: {other:?}"),
    }
    laws_hold(&mut world);

    let at = world.find(log).unwrap().pos;
    done(&mut world, CAL, &mut cal, take_back(at));
    assert!(world.find(log).is_none(), "cal takes back the log in his tile");
    // Ann's own undo finds only the hole across the edge; what was taken back is no one's to redo.
    done(&mut world, ANN, &mut ann, Action::Undo);
    assert!(ground_at(&mut world, &[below(across)])[0] < 0.0, "ann undid the hole across the edge");
    assert!(!act(&mut world, ANN, &mut ann, Action::Undo).is_done(), "nothing of ann's is left to undo");
    assert!(world.find(pillar).is_none() && world.find(log).is_none());
    assert!(ground_at(&mut world, &[below(hole)])[0] < 0.0);
    laws_hold(&mut world);
}

/// `TakeBack` enforces out-of-order dependencies (including same-author later changes), trims
/// dependent redo entries (including the author's), respects active locks and stakes, refuses
/// co-owned plots and non-finite coordinates, and `RuleBook::plot_refuses_sculpt` ignores
/// tile-level denials when deciding which plots to highlight as reserves.
#[test]
fn take_back_respects_dependencies_redo_stakes_and_locks() {
    assert!(!Action::TakeBack { at: [f32::NAN, 0.0, 0.0] }.is_finite());

    let mut world = garden();
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 48.0], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [41.0, 40.0, 51.0], PERSON).unwrap();
    let mut cal = Body::standing(&mut world.combined(), [36.0, 40.0, 46.0], PERSON).unwrap();
    for (who, body) in [(ANN, &mut ann), (BEA, &mut bea), (CAL, &mut cal)] {
        done(&mut world, who, body, Action::Join);
    }
    let lawn = Body::standing(&mut world.combined(), [42.0, 40.0, 50.0], PERSON).unwrap().feet[1] as f32;
    world.rules.set_plot(Plot {
        id: 1,
        name: "bea-yard".into(),
        lo: [40.0, lawn - 2.0, 48.0],
        hi: [45.0, lawn + 4.0, 53.0],
        owners: vec![BEA.into()],
        builders: Vec::new(),
        builder_policy: RolePolicy::builder(),
        visitor_policy: Some(RolePolicy::full()),
    });

    // 1. Same-author later dependent stack: ann stacks p2 on p1. Bea cannot take back p1 out from
    // under ann's own p2; she must take back p2 first, then p1.
    let p1 = done(&mut world, ANN, &mut ann, place(PILLAR, [42.0, lawn + 0.05, 50.0], 0.2))[0];
    let p1_top = world.find(p1).unwrap().pos[1] + 0.65;
    let p2 = done(&mut world, ANN, &mut ann, place(PILLAR, [42.0, p1_top, 50.0], 0.1))[0];
    assert!(world.graph.supports_of(p2).contains(&Node::Element(p1)));
    let p1_at = world.find(p1).unwrap().pos;
    let p2_at = world.find(p2).unwrap().pos;
    refused(&mut world, BEA, &mut bea, Action::TakeBack { at: p1_at }, "built on it since");
    done(&mut world, BEA, &mut bea, Action::TakeBack { at: p2_at });
    assert!(world.find(p2).is_none());
    done(&mut world, BEA, &mut bea, Action::TakeBack { at: p1_at });
    assert!(world.find(p1).is_none());
    laws_hold(&mut world);

    // 2. Same-author multiple ElementSdfEdits: bea cannot take back the earlier carve before the
    // later carve on the same log.
    let log = done(&mut world, ANN, &mut ann, place(LOG, [42.5, lawn + 0.3, 50.5], 0.5))[0];
    let log_pos = world.find(log).unwrap().pos;
    let left = [log_pos[0] - 0.3, log_pos[1], log_pos[2]];
    let right = [log_pos[0] + 0.3, log_pos[1], log_pos[2]];
    let carve = |at: [f32; 3]| Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.08 }, at, 0.01, None, PERSON), hit: at, tool: Tool::All, target: SculptTarget::Element(log) };
    done(&mut world, ANN, &mut ann, carve(left));
    done(&mut world, ANN, &mut ann, carve(right));
    refused(&mut world, BEA, &mut bea, Action::TakeBack { at: left }, "built on it since");
    done(&mut world, BEA, &mut bea, Action::TakeBack { at: right });
    done(&mut world, BEA, &mut bea, Action::TakeBack { at: left });
    done(&mut world, BEA, &mut bea, Action::TakeBack { at: log_pos });
    assert!(world.find(log).is_none());
    laws_hold(&mut world);

    // 3. Redo trimming: ann stacks b2 on b1, undoes b2 (onto ann's redo stack), bea takes back b1;
    // ann's redo must be trimmed so b2 cannot respawn with a dangling RestsOn(b1).
    let b1 = done(&mut world, ANN, &mut ann, place(PILLAR, [43.0, lawn + 0.05, 50.0], 0.2))[0];
    let b1_top = world.find(b1).unwrap().pos[1] + 0.65;
    let b2 = done(&mut world, ANN, &mut ann, place(PILLAR, [43.0, b1_top, 50.0], 0.1))[0];
    assert!(world.graph.supports_of(b2).contains(&Node::Element(b1)));
    done(&mut world, ANN, &mut ann, Action::Undo);
    assert!(world.find(b2).is_none());
    let b1_at = world.find(b1).unwrap().pos;
    done(&mut world, BEA, &mut bea, Action::TakeBack { at: b1_at });
    assert!(world.find(b1).is_none());
    assert!(matches!(act(&mut world, ANN, &mut ann, Action::Redo), Outcome::Unchanged(_)), "ann's dependent redo was trimmed");
    assert!(world.find(b2).is_none());
    laws_hold(&mut world);

    // 4. Active carry lock: while ann carries an item she placed, bea cannot take it back, and the
    // denial names ann (not "you").
    let held_p = done(&mut world, ANN, &mut ann, place(PILLAR, [41.5, lawn + 0.05, 49.5], 0.1))[0];
    let held_at = world.find(held_p).unwrap().pos;
    done(&mut world, ANN, &mut ann, Action::Grab { id: held_p });
    refused(&mut world, BEA, &mut bea, Action::TakeBack { at: held_at }, "ann is carrying");
    done(&mut world, ANN, &mut ann, Action::Return);
    done(&mut world, BEA, &mut bea, Action::TakeBack { at: held_at });
    assert!(world.find(held_p).is_none());
    laws_hold(&mut world);

    // 5. Held stake: bea stakes a spot outside her rule-book plot and welcomes ann; cal (tile
    // owner) cannot take back inside bea's active stake, while bea can.
    bea = Body::standing(&mut world.combined(), [32.0, 40.0, 48.0], PERSON).unwrap();
    let stake = stake_at(&bea, None);
    done(&mut world, BEA, &mut bea, stake);
    done(&mut world, BEA, &mut bea, Action::Welcome { who: ANN.into(), may: true });
    let staked_p = done(&mut world, ANN, &mut ann, place(PILLAR, [32.0, lawn + 0.05, 48.0], 0.15))[0];
    let staked_at = world.find(staked_p).unwrap().pos;
    refused(&mut world, CAL, &mut cal, Action::TakeBack { at: staked_at }, BEA);
    done(&mut world, BEA, &mut bea, Action::TakeBack { at: staked_at });
    assert!(world.find(staked_p).is_none());
    laws_hold(&mut world);

    // 6. Co-owned plot: bea cannot take back ann's change when ann also owns the plot.
    world.rules.set_plot(Plot {
        id: 2,
        name: "shared-yard".into(),
        lo: [46.0, lawn - 2.0, 48.0],
        hi: [49.0, lawn + 4.0, 51.0],
        owners: vec![BEA.into(), ANN.into()],
        builders: Vec::new(),
        builder_policy: RolePolicy::builder(),
        visitor_policy: Some(RolePolicy::full()),
    });
    let shared_p = done(&mut world, ANN, &mut ann, place(PILLAR, [47.5, lawn + 0.05, 49.5], 0.15))[0];
    let shared_at = world.find(shared_p).unwrap().pos;
    refused(&mut world, BEA, &mut bea, Action::TakeBack { at: shared_at }, "not your land");
    laws_hold(&mut world);

    // 7. `RuleBook::plot_refuses_sculpt` ignores tile-level denials (read-only tile) and checks
    // only the plot's own restriction.
    let mut rules = plateau_engine::rules::RuleBook::default();
    rules.set_area(AreaPolicy { visitor_policy: RolePolicy::read_only(), ..AreaPolicy::owned([0, 0], CAL) });
    let public_plot = Plot {
        id: 10,
        name: "public-park".into(),
        lo: [10.0, -1.0, 10.0],
        hi: [14.0, 2.0, 14.0],
        owners: vec![BEA.into()],
        builders: Vec::new(),
        builder_policy: RolePolicy::builder(),
        visitor_policy: Some(RolePolicy::full()),
    };
    let reserve_plot = Plot {
        id: 11,
        name: "tiny-reserve".into(),
        lo: [20.0, -1.0, 20.0],
        hi: [20.2, 0.2, 20.2],
        owners: vec![BEA.into()],
        builders: vec!["dan".into()],
        builder_policy: RolePolicy::builder(),
        visitor_policy: Some(RolePolicy::tiny_visitor()),
    };
    assert!(!rules.plot_refuses_sculpt(ANN, &public_plot, PERSON), "public plot on read-only tile is not a reserve");
    assert!(rules.plot_refuses_sculpt(ANN, &reserve_plot, PERSON), "person is refused in tiny reserve");
    assert!(!rules.plot_refuses_sculpt(ANN, &reserve_plot, TINY), "tiny is allowed in tiny reserve");
    assert!(!rules.plot_refuses_sculpt(BEA, &reserve_plot, PERSON), "plot owner is allowed");
    assert!(!rules.plot_refuses_sculpt("dan", &reserve_plot, PERSON), "plot builder is allowed");
    assert!(!rules.plot_refuses_sculpt(CAL, &reserve_plot, PERSON), "area owner is allowed");
}
