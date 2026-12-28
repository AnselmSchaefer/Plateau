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
//! - **Nothing built is lost between the corners** (`lost`): where a player's strokes left something
//!   too thin for the chunk's cells to show, the chunk is made of parts with finer cells
//!   (`make_or_finer`), which end at its faces as the finer level itself would.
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
/// Water is level where its normal is at least so upright (cos), and its strip runs so far beneath it,
/// of the strip's own depth.
const LEVEL_WATER: f32 = 0.95;
const WATER_SEAM: f32 = 0.01;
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
    /// Adds all of `other`'s triangles, `by` so much further on.
    pub(crate) fn append_at(&mut self, other: &Mesh, by: [f32; 3]) {
        let first = self.positions.len() as u32;
        self.positions.extend(other.positions.iter().map(|p| [0, 1, 2].map(|a| p[a] + by[a])));
        self.normals.extend(&other.normals);
        self.materials.extend(&other.materials);
        self.open.extend(&other.open);
        self.indices.extend(other.indices.iter().map(|i| first + i));
    }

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

/// How thick, in cells of its own, what a player built must be for a chunk to be made of finer ones where
/// it would lose it (`lost`): three to seven pixels where the chunks of a level are. Cells of a quarter
/// of its own are the finest that takes.
const WORTH: f32 = 0.4;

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
    /// Whether it is made of finer chunks where it would lose something a player built (`lost`).
    pub finer: bool,
}

