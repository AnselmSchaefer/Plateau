//! How a sculpted `Scene` element is drawn (AGENTS.md §1.2 and §2): from its own triangles, made
//! again only where it was carved.
//!
//! A `Scene` element is promoted on its first sculpt: from then on its solid is a `MeshSdf` with
//! its edits applied, and physics, `reach` and support read that. It used to be drawn from that SDF
//! too, by the terrain's chunks, so the first carve changed how all of it looked: the terrain's
//! voxels (a twentieth of the viewer) round every edge, smooth its normals, lose its tint and
//! change with distance; and the chunks stay where the SDF is, so a carved piece did not fall or
//! travel with its scene layer. Now the element draws itself (`carve`):
//!
//! - **Kept as made.** Every solid triangle further from every edit than `KEEP` cells is kept just
//!   as the element made it (tint, normals, sharp cut caps). A triangle near an edit is divided
//!   (down to a cell) and cut where it comes within `KEEP` cells of the edit's reach.
//! - **Made again where carved.** About the edits, the SDF's surface is dual-contoured on an
//!   element-local grid fine for the edits (a sixth of the smallest, a power of two in metres):
//!   crossings found on the SDF, normals from its gradient, each cell's vertex where those planes
//!   meet, so a carve's rim and a notch's floor stay sharp. What it remakes reaches `PATCH_REACH`
//!   cells from the edits, past where the kept triangles end, so no crack shows between them.
//! - **Coloured as it was.** Where the remade surface is still the original, it takes the nearest
//!   original triangle's normal, material and tint; where it is newly cut, the fresh-cut tint a chop
//!   gives its caps (`cut::cut_face_tint`); where it was added, the added material's own colour.
//! - **Made once.** The grid is made in bricks of `BRICK` cells, each kept by the edits that reach
//!   it, so another stroke makes again only the bricks it reaches; and the whole carved mesh is kept
//!   by all its edits, so moving or dropping a carved piece makes nothing again.
//! - **Finest where it is seen from.** Seen from an eye (`carve_seen`), each brick is drawn at the
//!   level its own distance from the eye asks (`level_at`): a coarser brick is eight finer ones'
//!   space at twice the cell. Within the budget (`MAX_CARVED_TRIANGLES`) the rings about the eye
//!   narrow first, then every brick goes a level coarser. Where bricks of two levels meet, skirts
//!   hung into the solid close the seam (`skirt`).
//!
//! The SDF is unchanged: what the carved mesh draws is the surface physics stands on.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use crate::math::Exact;

use crate::cut::{ClipPlane, cut_face_tint, lerp_vertex};
use crate::edit::{Edit, Shape};
use crate::mesh_sdf::{MeshSdf, point_triangle_distance};
use crate::{Answer, Instance, Material, MeshData, Scene, Vertex};

/// Original triangles are kept where every edit's reach (`Edit::distance - blend`) is at least
/// this many cells away.
pub const KEEP: f32 = 0.75;
/// The remade surface is kept where some edit's reach is within this many cells: past `KEEP`, so
/// the two overlap by a narrow band instead of leaving a crack.
pub const PATCH_REACH: f32 = 1.1;
/// Cells whose middle is within this many cells of an edit's reach get a vertex.
const DOMAIN: f32 = 3.0;
/// Cells along a brick's side: what is kept and made again at once.
const BRICK: i32 = 16;
/// Cells along the side of the smallest block asked whether it holds surface.
const LEAF: i32 = 4;
/// A cut plane is asked of a brick it comes within this many cells of (`brick`).
const CLIP_REACH: f32 = 3.0;
/// Cells across an edit's smallest extent.
const CELLS_PER_FEATURE: f32 = 6.0;
/// Cells to the height of who made an edit, at most: what they see of it (the terrain gives them
/// twenty, `chunk::VOXELS_A_HEIGHT`).
const CELLS_PER_STAMP: f32 = 40.0;
/// The grid is never finer than the element's longest side over this, nor coarser than it over
/// `COARSEST_ALONG`.
const FINEST_ALONG: f32 = 16384.0;
const COARSEST_ALONG: f32 = 24.0;
/// A coarser level of detail (`Carver::carve_at`) is no coarser than this many cells along.
const COARSEST_ALONG_FAR: f32 = 6.0;
/// The coarsest level of detail a carved element is drawn at.
pub const MAX_LEVEL: u32 = 3;
/// The most triangles a carved element's solid is drawn with: past it, a coarser level.
pub const MAX_CARVED_TRIANGLES: usize = 60_000;
/// How many times a triangle near an edit is divided (into four) before it is cut.
const MAX_DEPTH: u32 = 10;
/// A remade corner turns to its face's normal where its own differs from it more than this (cos).
const SHARP: f32 = 0.7;
/// Regularisation of each cell's vertex toward the middle of its crossings.
const LAMBDA: f32 = 0.05;
const MAX_CACHED_SOLIDS: usize = 64;
const MAX_CACHED_BRICKS: usize = 8192;
/// At most this many remade triangles for one element (the rest of a too-large carve is not drawn).
const MAX_PATCH_TRIS: usize = 600_000;
/// Changes whenever what is made changes, so nothing kept from before is reused.
const VERSION: u64 = 3;

const CUBE: [[i32; 3]; 8] = [[0, 0, 0], [1, 0, 0], [0, 1, 0], [1, 1, 0], [0, 0, 1], [1, 0, 1], [0, 1, 1], [1, 1, 1]];
const CUBE_EDGES: [(usize, usize); 12] = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];

/// What a promoted element is carved by, in its own frame: its solid's SDF and every edit that
/// reaches it (its own, and the terrain's carves since it was promoted), in order.
#[derive(Clone, Debug)]
pub struct Carving {
    /// What the SDF was made from (`Carving::source_of`): the same source, the same solid.
    pub source: u64,
    /// The solid its module makes, uncut.
    pub sdf: Arc<MeshSdf>,
    /// What it is cut to (a piece of a chop or a split), applied to `sdf` before `edits`, as its
    /// physics has it. Kept apart from the solid so a piece is drawn from its original's bricks:
    /// only those a plane comes near are made again (`WORLD_PLAN.md`, phase J).
    pub clips: Vec<ClipPlane>,
    pub edits: Vec<Edit>,
}

