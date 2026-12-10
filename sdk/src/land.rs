//! The landscape an area lies in (WORLD_PLAN.md phase T): relief at large scale, the courses of
//! rivers, its lakes, and its paths and roads, made once for the whole world and given to each
//! tile as data (`land()`), so that tiles side by side meet because both are built on the same landscape, not
//! because either was told the other's borders.
//!
//! - **Heights**: `Land::height` reads a smooth surface (a uniform cubic B-spline) through the
//!   control points the tile is given; its tile adds detail on it. `Land::steepest` bounds how
//!   steep it is anywhere, so a distance made from it can be kept never too long.
//! - **Cover**: `Land::cover` is the ground's coat from the landscape alone (sand by the sea, stone
//!   where it is steep or high, moss below that, grass), so both sides of an edge are of the same
//!   stuff.
//! - **Courses**: each river the landscape draws near the tile, as a `Channel`: carved into the
//!   ground (`Channel::at`'s `open`), water standing in it at one level along its whole length, sand
//!   at its edges. `Land::rivers_at` asks them all.
//! - **Lakes**: each standing at one level in a hollow, held by ground all round its region:
//!   `Land::lake_at` says which lake a place is in and how much, `Land::lakes_at` how far its water
//!   is (water where the ground is below the level, in the region).
//! - **Ways**: paths and roads, each a line with its surface's height along it: `Land::ways_at`
//!   brings the ground to each way's height across its width and back to the tile's own over its
//!   shoulder, and says which way's surface a place is on (`Land::cover` coats it so).
//! - **Bridges**: where a road crosses a river high over its water (`Land::bridges`), it does so
//!   on a stone deck with low walls along it (`Land::bridges_at`, a solid to add to the ground);
//!   under it `Land::ways_at` leaves the ground its own, so the river's banks run under it.
//!
//! The same arithmetic is the engine's (`plateau_engine::landscape`), so the engine draws the
//! landscape far off as the tiles do near.

use crate::{Material, Point, WayKind, abs, clamp, max, min, mix, point, smooth_union};

/// How far a river's banks run out for each metre they rise.
pub const BANK_SLOPE: f32 = 2.0;
/// The sand at a river's edge: how far it stands proud of the carved bank, how deep it goes into
/// the ground (deep enough that its far side never comes near a surface, where its edge with its
/// top would be sharp), and how high above the water it reaches.
const SAND_PROUD: f32 = 0.03;
const SAND_DEEP: f32 = 1.5;
const SAND_HIGH: f32 = 0.12;
/// How far out from its water's edge a river's sand may reach, across.
const SAND_WIDE: f32 = 2.0;
/// How round the joins of a channel, its banks and its stretches are.
const JOIN_ROUND: f32 = 0.3;
/// How far under a lake's water a river's sand stays, where it runs through the lake.
const SAND_UNDER_LAKE: f32 = 0.05;
/// How round the sand's edges are.
const SAND_ROUND: f32 = 0.06;
/// How far over a channel is carved smoothly into what it is cut from.
pub const CHANNEL_BLEND: f32 = 0.6;

/// How much of a lake's region a place must be in for its water to be there: it ends between the
/// region's outermost points and the dam on them (`plateau_engine::landscape::LAKE_EDGE`).
pub const LAKE_EDGE: f32 = 0.9;

/// How far above a lake a tile's own relief comes back in full (`Land::lake_calm`).
pub const LAKE_CALM: f32 = 2.0;
/// How high above a lake its shore is sand.
const LAKE_BEACH: f32 = 0.5;
/// How high above the sea the shore is sand.
const BEACH: f32 = 1.2;
/// How steep (rise a metre across) the ground is bare stone, and from how high it is moss, then stone.
const ROCK_SLOPE: f32 = 0.9;
const MOSS_ABOVE: f32 = 260.0;
const STONE_ABOVE: f32 = 380.0;

/// How far out from a path's and a road's edges the ground about it is brought back to its own
/// (`plateau_engine::landscape`'s, the same).
pub const PATH_SHOULDER: f32 = 2.0;
pub const ROAD_SHOULDER: f32 = 3.0;
/// How much more than its shoulder's own slope a smoothstep over it can make the ground rise.
const SHOULDER_SLOPE: f32 = 1.5;

/// A bridge's deck: how thick; how high over the water a road must stand where it crosses a
/// river to cross it on one; how far along the road each way it may reach, how far apart it is
/// looked along for where the river's channel comes near, how near is near, and how much farther
/// than the last place near it reaches; over how far at each end the ground is brought back to
/// the road; and the low walls along its sides, how thick and how high
/// (`plateau_engine::landscape`'s, the same).
pub const DECK_DEPTH: f32 = 0.6;
pub const DECK_LEAST: f32 = 1.2;
pub const DECK_SEARCH: f32 = 30.0;
pub const DECK_STEP: f32 = 1.0;
pub const DECK_CLEAR: f32 = 0.5;
pub const DECK_PAST: f32 = 1.0;
pub const ABUTMENT: f32 = 3.0;
pub const PARAPET_THICK: f32 = 0.3;
pub const PARAPET_HIGH: f32 = 0.6;
/// What a bridge's distance is multiplied by to stay never too long: along a road its middle's
/// nearest place can move faster than the point asked about where it bends, and its deck follows
/// the road's climb.
const BRIDGE_KEEP: f32 = 0.8;

/// A path or a road of the landscape near the area: its points in the area's metres, `(x, y, z)`
/// where `y` is its surface's height there.
#[derive(Clone, Debug)]
pub struct Way {
    pub kind: WayKind,
    pub width: f32,
    pub points: Vec<Point>,
    /// The box it changes the ground in: its points, out by its width and shoulder.
    lo: (f32, f32),
    hi: (f32, f32),
}

impl Way {
    /// A way of `kind`, `width` wide, along `points`.
    pub fn new(kind: WayKind, width: f32, points: Vec<Point>) -> Way {
        let mut way = Way { kind, width, points, lo: (0.0, 0.0), hi: (0.0, 0.0) };
        let reach = way.reach();
        let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for p in &way.points {
            lo = (min(lo.0, p.x - reach), min(lo.1, p.z - reach));
            hi = (max(hi.0, p.x + reach), max(hi.1, p.z + reach));
        }
        way.lo = lo;
        way.hi = hi;
        way
    }

