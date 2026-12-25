//! Construction projects. The approved plan pins resolved native operations.
//! A prefix of receipts is the sole source of progress, expenditure and holds.
//! Placements keep their normal graph nodes, ownership and physical behaviour.
//!
//! A step is done by its own operation, whoever asks for it, or is found done:
//! what its owner made by hand, however they went about it, is looked at and earns
//! the receipt if it is what the step would have made, or what the strokes after it
//! leave of that (`World::found`). Of the steps still to do, the owner may change
//! the operations, the costs and who does them (`Action::ReviseProject`), or give
//! all of them up (`Action::CancelProject`). What was done stays as it is either way.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wasmtime::{Result, bail};

use super::action::Refused;
use super::{Action, Actor, SculptTarget, World};
use crate::edit::{Edit, Op, Shape};
use crate::math::Exact;
use crate::physics::{Tool, WorldMode};

const MAX_PROJECTS: usize = 64;
pub const MAX_STEPS: usize = 64;
const MAX_PROBES: usize = 64;
const MAX_RECORD: usize = 64 * 1024;
/// The most labour (ticks) and supplies (timber and stone together) one plan may ask for.
pub const MAX_TICKS: u32 = 36_000;
pub const MAX_UNITS: u32 = 256;
/// How near what was made by hand must come to what a step asks for, as a share of the builder's
/// height: ten centimetres for a person.
pub const NEAR: f32 = 0.06;
/// The most points a volume made by hand is looked at in.
const MAX_LOOKED: usize = 4096;
/// How much of what shows of something put down may be of something else: a tuft of the ground it was
/// put on.
const OTHER: f32 = 0.25;
/// What is thinner is not drawn whole, and how near two surfaces are one, as shares of the builder's
/// height.
const THIN: f32 = 0.04;
/// How far off a machine may stand from what it digs for a project (metres).
const MACHINE_BY: f32 = 8.0;
const LEVEL: f32 = 0.005;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    pub ticks: u32,
    pub timber: u32,
    pub stone: u32,
}

/// One point of existing work to preserve, in millimetres from the site origin.
/// A material requires its interior. None requires open air.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub offset: [i32; 3],
    pub material: Option<crate::Material>,
}

/// Only a survey, a single terrain stroke or a placement can earn a receipt.
/// The resolved action is kept whole, with the measured opening and parameters:
/// what was agreed to is what is done, and the save needs no design to do it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Work {
    Survey { probes: Vec<Probe> },
    Stroke { action: Box<Action> },
    Place { action: Box<Action>, module_sha256: String },
}

impl Work {
    pub fn resolved(action: &Action, module_sha256: Option<&str>) -> Result<Self> {
        let work = match module_sha256 {
            None => Self::Stroke { action: Box::new(action.clone()) },
            Some(hash) => Self::Place { action: Box::new(action.clone()), module_sha256: hash.into() },
        };
        if !work.valid() {
            bail!("invalid project operation");
        }
        Ok(work)
    }

    fn valid(&self) -> bool {
        match self {
            Self::Survey { probes } => !probes.is_empty(),
            Self::Stroke { action } => action.is_finite() && matches!(**action, Action::Sculpt { target: SculptTarget::Terrain { aimed: None }, .. }),
            Self::Place { action, module_sha256 } => action.is_finite() && matches!(**action, Action::Place { seed: Some(_), .. }) && valid_hash(module_sha256),
        }
    }

    /// What it asks of the world. `None`: it only looks.
    pub fn action(&self) -> Option<&Action> {
        match self {
            Self::Survey { .. } => None,
            Self::Stroke { action } | Self::Place { action, .. } => Some(action),
        }
    }

    pub(crate) fn action_mut(&mut self) -> Option<&mut Action> {
        match self {
            Self::Survey { .. } => None,
            Self::Stroke { action } | Self::Place { action, .. } => Some(action),
        }
    }

    /// The stroke it makes on the ground, if it makes one.
    pub fn stroke(&self) -> Option<&Edit> {
        match self.action() {
            Some(Action::Sculpt { edit, .. }) => Some(edit),
            _ => None,
        }
    }

    pub fn module_sha256(&self) -> Option<&str> {
        match self {
            Self::Place { module_sha256, .. } => Some(module_sha256),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub name: String,
    pub delegated: bool,
    pub cost: Cost,
    pub work: Work,
}

/// The order is the prerequisite chain. Coordinates and size are millimetres.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub id: u32,
    pub blueprint: String,
    pub origin: [i32; 3],
    /// Quarter turns of the design about its origin.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub turn: u8,
    pub size_mm: u32,
    pub timber: u32,
    pub stone: u32,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub plan: Arc<Plan>,
    pub owner: String,
    pub mode: WorldMode,
    // One entry per completed step. Only a placement has a component ID.
    // Removal leaves its receipt intact so a retry cannot recreate it.
    completed: Vec<Option<u32>>,
    /// Begun where tools and materials are real (`RuleBook::real_tools`): what is built is made of what
    /// was brought (`Action::Supply`), dug with a tool or a machine that is there, and takes its time.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    real: bool,
    /// Grams of timber and of stone brought, and of each used.
    #[serde(default, skip_serializing_if = "is_none_of")]
    brought: [u64; 2],
    #[serde(default, skip_serializing_if = "is_none_of")]
    used: [u64; 2],
    /// The tick the work under way is done.
    #[serde(default, skip_serializing_if = "is_no_tick")]
    busy: u64,
}

fn is_none_of(v: &[u64; 2]) -> bool {
    *v == [0, 0]
}

fn is_no_tick(v: &u64) -> bool {
    *v == 0
}

/// What a unit of timber and one of stone weigh, in grams.
pub const UNIT_G: [u64; 2] = [75_000, 500_000];

/// What is brought to a project: of what one carries, or a thing taken apart for its wood and stone.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Supplied {
    Pack { material: crate::Material, kg: f32 },
    Thing { id: u32 },
}

/// How a step is dug: with what, in how many strokes, and what that takes of the clock and the tank.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Digging {
    pub with: u32,
    pub stroke: u16,
    pub grip: Option<(u32, u16)>,
    pub strokes: u32,
    pub ticks: u64,
    pub joules: u64,
}

fn is_zero(v: &u8) -> bool {
    *v == 0
}

fn valid_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

