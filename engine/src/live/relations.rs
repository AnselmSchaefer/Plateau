//! How the live world keeps its graph (`WORLD_PLAN.md`, phase F): what an element rests on, found
//! from real contacts; what an opening is in; what a carve cut and what water came in through it;
//! whether an element needs holding up at all; and every relation written through the journal, so
//! the action that wrote it reports it and its undo reverts it.
//!
//! Each question is asked of one thing alone: the terrain (the areas and their sculpting, without
//! water or elements), one SDF element (a landform, or a promoted scene element with its own
//! carving), or one scene element's solid meshes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use crate::math::Exact;

use super::World;
use crate::compose::{Composed, ComposedLog, PlacementTransform, SdfElementEntry, SdfSource, quat_rotate};
use crate::edit::{Edit, EditLog, Op};
use crate::graph::{GraphDelta, Kind, Node, Opening, Relation};
use crate::water::{WaterBasin, WaterLog};
use crate::{Answer, Description, LARGEST, Region, Result, SMALLEST, Scene};

fn ownership_of(rel: &Relation) -> Option<u32> {
    match (rel.kind, &rel.from) {
        (Kind::OwnedBy, Node::Element(id)) => Some(*id),
        _ => None,
    }
}

/// The most points of an element asked about when finding what it rests on.
const CONTACT_POINTS: usize = 512;
/// A contact is within this share of the smaller object's size.
pub const CONTACT_TOLERANCE: f32 = 0.05;

/// A face at least this level (the up of its way out) holds up what lies on it: steeper than 60
/// degrees, it slides off.
pub(super) const LEVEL: f32 = 0.5;

/// How an element is held up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Footing {
    /// An SDF landform: it is ground.
    Ground,
    /// Rooted in what it stands on (roots or a foundation below its origin).
    Rooted,
    /// Afloat (aground, it is loose).
    Floating,
    /// Carried.
    Held,
    /// Held up only by what it rests on (`rests_on`).
    Loose,
    /// A body of parts the world steps (phase N): held up by what it touches and what it is in, as
    /// its own physics says (`live::vehicles`), not by support and falling.
    Body,
}

/// How far a point is let down to see whether it comes into what it touches, in tolerances past its ball.
const LET_DOWN: [f32; 5] = [0.1, 0.3, 0.7, 1.4, 2.0];

/// Whether a ball (or a point, `ball` nought) let down comes into what is `away` from it so far down, on a face as
/// level as `level`: somewhere on the way it is in it, and goes in as fast. Flat against an upright face, a
/// point just over its rim does not: by such points a deck hung in the air, on a bough's sawn end (hand
/// test, G96).
fn comes_in(ball: f32, tol: f32, level: f32, mut away: impl FnMut(f32) -> f32) -> bool {
    let d = LET_DOWN.map(|k| away(ball + k * tol));
    (1..d.len()).any(|k| d[k] < 0.0 && d[k - 1] - d[k] >= level * (LET_DOWN[k] - LET_DOWN[k - 1]) * tol)
}

/// A region with nothing in it, for asking one SDF element alone.
pub(super) struct Nothing;

impl Region for Nothing {
    fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> Result<()> {
        out.clear();
        out.resize(points.len(), Answer::new(1e9, crate::Material::Stone));
        Ok(())
    }

    fn empty(&self) -> bool {
        true
    }

    fn describe(&mut self) -> Result<Description> {
        wasmtime::bail!("nothing to describe")
    }
}

/// `Nothing`, but already met at these distances: what is further from a point than its own is not
/// looked for.
struct Within<'a>(&'a [f32]);

impl Region for Within<'_> {
    fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> Result<()> {
        debug_assert_eq!(points.len(), self.0.len());
        out.clear();
        out.extend(self.0.iter().map(|&d| Answer::new(d, crate::Material::Stone)));
        Ok(())
    }

    fn describe(&mut self) -> Result<Description> {
        wasmtime::bail!("nothing to describe")
    }
}

/// Points of `scene`'s solid meshes (all its meshes if none is solid) at `tf`, in world space, at
/// most `CONTACT_POINTS`, taken evenly: their corners, and where there are fewer corners than that,
/// more across the faces (`moves::surface_points`), so a log whose only corners are at its ends
/// still touches the gunwales it lies across (`WORLD_PLAN.md`, phase P).
pub(super) fn solid_points(scene: &Scene, tf: PlacementTransform) -> Vec<[f32; 3]> {
    let (pts, tris) = solid_faces(scene, tf);
    if pts.len() >= CONTACT_POINTS {
        let step = pts.len().div_ceil(CONTACT_POINTS);
        return pts.into_iter().step_by(step).collect();
    }
    super::moves::surface_points(&tris, CONTACT_POINTS)
}

/// Points all over `scene`'s solid meshes, in its own frame, none of its corners, edges or faces
/// further than about `gap` from one, at most `most` (wider apart, if that is too many): one in each
/// cell half so wide, so that no edge is left bare between two.
pub(super) fn skin_points(scene: &Scene, mut gap: f32, most: usize) -> Vec<[f32; 3]> {
    let (_, tris) = solid_faces(scene, PlacementTransform::with_rot([0.0; 3], [0.0, 0.0, 0.0, 1.0], 1.0));
    loop {
        let cell = 0.5 * gap.most(1e-4);
        let mut taken = std::collections::BTreeSet::new();
        let mut out = Vec::new();
        super::moves::split_faces(&tris, gap, &mut |p| {
            if taken.insert(p.map(|c| (c / cell).floor() as i32)) {
                out.push(p);
            }
        });
        if out.len() <= most {
            return out;
        }
        gap *= 1.25;
    }
}

