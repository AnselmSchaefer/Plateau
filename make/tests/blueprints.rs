//! Blueprints from the command line (ISLAND_PLAN.md, I4): something built by hand kept as a design,
//! tried without a trace, begun, gone on with and taken up offline, and a design drawn up around it
//! by a script that stands in for the model. What a blueprint is and comes to is
//! `engine/tests/blueprints.rs`'s.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use plateau_engine::blueprint::{Blueprint, Work};
use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::gallery::{Gallery, Kind};
use plateau_engine::live::{Action, Actor, SculptTarget, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::rules::AreaPolicy;
use plateau_engine::{Limits, Material, SIZES};
use plateau_make::design::{Asked, Job, asked_from, begin, blueprint_guide, wanted};
use plateau_make::{Made, Scripted, blueprint, gallery};

const PERSON: f32 = SIZES[1].1;

fn repo() -> &'static Path {
    static REPO: OnceLock<PathBuf> = OnceLock::new();
    REPO.get_or_init(|| Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().canonicalize().unwrap())
}

/// A root of the test's own with what the worlds here are made of, and a world in it: the garden with
/// a bank of soil on its lawn, Ann's.
struct Bank {
    root: PathBuf,
    save: PathBuf,
}

impl Bank {
    fn new(test: &str) -> Bank {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("blueprints").join(test);
        std::fs::remove_dir_all(&root).ok();
        for file in ["areas/modules/garden.wasm", "elements/modules/bench.wasm", "elements/modules/lantern.wasm", "elements/modules/hobbit-door.wasm"] {
            std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            std::fs::copy(repo().join(file), root.join(file)).unwrap();
        }
        let bank = Edit::add(Shape::Box { half: [3.0, 2.5, 3.0], round: 0.1 }, [32.0, 1.5, 46.0], 0.0, Material::Soil, PERSON);
        let mut save = WorldSave::new("The walled garden", 7, vec![bank]);
        save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
        save.rules.set_area(AreaPolicy::owned([0, 0], "ann"));
        save.rules.economy = false;
        save.mode = WorldMode::World;
        let path = root.join("home.plateau");
        save.save_sealed(&path, &root).unwrap();
        Bank { save: path, root }
    }

