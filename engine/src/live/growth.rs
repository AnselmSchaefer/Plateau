//! Rooted scenes add solids in place. What is tied at a named support, and
//! everything riding it, follows that support as one assembly after the
//! complete translation of every member has been checked.
use super::{Footing, LayerChange, World};
use super::shared::{Box3, corners_box};
use crate::compose::{Composed, Marked, PlacedElement};
use crate::edit::Op;
use crate::cut::ObjectPhysics;
use crate::mesh_sdf::MeshSdf;
use crate::{ClimbOffer, ElementBounds};
use std::sync::Arc;
use crate::graph::{Kind, Node, Relation};
use crate::math::{Exact, dot3};
use crate::wasm::life::{Anchors, Life};
use super::history::{Done, When};
use std::collections::{BTreeMap, BTreeSet};
use crate::{Instance, MeshData, Region, Result, Scene};
use wasmtime::{bail, format_err};

impl World {
    /// Conservative scene and player occupancy. Use logical placement bounds,
    /// independent of the window's carving proxy and fall animation.
    pub(super) fn occupied(&self, id: u32, lo: [f32; 3], hi: [f32; 3]) -> bool {
        self.occupied_except(id, &[], lo, hi)
    }

    fn occupied_except(&self, id: u32, riders: &[u32], lo: [f32; 3], hi: [f32; 3]) -> bool {
        let overlaps = |(a, b): Box3| (0..3).all(|k| a[k] <= hi[k] && b[k] >= lo[k]);
        self.players.values().any(|body| {
            let [x, y, z] = body.feet.map(|p| p as f32);
            let r = body.radius();
            overlaps(([x - r, y, z - r], [x + r, y + body.size, z + r]))
        }) || !self.scene.area_solids_overlapping(lo, hi, &[]).is_empty()
            || self.runtime.solid_bounds_except(id, riders).any(overlaps)
            || self.region.log.sdf_elements.iter().any(|entry| {
                entry.placed.id != id && !riders.contains(&entry.placed.id) && entry.placed.is_promoted() && overlaps((entry.world_lo, entry.world_hi))
            })
    }

    /// How far the growing element `id` may ever reach from where it was planted, and what limits it
    /// (`room`). `None`: it does not grow.
    pub fn bounds(&self, id: u32) -> Option<super::room::Bounds> {
        let pl = self.find(id)?;
        let mature = self.catalog.get(&pl.module)?.definition.mature?;
        Some(super::room::Bounds::of(pl.transform(), mature, self.life(id)?.room?, self.rules.growth_room))
    }

    /// The same of `el`, were it planted at `tf` in this world now: what a player is shown before
    /// they plant it. It reserves nothing.
    pub fn bounds_if_planted(&self, el: &crate::compose::CompiledElement, tf: crate::compose::PlacementTransform) -> Option<super::room::Bounds> {
        super::room::Bounds::if_planted(el, tf, self.rules.growth_room)
    }

    /// The seed the next thing placed gets, if none is asked for.
    pub fn next_seed(&self) -> u64 {
        self.seed_for(self.next_id)
    }

    pub(super) fn seed_for(&self, id: u32) -> u64 {
        self.seed.wrapping_mul(31).wrapping_add(id as u64)
    }

    /// The largest scale at which `el` could be planted next, turned by `yaw`, in this world as it is
    /// now, wherever it stands: larger, it would begin outside the room anything may have (`room`).
    /// `None`: it does not grow, and may be any size.
    pub fn most_scale(&self, el: &crate::compose::CompiledElement, yaw: f32) -> Option<f32> {
        let mature = el.definition.mature?;
        let params = el.definition.parameters(&[]).ok()?;
        let form = el.definition.forms.first()?;
        let form = if el.definition.staged { el.definition.forms.get(*params.first()? as usize)? } else { form };
        let stock = el.definition.switch.map_or(0, |_| crate::wasm::life::SwitchedLight::CAPACITY);
        // As in the open: dry, and nothing in its way.
        let value = el.initial(self.next_seed(), &params, form.id, self.clock, stock, &vec![Some(false); form.probes.len()]).ok()?;
        let body = el.proposed_body(self.next_seed(), &params, &value).ok()?;
        super::room::most_scale(&body.scene, yaw, mature, self.rules.growth_room)
    }

    /// What the whole shape of the growing body `id` reaches now from where it was planted,
    /// solid or not, as its room is measured (`room`).
    pub fn reach(&self, id: u32) -> Result<super::room::Room> {
        let pl = self.find(id).ok_or_else(|| format_err!("missing body"))?;
        let el = self.catalog.get(&pl.module).ok_or_else(|| format_err!("missing definition"))?;
        let life = self.life(id).filter(|_| el.definition.staged).ok_or_else(|| format_err!("no growing body"))?;
        let body = el.proposed_body(pl.seed, &pl.params, &life.value)?;
        let clipped = crate::cut::clip_scene_scoped(&body.scene, &pl.clips, &pl.clip_limits);
        super::room::reach(pl, &clipped).ok_or_else(|| format_err!("a growing body needs a shape"))
    }

