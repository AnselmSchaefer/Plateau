//! R1 (`WORLD_PLAN.md`): many hands, one process. Two scripted players build side by side in one
//! world: one carves a cave while the other places a bridge beside it; one carries a log while the
//! other flies the quadcopter over it. Each undoes only their own, wherever it is among the other's
//! changes, and is refused an undo another's change rests on; their joint log replays bit for bit,
//! and the laws hold throughout. In the wilderness (a landscape's land no one claimed), both walk,
//! fly and drive, each places a tree and picks their own up again; a carve, a water change, a cut
//! of a wild tree or of the other's, and a tree placed in a river's boat channel are refused.

use std::path::PathBuf;

use plateau_engine::body::{Body, Intent};
use plateau_engine::compose::euler_quat;
use plateau_engine::cut::placement_pos_for_aim;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, SculptTarget, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::rules::AreaPolicy;
use plateau_engine::{Inputs, Limits, laws};

const PERSON: f32 = 1.7;
const ANN: &str = "ann";
const BEA: &str = "bea";

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn open(save: WorldSave) -> World {
    World::open(save, None, &repo(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn act(world: &mut World, who: &str, body: &mut Body, a: Action) -> Outcome {
    world.apply_settled(Actor { id: who, body }, a)
}

fn done(world: &mut World, who: &str, body: &mut Body, a: Action) -> plateau_engine::live::Summary {
    let what = format!("{who}: {}", a.name());
    match act(world, who, body, a) {
        Outcome::Done(s) => s,
        other => panic!("{what}: {other:?}"),
    }
}

fn denied(o: Outcome) -> String {
    match o {
        Outcome::Denied(why) => why,
        other => panic!("not refused: {other:?}"),
    }
}

fn place(world: &mut World, who: &str, body: &mut Body, module: &str, pos: [f32; 3], yaw: f32) -> Outcome {
    place_scaled(world, who, body, module, pos, yaw, 1.0)
}

fn place_scaled(world: &mut World, who: &str, body: &mut Body, module: &str, pos: [f32; 3], yaw: f32, scale: f32) -> Outcome {
    act(world, who, body, Action::Place { module: module.into(), pos, yaw, rot: None, scale, fitted: false, opening: None, seed: Some(5), params: Vec::new() })
}

fn placed(world: &mut World, who: &str, body: &mut Body, module: &str, pos: [f32; 3], yaw: f32) -> u32 {
    match place(world, who, body, module, pos, yaw) {
        Outcome::Done(s) => s.added[0],
        other => panic!("{who} placing {module}: {other:?}"),
    }
}

fn carve(world: &mut World, who: &str, body: &mut Body, at: [f32; 3], radius: f32) -> Outcome {
    let edit = Edit::carve(Shape::Sphere { radius }, at, 0.1, None, PERSON);
    act(world, who, body, Action::Sculpt { edit, hit: at, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } })
}

/// Sets down what `who` carries on the ground at `(x, z)`.
fn put_down(world: &mut World, who: &str, body: &mut Body, x: f32, z: f32) -> Outcome {
    let id = world.held_by(who).expect("carrying").id;
    let phys = world.physics_of(id).unwrap();
    let rot = euler_quat(0.0, 0.0, 0.0);
    let y = Body::standing(&mut world.combined(), [x as f64, 40.0, z as f64], PERSON).unwrap().feet[1] as f32;
    let at = placement_pos_for_aim(&phys, [x, y, z], rot, 1.0);
    act(world, who, body, Action::Drop { pos: at, rot })
}

/// Works the copter `who` sits in with `axes` and runs the world's clock a sixtieth of a second,
/// `n` times, as `who`'s window does (its controller is told the time by the clock).
fn fly(world: &mut World, who: &str, body: &mut Body, copter: u32, n: u32, axes: [f32; 3]) {
    for _ in 0..n {
        let w = world.apply(Actor { id: who, body }, Action::Work { id: copter, control: 0, inputs: Inputs { control: 0, axes: axes.to_vec(), buttons: 0 }, dt: 1.0 / 60.0 });
        assert!(w.is_done(), "{who} working the copter: {w:?}");
        world.tick(1.0 / 60.0, Actor { id: who, body: &mut *body }, &plateau_engine::PlayerState::default(), 0, 0);
    }
}

fn laws_hold(world: &mut World) {
    if let Err(e) = laws::world_graph(world).unwrap() {
        panic!("{e}");
    }
}

fn centres(world: &World) -> Vec<[f32; 3]> {
    world.edits.edits().iter().map(|e| e.center).collect()
}

/// The walled garden, ann's, bea building in it: a claimed tile, so not wilderness.
fn garden() -> WorldSave {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save.mode = WorldMode::Workshop;
    save.rules.set_area(AreaPolicy::owned([0, 0], ANN).with_role("builder", plateau_engine::rules::RolePolicy::builder(), &[BEA]));
    save
}

#[test]
fn two_players_build_side_by_side_and_each_undoes_only_their_own() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("shared-replay");
    std::fs::create_dir_all(&dir).unwrap();
    let log_path = dir.join("session.jsonl");
    let _ = std::fs::remove_file(&log_path);
    let start = garden();
    let mut world = open(start.clone());
    world.set_log(Some(ActionLog::create(&log_path).unwrap()));
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 50.0], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [44.0, 40.0, 50.0], PERSON).unwrap();

    // Ann carves a cave into the lawn, in two strokes; bea places a bridge beside it, and carves a
    // pit of her own away from both.
    let (a1, a2, b1) = ([38.0, 0.0, 44.0], [38.8, -0.2, 44.0], [28.0, 0.0, 48.0]);
    assert!(carve(&mut world, ANN, &mut ann, a1, 0.7).is_done());
    assert!(carve(&mut world, ANN, &mut ann, a2, 0.7).is_done());
    let bridge = placed(&mut world, BEA, &mut bea, "elements/modules/bridge.wasm", [46.0, 0.0, 44.0], 0.0);
    assert!(carve(&mut world, BEA, &mut bea, b1, 0.6).is_done());
    laws_hold(&mut world);

    // Ann carries a log while bea flies the quadcopter up over her.
    let log = placed(&mut world, ANN, &mut ann, "elements/modules/log.wasm", [36.0, 0.0, 50.0], 0.0);
    done(&mut world, ANN, &mut ann, Action::Grab { id: log });
    assert_eq!(world.held_by(ANN).map(|h| h.id), Some(log));
    assert!(denied(act(&mut world, BEA, &mut bea, Action::Grab { id: log })).contains("carried"), "one carrier at a time");
    let copter = placed(&mut world, BEA, &mut bea, "elements/modules/copter.wasm", [40.0, 0.5, 52.0], 0.0);
    let seat = world.seat_place(copter, 0).unwrap().at;
    bea = Body::standing(&mut world.combined(), [seat[0] as f64, seat[1] as f64 + 1.0, seat[2] as f64 + 0.6], PERSON).unwrap();
    done(&mut world, BEA, &mut bea, Action::Sit { id: copter, seat: 0 });
    let ground = world.find(copter).unwrap().pos[1];
    fly(&mut world, BEA, &mut bea, copter, 240, [1.0, 0.0, 0.0]);
    let high = world.find(copter).unwrap().pos[1];
    assert!(high - ground > 3.0, "the copter rose over her: {ground} → {high}");
    assert!(high > ann.feet[1] as f32 + 3.0, "above ann and her log");
    // Bea's seat moved with the copter, kept in the world for her.
    assert!((world.body_of(BEA).unwrap().feet[1] as f32) > ground + 2.0);
    assert!(put_down(&mut world, ANN, &mut ann, 34.0, 52.0).is_done());
    assert!(world.held.is_empty());
    fly(&mut world, BEA, &mut bea, copter, 900, [-1.0, 0.0, 0.0]);
    done(&mut world, BEA, &mut bea, Action::Leave);
    laws_hold(&mut world);

    // Ann undoes her own: putting the log down, placing it, then her second stroke, which is now
    // among bea's changes (her bridge and pit came after). Bea's stay.
    done(&mut world, ANN, &mut ann, Action::Undo);
    done(&mut world, ANN, &mut ann, Action::Undo);
    assert!(world.find(log).is_none(), "her log is taken back");
    assert_eq!(centres(&world), vec![a1, a2, b1]);
    done(&mut world, ANN, &mut ann, Action::Undo);
    assert_eq!(centres(&world), vec![a1, b1], "her stroke taken out from among bea's");
    assert!(world.find(bridge).is_some() && world.find(copter).is_some(), "bea's things stay");
    laws_hold(&mut world);
    // Redone, it is the last stroke made.
    done(&mut world, ANN, &mut ann, Action::Redo);
    assert_eq!(centres(&world), vec![a1, b1, a2]);
    laws_hold(&mut world);

    // Bea undoes her own: the copter, her pit (now among ann's), the bridge; and redoes the bridge.
    done(&mut world, BEA, &mut bea, Action::Undo);
    assert!(world.find(copter).is_none());
    done(&mut world, BEA, &mut bea, Action::Undo);
    assert_eq!(centres(&world), vec![a1, a2]);
    done(&mut world, BEA, &mut bea, Action::Undo);
    assert!(world.find(bridge).is_none());
    done(&mut world, BEA, &mut bea, Action::Redo);
    assert!(world.find(bridge).is_some());
    laws_hold(&mut world);

    // Bea hangs a lantern in ann's cave: ann's stroke now holds what bea placed, and is not ann's to undo
    // until bea takes hers back.
    let lantern = placed(&mut world, BEA, &mut bea, "elements/modules/lantern.wasm", [38.4, -0.3, 44.0], 0.0);
    let why = denied(act(&mut world, ANN, &mut ann, Action::Undo));
    assert!(why.contains(BEA) && why.contains("refused"), "{why}");
    assert_eq!(centres(&world), vec![a1, a2]);
    done(&mut world, BEA, &mut bea, Action::Undo);
    assert!(world.find(lantern).is_none());
    done(&mut world, ANN, &mut ann, Action::Undo);
    assert_eq!(centres(&world), vec![a1]);
    // Each has their own to redo.
    assert!(world.history.can_redo(ANN) && world.history.can_redo(BEA));
    laws_hold(&mut world);

    let mut expected = world.to_save();
    expected.seal(&repo()).unwrap();
    world.set_log(None);
    let mut replayed = open(start);
    let lines = ActionLog::read(&log_path).unwrap();
    assert!(lines.iter().any(|l| l.player.id == ANN) && lines.iter().any(|l| l.player.id == BEA));
    replay(&mut replayed, &lines).expect("every logged outcome comes out the same");
    let mut actual = replayed.to_save();
    actual.seal(&repo()).unwrap();
    assert_eq!(actual.to_text(), expected.to_text(), "their joint log replays bit for bit");
    laws_hold(&mut replayed);
}

