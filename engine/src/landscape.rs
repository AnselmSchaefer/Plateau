//! The landscape (WORLD_PLAN.md, phase T): relief at large scale (a plain about the middle,
//! mountains to the north, a coast to the south, valleys worn into them), the courses of its
//! rivers, its lakes, and its paths and roads, made once for a whole world from a seed, saved as
//! data and named by its hash.
//!
//! **Lakes**: every hollow of its smooth surface at least `LAKE_DEPTH` deep holds a lake,
//! `LAKE_FREEBOARD` below where it spills. Its region is the hollow and `LAKE_RING` control points
//! about it; where the region's edge stands lower than the lake (down the valley it spills into),
//! the ground there is raised into a low dam, so the lake is held by ground all round and a tile
//! can bound its water by the region alone. A river through a lake runs at the lake's level, and on
//! from it no lower than the ground lets it (without lakes, a river through a hollow kept the
//! hollow's floor's level, and ran under the rim beyond it); a lake a river comes into from lower
//! (out of a shallow hollow upstream that is no lake) is lowered to the river's level.
//!
//! **Ways**: roads from the garden to the coast, up toward the mountains and out to the edges, and
//! paths to the lakes nearest it, each routed over the control points by least cost (a step
//! dearer the steeper, none steeper than its kind allows; a river dear to cross and its bank to
//! walk; the cost wandering a little with noise; going along a way cheap, so later ways join
//! earlier ones), then smoothed, a road's level eased and cut into the ground no more than
//! `ROAD_CUT` and its climb kept under `ROAD_CLIMB`; a path lies on the ground. The ground is
//! brought to a way flat across its width and back to its own over its shoulder (`ways_surface`,
//! as the SDK's `Land::ways_at`), soil on a path, stone on a road.
//!
//! **Bridges**: where a road crosses a river it is raised to `DECK_RISE` over the water (ramped up
//! at its climb) and stands on a stone deck across the river's channel (`Bridge`, `bridges`): every
//! road's crossing at least `DECK_LEAST` over the water is one, found from the road's and the
//! river's lines alone, so the SDK (`Land::bridges`) finds the same ones from what a tile is
//! given. Under it the ground is left its own (the river's banks, not the road's embankment), and
//! brought back to the road over `ABUTMENT` at each end.
//!
//! Tiles add detail on it: each area in a world that has one is given its part of it
//! (`Landscape::window`, the host's `landscape` import): the control points of a smooth
//! surface about its square, the rivers that pass near, its lakes and its ways. Two tiles side by
//! side meet because both are built on the same landscape, not because either was told the other's
//! borders. Far off, past what tiles are drawn for, the engine draws the landscape itself
//! (`Landscape::height`), with the same arithmetic as the SDK's `Land::height`.
//!
//! Made with the engine's own arithmetic only (`+ - * /`, `sqrt`, `floor`, comparisons; orders
//! settled by index where heights tie), so a seed makes the same landscape, to the bit, on every
//! machine.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use crate::math::Exact;

use crate::{Result, WIDTH};
use wasmtime::format_err;

/// How far apart its control points are, in metres: eight to a tile.
pub const SPACING: f32 = 8.0;
/// How far a tile's window of control points reaches past its square on each side, in metres:
/// the surface is read to `WINDOW_MARGIN - SPACING` past it (a B-spline needs a point either side).
pub const WINDOW_MARGIN: f32 = 32.0;
/// How many control points along each side of a tile's window.
pub const WINDOW_ACROSS: usize = ((WIDTH + 2.0 * WINDOW_MARGIN) / SPACING) as usize + 1;
/// The most stretches of one course a tile is given.
pub const MOST_STRETCHES: usize = 64;
/// How much drained ground makes a river, in square metres.
const RIVER_AREA: f32 = 150_000.0;
/// How far below the lowest ground about it a river's water stands: what the tile's own swell and
/// roughness may dip, and a little more (`areas/ground`).
const RIVER_FREEBOARD: f32 = 0.9;
/// How far out from its water the ground a river's level must stand below is looked for.
const RIVER_SHORE: f32 = 2.0;
/// The most a course's points may stray from where the water ran, in metres, once thinned.
const COURSE_TOLERANCE: f32 = 1.2;
/// The longest a course's stretch may be, in metres.
const LONGEST_STRETCH: f32 = 40.0;
/// How high above the sea the shore is sand, how steep the ground is bare stone, and from how high
/// it is moss, then stone (`plateau_sdk::land`'s, the same).
const BEACH: f32 = 1.2;
/// How high above a lake its shore is sand (`plateau_sdk::land`'s, the same).
const LAKE_BEACH: f32 = 0.5;
const ROCK_SLOPE: f32 = 0.9;
const MOSS_ABOVE: f32 = 260.0;
const STONE_ABOVE: f32 = 380.0;
/// How deep a hollow of the smooth surface must be to hold a lake, in metres.
const LAKE_DEPTH: f32 = 1.5;
/// How far below where its hollow spills a lake stands: what a tile's swell may lift or lower its
/// ground by (`areas/ground`: at most 0.575 m), and a little more, so its water never comes over
/// the hollow's rim.
const LAKE_FREEBOARD: f32 = 0.7;
/// How many control points about its hollow a lake's region reaches.
const LAKE_RING: usize = 2;
/// How far above a lake its region's edge is raised where it is lower (a dam).
const DAM_ABOVE: f32 = 1.0;
/// How much of a lake's region a place must be in for its water to be there (`lake_at`'s
/// `within`, read across each cell between its corners): the water ends between the region's
/// outermost points and the dam on them (`plateau_sdk::land::LAKE_EDGE`, the same).
pub const LAKE_EDGE: f32 = 0.9;
/// What the file begins with (version 3: its ways).
const MAGIC: &[u8] = b"plateau-landscape 5\n";
/// How wide a path and a road are, and how far out from their edges the ground about them is
/// brought back to its own (`plateau_sdk::land`'s, the same).
pub const PATH_WIDTH: f32 = 1.6;
pub const ROAD_WIDTH: f32 = 4.0;
pub const PATH_SHOULDER: f32 = 2.0;
pub const ROAD_SHOULDER: f32 = 3.0;
/// How far a road's level may stand above or below the landscape's height under it: it is
/// smoothed along its length, cut into rises and built up over dips by at most this (more only
/// where it is held to `ROAD_CLIMB`, at a switchback).
const ROAD_CUT: f32 = 0.8;
/// The steepest a road's surface climbs, its rise a metre: held to it along its length after it
/// is smoothed (its route's steps are no steeper than `ROAD_STEEPEST` between control points, but
/// a turn smoothed may cross steeper ground between them).
const ROAD_CLIMB: f32 = 0.25;
/// How steep a way may climb (its rise a metre) at most, and how steep it rather would not: each
/// step's cost grows with the square of its rise over this.
const ROAD_STEEPEST: f32 = 0.22;
const ROAD_GRADE: f32 = 0.08;
const PATH_STEEPEST: f32 = 0.5;
const PATH_GRADE: f32 = 0.2;
/// What a way pays, in metres walked, for each control point of a river it crosses, and for
/// each beside one (so ways keep off rivers' banks and cross them square).
const ROAD_RIVER: f32 = 400.0;
const PATH_RIVER: f32 = 80.0;
const BESIDE_RIVER: f32 = 6.0;
/// What a step along a way already made costs, of what it would: new ways join the old.
const ALONG_A_WAY: f32 = 0.3;
/// How much more a step may cost where the land is less easy to cross, from place to place (slow
/// noise about `WANDER_WIDTH` across): ways bend about it, as they do, not ruled straight over a
/// plain.
const WANDER: f32 = 1.2;
const WANDER_WIDTH: f32 = 260.0;
/// How far above the garden the road to the mountains goes.
const ROAD_UP: f32 = 120.0;
/// How far a path goes to a lake (from the garden, its middle), and to how many lakes.
const PATH_REACH: f32 = 3000.0;
const PATH_LAKES: usize = 6;
/// How far apart a way's points are before thinning, and how far a thinned way may stray from
/// them: across, and up or down (its level), and its longest stretch.
const WAY_STEP: f32 = 4.0;
const WAY_TOLERANCE: f32 = 0.4;
const WAY_LEVEL_TOLERANCE: f32 = 0.1;
const WAY_LONGEST: f32 = 16.0;
/// How far up or down the ground a point of a way may be moved as it is smoothed.
const WAY_SMOOTH_RISE: f32 = 0.3;

/// How high a road's surface is raised over a river's water where it crosses it (its deck's top).
const DECK_RISE: f32 = 2.4;
/// How thick a bridge's deck is, and how high over the water a road must stand where it crosses a
/// river to cross it on one (else it fords: lower, its deck would stand in the water).
pub const DECK_DEPTH: f32 = 0.6;
pub const DECK_LEAST: f32 = 1.2;
/// How far along a road, each way from where it crosses a river, its deck may reach; how far apart
/// it is looked along for where the river's channel comes near it; how near is near (past the
/// channel as wide as it opens at the road's height, and the road's half width); and how much
/// farther than the last place near the deck reaches.
pub const DECK_SEARCH: f32 = 30.0;
pub const DECK_STEP: f32 = 1.0;
pub const DECK_CLEAR: f32 = 0.5;
pub const DECK_PAST: f32 = 1.0;
/// Over how far, at each end of a bridge, the ground is brought back from its own to the road's.
pub const ABUTMENT: f32 = 3.0;
/// The low walls along a bridge's sides: how thick, and how high over its deck.
pub const PARAPET_THICK: f32 = 0.3;
pub const PARAPET_HIGH: f32 = 0.6;

/// What a landscape is made from: a seed, how many tiles it reaches from the middle tile's corner
/// each way (`reach` 8 is a kilometre across; 64 is eight), and its shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub seed: u64,
    pub reach: i32,
    pub shape: Shape,
}

/// The large shape a landscape is made in (`plateau landscape --shape`), kept in its file and so
/// in its hash.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// Mountains to the north, the coast to the south, the land running on to the landscape's edges.
    #[default]
    Mainland,
    /// Land rising out of the sea on every side (WORLD_PLAN.md, Z): a plain about the middle, a peak
    /// off it, rivers running out to every shore, and the sea all round, out past the edges.
    Island,
}

impl Shape {
    pub fn name(self) -> &'static str {
        match self {
            Shape::Mainland => "mainland",
            Shape::Island => "island",
        }
    }

    pub fn from_name(name: &str) -> Option<Shape> {
        match name {
            "mainland" => Some(Shape::Mainland),
            "island" => Some(Shape::Island),
            _ => None,
        }
    }
}

/// What kind of line a course is (`course-kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CourseKind {
    River,
}

/// A line the landscape draws across many tiles: a river. Its points in world metres, in order
/// downstream: `[x, z, level]`, each level no higher than the one before.
#[derive(Clone, Debug, PartialEq)]
pub struct Course {
    pub kind: CourseKind,
    pub width: f32,
    pub depth: f32,
    pub bank: f32,
    /// One level along it, the same in every tile (`plateau_sdk::land::level_slope`), and its
    /// steepest stretch's fall a metre.
    pub level_slope: f32,
    pub steepest: f32,
    pub points: Vec<[f32; 3]>,
}

/// What kind of way a way is (`way-kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum WayKind {
    /// Worn earth, a person's width and a little more, following the ground.
    Path,
    /// Stone, a cart's width, smoothed along its length: cut into rises, built up over dips.
    Road,
}

impl WayKind {
    pub fn width(self) -> f32 {
        match self {
            WayKind::Path => PATH_WIDTH,
            WayKind::Road => ROAD_WIDTH,
        }
    }

    pub fn shoulder(self) -> f32 {
        match self {
            WayKind::Path => PATH_SHOULDER,
            WayKind::Road => ROAD_SHOULDER,
        }
    }

    /// What its surface is.
    pub fn material(self) -> crate::Material {
        match self {
            WayKind::Path => crate::Material::Soil,
            WayKind::Road => crate::Material::Stone,
        }
    }
}

/// A way the landscape draws across many tiles: a path or a road (WORLD_PLAN.md, phase T). Its
/// points in world metres, `[x, z, y]`: where its middle runs, and its surface's height there.
/// Flat across its width; the ground about it brought to it over its shoulder
/// (`ways_surface`).
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub kind: WayKind,
    pub width: f32,
    pub points: Vec<[f32; 3]>,
}

/// A bridge: where a road (`way`, its index) crosses a river at least `DECK_LEAST` over its water.
/// Its deck lies under the road wherever the nearest place of the road's middle is within `reach`
/// of `centre` (world `[x, z]`): `reach[0]` behind it (against `ahead`, the road's direction where
/// it crosses), `reach[1]` ahead. Its top is the road's surface; `level` is the road's surface where
/// it crosses, `water` the river's.
#[derive(Clone, Debug, PartialEq)]
pub struct Bridge {
    pub way: usize,
    pub centre: [f32; 2],
    pub ahead: [f32; 2],
    pub reach: [f32; 2],
    pub level: f32,
    pub water: f32,
}

