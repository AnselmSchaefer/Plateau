//! V (`WORLD_PLAN.md`): land and what stands on it. A tile's owners set its mode, which holds for
//! them and whom they give roles, and only for what lies wholly in it. Another's thing on one's land
//! is not taken away outright: its owner is given notice, and once that runs out it is sent back to
//! them, kept aside until they put it down again. Wilderness joined to the world is claimed as it
//! stands, within a quota, and goes back to the wilderness if the rule book says unused tiles lapse.
//! A river's channel and a path stay passable on owned land too.

use std::path::PathBuf;

use plateau_engine::body::Body;
use plateau_engine::compose::PlacedElement;
use plateau_engine::edit::{Edit, SavedLandscape, SavedTile, Shape, WorldSave};
use plateau_engine::landscape::{Landscape, Shape as LandShape, Spec, way_nearest};
use plateau_engine::live::{Action, Actor, Land, Outcome, RuleChange, SculptTarget, TICK_HZ, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::rules::{AreaPolicy, RolePolicy};
use plateau_engine::{Limits, laws};

const PERSON: f32 = 1.7;
const ANN: &str = "ann";
const BEA: &str = "bea";
const CAL: &str = "cal";
const LOG: &str = "elements/modules/log.wasm";
const TREE: &str = "elements/modules/tree.wasm";
const HILL: &str = "elements/modules/hill.wasm";
const PILLAR: &str = "elements/modules/pillar.wasm";
const BOAT: &str = "elements/modules/boat.wasm";
const BRIDGE: &str = "elements/modules/bridge.wasm";
const GARDEN: Land = Land::Tile([0, 0]);

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn open(save: WorldSave) -> World {
    World::open(save, None, &root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

/// The same world, saved and opened again.
fn reopened(world: &World) -> World {
    let text = world.to_save().to_text();
    open(WorldSave::from_text(&text).expect("what it wrote"))
}

/// The walled garden, cal's, in `mode`; everyone else may do there what `visitors` gives.
fn garden_save(mode: WorldMode, visitors: RolePolicy) -> WorldSave {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save.mode = mode;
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

fn place(module: &str, at: [f32; 3]) -> Action {
    Action::Place { module: module.into(), pos: at, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: Vec::new() }
}

fn dig(at: [f32; 3]) -> Action {
    Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 0.4 }, at, 0.05, None, PERSON), hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }
}

fn rule(change: RuleChange) -> Action {
    Action::Rule { land: GARDEN, change }
}

/// The world's clock run on by `seconds`, as playing it would.
fn wait(world: &mut World, who: &str, body: &mut Body, seconds: f32) {
    world.clock += (seconds * TICK_HZ) as u64;
    act(world, who, body, Action::Tick { ticks: 1 });
}

fn laws_hold(world: &mut World) {
    if let Err(e) = laws::world_graph(world).unwrap() {
        panic!("the world graph breaks a law: {e}");
    }
}

/// cal sets the garden in workshop mode in a world played in world mode: there they dig with the
/// workshop's tool, and whom they give a role does; a visitor builds as the world does, and a stroke
/// across the garden's edge is the world's. Only its owner sets it, on a tile, and it is kept.
#[test]
fn a_tiles_owner_sets_its_mode() {
    let mut world = open(garden_save(WorldMode::World, RolePolicy::builder()));
    let [mut ann, mut bea, mut cal] = three(&mut world);
    let lawn = ann.feet[1] as f32;
    let spot = |x: f32| [x, lawn, 52.0];

    refused(&mut world, CAL, &mut cal, dig(spot(42.0)), "only available in workshop mode");
    refused(&mut world, ANN, &mut ann, rule(RuleChange::Mode(Some(WorldMode::Workshop))), "only its owners");
    done(&mut world, CAL, &mut cal, rule(RuleChange::Mode(Some(WorldMode::Workshop))));
    unchanged(&mut world, CAL, &mut cal, rule(RuleChange::Mode(Some(WorldMode::Workshop))));
    assert_eq!(world.mode, WorldMode::World, "the world's mode is the world's");

    done(&mut world, CAL, &mut cal, dig(spot(42.0)));
    assert_eq!(world.edits.edits().last().unwrap().mode, WorldMode::Workshop, "the edit keeps the mode it was made in");
    // A visitor builds as the world does.
    assert_eq!(world.mode_where(BEA, spot(40.0)), WorldMode::World);
    refused(&mut world, BEA, &mut bea, dig(spot(40.0)), "only available in workshop mode");
    // Given a role, as the owner does.
    done(&mut world, CAL, &mut cal, rule(RuleChange::Role { name: "digger".into(), policy: Some(RolePolicy::builder()) }));
    done(&mut world, CAL, &mut cal, rule(RuleChange::Member { role: "digger".into(), who: ANN.into(), may: true }));
    assert_eq!(world.mode_where(ANN, spot(38.0)), WorldMode::Workshop);
    done(&mut world, ANN, &mut ann, dig(spot(38.0)));
    // What reaches beyond the garden's edge is built as the world builds.
    assert_eq!(world.mode_at(CAL, [63.0, lawn, 10.0], [65.0, lawn, 10.0]), WorldMode::World);
    assert_eq!(world.mode_at(CAL, [62.0, lawn, 10.0], [63.5, lawn, 10.0]), WorldMode::Workshop);

    // Kept: opened again, it is so still.
    let again = reopened(&world);
    assert_eq!(again.rules, world.rules);
    assert_eq!(again.mode_where(CAL, spot(42.0)), WorldMode::Workshop);
    assert_eq!(again.mode_where(BEA, spot(42.0)), WorldMode::World);

    // Set back, the world's mode holds there.
    done(&mut world, CAL, &mut cal, rule(RuleChange::Mode(None)));
    assert_eq!(world.mode_where(CAL, spot(42.0)), WorldMode::World);
    laws_hold(&mut world);
}

/// ann places a log in cal's public garden. cal does not take it away outright: they give notice,
/// and once it has run out send it back to ann, who puts it down again where she may. The notice
/// and what was sent back are kept in the save; sending back is undone and redone as any change.
#[test]
fn the_lands_owner_sends_anothers_thing_back_after_notice() {
    let mut world = open(garden_save(WorldMode::Workshop, RolePolicy::builder()));
    let [mut ann, mut bea, mut cal] = three(&mut world);
    let lawn = ann.feet[1] as f32;
    let log = done(&mut world, ANN, &mut ann, place(LOG, [40.0, lawn + 0.3, 52.0]))[0];

    // Not outright, by no one but its owner.
    refused(&mut world, CAL, &mut cal, Action::Remove { id: log }, "give notice");
    refused(&mut world, BEA, &mut bea, Action::Remove { id: log }, "only they take it away");
    refused(&mut world, CAL, &mut cal, Action::SendBack { id: log }, "give notice");
    // Notice is given on one's own land only, on another's thing.
    refused(&mut world, BEA, &mut bea, Action::Notice { id: log, given: true }, "not on land of yours");
    unchanged(&mut world, ANN, &mut ann, Action::Notice { id: log, given: true });
    done(&mut world, CAL, &mut cal, Action::Notice { id: log, given: true });
    unchanged(&mut world, CAL, &mut cal, Action::Notice { id: log, given: true });
    let told = world.notices_to(ANN);
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!((told[0].0, told[0].1.as_str()), (log, CAL));
    assert!((told[0].2 - 600.0).abs() < 1.0, "ten minutes, unless the rule book says otherwise: {told:?}");
    refused(&mut world, CAL, &mut cal, Action::SendBack { id: log }, "runs 10 min more");

    // Kept: opened again, with the time it had left.
    wait(&mut world, CAL, &mut cal, 240.0);
    let mut again = reopened(&world);
    let told = again.notices_to(ANN);
    assert!(told.len() == 1 && (told[0].2 - 360.0).abs() < 1.0, "{told:?}");
    let [_, _, mut cal2] = three(&mut again);
    refused(&mut again, CAL, &mut cal2, Action::SendBack { id: log }, "runs 6 min more");

    // Run out: sent back, kept aside for ann.
    wait(&mut world, CAL, &mut cal, 400.0);
    done(&mut world, CAL, &mut cal, Action::SendBack { id: log });
    assert!(world.find(log).is_none() && world.notices_to(ANN).is_empty());
    assert_eq!(world.returned_to(ANN).iter().map(|p| p.id).collect::<Vec<_>>(), vec![log]);
    // Undone and redone as any change.
    done(&mut world, CAL, &mut cal, Action::Undo);
    assert!(world.find(log).is_some() && world.returned_to(ANN).is_empty());
    done(&mut world, CAL, &mut cal, Action::Redo);
    assert!(world.find(log).is_none() && world.returned_to(ANN).len() == 1);

    // Kept: what was sent back is in the save.
    let again = reopened(&world);
    assert_eq!(again.returned_to(ANN).len(), 1);

    // Only ann puts it back, where placing it would be allowed.
    refused(&mut world, BEA, &mut bea, Action::PutBack { id: log, pos: [44.0, lawn + 0.3, 56.0], yaw: 0.0 }, "nothing of that");
    done(&mut world, ANN, &mut ann, Action::PutBack { id: log, pos: [36.0, lawn + 0.3, 56.0], yaw: 1.0 });
    assert_eq!(world.owner_of(log), Some(ANN));
    assert!(world.returned_to(ANN).is_empty());
    let at = world.find(log).unwrap().pos;
    assert!((at[0] - 36.0).abs() < 0.5 && (at[2] - 56.0).abs() < 0.5, "{at:?}");
    // Its owner takes it away as they like.
    done(&mut world, ANN, &mut ann, Action::Remove { id: log });
    laws_hold(&mut world);
}

/// A landscape with a river, written beside the tests; one tile of it the world's, with the river
/// running through its middle; and a dry, flat spot on that tile, away from every route.
struct Wild {
    save: WorldSave,
    tile: [i32; 2],
    river: [f32; 3],
    /// The river's width there, and which way it runs (a unit `(x, z)`).
    width: f32,
    along: [f32; 2],
    /// How high the banks either side of `river` are (the higher).
    bank: f32,
    dry: [f32; 3],
    path: PathBuf,
}

fn wild(name: &str) -> Wild {
    wild_by(name, 3.0..f32::MAX)
}

/// As `wild`, by a river as wide as `widths`.
fn wild_by(name: &str, widths: std::ops::Range<f32>) -> Wild {
    let land = Landscape::make(Spec { seed: 7, reach: 16, shape: LandShape::Mainland });
    let inside = |x: f32, z: f32, margin: f32| (margin..64.0 - margin).contains(&x.rem_euclid(64.0)) && (margin..64.0 - margin).contains(&z.rem_euclid(64.0));
    let tile_of = |x: f32, z: f32| [(x / 64.0).floor() as i32, (z / 64.0).floor() as i32];
    let (river, width, along) = land
        .courses
        .iter()
        .filter(|c| widths.contains(&c.width))
        .flat_map(|c| c.points.windows(2).map(move |w| (w[0], c.width, [w[1][0] - w[0][0], w[1][1] - w[0][1]])))
        .find(|(p, ..)| inside(p[0], p[1], 20.0) && land.holds_tile(tile_of(p[0], p[1])) && land.holds_tile([tile_of(p[0], p[1])[0] + 3, tile_of(p[0], p[1])[1]]))
        .expect("a river through the middle of a tile");
    let run = (along[0] * along[0] + along[1] * along[1]).sqrt();
    let along = [along[0] / run, along[1] / run];
    let out = 0.5 * width + 1.5;
    let bank = land.height(river[0] - along[1] * out, river[1] + along[0] * out).max(land.height(river[0] + along[1] * out, river[1] - along[0] * out));
    let tile = tile_of(river[0], river[1]);
    let clear = |x: f32, z: f32| {
        land.courses.iter().all(|c| way_nearest(&c.points, x, z).0 > 0.5 * c.width + 12.0)
            && land.ways.iter().all(|w| way_nearest(&w.points, x, z).0 > 0.5 * w.width + 8.0)
            && land.height(x, z) > land.sea + 1.0
            && land.slope(x, z) < 0.15
    };
    let dry = (0..30 * 30)
        .map(|k| [tile[0] as f32 * 64.0 + 10.0 + 1.5 * (k % 30) as f32, tile[1] as f32 * 64.0 + 10.0 + 1.5 * (k / 30) as f32])
        .find(|&[x, z]| (0..9).all(|n| clear(x + 4.0 * (n % 3) as f32 - 4.0, z + 4.0 * (n / 3) as f32 - 4.0)))
        .expect("dry, flat ground in the river's tile");
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("land-{name}.landscape"));
    std::fs::write(&path, land.encode()).unwrap();
    let mut save = WorldSave::new("Land by a river", 7, Vec::new());
    save.mode = WorldMode::Workshop;
    save.tiles = vec![SavedTile { at: tile, module: "areas/modules/ground.wasm".into(), seed: 7 }];
    save.landscape = Some(SavedLandscape { path: path.to_string_lossy().into_owned(), sha256: land.hash(), spec: land.spec, wild: "areas/modules/ground.wasm".into() });
    Wild { save, tile, river, width, along, bank, dry: [dry[0], land.height(dry[0], dry[1]), dry[1]], path }
}

