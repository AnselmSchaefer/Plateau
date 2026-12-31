//! Construction projects in the live world, checked against what a player's own hand did there
//! before any of this existed (`corpus/house/by-hand.jsonl`, I0).
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use plateau_engine::blueprint::{self, Builder, Designs, Estimate, How, Site};
use plateau_engine::body::Body;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::gallery::{Authored, Gallery, Intake, Kind, Lineage, Reuse};
use plateau_engine::graph::Node;
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, SculptTarget, World, projects, replay};
use plateau_engine::modules::{ModuleCheck, sha256_hex};
use plateau_engine::physics::{Inventory, Tool, WorldMode};
use plateau_engine::rules::AreaPolicy;
use plateau_engine::{Limits, Material, Region, SIZES};

const HOUSE: &[u8] = include_bytes!("corpus/house/house.json");
const ENTRY: &[u8] = include_bytes!("corpus/house/entry.json");
const PERSON: f32 = SIZES[1].1;
const STEPS: [&str; 6] = ["stairs", "passage", "front", "back", "entry.post", "entry.door"];
/// What the engine reckons each of them takes.
const COSTS: [projects::Cost; 6] = [
    projects::Cost { ticks: 0, timber: 0, stone: 0 },
    projects::Cost { ticks: 349, timber: 0, stone: 0 },
    projects::Cost { ticks: 655, timber: 0, stone: 0 },
    projects::Cost { ticks: 655, timber: 0, stone: 0 },
    projects::Cost { ticks: 192, timber: 0, stone: 6 },
    projects::Cost { ticks: 109, timber: 6, stone: 1 },
];
type Checked<T> = Result<T, &'static str>;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

/// The house and the post and door it builds, from a Gallery that has only them.
fn designs() -> &'static Designs {
    static DESIGNS: OnceLock<Designs> = OnceLock::new();
    DESIGNS.get_or_init(|| {
        let dir: PathBuf = Path::new(env!("CARGO_TARGET_TMPDIR")).join("house-gallery");
        std::fs::remove_dir_all(&dir).ok();
        for (name, bytes) in [("entry", ENTRY), ("house", HOUSE)] {
            let authored = Authored { name: name.into(), description: "The I0 house.".into(), tags: vec![], author: "ann".into(), license: "CC0-1.0".into(), reuse: Reuse::Remix, tests: Default::default() };
            let intake = Intake { kind: Kind::Blueprint, stem: name.into(), authored, lineage: Lineage::NEW, source: None, pictures: vec![], prompt: None, imported_from: None, toolchain: "by hand".into() };
            Gallery::at(&dir).add(bytes, intake).unwrap();
        }
        Designs::read(&dir, &sha256_hex(HOUSE)).unwrap()
    })
}

/// What the house would come to on `hill`, reckoned once.
fn estimate() -> &'static Estimate {
    static ESTIMATE: OnceLock<Estimate> = OnceLock::new();
    ESTIMATE.get_or_init(|| {
        let body = Body { feet: [32.0, 0.0, 51.0], ..Body::of_size(PERSON) };
        let by = Builder { root: root(), who: "ann", body: &body };
        blueprint::estimate(hill(WorldMode::World).to_save(), &by, designs(), &sha256_hex(HOUSE), Site::at([32.0, 0.6, 49.0], 0), None, &mut |_| {}).unwrap()
    })
}