impl Bridge {
    /// How far its deck reaches at the most, either way.
    pub fn span(&self) -> f32 {
        self.reach[0].most(self.reach[1])
    }

    /// How far it reaches on the side of `at` (world `[x, z]`, the road's middle there), and how far
    /// `at` is from where it crosses.
    pub fn reach_at(&self, at: [f32; 2]) -> (f32, f32) {
        let (dx, dz) = (at[0] - self.centre[0], at[1] - self.centre[1]);
        let side = if dx * self.ahead[0] + dz * self.ahead[1] >= 0.0 { 1 } else { 0 };
        (self.reach[side], flat_dist(at, self.centre))
    }
}

/// The places along the line `points` (`[x, z, y]`) every `DECK_STEP` from `t` of its stretch `k`,
/// ahead (or behind), as far as `DECK_SEARCH` along it or its end: each `[x, z, y]`. The SDK's
/// `land::walk`, the same arithmetic.
pub fn walk(points: &[[f32; 3]], k: usize, t: f32, ahead: bool) -> Vec<[f32; 3]> {
    let lerp = |a: [f32; 3], b: [f32; 3], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
    let mut out = vec![lerp(points[k], points[k + 1], t)];
    let mut at = out[0];
    // The next point it walks to, and how far is left to walk before the next place.
    let mut next = if ahead { k + 1 } else { k };
    let mut left = DECK_STEP;
    let mut walked = 0.0;
    while walked < DECK_SEARCH {
        let to = points[next];
        let d = flat_dist([at[0], at[1]], [to[0], to[1]]);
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

/// How far from where a road crosses a river (`places`, the road walked one way from there,
/// `walk`) its deck must reach: past the last place within `DECK_CLEAR` and the road's `half` width
/// of the river's channel (`course`, as wide as it opens at the road's height there, its banks cut
/// back at `BANK_SLOPE` no higher than its bank), and `DECK_PAST` more; at each place the road's
/// height `level`, if given (the deck's, while the road is laid), else its own. The SDK's
/// arithmetic.
pub fn deck_reach(places: &[[f32; 3]], course: &[[f32; 3]], width: f32, bank: f32, half: f32, level: Option<f32>) -> f32 {
    let c = [places[0][0], places[0][1]];
    let (hw, bank) = (width.clamp(0.3, 64.0) * 0.5, bank.clamp(1.0, 24.0));
    let mut reach: f32 = 0.0;
    for p in places {
        let (d, at) = way_nearest(course, p[0], p[1]);
        let rise = (level.unwrap_or(p[2]) - at[2]).clamp(0.0, bank);
        if d < hw + BANK_SLOPE * rise + half + DECK_CLEAR {
            reach = reach.most(flat_dist([p[0], p[1]], c));
        }
    }
    reach + DECK_PAST
}
/// Where the stretch `a`..`b` crosses the stretch `p`..`q` (both `[x, z, _]`, across the ground):
/// how far along each (`t` of the first, a half-open stretch; `u` of the second, closed), and the
/// sine of the angle between them. The SDK's `land::meet`, the same arithmetic.
pub fn meet(a: [f32; 3], b: [f32; 3], p: [f32; 3], q: [f32; 3]) -> Option<(f32, f32, f32)> {
    let (rx, rz) = (b[0] - a[0], b[1] - a[1]);
    let (sx, sz) = (q[0] - p[0], q[1] - p[1]);
    let (rl, sl) = ((rx * rx + rz * rz).sqrt(), (sx * sx + sz * sz).sqrt());
    let denom = rx * sz - rz * sx;
    if rl < 1e-4 || sl < 1e-4 || denom.abs() < 1e-6 * rl * sl {
        return None;
    }
    let (px, pz) = (p[0] - a[0], p[1] - a[1]);
    let t = (px * sz - pz * sx) / denom;
    let u = (px * rz - pz * rx) / denom;
    ((0.0..1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u, denom.abs() / (rl * sl)))
}

/// The bridges of `ways` over `courses`: every crossing of a road's stretch and a river's that
/// stands at least `DECK_LEAST` over its water, in order of the roads, their stretches, the
/// courses and theirs. The SDK's `Land::bridges` finds the same from a tile's window.
pub fn bridges(ways: &[Way], courses: &[Course]) -> Vec<Bridge> {
    let mut out = Vec::new();
    for (wi, w) in ways.iter().enumerate() {
        if w.kind != WayKind::Road {
            continue;
        }
        for (k, s) in w.points.windows(2).enumerate() {
            for c in courses {
                for r in c.points.windows(2) {
                    let Some((t, u, _)) = meet(s[0], s[1], r[0], r[1]) else { continue };
                    let level = s[0][2] + (s[1][2] - s[0][2]) * t;
                    let water = r[0][2] + (r[1][2] - r[0][2]) * u;
                    if level - water < DECK_LEAST {
                        continue;
                    }
                    let centre = [s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t];
                    let len = flat_dist([s[0][0], s[0][1]], [s[1][0], s[1][1]]);
                    let ahead = [(s[1][0] - s[0][0]) / len, (s[1][1] - s[0][1]) / len];
                    let reach = [false, true].map(|a| deck_reach(&walk(&w.points, k, t, a), &c.points, c.width, c.bank, w.width * 0.5, None));
                    out.push(Bridge { way: wi, centre, ahead, reach, level, water });
                }
            }
        }
    }
    out
}

/// How much of a way's pull on the ground is left at its middle's nearest place `at`, for the
/// bridges of way `way`: none within a bridge's span short of its last `ABUTMENT`, all past it
/// (a smoothstep between). The SDK's arithmetic.
pub fn under_bridges(bridges: &[Bridge], way: usize, at: [f32; 2]) -> f32 {
    let mut g: f32 = 1.0;
    for b in bridges {
        if b.way != way {
            continue;
        }
        let (reach, d) = b.reach_at(at);
        let t = ((d - (reach - ABUTMENT)) / ABUTMENT).clamp(0.0, 1.0);
        g = g.least(t * t * (3.0 - 2.0 * t));
    }
    g
}

/// How far apart two places are across the ground (`[x, z]`).
pub fn flat_dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    ((a[0] - b[0]) * (a[0] - b[0]) + (a[1] - b[1]) * (a[1] - b[1])).sqrt()
}

/// A lake: its water's level, and the control points of its region (indices into the grid it is
/// in, row by row: the landscape's, or a tile's window), in order.
#[derive(Clone, Debug, PartialEq)]
pub struct Lake {
    pub level: f32,
    pub cells: Vec<u32>,
}

/// What a tile is given of the landscape (the WIT's `land`), in its own metres.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub west: f32,
    pub north: f32,
    pub spacing: f32,
    pub across: u32,
    pub heights: Vec<f32>,
    pub sea: f32,
    pub courses: Vec<Course>,
    /// The lakes whose regions reach into the window, each with the window's points it holds.
    pub lakes: Vec<Lake>,
    /// The stretches of the ways near the window's square.
    pub ways: Vec<Way>,
}

/// A landscape, made (`Landscape::make`) or read (`Landscape::decode`).
#[derive(Clone, Debug, PartialEq)]
pub struct Landscape {
    pub spec: Spec,
    pub sea: f32,
    /// Control points along each side, and where the first is (world metres, both axes).
    across: usize,
    first: f32,
    heights: Vec<f32>,
    pub courses: Vec<Course>,
    pub lakes: Vec<Lake>,
    /// Which lake's region each control point is in: its index and one, or nought.
    lake_of: Vec<u32>,
    pub ways: Vec<Way>,
    /// Where its roads cross its rivers on bridges (`bridges`): found from the ways and courses,
    /// not kept in its file.
    pub bridges: Vec<Bridge>,
}

impl Landscape {
    /// The control points' heights, row by row from north to south.
    pub fn heights(&self) -> &[f32] {
        &self.heights
    }

    pub fn across(&self) -> usize {
        self.across
    }

    /// Where its first control point is (world metres, along x and along z).
    pub fn first(&self) -> f32 {
        self.first
    }

    /// The square it reaches, in world metres: from `lo` to `hi` along both axes.
    pub fn extent(&self) -> (f32, f32) {
        let r = self.spec.reach as f32 * WIDTH;
        (-r, r)
    }

    /// Whether the tile at `at` lies within it.
    pub fn holds_tile(&self, at: [i32; 2]) -> bool {
        let r = self.spec.reach;
        (-r..r).contains(&at[0]) && (-r..r).contains(&at[1])
    }

    fn at(&self, i: usize, j: usize) -> f32 {
        self.heights[j * self.across + i]
    }

