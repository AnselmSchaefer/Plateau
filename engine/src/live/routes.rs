//! Routes kept passable (`WORLD_PLAN.md`, V): a river's channel, a path's and a road's clear volume
//! stay open on every tile, owned or not, played alone or with others. Nothing is placed, dropped or
//! shoved into one, and no stroke raises ground into one; what floats (a boat, a raft) is a craft
//! on the river, not in its way. What stands in one all the same (it fell there, or was there
//! before) anyone moves to the nearest place beside it, locked or not. A thing placed across a
//! river in the wilderness is everyone's crossing, and stays.

use std::sync::Arc;

use super::World;
use super::action::{Actor, Outcome};
use super::relations::Nothing;
use super::shared::corners_box;
use crate::compose::{Composed, ComposedLog, PlacedElement, SdfElementEntry};
use crate::edit::EditLog;
use crate::landscape::{WayKind, way_nearest};
use crate::math::Exact;
use crate::physics::material_props;
use crate::water::WaterLog;
use crate::{Material, Region};

/// Headroom a river keeps clear over its water: a seated rower's, at a person's size.
pub const ROWER_HEADROOM: f32 = 1.2;
/// Height a path or road keeps clear over its surface: a person's head and a little more.
pub const HEAD_HEIGHT: f32 = 2.0;
/// Samples a side of an element's box when asking whether its solid enters a route.
const ROUTE_SAMPLES: usize = 12;
/// How far beside a route one looks for a place to move what stands in it, past its width and the
/// thing's own: metres.
const BESIDE: f32 = 6.0;

/// A route's clear volume: along its points, out to `half` its width either side, from `below` its
/// level to `above` it; `what` it is, as a refusal names it.
struct Clear<'a> {
    points: &'a [[f32; 3]],
    half: f32,
    below: f32,
    above: f32,
    what: &'static str,
}

impl World {
    /// Why `pl` may not stand where it is, if it may not: a solid of it would enter a route's clear
    /// volume (V, "Routes kept passable", on every tile and by its owner too): a river's channel (its
    /// water's width, from its bed to `ROWER_HEADROOM` over its water), or a path's or road's width
    /// to `HEAD_HEIGHT` over it. A bridge whose deck spans above the channel passes; a tree in the
    /// river does not; a landform's ground is asked as a thing's solid is; what floats is a craft.
    pub(super) fn blocks_route(&mut self, pl: &PlacedElement) -> Option<String> {
        self.atlas.land()?;
        let what = if self.is_sdf_element(pl) {
            self.landform_enters_route(pl)?
        } else {
            let sdf = self.catalog.mesh_sdf_of(pl).ok().flatten()?;
            return self.solid_in_route(pl, &sdf);
        };
        Some(format!("it would stand in {what}: routes are kept passable"))
    }

    /// `blocks_route` for the scene element `pl` whose solid is `sdf`.
    pub(super) fn solid_in_route(&self, pl: &PlacedElement, sdf: &crate::mesh_sdf::MeshSdf) -> Option<String> {
        self.atlas.land()?;
        let b = sdf.bounds();
        let tf = pl.transform();
        let (lo, hi) = corners_box(tf, b.lo, b.hi);
        let what = self.route_points(lo, hi).into_iter().find(|(p, _)| sdf.sample(tf.world_to_local_point(*p), 1e-3).is_some_and(|a| a.distance < 0.0))?.1;
        if self.is_craft(pl) {
            return None;
        }
        Some(format!("it would stand in {what}: routes are kept passable"))
    }

    /// Whether the element `id` stands in a route's way (and anyone may move it aside,
    /// `Action::Clear`).
    pub fn in_routes_way(&mut self, id: u32) -> bool {
        self.find(id).cloned().is_some_and(|pl| self.blocks_route(&pl).is_some())
    }

