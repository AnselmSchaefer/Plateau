//! I1 project records and native operations, checked against the I0 reference build.
use std::collections::BTreeMap;
use std::path::Path;

use plateau_engine::body::{self, Body};
use plateau_engine::compose::CompiledElement;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave, surface_normal};
use plateau_engine::fit::fit_to_site;
use plateau_engine::graph::{Node, Opening, Relation};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, SculptTarget, World, projects, replay};
use plateau_engine::modules::{ModuleCheck, sha256_hex};
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::rules::AreaPolicy;
use plateau_engine::site::{SiteContext, SiteProbe};
use plateau_engine::{Limits, Material, Region, SIZES};
use serde::{Deserialize, Serialize};

const HOUSE: &[u8] = include_bytes!("corpus/house/house.json");
const ENTRY: &[u8] = include_bytes!("corpus/house/entry.json");
const PARTIAL: &[u8] = include_bytes!("corpus/house/partial.json");
const PERSON: f32 = SIZES[1].1;
type Mm = [i32; 3];
type Checked<T> = Result<T, &'static str>;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

#[derive(Clone, Copy, Deserialize)]
struct Volume {
    lo: Mm,
    hi: Mm,
}

impl Volume {
    fn overlaps(self, other: Self) -> bool {
        (0..3).all(|a| self.lo[a] < other.hi[a] && other.lo[a] < self.hi[a])
    }

    fn cubic_mm(self) -> Checked<u64> {
        (0..3).try_fold(1u64, |v, a| {
            let width = i64::from(self.hi[a]) - i64::from(self.lo[a]);
            if width <= 0 {
                return Err("invalid box");
            }
            v.checked_mul(width as u64).ok_or("volume")
        })
    }
}

#[derive(Clone, Deserialize)]
enum Work {
    Reuse,
    Dig(Volume),
    Place { at: Mm, module: String, sha256: String },
    Fit { from: Mm, module: String, sha256: String },
}

#[derive(Clone, Deserialize)]
struct Step {
    id: String,
    after: Option<String>,
    work: Work,
    ticks: u32,
    timber: u32,
    stone: u32,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Design {
    #[serde(default)]
    preserve: BTreeMap<String, Volume>,
    steps: Vec<Step>,
    #[serde(default)]
    include: Vec<String>,
}

#[derive(Default)]
struct Plan {
    steps: Vec<Step>,
    protected: Vec<Volume>,
    designs: usize,
    volume: u64,
    ticks: u32,
    units: u32,
}

// Every occurrence costs its full expansion, including empty designs.
// This first design has one shared local frame and globally unique step IDs.
fn expand<'a>(key: &'a str, library: &'a BTreeMap<String, Design>, path: &mut Vec<&'a str>, plan: &mut Plan) -> Checked<()> {
    if path.contains(&key) {
        return Err("cycle");
    }
    if path.len() == 4 || plan.designs == 16 {
        return Err("nesting");
    }
    let design = library.get(key).ok_or("missing dependency")?;
    plan.designs += 1;
    path.push(key);
    plan.protected.extend(design.preserve.values().copied());
    for step in &design.steps {
        if plan.steps.len() == 32 {
            return Err("steps");
        }
        if plan.steps.iter().any(|s| s.id == step.id) || step.after.as_ref() != plan.steps.last().map(|s| &s.id) {
            return Err("prerequisite");
        }
        if let Work::Dig(bounds) = step.work {
            plan.volume = plan.volume.checked_add(bounds.cubic_mm()?).ok_or("volume")?;
            if plan.volume > 32_000_000_000 {
                return Err("volume");
            }
        }
        plan.ticks = plan.ticks.checked_add(step.ticks).ok_or("cost")?;
        plan.units = plan.units.checked_add(step.timber).and_then(|n| n.checked_add(step.stone)).ok_or("cost")?;
        if plan.ticks > 3600 || plan.units > 64 {
            return Err("cost");
        }
        plan.steps.push(step.clone());
    }
    for child in &design.include {
        expand(child, library, path, plan)?;
    }
    path.pop();
    Ok(())
}

