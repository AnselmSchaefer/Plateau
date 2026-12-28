//! Plots held while building (`WORLD_PLAN.md`, R6): a player stakes the ground about them, and until
//! a while after they last built there no one else changes anything in it without their leave.
//!
//! A stake gives its player nothing but that: what they may do in it is what the ground lets them do
//! anyway (`rules`). It keeps the others' changes out, the land's owner's too (who may end it):
//! nothing is placed or set down in it, dug, flooded or felled into it, and no one else's thing in it
//! is cut, carried, shoved, tied or taken away. All may walk through it, work its doors and sit down.
//!
//! A plot is held for a while, or for good (`Action::Fence`): then until its player lets it go, or
//! whoever owns the land ends it. One is held for a while at a time, and a few for good. A save keeps
//! both, with who may build in them; the world's clock, kept too, runs on for the first.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::action::{Action, Actor, Outcome};
use super::shared::Box3;
use super::{TICK_HZ, World};
use crate::compose::PlacedElement;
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
/// The most plots one player holds for good.
pub const MOST_FENCED: usize = 4;
/// The most players one may let build in one's plot.
pub(crate) const MOST_GUESTS: usize = 32;

/// A plot a player holds.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stake {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    /// The tick of the world's clock it lapses at, if no one builds in it before; none, held for good.
    pub until: Option<u64>,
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

    pub fn is_for_good(&self) -> bool {
        self.until.is_none()
    }

    /// Whether it is still held at the tick `clock`.
    fn stands(&self, clock: u64) -> bool {
        self.until.is_none_or(|until| until > clock)
    }

    /// Whether it can be: a box of ground of numbers, and no more guests than there may be.
    pub(crate) fn is_sound(&self) -> bool {
        self.lo.iter().chain(&self.hi).all(|c| c.is_finite()) && (0..3).all(|k| self.lo[k] < self.hi[k]) && self.guests.len() <= MOST_GUESTS
    }

    /// How far it reaches to each side of its middle.
    pub fn half(&self) -> f32 {
        0.5 * (self.hi[0] - self.lo[0])
    }
}

impl World {
    /// The plots held now, by whose they are.
    pub fn stakes(&self) -> impl Iterator<Item = (&str, &Stake)> {
        self.stakes.iter().flat_map(|(p, all)| all.iter().map(move |s| (p.as_str(), s))).filter(|(_, s)| s.stands(self.clock))
    }

