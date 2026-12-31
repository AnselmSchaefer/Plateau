//! Deterministic procedural `Scene` cutting, watertight cross-section capping, and scale-aware
//! object physics / carry limits (Step 8c; AGENTS.md §1.3 & §2).
//!
//! Works generically on **any** un-promoted procedural `Scene` `.wasm` element (`tree`, `bridge`,
//! `lantern`, or future Claude-made elements) with zero prefab enums and zero WIT changes:
//! - Exact deterministic Sutherland–Hodgman triangle-plane clipping in element-local space.
//! - Watertight 2D boundary-loop chaining + ear-clipping cross-section caps so cut pieces look
//!   solid and remain watertight for lazy Scene → SDF promotion (`MeshSdf`).
//! - Deterministic physical volume, mass, span, and rooting derived from solid mesh triangles and
//!   engine material densities, scaled against `player.size` (`tiny` to `person`).

use std::collections::BTreeMap;

use wasmtime::bail;

use crate::compose::PlacementTransform;
use crate::edit::{Edit, Op, Shape};
use crate::physics::{Tool, material_props};
use crate::{Instance, Material, MeshData, Result, Scene, Vertex};

use crate::math::PERSON_HEIGHT;

/// An element-local half-space plane keeping points with `dot(normal, p) >= offset`.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ClipPlane {
    pub normal: [f32; 3],
    pub offset: f32,
}

impl ClipPlane {
    pub fn new(normal: [f32; 3], offset: f32) -> ClipPlane {
        let l = len3(normal);
        let n = if l > 1e-8 { [normal[0] / l, normal[1] / l, normal[2] / l] } else { [0.0, 1.0, 0.0] };
        ClipPlane { normal: n, offset }
    }

    /// Returns the complementary half-space keeping `dot(normal, p) <= offset`.
    pub fn flipped(self) -> ClipPlane {
        ClipPlane { normal: [-self.normal[0], -self.normal[1], -self.normal[2]], offset: -self.offset }
    }

    pub fn validate(&self) -> Result<()> {
        if !self.normal.iter().all(|c| c.is_finite()) || !self.offset.is_finite() {
            bail!("clip plane must be finite, got {:?}", self);
        }
        let l = len3(self.normal);
        if !(0.95..=1.05).contains(&l) {
            bail!("clip plane normal must be unit length, got length {l}");
        }
        Ok(())
    }

    /// Bit-exact cache key (canonicalizing `-0.0` to `+0.0`).
    pub fn key_bits(self) -> [u32; 4] {
        let norm_zero = |x: f32| if x == 0.0 { 0.0f32.to_bits() } else { x.to_bits() };
        [norm_zero(self.normal[0]), norm_zero(self.normal[1]), norm_zero(self.normal[2]), norm_zero(self.offset)]
    }
}

/// Physical density (kg/m³) per engine material for scale-aware carry/cut checks.
pub fn material_density(mat: Material) -> f32 {
    material_props(mat).density_kg_m3
}

/// Fresh-cut interior RGB tint multiplier so chopped wood/stone faces look distinct and natural.
pub(crate) fn cut_face_tint(mat: Material) -> [u8; 3] {
    match mat {
        Material::Wood => [248, 228, 192],
        Material::Stone => [216, 212, 206],
        Material::Soil | Material::Mud => [196, 178, 160],
        Material::Sand => [240, 230, 205],
        Material::Grass | Material::Leaf | Material::Moss => [210, 232, 180],
        Material::Water => [220, 238, 248],
        Material::Cloud => [244, 246, 250],
        Material::Mist => [232, 236, 240],
    }
}

/// Deterministic physical summary of a clipped `Scene` element at a given `scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectPhysics {
    /// Tight element-local AABB of the element's solid geometry (or all geometry if none is solid).
    pub local_lo: [f32; 3],
    pub local_hi: [f32; 3],
    /// Local geometric center of `local_lo..local_hi`.
    pub local_center: [f32; 3],
    /// Element-local solid volume in cubic metres (at `scale = 1.0`).
    pub local_volume_m3: f32,
    /// World-space mass in kg (`local_mass_kg * scale^3`).
    pub world_mass_kg: f32,
    /// Longest world-space axis span of the element in metres.
    pub world_span: f32,
    /// True if solid geometry still extends deeply below `y = 0` (`local_lo[1] < -0.15`), indicating
    /// roots or a sunk foundation anchored into the ground.
    pub rooted: bool,
    /// Number of solid triangles remaining.
    pub solid_triangles: usize,
    /// Dominant solid material (by geometric volume) for tool-interaction and buoyancy physics.
    pub dominant_material: Material,
    /// Bitmask of all `Material` variants present in the object's solid geometry.
    pub material_mask: u16,
}

/// What a scene's solids weigh at `scale`, by what they are of: as `ObjectPhysics::compute` weighs
/// them, mesh by mesh.
pub fn mass_by_material(scene: &Scene, scale: f32) -> Vec<(Material, f32)> {
    let mut out: Vec<(Material, f32)> = Vec::new();
    for inst in &scene.instances {
        let Some(mesh) = scene.meshes.get(inst.mesh as usize).filter(|m| inst.solid && !m.indices.is_empty()) else { continue };
        for m in Material::ALL {
            // The mesh with only the triangles of this material, closed or not: each a wedge to the origin.
            let of = |tri: &[u32; 3]| mesh.vertices[tri[0] as usize].material == m;
            let indices: Vec<u32> = mesh.indices.as_chunks::<3>().0.iter().filter(|t| of(t)).flatten().copied().collect();
            if indices.is_empty() {
                continue;
            }
            let part = crate::MeshData { vertices: mesh.vertices.clone(), indices, fastened: Vec::new() };
            let alone = Scene { meshes: vec![part], instances: vec![crate::Instance { mesh: 0, ..*inst }], lights: Vec::new() };
            let kg = ObjectPhysics::compute(&alone, scale).world_mass_kg;
            match out.iter_mut().find(|(o, _)| *o == m) {
                Some((_, sum)) => *sum += kg,
                None => out.push((m, kg)),
            }
        }
    }
    out
}

impl ObjectPhysics {
    /// Computes deterministic physical properties from a (possibly clipped) element-local `Scene`
    /// and its uniform world placement `scale`.
    pub fn compute(scene: &Scene, scale: f32) -> ObjectPhysics {
        let has_solid = scene.instances.iter().any(|inst| {
            inst.solid && scene.meshes.get(inst.mesh as usize).is_some_and(|m| !m.indices.is_empty())
        });
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        let mut total_vol = 0.0f32;
        let mut total_mass_unit = 0.0f32;
        let mut solid_triangles = 0usize;
        let mut mat_vol = [0.0f32; Material::ALL.len()];
        let mut material_mask = 0u16;

        for inst in &scene.instances {
            if has_solid && !inst.solid {
                continue;
            }
            let Some(mesh) = scene.meshes.get(inst.mesh as usize) else { continue };
            if mesh.vertices.is_empty() || mesh.indices.is_empty() {
                continue;
            }
            let mut mlo = [f32::INFINITY; 3];
            let mut mhi = [f32::NEG_INFINITY; 3];
            let mut signed_vol = 0.0f32;
            let mut weighted_vol = 0.0f32;
            let mut dominant_mat = Material::Wood;
            let mut tri_count = 0usize;

            let sc = inst.scale;
            let inv_sc = [
                if abs_f32(sc[0]) > 1e-5 { 1.0 / sc[0] } else { 1.0 },
                if abs_f32(sc[1]) > 1e-5 { 1.0 / sc[1] } else { 1.0 },
                if abs_f32(sc[2]) > 1e-5 { 1.0 / sc[2] } else { 1.0 },
            ];
            let xform_p = |p: [f32; 3]| {
                let r = quat_rotate(inst.rot, [p[0] * sc[0], p[1] * sc[1], p[2] * sc[2]]);
                [inst.pos[0] + r[0], inst.pos[1] + r[1], inst.pos[2] + r[2]]
            };
            let xform_n = |n: [f32; 3]| quat_rotate(inst.rot, [n[0] * inv_sc[0], n[1] * inv_sc[1], n[2] * inv_sc[2]]);

            for tri in mesh.indices.as_chunks::<3>().0 {
                let va = &mesh.vertices[tri[0] as usize];
                let vb = &mesh.vertices[tri[1] as usize];
                let vc = &mesh.vertices[tri[2] as usize];
                let a = xform_p(va.pos);
                let b = xform_p(vb.pos);
                let c = xform_p(vc.pos);
                for p in [a, b, c] {
                    for axis in 0..3 {
                        lo[axis] = min_f32(lo[axis], p[axis]);
                        hi[axis] = max_f32(hi[axis], p[axis]);
                        mlo[axis] = min_f32(mlo[axis], p[axis]);
                        mhi[axis] = max_f32(mhi[axis], p[axis]);
                    }
                }
                let g = cross3(sub3(b, a), sub3(c, a));
                let na = xform_n(va.normal);
                let nb = xform_n(vb.normal);
                let nc = xform_n(vc.normal);
                let vn = [na[0] + nb[0] + nc[0], na[1] + nb[1] + nc[1], na[2] + nb[2] + nc[2]];
                // Align signed tetrahedron volume to outward vertex normals so MeshBuilder
                // primitives always contribute positive volume.
                let v6 = if dot3(g, vn) < 0.0 {
                    dot3(a, cross3(c, b))
                } else {
                    dot3(a, cross3(b, c))
                };
                let dv = v6 * (1.0 / 6.0);
                signed_vol += dv;
                weighted_vol += dv * material_density(va.material);
                let mi = va.material as usize;
                if mi < mat_vol.len() {
                    mat_vol[mi] += abs_f32(dv);
                    material_mask |= 1u16 << mi;
                }
                dominant_mat = va.material;
                tri_count += 1;
            }
            if inst.solid {
                solid_triangles += tri_count;
            }
            let vol = abs_f32(signed_vol);
            // What encloses less than a cubic centimetre is weighed by its volume if it encloses it:
            // a sheet or a ribbon, which encloses none, by the box about it.
            if vol > 1e-6 || (vol > 0.0 && encloses(mesh)) {
                total_vol += vol;
                total_mass_unit += abs_f32(weighted_vol);
            } else if tri_count > 0 {
                let aabb_v = max_f32(mhi[0] - mlo[0], 0.02) * max_f32(mhi[1] - mlo[1], 0.02) * max_f32(mhi[2] - mlo[2], 0.02) * 0.15;
                total_vol += aabb_v;
                total_mass_unit += aabb_v * material_density(dominant_mat);
                let mi = dominant_mat as usize;
                if mi < mat_vol.len() {
                    mat_vol[mi] += aabb_v;
                    material_mask |= 1u16 << mi;
                }
            }
        }

        if !lo[0].is_finite() {
            lo = [0.0; 3];
            hi = [0.0; 3];
        }
        let mut dominant_material = Material::Wood;
        let mut best_mv = -1.0f32;
        for &m in &Material::ALL {
            let v = mat_vol[m as usize];
            if v > best_mv {
                best_mv = v;
                dominant_material = m;
            }
        }
        let local_center = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
        let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        let local_span = max_f32(ext[0], max_f32(ext[1], ext[2]));
        let s3 = scale * scale * scale;
        ObjectPhysics {
            local_lo: lo,
            local_hi: hi,
            local_center,
            local_volume_m3: total_vol,
            world_mass_kg: total_mass_unit * s3,
            world_span: local_span * scale,
            rooted: lo[1] < -0.15,
            solid_triangles,
            dominant_material,
            material_mask,
        }
    }

