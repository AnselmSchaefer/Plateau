//! Phase S (`WORLD_PLAN.md`): a new area made from nothing but a seed (`areas/ground`), its tiles
//! meeting without being told each other's borders; a lake and a river laid on it as features
//! (`elements/lake`, `elements/river`: elements that open what they are placed on), the river
//! across the edge between two tiles; both taken away again, undone and redone; and the session's
//! log replayed onto where it began, bit for bit.

use std::path::PathBuf;

use plateau_engine::atlas::{Side, tile_params};
use plateau_engine::body::Body;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::{Answer, Compiled, picture, Description, Limits, Material, Place, Region, Size, laws};

const PERSON: f32 = 1.7;
const TINY: f32 = 0.017;
const SEED: u64 = 7;
const GROUND: &str = "areas/modules/ground.wasm";
const LAKE: &str = "elements/modules/lake.wasm";
const RIVER: &str = "elements/modules/river.wasm";
/// Where the lake is laid, in the west tile.
const LAKE_AT: [f32; 2] = [26.0, 40.0];
/// The river's course, from the west tile across x = 64 into the east one.
const COURSE: [[f32; 2]; 6] = [[40.0, 12.0], [50.0, 16.0], [58.0, 18.0], [64.0, 19.0], [72.0, 21.0], [88.0, 28.0]];

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("features").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_png(path: &std::path::Path, pixels: &[[u8; 3]], width: usize, height: usize) {
    let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut enc = png::Encoder::new(file, width as u32, height as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(pixels.as_flattened()).unwrap();
}

fn ground() -> Compiled {
    Compiled::new(&std::fs::read(repo_root().join(GROUND)).expect("run areas/build.sh"), Limits::default()).unwrap()
}

/// Two tiles of open ground side by side, west and east, one seed.
fn new_world() -> WorldSave {
    let mut save = WorldSave::new("Open ground", SEED, Vec::new());
    save.tiles = [[0, 0], [1, 0]].map(|at| SavedTile { at, module: GROUND.into(), seed: SEED }).to_vec();
    save
}

fn open(save: WorldSave) -> World {
    World::open(save, None, &repo_root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn act(world: &mut World, body: &mut Body, action: Action) -> Outcome {
    world.apply(Actor { id: "local", body }, action)
}

fn added(outcome: Outcome) -> u32 {
    match outcome {
        Outcome::Done(s) => s.added[0],
        other => panic!("not placed: {other:?}"),
    }
}

fn at(world: &mut World, p: [f32; 3], size: f32) -> Answer {
    let mut out = Vec::new();
    world.combined().sample(&[p], size, &mut out).unwrap();
    out[0]
}

/// What the world's SDF answers about `at`, at `size`, as a hash.
fn sampled(world: &mut World, at: [f32; 3], reach: f32, size: f32) -> u64 {
    let points = plateau_engine::points_near(at, reach, 3000, 11);
    let mut out = Vec::new();
    world.combined().sample(&points, size, &mut out).unwrap();
    plateau_engine::hash(&out)
}

fn level_of(action: &Action) -> f32 {
    match action {
        Action::Place { pos, .. } => pos[1],
        _ => unreachable!(),
    }
}

/// The water's level where the river's course meets the tiles' edge (the point of it at x = 64).
fn river_level_at_edge(action: &Action) -> f32 {
    match action {
        Action::Place { pos, params, .. } => {
            let k = params[3..].chunks(3).position(|c| (pos[0] + c[0] - 64.0).abs() < 1e-3).expect("a point at the edge");
            pos[1] + params[3 + 3 * k + 1]
        }
        _ => unreachable!(),
    }
}

#[test]
fn tiles_of_ground_meet_at_every_edge_without_being_told_each_other_s() {
    let ground = ground();
    let tile = |at: [i32; 2]| ground.instantiate_with(SEED, &tile_params(at)).unwrap();
    let (mut west, mut east, mut south) = (tile([0, 0]), tile([1, 0]), tile([0, 1]));
    let (w, e, s) = (west.describe().unwrap(), east.describe().unwrap(), south.describe().unwrap());
    // The same heights, to the bit: both are made from where they lie in the world.
    assert_eq!(w.borders.east.ground, e.borders.west.ground);
    assert_eq!(w.borders.south.ground, s.borders.north.ground);
    // Not one tile repeated: the next edge over is other ground.
    assert_ne!(w.borders.east.ground, e.borders.east.ground);
    assert_eq!(laws::borders_match(&mut west, Side::East, &mut east).unwrap(), Ok(()));
    assert_eq!(laws::borders_match(&mut west, Side::South, &mut south).unwrap(), Ok(()));
    // Gently rolling: a few metres from lowest to highest, no flat plane.
    let heights: Vec<f32> = [&w, &e, &s].iter().flat_map(|d| [&d.borders.north, &d.borders.east, &d.borders.south, &d.borders.west]).flat_map(|e| e.ground.clone()).collect();
    let (lo, hi) = heights.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &h| (lo.min(h), hi.max(h)));
    assert!((1.0..8.0).contains(&(hi - lo)), "relief {lo}..{hi}");
}

#[test]
fn a_lake_and_a_river_are_laid_on_the_ground_taken_away_again_and_the_session_replays() {
    let dir = scratch("session");
    let log_path = dir.join("session.jsonl");
    let mut world = open(new_world());
    world.set_log(Some(ActionLog::create(&log_path).unwrap()));
    let mut body = Body::standing(&mut world.combined(), [20.0, 40.0, 20.0], PERSON).unwrap();
    let lake_site = [LAKE_AT[0], 0.0, LAKE_AT[1]];
    let before: Vec<u64> = [TINY, PERSON].map(|s| sampled(&mut world, lake_site, 9.0, s)).to_vec();

    // A lake: water in its middle, air over it, its bed below, the ground about it dry.
    let lake = world.lake_at(LAKE, LAKE_AT[0], LAKE_AT[1], [7.0, 5.0], 1.6).expect("ground under the lake");
    let level = level_of(&lake);
    let lake_id = added(act(&mut world, &mut body, lake));
    let water = |world: &mut World, p: [f32; 3]| {
        let a = at(world, p, PERSON);
        a.distance < 0.0 && a.material == Material::Water
    };
    assert!(water(&mut world, [LAKE_AT[0], level - 0.3, LAKE_AT[1]]));
    assert!(water(&mut world, [LAKE_AT[0] + 4.0, level - 0.2, LAKE_AT[1] + 2.0]));
    assert!(at(&mut world, [LAKE_AT[0], level + 0.4, LAKE_AT[1]], PERSON).distance > 0.0, "air over the water");
    let bed = at(&mut world, [LAKE_AT[0], level - 2.4, LAKE_AT[1]], PERSON);
    assert!(bed.distance < 0.0 && bed.material != Material::Water, "the bed under it: {bed:?}");
    // The water stands within its banks: never above the ground about it.
    for k in 0..24 {
        let a = k as f32 * std::f32::consts::TAU / 24.0;
        let rim = [LAKE_AT[0] + 9.0 * a.cos(), level + 0.05, LAKE_AT[1] + 7.0 * a.sin()];
        assert!(!water(&mut world, rim), "water spills at {rim:?}");
    }

    // A river from the west tile into the east one: the same water either side of the edge.
    let river = world.river_along(RIVER, &COURSE, 4.0, 1.0).expect("ground along the course");
    let edge_level = river_level_at_edge(&river);
    let river_id = added(act(&mut world, &mut body, river));
    for x in [63.5, 64.0, 64.5] {
        assert!(water(&mut world, [x, edge_level - 0.2, 19.0]), "the river at x = {x}");
    }
    assert!(!water(&mut world, [64.0, edge_level - 0.2, 26.0]), "beyond its banks");

    // Both seen by the laws as any ground is: never too long, an inside to every surface.
    let description = Description {
        name: "Open ground with a lake and a river".into(),
        places: vec![Place { name: "the lake's shore".into(), size: Size::Person, at: [LAKE_AT[0] + 7.0, level, LAKE_AT[1]] }, Place { name: "the river at the edge".into(), size: Size::Person, at: [64.0, edge_level, 19.0] }],
        borders: ground().instantiate(SEED).unwrap().describe().unwrap().borders,
    };
    assert_eq!(laws::never_too_long(&mut world.combined(), &description, 1, 600).unwrap(), Ok(()));
    assert_eq!(laws::surfaces_have_an_inside(&mut world.combined(), &description, 1, 600).unwrap(), Ok(()));

    // Taken away: the ground as it was, to the bit; undone, the lake again; redone, gone.
    assert!(matches!(act(&mut world, &mut body, Action::Remove { id: lake_id }), Outcome::Done(_)));
    assert_eq!([TINY, PERSON].map(|s| sampled(&mut world, lake_site, 9.0, s)).to_vec(), before);
    assert!(matches!(act(&mut world, &mut body, Action::Undo), Outcome::Done(_)));
    assert!(water(&mut world, [LAKE_AT[0], level - 0.3, LAKE_AT[1]]));
    assert!(matches!(act(&mut world, &mut body, Action::Redo), Outcome::Done(_)));
    assert!(!water(&mut world, [LAKE_AT[0], level - 0.3, LAKE_AT[1]]));
    assert!(world.find(river_id).is_some());
    world.set_log(None);

    let log = ActionLog::read(&log_path).unwrap();
    let names: Vec<&str> = log.iter().map(|l| l.action.name()).collect();
    assert_eq!(names, ["place", "place", "remove", "undo", "redo"]);
    let mut replayed = open(new_world());
    replay(&mut replayed, &log).unwrap();
    assert_eq!(replayed.to_save().to_text(), world.to_save().to_text());
    for size in [TINY, PERSON] {
        assert_eq!(sampled(&mut replayed, [64.0, edge_level, 19.0], 6.0, size), sampled(&mut world, [64.0, edge_level, 19.0], 6.0, size));
    }
}

/// The laws searched harder over the ground with a lake and a river: `cargo test --release --test
/// features -- --ignored`.
#[test]
#[ignore]
fn the_lake_and_the_river_keep_the_laws_searched_harder() {
    let mut world = open(new_world());
    let mut body = Body::standing(&mut world.combined(), [20.0, 40.0, 20.0], PERSON).unwrap();
    let bare = world.composed();
    let lake = world.lake_at(LAKE, LAKE_AT[0], LAKE_AT[1], [7.0, 5.0], 1.6).unwrap();
    let level = level_of(&lake);
    act(&mut world, &mut body, lake);
    let river = world.river_along(RIVER, &COURSE, 4.0, 1.0).unwrap();
    let edge_level = river_level_at_edge(&river);
    act(&mut world, &mut body, river);
    let description = Description {
        name: "Open ground with a lake and a river".into(),
        places: vec![
            Place { name: "the lake's shore".into(), size: Size::Person, at: [LAKE_AT[0] + 7.0, level, LAKE_AT[1]] },
            Place { name: "the lake's far shore".into(), size: Size::Tiny, at: [LAKE_AT[0], level, LAKE_AT[1] - 5.0] },
            Place { name: "the river at the edge".into(), size: Size::Person, at: [64.0, edge_level, 19.0] },
            Place { name: "the river's bank".into(), size: Size::Tiny, at: [50.0, edge_level, 18.0] },
        ],
        borders: ground().instantiate(SEED).unwrap().describe().unwrap().borders,
    };
    // Pictures, to be looked at: `target/tmp/features/pictures/`.
    let dir = scratch("pictures");
    let (atlas, log) = (world.atlas.clone(), world.composed());
    let make = || Ok(plateau_engine::Composed::new(atlas.instantiate()?, log.clone()));
    let views = [
        ("lake", picture::Camera { eye: [LAKE_AT[0] + 14.0, level + 7.0, LAKE_AT[1] - 12.0], at: [LAKE_AT[0], level, LAKE_AT[1]], fov: 70.0, size: PERSON }),
        ("river-head", picture::Camera { eye: [30.0, edge_level + 6.0, 2.0], at: [44.0, edge_level, 14.0], fov: 70.0, size: PERSON }),
        ("river", picture::Camera { eye: [56.0, edge_level + 4.0, 34.0], at: [66.0, edge_level, 19.0], fov: 70.0, size: PERSON }),
    ];
    for (name, camera) in views {
        let pixels = picture::picture(&make, &camera, 640, 400).unwrap();
        write_png(&dir.join(format!("{name}.png")), &pixels, 640, 400);
    }
    // The ground as it was, to tell what the features did from what it is.
    let make_bare = || Ok(plateau_engine::Composed::new(atlas.instantiate()?, bare.clone()));
    let pixels = picture::picture(&make_bare, &views[1].1, 640, 400).unwrap();
    write_png(&dir.join("river-head-bare.png"), &pixels, 640, 400);
    let plan = picture::Plan { middle: [64.0, 32.0], half: 64.0, top: 20.0, size: PERSON };
    write_png(&dir.join("plan.png"), &picture::plan(&make, &plan, 640).unwrap(), 640, 640);

    for look in 1..=10 {
        assert_eq!(laws::never_too_long(&mut world.combined(), &description, look, 4000).unwrap(), Ok(()), "look {look}");
        assert_eq!(laws::surfaces_have_an_inside(&mut world.combined(), &description, look, 4000).unwrap(), Ok(()), "look {look}");
    }
}
