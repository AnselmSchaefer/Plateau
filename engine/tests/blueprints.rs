//! Blueprints (ISLAND_PLAN.md, I4): what a player builds by hand is kept as a design, tried at a
//! site, built there by them or for them, and built again elsewhere. What a project does once it is
//! begun, and how it is recorded, is `construction.rs`'s.
use std::path::{Path, PathBuf};

use plateau_engine::blueprint::{self, Block, Blueprint, Builder, Captured, Check, Designs, Does, Estimate, How, Point, Site, Step, Volume, Walk, Work};
use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, Op, SavedTile, Shape, WorldSave};
use plateau_engine::gallery::{Authored, Gallery, Intake, Kind, Lineage, Reuse};
use plateau_engine::live::projects::{Cost, Then};
use plateau_engine::live::{Action, Actor, Outcome, SculptTarget, World};
use plateau_engine::modules::{ModuleCheck, sha256_hex};
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::rules::AreaPolicy;
use plateau_engine::{Limits, Material, SIZES};

const PERSON: f32 = SIZES[1].1;
const LANTERN: &str = "elements/modules/lantern.wasm";
/// The top of the landing of the staircase, at its front, before the bank.
const LANDING: [f32; 3] = [32.0, 0.8, 49.0];

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn sha_of(module: &str) -> String {
    sha256_hex(&std::fs::read(root().join(module)).unwrap())
}

/// A Gallery of designs alone, for one test, in a folder of its own.
struct Shelf(PathBuf);

impl Shelf {
    fn new(name: &str) -> Shelf {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("blueprints").join(name);
        std::fs::remove_dir_all(&dir).ok();
        std::fs::create_dir_all(&dir).unwrap();
        Shelf(dir)
    }

    fn keep(&self, design: &Blueprint) -> String {
        let authored = Authored { name: design.name.clone(), description: design.does.clone(), tags: vec![], author: "ann".into(), license: "CC0-1.0".into(), reuse: Reuse::Remix, tests: Default::default() };
        let intake = Intake { kind: Kind::Blueprint, stem: "blueprint".into(), authored, lineage: Lineage::NEW, source: None, pictures: vec![], prompt: None, imported_from: None, toolchain: "by hand".into() };
        Gallery::at(&self.0).add(design.to_json().as_bytes(), intake).unwrap().0.sha256
    }

    /// A design kept, and read again with all it builds.
    fn design(&self, design: &Blueprint) -> (String, Designs) {
        let sha = self.keep(design);
        let designs = Designs::read(&self.0, &sha).unwrap();
        (sha, designs)
    }
}

/// The garden with a bank of soil on its lawn, Ann's.
fn bank(mode: WorldMode) -> World {
    let bank = Edit::add(Shape::Box { half: [3.0, 2.5, 3.0], round: 0.1 }, [32.0, 1.5, 46.0], 0.0, Material::Soil, PERSON);
    let mut save = WorldSave::new("The walled garden", 7, vec![bank]);
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save.rules.set_area(AreaPolicy::owned([0, 0], "ann").with_role("builder", plateau_engine::rules::RolePolicy::builder(), &["bea"]));
    save.mode = mode;
    save.rules.economy = false;
    open(save)
}

