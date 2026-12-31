//! What a player holds (ISLAND_PLAN.md, I5): the thing picked up and all that is fastened to it,
//! one body in the hands as it is where it stands; and, if one of their hands closes about one of
//! its grips and lifts it, by which. Held by a grip it is worked with (`tools`), and stays in that
//! hand through a save; held otherwise it is only carried.

use serde::{Deserialize, Serialize};

use super::{Held, World};
use crate::character::Hand;
use crate::compose::{PlacementTransform, quat_conj, quat_mul};
use crate::cut::ObjectPhysics;
use crate::graph::Relation;
use crate::math::Exact;

/// Which hand holds a thing by which of its grips, by their ids: the same through another version of
/// either.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hold {
    pub hand: u16,
    pub grip: u16,
}

/// Where what is at `at`, one body with what is moved from `from` to `to`, comes.
pub(super) fn along(at: PlacementTransform, from: PlacementTransform, to: PlacementTransform) -> PlacementTransform {
    let turn = quat_mul(to.rot, quat_conj(from.rot));
    PlacementTransform::with_rot(to.local_to_world_point(from.world_to_local_point(at.pos)), crate::compose::quat_normalize(quat_mul(turn, at.rot)), at.scale)
}

impl World {
    /// The hands of `player`, `size` tall: their character's, or a plain body's two.
    pub fn hands_of(&self, player: &str, size: f32) -> Vec<Hand> {
        match self.characters.get(player) {
            Some(c) => c.spec.hands.clone(),
            None => Hand::standard(size).to_vec(),
        }
    }

    /// The hold `player` takes of the element `id`, one of `hands`: the first hand that closes about
    /// one of its grips and lifts all of it. `None`: it can only be carried.
    pub(super) fn hold_with(&self, hands: &[Hand], id: u32) -> Option<Hold> {
        let gear = self.runtime.gear_of(id)?;
        if gear.grips.is_empty() {
            return None;
        }
        let kg = self.carry_physics(id)?.world_mass_kg;
        hands.iter().flat_map(|h| gear.grips.iter().map(move |g| (h, g))).find(|(h, g)| self.fits(h, g, id, kg)).map(|(h, g)| Hold { hand: h.id, grip: g.id })
    }

    /// `player`, now `size` tall and with the hands they have now, holds what is in them as they can:
    /// by the same grip in the same hand if that goes on, else by the first that does.
    pub(super) fn hold_anew(&mut self, player: &str, size: f32) {
        let Some(held) = self.held_by(player) else { return };
        let hands = self.hands_of(player, size);
        let hold = held.hold.filter(|&h| self.keeps_hold(h, &hands, held.id)).or_else(|| self.hold_with(&hands, held.id));
        if let Some(h) = self.held.get_mut(player) {
            h.hold = hold;
        }
    }

    fn fits(&self, hand: &Hand, grip: &crate::gear::Grip, id: u32, kg: f32) -> bool {
        let scale = self.find(id).map_or(1.0, |pl| pl.scale);
        grip.thick * scale <= hand.opening && kg <= hand.lifts
    }

    /// Whether `hold` of the element `id` goes on with `hands`.
    pub(super) fn keeps_hold(&self, hold: Hold, hands: &[Hand], id: u32) -> bool {
        let grip = self.runtime.gear_of(id).and_then(|g| g.grip(hold.grip));
        let hand = hands.iter().find(|h| h.id == hold.hand);
        hand.zip(grip).zip(self.carry_physics(id)).is_some_and(|((h, g), p)| self.fits(h, g, id, p.world_mass_kg))
    }

    /// The physics `id` is carried by: its own and that of all fastened to it, but not rooted if its
    /// roots were found to hold in nothing (`uprooted`), as grabbing it judged.
    pub fn carry_physics(&self, id: u32) -> Option<ObjectPhysics> {
        let mut phys = self.physics_of(id)?;
        if self.graph.contains(&Relation::uprooted(id)) {
            phys.rooted = false;
        }
        phys.world_mass_kg += self.goes_along(id).iter().filter_map(|&e| self.physics_of(e)).map(|p| p.world_mass_kg).sum::<f32>();
        Some(phys)
    }

    /// What is one body with the element `id`, borne by it: fastened to it, or to what is, and in no
    /// one's hands by itself.
    pub fn goes_along(&self, id: u32) -> Vec<u32> {
        let mut out = self.graph.tied_to(id);
        // A rigid tie read from the graph: taken off by hand, it is so once it is set down elsewhere.
        if !self.held.is_empty() {
            let lifted: Vec<u32> = self.held.values().map(|h| h.id).filter(|h| out.contains(h)).collect();
            for l in lifted {
                let with = self.graph.tied_to(l);
                out.retain(|e| *e != l && !with.contains(e));
            }
        }
        out
    }

