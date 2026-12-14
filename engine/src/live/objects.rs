//! Changes to placed objects (`WORLD_PLAN.md`, phase E): chopping, carrying, setting down, and
//! piloting what floats.

use super::action::{Actor, Outcome, Summary};
use super::{World, WorldAction};
use crate::Material;
use crate::compose::{PlacementTransform, quat_rotate};
use crate::graph::Relation;
use crate::cut::{CarryDecision, check_carry_with_strength, check_cut_with_tool, choose_cut_plane, clip_scene, format_mass};
use crate::math;
use crate::physics::{BuoyancyState, Tool, WorldMode, step_floating_move};
use crate::rules::Action as Rule;
use crate::math::Exact;

/// How hard the ground holds back what is shoved across it (a sliding friction coefficient).
pub const SHOVE_FRICTION: f32 = 0.6;
/// The steepest slope (rise over run) what is shoved slides up, over bumps in the ground.
pub const SHOVE_CLIMB: f32 = 0.3;

/// Whether `rot` lies its element on its side (its own up within 60° of level).
pub fn is_rot_horizontal(rot: [f32; 4]) -> bool {
    quat_rotate(rot, [0.0, 1.0, 0.0])[1].abs() < 0.5
}

impl World {
    /// Chops the element `id` where `hit` is, with `tool`, across its longest axis, into two new
    /// elements, each `derived_from` the original and owned by its owner (not the cutter), both
    /// where it stood (a lying one's upper piece nudged apart along the cut). Then the support
    /// check (`falls`): what stood upright is pushed over along `dir` and falls where it falls, onto
    /// whatever is there; each comes to rest on what it touches.
    pub(super) fn cut(&mut self, actor: &mut Actor<'_>, id: u32, hit: [f32; 3], dir: [f32; 3], tool: Tool, material: Option<Material>) -> Outcome {
        let Some(original) = self.find(id).cloned() else { return Outcome::Denied("aim at a placed object within reach to chop (K)".into()) };
        if self.mode_at(actor.id, original.pos, original.pos) == WorldMode::World && tool == Tool::All {
            return Outcome::Denied("Workshop tool (all) is only available in workshop mode — switch to Saw or Pickaxe".into());
        }
        if let Err(denial) = self.check_rule(actor.id, &Rule::CutOrCarry { at: original.pos, owner: self.owner_of(id), given: &self.given_of(id), locked: self.is_locked(id) }) {
            return Outcome::Denied(denial.reason);
        }
        if let Some(why) = self.in_use(id, actor.id) {
            return Outcome::Denied(why);
        }
        if let Some(why) = self.staked_off_thing(actor.id, id).or_else(|| self.staked_off_fall(actor.id, &original, dir)) {
            return Outcome::Denied(why);
        }
        if let Some(why) = self.others_rest_on(actor.id, id).or_else(|| self.common_crossing(id)) {
            return Outcome::Denied(why);
        }
        if self.in_wilderness(original.pos)
            && let Some(why) = self.wild_quota_refused(actor.id, self.owner_of(id))
        {
            return Outcome::Denied(why);
        }
        let name = self.element_name(id);
        let Some(phys) = self.physics_of(id) else { return Outcome::Denied("rooted in terrain — sculpt with B".into()) };
        if let Err(reason) = check_cut_with_tool(&phys, self.is_sdf_element(&original), actor.body.size, tool, material) {
            return Outcome::Denied(reason);
        }
        let orig_tf = original.transform();
        let Some(plane) = choose_cut_plane(&phys, orig_tf.world_to_local_point(hit)) else { return Outcome::Denied("too small to cut cleanly".into()) };
        let Some(scene) = self.runtime.local_scene_of(id).cloned() else { return Outcome::Denied(format!("{name} cannot be cut")) };
        if clip_scene(&scene, &[plane.flipped()]).instances.is_empty() || clip_scene(&scene, &[plane]).instances.is_empty() {
            return Outcome::Denied("cut plane missed solid geometry — aim nearer the middle".into());
        }
        let lower_id = self.alloc_id();
        let mut lower = original.clone();
        lower.id = lower_id;
        lower.clips.push(plane.flipped());
        let upper_id = self.alloc_id();
        let mut upper = original.clone();
        upper.id = upper_id;
        upper.clips.push(plane);
        let upright = !is_rot_horizontal(orig_tf.rot);
        if !upright {
            // Lying, the pieces are nudged apart along the cut, so it is seen.
            let wn = orig_tf.local_to_world_dir(plane.normal);
            let gap = (0.14 * upper.scale).most(0.01);
            upper.set_transform(PlacementTransform::with_rot([0, 1, 2].map(|a| orig_tf.pos[a] + wn[a] * gap), orig_tf.rot, orig_tf.scale));
        }
        let owner = self.owner_of(id).map(str::to_string);
        let uprooted = self.graph.contains(&Relation::uprooted(id));
        // Its declared relations, carried to its pieces as each kind says (phase O).
        let declared = self.declared_of_element(id);
        let node = crate::graph::Node::Element(id);
        let prev_rels: Vec<Relation> = self.graph.touching(&node);
        self.shaken(id);
        self.unrelate_leaving(id);
        // While the pieces' carvings are made, each shows the original's cut as it lies.
        self.runtime.show_meanwhile(id, lower_id, plane.flipped());
        self.runtime.show_meanwhile(id, upper_id, plane);
        self.remove_placed(id);
        let spawned = self.spawn_placed(lower.clone(), Some(&mut *actor.body)).and_then(|_| self.spawn_placed(upper.clone(), Some(&mut *actor.body)));
        if let Err(e) = spawned {
            self.remove_placed(lower_id);
            self.remove_placed(upper_id);
            let _ = self.spawn_placed(original, Some(&mut *actor.body));
            for r in prev_rels {
                self.relate(r);
            }
            return Outcome::Denied(format!("chop failed: {e}"));
        }
        for (piece, clip) in [(lower_id, plane.flipped()), (upper_id, plane)] {
            self.relate(Relation::derived_from(piece, id, clip));
            if let Some(owner) = &owner {
                self.relate(Relation::owned_by(piece, owner));
            }
            // Pieces of what was uprooted have no roots either.
            if uprooted {
                self.relate(Relation::uprooted(piece));
            }
            self.settle_relations(piece);
            self.pending.reshaped.insert(piece);
            self.pending.unsteady.insert(piece);
        }
        let clips = [lower.clips.clone(), upper.clips.clone()];
        self.carry_declared_through_cut(id, &declared, &[lower_id, upper_id], &|a| super::declared::by_clips(&[&clips[0], &clips[1]], a));
        if upright {
            let flen = (dir[0] * dir[0] + dir[2] * dir[2]).sqrt();
            let (fx, fz) = if flen > 1e-3 { (dir[0] / flen, dir[2] / flen) } else { (-math::sin(actor.body.yaw), -math::cos(actor.body.yaw)) };
            self.pending.pushed.insert(upper_id, ([fx, fz], None));
        }
        let upper = self.find(upper_id).cloned().unwrap_or(upper);
        self.history.push(WorldAction::CutElement { original: Box::new(original), lower: Box::new(lower), upper: Box::new(upper) });
        let mut summary = self.summary(format!("chopped {name} — press G to carry"));
        summary.added = vec![lower_id, upper_id];
        summary.removed = vec![id];
        Outcome::Done(summary)
    }

