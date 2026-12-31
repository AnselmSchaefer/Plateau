//! What a change to the ground would bury (`ISLAND_PLAN.md`, I2; `docs/ISLAND_BASELINE.md`, "I2 ·
//! Preserve existing work and occupants"): a landform laid over a bench, a lake taken away from
//! round a tiny swimming in it (the ground it held back comes again), a stroke that adds soil over
//! someone. Before the change is made, the field is made as it would leave it, and each player and
//! each solid element in its reach is asked again: what was clear and would be in solid ground
//! refuses the whole change, and the refusal names it.
//!
//! A player is asked at the middle of their body and at their eye. An element is asked at points of
//! its solid surface, at most `POINTS` of them: one newly deeper than `DEPTH` (or `SHARE` of its
//! least extent, for a small thing) under ground is buried. Both fields leave out the elements
//! asked about, so a carved one is not mistaken for the ground about it.

use std::sync::Arc;

use crate::compose::PlacedElement;
use crate::edit::Edit;
use crate::math::Exact;

use super::World;
use super::shared::Box3;

/// How far an element's surface may newly be under ground and not be buried, in metres.
const DEPTH: f32 = 0.01;
/// The same, as a share of the element's least extent (a tiny's house is buried by less).
const SHARE: f32 = 0.05;
/// The most surface points asked of one element.
const POINTS: usize = 512;

