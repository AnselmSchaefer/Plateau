//! Fire (ISLAND_PLAN.md, I5). What is of wood, leaves, grass or moss burns, whoever made it; nothing
//! else does, the ground neither.
//!
//! - **It catches** once it has taken in enough flame: a leaf sooner than a trunk, a thin thing sooner
//!   than a thick one, and never while it is wet, half in water or doused. Out of the flame it cools,
//!   four times as slowly.
//! - **It burns away** by what there is of it, the larger the longer, and is lighter for it. Once all
//!   that burns of it is burnt it is gone, or stands on as what of it does not burn; what rested on it
//!   falls.
//! - **It spreads** to what it touches, a hand beside it and further above it.
//! - **It goes out** under water, or doused.
//!
//! **Whose is what it harms**: a fire keeps who set it, and does nothing to a thing they might not take
//! away themselves, by the rule book, the land, its owner's lock and what others have on it (`World::
//! may_take_away`), asked as it catches and again as it goes. So another's tile stops it at its border.
//!
//! It goes on by itself, on the world's clock: `Action::Works`, each burning thing at its own turn.
//! Like fuel burnt, nothing of it is undone. What it does is in the thing's `Condition`, and saved.

use super::World;
use super::action::{Outcome, Summary};
use super::condition::{Condition, Fire, Heat};
use super::works::beats;
use crate::cut::mass_by_material;
use crate::math::{self, Exact, len3, sub3};
use super::works::WOOD_BURNS;
use crate::physics::catches;
use crate::graph::Node;
use crate::{LARGEST, Material, SMALLEST};

/// How often a fire goes on (ticks), each at its own turn, and the most that do in one tick.
const BEAT: u32 = 30;
const AT_ONCE: usize = 16;
/// How far its flames reach beside it, and above it (metres).
const BESIDE: f32 = 0.15;
const ABOVE: f32 = 0.6;
/// What burns of a kilogram each second; of more, by its surface. A log of a kilogram so burns a
/// minute and a half, a tree of a ton a quarter of an hour: some fifty times as fast as it would.
const BURNS: f32 = 0.01;
const TOO_FAST: f32 = 50.0;
/// How much of what a fire gives warms what is about it, how much a square metre has to be given for a
/// degree more (watts), and the most degrees.
const SHINES: f32 = 0.3;
const A_DEGREE: f32 = 10.0;
const WARMEST: f32 = 60.0;
/// How many times as long as it was heated a thing takes to cool.
const COOLS: u64 = 4;
/// How long what is doused stays wet (ticks).
const STAYS_WET: u64 = 3600;

/// What has been burnt or is left to, in kilograms.
fn kg(mg: u64) -> f32 {
    mg as f32 * 1e-6
}

impl World {
    /// Whether the element `id` burns, and how much of what of it could is left to, 0 to 1.
    pub fn burning(&self, id: u32) -> Option<f32> {
        let c = self.conditions.get(id)?;
        let left = c.fire.as_ref()?.left;
        Some(left as f32 / (left + c.burnt).max(1) as f32)
    }