impl Carving {
    /// The key of the solid an element's `module`, `seed` and `params` make (uncut).
    pub fn source_of(module: &str, seed: u64, params: &[f32]) -> u64 {
        let mut h = DefaultHasher::new();
        module.hash(&mut h);
        seed.hash(&mut h);
        for p in params {
            p.to_bits().hash(&mut h);
        }
        h.finish()
    }

    /// Whether `other` carves the same solid the same way.
    pub fn same_as(&self, other: &Carving) -> bool {
        self.source == other.source && self.clips == other.clips && self.edits == other.edits
    }
}

/// How far `p` is on the side `clip` takes away (negative on the side it keeps).
fn beyond(clip: &ClipPlane, p: [f32; 3]) -> f32 {
    clip.offset - dot3(clip.normal, p)
}

type Tri = [Vertex; 3];
/// Where the surface crosses a grid edge, and its normal there.
type Crossing = ([f32; 3], [f32; 3]);

/// Makes and keeps carved meshes (`carve`).
#[derive(Default)]
pub struct Carver {
    solids: HashMap<u64, Arc<MeshData>>,
    bricks: HashMap<u64, Arc<Vec<Tri>>>,
    /// Bricks made (not found kept), ever: what a carving cost.
    made: usize,
    /// How many steps coarser each source (`Carving::source`) was last drawn for the budget: the
    /// next carving of it starts there, not at the finest, so the bricks of a level it would only
    /// throw away are not made at every stroke.
    coarser: HashMap<u64, u32>,
    /// No one looks at what it would carve: nothing is (`ElementRuntime::leave_undrawn`).
    pub unseen: bool,
}

impl Carver {
    pub fn new() -> Carver {
        Carver::default()
    }

    /// `scene` (an element's own, in its frame) with its solid instances drawn as `carving` carves
    /// them: one static solid instance of the carved mesh (added after its meshes, which keep their
    /// indices, as `SceneWorld`'s instances of it name them), every other instance and light as it was.
    /// Bricks this carver has made (not found kept), ever.
    pub fn bricks_made(&self) -> usize {
        self.made
    }

    pub fn carve(&mut self, scene: &Scene, carving: &Carving) -> Scene {
        self.carve_at(scene, carving, 0)
    }

    /// `carve` at the detail level `level` (its grid's cell two to the `level` times as wide; 0 is
    /// the finest), or coarser if that would draw more than `MAX_CARVED_TRIANGLES`
    /// (`WORLD_PLAN.md`, phase J: a carved element is drawn in a budget, and coarser far away).
    pub fn carve_at(&mut self, scene: &Scene, carving: &Carving, level: u32) -> Scene {
        self.carve_seen(scene, carving, level, None)
    }