impl Default for Making {
    fn default() -> Self {
        Making { coarse: true, skirts: true, shading: true, shade: None, simplify: true, finer: true }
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
/// edits dug (`scatter::place`, `WORLD_PLAN.md` phase Q). `finer`: where what it is made of is kept,
/// if it is made of finer ones (`lost`), with `log`'s revision.
pub fn make_scattered(area: &mut dyn Region, key: Key, viewer: i32, scatters: &crate::scatter::Scatters, log: Option<&crate::compose::ComposedLog>, finer: Option<&crate::lost::Finer>) -> Result<Made> {
    let _span = tracing::info_span!("chunk", level = key.level).entered();
    let started = std::time::Instant::now();
    crate::spent::take();
    let kinds = crate::scatter::kinds_for(scatters, key, log);
    let carves = log.map_or(&[][..], |l| l.edits.edits());
    let mut made = make_timed(area, key, Making { shade: Some(viewer), ..Making::default() }, Some((&kinds, viewer, carves)), Finely { worth: worth_of(key), kept: finer.zip(log).map(|(f, l)| (f, l.revision(), viewer)) }, None)?;
    made.scatter_kinds = kinds;
    let mut spent = crate::spent::take();
    spent.meshing = started.elapsed().saturating_sub(spent.area + spent.edits + spent.elements);
    made.spent = spent;
    Ok(made)
}

pub fn make_with(area: &mut dyn Region, key: Key, making: Making) -> Result<Made> {
    let started = std::time::Instant::now();
    crate::spent::take();
    let mut made = make_timed(area, key, making, None, Finely { worth: worth_of(key), kept: None }, None)?;
    // A region that is not `Composed` does not tell its asking apart: it counts as meshing.
    let mut spent = crate::spent::take();
    spent.meshing = started.elapsed().saturating_sub(spent.area + spent.edits + spent.elements);
    made.spent = spent;
    Ok(made)
}

/// What the chunk `key` is made finer for must be so thick, in metres.
fn worth_of(key: Key) -> f32 {
    WORTH * key.voxel() as f32
}

/// How a chunk is made of finer ones, if it is.
#[derive(Clone, Copy)]
struct Finely<'a> {
    /// How thick what is lost must be (`worth_of`), for all of them alike.
    worth: f32,
    /// Where they are kept, the world's revision, and whose finest level they are for.
    kept: Option<(&'a crate::lost::Finer, u64, i32)>,
}

/// The chunk `key` made of the eight within it, each as fine as it needs to be (`lost`): what is
/// built there keeps its shape, and the chunk its place among the others. Its surface before it is
/// simplified goes to `surface` too.
fn made_of_finer(area: &mut dyn Region, key: Key, making: Making, finely: Finely<'_>, mut surface: Option<&mut Mesh>) -> Result<Made> {
    use crate::lost::Part;
    let (mut all, mut samples) = (Mesh::default(), 0);
    for child in key.children() {
        let child = child.capped(key.asked);
        let by = [0, 1, 2].map(|a| (child.origin()[a] - key.origin()[a]) as f32);
        let mut take = |mesh: Option<&Mesh>, bare: &Mesh| {
            mesh.into_iter().for_each(|m| all.append_at(m, by));
            if let Some(surface) = &mut surface {
                surface.append_at(bare, by);
            }
        };
        let kept = finely.kept.and_then(|(finer, revision, viewer)| finer.get(child, viewer, revision));
        if let Some(Part::Whole(part)) = &kept {
            take(part.0.as_ref(), &part.1);
            continue;
        }
        let mut bare = Mesh::default();
        let of_finer = matches!(kept, Some(Part::OfFiner));
        let (made, of_finer) = if of_finer { (made_of_finer(area, child, making, finely, Some(&mut bare))?, true) } else { make_or_finer(area, child, making, None, finely, Some(&mut bare))? };
        samples += made.samples;
        take(made.mesh.as_ref(), &bare);
        if let Some((finer, revision, viewer)) = finely.kept {
            finer.put(child, viewer, revision, if of_finer { Part::OfFiner } else { Part::Whole(std::sync::Arc::new((made.mesh, bare))) });
        }
    }
    let mesh = (!all.indices.is_empty()).then_some(all);
    Ok(Made { mesh, scattered: Vec::new(), scatter_kinds: Vec::new(), samples, spent: Spent::default() })
}

/// What stands on a chunk: the kinds it may hold, whose finest level it is for, and the world's edits.
type OnIt<'a> = Option<(&'a [crate::scatter::Kind], i32, &'a [crate::edit::Edit])>;

fn make_timed(area: &mut dyn Region, key: Key, making: Making, scatter: OnIt<'_>, finely: Finely<'_>, surface: Option<&mut Mesh>) -> Result<Made> {
    make_or_finer(area, key, making, scatter, finely, surface).map(|(made, _)| made)
}

/// `make_timed`, and whether it was made of finer ones.
fn make_or_finer(area: &mut dyn Region, key: Key, making: Making, scatter: OnIt<'_>, finely: Finely<'_>, surface: Option<&mut Mesh>) -> Result<(Made, bool)> {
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
    let far = point([CELLS as f64; 3]);
    if making.finer && voxel as f32 > finely.worth && area.built(origin.map(|c| c as f32), far) {
        let _span = tracing::info_span!("chunk_lost").entered();
        let corners = crate::lost::Corners { side: CORNERS, at: &corner_point, distance: &distance, cell: voxel as f32 };
        let (lost, asked) = crate::lost::between(area, &corners, &ask, size, finely.worth)?;
        samples += asked;
        if lost {
            let mut bare = Mesh::default();
            let mut made = made_of_finer(area, key, making, finely, (scatter.is_some() || surface.is_some()).then_some(&mut bare))?;
            made.samples += samples;
            // What is scattered is as dense as on the chunks beside it: this one's own.
            if let Some((kinds, viewer, carves)) = scatter {
                let (placed, asked) = crate::scatter::place_counted(area, kinds, key, viewer, &bare, carves)?;
                (made.scattered, made.samples) = (placed, made.samples + asked);
            }
            if let Some(surface) = surface {
                surface.append_at(&bare, [0.0; 3]);
            }
            return Ok((made, true));
        }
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
        return Ok((Made { mesh, scattered: Vec::new(), scatter_kinds: Vec::new(), samples, spent: Spent::default() }, false));
    }
    let shading = tracing::info_span!("chunk_shade").entered();
    let (asked_sharp, mut world_pos, steps) = sharpen(area, &mut mesh, &mut slopes, &cell_of, &locals_init, &non_linear, &distance, origin, size, voxel as f32)?;
    samples += asked_sharp;
    let mut collar = expand_steps(&mut mesh, &mut slopes, &mut world_pos, &cell_of, &quads, &steps, origin, voxel as f32);
    let (asked, to_surface) = surface_materials(area, &mut mesh, &slopes, origin, size, voxel as f32)?;
    samples += asked;
    let mut is_crease = vec![false; mesh.positions.len()];
    if making.shading {
        let (reach, weight) = shade_reach(key, making.shade.unwrap_or(key.asked));
        let (asked_shade, creases) = shade(area, &mut mesh, &slopes, &to_surface, &collar, origin, size, voxel as f32, reach, weight)?;
        samples += asked_shade;
        is_crease = creases;
    }
    drop(shading);
    // Clip owned triangles cleanly to the chunk's exact world box `[0, side]^3` using f64 world
    // coordinates so neighbouring chunks of the same level share bit-identical boundary edges and
    // different LOD levels meet flush with zero gap and zero overlap.
    clip_to_box(&mut mesh, &mut world_pos, &mut slopes, &mut is_crease, &mut collar, origin, (CELLS as f64) * voxel, voxel as f32);
    if mesh.indices.is_empty() && collar.is_empty() && lids.indices.is_empty() {
        return Ok((Made { mesh: None, scattered: Vec::new(), scatter_kinds: Vec::new(), samples, spent: Spent::default() }, false));
    }
    // Refine mixed-material boundaries down to half the viewer's finest voxel size so thin surface
    // coats and patches (such as moss at the foot of a stone wall) stay smooth and keep the same
    // silhouette, normals, and shading across LOD rings instead of jumping as the player approaches.
    if !mesh.indices.is_empty() && key.level >= viewer {
        let _span = tracing::info_span!("chunk_materials").entered();
        samples += refine_material_boundaries(area, &mut mesh, &mut world_pos, &mut slopes, &mut is_crease, key, viewer, size, making.shading)?;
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
    if let Some(surface) = surface {
        surface.append_at(&mesh, [0.0; 3]);
    }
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
    Ok((Made { mesh: Some(mesh), scattered, scatter_kinds: Vec::new(), samples, spent: Spent::default() }, false))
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

    let mut out = Vec::new();
    let mut asked = 0usize;

    // Project linear-cell vertices (`!non_linear[v]`) onto `d = 0` along their surface normal.
    // On flat walls or slabs whose SDF has a slope change or conservative outer bound (e.g.
    // `if coarse > 0.1 { coarse - 0.05 }`), all 4 cell edges share the same difference so `is_nl`
    // stays false; naive linear interpolation shifts the entire flat wall outward by up to ~1.5 cm
    // on coarse chunks. Most flat terrain vertices already satisfy `|d0| <= tol` and take 0 steps.
    let lin_verts: Vec<usize> = non_linear.iter().enumerate().filter_map(|(v, &nl)| (!nl).then_some(v)).collect();
    if !lin_verts.is_empty() {
        let lin_tol = 0.002 * voxel;
        let mut lin_pts: Vec<[f32; 3]> = lin_verts.iter().map(|&v| world_pos[v].map(|c| c as f32)).collect();
        sample(area, &lin_pts, size, &mut out)?;
        asked += lin_pts.len();

        struct LinTrack {
            v: usize,
            local: [f32; 3],
            t_prev: f32,
            d_prev: f32,
            t_cur: f32,
        }
        let mut active_lin: Vec<LinTrack> = Vec::new();
        for (&v, a) in lin_verts.iter().zip(&out) {
            let d0 = a.drawn();
            if d0.abs() > lin_tol {
                let slope = slopes[v].clamp(0.3, 1.0);
                let dt = -(d0 / slope).clamp(-0.45 * voxel, 0.45 * voxel) / voxel;
                active_lin.push(LinTrack { v, local: locals_init[v], t_prev: 0.0, d_prev: d0, t_cur: dt });
            }
        }
        for iter in 0..3 {
            if active_lin.is_empty() {
                break;
            }
            lin_pts.clear();
            for lt in &active_lin {
                let c = cell_of[lt.v];
                let n = mesh.normals[lt.v];
                let loc = [0, 1, 2].map(|k| (lt.local[k] + n[k] * lt.t_cur).clamp(0.01, 0.99));
                let w64 = [0, 1, 2].map(|k| origin[k] + (c[k] as f64 - 1.0 + loc[k] as f64) * v64);
                world_pos[lt.v] = w64;
                mesh.positions[lt.v] = [0, 1, 2].map(|k| (w64[k] - origin[k]) as f32);
                lin_pts.push(w64.map(|c| c as f32));
            }
            if iter == 2 {
                break;
            }
            sample(area, &lin_pts, size, &mut out)?;
            asked += lin_pts.len();
            let mut next_lin = Vec::new();
            for (mut lt, a) in active_lin.into_iter().zip(&out) {
                let d1 = a.drawn();
                if d1.abs() <= lin_tol {
                    continue;
                }
                let dd = lt.d_prev - d1;
                let step = if dd.abs() > 1e-5 {
                    let s = d1 * (lt.t_cur - lt.t_prev) / dd;
                    s.clamp(-0.35, 0.35)
                } else {
                    -(d1 / slopes[lt.v].clamp(0.3, 1.0)).clamp(-0.35 * voxel, 0.35 * voxel) / voxel
                };
                lt.t_prev = lt.t_cur;
                lt.d_prev = d1;
                lt.t_cur = (lt.t_cur + step).clamp(-0.6, 0.6);
                next_lin.push(lt);
            }
            active_lin = next_lin;
        }
    }

    let nl_verts: Vec<usize> = non_linear.iter().enumerate().filter_map(|(v, &nl)| nl.then_some(v)).collect();
    if nl_verts.is_empty() {
        return Ok((asked, world_pos, Vec::new()));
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
        /// For corner step cells (where two perpendicular faces meet a horizontal/vertical
        /// overhang, so `all_parallel` is false), stores `(pos_lo, pos_hi, step_axis)` solved via
        /// separate 2D QEFs on the recessed and protruding strata.
        corner: Option<([f32; 3], [f32; 3], usize)>,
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
                        step_cells.push(StepCell { idx, v, q_lo, q_hi, p_lo, p_hi, mass, proj_lo, proj_hi, n_mean, hi_mask, corner: None, lo: 0.0, hi: 1.0, d_lo: 1.0, t: 0.5 });
                    }
                }
            } else if count >= 3 {
                // Detect corner sub-cell step/overhang (e.g. a wall coping overhang turning a 90°
                // wall corner or ending at a gate jamb): all crossings lie on walls perpendicular
                // to a step axis `sa` (`|n[sa]| < 0.35`), split into two strata (`p[sa] < 0.5` vs
                // `>= 0.5`) whose solved 2D QEF corners shift laterally across the overhang.
                for sa in [1usize, 0, 2] {
                    if !(0..count).all(|k| crossings_n[k][sa].abs() < 0.35) {
                        continue;
                    }
                    let (mut c0, mut c1) = (0usize, 0usize);
                    let (mut m0, mut m1) = ([0.0f32; 3], [0.0f32; 3]);
                    for &p in crossings_p.iter().take(count) {
                        if p[sa] < 0.5 {
                            for j in 0..3 {
                                m0[j] += p[j];
                            }
                            c0 += 1;
                        } else {
                            for j in 0..3 {
                                m1[j] += p[j];
                            }
                            c1 += 1;
                        }
                    }
                    if c0 < 2 || c1 < 2 {
                        continue;
                    }
                    for j in 0..3 {
                        m0[j] /= c0 as f32;
                        m1[j] /= c1 as f32;
                    }
                    let solve_stratum = |is_hi: bool, m: [f32; 3]| -> [f32; 3] {
                        let mut mat = [[0.0f32; 3]; 3];
                        let mut rhs_v = [0.0f32; 3];
                        for k in 0..count {
                            if (crossings_p[k][sa] >= 0.5) != is_hi {
                                continue;
                            }
                            let mut n = crossings_n[k];
                            n[sa] = 0.0;
                            let nl = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                            if nl < 1e-6 {
                                continue;
                            }
                            n = n.map(|x| x / nl);
                            let p = crossings_p[k];
                            let rhs = n[0] * (p[0] - m[0]) + n[1] * (p[1] - m[1]) + n[2] * (p[2] - m[2]) + crossings_s[k];
                            for r in 0..3 {
                                rhs_v[r] += n[r] * rhs;
                                for col in 0..3 {
                                    mat[r][col] += n[r] * n[col];
                                }
                            }
                        }
                        let dx = solve_qef3(mat, rhs_v);
                        [0, 1, 2].map(|j| if j == sa { m[j].clamp(0.01, 0.99) } else { (m[j] + dx[j]).clamp(0.01, 0.99) })
                    };
                    let pos0 = solve_stratum(false, m0);
                    let pos1 = solve_stratum(true, m1);
                    let mut delta = [0, 1, 2].map(|j| if j == sa { 0.0 } else { pos1[j] - pos0[j] });
                    let sep = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
                    if sep <= 0.08 {
                        continue;
                    }
                    let proj = delta[0] * n_mean[0] + delta[1] * n_mean[1] + delta[2] * n_mean[2];
                    if proj.abs() <= 0.05 {
                        continue;
                    }
                    let (hi_is_top, pos_lo, pos_hi) = if proj > 0.0 {
                        (true, pos0, pos1)
                    } else {
                        delta = delta.map(|x| -x);
                        (false, pos1, pos0)
                    };
                    let mut hi_mask = 0u16;
                    for k in 0..count {
                        if (crossings_p[k][sa] >= 0.5) == hi_is_top {
                            hi_mask |= 1u16 << crossings_ei[k];
                        }
                    }
                    // Shift probe point slightly inward along the component of `-n_mean` orthogonal
                    // to `delta` so on a gate corner (where one face does not step) the probe sits
                    // cleanly inside the wall solid rather than right on the non-stepping plane.
                    let d_dir = delta.map(|x| x / sep);
                    let mut n_flat = n_mean;
                    n_flat[sa] = 0.0;
                    let nd = n_flat[0] * d_dir[0] + n_flat[1] * d_dir[1] + n_flat[2] * d_dir[2];
                    let n_perp = [0, 1, 2].map(|j| n_flat[j] - nd * d_dir[j]);
                    let mid_uv = [0, 1, 2].map(|j| (0.5 * (pos_lo[j] + pos_hi[j]) - 0.08 * n_perp[j]).clamp(0.01, 0.99));
                    let mut q_lo = mid_uv;
                    let mut q_hi = mid_uv;
                    q_lo[sa] = pos_lo[sa];
                    q_hi[sa] = pos_hi[sa];
                    step_cells.push(StepCell {
                        idx,
                        v,
                        q_lo,
                        q_hi,
                        p_lo: pos_lo,
                        p_hi: pos_hi,
                        mass,
                        proj_lo: 0.0,
                        proj_hi: 0.0,
                        n_mean,
                        hi_mask,
                        corner: Some((pos_lo, pos_hi, sa)),
                        lo: 0.0,
                        hi: 1.0,
                        d_lo: 1.0,
                        t: 0.5,
                    });
                    break;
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

    // Step 3a: evaluate exact `d` at each non-step QEF vertex and project any vertex that overshot
    // the surface (e.g. QEF tangent-plane intersection outside a rounded corner on a coarse voxel)
    // cleanly onto `d = 0` in up to 3 batched Newton/secant iterations. Vertices already on `d = 0`
    // (such as exact 90° sharp corners) stay completely untouched, avoiding 6-point average pull-in.
    {
        let nl_tol = 0.002 * voxel;
        let mut center_pts: Vec<[f32; 3]> = Vec::with_capacity(nl_verts.len());
        let mut center_idx: Vec<usize> = Vec::with_capacity(nl_verts.len());
        for (idx, &v) in nl_verts.iter().enumerate() {
            if step_data_of[idx].is_some() {
                continue;
            }
            let c = cell_of[v];
            let local = locals[idx];
            let w64 = [0, 1, 2].map(|k| origin[k] + (c[k] as f64 - 1.0 + local[k] as f64) * v64);
            center_idx.push(idx);
            center_pts.push(w64.map(|x| x as f32));
        }
        if !center_pts.is_empty() {
            sample(area, &center_pts, size, &mut out)?;
            asked += center_pts.len();
            struct NlTrack {
                idx: usize,
                v: usize,
                base: [f32; 3],
                t_prev: f32,
                d_prev: f32,
                t_cur: f32,
            }
            let mut active_nl: Vec<NlTrack> = Vec::new();
            for (&idx, a) in center_idx.iter().zip(&out) {
                let d0 = a.drawn();
                if d0.abs() > nl_tol {
                    let v = nl_verts[idx];
                    let slope = slopes[v].clamp(0.3, 1.0);
                    let dt = -(d0 / slope).clamp(-0.45 * voxel, 0.45 * voxel) / voxel;
                    active_nl.push(NlTrack { idx, v, base: locals[idx], t_prev: 0.0, d_prev: d0, t_cur: dt });
                }
            }
            for iter in 0..3 {
                if active_nl.is_empty() {
                    break;
                }
                center_pts.clear();
                for nt in &active_nl {
                    let c = cell_of[nt.v];
                    let n = mesh.normals[nt.v];
                    let loc = [0, 1, 2].map(|k| (nt.base[k] + n[k] * nt.t_cur).clamp(0.01, 0.99));
                    locals[nt.idx] = loc;
                    let w64 = [0, 1, 2].map(|k| origin[k] + (c[k] as f64 - 1.0 + loc[k] as f64) * v64);
                    center_pts.push(w64.map(|x| x as f32));
                }
                if iter == 2 {
                    break;
                }
                sample(area, &center_pts, size, &mut out)?;
                asked += center_pts.len();
                let mut next_nl = Vec::new();
                for (mut nt, a) in active_nl.into_iter().zip(&out) {
                    let d1 = a.drawn();
                    if d1.abs() <= nl_tol {
                        continue;
                    }
                    let dd = nt.d_prev - d1;
                    let step = if dd.abs() > 1e-5 {
                        (d1 * (nt.t_cur - nt.t_prev) / dd).clamp(-0.4, 0.4)
                    } else {
                        -(d1 / slopes[nt.v].clamp(0.3, 1.0)).clamp(-0.4 * voxel, 0.4 * voxel) / voxel
                    };
                    nt.t_prev = nt.t_cur;
                    nt.d_prev = d1;
                    nt.t_cur = (nt.t_cur + step).clamp(-0.65, 0.65);
                    next_nl.push(nt);
                }
                active_nl = next_nl;
            }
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

    // Step 3b: sample the true 6-point SDF gradient at each converged QEF vertex, replace coarse
    // trilinear normals with sharp analytic SDF normals, and record verified sub-cell steps
    // (straight walls and corners alike) for 2-vertex sharp step expansion (`expand_steps`).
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
            if dot > -0.2 {
                slopes[v] = slope;
                if let Some(sc) = step_data_of[idx].take() {
                    let c = cell_of[v];
                    let d_mid = (dxp + dxm + dyp + dym + dzp + dzm) / 6.0;
                    let step = (d_mid / slope).clamp(-0.35 * voxel, 0.35 * voxel) / voxel;
                    let snapped_local = [0, 1, 2].map(|k| (locals[idx][k] - n_true[k] * step).clamp(0.01, 0.99));
                    let w64 = [0, 1, 2].map(|k| origin[k] + (c[k] as f64 - 1.0 + snapped_local[k] as f64) * v64);
                    world_pos[v] = w64;
                    mesh.positions[v] = [0, 1, 2].map(|k| (w64[k] - origin[k]) as f32);
                    let nm = sc.n_mean;
                    let parallel = (nm[0] * n_true[0] + nm[1] * n_true[1] + nm[2] * n_true[2]).abs();
                    let dir_ok = (sc.p_lo[0] - sc.p_hi[0]) * n_true[0] + (sc.p_lo[1] - sc.p_hi[1]) * n_true[1] + (sc.p_lo[2] - sc.p_hi[2]) * n_true[2] > 0.0;
                    if parallel < 0.65 && dir_ok {
                        let (local_lo, local_hi) = if let Some((pos_lo, pos_hi, sa)) = sc.corner {
                            let mut lo = pos_lo;
                            let mut hi = pos_hi;
                            lo[sa] = snapped_local[sa];
                            hi[sa] = snapped_local[sa];
                            (lo, hi)
                        } else {
                            let q_proj = (snapped_local[0] - sc.mass[0]) * nm[0] + (snapped_local[1] - sc.mass[1]) * nm[1] + (snapped_local[2] - sc.mass[2]) * nm[2];
                            let lo = [0, 1, 2].map(|k| (snapped_local[k] + nm[k] * (sc.proj_lo - q_proj)).clamp(0.01, 0.99));
                            let hi = [0, 1, 2].map(|k| (snapped_local[k] + nm[k] * (sc.proj_hi - q_proj)).clamp(0.01, 0.99));
                            (lo, hi)
                        };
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
        // Outer corner `v_hi` keeps the crisp vertical face normal `s.n_face` so coarse wall
        // copings (`-2`, `-1`) match the flat vertical fascia shading of finer LODs (`-4`, `-3`)
        // instead of darkening the lower half of the coping into a rounded tube at level seams.
        let v_hi = push_v(mesh, slopes, world_pos, w_hi, p_hi, s.n_face);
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
#[allow(clippy::too_many_arguments)]
fn clip_to_box(
    mesh: &mut Mesh,
    world_pos: &mut Vec<[f64; 3]>,
    slopes: &mut Vec<f32>,
    is_crease: &mut Vec<bool>,
    collar: &mut [u32],
    origin: [f64; 3],
    side: f64,
    voxel: f32,
) {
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
        slope: f32,
        crease: bool,
    }

    let get_v = |mesh: &Mesh, world_pos: &[[f64; 3]], slopes: &[f32], is_crease: &[bool], id: u32| Vert {
        id,
        wpos: world_pos[id as usize],
        norm: mesh.normals[id as usize],
        mat: mesh.materials[id as usize],
        open: mesh.open[id as usize],
        slope: slopes[id as usize],
        crease: is_crease[id as usize],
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
        poly_a.extend(tri.map(|v| get_v(mesh, world_pos, slopes, is_crease, v)));
        // Fast accept: completely inside [origin, hi]^3.
        let inside = |v: &Vert| (0..3).all(|a| v.wpos[a] >= origin[a] && v.wpos[a] <= hi[a]);
        if let Some(&[a, c, d]) = tris.get(next)
            && a == tri[0]
            && c == tri[2]
        {
            let last = get_v(mesh, world_pos, slopes, is_crease, d);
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
                    let slope = p0.slope + (p1.slope - p0.slope) * tf;
                    let crease = p0.crease && p1.crease;
                    let mat = if t < 0.5 { p0.mat } else { p1.mat };
                    let key = (wpos.map(f64::to_bits), norm.map(f32::to_bits), mat as u8);
                    let id = *weld.entry(key).or_insert_with(|| {
                        let id = mesh.positions.len() as u32;
                        let pos = [0, 1, 2].map(|k| (wpos[k] - origin[k]) as f32);
                        world_pos.push(wpos);
                        slopes.push(slope);
                        is_crease.push(crease);
                        mesh.positions.push(pos);
                        mesh.normals.push(norm);
                        mesh.materials.push(mat);
                        mesh.open.push(open);
                        id
                    });
                    poly_b.push(Vert { id, wpos, norm, mat, open, slope, crease });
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
    let mut out_wpos: Vec<[f64; 3]> = Vec::new();
    let mut out_slopes: Vec<f32> = Vec::new();
    let mut out_creases: Vec<bool> = Vec::new();
    let mut keep = |v: u32, out: &mut Mesh, out_wpos: &mut Vec<[f64; 3]>, out_slopes: &mut Vec<f32>, out_creases: &mut Vec<bool>| -> u32 {
        if new_of[v as usize] == u32::MAX {
            new_of[v as usize] = out.positions.len() as u32;
            out.positions.push(mesh.positions[v as usize]);
            out.normals.push(mesh.normals[v as usize]);
            out.materials.push(mesh.materials[v as usize]);
            out.open.push(mesh.open[v as usize]);
            out_wpos.push(world_pos[v as usize]);
            out_slopes.push(slopes[v as usize]);
            out_creases.push(is_crease[v as usize]);
        }
        new_of[v as usize]
    };
    out.indices.reserve(clipped.len());
    for v in clipped {
        let k = keep(v, &mut out, &mut out_wpos, &mut out_slopes, &mut out_creases);
        out.indices.push(k);
    }
    for c in collar.iter_mut() {
        *c = keep(*c, &mut out, &mut out_wpos, &mut out_slopes, &mut out_creases);
    }
    *mesh = out;
    *world_pos = out_wpos;
    *slopes = out_slopes;
    *is_crease = out_creases;
}

/// Refines mixed-material triangles down to half the viewer's finest voxel size using watertight,
/// T-junction-free midpoint subdivision, sampling the true surface material, crease-free SDF
/// normal, and ambient occlusion (`open`) at each new midpoint. Boundary edges split strictly when
/// their two endpoints have different materials (using canonical `f64` world-position ordering), so
/// neighbouring same-level chunks stay bit-identical with zero seams.
#[allow(clippy::too_many_arguments)]
fn refine_material_boundaries(
    area: &mut dyn Region,
    mesh: &mut Mesh,
    world_pos: &mut Vec<[f64; 3]>,
    slopes: &mut Vec<f32>,
    is_crease: &mut Vec<bool>,
    key: Key,
    viewer: i32,
    size: f32,
    shading: bool,
) -> Result<usize> {
    use std::collections::HashMap;
    let rounds = if key.level < viewer {
        0
    } else if key.level >= 0 {
        (key.level - viewer + 1).min(1) as usize
    } else {
        (key.level - viewer + 1).min(3) as usize
    };
    if rounds == 0 || mesh.indices.is_empty() {
        return Ok(0);
    }

    let origin = key.origin();
    let voxel = key.voxel();
    let side = CELLS as f64 * voxel;
    let hi = [origin[0] + side, origin[1] + side, origin[2] + side];
    let eps = 1e-4 * voxel;
    // Never subdivide edges already finer than ~quarter of the viewer's finest voxel.
    let target_voxel = (0.5 * 2f64.powi(viewer)).most(voxel * 0.125);
    let min_len2 = (0.55 * target_voxel).powi(2);
    let depth = MATERIAL_DEPTH.least(0.05 * voxel as f32);
    let (shade_r, shade_w) = shade_reach(key, viewer);
    const MAX_INTERIOR_VERTS: usize = 16_384;

    let on_same_face = |p: [f64; 3], q: [f64; 3]| -> bool {
        (0..3).any(|a| {
            ((p[a] - origin[a]).abs() <= eps && (q[a] - origin[a]).abs() <= eps)
                || ((p[a] - hi[a]).abs() <= eps && (q[a] - hi[a]).abs() <= eps)
        })
    };
    let dist2 = |p: [f64; 3], q: [f64; 3]| -> f64 {
        let (dx, dy, dz) = (p[0] - q[0], p[1] - q[1], p[2] - q[2]);
        dx * dx + dy * dy + dz * dz
    };

    let mut asked = 0usize;
    let mut out = Vec::new();

    for _round in 0..rounds {
        use std::collections::HashSet;
        let mut split_geom: HashSet<([u64; 3], [u64; 3])> = HashSet::new();
        let allow_interior = mesh.positions.len() < MAX_INTERIOR_VERTS;
        let gkey_of = |wp_u: [f64; 3], wp_v: [f64; 3]| {
            let pu = wp_u.map(|c| if c == 0.0 { 0.0f64.to_bits() } else { c.to_bits() });
            let pv = wp_v.map(|c| if c == 0.0 { 0.0f64.to_bits() } else { c.to_bits() });
            if pu <= pv { (pu, pv) } else { (pv, pu) }
        };

        // Pass 1: choose geometric edges to split (keyed by exact f64 endpoint positions so both
        // sides of any sharp StepExpand crease split together with zero T-junctions).
        for tri in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = *tri;
            let (ma, mb, mc) = (mesh.materials[a as usize], mesh.materials[b as usize], mesh.materials[c as usize]);
            if ma == mb && mb == mc {
                continue;
            }
            for (u, v) in [(a, b), (b, c), (c, a)] {
                let (wp_u, wp_v) = (world_pos[u as usize], world_pos[v as usize]);
                if dist2(wp_u, wp_v) <= min_len2 {
                    continue;
                }
                let boundary = on_same_face(wp_u, wp_v);
                if boundary {
                    if mesh.materials[u as usize] == mesh.materials[v as usize] {
                        continue;
                    }
                } else if !allow_interior {
                    continue;
                }
                split_geom.insert(gkey_of(wp_u, wp_v));
            }
        }

        if split_geom.is_empty() {
            break;
        }

        // Pass 2: create a midpoint vertex for every vertex-index edge matching a chosen geometric
        // edge, keeping distinct crease normals separate while sharing exact f64 midpoint positions.
        let mut edge_mid: HashMap<(u32, u32), u32> = HashMap::new();
        let mut new_edges: Vec<(u32, u32, f32)> = Vec::new();
        let mut crease_norm_edges: Vec<(usize, f32)> = Vec::new();
        for tri in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = *tri;
            for (u, v) in [(a, b), (b, c), (c, a)] {
                let ekey = if u < v { (u, v) } else { (v, u) };
                if edge_mid.contains_key(&ekey) {
                    continue;
                }
                let (wp_u, wp_v) = (world_pos[ekey.0 as usize], world_pos[ekey.1 as usize]);
                if !split_geom.contains(&gkey_of(wp_u, wp_v)) {
                    continue;
                }
                let d2 = dist2(wp_u, wp_v);
                // Canonical endpoint ordering by f64 world position so shared boundary midpoints
                // are bit-identical across neighbouring same-level chunks.
                let swap = (wp_u[0], wp_u[1], wp_u[2]) > (wp_v[0], wp_v[1], wp_v[2]);
                let (i0, i1) = if swap { (ekey.1, ekey.0) } else { (ekey.0, ekey.1) };
                let (w0, w1) = (world_pos[i0 as usize], world_pos[i1 as usize]);
                let wmid = [0, 1, 2].map(|k| 0.5 * (w0[k] + w1[k]));
                let pos = [0, 1, 2].map(|k| (wmid[k] - origin[k]) as f32);
                let (n0, n1) = (mesh.normals[i0 as usize], mesh.normals[i1 as usize]);
                let ndot = n0[0] * n1[0] + n0[1] * n1[1] + n0[2] * n1[2];
                let nr = [n0[0] + n1[0], n0[1] + n1[1], n0[2] + n1[2]];
                let nl = (nr[0] * nr[0] + nr[1] * nr[1] + nr[2] * nr[2]).sqrt();
                let norm = if nl > 1e-6 { [nr[0] / nl, nr[1] / nl, nr[2] / nl] } else { n0 };
                let open = 0.5 * (mesh.open[i0 as usize] + mesh.open[i1 as usize]);
                let slope = 0.5 * (slopes[i0 as usize] + slopes[i1 as usize]);
                let both_crease = is_crease[i0 as usize] && is_crease[i1 as usize];
                let elen = d2.sqrt() as f32;
                let id = mesh.positions.len() as u32;
                world_pos.push(wmid);
                slopes.push(slope);
                is_crease.push(both_crease);
                mesh.positions.push(pos);
                mesh.normals.push(norm);
                mesh.materials.push(mesh.materials[i0 as usize]);
                mesh.open.push(open);
                edge_mid.insert(ekey, id);
                let edge_k = new_edges.len();
                new_edges.push((i0, i1, elen));
                if ndot < 0.96 {
                    crease_norm_edges.push((edge_k, elen));
                }
            }
        }

        if new_edges.is_empty() {
            break;
        }

        let first_new = mesh.positions.len() - new_edges.len();
        let at: Vec<[f32; 3]> = (first_new..mesh.positions.len()).map(|i| world_pos[i].map(|c| c as f32)).collect();

        // For midpoints on edges straddling a sharp corner/crease (`ndot < 0.96`), sample the
        // true 6-point SDF gradient so flat wall/grass midpoints never inherit tilted corner
        // normals before material and shading probes run.
        if !crease_norm_edges.is_empty() {
            let mut gpts = Vec::with_capacity(crease_norm_edges.len() * 6);
            for &(k, elen) in &crease_norm_edges {
                let p = at[k];
                let h = (0.04 * elen).most(1e-4);
                gpts.push([p[0] + h, p[1], p[2]]);
                gpts.push([p[0] - h, p[1], p[2]]);
                gpts.push([p[0], p[1] + h, p[2]]);
                gpts.push([p[0], p[1] - h, p[2]]);
                gpts.push([p[0], p[1], p[2] + h]);
                gpts.push([p[0], p[1], p[2] - h]);
            }
            sample(area, &gpts, size, &mut out)?;
            asked += gpts.len();
            for (idx, &(k, elen)) in crease_norm_edges.iter().enumerate() {
                let h = (0.04 * elen).most(1e-4);
                let base = idx * 6;
                let gx = out[base].drawn() - out[base + 1].drawn();
                let gy = out[base + 2].drawn() - out[base + 3].drawn();
                let gz = out[base + 4].drawn() - out[base + 5].drawn();
                let glen = (gx * gx + gy * gy + gz * gz).sqrt();
                if glen > 1e-6 * h {
                    let vi = first_new + k;
                    mesh.normals[vi] = [gx / glen, gy / glen, gz / glen];
                    slopes[vi] = (glen / (2.0 * h)).clamp(0.3, 1.0);
                }
            }
        }

        // Batch-sample surface materials at every newly created midpoint vertex.
        sample(area, &at, size, &mut out)?;
        asked += at.len();

        let d0: Vec<f32> = out.iter().map(|a| a.drawn()).collect();
        let m0: Vec<Material> = out.iter().map(|a| a.material).collect();
        let watery: Vec<bool> = new_edges
            .iter()
            .zip(&m0)
            .map(|(&(i0, i1, _), &m)| m == Material::Water || mesh.materials[i0 as usize] == Material::Water || mesh.materials[i1 as usize] == Material::Water)
            .collect();
        let mut to_surf: Vec<f32> = d0
            .iter()
            .zip(&new_edges)
            .map(|(&d, &(_, _, elen))| d.clamp(-0.5 * elen, 0.5 * elen))
            .collect();
        let below: Vec<[f32; 3]> = at
            .iter()
            .enumerate()
            .map(|(k, p)| {
                let n = mesh.normals[first_new + k];
                let t = to_surf[k] + depth;
                [p[0] - n[0] * t, p[1] - n[1] * t, p[2] - n[2] * t]
            })
            .collect();
        sample(area, &below, size, &mut out)?;
        asked += below.len();

        let mut retry_idx = Vec::new();
        let mut retry_t = Vec::new();
        let mut retry_pts = Vec::new();
        for (k, a) in out.iter().enumerate() {
            let vi = first_new + k;
            let d1 = a.drawn();
            let elen = new_edges[k].2;
            let accepted = d1 <= 0.0 && (a.material.is_solid() || a.material == Material::Water && watery[k]);
            if accepted {
                mesh.materials[vi] = a.material;
            }
            if d1 > 0.0 || (elen >= 0.125 && d1 < -0.025 && a.material.is_solid()) {
                let t1 = to_surf[k] + depth;
                let dd = d0[k] - d1;
                let lo_step = depth.least(0.4 * elen);
                let t_zero = if dd.abs() > 1e-4 && (d0[k] >= 0.0) != (d1 >= 0.0) {
                    (d0[k] * t1 / dd).clamp(-0.5 * elen, 0.5 * elen)
                } else if d1 > 0.0 {
                    (t1 + d1.clamp(lo_step, 0.4 * elen)).clamp(-0.5 * elen, 0.5 * elen)
                } else {
                    (t1 + d1.clamp(-0.4 * elen, -lo_step)).clamp(-0.5 * elen, 0.5 * elen)
                };
                let p = at[k];
                let n = mesh.normals[vi];
                retry_idx.push(k);
                retry_t.push(t_zero);
                retry_pts.push([p[0] - n[0] * (t_zero + depth), p[1] - n[1] * (t_zero + depth), p[2] - n[2] * (t_zero + depth)]);
            }
        }
        if !retry_pts.is_empty() {
            sample(area, &retry_pts, size, &mut out)?;
            asked += retry_pts.len();
            for ((&k, &t_zero), a) in retry_idx.iter().zip(&retry_t).zip(&out) {
                let vi = first_new + k;
                if a.drawn() <= 0.0 && (a.material.is_solid() || a.material == Material::Water && watery[k]) {
                    mesh.materials[vi] = a.material;
                    to_surf[k] = t_zero;
                } else if d0[k] <= 0.0 && (m0[k].is_solid() || m0[k] == Material::Water && watery[k]) {
                    mesh.materials[vi] = m0[k];
                }
            }
        }

        // Snap refined horizontal Water <-> Solid (e.g. lily pad rim & V-notch) midpoints onto the
        // true `d = 0` height so water stays flat inside cutouts and thin floating leaves keep a
        // crisp circular silhouette instead of tenting ramps across the rim. Only move strictly in
        // Y (away from Y chunk faces and never on duplicated StepExpand crease edges) so neighbouring
        // chunks stay bit-identical with zero seams.
        let mut gkey_hits: HashMap<([u64; 3], [u64; 3]), u32> = HashMap::new();
        for &(i0, i1, _) in &new_edges {
            *gkey_hits.entry(gkey_of(world_pos[i0 as usize], world_pos[i1 as usize])).or_default() += 1;
        }
        for (k, &(i0, i1, elen)) in new_edges.iter().enumerate() {
            if !watery[k] {
                continue;
            }
            let vi = first_new + k;
            let w = world_pos[vi];
            if (w[1] - origin[1]).abs() <= eps || (w[1] - hi[1]).abs() <= eps {
                continue;
            }
            if gkey_hits.get(&gkey_of(world_pos[i0 as usize], world_pos[i1 as usize])).copied().unwrap_or(0) != 1 {
                continue;
            }
            if mesh.normals[vi][1] > 0.7 {
                let dy = (-d0[k]).clamp(-0.35 * elen, 0.35 * elen) as f64;
                if dy.abs() > 1e-4 {
                    let ny = (w[1] + dy).clamp(origin[1] + eps, hi[1] - eps);
                    world_pos[vi][1] = ny;
                    mesh.positions[vi][1] = (ny - origin[1]) as f32;
                    to_surf[k] = 0.0;
                }
            }
        }

        // Evaluate true ambient occlusion (`open`) at every non-crease solid midpoint so coarse
        // wall-foot and crevice gradients match the finest ring instead of interpolating from
        // neighbouring corners. Use solid-only `a.distance` so open water never darkens floating
        // leaves or shorelines.
        if shading {
            let mut shade_idx = Vec::new();
            let mut shade_pts = Vec::new();
            for (k, &ts) in to_surf.iter().enumerate() {
                let vi = first_new + k;
                if !mesh.materials[vi].is_solid() {
                    mesh.open[vi] = 1.0;
                    continue;
                }
                if is_crease[vi] {
                    continue;
                }
                let p = world_pos[vi].map(|c| c as f32);
                let n = mesh.normals[vi];
                let t = shade_r - ts;
                shade_idx.push(vi);
                shade_pts.push([p[0] + n[0] * t, p[1] + n[1] * t, p[2] + n[2] * t]);
            }
            if !shade_pts.is_empty() {
                sample(area, &shade_pts, size, &mut out)?;
                asked += shade_pts.len();
                for (&vi, a) in shade_idx.iter().zip(&out) {
                    let alone = shade_r * slopes[vi].clamp(0.3, 1.0);
                    let open = 1.0 - shade_w * (alone - a.distance.most(0.0)).most(0.0) / alone;
                    mesh.open[vi] = open.clamp(0.15, 1.0);
                }
            }
        }

        // Retriangulate every triangle cleanly (0, 1, 2, or 3 split edges) with zero T-junctions.
        let prev_indices = std::mem::take(&mut mesh.indices);
        let mut next_indices = Vec::with_capacity(prev_indices.len() + new_edges.len() * 6);
        let mid_of = |u: u32, v: u32| -> Option<u32> {
            let ekey = if u < v { (u, v) } else { (v, u) };
            edge_mid.get(&ekey).copied()
        };
        for tri in prev_indices.as_chunks::<3>().0 {
            let [a, b, c] = *tri;
            let (mab, mbc, mca) = (mid_of(a, b), mid_of(b, c), mid_of(c, a));
            match (mab, mbc, mca) {
                (None, None, None) => {
                    next_indices.extend_from_slice(&[a, b, c]);
                }
                (Some(ab), Some(bc), Some(ca)) => {
                    next_indices.extend_from_slice(&[a, ab, ca, ab, b, bc, ca, bc, c, ab, bc, ca]);
                }
                (Some(ab), None, None) => {
                    next_indices.extend_from_slice(&[a, ab, c, ab, b, c]);
                }
                (None, Some(bc), None) => {
                    next_indices.extend_from_slice(&[b, bc, a, bc, c, a]);
                }
                (None, None, Some(ca)) => {
                    next_indices.extend_from_slice(&[c, ca, b, ca, a, b]);
                }
                (Some(ab), None, Some(ca)) => {
                    next_indices.extend_from_slice(&[a, ab, ca]);
                    if dist2(world_pos[ab as usize], world_pos[c as usize]) <= dist2(world_pos[ca as usize], world_pos[b as usize]) {
                        next_indices.extend_from_slice(&[ab, b, c, ab, c, ca]);
                    } else {
                        next_indices.extend_from_slice(&[ab, b, ca, b, c, ca]);
                    }
                }
                (Some(ab), Some(bc), None) => {
                    next_indices.extend_from_slice(&[b, bc, ab]);
                    if dist2(world_pos[bc as usize], world_pos[a as usize]) <= dist2(world_pos[ab as usize], world_pos[c as usize]) {
                        next_indices.extend_from_slice(&[bc, c, a, bc, a, ab]);
                    } else {
                        next_indices.extend_from_slice(&[bc, c, ab, c, a, ab]);
                    }
                }
                (None, Some(bc), Some(ca)) => {
                    next_indices.extend_from_slice(&[c, ca, bc]);
                    if dist2(world_pos[ca as usize], world_pos[b as usize]) <= dist2(world_pos[bc as usize], world_pos[a as usize]) {
                        next_indices.extend_from_slice(&[ca, a, b, ca, b, bc]);
                    } else {
                        next_indices.extend_from_slice(&[ca, a, bc, a, b, bc]);
                    }
                }
            }
        }
        mesh.indices = next_indices;
    }
    Ok(asked)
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
fn shade(
    area: &mut dyn Region,
    mesh: &mut Mesh,
    slopes: &[f32],
    to_surface: &[f32],
    collar: &[u32],
    origin: [f64; 3],
    size: f32,
    voxel: f32,
    reach: f32,
    weight: f32,
) -> Result<(usize, Vec<bool>)> {
    let mut out = Vec::new();
    let points: Vec<[f32; 3]> = mesh
        .positions
        .iter()
        .zip(&mesh.normals)
        .zip(to_surface)
        .map(|((p, n), t)| [0, 1, 2].map(|a| (origin[a] + p[a] as f64) as f32 + n[a] * (reach - t)))
        .collect();
    sample(area, &points, size, &mut out)?;
    let mut asked = points.len();
    // Use solid-only `a.distance` (not `a.drawn()`) so open water never casts dark AO halos onto
    // lily pads floating on it or onto the pond's shoreline.
    for ((open, a), slope) in mesh.open.iter_mut().zip(&out).zip(slopes) {
        let alone = reach * slope.clamp(0.3, 1.0);
        *open -= weight * (alone - a.distance.most(0.0)).most(0.0) / alone;
    }

    // On sharp unsplit creases (e.g. a concave 90° wall-grass foot), the blended vertex normal
    // points diagonally out at ~45° and the central-difference slope drops by ~cos(45°), causing a
    // single diagonal probe to read `open ≈ 0.85` (bright stripe) right inside a dark crevice.
    // For every crease vertex (any incident face normal diverging > 20° from the vertex normal),
    // probe ALL distinct incident face normals and take `min(diagonal, max(face_opens))`: true
    // deep concave corners (where every face is enclosed, like a wall-grass foot) drop smoothly
    // to `1 - weight`, shallow overhangs (like a 10 cm coping lip) keep their true openness
    // (~0.86), and convex corners stay 1.0.
    let nverts = mesh.positions.len();
    let mut is_crease = vec![false; nverts];
    let mut face_dirs: Vec<(u8, [[f32; 3]; 4])> = vec![(0, [[0.0; 3]; 4]); nverts];
    let min_area = 1e-4 * voxel * voxel;
    for tris in [mesh.indices.as_chunks::<3>().0, collar.as_chunks::<3>().0] {
        for tri in tris {
            let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            let [pa, pb, pc] = [mesh.positions[a], mesh.positions[b], mesh.positions[c]];
            let u = [pb[0] - pa[0], pb[1] - pa[1], pb[2] - pa[2]];
            let w = [pc[0] - pa[0], pc[1] - pa[1], pc[2] - pa[2]];
            let cx = [u[1] * w[2] - u[2] * w[1], u[2] * w[0] - u[0] * w[2], u[0] * w[1] - u[1] * w[0]];
            let len = (cx[0] * cx[0] + cx[1] * cx[1] + cx[2] * cx[2]).sqrt();
            if len <= min_area {
                continue;
            }
            let fnorm = [cx[0] / len, cx[1] / len, cx[2] / len];
            for vi in [a, b, c] {
                if !mesh.materials[vi].is_solid() {
                    continue;
                }
                let n = mesh.normals[vi];
                let dot_fn = fnorm[0] * n[0] + fnorm[1] * n[1] + fnorm[2] * n[2];
                if dot_fn > 0.25 {
                    if dot_fn < 0.94 {
                        is_crease[vi] = true;
                    }
                    let entry = &mut face_dirs[vi];
                    let cnt = entry.0 as usize;
                    let dup = entry.1[..cnt].iter().any(|d| d[0] * fnorm[0] + d[1] * fnorm[1] + d[2] * fnorm[2] > 0.95);
                    if !dup && cnt < 4 {
                        entry.1[cnt] = fnorm;
                        entry.0 += 1;
                    }
                }
            }
        }
    }

    let mut extra_meta: Vec<(usize, f32)> = Vec::new();
    let mut extra_pts: Vec<[f32; 3]> = Vec::new();
    for (vi, entry) in face_dirs.iter().enumerate() {
        let cnt = entry.0 as usize;
        if !is_crease[vi] || cnt == 0 {
            continue;
        }
        let p = mesh.positions[vi];
        let n = mesh.normals[vi];
        let t = to_surface[vi];
        let ps = [0, 1, 2].map(|a| (origin[a] + p[a] as f64) as f32 - n[a] * t);
        for &fnorm in &entry.1[..cnt] {
            let dot_fn = (fnorm[0] * n[0] + fnorm[1] * n[1] + fnorm[2] * n[2]).most(0.3);
            let face_slope = (slopes[vi] / dot_fn).clamp(0.3, 1.0);
            extra_meta.push((vi, face_slope));
            extra_pts.push([ps[0] + fnorm[0] * reach, ps[1] + fnorm[1] * reach, ps[2] + fnorm[2] * reach]);
        }
    }
    if !extra_pts.is_empty() {
        sample(area, &extra_pts, size, &mut out)?;
        asked += extra_pts.len();
        let mut best_face = vec![f32::NEG_INFINITY; nverts];
        for (&(vi, face_slope), a) in extra_meta.iter().zip(&out) {
            let alone = reach * face_slope;
            let cand = 1.0 - weight * (alone - a.distance.most(0.0)).most(0.0) / alone;
            best_face[vi] = best_face[vi].most(cand);
        }
        for (vi, &bf) in best_face.iter().enumerate() {
            if bf.is_finite() {
                mesh.open[vi] = mesh.open[vi].least(bf);
            }
        }
    }

    // Water is open to the sky, flat and glossy: what is near it (a bank, a lily pad, or where an
    // area's distance only bounds where pads could be) does not darken it. Shaded, the finer chunks
    // of a pond showed darker than the coarser ones beside them, in straight-edged patches (played
    // by hand, 2026-11-28).
    for (open, m) in mesh.open.iter_mut().zip(&mesh.materials) {
        *open = if !m.is_solid() { 1.0 } else { open.clamp(0.15, 1.0) };
    }
    Ok((asked, is_crease))
}

/// Hangs a strip `depth` deep from every edge the mesh ends at, into the solid, facing away from
/// the mesh: where a finer chunk meets a coarser one, the coarser one's skirt closes the gap. Each
/// end hangs no deeper than the solid is deepest beneath it, asked of the area `SKIRT_STEPS` times
/// along the way down until the line leaves the solid: a strip two voxels deep went through
/// whatever is thinner than that (the garden's bench, 80 cm thick, in voxels of half a metre and a
/// metre) and stood out of its far side, its normals facing away, as dark lines along the chunks'
/// edges that went when one came near (played by hand, 2026-11-29). Read from the chunk's own
/// corners instead, the depth was no better than a voxel can tell, and a slab thinner than one still
/// showed a line. From an edge of level water it goes on along the water instead, a hair beneath it:
/// water is seen from below too, and there the strips hung down from its top as pale torn bands
/// about every chunk (hand test, S6). Gives how many points it asked.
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
    // Which way each end's strip goes: outward along level water, else into the solid.
    let level = |v: u32| mesh.materials[v as usize] == Material::Water && mesh.normals[v as usize][1] > LEVEL_WATER;
    let mut out_from = vec![[0.0f32; 3]; ends.len()];
    let at = |v: u32| ends.binary_search(&v).expect("an end of an edge");
    for &(a, b) in &open {
        let (pa, pb) = (mesh.positions[a as usize], mesh.positions[b as usize]);
        let along = [0, 1, 2].map(|i| pb[i] - pa[i]);
        for v in [a, b] {
            if level(v) {
                let o = crate::math::cross3(along, mesh.normals[v as usize]);
                let len = crate::math::dot3(o, o).sqrt().most(1e-12);
                let sum = &mut out_from[at(v)];
                *sum = [0, 1, 2].map(|i| sum[i] + o[i] / len);
            }
        }
    }
    // As a step of a whole strip's depth, and how far beneath the surface it begins.
    let ways: Vec<([f32; 3], f32)> = ends
        .iter()
        .zip(&out_from)
        .map(|(&v, &o)| {
            let len = crate::math::dot3(o, o).sqrt();
            if level(v) && len > 1e-3 { (o.map(|c| c / len), WATER_SEAM * depth) } else { (mesh.normals[v as usize].map(|c| -c), 0.0) }
        })
        .collect();
    let end = |v: u32, (way, under): ([f32; 3], f32), t: f32| -> [f32; 3] {
        let (p, n) = (mesh.positions[v as usize], mesh.normals[v as usize]);
        [0, 1, 2].map(|i| p[i] + way[i] * t - n[i] * under)
    };
    let mut points = Vec::with_capacity(ends.len() * SKIRT_STEPS);
    for (&v, &way) in ends.iter().zip(&ways) {
        for k in 1..=SKIRT_STEPS {
            let p = end(v, way, depth * k as f32 / SKIRT_STEPS as f32);
            points.push([0, 1, 2].map(|a| (origin[a] + p[a] as f64) as f32));
        }
    }
    let mut out = Vec::new();
    sample(area, &points, size, &mut out)?;
    let mut lowered = vec![u32::MAX; mesh.positions.len()];
    let mut hung = Vec::with_capacity(ends.len());
    for (e, &v) in ends.iter().enumerate() {
        let (mut best, mut lowest) = (0.0, f32::INFINITY);
        let beside = ways[e].1 > 0.0;
        for k in 1..=SKIRT_STEPS {
            let d = out[e * SKIRT_STEPS + k - 1].drawn();
            if d >= 0.0 {
                break;
            }
            if d < lowest || beside {
                (best, lowest) = (depth * k as f32 / SKIRT_STEPS as f32, d);
            }
        }
        hung.push(end(v, ways[e], best));
    }
    for (p, &v) in hung.into_iter().zip(&ends) {
        mesh.positions.push(p);
        mesh.normals.push(mesh.normals[v as usize]);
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
        let (asked_lids, _) = shade(area, lids, &vec![1.0; n], &vec![0.0; n], &[], origin, size, key.voxel() as f32, reach, weight)?;
        asked += asked_lids;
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
