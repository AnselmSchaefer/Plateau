//! Chunks of an area's surface (POC_PLAN.md, step 2, "Meshing"): surface nets over a cube of
//! `CELLS` cells a side, asked of the area at the size the chunk's voxel is detail for.
//!
//! - **Levels.** A chunk's voxel is a power of two metres (`Key::level`), so the grids of every
//!   level line up: a chunk is eight of the level below it. It is asked for the viewer twenty
//!   voxels tall (`Key::size`), the one whose detail it is near them, so the same chunk serves any
//!   viewer who needs that level, and what is far off is asked only coarsely. Except in a hollow
//!   only smaller viewers see (the tiny in a cave): there the larger viewers of the coarser levels
//!   would see solid all about the eye, so those levels are asked for a smaller one (`Key::asked`,
//!   `rings::open`).
//! - **No seams within a level.** Each chunk asks one cell beyond its own on every side, makes the
//!   vertices of the cells along its edges as its neighbours make them, and makes the quads only of
//!   the grid edges it owns (those whose first corner is its own): neighbours meet exactly.
//! - **Seams between levels hidden by skirts and a recessed collar**: every edge the mesh ends at
//!   is hung with a strip two voxels deep into the solid (closing step seams), and a 1-cell border
//!   collar extends past every face recessed slightly into the solid (invisible behind same-level
//!   neighbours, while sealing holes where a rough surface grazes a level boundary plane).
//! - **Only near the surface.** A distance says nothing is nearer than it (it is never too long),
//!   so a block of corners whose middle is further from any surface than its corners are from the
//!   middle is all inside or all outside, and is not asked: first the chunk, then its eighths, down
//!   to blocks of four corners. The surface is two-dimensional and the chunk three, so most of a
//!   chunk is never asked.

use crate::spent::Spent;
use crate::{FARTHEST, Material, Region, Result, SMALLEST};
use crate::math::Exact;

/// Cells along each side of a chunk.
pub const CELLS: usize = 32;
/// Corners along each side asked: the chunk's own, one beyond its low faces, and two beyond its
/// high faces (grid coordinates -1 to `CELLS + 1`), so a 1-cell recessed collar can extend past
/// every face to close grazing seams between levels.
const CORNERS: usize = CELLS + 3;
/// Cells along each side that may get a vertex: -1 to `CELLS` (the chunk's own plus one on each
/// side).
const NET: usize = CELLS + 2;
/// How deep into the solid the 1-cell overlap collar sits, in voxels: deep enough never to fight
/// a same-level neighbour's surface, shallow enough not to poke through thin walls.
const COLLAR_RECESS: f32 = 0.35;
/// The smallest block of corners the coarse pass proves empty or full before asking every corner.
const SMALLEST_BLOCK: usize = 4;
/// Points asked down each end of a skirt for where the solid beneath it is deepest (`skirt`).
const SKIRT_STEPS: usize = 8;
/// A voxel is a twentieth of the height of the viewer the chunk is asked for (POC_PLAN.md,
/// "Detail per size").
pub const VOXELS_A_HEIGHT: f32 = 20.0;

/// Where a chunk is: its level (its voxel is `2^level` metres) and its place on that level's grid;
/// and the level whose viewer it is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    pub level: i32,
    pub at: [i32; 3],
    /// Its own level, or a finer one, when the viewer is in a hollow that the viewer of its own
    /// level does not see (`capped`).
    pub asked: i32,
}

impl Key {
    /// The chunk at `at` on the grid of `level`, asked for its own level's viewer.
    pub fn new(level: i32, at: [i32; 3]) -> Key {
        Key { level, at, asked: level }
    }

    /// The same chunk asked for no larger a viewer than level `open`'s.
    pub fn capped(self, open: i32) -> Key {
        Key { asked: self.level.min(open), ..self }
    }

    /// A voxel's width, in metres: a power of two, so every level's grid lines up with the next.
    pub fn voxel(self) -> f64 {
        2f64.powi(self.level)
    }

    /// The chunk's side, in metres.
    pub fn side(self) -> f64 {
        self.voxel() * CELLS as f64
    }

    /// Its corner nearest the area's origin.
    pub fn origin(self) -> [f64; 3] {
        let side = self.side();
        self.at.map(|i| i as f64 * side)
    }

    pub fn middle(self) -> [f64; 3] {
        let (o, half) = (self.origin(), self.side() * 0.5);
        o.map(|c| c + half)
    }

    /// The chunk of the next level up that holds this one, asked for its own level's viewer.
    pub fn parent(self) -> Key {
        Key::new(self.level + 1, self.at.map(|i| i.div_euclid(2)))
    }

    /// The eight chunks of the next level down within this one, asked for their own level's viewer.
    pub fn children(self) -> [Key; 8] {
        std::array::from_fn(|k| Key::new(self.level - 1, [0, 1, 2].map(|a| self.at[a] * 2 + (k as i32 >> a & 1))))
    }