    /// The height of its smooth surface at world `(x, z)` (held to its edge beyond it): the same
    /// arithmetic as `plateau_sdk::Land::height`.
    pub fn height(&self, x: f32, z: f32) -> f32 {
        let (i, tx, j, tz) = cell(x, z, self.first, self.first, SPACING, self.across);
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

    /// How steep its surface is at world `(x, z)`: its rise a metre, the steepest way.
    pub fn slope(&self, x: f32, z: f32) -> f32 {
        let (i, tx, j, tz) = cell(x, z, self.first, self.first, SPACING, self.across);
        let (wx, dx) = (spline_weights(tx), spline_slopes(tx));
        let (wz, dz) = (spline_weights(tz), spline_slopes(tz));
        let (mut gx, mut gz) = (0.0, 0.0);
        for b in 0..4 {
            let row = j + b - 1;
            let c = [self.at(i - 1, row), self.at(i, row), self.at(i + 1, row), self.at(i + 2, row)];
            gx += wz[b] * (dx[0] * c[0] + dx[1] * c[1] + dx[2] * c[2] + dx[3] * c[3]);
            gz += dz[b] * (wx[0] * c[0] + wx[1] * c[1] + wx[2] * c[2] + wx[3] * c[3]);
        }
        let (gx, gz) = (gx / SPACING, gz / SPACING);
        (gx * gx + gz * gz).sqrt()
    }

    /// The lake whose region world `(x, z)` is most within, if any: its index, its level, and how
    /// much within (`within`, from nought to one: its share of the corners of the cell about the
    /// place, each weighed as near as it is). Its water is where `within` is over `LAKE_EDGE`.
    pub fn lake_at(&self, x: f32, z: f32) -> Option<(usize, f32, f32)> {
        lake_in_cell(x, z, self.first, self.first, SPACING, self.across, &|k| self.lake_of[k], &|l| self.lakes[l].level)
    }

    /// What the ground is coated with at world `(x, z)`, as a tile covers it
    /// (`plateau_sdk::Land::cover`): sand on the sea's shore and a lake's, bare stone where steep,
    /// high up moss, then stone; else grass. Under the sea or a lake, water.
    pub fn cover(&self, x: f32, z: f32) -> crate::Material {
        use crate::Material;
        let height = self.height(x, z);
        let above = height - self.sea;
        if above < 0.0 {
            return Material::Water;
        }
        let lake = self.lake_at(x, z).filter(|l| l.2 >= 0.5);
        if let Some((_, level, within)) = lake
            && height < level
            && within > LAKE_EDGE
        {
            return Material::Water;
        }
        let slope = self.slope(x, z);
        if above < BEACH || lake.is_some_and(|l| height < l.1 + LAKE_BEACH) {
            Material::Sand
        } else if slope > ROCK_SLOPE || above > STONE_ABOVE {
            Material::Stone
        } else if above > MOSS_ABOVE {
            Material::Moss
        } else {
            Material::Grass
        }
    }

    /// The ground's height at world `(x, z)` with its ways: the landscape's height, brought to each
    /// way's level across it and over its shoulder (`ways_surface`). What a tile's ground is held
    /// to at its edges.
    /// On a bridge's deck, its top: the road's surface.
    pub fn ground(&self, x: f32, z: f32) -> f32 {
        match self.deck(x, z) {
            Some(top) => top,
            None => ways_surface(&self.ways, &self.bridges, x, z, self.height(x, z)).0,
        }
    }

    /// The top of the bridge's deck world `(x, z)` is on, between its parapets: the road's surface
    /// there. (The SDK's `Land::bridges_at` is the deck and its parapets as a solid.)
    pub fn deck(&self, x: f32, z: f32) -> Option<f32> {
        for b in &self.bridges {
            let w = &self.ways[b.way];
            let half = w.width * 0.5;
            if flat_dist([x, z], b.centre) > b.span() + half {
                continue;
            }
            let (across, at) = way_nearest(&w.points, x, z);
            let (reach, d) = b.reach_at([at[0], at[1]]);
            if across <= half - PARAPET_THICK && d <= reach {
                return Some(at[2]);
            }
        }
        None
    }

    /// What the ground is coated with at world `(x, z)` with its ways (`plateau_sdk::Land::cover`):
    /// on a way, the way's surface (worn earth on a path, stone on a road); else as `cover`.
    pub fn ground_cover(&self, x: f32, z: f32) -> crate::Material {
        let bare = self.cover(x, z);
        if bare == crate::Material::Water {
            return bare;
        }
        match ways_surface(&self.ways, &self.bridges, x, z, 0.0).1 {
            Some(kind) => kind.material(),
            None => bare,
        }
    }

    /// The way whose middle world `(x, z)` is on (within a quarter of its width of its middle; a
    /// road's over a path's), and its surface's height there.
    pub fn way_middle(&self, x: f32, z: f32) -> Option<(WayKind, f32)> {
        let mut best: Option<(WayKind, f32)> = None;
        for w in &self.ways {
            let (across, at) = way_nearest(&w.points, x, z);
            if across <= w.width * 0.25 && best.is_none_or(|b| w.kind > b.0) {
                best = Some((w.kind, at[2]));
            }
        }
        best
    }

    /// What the tile at `at` is given (the host's `landscape`): the control points about its
    /// square, `WINDOW_MARGIN` past it each way (those past the landscape's edge as its edge), and
    /// the stretches of each course near it, all in the tile's own metres.
    pub fn window(&self, at: [i32; 2]) -> Window {
        let (ox, oz) = (at[0] as f32 * WIDTH, at[1] as f32 * WIDTH);
        // The control point at the window's corner: an exact index, as the tile's corner and the
        // margin are whole multiples of the spacing.
        let step = |o: f32| ((o - WINDOW_MARGIN - self.first) / SPACING).round() as i64;
        let (si, sj) = (step(ox), step(oz));
        let last = self.across as i64 - 1;
        let mut heights = Vec::with_capacity(WINDOW_ACROSS * WINDOW_ACROSS);
        for b in 0..WINDOW_ACROSS as i64 {
            let j = (sj + b).clamp(0, last) as usize;
            for a in 0..WINDOW_ACROSS as i64 {
                let i = (si + a).clamp(0, last) as usize;
                heights.push(self.at(i, j));
            }
        }
        // The window's control points continue the landscape's, so its first is where the
        // landscape's would be: not clamped (a window past the edge repeats the edge's heights).
        let west = self.first + si as f32 * SPACING - ox;
        let north = self.first + sj as f32 * SPACING - oz;
        let near = WINDOW_MARGIN + 8.0;
        let (lo, hi) = ([ox - near, oz - near], [ox + WIDTH + near, oz + WIDTH + near]);
        let mut courses = Vec::new();
        for c in &self.courses {
            if let Some(range) = stretches_near(c, lo, hi) {
                let points = c.points[range].iter().map(|p| [p[0] - ox, p[1] - oz, p[2]]).collect();
                courses.push(Course { points, ..c.clone() });
            }
        }
        // Each lake whose region reaches into the window, with the window's points it holds.
        let mut lakes: Vec<(u32, Lake)> = Vec::new();
        for b in 0..WINDOW_ACROSS as i64 {
            for a in 0..WINDOW_ACROSS as i64 {
                let (i, j) = (si + a, sj + b);
                if i < 0 || j < 0 || i > last || j > last {
                    continue;
                }
                let owner = self.lake_of[j as usize * self.across + i as usize];
                if owner == 0 {
                    continue;
                }
                let cell = (b * WINDOW_ACROSS as i64 + a) as u32;
                match lakes.iter_mut().find(|(o, _)| *o == owner) {
                    Some((_, l)) => l.cells.push(cell),
                    None => lakes.push((owner, Lake { level: self.lakes[owner as usize - 1].level, cells: vec![cell] })),
                }
            }
        }
        lakes.sort_by_key(|(o, _)| *o);
        let lakes = lakes.into_iter().map(|(_, l)| l).collect();
        let mut ways = Vec::new();
        for w in &self.ways {
            if let Some(range) = points_near(&w.points, w.width * 0.5 + w.kind.shoulder() + 4.0, lo, hi) {
                let points = w.points[range].iter().map(|p| [p[0] - ox, p[1] - oz, p[2]]).collect();
                ways.push(Way { points, ..w.clone() });
            }
        }
        Window { west, north, spacing: SPACING, across: WINDOW_ACROSS as u32, heights, sea: self.sea, courses, lakes, ways }
    }

    /// The landscape as bytes: what its file holds and its hash is of.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        out.extend(self.spec.seed.to_le_bytes());
        out.extend(self.spec.reach.to_le_bytes());
        out.push(match self.spec.shape {
            Shape::Mainland => 0,
            Shape::Island => 1,
        });
        out.extend(self.sea.to_le_bytes());
        out.extend((self.across as u32).to_le_bytes());
        out.extend(self.first.to_le_bytes());
        for h in &self.heights {
            out.extend(h.to_le_bytes());
        }
        out.extend((self.courses.len() as u32).to_le_bytes());
        for c in &self.courses {
            out.push(match c.kind {
                CourseKind::River => 0,
            });
            for v in [c.width, c.depth, c.bank, c.level_slope, c.steepest] {
                out.extend(v.to_le_bytes());
            }
            out.extend((c.points.len() as u32).to_le_bytes());
            for p in &c.points {
                for v in p {
                    out.extend(v.to_le_bytes());
                }
            }
        }
        out.extend((self.lakes.len() as u32).to_le_bytes());
        for l in &self.lakes {
            out.extend(l.level.to_le_bytes());
            out.extend((l.cells.len() as u32).to_le_bytes());
            for c in &l.cells {
                out.extend(c.to_le_bytes());
            }
        }
        out.extend((self.ways.len() as u32).to_le_bytes());
        for w in &self.ways {
            out.push(match w.kind {
                WayKind::Path => 0,
                WayKind::Road => 1,
            });
            out.extend(w.width.to_le_bytes());
            out.extend((w.points.len() as u32).to_le_bytes());
            for p in &w.points {
                for v in p {
                    out.extend(v.to_le_bytes());
                }
            }
        }
        out
    }

    /// Its bytes' hash (SHA-256, hex): what a save names it by.
    pub fn hash(&self) -> String {
        crate::modules::sha256_hex(&self.encode())
    }

    /// Read from its bytes (`encode`).
    pub fn decode(bytes: &[u8]) -> Result<Landscape> {
        let mut r = Reader { bytes, at: 0 };
        if r.take(MAGIC.len())? != MAGIC {
            return Err(format_err!("not a landscape of this engine (it does not begin `plateau-landscape 5`: one made before its shape is made again from its seed)"));
        }
        let seed = u64::from_le_bytes(r.take(8)?.try_into().unwrap());
        let reach = r.u32()? as i32;
        if !(1..=1024).contains(&reach) {
            return Err(format_err!("a landscape of reach {reach}"));
        }
        let shape = match r.take(1)?[0] {
            0 => Shape::Mainland,
            1 => Shape::Island,
            other => return Err(format_err!("a landscape of shape {other}")),
        };
        let sea = r.finite()?;
        let across = r.u32()? as usize;
        let first = r.finite()?;
        if !(4..=1 << 13).contains(&across) {
            return Err(format_err!("a landscape {across} control points across"));
        }
        let mut heights = Vec::with_capacity(across * across);
        for _ in 0..across * across {
            heights.push(r.finite()?);
        }
        let n = r.u32()? as usize;
        if n > 1 << 16 {
            return Err(format_err!("a landscape with {n} courses"));
        }
        let mut courses = Vec::with_capacity(n);
        for _ in 0..n {
            let kind = match r.take(1)?[0] {
                0 => CourseKind::River,
                k => return Err(format_err!("a course of kind {k}")),
            };
            let [width, depth, bank, level_slope, steepest] = [r.finite()?, r.finite()?, r.finite()?, r.finite()?, r.finite()?];
            if width <= 0.0 || depth <= 0.0 || bank < 0.0 {
                return Err(format_err!("a course with width {width}, depth {depth}, bank {bank}"));
            }
            let m = r.u32()? as usize;
            if !(2..=1 << 16).contains(&m) {
                return Err(format_err!("a course of {m} points"));
            }
            let mut points = Vec::with_capacity(m);
            for _ in 0..m {
                points.push([r.finite()?, r.finite()?, r.finite()?]);
            }
            courses.push(Course { kind, width, depth, bank, level_slope, steepest, points });
        }
        let n = r.u32()? as usize;
        if n > 1 << 16 {
            return Err(format_err!("a landscape with {n} lakes"));
        }
        let mut lakes = Vec::with_capacity(n);
        for _ in 0..n {
            let level = r.finite()?;
            let m = r.u32()? as usize;
            if !(1..=across * across).contains(&m) {
                return Err(format_err!("a lake of {m} points"));
            }
            let mut cells = Vec::with_capacity(m);
            for _ in 0..m {
                let c = r.u32()?;
                if c as usize >= across * across || cells.last().is_some_and(|&p| p >= c) {
                    return Err(format_err!("a lake's point {c}: outside the landscape, or out of order"));
                }
                cells.push(c);
            }
            lakes.push(Lake { level, cells });
        }
        let n = r.u32()? as usize;
        if n > 1 << 12 {
            return Err(format_err!("a landscape with {n} ways"));
        }
        let mut ways = Vec::with_capacity(n);
        for _ in 0..n {
            let kind = match r.take(1)?[0] {
                0 => WayKind::Path,
                1 => WayKind::Road,
                k => return Err(format_err!("a way of kind {k}")),
            };
            let width = r.finite()?;
            if width <= 0.0 {
                return Err(format_err!("a way with width {width}"));
            }
            let m = r.u32()? as usize;
            if !(2..=1 << 16).contains(&m) {
                return Err(format_err!("a way of {m} points"));
            }
            let mut points = Vec::with_capacity(m);
            for _ in 0..m {
                points.push([r.finite()?, r.finite()?, r.finite()?]);
            }
            ways.push(Way { kind, width, points });
        }
        if r.at != bytes.len() {
            return Err(format_err!("{} bytes after the landscape", bytes.len() - r.at));
        }
        let lake_of = lake_owners(across, &lakes)?;
        let bridges = bridges(&ways, &courses);
        Ok(Landscape { spec: Spec { seed, reach, shape }, sea, across, first, heights, courses, lakes, lake_of, ways, bridges })
    }

    /// Read from `path`, refused unless its hash is `hash`.
    pub fn read(path: &std::path::Path, hash: &str) -> Result<Landscape> {
        let bytes = std::fs::read(path).map_err(|e| format_err!("{}: {e}", path.display()))?;
        let found = crate::modules::sha256_hex(&bytes);
        if found != hash {
            return Err(format_err!("{} is not the landscape the save was made on (its hash is {found}, not {hash})", path.display()));
        }
        Landscape::decode(&bytes)
    }

