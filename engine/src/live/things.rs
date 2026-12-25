//! What the world keeps of a placed thing beside where it stands (ISLAND_PLAN.md, I5): how worn it
//! is and when it may be used again, what is left in its tank, how hot, how damp and how far burnt
//! it is, and what a mill has done. The module says what may wear, hold and burn (`Workings`); these
//! numbers are the engine's alone, whole numbers, saved (`thing` records) and hashed.
//!
//! A thing nothing has happened to has no record: a decorative shovel costs nothing.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use wasmtime::bail;

use super::{Invalidation, LayerChange, World};
use crate::compose::PlacementTransform;
use crate::graph::{Data, Kind, Node};
use crate::workings::Workings;
use crate::{Material, Result};

/// The most things may be fitted on one another in a row.
const DEEPEST: usize = 4;

/// What came of a thing in the world.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Thing {
    /// The tick it may be used again.
    #[serde(skip_serializing_if = "is_nought")]
    pub ready: u64,
    /// Strokes each part has made, by its id.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub worn: BTreeMap<u16, u32>,
    /// Joules left in its tank (`None`: as it was made).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<u64>,
    /// Joules a mill has been given toward its next cut.
    #[serde(skip_serializing_if = "is_nought")]
    pub fed: u64,
    /// Cuts a mill has made, and what they wasted, in milligrams.
    #[serde(skip_serializing_if = "is_nought")]
    pub cuts: u64,
    #[serde(skip_serializing_if = "is_nought")]
    pub waste: u64,
    /// How much hotter than the air it is, in thousandths of a degree.
    #[serde(skip_serializing_if = "is_nought")]
    pub hot: u64,
    /// How damp it is, in thousandths (`None`: as it was made).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub damp: Option<u32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub burning: bool,
    /// How much of what of it burns has burnt, in millionths.
    #[serde(skip_serializing_if = "is_nought")]
    pub burnt: u64,
}

fn is_nought(n: &u64) -> bool {
    *n == 0
}

impl Thing {
    pub fn is_empty(&self) -> bool {
        *self == Thing::default()
    }

    /// What a piece cut from it takes on: its heat, its damp and its burning, each piece as much as
    /// the whole had, and nothing of what was used or held.
    pub(super) fn of_a_piece(&self) -> Thing {
        Thing { hot: self.hot, damp: self.damp, burning: self.burning, burnt: self.burnt, ..Thing::default() }
    }

    pub fn check(&self, clock: u64) -> Result<()> {
        if self.damp.is_some_and(|d| d > 1000) || self.burnt > 1_000_000 || self.ready > clock + u64::from(*Workings::EVERY.end()) || self.hot > 5_000_000 || self.worn.contains_key(&0) {
            bail!("out of range");
        }
        Ok(())
    }
}

/// The useful work a kilogram of `m` gives an engine that burns it (joules): a quarter of its heat.
pub fn fuel_j_per_kg(m: Material) -> f32 {
    match m {
        Material::Wood => 4.0e6,
        Material::Leaf | Material::Grass => 2.5e6,
        Material::Moss => 1.5e6,
        _ => 0.0,
    }
}

/// Who holds a thing: the player, their hand, the grip, and the thing the grip is on, which it is
/// itself or is fitted to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    pub player: String,
    pub hand: u16,
    pub grip: u16,
    pub root: u32,
}

impl World {
    pub fn thing(&self, id: u32) -> Thing {
        self.things.get(&id).cloned().unwrap_or_default()
    }

    /// Everything kept of every thing, by element.
    pub fn things_kept(&self) -> &BTreeMap<u32, Thing> {
        &self.things
    }

    /// Changes what is kept of `id`; nothing is kept of a thing nothing happened to.
    pub(super) fn change_thing(&mut self, id: u32, f: impl FnOnce(&mut Thing)) {
        let old = self.thing(id);
        let mut t = old.clone();
        f(&mut t);
        if t == old {
            return;
        }
        if t.is_empty() {
            self.things.remove(&id);
        } else {
            self.things.insert(id, t);
        }
        self.things_rev = self.things_rev.wrapping_add(1);
        self.dirty = true;
    }

    /// What `id` does with other things, held or not, or nothing.
    pub fn workings_of(&self, id: u32) -> Option<&Workings> {
        self.runtime.workings_of(id)
    }

    /// Joules left in the tank of `id`, if it has one.
    pub fn tank_left(&self, id: u32) -> Option<u64> {
        let tank = self.workings_of(id)?.tank?;
        Some(self.things.get(&id).and_then(|t| t.left).unwrap_or(tank.begins as u64))
    }

