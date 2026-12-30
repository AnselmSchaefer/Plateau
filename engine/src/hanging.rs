//! How what hangs is shown (hand test, G44): a strand of leaves made hanging from a bough points down
//! in the world however its tree lies, is carried or falls, and lies along the ground where that is
//! nearer than it is long.
//!
//! Only how it looks: nothing here is solid, and no rule or save hangs on it. The tree's own frame is
//! turned back upright about each strand's point (its yaw kept, so it hangs on the side it was made
//! on), and what then reaches below the ground (`Ground`) is laid along it, outwards: a strand bent over it,
//! what is stiff in itself (a lantern's head) turned about its point until it lies on it, on its side.

use crate::compose::{PlacementTransform, quat_conj, quat_mul, quat_normalize, quat_rotate};
use crate::math::Exact;
use crate::scene::instance_local_to_world;
use crate::{Answer, Fastening, Fixing, Instance, MeshData, Region, Result, Scene, Vertex};

/// How far down the ground below what hangs is looked for, and cells along a side of a `Ground`.
const DEEPEST: f32 = 12.0;
const CELLS: usize = 20;
/// The finest cell, in metres.
const FINEST: f32 = 0.05;

/// One part that hangs, in its element's frame.
#[derive(Clone, Debug)]
pub struct Hung {
    /// Where it hangs from.
    pub at: [f32; 3],
    /// Its corners from there, as it was made.
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    /// How far down it reaches, and which way along the ground it goes on from there.
    long: f32,
    along: [f32; 2],
    /// Stiff in itself: it does not bend over the ground, but lies on it (`laid`).
    stiff: bool,
}

/// `rot` without what tilts it: its turn about the upright alone.
pub fn upright(rot: [f32; 4]) -> [f32; 4] {
    let n = (rot[1] * rot[1] + rot[3] * rot[3]).sqrt();
    if n < 1e-4 { [0.0, 0.0, 0.0, 1.0] } else { [0.0, rot[1] / n, 0.0, rot[3] / n] }
}

/// How far `rot` tilts: what `posed` hangs on, and the same however it is turned about the upright.
pub fn tilt(rot: [f32; 4]) -> [f32; 4] {
    let q = quat_normalize(rot);
    quat_normalize(quat_mul(quat_conj(q), upright(q)))
}

/// Whether two of `tilt` are so far apart (a degree) that what hangs is seen to hang otherwise.
pub fn otherwise(a: [f32; 4], b: [f32; 4]) -> bool {
    (0..4).map(|k| a[k] * b[k]).sum::<f32>().abs() < 0.999_96
}

/// Whether anything of `scene` hangs.
pub fn any(scene: &Scene) -> bool {
    scene.meshes.iter().flat_map(|m| &m.fastened).any(|f| f.how == Fixing::Hanging)
}

/// What turns something fixed to an element that is turned by `rot` so that it hangs.
pub fn righted(rot: [f32; 4]) -> [f32; 4] {
    quat_normalize(quat_mul(upright(rot), quat_conj(quat_normalize(rot))))
}

/// Whether all of `mesh` hangs from one point: which.
pub fn hangs(mesh: &MeshData) -> Option<[f32; 3]> {
    match mesh.fastened.as_slice() {
        [f] if f.how == Fixing::Hanging => Some(f.at),
        _ => None,
    }
}

/// `scene` (an element's, standing as `tf`) without what hangs in it of its static instances, and
/// that. What hangs and is moved by its script (a lantern's head) stays: it is turned as a whole
/// (`righted`).
pub fn taken(scene: &Scene, tf: PlacementTransform) -> (Scene, Vec<Hung>) {
    let hanging = |f: &Fastening| f.how == Fixing::Hanging;
    let mut hung = Vec::new();
    let mut left = scene.clone();
    for (k, inst) in scene.instances.iter().enumerate().filter(|(_, i)| i.id == 0 && !i.solid) {
        let Some(mesh) = scene.meshes.get(inst.mesh as usize).filter(|m| m.fastened.iter().any(hanging)) else { continue };
        for (f, range) in mesh.parts().filter(|(f, _)| hanging(f)) {
            hung.push(Hung::of(mesh, f.at, &mesh.indices[range], inst, tf, hung.len()));
        }
        let kept: Vec<bool> = mesh.fastened.iter().map(|f| !hanging(f)).collect();
        left.meshes.push(mesh.with_parts(&kept));
        left.instances[k].mesh = (left.meshes.len() - 1) as u32;
    }
    (left, hung)
}