/// The corners, and the faces, of `scene`'s solid meshes (all its meshes if none is solid) at `tf`.
#[allow(clippy::type_complexity)]
pub(super) fn solid_faces(scene: &Scene, tf: PlacementTransform) -> (Vec<[f32; 3]>, Vec<[[f32; 3]; 3]>) {
    let has_solid = scene.instances.iter().any(|i| i.solid);
    let mut pts = Vec::new();
    let mut tris = Vec::new();
    for inst in &scene.instances {
        if has_solid && !inst.solid {
            continue;
        }
        let Some(mesh) = scene.meshes.get(inst.mesh as usize) else { continue };
        let at = |v: &crate::Vertex| {
            let s = [v.pos[0] * inst.scale[0], v.pos[1] * inst.scale[1], v.pos[2] * inst.scale[2]];
            let r = quat_rotate(inst.rot, s);
            tf.local_to_world_point([inst.pos[0] + r[0], inst.pos[1] + r[1], inst.pos[2] + r[2]])
        };
        for v in &mesh.vertices {
            pts.push(at(v));
        }
        for t in mesh.indices.as_chunks::<3>().0 {
            if let [Some(a), Some(b), Some(c)] = t.map(|k| mesh.vertices.get(k as usize)) {
                tris.push([at(a), at(b), at(c)]);
            }
        }
    }
    (pts, tris)
}

fn overlaps(lo: [f32; 3], hi: [f32; 3], blo: [f32; 3], bhi: [f32; 3]) -> bool {
    (0..3).all(|a| hi[a] >= blo[a] && lo[a] <= bhi[a])
}

impl World {
    /// Distances from `pts` to the SDF element `entry` alone, at `size`, as the world has it: its own
    /// field with the terrain's carves made since it entered the SDF (a stump the terrain was carved
    /// through is carved). Kept while the edits and the element are as they were.
    ///
    /// Given `met`, how far each point is from something already: where the element is no nearer than
    /// that, it may say anything that is no nearer. Most of a pile's points are far from most of its
    /// pieces, and finding a point's nearest triangle takes the longer the further it may be.
    pub(super) fn entry_distances(&mut self, entry: &SdfElementEntry, pts: &[[f32; 3]], size: f32, met: Option<&[f32]>) -> Option<Vec<f32>> {
        let _span = tracing::info_span!("entry_distances").entered();
        let rev = self.edits.revision();
        let log = match self.alone.get(&entry.placed.id) {
            Some((r, pl, log)) if *r == rev && *pl == entry.placed => log.clone(),
            _ => {
                let from = entry.placed.sdf_after_edits().min(self.edits.len());
                let carves = self.carves_since(from, &(entry.world_lo, entry.world_hi));
                let mut first = entry.clone();
                first.placed.after_edits = 0;
                if first.placed.promoted.is_some() {
                    first.placed.promoted = Some(0);
                }
                let log = Arc::new(ComposedLog::new_with_water(Arc::new(EditLog::from_edits(carves).ok()?), vec![first], Arc::new(WaterLog::new()), 0));
                self.alone.insert(entry.placed.id, (rev, entry.placed.clone(), log.clone()));
                log
            }
        };
        let mut out = Vec::new();
        // One with a module's own field may blend with what it is asked over, and one added to may be
        // nearer than its meshes: those are asked alone.
        match met.filter(|_| matches!(entry.source, SdfSource::PromotedMesh(_)) && !entry.has_local_add) {
            Some(met) => Composed::new(Within(met), log).sample(pts, size, &mut out).ok()?,
            None => {
                let mut asked = Composed::with_instances(Nothing, log, std::mem::take(&mut self.alone_instances));
                let done = asked.sample(pts, size, &mut out);
                self.alone_instances = asked.into_instances();
                done.ok()?
            }
        }
        // What is not solid (a cloud, a landform's water) holds nothing up and stops nothing: a point
        // in it is as far from a solid as from its surface, at least.
        Some(out.iter().map(|a| if a.material.is_solid() { a.distance } else { a.distance.abs() }).collect())
    }

    /// Distances from `pts` to the terrain alone (the areas with `edits`, no water, no elements), at
    /// `size`.
    pub(super) fn terrain_distances(&mut self, edits: Arc<EditLog>, pts: &[[f32; 3]], size: f32) -> Option<Vec<f32>> {
        let _span = tracing::info_span!("terrain_distances").entered();
        let log = ComposedLog::new_with_water(edits, Vec::new(), Arc::new(WaterLog::new()), 0);
        let mut out = Vec::new();
        Composed::new(&mut self.region.region, log).sample(pts, size, &mut out).ok()?;
        Some(out.iter().map(|a| a.distance).collect())
    }

