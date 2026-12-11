//! Which chunks a viewer sees (POC_PLAN.md, step 2): the finest about them, coarser further off;
//! and, while some are still being made, which to show instead.
//!
//! Each level is a block of chunks about the viewer, six across and four up, on the next level's
//! grid, so it is three of the next level's chunks across and two up, and lies within its block.
//! Each level leaves out the part of its block the level below fills, so every point near the
//! viewer is in exactly one chunk, and the levels nest without gaps. The finest level's voxel is
//! the power of two at or below a twentieth of the viewer's height; the coarsest (`COARSEST`, 8 m)
//! has a block of about 1.5 km, so a viewer sees about 700 m of ground about them (phase Y; until
//! then the coarsest was half a metre, a block of 96 m: the ground ended about 48 m off, and a
//! forest further off was its crowns in the sky).
//!
//! **Blocks are about the middle of the body**, not the eye: a block's faces lie on the next
//! level's grid, which has a face at every multiple of its width, at the ground's height (y = 0)
//! too. About the eye, once it was more than half a block's height above the ground, the finest
//! level's block ended at the ground: above it one level was drawn, the ground and the feet of
//! walls just below it the next, and between them gaps opened at every foot of a wall. About the
//! middle of the body, the ground under the player lies well within every level's block.
//!
//! **Blocks lag.** A level's block follows the viewer only once they are `LAG` past the middle
//! between two of its places (`Rings`), so walking to and fro about that middle does not swap its
//! chunks to and fro. The finest stays where it was till then; a coarser one, which must leave a
//! chunk to spare about the one within, covers both places till then (`Rings::blocks_about`).
//!
//! **In a hollow only smaller viewers see** (a cave behind a crack too small for a person, a
//! village under a bowl), the viewers of the coarser levels see solid all about the eye, and a
//! solid's surface faces away from whoever is inside it: the far walls and the roof would not be
//! drawn. So the eye is asked at each level's size (`open`), and every level coarser than the last
//! that sees it in the open is asked for a viewer a level finer than that (`Key::capped`).
//!
//! **What is shown never overlaps** (`shown`): a chunk wanted but not yet made is stood in for by
//! the coarser chunk about it, if that is made, or by the finer chunks within it, if those are;
//! never by both, and never with the chunks it is replacing still shown beside it.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use crate::math::Exact;

use crate::chunk::{CELLS, Key, VOXELS_A_HEIGHT, level_size};
use crate::{Region, Result, WIDTH};

/// The coarsest level: voxels of 8 m, chunks of 256 m, a block of 1,536 m about the viewer. Each
/// level coarser than half a metre adds at most 126 chunks (over three joined tiles, the four
/// together 54; over a 7 × 7 world, about 300). An area is asked as the viewer each level is for
/// (`chunk::level_size`, up to `FARTHEST`), so it draws its thin things a voxel thick for it.
pub const COARSEST: i32 = 3;
/// The finest: voxels of a quarter of a millimetre, for the smallest viewer.
pub const FINEST: i32 = -12;
/// How far past the middle between two places of a level's block the viewer goes before it
/// follows them, as a fraction of the way between the places.
pub const LAG: f64 = 0.15;
/// How far below the eye the middle of a body is, as a fraction of its height.
const MIDDLE: f64 = 0.45;
/// How many levels finer a chunk not yet made may be stood in for by the chunks within it.
const FINER_AT_MOST: u32 = 3;

/// The finest level a viewer `size` tall needs: the power of two at or below a twentieth of it
/// (a person's 6 cm, the tiny's half a millimetre).
pub fn finest(size: f32) -> i32 {
    (crate::math::log2(size / VOXELS_A_HEIGHT).floor() as i32).clamp(FINEST, COARSEST)
}

/// How deep in a surface the eye may be, as a fraction of a viewer's height, and still be in the
/// open to them: the roughness the law "sizes agree" allows between a viewer and a smaller one.
const ROUGH: f32 = 0.1;

