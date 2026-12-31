//! Working with what is held (ISLAND_PLAN.md, I5; `Action::Use`): one stroke of an edge of what a
//! player holds by its grip, or of a piece fitted to that.
//!
//! The element says where its edge is, what it does and how long a stroke takes. All else is the
//! world's: where the stroke lands (a ray from the holder's eye, as far as they reach), whether
//! the edge is hard enough and not worn out, whether it is time for the next one, how much what is
//! there wears it, and what comes of it. A part no edge wears, a handle, is worn by every stroke.
//!
//! **Digging is by a design** (docs/BUILD_BY_DESIGN.md): a stroke at the ground is work done on the
//! step whose turn it is in a project of the holder's own, where that step digs. When the strokes
//! come to the work the step takes, the step is done, exactly as it is when it is asked for by
//! itself (`Action::BuildStep`). Elsewhere a shovel digs nothing.
//!
//! **A saw cuts** what it meets, as `Action::Cut` does. **A flame** held to a thing heats it until it
//! burns, and what is dipped in water douses one (`fire`).

use super::action::{Action, Actor, Outcome, Refused};
use super::projects::Change;
use super::World;
use crate::edit::Op;
use crate::gear::Deed;
use crate::math::{Exact, dot3};
use crate::{Material, material_props};

/// How far from what a step digs its stroke may land, as a share of the holder's height.
const BESIDE: f32 = 0.1;

/// A stroke about to be made: what it costs, once it is.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Stroke {
    /// What is held, which rests until the next one.
    held: u32,
    pub piece: u32,
    wears: u16,
    /// The work it does on what it meets, and what it does to its edge (ticks).
    pub rest: u32,
    worn: u32,
    /// What else of what is held is worn by every stroke: the parts no edge wears.
    along: Vec<(u32, u16)>,
    pub deed: Deed,
    pub hit: [f32; 3],
    pub dir: [f32; 3],
    pub material: Material,
}

/// An edge a player can work with now.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub piece: u32,
    pub id: u16,
    pub name: String,
    pub does: Deed,
    /// How much it has done of what it lasts (ticks).
    pub worn: u32,
    pub lasts: u32,
    /// The tick its next stroke may be made at.
    pub ready: u64,
}

impl World {
    /// What `player` can work with as they hold it: every edge of it and of what is fitted to it,
    /// in order. Empty: they hold nothing by a grip, or nothing with an edge.
    pub fn edges_in_hand(&self, player: &str) -> Vec<Edge> {
        let Some(held) = self.held.get(player).filter(|h| h.hold.is_some()) else { return Vec::new() };
        let ready = self.conditions.get(held.id).map_or(0, |c| c.ready);
        let mut out = Vec::new();
        for piece in held.all() {
            for e in self.runtime.gear_of(piece).map(|g| g.edges.as_slice()).unwrap_or_default() {
                let (worn, lasts) = self.worn(piece, e.wears).unwrap_or((0, 0));
                out.push(Edge { piece, id: e.id, name: e.name.clone(), does: e.does, worn, lasts, ready });
            }
        }
        out
    }

    /// What one stroke of the edge `edge` of `piece`, along `dir` from the actor's eye, is to meet
    /// and cost, or why there is none. Nothing is changed.
    pub(super) fn prepare_use(&mut self, actor: &Actor<'_>, piece: u32, edge: u16, dir: [f32; 3]) -> Result<(Stroke, Option<Change>), Refused> {
        let deny = |why: String| Refused::Denied(why);
        let held = self.held_by(actor.id).filter(|h| h.has(piece)).ok_or_else(|| deny("take it in your hand first".into()))?;
        let name = self.element_name(held.id);
        if held.hold.is_none() {
            return Err(deny(format!("{name} is only carried: it has no grip a hand of yours closes about")));
        }
        let gear = self.runtime.gear_of(piece).cloned().unwrap_or_default();
        let e = gear.edge(edge).ok_or_else(|| deny(format!("{} has no such edge", self.element_name(piece))))?;
        let (worn, lasts) = self.worn(piece, e.wears).ok_or_else(|| deny("it has nothing to work with".into()))?;
        if worn >= lasts {
            return Err(deny(format!("the {} of {} is worn out", e.name, self.element_name(piece))));
        }
        let mut along = Vec::new();
        for id in held.all() {
            let gear = self.runtime.gear_of(id).cloned().unwrap_or_default();
            for w in gear.wears.iter().filter(|w| !gear.edges.iter().any(|e| e.wears == w.id)) {
                if self.worn(id, w.id).is_some_and(|(done, lasts)| done >= lasts) {
                    return Err(deny(format!("the {} of {} is worn out", w.name, self.element_name(id))));
                }
                along.push((id, w.id));
            }
        }
        if self.clock < self.conditions.get(held.id).map_or(0, |c| c.ready) {
            return Err(Refused::Unchanged("not yet: the last stroke is not over".into()));
        }
        let long = dot3(dir, dir).sqrt();
        if !(long.is_finite() && long > 1e-6) {
            return Err(deny("aim at something".into()));
        }
        let dir = dir.map(|c| c / long);
        let (eye, size) = (actor.body.eye(), actor.body.size);
        let seen = crate::body::look(&mut self.combined(), eye, dir, size, actor.body.reach_distance()).map_err(|e| deny(e.to_string()))?;
        let hit = seen.ok_or_else(|| deny(format!("nothing to {} within reach", e.does.verb())))?.map(|c| c as f32);
        let within = [0, 1, 2].map(|a| hit[a] + dir[a] * 0.004 * size);
        let mut at = Vec::new();
        crate::chunk::sample(&mut self.combined(), &[within], size, &mut at).map_err(|e| deny(e.to_string()))?;
        let material = at[0].material;
        // Harder than earth, it wears the edge as much faster; softer, no slower.
        let hard = u32::from(material_props(material).hardness.max(2));
        let stroke = Stroke { held: held.id, piece, wears: e.wears, rest: e.rest, worn: e.rest * hard / 2, along, deed: e.does, hit, dir, material };
        let change = match e.does {
            Deed::Dig | Deed::Pick => Some(self.dig_by_design(actor, &stroke)?),
            _ => None,
        };
        Ok((stroke, change))
    }