    /// Draws `joules` from the tank of `id`: whether it held them.
    pub(super) fn draw_tank(&mut self, id: u32, joules: u64) -> bool {
        match self.tank_left(id) {
            _ if joules == 0 => true,
            Some(left) if left >= joules => {
                self.change_thing(id, |t| t.left = Some(left - joules));
                true
            }
            _ => false,
        }
    }

    /// Whether part `part` of `id` is worn out.
    pub fn is_worn_out(&self, id: u32, part: u16) -> bool {
        let Some(w) = self.workings_of(id) else { return false };
        let Some((_, lasts)) = w.wearing().into_iter().find(|p| p.0 == part) else { return false };
        self.things.get(&id).and_then(|t| t.worn.get(&part)).is_some_and(|&n| n >= lasts)
    }

    /// What is fitted on `id`, in order of socket.
    pub fn fitted_on(&self, id: u32) -> Vec<(u16, u32)> {
        let mut out: Vec<(u16, u32)> = self
            .graph
            .to_node(Kind::FittedTo, &Node::Element(id))
            .filter_map(|r| match (r.from, r.data) {
                (Node::Element(e), Data::Socket(s)) => Some((s, e)),
                _ => None,
            })
            .collect();
        out.sort_unstable();
        out
    }

    /// What `id` is fitted to, and in which of its sockets.
    pub fn fitted_to(&self, id: u32) -> Option<(u32, u16)> {
        let r = self.graph.from_node(Kind::FittedTo, &Node::Element(id)).next()?;
        match (r.to, r.data) {
            (Node::Element(host), Data::Socket(s)) => Some((host, s)),
            _ => None,
        }
    }

    /// What `id` is part of: itself, or what it is fitted to, and that to.
    pub fn root_of(&self, id: u32) -> u32 {
        let mut at = id;
        for _ in 0..DEEPEST {
            match self.fitted_to(at) {
                Some((host, _)) => at = host,
                None => break,
            }
        }
        at
    }

    /// Everything fitted on `id`, and on that, each after what it is on.
    pub fn assembly_of(&self, id: u32) -> Vec<u32> {
        let mut out = vec![id];
        let mut i = 0;
        while i < out.len() && out.len() < 64 {
            let on = self.fitted_on(out[i]);
            out.extend(on.into_iter().map(|(_, e)| e));
            i += 1;
        }
        out
    }

    /// How many hosts sit above `id` in the fitted chain.
    pub(super) fn depth_above(&self, id: u32) -> usize {
        let mut depth = 0;
        let mut at = id;
        while let Some((host, _)) = self.fitted_to(at).filter(|_| depth <= DEEPEST) {
            at = host;
            depth += 1;
        }
        depth
    }

    /// How many levels of fitted parts hang below `id`.
    pub(super) fn depth_below(&self, id: u32) -> usize {
        let mut depth = 0;
        let mut row = vec![id];
        while depth <= DEEPEST {
            row = row.iter().flat_map(|&e| self.fitted_on(e)).map(|(_, e)| e).collect();
            if row.is_empty() {
                break;
            }
            depth += 1;
        }
        depth
    }

    pub(super) const MOST_DEEP: usize = DEEPEST;

    /// Who holds `id`, by its own grip or that of what it is fitted to.
    pub fn holder_of(&self, id: u32) -> Option<Holder> {
        let root = self.root_of(id);
        let r = self.graph.to_node(Kind::Holds, &Node::Element(root)).next()?;
        match (r.from, r.data) {
            (Node::Player(player), Data::Grip { hand, grip }) => Some(Holder { player, hand, grip, root }),
            _ => None,
        }
    }

    /// What `player` holds: each hand, the grip and the thing.
    pub fn in_hands(&self, player: &str) -> Vec<(u16, u16, u32)> {
        let me = Node::Player(player.to_string());
        let mut out: Vec<(u16, u16, u32)> = self
            .graph
            .from_node(Kind::Holds, &me)
            .filter_map(|r| match (r.to, r.data) {
                (Node::Element(id), Data::Grip { hand, grip }) => Some((hand, grip, id)),
                _ => None,
            })
            .collect();
        out.sort_unstable();
        out
    }

    /// What `id` weighs with all that is fitted on it, less what has burnt (kg).
    pub fn loaded_kg(&self, id: u32) -> f32 {
        self.assembly_of(id).into_iter().map(|e| self.weight_of(e)).sum()
    }