/// A player walks `n` steps of a sixtieth of a second, the other players solid to them.
fn walk(world: &mut World, who: &str, body: &mut Body, forward: f32, n: u32) {
    for _ in 0..n {
        body.step(&mut world.walking(who), Intent { forward, right: 0.0, run: false, jump: false }, 1.0 / 60.0).unwrap();
    }
}

#[test]
fn players_are_solid_to_each_other_and_pushed_by_nothing() {
    let mut world = open(garden());
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 50.0], PERSON).unwrap();
    // Bea stands a step north of ann, ann facing her (north is -z, yaw nought).
    let mut bea = Body::standing(&mut world.combined(), [38.0, 40.0, 48.6], PERSON).unwrap();
    done(&mut world, BEA, &mut bea, Action::Join);
    done(&mut world, ANN, &mut ann, Action::Join);
    let before = ann.feet;
    walk(&mut world, ANN, &mut ann, 1.0, 120);
    assert!(ann.feet[2] < before[2] - 0.05, "ann walked: {before:?} → {:?}", ann.feet);
    let between = ((ann.feet[0] - bea.feet[0]).powi(2) + (ann.feet[2] - bea.feet[2]).powi(2)).sqrt();
    assert!(between > 0.3, "ann stopped at bea, {between} m from her");
    assert_eq!(world.body_of(BEA).unwrap().feet, bea.feet, "bea was not pushed");
}

/// A landscape with a river, and one tile of plain ground on it that the river runs through: no one
/// claimed it, so once two play there it is wilderness. Where the river runs through it (a point
/// of its course, with its width), where two may stand dry, well away from it and from any way, and
/// a wild tree, no one's, standing on it already.
struct Wild {
    save: WorldSave,
    river: [f32; 3],
    dry: [f32; 3],
    path: PathBuf,
}

