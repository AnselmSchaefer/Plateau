//! Scale-stamped SDF sculpting & digging overlay (POC_PLAN.md, step 8; AGENTS.md).
//!
//! Lets players raise hills, dig caves, and build rooms at their current size (tiny to person)
//! as an append-only list of exact SDF edits laid over any `Region` (`Edited<R>`).
//!
//! - **Deterministic & Lipschitz-safe**: every primitive (`Sphere`, `Box`, `Cylinder`) has an exact
//!   Euclidean SDF (`|grad d| == 1`), combined with the same deterministic `min`/`max`/`smooth_union`
//!   /`smooth_cut` math as `plateau-sdk`, so `chunk::make`'s coarse pass, `Body::step`, `reach`,
//!   and `laws` work automatically without missing caves or overshooting surfaces.
//! - **Exact chronological spatial index**: a binary tree over chronological edit ranges prunes
//!   batches and points outside an edit's influence (`box_d > 0` and `d` outside blend reach)
//!   while producing bit-for-bit identical answers to sequential evaluation.
//! - **Composable world save format (`WorldSave`)**: versioned, human-readable line format
//!   persisting area identity, seed, and `sdf` edits with exact `f32` round-trip precision,
//!   designed to accommodate future composable `.wasm` elements and portable `Scene` objects.

use std::borrow::Borrow;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;
use crate::math::Exact;

use wasmtime::bail;

use crate::compose::PlacedElement;
use crate::cut::ClipPlane;
use crate::graph::{Kind, Node as GraphNode, Relation};
use crate::modules::{SavedModule, parse_module_line, write_module_records};
use crate::physics::{Inventory, Tool, WorldMode};
use crate::rules::RuleBook;
use crate::water::{WaterBody, WaterLog};
use crate::{Answer, Command, Description, ElementBounds, Material, PlayerState, Region, Result, Scene, chunk};

/// Whether an SDF edit adds material or carves space away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Op {
    Add,
    Carve,
}

impl Op {
    pub fn name(self) -> &'static str {
        match self {
            Op::Add => "add",
            Op::Carve => "carve",
        }
    }

    pub fn from_name(s: &str) -> Option<Op> {
        match s {
            "add" => Some(Op::Add),
            "carve" => Some(Op::Carve),
            _ => None,
        }
    }
}

/// Exact Euclidean SDF primitives (`|grad d| == 1` everywhere).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Shape {
    /// A ball of radius `radius` (smooth-blended hills, domes, caves, tunnels).
    Sphere { radius: f32 },
    /// An axis-aligned cuboid reaching `half` from its center, edges rounded by `round` within `half`.
    Box { half: [f32; 3], round: f32 },
    /// An upright cylinder of `radius` and `half_height`, edges rounded by `round` within those extents.
    Cylinder { radius: f32, half_height: f32, round: f32 },
}

impl Shape {
    /// Tight half-extents of the shape about its center.
    pub fn half_extents(self) -> [f32; 3] {
        match self {
            Shape::Sphere { radius } => [radius, radius, radius],
            Shape::Box { half, .. } => half,
            Shape::Cylinder { radius, half_height, .. } => [radius, half_height, radius],
        }
    }

    /// Characteristic radius for UI/brush sizing.
    pub fn radius(self) -> f32 {
        match self {
            Shape::Sphere { radius } => radius,
            Shape::Box { half, .. } => max_f32(half[0], max_f32(half[1], half[2])),
            Shape::Cylinder { radius, half_height, .. } => max_f32(radius, half_height),
        }
    }

    /// Scales every linear dimension of this shape uniformly by `s`.
    pub fn scaled(self, s: f32) -> Shape {
        match self {
            Shape::Sphere { radius } => Shape::Sphere { radius: radius * s },
            Shape::Box { half, round } => Shape::Box { half: [half[0] * s, half[1] * s, half[2] * s], round: round * s },
            Shape::Cylinder { radius, half_height, round } => {
                Shape::Cylinder { radius: radius * s, half_height: half_height * s, round: round * s }
            }
        }
    }

    /// Analytical geometric volume of this shape in cubic metres (deterministic).
    pub fn volume_m3(self) -> f32 {
        match self {
            Shape::Sphere { radius } => (4.0 / 3.0) * std::f32::consts::PI * radius * radius * radius,
            Shape::Box { half, .. } => 8.0 * half[0] * half[1] * half[2],
            Shape::Cylinder { radius, half_height, .. } => std::f32::consts::PI * radius * radius * (2.0 * half_height),
        }
    }

    /// Exact Euclidean signed distance from `q = p - center` to the shape's surface.
    pub fn distance(self, q: [f32; 3]) -> f32 {
        match self {
            Shape::Sphere { radius } => (q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt() - radius,
            Shape::Box { half, round } => {
                let r = min_f32(round, min_f32(half[0], min_f32(half[1], half[2])));
                let bx = abs_f32(q[0]) - (half[0] - r);
                let by = abs_f32(q[1]) - (half[1] - r);
                let bz = abs_f32(q[2]) - (half[2] - r);
                let ox = max_f32(bx, 0.0);
                let oy = max_f32(by, 0.0);
                let oz = max_f32(bz, 0.0);
                let out = (ox * ox + oy * oy + oz * oz).sqrt();
                let inside = min_f32(max_f32(bx, max_f32(by, bz)), 0.0);
                out + inside - r
            }
            Shape::Cylinder { radius, half_height, round } => {
                let r = min_f32(round, min_f32(radius, half_height));
                let radial = (q[0] * q[0] + q[2] * q[2]).sqrt() - (radius - r);
                let vertical = abs_f32(q[1]) - (half_height - r);
                let ox = max_f32(radial, 0.0);
                let oy = max_f32(vertical, 0.0);
                let out = (ox * ox + oy * oy).sqrt();
                let inside = min_f32(max_f32(radial, vertical), 0.0);
                out + inside - r
            }
        }
    }

    pub fn validate(self) -> Result<()> {
        match self {
            Shape::Sphere { radius } => {
                if !radius.is_finite() || radius <= 0.0 {
                    bail!("sphere radius must be finite and positive, got {radius}");
                }
            }
            Shape::Box { half, round } => {
                for a in half {
                    if !a.is_finite() || a <= 0.0 {
                        bail!("box half-extents must be finite and positive, got {half:?}");
                    }
                }
                if !round.is_finite() || round < 0.0 {
                    bail!("box round must be finite and non-negative, got {round}");
                }
            }
            Shape::Cylinder { radius, half_height, round } => {
                if !radius.is_finite() || radius <= 0.0 || !half_height.is_finite() || half_height <= 0.0 {
                    bail!("cylinder dimensions must be finite and positive, got r={radius}, h={half_height}");
                }
                if !round.is_finite() || round < 0.0 {
                    bail!("cylinder round must be finite and non-negative, got {round}");
                }
            }
        }
        Ok(())
    }
}

/// A set of materials (bit `m as usize` for each material `m` in it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Mask(pub u16);

impl Mask {
    /// The materials `ms`.
    pub fn of(ms: impl IntoIterator<Item = Material>) -> Mask {
        Mask(ms.into_iter().fold(0u16, |b, m| b | (1 << m as u16)))
    }

    pub fn has(self, m: Material) -> bool {
        self.0 & (1 << m as u16) != 0
    }

    /// Its materials' names, joined by commas (as saved).
    pub fn names(self) -> String {
        Material::ALL.into_iter().filter(|&m| self.has(m)).map(Material::name).collect::<Vec<_>>().join(",")
    }

    pub fn from_names(s: &str) -> Option<Mask> {
        let mut ms = Vec::new();
        for name in s.split(',') {
            ms.push(material_from_name(name)?);
        }
        Some(Mask::of(ms))
    }
}

/// One scale-stamped SDF sculpt or carve operation.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Edit {
    pub op: Op,
    pub shape: Shape,
    pub center: [f32; 3],
    /// Smooth blend width in metres (`0.0` for sharp union/subtraction).
    pub blend: f32,
    /// Material of added solid (`Some`), or optional exposed interior material when carving (`None` keeps base material).
    pub material: Option<Material>,
    /// Player height in metres when this edit was stamped.
    pub stamp_size: f32,
    /// Tool used to make this edit (`Tool::All` when a save or log omits it; `WORLD_PLAN.md`, phase H).
    #[serde(default)]
    pub tool: Tool,
    /// The mode the world was in when this edit was made (`Workshop` when a save omits it, and for engine-made
    /// edits), so a save that changed mode is verified edit by edit under the rules then in force.
    #[serde(default, skip_serializing_if = "WorldMode::is_workshop")]
    pub mode: WorldMode,
    /// A carve that takes only these materials (`WORLD_PLAN.md`, phases H and J: a shovel takes the
    /// moss off a stone wall and stops at the stone). Applied with its `MaskField`, kept beside it
    /// in its `EditLog`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only: Option<Mask>,
    /// A box it leaves as it was (`WORLD_PLAN.md`, V: a person's brush carves about a tiny's
    /// reserve, not into it): its shape is its own less the box.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spare: Option<Spare>,
    /// A partition mask removes only the part of its box on the discarded side of
    /// this plane. It follows existing additions in the local log, before later strokes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<ClipPlane>,
}

/// A box an edit leaves as it was (`Edit::spare`).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Spare {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

impl Spare {
    /// Exact signed distance from `p` to the box (negative inside).
    pub fn distance(&self, p: [f32; 3]) -> f32 {
        let q: [f32; 3] = std::array::from_fn(|a| max_f32(self.lo[a] - p[a], p[a] - self.hi[a]));
        let out: [f32; 3] = q.map(|v| max_f32(v, 0.0));
        let outside = (out[0] * out[0] + out[1] * out[1] + out[2] * out[2]).sqrt();
        outside + min_f32(max_f32(q[0], max_f32(q[1], q[2])), 0.0)
    }

    /// Whether `p` is in it.
    pub fn contains(&self, p: [f32; 3]) -> bool {
        (0..3).all(|a| p[a] >= self.lo[a] && p[a] <= self.hi[a])
    }

    /// Whether the box `lo..hi` is wholly in it.
    pub fn holds(&self, lo: [f32; 3], hi: [f32; 3]) -> bool {
        self.contains(lo) && self.contains(hi)
    }

    /// Whether the box `lo..hi`, grown by `pad` on each side (for a blended edit's fillet), is
    /// wholly in it.
    pub fn holds_grown(&self, lo: [f32; 3], hi: [f32; 3], pad: f32) -> bool {
        (0..3).all(|a| self.lo[a] <= lo[a] - pad && self.hi[a] >= hi[a] + pad)
    }
}

impl Edit {
    pub fn add(shape: Shape, center: [f32; 3], blend: f32, material: Material, stamp_size: f32) -> Edit {
        Edit { op: Op::Add, shape, center, blend, material: Some(material), stamp_size, tool: Tool::All, mode: WorldMode::Workshop, only: None, spare: None, cut: None }
    }

    pub fn carve(shape: Shape, center: [f32; 3], blend: f32, material: Option<Material>, stamp_size: f32) -> Edit {
        Edit { op: Op::Carve, shape, center, blend, material, stamp_size, tool: Tool::All, mode: WorldMode::Workshop, only: None, spare: None, cut: None }
    }

    pub fn with_tool(mut self, tool: Tool) -> Edit {
        self.tool = tool;
        self
    }

    pub fn validate(&self) -> Result<()> {
        if self.only.is_some() && self.op != Op::Carve {
            bail!("only a carve can take only some materials");
        }
        if let Some(plane) = self.cut {
            plane.validate()?;
            if self.op != Op::Carve || !matches!(self.shape, Shape::Box { round: 0.0, .. })
                || self.blend != 0.0 || self.only.is_some() || self.spare.is_some() || self.material.is_some()
                || self.tool != Tool::All || self.mode != WorldMode::Workshop
            {
                bail!("invalid local cut mask");
            }
        }
        self.shape.validate()?;
        if !self.center.iter().all(|c| c.is_finite()) {
            bail!("edit center must be finite, got {:?}", self.center);
        }
        if !self.blend.is_finite() || self.blend < 0.0 {
            bail!("edit blend must be finite and non-negative, got {}", self.blend);
        }
        if !self.stamp_size.is_finite() || self.stamp_size <= 0.0 {
            bail!("edit stamp_size must be finite and positive, got {}", self.stamp_size);
        }
        if self.op == Op::Add && self.material.is_none() {
            bail!("add edit requires a material");
        }
        if let Some(sp) = self.spare
            && !(sp.lo.iter().chain(&sp.hi).all(|c| c.is_finite()) && (0..3).all(|a| sp.lo[a] <= sp.hi[a]))
        {
            bail!("an edit spares a box that is none: {sp:?}");
        }
        Ok(())
    }

    /// Tight AABB containing the primitive itself (without smooth blend padding).
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let h = self.shape.half_extents();
        let lo = [self.center[0] - h[0], self.center[1] - h[1], self.center[2] - h[2]];
        let hi = [self.center[0] + h[0], self.center[1] + h[1], self.center[2] + h[2]];
        (lo, hi)
    }

    /// AABB expanded by the smooth blend width.
    pub fn influence_bounds(&self) -> ([f32; 3], [f32; 3]) {
        let (lo, hi) = self.bounds();
        let b = self.blend;
        ([lo[0] - b, lo[1] - b, lo[2] - b], [hi[0] + b, hi[1] + b, hi[2] + b])
    }

    /// Whether this edit can affect the surface, collar, or ambient-occlusion shading of `key`, as
    /// the viewer whose finest level is `viewer` sees it.
    pub fn affects_chunk(&self, key: chunk::Key, viewer: i32) -> bool {
        let (elo, ehi) = self.influence_bounds();
        crate::math::bounds_affect_chunk(elo, ehi, key, viewer)
    }

    /// Signed distance from `p` to this edit's shape, less the box it spares: exact without one, and
    /// never too long with one (an intersection's).
    pub fn distance(&self, p: [f32; 3]) -> f32 {
        let d = self.shape.distance([p[0] - self.center[0], p[1] - self.center[1], p[2] - self.center[2]]);
        if let Some(plane) = self.cut {
            return max_f32(d, crate::math::dot3(plane.normal, p) - plane.offset);
        }
        match self.spare {
            Some(sp) => max_f32(d, -sp.distance(p)),
            None => d,
        }
    }

    /// Applies this edit to an existing SDF `Answer` at point `p`, deterministically.
    pub fn apply(&self, p: [f32; 3], cur: Answer) -> Answer {
        let d = self.distance(p);
        match self.op {
            Op::Add => {
                let mat = if d < cur.distance { self.material.unwrap_or(cur.material) } else { cur.material };
                let dist = if self.blend > 0.0 { smooth_union(cur.distance, d, self.blend) } else { min_f32(cur.distance, d) };
                Answer { distance: dist, material: mat, water: cur.water }
            }
            Op::Carve => {
                let mat = match self.material {
                    Some(m) if cur.material.is_solid() && -d > cur.distance => m,
                    _ => cur.material,
                };
                let mut dist = if self.blend > 0.0 { smooth_cut(cur.distance, d, self.blend) } else { max_f32(cur.distance, -d) };
                // No such stone was found where it carves: it is one its maker cannot see.
                if cur.material == Material::Stone && self.tool.can_carve(Material::Stone).is_err() {
                    dist = loosened(cur.distance, dist);
                }
                // What is carved is open, not drawn full of the water about it (smooth-cut when
                // blended, matching `distance` so the fillet matches physics).
                let water = if cur.water < 0.5 * crate::DRY {
                    if self.blend > 0.0 { smooth_cut(cur.water, d, self.blend) } else { max_f32(cur.water, -d) }
                } else {
                    cur.water
                };
                Answer { distance: dist, material: mat, water }
            }
        }
    }
}

