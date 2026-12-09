//! Multi-layer GPU procedural scene renderer & runtime sync (`Scene` / `SceneWorld`).
//!
//! - Base area (`owner = 0`) and each placed standalone `.wasm` element (`owner > 0`) live in their
//!   own layer so placing or removing elements never rebuilds the base area's static mesh batch.
//! - Static instances (`id == 0`) normalize any inverted triangle winding against declared vertex
//!   normals and emit explicit back-faces only for thin open-edge ribbons so every mesh stays
//!   backface-culled on the GPU. Area-tile decorative details are partitioned into 16 m spatial
//!   cells with distance culling so multi-tile worlds never draw millions of sub-pixel distant
//!   flowers, ferns, and leaf clusters.
//! - Dynamic instances (`id > 0`) share uploaded `Handle<Mesh>` assets per owner and update their
//!   `Transform`, `Visibility`, and mesh index from `SceneWorld` only when changed.
//! - Dynamic point lights (`SceneWorld::lights`) are spawned/updated/despawned per `(owner, id)`
//!   with physically scaled intensities (`intensity * scale²`), distance-culled when far from the
//!   viewer, and only written to ECS when changed.

use std::collections::{HashMap, HashSet};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use plateau_engine::compose::PlacementTransform;
use plateau_engine::picture::colour;
use plateau_engine::scene::{SceneWorld, is_area_owner};
use plateau_engine::{Light, Material, MeshData, Scene};

use crate::chunks::classify_mesh_tris;
use crate::surface::{SurfaceMaterial, properties};

/// Shared marker for every entity owned by the procedural scene so chunk placement skips them.
#[derive(Component)]
pub struct SceneNode;

#[derive(Component)]
pub struct StaticSceneMesh {
    pub owner: u32,
    /// Bounding center in world metres (for distance culling of area decorative cells).
    pub center: [f64; 3],
    /// Bounding radius in world metres.
    pub radius: f64,
    /// Maximum distance in world metres beyond `radius` at which this batch is drawn
    /// (`f64::INFINITY` for solid / large landmarks that stay visible to the horizon).
    pub cull_dist: f64,
    pub triangles: usize,
}

#[derive(Component)]
pub struct DynamicInstance {
    pub owner: u32,
    pub id: u32,
    /// Local mesh radius in metres for distant sub-pixel culling of small non-solid moving props.
    pub local_radius: f32,
}

#[derive(Component)]
pub struct SceneLight {
    pub owner: u32,
    pub id: u32,
}

#[derive(Resource)]
pub struct SceneVisuals {
    /// Backface-culled surface material shared by all scene geometry.
    pub material: Handle<SurfaceMaterial>,
    layer_meshes: HashMap<u32, Vec<Option<(Handle<Mesh>, f32)>>>,
    layer_entities: HashMap<u32, Vec<Entity>>,
    layer_triangles: HashMap<u32, usize>,
    /// Optional rigid relocation `(baked_tf, current_tf)` for placed static layers so bobbing,
    /// sailing, and toppling move the existing GPU mesh in-place with zero mesh re-uploads!
    layer_reloc: HashMap<u32, (PlacementTransform, PlacementTransform)>,
    light_entities: HashMap<(u32, u32), Entity>,
    /// Total triangles across currently visible scene batches + dynamic instances.
    pub triangles: usize,
    last_origin: [f64; 3],
    last_scale: f64,
    /// What the world's clock moves, drawn between its last two ticks: the clock ticks 60 times a
    /// second and the window draws more often, so a body of parts drawn where its last tick left it
    /// went in jumps (a tick, none, a tick, none, none), and whatever was drawn from elsewhere (its
    /// rider) jumped against it (played by hand, 2026-12-04: a quadcopter's rider shook in its seat
    /// and sank through its floor going down).
    pub motion: Motion,
}

/// Where each layer the clock moves was at its last tick but one (`from`), and how far the clock is
/// toward its next tick (`fraction`): each is drawn `fraction` of the way from there to where its
/// last tick left it.
#[derive(Default)]
pub struct Motion {
    from: HashMap<u32, PlacementTransform>,
    /// Where each layer moved this frame was when the frame began, and whether the clock moved it.
    began: HashMap<u32, (PlacementTransform, bool)>,
    clock: u64,
    fraction: f32,
}

/// From where a layer is to where it is drawn: what is carried with it (its moving parts, its
/// lights, who sits in it) is drawn moved alike.
#[derive(Clone, Copy)]
pub struct Shift {
    at: PlacementTransform,
    drawn: PlacementTransform,
}