    /// `carve_at`, each brick no finer than `level` and, seen from `eye`, as fine as its own
    /// distance from the eye asks (`level_at`): about a viewer the carve is drawn at its finest,
    /// further off coarser, so a long dig is drawn finely where it is seen from within the budget.
    /// Where bricks of two levels meet, skirts hide the seam (`brick`).
    pub fn carve_seen(&mut self, scene: &Scene, carving: &Carving, level: u32, eye: Option<Eye>) -> Scene {
        let _span = tracing::info_span!("carve", edits = carving.edits.len(), level).entered();
        if !scene.instances.iter().any(|i| scene.is_body(i)) {
            return scene.clone();
        }
        let solid = self.solid_mesh(scene, carving, level.min(MAX_LEVEL), eye);
        let mut out = Scene {
            meshes: scene.meshes.clone(),
            instances: scene.instances.iter().filter(|i| !scene.is_body(i)).copied().collect(),
            lights: scene.lights.clone(),
        };
        if !solid.indices.is_empty() {
            out.meshes.push((*solid).clone());
            out.instances.push(Instance {
                id: 0,
                mesh: (out.meshes.len() - 1) as u32,
                pos: [0.0; 3],
                rot: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0; 3],
                solid: true,
            });
        }
        out
    }

    /// The solid triangles of `scene`, carved: each brick at the level `base` and the eye ask, a
    /// step coarser (`Wanted`) while that draws more than the budget.
    fn solid_mesh(&mut self, scene: &Scene, carving: &Carving, base: u32, eye: Option<Eye>) -> Arc<MeshData> {
        let tris = solid_tris(scene);
        if carving.edits.is_empty() {
            let mut key = DefaultHasher::new();
            (VERSION, carving.source, "uncarved").hash(&mut key);
            for c in &carving.clips {
                c.key_bits().hash(&mut key);
            }
            let key = key.finish();
            if let Some(m) = self.solids.get(&key) {
                return m.clone();
            }
            return self.keep_solid(key, to_mesh(&tris));
        }
        let grid = Grid::new(&carving.edits, &carving.sdf);
        let reach: Vec<Reach> = carving.edits.iter().map(|&e| Reach::new(e)).collect();
        let field = Field { sdf: &carving.sdf, clips: &carving.clips, edits: &carving.edits };
        let remembered = self.coarser.get(&carving.source).copied().unwrap_or(0);
        let mut coarser = remembered;
        loop {
            let wanted = Wanted { grid, base, coarser, eye };
            let bricks = {
                let _span = tracing::info_span!("carve_find_bricks").entered();
                let mut bricks = Vec::new();
                if let Some((lo, size)) = root(&reach, grid.h(grid.most)) {
                    collect_bricks(&field, &reach, &wanted, lo, size, &mut bricks);
                }
                bricks
            };
            let mut key = DefaultHasher::new();
            (VERSION, carving.source, grid.fine.to_bits(), base, coarser, &bricks).hash(&mut key);
            for c in &carving.clips {
                c.key_bits().hash(&mut key);
            }
            for e in &carving.edits {
                hash_edit(e, &mut key);
            }
            let key = key.finish();
            if let Some(m) = self.solids.get(&key) {
                return m.clone();
            }
            // Nothing coarser to draw it at: at the coarsest about the eye, and (seen from one) the
            // rings about it as narrow as they go.
            let last = wanted.level(0.0) >= grid.most && (eye.is_none() || coarser >= RING_SHRINKS);
            let at: std::collections::HashSet<(u32, [i32; 3])> = bricks.iter().copied().collect();
            // The level of the brick holding `p`, if one is drawn there.
            let level_at_point = |p: [f32; 3]| -> Option<u32> {
                (0..=grid.most).find(|&level| {
                    let h = grid.h(level);
                    at.contains(&(level, p.map(|c| ((c / h).floor() as i32).div_euclid(BRICK) * BRICK)))
                })
            };
            let mut out = Vec::new();
            {
                let _span = tracing::info_span!("carve_bricks", n = bricks.len()).entered();
                for &(level, lo) in &bricks {
                    let h = grid.h(level);
                    // The faces it meets a brick of another level across, asked at the middles of
                    // their quarters just beyond them.
                    let faces: [bool; 6] = std::array::from_fn(|f| {
                        let (axis, high) = (f / 2, f % 2 == 1);
                        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                        [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)].iter().any(|&(a, b)| {
                            let mut p = [0.0f32; 3];
                            p[axis] = if high { (lo[axis] + BRICK) as f32 * h + 0.25 * h } else { lo[axis] as f32 * h - 0.25 * h };
                            p[u] = (lo[u] as f32 + a * BRICK as f32) * h;
                            p[v] = (lo[v] as f32 + b * BRICK as f32) * h;
                            level_at_point(p).is_some_and(|l| l != level)
                        })
                    });
                    let made = self.brick(carving, &field, &reach, h, lo, faces);
                    out.extend(made.iter().copied());
                    if out.len() > MAX_PATCH_TRIS {
                        break;
                    }
                }
            }
            // Past the budget with the remade surface alone: coarser, before keeping anything.
            if out.len() > MAX_CARVED_TRIANGLES && !last {
                coarser += 1;
                continue;
            }
            {
                let _span = tracing::info_span!("carve_keep").entered();
                // Where no brick is drawn (no remade surface), the level about the eye: what is
                // kept there does not hang on where the eye is, which the key does not hold.
                let h_at = |p: [f32; 3]| -> f32 { grid.h(level_at_point(p).unwrap_or_else(|| wanted.level(0.0))) };
                for &t in &tris {
                    keep_outside(t, &reach, &h_at, 0, &mut out);
                }
            }
            if out.len() > MAX_CARVED_TRIANGLES && !last {
                coarser += 1;
                continue;
            }
            // Well within the budget: the next carving tries a step finer.
            let next = if coarser > 0 && out.len() * 3 < MAX_CARVED_TRIANGLES { coarser - 1 } else { coarser };
            self.coarser.insert(carving.source, next);
            return self.keep_solid(key, to_mesh(&out));
        }
    }

    fn keep_solid(&mut self, key: u64, mesh: MeshData) -> Arc<MeshData> {
        let mesh = Arc::new(mesh);
        if self.solids.len() >= MAX_CACHED_SOLIDS {
            self.solids.clear();
        }
        self.solids.insert(key, mesh.clone());
        mesh
    }

    /// The remade surface in the brick at cell `lo`, kept by what reaches it.
    fn brick(&mut self, carving: &Carving, field: &Field, reach: &[Reach], h: f32, lo: [i32; 3], faces: [bool; 6]) -> Arc<Vec<Tri>> {
        let pad = 8.0 * h;
        let blo = lo.map(|c| (c - 1) as f32 * h - pad);
        let bhi = lo.map(|c| (c + BRICK + 1) as f32 * h + pad);
        let mut key = DefaultHasher::new();
        (VERSION, carving.source, h.to_bits(), lo, faces).hash(&mut key);
        // What the brick is made of, and kept by: the edits that reach it (and its pad), in order.
        // Those beyond change no sign in it, nor any distance near its surface, so the brick is
        // asked of these alone: one stroke beside a much-carved element asks its few, not all.
        let near: Vec<Reach> = reach.iter().filter(|r| (0..3).all(|a| r.hi[a] >= blo[a] && r.lo[a] <= bhi[a])).copied().collect();
        for r in &near {
            hash_edit(&r.edit, &mut key);
        }
        // And the cut planes that come within `CLIP_REACH` cells of its own cells (and the one about
        // them it asks): further, a plane changes no sign the brick contours, nor any crossing on
        // its edges (only values deeper inside than the plane is near, and the colours come from the
        // uncut solid). A brick no plane comes near is its original's, made once for every piece.
        let (clo, chi) = (lo.map(|c| (c - 1) as f32 * h), lo.map(|c| (c + BRICK + 1) as f32 * h));
        let corners: Vec<[f32; 3]> = (0..8).map(|k| [0, 1, 2].map(|a| if (k >> a) & 1 == 0 { clo[a] } else { chi[a] })).collect();
        let clips: Vec<ClipPlane> = field.clips.iter().filter(|c| corners.iter().any(|&p| beyond(c, p) > -CLIP_REACH * h)).copied().collect();
        "clips".hash(&mut key);
        for c in &clips {
            c.key_bits().hash(&mut key);
        }
        let key = key.finish();
        if let Some(b) = self.bricks.get(&key) {
            return b.clone();
        }
        let _span = tracing::info_span!("carve_brick_made", edits = near.len()).entered();
        self.made += 1;
        let edits: Vec<Edit> = near.iter().map(|r| r.edit).collect();
        let field = Field { sdf: field.sdf, clips: &clips, edits: &edits };
        let mut contour = Contour::new(&field, &near, h);
        contour.visit(lo, BRICK);
        let mut made = contour.finish();
        skirt(&mut made, &field, lo, h, faces);
        let made = Arc::new(made);
        if self.bricks.len() >= MAX_CACHED_BRICKS {
            self.bricks.clear();
        }
        self.bricks.insert(key, made.clone());
        made
    }
}

/// One edit and how far it reaches.
#[derive(Clone, Copy)]
struct Reach {
    edit: Edit,
    /// From its centre, the furthest it changes anything.
    radius: f32,
    lo: [f32; 3],
    hi: [f32; 3],
}

impl Reach {
    fn new(edit: Edit) -> Reach {
        let bound = match edit.shape {
            Shape::Sphere { radius } => radius,
            Shape::Box { half, .. } => len3(half),
            Shape::Cylinder { radius, half_height, .. } => (radius * radius + half_height * half_height).sqrt(),
        };
        let (lo, hi) = edit.influence_bounds();
        Reach { edit, radius: bound + edit.blend, lo, hi }
    }