impl Edit {
    /// `apply` for a carve that takes only some materials: what it takes is where it reaches and
    /// the material allowed is (`field`, baked from what was there before it), so the distance is
    /// the carve's with that region in place of its shape. Both are distances never too long, and
    /// so is their intersection, and the carve of it: no distance too long at the boundary between
    /// what it takes and what it leaves, as taking where the material is allowed point by point
    /// would give.
    ///
    /// The carve's edge is rounded where it goes through what it may take, and what it may not take
    /// is put back whole: rounded along with the region, a stroke over bare stone took a quarter of
    /// its blend from it, again and again (hand test, G1: 1.7 m by eight strokes).
    pub fn apply_masked(&self, p: [f32; 3], cur: Answer, field: &MaskField) -> Answer {
        let (shape, may) = (self.distance(p), field.sample(p));
        let cut = |of: f32| {
            let open = if self.blend > 0.0 { smooth_cut(of, shape, self.blend) } else { max_f32(of, -shape) };
            min_f32(open, max_f32(of, -may))
        };
        let mut dist = cut(cur.distance);
        let only = self.only.unwrap_or_default();
        if cur.material.is_solid() && !only.has(cur.material) {
            if may < -field.cell {
                dist = loosened(cur.distance, dist);
            } else if cur.distance < 0.0 {
                // The field is asked between its points: what may not be taken is not, to the point.
                dist = min_f32(dist, -0.01 * field.cell);
            } else {
                dist = min_f32(dist, cur.distance);
            }
        }
        let water = if cur.water < 0.5 * crate::DRY { cut(cur.water) } else { cur.water };
        Answer { distance: dist, material: cur.material, water }
    }
}

/// How much sooner than the ground about it a loose stone is taken: one sunk by a third of its radius
/// or more is gone before the ground is lowered past it.
const LOOSE: f32 = 3.0;

/// What is left of a stone too small for whoever carves to have seen, at a point where it was `cur` deep
/// (negative) and the ground about it is lowered to `open`: it goes with the soil it lies in. Lowered
/// only as the ground is, a pebble half sunk in a lawn hung in the air where the carve's soft rim had
/// taken the soil from under it (hand test, G9). Where it was is open as far as its own side, so no
/// distance is too long.
fn loosened(cur: f32, open: f32) -> f32 {
    let lowered = open - cur;
    if lowered <= 0.0 { open } else { max_f32(open, min_f32(cur + LOOSE * lowered, -cur)) }
}

/// Where a carve that takes only some materials may take (`Edit::only`): on a grid over its
/// bounds, a distance to the boundary of what is open or of a material allowed, negative within it
/// and never too long (`MaskField::bake`); asked between its points trilinearly. Beyond the grid
/// nothing is taken.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MaskField {
    origin: [f32; 3],
    cell: f32,
    dims: [usize; 3],
    values: Vec<f32>,
}

/// Orders `points` as a k-d tree, in place: the middle one (along the axis of `depth`) between
/// those below it and those above, and each half so in turn.
fn nearest_tree(points: &mut [[f32; 3]], depth: usize) {
    if points.len() <= 1 {
        return;
    }
    let (mid, axis) = (points.len() / 2, depth % 3);
    points.select_nth_unstable_by(mid, |a, b| a[axis].total_cmp(&b[axis]));
    let (below, rest) = points.split_at_mut(mid);
    nearest_tree(below, depth + 1);
    nearest_tree(&mut rest[1..], depth + 1);
}

/// The least squared distance from `p` to a point of the tree (`nearest_tree`), into `best` if
/// less: a half whose dividing plane is no nearer than the best found is passed over.
fn nearest_in(points: &[[f32; 3]], depth: usize, p: [f32; 3], best: &mut f32) {
    if points.is_empty() {
        return;
    }
    let (mid, axis) = (points.len() / 2, depth % 3);
    let c = points[mid];
    let d2 = (0..3).map(|a| (c[a] - p[a]) * (c[a] - p[a])).sum::<f32>();
    *best = min_f32(*best, d2);
    let off = p[axis] - c[axis];
    let (near, far) = if off < 0.0 { (&points[..mid], &points[mid + 1..]) } else { (&points[mid + 1..], &points[..mid]) };
    nearest_in(near, depth + 1, p, best);
    if off * off < *best {
        nearest_in(far, depth + 1, p, best);
    }
}

/// Points along each side of a `MaskField`'s grid, at most.
const MASK_POINTS: usize = 33;
/// Halvings of a grid edge to find where the material changes along it.
const MASK_STEPS: usize = 8;

/// A lump of stone on a `MaskField`'s grid: its points, and one of them from the grid's origin.
struct Lump {
    points: Vec<usize>,
    mid: [f32; 3],
}

/// The lumps of stone among the points not `inside`, wholly within the grid and no more than `most`
/// cells wide any way.
fn small_lumps(inside: &[bool], answers: &[Answer], dims: [usize; 3], most: usize) -> Vec<Lump> {
    let mut seen = vec![false; inside.len()];
    let mut out = Vec::new();
    let of = |k: usize| [k / (dims[1] * dims[2]), k / dims[2] % dims[1], k % dims[2]];
    for start in 0..inside.len() {
        if seen[start] || inside[start] {
            continue;
        }
        seen[start] = true;
        let (mut points, mut lo, mut hi, mut whole) = (vec![start], of(start), of(start), true);
        let mut next = 0;
        while let Some(&k) = points.get(next) {
            next += 1;
            let at = of(k);
            whole &= answers[k].material == Material::Stone && (0..3).all(|a| at[a] > 0 && at[a] + 1 < dims[a]);
            (lo, hi) = ([0, 1, 2].map(|a| lo[a].min(at[a])), [0, 1, 2].map(|a| hi[a].max(at[a])));
            for n in 0..27usize {
                let to = [n % 3, n / 3 % 3, n / 9].iter().zip(at).map(|(d, c)| (c + d).wrapping_sub(1)).collect::<Vec<_>>();
                if (0..3).all(|a| to[a] < dims[a]) {
                    let j = (to[0] * dims[1] + to[1]) * dims[2] + to[2];
                    if !seen[j] && !inside[j] {
                        seen[j] = true;
                        points.push(j);
                    }
                }
            }
        }
        if whole && (0..3).all(|a| hi[a] - lo[a] < most) {
            out.push(Lump { mid: of(points[points.len() / 2]).map(|c| c as f32), points });
        }
    }
    out
}

impl MaskField {
    /// The field of `edit` (its `only`), from `region` as it was before it (asked at the edit's
    /// stamp size): open space or an allowed material is where it may take, anything else where it
    /// may not. Where the material changes along each grid edge is found by halving; each point
    /// takes the distance to the nearest such crossing within the edit's reach (or that reach), less
    /// a quarter of a cell, never across to the other side: on the side it may not take, no less
    /// than a hundredth of a cell, so nothing there is taken.
    pub fn bake(region: &mut dyn Region, edit: &Edit) -> Result<MaskField> {
        let mask = edit.only.unwrap_or_default();
        let (lo, hi) = edit.influence_bounds();
        let extent = (0..3).map(|a| hi[a] - lo[a]).fold(0.0f32, max_f32);
        let cell = max_f32(extent / (MASK_POINTS - 3) as f32, 1e-5);
        let origin = lo.map(|c| c - cell);
        let dims = [0, 1, 2].map(|a| (((hi[a] - lo[a]) / cell).ceil() as usize + 3).min(MASK_POINTS));
        let at = |i: [usize; 3]| [0, 1, 2].map(|a| origin[a] + i[a] as f32 * cell);
        let index = |i: [usize; 3]| (i[0] * dims[1] + i[1]) * dims[2] + i[2];
        let mut points = Vec::with_capacity(dims[0] * dims[1] * dims[2]);
        for x in 0..dims[0] {
            for y in 0..dims[1] {
                for z in 0..dims[2] {
                    points.push(at([x, y, z]));
                }
            }
        }
        let size = edit.stamp_size;
        let may = |a: &Answer| a.distance >= 0.0 || !a.material.is_solid() || mask.has(a.material);
        let mut out = Vec::new();
        region.sample(&points, size, &mut out)?;
        let mut inside: Vec<bool> = out.iter().map(may).collect();
        // Stones much smaller than the brush go with the soil they lie in.
        let stones = small_lumps(&inside, &out, dims, (0.25 * edit.shape.radius() / cell) as usize);
        if !stones.is_empty() {
            // Not what is thin but long (a wall, a slab), which the grid meets here and there.
            let far = 0.25 * edit.shape.radius();
            let ways: Vec<[f32; 3]> = (0..27usize).filter(|&w| w != 13).map(|w| {
                let v = [w % 3, w / 3 % 3, w / 9].map(|c| c as f32 - 1.0);
                let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                v.map(|c| c / n)
            }).collect();
            const ALONG: usize = 4;
            let along: Vec<[f32; 3]> = stones.iter().flat_map(|s| ways.iter().flat_map(move |w| (1..=ALONG).map(move |k| [0, 1, 2].map(|a| s.mid[a] * cell + w[a] * far * k as f32 / ALONG as f32)))).map(|p| [0, 1, 2].map(|a| origin[a] + p[a])).collect();
            let mut met = Vec::new();
            region.sample(&along, size, &mut met)?;
            for (s, met) in stones.iter().zip(met.chunks(ways.len() * ALONG)) {
                if met.chunks(ALONG).all(|ray| ray.iter().filter(|a| !may(a)).count() + 1 < ALONG) {
                    s.points.iter().for_each(|&i| inside[i] = true);
                }
            }
        }
        // Where the material changes along each grid edge, by halving: every edge halved at once,
        // a batch a step. Asked a point at a time, a tiny's stroke across a boundary (some 3,000
        // edges, 8 steps each) stopped the world for 5 to 9 s (played by hand, 2026-11-29); the
        // points asked are the same, so the field is.
        let mut edges: Vec<([f32; 3], [f32; 3], bool)> = Vec::new();
        for x in 0..dims[0] {
            for y in 0..dims[1] {
                for z in 0..dims[2] {
                    let i = [x, y, z];
                    for axis in 0..3 {
                        let mut j = i;
                        j[axis] += 1;
                        if j[axis] >= dims[axis] || inside[index(i)] == inside[index(j)] {
                            continue;
                        }
                        edges.push((at(i), at(j), inside[index(i)]));
                    }
                }
            }
        }
        let mut mids = Vec::with_capacity(edges.len());
        for _ in 0..MASK_STEPS {
            mids.clear();
            mids.extend(edges.iter().map(|(a, b, _)| [0, 1, 2].map(|k| 0.5 * (a[k] + b[k]))));
            region.sample(&mids, size, &mut out)?;
            for ((a, b, a_in), (mid, answer)) in edges.iter_mut().zip(mids.iter().zip(&out)) {
                if may(answer) == *a_in { *a = *mid } else { *b = *mid }
            }
        }
        let crossings: Vec<[f32; 3]> = edges.iter().map(|(a, b, _)| [0, 1, 2].map(|k| 0.5 * (a[k] + b[k]))).collect();
        // The distance to the nearest crossing (or the edit's reach, if none is nearer), found in a
        // tree of them. Found in rings of cells about each point, a point far from every crossing
        // asked all 16 rings, some 36,000 cells, each of 36,000 points: a tiny's stroke in rock, 5
        // to 9 s. The same squared distances, the least of them: the same field to the bit.
        let reach = edit.shape.radius() + edit.blend;
        let mut tree = crossings;
        nearest_tree(&mut tree, 0);
        let margin = 0.25 * cell;
        let mut values = vec![0.0f32; points.len()];
        for (k, &p) in points.iter().enumerate() {
            let mut best = reach * reach;
            nearest_in(&tree, 0, p, &mut best);
            let d = best.sqrt();
            values[k] = if inside[k] { -max_f32(d - margin, 0.0) } else { max_f32(d - margin, 0.01 * cell) };
        }
        Ok(MaskField { origin, cell, dims, values })
    }

    /// The field at `p`: trilinear within the grid, not to be taken beyond it.
    pub fn sample(&self, p: [f32; 3]) -> f32 {
        let g = [0, 1, 2].map(|a| (p[a] - self.origin[a]) / self.cell);
        if (0..3).any(|a| !(g[a] >= 0.0 && g[a] <= (self.dims[a] - 1) as f32)) {
            return f32::INFINITY;
        }
        let i = [0, 1, 2].map(|a| (g[a].floor() as usize).min(self.dims[a] - 2));
        let f = [0, 1, 2].map(|a| g[a] - i[a] as f32);
        let mut v = 0.0;
        for corner in 0..8 {
            let o = [corner & 1, (corner >> 1) & 1, (corner >> 2) & 1];
            let w: f32 = (0..3).map(|a| if o[a] == 1 { f[a] } else { 1.0 - f[a] }).product();
            v += w * self.values[((i[0] + o[0]) * self.dims[1] + i[1] + o[1]) * self.dims[2] + i[2] + o[2]];
        }
        v
    }
}