fn open(save: WorldSave) -> World {
    World::open(save, None, root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn body() -> Body {
    Body { feet: [32.0, 0.0, 53.0], ..Body::of_size(PERSON) }
}

fn ask(world: &mut World, who: &str, action: Action) -> Outcome {
    world.apply_settled(Actor { id: who, body: &mut body() }, action)
}

fn done(world: &mut World, who: &str, action: Action) -> Vec<u32> {
    match ask(world, who, action) {
        Outcome::Done(s) => s.added,
        other => panic!("{other:?}"),
    }
}

/// A box of ground dug by hand with a shovel, or put down of `of` with a pickaxe.
fn hand(world: &mut World, who: &str, of: Option<Material>, lo: [f32; 3], hi: [f32; 3]) -> Outcome {
    let (half, center) = ([0, 1, 2].map(|k| 0.5 * (hi[k] - lo[k])), [0, 1, 2].map(|k| 0.5 * (hi[k] + lo[k])));
    let shape = Shape::Box { half, round: 0.0 };
    let (edit, tool) = match of {
        Some(of) => (Edit::add(shape, center, 0.0, of, PERSON), Tool::Pickaxe),
        None => (Edit::carve(shape, center, 0.0, None, PERSON), Tool::Shovel),
    };
    ask(world, who, Action::Sculpt { edit, hit: center, tool, target: SculptTarget::Terrain { aimed: None } })
}

fn place(module: &str, pos: [f32; 3], yaw: f32) -> Action {
    Action::Place { module: module.into(), pos, yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: vec![] }
}

/// Ann builds a staircase up to the bank: a landing dug deeper than it is to be and floored again
/// with stone, three stone treads, and a lantern beside the top one.
fn staircase(world: &mut World) {
    let stone = Some(Material::Stone);
    let mut put = |of, lo, hi| assert!(hand(world, "ann", of, lo, hi).is_done());
    put(None, [31.1, 0.5, 47.8], [32.9, 3.2, 49.1]);
    put(stone, [31.1, 0.4, 47.8], [32.9, 0.8, 49.1]);
    for (n, top) in [0.6, 0.4, 0.2].into_iter().enumerate() {
        let z = 49.1 + 0.4 * n as f32;
        put(stone, [31.2, -0.2, z], [32.8, top, z + 0.4]);
    }
    done(world, "ann", place(LANTERN, [31.4, 0.8, 48.3], 0.5));
}

/// What is about the staircase in the world, as a design of its own.
fn captured(world: &mut World, who: &str, name: &str) -> Captured {
    blueprint::capture(world, who, ([30.5, -0.5, 47.0], [33.5, 3.5, 51.0]), Site::at(LANDING, 0), name).unwrap()
}

fn tried(world: &World, who: &str, designs: &Designs, sha: &str, site: Site) -> Estimate {
    let body = body();
    blueprint::estimate(world.to_save(), &Builder { root: root(), who, body: &body }, designs, sha, site, None, &mut |_| {}).unwrap()
}

/// What is left of the project `id` as the site is now.
fn left_of(world: &World, who: &str, designs: &Designs, id: u32) -> Estimate {
    let p = world.project(id).unwrap().plan.clone();
    let body = body();
    blueprint::estimate(world.to_save(), &Builder { root: root(), who, body: &body }, designs, &p.blueprint, Site { origin: p.origin, turn: p.turn }, Some(id), &mut |_| {}).unwrap()
}

/// Every step of the project `id` done as `how` says.
fn built(world: &mut World, who: &str, designs: &Designs, id: u32, how: How) {
    while world.project(id).unwrap().next_step().is_some() {
        let step = blueprint::next(world, root(), designs, id, how).unwrap();
        done(world, who, step);
    }
}

fn walked(name: &str, size: u32, through: &[[i32; 3]]) -> Check {
    Check { name: name.into(), is: vec![], walk: Some(Walk { size, through: through.to_vec() }) }
}

fn step(id: &str, work: Work) -> Step {
    Step { id: id.into(), work }
}

fn dig(id: &str, lo: [i32; 3], hi: [i32; 3]) -> Step {
    step(id, Work::Dig(Volume::Box { lo, hi, round: 0, blend: 0 }))
}

fn design(name: &str, steps: Vec<Step>) -> Blueprint {
    Blueprint { name: name.into(), does: "It is tried.".into(), builder: 1700, keep: Default::default(), steps, checks: vec![] }
}

#[test]
fn a_staircase_built_by_hand_is_kept_as_a_design_and_found_again_where_it_stands() {
    let mut w = bank(WorldMode::World);
    // Bea has put a slab there first, that Ann's landing is dug into, and her bench stands below.
    assert!(hand(&mut w, "bea", Some(Material::Stone), [30.6, 0.0, 48.6], [31.3, 0.7, 49.6]).is_done());
    done(&mut w, "bea", place("elements/modules/bench.wasm", [33.2, 0.0, 50.6], 0.0));
    staircase(&mut w);
    // A lamp of Ann's lives; her second lantern lies outside the box.
    done(&mut w, "ann", place("elements/modules/lamp.wasm", [32.6, 0.8, 48.3], 0.0));
    done(&mut w, "ann", place(LANTERN, [30.0, 0.0, 52.0], 0.0));
    let Captured { design, left } = captured(&mut w, "ann", "stairs");
    assert_eq!(design.steps.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["dig-1", "put-2", "put-3", "put-4", "put-5", "lantern-6"]);
    assert_eq!(design.builder, 1700);
    let Work::Dig(Volume::Box { lo, hi, .. }) = design.steps[0].work else { panic!("{:?}", design.steps[0]) };
    assert_eq!((lo, hi), ([-900, -300, -1200], [900, 2400, 100]));
    // Nothing says whose it is or where; what was left out is said, with why.
    // (A module's hash is what it is.)
    let text = design.to_json().replace(&sha_of(LANTERN), "");
    for private in ["ann", "bea", "garden", "49", "32"] {
        assert!(!text.contains(private), "{private:?} is in {text}");
    }
    assert_eq!(left.len(), 4, "{left:?}");
    assert!(left[0].starts_with("what was put by no one knows whom") && left[0].ends_with("yours stands on it"), "the bank: {left:?}");
    assert!(left[1].starts_with("what was put by bea") && left[1].ends_with("yours stands on it"), "{left:?}");
    assert!(left.iter().any(|l| l.contains("Bench") && l.ends_with("it is not yours")), "{left:?}");
    assert!(left.iter().any(|l| l.contains("amp") && l.contains("it lives")), "{left:?}");

    // Tried where it stands, every step of it is there, though the landing's stone fills what was dug
    // for it, and nothing is to be paid.
    let (sha, designs) = Shelf::new("staircase").design(&design);
    let before = w.to_save();
    let e = tried(&w, "ann", &designs, &sha, Site::at(LANDING, 0));
    assert_eq!(e.trouble, Vec::<String>::new());
    assert!(e.steps.iter().all(|s| s.there), "{:#?}", e.lines());
    assert_eq!((e.total(), e.needs.len(), e.pieces.len()), (Cost::default(), 0, 0));
    assert_eq!(w.to_save(), before);
    // Taken up as a project it is found done step by step, and no stone is moved.
    done(&mut w, "ann", Action::StartProject { plan: e.plan.clone().into() });
    built(&mut w, "ann", &designs, e.plan.id, How::Found);
    let mut after = w.to_save();
    assert_eq!((&after.edits, after.elements.len()), (&before.edits, before.elements.len()));
    let project = w.project(1).unwrap();
    assert_eq!((project.completed(), project.spent()), (6, Cost::default()));
    // The lantern is the project's now, as it stands.
    let lantern = w.project_member(1, "lantern-6").unwrap();
    assert_eq!(w.find(lantern).unwrap().pos, [31.4, 0.8, 48.3]);
    after.projects = Default::default();
    assert_eq!(after, before);
    // From anywhere on it, it is all that is Ann's and hangs together, and nothing of what stands by.
    let about = blueprint::together(&w, "ann", [32.5, 0.6, 49.3], PERSON).unwrap();
    assert_eq!(blueprint::capture(&mut w, "ann", about, Site::at(LANDING, 0), "stairs").unwrap().design, design);
    assert_eq!(blueprint::together(&w, "ann", [32.0, 3.9, 45.0], PERSON), None, "the bank is no one's");
    assert_eq!(blueprint::begun_at(&mut w, "ann", &designs, &sha, [33.0, 1.0, 51.0]), Ok(Some(Site::at(LANDING, 0))));
    assert_eq!(blueprint::begun_at(&mut w, "bea", &designs, &sha, [33.0, 1.0, 51.0]), Ok(None));
    // To Bea the ground is as good, but the lantern is not hers.
    let hers = tried(&w, "bea", &designs, &sha, Site::at(LANDING, 0));
    assert_eq!(hers.steps.iter().filter(|s| !s.there).map(|s| s.name.as_str()).collect::<Vec<_>>(), ["lantern-6"]);
}

#[test]
fn the_same_design_is_built_elsewhere_and_taken_up_there_it_is_the_same_design() {
    let mut w = bank(WorldMode::World);
    staircase(&mut w);
    let design = captured(&mut w, "ann", "stairs").design;
    let (sha, designs) = Shelf::new("elsewhere").design(&design);
    // Against the bank's east side, it goes up to the west: a quarter turned.
    let site = Site { origin: [35_000, 800, 46_000], turn: 1 };
    let before = w.hash();
    let e = tried(&w, "ann", &designs, &sha, site);
    assert_eq!(w.hash(), before);
    assert_eq!(e.trouble, Vec::<String>::new());
    assert!(e.steps.iter().all(|s| !s.there && s.cost.ticks > 0), "{:#?}", e.lines());
    // 1.8 × 0.4 × 1.3 m of landing and three treads of 1.6 × 0.4 m, 0.8, 0.6 and 0.4 m high, at
    // 2.2 t a cubic metre; begun units counted whole, step by step.
    let [(Material::Stone, kg)] = e.needs[..] else { panic!("{:?}", e.needs) };
    let volume = 1.8 * 0.4 * 1.3 + 1.6 * 0.4 * (0.8 + 0.6 + 0.4);
    assert!((kg / volume - 2200.0).abs() < 1.0, "{} kg/m³", kg / volume);
    let units: u32 = [1.8 * 0.4 * 1.3, 1.6 * 0.4 * 0.8, 1.6 * 0.4 * 0.6, 1.6 * 0.4 * 0.4].iter().map(|v: &f32| (v * 2200.0 / 500.0).ceil() as u32).sum();
    let lantern = e.steps[5].cost.stone;
    assert_eq!(e.total().stone, units + lantern);
    assert!(e.yields.iter().any(|(m, kg)| *m == Material::Soil && *kg > 1000.0), "{:?}", e.yields);
    // All of it built without her.
    done(&mut w, "ann", Action::StartProject { plan: e.approved(|_| true).into() });
    built(&mut w, "ann", &designs, e.plan.id, How::Delegated);
    // The same design, taken up at its second site in that site's own axes.
    let again = blueprint::capture(&mut w, "ann", ([33.0, -0.5, 44.5], [37.0, 3.5, 47.5]), site, "stairs").unwrap();
    assert_eq!((again.design, again.left.len()), (design, 1), "but for the bank it stands on");
    // And tried once more there, there is nothing left to do.
    let twice = tried(&w, "ann", &designs, &sha, site);
    assert!(twice.trouble.is_empty() && twice.steps.iter().all(|s| s.there), "{:#?}", twice.lines());
    // Of the two, the nearer is where it was begun, whichever way it is turned; and it lies there as
    // it was tried.
    assert_eq!(blueprint::begun_at(&mut w, "ann", &designs, &sha, [36.0, 1.0, 46.0]), Ok(Some(site)));
    assert_eq!(blueprint::begun_at(&mut w, "ann", &designs, &sha, [32.0, 1.0, 50.0]), Ok(Some(Site::at(LANDING, 0))));
    let laid = designs.laid(&sha, site).unwrap();
    assert_eq!(laid.iter().map(|l| l.does).collect::<Vec<_>>(), [Does::Dig, Does::Put, Does::Put, Does::Put, Does::Put, Does::Set]);
    for (l, s) in laid.iter().zip(&e.steps).take(5) {
        assert_eq!((&l.name, &l.says, l.bounds), (&s.name, &s.says, s.bounds));
    }
    let foot = site.to_world([-0.6, 0.0, -0.7]);
    assert!((0..3).all(|k| (laid[5].bounds[0][k]..laid[5].bounds[1][k]).contains(&foot[k])), "{:?}", laid[5]);
    // Elsewhere it is not on her land, and is not begun.
    w.rules.set_area(AreaPolicy::owned([0, 0], "bea"));
    let refused = tried(&w, "ann", &designs, &sha, Site { origin: [32_000, 800, 43_000], turn: 2 });
    assert_eq!((refused.trouble.len(), refused.steps.len()), (1, 0), "{:?}", refused.trouble);
    assert!(refused.trouble[0].starts_with("the step \"dig-1\": "), "{:?}", refused.trouble);
}

/// A room behind the landing, with a passage to it, a doorway and a door: what Ann has made around
/// her staircase.
fn room(stairs: &str) -> Blueprint {
    Blueprint {
        steps: vec![
            step("stairs", Work::Build { blueprint: stairs.into(), at: [0; 3], turn: 0 }),
            dig("passage", [-600, 0, -2300], [600, 2100, -1100]),
            dig("room", [-1500, 0, -4700], [1500, 2300, -2200]),
            step("door", Work::Fit { module: "elements/modules/hobbit-door.wasm".into(), sha256: sha_of("elements/modules/hobbit-door.wasm"), from: [0, 1600, 1500], within: [0, 1000, -1600], seed: 1 }),
        ],
        checks: vec![
            walked("a person walks in", 1700, &[[0, -800, 2500], [0, 0, -500], [0, 0, -4000]]),
            Check { name: "the room has a roof".into(), is: vec![Point { at: [0, 2000, -3500], is: "open".into() }, Point { at: [0, 2500, -3500], is: "soil".into() }], walk: None },
        ],
        ..design("room", vec![])
    }
}

#[test]
fn a_room_around_it_is_begun_for_her_gone_on_with_by_hand_and_taken_up_offline_from_the_save() {
    let mut w = bank(WorldMode::World);
    staircase(&mut w);
    let shelf = Shelf::new("room");
    let stairs = shelf.keep(&captured(&mut w, "ann", "stairs").design);
    let (sha, designs) = shelf.design(&room(&stairs));
    let site = Site::at(LANDING, 0);
    let e = tried(&w, "ann", &designs, &sha, site);
    assert_eq!(e.trouble, Vec::<String>::new());
    assert_eq!(e.kept, ["a person walks in", "the room has a roof"]);
    assert!(e.steps[..6].iter().all(|s| s.there) && e.steps[6..].iter().all(|s| !s.there), "{:#?}", e.lines());
    // Turned about, what it digs into the bank lies in the open air before it, and is as good as dug.
    // It was begun where her strokes are.
    let niches = (0..8).map(|n| dig(&format!("niche-{n}"), [-1400, 260 * n, -4600], [1400, 260 * n + 200, -2300]));
    let (airy, of) = shelf.design(&design("niches", room(&stairs).steps.into_iter().take(1).chain(niches).collect()));
    assert_eq!(blueprint::begun_at(&mut w, "ann", &of, &airy, [32.0, 1.0, 53.0]), Ok(Some(site)));
    // She has the stairs and the passage done for her, and keeps the room and the door to herself.
    let id = e.plan.id;
    let plan = e.approved(|step| step.starts_with("stairs.") || step == "passage");
    done(&mut w, "ann", Action::StartProject { plan: plan.into() });
    for _ in 0..7 {
        let step = blueprint::next(&mut w, root(), &designs, id, How::Delegated).unwrap();
        done(&mut w, "ann", step);
    }
    let next = |w: &mut World, how| blueprint::next(w, root(), &designs, id, how);
    assert_eq!(next(&mut w, How::Delegated), Err("the next step, \"room\", is yours to do".into()));
    // Paused there and saved. What goes on from the save has no model, no network, and no Gallery
    // but the shelf the two designs are on.
    let mut w = open(WorldSave::from_text(&w.to_save().to_text()).unwrap());
    assert!(next(&mut w, How::Found).unwrap_err().starts_with("there is still soil at"));
    // She digs it herself, her own way: in two strokes, and a little rougher.
    assert!(hand(&mut w, "ann", None, [30.45, 0.78, 45.4], [33.55, 3.12, 46.85]).is_done());
    let why = next(&mut w, How::Found).unwrap_err();
    assert!(why.starts_with("there is still soil at"), "{why}");
    assert!(hand(&mut w, "ann", None, [30.52, 0.8, 44.28], [33.5, 3.1, 45.5]).is_done());
    let edits = w.edits.len();
    let found = next(&mut w, How::Found).unwrap();
    assert!(matches!(&found, Action::BuildStep { step, delegated: false, found: true, .. } if step == "room"));
    done(&mut w, "ann", found);
    assert_eq!((w.edits.len(), w.project(id).unwrap().completed()), (edits, 8));
    // Undone, the receipt is taken back and the room stays dug; redone, it is looked at again.
    done(&mut w, "ann", Action::Undo);
    assert_eq!((w.edits.len(), w.project(id).unwrap().completed()), (edits, 7));
    done(&mut w, "ann", Action::Redo);
    // The door she fits by hand as the game does it: measured where she aims, not where the design
    // measures it. It is the door the design asks for.
    let before = w.to_save();
    let mut by_hand = open(before.clone());
    let probe = plateau_engine::SiteProbe { target: [31.4, 1.9, 47.5], normal: [1.0, 0.0, 0.0], from: Some([31.8, 2.4, 50.0]), size: PERSON };
    let seen = plateau_engine::SiteContext::measure(&mut by_hand.combined(), &probe).unwrap();
    let door = by_hand.catalog.get_or_load("elements/modules/hobbit-door.wasm").unwrap();
    let fitted = plateau_engine::fit::fit_to_site(&mut by_hand.region, &by_hand.scene, &seen, &door, 9).unwrap().unwrap();
    let opening = plateau_engine::graph::Opening { target: seen.target, normal: seen.normal, size: seen.size };
    let hang = Action::Place { module: "elements/modules/hobbit-door.wasm".into(), pos: fitted.tf.pos, yaw: 0.0, rot: Some(fitted.tf.rot), scale: fitted.tf.scale, fitted: true, opening: Some(opening), seed: Some(9), params: fitted.params };
    assert!(blueprint::next(&mut by_hand, root(), &designs, id, How::Found).unwrap_err().contains("of yours fills the opening at"));
    let hung = done(&mut by_hand, "ann", hang)[0];
    let found = blueprint::next(&mut by_hand, root(), &designs, id, How::Found).unwrap();
    done(&mut by_hand, "ann", found);
    assert_eq!(by_hand.project_member(id, "door"), Some(hung));
    assert!(by_hand.project(id).unwrap().next_step().is_none());
    // What she did by hand is no worse than what the design would have: tried again there, all of it
    // is found, the door measured as if it were not in its opening, and every check is kept.
    let hers = tried(&by_hand, "ann", &designs, &sha, site);
    assert!(hers.trouble.is_empty() && hers.kept.len() == 2 && hers.steps.iter().all(|s| s.there), "{:#?}", hers.lines());
    // Or it is made for her. The room she dug is not to the centimetre the one that was planned, and
    // a door made to the measure of the way in is another: she is asked again, and pays no more.
    let why = blueprint::next(&mut w, root(), &designs, id, How::ByHand).unwrap_err();
    assert!(why.starts_with("the site has changed since \"door\" was approved"), "{why}");
    let now = left_of(&w, "ann", &designs, id);
    assert_eq!((now.trouble.len(), now.steps[8].cost), (0, e.steps[8].cost));
    done(&mut w, "ann", Action::ReviseProject { plan: now.approved(|_| false).into() });
    let step = blueprint::next(&mut w, root(), &designs, id, How::ByHand).unwrap();
    done(&mut w, "ann", step);
    assert_eq!(blueprint::next(&mut w, root(), &designs, id, How::ByHand), Err("every step of it is done".into()));
}

#[test]
fn what_is_left_is_worked_out_anew_when_the_site_has_changed_and_given_up_on_it_stays_as_it_is() {
    let mut w = bank(WorldMode::World);
    staircase(&mut w);
    let shelf = Shelf::new("changed");
    let stairs = shelf.keep(&captured(&mut w, "ann", "stairs").design);
    let (sha, designs) = shelf.design(&room(&stairs));
    let e = tried(&w, "ann", &designs, &sha, Site::at(LANDING, 0));
    let id = e.plan.id;
    done(&mut w, "ann", Action::StartProject { plan: e.approved(|_| true).into() });
    for _ in 0..8 {
        let step = blueprint::next(&mut w, root(), &designs, id, How::Delegated).unwrap();
        done(&mut w, "ann", step);
    }
    let p = w.project(id).unwrap();
    let (spent, held) = (p.spent(), p.reserved());
    assert_eq!(held, e.steps[9 - 1].cost);
    // She widens the passage before the door is hung: what was approved no longer fits, and is not done.
    assert!(hand(&mut w, "ann", None, [31.2, 0.8, 46.7], [32.8, 3.0, 47.9]).is_done());
    let why = blueprint::next(&mut w, root(), &designs, id, How::Delegated).unwrap_err();
    assert!(why.starts_with("the site has changed since \"door\" was approved"), "{why}");
    let refused = |w: &mut World, who: &str, action: Action, why: &str| {
        let before = w.to_save();
        let out = ask(w, who, action);
        assert!(matches!(&out, Outcome::Denied(s) if s.contains(why)), "{out:?}");
        assert_eq!(w.to_save(), before);
    };
    // What is left is worked out again as the site is now. What is done stays as it was approved.
    let now = left_of(&w, "ann", &designs, id);
    assert_eq!(now.trouble, Vec::<String>::new());
    assert_eq!(now.steps.iter().filter(|s| s.done).count(), 8);
    let plan = std::sync::Arc::new(now.approved(|_| false));
    assert_eq!(plan.steps[..8], w.project(id).unwrap().plan.steps[..8]);
    assert_ne!(plan.steps[8].work, w.project(id).unwrap().plan.steps[8].work);
    refused(&mut w, "bea", Action::ReviseProject { plan: plan.clone() }, "only the project owner can change it");
    let mut other = (*plan).clone();
    other.steps[7].cost.ticks = 1;
    refused(&mut w, "ann", Action::ReviseProject { plan: other.into() }, "only what is not done yet can be changed");
    done(&mut w, "ann", Action::ReviseProject { plan: plan.clone() });
    let p = w.project(id).unwrap();
    assert_eq!((p.spent(), p.reserved(), p.completed()), (spent, Cost::default(), 8), "the door is hers to hang now, and nothing is held for it");
    assert!(matches!(ask(&mut w, "ann", Action::ReviseProject { plan: plan.clone() }), Outcome::Unchanged(_)));
    done(&mut w, "ann", Action::Undo);
    assert_eq!(w.project(id).unwrap().reserved(), held);
    done(&mut w, "ann", Action::Redo);
    // Given up before the door: what is built stays, nothing is held, and it can be taken back.
    let before = w.to_save();
    refused(&mut w, "bea", Action::CancelProject { project: id }, "only the project owner can give it up");
    done(&mut w, "ann", Action::CancelProject { project: id });
    assert!(w.project(id).is_none());
    assert_eq!((w.to_save().edits, w.to_save().elements), (before.edits.clone(), before.elements.clone()));
    done(&mut w, "ann", Action::Undo);
    assert_eq!(w.to_save(), before);
    built(&mut w, "ann", &designs, id, How::ByHand);
    assert!(w.project_member(id, "door").is_some());
}

/// What is wrong with a design is said before anything is done, in the order it would come up, with
/// the site as it was.
#[test]
fn an_estimate_says_what_is_wrong_and_leaves_the_world_as_it_was() {
    let mut w = bank(WorldMode::World);
    let shelf = Shelf::new("wrong");
    let house = done(&mut w, "bea", place("elements/modules/tiny-house.wasm", [32.0, 4.0, 46.0], 0.0))[0];
    done(&mut w, "bea", Action::Lock { id: house, locked: true });
    let before = w.hash();
    let try_ = |w: &World, d: &Blueprint| {
        let (sha, designs) = shelf.design(d);
        let e = tried(w, "ann", &designs, &sha, Site::at(LANDING, 0));
        assert_eq!(w.hash(), before);
        e.trouble
    };
    let room = |lo, hi, checks| Blueprint { checks, ..design("a room", vec![dig("room", lo, hi)]) };
    // Dug from under someone's locked house, which the shovel leaves standing on nothing.
    let trouble = try_(&w, &room([-1500, 0, -4500], [1500, 3200, 200], vec![]));
    assert_eq!(trouble, ["the step \"room\": would remove support from bea's Tiny house"]);
    // The way in is too low for a person, and nothing leads up to it.
    let way = walked("a person walks in", 1700, &[[0, -800, 2000], [0, 0, -2000]]);
    let trouble = try_(&w, &room([-1500, 0, -3500], [1500, 1500, 200], vec![way.clone()]));
    assert_eq!(trouble.len(), 1);
    assert!(trouble[0].starts_with("a person walks in: someone 1.70 m tall gets no nearer [0, 0, -2000] than ["), "{trouble:?}");
    let up = Blueprint { steps: vec![dig("room", [-1500, 0, -3500], [1500, 2200, 200]), step("ramp", Work::Add { of: "stone".into(), what: Volume::Box { lo: [-800, -900, 0], hi: [800, -400, 600], round: 0, blend: 0 } })], ..room([0; 3], [1; 3], vec![way]) };
    assert_eq!(try_(&w, &up), Vec::<String>::new());
    // What is looked for is not there; no one stands within the hill; a survey of what is not so.
    let is = |at, is: &str| Check { name: "it is soil".into(), is: vec![Point { at, is: is.into() }], walk: None };
    assert_eq!(try_(&w, &room([-1500, 0, -3500], [1500, 2200, 200], vec![is([0, 1000, -2000], "soil"), is([0, -500, -2000], "soil")])), ["it is soil: there is nothing at [0, 1000, -2000], not soil"]);
    let within = walked("from within", 1700, &[[0, 0, -5000], [0, 0, -2000]]);
    assert_eq!(try_(&w, &room([-1500, 0, -3500], [1500, 2200, 200], vec![within])), ["from within: no one stands at [0, 0, -5000]: that is inside soil"]);
    let needs = design("needs", vec![step("stone", Work::Survey(vec![Point { at: [0, 100, -1000], is: "stone".into() }]))]);
    assert_eq!(try_(&w, &needs), ["the step \"stone\": the site has soil at [0, 100, -1000], where it needs stone"]);
    // A door in no opening; something that would stand on nothing; and one's own work undone by it.
    let door = step("door", Work::Fit { module: "elements/modules/hobbit-door.wasm".into(), sha256: sha_of("elements/modules/hobbit-door.wasm"), from: [0, 1600, 3000], within: [0, 1000, 1000], seed: 1 });
    let trouble = try_(&w, &design("a door", vec![door]));
    assert!(trouble.len() == 1 && trouble[0].starts_with("the step \"door\": there is no"), "{trouble:?}");
    let floats = step("lantern", Work::Place { module: LANTERN.into(), sha256: sha_of(LANTERN), at: [0, 3000, 2000], turn: 0.0, rot: None, scale: 1.0, seed: 1, params: vec![] });
    assert_eq!(try_(&w, &design("a lantern", vec![floats])), ["the step \"lantern\": once it is done, nothing holds the Post Lantern up at [0, 3000, 2000]"]);
    // A floor of stone level with ground that is solid already: which of them is seen would be up to
    // the rounding of the place. Dug out first, it is the floor.
    let floor = step("floor", Work::Add { of: "stone".into(), what: Volume::Box { lo: [-1500, -200, -3500], hi: [1500, 0, 200], round: 0, blend: 0 } });
    let mut flush = room([-1500, 0, -3500], [1500, 2200, 200], vec![]);
    flush.steps.push(floor.clone());
    let trouble = try_(&w, &flush);
    assert_eq!(trouble, ["the step \"floor\": stone put into solid soil is not seen, and nothing digs that out first at [-1398, -100, -3398]"]);
    let mut deeper = room([-1500, -100, -3500], [1500, 2200, 200], vec![]);
    deeper.steps.push(floor);
    // A ledge as well, whose side lies where a look into the room is: on what was put there since.
    deeper.steps.push(step("ledge", Work::Add { of: "wood".into(), what: Volume::Box { lo: [-1500, 0, -3500], hi: [-1000, 502, 200], round: 0, blend: 0 } }));
    assert_eq!(try_(&w, &deeper), Vec::<String>::new());
    let (sha, designs) = shelf.design(&deeper);
    let e = tried(&w, "ann", &designs, &sha, Site::at(LANDING, 0));
    let mut lined = open(w.to_save());
    done(&mut lined, "ann", Action::StartProject { plan: e.approved(|_| true).into() });
    built(&mut lined, "ann", &designs, e.plan.id, How::Delegated);
    let again = tried(&lined, "ann", &designs, &sha, Site::at(LANDING, 0));
    assert!(again.trouble.is_empty() && again.steps.iter().all(|s| s.there), "{:#?}", again.lines());
    // A chimney's walls are thin, and what is dug out of it later is open as the air was before it: it
    // is not taken for there, nor missed once it is.
    let column = |foot, radius, tall| Volume::Column { foot, radius, tall, round: 0, blend: 0 };
    let stack = step("stack", Work::Add { of: "stone".into(), what: column([-1500, 3000, -3000], 380, 1200) });
    let flue = step("flue", Work::Dig(column([-1500, 2000, -3000], 180, 2300)));
    let stands = Check { name: "it stands".into(), is: vec![Point { at: [-1220, 4100, -3000], is: "stone".into() }, Point { at: [-1500, 4100, -3000], is: "open".into() }], walk: None };
    let chimney = Blueprint { checks: vec![stands], ..design("a chimney", vec![stack, flue]) };
    let (sha, designs) = shelf.design(&chimney);
    let e = tried(&w, "ann", &designs, &sha, Site::at(LANDING, 0));
    assert_eq!((e.trouble.len(), e.steps.iter().map(|s| s.there).collect::<Vec<_>>()), (0, vec![false, false]), "{:#?}", e.lines());
    let mut built_up = open(w.to_save());
    done(&mut built_up, "ann", Action::StartProject { plan: e.approved(|_| true).into() });
    built(&mut built_up, "ann", &designs, e.plan.id, How::Delegated);
    let again = tried(&built_up, "ann", &designs, &sha, Site::at(LANDING, 0));
    assert!(again.trouble.is_empty() && again.steps.iter().all(|s| s.there), "{:#?}", again.lines());
    // Turned at its site, it is still spoken of as it is drawn.
    let (sha, designs) = shelf.design(&needs);
    let e = tried(&w, "ann", &designs, &sha, Site { origin: [35_000, 800, 46_000], turn: 1 });
    assert_eq!(e.trouble, ["the step \"stone\": the site has soil at [0, 100, -1000], where it needs stone"]);
    // Someone else's height: its steps are another's strokes.
    let tall = Blueprint { builder: 2000, ..room([-500, 0, -1500], [500, 2200, 200], vec![]) };
    assert_eq!(try_(&w, &tall)[0], "it is built by someone 2.00 m tall, and you are 1.70 m");
}

/// A dig that ends level with the ground's own surface leaves nothing of it that has any thickness,
/// and still it is seen: whoever drew it up is told, though it can be built.
#[test]
fn a_dig_that_stops_level_with_the_open_leaves_a_skin_and_that_is_told() {
    let w = bank(WorldMode::World);
    let shelf = Shelf::new("skin");
    let notes = |steps: Vec<Step>| {
        let (sha, designs) = shelf.design(&design("a way in", steps));
        let e = tried(&w, "ann", &designs, &sha, Site::at(LANDING, 0));
        assert_eq!(e.trouble, Vec::<String>::new());
        assert_eq!(e.lines().iter().filter(|l| l.starts_with("note ")).count(), e.notes.len());
        e.notes
    };
    // The bank's front is at z = 0.
    let way = |hi: i32| dig("way-in", [-600, 0, -1700], [600, 2150, hi]);
    assert_eq!(notes(vec![way(0)]), ["the step \"way-in\": it stops at [0, 1075, 0], level with the open beyond, and leaves a skin there: dig through that side"]);
    assert_eq!(notes(vec![way(-20)]).len(), 1, "too thin to be drawn");
    assert_eq!(notes(vec![way(-150)]), Vec::<String>::new(), "a wall");
    assert_eq!(notes(vec![way(100)]), Vec::<String>::new());
    // What a later step takes with it is no skin.
    assert_eq!(notes(vec![way(0), dig("porch", [-700, -100, -200], [700, 2250, 200])]), Vec::<String>::new());
    // A cut wider than the way in it opens into, level with the bank's front: what is left before it is
    // a skin, though it is no great part of that side.
    let wide = dig("room", [-2500, 0, -3000], [2500, 2150, -1200]);
    assert_eq!(notes(vec![dig("niche", [-500, 0, -1200], [500, 1500, 200]), wide.clone()]), ["the step \"room\": it stops at [0, 684, -1200], level with the open beyond, and leaves a skin there: dig through that side"]);
    // The lip that a cut leaves where it comes out of a slope is none.
    let slope = step("slope", Work::Dig(Volume::Ball { at: [0, 3200, 0], radius: 2600, blend: 0 }));
    assert_eq!(notes(vec![slope, dig("cut", [-1000, 0, -3000], [1000, 2600, -1700])]), Vec::<String>::new());
    // A flue up to the top of the bank, and one through it.
    let flue = |tall: u32| step("flue", Work::Dig(Volume::Column { foot: [0, 1000, -1500], radius: 180, tall, round: 0, blend: 0 }));
    assert_eq!(notes(vec![way(100), flue(2200)]).len(), 1);
    assert_eq!(notes(vec![way(100), flue(2400)]), Vec::<String>::new());
}

/// Dug by hand in two halves that meet level, a room has a skin across it, and is not taken for dug
/// until that is gone; nor is a dig that is only there to take such a skin away.
#[test]
fn a_skin_across_what_was_dug_is_still_to_be_dug() {
    let mut w = bank(WorldMode::World);
    let shelf = Shelf::new("halves");
    let (sha, designs) = shelf.design(&design("a room", vec![dig("room", [-1000, 0, -3000], [1000, 2100, 200])]));
    let there = |w: &World, sha: &str, designs: &Designs| tried(w, "ann", designs, sha, Site::at(LANDING, 0)).steps.iter().map(|s| s.there).collect::<Vec<_>>();
    assert!(hand(&mut w, "ann", None, [31.0, 0.8, 47.5], [33.0, 2.9, 49.2]).is_done());
    assert!(hand(&mut w, "ann", None, [31.0, 0.8, 46.0], [33.0, 2.9, 47.5]).is_done());
    assert_eq!(there(&w, &sha, &designs), [false]);
    let step = Action::Sculpt { edit: Edit::carve(Shape::Box { half: [1.0, 1.05, 1.6], round: 0.0 }, [32.0, 1.85, 47.6], 0.0, None, PERSON), hit: [0.0; 3], tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } };
    let why = w.found("ann", PERSON, &step, None, &[]).unwrap_err();
    assert_eq!(why.what, "there is still a skin of what was dug");
    assert!((why.at[2] - 47.5).abs() < 0.01, "{why:?}");
    // Trimmed where it is, whether that lies in the middle of what is trimmed or not.
    for (lo, hi) in [(-1600, -1400), (-1550, -1400)] {
        let (trim, trims) = shelf.design(&design("a trim", vec![dig("trim", [-1100, -100, lo], [1100, 2200, hi])]));
        assert_eq!(there(&w, &trim, &trims), [false]);
    }
    assert!(hand(&mut w, "ann", None, [31.0, 0.8, 47.4], [33.0, 2.9, 47.6]).is_done());
    assert_eq!(there(&w, &sha, &designs), [true]);
    assert_eq!(w.found("ann", PERSON, &step, None, &[]), Ok(None));
}

/// Wood is timber and stone is stone; earth, turf and moss are dug where they are needed.
#[test]
fn only_wood_and_stone_are_paid_for_in_supplies() {
    let w = bank(WorldMode::World);
    let put = |id: &str, of: &str, x: i32| step(id, Work::Add { of: of.into(), what: Volume::Box { lo: [x, -900, 1000], hi: [x + 1000, 100, 2000], round: 0, blend: 0 } });
    let all = design("heaps", vec![put("turf", "grass", -4000), put("moss", "moss", -2500), put("earth", "soil", -1000), put("logs", "wood", 500), put("rock", "stone", 2000)]);
    let (sha, designs) = Shelf::new("supplies").design(&all);
    let e = tried(&w, "ann", &designs, &sha, Site::at(LANDING, 0));
    assert_eq!(e.trouble, Vec::<String>::new());
    // A cubic metre of wood is 600 kg, of stone 2200.
    assert_eq!(e.steps.iter().map(|s| (s.cost.timber, s.cost.stone)).collect::<Vec<_>>(), [(0, 0), (0, 0), (0, 0), (8, 0), (0, 5)]);
}

/// A room is as bright as it is meant to be only while its lights last: one whose charge runs out is
/// told, however it is lit when it is set down.
#[test]
fn a_light_that_goes_out_by_itself_is_told() {
    const LAMP: &str = "elements/modules/lamp.wasm";
    let w = bank(WorldMode::World);
    let set = |id: &str, module: &str, x: i32| step(id, Work::Place { module: module.into(), sha256: sha_of(module), at: [x, -600, 2500], turn: 0.0, rot: None, scale: 1.0, seed: 1, params: vec![] });
    let floor = step("floor", Work::Add { of: "stone".into(), what: Volume::Box { lo: [-2000, -1000, 2000], hi: [2000, -600, 3000], round: 0, blend: 0 } });
    let (sha, designs) = Shelf::new("lights").design(&design("lights", vec![floor, set("post", LANTERN, -1000), set("lamp", LAMP, 1000)]));
    let before = w.hash();
    let e = tried(&w, "ann", &designs, &sha, Site::at(LANDING, 0));
    assert_eq!((e.trouble, e.notes), (vec![], vec!["the step \"lamp\": its light goes out by itself after 5 s".to_string()]));
    assert_eq!(w.hash(), before);
    // Known of it before it is set down anywhere.
    let bytes = |m: &str| std::fs::read(root().join(m)).unwrap();
    let lasts = |m: &str| plateau_engine::trial::goes_out(&bytes(plateau_engine::revision::GROUND), &bytes(m), "it").unwrap();
    assert_eq!((lasts(LAMP), lasts(LANTERN)), (Some(5), None));
}

#[test]
fn designs_are_counted_out_whole_and_refused_past_their_limits() {
    let shelf = Shelf::new("limits");
    let nested = |sha: &str, times: usize| design("nest", (0..times).map(|i| step(&format!("n{i}"), Work::Build { blueprint: sha.into(), at: [2000 * i as i32, 0, 0], turn: (i % 4) as u8 })).collect());
    let of = |d: &Blueprint| Designs::of(&shelf.0, d.to_json().as_bytes()).and_then(|(sha, all)| all.lines(&sha));
    let one = shelf.keep(&design("one", vec![dig("hole", [0, 0, 0], [500, 500, 500])]));
    // Nested four deep, and no deeper; sixteen in all, and no more.
    let two = shelf.keep(&nested(&one, 1));
    let three = shelf.keep(&nested(&two, 1));
    assert_eq!(of(&nested(&three, 1)).unwrap().iter().filter(|l| l.starts_with("step")).count(), 1);
    let four = shelf.keep(&nested(&three, 1));
    assert_eq!(of(&nested(&four, 1)).unwrap_err(), "blueprints are nested at most 4 deep, 16 in all");
    assert_eq!(of(&nested(&one, 15)).unwrap().iter().filter(|l| l.starts_with("step   n")).count(), 15);
    assert_eq!(of(&nested(&one, 16)).unwrap_err(), "blueprints are nested at most 4 deep, 16 in all");
    // Steps and earth are counted with what is nested.
    let many = |n: usize| design("many", (0..n).map(|i| dig(&format!("d{i}"), [600 * i as i32, 0, 0], [600 * i as i32 + 500, 500, 500])).collect());
    assert!(of(&many(64)).is_ok());
    assert_eq!(of(&many(65)).unwrap_err(), "a blueprint has 1 to 64 steps, not 65");
    let half = shelf.keep(&many(33));
    assert_eq!(of(&nested(&half, 2)).unwrap_err(), "it has more than 64 steps, those of the blueprints it builds counted");
    let hall = shelf.keep(&design("hall", vec![dig("hall", [0, 0, 0], [8000, 4000, 5000])]));
    assert_eq!(of(&nested(&hall, 2)).unwrap_err(), "it digs and fills 320 m³, and at most 256: the boxes about its strokes, each by itself. The largest are n0.hall 160 m³, n1.hall 160 m³");
    // One that is missing is named, before anything is tried.
    let gone = "7".repeat(64);
    assert_eq!(of(&nested(&gone, 1)).unwrap_err(), "the blueprint 777777777777 is not in this Gallery");
    let mut other = design("small", vec![dig("hole", [0, 0, 0], [5, 5, 5])]);
    other.builder = 17;
    let small = shelf.keep(&other);
    assert_eq!(of(&nested(&small, 1)).unwrap_err(), "small is built by someone 17 mm tall, and what builds it by someone 1700 mm");
    // What is kept is kept from every step, of whichever design, turned as it is.
    let mut keeps = nested(&one, 2);
    keeps.keep.insert("a well".into(), Block { lo: [2100, 0, -400], hi: [2400, 400, -100] });
    assert_eq!(of(&keeps).unwrap_err(), "the step \"n1.hole\" reaches into what is kept: a well", "turned a quarter, it lies behind its origin");
    keeps.keep.insert("a well".into(), Block { lo: [2100, 0, 100], hi: [2400, 400, 400] });
    assert!(of(&keeps).is_ok());
    // What is written wrongly is refused with what is wrong.
    let bad = |change: &dyn Fn(&mut Blueprint)| {
        let mut d = design("bad", vec![dig("hole", [0, 0, 0], [500, 500, 500])]);
        change(&mut d);
        of(&d).unwrap_err()
    };
    let add = |of: &str, round| Work::Add { of: of.into(), what: Volume::Box { lo: [0; 3], hi: [500, 100, 500], round, blend: 0 } };
    assert_eq!(bad(&|d| d.steps.push(d.steps[0].clone())), "a step's id is 1 to 24 small letters, digits and `-`, and no other's: \"hole\"");
    assert_eq!(bad(&|d| d.steps[0].work = add("gold", 0)), "the step \"hole\": \"gold\" is no material");
    assert_eq!(bad(&|d| d.steps[0].work = add("water", 0)), "the step \"hole\": water cannot be built with");
    assert_eq!(bad(&|d| d.steps[0].work = add("stone", 60)), "the step \"hole\": its thinnest side is 100 mm, so it is rounded by at most 50, not 60");
    assert!(bad(&|d| d.steps[0] = dig("hole", [0, 0, 0], [500, 0, 500])).contains("a box goes from its low corner to its high one"));
    assert!(bad(&|d| d.steps[0] = dig("hole", [0, 0, 0], [500, 500, 64_001])).contains("within 64 m of the origin"));
    assert!(bad(&|d| d.builder = 5000).contains("whoever builds it is"));
    assert!(bad(&|d| d.checks.push(Check { name: "nothing".into(), is: vec![], walk: None })).contains("it checks nothing"));
    // All of it at once, so that it need not be sent back for each.
    let wrong = bad(&|d| {
        d.does = "It is tried. ".repeat(50);
        d.steps[0].work = Work::Add { of: "grass".into(), what: Volume::Box { lo: [0; 3], hi: [900, 700, 900], round: 0, blend: 800 } };
        d.steps.push(step("floor", add("gold", 0)));
    });
    assert_eq!(wrong.lines().collect::<Vec<_>>(), [
        "say what it does (`does`) in 1 to 600 bytes, not 650",
        "the step \"hole\": its thinnest side is 700 mm, so it is let in over at most 700, not 800",
        "the step \"floor\": \"gold\" is no material",
    ]);
    assert!(Blueprint::parse(b"{\"name\": \"x\"}").unwrap_err().starts_with("it is not a blueprint: "));
    assert!(Blueprint::parse(&vec![b' '; blueprint::MOST_BYTES + 1]).unwrap_err().contains("at most"));
    let wide = r#"{"name":"x","does":"y","builder":1700,"steps":[{"id":"a","work":{"dig":{"box":{"lo":[0,0,0],"hi":[1,1,1]}}}}],"owner":"ann"}"#;
    assert!(Blueprint::parse(wide.as_bytes()).unwrap_err().contains("unknown field `owner`"));
}

/// What cannot be told apart from others' work, or is not whole, is not made off with.
#[test]
fn only_what_is_wholly_ones_own_is_captured() {
    let mut w = bank(WorldMode::World);
    let all = ([26.0, -2.0, 40.0], [38.0, 8.0, 54.0]);
    let take = |w: &mut World, who: &str, all| blueprint::capture(w, who, all, Site::at(LANDING, 0), "it");
    assert_eq!(take(&mut w, "ann", all).unwrap_err(), "nothing in that box was built by ann");
    staircase(&mut w);
    // The bank under it is no one's: it stands on it, and it is not taken along.
    let c = take(&mut w, "ann", all).unwrap();
    assert_eq!(c.design.steps.len(), 6);
    assert!(c.left.len() == 1 && c.left[0].contains("by no one knows whom") && c.left[0].ends_with("yours stands on it"), "{:?}", c.left);
    // Bea digs a corner of it away: what is there is no longer hers alone to give.
    assert!(hand(&mut w, "bea", None, [32.6, 0.7, 48.7], [33.2, 1.5, 49.6]).is_done() || hand(&mut w, "bea", None, [32.95, 0.7, 48.0], [33.4, 1.5, 49.0]).is_done());
    let why = take(&mut w, "ann", all).unwrap_err();
    assert!(why.starts_with("what was dug by bea at (") && why.contains("changed yours afterwards"), "{why}");
    done(&mut w, "bea", Action::Undo);
    // A box that has only part of it takes what lies wholly in it, and tells what it left.
    let lower = ([31.0, -0.5, 49.05], [33.0, 1.0, 51.0]);
    let c = take(&mut w, "ann", lower).unwrap();
    assert_eq!(c.design.steps.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["put-1", "put-2", "put-3"]);
    // Water, a cut thing and what is held are left out.
    let bench = done(&mut w, "ann", place("elements/modules/bench.wasm", [33.6, 0.0, 51.0], 0.0))[0];
    done(&mut w, "ann", Action::Cut { id: bench, hit: [33.6, 0.45, 51.0], dir: [1.0, 0.0, 0.0], tool: Tool::Saw, material: Some(Material::Wood) });
    let left = take(&mut w, "ann", all).unwrap().left;
    assert!(left.iter().any(|l| l.contains("only whole things are set down again")), "{left:?}");
    // Someone tiny's strokes are written for someone tiny, and one too fine for a millimetre is not.
    let mut tiny = body();
    tiny.size = SIZES[0].1;
    tiny.feet = [28.0, 0.0, 52.0];
    let mut burrow = |r: f32| {
        let edit = Edit::carve(Shape::Sphere { radius: r }, [28.0, 0.0, 52.0], 0.0, None, tiny.size);
        assert_eq!(edit.op, Op::Carve);
        let mut w = bank(WorldMode::World);
        let out = w.apply_settled(Actor { id: "ann", body: &mut tiny }, Action::Sculpt { edit, hit: edit.center, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } });
        assert!(out.is_done(), "{out:?}");
        take(&mut w, "ann", ([27.0, -1.0, 51.0], [29.0, 1.0, 53.0]))
    };
    assert_eq!(burrow(0.012).unwrap().design.builder, 17);
    assert!(burrow(0.0125).unwrap_err().contains("too fine to be written in millimetres"));
}