    /// How far out from its edges the ground about it is brought back to its own.
    pub fn shoulder(&self) -> f32 {
        match self.kind {
            WayKind::Path => PATH_SHOULDER,
            WayKind::Road => ROAD_SHOULDER,
        }
    }

    /// How far from its middle it changes the ground: half its width and its shoulder.
    pub fn reach(&self) -> f32 {
        self.width * 0.5 + self.shoulder()
    }

    /// What its surface is: worn earth on a path, stone on a road.
    pub fn material(&self) -> Material {
        match self.kind {
            WayKind::Path => Material::Soil,
            WayKind::Road => Material::Stone,
        }
    }

    /// How far `(x, z)` is from its middle, and its surface's height at the nearest place of it
    /// (read along the stretch). The engine's arithmetic (`plateau_engine::landscape::way_nearest`).
    pub fn nearest(&self, x: f32, z: f32) -> (f32, f32) {
        let (across, at) = self.nearest_at(x, z);
        (across, at.y)
    }

    /// As `nearest`, with the nearest place of its middle: `(x, y, z)`, `y` its surface's height.
    pub fn nearest_at(&self, x: f32, z: f32) -> (f32, Point) {
        line_nearest(&self.points, x, z)
    }
}

/// Where on the line `points` is nearest `(x, z)`: how far across from it, and that place, its `y`
/// read along the stretch (`plateau_engine::landscape::way_nearest`, the same arithmetic).
pub fn line_nearest(points: &[Point], x: f32, z: f32) -> (f32, Point) {
    let mut best = (f32::MAX, point(x, 0.0, z));
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (abx, abz) = (b.x - a.x, b.z - a.z);
        let (apx, apz) = (x - a.x, z - a.z);
        let len2 = abx * abx + abz * abz;
        let t = if len2 > 1e-8 { ((apx * abx + apz * abz) / len2).clamp(0.0, 1.0) } else { 0.0 };
        let (ex, ez) = (apx - abx * t, apz - abz * t);
        let across = (ex * ex + ez * ez).sqrt();
        if across < best.0 {
            best = (across, point(a.x + abx * t, a.y + (b.y - a.y) * t, a.z + abz * t));
        }
    }
    best
}

/// A bridge: where a road (`way`, its index in `Land::ways`) crosses a river at least `DECK_LEAST`
/// over its water. Its deck lies under the road wherever the nearest place of the road's middle is
/// within `reach` of `centre` (`(x, z)`): `reach.0` behind it (against `ahead`, the road's
/// direction where it crosses), `reach.1` ahead. Its top is the road's surface; `level` is the
/// road's surface where it crosses, `water` the river's.
#[derive(Clone, Copy, Debug)]
pub struct Bridge {
    pub way: usize,
    pub centre: (f32, f32),
    pub ahead: (f32, f32),
    pub reach: (f32, f32),
    pub level: f32,
    pub water: f32,
}

impl Bridge {
    /// How far its deck reaches at the most, either way.
    pub fn span(&self) -> f32 {
        max(self.reach.0, self.reach.1)
    }

    /// How far it reaches on the side of `at` (the road's middle there), and how far `at` is from
    /// where it crosses.
    pub fn reach_at(&self, at: (f32, f32)) -> (f32, f32) {
        let (dx, dz) = (at.0 - self.centre.0, at.1 - self.centre.1);
        let reach = if dx * self.ahead.0 + dz * self.ahead.1 >= 0.0 { self.reach.1 } else { self.reach.0 };
        (reach, flat_dist(at, self.centre))
    }
}

/// The places along the line `points` every `DECK_STEP` from `t` of its stretch `k`, ahead (or
/// behind), as far as `DECK_SEARCH` along it or its end (`plateau_engine::landscape::walk`, the
/// same arithmetic).
pub fn walk(points: &[Point], k: usize, t: f32, ahead: bool) -> Vec<Point> {
    if k + 1 >= points.len() {
        return Vec::new();
    }
    let lerp = |a: Point, b: Point, t: f32| point(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, a.z + (b.z - a.z) * t);
    let mut out = vec![lerp(points[k], points[k + 1], t)];
    let mut at = out[0];
    let mut next = if ahead { k + 1 } else { k };
    let mut left = DECK_STEP;
    let mut walked = 0.0;
    while walked < DECK_SEARCH {
        let to = points[next];
        let d = flat_dist((at.x, at.z), (to.x, to.z));
        if d >= left {
            at = lerp(at, to, left / d);
            walked += DECK_STEP;
            out.push(at);
            left = DECK_STEP;
        } else {
            left -= d;
            at = to;
            if ahead {
                if next + 1 >= points.len() {
                    break;
                }
                next += 1;
            } else {
                if next == 0 {
                    break;
                }
                next -= 1;
            }
        }
    }
    out
}

/// How far from where a road crosses a river (`places`, the road walked one way from there) its
/// deck must reach: past the last place within `DECK_CLEAR` and the road's `half` width of the
/// river's channel (`course`, its points at its water's level, as wide as it opens at the road's
/// height there), and `DECK_PAST` more (`plateau_engine::landscape::deck_reach`, the same).
pub fn deck_reach(places: &[Point], course: &[Point], width: f32, bank: f32, half: f32) -> f32 {
    if places.is_empty() || course.is_empty() {
        return DECK_PAST;
    }
    let c = (places[0].x, places[0].z);
    let (hw, bank) = (clamp(width, 0.3, 64.0) * 0.5, clamp(bank, 1.0, 24.0));
    let mut reach: f32 = 0.0;
    for p in places {
        let (d, at) = line_nearest(course, p.x, p.z);
        let rise = clamp(p.y - at.y, 0.0, bank);
        if d < hw + BANK_SLOPE * rise + half + DECK_CLEAR {
            reach = max(reach, flat_dist((p.x, p.z), c));
        }
    }
    reach + DECK_PAST
}
/// How far apart two places are across the ground.
fn flat_dist(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((a.0 - b.0) * (a.0 - b.0) + (a.1 - b.1) * (a.1 - b.1)).sqrt()
}

