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

/// How high above the water the banks are cut back, if its params do not say: they say how high
/// the ground along it stands (`features::river`), so its banks always reach the grass.
const BANK: f32 = 3.0;
/// How far its sand reaches below its water at its deepest (`plateau_sdk::land`'s `SAND_DEEP`).
const SAND_DEEP: f32 = 1.5;
const BLEND: f32 = 0.6;
/// The steepest a stretch may fall (a metre in four): steeper is laid at this.
const STEEPEST: f32 = 0.25;
const MOST_POINTS: usize = 20;
/// How far its bounds may reach from its origin (an element's bounds are within 64 m of it).
const REACH: f32 = 63.0;

struct River {
    seed: u32,
    /// Its channel, water and sand (`plateau_sdk::Channel`, as the landscape's rivers are).
    channel: Channel,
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
        let width = clamp(param(&p, 0, 4.0), 0.3, 16.0);
        let depth = clamp(param(&p, 1, 1.0), 0.15, 6.0);
        let bank = clamp(param(&p, 2, BANK), 1.0, 12.0);
        River { seed: (seed ^ (seed >> 32)) as u32, channel: Channel::along(width, depth, bank, course) }
    }

    fn name(&self) -> &str {
        "River"
    }

    fn sdf_bounds(&self) -> Option<ElementBounds> {
        let c = &self.channel;
        // The banks at their highest run out this far past the course.
        let out = c.half_width + land::BANK_SLOPE * c.bank + 0.5;
        let (mut lo, mut hi) = (c.course[0], c.course[0]);
        for &q in &c.course {
            lo = lo.min(q);
            hi = hi.max(q);
        }
        let lo = point(max(lo.x - out, -64.0), lo.y - c.depth - SAND_DEEP - 0.3, max(lo.z - out, -64.0));
        let hi = point(min(hi.x + out, 64.0), hi.y + c.bank, min(hi.z + out, 64.0));
        Some(ElementBounds::new(lo, hi, BLEND))
    }

    fn opens(&self, p: Point, _view: &View) -> Option<f32> {
        Some(self.channel.nearest(p).0)
    }

    fn sample(&self, p: Point, _view: &View) -> Answer {
        let (_, water, sand) = self.channel.exact(p);
        Answer::new(water, Material::Water).or(Answer::new(sand, Material::Sand))
    }

    fn scatter(&self) -> Vec<Scatter> {
        vec![Scatter::of(reeds(self.seed), 3.0, &[Material::Sand], 0.02, 6.0).lean(0.25, 0.35).upright(0.5).sway(0.12)]
    }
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