#[test]
fn existing_work_cannot_be_rebuilt_on_a_zero_estimate() {
    let mut w = bank(WorldMode::World);
    staircase(&mut w);
    let (sha, designs) = Shelf::new("missing-lantern").design(&captured(&mut w, "ann", "stairs").design);
    let e = tried(&w, "ann", &designs, &sha, Site::at(LANDING, 0));
    assert!(e.trouble.is_empty());
    assert_eq!(e.total(), Cost::default());
    done(&mut w, "ann", Action::StartProject { plan: e.approved(|_| true).into() });
    done(&mut w, "ann", Action::Remove { id: 1 });
    for _ in 0..5 {
        let step = blueprint::next(&mut w, root(), &designs, 1, How::Delegated).unwrap();
        done(&mut w, "ann", step);
    }
    let before = w.to_save();
    for how in [How::Delegated, How::ByHand] {
        assert!(blueprint::next(&mut w, root(), &designs, 1, how).unwrap_err().contains("estimated again"));
    }
    let raw = Action::BuildStep { project: 1, step: "lantern-6".into(), delegated: true, found: false };
    assert!(matches!(ask(&mut w, "ann", raw), Outcome::Denied(_)));
    assert_eq!(w.to_save(), before);
    let new = left_of(&w, "ann", &designs, 1);
    assert!(new.trouble.is_empty() && new.total().ticks > 0);
    done(&mut w, "ann", Action::ReviseProject { plan: new.approved(|_| true).into() });
    built(&mut w, "ann", &designs, 1, How::Delegated);
    assert_eq!(w.project(1).unwrap().spent(), new.total());
}