impl Shift {
    fn turn(&self) -> Quat {
        let q = Quat::from_array(self.drawn.rot).normalize() * Quat::from_array(self.at.rot).normalize().inverse();
        if q.is_finite() { q.normalize() } else { Quat::IDENTITY }
    }

    /// A point carried along: where it is drawn.
    pub fn point(&self, p: [f64; 3]) -> [f64; 3] {
        let d = Vec3::new((p[0] - self.at.pos[0] as f64) as f32, (p[1] - self.at.pos[1] as f64) as f32, (p[2] - self.at.pos[2] as f64) as f32);
        let r = self.turn() * d;
        [self.drawn.pos[0] as f64 + r.x as f64, self.drawn.pos[1] as f64 + r.y as f64, self.drawn.pos[2] as f64 + r.z as f64]
    }

    pub fn rotation(&self, q: Quat) -> Quat {
        self.turn() * q
    }
}

/// `a` to `b`, `t` of the way.
fn between(a: PlacementTransform, b: PlacementTransform, t: f32) -> PlacementTransform {
    let qa = Quat::from_array(a.rot).normalize();
    let qb = Quat::from_array(b.rot).normalize();
    let rot = if qa.is_finite() && qb.is_finite() { qa.slerp(qb, t).to_array() } else { b.rot };
    PlacementTransform { pos: [0, 1, 2].map(|k| a.pos[k] + (b.pos[k] - a.pos[k]) * t), rot, scale: a.scale + (b.scale - a.scale) * t }
}

impl SceneVisuals {
    /// Moves an already-spawned static layer from its baked `spawn_tf` to `cur_tf` on the GPU
    /// without despawning entities or re-uploading vertex buffers; `ticked` if the world's clock
    /// moved it (drawn between its ticks, `Motion`).
    pub fn set_layer_reloc(&mut self, owner: u32, spawn_tf: PlacementTransform, cur_tf: PlacementTransform, ticked: bool) {
        let was = self.layer_reloc.get(&owner).map_or(spawn_tf, |e| e.1);
        let began = self.motion.began.entry(owner).or_insert((was, ticked));
        began.1 &= ticked;
        self.layer_reloc.entry(owner).and_modify(|e| e.1 = cur_tf).or_insert((spawn_tf, cur_tf));
    }

    /// The frame's moves all shown: the world's clock is at `clock` ticks and `fraction` toward its
    /// next. What the clock moved this frame is drawn from where its last tick but one left it;
    /// what else moved is drawn where it is; what the clock ran without moving has stopped.
    pub fn moves_shown(&mut self, clock: u64, fraction: f32) {
        let ran = clock.saturating_sub(self.motion.clock);
        let began = std::mem::take(&mut self.motion.began);
        for (&owner, &(_, at)) in &self.layer_reloc {
            match began.get(&owner) {
                Some(&(was, true)) if ran > 0 => {
                    let from = between(was, at, (ran - 1) as f32 / ran as f32);
                    self.motion.from.insert(owner, from);
                }
                Some(_) => {
                    self.motion.from.remove(&owner);
                }
                None if ran > 0 => {
                    self.motion.from.remove(&owner);
                }
                None => {}
            }
        }
        self.motion.from.retain(|o, _| self.layer_reloc.contains_key(o));
        self.motion.clock = clock;
        self.motion.fraction = fraction;
    }

    /// From where the layer of `owner` is to where it is drawn, while the clock moves it.
    pub fn shift(&self, owner: u32) -> Option<Shift> {
        let from = *self.motion.from.get(&owner)?;
        let at = self.layer_reloc.get(&owner)?.1;
        Some(Shift { at, drawn: between(from, at, self.motion.fraction) })
    }

    /// Whether any layer is drawn elsewhere than it was made (moved, falling, bobbing).
    pub fn any_moved(&self) -> bool {
        !self.layer_reloc.is_empty()
    }

    /// From `at`, where the element `owner` is, to where its layer is drawn (between the clock's
    /// ticks, falling, bobbing): what goes with the element as the world has it (who sits in it)
    /// is drawn with its layer. `None` if it is drawn where it was made.
    pub fn shown_from(&self, owner: u32, at: PlacementTransform) -> Option<Shift> {
        let shown = self.layer_reloc.get(&owner)?.1;
        let drawn = self.shift(owner).map_or(shown, |s| s.drawn);
        (drawn != at).then_some(Shift { at, drawn })
    }
}

