//! What is thin and repeated, scattered over the surface at the viewer's own size (`WORLD_PLAN.md`,
//! phase Q): grass blades, tufts, flowers, as an area declares them (`Region::scatter`, `Scatter`),
//! placed by the engine chunk by chunk about the viewer (`place`), drawn with the chunk, never
//! collided with, carved or saved.
//!
//! - **At the viewer's own size, whatever the ring.** A chunk far off is made at a coarser level,
//!   for a larger viewer (`chunk::Key::size`), but what it scatters is chosen for the viewer it is
//!   made for (`viewer`, their finest level): the tiny's blades stand full height out to where the
//!   chunks end, as they stand at their feet.
//! - **Seeded by place.** Each kind lays a grid over the world, a cell for each one at its density;
//!   each cell's one is at a place in it, turned, tipped and sized as the cell's own numbers say, so
//!   the same on every machine and in every chunk that holds it. It stands on the surface the chunk
//!   found there (each level up that is upward enough, and of a material it grows on as the area
//!   answers it there for the viewer: every level agrees, though a coarse chunk's corners lie a
//!   metre apart and its edge between grass and a path falls elsewhere), so what the
//!   terrain carves away takes it with it, a pit's floor and walls are bare (whatever their
//!   material: freshly dug), and a chunk made again makes it again.
//! - **Fewer further off, never shorter.** Out to `FULL_HEIGHTS` of the viewer's height (or the
//!   thing's, if it is taller) every one is placed; past it, about an eighth as many each time the
//!   ring's distance doubles (`thinned`), so each ring holds about half as many as the last. Which are left is chosen down a tree of the grid's cells, four to one at each
//!   step (`chosen`), so the ones a farther ring keeps are among those a nearer ring keeps: when a
//!   ring comes nearer (its chunks fade from one level to the next) the ones it had stay where they
//!   were, and the others fade in about them, none rising out of the ground.
//! - **Bounded**: at most `MOST_A_CHUNK` in a chunk, and at most `MOST_CELLS` cells of a kind asked
//!   of one (past them it is thinned as if further off).
//!
//! Only IEEE arithmetic and `math`: the same on every machine.

use std::sync::Arc;
use crate::math::Exact;

use crate::chunk::{Key, Mesh, level_size};
use crate::compose::ComposedLog;
use crate::edit::{Edit, Op};
use crate::{Region, Result, Scatter, WIDTH, math};

/// Out to how many of the viewer's heights (or the thing's, if it is taller) every one is placed.
pub const FULL_HEIGHTS: f32 = 16.0;
/// The most placed in one chunk.
pub const MOST_A_CHUNK: usize = 4096;
/// The most cells of a kind one chunk looks at.
const MOST_CELLS: usize = 16_384;
/// Bins along each side of a chunk, for finding the surface under a point.
const BINS: usize = 16;
/// How far above the surface a chunk found (in its voxels) the area is asked what one stands on:
/// out of the ground, where it answers the surface's own material (under it, what lies below the
/// top layer), wherever a coarse chunk's surface runs.
const ASK_ABOVE: f32 = 0.5;

/// One kind, where it grows: its scatter, the square of the world it is for (its area's tile, or a
/// placed landform's bounds), and its seed.
#[derive(Clone, Debug)]
pub struct Kind {
    pub scatter: Arc<Scatter>,
    pub lo: [f32; 2],
    pub hi: [f32; 2],
    pub seed: u64,
    /// How tall one is at most, varied.
    pub height: f32,
    /// The tiles within its square it does not grow in: the wilderness's kinds grow everywhere
    /// but the tiles someone made (phase T).
    pub not_in: Option<Arc<std::collections::BTreeSet<[i32; 2]>>>,
}

/// Every kind a world scatters.
#[derive(Clone, Debug, Default)]
pub struct Scatters {
    pub kinds: Vec<Kind>,
}