    /// Distances from `pts` to what is solid, as one field, as walking, the eye and vehicles have
    /// it (`solid_field`): the areas, their sculpting and every SDF element in order (a lake's basin
    /// opened in the ground, a hill blended into it), but `skip` and what is carried, without water;
    /// and which element answered each point (`compose::NO_ELEMENT`: the terrain). What is not solid
    /// (a cloud) holds nothing up and stops nothing: a point in it is as far as its surface, at least.
    pub(super) fn field_distances(&mut self, pts: &[[f32; 3]], size: f32, skip: &[u32]) -> Option<(Vec<f32>, Vec<u32>)> {
        self.field_marked(pts, size, skip).map(|(d, who, _)| (d, who))
    }

    /// `field_distances`, and which points are nearest something that is not solid (the top of an
    /// area's own water): that says nothing is met there, not how far what is solid is.
    #[allow(clippy::type_complexity)]
    pub(super) fn field_marked(&mut self, pts: &[[f32; 3]], size: f32, skip: &[u32]) -> Option<(Vec<f32>, Vec<u32>, Vec<bool>)> {
        let mut left_out = skip.to_vec();
        left_out.extend(self.held_ids());
        let (out, who) = self.solid_field(pts, size, &left_out)?;
        let open: Vec<bool> = out.iter().map(|a| !a.material.is_solid()).collect();
        Some((out.iter().zip(&open).map(|(a, &open)| if open { a.distance.abs() } else { a.distance }).collect(), who, open))
    }

    /// Distances from `pts` to the terrain as the world has it: the areas, their sculpting, and what
    /// is opened in them (a lake's basin, its banks), without the other SDF elements.
    pub(super) fn terrain_field(&mut self, pts: &[[f32; 3]], size: f32) -> Option<Vec<f32>> {
        if !self.region.log.sdf_elements.iter().any(|e| matches!(&e.source, SdfSource::Wasm(c) if c.opens())) {
            let log = ComposedLog::new_with_water(self.edits.clone(), Vec::new(), Arc::new(WaterLog::new()), 0);
            let mut out = Vec::new();
            Composed::new(&mut self.region.region, log).sample(pts, size, &mut out).ok()?;
            return Some(out.iter().map(|a| if a.material.is_solid() { a.distance } else { a.distance.abs() }).collect());
        }
        let others: Vec<u32> = self.region.log.sdf_elements.iter().filter(|e| !matches!(&e.source, SdfSource::Wasm(c) if c.opens())).map(|e| e.placed.id).collect();
        self.field_distances(pts, size, &others).map(|(d, _)| d)
    }

    /// The SDF elements (landforms and promoted ones) whose bounds come within `lo..hi`, but `except`.
    pub(super) fn sdf_entries_near(&self, lo: [f32; 3], hi: [f32; 3], except: Option<u32>) -> Vec<SdfElementEntry> {
        self.region.log.sdf_elements.iter().filter(|e| Some(e.placed.id) != except && overlaps(e.world_lo, e.world_hi, lo, hi)).cloned().collect()
    }

    /// Who owns the element `id` (its `owned_by`).
    pub fn owner_of(&self, id: u32) -> Option<&str> {
        self.graph.owner_of(id)
    }

    /// The relations of declared kinds joining the element `id` to a player, as the rule book asks
    /// them (`rules::Given`: its kind, the player), whichever end each is.
    pub fn given_of(&self, id: u32) -> Vec<crate::rules::Given> {
        let node = Node::Element(id);
        self.graph
            .declared_of(&node)
            .filter_map(|r| {
                let other = if r.from == node { &r.to } else { &r.from };
                match other {
                    Node::Player(p) => Some((r.kind.name().to_string(), p.clone())),
                    _ => None,
                }
            })
            .collect()
    }

    /// Adds `rel` to the graph, noted in this action's delta.
    pub fn relate(&mut self, rel: Relation) {
        let owner_change = ownership_of(&rel);
        self.graph.add(rel, &mut self.journal);
        if let Some(id) = owner_change {
            self.requeue(id);
        }
    }

    /// Takes `rel` from the graph, noted in this action's delta.
    pub fn unrelate(&mut self, rel: &Relation) {
        self.graph.remove(rel, &mut self.journal);
        if let Some(id) = ownership_of(rel) {
            self.requeue(id);
        }
    }

    /// Undoes (or, with `again`, redoes) a change's graph delta, noted in this action's delta.
    pub(super) fn revert_graph(&mut self, delta: &GraphDelta, again: bool) {
        if again {
            self.graph.redo(delta, &mut self.journal);
        } else {
            self.graph.undo(delta, &mut self.journal);
        }
        for id in delta.added.iter().chain(&delta.removed).filter_map(ownership_of) {
            self.requeue(id);
        }
    }

    /// The relations the element `id` takes with it out of the world, taken.
    pub(super) fn unrelate_leaving(&mut self, id: u32) {
        for rel in self.graph.leaving(id) {
            self.unrelate(&rel);
        }
    }