impl Project {
    fn validate(&self) -> Result<()> {
        let p = &self.plan;
        if p.id == 0 || !valid_hash(&p.blueprint) || p.turn > 3 || p.size_mm == 0 || p.steps.is_empty() || p.steps.len() > MAX_STEPS
            || self.completed.len() > p.steps.len() || !crate::session::valid_player_id(&self.owner)
        {
            bail!("invalid project or site");
        }
        let mut names = BTreeSet::new();
        let mut samples = 0;
        let (mut ticks, mut units) = (0u64, 0u64);
        for (i, step) in p.steps.iter().enumerate() {
            if step.name.is_empty() || step.name.len() > 64 || !step.name.bytes().all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))
                || !names.insert(&step.name)
            {
                bail!("invalid or duplicate project step");
            }
            match &step.work {
                Work::Survey { probes } if step.cost == Cost::default() && !probes.is_empty() => {
                    samples += probes.len();
                    if samples > MAX_PROBES || probes.iter().any(|q| q.offset.iter().any(|v| v.unsigned_abs() > 64_000)) {
                        bail!("survey exceeds site or sample limit");
                    }
                }
                work @ (Work::Stroke { .. } | Work::Place { .. }) if work.valid() => {}
                _ => bail!("invalid project work"),
            }
            if let Some(component) = self.completed.get(i)
                && (component.is_some() != matches!(step.work, Work::Place { .. })
                    || component.is_some_and(|id| id == 0 || id >= crate::scene::AREA_OWNER_BASE - 1 || self.completed[..i].contains(component)))
            {
                bail!("invalid project receipt");
            }
            ticks += u64::from(step.cost.ticks);
            units += u64::from(step.cost.timber) + u64::from(step.cost.stone);
        }
        // Leave room for all outstanding receipts, even ten-digit component IDs.
        if serde_json::to_vec(self)?.len() + 11 * (p.steps.len() - self.completed.len()) > MAX_RECORD {
            bail!("oversized project");
        }
        if ticks > u64::from(MAX_TICKS) || units > u64::from(MAX_UNITS) || u64::from(p.timber) + u64::from(p.stone) > u64::from(MAX_UNITS) {
            bail!("project cost exceeds limit");
        }
        if !self.affords(Cost::default()) {
            bail!("insufficient project supplies");
        }
        if (0..2).any(|k| self.used[k] > self.brought[k]) || (!self.real && (self.brought, self.used, self.busy) != ([0; 2], [0; 2], 0)) {
            bail!("a project uses what was brought to it, and no more");
        }
        Ok(())
    }

    /// Whether what it builds is made of what was brought, with tools that are there (`real_tools`).
    pub fn is_real(&self) -> bool {
        self.real
    }

    /// Grams of timber and of stone brought and not yet used.
    pub fn in_store(&self) -> [u64; 2] {
        [0, 1].map(|k| self.brought[k] - self.used[k])
    }

    /// Grams of timber and of stone still to be brought for all that is left of it.
    pub fn wants(&self) -> [u64; 2] {
        let left = self.plan.steps[self.completed()..].iter().fold([0u64; 2], |n, s| [n[0] + u64::from(s.cost.timber), n[1] + u64::from(s.cost.stone)]);
        let store = self.in_store();
        [0, 1].map(|k| if self.real { (left[k] * UNIT_G[k]).saturating_sub(store[k]) } else { 0 })
    }

    /// The tick the work under way is done: nothing further is built for its owner before.
    pub fn busy_until(&self) -> u64 {
        self.busy
    }

    fn affords(&self, extra: Cost) -> bool {
        let spent = self.spent();
        let held = self.reserved();
        self.plan.timber >= spent.timber + held.timber + extra.timber
            && self.plan.stone >= spent.stone + held.stone + extra.stone
    }

    pub fn completed(&self) -> usize {
        self.completed.len()
    }

    pub fn components(&self) -> impl Iterator<Item = (&str, u32)> {
        self.plan.steps.iter().zip(&self.completed).filter_map(|(s, id)| id.map(|id| (s.name.as_str(), id)))
    }

    pub fn next_step(&self) -> Option<&Step> {
        self.plan.steps.get(self.completed())
    }

    /// The small-build trial accounts in design units. These can never
    /// be withdrawn as inventory. Physical spoil is the native stroke's.
    pub fn spent(&self) -> Cost {
        self.total(self.plan.steps[..self.completed()].iter())
    }

    pub fn reserved(&self) -> Cost {
        self.total(self.plan.steps[self.completed()..].iter().filter(|s| s.delegated))
    }

    fn total<'a>(&self, steps: impl Iterator<Item = &'a Step>) -> Cost {
        let mut total = Cost::default();
        if self.mode == WorldMode::World {
            for s in steps {
                total.ticks += s.cost.ticks;
                total.timber += s.cost.timber;
                total.stone += s.cost.stone;
            }
        }
        total
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Projects(BTreeMap<u32, Arc<Project>>);

impl Projects {
    pub fn get(&self, id: u32) -> Option<&Project> {
        self.0.get(&id).map(Arc::as_ref)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Project> {
        self.0.values().map(Arc::as_ref)
    }

    pub(crate) fn write(&self, text: &mut String) {
        for p in self.0.values() {
            text.push_str("project ");
            text.push_str(&serde_json::to_string(p).expect("finite project record"));
            text.push('\n');
        }
    }

    pub(crate) fn read(&mut self, json: &str) -> Result<()> {
        if json.len() > MAX_RECORD || self.0.len() >= MAX_PROJECTS {
            bail!("too many projects or oversized project");
        }
        let project: Project = serde_json::from_str(json)?;
        project.validate()?;
        if self.0.insert(project.plan.id, Arc::new(project)).is_some() {
            bail!("duplicate project");
        }
        Ok(())
    }

    pub(super) fn next_id(&self) -> u32 {
        self.0.values().flat_map(|p| p.components().map(|(_, id)| id)).max().unwrap_or(0) + 1
    }
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [0, 1, 2].map(|k| a[k] - b[k]);
    crate::math::dot3(d, d).sqrt()
}

/// Attached to the same history entry as the native edit or placement.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Change {
    Start(Arc<Project>),
    /// `found`: its result was there already, made by hand.
    Step {
        id: u32,
        index: usize,
        component: Option<u32>,
        found: bool,
        /// Grams of what was brought it used, and the ticks its work was and is done at.
        #[serde(default, skip_serializing_if = "is_none_of")]
        used: [u64; 2],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        busy: Option<(u64, u64)>,
    },
    /// Grams of timber and of stone brought.
    Supply { id: u32, brings: [u64; 2] },
    Revise { from: Arc<Plan>, to: Arc<Plan> },
    Cancel(Arc<Project>),
}

/// What of a step's result is not there, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct Missing {
    pub at: [f32; 3],
    /// To be ended with where.
    pub what: String,
}