/// The level whose viewer every coarser level is to be asked for (`Rings::wanted_open`), for a
/// viewer `size` tall with their eye at `eye`: `COARSEST` when every level's viewer sees the eye in
/// the open. Otherwise one finer than the last that does, and no finer than the viewer's own: a
/// hollow that opens to smaller viewers fades in over a factor of two (`View::sees`), one level,
/// so the last level that sees the eye in the open may see the hollow only partly. (Inside the
/// table's bowl, 93% open to a 31 cm viewer, the last 7% of the closed bowl filled its floor 5 cm
/// deep about the houses, and the seam with the finer level gaped.)
pub fn open(area: &mut dyn Region, eye: [f64; 3], size: f32) -> Result<i32> {
    let p = [eye.map(|c| c as f32)];
    let mut out = Vec::new();
    let own = finest(size);
    for level in own + 1..=COARSEST {
        let s = level_size(level);
        area.sample(&p, s, &mut out)?;
        if out[0].distance < -ROUGH * s {
            return Ok((level - 2).max(own));
        }
    }
    Ok(COARSEST)
}

/// Cached tile set shared across `Rings` clones without copying thousands of tile coordinates.
#[derive(Clone, Debug)]
struct TileSet {
    tiles: Vec<[i32; 2]>,
    /// World-space `[min_x, max_x, min_z, max_z]` bounding all tiles.
    bounds: [f64; 4],
    /// If `tiles` forms a complete dense integer rectangle `gx0..=gx1` × `gz0..=gz1` (such as a
    /// landscape or rectangular grid), stores `(gx0, gx1, gz0, gz1)` for O(1) overlap checks.
    rect: Option<(i32, i32, i32, i32)>,
}

impl TileSet {
    fn from_tiles(mut tiles: Vec<[i32; 2]>) -> Self {
        tiles.sort_unstable();
        tiles.dedup();
        if tiles.is_empty() {
            return TileSet {
                tiles,
                bounds: [0.0, WIDTH as f64, 0.0, WIDTH as f64],
                rect: Some((0, 0, 0, 0)),
            };
        }
        let (mut gx0, mut gx1, mut gz0, mut gz1) = (i32::MAX, i32::MIN, i32::MAX, i32::MIN);
        for &[gx, gz] in &tiles {
            gx0 = gx0.min(gx);
            gx1 = gx1.max(gx);
            gz0 = gz0.min(gz);
            gz1 = gz1.max(gz);
        }
        let w = WIDTH as f64;
        let bounds = [gx0 as f64 * w, (gx1 as f64 + 1.0) * w, gz0 as f64 * w, (gz1 as f64 + 1.0) * w];
        let count = (gx1 as i64 - gx0 as i64 + 1) * (gz1 as i64 - gz0 as i64 + 1);
        let rect = if count == tiles.len() as i64 { Some((gx0, gx1, gz0, gz1)) } else { None };
        TileSet { tiles, bounds, rect }
    }

    #[inline]
    fn contains_key(&self, key: Key) -> bool {
        let side = key.side();
        let x0 = key.at[0] as f64 * side;
        let x1 = x0 + side;
        let z0 = key.at[2] as f64 * side;
        let z1 = z0 + side;
        if x1 <= self.bounds[0] || x0 >= self.bounds[1] || z1 <= self.bounds[2] || z0 >= self.bounds[3] {
            return false;
        }
        if self.rect.is_some() {
            return true;
        }
        over_tiles(key, self.as_slice())
    }

    #[inline]
    fn as_slice(&self) -> &[[i32; 2]] {
        if self.tiles.is_empty() { &SINGLE_TILE } else { &self.tiles }
    }
}

/// A level's block, in chunks of the next level: from `[0]` up to `[1]` across (`x`, `z`), and one
/// to each side of `y` up and down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    x: [i32; 2],
    y: i32,
    z: [i32; 2],
}

impl Block {
    /// Whether the next level's chunk at `at` is within it.
    fn holds(self, [x, y, z]: [i32; 3]) -> bool {
        (self.x[0]..self.x[1]).contains(&x) && (self.y - 1..self.y + 1).contains(&y) && (self.z[0]..self.z[1]).contains(&z)
    }
}

/// The blocks about a viewer, remembered from one moment to the next so they can lag.
#[derive(Clone, Debug)]
pub struct Rings {
    /// Each level's, as last wanted.
    blocks: HashMap<i32, Block>,
    /// Grid tiles `(gx, gz)` covered by the world; shared across clones via `Arc`.
    tiles: Arc<TileSet>,
}

impl Default for Rings {
    fn default() -> Self {
        Rings { blocks: HashMap::new(), tiles: Arc::new(TileSet::from_tiles(Vec::new())) }
    }
}

const SINGLE_TILE: [[i32; 2]; 1] = [[0, 0]];