    /// How the element `id` is held up, if it is in the world.
    pub fn footing(&self, id: u32) -> Option<Footing> {
        let pl = self.find(id)?;
        if self.is_held(id) {
            return Some(Footing::Held);
        }
        if self.is_sdf_element(pl) {
            return Some(Footing::Ground);
        }
        if self.is_vehicle(id) {
            return Some(Footing::Body);
        }
        let Some(phys) = self.physics_of(id) else { return Some(Footing::Ground) };
        // Rooted by its shape, unless its roots were found to hold in nothing (`uprooted`).
        Some(if phys.rooted && !self.graph.contains(&Relation::uprooted(id)) {
            Footing::Rooted
        } else if self.floating.get(&id).is_some_and(|c| !c.aground) {
            Footing::Floating
        } else {
            Footing::Loose
        })
    }

    /// What the element `id`, standing at `tf`, rests on: the terrain and every other element its
    /// solid geometry touches from above, within `CONTACT_TOLERANCE` of the smaller one's size.
    /// Asked of the terrain without water (a floating thing rests on nothing) and of each other
    /// element alone, at the element's own size; in order.
    pub fn contacts_at(&mut self, id: u32, tf: PlacementTransform) -> Vec<Node> {
        let _span = tracing::info_span!("contacts").entered();
        if let Some((pts, radii)) = self.carved_body(id, tf) {
            return self.touching(id, &pts, Some(&radii), CONTACT_TOLERANCE, 1e-4, LEVEL).into_keys().collect();
        }
        let Some(scene) = self.runtime.local_scene_of(id).cloned() else { return Vec::new() };
        let pts = solid_points(&scene, tf);
        self.touching(id, &pts, None, CONTACT_TOLERANCE, 1e-4, LEVEL).into_keys().collect()
    }