/// Where the stretch `a`..`b` crosses the stretch `p`..`q` across the ground: how far along each
/// (`t` of the first, half-open; `u` of the second, closed), and the sine of the angle between
/// them (`plateau_engine::landscape::meet`, the same arithmetic).
pub fn meet(a: Point, b: Point, p: Point, q: Point) -> Option<(f32, f32, f32)> {
    let (rx, rz) = (b.x - a.x, b.z - a.z);
    let (sx, sz) = (q.x - p.x, q.z - p.z);
    let (rl, sl) = ((rx * rx + rz * rz).sqrt(), (sx * sx + sz * sz).sqrt());
    let denom = rx * sz - rz * sx;
    if rl < 1e-4 || sl < 1e-4 || abs(denom) < 1e-6 * rl * sl {
        return None;
    }
    let (px, pz) = (p.x - a.x, p.z - a.z);
    let t = (px * sz - pz * sx) / denom;
    let u = (px * rz - pz * rx) / denom;
    ((0.0..1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u, abs(denom) / (rl * sl)))
}

/// What the ways are at a place (`Land::ways_at`).
#[derive(Clone, Copy, Debug)]
pub struct WaysAt {
    /// The ground's height there with the ways on it.
    pub height: f32,
    /// Which way's surface it is on (a road's over a path's), if any.
    pub on: Option<WayKind>,
    /// How much of the height is the ways' (one across a way, less over its shoulder, none away).
    pub weight: f32,
}

/// The landscape where an area lies, read from what the engine gives it.
#[derive(Clone, Debug)]
pub struct Land {
    /// Where its first control point is, in the area's metres, and how far apart they are.
    pub west: f32,
    pub north: f32,
    pub spacing: f32,
    /// How many control points along each side.
    pub across: usize,
    heights: Vec<f32>,
    /// The sea's level.
    pub sea: f32,
    /// The rivers near the area's square.
    pub rivers: Vec<Channel>,
    /// The lakes whose regions reach into its grid: each one's level.
    pub lakes: Vec<f32>,
    /// Which lake's region each control point is in: its index and one, or nought.
    lake_of: Vec<u32>,
    /// The paths and roads near the area's square.
    pub ways: Vec<Way>,
    /// Where its roads cross its rivers on bridges.
    pub bridges: Vec<Bridge>,
    steepest: f32,
    ways_steep: f32,
}