    fn open(&self) -> World {
        World::open(WorldSave::load(&self.save).unwrap(), None, &self.root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
    }

    /// Something Ann does with her own hands, and saves.
    fn by_hand(&self, actions: impl IntoIterator<Item = Action>) {
        let mut w = self.open();
        let mut body = Body { feet: [32.0, 0.0, 53.0], ..Body::of_size(PERSON) };
        for action in actions {
            let out = w.apply_settled(Actor { id: "ann", body: &mut body }, action);
            assert!(out.is_done(), "{out:?}");
        }
        w.save(&self.save).unwrap();
    }

    /// The staircase of `engine/tests/blueprints.rs`: a landing floored with stone, three treads and a
    /// lantern.
    fn with_stairs(self) -> Bank {
        let stone = Some(Material::Stone);
        let mut all = vec![stroke(None, [31.1, 0.5, 47.8], [32.9, 3.0, 49.1]), stroke(stone, [31.1, 0.4, 47.8], [32.9, 0.8, 49.1])];
        all.extend([0.6, 0.4, 0.2].into_iter().enumerate().map(|(n, top)| {
            let z = 49.1 + 0.4 * n as f32;
            stroke(stone, [31.2, -0.2, z], [32.8, top, z + 0.4])
        }));
        all.push(Action::Place { module: "elements/modules/lantern.wasm".into(), pos: [31.4, 0.8, 48.3], yaw: 0.5, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: vec![] });
        self.by_hand(all);
        self
    }

    fn run(&self, command: &str) -> Result<String, String> {
        let args: Vec<String> = command.replace("SAVE", &format!("--player ann --save {}", self.save.display())).split_whitespace().map(String::from).collect();
        blueprint::run(&self.root, &args)
    }

    fn did(&self, command: &str) -> String {
        self.run(command).unwrap_or_else(|why| panic!("{command}: {why}"))
    }

    fn publish(&self, path: &str) -> String {
        gallery::run(&self.root, &["publish".into(), self.root.join(path).display().to_string()]).unwrap()
    }

    fn text(&self) -> String {
        std::fs::read_to_string(&self.save).unwrap()
    }

    /// The staircase captured as `stairs` and kept in the Gallery.
    fn captured(&self) -> String {
        let said = self.did("capture SAVE --from 30.5,-0.5,47 --to 33.5,3.5,51 --at 32,0.8,49 --name stairs");
        self.publish("made/blueprints/stairs");
        said
    }

    /// An exact design asked for in the words `words`, begun as `name`, and what came of the script's
    /// answers.
    fn drawn(&self, name: &str, words: &str, at: &str, script: &mut Scripted) -> Result<Made, String> {
        let args: Vec<String> = at.split_whitespace().chain(["--exact"]).map(String::from).collect();
        let asked = asked_from(&self.root, words, &args)?;
        begin(&self.root, name, &asked, &self.save)?;
        self.on(name, script)
    }

    /// What `plateau design` does with `words` and `args`: the design's name, and what came of it.
    fn asks(&self, words: &str, args: &str, script: &mut Scripted) -> Result<(String, Made), String> {
        let args = args.replace("SAVE", &format!("--save {}", self.save.display()));
        let args: Vec<String> = [words].into_iter().filter(|w| !w.is_empty()).chain(args.split_whitespace()).map(String::from).collect();
        let wanted = wanted(&self.root, &args)?;
        let dir = self.root.join("made/blueprints").join(&wanted.name);
        let asked = Asked::read(&dir)?;
        let made = Job::open(&self.root, &dir, &asked, wanted.built.as_ref())?.work(script, &mut |_| {})?;
        Ok((wanted.name, made))
    }

    fn on(&self, name: &str, script: &mut Scripted) -> Result<Made, String> {
        let dir = self.root.join("made/blueprints").join(name);
        let asked = Asked::read(&dir)?;
        Job::open(&self.root, &dir, &asked, None)?.work(script, &mut |_| {})
    }
}

fn stroke(of: Option<Material>, lo: [f32; 3], hi: [f32; 3]) -> Action {
    let (half, center) = ([0, 1, 2].map(|k| 0.5 * (hi[k] - lo[k])), [0, 1, 2].map(|k| 0.5 * (hi[k] + lo[k])));
    let shape = Shape::Box { half, round: 0.0 };
    let (edit, tool) = match of {
        Some(of) => (Edit::add(shape, center, 0.0, of, PERSON), Tool::Pickaxe),
        None => (Edit::carve(shape, center, 0.0, None, PERSON), Tool::Shovel),
    };
    Action::Sculpt { edit, hit: center, tool, target: SculptTarget::Terrain { aimed: None } }
}

fn json(design: &str) -> String {
    format!("Here it is.\n\n```json\n{design}\n```\n")
}

/// A room behind the staircase, as a writer names things: by their names.
const ROOM: &str = r#"{
  "name": "a room behind the stairs",
  "does": "A way in from the landing, a round-cornered room and a door.",
  "builder": 1700,
  "steps": [
    {"id": "stairs", "work": {"build": {"blueprint": "stairs", "at": [0, 0, 0]}}},
    {"id": "way-in", "work": {"dig": {"box": {"lo": [-600, 0, -2300], "hi": [600, 2100, -1100]}}}},
    {"id": "room", "work": {"dig": {"box": {"lo": [-1500, 0, -4700], "hi": [1500, 2300, -2200]}}}},
    {"id": "bench", "work": {"place": {"module": "bench", "at": [0, 0, -4300], "turn": 180}}},
    {"id": "door", "work": {"fit": {"module": "hobbit-door", "from": [0, 1600, 1500], "in": [0, 1000, -1600]}}}
  ],
  "checks": [
    {"name": "she walks in", "walk": {"size": 1700, "through": [[0, -800, 2500], [0, 0, -500], [0, 0, -3600]]}},
    {"name": "the room has a roof", "is": [{"at": [0, 2600, -3500], "is": "soil"}]}
  ]
}"#;

fn came(made: &Made) -> Vec<(&str, &str)> {
    made.rounds.iter().map(|r| (r.asked, r.came.as_str())).collect()
}

