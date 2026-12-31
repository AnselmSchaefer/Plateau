//! Young of what lives (ISLAND_PLAN.md, I5). A living element asks for them as it wakes, in its own
//! frame and out of its own store; the world brings them up, a few each tick, first those that have
//! waited longest: `Action::Works`, the world's own and no one's to undo.
//!
//! A young one falls straight down from where it is asked for. It is born where it comes to lie if
//! that is ground, if it has room there and is in no one's way, if whoever owns its parent might place
//! it there now, and if the tile holds fewer that bring up young than the rule book lets it
//! (`RuleBook::births`). Each takes one out of its parent's store, and what it is given for young of its
//! own; so no more ever come of what was put down by hand than it was stocked with, however many
//! generations. One not born is not lost: what it took goes back into its parent's store, to be tried
//! again when that next wakes.

use super::World;
use super::action::Summary;
use super::lives::Record;
use crate::compose::PlacedElement;
use crate::graph::{Node, Relation};
use crate::math::{Exact, len3};
use crate::rules::{Action as Rule, tile_of_point};
use crate::wasm::life::Birth;
use crate::{LARGEST, SMALLEST};

/// The most brought up in one tick, all their parents together.
const AT_ONCE: usize = 4;
/// How far from its parent a young one may be asked for, and how far it falls (metres).
const FAR: f32 = 24.0;

impl World {
    /// Brings up what young wait to be: whether anything came of it.
    pub(super) fn bring_up(&mut self, summary: &mut Summary) -> bool {
        // By the tick they were asked for in; of one tick, by their parents.
        let mut due: Vec<(u64, u32)> = self.wakes.bearing.iter().filter_map(|&id| Some((self.life(id)?.value.last, id))).collect();
        due.sort_unstable();
        let mut left = AT_ONCE;
        for (_, parent) in due {
            while left > 0 {
                let Some(record) = self.lives.records.get_mut(&parent).filter(|r| !r.bears.is_empty()) else { break };
                let birth = record.bears.remove(0);
                left -= 1;
                match self.born(parent, &birth) {
                    Ok(id) => summary.added.push(id),
                    Err(why) => {
                        tracing::debug!(parent, tick = self.clock, why, "not born");
                        if let Some(r) = self.lives.records.get_mut(&parent) {
                            r.value.stock += birth.stock + 1;
                        }
                    }
                }
                self.requeue(parent);
                self.dirty = true;
            }
        }
        left < AT_ONCE
    }

    /// The young one `birth` of `parent` put into the world: its id, or why not.
    fn born(&mut self, parent: u32, birth: &Birth) -> Result<u32, String> {
        let from = self.find(parent).cloned().ok_or("its parent is gone")?;
        if self.is_held(parent) {
            return Err("its parent is being carried".into());
        }
        let el = self.catalog.get_or_load(&from.module).map_err(|e| e.to_string())?;
        let form = el.definition.form(birth.form).map_err(|e| e.to_string())?.id;
        let at = from.transform().local_to_world_point(birth.at);
        if !(at.iter().all(|c| c.is_finite()) && len3([0, 1, 2].map(|a| at[a] - from.pos[a])) <= FAR) {
            return Err("it is too far from its parent".into());
        }
        let size = from.stamp_size.clamp(SMALLEST, LARGEST);
        let pos = self.falls_to(at, size)?;
        let owner = self.owner_of(parent).map(str::to_string);
        let who = owner.as_deref().unwrap_or("");
        let tile = tile_of_point(pos);
        let most = self.rules.births_on(self.shared()) as usize;
        // Counted no further than it matters.
        let there = self.wakes.living_on(tile).filter(|&id| self.brings_up_young(id)).take(most).count();
        if there >= most {
            return Err(if most == 0 { "nothing is born here: the rule book does not let it".into() } else { format!("the tile holds {there} of those that bring up young, as many as it may") });
        }
        self.check_rule(who, &Rule::PlaceElement { at: pos, player_size: size }).map_err(|d| d.reason)?;
        let id = self.alloc_id();
        let born = self.born_as(id, &from, &el, (form, birth.stock), pos, (who, owner.as_deref()));
        if born.is_err() {
            self.next_id = id;
        }
        born
    }

