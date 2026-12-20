//! Plots held while building (`WORLD_PLAN.md`, R6): a player stakes the ground about them, and until
//! a while after they last built there no one else changes anything in it without their leave.
//!
//! A stake gives its player nothing but that: what they may do in it is what the ground lets them do
//! anyway (`rules`). It keeps the others' changes out, the land's owner's too (who may end it):
//! nothing is placed or set down in it, dug, flooded or felled into it, and no one else's thing in it
//! is cut, carried, shoved, tied or taken away. All may walk through it, work its doors and sit down.
//!
//! Stakes are no part of a save, as the clock they run by is not: a world opened has none.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::action::{Action, Actor, Outcome};
use super::shared::Box3;
use super::{TICK_HZ, World};
use crate::compose::{PlacedElement, PlacementTransform};
use crate::edit::{Edit, Spare};
use crate::math::Exact;
use crate::rules::{Action as Rule, tile_of_point};

/// How long a plot is kept after anyone who may last built in it, in seconds of the world's clock.
pub const STAKED_FOR: u64 = 600;
/// How far a plot reaches to each side of its middle, in its player's heights: at least, at most, and
/// when nothing else is asked.
pub const LEAST_STAKE: f32 = 1.0;
pub const MOST_STAKE: f32 = 5.0;
pub const USUAL_STAKE: f32 = 2.5;
/// The most players one may let build in one's plot.
const MOST_GUESTS: usize = 32;

/// A plot a player holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stake {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    /// The tick of the world's clock it lapses at, if no one builds in it before.
    pub until: u64,
    /// Who else may build in it.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub guests: BTreeSet<String>,
}

fn meets(a: &Box3, b: &Box3) -> bool {
    (0..3).all(|k| a.1[k] >= b.0[k] && a.0[k] <= b.1[k])
}

impl Stake {
    pub fn is_met_by(&self, b: &Box3) -> bool {
        meets(&(self.lo, self.hi), b)
    }

    pub fn contains(&self, p: [f32; 3]) -> bool {
        self.is_met_by(&(p, p))
    }

    pub fn middle(&self) -> [f32; 3] {
        // It reaches twice as far up as down.
        [0.5 * (self.lo[0] + self.hi[0]), self.lo[1] + (self.hi[1] - self.lo[1]) / 3.0, 0.5 * (self.lo[2] + self.hi[2])]
    }

    /// How far it reaches to each side of its middle.
    pub fn half(&self) -> f32 {
        0.5 * (self.hi[0] - self.lo[0])
    }
}

impl World {
    /// The plots held now, by whose they are.
    pub fn stakes(&self) -> impl Iterator<Item = (&str, &Stake)> {
        self.stakes.iter().filter(|(_, s)| s.until > self.clock).map(|(p, s)| (p.as_str(), s))
    }

    /// The plot `player` holds, if they hold one.
    pub fn stake_of(&self, player: &str) -> Option<&Stake> {
        self.stakes.get(player).filter(|s| s.until > self.clock)
    }

    /// How long until `stake` lapses, in seconds.
    pub fn stake_left(&self, stake: &Stake) -> f32 {
        stake.until.saturating_sub(self.clock) as f32 / TICK_HZ
    }

    /// Why `who` may change nothing within `b`, if they may not: it is in another's plot.
    pub(super) fn staked_off(&self, who: &str, b: &Box3) -> Option<String> {
        self.staked_off_sparing(who, b, None)
    }

    /// `staked_off`, for an edit that leaves the box `spare` (with its blend width) as it was: a
    /// plot whose box grown by the blend is wholly in `spare` is not reached into.
    pub(super) fn staked_off_sparing(&self, who: &str, b: &Box3, spare: Option<(&Spare, f32)>) -> Option<String> {
        let (holder, _) = self.stakes().find(|(p, s)| *p != who && !s.guests.contains(who) && s.is_met_by(b) && !spare.is_some_and(|(sp, g)| sp.holds_grown(s.lo, s.hi, g)))?;
        Some(format!("{holder} is building there: it is their plot, ask them to let you"))
    }

