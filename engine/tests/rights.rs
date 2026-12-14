//! V (`WORLD_PLAN.md`): who may do what, as players set it in play. The floor (tier A) is
//! everyone's on every tile; what more one may do there is what its owner gives them, by roles they
//! name (D) and what they give everyone, never more than the world's cap; changing that is the
//! owner's alone (C). A thing's owner locks it, and then no one else moves, carries or cuts it.

use std::path::PathBuf;

use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, Actor, Land, Outcome, RuleChange, SculptTarget, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::rules::{AreaPolicy, CutCarryPolicy, Plot, RolePolicy};
use plateau_engine::{Limits, Size, laws};

const PERSON: f32 = 1.7;
const ANN: &str = "ann";
const BEA: &str = "bea";
const CAL: &str = "cal";
const LOG: &str = "elements/modules/log.wasm";
const GARDEN: Land = Land::Tile([0, 0]);

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn open(save: WorldSave) -> World {
    World::open(save, None, &root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

/// The walled garden, cal's: everyone else has the floor alone.
fn garden_save(visitors: RolePolicy) -> WorldSave {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save.mode = WorldMode::Workshop;
    save.rules.set_area(AreaPolicy { visitor_policy: visitors, border_guard: 0.0, spawn_guard: 0.0, ..AreaPolicy::owned([0, 0], CAL) });
    save
}

/// The three of them in `world`, on the lawn.
fn three(world: &mut World) -> [Body; 3] {
    let mut bodies = [38.0, 40.0, 42.0].map(|x| Body::standing(&mut world.combined(), [x, 40.0, 48.0], PERSON).unwrap());
    for (who, body) in [ANN, BEA, CAL].into_iter().zip(bodies.iter_mut()) {
        done(world, who, body, Action::Join);
    }
    bodies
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

fn unchanged(world: &mut World, who: &str, body: &mut Body, action: Action) {
    let out = act(world, who, body, action.clone());
    assert!(matches!(out, Outcome::Unchanged(_)), "{who}: {action:?}: {out:?}");
}

fn place(at: [f32; 3]) -> Action {
    Action::Place { module: LOG.into(), pos: at, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: Vec::new() }
}

fn rule(change: RuleChange) -> Action {
    Action::Rule { land: GARDEN, change }
}

fn role(name: &str, policy: Option<RolePolicy>) -> Action {
    rule(RuleChange::Role { name: name.into(), policy })
}

fn member(role: &str, who: &str, may: bool) -> Action {
    rule(RuleChange::Member { role: role.into(), who: who.into(), may })
}

fn dig(at: [f32; 3]) -> Action {
    Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.4 }, at, 0.05, None, PERSON), hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }
}

/// The same world, saved and opened again.
fn reopened(world: &World) -> World {
    let text = world.to_save().to_text();
    open(WorldSave::from_text(&text).expect("what it wrote"))
}

/// cal names a builder role and gives it to ann: she builds, bea (a visitor) does not; neither
/// changes the rule. Made public, bea builds too. Roles and what everyone has are kept in the save.
#[test]
fn an_owner_names_roles_in_play_and_gives_them() {
    let mut world = open(garden_save(RolePolicy::floor()));
    let [mut ann, mut bea, mut cal] = three(&mut world);
    let lawn = ann.feet[1] as f32;
    let spot = |x: f32| [x, lawn + 0.3, 52.0];

    // The floor: everyone uses what is there; no visitor places or digs.
    done(&mut world, BEA, &mut bea, Action::Interact { at: spot(40.0) });
    refused(&mut world, ANN, &mut ann, place(spot(38.0)), "placing elements in area (0, 0) is not allowed");
    refused(&mut world, ANN, &mut ann, dig(spot(38.0)), "sculpting");

    // Only an owner changes the rule, and gives only a role it names.
    refused(&mut world, ANN, &mut ann, role("builder", Some(RolePolicy::builder())), "only its owners");
    refused(&mut world, CAL, &mut cal, member("builder", ANN, true), "names no role builder");
    refused(&mut world, CAL, &mut cal, role("two words", Some(RolePolicy::builder())), "no role's name");
    done(&mut world, CAL, &mut cal, role("builder", Some(RolePolicy::builder())));
    unchanged(&mut world, CAL, &mut cal, role("builder", Some(RolePolicy::builder())));
    done(&mut world, CAL, &mut cal, member("builder", ANN, true));
    unchanged(&mut world, CAL, &mut cal, member("builder", ANN, true));
    unchanged(&mut world, CAL, &mut cal, member("builder", CAL, true));

    let log = done(&mut world, ANN, &mut ann, place(spot(38.0)))[0];
    refused(&mut world, BEA, &mut bea, place(spot(44.0)), "placing elements");
    // A role gives building, never the owner's: ann may not give it on.
    refused(&mut world, ANN, &mut ann, member("builder", BEA, true), "only its owners");
    // The floor: bea may not carry what is ann's.
    refused(&mut world, BEA, &mut bea, Action::Grab { id: log }, "objects you own");

    // A public garden: everyone builds.
    done(&mut world, CAL, &mut cal, rule(RuleChange::Visitors(RolePolicy::builder())));
    done(&mut world, BEA, &mut bea, place(spot(44.0)));

    // Kept: opened again, the roles and the visitors' are as cal left them.
    let mut again = reopened(&world);
    assert_eq!(again.rules, world.rules);
    let roles = again.roles_of(GARDEN).expect("cal's");
    assert!(roles["builder"].members.contains(ANN), "{roles:?}");
    assert_eq!(again.visitors_of(GARDEN), Some(RolePolicy::builder()));
    let [mut ann2, mut bea2, mut cal2] = three(&mut again);

    // Taken back: the garden closed again, and the builder role with it.
    done(&mut again, CAL, &mut cal2, rule(RuleChange::Visitors(RolePolicy::floor())));
    refused(&mut again, BEA, &mut bea2, place(spot(46.0)), "placing elements");
    done(&mut again, ANN, &mut ann2, place(spot(46.0)));
    done(&mut again, CAL, &mut cal2, role("builder", None));
    refused(&mut again, ANN, &mut ann2, place(spot(48.0)), "placing elements");
    // What is hers she still carries (the floor).
    done(&mut again, ANN, &mut ann2, Action::Grab { id: log });
    laws_hold(&mut again);
}