fn preview(key: &str, library: &BTreeMap<String, Design>) -> Checked<Plan> {
    let mut plan = Plan::default();
    expand(key, library, &mut Vec::new(), &mut plan)?;
    for step in &plan.steps {
        match &step.work {
            Work::Dig(b) if plan.protected.iter().any(|keep| keep.overlaps(*b)) => return Err("protected"),
            Work::Place { module, sha256, .. } | Work::Fit { module, sha256, .. } => {
                let bytes = match module.as_str() {
                    "pillar" => include_bytes!("../../elements/modules/pillar.wasm").as_slice(),
                    "hobbit-door" => include_bytes!("../../elements/modules/hobbit-door.wasm").as_slice(),
                    _ => return Err("missing module"),
                };
                if &sha256_hex(bytes) != sha256 {
                    return Err("wrong module");
                }
            }
            _ => {}
        }
    }
    Ok(plan)
}

fn library() -> BTreeMap<String, Design> {
    [HOUSE, ENTRY].into_iter().map(|bytes| (sha256_hex(bytes), serde_json::from_slice(bytes).unwrap())).collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Project {
    id: u32,
    owner: String,
    blueprint: String,
    origin: Mm,
    approved: Vec<String>,
    completed: Vec<String>,
    spent_ticks: u32,
    timber: u32,
    stone: u32,
    reserved_timber: u32,
    reserved_stone: u32,
    members: BTreeMap<String, u32>,
}

#[derive(Deserialize)]
struct Assembly {
    project: u32,
    members: BTreeMap<String, u32>,
    replaceable: String,
    requires: Vec<String>,
    recover_timber: u32,
    recover_stone: u32,
    waste_timber: u32,
}

fn partial() -> Project {
    serde_json::from_slice(PARTIAL).unwrap()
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
    open(save)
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

fn fit(world: &mut World, from: [f32; 3], module: &str) -> Action {
    let mut area = world.combined();
    // Probe the right jamb a metre in. Aiming through the passage at
    // the back wall can instead measure the much wider room.
    let inside = [from[0] - 0.3, from[1], from[2] - 4.7];
    let hit = body::look(&mut area, inside.map(f64::from), [1.0, 0.0, 0.0], PERSON, 1.0).unwrap().unwrap();
    let normal = surface_normal(&mut area, hit, PERSON).unwrap();
    let site = SiteContext::measure(&mut area, &SiteProbe { target: hit.map(|v| v as f32), normal, from: Some(from), size: PERSON }).unwrap();
    assert!(site.cavity.as_ref().is_some_and(|c| c.walkable), "{}", site.summary());
    let bytes = std::fs::read(root().join(module)).unwrap();
    let door = CompiledElement::load(module, &bytes, Limits::default()).unwrap();
    let fitted = fit_to_site(&mut world.region, &world.scene, &site, &door, 7).unwrap().unwrap();
    assert!((fitted.tf.pos[2] - 49.0).abs() < 0.25, "{:?}", fitted.tf);
    assert!((fitted.params[plateau_engine::site::P_WIDTH] - 1.2).abs() < 0.05);
    let opening = Opening { target: site.target, normal: site.normal, size: site.size };
    Action::Place {
        module: module.into(), pos: fitted.tf.pos, yaw: 0.0, rot: Some(fitted.tf.rot), scale: fitted.tf.scale,
        fitted: true, opening: Some(opening), seed: Some(7), params: fitted.params,
    }
}

impl Project {
    fn at(&self, local: Mm) -> [f32; 3] {
        [0, 1, 2].map(|i| (self.origin[i] + local[i]) as f32 / 1000.0)
    }

    fn action(&self, world: &mut World, step: &Step) -> Option<Action> {
        Some(match &step.work {
            Work::Reuse => return None,
            Work::Dig(b) => {
                let (lo, hi) = (self.at(b.lo), self.at(b.hi));
                let center = [0, 1, 2].map(|i| (lo[i] + hi[i]) * 0.5);
                let half = [0, 1, 2].map(|i| (hi[i] - lo[i]) * 0.5);
                let edit = Edit::carve(Shape::Box { half, round: 0.0 }, center, 0.0, None, PERSON);
                Action::Sculpt { edit, hit: center, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } }
            }
            Work::Place { at, module, .. } => Action::Place {
                module: format!("elements/modules/{module}.wasm"), pos: self.at(*at), yaw: 0.0, rot: None, scale: 1.0,
                fitted: false, opening: None, seed: Some(7), params: vec![],
            },
            Work::Fit { from, module, .. } => fit(world, self.at(*from), &format!("elements/modules/{module}.wasm")),
        })
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Route {
    Manual,
    Guided,
    Delegated,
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

impl Project {
    // All three requests resolve to the same native operation. A guided
    // request additionally checks the player's choice against the preview.
    fn finish(&mut self, world: &mut World, step: &Step, route: Route) -> Checked<()> {
        if self.completed.contains(&step.id) {
            return Ok(());
        }
        if self.completed.last() != step.after.as_ref() {
            return Err("prerequisite");
        }
        if route == Route::Delegated && !self.approved.contains(&step.id) {
            return Err("outside approval");
        }
        stairs(world)?;
        let mut next = self.clone();
        if world.mode == WorldMode::World {
            next.timber = self.timber.checked_sub(step.timber).ok_or("timber")?;
            next.stone = self.stone.checked_sub(step.stone).ok_or("stone")?;
            next.spent_ticks += step.ticks;
            if self.approved.contains(&step.id) {
                next.reserved_timber -= step.timber;
                next.reserved_stone -= step.stone;
            }
        }
        let action = match route {
            Route::Delegated => self.action(world, step),
            Route::Manual | Route::Guided => {
                let input = recorded_action(&step.id);
                if route == Route::Guided && input != self.action(world, step) {
                    return Err("changed site");
                }
                input
            }
        };
        if let Some(action) = action {
            let added = apply(world, &self.owner, action.clone())?;
            match action {
                Action::Sculpt { edit, .. } => {
                    let mut out = Vec::new();
                    world.region.sample(&[edit.center], PERSON, &mut out).unwrap();
                    assert!(out[0].distance > 0.0);
                    assert!(added.is_empty());
                }
                Action::Place { opening, .. } => {
                    let [id]: [u32; 1] = added.try_into().unwrap();
                    assert!(world.is_held_up(id));
                    if let Some(o) = opening {
                        assert!(world.graph.contains(&Relation::fills(id, Node::Terrain, o)));
                        assert_eq!(world.graph.attached_of(id), [Node::Terrain]);
                    }
                    next.members.insert(step.id.clone(), id);
                }
                _ => unreachable!(),
            }
        }
        next.completed.push(step.id.clone());
        *self = next;
        Ok(())
    }
}

fn start(mode: WorldMode, approved: &[&str]) -> Project {
    let mut p = partial();
    p.completed.clear();
    p.spent_ticks = 0;
    p.approved = approved.iter().map(|s| s.to_string()).collect();
    p.reserved_stone = 0;
    if mode == WorldMode::World {
        for step in preview(&p.blueprint, &library()).unwrap().steps {
            if p.approved.contains(&step.id) {
                p.reserved_timber += step.timber;
                p.reserved_stone += step.stone;
            }
        }
    }
    p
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
    let index = ["passage", "front", "back", "post", "door"].iter().position(|name| *name == id).expect("missing manual input");
    let log = ActionLog::read(&corpus("by-hand.jsonl")).unwrap();
    Some(log[index].action.clone())
}

const MIXED: &[&str] = &["passage", "front", "back", "post"];

fn proposal(approved: &[&str]) -> projects::Plan {
    let p = partial();
    let plan = preview(&p.blueprint, &library()).unwrap();
    let steps = plan.steps.iter().map(|s| {
        let hash = match &s.work {
            Work::Place { sha256, .. } | Work::Fit { sha256, .. } => Some(sha256.as_str()),
            _ => None,
        };
        let work = match recorded_action(&s.id) {
            Some(a) => projects::Work::resolved(&a, hash).unwrap(),
            None => projects::Work::Survey {
                probes: (0..3).flat_map(|i| {
                    let (y, z) = (-200 * i, 350 + 400 * i);
                    [
                        projects::Probe { offset: [0, y - 20, z], material: Some(Material::Stone) },
                        projects::Probe { offset: [0, y + 20, z], material: None },
                    ]
                }).collect(),
            },
        };
        projects::Step {
            name: s.id.clone(),
            delegated: approved.contains(&s.id.as_str()),
            cost: projects::Cost { ticks: s.ticks, timber: s.timber, stone: s.stone },
            work,
        }
    }).collect();
    projects::Plan {
        id: p.id, blueprint: p.blueprint, origin: p.origin, size_mm: 1700,
        timber: p.timber, stone: p.stone, steps,
    }
}

fn begin(plan: projects::Plan) -> Action {
    Action::StartProject { plan: plan.into() }
}

fn build(name: &str, delegated: bool) -> Action {
    Action::BuildStep { project: 12, step: name.into(), delegated, action: recorded_action(name).map(Box::new) }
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

fn check_half(world: &World) {
    // The I0 bill is an independent expectation. The running project is
    // read only from the ordinary save.
    let p = world.project(12).unwrap();
    let expected = partial();
    assert_eq!(p.owner, expected.owner);
    assert_eq!(p.plan.blueprint, sha256_hex(HOUSE));
    assert_eq!(p.plan.origin, expected.origin);
    assert_eq!(p.plan.steps.iter().filter(|s| s.delegated).map(|s| &s.name).collect::<Vec<_>>(), expected.approved.iter().collect::<Vec<_>>());
    assert_eq!(p.plan.steps[..p.completed()].iter().map(|s| &s.name).collect::<Vec<_>>(), expected.completed.iter().collect::<Vec<_>>());
    assert_eq!(p.next_step().unwrap().name, "back");
    assert_eq!(p.spent(), projects::Cost { ticks: expected.spent_ticks, timber: 0, stone: 0 });
    assert_eq!((p.reserved().timber, p.reserved().stone), (expected.reserved_timber, expected.reserved_stone));
    assert_eq!((p.plan.timber, p.plan.stone), (expected.timber, expected.stone));
    assert_eq!(world.inventory("ann").get(Material::Soil), 23407.934);
}

fn check_finished(world: &World) {
    let p = world.project(12).unwrap();
    assert!(p.next_step().is_none());
    assert_eq!(p.reserved(), projects::Cost::default());
    let charged = projects::Cost { ticks: 1860, timber: 6, stone: 7 };
    assert_eq!(p.spent(), if world.mode == WorldMode::World { charged } else { projects::Cost::default() });
    assert_eq!(world.edits.len(), 7);
    assert_eq!(world.placed.len(), 2);
    assert_eq!(world.project_member(12, "post"), Some(1));
    assert_eq!(world.project_member(12, "door"), Some(2));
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
    for name in ["back", "post", "door"] {
        let step = build(name, name == "post");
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
    for name in ["back", "post", "door"] {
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
    assert_eq!(joined.project(12).unwrap().next_step().unwrap().name, "door");
    apply(&mut w, "ann", Action::Remove { id: 2 }).unwrap();
    let mut cold = open(WorldSave::from_text(&sealed(&w)).unwrap());
    retry(&mut cold, build("door", false));
    assert_eq!(apply(&mut cold, "ann", recorded_action("door").unwrap()).unwrap(), [3]);
    assert_eq!(cold.project_member(12, "door"), None);
    assert_eq!(cold.project_member(12, "post"), Some(1));
    w.restore(&state).unwrap();
    assert_eq!(w.hash(), before);
    check_half(&w);
}

#[test]
fn the_same_house_by_hand_with_guidance_by_delegation_and_across_a_restart() {
    use Route::*;
    let plan = preview(&partial().blueprint, &library()).unwrap();
    assert_eq!((plan.steps.len(), plan.ticks, plan.units), (6, 1860, 13));
    for mode in [WorldMode::Workshop, WorldMode::World] {
        let mut baseline = None;
        for (approved, routes) in [
            (&[][..], [Manual; 6]),
            (&[][..], [Guided; 6]),
            (&["stairs", "passage", "front", "back", "post", "door"][..], [Delegated; 6]),
            (&["passage", "front", "back", "post"][..], [Manual, Delegated, Delegated, Manual, Delegated, Manual]),
        ] {
            let mut world = hill(mode);
            let mut p = start(mode, approved);
            let mut live = hill(mode);
            apply(&mut live, "ann", begin(proposal(approved))).unwrap();
            for (step, route) in plan.steps.iter().zip(routes) {
                p.finish(&mut world, step, route).unwrap();
                stairs(&mut live).unwrap();
                let action = if route == Delegated { p.action(&mut live, step) } else { recorded_action(&step.id) };
                let request = Action::BuildStep { project: 12, step: step.id.clone(), delegated: route == Delegated, action: action.map(Box::new) };
                apply(&mut live, "ann", request).unwrap();
                let ledger = live.project(12).unwrap();
                let spent = ledger.spent();
                assert_eq!((ledger.plan.timber - spent.timber, ledger.plan.stone - spent.stone, spent.ticks), (p.timber, p.stone, p.spent_ticks));
                assert_eq!((ledger.reserved().stone, ledger.reserved().timber), (p.reserved_stone, p.reserved_timber));
                let mut actual = live.to_save();
                actual.projects = Default::default();
                assert_eq!(actual, world.to_save());
                if step.id == "front" && routes[1] != routes[3] {
                    if mode == WorldMode::World {
                        assert_eq!(p, partial());
                    }
                    let text = world.to_save().to_text();
                    world = open(WorldSave::from_text(&text).unwrap());
                    live = open(WorldSave::from_text(&live.to_save().to_text()).unwrap());
                    retry(&mut live, build("front", true));
                    let before = (world.to_save(), p.clone());
                    p.finish(&mut world, step, route).unwrap();
                    assert_eq!(p.finish(&mut world, &plan.steps[5], Manual), Err("prerequisite"));
                    assert_eq!((world.to_save(), p.clone()), before);
                }
            }
            check_finished(&live);
            stairs(&mut world).unwrap();
            assert_eq!(world.edits.len(), 7);
            assert_eq!((p.reserved_stone, p.reserved_timber), (0, 0));
            let bill = (p.timber, p.stone, p.spent_ticks);
            if mode == WorldMode::World {
                assert_eq!(bill, (0, 0, 1860));
                assert!(world.inventory("ann").get(Material::Soil) > 0.0);
            } else {
                assert_eq!(bill, (6, 7, 0));
                assert!(world.inventory("ann").is_empty());
            }
            let text = world.to_save().to_text();
            assert_eq!(&text, baseline.get_or_insert_with(|| text.clone()));
        }
    }
}

#[test]
fn approval_cannot_override_a_changed_staircase_or_revoked_build_rights() {
    let plan = preview(&partial().blueprint, &library()).unwrap();
    for mode in [WorldMode::Workshop, WorldMode::World] {
        let mut world = hill(mode);
        let mut p = start(mode, &["stairs", "passage", "front", "back", "post"]);
        let mut missing = world.to_save();
        missing.edits.pop();
        let mut damaged = open(missing);
        let before = (p.clone(), damaged.to_save());
        assert_eq!(p.finish(&mut damaged, &plan.steps[0], Route::Delegated), Err("changed stairs"));
        assert_eq!((p.clone(), damaged.to_save()), before);

        for step in &plan.steps[..4] {
            p.finish(&mut world, step, Route::Delegated).unwrap();
        }
        world.rules.set_area(AreaPolicy::owned([0, 0], "bea"));
        let before = (p.clone(), world.to_save());
        for route in [Route::Manual, Route::Guided, Route::Delegated] {
            assert_eq!(p.finish(&mut world, &plan.steps[4], route), Err("denied"));
            assert_eq!((p.clone(), world.to_save()), before);
        }
    }
}

#[test]
fn the_door_can_be_replaced_without_rebuilding_the_room() {
    let a: Assembly = serde_json::from_slice(include_bytes!("corpus/house/assembly.json")).unwrap();
    let mut p = start(WorldMode::World, &["passage", "front", "back", "post"]);
    let plan = preview(&p.blueprint, &library()).unwrap();
    let mut world = hill(WorldMode::World);
    for step in &plan.steps[..5] {
        p.finish(&mut world, step, Route::Manual).unwrap();
    }
    let door = &plan.steps[5];
    let before = (p.clone(), world.to_save());
    assert_eq!(p.finish(&mut world, door, Route::Delegated), Err("outside approval"));
    p.timber -= 1;
    assert_eq!(p.finish(&mut world, door, Route::Manual), Err("timber"));
    p.timber += 1;
    assert_eq!((p.clone(), world.to_save()), before);
    p.finish(&mut world, door, Route::Manual).unwrap();
    assert_eq!(a.project, p.id);
    assert_eq!(a.members, p.members);
    let old = p.members[&a.replaceable];
    let post = world.find(p.members["post"]).unwrap().clone();
    let edits = world.to_save().edits;
    let check_joint = |w: &World, id| {
        for name in &a.requires {
            let kind = plateau_engine::graph::Kind::from_name(name).unwrap();
            assert!(w.graph.get(kind, &Node::Element(id), &Node::Terrain).is_some());
        }
    };
    check_joint(&world, old);
    apply(&mut world, &p.owner, Action::Remove { id: old }).unwrap();
    assert!(world.graph.touching(&Node::Element(old)).is_empty());
    assert_eq!(p.members.remove(&a.replaceable), Some(old));
    assert_eq!(p.completed.pop().as_ref(), Some(&a.replaceable));
    p.timber += a.recover_timber;
    p.stone += a.recover_stone;
    assert_eq!((p.timber + a.waste_timber, p.stone), (door.timber, door.stone));
    assert_eq!(apply(&mut world, &p.owner, Action::Remove { id: old }), Err("denied"));
    assert_eq!(p.finish(&mut world, door, Route::Manual), Err("timber"));
    p.timber += 1;
    p.finish(&mut world, door, Route::Guided).unwrap();
    let new = p.members["door"];
    assert_ne!(new, old);
    check_joint(&world, new);
    assert_eq!(world.find(post.id), Some(&post));
    assert_eq!(world.to_save().edits, edits);
    assert_eq!((p.timber, p.stone, p.spent_ticks), (0, 0, 1980));
}

#[test]
fn expanded_costs_dependencies_and_protected_volumes_are_checked_before_work() {
    // Synthetic graphs exercise the expander independently of content hashing.
    let key = sha256_hex(HOUSE);
    let entry = sha256_hex(ENTRY);
    let check = |lib: &BTreeMap<String, Design>| preview(&key, lib).map(|_| ());
    let mut lib = library();
    lib.remove(&entry);
    assert_eq!(check(&lib), Err("missing dependency"));
    let mut lib = library();
    lib.get_mut(&entry).unwrap().include.push(key.clone());
    assert_eq!(check(&lib), Err("cycle"));
    let mut lib = library();
    let Work::Fit { sha256, .. } = &mut lib.get_mut(&entry).unwrap().steps[1].work else { unreachable!() };
    sha256.clear();
    assert_eq!(check(&lib), Err("wrong module"));
    let mut lib = library();
    let Work::Dig(b) = &mut lib.get_mut(&key).unwrap().steps[2].work else { unreachable!() };
    b.hi[0] = 2000;
    assert_eq!(check(&lib), Err("protected"));
    let mut lib = library();
    lib.get_mut(&entry).unwrap().steps[0].ticks = u32::MAX;
    assert_eq!(check(&lib), Err("cost"));
    let mut lib = library();
    let last = &mut lib.get_mut(&entry).unwrap().steps[1];
    last.ticks += 3600 - 1860;
    last.timber += 64 - 13;
    assert_eq!(check(&lib), Ok(()));
    lib.get_mut(&entry).unwrap().steps[1].stone += 1;
    assert_eq!(check(&lib), Err("cost"));

    let empty = Design { steps: vec![], preserve: BTreeMap::new(), include: vec![] };
    let mut lib = library();
    lib.insert("leaf".into(), empty.clone());
    lib.get_mut(&entry).unwrap().include = vec!["leaf".into(); 14];
    assert_eq!(check(&lib), Ok(()));
    lib.get_mut(&entry).unwrap().include.push("leaf".into());
    assert_eq!(check(&lib), Err("nesting"));
    let mut lib = library();
    let mut parent = entry.clone();
    for depth in 3..=5 {
        let child = depth.to_string();
        lib.get_mut(&parent).unwrap().include.push(child.clone());
        lib.insert(child.clone(), empty.clone());
        assert_eq!(check(&lib), if depth == 5 { Err("nesting") } else { Ok(()) });
        parent = child;
    }

    let mut lib = library();
    for i in 7..=33 {
        let steps = &mut lib.get_mut(&entry).unwrap().steps;
        let after = Some(steps.last().unwrap().id.clone());
        steps.push(Step { id: i.to_string(), after, work: Work::Reuse, ticks: 0, timber: 0, stone: 0 });
        assert_eq!(check(&lib), if i > 32 { Err("steps") } else { Ok(()) });
    }
    let mut lib = library();
    let design = lib.get_mut(&key).unwrap();
    design.steps.truncate(2);
    design.include.clear();
    design.steps[1].work = Work::Dig(Volume { lo: [0; 3], hi: [4000, 4000, 2000] });
    assert_eq!(check(&lib), Ok(()));
    lib.get_mut(&key).unwrap().steps[1].work = Work::Dig(Volume { lo: [0; 3], hi: [4000, 4000, 2001] });
    assert_eq!(check(&lib), Err("volume"));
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
    refused(&mut w, "ann", build("post", true));
    refused(&mut w, "ann", begin(proposal(&[])));
    for action in [None, recorded_action("passage"), Some(Action::Undo), Some(build("back", true))] {
        refused(&mut w, "ann", Action::BuildStep { project: 12, step: "back".into(), delegated: true, action: action.map(Box::new) });
    }
    apply(&mut w, "ann", build("back", true)).unwrap();
    w.rules.set_area(AreaPolicy::owned([0, 0], "bea"));
    refused(&mut w, "ann", build("post", true));
    assert_eq!(w.project(12).unwrap().reserved().stone, 5);
    w.rules.set_area(AreaPolicy::owned([0, 0], "ann"));
    apply(&mut w, "ann", build("post", true)).unwrap();
    refused(&mut w, "ann", build("door", true));
    apply(&mut w, "ann", build("door", false)).unwrap();
    check_finished(&w);
}

#[test]
fn reject_bad_plans_and_corrupt_receipts_before_resuming() {
    let mut w = hill(WorldMode::World);
    for change in 0..9 {
        let mut plan = proposal(MIXED);
        match change {
            0 => plan.blueprint.clear(),
            1 => plan.id = 0,
            2 => plan.steps[2].name = "stairs".into(),
            3 => plan.stone = 4,
            4 => plan.steps[3].cost.ticks = u32::MAX,
            5 => plan.steps = vec![plan.steps[0].clone(); 33],
            6 => plan.steps[0].work = projects::Work::Survey { probes: vec![] },
            7 => plan.steps[0].work = projects::Work::Survey { probes: vec![projects::Probe { offset: [0; 3], material: None }; 65] },
            _ => plan.steps[0].work = projects::Work::Survey { probes: vec![projects::Probe { offset: [i32::MIN, 0, 0], material: None }] },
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
    for step in ["stairs", "passage", "front", "back", "post"] {
        apply(&mut w, "ann", build(step, false)).unwrap();
    }
    let before = w.to_save();
    let out = ask(&mut w, "ann", build("door", false));
    assert_eq!(out.said(), Some("insufficient unreserved project supplies"));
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
    for (name, allow) in [("back", true), ("post", false), ("post", true), ("post", true), ("door", true)] {
        session.modules = (!allow).then(Default::default);
        let at = session.seq();
        let request = ann.act(&mut body, build(name, name != "door")).0;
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
    let request = Action::BuildStep { project: 12, step: "passage".into(), delegated: true, action: Some(Box::new(dig.clone())) };
    let outcome = ask(&mut world, "ann", request);
    assert_eq!(outcome.said(), Some("tool cannot complete the project cut"));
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
    let out = ask(&mut w, "ann", build("post", true));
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
    let out = ask(&mut w, "ann", Action::BuildStep { project: 12, step: "passage".into(), delegated: true, action: Some(Box::new(cut.clone())) });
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
    for request in [Action::BuildStep { project: 12, step: "passage".into(), delegated: true, action: Some(Box::new(cut.clone())) }, cut] {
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
        for step in ["stairs", "passage", "front", "back", "post", "door"] {
            apply(&mut w, "ann", build(step, false)).unwrap();
        }
        let p = w.project(12).unwrap();
        assert!(p.next_step().is_none());
        let (post, door) = (w.project_member(12, "post").unwrap(), w.project_member(12, "door").unwrap());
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
        // A sunken alcove through the hollow would take the floor from under
        // her house. A shovel stops at the house's wood and digs less.
        let sunken = |tool| dig_with(tool, [33.55, 0.3, 45.0], [34.35, 2.8, 46.2]);
        let out = ask(&mut w, "ann", sunken(Tool::Shovel));
        assert!(matches!(&out, Outcome::Done(s) if s.fell.is_empty() && s.said.as_deref().is_some_and(|m| m.starts_with("Shovel stopped at wood"))), "{out:?}");
        kept(&mut w);
        apply(&mut w, "ann", Action::Undo).unwrap();
        // The workshop's tool takes the whole box and is refused before
        // the house can fall.
        if mode == WorldMode::Workshop {
            let before = w.hash();
            w.take_changes();
            let out = ask(&mut w, "ann", sunken(Tool::All));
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
    let mut post = recorded_action("post").unwrap();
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
    let out = ask(&mut w, "ann", Action::BuildStep { project: 12, step: "post".into(), delegated: false, action: Some(Box::new(post.clone())) });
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
        assert_eq!(out.said(), Some("project mode or builder size changed"));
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
    let step = Action::BuildStep { project: 12, step: "passage".into(), delegated: true, action: Some(Box::new(cut.clone())) };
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