    /// Picks the element `id` up, if the player's size can carry it.
    pub(super) fn grab(&mut self, actor: &mut Actor<'_>, id: u32) -> Outcome {
        if self.held.contains_key(actor.id) {
            return Outcome::Denied("already carrying something".into());
        }
        if self.is_held(id) {
            return Outcome::Denied(format!("{} is being carried by someone else", self.element_name(id)));
        }
        let Some(pl) = self.find(id).cloned() else { return Outcome::Denied("aim at a placed object within reach to grab (G)".into()) };
        if let Err(denial) = self.check_rule(actor.id, &Rule::CutOrCarry { at: pl.pos, owner: self.owner_of(id), given: &self.given_of(id), locked: self.is_locked(id) }) {
            return Outcome::Denied(denial.reason);
        }
        if let Some(why) = self.staked_off_thing(actor.id, id) {
            return Outcome::Denied(why);
        }
        if let Some(why) = self.others_rest_on(actor.id, id).or_else(|| self.common_crossing(id)) {
            return Outcome::Denied(why);
        }
        let Some(phys) = self.carry_physics(id) else { return Outcome::Denied("rooted in terrain — sculpt with B".into()) };
        let extra_kg = self.carried_pack_kg(actor.id);
        let max_mass_kg = self.player_strength_kg(actor.id, actor.body.size);
        match check_carry_with_strength(&phys, self.is_sdf_element(&pl), actor.body.size, max_mass_kg, extra_kg) {
            CarryDecision::Blocked(reason) => Outcome::Denied(reason),
            CarryDecision::Allowed { .. } => {
                self.take_held(actor.id, id);
                let name = self.element_name(id);
                Outcome::Done(self.summary(format!("carrying {name} ({}) — H flat, R/T turn, Wheel tilt, LMB/G place", format_mass(phys.world_mass_kg))))
            }
        }
    }

