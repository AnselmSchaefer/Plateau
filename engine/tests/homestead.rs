//! I5: the Hobbit house paid for and worked for (`ISLAND_PLAN.md`, "The Hobbit house"). A room is dug
//! by the strokes of a shovel in a hand, and finished with timber a bench sawed that a stream drives;
//! in a workshop the same house takes neither.
use std::path::{Path, PathBuf};

use plateau_engine::blueprint::{self, Builder, Designs, How, Site};
use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::gallery::{Authored, Gallery, Intake, Kind, Lineage, Reuse};
use plateau_engine::live::projects::{Cost, Plan, TIMBER_KG};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, World, replay};
use plateau_engine::modules::{ModuleCheck, sha256_hex};
use plateau_engine::physics::{Inventory, WorldMode};
use plateau_engine::rules::AreaPolicy;
use plateau_engine::{Limits, Material, PlayerState, SIZES};

const HOUSE: &[u8] = include_bytes!("corpus/house/house.json");
const ENTRY: &[u8] = include_bytes!("corpus/house/entry.json");
const PERSON: f32 = SIZES[1].1;
/// Where the wheel hangs in the stream, away from the bank the house is dug into.
const STREAM: [f32; 2] = [42.0, 46.0];
const SHAFT: f32 = 0.40;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn designs() -> Designs {
    let dir: PathBuf = Path::new(env!("CARGO_TARGET_TMPDIR")).join("homestead-gallery");
    std::fs::remove_dir_all(&dir).ok();
    for (name, bytes) in [("entry", ENTRY), ("house", HOUSE)] {
        let authored = Authored { name: name.into(), description: "The I0 house.".into(), tags: vec![], author: "ann".into(), license: "CC0-1.0".into(), reuse: Reuse::Remix, tests: Default::default() };
        let intake = Intake { kind: Kind::Blueprint, stem: name.into(), authored, lineage: Lineage::NEW, source: None, pictures: vec![], prompt: None, imported_from: None, toolchain: "by hand".into() };
        Gallery::at(&dir).add(bytes, intake).unwrap();
    }
    Designs::read(&dir, &sha256_hex(HOUSE)).unwrap()
}