/// How far what is stiff is turned at each try until it lies, and into how many ways along the ground.
const TURNED: usize = 20;
const WAYS: usize = 8;

impl Hung {
    /// All of `mesh`, if it hangs from one point (`hangs`) and is moved as a whole, as `inst` of an element standing
    /// as `tf`.
    pub fn whole(mesh: &MeshData, inst: &Instance, tf: PlacementTransform) -> Option<Hung> {
        Some(Hung { stiff: true, ..Hung::of(mesh, hangs(mesh)?, &mesh.indices, inst, tf, 0) })
    }

    /// How it, stiff in itself, lies on `ground` with its element standing as `tf`: turned so about its point from
    /// how it hangs free, and lifted by so much, that none of it is in the ground. `None` where it hangs free.
    /// It goes over away from its element, if it comes to lie as low that way as any.
    pub fn laid(&self, tf: PlacementTransform, ground: &Ground) -> Option<([f32; 4], f32)> {
        let turn = upright(tf.rot);
        let world = tf.local_to_world_point(self.at);
        let hangs: Vec<[f32; 3]> = self.vertices.iter().map(|v| quat_rotate(turn, v.pos.map(|c| c * tf.scale))).collect();
        let hair = 0.01 * self.long * tf.scale;
        // How much it has to be lifted, turned by `rot`.
        let sunk = |rot: [f32; 4]| {
            let each = hangs.iter().map(|&o| quat_rotate(rot, o)).filter_map(|p| Some(ground.height(world[0] + p[0], world[2] + p[2])? + hair - world[1] - p[1]));
            each.fold(0.0f32, f32::most)
        };
        if sunk([0.0, 0.0, 0.0, 1.0]) <= 0.0 {
            return None;
        }
        let away = [world[0] - tf.pos[0], world[2] - tf.pos[2]];
        let first = if away[0] * away[0] + away[1] * away[1] > 1e-12 { crate::math::atan2(away[1], away[0]) } else { 0.0 };
        let mut best: Option<([f32; 4], f32)> = None;
        for way in 0..WAYS {
            let a = first + way as f32 * (2.0 * std::f32::consts::PI / WAYS as f32);
            let (x, z) = (crate::math::cos(a), crate::math::sin(a));
            for k in 1..=TURNED {
                // About the level line across that way, its lower end going out along it.
                let half = 0.5 * k as f32 * (0.55 * std::f32::consts::PI / TURNED as f32);
                let (s, c) = (crate::math::sin(half), crate::math::cos(half));
                let rot = [-z * s, 0.0, x * s, c];
                let up = sunk(rot);
                if best.is_none_or(|(_, least)| up < least - 0.02 * self.long * tf.scale) {
                    best = Some((rot, up));
                }
                if up <= 0.0 {
                    break;
                }
            }
        }
        best
    }

    fn of(mesh: &MeshData, at: [f32; 3], indices: &[u32], inst: &Instance, tf: PlacementTransform, number: usize) -> Hung {
        let pivot = tf.world_to_local_point(instance_local_to_world(at, inst));
        let mut new = std::collections::BTreeMap::new();
        let mut vertices = Vec::new();
        let back = quat_conj(quat_normalize(tf.rot));
        let indices = indices
            .iter()
            .map(|&i| {
                *new.entry(i).or_insert_with(|| {
                    let v = mesh.vertices[i as usize];
                    let p = tf.world_to_local_point(instance_local_to_world(v.pos, inst));
                    let normal = quat_rotate(back, quat_rotate(inst.rot, v.normal));
                    vertices.push(Vertex { pos: [0, 1, 2].map(|a| p[a] - pivot[a]), normal, ..v });
                    (vertices.len() - 1) as u32
                })
            })
            .collect();
        let long = vertices.iter().fold(0.0f32, |m, v| m.most(-v.pos[1]));
        let n = (vertices.len() as f32).most(1.0);
        let mean = [0, 2].map(|a| vertices.iter().map(|v| v.pos[a]).sum::<f32>() / n);
        let far = (mean[0] * mean[0] + mean[1] * mean[1]).sqrt();
        let along = if far > 0.02 * long && far > 0.0 {
            [mean[0] / far, mean[1] / far]
        } else {
            // It hangs straight: each another way, so that they do not all lie on one another.
            let a = 2.399_963 * number as f32;
            [crate::math::cos(a), crate::math::sin(a)]
        };
        Hung { at: pivot, vertices, indices, long, along, stiff: false }
    }
}