    /// What `id` alone weighs now: as it was made or cut, less what has burnt of it.
    pub fn weight_of(&self, id: u32) -> f32 {
        let whole = self.physics_of(id).map_or(0.0, |p| p.world_mass_kg) + self.part_kg(id);
        match self.things.get(&id) {
            Some(t) if t.burnt > 0 => whole * (1.0 - (1.0 - self.keeps(id)) * t.burnt as f32 * 1e-6),
            _ => whole,
        }
    }

    /// Where `id` is now, held things where the hand is: of a player here, else where they were
    /// taken up.
    pub fn place_of(&self, id: u32) -> Option<PlacementTransform> {
        let Some(holder) = self.holder_of(id) else { return self.find(id).map(|pl| pl.transform()) };
        let Some(body) = self.players.get(&holder.player) else { return self.find(id).map(|pl| pl.transform()) };
        let held = self.held_pose(&holder.player, body, holder.hand, holder.root, holder.grip)?;
        self.fitted_pose(id, holder.root, held)
    }

    /// Where `id`, fitted on `root` (or on what is), is with `root` at `at`.
    pub fn fitted_pose(&self, id: u32, root: u32, at: PlacementTransform) -> Option<PlacementTransform> {
        if id == root {
            return Some(at);
        }
        let (host, socket) = self.fitted_to(id)?;
        let host_at = self.fitted_pose(host, root, at)?;
        let seat = self.workings_of(host)?.socket(socket)?.at;
        let plug = self.workings_of(id)?.plug.as_ref()?.at;
        let scale = self.find(id)?.scale;
        let from = [0, 1, 2].map(|a| seat[a] * host_at.scale - plug[a] * scale);
        let turned = crate::compose::quat_rotate(host_at.rot, from);
        Some(PlacementTransform::with_rot([0, 1, 2].map(|a| host_at.pos[a] + turned[a]), host_at.rot, scale))
    }

    /// Every element out of the world's solids because something carries it: a player, a hand, what it
    /// is fitted to.
    pub(super) fn all_held(&self) -> BTreeSet<u32> {
        let mut out: BTreeSet<u32> = self.held.values().map(|h| h.id).collect();
        for kind in [Kind::Holds, Kind::FittedTo] {
            out.extend(self.graph.of_kind(kind).filter_map(|r| match kind {
                Kind::Holds => r.to.element(),
                _ => r.from.element(),
            }));
        }
        // What is fitted on a thing carried goes with it, and is in already.
        out
    }

    /// Whether `id` is drawn where it stands though it is held: fitted to something no player holds.
    fn drawn_fitted(&self, id: u32, carried_roots: &BTreeSet<u32>) -> bool {
        let root = self.root_of(id);
        root != id && !carried_roots.contains(&root) && self.graph.to_node(Kind::Holds, &Node::Element(root)).next().is_none()
    }

    /// The solids of the world as what is held, fitted and set free now says, and what is fitted
    /// where what it is on has gone. Asked after every action, it finds nothing to do unless one of
    /// those changed.
    pub(super) fn sync_held(&mut self) {
        let has_holds = self.graph.of_kind(Kind::Holds).next().is_some();
        let has_fitted = self.graph.of_kind(Kind::FittedTo).next().is_some();
        if !has_holds && !has_fitted && self.fitted_shown.is_empty() && self.held.is_empty() && !self.runtime.any_held() {
            return;
        }
        let want = self.all_held();
        let now: BTreeSet<u32> = self.runtime.held_ids().into_iter().collect();
        for &id in now.symmetric_difference(&want) {
            let Some(pl) = self.find(id).cloned() else { continue };
            let bounds = self.sdf_bounds_of(&pl);
            let taken = want.contains(&id);
            let scene = self.runtime.set_held(id, taken, &mut self.scene);
            self.fitted_shown.remove(&id);
            if taken {
                self.changes.layers.push(LayerChange::Despawn { owner: id });
                self.forget_vehicle(id);
                self.floating.remove(&id);
                self.shown.remove(&id);
                self.piloting.retain(|_, p| *p != id);
            } else if let Some(scene) = scene {
                self.changes.layers.push(LayerChange::Spawn { owner: id, scene });
            }
            if let Some(bounds) = bounds {
                self.commit(Invalidation::element(pl.transform(), bounds));
            }
            if !taken {
                let _ = self.settle_buoyancy_for(id, 0.0);
                self.wake(id);
            }
        }
        if has_fitted || !self.fitted_shown.is_empty() {
            self.follow_fitted();
        }
    }

