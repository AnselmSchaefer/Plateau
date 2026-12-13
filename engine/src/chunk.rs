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
//!   vertices of the cells along its edges as its neighbours make them, and cuts the quads that
//!   cross its faces off at them (`clip_to_box`), as its neighbours do: they meet exactly.
//! - **Seams between levels hidden by skirts and a recessed collar**: every edge the mesh ends at
//!   is hung with a strip two voxels deep into the solid (closing step seams), and where the
//!   surface is rough or grazes a face, a 1-cell border collar extends past it, recessed slightly
//!   into the solid (invisible behind same-level neighbours, while sealing holes between levels).
//! - **Hollows the larger viewers do not see are closed where the finer level ends** (`lids`): a
//!   cave, or a crack, that a level's viewer sees as solid, or its voxels are too coarse for, stops
//!   at the line between that level and the finer one, and there is no surface there to hang a skirt
//!   from. So a chunk draws its own solid on its faces wherever the next finer level has air.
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
/// A surface grazes a face of the chunk's box if its normal is within this (cos) of the face's.
const GRAZING: f32 = 0.5;
/// And is rough there if a quad's corners' normals turn from one another by more than this (cos;
/// about 18°).
const ROUGH_TURN: f32 = 0.95;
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

impl Mesh {
    /// Adds all of `other`'s triangles, with their own vertices.
    fn append(&mut self, other: Mesh) {
        let first = self.positions.len() as u32;
        self.positions.extend(other.positions);
        self.normals.extend(other.normals);
        self.materials.extend(other.materials);
        self.open.extend(other.open);
        self.indices.extend(other.indices.iter().map(|i| first + i));
    }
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
    let Net { mut mesh, mut slopes, cell_of, locals: locals_init, non_linear, quads } = net(&distance, &material, voxel as f32, making.skirts);
    drop(meshing);
    // Where the next finer level has air on this one's solid faces (`lids`): the viewer's finest
    // level has none finer beside it.
    let viewer = making.shade.unwrap_or(key.asked);
    let mut lids = Mesh::default();
    if making.skirts && key.level > viewer {
        let _span = tracing::info_span!("chunk_lids").entered();
        samples += add_lids(area, &mut lids, key, &distance, &material, making.shading.then_some(viewer))?;
    }
    if quads.is_empty() {
        let mesh = (!lids.indices.is_empty()).then_some(lids);
        return Ok(Made { mesh, scattered: Vec::new(), scatter_kinds: Vec::new(), samples, spent: Spent::default() });
    }
    let shading = tracing::info_span!("chunk_shade").entered();
    let (asked_sharp, mut world_pos, steps) = sharpen(area, &mut mesh, &mut slopes, &cell_of, &locals_init, &non_linear, &distance, origin, size, voxel as f32)?;
    samples += asked_sharp;
    let mut collar = expand_steps(&mut mesh, &mut slopes, &mut world_pos, &cell_of, &quads, &steps, origin, voxel as f32);
    let (asked, to_surface) = surface_materials(area, &mut mesh, &slopes, origin, size, voxel as f32)?;
    samples += asked;
    if making.shading {
        let (reach, weight) = shade_reach(key, making.shade.unwrap_or(key.asked));
        samples += shade(area, &mut mesh, &slopes, &to_surface, origin, size, reach, weight)?;
    }
    drop(shading);
    // Clip owned triangles cleanly to the chunk's exact world box `[0, side]^3` using f64 world
    // coordinates so neighbouring chunks of the same level share bit-identical boundary edges and
    // different LOD levels meet flush with zero gap and zero overlap.
    clip_to_box(&mut mesh, &mut world_pos, &mut collar, origin, (CELLS as f64) * voxel, voxel as f32);
    if mesh.indices.is_empty() && collar.is_empty() && lids.indices.is_empty() {
        return Ok(Made { mesh: None, scattered: Vec::new(), scatter_kinds: Vec::new(), samples, spent: Spent::default() });
    }
    // What is scattered stands on the surface as it was found, before it is simplified or skirted.
    let scattered = match scatter {
        Some((kinds, viewer, carves)) => {
            let (placed, asked) = crate::scatter::place_counted(area, kinds, key, viewer, &mesh, carves)?;
            samples += asked;
            placed
        }
        None => Vec::new(),
    };
    if making.simplify {
        let _span = tracing::info_span!("chunk_simplify").entered();
        simplify(&mut mesh, &mut collar, voxel as f32);
    }
    if making.skirts {
        let _span = tracing::info_span!("chunk_skirt").entered();
        samples += skirt(area, &mut mesh, 2.0 * voxel as f32, origin, size)?;
        samples += add_collar(area, &mut mesh, &collar, COLLAR_RECESS * voxel as f32, origin, size)?;
    }
    mesh.append(lids);
    Ok(Made { mesh: Some(mesh), scattered, scatter_kinds: Vec::new(), samples, spent: Spent::default() })
}

const CUBE: [[usize; 3]; 8] = [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0], [0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1]];
const CUBE_EDGES: [(usize, usize); 12] = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];

struct Quad {
    verts: [u32; 4],
    edge: (u8, u8, u8, u8),
    in_box: bool,
    in_collar: bool,
}

struct Net {
    mesh: Mesh,
    slopes: Vec<f32>,
    cell_of: Vec<[usize; 3]>,
    locals: Vec<[f32; 3]>,
    non_linear: Vec<bool>,
    quads: Vec<Quad>,
}

struct StepExpand {
    v: usize,
    local_lo: [f32; 3],
    local_hi: [f32; 3],
    n_face: [f32; 3],
    n_step: [f32; 3],
    hi_mask: u16,
}