    /// Computes the world-space vertical bounds `(min_y, max_y)` of this object's local AABB
    /// rotated by unit quaternion `rot` and scaled by `scale` around `pos = [0, 0, 0]`.
    pub fn rotated_y_extents(&self, rot: [f32; 4], scale: f32) -> (f32, f32) {
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for sx in [self.local_lo[0], self.local_hi[0]] {
            for sy in [self.local_lo[1], self.local_hi[1]] {
                for sz in [self.local_lo[2], self.local_hi[2]] {
                    let p = quat_rotate(rot, [sx * scale, sy * scale, sz * scale]);
                    min_y = min_f32(min_y, p[1]);
                    max_y = max_f32(max_y, p[1]);
                }
            }
        }
        (min_y, max_y)
    }

    /// This and `other`, both of one element at `scale`, as one.
    pub(crate) fn with(self, other: &ObjectPhysics, scale: f32) -> ObjectPhysics {
        let local_lo = [0, 1, 2].map(|a| min_f32(self.local_lo[a], other.local_lo[a]));
        let local_hi = [0, 1, 2].map(|a| max_f32(self.local_hi[a], other.local_hi[a]));
        ObjectPhysics {
            local_lo,
            local_hi,
            local_center: [0, 1, 2].map(|a| (local_lo[a] + local_hi[a]) * 0.5),
            local_volume_m3: self.local_volume_m3 + other.local_volume_m3,
            world_mass_kg: self.world_mass_kg + other.world_mass_kg,
            world_span: (0..3).map(|a| local_hi[a] - local_lo[a]).fold(0.0, max_f32) * scale,
            ..self
        }
    }

    /// World-space bounding radius around `local_center` scaled by `scale`.
    pub fn world_radius(&self, scale: f32) -> f32 {
        let hx = (self.local_hi[0] - self.local_lo[0]) * 0.5 * scale;
        let hy = (self.local_hi[1] - self.local_lo[1]) * 0.5 * scale;
        let hz = (self.local_hi[2] - self.local_lo[2]) * 0.5 * scale;
        (hx * hx + hy * hy + hz * hz).sqrt()
    }

    /// Recomputes deterministic physical properties for a promoted/carved/masked element from its
    /// clipped mesh `base` physics, its exact local `MeshSdf`, and its element-local `edits`.
    /// Preserves exact mesh calibration when no material is removed, and avoids double-counting
    /// mass or displacement when mask boxes or carves remove material from a piece (I3).
    pub fn compute_edited(base: ObjectPhysics, sdf: &crate::mesh_sdf::MeshSdf, edits: &[Edit], scale: f32) -> ObjectPhysics {
        if edits.is_empty() {
            return base;
        }
        let mut box_lo = base.local_lo;
        let mut box_hi = base.local_hi;
        for e in edits {
            if e.op == Op::Add {
                let (elo, ehi) = e.influence_bounds();
                for a in 0..3 {
                    box_lo[a] = min_f32(box_lo[a], elo[a]);
                    box_hi[a] = max_f32(box_hi[a], ehi[a]);
                }
            }
        }
        let add_boxes: Vec<([f32; 3], [f32; 3])> = edits.iter().filter(|e| e.op == Op::Add).map(|e| e.influence_bounds()).collect();
        let Some(all) = Counted::over(box_lo, box_hi, &base, sdf, edits, &add_boxes) else {
            return base;
        };
        // A piece masked out of something larger is looked at by itself, in cells of its own size: in the
        // whole's, a twig sawn off a tree was between them and weighed nothing.
        let (tight_lo, tight_hi) = left_by(edits, box_lo, box_hi);
        let kept = if (tight_lo, tight_hi) == (box_lo, box_hi) { all } else { Counted::over(tight_lo, tight_hi, &base, sdf, edits, &add_boxes).unwrap_or(all) };
        let Counted { cell_vol, added: added_cells, added_mass: added_mass_unit, lo: elo, hi: ehi, materials: mat_mask, .. } = kept;
        let [(mass, all_mass), (volume, all_volume)] = sdf.left_by(edits, (tight_lo, tight_hi));
        let ratio = |left: f32, all: f32| if all > 0.0 { left / all } else { 1.0 };
        if mass == all_mass && volume == all_volume && added_cells == 0 {
            return base;
        }
        if volume == 0.0 && all_volume > 0.0 && added_cells == 0 {
            return ObjectPhysics {
                local_volume_m3: 0.0,
                world_mass_kg: 0.0,
                ..base
            };
        }
        let s3 = scale * scale * scale;
        let local_volume_m3 = base.local_volume_m3 * ratio(volume, all_volume) + added_cells as f32 * cell_vol;
        let world_mass_kg = base.world_mass_kg * ratio(mass, all_mass) + added_mass_unit * s3;
        // Tight surviving voxel bounds (each cell already spans `±0.5 * cell` around its center), and
        // what of the surface goes on beyond them: a bough's thin end lies between the cells, and what
        // is outside the bounds is taken for nowhere (hand test, G72: both pieces of a cut kept it).
        // Clamped to `box_lo..box_hi`. `rooted` stays from the clipped mesh; `roots_hold` +
        // `Uprooted` tracks whether a promoted/masked piece's roots still reach terrain.
        let (elo, ehi) = reached_by_surface(sdf, edits, (tight_lo, tight_hi), (elo, ehi), 0.125 * all.cell);
        let local_lo = [0, 1, 2].map(|a| max_f32(elo[a], box_lo[a]));
        let local_hi = [0, 1, 2].map(|a| min_f32(ehi[a], box_hi[a]));
        let local_lo = [0, 1, 2].map(|a| min_f32(local_lo[a], local_hi[a]));
        let local_center = [(local_lo[0] + local_hi[0]) * 0.5, (local_lo[1] + local_hi[1]) * 0.5, (local_lo[2] + local_hi[2]) * 0.5];
        let ext = [local_hi[0] - local_lo[0], local_hi[1] - local_lo[1], local_hi[2] - local_lo[2]];
        let local_span = max_f32(ext[0], max_f32(ext[1], ext[2]));
        ObjectPhysics {
            local_lo,
            local_hi,
            local_center,
            local_volume_m3,
            world_mass_kg,
            world_span: local_span * scale,
            rooted: base.rooted,
            solid_triangles: base.solid_triangles,
            dominant_material: base.dominant_material,
            material_mask: mat_mask,
        }
    }
}

/// Cells of a solid counted (`ObjectPhysics::compute_edited`): a cell's side and volume, how many the
/// edits add to it and what those weigh, and about all that is left of it with them.
#[derive(Clone, Copy)]
struct Counted {
    cell: f32,
    cell_vol: f32,
    added: u32,
    added_mass: f32,
    lo: [f32; 3],
    hi: [f32; 3],
    materials: u16,
}