impl Rings {
    /// Rings covering a multi-area atlas grid of 64 m tiles `(gx, gz)`.
    pub fn with_tiles(tiles: Vec<[i32; 2]>) -> Rings {
        Rings { blocks: HashMap::new(), tiles: Arc::new(TileSet::from_tiles(tiles)) }
    }

    /// The grid tiles this ring set covers (defaults to `&[[0, 0]]`).
    pub fn tiles(&self) -> &[[i32; 2]] {
        self.tiles.as_slice()
    }

    /// Each level's current block (cheap comparison for frame-to-frame caching).
    pub fn blocks(&self) -> &HashMap<i32, Block> {
        &self.blocks
    }

    /// Cheap check whether `wanted_open(eye, size, _)` would change any level's block.
    pub fn would_change(&self, eye: [f64; 3], size: f32) -> bool {
        self.blocks_about(eye, size).any(|(level, block)| self.blocks.get(&level) != Some(&block))
    }

    /// Each level's block about a viewer with their eye at `eye`, finest first, given where the
    /// blocks last were.
    ///
    /// The finest follows the viewer, lagging (`LAG`). Every coarser one is nested about the one
    /// within it: at least one full chunk of its own lies between that and its own sides, so chunks
    /// side by side never differ by more than one level (2×). Placed each about the viewer, a finer
    /// block could sit flush against its parent's side, 4× across one face (6.25 cm directly to 25 cm
    /// voxels).
    ///
    /// Three parent chunks wide, a block has one place only that leaves that chunk, so it cannot lag
    /// by staying where it was: on a line of every level's grid (the garden's middle) the finest
    /// block's step moved them all, and a tiny swaying 6 mm there swapped 540 chunks each way, up to
    /// voxels of half a metre. So it lags by growing: what it must cover now is added at once, and
    /// what it covered before is let go only once the viewer is `LAG` past the middle between the
    /// two, four parent chunks wide in between. On a walk that keeps some 4 to 9% more chunks.
    fn blocks_about(&self, eye: [f64; 3], size: f32) -> impl Iterator<Item = (i32, Block)> + '_ {
        let middle_of_body = [eye[0], eye[1] - MIDDLE * size as f64, eye[2]];
        let mut inner: Option<Block> = None;
        (finest(size)..=COARSEST).map(move |level| {
            let between = 2.0 * 2f64.powi(level) * CELLS as f64;
            let ideal = [middle_of_body[0] / between - 1.5, middle_of_body[1] / between, middle_of_body[2] / between - 1.5];
            let last = self.blocks.get(&level);
            let near = |a: usize, at: i32| (ideal[a] - at as f64).abs() <= 0.5 + LAG;
            let follow = |a: usize, was: Option<i32>| was.filter(|&w| near(a, w)).unwrap_or(ideal[a].round() as i32);
            let block = match inner {
                None => {
                    let side = |a: usize, was: Option<[i32; 2]>| {
                        let lo = follow(a, was.map(|w| w[0]));
                        [lo, lo + 3]
                    };
                    Block { x: side(0, last.map(|b| b.x)), y: follow(1, last.map(|b| b.y)), z: side(2, last.map(|b| b.z)) }
                }
                Some(inn) => {
                    let about = |a: usize, inn: [i32; 2], was: Option<[i32; 2]>| {
                        // The fewest of its parent chunks with one of its own to spare on each side.
                        let [mut lo, mut hi] = [(inn[0] - 1).div_euclid(2), (inn[1] + 2).div_euclid(2)];
                        // And the one it covered before that the viewer is not yet clear of.
                        let covered = |at: i32| was.is_some_and(|w| (w[0]..w[1]).contains(&at));
                        if hi - lo == 3 {
                            if covered(lo - 1) && near(a, lo - 1) {
                                lo -= 1;
                            } else if covered(hi) && near(a, hi - 2) {
                                hi += 1;
                            }
                        }
                        [lo, hi]
                    };
                    // Its two places up and down that hold the one within.
                    let (y_lo, y_hi) = (inn.y.div_euclid(2), (inn.y + 1).div_euclid(2));
                    Block {
                        x: about(0, inn.x, last.map(|b| b.x)),
                        y: follow(1, last.map(|b| b.y)).clamp(y_lo, y_hi),
                        z: about(2, inn.z, last.map(|b| b.z)),
                    }
                }
            };
            inner = Some(block);
            (level, block)
        })
    }

    /// Every chunk a viewer with their eye at `eye`, `size` tall, sees, finest first, each level's
    /// block about the middle of their body: only chunks over the world's tiles.
    pub fn wanted(&mut self, eye: [f64; 3], size: f32) -> Vec<Key> {
        self.wanted_open(eye, size, COARSEST)
    }

    /// The same, every level coarser than `open` asked for its viewer (`open`, `Key::capped`):
    /// each level is 6 chunks wide horizontally (3 parent chunks; 8 for a while as it follows the
    /// viewer, `blocks_about`) and 4 chunks tall vertically.
    ///
    /// Where the viewer looks plays no part. The blocks used to be shifted forward along the view,
    /// and turning on the spot moved the lines between levels across what was seen: the garden's
    /// wall went from voxels of 25 cm to 50 cm and back 14 times in a turn of 120° and back, its
    /// coping drawn as a shelf, a chamfer or not at all, and its shadow with it (played by hand,
    /// 2026-11-29).
    pub fn wanted_open(&mut self, eye: [f64; 3], size: f32, open: i32) -> Vec<Key> {
        let blocks: Vec<(i32, Block)> = self.blocks_about(eye, size).collect();
        self.blocks.extend(blocks.iter().copied());
        let tiles = &self.tiles;
        let mut keys = Vec::with_capacity(blocks.len() * 126);
        let mut inner: Option<Block> = None;
        for &(level, b) in &blocks {
            for x in 2 * b.x[0]..2 * b.x[1] {
                for y in 2 * b.y - 2..2 * b.y + 2 {
                    for z in 2 * b.z[0]..2 * b.z[1] {
                        if inner.is_some_and(|m| m.holds([x, y, z])) {
                            continue;
                        }
                        let key = Key::new(level, [x, y, z]).capped(open);
                        if tiles.contains_key(key) {
                            keys.push(key);
                        }
                    }
                }
            }
            inner = Some(b);
        }
        keys
    }

    /// What to show of `wanted` over this ring set's tiles (uses the O(1) tile bounds/rect check).
    pub fn shown(&self, wanted: &[Key], made: &dyn Fn(Key) -> bool) -> (Vec<Key>, usize) {
        shown_with(wanted, &|k| self.tiles.contains_key(k), made)
    }

    /// The space the chunks last wanted fill: the coarsest block, as its lowest and highest
    /// corners (x and z cut to the world's tiles' bounding extent). O(1) via cached tile bounds.
    pub fn reach(&self) -> Option<([f64; 3], [f64; 3])> {
        let b = self.blocks.get(&COARSEST)?;
        let side = 2f64.powi(COARSEST) * CELLS as f64;
        let mut lo = [(2 * b.x[0]) as f64 * side, (2 * b.y - 2) as f64 * side, (2 * b.z[0]) as f64 * side];
        let mut hi = [(2 * b.x[1]) as f64 * side, (2 * b.y + 2) as f64 * side, (2 * b.z[1]) as f64 * side];
        let [min_x, max_x, min_z, max_z] = self.tiles.bounds;
        lo[0] = lo[0].most(min_x);
        hi[0] = hi[0].least(max_x);
        lo[2] = lo[2].most(min_z);
        hi[2] = hi[2].least(max_z);
        Some((lo, hi))
    }
}

