//! R6 (`WORLD_PLAN.md`): plots held while building. Two players each build a hut a few metres apart,
//! and neither can spoil the other's without leave: what each way of changing the world does at the
//! edge of another's plot, what leave allows, how long a plot is kept, and who may end one.

use std::path::PathBuf;

use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, Actor, MOST_STAKE, MOST_TICKS, Outcome, STAKED_FOR, SculptTarget, TICK_HZ, World, stake_at};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::rules::{AreaPolicy, RolePolicy};
use plateau_engine::{Limits, Material};

const PERSON: f32 = 1.7;
const ANN: &str = "ann";
const BEA: &str = "bea";
const CAL: &str = "cal";
const LOG: &str = "elements/modules/log.wasm";
const TREE: &str = "elements/modules/tree.wasm";
const LANTERN: &str = "elements/modules/lantern.wasm";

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

/// A plot staked about wherever its player stands (`act`).
fn here() -> Action {
    Action::Stake { at: [f32::NAN; 3], half: 0.0 }
}

fn act(world: &mut World, who: &str, body: &mut Body, action: Action) -> Outcome {
    let action = if matches!(action, Action::Stake { at, .. } if at[0].is_nan()) { stake_at(body, None) } else { action };
    world.apply_settled(Actor { id: who, body }, action)
}

fn done(world: &mut World, who: &str, body: &mut Body, action: Action) -> Vec<u32> {
    match act(world, who, body, action.clone()) {
        Outcome::Done(s) => s.added,
        other => panic!("{who}: {action:?}: {other:?}"),
    }
}

fn kept_out(world: &mut World, who: &str, body: &mut Body, action: Action, whose: &str) {
    match act(world, who, body, action.clone()) {
        Outcome::Denied(why) => assert!(why.contains(whose) && why.contains("plot"), "{action:?}: {why}"),
        other => panic!("{who} may: {action:?}: {other:?}"),
    }
}

fn stands(world: &mut World, x: f64, z: f64) -> Body {
    Body::standing(&mut world.combined(), [x, 40.0, z], PERSON).unwrap()
}

fn ground(world: &mut World, x: f32, z: f32) -> [f32; 3] {
    [x, stands(world, x as f64, z as f64).feet[1] as f32, z]
}

fn place(module: &str, pos: [f32; 3]) -> Action {
    Action::Place { module: module.into(), pos, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: Vec::new() }
}

/// A wall of a hut: earth, added where `at` is.
fn wall(at: [f32; 3]) -> Action {
    let edit = Edit::add(Shape::Box { half: [1.0, 0.8, 0.2], round: 0.05 }, at, 0.0, Material::Soil, PERSON);
    Action::Sculpt { edit, hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }
}

fn dig(at: [f32; 3], radius: f32) -> Action {
    Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius }, at, 0.1, None, PERSON), hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }
}

/// The world's clock run `seconds`.
fn pass(world: &mut World, seconds: f32) {
    let mut body = world.players.values().next().unwrap().clone();
    let who = world.players.keys().next().unwrap().clone();
    for _ in 0..(seconds * TICK_HZ) as u32 / MOST_TICKS {
        world.apply(Actor { id: &who, body: &mut body }, Action::Tick { ticks: MOST_TICKS });
    }
}