impl Scatters {
    /// What the tiles scatter (`Atlas::tile_scatters`), each on its own tile's square, seeded by
    /// `seed`, the tile and the kind's place in its list.
    pub fn of_tiles(tiles: Vec<([i32; 2], Vec<Scatter>)>, seed: u64) -> Scatters {
        let mut kinds = Vec::new();
        for (at, list) in tiles {
            let lo = [at[0] as f32 * WIDTH, at[1] as f32 * WIDTH];
            for (k, scatter) in list.into_iter().enumerate() {
                let height = scatter.height() * (1.0 + scatter.vary);
                let seed = mix(seed ^ mix(at[0] as u64 ^ (at[1] as u64) << 32) ^ mix(k as u64 + 0x5ca7));
                kinds.push(Kind { scatter: Arc::new(scatter), lo, hi: [lo[0] + WIDTH, lo[1] + WIDTH], seed, height, not_in: None });
            }
        }
        Scatters { kinds }
    }

    /// With what the wilderness scatters (its module's `scatter`, phase T) over the square `lo` to
    /// `hi` of the world, but in the tiles someone made (`made`): one kind each, seeded by `seed`
    /// alone, so it runs on unbroken from one wilderness tile to the next.
    pub fn with_wild(mut self, scatters: Vec<Scatter>, made: &[[i32; 2]], lo: [f32; 2], hi: [f32; 2], seed: u64) -> Scatters {
        let made = Arc::new(made.iter().copied().collect::<std::collections::BTreeSet<_>>());
        for (k, scatter) in scatters.into_iter().enumerate() {
            let height = scatter.height() * (1.0 + scatter.vary);
            let seed = mix(seed ^ mix(0x3117_d000 + k as u64));
            self.kinds.push(Kind { scatter: Arc::new(scatter), lo, hi, seed, height, not_in: Some(made.clone()) });
        }
        self
    }

    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }
}

/// One placed: which kind, where its foot is (in the chunk's frame), how it is turned, how large,
/// and how open to the sky the ground under it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub kind: u16,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: f32,
    pub open: f32,
}

/// splitmix64's last steps: a number of its own for each.
pub(crate) fn mix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The number of a grid cell `(i, j)` at `level` of a kind's tree.
fn cell(seed: u64, i: i64, j: i64, level: u32) -> u64 {
    mix(seed ^ mix(i as u64 ^ mix(j as u64 ^ mix(level as u64))))
}

/// A number from 0 to 1 (less than 1) from 24 of `h`'s bits, the `k`th of them.
fn unit(h: u64, k: u32) -> f32 {
    let bits = mix(h ^ k as u64) >> 40;
    bits as f32 / (1u64 << 24) as f32
}

/// The cell of the finest grid that the cell `(i, j)` `k` steps up the tree chooses: down the tree,
/// at each step the one of its four its own number says.
fn chosen(seed: u64, mut i: i64, mut j: i64, k: u32) -> (i64, i64) {
    for level in (1..=k).rev() {
        let q = cell(seed, i, j, level) & 3;
        i = 2 * i + (q & 1) as i64;
        j = 2 * j + (q >> 1) as i64;
    }
    (i, j)
}

/// The surface of a chunk's mesh seen from above, binned, for finding what is under a point.
struct Ground<'a> {
    mesh: &'a Mesh,
    side: f32,
    bins: Vec<Vec<u32>>,
    /// Precomputed upward normal `y` per triangle so `under()` never recomputes cross/sqrt.
    tri_up: Vec<f32>,
}

/// Where the surface is under a point: how high, how upright, of what, how open.
struct Hit {
    y: f32,
    up: f32,
    open: f32,
}