/// Every chunk a viewer at `eye`, `size` tall, sees, with no blocks remembered to lag.
pub fn wanted(eye: [f64; 3], size: f32) -> Vec<Key> {
    Rings::default().wanted(eye, size)
}

/// Whether a chunk lies over the default single area `[0, WIDTH] × [0, WIDTH]`.
pub fn over(key: Key) -> bool {
    over_tiles(key, &SINGLE_TILE)
}

/// Whether a chunk overlaps at least one 64 m tile in `tiles` across the ground. A long list (a
/// world on a landscape, every tile of it, phase T) must be sorted: the tiles under the chunk are
/// looked for in it.
pub fn over_tiles(key: Key, tiles: &[[i32; 2]]) -> bool {
    let side = key.side();
    let x0 = key.at[0] as f64 * side;
    let x1 = x0 + side;
    let z0 = key.at[2] as f64 * side;
    let z1 = z0 + side;
    let w = WIDTH as f64;
    let (gx0, gx1, gz0, gz1) = ((x0 / w).floor() as i64, (x1 / w).ceil() as i64, (z0 / w).floor() as i64, (z1 / w).ceil() as i64);
    if tiles.len() > 64 && ((gx1 - gx0) * (gz1 - gz0)) < tiles.len() as i64 {
        return (gx0..gx1).any(|gx| (gz0..gz1).any(|gz| tiles.binary_search(&[gx as i32, gz as i32]).is_ok()));
    }
    tiles.iter().any(|&[gx, gz]| {
        let tx0 = gx as f64 * WIDTH as f64;
        let tz0 = gz as f64 * WIDTH as f64;
        x1 > tx0 && x0 < tx0 + WIDTH as f64 && z1 > tz0 && z0 < tz0 + WIDTH as f64
    })
}