/// How high the ground is under a part of the world, asked once for all that hangs over it.
#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    lo: [f32; 2],
    step: [f32; 2],
    /// `CELLS + 1` each way, by x then z; not finite where there is none found.
    heights: Vec<f32>,
}

impl Ground {
    /// The ground of `region` under the box `lo` to `hi`, looked for from its top down.
    pub fn under(region: &mut dyn Region, lo: [f32; 3], hi: [f32; 3], size: f32) -> Result<Ground> {
        let step = [0, 2].map(|a| ((hi[a] - lo[a]) / CELLS as f32).most(FINEST));
        let mut points: Vec<[f32; 3]> =
            (0..=CELLS).flat_map(|z| (0..=CELLS).map(move |x| (x, z))).map(|(x, z)| [lo[0] + x as f32 * step[0], hi[1], lo[2] + z as f32 * step[1]]).collect();
        let mut heights = vec![f32::NEG_INFINITY; points.len()];
        let mut open: Vec<usize> = (0..points.len()).collect();
        let mut answers: Vec<Answer> = Vec::new();
        let bottom = lo[1] - DEEPEST;
        let near = 0.002 * (hi[1] - lo[1]).most(size);
        for turn in 0..96 {
            let asked: Vec<[f32; 3]> = open.iter().map(|&i| points[i]).collect();
            if asked.is_empty() {
                break;
            }
            crate::chunk::sample(region, &asked, size, &mut answers)?;
            let mut still = Vec::new();
            for (&i, a) in open.iter().zip(&answers) {
                let solid = a.material.is_solid();
                if solid && a.distance <= near {
                    // In the solid from the start, there is no ground to lie on: something is over it.
                    if turn > 0 {
                        heights[i] = points[i][1] - a.distance;
                    }
                    continue;
                }
                // Through what is not solid (water) a little at a time, for it is no ground.
                points[i][1] -= if solid { a.distance } else { a.distance.abs().most(0.02).least(0.5) };
                if points[i][1] > bottom {
                    still.push(i);
                }
            }
            open = still;
        }
        Ok(Ground { lo: [lo[0], lo[2]], step, heights })
    }

    /// Whether it was asked for all of the box `lo` to `hi`.
    pub fn covers(&self, lo: [f32; 3], hi: [f32; 3]) -> bool {
        [0, 1].into_iter().zip([0, 2]).all(|(k, a)| lo[a] >= self.lo[k] - 1e-3 && hi[a] <= self.lo[k] + CELLS as f32 * self.step[k] + 1e-3)
    }

    /// How high it is at `x`, `z`, if it was found round about there.
    fn height(&self, x: f32, z: f32) -> Option<f32> {
        let at = [(x - self.lo[0]) / self.step[0], (z - self.lo[1]) / self.step[1]].map(|f| f.clamp(0.0, CELLS as f32));
        let i = at.map(|f| (f.floor() as usize).min(CELLS - 1));
        let t = [at[0] - i[0] as f32, at[1] - i[1] as f32];
        let h = |dx: usize, dz: usize| self.heights[(i[1] + dz) * (CELLS + 1) + i[0] + dx];
        let across = |dz: usize| h(0, dz) * (1.0 - t[0]) + h(1, dz) * t[0];
        let up = across(0) * (1.0 - t[1]) + across(1) * t[1];
        up.is_finite().then_some(up)
    }
}