impl std::fmt::Display for Missing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [x, y, z] = self.at;
        write!(f, "{} at ({x:.2}, {y:.2}, {z:.2})", self.what)
    }
}

/// The points `near` outside the nearest sides of `edit`'s shape, straight out from `p` within it.
fn ways_out(edit: &Edit, p: [f32; 3], near: f32) -> Vec<[f32; 3]> {
    let deep = -edit.distance(p);
    let along = |n: [f32; 3]| [0, 1, 2].map(|a| p[a] + n[a] * (deep + near));
    let axes = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
    // A ball's or a column's nearest side is along no axis.
    let e = 0.1 * near;
    let slope = [0, 1, 2].map(|a| {
        let step = |by: f32| edit.distance([0, 1, 2].map(|k| p[k] + if k == a { by } else { 0.0 }));
        step(e) - step(-e)
    });
    let long = crate::math::dot3(slope, slope).sqrt();
    let steepest = (long > e).then(|| slope.map(|c| c / long));
    axes.into_iter().chain(steepest).map(along).filter(|&q| edit.distance(q) > 0.5 * near).collect()
}

/// Points of `edit`'s shape at least `near` within it, a quarter of a metre apart or as finely as
/// `MAX_LOOKED` lets them be.
fn points_within(edit: &Edit, near: f32) -> Vec<[f32; 3]> {
    let half = edit.shape.half_extents();
    // A shape thinner than twice that is looked at along its middle.
    let reach = half.map(|h| (h - near).most(0.0));
    let mut step = 0.25f32.least(0.5 * half[0].least(half[1]).least(half[2]).most(1e-3)).most(1e-3);
    let count = |r: f32, step: f32| 2 * (r / step).ceil() as usize + 1;
    while reach.iter().map(|&r| count(r, step)).try_fold(1usize, |n, c| n.checked_mul(c)).is_none_or(|n| n > MAX_LOOKED) {
        step *= 1.26;
    }
    let [nx, ny, nz] = reach.map(|r| count(r, step));
    let along = |i: usize, n: usize, r: f32| if n == 1 { 0.0 } else { r * (2.0 * i as f32 / (n - 1) as f32 - 1.0) };
    let mut out = Vec::new();
    for i in 0..nx {
        for j in 0..ny {
            for k in 0..nz {
                let d = [along(i, nx, reach[0]), along(j, ny, reach[1]), along(k, nz, reach[2])];
                let p = [0, 1, 2].map(|a| edit.center[a] + d[a]);
                if edit.distance(p) <= -(near.least(half[0].least(half[1]).least(half[2]) * 0.5)) {
                    out.push(p);
                }
            }
        }
    }
    if out.is_empty() {
        out.push(edit.center);
    }
    out
}

impl World {
    pub fn project(&self, id: u32) -> Option<&Project> {
        self.projects.get(id)
    }

    /// Every project, in the order of their ids.
    pub fn projects(&self) -> impl Iterator<Item = &Project> {
        self.projects.iter()
    }

    /// An id no project has yet.
    pub fn next_project_id(&self) -> u32 {
        self.projects.iter().map(|p| p.plan.id).max().unwrap_or(0) + 1
    }

    /// What is at each of `points`, seen by someone `size` tall: the ground as it is carved and
    /// built up, and within whatever stands there.
    pub fn survey_points(&mut self, points: &[[f32; 3]], size: f32) -> Result<Vec<crate::Answer>> {
        let mut out = Vec::new();
        crate::chunk::sample(&mut self.region, points, size, &mut out)
            .and_then(|()| self.scene.survey_solids(points, &mut out, |owner, mesh| {
                self.runtime.local_scene_of(owner)?.meshes.get(mesh as usize)
            }))?;
        Ok(out)
    }

    /// Whether what `action` would make is there already, by `who`'s hand or, for the ground, by
    /// anyone's, near enough (`NEAR`): the component it is, for a placement. Where one of the
    /// strokes `after` it reaches, what that makes is as good: a hole dug and then filled is there
    /// when it is full. The ground is looked at without what stands on it. `Err`: what is not so.
    pub fn found(&mut self, who: &str, size: f32, action: &Action, module_sha256: Option<&str>, after: &[Edit]) -> Result<Option<u32>, Missing> {
        match action {
            Action::Sculpt { edit, target: SculptTarget::Terrain { .. }, .. } => self.found_ground(size, edit, after).map(|()| None),
            Action::Place { module, pos, yaw, rot, scale, opening, seed, params, .. } => {
                let near = NEAR * size;
                let missing = |what: String| Missing { at: *pos, what };
                let sha = module_sha256.ok_or_else(|| missing("no module is named for what stands".into()))?;
                let el = self.catalog.get_or_load(module).map_err(|e| missing(format!("{e:#}")))?;
                let name = &el.name;
                let params = el.definition.parameters(params).map_err(|e| missing(format!("{e:#}")))?;
                let turned = rot.unwrap_or_else(|| crate::compose::euler_quat(*yaw, 0.0, 0.0));
                let mine: Vec<u32> = self.placed.iter()
                    .filter(|p| p.clips.is_empty() && self.owner_of(p.id) == Some(who) && self.catalog.sha256_of(&p.module) == Some(sha))
                    .map(|p| p.id)
                    .collect();
                let there = mine.into_iter().find(|&id| {
                    let Some(p) = self.find(id) else { return false };
                    // Fitted to an opening, it is the one there wherever its sides were measured, a
                    // third of a metre in or out for a person.
                    if opening.is_some() {
                        let node = crate::graph::Node::Element(id);
                        return apart(p.pos, *pos) <= 3.0 * near && self.graph.out_of(&node).any(|r| r.kind == crate::graph::Kind::Fills);
                    }
                    // Ordinary placements pin both inputs. A fitted piece above is
                    // identified by the opening it fills, measured by its builder.
                    if p.params != params || seed.is_some_and(|s| p.seed != s) {
                        return false;
                    }
                    let tf = p.transform();
                    let dot = (0..4).map(|k| tf.rot[k] * turned[k]).sum::<f32>().abs();
                    // Within ten degrees of its turn.
                    apart(p.pos, *pos) <= near && (p.scale / scale - 1.0).abs() <= 0.02 && dot >= 0.99619
                });
                match (there, opening) {
                    (None, Some(_)) => Err(missing(format!("no {name} of yours fills the opening"))),
                    (None, None) => Err(missing(format!("no {name} of yours stands"))),
                    (Some(id), _) if !self.stands(id) => Err(missing(format!("nothing holds the {name} up"))),
                    (Some(id), _) => Ok(Some(id)),
                }
            }
            _ => Err(Missing { at: [0.0; 3], what: "only a stroke on the ground or a placement is found done, not what is asked".into() }),
        }
    }