    /// The plots `player` holds.
    pub fn stakes_of<'a>(&'a self, player: &str) -> impl Iterator<Item = &'a Stake> + use<'a> {
        self.stakes.get(player).into_iter().flatten().filter(|s| s.stands(self.clock))
    }

    /// The plot `player` holds for a while, if they hold one.
    pub fn stake_of(&self, player: &str) -> Option<&Stake> {
        self.stakes_of(player).find(|s| !s.is_for_good())
    }

    /// The plot of `player`'s that is meant by one who stands at `feet`: the one they stand in, else
    /// the one held for a while.
    pub fn stake_meant(&self, player: &str, feet: [f64; 3]) -> Option<&Stake> {
        let at = feet.map(|c| c as f32);
        self.stakes_of(player).find(|s| s.contains(at)).or_else(|| self.stake_of(player))
    }

    /// How long until `stake` lapses, in seconds; none, held for good.
    pub fn stake_left(&self, stake: &Stake) -> Option<f32> {
        stake.until.map(|until| until.saturating_sub(self.clock) as f32 / TICK_HZ)
    }

    /// `stake_meant`, to change.
    fn stake_meant_mut(&mut self, player: &str, feet: [f64; 3]) -> Option<&mut Stake> {
        let meant = self.stake_meant(player, feet)?.clone();
        self.stakes.get_mut(player)?.iter_mut().find(|s| **s == meant)
    }

    /// `player` no longer holds `stake`.
    fn drop_stake(&mut self, player: &str, stake: &Stake) {
        if let Some(all) = self.stakes.get_mut(player) {
            all.retain(|s| s != stake);
        }
        self.stakes.retain(|_, all| !all.is_empty());
        self.dirty = true;
    }

    /// Why `who` may change nothing within `b`, if they may not: it is in another's plot.
    pub(super) fn staked_off(&self, who: &str, b: &Box3) -> Option<String> {
        self.staked_off_sparing(who, b, None)
    }

    /// `staked_off`, for an edit that leaves the box `spare` (with its blend width) as it was: a
    /// plot whose box grown by the blend is wholly in `spare` is not reached into.
    pub(super) fn staked_off_sparing(&self, who: &str, b: &Box3, spare: Option<(&Spare, f32)>) -> Option<String> {
        let (holder, stake) = self.stakes().find(|(p, s)| *p != who && !s.guests.contains(who) && s.is_met_by(b) && !spare.is_some_and(|(sp, g)| sp.holds_grown(s.lo, s.hi, g)))?;
        let how = if stake.is_for_good() { "that ground is fenced" } else { "someone is building there" };
        Some(format!("{how}: it is {holder}'s plot, ask them to let you"))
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

    /// A fall occupies space as a growing solid does. A role on one tile
    /// does not grant the same rights across its border.
    pub(super) fn fall_refused(&self, who: &str, size: f32, (lo, hi): Box3) -> Option<String> {
        self.staked_off(who, &(lo, hi)).or_else(|| {
            self.check_rule(who, &Rule::GrowElement { lo, hi, player_size: size }).err().map(|d| d.reason)
        })
    }

    /// `Action::Stake`: the ground about `at`, `half` to each side, is the actor's plot while they
    /// build. They may hold one so; a new one takes the place of the last. About a plot they hold for
    /// good, that one is staked again, and stays theirs for good.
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
        let last = self.stakes_of(actor.id).find(|s| s.is_for_good() && s.contains(at)).or_else(|| self.stake_of(actor.id)).cloned();
        if let Some((holder, _)) = self.stakes().find(|(p, s)| (*p != actor.id || last.as_ref() != Some(s)) && s.is_met_by(&b)) {
            let whose = if holder == actor.id { "you hold another plot" } else { &format!("{holder} holds a plot") };
            return Outcome::Denied(format!("{whose} there: plots do not overlap"));
        }
        // No one is kept from what they built.
        let others: Vec<PlacedElement> = self.placed.iter().filter(|p| !self.is_held(p.id) && self.owner_of(p.id).is_some_and(|o| o != actor.id)).cloned().collect();
        for pl in others {
            if meets(&pl_box(self, &pl), &b) {
                let whose = self.owner_of(pl.id).unwrap_or_default().to_string();
                return Outcome::Denied(format!("{whose}'s {} stands there: no plot is held about another's things", self.element_name(pl.id)));
            }
        }
        let until = match &last {
            Some(s) if s.is_for_good() => None,
            _ => Some(self.clock + staked_ticks()),
        };
        let guests = last.as_ref().map(|s| s.guests.clone()).unwrap_or_default();
        if let Some(last) = &last {
            self.drop_stake(actor.id, last);
        }
        self.stakes.entry(actor.id.to_string()).or_default().push(Stake { lo: b.0, hi: b.1, until, guests });
        self.dirty = true;
        let kept = if until.is_none() { "no one else builds in it".to_string() } else { format!("no one else builds in it until {} minutes after you last do", STAKED_FOR / 60) };
        Outcome::Done(self.summary(format!("your plot, {} wide: {kept}", crate::laws::length(2.0 * half))))
    }

    /// `Action::Fence`: the plot the actor holds for a while, and stands in, is theirs for good.
    pub(super) fn fence(&mut self, actor: &Actor<'_>) -> Outcome {
        let at = actor.body.feet.map(|c| c as f32);
        let Some(stake) = self.stakes_of(actor.id).find(|s| s.contains(at)).cloned() else {
            return Outcome::Denied("stand in a plot you hold to fence it for good".into());
        };
        if stake.is_for_good() {
            return Outcome::Unchanged("this plot is yours for good already".into());
        }
        if self.stakes_of(actor.id).filter(|s| s.is_for_good()).count() >= MOST_FENCED {
            return Outcome::Denied(format!("you hold {MOST_FENCED} plots for good, as many as one may: let one go first"));
        }
        let meant = self.stake_meant_mut(actor.id, actor.body.feet).expect("the one just found");
        meant.until = None;
        self.dirty = true;
        Outcome::Done(self.summary("your plot is fenced: it is yours until you let it go"))
    }

    /// `Action::Unstake`: the actor's plot let go, or another's on land the actor owns: the one they
    /// stand in, else the one held for a while.
    pub(super) fn unstake(&mut self, actor: &Actor<'_>, whose: Option<&str>) -> Outcome {
        let who = whose.unwrap_or(actor.id);
        let Some(stake) = self.stake_meant(who, actor.body.feet).cloned() else {
            let but = if self.stakes_of(who).next().is_some() { ": stand in the one that is meant" } else { "" };
            return Outcome::Unchanged(if who == actor.id { format!("you hold no plot here{but}") } else { format!("{who} holds no plot here{but}") });
        };
        if who != actor.id {
            let land = self.rules.area_policy(tile_of_point(stake.middle()));
            if !land.is_some_and(|a| a.owners.iter().any(|o| o == actor.id)) {
                return Outcome::Denied(format!("it is {who}'s plot: only they, or whoever owns the land, may end it"));
            }
        }
        self.drop_stake(who, &stake);
        Outcome::Done(self.summary(if who == actor.id { "your plot is let go".to_string() } else { format!("{who}'s plot is ended") }))
    }

    /// `Action::Welcome`: `who` may build in the actor's plot, or may no longer: the one they stand in,
    /// else the one held for a while.
    pub(super) fn welcome(&mut self, actor: &Actor<'_>, who: &str, may: bool) -> Outcome {
        if self.stake_meant(actor.id, actor.body.feet).is_none() {
            return Outcome::Denied("you hold no plot here to let anyone into".into());
        }
        if who == actor.id {
            return Outcome::Unchanged("it is your own plot".into());
        }
        if may && !self.players.contains_key(who) {
            return Outcome::Denied("there is no such player here".into());
        }
        let stake = self.stake_meant_mut(actor.id, actor.body.feet).expect("the one just found");
        if may && stake.guests.len() >= MOST_GUESTS && !stake.guests.contains(who) {
            return Outcome::Denied(format!("{MOST_GUESTS} may build in your plot already"));
        }
        let changed = if may { stake.guests.insert(who.to_string()) } else { stake.guests.remove(who) };
        self.dirty |= changed;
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
        for (holder, all) in &mut self.stakes {
            for s in all.iter_mut().filter(|s| s.stands(self.clock)) {
                let near = |k: usize| feet[k] as f32 >= s.lo[k] - s.half() && feet[k] as f32 <= s.hi[k] + s.half();
                if s.until.is_some() && (holder == who || s.guests.contains(who)) && (0..3).all(near) {
                    s.until = Some(until);
                }
            }
        }
    }

    /// The plots `stakes` of a save, held again.
    pub(super) fn keep_stakes_from_save(&mut self, stakes: &[(String, Stake)]) {
        self.stakes.clear();
        for (who, stake) in stakes {
            self.stakes.entry(who.clone()).or_default().push(stake.clone());
        }
    }

    /// Those that have lapsed are gone.
    pub(super) fn lapse_stakes(&mut self) {
        let clock = self.clock;
        for all in self.stakes.values_mut() {
            all.retain(|s| s.stands(clock));
        }
        self.stakes.retain(|_, all| !all.is_empty());
    }

    /// `tile`, no longer anyone's, is fenced by no one either: a plot held for good on it goes with
    /// it, for there is no one left who could end it.
    pub(super) fn unfence_tile(&mut self, tile: [i32; 2]) {
        for all in self.stakes.values_mut() {
            all.retain(|s| !s.is_for_good() || tile_of_point(s.middle()) != tile);
        }
        self.stakes.retain(|_, all| !all.is_empty());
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