    /// How far `p` is outside what the edit changes (negative within it).
    fn g(&self, p: [f32; 3]) -> f32 {
        self.edit.distance(p) - self.edit.blend
    }
}

fn gmin(reach: &[Reach], p: [f32; 3]) -> f32 {
    reach.iter().fold(f32::INFINITY, |m, r| m.least(r.g(p)))
}

/// The carved solid's SDF.
struct Field<'a> {
    sdf: &'a MeshSdf,
    clips: &'a [ClipPlane],
    edits: &'a [Edit],
}

impl Field<'_> {
    /// The cut planes, then the edits, on `a` (the uncut solid at `p`).
    fn apply(&self, p: [f32; 3], mut a: Answer) -> Answer {
        for c in self.clips {
            a.distance = a.distance.most(beyond(c, p));
        }
        for e in self.edits {
            a = e.apply(p, a);
        }
        a
    }

    fn answer(&self, p: [f32; 3]) -> Answer {
        let a = self.sdf.sample(p, f32::INFINITY).unwrap_or(Answer::new(1e4, Material::Wood));
        self.apply(p, a)
    }

    fn value(&self, p: [f32; 3]) -> f32 {
        self.answer(p).distance
    }

    /// The distance at `p` if the solid is nearer than `limit` (exact), or a value no greater
    /// than it (not exact).
    fn bounded(&self, p: [f32; 3], limit: f32) -> (f32, bool) {
        match self.sdf.sample(p, limit) {
            Some(a) => (self.apply(p, a).distance, true),
            None => (self.apply(p, Answer::new(limit, Material::Wood)).distance, false),
        }
    }

    /// The unit gradient at `p` (out of the solid), by a tetrahedron of samples `eps` away.
    fn gradient(&self, p: [f32; 3], eps: f32) -> [f32; 3] {
        const K: [[f32; 3]; 4] = [[1.0, -1.0, -1.0], [-1.0, -1.0, 1.0], [-1.0, 1.0, -1.0], [1.0, 1.0, 1.0]];
        let mut g = [0.0f32; 3];
        for k in K {
            let f = self.value([p[0] + k[0] * eps, p[1] + k[1] * eps, p[2] + k[2] * eps]);
            for a in 0..3 {
                g[a] += k[a] * f;
            }
        }
        normalize(g).unwrap_or([0.0, 1.0, 0.0])
    }
}

/// Whether the block of `s` cells from cell `lo` can hold no remade surface: too far from every
/// edit, or wholly inside or outside the solid.
fn pruned(field: &Field, reach: &[Reach], h: f32, lo: [i32; 3], s: i32) -> bool {
    let c = lo.map(|i| (i as f32 + s as f32 * 0.5) * h);
    let r = s as f32 * h * 0.866_025_4;
    if gmin(reach, c) > DOMAIN * h + r {
        return true;
    }
    let (d, exact) = field.bounded(c, r + 2.0 * h);
    d > r + h || (exact && d < -(r + h))
}

/// The block of cells (aligned to bricks, a power of two of them along) holding every cell an
/// edit reaches.
fn root(reach: &[Reach], h: f32) -> Option<([i32; 3], i32)> {
    let pad = (DOMAIN + 2.0) * h;
    let mut lo = [i32::MAX; 3];
    let mut hi = [i32::MIN; 3];
    for r in reach {
        for a in 0..3 {
            lo[a] = lo[a].min(((r.lo[a] - pad) / h).floor() as i32);
            hi[a] = hi[a].max(((r.hi[a] + pad) / h).ceil() as i32);
        }
    }
    if reach.is_empty() {
        return None;
    }
    let lo = lo.map(|c| c.div_euclid(BRICK) * BRICK);
    let ext = (0..3).map(|a| hi[a] - lo[a]).max().unwrap_or(0);
    let mut size = BRICK;
    while size < ext && size < (1 << 24) {
        size *= 2;
    }
    Some((lo, size))
}

/// The bricks (each its level and its lowest cell on that level's grid) that may hold remade
/// surface in the block of `s` cells of the coarsest level from cell `lo`: each as coarse as
/// `wanted` allows it, a brick of a level made of eight of the next finer where it asks finer.
fn collect_bricks(field: &Field, reach: &[Reach], wanted: &Wanted, lo: [i32; 3], s: i32, out: &mut Vec<(u32, [i32; 3])>) {
    let most = wanted.grid.most;
    if pruned(field, reach, wanted.grid.h(most), lo, s) {
        return;
    }
    if s <= BRICK {
        finer_bricks(field, reach, wanted, most, lo, out);
        return;
    }
    let half = s / 2;
    for k in 0..8 {
        let child = [0, 1, 2].map(|a| lo[a] + ((k >> a) & 1) * half);
        collect_bricks(field, reach, wanted, child, half, out);
    }
}

/// The brick at `level` from cell `lo` (not pruned), or the bricks of finer levels within it that
/// `wanted` asks for.
fn finer_bricks(field: &Field, reach: &[Reach], wanted: &Wanted, level: u32, lo: [i32; 3], out: &mut Vec<(u32, [i32; 3])>) {
    let h = wanted.grid.h(level);
    let box_lo = lo.map(|c| c as f32 * h);
    let box_hi = lo.map(|c| (c + BRICK) as f32 * h);
    if level == 0 || wanted.level_of_box(box_lo, box_hi) >= level {
        out.push((level, lo));
        return;
    }
    let finer = level - 1;
    let fh = wanted.grid.h(finer);
    for k in 0..8 {
        let child = [0, 1, 2].map(|a| lo[a] * 2 + ((k >> a) & 1) * BRICK);
        if !pruned(field, reach, fh, child, BRICK) {
            finer_bricks(field, reach, wanted, finer, child, out);
        }
    }
}

