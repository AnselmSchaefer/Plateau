//! Land and what stands on it (`WORLD_PLAN.md`, V): making a tile one's own, and its going back to
//! the wilderness unused; and another's thing on one's land, taken away only after notice and then
//! sent back to its owner, never destroyed: kept aside for them, to put down again where they may.
//!
//! What is kept here (notices, what was sent back, when each tile lapses) is part of the world's
//! state (`State`, R3) and of its save. Times run by the world's clock, which runs only while the
//! world is played; a save keeps the time left.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::action::{Actor, Outcome};
use super::history::WorldAction;
use super::{TICK_HZ, World};
use crate::compose::PlacedElement;
use crate::graph::Relation;
use crate::math::Exact;
use crate::rules::{Action as Rule, AreaPolicy, tile_of_point};

/// A land's owner's notice on another's thing: who gave it, and the tick of the world's clock from
/// which they may send it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub by: String,
    pub until: u64,
}

/// What the world keeps about land and things on it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Keeping {
    /// Notices given, by the thing's id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub notices: BTreeMap<u32, Notice>,
    /// What was sent back to each player, kept aside for them as it was.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub returned: BTreeMap<String, Vec<PlacedElement>>,
    /// The tick each claimed tile goes back to the wilderness at, unless built on before (only where
    /// the rule book says tiles lapse).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lapses: Vec<([i32; 2], u64)>,
    /// Ticks of the world's clock each player has been in the world for (V: quotas grow with
    /// play).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub played: BTreeMap<String, u64>,
}

impl Keeping {
    pub fn is_empty(&self) -> bool {
        self.notices.is_empty() && self.returned.is_empty() && self.lapses.is_empty() && self.played.is_empty()
    }
}

/// What a save keeps of `Keeping`: notices, what was sent back (to whom), and lapses, by the time
/// left.
type SavedKeeping = (Vec<crate::edit::SavedNotice>, Vec<(String, PlacedElement)>, Vec<([i32; 2], f32)>, Vec<(String, f32)>);

/// Ticks of the world's clock in `seconds`.
fn ticks(seconds: f32) -> u64 {
    (seconds.most(0.0) * TICK_HZ).round() as u64
}

impl World {
    /// The notice given on the element `id`, if one is.
    pub fn notice_on(&self, id: u32) -> Option<&Notice> {
        self.keeping.notices.get(&id)
    }

    /// Seconds until `notice` runs out (0 once it has).
    pub fn notice_left(&self, notice: &Notice) -> f32 {
        notice.until.saturating_sub(self.clock) as f32 / TICK_HZ
    }

    /// Notices given on `player`'s things: (its id, who gave it, seconds left).
    pub fn notices_to(&self, player: &str) -> Vec<(u32, String, f32)> {
        self.keeping.notices.iter().filter(|(id, _)| self.owner_of(**id) == Some(player)).map(|(id, n)| (*id, n.by.clone(), self.notice_left(n))).collect()
    }

