//! Whether what grows has room: its new wood asked for itself, not a box about it, of who and what
//! stands there and of the ground (`plan_growth`).
//!
//! A tree may grow into the solid ground it stands on, at its foot and beneath it. It never grows
//! into a hollow in that ground, into rock or earth beside or above it, or into anyone or anything.
use super::World;
use super::shared::Box3;
use crate::compose::{Composed, Marked, NO_ELEMENT, PlacedElement, PlacementTransform};
use crate::math::{Exact, dot3};
use crate::mesh_sdf::MeshSdf;
use crate::{Result, Scene};
use wasmtime::{bail, format_err};

/// How finely what is not sure is asked, in metres: a hollow a tiny dug is wider.
const FINE: f32 = 0.01;
/// The most points of the world asked for one step of growth.
const MOST_ASKED: usize = 1 << 16;

/// The solids a body adds as it grows, where they will be.
pub(super) struct Wood {
    sdf: MeshSdf,
    tf: PlacementTransform,
    lo: [f32; 3],
    hi: [f32; 3],
    /// How high about it the ground may come up: as far over where it was planted as its foot, the
    /// new wood at or under that, is wide. Nothing of it reaches the ground: not at all.
    ground: f32,
}

fn middle((lo, hi): Box3) -> ([f32; 3], [f32; 3]) {
    let p = [0, 1, 2].map(|i| (lo[i] + hi[i]) * 0.5);
    (p, [0, 1, 2].map(|i| (p[i] - lo[i]).most(hi[i] - p[i])))
}

/// `b` in two across its longest side, if it has one that can be halved.
fn halves(b: Box3) -> Option<[Box3; 2]> {
    let (p, half) = middle(b);
    let axis = (0..3).max_by(|&a, &c| half[a].total_cmp(&half[c])).unwrap();
    if p[axis] <= b.0[axis] || p[axis] >= b.1[axis] {
        return None;
    }
    let (mut left, mut right) = (b, b);
    left.1[axis] = p[axis];
    right.0[axis] = p[axis];
    Some([left, right])
}

fn longest(half: [f32; 3]) -> f32 {
    half[0].most(half[1]).most(half[2])
}

impl Wood {
    /// The solids of `body` past the first `kept`, as `pl` stands. `None`: there are none.
    pub(super) fn new(body: &Scene, kept: usize, pl: &PlacedElement) -> Option<Wood> {
        let mut solids = 0;
        let added = Scene {
            instances: body.instances.iter().filter(|i| i.solid && { solids += 1; solids > kept }).copied().collect(),
            ..body.clone()
        };
        let sdf = MeshSdf::from_all_solids(&added)?;
        let tf = pl.transform();
        let (mut lo, mut hi, mut foot) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3], 0.0f32);
        for inst in &added.instances {
            let placed = tf.transform_instance(*inst);
            let mesh = &added.meshes[inst.mesh as usize];
            for &i in &mesh.indices {
                let p = crate::scene::instance_local_to_world(mesh.vertices[i as usize].pos, &placed);
                lo = [0, 1, 2].map(|k| lo[k].least(p[k]));
                hi = [0, 1, 2].map(|k| hi[k].most(p[k]));
                if p[1] <= pl.pos[1] {
                    let [x, z] = [p[0] - pl.pos[0], p[2] - pl.pos[2]];
                    foot = foot.most((x * x + z * z).sqrt());
                }
            }
        }
        let ground = if foot > 0.0 { pl.pos[1] + foot } else { f32::NEG_INFINITY };
        Some(Wood { sdf, tf, lo, hi, ground })
    }

    /// Whether any of it may be in the ball about `p`.
    fn within(&self, p: [f32; 3], r: f32) -> bool {
        let far = r / self.tf.scale;
        self.sdf.sample(self.tf.world_to_local_point(p), f32::INFINITY).is_some_and(|a| a.distance <= far)
    }

    /// Whether it comes into the box `b`, to within `FINE`.
    fn enters(&self, b: Box3) -> bool {
        self.meets(b, &|_, _| true)
    }

    /// Whether it meets, in the box `b`, what may be in a ball if `other` says so (in its middle, asked
    /// of a ball of no size), to within `FINE`.
    fn meets(&self, b: Box3, other: &dyn Fn([f32; 3], f32) -> bool) -> bool {
        let shared = ([0, 1, 2].map(|i| b.0[i].most(self.lo[i])), [0, 1, 2].map(|i| b.1[i].least(self.hi[i])));
        if (0..3).any(|i| shared.0[i] > shared.1[i]) {
            return false;
        }
        let mut boxes = vec![shared];
        while let Some(b) = boxes.pop() {
            let (p, half) = middle(b);
            let r = dot3(half, half).sqrt();
            if self.within(p, r) && other(p, r) {
                if self.within(p, 0.0) && other(p, 0.0) {
                    return true;
                }
                match halves(b) {
                    Some(two) if longest(half) > 0.5 * FINE => boxes.extend(two),
                    _ => return true,
                }
            }
        }
        false
    }

    /// Half as wide as the finest box it is asked in.
    fn fine(&self) -> f32 {
        let across = longest([0, 1, 2].map(|i| self.hi[i] - self.lo[i]));
        (0.005 * across).clamp(0.05 * FINE, 0.5 * FINE)
    }
}

