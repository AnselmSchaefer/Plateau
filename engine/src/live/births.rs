//! Seeding (ISLAND_PLAN.md, I5): what lives and grows may let children go, each a thing of its own of
//! the same module, and the world bounds what a family may ever come to.
//!
//! - **A reserve first.** A parent earns a hundred a second in full light on wet ground, and less with
//!   less of either, up to what its module says it holds. What its child costs is spent only for one
//!   that came to stand: a refused one costs nothing.
//! - **Where it may.** On earth with room about it, within the family's spread of its first, on land
//!   where the parent's owner might place a thing, out of every route. Asked as it happens: whose the
//!   parent is by then, what the rule book then says.
//! - **How many.** So many born on a tile, so many of a family, and their rooms (`room`), each counted
//!   whole from the day it is planted, over at most a share of a tile: the rest is the players'.
//!   Cutting, moving or giving one away changes no count but its own.
//! - **In turn.** Births come in the order of the wakes that ask for them. Of two families reaching
//!   for one place the earlier wake has it, on every replica alike.
//!
//! In a world several play in, nothing seeds by itself unless the rule book says so (`seeding 1`).

use serde::{Deserialize, Serialize};

use super::World;
use super::lives::{Ended, Record};
use crate::compose::PlacedElement;
use crate::math::Exact;
use crate::physics::material_props;
use crate::rules::{Action as Rule, tile_of_point};
use crate::wasm::life::Birth;
use crate::workings::Seeding;
use crate::{Region, WIDTH};

/// The most births one tick of the clock lets happen: the rest of what would be born waits, unspent.
pub const BIRTHS_PER_TICK: u32 = 4;
/// How far above and below where a child was let go the ground is looked for, in parts of its reach.
const DROP: f32 = 1.5;

/// Which family a seeding thing is of: its first, where that was planted, and how far from there any
/// of them may stand. Kept from the first to every descendant, and never widened.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Family {
    pub first: u32,
    pub at: [f32; 2],
    pub spread: f32,
    /// How many births from the first: 0 for the first itself.
    pub generation: u32,
}

impl Family {
    pub(super) fn begun_by(pl: &PlacedElement, seeding: Seeding) -> Family {
        Family { first: pl.id, at: [pl.pos[0], pl.pos[2]], spread: seeding.spread * pl.scale, generation: 0 }
    }

    pub(super) fn holds(&self, p: [f32; 3]) -> bool {
        let d = [p[0] - self.at[0], p[2] - self.at[1]];
        d[0] * d[0] + d[1] * d[1] <= self.spread * self.spread
    }

    pub(crate) fn check(&self, id: u32) -> bool {
        self.first != 0 && self.at.iter().all(|v| v.is_finite()) && self.spread.is_finite() && self.spread > 0.0 && (self.generation == 0) == (self.first == id)
    }
}

/// What has been grown from seed on a tile: how many, and the square metres their rooms cover.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grove {
    pub count: u32,
    pub covers: f32,
}

/// A child found to have a place, ready to be put there.
pub(super) struct Born {
    pl: PlacedElement,
    record: Record,
    owner: Option<String>,
}

impl World {
    /// Whether what lives may seed by itself here now.
    pub fn seeds_itself(&self) -> bool {
        self.rules.seeding.map_or(!self.shared(), |n| n > 0)
    }

    /// The square metres of `tile` the room of `id` covers: its rectangle, each side out to the
    /// centimetre.
    fn footprint_on(pos: [f32; 3], room: &super::room::Room, tile: [i32; 2]) -> f32 {
        let [lo, hi] = room;
        let mut area = 1.0;
        for (k, a) in [0usize, 2].into_iter().enumerate() {
            let from = ((pos[a] + lo[a]) * 100.0).floor() / 100.0;
            let to = ((pos[a] + hi[a]) * 100.0).ceil() / 100.0;
            let (t0, t1) = (tile[k] as f32 * WIDTH, (tile[k] + 1) as f32 * WIDTH);
            area *= (to.least(t1) - from.most(t0)).most(0.0);
        }
        area
    }

    /// What was grown from seed on `tile` and lives.
    pub fn grove_on(&self, tile: [i32; 2]) -> Grove {
        let mut out = Grove::default();
        for (id, r) in &self.lives.records {
            let (Some(f), Some(room), Some(pl)) = (r.family, r.room, self.find(*id)) else { continue };
            if f.generation == 0 || r.ended.is_some() {
                continue;
            }
            let covers = Self::footprint_on(pl.pos, &room, tile);
            if covers > 0.0 {
                out.count += u32::from(tile_of_point(pl.pos) == tile);
                out.covers += covers;
            }
        }
        out
    }