thread_local! {
    static EDITS_ASKED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many times, on this thread, an edit was asked of a point (`EditLog::apply_batch_range`):
/// the work asking the edits costs, counted, for budgets (`engine/tests/budgets.rs`).
pub fn edits_asked() -> u64 {
    EDITS_ASKED.with(|c| c.get())
}

/// Points a batch is asked in at once, at most (`EditLog::apply_batch_range`).
const CLUSTER: usize = 64;
/// The grid edits are kept on (`Spatial`): a level's cell is this many metres times two to the level.
const SPATIAL_BASE: f32 = 1.0;

/// Edits by where they are: each kept in the cells it covers on the grid of its own size (a cell at
/// least as wide as it, so at most two a side), so what reaches a place is found in the few cells
/// about it, however many edits there are and in whatever order they were made.
/// Level → cell → the edits in it, in order.
type Grids = BTreeMap<i32, HashMap<[i32; 3], Vec<u32>>>;

#[derive(Clone, Debug, Default)]
struct Spatial {
    /// For adds (0) and carves (1).
    levels: [Grids; 2],
    /// Each edit's bounds (its shape's, without its blend), and how far it can move a distance
    /// (its half-diagonal, and its blend).
    bounds: Vec<([f32; 3], [f32; 3])>,
    reach: Vec<f32>,
    max_blend: f32,
}

impl Spatial {
    fn level_of(lo: [f32; 3], hi: [f32; 3]) -> i32 {
        let extent = (0..3).map(|a| hi[a] - lo[a]).fold(0.0f32, f32::most);
        let mut level = -20;
        while SPATIAL_BASE * 2f32.powi(level) < extent && level < 30 {
            level += 1;
        }
        level
    }

    fn cells(level: i32, lo: [f32; 3], hi: [f32; 3]) -> impl Iterator<Item = [i32; 3]> {
        let c = SPATIAL_BASE * 2f32.powi(level);
        let a = lo.map(|v| (v / c).floor() as i32);
        let b = hi.map(|v| (v / c).floor() as i32);
        (a[0]..=b[0]).flat_map(move |x| (a[1]..=b[1]).flat_map(move |y| (a[2]..=b[2]).map(move |z| [x, y, z])))
    }

    fn push(&mut self, edit: &Edit) {
        let i = self.bounds.len() as u32;
        let (lo, hi) = edit.bounds();
        let level = Self::level_of(lo, hi);
        let grid = self.levels[Self::kind(edit)].entry(level).or_default();
        for cell in Self::cells(level, lo, hi) {
            grid.entry(cell).or_default().push(i);
        }
        let h = edit.shape.half_extents();
        self.bounds.push((lo, hi));
        self.reach.push((h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt() + edit.blend);
        self.max_blend = max_f32(self.max_blend, edit.blend);
    }

    fn pop(&mut self, edit: &Edit) {
        let Some((lo, hi)) = self.bounds.pop() else { return };
        self.reach.pop();
        let level = Self::level_of(lo, hi);
        let levels = &mut self.levels[Self::kind(edit)];
        if let Some(grid) = levels.get_mut(&level) {
            for cell in Self::cells(level, lo, hi) {
                if let Some(v) = grid.get_mut(&cell) {
                    v.pop();
                    if v.is_empty() {
                        grid.remove(&cell);
                    }
                }
            }
            if grid.is_empty() {
                levels.remove(&level);
            }
        }
    }

    fn kind(edit: &Edit) -> usize {
        if edit.op == Op::Add { 0 } else { 1 }
    }

    /// The edits of `range` of the kind `kind` (adds 0, carves 1) whose bounds come within
    /// `lo..hi`, in order, into `out`.
    fn within(&self, kind: usize, lo: [f32; 3], hi: [f32; 3], range: std::ops::Range<usize>, out: &mut Vec<u32>) {
        out.clear();
        for (&level, grid) in &self.levels[kind] {
            let c = SPATIAL_BASE * 2f32.powi(level);
            // Saturating: a box about answers far off (an empty region's `1e9`) spans more cells than an
            // `i64` counts, and is scanned as one that spans more than the grid holds.
            let span = (0..3).fold(1i64, |n, a| n.saturating_mul(((hi[a] / c).floor() as i64).saturating_sub((lo[a] / c).floor() as i64).saturating_add(1).max(0)));
            if span > grid.len() as i64 {
                for (cell, v) in grid {
                    let (clo, chi) = (cell.map(|x| x as f32 * c), cell.map(|x| (x + 1) as f32 * c));
                    if (0..3).all(|a| chi[a] >= lo[a] && clo[a] <= hi[a]) {
                        out.extend(v.iter().filter(|&&i| range.contains(&(i as usize))));
                    }
                }
            } else {
                for cell in Self::cells(level, lo, hi) {
                    if let Some(v) = grid.get(&cell) {
                        out.extend(v.iter().filter(|&&i| range.contains(&(i as usize))));
                    }
                }
            }
        }
        out.sort_unstable();
        out.dedup();
        out.retain(|&i| {
            let (elo, ehi) = self.bounds[i as usize];
            (0..3).all(|a| ehi[a] >= lo[a] && elo[a] <= hi[a])
        });
    }
}

/// Edits kept exact at the end of a log however long, at least (`EditLog::bake_target`).
pub const BAKE_KEEP: usize = 64;
/// Edits baked at once (and a log's edits before any is): a bake moves on in steps of this many.
pub const BAKE_STEP: usize = 128;
/// Cells a side of a bake brick.
const BAKE_CELLS: usize = 8;
/// A bake brick's cell is a twentieth of the height of who made its edits (as the terrain's voxel
/// is for them, `chunk::VOXELS_A_HEIGHT`), a power of two…
const BAKE_CELLS_A_HEIGHT: f32 = 20.0;
/// …and no finer than this share of the edit's own radius: a tiny's stroke is three quarters of
/// their height, and in cells of a twentieth each needed 470 bricks; 128 of them baked at once
/// stopped the world for 15 s (played by hand, 2026-11-29). A person's strokes are a fifth of
/// their height or less, and keep their cells.
const BAKE_CELLS_A_RADIUS: f32 = 4.0;

/// A brick of a bake: `BAKE_CELLS + 1` points a side, `cell` apart from `origin`, where the area
/// asked at `size` was (`base`) and what the baked edits made of it (`made`, its materials).
#[derive(Debug)]
pub struct BakeBrick {
    pub origin: [f32; 3],
    pub cell: f32,
    pub size: f32,
    base: Vec<f32>,
    made: Vec<f32>,
    materials: Vec<Material>,
    /// The greatest distance (either sign) the area has at any of its points.
    pub base_reach: f32,
}

impl BakeBrick {
    fn index(i: [usize; 3]) -> usize {
        (i[0] * (BAKE_CELLS + 1) + i[1]) * (BAKE_CELLS + 1) + i[2]
    }

    fn points(origin: [f32; 3], cell: f32) -> Vec<[f32; 3]> {
        let n = BAKE_CELLS + 1;
        let mut out = Vec::with_capacity(n * n * n);
        for x in 0..n {
            for y in 0..n {
                for z in 0..n {
                    out.push([origin[0] + x as f32 * cell, origin[1] + y as f32 * cell, origin[2] + z as f32 * cell]);
                }
            }
        }
        out
    }

    /// Its bounds.
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        let side = BAKE_CELLS as f32 * self.cell;
        (self.origin, self.origin.map(|o| o + side))
    }

    /// `a` (the area at `p`, as asked) as the baked edits make it: the change they made where the
    /// area was asked at `size`, interpolated, added; and, where they changed it, their material.
    fn give(&self, p: [f32; 3], a: Answer) -> Answer {
        let u = [0, 1, 2].map(|k| ((p[k] - self.origin[k]) / self.cell).clamp(0.0, BAKE_CELLS as f32));
        let i = u.map(|v| (v.floor() as usize).min(BAKE_CELLS - 1));
        let t = [0, 1, 2].map(|k| u[k] - i[k] as f32);
        let mut change = 0.0f32;
        for c in 0..8usize {
            let o = [c & 1, (c >> 1) & 1, (c >> 2) & 1];
            let w = (0..3).map(|k| if o[k] == 1 { t[k] } else { 1.0 - t[k] }).product::<f32>();
            let j = Self::index([i[0] + o[0], i[1] + o[1], i[2] + o[2]]);
            change += w * (self.made[j] - self.base[j]);
        }
        let near = Self::index([0, 1, 2].map(|k| (u[k] + 0.5).floor() as usize).map(|v| v.min(BAKE_CELLS)));
        let changed = self.made[near].to_bits() != self.base[near].to_bits();
        let mut distance = a.distance + change;
        // A stone where whoever carved saw none goes with the soil it lies in, as it did unbaked.
        if a.material == Material::Stone && self.materials[near] != Material::Stone && change <= 0.5 * self.cell {
            distance = loosened(a.distance, distance);
        }
        // Where they carved, what they opened is not drawn full of the water about it.
        let water = if change > 0.0 { max_f32(a.water, distance) } else { a.water };
        Answer { distance, material: if changed { self.materials[near] } else { a.material }, water }
    }
}

/// The edits before `upto` baked (`EditLog::rebaked`): sparse bricks over where they reach, each of
/// the size of who made the edits there. A sample in a brick (and not near an element placed among
/// them, `Composed`) takes the area as asked plus the change the bake made there, then the edits
/// after `upto`; one in a brick near such an element, every edit, as ever; one in no brick, a
/// bound for the baked edits (`Bake::gap`), then the edits after `upto`.
#[derive(Debug)]
pub struct Bake {
    pub upto: usize,
    /// Level (its cell, two to the level) → brick → it.
    levels: BTreeMap<i32, HashMap<[i32; 3], Arc<BakeBrick>>>,
    /// The farthest any baked edit can move a distance.
    pub reach: f32,
    /// Level → brick → the bounds of where its baked edits reach in it (their influence, clipped
    /// to it).
    covers: BTreeMap<i32, HashMap<[i32; 3], Bounds>>,
    /// The covers (each adding nothing) and the bricks (each adding its cell), for how near the
    /// nearest is.
    cover_tree: BrickTree,
    brick_tree: BrickTree,
}

/// How far from the surface, as a share of the size asked at, a point's distance is always asked
/// exactly, and the bound for baked edits (`Bake::gap`) never brings one: what is drawn and shaded
/// asks no farther (`chunk::SHADE_REACH`, and a voxel, a twentieth), so it is drawn as every edit
/// asked exactly would draw it.
pub const EXACT_WITHIN_A_SIZE: f32 = 0.5;
const _: () = assert!(chunk::SHADE_REACH < EXACT_WITHIN_A_SIZE && 1.0 / chunk::VOXELS_A_HEIGHT < EXACT_WITHIN_A_SIZE);

/// Boxes a leaf of a `BrickTree` holds, at most.
const TREE_LEAF: usize = 4;

/// A box's least and greatest corners.
type Bounds = ([f32; 3], [f32; 3]);

/// A box, by level and brick, and a length it adds (`BrickTree`).
type KeyedBox = (i32, [i32; 3], ([f32; 3], [f32; 3], f32));

/// A node of a `BrickTree`: the bounds of the boxes under it and the least they add; a leaf holds
/// `boxes[first..first + count]`, any other node its two children at `first` and `count`.
#[derive(Clone, Copy, Debug)]
struct TreeNode {
    lo: [f32; 3],
    hi: [f32; 3],
    add: f32,
    leaf: bool,
    first: u32,
    count: u32,
}

/// Boxes, each with a length it adds, in a tree (split at the middle along the longest side), so
/// the least of how far a point is from one and what it adds costs a few boxes asked, not every
/// one: as many as there are bricks about a point, however many edits were baked into them.
#[derive(Clone, Debug, Default)]
struct BrickTree {
    boxes: Vec<([f32; 3], [f32; 3], f32)>,
    nodes: Vec<TreeNode>,
}

impl BrickTree {
    /// Of boxes keyed by level and brick: sorted by those, so the tree is the same however the
    /// maps they came from were filled.
    fn of(mut keyed: Vec<KeyedBox>) -> BrickTree {
        keyed.sort_unstable_by_key(|a| (a.0, a.1));
        let mut tree = BrickTree { boxes: keyed.into_iter().map(|(_, _, b)| b).collect(), nodes: Vec::new() };
        if !tree.boxes.is_empty() {
            let n = tree.boxes.len();
            tree.build(0, n);
        }
        tree
    }

    /// Builds the node over `boxes[start..end]`, returning its index.
    fn build(&mut self, start: usize, end: usize) -> u32 {
        let (mut lo, mut hi, mut add) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3], f32::INFINITY);
        for &(blo, bhi, a) in &self.boxes[start..end] {
            for k in 0..3 {
                lo[k] = min_f32(lo[k], blo[k]);
                hi[k] = max_f32(hi[k], bhi[k]);
            }
            add = min_f32(add, a);
        }
        let at = self.nodes.len();
        self.nodes.push(TreeNode { lo, hi, add, leaf: true, first: start as u32, count: (end - start) as u32 });
        if end - start <= TREE_LEAF {
            return at as u32;
        }
        let axis = (0..3).fold(0, |m, a| if hi[a] - lo[a] > hi[m] - lo[m] { a } else { m });
        self.boxes[start..end].sort_by(|x, y| (x.0[axis] + x.1[axis]).total_cmp(&(y.0[axis] + y.1[axis])));
        let mid = start + (end - start) / 2;
        let left = self.build(start, mid);
        let right = self.build(mid, end);
        self.nodes[at] = TreeNode { lo, hi, add, leaf: false, first: left, count: right };
        at as u32
    }

    /// The least, over the boxes, of how far `p` is from one and what it adds; `within` if none is
    /// less.
    fn gap(&self, p: [f32; 3], within: f32) -> f32 {
        let mut best = within;
        if self.nodes.is_empty() {
            return best;
        }
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let n = self.nodes[i as usize];
            if point_to_aabb_distance(p, n.lo, n.hi) + n.add >= best {
                continue;
            }
            if n.leaf {
                for &(lo, hi, add) in &self.boxes[n.first as usize..(n.first + n.count) as usize] {
                    best = min_f32(best, point_to_aabb_distance(p, lo, hi) + add);
                }
            } else {
                let (a, b) = (self.nodes[n.first as usize], self.nodes[n.count as usize]);
                // The nearer asked first (pushed last), so the farther is more often passed over.
                if point_to_aabb_distance(p, a.lo, a.hi) + a.add <= point_to_aabb_distance(p, b.lo, b.hi) + b.add {
                    stack.extend([n.count, n.first]);
                } else {
                    stack.extend([n.first, n.count]);
                }
            }
        }
        best
    }
}

impl Bake {
    fn level_of(edit: &Edit) -> i32 {
        let cell = max_f32(edit.stamp_size / BAKE_CELLS_A_HEIGHT, edit.shape.radius() / BAKE_CELLS_A_RADIUS);
        let mut level = -30;
        while 2f32.powi(level + 1) <= cell && level < 20 {
            level += 1;
        }
        level
    }

    /// The finest brick `p` is in.
    pub fn brick_at(&self, p: [f32; 3]) -> Option<&Arc<BakeBrick>> {
        for (&level, grid) in &self.levels {
            let side = BAKE_CELLS as f32 * 2f32.powi(level);
            if let Some(b) = grid.get(&p.map(|v| (v / side).floor() as i32)) {
                return Some(b);
            }
        }
        None
    }

    /// How near the baked edits can bring a point `p` in no brick to a surface, if nearer than
    /// `within`: the least of how far it is from where they reach in a brick (its cover), or the
    /// least of how far it is from a brick and its cell, whichever is farther.
    ///
    /// The baked edits are all within the covers of the bricks of their level, blend and all, and
    /// a cell in from those bricks' outer faces (`keys_for`). Outside its shape an edit never takes a point across the
    /// surface, and never brings it nearer than the shape and its blend are, smooth or not (a
    /// masked carve takes less than its shape): so after the baked edits, in any order and with
    /// elements between them, a point in no brick is on the side it was, and at least as far from
    /// the surface as the nearer of where it was and this. Its distance, cut to this, is never too
    /// long. Points deep under a dug place, or high over it, so ask no baked edit, however many
    /// reach them (`WORLD_PLAN.md`, phase J step 3); within a cell of the surface nothing changes.
    pub fn gap(&self, p: [f32; 3], within: f32) -> f32 {
        let covers = self.cover_tree.gap(p, within);
        if covers >= within {
            return within;
        }
        max_f32(covers, self.brick_tree.gap(p, within))
    }

    /// Every brick.
    pub fn bricks(&self) -> impl Iterator<Item = &Arc<BakeBrick>> {
        self.levels.values().flat_map(|g| g.values())
    }

    /// The bricks `edit` needs, at its level: those its reach (and a cell) overlaps.
    fn keys_for(edit: &Edit) -> (i32, Vec<[i32; 3]>) {
        let level = Self::level_of(edit);
        let cell = 2f32.powi(level);
        let side = BAKE_CELLS as f32 * cell;
        let (lo, hi) = edit.influence_bounds();
        let a = lo.map(|v| ((v - cell) / side).floor() as i32);
        let b = hi.map(|v| ((v + cell) / side).floor() as i32);
        let mut out = Vec::new();
        for x in a[0]..=b[0] {
            for y in a[1]..=b[1] {
                for z in a[2]..=b[2] {
                    out.push([x, y, z]);
                }
            }
        }
        (level, out)
    }
}