fn wilderness() -> Wild {
    use plateau_engine::compose::PlacedElement;
    use plateau_engine::edit::SavedLandscape;
    use plateau_engine::landscape::{Landscape, Shape as LandShape, Spec, way_nearest};
    let land = Landscape::make(Spec { seed: 7, reach: 16, shape: LandShape::Mainland });
    let inside = |x: f32, z: f32, margin: f32| (margin..64.0 - margin).contains(&x.rem_euclid(64.0)) && (margin..64.0 - margin).contains(&z.rem_euclid(64.0));
    let tile_of = |x: f32, z: f32| [(x / 64.0).floor() as i32, (z / 64.0).floor() as i32];
    let river = land
        .courses
        .iter()
        .filter(|c| c.width > 3.0)
        .flat_map(|c| c.points.iter().copied())
        .find(|p| inside(p[0], p[1], 20.0) && land.holds_tile(tile_of(p[0], p[1])))
        .expect("a river through the middle of a tile");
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
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("shared-wild.landscape");
    std::fs::write(&path, land.encode()).unwrap();
    let wild_tree = PlacedElement {
        id: 1,
        module: TREE.into(),
        seed: 3,
        pos: [dry[0] + 6.0, land.height(dry[0] + 6.0, dry[1] + 6.0), dry[1] + 6.0],
        yaw: 0.0,
        rot: None,
        scale: 1.0,
        stamp_size: PERSON,
        after_edits: 0,
        promoted: None,
        clips: Vec::new(), clip_limits: Vec::new(),
        local_edits: Vec::new(),
        part_edits: Vec::new(),
        author: None,
        params: Vec::new(),
        locked: false,
    };
    let mut save = WorldSave::with_elements("Wild ground by a river", 7, Vec::new(), vec![wild_tree]);
    save.tiles = vec![SavedTile { at: tile, module: "areas/modules/ground.wasm".into(), seed: 7 }];
    save.landscape = Some(SavedLandscape { path: path.to_string_lossy().into_owned(), sha256: land.hash(), spec: land.spec, wild: "areas/modules/ground.wasm".into() });
    Wild { save, river, dry: [dry[0], land.height(dry[0], dry[1]), dry[1]], path }
}

const TREE: &str = "elements/modules/tree.wasm";
/// A tree this young (its scale) a person pulls up by its roots.
const SAPLING: f32 = 0.3;

#[test]
fn in_the_wilderness_each_may_go_and_place_but_change_no_land_and_nothing_of_another() {
    let wild = wilderness();
    let mut world = open(wild.save.clone());
    let [x, y, z] = wild.dry;
    let stand = |world: &mut World, dx: f32, dz: f32| Body::standing(&mut world.combined(), [(x + dx) as f64, y as f64 + 20.0, (z + dz) as f64], PERSON).unwrap();
    let mut ann = stand(&mut world, 0.0, 0.0);
    let mut bea = stand(&mut world, 3.0, 0.0);
    // Alone, the land is ann's; once bea is there too, it is no one's.
    assert!(!world.in_wilderness(wild.dry));
    done(&mut world, ANN, &mut ann, Action::Join);
    done(&mut world, BEA, &mut bea, Action::Join);
    assert!(world.in_wilderness(wild.dry));

    // Both walk.
    for (who, body) in [(ANN, &mut ann), (BEA, &mut bea)] {
        let from = body.feet;
        walk(&mut world, who, body, 1.0, 60);
        assert!((body.feet[2] - from[2]).abs() > 0.3, "{who} walked: {from:?} → {:?}", body.feet);
        done(&mut world, who, body, Action::Join);
    }

    // Each places a tree, young enough to pull up.
    let ground = |world: &mut World, dx: f32, dz: f32| [x + dx, stand(world, dx, dz).feet[1] as f32, z + dz];
    let sapling = |world: &mut World, who: &str, body: &mut Body, at: [f32; 3]| match place_scaled(world, who, body, TREE, at, 0.0, SAPLING) {
        Outcome::Done(s) => s.added[0],
        other => panic!("{who} placing a tree: {other:?}"),
    };
    let at = ground(&mut world, -4.0, 4.0);
    let anns = sapling(&mut world, ANN, &mut ann, at);
    let at = ground(&mut world, 4.0, 4.0);
    let beas = sapling(&mut world, BEA, &mut bea, at);
    assert_eq!((world.owner_of(anns), world.owner_of(beas)), (Some(ANN), Some(BEA)));
    laws_hold(&mut world);

    // Nothing of another's: bea neither carries, cuts nor takes away ann's tree; no one the wild one.
    assert!(denied(act(&mut world, BEA, &mut bea, Action::Grab { id: anns })).contains("own"));
    let cut = |id: u32, world: &World| {
        let p = world.find(id).unwrap().pos;
        Action::Cut { id, hit: [p[0], p[1] + 0.3, p[2]], dir: [1.0, 0.0, 0.0], tool: Tool::All, material: None }
    };
    let a = cut(anns, &world);
    assert!(denied(act(&mut world, BEA, &mut bea, a)).contains("own"));
    assert!(denied(act(&mut world, BEA, &mut bea, Action::Remove { id: anns })).contains("own"));
    let a = cut(1, &world);
    assert!(denied(act(&mut world, ANN, &mut ann, a)).contains("own"), "the wild tree is no one's to cut");
    // No land changed: no carve, no water.
    let here = ground(&mut world, 0.0, 6.0);
    assert!(denied(carve(&mut world, ANN, &mut ann, here, 0.5)).contains("wilderness"));
    let pool = Edit::add(Shape::Sphere { radius: 0.5 }, here, 0.1, plateau_engine::Material::Water, PERSON);
    assert!(denied(act(&mut world, BEA, &mut bea, Action::Sculpt { edit: pool, hit: here, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } })).contains("wilderness"));
    // Routes kept passable: no tree in the river's boat channel.
    let [rx, rz, level] = wild.river;
    let why = denied(place(&mut world, ANN, &mut ann, TREE, [rx, level - 0.3, rz], 0.0));
    assert!(why.contains("river's channel"), "{why}");
    assert_eq!(world.edits.len(), 0);

    // Each picks their own up again, and sets it down elsewhere.
    for (who, body, id, dx) in [(ANN, &mut ann, anns, -6.0), (BEA, &mut bea, beas, 6.0)] {
        done(&mut world, who, body, Action::Grab { id });
        assert_eq!(world.held_by(who).map(|h| h.id), Some(id));
        assert!(put_down(&mut world, who, body, x + dx, z - 4.0).is_done(), "{who} sets their tree down");
    }
    laws_hold(&mut world);

    // Bea flies; ann drives.
    let at = ground(&mut world, 3.0, -8.0);
    let copter = placed(&mut world, BEA, &mut bea, "elements/modules/copter.wasm", [at[0], at[1] + 0.5, at[2]], 0.0);
    let seat = world.seat_place(copter, 0).unwrap().at;
    bea = Body::standing(&mut world.combined(), [seat[0] as f64, seat[1] as f64 + 1.0, seat[2] as f64 + 0.6], PERSON).unwrap();
    done(&mut world, BEA, &mut bea, Action::Sit { id: copter, seat: 0 });
    let low = world.find(copter).unwrap().pos[1];
    fly(&mut world, BEA, &mut bea, copter, 240, [1.0, 0.0, 0.0]);
    assert!(world.find(copter).unwrap().pos[1] - low > 3.0, "bea flew up");
    let at = ground(&mut world, -3.0, -8.0);
    let car = placed(&mut world, ANN, &mut ann, "elements/modules/car.wasm", [at[0], at[1] + 0.5, at[2]], 0.0);
    let seat = world.seat_place(car, 0).unwrap().at;
    ann = Body::standing(&mut world.combined(), [seat[0] as f64, seat[1] as f64 + 1.0, seat[2] as f64 + 0.6], PERSON).unwrap();
    done(&mut world, ANN, &mut ann, Action::Sit { id: car, seat: 0 });
    let from = world.find(car).unwrap().pos;
    for _ in 0..120 {
        let w = world.apply(Actor { id: ANN, body: &mut ann }, Action::Work { id: car, control: 0, inputs: Inputs { control: 0, axes: vec![1.0, 0.0], buttons: 0 }, dt: 1.0 / 60.0 });
        assert!(w.is_done(), "{w:?}");
        world.apply(Actor { id: ANN, body: &mut ann }, Action::Drive { ticks: 1 });
    }
    let to = world.find(car).unwrap().pos;
    assert!(((to[0] - from[0]).powi(2) + (to[2] - from[2]).powi(2)).sqrt() > 1.0, "ann drove: {from:?} → {to:?}");
    laws_hold(&mut world);

    // Ann gets out and takes up her tree again; bea flies on, then leaves from her seat, and ann
    // with her tree in her arms: they get up, what ann carried is put down where she stood, and
    // all they leave stays theirs.
    done(&mut world, ANN, &mut ann, Action::Leave);
    done(&mut world, ANN, &mut ann, Action::Grab { id: anns });
    fly(&mut world, BEA, &mut bea, copter, 30, [0.0, 0.0, 0.0]);
    let left_at = world.find(copter).unwrap().pos;
    done(&mut world, BEA, &mut bea, Action::Depart);
    assert!(world.body_of(BEA).is_none() && world.seat_of(BEA).is_none());
    assert!(!world.in_wilderness(wild.dry), "played alone, the land is ann's again");
    // No one works it: its rotors stop, and it comes down where she left it.
    for _ in 0..150 {
        world.apply(Actor { id: ANN, body: &mut ann }, Action::Drive { ticks: 4 });
    }
    let down = world.find(copter).unwrap().pos;
    let ground_there = Body::standing(&mut world.combined(), [down[0] as f64, down[1] as f64 + 0.3, down[2] as f64], PERSON).unwrap().feet[1] as f32;
    assert!(down[1] < left_at[1] - 2.0 && down[1] - ground_there < 1.0, "came down: {left_at:?} → {down:?}, the ground at {ground_there}");
    assert!(((down[0] - left_at[0]).powi(2) + (down[2] - left_at[2]).powi(2)).sqrt() < 3.0, "where she left it: {left_at:?} → {down:?}");
    let feet = world.body_of(ANN).unwrap().feet;
    done(&mut world, ANN, &mut ann, Action::Depart);
    assert!(world.held.is_empty() && world.players.is_empty());
    world.finish_all_falls(None);
    let left = world.find(anns).unwrap().pos;
    assert!(((left[0] as f64 - feet[0]).powi(2) + (left[2] as f64 - feet[2]).powi(2)).sqrt() < 2.0, "put down where she stood: {left:?}, she at {feet:?}");
    assert_eq!((world.owner_of(anns), world.owner_of(copter), world.owner_of(car)), (Some(ANN), Some(BEA), Some(ANN)));
    laws_hold(&mut world);
    std::fs::remove_file(&wild.path).ok();
}