    /// Sets the carried element down at `pos`, turned by `rot`, as solid geometry: it rests on what
    /// it now touches; what rested on it or was fixed to it is so no longer, nor does it fill or
    /// hang from what it did.
    pub(super) fn drop_held(&mut self, actor: &mut Actor<'_>, pos: [f32; 3], rot: [f32; 4]) -> Outcome {
        let Some(held) = self.held_by(actor.id) else { return Outcome::Denied("carrying nothing".into()) };
        if !pos.iter().chain(&rot).all(|c| c.is_finite()) {
            return Outcome::Denied("cannot set it down there".into());
        }
        if let Err(denial) = self.check_rule(actor.id, &Rule::PlaceElement { at: pos, player_size: actor.body.size }) {
            return Outcome::Denied(denial.reason);
        }
        let scale = self.find(held.id).map_or(held.from.scale, |pl| pl.scale);
        // Set down out of whatever the ghost was in, on it.
        let tf = self.lifted_clear(held.id, PlacementTransform::with_rot(pos, rot, scale));
        // In the wilderness, within the quota (if brought in from outside) and out of every route (R1);
        // nowhere in another's plot (R6).
        if let Some(mut pl) = self.find(held.id).cloned() {
            pl.set_transform(tf);
            if let Some(why) = self.drop_refused(actor.id, &pl, held.from.pos).or_else(|| self.staked_off_at(actor.id, &pl)) {
                return Outcome::Denied(why);
            }
        }
        self.release_held(actor.id, tf, true, Some(&mut *actor.body));
        self.shaken(held.id);
        self.unrelate_moved(held.id);
        // Carried away, its roots hold in nothing: a half stump sawn down its length, set down
        // tilted on a root, stood so (played by hand, 2026-11-28).
        if self.physics_of(held.id).is_some_and(|p| p.rooted) && !self.graph.contains(&Relation::uprooted(held.id)) {
            self.relate(Relation::uprooted(held.id));
        }
        self.settle_relations(held.id);
        // How it was set down is asked like anything whose support changed: it tips if its mass
        // is not over what it touches.
        self.pending.mend.insert(held.id);
        self.pending.unsteady.insert(held.id);
        let name = self.element_name(held.id);
        Outcome::Done(self.summary(format!("placed {name} down")))
    }

