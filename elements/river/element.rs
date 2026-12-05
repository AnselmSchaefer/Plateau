//! A river (WORLD_PLAN.md, phase S): a feature placed on the ground and taken away again. A channel
//! carved along a course (`opens`), its banks cut back at a slope where the ground stands higher
//! than the water, water along it at a level that falls from point to point, a ring of sand at
//! the water's edge and reeds on it. Its water flows nowhere yet: it stands, sloping, as it is
//! laid (a current is later).
//!
//! Params, a course: `[width, depth, bank, x0, y0, z0, x1, y1, z1, ...]`, metres, up to twenty points
//! in its own frame, each at the water's surface there; the engine measures them from the ground
//! (`features::river`), each no higher than the one before; `bank` how high above the water its
//! banks are cut back, at one in two, to meet the ground along it. With none, a bend 40 m long falling
//! 40 cm. A course may cross a tile's edge: the river is one element of the world, so both sides
//! of the edge are the same river.

use plateau_sdk::*;

const BANK_SLOPE: f32 = 2.0;
/// How high above the water the banks are cut back, if its params do not say: they say how high
/// the ground along it stands (`features::river`), so its banks always reach the grass.
const BANK: f32 = 3.0;
/// The sand at the water's edge: how far it stands proud of the carved bank, how deep it goes into
/// the ground (deep enough that its far side never comes near a surface, where its edge with its
/// top would be sharp), and how high above the water it reaches (below where the ground about it
/// is, `features::FREEBOARD`).
const SAND_PROUD: f32 = 0.03;
const SAND_DEEP: f32 = 1.5;
const SAND_HIGH: f32 = 0.12;
/// How far out from its water's edge its sand may reach, across: no farther than the ground about it
/// is measured (`features::SHORE`), so it never stands above grass that dips beyond. Its depth
/// into the bank (`SAND_DEEP`, square to the bank's slope) would reach about 3.4 m.
const SAND_WIDE: f32 = 2.0;
/// How round the joins of its channel, banks and stretches are.
const JOIN_ROUND: f32 = 0.3;
/// How round the sand's edges are.
const SAND_ROUND: f32 = 0.06;
const BLEND: f32 = 0.6;
/// The steepest a stretch may fall (a metre in four): steeper is laid at this.
const STEEPEST: f32 = 0.25;
const MOST_POINTS: usize = 20;
/// How far its bounds may reach from its origin (an element's bounds are within 64 m of it).
const REACH: f32 = 63.0;

struct River {
    seed: u32,
    half_width: f32,
    depth: f32,
    /// How high above the water its banks are cut back.
    bank: f32,
    course: Vec<Point>,
    /// What each kind of distance is divided by to stay never too long where the level falls
    /// along the course (its steepest stretch's fall a metre: the bowl by one and it, the banks
    /// and the level as their gradients grow).
    bowl_k: f32,
    cone_k: f32,
    level_k: f32,
    /// How much higher the water's level is taken from a stretch for each metre it is farther than
    /// the nearest: at least how steeply the course falls between any two of its points across
    /// the ground, so where stretches are near each other the lower never pulls the water down.
    level_slope: f32,
    /// And the water's: its level changes as fast as a stretch falls, and twice `level_slope`.
    water_k: f32,
}