    /// Notices `player` gave: the thing's id, and the notice.
    pub fn notices_given<'a>(&'a self, player: &'a str) -> impl Iterator<Item = (u32, &'a Notice)> + 'a {
        self.keeping.notices.iter().filter(move |(_, n)| n.by == player).map(|(id, n)| (*id, n))
    }

    /// What was sent back to `player`, kept aside for them.
    pub fn returned_to(&self, player: &str) -> &[PlacedElement] {
        self.keeping.returned.get(player).map_or(&[], Vec::as_slice)
    }

    /// Seconds `player` has played in the world, its clock running.
    pub fn played(&self, player: &str) -> u64 {
        self.keeping.played.get(player).map_or(0, |t| (*t as f32 / TICK_HZ) as u64)
    }

    /// Each player in the world has played `ticks` more of its clock: counted as the clock runs as
    /// an action (`Action::Tick`, logged and replayed), not as a window runs its own.
    pub(super) fn count_played(&mut self, ticks: u64) {
        for p in self.players.keys() {
            match self.keeping.played.get_mut(p) {
                Some(t) => *t += ticks,
                None => {
                    self.keeping.played.insert(p.clone(), ticks);
                }
            }
        }
    }

    /// The tiles `player` owns.
    pub fn tiles_of(&self, player: &str) -> Vec<[i32; 2]> {
        self.rules.areas.iter().filter(|a| a.is_owner(player)).map(|a| a.tile).collect()
    }

    /// Where `player` is the land's owner at `at` and `other` is not: the tile's, or a plot's of the
    /// rule book (a held plot is no land). Its name, as one is told it.
    pub(super) fn landlord_at(&self, player: &str, other: &str, at: [f32; 3]) -> Option<String> {
        if let Some(p) = self.rules.plots.iter().find(|p| p.contains_point(at) && p.is_owner(player) && !p.is_owner(other)) {
            return Some(format!("plot \"{}\"", p.name));
        }
        let t = tile_of_point(at);
        self.rules.area_policy(t).filter(|a| a.is_claimed() && a.is_owner(player) && !a.is_owner(other)).map(|_| format!("area ({}, {})", t[0], t[1]))
    }

    /// `Action::Notice`: notice given on another's thing standing on the actor's land, or taken
    /// back.
    pub(super) fn give_notice(&mut self, actor: &Actor<'_>, id: u32, given: bool) -> Outcome {
        let Some(pl) = self.find(id) else { return Outcome::Denied(format!("no element #{id}")) };
        let pos = pl.pos;
        let name = self.element_name(id);
        if !given {
            return match self.keeping.notices.get(&id) {
                Some(n) if n.by == actor.id => {
                    self.keeping.notices.remove(&id);
                    self.dirty = true;
                    Outcome::Done(self.summary(format!("notice on {name} taken back")))
                }
                Some(n) => Outcome::Denied(format!("{} gave that notice: only they take it back", n.by)),
                None => Outcome::Unchanged(format!("no notice is given on {name}")),
            };
        }
        let owner = match self.owner_of(id) {
            Some(o) if o == actor.id => return Outcome::Unchanged(format!("{name} is yours: take it away as you like")),
            Some(o) => o.to_string(),
            None => return Outcome::Denied(format!("{name} is no one's: there is no one to give notice to")),
        };
        let Some(land) = self.landlord_at(actor.id, &owner, pos) else {
            return Outcome::Denied(format!("{owner}'s {name} is not on land of yours: notice is given only on one's own land"));
        };
        if let Some(n) = self.keeping.notices.get(&id) {
            let left = self.notice_left(n);
            return Outcome::Unchanged(format!("notice is given on {owner}'s {name} already: {}", minutes(left)));
        }
        let seconds = self.rules.notice_seconds() as f32;
        self.keeping.notices.insert(id, Notice { by: actor.id.to_string(), until: self.clock + ticks(seconds) });
        self.dirty = true;
        Outcome::Done(self.summary(format!(
            "notice given: {owner}'s {name} goes back to them from {land} in {}, unless they take it away first",
            minutes(seconds)
        )))
    }

    /// Why `player` may not take away the element `id` outright, if they may not: it is another's
    /// (V: what one places is one's own; the land's owner sends it back after notice, never
    /// destroys it). Whom a kind the rule book grants joins to it may, as its owner may.
    pub(super) fn anothers_kept(&self, player: &str, id: u32) -> Option<String> {
        let owner = self.owner_of(id).filter(|o| *o != player)?;
        if self.given_of(id).iter().any(|(kind, p)| p == player && self.rules.grants.contains(kind)) {
            return None;
        }
        let name = self.element_name(id);
        let land = self.find(id).and_then(|pl| self.landlord_at(player, owner, pl.pos));
        Some(match land {
            Some(_) => format!("{owner}'s {name} is theirs: give notice (6), and send it back once it runs out"),
            None => format!("{owner}'s {name} is theirs: only they take it away"),
        })
    }

    /// Why `player` may not send the element `id` back to its owner now, if they may not: no notice
    /// of theirs, or it has not run out; it stands on land not theirs; someone uses it, or another's
    /// thing rests on it.
    fn send_back_refused(&self, player: &str, id: u32) -> Option<String> {
        let pl = self.find(id)?;
        let name = self.element_name(id);
        let owner = self.owner_of(id).unwrap_or_default().to_string();
        match self.keeping.notices.get(&id) {
            Some(n) if n.by == player && n.until <= self.clock => {}
            Some(n) if n.by == player => return Some(format!("notice on {owner}'s {name} runs {} more", minutes(self.notice_left(n)))),
            _ => return Some(format!("give notice on {owner}'s {name} first (6): it goes back to them only after notice")),
        }
        if self.landlord_at(player, &owner, pl.pos).is_none() {
            return Some(format!("{owner}'s {name} is no longer on land of yours"));
        }
        if let Some(why) = self.in_use(id, player) {
            return Some(why);
        }
        if let Some((who, _)) = self.players.iter().find(|(_, b)| b.seat.is_some_and(|s| s.element.is_some_and(|(e, _)| e == id))) {
            return Some(format!("{who} sits in {name}: it cannot be sent back now"));
        }
        if let Some((_, on)) = self.fitted_on(id).first() {
            return Some(format!("{} is fitted on {name}: take it off first", self.element_name(*on)));
        }
        self.others_rest_on(player, id)
    }

    /// `Action::SendBack`: another's thing on the actor's land, whose notice has run out, taken away
    /// and kept aside for its owner (`returned_to`), as it was.
    pub(super) fn send_back(&mut self, actor: &Actor<'_>, id: u32) -> Outcome {
        if self.find(id).is_none() {
            return Outcome::Denied(format!("no element #{id}"));
        }
        if let Some(why) = self.send_back_refused(actor.id, id) {
            return Outcome::Denied(why);
        }
        let owner = self.owner_of(id).unwrap_or_default().to_string();
        let name = self.element_name(id);
        self.shaken(id);
        self.unrelate_leaving(id);
        let Some(pl) = self.remove_placed(id) else { return Outcome::Denied(format!("no element #{id}")) };
        self.keeping.notices.remove(&id);
        self.keeping.returned.entry(owner.clone()).or_default().push(pl.clone());
        self.history.push(WorldAction::SendBack { pl: Box::new(pl), to: owner.clone() });
        let mut summary = self.summary(format!("{owner}'s {name} is sent back to them: they put it down again where they may (8)"));
        summary.removed = vec![id];
        Outcome::Done(summary)
    }

    /// `Action::PutBack`: what was sent back to the actor put down again at `pos`, turned `yaw`, as
    /// placing it anew would be judged.
    pub(super) fn put_back(&mut self, actor: &mut Actor<'_>, id: u32, pos: [f32; 3], yaw: f32) -> Outcome {
        let Some(at) = self.returned_to(actor.id).iter().position(|p| p.id == id) else {
            return Outcome::Denied("nothing of that was sent back to you".into());
        };
        let mut pl = self.keeping.returned[actor.id][at].clone();
        pl.pos = pos;
        pl.yaw = yaw;
        pl.rot = None;
        if let Some(why) = self.put_back_refused(actor.id, actor.body.size, &pl) {
            return Outcome::Denied(why);
        }
        if let Err(e) = self.spawn_placed(pl.clone(), Some(&mut *actor.body)) {
            return Outcome::Denied(format!("put back error: {e}"));
        }
        self.take_returned(actor.id, id);
        self.relate(Relation::owned_by(id, actor.id));
        self.settle_relations(id);
        self.history.push(WorldAction::PutBack { pl: Box::new(pl), from: actor.id.to_string() });
        let mut summary = self.summary(format!("{} is put down again", self.element_name(id)));
        summary.added = vec![id];
        Outcome::Done(summary)
    }

    /// Why `player` (of height `size`) may not put `pl` down where it is, if they may not: as a place.
    pub(super) fn put_back_refused(&mut self, player: &str, size: f32, pl: &PlacedElement) -> Option<String> {
        if let Err(d) = self.check_rule(player, &Rule::PlaceElement { at: pl.pos, player_size: size }) {
            return Some(d.reason);
        }
        self.place_refused(player, pl).or_else(|| self.staked_off_at(player, pl))
    }

    /// What was sent back to `player` with the id `id`, no longer kept aside.
    pub(super) fn take_returned(&mut self, player: &str, id: u32) -> Option<PlacedElement> {
        let kept = self.keeping.returned.get_mut(player)?;
        let at = kept.iter().position(|p| p.id == id)?;
        let pl = kept.remove(at);
        if kept.is_empty() {
            self.keeping.returned.remove(player);
        }
        Some(pl)
    }

    /// `pl` kept aside for `player` again.
    pub(super) fn keep_returned(&mut self, player: &str, pl: PlacedElement) {
        self.keeping.returned.entry(player.to_string()).or_default().push(pl);
    }

    /// Why `player` may send `id` back (redone), if they may not.
    pub(super) fn send_back_redo_refused(&self, player: &str, id: u32) -> Option<String> {
        let pl = self.find(id)?;
        let owner = self.owner_of(id).unwrap_or_default().to_string();
        if self.landlord_at(player, &owner, pl.pos).is_none() {
            return Some(format!("{owner}'s {} is no longer on land of yours", self.element_name(id)));
        }
        if let Some((_, on)) = self.fitted_on(id).first() {
            return Some(format!("{} is fitted on {}: take it off first", self.element_name(*on), self.element_name(id)));
        }
        self.in_use(id, player).or_else(|| self.others_rest_on(player, id))
    }

    /// `Action::Claim`: the tile `tile` made the actor's, as it is (`WORLD_PLAN.md`, V: making a
    /// tile; decided 2026-12-14, raw wilderness is claimed as it stands, and changed later). It
    /// must be land (one of the world's tiles, or within its landscape), no one's yet, joined to
    /// land already made or claimed, and within the actor's quota. What others placed on it stays
    /// theirs; its new owner sends it back after notice.
    pub(super) fn claim(&mut self, actor: &Actor<'_>, tile: [i32; 2]) -> Outcome {
        let label = format!("area ({}, {})", tile[0], tile[1]);
        if let Some(a) = self.rules.area_policy(tile).filter(|a| a.is_claimed()) {
            return if a.is_owner(actor.id) { Outcome::Unchanged(format!("{label} is yours already")) } else { Outcome::Denied(format!("{label} is {}'s", a.owners.join(" and "))) };
        }
        let made = |t: [i32; 2]| self.tiles.iter().any(|s| s.at == t);
        let land = made(tile) || self.atlas.land().is_some_and(|l| l.landscape.holds_tile(tile));
        if !land {
            return Outcome::Denied(format!("{label} is beyond the world: there is no land to claim"));
        }
        let claimed = |t: [i32; 2]| self.rules.area_policy(t).is_some_and(AreaPolicy::is_claimed);
        let joined = made(tile) || [[1, 0], [-1, 0], [0, 1], [0, -1]].iter().any(|d| made([tile[0] + d[0], tile[1] + d[1]]) || claimed([tile[0] + d[0], tile[1] + d[1]]));
        if !joined {
            return Outcome::Denied(format!("{label} borders no land made or claimed: the world grows joined"));
        }
        let quota = self.rules.claim_quota(self.played(actor.id));
        if self.tiles_of(actor.id).len() as u32 >= quota {
            let more = if self.rules.grow.is_some() { ", or play on: the quota grows with play" } else { "" };
            return Outcome::Denied(format!("you own {quota} tiles, as many as one may: give one back first{more}"));
        }
        // What it costs, where material is counted (the world's mode: the tile is no one's yet).
        if let Some((mat, kg)) = self.rules.claim_cost.filter(|_| self.counts_material()) {
            let have = self.inventory(actor.id).get(mat);
            if have < kg as f32 {
                return Outcome::Denied(format!("claiming a tile costs {kg} kg of {}: you carry {have:.1} kg", mat.name()));
            }
            self.record_inventory(actor.id, mat, -(kg as f32));
        }
        self.rules.set_area(AreaPolicy::owned(tile, actor.id));
        self.keep_tile(tile);
        self.dirty = true;
        Outcome::Done(self.summary(format!("{label} is yours: build, give roles (7), set its mode; what others placed on it stays theirs")))
    }

    /// `Action::Unclaim`: the actor no longer owns `tile`; if no one else does, it goes back to the
    /// wilderness, its roles and mode with it. What stands on it stays its owners'.
    pub(super) fn unclaim(&mut self, actor: &Actor<'_>, tile: [i32; 2]) -> Outcome {
        let label = format!("area ({}, {})", tile[0], tile[1]);
        let Some(a) = self.rules.areas.iter_mut().find(|a| a.tile == tile && a.is_owner(actor.id)) else {
            return Outcome::Denied(format!("{label} is not yours to give back"));
        };
        a.owners.retain(|o| o != actor.id);
        let wild = !a.is_claimed();
        if wild {
            self.free_tile(tile);
        }
        self.dirty = true;
        Outcome::Done(self.summary(if wild { format!("{label} is the wilderness again") } else { format!("you no longer own {label}") }))
    }

    /// `tile` the wilderness again: its rule gone, and what was kept for it.
    fn free_tile(&mut self, tile: [i32; 2]) {
        self.rules.areas.retain(|a| a.tile != tile);
        self.keeping.lapses.retain(|(t, _)| *t != tile);
    }

    /// `tile`, claimed, is used: it lapses as long again from now, where the rule book says tiles
    /// lapse.
    fn keep_tile(&mut self, tile: [i32; 2]) {
        let Some(lapse) = self.rules.lapse else { return };
        let until = self.clock + ticks(lapse as f32);
        match self.keeping.lapses.iter_mut().find(|(t, _)| *t == tile) {
            Some((_, u)) => *u = until,
            None => {
                self.keeping.lapses.push((tile, until));
                self.keeping.lapses.sort_unstable();
            }
        }
    }

    /// `who` built at `at`: the tile there, if they own it or hold a role there, is used.
    pub(super) fn keep_land(&mut self, who: &str, at: [f32; 3]) {
        let tile = tile_of_point(at);
        if self.rules.area_policy(tile).is_some_and(|a| a.is_claimed() && a.role_of(who) != crate::rules::Role::Visitor) {
            self.keep_tile(tile);
        }
    }

    /// Claimed tiles not built on for as long as the rule book says go back to the wilderness.
    pub(super) fn lapse_tiles(&mut self) {
        if self.rules.lapse.is_none() {
            return;
        }
        // A tile claimed without a lapse kept for it (the rule set after) starts its time now.
        let claimed: Vec<[i32; 2]> = self.rules.areas.iter().filter(|a| a.is_claimed()).map(|a| a.tile).collect();
        for t in claimed {
            if !self.keeping.lapses.iter().any(|(k, _)| *k == t) {
                self.keep_tile(t);
            }
        }
        let gone: Vec<[i32; 2]> = self.keeping.lapses.iter().filter(|(_, u)| *u <= self.clock).map(|(t, _)| *t).collect();
        for t in gone {
            self.free_tile(t);
            self.dirty = true;
        }
    }

    /// What the save keeps of it: notices and lapses by the time left.
    pub(super) fn saved_keeping(&self) -> SavedKeeping {
        let left = |until: u64| until.saturating_sub(self.clock) as f32 / TICK_HZ;
        let notices = self.keeping.notices.iter().map(|(&id, n)| crate::edit::SavedNotice { id, by: n.by.clone(), left: left(n.until) }).collect();
        let returned = self.keeping.returned.iter().flat_map(|(p, v)| v.iter().map(move |pl| (p.clone(), pl.clone()))).collect();
        let lapses = self.keeping.lapses.iter().map(|&(t, u)| (t, left(u))).collect();
        let played = self.keeping.played.iter().map(|(p, &t)| (p.clone(), t as f32 / TICK_HZ)).collect();
        (notices, returned, lapses, played)
    }

    /// What `save` kept of it, its times from the clock now.
    pub(super) fn keep_from_save(&mut self, notices: &[crate::edit::SavedNotice], returned: &[(String, PlacedElement)], lapses: &[([i32; 2], f32)], played: &[(String, f32)]) {
        let mut k = Keeping::default();
        for n in notices {
            k.notices.insert(n.id, Notice { by: n.by.clone(), until: self.clock + ticks(n.left) });
        }
        for (p, pl) in returned {
            k.returned.entry(p.clone()).or_default().push(pl.clone());
            self.next_id = self.next_id.max(pl.id + 1);
        }
        k.lapses = lapses.iter().map(|&(t, left)| (t, self.clock + ticks(left))).collect();
        k.lapses.sort_unstable();
        k.played = played.iter().map(|(p, s)| (p.clone(), ticks(*s))).collect();
        self.keeping = k;
    }
}

/// `seconds` as one is told them.
fn minutes(seconds: f32) -> String {
    if seconds < 90.0 { format!("{:.0} s", seconds.most(0.0)) } else { format!("{:.0} min", seconds / 60.0) }
}