    /// The viewer the chunk is asked for: twenty voxels of level `asked` tall, within the sizes an
    /// area is asked at.
    pub fn size(self) -> f32 {
        level_size(self.asked)
    }
}

/// The viewer the chunks of `level` are asked for: twenty of its voxels tall, within the sizes an
/// area is asked at (`0.12.0`: up to `FARTHEST`, as the viewer it is, so an area draws its thin
/// things a voxel thick for it; it was at most `LARGEST`, and a trunk fell between the corners of
/// voxels of a metre).
pub fn level_size(level: i32) -> f32 {
    (2f32.powi(level) * VOXELS_A_HEIGHT).clamp(SMALLEST, FARTHEST)
}

/// A chunk's surface: positions relative to its origin, normals pointing out of the solid, each
/// vertex's material and how open it is to the sky (1 in the open, less in hollows and corners).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub materials: Vec<Material>,
    pub open: Vec<f32>,
    pub indices: Vec<u32>,
}

/// A chunk made: its surface, if it has one, and how many points the area was asked.
#[derive(Clone, Debug)]
pub struct Made {
    pub mesh: Option<Mesh>,
    /// What is scattered over it (`scatter::place`), in its frame, and the kinds each is one of
    /// (`Placed::kind`): empty unless asked for.
    pub scattered: Vec<crate::scatter::Placed>,
    pub scatter_kinds: Vec<crate::scatter::Kind>,
    pub samples: usize,
    /// Where its time went (`spent`): asking the area, the edits and the elements (as `Composed`
    /// counts them; all `area` for any other region), and meshing.
    pub spent: Spent,
}

/// How a chunk is made: the coarse pass and skirts can be turned off, to compare; and the level of
/// the viewer it is shaded for (`shade`; its own asked level if `None`).
#[derive(Clone, Copy, Debug)]
pub struct Making {
    pub coarse: bool,
    pub skirts: bool,
    pub shading: bool,
    pub shade: Option<i32>,
    /// Whether flat stretches are drawn with fewer triangles (`simplify`).
    pub simplify: bool,
}

impl Default for Making {
    fn default() -> Self {
        Making { coarse: true, skirts: true, shading: true, shade: None, simplify: true }
    }
}

/// The chunk `key` of `area`, made as `Making::default()`.
pub fn make(area: &mut dyn Region, key: Key) -> Result<Made> {
    let _span = tracing::info_span!("chunk", level = key.level).entered();
    make_with(area, key, Making::default())
}

/// The chunk `key` of `area`, shaded for the viewer whose finest level is `viewer` (`shade`): every
/// level a viewer sees is shaded alike.
pub fn make_for(area: &mut dyn Region, key: Key, viewer: i32) -> Result<Made> {
    let _span = tracing::info_span!("chunk", level = key.level).entered();
    make_with(area, key, Making { shade: Some(viewer), ..Making::default() })
}

/// The chunk `key` of `area`, shaded for the viewer whose finest level is `viewer`, with what
/// `scatters` and the landforms placed in `log` scatter on it for that viewer, but where `log`'s
/// edits dug (`scatter::place`, `WORLD_PLAN.md` phase Q).
pub fn make_scattered(area: &mut dyn Region, key: Key, viewer: i32, scatters: &crate::scatter::Scatters, log: Option<&crate::compose::ComposedLog>) -> Result<Made> {
    let _span = tracing::info_span!("chunk", level = key.level).entered();
    let started = std::time::Instant::now();
    crate::spent::take();
    let kinds = crate::scatter::kinds_for(scatters, key, log);
    let carves = log.map_or(&[][..], |l| l.edits.edits());
    let mut made = make_timed(area, key, Making { shade: Some(viewer), ..Making::default() }, Some((&kinds, viewer, carves)))?;
    made.scatter_kinds = kinds;
    let mut spent = crate::spent::take();
    spent.meshing = started.elapsed().saturating_sub(spent.area + spent.edits + spent.elements);
    made.spent = spent;
    Ok(made)
}

pub fn make_with(area: &mut dyn Region, key: Key, making: Making) -> Result<Made> {
    let started = std::time::Instant::now();
    crate::spent::take();
    let mut made = make_timed(area, key, making, None)?;
    // A region that is not `Composed` does not tell its asking apart: it counts as meshing.
    let mut spent = crate::spent::take();
    spent.meshing = started.elapsed().saturating_sub(spent.area + spent.edits + spent.elements);
    made.spent = spent;
    Ok(made)
}