    /// Stable IDs and world points of an uncut staged body's mount points (the ends of its holds are none),
    /// but for those an edit on it reaches. Reconstruct them from the saved form, state and seed,
    /// never a renderer or a cached guest.
    pub fn body_anchors(&self, id: u32) -> Result<std::collections::BTreeMap<u16, [f32; 3]>> {
        let pl = self.find(id).ok_or_else(|| format_err!("missing body"))?;
        let el = self.catalog.get(&pl.module).ok_or_else(|| format_err!("missing definition"))?;
        if !el.definition.staged || !pl.clips.is_empty() {
            bail!("no whole staged body");
        }
        let life = self.life(id).ok_or_else(|| format_err!("missing life"))?;
        let body = el.proposed_body(pl.seed, &pl.params, &life.value)?;
        if self.runtime.stage_scene(id) != Some(&body.scene) {
            bail!("anchor scene disagrees with placement");
        }
        let mut anchors = world_anchors(pl, &body.scene, body.anchors, &body.ends)?;
        let reached = self.edit_boxes(pl, self.sdf_bounds_of(pl));
        anchors.retain(|_, p| !reached.iter().any(|&b| penetrates(b, (*p, *p))));
        Ok(anchors)
    }

    /// World boxes of every edit that shapes `pl`, its solid's bounds `own`:
    /// what its module made no longer is, or no longer is all there is, within them.
    fn edit_boxes(&self, pl: &PlacedElement, own: Option<ElementBounds>) -> Vec<Box3> {
        if !pl.is_promoted() {
            return Vec::new();
        }
        self.edits_shaping_in(pl, own).iter().map(|e| {
            let (lo, hi) = e.influence_bounds();
            corners_box(pl.transform(), lo, hi)
        }).collect()
    }

    /// Each rigid supporting relation declared by its rider carries one
    /// stable anchor ID. That rider and everything riding it (resting on it
    /// alone, or tied to it by a kind that moves with it) make one assembly.
    /// Mere contact never consents to moving a placement, and growth moves
    /// only what its own owner owns. Every physical relation of the host and
    /// of each member must stay within what moves, or the step waits.
    fn assemblies(&self, id: u32) -> Result<Vec<Assembly>> {
        let host = Node::Element(id);
        let edges = self.graph.touching(&host);
        let ties: Vec<&Relation> = edges.iter().filter(|r| matches!(r.kind, Kind::Declared(_))).collect();
        let owner = self.owner_of(id);
        let mut out = Vec::new();
        let mut moving = BTreeSet::new();
        for tie in &ties {
            let Node::Element(child) = tie.from else { bail!("missing rider") };
            if child == id || tie.to != host {
                bail!("unsupported attachment");
            }
            let rider = self.find(child).ok_or_else(|| format_err!("missing rider"))?;
            let el = self.catalog.get(&rider.module).ok_or_else(|| format_err!("missing definition"))?;
            let d = self.graph.declaration(tie.kind).ok_or_else(|| format_err!("missing declaration"))?;
            let data = tie.data.declared();
            let &[value] = data.values() else { bail!("missing anchor ID") };
            let key = value as u16;
            if !el.kinds.contains(d) || !d.mounts_at_anchor() || data.from_at.is_some() || data.to_at.is_some()
                || key == 0 || value != key as f32 || !self.graph.contains(&Relation::rests_on(child, host.clone()))
            {
                bail!("unsupported or protected rider");
            }
            let mut members = vec![child];
            members.extend(self.riders_of(Node::Element(child)).into_iter().map(|(m, _)| m));
            for &m in &members {
                if m == id || !moving.insert(m) {
                    bail!("an attachment rides two anchors");
                }
            }
            out.push(Assembly { key, members });
        }
        let mounted = |a: &u32| out.iter().any(|x| x.members[0] == *a);
        // Ownership, ancestry and the record of a carve hold nothing in place.
        let inside = |r: &Relation| match (&r.from, &r.to) {
            _ if r.kind == Kind::OwnedBy || r.kind == Kind::DerivedFrom || r.kind == Kind::CarvedInto || ties.contains(&r) => true,
            (Node::Element(a), Node::Element(b)) if *b == id => r.kind == Kind::RestsOn && mounted(a),
            (Node::Element(a), Node::Element(b)) => {
                moving.contains(a) && moving.contains(b) && (r.kind == Kind::RestsOn || self.graph.moves_with(r.kind))
            }
            _ => false,
        };
        if !edges.iter().all(inside) {
            bail!("unsupported attachment");
        }
        for &m in &moving {
            let pl = self.find(m).ok_or_else(|| format_err!("missing rider"))?;
            if !self.graph.touching(&Node::Element(m)).iter().all(inside) {
                bail!("an attachment is joined to something that stays");
            }
            if self.owner_of(m) != owner {
                bail!("growth would move another owner's placement");
            }
            // A cut makes new pieces, and which keeps the tie is I3's to say.
            if !pl.clips.is_empty() {
                bail!("a cut rider waits");
            }
            if self.footing(m) != Some(Footing::Loose) || pl.locked || self.life(m).is_some()
                || self.runtime.parts_of(m).is_some() || self.runtime.affordances_of(m).is_none_or(|a| !a.only_climbs())
                || self.runtime.local_scene_of(m).is_none_or(|s| !s.lights.is_empty() || s.instances.iter().any(|i| i.id != 0))
            {
                bail!("unsupported or protected rider");
            }
        }
        Ok(out)
    }

