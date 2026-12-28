//! The local Gallery (ISLAND_PLAN.md, I4): the carried oak, the fitted oak-hollow door and the
//! badger taken in as fixtures beside a few others, then found by what they are, inspected,
//! configured, placed, revised and remixed; its index lost and made again; and a saved world that
//! still opens, by its modules' hashes, after their folders were renamed. Nothing here asks Claude.

use std::path::{Path, PathBuf};

use plateau_engine::body::Body;
use plateau_engine::character::CharacterCatalog;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::gallery::{Gallery, Kind, Query, Relation, Reuse, configure};
use plateau_engine::live::{Action, Actor, Outcome, SculptTarget, World};
use plateau_engine::modules::{ModuleCheck, SavedModule, sha256_hex};
use plateau_engine::physics::Tool;
use plateau_engine::water::{WaterBasin, WaterBody};
use plateau_engine::Limits;
use plateau_make::gallery::{LINEAGE, best_offer, remix, run};

const PERSON: f32 = 1.7;
/// A spot on the garden's open lawn.
const LAWN: [f32; 3] = [38.0, 0.0, 50.0];
const DOOR: &str = "made/elements/oak-hollow-door";
const DOOR_MODULE: &str = "made/elements/oak-hollow-door/element.wasm";

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

/// A world's root of its own, holding copies of the repository's files `paths` (files or folders).
fn root_with(name: &str, paths: &[&str]) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("gallery").join(name);
    std::fs::remove_dir_all(&root).ok();
    for p in paths {
        copy(&repo().join(p), &root.join(p));
    }
    std::fs::copy(repo().join("rust-toolchain.toml"), root.join("rust-toolchain.toml")).unwrap();
    root
}

fn copy(from: &Path, to: &Path) {
    if from.is_dir() {
        for e in std::fs::read_dir(from).unwrap().flatten() {
            copy(&e.path(), &to.join(e.file_name()));
        }
    } else {
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(from, to).unwrap();
    }
}

/// The fixtures: the carried oak, the fitted door and the badger, and beside them a lantern, a
/// bench, the growing oak and the garden they are placed in.
const FIXTURES: [&str; 14] = [
    "elements/modules/tree.wasm",
    "elements/tree",
    "areas/modules/ground.wasm",
    DOOR,
    "made/characters/badger",
    "elements/modules/lantern.wasm",
    "elements/lantern/element.rs",
    "elements/modules/bench.wasm",
    "elements/bench/element.rs",
    "elements/modules/growing-oak.wasm",
    "elements/growing-oak/element.rs",
    "areas/modules/garden.wasm",
    "areas/garden/area.rs",
    "characters/modules/nimble-tiny.wasm",
];