    /// Why `who` may not sculpt the ground with `edit` at their `size`, if they may not: the rule
    /// book, or another's plot, about what it reaches less what it spares.
    pub(super) fn terrain_refused(&self, who: &str, size: f32, edit: &Edit) -> Option<String> {
        let (lo, hi) = edit.influence_bounds();
        let spare = edit.spare.as_ref().map(|sp| (sp, edit.blend));
        let check = Rule::Sculpt { lo, hi, player_size: size, is_water: edit.material == Some(crate::Material::Water) };
        if let Err(d) = self.rules.check_sparing(who, &check, self.shared(), spare) {
            return Some(d.reason);
        }
        self.staked_off_sparing(who, &(lo, hi), spare)
    }

    /// The box `edit` must leave as it was for `who` to make it, if one would do: the one plot (of
    /// the rule book's, or another's held) it reaches into from outside where they may not, grown
    /// by its blend so its fillet stays out too. `None` if it may be made as it is, or not even so
    /// (its middle in the plot, or more than one plot in the way).
    pub(super) fn spare_needed(&self, who: &str, size: f32, edit: &Edit) -> Option<Spare> {
        if edit.spare.is_some() || self.terrain_refused(who, size, edit).is_none() {
            return None;
        }
        let (lo, hi) = edit.influence_bounds();
        let mut boxes: Vec<Box3> = self.rules.plots.iter().filter(|p| p.overlaps_box(lo, hi)).map(|p| (p.lo, p.hi)).collect();
        boxes.extend(self.stakes().filter(|(p, s)| *p != who && s.is_met_by(&(lo, hi))).map(|(_, s)| (s.lo, s.hi)));
        let g = edit.blend;
        boxes.into_iter().find_map(|(blo, bhi)| {
            let sp = Spare { lo: blo.map(|v| v - g), hi: bhi.map(|v| v + g) };
            if sp.contains(edit.center) {
                return None;
            }
            let spared = Edit { spare: Some(sp), ..*edit };
            self.terrain_refused(who, size, &spared).is_none().then_some(sp)
        })
    }

    /// The same of `pl` where it stands (or would).
    pub(super) fn staked_off_at(&mut self, who: &str, pl: &PlacedElement) -> Option<String> {
        if self.stakes.is_empty() {
            return None;
        }
        let b = pl_box(self, pl);
        self.staked_off(who, &b)
    }

    /// Why `who` may not change the element `id`, if it is in another's plot. One's own thing is one's
    /// own anywhere.
    pub(super) fn staked_off_thing(&mut self, who: &str, id: u32) -> Option<String> {
        if self.stakes.is_empty() || self.owner_of(id) == Some(who) {
            return None;
        }
        let pl = self.find(id)?.clone();
        self.staked_off_at(who, &pl)
    }

    /// Why `who` may not fell `pl` along `dir`, if it would come down in another's plot: wherever it
    /// reaches as it falls its whole height that way.
    pub(super) fn staked_off_fall(&mut self, who: &str, pl: &PlacedElement, dir: [f32; 3]) -> Option<String> {
        const STEPS: usize = 16;
        let len = (dir[0] * dir[0] + dir[2] * dir[2]).sqrt();
        if self.stakes.is_empty() || len.is_nan() || len <= 1e-6 {
            return None;
        }
        let (lo, hi) = pl_box(self, pl);
        let tall = hi[1] - lo[1];
        (0..=STEPS).find_map(|i| {
            let by = tall * i as f32 / STEPS as f32;
            let off = [dir[0] / len * by, 0.0, dir[2] / len * by];
            let b = ([lo[0] + off[0], lo[1] - tall, lo[2] + off[2]], [hi[0] + off[0], hi[1], hi[2] + off[2]]);
            self.staked_off(who, &b)
        })
    }