/// Ordered log of SDF edits, kept by where they are (`Spatial`) for fast exact batch evaluation,
/// and revision tracking; past `BAKE_STEP + BAKE_KEEP` edits, all but the last few baked (`Bake`).
#[derive(Clone, Debug, Default)]
pub struct EditLog {
    edits: Vec<Edit>,
    spatial: Spatial,
    revision: u64,
    bake: Option<Arc<Bake>>,
    /// The field of each carve that takes only some materials, by its place in `edits`.
    masks: HashMap<usize, Arc<MaskField>>,
}

impl EditLog {
    pub fn new() -> EditLog {
        EditLog::default()
    }

    pub fn from_edits(edits: Vec<Edit>) -> Result<EditLog> {
        EditLog::from_edits_with_revision(edits, 0)
    }

    pub fn from_edits_with_revision(edits: Vec<Edit>, revision: u64) -> Result<EditLog> {
        EditLog::from_edits_baking(edits, revision, &mut |_, e| bail!("a carve that takes only {} needs what was there before it", e.only.unwrap_or_default().names()))
    }

    /// `from_edits_with_revision`, each carve that takes only some materials given the field
    /// `bake` makes of it from the log of the edits before it.
    pub fn from_edits_baking(edits: Vec<Edit>, revision: u64, bake: &mut dyn FnMut(&EditLog, &Edit) -> Result<MaskField>) -> Result<EditLog> {
        for e in &edits {
            e.validate()?;
        }
        let mut log = EditLog { edits: Vec::new(), spatial: Spatial::default(), revision, bake: None, masks: HashMap::new() };
        for e in edits {
            if e.only.is_some() {
                let field = bake(&log, &e)?;
                log.masks.insert(log.edits.len(), Arc::new(field));
            }
            log.spatial.push(&e);
            log.edits.push(e);
        }
        Ok(log)
    }

    /// The field of the carve at `index`, if it takes only some materials.
    pub fn mask(&self, index: usize) -> Option<&Arc<MaskField>> {
        self.masks.get(&index)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn edits(&self) -> &[Edit] {
        &self.edits
    }

    pub fn len(&self) -> usize {
        self.edits.len()
    }

    pub fn is_empty(&self) -> bool {
        self.edits.is_empty()
    }

    /// Validates and appends an edit, rebuilding the spatial index and bumping `revision`.
    pub fn push(&mut self, edit: Edit) -> Result<u64> {
        if edit.only.is_some() {
            bail!("a carve that takes only some materials is pushed with its field (`push_masked`)");
        }
        edit.validate()?;
        self.spatial.push(&edit);
        self.edits.push(edit);
        self.revision += 1;
        Ok(self.revision)
    }

    /// Appends a carve that takes only some materials, with its field (`MaskField::bake`).
    pub fn push_masked(&mut self, edit: Edit, field: Arc<MaskField>) -> Result<u64> {
        edit.validate()?;
        self.masks.insert(self.edits.len(), field);
        self.spatial.push(&edit);
        self.edits.push(edit);
        self.revision += 1;
        Ok(self.revision)
    }

    /// Removes and returns the most recent edit (undo), bumping `revision` if non-empty.
    pub fn pop(&mut self) -> Option<Edit> {
        let removed = self.edits.pop()?;
        self.masks.remove(&self.edits.len());
        self.spatial.pop(&removed);
        self.revision += 1;
        // Baked past where it now ends, the bake is of edits it no longer has.
        if self.bake.as_ref().is_some_and(|b| b.upto > self.edits.len()) {
            self.bake = None;
        }
        Some(removed)
    }

    /// Removes and returns the edit at `index` (one player's undo in a shared world, `WORLD_PLAN.md`
    /// R1: their stroke need not be the last), bumping `revision`. Those after it move one place
    /// down (their fields with them); baked past it, the bake is of edits it no longer has.
    pub fn remove(&mut self, index: usize) -> Option<Edit> {
        if index + 1 == self.edits.len() {
            return self.pop();
        }
        if index >= self.edits.len() {
            return None;
        }
        let removed = self.edits.remove(index);
        let masks = std::mem::take(&mut self.masks);
        self.masks = masks.into_iter().filter(|(i, _)| *i != index).map(|(i, m)| (if i > index { i - 1 } else { i }, m)).collect();
        self.spatial = Spatial::default();
        for e in &self.edits {
            self.spatial.push(e);
        }
        self.revision += 1;
        if self.bake.as_ref().is_some_and(|b| b.upto > index) {
            self.bake = None;
        }
        Some(removed)
    }

    /// Puts an edit back in at `index` (one `remove` took out from among the others), with its field if
    /// it takes only some materials, bumping `revision`. Those from there on move one place up.
    pub fn insert(&mut self, index: usize, edit: Edit, field: Option<Arc<MaskField>>) -> Result<u64> {
        if index > self.edits.len() || edit.only.is_some() != field.is_some() {
            bail!("an edit goes back in where it was, with its field if it has one");
        }
        edit.validate()?;
        self.edits.insert(index, edit);
        let masks = std::mem::take(&mut self.masks);
        self.masks = masks.into_iter().map(|(i, m)| (if i >= index { i + 1 } else { i }, m)).chain(field.map(|f| (index, f))).collect();
        self.spatial = Spatial::default();
        for e in &self.edits {
            self.spatial.push(e);
        }
        self.revision += 1;
        if self.bake.as_ref().is_some_and(|b| b.upto > index) {
            self.bake = None;
        }
        Ok(self.revision)
    }

    /// Clears all edits, bumping `revision` if non-empty.
    pub fn clear(&mut self) {
        if !self.edits.is_empty() {
            self.edits.clear();
            self.masks.clear();
            self.spatial = Spatial::default();
            self.bake = None;
            self.revision += 1;
        }
    }

    /// Whether any edit in this log can affect chunk `key`, as `viewer` sees it (`Edit::affects_chunk`).
    pub fn affects_chunk(&self, key: chunk::Key, viewer: i32) -> bool {
        self.edits.iter().any(|e| e.affects_chunk(key, viewer))
    }

    /// Whether the bounds of any edit come within the box from `lo` to `hi`.
    pub fn any_within(&self, lo: [f32; 3], hi: [f32; 3]) -> bool {
        let mut found = Vec::new();
        (0..2).any(|kind| {
            self.spatial.within(kind, lo, hi, 0..self.edits.len(), &mut found);
            !found.is_empty()
        })
    }

    /// Applies all edits in chronological order to `(points, out)` (`apply_batch_range`).
    pub fn apply_batch(&self, points: &[[f32; 3]], out: &mut [Answer]) {
        self.apply_batch_range(0, self.edits.len(), points, out);
    }

    /// Applies edits in the chronological slice `[range_start..range_end)` to `(points, out)`:
    /// each point is given, in order, every edit of the slice that can change it (bit-exact with
    /// `apply_batch_reference`, which gives each point every edit).
    ///
    /// The points are asked in clusters of up to `CLUSTER` nearby ones. A cluster's edits are those
    /// whose bounds come within its points' greatest distance (and its blend) of it, found in the
    /// few cells about it (`Spatial`): an edit further away changes none of them. Asking a whole
    /// batch at once against edits kept in the order they were made reached every edit in a
    /// much-dug place for every point (played by hand 2026-11-28: 2,000 strokes in one place made
    /// asking twenty times dearer, and walking there thirty).
    pub fn apply_batch_range(&self, range_start: usize, range_end: usize, points: &[[f32; 3]], out: &mut [Answer]) {
        let range_end = range_end.min(self.edits.len());
        if range_start >= range_end || points.is_empty() {
            return;
        }
        debug_assert_eq!(points.len(), out.len());
        let mut found = Vec::new();
        if points.len() <= CLUSTER {
            self.apply_cluster(range_start..range_end, points, out, &mut found);
            return;
        }
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in points {
            for a in 0..3 {
                lo[a] = min_f32(lo[a], p[a]);
                hi[a] = max_f32(hi[a], p[a]);
            }
        }
        let scale = [0, 1, 2].map(|a| if hi[a] > lo[a] { 1023.0 / (hi[a] - lo[a]) } else { 0.0 });
        let spread = |v: u32| -> u64 {
            let mut x = v as u64 & 0x3ff;
            x = (x | (x << 16)) & 0x0300_00ff;
            x = (x | (x << 8)) & 0x0300_f00f;
            x = (x | (x << 4)) & 0x030c_30c3;
            (x | (x << 2)) & 0x0924_9249
        };
        let mut order: Vec<(u64, usize)> = points
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let q = [0, 1, 2].map(|a| ((p[a] - lo[a]) * scale[a]).clamp(0.0, 1023.0) as u32);
                (spread(q[0]) | (spread(q[1]) << 1) | (spread(q[2]) << 2), i)
            })
            .collect();
        order.sort_unstable();
        let mut pts = Vec::with_capacity(CLUSTER);
        let mut ans = Vec::with_capacity(CLUSTER);
        for group in order.chunks(CLUSTER) {
            pts.clear();
            ans.clear();
            for &(_, i) in group {
                pts.push(points[i]);
                ans.push(out[i]);
            }
            self.apply_cluster(range_start..range_end, &pts, &mut ans, &mut found);
            for (k, &(_, i)) in group.iter().enumerate() {
                out[i] = ans[k];
            }
        }
    }

    /// One cluster of `apply_batch_range`.
    fn apply_cluster(&self, range: std::ops::Range<usize>, points: &[[f32; 3]], out: &mut [Answer], found: &mut Vec<u32>) {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for p in points {
            for a in 0..3 {
                lo[a] = min_f32(lo[a], p[a]);
                hi[a] = max_f32(hi[a], p[a]);
            }
        }
        // An edit changes a point only if its bounds are within the point's distance as it then is
        // (and the edit's blend) of it. Asked of the edits within `r` of the cluster, and no point's
        // distance growing past `r` less the greatest blend while they are applied, no edit further
        // changed any of them: the answers are exact. A distance grows only to the reach of an edit
        // that changes it, so `r` starts there; if a point's grows further still (blends add a
        // little), it is asked again, further.
        let start = out.iter().fold(0.0f32, |m, a| max_f32(m, abs_f32(a.distance)));
        let blend = self.spatial.max_blend;
        if !start.is_finite() {
            for i in range {
                let (elo, ehi) = self.spatial.bounds[i];
                Self::apply_one(&self.edits[i], self.masks.get(&i).map(|m| &**m), elo, ehi, points, out);
            }
            return;
        }
        let given: Vec<Answer> = out.to_vec();
        // How far into the air (`above`) and into the solid (`below`) the points are: adds are asked
        // out to the one, carves to the other (each widened by the greatest blend). An add can take
        // a point into the solid as deep as its reach, a carve into the air, so each is widened by
        // the other's reach until neither grows; then, applied, a point's distance growing past
        // what was asked (blends add a little) has them asked again, further.
        let side = |out: &[Answer]| out.iter().fold((f32::NEG_INFINITY, f32::NEG_INFINITY), |(a, b), x| (max_f32(a, x.distance), max_f32(b, -x.distance)));
        let (above0, below0) = side(out);
        let (mut ra, mut rc) = (max_f32(above0, 0.0) + blend, max_f32(below0, 0.0) + blend);
        let (mut adds, mut carves) = (Vec::new(), Vec::new());
        loop {
            loop {
                self.spatial.within(0, lo.map(|v| v - ra), hi.map(|v| v + ra), range.clone(), &mut adds);
                self.spatial.within(1, lo.map(|v| v - rc), hi.map(|v| v + rc), range.clone(), &mut carves);
                let reach = |v: &[u32]| v.iter().fold(0.0f32, |m, &i| max_f32(m, self.spatial.reach[i as usize]));
                let next_c = max_f32(rc, max_f32(below0, reach(&adds)) + blend);
                let next_a = max_f32(ra, max_f32(above0, reach(&carves)) + blend);
                if next_a <= ra && next_c <= rc {
                    break;
                }
                (ra, rc) = (next_a, next_c);
            }
            found.clear();
            let (mut x, mut y) = (0, 0);
            while x < adds.len() || y < carves.len() {
                if y >= carves.len() || (x < adds.len() && adds[x] < carves[y]) {
                    found.push(adds[x]);
                    x += 1;
                } else {
                    found.push(carves[y]);
                    y += 1;
                }
            }
            // How far into the air (`above`) and into the solid (`below`) any point now is: an add
            // changes a point only if it is nearer than the point is into the air, a carve only if
            // nearer than it is into the solid (each with its blend), so an edit further from the
            // whole cluster than that is passed over at once; distances fall as edits are applied,
            // so most are.
            let (mut above, mut below) = (above0, below0);
            let (mut most_above, mut most_below) = (above0, below0);
            for &i in found.iter() {
                let (elo, ehi) = self.spatial.bounds[i as usize];
                let edit = &self.edits[i as usize];
                let gap = (0..3).map(|a| max_f32(max_f32(elo[a] - hi[a], lo[a] - ehi[a]), 0.0)).map(|g| g * g).sum::<f32>().sqrt();
                let into = if edit.op == Op::Add { above } else { below };
                if gap > 0.0 && gap > into + edit.blend {
                    continue;
                }
                Self::apply_one(edit, self.masks.get(&(i as usize)).map(|m| &**m), elo, ehi, points, out);
                (above, below) = side(out);
                most_above = max_f32(most_above, above);
                most_below = max_f32(most_below, below);
            }
            if most_above + blend <= ra && most_below + blend <= rc {
                return;
            }
            ra = max_f32(ra, most_above + blend);
            rc = max_f32(rc, most_below + blend);
            out.copy_from_slice(&given);
        }
    }

    /// `edit` (its bounds `elo..ehi`) on each point it can change, as a sequential evaluation does.
    fn apply_one(edit: &Edit, mask: Option<&MaskField>, elo: [f32; 3], ehi: [f32; 3], points: &[[f32; 3]], out: &mut [Answer]) {
        EDITS_ASKED.with(|c| c.set(c.get() + points.len() as u64));
        let blend = edit.blend;
        for (&p, ans) in points.iter().zip(out.iter_mut()) {
            let pd = point_to_aabb_distance(p, elo, ehi);
            let unreached = match edit.op {
                Op::Add => ans.distance <= pd - blend,
                Op::Carve => -ans.distance <= pd - blend,
            };
            if pd > 0.0 && unreached {
                continue;
            }
            *ans = match mask {
                Some(field) => edit.apply_masked(p, *ans, field),
                None => edit.apply(p, *ans),
            };
        }
    }

    /// How many of `len` edits a log is baked up to: none until there are `BAKE_STEP + BAKE_KEEP`;
    /// then all but the last `BAKE_KEEP` to `2 × BAKE_KEEP`, in steps of `BAKE_STEP`. Of the
    /// count alone, so a log baked so is the same however it came to its edits (played, replayed,
    /// opened, undone to).
    pub fn bake_target(len: usize) -> usize {
        if len < BAKE_STEP + BAKE_KEEP { 0 } else { (len - BAKE_KEEP) / BAKE_STEP * BAKE_STEP }
    }

    /// The bake, if any.
    pub fn bake(&self) -> Option<&Arc<Bake>> {
        self.bake.as_ref()
    }

    /// This log baked to `bake_target` of its length, if it is not, with where that changed what it
    /// gives (the bricks made, and where the edits newly baked reach); the area is asked at the
    /// bricks' points by `base` (points, size). Moving on, the bricks there are kept and given
    /// the newly baked edits; going back (an undo), it is baked again from the start. Either way
    /// every brick holds, to the bit, the area at its points with every baked edit applied in order.
    #[allow(clippy::type_complexity)]
    pub fn rebaked(&self, base: &mut dyn FnMut(&[[f32; 3]], f32, &mut Vec<Answer>) -> Result<()>) -> Result<Option<(EditLog, Vec<([f32; 3], [f32; 3])>)>> {
        let target = Self::bake_target(self.edits.len());
        let current = self.bake.as_ref().map_or(0, |b| b.upto);
        if target == current {
            return Ok(None);
        }
        let mut changed = Vec::new();
        let mut out = self.clone();
        // What it gives changed: whatever was kept by its revision is made again.
        out.revision += 1;
        let (mut levels, mut covers, from) = match &self.bake {
            Some(b) if target > b.upto => (b.levels.clone(), b.covers.clone(), b.upto),
            Some(b) => {
                changed.extend(b.bricks().map(|k| k.bounds()));
                (BTreeMap::new(), BTreeMap::new(), 0)
            }
            None => (BTreeMap::new(), BTreeMap::new(), 0),
        };
        if target == 0 {
            out.bake = None;
            return Ok(Some((out, changed)));
        }
        // The bricks there were: given the edits newly baked.
        for grid in levels.values_mut() {
            for brick in grid.values_mut() {
                let pts = BakeBrick::points(brick.origin, brick.cell);
                let mut ans: Vec<Answer> = brick.made.iter().zip(&brick.materials).map(|(&d, &m)| Answer::new(d, m)).collect();
                self.apply_batch_range(from, target, &pts, &mut ans);
                if ans.iter().zip(&brick.made).any(|(a, &m)| a.distance.to_bits() != m.to_bits()) || ans.iter().zip(&brick.materials).any(|(a, &m)| a.material != m) {
                    *brick = Arc::new(BakeBrick {
                        origin: brick.origin,
                        cell: brick.cell,
                        size: brick.size,
                        base: brick.base.clone(),
                        made: ans.iter().map(|a| a.distance).collect(),
                        materials: ans.iter().map(|a| a.material).collect(),
                        base_reach: brick.base_reach,
                    });
                }
            }
        }
        // And those the newly baked edits need, made: the area there, every baked edit on it.
        let mut reach = self.bake.as_ref().filter(|_| from > 0).map_or(0.0, |b| b.reach);
        for e in &self.edits[from..target] {
            let (level, keys) = Bake::keys_for(e);
            let cell = 2f32.powi(level);
            let side = BAKE_CELLS as f32 * cell;
            let h = e.shape.half_extents();
            reach = max_f32(reach, (h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt() + e.blend);
            let (ilo, ihi) = e.influence_bounds();
            changed.push((ilo, ihi));
            let grid = levels.entry(level).or_default();
            let level_covers = covers.entry(level).or_default();
            for key in keys {
                let origin = key.map(|k| k as f32 * side);
                // Where it reaches in this brick, if anywhere, is part of the brick's cover.
                let (clo, chi) = ([0, 1, 2].map(|a| max_f32(ilo[a], origin[a])), [0, 1, 2].map(|a| min_f32(ihi[a], origin[a] + side)));
                if (0..3).all(|a| clo[a] <= chi[a]) {
                    let c = level_covers.entry(key).or_insert((clo, chi));
                    *c = ([0, 1, 2].map(|a| min_f32(c.0[a], clo[a])), [0, 1, 2].map(|a| max_f32(c.1[a], chi[a])));
                }
                if grid.contains_key(&key) {
                    continue;
                }
                let pts = BakeBrick::points(origin, cell);
                let size = min_f32(max_f32(cell * BAKE_CELLS_A_HEIGHT, crate::SMALLEST), crate::LARGEST);
                let mut ans = Vec::new();
                base(&pts, size, &mut ans)?;
                let base_d: Vec<f32> = ans.iter().map(|a| a.distance).collect();
                let base_reach = base_d.iter().fold(0.0f32, |m, d| max_f32(m, abs_f32(*d)));
                self.apply_batch_range(0, target, &pts, &mut ans);
                let brick = BakeBrick { origin, cell, size, base: base_d, made: ans.iter().map(|a| a.distance).collect(), materials: ans.iter().map(|a| a.material).collect(), base_reach };
                changed.push(brick.bounds());
                grid.insert(key, Arc::new(brick));
            }
        }
        let cover_tree = BrickTree::of(covers.iter().flat_map(|(&l, g)| g.iter().map(move |(&k, &(lo, hi))| (l, k, (lo, hi, 0.0)))).collect());
        let brick_tree = BrickTree::of(levels.iter().flat_map(|(&l, g)| g.iter().map(move |(&k, b)| (l, k, (b.bounds().0, b.bounds().1, b.cell)))).collect());
        out.bake = Some(Arc::new(Bake { upto: target, levels, reach, covers, cover_tree, brick_tree }));
        Ok(Some((out, changed)))
    }

    /// `apply_batch_range`, with the bake: a point in a brick `usable` allows (no element placed
    /// among the baked edits near it) is given the bake's change (if `range_start` is 0: once, at
    /// the first range asked) and the edits of the range after the bake; a point in no brick and
    /// farther than `exact_within` from the surface, its distance cut to how near the baked edits
    /// could bring it (`Bake::gap`) if that too is farther, then the edits of the range after the
    /// bake; any other point, every edit of the range.
    pub fn apply_batch_range_baked(&self, range_start: usize, range_end: usize, points: &[[f32; 3]], out: &mut [Answer], exact_within: f32, usable: &mut dyn FnMut(&BakeBrick) -> bool) {
        let Some(bake) = self.bake.as_ref() else { return self.apply_batch_range(range_start, range_end, points, out) };
        let bounds_baked = range_start < bake.upto.min(range_end);
        let (mut baked, mut exact) = (Vec::new(), Vec::new());
        for (i, &p) in points.iter().enumerate() {
            match bake.brick_at(p) {
                Some(b) if usable(b) => {
                    if range_start == 0 {
                        out[i] = b.give(p, out[i]);
                    }
                    baked.push(i);
                }
                Some(_) => exact.push(i),
                None => {
                    let d = out[i].distance;
                    if !bounds_baked || abs_f32(d) <= exact_within {
                        exact.push(i);
                        continue;
                    }
                    let g = bake.gap(p, abs_f32(d));
                    if g < exact_within {
                        exact.push(i);
                        continue;
                    }
                    if g < abs_f32(d) {
                        out[i].distance = g.copysign(d);
                    }
                    baked.push(i);
                }
            }
        }
        if baked.is_empty() {
            return self.apply_batch_range(range_start, range_end, points, out);
        }
        for (idx, from) in [(&exact, range_start), (&baked, range_start.max(bake.upto))] {
            if idx.is_empty() || from >= range_end {
                continue;
            }
            let pts: Vec<[f32; 3]> = idx.iter().map(|&i| points[i]).collect();
            let mut ans: Vec<Answer> = idx.iter().map(|&i| out[i]).collect();
            self.apply_batch_range(from, range_end, &pts, &mut ans);
            for (k, &i) in idx.iter().enumerate() {
                out[i] = ans[k];
            }
        }
    }

    /// Every edit of `[range_start..range_end)` in order on every point it can change, unindexed:
    /// what `apply_batch_range` must give, to the bit (for tests).
    #[doc(hidden)]
    pub fn apply_batch_reference(&self, range_start: usize, range_end: usize, points: &[[f32; 3]], out: &mut [Answer]) {
        for i in range_start..range_end.min(self.edits.len()) {
            let edit = &self.edits[i];
            let (elo, ehi) = edit.bounds();
            Self::apply_one(edit, self.masks.get(&i).map(|m| &**m), elo, ehi, points, out);
        }
    }
}