#[test]
fn a_bench_seat_must_clear_what_is_kept_even_when_its_origin_does() {
    let w = bank(WorldMode::World);
    let module = "elements/modules/bench.wasm";
    let bench = Work::Place { module: module.into(), sha256: sha_of(module), at: [0; 3], turn: 0.0, rot: None, scale: 1.0, seed: 5, params: vec![] };
    let mut d = design("bench", vec![step("bench", bench)]);
    d.keep.insert("clear".into(), Block { lo: [300, 410, -50], hi: [600, 460, 50] });
    let (sha, designs) = Shelf::new("keep-bench").design(&d);
    for turn in [0, 1] {
        let e = tried(&w, "ann", &designs, &sha, Site::at([32.0, 4.0, 46.0], turn));
        assert!(e.trouble.iter().any(|s| s.contains("reaches into what is kept: clear")), "{:?}", e.lines());
    }
}

#[test]
fn a_placement_matches_its_seed_and_effective_parameters() {
    let mut w = bank(WorldMode::World);
    let module = "elements/modules/seed.wasm";
    let id = done(&mut w, "ann", place(module, [33.2, 0.0, 50.6], 0.0))[0];
    let pl = w.find(id).unwrap();
    let (pos, rot) = (pl.pos, Some(pl.transform().rot));
    let sha = sha_of(module);
    let mut matches = |seed, params| {
        let action = Action::Place { module: module.into(), pos, yaw: 0.0, rot, scale: 1.0, fitted: false, opening: None, seed: Some(seed), params };
        w.found("ann", PERSON, &action, Some(&sha), &[]) == Ok(Some(id))
    };
    assert!(matches(5, vec![]));
    assert!(matches(5, vec![60.0]));
    assert!(!matches(5, vec![3600.0]));
    assert!(!matches(6, vec![60.0]));
}