    /// What the points `pts` of the element `id` (each a ball of its `radii`, if given) touch from
    /// above, on a face at least as level as `level` (`LEVEL`: not too steep to lie on), within `share`
    /// of the smaller one's size (and at least `least`), and which of them touch each.
    pub(super) fn touching(&mut self, id: u32, pts: &[[f32; 3]], radii: Option<&[f32]>, share: f32, least: f32, level: f32) -> BTreeMap<Node, Vec<bool>> {
        let _span = tracing::info_span!("touching").entered();
        let mut touched = vec![false; pts.len()];
        let mut found: BTreeMap<Node, Vec<bool>> = BTreeMap::new();
        // What it stands on, not only what it touches, more loosely.
        let strict = level > 0.0 && share < CONTACT_TOLERANCE;
        let Some(phys) = self.physics_of(id) else { return found };
        if pts.is_empty() {
            return found;
        }
        let span = phys.world_span.most(1e-4);
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for p in pts {
            for a in 0..3 {
                lo[a] = lo[a].least(p[a]);
                hi[a] = hi[a].most(p[a]);
            }
        }
        let depth = (hi[1] - lo[1]).most(1e-4);
        let size = span.clamp(SMALLEST, LARGEST);
        // A field (signed) is touched from above where a point within reach of it is in it once let
        // down by that reach (its ball and the tolerance): beside a wall it is not, and a carved
        // field, which says less than the distance near the carve's lip, is not taken at its word.
        let lowered = |which: &[usize], tol: f32| which.iter().map(|&i| [pts[i][0], pts[i][1] - tol - radii.map_or(0.0, |r| r[i]), pts[i][2]]).collect::<Vec<_>>();
        // Nearer by less than `level` of the way it is let down, the face is too steep to lie on, but
        // for a point further in than the tolerance: which way it is out of there says little.
        let ball = |i: usize| radii.map_or(0.0, |r| r[i]);
        let in_it = |which: &[usize], d: &[f32], low: &[f32], tol: f32| {
            let mut mask = vec![false; pts.len()];
            for (&i, &l) in which.iter().zip(low) {
                mask[i] = l <= 0.0 && (d[i] < -tol || d[i] + ball(i) - l >= level * (tol + ball(i)));
            }
            mask
        };
        let less = |d: Vec<f32>| match radii {
            Some(r) => d.into_iter().zip(r).map(|(d, r)| d - r).collect(),
            None => d,
        };
        let mut note = |node: Node, mask: Vec<bool>, touched: &mut Vec<bool>| {
            if mask.iter().any(|&m| m) {
                for (t, m) in touched.iter_mut().zip(&mask) {
                    *t |= m;
                }
                let of = found.entry(node).or_insert_with(|| vec![false; mask.len()]);
                for (t, m) in of.iter_mut().zip(mask) {
                    *t |= m;
                }
            }
        };

        // The terrain as the world has it: the areas, the sculpting, and what elements open in them
        // (a lake's basin), without water. Each support is asked alone, not as one field: in one,
        // whichever is nearest hides the others (a piece on the lawn beside another touches both).
        let tol = (share * span).most(least);
        let terrain_d = self.terrain_field(pts, size).map(less);
        if let Some(d) = &terrain_d {
            // Those within reach are asked again, let down.
            let within: Vec<usize> = (0..pts.len()).filter(|&i| d[i] <= tol && d[i] >= -depth).collect();
            if !within.is_empty()
                && let Some(low) = self.terrain_field(&lowered(&within, tol), size)
            {
                note(Node::Terrain, in_it(&within, d, &low, tol), &mut touched);
            }
        }

        // Every other element near enough: scene elements by their solid meshes, SDF ones (native
        // or promoted) by their own field.
        let reach = (CONTACT_TOLERANCE * span).most(1e-4).most(tol);
        let (qlo, qhi) = ([lo[0] - reach, lo[1] - reach, lo[2] - reach], [hi[0] + reach, hi[1] + reach, hi[2] + reach]);
        let carried = self.held_ids();
        for other in self.scene.solid_placed_overlapping(qlo, qhi) {
            // A large viewer can have an uncarved collision proxy for a
            // promoted support. Only its edited field below decides contact.
            if other == id || carried.contains(&other) || self.find(other).is_some_and(|p| p.is_promoted()) {
                continue;
            }
            let other_span = self.physics_of(other).map_or(span, |p| p.world_span);
            let tol = (share * span.least(other_span)).most(least);
            let far = 4.0 * tol + depth;
            let its = self.scene.solids_of(other);
            // Its solid, signed: how much further off a point within `tol` of it is a little higher, and how
            // much nearer a little lower, says how level it is there. Both are asked: at the upper rim of a
            // face that stands upright only the first is so (the two halves of a trunk sawn over a ditch
            // held each other up by their sawn faces; hand test, G8).
            let sdf = self.find(other).cloned().and_then(|pl| Some((pl.transform(), self.catalog.mesh_sdf_of(&pl).ok()??)));
            let mask = pts.iter().enumerate().map(|(i, &p)| {
                let Some(d) = self.scene.nearest_of(&its, p, far.least(2.0 * (tol + ball(i)))) else { return false };
                if d - ball(i) > tol || d - ball(i) < -depth {
                    return false;
                }
                let up = |y: f32| [p[0], p[1] + y, p[2]];
                let Some((tf, sdf)) = &sdf else {
                    return self.scene.nearest_of(&its, up(tol), far).unwrap_or(far) - d >= level * tol;
                };
                let signed = |q: [f32; 3]| sdf.sample(tf.world_to_local_point(q), f32::INFINITY).map_or(far, |a| a.distance * tf.scale);
                let h = 0.25 * d.most(0.1 * tol);
                let here = signed(p);
                (signed(up(h)) - here).least(here - signed(up(-h))) >= level * h && (!strict || comes_in(ball(i), tol, level, |down| signed(up(-down))))
            });
            note(Node::Element(other), mask.collect(), &mut touched);
        }
        // The areas' own solids: a dynamic one (the pond's raft) is a node of its own, a static one
        // is the area's, as the terrain is. Signed, as fields are.
        for s in self.scene.area_solids_overlapping(qlo, qhi, &[]) {
            if self.scene.area_solid_gives_way_to(&s, span) {
                continue;
            }
            let tol = (share * span).most(least);
            let far = 4.0 * tol + depth;
            let d = less(pts.iter().map(|&p| self.scene.area_solid_distance(&s, p, far).unwrap_or(far)).collect());
            let within: Vec<usize> = (0..pts.len()).filter(|&i| d[i] <= tol && d[i] >= -depth).collect();
            if within.is_empty() {
                continue;
            }
            let low: Vec<f32> = lowered(&within, tol).into_iter().map(|p| self.scene.area_solid_distance(&s, p, far).unwrap_or(far)).collect();
            let node = if s.id == 0 { Node::Terrain } else { Node::Object(s.owner, s.id) };
            note(node, in_it(&within, &d, &low, tol), &mut touched);
        }
        // The players' bodies, signed, as fields are: what falls onto someone rests on them (when they
        // move, it is shaken: `World::shake_off`). Someone standing on it holds none of it up: a point
        // they touch counts only if, let down, it is nearer to their middle (a tiny on a deck she was
        // carving was once what the deck rested on, I2; a person on a sawn trunk what it hung from).
        let near_bodies: Vec<String> = self
            .players
            .iter()
            .filter(|(_, b)| {
                let (balls, r) = super::moves::InTheWay::of(b.feet, b.size).balls();
                balls.iter().any(|c| (0..3).all(|a| c[a] + r + reach >= qlo[a] && c[a] - r - reach <= qhi[a]))
            })
            .map(|(p, _)| p.clone())
            .collect();
        for p in near_bodies {
            let tol = (share * span).most(least);
            let far = 4.0 * tol + depth;
            let raw = self.body_distances(pts, |who| who == p, far).0;
            let d = less(raw.clone());
            let within: Vec<usize> = (0..pts.len()).filter(|&i| d[i] <= tol && d[i] >= -depth).collect();
            if within.is_empty() {
                continue;
            }
            let low = self.body_distances(&lowered(&within, tol), |who| who == p, 2.0 * far).0;
            let mut mask = vec![false; pts.len()];
            for (&i, &l) in within.iter().zip(&low) {
                mask[i] = raw[i] - l >= level * (tol + ball(i));
            }
            note(Node::Player(p), mask, &mut touched);
        }
        for entry in self.sdf_entries_near(qlo, qhi, Some(id)) {
            // What opens is the terrain's, asked with it.
            if carried.contains(&entry.placed.id) || matches!(&entry.source, SdfSource::Wasm(c) if c.opens()) {
                continue;
            }
            // Keep the promoted field active even for a much bigger rider.
            let size = if entry.placed.is_promoted() { size.least(entry.placed.scale * crate::compose::PROMOTED_SDF_MAX_SIZE_RATIO) } else { size };
            let ext = (0..3).map(|a| entry.world_hi[a] - entry.world_lo[a]).fold(0.0f32, f32::most);
            let tol = (share * span.least(ext)).most(least);
            // Its field is never nearer than its bounds: none of `pts` within `tol` of those (less
            // its ball), it touches none of them, and is not asked.
            let beyond = |i: usize, p: &[f32; 3]| {
                let d = [0, 1, 2].map(|a| (entry.world_lo[a] - p[a]).most(p[a] - entry.world_hi[a]).most(0.0));
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() - entry.world_blend - radii.map_or(0.0, |r| r[i]) > tol
            };
            let near: Vec<usize> = (0..pts.len()).filter(|&i| !beyond(i, &pts[i])).collect();
            if near.is_empty() {
                continue;
            }
            let asked: Vec<[f32; 3]> = near.iter().map(|&i| pts[i]).collect();
            // Further than a little past its reach, it makes no matter how far.
            let reaches: Vec<f32> = near.iter().map(|&i| 2.0 * (tol + ball(i))).collect();
            let Some(d) = self.entry_distances(&entry, &asked, size, Some(&reaches)) else { continue };
            // Of those, the ones within reach are asked again, let down.
            let within: Vec<usize> = near.iter().zip(&d).filter(|&(&i, d)| d - ball(i) <= tol && d - ball(i) >= -depth).map(|(&i, _)| i).collect();
            if within.is_empty() {
                continue;
            }
            let shallow = vec![tol; within.len()];
            if let Some(low) = self.entry_distances(&entry, &lowered(&within, tol), size, Some(&shallow)) {
                let mut its = vec![f32::INFINITY; pts.len()];
                for (&i, d) in near.iter().zip(&d) {
                    its[i] = d - ball(i);
                }
                let mut mask = in_it(&within, &its, &low, tol);
                let over: Vec<usize> = (0..pts.len()).filter(|&i| mask[i] && strict && its[i] >= -tol).collect();
                let steps: Vec<Vec<f32>> = LET_DOWN.iter().filter_map(|k| {
                    let there: Vec<[f32; 3]> = over.iter().map(|&i| [pts[i][0], pts[i][1] - ball(i) - k * tol, pts[i][2]]).collect();
                    self.entry_distances(&entry, &there, size, None)
                }).collect();
                if steps.len() == LET_DOWN.len() {
                    for (j, &i) in over.iter().enumerate() {
                        let mut k = 0;
                        mask[i] = comes_in(ball(i), tol, level, |_| { k += 1; steps[k - 1][j] });
                    }
                }
                note(Node::Element(entry.placed.id), mask, &mut touched);
            }
        }
        // What only the whole field has: where a hill is blended into the lawn, the crease between
        // them is filled, which neither alone has, and falls stop on it (`obstacle_distances`). A
        // point no support above touched, but the field does, touches whichever answers it there;
        // one buried in it however deep too (a hill laid over a bench holds it: it cannot fall).
        // When no non-opening SDF element is within blend reach of `pts`, the whole field equals
        // `terrain_field` already sampled above, so we only need to check buried points (`d < -depth`).
        let rest: Vec<usize> = (0..pts.len()).filter(|&i| !touched[i]).collect();
        if !rest.is_empty() {
            let max_r = radii.map_or(0.0, |r| r.iter().copied().fold(0.0f32, f32::most));
            let has_nearby_sdf = self.region.log.sdf_elements.iter().any(|e| {
                e.placed.id != id
                    && !carried.contains(&e.placed.id)
                    && !matches!(&e.source, SdfSource::Wasm(c) if c.opens())
                    && {
                        let pad = tol + max_r + e.world_blend;
                        e.world_hi[0] + pad >= lo[0]
                            && e.world_lo[0] - pad <= hi[0]
                            && e.world_hi[2] + pad >= lo[2]
                            && e.world_lo[2] - pad <= hi[2]
                            && e.world_hi[1] + pad + tol + max_r >= lo[1]
                            && e.world_lo[1] - pad <= hi[1]
                    }
            });
            if has_nearby_sdf {
                let asked: Vec<[f32; 3]> = rest.iter().map(|&i| pts[i]).collect();
                if let Some((d, _)) = self.field_distances(&asked, size, &[id]) {
                    let mut its = vec![f32::INFINITY; pts.len()];
                    for (&i, d) in rest.iter().zip(&d) {
                        its[i] = d - ball(i);
                    }
                    let within: Vec<usize> = rest.iter().copied().filter(|&i| its[i] <= tol).collect();
                    if !within.is_empty()
                        && let Some((low, who)) = self.field_distances(&lowered(&within, tol), size, &[id])
                    {
                        let mut by: BTreeMap<Node, Vec<bool>> = BTreeMap::new();
                        let lies = in_it(&within, &its, &low, tol);
                        for (k, &i) in within.iter().enumerate() {
                            if lies[i] {
                                let node = if who[k] == crate::compose::NO_ELEMENT { Node::Terrain } else { Node::Element(who[k]) };
                                by.entry(node).or_insert_with(|| vec![false; pts.len()])[i] = true;
                            }
                        }
                        for (node, mask) in by {
                            note(node, mask, &mut touched);
                        }
                    }
                }
            } else if let Some(d) = &terrain_d {
                let within: Vec<usize> = rest.into_iter().filter(|&i| d[i] < -depth).collect();
                if !within.is_empty()
                    && let Some(low) = self.terrain_field(&lowered(&within, tol), size)
                {
                    note(Node::Terrain, in_it(&within, d, &low, tol), &mut touched);
                }
            }
        }
        found
    }

