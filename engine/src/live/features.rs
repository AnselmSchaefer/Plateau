//! Features laid on the ground (WORLD_PLAN.md, phase S): a lake and a river are elements that open
//! what they are placed on (`Region::opens`) and fill it with water. Where the water stands is
//! measured from the ground here, once, when one is placed; the placement is then an ordinary
//! `Action::Place`, logged, undone, taken away (`Action::Remove`) and replayed as any is.
//!
//! The params follow the conventions `elements/lake` and `elements/river` document: a lake's
//! `[half length, half width, depth, bank]`, its origin at the water's surface; a river's course
//! `[width, depth, bank, x, y, z, ...]`, each point at the water's surface there, in the element's
//! frame; `bank` how high above the water the banks are cut back, at one in `BANK_SLOPE`, before
//! they meet the ground (else a cut through a rise would stop short of the grass and leave it
//! overhanging the water). Any element of the same params is laid the same way.

use super::{Action, World};
use crate::compose::PlacementTransform;

/// How far below the lowest ground about it the water stands.
pub const FREEBOARD: f32 = 0.15;
/// The most points a course may have (its params are at most 64 numbers: three, then three a point).
pub const MOST_COURSE_POINTS: usize = 20;
/// How far apart the ground is measured along a course.
const STEP: f32 = 1.0;
/// How many cells across an opening element's bounds its rim is looked for on.
const RIM_GRID: usize = 64;
/// How far out from a feature's rim, or either side of a river, the ground its water must stand below
/// is looked for: its sand reaches about so far (`SAND_DEEP` past its bank at the top of the sand,
/// in `elements/lake` and `elements/river`, and their rounding). Measured short of it, sand stood
/// above grass that dipped there.
const SHORE: f32 = 2.0;
/// What an element opens at its water's height reads `SHORE` across from its rim, its banks cut
/// back at `BANK_SLOPE` (square to them: one over √(1 + `BANK_SLOPE`²)).
const RIM_REACH: f32 = 0.45;
/// How far apart the ground is measured across a course.
const ACROSS_STEP: f32 = 0.5;
/// How far a feature's banks run out for each metre they rise (`elements/lake`, `elements/river`).
pub const BANK_SLOPE: f32 = 2.0;
/// The highest a feature's banks are cut back (its params' clamp).
pub const HIGHEST_BANK: f32 = 12.0;

impl World {
    /// A lake of `module` (a lake's params) centred at `(x, z)`, `half` its half length along x and
    /// half width along z, `depth` its deepest, laid as any element that opens is (`lay_open`).
    /// Its banks are cut back as high as the ground about it needs (`bank_to_ground`).
    pub fn lake_at(&mut self, module: &str, x: f32, z: f32, half: [f32; 2], depth: f32) -> Option<Action> {
        let (level, rim) = self.open_rim(module, x, z, 0.0, 1.0, &[half[0], half[1], depth])?;
        let mut bank: f32 = 1.0;
        for r in rim {
            let out = [r[0] - x, r[1] - z];
            let len = run([0.0, 0.0], out).max(1e-3);
            bank = bank.max(self.bank_to_ground(r, [out[0] / len, out[1] / len], level)?);
        }
        Some(place(module, [x, level, z], vec![half[0], half[1], depth, bank]))
    }

    /// An element of `module` that opens what it is placed on (`Region::opens`), given `params`,
    /// placed at `(x, z)`, turned by `yaw`, `scale` times its size: its origin, where its water
    /// stands, set `FREEBOARD` (times its scale) below the lowest the ground is about the rim of
    /// what it opens at its origin's height (out to `SHORE` across from it), so its water stands within its banks and spills
    /// nowhere. The rim is found on a grid of `RIM_GRID` cells across its bounds. `None` if it
    /// opens nothing, cannot be asked, or the ground is not found about it.
    pub fn lay_open(&mut self, module: &str, x: f32, z: f32, yaw: f32, scale: f32, params: Vec<f32>) -> Option<Action> {
        let (level, _) = self.open_rim(module, x, z, yaw, scale, &params)?;
        Some(Action::Place { module: module.to_string(), pos: [x, level, z], yaw, rot: None, scale, fitted: false, opening: None, seed: None, params })
    }