/// A change to the field, asked before it is made.
#[derive(Clone, Copy)]
pub(super) enum Change<'a> {
    /// A landform laid (not yet in the world).
    Lay(&'a PlacedElement),
    /// A landform taken away.
    Lift(u32),
    /// A stroke on the ground.
    Stroke(&'a Edit),
    /// The stroke `edit`, at its place in the strokes, taken out (undone).
    Unstroke(&'a Edit, usize),
}

/// Something asked: a player, or an element, with the points asked of it and how deep they may go.
struct Asked {
    who: String,
    points: Vec<[f32; 3]>,
    size: f32,
    depth: f32,
}

impl World {
    /// Why `change` may not be made, if it would bury a player (but those `spared`, whom the change
    /// lifts out itself) or a solid element: none if it buries nothing.
    pub(super) fn buries(&mut self, change: Change<'_>, spared: &[&str]) -> Option<String> {
        self.buries_but(change, spared, &[])
    }

    /// `buries`, not asking about the elements `moved` (those an undo puts back where they were
    /// with the change: a tree that fell into a bowl stands again as the bowl is filled).
    pub(super) fn buries_but(&mut self, change: Change<'_>, spared: &[&str], moved: &[u32]) -> Option<String> {
        let _span = tracing::info_span!("buries").entered();
        let bounds = |pl: &PlacedElement| self.sdf_bounds_of(pl).map(|b| pl.transform().world_influence_bounds(b));
        let (reach, lifted) = match change {
            Change::Lay(pl) if self.is_sdf_element(pl) => (bounds(pl), None),
            Change::Lift(id) => {
                let pl = self.find(id).filter(|pl| self.is_sdf_element(pl))?.clone();
                (bounds(&pl), Some(id))
            }
            Change::Stroke(edit) | Change::Unstroke(edit, _) => (Some(edit.influence_bounds()), None),
            Change::Lay(_) => return None,
        };
        let Some(reach) = reach else { return Some("cannot check burial: missing landform bounds".into()) };
        let mut asked = self.players_in(reach, spared);
        let mut ids = self.solids_in(reach, lifted);
        ids.retain(|id| !moved.contains(id));
        for &id in &ids {
            let Some(solid) = self.element_asked(id) else {
                return Some(format!("cannot check burial of {}", self.element_name(id)));
            };
            asked.push(solid);
        }
        if asked.is_empty() {
            return None;
        }
        let before = self.composed_without(&ids);
        let after = match change {
            Change::Lay(pl) => self.composed_as(self.edits.clone(), &ids, Some(pl)),
            Change::Lift(id) => {
                let mut out = ids.clone();
                out.push(id);
                self.composed_without(&out)
            }
            Change::Stroke(edit) => {
                let mut next = (*self.edits).clone();
                if let Err(e) = next.push(*edit) {
                    return Some(format!("cannot check burial: {e}"));
                }
                self.composed_as(Arc::new(next), &ids, None)
            }
            Change::Unstroke(_, index) => {
                let mut next = (*self.edits).clone();
                if next.remove(index).is_none() {
                    return Some("cannot check burial: missing stroke".into());
                }
                self.composed_as(Arc::new(next), &ids, None)
            }
        };
        let kept = std::mem::replace(&mut self.region.log, before);
        let was = self.depths(&asked);
        self.region.log = after;
        let is = self.depths(&asked);
        self.region.log = kept;
        let (was, is) = match (was, is) {
            (Ok(was), Ok(is)) => (was, is),
            (Err(e), _) | (_, Err(e)) => return Some(format!("cannot check burial: {e:#}")),
        };
        let buried = asked.iter().zip(was.iter().zip(&is)).find(|(a, (w, i))| w.iter().zip(i.iter()).any(|(w, i)| *i < -a.depth && *w >= -a.depth))?.0;
        let what = match change {
            Change::Lay(pl) => format!("{} would bury", self.catalog.get(&pl.module).map_or("it", |c| c.name.as_str())),
            Change::Lift(id) => format!("taking {} away would bury", self.element_name(id)),
            Change::Stroke(_) => "it would bury".to_string(),
            Change::Unstroke(..) => "undoing it would bury".to_string(),
        };
        Some(format!("{what} {}", buried.who))
    }

    /// Each player in `reach` but those `spared`, asked at the middle of their body and their eye.
    fn players_in(&self, (lo, hi): Box3, spared: &[&str]) -> Vec<Asked> {
        self.players
            .iter()
            .filter(|(p, _)| !spared.contains(&p.as_str()))
            .filter_map(|(p, b)| {
                let eye = b.eye().map(|c| c as f32);
                let middle = [b.feet[0] as f32, (b.feet[1] + 0.5 * b.size as f64) as f32, b.feet[2] as f32];
                let points = vec![middle, eye];
                let pad = b.size;
                points.iter().any(|q| (0..3).all(|a| q[a] >= lo[a] - pad && q[a] <= hi[a] + pad)).then(|| Asked { who: p.clone(), points, size: b.size, depth: 0.0 })
            })
            .collect()
    }

    /// The solid elements whose boxes meet `reach`, not carried or falling, nor `lifted`: plain
    /// ones by their drawn solids, carved ones by their records.
    fn solids_in(&self, (lo, hi): Box3, lifted: Option<u32>) -> Vec<u32> {
        let mut ids = self.scene.solid_placed_overlapping(lo, hi);
        for pl in &self.placed {
            if pl.is_promoted() && self.world_box(pl.id).is_some_and(|(a, b)| (0..3).all(|k| b[k] >= lo[k] && a[k] <= hi[k])) {
                ids.push(pl.id);
            }
        }
        let held = self.held_ids();
        ids.retain(|id| Some(*id) != lifted && !held.contains(id) && !self.falling.iter().any(|f| f.id == *id) && self.find(*id).is_some_and(|pl| !self.is_sdf_element(pl)));
        ids.sort_unstable();
        ids.dedup();
        ids
    }

    /// The element `id` asked at points of its solid surface, where it is now.
    fn element_asked(&mut self, id: u32) -> Option<Asked> {
        let pl = self.find(id)?.clone();
        let mut points = Vec::new();
        let solids = self.scene.solids_of(id);
        if solids.is_empty() {
            // Carved, its solid is in the field: its scene's, where it is placed.
            let scene = self.runtime.local_scene_of(id)?;
            let tf = pl.transform();
            for inst in scene.instances.iter().filter(|i| i.solid) {
                let Some(mesh) = scene.meshes.get(inst.mesh as usize) else { continue };
                // (Not where it is carved away: a bough sawn off has the whole tree's scene.)
                let there = |p: &[f32; 3]| pl.local_edits.iter().fold(crate::Answer::new(0.0, crate::Material::Wood), |a, e| e.apply(*p, a)).distance <= 0.0;
                points.extend(mesh.vertices.iter().map(|v| crate::scene::instance_local_to_world(v.pos, inst)).filter(there).map(|p| tf.local_to_world_point(p)));
            }
            if points.is_empty() {
                points = self.cells_of(id)?.world(tf);
            }
        } else {
            for l in solids {
                for tri in self.scene.mesh_triangles(id, l.instance.mesh) {
                    points.extend(tri.iter().map(|p| crate::scene::instance_local_to_world(*p, &l.instance)));
                }
            }
        }
        if points.is_empty() {
            return None;
        }
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for p in &points {
            for a in 0..3 {
                lo[a] = lo[a].least(p[a]);
                hi[a] = hi[a].most(p[a]);
            }
        }
        let least = (0..3).map(|a| hi[a] - lo[a]).fold(f32::INFINITY, |m, e| m.least(e));
        if points.len() > POINTS {
            let step = points.len().div_ceil(POINTS);
            points = points.into_iter().step_by(step).collect();
        }
        Some(Asked { who: self.element_name(id), points, size: pl.stamp_size, depth: DEPTH.least(SHARE * least) })
    }

    /// How far inside solid ground each point asked is (negative inside, water is not), in the
    /// field the region has now.
    fn depths(&mut self, asked: &[Asked]) -> crate::Result<Vec<Vec<f32>>> {
        let mut out = Vec::new();
        asked
            .iter()
            .map(|a| {
                crate::chunk::sample(&mut self.region, &a.points, a.size, &mut out)?;
                if out.len() != a.points.len() || out.iter().any(|s| !s.distance.is_finite()) {
                    wasmtime::bail!("invalid ground samples near {}", a.who);
                }
                Ok(out.iter().map(|s| if s.material.is_solid() { s.distance } else { s.distance.most(0.0) }).collect())
            })
            .collect()
    }
}