fn make_timed(area: &mut dyn Region, key: Key, making: Making, scatter: Option<(&[crate::scatter::Kind], i32, &[crate::edit::Edit])>) -> Result<Made> {
    let size = key.size();
    let origin = key.origin();
    let voxel = key.voxel();
    let point = |g: [f64; 3]| -> [f32; 3] { [0, 1, 2].map(|a| (origin[a] + g[a] * voxel) as f32) };
    // Grid coordinate of corner `i` along an axis is `i - 1`.
    let corner_point = |i: [usize; 3]| point(i.map(|c| c as f64 - 1.0));
    let index = |i: [usize; 3]| (i[0] * CORNERS + i[1]) * CORNERS + i[2];
    let mut distance = vec![0f32; CORNERS * CORNERS * CORNERS];
    let mut material = vec![Material::Soil; CORNERS * CORNERS * CORNERS];
    let mut samples = 0;
    let mut out = Vec::new();

    // Each stage its own span, so a trace shows an action's sampling apart from its meshing.
    let sampling = tracing::info_span!("chunk_sample").entered();
    // The corners to ask one by one, after the coarse pass has set aside the blocks it proves.
    let mut ask: Vec<[usize; 3]> = Vec::new();
    if making.coarse {
        let mut blocks = vec![([0usize; 3], [CORNERS; 3])];
        while !blocks.is_empty() {
            let middles: Vec<[f32; 3]> =
                blocks.iter().map(|(lo, hi)| point([0, 1, 2].map(|a| (lo[a] + hi[a] - 1) as f64 * 0.5 - 1.0))).collect();
            sample(area, &middles, size, &mut out)?;
            samples += middles.len();
            let mut finer = Vec::new();
            for (k, &(lo, hi)) in blocks.iter().enumerate() {
                // What is drawn (`Answer::drawn`): the water's top, where it is over the bed.
                let d = out[k].drawn();
                let half = [0, 1, 2].map(|a| (hi[a] - 1 - lo[a]) as f64 * 0.5);
                let reach = (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt() * voxel;
                // Proved all one side, and a little beyond (a cell's diagonal is enough for distances
                // never too long; two cells allow for an area whose distances are a little too long
                // in places), so no cell with a corner here is crossed.
                if (d.abs() as f64) > reach + 2.0 * voxel {
                    let fill = d.signum() * (d.abs() - reach as f32);
                    for x in lo[0]..hi[0] {
                        for y in lo[1]..hi[1] {
                            for z in lo[2]..hi[2] {
                                distance[index([x, y, z])] = fill;
                                material[index([x, y, z])] = out[k].material;
                            }
                        }
                    }
                } else if (0..3).any(|a| hi[a] - lo[a] > SMALLEST_BLOCK) {
                    let mid = [0, 1, 2].map(|a| lo[a] + (hi[a] - lo[a]).div_ceil(2));
                    for octant in 0..8 {
                        let pick = |a: usize| if octant >> a & 1 == 0 { (lo[a], mid[a]) } else { (mid[a], hi[a]) };
                        let (x, y, z) = (pick(0), pick(1), pick(2));
                        if x.0 < x.1 && y.0 < y.1 && z.0 < z.1 {
                            finer.push(([x.0, y.0, z.0], [x.1, y.1, z.1]));
                        }
                    }
                } else {
                    for x in lo[0]..hi[0] {
                        for y in lo[1]..hi[1] {
                            for z in lo[2]..hi[2] {
                                ask.push([x, y, z]);
                            }
                        }
                    }
                }
            }
            blocks = finer;
        }
    } else {
        for x in 0..CORNERS {
            for y in 0..CORNERS {
                for z in 0..CORNERS {
                    ask.push([x, y, z]);
                }
            }
        }
    }
    let points: Vec<[f32; 3]> = ask.iter().map(|&i| corner_point(i)).collect();
    sample(area, &points, size, &mut out)?;
    samples += points.len();
    for (k, &i) in ask.iter().enumerate() {
        distance[index(i)] = out[k].drawn();
        material[index(i)] = out[k].material;
    }
    drop(sampling);

    let meshing = tracing::info_span!("chunk_mesh").entered();
    let (mut mesh, slopes, mut collar) = net(&distance, &material, voxel as f32, making.skirts);
    drop(meshing);
    if mesh.indices.is_empty() && collar.is_empty() {
        return Ok(Made { mesh: None, scattered: Vec::new(), scatter_kinds: Vec::new(), samples, spent: Spent::default() });
    }
    let shading = tracing::info_span!("chunk_shade").entered();
    let (asked, to_surface) = surface_materials(area, &mut mesh, &slopes, origin, size, voxel as f32)?;
    samples += asked;
    if making.shading {
        let reach = (SHADE_REACH * level_size(making.shade.unwrap_or(key.asked))).most(SHADE_VOXELS * voxel as f32);
        samples += shade(area, &mut mesh, &slopes, &to_surface, origin, size, reach)?;
    }
    drop(shading);
    // What is scattered stands on the surface as it was found, before it is simplified or skirted.
    let scattered = match scatter {
        Some((kinds, viewer, carves)) => crate::scatter::place(kinds, key, viewer, &mesh, carves),
        None => Vec::new(),
    };
    if making.simplify {
        let _span = tracing::info_span!("chunk_simplify").entered();
        simplify(&mut mesh, &mut collar, voxel as f32);
    }
    if making.skirts {
        let _span = tracing::info_span!("chunk_skirt").entered();
        samples += skirt(area, &mut mesh, 2.0 * voxel as f32, origin, size)?;
        add_collar(&mut mesh, &collar, COLLAR_RECESS * voxel as f32);
    }
    Ok(Made { mesh: Some(mesh), scattered, scatter_kinds: Vec::new(), samples, spent: Spent::default() })
}

const CUBE: [[usize; 3]; 8] = [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0], [0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1]];
const CUBE_EDGES: [(usize, usize); 12] = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];