    /// A map of it, `pixels` across, north at the top: the ground shaded by its slope from the
    /// north-west and coloured as tiles cover it (sand, grass, moss, stone), the sea blue, its
    /// rivers drawn over, then its roads (dark) and paths (light), and the middle tile's square
    /// outlined. For people only.
    pub fn picture(&self, pixels: usize) -> Vec<[u8; 3]> {
        let (lo, hi) = self.extent();
        let per = (hi - lo) / pixels as f32;
        let mut out = vec![[0u8; 3]; pixels * pixels];
        for py in 0..pixels {
            for px in 0..pixels {
                let (x, z) = (lo + (px as f32 + 0.5) * per, lo + (py as f32 + 0.5) * per);
                let h = self.height(x, z);
                let (hx, hz) = (self.height(x + 1.0, z) - h, self.height(x, z + 1.0) - h);
                let n = [-hx, 1.0, -hz];
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                let light = ((-n[0] - n[2] + n[1]) / (len * 3.0f32.sqrt())).clamp(0.0, 1.0);
                let shade = 0.35 + 0.65 * light;
                let slope = (hx * hx + hz * hz).sqrt();
                let lake = self.lake_at(x, z).filter(|l| l.2 > LAKE_EDGE && h < l.1);
                let base: [f32; 3] = if h < self.sea {
                    let deep = ((self.sea - h) / 40.0).clamp(0.0, 1.0);
                    [40.0 - 20.0 * deep, 100.0 - 40.0 * deep, 170.0 - 40.0 * deep]
                } else if let Some((_, level, _)) = lake {
                    let deep = ((level - h) / 20.0).clamp(0.0, 1.0);
                    [50.0 - 20.0 * deep, 115.0 - 40.0 * deep, 180.0 - 40.0 * deep]
                } else if h - self.sea < BEACH {
                    [215.0, 200.0, 150.0]
                } else if slope > ROCK_SLOPE || h - self.sea > STONE_ABOVE {
                    [150.0, 145.0, 140.0]
                } else if h - self.sea > MOSS_ABOVE {
                    [110.0, 130.0, 90.0]
                } else {
                    [95.0, 150.0, 70.0]
                };
                let k = if h < self.sea || lake.is_some() { 1.0 } else { shade };
                out[py * pixels + px] = base.map(|c| (c * k).clamp(0.0, 255.0) as u8);
            }
        }
        let to_px = |v: f32| ((v - lo) / per) as i64;
        let mut dot = |x: f32, z: f32, c: [u8; 3]| {
            let (px, py) = (to_px(x), to_px(z));
            if px >= 0 && py >= 0 && (px as usize) < pixels && (py as usize) < pixels {
                out[py as usize * pixels + px as usize] = c;
            }
        };
        for c in &self.courses {
            for w in c.points.windows(2) {
                let steps = ((w[1][0] - w[0][0]).abs().most((w[1][1] - w[0][1]).abs()) / (per * 0.5)).ceil().most(1.0) as usize;
                for s in 0..=steps {
                    let t = s as f32 / steps as f32;
                    dot(w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t, [30, 80, 200]);
                }
            }
        }
        for w in &self.ways {
            let colour = match w.kind {
                WayKind::Road => [90, 70, 60],
                WayKind::Path => [200, 150, 90],
            };
            for s in w.points.windows(2) {
                let steps = ((s[1][0] - s[0][0]).abs().most((s[1][1] - s[0][1]).abs()) / (per * 0.5)).ceil().most(1.0) as usize;
                for k in 0..=steps {
                    let t = k as f32 / steps as f32;
                    dot(s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t, colour);
                }
            }
        }
        for s in 0..=64 {
            let s = s as f32;
            for (x, z) in [(s, 0.0), (s, 64.0), (0.0, s), (64.0, s)] {
                dot(x, z, [230, 40, 40]);
            }
        }
        out
    }

    /// Made from its spec: the same, to the bit, wherever it is made.
    pub fn make(spec: Spec) -> Landscape {
        let reach = spec.reach.clamp(1, 256);
        let spec = Spec { reach, ..spec };
        let first = -(reach as f32) * WIDTH - WINDOW_MARGIN;
        let across = ((2.0 * reach as f32 * WIDTH + 2.0 * WINDOW_MARGIN) / SPACING) as usize + 1;
        let seed = (spec.seed ^ (spec.seed >> 32)) as u32;
        let sea = SEA;
        let mut heights = Vec::with_capacity(across * across);
        for j in 0..across {
            for i in 0..across {
                heights.push(relief(spec.shape, first + i as f32 * SPACING, first + j as f32 * SPACING, seed));
            }
        }
        let mut grid = Grid { across, heights, sea };
        for _ in 0..ERODE_ROUNDS {
            grid.erode();
        }
        grid.no_inland_sea();
        let lakes = grid.make_lakes();
        let lake_of = lake_owners(across, &lakes).expect("the lakes made hold each point once");
        let flow = grid.flow();
        let mut land = Landscape { spec, sea, across, first, heights: grid.heights.clone(), courses: Vec::new(), lakes, lake_of, ways: Vec::new(), bridges: Vec::new() };
        land.courses = land.trace_rivers(&grid, &flow);
        land.ways = land.make_ways(&grid, &flow);
        land.bridges = bridges(&land.ways, &land.courses);
        land
    }

    /// The rivers: where enough ground drains, from where it first does down to the sea, the
    /// landscape's edge, or a larger river. Each its own course between where it widens. Their
    /// water's level is found once for each control point a river passes (below the ground about
    /// it there), then made to fall downstream through the whole network, so a river's courses
    /// meet at one level where it widens, and a tributary meets the river it flows into at its level.
    fn trace_rivers(&mut self, grid: &Grid, flow: &Flow) -> Vec<Course> {
        let n = self.across;
        let cell_area = SPACING * SPACING;
        let is_river = |k: usize| flow.area[k] * cell_area >= RIVER_AREA;
        // Of the rivers flowing into each, the largest goes on through it; the others end there.
        let mut main_donor = vec![usize::MAX; n * n];
        for &k in &flow.order {
            let r = flow.receiver[k];
            if r != k && is_river(k) {
                let d = main_donor[r];
                if d == usize::MAX || flow.area[k] > flow.area[d] || (flow.area[k] == flow.area[d] && k < d) {
                    main_donor[r] = k;
                }
            }
        }
        // From each head (a river that nothing river-sized flows into), in the order of the grid.
        let mut paths = Vec::new();
        for head in 0..n * n {
            if !is_river(head) || main_donor[head] != usize::MAX || grid.is_sea(head) {
                continue;
            }
            let mut path = vec![head];
            let mut k = head;
            loop {
                let r = flow.receiver[k];
                if r == k {
                    break;
                }
                path.push(r);
                if grid.is_sea(r) || main_donor[r] != k {
                    break;
                }
                k = r;
            }
            if path.len() >= 3 {
                let at: Vec<[f32; 2]> = path.iter().map(|&k| [self.first + (k % n) as f32 * SPACING, self.first + (k / n) as f32 * SPACING]).collect();
                paths.push((path, smooth(&at)));
            }
        }
        // Each point's water below the lowest ground about it, where its path puts it (the lowest of
        // them where two paths meet), and above the sea's floor.
        let mut level: std::collections::BTreeMap<usize, f32> = std::collections::BTreeMap::new();
        let mut high: std::collections::BTreeMap<usize, f32> = std::collections::BTreeMap::new();
        for (path, xz) in &paths {
            for (i, &k) in path.iter().enumerate() {
                let half = 0.5 * river_width(flow.area[k] * cell_area);
                let (low, top) = self.ground_about(xz, i, half);
                // In a lake's region, the lake's level: the river is in it, or through its dam.
                let l = match self.lake_of[k] {
                    0 => (low - RIVER_FREEBOARD).most(self.sea - 0.5),
                    o => self.lakes[o as usize - 1].level,
                };
                let e = level.entry(k).or_insert(l);
                *e = e.least(l);
                let h = high.entry(k).or_insert(top);
                *h = h.most(top);
            }
        }
        // Falling downstream: each no higher than any river flowing into it (highest first, so all
        // that flows into a point is in before it is passed on). A lake a river comes into below
        // its level (from a shallow hollow upstream that is no lake) is lowered to the river's,
        // and every river in it with it; lowered, it is passed on downstream again. Levels only
        // fall, so this ends.
        loop {
            for &k in &flow.order {
                let r = flow.receiver[k];
                if r == k {
                    continue;
                }
                if let (Some(&l), Some(lr)) = (level.get(&k), level.get(&r))
                    && l < *lr
                {
                    level.insert(r, l);
                }
            }
            let mut lowered = false;
            for (&k, &l) in &level {
                if let o @ 1.. = self.lake_of[k] {
                    let lake = &mut self.lakes[o as usize - 1];
                    if l < lake.level {
                        lake.level = l;
                        lowered = true;
                    }
                }
            }
            if !lowered {
                break;
            }
            for (&k, l) in level.iter_mut() {
                if let o @ 1.. = self.lake_of[k] {
                    *l = l.least(self.lakes[o as usize - 1].level);
                }
            }
        }
        let mut courses = Vec::new();
        for (path, xz) in &paths {
            courses.extend(self.courses_along(path, xz, flow, &level, &high));
        }
        courses
    }

    /// The ways (WORLD_PLAN.md, phase T): roads from the garden to the coast and to the landscape's
    /// edges, then paths from them to the lakes about the garden; each the cheapest way over the
    /// control points (a step's cost grows with the square of its rise; the sea, lakes and the
    /// steepest ground are not crossed; rivers are crossed at a price), joining the ways already
    /// made where it can. Smoothed, a point every `WAY_STEP` with its level (a path's the
    /// ground's, a road's the ground's smoothed along it, within `ROAD_CUT`, and the ground's where
    /// it fords a river), then thinned.
    fn make_ways(&self, grid: &Grid, flow: &Flow) -> Vec<Way> {
        let n = self.across;
        let total = n * n;
        let cell_area = SPACING * SPACING;
        let river: Vec<bool> = (0..total).map(|k| flow.area[k] * cell_area >= RIVER_AREA && !grid.is_sea(k)).collect();
        let mut beside = vec![false; total];
        for k in (0..total).filter(|&k| river[k]) {
            for (m, _) in grid.neighbours(k) {
                beside[m] = true;
            }
        }
        // Not the sea, nor a lake's water: the dry part of its region (its shore, its dam) may be.
        let lake_level = |k: usize| match self.lake_of[k] {
            0 => None,
            o => Some(self.lakes[o as usize - 1].level),
        };
        let passable: Vec<bool> = (0..total).map(|k| !grid.is_edge(k) && self.heights[k] > self.sea + 1.0 && lake_level(k).is_none_or(|l| self.heights[k] > l + 0.5)).collect();
        let seed = (self.spec.seed ^ (self.spec.seed >> 32)) as u32 ^ 0x5a7e;
        let wander: Vec<f32> = (0..total)
            .map(|k| {
                let [x, z] = [self.first + (k % n) as f32 * SPACING, self.first + (k / n) as f32 * SPACING];
                1.0 + WANDER * (0.5 + 0.5 * fbm(x / WANDER_WIDTH, z / WANDER_WIDTH, 2, seed)).clamp(0.0, 1.0)
            })
            .collect();
        let pos = |k: usize| [self.first + (k % n) as f32 * SPACING, self.first + (k / n) as f32 * SPACING];
        let nearest = |x: f32, z: f32| {
            let f = |v: f32| (((v - self.first) / SPACING).round().most(1.0) as usize).min(n - 2);
            f(z) * n + f(x)
        };
        let hub = nearest(crate::START[0] as f32, crate::START[1] as f32);
        if !passable[hub] {
            return Vec::new();
        }
        let mut on_way = vec![false; total];
        let mut ways: Vec<Way> = Vec::new();
        // Roads: to the coast, up toward the mountains, then out to the landscape's other edges.
        let coast: Vec<bool> = (0..total).map(|k| passable[k] && grid.neighbours(k).any(|(m, _)| grid.is_sea(m))).collect();
        let up = self.heights[hub] + ROAD_UP;
        let side = |f: &dyn Fn(usize, usize) -> bool| -> Vec<bool> { (0..total).map(|k| passable[k] && f(k % n, k / n)).collect() };
        let mountains: Vec<bool> = (0..total).map(|k| passable[k] && self.heights[k] >= up).collect();
        // An island's roads go up toward its peak and out to its shore four ways (its edges are
        // sea); the mainland's to the coast, up toward the mountains and out to its other edges.
        let ends: Vec<Vec<bool>> = match self.spec.shape {
            Shape::Mainland => vec![coast, mountains, side(&|i, _| i == n - 2), side(&|i, _| i == 1), side(&|_, j| j == n - 2)],
            Shape::Island => {
                let (hi, hj) = (hub % n, hub / n);
                let shore = |f: &dyn Fn(isize, isize) -> bool| -> Vec<bool> { (0..total).map(|k| coast[k] && f((k % n) as isize - hi as isize, (k / n) as isize - hj as isize)).collect() };
                vec![
                    shore(&|di, dj| dj > di.abs()),
                    mountains,
                    shore(&|di, dj| di > dj.abs()),
                    shore(&|di, dj| -dj > di.abs()),
                    shore(&|di, dj| -di > dj.abs()),
                ]
            }
        };
        for target in &ends {
            let sources: Vec<usize> = std::iter::once(hub).chain((0..total).filter(|&k| on_way[k])).collect();
            if let Some(cells) = self.route(&sources, target, WayKind::Road, &passable, &river, &beside, &on_way, &wander) {
                self.lay(&mut ways, &mut on_way, &cells, WayKind::Road, &pos, &river);
            }
        }
        // Paths: to the lakes nearest the garden, the nearest first.
        let [sx, sz] = pos(hub);
        let mut lakes: Vec<(f32, usize)> = self
            .lakes
            .iter()
            .enumerate()
            .filter(|(_, l)| l.cells.len() >= 40)
            .map(|(i, l)| {
                let (mx, mz) = l.cells.iter().map(|&c| pos(c as usize)).fold((0.0, 0.0), |a, p| (a.0 + p[0], a.1 + p[1]));
                let c = l.cells.len() as f32;
                ({ let (dx, dz) = (mx / c - sx, mz / c - sz); (dx * dx + dz * dz).sqrt() }, i)
            })
            .filter(|&(far, _)| far < PATH_REACH)
            .collect();
        lakes.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        for &(_, l) in lakes.iter().take(PATH_LAKES) {
            // Its shore: the dry ground of its region beside its water.
            let (owner, level) = (l as u32 + 1, self.lakes[l].level);
            let shore: Vec<bool> = (0..total).map(|k| passable[k] && self.lake_of[k] == owner && grid.neighbours(k).any(|(m, _)| self.lake_of[m] == owner && self.heights[m] < level)).collect();
            let sources: Vec<usize> = std::iter::once(hub).chain((0..total).filter(|&k| on_way[k])).collect();
            if let Some(cells) = self.route(&sources, &shore, WayKind::Path, &passable, &river, &beside, &on_way, &wander) {
                self.lay(&mut ways, &mut on_way, &cells, WayKind::Path, &pos, &river);
            }
        }
        ways
    }