fn open(save: WorldSave) -> World {
    World::open(save, None, root(), Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn hill(mode: WorldMode) -> World {
    // The survey finds a bank of soil and three existing stone treads.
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
        // What the house is made of, in the pack of whoever builds it.
        save.inventories.insert("ann".into(), stock());
    }
    open(save)
}

/// The six timber and seven stone of the house.
fn stock() -> Inventory {
    let mut pack = Inventory::new();
    pack.add(Material::Wood, 6.0 * projects::TIMBER_KG);
    pack.add(Material::Stone, 7.0 * projects::STONE_KG);
    pack
}

/// What is set down by hand is made of nothing, and a project takes what it is made of out of the
/// pack: where material is counted, that is all the two differ by.
fn paid_back(save: &mut WorldSave) {
    if save.rules.economy {
        let pack = save.inventories.entry("ann".into()).or_default();
        for m in [Material::Wood, Material::Stone] {
            pack.add(m, stock().get(m));
        }
    }
}

fn stairs(world: &mut World) -> Checked<()> {
    for (n, y) in [0.6, 0.4, 0.2].into_iter().enumerate() {
        let z = 49.35 + 0.4 * n as f32;
        let mut out = Vec::new();
        world.region.sample(&[[32.0, y - 0.02, z], [32.0, y + 0.02, z]], PERSON, &mut out).unwrap();
        if !(out[0].distance < 0.0 && out[0].material == Material::Stone && out[1].distance > 0.0) {
            return Err("changed stairs");
        }
    }
    Ok(())
}

fn apply(world: &mut World, owner: &str, action: Action) -> Checked<Vec<u32>> {
    let mut body = Body::of_size(PERSON);
    body.feet = [32.0, 0.0, 51.0];
    match world.apply_settled(Actor { id: owner, body: &mut body }, action) {
        Outcome::Done(s) => Ok(s.added),
        Outcome::Denied(_) => Err("denied"),
        other => panic!("unexpected outcome {other:?}"),
    }
}

fn corpus(name: &str) -> std::path::PathBuf {
    root().join("engine/tests/corpus/house").join(name)
}

// A scripted player's choices, kept separately from the blueprint. Manual
// work can be replayed without consulting a planner or repeating a fit.
fn recorded_action(id: &str) -> Option<Action> {
    if id == "stairs" {
        return None;
    }
    let index = STEPS[1..].iter().position(|name| *name == id).expect("missing manual input");
    let log = ActionLog::read(&corpus("by-hand.jsonl")).unwrap();
    Some(log[index].action.clone())
}

const MIXED: &[&str] = &["passage", "front", "back", "entry.post"];

fn proposal(approved: &[&str]) -> projects::Plan {
    projects::Plan { id: 12, ..estimate().approved(|step| approved.contains(&step)) }
}

fn begin(plan: projects::Plan) -> Action {
    Action::StartProject { plan: plan.into() }
}

fn build(name: &str, delegated: bool) -> Action {
    Action::BuildStep { project: 12, step: name.into(), delegated, found: false }
}

fn ask(world: &mut World, who: &str, action: Action) -> Outcome {
    let mut body = Body::of_size(PERSON);
    body.feet = [32.0, 0.0, 51.0];
    world.apply_settled(Actor { id: who, body: &mut body }, action)
}

fn retry(world: &mut World, action: Action) {
    let before = (world.to_save(), world.next_id);
    let out = ask(world, "ann", action);
    assert!(matches!(out, Outcome::Unchanged(_)), "{out:?}");
    assert_eq!((world.to_save(), world.next_id), before);
}

fn sealed(world: &World) -> String {
    let mut saved = world.to_save();
    saved.seal(root()).unwrap();
    saved.to_text()
}

fn costs(steps: &[usize]) -> projects::Cost {
    steps.iter().fold(projects::Cost::default(), |t, &i| projects::Cost { ticks: t.ticks + COSTS[i].ticks, timber: t.timber + COSTS[i].timber, stone: t.stone + COSTS[i].stone })
}

/// The running project is read only from the ordinary save.
fn check_half(world: &World) {
    let p = world.project(12).unwrap();
    assert_eq!((p.owner.as_str(), &p.plan.blueprint, p.plan.origin), ("ann", &sha256_hex(HOUSE), [32000, 600, 49000]));
    assert_eq!(p.plan.steps.iter().filter(|s| s.delegated).map(|s| &s.name).collect::<Vec<_>>(), MIXED);
    assert_eq!(p.plan.steps[..p.completed()].iter().map(|s| &s.name).collect::<Vec<_>>(), &STEPS[..3]);
    assert_eq!(p.next_step().unwrap().name, "back");
    assert_eq!(p.spent(), costs(&[0, 1, 2]));
    assert_eq!(p.reserved(), costs(&[3, 4]));
    assert_eq!((p.plan.timber, p.plan.stone), (6, 7));
    assert_eq!(world.inventory("ann").get(Material::Soil), 23407.934);
}

fn check_finished(world: &World) {
    let p = world.project(12).unwrap();
    assert!(p.next_step().is_none());
    assert_eq!(p.reserved(), projects::Cost::default());
    let charged = costs(&[0, 1, 2, 3, 4, 5]);
    assert_eq!(p.spent(), if world.mode == WorldMode::World { charged } else { projects::Cost::default() });
    assert_eq!(world.edits.len(), 7);
    assert_eq!(world.placed.len(), 2);
    assert_eq!(world.project_member(12, "entry.post"), Some(1));
    assert_eq!(world.project_member(12, "entry.door"), Some(2));
    assert!(world.is_held_up(1));
    for kind in [plateau_engine::graph::Kind::Fills, plateau_engine::graph::Kind::AttachedTo] {
        assert!(world.graph.get(kind, &Node::Element(2), &Node::Terrain).is_some());
    }
}

#[test]
fn the_half_dug_room_and_the_resolved_actions_replay_offline() {
    let half = corpus("partial.plateau");
    let path = corpus("project.jsonl");
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("project");
    std::fs::create_dir_all(&dir).unwrap();
    let recording = dir.join("project.jsonl");
    let mut trial = hill(WorldMode::World);
    trial.set_log(Some(ActionLog::create(&recording).unwrap()));
    let start = begin(proposal(MIXED));
    apply(&mut trial, "ann", start.clone()).unwrap();
    retry(&mut trial, start);
    for name in ["stairs", "passage", "front"] {
        apply(&mut trial, "ann", build(name, name != "stairs")).unwrap();
    }
    check_half(&trial);
    let saved = sealed(&trial);
    for name in &STEPS[3..] {
        let step = build(name, *name == "entry.post");
        apply(&mut trial, "ann", step.clone()).unwrap();
        retry(&mut trial, step);
    }
    trial.set_log(None);
    check_finished(&trial);
    let log = ActionLog::read(&recording).unwrap();
    let mut replayed = hill(WorldMode::World);
    replay(&mut replayed, &log[..5]).unwrap();
    assert_eq!(sealed(&replayed), saved);
    replay(&mut replayed, &log[5..]).unwrap();
    assert_eq!(replayed.hash(), trial.hash());

    // Compare the physical results and actual soil credit to the earlier
    // independent by-hand log before recording any new expectation.
    let mut manual = hill(WorldMode::World);
    replay(&mut manual, &ActionLog::read(&corpus("by-hand.jsonl")).unwrap()).unwrap();
    let mut physical = trial.to_save();
    physical.projects = Default::default();
    paid_back(&mut physical);
    assert_eq!(physical, manual.to_save());
    if std::env::var_os("PLATEAU_KEEP").is_some() {
        std::fs::write(&half, &saved).unwrap();
        std::fs::copy(&recording, &path).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&half).unwrap(), saved);
    assert_eq!(std::fs::read(&recording).unwrap(), std::fs::read(&path).unwrap());

    let mut cold = open(WorldSave::load(&half).unwrap());
    check_half(&cold);
    retry(&mut cold, build("front", true));
    let (pairs, rest) = log[5..].as_chunks::<2>();
    assert!(rest.is_empty());
    for pair in pairs {
        replay(&mut cold, &pair[..1]).unwrap();
        let before = sealed(&cold);
        cold = open(WorldSave::from_text(&before).unwrap());
        replay(&mut cold, &pair[1..]).unwrap();
        assert_eq!(sealed(&cold), before);
    }
    check_finished(&cold);
    assert_eq!(sealed(&cold), sealed(&trial));
    cold.reload(&half).unwrap();
    check_half(&cold);
    assert_eq!(sealed(&cold), saved);
}

