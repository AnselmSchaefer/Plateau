//! Rooted scenes add solids in place. One unmodified rider may follow a
//! named support after its complete translation has been checked.
use super::{Footing, LayerChange, World};
use super::moves::{Mover, Pose};
use super::shared::{Box3, corners_box};
use crate::compose::{Composed, Marked, PlacedElement};
use crate::cut::ObjectPhysics;
use crate::graph::{Kind, Node, Relation};
use crate::math::{Exact, dot3};
use crate::wasm::life::{Anchors, Life};
use crate::{Region, Result, Scene};
use wasmtime::{bail, format_err};

impl World {
    /// Conservative scene and player occupancy. Use logical placement bounds,
    /// independent of the window's carving proxy and fall animation.
    pub(super) fn occupied(&self, id: u32, lo: [f32; 3], hi: [f32; 3]) -> bool {
        self.occupied_except(id, None, lo, hi)
    }

    fn occupied_except(&self, id: u32, rider: Option<u32>, lo: [f32; 3], hi: [f32; 3]) -> bool {
        let overlaps = |(a, b): Box3| (0..3).all(|k| a[k] <= hi[k] && b[k] >= lo[k]);
        self.players.values().any(|body| {
            let [x, y, z] = body.feet.map(|p| p as f32);
            let r = body.radius();
            overlaps(([x - r, y, z - r], [x + r, y + body.size, z + r]))
        }) || !self.scene.area_solids_overlapping(lo, hi, &[]).is_empty()
            || self.runtime.solid_bounds_except(id, rider).any(overlaps)
            || self.region.log.sdf_elements.iter().any(|entry| {
                entry.placed.id != id && entry.placed.is_promoted() && overlaps((entry.world_lo, entry.world_hi))
            })
    }

    /// Stable IDs and world points of an uncut staged body. Reconstruct them
    /// from the saved form, state and seed, never a renderer or a cached guest.
    pub fn body_anchors(&self, id: u32) -> Result<std::collections::BTreeMap<u16, [f32; 3]>> {
        let pl = self.find(id).ok_or_else(|| format_err!("missing body"))?;
        let el = self.catalog.get(&pl.module).ok_or_else(|| format_err!("missing definition"))?;
        if !el.definition.staged || modified(pl) {
            bail!("no intact staged body");
        }
        let life = self.life(id).ok_or_else(|| format_err!("missing life"))?;
        let (shape, anchors) = el.proposed_body(pl.seed, &pl.params, &life.value)?;
        if self.runtime.local_scene_of(id) != Some(&shape) {
            bail!("anchor scene disagrees with placement");
        }
        world_anchors(pl, &shape, anchors)
    }

