//! One unified partition operation for both saw cuts (`live/objects.rs`) and support/mask splits
//! (`live/falls.rs`), implementing I3 ("Independent descendants"):
//!
//! - Preserves rigid shape, clips, masks, local edits, owner, lock, and ancestry (`DerivedFrom`).
//! - Assigns each surviving anchor and declared `OnCut::Anchor` relation to at most one piece
//!   (severed or ambiguous anchors are dropped, never duplicated).
//! - Invokes the lifecycle `partition` export in a clean guest when the parent had a `Life`,
//!   strictly enforcing resource conservation (no duplicated energy reserves), shape preservation
//!   at separation, inherited growth rooms, and valid grips/lights.
//! - Falls back cleanly to inert engine-owned fragments if the guest errors, traps, or proposes
//!   an invalid classification — a guest failure never cancels a physical break or gravity.

use std::collections::BTreeMap;
use std::sync::Arc;
use wasmtime::{bail, format_err};

use super::lives::{Kept, Record};
use super::{Footing, World, WorldAction};
use crate::body::Body;
use crate::compose::{CompiledElement, MAX_CLIPS, PlacedElement, PlacementTransform};
use crate::cut::{ClipPlane, clip_scene, clip_scene_scoped, kept_by_clips, sample_surviving_solid};
use crate::edit::Edit;
use crate::graph::{Data, Graph, Kind, Node, Relation};
use crate::mesh_sdf::MeshSdf;
use crate::support::Grid;
use crate::wasm::life::{Fragment, Sensed, Separation, Survivor};
use crate::{Region, Result, Scene};

/// How an element is being parted into two pieces (`[lower/rest, upper/part]`).
pub(super) enum PartitionCut {
    Plane {
        plane: ClipPlane,
        /// Optional world translation nudging the upper piece apart (e.g. a horizontal saw cut).
        nudge: Option<[f32; 3]>,
        /// How much of its length the cut wastes, off the upper piece, in its own metres.
        kerf: f32,
    },
    Mask {
        for_rest: Vec<Edit>,
        for_part: Vec<Edit>,
        grid: Grid,
        labels: Vec<u32>,
        part: u32,
    },
}

/// The two newly created piece IDs (`lower/rest` and `upper/part`).
pub(super) struct PartitionResult {
    pub lower_id: u32,
    pub upper_id: u32,
}

/// Checks whether any non-solid instance in `scene` has a bounding box containing `p` within `pad`
/// (used for non-solid dynamic anchors such as a lamp's switch button).
fn non_solid_contains(scene: &Scene, p: [f32; 3], pad: f32) -> bool {
    for inst in &scene.instances {
        if inst.solid {
            continue;
        }
        let Some(mesh) = scene.meshes.get(inst.mesh as usize) else { continue };
        if mesh.indices.is_empty() {
            continue;
        }
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for &idx in &mesh.indices {
            let Some(v) = mesh.vertices.get(idx as usize) else { continue };
            let q = crate::scene::instance_local_to_world(v.pos, inst);
            for a in 0..3 {
                lo[a] = crate::math::Exact::least(lo[a], q[a]);
                hi[a] = crate::math::Exact::most(hi[a], q[a]);
            }
        }
        if (0..3).all(|a| p[a] >= lo[a] - pad && p[a] <= hi[a] + pad) {
            return true;
        }
    }
    false
}

/// Checks whether a piece (`pl`, its clipped `local_scene`, and its clipped `sdf`) retains material
/// at element-local point `p`, strictly inside every full-scene clip plane.
fn piece_retains_point(pl: &PlacedElement, local_scene: &Scene, sdf: Option<&MeshSdf>, p: [f32; 3]) -> bool {
    if !kept_by_clips(p, &pl.clips, &pl.clip_limits, 1e-4) {
        return false;
    }
    if let Some(s) = sdf
        && sample_surviving_solid(p, s, &pl.local_edits).is_some_and(|a| a.distance <= 0.025 && a.material.is_solid())
    {
        return true;
    }
    non_solid_contains(local_scene, p, 0.025)
}