    /// Growth is clock work and is never undone. What history would put
    /// back where it stood on the lifted assembly goes where that place now
    /// is, and so does what history puts back on it, however far down that
    /// chain: a house undone or taken away before the lift returns on the
    /// raised deck, not in the air below it, and a rope that tipped on the
    /// deck before the lift tips back on the raised deck.
    fn lift_history(&mut self, host: u32, lifted: BTreeMap<u32, ([f32; 3], [f32; 3])>) {
        if lifted.is_empty() {
            return;
        }
        // Undo walks back through the supports. Each player's redo walks
        // forward from the same world, in the order its changes will run.
        type Poses = BTreeMap<u32, Option<[f32; 3]>>;
        type Supports = BTreeMap<u32, BTreeSet<u32>>;
        let mut tracked: BTreeSet<u32> = lifted.keys().copied().collect();
        for done in self.history.undo.iter().chain(self.history.redo.values().flatten()) {
            tracked.extend(done.action.elements());
            tracked.extend(done.graph.added.iter().chain(&done.graph.removed).filter_map(|r| r.from.clone().element()));
        }
        let current: Poses = tracked.iter().map(|&id| (id, lifted.get(&id).map(|l| l.0).or_else(|| self.find(id).map(|p| p.pos)))).collect();
        let supports: Supports = tracked.iter().map(|&id| (id, self.graph.supports_of(id).into_iter().filter_map(Node::element).collect())).collect();
        // What the lift moves, by how much, of what stood as `pose` on `on` says.
        let moved = |pose: &Poses, on: &Supports| {
            let mut by: BTreeMap<u32, [f32; 3]> = lifted.iter()
                .filter(|(id, (from, _))| pose.get(id) == Some(&Some(*from)) && on.get(id).is_some_and(|s| s.contains(&host)))
                .map(|(&id, &(_, d))| (id, d)).collect();
            loop {
                let more: Vec<(u32, [f32; 3])> = on.iter()
                    .filter(|(id, _)| !by.contains_key(id) && pose.get(id).is_some_and(Option::is_some))
                    .filter_map(|(&id, s)| s.iter().find_map(|t| by.get(t)).map(|&d| (id, d)))
                    .collect();
                if more.is_empty() {
                    return by;
                }
                by.extend(more);
            }
        };
        let replay = |stack: &mut [Arc<Done>], toward: When| {
            let mut pose = current.clone();
            let mut on = supports.clone();
            let mut by = moved(&pose, &on);
            for done in stack.iter_mut().rev() {
                let mut probe = done.action.clone();
                let mut seen = BTreeSet::new();
                // For a grouped change, undo restores the first occurrence
                // of each placement, redo installs its last occurrence.
                probe.visit_poses(&mut |id, at, when| {
                    if toward == When::After || seen.insert(id) {
                        pose.insert(id, (when == toward).then_some(*at));
                    }
                });
                let delta = &done.graph;
                let (remove, add) = match toward {
                    When::Before => (&delta.added, &delta.removed),
                    When::After => (&delta.removed, &delta.added),
                };
                for r in remove.iter().filter(|r| r.kind == Kind::RestsOn) {
                    if let (Node::Element(a), Node::Element(b)) = (&r.from, &r.to) {
                        on.entry(*a).or_default().remove(b);
                    }
                }
                for r in add.iter().filter(|r| r.kind == Kind::RestsOn) {
                    if let (Node::Element(a), Node::Element(b)) = (&r.from, &r.to) {
                        on.entry(*a).or_default().insert(*b);
                    }
                }
                let next = moved(&pose, &on);
                let mut changed = false;
                probe.visit_poses(&mut |id, at, when| {
                    if let Some(d) = if when == toward { next.get(&id) } else { by.get(&id) } {
                        *at = [0, 1, 2].map(|i| at[i] + d[i]);
                        changed = true;
                    }
                });
                if changed {
                    Arc::make_mut(done).action = probe;
                }
                by = next;
            }
        };
        replay(&mut self.history.undo, When::Before);
        for stack in self.history.redo.values_mut() {
            replay(stack, When::After);
        }
    }