fn example() -> String {
    let guide = blueprint_guide(repo()).unwrap();
    guide.split("## The example").nth(1).and_then(|s| s.split("```json\n").nth(1)).and_then(|s| s.split("```").next()).unwrap().to_string()
}

/// The way BUILD_BY_DESIGN.md has it: a rough design seen first, and agreed to once it is as wanted; the
/// exact one; that made otherwise in words; built, looked at as it stands and mended, the difference alone
/// built again; and taken down.
#[test]
fn a_rough_design_is_agreed_to_made_exact_built_and_made_better_in_words() {
    let bank = Bank::new("rough");
    let dir = bank.root.join("made/blueprints/store");
    let read = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap_or_default();
    let before = bank.text();
    let shapes = |window: i32, more: usize| {
        let box_of = |id: &str, lo: [i32; 3], hi: [i32; 3]| format!(r#"{{"id": "{id}", "work": {{"dig": {{"box": {{"lo": {lo:?}, "hi": {hi:?}}}}}}}}}"#);
        let mut steps = vec![box_of("way-in", [-600, 0, -1700], [600, 2150, 200]), box_of("room", [-1700, 0, -4700], [1700, 2400, -1500]), box_of("window", [window, 1100, -1600], [window + 500, 1600, 200])];
        steps.extend((0..more).map(|n| box_of(&format!("nook-{n}"), [-1900, 1000, -4000], [-1600, 1300, -3700])));
        json(&format!(r#"{{"name": "a store", "does": "A room in the bank, with a shelf.", "builder": 1700, "steps": [{}]}}"#, steps.join(", ")))
    };

    // First its main shapes, and no more than that; nothing of it is held to be exact.
    let mut script = Scripted::new([shapes(950, 14), shapes(950, 0)]);
    let (name, made) = bank.asks("a store in the bank", "SAVE --at 32,0,49.2 --player ann --name store", &mut script).unwrap();
    assert_eq!((name.as_str(), came(&made)[0]), ("store", ("write", "it is no rough design: it has 17 steps, and a rough design at most 16: the main shapes alone")));
    assert!(came(&made)[1].1.starts_with("a rough design: 3 steps, about ") && !made.looked, "{:?}", came(&made));
    assert!(script.asked[0].0.starts_with("Draw up a rough design first, for a Plateau blueprint: a store in the bank") && script.asked[0].0.contains("Answer with a **rough design**"));
    assert!(dir.join("rough.json").exists() && !dir.join("blueprint.json").exists() && read("report.md").contains("A rough design, `") && read("asked.json").contains("The walled garden"));
    // It waits for whoever asked, who says what is to be otherwise, and then agrees to it.
    assert!(bank.asks("", "--on store", &mut Scripted::default()).unwrap().1.kept.is_some());
    let mut script = Scripted::new([shapes(-1450, 0)]);
    bank.asks("the window to the left", "--on store", &mut script).unwrap();
    assert!(script.asked[0].0.contains("## What there is of it") && script.asked[0].0.contains("> the window to the left") && read("rough.json").contains("-1450") && read("was.json").contains("950"));
    let example = example().replace("[950, 1100, -1600]", "[-1450, 1100, -1600]").replace("[1450, 1600, 200]", "[-950, 1600, 200]").replace("[1200, 1350, -800]", "[-1200, 1350, -800]");
    let mut script = Scripted::new([json(&example), json(&example)]);
    let (_, made) = bank.asks("", "--on store --approve", &mut script).unwrap();
    assert_eq!(came(&made)[1], ("look", "it can be built there: 9 steps, 3 checks kept"));
    let asked = &script.asked[0].0;
    assert!(asked.starts_with("Draw up a Plateau blueprint: ") && asked.contains("## The rough design they agreed to") && asked.contains("- the window to the left") && !asked.contains("to be otherwise now"), "{asked}");
    assert_eq!(bank.text(), before);

    // What can be built already is made otherwise in words. While that cannot be built, the one before stays.
    let lower = example.replace("[-1700, 900, -4800], \"hi\": [1700, 1050, -4350]", "[-1700, 700, -4800], \"hi\": [1700, 850, -4350]").replace("[1200, 1050, -4550]", "[1200, 850, -4550]");
    assert_ne!(lower, example);
    let was = read("blueprint.json");
    let floating = lower.replace("[1200, 850, -4550]", "[1200, 1050, -4550]");
    let (_, made) = bank.asks("a lower shelf", "--on store", &mut Scripted::new(vec![json(&floating); 4])).unwrap();
    assert!(made.kept.is_none() && read("blueprint.json") == was && dir.join("draft.json").exists());
    let mut script = Scripted::new([json(&lower), json(&lower)]);
    let (_, made) = bank.asks("", "--on store", &mut script).unwrap();
    assert!(made.kept.is_some() && script.asked[0].0.contains("> a lower shelf") && script.asked[0].0.contains("It cannot be built there as it is"), "{}", script.asked[0].0);
    assert!(read("was.json") == was && !dir.join("draft.json").exists());
    assert_eq!(Asked::read(&dir).unwrap().said, ["the window to the left", "a lower shelf"]);

    // Built without the bench, from the Gallery; and what is only so with it is no longer asked.
    bank.publish("made/blueprints/store");
    let said = bank.did("preview made/blueprints/store SAVE --at 32,0,49.2 --without bench");
    assert!(said.starts_with("a store in the bank without bench (") && !said.contains("CANNOT") && !said.contains("bench:"), "{said}");
    assert!(bank.did("preview made/blueprints/store SAVE --at 32,0,49.2 --without shelf").contains("CANNOT the step \"lantern\": once it is done, nothing holds the Post Lantern up"));
    assert!(bank.did("start made/blueprints/store SAVE --at 32,0,49.2 --without bench --delegate all").contains("8 steps, 0 of them yours"));
    assert!(bank.did("build SAVE --project 1").contains("it is finished"));
    let built = bank.open().edits.len();

    // Looked at as it stands: a bench again, and a longer shelf. Only that is built, and what is on it.
    let better = lower.replace("[-1350, 0, -3000]", "[-1350, 0, -3300]");
    let mut script = Scripted::new([json(&better), json(&better)]);
    let (name, made) = bank.asks("something to sit on", "SAVE --project 1", &mut script).unwrap();
    assert_eq!((name.as_str(), came(&made)[0].1), ("a-store-in-the", "it can be built there: 9 steps, 3 checks kept"));
    let (asked, pictures) = &script.asked[0];
    assert!(asked.starts_with("Make this better, which is built already") && asked.contains("> something to sit on") && asked.contains("standing-outside.png"), "{asked}");
    assert!(pictures.is_some() && bank.root.join("made/blueprints/a-store-in-the/lineage.json").exists());
    let change = "change made/blueprints/a-store-in-the SAVE --project 1 --delegate all";
    assert!(bank.run(change).unwrap_err().contains("is not in the Gallery"));
    bank.publish("made/blueprints/a-store-in-the");
    let text = bank.text();
    let said = bank.did(change);
    assert!(said.contains("to do  bench") && said.contains("there  room") && said.contains("with --yes it is") && !said.contains("taken down first") && bank.text() == text, "{said}");
    bank.did(&format!("{change} --yes"));
    assert!(bank.did("build SAVE --project 1").contains("bench: done"));
    // No words: the writer looks for itself, and may find nothing.
    let mut script = Scripted::new([json(&better), json(&better)]);
    bank.asks("", "SAVE --project 1", &mut script).unwrap();
    assert!(script.asked[0].0.contains("## What to look for") && !script.asked[0].0.contains("to be otherwise now"));

    // Taken down from the shelf on, and then all of it.
    assert!(bank.run("down SAVE --project 1 --from attic").unwrap_err().contains("it has no step \"attic\""));
    let said = bank.did("down SAVE --project 1 --from shelf");
    assert!(said.starts_with("4 steps taken down") && said.contains("5 of 9 steps done, next is shelf"), "{said}");
    assert_eq!(bank.open().edits.len(), built - 1);
    assert!(bank.run("down SAVE --project 1 --from door").unwrap_err().contains("not done yet"));
    assert!(bank.did("down SAVE --project 1").contains("Project 1 is over"));
    assert_eq!((bank.open().edits.len(), bank.open().placed.len()), (1, 0));
}

/// What is shown to whoever draws up a design is a design, and a good one: it goes the whole way a
/// writer's answer goes, at the site the guide says it is for.
#[test]
fn the_guides_example_is_built_and_walked_through() {
    let example = &example();
    let bank = Bank::new("example");
    let before = bank.text();
    let mut script = Scripted::new([json(example), json(example)]);
    let made = bank.drawn("store", "a store in the bank", "--at 32,0,49.2 --player ann", &mut script).unwrap();
    assert_eq!(came(&made), [("write", "it can be built there: 9 steps, 3 checks kept"), ("look", "it can be built there: 9 steps, 3 checks kept")]);
    assert_eq!(bank.text(), before, "drawing it up builds nothing");
    // The writer was told the ground in the design's axes, and what there is.
    let asked = &script.asked[0].0;
    for said in ["Draw up a Plateau blueprint: a store in the bank", "someone 1700 mm tall", "- at z = -2000: 4900 mm of soil, stone from there on", "Nothing stands there.", "- `bench`:", "one sitting in it looks to -Z", "- `lantern`:", "light from [0, "] {
        assert!(asked.contains(said), "{said:?} is not in\n{asked}");
    }
}

#[test]
fn what_ann_built_by_hand_is_kept_tried_without_a_trace_and_built_again() {
    let bank = Bank::new("by-hand").with_stairs();
    let said = bank.did("capture SAVE --from 30.5,-0.5,47 --to 33.5,3.5,51 --at 32,0.8,49 --name stairs");
    assert!(said.contains("step   dig-1: dig out 1.80 m wide") && said.contains("step   lantern-6: set down lantern") && said.contains("left out: what was put by no one knows whom"), "{said}");
    assert!(bank.run("capture SAVE --from 30.5,-0.5,47 --to 33.5,3.5,51 --at 32,0.8,49 --name stairs").unwrap_err().contains("is there already"));
    let file = std::fs::read_to_string(bank.root.join("made/blueprints/stairs/blueprint.json")).unwrap();
    assert!(!file.contains("ann") && !file.contains(&bank.root.display().to_string()), "{file}");
    // Of someone who built nothing there, there is nothing to take.
    let args: Vec<String> = format!("capture --player bea --save {} --from 30.5,-0.5,47 --to 33.5,3.5,51 --at 32,0.8,49 --name hers", bank.save.display()).split(' ').map(String::from).collect();
    let why = blueprint::run(&bank.root, &args).unwrap_err();
    assert!(why.starts_with("nothing in that box was built by bea"), "{why}");

    // Tried where it stands and beside: said and pictured, and the save is as it was.
    let before = bank.text();
    let here = bank.did("preview made/blueprints/stairs SAVE --at 32,0.8,49");
    assert!(here.contains("there  dig-1") && here.contains("there  lantern-6") && here.contains("in all 0.0 s of work") && here.contains("nothing was changed"), "{here}");
    let beside = bank.did(&format!("preview made/blueprints/stairs SAVE --at 35,0.8,46 --turn 1 --pictures {}", bank.root.join("shown").display()));
    assert!(beside.contains("to do  dig-1") && beside.contains("puts down about") && beside.contains("built-outside.png"), "{beside}");
    assert!(["before-outside.png", "before-above.png", "built-outside.png", "built-above.png"].iter().all(|p| bank.root.join("shown").join(p).exists()));
    let args: Vec<String> = format!("preview made/blueprints/stairs --player bea --save {} --at 35,0.8,46", bank.save.display()).split(' ').map(String::from).collect();
    let hers = blueprint::run(&bank.root, &args).unwrap();
    assert!(hers.contains("CANNOT the step \"dig-1\": ") && !hers.contains("to do"), "on Ann's land Bea may not: {hers}");
    assert_eq!(bank.text(), before);
    // It is begun from the Gallery alone: what goes on with it later finds it there.
    assert!(bank.run("start made/blueprints/stairs SAVE --at 35,0.8,46 --turn 1").unwrap_err().contains("is not in the Gallery"));
    assert!(bank.publish("made/blueprints/stairs").starts_with("published stairs"));
    let why = bank.run("start stairs SAVE --at 31.6,0.8,49").unwrap_err();
    assert!(why.starts_with("stairs cannot be built there as it is:") && why.contains("and wood: dig each in a step of its own"), "her own lantern stands in it: {why}");
    assert!(bank.run("start stairs SAVE --at 35,0.8,46 --turn 1 --delegate roof").unwrap_err().contains("it has no step \"roof\": dig-1, put-2"));
    assert_eq!(bank.text(), before);

    // Three steps for her, the rest hers: it goes on up to the first of hers, and says so.
    let said = bank.did("start stairs SAVE --at 35,0.8,46 --turn 1 --delegate dig-1,put-2,put-4");
    assert!(said.starts_with("project 1: stairs at [35000, 800, 46000], 6 steps, 3 of them yours to do"), "{said}");
    let said = bank.did("build SAVE --project 1");
    assert!(said.contains("dig-1: done") && said.contains("put-2: done") && said.contains("stopped: the next step, \"put-3\", is yours to do") && said.contains("2 of 6 steps done"), "{said}");
    // Her tread, put down by hand (turned with the design, 1.6 m along z), counts when she says so.
    assert!(bank.run("look SAVE --project 1").unwrap_err().starts_with("there is "));
    bank.by_hand([stroke(Some(Material::Stone), [35.1, -0.2, 45.2], [35.5, 0.6, 46.8])]);
    let said = bank.did("look SAVE --project 1");
    assert!(said.contains("put-3: it is there already, and counts"), "{said}");
    assert!(bank.did("build SAVE --project 1").contains("put-4: done"));
    assert!(bank.did("status SAVE").starts_with("project 1 of ann: 4 of 6 steps done, next is put-5, its owner's to do"));
    let said = bank.did("status SAVE --project 1");
    assert!(said.contains("done   put-4") && said.contains("to do  put-5") && said.contains("its owner's to do: put-5, lantern-6"), "{said}");
    // She has the rest done for her after all, and it is.
    assert!(bank.did("approve SAVE --project 1 --delegate all").contains("next is put-5, approved to be done"));
    assert!(bank.did("build SAVE --project 1").contains("it is finished"));
    // The second staircase is the first: captured there, in its own axes, it is the same file.
    bank.did("capture SAVE --from 33,-0.5,44.5 --to 37,3.5,47.5 --at 35,0.8,46 --turn 1 --name again");
    let again = std::fs::read_to_string(bank.root.join("made/blueprints/again/blueprint.json")).unwrap();
    assert_eq!(again.replace("again", "stairs"), file);
    // Given up, what is built stays.
    let edits = bank.open().edits.len();
    assert!(bank.did("cancel SAVE --project 1").starts_with("project 1 is given up. The 6 steps done stay as they are"));
    assert_eq!((bank.open().edits.len(), bank.did("status SAVE").as_str()), (edits, "nothing is being built there\n"));
}

#[test]
fn a_design_around_it_is_mended_until_it_can_be_built_and_taken_up_without_anyone() {
    let bank = Bank::new("around").with_stairs();
    bank.captured();
    let at = "--at 32,0.8,49 --player ann --around stairs";
    // No answer; a thing there is not; a way in too low, which is only seen once it is walked; then as
    // it should be, and, looked at, better, but for a window that stops level with the bank's front.
    // That is put right too, though three answers went back before it.
    let low = ROOM.replace("[600, 2100, -1100]", "[600, 1400, -1100]").replace("\"id\": \"door\"", "\"id\": \"low-door\"");
    let window = |out: i32| ROOM.replace("[1500, 2300, -2200]", "[1500, 2400, -2200]").replace("    {\"id\": \"bench\"", &format!("    {{\"id\": \"window\", \"work\": {{\"dig\": {{\"box\": {{\"lo\": [1000, 1000, -2300], \"hi\": [1400, 1400, {out}]}}}}}}}},\n    {{\"id\": \"bench\""));
    let (level, better) = (window(0), window(200));
    let mut script = Scripted { cost: 0.1, ..Scripted::new(["I would dig a room.".into(), json(&ROOM.replace("\"bench\", \"at\"", "\"throne\", \"at\"")), json(&low), json(ROOM), json(&level), json(&better)]) };
    let made = bank.drawn("room", "a room behind my stairs", at, &mut script).unwrap();
    let rounds = came(&made);
    assert_eq!((rounds[0], rounds[1].0), (("write", "no blueprint"), "mend"));
    assert_eq!(rounds[1].1, "it cannot be built there: the step \"bench\": there is no \"throne\" to set down");
    assert!(rounds[2].1.starts_with("it cannot be built there: "), "{rounds:?}");
    assert_eq!(rounds[3], ("mend", "it can be built there: 10 steps, 2 checks kept"));
    assert_eq!(rounds[4], ("look", "it would not look as it is meant to: the step \"window\": it stops at [1200, 1200, 0], level with the open beyond, and leaves a skin there: dig through that side"));
    assert!(script.asked[5].0.starts_with("It can be built there, and would not look as it is meant to: \n\n- the step \"window\""), "{}", script.asked[5].0);
    assert_eq!(rounds[5], ("mend", "it can be built there: 11 steps, 2 checks kept"));
    assert_eq!((made.fixes, made.looked, made.last.is_none()), (4, true, true));
    assert!(script.asked[0].0.contains("stairs is built there already, by hand") && script.asked[0].0.contains("- Post Lantern:"), "{}", script.asked[0].0);
    // It is told where each part of that lies, and is shown the place, and what is kept of it names no
    // folder of this machine.
    assert!(script.asked[0].0.contains(r#"{"id":"put-3","work":{"add":{"of":"stone""#) && !script.asked[0].0.contains("sha256"), "{}", script.asked[0].0);
    assert!(script.asked[0].1.as_ref().is_some_and(|p| p.ends_with("pictures")) && script.asked[0].0.contains("before-above.png`"));
    let kept = std::fs::read_to_string(bank.root.join("made/blueprints/room/rounds/1-write-asked.md")).unwrap();
    assert!(kept.contains("`made/blueprints/room/pictures/before-above.png`") && !kept.contains(&bank.root.display().to_string()));
    let pictures = script.asked[4].1.clone().unwrap();
    assert!(pictures.join("built-she-walks-in-2.png").exists() && script.asked[4].0.contains("built-she-walks-in-2.png"));
    let dir = bank.root.join("made/blueprints/room");
    let kept = std::fs::read_to_string(dir.join("blueprint.json")).unwrap();
    let design = Blueprint::parse(kept.as_bytes()).unwrap();
    assert!(kept.contains("2400") && !dir.join("draft.json").exists());
    // What it names has its hash now, the nested design too.
    let stairs = Gallery::at(&bank.root).resolve("stairs").unwrap().sha256;
    assert!(matches!(&design.steps[0].work, Work::Build { blueprint, .. } if *blueprint == stairs));
    let log = std::fs::read_to_string(dir.join("log.md")).unwrap();
    assert!(log.starts_with("# a room behind my stairs\n\nIt can be built where it was asked for, after 6 rounds"), "{log}");
    let report = std::fs::read_to_string(dir.join("report.md")).unwrap();
    assert!(!report.contains("a room behind my stairs") && report.contains("kept   she walks in"), "{report}");

    // Published, the next who asks for as much is offered it; and what it builds is told apart from it.
    assert!(bank.publish("made/blueprints/room").starts_with("published a room behind the stairs"));
    let offer = gallery::offer(&bank.root, "a room behind some stairs", Kind::Blueprint).unwrap();
    assert!(offer.contains("a room behind the stairs") && offer.contains("plateau blueprint preview"), "{offer}");
    let said = gallery::run(&bank.root, &["inspect".into(), "a room behind the stairs".into()]).unwrap();
    assert!(said.contains("stairs.dig-1") && said.contains(&format!("stairs ({})", &stairs[..12])) && said.contains("hobbit-door ("), "{said}");

    // Begun with the digging for her and the door hers. From here on there is no writer, and what the
    // designs were made in is gone: their folders, and the Gallery's index.
    let room = Gallery::at(&bank.root).resolve("a room behind the stairs").unwrap().sha256;
    let said = bank.did(&format!("start {room} SAVE --at 32,0.8,49 --delegate stairs,way-in,room"));
    assert!(said.contains("11 steps, 3 of them yours to do") && said.contains("there  stairs.lantern-6"), "{said}");
    bank.did("build SAVE --project 1 --steps 7");
    std::fs::remove_dir_all(bank.root.join("made")).unwrap();
    std::fs::remove_file(bank.root.join("catalog/index.json")).unwrap();
    let said = bank.did("build SAVE --project 1");
    assert!(said.contains("room: done") && said.contains("stopped: the next step, \"window\", is yours to do"), "{said}");
    assert!(bank.did("step SAVE --project 1").contains("window: done"));
    assert!(bank.did("step SAVE --project 1").contains("bench: done"));
    assert!(bank.did("step SAVE --project 1").contains("door: done"));
    assert!(bank.did("status SAVE --project 1").contains("11 of 11 steps done, it is finished"));
}

#[test]
fn one_that_never_can_be_is_left_as_a_draft_to_be_gone_on_with() {
    let bank = Bank::new("never").with_stairs();
    // What it is to go around must be in the Gallery, and be there.
    let at = "--at 32,0.8,49 --player ann --around stairs";
    bank.did("capture SAVE --from 30.5,-0.5,47 --to 33.5,3.5,51 --at 32,0.8,49 --name stairs");
    let around = at.replace("--around stairs", &format!("--around {}", bank.root.join("made/blueprints/stairs").display()));
    assert!(bank.drawn("room", "a room", &around, &mut Scripted::default()).unwrap_err().contains("is not in the Gallery"));
    bank.publish("made/blueprints/stairs");
    let why = bank.drawn("aside", "a room", &at.replace("32,0.8,49", "33,0.8,49"), &mut Scripted::default()).unwrap_err();
    assert!(why.starts_with("stairs is not built there: dig-1 is missing"), "{why}");

    // It digs its cellar through the landing she built, every time: three answers go back, and no more.
    let through = ROOM.replace("\"lo\": [-600, 0, -2300], \"hi\": [600, 2100, -1100]", "\"lo\": [-300, -300, -2300], \"hi\": [600, 2100, -300]");
    let mut script = Scripted::new(vec![json(&through); 9]);
    let before = bank.text();
    let made = bank.drawn("room", "a room", at, &mut script).unwrap();
    assert_eq!((made.rounds.len(), made.fixes, made.kept.is_none(), script.asked.len()), (4, 3, true, 4));
    assert!(script.asked[1].0.contains("put-2 of what it goes around is no longer as it was: there is nothing instead of stone at"), "{}", script.asked[1].0);
    let dir = bank.root.join("made/blueprints/room");
    assert!(!dir.join("blueprint.json").exists() && dir.join("draft.json").exists());
    let log = std::fs::read_to_string(dir.join("log.md")).unwrap();
    assert!(log.starts_with("# a room\n\nIt cannot be built where it was asked for yet, after 4 rounds") && log.contains("no longer as it was"), "{log}");
    // It is nothing to publish or build, is not begun over, and changed nothing.
    assert!(gallery::run(&bank.root, &["publish".into(), dir.display().to_string()]).unwrap_err().contains("blueprint.json in it"));
    let asked = Asked::read(&dir).unwrap();
    assert!(begin(&bank.root, "room", &asked, &bank.save).unwrap_err().contains("is there already"));
    assert_eq!(bank.text(), before);

    // Gone on with, the writer is shown the draft and what is wrong with it.
    let mut script = Scripted::new([json(ROOM), json(ROOM)]);
    let made = bank.on("room", &mut script).unwrap();
    assert_eq!(came(&made)[0], ("write", "it can be built there: 10 steps, 2 checks kept"));
    assert!(script.asked[0].0.contains("## What there is of it") && script.asked[0].0.contains("-300, -2300") && script.asked[0].0.contains("no longer as it was"));
    assert!(dir.join("blueprint.json").exists() && !dir.join("draft.json").exists() && dir.join("rounds/5.json").exists());
    // Put right by hand, it is judged as it is, and no one is asked.
    let by_hand = std::fs::read_to_string(dir.join("blueprint.json")).unwrap().replace("she walks in", "a person walks in");
    std::fs::write(dir.join("draft.json"), &by_hand).unwrap();
    let made = bank.on("room", &mut Scripted::default()).unwrap();
    assert!(made.rounds.is_empty() && made.kept.is_some());
    assert_eq!(std::fs::read_to_string(dir.join("blueprint.json")).unwrap(), by_hand);
}