fn vertex_color(mat: Material, tint: [u8; 3]) -> [f32; 4] {
    let [r, g, b] = colour(mat);
    [r * (tint[0] as f32 / 255.0), g * (tint[1] as f32 / 255.0), b * (tint[2] as f32 / 255.0), 1.0]
}

fn mesh_local_bounds(m: &MeshData) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for v in &m.vertices {
        for a in 0..3 {
            lo[a] = lo[a].min(v.pos[a]);
            hi[a] = hi[a].max(v.pos[a]);
        }
    }
    if m.vertices.is_empty() {
        ([0.0; 3], [0.0; 3])
    } else {
        (lo, hi)
    }
}

pub fn to_bevy_mesh(m: &MeshData) -> Option<Mesh> {
    if m.vertices.is_empty() || m.indices.is_empty() {
        return None;
    }
    let meta = precompute_meta(m);
    let extra_verts = meta.back_count as usize;
    let mut positions = Vec::with_capacity(m.vertices.len() + extra_verts);
    let mut normals = Vec::with_capacity(m.vertices.len() + extra_verts);
    let mut colors = Vec::with_capacity(m.vertices.len() + extra_verts);
    let mut uvs = Vec::with_capacity(m.vertices.len() + extra_verts);
    let mut which = Vec::with_capacity(m.vertices.len() + extra_verts);
    let mut indices = Vec::with_capacity(m.indices.len() + if extra_verts > 0 { m.indices.len() } else { 0 });

    for (i, v) in m.vertices.iter().enumerate() {
        positions.push(v.pos);
        normals.push(Vec3::from_array(v.normal).normalize_or(Vec3::Y).to_array());
        colors.push(vertex_color(v.material, v.tint));
        uvs.push(properties(v.material));
        which.push([v.material as u8 as f32, if meta.open_vert[i] { -1.0 } else { 0.0 }]);
    }
    let back_base = positions.len() as u32;
    if extra_verts > 0 {
        for (i, &is_open) in meta.open_vert.iter().enumerate() {
            if !is_open {
                continue;
            }
            positions.push(positions[i]);
            let n = normals[i];
            normals.push([-n[0], -n[1], -n[2]]);
            colors.push(colors[i]);
            uvs.push(uvs[i]);
            which.push([which[i][0], -1.0]);
        }
    }
    for (tri, &(flip, open)) in m.indices.as_chunks::<3>().0.iter().zip(&meta.flags) {
        let (a, b, c) = if flip { (tri[0], tri[2], tri[1]) } else { (tri[0], tri[1], tri[2]) };
        indices.extend_from_slice(&[a, b, c]);
        if open {
            indices.extend_from_slice(&[
                back_base + meta.back_map[a as usize],
                back_base + meta.back_map[c as usize],
                back_base + meta.back_map[b as usize],
            ]);
        }
    }
    let mut out = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    out.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    out.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    out.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    out.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    out.insert_attribute(Mesh::ATTRIBUTE_UV_1, which);
    out.insert_indices(Indices::U32(indices));
    Some(out)
}

struct MergedBatch {
    mesh: Mesh,
    triangles: usize,
    center: [f64; 3],
    radius: f64,
    cull_dist: f64,
    cast_shadows: bool,
}

#[derive(Default)]
struct BatchAccum {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    uvs: Vec<[f32; 2]>,
    which: Vec<[f32; 2]>,
    indices: Vec<u32>,
    lo: [f32; 3],
    hi: [f32; 3],
    max_item_r: f32,
}

impl BatchAccum {
    fn new() -> Self {
        BatchAccum { lo: [f32::INFINITY; 3], hi: [f32::NEG_INFINITY; 3], ..default() }
    }