fn gallery(root: &Path, args: &[&str]) -> Result<String, String> {
    run(root, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
}

/// The fixtures taken into `root`'s Gallery.
fn imported(name: &str) -> PathBuf {
    let root = root_with(name, &FIXTURES);
    let out = gallery(
        &root,
        &[
            "import",
            "elements/modules/tree.wasm",
            DOOR,
            "made/characters/badger",
            "elements/modules/lantern.wasm",
            "elements/modules/bench.wasm",
            "elements/modules/growing-oak.wasm",
            "characters/modules/nimble-tiny.wasm",
        ],
    )
    .unwrap();
    assert_eq!(out.lines().filter(|l| l.starts_with("added")).count(), 7, "{out}");
    root
}

fn names(hits: &[plateau_engine::gallery::Hit]) -> Vec<&str> {
    hits.iter().map(|h| h.row.name.as_str()).collect()
}

fn garden_save() -> WorldSave {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
    save
}

fn open(root: &Path, save: WorldSave) -> Result<World, String> {
    World::open(save, None, root, Limits::default(), ModuleCheck::Strict, PERSON).map(|(w, _)| w).map_err(|e| format!("{e:#}"))
}

fn place(world: &mut World, module: &str, params: Vec<f32>) -> u32 {
    let mut body = Body::standing(&mut world.combined(), [LAWN[0] as f64 - 3.0, 40.0, LAWN[2] as f64], PERSON).unwrap();
    let action = Action::Place { module: module.into(), pos: LAWN, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: None, params };
    match world.apply(Actor { id: "local", body: &mut body }, action) {
        Outcome::Done(s) => s.added[0],
        other => panic!("{module} was not placed: {other:?}"),
    }
}

#[test]
fn the_fixtures_are_found_by_what_they_are_and_what_they_do() {
    let root = imported("found");
    let g = Gallery::at(&root);

    // By what they do, observed of their bytes, and by what their authors say.
    let light = g.search(&Query::words("light")).unwrap();
    assert_eq!(light.first().map(|h| h.row.name.as_str()), Some("lantern"), "{:?}", names(&light));
    assert!(names(&light).contains(&"oak-hollow-door"), "the door's lantern is seen too: {:?}", names(&light));
    let door = g.search(&Query::words("a wooden door for a round opening")).unwrap();
    assert_eq!(names(&door).first(), Some(&"oak-hollow-door"), "{:?}", names(&door));
    let oak = g.search(&Query::words("oak")).unwrap();
    assert!(["tree", "oak-hollow-door", "growing-oak"].iter().all(|n| names(&oak).contains(n)), "{:?}", names(&oak));

    // By the name it shows, as much as by its entry's; and first what answers every word.
    let mut rows = g.index().unwrap().rows;
    let mut mine = rows.iter().find(|r| r.name == "tree").unwrap().clone();
    (mine.name, mine.shown) = ("my-oak".into(), "Red Oak".into());
    rows.push(mine);
    let red_oak = Query::words("red oak").rank(&rows);
    assert_eq!(names(&red_oak).first(), Some(&"my-oak"), "{:?}", names(&red_oak));
    assert!(red_oak.len() > 1 && red_oak[1].matched == ["oak"], "{red_oak:?}");
    let mut plain = rows[0].clone();
    (plain.name, plain.shown, plain.description) = ("wall".into(), "Wall".into(), "of red brick, by an oak".into());
    rows.retain(|r| r.name != "my-oak");
    rows.push(plain);
    assert_eq!(names(&Query::words("red oak").rank(&rows)).first(), Some(&"wall"), "all the words, though only in passing");

    // By kind, capability, size and license.
    let characters = g.search(&Query { kind: Some(Kind::Character), ..Query::default() }).unwrap();
    assert_eq!(names(&characters), ["badger", "nimble-tiny"]);
    let seats = g.search(&Query { capability: Some("seat".into()), ..Query::default() }).unwrap();
    assert_eq!(names(&seats), ["bench"]);
    let grows = g.search(&Query { words: "oak".into(), capability: Some("grows".into()), ..Query::default() }).unwrap();
    assert_eq!(names(&grows), ["growing-oak"]);
    let for_a_tiny = g.search(&Query { kind: Some(Kind::Character), size: Some("tiny".into()), ..Query::default() }).unwrap();
    assert_eq!(names(&for_a_tiny), ["nimble-tiny"], "the badger is 40 cm: nearer a person");
    assert!(g.search(&Query { license: Some("MIT".into()), ..Query::default() }).unwrap().is_empty());
    // A bench is for a person; a tiny is told it is too small for it.
    let bench = g.resolve("bench").unwrap();
    assert_eq!(bench.observed.fits, ["person"]);

    // What it is: its author's words apart from what was observed of it.
    let door = g.resolve("oak-hollow-door").unwrap();
    assert_eq!(door.kind, Kind::Element);
    assert_eq!(door.observed.name, "Oak Hollow Door");
    assert!(door.observed.capabilities.contains(&"light".to_string()));
    assert!(door.authored.description.starts_with("Cozy carved woodland arch doorway"), "{}", door.authored.description);
    assert_eq!(door.contract, plateau_engine::check::HOST);
    assert!(door.experimental && door.source.is_some() && door.pictures.len() == 6, "{door:?}");
    assert_eq!(door.imported_from.as_deref(), Some(DOOR_MODULE));
    let shown = gallery(&root, &["inspect", &door.sha256[..8]]).unwrap();
    assert!(shown.contains("The author says") && shown.contains("Observed of its bytes") && shown.contains("calls itself \"Oak Hollow Door\""), "{shown}");
    assert!(!shown.contains("Wrong with it"), "{shown}");
    // The prompt it was made from is kept, privately: never in the manifest or the index.
    let entry = g.entry_dir(&door.sha256);
    let prompt = std::fs::read_to_string(entry.join("private/prompt.md")).unwrap();
    assert!(prompt.starts_with("A cozy carved woodland arch doorway"), "{prompt}");
    for public in ["manifest.json", "../index.json"] {
        assert!(!std::fs::read_to_string(entry.join(public)).unwrap().contains("brass knocker"), "{public} tells the prompt");
    }
    let badger = g.resolve("badger").unwrap();
    let facts = badger.observed.character.as_ref().unwrap();
    assert!((facts.height - 0.4).abs() < 0.05 && badger.observed.capabilities.contains(&"jump".to_string()), "{badger:?}");

    // Taken in again: kept as it is.
    let again = gallery(&root, &["import", DOOR]).unwrap();
    assert!(again.starts_with("had"), "{again}");
    assert_eq!(g.resolve("oak-hollow-door").unwrap(), door);

    // A request it answers is offered without asking anyone to make it; one it does not, is not.
    let offered = best_offer(&g, "a wooden door for a round opening", Kind::Element).unwrap();
    assert_eq!(offered.row.name, "oak-hollow-door");
    assert!(best_offer(&g, "a spaceship with lasers", Kind::Element).is_none());
    assert!(best_offer(&g, "a wooden door", Kind::Character).is_none(), "a door is no one to become");
    let words = plateau_make::gallery::offer(&root, "a lantern that lights the path", Kind::Element).unwrap();
    assert!(words.contains("The Gallery has lantern") && words.contains("plateau gallery place"), "{words}");
}

#[test]
fn entries_are_named_by_their_bytes_and_the_index_is_made_from_them_alone() {
    let root = imported("index");
    let g = Gallery::at(&root);
    let before = g.index().unwrap();
    assert_eq!(before.rows.len(), 7);

    // Lost, or garbled: made again from the entries, the same.
    std::fs::remove_file(g.dir().join("index.json")).unwrap();
    assert_eq!(names(&g.search(&Query::words("light")).unwrap()).first(), Some(&"lantern"));
    assert_eq!(g.index().unwrap(), before);
    std::fs::write(g.dir().join("index.json"), "{ not an index").unwrap();
    assert_eq!(g.index().unwrap(), before);
    assert_eq!(gallery(&root, &["index"]).unwrap(), format!("7 entries in {}\n", g.dir().display()));

    // Named by a hash, six or more of its first digits, or a name only one has.
    let lantern = g.resolve("lantern").unwrap();
    assert_eq!(g.resolve(&lantern.sha256[..6]).unwrap(), lantern);
    assert!(g.resolve(&lantern.sha256[..5]).is_err(), "five digits name nothing");
    assert!(g.resolve("willow").unwrap_err().to_string().contains("no Gallery entry is named"));
    assert_eq!(lantern.placed_path(), format!("catalog/{}/lantern.wasm", lantern.sha256));

    // Bytes that are not what their folder is named: never used, reported, never lost from disk.
    let bench = g.resolve("bench").unwrap();
    let module = g.entry_dir(&bench.sha256).join(&bench.module);
    std::fs::write(&module, b"\0asm not the bench").unwrap();
    assert!(g.fetch(&bench.sha256).is_none());
    let index = g.index().unwrap();
    assert_eq!(index.rows.len(), 6);
    assert_eq!(index.broken.len(), 1, "{index:?}");
    assert!(index.broken[0].why.contains("not the bytes it is named by"), "{:?}", index.broken);
    assert!(gallery(&root, &["verify"]).unwrap_err().contains("broken"));
    assert!(module.exists(), "a broken entry is left where it is");
    // Taken in again from the module it was: whole again, the broken one kept aside.
    assert!(gallery(&root, &["import", "elements/modules/bench.wasm"]).unwrap().starts_with("added"));
    assert_eq!(g.index().unwrap(), before);
    assert!(std::fs::read_dir(g.dir()).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains(".broken-")));

    // A claim written into a manifest by hand is found out against the bytes; a tag grants nothing.
    let manifest = g.entry_dir(&lantern.sha256).join("manifest.json");
    let honest = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(&manifest, honest.replacen("\"light\",", "\"light\",\n      \"seat\",", 1)).unwrap();
    let wrong = g.verify(&lantern.sha256);
    assert!(wrong.iter().any(|w| w.contains("claims what its bytes do not show")), "{wrong:?}");
    std::fs::write(&manifest, &honest).unwrap();
    gallery(&root, &["describe", "lantern", "--tag", "seat", "--tag", "light"]).unwrap();
    assert!(g.verify(&lantern.sha256).is_empty());
    let seats = g.search(&Query { capability: Some("seat".into()), ..Query::default() }).unwrap();
    assert_eq!(names(&seats), ["bench"], "a tag is not a seat");
    assert_eq!(names(&g.search(&Query::words("seat")).unwrap()).first(), Some(&"lantern"), "but its words are searched");
    gallery(&root, &["verify"]).unwrap();
}