    /// Puts what `player` carries back where it was picked up.
    pub(super) fn return_held(&mut self, player: &str) -> Outcome {
        let Some(held) = self.held_by(player) else { return Outcome::Unchanged(String::new()) };
        if let Some(mut pl) = self.find(held.id).cloned() {
            pl.set_transform(held.from);
            if let Some(why) = self.staked_off_at(player, &pl) {
                return Outcome::Denied(why);
            }
        }
        self.release_held(player, held.from, false, None);
        let name = self.element_name(held.id);
        Outcome::Done(self.summary(format!("returned {name}")))
    }

    /// `player` takes the helm of the floating element `id` (`Some`), or lets it go (`None`).
    pub(super) fn pilot(&mut self, player: &str, id: Option<u32>) -> Outcome {
        match id {
            Some(id) => {
                if !self.floating.contains_key(&id) {
                    return Outcome::Denied("stand on something floating to paddle it".into());
                }
                if self.piloting.iter().any(|(p, &b)| b == id && p != player) {
                    return Outcome::Denied(format!("someone else paddles {}", self.element_name(id)));
                }
                if let Some(why) = self.locked_off(player, id) {
                    return Outcome::Denied(why);
                }
                self.piloting.insert(player.to_string(), id);
                let name = self.element_name(id);
                Outcome::Done(self.summary(format!("paddling {name} — W/S row, A/D steer, F/Space dismount")))
            }
            None => {
                let Some(id) = self.piloting.remove(player) else { return Outcome::Unchanged(String::new()) };
                // Unloaded, it rests where it was left.
                let _ = self.settle_buoyancy_for(id, 0.0);
                Outcome::Done(self.summary("released helm"))
            }
        }
    }

    /// Paddles the piloted element for `dt`, `forward` and `turn` from -1 to 1; the player aboard is
    /// carried along.
    pub(super) fn steer(&mut self, actor: &mut Actor<'_>, forward: f32, turn: f32, dt: f32) -> Outcome {
        let Some(id) = self.piloting.get(actor.id).copied() else { return Outcome::Denied("not paddling anything".into()) };
        let (Some(pl), Some(phys)) = (self.find(id).cloned(), self.runtime.physics_of(id)) else {
            self.piloting.remove(actor.id);
            return Outcome::Denied("nothing to paddle".into());
        };
        let body = &mut *actor.body;
        let old_tf = pl.transform();
        let speed = forward.clamp(-1.0, 1.0) * (2.8 * old_tf.scale.most(0.01));
        let turn_rate = turn.clamp(-1.0, 1.0) * 1.65;
        if speed.abs() <= 1e-4 && turn_rate.abs() <= 1e-4 {
            return Outcome::Unchanged(String::new());
        }
        let rider_kg = self.player_mass_kg(actor.id, body.size) + self.carried_pack_kg(actor.id);
        let (new_tf, buoy) = match step_floating_move(&phys, old_tf, speed, turn_rate, dt, &mut self.region, rider_kg, 0.0) {
            Ok(stepped) => stepped,
            Err(e) => return Outcome::Denied(format!("paddling failed: {e}")),
        };
        if let BuoyancyState::Sinking { .. } = buoy {
            self.piloting.retain(|_, b| *b != id);
            self.floating.remove(&id);
            self.relocate_placed_fast(id, new_tf);
            self.dirty = true;
            let name = self.element_name(id);
            return Outcome::Done(self.summary(format!("too heavy — {name} is sinking!")));
        }
        // Through the one move (phase P): swept against everything, and what is aboard (its pilot,
        // what rests on it) carried.
        self.dirty = true;
        let moved = self.move_solid(super::Mover::Element(id), super::Pose::of_transform(new_tf), Some((actor.id, &mut *body)), true);
        Outcome::Done(Summary { edits: self.edits.len(), elements: self.placed.len(), moved: moved.into_iter().collect(), ..Summary::default() })
    }