    /// Whether the rider `id` touches `seat` (on its surface or holding it
    /// inside). A carved rider is asked of its own solid and edits, which
    /// every viewer shares, never of what is drawn of it: its drawn solids
    /// are hidden from a small enough viewer.
    fn seated(&self, id: u32, seat: [f32; 3]) -> Result<bool> {
        const NEAR: f32 = 0.00001;
        let pl = self.find(id).ok_or_else(|| format_err!("missing rider"))?;
        if !pl.is_promoted() {
            return Ok(self.scene.distance_to_solids_of(id, seat, NEAR).is_some());
        }
        let sdf = self.catalog.cached_mesh_sdf_of(pl).ok_or_else(|| format_err!("missing rider solid"))?;
        let tf = pl.transform();
        let p = tf.world_to_local_point(seat);
        let mut a = sdf.sample(p, f32::INFINITY).ok_or_else(|| format_err!("missing rider solid"))?;
        for e in &pl.local_edits {
            a = e.apply(p, a);
        }
        Ok(a.distance * tf.scale <= NEAR && a.material.is_solid())
    }

    /// A small stroke on either side of a contact may have removed it
    /// without triggering settling. Recheck those edges before the lift,
    /// using the world's contact caches on the planned revision.
    pub(super) fn carved_members_rest(&mut self, growth: &Growth) -> Result<()> {
        for &(m, _) in &growth.moves {
            let rider = self.find(m).expect("checked member");
            let supports: Vec<_> = self.graph.supports_of(m).into_iter().filter_map(Node::element)
                .filter(|&s| rider.is_promoted() || self.find(s).is_some_and(PlacedElement::is_promoted))
                .collect();
            if supports.is_empty() {
                continue;
            }
            let touched = self.contacts_at(m, rider.transform());
            if let Some(s) = supports.into_iter().find(|&s| !touched.contains(&Node::Element(s))) {
                bail!("rider {m} no longer touches {s}");
            }
        }
        Ok(())
    }

    /// Whether a terrain carve since `pl` was first carved reaches `within`.
    fn terrain_carves_reach(&self, pl: &PlacedElement, (blo, bhi): Box3) -> bool {
        pl.is_promoted() && self.edits.edits()[pl.sdf_after_edits().min(self.edits.len())..].iter().any(|e| {
            let (lo, hi) = e.influence_bounds();
            e.op == Op::Carve && (0..3).all(|a| hi[a] >= blo[a] && lo[a] <= bhi[a]) && !e.spare.is_some_and(|sp| sp.holds_grown(blo, bhi, e.blend))
        })
    }

    fn growth_rights(&self, pl: &PlacedElement, (lo, hi): Box3) -> Result<()> {
        let owner = self.owner_of(pl.id).ok_or_else(|| format_err!("growth needs an owner"))?;
        let action = crate::rules::Action::GrowElement { lo, hi, player_size: pl.stamp_size };
        self.check_rule(owner, &action).map_err(|d| format_err!("{}", d.reason))?;
        if self.counts_material_in(self.mode_at(owner, lo, hi)) || self.staked_off(owner, &(lo, hi)).is_some() {
            bail!("growth forbidden here");
        }
        Ok(())
    }

