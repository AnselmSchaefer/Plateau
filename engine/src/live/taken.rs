//! What a project built, taken down again (`Action::TakeDown`): its strokes out of the ground,
//! wherever they are among the others', and what it set down out of the world, the last step first.
//!
//! No receipt says which stroke a step made, and none needs to: a stroke of a plan is known by what it
//! is. So it goes after a restart too, when there is nothing left to undo. What was there before the
//! project, or was made by hand, is not the project's and stays.
//!
//! It is undone as any other change is: the strokes go back where they were, and until then the
//! changes that made them, which are still to be undone before it, call them by another name
//! (`history::PARKED`).

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;

use super::action::{Actor, Outcome};
use super::history::{Gone, PARKED, Place, Unstroke, WorldAction, without_edit};
use super::projects::{Project, Work};
use super::shared::Box3;
use super::{Invalidation, World};
use crate::Result;
use crate::body::Body;
use crate::compose::PlacedElement;
use crate::edit::{Edit, Op};
use crate::graph::Node;
use crate::math::Exact;

fn meet((alo, ahi): ([f32; 3], [f32; 3]), (blo, bhi): ([f32; 3], [f32; 3])) -> bool {
    (0..3).all(|k| alo[k] < bhi[k] && blo[k] < ahi[k])
}

impl World {
    /// Where among the strokes before `end` the last is that `who` made and is `edit`, whatever tool it
    /// was made with.
    pub(super) fn stroke_at(&self, edit: &Edit, who: Option<&str>, end: usize) -> Option<usize> {
        self.edits.edits()[..end].iter().enumerate().rposition(|(i, e)| {
            Edit { tool: e.tool, mode: e.mode, ..*edit } == *e && self.edit_authors.get(i).and_then(|a| a.as_deref()) == who
        })
    }

    /// Takes what the `steps` of `p` made away again, which are its owner's, `actor`'s. `Err`: why it
    /// cannot be, some of it perhaps done.
    pub(super) fn take_down(&mut self, actor: &Actor<'_>, p: &Project, steps: &[String]) -> std::result::Result<Outcome, String> {
        let (mut removed, mut stays, mut end) = (Vec::new(), Vec::new(), self.edits.len());
        let mut away = Vec::new();
        for (i, step) in p.plan.steps[..p.completed()].iter().enumerate().rev().filter(|(_, s)| steps.contains(&s.name)) {
            if matches!(step.work, Work::Survey { .. }) {
                continue;
            }
            // What a step took away was there before this, and is not kept for it.
            if matches!(step.work, Work::Take { .. }) {
                away.push(step.name.as_str());
                continue;
            }
            // It cost nothing where it was there already: it was not built by this.
            if step.cost.ticks == 0 {
                stays.push(step.name.as_str());
                continue;
            }
            if let Some(id) = p.component(i) {
                // Given away, cut up or gone since, there is nothing of it to take.
                if self.owner_of(id) == Some(actor.id)
                    && let Some(at) = self.find(id).map(|pl| pl.pos)
                {
                    self.take_away(actor.id, id, at).map_err(|why| format!("{}: {why}", step.name))?;
                    removed.push(id);
                }
                continue;
            }
            let Some(index) = step.work.stroke().and_then(|e| self.stroke_at(e, Some(actor.id), end)) else {
                stays.push(step.name.as_str());
                continue;
            };
            let edit = self.edits.edits()[index];
            if let Some(why) = self.stroke_kept(actor.id, &edit, index) {
                return Err(format!("{}: {why}", step.name));
            }
            let out = self.stroke_out(index, None);
            self.history.push(WorldAction::Unstroke(Box::new(out)));
            self.shaken_by_edit(&edit, &[]);
            end = index;
        }
        if removed.is_empty() && end == self.edits.len() {
            self.history.push(WorldAction::Related);
        }
        let stays = if stays.is_empty() { String::new() } else { stays.reverse(); format!("; what was there before, or was made by hand, stays: {}", stays.join(", ")) };
        let away = if away.is_empty() { String::new() } else { away.reverse(); format!("; what was taken away stays away: {}", away.join(", ")) };
        let mut summary = self.summary(format!("{} step{} taken down{stays}{away}", steps.len(), if steps.len() == 1 { "" } else { "s" }));
        summary.removed = removed;
        Ok(Outcome::Done(summary))
    }