/// What to show of the chunks `wanted` over the single default area `[0, 64] × [0, 64]`.
pub fn shown(wanted: &[Key], made: &dyn Fn(Key) -> bool) -> (Vec<Key>, usize) {
    shown_over(wanted, &SINGLE_TILE, made)
}

/// What to show of the chunks `wanted` over `tiles`, when only those `made` says are made (with a
/// surface or without): chunks that never overlap, filling as much of the wanted space as can be,
/// each wanted chunk not yet made stood in for by the coarser chunk about it or the finer ones
/// within it. With how many wanted chunks have nothing shown in their space.
pub fn shown_over(wanted: &[Key], tiles: &[[i32; 2]], made: &dyn Fn(Key) -> bool) -> (Vec<Key>, usize) {
    shown_with(wanted, &|k| over_tiles(k, tiles), made)
}

fn shown_with(wanted: &[Key], over: &dyn Fn(Key) -> bool, made: &dyn Fn(Key) -> bool) -> (Vec<Key>, usize) {
    let wanted_set: HashSet<Key> = wanted.iter().copied().collect();
    let open = wanted.iter().filter(|k| k.asked < k.level).map(|k| k.asked).min().unwrap_or(COARSEST);
    // Every chunk about a wanted one, up to the coarsest.
    let mut about: HashSet<Key> = HashSet::with_capacity(wanted.len());
    for k in wanted {
        let mut p = *k;
        while p.level < COARSEST {
            p = p.parent().capped(open);
            if !about.insert(p) {
                break;
            }
        }
    }
    let mut roots: Vec<Key> = wanted_set.iter().chain(&about).filter(|k| k.level == COARSEST).copied().collect();
    roots.sort_unstable();
    roots.dedup();
    let look = Look { wanted: &wanted_set, about: &about, over, made, open };
    let (mut shown, mut holes) = (Vec::with_capacity(wanted.len()), 0);
    for root in roots {
        holes += look.show(root, &mut shown);
    }
    (shown, holes)
}

struct Look<'a> {
    wanted: &'a HashSet<Key>,
    about: &'a HashSet<Key>,
    over: &'a dyn Fn(Key) -> bool,
    made: &'a dyn Fn(Key) -> bool,
    /// The level whose viewer every chunk is asked for at most.
    open: i32,
}

impl Look<'_> {
    /// Appends what to show in `key`'s space to `out`, returning how many wanted chunks there have
    /// nothing shown. Uses in-place rollback (`out.truncate`) to avoid per-node heap allocations.
    fn show(&self, key: Key, out: &mut Vec<Key>) -> usize {
        if !(self.over)(key) {
            return 0;
        }
        if self.wanted.contains(&key) {
            let start = out.len();
            if self.finer(key, 0, out) {
                return 0;
            }
            out.truncate(start);
            return 1;
        }
        if !self.about.contains(&key) {
            return 0;
        }
        let start = out.len();
        let mut holes = 0;
        for child in key.children() {
            holes += self.show(child.capped(self.open), out);
        }
        // Not all of it made yet: the coarser chunk instead, if that is.
        if holes > 0 && (self.made)(key) {
            out.truncate(start);
            out.push(key);
            return 0;
        }
        holes
    }

    /// Appends `key` if it is made, or else the finer chunks made within it, a few levels down at
    /// most. Returns `false` if any sub-region has no made chunk (caller truncates `out`).
    fn finer(&self, key: Key, depth: u32, out: &mut Vec<Key>) -> bool {
        if !(self.over)(key) {
            return true;
        }
        if (self.made)(key) {
            out.push(key);
            return true;
        }
        if depth == FINER_AT_MOST {
            return false;
        }
        for child in key.children() {
            if !self.finer(child.capped(self.open), depth + 1, out) {
                return false;
            }
        }
        true
    }
}