    /// Where an element that opens, placed so, has its water (`lay_open`), and the points of the
    /// world about its rim it was measured at.
    fn open_rim(&mut self, module: &str, x: f32, z: f32, yaw: f32, scale: f32, params: &[f32]) -> Option<(f32, Vec<[f32; 2]>)> {
        let element = self.catalog.get_or_load(module).ok()?;
        if !element.compiled.opens() {
            return None;
        }
        let bounds = element.sdf_bounds_for(params)?;
        let mut wasm = element.compiled.instantiate_with(1, params).ok()?;
        let cell = [0, 2].map(|a| (bounds.hi[a] - bounds.lo[a]) / RIM_GRID as f32);
        let local: Vec<[f32; 3]> = (0..RIM_GRID * RIM_GRID)
            .map(|k| [bounds.lo[0] + (k % RIM_GRID) as f32 * cell[0] + cell[0] * 0.5, 0.0, bounds.lo[2] + (k / RIM_GRID) as f32 * cell[1] + cell[1] * 0.5])
            .collect();
        let mut opened = Vec::new();
        if !crate::Region::opens(&mut wasm, &local, crate::SIZES[1].1, &mut opened).ok()? {
            return None;
        }
        let inside = |i: i64, j: i64| i >= 0 && j >= 0 && i < RIM_GRID as i64 && j < RIM_GRID as i64 && opened[(j * RIM_GRID as i64 + i) as usize] < 0.0;
        let tf = PlacementTransform::new([x, 0.0, z], yaw, scale);
        let mut lowest = f32::INFINITY;
        let mut rim = Vec::new();
        for (k, p) in local.iter().enumerate() {
            let (i, j) = ((k % RIM_GRID) as i64, (k / RIM_GRID) as i64);
            // A cell outside what it opens, near it (within `SHORE` of its rim, across): ground the
            // water must not stand above, nor its shore's sand.
            if inside(i, j) || opened[k] > RIM_REACH * SHORE / scale.max(1e-6) {
                continue;
            }
            let w = tf.local_to_world_point(*p);
            lowest = lowest.min(self.ground_height(w[0], w[2])?);
            rim.push([w[0], w[2]]);
        }
        if !lowest.is_finite() {
            return None;
        }
        Some((lowest - FREEBOARD * scale, rim))
    }

    /// How high a bank rising from `from` along `out` (a unit across the ground) at one in
    /// `BANK_SLOPE` above water at `level` climbs before it is above the ground: what it must be
    /// cut back to so it meets the grass, with half a metre to spare, at most `HIGHEST_BANK`.
    /// `None` if the ground is not found.
    pub fn bank_to_ground(&mut self, from: [f32; 2], out: [f32; 2], level: f32) -> Option<f32> {
        let mut d = 0.0;
        while d < BANK_SLOPE * HIGHEST_BANK {
            let ground = self.ground_height(from[0] + out[0] * d, from[1] + out[1] * d)?;
            if ground - level <= d / BANK_SLOPE {
                break;
            }
            d += STEP;
        }
        Some((d / BANK_SLOPE + 0.5).min(HIGHEST_BANK))
    }

    /// The lowest the ground is across a course at each of `at`, from `reach` on its one side to
    /// `reach` on its other, every `ACROSS_STEP`, `dir` the way it runs there.
    fn lowest_across(&mut self, at: &[[f32; 2]], dir: [f32; 2], reach: f32) -> Option<f32> {
        let n = (reach / ACROSS_STEP).ceil() as i32;
        let side = [-dir[1], dir[0]];
        let mut lowest = f32::INFINITY;
        for &c in at {
            for k in -n..=n {
                let o = (k as f32 * ACROSS_STEP).clamp(-reach, reach);
                lowest = lowest.min(self.ground_height(c[0] + side[0] * o, c[1] + side[1] * o)?);
            }
        }
        Some(lowest)
    }