/// The plan's "done when", in one process: two huts a few metres apart, neither spoilt without leave.
#[test]
fn two_huts_side_by_side_and_neither_spoils_the_others() {
    let mut world = garden();
    let (mut ann, mut bea) = (stands(&mut world, 37.0, 48.0), stands(&mut world, 46.0, 48.0));
    done(&mut world, ANN, &mut ann, here());
    done(&mut world, BEA, &mut bea, here());

    // Each builds in their own plot.
    let mut theirs = Vec::new();
    for (who, body, x) in [(ANN, &mut ann, 37.0), (BEA, &mut bea, 46.0)] {
        for dz in [-1.5, 1.5] {
            let at = ground(&mut world, x, 46.0 + dz);
            done(&mut world, who, body, wall(at));
        }
        let at = ground(&mut world, x, 49.5);
        theirs.push(done(&mut world, who, body, place(LANTERN, at))[0]);
        let at = ground(&mut world, x, 51.0);
        theirs.push(done(&mut world, who, body, place(LOG, at))[0]);
    }
    let [anns_lantern, anns_log, ..] = theirs[..] else { unreachable!() };

    // Bea, come over to ann's, changes nothing of hers, whichever way she tries; though the land's
    // rules would let her (`RolePolicy::full`).
    let (hash, before) = (world.edits.len(), world.placed.clone());
    let mut over = stands(&mut world, 40.0, 49.0);
    let hut = ground(&mut world, 37.0, 46.0);
    let on_the_lantern = world.find(anns_lantern).unwrap().pos;
    let dir = [1.0, 0.0, 0.0];
    for action in [
        dig(hut, 0.5),
        wall(hut),
        place(LANTERN, hut),
        Action::Remove { id: anns_lantern },
        Action::Grab { id: anns_log },
        Action::Cut { id: anns_log, hit: world.find(anns_log).unwrap().pos, dir, tool: Tool::All, material: Some(Material::Wood) },
        Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.2 }, on_the_lantern, 0.02, None, PERSON), hit: on_the_lantern, tool: Tool::All, target: SculptTarget::Element(anns_lantern) },
    ] {
        kept_out(&mut world, BEA, &mut over, action, ANN);
    }
    // Nor cal, whose land it is.
    let mut cal = stands(&mut world, 41.5, 44.0);
    kept_out(&mut world, CAL, &mut cal, dig(hut, 0.5), ANN);
    assert_eq!((world.edits.len(), &world.placed), (hash, &before), "nothing of it happened");
    // Dug from outside, reaching in, it is dug about her plot (V: a brush carves about what it may
    // not reach into): nothing in it is changed, and bea can undo and redo her own spared dig.
    let plot = world.stake_of(ANN).cloned().expect("ann's plot");
    done(&mut world, BEA, &mut over, dig([41.4, hut[1], 48.0], 0.6));
    let spare = world.to_save().edits.last().and_then(|e| e.spare).expect("the stroke spares ann's plot");
    assert!(spare.holds(plot.lo, plot.hi), "{spare:?} holds {plot:?}");
    done(&mut world, BEA, &mut over, Action::Undo);
    assert_eq!(world.edits.len(), hash, "bea undoes her spared dig beside ann's plot");
    done(&mut world, BEA, &mut over, Action::Redo);
    assert_eq!(world.edits.len(), hash + 1, "bea redoes her spared dig beside ann's plot");
    // She walks in, and may press what is there.
    let at = over.feet.map(|c| c as f32);
    assert!(act(&mut world, BEA, &mut over, Action::Interact { at }).is_done());
    // Her own she carries in no further than the edge, and takes up again where it lies.
    let own = theirs[3];
    done(&mut world, BEA, &mut bea, Action::Grab { id: own });
    kept_out(&mut world, BEA, &mut bea, Action::Drop { pos: hut, rot: [0.0, 0.0, 0.0, 1.0] }, ANN);
    done(&mut world, BEA, &mut bea, Action::Return);

    // With ann's leave she builds there; without it again, not.
    done(&mut world, ANN, &mut ann, Action::Welcome { who: BEA.into(), may: true });
    let at = ground(&mut world, 38.5, 48.0);
    let gift = done(&mut world, BEA, &mut over, place(LANTERN, at))[0];
    done(&mut world, ANN, &mut ann, Action::Welcome { who: BEA.into(), may: false });
    kept_out(&mut world, BEA, &mut over, dig(hut, 0.5), ANN);
    // What she put there is still hers to take.
    done(&mut world, BEA, &mut over, Action::Remove { id: gift });
}