    /// Sets what `player` carries down at `tf`, as a thing that has been moved: what it was tied to
    /// or rested on it left behind, what is fastened to it stays so.
    pub(super) fn set_down(&mut self, player: &str, tf: PlacementTransform, body: Option<&mut crate::body::Body>) {
        let Some(held) = self.held_by(player) else { return };
        self.release_held(player, tf, true, body);
        let all: Vec<u32> = std::iter::once(held.id).chain(held.with.iter().copied()).collect();
        for &id in &all {
            self.shaken(id);
        }
        self.unrelate_moved_together(&all);
        // Carried away, its roots hold in nothing: a half stump sawn down its length, set down
        // tilted on a root, stood so (played by hand, 2026-11-28).
        for &id in &all {
            if self.physics_of(id).is_some_and(|p| p.rooted) && !self.graph.contains(&Relation::uprooted(id)) {
                self.relate(Relation::uprooted(id));
            }
        }
        for &id in &all {
            self.settle_relations(id);
        }
        // How it was set down is asked like anything whose support changed: it tips if its mass
        // is not over what it touches.
        for id in all {
            self.pending.mend.insert(id);
            self.pending.unsteady.insert(id);
        }
    }

    /// What is in `player`'s hand again as the save has it: refused if they do not hold it so.
    pub(super) fn take_up_saved(&mut self, player: &str, held: Held) -> crate::Result<()> {
        let same = |mut a: Vec<u32>, mut b: Vec<u32>| {
            a.sort_unstable();
            b.sort_unstable();
            a == b
        };
        let there = |id: u32| self.find(id).is_some() && !self.is_held(id);
        if self.held.contains_key(player) || held.hold.is_none() || !there(held.id) || !same(held.with.clone(), self.goes_along(held.id)) {
            wasmtime::bail!("{player} does not hold element {} so", held.id);
        }
        let from = self.find(held.id).map(|pl| pl.transform());
        self.take_held(player, held.id);
        if let Some(h) = self.held.get_mut(player) {
            *h = Held { from: from.unwrap_or(held.from), ..held };
        }
        Ok(())
    }

    /// The element `id` with all that goes along with it, as one is drawn in a hand: in its own frame.
    pub fn whole_scene(&self, id: u32) -> Option<crate::Scene> {
        let on = self.find(id)?.transform();
        let mut out = self.runtime.drawn_scene_of(id)?.clone();
        out.lights.clear();
        for piece in self.goes_along(id) {
            let (Some(pl), Some(scene)) = (self.find(piece), self.runtime.drawn_scene_of(piece)) else { continue };
            let at = pl.transform();
            let turn = quat_mul(quat_conj(on.rot), at.rot);
            let first = out.meshes.len() as u32;
            out.meshes.extend(scene.meshes.iter().cloned());
            out.instances.extend(scene.instances.iter().cloned().map(|mut i| {
                i.mesh += first;
                i.pos = on.world_to_local_point(at.local_to_world_point(i.pos));
                i.rot = crate::compose::quat_normalize(quat_mul(turn, i.rot));
                i.scale = i.scale.map(|s| s * at.scale / on.scale);
                i
            }));
        }
        Some(out)
    }

    /// How far `player` is through the stroke they are making, from 0 to 1.
    pub fn stroke_of(&self, player: &str) -> Option<f32> {
        let held = self.held.get(player)?;
        let left = self.conditions.get(held.id)?.ready.checked_sub(self.clock).filter(|&l| l > 0)?;
        let rest = held.all().filter_map(|id| self.runtime.gear_of(id)).flat_map(|g| g.edges.iter().map(|e| e.rest)).max()?;
        Some(1.0 - (left as f32 / rest as f32).least(1.0))
    }

    /// How a thing held by `hold` lies in `hand`, `frame` where that hand is (its middle, the way
    /// out of its thumb side and its knuckles', in the world): where the element's own frame comes.
    pub fn in_hand(&self, id: u32, hold: Hold, frame: ([f32; 3], [f32; 3], [f32; 3])) -> Option<PlacementTransform> {
        let grip = self.runtime.gear_of(id)?.grip(hold.grip)?.clone();
        let scale = self.find(id)?.scale;
        Some(super::fitted::frame_onto((grip.at, grip.along, grip.front), frame, scale))
    }
}