/// Surface nets through the corners' answers: a vertex in each cell the surface crosses, at the
/// mean of where it crosses the cell's edges; a quad across each grid edge touching `[0, side]^3`
/// (clipped to `[0, side]^3` after shading). With `with_collar`, also marks the 1-cell border
/// quads extending beyond every face (to be duplicated and recessed after shading). Also returns
/// each vertex's slope, cell coordinates, and whether its cell's distance field is non-linear
/// (needs QEF sharp-feature placement & analytic SDF normals).
fn net(distance: &[f32], material: &[Material], voxel: f32, with_collar: bool) -> Net {
    let index = |i: [usize; 3]| (i[0] * CORNERS + i[1]) * CORNERS + i[2];
    let inside = |i: [usize; 3]| distance[index(i)] < 0.0;
    let cell_index = |c: [usize; 3]| (c[0] * NET + c[1]) * NET + c[2];
    let mut vertex_of = vec![u32::MAX; NET * NET * NET];
    let mut mesh = Mesh::default();
    let mut slopes = Vec::new();
    let mut cell_of = Vec::new();
    let mut locals = Vec::new();
    let mut non_linear = Vec::new();
    let spread4 = |a: f32, b: f32, c: f32, e: f32| a.most(b).most(c).most(e) - a.least(b).least(c).least(e);
    for x in 0..NET {
        for y in 0..NET {
            for z in 0..NET {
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
                // Measure departure from a linear plane across the cell: flat walls/lawns/water
                // stay ~0 while corners, overhangs, creases, and bumps trigger QEF + SDF normals.
                let nl_x = spread4(d[1] - d[0], d[3] - d[2], d[5] - d[4], d[7] - d[6]);
                let nl_y = spread4(d[2] - d[0], d[3] - d[1], d[6] - d[4], d[7] - d[5]);
                let nl_z = spread4(d[4] - d[0], d[5] - d[1], d[6] - d[2], d[7] - d[3]);
                let is_nl = nl_x.most(nl_y).most(nl_z) > 0.035 * voxel;
                // The material of the solid corner nearest the surface.
                let nearest = (0..8).filter(|&k| d[k] < 0.0).max_by(|&a, &b| d[a].total_cmp(&d[b])).unwrap();
                let o = CUBE[nearest];
                vertex_of[cell_index(c)] = mesh.positions.len() as u32;
                mesh.positions.push([0, 1, 2].map(|a| (c[a] as f32 - 1.0 + local[a]) * voxel));
                mesh.normals.push(g.map(|v| v / len));
                mesh.materials.push(material[index([x + o[0], y + o[1], z + o[2]])]);
                mesh.open.push(1.0);
                slopes.push(len / voxel);
                cell_of.push(c);
                locals.push(local);
                non_linear.push(is_nl);
            }
        }
    }
    let mut quads = Vec::new();
    // Collect every quad whose cells intersect `[0, side]^3` (`i[axis]` in `1..=CELLS`, `i[u,v]` in
    // `1..=CELLS+1`) so clipping to `[0, side]^3` covers the exact chunk box cleanly; plus when
    // `with_collar` is set, also mark border quads extending past each face to seal grazing
    // roughness differences between levels.
    let lo = if with_collar { 0 } else { 1 };
    let hi = CELLS + 1;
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
                    let verts = if here { quad } else { [quad[0], quad[3], quad[2], quad[1]] };
                    let in_box = (1..=CELLS).contains(&i[axis]);
                    // The collar closes what a surface grazing a face of the box, or rough where it
                    // crosses one, leaves open between levels. A flat quad that crosses a face
                    // squarely meets every level's there, and its skirt closes the rest: collars of
                    // those were drawn hidden, up to a fourteenth of all the triangles.
                    let on_face = |a: usize| i[a] == 1 || i[a] == CELLS + 1;
                    let in_collar = with_collar && (!in_box || on_face(u) || on_face(v)) && {
                        let n = verts.map(|q| mesh.normals[q as usize]);
                        let turns = n.iter().any(|m| (0..3).map(|a| m[a] * n[0][a]).sum::<f32>() < ROUGH_TURN);
                        let grazes = |a: usize| on_face(a) && n.iter().any(|m| m[a].abs() > GRAZING);
                        turns || !in_box || grazes(u) || grazes(v)
                    };
                    if in_box || in_collar {
                        quads.push(Quad { verts, edge: (axis as u8, i[0] as u8, i[1] as u8, i[2] as u8), in_box, in_collar });
                    }
                }
            }
        }
    }
    Net { mesh, slopes, cell_of, locals, non_linear, quads }
}