#[test]
fn the_ledger_follows_undo_redo_and_rollback_and_never_reuses_a_missing_member() {
    let mut w = open(WorldSave::load(&corpus("partial.plateau")).unwrap());
    let state = w.state();
    let before = w.hash();
    for name in &STEPS[3..] {
        let old = sealed(&w);
        let step = build(name, false);
        apply(&mut w, "ann", step.clone()).unwrap();
        let after = sealed(&w);
        apply(&mut w, "ann", Action::Undo).unwrap();
        assert_eq!(sealed(&w), old);
        apply(&mut w, "ann", Action::Redo).unwrap();
        assert_eq!(sealed(&w), after);
        retry(&mut w, step);
    }
    check_finished(&w);
    let mut joined = w.checkpoint().unwrap().open(root(), Limits::default()).unwrap();
    assert_eq!(joined.hash(), w.hash());
    apply(&mut joined, "ann", Action::Undo).unwrap();
    assert_eq!(joined.project(12).unwrap().next_step().unwrap().name, "entry.door");
    apply(&mut w, "ann", Action::Remove { id: 2 }).unwrap();
    let mut cold = open(WorldSave::from_text(&sealed(&w)).unwrap());
    retry(&mut cold, build("entry.door", false));
    assert_eq!(apply(&mut cold, "ann", recorded_action("entry.door").unwrap()).unwrap(), [3]);
    assert_eq!(cold.project_member(12, "entry.door"), None);
    assert_eq!(cold.project_member(12, "entry.post"), Some(1));
    w.restore(&state).unwrap();
    assert_eq!(w.hash(), before);
    check_half(&w);
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Route {
    /// The next step asked for by its name alone: the save has all it takes, without the design.
    Named,
    /// The next step as the design says it, by its owner.
    Guided,
    Delegated,
}

/// The four ways a house is built come to one house and one bill, and it is the house the player's
/// own hand built with no project at all.
#[test]
fn the_same_house_by_hand_with_guidance_by_delegation_and_across_a_restart() {
    use Route::*;
    let hash = sha256_hex(HOUSE);
    let e = estimate();
    assert_eq!(e.trouble, Vec::<String>::new());
    assert_eq!(e.kept.len(), 3);
    assert_eq!(e.steps.iter().map(|s| (s.name.as_str(), s.cost)).collect::<Vec<_>>(), STEPS.into_iter().zip(COSTS).collect::<Vec<_>>());
    // What the design comes to on the site is what the player's hand did there, to the last bit.
    for (step, i) in e.steps.iter().zip(0..) {
        assert_eq!(step.action, recorded_action(STEPS[i]), "{}", step.name);
    }
    for mode in [WorldMode::Workshop, WorldMode::World] {
        let mut manual = hill(mode);
        for step in &STEPS[1..] {
            apply(&mut manual, "ann", recorded_action(step).unwrap()).unwrap();
        }
        for (approved, routes) in [
            (&[][..], [Named; 6]),
            (&[][..], [Guided; 6]),
            (&STEPS[..], [Delegated; 6]),
            (MIXED, [Named, Delegated, Delegated, Named, Delegated, Guided]),
        ] {
            let mut live = hill(mode);
            apply(&mut live, "ann", begin(proposal(approved))).unwrap();
            for (i, route) in routes.into_iter().enumerate() {
                stairs(&mut live).unwrap();
                let request = match route {
                    Named => build(STEPS[i], false),
                    Guided => blueprint::next(&mut live, root(), designs(), 12, How::ByHand).unwrap(),
                    Delegated => blueprint::next(&mut live, root(), designs(), 12, How::Delegated).unwrap(),
                };
                assert_eq!(request, build(STEPS[i], route == Delegated));
                apply(&mut live, "ann", request).unwrap();
                let p = live.project(12).unwrap();
                let world = |c: projects::Cost| if mode == WorldMode::World { c } else { projects::Cost::default() };
                assert_eq!(p.spent(), world(costs(&(0..=i).collect::<Vec<_>>())));
                assert_eq!(p.reserved(), world(costs(&(i + 1..6).filter(|&k| approved.contains(&STEPS[k])).collect::<Vec<_>>())));
                if i == 2 && approved == MIXED {
                    // Taken up again from the save.
                    live = open(WorldSave::from_text(&live.to_save().to_text()).unwrap());
                    retry(&mut live, build("front", true));
                    let before = live.to_save();
                    assert!(matches!(ask(&mut live, "ann", build("entry.door", false)), Outcome::Denied(_)));
                    assert_eq!(live.to_save(), before);
                }
            }
            assert_eq!(live.project(12).unwrap().plan.blueprint, hash);
            assert_eq!(blueprint::next(&mut live, root(), designs(), 12, How::ByHand), Err("every step of it is done".into()));
            check_finished(&live);
            let mut physical = live.to_save();
            physical.projects = Default::default();
            paid_back(&mut physical);
            assert_eq!(physical, manual.to_save());
            assert_eq!(live.inventory("ann").is_empty(), mode == WorldMode::Workshop);
        }
    }
}

#[test]
fn a_changed_site_and_a_revoked_right_stop_the_next_step() {
    let next = |w: &mut World, how| blueprint::next(w, root(), designs(), 12, how);
    let mut damaged = hill(WorldMode::World).to_save();
    damaged.edits.pop();
    let mut damaged = open(damaged);
    apply(&mut damaged, "ann", begin(proposal(&STEPS))).unwrap();
    let before = damaged.to_save();
    assert_eq!(next(&mut damaged, How::Delegated), Err("the site has changed since \"stairs\" was approved: the site has nothing at [0, -420, 1150], where it needs stone".into()));
    assert_eq!(damaged.to_save(), before);

    let mut w = hill(WorldMode::World);
    apply(&mut w, "ann", begin(proposal(MIXED))).unwrap();
    for (i, step) in STEPS[..4].iter().enumerate() {
        let request = next(&mut w, if i == 0 { How::ByHand } else { How::Delegated }).unwrap();
        assert_eq!(request, build(step, i > 0));
        apply(&mut w, "ann", request).unwrap();
    }
    w.rules.set_area(AreaPolicy::owned([0, 0], "bea"));
    let before = w.to_save();
    for how in [How::ByHand, How::Delegated] {
        let request = next(&mut w, how).unwrap();
        assert!(matches!(ask(&mut w, "ann", request), Outcome::Denied(_)));
        assert_eq!(w.to_save(), before);
    }
    w.rules.set_area(AreaPolicy::owned([0, 0], "ann"));
    let request = next(&mut w, How::Delegated).unwrap();
    apply(&mut w, "ann", request).unwrap();
    // The door she kept for herself.
    assert_eq!(next(&mut w, How::Delegated), Err("the next step, \"entry.door\", is yours to do".into()));
    let door = next(&mut w, How::ByHand).unwrap();
    apply(&mut w, "ann", door).unwrap();
    check_finished(&w);
}

#[test]
fn the_door_can_be_replaced_without_rebuilding_the_room() {
    let mut w = open(WorldSave::load(&corpus("partial.plateau")).unwrap());
    for step in &STEPS[3..] {
        apply(&mut w, "ann", build(step, false)).unwrap();
    }
    let (post, old) = (w.project_member(12, "entry.post").unwrap(), w.project_member(12, "entry.door").unwrap());
    let joined = |w: &World, id| [plateau_engine::graph::Kind::Fills, plateau_engine::graph::Kind::AttachedTo].iter().all(|&k| w.graph.get(k, &Node::Element(id), &Node::Terrain).is_some());
    assert!(joined(&w, old));
    let (standing, edits) = (w.find(post).unwrap().clone(), w.to_save().edits);
    apply(&mut w, "ann", Action::Remove { id: old }).unwrap();
    assert!(w.graph.touching(&Node::Element(old)).is_empty());
    assert_eq!(apply(&mut w, "ann", Action::Remove { id: old }), Err("denied"));
    // The project gives no second door: what it did is done. Another is hung by hand.
    retry(&mut w, build("entry.door", false));
    let [new]: [u32; 1] = apply(&mut w, "ann", recorded_action("entry.door").unwrap()).unwrap().try_into().unwrap();
    assert_ne!(new, old);
    assert!(joined(&w, new));
    assert_eq!((w.find(post), w.to_save().edits), (Some(&standing), edits));
}

#[test]
fn the_owner_can_only_advance_the_exact_next_operation_and_only_on_permitted_land() {
    let mut w = open(WorldSave::load(&corpus("partial.plateau")).unwrap());
    let refused = |w: &mut World, who, request| {
        let before = (w.to_save(), w.next_id);
        let out = ask(w, who, request);
        assert!(matches!(out, Outcome::Denied(_)), "{out:?}");
        assert_eq!((w.to_save(), w.next_id), before);
    };
    refused(&mut w, "bea", build("back", true));
    refused(&mut w, "ann", build("entry.post", true));
    refused(&mut w, "ann", begin(proposal(&[])));
    refused(&mut w, "ann", Action::BuildStep { project: 12, step: "back".into(), delegated: true, found: true });
    apply(&mut w, "ann", build("back", true)).unwrap();
    w.rules.set_area(AreaPolicy::owned([0, 0], "bea"));
    refused(&mut w, "ann", build("entry.post", true));
    assert_eq!(w.project(12).unwrap().reserved(), COSTS[4]);
    w.rules.set_area(AreaPolicy::owned([0, 0], "ann"));
    apply(&mut w, "ann", build("entry.post", true)).unwrap();
    refused(&mut w, "ann", build("entry.door", true));
    apply(&mut w, "ann", build("entry.door", false)).unwrap();
    check_finished(&w);
}

#[test]
fn reject_bad_plans_and_corrupt_receipts_before_resuming() {
    let mut w = hill(WorldMode::World);
    let place = recorded_action("entry.post").unwrap();
    for change in 0..13 {
        let mut plan = proposal(MIXED);
        match change {
            0 => plan.blueprint.clear(),
            1 => plan.id = 0,
            2 => plan.steps[2].name = "stairs".into(),
            3 => plan.stone = 4,
            4 => plan.steps[3].cost.ticks = u32::MAX,
            5 => plan.steps = (0..=projects::MAX_STEPS).map(|i| projects::Step { name: format!("s{i}"), ..plan.steps[0].clone() }).collect(),
            6 => plan.steps[0].work = projects::Work::Survey { probes: vec![] },
            7 => plan.steps[0].work = projects::Work::Survey { probes: vec![projects::Probe { offset: [0; 3], material: None }; 65] },
            8 => plan.steps[0].work = projects::Work::Survey { probes: vec![projects::Probe { offset: [i32::MIN, 0, 0], material: None }] },
            // Only a stroke on the ground or a placement is ever a step's.
            9 => plan.steps[1].work = projects::Work::Stroke { action: Box::new(Action::Undo) },
            10 => plan.steps[1].work = projects::Work::Stroke { action: Box::new(build("back", true)) },
            11 => plan.steps[1].work = projects::Work::Stroke { action: Box::new(place.clone()) },
            _ => plan.steps[4].work = projects::Work::Place { action: Box::new(place.clone()), module_sha256: "no hash".into() },
        }
        let before = w.to_save();
        assert!(matches!(ask(&mut w, "ann", begin(plan)), Outcome::Denied(_)));
        assert_eq!(w.to_save(), before);
    }
    let text = std::fs::read_to_string(corpus("partial.plateau")).unwrap();
    let line = text.lines().find(|line| line.starts_with("project ")).unwrap();
    assert!(WorldSave::from_text(&format!("{text}{line}\n")).is_err());
    for receipts in ["[1,null,null]", "[null,null,null,null,null]", "[null,null,null,null,1,1]", "[null,null,null,null,1,2,null]"] {
        let bad = text.replace("[null,null,null]", receipts);
        assert_ne!(bad, text);
        assert!(WorldSave::from_text(&bad).is_err());
    }
    let mut poor = proposal(MIXED);
    poor.timber = 5;
    apply(&mut w, "ann", begin(poor)).unwrap();
    for step in &STEPS[..5] {
        apply(&mut w, "ann", build(step, false)).unwrap();
    }
    let before = w.to_save();
    let out = ask(&mut w, "ann", build("entry.door", false));
    assert_eq!(out.said(), Some("insufficient unreserved project supplies: entry.door lacks 1 units of timber"));
    assert_eq!(w.to_save(), before);
}

#[test]
fn replicas_replay_project_receipts_and_the_session_checks_the_wrapped_module() {
    use plateau_engine::session::{Replica, Session};
    let mut session = Session::new(open(WorldSave::load(&corpus("partial.plateau")).unwrap()));
    session.hash_every = 1;
    let mut ann = Replica::join("ann", &session.join("ann").unwrap(), root(), Limits::default()).unwrap();
    let mut body = Body::of_size(PERSON);
    body.feet = [32.0, 0.0, 51.0];
    for (name, allow) in [("back", true), ("entry.post", false), ("entry.post", true), ("entry.post", true), ("entry.door", true)] {
        session.modules = (!allow).then(Default::default);
        let at = session.seq();
        let request = ann.act(&mut body, build(name, name != "entry.door")).0;
        session.submit(request.clone()).unwrap();
        assert!(session.submit(request).is_none());
        let lines = session.since(at).unwrap();
        assert_eq!(lines[0].unasked, !allow);
        ann.receive(&lines).unwrap();
        ann.receive(&lines).unwrap();
        assert_eq!(ann.world.hash(), session.world().hash());
    }
    check_finished(session.world());
    let bea = Replica::join("bea", &session.join("bea").unwrap(), root(), Limits::default()).unwrap();
    assert_eq!(bea.world.hash(), session.world().hash());
}

#[test]
fn a_partial_shovel_stroke_cannot_earn_a_full_excavation_receipt() {
    // At the garden lawn a deep shovel reaches stone. An ordinary hand
    // stroke takes the soil alone. The planned excavation must remain pending.
    let mut world = hill(WorldMode::World);
    let hit = [38.0, 0.0, 50.0];
    let edit = Edit::carve(Shape::Sphere { radius: 1.2 }, hit, 0.2, None, PERSON);
    let dig = Action::Sculpt { edit, hit, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } };
    let mut plan = proposal(MIXED);
    plan.steps[1].work = projects::Work::resolved(&dig, None).unwrap();
    apply(&mut world, "ann", begin(plan)).unwrap();
    apply(&mut world, "ann", build("stairs", false)).unwrap();
    let before = world.to_save();
    let outcome = ask(&mut world, "ann", build("passage", true));
    assert_eq!(outcome.said(), Some("the Shovel does not dig the stone that is there, and it is all to be dug"));
    assert_eq!(world.to_save(), before);
    apply(&mut world, "ann", dig).unwrap();
    assert_eq!(world.edits.edits().last().unwrap().only, Some(Tool::Shovel.may_carve()));
    assert_eq!(world.project(12).unwrap().next_step().unwrap().name, "passage");
}