/// Hangs a strip into the solid from every edge where the brick's surface ends at the `faces` it
/// meets a brick of another level across (its outermost cells there; in the order low x, high x,
/// low y, …), facing as the surface does: the other's surface lies a little apart, and the strip
/// closes the gap (as `chunk::skirt` does between chunks).
/// Each end hangs two cells deep, or to where the solid beneath it is deepest if that is nearer,
/// so nothing hung from one face of a thin wall comes out of the other (`chunk::deepest`).
fn skirt(tris: &mut Vec<Tri>, field: &Field, lo: [i32; 3], h: f32, faces: [bool; 6]) {
    if !faces.contains(&true) {
        return;
    }
    type EdgeKey = ([u32; 3], [u32; 3]);
    let key = |v: &Vertex| v.pos.map(f32::to_bits);
    let mut edges: HashMap<EdgeKey, (usize, Vertex, Vertex)> = HashMap::new();
    for t in tris.iter() {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (ka, kb) = (key(&a), key(&b));
            let e = edges.entry(if ka < kb { (ka, kb) } else { (kb, ka) }).or_insert((0, a, b));
            e.0 += 1;
        }
    }
    let eps = 1e-3 * h;
    let low = lo.map(|c| c as f32 * h + eps);
    let high = lo.map(|c| (c + BRICK - 1) as f32 * h - eps);
    let on_face = |a: &Vertex, b: &Vertex| {
        (0..3).any(|k| (faces[2 * k] && a.pos[k] <= low[k] && b.pos[k] <= low[k]) || (faces[2 * k + 1] && a.pos[k] >= high[k] && b.pos[k] >= high[k]))
    };
    let mut hung: HashMap<[u32; 3], Vertex> = HashMap::new();
    let mut lowered = |v: Vertex| -> Vertex {
        *hung.entry(key(&v)).or_insert_with(|| {
            let depth = deepest(field, v.pos, v.normal, 2.0 * h);
            Vertex { pos: [0, 1, 2].map(|k| v.pos[k] - v.normal[k] * depth), ..v }
        })
    };
    let mut open: Vec<(Vertex, Vertex)> = edges.into_values().filter(|(n, a, b)| *n == 1 && on_face(a, b)).map(|(_, a, b)| (a, b)).collect();
    open.sort_by_key(|x| (key(&x.0), key(&x.1)));
    for (a, b) in open {
        let (a2, b2) = (lowered(a), lowered(b));
        if a2.pos == a.pos && b2.pos == b.pos {
            continue;
        }
        tris.push([b, a, a2]);
        tris.push([b, a2, b2]);
    }
}

/// How deep below `p` along `-n` the solid is deepest, no deeper than `most`, asked a sixth of it at
/// a time until the line leaves the solid.
fn deepest(field: &Field, p: [f32; 3], n: [f32; 3], most: f32) -> f32 {
    const STEPS: usize = 6;
    let (mut best, mut lowest) = (0.0, f32::INFINITY);
    for k in 1..=STEPS {
        let t = most * k as f32 / STEPS as f32;
        let d = field.value([0, 1, 2].map(|a| p[a] - n[a] * t));
        if d >= 0.0 {
            break;
        }
        if d < lowest {
            (best, lowest) = (t, d);
        }
    }
    best
}

/// Dual contouring of one brick (with what it asks of the cells about it).
struct Contour<'a> {
    field: &'a Field<'a>,
    reach: &'a [Reach],
    h: f32,
    corners: HashMap<[i32; 3], f32>,
    crossings: HashMap<([i32; 3], u8), Crossing>,
    cells: HashMap<[i32; 3], Option<u32>>,
    verts: Vec<Vertex>,
    tris: Vec<[u32; 3]>,
}