impl Element for River {
    fn new(seed: u64) -> Self {
        let p = params();
        let mut course: Vec<Point> = p.get(3..).unwrap_or(&[]).chunks_exact(3).take(MOST_POINTS).map(|c| point(c[0], c[1], c[2])).collect();
        if course.len() < 2 {
            course = (0..9).map(|i| {
                let t = i as f32 / 8.0;
                point(-20.0 + 40.0 * t, -0.4 * t, 6.0 * sin(t * TAU))
            }).collect();
        }
        for c in course.iter_mut() {
            c.x = clamp(c.x, -REACH, REACH);
            c.z = clamp(c.z, -REACH, REACH);
        }
        // Each point no higher than the one before, and no stretch steeper than `STEEPEST`.
        for i in 1..course.len() {
            let run = (course[i] - course[i - 1]).flat_length();
            let lowest = course[i - 1].y - STEEPEST * run;
            course[i].y = clamp(course[i].y, lowest, course[i - 1].y);
        }
        let mut steep: f32 = 0.0;
        for w in course.windows(2) {
            let run = (w[1] - w[0]).flat_length();
            if run > 1e-4 {
                steep = max(steep, (w[0].y - w[1].y) / run);
            }
        }
        // How steeply the course falls between any two of its points across the ground, four to a
        // stretch.
        let mut along = Vec::with_capacity(course.len() * 4);
        for w in course.windows(2) {
            for k in 0..4 {
                let t = k as f32 / 4.0;
                along.push(w[0] + (w[1] - w[0]) * t);
            }
        }
        along.push(course[course.len() - 1]);
        let mut fall = 2.0 * steep;
        for (i, a) in along.iter().enumerate() {
            for b in &along[i + 1..] {
                let run = (*b - *a).flat_length();
                if run > 0.25 {
                    fall = max(fall, (a.y - b.y).abs() / run);
                }
            }
        }
        let level_slope = 1.5 * fall;
        let k = BANK_SLOPE;
        let half_width = clamp(param(&p, 0, 4.0), 0.3, 16.0) * 0.5;
        River {
            seed: (seed ^ (seed >> 32)) as u32,
            depth: clamp(param(&p, 1, 1.0), 0.15, 6.0),
            bank: clamp(param(&p, 2, BANK), 1.0, 12.0),
            course,
            bowl_k: 1.0 + steep,
            cone_k: ((1.0 + k * steep) * (1.0 + k * steep) + k * k).sqrt(),
            level_k: (1.0 + steep * steep).sqrt(),
            water_k: {
                let g = steep + 2.0 * level_slope;
                (1.0 + g * g).sqrt()
            },
            level_slope,
            half_width,
        }
    }

    fn name(&self) -> &str {
        "River"
    }

    fn sdf_bounds(&self) -> Option<ElementBounds> {
        // The banks at their highest run out this far past the course.
        let out = self.half_width + BANK_SLOPE * self.bank + 0.5;
        let (mut lo, mut hi) = (self.course[0], self.course[0]);
        for &c in &self.course {
            lo = lo.min(c);
            hi = hi.max(c);
        }
        let lo = point(max(lo.x - out, -64.0), lo.y - self.depth - SAND_DEEP - 0.3, max(lo.z - out, -64.0));
        let hi = point(min(hi.x + out, 64.0), hi.y + self.bank, min(hi.z + out, 64.0));
        Some(ElementBounds::new(lo, hi, BLEND))
    }

    fn opens(&self, p: Point, _view: &View) -> Option<f32> {
        Some(self.nearest(p).0)
    }

    fn sample(&self, p: Point, _view: &View) -> Answer {
        let (o, water, sand_top) = self.nearest(p);
        // Its edges rounded: a sharp edge's distance, the larger of its faces', reads short beside
        // it and stops rays where nothing is.
        let sand = smooth_max(smooth_max(-(o + SAND_PROUD), o - SAND_DEEP, SAND_ROUND), sand_top, SAND_ROUND);
        Answer::new(water, Material::Water).or(Answer::new(sand, Material::Sand))
    }

    fn scatter(&self) -> Vec<Scatter> {
        vec![Scatter::of(reeds(self.seed), 3.0, &[Material::Sand], 0.02, 6.0).lean(0.25, 0.35).upright(0.5).sway(0.12)]
    }
}