    /// A river of `module` (a course's params) along `course` (`(x, z)` points of the world, at
    /// most `MOST_COURSE_POINTS`; more are taken evenly along it), `width` wide and `depth` deep: its
    /// water at each point `FREEBOARD` below the lowest the ground is there, beside it where its shore
    /// is, and upstream of it, so it
    /// falls along its course and stands below its banks, from whichever end the ground is higher
    /// at. Where the ground rises along it, it cuts its way through, its banks cut back as high as the
    /// ground on either side of it needs (`bank_to_ground`). Its origin is the middle of its course's
    /// box, at its first point's level. `None` if the course has fewer than two points, reaches
    /// farther than an element may from its origin (63 m), or the ground is not found along it.
    pub fn river_along(&mut self, module: &str, course: &[[f32; 2]], width: f32, depth: f32) -> Option<Action> {
        let mut course = evenly(course, MOST_COURSE_POINTS);
        if course.len() < 2 {
            return None;
        }
        // Water runs downhill: from whichever end the ground is higher at, however it was drawn.
        let (first, last) = (course[0], course[course.len() - 1]);
        if self.ground_height(last[0], last[1])? > self.ground_height(first[0], first[1])? {
            course.reverse();
        }
        let (mut lo, mut hi) = (course[0], course[0]);
        for c in &course {
            for a in 0..2 {
                lo[a] = lo[a].min(c[a]);
                hi[a] = hi[a].max(c[a]);
            }
        }
        let middle = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
        if (0..2).any(|a| hi[a] - middle[a] > 63.0) {
            return None;
        }
        // The lowest the ground is at each point and upstream of it, measured every `STEP` metres,
        // across all its shore (`SHORE` past its water either side) and past its ends.
        let shore = width * 0.5 + SHORE;
        let mut levels = Vec::with_capacity(course.len());
        let (c0, c1) = (course[0], course[1]);
        let back = direction(c1, c0);
        let mut lowest = self.lowest_across(&(0..=(shore / ACROSS_STEP).ceil() as usize).map(|k| along(c0, back, k as f32 * ACROSS_STEP)).collect::<Vec<_>>(), back, shore)?;
        levels.push(lowest - FREEBOARD);
        for (i, w) in course.windows(2).enumerate() {
            let run = run(w[0], w[1]);
            let steps = (run / STEP).ceil().max(1.0) as usize;
            let dir = direction(w[0], w[1]);
            let mut at: Vec<[f32; 2]> = (1..=steps).map(|k| along(w[0], dir, run * k as f32 / steps as f32)).collect();
            if i + 2 == course.len() {
                at.extend((1..=(shore / ACROSS_STEP).ceil() as usize).map(|k| along(w[1], dir, k as f32 * ACROSS_STEP)));
            }
            lowest = lowest.min(self.lowest_across(&at, dir, shore)?);
            levels.push(lowest - FREEBOARD);
        }
        // Smoothed toward an even fall, never above what the ground allows nor rising downstream
        // (each the mean of its neighbours, where that is lower): stretches of like slope meet
        // without a dip where one ends.
        let caps = levels.clone();
        for _ in 0..64 {
            for i in 1..levels.len() - 1 {
                levels[i] = caps[i].min((levels[i - 1] + levels[i + 1]) * 0.5);
            }
        }
        // Its banks as high as the ground beside it needs, on either side, at each point and between.
        let mut bank: f32 = 1.0;
        for i in 0..course.len() {
            let (a, b) = (course[i.saturating_sub(1)], course[(i + 1).min(course.len() - 1)]);
            let len = run(a, b).max(1e-3);
            let across = [-(b[1] - a[1]) / len, (b[0] - a[0]) / len];
            let mut at = vec![(course[i], levels[i])];
            if i + 1 < course.len() {
                let n = course[i + 1];
                at.push(([(course[i][0] + n[0]) * 0.5, (course[i][1] + n[1]) * 0.5], (levels[i] + levels[i + 1]) * 0.5));
            }
            for (c, level) in at {
                for side in [1.0, -1.0] {
                    let out = [across[0] * side, across[1] * side];
                    let from = [c[0] + out[0] * width * 0.5, c[1] + out[1] * width * 0.5];
                    bank = bank.max(self.bank_to_ground(from, out, level)?);
                }
            }
        }
        let origin = [middle[0], levels[0], middle[1]];
        let mut params = vec![width, depth, bank];
        for (c, l) in course.iter().zip(&levels) {
            params.extend([c[0] - origin[0], l - origin[1], c[1] - origin[2]]);
        }
        Some(place(module, origin, params))
    }
}

/// How far apart two points of a course are.
fn run(a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    (dx * dx + dz * dz).sqrt()
}

fn place(module: &str, pos: [f32; 3], params: Vec<f32>) -> Action {
    Action::Place { module: module.to_string(), pos, yaw: 0.0, rot: None, scale: 1.0, fitted: false, opening: None, seed: None, params }
}

/// `course` with at most `most` points: itself if it has no more, else that many taken evenly along
/// its length, its ends kept.
fn evenly(course: &[[f32; 2]], most: usize) -> Vec<[f32; 2]> {
    if course.len() <= most || most < 2 {
        return course.to_vec();
    }
    let total: f32 = course.windows(2).map(|w| run(w[0], w[1])).sum();
    let mut out = Vec::with_capacity(most);
    let (mut seg, mut walked) = (0usize, 0.0f32);
    for k in 0..most {
        let want = total * k as f32 / (most - 1) as f32;
        while seg + 1 < course.len() - 1 && walked + run(course[seg], course[seg + 1]) < want {
            walked += run(course[seg], course[seg + 1]);
            seg += 1;
        }
        let len = run(course[seg], course[seg + 1]);
        let t = if len > 0.0 { ((want - walked) / len).clamp(0.0, 1.0) } else { 0.0 };
        let (a, b) = (course[seg], course[seg + 1]);
        out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
    }
    out
}

/// The way from `a` to `b`, a metre long (or along x, where they are one point).
fn direction(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    let l = run(a, b);
    if l > 1e-6 { [(b[0] - a[0]) / l, (b[1] - a[1]) / l] } else { [1.0, 0.0] }
}

/// `d` metres from `a` along `dir`.
fn along(a: [f32; 2], dir: [f32; 2], d: f32) -> [f32; 2] {
    [a[0] + dir[0] * d, a[1] + dir[1] * d]
}