/// Wraps any `Region` with a scale-stamped `EditLog` overlay so chunk meshing, `Body::step`,
/// `body::look`, `rings::open`, `reach`, `picture`, and `laws` all see edits automatically.
pub struct Edited<R, E = Arc<EditLog>> {
    pub region: R,
    pub edits: E,
}

impl<R, E> Edited<R, E> {
    pub fn new(region: R, edits: E) -> Edited<R, E> {
        Edited { region, edits }
    }
}

impl<R: Region, E: Borrow<EditLog>> Region for Edited<R, E> {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        self.region.sample(points, size, out)?;
        self.edits.borrow().apply_batch(points, out);
        Ok(())
    }

    fn built(&self, lo: [f32; 3], hi: [f32; 3]) -> bool {
        self.edits.borrow().any_within(lo, hi)
    }

    fn describe(&mut self) -> Result<Description> {
        self.region.describe()
    }

    fn scene(&mut self) -> Result<Scene> {
        self.region.scene()
    }

    fn tick(&mut self, dt: f32, time: f32, players: &[PlayerState]) -> Result<Vec<Command>> {
        self.region.tick(dt, time, players)
    }

    fn interact(&mut self, time: f32, who: &PlayerState, players: &[PlayerState]) -> Result<Vec<Command>> {
        self.region.interact(time, who, players)
    }

    fn element_bounds(&mut self) -> Result<Option<ElementBounds>> {
        self.region.element_bounds()
    }

    fn scatter(&mut self) -> Result<Vec<crate::Scatter>> {
        self.region.scatter()
    }
}

/// Estimates the unit outward surface normal of `area` at `at` (for a viewer `size` tall) using
/// four tetrahedral SDF probes.
pub fn surface_normal(area: &mut dyn Region, at: [f64; 3], size: f32) -> Result<[f32; 3]> {
    let eps = (0.015 * size).most(1e-4) as f64;
    let offs = [[1.0, -1.0, -1.0], [-1.0, -1.0, 1.0], [-1.0, 1.0, -1.0], [1.0, 1.0, 1.0]];
    let pts: Vec<[f32; 3]> = offs.iter().map(|o| [0, 1, 2].map(|a| (at[a] + o[a] * eps) as f32)).collect();
    let mut out = Vec::new();
    area.sample(&pts, size, &mut out)?;
    let mut g = [0.0f32; 3];
    for (o, ans) in offs.iter().zip(&out) {
        for a in 0..3 {
            g[a] += o[a] as f32 * ans.distance;
        }
    }
    let len = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
    if len > 1e-12 { Ok([g[0] / len, g[1] / len, g[2] / len]) } else { Ok([0.0, 1.0, 0.0]) }
}

/// The save file format's version: 2 named each module with its bytes' hash (`modules`); 3 gives
/// tiles and plots named roles (`role`) where they had builders, the floor no tile takes away, the
/// world's `cap`, and a thing's lock (` locked`). Version 6 added pending immersion checks.
/// Version 7 added construction projects. Version 10 pins the samples a survey must preserve.
/// Version 11 scoped clips to pre-growth meshes. Version 12 clips local additions in edit order.
/// Version 13 keeps the tick a living thing was paused at. Version 14 keeps each operation of a
/// construction project whole, and not its hash alone. It is the only one read: a save of another
/// version is refused (no players yet, so none is kept working by a shim: AGENTS.md, "One contract").
pub const SAVE_VERSION: u32 = 17;

/// A solid object of an area's own scene moved from where its scene put it (`WORLD_PLAN.md`,
/// phase P): `object <owner> <id> pos x y z rot qx qy qz qw scale sx sy sz`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedObject {
    pub owner: u32,
    pub id: u32,
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
}

/// A body of parts saved while it moved (`WORLD_PLAN.md`, phase N): its velocity and spin, so it
/// goes on as it went: `body <id> vel x y z spin x y z`. One at rest is not recorded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SavedBody {
    pub id: u32,
    pub v: [f32; 3],
    pub w: [f32; 3],
}

/// One base area tile in a multi-area world manifest (`tile <gx> <gz> <module> seed <u64>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedTile {
    pub at: [i32; 2],
    pub module: String,
    pub seed: u64,
}

/// The landscape a world lies on (`WORLD_PLAN.md`, phase T): `landscape <path> sha256 <hex> seed
/// <n> reach <tiles> shape <name> wild <module>`: the file it was made into (`plateau landscape`), checked
/// against its hash when the world is opened (and made again from its seed and reach if it is not
/// there), and the module every tile no one has made is (wilderness, `areas/ground`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedLandscape {
    pub path: String,
    pub sha256: String,
    pub spec: crate::landscape::Spec,
    pub wild: String,
}

/// A player's active character module (`WORLD_PLAN.md`, phase L):
/// `character @<player> <module> [sha256 <hex>] [seed <u64>] [params <k> <v>...]`
#[derive(Clone, Debug, PartialEq)]
pub struct SavedCharacter {
    pub player: String,
    pub module: String,
    pub sha256: Option<String>,
    pub seed: u64,
    pub params: Vec<f32>,
    /// The player's own height before they first became a character (`own <metres>`): what they
    /// are again when they stop being one.
    pub own: Option<f32>,
}

/// Composable world save & manifest: base area(s) + seed + ownership `RuleBook` + engine-managed
/// hydrostatic `WaterBody` list + chronological SDF edit log + placed standalone `.wasm` elements.
/// Reads and writes `plateau-world 17`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldSave {
    pub clock: u64,
    pub lives: crate::live::lives::Lives,
    pub projects: crate::live::projects::Projects,
    /// How worn things are, and what their engines hold (`condition` records, ISLAND_PLAN.md I5).
    pub conditions: crate::live::condition::Conditions,
    /// What each player holds by its grip (`hold` records): it stays in that hand.
    pub held: Vec<(String, crate::live::Held)>,
    pub area: String,
    pub seed: u64,
    /// Play vs workshop mode (`mode world`; `Workshop` when omitted).
    pub mode: WorldMode,
    /// Optional explicit multi-area tile manifest (`tile` records). Empty for a single-area save.
    pub tiles: Vec<SavedTile>,
    /// The landscape it lies on, and what its wilderness is made of (`landscape` record, phase T).
    pub landscape: Option<SavedLandscape>,
    /// The modules its tiles and elements were made of, with their bytes' hashes (`module`
    /// records, sorted by path; filled by `seal`).
    pub modules: Vec<SavedModule>,
    /// Multi-scale ownership & permission rule book (`policy` and `plot` records).
    pub rules: RuleBook,
    /// Engine-managed hydrostatic water bodies (`water` and `water-basin` records).
    pub water: Vec<WaterBody>,
    pub edits: Vec<Edit>,
    /// Optional per-edit author list aligned with `edits` (`None` or shorter vector = unattributed).
    pub edit_authors: Vec<Option<String>>,
    pub elements: Vec<PlacedElement>,
    /// The kinds of relation declared (`relkind` records, phase O), in order.
    pub kinds: Vec<crate::graph::Declaration>,
    /// The world graph (`rel` records, `graph`), in its order; empty in a save written without
    /// one (it is then derived on opening).
    pub relations: Vec<Relation>,
    /// Per-player carried materials (`inv <player> <mat> <kg>` records).
    pub inventories: BTreeMap<String, Inventory>,
    /// Areas' objects moved from where their scenes put them (`object` records).
    pub objects: Vec<SavedObject>,
    /// Active player-made characters (`character` records).
    pub characters: Vec<SavedCharacter>,
    /// Bodies of parts that were moving when saved (`body` records, phase N).
    pub bodies: Vec<SavedBody>,
    /// Notices a land's owner gave on another's thing (`notice <id> <by> <seconds left>`, V).
    pub notices: Vec<SavedNotice>,
    /// What was sent back to each player, kept aside for them (`returned <player> element …`, V).
    pub returned: Vec<(String, PlacedElement)>,
    /// How long each claimed tile has before it goes back to the wilderness (`lapse-left <gx> <gz>
    /// <seconds>`, V).
    pub lapses: Vec<([i32; 2], f32)>,
    /// How long each player has played in the world, its clock running (`played <player>
    /// <seconds>`, V: quotas grow with play).
    pub played: Vec<(String, f32)>,
    /// The plots players hold (`stake <player> <the tick it lapses at|good> <low corner> <high corner>
    /// <guest>…`, R6).
    pub stakes: Vec<(String, crate::live::Stake)>,
    /// Where each player last stood (`stood <player> <x> <y> <z> <yaw> <height>`).
    pub stood: Vec<(String, crate::live::Stood)>,
}