    /// Writes what the element `id` rests on where it now is: its real contacts if it is loose, and those of what
    /// is fastened to it (they are one body; it does not rest on that itself), nothing if it is rooted, afloat or
    /// ground. Returns what it rests on.
    pub fn settle_relations(&mut self, id: u32) -> Vec<Node> {
        let Some(tf) = self.find(id).map(|pl| pl.transform()) else { return Vec::new() };
        let mut supports = if self.footing(id) == Some(Footing::Loose) { self.contacts_at(id, tf) } else { Vec::new() };
        let tied = if self.footing(id) == Some(Footing::Loose) { self.graph.tied_to(id) } else { Vec::new() };
        if !tied.is_empty() {
            for &e in &tied {
                let Some(at) = self.find(e).map(|pl| pl.transform()) else { continue };
                supports.extend(self.contacts_at(e, at));
            }
            supports.retain(|on| on.clone().element().is_none_or(|on| on != id && !tied.contains(&on)));
            supports.sort();
            supports.dedup();
        }
        self.rest_on(id, &supports);
        supports
    }

    /// Sets the element `id`'s `rests_on` to exactly `supports`.
    pub fn rest_on(&mut self, id: u32, supports: &[Node]) {
        for old in self.graph.supports_of(id) {
            if !supports.contains(&old) {
                self.unrelate(&Relation::rests_on(id, old));
            }
        }
        for s in supports {
            self.relate(Relation::rests_on(id, s.clone()));
        }
    }