/// Surface nets through the corners' answers: a vertex in each cell the surface crosses, at the
/// mean of where it crosses the cell's edges; a quad across each owned grid edge it crosses. With
/// `with_collar`, also collects the quads of a 1-cell border beyond every face (returned as index
/// triples into `mesh`'s vertices, to be duplicated and recessed after shading). With the mesh,
/// how steeply the distance grows at each vertex (1 for a true distance, less for one the area
/// made shorter).
fn net(distance: &[f32], material: &[Material], voxel: f32, with_collar: bool) -> (Mesh, Vec<f32>, Vec<u32>) {
    let index = |i: [usize; 3]| (i[0] * CORNERS + i[1]) * CORNERS + i[2];
    let inside = |i: [usize; 3]| distance[index(i)] < 0.0;
    let cell_index = |c: [usize; 3]| (c[0] * NET + c[1]) * NET + c[2];
    let mut vertex_of = vec![u32::MAX; NET * NET * NET];
    let mut mesh = Mesh::default();
    let mut slopes = Vec::new();
    let limit = if with_collar { NET } else { CELLS + 1 };
    for x in 0..limit {
        for y in 0..limit {
            for z in 0..limit {
                let c = [x, y, z];
                let d: [f32; 8] = CUBE.map(|o| distance[index([x + o[0], y + o[1], z + o[2]])]);
                let solid = d.iter().filter(|v| **v < 0.0).count();
                if solid == 0 || solid == 8 {
                    continue;
                }
                let mut sum = [0f32; 3];
                let mut crossings = 0.0;
                for &(a, b) in &CUBE_EDGES {
                    if (d[a] < 0.0) != (d[b] < 0.0) {
                        let t = d[a] / (d[a] - d[b]);
                        for axis in 0..3 {
                            let (pa, pb) = (CUBE[a][axis] as f32, CUBE[b][axis] as f32);
                            sum[axis] += pa + (pb - pa) * t;
                        }
                        crossings += 1.0;
                    }
                }
                let local = sum.map(|s| s / crossings);
                // The trilinear gradient at the vertex, pointing out of the solid.
                let along = |axis: usize| -> f32 {
                    let mut g = 0.0;
                    for (k, o) in CUBE.iter().enumerate() {
                        let w: f32 = (0..3).filter(|&a| a != axis).map(|a| if o[a] == 1 { local[a] } else { 1.0 - local[a] }).product();
                        g += if o[axis] == 1 { w } else { -w } * d[k];
                    }
                    g
                };
                let g = [along(0), along(1), along(2)];
                let len = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt().most(1e-20);
                // The material of the solid corner nearest the surface.
                let nearest = (0..8).filter(|&k| d[k] < 0.0).max_by(|&a, &b| d[a].total_cmp(&d[b])).unwrap();
                let o = CUBE[nearest];
                vertex_of[cell_index(c)] = mesh.positions.len() as u32;
                mesh.positions.push([0, 1, 2].map(|a| (c[a] as f32 - 1.0 + local[a]) * voxel));
                mesh.normals.push(g.map(|v| v / len));
                mesh.materials.push(material[index([x + o[0], y + o[1], z + o[2]])]);
                mesh.open.push(1.0);
                slopes.push(len / voxel);
            }
        }
    }
    let mut collar = Vec::new();
    // Emit owned quads (grid 0..CELLS, corner index 1..=CELLS), plus when `with_collar` is set,
    // the 1-cell border quads extending past every face (`i[axis]` in `0..=CELLS+1`, `i[u,v]` in
    // `1..=CELLS+1`) so a surface grazing a level boundary cannot slip between fine and coarse.
    let lo = if with_collar { 0 } else { 1 };
    let hi = if with_collar { CELLS + 1 } else { CELLS };
    for x in lo..=hi {
        for y in lo..=hi {
            for z in lo..=hi {
                let i = [x, y, z];
                let here = inside(i);
                for axis in 0..3 {
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    if i[u] == 0 || i[v] == 0 {
                        continue;
                    }
                    let mut next = i;
                    next[axis] += 1;
                    if here == inside(next) {
                        continue;
                    }
                    // The four cells about the edge; cell `c` spans corners `c` to `c + 1`.
                    let cell = |du: usize, dv: usize| {
                        let mut c = i;
                        c[u] = c[u] - 1 + du;
                        c[v] = c[v] - 1 + dv;
                        vertex_of[cell_index(c)]
                    };
                    let quad = [cell(0, 0), cell(1, 0), cell(1, 1), cell(0, 1)];
                    debug_assert!(!quad.contains(&u32::MAX), "a crossed edge's cells all have vertices");
                    // Counter-clockwise seen from outside.
                    let [a, b, c, d] = if here { quad } else { [quad[0], quad[3], quad[2], quad[1]] };
                    let owned = (1..=CELLS).contains(&x) && (1..=CELLS).contains(&y) && (1..=CELLS).contains(&z);
                    let target = if owned { &mut mesh.indices } else { &mut collar };
                    target.extend_from_slice(&[a, b, c, a, c, d]);
                }
            }
        }
    }
    (mesh, slopes, collar)
}