/// A tree just outside a plot is not felled into it; the other way it may be.
#[test]
fn no_tree_is_felled_into_anothers_plot() {
    let mut world = garden();
    let (mut ann, mut bea) = (stands(&mut world, 37.0, 48.0), stands(&mut world, 46.5, 48.0));
    let at = ground(&mut world, 45.0, 48.0);
    let tree = done(&mut world, BEA, &mut bea, place(TREE, at))[0];
    done(&mut world, ANN, &mut ann, here());
    let hit = [at[0], at[1] + 1.0, at[2]];
    let cut = |x: f32| Action::Cut { id: tree, hit, dir: [x, 0.0, 0.0], tool: Tool::All, material: Some(Material::Wood) };
    kept_out(&mut world, BEA, &mut bea, cut(-1.0), ANN);
    done(&mut world, BEA, &mut bea, cut(1.0));
}

/// A plot is kept while one builds and a while after, and lapses then; it ends sooner if let go, or if
/// the land's owner ends it.
#[test]
fn a_plot_lapses_when_no_one_builds_in_it() {
    let mut world = garden();
    let (mut ann, mut bea, mut cal) = (stands(&mut world, 37.0, 48.0), stands(&mut world, 46.0, 48.0), stands(&mut world, 41.5, 44.0));
    for (who, body) in [(BEA, &mut bea), (CAL, &mut cal)] {
        done(&mut world, who, body, Action::Join);
    }
    done(&mut world, ANN, &mut ann, here());
    let hut = ground(&mut world, 37.0, 46.0);
    pass(&mut world, STAKED_FOR as f32 - 30.0);
    kept_out(&mut world, BEA, &mut bea, dig(hut, 0.3), ANN);
    done(&mut world, ANN, &mut ann, wall(hut));
    pass(&mut world, STAKED_FOR as f32 - 30.0);
    kept_out(&mut world, BEA, &mut bea, dig(hut, 0.3), ANN);
    // Gone from the world, she has it still: her connection may be back in a moment.
    done(&mut world, ANN, &mut ann, Action::Depart);
    kept_out(&mut world, BEA, &mut bea, dig(hut, 0.3), ANN);
    pass(&mut world, 31.0);
    assert!(world.stakes().next().is_none());
    done(&mut world, BEA, &mut bea, dig(hut, 0.3));

    done(&mut world, ANN, &mut ann, here());
    let end = || Action::Unstake { whose: Some(ANN.into()) };
    kept_out(&mut world, BEA, &mut bea, end(), ANN);
    done(&mut world, CAL, &mut cal, end());
    done(&mut world, BEA, &mut bea, dig(hut, 0.35));
    done(&mut world, ANN, &mut ann, here());
    done(&mut world, ANN, &mut ann, Action::Unstake { whose: None });
    done(&mut world, BEA, &mut bea, dig(hut, 0.4));
}

/// What may not be held: another's plot, ground about another's things, land one may not build on,
/// ground far off, more than there is leave for.
#[test]
fn no_plot_takes_what_is_anothers() {
    let mut world = garden();
    let (mut ann, mut bea) = (stands(&mut world, 37.0, 48.0), stands(&mut world, 40.0, 48.0));
    done(&mut world, ANN, &mut ann, here());
    kept_out(&mut world, BEA, &mut bea, here(), ANN);
    done(&mut world, ANN, &mut ann, Action::Unstake { whose: None });
    let at = ground(&mut world, 38.0, 47.0);
    let log = done(&mut world, ANN, &mut ann, place(LOG, at))[0];
    kept_out(&mut world, BEA, &mut bea, here(), ANN);
    done(&mut world, ANN, &mut ann, Action::Remove { id: log });
    let wide = stake_at(&bea, Some(1000.0));
    done(&mut world, BEA, &mut bea, wide);
    assert_eq!(world.stake_of(BEA).unwrap().half(), MOST_STAKE * PERSON);
    // Undone over there, ann's log would come back into bea's plot.
    kept_out(&mut world, ANN, &mut ann, Action::Undo, BEA);
    done(&mut world, BEA, &mut bea, Action::Unstake { whose: None });
    done(&mut world, ANN, &mut ann, Action::Undo);
    assert!(world.find(log).is_some());

    let far = Action::Stake { at: [bea.feet[0] as f32 + 30.0, bea.feet[1] as f32, bea.feet[2] as f32], half: 4.0 };
    assert!(matches!(act(&mut world, BEA, &mut bea, far), Outcome::Denied(_)));
    world.rules.set_area(AreaPolicy::owned([0, 0], CAL));
    assert!(matches!(act(&mut world, BEA, &mut bea, here()), Outcome::Denied(_)));
}