/// The landscape the area lies in, or `None` for an area by itself, or an element. Ask once, in
/// `new`.
pub fn land() -> Option<Land> {
    #[cfg(target_arch = "wasm32")]
    {
        crate::bindings::plateau::region::host::landscape().map(Land::from_raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::native::LAND.with(|l| l.borrow().clone()).map(Land::from_raw)
    }
}

impl Land {
    /// Read from what the engine gave: a grid too small, or heights too few, is taken as flat at
    /// nought.
    pub fn from_raw(raw: crate::bindings::plateau::region::types::Land) -> Land {
        let across = (raw.across as usize).max(4);
        let mut heights = raw.heights;
        heights.resize(across * across, 0.0);
        for h in heights.iter_mut() {
            if !h.is_finite() {
                *h = 0.0;
            }
        }
        let spacing = if raw.spacing.is_finite() && raw.spacing > 0.01 { raw.spacing } else { 8.0 };
        let rivers = raw
            .courses
            .iter()
            .filter(|c| c.kind == crate::CourseKind::River && c.points.len() >= 2)
            .map(|c| {
                let points = c.points.iter().map(|q| point(q.x, q.level, q.z)).collect();
                Channel::with_slopes(c.width, c.depth, c.bank, points, c.level_slope, c.steepest)
            })
            .collect();
        // Each lake's points, those outside the grid, or a second lake's, left out.
        let mut lake_of = vec![0u32; across * across];
        let mut lakes = Vec::with_capacity(raw.lakes.len());
        for l in &raw.lakes {
            lakes.push(if l.level.is_finite() { l.level } else { f32::MIN });
            for &c in &l.cells {
                if let Some(o) = lake_of.get_mut(c as usize)
                    && *o == 0
                {
                    *o = lakes.len() as u32;
                }
            }
        }
        let ways = raw
            .ways
            .iter()
            .filter(|w| w.points.len() >= 2 && w.width.is_finite() && w.width > 0.0 && w.points.iter().all(|q| q.x.is_finite() && q.y.is_finite() && q.z.is_finite()))
            .map(|w| Way::new(w.kind, w.width, w.points.iter().map(|q| point(q.x, q.y, q.z)).collect()))
            .collect();
        let mut land = Land { west: raw.west, north: raw.north, spacing, across, heights, sea: raw.sea, rivers, lakes, lake_of, ways, bridges: Vec::new(), steepest: 0.0, ways_steep: 0.0 };
        land.bridges = land.find_bridges();
        land.steepest = land.find_steepest();
        land.ways_steep = land.find_ways_steep();
        land
    }

    fn at(&self, i: usize, j: usize) -> f32 {
        self.heights[j * self.across + i]
    }

    /// The cell `(x, z)` is in and how far across it, each held to where the grid reaches.
    fn cell(&self, x: f32, z: f32) -> (usize, f32, usize, f32) {
        let last = self.across - 3;
        let along = |v: f32, first: f32| -> (usize, f32) {
            let u = (v - first) / self.spacing;
            let f = u.floor();
            if f < 1.0 {
                (1, 0.0)
            } else if f > last as f32 - 1.0 {
                (last, if f > last as f32 { 1.0 } else { u - f })
            } else {
                (f as usize, u - f)
            }
        };
        let (i, tx) = along(x, self.west);
        let (j, tz) = along(z, self.north);
        (i, tx, j, tz)
    }

    /// The ground's large shape at `(x, z)` of the area: its height, from the smooth surface the
    /// control points make (the same in every tile, and in the engine).
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let (i, tx, j, tz) = self.cell(x, z);
        let wx = spline_weights(tx);
        let wz = spline_weights(tz);
        let mut h = 0.0;
        for (b, &w) in wz.iter().enumerate() {
            let row = j + b - 1;
            let line = wx[0] * self.at(i - 1, row) + wx[1] * self.at(i, row) + wx[2] * self.at(i + 1, row) + wx[3] * self.at(i + 2, row);
            h += w * line;
        }
        h
    }

    /// How the ground's large shape rises at `(x, z)`: along x, along z (metres a metre).
    pub fn gradient(&self, x: f32, z: f32) -> (f32, f32) {
        let (i, tx, j, tz) = self.cell(x, z);
        let (wx, dx) = (spline_weights(tx), spline_slopes(tx));
        let (wz, dz) = (spline_weights(tz), spline_slopes(tz));
        let (mut gx, mut gz) = (0.0, 0.0);
        for b in 0..4 {
            let row = j + b - 1;
            let c = [self.at(i - 1, row), self.at(i, row), self.at(i + 1, row), self.at(i + 2, row)];
            gx += wz[b] * (dx[0] * c[0] + dx[1] * c[1] + dx[2] * c[2] + dx[3] * c[3]);
            gz += dz[b] * (wx[0] * c[0] + wx[1] * c[1] + wx[2] * c[2] + wx[3] * c[3]);
        }
        (gx / self.spacing, gz / self.spacing)
    }

    /// How steep the ground's large shape is at `(x, z)`: its rise a metre, the steepest way.
    pub fn slope(&self, x: f32, z: f32) -> f32 {
        let (gx, gz) = self.gradient(x, z);
        (gx * gx + gz * gz).sqrt()
    }

    /// The steepest it is anywhere it reaches: a distance `(y - height) / sqrt(1 + steepest²)` is
    /// never too long. (A B-spline's slope is a blend of its control points' differences.)
    pub fn steepest(&self) -> f32 {
        self.steepest
    }

    /// How much more steeply the ways can make a tile's ground rise than it would without them,
    /// at most: over a shoulder the ground goes from its own height to a way's (a smoothstep, so at
    /// most `SHOULDER_SLOPE` times the difference over the shoulder), and along a way as the way
    /// does. For a tile whose own ground stands within `swell` of the landscape's: divide a
    /// distance from its height by `sqrt(1 + (steepest + its own + ways_steep)²)` to keep it never
    /// too long. Nought where no way is near.
    pub fn ways_steep(&self) -> f32 {
        self.ways_steep
    }

    fn find_ways_steep(&self) -> f32 {
        // The most a tile's own swell and roughness stand off the landscape's height (the ground's:
        // at most 0.575 m), and a little more for what the line between two points misses.
        const SWELL: f32 = 0.8;
        let mut sum = 0.0;
        for w in &self.ways {
            let reach = w.reach();
            let (mut off, mut along): (f32, f32) = (0.0, 0.0);
            // Only where it can reach the area's square (a point past the window's grid would be read
            // at its edge): its stretches with an end within its reach and a stretch's length.
            let near = |p: &Point| p.x > -reach - 20.0 && p.x < crate::WIDTH + reach + 20.0 && p.z > -reach - 20.0 && p.z < crate::WIDTH + reach + 20.0;
            for (k, p) in w.points.iter().enumerate() {
                if !near(p) && !w.points.get(k + 1).is_some_and(near) {
                    continue;
                }
                // Across its reach about each point, and halfway to the next.
                let mut at = vec![*p];
                if let Some(q) = w.points.get(k + 1) {
                    at.push((*p + *q) * 0.5);
                    let run = ((q.x - p.x) * (q.x - p.x) + (q.z - p.z) * (q.z - p.z)).sqrt();
                    if run > 1e-3 {
                        along = max(along, abs(q.y - p.y) / run);
                    }
                }
                const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
                for c in at {
                    for (dx, dz) in [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0), (D, D), (D, -D), (-D, D), (-D, -D)] {
                        off = max(off, abs(c.y - self.height(c.x + dx * reach, c.z + dz * reach)));
                    }
                }
            }
            sum += along + SHOULDER_SLOPE * (off + SWELL) / w.shoulder();
        }
        // At a bridge's ends the ground is brought from its own to the road over `ABUTMENT`: from
        // as low as the river's water, under the deck.
        for b in &self.bridges {
            let reach = b.span() + self.ways[b.way].reach();
            if b.centre.0 > -reach && b.centre.0 < crate::WIDTH + reach && b.centre.1 > -reach && b.centre.1 < crate::WIDTH + reach {
                sum += SHOULDER_SLOPE * (b.level - b.water + SWELL) / ABUTMENT;
            }
        }
        sum
    }

    /// The bridges of its ways over its rivers: every crossing of a road's stretch and a river's
    /// that stands at least `DECK_LEAST` over its water, in order of the roads, their stretches,
    /// the rivers and theirs (`plateau_engine::landscape::bridges`, the same).
    fn find_bridges(&self) -> Vec<Bridge> {
        let mut out = Vec::new();
        for (wi, w) in self.ways.iter().enumerate() {
            if w.kind != WayKind::Road {
                continue;
            }
            for (k, s) in w.points.windows(2).enumerate() {
                for c in &self.rivers {
                    for r in c.course.windows(2) {
                        let Some((t, u, _)) = meet(s[0], s[1], r[0], r[1]) else { continue };
                        let level = s[0].y + (s[1].y - s[0].y) * t;
                        let water = r[0].y + (r[1].y - r[0].y) * u;
                        if level - water < DECK_LEAST {
                            continue;
                        }
                        let centre = (s[0].x + (s[1].x - s[0].x) * t, s[0].z + (s[1].z - s[0].z) * t);
                        let len = flat_dist((s[0].x, s[0].z), (s[1].x, s[1].z));
                        let ahead = ((s[1].x - s[0].x) / len, (s[1].z - s[0].z) / len);
                        let reach = [false, true].map(|a| deck_reach(&walk(&w.points, k, t, a), &c.course, c.half_width * 2.0, c.bank, w.width * 0.5));
                        out.push(Bridge { way: wi, centre, ahead, reach: (reach[0], reach[1]), level, water });
                    }
                }
            }
        }
        out
    }

    /// How much of way `way`'s pull on the ground is left at its middle's nearest place `at`: none
    /// under a bridge's span short of its last `ABUTMENT`, all past it.
    fn under_bridges(&self, way: usize, at: (f32, f32)) -> f32 {
        let mut g: f32 = 1.0;
        for b in &self.bridges {
            if b.way != way {
                continue;
            }
            let (reach, d) = b.reach_at(at);
            let t = clamp((d - (reach - ABUTMENT)) / ABUTMENT, 0.0, 1.0);
            g = min(g, t * t * (3.0 - 2.0 * t));
        }
        g
    }

    /// How far `p` is from the stone of the bridges: each one's deck, `DECK_DEPTH` thick under the
    /// road's surface across its width, and a low wall along each side of it. Add it to the ground
    /// (`Answer::new(land.bridges_at(p), Material::Stone)`), after the rivers are carved: it stands
    /// over their water. Far from every bridge, a distance no longer than the true one.
    pub fn bridges_at(&self, p: Point) -> f32 {
        let mut d = f32::MAX;
        for b in &self.bridges {
            let w = &self.ways[b.way];
            let half = w.width * 0.5;
            // Everything of it is within its span and half the road's width of its middle, across;
            // and near its level, up and down (its deck is flat across its span).
            let far = flat_dist((p.x, p.z), b.centre) - (b.span() + half);
            let off = max(p.y - (b.level + PARAPET_HIGH + 1.0), b.level - DECK_DEPTH - 1.0 - p.y);
            let bound = max(far, off);
            if bound > 0.5 {
                d = min(d, bound);
                continue;
            }
            let (across, at) = w.nearest_at(p.x, p.z);
            let (reach, from) = b.reach_at((at.x, at.z));
            let along = from - reach;
            let deck = max(max(across - half, along), max(p.y - at.y, at.y - DECK_DEPTH - p.y));
            let wall = max(max(max(across - half, half - PARAPET_THICK - across), along), max(p.y - (at.y + PARAPET_HIGH), at.y - 0.05 - p.y));
            d = min(d, min(deck, wall) * BRIDGE_KEEP);
        }
        d
    }

    /// The ground at `(x, z)` with the ways on it, `ground` its height there without them (the
    /// tile's own: the landscape's with its swell): brought to each way's height in turn (the paths,
    /// then the roads: where they meet, the road's surface is kept), wholly
    /// across its width and less and less over its shoulder (a smoothstep), but not built up under a
    /// bridge's span (cut down to it there, as anywhere), so the river's banks run under its deck
    /// (`bridges_at`), and which way's
    /// surface it is on. The engine's arithmetic (`plateau_engine::landscape::ways_surface`), so a tile and
    /// the law, and the tile beside it, agree on it.
    pub fn ways_at(&self, x: f32, z: f32, ground: f32) -> WaysAt {
        let mut h = ground;
        let mut on: Option<WayKind> = None;
        let mut most: f32 = 0.0;
        // Paths first, then roads: where a path meets a road, the road's surface is kept.
        let paths = self.ways.iter().enumerate().filter(|(_, w)| w.kind == WayKind::Path);
        for (i, w) in paths.chain(self.ways.iter().enumerate().filter(|(_, w)| w.kind != WayKind::Path)) {
            if x < w.lo.0 || x > w.hi.0 || z < w.lo.1 || z > w.hi.1 {
                continue;
            }
            let half = w.width * 0.5;
            let reach = w.reach();
            let (across, at) = w.nearest_at(x, z);
            if across >= reach {
                continue;
            }
            let y = at.y;
            let t = ((across - half) / (reach - half)).clamp(0.0, 1.0);
            let weight = 1.0 - t * t * (3.0 - 2.0 * t);
            // Under a bridge the road cuts the ground down to it, but does not build it up.
            let weight = if y < h { weight } else { weight * self.under_bridges(i, (at.x, at.z)) };
            h += (y - h) * weight;
            most = max(most, weight);
            if across <= half && on.is_none_or(|o| w.kind == WayKind::Road && o == WayKind::Path) {
                on = Some(w.kind);
            }
        }
        WaysAt { height: h, on, weight: most }
    }

    fn find_steepest(&self) -> f32 {
        let (mut sx, mut sz): (f32, f32) = (0.0, 0.0);
        for j in 0..self.across {
            for i in 0..self.across {
                if i + 1 < self.across {
                    sx = max(sx, abs(self.at(i + 1, j) - self.at(i, j)));
                }
                if j + 1 < self.across {
                    sz = max(sz, abs(self.at(i, j + 1) - self.at(i, j)));
                }
            }
        }
        let (sx, sz) = (sx / self.spacing, sz / self.spacing);
        (sx * sx + sz * sz).sqrt()
    }

    /// What the ground is coated with at `(x, z)`, from the landscape alone: on a way, its surface
    /// (worn earth on a path, stone on a road); sand on the sea's shore and a lake's, bare stone
    /// where it is steep, and high up moss, then stone; else grass.
    pub fn cover(&self, x: f32, z: f32) -> Material {
        if let Some(kind) = self.ways_at(x, z, 0.0).on {
            return match kind {
                WayKind::Path => Material::Soil,
                WayKind::Road => Material::Stone,
            };
        }
        let height = self.height(x, z);
        let above = height - self.sea;
        let slope = self.slope(x, z);
        let by_a_lake = self.lake_at(x, z).is_some_and(|(_, level, within)| within >= 0.5 && height < level + LAKE_BEACH);
        if above < BEACH || by_a_lake {
            Material::Sand
        } else if slope > ROCK_SLOPE || above > STONE_ABOVE {
            Material::Stone
        } else if above > MOSS_ABOVE {
            Material::Moss
        } else {
            Material::Grass
        }
    }

    /// The lake whose region `(x, z)` is most within, if any: its index, its level, and how much
    /// within (from nought to one: its share of the corners of the cell about the place, each
    /// weighed as near as it is). Its water is where that is over `LAKE_EDGE`. The engine's
    /// arithmetic (`plateau_engine::landscape::lake_in_cell`).
    pub fn lake_at(&self, x: f32, z: f32) -> Option<(usize, f32, f32)> {
        let across = self.across;
        let (u, v) = ((x - self.west) / self.spacing, (z - self.north) / self.spacing);
        let (fi, fj) = (u.floor(), v.floor());
        if fi < 0.0 || fj < 0.0 || fi >= (across - 1) as f32 || fj >= (across - 1) as f32 {
            return None;
        }
        let (i, j) = (fi as usize, fj as usize);
        let (tx, tz) = (u - fi, v - fj);
        let corners = [(j * across + i, (1.0 - tx) * (1.0 - tz)), (j * across + i + 1, tx * (1.0 - tz)), ((j + 1) * across + i, (1.0 - tx) * tz), ((j + 1) * across + i + 1, tx * tz)];
        let mut best: Option<(u32, f32)> = None;
        for &(k, _) in &corners {
            let o = self.lake_of[k];
            if o == 0 || best.is_some_and(|b| b.0 == o) {
                continue;
            }
            let within: f32 = corners.iter().filter(|c| self.lake_of[c.0] == o).map(|c| c.1).sum();
            if best.is_none_or(|b| within > b.1 || (within == b.1 && o < b.0)) {
                best = Some((o, within));
            }
        }
        best.map(|(o, within)| (o as usize - 1, self.lakes[o as usize - 1], within))
    }

    /// How much of a tile's own relief (its swell, added on the landscape's height) to keep at
    /// `(x, z)`: none on a lake's bed and up to its water, all from `LAKE_CALM` metres above its
    /// level and outside its region, read across between. A lake's bed is nearly flat, and swell
    /// on it would lift half of it out of the water: a lake is calm ground, its shore where the
    /// landscape's is. From the landscape alone, so two tiles agree on it.
    pub fn lake_calm(&self, x: f32, z: f32) -> f32 {
        match self.lake_at(x, z) {
            Some((_, level, within)) => {
                let above = clamp((self.height(x, z) - level) / LAKE_CALM, 0.0, 1.0);
                let within = clamp(within, 0.0, 1.0);
                1.0 - (1.0 - above) * within * within * (3.0 - 2.0 * within)
            }
            None => 1.0,
        }
    }

    /// How far `p` is from the lakes' water, as its own shape: below their level within their
    /// regions, on down through the ground (`Answer::with_water` cuts the ground out of it, so the
    /// water fills what is open below the level). Never longer than the true distance; where no
    /// lake is near, how far it is at least.
    pub fn lakes_at(&self, p: Point) -> f32 {
        // How much within changes at most √2 a spacing a metre: so far from where it is `LAKE_EDGE`.
        let edge = |within: f32| (LAKE_EDGE - within) * self.spacing * core::f32::consts::FRAC_1_SQRT_2;
        match self.lake_at(p.x, p.z) {
            Some((_, level, within)) => max(p.y - level, edge(within)),
            None => edge(0.0),
        }
    }

    /// The rivers at `p`: how far it is from the space their channels open (carve it out of the
    /// ground), from their water, and from their sand. Far from every river, each is a distance no
    /// longer than the true one.
    ///
    /// In a lake's region their sand stays under the lake's water.
    ///
    /// Their sand is a coat on what they open together, not on what each opens: where a river
    /// widens (one course ends and the next begins) or a tributary flows in, the end of one
    /// channel lies in the water of the other, and a coat about each would stand across it.
    pub fn rivers_at(&self, p: Point) -> RiversAt {
        let (mut open, mut water, mut top) = (f32::MAX, f32::MAX, f32::MAX);
        for r in &self.rivers {
            let (o, w, t) = r.parts(p);
            open = min(open, o);
            water = min(water, w);
            top = min(top, t);
        }
        let mut sand = sand_about(open, top);
        // In a lake, its sand under the lake's water (a river's stands a little above its own).
        if let Some((_, level, within)) = self.lake_at(p.x, p.z) {
            let inside = (within - LAKE_EDGE) * self.spacing * core::f32::consts::FRAC_1_SQRT_2;
            sand = max(sand, min(p.y - (level - SAND_UNDER_LAKE), inside));
        }
        RiversAt { open, water, sand }
    }
}