    /// The cheapest way from any of `sources` to a point of `target` (Dijkstra's, ties by the
    /// point), as the control points it passes, from where it starts. A step goes to any of
    /// sixteen points about (the eight beside and the eight a knight's move off, past the two it
    /// passes between, each passable and paid for), so a way turns by less than an eighth.
    #[allow(clippy::too_many_arguments)]
    fn route(&self, sources: &[usize], target: &[bool], kind: WayKind, passable: &[bool], river: &[bool], beside: &[bool], on_way: &[bool], wander: &[f32]) -> Option<Vec<usize>> {
        let n = self.across as i64;
        let total = self.across * self.across;
        // Each step: across, down, how long (in spacings), and the points it passes between.
        const K: f32 = 2.236_068;
        type RouteStep = (i64, i64, f32, [(i64, i64); 2]);
        const STEPS: [RouteStep; 16] = [
            (1, 0, 1.0, [(0, 0), (0, 0)]),
            (-1, 0, 1.0, [(0, 0), (0, 0)]),
            (0, 1, 1.0, [(0, 0), (0, 0)]),
            (0, -1, 1.0, [(0, 0), (0, 0)]),
            (1, 1, std::f32::consts::SQRT_2, [(1, 0), (0, 1)]),
            (1, -1, std::f32::consts::SQRT_2, [(1, 0), (0, -1)]),
            (-1, 1, std::f32::consts::SQRT_2, [(-1, 0), (0, 1)]),
            (-1, -1, std::f32::consts::SQRT_2, [(-1, 0), (0, -1)]),
            (2, 1, K, [(1, 0), (1, 1)]),
            (2, -1, K, [(1, 0), (1, -1)]),
            (-2, 1, K, [(-1, 0), (-1, 1)]),
            (-2, -1, K, [(-1, 0), (-1, -1)]),
            (1, 2, K, [(0, 1), (1, 1)]),
            (-1, 2, K, [(0, 1), (-1, 1)]),
            (1, -2, K, [(0, -1), (1, -1)]),
            (-1, -2, K, [(0, -1), (-1, -1)]),
        ];
        let (steepest, grade, crossing) = match kind {
            WayKind::Road => (ROAD_STEEPEST, ROAD_GRADE, ROAD_RIVER),
            WayKind::Path => (PATH_STEEPEST, PATH_GRADE, PATH_RIVER),
        };
        let mut cost = vec![f32::INFINITY; total];
        let mut from = vec![usize::MAX; total];
        let mut heap = BinaryHeap::new();
        for &s in sources {
            if cost[s] > 0.0 {
                cost[s] = 0.0;
                heap.push(Low(0.0, s));
            }
        }
        while let Some(Low(c, k)) = heap.pop() {
            if c > cost[k] {
                continue;
            }
            if target[k] {
                let mut cells = vec![k];
                let mut at = k;
                while from[at] != usize::MAX {
                    at = from[at];
                    cells.push(at);
                }
                cells.reverse();
                return (cells.len() >= 2).then_some(cells);
            }
            let (i, j) = ((k % self.across) as i64, (k / self.across) as i64);
            for &(di, dj, step, between) in &STEPS {
                let (a, b) = (i + di, j + dj);
                if a < 0 || b < 0 || a >= n || b >= n {
                    continue;
                }
                let m = (b * n + a) as usize;
                let past: Vec<usize> = between.iter().filter(|&&(x, z)| (x, z) != (0, 0) && (x, z) != (di, dj)).map(|&(x, z)| ((j + z) * n + i + x) as usize).collect();
                if !passable[m] || past.iter().any(|&q| !passable[q]) {
                    continue;
                }
                let run = step * SPACING;
                let rise = (self.heights[m] - self.heights[k]).abs() / run;
                if rise > steepest {
                    continue;
                }
                let g = rise / grade;
                let mut d = run * (1.0 + g * g) * 0.5 * (wander[k] + wander[m]);
                if river[m] || past.iter().any(|&q| river[q]) {
                    d += crossing;
                } else if beside[m] {
                    d += BESIDE_RIVER;
                }
                if on_way[k] && on_way[m] {
                    d *= ALONG_A_WAY;
                }
                let next = c + d;
                if next < cost[m] {
                    cost[m] = next;
                    from[m] = k;
                    heap.push(Low(next, m));
                }
            }
        }
        None
    }

    /// A way along `cells` laid: begun on the way it leaves (if it starts on one, at its level
    /// there), smoothed, its levels found, thinned; and its points marked as on a way.
    fn lay(&self, ways: &mut Vec<Way>, on_way: &mut [bool], cells: &[usize], kind: WayKind, pos: &dyn Fn(usize) -> [f32; 2], river: &[bool]) {
        // Where it leaves the ways already made: the last of its first points that is on one (it
        // may run along one before it turns off it); begun there, on that way, at its level.
        let leave = cells.iter().take_while(|&&k| on_way[k]).count().saturating_sub(1).min(cells.len() - 2);
        let cells = &cells[leave..];
        let mut xz: Vec<[f32; 2]> = cells.iter().map(|&k| pos(k)).collect();
        let mut start_level = None;
        if on_way[cells[0]] {
            let p = xz[0];
            let mut best: Option<(f32, [f32; 3])> = None;
            for w in ways.iter() {
                let (across, at) = way_nearest(&w.points, p[0], p[1]);
                if best.is_none_or(|b| across < b.0) {
                    best = Some((across, at));
                }
            }
            if let Some((_, at)) = best {
                xz[0] = [at[0], at[1]];
                start_level = Some(at[2]);
            }
        }
        // Smoothed as a river's course is, but no point moved where it would take the way up or
        // down the slope (a switchback's turn cut across it).
        for _ in 0..2 {
            let before = xz.clone();
            for k in 1..xz.len().saturating_sub(1) {
                let to = [0.25 * before[k - 1][0] + 0.5 * before[k][0] + 0.25 * before[k + 1][0], 0.25 * before[k - 1][1] + 0.5 * before[k][1] + 0.25 * before[k + 1][1]];
                if (self.height(to[0], to[1]) - self.height(before[k][0], before[k][1])).abs() <= WAY_SMOOTH_RISE {
                    xz[k] = to;
                }
            }
        }
        // A point every `WAY_STEP` along it.
        let mut dense: Vec<[f32; 2]> = vec![xz[0]];
        for w in xz.windows(2) {
            let (dx, dz) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let len = (dx * dx + dz * dz).sqrt();
            let steps = (len / WAY_STEP).ceil().most(1.0) as usize;
            for s in 1..=steps {
                let t = s as f32 / steps as f32;
                dense.push([w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t]);
            }
        }
        let ground: Vec<f32> = dense.iter().map(|p| self.height(p[0], p[1])).collect();
        let fording = |p: [f32; 2]| {
            let k = {
                let f = |v: f32| (((v - self.first) / SPACING).round().most(0.0) as usize).min(self.across - 1);
                f(p[1]) * self.across + f(p[0])
            };
            let (i, j) = ((k % self.across) as i64, (k / self.across) as i64);
            (-1..=1i64).any(|b| (-1..=1i64).any(|a| {
                let (ii, jj) = (i + a, j + b);
                ii >= 0 && jj >= 0 && (ii as usize) < self.across && (jj as usize) < self.across && river[jj as usize * self.across + ii as usize]
            }))
        };
        // How far each point may be cut or built up: a road's `ROAD_CUT`, eased down to nought
        // over `EASE` points toward where it fords a river (it goes down to the water's edge); a
        // path's nought.
        const EASE: usize = 6;
        let ford: Vec<bool> = dense.iter().map(|&p| fording(p)).collect();
        let cut: Vec<f32> = (0..dense.len())
            .map(|i| match kind {
                WayKind::Path => 0.0,
                WayKind::Road => {
                    let near = (0..=EASE).find(|&d| (i >= d && ford[i - d]) || (i + d < dense.len() && ford[i + d])).unwrap_or(EASE + 1);
                    ROAD_CUT * (near.min(EASE + 1) as f32 / (EASE + 1) as f32)
                }
            })
            .collect();
        let mut level: Vec<f32> = (0..dense.len())
            .map(|i| {
                let (a, b) = (i.saturating_sub(4), (i + 4).min(dense.len() - 1));
                let mean = ground[a..=b].iter().sum::<f32>() / (b - a + 1) as f32;
                mean.clamp(ground[i] - cut[i], ground[i] + cut[i])
            })
            .collect();
        // Begun on another way: from its level there, eased into its own over `EASE` points.
        if let Some(l) = start_level {
            for (i, v) in level.iter_mut().enumerate().take(EASE + 1) {
                let t = i as f32 / (EASE + 1) as f32;
                *v = l + (*v - l) * t;
            }
        }
        // A road no steeper than `ROAD_CLIMB` anywhere: each level held within that of the one
        // before it, forward and back.
        if kind == WayKind::Road {
            let run = |i: usize| {
                let (dx, dz) = (dense[i][0] - dense[i - 1][0], dense[i][1] - dense[i - 1][1]);
                (dx * dx + dz * dz).sqrt() * ROAD_CLIMB
            };
            for i in 1..level.len() {
                let r = run(i);
                level[i] = level[i].clamp(level[i - 1] - r, level[i - 1] + r);
            }
            for i in (1..level.len()).rev() {
                let r = run(i);
                level[i - 1] = level[i - 1].clamp(level[i] - r, level[i] + r);
            }
        }
        // Over a river a road stands on a bridge: raised to `DECK_RISE` over its water across the
        // span its deck will have (and a little more, so it is flat where the deck is found), and
        // ramped up to it from either side at its climb (each level raised to within `ROAD_CLIMB`
        // of the one before it, forward and back: none is lowered).
        if kind == WayKind::Road && dense.len() >= 2 {
            let (lo, hi) = dense.iter().fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), p| ([lo[0].least(p[0]), lo[1].least(p[1])], [hi[0].most(p[0]), hi[1].most(p[1])]));
            type Deck = ([f32; 2], [f32; 2], [f32; 2], f32);
            let mut decks: Vec<Deck> = Vec::new();
            let laid: Vec<[f32; 3]> = dense.iter().zip(&level).map(|(p, &l)| [p[0], p[1], l]).collect();
            for c in &self.courses {
                let pad = c.width * 0.5;
                let near = c.points.iter().any(|q| q[0] >= lo[0] - pad && q[0] <= hi[0] + pad && q[1] >= lo[1] - pad && q[1] <= hi[1] + pad)
                    || c.points.windows(2).any(|r| r[0][0].least(r[1][0]) <= hi[0] && r[0][0].most(r[1][0]) >= lo[0] && r[0][1].least(r[1][1]) <= hi[1] && r[0][1].most(r[1][1]) >= lo[1]);
                if !near {
                    continue;
                }
                for k in 0..laid.len() - 1 {
                    let (a, b) = (laid[k], laid[k + 1]);
                    for r in c.points.windows(2) {
                        let Some((t, u, _)) = meet(a, b, r[0], r[1]) else { continue };
                        let water = r[0][2] + (r[1][2] - r[0][2]) * u;
                        let deck = (a[2] + (b[2] - a[2]) * t).most(water + DECK_RISE);
                        let centre = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                        let len = flat_dist([a[0], a[1]], [b[0], b[1]]);
                        let ahead = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
                        // As far as its deck will reach with the road at the deck's height (no lower
                        // than it will be: the channel no narrower), and a step more.
                        let reach = [false, true].map(|f| deck_reach(&walk(&laid, k, t, f), &c.points, c.width, c.bank, ROAD_WIDTH * 0.5, Some(deck)) + WAY_STEP);
                        decks.push((centre, ahead, reach, deck));
                    }
                }
            }
            if !decks.is_empty() {
                for (i, p) in dense.iter().enumerate() {
                    for &(c, ahead, reach, deck) in &decks {
                        let side = if (p[0] - c[0]) * ahead[0] + (p[1] - c[1]) * ahead[1] >= 0.0 { 1 } else { 0 };
                        if flat_dist(*p, c) <= reach[side] {
                            level[i] = level[i].most(deck);
                        }
                    }
                }
                let run = |i: usize| flat_dist(dense[i], dense[i - 1]) * ROAD_CLIMB;
                for i in 1..level.len() {
                    level[i] = level[i].most(level[i - 1] - run(i));
                }
                for i in (1..level.len()).rev() {
                    level[i - 1] = level[i - 1].most(level[i] - run(i));
                }
            }
        }
        let kept = thin_level(&dense, &level, WAY_TOLERANCE, WAY_LEVEL_TOLERANCE, WAY_LONGEST);
        let points: Vec<[f32; 3]> = kept.iter().map(|&i| [dense[i][0], dense[i][1], level[i]]).collect();
        for &k in cells {
            on_way[k] = true;
        }
        if points.len() >= 2 {
            ways.push(Way { kind, width: kind.width(), points });
        }
    }

    /// The lowest and highest the ground is about the `i`th of a course's points `xz`, `half` its
    /// half width: across it out to its shore, and along it to the next point.
    fn ground_about(&self, xz: &[[f32; 2]], i: usize, half: f32) -> (f32, f32) {
        let p = xz[i];
        let prev = xz[i.saturating_sub(1)];
        let next = xz[(i + 1).min(xz.len() - 1)];
        let (dx, dz) = (next[0] - prev[0], next[1] - prev[1]);
        let len = (dx * dx + dz * dz).sqrt().most(1e-3);
        let (nx, nz) = (-dz / len, dx / len);
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        let reach = half + RIVER_SHORE;
        for s in 0..=8 {
            let s = -reach + 2.0 * reach * s as f32 / 8.0;
            let h = self.height(p[0] + nx * s, p[1] + nz * s);
            low = low.least(h);
            high = high.most(h);
        }
        for t in 1..4 {
            let q = [p[0] + (next[0] - p[0]) * t as f32 / 4.0, p[1] + (next[1] - p[1]) * t as f32 / 4.0];
            low = low.least(self.height(q[0], q[1]));
        }
        (low, high)
    }

    /// The courses along a path of control points (`path`, smoothed to `xz`): cut where it has
    /// widened by half, each thinned, its points at the levels found for them.
    fn courses_along(&self, path: &[usize], xz: &[[f32; 2]], flow: &Flow, level: &std::collections::BTreeMap<usize, f32>, high: &std::collections::BTreeMap<usize, f32>) -> Vec<Course> {
        let mut out = Vec::new();
        let mut start = 0;
        while start + 1 < path.len() {
            let a0 = flow.area[path[start]];
            let mut end = start + 1;
            while end + 1 < path.len() && flow.area[path[end]] < 2.0 * a0 {
                end += 1;
            }
            let area = flow.area[path[(start + end) / 2]] * SPACING * SPACING;
            let width = river_width(area);
            let depth = (0.35 + 0.08 * width).clamp(0.4, 3.0);
            let kept = thin(&xz[start..=end], COURSE_TOLERANCE, LONGEST_STRETCH);
            let mut points: Vec<[f32; 3]> = kept.iter().map(|&i| [xz[start + i][0], xz[start + i][1], level[&path[start + i]]]).collect();
            for k in 1..points.len() {
                points[k][2] = points[k][2].least(points[k - 1][2]);
            }
            let bank = kept.iter().zip(&points).map(|(&i, p)| high[&path[start + i]] - p[2] + 0.3).fold(1.0f32, f32::most);
            let as_points: Vec<[f32; 3]> = points.iter().map(|p| [p[0], p[2], p[1]]).collect();
            let steepest = steepest_stretch(&as_points);
            let level_slope = level_slope(&as_points, steepest);
            out.push(Course { kind: CourseKind::River, width, depth, bank: bank.least(24.0), level_slope, steepest, points });
            start = end;
        }
        out
    }
}