/// What `body`'s window tells the scripts of its player: where they stand, facing as they face.
fn seen(body: &Body) -> plateau_engine::PlayerState {
    let feet = body.feet.map(|c| c as f32);
    let [fx, fz] = body.forward();
    plateau_engine::PlayerState { feet, eye: body.eye().map(|c| c as f32), look: [fx, 0.0, fz], size: body.size, grounded: true, aim: feet, ..Default::default() }
}

/// `who` presses `F` where they stand, aiming at nothing; the world's clock then runs a second (the
/// door swings). What was said.
fn press(world: &mut World, who: &str, body: &mut Body) -> String {
    let ps = seen(body);
    let said: Vec<String> = world.interact(Actor { id: who, body: &mut *body }, &ps, 0, 0).into_iter().filter_map(|a| a.said).collect();
    for _ in 0..60 {
        world.tick(1.0 / 60.0, Actor { id: who, body: &mut *body }, &ps, 0, 0);
    }
    said.join(" ")
}

/// R2 (`plateau:region@0.12.0`): a script is told of every player near it, and of who pressed.
#[test]
fn a_door_opens_for_whichever_of_two_players_walks_up() {
    let mut world = open(garden());
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 53.0], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [44.0, 40.0, 53.0], PERSON).unwrap();
    done(&mut world, ANN, &mut ann, Action::Join);
    done(&mut world, BEA, &mut bea, Action::Join);
    // A round door standing on the lawn, its outside to the south.
    let door = placed(&mut world, ANN, &mut ann, "elements/modules/hobbit-door.wasm", [38.0, 0.0, 50.0], 0.0);
    assert!(world.find(door).is_some());
    let at = |world: &mut World, x: f64, z: f64| Body::standing(&mut world.combined(), [x, 1.0, z], PERSON).unwrap();

    // Bea walks up and opens it.
    bea = at(&mut world, 38.0, 51.4);
    done(&mut world, BEA, &mut bea, Action::Join);
    let said = press(&mut world, BEA, &mut bea);
    assert!(said.contains("swings open"), "{said}");
    // She stands in the doorway: ann, come up behind her, may not shut it on her.
    bea = at(&mut world, 38.0, 50.0);
    done(&mut world, BEA, &mut bea, Action::Join);
    ann = at(&mut world, 38.4, 51.6);
    done(&mut world, ANN, &mut ann, Action::Join);
    let said = press(&mut world, ANN, &mut ann);
    assert!(said.contains("Someone is standing in the doorway"), "{said}");
    // She goes through; ann shuts it, and opens it again.
    bea = at(&mut world, 38.0, 48.4);
    done(&mut world, BEA, &mut bea, Action::Join);
    let said = press(&mut world, ANN, &mut ann);
    assert!(said.contains("swings shut"), "{said}");
    let said = press(&mut world, ANN, &mut ann);
    assert!(said.contains("swings open"), "{said}");
    laws_hold(&mut world);
}