#[test]
fn a_rebuilt_module_cannot_silently_replace_a_project_dependency() {
    let mut w = hill(WorldMode::World);
    let mut plan = proposal(MIXED);
    let projects::Work::Place { module_sha256, .. } = &mut plan.steps[4].work else { unreachable!() };
    *module_sha256 = "0".repeat(64);
    apply(&mut w, "ann", begin(plan)).unwrap();
    for step in ["stairs", "passage", "front", "back"] {
        apply(&mut w, "ann", build(step, false)).unwrap();
    }
    let before = w.to_save();
    let out = ask(&mut w, "ann", build("entry.post", true));
    assert_eq!(out.said(), Some("project module changed"));
    assert_eq!(w.to_save(), before);
}

#[test]
fn the_live_project_rechecks_the_stairs_before_and_after_work() {
    for mode in [WorldMode::Workshop, WorldMode::World] {
        let mut missing = hill(mode).to_save();
        missing.edits.pop();
        let mut w = open(missing);
        apply(&mut w, "ann", begin(proposal(MIXED))).unwrap();
        let before = w.hash();
        assert_eq!(ask(&mut w, "ann", build("stairs", false)).said(), Some("changed stairs"));
        assert_eq!(w.hash(), before);
        assert_eq!(w.project(12).unwrap().completed(), 0);

        let mut w = hill(mode);
        apply(&mut w, "ann", begin(proposal(MIXED))).unwrap();
        apply(&mut w, "ann", build("stairs", false)).unwrap();
        let mut missing = w.to_save();
        missing.edits.pop();
        let mut cold = open(missing);
        assert_eq!(ask(&mut cold, "ann", build("passage", true)).said(), Some("changed stairs"));
        assert_eq!(cold.project(12).unwrap().completed(), 1);
    }

    // Even an exactly approved operation cannot damage its own prerequisites.
    let mut w = hill(WorldMode::Workshop);
    let hit = [32.0, 0.6, 49.35];
    let edit = Edit::carve(Shape::Sphere { radius: 0.1 }, hit, 0.0, None, PERSON);
    let cut = Action::Sculpt { edit, hit, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } };
    let mut plan = proposal(MIXED);
    plan.steps[1].work = projects::Work::resolved(&cut, None).unwrap();
    apply(&mut w, "ann", begin(plan)).unwrap();
    apply(&mut w, "ann", build("stairs", false)).unwrap();
    let before = w.hash();
    let out = ask(&mut w, "ann", build("passage", true));
    assert_eq!(out.said(), Some("changed stairs"));
    assert_eq!(w.hash(), before);
    stairs(&mut w).unwrap();

    // Redo must survey again even though the receipt itself moved no soil.
    apply(&mut w, "ann", Action::Undo).unwrap();
    w.rules.set_area(AreaPolicy::owned([0, 0], "ann").with_role("builders", plateau_engine::rules::RolePolicy::builder(), &["bea"]));
    apply(&mut w, "bea", cut).unwrap();
    assert_eq!(ask(&mut w, "ann", Action::Redo).said(), Some("changed stairs"));
    assert_eq!(w.project(12).unwrap().completed(), 0);
    apply(&mut w, "bea", Action::Undo).unwrap();
    apply(&mut w, "ann", Action::Redo).unwrap();
    assert_eq!(w.project(12).unwrap().completed(), 1);
}