/// Refines vertices of non-linear cells (corners, overhangs, creases, bumps) via regularized
/// Dual Contouring QEF using true SDF edge-crossing normals, followed by a single-step surface
/// projection and analytic 6-point central-difference SDF normal evaluation. Preserves sharp
/// architectural details (such as wall copings and wall-ground corners) and curved bump silhouettes
/// across coarse LOD levels, while remaining bit-identical across neighbouring same-level chunks.
#[allow(clippy::too_many_arguments)]
fn sharpen(
    area: &mut dyn Region,
    mesh: &mut Mesh,
    slopes: &mut [f32],
    cell_of: &[[usize; 3]],
    locals_init: &[[f32; 3]],
    non_linear: &[bool],
    distance: &[f32],
    origin: [f64; 3],
    size: f32,
    voxel: f32,
) -> Result<(usize, Vec<[f64; 3]>, Vec<StepExpand>)> {
    use std::collections::HashMap;
    let index = |i: [usize; 3]| (i[0] * CORNERS + i[1]) * CORNERS + i[2];
    let v64 = voxel as f64;
    // Exact f64 world positions for every vertex so shared border cells across neighbouring chunks
    // are bit-identical before clipping to `[origin, origin + side]^3`.
    let mut world_pos: Vec<[f64; 3]> = cell_of
        .iter()
        .zip(locals_init)
        .map(|(c, local)| [0, 1, 2].map(|k| origin[k] + (c[k] as f64 - 1.0 + local[k] as f64) * v64))
        .collect();

    let nl_verts: Vec<usize> = non_linear.iter().enumerate().filter_map(|(v, &nl)| nl.then_some(v)).collect();
    if nl_verts.is_empty() {
        return Ok((0, world_pos, Vec::new()));
    }

    // Step 1: deduplicate every crossed grid edge belonging to a non-linear cell and refine its
    // exact zero crossing with 3 batched bracketed secant/bisection iterations. Naive linear
    // interpolation misses thin features (such as a 19 cm wall coping on 25-50 cm voxels) because
    // the interior corner's distance is bounded by the top face rather than the side face.
    struct Edge {
        axis: usize,
        ga: [usize; 3],
        lo: f32,
        hi: f32,
        d_lo: f32,
        d_hi: f32,
        t: f32,
        last_side: i8,
    }
    let mut edge_map: HashMap<(u8, u8, u8, u8), usize> = HashMap::with_capacity(nl_verts.len() * 3);
    let mut edges: Vec<Edge> = Vec::with_capacity(nl_verts.len() * 3);

    for &v in &nl_verts {
        let c = cell_of[v];
        let d: [f32; 8] = CUBE.map(|o| distance[index([c[0] + o[0], c[1] + o[1], c[2] + o[2]])]);
        for (ei, &(a, b)) in CUBE_EDGES.iter().enumerate() {
            if (d[a] < 0.0) == (d[b] < 0.0) {
                continue;
            }
            let axis = ei / 4;
            let ga = [c[0] + CUBE[a][0], c[1] + CUBE[a][1], c[2] + CUBE[a][2]];
            let key = (axis as u8, ga[0] as u8, ga[1] as u8, ga[2] as u8);
            edge_map.entry(key).or_insert_with(|| {
                let id = edges.len();
                let t = (d[a] / (d[a] - d[b])).clamp(0.01, 0.99);
                edges.push(Edge { axis, ga, lo: 0.0, hi: 1.0, d_lo: d[a], d_hi: d[b], t, last_side: 0 });
                id
            });
        }
    }

    let mut out = Vec::new();
    let mut asked = 0usize;
    let mut active: Vec<usize> = (0..edges.len()).collect();
    let mut next_active: Vec<usize> = Vec::with_capacity(edges.len());
    let mut probe: Vec<[f32; 3]> = Vec::with_capacity(edges.len());
    let tol = 0.015 * voxel;
    for _iter in 0..3 {
        if active.is_empty() {
            break;
        }
        probe.clear();
        for &ei in &active {
            let e = &edges[ei];
            let wp = [0, 1, 2].map(|k| {
                let g = (e.ga[k] as f64 - 1.0) + if k == e.axis { e.t as f64 } else { 0.0 };
                (origin[k] + g * v64) as f32
            });
            probe.push(wp);
        }
        sample(area, &probe, size, &mut out)?;
        asked += probe.len();
        next_active.clear();
        for (&ei, a) in active.iter().zip(&out) {
            let e = &mut edges[ei];
            let dm = a.drawn();
            let same_lo = (dm < 0.0) == (e.d_lo < 0.0);
            if same_lo {
                e.lo = e.t;
                e.d_lo = dm;
                if e.last_side == -1 {
                    e.d_hi *= 0.5;
                }
                e.last_side = -1;
            } else {
                e.hi = e.t;
                e.d_hi = dm;
                if e.last_side == 1 {
                    e.d_lo *= 0.5;
                }
                e.last_side = 1;
            }
            if dm.abs() > tol {
                let denom = e.d_lo - e.d_hi;
                let frac = if denom.abs() > 1e-12 { (e.d_lo / denom).clamp(0.15, 0.85) } else { 0.5 };
                e.t = e.lo + (e.hi - e.lo) * frac;
                next_active.push(ei);
            }
        }
        std::mem::swap(&mut active, &mut next_active);
    }

    // Evaluate true 6-point central-difference SDF normal at each refined zero-crossing.
    // Unlike a 4-point tetrahedron, central differences have zero cross-axis derivative leakage
    // (`∂²d/∂y∂z`) on sharp 90° edges and corners.
    let h = (0.04 * voxel).clamp(1e-4, 0.015);
    const CENTRAL: [[f32; 3]; 6] = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]];
    let mut edge_pts: Vec<[f32; 3]> = Vec::with_capacity(edges.len() * 6);
    for e in &edges {
        let wp = [0, 1, 2].map(|k| {
            let g = (e.ga[k] as f64 - 1.0) + if k == e.axis { e.t as f64 } else { 0.0 };
            (origin[k] + g * v64) as f32
        });
        for off in CENTRAL {
            edge_pts.push([wp[0] + off[0] * h, wp[1] + off[1] * h, wp[2] + off[2] * h]);
        }
    }
    sample(area, &edge_pts, size, &mut out)?;
    asked += edge_pts.len();

    let mut edge_norm: Vec<[f32; 3]> = Vec::with_capacity(edges.len());
    let mut edge_shift: Vec<f32> = Vec::with_capacity(edges.len());
    for e in 0..edges.len() {
        let [dxp, dxm, dyp, dym, dzp, dzm] = [
            out[6 * e].drawn(),
            out[6 * e + 1].drawn(),
            out[6 * e + 2].drawn(),
            out[6 * e + 3].drawn(),
            out[6 * e + 4].drawn(),
            out[6 * e + 5].drawn(),
        ];
        let (gx, gy, gz) = (dxp - dxm, dyp - dym, dzp - dzm);
        let len = (gx * gx + gy * gy + gz * gz).sqrt();
        if len > 1e-12 {
            let n = [gx / len, gy / len, gz / len];
            let slope = (len / (2.0 * h)).clamp(0.3, 1.0);
            let d_mid = (dxp + dxm + dyp + dym + dzp + dzm) / 6.0;
            let shift = -(d_mid / slope).clamp(-0.25 * voxel, 0.25 * voxel) / voxel;
            edge_norm.push(n);
            edge_shift.push(shift);
        } else {
            edge_norm.push([0.0; 3]);
            edge_shift.push(0.0);
        }
    }

    // Step 2: solve the 3×3 QEF via truncated symmetric eigendecomposition (SVD pseudoinverse)
    // in cell-local `[0, 1]^3`, so true sharp corners/edges snap cleanly without shrinkage while
    // nearly-parallel planes never shoot off along an under-constrained axis. Also detect rank-1
    // sub-cell steps/overhangs (e.g. a 12 cm wall coping step inside a 25-50 cm voxel) where all
    // edge crossings share a parallel face normal yet jump in offset across the cell.
    struct StepCell {
        idx: usize,
        v: usize,
        q_lo: [f32; 3],
        q_hi: [f32; 3],
        p_lo: [f32; 3],
        p_hi: [f32; 3],
        mass: [f32; 3],
        proj_lo: f32,
        proj_hi: f32,
        n_mean: [f32; 3],
        hi_mask: u16,
        lo: f32,
        hi: f32,
        d_lo: f32,
        t: f32,
    }
    let mut locals: Vec<[f32; 3]> = Vec::with_capacity(nl_verts.len());
    let mut step_cells: Vec<StepCell> = Vec::new();
    let mut step_data_of: Vec<Option<StepCell>> = (0..nl_verts.len()).map(|_| None).collect();

    for (idx, &v) in nl_verts.iter().enumerate() {
        let c = cell_of[v];
        let d: [f32; 8] = CUBE.map(|o| distance[index([c[0] + o[0], c[1] + o[1], c[2] + o[2]])]);
        let mut crossings_p = [[0.0f32; 3]; 12];
        let mut crossings_n = [[0.0f32; 3]; 12];
        let mut crossings_s = [0.0f32; 12];
        let mut crossings_ei = [0usize; 12];
        let mut count = 0usize;
        let mut mass = [0.0f32; 3];
        let mut n_sum = [0.0f32; 3];
        for (ei, &(a, b)) in CUBE_EDGES.iter().enumerate() {
            if (d[a] < 0.0) == (d[b] < 0.0) {
                continue;
            }
            let axis = ei / 4;
            let ga = [c[0] + CUBE[a][0], c[1] + CUBE[a][1], c[2] + CUBE[a][2]];
            let id = edge_map[&(axis as u8, ga[0] as u8, ga[1] as u8, ga[2] as u8)];
            let t = edges[id].t;
            let p = [0, 1, 2].map(|k| CUBE[a][k] as f32 + (CUBE[b][k] as f32 - CUBE[a][k] as f32) * t);
            let n = edge_norm[id];
            crossings_p[count] = p;
            crossings_n[count] = n;
            crossings_s[count] = edge_shift[id];
            crossings_ei[count] = ei;
            for k in 0..3 {
                mass[k] += p[k];
                n_sum[k] += n[k];
            }
            count += 1;
        }
        let inv_c = 1.0 / (count as f32);
        for m in &mut mass {
            *m *= inv_c;
        }
        let mut a = [[0.0f32; 3]; 3];
        let mut b = [0.0f32; 3];
        for k in 0..count {
            let n = crossings_n[k];
            if n[0] == 0.0 && n[1] == 0.0 && n[2] == 0.0 {
                continue;
            }
            let p = crossings_p[k];
            let rhs = n[0] * (p[0] - mass[0]) + n[1] * (p[1] - mass[1]) + n[2] * (p[2] - mass[2]) + crossings_s[k];
            for r in 0..3 {
                b[r] += n[r] * rhs;
                for col in 0..3 {
                    a[r][col] += n[r] * n[col];
                }
            }
        }
        let dx = solve_qef3(a, b);
        let local = [0, 1, 2].map(|k| (mass[k] + dx[k]).clamp(0.01, 0.99));
        locals.push(local);

        // Detect rank-1 sub-cell step/overhang: all crossing normals parallel, yet offset jumps.
        let nlen = (n_sum[0] * n_sum[0] + n_sum[1] * n_sum[1] + n_sum[2] * n_sum[2]).sqrt();
        if count >= 2 && nlen > 1e-6 {
            let n_mean = [n_sum[0] / nlen, n_sum[1] / nlen, n_sum[2] / nlen];
            let all_parallel = (0..count).all(|k| {
                let n = crossings_n[k];
                n[0] * n_mean[0] + n[1] * n_mean[1] + n[2] * n_mean[2] > 0.85
            });
            if all_parallel {
                let (mut min_proj, mut max_proj) = (f32::INFINITY, f32::NEG_INFINITY);
                for k in 0..count {
                    let p = crossings_p[k];
                    let proj = (p[0] - mass[0]) * n_mean[0] + (p[1] - mass[1]) * n_mean[1] + (p[2] - mass[2]) * n_mean[2] + crossings_s[k];
                    min_proj = min_proj.least(proj);
                    max_proj = max_proj.most(proj);
                }
                if max_proj - min_proj > 0.08 {
                    let proj_mid = 0.5 * (min_proj + max_proj);
                    // Average crossings on the recessed half (`lo`) and protruding half (`hi`) so
                    // symmetric 4-edge cells center cleanly along the wall instead of picking one edge.
                    let (mut p_lo, mut n_lo, mut proj_lo_sum) = ([0.0f32; 3], 0.0f32, 0.0f32);
                    let (mut p_hi, mut n_hi, mut proj_hi_sum) = ([0.0f32; 3], 0.0f32, 0.0f32);
                    let mut hi_mask = 0u16;
                    for k in 0..count {
                        let p = crossings_p[k];
                        let proj = (p[0] - mass[0]) * n_mean[0] + (p[1] - mass[1]) * n_mean[1] + (p[2] - mass[2]) * n_mean[2] + crossings_s[k];
                        if proj < proj_mid {
                            for j in 0..3 {
                                p_lo[j] += p[j];
                            }
                            proj_lo_sum += proj;
                            n_lo += 1.0;
                        } else {
                            for j in 0..3 {
                                p_hi[j] += p[j];
                            }
                            proj_hi_sum += proj;
                            hi_mask |= 1u16 << crossings_ei[k];
                            n_hi += 1.0;
                        }
                    }
                    if n_lo > 0.0 && n_hi > 0.0 {
                        for j in 0..3 {
                            p_lo[j] /= n_lo;
                            p_hi[j] /= n_hi;
                        }
                        let proj_lo = proj_lo_sum / n_lo;
                        let proj_hi = proj_hi_sum / n_hi;
                        let q_lo = [0, 1, 2].map(|j| (p_lo[j] + n_mean[j] * (proj_mid - proj_lo)).clamp(0.01, 0.99));
                        let q_hi = [0, 1, 2].map(|j| (p_hi[j] + n_mean[j] * (proj_mid - proj_hi)).clamp(0.01, 0.99));
                        step_cells.push(StepCell { idx, v, q_lo, q_hi, p_lo, p_hi, mass, proj_lo, proj_hi, n_mean, hi_mask, lo: 0.0, hi: 1.0, d_lo: 1.0, t: 0.5 });
                    }
                }
            }
        }
    }

    // Refine sub-cell step/overhang locations via 3 batched bisection probes along `[q_lo, q_hi]`.
    if !step_cells.is_empty() {
        let mut s_pts: Vec<[f32; 3]> = Vec::with_capacity(step_cells.len() * 2);
        for sc in &step_cells {
            let c = cell_of[sc.v];
            s_pts.push([0, 1, 2].map(|k| (origin[k] + (c[k] as f64 - 1.0 + sc.q_lo[k] as f64) * v64) as f32));
            s_pts.push([0, 1, 2].map(|k| (origin[k] + (c[k] as f64 - 1.0 + sc.q_hi[k] as f64) * v64) as f32));
        }
        sample(area, &s_pts, size, &mut out)?;
        asked += s_pts.len();
        let mut valid_steps: Vec<StepCell> = Vec::new();
        for (i, mut sc) in step_cells.into_iter().enumerate() {
            let d0 = out[2 * i].drawn();
            let d1 = out[2 * i + 1].drawn();
            if d0 > 0.0 && d1 < 0.0 {
                sc.d_lo = d0;
                sc.t = (d0 / (d0 - d1)).clamp(0.05, 0.95);
                valid_steps.push(sc);
            }
        }
        for _ in 0..3 {
            if valid_steps.is_empty() {
                break;
            }
            s_pts.clear();
            for sc in &valid_steps {
                let c = cell_of[sc.v];
                let q = [0, 1, 2].map(|k| sc.q_lo[k] + (sc.q_hi[k] - sc.q_lo[k]) * sc.t);
                s_pts.push([0, 1, 2].map(|k| (origin[k] + (c[k] as f64 - 1.0 + q[k] as f64) * v64) as f32));
            }
            sample(area, &s_pts, size, &mut out)?;
            asked += s_pts.len();
            for (sc, a) in valid_steps.iter_mut().zip(&out) {
                if a.drawn() > 0.0 {
                    sc.lo = sc.t;
                } else {
                    sc.hi = sc.t;
                }
                sc.t = 0.5 * (sc.lo + sc.hi);
            }
        }
        for sc in valid_steps {
            let q = [0, 1, 2].map(|k| (sc.q_lo[k] + (sc.q_hi[k] - sc.q_lo[k]) * sc.t).clamp(0.01, 0.99));
            let idx = sc.idx;
            locals[idx] = q;
            step_data_of[idx] = Some(sc);
        }
    }

    let mut vert_pts: Vec<[f32; 3]> = Vec::with_capacity(nl_verts.len() * 6);
    for (idx, &v) in nl_verts.iter().enumerate() {
        let c = cell_of[v];
        let local = locals[idx];
        let w64 = [0, 1, 2].map(|k| origin[k] + (c[k] as f64 - 1.0 + local[k] as f64) * v64);
        world_pos[v] = w64;
        mesh.positions[v] = [0, 1, 2].map(|k| (w64[k] - origin[k]) as f32);
        let wp = w64.map(|c| c as f32);
        for off in CENTRAL {
            vert_pts.push([wp[0] + off[0] * h, wp[1] + off[1] * h, wp[2] + off[2] * h]);
        }
    }

    // Step 3: sample the true 6-point SDF gradient at each QEF vertex, snap residual distance to
    // d=0, replace coarse trilinear normals with sharp analytic SDF normals, and record verified
    // sub-cell steps for 2-vertex sharp step expansion (`expand_steps`).
    sample(area, &vert_pts, size, &mut out)?;
    asked += vert_pts.len();
    let mut step_expands: Vec<StepExpand> = Vec::new();
    for (idx, &v) in nl_verts.iter().enumerate() {
        let [dxp, dxm, dyp, dym, dzp, dzm] = [
            out[6 * idx].drawn(),
            out[6 * idx + 1].drawn(),
            out[6 * idx + 2].drawn(),
            out[6 * idx + 3].drawn(),
            out[6 * idx + 4].drawn(),
            out[6 * idx + 5].drawn(),
        ];
        let (gx, gy, gz) = (dxp - dxm, dyp - dym, dzp - dzm);
        let len = (gx * gx + gy * gy + gz * gz).sqrt();
        if len > 1e-12 {
            let n_true = [gx / len, gy / len, gz / len];
            let n_tri = mesh.normals[v];
            let dot = n_true[0] * n_tri[0] + n_true[1] * n_tri[1] + n_true[2] * n_tri[2];
            let slope = (len / (2.0 * h)).clamp(0.3, 1.0);
            let d_mid = (dxp + dxm + dyp + dym + dzp + dzm) / 6.0;
            if dot > -0.2 {
                let c = cell_of[v];
                let step = (d_mid / slope).clamp(-0.35 * voxel, 0.35 * voxel) / voxel;
                let snapped_local = [0, 1, 2].map(|k| (locals[idx][k] - n_true[k] * step).clamp(0.01, 0.99));
                let w64 = [0, 1, 2].map(|k| origin[k] + (c[k] as f64 - 1.0 + snapped_local[k] as f64) * v64);
                world_pos[v] = w64;
                mesh.positions[v] = [0, 1, 2].map(|k| (w64[k] - origin[k]) as f32);
                slopes[v] = slope;
                if let Some(sc) = step_data_of[idx].take() {
                    let nm = sc.n_mean;
                    let parallel = (nm[0] * n_true[0] + nm[1] * n_true[1] + nm[2] * n_true[2]).abs();
                    let dir_ok = (sc.p_lo[0] - sc.p_hi[0]) * n_true[0] + (sc.p_lo[1] - sc.p_hi[1]) * n_true[1] + (sc.p_lo[2] - sc.p_hi[2]) * n_true[2] > 0.0;
                    if parallel < 0.65 && dir_ok {
                        let q_proj = (snapped_local[0] - sc.mass[0]) * nm[0] + (snapped_local[1] - sc.mass[1]) * nm[1] + (snapped_local[2] - sc.mass[2]) * nm[2];
                        let local_lo = [0, 1, 2].map(|k| (snapped_local[k] + nm[k] * (sc.proj_lo - q_proj)).clamp(0.01, 0.99));
                        let local_hi = [0, 1, 2].map(|k| (snapped_local[k] + nm[k] * (sc.proj_hi - q_proj)).clamp(0.01, 0.99));
                        let sep2: f32 = (0..3).map(|k| (local_hi[k] - local_lo[k]).powi(2)).sum();
                        if sep2 > 0.06 * 0.06 {
                            mesh.normals[v] = nm;
                            step_expands.push(StepExpand { v, local_lo, local_hi, n_face: nm, n_step: n_true, hi_mask: sc.hi_mask });
                            continue;
                        }
                    }
                    let b = [0, 1, 2].map(|k| nm[k] * 0.72 + n_true[k] * 0.69);
                    let blen = (b[0] * b[0] + b[1] * b[1] + b[2] * b[2]).sqrt().most(1e-12);
                    mesh.normals[v] = b.map(|x| x / blen);
                } else {
                    mesh.normals[v] = n_true;
                }
            }
        }
    }
    Ok((asked, world_pos, step_expands))
}

