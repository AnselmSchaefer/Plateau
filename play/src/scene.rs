//! Multi-layer GPU procedural scene renderer & runtime sync (`Scene` / `SceneWorld`).
//!
//! - Base area (`owner = 0`) and each placed standalone `.wasm` element (`owner > 0`) live in their
//!   own layer so placing or removing elements never rebuilds the base area's static mesh batch.
//! - Static instances (`id == 0`) normalize any inverted triangle winding against declared vertex
//!   normals and emit back twins only where a mesh's back can be seen (`sides`), so every mesh is
//!   backface-culled on the GPU. Area-tile decorative details are partitioned into 16 m spatial
//!   cells that fade out where they are a few pixels tall, so multi-tile worlds never draw millions
//!   of distant flowers, ferns, and leaf clusters.
//! - Dynamic instances (`id > 0`) share uploaded `Handle<Mesh>` assets per owner and update their
//!   `Transform`, `Visibility`, and mesh index from `SceneWorld` only when changed.
//! - Dynamic point lights (`SceneWorld::lights`) are spawned/updated/despawned per `(owner, id)`
//!   with physically scaled intensities (`intensity * scale²`), fading out far from the
//!   viewer, and only written to ECS when changed.

use std::collections::{HashMap, HashSet};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use plateau_engine::compose::PlacementTransform;
use plateau_engine::hanging::{self, Ground, Hung};
use plateau_engine::live::{FallingElement, World};
use plateau_engine::picture::colour;
use plateau_engine::scene::{SceneWorld, is_area_owner};
use plateau_engine::{Instance, Light, Material, MeshData, Scene};

use crate::sides::Sides;
use crate::surface::{Materials, SurfaceMaterial, properties};

/// What marks a leaf's vertex (`ATTRIBUTE_UV_1`'s second, `surface.wesl`): below nought, and as
/// little as can be, for how far it is from nought lifts a fading mesh out of its own shadow.
const LEAF: f32 = -0.01;
/// Over how much of its reach a batch of details fades out, and a light.
const DETAIL_FADE: f64 = 0.15;
const LIGHT_FADE: f64 = 0.25;
/// How far off a batch of details is drawn, for each metre of the radius of its largest: there it
/// is nine pixels across on a screen 900 tall.
const DETAIL_REACH: f64 = 200.0;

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

/// What of an element hangs (`plateau_engine::hanging`): one mesh, made again as the element tips.
#[derive(Component)]
pub struct HangingMesh {
    owner: u32,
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

/// A layer's mesh, and how far it reaches from its middle, in metres.
type LayerMesh = (Handle<Mesh>, f32);

/// What hangs of a layer, and how it was last drawn.
struct Hanging {
    hung: Vec<Hung>,
    sides: Option<Sides>,
    /// Where its layer was made.
    made: PlacementTransform,
    mesh: Handle<Mesh>,
    drawn: Option<PlacementTransform>,
    under: Under,
}

/// What hangs whole and is moved by its script (a lantern's head): where it hangs from in its mesh, itself, and
/// how it was last seen to lie on what is under it (`Hung::laid`), its element standing so.
struct Head {
    at: Vec3,
    hung: [Hung; 1],
    under: Under,
    drawn: Option<PlacementTransform>,
    laid: Option<([f32; 4], f32)>,
}

/// The ground what hangs may lie on: of which of the world's revisions, looked for when.
struct Under {
    ground: Option<(Ground, u64)>,
    looked: f64,
}

impl Default for Under {
    fn default() -> Under {
        Under { ground: None, looked: f64::NEG_INFINITY }
    }
}

impl Under {
    fn ground(&self) -> Option<&Ground> {
        self.ground.as_ref().map(|(g, _)| g)
    }