impl Ground<'_> {
    fn of(mesh: &Mesh, side: f32) -> Ground<'_> {
        let mut bins = vec![Vec::new(); BINS * BINS];
        let tris = mesh.indices.as_chunks::<3>().0;
        let mut tri_up = vec![0.0f32; tris.len()];
        let bin = |v: f32| ((v / side * BINS as f32).floor() as i64).clamp(0, BINS as i64 - 1) as usize;
        for (t, tri) in tris.iter().enumerate() {
            let p = tri.map(|i| mesh.positions[i as usize]);
            let n = normal(p);
            tri_up[t] = n[1];
            if n[1] <= 0.0 {
                continue;
            }
            let lo = [p[0][0].least(p[1][0]).least(p[2][0]), p[0][2].least(p[1][2]).least(p[2][2])];
            let hi = [p[0][0].most(p[1][0]).most(p[2][0]), p[0][2].most(p[1][2]).most(p[2][2])];
            if hi[0] < 0.0 || hi[1] < 0.0 || lo[0] >= side || lo[1] >= side {
                continue;
            }
            for bx in bin(lo[0])..=bin(hi[0]) {
                for bz in bin(lo[1])..=bin(hi[1]) {
                    bins[bx * BINS + bz].push(t as u32);
                }
            }
        }
        Ground { mesh, side, bins, tri_up }
    }

    /// Every upward surface over `(x, z)` (the chunk's frame), lowest first, into `hits`.
    fn under_into(&self, x: f32, z: f32, hits: &mut Vec<Hit>) {
        hits.clear();
        let bin = |v: f32| ((v / self.side * BINS as f32).floor() as i64).clamp(0, BINS as i64 - 1) as usize;
        let m = self.mesh;
        let tris = m.indices.as_chunks::<3>().0;
        for &t in &self.bins[bin(x) * BINS + bin(z)] {
            let tri = tris[t as usize];
            let p = tri.map(|i| m.positions[i as usize]);
            // Where `(x, z)` is in the triangle, seen from above.
            let (ax, az, bx, bz, cx, cz) = (p[0][0], p[0][2], p[1][0], p[1][2], p[2][0], p[2][2]);
            let det = (bz - cz) * (ax - cx) + (cx - bx) * (az - cz);
            if det.abs() < 1e-12 {
                continue;
            }
            let w0 = ((bz - cz) * (x - cx) + (cx - bx) * (z - cz)) / det;
            let w1 = ((cz - az) * (x - cx) + (ax - cx) * (z - cz)) / det;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let w = [w0, w1, w2];
            let y = w0 * p[0][1] + w1 * p[1][1] + w2 * p[2][1];
            let open = w[0] * m.open[tri[0] as usize] + w[1] * m.open[tri[1] as usize] + w[2] * m.open[tri[2] as usize];
            if hits.iter().any(|h| (h.y - y).abs() < 1e-6) {
                continue;
            }
            hits.push(Hit { y, up: self.tri_up[t as usize], open });
        }
        if hits.len() > 1 {
            hits.sort_by(|a, b| a.y.total_cmp(&b.y));
        }
    }
}

fn normal(p: [[f32; 3]; 3]) -> [f32; 3] {
    let (u, v) = ([0, 1, 2].map(|a| p[1][a] - p[0][a]), [0, 1, 2].map(|a| p[2][a] - p[0][a]));
    let c = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt().most(1e-20);
    c.map(|x| x / l)
}

fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

/// The height of a viewer whose finest level is `viewer`: the middle of the heights that level is
/// the finest of (from twenty of its voxels to forty).
pub fn viewer_size(viewer: i32) -> f32 {
    level_size(viewer) * std::f32::consts::SQRT_2
}