/// Two roles given to one player give what both give; a plot's owner rules their plot as a tile's
/// owner their tile, and the tile's owner does not rule the plot.
#[test]
fn roles_add_up_and_a_plot_is_ruled_by_its_owner() {
    let mut save = garden_save(RolePolicy::floor());
    save.rules.set_plot(Plot { id: 3, name: "bea-s-yard".into(), lo: [43.0, -10.0, 46.0], hi: [47.0, 10.0, 50.0], owners: vec![BEA.into()], roles: Default::default(), visitor_policy: None });
    let mut world = open(save);
    let [mut ann, mut bea, mut cal] = three(&mut world);
    let lawn = ann.feet[1] as f32;

    let placer = RolePolicy { place_max: Some(Size::Person), ..RolePolicy::floor() };
    let carrier = RolePolicy { cut_carry: CutCarryPolicy::Any, ..RolePolicy::floor() };
    done(&mut world, CAL, &mut cal, role("placer", Some(placer)));
    done(&mut world, CAL, &mut cal, role("carrier", Some(carrier)));
    done(&mut world, CAL, &mut cal, member("placer", ANN, true));
    done(&mut world, CAL, &mut cal, member("carrier", BEA, true));
    let log = done(&mut world, ANN, &mut ann, place([38.0, lawn + 0.3, 52.0]))[0];
    refused(&mut world, BEA, &mut bea, place([40.0, lawn + 0.3, 52.0]), "placing");
    refused(&mut world, ANN, &mut ann, dig([38.0, lawn, 54.0]), "sculpting");
    done(&mut world, BEA, &mut bea, Action::Grab { id: log });
    done(&mut world, BEA, &mut bea, Action::Return);
    done(&mut world, CAL, &mut cal, member("carrier", ANN, true));
    done(&mut world, ANN, &mut ann, Action::Grab { id: log });
    done(&mut world, ANN, &mut ann, Action::Return);

    // bea's yard is hers to rule; cal, who owns the tile about it, does not rule it.
    let yard = Land::Plot(3);
    let in_yard = [45.0, lawn + 0.3, 48.0];
    refused(&mut world, CAL, &mut cal, Action::Rule { land: yard, change: RuleChange::Role { name: "guest".into(), policy: Some(RolePolicy::builder()) } }, "only its owners");
    refused(&mut world, ANN, &mut ann, place(in_yard), "plot \"bea-s-yard\"");
    done(&mut world, BEA, &mut bea, Action::Rule { land: yard, change: RuleChange::Role { name: "guest".into(), policy: Some(RolePolicy::builder()) } });
    done(&mut world, BEA, &mut bea, Action::Rule { land: yard, change: RuleChange::Member { role: "guest".into(), who: ANN.into(), may: true } });
    done(&mut world, ANN, &mut ann, place(in_yard));
    // No one owns the land beyond the walls: it has no rule to change.
    refused(&mut world, CAL, &mut cal, Action::Rule { land: Land::Tile([5, 5]), change: RuleChange::Visitors(RolePolicy::builder()) }, "no one owns");
    laws_hold(&mut world);
}

