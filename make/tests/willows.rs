//! The willow trial (ISLAND_PLAN.md, I4; docs/ISLAND_WILLOW.md): a willow that loves water, one that
//! never grows and a remix of the first with its rule changed, each made from words by a model once.
//! What came of it is in `made/elements/`. Here a grove of them is planted, saved and gone on with,
//! and no one is asked again.
use std::path::{Path, PathBuf};

use plateau_engine::body::{Body, sinks};
use plateau_engine::edit::{SavedTile, Shape, WorldSave};
use plateau_engine::gallery::{Gallery, Kind, Manifest, Relation};
use plateau_engine::live::{Action, Actor, World};
use plateau_engine::modules::{ModuleCheck, sha256_hex};
use plateau_engine::water::{WaterBasin, WaterBody};
use plateau_engine::{Limits, SIZES};
use plateau_make::{Builder, gallery};

const PERSON: f32 = SIZES[1].1;
const TREES: [&str; 3] = ["willow", "old-willow", "wayside-willow"];

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

fn made(name: &str) -> PathBuf {
    repo().join("made/elements").join(name)
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn copy(from: &Path, to: &Path) {
    if from.is_dir() {
        std::fs::create_dir_all(to).unwrap();
        std::fs::read_dir(from).unwrap().flatten().for_each(|e| copy(&e.path(), &to.join(e.file_name())));
    } else {
        std::fs::copy(from, to).unwrap();
    }
}

/// Every file under `dir` that ends in `.rs`.
fn sources(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).unwrap().flatten().flat_map(|e| if e.path().is_dir() { sources(&e.path()) } else { vec![e.path()] }).filter(|p| p.extension().is_some_and(|x| x == "rs")).collect()
}

/// What is kept is the model's last answer, byte for byte (or as its log says it was adapted by hand
/// since, to a later contract), the module that answer builds to on any
/// machine, and the report on it. The engine and what elements are written against know nothing of
/// willows.
#[test]
fn each_is_as_the_model_wrote_it_and_nothing_else_knows_of_willows() {
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("willows-built");
    let builder = Builder::new(&repo(), &work).unwrap();
    for name in TREES {
        let dir = made(name);
        let rounds = read(&dir.join("rounds/rounds.jsonl")).lines().count();
        let source = read(&dir.join("element.rs"));
        let log = read(&dir.join("log.md"));
        let adapted = log.split_once("## Adapted by hand").is_some_and(|(_, how)| how.contains(&sha256_hex(source.as_bytes())));
        assert!(adapted || source == read(&dir.join(format!("rounds/{rounds}.rs"))), "{name}");
        let module = std::fs::read(dir.join("element.wasm")).unwrap();
        assert!(builder.build_element(&source, &work.join(name)).unwrap() == module, "{name} builds to other bytes");
        assert!(read(&dir.join("report.md")).contains(&sha256_hex(&module)), "{name}");
        assert!(log.contains(&format!("Keeps everything it is held to, after {rounds} rounds")), "{name}");
    }
    for source in ["engine/src", "sdk/src", "play/src", "net/src"].iter().flat_map(|d| sources(&repo().join(d))) {
        assert!(!read(&source).to_lowercase().contains("willow"), "{}", source.display());
    }
}

/// A machine of its own: open ground, and nothing in its Gallery.
struct Grove {
    root: PathBuf,
    save: PathBuf,
}

/// Where on the garden's lawn trees are planted (x, z): in a puddle, and in dry ground.
const WET: [f32; 2] = [36.0, 50.0];
const DRY: [f32; 2] = [44.0, 50.0];
const OLD: [f32; 2] = [40.0, 42.0];
const NEW: [f32; 2] = [33.5, 43.0];

impl Grove {
    fn new() -> Grove {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("willows");
        std::fs::remove_dir_all(&root).ok();
        std::fs::create_dir_all(root.join("areas/modules")).unwrap();
        copy(&repo().join("areas/modules/garden.wasm"), &root.join("areas/modules/garden.wasm"));
        copy(&repo().join("areas/modules/ground.wasm"), &root.join("areas/modules/ground.wasm"));
        copy(&repo().join("rust-toolchain.toml"), &root.join("rust-toolchain.toml"));
        TREES.iter().for_each(|name| copy(&made(name), &root.join("made/elements").join(name)));
        Grove { save: root.join("grove.plateau"), root }
    }

    fn gallery(&self, args: &str) -> String {
        let args: Vec<String> = args.replace("SAVE", &self.save.display().to_string()).split_whitespace().map(String::from).collect();
        gallery::run(&self.root, &args).unwrap_or_else(|e| panic!("{args:?}: {e}"))
    }

    fn publish(&self, name: &str) -> Manifest {
        let said = self.gallery(&format!("publish {}", self.root.join("made/elements").join(name).display()));
        assert!(said.starts_with(&format!("published {name} ")), "{said}");
        Gallery::at(&self.root).resolve(name).unwrap()
    }

    /// Plants one from the Gallery, as large as it is made, and says which it is.
    fn plant(&self, name: &str, [x, z]: [f32; 2]) -> u32 {
        let y = ground(&mut self.open(), [x, z]);
        let said = self.gallery(&format!("place {name} --save SAVE --at {x},{y},{z}"));
        assert!(said.starts_with(&format!("placed {name}")), "{said}");
        self.open().placed.last().unwrap().id
    }