impl<'a> Contour<'a> {
    fn new(field: &'a Field<'a>, reach: &'a [Reach], h: f32) -> Contour<'a> {
        Contour { field, reach, h, corners: HashMap::new(), crossings: HashMap::new(), cells: HashMap::new(), verts: Vec::new(), tris: Vec::new() }
    }

    fn at(&self, i: [i32; 3]) -> [f32; 3] {
        i.map(|c| c as f32 * self.h)
    }

    fn corner(&mut self, i: [i32; 3]) -> f32 {
        if let Some(&d) = self.corners.get(&i) {
            return d;
        }
        let d = self.field.value(self.at(i));
        self.corners.insert(i, d);
        d
    }

    fn visit(&mut self, lo: [i32; 3], s: i32) {
        if pruned(self.field, self.reach, self.h, lo, s) {
            return;
        }
        if s <= LEAF {
            self.leaf(lo, s);
            return;
        }
        let half = s / 2;
        for k in 0..8 {
            let child = [0, 1, 2].map(|a| lo[a] + ((k >> a) & 1) * half);
            self.visit(child, half);
        }
    }

    /// A quad for every grid edge in the block (from its corners in it) the surface crosses, joining
    /// the vertices of the four cells about it.
    fn leaf(&mut self, lo: [i32; 3], s: i32) {
        for x in 0..s {
            for y in 0..s {
                for z in 0..s {
                    let i = [lo[0] + x, lo[1] + y, lo[2] + z];
                    let di = self.corner(i);
                    for axis in 0..3 {
                        let mut j = i;
                        j[axis] += 1;
                        let dj = self.corner(j);
                        if (di < 0.0) == (dj < 0.0) {
                            continue;
                        }
                        let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                        let mut quad = [0u32; 4];
                        let mut whole = true;
                        for (q, (du, dv)) in [(0, 0), (1, 0), (1, 1), (0, 1)].into_iter().enumerate() {
                            let mut c = i;
                            c[u] += du - 1;
                            c[v] += dv - 1;
                            match self.vertex(c) {
                                Some(k) => quad[q] = k,
                                None => {
                                    whole = false;
                                    break;
                                }
                            }
                        }
                        if !whole {
                            continue;
                        }
                        // Counter-clockwise seen from outside (as `chunk::net` makes them).
                        let [a, b, c, d] = if di < 0.0 { quad } else { [quad[0], quad[3], quad[2], quad[1]] };
                        let [pa, pb, pc, pd] = [a, b, c, d].map(|k| self.verts[k as usize].pos);
                        if dist2(pa, pc) <= dist2(pb, pd) {
                            self.tris.push([a, b, c]);
                            self.tris.push([a, c, d]);
                        } else {
                            self.tris.push([a, b, d]);
                            self.tris.push([b, c, d]);
                        }
                    }
                }
            }
        }
    }

    fn vertex(&mut self, c: [i32; 3]) -> Option<u32> {
        if let Some(&v) = self.cells.get(&c) {
            return v;
        }
        let v = self.make_vertex(c);
        self.cells.insert(c, v);
        v
    }

    /// Where the surface crosses the grid edge from corner `i` along `axis`, and its normal there.
    fn crossing(&mut self, i: [i32; 3], axis: usize) -> Crossing {
        if let Some(&x) = self.crossings.get(&(i, axis as u8)) {
            return x;
        }
        let mut j = i;
        j[axis] += 1;
        let (p0, p1) = (self.at(i), self.at(j));
        let (mut t0, mut f0, mut t1, mut f1) = (0.0f32, self.corner(i), 1.0f32, self.corner(j));
        let mut t = f0 / (f0 - f1);
        // Regula falsi (Illinois) on the SDF along the edge.
        let mut side = 0i8;
        for _ in 0..6 {
            if f1 == f0 {
                break;
            }
            t = ((t0 * f1 - t1 * f0) / (f1 - f0)).clamp(0.0, 1.0);
            let f = self.field.value(lerp3(p0, p1, t));
            if f == 0.0 {
                break;
            }
            if (f < 0.0) == (f0 < 0.0) {
                t0 = t;
                f0 = f;
                if side == -1 {
                    f1 *= 0.5;
                }
                side = -1;
            } else {
                t1 = t;
                f1 = f;
                if side == 1 {
                    f0 *= 0.5;
                }
                side = 1;
            }
        }
        let x = lerp3(p0, p1, t);
        let n = self.field.gradient(x, 0.05 * self.h);
        self.crossings.insert((i, axis as u8), (x, n));
        (x, n)
    }

    /// The vertex of cell `c` (from corner `c` to `c + 1`), if the surface crosses it within reach
    /// of an edit: where the planes of its crossings meet (kept within the cell), drawn as the
    /// original where it is the original and as cut wood where it was cut.
    fn make_vertex(&mut self, c: [i32; 3]) -> Option<u32> {
        let h = self.h;
        let middle = c.map(|i| (i as f32 + 0.5) * h);
        if gmin(self.reach, middle) > DOMAIN * h {
            return None;
        }
        let mut d = [0.0f32; 8];
        for (k, o) in CUBE.iter().enumerate() {
            d[k] = self.corner([c[0] + o[0], c[1] + o[1], c[2] + o[2]]);
        }
        let solid = d.iter().filter(|v| **v < 0.0).count();
        if solid == 0 || solid == 8 {
            return None;
        }
        let mut planes: Vec<Crossing> = Vec::with_capacity(12);
        for &(a, b) in &CUBE_EDGES {
            if (d[a] < 0.0) == (d[b] < 0.0) {
                continue;
            }
            let o = CUBE[a];
            let axis = (0..3).find(|&k| CUBE[a][k] != CUBE[b][k]).unwrap_or(0);
            planes.push(self.crossing([c[0] + o[0], c[1] + o[1], c[2] + o[2]], axis));
        }
        let n = planes.len() as f32;
        let mut mass = [0.0f32; 3];
        for (p, _) in &planes {
            for a in 0..3 {
                mass[a] += p[a] / n;
            }
        }
        let mut ata = [[0.0f32; 3]; 3];
        let mut atb = [0.0f32; 3];
        for (p, nrm) in &planes {
            let b = dot3(*nrm, sub3(*p, mass));
            for r in 0..3 {
                for k in 0..3 {
                    ata[r][k] += nrm[r] * nrm[k];
                }
                atb[r] += nrm[r] * b;
            }
        }
        for (r, row) in ata.iter_mut().enumerate() {
            row[r] += LAMBDA;
        }
        let off = solve3(ata, atb).unwrap_or([0.0; 3]);
        let pos = [0, 1, 2].map(|a| (mass[a] + off[a]).clamp(c[a] as f32 * h, (c[a] + 1) as f32 * h));

        let field = self.field;
        let ans = field.answer(pos);
        let grad = field.gradient(pos, 0.05 * h);
        // How far inside the original solid (the union of its parts: not a part's surface buried
        // in another) the vertex is.
        let depth = -field.sdf.sample(pos, f32::INFINITY).map_or(f32::NEG_INFINITY, |a| a.distance);
        let original = if depth.abs() <= 0.25 * h { field.sdf.surface_at(pos, 0.3 * h).filter(|s| dot3(s.normal, grad) > 0.5) } else { None };
        let vertex = match original {
            Some(s) => Vertex { pos, normal: s.normal, material: s.material, tint: s.tint },
            None if depth > 0.0 => {
                // Cut: fresh wood, shading from the bark's tint at the rim over a cell or so.
                let cut = cut_face_tint(ans.material);
                let rim = field.sdf.surface_at(pos, 1.5 * h).map_or(cut, |s| s.tint);
                let w = ((depth - 0.25 * h) / (1.25 * h)).clamp(0.0, 1.0);
                let tint = [0, 1, 2].map(|k| (rim[k] as f32 + (cut[k] as f32 - rim[k] as f32) * w).round().clamp(0.0, 255.0) as u8);
                Vertex { pos, normal: grad, material: ans.material, tint }
            }
            None => Vertex { pos, normal: grad, material: ans.material, tint: [255; 3] },
        };
        self.verts.push(vertex);
        Some((self.verts.len() - 1) as u32)
    }

    /// The brick's triangles, each corner turned to its face's normal where the face turns sharply
    /// from it (a carve's rim), cut to within `PATCH_REACH` cells of an edit's reach.
    fn finish(self) -> Vec<Tri> {
        let mut out = Vec::with_capacity(self.tris.len());
        let reach_h = PATCH_REACH * self.h;
        for t in &self.tris {
            let mut v = t.map(|k| self.verts[k as usize]);
            let Some(face) = normalize(cross3(sub3(v[1].pos, v[0].pos), sub3(v[2].pos, v[0].pos))) else { continue };
            for x in &mut v {
                if dot3(x.normal, face) < SHARP {
                    x.normal = face;
                }
            }
            let s = v.map(|x| reach_h - gmin(self.reach, x.pos));
            clip_keep(v, s, &mut out);
        }
        out
    }
}

/// `t`, or the parts of it, outside every edit's reach by `KEEP` cells.
///
/// It is divided only where the edge of what is kept may cross it: each reach's `g` is a distance
/// (it grows no faster than the point moves), so a triangle whose every point lies within `rad` of
/// its middle is wholly on one side of a reach's edge when `g` at the middle is further than `rad`
/// from `keep`; nor does a reach cross a triangle beyond its bounding ball. Dividing every triangle near an edit down to a cell, as before, made a few dozen
/// plank triangles of a carved and cut bridge into 1.2 million (played by hand, 2026-11-28).
fn keep_outside(t: Tri, reach: &[Reach], h_at: &dyn Fn([f32; 3]) -> f32, depth: u32, out: &mut Vec<Tri>) {
    let mid = [0, 1, 2].map(|a| (t[0].pos[a] + t[1].pos[a] + t[2].pos[a]) / 3.0);
    let h = h_at(mid);
    let keep = KEEP * h;
    // Only the reaches whose bounds come within `keep` of the triangle's can cut it.
    let (tlo, thi) = ([0, 1, 2].map(|a| t[0].pos[a].least(t[1].pos[a]).least(t[2].pos[a]) - keep), [0, 1, 2].map(|a| t[0].pos[a].most(t[1].pos[a]).most(t[2].pos[a]) + keep));
    let near: Vec<Reach> = reach.iter().filter(|r| (0..3).all(|a| r.hi[a] >= tlo[a] && r.lo[a] <= thi[a])).copied().collect();
    let reach = &near[..];
    let rad = t.iter().map(|v| dist2(v.pos, mid)).fold(0.0f32, f32::most).sqrt();
    let mut crossed = false;
    for r in reach {
        // Each reach is convex: a triangle whose corners are all within one is wholly within it.
        if t.iter().all(|v| r.g(v.pos) < keep) {
            return;
        }
        let at_mid = r.g(mid) - keep;
        if at_mid < -rad {
            return;
        }
        // Both must allow it: near the middle (tight for small triangles), and within the reach's
        // bounding ball of the triangle itself (tight for a long one passing by).
        if !crossed && at_mid <= rad && point_triangle_distance(r.edit.center, t[0].pos, t[1].pos, t[2].pos) <= r.radius + keep {
            crossed = true;
        }
    }
    if !crossed {
        out.push(t);
        return;
    }
    let longest = dist2(t[0].pos, t[1].pos).most(dist2(t[1].pos, t[2].pos)).most(dist2(t[2].pos, t[0].pos)).sqrt();
    if longest <= h || depth >= MAX_DEPTH {
        let s = t.map(|v| gmin(reach, v.pos) - keep);
        clip_keep(t, s, out);
        return;
    }
    let ab = lerp_vertex(t[0], t[1], 0.5);
    let bc = lerp_vertex(t[1], t[2], 0.5);
    let ca = lerp_vertex(t[2], t[0], 0.5);
    for child in [[t[0], ab, ca], [ab, t[1], bc], [ca, bc, t[2]], [ab, bc, ca]] {
        keep_outside(child, reach, h_at, depth + 1, out);
    }
}

/// The part of `t` where `s` (given at its corners, linear between) is not negative, as triangles
/// wound as `t` is.
fn clip_keep(t: Tri, s: [f32; 3], out: &mut Vec<Tri>) {
    let inside = s.map(|x| x >= 0.0);
    let at = |i: usize, j: usize| lerp_vertex(t[i], t[j], s[i] / (s[i] - s[j]));
    match inside.iter().filter(|b| **b).count() {
        3 => out.push(t),
        2 => {
            let o = inside.iter().position(|b| !b).unwrap_or(0);
            let (i, k) = ((o + 1) % 3, (o + 2) % 3);
            let q = at(k, o);
            let p = at(i, o);
            out.push([t[i], t[k], q]);
            out.push([t[i], q, p]);
        }
        1 => {
            let i = inside.iter().position(|b| *b).unwrap_or(0);
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            out.push([t[i], at(i, j), at(i, k)]);
        }
        _ => {}
    }
}

/// The grids a carving is remade on: the finest cell `fine`, and how many times it may be doubled
/// (`most`, up to `MAX_LEVEL`) for a coarser level.
#[derive(Clone, Copy, Debug)]
struct Grid {
    fine: f32,
    most: u32,
}

impl Grid {
    /// The finest cell: a sixth of the smallest edit, but no finer than its maker's size allows
    /// (`CELLS_PER_STAMP` to their height), a power of two (in the element's units), within what
    /// the element's size allows. Each level doubles it, to no coarser than its longest side over
    /// `COARSEST_ALONG_FAR`.
    ///
    /// Bound to the maker's size, the grid stays the same while one size carves: a small stroke
    /// among a person's strokes used to make the whole grid finer, and every brick was made again
    /// (a third of a second to three seconds a stroke, played by hand 2026-11-28).
    fn new(edits: &[Edit], sdf: &MeshSdf) -> Grid {
        let mut h = f32::INFINITY;
        for e in edits {
            let feature = match e.shape {
                Shape::Sphere { radius } => radius,
                Shape::Box { half, .. } => half[0].least(half[1]).least(half[2]),
                Shape::Cylinder { radius, half_height, .. } => radius.least(half_height),
            };
            // `stamp_size` is the maker's height, in the element's units as the edit is.
            let finest = e.stamp_size / CELLS_PER_STAMP;
            h = h.least((feature / CELLS_PER_FEATURE).most(finest));
        }
        let (lo, hi) = (sdf.lo(), sdf.hi());
        let longest = (hi[0] - lo[0]).most(hi[1] - lo[1]).most(hi[2] - lo[2]).most(1e-3);
        let h = h.clamp(longest / FINEST_ALONG, longest / COARSEST_ALONG).most(1e-4);
        // The power of two at or below (a positive, normal float's exponent alone).
        let fine = f32::from_bits(h.to_bits() & 0x7f80_0000);
        let mut most = 0;
        while most < MAX_LEVEL && fine * 2f32.powi(most as i32 + 1) <= longest / COARSEST_ALONG_FAR {
            most += 1;
        }
        Grid { fine, most }
    }