    /// Why `who` may not take their stroke at `index` out of the ground, if they may not: someone else
    /// built on it or stands by it, or it would bury someone or something (I2).
    fn stroke_kept(&mut self, who: &str, edit: &Edit, index: usize) -> Option<String> {
        let reach = edit.influence_bounds();
        if let Some(why) = self.staked_off(who, &reach) {
            return Some(why);
        }
        let later = self.edits.edits()[index + 1..].iter().zip(self.edit_authors.iter().skip(index + 1));
        if let Some(other) = later.filter(|(e, _)| meet(e.influence_bounds(), reach)).find_map(|(_, by)| by.as_deref().filter(|by| *by != who)) {
            return Some(format!("{other} has built on it since"));
        }
        let ids: Vec<u32> = self.placed.iter().map(|pl| pl.id).collect();
        let others = ids.into_iter().find(|&id| self.owner_of(id).is_some_and(|o| o != who) && self.world_box(id).is_some_and(|b| meet(b, reach)));
        if let Some(id) = others {
            return Some(format!("{}'s {} is there", self.owner_of(id).unwrap_or_default(), self.element_name(id)));
        }
        (edit.op == Op::Carve).then(|| self.buries(super::buried::Change::Unstroke(edit, index), &[]))?
    }

    /// Takes the stroke at `index` out of the ground, called `parked` until it is put back, or by a name
    /// of its own: all it takes to do that.
    pub(super) fn stroke_out(&mut self, index: usize, parked: Option<usize>) -> Unstroke {
        let edit = self.edits.edits()[index];
        let parked = parked.unwrap_or_else(|| {
            self.history.parks += 1;
            PARKED + self.history.parks
        });
        let (mask, author) = (self.edits.mask(index).cloned(), self.edit_authors.get(index).cloned().flatten());
        let made = self.history.undo.iter().rev().find_map(|d| match &d.action {
            WorldAction::SdfEdit { index: i, parts, .. } if *i == index => Some(parts.clone()),
            _ => None,
        });
        // Carved by a later one as well, an element stays carvable from that on.
        let promoted: Vec<u32> = self.placed.iter().filter(|pl| pl.promoted == Some(index)).map(|pl| pl.id).collect();
        let next: Vec<(u32, Option<usize>)> = promoted.iter().map(|&id| {
            let about = self.world_box(id);
            let later = self.edits.edits()[index + 1..].iter().position(|e| e.op == Op::Carve && about.is_some_and(|b| meet(b, e.influence_bounds())));
            let own = self.find(id).is_some_and(|pl| !pl.local_edits.is_empty());
            (id, later.map(|k| index + k).or(own.then_some(index)))
        }).collect();

        let named: Vec<_> = self.graph.touching(&Node::Edit(index as u32)).into_iter().collect();
        named.iter().for_each(|r| self.unrelate(r));
        let mut left = (*self.edits).clone();
        left.remove(index);
        self.edits = Arc::new(left);
        if index < self.edit_authors.len() {
            Arc::make_mut(&mut self.edit_authors).remove(index);
        }
        let later = RefCell::new(BTreeSet::new());
        let down = without_edit(index);
        let to = |place: Place, i: usize| match place {
            Place::Stroke if i == index => parked,
            Place::After(id) if i > index && i < PARKED => {
                later.borrow_mut().insert(id);
                i - 1
            }
            _ => down(place, i),
        };
        self.placed.iter_mut().for_each(|pl| pl.renumber_edits(&to));
        self.history.renumber_edits(&to, Some(Gone { at: index, parked: Some(parked) }));
        self.graph.renumber_edits(&|i| Some(down(Place::Stroke, i as usize) as u32));
        self.dirty = true;
        let water = if edit.op == Op::Carve && !self.water.is_empty() { self.rebuild_water(&edit) } else { None };
        let bounds = self.set_elements_promoted(&next);
        self.commit(Invalidation::Some { edits: vec![edit], bounds, water });
        let parts = made.unwrap_or_default();
        self.uncarve_parts_of(&parts);
        if water.is_some() || !self.floating.is_empty() {
            self.refresh_all_buoyancy();
        }
        Unstroke { edit, index, parked, author, mask, promoted, later: later.into_inner().into_iter().collect(), parts }
    }