/// What a script tells one player, whoever stands near hears too.
#[test]
fn what_is_said_is_heard_by_those_near() {
    use plateau_engine::live::Gaze;
    let mut world = garden();
    let mut ann = stands(&mut world, 38.0, 51.4);
    let (mut bea, mut cal) = (stands(&mut world, 41.0, 53.0), stands(&mut world, 56.0, 53.0));
    for (who, body) in [(ANN, &mut ann), (BEA, &mut bea), (CAL, &mut cal)] {
        done(&mut world, who, body, Action::Join);
    }
    let at = ground(&mut world, 38.0, 50.0);
    let door = done(&mut world, ANN, &mut ann, place("elements/modules/hobbit-door.wasm", at))[0];
    world.take_changes();
    act(&mut world, ANN, &mut ann, Action::Press { gaze: Gaze { look: [0.0, 0.0, -1.0], aim: [38.0, 1.0, 50.0], hit: (door, 1), using: true } });
    let mut heard: Vec<(String, String)> = world.take_changes().told.into_iter().map(|t| (t.player, t.said.unwrap())).collect();
    heard.sort();
    assert_eq!(heard.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), [ANN, BEA], "{heard:?}");
    assert_eq!(heard[0].1, heard[1].1);
}

/// `world`, saved and opened again: as a server is that was started again.
fn opened_again(world: &mut World) -> World {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("stakes-{:?}.plateau", std::thread::current().id()).replace(['(', ')'], ""));
    world.save(&path).unwrap();
    let again = open(WorldSave::load(&path).unwrap());
    std::fs::remove_file(&path).unwrap();
    again
}

/// G66: a plot, whom its player let into it, and how long it has are there when the world is opened
/// again. One held for a while lapses when it would have; one for good does not, until it is let go.
#[test]
fn a_plot_is_there_when_the_world_is_opened_again() {
    let mut world = garden();
    let (mut ann, mut bea, mut cal) = (stands(&mut world, 37.0, 48.0), stands(&mut world, 46.0, 48.0), stands(&mut world, 41.5, 40.0));
    for (who, body) in [(ANN, &mut ann), (BEA, &mut bea), (CAL, &mut cal)] {
        done(&mut world, who, body, Action::Join);
    }
    done(&mut world, ANN, &mut ann, here());
    done(&mut world, BEA, &mut bea, here());
    done(&mut world, ANN, &mut ann, Action::Welcome { who: CAL.into(), may: true });
    done(&mut world, ANN, &mut ann, Action::Fence);
    assert!(matches!(act(&mut world, ANN, &mut ann, Action::Fence), Outcome::Unchanged(_)));
    pass(&mut world, 100.0);
    let left = world.stake_left(world.stake_of(BEA).unwrap()).unwrap();
    assert!((left - (STAKED_FOR as f32 - 100.0)).abs() < 1.0, "{left}");

    let mut world = opened_again(&mut world);
    let (anns, beas) = (ground(&mut world, 37.0, 46.0), ground(&mut world, 46.0, 46.0));
    assert_eq!(world.stake_left(world.stake_of(BEA).unwrap()), Some(left));
    kept_out(&mut world, BEA, &mut bea, dig(anns, 0.3), ANN);
    kept_out(&mut world, ANN, &mut ann, dig(beas, 0.3), BEA);
    let mut over = stands(&mut world, 38.0, 48.0);
    done(&mut world, CAL, &mut over, dig(anns, 0.3));

    // Long after, only what is held for good is held.
    pass(&mut world, STAKED_FOR as f32 + 10.0);
    done(&mut world, ANN, &mut ann, dig(beas, 0.3));
    let mut world = opened_again(&mut world);
    kept_out(&mut world, BEA, &mut bea, dig(anns, 0.35), ANN);
    // It is let go from within it, and by no one but her or whose the land is.
    let mut away = stands(&mut world, 50.0, 40.0);
    assert!(matches!(act(&mut world, ANN, &mut away, Action::Unstake { whose: None }), Outcome::Unchanged(_)));
    let mut within = stands(&mut world, 37.0, 48.0);
    kept_out(&mut world, BEA, &mut within, Action::Unstake { whose: Some(ANN.into()) }, ANN);
    done(&mut world, ANN, &mut ann, Action::Unstake { whose: None });
    done(&mut world, BEA, &mut bea, dig(anns, 0.4));
}