impl World {
    /// Who or what stands in the box from `lo` to `hi`, in words, but for the element `id` and those
    /// in `riders`: of what `wood` comes to, if it is given, else of anything. Of what is placed its
    /// bounds are asked, whatever the window draws of it as it is carved or falls.
    pub(super) fn in_way(&self, id: u32, riders: &[u32], (lo, hi): Box3, wood: Option<&Wood>) -> Option<String> {
        let meets = |(a, b): Box3| (0..3).all(|k| a[k] <= hi[k] && b[k] >= lo[k]) && wood.is_none_or(|w| w.enters((a, b)));
        let who = self.players.iter().find(|(_, body)| {
            let [x, y, z] = body.feet.map(|p| p as f32);
            let r = body.radius();
            meets(([x - r, y, z - r], [x + r, y + body.size, z + r]))
        });
        if let Some((who, _)) = who {
            // Alone, one knows who it is.
            let who = if self.players.len() == 1 { "someone" } else { who };
            return Some(format!("{who} stands where it will grow"));
        }
        let of_area = self.scene.area_solids_overlapping(lo, hi, &[]).into_iter()
            .any(|s| wood.is_none_or(|w| w.meets((lo, hi), &|p, r| self.scene.area_solid_distance(&s, p, r + FINE).is_some_and(|d| d <= r))));
        if of_area {
            return Some("something built here is where it will grow".into());
        }
        let placed = self.runtime.solid_bounds_except(id, riders).find(|&(_, b)| meets(b)).map(|(other, _)| other);
        let carved = || self.region.log.sdf_elements.iter()
            .find(|e| e.placed.id != id && !riders.contains(&e.placed.id) && e.placed.is_promoted() && meets((e.world_lo, e.world_hi)))
            .map(|e| e.placed.id);
        placed.or_else(carved).map(|other| format!("{} is where it will grow", self.element_name(other)))
    }