    /// The living of the family that began with `first`, in order of id.
    pub fn family_of(&self, first: u32) -> Vec<u32> {
        self.lives.records.iter().filter(|(id, r)| r.ended.is_none() && r.family.is_some_and(|f| f.first == first) && self.find(**id).is_some()).map(|(id, _)| *id).collect()
    }

    /// Why the last child of `id` that came to nothing did, since the world was opened: to be read, no
    /// part of the world.
    pub fn unborn(&self, id: u32) -> Option<&str> {
        self.unborn.get(&id).map(String::as_str)
    }

    /// What the reserve of a living thing `pl` has become by `tick`, `since` it was last told, holding
    /// `stock` then.
    pub(super) fn earned(&self, pl: &PlacedElement, seeding: Seeding, stock: u64, since: u64, tick: u64) -> crate::Result<u64> {
        let seconds = tick.saturating_sub(since) / 60;
        if seconds == 0 || stock >= seeding.holds {
            return Ok(stock.min(seeding.holds));
        }
        let at = [pl.pos[0], pl.pos[1] + 0.1 * pl.scale, pl.pos[2]];
        let share = self.light_at(pl.id, at)? * self.moisture_at(pl.id, pl.pos)?;
        // In whole hundredths of a second's best, so nothing is lost by looking often.
        let earns = seconds.saturating_mul((share * 100.0) as u64);
        Ok(stock.saturating_add(earns).min(seeding.holds))
    }

    /// The children of `parent` that came to stand, and what of its stock those that did not give back.
    pub(super) fn bear(&mut self, parent: u32, seeding: Seeding, births: &[Birth]) -> (Vec<u32>, u64) {
        let (mut born, mut back) = (Vec::new(), 0u64);
        for (k, birth) in births.iter().enumerate() {
            let made = if self.births_this_tick >= BIRTHS_PER_TICK { Err("too much is being born at once".to_string()) } else { self.plan_birth(parent, birth, k as u64) };
            match made {
                Ok(child) => {
                    self.births_this_tick += 1;
                    match self.commit_birth(child) {
                        Ok(id) => born.push(id),
                        Err(why) => {
                            back += seeding.costs + birth.stock;
                            self.unborn.insert(parent, why);
                        }
                    }
                }
                Err(why) => {
                    back += seeding.costs + birth.stock;
                    self.unborn.insert(parent, why);
                }
            }
        }
        (born, back)
    }

    fn plan_birth(&mut self, parent: u32, birth: &Birth, nth: u64) -> Result<Born, String> {
        let from = self.find(parent).cloned().ok_or("its parent is gone")?;
        let record = self.life(parent).cloned().ok_or("its parent lives no longer")?;
        let family = record.family.ok_or("it is of no family")?;
        let owner = self.owner_of(parent).map(str::to_string);
        if !self.seeds_itself() {
            return Err("nothing seeds by itself in this world".into());
        }
        let name = self.element_name(parent);
        let el = self.catalog.get(&from.module).cloned().ok_or("its module is gone")?;
        let tf = from.transform();
        let mut at = tf.local_to_world_point(birth.at);
        if !at.iter().all(|v| v.is_finite()) || !family.holds(at) {
            return Err(format!("farther from the first {name} than its family spreads"));
        }
        // Onto the ground under it: earth, dry.
        let drop = (DROP * from.scale).most(0.2);
        let top = at[1].most(from.pos[1]) + drop;
        let size = from.stamp_size.clamp(crate::SMALLEST, crate::LARGEST);
        at[1] = self.ground_below(&[[at[0], top, at[2]]], 3.0 * drop + top - from.pos[1], size, &[])[0].ok_or("there is no ground there")?;
        let mut out = Vec::new();
        self.region.sample(&[[at[0], at[1] - 0.02 * size, at[2]], [at[0], at[1] + 0.02 * size, at[2]]], size, &mut out).map_err(|e| format!("{e:#}"))?;
        if !material_props(out[0].material).earthy || out[1].material == crate::Material::Water {
            return Err("it fell on no earth it could root in".into());
        }
        let mut pl = PlacedElement {
            id: 0,
            seed: crate::math::mix(from.seed ^ self.clock.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ nth),
            pos: at,
            yaw: from.yaw,
            rot: None,
            after_edits: self.edits.len(),
            promoted: None,
            clips: Vec::new(),
            clip_limits: Vec::new(),
            local_edits: Vec::new(),
            locked: false,
            ..from.clone()
        };
        let revision = el.definition.revision(birth.form).map_err(|e| format!("{e:#}"))?;
        pl.params[0] = revision as f32;
        // Whose it would be may place it there, as the rule book and every plot now stand.
        let who = owner.clone().unwrap_or_default();
        self.check_rule(&who, &Rule::PlaceElement { at, player_size: from.stamp_size }).map_err(|d| d.reason)?;
        if let Some(why) = self.staked_off_at(&who, &pl).or_else(|| self.place_refused(&who, &pl)) {
            return Err(why);
        }
        let mut record = self.new_life(&pl, &el, birth.form, birth.stock).map_err(|e| format!("{e:#}"))?;
        record.family = Some(Family { generation: family.generation + 1, ..family });
        let room = record.room.ok_or("it has no room to grow in")?;
        self.room_among(&pl, &room, family.first)?;
        Ok(Born { pl, record, owner })
    }