/// Three stones of a hand's breadth each, as one sets them with the brush: one on the lawn, one beside
/// it, one on top (hand test, G60).
fn stones(world: &mut World, who: &str, [x, y, z]: [f32; 3]) -> [Edit; 3] {
    let (half, r) = ([0.289; 3], 0.34f32);
    [[x, y + 0.65 * r, z], [x + 1.5 * r, y + 0.2, z], [x, y + 2.15 * r, z]].map(|at| {
        let edit = Edit::add(Shape::Box { half, round: 0.02 }, at, 0.0, Material::Stone, PERSON);
        assert!(ask(world, who, Action::Sculpt { edit, hit: at, tool: Tool::Pickaxe, target: SculptTarget::Terrain { aimed: None } }).is_done());
        edit
    })
}

/// What one built is the same design wherever on it one points, and it stands on the ground as high
/// when it is built again (hand test, G60: its origin was the point aimed at, 1.4 m up, and it went
/// into the ground by as much).
#[test]
fn what_is_kept_stands_on_the_ground_wherever_on_it_one_points() {
    let mut w = bank(WorldMode::World);
    let lawn = plateau_engine::body::look(&mut w.combined(), [32.0, 2.0, 53.0], [0.0, -1.0, 0.0], PERSON, 5.0).unwrap().unwrap()[1] as f32;
    let [_, _, top] = stones(&mut w, "ann", [32.0, lawn, 53.0]);
    let mut kept = |at: [f32; 3], turn: u8| {
        let about = blueprint::together(&w, "ann", at, PERSON).unwrap();
        let site = blueprint::standing(&mut w, "ann", about, PERSON, turn);
        (blueprint::capture(&mut w, "ann", about, site, "stones").unwrap().design, site)
    };
    let foot = kept([32.0, lawn, 53.289], 0);
    assert!((foot.1.origin[1] as f32 / 1000.0 - lawn).abs() < 0.01, "{foot:?} on the lawn at {lawn}");
    for at in [[31.711, lawn + 0.3, 53.0], [32.0, top.center[1] + 0.289, 53.0], [32.79, lawn + 0.2, 53.1]] {
        assert_eq!(kept(at, 0), foot, "from {at:?}");
    }
    // From another side it is into it the other way, and the same but for that.
    let side = kept([31.711, lawn + 0.3, 53.0], 3).0;
    assert!(side != foot.0 && side.alike(&foot.0) && foot.0.alike(&side));
    let mut other = foot.0.clone();
    other.steps.pop();
    assert!(!other.alike(&foot.0));

    // Built again on the lawn it is all there to be built, and stands as high.
    let (sha, designs) = Shelf::new("stones").design(&foot.0);
    let there = [26.0, plateau_engine::body::look(&mut w.combined(), [26.0, 2.0, 55.0], [0.0, -1.0, 0.0], PERSON, 5.0).unwrap().unwrap()[1] as f32, 55.0];
    let e = tried(&w, "ann", &designs, &sha, Site::at(there, 1));
    assert_eq!((e.trouble.len(), e.notes.len()), (0, 0), "{:#?}", e.lines());
    assert!(e.steps.iter().all(|s| !s.there), "{:#?}", e.lines());
    let (stands, stood) = (e.steps[2].bounds[1][1] - there[1], top.center[1] + 0.289 - lawn);
    assert!((stands - stood).abs() < 0.02, "it stands {stands} m high, and stood {stood}");
    // Dug into a hill, it is set down by the ground over it, and is as deep in another.
    let rock = [32_000, -2_500, 58_000];
    let e = tried(&w, "ann", &designs, &sha, Site { origin: rock, turn: 0 });
    let told: Vec<&String> = e.notes.iter().filter(|n| n.contains("wholly underground")).collect();
    let deep = e.steps.iter().filter(|s| s.there).count();
    assert_eq!(told.len(), deep, "{:#?}", e.lines());
    assert!(deep > 0 || !e.trouble.is_empty(), "a design in the rock is said to be as it should: {:#?}", e.lines());
}