/// ann claims the world's tile as it stands, and the wild tiles beside it one by one: land joined
/// to land, within her quota, never beyond the landscape nor another's. Given back, a tile is the
/// wilderness again. bea's sapling on it stays hers.
#[test]
fn wilderness_joined_to_the_world_is_claimed_as_it_stands() {
    let mut w = wild("claim");
    w.save.rules.claims = Some(3);
    let mut world = open(w.save.clone());
    let [x, y, z] = w.dry;
    let mut ann = Body::standing(&mut world.combined(), [x as f64, y as f64 + 20.0, z as f64], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [(x + 3.0) as f64, y as f64 + 20.0, z as f64], PERSON).unwrap();
    done(&mut world, ANN, &mut ann, Action::Join);
    done(&mut world, BEA, &mut bea, Action::Join);
    let sapling = match act(&mut world, BEA, &mut bea, Action::Place { module: TREE.into(), pos: [x + 2.0, y, z + 2.0], yaw: 0.0, rot: None, scale: 0.3, fitted: false, opening: None, seed: Some(5), params: Vec::new() }) {
        Outcome::Done(s) => s.added[0],
        other => panic!("bea's sapling: {other:?}"),
    };
    let t = w.tile;
    let east = |n: i32| [t[0] + n, t[1]];

    refused(&mut world, ANN, &mut ann, Action::Claim { tile: east(2) }, "borders no land");
    refused(&mut world, ANN, &mut ann, Action::Claim { tile: [999, 999] }, "beyond the world");
    done(&mut world, ANN, &mut ann, Action::Claim { tile: t });
    unchanged(&mut world, ANN, &mut ann, Action::Claim { tile: t });
    refused(&mut world, BEA, &mut bea, Action::Claim { tile: t }, "ann's");
    assert!(!world.in_wilderness(w.dry), "ann's land is no wilderness");
    assert_eq!(world.owner_of(sapling), Some(BEA), "what stands on it stays its owner's");
    // Land joined to land she claimed.
    done(&mut world, ANN, &mut ann, Action::Claim { tile: east(1) });
    done(&mut world, ANN, &mut ann, Action::Claim { tile: east(2) });
    refused(&mut world, ANN, &mut ann, Action::Claim { tile: east(3) }, "as many as one may");
    assert_eq!(world.tiles_of(ANN), vec![t, east(1), east(2)]);
    // bea claims beyond it, joined to ann's.
    done(&mut world, BEA, &mut bea, Action::Claim { tile: east(3) });

    // Kept in the save.
    let again = reopened(&world);
    assert_eq!(again.tiles_of(ANN).len(), 3);
    assert_eq!(again.tiles_of(BEA), vec![east(3)]);

    // Given back: the wilderness again, the sapling bea's still.
    refused(&mut world, BEA, &mut bea, Action::Unclaim { tile: t }, "not yours");
    done(&mut world, ANN, &mut ann, Action::Unclaim { tile: t });
    assert!(world.rules.area_policy(t).is_none() && world.in_wilderness(w.dry));
    assert_eq!(world.owner_of(sapling), Some(BEA));
    laws_hold(&mut world);
    std::fs::remove_file(&w.path).ok();
}