    /// The route a landform's own ground (asked alone, as it would be placed) enters, if one.
    fn landform_enters_route(&mut self, pl: &PlacedElement) -> Option<&'static str> {
        let el = self.catalog.get(&pl.module)?.clone();
        let bounds = el.sdf_bounds_for(&pl.params)?;
        let entry = SdfElementEntry::new(pl.clone(), el.compiled.clone(), bounds);
        let near = self.route_points(entry.world_lo, entry.world_hi);
        if near.is_empty() {
            return None;
        }
        let pts: Vec<[f32; 3]> = near.iter().map(|(p, _)| *p).collect();
        let log = Arc::new(ComposedLog::new_with_water(Arc::new(EditLog::new()), vec![entry], Arc::new(WaterLog::new()), 0));
        let mut out = Vec::new();
        Composed::new(Nothing, log).sample(&pts, pl.stamp_size.clamp(crate::SMALLEST, crate::LARGEST), &mut out).ok()?;
        near.iter().zip(&out).find(|(_, a)| a.distance < 0.0 && a.material != Material::Water).map(|((_, what), _)| *what)
    }

    /// Whether `pl` is a craft, at home on water rather than in a river's way: a body that moves
    /// (parts), something worked from aboard (controls), or what floats (not rooted, of a material
    /// lighter than water: a log is a raft).
    fn is_craft(&self, pl: &PlacedElement) -> bool {
        let Some(el) = self.catalog.get(&pl.module) else { return false };
        let Ok(mut wasm) = el.compiled.instantiate_with(pl.seed, &pl.params) else { return false };
        let Ok(scene) = wasm.scene() else { return false };
        if pl.clips.is_empty() && (wasm.parts().is_ok_and(|p| !p.parts.is_empty()) || wasm.affordances().is_ok_and(|a| !a.controls.is_empty())) {
            return true;
        }
        let phys = crate::cut::ObjectPhysics::compute(&crate::cut::clip_scene(&scene, &pl.clips), pl.scale);
        !phys.rooted && phys.solid_triangles > 0 && material_props(phys.dominant_material).buoyant
    }

    /// Why `edit` may not be made, if it may not: it adds ground (not water) into a route's clear
    /// volume, as `blocks_route` asks of a thing (V: the owner of the land reshapes a river's banks,
    /// never fills its channel). Water only fills (it stands at a level and is never drained), so a
    /// water change never blocks a route.
    pub(super) fn stroke_blocks_route(&self, edit: &crate::edit::Edit) -> Option<String> {
        if edit.op != crate::edit::Op::Add || edit.material == Some(Material::Water) {
            return None;
        }
        self.atlas.land()?;
        let (lo, hi) = edit.bounds();
        let what = self.route_points(lo, hi).into_iter().find(|(p, _)| edit.distance(*p) < 0.0)?.1;
        Some(format!("the ground would rise into {what}: routes are kept passable"))
    }

    /// Each route near `lo..hi`, and the clear volume it keeps.
    fn clear_near(&self, lo: [f32; 3], hi: [f32; 3]) -> Vec<Clear<'_>> {
        let Some(land) = self.atlas.land() else { return Vec::new() };
        let land = &land.landscape;
        let mid = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[2] + hi[2])];
        let round = 0.5 * ((hi[0] - lo[0]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt();
        let mut near: Vec<Clear<'_>> = Vec::new();
        for c in &land.courses {
            if way_nearest(&c.points, mid[0], mid[1]).0 <= round + 0.5 * c.width {
                near.push(Clear { points: &c.points, half: 0.5 * c.width, below: c.depth, above: ROWER_HEADROOM, what: "the river's channel" });
            }
        }
        for w in &land.ways {
            if way_nearest(&w.points, mid[0], mid[1]).0 <= round + 0.5 * w.width {
                let what = match w.kind {
                    WayKind::Path => "the path",
                    WayKind::Road => "the road",
                };
                near.push(Clear { points: &w.points, half: 0.5 * w.width, below: 0.0, above: HEAD_HEIGHT, what });
            }
        }
        near
    }

    /// The points of `lo..hi`, `ROUTE_SAMPLES` a side, within a route's clear volume, and which.
    pub(super) fn route_points(&self, lo: [f32; 3], hi: [f32; 3]) -> Vec<([f32; 3], &'static str)> {
        let near = self.clear_near(lo, hi);
        let mut out = Vec::new();
        if near.is_empty() {
            return out;
        }
        let n = ROUTE_SAMPLES;
        for i in 0..=n {
            for j in 0..=n {
                for k in 0..=n {
                    let t = [i, j, k].map(|v| v as f32 / n as f32);
                    let p = [0, 1, 2].map(|a| lo[a] + (hi[a] - lo[a]) * t[a]);
                    if let Some(r) = near.iter().find(|r| {
                        let (across, at) = way_nearest(r.points, p[0], p[2]);
                        across <= r.half && p[1] >= at[2] - r.below && p[1] <= at[2] + r.above
                    }) {
                        out.push((p, r.what));
                    }
                }
            }
        }
        out
    }

    /// The river `pl` spans, if it spans one: its box reaches past the channel on both banks, and
    /// above the water (a bridge's deck, a log laid across).
    fn spans_course(&mut self, pl: &PlacedElement) -> Option<&'static str> {
        let land = self.atlas.land()?.landscape.clone();
        let (lo, hi) = self.placed_box(pl)?;
        let n = 6;
        for c in &land.courses {
            let half = 0.5 * c.width;
            let mid = [0.5 * (lo[0] + hi[0]), 0.5 * (lo[2] + hi[2])];
            let (_, at) = way_nearest(&c.points, mid[0], mid[1]);
            if hi[1] < at[2] {
                continue;
            }
            let [mut left, mut right] = [false; 2];
            for i in 0..=n {
                for k in 0..=n {
                    let p = [lo[0] + (hi[0] - lo[0]) * i as f32 / n as f32, lo[2] + (hi[2] - lo[2]) * k as f32 / n as f32];
                    let (across, side) = side_of(&c.points, p[0], p[1]);
                    if across > half {
                        if side > 0.0 { left = true } else { right = true }
                    }
                }
            }
            if left && right && way_nearest(&c.points, mid[0], mid[1]).0 <= 0.5 * length(hi[0] - lo[0], hi[2] - lo[2]) {
                return Some("the river");
            }
        }
        None
    }

    /// Why `player` may not take away, carry, cut, shove or undo the element `id`, if they may not:
    /// it spans a river in the wilderness, and is everyone's crossing now (V: others rely on it, as
    /// R1's undo is refused when another's change rests on it). It counts against its placer's quota
    /// still. On claimed land a crossing is the land's owner's to replace, as anything there.
    pub(super) fn common_crossing(&mut self, id: u32) -> Option<String> {
        let pl = self.find(id)?.clone();
        if !self.in_wilderness(pl.pos) {
            return None;
        }
        let river = self.spans_course(&pl)?;
        Some(format!("{} spans {river}: it is everyone's crossing now, and stays", self.element_name(id)))
    }

    /// `Action::Clear`: what stands in a route moved by anyone, locked or not, to the nearest place
    /// beside it where it stands in none (V: a lock never blocks a route). Not a change of anyone's
    /// to undo: the route is everyone's.
    pub(super) fn clear_route(&mut self, actor: &mut Actor<'_>, id: u32) -> Outcome {
        let Some(pl) = self.find(id).cloned() else { return Outcome::Denied(format!("no element #{id}")) };
        let name = self.element_name(id);
        if self.blocks_route(&pl).is_none() {
            return Outcome::Unchanged(format!("{name} is in no route's way"));
        }
        if let Some(why) = self.in_use(id, actor.id) {
            return Outcome::Denied(why);
        }
        if self.players.values().any(|b| b.seat.is_some_and(|s| s.element.is_some_and(|(e, _)| e == id))) {
            return Outcome::Denied(format!("someone sits in {name}: it cannot be moved now"));
        }
        let Some(at) = self.beside_routes(&pl) else { return Outcome::Denied(format!("no place beside the route is clear for {name}")) };
        let before = pl.transform();
        let after = crate::compose::PlacementTransform { pos: at, ..before };
        self.relocate_placed(id, after, Some(&mut *actor.body));
        self.settle_relations(id);
        self.pending.mend.insert(id);
        self.pending.unsteady.insert(id);
        self.dirty = true;
        let mut summary = self.summary(format!("{name} moved out of the way, beside it"));
        summary.moved = vec![super::Moved { what: crate::graph::Node::Element(id), from: before.pos, to: at, met: None, carried: Vec::new(), left: Vec::new(), pushed: Vec::new() }];
        Outcome::Done(summary)
    }

    /// The nearest place beside the routes `pl` stands in where it stands in none: out from the
    /// nearest route's middle, either side, on the ground there.
    fn beside_routes(&mut self, pl: &PlacedElement) -> Option<[f32; 3]> {
        let (lo, hi) = self.placed_box(pl)?;
        let foot = pl.pos[1] - lo[1];
        let span = length(hi[0] - lo[0], hi[2] - lo[2]);
        let (points, half) = {
            let near = self.clear_near(lo, hi);
            let r = near.iter().min_by(|a, b| way_nearest(a.points, pl.pos[0], pl.pos[2]).0.total_cmp(&way_nearest(b.points, pl.pos[0], pl.pos[2]).0))?;
            (r.points.to_vec(), r.half)
        };
        let (_, at) = way_nearest(&points, pl.pos[0], pl.pos[2]);
        let (dx, dz) = (pl.pos[0] - at[0], pl.pos[2] - at[1]);
        let len = length(dx, dz);
        let out = if len > 1e-3 {
            [dx / len, dz / len]
        } else {
            // On its middle line: across it, square to its run there.
            let (_, side) = side_of(&points, pl.pos[0] + 1e-2, pl.pos[2]);
            [side.signum(), 0.0]
        };
        let step = (0.25 * span).most(0.25);
        let most = ((half + span + BESIDE) / step).ceil() as usize;
        let land = self.atlas.land()?.landscape.clone();
        for k in 1..=most {
            for sign in [1.0, -1.0] {
                let d = sign * k as f32 * step;
                let (x, z) = (at[0] + out[0] * d, at[1] + out[1] * d);
                if way_nearest(&points, x, z).0 <= half {
                    continue;
                }
                let top = land.height(x, z).most(at[2]) + 30.0;
                let Some(ground) = self.ground_below(&[[x, top, z]], 90.0, 1.7, &[pl.id])[0] else { continue };
                let mut moved = pl.clone();
                moved.pos = [x, ground + foot + 1e-3, z];
                if self.blocks_route(&moved).is_none() {
                    return Some(moved.pos);
                }
            }
        }
        None
    }
}

/// The length of `(x, z)` (a square root, the same on every machine; `hypot` is the platform's).
fn length(x: f32, z: f32) -> f32 {
    (x * x + z * z).sqrt()
}

/// How far `(x, z)` is from the line `points` runs along, and on which side of it (the sign).
fn side_of(points: &[[f32; 3]], x: f32, z: f32) -> (f32, f32) {
    let mut best = (f32::MAX, 0.0);
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (abx, abz) = (b[0] - a[0], b[1] - a[1]);
        let (apx, apz) = (x - a[0], z - a[1]);
        let len2 = abx * abx + abz * abz;
        let t = if len2 > 1e-8 { ((apx * abx + apz * abz) / len2).clamp(0.0, 1.0) } else { 0.0 };
        let (ex, ez) = (apx - abx * t, apz - abz * t);
        let across = length(ex, ez);
        if across < best.0 {
            best = (across, abx * apz - abz * apx);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::side_of;

    #[test]
    fn a_side_is_told_by_its_sign() {
        let line = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]];
        let (d, left) = side_of(&line, 5.0, 2.0);
        let (_, right) = side_of(&line, 5.0, -2.0);
        assert!((d - 2.0).abs() < 1e-6 && left * right < 0.0);
    }
}