/// What is dug into a hill keeps the ground above it for its origin, which was there before it.
#[test]
fn what_is_dug_into_a_hill_is_set_down_by_the_hill() {
    let mut w = bank(WorldMode::World);
    staircase(&mut w);
    let about = blueprint::together(&w, "ann", [32.5, 0.6, 49.3], PERSON).unwrap();
    // Its middle lies at the foot of the bank, whose front is at z = 49.
    let site = blueprint::standing(&mut w, "ann", about, PERSON, 0);
    let middle = 0.5 * (about.0[2] + about.1[2]);
    let bank = if middle < 49.0 { 4.0 } else { 0.0 };
    assert!((site.origin[1] as f32 / 1000.0 - bank).abs() < 0.12, "{site:?} of {about:?}");
}

/// A design in World mode that takes away a wooden shelf and nothing else: it is sawn (hand test, G59).
#[test]
fn a_design_takes_away_wood() {
    let mut w = bank(WorldMode::World);
    let shelf = Edit::add(Shape::Box { half: [0.6, 0.03, 0.2], round: 0.0 }, [32.0, 1.0, 53.0], 0.0, Material::Wood, PERSON);
    let post = Edit::add(Shape::Box { half: [0.1, 0.6, 0.1], round: 0.0 }, [32.0, 0.5, 53.0], 0.0, Material::Wood, PERSON);
    for edit in [post, shelf] {
        assert!(ask(&mut w, "ann", Action::Sculpt { edit, hit: edit.center, tool: Tool::Saw, target: SculptTarget::Terrain { aimed: None } }).is_done());
    }
    let away = design("no shelf", vec![dig("shelf", [-650, 950, -250], [650, 1200, 250])]);
    let (sha, designs) = Shelf::new("shelf").design(&away);
    let e = tried(&w, "ann", &designs, &sha, Site { origin: [32_000, 0, 53_000], turn: 0 });
    assert_eq!(e.trouble, Vec::<String>::new());
    assert!(matches!(e.steps[0].action, Some(Action::Sculpt { tool: Tool::Saw, .. })), "{:?}", e.steps[0]);
    done(&mut w, "ann", Action::StartProject { plan: e.approved(|_| true).into() });
    built(&mut w, "ann", &designs, e.plan.id, How::Delegated);
    let seen = w.survey_points(&[[32.4, 1.0, 53.0], [32.0, 0.6, 53.0]], PERSON).unwrap();
    assert!(seen[0].distance > 0.0 && seen[1].distance < 0.0 && seen[1].material == Material::Wood, "{seen:?}");
}