/// How many times fewer than all a chunk of `key` keeps of a thing `height` tall, for the viewer
/// whose finest level is `viewer`, as steps of four down the tree of cells: none out to
/// `FULL_HEIGHTS` of the viewer's height or the thing's; then about eight times fewer each time
/// the distance of the chunk's ring doubles (a step, then two, by turns), so each ring further off
/// holds about half as many as the one before, each seen half as large.
pub fn thinned(key: Key, viewer: i32, height: f32) -> u32 {
    let ring = key.level - viewer;
    if ring <= 0 {
        return 0;
    }
    // A ring's inner edge is three of the next finer level's chunks from the middle of its block
    // (`rings`: a level's block is six of its chunks wide).
    let inner = 3.0 * 32.0 * 2f32.powi(key.level - 1);
    let full = FULL_HEIGHTS * viewer_size(viewer).most(height);
    let mut k = 0;
    while full * 2f32.powi(k as i32) < inner && k < 16 {
        k += 1;
    }
    3 * k / 2
}

/// The kinds a chunk `key` may hold: the areas' (`scatters`, in their order), then those of the
/// placed landforms of `log` whose bounds reach it, each over its bounds, seeded by its placement.
pub fn kinds_for(scatters: &Scatters, key: Key, log: Option<&ComposedLog>) -> Vec<Kind> {
    let (o, side) = (key.origin().map(|c| c as f32), key.side() as f32);
    let mut kinds: Vec<Kind> = scatters
        .kinds
        .iter()
        .filter(|k| k.hi[0] > o[0] && k.lo[0] < o[0] + side && k.hi[1] > o[2] && k.lo[1] < o[2] + side)
        .cloned()
        .collect();
    let Some(log) = log else { return kinds };
    for e in log.sdf_elements.iter().filter(|e| !e.scatter.is_empty()) {
        let reach = e.world_blend;
        if e.world_hi[0] + reach < o[0] || e.world_lo[0] - reach > o[0] + side || e.world_hi[2] + reach < o[2] || e.world_lo[2] - reach > o[2] + side {
            continue;
        }
        for (k, scatter) in e.scatter.iter().enumerate() {
            let height = scatter.height() * (1.0 + scatter.vary);
            let seed = mix(e.placed.seed ^ mix(e.placed.id as u64) ^ mix(k as u64 + 0xe1e));
            let (lo, hi) = ([e.world_lo[0] - reach, e.world_lo[2] - reach], [e.world_hi[0] + reach, e.world_hi[2] + reach]);
            kinds.push(Kind { scatter: Arc::new(scatter.clone()), lo, hi, seed, height, not_in: None });
        }
    }
    kinds
}

/// One kind's placed things over a chunk at `origin`, `side` metres, `k` steps down its tree, each
/// paired with its finest-grid cell `(i, j)` so further thinning never re-samples the area.
#[allow(clippy::too_many_arguments)]
fn place_kind(kind: &Kind, n: usize, k: u32, fine: f32, origin: [f32; 3], side: f32, s: &Scatter, ground: &Ground<'_>, bare: &dyn Fn([f32; 3]) -> bool) -> Vec<((i64, i64), Placed)> {
    let mut out = Vec::new();
    let mut hits = Vec::with_capacity(4);
    let coarse = fine * 2f32.powi(k as i32);
    let first = [(origin[0] / coarse).floor() as i64, (origin[2] / coarse).floor() as i64];
    let last = [((origin[0] + side) / coarse).floor() as i64, ((origin[2] + side) / coarse).floor() as i64];
    for ci in first[0]..=last[0] {
        for cj in first[1]..=last[1] {
            let (i, j) = chosen(kind.seed, ci, cj, k);
            let h = cell(kind.seed, i, j, 0);
            let x = (i as f32 + 0.1 + 0.8 * unit(h, 0)) * fine;
            let z = (j as f32 + 0.1 + 0.8 * unit(h, 1)) * fine;
            if x < origin[0] || x >= origin[0] + side || z < origin[2] || z >= origin[2] + side {
                continue;
            }
            if x < kind.lo[0] || x >= kind.hi[0] || z < kind.lo[1] || z >= kind.hi[1] {
                continue;
            }
            if let Some(made) = &kind.not_in
                && made.contains(&[(x / WIDTH).floor() as i32, (z / WIDTH).floor() as i32])
            {
                continue;
            }
            let (lx, lz) = (x - origin[0], z - origin[2]);
            ground.under_into(lx, lz, &mut hits);
            for hit in &hits {
                if hit.y < 0.0 || hit.y >= side || hit.up < s.upright || bare([x, origin[1] + hit.y, z]) {
                    continue;
                }
                let yaw = unit(h, 2) * std::f32::consts::TAU;
                let tip = unit(h, 3) * s.lean;
                let way = unit(h, 4) * std::f32::consts::TAU;
                let q_yaw = [0.0, math::sin(0.5 * yaw), 0.0, math::cos(0.5 * yaw)];
                let (st, ct) = (math::sin(0.5 * tip), math::cos(0.5 * tip));
                let q_tip = [math::cos(way) * st, 0.0, math::sin(way) * st, ct];
                let scale = 1.0 + s.vary * (2.0 * unit(h, 5) - 1.0);
                out.push(((i, j), Placed { kind: n as u16, pos: [lx, hit.y, lz], rot: quat_mul(q_tip, q_yaw), scale, open: hit.open }));
            }
        }
    }
    out
}