    fn open(&self) -> World {
        World::open(WorldSave::load(&self.save).unwrap(), None, &self.root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
    }

    /// Ten seconds go by with someone standing near, and the world is saved.
    fn ten_seconds(&self) -> World {
        let mut w = self.open();
        let mut body = Body { feet: [40.0, 0.0, 49.0], ..Body::of_size(PERSON) };
        for _ in 0..150 {
            assert!(w.apply_settled(Actor { id: "local", body: &mut body }, Action::Advance { ticks: 4 }).is_done());
        }
        w.save(&self.save).unwrap();
        w
    }
}

/// How high the ground is there: someone who stands on it sinks into the grass a little.
fn ground(w: &mut World, [x, z]: [f32; 2]) -> f32 {
    let stands = Body::standing(&mut w.combined(), [x.into(), 40.0, z.into()], PERSON).unwrap();
    stands.feet[1] as f32 + sinks(stands.on.unwrap(), PERSON)
}

/// What form each of `ids` has come to. None: it has no life.
fn forms<const N: usize>(w: &mut World, ids: [u32; N]) -> [Option<String>; N] {
    ids.map(|id| w.reading(id, None).map(|r| r.stage))
}

const GROWN: &str = "a weeping willow";
const WAITS: &str = "a cutting";

#[test]
fn a_grove_goes_on_by_its_own_hashes_and_one_tree_of_it_is_given_the_changed_rule() {
    let grove = Grove::new();
    let g = Gallery::at(&grove.root);
    assert_eq!(gallery::offer(&grove.root, "a weeping willow that loves water", Kind::Element), None, "there is none yet");
    let (willow, old) = (grove.publish("willow"), grove.publish("old-willow"));

    // Whoever asks for one now is offered it, in their own words or in those it was made from.
    for (words, of) in [("a willow", &willow), ("a willow that grows by the water", &willow), ("an old willow in full leaf that never grows", &old)] {
        let offered = gallery::best_offer(&g, words, Kind::Element).unwrap_or_else(|| panic!("nothing for {words:?}"));
        assert_eq!(offered.row.sha256, of.sha256, "{words}");
    }
    for (name, of) in [("willow", &willow), ("old-willow", &old)] {
        let brief: serde_json::Value = serde_json::from_str(&read(&made(name).join("brief.json"))).unwrap();
        let offer = gallery::offer(&grove.root, brief["asked"].as_str().unwrap(), Kind::Element).unwrap();
        assert!(offer.starts_with(&format!("The Gallery has {name} ({}", &of.sha256[..12])), "{offer}");
    }

    // A grove: one with its foot in water, one in dry ground, and one that is as old as it gets.
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
    let open = |save| World::open(save, None, &grove.root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
    let at = [WET[0], ground(&mut open(save.clone()), WET), WET[1]];
    let puddle = WaterBasin { center: at, shape: Shape::Box { half: [0.2; 3], round: 0.0 }, pad: 0.0 };
    save.water = vec![WaterBody { id: 1, level: at[1] + 0.03, seed_point: at, basins: vec![puddle], author: None }];
    open(save).save(&grove.save).unwrap();
    let (wet, dry, still) = (grove.plant("willow", WET), grove.plant("willow", DRY), grove.plant("old-willow", OLD));
    let mut w = grove.ten_seconds();
    assert_eq!(forms(&mut w, [wet, dry, still]), [Some(GROWN.into()), Some(WAITS.into()), None]);

    // The folders they were made in are renamed and the index is gone. It is the grove it was.
    TREES.iter().for_each(|name| std::fs::rename(grove.root.join("made/elements").join(name), grove.root.join("made/elements").join(format!("{name}-of-old"))).unwrap());
    std::fs::remove_file(grove.root.join("catalog/index.json")).unwrap();
    let again = grove.open();
    assert_eq!(again.hash(), w.hash());
    assert!(again.changed_modules.is_empty());
    assert!(grove.gallery("search willow").contains("old-willow"));

    // The same tree with its rule changed is another entry, made from the first: what of that one's
    // tests it no longer keeps, it says and why. The trees that stand are still what they were.
    std::fs::rename(grove.root.join("made/elements/wayside-willow-of-old"), grove.root.join("made/elements/wayside-willow")).unwrap();
    let wayside = grove.publish("wayside-willow");
    assert_eq!((wayside.lineage.relation, wayside.lineage.parent.as_ref()), (Relation::Remix, Some(&willow.sha256)));
    let review = grove.gallery("review wayside-willow");
    assert!(review.contains("in dry ground the cutting waits") && review.contains("no longer waits for water"), "{review}");
    let next = grove.plant("wayside-willow", NEW);
    let mut w = grove.ten_seconds();
    assert_eq!(forms(&mut w, [wet, dry, next]), [GROWN, WAITS, GROWN].map(|f| Some(f.into())));
    let module = |w: &World, id: u32| w.catalog.sha256_of(&w.find(id).unwrap().module).unwrap().to_string();
    assert_eq!([wet, dry, still, next].map(|id| module(&w, id)), [&willow, &willow, &old, &wayside].map(|m| m.sha256.clone()));

    // One of them is given the changed rule, and goes on growing where it waited.
    let said = grove.gallery(&format!("upgrade wayside-willow --save SAVE --element {dry} --commit"));
    assert!(said.contains("on a copy: taken back it is what it was"), "{said}");
    let mut w = grove.ten_seconds();
    assert_eq!(forms(&mut w, [wet, dry]), [GROWN, GROWN].map(|f| Some(f.into())));
    assert_eq!([wet, dry].map(|id| module(&w, id)), [&willow, &wayside].map(|m| m.sha256.clone()));
}