#[test]
fn undoing_a_middle_edit_keeps_other_players_redo_graph_relations() {
    let mut start = garden();
    start.rules.areas[0].roles.get_mut("builder").expect("named").members.insert("carl".into());
    let mut world = open(start);
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 50.0], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [44.0, 40.0, 50.0], PERSON).unwrap();
    let mut carl = Body::standing(&mut world.combined(), [28.0, 40.0, 50.0], PERSON).unwrap();

    // Three disjoint terrain carves: ann (0), bea (1), carl (2).
    let (a1, b1, c1) = ([38.0, 0.0, 44.0], [46.0, 0.0, 44.0], [28.0, 0.0, 44.0]);
    assert!(carve(&mut world, ANN, &mut ann, a1, 0.6).is_done());
    assert!(carve(&mut world, BEA, &mut bea, b1, 0.6).is_done());
    assert!(carve(&mut world, "carl", &mut carl, c1, 0.6).is_done());

    // Ann undoes edit 0 -> b1 shifts to 0, c1 to 1; ann's redo entry holds index 0.
    done(&mut world, ANN, &mut ann, Action::Undo);
    assert_eq!(centres(&world), vec![b1, c1]);
    // Bea now undoes b1 (at index 0, not last because c1 is at 1): must not wipe ann's redo graph.
    done(&mut world, BEA, &mut bea, Action::Undo);
    assert_eq!(centres(&world), vec![c1]);
    // Ann redoes a1 -> placed at index 1 with its `carved_into(Edit(1), Terrain)` intact.
    done(&mut world, ANN, &mut ann, Action::Redo);
    assert_eq!(centres(&world), vec![c1, a1]);
    assert!(
        world.graph.contains(&plateau_engine::graph::Relation::carved_into(1, plateau_engine::graph::Node::Terrain)),
        "redone edit #1 must keep its carved_into relation"
    );
    laws_hold(&mut world);
}

#[test]
fn redo_invalidates_conflicting_redo_stacks_and_rechecks_wilderness_rules() {
    // 1. Conflicting redo stacks: both undo overlapping placements, one redoes -> other's redo is trimmed.
    let mut world = open(garden());
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 50.0], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [44.0, 40.0, 50.0], PERSON).unwrap();
    let _tree = placed(&mut world, ANN, &mut ann, TREE, [38.0, 0.0, 44.0], 0.0);
    let _lantern = placed(&mut world, BEA, &mut bea, "elements/modules/lantern.wasm", [39.2, 0.0, 44.0], 0.0);
    done(&mut world, BEA, &mut bea, Action::Undo);
    done(&mut world, ANN, &mut ann, Action::Undo);
    assert!(world.history.can_redo(ANN) && world.history.can_redo(BEA));
    done(&mut world, ANN, &mut ann, Action::Redo);
    assert!(!world.history.can_redo(BEA), "conflicting redo entry of another player must be invalidated on redo");
    laws_hold(&mut world);

    // 2. Wilderness re-check on redo: placing a landform alone, undoing, then redoing once shared is
    // refused. (A river's channel is kept clear alone too: V, routes on every tile.)
    let wild = wilderness();
    let mut world = open(wild.save.clone());
    let [x, y, z] = wild.dry;
    let mut ann = Body::standing(&mut world.combined(), [x as f64, y as f64 + 20.0, z as f64], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [(x + 3.0) as f64, y as f64 + 20.0, z as f64], PERSON).unwrap();
    let [rx, rz, level] = wild.river;
    let why = denied(place_scaled(&mut world, ANN, &mut ann, TREE, [rx, level - 0.3, rz], 0.0, 1.0));
    assert!(why.contains("river's channel"), "{why}");
    // Alone (not wilderness), placing a hill succeeds; undo puts it on ann's redo stack.
    let _ = placed(&mut world, ANN, &mut ann, "elements/modules/hill.wasm", [x + 2.0, y, z + 2.0], 0.0);
    done(&mut world, ANN, &mut ann, Action::Undo);
    // Bea joins -> tile becomes wilderness -> redo is refused and kept on redo stack.
    done(&mut world, BEA, &mut bea, Action::Join);
    let why = denied(act(&mut world, ANN, &mut ann, Action::Redo));
    assert!(why.contains("landform"), "{why}");
    assert!(world.history.can_redo(ANN), "denied redo stays on the player's redo stack");
    std::fs::remove_file(&wild.path).ok();
}

#[test]
fn vehicle_carries_standing_passenger_and_pure_yaw_marks_moved_bodies() {
    let mut world = open(garden());
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 50.0], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [44.0, 40.0, 50.0], PERSON).unwrap();
    done(&mut world, ANN, &mut ann, Action::Join);
    done(&mut world, BEA, &mut bea, Action::Join);

    // Place a handcart on the flat lawn; bea stands in its bed (not seated), ann pushes its handle.
    let cart = placed(&mut world, ANN, &mut ann, "elements/modules/cart.wasm", [32.0, 0.0, 42.0], 0.0);
    let cart_pos = world.find(cart).unwrap().pos;
    bea = Body::standing(&mut world.combined(), [cart_pos[0] as f64, cart_pos[1] as f64 + 2.5, cart_pos[2] as f64], PERSON).unwrap();
    assert_eq!(world.standing_on(bea.feet, bea.size), Some(plateau_engine::live::Mover::Element(cart)), "bea stands on the cart");
    done(&mut world, BEA, &mut bea, Action::Join);
    let bea_start = bea.feet;

    let handle = world.control_place(cart, 0).unwrap().at;
    ann = Body::standing(&mut world.combined(), [handle[0] as f64, 5.0, handle[2] as f64 + 0.35], PERSON).unwrap();
    for step in 0..60 {
        let w = world.apply(Actor { id: ANN, body: &mut ann }, Action::Work { id: cart, control: 0, inputs: Inputs { control: 0, axes: vec![1.0, 0.0], buttons: 0 }, dt: 1.0 / 60.0 });
        assert!(w.is_done(), "step {step}: {w:?} (ann={:?}, bea={:?}, cart={:?})", ann.feet, world.body_of(BEA).map(|b| b.feet), world.find(cart).map(|p| p.pos));
        world.apply(Actor { id: ANN, body: &mut ann }, Action::Drive { ticks: 1 });
    }
    let cart_end = world.find(cart).unwrap().pos;
    let moved_cart = ((cart_end[0] - cart_pos[0]).powi(2) + (cart_end[2] - cart_pos[2]).powi(2)).sqrt();
    assert!(moved_cart > 0.3, "cart moved: {cart_pos:?} → {cart_end:?}");
    assert!(world.take_moved(BEA, &mut bea), "standing passenger must be flagged moved");
    let moved_bea = ((bea.feet[0] - bea_start[0]).powi(2) + (bea.feet[2] - bea_start[2]).powi(2)).sqrt();
    assert!((moved_bea - moved_cart as f64).abs() < 0.25, "standing passenger carried with cart: cart {moved_cart:.3} m, bea {moved_bea:.3} m");

    // Pure yaw rotation of a seated bench marks `moved_bodies` so `take_moved` updates seat facing.
    let bench = placed(&mut world, ANN, &mut ann, "elements/modules/bench.wasm", [34.0, 0.0, 50.0], 0.0);
    let seat = world.seat_place(bench, 0).unwrap().at;
    bea = Body::standing(&mut world.combined(), [seat[0] as f64, seat[1] as f64 + 1.0, seat[2] as f64 + 0.4], PERSON).unwrap();
    done(&mut world, BEA, &mut bea, Action::Sit { id: bench, seat: 0 });
    let facing_before = bea.seat.unwrap().facing;
    let mut tf = world.find(bench).unwrap().transform();
    tf.rot = euler_quat(0.8, 0.0, 0.0);
    world.relocate_placed(bench, tf, None);
    // Any action by ann triggers `follow_others_seats` for bea.
    done(&mut world, ANN, &mut ann, Action::Join);
    assert!(world.take_moved(BEA, &mut bea), "pure seat rotation must flag moved_bodies");
    assert_ne!(bea.seat.unwrap().facing, facing_before, "seat facing must update");
    laws_hold(&mut world);
}