    /// Puts a stroke back where it was. Its relations are the graph's to have back (`revert_graph`).
    pub(super) fn stroke_in(&mut self, out: &Unstroke, body: &mut Body) -> Result<()> {
        let index = out.index;
        let mut next = (*self.edits).clone();
        next.insert(index, out.edit, out.mask.clone())?;
        self.edits = Arc::new(next);
        // The save can leave out the last authors, if they have no name.
        let authors = Arc::make_mut(&mut self.edit_authors);
        if authors.len() < index {
            authors.resize(index, None);
        }
        authors.insert(index, out.author.clone());
        let to = |place: Place, i: usize| out.back(place, i);
        self.placed.iter_mut().for_each(|pl| pl.renumber_edits(&to));
        self.history.renumber_edits(&to, None);
        self.graph.renumber_edits(&|i| Some(to(Place::Stroke, i as usize) as u32));
        self.dirty = true;
        let bounds = self.set_elements_promoted(&out.promoted.iter().map(|&id| (id, Some(index))).collect::<Vec<_>>());
        let water = if out.edit.op == Op::Carve { self.rebuild_water(&out.edit) } else { None };
        self.commit(Invalidation::Some { edits: vec![out.edit], bounds, water });
        self.carve_parts_of(&out.parts);
        if water.is_some() || !self.floating.is_empty() {
            self.refresh_all_buoyancy();
        }
        if out.edit.op == Op::Add {
            let (_, hi) = out.edit.influence_bounds();
            let max_lift = (hi[1] as f64 - body.feet[1]).most(0.0) + body.size as f64 * 2.0;
            self.lift(body, max_lift);
        }
        Ok(())
    }

    /// Which more of the steps of the project `id` have to go when `gone` do, and `also` reaches where it
    /// does: those done after one of them, or over it, that reach where it did. What a step made is what
    /// it left of what the ones before it had made, so without them it would not be what it is.
    pub fn resting_on(&self, id: u32, gone: &BTreeSet<usize>, also: &[(usize, Box3)]) -> BTreeSet<usize> {
        let Some(p) = self.project(id) else { return BTreeSet::new() };
        let size = p.plan.size_mm as f32 / 1000.0;
        // What stands on a floor touches it, and no more.
        let near = |(lo, hi): ([f32; 3], [f32; 3])| (lo.map(|c| c - 0.02 * size), hi.map(|c| c + 0.02 * size));
        let reach: Vec<Option<([f32; 3], [f32; 3])>> = p.plan.steps[..p.completed()].iter().enumerate().map(|(i, s)| match s.work.stroke() {
            Some(e) => Some(near(e.influence_bounds())),
            None => self.world_box(p.component(i)?).map(near),
        }).collect();
        let mut out = gone.clone();
        for i in 0..reach.len() {
            let Some(own) = reach[i].filter(|_| !out.contains(&i)) else { continue };
            let under = out.iter().any(|&g| g < i && reach[g].is_some_and(|b| meet(b, own)));
            if under || also.iter().any(|&(before, b)| before <= i && meet(near(b), own)) {
                out.insert(i);
            }
        }
        out
    }
}

impl PlacedElement {
    /// Every place in the edit log it names renumbered by `to`.
    pub(super) fn renumber_edits(&mut self, to: &dyn Fn(Place, usize) -> usize) {
        self.after_edits = to(Place::After(self.id), self.after_edits);
        self.promoted = self.promoted.map(|i| to(Place::Stroke, i));
    }
}

impl Unstroke {
    /// The edit-log place `i` once it is back in.
    pub(super) fn back(&self, place: Place, i: usize) -> usize {
        match place {
            Place::Stroke if i == self.parked => self.index,
            _ if i >= PARKED || i < self.index => i,
            Place::After(id) if i == self.index && !self.later.contains(&id) => i,
            _ => i + 1,
        }
    }
}

impl WorldAction {
    /// The strokes it took out of the ground.
    pub(super) fn strokes_out(&self, out: &mut Vec<Unstroke>) {
        match self {
            WorldAction::Unstroke(u) => out.push((**u).clone()),
            WorldAction::Many(all) => all.iter().for_each(|a| a.strokes_out(out)),
            _ => {}
        }
    }
}
