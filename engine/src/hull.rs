//! What a hull keeps dry (`Part::hull`; hand test, G15): the space its walls and floor enclose, up to
//! the box its author gives it. Water neither stands there (`scene::Combined`) nor is drawn there
//! (`play/src/surface.wesl`), however the hull tips: it does not fill (WORLD_PLAN.md, phase N).
//!
//! Kept as the hull's outline: at `ALONG` places from end to end and `UP` heights, how far across
//! its outer walls are, found by looking in at them from either side. So a bow, flared sides and
//! whatever stands inside are its own, in 160 numbers the renderer can be given too.

use crate::compose::PlacementTransform;
use crate::math::Exact;

pub const ALONG: usize = 16;
pub const UP: usize = 5;
/// How far about its box its walls are looked for, as a share of its half extents: an author's box
/// is about the hull, not its measure.
const ABOUT: f32 = 0.25;

/// The dry space within one hull, in its element's own frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Dry {
    /// The axis it is longest along, x or z (0 or 2); the other is across it.
    pub along: usize,
    /// From its lowest dry corner to its highest: its outline's ends, floor and rim.
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    /// Where its walls are across, on either side, by height, then along it, both from `lo` to `hi`.
    pub walls: [[f32; 2]; ALONG * UP],
}

impl Dry {
    /// What the hull about `at`, `half` its half extents, keeps dry: `hit` says how far from a point
    /// along a way the nearest of its element's solid is. None if it encloses nothing: water could
    /// come in from below or from a side.
    pub fn of(at: [f32; 3], half: [f32; 3], hit: &dyn Fn([f32; 3], [f32; 3]) -> Option<f32>) -> Option<Dry> {
        let along = if half[0] > half[2] { 0 } else { 2 };
        let across = 2 - along;
        let lo = [0, 1, 2].map(|a| at[a] - half[a] * (1.0 + ABOUT));
        let hi = [0, 1, 2].map(|a| at[a] + half[a] * (1.0 + ABOUT));
        // The walls at `l` along and `y` up, if they, a floor and both ends enclose what is between.
        let walls = |l: f32, y: f32| -> Option<[f32; 2]> {
            let mut p = [0.0f32; 3];
            (p[along], p[1]) = (l, y);
            let way = |a: usize, s: f32| { let mut d = [0.0; 3]; d[a] = s; d };
            let wide = hi[across] - lo[across];
            let looked = |from: f32, s: f32| {
                let mut p = p;
                p[across] = from;
                hit(p, way(across, s)).filter(|&t| t < wide).map(|t| from + s * t)
            };
            let (a, b) = (looked(lo[across], 1.0)?, looked(hi[across], -1.0)?);
            p[across] = 0.5 * (a + b);
            let closed = hit(p, [0.0, -1.0, 0.0]).is_some_and(|t| t < y - lo[1]) && hit(p, way(along, 1.0)).is_some_and(|t| t < hi[along] - l) && hit(p, way(along, -1.0)).is_some_and(|t| t < l - lo[along]);
            (closed && b > a).then_some([a, b])
        };
        // First how far it reaches, by close steps through its middle, and closer at either end; then
        // its walls between.
        const STEPS: usize = 64;
        let reach = |a: usize, dry: &dyn Fn(f32) -> bool| -> Option<[f32; 2]> {
            let step = (hi[a] - lo[a]) / STEPS as f32;
            let at = |k: usize| lo[a] + step * (k as f32 + 0.5);
            let mut inside = (0..STEPS).filter(|&k| dry(at(k)));
            let first = inside.next()?;
            let last = inside.last().unwrap_or(first);
            let end = |mut dry_at: f32, mut wet: f32| {
                for _ in 0..8 {
                    let mid = 0.5 * (dry_at + wet);
                    if dry(mid) { dry_at = mid } else { wet = mid }
                }
                dry_at
            };
            Some([end(at(first), at(first) - step), end(at(last), at(last) + step)])
        };
        let [floor, rim] = reach(1, &|y| walls(at[along], y).is_some())?;
        let [aft, fore] = reach(along, &|l| walls(l, 0.5 * (floor + rim)).is_some())?;
        if rim - floor < 1e-4 || fore - aft < 1e-4 {
            return None;
        }
        let mut out = Dry { along, lo: [0.0; 3], hi: [0.0; 3], walls: [[at[across]; 2]; ALONG * UP] };
        (out.lo[along], out.hi[along], out.lo[1], out.hi[1]) = (aft, fore, floor, rim);
        (out.lo[across], out.hi[across]) = (f32::INFINITY, f32::NEG_INFINITY);
        for j in 0..UP {
            for i in 0..ALONG {
                let l = aft + (fore - aft) * i as f32 / (ALONG - 1) as f32;
                let y = floor + (rim - floor) * j as f32 / (UP - 1) as f32;
                // Where it encloses nothing it closes on its middle.
                let [a, b] = walls(l, y).unwrap_or([at[across]; 2]);
                out.walls[j * ALONG + i] = [a, b];
                out.lo[across] = out.lo[across].least(a);
                out.hi[across] = out.hi[across].most(b);
            }
        }
        Some(out)
    }

    /// How far `p`, in its element's frame, is inside it, at least; none outside.
    pub fn within(&self, p: [f32; 3]) -> Option<f32> {
        if (0..3).any(|a| p[a] < self.lo[a] || p[a] > self.hi[a]) {
            return None;
        }
        let part = |a: usize, n: usize| {
            let t = (p[a] - self.lo[a]) / (self.hi[a] - self.lo[a]) * (n - 1) as f32;
            let i = (t as usize).min(n - 2);
            (i, t - i as f32)
        };
        let ((i, u), (j, v)) = (part(self.along, ALONG), part(1, UP));
        let side = |s: usize| {
            let at = |i: usize, j: usize| self.walls[j * ALONG + i][s];
            let row = |j: usize| at(i, j) + (at(i + 1, j) - at(i, j)) * u;
            row(j) + (row(j + 1) - row(j)) * v
        };
        let across = p[2 - self.along];
        let gap = (across - side(0)).least(side(1) - across);
        let ends = (p[self.along] - self.lo[self.along]).least(self.hi[self.along] - p[self.along]);
        // Half as far as across, for walls that run at a slope to it.
        (gap > 0.0).then_some(0.5 * gap.least(ends.most(0.0)))
    }

    /// How far `p`, in the world, is inside it at least, in metres, its element at `at`.
    pub fn holds(&self, p: [f32; 3], at: PlacementTransform) -> Option<f32> {
        self.within(at.world_to_local_point(p)).map(|d| d * at.scale)
    }
}