/// A land's owner's notice on another's thing, with the seconds of the world's clock it has left.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedNotice {
    pub id: u32,
    pub by: String,
    pub left: f32,
}

impl WorldSave {
    /// Every element that still belongs to this world, including those waiting
    /// for their owners to put them back. Both need their original module.
    pub(crate) fn all_elements(&self) -> impl Iterator<Item = &PlacedElement> {
        self.elements.iter().chain(self.returned.iter().map(|(_, pl)| pl))
    }

    pub fn new(area: impl Into<String>, seed: u64, edits: Vec<Edit>) -> WorldSave {
        WorldSave {
            clock: 0,
            lives: Default::default(),
            projects: Default::default(),
            conditions: Default::default(),
            held: Vec::new(),
            area: area.into(),
            seed,
            mode: WorldMode::Workshop,
            tiles: Vec::new(),
            landscape: None,
            modules: Vec::new(),
            rules: RuleBook::new(),
            water: Vec::new(),
            edits,
            edit_authors: Vec::new(),
            elements: Vec::new(),
            kinds: Vec::new(),
            relations: Vec::new(),
            inventories: BTreeMap::new(),
            objects: Vec::new(),
            characters: Vec::new(),
            bodies: Vec::new(),
            notices: Vec::new(),
            returned: Vec::new(),
            lapses: Vec::new(),
            played: Vec::new(),
            stakes: Vec::new(),
            stood: Vec::new(),
        }
    }

    pub fn with_elements(area: impl Into<String>, seed: u64, edits: Vec<Edit>, elements: Vec<PlacedElement>) -> WorldSave {
        WorldSave {
            clock: 0,
            lives: Default::default(),
            projects: Default::default(),
            conditions: Default::default(),
            held: Vec::new(),
            area: area.into(),
            seed,
            mode: WorldMode::Workshop,
            tiles: Vec::new(),
            landscape: None,
            modules: Vec::new(),
            rules: RuleBook::new(),
            water: Vec::new(),
            edits,
            edit_authors: Vec::new(),
            elements,
            kinds: Vec::new(),
            relations: Vec::new(),
            inventories: BTreeMap::new(),
            objects: Vec::new(),
            characters: Vec::new(),
            bodies: Vec::new(),
            notices: Vec::new(),
            returned: Vec::new(),
            lapses: Vec::new(),
            played: Vec::new(),
            stakes: Vec::new(),
            stood: Vec::new(),
        }
    }

    /// Serializes to a human-readable, deterministic, bit-exact text representation.
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("plateau-world {SAVE_VERSION}\n"));
        s.push_str(&format!("area {}\n", self.area.replace(['\n', '\r'], " ")));
        s.push_str(&format!("seed {}\n", self.seed));
        self.projects.write(&mut s);
        if self.clock != 0 || !self.lives.records.is_empty() || self.lives.next != 1 {
            s.push_str(&format!("clock {} {}\n", self.clock, self.lives.next));
            for (id, record) in &self.lives.records {
                s.push_str(&format!("life {id} {}\n", serde_json::to_string(record).expect("integer life record")));
            }
        }
        self.conditions.write(&mut s);
        for held in &self.held {
            s.push_str(&format!("hold {}\n", serde_json::to_string(held).expect("finite hold")));
        }
        if self.mode == WorldMode::World {
            s.push_str("mode world\n");
        }
        for t in &self.tiles {
            s.push_str(&format!("tile {} {} {} seed {}\n", t.at[0], t.at[1], t.module, t.seed));
        }
        if let Some(l) = &self.landscape {
            s.push_str(&format!("landscape {} sha256 {} seed {} reach {} shape {} wild {}\n", l.path, l.sha256, l.spec.seed, l.spec.reach, l.spec.shape.name(), l.wild));
        }
        write_module_records(&self.modules, &mut s);
        self.rules.write_records(&mut s);
        if !self.water.is_empty() {
            WaterLog::write_body_records(&self.water, &mut s);
        }
        for (idx, e) in self.edits.iter().enumerate() {
            let author = self.edit_authors.get(idx).and_then(|a| a.as_deref());
            write_sdf_record(&mut s, "sdf", e, author);
        }
        for el in &self.elements {
            write_element_record(&mut s, "", el);
        }
        for (player, el) in &self.returned {
            write_element_record(&mut s, &format!("returned {player} "), el);
        }
        for n in &self.notices {
            s.push_str(&format!("notice {} {} {}\n", n.id, n.by, n.left));
        }
        for (t, left) in &self.lapses {
            s.push_str(&format!("lapse-left {} {} {left}\n", t[0], t[1]));
        }
        for (player, seconds) in &self.played {
            s.push_str(&format!("played {player} {seconds}\n"));
        }
        for (player, stake) in &self.stakes {
            let ([ax, ay, az], [bx, by, bz]) = (stake.lo, stake.hi);
            let until = stake.until.map_or("good".to_string(), |t| t.to_string());
            s.push_str(&format!("stake {player} {until} {ax} {ay} {az} {bx} {by} {bz}"));
            for guest in &stake.guests {
                s.push_str(&format!(" {guest}"));
            }
            s.push('\n');
        }
        for (player, stood) in &self.stood {
            let [x, y, z] = stood.feet;
            s.push_str(&format!("stood {player} {x} {y} {z} {} {}\n", stood.yaw, stood.size));
        }
        for d in &self.kinds {
            s.push_str(&d.to_record());
            s.push('\n');
        }
        for r in &self.relations {
            s.push_str(&r.to_record());
            s.push('\n');
        }
        for (player, inv) in &self.inventories {
            for (mat, kg) in inv.iter() {
                s.push_str(&format!("inv {player} {} {kg}\n", mat.name()));
            }
        }
        for o in &self.objects {
            let ([px, py, pz], [qx, qy, qz, qw], [sx, sy, sz]) = (o.pos, o.rot, o.scale);
            s.push_str(&format!("object {} {} pos {px} {py} {pz} rot {qx} {qy} {qz} {qw} scale {sx} {sy} {sz}\n", o.owner, o.id));
        }
        for b in &self.bodies {
            let ([vx, vy, vz], [wx, wy, wz]) = (b.v, b.w);
            s.push_str(&format!("body {} vel {vx} {vy} {vz} spin {wx} {wy} {wz}\n", b.id));
        }
        for c in &self.characters {
            s.push_str(&format!("character @{} {}", c.player, c.module));
            if let Some(hex) = &c.sha256 {
                s.push_str(&format!(" sha256 {hex}"));
            }
            if c.seed != 0 {
                s.push_str(&format!(" seed {}", c.seed));
            }
            if !c.params.is_empty() {
                s.push_str(&format!(" params {}", c.params.len()));
                for p in &c.params {
                    s.push_str(&format!(" {p}"));
                }
            }
            if let Some(own) = c.own {
                s.push_str(&format!(" own {own}"));
            }
            s.push('\n');
        }
        s
    }

    /// Parses and validates a world save file.
    pub fn from_text(text: &str) -> Result<WorldSave> {
        let mut version = None;
        let mut clock = None;
        let mut lives = crate::live::lives::Lives::default();
        let mut projects = crate::live::projects::Projects::default();
        let mut conditions = crate::live::condition::Conditions::default();
        let mut held: Vec<(String, crate::live::Held)> = Vec::new();
        let mut area = String::new();
        let mut seed = None;
        let mut mode = WorldMode::Workshop;
        let mut tiles = Vec::new();
        let mut landscape = None;
        let mut modules: Vec<SavedModule> = Vec::new();
        let mut rules = RuleBook::new();
        let mut water: Vec<WaterBody> = Vec::new();
        let mut edits = Vec::new();
        let mut edit_authors: Vec<Option<String>> = Vec::new();
        let mut any_edit_author = false;
        let mut elements: Vec<PlacedElement> = Vec::new();
        let mut kinds: Vec<crate::graph::Declaration> = Vec::new();
        let mut relations: Vec<Relation> = Vec::new();
        let mut inventories: BTreeMap<String, Inventory> = BTreeMap::new();
        let mut objects: Vec<SavedObject> = Vec::new();
        let mut bodies: Vec<SavedBody> = Vec::new();
        let mut characters: Vec<SavedCharacter> = Vec::new();
        let mut notices: Vec<SavedNotice> = Vec::new();
        let mut returned: Vec<(String, PlacedElement)> = Vec::new();
        let mut lapses: Vec<([i32; 2], f32)> = Vec::new();
        let mut played: Vec<(String, f32)> = Vec::new();
        let mut stakes: Vec<(String, crate::live::Stake)> = Vec::new();
        let mut stood: Vec<(String, crate::live::Stood)> = Vec::new();
        for (line_no, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some(rest) = line.strip_prefix("plateau-world ") {
                let v: u32 = rest.trim().parse().map_err(|e| wasmtime::format_err!("line {}: invalid version: {e}", line_no + 1))?;
                if v != SAVE_VERSION {
                    bail!("line {}: save version {v}, and this build reads only `plateau-world {SAVE_VERSION}`", line_no + 1);
                }
                version = Some(v);
            } else if let Some(rest) = line.strip_prefix("area").filter(|r| r.is_empty() || r.starts_with(' ')) {
                area = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("seed ") {
                seed = Some(rest.trim().parse::<u64>().map_err(|e| wasmtime::format_err!("line {}: invalid seed: {e}", line_no + 1))?);
            } else if let Some(rest) = line.strip_prefix("project ") {
                projects.read(rest)?;
            } else if let Some(rest) = line.strip_prefix("condition ") {
                conditions.read(rest)?;
            } else if let Some(rest) = line.strip_prefix("hold ") {
                let hold: (String, crate::live::Held) = serde_json::from_str(rest)?;
                if !crate::session::valid_player_id(&hold.0) || held.iter().any(|(p, h)| *p == hold.0 || h.all().any(|id| hold.1.has(id))) {
                    bail!("line {}: a hold that cannot be", line_no + 1);
                }
                held.push(hold);
            } else if let Some(rest) = line.strip_prefix("clock ") {
                let Some((tick, sequence)) = rest.split_once(' ') else { bail!("invalid clock record") };
                if clock.is_some() {
                    bail!("duplicate clock record");
                }
                clock = Some(tick.parse::<u64>()?);
                lives.next = sequence.parse()?;
            } else if let Some(rest) = line.strip_prefix("life ") {
                let Some((id, json)) = rest.split_once(' ') else { bail!("invalid life record") };
                // Even a full state written as decimal bytes fits. Limit the
                // input before asking serde to allocate a vector.
                if json.len() > 4 * crate::wasm::life::MOST_STATE + 512 || lives.records.insert(id.parse()?, serde_json::from_str(json)?).is_some() {
                    bail!("oversized or duplicate life record");
                }
            } else if let Some(rest) = line.strip_prefix("mode ") {
                mode = WorldMode::from_name(rest.trim())
                    .ok_or_else(|| wasmtime::format_err!("line {}: unknown mode `{}`", line_no + 1, rest.trim()))?;
            } else if line.starts_with("tile ") {
                tiles.push(parse_tile_line(line, line_no + 1)?);
            } else if line.starts_with("landscape ") {
                let tok: Vec<&str> = line.split_whitespace().collect();
                let spec = (tok.len() == 12)
                    .then(|| Some(crate::landscape::Spec { seed: tok[5].parse().ok()?, reach: tok[7].parse().ok()?, shape: crate::landscape::Shape::from_name(tok[9])? }))
                    .flatten();
                let Some(spec) = spec.filter(|_| tok[2] == "sha256" && tok[4] == "seed" && tok[6] == "reach" && tok[8] == "shape" && tok[10] == "wild" && tok[3].len() == 64 && tok[3].bytes().all(|b| b.is_ascii_hexdigit())) else {
                    bail!("line {}: expected `landscape <path> sha256 <hex> seed <n> reach <tiles> shape <mainland|island> wild <module>`, got `{line}`", line_no + 1);
                };
                if landscape.is_some() {
                    bail!("line {}: a second landscape", line_no + 1);
                }
                landscape = Some(SavedLandscape { path: tok[1].to_string(), sha256: tok[3].to_string(), spec, wild: tok[11].to_string() });
            } else if line.starts_with("module ") {
                let m = parse_module_line(line, line_no + 1)?;
                if modules.iter().any(|o| o.path == m.path) {
                    bail!("line {}: module {} recorded twice", line_no + 1, m.path);
                }
                modules.push(m);
            } else if let Some(rest) = line.strip_prefix("economy ") {
                rules.economy = match rest.trim() {
                    "on" => true,
                    "off" => false,
                    other => bail!("line {}: `economy {other}`: on or off", line_no + 1),
                };
            } else if line.starts_with("strengths ") {
                match crate::rules::Strengths::parse_record(line, line_no + 1)? {
                    (Some(tile), s) => {
                        rules.tile_strengths.insert(tile, s);
                    }
                    (None, s) => rules.strengths = s,
                }
            } else if line.starts_with("grant ") {
                rules.grants.insert(RuleBook::parse_grant_line(line, line_no + 1)?);
            } else if line.starts_with("cap ") {
                if rules.cap.replace(RuleBook::parse_cap_line(line, line_no + 1)?).is_some() {
                    bail!("line {}: `cap` written twice", line_no + 1);
                }
            } else if line.starts_with("claims ") || line.starts_with("lapse ") || line.starts_with("notice-for ") || line.starts_with("wild ") || line.starts_with("grow ") || line.starts_with("growth-room ") || line.starts_with("claim-cost ") {
                rules.parse_count_line(line, line_no + 1)?;
            } else if line.starts_with("policy ") {
                rules.set_area(RuleBook::parse_policy_line(line, line_no + 1)?);
            } else if line.starts_with("caps ") {
                let (tile, caps) = crate::character::CapabilityCaps::parse_record(line, line_no + 1)?;
                rules.set_caps(tile, caps);
            } else if line.starts_with("plot ") {
                rules.set_plot(RuleBook::parse_plot_line(line, line_no + 1)?);
            } else if line.starts_with("water ") {
                let w = WaterLog::parse_water_line(line, line_no + 1)?;
                if water.iter().any(|b| b.id == w.id) {
                    bail!("line {}: water body {} recorded twice", line_no + 1, w.id);
                }
                water.push(w);
            } else if line.starts_with("water-basin ") {
                let (id, basin) = WaterLog::parse_basin_line(line, line_no + 1)?;
                let body = water
                    .iter_mut()
                    .find(|b| b.id == id)
                    .ok_or_else(|| wasmtime::format_err!("line {}: water-basin references unknown water body {id}", line_no + 1))?;
                body.basins.push(basin);
            } else if line.starts_with("sdf ") {
                let (edit, author) = parse_sdf_line(line, line_no + 1)?;
                if edit.cut.is_some() {
                    bail!("a cut mask belongs to an element");
                }
                edit.validate()?;
                if author.is_some() {
                    any_edit_author = true;
                }
                edits.push(edit);
                edit_authors.push(author);
            } else if let Some(rest) = line.strip_prefix("returned ") {
                let (player, el) = rest.split_once(' ').ok_or_else(|| wasmtime::format_err!("line {}: expected `returned <player> element …`", line_no + 1))?;
                let el = parse_element_line(el.trim(), line_no + 1)?;
                el.validate()?;
                if elements.iter().chain(returned.iter().map(|(_, e)| e)).any(|e| e.id == el.id) {
                    bail!("line {}: element {} recorded twice", line_no + 1, el.id);
                }
                returned.push((player.to_string(), el));
            } else if line.starts_with("notice ") {
                let tok: Vec<&str> = line.split_whitespace().collect();
                let [_, id, by, left] = tok.as_slice() else { bail!("line {}: expected `notice <id> <by> <seconds left>`", line_no + 1) };
                let id: u32 = id.parse().map_err(|e| wasmtime::format_err!("line {}: bad notice id: {e}", line_no + 1))?;
                let left: f32 = left.parse().map_err(|e| wasmtime::format_err!("line {}: bad notice time: {e}", line_no + 1))?;
                if !left.is_finite() || left < 0.0 || notices.iter().any(|n: &SavedNotice| n.id == id) {
                    bail!("line {}: a notice is given once, with a time left", line_no + 1);
                }
                notices.push(SavedNotice { id, by: by.to_string(), left });
            } else if line.starts_with("lapse-left ") {
                let tok: Vec<&str> = line.split_whitespace().collect();
                let parsed = match tok.as_slice() {
                    [_, gx, gz, left] => gx.parse::<i32>().ok().zip(gz.parse::<i32>().ok()).zip(left.parse::<f32>().ok().filter(|l| l.is_finite() && *l >= 0.0)),
                    _ => None,
                };
                let Some(((gx, gz), left)) = parsed else { bail!("line {}: expected `lapse-left <gx> <gz> <seconds>`", line_no + 1) };
                lapses.push(([gx, gz], left));
            } else if line.starts_with("played ") {
                let tok: Vec<&str> = line.split_whitespace().collect();
                let parsed = match tok.as_slice() {
                    [_, who, seconds] => seconds.parse::<f32>().ok().filter(|s| s.is_finite() && *s >= 0.0).map(|s| (who.to_string(), s)),
                    _ => None,
                };
                let Some((who, seconds)) = parsed else { bail!("line {}: expected `played <player> <seconds>`", line_no + 1) };
                if played.iter().any(|(p, _)| *p == who) {
                    bail!("line {}: `played {who}` written twice", line_no + 1);
                }
                played.push((who, seconds));
            } else if line.starts_with("stake ") {
                let (who, stake) = parse_stake_line(line).ok_or_else(|| wasmtime::format_err!("line {}: expected `stake <player> <tick|good> <low corner> <high corner> <guest>…`", line_no + 1))?;
                if stake.until.is_some() && stakes.iter().any(|(p, s)| *p == who && s.until.is_some()) {
                    bail!("line {}: {who} holds one plot for a while at a time", line_no + 1);
                }
                if stake.until.is_none() && stakes.iter().filter(|(p, s)| *p == who && s.until.is_none()).count() >= crate::live::MOST_FENCED {
                    bail!("line {}: {who} holds more plots for good than one may", line_no + 1);
                }
                stakes.push((who, stake));
            } else if line.starts_with("stood ") {
                let (who, at) = parse_stood_line(line).ok_or_else(|| wasmtime::format_err!("line {}: expected `stood <player> <x> <y> <z> <yaw> <height>`", line_no + 1))?;
                if stood.iter().any(|(p, _)| *p == who) {
                    bail!("line {}: `stood {who}` written twice", line_no + 1);
                }
                stood.push((who, at));
            } else if line.starts_with("element ") {
                let el = parse_element_line(line, line_no + 1)?;
                el.validate()?;
                if elements.iter().any(|e| e.id == el.id) {
                    bail!("line {}: element {} recorded twice", line_no + 1, el.id);
                }
                elements.push(el);
            } else if let Some(rest) = line.strip_prefix("el-sdf ") {
                let mut parts = rest.splitn(2, char::is_whitespace);
                let id_str = parts.next().ok_or_else(|| wasmtime::format_err!("line {}: missing element id", line_no + 1))?;
                let id: u32 = id_str.parse().map_err(|e| wasmtime::format_err!("line {}: bad element id: {e}", line_no + 1))?;
                let sdf_tail = parts.next().ok_or_else(|| wasmtime::format_err!("line {}: missing el-sdf payload", line_no + 1))?.trim();
                let (edit, _) = parse_sdf_line(&format!("sdf {sdf_tail}"), line_no + 1)?;
                edit.validate()?;
                if edit.only.is_some() {
                    bail!("line {}: el-sdf cannot restrict materials with `only`", line_no + 1);
                }
                let target = elements
                    .iter_mut()
                    .chain(returned.iter_mut().map(|(_, e)| e))
                    .find(|e| e.id == id)
                    .ok_or_else(|| wasmtime::format_err!("line {}: el-sdf references unknown element {id}", line_no + 1))?;
                target.local_edits.push(edit);
            } else if let Some(rest) = line.strip_prefix("el-part ") {
                // A stroke on a part its script moves, in that part's frame.
                let mut tok = rest.splitn(3, char::is_whitespace);
                let mut number = |what: &str| -> Result<u32> {
                    tok.next().and_then(|t| t.parse().ok()).ok_or_else(|| wasmtime::format_err!("line {}: bad {what} in el-part", line_no + 1))
                };
                let (id, part) = (number("element id")?, number("part")?);
                let tail = tok.next().ok_or_else(|| wasmtime::format_err!("line {}: missing el-part payload", line_no + 1))?.trim();
                let (edit, _) = parse_sdf_line(&format!("sdf {tail}"), line_no + 1)?;
                elements
                    .iter_mut()
                    .chain(returned.iter_mut().map(|(_, e)| e))
                    .find(|e| e.id == id)
                    .ok_or_else(|| wasmtime::format_err!("line {}: el-part references unknown element {id}", line_no + 1))?
                    .part_edits
                    .push(crate::compose::PartEdit { part, edit });
            } else if line.starts_with("relkind ") {
                let d = crate::graph::Declaration::parse_record(line, line_no + 1)?;
                if kinds.iter().any(|k: &crate::graph::Declaration| k.name == d.name) {
                    bail!("line {}: `{}` declared twice", line_no + 1, d.name);
                }
                kinds.push(d);
            } else if line.starts_with("rel ") {
                let rel = Relation::parse_record(line, line_no + 1)?;
                // Its ends are recorded already: elements (but for the original a piece was cut from,
                // or an element an edit once carved, which may be gone, or the end of a declared
                // kind that stays as history), edits, water bodies.
                let history = matches!(rel.kind, Kind::DerivedFrom | Kind::CarvedInto)
                    || kinds.iter().any(|k| Some(k.name) == rel.kind.declared() && k.on_remove == crate::graph::Lasting::Stays);
                let history_from = history && matches!(rel.kind, Kind::Declared(_));
                for (end, is_to) in [(&rel.from, false), (&rel.to, true)] {
                    let there = match *end {
                        GraphNode::Element(id) => (is_to && history) || history_from || elements.iter().any(|e| e.id == id),
                        GraphNode::Edit(i) => (i as usize) < edits.len(),
                        GraphNode::Water(id) => water.iter().any(|b| b.id == id),
                        // An area's object or a character module is external to the save's element list.
                        GraphNode::Terrain | GraphNode::Player(_) | GraphNode::Object(..) | GraphNode::Character(_) => true,
                    };
                    if !there {
                        bail!("line {}: relation names {end}, not in the save", line_no + 1);
                    }
                }
                relations.push(rel);
            } else if line.starts_with("inv ") {
                let (player, mat, kg) = parse_inv_line(line, line_no + 1)?;
                if kg > 0.0 {
                    inventories.entry(player).or_default().add(mat, kg);
                }
            } else if line.starts_with("object ") {
                let o = parse_object_line(line, line_no + 1)?;
                if objects.iter().any(|x| (x.owner, x.id) == (o.owner, o.id)) {
                    bail!("line {}: object {} {} recorded twice", line_no + 1, o.owner, o.id);
                }
                objects.push(o);
            } else if line.starts_with("body ") {
                let b = parse_body_line(line, line_no + 1)?;
                if bodies.iter().any(|x: &SavedBody| x.id == b.id) {
                    bail!("line {}: body {} recorded twice", line_no + 1, b.id);
                }
                bodies.push(b);
            } else if line.starts_with("character ") {
                let c = parse_character_line(line, line_no + 1)?;
                if characters.iter().any(|x| x.player == c.player) {
                    bail!("line {}: character for @{} recorded twice", line_no + 1, c.player);
                }
                characters.push(c);
            } else {
                bail!("line {}: unknown record `{line}`", line_no + 1);
            }
        }
        version.ok_or_else(|| wasmtime::format_err!("missing `plateau-world` header"))?;
        let seed = seed.ok_or_else(|| wasmtime::format_err!("missing `seed` field"))?;
        if !any_edit_author {
            edit_authors.clear();
        }
        modules.sort();
        crate::graph::Graph::from_save(kinds.iter().copied(), relations.iter().cloned())?;
        rules.check_grants(&kinds)?;
        if let Some(n) = notices.iter().find(|n| !elements.iter().any(|e| e.id == n.id)) {
            bail!("a notice is given on element {}, not in the save", n.id);
        }
        if clock.is_none() && !lives.records.is_empty() {
            bail!("missing lifecycle clock");
        }
        let clock = clock.unwrap_or(0);
        lives.validate(clock, &elements, &returned)?;
        conditions.check(|id| elements.iter().any(|e| e.id == id))?;
        Ok(WorldSave { clock, lives, projects, conditions, held, area, seed, mode, tiles, landscape, modules, rules, water, edits, edit_authors, elements, kinds, relations, inventories, objects, characters, bodies, notices, returned, lapses, played, stakes, stood })
    }

    /// Writes the save file atomically (write temp file in same directory, then rename).
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("plateau.tmp");
        std::fs::write(&tmp, self.to_text())?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<WorldSave> {
        let text = std::fs::read_to_string(path)?;
        WorldSave::from_text(&text)
    }
}