/// How wide a river is that drains `area` square metres.
fn river_width(area: f32) -> f32 {
    (2.0 + 5.0 * (area / 1.0e6).sqrt()).clamp(2.0, 40.0)
}

/// The sea's level.
const SEA: f32 = -24.0;
/// How many rounds of wearing the relief down.
const ERODE_ROUNDS: usize = 24;
/// How fast running water wears the ground (per round, a metre of area's root).
const ERODE_RATE: f32 = 0.0012;

/// The relief before it is worn, of its shape.
fn relief(shape: Shape, x: f32, z: f32, seed: u32) -> f32 {
    match shape {
        Shape::Mainland => mainland(x, z, seed),
        Shape::Island => island(x, z, seed),
    }
}

/// How far the island's shore is from the middle, about (its coast wanders a third in and out, in
/// headlands and bays, and coves among them).
const ISLAND_SHORE: f32 = 1500.0;

/// An island's relief before it is worn: the same low rise and plain about the middle as the
/// mainland's (the first tiles are made there), the land falling gently outward from it to every
/// shore, hills about, a peak with sharp worn ridges off the middle (which way, by the seed), the
/// coast wandering about `ISLAND_SHORE` from the middle, and the sea floor falling away past it.
fn island(x: f32, z: f32, seed: u32) -> f32 {
    // Eight ways the peak may lie, as numbers (no trigonometry at run time, as `noise2`).
    #[allow(clippy::approx_constant)]
    const WAYS: [(f32, f32); 8] = [
        (1.0, 0.0), (0.707_107, 0.707_107), (0.0, 1.0), (-0.707_107, 0.707_107),
        (-1.0, 0.0), (-0.707_107, -0.707_107), (0.0, -1.0), (0.707_107, -0.707_107),
    ];
    let d = (x * x + z * z).sqrt();
    let near = smoothstep(120.0, 900.0, d);
    let rise = 6.0 * (1.0 - smoothstep(100.0, 800.0, d)) - 6.0;
    let plain = (1.2 + 6.0 * near) * fbm(x / 380.0, z / 380.0, 5, seed ^ 0x11);
    // How far out it is, its shore at one: the coast wandering in and out with the noise.
    let out = d / (ISLAND_SHORE * (1.0 + 0.25 * fbm(x / 1300.0, z / 1300.0, 4, seed ^ 0x88) + 0.1 * fbm(x / 320.0, z / 320.0, 3, seed ^ 0xbb)));
    let inland = 1.0 - smoothstep(0.6, 0.98, out);
    let fall = -12.0 * smoothstep(0.25, 1.0, out);
    let hills = smoothstep(350.0, 1000.0, d) * 22.0 * fbm(x / 600.0 + 3.1, z / 600.0, 5, seed ^ 0x22);
    // The peak: about 650 m off the middle, its foot about 650 m about it.
    let (wx, wz) = WAYS[(hash2(0, 0, seed ^ 0x99) >> 29) as usize];
    let (px, pz) = (x - 650.0 * wx, z - 650.0 * wz);
    let from_peak = (px * px + pz * pz).sqrt() * (1.0 + 0.3 * fbm(x / 500.0, z / 500.0, 3, seed ^ 0xaa));
    let massif = 1.0 - smoothstep(0.0, 650.0, from_peak);
    let (rx, rz) = (x / 450.0 + 0.6 * fbm(x / 900.0, z / 900.0, 3, seed ^ 0x66), z / 450.0 + 0.6 * fbm(x / 900.0 + 7.0, z / 900.0, 3, seed ^ 0x77));
    let peak = massif * massif * (60.0 + 260.0 * ridged(rx, rz, 7, seed ^ 0x44));
    let land = rise + plain + fall + (hills + peak) * inland;
    // Past the shore the sea floor, falling away from a shelf just under the sea.
    let shore = smoothstep(0.9, 1.08, out);
    let floor = SEA - 6.0 - 60.0 * smoothstep(1.0, 1.8, out);
    land * (1.0 - shore) + floor * shore
}