    /// The cell of `level` (no coarser than the coarsest).
    fn h(&self, level: u32) -> f32 {
        self.fine * 2f32.powi(level.min(self.most) as i32)
    }
}

/// Where a carved element is seen from, in its own frame and units: the viewer's eyes, and how tall
/// they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub at: [f32; 3],
    pub size: f32,
}

/// Viewer heights from the eye within which a brick of a carving is drawn at its finest; each
/// doubling of that is a level coarser (`MAX_LEVEL` at most). Half what the whole element is drawn
/// finest within (`compose`'s `FINEST_WITHIN`): a tiny's long dig, all within eight of their heights,
/// drew more than the budget at its finest and went a level coarser all over (played by hand,
/// 2026-11-29).
pub const BRICK_FINEST_WITHIN: f32 = 4.0;

/// The level of detail asked of a brick `heights` viewer heights from the eye (`BRICK_FINEST_WITHIN`).
pub fn level_at(heights: f32) -> u32 {
    let mut level = 0;
    while level < MAX_LEVEL && heights > BRICK_FINEST_WITHIN * 2f32.powi(level as i32) {
        level += 1;
    }
    level
}

/// How many times the budget halves the distances from the eye a carving is drawn finest within
/// (`Wanted::level`) before it makes every brick a level coarser.
const RING_SHRINKS: u32 = 2;