/// The box in the world round all `hung` can reach, its element standing as `tf`: laid along the
/// ground they reach as far as they hang down.
pub fn reach(hung: &[Hung], tf: PlacementTransform) -> Option<([f32; 3], [f32; 3])> {
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for h in hung {
        let p = tf.local_to_world_point(h.at);
        let wide = h.vertices.iter().fold(h.long, |m, v| m.most((v.pos[0] * v.pos[0] + v.pos[2] * v.pos[2]).sqrt())) * tf.scale;
        for a in 0..3 {
            lo[a] = lo[a].least(p[a] - wide);
            hi[a] = hi[a].most(if a == 1 { p[a] + if h.stiff { 0.4 } else { 0.05 } * wide } else { p[a] + wide });
        }
    }
    (!hung.is_empty()).then_some((lo, hi))
}

/// `hung` as they hang with their element standing as `tf`, over `ground`: in the world's directions,
/// from `tf.pos` (so that what is far off keeps its precision).
pub fn shown(hung: &[Hung], tf: PlacementTransform, ground: Option<&Ground>) -> MeshData {
    let turn = upright(tf.rot);
    let mut out = MeshData::default();
    for (k, h) in hung.iter().enumerate() {
        let world = tf.local_to_world_point(h.at);
        let from = [0, 1, 2].map(|a| world[a] - tf.pos[a]);
        let below = ground.filter(|_| h.long > 0.0).and_then(|g| g.height(world[0], world[2]).map(|y| (g, y)));
        let free = below.map_or(f32::INFINITY, |(_, y)| (world[1] - y).most(0.0));
        let d = quat_rotate(turn, [h.along[0], 0.0, h.along[1]]);
        // A hair above the ground, each its own, so that those that cross do not flicker.
        let lift = tf.scale * h.long * (0.006 + 0.002 * (k % 7) as f32);
        let base = out.vertices.len() as u32;
        for v in &h.vertices {
            let o = quat_rotate(turn, v.pos.map(|c| c * tf.scale));
            let mut n = quat_rotate(turn, v.normal);
            let mut p = [0, 1, 2].map(|a| from[a] + o[a]);
            let over = -o[1] - free;
            if let (Some((g, y)), true) = (below, over > 0.0) {
                (p[0], p[2]) = (p[0] + d[0] * over, p[2] + d[2] * over);
                p[1] = g.height(p[0] + tf.pos[0], p[2] + tf.pos[2]).unwrap_or(y) + lift - tf.pos[1];
                // What faced along the ground faces up, and what faced up, back.
                let (ahead, up) = (n[0] * d[0] + n[2] * d[2], n[1]);
                n = [n[0] - ahead * d[0] - up * d[0], ahead, n[2] - ahead * d[2] - up * d[2]];
            }
            out.vertices.push(Vertex { pos: p, normal: n, ..*v });
        }
        out.indices.extend(h.indices.iter().map(|i| i + base));
    }
    out
}

/// `scene` (an element's, in its own frame) as it is shown while the element is turned by `rot`, what
/// hangs hanging: for what is drawn as one mesh and lies on nothing (in the hand, a ghost).
pub fn posed(scene: &Scene, rot: [f32; 4]) -> Scene {
    let tf = PlacementTransform::with_rot([0.0; 3], rot, 1.0);
    let (mut out, hung) = taken(scene, PlacementTransform::new([0.0; 3], 0.0, 1.0));
    let right = tilt(rot);
    for k in 0..out.instances.len() {
        let inst = out.instances[k];
        if let Some(at) = out.meshes.get(inst.mesh as usize).filter(|_| inst.id != 0).and_then(hangs) {
            let pivot = instance_local_to_world(at, &inst);
            let from = quat_rotate(right, [0, 1, 2].map(|a| inst.pos[a] - pivot[a]));
            out.instances[k] = Instance { pos: [0, 1, 2].map(|a| pivot[a] + from[a]), rot: quat_normalize(quat_mul(right, inst.rot)), ..inst };
        }
    }
    if !hung.is_empty() {
        let mut mesh = shown(&hung, tf, None);
        let back = quat_conj(quat_normalize(tf.rot));
        for v in &mut mesh.vertices {
            v.pos = quat_rotate(back, v.pos);
            v.normal = quat_rotate(back, v.normal);
        }
        out.meshes.push(mesh);
        out.instances.push(Instance { id: 0, mesh: (out.meshes.len() - 1) as u32, pos: [0.0; 3], rot: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], solid: false });
    }
    out
}
