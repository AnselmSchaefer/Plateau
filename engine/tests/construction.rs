//! I0 reference build. The survey, approvals and bills are fixtures. The cuts,
//! fitting, ownership, support graph and ordinary saves use the live engine.
use std::collections::BTreeMap;
use std::path::Path;

use plateau_engine::body::{self, Body};
use plateau_engine::compose::CompiledElement;
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave, surface_normal};
use plateau_engine::fit::fit_to_site;
use plateau_engine::graph::{Node, Opening, Relation};
use plateau_engine::live::{Action, ActionLog, Actor, Outcome, SculptTarget, World, replay};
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

#[test]
fn the_half_dug_room_and_the_resolved_actions_replay_offline() {
    let mut world = hill(WorldMode::World);
    let path = corpus("by-hand.jsonl");
    let half = corpus("partial.plateau");
    let mut project = partial();
    let plan = preview(&project.blueprint, &library()).unwrap();
    if std::env::var_os("PLATEAU_KEEP").is_some() {
        let mut trial = hill(WorldMode::World);
        let recording = path.with_extension("tmp");
        trial.set_log(Some(ActionLog::create(&recording).unwrap()));
        for step in &plan.steps {
            if let Some(action) = project.action(&mut trial, step) {
                apply(&mut trial, &project.owner, action).unwrap();
            }
            if step.id == "front" {
                trial.to_save().save_sealed(&half, root()).unwrap();
            }
        }
        trial.set_log(None);
        std::fs::rename(recording, &path).unwrap();
    }
    let log = ActionLog::read(&path).unwrap();
    assert_eq!(log.len(), 5);
    replay(&mut world, &log[..2]).unwrap();
    let mut saved = world.to_save();
    saved.seal(root()).unwrap();
    assert_eq!(saved.to_text(), std::fs::read_to_string(&half).unwrap());
    let mut cold = open(WorldSave::load(&half).unwrap());
    let back = &plan.steps[project.completed.len()];
    assert_eq!(back.id, "back");
    project.finish(&mut cold, back, Route::Manual).unwrap();
    project.finish(&mut cold, &plan.steps[4], Route::Delegated).unwrap();
    project.finish(&mut cold, &plan.steps[5], Route::Guided).unwrap();
    replay(&mut world, &log[2..]).unwrap();
    let mut expected = world.to_save();
    expected.seal(root()).unwrap();
    let mut actual = cold.to_save();
    actual.seal(root()).unwrap();
    assert_eq!(actual.to_text(), expected.to_text());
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
            for (step, route) in plan.steps.iter().zip(routes) {
                p.finish(&mut world, step, route).unwrap();
                if step.id == "front" && routes[1] != routes[3] {
                    if mode == WorldMode::World {
                        assert_eq!(p, partial());
                    }
                    let text = world.to_save().to_text();
                    world = open(WorldSave::from_text(&text).unwrap());
                    p = serde_json::from_slice(&serde_json::to_vec(&p).unwrap()).unwrap();
                    let before = (world.to_save(), p.clone());
                    p.finish(&mut world, step, route).unwrap();
                    assert_eq!(p.finish(&mut world, &plan.steps[5], Manual), Err("prerequisite"));
                    assert_eq!((world.to_save(), p.clone()), before);
                }
            }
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