/// The box `lo` to `hi` less what whole boxes carve off its sides.
fn left_by(edits: &[Edit], mut lo: [f32; 3], mut hi: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    if edits.iter().any(|e| e.op == Op::Add) {
        return (lo, hi);
    }
    for _ in 0..3 {
        for e in edits.iter().filter(|e| matches!(e.shape, Shape::Box { round: 0.0, .. }) && e.spare.is_none() && e.only.is_none()) {
            let whole = e.cut.is_none_or(|c| (0..3).map(|a| c.normal[a] * if c.normal[a] > 0.0 { hi[a] } else { lo[a] }).sum::<f32>() < c.offset);
            let (a, b) = e.bounds();
            for k in 0..3 {
                if !whole || (0..3).any(|j| j != k && !(a[j] <= lo[j] && b[j] >= hi[j])) {
                    continue;
                }
                if a[k] <= lo[k] && b[k] > lo[k] {
                    lo[k] = b[k];
                }
                if b[k] >= hi[k] && a[k] < hi[k] {
                    hi[k] = a[k];
                }
                if lo[k] >= hi[k] {
                    return (lo, lo);
                }
            }
        }
    }
    (lo, hi)
}

/// The box `lo` to `hi` grown to hold all that `edits` leave of the surface of `sdf`, which is within
/// `among`: to no more than `fine` beyond it.
fn reached_by_surface(sdf: &crate::mesh_sdf::MeshSdf, edits: &[Edit], among: ([f32; 3], [f32; 3]), (mut lo, mut hi): ([f32; 3], [f32; 3]), fine: f32) -> ([f32; 3], [f32; 3]) {
    let mut asked: Vec<([[f32; 3]; 3], Material)> = Vec::new();
    for tri in sdf.triangles() {
        asked.push(tri);
        while let Some((t, of)) = asked.pop() {
            let least = [0, 1, 2].map(|a| min_f32(t[0][a], min_f32(t[1][a], t[2][a])));
            let most = [0, 1, 2].map(|a| max_f32(t[0][a], max_f32(t[1][a], t[2][a])));
            if (0..3).all(|a| least[a] >= lo[a] && most[a] <= hi[a]) || (0..3).any(|a| most[a] < among.0[a] || least[a] > among.1[a]) {
                continue;
            }
            let mid = [0, 1, 2].map(|a| 0.5 * (least[a] + most[a]));
            let reach = 0.5 * len3(sub3(most, least));
            // No distance is too long: farther from what is left than its own corners, it is all gone.
            if edits.iter().fold(crate::Answer::new(0.0, of), |a, e| e.apply(mid, a)).distance > reach {
                continue;
            }
            if 2.0 * reach <= fine {
                for a in 0..3 {
                    (lo[a], hi[a]) = (min_f32(lo[a], least[a]), max_f32(hi[a], most[a]));
                }
                continue;
            }
            // Halved across its longest side.
            let side = |k: usize| len3(sub3(t[(k + 1) % 3], t[k]));
            let k = (0..3).fold(0, |b, k| if side(k) > side(b) { k } else { b });
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let m = [0, 1, 2].map(|i| 0.5 * (a[i] + b[i]));
            asked.extend([([a, m, c], of), ([m, b, c], of)]);
        }
    }
    (lo, hi)
}