#[test]
fn a_saved_world_opens_by_its_modules_hashes_after_their_folders_are_renamed() {
    let root = root_with("renamed", &["areas/modules/garden.wasm", DOOR, "made/characters/badger"]);
    let mut world = open(&root, garden_save()).unwrap();
    let door = place(&mut world, DOOR_MODULE, Vec::new());
    let door_sha = world.catalog.sha256_of(DOOR_MODULE).unwrap().to_string();
    let path = root.join("world.plateau");
    world.save(&path).unwrap();
    let saved = WorldSave::load(&path).unwrap();
    assert_eq!(saved.recorded_hash(DOOR_MODULE), Some(door_sha.as_str()));

    // Renamed before it was in the Gallery: the world names what it needs, by its hash.
    std::fs::rename(root.join(DOOR), root.join("made/elements/front-door")).unwrap();
    let Err(why) = open(&root, saved.clone()) else { panic!("it opened without its door") };
    assert!(why.contains(DOOR_MODULE) && why.contains(&door_sha) && why.contains("Gallery"), "{why}");

    // In the Gallery, it opens as it was: the same bytes, under the name the world gave them.
    gallery(&root, &["import", "made/elements/front-door"]).unwrap();
    let mut world = open(&root, saved.clone()).unwrap();
    assert_eq!(world.find(door).unwrap().module, DOOR_MODULE);
    assert_eq!(world.catalog.sha256_of(DOOR_MODULE), Some(door_sha.as_str()));
    assert_eq!(world.element_name(door), "Oak Hollow Door");
    assert!(world.changed_modules.is_empty());
    world.save(&path).unwrap();
    assert_eq!(WorldSave::load(&path).unwrap().recorded_hash(DOOR_MODULE), Some(door_sha.as_str()));

    // Other bytes where it was: the Gallery's are used, never those, and never a later entry.
    std::fs::create_dir_all(root.join(DOOR)).unwrap();
    std::fs::copy(repo().join("elements/modules/lantern.wasm"), root.join(DOOR_MODULE)).unwrap();
    let world = open(&root, saved.clone()).unwrap();
    assert_eq!(world.catalog.sha256_of(DOOR_MODULE), Some(door_sha.as_str()));
    assert!(world.changed_modules.is_empty() && saved.changed_modules(&root).is_empty());

    // A character the same way.
    let badger = "made/characters/badger/character.wasm";
    let badger_sha = sha256_hex(&std::fs::read(root.join(badger)).unwrap());
    gallery(&root, &["import", "made/characters/badger"]).unwrap();
    std::fs::rename(root.join("made/characters/badger"), root.join("made/characters/brock")).unwrap();
    let mut characters = CharacterCatalog::new(root.clone(), Limits::default());
    characters.expect_hashes(&[SavedModule { path: badger.into(), sha256: badger_sha.clone() }], ModuleCheck::Strict);
    assert_eq!(characters.get_or_load(badger).unwrap().sha256, badger_sha);

    // And the area a world is made on.
    let garden = "areas/modules/garden.wasm";
    gallery(&root, &["import", garden]).unwrap();
    std::fs::rename(root.join("areas/modules"), root.join("areas/kept")).unwrap();
    let world = open(&root, saved).unwrap();
    assert_eq!(world.find(door).unwrap().module, DOOR_MODULE);
}