    /// Translate a whole assembly clear of the retained wood before adding
    /// new solids underneath it. No partial move or change of orientation.
    /// Each member's sweep is checked against the old and new wood, terrain,
    /// other solids, players, claims, routes and stakes.
    fn plan_lift(&self, host: u32, lift: &Assembly, moving: &[u32], anchors: &Anchors, solids: &Solids, reached: &[Box3]) -> Result<Vec<(u32, [f32; 3], Box3)>> {
        let child = lift.members[0];
        let seat = self.find(child).expect("checked rider").pos;
        let &at = anchors.get(&lift.key).ok_or_else(|| format_err!("an edit reaches anchor {}", lift.key))?;
        if self.body_anchors(host)?.get(&lift.key) != Some(&seat) || !self.seated(child, seat)? {
            bail!("rider is not seated at the anchor");
        }
        let delta = [0, 1, 2].map(|i| at[i] - seat[i]);
        let mut plan = Vec::new();
        for &m in &lift.members {
            let pl = self.find(m).expect("checked member");
            let p = self.physics_of(m).ok_or_else(|| format_err!("missing rider physics"))?;
            if !(0.0..=4.0).contains(&p.world_span) {
                bail!("rider too large");
            }
            let from = pl.transform();
            let mut to = from;
            to.pos = if m == child { at } else { [0, 1, 2].map(|i| from.pos[i] + delta[i]) };
            // What is added to a carved rider reaches beyond what its module made.
            let (mut local_lo, mut local_hi) = (p.local_lo, p.local_hi);
            for (lo, hi) in pl.local_edits.iter().filter(|e| e.op == Op::Add).map(|e| e.influence_bounds()) {
                local_lo = [0, 1, 2].map(|i| local_lo[i].least(lo[i]));
                local_hi = [0, 1, 2].map(|i| local_hi[i].most(hi[i]));
            }
            let (lo, hi) = corners_box(from, local_lo, local_hi);
            let end = corners_box(to, local_lo, local_hi);
            let sweep = ([0, 1, 2].map(|i| lo[i].least(end.0[i])), [0, 1, 2].map(|i| hi[i].most(end.1[i])));
            // A carved rider takes only its own edits along. A terrain carve
            // stays where it was dug: one shaping it would be left behind, and
            // one where it goes would cut it there.
            if self.terrain_carves_reach(pl, sweep) {
                bail!("a terrain carve reaches a carved rider");
            }
            // What is dug out of or added to the wood is no longer what the anchor
            // stood on: a lift through it waits, rather than leave a rider on air.
            if reached.iter().any(|&b| penetrates(b, sweep)) {
                bail!("an edit on the body reaches anchor {}'s way", lift.key);
            }
            if (m == child && (lo[1] != seat[1] || end.0[1] != at[1]))
                || (0..3).any(|i| !sweep.0[i].is_finite() || !sweep.1[i].is_finite() || sweep.1[i] - sweep.0[i] > 4.0)
                || solids.kept.iter().any(|b| penetrates(*b, sweep)) || solids.added.iter().any(|b| penetrates(*b, end))
                || self.occupied_except(host, moving, sweep.0, sweep.1) || !self.route_points(sweep.0, sweep.1).is_empty()
            {
                bail!("blocked anchor motion");
            }
            self.growth_rights(pl, sweep)?;
            plan.push((m, to.pos, sweep));
        }
        Ok(plan)
    }