/// A switch can move independently of the solids. Check the same clipped and masked
/// geometry on separation, revision and cold open.
pub(super) fn check_light_fragment(pl: &PlacedElement, raw: &Scene, light: u32) -> Result<()> {
    let clipped = clip_scene_scoped(raw, &pl.clips, &pl.clip_limits);
    let scene = if pl.is_promoted() && pl.local_edits.iter().any(crate::cut::masks_decoration) {
        let phys = crate::cut::ObjectPhysics::compute(&clipped, pl.scale);
        crate::cut::cull_non_solid_by_mask(&clipped, &pl.local_edits, phys.local_lo, phys.local_hi)
    } else {
        clipped
    };
    if !scene.lights.iter().any(|l| l.id == light) || !scene.instances.iter().any(|i| i.id == light) {
        bail!("cut light fragment #{} lacks switch or bulb for active form", pl.id);
    }
    Ok(())
}

impl World {
    /// Redo restores the guest's saved states. Refuse before removing the parent if
    /// those states would bring back charge spent since the cut was undone.
    pub(super) fn check_cut_charge(&self, parent: &PlacedElement, pieces: [u32; 2]) -> Result<()> {
        let Some(switch) = self.catalog.get(&parent.module).and_then(|el| el.definition.switch) else { return Ok(()) };
        let charge = |r: &Record| switch.settled_stock(&r.value, r.paused.unwrap_or(self.clock));
        let available = self.life(parent.id).map(charge).transpose()?.unwrap_or(0);
        let mut needed = 0;
        for id in pieces {
            if let Some(record) = self.history.dormant.get(&id) {
                needed += charge(record)?;
            }
        }
        if needed > available {
            bail!("cannot redo the cut: the pieces need {needed} mJ but only {available} mJ remain");
        }
        Ok(())
    }