/// An `element` record (and its `el-sdf` records), after `prefix` (`returned <player> ` for one
/// kept aside).
fn write_element_record(s: &mut String, prefix: &str, el: &PlacedElement) {
    let [px, py, pz] = el.pos;
    s.push_str(&format!(
        "{prefix}element {} {} seed {} pos {} {} {} yaw {} scale {} size {} after {}",
        el.id, el.module, el.seed, px, py, pz, el.yaw, el.scale, el.stamp_size, el.after_edits
    ));
    if let Some([qx, qy, qz, qw]) = el.rot {
        s.push_str(&format!(" rot {qx} {qy} {qz} {qw}"));
    }
    if let Some(p) = el.promoted {
        s.push_str(&format!(" promoted {p}"));
    }
    for (i, c) in el.clips.iter().enumerate() {
        let lim = el.clip_limits.get(i).copied().unwrap_or(0);
        if lim > 0 {
            s.push_str(&format!(" clip-at {} {} {} {} {lim}", c.normal[0], c.normal[1], c.normal[2], c.offset));
        } else {
            s.push_str(&format!(" clip {} {} {} {}", c.normal[0], c.normal[1], c.normal[2], c.offset));
        }
    }
    if let Some(author) = &el.author {
        s.push_str(&format!(" author {author}"));
    }
    if !el.params.is_empty() {
        s.push_str(&format!(" params {}", el.params.len()));
        for p in &el.params {
            s.push_str(&format!(" {p}"));
        }
    }
    if el.locked {
        s.push_str(" locked");
    }
    s.push('\n');
    for le in &el.local_edits {
        write_sdf_record(s, &format!("el-sdf {}", el.id), le, None);
    }
    for pe in &el.part_edits {
        write_sdf_record(s, &format!("el-part {} {}", el.id, pe.part), &pe.edit, None);
    }
}

fn parse_character_line(line: &str, line_no: usize) -> Result<SavedCharacter> {
    let tok: Vec<&str> = line.split_whitespace().collect();
    if tok.len() < 3 || tok[0] != "character" {
        bail!("line {line_no}: expected `character @<player> <module> [sha256 <hex>] [seed <n>] [params <k> ...]`, got `{line}`");
    }
    let player = tok[1]
        .strip_prefix('@')
        .filter(|p| !p.is_empty() && !p.chars().any(char::is_whitespace))
        .ok_or_else(|| wasmtime::format_err!("line {line_no}: bad character player `{}`", tok[1]))?
        .to_string();
    let module = tok[2].to_string();
    let mut sha256 = None;
    let mut seed = 0u64;
    let mut params = Vec::new();
    let mut own = None;
    let mut i = 3;
    while i < tok.len() {
        match tok[i] {
            "own" => {
                let v: f32 = tok.get(i + 1).ok_or_else(|| wasmtime::format_err!("line {line_no}: missing value after `own`"))?.parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad own height: {e}"))?;
                if !v.is_finite() || !(crate::SMALLEST..=crate::LARGEST).contains(&v) {
                    bail!("line {line_no}: own height {v} out of range");
                }
                own = Some(v);
                i += 2;
            }
            "sha256" => {
                if i + 1 >= tok.len() {
                    bail!("line {line_no}: missing hex after `sha256`");
                }
                let h = tok[i + 1];
                if h.len() != 64 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
                    bail!("line {line_no}: invalid character sha256 `{h}`");
                }
                sha256 = Some(h.to_ascii_lowercase());
                i += 2;
            }
            "seed" => {
                if i + 1 >= tok.len() {
                    bail!("line {line_no}: missing value after `seed`");
                }
                seed = tok[i + 1].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad character seed: {e}"))?;
                i += 2;
            }
            "params" => {
                if i + 1 >= tok.len() {
                    bail!("line {line_no}: missing count after `params`");
                }
                let k: usize = tok[i + 1].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad params count: {e}"))?;
                if k > crate::wasm::MOST_PARAMS || i + 2 + k > tok.len() {
                    bail!("line {line_no}: bad character params count {k}");
                }
                for j in 0..k {
                    let v: f32 = tok[i + 2 + j].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad param: {e}"))?;
                    if !v.is_finite() {
                        bail!("line {line_no}: non-finite character param");
                    }
                    params.push(v);
                }
                i += 2 + k;
            }
            other => bail!("line {line_no}: unknown character field `{other}`"),
        }
    }
    Ok(SavedCharacter { player, module, sha256, seed, params, own })
}

fn parse_stake_line(line: &str) -> Option<(String, crate::live::Stake)> {
    let mut tok = line.split_whitespace().skip(1);
    let who = tok.next()?.to_string();
    let until = match tok.next()? {
        "good" => None,
        tick => Some(tick.parse().ok()?),
    };
    let mut c = [0.0f32; 6];
    for v in &mut c {
        *v = tok.next()?.parse().ok()?;
    }
    let stake = crate::live::Stake { lo: [c[0], c[1], c[2]], hi: [c[3], c[4], c[5]], until, guests: tok.map(str::to_string).collect() };
    stake.is_sound().then_some((who, stake))
}

fn parse_stood_line(line: &str) -> Option<(String, crate::live::Stood)> {
    let tok: Vec<&str> = line.split_whitespace().collect();
    let [_, who, x, y, z, yaw, size] = tok.as_slice() else { return None };
    let stood = crate::live::Stood { feet: [x.parse().ok()?, y.parse().ok()?, z.parse().ok()?], yaw: yaw.parse().ok()?, size: size.parse().ok()? };
    stood.is_sound().then_some((who.to_string(), stood))
}