    /// Check a revision of the rooted body `id` for its next life, without
    /// changing anything: what `commit_growth` installs, or why it waits.
    /// A carved body keeps its edits. They are in its own frame and shape the
    /// new wood as they shaped the old, so a notch, a tunnel or a removed
    /// branch stays as it was cut.
    pub(super) fn plan_growth(&self, id: u32, next: &Life) -> Result<Growth> {
        let mut pl = self.find(id).ok_or_else(|| format_err!("missing placement"))?.clone();
        if self.footing(id) != Some(Footing::Rooted) || pl.locked || self.unsettled()
            || self.runtime.parts_of(id).is_some() || self.runtime.affordances_of(id).is_none_or(|a| !a.only_climbs())
        {
            bail!("growth needs a rooted body");
        }
        let old_bounds = self.sdf_bounds_of(&pl);
        let lifts = self.assemblies(id)?;
        let moving: Vec<u32> = lifts.iter().flat_map(|a| a.members.iter().copied()).collect();
        let el = self.catalog.get(&pl.module).expect("live definition");
        let old_params = pl.params.clone();
        pl.params[0] = el.definition.revision(next.form)? as f32;
        let body = el.standalone_body(pl.seed, &pl.params, next)?;
        let old_raw = if pl.clips.is_empty() {
            self.runtime.local_scene_of(id).expect("live scene").clone()
        } else {
            let mut prev_guest = el.compiled.instantiate_with(pl.seed, &old_params)?;
            prev_guest.scene()?
        };
        if !pl.clips.is_empty() {
            pl.freeze_clip_limits(old_raw.instances.len() as u32);
        }
        let clipped = crate::cut::clip_scene_scoped(&body.scene, &pl.clips, &pl.clip_limits);
        // Its room first: a hard limit, which no retry would change.
        let bounds = self.bounds(id).ok_or_else(|| format_err!("a growing body has no room"))?;
        let reach = super::room::reach(&pl, &clipped).ok_or_else(|| format_err!("a growing body needs a shape"))?;
        super::room::fits(&el.name, &bounds, &reach)?;
        let mut solids = added_solids(&old_raw, &body.scene, &pl)?;
        if self.graph.parent_of(id).is_some() {
            // A dormant stump can be cut or carved again before its wake.
            // At least one vertex of the new wood must still meet old material.
            let old = self.find(id).expect("live placement");
            let prior = self.catalog.cached_mesh_sdf_of(old).ok_or_else(|| format_err!("missing fragment solid"))?;
            let edits = self.edits_shaping(old);
            let kept = old_raw.instances.iter().filter(|i| i.solid).count();
            let attached = body.scene.instances.iter().filter(|i| i.solid).skip(kept).any(|inst| {
                let mesh = &body.scene.meshes[inst.mesh as usize];
                mesh.indices.iter().any(|&index| {
                    let p = crate::scene::instance_local_to_world(mesh.vertices[index as usize].pos, inst);
                    crate::cut::sample_surviving_solid(p, prior, &edits).is_some_and(|a| a.material.is_solid() && a.distance <= 1e-5)
                })
            });
            if !attached {
                bail!("growth has no contact with the surviving fragment");
            }
        }
        let sdf = Arc::new(MeshSdf::from_solid_scene(&clipped).ok_or_else(|| format_err!("growth needs a solid"))?);
        // The edits that will shape the new wood, which reaches further than
        // the old: a terrain carve made since the body was first carved, in
        // the air where a bough will grow, cuts that bough.
        let reached = self.edit_boxes(&pl, Some(super::promoted_bounds(&pl, sdf.bounds())));
        let mut anchors = world_anchors(&pl, &body.scene, body.anchors, &body.ends)?;
        anchors.retain(|_, p| !reached.iter().any(|&b| penetrates(b, (*p, *p))));
        let physics = ObjectPhysics::compute(&clipped, pl.scale);
        let (lo, hi) = corners_box(pl.transform(), physics.local_lo, physics.local_hi);
        super::room::spans(&el.name, physics.world_span)?;
        if !physics.rooted || !physics.world_mass_kg.is_finite() || physics.world_span < 0.0
            || (0..3).any(|i| !lo[i].is_finite() || !hi[i].is_finite() || lo[i] < pl.pos[i] - 4.0 || hi[i] > pl.pos[i] + 4.0)
        {
            bail!("growth outside the local trial volume");
        }
        self.growth_rights(&pl, (lo, hi))?;
        if let Some(why) = self.solid_in_route(&pl, &sdf) {
            bail!("{why}");
        }
        if self.occupied_except(id, &moving, lo, hi) {
            bail!("growth space occupied");
        }
        let mut movement = Vec::new();
        for (k, lift) in lifts.iter().enumerate() {
            movement.extend(self.plan_lift(id, lift, &moving, &anchors, &solids, &reached)?.into_iter().map(|m| (k, m)));
        }
        // Each member was checked against what stays. Assemblies tied at
        // different anchors move differently: no two may meet on the way.
        if assemblies_cross(&movement.iter().map(|&(k, (_, _, sweep))| (k, sweep)).collect::<Vec<_>>()) {
            bail!("blocked anchor motion");
        }
        let sweeps: Vec<Box3> = movement.iter().map(|&(_, (_, _, sweep))| sweep).collect();
        let whole = solids.added.len();
        solids.added.extend(&sweeps);
        if let Err(why) = self.clear_ground(&pl, &moving, solids.added) {
            // One box about a trunk and its crown is low and wide where neither is: what hangs
            // together is looked at by itself.
            let kept = old_raw.instances.iter().filter(|i| i.solid).count();
            let mut pieces = solid_pieces(&body.scene, kept, &pl);
            if pieces.len() == whole {
                return Err(why);
            }
            pieces.extend(sweeps);
            self.clear_ground(&pl, &moving, pieces)?;
        }
        let moves = movement.into_iter().map(|(_, (m, to, _))| (m, to)).collect();
        Ok(Growth { placed: pl, local: clipped, climbs: body.climbs, physics, moves, solid: (sdf, old_bounds) })
    }

    /// Raise the element `id` to `at` as it lies: turned as it was checked, to the bit. Setting a
    /// transform reads a yaw back from its quaternion, which may be another in its last place.
    fn lift_placed(&mut self, id: u32, at: [f32; 3]) {
        let i = self.index_of(id).expect("checked member");
        let (yaw, rot) = (self.placed[i].yaw, self.placed[i].rot);
        let mut tf = self.placed[i].transform();
        tf.pos = at;
        if self.placed[i].is_promoted() || self.is_sdf_element(&self.placed[i]) {
            self.relocate_placed(id, tf, None);
        } else {
            self.relocate_placed_fast(id, tf);
        }
        self.placed[i].yaw = yaw;
        self.placed[i].rot = rot;
        self.dirty = true;
    }