    fn push_instance(&mut self, m: &MeshData, meta: &MeshMeta, pos: Vec3, rot: Quat, sc: Vec3) {
        let inv_sc = Vec3::new(
            if sc.x.abs() > 1e-5 { 1.0 / sc.x } else { 1.0 },
            if sc.y.abs() > 1e-5 { 1.0 / sc.y } else { 1.0 },
            if sc.z.abs() > 1e-5 { 1.0 / sc.z } else { 1.0 },
        );
        let mirror = sc.x * sc.y * sc.z < 0.0;
        let front_base = self.positions.len() as u32;

        for (i, v) in m.vertices.iter().enumerate() {
            let p = pos + rot * (Vec3::from_array(v.pos) * sc);
            let pa = p.to_array();
            for a in 0..3 {
                self.lo[a] = self.lo[a].min(pa[a]);
                self.hi[a] = self.hi[a].max(pa[a]);
            }
            let n = (rot * (Vec3::from_array(v.normal) * inv_sc)).normalize_or(Vec3::Y);
            self.positions.push(pa);
            self.normals.push(n.to_array());
            self.colors.push(vertex_color(v.material, v.tint));
            self.uvs.push(properties(v.material));
            self.which.push([v.material as u8 as f32, if meta.open_vert[i] { -1.0 } else { 0.0 }]);
        }
        let back_base = self.positions.len() as u32;
        if meta.back_count > 0 {
            for (i, &is_open) in meta.open_vert.iter().enumerate() {
                if !is_open {
                    continue;
                }
                let src = front_base as usize + i;
                self.positions.push(self.positions[src]);
                let n = self.normals[src];
                self.normals.push([-n[0], -n[1], -n[2]]);
                self.colors.push(self.colors[src]);
                self.uvs.push(self.uvs[src]);
                self.which.push([self.which[src][0], -1.0]);
            }
        }
        for (tri, &(flip, open)) in m.indices.as_chunks::<3>().0.iter().zip(&meta.flags) {
            let swap = flip ^ mirror;
            let (a, b, c) = if swap { (tri[0], tri[2], tri[1]) } else { (tri[0], tri[1], tri[2]) };
            self.indices.extend_from_slice(&[front_base + a, front_base + b, front_base + c]);
            if open {
                self.indices.extend_from_slice(&[
                    back_base + meta.back_map[a as usize],
                    back_base + meta.back_map[c as usize],
                    back_base + meta.back_map[b as usize],
                ]);
            }
        }
    }

    fn finish(self, cull_dist: f64, cast_shadows: bool) -> Option<MergedBatch> {
        if self.indices.is_empty() {
            return None;
        }
        let triangles = self.indices.len() / 3;
        let center = [0, 1, 2].map(|a| 0.5 * (self.lo[a] as f64 + self.hi[a] as f64));
        let half = [0, 1, 2].map(|a| 0.5 * (self.hi[a] as f64 - self.lo[a] as f64));
        let radius = (half[0] * half[0] + half[1] * half[1] + half[2] * half[2]).sqrt();
        let mut out = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        out.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions);
        out.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals);
        out.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors);
        out.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs);
        out.insert_attribute(Mesh::ATTRIBUTE_UV_1, self.which);
        out.insert_indices(Indices::U32(self.indices));
        Some(MergedBatch { mesh: out, triangles, center, radius, cull_dist, cast_shadows })
    }
}

/// Precomputed per-mesh classification (`flags`, `open_vert`, `back_map`, `back_count`, `bounds`).
struct MeshMeta {
    lo: [f32; 3],
    hi: [f32; 3],
    flags: Vec<(bool, bool)>,
    open_vert: Vec<bool>,
    back_map: Vec<u32>,
    back_count: u32,
}

fn precompute_meta(m: &MeshData) -> MeshMeta {
    let (lo, hi) = mesh_local_bounds(m);
    let flags = classify_mesh_tris(m);
    let mut open_vert = vec![false; m.vertices.len()];
    for (tri, &(_, open)) in m.indices.as_chunks::<3>().0.iter().zip(&flags) {
        if open {
            open_vert[tri[0] as usize] = true;
            open_vert[tri[1] as usize] = true;
            open_vert[tri[2] as usize] = true;
        }
    }
    let mut back_map = vec![u32::MAX; m.vertices.len()];
    let mut back_count = 0u32;
    for (i, &is_open) in open_vert.iter().enumerate() {
        if is_open {
            back_map[i] = back_count;
            back_count += 1;
        }
    }
    MeshMeta { lo, hi, flags, open_vert, back_map, back_count }
}