impl River {
    /// What it opens at `p`, its water there, and how far it is above where its sand may reach.
    fn nearest(&self, p: Point) -> (f32, f32, f32) {
        let (mut open, mut channel, mut lid) = (f32::MAX, f32::MAX, f32::MAX);
        // Each stretch's distance across from `p` and its level there, for the water's level.
        let mut near = [(0.0f32, 0.0f32); MOST_POINTS];
        let mut nearest_across = f32::MAX;
        for (i, w) in self.course.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            let ab = point(b.x - a.x, 0.0, b.z - a.z);
            let ap = point(p.x - a.x, 0.0, p.z - a.z);
            let len2 = ab.dot(ab);
            let t = if len2 > 1e-8 { clamp(ap.dot(ab) / len2, 0.0, 1.0) } else { 0.0 };
            let across = (ap - ab * t).flat_length();
            let l = mix(a.y, b.y, t);
            let up = p.y - l;
            near[i] = (across, l);
            nearest_across = min(nearest_across, across);
            let bowl = rounded_trough(across - self.half_width, up, self.depth, 0.8 * min(self.depth, self.half_width)) / self.bowl_k;
            let cone = (across - self.half_width - BANK_SLOPE * up) / self.cone_k;
            // Cut off halfway down the channel, not at the water: the crease where it is cut is then
            // deep inside what it opens, where no surface is to stop rays short.
            let above = max(max(cone, -(up + 0.5 * self.depth) / self.level_k), (up - (self.bank - BLEND)) / self.level_k);
            // Joined rounded, the channel to its banks and each stretch to the next: a sharp crease
            // reads short beside it, as a sharp edge does.
            open = smooth_union(open, smooth_union(bowl, above, JOIN_ROUND), JOIN_ROUND);
            channel = smooth_union(channel, bowl, JOIN_ROUND);
            // Below the level of some stretch it is beside: how far the water is in the air over it
            // (the channel is open upwards; without it, above the river read short, and rays crept
            // over it).
            lid = min(lid, max(up / self.level_k, across - (self.half_width + 1.0)));
        }
        // The water's level: each stretch's, raised by `level_slope` for each metre it is farther
        // than the nearest, the lowest of them. One level along the course without a step where
        // stretches meet (each stretch's own level held to beyond its end dipped the water in a
        // ring about each joint), and no steeper than `water_k` allows.
        let mut level = f32::MAX;
        for &(across, l) in &near[..self.course.len() - 1] {
            level = min(level, l + self.level_slope * (across - nearest_across));
        }
        // Sand up to a little above the water, near it: its top falls with the water's level, so
        // without a step where stretches meet.
        let sand_top = max((p.y - level - SAND_HIGH) / self.water_k, nearest_across - (self.half_width + SAND_WIDE));
        (open, max(max(channel, (p.y - level) / self.water_k), lid), sand_top)
    }
}

/// How far a point is from what lies within a channel's banks and above its bed `depth` below the
/// water, its bed's edges rounded by `round`: `out` how far the point is outside the banks, across,
/// `up` how far above the water. Exact where `out` is.
fn rounded_trough(out: f32, up: f32, depth: f32, round: f32) -> f32 {
    let a = out + round;
    let b = -up - depth + round;
    point(max(a, 0.0), max(b, 0.0), 0.0).length() + min(max(a, b), 0.0) - round
}

/// The larger of two distances, their meeting rounded within `k`: never too long where they are not.
fn smooth_max(a: f32, b: f32, k: f32) -> f32 {
    -smooth_union(-a, -b, k)
}

/// Five reeds, about a metre and a half: blades leaning out from one foot.
fn reeds(seed: u32) -> MeshData {
    let mut s = Seeds::of(seed as u64, 0x5eed);
    let mut m = MeshBuilder::new();
    for i in 0..5 {
        let a = i as f32 * TAU / 5.0 + s.next(-0.4, 0.4);
        let (c, sn) = (cos(a), sin(a));
        let h = s.next(1.0, 1.7);
        let lean = s.next(0.05, 0.25);
        let n = point(-sn, 0.2, c);
        m.tint(170, (205.0 + 30.0 * s.next(0.0, 1.0)) as u8, 120);
        m.ribbon(
            &[
                (point(c * 0.01, -0.05, sn * 0.01), 0.012, n),
                (point(c * lean * 0.4, h * 0.6, sn * lean * 0.4), 0.009, n),
                (point(c * lean, h, sn * lean), 0.001, n),
            ],
            Material::Leaf,
        );
    }
    m.build()
}

element!(River);
