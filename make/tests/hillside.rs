//! The hillside house (ISLAND_PLAN.md, I4): on a hill of the seed 1 island, Ann builds a staircase by
//! hand. It is kept as a design, and a model draws up a house around it, once. From there on no one is
//! asked: it is begun, paused, gone on with by hand and from the save alone, and built a second time on
//! another hill. What was made is in `made/blueprints/`, and is played again here, whole.
//! `PLATEAU_KEEP=1` writes again the site it was drawn up for, as Ann's hands leave it.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use plateau_engine::blueprint::{Blueprint, Designs, Site, Work};
use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, SavedLandscape, SavedTile, Shape, WorldSave};
use plateau_engine::landscape::{Landscape, Shape as LandShape, Spec};
use plateau_engine::live::{Action, Actor, SculptTarget, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::rules::AreaPolicy;
use plateau_engine::{Limits, Material, SIZES};
use plateau_make::{blueprint, gallery};

const PERSON: f32 = SIZES[1].1;
const SPEC: Spec = Spec { seed: 1, reach: 32, shape: LandShape::Island };
/// The front edge of Ann's landing, on the seaward slope of the hill above the west shore. The hill
/// rises to the west of it, a quarter turn from a design's own axes.
const LANDING: Site = Site { origin: [-246_000, 56_040, 724_000], turn: 1 };
const TILE: [i32; 2] = [-4, 11];
const STAIRS: &str = "made/blueprints/hill-stairs/blueprint.json";
const HOUSE: &str = "made/blueprints/hillside-house/blueprint.json";
const SITE: &str = "made/blueprints/hillside-house/site.plateau";

fn repo() -> &'static Path {
    static REPO: OnceLock<PathBuf> = OnceLock::new();
    REPO.get_or_init(|| Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().canonicalize().unwrap())
}