    /// Install a planned revision: lift its riders, replace the one layer
    /// and, if it was carved, its solid where it was and is.
    pub(super) fn commit_growth(&mut self, growth: Growth) {
        let Growth { placed: pl, local, climbs, physics, moves, solid } = growth;
        let id = pl.id;
        let mut lifted = BTreeMap::new();
        for (m, to) in moves {
            let from = self.find(m).expect("checked member").pos;
            lifted.insert(m, (from, [0, 1, 2].map(|i| to[i] - from[i])));
            self.lift_placed(m, to);
        }
        self.lift_history(id, lifted);
        let (sdf, old) = solid;
        self.catalog.keep_mesh_sdf(&pl, sdf.clone());
        let carving = self.carving_of(&pl);
        let mesh_sdf = (!pl.clips.is_empty() || !pl.local_edits.is_empty()).then_some(sdf);
        let scene = self.runtime.grow(&pl, local, climbs, physics, mesh_sdf, carving, &mut self.scene);
        if pl.has_scoped_clips() {
            self.history.sync_clip_limits(id, &pl.clip_limits);
        }
        let index = self.index_of(id).expect("checked placement");
        self.placed[index] = pl;
        self.changes.layers.push(LayerChange::Spawn { owner: id, scene });
        if self.placed[index].is_promoted() {
            let pl = &self.placed[index];
            let tf = pl.transform();
            let bounds = old.into_iter().chain(self.sdf_bounds_of(pl)).map(|b| (tf, b)).collect();
            self.commit(super::Invalidation::Some { edits: Vec::new(), bounds, water: None });
        }
        self.dirty = true;
    }

    /// Cover each added solid's box with SDF distance balls. Bisect only
    /// inconclusive boxes. Missing ground or running out of probes blocks
    /// growth, even if all the points queried so far were in air.
    fn clear_ground(&self, pl: &PlacedElement, moving: &[u32], mut boxes: Vec<Box3>) -> Result<()> {
        let mut budget = 2048usize;
        while !boxes.is_empty() {
            budget = budget.checked_sub(boxes.len()).ok_or_else(|| format_err!("growth probe budget exceeded"))?;
            let points: Vec<_> = boxes.iter().map(|(lo, hi)| [0, 1, 2].map(|i| (lo[i] + hi[i]) * 0.5)).collect();
            if self.atlas.land().is_none() && boxes.iter().any(|(lo, hi)| {
                [lo[0], hi[0]].into_iter().any(|x| [lo[2], hi[2]].into_iter().any(|z| self.region.region.tile_index_at(x.into(), z.into()).is_none()))
            }) {
                bail!("growth outside the atlas");
            }
            let atlas = self.atlas.for_probes(&self.region.region, &points)?;
            let mut field = Composed::new(atlas, self.composed());
            let skip: Vec<u32> = std::iter::once(pl.id).chain(moving.iter().copied()).collect();
            let mut marked = Marked { skip: &skip, water: false, who: Vec::new() };
            let mut answers = Vec::new();
            field.sample_marked(&points, crate::SMALLEST, &mut answers, &mut marked)?;
            let mut pending = Vec::new();
            for (((lo, hi), p), answer) in boxes.into_iter().zip(points).zip(answers) {
                let half = [0, 1, 2].map(|i| (p[i] - lo[i]).most(hi[i] - p[i]));
                if !answer.distance.is_finite() || answer.distance <= 0.0 {
                    bail!("growth meets terrain");
                }
                if answer.distance > dot3(half, half).sqrt() {
                    continue;
                }
                let axis = (0..3).max_by(|&a, &b| half[a].total_cmp(&half[b])).unwrap();
                if p[axis] <= lo[axis] || p[axis] >= hi[axis] {
                    bail!("growth clearance uncertain");
                }
                let (mut left, mut right) = (hi, lo);
                left[axis] = p[axis];
                right[axis] = p[axis];
                pending.extend([(lo, left), (right, hi)]);
            }
            boxes = pending;
        }
        Ok(())
    }
}

/// Every anchor in the world, each checked to lie on the body, then those a
/// rider may be mounted at: above ground and not the ends of holds.
pub(super) fn world_anchors(pl: &PlacedElement, shape: &Scene, mut anchors: Anchors, ends: &BTreeSet<u16>) -> Result<Anchors> {
    let mut above_ground = BTreeSet::new();
    if !anchors.is_empty() {
        let mut scene = crate::scene::SceneWorld::default();
        scene.add_layer(pl.id, shape, Some(pl.transform()));
        for (&key, p) in &mut anchors {
            if p[1] >= 0.0 {
                above_ground.insert(key);
            }
            *p = pl.transform().local_to_world_point(*p);
            if (0..3).any(|i| !p[i].is_finite() || (p[i] - pl.pos[i]).abs() > 4.0)
                || scene.distance_to_solids_of(pl.id, *p, 0.00001).is_none()
            {
                bail!("anchor outside the body");
            }
        }
    }
    anchors.retain(|key, _| !ends.contains(key) && above_ground.contains(key));
    Ok(anchors)
}