#[test]
fn a_cut_under_another_builders_tiny_house_earns_no_receipt() {
    let mut w = hill(WorldMode::Workshop);
    w.rules.set_area(AreaPolicy::owned([0, 0], "cal").with_role("builders", plateau_engine::rules::RolePolicy::builder(), &["ann", "bea"]));
    let log = Path::new(env!("CARGO_TARGET_TMPDIR")).join("house-support.jsonl");
    let start = w.to_save();
    w.set_log(Some(ActionLog::create(&log).unwrap()));
    let pos = [32.0, 4.0, 46.0];
    let house = apply(&mut w, "bea", Action::Place {
        module: "elements/modules/tiny-house.wasm".into(), pos, yaw: 0.0, rot: None, scale: 1.0,
        fitted: false, opening: None, seed: Some(3), params: vec![],
    }).unwrap()[0];
    assert_eq!(w.graph.supports_of(house), [Node::Terrain]);
    let hit = [32.0, 3.8, 46.0];
    let edit = Edit::carve(Shape::Box { half: [0.3, 0.2, 0.3], round: 0.0 }, hit, 0.0, None, PERSON);
    let cut = Action::Sculpt { edit, hit, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } };
    let mut plan = proposal(MIXED);
    plan.steps[1].work = projects::Work::resolved(&cut, None).unwrap();
    apply(&mut w, "ann", begin(plan)).unwrap();
    apply(&mut w, "ann", build("stairs", false)).unwrap();
    let before = w.hash();
    w.take_changes();
    for request in [build("passage", true), cut] {
        let out = ask(&mut w, "ann", request);
        assert!(matches!(&out, Outcome::Denied(s) if s.contains("bea's Tiny house")), "{out:?}");
        assert_eq!(w.hash(), before);
        assert!(w.take_changes().is_empty());
        assert_eq!(w.project(12).unwrap().completed(), 1);
        assert_eq!(w.find(house).unwrap().pos, pos);
        assert_eq!(w.graph.supports_of(house), [Node::Terrain]);
    }
    apply(&mut w, "ann", recorded_action("passage").unwrap()).unwrap();
    assert_eq!(w.find(house).unwrap().pos, pos);
    w.set_log(None);
    let mut again = open(start);
    replay(&mut again, &ActionLog::read(&log).unwrap()).unwrap();
    assert_eq!(again.hash(), w.hash());
}