    /// A rigid supporting relation declared by its rider may carry one
    /// stable anchor ID. Mere contact never consents to moving a placement.
    fn mount(&self, id: u32) -> Result<Option<(u32, u16)>> {
        let host = Node::Element(id);
        let edges = self.graph.touching(&host);
        let Some(tie) = edges.iter().find(|r| matches!(r.kind, Kind::Declared(_))) else {
            if edges.iter().any(|r| r.kind != Kind::OwnedBy) {
                bail!("unsupported attachment");
            }
            return Ok(None);
        };
        let Node::Element(child) = tie.from else { bail!("missing rider") };
        let rests = Relation::rests_on(child, host.clone());
        let other = |r: &Relation| r.kind != Kind::OwnedBy && r != tie && r != &rests;
        if child == id || tie.to != host || !edges.contains(&rests) || edges.iter().any(other)
            || self.graph.touching(&tie.from).iter().any(other)
        {
            bail!("growth needs one freely supported rider");
        }
        let rider = self.find(child).ok_or_else(|| format_err!("missing rider"))?;
        let el = self.catalog.get(&rider.module).ok_or_else(|| format_err!("missing definition"))?;
        let d = self.graph.declaration(tie.kind).ok_or_else(|| format_err!("missing declaration"))?;
        let data = tie.data.declared();
        let &[value] = data.values() else { bail!("missing anchor ID") };
        let key = value as u16;
        if !el.kinds.contains(d) || !d.mounts_at_anchor() || data.from_at.is_some() || data.to_at.is_some()
            || key == 0 || value != key as f32 || self.owner_of(child) != self.owner_of(id)
            || self.footing(child) != Some(Footing::Loose) || rider.locked || modified(rider) || self.life(child).is_some()
            || self.runtime.parts_of(child).is_some() || self.runtime.affordances_of(child).is_none_or(|a| !a.is_empty())
            || self.runtime.local_scene_of(child).is_none_or(|s| !s.lights.is_empty() || s.instances.iter().any(|i| i.id != 0))
        {
            bail!("unsupported or protected rider");
        }
        Ok(Some((child, key)))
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

    /// Translate the whole rider clear of the retained wood before adding
    /// new solids underneath it. No partial move or change of orientation.
    fn plan_lift(&self, host: u32, child: u32, key: u16, anchors: &Anchors, solids: &Solids) -> Result<(Pose, Box3)> {
        let pl = self.find(child).expect("checked rider");
        let p = self.physics_of(child).ok_or_else(|| format_err!("missing rider physics"))?;
        let &at = anchors.get(&key).ok_or_else(|| format_err!("lost anchor"))?;
        if self.body_anchors(host)?.get(&key) != Some(&pl.pos) || !(0.0..=4.0).contains(&p.world_span)
            || self.scene.distance_to_solids_of(child, pl.pos, 0.00001).is_none()
        {
            bail!("rider is not seated at the anchor");
        }
        let from = pl.transform();
        let mut to = from;
        to.pos = at;
        // set_pose normalizes a quaternion and may convert it back to yaw.
        // Never check one orientation and install a slightly different one.
        let pose = Pose::of_transform(to);
        let mut moved = pl.clone();
        moved.set_transform(pose.transform());
        if moved.transform() != to {
            bail!("lift would change the rider's orientation");
        }
        let (lo, hi) = corners_box(from, p.local_lo, p.local_hi);
        let end = corners_box(to, p.local_lo, p.local_hi);
        let sweep = ([0, 1, 2].map(|i| lo[i].least(end.0[i])), [0, 1, 2].map(|i| hi[i].most(end.1[i])));
        if lo[1] != pl.pos[1] || end.0[1] != at[1] || (0..3).any(|i| !sweep.0[i].is_finite() || !sweep.1[i].is_finite() || sweep.1[i] - sweep.0[i] > 4.0)
            || solids.kept.iter().any(|b| penetrates(*b, sweep)) || solids.added.iter().any(|b| penetrates(*b, end))
            || self.occupied_except(host, Some(child), sweep.0, sweep.1) || !self.route_points(sweep.0, sweep.1).is_empty()
        {
            bail!("blocked anchor motion");
        }
        self.growth_rights(pl, sweep)?;
        Ok((pose, sweep))
    }

    pub(super) fn grow_body(&mut self, id: u32, next: &Life) -> Result<()> {
        let index = self.index_of(id).ok_or_else(|| format_err!("missing placement"))?;
        let mut pl = self.placed[index].clone();
        if self.footing(id) != Some(Footing::Rooted) || pl.locked || modified(&pl) || self.unsettled()
            || self.runtime.parts_of(id).is_some() || self.runtime.affordances_of(id).is_none_or(|a| !a.is_empty())
        {
            bail!("growth needs an unmodified rooted body");
        }
        let mount = self.mount(id)?;
        let el = self.catalog.get(&pl.module).expect("live definition");
        pl.params[0] = el.definition.revision(next.form)? as f32;
        let (shape, anchors) = el.proposed_body(pl.seed, &pl.params, next)?;
        let mut guest = el.compiled.instantiate_with(pl.seed, &pl.params)?;
        if shape != guest.scene()? || !guest.affordances()?.is_empty() || !guest.parts()?.is_empty() || !shape.lights.is_empty() {
            bail!("proposed body must reproduce the standalone scene without other effects");
        }
        let old = self.runtime.local_scene_of(id).expect("live scene");
        let mut solids = added_solids(old, &shape, &pl)?;
        let anchors = world_anchors(&pl, &shape, anchors)?;
        let physics = ObjectPhysics::compute(&shape, pl.scale);
        let (lo, hi) = corners_box(pl.transform(), physics.local_lo, physics.local_hi);
        if !physics.rooted || !physics.world_mass_kg.is_finite() || !(0.0..=4.0).contains(&physics.world_span)
            || (0..3).any(|i| !lo[i].is_finite() || !hi[i].is_finite() || lo[i] < pl.pos[i] - 4.0 || hi[i] > pl.pos[i] + 4.0)
        {
            bail!("growth outside the local trial volume");
        }
        self.growth_rights(&pl, (lo, hi))?;
        if self.blocks_route(&pl).is_some() || self.occupied_except(id, mount.map(|m| m.0), lo, hi) {
            bail!("growth space occupied");
        }
        let movement = if let Some((child, key)) = mount {
            let (pose, sweep) = self.plan_lift(id, child, key, &anchors, &solids)?;
            solids.added.push(sweep);
            Some((child, pose))
        } else {
            None
        };
        self.clear_ground(&pl, solids.added)?;
        if let Some((child, pose)) = movement {
            self.set_pose(Mover::Element(child), pose);
        }
        let scene = self.runtime.grow(&pl, shape, physics, &mut self.scene);
        self.placed[index] = pl;
        self.changes.layers.push(LayerChange::Spawn { owner: id, scene });
        Ok(())
    }

    /// Cover each added solid's box with SDF distance balls. Bisect only
    /// inconclusive boxes. Missing ground or running out of probes blocks
    /// growth, even if all the points queried so far were in air.
    fn clear_ground(&self, pl: &PlacedElement, mut boxes: Vec<Box3>) -> Result<()> {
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
            let mut marked = Marked { skip: &[pl.id], water: false, who: Vec::new() };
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

fn modified(pl: &PlacedElement) -> bool {
    pl.is_promoted() || !pl.clips.is_empty() || !pl.local_edits.is_empty()
}

fn world_anchors(pl: &PlacedElement, shape: &Scene, mut anchors: Anchors) -> Result<Anchors> {
    if !anchors.is_empty() {
        let mut scene = crate::scene::SceneWorld::default();
        scene.add_layer(pl.id, shape, Some(pl.transform()));
        for p in anchors.values_mut() {
            *p = pl.transform().local_to_world_point(*p);
            if (0..3).any(|i| !p[i].is_finite() || (p[i] - pl.pos[i]).abs() > 4.0)
                || scene.distance_to_solids_of(pl.id, *p, 0.00001).is_none()
            {
                bail!("anchor outside the body");
            }
        }
    }
    Ok(anchors)
}

fn penetrates((a, b): Box3, (lo, hi): Box3) -> bool {
    (0..3).all(|i| a[i] < hi[i] && b[i] > lo[i])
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
        let world = pl.transform().transform_instance(*inst);
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for &i in &mesh.indices {
            let p = crate::scene::instance_local_to_world(mesh.vertices[i as usize].pos, &world);
            for k in 0..3 {
                lo[k] = lo[k].least(p[k]);
                hi[k] = hi[k].most(p[k]);
            }
        }
        target.push((lo, hi));
    }
    if previous.next().is_some() || boxes.added.is_empty() {
        bail!("growth must retain every solid and add at least one");
    }
    Ok(boxes)
}