/// Where the rule book says unused tiles lapse, a tile claimed and not built on goes back to the
/// wilderness; one built on is kept as long again. The time left is kept in the save.
#[test]
fn an_unused_claim_lapses() {
    let mut w = wild("lapse");
    w.save.rules.lapse = Some(60);
    let mut world = open(w.save.clone());
    let [x, y, z] = w.dry;
    let mut ann = Body::standing(&mut world.combined(), [x as f64, y as f64 + 20.0, z as f64], PERSON).unwrap();
    done(&mut world, ANN, &mut ann, Action::Join);
    let t = w.tile;
    let east = [t[0] + 1, t[1]];
    done(&mut world, ANN, &mut ann, Action::Claim { tile: t });
    done(&mut world, ANN, &mut ann, Action::Claim { tile: east });
    wait(&mut world, ANN, &mut ann, 40.0);
    // Built on, the first is kept; opened again, the time left is as it was.
    done(&mut world, ANN, &mut ann, place(LOG, [x, y + 0.3, z]));
    let mut again = reopened(&world);
    let mut ann2 = Body::standing(&mut again.combined(), [x as f64, y as f64 + 20.0, z as f64], PERSON).unwrap();
    done(&mut again, ANN, &mut ann2, Action::Join);
    for (world, body) in [(&mut world, &mut ann), (&mut again, &mut ann2)] {
        wait(world, ANN, body, 30.0);
        assert_eq!(world.tiles_of(ANN), vec![t], "the unused one lapsed, the used kept");
        wait(world, ANN, body, 40.0);
        assert!(world.tiles_of(ANN).is_empty(), "unused since, it lapsed too");
    }
    std::fs::remove_file(&w.path).ok();
}