#[test]
fn wilderness_quota_blocks_cut_and_cross_border_drop_and_depart_returns_disallowed() {
    let mut wild = wilderness();
    // Claim the neighbouring tile (west of the river tile) for ann, so she can try carrying into wilderness.
    let river_tile = wild.save.tiles[0].at;
    let claimed_tile = [river_tile[0] - 1, river_tile[1]];
    wild.save.tiles.push(SavedTile { at: claimed_tile, module: "areas/modules/ground.wasm".into(), seed: 7 });
    wild.save.rules.set_area(AreaPolicy::owned(claimed_tile, ANN));
    let mut world = open(wild.save.clone());
    let [x, y, z] = wild.dry;
    let stand = |world: &mut World, px: f32, pz: f32| Body::standing(&mut world.combined(), [px as f64, y as f64 + 40.0, pz as f64], PERSON).unwrap();
    let mut ann = stand(&mut world, x, z);
    let mut bea = stand(&mut world, x + 3.0, z);
    done(&mut world, ANN, &mut ann, Action::Join);
    done(&mut world, BEA, &mut bea, Action::Join);

    // Fill ann's wilderness quota in the wilderness (kept near `wild.dry`, strictly inside the unclaimed tile).
    let mut first_sapling = 0;
    for k in 0..plateau_engine::rules::USUAL_WILD {
        let dx = -3.5 + (k % 8) as f32 * 1.0;
        let dz = -3.5 + (k / 8) as f32 * 1.0;
        let gy = stand(&mut world, x + dx, z + dz).feet[1] as f32;
        let at = [x + dx, gy, z + dz];
        assert!(world.in_wilderness(at), "sapling #{k} at {at:?} must be in wilderness");
        let id = match place_scaled(&mut world, ANN, &mut ann, TREE, at, 0.0, SAPLING) {
            Outcome::Done(s) => s.added[0],
            other => panic!("placing wild #{k}: {other:?}"),
        };
        if k == 0 {
            first_sapling = id;
        }
    }
    // Cutting an owned tree in wilderness at quota is refused (would create a net +1 element).
    let p = world.find(first_sapling).unwrap().pos;
    let cut_why = denied(act(&mut world, ANN, &mut ann, Action::Cut { id: first_sapling, hit: [p[0], p[1] + 0.3, p[2]], dir: [1.0, 0.0, 0.0], tool: Tool::All, material: None }));
    assert!(cut_why.contains("as many as one may"), "{cut_why}");

    // Carrying an element from ann's claimed tile into the wilderness at quota is refused on drop.
    let cx = claimed_tile[0] as f32 * 64.0 + 32.0;
    let cz = claimed_tile[1] as f32 * 64.0 + 32.0;
    let cy = stand(&mut world, cx, cz).feet[1] as f32;
    let claimed_sapling = match place_scaled(&mut world, ANN, &mut ann, TREE, [cx, cy, cz], 0.0, SAPLING) {
        Outcome::Done(s) => s.added[0],
        other => panic!("placing on claimed tile: {other:?}"),
    };
    done(&mut world, ANN, &mut ann, Action::Grab { id: claimed_sapling });
    let drop_why = denied(put_down(&mut world, ANN, &mut ann, x, z + 5.0));
    assert!(drop_why.contains("as many as one may"), "{drop_why}");
    done(&mut world, ANN, &mut ann, Action::Return);

    // Departing while carrying a tree inside the river's channel returns it instead of blocking the river.
    let from = world.find(first_sapling).unwrap().pos;
    done(&mut world, ANN, &mut ann, Action::Grab { id: first_sapling });
    let [rx, rz, level] = wild.river;
    ann.feet = [rx as f64, (level - 0.3) as f64, rz as f64];
    let out = done(&mut world, ANN, &mut ann, Action::Depart);
    assert!(out.said.as_deref().unwrap_or("").contains("returned"), "{:?}", out.said);
    let after = world.find(first_sapling).unwrap().pos;
    assert!(((after[0] - from[0]).powi(2) + (after[2] - from[2]).powi(2)).sqrt() < 1e-3, "returned to pickup spot: {from:?} → {after:?}");
    laws_hold(&mut world);
    std::fs::remove_file(&wild.path).ok();
}

#[test]
fn undo_and_remove_refused_while_carrying_or_piloting() {
    let mut world = open(garden());
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 50.0], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [44.0, 40.0, 50.0], PERSON).unwrap();

    // Carrying one's own element refuses Undo and Remove instead of leaving `World::held` dangling.
    let log = placed(&mut world, ANN, &mut ann, "elements/modules/log.wasm", [36.0, 0.0, 50.0], 0.0);
    done(&mut world, ANN, &mut ann, Action::Grab { id: log });
    assert!(denied(act(&mut world, ANN, &mut ann, Action::Undo)).contains("carrying"));
    assert!(denied(act(&mut world, ANN, &mut ann, Action::Remove { id: log })).contains("carried"));
    assert_eq!(world.held_by(ANN).map(|h| h.id), Some(log));
    done(&mut world, ANN, &mut ann, Action::Return);
    done(&mut world, ANN, &mut ann, Action::Undo);
    assert!(world.find(log).is_none() && world.held.is_empty());

    // Another player piloting a floating log in the garden pond refuses Undo and Remove on it.
    let raft = placed(&mut world, ANN, &mut ann, "elements/modules/log.wasm", [22.0, -0.3, 36.0], 0.0);
    assert!(world.floating.contains_key(&raft), "log should float in the garden pond");
    done(&mut world, BEA, &mut bea, Action::Pilot { id: Some(raft) });
    assert!(denied(act(&mut world, ANN, &mut ann, Action::Undo)).contains("paddling"));
    assert!(denied(act(&mut world, ANN, &mut ann, Action::Remove { id: raft })).contains("paddling"));
    done(&mut world, BEA, &mut bea, Action::Pilot { id: None });
    done(&mut world, ANN, &mut ann, Action::Undo);
    laws_hold(&mut world);
}