/// What the rivers are at a point (`Land::rivers_at`).
#[derive(Clone, Copy, Debug)]
pub struct RiversAt {
    /// How far from the space their channels open (negative inside): cut it from the ground.
    pub open: f32,
    /// How far from their water, as its own shape (`Answer::with_water`): below its level, a metre
    /// into its banks and on down into its bed as far as their sand goes; and how far from their
    /// sand.
    pub water: f32,
    pub sand: f32,
}

/// The cubic B-spline's weights for the four control points about a place `t` of the way across
/// its cell (they sum to one, each at least nought).
pub fn spline_weights(t: f32) -> [f32; 4] {
    let s = 1.0 - t;
    let t2 = t * t;
    let t3 = t2 * t;
    [s * s * s / 6.0, (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0, (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0, t3 / 6.0]
}

/// How fast each weight changes as `t` does.
pub fn spline_slopes(t: f32) -> [f32; 4] {
    let s = 1.0 - t;
    let t2 = t * t;
    [-0.5 * s * s, 1.5 * t2 - 2.0 * t, -1.5 * t2 + t + 0.5, 0.5 * t2]
}

/// A channel carved along a course, water in it at one level along its whole length, sand at its
/// edges: a river, the landscape's (`Land::rivers`) or an element's (`elements/river`). Its points
/// are in order downstream, each at the water's surface there (`y`), no higher than the one before.
///
/// The water's level is each stretch's, raised by `level_slope` for each metre it is farther than
/// the nearest stretch, the lowest of them: continuous along the course (each stretch's own level
/// held beyond its end would dip the water in a ring about each joint), and no steeper than
/// `water_k` allows. Its banks are cut back at one in `BANK_SLOPE` up to `bank` above the water.
#[derive(Clone, Debug)]
pub struct Channel {
    pub half_width: f32,
    pub depth: f32,
    pub bank: f32,
    pub course: Vec<Point>,
    /// What each kind of distance is divided by to stay never too long where the level falls along
    /// the course (its steepest stretch's fall a metre: the bowl by one and it, the banks and the
    /// level as their gradients grow).
    bowl_k: f32,
    cone_k: f32,
    level_k: f32,
    level_slope: f32,
    water_k: f32,
    /// Where anything of it is (its banks at their highest, its sand at its deepest), and outside
    /// it how far away it is at least.
    lo: Point,
    hi: Point,
}

impl Channel {
    /// A channel `width` wide and `depth` deep along `course`, its banks cut back up to `bank`, its
    /// level's slope found from its own points: how steeply it falls between any two of them
    /// across the ground.
    pub fn along(width: f32, depth: f32, bank: f32, course: Vec<Point>) -> Channel {
        let steepest = steepest_stretch(&course);
        let level_slope = level_slope(&course, steepest);
        Channel::with_slopes(width, depth, bank, course, level_slope, steepest)
    }

    /// As `along`, its `level_slope` and `steepest` given: those of the whole course, when it is
    /// given only the stretches near (`Land::rivers`), so every tile it crosses has one level.
    pub fn with_slopes(width: f32, depth: f32, bank: f32, course: Vec<Point>, level_slope: f32, steepest: f32) -> Channel {
        let half_width = clamp(width, 0.3, 64.0) * 0.5;
        let depth = clamp(depth, 0.15, 8.0);
        let bank = clamp(bank, 1.0, 24.0);
        let steep = clamp(steepest, 0.0, 4.0);
        let level_slope = clamp(level_slope, 0.0, 16.0);
        let k = BANK_SLOPE;
        let out = half_width + BANK_SLOPE * bank + SAND_WIDE + 1.0;
        let (lo, hi) = if let Some(&first) = course.first() {
            let (mut lo, mut hi) = (first, first);
            for &c in &course[1..] {
                lo = lo.min(c);
                hi = hi.max(c);
            }
            (point(lo.x - out, lo.y - depth - SAND_DEEP - 1.0, lo.z - out), point(hi.x + out, hi.y + bank + 1.0, hi.z + out))
        } else {
            (point(f32::MAX, f32::MAX, f32::MAX), point(f32::MIN, f32::MIN, f32::MIN))
        };
        Channel {
            half_width,
            depth,
            bank,
            bowl_k: 1.0 + steep,
            cone_k: ((1.0 + k * steep) * (1.0 + k * steep) + k * k).sqrt(),
            level_k: (1.0 + steep * steep).sqrt(),
            water_k: {
                let g = steep + 2.0 * level_slope;
                (1.0 + g * g).sqrt()
            },
            level_slope,
            lo,
            hi,
            course,
        }
    }

    /// The box everything of it is within.
    pub fn bounds(&self) -> (Point, Point) {
        (self.lo, self.hi)
    }

    /// At `p`: how far from the space it opens (negative inside), from its water, and from its
    /// sand. Outside its bounds, how far from them, for each: never longer than the true distances
    /// (and cheaper: a tile asks every river near it about every point).
    pub fn at(&self, p: Point) -> (f32, f32, f32) {
        match self.outside(p) {
            Some(far) => (far, far, far),
            None => self.exact(p),
        }
    }

    /// As `at`, everywhere as near as it can be found, its bounds not taken as a shortcut.
    pub fn exact(&self, p: Point) -> (f32, f32, f32) {
        let (o, water, sand_top) = self.nearest(p);
        (o, water, sand_about(o, sand_top))
    }

    /// As `nearest`, outside its bounds how far from them for each (as `at`): what it opens, its
    /// water, and how far above where its sand may reach.
    pub fn parts(&self, p: Point) -> (f32, f32, f32) {
        match self.outside(p) {
            Some(far) => (far, far, far),
            None => self.nearest(p),
        }
    }

    /// Outside its bounds, how far from anything of it at least. Nothing of it is within a metre
    /// of its bounds: half of that is added, so the bound never comes to nought where nothing is
    /// (a ray would stop there).
    fn outside(&self, p: Point) -> Option<f32> {
        let outside = point(max(max(self.lo.x - p.x, p.x - self.hi.x), 0.0), max(max(self.lo.y - p.y, p.y - self.hi.y), 0.0), max(max(self.lo.z - p.z, p.z - self.hi.z), 0.0)).length();
        (outside > 0.0).then_some(outside + 0.5)
    }

    /// What it opens at `p`, its water there, and how far it is above where its sand may reach.
    pub fn nearest(&self, p: Point) -> (f32, f32, f32) {
        if self.course.len() < 2 {
            return (f32::MAX, f32::MAX, f32::MAX);
        }
        let (mut open, mut lid) = (f32::MAX, f32::MAX);
        let mut nearest_across = f32::MAX;
        let mut level = f32::MAX;
        // Each stretch's distance across from `p` and its level there, for the water's level.
        let stretches = self.course.len() - 1;
        let mut near_stack: [(f32, f32); 64] = [(0.0, 0.0); 64];
        let mut near_heap: Vec<(f32, f32)> = if stretches > 64 { Vec::with_capacity(stretches) } else { Vec::new() };
        for (i, w) in self.course.windows(2).enumerate() {
            let (a, b) = (w[0], w[1]);
            let ab = point(b.x - a.x, 0.0, b.z - a.z);
            let ap = point(p.x - a.x, 0.0, p.z - a.z);
            let len2 = ab.dot(ab);
            let t = if len2 > 1e-8 { clamp(ap.dot(ab) / len2, 0.0, 1.0) } else { 0.0 };
            let across = (ap - ab * t).flat_length();
            let l = mix(a.y, b.y, t);
            if stretches <= 64 {
                near_stack[i] = (across, l);
            } else {
                near_heap.push((across, l));
            }
            let up = p.y - l;
            nearest_across = min(nearest_across, across);
            let bowl = rounded_trough(across - self.half_width, up, self.depth, 0.8 * min(self.depth, self.half_width)) / self.bowl_k;
            let cone = (across - self.half_width - BANK_SLOPE * up) / self.cone_k;
            // Cut off halfway down the channel, not at the water: the crease where it is cut is then
            // deep inside what it opens, where no surface is to stop rays short.
            let above = max(max(cone, -(up + 0.5 * self.depth) / self.level_k), (up - (self.bank - CHANNEL_BLEND)) / self.level_k);
            // Joined rounded, the channel to its banks and each stretch to the next: a sharp crease
            // reads short beside it, as a sharp edge does.
            open = smooth_union(open, smooth_union(bowl, above, JOIN_ROUND), JOIN_ROUND);
            // Below the level of some stretch it is beside: how far the water is in the air over it
            // (the channel is open upwards; without it, above the river read short, and rays crept
            // over it).
            lid = min(lid, max(up / self.level_k, across - (self.half_width + 1.0)));
        }
        let near: &[(f32, f32)] = if stretches <= 64 { &near_stack[..stretches] } else { &near_heap };
        for &(across, l) in near {
            level = min(level, l + self.level_slope * (across - nearest_across));
        }
        // Sand up to a little above the water, near it: its top falls with the water's level, so
        // without a step where stretches meet.
        let sand_top = max((p.y - level - SAND_HIGH) / self.water_k, nearest_across - (self.half_width + SAND_WIDE));
        // Its water as its own shape (`Answer::with_water`): below its level, a metre into its banks
        // past its edge (`lid`), and on down into its bed as far as its sand goes (no farther: what
        // is under the sand is the ground's, and an element's answers are added to it, not cut by
        // it). Into its banks and bed, so a voxel's corner there finds how far the water's top is,
        // not the bank's face beside it.
        let water = max(max((p.y - level) / self.water_k, lid), open - SAND_DEEP);
        (open, water, sand_top)
    }
}

/// Sand coating what a channel opens (`open`), a little proud of it and deep into the ground, no
/// higher than `top` lets it: its edges rounded (a sharp edge's distance, the larger of its
/// faces', reads short beside it and stops rays where nothing is).
fn sand_about(open: f32, top: f32) -> f32 {
    smooth_max(smooth_max(-(open + SAND_PROUD), open - SAND_DEEP, SAND_ROUND), top, SAND_ROUND)
}

/// The steepest a course's stretch falls, a metre across the ground.
pub fn steepest_stretch(course: &[Point]) -> f32 {
    let mut steep: f32 = 0.0;
    for w in course.windows(2) {
        let run = (w[1] - w[0]).flat_length();
        if run > 1e-4 {
            steep = max(steep, (w[0].y - w[1].y) / run);
        }
    }
    steep
}

/// How much higher a channel's water is taken from a stretch for each metre it is farther than the
/// nearest: one and a half times how steeply the course falls between any two of its points across
/// the ground (four to a stretch), and at least three times its steepest stretch.
pub fn level_slope(course: &[Point], steepest: f32) -> f32 {
    if course.is_empty() {
        return 3.0 * steepest;
    }
    let mut along = Vec::with_capacity(course.len() * 4);
    for w in course.windows(2) {
        for k in 0..4 {
            let t = k as f32 / 4.0;
            along.push(w[0] + (w[1] - w[0]) * t);
        }
    }
    along.push(course[course.len() - 1]);
    let mut fall = 2.0 * steepest;
    for (i, a) in along.iter().enumerate() {
        for b in &along[i + 1..] {
            let run = (*b - *a).flat_length();
            if run > 0.25 {
                fall = max(fall, abs(a.y - b.y) / run);
            }
        }
    }
    1.5 * fall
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
pub fn smooth_max(a: f32, b: f32, k: f32) -> f32 {
    -smooth_union(-a, -b, k)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_slices_do_not_panic() {
        assert!(walk(&[], 0, 0.5, true).is_empty());
        assert_eq!(deck_reach(&[], &[], 4.0, 2.0, 2.0), DECK_PAST);
        assert_eq!(steepest_stretch(&[]), 0.0);
        assert_eq!(level_slope(&[], 0.2), 0.6);
        let empty = Channel::with_slopes(4.0, 1.0, 2.0, Vec::new(), 0.0, 0.0);
        let (open, water, sand) = empty.nearest(point(0.0, 0.0, 0.0));
        assert!(open.is_finite() && water.is_finite() && sand.is_finite());
        assert!(open > 1e6);
    }

    #[test]
    fn channel_handles_over_64_stretches_without_truncating() {
        // 80 stretches (> 64 stack buffer): the tail stretches past index 64 must still be sampled!
        let course: Vec<Point> = (0..=80).map(|i| point(i as f32 * 2.0, 10.0 - i as f32 * 0.05, 0.0)).collect();
        let ch = Channel::along(4.0, 1.5, 2.0, course);
        // Point right in the water at stretch #75 (x = 150, y = 10 - 75*0.05 - 0.5 = 5.75).
        let (open, water, _sand) = ch.nearest(point(150.0, 5.75, 0.0));
        assert!(open < 0.0, "stretch 75 must be carved open, got {open}");
        assert!(water < 0.0, "stretch 75 must contain water below its level, got {water}");
    }

    #[test]
    fn land_from_raw_and_queries_work_for_ways_bridges_and_lakes() {
        use crate::bindings::plateau::region::types as raw;

        let across = 8u32;
        let spacing = 16.0f32;
        let mut heights = vec![5.0f32; (across * across) as usize];
        // A shallow basin at cell (2, 2) for a lake at level 4.5.
        heights[2 * across as usize + 2] = 2.0;
        let land = Land::from_raw(raw::Land {
            west: -16.0,
            north: -16.0,
            spacing,
            across,
            heights,
            sea: 0.0,
            courses: vec![raw::Course {
                kind: crate::CourseKind::River,
                width: 4.0,
                depth: 1.5,
                bank: 2.0,
                level_slope: 0.2,
                steepest: 0.05,
                points: vec![
                    raw::CoursePoint { x: 32.0, z: 0.0, level: 3.5 },
                    raw::CoursePoint { x: 32.0, z: 64.0, level: 3.0 },
                ],
            }],
            lakes: vec![raw::Lake { level: 4.5, cells: vec![2 * across + 2] }],
            ways: vec![raw::Way {
                kind: WayKind::Road,
                width: 4.0,
                points: vec![raw::WayPoint { x: 0.0, y: 5.0, z: 32.0 }, raw::WayPoint { x: 64.0, y: 5.0, z: 32.0 }],
            }],
        });
        assert!((land.height(48.0, 48.0) - 5.0).abs() < 1e-4);
        assert!(land.lake_at(16.0, 16.0).is_some());
        let w = land.ways_at(16.0, 32.0, 5.0);
        assert_eq!(w.on, Some(WayKind::Road));
        assert!(!land.bridges.is_empty(), "road crossing river should detect a bridge");
        assert!(land.bridges_at(point(32.0, 4.9, 32.0)) < 0.0);
        assert!(land.bridges_at(point(32.0, 20.0, 32.0)) > 5.0);
    }
}