/// On land of one's own the river's channel is kept clear as in the wilderness: its owner places
/// nothing in it nor raises the ground into it; beside it, they build as they like.
#[test]
fn a_river_stays_passable_on_owned_land() {
    let w = wild("river");
    let mut world = open(w.save.clone());
    let [x, y, z] = w.dry;
    let mut ann = Body::standing(&mut world.combined(), [x as f64, y as f64 + 20.0, z as f64], PERSON).unwrap();
    done(&mut world, ANN, &mut ann, Action::Join);
    done(&mut world, ANN, &mut ann, Action::Claim { tile: w.tile });
    let [rx, rz, level] = w.river;
    refused(&mut world, ANN, &mut ann, place(TREE, [rx, level - 0.3, rz]), "river's channel");
    // Nor a landform, nor what sinks; what floats is a craft on it (a boat, a log for a raft).
    refused(&mut world, ANN, &mut ann, place(HILL, [rx, level - 1.0, rz]), "river's channel");
    refused(&mut world, ANN, &mut ann, place(PILLAR, [rx, level - 0.3, rz]), "river's channel");
    done(&mut world, ANN, &mut ann, place(BOAT, [rx, level, rz]));
    done(&mut world, ANN, &mut ann, place(LOG, [rx + 0.5 * w.along[0] * 6.0, level, rz + 0.5 * w.along[1] * 6.0]));
    let at = [rx, level - 0.5, rz];
    let fill = Edit::add(Shape::Sphere { radius: 1.5 }, at, 0.1, plateau_engine::Material::Soil, PERSON);
    refused(&mut world, ANN, &mut ann, Action::Sculpt { edit: fill, hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }, "routes are kept passable");
    // Dug, and built beside it.
    done(&mut world, ANN, &mut ann, Action::Sculpt { edit: Edit::carve(Shape::Sphere { radius: 1.0 }, at, 0.1, None, PERSON), hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } });
    done(&mut world, ANN, &mut ann, place(TREE, [x, y, z]));
    done(&mut world, ANN, &mut ann, dig([x + 3.0, y, z + 3.0]));
    laws_hold(&mut world);
    std::fs::remove_file(&w.path).ok();
}