    /// Splits element `id` into two independent descendants according to `cut`.
    /// Both `live/objects.rs::cut` and `live/falls.rs::split` route through this single path.
    pub(super) fn partition_element(
        &mut self,
        id: u32,
        cut: PartitionCut,
        carry_attachments: bool,
        mut body: Option<&mut Body>,
    ) -> std::result::Result<PartitionResult, String> {
        let Some(original) = self.find(id).cloned() else {
            return Err(format!("missing element #{id}"));
        };
        let node = Node::Element(id);
        if let Some(why) = self.seat_in_use(id) {
            return Err(why);
        }

        let (sep, rest_rel, part_rel, mut lower, mut upper, masked, mask_owner) = match cut {
            PartitionCut::Plane { plane, nudge, kerf } => {
                if original.clips.len() >= MAX_CLIPS {
                    return Err("cannot cut further: clip limit reached".into());
                }
                let Some(scene) = self.runtime.local_scene_of(id).cloned() else {
                    return Err(format!("{} cannot be cut", self.element_name(id)));
                };
                if clip_scene(&scene, &[plane.flipped()]).instances.is_empty() || clip_scene(&scene, &[plane]).instances.is_empty() {
                    return Err("cut plane missed solid geometry — aim nearer the middle".into());
                }
                let mut lower = original.clone();
                lower.push_clip(plane.flipped());
                // What the saw wastes is the upper piece's.
                let above = ClipPlane { offset: plane.offset + kerf, ..plane };
                let mut upper = original.clone();
                upper.push_clip(above);
                if let Some(shift) = nudge {
                    let tf = original.transform();
                    upper.set_transform(PlacementTransform::with_rot([0, 1, 2].map(|a| tf.pos[a] + shift[a]), tf.rot, tf.scale));
                }
                (Separation::Plane, Data::Cut(plane.flipped()), Data::Cut(above), lower, upper, false, None)
            }
            PartitionCut::Mask { for_rest, for_part, grid, labels, part } => {
                if for_rest.is_empty() || for_part.is_empty() {
                    return Err("empty mask split".into());
                }
                if self.catalog.mesh_sdf_of(&original).ok().flatten().is_none() {
                    return Err("mask split requires a solid mesh".into());
                }
                let promoted_at = original.promoted.unwrap_or(self.edits.len());
                let mut lower = original.clone();
                lower.promoted = Some(promoted_at);
                lower.local_edits.extend(for_rest);
                let mut upper = original.clone();
                upper.promoted = Some(promoted_at);
                upper.local_edits.extend(for_part);
                (Separation::Mask, Data::Split, Data::Split, lower, upper, true, Some((grid, labels, part)))
            }
        };

        // Taken apart, what is fitted on it or it is fitted to would be nowhere.
        if let Some(&(_, on)) = self.fitted_on(id).first() {
            return Err(format!("{} is fitted on {}: take it off first", self.element_name(on), self.element_name(id)));
        }
        let was = self.thing(id).of_a_piece();
        let owner = self.owner_of(id).map(str::to_string);
        let uprooted = self.graph.contains(&Relation::uprooted(id));
        let parent_life = self.life(id).cloned();
        let compiled = self.catalog.get(&original.module).cloned();
        let parent_is_rooted_species = compiled.as_ref().is_some_and(|c| c.definition.staged)
            || self.physics_of(id).is_some_and(|p| p.rooted);

        // Snapshot parent lifecycle body/anchors/observations before removing parent.
        let parent_context = if let (Some(rec), Some(el)) = (&parent_life, &compiled) {
            let raw_scene = el.compiled.instantiate_with(original.seed, &original.params).and_then(|mut g| g.scene()).ok();
            let proposed = el.proposed_body(original.seed, &original.params, &rec.value).ok();
            let samples = el
                .definition
                .form(rec.value.form)
                .ok()
                .and_then(|form| self.observations(&original, form).ok());
            // Filter parent's anchors to those that actually survived on `original` before this cut.
            let orig_scene = self.runtime.local_scene_of(id).cloned();
            let orig_sdf = if !original.clips.is_empty() || !original.local_edits.is_empty() {
                self.catalog.mesh_sdf_of(&original).ok().flatten()
            } else {
                None
            };
            let anchors = proposed.map(|b| {
                let mut kept = BTreeMap::new();
                for (aid, pos) in b.anchors {
                    let ok = if original.clips.is_empty() && original.local_edits.is_empty() {
                        true
                    } else if let Some(sc) = &orig_scene {
                        piece_retains_point(&original, sc, orig_sdf.as_deref(), pos)
                    } else {
                        false
                    };
                    if ok {
                        kept.insert(aid, pos);
                    }
                }
                kept
            });
            Some((raw_scene, anchors, samples))
        } else {
            None
        };

        let hung: Vec<Relation> = if carry_attachments {
            self.graph.out_of(&node).filter(|r| matches!(r.kind, Kind::AttachedTo | Kind::Fills)).collect()
        } else {
            Vec::new()
        };
        let deps: Vec<Relation> = if carry_attachments {
            self.graph.into_node(&node).filter(|r| Graph::rests_on_host(r.kind)).collect()
        } else {
            Vec::new()
        };
        let declared = self.declared_of_element(id);
        let prev_rels: Vec<Relation> = self.graph.touching(&node);

        let lower_id = self.alloc_id();
        let upper_id = self.alloc_id();
        lower.id = lower_id;
        upper.id = upper_id;

        if !carry_attachments {
            self.shaken(id);
        }
        self.unrelate_leaving(id);
        if let (Data::Cut(r), Data::Cut(p)) = (rest_rel, part_rel) {
            self.runtime.show_meanwhile(id, lower_id, r);
            self.runtime.show_meanwhile(id, upper_id, p);
        }
        self.remove_placed(id);

        let spawned = self
            .spawn_placed_fragment(lower.clone(), body.as_deref_mut())
            .and_then(|_| self.spawn_placed_fragment(upper.clone(), body.as_deref_mut()));
        if let Err(e) = spawned {
            self.remove_placed(lower_id);
            self.remove_placed(upper_id);
            let _ = self.spawn_placed(original, body);
            for r in prev_rels {
                self.relate(r);
            }
            return Err(format!("chop failed: {e}"));
        }

        for (piece, data) in [(lower_id, rest_rel), (upper_id, part_rel)] {
            let rel = match data {
                Data::Cut(clip) => Relation::derived_from(piece, id, clip),
                _ => Relation::derived_from_split(piece, id),
            };
            self.relate(rel);
            if let Some(owner) = &owner {
                self.relate(Relation::owned_by(piece, owner));
            }
            if uprooted {
                self.relate(Relation::uprooted(piece));
            }
            self.change_thing(piece, |t| t.clone_from(&was));
        }
        for r in hung {
            self.relate(Relation { from: Node::Element(lower_id), ..r });
        }

        // Build exact unambiguous membership check across the two surviving pieces.
        let lower_pl = self.find(lower_id).cloned().expect("spawned lower");
        let upper_pl = self.find(upper_id).cloned().expect("spawned upper");
        let lower_scene = self.runtime.local_scene_of(lower_id).cloned().unwrap_or_default();
        let upper_scene = self.runtime.local_scene_of(upper_id).cloned().unwrap_or_default();
        let lower_sdf = self.catalog.mesh_sdf_of(&lower_pl).ok().flatten();
        let upper_sdf = self.catalog.mesh_sdf_of(&upper_pl).ok().flatten();
        let holder = |p: [f32; 3]| -> Option<usize> {
            let in_0 = piece_retains_point(&lower_pl, &lower_scene, lower_sdf.as_deref(), p);
            let in_1 = piece_retains_point(&upper_pl, &upper_scene, upper_sdf.as_deref(), p);
            match (in_0, in_1) {
                (true, false) => Some(0),
                (false, true) => Some(1),
                (true, true) => mask_owner.as_ref().and_then(|(grid, labels, part)| {
                    let lbl = grid.part_at(labels, p);
                    (lbl != 0).then_some(usize::from(lbl == *part))
                }),
                (false, false) => None,
            }
        };

        self.carry_declared_through_cut(id, &declared, &[lower_id, upper_id], &holder);

        // Verify whether rooted pieces still actually hold in terrain.
        if masked || original.is_promoted() {
            for piece in [lower_id, upper_id] {
                if self.footing(piece) == Some(Footing::Rooted) && !self.roots_hold(piece) {
                    self.relate(Relation::uprooted(piece));
                }
            }
        }

        self.settle_relations(lower_id);
        self.settle_relations(upper_id);

        if carry_attachments {
            for dep in deps {
                let Some(d) = dep.from.clone().element() else { continue };
                match (dep.kind, dep.data) {
                    (Kind::Fills, Data::Opening(o)) => {
                        let host = self
                            .host_at(o)
                            .filter(|h| matches!(h, Node::Element(x) if *x == lower_id || *x == upper_id))
                            .unwrap_or(Node::Element(lower_id));
                        self.relate(Relation::fills(d, host.clone(), o));
                        self.relate(Relation::attached_to(d, host));
                    }
                    (Kind::AttachedTo, _) => {
                        if self.graph.from_node(Kind::Fills, &dep.from).next().is_none() {
                            self.relate(Relation::attached_to(d, Node::Element(lower_id)));
                        }
                    }
                    _ => {
                        self.pending.mend.insert(d);
                        self.pending.unsteady.insert(d);
                    }
                }
            }
        }

        // Ask the lifecycle module to classify the surviving pieces. Any error, trap, or
        // violation falls back cleanly to inert fragments without aborting the physical split.
        if let (Some(parent_rec), Some(el), Some((Some(parent_raw_scene), Some(parent_anchors), Some(parent_samples)))) =
            (parent_life, compiled, parent_context)
        {
            let piece_ids = [lower_id, upper_id];
            let mut anchors_per = [Vec::new(), Vec::new()];
            for (&aid, &pos) in &parent_anchors {
                if let Some(k) = holder(pos) {
                    anchors_per[k].push(aid);
                }
            }
            let grounded = self.grounded();
            let pieces: Vec<Fragment> = (0..2)
                .map(|k| {
                    let pid = piece_ids[k];
                    let mass_kg = self.physics_of(pid).map_or(0.0, |p| p.world_mass_kg);
                    let supported = if parent_is_rooted_species {
                        self.footing(pid) == Some(Footing::Rooted) && self.roots_hold(pid)
                    } else {
                        grounded.contains(&pid)
                    };
                    Fragment {
                        index: k as u16,
                        anchors: anchors_per[k].clone(),
                        parts: Vec::new(),
                        mass_kg,
                        supported,
                    }
                })
                .collect();

            if let Err(err) = self.apply_partition_survivors(
                &original,
                &parent_rec,
                &el,
                sep,
                &pieces,
                piece_ids,
                &parent_raw_scene,
                &parent_anchors,
                &parent_samples,
            ) {
                tracing::warn!(id, tick = self.clock, %err, "partition fell back to inert fragments");
            }
        }

        let lower_final = self.find(lower_id).cloned().unwrap_or(lower);
        let upper_final = self.find(upper_id).cloned().unwrap_or(upper);
        self.history.push(WorldAction::CutElement {
            original: Box::new(original),
            lower: Box::new(lower_final),
            upper: Box::new(upper_final),
        });
        Ok(PartitionResult { lower_id, upper_id })
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_partition_survivors(
        &mut self,
        original: &PlacedElement,
        parent_rec: &Record,
        el: &Arc<CompiledElement>,
        sep: Separation,
        pieces: &[Fragment],
        piece_ids: [u32; 2],
        parent_raw_scene: &Scene,
        parent_anchors: &BTreeMap<u16, [f32; 3]>,
        parent_samples: &[Option<Sensed>],
    ) -> Result<()> {
        // Both the host balance and the guest must account for the same active time.
        // Survivors start their own pause at the tick of the cut.
        let mut parent = parent_rec.clone();
        if let Some(at) = parent.paused {
            parent.shift_deadlines(self.clock - at)?;
        }
        let parent_rec = &parent;
        let parent_form = el.definition.form(parent_rec.value.form)?;
        let available_stock = if let Some(switch) = el.definition.switch {
            switch.settled_stock(&parent_rec.value, self.clock)?
        } else {
            parent_rec.value.stock
        };
        let survivors = el.partition(original.seed, &original.params, &parent_rec.value, sep, pieces, self.clock, parent_samples)?;
        if survivors.is_empty() {
            return Ok(());
        }

        // Validate every proposed survivor before committing any life or updating any params.
        let mut total_stock = 0u64;
        let mut validated = Vec::with_capacity(survivors.len());
        for Survivor { index, life } in survivors {
            let k = usize::from(index);
            let piece_id = piece_ids[k];
            let piece_pl = self.find(piece_id).ok_or_else(|| format_err!("missing survivor #{piece_id}"))?.clone();
            let form = el.definition.form(life.form)?;
            total_stock = total_stock.checked_add(life.stock).ok_or_else(|| format_err!("survivor stock overflow"))?;
            if total_stock > available_stock {
                bail!("partition exceeded available stock ({total_stock} > {available_stock})");
            }

            let mut survivor_params = piece_pl.params.clone();
            let mut stage = None;
            if el.definition.staged {
                survivor_params[0] = el.definition.revision(life.form)? as f32;
            }
            el.validate_life(piece_pl.seed, &survivor_params, &life)?;

            if el.definition.staged {
                let body = el.standalone_body(piece_pl.seed, &survivor_params, &life)?;
                if &body.scene != parent_raw_scene {
                    bail!("partition cannot replace fragment geometry at separation");
                }
                // A form can retire an offer, but cannot move a contact onto
                // another fragment or invent a grip at the moment of separation.
                let current = self.runtime.affordances_of(piece_id).ok_or_else(|| format_err!("missing fragment offers"))?;
                if !current.only_climbs() || !body.climbs.iter().all(|c| current.climbs.contains(c)) {
                    bail!("partition invented a grip");
                }
                let local = self.runtime.local_scene_of(piece_id).ok_or_else(|| format_err!("missing fragment scene"))?;
                let sdf = self.catalog.cached_mesh_sdf_of(&piece_pl).ok_or_else(|| format_err!("missing fragment solid"))?;
                let edits = self.edits_shaping(&piece_pl);
                let mut probe_scene = crate::scene::SceneWorld::default();
                probe_scene.add_layer(piece_id, local, Some(piece_pl.transform()));
                for (&aid, &p) in &body.anchors {
                    if parent_anchors.get(&aid) != Some(&p) || !pieces[k].anchors.contains(&aid)
                        || !sample_surviving_solid(p, sdf, &edits).is_some_and(|a| a.material.is_solid() && a.distance <= 1e-5)
                    {
                        bail!("partition anchor {aid} did not survive on this piece");
                    }
                    let wp = piece_pl.transform().local_to_world_point(p);
                    if (0..3).any(|i| !wp[i].is_finite() || (wp[i] - piece_pl.pos[i]).abs() > 4.0)
                        || probe_scene.distance_to_solids_of(piece_id, wp, 0.00001).is_none()
                    {
                        bail!("survivor anchor outside the body");
                    }
                }
                stage = Some((sdf.clone(), body.climbs));
                if parent_rec.room.is_none() {
                    bail!("staged survivor missing inherited room");
                }
            }

            if let Some(switch) = el.definition.switch {
                switch.check_balance(&life, false)?;
                if life.form == switch.lit || form.use_item {
                    check_light_fragment(&piece_pl, parent_raw_scene, switch.light.id)?;
                }
            } else if life.stock != 0 && el.definition.seeding.is_none() {
                bail!("unexpected survivor stock");
            }

            let immersion = self.baseline(&piece_pl, parent_form, parent_samples, form)?;
            let since = if life.form == parent_rec.value.form { parent_rec.since } else { self.clock };
            // What was held as it was stays held, in each piece that lives on.
            let kept = Kept { born: parent_rec.born, since, room: parent_rec.room, paused: parent_rec.paused.map(|_| self.clock), family: parent_rec.family };
            validated.push((piece_id, survivor_params, life, kept, immersion, stage));
        }

        // Check that enough wake sequences remain before committing any survivor.
        let wakes_needed = validated.iter().filter(|(_, _, l, _, _, _)| l.wake_at.is_some()).count() as u64;
        if self.lives.next.checked_add(wakes_needed).is_none_or(|n| n == u64::MAX) {
            bail!("wake sequence exhausted");
        }

        for (piece_id, survivor_params, life, kept, immersion, stage) in validated {
            if let Some((sdf, climbs)) = stage {
                let idx = self.index_of(piece_id).expect("validated fragment");
                self.placed[idx].params = survivor_params.clone();
                self.catalog.keep_mesh_sdf(&self.placed[idx], sdf);
                self.runtime.set_fragment_form(piece_id, survivor_params, climbs, &mut self.scene);
            }
            let record = self.lives.stage(life, kept, 1, None, immersion)?;
            self.commit_life(piece_id, record);
        }
        Ok(())
    }
}