    /// Why what `who` set falling may not fall as it does, if it may not: a piece that swept into
    /// another's plot on its way down, or that leans toward one and would go on to it (I2: a notch
    /// tips a trunk as a directed cut would, and is held to the same plots). Each fall is asked
    /// twice: the box about the piece where it began and where it came to rest, which holds its
    /// turn about an edge of up to a right angle; and, as `staked_off_fall` asks a directed cut,
    /// its whole height laid down the way it began to lean (a tip is made a few steps at a time,
    /// and the rest falls with the next actions).
    pub(super) fn fell_into_plot(&mut self, who: &str, swept: &[(u32, PlacementTransform, PlacementTransform)]) -> Option<String> {
        if !self.stakes().any(|(p, s)| p != who && !s.guests.contains(who)) {
            return None;
        }
        for &(id, from, to) in swept {
            let Some(pl) = self.find(id).cloned() else { continue };
            let Some((lo, hi)) = self.local_box(&pl) else { continue };
            let (a, b) = (super::shared::corners_box(from, lo, hi), super::shared::corners_box(to, lo, hi));
            let sweep = ([0, 1, 2].map(|k| a.0[k].least(b.0[k])), [0, 1, 2].map(|k| a.1[k].most(b.1[k])));
            let (up, leans) = (crate::compose::quat_rotate(from.rot, [0.0, 1.0, 0.0]), crate::compose::quat_rotate(to.rot, [0.0, 1.0, 0.0]));
            let mut began = pl;
            began.set_transform(from);
            let why = self.staked_off(who, &sweep).or_else(|| self.staked_off_fall(who, &began, [leans[0] - up[0], 0.0, leans[2] - up[2]]));
            if let Some(why) = why {
                return Some(format!("{} would fall into another's plot: {why}", self.element_name(id)));
            }
        }
        None
    }

    /// `Action::Stake`: the ground about `at`, `half` to each side, is the actor's plot while they
    /// build. They may hold one; a new one takes the place of the last.
    pub(super) fn stake(&mut self, actor: &Actor<'_>, at: [f32; 3], half: f32) -> Outcome {
        let size = actor.body.size;
        if !at.iter().all(|c| c.is_finite()) || !half.is_finite() {
            return Outcome::Denied("no plot can be there".into());
        }
        let half = half.clamp(LEAST_STAKE * size, MOST_STAKE * size);
        let feet = actor.body.feet.map(|c| c as f32);
        let (dx, dz) = (at[0] - feet[0], at[2] - feet[2]);
        if (dx * dx + dz * dz).sqrt() > half + actor.body.reach_distance() || (at[1] - feet[1]).abs() > half {
            return Outcome::Denied("stand where you mean to build: a plot is held about oneself".into());
        }
        let b = ([at[0] - half, at[1] - half, at[2] - half], [at[0] + half, at[1] + 2.0 * half, at[2] + half]);
        // All of it must be ground they may build on.
        for (x, z) in [(at[0], at[2]), (b.0[0], b.0[2]), (b.1[0], b.0[2]), (b.0[0], b.1[2]), (b.1[0], b.1[2])] {
            if let Err(denial) = self.check_rule(actor.id, &Rule::PlaceElement { at: [x, at[1], z], player_size: size }) {
                return Outcome::Denied(denial.reason);
            }
        }
        if let Some(plot) = self.rules.plots.iter().find(|p| !p.owners.is_empty() && !p.is_owner(actor.id) && !p.is_member(actor.id) && p.overlaps_box(b.0, b.1)) {
            return Outcome::Denied(format!("plot \"{}\" is someone else's", plot.name));
        }
        if let Some((holder, _)) = self.stakes().find(|(p, s)| *p != actor.id && s.is_met_by(&b)) {
            return Outcome::Denied(format!("{holder} holds a plot there: plots do not overlap"));
        }
        // No one is kept from what they built.
        let others: Vec<PlacedElement> = self.placed.iter().filter(|p| !self.is_held(p.id) && self.owner_of(p.id).is_some_and(|o| o != actor.id)).cloned().collect();
        for pl in others {
            if meets(&pl_box(self, &pl), &b) {
                let whose = self.owner_of(pl.id).unwrap_or_default().to_string();
                return Outcome::Denied(format!("{whose}'s {} stands there: no plot is held about another's things", self.element_name(pl.id)));
            }
        }
        let guests = self.stake_of(actor.id).map(|s| s.guests.clone()).unwrap_or_default();
        self.stakes.insert(actor.id.to_string(), Stake { lo: b.0, hi: b.1, until: self.clock + staked_ticks(), guests });
        Outcome::Done(self.summary(format!("your plot, {} wide: no one else builds in it until {} minutes after you last do", crate::laws::length(2.0 * half), STAKED_FOR / 60)))
    }