/// A tree bea locked stands in the river (it was there before routes were kept): anyone moves it
/// to the bank, locked or not, and nowhere is it in the way after. What is in no route's way is
/// not moved.
#[test]
fn what_stands_in_a_river_anyone_moves_aside() {
    let mut w = wild("clear");
    let [rx, rz, level] = w.river;
    let tree = PlacedElement {
        id: 1,
        module: TREE.into(),
        seed: 3,
        pos: [rx, level - 0.5, rz],
        yaw: 0.0,
        rot: None,
        scale: 1.0,
        stamp_size: PERSON,
        after_edits: 0,
        promoted: None,
        clips: Vec::new(), clip_limits: Vec::new(),
        local_edits: Vec::new(),
        part_edits: Vec::new(),
        author: Some(BEA.into()),
        params: Vec::new(),
        locked: true,
    };
    w.save.elements.push(tree);
    w.save.relations.push(plateau_engine::graph::Relation::owned_by(1, BEA));
    let mut world = open(w.save.clone());
    let [x, y, z] = w.dry;
    let mut ann = Body::standing(&mut world.combined(), [x as f64, y as f64 + 20.0, z as f64], PERSON).unwrap();
    done(&mut world, ANN, &mut ann, Action::Join);
    assert!(world.in_routes_way(1), "the tree stands in the river");
    refused(&mut world, ANN, &mut ann, Action::Grab { id: 1 }, "locked");
    done(&mut world, ANN, &mut ann, Action::Clear { id: 1 });
    assert!(!world.in_routes_way(1), "moved aside: {:?}", world.find(1).unwrap().pos);
    let at = world.find(1).unwrap().pos;
    let off = ((at[0] - rx).powi(2) + (at[2] - rz).powi(2)).sqrt();
    assert!(off > 0.5 * w.width && off < 0.5 * w.width + 12.0, "beside it, not far: {off} m off a river {} m wide", w.width);
    assert_eq!(world.owner_of(1), Some(BEA), "still bea's");
    unchanged(&mut world, ANN, &mut ann, Action::Clear { id: 1 });
    laws_hold(&mut world);
    std::fs::remove_file(&w.path).ok();
}