/// A block set by hand counts as the one asked for up to ten centimetres off, and not beyond, on every
/// side alike and wherever on the grid it lies (hand test, G58).
#[test]
fn a_block_counts_as_near_as_the_rule_says_wherever_it_lies() {
    use plateau_engine::live::projects::NEAR;
    let near = NEAR * PERSON;
    for k in 0..6 {
        let mut w = bank(WorldMode::World);
        let r = k as f32;
        let at = [28.0 + 0.373 * r, 6.0 + 0.117 * r, 53.0 + 0.219 * r];
        let half = [0.289, 0.289 - 0.02 * r, 0.289 + 0.05 * r];
        let block = |at: [f32; 3]| {
            let edit = Edit::add(Shape::Box { half, round: 0.02 }, at, 0.0, Material::Stone, PERSON);
            Action::Sculpt { edit, hit: at, tool: Tool::Pickaxe, target: SculptTarget::Terrain { aimed: None } }
        };
        done(&mut w, "ann", block(at));
        for a in 0..3 {
            for way in [-1.0f32, 1.0] {
                for off in [0.0f32, 0.3, 0.6, 0.9, 0.97, 1.05, 1.1, 1.2, 1.4, 1.6, 1.8, 2.5] {
                    let mut asked = at;
                    asked[a] += way * off * near;
                    let found = w.found("ann", PERSON, &block(asked), None, &[]);
                    assert_eq!(found.is_ok(), off < 1.0, "asked for {:.3} m off along {a} of {at:?}: {found:?}", way * off * near);
                }
            }
        }
    }
}

/// The ground and what stands there, as a save tells it, without who is building what.
fn standing(world: &World) -> (Vec<Edit>, Vec<plateau_engine::PlacedElement>) {
    let save = world.to_save();
    (save.edits, save.elements)
}

fn take_down(world: &mut World, who: &str, project: u32, steps: &[&str], end: bool) -> Outcome {
    ask(world, who, Action::TakeDown { project, steps: steps.iter().map(|s| s.to_string()).collect(), then: if end { Then::Over } else { Then::Again } })
}

/// The room with a wooden shelf in it at `high`, and a lantern on the shelf.
fn furnished(stairs: &str, high: i32) -> Blueprint {
    let mut d = room(stairs);
    d.steps.push(step("shelf", Work::Add { of: "wood".into(), what: Volume::Box { lo: [-1500, high, -4800], hi: [1500, high + 150, -4400], round: 0, blend: 0 } }));
    let lantern = Work::Place { module: LANTERN.into(), sha256: sha_of(LANTERN), at: [900, high + 150, -4600], turn: 0.0, rot: None, scale: 0.3, seed: 1, params: vec![] };
    d.steps.push(step("lantern", lantern));
    d.steps.push(step("bench", Work::Add { of: "stone".into(), what: Volume::Box { lo: [-1500, -100, -3600], hi: [-1000, 450, -2600], round: 0, blend: 0 } }));
    d
}

#[test]
fn what_a_project_built_is_taken_down_again_from_any_step_on_and_after_a_restart() {
    let mut w = bank(WorldMode::World);
    staircase(&mut w);
    let shelf = Shelf::new("taken-down");
    let stairs = shelf.keep(&captured(&mut w, "ann", "stairs").design);
    let (sha, designs) = shelf.design(&furnished(&stairs, 1000));
    let e = tried(&w, "ann", &designs, &sha, Site::at(LANDING, 0));
    assert_eq!(e.trouble, Vec::<String>::new());
    let id = e.plan.id;
    let before = standing(&w);
    done(&mut w, "ann", Action::StartProject { plan: e.approved(|_| true).into() });
    let mut after = Vec::new();
    while w.project(id).unwrap().next_step().is_some() {
        after.push(standing(&w));
        let step = blueprint::next(&mut w, root(), &designs, id, How::Delegated).unwrap();
        done(&mut w, "ann", step);
        // Someone else goes on digging elsewhere meanwhile: their strokes lie among hers.
        if after.len() == 8 {
            assert!(hand(&mut w, "bea", None, [20.0, -0.4, 20.0], [21.0, 0.6, 21.0]).is_done());
        }
    }
    let built = standing(&w);
    let steps: Vec<String> = w.project(id).unwrap().plan.steps.iter().map(|s| s.name.clone()).collect();
    let steps: Vec<&str> = steps.iter().map(String::as_str).collect();
    assert_eq!(steps[6..], ["passage", "room", "door", "shelf", "lantern", "bench"]);
    // The game is closed and opened again: there is nothing to undo any more.
    let kept = w.to_save().to_text();
    let mut w = open(WorldSave::from_text(&kept).unwrap());
    assert!(!ask(&mut w, "ann", Action::Undo).is_done());

    let denied = |out: Outcome, why: &str| assert!(matches!(&out, Outcome::Denied(w) if w.contains(why)), "{out:?}");
    denied(take_down(&mut w, "bea", id, &steps[8..], false), "only the project owner");
    denied(take_down(&mut w, "ann", id, &steps[7..8], false), "what was done after a step goes with it");
    denied(take_down(&mut w, "ann", id, &["cellar"], false), "name steps that are done");
    // Not while she stands in what would be filled: all of it or none.
    let mut inside = Body::standing(&mut w.combined(), [32.0, 1.2, 45.5], PERSON).unwrap();
    let all = Action::TakeDown { project: id, steps: steps[6..].iter().map(|s| s.to_string()).collect(), then: Then::Again };
    denied(w.apply_settled(Actor { id: "ann", body: &mut inside }, all), "room: undoing it would bury ann");
    assert_eq!((standing(&w), w.project(id).unwrap().completed()), (built.clone(), 12));

    // From the shelf on: what was built before stays, and what it cost is hers again.
    let spent = w.project(id).unwrap().spent();
    let down = take_down(&mut w, "ann", id, &steps[9..], false);
    assert_eq!(down.said(), Some("3 steps taken down"));
    assert_eq!(standing(&w), after[9]);
    assert_eq!(w.project(id).unwrap().completed(), 9);
    assert!(w.project(id).unwrap().spent().timber < spent.timber);
    // Undone it is all as it was, and redone it is down again; and it is built again.
    done(&mut w, "ann", Action::Undo);
    assert_eq!(standing(&w).0, built.0);
    assert_eq!(standing(&w).1, built.1);
    assert_eq!(w.to_save().projects, WorldSave::from_text(&kept).unwrap().projects);
    done(&mut w, "ann", Action::Redo);
    assert_eq!((standing(&w).1, w.project(id).unwrap().completed()), (after[9].1.clone(), 9));
    while w.project(id).unwrap().next_step().is_some() {
        let step = blueprint::next(&mut w, root(), &designs, id, How::Delegated).unwrap();
        done(&mut w, "ann", step);
    }
    assert_eq!(standing(&w).0.len(), built.0.len());
    // All of it, and the project with it: the stairs she built before it stay.
    let down = take_down(&mut w, "ann", id, &steps, true);
    assert_eq!(down.said(), Some("12 steps taken down; what was there before, or was made by hand, stays: stairs.dig-1, stairs.put-2, stairs.put-3, stairs.put-4, stairs.put-5, stairs.lantern-6"));
    assert_eq!(w.edits.len(), before.0.len() + 1);
    assert!(before.0.iter().all(|e| w.edits.edits().contains(e)));
    assert_eq!(standing(&w).1, before.1);
    assert!(w.project(id).is_none());
    // One after another it all comes back, and goes back to where she began.
    let edits = w.edits.len();
    for _ in 0..5 {
        done(&mut w, "ann", Action::Undo);
    }
    assert_eq!((w.project(id).unwrap().completed(), standing(&w)), (12, built));
    for _ in 0..5 {
        done(&mut w, "ann", Action::Redo);
    }
    assert_eq!((w.edits.len(), standing(&w).1), (edits, before.1));
}