    /// The ground at `points`, about `edit`, by someone `size` tall: without what is carved there,
    /// which is in the field the ground is asked of and is not ground.
    fn ground_about(&mut self, edit: &Edit, size: f32, points: &[[f32; 3]]) -> Result<Vec<crate::Answer>, Missing> {
        let (lo, hi) = edit.influence_bounds();
        let carved: Vec<u32> = self.sdf_entries_near(lo, hi, None).iter().filter(|e| e.placed.is_promoted()).map(|e| e.placed.id).collect();
        let mut seen = Vec::new();
        self.without(&carved, |region, _| crate::chunk::sample(region, points, size, &mut seen)).map_err(|e| Missing { at: edit.center, what: format!("the ground cannot be asked ({e:#})") })?;
        Ok(seen)
    }

    /// Which of `points` within `edit` are seen: those within an open side of it, unless a stroke of
    /// `after` opened that.
    fn seen_of(&mut self, edit: &Edit, size: f32, points: &[[f32; 3]], after: &[Edit]) -> Result<Vec<usize>, Missing> {
        let near = NEAR * size;
        let (mut beyond, mut from) = (Vec::new(), Vec::new());
        for (i, &p) in points.iter().enumerate() {
            for q in ways_out(edit, p, near) {
                if !after.iter().any(|a| a.op == Op::Carve && a.distance(q) < near + a.blend) {
                    beyond.push(q);
                    from.push(i);
                }
            }
        }
        let open = self.ground_about(edit, size, &beyond)?;
        let mut shows: Vec<usize> = from.iter().zip(&open).filter(|(_, s)| s.distance > 0.0).map(|(&i, _)| i).collect();
        shows.dedup();
        Ok(shows)
    }

    /// `found`, of a stroke on the ground. What is dug must be open. What is put down must be solid, and
    /// of what was put down where that shows.
    fn found_ground(&mut self, size: f32, edit: &Edit, after: &[Edit]) -> Result<(), Missing> {
        // Looked at as near its sides as it takes to see what the strokes after it leave of it, if they
        // leave any: a flue's walls are thinner than a doorstep may be out of line.
        let near = NEAR * size;
        let reached = |p: [f32; 3], by: f32| after.iter().any(|a| a.distance(p) < by + a.blend);
        let looks = [1.0, 0.5, 0.25, 0.125].map(|k| k * near);
        let near = looks.into_iter().find(|&by| points_within(edit, by).iter().any(|&p| !reached(p, by))).unwrap_or(near);
        let points = points_within(edit, near);
        let seen = self.ground_about(edit, size, &points)?;
        // Well within what was to be dug, on a surface is not open; unless a later stroke put that there.
        let level = (LEVEL * size).most(5e-4);
        let made = |p: [f32; 3], s: &crate::Answer| match edit.op {
            Op::Carve => s.distance > if -edit.distance(p) > 2.0 * level { level } else { 0.0 },
            Op::Add => s.distance < 0.0 && Some(s.material) == edit.material,
        };
        let later = |p: [f32; 3], s: &crate::Answer| after.iter().any(|a| a.distance(p) < near + a.blend && match a.op {
            Op::Carve => s.distance > 0.0,
            Op::Add => s.distance < level && (s.distance >= 0.0 || Some(s.material) == a.material),
        });
        let wrong: Vec<usize> = (0..points.len()).filter(|&i| !made(points[i], &seen[i]) && !later(points[i], &seen[i])).collect();
        let Some(&first) = wrong.first() else {
            // Two cuts that meet level leave a skin between them: it is dug when that is gone.
            return match if edit.op == Op::Carve { self.skin_within(size, edit, &points, &seen, after)? } else { None } {
                Some(at) => Err(Missing { at, what: "there is still a skin of what was dug".into() }),
                None => Ok(()),
            };
        };
        let of = edit.material.map_or("what was asked for", |m| m.name());
        let missing = |i: usize| Missing {
            at: points[i],
            what: match edit.op {
                Op::Carve => format!("there is still {}", seen[i].material.name()),
                Op::Add if seen[i].distance >= 0.0 => format!("there is nothing instead of {of}"),
                Op::Add => format!("there is {} instead of {of}", seen[i].material.name()),
            },
        };
        if edit.op == Op::Carve {
            return Err(missing(first));
        }
        if let Some(&i) = wrong.iter().find(|&&i| seen[i].distance >= 0.0) {
            return Err(missing(i));
        }
        let shows = self.seen_of(edit, size, &points, after)?;
        let other: Vec<usize> = shows.iter().copied().filter(|i| wrong.contains(i)).collect();
        if other.len() as f32 > OTHER * shows.len() as f32 {
            return Err(missing(other[0]));
        }
        if wrong.len() == points.len() { Err(missing(first)) } else { Ok(()) }
    }

    /// Before `edit` is put down, whether it will show. Where the ground is solid already, and no less
    /// deep in it than in the stroke, a stroke leaves it as it was. Level with it, the rounding of the
    /// place would decide which of the two is seen, so that is not told apart from under it.
    pub(crate) fn will_show(&mut self, size: f32, edit: &Edit) -> Result<(), Missing> {
        let near = NEAR * size;
        let points = points_within(edit, near);
        let now = self.ground_about(edit, size, &points)?;
        let hides = |i: usize| now[i].distance < edit.distance(points[i]) + 0.1 * near && Some(now[i].material) != edit.material;
        let shows = self.seen_of(edit, size, &points, &[])?;
        let hidden: Vec<usize> = shows.iter().copied().filter(|&i| hides(i)).collect();
        let at = match hidden.first() {
            Some(&i) if hidden.len() as f32 > OTHER * shows.len() as f32 => i,
            _ if (0..points.len()).all(hides) => 0,
            _ => return Ok(()),
        };
        let of = edit.material.map_or("what is put", |m| m.name());
        Err(Missing { at: points[at], what: format!("{of} put into solid {} is not seen, and nothing digs that out first", now[at].material.name()) })
    }