    /// The element `id` has moved: what rested on it, or was fixed to it, is so no longer, and it
    /// no longer fills or is fixed to what it was.
    pub(super) fn unrelate_moved(&mut self, id: u32) {
        self.unrelate_moved_together(&[id]);
    }

    /// The elements `ids` have moved as one: what ties or rests them on one another stays.
    pub(super) fn unrelate_moved_together(&mut self, ids: &[u32]) {
        for &id in ids {
            let node = Node::Element(id);
            let among = |n: &Node| *n != node && n.clone().element().is_some_and(|e| ids.contains(&e));
            let mut gone: Vec<Relation> = self
                .graph
                .touching(&node)
                .into_iter()
                .filter(|r| (r.to == node && crate::graph::Graph::rests_on_host(r.kind)) || (r.from == node && matches!(r.kind, Kind::AttachedTo | Kind::Fills)))
                .collect();
            // And its declared relations whose kinds end when it is moved (phase O).
            gone.extend(self.graph.ended_by_moving(&node));
            for r in gone.into_iter().filter(|r| !among(&r.from) && !among(&r.to)) {
                self.unrelate(&r);
            }
        }
    }

    /// The placed scene element (unpromoted or promoted, never an SDF landform or carried element)
    /// whose actual solid surface lies at `p` (within `5 %` of `size`, at least `2 mm`), the
    /// nearest. Used by aiming so overlapping AABBs of neighbouring pieces (such as a fallen trunk
    /// lying behind its stump) never hijack strokes aimed at another piece or at the terrain.
    pub fn scene_element_at(&mut self, p: [f32; 3], size: f32) -> Option<u32> {
        let tol = (0.05 * size).most(2e-3);
        let lo = [p[0] - tol, p[1] - tol, p[2] - tol];
        let hi = [p[0] + tol, p[1] + tol, p[2] + tol];
        let held = self.held_ids();
        let mut best: Option<(f32, u32)> = None;
        let mut consider = |d: f32, id: u32| {
            if d <= tol && best.is_none_or(|(bd, bi)| d < bd || (d == bd && id < bi)) {
                best = Some((d, id));
            }
        };
        for id in self.scene.solid_placed_overlapping(lo, hi) {
            if held.contains(&id) || self.find(id).is_none_or(|pl| self.is_sdf_element(pl)) {
                continue;
            }
            if let Some(d) = self.scene.distance_to_solids_of(id, p, tol) {
                consider(d, id);
            }
        }
        let sample_size = size.clamp(SMALLEST, LARGEST);
        for entry in self.sdf_entries_near(lo, hi, None).into_iter().filter(|e| !held.contains(&e.placed.id)) {
            if !entry.placed.is_promoted() || self.is_sdf_element(&entry.placed) {
                continue;
            }
            if let Some(d) = self.entry_distances(&entry, &[p], sample_size, None) {
                consider(d[0].abs(), entry.placed.id);
            }
        }
        best.map(|(_, id)| id)
    }