#[test]
fn interact_nearest_always_includes_who_with_more_than_eight_players() {
    use plateau_engine::{MOST_NEAR, PlayerState, Seen, nearest_with};
    let mut players = Vec::new();
    for i in 0..10 {
        players.push(Seen { state: PlayerState { feet: [i as f32 + 1.0, 0.0, 0.0], ..Default::default() }, hit: (0, 0) });
    }
    // Player 9 is the farthest (x = 10.0), yet must be included when `must = Some(9)`.
    let near = nearest_with(&players, [0.0, 0.0, 0.0], false, 0, Some(9), |p, _| *p);
    assert_eq!(near.len(), MOST_NEAR);
    assert!(near.iter().any(|p| p.feet[0] == 10.0), "who (x=10) must be included in interact players: {near:?}");
    // Still sorted nearest-first.
    for w in near.windows(2) {
        assert!(w[0].feet[0] <= w[1].feet[0], "nearest-first order preserved: {near:?}");
    }
}

/// Pushes `cart` by its handle as `who` for a second, the world's clock run by `clock`'s window.
fn pushed(world: &mut World, cart: u32, who: (&str, &mut Body), clock: (&str, &mut Body)) {
    for _ in 0..60 {
        world.take_moved(who.0, who.1);
        let w = world.apply(Actor { id: who.0, body: who.1 }, Action::Work { id: cart, control: 0, inputs: Inputs { control: 0, axes: vec![1.0, 0.0], buttons: 0 }, dt: 1.0 / 60.0 });
        assert!(w.is_done(), "{w:?}");
        world.apply(Actor { id: clock.0, body: &mut *clock.1 }, Action::Drive { ticks: 1 });
    }
}

#[test]
fn whose_window_runs_the_clock_rides_anothers_cart_too() {
    let mut world = open(garden());
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 50.0], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [44.0, 40.0, 50.0], PERSON).unwrap();
    done(&mut world, BEA, &mut bea, Action::Join);
    let cart = placed(&mut world, ANN, &mut ann, "elements/modules/cart.wasm", [32.0, 0.0, 42.0], 0.0);
    let from = world.find(cart).unwrap().pos;
    ann = Body::standing(&mut world.combined(), [from[0] as f64, from[1] as f64 + 2.5, from[2] as f64], PERSON).unwrap();
    assert_eq!(world.standing_on(ann.feet, ann.size), Some(plateau_engine::live::Mover::Element(cart)));
    done(&mut world, ANN, &mut ann, Action::Join);
    let stood = ann.feet;
    let handle = world.control_place(cart, 0).unwrap().at;
    bea = Body::standing(&mut world.combined(), [handle[0] as f64, 5.0, handle[2] as f64 + 0.35], PERSON).unwrap();
    pushed(&mut world, cart, (BEA, &mut bea), (ANN, &mut ann));
    let to = world.find(cart).unwrap().pos;
    let cart_went = ((to[0] - from[0]).powi(2) + (to[2] - from[2]).powi(2)).sqrt() as f64;
    let ann_went = ((ann.feet[0] - stood[0]).powi(2) + (ann.feet[2] - stood[2]).powi(2)).sqrt();
    assert!(cart_went > 0.3, "the cart went {cart_went:.3} m");
    assert!((cart_went - ann_went).abs() < 0.25, "the cart went {cart_went:.3} m, ann on it {ann_went:.3} m");
    assert_eq!(world.body_of(ANN).unwrap().feet, ann.feet);
}

#[test]
fn a_shove_is_redone_by_the_rule_it_was_made_by() {
    let mut save = garden();
    save.rules.areas[0].roles.get_mut("builder").expect("named").policy.place_max = Some(plateau_engine::Size::Tiny);
    save.rules.areas[0].roles.get_mut("builder").expect("named").policy.cut_carry = plateau_engine::rules::CutCarryPolicy::Any;
    let mut world = open(save);
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 50.0], PERSON).unwrap();
    let log = placed(&mut world, ANN, &mut ann, "elements/modules/log.wasm", [32.0, 0.0, 42.6], 0.0);
    let mut bea = Body::standing(&mut world.combined(), [32.0, 5.0, 44.0], PERSON).unwrap();
    done(&mut world, BEA, &mut bea, Action::Become { module: "characters/modules/strong-person.wasm".into(), params: Vec::new(), seed: None });
    done(&mut world, BEA, &mut bea, Action::Shove { id: log, way: [1.0, 0.0] });
    let went = world.find(log).unwrap().pos;
    done(&mut world, BEA, &mut bea, Action::Undo);
    done(&mut world, BEA, &mut bea, Action::Redo);
    assert_eq!(world.find(log).unwrap().pos, went);
    // No longer allowed to move what is ann's, bea may not redo it either.
    done(&mut world, BEA, &mut bea, Action::Undo);
    world.rules.areas[0].roles.get_mut("builder").expect("named").policy.cut_carry = plateau_engine::rules::CutCarryPolicy::OwnOnly;
    denied(act(&mut world, BEA, &mut bea, Action::Redo));
    // Nor while another carries it.
    world.rules.areas[0].roles.get_mut("builder").expect("named").policy.cut_carry = plateau_engine::rules::CutCarryPolicy::Any;
    ann = Body::standing(&mut world.combined(), [32.0, 5.0, 41.0], PERSON).unwrap();
    done(&mut world, ANN, &mut ann, Action::Grab { id: log });
    assert!(denied(act(&mut world, BEA, &mut bea, Action::Redo)).contains("carried"));
    assert!(denied(act(&mut world, ANN, &mut ann, Action::Cut { id: log, hit: went, dir: [1.0, 0.0, 0.0], tool: Tool::All, material: None })).contains("carried"));
}

#[test]
fn a_cut_whose_piece_split_again_is_redone() {
    let mut save = garden();
    save.rules.areas[0].roles.get_mut("builder").expect("named").policy.cut_carry = plateau_engine::rules::CutCarryPolicy::OwnOnly;
    let mut world = open(save);
    let mut bea = Body::standing(&mut world.combined(), [44.0, 40.0, 50.0], PERSON).unwrap();
    let tree = placed(&mut world, BEA, &mut bea, TREE, [38.0, 0.0, 44.0], 0.0);
    let cut = |world: &mut World, bea: &mut Body, id: u32, h: f32| {
        let p = world.find(id).unwrap().pos;
        done(world, BEA, bea, Action::Cut { id, hit: [p[0], p[1] + h, p[2]], dir: [1.0, 0.0, 0.0], tool: Tool::All, material: None }).added
    };
    let made = world.history.undo.len();
    let low = cut(&mut world, &mut bea, tree, 1.2)[0];
    cut(&mut world, &mut bea, low, 0.5);
    let stood: Vec<u32> = world.placed.iter().map(|p| p.id).collect();
    // As one change, as a cut is kept whose piece comes apart again as it settles.
    let tail = world.history.undo.split_off(made);
    let mut one = (*tail[0]).clone();
    one.continues = false;
    one.action = plateau_engine::live::WorldAction::Many(tail.iter().map(|d| d.action.clone()).collect());
    for d in &tail[1..] {
        for r in &d.graph.removed {
            match one.graph.added.iter().position(|x| x == r) {
                Some(i) => drop(one.graph.added.remove(i)),
                None => one.graph.removed.push(r.clone()),
            }
        }
        one.graph.added.extend(d.graph.added.iter().cloned());
    }
    world.history.undo.push(one.into());
    done(&mut world, BEA, &mut bea, Action::Undo);
    done(&mut world, BEA, &mut bea, Action::Redo);
    assert_eq!(world.placed.iter().map(|p| p.id).collect::<Vec<_>>(), stood);
    laws_hold(&mut world);
}