    /// Where something too thin to be drawn is left within `edit`, all of `points` in it being open, as
    /// they were `seen`: nearer to one of them than the sides of what was dug are, and open again behind.
    fn skin_within(&mut self, size: f32, edit: &Edit, points: &[[f32; 3]], seen: &[crate::Answer], after: &[Edit]) -> Result<Option<[f32; 3]>, Missing> {
        let (thin, level) = (THIN * size, (LEVEL * size).most(5e-4));
        let near: Vec<([f32; 3], f32)> = points.iter().zip(seen).filter(|(p, s)| s.distance > 0.0 && s.distance < -edit.distance(**p) - level).map(|(p, s)| (*p, s.distance)).collect();
        // Which way it lies is told by how the ground comes nearer.
        let step = |d: f32| level.least(0.5 * d);
        let moved = |p: [f32; 3], a: usize, by: f32| [0, 1, 2].map(|k| p[k] + if k == a { by } else { 0.0 });
        let about: Vec<[f32; 3]> = near.iter().flat_map(|&(p, d)| [0, 1, 2].into_iter().flat_map(move |a| [moved(p, a, step(d)), moved(p, a, -step(d))])).collect();
        let about = self.ground_about(edit, size, &about)?;
        let along = |p: [f32; 3], n: [f32; 3], by: f32| [0, 1, 2].map(|a| p[a] - n[a] * by);
        let mut to: Vec<([f32; 3], [f32; 3])> = near.iter().zip(about.as_chunks::<6>().0).filter_map(|(&(p, d), s)| {
            let slope = [0, 1, 2].map(|a| s[2 * a].distance - s[2 * a + 1].distance);
            let long = crate::math::dot3(slope, slope).sqrt();
            let n = slope.map(|c| c / long);
            (long > step(d)).then(|| (along(p, n, d), n))
        }).collect();
        // Where two cuts overlap, the ground says it is nearer than it is: it is gone to, and is there or not.
        let there = self.ground_about(edit, size, &to.iter().map(|t| t.0).collect::<Vec<_>>())?;
        to.iter_mut().zip(&there).for_each(|((p, n), s)| *p = along(*p, *n, s.distance));
        to.retain(|(p, _)| edit.distance(*p) < -level && !after.iter().any(|a| a.distance(*p) < -level));
        let asked: Vec<[f32; 3]> = to.iter().flat_map(|&(p, n)| [p, along(p, n, thin)]).collect();
        let seen = self.ground_about(edit, size, &asked)?;
        Ok(to.iter().zip(seen.as_chunks::<2>().0).find(|(_, s)| s[0].distance < 0.3 * level && s[1].distance > 0.0).map(|((p, _), _)| *p))
    }

    /// Before `edit` is dug, where it would leave a skin: on a flat side of it that stops level with the
    /// ground's own surface, or so little short of it that what is left is too thin to be drawn, with
    /// the open beyond. It is told from the lip a cut leaves on a slope by its being as wide as it is
    /// high. Not where a stroke of `after` reaches.
    pub(crate) fn skin_left(&mut self, size: f32, edit: &Edit, after: &[Edit]) -> Result<Option<[f32; 3]>, Missing> {
        let (thin, level) = (THIN * size, (LEVEL * size).most(5e-4));
        let half = edit.shape.half_extents();
        let sides: &[usize] = match edit.shape {
            Shape::Box { .. } => &[0, 1, 2],
            Shape::Cylinder { .. } => &[1],
            Shape::Sphere { .. } => &[],
        };
        // An eighth of the builder's height apart, one in the middle, and three at least across a
        // narrow side.
        let count = |a: usize| ((2.0 * half[a] / (0.12 * size)).ceil() as usize).clamp(3, 17) | 1;
        for (&a, out) in sides.iter().flat_map(|a| [(a, -1.0f32), (a, 1.0)]) {
            let (u, v) = ((a + 1) % 3, (a + 2) % 3);
            let (across, up) = (count(u), count(v));
            let along = |i: usize, n: usize| (2 * i + 1) as f32 / n as f32 - 1.0;
            let mut on = Vec::new();
            for i in 0..across * up {
                let mut p = edit.center;
                p[u] += along(i % across, across) * half[u];
                p[v] += along(i / across, up) * half[v];
                p[a] += out * half[a];
                // Its edges may be rounded off there.
                if edit.distance(p) < level && !after.iter().any(|e| e.distance(p) < -level) {
                    on.push((i, p));
                }
            }
            let asked: Vec<[f32; 3]> = on.iter().flat_map(|&(_, p)| [-thin, 0.0, thin].map(|by| {
                let mut q = p;
                q[a] += out * by;
                q
            })).collect();
            let seen = self.ground_about(edit, size, &asked)?;
            let skin: BTreeMap<usize, [f32; 3]> = on.into_iter().zip(seen.as_chunks::<3>().0)
                .filter(|(_, s)| s[0].distance < 0.0 && s[1].distance < level && s[2].distance > 0.0)
                .map(|(on, _)| on)
                .collect();
            let patch = |i: usize| i % across + 1 < across && [i + 1, i + across, i + across + 1].iter().all(|k| skin.contains_key(k));
            if skin.keys().any(|&i| patch(i)) {
                let mean = [0, 1, 2].map(|k| skin.values().map(|p| p[k]).sum::<f32>() / skin.len() as f32);
                return Ok(skin.into_values().reduce(|best, p| if apart(p, mean) < apart(best, mean) { p } else { best }));
            }
        }
        Ok(None)
    }

    /// Resolve a live assembly slot through the world. The graph remains
    /// authoritative for connections even after a component moves or is cut.
    pub fn project_member(&self, id: u32, step: &str) -> Option<u32> {
        let (_, member) = self.project(id)?.components().find(|(name, _)| *name == step)?;
        self.find(member).map(|p| p.id)
    }