    /// Whether the ground leaves room for `wood` and for the `ways` of what it lifts, which are to be
    /// in the open. Each box about them that is not wholly in or out of something, by the distance to
    /// the nearest surface, is halved, down to `FINE`: there it is what its middle is. (A distance may
    /// be small with nothing there, as where a thing was carved away: hand test, G24.)
    pub(super) fn clear_ground(&self, pl: &PlacedElement, moving: &[u32], wood: &Wood, ways: &[Box3]) -> Result<()> {
        let skip: Vec<u32> = std::iter::once(pl.id).chain(moving.iter().copied()).collect();
        let fine = wood.fine();
        let mut left = MOST_ASKED;
        // Each box, and, of the way of what is lifted, how finely that is asked.
        let mut boxes: Vec<(Box3, Option<f32>)> = ways.iter().map(|&b| {
            let (_, half) = middle(b);
            (b, Some((0.25 * half[0].least(half[1]).least(half[2])).clamp(0.05 * FINE, 0.5 * FINE)))
        }).chain([((wood.lo, wood.hi), None)]).collect();
        // Beneath `wood.ground`: what is ground, and what is open.
        let (mut filled, mut open): (Vec<Box3>, Vec<Box3>) = (Vec::new(), Vec::new());
        while !boxes.is_empty() {
            left = left.checked_sub(boxes.len()).ok_or_else(|| format_err!("what is about it is too broken up to tell whether it has room to grow"))?;
            let points: Vec<_> = boxes.iter().map(|b| middle(b.0).0).collect();
            if self.atlas.land().is_none() && boxes.iter().any(|((lo, hi), _)| {
                [lo[0], hi[0]].into_iter().any(|x| [lo[2], hi[2]].into_iter().any(|z| self.region.region.tile_index_at(x.into(), z.into()).is_none()))
            }) {
                bail!("the land ends where it will grow");
            }
            let atlas = self.atlas.for_probes(&self.region.region, &points)?;
            let mut field = Composed::new(atlas, self.composed());
            let mut marked = Marked { skip: &skip, water: false, who: Vec::new() };
            let mut answers = Vec::new();
            field.sample_marked(&points, crate::SMALLEST, &mut answers, &mut marked)?;
            let mut pending = Vec::new();
            for (((b, way), a), who) in boxes.into_iter().zip(answers).zip(marked.who) {
                let (p, half) = middle(b);
                if !a.distance.is_finite() {
                    bail!("the land ends where it will grow");
                }
                let solid = a.material.is_solid() && a.distance <= 0.0;
                let unsure = a.distance.abs() <= dot3(half, half).sqrt() && !(solid && way.is_some());
                if unsure && longest(half) > way.unwrap_or(fine) && let Some(two) = halves(b) {
                    pending.extend(two.into_iter().filter(|&b| {
                        let (p, half) = middle(b);
                        way.is_some() || wood.within(p, dot3(half, half).sqrt())
                    }).map(|b| (b, way)));
                    continue;
                }
                if solid && (way.is_some() || p[1] > wood.ground) {
                    bail!("rock or earth is where it will grow");
                }
                if solid && who != NO_ELEMENT && self.find(who).is_some_and(PlacedElement::is_promoted) {
                    bail!("{} is where it will grow", self.element_name(who));
                }
                if way.is_none() && b.0[1] < wood.ground {
                    if solid { &mut filled } else { &mut open }.push(b);
                }
            }
            boxes = pending;
        }
        if hollow(&filled, &open, 2.0 * fine) {
            bail!("there is a hollow in the ground where it will grow");
        }
        Ok(())
    }
}

/// Whether anything of `open` is right under something of `filled`, seen on a grid `fine` wide.
fn hollow(filled: &[Box3], open: &[Box3], fine: f32) -> bool {
    let (mut lo, mut hi) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    for (a, b) in filled {
        lo = [lo[0].least(a[0]), lo[1].least(a[2])];
        hi = [hi[0].most(b[0]), hi[1].most(b[2])];
    }
    if filled.is_empty() || open.is_empty() {
        return false;
    }
    let cell = fine.most((hi[0] - lo[0]).most(hi[1] - lo[1]) / 256.0);
    let n = [0, 1].map(|k| ((hi[k] - lo[k]) / cell).ceil() as usize + 1);
    // The cells whose middles are over a box.
    let cells = |(a, b): &Box3| -> Vec<usize> {
        let of = |k: usize, v: f32| ((v - lo[k]) / cell - 0.5).ceil().clamp(0.0, n[k] as f32) as usize;
        let across = of(1, a[2])..of(1, b[2]);
        (of(0, a[0])..of(0, b[0])).flat_map(|x| across.clone().map(move |z| x * n[1] + z)).collect()
    };
    let mut top = vec![f32::NEG_INFINITY; n[0] * n[1]];
    for b in filled {
        for c in cells(b) {
            top[c] = top[c].most(b.1[1]);
        }
    }
    open.iter().any(|b| cells(b).into_iter().any(|c| b.1[1] < top[c] - 0.01 * fine))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_open_over_the_ground_is_no_hollow_and_what_is_open_under_it_is() {
        let slab = |x: f32, lo: f32, hi: f32| ([x, lo, 0.0], [x + 0.1, hi, 0.1]);
        // A slope: ground under the air, higher on one side than the air is low on the other.
        assert!(!hollow(&[slab(0.0, -0.2, 0.0), slab(0.1, -0.2, 0.1)], &[slab(0.0, 0.0, 0.2), slab(0.1, 0.1, 0.2)], 0.01));
        assert!(hollow(&[slab(0.0, -0.1, 0.0), slab(0.1, -0.2, 0.1)], &[slab(0.0, 0.0, 0.2), slab(0.0, -0.2, -0.1)], 0.01));
        assert!(!hollow(&[], &[slab(0.0, 0.0, 0.2)], 0.01));
    }
}