fn read(path: &str) -> String {
    std::fs::read_to_string(repo().join(path)).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn design(path: &str) -> Blueprint {
    Blueprint::parse(read(path).as_bytes()).unwrap()
}

/// The island with one tile of it Ann's, as a person finds it.
fn island() -> WorldSave {
    let wild = "areas/modules/ground.wasm".to_string();
    let mut save = WorldSave::new("A hillside above the shore", SPEC.seed, Vec::new());
    save.tiles.push(SavedTile { at: TILE, module: wild.clone(), seed: SPEC.seed });
    save.landscape = Some(SavedLandscape { path: "landscapes/island-seed-1-reach-32.landscape".into(), sha256: Landscape::make(SPEC).hash(), spec: SPEC, wild });
    save.mode = WorldMode::World;
    save.rules.economy = false;
    save.rules.set_area(AreaPolicy::owned(TILE, "ann"));
    save
}

/// Something Ann does with her own hands, standing on the landing or the grass before it.
fn by_hand(world: &mut World, action: Action) {
    let feet = LANDING.to_world([0.0, 0.0, 4.0]).map(f64::from);
    let out = world.apply_settled(Actor { id: "ann", body: &mut Body { feet, ..Body::of_size(PERSON) } }, action);
    assert!(out.is_done(), "{out:?}");
}

/// A box of ground she digs with her pickaxe or puts down, in metres in the design's axes: `x` across,
/// `z` out of the hill.
fn stroke(of: Option<Material>, lo: [f32; 3], hi: [f32; 3]) -> Action {
    let (a, b) = (LANDING.to_world(lo), LANDING.to_world(hi));
    let (half, center) = ([0, 1, 2].map(|k| 0.5 * (b[k] - a[k]).abs()), [0, 1, 2].map(|k| 0.5 * (a[k] + b[k])));
    let shape = Shape::Box { half, round: 0.0 };
    let edit = match of {
        Some(of) => Edit::add(shape, center, 0.0, of, PERSON),
        None => Edit::carve(shape, center, 0.0, None, PERSON),
    };
    Action::Sculpt { edit, hit: center, tool: Tool::Pickaxe, target: SculptTarget::Terrain { aimed: None } }
}

/// A landing and the bed of the stairs dug, the landing floored with stone, three treads and a flat
/// stone at their foot, a low wall to sit on, and a lantern.
fn staircase(world: &mut World) {
    let stone = Some(Material::Stone);
    let mut put = |of, lo, hi| by_hand(world, stroke(of, lo, hi));
    put(None, [-1.1, -0.2, -2.0], [1.1, 2.4, 0.1]);
    put(None, [-1.0, -0.8, 0.1], [1.0, 1.0, 2.0]);
    put(stone, [-1.1, -0.7, -2.0], [1.1, 0.0, 0.0]);
    for (n, top) in [-0.2, -0.4, -0.6].into_iter().enumerate() {
        let z = 0.4 * n as f32;
        put(stone, [-0.9, -1.3, z], [0.9, top, z + 0.4]);
    }
    put(stone, [-0.7, -1.3, 1.2], [0.7, -0.8, 2.0]);
    put(stone, [0.8, 0.0, -1.9], [1.1, 0.45, -0.1]);
    by_hand(world, Action::Place { module: "elements/modules/lantern.wasm".into(), pos: LANDING.to_world([-0.85, 0.0, -0.3]), yaw: 1.2, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(3), params: vec![] });
}

/// A machine with what the house is built with, its two designs in the Gallery, and a world on it.
struct Home {
    root: PathBuf,
    save: PathBuf,
}

impl Home {
    fn new(test: &str) -> Home {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("hillside").join(test);
        std::fs::remove_dir_all(&root).ok();
        let home = Home { save: root.join("island.plateau"), root };
        for file in ["areas/modules/ground.wasm", "elements/modules/lantern.wasm", STAIRS, HOUSE] {
            home.bring(file);
        }
        home.publish("made/blueprints/hill-stairs");
        let (_, designs) = Designs::of(&home.root, read(HOUSE).as_bytes()).unwrap();
        designs.modules().iter().for_each(|(module, _)| home.bring(module));
        home.publish("made/blueprints/hillside-house");
        home.bring(SITE);
        std::fs::rename(home.root.join(SITE), &home.save).unwrap();
        home
    }

    fn bring(&self, file: &str) {
        let to = self.root.join(file);
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(repo().join(file), to).unwrap_or_else(|e| panic!("{file}: {e}"));
    }

    fn publish(&self, path: &str) {
        let said = gallery::run(&self.root, &["publish".into(), self.root.join(path).display().to_string()]).unwrap();
        assert!(said.starts_with("published "), "{said}");
    }

    fn open(&self) -> World {
        World::open(WorldSave::load(&self.save).unwrap(), None, &self.root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
    }

    fn run(&self, command: &str) -> Result<String, String> {
        let args: Vec<String> = command.replace("SAVE", &format!("--player ann --save {}", self.save.display())).split_whitespace().map(String::from).collect();
        blueprint::run(&self.root, &args)
    }

    fn did(&self, command: &str) -> String {
        self.run(command).unwrap_or_else(|why| panic!("{command}: {why}"))
    }
}

fn at(site: Site) -> String {
    let [x, y, z] = site.origin.map(|c| f64::from(c) / 1000.0);
    format!("--at {x},{y},{z} --turn {}", site.turn)
}

/// What Ann's hands leave is the site the house was drawn up for, and taken from it as a design it is
/// the staircase that the house is made around: the kept files are of no other world.
#[test]
fn what_ann_built_by_hand_is_the_staircase_the_house_was_drawn_up_around() {
    let mut w = World::open(island(), None, repo(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
    staircase(&mut w);
    let made = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("hillside-site.plateau");
    w.to_save().save_sealed(&made, repo()).unwrap();
    if std::env::var_os("PLATEAU_KEEP").is_some() {
        std::fs::copy(&made, repo().join(SITE)).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&made).unwrap(), read(SITE));
    let ([x0, y0, z0], [x1, y1, z1]) = (LANDING.to_world([-3.0, -2.0, -3.0]), LANDING.to_world([3.0, 4.0, 3.0]));
    let about = ([x0.min(x1), y0, z0.min(z1)], [x0.max(x1), y1, z0.max(z1)]);
    let taken = plateau_engine::blueprint::capture(&mut w, "ann", about, LANDING, "hill-stairs").unwrap();
    let kept = design(STAIRS);
    // What it is for, she wrote herself.
    assert_eq!(Blueprint { does: kept.does.clone(), ..taken.design }, kept);
    assert_eq!(taken.left, Vec::<String>::new());
}

/// How many lines of what was said begin with `state`.
fn count(said: &str, state: &str) -> usize {
    said.lines().filter(|l| l.trim_start().starts_with(state)).count()
}

/// The house begun behind the stairs that are there, some of it for her and some kept to herself;
/// paused; what it was drawn up in gone, and the Gallery's index; and gone on with from the save and
/// the Gallery, a step of it dug by her own hands and her own way, until every check is kept. Then
/// the same again on another hill, stairs and all, and the two are the same house.
#[test]
fn the_house_is_built_by_her_and_for_her_offline_and_a_second_time_on_another_hill() {
    let home = Home::new("house");
    let before = std::fs::read_to_string(&home.save).unwrap();
    let seen = home.did(&format!("preview made/blueprints/hillside-house SAVE {}", at(LANDING)));
    assert_eq!((count(&seen, "there "), count(&seen, "to do "), count(&seen, "kept "), count(&seen, "note "), count(&seen, "CANNOT")), (9, 39, 12, 0, 0), "{seen}");
    assert!(seen.contains("in all 208.5 s of work, 19 timber, 140 stone"), "the stairs cost nothing more: {seen}");
    assert_eq!(std::fs::read_to_string(&home.save).unwrap(), before, "shown, and not begun");

    // The digging, the walls and the floors for her. The bed, the shelf, what stands about and the
    // door are hers.
    let hers = ["bed-nook", "bed-boards", "mattress", "bed-edge", "shelf", "bench", "hall-lantern", "mantel-lantern", "shelf-lantern", "bed-lantern", "door"];
    let all: Vec<String> = design(HOUSE).steps.iter().map(|s| s.id.clone()).collect();
    let theirs: Vec<&str> = all.iter().map(String::as_str).filter(|id| !hers.contains(id)).collect();
    assert_eq!(theirs.len() + hers.len(), all.len());
    let sha = plateau_engine::modules::sha256_hex(read(HOUSE).as_bytes());
    let said = home.did(&format!("start {sha} SAVE {} --delegate {}", at(LANDING), theirs.join(",")));
    assert!(said.starts_with("project 1: a home behind the hill-stairs at [-246000, 56040, 724000], 48 steps, 11 of them yours to do"), "{said}");
    let said = home.did("build SAVE --project 1 --steps 20");
    assert_eq!(count(&said, "hill-stairs."), 9);
    assert!(said.contains("hill-stairs.lantern-9: it is there already, and counts") && said.contains("20 of 48 steps done, next is bank-left"), "{said}");

    // Paused. Nothing but the save and the Gallery's entries is left of how it came about.
    std::fs::remove_dir_all(home.root.join("made")).unwrap();
    std::fs::remove_file(home.root.join("catalog/index.json")).unwrap();
    let said = home.did("build SAVE --project 1");
    assert!(said.contains("dome: done") && said.contains("stopped: the next step, \"bed-nook\", is yours to do"), "{said}");
    // She digs the nook herself, in two goes and a little rougher than it was drawn.
    for (lo, hi) in [([1.66, 0.23, -8.77], [3.07, 1.47, -7.7]), ([1.68, 0.21, -7.8], [3.12, 1.52, -6.73])] {
        assert!(home.run("look SAVE --project 1").unwrap_err().starts_with("there is still stone at"));
        let mut w = home.open();
        by_hand(&mut w, stroke(None, lo, hi));
        w.save(&home.save).unwrap();
    }
    assert!(home.did("look SAVE --project 1").contains("bed-nook: it is there already, and counts"));
    let said = home.did("build SAVE --project 1");
    assert!(said.contains("mantel: done") && said.contains("stopped: the next step, \"bed-boards\", is yours to do"), "{said}");
    for step in &hers[1..] {
        let said = home.did("step SAVE --project 1");
        assert!(said.starts_with(&format!("  {step}: done")), "{said}");
    }
    let said = home.did("status SAVE --project 1");
    assert!(said.contains("48 of 48 steps done, it is finished; 208.5 s of work, 19 timber and 140 stone spent, 0.0 s, 0 and 0 held"), "{said}");
    assert_eq!((count(&said, "kept "), count(&said, "CANNOT")), (12, 0), "{said}");
    // Tried once more where it stands, all of it is there, hers and what was made for her.
    let again = home.did(&format!("preview {sha} SAVE {}", at(LANDING)));
    assert_eq!((count(&again, "there "), count(&again, "kept "), count(&again, "note "), count(&again, "CANNOT")), (47, 12, 0, 0), "{again}");
    assert!(again.contains("to do  whole-hill") && again.contains("in all 0.0 s of work"), "{again}");

    // On another hill all of it is to be made, stairs and all, but for one: the rock is bare where the
    // chimney goes, and a hole for stone in stone is as good as filled. It is made without a word from
    // her or anyone.
    const OTHER: Site = Site { origin: [66_000, 126_100, 818_000], turn: 0 };
    let said = home.did(&format!("start {sha} SAVE {} --delegate all", at(OTHER)));
    assert_eq!((count(&said, "to do "), count(&said, "kept "), count(&said, "note ")), (47, 12, 0), "{said}");
    assert!(said.contains("there  chimney-hole") && said.contains("in all 239.5 s of work, 20 timber, 170 stone"), "{said}");
    let said = home.did("build SAVE --project 2");
    assert!(said.contains("chimney-hole: it is there already, and counts") && said.contains("48 of 48 steps done, it is finished; 239.5 s of work, 20 timber and 170 stone spent"), "{said}");
    // Taken from the ground again, each in its own axes, the second is what was drawn, step by step but
    // for that hole. So is the first, but for the nook she dug her own way. A survey leaves nothing.
    let mut w = home.open();
    let mut taken = |site: Site| {
        let (a, b) = (site.to_world([-4.0, -2.0, -11.0]), site.to_world([4.0, 7.0, 3.0]));
        let about = ([0, 1, 2].map(|k| a[k].min(b[k])), [0, 1, 2].map(|k| a[k].max(b[k])));
        plateau_engine::blueprint::capture(&mut w, "ann", about, site, "house").unwrap().design.steps.iter().map(|s| written(&s.work)).collect::<Vec<_>>()
    };
    let drawn = |without: &str| {
        let steps = Designs::read(&home.root, &sha).unwrap().steps(&sha).unwrap();
        steps.iter().filter(|s| s.id != without && s.id != "whole-hill").map(|s| written(&s.work)).collect::<Vec<_>>()
    };
    let same = |taken: Vec<String>, drawn: Vec<String>| {
        taken.iter().zip(&drawn).for_each(|(t, d)| assert_eq!(t, d));
        assert_eq!(taken.len(), drawn.len());
    };
    same(taken(OTHER), drawn("chimney-hole"));
    let mut first = taken(LANDING);
    let nook: Vec<String> = first.iter().filter(|w| !drawn("").contains(w)).cloned().collect();
    assert!(nook.len() == 2 && nook.iter().all(|w| w.starts_with("{\"dig\":")), "{nook:?}");
    first.retain(|w| !nook.contains(w));
    same(first, drawn("bed-nook"));
}

/// A step as it is written, a turn to the hundredth of a degree. A door is measured anew by each
/// house, and is known by its module.
fn written(work: &Work) -> String {
    match work {
        Work::Fit { sha256, .. } => format!("fit {sha256}"),
        Work::Place { module, at, turn, scale, seed, .. } => format!("place {module} {at:?} {turn:.2} {scale} {seed}"),
        _ => serde_json::to_string(work).unwrap(),
    }
}