    /// Recheck every survey up to and including this step, both before
    /// dispatch and on the result, while the whole action can still be refused.
    pub(super) fn check_surveys(&mut self, id: u32, index: usize) -> Result<(), String> {
        let p = self.project(id).ok_or("unknown project")?.plan.clone();
        for step in &p.steps[..=index] {
            let Work::Survey { probes } = &step.work else { continue };
            let points: Vec<_> = probes.iter().map(|q| {
                [0, 1, 2].map(|i| (i64::from(p.origin[i]) + i64::from(q.offset[i])) as f32 / 1000.0)
            }).collect();
            let out = self.survey_points(&points, p.size_mm as f32 / 1000.0).map_err(|e| format!("cannot verify {}: {e}", step.name))?;
            if out.len() != probes.len() || !out.iter().zip(probes).all(|(s, q)| match q.material {
                Some(m) => s.material == m && s.distance < 0.0,
                None => s.distance > 0.0,
            }) {
                return Err(format!("changed {}", step.name));
            }
        }
        Ok(())
    }

    pub(super) fn prepare_project(&mut self, actor: &Actor<'_>, request: &Action) -> Result<Option<Change>, Refused> {
        let deny = |why: &str| Refused::Denied(why.into());
        let same_size = |plan: &Plan| actor.body.size == plan.size_mm as f32 / 1000.0;
        match request {
            Action::StartProject { plan } => {
                if let Some(old) = self.project(plan.id) {
                    return Err(if old.owner == actor.id && old.plan == *plan {
                        Refused::Unchanged("project already started".into())
                    } else {
                        deny("project id in use")
                    });
                }
                if self.projects.0.len() >= MAX_PROJECTS || !same_size(plan) {
                    return Err(deny("project limit or wrong builder size"));
                }
                let p = Project { owner: actor.id.into(), mode: self.mode, plan: plan.clone(), completed: vec![], real: self.mode == WorldMode::World && self.rules.real_tools.unwrap_or(0) > 0, brought: [0; 2], used: [0; 2], busy: 0 };
                p.validate().map_err(|e| Refused::Denied(e.to_string()))?;
                Ok(Some(Change::Start(Arc::new(p))))
            }
            Action::ReviseProject { plan } => {
                let p = self.projects.0.get(&plan.id).cloned().ok_or_else(|| deny("unknown project"))?;
                if p.owner != actor.id {
                    return Err(deny("only the project owner can change it"));
                }
                if p.plan == *plan {
                    return Err(Refused::Unchanged("the project is that already".into()));
                }
                let done = p.completed();
                let same = (&p.plan.blueprint, p.plan.origin, p.plan.turn, p.plan.size_mm) == (&plan.blueprint, plan.origin, plan.turn, plan.size_mm);
                if !same || plan.steps.len() < done || plan.steps[..done] != p.plan.steps[..done] {
                    return Err(deny("only what is not done yet can be changed"));
                }
                if !same_size(plan) {
                    return Err(deny("project mode or builder size changed"));
                }
                Project { plan: plan.clone(), ..(*p).clone() }.validate().map_err(|e| Refused::Denied(e.to_string()))?;
                Ok(Some(Change::Revise { from: p.plan.clone(), to: plan.clone() }))
            }
            Action::CancelProject { project } => {
                let p = self.projects.0.get(project).cloned().ok_or_else(|| deny("unknown project"))?;
                if p.owner != actor.id {
                    return Err(deny("only the project owner can give it up"));
                }
                Ok(Some(Change::Cancel(p)))
            }
            Action::BuildStep { project, step, delegated, found } => {
                let p = self.projects.0.get(project).cloned().ok_or_else(|| deny("unknown project"))?;
                if p.owner != actor.id {
                    return Err(deny("only the project owner can build"));
                }
                let index = p.plan.steps.iter().position(|s| s.name == *step).ok_or_else(|| deny("unknown step"))?;
                if index < p.completed() {
                    return Err(Refused::Unchanged("step already completed".into()));
                }
                if index != p.completed() {
                    return Err(deny("prerequisite"));
                }
                let s = &p.plan.steps[index];
                if *delegated && !s.delegated {
                    return Err(deny("outside approval"));
                }
                if self.mode != p.mode || !same_size(&p.plan) {
                    return Err(deny("project mode or builder size changed"));
                }
                // Physical work always takes at least one tick. A zero estimate
                // only authorizes a receipt for work already present.
                if !found && s.work.action().is_some() && s.cost.ticks == 0 {
                    return Err(deny("work counted as already present must be found or estimated again"));
                }
                // Delegated costs are already held, even when completed by hand.
                if p.mode == WorldMode::World && !s.delegated && !p.affords(s.cost) {
                    return Err(deny("insufficient unreserved project supplies"));
                }
                if let (Some(module_sha256), Some(Action::Place { module, .. })) = (s.work.module_sha256(), s.work.action()) {
                    let element = self.catalog.get_or_load(module).map_err(|e| Refused::Denied(e.to_string()))?;
                    if element.sha256 != module_sha256 {
                        return Err(deny("project module changed"));
                    }
                }
                self.check_surveys(*project, index).map_err(Refused::Denied)?;
                let component = if *found { self.found_step(&p, index).map_err(Refused::Denied)? } else { None };
                let (mut used, mut busy) = ([0; 2], None);
                if p.real && !found {
                    if self.clock < p.busy {
                        return Err(Refused::Denied(format!("the step before it is still being worked on: {:.0} s more", (p.busy - self.clock) as f32 / super::TICK_HZ)));
                    }
                    used = [u64::from(s.cost.timber) * UNIT_G[0], u64::from(s.cost.stone) * UNIT_G[1]];
                    let store = p.in_store();
                    for (k, what) in ["timber", "stone"].into_iter().enumerate() {
                        if used[k] > store[k] {
                            return Err(Refused::Denied(format!("{step} takes {} kg of {what}, and {} kg are there: bring {} kg more", used[k] / 1000, store[k] / 1000, (used[k] - store[k]).div_ceil(1000))));
                        }
                    }
                    let ticks = match s.work.action() {
                        Some(Action::Sculpt { edit, tool, .. }) if edit.op == Op::Carve => self.digging(actor.id, edit, *tool).map_err(Refused::Denied)?.ticks,
                        _ => u64::from(s.cost.ticks),
                    };
                    busy = Some((p.busy, self.clock + ticks));
                }
                Ok(Some(Change::Step { id: *project, index, component, found: *found, used, busy }))
            }
            Action::Supply { project, what } => {
                let p = self.projects.0.get(project).cloned().ok_or_else(|| deny("unknown project"))?;
                if !p.real {
                    return Err(deny("what this project builds is not made of what is brought"));
                }
                let brings = self.worth(actor, what).map_err(Refused::Denied)?;
                Ok(Some(Change::Supply { id: *project, brings }))
            }
            _ => Ok(None),
        }
    }