    /// Everything fitted where what it is fitted to now is.
    pub(super) fn follow_fitted(&mut self) {
        let fitted: Vec<u32> = self.graph.of_kind(Kind::FittedTo).filter_map(|r| r.from.element()).collect();
        let stale: Vec<u32> = self.fitted_shown.iter().copied().filter(|id| !fitted.contains(id)).collect();
        for id in stale {
            self.fitted_shown.remove(&id);
            self.changes.layers.push(LayerChange::Despawn { owner: id });
        }
        let carried_roots: BTreeSet<u32> = self.held.values().map(|h| h.id).collect();
        for id in fitted {
            let root = self.root_of(id);
            let Some(at) = self.find(root).map(|pl| pl.transform()) else { continue };
            let Some(to) = self.fitted_pose(id, root, at) else { continue };
            let Some(from) = self.find(id).map(|pl| pl.transform()) else { continue };
            let moved = from.pos != to.pos || from.rot != to.rot;
            if moved && let Some(i) = self.index_of(id) {
                self.placed[i].set_transform(to);
                self.runtime.relocate_fast(id, to, &mut self.scene);
                self.dirty = true;
            }
            if self.drawn_fitted(id, &carried_roots) {
                if self.fitted_shown.insert(id) {
                    if let Some(scene) = self.runtime.drawn_at(id, to) {
                        self.changes.layers.push(LayerChange::Spawn { owner: id, scene });
                    }
                } else if moved {
                    self.changes.layers.push(LayerChange::Moved { owner: id, from, to, ticked: false });
                }
            } else if self.fitted_shown.remove(&id) {
                self.changes.layers.push(LayerChange::Despawn { owner: id });
            }
        }
    }

    /// Checks the `thing` records of a save against what it holds.
    pub(crate) fn check_things(things: &BTreeMap<u32, Thing>, save: &crate::edit::WorldSave) -> Result<()> {
        let ids: BTreeSet<u32> = save.all_elements().map(|pl| pl.id).collect();
        for (id, t) in things {
            if !ids.contains(id) {
                bail!("a `thing` record of #{id}, which is not in the save");
            }
            t.check(save.clock).map_err(|e| wasmtime::format_err!("thing #{id}: {e}"))?;
        }
        Ok(())
    }

    /// Refuses a world opened from a save whose hands hold, or whose sockets carry, what their
    /// modules do not offer.
    pub(super) fn check_joints(&self) -> Result<()> {
        for r in self.graph.of_kind(Kind::Holds) {
            let (Node::Player(p), Some(id), Data::Grip { hand, grip }) = (&r.from, r.to.clone().element(), r.data) else { continue };
            let hands = self.characters.get(p).is_some_and(|c| c.spec.hand(hand).is_some());
            if !hands || self.workings_of(id).is_none_or(|w| w.grip(grip).is_none()) {
                bail!("`{}`: no such hand or grip", r.to_record());
            }
        }
        for r in self.graph.of_kind(Kind::FittedTo) {
            let (Some(id), Some(host), Data::Socket(s)) = (r.from.clone().element(), r.to.clone().element(), r.data) else { continue };
            let plug = self.workings_of(id).and_then(|w| w.plug.clone());
            let socket = self.workings_of(host).and_then(|w| w.socket(s).cloned());
            if !matches!((plug, socket), (Some(p), Some(s)) if p.fits == s.fits) || self.depth_above(id) + self.depth_below(id) > DEEPEST {
                bail!("`{}`: it does not fit there", r.to_record());
            }
        }
        Ok(())
    }

    /// The share of `id` that does not burn, and is left of it (0 to 1).
    pub(super) fn keeps(&self, id: u32) -> f32 {
        self.workings_of(id).and_then(|w| w.tinder).map_or(0.05, |t| t.keeps).clamp(0.0, 1.0)
    }

    /// Everything known of `id` gone with it (used up on the clock, or in pieces), and no change that
    /// names it to be undone or redone: what is burnt or milled does not come back.
    pub(super) fn use_up(&mut self, id: u32) {
        let fitted: Vec<u32> = self.fitted_on(id).into_iter().map(|(_, e)| e).collect();
        self.shaken(id);
        self.unrelate_leaving(id);
        self.remove_placed(id);
        if self.things.remove(&id).is_some() {
            self.things_rev = self.things_rev.wrapping_add(1);
        }
        self.history.dormant.remove(&id);
        self.history.dormant_things.remove(&id);
        self.history.forget(id);
        if !fitted.is_empty() {
            self.sync_held();
            for part in fitted {
                if self.find(part).is_some() {
                    self.pending.mend.insert(part);
                    self.pending.unsteady.insert(part);
                }
            }
        }
    }
}