    /// Shoves the loose element `id` along `way` (across the ground), as a character with a shove
    /// ability does (phase L): it is given the ability's speed, less as it weighs more than the
    /// character carries, and slides until friction stops it (`v² / 2μg`), through the one move
    /// (phase P) so it stops at what it meets and carries what rests on it. Then it rests on what it
    /// now touches, or falls if it was shoved off an edge.
    pub(super) fn shove(&mut self, actor: &mut Actor<'_>, id: u32, way: [f32; 2]) -> Outcome {
        let speed = actor.body.shove_impulse();
        if speed <= 0.0 {
            return Outcome::Denied("you cannot shove: a character with a shove ability can".into());
        }
        let Some(pl) = self.find(id).cloned() else { return Outcome::Denied("aim at a placed object within reach to shove (X)".into()) };
        let name = self.element_name(id);
        match self.footing(id) {
            Some(super::relations::Footing::Loose | super::relations::Footing::Body) => {}
            Some(super::relations::Footing::Rooted) => return Outcome::Denied(format!("{name} is rooted: it does not budge")),
            Some(super::relations::Footing::Ground) => return Outcome::Denied(format!("{name} is ground: sculpt it with B")),
            Some(super::relations::Footing::Floating) => return Outcome::Denied(format!("{name} is afloat: paddle it")),
            Some(super::relations::Footing::Held) | None => return Outcome::Denied(format!("{name} cannot be shoved")),
        }
        if let Err(denial) = self.check_rule(actor.id, &Rule::CutOrCarry { at: pl.pos, owner: self.owner_of(id), given: &self.given_of(id), locked: self.is_locked(id) }) {
            return Outcome::Denied(denial.reason);
        }
        if let Some(why) = self.staked_off_thing(actor.id, id) {
            return Outcome::Denied(why);
        }
        if let Some(why) = self.others_rest_on(actor.id, id).or_else(|| self.common_crossing(id)) {
            return Outcome::Denied(why);
        }
        let Some(phys) = self.physics_of(id) else { return Outcome::Denied(format!("{name} cannot be shoved")) };
        let len = (way[0] * way[0] + way[1] * way[1]).sqrt();
        if !way.iter().all(|c| c.is_finite()) || len <= 1e-6 {
            return Outcome::Denied("shove which way?".into());
        }
        let dir = [way[0] / len, way[1] / len];
        let feet = actor.body.feet.map(|c| c as f32);
        let away = ((pl.pos[0] - feet[0]).powi(2) + (pl.pos[2] - feet[2]).powi(2)).sqrt() - 0.5 * phys.world_span;
        if away > actor.body.reach_distance() {
            return Outcome::Denied(format!("{name} is out of reach to shove"));
        }
        let strength = self.player_strength_kg(actor.id, actor.body.size).most(1e-6);
        let mass = phys.world_mass_kg.most(1e-6);
        if mass > 2.0 * strength {
            return Outcome::Denied(format!("{name} ({}) is too heavy to shove", format_mass(mass)));
        }
        let v = speed * (strength / mass).least(1.0);
        // A body of parts is given the shove as a push, and its own physics does the rest (phase N).
        if self.is_vehicle(id) {
            self.push_vehicle(id, [dir[0] * v, 0.0, dir[1] * v]);
            self.dirty = true;
            return Outcome::Done(self.summary(format!("shoved {name}")));
        }
        let far = v * v / (2.0 * SHOVE_FRICTION * crate::body::GRAVITY);
        if far < 0.01 * phys.world_span {
            return Outcome::Unchanged(format!("{name} barely moves"));
        }
        let before = pl.transform();
        // Shoved into a route, it goes back as it was (V: routes kept passable); one in a route
        // already may be shoved about in it, or out.
        let was_in_way = self.blocks_route(&pl).is_some();
        let poses: Vec<(super::Mover, super::Pose)> = std::iter::once(id)
            .chain(self.riders_of(crate::graph::Node::Element(id)).into_iter().map(|(r, _)| r))
            .filter_map(|e| Some((super::Mover::Element(e), self.pose_of(super::Mover::Element(e))?)))
            .collect();
        let bodies = self.players.clone();
        let (moved, blocked) = self.slide(id, dir, far, None);
        if !was_in_way
            && !moved.is_empty()
            && let Some(why) = self.find(id).cloned().and_then(|now| self.blocks_route(&now))
        {
            for (m, p) in poses.into_iter().rev() {
                self.set_pose(m, p);
            }
            self.players = bodies;
            return Outcome::Denied(format!("shoved that way, {name} {}", why.trim_start_matches("it ")));
        }
        if moved.is_empty() {
            return Outcome::Denied(match blocked {
                Some(n) => format!("{name} won't budge: it is up against {n}"),
                None => format!("{name} is stuck where it is"),
            });
        }
        let after = self.find(id).map_or(before, |p| p.transform());
        self.settle_relations(id);
        self.pending.mend.insert(id);
        self.pending.unsteady.insert(id);
        self.history.push(WorldAction::RelocateElement { id, before, after, dropped: false });
        let went = ((after.pos[0] - before.pos[0]).powi(2) + (after.pos[2] - before.pos[2]).powi(2)).sqrt();
        let mut summary = self.summary(format!("shoved {name} {went:.2} m"));
        summary.moved = moved;
        Outcome::Done(summary)
    }