/// A flat stretch is one whose faces turn from one another by no more than this (cos; about 2°).
const FLAT: f32 = 0.9994;
/// Vertices are drawn as one only if their normals agree this well (cos)…
const SAME_NORMAL: f32 = 0.998;
/// …and their shading this well.
const SAME_OPEN: f32 = 0.04;

/// Draws flat stretches with fewer triangles (`WORLD_PLAN.md`, phase J: the tiny's 1.3 million):
/// a vertex every face about which lies in one plane, and every vertex about which is drawn as it
/// is (material, normal and shading), is moved onto one of them and its two faces between them
/// dropped, as long as no face turns over or out of the plane. Vertices in the two outermost layers
/// of cells (those a neighbouring chunk makes too, and the next) are never moved, so chunks still
/// meet exactly; the collar's quads are kept, renumbered. The surface drawn is the same, up to the
/// flatness allowed; vertices no face uses are dropped.
fn simplify(mesh: &mut Mesh, collar: &mut [u32], voxel: f32) {
    let n = mesh.positions.len();
    if mesh.indices.is_empty() {
        return;
    }
    // A vertex may be moved if its cell is two or more from every side of the chunk's.
    let fixed: Vec<bool> = mesh
        .positions
        .iter()
        .map(|p| p.iter().any(|&c| {
            let cell = (c / voxel + 1.0).floor() as i64;
            cell <= 1 || cell >= CELLS as i64 - 1
        }))
        .collect();
    let mut tris: Vec<[u32; 3]> = mesh.indices.as_chunks::<3>().0.to_vec();
    let mut alive = vec![true; tris.len()];
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); n];
    for (t, tri) in tris.iter().enumerate() {
        for &v in tri {
            around[v as usize].push(t as u32);
        }
    }
    let face = |positions: &[[f32; 3]], t: [u32; 3]| -> Option<[f32; 3]> {
        let [a, b, c] = t.map(|v| positions[v as usize]);
        let (u, w) = ([0, 1, 2].map(|i| b[i] - a[i]), [0, 1, 2].map(|i| c[i] - a[i]));
        let x = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
        let len = (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt();
        (len > 1e-12).then(|| x.map(|c| c / len))
    };
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut fan: Vec<u32> = Vec::with_capacity(16);
    let mut edges: Vec<u32> = Vec::with_capacity(32);
    let mut nv: Vec<u32> = Vec::with_capacity(16);
    let mut nu: Vec<u32> = Vec::with_capacity(16);
    for _pass in 0..4 {
        let mut moved = 0;
        for v in 0..n {
            if fixed[v] {
                continue;
            }
            fan.clear();
            for &t in &around[v] {
                if alive[t as usize] {
                    fan.push(t);
                }
            }
            if fan.len() < 3 {
                continue;
            }
            // Its faces all in one plane, and its fan closed (every edge from it has two faces).
            let Some(plane) = face(&mesh.positions, tris[fan[0] as usize]) else { continue };
            if !fan.iter().all(|&t| face(&mesh.positions, tris[t as usize]).is_some_and(|f| dot(f, plane) >= FLAT)) {
                continue;
            }
            edges.clear();
            for &t in &fan {
                for &w in &tris[t as usize] {
                    if w as usize != v {
                        edges.push(w);
                    }
                }
            }
            edges.sort_unstable();
            let closed = edges.chunks(2).all(|c| c.len() == 2 && c[0] == c[1]) && edges.windows(3).all(|w| !(w[0] == w[1] && w[1] == w[2]));
            if !closed {
                continue;
            }
            edges.dedup();
            // Every vertex about it drawn as it is: the faces left stretch from one to another, and
            // a moss vertex left at a corner of a long face streaked the stone wall across it.
            let same = |u: usize| {
                mesh.materials[u] == mesh.materials[v]
                    && (mesh.open[u] - mesh.open[v]).abs() <= SAME_OPEN
                    && dot(mesh.normals[u], mesh.normals[v]) >= SAME_NORMAL
            };
            if !edges.iter().all(|&u| same(u as usize)) {
                continue;
            }
            // Onto a neighbour, if no face left turns over or out of the plane.
            let onto = edges.iter().copied().find(|&u| {
                fan.iter().all(|&t| {
                    let tri = tris[t as usize];
                    if tri.contains(&u) {
                        return true;
                    }
                    let moved = tri.map(|w| if w as usize == v { u } else { w });
                    face(&mesh.positions, moved).is_some_and(|f| dot(f, plane) >= FLAT)
                })
            });
            let Some(u) = onto else { continue };
            // The link condition: the vertices next to both are only the two faces' third corners.
            let fill_next = |x: u32, s: &mut Vec<u32>| {
                s.clear();
                for &t in &around[x as usize] {
                    if alive[t as usize] {
                        for w in tris[t as usize] {
                            if w != x {
                                s.push(w);
                            }
                        }
                    }
                }
                s.sort_unstable();
                s.dedup();
            };
            fill_next(v as u32, &mut nv);
            fill_next(u, &mut nu);
            let shared = nv.iter().filter(|w| nu.binary_search(w).is_ok()).count();
            if shared != 2 {
                continue;
            }
            for &t in &fan {
                let tri = &mut tris[t as usize];
                if tri.contains(&u) {
                    alive[t as usize] = false;
                } else {
                    for w in tri.iter_mut() {
                        if *w as usize == v {
                            *w = u;
                        }
                    }
                    around[u as usize].push(t);
                }
            }
            around[v].clear();
            moved += 1;
        }
        if moved == 0 {
            break;
        }
    }
    // Renumber the vertices still used, by the faces and the collar.
    let mut new_of = vec![u32::MAX; n];
    let mut out = Mesh::default();
    let mut keep = |v: u32, out: &mut Mesh| -> u32 {
        if new_of[v as usize] == u32::MAX {
            new_of[v as usize] = out.positions.len() as u32;
            out.positions.push(mesh.positions[v as usize]);
            out.normals.push(mesh.normals[v as usize]);
            out.materials.push(mesh.materials[v as usize]);
            out.open.push(mesh.open[v as usize]);
        }
        new_of[v as usize]
    };
    for (t, tri) in tris.iter().enumerate() {
        if alive[t] {
            for &v in tri {
                let k = keep(v, &mut out);
                out.indices.push(k);
            }
        }
    }
    for c in collar.iter_mut() {
        *c = keep(*c, &mut out);
    }
    *mesh = out;
}