/// Beside the plots held for good one holds another while one builds; so many for good, and no more.
#[test]
fn a_few_plots_are_held_for_good_and_one_while_building() {
    use plateau_engine::live::MOST_FENCED;
    let mut world = garden();
    let mut at: Vec<Body> = (0..=MOST_FENCED).map(|i| stands(&mut world, 22.0 + 4.0 * i as f64, 40.0)).collect();
    let small = |b: &Body| stake_at(b, Some(1.75));
    for b in &mut at[..MOST_FENCED] {
        done(&mut world, ANN, b, small(b));
        done(&mut world, ANN, b, Action::Fence);
    }
    let last = &mut at[MOST_FENCED];
    done(&mut world, ANN, last, small(last));
    assert!(matches!(act(&mut world, ANN, last, Action::Fence), Outcome::Denied(_)));
    assert_eq!(world.stakes_of(ANN).count(), MOST_FENCED + 1);
    // Staked again within one held for good, it is that one, larger or smaller, and still for good.
    let first = &mut at[0];
    done(&mut world, ANN, first, stake_at(first, Some(1.9)));
    assert_eq!(world.stakes_of(ANN).filter(|s| s.is_for_good()).count(), MOST_FENCED);
    assert!((world.stake_meant(ANN, at[0].feet).unwrap().half() - 1.9).abs() < 1e-3);
    // Not over another of one's own.
    let wide = stake_at(&at[0], Some(6.0));
    assert!(matches!(act(&mut world, ANN, &mut at[0], wide), Outcome::Denied(_)));
}

/// G67: who comes back stands where they last stood, as tall as they were; if someone built there
/// meanwhile, as near to it as there is room.
#[test]
fn who_comes_back_stands_where_they_last_stood() {
    let mut world = garden();
    let mut ann = stands(&mut world, 37.0, 48.0);
    let mut bea = Body { yaw: 1.25, ..Body::standing(&mut world.combined(), [44.0, 40.0, 48.0], 0.017).unwrap() };
    done(&mut world, ANN, &mut ann, Action::Join);
    done(&mut world, BEA, &mut bea, Action::Join);
    assert!(world.back_where_they_stood(CAL).is_none(), "never here");
    // One left before the world was saved, one was still in it.
    done(&mut world, ANN, &mut ann, Action::Depart);
    let mut world = opened_again(&mut world);
    let back = world.back_where_they_stood(ANN).expect("room where she stood");
    assert_eq!((back.feet, back.yaw, back.size), (ann.feet, ann.yaw, ann.size));
    let back = world.back_where_they_stood(BEA).expect("room where she stood");
    assert_eq!((back.feet, back.yaw, back.size), (bea.feet, bea.yaw, bea.size));

    // A block of stone about where ann stood: beside it, or on it.
    let mut cal = stands(&mut world, 37.0, 52.0);
    let feet = ann.feet.map(|c| c as f32);
    let block = Edit::add(Shape::Box { half: [1.0, 1.2, 1.0], round: 0.05 }, [feet[0], feet[1] + 1.0, feet[2]], 0.0, Material::Stone, PERSON);
    done(&mut world, CAL, &mut cal, Action::Sculpt { edit: block, hit: feet, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } });
    let back = world.back_where_they_stood(ANN).expect("room beside it");
    let off = (0..3).map(|k| (back.feet[k] - ann.feet[k]).powi(2)).sum::<f64>().sqrt();
    assert!(back.is_clear(&mut world.combined()).unwrap() && (1.0..3.5).contains(&off), "{off} m off");
}