    /// Looks for it under `hung` of the element `owner`, drawn `at` and standing as `stands`, if it is not
    /// known as the world is at `now`: one thing's a frame (`turn`). Whether it is another than it was.
    fn look(&mut self, world: &mut World, owner: u32, hung: &[Hung], at: PlacementTransform, stands: PlacementTransform, now: f64, turn: &mut bool) -> bool {
        let revision = world.composed().revision();
        let covered = |g: &Ground| hanging::reach(hung, at).is_none_or(|(lo, hi)| g.covers(lo, hi));
        let known = self.ground.as_ref().is_some_and(|(g, of)| *of == revision && covered(g));
        if known || !*turn || now - self.looked < GROUND_AGAIN {
            return false;
        }
        *turn = false;
        self.looked = now;
        let found = world.ground_under(owner, hung, &[at, stands]);
        let again = found.as_ref() != self.ground();
        self.ground = found.map(|g| (g, revision));
        again
    }
}

/// Whether what hangs on an element that was drawn as `was` hangs otherwise now it is drawn `at`.
fn hangs_otherwise(was: PlacementTransform, at: PlacementTransform, over_ground: bool) -> bool {
    let off = (0..3).map(|a| (was.pos[a] - at.pos[a]).powi(2)).sum::<f32>().sqrt();
    hanging::otherwise(was.rot, at.rot) || was.scale != at.scale || (over_ground && off > 0.01 * at.scale)
}

/// How often at most, in seconds, the ground beneath what hangs is looked for again as the world is
/// changed, and how far off it is looked for at all.
const GROUND_AGAIN: f64 = 0.5;
const GROUND_WITHIN: f64 = 40.0;

/// A thing drawn as one mesh (in the hand, a ghost), what hangs on it hanging however it is held.
pub struct Posed {
    /// What it is made of, kept if any of it hangs.
    scene: Option<Scene>,
    tilt: [f32; 4],
    pub mesh: Handle<Mesh>,
}

impl Posed {
    /// `scene` turned by `rot`, if there is anything in it to draw.
    pub fn new(scene: &Scene, rot: [f32; 4], meshes: &mut Assets<Mesh>) -> Option<Posed> {
        let hangs = hanging::any(scene);
        let (mesh, _) = if hangs { build_merged_mesh(&hanging::posed(scene, rot), false) } else { build_merged_mesh(scene, false) }?;
        Some(Posed { scene: hangs.then(|| scene.clone()), tilt: hanging::tilt(rot), mesh: meshes.add(mesh) })
    }

    /// Turned by `rot` now: its mesh is made again if what hangs on it hangs otherwise.
    pub fn turn(&mut self, rot: [f32; 4], meshes: &mut Assets<Mesh>) {
        let Some(scene) = &self.scene else { return };
        let tilt = hanging::tilt(rot);
        if hanging::otherwise(self.tilt, tilt) {
            self.tilt = tilt;
            if let Some((mesh, _)) = build_merged_mesh(&hanging::posed(scene, rot), false) {
                self.mesh = meshes.add(mesh);
            }
        }
    }
}

#[derive(Resource)]
pub struct SceneVisuals {
    /// The surface materials all scene geometry is drawn with.
    materials: Materials,
    layer_meshes: HashMap<u32, Vec<Option<LayerMesh>>>,
    layer_entities: HashMap<u32, Vec<Entity>>,
    layer_triangles: HashMap<u32, usize>,
    /// What hangs of each layer; and each of its meshes that is moved and hangs (a lantern's head), by the mesh.
    hanging: HashMap<u32, Hanging>,
    heads: HashMap<(u32, u32), Head>,
    /// How each oar with something in its way is turned about its oarlock (`World::oars_aside`).
    pub oars: std::collections::BTreeMap<(u32, u32), [f32; 4]>,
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
    /// The element not drawn, since another version of it is looked at where it stands (`refine`).
    pub away: Option<u32>,
    /// How a shared world's moves are drawn (`Paced`); one's own is drawn by its clock (`Motion`).
    pub paced: Option<Paced>,
}

/// How long, in seconds, what a server's line moved takes to be drawn there: a little more than the
/// 50 ms between its lines, so that it goes evenly though they come in jolts.
pub const PACE: f64 = 0.075;

/// A shared world moves by its server's lines, twenty a second: what a line moved is drawn going
/// there over `PACE` from where it is drawn, and what fell is drawn falling here (the next line has
/// it lie where it fell).
#[derive(Default)]
pub struct Paced {
    now: f64,
    /// Where each layer was drawn as it last moved, and when that was.
    layers: HashMap<u32, (PlacementTransform, f64)>,
    /// Each moving instance, in the frame of its layer: where it was drawn as it last moved, where it
    /// is, and when that was.
    instances: Instances,
    falls: HashMap<u32, Fall>,
}

/// A fall drawn by the window: whether the world has it landed, and so the layer made where it ends.
struct Fall {
    fall: FallingElement,
    began: f64,
    landed: bool,
}

type Pose = (Vec3, Quat);
type Instances = HashMap<(u32, u32), (Pose, Pose, f64)>;

impl Fall {
    /// Where its layer was made, and is as the world has it.
    fn made_at(&self) -> PlacementTransform {
        if self.landed { self.fall.end() } else { self.fall.sample_at(0.0) }
    }