#[test]
fn a_placement_is_configured_within_its_ranges_and_keeps_its_entry_through_new_revisions() {
    let root = imported("placed");
    let g = Gallery::at(&root);
    let oak = g.resolve("growing-oak").unwrap();
    assert_eq!(oak.observed.params.len(), 1, "{:?}", oak.observed.params);
    assert_eq!(oak.observed.params[0].name, "body revision");

    // Its params by name, within their ranges; anything else refused before it is placed.
    assert_eq!(configure(&oak, &[]).unwrap(), [0.0]);
    assert_eq!(configure(&oak, &[("body revision".into(), 2.0)]).unwrap(), [2.0]);
    assert!(configure(&oak, &[("body revision".into(), 11.0)]).unwrap_err().to_string().contains("must be from 0 to 10"));
    assert!(configure(&oak, &[("height".into(), 2.0)]).unwrap_err().to_string().contains("has no parameter `height`"));
    let tree = g.resolve("tree").unwrap();
    assert!(configure(&tree, &[("height".into(), 2.0)]).unwrap_err().to_string().contains("declares no parameters"));
    assert!(gallery(&root, &["configure", "growing-oak", "body revision=1.5"]).unwrap().contains("[1.5]"), "the world refuses a half form when placed");

    // Placed from the Gallery into a saved world, through the world's own `apply`.
    let save = root.join("grove.plateau");
    open(&root, garden_save()).unwrap().save(&save).unwrap();
    let at = format!("{},{},{}", LAWN[0], LAWN[1], LAWN[2]);
    let out = gallery(&root, &["place", "growing-oak", "--save", save.to_str().unwrap(), "--at", &at]).unwrap();
    assert!(out.starts_with("placed growing-oak"), "{out}");
    assert!(gallery(&root, &["place", "badger", "--save", save.to_str().unwrap(), "--at", &at]).unwrap_err().contains("only an element is placed"));
    let saved = WorldSave::load(&save).unwrap();
    let placed = saved.elements.iter().find(|e| e.module == oak.placed_path()).expect("placed by its entry").module.clone();
    assert_eq!(saved.recorded_hash(&oak.placed_path()), Some(oak.sha256.as_str()));

    // A new revision of what its author says: the bytes, and so the placement, stay.
    let out = gallery(&root, &["describe", "growing-oak", "--description", "An acorn that grows into a climbable oak.", "--license", "CC-BY-4.0"]).unwrap();
    assert!(out.contains("revision 2"), "{out}");
    let revised = g.resolve("growing-oak").unwrap();
    assert_eq!((revised.revision, revised.placed_path(), &revised.observed), (2, oak.placed_path(), &oak.observed));
    assert_eq!(g.revisions(&oak.sha256), std::slice::from_ref(&oak));
    assert_eq!(g.search(&Query { license: Some("cc-by-4.0".into()), ..Query::default() }).unwrap().len(), 1);

    // A fix is a new entry naming the old one: offered, never put in its place.
    let fix = root.join("made/elements/growing-oak-fix");
    std::fs::create_dir_all(&fix).unwrap();
    std::fs::copy(repo().join("elements/modules/tree.wasm"), fix.join("element.wasm")).unwrap();
    let lineage = format!("{{\"relation\": \"fix\", \"parent\": \"{}\"}}", oak.sha256);
    std::fs::write(fix.join(LINEAGE), lineage).unwrap();
    // `tree.wasm` was taken in already as itself: a fix needs bytes of its own.
    assert!(gallery(&root, &["publish", fix.to_str().unwrap()]).unwrap().starts_with("already published"));
    std::fs::remove_dir_all(g.entry_dir(&tree.sha256)).unwrap();
    let out = gallery(&root, &["publish", fix.to_str().unwrap(), "--name", "growing-oak-fix"]).unwrap();
    assert!(out.starts_with("published growing-oak-fix"), "{out}");
    let fixed = g.resolve("growing-oak-fix").unwrap();
    assert_eq!((fixed.lineage.relation, fixed.lineage.parent.as_deref()), (Relation::Fix, Some(oak.sha256.as_str())));
    assert!(gallery(&root, &["inspect", "growing-oak-fix"]).unwrap().contains(&format!("fix of growing-oak ({})", oak.sha256)));
    let world = open(&root, saved).unwrap();
    let id = world.placed.iter().find(|p| p.module == placed).unwrap().id;
    assert_eq!(world.catalog.sha256_of(&world.find(id).unwrap().module), Some(oak.sha256.as_str()));
}