/// How far below the surface a vertex's material is asked: under the thinnest coat an area lays
/// (moss on a wall, a few centimetres), and a small share of a fine voxel.
const MATERIAL_DEPTH: f32 = 0.002;

/// Gives each vertex the material of the surface where it lies, not of the solid corner nearest it
/// (`net`): that corner may be up to a voxel deep, and under a coat thinner than a coarse voxel
/// (grass 8 cm over soil, moss 3 cm over stone) the lawns of far chunks showed soil and the walls
/// blotches of stone, changing as the view turned and other levels covered them (played by hand,
/// 2026-11-28). Each vertex is moved along its normal by the distance asked there (no farther than
/// a voxel) to the surface, and the material asked `MATERIAL_DEPTH` beneath it. Where that lands
/// outside the solid, the corner's material stays; where it lands in water, the vertex is water
/// only if the area says water at the vertex too (a log in a pond, the step clamped short of its
/// wood, stays wood). A brook 30 cm deep under voxels of a metre had no corner in its water, and
/// was drawn as its muddy bed in stripes from the windmill's lookout (played by hand, 2026-12-05).
/// With how many points it asked, how far each vertex is from the surface along its normal.
fn surface_materials(area: &mut dyn Region, mesh: &mut Mesh, slopes: &[f32], origin: [f64; 3], size: f32, voxel: f32) -> Result<(usize, Vec<f32>)> {
    if mesh.positions.is_empty() {
        return Ok((0, Vec::new()));
    }
    let at: Vec<[f32; 3]> = mesh.positions.iter().map(|p| [0, 1, 2].map(|a| (origin[a] + p[a] as f64) as f32)).collect();
    let mut out = Vec::new();
    sample(area, &at, size, &mut out)?;
    let d0: Vec<f32> = out.iter().map(|a| a.drawn()).collect();
    let m0: Vec<Material> = out.iter().map(|a| a.material).collect();
    let watery: Vec<bool> = out.iter().map(|a| a.material == Material::Water).collect();
    let depth = MATERIAL_DEPTH.least(0.05 * voxel);
    let mut to_surface: Vec<f32> = d0.iter().zip(slopes).map(|(&d, slope)| (d / slope.clamp(0.3, 1.0)).clamp(-voxel, voxel)).collect();
    let below: Vec<[f32; 3]> = at.iter().zip(&mesh.normals).zip(&to_surface).map(|((p, n), t)| [0, 1, 2].map(|i| p[i] - n[i] * (t + depth))).collect();
    sample(area, &below, size, &mut out)?;
    let mut asked = 2 * at.len();

    // Refine vertices where the single slope step either missed outside the solid (`d1 > 0`, which
    // would otherwise keep the deep coarse voxel corner's interior material) or overshot deep
    // inside a coarse voxel (`d1 < -0.025`, punching through thin surface coats such as 8 cm tree
    // leaf canopies or 3 cm moss over stone/wood).
    let check_deep = voxel >= 0.125;
    let mut retry_idx: Vec<usize> = Vec::new();
    let mut retry_t: Vec<f32> = Vec::new();
    let mut retry_pts: Vec<[f32; 3]> = Vec::new();
    for (i, a) in out.iter().enumerate() {
        let d1 = a.drawn();
        let accepted = d1 <= 0.0 && (a.material.is_solid() || a.material == Material::Water && watery[i]);
        if accepted {
            mesh.materials[i] = a.material;
        }
        if d1 > 0.0 || (check_deep && d1 < -0.025 && a.material.is_solid()) {
            let t1 = to_surface[i] + depth;
            let dd = d0[i] - d1;
            let t_zero = if dd.abs() > 1e-4 && (d0[i] >= 0.0) != (d1 >= 0.0) {
                (d0[i] * t1 / dd).clamp(-voxel, voxel)
            } else if d1 > 0.0 {
                (t1 + (d1 / slopes[i].clamp(0.3, 1.0)).clamp(depth, 0.5 * voxel)).clamp(-voxel, voxel)
            } else {
                (t1 + (d1 / slopes[i].clamp(0.3, 1.0)).clamp(-0.5 * voxel, -depth)).clamp(-voxel, voxel)
            };
            let p = at[i];
            let n = mesh.normals[i];
            retry_idx.push(i);
            retry_t.push(t_zero);
            retry_pts.push([0, 1, 2].map(|k| p[k] - n[k] * (t_zero + depth)));
        }
    }
    if !retry_pts.is_empty() {
        sample(area, &retry_pts, size, &mut out)?;
        asked += retry_pts.len();
        for ((&i, &t_zero), a) in retry_idx.iter().zip(&retry_t).zip(&out) {
            if a.drawn() <= 0.0 && (a.material.is_solid() || a.material == Material::Water && watery[i]) {
                mesh.materials[i] = a.material;
                to_surface[i] = t_zero;
            } else if d0[i] <= 0.0 && (m0[i].is_solid() || m0[i] == Material::Water && watery[i]) {
                // Still closer to the surface than the deep coarse corner fallback.
                mesh.materials[i] = m0[i];
            }
        }
    }
    Ok((asked, to_surface))
}