    /// `Action::Unstake`: the actor's plot let go, or another's on land the actor owns.
    pub(super) fn unstake(&mut self, actor: &Actor<'_>, whose: Option<&str>) -> Outcome {
        let who = whose.unwrap_or(actor.id);
        let Some(stake) = self.stake_of(who) else {
            return Outcome::Unchanged(if who == actor.id { "you hold no plot".into() } else { format!("{who} holds no plot") });
        };
        if who != actor.id {
            let land = self.rules.area_policy(tile_of_point(stake.middle()));
            if !land.is_some_and(|a| a.owners.iter().any(|o| o == actor.id)) {
                return Outcome::Denied(format!("it is {who}'s plot: only they, or whoever owns the land, may end it"));
            }
        }
        self.stakes.remove(who);
        Outcome::Done(self.summary(if who == actor.id { "your plot is let go".to_string() } else { format!("{who}'s plot is ended") }))
    }

    /// `Action::Welcome`: `who` may build in the actor's plot, or may no longer.
    pub(super) fn welcome(&mut self, actor: &Actor<'_>, who: &str, may: bool) -> Outcome {
        if self.stake_of(actor.id).is_none() {
            return Outcome::Denied("you hold no plot to let anyone into".into());
        }
        if who == actor.id {
            return Outcome::Unchanged("it is your own plot".into());
        }
        if may && !self.players.contains_key(who) {
            return Outcome::Denied("there is no such player here".into());
        }
        let stake = self.stakes.get_mut(actor.id).expect("the one just found");
        if may && stake.guests.len() >= MOST_GUESTS && !stake.guests.contains(who) {
            return Outcome::Denied(format!("{MOST_GUESTS} may build in your plot already"));
        }
        let changed = if may { stake.guests.insert(who.to_string()) } else { stake.guests.remove(who) };
        match (changed, may) {
            (true, true) => Outcome::Done(self.summary(format!("{who} may build in your plot"))),
            (true, false) => Outcome::Done(self.summary(format!("{who} may no longer build in your plot"))),
            (false, true) => Outcome::Unchanged(format!("{who} may build in your plot already")),
            (false, false) => Outcome::Unchanged(format!("{who} could not build in your plot")),
        }
    }

    /// `who` built something, standing at `feet`: a plot about there that they may build in is kept
    /// for as long again.
    pub(super) fn keep_stakes(&mut self, who: &str, feet: [f64; 3]) {
        let until = self.clock + staked_ticks();
        for (holder, s) in &mut self.stakes {
            let near = |k: usize| feet[k] as f32 >= s.lo[k] - s.half() && feet[k] as f32 <= s.hi[k] + s.half();
            if s.until > self.clock && (holder == who || s.guests.contains(who)) && (0..3).all(near) {
                s.until = until;
            }
        }
    }

    /// Those that have lapsed are gone.
    pub(super) fn lapse_stakes(&mut self) {
        let clock = self.clock;
        self.stakes.retain(|_, s| s.until > clock);
    }
}

fn staked_ticks() -> u64 {
    STAKED_FOR * TICK_HZ.most(1.0) as u64
}

/// The box round `pl`, or the point it stands at.
fn pl_box(world: &mut World, pl: &PlacedElement) -> Box3 {
    world.placed_box(pl).unwrap_or((pl.pos, pl.pos))
}

/// A player's own plot, staked about where they stand: `half` to each side, or the usual.
pub fn stake_at(body: &crate::body::Body, half: Option<f32>) -> Action {
    Action::Stake { at: body.feet.map(|c| c as f32), half: half.unwrap_or(USUAL_STAKE * body.size) }
}
