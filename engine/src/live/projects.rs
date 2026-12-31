//! Construction projects. The approved plan pins resolved native operations.
//! A prefix of receipts is the sole source of progress, expenditure and holds.
//! Placements keep their normal graph nodes, ownership and physical behaviour.
//!
//! A step is done by its own operation, whoever asks for it, or is found done:
//! what its owner made by hand, however they went about it, is looked at and earns
//! the receipt if it is what the step would have made, or what the strokes after it
//! leave of that (`World::found`). Of the steps still to do, the owner may change
//! the operations, the costs and who does them (`Action::ReviseProject`), or give
//! all of them up (`Action::CancelProject`). What was done stays as it is either way, until its
//! owner has it taken down again (`Action::TakeDown`, `taken`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wasmtime::{Result, bail};

use super::action::Refused;
use super::{Action, Actor, SculptTarget, World};
use crate::edit::{Edit, Op, Shape};
use crate::laws::length;
use crate::math::Exact;
use crate::physics::WorldMode;
use crate::{SIZES, Size};

const MAX_PROJECTS: usize = 64;
pub const MAX_STEPS: usize = 64;
const MAX_PROBES: usize = 64;
const MAX_RECORD: usize = 64 * 1024;
/// The most labour (ticks) and supplies (timber and stone together) one plan may ask for.
pub const MAX_TICKS: u32 = 36_000;
pub const MAX_UNITS: u32 = 256;
/// What a unit of timber and one of stone are (kg).
pub const TIMBER_KG: f32 = 75.0;
pub const STONE_KG: f32 = 500.0;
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
    /// `module_sha256`: of what is taken away, if anything stood there (`NO_ONE`, if not).
    Take { action: Box<Action>, module_sha256: Option<String> },
}

/// The id no element has: what a step takes away where nothing stood.
pub const NO_ONE: u32 = 0;

impl Work {
    pub fn resolved(action: &Action, module_sha256: Option<&str>) -> Result<Self> {
        let work = match module_sha256 {
            of if matches!(action, Action::Remove { .. }) => Self::Take { action: Box::new(action.clone()), module_sha256: of.map(String::from) },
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
            Self::Take { action, module_sha256 } => match (&**action, module_sha256) {
                (Action::Remove { id }, Some(hash)) => *id != NO_ONE && valid_hash(hash),
                (Action::Remove { id }, None) => *id == NO_ONE,
                _ => false,
            },
        }
    }

    /// What it asks of the world. `None`: it only looks.
    pub fn action(&self) -> Option<&Action> {
        match self {
            Self::Survey { .. } => None,
            Self::Stroke { action } | Self::Place { action, .. } | Self::Take { action, .. } => Some(action),
        }
    }