    /// Slides the element `id` `far` metres along `dir` (across the ground) over what is under it:
    /// each short step forward rises as it goes (as far as a slope it can be pushed up,
    /// `SHOVE_CLIMB`), then settles down onto what is under it, so the bumps of a lawn do not hold
    /// it; what is steeper than that, or a wall, stops it. Through the one move, carrying `rider` if
    /// it is aboard (a sitter, a worker at its handle). What moved, and what stopped it at once.
    pub(super) fn slide(&mut self, id: u32, dir: [f32; 2], far: f32, mut rider: Option<(&str, &mut crate::body::Body)>) -> (Vec<super::Moved>, Option<crate::graph::Node>) {
        let mut moved = Vec::new();
        let mut blocked = None;
        let mut left = far;
        let span = self.physics_of(id).map_or(1.0, |p| p.world_span).most(1e-3);
        // A move goes at most the solid's own size: the rest is asked again.
        for _ in 0..48 {
            let Some(at) = self.pose_of(super::Mover::Element(id)) else { break };
            let step = left.least(0.2 * span);
            let rise = SHOVE_CLIMB * step;
            let to = super::Pose { pos: [at.pos[0] + dir[0] * step, at.pos[1] + rise, at.pos[2] + dir[1] * step], ..at };
            let aboard = rider.is_some();
            match self.move_solid(super::Mover::Element(id), to, rider.as_mut().map(|(w, b)| (*w, &mut **b)), aboard) {
                Ok(m) => {
                    let went = ((m.to[0] - m.from[0]).powi(2) + (m.to[2] - m.from[2]).powi(2)).sqrt();
                    let stopped = m.met.is_some();
                    moved.push(m);
                    // Down onto what is under it now.
                    if let Some(now) = self.pose_of(super::Mover::Element(id)) {
                        let down = super::Pose { pos: [now.pos[0], now.pos[1] - 1.5 * rise - 0.01 * span, now.pos[2]], ..now };
                        if let Ok(m) = self.move_solid(super::Mover::Element(id), down, rider.as_mut().map(|(w, b)| (*w, &mut **b)), aboard) {
                            moved.push(m);
                        }
                    }
                    left -= went;
                    if stopped || went < 1e-6 || left <= 1e-6 {
                        break;
                    }
                }
                Err(met) => {
                    blocked = met;
                    break;
                }
            }
        }
        (moved, blocked)
    }

    /// Whether the player may use (`F`) what is at `at`: anyone may, anywhere (V's tier A, the
    /// floor).
    pub(super) fn may_interact(&self, _actor: &Actor<'_>, _at: [f32; 3]) -> Outcome {
        Outcome::Done(Summary { edits: self.edits.len(), elements: self.placed.len(), ..Summary::default() })
    }
}