/// Builds static batches for one scene layer.
///
/// For base area tiles (`is_area == true`), splits non-solid decorative foliage/details into 16 m
/// spatial cells by bounding radius tier so multi-tile worlds cull sub-pixel distant ferns,
/// flowers, and leaf clusters cleanly while keeping solid structures and large landmarks visible
/// to the horizon.
fn build_static_batches(scene: &Scene, is_area: bool) -> Vec<MergedBatch> {
    let metas: Vec<MeshMeta> = scene.meshes.iter().map(precompute_meta).collect();
    // Key: (tier, cell_x, cell_z)
    // tier 0 = fine (<0.45 m, 16 m cells), tier 1 = medium foliage (0.45..1.8 m, 16 m cells),
    // tier 2 = solid or large landmarks (whole layer, never culled).
    let mut buckets: HashMap<(u8, i32, i32), BatchAccum> = HashMap::new();

    for inst in &scene.instances {
        if inst.id != 0 {
            continue;
        }
        let Some(m) = scene.meshes.get(inst.mesh as usize) else { continue };
        if m.vertices.is_empty() || m.indices.is_empty() {
            continue;
        }
        let meta = &metas[inst.mesh as usize];
        let sc = Vec3::from_array(inst.scale);
        let half_ext = Vec3::new(
            0.5 * (meta.hi[0] - meta.lo[0]) * sc.x.abs(),
            0.5 * (meta.hi[1] - meta.lo[1]) * sc.y.abs(),
            0.5 * (meta.hi[2] - meta.lo[2]) * sc.z.abs(),
        );
        let item_r = half_ext.length();

        let (tier, cx, cz) = if !is_area || inst.solid || item_r >= 1.8 {
            (2u8, 0, 0)
        } else if item_r < 0.45 {
            (0u8, (inst.pos[0] / 16.0).floor() as i32, (inst.pos[2] / 16.0).floor() as i32)
        } else {
            (1u8, (inst.pos[0] / 16.0).floor() as i32, (inst.pos[2] / 16.0).floor() as i32)
        };

        let acc = buckets.entry((tier, cx, cz)).or_insert_with(BatchAccum::new);
        acc.max_item_r = acc.max_item_r.max(item_r);

        let q = Quat::from_array(inst.rot);
        let rot = if q.length_squared() > 1e-6 { q.normalize() } else { Quat::IDENTITY };
        let pos = Vec3::from_array(inst.pos);
        acc.push_instance(m, meta, pos, rot, sc);
    }

    let mut out = Vec::with_capacity(buckets.len());
    for ((tier, _, _), acc) in buckets {
        let cull_dist = match tier {
            0 => ((acc.max_item_r as f64) * 135.0).clamp(32.0, 62.0),
            1 => ((acc.max_item_r as f64) * 78.0).clamp(58.0, 108.0),
            _ => f64::INFINITY,
        };
        // Fine sub-45 cm floor details (fallen leaves, tiny flowers) don't need directional shadow
        // map submissions; medium & large landmarks cast crisp shadows.
        let cast_shadows = tier != 0;
        if let Some(batch) = acc.finish(cull_dist, cast_shadows) {
            out.push(batch);
        }
    }
    out
}

pub fn build_merged_mesh(scene: &Scene, static_only: bool) -> Option<(Mesh, usize)> {
    let metas: Vec<MeshMeta> = scene.meshes.iter().map(precompute_meta).collect();
    let mut acc = BatchAccum::new();
    for inst in &scene.instances {
        if static_only && inst.id != 0 {
            continue;
        }
        let Some(m) = scene.meshes.get(inst.mesh as usize) else { continue };
        if m.vertices.is_empty() || m.indices.is_empty() {
            continue;
        }
        let meta = &metas[inst.mesh as usize];
        let q = Quat::from_array(inst.rot);
        let rot = if q.length_squared() > 1e-6 { q.normalize() } else { Quat::IDENTITY };
        let sc = Vec3::from_array(inst.scale);
        let pos = Vec3::from_array(inst.pos);
        acc.push_instance(m, meta, pos, rot, sc);
    }
    acc.finish(f64::INFINITY, true).map(|b| (b.mesh, b.triangles))
}

fn light_components(l: &Light, eye: [f64; 3], scale: f64) -> (PointLight, Transform) {
    let s = scale as f32;
    let pl = PointLight {
        color: Color::srgb(l.color[0], l.color[1], l.color[2]),
        intensity: (l.intensity * s * s).min(1e9),
        range: (l.radius * s).max(0.05),
        shadow_maps_enabled: false,
        ..default()
    };
    let tf = Transform::from_translation(Vec3::new(
        ((l.pos[0] as f64 - eye[0]) * scale) as f32,
        ((l.pos[1] as f64 - eye[1]) * scale) as f32,
        ((l.pos[2] as f64 - eye[2]) * scale) as f32,
    ));
    (pl, tf)
}

