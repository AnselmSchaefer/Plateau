//! Construction projects. The approved plan pins resolved native operations.
//! A prefix of receipts is the sole source of progress, expenditure and holds.
//! Placements keep their normal graph nodes, ownership and physical behaviour.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wasmtime::{Result, bail};

use super::action::Refused;
use super::{Action, Actor, SculptTarget, World};
use crate::edit::Op;
use crate::modules::sha256_hex;
use crate::physics::WorldMode;

const MAX_PROJECTS: usize = 64;
const MAX_STEPS: usize = 32;
const MAX_PROBES: usize = 64;
const MAX_RECORD: usize = 16 * 1024;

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

/// Only a survey, a single terrain carve or a placement can earn a receipt.
/// Pin the entire resolved action, including the measured opening and parameters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Work {
    Survey { probes: Vec<Probe> },
    Carve { action: String },
    Place { action: String, module_sha256: String },
}

impl Work {
    pub fn resolved(action: &Action, module_sha256: Option<&str>) -> Result<Self> {
        if !action.is_finite() {
            bail!("invalid project operation");
        }
        let digest = || sha256_hex(&serde_json::to_vec(action).expect("finite native operation"));
        match (action, module_sha256) {
            (Action::Sculpt { edit, target: SculptTarget::Terrain { aimed: None }, .. }, None) if edit.op == Op::Carve => {
                Ok(Self::Carve { action: digest() })
            }
            (Action::Place { seed: Some(_), .. }, Some(hash)) if valid_hash(hash) => {
                Ok(Self::Place { action: digest(), module_sha256: hash.into() })
            }
            _ => bail!("invalid project operation"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub name: String,
    pub delegated: bool,
    pub cost: Cost,
    pub work: Work,
}

/// The order is the prerequisite chain. Coordinates and size are millimetres.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub id: u32,
    pub blueprint: String,
    pub origin: [i32; 3],
    pub size_mm: u32,
    pub timber: u32,
    pub stone: u32,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub plan: Arc<Plan>,
    pub owner: String,
    pub mode: WorldMode,
    // One entry per completed step. Only a placement has a component ID.
    // Removal leaves its receipt intact so a retry cannot recreate it.
    completed: Vec<Option<u32>>,
}

fn valid_hash(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

impl Project {
    fn validate(&self) -> Result<()> {
        let p = &self.plan;
        if p.id == 0 || !valid_hash(&p.blueprint) || p.size_mm == 0 || p.steps.is_empty() || p.steps.len() > MAX_STEPS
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
                Work::Carve { action } if valid_hash(action) => {}
                Work::Place { action, module_sha256 } if valid_hash(action) && valid_hash(module_sha256) => {}
                _ => bail!("invalid project work"),
            }
            if let Some(component) = self.completed.get(i)
                && component.is_some() != matches!(step.work, Work::Place { .. })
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
        if ticks > 3600 || units > 64 || u64::from(p.timber) + u64::from(p.stone) > 64 {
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Projects(BTreeMap<u32, Arc<Project>>);

impl Projects {
    pub fn get(&self, id: u32) -> Option<&Project> {
        self.0.get(&id).map(Arc::as_ref)
    }

    pub(crate) fn write(&self, text: &mut String) {
        for p in self.0.values() {
            text.push_str("project ");
            text.push_str(&serde_json::to_string(p).expect("integer project record"));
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

    pub(crate) fn validate_components(&self) -> Result<()> {
        let mut ids = BTreeSet::new();
        for id in self.0.values().flat_map(|p| p.components().map(|(_, id)| id)) {
            if id == 0 || id >= crate::scene::AREA_OWNER_BASE - 1 || !ids.insert(id) {
                bail!("invalid or duplicate project component");
            }
        }
        Ok(())
    }

    pub(super) fn next_id(&self) -> u32 {
        self.0.values().flat_map(|p| p.components().map(|(_, id)| id)).max().unwrap_or(0) + 1
    }
}

/// Attached to the same history entry as the native edit or placement.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Change {
    Start(Arc<Project>),
    Step { id: u32, index: usize, component: Option<u32> },
}

impl World {
    pub fn project(&self, id: u32) -> Option<&Project> {
        self.projects.get(id)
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
            let mut out = Vec::new();
            crate::chunk::sample(&mut self.region, &points, p.size_mm as f32 / 1000.0, &mut out)
                .and_then(|()| self.scene.survey_solids(&points, &mut out, |owner, mesh| {
                    self.runtime.local_scene_of(owner)?.meshes.get(mesh as usize)
                }))
                .map_err(|e| format!("cannot verify {}: {e}", step.name))?;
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
                let p = Project { owner: actor.id.into(), mode: self.mode, plan: plan.clone(), completed: vec![] };
                p.validate().map_err(|e| Refused::Denied(e.to_string()))?;
                Ok(Some(Change::Start(Arc::new(p))))
            }
            Action::BuildStep { project, step, delegated, action } => {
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
                // Delegated costs are already held, even when completed by hand.
                if p.mode == WorldMode::World && !s.delegated && !p.affords(s.cost) {
                    return Err(deny("insufficient unreserved project supplies"));
                }
                let hash = match &s.work {
                    Work::Place { module_sha256, .. } => Some(module_sha256.as_str()),
                    _ => None,
                };
                match action.as_deref() {
                    None if matches!(s.work, Work::Survey { .. }) => {}
                    Some(a) if Work::resolved(a, hash).map_err(|e| Refused::Denied(e.to_string()))? == s.work => {}
                    _ => return Err(deny("operation differs from project")),
                }
                if let (Some(module_sha256), Some(Action::Place { module, .. })) = (hash, action.as_deref()) {
                    let element = self.catalog.get_or_load(module).map_err(|e| Refused::Denied(e.to_string()))?;
                    if element.sha256 != module_sha256 {
                        return Err(deny("project module changed"));
                    }
                }
                self.check_surveys(*project, index).map_err(Refused::Denied)?;
                Ok(Some(Change::Step { id: *project, index, component: None }))
            }
            _ => Ok(None),
        }
    }

    /// The project and its recorded operations belong to the same builder
    /// scale on redo as on first execution, including the initial reservation.
    pub(super) fn check_project_redo(&mut self, change: &Change, size: f32) -> Result<(), String> {
        if !self.project_matches(change, true) {
            return Err("project has changed".into());
        }
        let p = match change {
            Change::Start(p) => p.as_ref(),
            Change::Step { id, .. } => self.project(*id).ok_or("unknown project")?,
        };
        if size != p.plan.size_mm as f32 / 1000.0 {
            return Err("project mode or builder size changed".into());
        }
        if let Change::Step { id, index, .. } = change {
            self.check_surveys(*id, *index)?;
        }
        Ok(())
    }

    pub(super) fn project_matches(&self, change: &Change, forward: bool) -> bool {
        match change {
            Change::Start(p) if forward => self.mode == p.mode && self.project(p.plan.id).is_none() && self.projects.0.len() < MAX_PROJECTS,
            Change::Start(p) => self.project(p.plan.id) == Some(p),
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
            Change::Step { id, component, .. } => {
                let p = Arc::make_mut(self.projects.0.get_mut(id).expect("checked project"));
                if forward {
                    p.completed.push(*component);
                } else {
                    p.completed.pop();
                }
            }
        }
        self.dirty = true;
    }
}