/// Expands detected sub-cell steps (`StepExpand`) into sharp 2-vertex architectural step geometry
/// (`v_lo` on the recessed plane + `v_hi` on the protruding plane + dedicated sharp-normal step
/// quads connecting them), then emits `mesh.indices` and returns `collar` index triples.
/// Preserves manifold watertightness across straight walls, corners, and arbitrary step
/// orientations while keeping LODs `-4`, `-3`, `-2`, `-1` geometrically identical on overhangs.
#[allow(clippy::too_many_arguments)]
fn expand_steps(
    mesh: &mut Mesh,
    slopes: &mut Vec<f32>,
    world_pos: &mut Vec<[f64; 3]>,
    cell_of: &[[usize; 3]],
    quads: &[Quad],
    steps: &[StepExpand],
    origin: [f64; 3],
    voxel: f32,
) -> Vec<u32> {
    let mut collar = Vec::new();
    if steps.is_empty() {
        mesh.indices.reserve(quads.len() * 6);
        for q in quads {
            let [a, b, c, d] = q.verts;
            if q.in_box {
                mesh.indices.extend_from_slice(&[a, b, c, a, c, d]);
            }
            if q.in_collar {
                collar.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }
        return collar;
    }

    let v64 = voxel as f64;
    #[derive(Clone, Copy)]
    struct SplitVerts {
        v_lo: u32,
        v_hi: u32,
        v_lo_s: u32,
        v_hi_s: u32,
        hi_mask: u16,
    }
    let mut split_of: Vec<Option<SplitVerts>> = vec![None; mesh.positions.len()];
    for s in steps {
        let v = s.v;
        let c = cell_of[v];
        let w_lo = [0, 1, 2].map(|k| origin[k] + (c[k] as f64 - 1.0 + s.local_lo[k] as f64) * v64);
        let w_hi = [0, 1, 2].map(|k| origin[k] + (c[k] as f64 - 1.0 + s.local_hi[k] as f64) * v64);
        let p_lo = [0, 1, 2].map(|k| (w_lo[k] - origin[k]) as f32);
        let p_hi = [0, 1, 2].map(|k| (w_hi[k] - origin[k]) as f32);
        let mat = mesh.materials[v];
        let open = mesh.open[v];
        let slope = slopes[v];

        // Reuse `v` in-place as `v_lo` (recessed plane with face normal `n_face`).
        world_pos[v] = w_lo;
        mesh.positions[v] = p_lo;
        mesh.normals[v] = s.n_face;

        let push_v = |mesh: &mut Mesh, slopes: &mut Vec<f32>, world_pos: &mut Vec<[f64; 3]>, wp: [f64; 3], p: [f32; 3], n: [f32; 3]| -> u32 {
            let id = mesh.positions.len() as u32;
            world_pos.push(wp);
            mesh.positions.push(p);
            mesh.normals.push(n);
            mesh.materials.push(mat);
            mesh.open.push(open);
            slopes.push(slope);
            id
        };
        // Outer corner `v_hi` carries the 45° bevel normal `normalize(n_face + n_step)` so the
        // coping fascia's bottom-to-top normal profile matches finer LODs (`-4`, `-3`) across
        // level boundaries instead of doubling the bright vertical strip height on coarser levels.
        let n_hi_raw = [0, 1, 2].map(|k| s.n_face[k] + s.n_step[k]);
        let n_hi_len = (n_hi_raw[0] * n_hi_raw[0] + n_hi_raw[1] * n_hi_raw[1] + n_hi_raw[2] * n_hi_raw[2]).sqrt().most(1e-12);
        let n_hi = n_hi_raw.map(|c| c / n_hi_len);
        let v_hi = push_v(mesh, slopes, world_pos, w_hi, p_hi, n_hi);
        let v_lo_s = push_v(mesh, slopes, world_pos, w_lo, p_lo, s.n_step);
        let v_hi_s = push_v(mesh, slopes, world_pos, w_hi, p_hi, s.n_step);
        split_of[v] = Some(SplitVerts { v_lo: v as u32, v_hi, v_lo_s, v_hi_s, hi_mask: s.hi_mask });
    }

    let edge_is_hi = |u: u32, edge: (u8, u8, u8, u8), hi_mask: u16| -> bool {
        let c = cell_of[u as usize];
        let d = [edge.1 as usize - c[0], edge.2 as usize - c[1], edge.3 as usize - c[2]];
        let ei = match edge.0 {
            0 => d[1] + 2 * d[2],
            1 => 4 + d[0] + 2 * d[2],
            _ => 8 + d[0] + 2 * d[1],
        };
        (hi_mask >> ei) & 1 != 0
    };

    // Half-edges of quads touching any StepCell, keyed by original unordered vertex pair so
    // opposite half-edges on different sides (LO vs HI) are bridged watertightly by sharp step quads.
    #[derive(Clone, Copy)]
    struct HalfEdge {
        key: (u32, u32),
        is_rev: bool,
        a_s: u32,
        b_s: u32,
        in_box: bool,
        in_collar: bool,
    }
    let mut half_edges: Vec<HalfEdge> = Vec::with_capacity(steps.len() * 8);

    mesh.indices.reserve(quads.len() * 6 + steps.len() * 6);
    for q in quads {
        let mut face_v = q.verts;
        let mut step_v = q.verts;
        let mut touches_step = false;
        for k in 0..4 {
            let u = q.verts[k];
            if let Some(sv) = split_of[u as usize] {
                touches_step = true;
                if edge_is_hi(u, q.edge, sv.hi_mask) {
                    face_v[k] = sv.v_hi;
                    step_v[k] = sv.v_hi_s;
                } else {
                    face_v[k] = sv.v_lo;
                    step_v[k] = sv.v_lo_s;
                }
            }
        }
        let [a, b, c, d] = face_v;
        if q.in_box {
            mesh.indices.extend_from_slice(&[a, b, c, a, c, d]);
        }
        if q.in_collar {
            collar.extend_from_slice(&[a, b, c, a, c, d]);
        }
        if touches_step {
            for k in 0..4 {
                let k2 = (k + 1) & 3;
                let (oa, ob) = (q.verts[k], q.verts[k2]);
                if split_of[oa as usize].is_none() && split_of[ob as usize].is_none() {
                    continue;
                }
                let is_rev = oa > ob;
                let key = if is_rev { (ob, oa) } else { (oa, ob) };
                // Store endpoints in canonical `(min_orig, max_orig)` order so matching `fwd` and
                // `rev` half-edges compare `a_s` (for `min_orig`) and `b_s` (for `max_orig`) directly.
                let (a_s, b_s) = if is_rev { (step_v[k2], step_v[k]) } else { (step_v[k], step_v[k2]) };
                half_edges.push(HalfEdge { key, is_rev, a_s, b_s, in_box: q.in_box, in_collar: q.in_collar });
            }
        }
    }

    half_edges.sort_unstable_by_key(|h| (h.key, h.is_rev));
    let mut i = 0;
    while i < half_edges.len() {
        let key = half_edges[i].key;
        let mut j = i + 1;
        while j < half_edges.len() && half_edges[j].key == key {
            j += 1;
        }
        // Pair each `fwd` half-edge (`oa < ob`, directed `a_s -> b_s`) with its opposite `rev`
        // half-edge (`oa > ob`, directed `b_s -> a_s`).
        let mut mid = i;
        while mid < j && !half_edges[mid].is_rev {
            mid += 1;
        }
        let pairs = (mid - i).min(j - mid);
        for p in 0..pairs {
            let f = half_edges[i + p];
            let r = half_edges[mid + p];
            if f.a_s == r.a_s && f.b_s == r.b_s {
                continue;
            }
            // Bridge `[f.b_s, f.a_s, r.a_s, r.b_s]`: matches opposite directed edges `f.b_s -> f.a_s`
            // and `r.a_s -> r.b_s` with outward step-face winding.
            let in_box = f.in_box || r.in_box;
            let in_collar = f.in_collar || r.in_collar;
            let mut emit = |tri: [u32; 3]| {
                if in_box {
                    mesh.indices.extend_from_slice(&tri);
                }
                if in_collar {
                    collar.extend_from_slice(&tri);
                }
            };
            if f.a_s != r.a_s && f.b_s != r.b_s {
                emit([f.b_s, f.a_s, r.a_s]);
                emit([f.b_s, r.a_s, r.b_s]);
            } else if f.a_s != r.a_s {
                emit([f.b_s, f.a_s, r.a_s]);
            } else {
                emit([f.b_s, f.a_s, r.b_s]);
            }
        }
        i = j;
    }

    collar
}

/// Solves a 3×3 symmetric positive-semidefinite QEF `A * dx = b` using Jacobi eigendecomposition
/// with relative eigenvalue truncation (`0.1 * max_eig`), so true corners snap without shrinkage
/// while nearly-parallel planes stay centered on the mass point instead of shooting off.
fn solve_qef3(mut a: [[f32; 3]; 3], b: [f32; 3]) -> [f32; 3] {
    let mut v = [[1.0f32, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for _ in 0..8 {
        // Pick largest off-diagonal entry.
        let (p, q) = [(0, 1), (0, 2), (1, 2)].into_iter().max_by(|&(i, j), &(k, l)| a[i][j].abs().total_cmp(&a[k][l].abs())).unwrap();
        let apq = a[p][q];
        if apq.abs() < 1e-7 {
            break;
        }
        let tau = (a[q][q] - a[p][p]) / (2.0 * apq);
        let t = if tau >= 0.0 { 1.0 / (tau + (1.0 + tau * tau).sqrt()) } else { -1.0 / (-tau + (1.0 + tau * tau).sqrt()) };
        let c = 1.0 / (1.0 + t * t).sqrt();
        let s = t * c;
        let app = a[p][p];
        let aqq = a[q][q];
        a[p][p] = c * c * app - 2.0 * s * c * apq + s * s * aqq;
        a[q][q] = s * s * app + 2.0 * s * c * apq + c * c * aqq;
        a[p][q] = 0.0;
        a[q][p] = 0.0;
        let r = 3 - p - q;
        let arp = a[r][p];
        let arq = a[r][q];
        a[r][p] = c * arp - s * arq;
        a[p][r] = a[r][p];
        a[r][q] = s * arp + c * arq;
        a[q][r] = a[r][q];
        for row in &mut v {
            let vp = row[p];
            let vq = row[q];
            row[p] = c * vp - s * vq;
            row[q] = s * vp + c * vq;
        }
    }
    let eigs = [a[0][0], a[1][1], a[2][2]];
    let max_eig = eigs[0].most(eigs[1]).most(eigs[2]);
    if max_eig < 1e-6 {
        return [0.0; 3];
    }
    let thresh = 0.1 * max_eig;
    let mut dx = [0.0f32; 3];
    for k in 0..3 {
        if eigs[k] >= thresh {
            let dot = v[0][k] * b[0] + v[1][k] * b[1] + v[2][k] * b[2];
            let coeff = dot / eigs[k];
            for i in 0..3 {
                dx[i] += v[i][k] * coeff;
            }
        }
    }
    dx
}

/// Clips `mesh.indices` against the exact chunk box `[origin, origin + side]^3` in f64 world
/// coordinates using Sutherland-Hodgman polygon clipping with canonical edge interpolation so
/// neighbouring chunks of the same level share bit-identical boundary edges, and chunks of
/// different levels meet flush on the exact boundary plane with zero gap and zero overlap.
/// Compacts unused vertices while keeping `collar` indices valid.
fn clip_to_box(mesh: &mut Mesh, world_pos: &mut Vec<[f64; 3]>, collar: &mut [u32], origin: [f64; 3], side: f64, voxel: f32) {
    use std::collections::HashMap;
    let min_area2 = (1e-6 * voxel as f64 * voxel as f64).powi(2);

    // Vertex weld table keyed by exact f64 world position bits + normal bits + material so sharp
    // crease vertices sharing a position stay distinct across clipped chunk boundaries.
    let mut weld: HashMap<([u64; 3], [u32; 3], u8), u32> = HashMap::new();
    let mut clipped: Vec<u32> = Vec::with_capacity(mesh.indices.len());

    #[derive(Clone, Copy)]
    struct Vert {
        id: u32,
        wpos: [f64; 3],
        norm: [f32; 3],
        mat: Material,
        open: f32,
    }

    let get_v = |mesh: &Mesh, world_pos: &[[f64; 3]], id: u32| Vert {
        id,
        wpos: world_pos[id as usize],
        norm: mesh.normals[id as usize],
        mat: mesh.materials[id as usize],
        open: mesh.open[id as usize],
    };

    let mut poly_a: Vec<Vert> = Vec::with_capacity(12);
    let mut poly_b: Vec<Vert> = Vec::with_capacity(12);

    let hi = [origin[0] + side, origin[1] + side, origin[2] + side];
    let planes: [(usize, f64, f64); 6] = [
        (0, origin[0], 1.0),
        (0, hi[0], -1.0),
        (1, origin[1], 1.0),
        (1, hi[1], -1.0),
        (2, origin[2], 1.0),
        (2, hi[2], -1.0),
    ];

    // A flat quad (its two triangles one after the other, `[a, b, c, a, c, d]`) is cut whole: cut
    // each triangle by itself, its diagonal left a point of its own on the face, and twice the
    // edges there, each with its skirt. Both chunks that share it find it as flat.
    let flat = |p: [[f64; 3]; 4]| -> bool {
        let turned = |a: [f64; 3], b: [f64; 3], c: [f64; 3]| -> Option<[f64; 3]> {
            let (u, w) = ([0, 1, 2].map(|i| b[i] - a[i]), [0, 1, 2].map(|i| c[i] - a[i]));
            let x = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
            let len = (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt();
            (len > min_area2.sqrt()).then(|| x.map(|c| c / len))
        };
        let [a, b, c, d] = p;
        // By either diagonal the same way: flat, and no corner turned in.
        let n = [turned(a, b, c), turned(a, c, d), turned(b, c, d), turned(d, a, b)];
        n[0].is_some_and(|n0| n.iter().all(|m| m.is_some_and(|m| n0[0] * m[0] + n0[1] * m[1] + n0[2] * m[2] >= FLAT as f64)))
    };

    let orig_indices = std::mem::take(&mut mesh.indices);
    let tris = orig_indices.as_chunks::<3>().0;
    let mut next = 0;
    while next < tris.len() {
        let tri = tris[next];
        next += 1;
        poly_a.clear();
        poly_a.extend(tri.map(|v| get_v(mesh, world_pos, v)));
        // Fast accept: completely inside [origin, hi]^3.
        let inside = |v: &Vert| (0..3).all(|a| v.wpos[a] >= origin[a] && v.wpos[a] <= hi[a]);
        if let Some(&[a, c, d]) = tris.get(next)
            && a == tri[0]
            && c == tri[2]
        {
            let last = get_v(mesh, world_pos, d);
            if !(poly_a.iter().all(inside) && inside(&last)) && flat([poly_a[0].wpos, poly_a[1].wpos, poly_a[2].wpos, last.wpos]) {
                poly_a.push(last);
                next += 1;
            }
        }
        if poly_a.len() == 3 && poly_a.iter().all(inside) {
            clipped.extend_from_slice(&tri);
            continue;
        }
        // Fast reject: completely strictly outside one plane.
        let outside_any = planes.iter().any(|&(axis, plane, sign)| poly_a.iter().all(|v| (v.wpos[axis] - plane) * sign < 0.0));
        if outside_any {
            continue;
        }

        for &(axis, plane, sign) in &planes {
            if poly_a.is_empty() {
                break;
            }
            poly_b.clear();
            let n = poly_a.len();
            for i in 0..n {
                let a = poly_a[i];
                let b = poly_a[(i + 1) % n];
                let da = (a.wpos[axis] - plane) * sign;
                let db = (b.wpos[axis] - plane) * sign;
                let in_a = da >= 0.0;
                let in_b = db >= 0.0;
                if in_a {
                    poly_b.push(a);
                }
                if in_a != in_b {
                    // Canonicalize endpoint order by f64 world position so adjacent triangles and
                    // adjacent chunks compute the exact same interpolated vertex bit-for-bit.
                    let swap = (a.wpos[0], a.wpos[1], a.wpos[2]) > (b.wpos[0], b.wpos[1], b.wpos[2]);
                    let (p0, p1) = if swap { (b, a) } else { (a, b) };
                    let denom = p1.wpos[axis] - p0.wpos[axis];
                    let t = if denom.abs() > 1e-12 { ((plane - p0.wpos[axis]) / denom).clamp(0.0, 1.0) } else { 0.5 };
                    let mut wpos = [0, 1, 2].map(|k| p0.wpos[k] + (p1.wpos[k] - p0.wpos[k]) * t);
                    wpos[axis] = plane;
                    let tf = t as f32;
                    let nr = [0, 1, 2].map(|k| p0.norm[k] + (p1.norm[k] - p0.norm[k]) * tf);
                    let nlen = (nr[0] * nr[0] + nr[1] * nr[1] + nr[2] * nr[2]).sqrt().most(1e-20);
                    let norm = nr.map(|c| c / nlen);
                    let open = p0.open + (p1.open - p0.open) * tf;
                    let mat = if t < 0.5 { p0.mat } else { p1.mat };
                    let key = (wpos.map(f64::to_bits), norm.map(f32::to_bits), mat as u8);
                    let id = *weld.entry(key).or_insert_with(|| {
                        let id = mesh.positions.len() as u32;
                        let pos = [0, 1, 2].map(|k| (wpos[k] - origin[k]) as f32);
                        world_pos.push(wpos);
                        mesh.positions.push(pos);
                        mesh.normals.push(norm);
                        mesh.materials.push(mat);
                        mesh.open.push(open);
                        id
                    });
                    poly_b.push(Vert { id, wpos, norm, mat, open });
                }
            }
            // Remove consecutive duplicates created when a vertex lies on the clip plane.
            poly_a.clear();
            for &v in &poly_b {
                if poly_a.last().is_none_or(|prev| prev.id != v.id) {
                    poly_a.push(v);
                }
            }
            if poly_a.len() > 1 && poly_a.first().unwrap().id == poly_a.last().unwrap().id {
                poly_a.pop();
            }
        }

        if poly_a.len() >= 3 {
            let a = poly_a[0];
            for k in 1..poly_a.len() - 1 {
                let (b, c) = (poly_a[k], poly_a[k + 1]);
                if a.id == b.id || b.id == c.id || c.id == a.id {
                    continue;
                }
                let u = [0, 1, 2].map(|i| b.wpos[i] - a.wpos[i]);
                let w = [0, 1, 2].map(|i| c.wpos[i] - a.wpos[i]);
                let cx = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
                let area2 = cx[0] * cx[0] + cx[1] * cx[1] + cx[2] * cx[2];
                if area2 > min_area2 {
                    clipped.extend_from_slice(&[a.id, b.id, c.id]);
                }
            }
        }
    }

    // Compact to vertices still referenced by either `clipped` or `collar`.
    let mut new_of = vec![u32::MAX; mesh.positions.len()];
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
    out.indices.reserve(clipped.len());
    for v in clipped {
        let k = keep(v, &mut out);
        out.indices.push(k);
    }
    for c in collar.iter_mut() {
        *c = keep(*c, &mut out);
    }
    *mesh = out;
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
    // A vertex may be moved only if it lies strictly inside the interior (more than one voxel from
    // every face of `[0, side]^3`), so clipped boundary vertices and their immediate neighbours
    // never move and chunks still meet bit-identically.
    let side = CELLS as f32 * voxel;
    let margin = 1.01 * voxel;
    let fixed: Vec<bool> = mesh
        .positions
        .iter()
        .map(|p| p.iter().any(|&c| c <= margin || c >= side - margin))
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
const SHADE_WEIGHT: f32 = 0.65;

/// How far out the chunk `key` is asked for its shading, seen by the viewer whose finest level is
/// `viewer`, and how much of the sky what is found there takes at most. A chunk too coarse to ask
/// as near as the viewer's own reach asks a voxel out and darkens by so much less: what the finer
/// levels darken in a band as wide as the viewer's reach, spread over a voxel. Asked a voxel out
/// and darkened in full, an area's distance being 5 cm short there (`SHADE_VOXELS`) took a quarter
/// of the tiny's sky at voxels of 12 cm and none beside them: a dark band down the wall.
pub(crate) fn shade_reach(key: Key, viewer: i32) -> (f32, f32) {
    let own = SHADE_REACH * level_size(viewer);
    let reach = own.most(SHADE_VOXELS * key.voxel() as f32);
    (reach, SHADE_WEIGHT * own / reach)
}

/// How far beyond its own box what is in the world can change how the chunk `key` is drawn, for the
/// viewer whose finest level is `viewer`: its shading asks `shade_reach` out from a surface up to a
/// cell beyond the box, and sees what is as far again from there; its corners, skirts and collar
/// ask two voxels out, and see the surface of the cells they are in.
pub(crate) fn drawn_within(key: Key, viewer: i32) -> f64 {
    4.0 * key.voxel() + 2.0 * shade_reach(key, viewer).0 as f64
}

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
#[allow(clippy::too_many_arguments)]
fn shade(area: &mut dyn Region, mesh: &mut Mesh, slopes: &[f32], to_surface: &[f32], origin: [f64; 3], size: f32, reach: f32, weight: f32) -> Result<usize> {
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
        *open -= weight * (alone - a.drawn()).most(0.0) / alone;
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
    // Key edges by exact endpoint position bits so sharp internal step creases (two distinct vertex
    // indices with different normals sharing exact positions) are recognized as interior edges and
    // never sprout internal skirts.
    let pkey = |v: u32| -> [u32; 3] { mesh.positions[v as usize].map(|c| if c == 0.0 { 0.0f32.to_bits() } else { c.to_bits() }) };
    let mut edges: Vec<([u32; 3], [u32; 3], u32, u32)> = Vec::with_capacity(mesh.indices.len());
    for t in mesh.indices.as_chunks::<3>().0 {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (pa, pb) = (pkey(a), pkey(b));
            if pa <= pb {
                edges.push((pa, pb, a, b));
            } else {
                edges.push((pb, pa, a, b));
            }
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
/// collar vertex duplicated and recessed into the solid along its normal (no deeper than the solid
/// beneath it, so a collar never pokes through a thin wall or bench), keeping it hidden behind
/// same-level neighbours while sealing holes where a rough surface grazes a level boundary.
fn add_collar(area: &mut dyn Region, mesh: &mut Mesh, collar: &[u32], recess: f32, origin: [f64; 3], size: f32) -> Result<usize> {
    if collar.is_empty() {
        return Ok(0);
    }
    let mut ends: Vec<u32> = collar.to_vec();
    ends.sort_unstable();
    ends.dedup();
    const FRACS: [f32; 3] = [1.0, 0.5, 0.2];
    let mut points = Vec::with_capacity(ends.len() * FRACS.len());
    for &v in &ends {
        let (p, n) = (mesh.positions[v as usize], mesh.normals[v as usize]);
        for f in FRACS {
            let t = recess * f;
            points.push([0, 1, 2].map(|a| (origin[a] + (p[a] - n[a] * t) as f64) as f32));
        }
    }
    let mut out = Vec::new();
    sample(area, &points, size, &mut out)?;
    let mut map = vec![u32::MAX; mesh.positions.len()];
    for (e, &v) in ends.iter().enumerate() {
        let mut best = 0.0f32;
        for (k, &f) in FRACS.iter().enumerate() {
            if out[e * FRACS.len() + k].drawn() < 0.0 {
                best = recess * f;
                break;
            }
        }
        let (p, n) = (mesh.positions[v as usize], mesh.normals[v as usize]);
        let id = mesh.positions.len() as u32;
        mesh.positions.push([0, 1, 2].map(|i| p[i] - n[i] * best));
        mesh.normals.push(n);
        mesh.materials.push(mesh.materials[v as usize]);
        mesh.open.push(mesh.open[v as usize]);
        map[v as usize] = id;
    }
    mesh.indices.reserve(collar.len());
    for &v in collar {
        mesh.indices.push(map[v as usize]);
    }
    Ok(points.len())
}

/// Draws the chunk's solid on its own faces wherever the next finer level has air there: each cell
/// of a face that is solid here, and the cells about it, and that one of the finer level's corners
/// on it (its grid's, asked for its viewer) finds open, is a quad facing out of the chunk.
///
/// Beside a chunk of its own level, which has the same solid there, or a coarser one that has too,
/// it is hidden; beside a finer one it is the end of a hollow this level does not have. The tiny in
/// the pond's rock, in the crack to the grotto, with the eye still under the arch a person sees,
/// saw the sky through the rock: at voxels of 1.6 cm (a viewer of 31 cm) crack and grotto are
/// solid, so nothing was drawn past the voxels of 8 mm, 75 cm on (played by hand, 2026-12-11).
/// `rings::open` is of the eye alone, and of no help to who looks into a hollow from outside it.
///
/// Asked as the corners are, coarsely first: a block of cells whose middle the finer viewer finds
/// deeper in the solid than its corners are away is not asked further, so a chunk far within the
/// ground asks six points, and one in the air none. `shading` is the viewer the chunk is shaded
/// for (`shade`), if it is. Gives how many points it asked.
fn add_lids(area: &mut dyn Region, lids: &mut Mesh, key: Key, distance: &[f32], material: &[Material], shading: Option<i32>) -> Result<usize> {
    let index = |i: [usize; 3]| (i[0] * CORNERS + i[1]) * CORNERS + i[2];
    let (origin, voxel) = (key.origin(), key.voxel());
    // The finer level beside this one is asked for its own viewer, or this one's where that is
    // finer (in a hollow, `Key::capped`).
    let size = level_size(key.asked.min(key.level - 1));
    let mut out = Vec::new();
    let mut asked = 0;
    for axis in 0..3 {
        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
        for far in [false, true] {
            // Places on the face in half voxels, the finer level's grid.
            let place = |at: [usize; 2]| -> [f64; 3] {
                let mut g = [0.0; 3];
                g[axis] = if far { CELLS as f64 } else { 0.0 };
                g[u] = at[0] as f64 * 0.5;
                g[v] = at[1] as f64 * 0.5;
                g
            };
            let world = |g: [f64; 3]| -> [f32; 3] { [0, 1, 2].map(|a| (origin[a] + g[a] * voxel) as f32) };
            let corner = |at: [usize; 2]| {
                let mut i = [0; 3];
                i[axis] = if far { CELLS + 1 } else { 1 };
                i[u] = at[0] + 1;
                i[v] = at[1] + 1;
                index(i)
            };
            // Solid, and a cell deep in it: nearer its surface the skirt hangs already, and a lid in
            // the same place would flicker through it along every line between levels.
            let solid = |c: [usize; 2]| {
                let mut i = [0; 3];
                i[axis] = if far { CELLS + 1 } else { 1 };
                (0..16).all(|k| {
                    i[u] = c[0] + k % 4;
                    i[v] = c[1] + k / 4;
                    distance[index(i)] < 0.0
                })
            };
            // Blocks of cells that may hold a lid: their lowest cell, and how many each way.
            let mut blocks = vec![([0usize; 2], CELLS)];
            let mut cells = Vec::new();
            while !blocks.is_empty() {
                blocks.retain(|&(lo, n)| (lo[0]..lo[0] + n).any(|a| (lo[1]..lo[1] + n).any(|b| solid([a, b]))));
                let middles: Vec<[f32; 3]> = blocks.iter().map(|&(lo, n)| world(place(lo.map(|c| 2 * c + n)))).collect();
                sample(area, &middles, size, &mut out)?;
                asked += middles.len();
                let mut finer = Vec::new();
                for (&(lo, n), a) in blocks.iter().zip(&out) {
                    let reach = n as f64 * 0.5 * 2f64.sqrt() * voxel;
                    if (a.drawn() as f64) < -reach {
                        continue;
                    }
                    if n == 1 {
                        cells.push(lo);
                        continue;
                    }
                    let h = n / 2;
                    finer.extend([[0, 0], [h, 0], [0, h], [h, h]].map(|o| ([lo[0] + o[0], lo[1] + o[1]], h)));
                }
                blocks = finer;
            }
            if cells.is_empty() {
                continue;
            }
            // The finer level's corners on the cells left, each asked once.
            let mut ends: Vec<[usize; 2]> = cells.iter().flat_map(|c| (0..9).map(move |k| [2 * c[0] + k % 3, 2 * c[1] + k / 3])).collect();
            ends.sort_unstable();
            ends.dedup();
            let points: Vec<[f32; 3]> = ends.iter().map(|&e| world(place(e))).collect();
            sample(area, &points, size, &mut out)?;
            asked += points.len();
            let found = |at: [usize; 2]| &out[ends.binary_search(&at).expect("asked above")];
            let mut vertex_of = std::collections::HashMap::new();
            for c in cells {
                if (0..9).all(|k| found([2 * c[0] + k % 3, 2 * c[1] + k / 3]).drawn() < 0.0) {
                    continue;
                }
                let quad = [[0, 0], [1, 0], [1, 1], [0, 1]].map(|o| {
                    let at = [c[0] + o[0], c[1] + o[1]];
                    *vertex_of.entry(at).or_insert_with(|| {
                        let mut normal = [0.0; 3];
                        normal[axis] = if far { 1.0 } else { -1.0 };
                        // The hollow's own walls (what the finer viewer finds nearest), except where
                        // what is drawn here is water.
                        let (own, near) = (material[corner(at)], found(at.map(|a| 2 * a)).material);
                        lids.positions.push(place(at.map(|a| 2 * a)).map(|g| (g * voxel) as f32));
                        lids.normals.push(normal);
                        lids.materials.push(if own.is_solid() && near.is_solid() { near } else { own });
                        lids.open.push(1.0);
                        lids.positions.len() as u32 - 1
                    })
                });
                // Counter-clockwise seen from outside the chunk.
                let [a, b, c, d] = if far { quad } else { [quad[0], quad[3], quad[2], quad[1]] };
                lids.indices.extend_from_slice(&[a, b, c, a, c, d]);
            }
        }
    }
    // Shaded as the finer level shades the walls beside them.
    if let Some(viewer) = shading
        && !lids.positions.is_empty()
    {
        let (reach, weight) = shade_reach(key, viewer);
        let n = lids.positions.len();
        asked += shade(area, lids, &vec![1.0; n], &vec![0.0; n], origin, size, reach, weight)?;
    }
    Ok(asked)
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