/// Initializes `SceneVisuals` and spawns all base area tile layers (`(owner, world_scene)`).
pub fn spawn_areas(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: Handle<SurfaceMaterial>,
    areas: &[(u32, Scene)],
    world: &SceneWorld,
) -> SceneVisuals {
    let mut visuals = SceneVisuals {
        material,
        layer_meshes: HashMap::new(),
        layer_entities: HashMap::new(),
        layer_triangles: HashMap::new(),
        layer_reloc: HashMap::new(),
        light_entities: HashMap::new(),
        triangles: 0,
        last_origin: [f64::NAN; 3],
        last_scale: f64::NAN,
        motion: Motion::default(),
    };
    for (owner, scene) in areas {
        spawn_layer(commands, meshes, &mut visuals, *owner, scene, world);
    }
    visuals
}

/// Uploads and spawns one scene layer (`owner = 0` for base area, `owner > 0` for a placed element).
pub fn spawn_layer(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    visuals: &mut SceneVisuals,
    owner: u32,
    scene: &Scene,
    world: &SceneWorld,
) {
    despawn_layer(commands, visuals, owner);

    let mut entities = Vec::new();
    let mut tris = 0usize;
    let is_area = is_area_owner(owner);

    for batch in build_static_batches(scene, is_area) {
        tris += batch.triangles;
        let mut ec = commands.spawn((
            Mesh3d(meshes.add(batch.mesh)),
            MeshMaterial3d(visuals.material.clone()),
            Transform::default(),
            Visibility::Visible,
            SceneNode,
            StaticSceneMesh {
                owner,
                center: batch.center,
                radius: batch.radius,
                cull_dist: batch.cull_dist,
                triangles: batch.triangles,
            },
        ));
        if !batch.cast_shadows {
            ec.insert(bevy::light::NotShadowCaster);
        }
        entities.push(ec.id());
    }

    // Only what the drawn scene still has: a promoted element's solid instances are drawn carved,
    // in its static batch, even where `SceneWorld` keeps them to collide with (a macro proxy).
    let drawn: HashSet<u32> = scene.instances.iter().filter(|i| i.id != 0).map(|i| i.id).collect();
    let mesh_handles: Vec<Option<(Handle<Mesh>, f32)>> = scene
        .meshes
        .iter()
        .map(|m| {
            let (lo, hi) = mesh_local_bounds(m);
            let r = 0.5 * ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt();
            to_bevy_mesh(m).map(|bm| (meshes.add(bm), r))
        })
        .collect();

    for (&(inst_owner, id), live) in &world.dynamic {
        if inst_owner != owner || !drawn.contains(&id) {
            continue;
        }
        let Some(Some((handle, local_radius))) = mesh_handles.get(live.instance.mesh as usize) else { continue };
        let handle = handle.clone();
        if let Some(m) = scene.meshes.get(live.instance.mesh as usize) {
            tris += m.indices.len() / 3;
        }
        let entity = commands
            .spawn((
                Mesh3d(handle),
                MeshMaterial3d(visuals.material.clone()),
                Transform::default(),
                if live.visible { Visibility::Visible } else { Visibility::Hidden },
                SceneNode,
                DynamicInstance { owner, id, local_radius: *local_radius },
            ))
            .id();
        entities.push(entity);
    }

    for (&(light_owner, id), l) in &world.lights {
        if light_owner != owner {
            continue;
        }
        let (pl, tf) = light_components(l, [0.0; 3], 1.0);
        let entity = commands.spawn((pl, tf, Visibility::Visible, SceneNode, SceneLight { owner, id })).id();
        visuals.light_entities.insert((owner, id), entity);
    }

    visuals.layer_meshes.insert(owner, mesh_handles);
    visuals.layer_entities.insert(owner, entities);
    visuals.layer_triangles.insert(owner, tris);
    visuals.triangles += tris;
    visuals.last_origin = [f64::NAN; 3];
}

/// Despawns every GPU entity and light belonging to `owner`.
pub fn despawn_layer(commands: &mut Commands, visuals: &mut SceneVisuals, owner: u32) {
    if let Some(entities) = visuals.layer_entities.remove(&owner) {
        for entity in entities {
            commands.entity(entity).despawn();
        }
    }
    visuals.layer_meshes.remove(&owner);
    visuals.layer_reloc.remove(&owner);
    visuals.motion.from.remove(&owner);
    visuals.motion.began.remove(&owner);
    if let Some(tris) = visuals.layer_triangles.remove(&owner) {
        visuals.triangles = visuals.triangles.saturating_sub(tris);
    }
    let light_keys: Vec<(u32, u32)> = visuals.light_entities.keys().copied().filter(|&(o, _)| o == owner).collect();
    for key in light_keys {
        if let Some(entity) = visuals.light_entities.remove(&key) {
            commands.entity(entity).despawn();
        }
    }
}