    /// On a copy: everything may be built of nothing, as in a world without real tools.
    pub(crate) fn reckon_freely(&mut self) {
        self.rules.real_tools = None;
        for p in self.projects.0.values_mut() {
            let p = Arc::make_mut(p);
            (p.real, p.brought, p.used, p.busy) = (false, [0; 2], [0; 2], 0);
        }
    }

    /// How `who` would dig `edit` away as planned for `tool`: with the quickest tool in their hands or machine of theirs that
    /// digs what is there, is by it, has the strokes left in it and the fuel for them. A stroke takes a ball out of the ground;
    /// so many as the whole of it holds.
    pub fn digging(&self, who: &str, edit: &Edit, tool: Tool) -> Result<Digging, String> {
        let (lo, hi) = edit.influence_bounds();
        let volume = edit.shape.volume_m3();
        let size = self.players.get(who).map_or(crate::math::PERSON_HEIGHT, |b| b.size);
        let mut out: Option<Digging> = None;
        let mut why = "digging here takes a tool in your hand, or a machine beside it".to_string();
        let mut candidates: Vec<(u32, Option<(u32, u16)>)> = Vec::new();
        for (_, grip, root) in self.in_hands(who) {
            for id in self.assembly_of(root) {
                candidates.push((id, Some((root, grip))));
            }
        }
        for &id in self.runtime.worked() {
            if self.owner_of(id) == Some(who) && !self.is_held(id) {
                candidates.push((id, None));
            }
        }
        for (id, grip) in candidates {
            let (Some(w), Some(at), Some(pl)) = (self.workings_of(id), self.place_of(id), self.find(id)) else { continue };
            for s in w.strokes.iter().filter(|s| {
                matches!(s.deed, crate::workings::Deed::Dig | crate::workings::Deed::Hew)
                    && (grip.is_some() == s.control.is_none())
            }) {
                // What breaks stone digs earth as well (`Tool::can_carve`), and not the other way round.
                if s.deed.tool() != tool && !(tool == Tool::Shovel && s.deed == crate::workings::Deed::Hew) {
                    why = format!("there is stone there, and {} digs earth: it takes a pick, or a machine that hews", self.element_name(id));
                    continue;
                }
                let most = if s.control.is_some() {
                    crate::workings::Workings::MOST_WORKED_RADIUS
                } else {
                    crate::workings::Workings::MOST_RADIUS * size / crate::math::PERSON_HEIGHT
                };
                let r = (s.radius * pl.scale).least(most);
                let strokes = (volume / (4.18879 * r * r * r)).ceil().most(1.0) as u32;
                let away = (0..3).map(|a| (lo[a] - at.pos[a]).most(at.pos[a] - hi[a]).most(0.0)).fold(0.0f32, f32::most);
                let name = self.element_name(id);
                if away > MACHINE_BY {
                    why = format!("{name} is {away:.0} m from what is to be dug: bring it within {MACHINE_BY:.0} m");
                    continue;
                }
                let made = self.thing(id).worn.get(&s.part).copied().unwrap_or(0);
                if s.lasts > 0 && strokes > s.lasts.saturating_sub(made) {
                    why = format!("it takes {strokes} strokes with {name}, and it has {} left in it", s.lasts.saturating_sub(made));
                    continue;
                }
                if let Some((root, g_id)) = grip
                    && let Some(g) = self.workings_of(root).and_then(|w| w.grip(g_id))
                    && g.lasts > 0
                {
                    let grip_made = self.thing(root).worn.get(&g_id).copied().unwrap_or(0);
                    let grip_left = g.lasts.saturating_sub(grip_made);
                    if strokes > grip_left {
                        why = format!("it takes {strokes} strokes with {}, and its {} has {grip_left} left in it", self.element_name(root), g.name);
                        continue;
                    }
                }
                let joules = u64::from(strokes) * s.spends as u64;
                if s.spends > 0.0 && self.tank_left(id).unwrap_or(0) < joules {
                    why = format!("it takes {:.1} MJ with {name}, and its tank holds {:.1}", joules as f32 * 1e-6, self.tank_left(id).unwrap_or(0) as f32 * 1e-6);
                    continue;
                }
                let d = Digging { with: id, stroke: s.id, grip, strokes, ticks: u64::from(strokes) * u64::from(s.every), joules };
                if out.is_none_or(|o| d.ticks < o.ticks) {
                    out = Some(d);
                }
            }
        }
        out.ok_or(why)
    }

    /// Wears and fuels what dug a step of a project, as its strokes would have.
    pub(super) fn pay_digging(&mut self, d: Digging) {
        let mut worn = Vec::new();
        if let Some(p) = self.workings_of(d.with).and_then(|w| w.stroke(d.stroke)).map(|s| s.part).filter(|p| *p != 0) {
            worn.push((d.with, p, d.strokes));
        }
        if let Some((root, g)) = d.grip
            && self.workings_of(root).and_then(|w| w.grip(g)).is_some_and(|g| g.lasts > 0)
        {
            worn.push((root, g, d.strokes));
        }
        let change = super::WorldAction::Worked { worn, spent: (d.joules > 0).then_some((d.with, d.joules)), filled: None };
        self.redo_worked(&change);
        self.history.push(change);
    }