// The I2 room trial in one world: Bea's tiny home already sits in the box
// the blueprint keeps for it, 30 cm east of the room. Ann builds the fixed
// plan through the live project, then extends the room by hand.
#[test]
fn the_fixed_room_is_built_and_extended_by_hand_beside_a_tiny_home() {
    let tiny = SIZES[0].1;
    for mode in [WorldMode::Workshop, WorldMode::World] {
        let mut start = hill(mode).to_save();
        // Her hollow, inside the reservation, and the tunnel to it from the
        // bank's east face, both dug at her size before the project.
        start.edits.push(Edit::carve(Shape::Box { half: [0.2, 0.2, 0.3], round: 0.0 }, [34.15, 0.8, 45.55], 0.0, None, tiny));
        start.edits.push(Edit::carve(Shape::Box { half: [0.35, 0.02, 0.02], round: 0.0 }, [34.7, 0.62, 45.55], 0.0, None, tiny));
        start.rules.set_area(AreaPolicy::owned([0, 0], "ann").with_role("builders", plateau_engine::rules::RolePolicy::builder(), &["bea"]));
        let mut w = open(start.clone());
        let log = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("room-by-hand-{mode:?}.jsonl"));
        // A matching starting world for replay in the inspector or game window.
        start.save(&log.with_extension("plateau")).unwrap();
        w.set_log(Some(ActionLog::create(&log).unwrap()));

        let home = [34.15, 0.6, 45.55];
        let mut bea = Body::of_size(tiny);
        bea.feet = [34.3, 0.6, 45.55];
        let place = Action::Place {
            module: "elements/modules/tiny-house.wasm".into(), pos: home, yaw: 0.0, rot: None, scale: 1.0,
            fitted: false, opening: None, seed: Some(3), params: vec![],
        };
        let Outcome::Done(s) = w.apply_settled(Actor { id: "bea", body: &mut bea }, place) else { panic!("the tiny house") };
        let [house]: [u32; 1] = s.added.try_into().unwrap();
        assert_eq!(w.graph.supports_of(house), [Node::Terrain]);

        // The fixed plan, each step by Ann's own hand through the project.
        apply(&mut w, "ann", begin(proposal(&[]))).unwrap();
        for step in &STEPS {
            apply(&mut w, "ann", build(step, false)).unwrap();
        }
        let p = w.project(12).unwrap();
        assert!(p.next_step().is_none());
        let (post, door) = (w.project_member(12, "entry.post").unwrap(), w.project_member(12, "entry.door").unwrap());
        let soil = w.inventory("ann").get(Material::Soil);
        let kept = |w: &mut World| {
            stairs(w).unwrap();
            assert!(w.is_held_up(post));
            for kind in [plateau_engine::graph::Kind::Fills, plateau_engine::graph::Kind::AttachedTo] {
                assert!(w.graph.get(kind, &Node::Element(door), &Node::Terrain).is_some());
            }
            assert_eq!(w.find(house).unwrap().pos, home);
            assert_eq!(w.graph.supports_of(house), [Node::Terrain]);
        };
        kept(&mut w);

        let dig_with = |tool: Tool, lo: [f32; 3], hi: [f32; 3]| {
            let center = [0, 1, 2].map(|i| (lo[i] + hi[i]) * 0.5);
            let half = [0, 1, 2].map(|i| (hi[i] - lo[i]) * 0.5);
            let edit = Edit::carve(Shape::Box { half, round: 0.0 }, center, 0.0, None, PERSON);
            Action::Sculpt { edit, hit: center, tool, target: SculptTarget::Terrain { aimed: None } }
        };
        let dig = |lo, hi| dig_with(Tool::Shovel, lo, hi);
        // East, the room may grow up to 5 cm short of her hollow.
        apply(&mut w, "ann", dig([33.55, 0.6, 45.0], [33.9, 2.8, 46.2])).unwrap();
        kept(&mut w);
        // A sunken alcove through the hollow would take the ground from under her house: by the shovel,
        // which leaves the wood and takes the rest, as by the workshop's tool, which takes the whole
        // box. Both are refused before the house can fall.
        let sunken = |tool| dig_with(tool, [33.55, 0.3, 45.0], [34.35, 2.8, 46.2]);
        for tool in if mode == WorldMode::Workshop { &[Tool::Shovel, Tool::All][..] } else { &[Tool::Shovel] } {
            let before = w.hash();
            w.take_changes();
            let out = ask(&mut w, "ann", sunken(*tool));
            assert!(matches!(&out, Outcome::Denied(s) if s.contains("bea's Tiny house")), "{out:?}");
            assert_eq!(w.hash(), before);
            assert!(w.take_changes().is_empty());
            kept(&mut w);
        }

        // West, away from her, the room grows by 75 cm.
        let alcove = dig([29.7, 0.6, 44.3], [30.45, 2.8, 46.7]);
        apply(&mut w, "ann", alcove).unwrap();
        let mut out = Vec::new();
        w.region.sample(&[[30.0, 1.6, 45.5], [29.6, 1.6, 45.5]], PERSON, &mut out).unwrap();
        assert!(out[0].distance > 0.0 && out[1].distance < 0.0, "{out:?}");
        kept(&mut w);
        assert_eq!(w.project(12).unwrap().completed(), 6);
        if mode == WorldMode::World {
            assert!(w.inventory("ann").get(Material::Soil) > soil);
        }

        // The same world comes back from the save and from the log.
        w.set_log(None);
        let mut reopened = open(WorldSave::from_text(&w.to_save().to_text()).unwrap());
        assert_eq!(reopened.to_save(), w.to_save());
        kept(&mut reopened);
        let mut again = open(start);
        replay(&mut again, &ActionLog::read(&log).unwrap()).unwrap();
        assert_eq!(again.hash(), w.hash());
    }
}

