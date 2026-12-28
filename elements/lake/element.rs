//! A lake (WORLD_PLAN.md, phase S): a feature placed on the ground and taken away again, not
//! written into an area. A basin carved into whatever it is placed on (`opens`), its banks cut
//! back at a slope above the water where the ground stands higher, water filling it to its level,
//! a ring of sand at the water's edge and reeds on it. Its rim is a stadium (two half circles
//! joined straight), its bed flat with a rounded edge: shapes whose distances are exact, so the
//! engine steps over its water and banks as far as it may and no farther.
//!
//! Placed with its origin at the water's surface in its middle: the engine sets it at the lowest
//! the ground is about its rim, so the water stands in it (`features::lake`). Params:
//! `[half length along x, half width along z, depth, bank]` in metres (7, 5, 1.6 and 4 if none are
//! given): `bank` how high above the water its banks are cut back, at one in two, to meet the
//! ground (`features::lake` measures it).

use plateau_sdk::*;

/// How far the banks run out for each metre they rise above the water.
const BANK_SLOPE: f32 = 2.0;
/// How high above the water the banks are cut back, if its params do not say: they say how high
/// the ground about it stands (`features::lake`), so its banks always reach the grass.
const BANK: f32 = 4.0;
/// The sand at the water's edge: how far it stands proud of the carved bank, how deep it goes into
/// the ground (deep enough that its far side never comes near a surface, where its edge with its
/// top would be sharp), and how high above the water it reaches (below the lowest of its rim,
/// `features::FREEBOARD`, so it is never seen standing on the grass).
const SAND_PROUD: f32 = 0.03;
const SAND_DEEP: f32 = 1.5;
const SAND_HIGH: f32 = 0.1;
/// How far out from its rim its sand may reach, across: no farther than the ground about it
/// is measured (`features::SHORE`), so it never stands above grass that dips beyond. Its depth
/// into the bank (`SAND_DEEP`, square to the bank's slope) would reach about 3.4 m.
const SAND_WIDE: f32 = 2.0;
/// How round the join of the basin and its banks is.
const JOIN_ROUND: f32 = 0.3;
/// How far its water runs on past its rim, into its sand: what it opens is rounded out past the rim
/// where the basin meets its banks (`JOIN_ROUND`), and no air is to stand between water and sand (as a river's does, `Channel`).
const WATER_PAST: f32 = 1.0;
/// How round the sand's edges are.
const SAND_ROUND: f32 = 0.06;
const BLEND: f32 = 0.8;

struct Lake {
    seed: u32,
    rx: f32,
    rz: f32,
    depth: f32,
    /// How high above the water its banks are cut back.
    bank: f32,
}

impl Element for Lake {
    fn new(seed: u64) -> Self {
        let p = params();
        Lake {
            seed: (seed ^ (seed >> 32)) as u32,
            rx: clamp(param(&p, 0, 7.0), 0.5, 24.0),
            rz: clamp(param(&p, 1, 5.0), 0.5, 24.0),
            depth: clamp(param(&p, 2, 1.6), 0.2, 8.0),
            bank: clamp(param(&p, 3, BANK), 1.0, 12.0),
        }
    }

    fn name(&self) -> &str {
        "Lake"
    }

    fn sdf_bounds(&self) -> Option<ElementBounds> {
        // The banks at their highest run out this far past the rim.
        let (hx, hz) = (self.rx + BANK_SLOPE * self.bank + 0.5, self.rz + BANK_SLOPE * self.bank + 0.5);
        Some(ElementBounds::new(point(-hx, -self.depth - SAND_DEEP - 0.3, -hz), point(hx, self.bank, hz), BLEND))
    }

    fn opens(&self, p: Point, _view: &View) -> Option<f32> {
        Some(self.opened(p))
    }

    fn sample(&self, p: Point, _view: &View) -> Answer {
        let o = self.opened(p);
        // Its edges rounded: a sharp edge's distance, the larger of its faces', reads short beside
        // it and stops rays where nothing is.
        let top = max(p.y - SAND_HIGH, self.outside_rim(p) - SAND_WIDE);
        let sand = smooth_max(smooth_max(-(o + SAND_PROUD), o - SAND_DEEP, SAND_ROUND), top, SAND_ROUND);
        // Its water as its own shape (`Answer::with_water`): below its level, out into the sand past
        // its rim, and on down into its bed as far as its sand goes (what is under that is the ground's).
        let water = max(max(self.outside_rim(p) - WATER_PAST, p.y), o - SAND_DEEP);
        Answer::new(sand, Material::Sand).with_water(water)
    }

    fn scatter(&self) -> Vec<Scatter> {
        vec![Scatter::of(reeds(self.seed), 3.0, &[Material::Sand], 0.02, 6.0).lean(0.25, 0.35).upright(0.5).sway(0.12)]
    }
}

impl Lake {
    /// How far outside its rim `p` is, across, negative inside: exactly, the rim a stadium (two
    /// half circles joined straight) `rx` long and `rz` wide from its middle.
    fn outside_rim(&self, p: Point) -> f32 {
        let r = min(self.rx, self.rz);
        let (along, across) = if self.rx >= self.rz { (abs(p.x), p.z) } else { (abs(p.z), p.x) };
        point(max(along - (max(self.rx, self.rz) - r), 0.0), 0.0, across).flat_length() - r
    }

    /// The basin: within its rim and above its bed, `depth` below the water, its bed's edge rounded;
    /// the exact distance to it.
    fn basin(&self, p: Point) -> f32 {
        rounded_trough(self.outside_rim(p), p.y, self.depth, 0.8 * min(self.depth, min(self.rx, self.rz)))
    }

    /// What it opens: the basin, and the banks cut back at `BANK_SLOPE` from its rim at the water,
    /// up to its `bank`.
    fn opened(&self, p: Point) -> f32 {
        let cone = (self.outside_rim(p) - BANK_SLOPE * p.y) / (1.0 + BANK_SLOPE * BANK_SLOPE).sqrt();
        // Cut off halfway down the basin, not at the water: the crease where it is cut is then deep
        // inside what it opens, where no surface is to stop rays short.
        let above = max(max(cone, -(p.y + 0.5 * self.depth)), p.y - (self.bank - BLEND));
        // Joined rounded at the rim, where the basin's wall meets the bank: a sharp crease there
        // would read short beside it, as a sharp edge does.
        smooth_union(self.basin(p), above, JOIN_ROUND)
    }
}

/// How far a point is from what lies within a rim and above a bed `depth` below the water, its
/// bed's edge rounded by `round`: `out` how far the point is outside the rim, across, `up` how far
/// above the water. Exact where `out` is.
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

element!(Lake);
