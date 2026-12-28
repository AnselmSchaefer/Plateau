//! How a thing is stood on uneven ground (docs/HAND_FINDINGS.md, G11): on its feet, turned as the
//! ground under them slopes where that is gentle, so that none is in the ground nor in the air; else
//! upright on the highest. Asked by whoever places it, before they do, so the ghost shows it: a
//! `Place` lays a thing exactly where it says.

use super::World;
use crate::vehicle::Medium;
use super::relations::solid_faces;
use crate::{Region, Result};
use crate::compose::{CompiledElement, PlacementTransform, quat_mul, quat_normalize, quat_rotate};
use crate::math::Exact;

/// The steepest ground a thing is turned to stand on: how much it rises for each metre across.
const GENTLE: f32 = 0.5;
/// How often the ground is asked again, under the feet as they are now.
const ROUNDS: usize = 4;
/// Into how many squares each way what it stands on is parted, its lowest points taken of each.
const SQUARES: usize = 12;

/// What an element may touch the ground with, in its own frame, and the middle of its mass.
#[derive(Clone, Debug)]
pub struct Feet {
    at: Vec<[f32; 3]>,
    middle: [f32; 3],
}

impl Feet {
    /// Those of `el`, made with `seed` and `params`: none if it is ground itself, grows, is rooted, moves
    /// itself, or is mounted on a body.
    pub fn of(el: &CompiledElement, seed: u64, params: &[f32]) -> Result<Option<Feet>> {
        if el.is_sdf() || el.grows() || el.rooted || el.kinds.iter().any(|k| k.mounts_at_anchor()) {
            return Ok(None);
        }
        let mut made = el.compiled.instantiate_with(seed, params)?;
        if !made.parts()?.parts.is_empty() {
            return Ok(None);
        }
        let (points, faces) = solid_faces(&made.scene()?, PlacementTransform::IDENTITY);
        let lo = points.iter().fold([f32::INFINITY; 3], |m, p| [0, 1, 2].map(|a| m[a].least(p[a])));
        let hi = points.iter().fold([f32::NEG_INFINITY; 3], |m, p| [0, 1, 2].map(|a| m[a].most(p[a])));
        if points.is_empty() || lo[1] < -0.15 {
            return Ok(None);
        }
        // Nothing higher than this meets the ground, turned as far as it ever is.
        let across = ((hi[0] - lo[0]) * (hi[0] - lo[0]) + (hi[2] - lo[2]) * (hi[2] - lo[2])).sqrt();
        let reach = lo[1] + GENTLE * across + 1e-4;
        // Of each square its lowest points, as it is turned each way.
        let square = |p: &[f32; 3], a: usize| (((p[a] - lo[a]) / (hi[a] - lo[a]).most(1e-6) * SQUARES as f32) as usize).min(SQUARES - 1);
        let mut lowest: std::collections::BTreeMap<(usize, usize, usize), (f32, [f32; 3])> = Default::default();
        for p in points.iter().filter(|p| p[1] <= reach) {
            for (way, (sx, sz)) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].into_iter().enumerate() {
                let down = p[1] + 0.5 * GENTLE * (sx * p[0] + sz * p[2]);
                let kept = lowest.entry((square(p, 0), square(p, 2), way)).or_insert((down, *p));
                if down < kept.0 {
                    *kept = (down, *p);
                }
            }
        }
        let mut at: Vec<[f32; 3]> = Vec::new();
        for (_, p) in lowest.into_values() {
            if !at.contains(&p) {
                at.push(p);
            }
        }
        // The middle of what it holds: each face a wedge to the middle of its bounds.
        let mid = [0, 1, 2].map(|a| 0.5 * (lo[a] + hi[a]));
        let (mut volume, mut sum) = (0.0f32, [0.0f32; 3]);
        for t in &faces {
            let [a, b, c] = t.map(|p| [0, 1, 2].map(|k| p[k] - mid[k]));
            let v = crate::math::dot3(a, [b[1] * c[2] - b[2] * c[1], b[2] * c[0] - b[0] * c[2], b[0] * c[1] - b[1] * c[0]]);
            volume += v;
            sum = [0, 1, 2].map(|k| sum[k] + v * 0.25 * (a[k] + b[k] + c[k]));
        }
        let middle = [0, 1, 2].map(|k| mid[k] + sum[k] / volume);
        let held = volume > 0.0 && (0..3).all(|k| (lo[k]..=hi[k]).contains(&middle[k]));
        Ok(Some(Feet { at, middle: if held { middle } else { mid } }))
    }
}