/// What `kinds` (`kinds_for`) place on the chunk `key`'s surface `mesh` (in the chunk's frame,
/// before it is simplified or skirted), for the viewer whose finest level is `viewer`: nowhere the
/// terrain was carved (`carves`, the world's edits: a dug pit's floor is bare earth, whatever its
/// material). Each `Placed::kind` is its place in `kinds`.
pub fn place(area: &mut dyn Region, kinds: &[Kind], key: Key, viewer: i32, mesh: &Mesh, carves: &[Edit]) -> Result<Vec<Placed>> {
    place_counted(area, kinds, key, viewer, mesh, carves).map(|(placed, _)| placed)
}

/// `place`, also returning how many points it asked `area`.
pub(crate) fn place_counted(area: &mut dyn Region, kinds: &[Kind], key: Key, viewer: i32, mesh: &Mesh, carves: &[Edit]) -> Result<(Vec<Placed>, usize)> {
    let _span = tracing::info_span!("chunk_scatter").entered();
    let mut out = Vec::new();
    let mut samples = 0usize;
    if kinds.is_empty() || mesh.indices.is_empty() {
        return Ok((out, samples));
    }
    let size = viewer_size(viewer).clamp(crate::SMALLEST, crate::FARTHEST);
    let origin = key.origin().map(|c| c as f32);
    let side = key.side() as f32;
    let voxel = key.voxel() as f32;
    let ground = Ground::of(mesh, side);
    // The carves that reach the chunk; a point on what one carved (within a voxel of it) is bare.
    let carved: Vec<&Edit> = carves.iter().filter(|e| e.op == Op::Carve && e.affects_chunk(key, viewer)).collect();
    let bare_within = voxel;
    let bare = |p: [f32; 3]| carved.iter().any(|e| e.distance(p) <= bare_within);
    // Start just above the surface found so nearby overhangs, trunks or boulders do not hijack the
    // nearest surface; only points whose coarse triangle dipped underground are lifted out of it
    // (at most `ASK_ABOVE * voxel`), so `deeper()` answers the surface material rather than soil.
    let eps = (0.02 * size).most(0.005).least(0.25 * voxel);
    let max_lift = ASK_ABOVE * voxel;
    let mut answers = Vec::new();
    for (n, kind) in kinds.iter().enumerate() {
        let s = &*kind.scatter;
        if size < s.seen[0] || size > s.seen[1] {
            continue;
        }
        // Not this chunk's, if its tile's square misses it.
        if kind.hi[0] <= origin[0] || kind.lo[0] >= origin[0] + side || kind.hi[1] <= origin[2] || kind.lo[1] >= origin[2] + side {
            continue;
        }
        let fine = 1.0 / s.density.sqrt();
        let mut k = thinned(key, viewer, kind.height);
        while ((side / (fine * 2f32.powi(k as i32))).ceil() as usize + 1).pow(2) > MOST_CELLS {
            k += 1;
        }
        let mut placed = place_kind(kind, n, k, fine, origin, side, s, &ground, &bare);
        if placed.is_empty() {
            continue;
        }
        // On what it grows on, as the area answers there for the viewer (batched via `chunk::sample`).
        let at: Vec<[f32; 3]> = placed.iter().map(|(_, p)| [origin[0] + p.pos[0], origin[1] + p.pos[1] + eps, origin[2] + p.pos[2]]).collect();
        crate::chunk::sample(area, &at, size, &mut answers)?;
        samples += at.len();
        let mut lift = vec![eps; placed.len()];
        for _ in 0..2 {
            let under: Vec<usize> = (0..placed.len()).filter(|&i| answers[i].distance <= 0.0 && lift[i] < max_lift).collect();
            if under.is_empty() {
                break;
            }
            let retry: Vec<[f32; 3]> = under
                .iter()
                .map(|&i| {
                    let step = (-answers[i].distance * 1.5).most(0.1 * voxel) + eps;
                    lift[i] = (lift[i] + step).least(max_lift);
                    let p = &placed[i].1.pos;
                    [origin[0] + p[0], origin[1] + p[1] + lift[i], origin[2] + p[2]]
                })
                .collect();
            let mut re = Vec::new();
            crate::chunk::sample(area, &retry, size, &mut re)?;
            samples += retry.len();
            for (j, &i) in under.iter().enumerate() {
                answers[i] = re[j];
            }
        }
        let mut grows = answers.iter().map(|a| s.grows_on(a.material));
        placed.retain(|_| grows.next().unwrap_or(false));
        // More than the chunk may hold: thinned further down the quadtree from what was already
        // sampled (a strict subset of the cells at `k`), never re-sampling the area and never cut
        // off at one side of the chunk.
        while out.len() + placed.len() > MOST_A_CHUNK && k < 24 {
            k += 1;
            let step = 1i64 << k;
            placed.retain(|&((i, j), _)| chosen(kind.seed, i.div_euclid(step), j.div_euclid(step), k) == (i, j));
        }
        out.extend(placed.into_iter().map(|(_, p)| p).take(MOST_A_CHUNK - out.len()));
        if out.len() >= MOST_A_CHUNK {
            return Ok((out, samples));
        }
    }
    Ok((out, samples))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::Mesh;
    use crate::{Material, MeshData, Vertex};

    /// Grass everywhere, as an area answers it.
    struct Lawn;

    impl Region for Lawn {
        fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<crate::Answer>) -> Result<()> {
            out.clear();
            out.extend(points.iter().map(|p| crate::Answer::new(p[1], Material::Grass)));
            Ok(())
        }

        fn describe(&mut self) -> Result<crate::Description> {
            unreachable!()
        }
    }

    /// A flat square of grass filling the chunk `key`, `y` up in its frame.
    fn lawn(key: Key, y: f32) -> Mesh {
        let s = key.side() as f32;
        Mesh {
            positions: vec![[0.0, y, 0.0], [s, y, 0.0], [s, y, s], [0.0, y, s]],
            normals: vec![[0.0, 1.0, 0.0]; 4],
            materials: vec![Material::Grass; 4],
            open: vec![1.0; 4],
            indices: vec![0, 2, 1, 0, 3, 2],
        }
    }

    fn blade() -> Scatter {
        let v = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], material: Material::Grass, tint: [90, 160, 70] };
        Scatter {
            mesh: MeshData { vertices: vec![v(-0.001, 0.0), v(0.001, 0.0), v(0.0, 0.01)], indices: vec![0, 1, 2], fastened: Vec::new() },
            density: 40_000.0,
            on: 1 << Material::Grass as u32,
            upright: 0.5,
            seen: [0.001, 10.0],
            lean: 0.0,
            vary: 0.0,
            sway: 0.0,
        }
    }

    #[test]
    fn a_chunk_over_its_most_is_thinned_evenly_not_cut_off_at_one_side() {
        // The finest level's chunk, as dense as a kind may be: far more cells than a chunk holds.
        let key = Key::new(-6, [0, 0, 0]);
        let side = key.side() as f32;
        let kinds = vec![Kind { scatter: Arc::new(blade()), lo: [-1e3; 2], hi: [1e3; 2], seed: 9, height: 0.01, not_in: None }];
        let mesh = lawn(key, 0.5 * side);
        let placed = place(&mut Lawn, &kinds, key, key.level, &mesh, &[]).unwrap();
        assert!(!placed.is_empty() && placed.len() <= MOST_A_CHUNK, "{}", placed.len());
        // Every quarter of the chunk has its share (a cut-off fills from one corner).
        let mut quarters = [0usize; 4];
        for p in &placed {
            quarters[(p.pos[0] >= 0.5 * side) as usize + 2 * (p.pos[2] >= 0.5 * side) as usize] += 1;
        }
        let least = *quarters.iter().min().unwrap() as f32;
        let most = *quarters.iter().max().unwrap() as f32;
        assert!(least > 0.6 * most, "quarters {quarters:?}");
    }

    #[test]
    fn thinning_over_most_a_chunk_samples_once_in_batches_and_clamps_viewer_size() {
        struct CountingLawn {
            calls: usize,
            points: usize,
            max_batch: usize,
        }
        impl Region for CountingLawn {
            fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<crate::Answer>) -> Result<()> {
                assert!((crate::SMALLEST..=crate::FARTHEST).contains(&size), "unclamped size {size}");
                self.calls += 1;
                self.points += points.len();
                self.max_batch = self.max_batch.max(points.len());
                out.clear();
                out.extend(points.iter().map(|p| crate::Answer::new(p[1] - 0.25, Material::Grass)));
                Ok(())
            }
            fn describe(&mut self) -> Result<crate::Description> {
                unreachable!()
            }
        }
        let key = Key::new(-6, [0, 0, 0]);
        let side = key.side() as f32;
        let kinds = vec![Kind { scatter: Arc::new(blade()), lo: [-1e3; 2], hi: [1e3; 2], seed: 9, height: 0.01, not_in: None }];
        let mesh = lawn(key, 0.5 * side);
        let mut area = CountingLawn { calls: 0, points: 0, max_batch: 0 };
        let (placed, counted) = place_counted(&mut area, &kinds, key, key.level, &mesh, &[]).unwrap();
        assert!(!placed.is_empty() && placed.len() <= MOST_A_CHUNK);
        assert_eq!(counted, area.points);
        assert!(area.max_batch <= 4096, "batched to <= 4096, got {}", area.max_batch);
        // Before thinning reused the initial sample, 10k cells + 2.5k re-sampled > 12.5k points;
        // now each initial candidate is sampled at most once (all above surface).
        assert!(area.points <= MOST_CELLS, "sampled {} points (expected <= {MOST_CELLS})", area.points);
        // Coarse viewer whose `level_size(viewer) * SQRT_2 > FARTHEST` still clamps safely.
        let mut wide = blade();
        wide.seen = [0.001, 200.0];
        let kinds_far = vec![Kind { scatter: Arc::new(wide), lo: [-1e3; 2], hi: [1e3; 2], seed: 9, height: 0.01, not_in: None }];
        let far_key = Key::new(3, [0, 0, 0]);
        let far_mesh = lawn(far_key, 0.5 * far_key.side() as f32);
        let mut far_area = CountingLawn { calls: 0, points: 0, max_batch: 0 };
        place_counted(&mut far_area, &kinds_far, far_key, 3, &far_mesh, &[]).unwrap();
    }

    #[test]
    fn grass_under_an_overhang_and_beside_a_boulder_stays_on_coarse_chunks() {
        // Flat grass at y = 0 (with Soil below y = -0.02, mimicking `deeper()`), a Leaf canopy at
        // y = 0.65 over x in [4, 12], and a Stone wall/boulder at x = 16. On a coarse chunk
        // (voxel = 1 m), blindly sampling at `y + 0.5 * voxel` hit the canopy/boulder instead of
        // the grass; starting just above the surface and lifting only underground hits keeps grass.
        struct UnderCanopy;
        impl Region for UnderCanopy {
            fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<crate::Answer>) -> Result<()> {
                out.clear();
                for &p in points {
                    let ground_mat = if p[1] < -0.02 { Material::Soil } else { Material::Grass };
                    let mut best = crate::Answer::new(p[1], ground_mat);
                    // Canopy slab 0.65 m above ground over x in [4, 12], z in [4, 12].
                    let cx = (p[0] - 8.0).abs() - 4.0;
                    let cz = (p[2] - 8.0).abs() - 4.0;
                    let cy = (p[1] - 0.85).abs() - 0.2;
                    let canopy = cx.most(cy).most(cz);
                    if canopy < best.distance {
                        best = crate::Answer::new(canopy, Material::Leaf);
                    }
                    // Stone wall along x = 16.0 (face at x = 15.4), z in [2, 30], height 1.2 m.
                    let wx = (p[0] - 16.0).abs() - 0.6;
                    let wy = (p[1] - 0.6).abs() - 0.6;
                    let wz = (p[2] - 16.0).abs() - 14.0;
                    let wall = wx.most(wy).most(wz);
                    if wall < best.distance {
                        best = crate::Answer::new(wall, Material::Stone);
                    }
                    out.push(best);
                }
                Ok(())
            }
            fn describe(&mut self) -> Result<crate::Description> {
                unreachable!()
            }
        }
        let mut tussock = blade();
        tussock.density = 16.0;
        let kinds = vec![Kind { scatter: Arc::new(tussock), lo: [-1e3; 2], hi: [1e3; 2], seed: 3, height: 0.2, not_in: None }];
        let key = Key::new(0, [0, 0, 0]);
        // Test both exact surface height (y = 0.0) and a coarse mesh dipped into Soil (y = -0.15).
        for mesh_y in [0.0f32, -0.15] {
            let mesh = lawn(key, mesh_y.most(0.0));
            let placed = if mesh_y < 0.0 {
                // Shift chunk origin down by 1 m so local y = 31.85 corresponds to world y = -0.15.
                let shifted_key = Key::new(0, [0, -1, 0]);
                let shifted_mesh = lawn(shifted_key, shifted_key.side() as f32 + mesh_y);
                place(&mut UnderCanopy, &kinds, shifted_key, -4, &shifted_mesh, &[]).unwrap()
            } else {
                place(&mut UnderCanopy, &kinds, key, -4, &mesh, &[]).unwrap()
            };
            let under_canopy = placed.iter().filter(|p| p.pos[0] > 4.5 && p.pos[0] < 11.5 && p.pos[2] > 4.5 && p.pos[2] < 11.5).count();
            assert!(under_canopy > 0, "grass under canopy vanished at mesh_y={mesh_y}");
            // Strip 0.1–0.4 m from the wall face at x = 15.4: closer to the wall than 0.5 m,
            // so blindly lifting by `0.5 * voxel` returns Stone instead of Grass.
            let beside_wall = placed.iter().filter(|p| p.pos[0] > 15.0 && p.pos[0] < 15.3 && p.pos[2] > 3.0 && p.pos[2] < 29.0).count();
            assert!(beside_wall > 0, "grass beside wall vanished at mesh_y={mesh_y}");
        }
    }
}