#[test]
fn a_remix_keeps_its_lineage_and_its_authors_terms() {
    let root = imported("remixed");
    let g = Gallery::at(&root);
    let door = g.resolve("oak-hollow-door").unwrap();

    // Its source, to be changed, beside a note of what it came from.
    let out = gallery(&root, &["remix", "oak-hollow-door", "--name", "round-door"]).unwrap();
    assert!(out.contains("plateau check-element round-door"), "{out}");
    let dir = root.join("made/elements/round-door");
    let source = std::fs::read_to_string(dir.join("element.rs")).unwrap();
    assert_eq!(source, std::fs::read_to_string(repo().join(DOOR).join("element.rs")).unwrap());
    assert!(gallery(&root, &["remix", "oak-hollow-door", "--name", "round-door"]).unwrap_err().contains("is there already"));

    // Changed and built as `plateau check-element` builds it, then published: a new entry naming it.
    let changed = source.replacen("Oak Hollow Door", "Round Door", 1);
    assert_ne!(changed, source, "the door names itself");
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("gallery-build");
    let builder = plateau_make::Builder::new(&repo(), &work).unwrap();
    let bytes = builder.build_element(&changed, &dir).unwrap();
    std::fs::write(dir.join("element.rs"), &changed).unwrap();
    std::fs::write(dir.join("element.wasm"), &bytes).unwrap();
    let out = gallery(&root, &["publish", dir.to_str().unwrap(), "--tag", "door", "--tag", "round", "--author", "a tester"]).unwrap();
    assert!(out.starts_with("published round-door"), "{out}");
    let round = g.resolve("round-door").unwrap();
    assert_eq!((round.lineage.relation, round.lineage.parent.as_deref()), (Relation::Remix, Some(door.sha256.as_str())));
    assert_eq!(round.observed.name, "Round Door");
    assert_eq!((round.authored.author.as_str(), round.authored.tags.as_slice()), ("a tester", ["door".to_string(), "round".to_string()].as_slice()));
    assert_ne!(round.sha256, door.sha256);
    assert_eq!(g.resolve("oak-hollow-door").unwrap(), door, "the original is untouched");
    assert!(names(&g.search(&Query::words("round door")).unwrap()).starts_with(&["round-door"]));

    // What its author allows: used, not remixed.
    gallery(&root, &["describe", "lantern", "--reuse", "use"]).unwrap();
    assert_eq!(g.resolve("lantern").unwrap().authored.reuse, Reuse::Use);
    let refused = remix(&root, &g, &g.resolve("lantern").unwrap(), "brighter").unwrap_err();
    assert!(refused.contains("allows it to be used, not remixed"), "{refused}");
    assert!(!root.join("made/elements/brighter").exists());

    // What kept no source is configured and placed, not remixed.
    let loose = root.join("loose");
    std::fs::create_dir_all(&loose).unwrap();
    std::fs::copy(repo().join("elements/modules/sign.wasm"), loose.join("sign.wasm")).unwrap();
    gallery(&root, &["publish", loose.join("sign.wasm").to_str().unwrap()]).unwrap();
    let sign = g.resolve("sign").unwrap();
    assert!(sign.source.is_none());
    assert!(gallery(&root, &["remix", "sign", "--name", "sign2"]).unwrap_err().contains("kept no source"));

    // A draft that breaks a law is not published.
    let bad = root.join("made/elements/broken");
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join("element.wasm"), b"\0asm\x01\0\0\0").unwrap();
    let refused = gallery(&root, &["publish", bad.to_str().unwrap()]).unwrap_err();
    assert!(refused.contains("was not published"), "{refused}");
    assert_eq!(g.index().unwrap().rows.len(), 9);
}

#[test]
fn the_first_placement_already_requires_the_entrys_exact_bytes() {
    let root = imported("first-placement");
    let g = Gallery::at(&root);
    let lamp = g.resolve("lantern").unwrap();
    let path = root.join("world.plateau");
    open(&root, garden_save()).unwrap().save(&path).unwrap();
    let before = std::fs::read(&path).unwrap();
    // A full hash resolves directly, even when the index would omit a damaged entry.
    std::fs::copy(root.join("elements/modules/bench.wasm"), root.join(lamp.placed_path())).unwrap();
    let why = gallery(&root, &["place", &lamp.sha256, "--save", path.to_str().unwrap(), "--at", "38,0,50"]).unwrap_err();
    assert!(why.contains(&lamp.sha256), "{why}");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let save = WorldSave::load(&path).unwrap();
    assert!(save.read_module(&lamp.placed_path(), &root, ModuleCheck::AcceptChanged).is_err());
}

#[test]
fn discovering_the_palette_keeps_the_version_the_world_loaded() {
    let root = imported("discover");
    let lamp = Gallery::at(&root).resolve("lantern").unwrap();
    let module = "elements/modules/lantern.wasm";
    let path = root.join("world.plateau");
    let mut world = open(&root, garden_save()).unwrap();
    place(&mut world, module, Vec::new());
    std::fs::copy(root.join("elements/modules/bench.wasm"), root.join(module)).unwrap();
    // Even an unsaved placement has to survive a palette rescan.
    let needed = world.modules_needed();
    world.catalog.forget_drafts(&needed);
    world.catalog.discover();
    world.save(&path).unwrap();
    for check in [ModuleCheck::AcceptChanged, ModuleCheck::Strict] {
        let saved = WorldSave::load(&path).unwrap();
        assert_eq!(saved.recorded_hash(module), Some(lamp.sha256.as_str()));
        let (mut world, _) = World::open(saved, None, &root, Limits::default(), check, PERSON).unwrap();
        let palette = world.catalog.discover();
        assert!(palette.iter().any(|e| e.module == module && e.sha256 == lamp.sha256));
        assert!(world.catalog.changed_modules().is_empty());
        world.save(&path).unwrap();
        assert_eq!(WorldSave::load(&path).unwrap().recorded_hash(module), Some(lamp.sha256.as_str()));
    }
}

#[test]
fn metadata_edits_are_atomic_and_a_stale_index_is_repaired() {
    let root = imported("metadata");
    let g = Gallery::at(&root);
    let lamp = g.resolve("lantern").unwrap();
    let index = g.dir().join("index.json");
    let before = std::fs::read(&index).unwrap();
    assert!(gallery(&root, &["describe", "lantern", "--name", "streetlight", "--reuse", "invalid"]).is_err());
    assert_eq!(g.resolve("lantern").unwrap(), lamp);
    assert!(g.revisions(&lamp.sha256).is_empty());
    assert_eq!(std::fs::read(&index).unwrap(), before);
    gallery(&root, &["describe", "lantern", "--name", "streetlight", "--reuse", "use"]).unwrap();
    let current = std::fs::read(&index).unwrap();
    std::fs::write(&index, before).unwrap();
    assert_eq!(g.resolve("streetlight").unwrap().revision, 2);
    assert!(g.resolve("lantern").is_err());
    assert_eq!(std::fs::read(&index).unwrap(), current);
    let offer = |name, kind| plateau_make::gallery::offer(&root, name, kind).unwrap();
    assert!(!offer("streetlight", Kind::Element).contains("gallery remix"));
    assert!(!offer("nimble-tiny", Kind::Character).contains("gallery remix"));
    let badger = offer("badger", Kind::Character);
    assert!(badger.contains(&format!("--character {}", g.resolve("badger").unwrap().placed_path())));
    assert!(badger.contains("gallery remix") && !badger.contains("gallery place"), "{badger}");
}