/// The level each place is asked to be drawn at: no finer than `base`, nor than the eye asks of
/// it, `coarser` steps coarser for the budget: seen from an eye, first the rings about it
/// narrower (up to `RING_SHRINKS` halvings: what is about the eye stays finest), then every brick
/// a level coarser.
#[derive(Clone, Copy)]
struct Wanted {
    grid: Grid,
    base: u32,
    coarser: u32,
    eye: Option<Eye>,
}

impl Wanted {
    /// The level asked at `heights` viewer heights from the eye.
    fn level(&self, heights: f32) -> u32 {
        let (seen, shift) = match self.eye {
            Some(_) => (level_at(heights * 2f32.powi(self.coarser.min(RING_SHRINKS) as i32)), self.coarser.saturating_sub(RING_SHRINKS)),
            None => (0, self.coarser),
        };
        (self.base.max(seen) + shift).min(self.grid.most)
    }

    fn level_of_box(&self, lo: [f32; 3], hi: [f32; 3]) -> u32 {
        match self.eye {
            Some(e) => {
                let d = len3([0, 1, 2].map(|a| (lo[a] - e.at[a]).most(e.at[a] - hi[a]).most(0.0)));
                self.level(d / e.size.most(1e-6))
            }
            None => self.level(0.0),
        }
    }

}

/// Every triangle of the body of `scene`, in its frame.
fn solid_tris(scene: &Scene) -> Vec<Tri> {
    let mut out = Vec::new();
    for inst in &scene.instances {
        if !scene.is_body(inst) {
            continue;
        }
        let Some(mesh) = scene.meshes.get(inst.mesh as usize) else { continue };
        let sc = inst.scale;
        let inv = sc.map(|s| if s.abs() > 1e-5 { 1.0 / s } else { 1.0 });
        let place = |v: &Vertex| {
            let r = quat_rotate(inst.rot, [v.pos[0] * sc[0], v.pos[1] * sc[1], v.pos[2] * sc[2]]);
            let n = quat_rotate(inst.rot, [v.normal[0] * inv[0], v.normal[1] * inv[1], v.normal[2] * inv[2]]);
            Vertex { pos: [inst.pos[0] + r[0], inst.pos[1] + r[1], inst.pos[2] + r[2]], normal: normalize(n).unwrap_or([0.0, 1.0, 0.0]), ..*v }
        };
        for tri in mesh.indices.as_chunks::<3>().0 {
            let (Some(a), Some(b), Some(c)) = (mesh.vertices.get(tri[0] as usize), mesh.vertices.get(tri[1] as usize), mesh.vertices.get(tri[2] as usize)) else { continue };
            out.push([place(a), place(b), place(c)]);
        }
    }
    out
}

fn to_mesh(tris: &[Tri]) -> MeshData {
    let mut m = MeshData { vertices: Vec::with_capacity(tris.len() * 3), indices: Vec::with_capacity(tris.len() * 3), fastened: Vec::new() };
    for t in tris {
        for v in t {
            m.indices.push(m.vertices.len() as u32);
            m.vertices.push(*v);
        }
    }
    m
}

fn hash_edit(e: &Edit, h: &mut DefaultHasher) {
    e.op.hash(h);
    if let Some(plane) = e.cut {
        plane.key_bits().hash(h);
    }
    match e.shape {
        Shape::Sphere { radius } => (0u8, radius.to_bits()).hash(h),
        Shape::Box { half, round } => (1u8, half.map(f32::to_bits), round.to_bits()).hash(h),
        Shape::Cylinder { radius, half_height, round } => (2u8, radius.to_bits(), half_height.to_bits(), round.to_bits()).hash(h),
    }
    e.center.map(f32::to_bits).hash(h);
    e.blend.to_bits().hash(h);
    e.material.hash(h);
}

fn solve3(m: [[f32; 3]; 3], b: [f32; 3]) -> Option<[f32; 3]> {
    let det3 = |m: [[f32; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let det = det3(m);
    if det.abs() < 1e-12 {
        return None;
    }
    let mut x = [0.0f32; 3];
    for (col, xc) in x.iter_mut().enumerate() {
        let mut mc = m;
        for r in 0..3 {
            mc[r][col] = b[r];
        }
        *xc = det3(mc) / det;
    }
    Some(x)
}

fn quat_rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [qx, qy, qz, qw] = q;
    let tx = 2.0 * (qy * v[2] - qz * v[1]);
    let ty = 2.0 * (qz * v[0] - qx * v[2]);
    let tz = 2.0 * (qx * v[1] - qy * v[0]);
    [v[0] + qw * tx + (qy * tz - qz * ty), v[1] + qw * ty + (qz * tx - qx * tz), v[2] + qw * tz + (qx * ty - qy * tx)]
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn len3(a: [f32; 3]) -> f32 {
    dot3(a, a).sqrt()
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = sub3(a, b);
    dot3(d, d)
}

fn normalize(a: [f32; 3]) -> Option<[f32; 3]> {
    let l = len3(a);
    (l > 1e-20).then(|| a.map(|c| c / l))
}