    pub(crate) fn action_mut(&mut self) -> Option<&mut Action> {
        match self {
            Self::Survey { .. } => None,
            Self::Stroke { action } | Self::Place { action, .. } | Self::Take { action, .. } => Some(action),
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
            Self::Take { module_sha256, .. } => module_sha256.as_deref(),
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

/// Why a project is not begun whose number another has: two who began one at once.
pub const ID_IN_USE: &str = "project id in use";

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
    /// The work done by hand already on the step whose turn it is (ticks; `Action::Use`).
    #[serde(default, skip_serializing_if = "none_done")]
    laboured: u32,
}

fn none_done(v: &u32) -> bool {
    *v == 0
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
                work @ (Work::Stroke { .. } | Work::Place { .. } | Work::Take { .. }) if work.valid() => {}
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
        Ok(())
    }

    fn affords(&self, extra: Cost) -> bool {
        let spent = self.spent();
        let held = self.reserved();
        self.plan.timber >= spent.timber + held.timber + extra.timber
            && self.plan.stone >= spent.stone + held.stone + extra.stone
    }

    /// How many units of timber and of stone more than it has free `extra` takes.
    fn short_of(&self, extra: Cost) -> [u32; 2] {
        let (spent, held) = (self.spent(), self.reserved());
        [(spent.timber + held.timber + extra.timber).saturating_sub(self.plan.timber), (spent.stone + held.stone + extra.stone).saturating_sub(self.plan.stone)]
    }

    fn lacks(&self, step: &Step) -> String {
        let [timber, stone] = self.short_of(step.cost);
        let what: Vec<String> = [(timber, "timber"), (stone, "stone")].into_iter().filter(|(n, _)| *n > 0).map(|(n, of)| format!("{n} units of {of}")).collect();
        format!("insufficient unreserved project supplies: {} lacks {}", step.name, what.join(" and "))
    }

    pub fn laboured(&self) -> u32 {
        self.laboured
    }

    pub fn completed(&self) -> usize {
        self.completed.len()
    }

    /// The names of its steps done from `from` on, a step or a design it builds, or all of them: what is
    /// taken down with them (`Action::TakeDown`). `Err`: there is no such step, or it is not done.
    pub fn steps_from(&self, from: Option<&str>) -> std::result::Result<Vec<String>, String> {
        let is = |step: &Step, name: &str| step.name.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'));
        let first = match from {
            None => 0,
            Some(name) => self.plan.steps.iter().position(|s| is(s, name)).ok_or_else(|| format!("it has no step {name:?}: {}", self.plan.steps.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")))?,
        };
        match self.plan.steps[..self.completed()].get(first..) {
            Some(done) if from.is_none() || !done.is_empty() => Ok(done.iter().map(|s| s.name.clone()).collect()),
            _ => Err(format!("{} is not done yet: there is nothing of it to take down", from.unwrap_or("it"))),
        }
    }

    /// What the step `index` set down, if it is done and set something down.
    pub fn component(&self, index: usize) -> Option<u32> {
        *self.completed.get(index)?
    }

    pub fn components(&self) -> impl Iterator<Item = (&str, u32)> {
        self.plan.steps.iter().zip(&self.completed).filter_map(|(s, id)| id.map(|id| (s.name.as_str(), id)))
    }

    pub fn next_step(&self) -> Option<&Step> {
        self.plan.steps.get(self.completed())
    }

    /// What is done has cost, in units of `TIMBER_KG` and `STONE_KG`. Where material is counted they
    /// came out of its owner's pack (`World::moves_supplies`). What it digs is the stroke's own, and
    /// theirs.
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

/// What becomes of a project of which something is taken down.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Then {
    /// It is to be done again: what was done after a step goes with it.
    #[default]
    Again,
    /// The project is over, and what else it built stays.
    Over,
    /// It goes on by another plan, for the same place: what is left of it comes first in that, as it was
    /// done and for what it cost, whatever its steps are called now.
    Into(Arc<Plan>),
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
        /// The work that had been done on it by hand.
        #[serde(default, skip_serializing_if = "none_done")]
        laboured: u32,
    },
    /// Work done by hand on the step whose turn it is, which is not done yet.
    Labour { id: u32, index: usize, ticks: u32 },
    Revise { from: Arc<Plan>, to: Arc<Plan> },
    Cancel(Arc<Project>),
    /// Steps of it taken down: it as it was, and as it is, if it goes on.
    TakeDown { from: Arc<Project>, to: Option<Arc<Project>> },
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
                // The outermost of them lie at just that depth: a hair is left for the rounding, which
                // would else drop a whole side of them.
                if edit.distance(p) <= -0.99 * near.least(half[0].least(half[1]).least(half[2]) * 0.5) {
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

/// Why one who is `size` tall now cannot go on with `plan`, if they cannot: each step was measured
/// at the size it was planned for, and is done at that.
fn wrong_size(plan: &Plan, size: f32) -> Option<String> {
    let for_size = plan.size_mm as f32 / 1000.0;
    let who = SIZES.iter().find(|(_, h)| *h == for_size).map_or("someone", |(s, _)| match s {
        Size::Tiny => "a tiny",
        Size::Person => "a person",
    });
    let change = if size < for_size { "grow" } else { "shrink" };
    (size != for_size).then(|| format!("this was planned for {who} {} tall: {change} to that size to go on", length(for_size)))
}

fn wrong_mode(of: WorldMode) -> String {
    format!("this was begun in {} mode, and can only go on in it", of.name())
}

impl Change {
    /// The timber and stone (units) it takes out of the pack of the project's owner, or, below
    /// nought, puts back; `down`: the steps it takes down. A project holds what its plan says less
    /// what is spent. What is given up goes back, and what stands stays paid for.
    fn takes(&self, down: &[String]) -> [i64; 2] {
        let of = |p: &Plan| [i64::from(p.timber), i64::from(p.stone)];
        let less = |a: [i64; 2], b: [i64; 2]| [a[0] - b[0], a[1] - b[1]];
        let units = |c: Cost| [i64::from(c.timber), i64::from(c.stone)];
        match self {
            Change::Start(p) => of(&p.plan),
            Change::Revise { from, to } => less(of(to), of(from)),
            Change::Cancel(p) => less(units(p.spent()), of(&p.plan)),
            Change::TakeDown { from, to: Some(to) } => less(of(&to.plan), of(&from.plan)),
            Change::TakeDown { from, to: None } => {
                let stays = from.plan.steps[..from.completed()].iter().filter(|s| !down.contains(&s.name));
                less(units(from.total(stays)), of(&from.plan))
            }
            Change::Step { .. } | Change::Labour { .. } => [0, 0],
        }
    }

    fn mode(&self) -> Option<WorldMode> {
        match self {
            Change::Start(p) | Change::Cancel(p) | Change::TakeDown { from: p, .. } => Some(p.mode),
            _ => None,
        }
    }
}

const SUPPLIES: [(crate::Material, f32, &str); 2] = [(crate::Material::Wood, TIMBER_KG, "timber"), (crate::Material::Stone, STONE_KG, "stone")];

impl World {
    /// The kilograms `change` moves from the pack of its owner into their project, or, below nought,
    /// back: nothing where material is not counted.
    fn moves_supplies(&self, change: &Change, down: &[String]) -> [(crate::Material, f32); 2] {
        let mode = change.mode().or_else(|| match change {
            Change::Revise { from, .. } => self.project(from.id).map(|p| p.mode),
            _ => None,
        });
        let counted = mode.is_some_and(|m| self.counts_material_in(m));
        let units = if counted { change.takes(down) } else { [0, 0] };
        [0, 1].map(|k| (SUPPLIES[k].0, units[k] as f32 * SUPPLIES[k].1))
    }

    /// Whether the pack of `who` holds what `change` takes out of it.
    fn can_supply(&self, who: &str, change: &Change, down: &[String]) -> Result<(), Refused> {
        let mut pack = self.inventory(who);
        self.moves_supplies(change, down).into_iter().filter(|(_, kg)| *kg > 0.0).try_for_each(|(m, kg)| pack.take(m, kg)).map_err(Refused::Denied)
    }

    /// `change` is being made: its supplies go out of the pack of `who`, or back into it.
    pub(super) fn move_supplies(&mut self, who: &str, change: &Change, down: &[String]) {
        for (m, kg) in self.moves_supplies(change, down) {
            self.record_inventory(who, m, -kg);
        }
    }

    /// The plan of the project `id` with what its next step still lacks put to it, if material is
    /// counted and the pack of its owner has that. `None`: it lacks nothing. `Err`: what is missing.
    pub fn supplied(&self, id: u32) -> Result<Option<Plan>, String> {
        let p = self.project(id).ok_or("unknown project")?;
        let Some(step) = p.next_step().filter(|s| !s.delegated && !p.affords(s.cost)) else { return Ok(None) };
        let short = p.short_of(step.cost);
        if !self.counts_material_in(p.mode) {
            return Err(p.lacks(step));
        }
        let pack = self.inventory(&p.owner);
        for (k, (m, each, name)) in SUPPLIES.into_iter().enumerate() {
            let need = short[k] as f32 * each;
            if short[k] > 0 && pack.clone().take(m, need).is_err() {
                return Err(format!("{} lacks {} units of {name}: {} of {}, and the pack holds {}", step.name, short[k], crate::cut::format_mass(need), m.name(), if pack.get(m) > 0.0 { crate::cut::format_mass(pack.get(m)) } else { "none".into() }));
            }
        }
        Ok(Some(Plan { timber: p.plan.timber + short[0], stone: p.plan.stone + short[1], ..(*p.plan).clone() }))
    }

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
            // What was to be taken away is, when it is there no more, whoever took it.
            Action::Remove { id } => match self.find(*id) {
                None => Ok(None),
                Some(pl) => Err(Missing { at: pl.pos, what: format!("the {} still stands", self.element_name(*id)) }),
            },
            _ => Err(Missing { at: [0.0; 3], what: "only a stroke on the ground, a placement or a taking away is found done, not what is asked".into() }),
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

    /// Whether what `edit` puts down is ground that lay there before anyone built, all about it too, so
    /// that nothing of it is ever seen: what it is of. Not where a stroke of `after` digs into it.
    pub(crate) fn buried(&mut self, size: f32, edit: &Edit, after: &[Edit]) -> Result<Option<crate::Material>, Missing> {
        let near = NEAR * size;
        if edit.op != Op::Add || after.iter().any(|a| a.op == Op::Carve && (0..3).all(|k| (a.center[k] - edit.center[k]).abs() < a.shape.half_extents()[k] + edit.shape.half_extents()[k] + near)) {
            return Ok(None);
        }
        let (lo, hi) = edit.bounds();
        if self.edits.edits().iter().any(|e| {
            let (l, h) = e.bounds();
            e.op == Op::Add && (0..3).all(|k| l[k] < hi[k] && lo[k] < h[k])
        }) {
            return Ok(None);
        }
        let points = points_within(edit, near);
        Ok(if self.seen_of(edit, size, &points, &[])?.is_empty() { edit.material } else { None })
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

    /// What `request` asks of a project: its change, if it may be made and its owner has what it takes.
    pub(super) fn prepare_project(&mut self, actor: &Actor<'_>, request: &Action) -> Result<Option<Change>, Refused> {
        let change = self.prepare_change(actor, request)?;
        if let Some(change) = &change {
            self.can_supply(actor.id, change, request.taken_down())?;
        }
        Ok(change)
    }

    fn prepare_change(&mut self, actor: &Actor<'_>, request: &Action) -> Result<Option<Change>, Refused> {
        let deny = |why: &str| Refused::Denied(why.into());
        let wrong_size = |plan: &Plan| wrong_size(plan, actor.body.size).map_or(Ok(()), |why| Err(Refused::Denied(why)));
        match request {
            Action::StartProject { plan } => {
                if let Some(old) = self.project(plan.id) {
                    return Err(if old.owner == actor.id && old.plan == *plan {
                        Refused::Unchanged("project already started".into())
                    } else {
                        deny(ID_IN_USE)
                    });
                }
                if self.projects.0.len() >= MAX_PROJECTS {
                    return Err(deny("too much is being built already: finish something, or give it up"));
                }
                wrong_size(plan)?;
                let p = Project { owner: actor.id.into(), mode: self.mode, plan: plan.clone(), completed: vec![], laboured: 0 };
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
                wrong_size(plan)?;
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
            Action::TakeDown { project, steps, then } => {
                let p = self.projects.0.get(project).cloned().ok_or_else(|| deny("unknown project"))?;
                if p.owner != actor.id {
                    return Err(deny("only the project owner can take it down"));
                }
                let named: BTreeSet<&str> = steps.iter().map(String::as_str).collect();
                let done = &p.plan.steps[..p.completed()];
                let here: Vec<bool> = done.iter().map(|s| named.contains(s.name.as_str())).collect();
                let many = here.iter().filter(|h| **h).count();
                if many != steps.len() || (many == 0 && *then == Then::Again) {
                    return Err(deny("name steps that are done, each once"));
                }
                let left = done.len() - many;
                let to = match then {
                    Then::Again if here[..left].contains(&true) => return Err(deny("what was done after a step goes with it")),
                    Then::Again => Some(Project { completed: p.completed[..left].to_vec(), laboured: 0, ..(*p).clone() }),
                    Then::Over => None,
                    Then::Into(plan) => {
                        let stays: Vec<usize> = (0..done.len()).filter(|&i| !here[i]).collect();
                        let same = (p.plan.id, p.plan.origin, p.plan.turn, p.plan.size_mm) == (plan.id, plan.origin, plan.turn, plan.size_mm);
                        let kept = plan.steps.len() >= left && stays.iter().zip(&plan.steps).all(|(&i, s)| (&done[i].work, done[i].cost) == (&s.work, s.cost));
                        if !same || !kept {
                            return Err(deny("what is left of it comes first in what it is made into, as it was done"));
                        }
                        wrong_size(plan)?;
                        let to = Project { plan: plan.clone(), completed: stays.iter().map(|&i| p.completed[i]).collect(), laboured: 0, ..(*p).clone() };
                        to.validate().map_err(|e| Refused::Denied(e.to_string()))?;
                        Some(to)
                    }
                }.map(Arc::new);
                Ok(Some(Change::TakeDown { from: p, to }))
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
                if self.mode != p.mode {
                    return Err(Refused::Denied(wrong_mode(p.mode)));
                }
                wrong_size(&p.plan)?;
                // Physical work always takes at least one tick. A zero estimate
                // only authorizes a receipt for work already present.
                if !found && s.work.action().is_some() && s.cost.ticks == 0 {
                    return Err(deny("work counted as already present must be found or estimated again"));
                }
                // Delegated costs are already held, even when completed by hand.
                if p.mode == WorldMode::World && !s.delegated && !p.affords(s.cost) {
                    return Err(Refused::Denied(p.lacks(s)));
                }
                if let (Some(module_sha256), Some(Action::Place { module, .. })) = (s.work.module_sha256(), s.work.action()) {
                    let element = self.catalog.get_or_load(module).map_err(|e| Refused::Denied(e.to_string()))?;
                    if element.sha256 != module_sha256 {
                        return Err(deny("project module changed"));
                    }
                }
                if let (false, Some(sha), Some(Action::Remove { id })) = (*found, s.work.module_sha256(), s.work.action())
                    && self.find(*id).map(|pl| pl.module.clone()).is_some_and(|m| self.catalog.sha256_of(&m) != Some(sha))
                {
                    return Err(deny("what stands there is not what was to be taken away"));
                }
                self.check_surveys(*project, index).map_err(Refused::Denied)?;
                let component = if *found { self.found_step(&p, index).map_err(Refused::Denied)? } else { None };
                Ok(Some(Change::Step { id: *project, index, component, found: *found, laboured: p.laboured }))
            }
            _ => Ok(None),
        }
    }

    /// Why the project `id` cannot go on while its builder is `size` tall, if it cannot: it waits.
    pub fn project_waits(&self, id: u32, size: f32) -> Option<String> {
        wrong_size(&self.project(id)?.plan, size)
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

    /// The place of the step `step` in the project `id`.
    pub(crate) fn step_named(&self, id: u32, step: &str) -> Option<usize> {
        self.project(id)?.plan.steps.iter().position(|s| s.name == step)
    }

    /// What is asked of the world for the step at `step` of the project `id`.
    pub(crate) fn planned(&self, id: u32, step: usize) -> Option<Action> {
        self.project(id)?.plan.steps.get(step)?.work.action().cloned()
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
            Change::Step { id, .. } | Change::Labour { id, .. } => &self.project(*id).ok_or("unknown project")?.plan,
            Change::TakeDown { from, .. } => &from.plan,
        };
        if let Some(why) = wrong_size(plan, size).filter(|_| !matches!(change, Change::Cancel(_) | Change::TakeDown { .. })) {
            return Err(why);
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
            Change::TakeDown { from, .. } if forward => self.project(from.plan.id) == Some(from),
            Change::TakeDown { to: Some(to), .. } => self.project(to.plan.id) == Some(to),
            Change::TakeDown { from, to: None } => self.project(from.plan.id).is_none() && self.projects.0.len() < MAX_PROJECTS,
            Change::Cancel(p) => self.project(p.plan.id).is_none() && self.projects.0.len() < MAX_PROJECTS,
            Change::Labour { id, index, ticks } => self.project(*id).is_some_and(|p| p.completed() == *index && (forward || p.laboured >= *ticks)),
            Change::Step { id, index, .. } => self.project(*id).is_some_and(|p| {
                (!forward || self.mode == p.mode) && p.completed() == index + usize::from(!forward)
            }),
        }
    }

    pub(super) fn change_project(&mut self, change: &Change, forward: bool) {
        debug_assert!(self.project_matches(change, forward));
        match change {
            Change::Start(p) if forward => { self.projects.0.insert(p.plan.id, p.clone()); }
            Change::Start(p) => { self.projects.0.remove(&p.plan.id); }
            Change::Cancel(p) if forward => { self.projects.0.remove(&p.plan.id); }
            Change::Cancel(p) => { self.projects.0.insert(p.plan.id, p.clone()); }
            Change::TakeDown { from, to } => {
                match if forward { to.as_ref() } else { Some(from) } {
                    Some(p) => self.projects.0.insert(from.plan.id, p.clone()),
                    None => self.projects.0.remove(&from.plan.id),
                };
            }
            Change::Revise { from, to } => {
                let plan = if forward { to } else { from };
                Arc::make_mut(self.projects.0.get_mut(&plan.id).expect("checked project")).plan = plan.clone();
            }
            Change::Labour { id, ticks, .. } => {
                let p = Arc::make_mut(self.projects.0.get_mut(id).expect("checked project"));
                p.laboured = if forward { p.laboured + ticks } else { p.laboured - ticks };
            }
            Change::Step { id, component, laboured, .. } => {
                let p = Arc::make_mut(self.projects.0.get_mut(id).expect("checked project"));
                if forward {
                    p.completed.push(*component);
                    p.laboured = 0;
                } else {
                    p.completed.pop();
                    p.laboured = *laboured;
                }
            }
        }
        self.dirty = true;
    }
}