    /// The step of a project of the actor's a stroke at the ground is work on.
    fn dig_by_design(&mut self, actor: &Actor<'_>, stroke: &Stroke) -> Result<Change, Refused> {
        let deny = |why: String| Refused::Denied(why);
        let tool = stroke.deed.tool().expect("it digs");
        tool.can_carve(stroke.material).map_err(deny)?;
        let size = actor.body.size;
        let mut here: Option<(f32, u32, String, u32, u32)> = None;
        for p in self.projects().filter(|p| p.owner == actor.id) {
            let Some(step) = p.next_step() else { continue };
            let Some(edit) = step.work.stroke().filter(|e| e.op == Op::Carve) else { continue };
            let off = edit.distance(stroke.hit);
            if off <= BESIDE * size && here.as_ref().is_none_or(|(d, ..)| off < *d) {
                here = Some((off, p.plan.id, step.name.clone(), step.cost.ticks, p.laboured()));
            }
        }
        let Some((_, project, step, ticks, done)) = here else {
            return Err(deny(format!("a {} digs where a design of yours has a step to dig, and none has here", tool.short_name().to_lowercase())));
        };
        let change = self.prepare_project(actor, &Action::BuildStep { project, step, delegated: false, found: false })?;
        let Some(Change::Step { id, index, .. }) = &change else { return Err(deny("that step is not dug".into())) };
        Ok(if done + stroke.rest < ticks { Change::Labour { id: *id, index: *index, ticks: stroke.rest } } else { change.expect("a step") })
    }

    /// What of a stroke is done here and not by a project's step.
    pub(super) fn strike(&mut self, actor: &mut Actor<'_>, stroke: &Stroke, change: Option<&Change>) -> Outcome {
        match (stroke.deed, change) {
            (_, Some(Change::Labour { id, ticks, .. })) => {
                self.history.push(super::WorldAction::Related);
                let (step, done, of) = self.project(*id).and_then(|p| Some((p.next_step()?.name.clone(), p.laboured() + ticks, p.next_step()?.cost.ticks))).unwrap_or_default();
                Outcome::Done(self.summary(format!("{step}: {}% dug", 100 * done / of.max(1))))
            }
            (Deed::Saw, _) => {
                let Some(id) = self.scene_element_at(stroke.hit, actor.body.size) else { return Outcome::Denied("a saw cuts what stands or lies there, not the ground".into()) };
                self.cut(actor, id, stroke.hit, stroke.dir, crate::Tool::Saw, Some(stroke.material))
            }
            (Deed::Kindle, _) => match self.scene_element_at(stroke.hit, actor.body.size) {
                Some(id) => self.kindle(actor.id, id, stroke.rest),
                None => Outcome::Denied(format!("{} does not burn", stroke.material.name())),
            },
            (Deed::Douse, _) => {
                let id = self.scene_element_at(stroke.hit, actor.body.size);
                self.douse(stroke.piece, id, stroke.material)
            }
            _ => Outcome::Denied(format!("there is nothing to {} here", stroke.deed.verb())),
        }
    }

    /// The stroke has been made: its edge is as much more worn, and rests.
    pub(super) fn tire(&mut self, stroke: &Stroke) {
        self.wear(stroke.piece, stroke.wears, i64::from(stroke.worn));
        for &(id, part) in &stroke.along {
            self.wear(id, part, i64::from(stroke.rest));
        }
        let ready = self.clock.saturating_add(u64::from(stroke.rest));
        self.conditions.change(stroke.held, |c| c.ready = c.ready.max(ready));
        self.dirty = true;
    }
}

/// The least of what is left to do of a thing that lasts `lasts`, as a share of it.
pub fn left(worn: u32, lasts: u32) -> f32 {
    (1.0 - worn as f32 / lasts.max(1) as f32).most(0.0)
}