    /// Whether the living thing `id` is of a kind that brings up young.
    fn brings_up_young(&self, id: u32) -> bool {
        self.find(id).and_then(|pl| self.catalog.get(&pl.module)).is_some_and(|c| c.definition.stocked > 0)
    }

    /// Where what falls straight down from `at` comes to lie: on the ground, a landform's too. `Err`:
    /// it is in something, falls into water or onto a thing, or finds no ground.
    fn falls_to(&mut self, at: [f32; 3], size: f32) -> Result<[f32; 3], String> {
        if self.atlas.land().is_none() && self.region.region.tile_index_at(at[0].into(), at[2].into()).is_none() {
            return Err("it is beyond the world's edge".into());
        }
        let hit = crate::body::look(&mut self.combined(), at.map(f64::from), [0.0, -1.0, 0.0], size, FAR).map_err(|e| e.to_string())?.ok_or("there is no ground under it")?;
        let pos = hit.map(|c| c as f32);
        if pos[1] >= at[1] {
            return Err("it is in something already".into());
        }
        let mut under = Vec::new();
        let below = [pos[0], pos[1] - 0.004 * size, pos[2]];
        crate::chunk::sample(&mut self.combined(), &[below], size, &mut under).map_err(|e| e.to_string())?;
        if !under[0].material.is_solid() {
            return Err(format!("it falls into {}", under[0].material.name()));
        }
        let (_, on) = self.solid_distances(&[below], size, size, &super::moves::Except::default(), &[]);
        match on.first() {
            Some(Node::Element(e)) if self.find(*e).is_none_or(|pl| !self.is_sdf_element(pl)) => Err(format!("it falls on {}", self.element_name(*e))),
            Some(Node::Terrain | Node::Element(_)) => Ok(pos),
            _ => Err("it falls on something".into()),
        }
    }

    fn born_as(&mut self, id: u32, from: &PlacedElement, el: &crate::compose::CompiledElement, (form, stock): (u16, u64), pos: [f32; 3], (who, owner): (&str, Option<&str>)) -> Result<u32, String> {
        let seed = self.seed_for(id);
        let mut params = el.definition.parameters(&from.params).map_err(|e| e.to_string())?;
        if el.definition.staged {
            params[0] = el.definition.revision(form).map_err(|e| e.to_string())? as f32;
        }
        let pl = PlacedElement {
            id,
            module: from.module.clone(),
            seed,
            pos,
            // No two stand the same way.
            yaw: (crate::scatter::mix(seed) % 4096) as f32 / 4096.0 * std::f32::consts::TAU,
            rot: None,
            scale: from.scale,
            stamp_size: from.stamp_size,
            after_edits: self.edits.len(),
            promoted: None,
            clips: Vec::new(),
            clip_limits: Vec::new(),
            local_edits: Vec::new(),
            part_edits: Vec::new(),
            author: owner.map(str::to_string),
            params,
            locked: false,
        };
        if let Some(why) = self.place_refused(who, &pl).or_else(|| self.staked_off_at(who, &pl)) {
            return Err(why);
        }
        if let Some(shape) = super::setting::Shape::of(el, pl.seed, &pl.params).map_err(|e| e.to_string())? {
            self.room_for_new(&el.name, &shape, pl.transform(), from.stamp_size)?;
        }
        // Whoever stands there, and another of its kind on the very spot, solid or not.
        let near = 0.1 * from.stamp_size.least(from.scale);
        if self.wakes.living_on(tile_of_point(pos)).any(|e| self.find(e).is_some_and(|o| len3([0, 1, 2].map(|a| o.pos[a] - pos[a])) < near)) {
            return Err("something grows there already".into());
        }
        if self.players.values().any(|b| {
            let [x, y, z] = [0, 1, 2].map(|a| b.feet[a] as f32 - pos[a]);
            (x * x + z * z).sqrt() < b.radius() + near && y < near && y + b.size > 0.0
        }) {
            return Err("someone stands there".into());
        }
        let life: Record = self.new_life(&pl, el, form, Some(stock)).map_err(|e| format!("{e:#}"))?;
        self.spawn_with_life(pl, life).map_err(|e| format!("{e:#}"))?;
        if let Some(owner) = owner {
            self.relate(Relation::owned_by(id, owner));
        }
        self.settle_relations(id);
        self.pending.mend.insert(id);
        self.pending.unsteady.insert(id);
        Ok(id)
    }
}