/// In the wilderness, a bridge ann lays across a river is everyone's crossing: she does not take
/// it up, undo it, cut it or take it away; it still counts against her quota.
#[test]
fn a_crossing_in_the_wilderness_is_everyones() {
    let w = wild("crossing");
    let mut world = open(w.save.clone());
    let [x, y, z] = w.dry;
    let mut ann = Body::standing(&mut world.combined(), [x as f64, y as f64 + 20.0, z as f64], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [(x + 3.0) as f64, y as f64 + 20.0, z as f64], PERSON).unwrap();
    done(&mut world, ANN, &mut ann, Action::Join);
    done(&mut world, BEA, &mut bea, Action::Join);
    let [rx, rz, level] = w.river;
    // Square across the river (the bridge spans along its own z), half as long again as it is
    // made (7.2 m), its ends on the banks.
    let yaw = (-w.along[1]).atan2(w.along[0]);
    let _ = level;
    let bridge = match act(&mut world, ANN, &mut ann, Action::Place { module: BRIDGE.into(), pos: [rx, w.bank, rz], yaw, rot: None, scale: 1.5, fitted: false, opening: None, seed: Some(5), params: Vec::new() }) {
        Outcome::Done(s) => s.added[0],
        other => panic!("the bridge across a river {} m wide: {other:?}", w.width),
    };
    refused(&mut world, ANN, &mut ann, Action::Remove { id: bridge }, "everyone's crossing");
    refused(&mut world, ANN, &mut ann, Action::Undo, "everyone's crossing");
    refused(&mut world, ANN, &mut ann, Action::Grab { id: bridge }, "everyone's crossing");
    let at = world.find(bridge).unwrap().pos;
    refused(&mut world, ANN, &mut ann, Action::Cut { id: bridge, hit: at, dir: [1.0, 0.0, 0.0], tool: Tool::All, material: None }, "everyone's crossing");
    assert_eq!(world.owner_of(bridge), Some(ANN), "it counts against her quota still");
    laws_hold(&mut world);
    std::fs::remove_file(&w.path).ok();
}

/// cal takes back bea's log from the garden: it is not destroyed but kept for bea, who puts it
/// down again.
#[test]
fn what_an_owner_takes_back_is_kept_for_its_maker() {
    let mut world = open(garden_save(WorldMode::Workshop, RolePolicy::builder()));
    let [mut ann, mut bea, mut cal] = three(&mut world);
    let lawn = ann.feet[1] as f32;
    let at = [42.0, lawn + 0.3, 52.0];
    let log = done(&mut world, BEA, &mut bea, place(LOG, at))[0];
    let on = world.find(log).unwrap().pos;
    done(&mut world, CAL, &mut cal, Action::TakeBack { at: on });
    assert!(world.find(log).is_none());
    assert_eq!(world.returned_to(BEA).iter().map(|p| p.id).collect::<Vec<_>>(), vec![log]);
    refused(&mut world, ANN, &mut ann, Action::PutBack { id: log, pos: at, yaw: 0.0 }, "nothing of that");
    done(&mut world, BEA, &mut bea, Action::PutBack { id: log, pos: [36.0, lawn + 0.3, 56.0], yaw: 0.0 });
    assert_eq!(world.owner_of(log), Some(BEA));
    laws_hold(&mut world);
}