#[test]
fn what_settled_after_a_carve_keeps_its_place_through_undo_and_redo() {
    use plateau_engine::live::WorldAction;
    let mut world = open(garden());
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 50.0], PERSON).unwrap();
    let mut bea = Body::standing(&mut world.combined(), [44.0, 40.0, 50.0], PERSON).unwrap();
    let log = placed(&mut world, ANN, &mut ann, "elements/modules/log.wasm", [32.0, 0.0, 50.0], 0.0);
    assert!(carve(&mut world, ANN, &mut ann, [38.0, 0.0, 44.0], 0.6).is_done());
    // The log fell as ann's carve settled, that carve (#0) then its own: carved by those from #1 on.
    let before = world.find(log).unwrap().clone();
    let mut after = before.clone();
    after.promoted = Some(1);
    let mut settled = (**world.history.undo.last().unwrap()).clone();
    settled.action = WorldAction::Fell { before, after, sweeps: vec![([31.0, -0.5, 49.0], [33.0, 0.5, 51.0])] };
    settled.graph = Default::default();
    settled.continues = true;
    world.history.undo.push(settled.into());
    assert!(carve(&mut world, BEA, &mut bea, [46.0, 0.0, 44.0], 0.6).is_done());

    done(&mut world, ANN, &mut ann, Action::Undo);
    assert_eq!(world.edits.len(), 1);
    // Only the later settling line enters this plot. Refuse the whole
    // group before reapplying the original carve, preserving the retry.
    let original = world.rules.clone();
    world.rules.set_area(AreaPolicy::owned([0, 0], BEA).with_role("builders", plateau_engine::rules::RolePolicy::builder(), &[ANN]));
    world.rules.set_plot(plateau_engine::rules::Plot {
        id: 8, name: "new-reserve".into(), owners: vec![BEA.into()],
        lo: [31.0, -1.0, 49.0], hi: [33.0, 1.0, 51.0], roles: Default::default(), visitor_policy: None,
    });
    let before = world.hash();
    assert!(denied(act(&mut world, ANN, &mut ann, Action::Redo)).contains("new-reserve"));
    assert_eq!(world.hash(), before);
    world.rules = original;
    done(&mut world, ANN, &mut ann, Action::Redo);
    // Ann's carve is #1 now: the log is carved from #2 on, not by ann's again.
    assert_eq!(world.edits.len(), 2);
    assert_eq!(world.find(log).unwrap().promoted, Some(2));
}

#[test]
fn a_redo_that_cannot_be_finished_changes_nothing() {
    use plateau_engine::live::WorldAction;
    let mut world = open(garden());
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 50.0], PERSON).unwrap();
    assert!(carve(&mut world, ANN, &mut ann, [38.0, 0.0, 44.0], 0.6).is_done());
    done(&mut world, ANN, &mut ann, Action::Undo);
    // A second part that cannot be done: its element is gone.
    let edit = Edit::carve(Shape::Sphere { radius: 0.1 }, [0.0; 3], 0.0, None, PERSON);
    let top = std::sync::Arc::make_mut(world.history.redo_of(ANN).last_mut().unwrap());
    top.action = WorldAction::Many(vec![top.action.clone(), WorldAction::ElementSdfEdit { id: 999, edit: Some(edit), newly_promoted: None, parts: Vec::new() }]);
    for _ in 0..2 {
        assert!(!act(&mut world, ANN, &mut ann, Action::Redo).is_done());
        assert_eq!(world.edits.len(), 0);
        assert_eq!(world.edit_authors.len(), 0);
        assert!(world.history.can_redo(ANN));
    }
}

/// What falls onto someone stops on them and rests there, whatever their size: ann drops a log
/// over bea, and it lies on bea's head until bea steps away, then falls on to the lawn; the same
/// with a log of a tiny's size over bea as a tiny. (R1 left falls passing through players; decided
/// 2026-12-13.)
#[test]
fn a_log_dropped_onto_someone_rests_on_them_until_they_step_away() {
    use plateau_engine::graph::Node;
    use plateau_engine::live::Gaze;
    const TINY: f32 = 0.017;
    let mut world = open(garden());
    let mut ann = Body::standing(&mut world.combined(), [38.0, 40.0, 50.0], PERSON).unwrap();
    for (size, x, scale) in [(PERSON, 44.0, 1.0), (TINY, 40.0, 0.01)] {
        let mut bea = Body::standing(&mut world.combined(), [x as f64, 40.0, 46.0], size).unwrap();
        act(&mut world, BEA, &mut bea, Action::Walk { velocity: [0.0; 3], on: None, gaze: Gaze::default() });
        let (feet, head) = (bea.feet[1] as f32, bea.feet[1] as f32 + size);
        let log = match place_scaled(&mut world, ANN, &mut ann, "elements/modules/log.wasm", [x, head + scale, 46.0], 0.0, scale) {
            Outcome::Done(s) => s.added[0],
            other => panic!("ann placing a log: {other:?}"),
        };
        let on = world.graph.supports_of(log);
        assert_eq!(on, vec![Node::Player(BEA.into())], "the log rests on bea ({size} m), and on nothing else");
        let y = world.find(log).unwrap().pos[1];
        assert!(y > head - 0.25 * scale, "it lies on bea's head: at {y}, the head at {head}");
        laws_hold(&mut world);

        // Bea steps out from under it (as a window moves a body between lines), and it falls on.
        bea = Body::standing(&mut world.combined(), [x as f64 + 4.0, 40.0, 46.0], size).unwrap();
        done(&mut world, BEA, &mut bea, Action::Walk { velocity: [0.0; 3], on: None, gaze: Gaze::default() });
        let on = world.graph.supports_of(log);
        assert!(!on.contains(&Node::Player(BEA.into())) && !on.is_empty(), "it fell on to the lawn: it rests on {on:?}");
        let y = world.find(log).unwrap().pos[1];
        assert!(y < feet + 0.5 * size, "it lies on the lawn: at {y}, the lawn at {feet}");
        laws_hold(&mut world);
    }
}