impl World {
    /// Where a thing with these `feet`, turned by `yaw` and `scale` times its size, stands when put down
    /// at `at` by one `size` tall: on its feet, turned as far as the ground slopes under them, over `at`.
    /// Upright on its highest foot where that is steeper than it is turned to, or would not hold it.
    /// `None`: nothing is under it, something is in its way there, or it is put on water.
    pub fn stand(&mut self, feet: &Feet, at: [f32; 3], yaw: f32, scale: f32, size: f32) -> Option<PlacementTransform> {
        if self.medium_at([at[0], at[1] - 0.02 * size, at[2]], size) == Medium::Water {
            return None;
        }
        let upright = PlacementTransform::new([at[0], 0.0, at[2]], yaw, scale);
        let mut tf = upright;
        let mut highest = None;
        for round in 0..=ROUNDS {
            let points: Vec<[f32; 3]> = feet.at.iter().map(|&p| tf.local_to_world_point(p)).collect();
            let mut needs = Vec::with_capacity(points.len());
            for p in &points {
                // How much higher or lower than aimed at the ground may be there.
                let across = ((p[0] - at[0]) * (p[0] - at[0]) + (p[2] - at[2]) * (p[2] - at[2])).sqrt();
                let from = GENTLE * across + 0.05 * size;
                let start = [p[0] as f64, (at[1] + from) as f64, p[2] as f64];
                if let Some(hit) = crate::body::look_through(&mut self.combined(), start, [0.0, -1.0, 0.0], size, 2.0 * from).ok()? {
                    if start[1] - hit[1] < 0.001 * size as f64 {
                        return None;
                    }
                    needs.push(([p[0] - at[0], p[2] - at[2]], hit[1] as f32 - p[1]));
                }
            }
            let up = needs.iter().map(|n| n.1).reduce(|a, b| a.most(b))?;
            let highest = *highest.get_or_insert(PlacementTransform { pos: [at[0], up, at[2]], ..upright });
            let middle = tf.local_to_world_point(feet.middle);
            let [a, b] = tilt(&needs, [middle[0] - at[0], middle[2] - at[2]]);
            let slope = a.abs().most(b.abs());
            if slope < 5e-4 || round == ROUNDS {
                tf.pos[1] = up;
                return Some(tf);
            }
            // Turned by what takes the upright to the way out of that slope.
            let n = (1.0 + a * a + b * b).sqrt();
            tf.rot = quat_normalize(quat_mul(quat_normalize([-b / n, 0.0, a / n, 1.0 + 1.0 / n]), tf.rot));
            if slope > 0.99 * GENTLE || quat_rotate(tf.rot, [0.0, 1.0, 0.0])[1] < 1.0 / (1.0 + GENTLE * GENTLE).sqrt() {
                return Some(highest);
            }
        }
        None
    }
}

/// How much what stands on `needs` (each a point, from the one it turns about, and how much it has to
/// rise there) with its weight over `middle` leans: the slope each way of the lowest plane over them all
/// at `middle`, within `GENTLE`.
fn tilt(needs: &[([f32; 2], f32)], middle: [f32; 2]) -> [f32; 2] {
    // How high the middle is on the points, turned so: convex, so halved in on. Level, if as low.
    let height = |a: f32, b: f32| {
        needs.iter().map(|(p, up)| up - a * (p[0] - middle[0]) - b * (p[1] - middle[1])).fold(f32::NEG_INFINITY, |m, h| m.most(h)) + 1e-4 * (a.abs() + b.abs())
    };
    let least = |f: &dyn Fn(f32) -> f32| {
        let (mut lo, mut hi) = (-GENTLE, GENTLE);
        for _ in 0..24 {
            let third = (hi - lo) / 3.0;
            if f(lo + third) <= f(hi - third) { hi -= third } else { lo += third }
        }
        0.5 * (lo + hi)
    };
    let along = |a: f32| least(&|b| height(a, b));
    let a = least(&|a| height(a, along(a)));
    [a, along(a)]
}