fn penetrates((a, b): Box3, (lo, hi): Box3) -> bool {
    (0..3).all(|i| a[i] < hi[i] && b[i] > lo[i])
}

/// Whether members of two different assemblies, each `(assembly, sweep)`,
/// would meet on the way. Members of one assembly move as one and never do.
fn assemblies_cross(sweeps: &[(usize, Box3)]) -> bool {
    sweeps.iter().enumerate().any(|(i, &(a, s))| sweeps[i + 1..].iter().any(|&(b, t)| a != b && penetrates(s, t)))
}

/// The rider tied at host anchor `key`, then everything riding it.
struct Assembly {
    key: u16,
    members: Vec<u32>,
}

/// A checked revision, ready to install.
pub(super) struct Growth {
    placed: PlacedElement,
    local: Scene,
    climbs: Vec<ClimbOffer>,
    physics: ObjectPhysics,
    moves: Vec<(u32, [f32; 3])>,
    /// Its new solid, built off the commit path, and the bounds of a carved body's old one.
    solid: (Arc<MeshSdf>, Option<ElementBounds>),
}

#[derive(Default)]
struct Solids {
    kept: Vec<Box3>,
    added: Vec<Box3>,
}

/// Require the entire previous solid sequence as a prefix, including the
/// actual mesh bytes behind each index. Bound expanded work before walking it.
fn added_solids(old: &Scene, shape: &Scene, pl: &PlacedElement) -> Result<Solids> {
    let mut previous = old.instances.iter().filter(|i| i.solid);
    let mut boxes = Solids::default();
    let mut indices = 24_576usize;
    for inst in &shape.instances {
        let mesh = shape.meshes.get(inst.mesh as usize).ok_or_else(|| format_err!("missing body mesh"))?;
        indices = indices.checked_sub(mesh.indices.len()).ok_or_else(|| format_err!("growth mesh budget exceeded"))?;
        if inst.id != 0 || mesh.indices.is_empty() {
            bail!("expected static body geometry");
        }
        if !inst.solid {
            continue;
        }
        let target = if let Some(before) = previous.next() {
            if before != inst || old.meshes.get(before.mesh as usize) != Some(mesh) {
                bail!("growth would replace existing material");
            }
            &mut boxes.kept
        } else {
            &mut boxes.added
        };
        target.push(box_of(mesh, &mesh.indices, inst, pl));
    }
    if previous.next().is_some() || boxes.added.is_empty() {
        bail!("growth must retain every solid and add at least one");
    }
    Ok(boxes)
}

/// The world box of the triangles `indices` of `mesh`, one of `pl`'s instances.
fn box_of(mesh: &MeshData, indices: &[u32], inst: &Instance, pl: &PlacedElement) -> Box3 {
    let world = pl.transform().transform_instance(*inst);
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for &i in indices {
        let p = crate::scene::instance_local_to_world(mesh.vertices[i as usize].pos, &world);
        for k in 0..3 {
            lo[k] = lo[k].least(p[k]);
            hi[k] = hi[k].most(p[k]);
        }
    }
    (lo, hi)
}

/// A box about each connected piece of the solids past the first `kept`.
fn solid_pieces(shape: &Scene, kept: usize, pl: &PlacedElement) -> Vec<Box3> {
    let added = shape.instances.iter().filter(|i| i.solid).skip(kept);
    added.flat_map(|inst| {
        let mesh = &shape.meshes[inst.mesh as usize];
        crate::cut::split_mesh_components(mesh).into_iter().map(move |piece| box_of(mesh, piece.as_flattened(), inst, pl))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::assemblies_cross;

    #[test]
    fn members_of_two_assemblies_may_not_sweep_through_each_other() {
        // A deck rising past a shelf tied lower down, which rises less.
        let deck = ([0.0, 0.2, 0.0], [0.1, 1.0, 0.1]);
        let shelf = ([0.05, 0.5, 0.05], [0.15, 0.6, 0.15]);
        let rope = ([0.09, 0.1, 0.0], [0.1, 0.9, 0.01]);
        assert!(assemblies_cross(&[(0, deck), (1, shelf)]));
        // Its own rope sweeps with it; a shelf off to the side is clear.
        assert!(!assemblies_cross(&[(0, deck), (0, rope)]));
        assert!(!assemblies_cross(&[(0, deck), (1, ([0.1, 0.5, 0.0], [0.2, 0.6, 0.1]))]));
    }
}