/// Despawns all placed element layers (`!is_area_owner(o)`), leaving all base area tiles intact.
pub fn despawn_placed_layers(commands: &mut Commands, visuals: &mut SceneVisuals) {
    let owners: Vec<u32> = visuals.layer_entities.keys().copied().filter(|&o| !is_area_owner(o)).collect();
    for owner in owners {
        despawn_layer(commands, visuals, owner);
    }
}

/// Keeps static batches, dynamic instances, and dynamic lights synced with the player's eye & scale.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn sync(
    commands: &mut Commands,
    visuals: &mut SceneVisuals,
    world: &SceneWorld,
    player_eye: [f64; 3],
    player_size: f32,
    origin: [f64; 3],
    scale: f64,
    static_q: &mut Query<
        (&StaticSceneMesh, &mut Transform, &mut Visibility),
        (With<SceneNode>, Without<DynamicInstance>, Without<SceneLight>, Without<Camera3d>, Without<crate::Sun>),
    >,
    dynamic_q: &mut Query<
        (&DynamicInstance, &mut Transform, &mut Visibility, &mut Mesh3d),
        (With<SceneNode>, Without<StaticSceneMesh>, Without<SceneLight>, Without<Camera3d>, Without<crate::Sun>),
    >,
    light_q: &mut Query<
        (&SceneLight, &mut Transform, &mut PointLight, &mut Visibility),
        (With<SceneNode>, Without<StaticSceneMesh>, Without<DynamicInstance>, Without<Camera3d>, Without<crate::Sun>),
    >,
) {
    let s = scale as f32;
    let origin_moved = origin != visuals.last_origin || scale != visuals.last_scale;
    visuals.last_origin = origin;
    visuals.last_scale = scale;
    // In the tiny world (1.7 cm tall), decorative non-solid foliage 40-70 m away is 2,300-4,000
    // player heights off and hidden behind blades/hills; tighten decorative cull distance slightly
    // while keeping solid structures & landmarks visible to the horizon.
    let detail_scale = if player_size < 0.5 { 0.65 } else { 1.0 };

    let mut visible_static_tris = 0usize;
    for (sm, mut tf, mut vis) in static_q.iter_mut() {
        let show = if sm.cull_dist.is_finite() {
            let dx = sm.center[0] - player_eye[0];
            let dy = sm.center[1] - player_eye[1];
            let dz = sm.center[2] - player_eye[2];
            let limit = sm.cull_dist * detail_scale + sm.radius;
            dx * dx + dy * dy + dz * dz <= limit * limit
        } else {
            true
        };
        let target_vis = if show { Visibility::Visible } else { Visibility::Hidden };
        let newly_shown = *vis != Visibility::Visible && show;
        vis.set_if_neq(target_vis);
        if !show {
            continue;
        }
        visible_static_tris += sm.triangles;
        if let Some(&(baked, at)) = visuals.layer_reloc.get(&sm.owner) {
            let cur = visuals.shift(sm.owner).map_or(at, |s| s.drawn);
            let norm_q = |a: [f32; 4]| {
                let q = Quat::from_array(a);
                if q.length_squared() > 1e-6 { q.normalize() } else { Quat::IDENTITY }
            };
            let q0 = norm_q(baked.rot);
            let q1 = norm_q(cur.rot);
            let dq = q1 * q0.inverse();
            let dq = if dq.length_squared() > 1e-6 { dq.normalize() } else { Quat::IDENTITY };
            let ds = cur.scale / baked.scale.max(1e-5);
            let p0 = Vec3::from_array(baked.pos);
            let rot_p0 = dq * (p0 * ds);
            let next_tf = Transform {
                translation: Vec3::new(
                    ((cur.pos[0] as f64 - origin[0] - rot_p0.x as f64) * scale) as f32,
                    ((cur.pos[1] as f64 - origin[1] - rot_p0.y as f64) * scale) as f32,
                    ((cur.pos[2] as f64 - origin[2] - rot_p0.z as f64) * scale) as f32,
                ),
                rotation: dq,
                scale: Vec3::splat(ds * s),
            };
            if *tf != next_tf {
                *tf = next_tf;
            }
        } else if origin_moved || newly_shown {
            let next_tf = Transform {
                translation: Vec3::new((-origin[0] * scale) as f32, (-origin[1] * scale) as f32, (-origin[2] * scale) as f32),
                rotation: Quat::IDENTITY,
                scale: Vec3::splat(s),
            };
            if *tf != next_tf {
                *tf = next_tf;
            }
        }
    }
    visuals.triangles = visible_static_tris;

    for (di, mut tf, mut vis, mut mesh3d) in dynamic_q.iter_mut() {
        let key = (di.owner, di.id);
        let Some(live) = world.dynamic.get(&key) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        if !live.visible {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let drawn = live.drawn();
        let shift = visuals.shift(di.owner);
        let p = drawn.pos.map(|c| c as f64);
        let p = shift.map_or(p, |s| s.point(p));
        // Cull tiny non-solid moving props (e.g. distant fireflies in far tiles) past sub-pixel distance.
        if !drawn.solid && di.local_radius > 0.0 && di.local_radius < 0.25 {
            let max_sc = drawn.scale[0].abs().max(drawn.scale[1].abs()).max(drawn.scale[2].abs());
            let r = (di.local_radius * max_sc) as f64;
            let limit = (r * 300.0).clamp(48.0, 120.0) * detail_scale;
            let (dx, dy, dz) = (p[0] - player_eye[0], p[1] - player_eye[1], p[2] - player_eye[2]);
            if dx * dx + dy * dy + dz * dz > limit * limit {
                vis.set_if_neq(Visibility::Hidden);
                continue;
            }
        }
        vis.set_if_neq(Visibility::Visible);
        let q = Quat::from_array(drawn.rot);
        let q = if q.length_squared() > 1e-6 { q.normalize() } else { Quat::IDENTITY };
        let next_tf = Transform {
            translation: Vec3::new(((p[0] - origin[0]) * scale) as f32, ((p[1] - origin[1]) * scale) as f32, ((p[2] - origin[2]) * scale) as f32),
            rotation: shift.map_or(q, |s| s.rotation(q)),
            scale: Vec3::from_array(drawn.scale) * s,
        };
        if *tf != next_tf {
            *tf = next_tf;
        }
        if let Some(Some((handle, _))) = visuals.layer_meshes.get(&di.owner).and_then(|v| v.get(drawn.mesh as usize))
            && mesh3d.0 != *handle
        {
            mesh3d.0 = handle.clone();
        }
    }

    // Despawn lights removed by SetLight(intensity == 0) or despawned layers.
    let removed: Vec<(u32, u32)> = visuals.light_entities.keys().copied().filter(|k| !world.lights.contains_key(k)).collect();
    for key in removed {
        if let Some(entity) = visuals.light_entities.remove(&key) {
            commands.entity(entity).despawn();
        }
    }

    // Update existing lights, culling distant point lights outside their effective illumination radius.
    for (sl, mut tf, mut pl, mut vis) in light_q.iter_mut() {
        if let Some(l) = world.lights.get(&(sl.owner, sl.id)) {
            let mut l = *l;
            if let Some(s) = visuals.shift(sl.owner) {
                l.pos = s.point(l.pos.map(|c| c as f64)).map(|c| c as f32);
            }
            let (dx, dy, dz) = (l.pos[0] as f64 - player_eye[0], l.pos[1] as f64 - player_eye[1], l.pos[2] as f64 - player_eye[2]);
            let max_dist = (l.radius as f64 * 2.5 + 24.0).max(40.0);
            let show = dx * dx + dy * dy + dz * dz <= max_dist * max_dist;
            vis.set_if_neq(if show { Visibility::Visible } else { Visibility::Hidden });
            if !show {
                continue;
            }
            let (next_pl, next_tf) = light_components(&l, origin, scale);
            if *tf != next_tf {
                *tf = next_tf;
            }
            if pl.color != next_pl.color || (pl.intensity - next_pl.intensity).abs() > 1e-3 || (pl.range - next_pl.range).abs() > 1e-4 {
                *pl = next_pl;
            }
        }
    }

    // Spawn newly added lights.
    for (&(owner, id), l) in &world.lights {
        visuals.light_entities.entry((owner, id)).or_insert_with(|| {
            let (pl, tf) = light_components(l, origin, scale);
            commands.spawn((pl, tf, Visibility::Visible, SceneNode, SceneLight { owner, id })).id()
        });
    }
}