    /// What `what` brings, in grams of timber and of stone, or why it brings nothing.
    fn worth(&mut self, actor: &Actor<'_>, what: &Supplied) -> Result<[u64; 2], String> {
        use crate::Material;
        let grams = |timber: f32, stone: f32| [(timber * 1000.0) as u64, (stone * 1000.0) as u64];
        let out = match *what {
            Supplied::Pack { material, kg } => {
                if !(kg.is_finite() && kg > 0.0) {
                    return Err("how much?".into());
                }
                self.inventory(actor.id).take(material, kg)?;
                match material {
                    Material::Wood => grams(kg, 0.0),
                    Material::Stone => grams(0.0, kg),
                    m => return Err(format!("nothing is built of {}", m.name())),
                }
            }
            Supplied::Thing { id } => {
                let name = self.element_name(id);
                if self.owner_of(id) != Some(actor.id) {
                    return Err(format!("{name} is not yours to take apart"));
                }
                if self.life(id).is_some_and(|r| r.ended.is_none()) {
                    return Err(format!("{name} lives: fell it first"));
                }
                if let Some(p) = self.projects.iter().find(|p| p.components().any(|(_, c)| c == id)) {
                    return Err(format!("{name} is part of what {} builds", p.owner));
                }
                let scale = self.find(id).ok_or_else(|| format!("no element #{id} here"))?.scale;
                let feet = actor.body.feet.map(|c| c as f32);
                let far = self.world_box(id).is_some_and(|(lo, hi)| (0..3).any(|a| feet[a] < lo[a] - actor.body.reach_distance() || feet[a] > hi[a] + actor.body.reach_distance()));
                if far {
                    return Err(format!("{name} is out of reach"));
                }
                let made = self.runtime.local_scene_of(id).map(|s| crate::cut::mass_by_material(s, scale)).unwrap_or_default();
                let all: f32 = made.iter().map(|m| m.1).sum();
                // Carved and burnt, it is so much less.
                let left = (self.weight_of(id) / all.most(1e-9)).least(1.0);
                let of = |m: Material| made.iter().find(|x| x.0 == m).map_or(0.0, |x| x.1 * left);
                grams(of(Material::Wood), of(Material::Stone))
            }
        };
        if out == [0, 0] {
            return Err("there is no timber and no stone in it".into());
        }
        Ok(out)
    }

    /// What the step `index` of `p` would make, found there, made by hand: the component it is.
    fn found_step(&mut self, p: &Project, index: usize) -> Result<Option<u32>, String> {
        let work = &p.plan.steps[index].work;
        let Some(action) = work.action() else { return Err("a survey is made, not found".into()) };
        let after: Vec<Edit> = p.plan.steps[index + 1..].iter().filter_map(|s| s.work.stroke().copied()).collect();
        let component = self.found(&p.owner, p.plan.size_mm as f32 / 1000.0, action, work.module_sha256(), &after).map_err(|m| m.to_string())?;
        if component.is_some() && p.completed[..index].contains(&component) {
            return Err("that is another step's already".into());
        }
        Ok(component)
    }

    /// What is asked of the world for the step `step` of the project `id`, if it is to be done now.
    pub(crate) fn planned(&self, id: u32, step: &str) -> Option<Action> {
        self.project(id)?.plan.steps.iter().find(|s| s.name == step)?.work.action().cloned()
    }

    /// The project and its recorded operations belong to the same builder
    /// scale on redo as on first execution, including the initial reservation.
    pub(super) fn check_project_redo(&mut self, change: &Change, size: f32) -> Result<(), String> {
        if !self.project_matches(change, true) {
            return Err("project has changed".into());
        }
        let plan = match change {
            Change::Start(p) | Change::Cancel(p) => &p.plan,
            Change::Revise { to, .. } => to,
            Change::Step { id, .. } => &self.project(*id).ok_or("unknown project")?.plan,
            Change::Supply { .. } => return Ok(()),
        };
        if size != plan.size_mm as f32 / 1000.0 && !matches!(change, Change::Cancel(_)) {
            return Err("project mode or builder size changed".into());
        }
        if let Change::Step { id, index, component, found, .. } = change {
            self.check_surveys(*id, *index)?;
            // What was made by hand is looked at again: undone by itself, it may be gone.
            if *found {
                let p = self.projects.0.get(id).cloned().ok_or("unknown project")?;
                if self.found_step(&p, *index)? != *component {
                    return Err("what was built by hand is not there any more".into());
                }
            }
        }
        Ok(())
    }

    pub(super) fn project_matches(&self, change: &Change, forward: bool) -> bool {
        match change {
            Change::Start(p) if forward => self.mode == p.mode && self.project(p.plan.id).is_none() && self.projects.0.len() < MAX_PROJECTS,
            Change::Start(p) => self.project(p.plan.id) == Some(p),
            Change::Revise { from, to } => {
                let has = if forward { from } else { to };
                self.project(has.id).is_some_and(|p| p.plan == *has)
            }
            Change::Cancel(p) if forward => self.project(p.plan.id) == Some(p),
            Change::Cancel(p) => self.project(p.plan.id).is_none() && self.projects.0.len() < MAX_PROJECTS,
            Change::Step { id, index, used, .. } => self.project(*id).is_some_and(|p| {
                (!forward || self.mode == p.mode) && p.completed() == index + usize::from(!forward)
                    && (0..2).all(|k| if forward { p.in_store()[k] >= used[k] } else { p.used[k] >= used[k] })
            }),
            // Taken back, only what nothing was made of yet.
            Change::Supply { id, brings } => self.project(*id).is_some_and(|p| forward || (0..2).all(|k| p.in_store()[k] >= brings[k])),
        }
    }

    pub(super) fn change_project(&mut self, change: &Change, forward: bool) {
        debug_assert!(self.project_matches(change, forward));
        match change {
            Change::Start(p) if forward => { self.projects.0.insert(p.plan.id, p.clone()); }
            Change::Start(p) => { self.projects.0.remove(&p.plan.id); }
            Change::Cancel(p) if forward => { self.projects.0.remove(&p.plan.id); }
            Change::Cancel(p) => { self.projects.0.insert(p.plan.id, p.clone()); }
            Change::Revise { from, to } => {
                let plan = if forward { to } else { from };
                Arc::make_mut(self.projects.0.get_mut(&plan.id).expect("checked project")).plan = plan.clone();
            }
            Change::Step { id, component, used, busy, .. } => {
                let p = Arc::make_mut(self.projects.0.get_mut(id).expect("checked project"));
                if forward {
                    p.completed.push(*component);
                } else {
                    p.completed.pop();
                }
                for (total, by) in p.used.iter_mut().zip(used) {
                    *total = if forward { *total + by } else { *total - by };
                }
                if let Some((was, is)) = busy {
                    p.busy = if forward { *is } else { *was };
                }
            }
            Change::Supply { id, brings } => {
                let p = Arc::make_mut(self.projects.0.get_mut(id).expect("checked project"));
                for (total, by) in p.brought.iter_mut().zip(brings) {
                    *total = if forward { *total + by } else { *total - by };
                }
            }
        }
        self.dirty = true;
    }
}