    /// What the opening pointed at by `o` is in: the thing solid just behind its wall (the terrain,
    /// or an SDF element, most deeply), or else the scene element whose solid the wall is.
    pub fn host_at(&mut self, o: Opening) -> Option<Node> {
        let eps = (0.05 * o.size).most(1e-3);
        let n = o.normal;
        let p = [o.target[0] - n[0] * eps, o.target[1] - n[1] * eps, o.target[2] - n[2] * eps];
        let size = o.size.clamp(SMALLEST, LARGEST);
        let mut best: Option<(f32, Node)> = None;
        let mut consider = |d: f32, node: Node| {
            if d < 0.0 && best.as_ref().is_none_or(|(b, _)| d < *b) {
                best = Some((d, node));
            }
        };
        let edits = self.edits.clone();
        if let Some(d) = self.terrain_distances(edits, &[p], size) {
            consider(d[0], Node::Terrain);
        }
        for entry in self.sdf_entries_near(p, p, None) {
            if let Some(d) = self.entry_distances(&entry, &[p], size, None) {
                consider(d[0], Node::Element(entry.placed.id));
            }
        }
        if let Some((_, node)) = best {
            return Some(node);
        }
        // A scene element's meshes say how far, not which side: the nearest within the wall's reach.
        let reach = 2.0 * eps;
        let mut nearest: Option<(f32, u32)> = None;
        for owner in self.scene.solid_placed_overlapping([p[0] - reach, p[1] - reach, p[2] - reach], [p[0] + reach, p[1] + reach, p[2] + reach]) {
            if let Some(d) = self.scene.distance_to_solids_of(owner, p, reach)
                && nearest.is_none_or(|(b, _)| d < b)
            {
                nearest = Some((d, owner));
            }
        }
        nearest.map(|(_, id)| Node::Element(id))
    }

    /// What the terrain carve `edit`, about to be the edit log's `index`th, carves into: the terrain
    /// if there was any within it, and every SDF element (landform or promoted) it reaches inside,
    /// with `promoted` (those it promotes now, not yet in the SDF).
    pub(super) fn carved_by_edit(&mut self, edit: &Edit, promoted: &[u32], left: &[u32]) -> Vec<Node> {
        if edit.op != Op::Carve {
            return Vec::new();
        }
        let size = edit.stamp_size.clamp(SMALLEST, LARGEST);
        let reach = edit.shape.radius();
        let mut found = BTreeSet::new();
        let edits = self.edits.clone();
        if self.terrain_distances(edits, &[edit.center], size).is_some_and(|d| d[0] < reach) {
            found.insert(Node::Terrain);
        }
        let (lo, hi) = edit.influence_bounds();
        for entry in self.sdf_entries_near(lo, hi, None) {
            if left.contains(&entry.placed.id) || edit.spare.is_some_and(|sp| sp.holds_grown(entry.world_lo, entry.world_hi, edit.blend)) {
                continue;
            }
            if self.entry_distances(&entry, &[edit.center], size, None).is_some_and(|d| d[0] < reach) {
                found.insert(Node::Element(entry.placed.id));
            }
        }
        found.extend(promoted.iter().map(|&id| Node::Element(id)));
        found.into_iter().collect()
    }

    /// The basins water has come into since `before`, as (water body, the terrain edit whose carve
    /// it fills: the last carve of that shape there).
    pub(super) fn newly_flooded(&self, before: &WaterLog) -> Vec<(u32, u32)> {
        let had = |id: u32, basin: &WaterBasin| before.bodies().iter().any(|b| b.id == id && b.basins.contains(basin));
        let mut out = BTreeSet::new();
        for body in self.water.bodies() {
            for basin in body.basins.iter().filter(|b| !had(body.id, b)) {
                if let Some(i) = self.edits.edits().iter().rposition(|e| e.op == Op::Carve && WaterBasin::from_edit(e) == *basin) {
                    out.insert((body.id, i as u32));
                }
            }
        }
        out.into_iter().collect()
    }

    /// Whether the element `id` is held up by the graph: it rests on, or is attached to, something.
    pub fn is_held_up(&self, id: u32) -> bool {
        let node = Node::Element(id);
        self.graph.out_of(&node).any(|r| self.graph.holds_up(r.kind))
    }

    /// Whether the element `id` stays where it was set down: something holds it up, its roots are in
    /// something, or it needs neither.
    pub fn stands(&mut self, id: u32) -> bool {
        let Some(tf) = self.find(id).map(|p| p.transform()) else { return false };
        self.is_held_up(id) || match self.footing(id) {
            Some(Footing::Rooted) => self.roots_hold(id) || !self.contacts_at(id, tf).is_empty(),
            Some(Footing::Ground | Footing::Floating | Footing::Body) => true,
            Some(Footing::Loose | Footing::Held) | None => false,
        }
    }

    /// The graph of a save written without one (by hand, or by a test): each element owned by
    /// whoever placed it, and every loose one resting on what it touches.
    pub(super) fn derive_graph(&mut self) {
        let ids: Vec<(u32, Option<String>)> = self.placed.iter().map(|pl| (pl.id, pl.author.clone())).collect();
        for (id, author) in ids {
            if let Some(a) = author {
                self.relate(Relation::owned_by(id, &a));
            }
            self.settle_relations(id);
        }
    }

    /// Everything noted in the graph since this was last asked.
    pub(super) fn take_journal(&mut self) -> GraphDelta {
        std::mem::take(&mut self.journal)
    }
}