/// How far out from the surface `shade` asks, in heights of the viewer a chunk is shaded for.
pub(crate) const SHADE_REACH: f32 = 0.36;
/// And never nearer than this many voxels of the chunk: an area's distance may be short (never too
/// long), and near its surface it often is, by a step where its detail begins (the garden's wall:
/// 5 cm short from 10 cm out); asked a voxel out from the surface (not the vertex, which a coarse
/// chunk places up to half a voxel off it), that is a twentieth of the sky at most.
const SHADE_VOXELS: f32 = 1.0;
/// How much of the sky a surface `reach` away takes at most.
const SHADE_WEIGHT: f32 = 0.5;

/// Darkens each vertex as nearby surfaces close it in: the area asked `reach` out along the normal
/// from the surface under the vertex (`to_surface`), and any surface nearer than the vertex's own
/// would be there takes away some of the sky. Hollows and the feet of walls are darker (spike:
/// "hollows need shading to be seen"). Gives how many points it asked.
///
/// One reach for every level a viewer sees (`Making::shade`), from the surface, not the vertex: it
/// was a share of each chunk's own viewer (0.12 and 0.36 of twenty voxels), asked from the vertex,
/// so the finer levels darkened what the coarser did not, and the line between them showed as a
/// band that came and went (the garden wall's coping: 0.6 on voxels of 6 cm, 1.0 on 25 cm; played
/// by hand, 2026-11-29). The fine contact shading is the renderer's (screen-space ambient
/// occlusion), the same at every level.
fn shade(area: &mut dyn Region, mesh: &mut Mesh, slopes: &[f32], to_surface: &[f32], origin: [f64; 3], size: f32, reach: f32) -> Result<usize> {
    let mut out = Vec::new();
    let points: Vec<[f32; 3]> = mesh
        .positions
        .iter()
        .zip(&mesh.normals)
        .zip(to_surface)
        .map(|((p, n), t)| [0, 1, 2].map(|a| (origin[a] + p[a] as f64) as f32 + n[a] * (reach - t)))
        .collect();
    sample(area, &points, size, &mut out)?;
    for ((open, a), slope) in mesh.open.iter_mut().zip(&out).zip(slopes) {
        let alone = reach * slope.clamp(0.3, 1.0);
        *open -= SHADE_WEIGHT * (alone - a.drawn()).most(0.0) / alone;
    }
    // Water is open to the sky, flat and glossy: what is near it (a bank, a lily pad, or where an
    // area's distance only bounds where pads could be) does not darken it. Shaded, the finer chunks
    // of a pond showed darker than the coarser ones beside them, in straight-edged patches (played
    // by hand, 2026-11-28).
    for (open, m) in mesh.open.iter_mut().zip(&mesh.materials) {
        *open = if !m.is_solid() { 1.0 } else { open.clamp(0.15, 1.0) };
    }
    Ok(points.len())
}