    /// Whether what would be born as `pl`, with `room`, has a place among what is there, or why not.
    fn room_among(&mut self, pl: &PlacedElement, room: &super::room::Room, first: u32) -> Result<(), String> {
        let most = self.rules.family.unwrap_or(crate::rules::USUAL_FAMILY);
        if self.family_of(first).len() as u32 >= most {
            return Err(format!("its family is {most} already, as many as this world lets one be"));
        }
        let most = self.rules.grove.unwrap_or(crate::rules::USUAL_GROVE);
        let share = self.rules.grove_room.unwrap_or(crate::rules::USUAL_GROVE_ROOM).min(100) as f32 / 100.0;
        let [lo, hi] = room;
        let here = tile_of_point(pl.pos);
        for tile in crate::rules::tiles_touched([0, 1, 2].map(|a| pl.pos[a] + lo[a]), [0, 1, 2].map(|a| pl.pos[a] + hi[a])) {
            let grove = self.grove_on(tile);
            if tile == here && grove.count >= most {
                return Err(format!("{most} things grown from seed stand on this tile already, as many as it holds"));
            }
            if grove.covers + Self::footprint_on(pl.pos, room, tile) > share * WIDTH * WIDTH {
                return Err(format!("what is grown from seed covers {:.0} hundredths of the tile already: the rest is the players'", share * 100.0));
            }
        }
        // As far from the next living thing as half its own room is wide.
        let apart = 0.25 * (hi[0] - lo[0]).most(hi[2] - lo[2]);
        for id in self.lives.records.keys() {
            let Some(other) = self.find(*id) else { continue };
            let d = [other.pos[0] - pl.pos[0], other.pos[2] - pl.pos[2]];
            if d[0] * d[0] + d[1] * d[1] < apart * apart && (other.pos[1] - pl.pos[1]).abs() < hi[1].most(1.0) {
                return Err(format!("{} stands there already", self.element_name(*id)));
            }
        }
        // Clear of whatever is solid, and of whoever stands there, above the ground.
        let r = 0.1 * pl.scale;
        if self.occupied(0, [pl.pos[0] - r, pl.pos[1] + 0.05 * pl.scale, pl.pos[2] - r], [pl.pos[0] + r, pl.pos[1] + 0.4 * pl.scale, pl.pos[2] + r]) {
            return Err("something is in the way there".into());
        }
        Ok(())
    }

    fn commit_birth(&mut self, child: Born) -> Result<u32, String> {
        let Born { mut pl, record, owner } = child;
        let id = self.alloc_id();
        pl.id = id;
        pl.author = owner.clone();
        if let Err(e) = self.spawn_placed_fragment(pl, None) {
            self.next_id = id;
            return Err(format!("{e:#}"));
        }
        self.commit_life(id, record);
        if let Some(owner) = owner {
            self.relate(crate::graph::Relation::owned_by(id, &owner));
        }
        self.settle_relations(id);
        Ok(id)
    }

    /// Everything that has come to its end (`Seeding::ends`), gone back into the ground.
    pub(super) fn bury_withered(&mut self) -> Vec<u32> {
        let gone: Vec<u32> = self.lives.records.iter().filter(|(id, r)| r.ended == Some(Ended::Withered) && self.find(**id).is_some()).map(|(id, _)| *id).collect();
        for &id in &gone {
            self.use_up(id);
        }
        gone
    }
}