/// cal makes ann an owner of the garden beside them: she changes its rule as cal does. Neither
/// puts the other out; each gives up their own share, but the last owner does not.
#[test]
fn an_owner_makes_another_owner_beside_them() {
    let mut world = open(garden_save(WorldMode::Workshop, RolePolicy::floor()));
    let [mut ann, mut bea, mut cal] = three(&mut world);
    let owner = |who: &str, may: bool| rule(RuleChange::Owner { who: who.into(), may });
    refused(&mut world, ANN, &mut ann, owner(ANN, true), "only its owners");
    done(&mut world, CAL, &mut cal, rule(RuleChange::Role { name: "builder".into(), policy: Some(RolePolicy::builder()) }));
    done(&mut world, CAL, &mut cal, rule(RuleChange::Member { role: "builder".into(), who: ANN.into(), may: true }));
    done(&mut world, CAL, &mut cal, owner(ANN, true));
    unchanged(&mut world, CAL, &mut cal, owner(ANN, true));
    assert!(!world.roles_of(GARDEN).unwrap()["builder"].members.contains(ANN), "an owner holds no role as well");
    done(&mut world, ANN, &mut ann, rule(RuleChange::Visitors(RolePolicy::builder())));
    assert_eq!(world.tiles_of(ANN), vec![[0, 0]]);
    refused(&mut world, ANN, &mut ann, owner(CAL, false), "only they give up");
    refused(&mut world, BEA, &mut bea, owner(BEA, true), "only its owners");
    // Kept in the save.
    assert_eq!(reopened(&world).rules, world.rules);
    done(&mut world, CAL, &mut cal, owner(CAL, false));
    refused(&mut world, ANN, &mut ann, owner(ANN, false), "only owner");
    assert_eq!(world.tiles_of(CAL), Vec::<[i32; 2]>::new());
    laws_hold(&mut world);
}

/// Quotas grow with play where the rule book says: one claim, and a quarter of the wilderness's
/// places more, for each `grow` seconds played. A claim costs material in world mode where the
/// rule book says, taken from the pack.
#[test]
fn quotas_grow_with_play_and_a_claim_may_cost() {
    let mut w = wild("grow");
    w.save.rules.claims = Some(1);
    w.save.rules.grow = Some(3600);
    w.save.rules.wild = Some(8);
    assert_eq!((w.save.rules.claim_quota(0), w.save.rules.claim_quota(7300)), (1, 3));
    assert_eq!((w.save.rules.wild_quota(0), w.save.rules.wild_quota(3600)), (8, 10));
    let t = w.tile;
    let east = [t[0] + 1, t[1]];
    // Played an hour: two tiles.
    w.save.played = vec![(ANN.into(), 3600.5)];
    let mut world = open(w.save.clone());
    assert_eq!(world.played(ANN), 3600);
    let [x, y, z] = w.dry;
    let mut ann = Body::standing(&mut world.combined(), [x as f64, y as f64 + 20.0, z as f64], PERSON).unwrap();
    done(&mut world, ANN, &mut ann, Action::Join);
    done(&mut world, ANN, &mut ann, Action::Claim { tile: t });
    done(&mut world, ANN, &mut ann, Action::Claim { tile: east });
    refused(&mut world, ANN, &mut ann, Action::Claim { tile: [t[0] + 2, t[1]] }, "grows with play");
    assert_eq!(reopened(&world).played(ANN), 3600, "kept in the save");

    // In world mode, with material counted, a claim costs 10 kg of stone.
    let mut w2 = wild("cost");
    w2.save.mode = WorldMode::World;
    w2.save.rules.economy = true;
    w2.save.rules.claim_cost = Some((plateau_engine::Material::Stone, 10));
    let mut world = open(WorldSave::from_text(&w2.save.to_text()).expect("the rule book reads back"));
    let mut ann = Body::standing(&mut world.combined(), [x as f64, y as f64 + 20.0, z as f64], PERSON).unwrap();
    done(&mut world, ANN, &mut ann, Action::Join);
    refused(&mut world, ANN, &mut ann, Action::Claim { tile: t }, "costs 10 kg of stone");
    let mut save = world.to_save();
    let mut pack = plateau_engine::Inventory::new();
    pack.kg[plateau_engine::Material::Stone as usize] = 25.0;
    save.inventories.insert(ANN.into(), pack);
    let mut world = open(save);
    done(&mut world, ANN, &mut ann, Action::Claim { tile: t });
    assert_eq!(world.inventory(ANN).get(plateau_engine::Material::Stone), 15.0);
    for p in [&w.path, &w2.path] {
        std::fs::remove_file(p).ok();
    }
}