/// Hangs a strip `depth` deep from every edge the mesh ends at, into the solid, facing away from
/// the mesh: where a finer chunk meets a coarser one, the coarser one's skirt closes the gap. Each
/// end hangs no deeper than the solid is deepest beneath it, asked of the area `SKIRT_STEPS` times
/// along the way down until the line leaves the solid: a strip two voxels deep went through
/// whatever is thinner than that (the garden's bench, 80 cm thick, in voxels of half a metre and a
/// metre) and stood out of its far side, its normals facing away, as dark lines along the chunks'
/// edges that went when one came near (played by hand, 2026-11-29). Read from the chunk's own
/// corners instead, the depth was no better than a voxel can tell, and a slab thinner than one still
/// showed a line. Gives how many points it asked.
fn skirt(area: &mut dyn Region, mesh: &mut Mesh, depth: f32, origin: [f64; 3], size: f32) -> Result<usize> {
    let mut edges: Vec<(u32, u32, u32, u32)> = Vec::with_capacity(mesh.indices.len());
    for t in mesh.indices.as_chunks::<3>().0 {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            edges.push((a.min(b), a.max(b), a, b));
        }
    }
    edges.sort_unstable();
    let mut open = Vec::new();
    let mut k = 0;
    while k < edges.len() {
        let mut n = 1;
        while k + n < edges.len() && edges[k + n].0 == edges[k].0 && edges[k + n].1 == edges[k].1 {
            n += 1;
        }
        if n == 1 {
            open.push((edges[k].2, edges[k].3));
        }
        k += n;
    }
    if open.is_empty() {
        return Ok(0);
    }
    // Each end's line down, asked at once.
    let mut ends: Vec<u32> = open.iter().flat_map(|&(a, b)| [a, b]).collect();
    ends.sort_unstable();
    ends.dedup();
    let mut points = Vec::with_capacity(ends.len() * SKIRT_STEPS);
    for &v in &ends {
        let (p, n) = (mesh.positions[v as usize], mesh.normals[v as usize]);
        for k in 1..=SKIRT_STEPS {
            let t = depth * k as f32 / SKIRT_STEPS as f32;
            points.push([0, 1, 2].map(|a| (origin[a] + (p[a] - n[a] * t) as f64) as f32));
        }
    }
    let mut out = Vec::new();
    sample(area, &points, size, &mut out)?;
    let mut lowered = vec![u32::MAX; mesh.positions.len()];
    for (e, &v) in ends.iter().enumerate() {
        let (mut best, mut lowest) = (0.0, f32::INFINITY);
        for k in 1..=SKIRT_STEPS {
            let d = out[e * SKIRT_STEPS + k - 1].drawn();
            if d >= 0.0 {
                break;
            }
            if d < lowest {
                (best, lowest) = (depth * k as f32 / SKIRT_STEPS as f32, d);
            }
        }
        let (p, n) = (mesh.positions[v as usize], mesh.normals[v as usize]);
        mesh.positions.push([0, 1, 2].map(|i| p[i] - n[i] * best));
        mesh.normals.push(n);
        mesh.materials.push(mesh.materials[v as usize]);
        mesh.open.push(mesh.open[v as usize]);
        lowered[v as usize] = mesh.positions.len() as u32 - 1;
    }
    for (a, b) in open {
        let (a2, b2) = (lowered[a as usize], lowered[b as usize]);
        mesh.indices.extend_from_slice(&[a, a2, b2, a, b2, b]);
    }
    Ok(points.len())
}

/// Appends the 1-cell border collar (`collar` indices into `mesh`'s shaded vertices) with every
/// collar vertex duplicated and recessed `recess` metres into the solid along its normal, so it
/// stays hidden behind same-level neighbours while sealing holes where a rough surface grazes a
/// boundary between two levels of detail.
fn add_collar(mesh: &mut Mesh, collar: &[u32], recess: f32) {
    if collar.is_empty() {
        return;
    }
    let mut map = vec![u32::MAX; mesh.positions.len()];
    mesh.indices.reserve(collar.len());
    for &v in collar {
        let m = map[v as usize];
        let nv = if m != u32::MAX {
            m
        } else {
            let (p, n) = (mesh.positions[v as usize], mesh.normals[v as usize]);
            let id = mesh.positions.len() as u32;
            mesh.positions.push([0, 1, 2].map(|i| p[i] - n[i] * recess));
            mesh.normals.push(n);
            mesh.materials.push(mesh.materials[v as usize]);
            mesh.open.push(mesh.open[v as usize]);
            map[v as usize] = id;
            id
        };
        mesh.indices.push(nv);
    }
}

/// The area asked at `points`, in batches it takes.
pub(crate) fn sample(area: &mut dyn Region, points: &[[f32; 3]], size: f32, out: &mut Vec<crate::Answer>) -> Result<()> {
    out.clear();
    let mut batch = Vec::new();
    for chunk in points.chunks(4096) {
        area.sample(chunk, size, &mut batch)?;
        out.extend_from_slice(&batch);
    }
    Ok(())
}