    fn drawn(&self, now: f64) -> PlacementTransform {
        self.fall.sample_at((now - self.began) as f32)
    }
}

/// `instance` of the layer that is at `at` (`None`: the world's own frame), on its way to where it is,
/// at `now`.
fn on_its_way(instances: &mut Instances, now: f64, key: (u32, u32), instance: &Instance, at: Option<PlacementTransform>) -> ([f64; 3], Quat) {
    let (pos, turn) = at.map_or((Vec3::ZERO, Quat::IDENTITY), |at| (Vec3::from_array(at.pos), unit(at.rot)));
    let is = (turn.inverse() * (Vec3::from_array(instance.pos) - pos), turn.inverse() * unit(instance.rot));
    let way = instances.entry(key).or_insert((is, is, now));
    let (from, to, since) = *way;
    let t = going(now, since);
    let mut drawn = if t >= 1.0 { to } else { (from.0.lerp(to.0, t), from.1.slerp(to.1, t)) };
    let off = is.0.distance_squared(to.0);
    if off > 4.0 {
        // Put altogether elsewhere, it is there.
        drawn = is;
    }
    if off > 1e-8 || is.1.dot(to.1).abs() < 1.0 - 1e-6 {
        *way = (drawn, is, now);
    }
    ((pos + turn * drawn.0).to_array().map(f64::from), turn * drawn.1)
}

/// How far what moved at `since` is on its way.
fn going(now: f64, since: f64) -> f32 {
    (((now - since) / PACE) as f32).clamp(0.0, 1.0)
}

fn unit(q: [f32; 4]) -> Quat {
    let q = Quat::from_array(q);
    if q.length_squared() > 1e-6 && q.is_finite() { q.normalize() } else { Quat::IDENTITY }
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
    /// What scene geometry is painted with.
    pub fn paint(&self) -> &Materials {
        &self.materials
    }

    /// Moves an already-spawned static layer from its baked `spawn_tf` to `cur_tf` on the GPU
    /// without despawning entities or re-uploading vertex buffers; `ticked` if the world's clock
    /// moved it (drawn between its ticks, `Motion`).
    pub fn set_layer_reloc(&mut self, owner: u32, spawn_tf: PlacementTransform, cur_tf: PlacementTransform, ticked: bool) {
        let was = self.layer_reloc.get(&owner).map_or(spawn_tf, |e| e.1);
        if let Some(paced) = &self.paced {
            let from = self.shift(owner).map_or(was, |s| s.drawn);
            let since = paced.now;
            self.paced.as_mut().expect("as just seen").layers.insert(owner, (from, since));
            self.layer_reloc.entry(owner).and_modify(|e| e.1 = cur_tf).or_insert((spawn_tf, cur_tf));
            return;
        }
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

    /// A shared world's moves drawn `dt` further on (`Paced`).
    pub fn go_on(&mut self, dt: f32) {
        if let Some(paced) = &mut self.paced {
            paced.now += f64::from(dt);
            let now = paced.now;
            paced.layers.retain(|_, (_, since)| now - *since < PACE);
        }
    }

    /// The falls a shared world told of drawn here, `falling` those it still has falling, `at` where
    /// each element now is.
    pub fn falls_shown(&mut self, told: Vec<FallingElement>, falling: &[FallingElement], at: &dyn Fn(u32) -> Option<PlacementTransform>) {
        let Some(paced) = &mut self.paced else { return };
        for fall in told {
            // Guessed, and guessed again as a line came first: one fall.
            if paced.falls.get(&fall.id).is_none_or(|f| f.fall.end() != fall.end()) {
                // Settled further, it goes on from where it began.
                let same = paced.falls.get(&fall.id).filter(|f| (f.fall.from_pos, f.fall.from_rot) == (fall.from_pos, fall.from_rot));
                let began = same.map_or(paced.now, |f| f.began);
                paced.falls.insert(fall.id, Fall { fall, began, landed: false });
            }
        }
        let now = paced.now;
        paced.falls.retain(|id, f| {
            f.landed = !falling.iter().any(|x| x.id == *id);
            now - f.began < f64::from(f.fall.duration) && at(*id) == Some(f.fall.end())
        });
    }

    /// Where the layer of `owner` was made and where it now is, if it is elsewhere or falls.
    fn moved(&self, owner: u32) -> Option<(PlacementTransform, PlacementTransform)> {
        if let Some(fall) = self.paced.as_ref().and_then(|p| p.falls.get(&owner)) {
            return Some((fall.made_at(), fall.made_at()));
        }
        self.layer_reloc.get(&owner).copied()
    }

    /// From where the layer of `owner` is to where it is drawn, while the clock moves it.
    pub fn shift(&self, owner: u32) -> Option<Shift> {
        if let Some(paced) = &self.paced {
            if let Some(fall) = paced.falls.get(&owner) {
                return Some(Shift { at: fall.made_at(), drawn: fall.drawn(paced.now) });
            }
            let (from, since) = *paced.layers.get(&owner)?;
            let at = self.layer_reloc.get(&owner)?.1;
            return Some(Shift { at, drawn: between(from, at, going(paced.now, since)) });
        }
        let from = *self.motion.from.get(&owner)?;
        let at = self.layer_reloc.get(&owner)?.1;
        Some(Shift { at, drawn: between(from, at, self.motion.fraction) })
    }

    /// Whether any layer is drawn elsewhere than it was made (moved, falling, bobbing).
    pub fn any_moved(&self) -> bool {
        !self.layer_reloc.is_empty() || self.paced.as_ref().is_some_and(|p| !p.falls.is_empty())
    }

    /// From `at`, where the element `owner` is, to where its layer is drawn (between the clock's
    /// ticks, falling, bobbing): what goes with the element as the world has it (who sits in it)
    /// is drawn with its layer. `None` if it is drawn where it was made.
    pub fn shown_from(&self, owner: u32, at: PlacementTransform) -> Option<Shift> {
        let shown = self.moved(owner)?.1;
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
    let sides = Sides::of(m);
    let mut acc = BatchAccum::default();
    acc.push_instance(m, &sides, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);
    acc.finish(f64::INFINITY, true).map(|b| b.mesh)
}

struct MergedBatch {
    mesh: Mesh,
    triangles: usize,
    center: [f64; 3],
    radius: f64,
    cull_dist: f64,
    cast_shadows: bool,
}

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

impl Default for BatchAccum {
    /// Holding nothing: its bounds take up the first point given.
    fn default() -> Self {
        BatchAccum {
            positions: Vec::new(),
            normals: Vec::new(),
            colors: Vec::new(),
            uvs: Vec::new(),
            which: Vec::new(),
            indices: Vec::new(),
            lo: [f32::INFINITY; 3],
            hi: [f32::NEG_INFINITY; 3],
            max_item_r: 0.0,
        }
    }
}

impl BatchAccum {
    fn push_instance(&mut self, m: &MeshData, sides: &Sides, pos: Vec3, rot: Quat, sc: Vec3) {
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
            for ((lo, hi), c) in self.lo.iter_mut().zip(&mut self.hi).zip(pa) {
                *lo = lo.min(c);
                *hi = hi.max(c);
            }
            let n = (rot * (Vec3::from_array(v.normal) * inv_sc)).normalize_or(Vec3::Y);
            self.positions.push(pa);
            self.normals.push(n.to_array());
            self.colors.push(vertex_color(v.material, v.tint));
            self.uvs.push(properties(v.material));
            self.which.push([v.material as u8 as f32, if sides.leaf[i] { LEAF } else { 0.0 }]);
        }
        let back_base = self.positions.len() as u32;
        for i in sides.twinned() {
            let src = front_base as usize + i;
            self.positions.push(self.positions[src]);
            self.normals.push(self.normals[src].map(|n| -n));
            self.colors.push(self.colors[src]);
            self.uvs.push(self.uvs[src]);
            self.which.push(self.which[src]);
        }
        sides.indices(m, front_base, back_base, mirror, &mut self.indices);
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

/// Builds static batches for one scene layer.
///
/// For base area tiles (`is_area == true`), splits non-solid decorative foliage/details into 16 m
/// spatial cells by bounding radius tier so multi-tile worlds cull sub-pixel distant ferns,
/// flowers, and leaf clusters cleanly while keeping solid structures and large landmarks visible
/// to the horizon.
fn build_static_batches(scene: &Scene, is_area: bool) -> Vec<MergedBatch> {
    let sides: Vec<Sides> = scene.meshes.iter().map(Sides::of).collect();
    let bounds: Vec<_> = scene.meshes.iter().map(mesh_local_bounds).collect();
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
        let (lo, hi) = bounds[inst.mesh as usize];
        let sc = Vec3::from_array(inst.scale);
        let half_ext = Vec3::new(
            0.5 * (hi[0] - lo[0]) * sc.x.abs(),
            0.5 * (hi[1] - lo[1]) * sc.y.abs(),
            0.5 * (hi[2] - lo[2]) * sc.z.abs(),
        );
        let item_r = half_ext.length();

        let (tier, cx, cz) = if !is_area || inst.solid || item_r >= 1.8 {
            (2u8, 0, 0)
        } else if item_r < 0.45 {
            (0u8, (inst.pos[0] / 16.0).floor() as i32, (inst.pos[2] / 16.0).floor() as i32)
        } else {
            (1u8, (inst.pos[0] / 16.0).floor() as i32, (inst.pos[2] / 16.0).floor() as i32)
        };

        let acc = buckets.entry((tier, cx, cz)).or_default();
        acc.max_item_r = acc.max_item_r.max(item_r);

        let q = Quat::from_array(inst.rot);
        let rot = if q.length_squared() > 1e-6 { q.normalize() } else { Quat::IDENTITY };
        let pos = Vec3::from_array(inst.pos);
        acc.push_instance(m, &sides[inst.mesh as usize], pos, rot, sc);
    }

    let mut out = Vec::with_capacity(buckets.len());
    for ((tier, _, _), acc) in buckets {
        let cull_dist = match tier {
            0 => (acc.max_item_r as f64 * DETAIL_REACH).clamp(32.0, 90.0),
            1 => acc.max_item_r as f64 * DETAIL_REACH,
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
    let sides: Vec<Sides> = scene.meshes.iter().map(Sides::of).collect();
    let mut acc = BatchAccum::default();
    for inst in &scene.instances {
        if static_only && inst.id != 0 {
            continue;
        }
        let Some(m) = scene.meshes.get(inst.mesh as usize) else { continue };
        if m.vertices.is_empty() || m.indices.is_empty() {
            continue;
        }
        let q = Quat::from_array(inst.rot);
        let rot = if q.length_squared() > 1e-6 { q.normalize() } else { Quat::IDENTITY };
        let sc = Vec3::from_array(inst.scale);
        let pos = Vec3::from_array(inst.pos);
        acc.push_instance(m, &sides[inst.mesh as usize], pos, rot, sc);
    }
    acc.finish(f64::INFINITY, true).map(|b| (b.mesh, b.triangles))
}

/// How much a light shows. The picture is exposed for the day, at which a lantern drawn at its true
/// lumens adds less than a hundredth of what the sky gives in the shade: no lamp would light a room.
/// What is drawn is this many times the middle between what a light gives and how far it says it
/// reaches, `√lumens · metres`, which grows with a lamp's size as its lumens do.
const LAMPS: f32 = 480.0;

pub fn light_components(l: &Light, eye: [f64; 3], scale: f64) -> (PointLight, Transform) {
    let s = scale as f32;
    let pl = PointLight {
        color: Color::srgb(l.color[0], l.color[1], l.color[2]),
        intensity: (LAMPS * l.intensity.sqrt() * l.radius * s * s).min(1e9),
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
    materials: Materials,
    areas: &[(u32, Scene)],
    world: &SceneWorld,
) -> SceneVisuals {
    let mut visuals = SceneVisuals {
        materials,
        away: None,
        layer_meshes: HashMap::new(),
        layer_entities: HashMap::new(),
        layer_triangles: HashMap::new(),
        hanging: HashMap::new(),
        heads: HashMap::new(),
        oars: Default::default(),
        layer_reloc: HashMap::new(),
        light_entities: HashMap::new(),
        triangles: 0,
        last_origin: [f64::NAN; 3],
        last_scale: f64::NAN,
        motion: Motion::default(),
        paced: None,
    };
    for (owner, scene) in areas {
        spawn_layer(commands, meshes, &mut visuals, *owner, scene, world, None);
    }
    visuals
}

/// Uploads and spawns one scene layer (`owner = 0` for base area, `owner > 0` for a placed element,
/// which stands as `made` in `scene`).
pub fn spawn_layer(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    visuals: &mut SceneVisuals,
    owner: u32,
    scene: &Scene,
    world: &SceneWorld,
    made: Option<PlacementTransform>,
) {
    despawn_layer(commands, visuals, owner);

    let mut entities = Vec::new();
    let mut tris = 0usize;
    let is_area = is_area_owner(owner);

    // What hangs is drawn by itself, for it hangs otherwise as the rest is tipped (`hang`).
    let without;
    let scene = if let Some(made) = made.filter(|_| !is_area && hanging::any(scene)) {
        let (rest, hung) = hanging::taken(scene, made);
        without = rest;
        if !hung.is_empty() {
            let mesh = meshes.add(Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD));
            entities.push(
                commands
                    .spawn((
                        Mesh3d(mesh.clone()),
                        MeshMaterial3d(visuals.materials.opaque.clone()),
                        Transform::default(),
                        Visibility::Hidden,
                        SceneNode,
                        HangingMesh { owner },
                    ))
                    .id(),
            );
            visuals.hanging.insert(owner, Hanging { hung, sides: None, made, mesh, drawn: None, under: Under::default() });
        }
        for inst in without.instances.iter().filter(|i| i.id != 0) {
            let Some(mesh) = without.meshes.get(inst.mesh as usize) else { continue };
            if let (Some(at), Some(hung)) = (hanging::hangs(mesh), Hung::whole(mesh, inst, made)) {
                visuals.heads.insert((owner, inst.mesh), Head { at: Vec3::from_array(at), hung: [hung], under: Under::default(), drawn: None, laid: None });
            }
        }
        &without
    } else {
        scene
    };

    for batch in build_static_batches(scene, is_area) {
        tris += batch.triangles;
        let mut ec = commands.spawn((
            Mesh3d(meshes.add(batch.mesh)),
            MeshMaterial3d(visuals.materials.opaque.clone()),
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
    let mesh_handles: Vec<Option<LayerMesh>> = scene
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
                MeshMaterial3d(visuals.materials.opaque.clone()),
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
    visuals.hanging.remove(&owner);
    visuals.heads.retain(|k, _| k.0 != owner);
    visuals.layer_reloc.remove(&owner);
    visuals.motion.from.remove(&owner);
    visuals.motion.began.remove(&owner);
    if let Some(paced) = &mut visuals.paced {
        paced.layers.remove(&owner);
        paced.instances.retain(|k, _| k.0 != owner);
    }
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
        (&StaticSceneMesh, &mut Transform, &mut Visibility, &mut MeshMaterial3d<SurfaceMaterial>),
        (With<SceneNode>, Without<DynamicInstance>, Without<SceneLight>, Without<Camera3d>, Without<crate::Sun>),
    >,
    dynamic_q: &mut Query<
        (&DynamicInstance, &mut Transform, &mut Visibility, &mut Mesh3d, &mut MeshMaterial3d<SurfaceMaterial>),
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
    for (sm, mut tf, mut vis, mut material) in static_q.iter_mut() {
        // How far out of its reach: nought and more, it is not drawn; in the last of it, it fades.
        let out = if sm.cull_dist.is_finite() {
            let d = (0..3).map(|a| (sm.center[a] - player_eye[a]).powi(2)).sum::<f64>().sqrt();
            let limit = sm.cull_dist * detail_scale + sm.radius;
            (d / limit - 1.0) / DETAIL_FADE
        } else {
            f64::NEG_INFINITY
        };
        let show = out < 0.0 && visuals.away != Some(sm.owner);
        if show {
            let want = if out > -1.0 { visuals.materials.outgoing((1.0 + out) as f32) } else { &visuals.materials.opaque };
            if material.0 != *want {
                material.0 = want.clone();
            }
        }
        let target_vis = if show { Visibility::Visible } else { Visibility::Hidden };
        let newly_shown = *vis != Visibility::Visible && show;
        vis.set_if_neq(target_vis);
        if !show {
            continue;
        }
        visible_static_tris += sm.triangles;
        if let Some((baked, at)) = visuals.moved(sm.owner) {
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

    let mut paced = visuals.paced.as_mut().map(|p| (std::mem::take(&mut p.instances), p.now));
    for (di, mut tf, mut vis, mut mesh3d, mut material) in dynamic_q.iter_mut() {
        let key = (di.owner, di.id);
        let Some(live) = world.dynamic.get(&key) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        if !live.visible || visuals.away == Some(di.owner) {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        }
        let drawn = live.drawn();
        let shift = visuals.shift(di.owner);
        let (p, q) = match &mut paced {
            Some((instances, now)) => on_its_way(instances, *now, key, drawn, visuals.moved(di.owner).map(|m| m.1)),
            None => (drawn.pos.map(|c| c as f64), unit(drawn.rot)),
        };
        let (mut p, mut q) = (shift.map_or(p, |s| s.point(p)), shift.map_or(q, |s| s.rotation(q)));
        if let Some(turn) = visuals.oars.get(&key) {
            q = Quat::from_array(*turn) * q;
        }
        // What hangs is turned back upright about where it hangs from, however its element is tipped; and lies on
        // what is under it, where that is nearer than it is long.
        if let Some(head) = visuals.heads.get(&(di.owner, drawn.mesh))
            && let Some(stands) = shift.map(|s| s.drawn).or_else(|| visuals.moved(di.owner).map(|m| m.1)).or_else(|| world.layer_at(di.owner))
        {
            let (laid, up) = head.laid.map_or((Quat::IDENTITY, 0.0), |(turn, up)| (Quat::from_array(turn), up));
            let right = laid * unit(hanging::righted(stands.rot));
            let off = q * (head.at * Vec3::from_array(drawn.scale));
            let to = off - right * off + Vec3::Y * up;
            p = [p[0] + f64::from(to.x), p[1] + f64::from(to.y), p[2] + f64::from(to.z)];
            q = right * q;
        }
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
        let next_tf = Transform {
            translation: Vec3::new(((p[0] - origin[0]) * scale) as f32, ((p[1] - origin[1]) * scale) as f32, ((p[2] - origin[2]) * scale) as f32),
            rotation: q,
            scale: Vec3::from_array(drawn.scale) * s,
        };
        if *tf != next_tf {
            *tf = next_tf;
        }
        // Placed at a mirroring scale, its triangles are wound the other way.
        let mirrored = drawn.scale.iter().product::<f32>() < 0.0;
        let want = if mirrored { &visuals.materials.mirrored } else { &visuals.materials.opaque };
        if material.0 != *want {
            material.0 = want.clone();
        }
        if let Some(Some((handle, _))) = visuals.layer_meshes.get(&di.owner).and_then(|v| v.get(drawn.mesh as usize))
            && mesh3d.0 != *handle
        {
            mesh3d.0 = handle.clone();
        }
    }

    if let (Some(p), Some((instances, _))) = (&mut visuals.paced, paced) {
        p.instances = instances;
    }

    // Despawn lights removed by SetLight(intensity == 0) or despawned layers.
    let removed: Vec<(u32, u32)> = visuals.light_entities.keys().copied().filter(|k| !world.lights.contains_key(k)).collect();
    for key in removed {
        if let Some(entity) = visuals.light_entities.remove(&key) {
            commands.entity(entity).despawn();
        }
    }

    // Update existing lights, fading out those far past what they light.
    for (sl, mut tf, mut pl, mut vis) in light_q.iter_mut() {
        if let Some(l) = world.lights.get(&(sl.owner, sl.id)) {
            let mut l = *l;
            if let Some(s) = visuals.shift(sl.owner) {
                l.pos = s.point(l.pos.map(|c| c as f64)).map(|c| c as f32);
            }
            let d = (0..3).map(|a| (l.pos[a] as f64 - player_eye[a]).powi(2)).sum::<f64>().sqrt();
            let reach = (l.radius as f64 * 6.0 + 40.0).max(90.0);
            let left = ((1.0 - d / reach) / LIGHT_FADE).clamp(0.0, 1.0);
            vis.set_if_neq(if left > 0.0 { Visibility::Visible } else { Visibility::Hidden });
            if left <= 0.0 {
                continue;
            }
            let (mut next_pl, next_tf) = light_components(&l, origin, scale);
            next_pl.intensity *= left as f32;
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

/// Draws what hangs of each element as it hangs where the element is drawn, along the ground where
/// that is nearer than it is long: made again as the element tips, or the ground beneath changes.
pub fn hang(
    time: Res<Time>,
    player: Res<crate::Player>,
    mut world: NonSendMut<crate::Live>,
    mut commands: Commands,
    mut visuals: ResMut<SceneVisuals>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut hanging_q: Query<(&HangingMesh, &mut Transform)>,
) {
    let world: &mut World = &mut world.0;
    let visuals = &mut *visuals;
    let (now, origin, scale) = (time.elapsed_secs_f64(), player.origin, f64::from(crate::DRAWN_AS / player.body.size));
    let eye = player.eye.unwrap_or(player.body.eye());
    // One thing's ground a frame: in a wood, each in its turn.
    let mut turn = true;
    let near = |at: PlacementTransform| (0..3).map(|a| (f64::from(at.pos[a]) - eye[a]).powi(2)).sum::<f64>().sqrt() < GROUND_WITHIN;
    let mut heads = std::mem::take(&mut visuals.heads);
    for (&(owner, _), head) in heads.iter_mut() {
        let Some(stands) = visuals.moved(owner).map(|m| m.1).or_else(|| world.scene.layer_at(owner)) else { continue };
        let at = visuals.shift(owner).map_or(stands, |s| s.drawn);
        let again = near(at) && head.under.look(world, owner, &head.hung, at, stands, now, &mut turn);
        if again || head.drawn.is_none_or(|was| hangs_otherwise(was, at, head.under.ground.is_some())) {
            head.laid = head.under.ground().and_then(|g| head.hung[0].laid(at, g));
            head.drawn = Some(at);
        }
    }
    visuals.heads = heads;
    for (h, mut tf) in hanging_q.iter_mut() {
        let Some(mut hangs) = visuals.hanging.remove(&h.owner) else { continue };
        let stands = visuals.moved(h.owner).map_or(hangs.made, |m| m.1);
        let at = visuals.shift(h.owner).map_or(stands, |s| s.drawn);
        let again = near(at) && hangs.under.look(world, h.owner, &hangs.hung, at, stands, now, &mut turn);
        let moved = |was: PlacementTransform| hangs_otherwise(was, at, hangs.under.ground.is_some());
        if again || hangs.drawn.is_none_or(moved) {
            let made = hanging::shown(&hangs.hung, at, hangs.under.ground());
            let sides = hangs.sides.get_or_insert_with(|| Sides::of(&made));
            let mut acc = BatchAccum::default();
            acc.push_instance(&made, sides, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);
            if let Some(batch) = acc.finish(f64::INFINITY, true) {
                let first = hangs.drawn.is_none();
                let _ = meshes.insert(&hangs.mesh, batch.mesh);
                if first && let Some(entity) = visuals.layer_entities.get(&h.owner).and_then(|e| e.first()) {
                    commands.entity(*entity).insert(Visibility::Visible);
                }
            }
            hangs.drawn = Some(at);
        }
        let next = Transform {
            translation: Vec3::from_array([0, 1, 2].map(|a| ((f64::from(at.pos[a]) - origin[a]) * scale) as f32)),
            rotation: Quat::IDENTITY,
            scale: Vec3::splat(scale as f32),
        };
        tf.set_if_neq(next);
        visuals.hanging.insert(h.owner, hangs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lantern a step away gives about as much as the sky does in the shade, and less than the sun;
    /// and one a tenth as big gives as much a tenth of a step away.
    #[test]
    fn a_lamp_shows_by_day_at_every_size() {
        let lantern = Light { id: 1, pos: [0.0; 3], color: [1.0; 3], intensity: 85.0, radius: 9.0 };
        let small = Light { intensity: 0.85, radius: 0.9, ..lantern };
        let lux = |l: &Light, away: f32| light_components(l, [0.0; 3], 1.0).0.intensity / (4.0 * std::f32::consts::PI * away * away);
        assert!((1500.0..9000.0).contains(&lux(&lantern, 1.0)), "{}", lux(&lantern, 1.0));
        assert!((lux(&small, 0.1) / lux(&lantern, 1.0) - 1.0).abs() < 1e-3);
    }

    fn visuals() -> SceneVisuals {
        SceneVisuals {
            away: None,
            materials: Materials::new(&mut Assets::default()),
            layer_meshes: HashMap::new(),
            layer_entities: HashMap::new(),
            layer_triangles: HashMap::new(),
            hanging: HashMap::new(),
            heads: HashMap::new(),
            oars: Default::default(),
            layer_reloc: HashMap::new(),
            light_entities: HashMap::new(),
            triangles: 0,
            last_origin: [0.0; 3],
            last_scale: 1.0,
            motion: Motion::default(),
            paced: Some(Paced::default()),
        }
    }

    fn at(x: f32) -> PlacementTransform {
        PlacementTransform::with_rot([x, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], 1.0)
    }

    #[test]
    fn a_car_goes_evenly_between_a_servers_lines() {
        let mut v = visuals();
        let (mut x, mut last, mut steps) = (0.0, 0.0, Vec::new());
        for frame in 0..180 {
            v.go_on(1.0 / 60.0);
            // A line every third frame, each of half a metre (10 m/s); now and then one is late.
            let lines = match frame % 30 {
                9 => 0,
                10 => 1,
                f => i32::from(f % 3 == 0),
            };
            for _ in 0..lines {
                v.set_layer_reloc(5, at(x), at(x + 0.5), false);
                x += 0.5;
            }
            let drawn = v.shift(5).map_or(x, |s| s.drawn.pos[0]);
            steps.push(drawn - last);
            last = drawn;
        }
        let (least, most) = steps[60..].iter().fold((f32::MAX, f32::MIN), |(l, m), s| (l.min(*s), m.max(*s)));
        assert!(least > 0.08 && most < 0.26, "{least} to {most} m a frame, of 0.167");
        assert!((last - x).abs() < 0.6, "drawn at {last}, it is at {x}");
    }

    #[test]
    fn a_fall_is_drawn_to_its_end_though_the_next_line_ends_it() {
        let mut v = visuals();
        let fall = FallingElement { id: 5, from_pos: [0.0, 3.0, 0.0], from_rot: [0.0, 0.0, 0.0, 1.0], to_pos: [0.0; 3], to_rot: [0.0, 0.0, 0.0, 1.0], scale: 1.0, elapsed: 0.0, duration: 0.8, pivot: None, with: None };
        v.falls_shown(vec![fall], &[fall], &|_| Some(fall.end()));
        let mut last = 3.0;
        for _ in 0..40 {
            v.go_on(1.0 / 60.0);
            // Guessed again, it goes on; landed, as the world has it.
            v.falls_shown(vec![fall], &[], &|_| Some(fall.end()));
            let s = v.shift(5).expect("it falls");
            assert_eq!(s.at, fall.end(), "its layer is made where it lies");
            assert!(s.drawn.pos[1] <= last);
            last = s.drawn.pos[1];
        }
        assert!(last < 1.0, "{last}");
        v.go_on(0.5);
        v.falls_shown(Vec::new(), &[], &|_| Some(fall.end()));
        assert!(v.shift(5).is_none());
    }
}