/// Two carved oaks in wet ground, saved in `root`; the first is upgraded from the command line. It
/// is shown what would change, tried on a copy, and changed only when that is asked for.
#[test]
fn one_carved_oak_is_shown_its_upgrade_then_given_it() {
    let root = root_with(
        "upgrade",
        &["elements/modules/tree.wasm", "elements/tree", "elements/modules/spreading-oak.wasm", "elements/spreading-oak", "elements/modules/bench.wasm", "areas/modules/ground.wasm", "areas/modules/garden.wasm"],
    );
    // Named after what it was made from, and taken in before it all the same.
    let out = gallery(&root, &["import", "elements/modules/spreading-oak.wasm", "elements/modules/bench.wasm", "elements/modules/tree.wasm"]).unwrap();
    assert_eq!(out.lines().filter(|l| l.starts_with("added")).count(), 3, "{out}");
    let g = Gallery::at(&root);
    let (tree, spreading) = (g.resolve("tree").unwrap(), g.resolve("spreading-oak").unwrap());
    assert_eq!(spreading.lineage.parent.as_ref(), Some(&tree.sha256));
    let held: Vec<&str> = spreading.authored.tests.cases.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(held.len(), 5);
    assert_eq!(held[..2], ["a bite out of its trunk stays open", "it stands whole in wet ground"], "the oak's own tests first");
    assert_eq!(g.descendants(&tree.sha256).iter().map(|m| &m.sha256).collect::<Vec<_>>(), [&spreading.sha256]);
    assert!(g.descendants(&spreading.sha256).is_empty());

    let review = gallery(&root, &["review", "spreading-oak"]).unwrap();
    for line in ["replaces property name: Oak Tree -> Spreading oak", "adds property `grows`", "adds property form 2: an oak with a new bough", "adds test \"over wet ground it puts out a bough\"", "passes test \"a bite out of its trunk stays open\""] {
        assert!(review.contains(line), "no {line:?} in\n{review}");
    }

    let mut save = garden_save();
    let oaks = [[36.0, 0.07, 50.0], [44.0, 0.07, 50.0]];
    for (i, center) in oaks.into_iter().enumerate() {
        save.water.push(WaterBody {
            id: i as u32 + 1,
            level: center[1] + 0.03,
            seed_point: center,
            basins: vec![WaterBasin { center, shape: Shape::Box { half: [0.2; 3], round: 0.0 }, pad: 0.0 }],
            author: None,
        });
    }
    let mut world = open(&root, save).unwrap();
    let mut body = Body::of_size(PERSON);
    body.feet = [40.0, 0.0, 54.0];
    for pos in oaks {
        let action = Action::Place { module: tree.placed_path(), pos, yaw: 0.0, rot: None, scale: 0.5, fitted: false, opening: None, seed: Some(5), params: vec![] };
        assert!(world.apply_settled(Actor { id: "local", body: &mut body }, action).is_done());
    }
    for id in [1, 2] {
        let [x, y, z] = world.find(id).unwrap().pos;
        let hit = [x, y + 0.5, z + 0.12];
        let edit = Edit::carve(Shape::Sphere { radius: 0.06 }, hit, 0.0, None, PERSON);
        let action = Action::Sculpt { edit, hit, tool: Tool::Saw, target: SculptTarget::Element(id) };
        assert!(world.apply_settled(Actor { id: "local", body: &mut body }, action).is_done());
    }
    let path = root.join("oaks.plateau");
    world.save(&path).unwrap();
    let before = std::fs::read(&path).unwrap();
    let file = path.to_str().unwrap();

    // Shown, and nothing changed.
    let shown = gallery(&root, &["upgrade", "spreading-oak", "--save", file, "--element", "1"]).unwrap();
    for line in ["adds property `grows`", "passes test \"it grows on around a bite\"", "on a copy: what was carved and cut of it stays", "on a copy: 10 s on it is an oak with a new bough", "on a copy: taken back it is what it was", "nothing was changed: --commit makes it so"] {
        assert!(shown.contains(line), "no {line:?} in\n{shown}");
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
    // What is not made from it, what is not theirs and what is not there are refused, the save as it was.
    for (args, why) in [
        (vec!["upgrade", "bench", "--save", file, "--element", "1", "--commit"], "was not made from"),
        (vec!["upgrade", "spreading-oak", "--save", file, "--element", "1", "--player", "bea", "--commit"], "only its owner"),
        (vec!["upgrade", "spreading-oak", "--save", file, "--element", "9", "--commit"], "no element 9"),
        (vec!["upgrade", "spreading-oak", "--save", file, "--commit"], "upgrade what?"),
    ] {
        let said = gallery(&root, &args).unwrap_err();
        assert!(said.contains(why), "{said}");
        assert_eq!(std::fs::read(&path).unwrap(), before, "{why}");
    }

    let done = gallery(&root, &["upgrade", "spreading-oak", "--save", file, "--element", "1", "--commit"]).unwrap();
    assert!(done.contains("Oak Tree upgraded to Spreading oak"), "{done}");
    let was = WorldSave::from_text(&String::from_utf8(before).unwrap()).unwrap();
    let mut world = open(&root, WorldSave::load(&path).unwrap()).unwrap();
    assert_eq!(world.find(2), Some(&was.elements[1]), "the other is as it was");
    assert_eq!((world.find(1).unwrap().module.as_str(), &world.find(1).unwrap().local_edits), (spreading.placed_path().as_str(), &was.elements[0].local_edits));
    for _ in 0..15 {
        assert!(world.apply_settled(Actor { id: "local", body: &mut body }, Action::Advance { ticks: 4 }).is_done());
    }
    assert_eq!(world.life(1).unwrap().value.form, 2);
    assert_eq!(world.life(2), None);
}

/// A remix that breaks what its parent did is not published until its maker says it is meant to,
/// and the change says why; a character is upgraded as an element is.
#[test]
fn a_remix_is_held_to_its_parents_tests_unless_it_says_why_not() {
    let root = root_with("held", &["characters/modules/nimble-tiny.wasm", "characters/nimble-tiny", "areas/modules/ground.wasm", "areas/modules/garden.wasm"]);
    let tests = |cases: &str, changed: &str| format!("{{\"cases\": [{cases}], \"changed\": [{changed}]}}");
    let case = |name: &str, expect: &str| format!("{{\"name\": \"{name}\", \"steps\": [{{\"walk\": 2}}, {{\"expect\": {expect}}}]}}");
    let write = |path: &Path, text: String| std::fs::write(path.join("tests.json"), text).unwrap();
    let nimble = root.join("characters/nimble-tiny");
    write(&nimble, tests(&case("it is small", "{\"tall\": [0.01, 0.04], \"can\": [\"walk\"]}"), ""));
    gallery(&root, &["import", "characters/modules/nimble-tiny.wasm"]).unwrap();
    let g = Gallery::at(&root);
    let old = g.resolve("nimble-tiny").unwrap();

    let said = gallery(&root, &["remix", "nimble-tiny", "--name", "nimble-person"]).unwrap();
    assert!(said.contains("held to the 1 tests of nimble-tiny"), "{said}");
    let made = root.join("made/characters/nimble-person");
    let source = std::fs::read_to_string(made.join("character.rs")).unwrap();
    let low = "clamp(v, 0.01, 0.04) } else { TINY }";
    assert_eq!(source.matches(low).count(), 1);
    let taller = source.replace(low, "clamp(v, 0.3, 0.5) } else { 0.4 }");
    let wasm = plateau_make::Builder::new(&repo(), &root.join("work")).unwrap().build_character(&taller, &made).unwrap();
    std::fs::write(made.join("character.wasm"), wasm).unwrap();

    let broke = gallery(&root, &["publish", made.to_str().unwrap()]).unwrap_err();
    assert!(broke.contains("BROKE test \"it is small\": step 2: it is this tall"), "{broke}");
    write(&made, tests(&case("it is small", "{\"tall\": [0.3, 0.5]}"), ""));
    let quiet = gallery(&root, &["publish", made.to_str().unwrap()]).unwrap_err();
    assert!(quiet.contains("say why"), "{quiet}");
    write(&made, tests(&case("it is as tall as a badger", "{\"tall\": [0.3, 0.5], \"went\": [0.2, 4]}"), "{\"name\": \"it is small\", \"why\": \"it is grown up\"}"));
    let review = gallery(&root, &["review", made.to_str().unwrap()]).unwrap();
    assert!(review.contains("removes test \"it is small\" (it is grown up)") && review.contains("replaces property height"), "{review}");
    gallery(&root, &["publish", made.to_str().unwrap()]).unwrap();

    // The player who is the one becomes the other, and no one else does.
    let mut world = open(&root, garden_save()).unwrap();
    for who in ["ann", "bea"] {
        let mut body = Body::standing(&mut world.combined(), [LAWN[0] as f64, 40.0, LAWN[2] as f64], PERSON).unwrap();
        let action = Action::Become { module: old.placed_path(), params: vec![], seed: None };
        assert!(world.apply_settled(Actor { id: who, body: &mut body }, action).is_done());
    }
    let path = root.join("two.plateau");
    world.save(&path).unwrap();
    let file = path.to_str().unwrap();
    let done = gallery(&root, &["upgrade", "nimble-person", "--save", file, "--character", "--player", "ann", "--commit"]).unwrap();
    assert!(done.contains("10 s on you are"), "{done}");
    let world = open(&root, WorldSave::load(&path).unwrap()).unwrap();
    let is = |who: &str| world.active_character(who).unwrap().sha256.clone();
    assert_eq!((is("ann"), is("bea")), (g.resolve("nimble-person").unwrap().sha256, old.sha256));
}

#[test]
fn site_exports_keep_the_loaded_door_even_after_its_file_is_rebuilt() {
    let root = root_with("site-pin", &["areas/modules/garden.wasm", DOOR]);
    let mut world = open(&root, garden_save()).unwrap();
    let door = place(&mut world, DOOR_MODULE, Vec::new());
    let sha = world.catalog.sha256_of(DOOR_MODULE).unwrap().to_string();
    gallery(&root, &["import", DOOR]).unwrap();
    std::fs::copy(repo().join("elements/modules/lantern.wasm"), root.join(DOOR_MODULE)).unwrap();

    // Export before the first save, then copy the site after opening by Gallery hash.
    let site = root.join("site.plateau");
    world.sealed_save().unwrap().save(&site).unwrap();
    let saved = WorldSave::load(&site).unwrap();
    assert_eq!(saved.recorded_hash(DOOR_MODULE), Some(sha.as_str()));
    let world = open(&root, saved).unwrap();
    assert_eq!(world.element_name(door), "Oak Hollow Door");
    let copy = root.join("element.plateau");
    world.to_save().save_sealed(&copy, &root).unwrap();
    assert_eq!(WorldSave::load(&copy).unwrap().recorded_hash(DOOR_MODULE), Some(sha.as_str()));
}

#[test]
fn duplicate_bytes_keep_the_published_tests_until_explicitly_revised() {
    let root = root_with("duplicate-tests", &["areas/modules/ground.wasm", "elements/modules/tree.wasm", "elements/tree"]);
    gallery(&root, &["import", "elements/modules/tree.wasm"]).unwrap();
    let g = Gallery::at(&root);
    let entry = g.resolve("tree").unwrap();
    assert_eq!(entry.authored.tests.cases.len(), 2);
    std::fs::copy(root.join("elements/modules/tree.wasm"), root.join("another.wasm")).unwrap();
    gallery(&root, &["import", "another.wasm"]).unwrap();
    let update = ["publish", "another.wasm", "--update-tests"];
    assert!(gallery(&root, &update).unwrap_err().contains("tests.json"));
    let mut revised = entry.authored.tests.clone();
    revised.cases.pop();
    std::fs::write(root.join("tests.json"), serde_json::to_string(&revised).unwrap()).unwrap();
    gallery(&root, &["publish", "another.wasm"]).unwrap();
    let kept = g.manifest(&entry.sha256).unwrap();
    assert_eq!(kept.revision, entry.revision);
    assert_eq!(kept.authored.tests, entry.authored.tests);
    gallery(&root, &update).unwrap();
    let changed = g.manifest(&entry.sha256).unwrap();
    assert_eq!(changed.revision, entry.revision + 1);
    assert_eq!(changed.authored.tests, revised);
}

/// After a change of the contract an old build is kept beside the new one, and every command that named
/// the thing asked for a hash (hand test, G49).
#[test]
fn a_name_means_the_entry_that_can_be_used_and_the_old_one_goes_by_its_hash() {
    let root = imported("old-beside-new");
    let g = Gallery::at(&root);
    let old = g.resolve("lantern").unwrap();
    // Built for another contract, as it was before the change.
    let manifest = g.entry_dir(&old.sha256).join("manifest.json");
    let then = std::fs::read_to_string(&manifest).unwrap().replacen(&old.contract, "plateau:region@0.1.0", 1);
    std::fs::write(&manifest, then).unwrap();
    std::fs::remove_file(g.dir().join("index.json")).unwrap();
    // Alone it still goes by its name.
    assert_eq!(g.resolve("lantern").unwrap().sha256, old.sha256);
    assert!(g.resolve("lantern").unwrap().refusal().is_some());

    // Built again to other bytes: here the same with a note (a custom section) after it.
    let module = root.join("elements/modules/lantern.wasm");
    let build = |note: u8| {
        let bytes = [&std::fs::read(repo().join("elements/modules/lantern.wasm")).unwrap()[..], &[0, 3, 1, b'n', note]].concat();
        std::fs::write(&module, bytes).unwrap();
        gallery(&root, &["import", "elements/modules/lantern.wasm"]).unwrap();
    };
    build(1);
    let new = g.resolve("lantern").unwrap();
    assert!(new.sha256 != old.sha256 && new.refusal().is_none());
    assert_eq!(g.resolve(&old.sha256[..12]).unwrap().sha256, old.sha256);
    assert!(gallery(&root, &["inspect", "lantern"]).unwrap().contains(&new.sha256[..12]));

    // Two that can be used are two, and only they are named.
    build(2);
    let why = g.resolve("lantern").unwrap_err().to_string();
    assert!(why.contains("2 Gallery entries") && why.contains(&new.sha256[..12]) && !why.contains(&old.sha256[..12]), "{why}");
}

/// The number of a contract does not say everything: a build from while it was still being changed
/// names the same one and is refused all the same, and stood in the way of the one that runs.
#[test]
fn a_name_does_not_mean_a_module_the_engine_refuses_though_it_names_the_same_contract() {
    let root = imported("same-number");
    let g = Gallery::at(&root);
    let good = g.resolve("lantern").unwrap();
    // The same, but giving something under a name the engine does not know.
    let name = b"affordances";
    let bytes = std::fs::read(repo().join("elements/modules/lantern.wasm")).unwrap();
    let at: Vec<usize> = (0..bytes.len() - name.len()).filter(|&i| &bytes[i..i + name.len()] == name).collect();
    assert!(!at.is_empty(), "the lantern no longer gives {}", String::from_utf8_lossy(name));
    let mut other = bytes.clone();
    at.iter().for_each(|&i| other[i] = b'x');
    let sha = plateau_engine::modules::sha256_hex(&other);
    let dir = g.entry_dir(&sha);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lantern.wasm"), &other).unwrap();
    let manifest = std::fs::read_to_string(g.entry_dir(&good.sha256).join("manifest.json")).unwrap();
    std::fs::write(dir.join("manifest.json"), manifest.replace(&good.sha256, &sha)).unwrap();

    let old = g.manifest(&sha).unwrap();
    assert_eq!(old.contract, good.contract);
    assert!(old.refusal().is_some_and(|why| why.contains("which the engine does not use")), "{:?}", old.refusal());
    assert_eq!(g.resolve("lantern").unwrap().sha256, good.sha256);
    let found = gallery(&root, &["search", "lantern"]).unwrap();
    assert!(found.lines().next().unwrap().contains(&good.sha256[..12]), "{found}");
    assert!(found.lines().last().is_some_and(|l| l.contains(&sha[..12]) && l.contains("needs rebuilding")), "{found}");
}