#[test]
fn a_survey_sees_inside_a_solid_post_on_the_first_tread() {
    let mut w = hill(WorldMode::Workshop);
    let mut plan = proposal(MIXED);
    let mut post = recorded_action("entry.post").unwrap();
    let Action::Place { pos, scale, .. } = &mut post else { unreachable!() };
    *pos = [32.0, 0.6, 49.35];
    *scale = 0.25;
    let projects::Work::Place { module_sha256, .. } = &plan.steps[4].work else { unreachable!() };
    plan.steps[4].work = projects::Work::resolved(&post, Some(module_sha256)).unwrap();
    apply(&mut w, "ann", begin(plan)).unwrap();
    for step in ["stairs", "passage", "front", "back"] {
        apply(&mut w, "ann", build(step, false)).unwrap();
    }
    // The stone is intact, but the centre of the air probe is 2 cm
    // inside the base of the new pillar, away from every triangle.
    let before = w.hash();
    w.take_changes();
    let out = ask(&mut w, "ann", build("entry.post", false));
    assert_eq!(out.said(), Some("changed stairs"));
    assert_eq!(w.hash(), before);
    assert!(w.take_changes().is_empty());
    assert_eq!(w.project(12).unwrap().completed(), 4);

    // In a separate build the same point can positively identify stone.
    let mut w = hill(WorldMode::Workshop);
    apply(&mut w, "ann", post).unwrap();
    let mut plan = proposal(MIXED);
    let projects::Work::Survey { probes } = &mut plan.steps[0].work else { unreachable!() };
    probes[1].material = Some(Material::Stone);
    apply(&mut w, "ann", begin(plan)).unwrap();
    apply(&mut w, "ann", build("stairs", false)).unwrap();
}