fn parse_body_line(line: &str, line_no: usize) -> Result<SavedBody> {
    let tok: Vec<&str> = line.split_whitespace().collect();
    let bad = || wasmtime::format_err!("line {line_no}: expected `body <id> vel x y z spin x y z`, got `{line}`");
    if tok.len() != 10 || tok[2] != "vel" || tok[6] != "spin" {
        return Err(bad());
    }
    let f = |i: usize| tok[i].parse::<f32>().ok().filter(|v| v.is_finite() && v.abs() <= 1e4).ok_or_else(bad);
    Ok(SavedBody { id: tok[1].parse().map_err(|_| bad())?, v: [f(3)?, f(4)?, f(5)?], w: [f(7)?, f(8)?, f(9)?] })
}

fn parse_object_line(line: &str, line_no: usize) -> Result<SavedObject> {
    let tok: Vec<&str> = line.split_whitespace().collect();
    let bad = || wasmtime::format_err!("line {line_no}: expected `object <owner> <id> pos x y z rot qx qy qz qw scale sx sy sz`, got `{line}`");
    if tok.len() != 16 || tok[3] != "pos" || tok[7] != "rot" || tok[12] != "scale" {
        return Err(bad());
    }
    let f = |i: usize| tok[i].parse::<f32>().ok().filter(|v| v.is_finite()).ok_or_else(bad);
    Ok(SavedObject {
        owner: tok[1].parse().map_err(|_| bad())?,
        id: tok[2].parse().map_err(|_| bad())?,
        pos: [f(4)?, f(5)?, f(6)?],
        rot: [f(8)?, f(9)?, f(10)?, f(11)?],
        scale: [f(13)?, f(14)?, f(15)?],
    })
}

fn parse_tile_line(line: &str, line_no: usize) -> Result<SavedTile> {
    let tok: Vec<&str> = line.split_whitespace().collect();
    if tok.len() != 6 || tok[4] != "seed" {
        bail!("line {line_no}: expected `tile <gx> <gz> <module> seed <u64>`, got `{line}`");
    }
    let gx: i32 = tok[1].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad tile gx: {e}"))?;
    let gz: i32 = tok[2].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad tile gz: {e}"))?;
    let module = tok[3].to_string();
    let seed: u64 = tok[5].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad tile seed: {e}"))?;
    Ok(SavedTile { at: [gx, gz], module, seed })
}

fn write_sdf_record(s: &mut String, prefix: &str, e: &Edit, author: Option<&str>) {
    let mat = e.material.map_or("none", Material::name);
    let [cx, cy, cz] = e.center;
    let tool = format!(" tool {}", e.tool.save_name());
    let tool = if e.mode == WorldMode::World { format!("{tool} mode world") } else { tool };
    let tool = match e.only {
        Some(m) => format!("{tool} only {}", m.names()),
        None => tool,
    };
    let tool = match e.cut {
        Some(ClipPlane { normal: [x, y, z], offset }) => format!("{tool} cut {x} {y} {z} {offset}"),
        None => tool,
    };
    let tool = match e.spare {
        Some(Spare { lo, hi }) => format!("{tool} spare {} {} {} {} {} {}", lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]),
        None => tool,
    };
    let auth = author.map_or_else(String::new, |a| format!(" author {a}"));
    match e.shape {
        Shape::Sphere { radius } => {
            s.push_str(&format!(
                "{prefix} {} sphere {} {} {} {} blend {} mat {} size {}{tool}{auth}\n",
                e.op.name(),
                cx,
                cy,
                cz,
                radius,
                e.blend,
                mat,
                e.stamp_size
            ));
        }
        Shape::Box { half: [hx, hy, hz], round } => {
            s.push_str(&format!(
                "{prefix} {} box {} {} {} {} {} {} round {} blend {} mat {} size {}{tool}{auth}\n",
                e.op.name(),
                cx,
                cy,
                cz,
                hx,
                hy,
                hz,
                round,
                e.blend,
                mat,
                e.stamp_size
            ));
        }
        Shape::Cylinder { radius, half_height, round } => {
            s.push_str(&format!(
                "{prefix} {} cyl {} {} {} {} {} round {} blend {} mat {} size {}{tool}{auth}\n",
                e.op.name(),
                cx,
                cy,
                cz,
                radius,
                half_height,
                round,
                e.blend,
                mat,
                e.stamp_size
            ));
        }
    }
}

fn parse_inv_line(line: &str, line_no: usize) -> Result<(String, Material, f32)> {
    let tok: Vec<&str> = line.split_whitespace().collect();
    if tok.len() != 4 {
        bail!("line {line_no}: expected `inv <player> <material> <kg>`, got `{line}`");
    }
    let player = tok[1].to_string();
    let mat = material_from_name(tok[2]).ok_or_else(|| wasmtime::format_err!("line {line_no}: unknown material `{}`", tok[2]))?;
    let kg: f32 = tok[3].parse().map_err(|e| wasmtime::format_err!("line {line_no}: bad inventory mass: {e}"))?;
    if !kg.is_finite() || kg < 0.0 {
        bail!("line {line_no}: inventory mass must be finite and non-negative, got {kg}");
    }
    Ok((player, mat, kg))
}

fn parse_sdf_line(line: &str, line_no: usize) -> Result<(Edit, Option<String>)> {
    let tok: Vec<&str> = line.split_whitespace().collect();
    let pf = |i: usize| -> Result<f32> {
        tok.get(i)
            .ok_or_else(|| wasmtime::format_err!("line {line_no}: unexpected end of sdf record"))?
            .parse::<f32>()
            .map_err(|e| wasmtime::format_err!("line {line_no}: bad float at token {i}: {e}"))
    };
    let expect = |i: usize, kw: &str| -> Result<()> {
        match tok.get(i) {
            Some(&s) if s == kw => Ok(()),
            other => bail!("line {line_no}: expected `{kw}` at token {i}, got {other:?}"),
        }
    };
    let op = Op::from_name(tok.get(1).copied().unwrap_or("")).ok_or_else(|| wasmtime::format_err!("line {line_no}: unknown sdf op"))?;
    let kind = tok.get(2).copied().unwrap_or("");
    let (shape, center, tail) = match kind {
        "sphere" => {
            let center = [pf(3)?, pf(4)?, pf(5)?];
            let radius = pf(6)?;
            (Shape::Sphere { radius }, center, 7)
        }
        "box" => {
            let center = [pf(3)?, pf(4)?, pf(5)?];
            let half = [pf(6)?, pf(7)?, pf(8)?];
            expect(9, "round")?;
            let round = pf(10)?;
            (Shape::Box { half, round }, center, 11)
        }
        "cyl" => {
            let center = [pf(3)?, pf(4)?, pf(5)?];
            let radius = pf(6)?;
            let half_height = pf(7)?;
            expect(8, "round")?;
            let round = pf(9)?;
            (Shape::Cylinder { radius, half_height, round }, center, 10)
        }
        _ => bail!("line {line_no}: unknown sdf shape `{kind}`"),
    };
    expect(tail, "blend")?;
    let blend = pf(tail + 1)?;
    expect(tail + 2, "mat")?;
    let mat_tok = tok.get(tail + 3).copied().ok_or_else(|| wasmtime::format_err!("line {line_no}: missing material"))?;
    let material = if mat_tok == "none" {
        None
    } else {
        Some(material_from_name(mat_tok).ok_or_else(|| wasmtime::format_err!("line {line_no}: unknown material `{mat_tok}`"))?)
    };
    expect(tail + 4, "size")?;
    let stamp_size = pf(tail + 5)?;
    let mut tool: Option<Tool> = None;
    let mut mode: Option<WorldMode> = None;
    let mut author: Option<String> = None;
    let mut only: Option<Mask> = None;
    let mut spare: Option<Spare> = None;
    let mut cut = None;
    let mut idx = tail + 6;
    while idx < tok.len() {
        match tok[idx] {
            "tool" => {
                if tool.is_some() {
                    bail!("line {line_no}: duplicate `tool` in sdf record");
                }
                let name = tok.get(idx + 1).copied().ok_or_else(|| wasmtime::format_err!("line {line_no}: missing tool name"))?;
                tool = Some(Tool::from_name(name).ok_or_else(|| wasmtime::format_err!("line {line_no}: unknown tool `{name}`"))?);
                idx += 2;
            }
            "mode" => {
                if mode.is_some() {
                    bail!("line {line_no}: duplicate `mode` in sdf record");
                }
                let name = tok.get(idx + 1).copied().ok_or_else(|| wasmtime::format_err!("line {line_no}: missing mode name"))?;
                mode = Some(WorldMode::from_name(name).ok_or_else(|| wasmtime::format_err!("line {line_no}: unknown mode `{name}`"))?);
                idx += 2;
            }
            "only" => {
                if only.is_some() {
                    bail!("line {line_no}: duplicate `only` in sdf record");
                }
                let names = tok.get(idx + 1).copied().ok_or_else(|| wasmtime::format_err!("line {line_no}: missing materials after `only`"))?;
                only = Some(Mask::from_names(names).ok_or_else(|| wasmtime::format_err!("line {line_no}: unknown material in `only {names}`"))?);
                idx += 2;
            }
            "cut" => {
                if cut.is_some() {
                    bail!("line {line_no}: duplicate cut mask");
                }
                cut = Some(ClipPlane { normal: [pf(idx + 1)?, pf(idx + 2)?, pf(idx + 3)?], offset: pf(idx + 4)? });
                idx += 5;
            }
            "spare" => {
                if spare.is_some() {
                    bail!("line {line_no}: duplicate `spare` in sdf record");
                }
                let v = (1..=6).map(|k| pf(idx + k)).collect::<Result<Vec<f32>>>()?;
                spare = Some(Spare { lo: [v[0], v[1], v[2]], hi: [v[3], v[4], v[5]] });
                idx += 7;
            }
            "author" => {
                if author.is_some() {
                    bail!("line {line_no}: duplicate `author` in sdf record");
                }
                let a = tok.get(idx + 1).copied().ok_or_else(|| wasmtime::format_err!("line {line_no}: missing author"))?;
                author = Some(a.to_string());
                idx += 2;
            }
            other => bail!("line {line_no}: trailing token `{other}` in sdf record"),
        }
    }
    Ok((Edit { op, shape, center, blend, material, stamp_size, tool: tool.unwrap_or(Tool::All), mode: mode.unwrap_or_default(), only, spare, cut }, author))
}

fn parse_element_line(line: &str, line_no: usize) -> Result<PlacedElement> {
    let tok: Vec<&str> = line.split_whitespace().collect();
    if tok.len() < 17 {
        bail!("line {line_no}: expected at least 17 tokens in element record, got {}", tok.len());
    }
    let expect = |i: usize, kw: &str| -> Result<()> {
        match tok.get(i) {
            Some(&s) if s == kw => Ok(()),
            other => bail!("line {line_no}: expected `{kw}` at token {i}, got {other:?}"),
        }
    };
    let pf = |i: usize| -> Result<f32> {
        tok.get(i)
            .ok_or_else(|| wasmtime::format_err!("line {line_no}: unexpected end of element record at token {i}"))?
            .parse::<f32>()
            .map_err(|e| wasmtime::format_err!("line {line_no}: bad float at token {i}: {e}"))
    };
    let id = tok[1].parse::<u32>().map_err(|e| wasmtime::format_err!("line {line_no}: bad element id: {e}"))?;
    let module = tok[2].to_string();
    expect(3, "seed")?;
    let seed = tok[4].parse::<u64>().map_err(|e| wasmtime::format_err!("line {line_no}: bad element seed: {e}"))?;
    expect(5, "pos")?;
    let pos = [pf(6)?, pf(7)?, pf(8)?];
    expect(9, "yaw")?;
    let yaw = pf(10)?;
    expect(11, "scale")?;
    let scale = pf(12)?;
    expect(13, "size")?;
    let stamp_size = pf(14)?;
    expect(15, "after")?;
    let after_edits = tok[16].parse::<usize>().map_err(|e| wasmtime::format_err!("line {line_no}: bad after_edits: {e}"))?;

    let mut rot = None;
    let mut promoted = None;
    let mut clips = Vec::new();
    let mut clip_limits = Vec::new();
    let mut author = None;
    let mut params = Vec::new();
    let mut locked = false;
    let mut idx = 17;
    while idx < tok.len() {
        match tok[idx] {
            "rot" => {
                rot = Some([pf(idx + 1)?, pf(idx + 2)?, pf(idx + 3)?, pf(idx + 4)?]);
                idx += 5;
            }
            "promoted" => {
                let p = tok
                    .get(idx + 1)
                    .ok_or_else(|| wasmtime::format_err!("line {line_no}: missing promoted index"))?
                    .parse::<usize>()
                    .map_err(|e| wasmtime::format_err!("line {line_no}: bad promoted index: {e}"))?;
                promoted = Some(p);
                idx += 2;
            }
            "clip" => {
                let normal = [pf(idx + 1)?, pf(idx + 2)?, pf(idx + 3)?];
                let offset = pf(idx + 4)?;
                clips.push(ClipPlane { normal, offset });
                if !clip_limits.is_empty() {
                    clip_limits.push(0);
                }
                idx += 5;
            }
            "clip-at" => {
                let normal = [pf(idx + 1)?, pf(idx + 2)?, pf(idx + 3)?];
                let offset = pf(idx + 4)?;
                let lim = tok
                    .get(idx + 5)
                    .ok_or_else(|| wasmtime::format_err!("line {line_no}: missing clip-at limit"))?
                    .parse::<u32>()
                    .map_err(|e| wasmtime::format_err!("line {line_no}: bad clip-at limit: {e}"))?;
                if lim == 0 {
                    bail!("line {line_no}: clip-at limit must be nonzero");
                }
                clip_limits.resize(clips.len(), 0);
                clips.push(ClipPlane { normal, offset });
                clip_limits.push(lim);
                idx += 6;
            }
            "locked" => {
                locked = true;
                idx += 1;
            }
            "author" => {
                let a = tok.get(idx + 1).ok_or_else(|| wasmtime::format_err!("line {line_no}: missing element author"))?;
                author = Some((*a).to_string());
                idx += 2;
            }
            "params" => {
                if !params.is_empty() {
                    bail!("line {line_no}: duplicate `params` in element record");
                }
                let n = tok
                    .get(idx + 1)
                    .ok_or_else(|| wasmtime::format_err!("line {line_no}: missing params count"))?
                    .parse::<usize>()
                    .map_err(|e| wasmtime::format_err!("line {line_no}: bad params count: {e}"))?;
                if n == 0 || n > crate::wasm::MOST_PARAMS {
                    bail!("line {line_no}: an element has 1 to {} params, not {n}", crate::wasm::MOST_PARAMS);
                }
                params = (0..n).map(|k| pf(idx + 2 + k)).collect::<Result<_>>()?;
                idx += 2 + n;
            }
            other => bail!("line {line_no}: unknown element field `{other}`"),
        }
    }
    Ok(PlacedElement { id, module, seed, pos, yaw, rot, scale, stamp_size, after_edits, promoted, clips, clip_limits, local_edits: Vec::new(), part_edits: Vec::new(), author, params, locked })
}

fn material_from_name(name: &str) -> Option<Material> {
    Material::ALL.into_iter().find(|m| m.name() == name)
}

use crate::math::{abs_f32, max_f32, min_f32, point_to_aabb_distance, smooth_cut, smooth_union};