fn open(save: WorldSave) -> World {
    World::open(save, None, root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

/// The bank and its three stone steps, ann's, who has `timber` units of wood and the stone it takes.
fn hill(mode: WorldMode, timber: f32) -> World {
    let mut edits = vec![Edit::add(Shape::Box { half: [3.0, 2.5, 3.0], round: 0.1 }, [32.0, 1.5, 46.0], 0.0, Material::Soil, PERSON)];
    for n in 0..3 {
        let y = 0.3 - 0.1 * n as f32;
        edits.push(Edit::add(Shape::Box { half: [0.8, y, 0.2], round: 0.0 }, [32.0, y, 49.35 + 0.4 * n as f32], 0.0, Material::Stone, PERSON));
    }
    let mut save = WorldSave::new("The walled garden", 7, edits);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save.rules.set_area(AreaPolicy::owned([0, 0], "ann"));
    save.mode = mode;
    save.rules.economy = mode == WorldMode::World;
    if save.rules.economy {
        let mut pack = Inventory::new();
        pack.add(Material::Wood, timber * TIMBER_KG);
        pack.add(Material::Stone, 3500.0);
        save.inventories.insert("ann".into(), pack);
    }
    open(save)
}

struct Ann(Body);

impl Ann {
    fn at(w: &mut World, x: f64, y: f64, z: f64) -> Self {
        Ann(Body::standing(&mut w.combined(), [x, y, z], PERSON).unwrap())
    }

    fn goes(&mut self, w: &mut World, x: f32, y: f32, z: f32) {
        *self = Ann::at(w, x.into(), f64::from(y) + 1.0, z.into());
        self.done(w, Action::Walk { velocity: [0.0; 3], on: None, gaze: Default::default() });
    }

    fn act(&mut self, w: &mut World, action: Action) -> Outcome {
        w.apply_settled(Actor { id: "ann", body: &mut self.0 }, action)
    }

    #[track_caller]
    fn done(&mut self, w: &mut World, action: Action) -> Vec<u32> {
        match self.act(w, action) {
            Outcome::Done(s) => s.added,
            Outcome::Unchanged(_) => vec![],
            other => panic!("{other:?}"),
        }
    }

    #[track_caller]
    fn put(&mut self, w: &mut World, name: &str, pos: [f32; 3], yaw: f32, params: Vec<f32>) -> u32 {
        self.done(w, Action::Place { module: format!("elements/modules/{name}.wasm"), pos, yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params })[0]
    }

    fn wait(&mut self, w: &mut World, seconds: f32) {
        for _ in 0..(seconds * 15.0) as u32 {
            w.tick(4.0 / 60.0, Actor { id: "ann", body: &mut self.0 }, &PlayerState::default(), 0, 0);
            self.0 = w.body_of("ann").cloned().unwrap_or_else(|| self.0.clone());
        }
    }
}

/// The house as it would come here, begun.
fn begun(w: &mut World, designs: &Designs, ann: &mut Ann) -> Plan {
    let by = Builder { root: root(), who: "ann", body: &ann.0 };
    let e = blueprint::estimate(w.to_save(), &by, designs, &sha256_hex(HOUSE), Site::at([32.0, 0.6, 49.0], 0), None, &mut |_| {}).unwrap();
    assert_eq!(e.trouble, Vec::<String>::new());
    let plan = Plan { id: 12, ..e.approved(|_| false) };
    ann.done(w, Action::StartProject { plan: plan.clone().into() });
    plan
}

/// The next step of it, or what is asked before that.
fn next(w: &mut World, designs: &Designs) -> Result<Action, String> {
    blueprint::next(w, root(), designs, 12, How::ByHand)
}

fn wood(w: &World) -> f32 {
    w.inventory("ann").get(Material::Wood)
}

#[test]
fn a_house_is_dug_with_a_shovel_and_finished_with_timber_a_stream_sawed() {
    let designs = designs();
    // In a workshop it takes nothing of anyone's.
    let mut free = hill(WorldMode::Workshop, 0.0);
    let mut ann = Ann::at(&mut free, 32.0, 2.0, 51.0);
    let planned = begun(&mut free, &designs, &mut ann);
    while free.project(12).unwrap().next_step().is_some() {
        let step = next(&mut free, &designs).unwrap();
        ann.done(&mut free, step);
    }
    assert_eq!(free.project(12).unwrap().spent(), Cost::default());
    assert!(free.inventory("ann").is_empty());

    // Where material is counted, it is begun with what there is: half the timber.
    let mut w = hill(WorldMode::World, 3.0);
    let start = w.to_save();
    let log_file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("homestead.jsonl");
    w.set_log(Some(ActionLog::create(&log_file).unwrap()));
    let mut ann = Ann::at(&mut w, 32.0, 2.0, 50.6);
    ann.done(&mut w, Action::Become { module: "characters/modules/plain-person.wasm".into(), params: vec![], seed: Some(1) });
    let shovel = ann.put(&mut w, "shovel", [33.2, 0.0, 51.0], 0.0, vec![]);
    let edge = w.placed.iter().map(|p| p.id).max().unwrap();
    let plan = begun(&mut w, &designs, &mut ann);
    assert_eq!((plan.timber, plan.stone), (3, 7));
    assert_eq!((planned.timber, planned.stone), (6, 7), "the same house, and its whole bill");
    assert_eq!(plan.steps, planned.steps);
    assert_eq!((wood(&w), w.inventory("ann").get(Material::Stone)), (0.0, 0.0), "what it was begun with is the house's");

    // The survey by eye, and the passage by the shovel, stroke by stroke, as long as it takes.
    let survey = next(&mut w, &designs).unwrap();
    ann.done(&mut w, survey);
    ann.done(&mut w, Action::Grab { id: shovel });
    assert!(w.held_by("ann").unwrap().hold.is_some(), "a hand is about its grip");
    let began = w.clock;
    let mut strokes = 0;
    while w.project(12).unwrap().completed() < 2 {
        let eye = ann.0.eye();
        let dir = [32.0 - eye[0] as f32, 1.2 - eye[1] as f32, 49.0 - eye[2] as f32];
        match ann.act(&mut w, Action::Use { piece: edge, edge: 1, dir }) {
            Outcome::Done(_) => strokes += 1,
            Outcome::Unchanged(_) => {}
            other => panic!("{other:?}"),
        }
        ann.done(&mut w, Action::Advance { ticks: 4 });
        assert!(strokes < 100);
    }
    let took = plan.steps[1].cost.ticks;
    assert!(strokes > 3 && w.clock - began >= u64::from(took * 9 / 10), "{strokes} strokes in {} ticks, for {took}", w.clock - began);
    assert!(w.worn(edge, 2).unwrap().0 > 0);
    assert!(w.inventory("ann").get(Material::Soil) > 1000.0, "what is dug is carried");
    ann.done(&mut w, Action::Return);

    // The rest of the ground and the post, as the design has them.
    for name in ["front", "back", "entry.post"] {
        let step = next(&mut w, &designs).unwrap();
        assert!(matches!(&step, Action::BuildStep { step, .. } if step == name), "{step:?}");
        ann.done(&mut w, step);
    }
    // The door takes more timber than there is: nothing of it is done.
    let before = w.to_save();
    let why = next(&mut w, &designs).unwrap_err();
    assert!(why.contains("entry.door lacks 3 units of timber"), "{why}");
    let asked = Action::BuildStep { project: 12, step: "entry.door".into(), delegated: false, found: false };
    assert!(matches!(ann.act(&mut w, asked), Outcome::Denied(why) if why.contains("lacks 3 units of timber")));
    // Nor is more of it had by saying so.
    let more = Plan { timber: 6, ..(*w.project(12).unwrap().plan).clone() };
    assert!(matches!(ann.act(&mut w, Action::ReviseProject { plan: more.into() }), Outcome::Denied(why) if why.contains("not enough wood")));
    assert_eq!(w.to_save(), before);
    let done: Vec<Option<u32>> = (0..5).map(|i| w.project(12).unwrap().component(i)).collect();
    let spent = w.project(12).unwrap().spent();

    // A stream, a wheel in it and a bench on its bank, by whoever made them.
    let bank = w.ground_height(STREAM[0] + 3.4, STREAM[1]).unwrap();
    ann.goes(&mut w, 45.0, bank, 48.0);
    ann.put(&mut w, "river", [STREAM[0], bank - 0.12, STREAM[1]], 0.0, vec![2.4, 0.6, 1.0, 0.0, 0.2, -8.0, 0.0, -0.2, 8.0]);
    let bed = w.ground_height(STREAM[0], STREAM[1]).unwrap();
    let wheel = ann.put(&mut w, "water-wheel", [STREAM[0], bed, STREAM[1]], 0.0, vec![bank + SHAFT - bed]);
    let tip = w.find(wheel).unwrap().transform().local_to_world_point([2.6, bank + SHAFT - bed, 0.0]);
    let bench = ann.put(&mut w, "saw-bench", [tip[0] + 0.62, bank, tip[2]], 0.0, vec![]);
    let on = w.find(bench).unwrap().transform().local_to_world_point([0.0, 0.64, 1.15]);
    ann.goes(&mut w, on[0] + 1.2, bank, on[2] - 0.6);

    // Logs sawn, and what comes off put by, until there is enough. The hill she dug is not on her back.
    assert!(w.inventory("ann").get(Material::Soil) > 20_000.0);
    let mut logs = 0;
    while let Err(why) = next(&mut w, &designs) {
        assert!(why.contains("the pack holds"), "{why}");
        let lies = [on[0] + 2.4, on[2] - 1.0];
        let y = w.ground_height(lies[0], lies[1]).unwrap();
        let log = ann.put(&mut w, "log", [lies[0], y, lies[1]], 0.3, vec![]);
        ann.done(&mut w, Action::Grab { id: log });
        ann.done(&mut w, Action::Drop { pos: on, rot: plateau_engine::compose::yaw_quat(std::f32::consts::FRAC_PI_2) });
        logs += 1;
        assert!(logs < 8, "{why}");
        let whole = w.physics_of(log).unwrap().world_mass_kg;
        // Until the bench has had nothing to do for a while.
        let mut idle = 0;
        while idle < 10 {
            ann.wait(&mut w, 0.5);
            idle = if w.condition(bench).is_some_and(|c| c.cut.is_some()) { 0 } else { idle + 1 };
        }
        let had = wood(&w);
        let pieces: Vec<u32> = w.placed.iter().map(|p| p.id).filter(|&id| id > log).collect();
        assert!(pieces.len() > 2, "{pieces:?}");
        for id in pieces {
            ann.done(&mut w, Action::Stow { id });
        }
        assert!(wood(&w) > had + 0.9 * whole && wood(&w) < had + whole, "all of it but the dust");
    }
    // One put by comes back as it was, and is put by again.
    let had = wood(&w);
    ann.done(&mut w, Action::Undo);
    assert!(wood(&w) < had);
    ann.done(&mut w, Action::Redo);
    assert_eq!(wood(&w), had);

    // It goes to the house, and the house is finished with it: nothing of it was done twice.
    ann.goes(&mut w, 32.0, 0.0, 51.0);
    let bring = next(&mut w, &designs).unwrap();
    assert!(matches!(&bring, Action::ReviseProject { plan } if plan.timber == 6), "{bring:?}");
    ann.done(&mut w, bring);
    assert!((had - wood(&w) - 3.0 * TIMBER_KG).abs() < 0.01);
    let door = next(&mut w, &designs).unwrap();
    assert!(matches!(&door, Action::BuildStep { step, .. } if step == "entry.door"));
    ann.done(&mut w, door);
    let p = w.project(12).unwrap();
    assert!(p.next_step().is_none());
    assert_eq!((0..5).map(|i| p.component(i)).collect::<Vec<_>>(), done);
    assert_eq!((spent.timber, p.spent().timber, p.spent().stone), (0, 6, 7));

    // It is the workshop's house: the same strokes in the ground, the same post and door.
    let strokes = |w: &World| w.edits.edits().iter().map(|e| (e.op, e.shape, e.center)).collect::<Vec<_>>();
    assert_eq!(strokes(&w), strokes(&free));
    let of = |w: &World, step: &str| w.find(w.project_member(12, step).unwrap()).map(|p| (p.pos, p.rot, p.params.clone())).unwrap();
    for step in ["entry.post", "entry.door"] {
        assert_eq!(of(&w, step), of(&free, step));
    }

    // Given up, a house gives back only what is not built of it.
    let kept = w.to_save();
    let pack = w.inventory("ann");
    ann.done(&mut w, Action::CancelProject { project: 12 });
    assert_eq!(w.inventory("ann"), pack);
    ann.done(&mut w, Action::Undo);
    assert_eq!(w.to_save(), kept);

    w.set_log(None);
    let mut again = open(start);
    replay(&mut again, &ActionLog::read(&log_file).unwrap()).unwrap();
    assert_eq!(again.to_save().to_text(), kept.to_text(), "the same from the log");
    assert_eq!(open(WorldSave::from_text(&kept.to_text()).unwrap()).to_save().to_text(), kept.to_text());
}