#[test]
fn project_redo_requires_the_original_builder_size() {
    let mut w = hill(WorldMode::Workshop);
    apply(&mut w, "ann", begin(proposal(MIXED))).unwrap();
    apply(&mut w, "ann", build("stairs", false)).unwrap();
    apply(&mut w, "ann", build("passage", true)).unwrap();
    let finished = w.to_save();
    for _ in 0..3 {
        apply(&mut w, "ann", Action::Undo).unwrap();
    }
    for _ in 0..3 {
        let before = w.to_save();
        let mut tiny = Body::of_size(SIZES[0].1);
        tiny.feet = [32.0, 0.0, 51.0];
        let out = w.apply_settled(Actor { id: "ann", body: &mut tiny }, Action::Redo);
        assert_eq!(out.said(), Some("this was planned for a person 1.70 m tall: grow to that size to go on"));
        assert_eq!(w.to_save(), before);
        apply(&mut w, "ann", Action::Redo).unwrap();
    }
    assert_eq!(w.to_save(), finished);
}

#[test]
fn a_builder_role_cannot_override_a_house_lock_when_excavating() {
    let mut w = hill(WorldMode::Workshop);
    w.rules.set_area(AreaPolicy::owned([0, 0], "bea").with_role("builders", plateau_engine::rules::RolePolicy::builder(), &["ann"]));
    let pos = [32.0, 4.0, 46.0];
    let id = apply(&mut w, "bea", Action::Place {
        module: "elements/modules/tiny-house.wasm".into(), pos, yaw: 0.0, rot: None, scale: 1.0,
        fitted: false, opening: None, seed: Some(3), params: vec![],
    }).unwrap()[0];
    let hit = [32.0, 3.8, 46.0];
    let edit = Edit::carve(Shape::Box { half: [0.3, 0.2, 0.3], round: 0.0 }, hit, 0.0, None, PERSON);
    let cut = Action::Sculpt { edit, hit, tool: Tool::All, target: SculptTarget::Terrain { aimed: None } };
    let mut plan = proposal(MIXED);
    plan.steps[1].work = projects::Work::resolved(&cut, None).unwrap();
    apply(&mut w, "ann", begin(plan)).unwrap();
    apply(&mut w, "ann", build("stairs", false)).unwrap();
    let step = build("passage", true);
    apply(&mut w, "ann", step.clone()).unwrap();
    assert!(w.find(id).unwrap().pos[1] < 3.61);
    apply(&mut w, "ann", Action::Undo).unwrap();
    apply(&mut w, "bea", Action::Lock { id, locked: true }).unwrap();
    let before = w.hash();
    w.take_changes();
    for request in [cut, step, Action::Redo] {
        let out = ask(&mut w, "ann", request);
        assert!(matches!(&out, Outcome::Denied(s) if s.contains("bea")), "{out:?}");
        assert_eq!(w.hash(), before);
        assert!(w.take_changes().is_empty());
        assert_eq!(w.find(id).unwrap().pos, pos);
        assert!(w.is_locked(id));
        assert_eq!(w.project(12).unwrap().completed(), 1);
    }
    apply(&mut w, "bea", Action::Lock { id, locked: false }).unwrap();
    apply(&mut w, "ann", Action::Redo).unwrap();
    assert!(w.find(id).unwrap().pos[1] < 3.61);
    assert_eq!(w.project(12).unwrap().completed(), 2);
}
