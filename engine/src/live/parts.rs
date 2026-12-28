//! Carving what an element's script moves (hand test, G39): a door's leaf is a solid of its own, so a
//! hole sawn through it is in the leaf and swings with it, and the frame about it is left as it was.
//!
//! A stroke is made on every solid it reaches: the element's body (its `local_edits`, the SDF layer),
//! and each moving part, where that is now (`PlacedElement::part_edits`, each in the part's own frame,
//! and so good wherever the script moves it after). The part stays in the scene layer, its mesh made
//! again (`fastened::carve_moving`).

use std::sync::Arc;

use crate::compose::{PartEdit, PlacementTransform};
use crate::cut::world_edit_to_local;
use crate::edit::{Edit, Shape};

use super::{ElementBrush, World};

/// How far from its middle `edit` changes anything, at most, and a hair.
pub(super) fn brush_reach(edit: &Edit) -> f32 {
    let far = match edit.shape {
        Shape::Sphere { radius } => radius,
        Shape::Box { half, .. } => (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt(),
        Shape::Cylinder { radius, half_height, .. } => (radius * radius + half_height * half_height).sqrt(),
    };
    far + edit.blend + 1e-3
}

/// Whether `edit`, in the frame of `sdf`, comes near enough that solid to change it.
fn reaches(edit: &Edit, sdf: &crate::mesh_sdf::MeshSdf) -> bool {
    let reach = brush_reach(edit);
    let (lo, hi, c) = (sdf.lo(), sdf.hi(), edit.center);
    (0..3).all(|a| c[a] >= lo[a] - reach && c[a] <= hi[a] + reach) && sdf.sample(c, f32::INFINITY).is_some_and(|a| a.distance <= reach)
}

impl World {
    /// The moving solids of the element `id` that `edit` (in the world) reaches where they are now:
    /// each one's number, and what a stroke on it alone is checked against (`element_brush`).
    pub(super) fn part_brushes(&self, id: u32, edit: &Edit) -> Vec<(u32, ElementBrush)> {
        let (Some(pl), Some(scene)) = (self.find(id), self.runtime.whole_scene_of(id)) else { return Vec::new() };
        let mut out = Vec::new();
        for inst in scene.instances.iter().filter(|i| scene.is_moving_solid(i)) {
            // Gone from the world, it has been carved away.
            let Some(now) = self.scene.dynamic.get(&(id, inst.id)).filter(|l| l.visible) else { continue };
            let frame = PlacementTransform::with_rot(now.instance.pos, now.instance.rot, pl.scale);
            let Some((_, sdf)) = crate::fastened::part_alone(scene, inst) else { continue };
            if !reaches(&world_edit_to_local(edit, frame), &sdf) {
                continue;
            }
            let own: Vec<Edit> = pl.part_edits.iter().filter(|e| e.part == inst.id).map(|e| e.edit).collect();
            out.push((inst.id, (frame, Arc::new(sdf), own.clone(), own)));
        }
        out
    }

    /// The solids of the element `id` that `edit` (in the world) reaches: its body (`None`) and its
    /// moving parts, the one `hit` is on first. Its body, if it reaches none.
    pub(super) fn brushes(&mut self, id: u32, edit: &Edit, hit: [f32; 3]) -> Vec<(Option<u32>, ElementBrush)> {
        let mut out: Vec<(Option<u32>, ElementBrush)> = self.part_brushes(id, edit).into_iter().map(|(part, b)| (Some(part), b)).collect();
        if let Some(body) = self.element_brush(id)
            && (out.is_empty() || reaches(&world_edit_to_local(edit, body.0), &body.1))
        {
            out.insert(0, (None, body));
        }
        let off = |(_, (tf, sdf, _, edits)): &(Option<u32>, ElementBrush)| {
            let at = tf.world_to_local_point(hit);
            sdf.sample(at, f32::INFINITY).map_or(f32::INFINITY, |a| edits.iter().fold(a, |a, e| e.apply(at, a)).distance.abs() * tf.scale)
        };
        if let Some(nearest) = (0..out.len()).map(|i| (off(&out[i]), i)).min_by(|a, b| a.0.total_cmp(&b.0)) {
            out.swap(0, nearest.1);
        }
        out
    }

    /// The strokes `edit` (in the world) makes on the moving solids of the elements it reaches, each
    /// told of with its element: a stroke on the ground beside an open door reaches its leaf.
    /// Not on those of `left`, which it leaves alone.
    pub(super) fn part_strokes(&self, edit: &Edit, left: &[u32]) -> Vec<(u32, PartEdit)> {
        let (lo, hi) = edit.influence_bounds();
        let mut out = Vec::new();
        for id in self.scene.solid_placed_overlapping(lo, hi) {
            if left.contains(&id) || edit.spare.is_some_and(|sp| self.world_box(id).is_some_and(|(blo, bhi)| sp.holds_grown(blo, bhi, edit.blend))) {
                continue;
            }
            out.extend(self.part_brushes(id, edit).into_iter().map(|(part, b)| (id, PartEdit { part, edit: world_edit_to_local(edit, b.0) })));
        }
        out
    }

    /// Records strokes on moving parts, and shows their elements so.
    pub(super) fn carve_parts_of(&mut self, strokes: &[(u32, PartEdit)]) {
        for &(id, stroke) in strokes {
            if let Some(i) = self.index_of(id) {
                self.placed[i].part_edits.push(stroke);
            }
        }
        self.parts_changed(strokes);
    }

    /// Takes such strokes back out (the last alike of each).
    pub(super) fn uncarve_parts_of(&mut self, strokes: &[(u32, PartEdit)]) {
        for (id, stroke) in strokes.iter().rev() {
            if let Some(i) = self.index_of(*id)
                && let Some(k) = self.placed[i].part_edits.iter().rposition(|e| e == stroke)
            {
                self.placed[i].part_edits.remove(k);
            }
        }
        self.parts_changed(strokes);
    }

    fn parts_changed(&mut self, strokes: &[(u32, PartEdit)]) {
        let ids: std::collections::BTreeSet<u32> = strokes.iter().map(|s| s.0).collect();
        for id in ids {
            self.dirty = true;
            self.sync_carving(id);
        }
    }

    /// The stroke an `ElementSdfEdit` made, in the world, where what it was made on is now.
    pub(super) fn element_stroke(&self, id: u32, edit: Option<&Edit>, parts: &[PartEdit]) -> Option<Edit> {
        let pl = self.find(id)?;
        if let Some(e) = edit {
            return Some(crate::cut::local_edit_to_world(e, pl.transform()));
        }
        let e = parts.first()?;
        let at = self.scene.dynamic.get(&(id, e.part)).map(|l| (l.instance.pos, l.instance.rot));
        let tf = at.map_or(pl.transform(), |(pos, rot)| PlacementTransform::with_rot(pos, rot, pl.scale));
        Some(crate::cut::local_edit_to_world(&e.edit, tf))
    }
}