/// The world's cap holds on every tile, for its owner too, and no owner gives more than it.
#[test]
fn the_world_caps_every_tile() {
    let mut save = garden_save(RolePolicy::floor());
    save.rules.cap = Some(RolePolicy { sculpt_max: Some(Size::Tiny), place_max: Some(Size::Person), water_max: None, cut_carry: CutCarryPolicy::Any });
    let mut world = reopened(&open(save));
    assert!(world.rules.cap.is_some(), "kept in the save");
    let [mut ann, _, mut cal] = three(&mut world);
    let lawn = ann.feet[1] as f32;
    refused(&mut world, CAL, &mut cal, dig([42.0, lawn, 54.0]), "this world");
    done(&mut world, CAL, &mut cal, place([42.0, lawn + 0.3, 54.0]));
    refused(&mut world, CAL, &mut cal, rule(RuleChange::Visitors(RolePolicy::builder())), "caps every tile");
    refused(&mut world, CAL, &mut cal, role("builder", Some(RolePolicy::full())), "caps every tile");
    done(&mut world, CAL, &mut cal, role("builder", Some(RolePolicy { place_max: Some(Size::Person), ..RolePolicy::floor() })));
    done(&mut world, CAL, &mut cal, member("builder", ANN, true));
    done(&mut world, ANN, &mut ann, place([38.0, lawn + 0.3, 54.0]));
}

/// ann locks her log in a public garden: no one else carries, cuts, shoves, carves or takes it
/// away, the land's owner neither; she does. The lock is kept in the save, and let go.
#[test]
fn a_locked_thing_is_moved_by_its_owner_alone() {
    let mut world = open(garden_save(RolePolicy::builder()));
    let [mut ann, mut bea, mut cal] = three(&mut world);
    let lawn = ann.feet[1] as f32;
    let log = done(&mut world, ANN, &mut ann, place([40.0, lawn + 0.3, 52.0]))[0];
    let at = world.find(log).unwrap().pos;
    // Unlocked, anyone the garden lets carries it.
    done(&mut world, BEA, &mut bea, Action::Grab { id: log });
    done(&mut world, BEA, &mut bea, Action::Return);

    refused(&mut world, BEA, &mut bea, Action::Lock { id: log, locked: true }, "only they lock it");
    done(&mut world, ANN, &mut ann, Action::Lock { id: log, locked: true });
    unchanged(&mut world, ANN, &mut ann, Action::Lock { id: log, locked: true });
    assert!(world.is_locked(log));
    for (who, body) in [(BEA, &mut bea), (CAL, &mut cal)] {
        // Strong enough to shove it, were it not locked.
        done(&mut world, who, body, Action::Become { module: "characters/modules/strong-person.wasm".into(), params: Vec::new(), seed: None });
        refused(&mut world, who, body, Action::Grab { id: log }, "ann has locked it");
        refused(&mut world, who, body, Action::Cut { id: log, hit: at, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: None }, "ann has locked it");
        refused(&mut world, who, body, Action::Shove { id: log, way: [1.0, 0.0] }, "ann has locked it");
        refused(&mut world, who, body, Action::Remove { id: log }, "ann has locked it");
        let carve = Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.1 }, at, 0.02, None, PERSON), hit: at, tool: Tool::All, target: SculptTarget::Element(log) };
        refused(&mut world, who, body, carve, "ann has locked it");
    }

    // Kept: opened again, it is locked still, and ann carries it.
    let mut again = reopened(&world);
    assert!(again.is_locked(log), "the lock is saved with it");
    let [mut ann2, mut bea2, _] = three(&mut again);
    refused(&mut again, BEA, &mut bea2, Action::Grab { id: log }, "ann has locked it");
    done(&mut again, ANN, &mut ann2, Action::Grab { id: log });
    done(&mut again, ANN, &mut ann2, Action::Return);
    // Cut by ann, its pieces are locked as it was.
    let pieces = done(&mut again, ANN, &mut ann2, Action::Cut { id: log, hit: at, dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: None });
    assert!(!pieces.is_empty() && pieces.iter().all(|&p| again.is_locked(p)), "{pieces:?}");
    let piece = pieces[0];
    done(&mut again, ANN, &mut ann2, Action::Lock { id: piece, locked: false });
    done(&mut again, BEA, &mut bea2, Action::Grab { id: piece });
    laws_hold(&mut again);
}

fn laws_hold(world: &mut World) {
    if let Err(e) = laws::world_graph(world).unwrap() {
        panic!("the world graph breaks a law: {e}");
    }
}