impl Counted {
    fn over(box_lo: [f32; 3], box_hi: [f32; 3], base: &ObjectPhysics, sdf: &crate::mesh_sdf::MeshSdf, edits: &[Edit], add_boxes: &[([f32; 3], [f32; 3])]) -> Option<Counted> {
        let grid = crate::support::Grid::over(box_lo, box_hi, 32)?;
        let cell = grid.cell;
        let cell_vol = cell * cell * cell;
        let mut added_cells = 0u32;
        let mut added_mass_unit = 0.0f32;
        let mut elo = [f32::INFINITY; 3];
        let mut ehi = [f32::NEG_INFINITY; 3];
        let mut mat_mask = base.material_mask;

        // Hierarchical 4x4x4 block skip for speed without losing determinism.
        const BLOCK: usize = 4;
        let block_reach = 0.866_025_4 * (BLOCK as f32) * cell;
        for bz in (0..grid.dims[2]).step_by(BLOCK) {
            let z_end = (bz + BLOCK).min(grid.dims[2]);
            for by in (0..grid.dims[1]).step_by(BLOCK) {
                let y_end = (by + BLOCK).min(grid.dims[1]);
                for bx in (0..grid.dims[0]).step_by(BLOCK) {
                    let x_end = (bx + BLOCK).min(grid.dims[0]);
                    let mid = [
                        grid.lo[0] + (bx + x_end) as f32 * 0.5 * cell,
                        grid.lo[1] + (by + y_end) as f32 * 0.5 * cell,
                        grid.lo[2] + (bz + z_end) as f32 * 0.5 * cell,
                    ];
                    let blo = [grid.lo[0] + bx as f32 * cell, grid.lo[1] + by as f32 * cell, grid.lo[2] + bz as f32 * cell];
                    let bhi = [grid.lo[0] + x_end as f32 * cell, grid.lo[1] + y_end as f32 * cell, grid.lo[2] + z_end as f32 * cell];
                    let near_add = add_boxes.iter().any(|(alo, ahi)| (0..3).all(|a| ahi[a] >= blo[a] && alo[a] <= bhi[a]));
                    if !near_add {
                        if let Some(a) = sdf.sample(mid, block_reach + cell) {
                            if a.distance > block_reach {
                                continue;
                            }
                        } else {
                            continue;
                        }
                    }
                    for z in bz..z_end {
                        let pz = grid.lo[2] + (z as f32 + 0.5) * cell;
                        for y in by..y_end {
                            let py = grid.lo[1] + (y as f32 + 0.5) * cell;
                            for x in bx..x_end {
                                let p = [grid.lo[0] + (x as f32 + 0.5) * cell, py, pz];
                                let base_ans = sdf.sample(p, f32::INFINITY).unwrap_or_else(|| crate::Answer::new(1e9, base.dominant_material));
                                let base_in = base_ans.distance <= 0.0 && base_ans.material.is_solid();
                                let edit_ans = edits.iter().fold(base_ans, |a, e| e.apply(p, a));
                                let edit_in = edit_ans.distance <= 0.0 && edit_ans.material.is_solid();
                                if edit_in && !base_in {
                                    added_cells += 1;
                                    added_mass_unit += cell_vol * material_density(edit_ans.material);
                                    let mi = edit_ans.material as usize;
                                    if mi < Material::ALL.len() {
                                        mat_mask |= 1u16 << mi;
                                    }
                                }
                                if edit_in {
                                    for a in 0..3 {
                                        elo[a] = min_f32(elo[a], p[a] - 0.5 * cell);
                                        ehi[a] = max_f32(ehi[a], p[a] + 0.5 * cell);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Some(Counted { cell, cell_vol, added: added_cells, added_mass: added_mass_unit, lo: elo, hi: ehi, materials: mat_mask })
    }
}

/// Outcome of checking whether a player of `player_size` can pick up & carry an element.
#[derive(Clone, Debug, PartialEq)]
pub enum CarryDecision {
    /// Allowed; `speed_factor` in `(0.6..=1.0]` scales walk/run pace for weighty heft.
    Allowed { speed_factor: f32 },
    /// Refused with a concise player-facing reason.
    Blocked(String),
}

impl CarryDecision {
    pub fn is_allowed(&self) -> bool {
        matches!(self, CarryDecision::Allowed { .. })
    }

    pub fn speed_factor(&self) -> f32 {
        match *self {
            CarryDecision::Allowed { speed_factor } => speed_factor,
            CarryDecision::Blocked(_) => 1.0,
        }
    }
}

/// Maximum mass (kg) a player of height `player_size` can carry.
/// Scales with `size^3` so every size experiences identical physics on scale-matched objects.
pub fn max_carry_mass_kg(player_size: f32) -> f32 {
    let r = max_f32(player_size / PERSON_HEIGHT, 1e-4);
    1400.0 * r * r * r
}

/// Maximum object span (metres) a player of height `player_size` can carry.
pub fn max_carry_span(player_size: f32) -> f32 {
    let r = max_f32(player_size / PERSON_HEIGHT, 1e-4);
    8.5 * r
}

/// Formats a physical mass nicely across milligram, gram, kilogram, and tonne scales.
pub fn format_mass(kg: f32) -> String {
    if kg < 0.001 {
        format!("{:.1} mg", kg * 1_000_000.0)
    } else if kg < 1.0 {
        format!("{:.1} g", kg * 1000.0)
    } else if kg < 1000.0 {
        format!("{:.0} kg", kg)
    } else {
        format!("{:.1} t", kg / 1000.0)
    }
}

/// Checks whether a player of height `player_size` can pick up and carry this element.
/// Native SDF landforms (`is_sdf == true`) are part of the terrain; discrete procedural `Scene`
/// elements (including ones with carved local tunnels) remain portable within weight/rooting limits.
pub fn check_carry(phys: &ObjectPhysics, is_sdf: bool, player_size: f32) -> CarryDecision {
    check_carry_with_load(phys, is_sdf, player_size, 0.0)
}

/// Checks whether a player of height `player_size` who already carries `extra_mass_kg` of bulk
/// materials in their pack can pick up and carry this element (`WORLD_PLAN.md`, phase H).
pub fn check_carry_with_load(phys: &ObjectPhysics, is_sdf: bool, player_size: f32, extra_mass_kg: f32) -> CarryDecision {
    check_carry_with_strength(phys, is_sdf, player_size, max_carry_mass_kg(player_size), extra_mass_kg)
}

/// Checks whether a player with explicit carry capacity `max_mass_kg` (e.g. from a character
/// module's `capabilities.strength`) can pick up and carry this element (`WORLD_PLAN.md`, phase L).
pub fn check_carry_with_strength(
    phys: &ObjectPhysics,
    is_sdf: bool,
    player_size: f32,
    max_mass_kg: f32,
    extra_mass_kg: f32,
) -> CarryDecision {
    if is_sdf {
        return CarryDecision::Blocked("Rooted in terrain — sculpt with B".into());
    }
    let max_mass = max_f32(max_mass_kg, 0.0);
    let max_span = max_carry_span(player_size);
    let extra = max_f32(extra_mass_kg, 0.0);
    let total_mass = phys.world_mass_kg + extra;
    if total_mass > max_mass || phys.world_span > max_span {
        if extra > 0.0 && phys.world_mass_kg <= max_mass && phys.world_span <= max_span {
            return CarryDecision::Blocked(format!(
                "Too heavy with pack ({} + {} pack = {} > {}) — place material or grow larger",
                format_mass(phys.world_mass_kg),
                format_mass(extra),
                format_mass(total_mass),
                format_mass(max_mass)
            ));
        }
        return CarryDecision::Blocked(format!(
            "Too heavy ({} > {}) — need more strength or chop smaller (K)",
            format_mass(total_mass),
            format_mass(max_mass)
        ));
    }
    let uproot = max_mass * (260.0 / 1400.0);
    if phys.rooted && phys.world_mass_kg > uproot {
        return CarryDecision::Blocked("Rooted in the ground — press K to chop free (or grow stronger)".into());
    }
    let load = clamp_f32(total_mass / max_f32(max_mass, 1e-9), 0.0, 1.0);
    let speed_factor = 1.0 - 0.36 * load;
    CarryDecision::Allowed { speed_factor }
}

/// Checks whether a player of height `player_size` can chop/cut this element (workshop/any tool).
/// Native SDF landforms (`is_sdf == true`) are carved with `B`; discrete `Scene` elements
/// (including lazily promoted ones with carved tunnels) can be chopped cleanly at scale.
pub fn check_cut(phys: &ObjectPhysics, is_sdf: bool, player_size: f32) -> std::result::Result<(), String> {
    check_cut_with_tool(phys, is_sdf, player_size, Tool::All, None)
}

/// Checks whether a player of height `player_size` wielding `tool` can cut this element at
/// `hit_material` (falling back to `phys.dominant_material`), enforcing both material-tool rules
/// (e.g. a Saw cuts wood but refuses Stone) and scale limits.
pub fn check_cut_with_tool(
    phys: &ObjectPhysics,
    is_sdf: bool,
    player_size: f32,
    tool: Tool,
    hit_material: Option<Material>,
) -> std::result::Result<(), String> {
    if is_sdf {
        return Err("Terrain landform — carve with B".into());
    }
    let target_mat = hit_material.unwrap_or(phys.dominant_material);
    tool.can_cut(target_mat)?;
    let r = max_f32(player_size / PERSON_HEIGHT, 1e-4);
    let max_cut_mass = 5000.0 * r * r * r;
    let max_cut_span = 14.0 * r;
    if phys.world_mass_kg > max_cut_mass || phys.world_span > max_cut_span {
        return Err(format!(
            "Too massive to chop at this size ({}) — grow larger or carve with B",
            format_mass(phys.world_mass_kg)
        ));
    }
    if phys.world_span < player_size * 0.12 {
        return Err("Too small to chop cleanly — shrink down first".into());
    }
    Ok(())
}

fn transform_spare(sp: crate::edit::Spare, f: impl Fn([f32; 3]) -> [f32; 3]) -> crate::edit::Spare {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for mask in 0..8usize {
        let corner = [
            if mask & 1 == 0 { sp.lo[0] } else { sp.hi[0] },
            if mask & 2 == 0 { sp.lo[1] } else { sp.hi[1] },
            if mask & 4 == 0 { sp.lo[2] } else { sp.hi[2] },
        ];
        let c = f(corner);
        for a in 0..3 {
            lo[a] = min_f32(lo[a], c[a]);
            hi[a] = max_f32(hi[a], c[a]);
        }
    }
    crate::edit::Spare { lo, hi }
}

/// Converts a world-space SDF `Edit` into an element's local coordinate frame so carved tunnels
/// and notches travel and rotate with the element when it is chopped, toppled, or carried. One that
/// takes only some materials (`Edit::only`) shapes only things that are all of those where it
/// reaches, so on a thing it is a carve like any.
pub fn world_edit_to_local(edit: &Edit, tf: PlacementTransform) -> Edit {
    let inv = 1.0 / max_f32(tf.scale, 1e-5);
    let center = tf.world_to_local_point(edit.center);
    let shape = match edit.shape {
        Shape::Sphere { radius } => Shape::Sphere { radius: radius * inv },
        Shape::Box { half, round } => Shape::Box { half: [half[0] * inv, half[1] * inv, half[2] * inv], round: round * inv },
        Shape::Cylinder { radius, half_height, round } => {
            Shape::Cylinder { radius: radius * inv, half_height: half_height * inv, round: round * inv }
        }
    };
    let spare = edit.spare.map(|sp| transform_spare(sp, |p| tf.world_to_local_point(p)));
    Edit { shape, center, blend: edit.blend * inv, stamp_size: edit.stamp_size * inv, spare, only: None, ..*edit }
}

/// Converts an element-local `Edit` back to world space under `tf` (inverse of `world_edit_to_local`).
pub fn local_edit_to_world(edit: &Edit, tf: PlacementTransform) -> Edit {
    let s = max_f32(tf.scale, 1e-5);
    let center = tf.local_to_world_point(edit.center);
    let spare = edit.spare.map(|sp| transform_spare(sp, |p| tf.local_to_world_point(p)));
    Edit { shape: edit.shape.scaled(s), center, blend: edit.blend * s, stamp_size: edit.stamp_size * s, spare, ..*edit }
}

/// Chooses a clean element-local cut plane perpendicular to the object's longest structural axis
/// through `hit_local`, clamped away from the extreme ends so both halves remain substantial.
///
/// The returned plane's normal points toward the **upper / detached** half (for an upright tree
/// whose longest axis is +Y, the plane keeps `y >= offset` as the felled trunk and its `.flipped()`
/// keeps `y <= offset` as the stump).
pub fn choose_cut_plane(phys: &ObjectPhysics, hit_local: [f32; 3]) -> Option<ClipPlane> {
    let ext = [
        phys.local_hi[0] - phys.local_lo[0],
        phys.local_hi[1] - phys.local_lo[1],
        phys.local_hi[2] - phys.local_lo[2],
    ];
    let axis = if ext[1] >= ext[0] && ext[1] >= ext[2] {
        1
    } else if ext[2] >= ext[0] {
        2
    } else {
        0
    };
    let span = ext[axis];
    if span < 0.05 {
        return None;
    }
    let margin = span * 0.14;
    let min_off = phys.local_lo[axis] + margin;
    let max_off = phys.local_hi[axis] - margin;
    if min_off >= max_off {
        return None;
    }
    let offset = clamp_f32(hit_local[axis], min_off, max_off);
    let mut normal = [0.0; 3];
    normal[axis] = 1.0;
    Some(ClipPlane { normal, offset })
}

/// Computes the world-space resting `(pos, rot)` when a newly cut upright piece topples 90° onto
/// its side along horizontal direction `fall_dir` (unit XZ vector away from the player) onto
/// ground height `ground_y`.
pub fn toppled_transform(
    origin_tf: crate::compose::PlacementTransform,
    upper_phys: &ObjectPhysics,
    fall_dir_xz: [f32; 2],
    ground_y: f32,
) -> crate::compose::PlacementTransform {
    let len = (fall_dir_xz[0] * fall_dir_xz[0] + fall_dir_xz[1] * fall_dir_xz[1]).sqrt();
    let (fx, fz) = if len > 1e-5 { (fall_dir_xz[0] / len, fall_dir_xz[1] / len) } else { (0.0, -1.0) };
    // Horizontal hinge axis perpendicular to +Y and fall_dir: `axis = UP x fall_dir = (fz, 0, -fx)`.
    // Rotating +90° around `(fz, 0, -fx)` maps world +Y `(0, 1, 0)` onto `(fx, 0, fz)`!
    let hinge = [fz, 0.0, -fx];
    let tip_q = quat_from_axis_angle(hinge, std::f32::consts::FRAC_PI_2);
    let final_rot = quat_mul(tip_q, origin_tf.rot);

    // Pivot the fall around the cut base `(local_center.x, local_lo.y, local_center.z)` nudged
    // slightly outward along `fall_dir` so the felled trunk clears the stump cleanly.
    let pivot_local = [upper_phys.local_center[0], upper_phys.local_lo[1], upper_phys.local_center[2]];
    let pivot_world = origin_tf.local_to_world_point(pivot_local);
    let rotated_pivot = quat_rotate(final_rot, [
        pivot_local[0] * origin_tf.scale,
        pivot_local[1] * origin_tf.scale,
        pivot_local[2] * origin_tf.scale,
    ]);
    let nudge = max_f32(0.35 * origin_tf.scale, 0.02);
    let mut pos = [
        pivot_world[0] - rotated_pivot[0] + fx * nudge,
        pivot_world[1] - rotated_pivot[1],
        pivot_world[2] - rotated_pivot[2] + fz * nudge,
    ];
    let (min_y, _) = upper_phys.rotated_y_extents(final_rot, origin_tf.scale);
    // Rest lowest vertex cleanly on ground_y (sunk 2% of scale so it seats without floating).
    pos[1] = ground_y - min_y - 0.02 * origin_tf.scale;
    crate::compose::PlacementTransform::with_rot(pos, final_rot, origin_tf.scale)
}

/// Computes the world position for placing a carried object at `aim_world` with rotation `rot` and
/// uniform `scale` so its rotated horizontal center aligns with `(aim_world.x, aim_world.z)` and
/// its lowest world vertex rests cleanly on `aim_world.y`.
pub fn placement_pos_for_aim(phys: &ObjectPhysics, aim_world: [f32; 3], rot: [f32; 4], scale: f32) -> [f32; 3] {
    let rc = quat_rotate(rot, [
        phys.local_center[0] * scale,
        phys.local_center[1] * scale,
        phys.local_center[2] * scale,
    ]);
    let (min_y, _) = phys.rotated_y_extents(rot, scale);
    [
        aim_world[0] - rc[0],
        aim_world[1] - min_y - 0.02 * scale,
        aim_world[2] - rc[2],
    ]
}

/// Clips the body of an element-local `Scene`, and its lights, against `planes` deterministically,
/// capping cut cross-sections so solid meshes remain watertight. What is fastened to it is not cut:
/// each part stays whole where its point is kept, and is gone where it is not (`fastened`).
///
/// Preserves original mesh indices for dynamic instances (`id > 0`) so runtime `tick`/`interact`
/// commands referencing mesh indices continue to match seamlessly; instances whose clipped mesh
/// becomes empty are omitted.
pub fn clip_scene(scene: &Scene, planes: &[ClipPlane]) -> Scene {
    clip_scene_scoped(scene, planes, &[])
}

/// Like [`clip_scene`], except `limits[i] > 0` restricts `planes[i]` to instances `0..limits[i]`
/// (instances added after an earlier cut, such as a stump's resprout, stay unclipped by older
/// planes while later planes with limit `0` clip everything).
pub fn clip_scene_scoped(scene: &Scene, planes: &[ClipPlane], limits: &[u32]) -> Scene {
    if planes.is_empty() {
        return scene.clone();
    }
    let scoped = limits.iter().any(|&l| l > 0);
    // A point just on a plane is on the side its normal's first part above nought points to, so one
    // of the two pieces has it, and not both.
    let keeps = |p: &ClipPlane, at: [f32; 3]| {
        let d = dot3(p.normal, at) - p.offset;
        d > 0.0 || (d == 0.0 && p.normal.iter().find(|n| **n != 0.0).is_some_and(|n| *n > 0.0))
    };
    let (mut out_meshes, parted) = scene.parts_kept(&|idx, at, to| {
        to != 0
            || planes.iter().enumerate().all(|(i, p)| {
                let lim = if scoped { limits.get(i).copied().unwrap_or(0) } else { 0 };
                (lim > 0 && idx as u32 >= lim) || keeps(p, at)
            })
    });

    // Track whether a mesh index has already been written into `out_meshes` at its original index
    // with the same instance transform and active clip mask. For distinct transforms or scopes
    // sharing a mesh, allocate a new slot.
    type TransformKey = ([u32; 3], [u32; 4], [u32; 3], u64);
    let mut mesh_used_by: Vec<Option<TransformKey>> = vec![None; scene.meshes.len()];
    let mut out_instances = Vec::with_capacity(scene.instances.len());

    let tf_key = |inst: &Instance, mask: u64| {
        (
            [inst.pos[0].to_bits(), inst.pos[1].to_bits(), inst.pos[2].to_bits()],
            [inst.rot[0].to_bits(), inst.rot[1].to_bits(), inst.rot[2].to_bits(), inst.rot[3].to_bits()],
            [inst.scale[0].to_bits(), inst.scale[1].to_bits(), inst.scale[2].to_bits()],
            mask,
        )
    };

    for (idx, inst) in parted.into_iter().enumerate() {
        let Some(inst) = inst else { continue };
        let Some(orig_mesh) = scene.meshes.get(inst.mesh as usize).filter(|m| m.fastened.is_empty()) else {
            out_instances.push(inst);
            continue;
        };
        let mut mask = 0u64;
        let mut local_planes = Vec::with_capacity(planes.len());
        for (i, &p) in planes.iter().enumerate() {
            let lim = if scoped { limits.get(i).copied().unwrap_or(0) } else { 0 };
            if lim == 0 || (idx as u32) < lim {
                if i < 64 {
                    mask |= 1u64 << i;
                }
                local_planes.push(plane_to_instance_local(p, &inst));
            }
        }
        let clipped = if local_planes.is_empty() {
            orig_mesh.clone()
        } else {
            clip_mesh_planes(orig_mesh, &local_planes, inst.solid)
        };
        if clipped.indices.is_empty() {
            continue;
        }
        let key = tf_key(&inst, mask);
        let target_idx = match mesh_used_by[inst.mesh as usize] {
            None => {
                // Of the body, it is as it was until now.
                out_meshes[inst.mesh as usize] = clipped;
                mesh_used_by[inst.mesh as usize] = Some(key);
                inst.mesh
            }
            Some(prev) if prev == key => inst.mesh,
            Some(_) => {
                let slot = out_meshes.len() as u32;
                out_meshes.push(clipped);
                slot
            }
        };
        out_instances.push(Instance { mesh: target_idx, ..inst });
    }

    let out_lights = scene
        .lights
        .iter()
        .copied()
        .filter(|l| {
            planes.iter().enumerate().all(|(i, p)| {
                let lim = if scoped { limits.get(i).copied().unwrap_or(0) } else { 0 };
                lim > 0 || dot3(p.normal, l.pos) >= p.offset - 1e-4
            })
        })
        .collect();

    Scene { meshes: out_meshes, instances: out_instances, lights: out_lights }
}

/// Whether `p` (in element-local coordinates) lies strictly on the kept side of every full-scene
/// clip plane in `clips` by at least `margin`.
pub(crate) fn kept_by_clips(p: [f32; 3], clips: &[ClipPlane], limits: &[u32], margin: f32) -> bool {
    clips.iter().enumerate().all(|(i, c)| {
        let lim = limits.get(i).copied().unwrap_or(0);
        lim > 0 || dot3(c.normal, p) >= c.offset + margin
    })
}

/// Samples a piece's surviving solid (`sdf` with `edits` applied) at local point `p`.
pub(crate) fn sample_surviving_solid(
    p: [f32; 3],
    sdf: &crate::mesh_sdf::MeshSdf,
    edits: &[Edit],
) -> Option<crate::Answer> {
    let base = sdf.sample(p, f32::INFINITY)?;
    Some(edits.iter().fold(base, |a, e| e.apply(p, a)))
}

/// What of `raw` is left to an element cut by `clips` (within `limits`) and carved by `edits`: all of
/// it if it is whole (ISLAND_PLAN.md, I5; `Gear::left`).
pub fn revalidate_gear(raw: &crate::Gear, clips: &[ClipPlane], limits: &[u32], sdf: Option<&crate::mesh_sdf::MeshSdf>, edits: &[Edit]) -> crate::Gear {
    if clips.is_empty() && edits.is_empty() || raw.is_empty() {
        return raw.clone();
    }
    raw.left(!clips.is_empty(), |p| {
        if !kept_by_clips(p, clips, limits, 0.002) {
            return None;
        }
        sample_surviving_solid(p, sdf?, edits).filter(|a| a.material.is_solid()).map(|a| a.distance)
    })
}

/// Revalidates an element's declared affordances (seats, controls, climbs) against the material
/// that actually survived all `clips`, `limits` and `edits` (I3). An uncut, unedited element keeps
/// its declared affordances verbatim; a cut or edited piece keeps only affordances whose supporting
/// material and clearance remain intact.
pub fn revalidate_affordances(
    raw: &crate::Affordances,
    clips: &[ClipPlane],
    limits: &[u32],
    sdf: Option<&crate::mesh_sdf::MeshSdf>,
    edits: &[Edit],
    has_parts: bool,
) -> crate::Affordances {
    if clips.is_empty() && edits.is_empty() {
        return raw.clone();
    }
    let mut out = crate::Affordances::default();
    let mut seat_map = vec![None; raw.seats.len()];
    for (i, seat) in raw.seats.iter().enumerate() {
        let side = [crate::math::cos(seat.facing), 0.0, -crate::math::sin(seat.facing)];
        let foot_ok = [-0.08f32, 0.0, 0.08].iter().all(|&off| {
            let p = [seat.at[0] + side[0] * off, seat.at[1] - 0.025, seat.at[2] + side[2] * off];
            if !kept_by_clips(p, clips, limits, 0.002) {
                return false;
            }
            match sdf {
                Some(s) => sample_surviving_solid(p, s, edits).is_some_and(|a| a.distance <= 0.01 && a.material.is_solid()),
                None => false,
            }
        });
        let above = [seat.at[0], seat.at[1] + 0.12, seat.at[2]];
        let clear = match sdf {
            Some(s) => sample_surviving_solid(above, s, edits).is_none_or(|a| a.distance > 0.0 || !a.material.is_solid()),
            None => true,
        };
        if foot_ok && clear {
            seat_map[i] = Some(out.seats.len() as u32);
            out.seats.push(seat.clone());
        }
    }
    // Controls that drive articulated `parts` are disabled only when the body is cut apart
    // (`!clips.is_empty()`, where `parts` are stripped); a carved-but-unsplit vehicle keeps its parts.
    if !has_parts || clips.is_empty() {
        for ctrl in &raw.controls {
            let seat = match ctrl.seat {
                Some(s) => match seat_map.get(s as usize).copied().flatten() {
                    Some(mapped) => Some(mapped),
                    None => continue,
                },
                None => None,
            };
            if !kept_by_clips(ctrl.at, clips, limits, 0.002) {
                continue;
            }
            // Reject controls whose location was directly carved or masked away, and solid-mounted
            // controls whose underlying support disappeared.
            let carved_away = edits
                .iter()
                .any(|e| e.op == Op::Carve && e.apply(ctrl.at, crate::Answer::new(-1.0, Material::Wood)).distance > 0.0);
            if carved_away {
                continue;
            }
            if let Some(s) = sdf
                && let Some(base) = s.sample(ctrl.at, 0.16)
                && base.distance <= 0.15
                && !sample_surviving_solid(ctrl.at, s, edits).is_some_and(|a| a.distance <= 0.15)
            {
                continue;
            }
            out.controls.push(crate::ControlOffer { seat, ..ctrl.clone() });
        }
    }
    for climb in &raw.climbs {
        let mid = [0, 1, 2].map(|a| (climb.low[a] + climb.high[a]) * 0.5);
        let intact = [climb.low, mid, climb.high].iter().all(|&p| {
            if !kept_by_clips(p, clips, limits, 0.002) {
                return false;
            }
            match sdf {
                Some(s) => sample_surviving_solid(p, s, edits).is_some_and(|a| a.distance <= 0.025 && a.material.is_solid()),
                None => false,
            }
        });
        if intact {
            out.climbs.push(climb.clone());
        }
    }
    out
}

/// Transforms a `ClipPlane` from element-local space into an instance's mesh-local space.
fn plane_to_instance_local(plane: ClipPlane, inst: &Instance) -> ClipPlane {
    // Point `p` in mesh-local maps to element-local `w = inst.pos + R * (S * p)`.
    // Condition `dot(n, w) >= offset` becomes:
    // `dot(n, R * (S * p)) >= offset - dot(n, inst.pos)`
    // `dot(S * (R^-1 * n), p) >= offset - dot(n, inst.pos)`.
    let inv_q = [-inst.rot[0], -inst.rot[1], -inst.rot[2], inst.rot[3]];
    let rn = quat_rotate(inv_q, plane.normal);
    let sn = [rn[0] * inst.scale[0], rn[1] * inst.scale[1], rn[2] * inst.scale[2]];
    let l = len3(sn);
    if l <= 1e-8 {
        return plane;
    }
    let rhs = plane.offset - dot3(plane.normal, inst.pos);
    ClipPlane { normal: [sn[0] / l, sn[1] / l, sn[2] / l], offset: rhs / l }
}

fn clip_mesh_planes(mesh: &MeshData, planes: &[ClipPlane], cap: bool) -> MeshData {
    let mut cur = mesh.clone();
    for &plane in planes {
        if cur.indices.is_empty() {
            break;
        }
        cur = clip_mesh_one_plane(&cur, plane, cap);
    }
    cur
}

/// Clips a triangle mesh against one plane `dot(n, p) >= offset` using deterministic
/// Sutherland–Hodgman clipping, and when `cap` is true triangulates closed cut cross-sections
/// with outward normal `-plane.normal`.
///
/// When `cap` is true, triangles are first partitioned into vertex-connected closed components
/// (matching `MeshSdf::from_solid_scene`) so overlapping sub-meshes (such as tree boughs and
/// trunk, or bridge planks) cap independently without tangling loops across components.
fn clip_mesh_one_plane(mesh: &MeshData, plane: ClipPlane, cap: bool) -> MeshData {
    if !cap {
        let mut out_verts = Vec::new();
        let mut out_indices = Vec::new();
        let tris: Vec<[u32; 3]> = mesh.indices.as_chunks::<3>().0.to_vec();
        clip_component_one_plane(&mesh.vertices, &tris, plane, false, &mut out_verts, &mut out_indices);
        return MeshData { vertices: out_verts, indices: out_indices, fastened: Vec::new() };
    }
    let groups = split_mesh_components(mesh);
    let mut out_verts = Vec::new();
    let mut out_indices = Vec::new();
    for tris in groups {
        clip_component_one_plane(&mesh.vertices, &tris, plane, true, &mut out_verts, &mut out_indices);
    }
    MeshData { vertices: out_verts, indices: out_indices, fastened: Vec::new() }
}

/// Partitions triangle index triples into vertex-connected components (welding vertices within
/// 0.1 mm, deterministic order of first appearance).
pub(crate) fn split_mesh_components(mesh: &MeshData) -> Vec<Vec<[u32; 3]>> {
    let tris = mesh.indices.as_chunks::<3>().0;
    let n = tris.len();
    if n <= 1 {
        return if n == 0 { Vec::new() } else { vec![tris.to_vec()] };
    }
    let mut parent: Vec<usize> = (0..n).collect();
    let find = |parent: &mut [usize], mut x: usize| -> usize {
        while parent[x] != x {
            parent[x] = parent[parent[x]];
            x = parent[x];
        }
        x
    };
    let quant = |p: [f32; 3]| -> [i64; 3] {
        [
            (p[0] as f64 * 10_000.0).round() as i64,
            (p[1] as f64 * 10_000.0).round() as i64,
            (p[2] as f64 * 10_000.0).round() as i64,
        ]
    };
    let mut owner: BTreeMap<[i64; 3], usize> = BTreeMap::new();
    for (ti, tri) in tris.iter().enumerate() {
        for &vi in tri {
            let key = quant(mesh.vertices[vi as usize].pos);
            if let Some(&first) = owner.get(&key) {
                let ra = find(&mut parent, first);
                let rb = find(&mut parent, ti);
                if ra != rb {
                    parent[rb] = ra;
                }
            } else {
                owner.insert(key, ti);
            }
        }
    }
    let mut root_to_group: BTreeMap<usize, usize> = BTreeMap::new();
    let mut groups: Vec<Vec<[u32; 3]>> = Vec::new();
    for (ti, &tri) in tris.iter().enumerate() {
        let root = find(&mut parent, ti);
        let gi = match root_to_group.get(&root) {
            Some(&idx) => idx,
            None => {
                let idx = groups.len();
                root_to_group.insert(root, idx);
                groups.push(Vec::new());
                idx
            }
        };
        groups[gi].push(tri);
    }
    groups
}

/// Whether every edge of `mesh` is between two of its faces, so that it has an inside.
fn encloses(mesh: &MeshData) -> bool {
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for v in &mesh.vertices {
        for a in 0..3 {
            (lo[a], hi[a]) = (min_f32(lo[a], v.pos[a]), max_f32(hi[a], v.pos[a]));
        }
    }
    let grain = max_f32(1e-5 * len3(sub3(hi, lo)), 1e-9);
    let at = |i: u32| mesh.vertices[i as usize].pos.map(|c| (c / grain).round() as i64);
    let mut edges: BTreeMap<([i64; 3], [i64; 3]), u32> = BTreeMap::new();
    for t in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = t.map(at);
        if a == b || b == c || c == a {
            continue;
        }
        for (a, b) in [(a, b), (b, c), (c, a)] {
            *edges.entry(if a < b { (a, b) } else { (b, a) }).or_default() += 1;
        }
    }
    !edges.is_empty() && edges.values().all(|n| n % 2 == 0)
}

/// Whether no more of a part than the rounding of its corners is beyond `plane`: a cut level with one
/// of its faces leaves nothing of it there, not that face as a sheet (hand test, G12).
fn nothing_beyond(vertices: &[Vertex], tris: &[[u32; 3]], plane: ClipPlane) -> bool {
    let (mut least, mut most) = (f32::INFINITY, f32::NEG_INFINITY);
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for &i in tris.iter().flatten() {
        let p = vertices[i as usize].pos;
        let d = dot3(plane.normal, p) - plane.offset;
        (least, most) = (min_f32(least, d), max_f32(most, d));
        for a in 0..3 {
            (lo[a], hi[a]) = (min_f32(lo[a], p[a]), max_f32(hi[a], p[a]));
        }
    }
    most <= 1e-4 * len3(sub3(hi, lo)) && least < -most
}

fn clip_component_one_plane(
    vertices: &[Vertex],
    tris: &[[u32; 3]],
    plane: ClipPlane,
    cap: bool,
    out_verts: &mut Vec<Vertex>,
    out_indices: &mut Vec<u32>,
) {
    let mut cut_edges: Vec<([f32; 3], [f32; 3], Material)> = Vec::new();
    if cap && nothing_beyond(vertices, tris, plane) {
        return;
    }

    let push_tri = |verts: &mut Vec<Vertex>, indices: &mut Vec<u32>, a: Vertex, b: Vertex, c: Vertex| {
        let g = cross3(sub3(b.pos, a.pos), sub3(c.pos, a.pos));
        if len3(g) <= 1e-10 {
            return;
        }
        let base = verts.len() as u32;
        verts.push(a);
        verts.push(b);
        verts.push(c);
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    };

    let signed_d = |p: [f32; 3]| -> f32 {
        let d = dot3(plane.normal, p) - plane.offset;
        if abs_f32(d) <= 1e-6 { 0.0 } else { d }
    };

    for &tri in tris {
        let v0 = vertices[tri[0] as usize];
        let v1 = vertices[tri[1] as usize];
        let v2 = vertices[tri[2] as usize];
        let d0 = signed_d(v0.pos);
        let d1 = signed_d(v1.pos);
        let d2 = signed_d(v2.pos);
        // A face in the plane closes the piece whose side its solid is on, and is no part of the
        // other: where that goes on beyond the plane beside it, the cut is capped round it.
        if cap && d0 == 0.0 && d1 == 0.0 && d2 == 0.0 {
            let g = cross3(sub3(v1.pos, v0.pos), sub3(v2.pos, v0.pos));
            let vn = [0, 1, 2].map(|a| v0.normal[a] + v1.normal[a] + v2.normal[a]);
            let inward = dot3(g, vn) < 0.0;
            if (dot3(g, plane.normal) > 0.0) == inward {
                push_tri(out_verts, out_indices, v0, v1, v2);
            } else {
                for (a, b) in [(v0, v1), (v1, v2), (v2, v0)] {
                    cut_edges.push(if inward { (b.pos, a.pos, v0.material) } else { (a.pos, b.pos, v0.material) });
                }
            }
            continue;
        }

        let in0 = d0 >= 0.0;
        let in1 = d1 >= 0.0;
        let in2 = d2 >= 0.0;
        let count = in0 as u8 + in1 as u8 + in2 as u8;

        match count {
            0 => continue,
            3 => push_tri(out_verts, out_indices, v0, v1, v2),
            1 => {
                // Rotate so `a` is inside and `b, c` are outside (preserving winding!).
                let (a, da, b, db, c, dc) = if in0 {
                    (v0, d0, v1, d1, v2, d2)
                } else if in1 {
                    (v1, d1, v2, d2, v0, d0)
                } else {
                    (v2, d2, v0, d0, v1, d1)
                };
                let ab = clip_edge(a, da, b, db);
                let ac = clip_edge(a, da, c, dc);
                push_tri(out_verts, out_indices, a, ab, ac);
                if cap && len3(sub3(ab.pos, ac.pos)) > 1e-9 {
                    let g = cross3(sub3(b.pos, a.pos), sub3(c.pos, a.pos));
                    let vn = [
                        a.normal[0] + b.normal[0] + c.normal[0],
                        a.normal[1] + b.normal[1] + c.normal[1],
                        a.normal[2] + b.normal[2] + c.normal[2],
                    ];
                    if dot3(g, vn) < 0.0 {
                        cut_edges.push((ab.pos, ac.pos, a.material));
                    } else {
                        cut_edges.push((ac.pos, ab.pos, a.material));
                    }
                }
            }
            2 => {
                // Rotate so `a` is outside and `b, c` are inside (preserving winding!).
                let (a, da, b, db, c, dc) = if !in0 {
                    (v0, d0, v1, d1, v2, d2)
                } else if !in1 {
                    (v1, d1, v2, d2, v0, d0)
                } else {
                    (v2, d2, v0, d0, v1, d1)
                };
                let ab = clip_edge(a, da, b, db);
                let ac = clip_edge(a, da, c, dc);
                push_tri(out_verts, out_indices, b, c, ac);
                push_tri(out_verts, out_indices, b, ac, ab);
                if cap && len3(sub3(ab.pos, ac.pos)) > 1e-9 {
                    let g = cross3(sub3(b.pos, a.pos), sub3(c.pos, a.pos));
                    let vn = [
                        a.normal[0] + b.normal[0] + c.normal[0],
                        a.normal[1] + b.normal[1] + c.normal[1],
                        a.normal[2] + b.normal[2] + c.normal[2],
                    ];
                    if dot3(g, vn) < 0.0 {
                        cut_edges.push((ac.pos, ab.pos, b.material));
                    } else {
                        cut_edges.push((ab.pos, ac.pos, b.material));
                    }
                }
            }
            _ => unreachable!(),
        }
    }

    if cap && cut_edges.len() >= 3 {
        append_cap_polygons(&cut_edges, plane, out_verts, out_indices);
    }
}

/// Canonical edge-plane intersection so adjacent triangles sharing an edge in opposite winding
/// order always produce bit-identical intersection positions.
fn clip_edge(a: Vertex, da: f32, b: Vertex, db: f32) -> Vertex {
    if da == 0.0 {
        return a;
    }
    if db == 0.0 {
        return b;
    }
    let key = |p: [f32; 3]| -> [u32; 3] {
        [
            if p[0] == 0.0 { 0 } else { p[0].to_bits() },
            if p[1] == 0.0 { 0 } else { p[1].to_bits() },
            if p[2] == 0.0 { 0 } else { p[2].to_bits() },
        ]
    };
    if key(a.pos) <= key(b.pos) {
        lerp_vertex(a, b, da / (da - db))
    } else {
        lerp_vertex(b, a, db / (db - da))
    }
}

pub(crate) fn lerp_vertex(a: Vertex, b: Vertex, t: f32) -> Vertex {
    let t = clamp_f32(t, 0.0, 1.0);
    let mix = |x: f32, y: f32| x + (y - x) * t;
    let nx = mix(a.normal[0], b.normal[0]);
    let ny = mix(a.normal[1], b.normal[1]);
    let nz = mix(a.normal[2], b.normal[2]);
    let nl = len3([nx, ny, nz]);
    let normal = if nl > 1e-8 { [nx / nl, ny / nl, nz / nl] } else { a.normal };
    let tint = [
        clamp_f32(mix(a.tint[0] as f32, b.tint[0] as f32), 0.0, 255.0) as u8,
        clamp_f32(mix(a.tint[1] as f32, b.tint[1] as f32), 0.0, 255.0) as u8,
        clamp_f32(mix(a.tint[2] as f32, b.tint[2] as f32), 0.0, 255.0) as u8,
    ];
    Vertex { pos: [mix(a.pos[0], b.pos[0]), mix(a.pos[1], b.pos[1]), mix(a.pos[2], b.pos[2])], normal, material: a.material, tint }
}

/// Chains directed cut-plane boundary segments into closed 2D loops and triangulates each loop
/// with outward normal `-plane.normal`.
fn append_cap_polygons(
    edges: &[([f32; 3], [f32; 3], Material)],
    plane: ClipPlane,
    verts: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
) {
    let cap_n = [-plane.normal[0], -plane.normal[1], -plane.normal[2]];
    let (u, v) = plane_basis(cap_n); // u x v == cap_n

    // Cancel any exact opposing duplicate segments (e.g. from touching faces on the cut plane).
    const TIGHT_D2: f32 = 1e-10; // 0.01 mm exact match (canonical clip_edge is usually 0.0)
    const LOOSE_D2: f32 = 1e-8; // 0.1 mm fallback match (same weld grid as MeshSdf)
    let mut used = vec![false; edges.len()];
    for i in 0..edges.len() {
        if used[i] {
            continue;
        }
        let (a, b, _) = edges[i];
        for j in (i + 1)..edges.len() {
            if !used[j] && dist2(a, edges[j].1) <= TIGHT_D2 && dist2(b, edges[j].0) <= TIGHT_D2 {
                used[i] = true;
                used[j] = true;
                break;
            }
        }
    }

    let mut loops = Vec::new();
    for start_idx in 0..edges.len() {
        if used[start_idx] {
            continue;
        }
        used[start_idx] = true;
        let (p0, p1, mat) = edges[start_idx];
        let mut ring: Vec<[f32; 3]> = vec![p0, p1];
        let mut edges_used = 1usize;
        let mut closed = false;

        loop {
            let cur = *ring.last().unwrap();
            // Loop is closed once at least 3 segments have been chained back to `ring[0]`.
            if edges_used >= 3 && dist2(cur, ring[0]) <= TIGHT_D2 {
                ring.pop();
                closed = true;
                break;
            }
            // Prefer exact forward match, then loose forward match, then loose reverse match.
            let mut best: Option<(usize, u8, f32, bool)> = None;
            for (i, &(a, b, _)) in edges.iter().enumerate() {
                if used[i] {
                    continue;
                }
                let d_fwd = dist2(cur, a);
                if d_fwd <= TIGHT_D2 {
                    let cand = (i, 0u8, d_fwd, false);
                    if best.is_none_or(|b| (cand.1, cand.2) < (b.1, b.2)) {
                        best = Some(cand);
                    }
                } else if d_fwd <= LOOSE_D2 {
                    let cand = (i, 1u8, d_fwd, false);
                    if best.is_none_or(|b| (cand.1, cand.2) < (b.1, b.2)) {
                        best = Some(cand);
                    }
                }
                let d_rev = dist2(cur, b);
                if d_rev <= LOOSE_D2 {
                    let cand = (i, 2u8, d_rev, true);
                    if best.is_none_or(|b| (cand.1, cand.2) < (b.1, b.2)) {
                        best = Some(cand);
                    }
                }
            }
            match best {
                Some((idx, _, _, rev)) => {
                    used[idx] = true;
                    edges_used += 1;
                    let next_p = if rev { edges[idx].0 } else { edges[idx].1 };
                    if dist2(next_p, cur) > 1e-18 {
                        ring.push(next_p);
                    }
                    if edges_used >= edges.len() {
                        if dist2(next_p, ring[0]) <= LOOSE_D2 {
                            ring.pop();
                            closed = true;
                        }
                        break;
                    }
                }
                None => {
                    if edges_used >= 3 && dist2(cur, ring[0]) <= LOOSE_D2 {
                        ring.pop();
                        closed = true;
                    }
                    break;
                }
            }
        }

        // Begun in its middle, an outline that does not close goes on before its beginning too.
        while let Some(i) = (0..edges.len()).find(|&i| !closed && !used[i] && dist2(edges[i].1, ring[0]) <= LOOSE_D2) {
            used[i] = true;
            ring.insert(0, edges[i].0);
        }
        if ring.len() < 3 {
            continue;
        }
        // Only cap closed contours, or those a small part of their way round from it (a wheel's tyre
        // whose two ends do not quite meet), so open decorative ribbons don't get spurious fans.
        // Note: when `closed` is true, `ring.pop()` already removed the duplicate closing vertex, so
        // `ring.last() -> ring[0]` is a real edge!
        let round: f32 = ring.windows(2).map(|w| dist2(w[0], w[1]).sqrt()).sum();
        if !closed && dist2(*ring.last().unwrap(), ring[0]).sqrt() > max_f32(1e-3, 0.02 * round) {
            continue;
        }

        loops.push(Loop { pts: ring.iter().map(|&p| [dot3(sub3(p, edges[0].0), u), dot3(sub3(p, edges[0].0), v)]).collect(), ring, material: mat });
    }

    for Loop { ring, pts, material } in with_holes(loops) {
        let tint = cut_face_tint(material);
        let base = verts.len() as u32;
        for &p in &ring {
            verts.push(Vertex { pos: p, normal: cap_n, material, tint });
        }

        let tris = ear_clip_2d(&pts);
        if !tris.is_empty() {
            for [i0, i1, i2] in tris {
                indices.extend_from_slice(&[base + i0 as u32, base + i1 as u32, base + i2 as u32]);
            }
        } else {
            // Centroid fan fallback for degenerate polygons.
            let n = ring.len() as f32;
            let mut c = [0.0f32; 3];
            for &p in &ring {
                c[0] += p[0];
                c[1] += p[1];
                c[2] += p[2];
            }
            let c_idx = verts.len() as u32;
            verts.push(Vertex { pos: [c[0] / n, c[1] / n, c[2] / n], normal: cap_n, material, tint });
            for i in 0..ring.len() {
                let j = (i + 1) % ring.len();
                indices.extend_from_slice(&[c_idx, base + i as u32, base + j as u32]);
            }
        }
    }
}

/// A closed outline of a cut, in the world and across the cut, seen from outside the piece it closes.
struct Loop {
    ring: Vec<[f32; 3]>,
    pts: Vec<[f32; 2]>,
    material: Material,
}

/// The outlines to fill, each counter-clockwise: a hole in another (a ring's or a pipe's inside: the
/// next smaller within it, going round the other way) cut into it along a bridge, not filled too.
fn with_holes(loops: Vec<Loop>) -> Vec<Loop> {
    let mut loops: Vec<(f32, Loop)> = loops.into_iter().map(|l| (signed_area_2d(&l.pts), l)).filter(|(a, _)| abs_f32(*a) >= 1e-8).collect();
    loops.sort_by(|a, b| abs_f32(b.0).total_cmp(&abs_f32(a.0)));
    let parent: Vec<Option<usize>> = (0..loops.len()).map(|i| (0..i).rev().find(|&o| loops[i].1.pts.iter().all(|&p| inside_2d(&loops[o].1.pts, p)))).collect();
    let mut hole = vec![false; loops.len()];
    for i in 0..loops.len() {
        hole[i] = parent[i].is_some_and(|o| !hole[o] && (loops[o].0 > 0.0) != (loops[i].0 > 0.0));
    }
    let mut out: Vec<Option<Loop>> = Vec::new();
    for (i, (area, mut l)) in loops.into_iter().enumerate() {
        // An outline counter-clockwise, a hole clockwise.
        if (area < 0.0) != hole[i] {
            l.ring.reverse();
            l.pts.reverse();
        }
        out.push(Some(l));
    }
    for i in 0..out.len() {
        if hole[i] {
            let (inner, outer) = (out[i].take(), parent[i].and_then(|o| out[o].as_mut()));
            if let (Some(inner), Some(outer)) = (inner, outer) {
                bridge(outer, inner);
            }
        }
    }
    out.into_iter().flatten().collect()
}

/// Cuts the hole `inner` into `outer`: out and back along the shortest way between two of their corners
/// that crosses neither.
fn bridge(outer: &mut Loop, inner: Loop) {
    let (n, m) = (outer.pts.len(), inner.pts.len());
    let mut ways: Vec<(f32, usize, usize)> = (0..n).flat_map(|o| (0..m).map(move |i| (o, i))).map(|(o, i)| (dist2_2d(outer.pts[o], inner.pts[i]), o, i)).collect();
    ways.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    let crossed = |a: [f32; 2], b: [f32; 2]| {
        let side = |l: &[[f32; 2]]| {
            (0..l.len()).any(|k| {
                let (c, d) = (l[k], l[(k + 1) % l.len()]);
                let apart = |p: [f32; 2], q: [f32; 2]| dist2_2d(p, q) > 1e-12;
                apart(a, c) && apart(a, d) && apart(b, c) && apart(b, d)
                    && (cross2(a, b, c) > 0.0) != (cross2(a, b, d) > 0.0)
                    && (cross2(c, d, a) > 0.0) != (cross2(c, d, b) > 0.0)
            })
        };
        side(&outer.pts) || side(&inner.pts)
    };
    let Some(&(_, o, i)) = ways.iter().find(|&&(_, o, i)| !crossed(outer.pts[o], inner.pts[i])) else { return };
    let round = (0..=m).map(|k| (i + k) % m);
    let (pts, ring): (Vec<_>, Vec<_>) = round.map(|k| (inner.pts[k], inner.ring[k])).chain([(outer.pts[o], outer.ring[o])]).unzip();
    outer.pts.splice(o + 1..o + 1, pts);
    outer.ring.splice(o + 1..o + 1, ring);
}

/// Whether `p` is within the outline `pts`.
fn inside_2d(pts: &[[f32; 2]], p: [f32; 2]) -> bool {
    let mut inside = false;
    for k in 0..pts.len() {
        let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            inside = !inside;
        }
    }
    inside
}

/// Deterministic ear-clipping triangulation for a CCW simple 2D polygon (including polygons with
/// collinear edge midpoints from clipped quads).
fn ear_clip_2d(pts: &[[f32; 2]]) -> Vec<[usize; 3]> {
    let n = pts.len();
    if n < 3 {
        return Vec::new();
    }
    if n == 3 {
        return vec![[0, 1, 2]];
    }
    let area = abs_f32(signed_area_2d(pts));
    let min_cross = max_f32(area * 1e-8, 1e-12);
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::with_capacity(n - 2);
    let mut guard = n * n + 4;

    while idx.len() > 3 && guard > 0 {
        guard -= 1;
        let m = idx.len();
        let mut clipped = false;
        for k in 0..m {
            let i0 = idx[(k + m - 1) % m];
            let i1 = idx[k];
            let i2 = idx[(k + 1) % m];
            let (a, b, c) = (pts[i0], pts[i1], pts[i2]);
            let cr = cross2(a, b, c);
            if cr <= min_cross {
                continue; // reflex or collinear
            }
            let tol = cr * 1e-6;
            let mut any_inside = false;
            for &other in &idx {
                if other == i0 || other == i1 || other == i2 {
                    continue;
                }
                let p = pts[other];
                if dist2_2d(p, a) <= 1e-12 || dist2_2d(p, b) <= 1e-12 || dist2_2d(p, c) <= 1e-12 {
                    continue;
                }
                if cross2(a, b, p) >= -tol && cross2(b, c, p) >= -tol && cross2(c, a, p) >= -tol {
                    any_inside = true;
                    break;
                }
            }
            if !any_inside {
                out.push([i0, i1, i2]);
                idx.remove(k);
                clipped = true;
                break;
            }
        }
        if !clipped {
            return Vec::new(); // trigger centroid fan fallback
        }
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

#[inline]
fn dist2_2d(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx * dx + dy * dy
}

fn signed_area_2d(pts: &[[f32; 2]]) -> f32 {
    let mut a = 0.0f32;
    let n = pts.len();
    for i in 0..n {
        let p = pts[i];
        let q = pts[(i + 1) % n];
        a += p[0] * q[1] - q[0] * p[1];
    }
    a * 0.5
}

#[inline]
fn cross2(a: [f32; 2], b: [f32; 2], c: [f32; 2]) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Builds an orthonormal right-handed basis `(u, v)` perpendicular to unit `n` with `u × v = n`.
fn plane_basis(n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let helper = if abs_f32(n[1]) < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u_raw = cross3(helper, n);
    let ul = len3(u_raw);
    let u = [u_raw[0] / ul, u_raw[1] / ul, u_raw[2] / ul];
    let v = cross3(n, u);
    (u, v)
}

// Deterministic math helpers (no libm sin/cos/min/max/clamp).

use crate::compose::{quat_mul, quat_rotate};
use crate::math::{abs_f32, clamp_f32, cos as cos_f32, cross3, dot3, len3, max_f32, min_f32, sin as sin_f32, sub3};

#[inline]
fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = sub3(a, b);
    dot3(d, d)
}

#[inline]
fn quat_from_axis_angle(axis: [f32; 3], angle: f32) -> [f32; 4] {
    let l = len3(axis);
    if l <= 1e-8 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let h = angle * 0.5;
    let s = sin_f32(h) / l;
    [axis[0] * s, axis[1] * s, axis[2] * s, cos_f32(h)]
}