/// The mainland's relief before it is worn: a low rise about the middle, held near nought where the first
/// tiles are made (so rivers run off it, not through it), the land falling gently to the south,
/// rolling hills about it, a range of mountains to the north from about two kilometres off, and
/// the coast past about two kilometres south.
fn mainland(x: f32, z: f32, seed: u32) -> f32 {
    let d = (x * x + z * z).sqrt();
    let near = smoothstep(120.0, 900.0, d);
    let rise = 6.0 * (1.0 - smoothstep(100.0, 800.0, d)) - 6.0;
    let plain = (1.2 + 6.0 * near) * fbm(x / 380.0, z / 380.0, 5, seed ^ 0x11);
    let hills = smoothstep(500.0, 1700.0, d) * 28.0 * fbm(x / 700.0 + 3.1, z / 700.0, 5, seed ^ 0x22);
    let tilt = -0.006 * z * near;
    // The range: its foot wanders about two kilometres north, its ridges sharp and worn.
    let warp = 260.0 * fbm(x / 1400.0, 0.0, 3, seed ^ 0x33);
    let north = -z + warp;
    let range = smoothstep(1700.0, 2900.0, north);
    let (wx, wz) = (x / 900.0 + 0.6 * fbm(x / 1800.0, z / 1800.0, 3, seed ^ 0x66), z / 900.0 + 0.6 * fbm(x / 1800.0 + 7.0, z / 1800.0, 3, seed ^ 0x77));
    let ridges = ridged(wx, wz, 7, seed ^ 0x44);
    let mountains = range * (100.0 + 680.0 * ridges);
    let south = z + 220.0 * fbm(x / 1100.0, 3.0, 3, seed ^ 0x55);
    let coast = smoothstep(1900.0, 3300.0, south);
    rise + plain + tilt + hills * (1.0 - coast) + mountains - 90.0 * coast
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A number for each whole point and seed (as `plateau_sdk::hash`).
fn hash2(x: i32, z: i32, seed: u32) -> u32 {
    let mut h = seed ^ (x as u32).wrapping_mul(0x8da6_b343) ^ (z as u32).wrapping_mul(0xcb1a_b31f);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^= h >> 16;
    h
}

/// Smooth noise from about -1 to 1 changing about once a unit: at each whole point a slope one of
/// sixteen ways (gradient noise, which has no flat at each point as values eased between have).
fn noise2(x: f32, z: f32, seed: u32) -> f32 {
    // Sixteen directions about the circle, as numbers (no trigonometry at run time).
    // Not `FRAC_1_SQRT_2`, which is another number in its last digit: every landscape kept would be
    // made otherwise than it was (`landscapes/`, named by their hashes).
    #[allow(clippy::approx_constant)]
    const WAYS: [(f32, f32); 16] = [
        (1.0, 0.0), (0.923_88, 0.382_683), (0.707_107, 0.707_107), (0.382_683, 0.923_88),
        (0.0, 1.0), (-0.382_683, 0.923_88), (-0.707_107, 0.707_107), (-0.923_88, 0.382_683),
        (-1.0, 0.0), (-0.923_88, -0.382_683), (-0.707_107, -0.707_107), (-0.382_683, -0.923_88),
        (0.0, -1.0), (0.382_683, -0.923_88), (0.707_107, -0.707_107), (0.923_88, -0.382_683),
    ];
    let (fx, fz) = (x.floor(), z.floor());
    let (ix, iz) = (fx as i32, fz as i32);
    let (rx, rz) = (x - fx, z - fz);
    let ease = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (tx, tz) = (ease(rx), ease(rz));
    let v = |dx: i32, dz: i32| {
        let (gx, gz) = WAYS[(hash2(ix.wrapping_add(dx), iz.wrapping_add(dz), seed) >> 28) as usize];
        gx * (rx - dx as f32) + gz * (rz - dz as f32)
    };
    let a = v(0, 0) + (v(1, 0) - v(0, 0)) * tx;
    let b = v(0, 1) + (v(1, 1) - v(0, 1)) * tx;
    1.4 * (a + (b - a) * tz)
}

/// Noise summed over `octaves`, each half as wide and half as tall: about -1 to 1.
fn fbm(x: f32, z: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut f, mut norm) = (0.0, 1.0, 1.0, 0.0);
    for o in 0..octaves {
        sum += amp * noise2(x * f, z * f, seed.wrapping_add(o * 0x9e37));
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    sum / norm
}

/// Sharp ridges: noise folded about nought, each octave weighted by the one before: 0 to 1.
fn ridged(x: f32, z: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amp, mut f, mut norm, mut weight) = (0.0, 1.0, 1.0, 0.0, 1.0);
    for o in 0..octaves {
        let n = 1.0 - noise2(x * f, z * f, seed.wrapping_add(o * 0x51ed)).abs();
        let n = n * n * weight;
        weight = (n * 1.6).clamp(0.0, 1.0);
        sum += amp * n;
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    sum / norm
}

/// The control points being made.
struct Grid {
    across: usize,
    heights: Vec<f32>,
    sea: f32,
}

/// Where the water goes: each point's receiver (itself where it leaves the land), the points in
/// order from highest to lowest as filled, and how many points drain through each.
struct Flow {
    receiver: Vec<usize>,
    order: Vec<usize>,
    area: Vec<f32>,
}

/// A height and a point, the lowest first out of a heap, ties by the point.
#[derive(Clone, Copy, PartialEq)]
struct Low(f32, usize);

impl Eq for Low {}

impl Ord for Low {
    fn cmp(&self, o: &Low) -> Ordering {
        o.0.total_cmp(&self.0).then_with(|| o.1.cmp(&self.1))
    }
}

impl PartialOrd for Low {
    fn partial_cmp(&self, o: &Low) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Grid {
    fn is_edge(&self, k: usize) -> bool {
        let (i, j) = (k % self.across, k / self.across);
        i == 0 || j == 0 || i + 1 == self.across || j + 1 == self.across
    }

    fn is_sea(&self, k: usize) -> bool {
        self.heights[k] < self.sea
    }

    /// The eight about `k` within the grid, with how far each is (in spacings).
    fn neighbours(&self, k: usize) -> impl Iterator<Item = (usize, f32)> + '_ {
        let n = self.across as i64;
        let (i, j) = ((k % self.across) as i64, (k / self.across) as i64);
        const STEPS: [(i64, i64, f32); 8] = [(-1, 0, 1.0), (1, 0, 1.0), (0, -1, 1.0), (0, 1, 1.0), (-1, -1, std::f32::consts::SQRT_2), (1, -1, std::f32::consts::SQRT_2), (-1, 1, std::f32::consts::SQRT_2), (1, 1, std::f32::consts::SQRT_2)];
        STEPS.iter().filter_map(move |&(di, dj, d)| {
            let (a, b) = (i + di, j + dj);
            (a >= 0 && b >= 0 && a < n && b < n).then(|| ((b * n + a) as usize, d))
        })
    }

    /// The heights with every hollow filled to where it spills, a little rising toward the spill,
    /// so water runs from every point to the edge or the sea: flooded from those inward, lowest
    /// first. Returns the filled heights, and the points in the order they were reached.
    fn filled(&self) -> (Vec<f32>, Vec<usize>, Vec<usize>) {
        let total = self.across * self.across;
        let mut filled = self.heights.clone();
        let mut done = vec![false; total];
        let mut from = (0..total).collect::<Vec<usize>>();
        let mut heap = BinaryHeap::new();
        for k in 0..total {
            if self.is_edge(k) || self.is_sea(k) {
                done[k] = true;
                heap.push(Low(filled[k], k));
            }
        }
        let mut order = Vec::with_capacity(total);
        while let Some(Low(h, k)) = heap.pop() {
            order.push(k);
            for (m, _) in self.neighbours(k) {
                if done[m] {
                    continue;
                }
                done[m] = true;
                // A hair higher than where it drains, so the filled ground still falls.
                let up = h + 1e-3;
                if filled[m] < up {
                    filled[m] = up;
                }
                from[m] = k;
                heap.push(Low(filled[m], m));
            }
        }
        (filled, order, from)
    }

    /// Where water goes over the filled heights: down the steepest way, else where the filling
    /// reached it from.
    fn flow(&self) -> Flow {
        let total = self.across * self.across;
        let (filled, mut order, from) = self.filled();
        let mut receiver = vec![0; total];
        for k in 0..total {
            if self.is_edge(k) || self.is_sea(k) {
                receiver[k] = k;
                continue;
            }
            let (mut best, mut steepest) = (from[k], 0.0f32);
            for (m, d) in self.neighbours(k) {
                let s = (filled[k] - filled[m]) / d;
                if s > steepest || (s == steepest && s > 0.0 && m < best) {
                    steepest = s;
                    best = m;
                }
            }
            receiver[k] = best;
        }
        // Highest first: each point's water is all in before it is passed on.
        order.reverse();
        let mut area = vec![1.0f32; total];
        for &k in &order {
            let r = receiver[k];
            if r != k {
                area[r] += area[k];
            }
        }
        Flow { receiver, order, area }
    }

    /// One round of running water wearing the ground (the stream power law, implicit: each point
    /// lowered toward where its water goes, by how much drains through it), then the steepest
    /// slopes eased to what loose stone holds.
    fn erode(&mut self) {
        let flow = self.flow();
        // Lowest first, so each point's receiver is already worn.
        for &k in flow.order.iter().rev() {
            let r = flow.receiver[k];
            if r == k {
                continue;
            }
            let dist = {
                let n = self.across;
                let (di, dj) = ((k % n) as f32 - (r % n) as f32, (k / n) as f32 - (r / n) as f32);
                (di * di + dj * dj).sqrt() * SPACING
            };
            let f = ERODE_RATE * (flow.area[k] * SPACING * SPACING).sqrt() / dist;
            let lowered = (self.heights[k] + f * self.heights[r]) / (1.0 + f);
            if lowered < self.heights[k] {
                self.heights[k] = lowered.most(self.heights[r]);
            }
        }
        self.slump(1.2);
    }

    /// Slopes steeper than `talus` (a metre a metre) eased: half the excess moved downhill, once
    /// over the grid in order.
    fn slump(&mut self, talus: f32) {
        let n = self.across;
        let limit = talus * SPACING;
        for j in 1..n - 1 {
            for i in 1..n - 1 {
                let k = j * n + i;
                for m in [k + 1, k + n] {
                    let d = self.heights[k] - self.heights[m];
                    if d.abs() > limit {
                        let move_by = 0.25 * (d.abs() - limit) * d.signum();
                        self.heights[k] -= move_by;
                        self.heights[m] += move_by;
                    }
                }
            }
        }
    }

    /// The smooth surface's height at the control point `k` (the B-spline there: a sixth, four
    /// sixths and a sixth of the points either side, along each way; held to the grid at its edge).
    fn smooth_at(&self, k: usize) -> f32 {
        const W: [f32; 3] = [1.0 / 6.0, 4.0 / 6.0, 1.0 / 6.0];
        let n = self.across as i64;
        let (i, j) = ((k % self.across) as i64, (k / self.across) as i64);
        let mut h = 0.0;
        for (b, wb) in W.iter().enumerate() {
            let row = (j + b as i64 - 1).clamp(0, n - 1) as usize;
            let mut line = 0.0;
            for (a, wa) in W.iter().enumerate() {
                let col = (i + a as i64 - 1).clamp(0, n - 1) as usize;
                line += wa * self.heights[row * self.across + col];
            }
            h += wb * line;
        }
        h
    }

    /// The lakes: each hollow of the smooth surface (at the control points) at least `LAKE_DEPTH`
    /// deep, its region within `LAKE_RING` points of it clear of the sea, holds
    /// one `LAKE_FREEBOARD` below where it spills. Each region is the hollow and the rings about it
    /// (a point another lake's region holds already is left to it), and every point of its edge
    /// lower than `DAM_ABOVE` over the lake raised to it: a dam where the hollow spills.
    fn make_lakes(&mut self) -> Vec<Lake> {
        let (n, total) = (self.across, self.across * self.across);
        let smooth: Vec<f32> = (0..total).map(|k| self.smooth_at(k)).collect();
        // Every hollow filled to where it spills, from the edge and the sea inward, lowest first.
        let mut filled = smooth.clone();
        let mut done = vec![false; total];
        let mut heap = BinaryHeap::new();
        for k in 0..total {
            if self.is_edge(k) || smooth[k] < self.sea {
                done[k] = true;
                heap.push(Low(filled[k], k));
            }
        }
        while let Some(Low(h, k)) = heap.pop() {
            for (m, _) in self.neighbours(k) {
                if !done[m] {
                    done[m] = true;
                    if filled[m] < h {
                        filled[m] = h;
                    }
                    heap.push(Low(filled[m], m));
                }
            }
        }
        // Each hollow, in the order of its first point: deep enough, and room for its rings.
        let within_ring = |k: usize, f: &mut dyn FnMut(usize)| {
            let (i, j) = ((k % n) as i64, (k / n) as i64);
            let r = LAKE_RING as i64;
            for b in (j - r).max(0)..=(j + r).min(n as i64 - 1) {
                for a in (i - r).max(0)..=(i + r).min(n as i64 - 1) {
                    f(b as usize * n + a as usize);
                }
            }
        };
        let mut seen = vec![false; total];
        let mut hollows: Vec<(f32, Vec<usize>)> = Vec::new();
        for start in 0..total {
            if seen[start] || filled[start] <= smooth[start] {
                continue;
            }
            let (mut cells, mut stack) = (Vec::new(), vec![start]);
            seen[start] = true;
            while let Some(k) = stack.pop() {
                cells.push(k);
                for (m, _) in self.neighbours(k) {
                    if !seen[m] && filled[m] > smooth[m] {
                        seen[m] = true;
                        stack.push(m);
                    }
                }
            }
            cells.sort_unstable();
            let spill = cells.iter().map(|&k| filled[k]).fold(f32::MIN, f32::most);
            let deepest = cells.iter().map(|&k| filled[k] - smooth[k]).fold(0.0, f32::most);
            let level = spill - LAKE_FREEBOARD;
            let mut clear = true;
            for &k in &cells {
                within_ring(k, &mut |m| clear &= smooth[m] >= self.sea);
            }
            if deepest >= LAKE_DEPTH && level > self.sea + 0.5 && clear {
                hollows.push((level, cells));
            }
        }
        // Their regions: each hollow, then ring by ring about them all, a point to the first lake
        // that reaches it; never the grid's outermost points (the surface is held to the edge
        // there): a region beside them has its edge, and its dam, one in.
        let mut owner = vec![0u32; total];
        let mut regions: Vec<Vec<usize>> = Vec::with_capacity(hollows.len());
        for (l, (_, cells)) in hollows.iter().enumerate() {
            for &k in cells {
                owner[k] = l as u32 + 1;
            }
            regions.push(cells.clone());
        }
        for _ in 0..LAKE_RING {
            for (l, region) in regions.iter_mut().enumerate() {
                let mut grown = Vec::new();
                for &k in region.iter() {
                    for (m, _) in self.neighbours(k) {
                        if owner[m] == 0 && !self.is_edge(m) {
                            owner[m] = l as u32 + 1;
                            grown.push(m);
                        }
                    }
                }
                region.extend(grown);
            }
        }
        // Each region's edge (a point with a neighbour not of it) raised where it is lower than
        // the dam over its lake: a few rounds, as raising a point raises its neighbours' surface.
        for (l, region) in regions.iter_mut().enumerate() {
            region.sort_unstable();
            let target = hollows[l].0 + DAM_ABOVE;
            let edge: Vec<usize> = region.iter().copied().filter(|&k| self.neighbours(k).any(|(m, _)| owner[m] != l as u32 + 1)).collect();
            for _ in 0..6 {
                for &k in &edge {
                    let h = self.smooth_at(k);
                    if h < target {
                        // The surface at a point rises by four ninths of its own point's rise.
                        self.heights[k] += (target - h) * 2.25;
                    }
                }
            }
        }
        hollows.iter().zip(regions).map(|((level, _), region)| Lake { level: *level, cells: region.into_iter().map(|k| k as u32).collect() }).collect()
    }

    /// Ground below the sea's level that no sea reaches (not joined to the edge through ground
    /// below it) raised just above it: the landscape's water is the sea and its rivers.
    fn no_inland_sea(&mut self) {
        let total = self.across * self.across;
        let mut sea = vec![false; total];
        let mut stack: Vec<usize> = (0..total).filter(|&k| self.is_edge(k) && self.is_sea(k)).collect();
        for &k in &stack {
            sea[k] = true;
        }
        while let Some(k) = stack.pop() {
            for (m, _) in self.neighbours(k) {
                if !sea[m] && self.is_sea(m) {
                    sea[m] = true;
                    stack.push(m);
                }
            }
        }
        for (k, &is_ocean) in sea.iter().enumerate() {
            if !is_ocean && self.is_sea(k) {
                self.heights[k] = self.sea + 0.3;
            }
        }
    }
}

/// Each point but the ends moved toward the middle of its neighbours, twice: the grid's steps
/// taken out of a course.
fn smooth(xz: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut a = xz.to_vec();
    for _ in 0..2 {
        let b = a.clone();
        for k in 1..a.len().saturating_sub(1) {
            for c in 0..2 {
                a[k][c] = 0.25 * b[k - 1][c] + 0.5 * b[k][c] + 0.25 * b[k + 1][c];
            }
        }
    }
    a
}

/// Which of `xz`'s points are the fewest that stay within `tolerance` of the line they make, none
/// farther apart than `longest` (Ramer, Douglas and Peucker's, from the ends inward): their places.
fn thin(xz: &[[f32; 2]], tolerance: f32, longest: f32) -> Vec<usize> {
    if xz.len() < 3 {
        return (0..xz.len()).collect();
    }
    let mut keep = vec![false; xz.len()];
    keep[0] = true;
    keep[xz.len() - 1] = true;
    let mut stack = vec![(0, xz.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (p, q) = (xz[a], xz[b]);
        let (dx, dz) = (q[0] - p[0], q[1] - p[1]);
        let len2 = dx * dx + dz * dz;
        let (mut worst, mut at) = (0.0f32, a + 1);
        for (k, r) in xz.iter().enumerate().take(b).skip(a + 1) {
            let t = if len2 > 1e-8 { (((r[0] - p[0]) * dx + (r[1] - p[1]) * dz) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let (ex, ez) = (r[0] - p[0] - dx * t, r[1] - p[1] - dz * t);
            let e = (ex * ex + ez * ez).sqrt();
            if e > worst {
                worst = e;
                at = k;
            }
        }
        if worst > tolerance || len2 > longest * longest {
            keep[at] = true;
            stack.push((a, at));
            stack.push((at, b));
        }
    }
    keep.iter().enumerate().filter(|(_, k)| **k).map(|(i, _)| i).collect()
}

/// Which of the points `xz` (with their levels `level`) are the fewest that stay within
/// `tolerance` across and `level_tolerance` up or down of the line they make, none farther apart
/// than `longest` (as `thin`, the levels read along each stretch).
fn thin_level(xz: &[[f32; 2]], level: &[f32], tolerance: f32, level_tolerance: f32, longest: f32) -> Vec<usize> {
    if xz.len() < 3 {
        return (0..xz.len()).collect();
    }
    let mut keep = vec![false; xz.len()];
    keep[0] = true;
    keep[xz.len() - 1] = true;
    let mut stack = vec![(0, xz.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        if b <= a + 1 {
            continue;
        }
        let (p, q) = (xz[a], xz[b]);
        let (dx, dz) = (q[0] - p[0], q[1] - p[1]);
        let len2 = dx * dx + dz * dz;
        let (mut worst, mut at) = (0.0f32, a + 1);
        for k in a + 1..b {
            let r = xz[k];
            let t = if len2 > 1e-8 { (((r[0] - p[0]) * dx + (r[1] - p[1]) * dz) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let (ex, ez) = (r[0] - p[0] - dx * t, r[1] - p[1] - dz * t);
            let across = (ex * ex + ez * ez).sqrt() / tolerance;
            let up = (level[k] - (level[a] + (level[b] - level[a]) * t)).abs() / level_tolerance;
            let e = across.most(up);
            if e > worst {
                worst = e;
                at = k;
            }
        }
        if worst > 1.0 || len2 > longest * longest {
            keep[at] = true;
            stack.push((a, at));
            stack.push((at, b));
        }
    }
    keep.iter().enumerate().filter(|(_, k)| **k).map(|(i, _)| i).collect()
}

/// Where on the line `points` (`[x, z, y]`) is nearest world `(x, z)`: how far across from it, and
/// that place with the line's level there, read along the stretch (`plateau_sdk::land`'s, the
/// same arithmetic).
pub fn way_nearest(points: &[[f32; 3]], x: f32, z: f32) -> (f32, [f32; 3]) {
    let mut best = (f32::MAX, [x, z, 0.0]);
    for w in points.windows(2) {
        let (a, b) = (w[0], w[1]);
        let (abx, abz) = (b[0] - a[0], b[1] - a[1]);
        let (apx, apz) = (x - a[0], z - a[1]);
        let len2 = abx * abx + abz * abz;
        let t = if len2 > 1e-8 { ((apx * abx + apz * abz) / len2).clamp(0.0, 1.0) } else { 0.0 };
        let (ex, ez) = (apx - abx * t, apz - abz * t);
        let across = (ex * ex + ez * ez).sqrt();
        if across < best.0 {
            best = (across, [a[0] + abx * t, a[1] + abz * t, a[2] + (b[2] - a[2]) * t]);
        }
    }
    best
}

/// The ground at world `(x, z)` with the ways on it, `ground` its height without them: brought to
/// each way's level in turn, wholly across its width and less and less over its shoulder (a
/// smoothstep), the paths before the roads (where they meet, the road's surface is kept), but not
/// built up under a bridge's span (`under_bridges`; cut down to it there, as anywhere), and which
/// way's surface it is on there (a road's over a path's). The same arithmetic as `plateau_sdk::Land::ways_at`.
pub fn ways_surface(ways: &[Way], bridges: &[Bridge], x: f32, z: f32, ground: f32) -> (f32, Option<WayKind>) {
    let mut h = ground;
    let mut on: Option<WayKind> = None;
    // Paths first, then roads: where a path meets a road, the road's surface is kept.
    let order = ways.iter().enumerate().filter(|(_, w)| w.kind == WayKind::Path).chain(ways.iter().enumerate().filter(|(_, w)| w.kind != WayKind::Path));
    for (i, w) in order {
        let half = w.width * 0.5;
        let reach = half + w.kind.shoulder();
        let (across, at) = way_nearest(&w.points, x, z);
        if across >= reach {
            continue;
        }
        let t = ((across - half) / (reach - half)).clamp(0.0, 1.0);
        let weight = 1.0 - t * t * (3.0 - 2.0 * t);
        // Under a bridge the road cuts the ground down to it, but does not build it up.
        let weight = if at[2] < h { weight } else { weight * under_bridges(bridges, i, [at[0], at[1]]) };
        h += (at[2] - h) * weight;
        if across <= half && on.is_none_or(|o| w.kind > o) {
            on = Some(w.kind);
        }
    }
    (h, on)
}

/// The points of `course` whose stretches come into the box `lo`..`hi` (world x and z), with one
/// more either side; at most `MOST_STRETCHES` stretches from the first that comes in.
fn stretches_near(course: &Course, lo: [f32; 2], hi: [f32; 2]) -> Option<std::ops::Range<usize>> {
    points_near(&course.points, course.width * 0.5 + BANK_SLOPE * course.bank + 4.0, lo, hi)
}

/// The same, of any line's `points`, the box made larger by `pad`.
fn points_near(points: &[[f32; 3]], pad: f32, lo: [f32; 2], hi: [f32; 2]) -> Option<std::ops::Range<usize>> {
    let (lo, hi) = ([lo[0] - pad, lo[1] - pad], [hi[0] + pad, hi[1] + pad]);
    let mut first = None;
    let mut last = 0;
    for (k, w) in points.windows(2).enumerate() {
        let (a, b) = (w[0], w[1]);
        let inside = a[0].least(b[0]) <= hi[0] && a[0].most(b[0]) >= lo[0] && a[1].least(b[1]) <= hi[1] && a[1].most(b[1]) >= lo[1];
        if inside {
            first.get_or_insert(k);
            last = k;
        }
    }
    let first = first?;
    let start = first.saturating_sub(1);
    let end = (last + 3).min(points.len()).min(start + MOST_STRETCHES + 1);
    Some(start..end)
}

/// Which lake's region each of `across × across` control points is in (its index and one, or
/// nought), from the lakes' points: refused if a point is held by two.
fn lake_owners(across: usize, lakes: &[Lake]) -> Result<Vec<u32>> {
    let mut owner = vec![0u32; across * across];
    for (l, lake) in lakes.iter().enumerate() {
        for &c in &lake.cells {
            let o = owner.get_mut(c as usize).ok_or_else(|| format_err!("a lake's point {c} outside the landscape"))?;
            if *o != 0 {
                return Err(format_err!("the point {c} in two lakes"));
            }
            *o = l as u32 + 1;
        }
    }
    Ok(owner)
}

/// The lake whose region `(x, z)` is most within, on a grid of control points `spacing` apart from
/// `(west, north)`, `across` along each side, `owner` saying which lake's region each point is in
/// (its index and one, or nought) and `level` each lake's level: its index, level, and how much
/// within (the corners of the cell about it it holds, each weighed as near as it is; a cell no
/// corner of which it holds is not within it). Outside the grid, none. As
/// `plateau_sdk::Land::lake_at`, the same arithmetic.
#[allow(clippy::too_many_arguments)]
pub fn lake_in_cell(x: f32, z: f32, west: f32, north: f32, spacing: f32, across: usize, owner: &dyn Fn(usize) -> u32, level: &dyn Fn(usize) -> f32) -> Option<(usize, f32, f32)> {
    let (u, v) = ((x - west) / spacing, (z - north) / spacing);
    let (fi, fj) = (u.floor(), v.floor());
    if fi < 0.0 || fj < 0.0 || fi >= (across - 1) as f32 || fj >= (across - 1) as f32 {
        return None;
    }
    let (i, j) = (fi as usize, fj as usize);
    let (tx, tz) = (u - fi, v - fj);
    let corners = [(j * across + i, (1.0 - tx) * (1.0 - tz)), (j * across + i + 1, tx * (1.0 - tz)), ((j + 1) * across + i, (1.0 - tx) * tz), ((j + 1) * across + i + 1, tx * tz)];
    let mut best: Option<(u32, f32)> = None;
    for &(k, _) in &corners {
        let o = owner(k);
        if o == 0 || best.is_some_and(|b| b.0 == o) {
            continue;
        }
        let within: f32 = corners.iter().filter(|c| owner(c.0) == o).map(|c| c.1).sum();
        if best.is_none_or(|b| within > b.1 || (within == b.1 && o < b.0)) {
            best = Some((o, within));
        }
    }
    best.map(|(o, within)| (o as usize - 1, level(o as usize - 1), within))
}

/// How far a river's banks run out for each metre they rise (`plateau_sdk::land::BANK_SLOPE`).
pub const BANK_SLOPE: f32 = 2.0;

/// The cell of a smooth surface `(x, z)` is in and how far across it, held to the control points
/// there are (as `plateau_sdk::Land`'s).
fn cell(x: f32, z: f32, west: f32, north: f32, spacing: f32, across: usize) -> (usize, f32, usize, f32) {
    let last = across - 3;
    let along = |v: f32, first: f32| -> (usize, f32) {
        let u = (v - first) / spacing;
        let f = u.floor();
        if f < 1.0 {
            (1, 0.0)
        } else if f > last as f32 - 1.0 {
            (last, if f > last as f32 { 1.0 } else { u - f })
        } else {
            (f as usize, u - f)
        }
    };
    let (i, tx) = along(x, west);
    let (j, tz) = along(z, north);
    (i, tx, j, tz)
}

/// The cubic B-spline's weights (as `plateau_sdk::land::spline_weights`).
pub fn spline_weights(t: f32) -> [f32; 4] {
    let s = 1.0 - t;
    let t2 = t * t;
    let t3 = t2 * t;
    [s * s * s / 6.0, (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0, (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0, t3 / 6.0]
}

/// How fast each weight changes (as `plateau_sdk::land::spline_slopes`).
pub fn spline_slopes(t: f32) -> [f32; 4] {
    let s = 1.0 - t;
    let t2 = t * t;
    [-0.5 * s * s, 1.5 * t2 - 2.0 * t, -1.5 * t2 + t + 0.5, 0.5 * t2]
}

/// The steepest a course's stretch falls, a metre across the ground (its points `[x, y, z]`, `y`
/// its level), as `plateau_sdk::land::steepest_stretch`.
pub fn steepest_stretch(course: &[[f32; 3]]) -> f32 {
    let mut steep: f32 = 0.0;
    for w in course.windows(2) {
        let run = flat(w[0], w[1]);
        if run > 1e-4 {
            steep = steep.most((w[0][1] - w[1][1]) / run);
        }
    }
    steep
}

fn flat(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (dx, dz) = (b[0] - a[0], b[2] - a[2]);
    (dx * dx + dz * dz).sqrt()
}

/// One level along a course (as `plateau_sdk::land::level_slope`): one and a half times how
/// steeply it falls between any two of its points across the ground, four to a stretch.
pub fn level_slope(course: &[[f32; 3]], steepest: f32) -> f32 {
    let mut along = Vec::with_capacity(course.len() * 4);
    for w in course.windows(2) {
        for k in 0..4 {
            let t = k as f32 / 4.0;
            along.push([w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t, w[0][2] + (w[1][2] - w[0][2]) * t]);
        }
    }
    along.push(course[course.len() - 1]);
    let mut fall = 2.0 * steepest;
    for (i, a) in along.iter().enumerate() {
        for b in &along[i + 1..] {
            let run = flat(*a, *b);
            if run > 0.25 {
                fall = fall.most((a[1] - b[1]).abs() / run);
            }
        }
    }
    1.5 * fall
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        let out = self.bytes.get(self.at..self.at + n).ok_or_else(|| format_err!("the landscape ends early"))?;
        self.at += n;
        Ok(out)
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn finite(&mut self) -> Result<f32> {
        let v = self.f32()?;
        if v.is_finite() { Ok(v) } else { Err(format_err!("a landscape's number is {v}")) }
    }
}