    /// Everything that burns, in order.
    pub fn fires(&self) -> impl Iterator<Item = u32> + '_ {
        self.conditions.burning()
    }

    pub(super) fn due_fires(&self, ticks: u32) -> Vec<u32> {
        self.conditions.burning().filter(|&id| beats(id, self.clock, ticks, BEAT)).take(AT_ONCE).collect()
    }

    /// How many degrees warmer what burns about `at` makes it there.
    pub(super) fn warmed_by_fires(&self, at: [f32; 3]) -> f32 {
        let mut more = 0.0f32;
        for id in self.conditions.burning() {
            let (Some(pl), Some(fire)) = (self.find(id), self.conditions.get(id).and_then(|c| c.fire.as_ref())) else { continue };
            let far = len3(sub3(pl.pos, at));
            if far <= super::senses::NEAR {
                let watts = kg(fire.rate) * super::TICK_HZ / BEAT as f32 * WOOD_BURNS / TOO_FAST;
                more += SHINES * watts / (4.0 * std::f32::consts::PI * far.most(0.5) * far.most(0.5)) / A_DEGREE;
            }
        }
        more.least(WARMEST)
    }

    /// What of the element `id` can burn and has not (milligrams), and how long it takes to catch.
    fn can_burn(&self, id: u32) -> Option<(u64, u32)> {
        let p = self.runtime.physics_of(id)?;
        let of = |m: &Material| p.material_mask >> *m as u16 & 1 == 1;
        let soonest = Material::ALL.iter().filter(|m| of(m)).filter_map(|&m| catches(m)).min()?;
        let all = if Material::ALL.iter().filter(|m| of(m)).all(|&m| catches(m).is_some()) {
            p.world_mass_kg
        } else {
            let scale = self.find(id)?.scale;
            mass_by_material(self.runtime.local_scene_of(id)?, scale).into_iter().filter(|(m, _)| catches(*m).is_some()).map(|(_, kg)| kg).sum()
        };
        let burnt = self.conditions.get(id).map_or(0, |c| c.burnt);
        let left = ((all.most(0.0) * 1e6) as u64).saturating_sub(burnt);
        (left > 0).then_some((left, ((soonest as f32 * p.world_span.clamp(0.02, 1.0)) as u32).max(1)))
    }

    /// Whether the element `id` is too wet to burn: doused not long ago, or half of it in water.
    fn is_wet(&mut self, id: u32) -> bool {
        if self.conditions.get(id).is_some_and(|c| c.wet > self.clock) {
            return true;
        }
        let (Some(tf), Some((points, _))) = (self.find(id).map(|p| p.transform()), self.body_points(id)) else { return false };
        // Enough of them to say half.
        let every = points.len().div_ceil(64).max(1);
        let pts: Vec<[f32; 3]> = points.iter().step_by(every).map(|&p| tf.local_to_world_point(p)).collect();
        let mut out = Vec::new();
        let mut marked = crate::compose::Marked { skip: &[id], water: true, who: Vec::new() };
        if self.region.sample_marked(&pts, 1.0, &mut out, &mut marked).is_err() {
            return false;
        }
        let under = out.iter().filter(|a| a.material == Material::Water && a.distance < 0.0).count();
        2 * under >= pts.len().max(1)
    }

    /// A flame of `by`'s held to the element `id` for `ticks`: whether it burns now, or why it takes
    /// nothing of it.
    fn heat(&mut self, by: &str, id: u32, ticks: u32) -> Result<bool, String> {
        let name = self.element_name(id);
        if self.burning(id).is_some() {
            return Err(format!("{name} burns already"));
        }
        let Some((left, takes)) = self.can_burn(id) else {
            let was = self.conditions.get(id).is_some_and(|c| c.burnt > 0);
            return Err(if was { format!("there is nothing left of {name} that burns") } else { format!("{name} does not burn") });
        };
        let at = self.find(id).ok_or("it is gone")?.pos;
        self.may_take_away(by, id, at)?;
        if self.is_wet(id) {
            if self.conditions.get(id).is_some_and(|c| c.heat.is_some()) {
                self.conditions.change(id, |c| c.heat = None);
                self.dirty = true;
            }
            return Err(format!("{name} is wet: it does not catch"));
        }
        let now = self.clock;
        let had = self.conditions.get(id).and_then(|c| c.heat).map_or(0, |h| h.taken.saturating_sub(u32::try_from((now - h.at.min(now)) / COOLS).unwrap_or(u32::MAX)));
        let taken = had.saturating_add(ticks);
        let burns = taken >= takes;
        self.conditions.change(id, |c| {
            if burns {
                let a_beat = BURNS * math::pow(kg(left), 2.0 / 3.0) * BEAT as f32 / super::TICK_HZ;
                (c.heat, c.fire) = (None, Some(Fire { by: by.to_string(), left, rate: ((a_beat * 1e6) as u64).max(1) }));
            } else {
                c.heat = Some(Heat { taken, at: now });
            }
        });
        self.dirty = true;
        Ok(burns)
    }

    /// A stroke with a flame at the element `id` (`tools`).
    pub(super) fn kindle(&mut self, by: &str, id: u32, ticks: u32) -> Outcome {
        match self.heat(by, id, ticks) {
            Err(why) => Outcome::Denied(why),
            Ok(burns) => {
                let name = self.element_name(id);
                Outcome::Done(self.summary(if burns { format!("{name} burns") } else { format!("{name} grows hot") }))
            }
        }
    }

    /// A stroke with what `piece` holds of water at the element `id`: it is out, and wet. At water,
    /// `piece` is filled.
    pub(super) fn douse(&mut self, piece: u32, id: Option<u32>, at: Material) -> Outcome {
        let name = self.element_name(piece);
        let full = self.conditions.get(piece).is_some_and(|c| c.filled);
        if at == Material::Water && !full {
            self.conditions.change(piece, |c| c.filled = true);
            self.dirty = true;
            return Outcome::Done(self.summary(format!("{name} is full of water")));
        }
        let Some(id) = id else { return Outcome::Denied(if full { "there is nothing to douse here".into() } else { format!("{name} is empty: dip it in water") }) };
        if !full {
            return Outcome::Denied(format!("{name} is empty: dip it in water"));
        }
        self.conditions.change(piece, |c| c.filled = false);
        let burnt = self.burning(id).is_some();
        let until = self.clock.saturating_add(STAYS_WET);
        self.conditions.change(id, |c| (c.fire, c.heat, c.wet) = (None, None, until));
        self.dirty = true;
        let what = self.element_name(id);
        Outcome::Done(self.summary(if burnt { format!("{what} is out") } else { format!("{what} is wet") }))
    }

    /// One beat of the fire of the element `id`.
    pub(super) fn burn_on(&mut self, id: u32, summary: &mut Summary) {
        let Some(fire) = self.conditions.get(id).and_then(|c| c.fire.clone()) else { return };
        self.dirty = true;
        if self.is_wet(id) {
            self.conditions.change(id, |c| c.fire = None);
            return;
        }
        for e in self.in_the_flames(id) {
            // What it may not harm, or what is wet, it leaves.
            let _ = self.heat(&fire.by, e, BEAT);
        }
        let burns = fire.rate.min(fire.left);
        self.conditions.change(id, |c| {
            c.burnt += burns;
            c.fire = (burns < fire.left).then(|| Fire { left: fire.left - burns, ..fire.clone() });
        });
        if burns < fire.left {
            return;
        }
        // All of it that burns has: it is gone, unless there is more to it.
        let whole = self.runtime.physics_of(id).map_or(0.0, |p| p.world_mass_kg);
        let burnt = self.conditions.get(id).map_or(0, |c| c.burnt);
        let Some(at) = self.find(id).map(|p| p.pos).filter(|_| kg(burnt) >= 0.9 * whole) else { return };
        let (name, owner) = (self.element_name(id), self.owner_of(id).map(str::to_string));
        if self.take_away(&fire.by, id, at).is_ok() {
            summary.removed.push(id);
            if let Some(player) = owner {
                self.changes.told.push(super::Told { player, owner: id, impulse: [0.0; 3], said: Some(format!("{name} has burnt away")) });
            }
        }
    }

    /// The placed elements the flames of the element `id` reach, in order.
    fn in_the_flames(&mut self, id: u32) -> Vec<u32> {
        let (Some(tf), Some((points, _)), Some((lo, hi))) = (self.find(id).map(|p| p.transform()), self.body_points(id), self.world_box(id)) else { return Vec::new() };
        let lo = lo.map(|c| c - BESIDE);
        let hi = [hi[0] + BESIDE, hi[1] + ABOVE, hi[2] + BESIDE];
        let mut near = self.scene.solid_placed_overlapping(lo, hi);
        near.sort_unstable();
        near.dedup();
        near.retain(|&e| e != id && self.burning(e).is_none() && self.can_burn(e).is_some());
        if near.is_empty() {
            return near;
        }
        let every = points.len().div_ceil(256).max(1);
        let beside: Vec<[f32; 3]> = points.iter().step_by(every).map(|&p| tf.local_to_world_point(p)).collect();
        // As far above each as beside it, up to the flames' tips.
        let steps = (ABOVE / (2.0 * BESIDE)).ceil() as usize;
        let pts: Vec<[f32; 3]> = (0..=steps).flat_map(|k| beside.iter().map(move |p| [p[0], p[1] + k as f32 * (ABOVE - BESIDE) / steps as f32, p[2]])).collect();
        let size = self.span_of(super::moves::Mover::Element(id)).clamp(SMALLEST, LARGEST);
        near.retain(|&e| self.node_distances(&Node::Element(e), &pts, size, 4.0 * BESIDE).iter().any(|&d| d <= BESIDE));
        near
    }

    /// What was so of the element `from`, now gone, is so of each of `pieces` it was cut into, by how
    /// much of it each is: what is burnt, and what still burns.
    pub(super) fn share_condition(&mut self, from: u32, pieces: [u32; 2]) {
        let Some(was) = self.history.gone_conditions.get(from).filter(|c| c.burnt > 0 || c.fire.is_some() || c.wet > 0).cloned() else { return };
        let mass = pieces.map(|p| self.runtime.physics_of(p).map_or(0.0, |p| p.world_mass_kg));
        let all = (mass[0] + mass[1]).most(1e-9);
        for (piece, m) in pieces.into_iter().zip(mass) {
            let of = |mg: u64| (mg as f64 * f64::from(m / all)) as u64;
            let fire = was.fire.as_ref().map(|f| Fire { left: of(f.left).max(1), rate: of(f.rate).max(1), by: f.by.clone() });
            self.conditions.set(piece, Condition { burnt: of(was.burnt), fire, wet: was.wet, ..Condition::default() });
        }
    }
}