#[test]
fn a_finished_building_is_changed_by_taking_down_and_building_only_what_differs() {
    let mut w = bank(WorldMode::World);
    staircase(&mut w);
    let shelf = Shelf::new("changed");
    let stairs = shelf.keep(&captured(&mut w, "ann", "stairs").design);
    let site = Site::at(LANDING, 0);
    let (was, high) = shelf.design(&furnished(&stairs, 1000));
    let (now, low) = shelf.design(&furnished(&stairs, 700));
    let unbuilt = w.to_save();
    let mut fresh = open(unbuilt.clone());
    let begin = |w: &mut World, designs: &Designs, sha: &str| {
        let e = tried(w, "ann", designs, sha, site);
        assert_eq!(e.trouble, Vec::<String>::new());
        done(w, "ann", Action::StartProject { plan: e.approved(|_| true).into() });
        built(w, "ann", designs, e.plan.id, How::Delegated);
        e.plan.id
    };
    let id = begin(&mut w, &high, &was);
    let mut w = open(w.to_save());
    let edits = w.edits.len();
    let body = body();
    let by = Builder { root: root(), who: "ann", body: &body };
    let c = blueprint::change(w.to_save(), &by, &high, &low, &now, id, &mut |_| {}).unwrap();
    assert_eq!(c.down, ["shelf", "lantern"]);
    assert!(c.back.timber > 0 && c.estimate.trouble.is_empty(), "{:#?}", c.lines());
    let to_do: Vec<&str> = c.estimate.steps.iter().filter(|s| !s.there).map(|s| s.name.as_str()).collect();
    assert_eq!(to_do, ["shelf", "lantern"]);
    // Taken back whole.
    let (before, high_up) = (standing(&w), w.project(id).cloned());
    done(&mut w, "ann", c.asked(|_| true));
    done(&mut w, "ann", Action::Undo);
    assert_eq!((standing(&w), w.project(id).cloned()), (before, high_up));
    done(&mut w, "ann", c.asked(|_| true));
    // It goes on with what is new: what stays is done already, and is still what it cost.
    let p = w.project(id).unwrap();
    assert_eq!((p.completed(), p.next_step().map(|s| s.name.as_str()), p.plan.steps[7].cost.ticks > 0), (10, Some("shelf"), true));
    built(&mut w, "ann", &low, id, How::Delegated);
    assert_eq!((w.projects().count(), w.edits.len()), (1, edits));
    // It is what it would have been, had it been built so from the first.
    begin(&mut fresh, &low, &now);
    let points: Vec<[f32; 3]> = (0..12 * 12 * 14).map(|k| [30.2 + 0.3 * (k % 12) as f32, 0.5 + 0.25 * (k / 12 % 12) as f32, 43.9 + 0.4 * (k / 144) as f32]).collect();
    assert_eq!(w.survey_points(&points, PERSON).unwrap(), fresh.survey_points(&points, PERSON).unwrap());

    // Without a step: what rests on it has to go as well, and what is only so with it is said.
    let without = |out: &[&str]| furnished(&stairs, 700).without(&out.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &[]);
    assert_eq!(without(&["stairs.put-2"]).unwrap_err(), "stairs.put-2 is a step of stairs, which is left out whole or not at all");
    let (bare, of) = shelf.design(&without(&["shelf", "lantern"]).unwrap());
    let c = blueprint::change(w.to_save(), &by, &low, &of, &bare, w.projects().next().unwrap().plan.id, &mut |_| {}).unwrap();
    assert!(c.estimate.trouble.is_empty() && c.estimate.steps.iter().all(|s| s.there), "{:#?}", c.lines());
    // Tried without it from the first, it is not held to what is so only with it, and says so; without
    // the shelf alone the lantern has nothing to stand on, and that is no check of the design's.
    let mut held = furnished(&stairs, 700);
    held.checks.push(Check { name: "there is a shelf".into(), is: vec![Point { at: [0, 780, -4600], is: "wood".into() }], walk: None });
    let (held, of) = shelf.design(&held);
    let bared = |out: &[&str]| blueprint::estimate_without(unbuilt.clone(), &by, &of, &held, &out.iter().map(|s| s.to_string()).collect::<Vec<_>>(), site, &mut |_| {}).unwrap();
    assert!(!bared(&["shelf"]).2.trouble.is_empty());
    let (sha, left, e) = bared(&["shelf", "lantern"]);
    assert_eq!((e.trouble.len(), e.notes.last().map(String::as_str)), (0, Some("without shelf, lantern it is not held to this any more: there is a shelf")));
    let left = left.get(&sha).unwrap();
    assert!(left.name.ends_with(" without shelf, lantern") && left.checks.len() + 1 == of.get(&held).unwrap().checks.len(), "{}", left.name);
    assert_eq!(bared(&[]).0, held);
    // A deeper room is dug before all that is in it, which goes and comes again.
    let mut deep = furnished(&stairs, 700);
    deep.steps[2] = dig("room", [-1500, 0, -4700], [1500, 2400, -2200]);
    let (deep, of) = shelf.design(&deep);
    let c = blueprint::change(w.to_save(), &by, &low, &of, &deep, w.projects().next().unwrap().plan.id, &mut |_| {}).unwrap();
    assert_eq!(c.down, ["room", "bench", "shelf", "lantern"]);
    assert!(c.estimate.trouble.is_empty() && c.estimate.steps[..7].iter().all(|s| s.there), "{:#?}", c.lines());
}

/// Before it is built one sees it: what is put down with the holes dug through it, the room there will
/// be in the ground, and what stands there; the same wherever it goes, turned as it is to lie.
#[test]
fn a_design_is_seen_before_it_is_built() {
    let mut w = bank(WorldMode::World);
    staircase(&mut w);
    let shelf = Shelf::new("seen");
    let stairs = shelf.keep(&captured(&mut w, "ann", "stairs").design);
    let (sha, designs) = shelf.design(&furnished(&stairs, 1000));
    let seen = plateau_engine::ghost::of(&designs, &sha, 0).unwrap();
    let bounds = |m: &plateau_engine::chunk::Mesh| [0, 1, 2].map(|a| m.positions.iter().fold([f32::INFINITY, f32::NEG_INFINITY], |[lo, hi], p| [lo.min(p[a]), hi.max(p[a])]));
    let near = |is: [[f32; 2]; 3], want: [[f32; 2]; 3]| assert!((0..3).all(|a| (0..2).all(|k| (is[a][k] - want[a][k]).abs() < 0.07)), "{is:?} for {want:?}");
    // The shelf at the back of the room, the treads before it; the room, and the landing cut open.
    near(bounds(&seen.put), [[-1.5, 1.5], [-1.0, 1.15], [-4.8, 1.3]]);
    near(bounds(&seen.dug), [[-1.5, 1.5], [0.0, 2.4], [-4.7, 0.1]]);
    assert_eq!(seen.set.iter().map(|s| (s.step, s.module.as_str())).collect::<Vec<_>>(), [(5, LANTERN), (10, LANTERN)]);
    let turned = plateau_engine::ghost::of(&designs, &sha, 1).unwrap();
    near(bounds(&turned.dug), [[-4.7, 0.1], [0.0, 2.4], [-1.5, 1.5]]);
    // About what it takes is no less than what it does take where nothing is there yet.
    let e = tried(&w, "ann", &designs, &sha, Site::at(LANDING, 0));
    let about = designs.about(&sha).unwrap();
    assert!(about.ticks > e.total().ticks && about.stone >= e.total().stone && about.timber > 0, "{}", about.told());
}

/// A design takes away something that stood there before anything of it, by the name it shows or that
/// of its module, and only what is the builder's own. It is done where nothing of the kind stands, and
/// what is taken down does not bring it back.
#[test]
fn a_design_takes_away_what_was_set_down() {
    let mut w = bank(WorldMode::World);
    let at = |x: f32| [x, 0.0, 52.0];
    let own = done(&mut w, "ann", place(LANTERN, at(31.0), 0.0))[0];
    let other = done(&mut w, "ann", place(LANTERN, at(33.0), 0.0))[0];
    let beas = done(&mut w, "bea", place("elements/modules/bench.wasm", [36.0, 0.0, 52.0], 0.0))[0];
    let site = Site { origin: [32_000, 0, 52_000], turn: 1 };
    // Turned a quarter, what is at -X of the site is before it in the design.
    let take = |what: &str, p: [f32; 3]| step("away", Work::Take { module: what.into(), at: site.of(p) });
    let pad = step("pad", Work::Add { of: "stone".into(), what: Volume::Box { lo: [-300, -100, -1300], hi: [300, 100, -700], round: 0, blend: 0 } });
    let name = w.element_name(own);
    let shelf = Shelf::new("takes");
    for called in [name.as_str(), "lantern", LANTERN] {
        let (sha, designs) = shelf.design(&design("in its place", vec![take(called, [31.0, 0.2, 52.0]), pad.clone()]));
        let e = tried(&w, "ann", &designs, &sha, site);
        assert_eq!((e.trouble.clone(), e.notes.clone()), (vec![], vec![]), "{called}");
        assert!(matches!(e.steps[0].action, Some(Action::Remove { id }) if id == own), "{:?}", e.steps[0]);
        assert_eq!((e.steps[0].cost.timber, e.steps[0].cost.stone), (0, 0));
    }
    // Another's is not taken.
    let (sha, designs) = shelf.design(&design("hers", vec![take("bench", [36.0, 0.2, 52.0])]));
    let why = tried(&w, "ann", &designs, &sha, site).trouble;
    assert!(why.len() == 1 && why[0].contains("bea"), "{why:?}");
    // Where nothing of the kind is, there is nothing to do, and that is told.
    let (sha, designs) = shelf.design(&design("nothing", vec![take("lantern", [32.0, 0.2, 55.0])]));
    let e = tried(&w, "ann", &designs, &sha, site);
    assert!(e.trouble.is_empty() && e.steps[0].there && e.notes.len() == 1, "{:#?}", e.lines());

    let (sha, designs) = shelf.design(&design("in its place", vec![take("lantern", [31.0, 0.2, 52.0]), pad.clone()]));
    let e = tried(&w, "ann", &designs, &sha, site);
    let id = e.plan.id;
    done(&mut w, "ann", Action::StartProject { plan: e.approved(|_| true).into() });
    let next = blueprint::next(&mut w, root(), &designs, id, How::Delegated).unwrap();
    done(&mut w, "ann", next);
    assert!(w.find(own).is_none() && w.find(other).is_some() && w.find(beas).is_some());
    done(&mut w, "ann", Action::Undo);
    assert!(w.find(own).is_some() && w.project(id).unwrap().completed() == 0);
    done(&mut w, "ann", Action::Redo);
    // Saved with it done, and gone on with.
    let mut w = open(WorldSave::from_text(&w.to_save().to_text()).unwrap());
    built(&mut w, "ann", &designs, id, How::Delegated);
    let left = left_of(&w, "ann", &designs, id);
    assert!(left.steps.iter().all(|s| s.done) && left.trouble.is_empty(), "{:#?}", left.lines());
    let down = ask(&mut w, "ann", Action::TakeDown { project: id, steps: vec!["away".into(), "pad".into()], then: Then::Over });
    assert_eq!(down.said(), Some("2 steps taken down; what was taken away stays away: away"));
    assert!(w.find(own).is_none() && w.edits.len() == 1);

    // Taken by hand meanwhile, it is as good as done.
    let e = tried(&w, "ann", &shelf.design(&design("other", vec![take("lantern", [33.0, 0.2, 52.0])])).1, &shelf.design(&design("other", vec![take("lantern", [33.0, 0.2, 52.0])])).0, site);
    done(&mut w, "ann", Action::StartProject { plan: e.approved(|_| true).into() });
    done(&mut w, "ann", Action::Remove { id: other });
    let (_, designs) = shelf.design(&design("other", vec![take("lantern", [33.0, 0.2, 52.0])]));
    assert!(matches!(blueprint::next(&mut w, root(), &designs, e.plan.id, How::Delegated), Ok(Action::BuildStep { found: true, .. })));
}
