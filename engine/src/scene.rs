//! Runtime procedural scene state, multi-layer composable element isolation, dynamic instance
//! collision, and crosshair targeting.
//!
//! Keeps track of the base area (`owner = 0`) and every placed standalone `.wasm` element
//! (`owner = placement_id > 0`), applies validated `Command`s emitted by `tick` / `interact`
//! strictly within each owner's namespace, and wraps any `Region` (`Combined`) so `Body::step`
//! and `body::look` automatically walk on and collide with solid procedural meshes alongside the
//! SDF terrain.

use std::collections::{BTreeMap, HashMap};
use crate::math::Exact;

use crate::compose::PlacementTransform;
use crate::mesh_sdf::MeshSdf;
use crate::{Answer, Command, Description, ElementBounds, Instance, Light, Material, MeshData, Region, Result, Scene};

/// Owner namespace reserved for the base area's own `Scene` (tile 0). Placed elements use `1..AREA_OWNER_BASE`.
pub const BASE_OWNER: u32 = 0;

/// Owner namespace prefix reserved for additional base area tiles (`tile_idx >= 1`) in a multi-area `Atlas`.
pub const AREA_OWNER_BASE: u32 = 0x8000_0000;

/// Owner ID for area tile `index` (`0` → `BASE_OWNER`, `k >= 1` → `AREA_OWNER_BASE + k`).
#[inline]
pub fn tile_owner(index: usize) -> u32 {
    if index == 0 { BASE_OWNER } else { AREA_OWNER_BASE + index as u32 }
}

/// Whether `owner` belongs to a base area tile rather than a player-placed standalone element.
#[inline]
pub fn is_area_owner(owner: u32) -> bool {
    owner == BASE_OWNER || owner >= AREA_OWNER_BASE
}

/// Compact AABB BVH node over `MeshBounds::tris` for O(log N) triangle distance queries.
#[derive(Clone, Debug)]
struct BvhNode {
    lo: [f32; 3],
    hi: [f32; 3],
    /// Leaf: `count > 0` indexes `tris[first..first + count]`; Branch: `count == 0`, children are
    /// `first` (left) and `first + 1` (right).
    first: u32,
    count: u32,
}

type SceneTri = ([f32; 3], [f32; 3], [f32; 3], Material);

/// Precomputed local AABB, triangle data, and AABB BVH for one mesh, for fast collision & raycasting.
#[derive(Clone, Debug)]
struct MeshBounds {
    lo: [f32; 3],
    hi: [f32; 3],
    /// Triangles as `(a, b, c, material)`, reordered in BVH leaf order.
    tris: Vec<SceneTri>,
    bvh: Vec<BvhNode>,
    /// Whether all of it gives way to a solid moving through it (`Material::gives_way`: a lily pad of
    /// leaf the raft glides over), as the same in an area's `sample` does.
    gives_way: bool,
}

impl MeshBounds {
    fn from_mesh(m: &MeshData) -> MeshBounds {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for v in &m.vertices {
            for a in 0..3 {
                lo[a] = lo[a].least(v.pos[a]);
                hi[a] = hi[a].most(v.pos[a]);
            }
        }
        if m.vertices.is_empty() {
            lo = [0.0; 3];
            hi = [0.0; 3];
        }
        let mut tris = Vec::with_capacity(m.indices.len() / 3);
        for t in m.indices.as_chunks::<3>().0 {
            let va = &m.vertices[t[0] as usize];
            let vb = &m.vertices[t[1] as usize];
            let vc = &m.vertices[t[2] as usize];
            tris.push((va.pos, vb.pos, vc.pos, va.material));
        }
        let mut bvh = Vec::new();
        if !tris.is_empty() {
            let n = tris.len();
            bvh.reserve(n);
            bvh.push(BvhNode { lo, hi, first: 0, count: 0 });
            build_bvh(&mut tris, &mut bvh, 0, 0, n);
        }
        let gives_way = !tris.is_empty() && tris.iter().all(|t| t.3.gives_way());
        MeshBounds { lo, hi, tris, bvh, gives_way }
    }

    /// Returns nearest `(local_dist, material)` strictly less than `best_local`, pruned by BVH.
    fn nearest_local(&self, p: [f32; 3], mut best_local: f32) -> Option<(f32, Material)> {
        if self.bvh.is_empty() {
            return None;
        }
        let mut hit: Option<(f32, Material)> = None;
        let mut stack = [0usize; 64];
        let mut sp = 0usize;
        let root_d = aabb_distance(p, self.bvh[0].lo, self.bvh[0].hi);
        if root_d >= best_local {
            return None;
        }
        stack[sp] = 0;
        sp += 1;
        while sp > 0 {
            sp -= 1;
            let node = &self.bvh[stack[sp]];
            if aabb_distance(p, node.lo, node.hi) >= best_local {
                continue;
            }
            if node.count > 0 {
                let start = node.first as usize;
                let end = start + node.count as usize;
                for &(ta, tb, tc, mat) in &self.tris[start..end] {
                    let d = point_triangle_distance(p, ta, tb, tc);
                    if d < best_local {
                        best_local = d;
                        hit = Some((d, mat));
                    }
                }
            } else {
                let left = node.first as usize;
                let right = left + 1;
                let dl = aabb_distance(p, self.bvh[left].lo, self.bvh[left].hi);
                let dr = aabb_distance(p, self.bvh[right].lo, self.bvh[right].hi);
                // Push farther child first so nearer child is explored first, shrinking `best_local`.
                if dl <= dr {
                    if dr < best_local && sp < stack.len() {
                        stack[sp] = right;
                        sp += 1;
                    }
                    if dl < best_local && sp < stack.len() {
                        stack[sp] = left;
                        sp += 1;
                    }
                } else {
                    if dl < best_local && sp < stack.len() {
                        stack[sp] = left;
                        sp += 1;
                    }
                    if dr < best_local && sp < stack.len() {
                        stack[sp] = right;
                        sp += 1;
                    }
                }
            }
        }
        hit
    }

    /// Returns nearest `(t, triangle)` strictly less than `best_t` along ray `(ro, rd)`, pruned by BVH.
    fn raycast_local(&self, ro: [f32; 3], rd: [f32; 3], mut best_t: f32) -> Option<(f32, SceneTri)> {
        if self.bvh.is_empty() {
            return None;
        }
        ray_aabb(ro, rd, self.bvh[0].lo, self.bvh[0].hi, best_t)?;
        let mut hit: Option<(f32, SceneTri)> = None;
        let mut stack = [0usize; 64];
        let mut sp = 1usize;
        stack[0] = 0;
        while sp > 0 {
            sp -= 1;
            let node = &self.bvh[stack[sp]];
            if ray_aabb(ro, rd, node.lo, node.hi, best_t).is_none() {
                continue;
            }
            if node.count > 0 {
                let start = node.first as usize;
                let end = start + node.count as usize;
                for &tri in &self.tris[start..end] {
                    if let Some(t) = ray_triangle(ro, rd, tri.0, tri.1, tri.2, best_t) {
                        best_t = t;
                        hit = Some((t, tri));
                    }
                }
            } else {
                let left = node.first as usize;
                let right = left + 1;
                let tl = ray_aabb(ro, rd, self.bvh[left].lo, self.bvh[left].hi, best_t);
                let tr = ray_aabb(ro, rd, self.bvh[right].lo, self.bvh[right].hi, best_t);
                match (tl, tr) {
                    (Some(dl), Some(dr)) => {
                        if dl <= dr {
                            if sp < stack.len() {
                                stack[sp] = right;
                                sp += 1;
                            }
                            if sp < stack.len() {
                                stack[sp] = left;
                                sp += 1;
                            }
                        } else {
                            if sp < stack.len() {
                                stack[sp] = left;
                                sp += 1;
                            }
                            if sp < stack.len() {
                                stack[sp] = right;
                                sp += 1;
                            }
                        }
                    }
                    (Some(_), None) => {
                        if sp < stack.len() {
                            stack[sp] = left;
                            sp += 1;
                        }
                    }
                    (None, Some(_)) => {
                        if sp < stack.len() {
                            stack[sp] = right;
                            sp += 1;
                        }
                    }
                    (None, None) => {}
                }
            }
        }
        hit
    }
}

fn build_bvh(tris: &mut [SceneTri], nodes: &mut Vec<BvhNode>, node_idx: usize, start: usize, end: usize) {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for &(a, b, c, _) in &tris[start..end] {
        for p in [a, b, c] {
            for ax in 0..3 {
                lo[ax] = lo[ax].least(p[ax]);
                hi[ax] = hi[ax].most(p[ax]);
            }
        }
    }
    let count = end - start;
    if count <= 6 {
        nodes[node_idx] = BvhNode { lo, hi, first: start as u32, count: count as u32 };
        return;
    }
    let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
        0
    } else if ext[1] >= ext[2] {
        1
    } else {
        2
    };
    let mid = start + count / 2;
    let slice = &mut tris[start..end];
    slice.select_nth_unstable_by(mid - start, |x, y| {
        let cx = x.0[axis] + x.1[axis] + x.2[axis];
        let cy = y.0[axis] + y.1[axis] + y.2[axis];
        cx.total_cmp(&cy)
    });
    let left_idx = nodes.len();
    nodes.push(BvhNode { lo: [0.0; 3], hi: [0.0; 3], first: 0, count: 0 });
    nodes.push(BvhNode { lo: [0.0; 3], hi: [0.0; 3], first: 0, count: 0 });
    nodes[node_idx] = BvhNode { lo, hi, first: left_idx as u32, count: 0 };
    build_bvh(tris, nodes, left_idx, start, mid);
    build_bvh(tris, nodes, left_idx + 1, mid, end);
}

/// Live state of one placed instance (static or dynamic), stored in world coordinates.
#[derive(Clone, Debug)]
pub struct LiveInstance {
    pub owner: u32,
    pub instance: Instance,
    pub visible: bool,
    pub world_lo: [f32; 3],
    pub world_hi: [f32; 3],
    /// Conservative minimum uniform scale for transforming local distances to world space.
    pub min_scale: f32,
    /// Where it is drawn, if not where it is (`instance`): a solid's motion only shown, within its
    /// band about where it rests (bobbing, rocking; `WORLD_PLAN.md`, phase P). Never collided with.
    pub shown: Option<Instance>,
    /// Where it is in its owner's own frame, as last put there (by its script, or by the world):
    /// what it is placed from again when its owner moves, so a wheel turned or a door opened stays
    /// so however far its element goes, and nothing drifts however often it goes.
    pub local: Instance,
    /// Whether it is a part its element's script moves (`MeshData::moves`), not of its body.
    pub moves: bool,
}

impl LiveInstance {
    fn new(owner: u32, local: Instance, instance: Instance, bounds: &MeshBounds, moves: bool) -> LiveInstance {
        let mut live = LiveInstance { owner, instance, visible: true, world_lo: [0.0; 3], world_hi: [0.0; 3], min_scale: 1.0, shown: None, local, moves };
        live.recompute_aabb(bounds);
        live
    }

    /// Where it is drawn: where it is shown, else where it is.
    pub fn drawn(&self) -> &Instance {
        self.shown.as_ref().unwrap_or(&self.instance)
    }

    fn recompute_aabb(&mut self, bounds: &MeshBounds) {
        let mut wlo = [f32::INFINITY; 3];
        let mut whi = [f32::NEG_INFINITY; 3];
        for sx in [bounds.lo[0], bounds.hi[0]] {
            for sy in [bounds.lo[1], bounds.hi[1]] {
                for sz in [bounds.lo[2], bounds.hi[2]] {
                    let scaled = [sx * self.instance.scale[0], sy * self.instance.scale[1], sz * self.instance.scale[2]];
                    let rot = quat_rotate(self.instance.rot, scaled);
                    for a in 0..3 {
                        let c = rot[a] + self.instance.pos[a];
                        wlo[a] = wlo[a].least(c);
                        whi[a] = whi[a].most(c);
                    }
                }
            }
        }
        self.world_lo = wlo;
        self.world_hi = whi;
        self.min_scale = self.instance.scale[0].abs().least(self.instance.scale[1].abs()).least(self.instance.scale[2].abs()).most(1e-4);
    }
}

/// A solid in mesh coordinates, shared by every pose of its instances.
fn solid_mesh(mesh: &MeshData) -> Option<MeshSdf> {
    MeshSdf::from_all_solids(&Scene {
        meshes: vec![mesh.clone()],
        instances: vec![Instance { id: 0, mesh: 0, pos: [0.0; 3], rot: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], solid: true }],
        lights: Vec::new(),
    })
}

/// Live procedural scene state + collision & raycast queries across base area (`owner = 0`) and
/// any number of placed standalone elements (`owner > 0`).
#[derive(Clone, Debug, Default)]
pub struct SceneWorld {
    /// Local mesh collision bounds, namespaced per owner.
    bounds: HashMap<u32, Vec<MeshBounds>>,
    /// Solid static instances (`id == 0, solid == true`), keyed by owner for clean removal.
    solid_static: BTreeMap<u32, Vec<LiveInstance>>,
    /// Per-owner aggregate world AABB over `solid_static[owner]` for fast whole-tile/element reject.
    solid_static_bounds: HashMap<u32, ([f32; 3], [f32; 3])>,
    /// Non-solid static instances belonging to placed elements (`owner > 0`) for removal picking.
    placed_static: BTreeMap<u32, Vec<LiveInstance>>,
    /// All dynamic instances (`id > 0`), keyed by `(owner, local_id)`.
    pub dynamic: BTreeMap<(u32, u32), LiveInstance>,
    /// Active point lights, keyed by `(owner, local_id)`.
    pub lights: HashMap<(u32, u32), Light>,
    /// The same lights in their owners' own frames, as last set: what they are placed from again
    /// when their owner moves.
    light_local: HashMap<(u32, u32), Light>,
    /// Where each placed owner's layer is (its placement): what a dynamic instance the world puts
    /// somewhere is taken back into its owner's frame by. Areas' layers have none.
    placed_at: HashMap<u32, PlacementTransform>,
    /// Whether a script's `SetTransform` of a solid instance is asked of the world rather than
    /// made (`Applied::asked`): the live world sweeps it and decides (`WORLD_PLAN.md`, phase P).
    /// Off for a scene world of its own (a fit's rig), where a script moves what it likes.
    pub defer_solid_moves: bool,
    /// The exact solids of the areas' solid meshes, by `(owner, mesh)`, in each mesh's own frame:
    /// what a move, a fall or a contact meets of an area's objects (signed, unlike `bounds`).
    area_sdfs: HashMap<(u32, u32), std::sync::Arc<MeshSdf>>,
    /// The holds each placed owner offers to climb by (ISLAND_PLAN.md, I2), in its own frame:
    /// placed where its layer is (`placed_at`), so they go with it, and none while it has none
    /// (carried, taken away).
    holds: BTreeMap<u32, Vec<crate::ClimbOffer>>,
    /// What the hulls of each placed owner keep dry, in its own frame: as `holds`, where its layer is.
    dry: BTreeMap<u32, Vec<crate::hull::Dry>>,
}

/// What scripts and moves have made of the layers' dynamic instances and lights since the layers were
/// added (`SceneWorld::dynamics`): where each is, shown or hidden, solid or not, how lit.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Dynamics {
    /// By `(owner, id)`, in order: the instance in the world, and in its owner's own frame.
    instances: Vec<((u32, u32), DynamicState)>,
    /// By `(owner, id)`, in order, each in its owner's own frame.
    lights: Vec<((u32, u32), Light)>,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct DynamicState {
    instance: Instance,
    local: Instance,
    visible: bool,
}

/// One solid instance of an area's own scene, where it is: static (`id == 0`) or dynamic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AreaSolid {
    pub owner: u32,
    pub id: u32,
    pub instance: Instance,
}

/// Side effects from applying a batch of runtime WASM `Command`s that the player/renderer should act on.
#[derive(Clone, Debug, Default)]
pub struct Applied {
    /// Whose script asked it: an area's tile, or an element.
    pub owner: u32,
    pub impulse: [f32; 3],
    pub said: Option<String>,
    pub dirty_instances: Vec<(u32, u32)>,
    pub dirty_lights: Vec<(u32, u32)>,
    /// Solid instances a script asked to move, and where (world space), when moves are the
    /// world's (`SceneWorld::defer_solid_moves`): solid where it is and asked to stay solid.
    pub asked: Vec<((u32, u32), Instance)>,
    /// Instances a script asked to become collided with (made solid, or shown while solid), when
    /// that is the world's to decide (`SceneWorld::defer_solid_moves`): until the world finds it
    /// clear of everything solid and of the player (`World::solidify_asked`), it stays passable.
    /// Without this, hiding or unsolidifying a solid, moving it, and making it solid again would put
    /// it anywhere, through the one move (phase P).
    pub solidify: Vec<(u32, u32)>,
    /// Instances a script made passable (not solid, or hidden) since: no longer waiting to become
    /// solid.
    pub passable: Vec<(u32, u32)>,
    /// What the element asked of itself (`Command::Propel`: forward and turning, its own frame), the
    /// last asked: the world's to do (phase M). An area's is never done.
    pub propel: Option<(f32, f32)>,
    /// What it told whoever sits in its seats (`Command::Jolt`: the seat, an impulse in the world's
    /// frame): the world's to pass on (phase M).
    pub jolts: Vec<(u32, [f32; 3])>,
    /// How it asked its parts to be worked (`Command::Drive`, clamped): the world's to do (phase N).
    /// An area's are never done.
    pub drives: Vec<crate::PartInput>,
    /// The relations it asked to begin (`true`) or end (`Command::Relate`, `Command::Unrelate`),
    /// by the element asking (its id): the world's to check and write (phase O). An area's are
    /// never done.
    pub ties: Vec<(u32, bool, crate::Tie)>,
}

impl SceneWorld {
    /// What `owner` offers to climb by from now on, in its own frame (`holds`).
    pub fn set_holds(&mut self, owner: u32, climbs: &[crate::ClimbOffer]) {
        if climbs.is_empty() {
            self.holds.remove(&owner);
        } else {
            self.holds.insert(owner, climbs.to_vec());
        }
    }

    /// What the hulls among `parts` of `owner`, whose layer was added of `scene`, keep dry from now on.
    pub fn set_hulls(&mut self, owner: u32, scene: &Scene, parts: &crate::Parts) {
        let hulls: Vec<_> = parts.parts.iter().filter(|p| p.kind == crate::PartKind::Hull).collect();
        let bounds = self.bounds.get(&owner).filter(|_| !hulls.is_empty());
        let dry: Vec<_> = bounds.map_or(Vec::new(), |bounds| {
            let walls: Vec<_> = scene.instances.iter().filter(|i| i.solid && i.id == 0).filter_map(|i| Some((i, bounds.get(i.mesh as usize)?))).collect();
            let hit = |from: [f32; 3], way: [f32; 3]| {
                let mut best = f32::INFINITY;
                for (i, b) in &walls {
                    if let Some((t, _)) = b.raycast_local(world_to_local(from, i), world_dir_to_local(way, i), best) {
                        best = t;
                    }
                }
                best.is_finite().then_some(best)
            };
            hulls.iter().filter_map(|h| crate::hull::Dry::of(h.at, h.size, &hit)).collect()
        });
        if dry.is_empty() {
            self.dry.remove(&owner);
        } else {
            self.dry.insert(owner, dry);
        }
    }

    /// What every hull keeps dry, and where its element is.
    pub fn hulls(&self) -> impl Iterator<Item = (u32, &crate::hull::Dry, PlacementTransform)> {
        self.dry.iter().filter_map(|(owner, dry)| self.placed_at.get(owner).map(|at| (*owner, dry, *at))).flat_map(|(owner, dry, at)| dry.iter().map(move |d| (owner, d, at)))
    }

    /// How far `p` is inside what a hull keeps dry, at least, if it is.
    pub fn dry_at(&self, p: [f32; 3]) -> Option<f32> {
        self.hulls().find_map(|(_, dry, at)| dry.holds(p, at))
    }

    /// The holds whose run, widened by its reach, meets the box from `lo` to `hi`, in the world,
    /// in order of their owners and then as each offers them.
    pub fn holds_near(&self, lo: [f32; 3], hi: [f32; 3]) -> Vec<crate::Hold> {
        let mut out = Vec::new();
        for (owner, climbs) in &self.holds {
            let Some(tf) = self.placed_at.get(owner) else { continue };
            for c in climbs {
                let (low, high) = (tf.local_to_world_point(c.low), tf.local_to_world_point(c.high));
                let reach = c.reach * tf.scale;
                if (0..3).all(|i| low[i].least(high[i]) - reach <= hi[i] && low[i].most(high[i]) + reach >= lo[i]) {
                    out.push(crate::Hold { low, high, reach, shortest: c.shortest * tf.scale, tallest: c.tallest * tf.scale });
                }
            }
        }
        out
    }

    pub fn from_scene(scene: &Scene) -> SceneWorld {
        let mut world = SceneWorld::default();
        world.add_layer(BASE_OWNER, scene, None);
        world
    }

    /// Adds (or replaces) a scene layer owned by `owner`. If `transform` is `Some`, all instances
    /// and lights are transformed from element-local space into world space.
    pub fn add_layer(&mut self, owner: u32, scene: &Scene, transform: Option<PlacementTransform>) {
        self.add_layer_filtered(owner, scene, transform, false);
    }

    /// Adds (or replaces) a scene layer owned by `owner`. When `skip_solid` is `true` (used when
    /// a `Scene` element's solid meshes have been lazily promoted to the carvable SDF layer),
    /// `solid: true` instances are omitted so only decorative `solid: false` instances and lights
    /// remain in `SceneWorld`.
    pub fn add_layer_filtered(&mut self, owner: u32, scene: &Scene, transform: Option<PlacementTransform>, skip_solid: bool) {
        self.remove_layer(owner);
        let bounds: Vec<MeshBounds> = scene.meshes.iter().map(MeshBounds::from_mesh).collect();
        let mut solid_static = Vec::new();
        let mut placed_static = Vec::new();
        for &raw in &scene.instances {
            if skip_solid && scene.is_body(&raw) {
                continue;
            }
            let Some(b) = bounds.get(raw.mesh as usize) else { continue };
            if b.tris.is_empty() {
                continue;
            }
            let inst = match transform {
                Some(tf) => tf.transform_instance(raw),
                None => raw,
            };
            let live = LiveInstance::new(owner, raw, inst, b, scene.moves(&raw));
            if inst.id > 0 {
                self.dynamic.insert((owner, inst.id), live);
            } else if inst.solid {
                solid_static.push(live);
            } else if !is_area_owner(owner) {
                placed_static.push(live);
            }
        }
        for &raw in &scene.lights {
            let l = match transform {
                Some(tf) => tf.transform_light(raw),
                None => raw,
            };
            if l.id > 0 && l.intensity > 0.0 {
                self.lights.insert((owner, l.id), l);
                self.light_local.insert((owner, l.id), raw);
            }
        }
        if let Some(tf) = transform {
            self.placed_at.insert(owner, tf);
        }
        if is_area_owner(owner) {
            let mut solid_meshes: Vec<u32> = scene.instances.iter().filter(|i| i.solid).map(|i| i.mesh).collect();
            solid_meshes.sort_unstable();
            solid_meshes.dedup();
            for m in solid_meshes {
                let Some(mesh) = scene.meshes.get(m as usize) else { continue };
                if let Some(sdf) = solid_mesh(mesh) {
                    self.area_sdfs.insert((owner, m), std::sync::Arc::new(sdf));
                }
            }
        }
        self.bounds.insert(owner, bounds);
        if !solid_static.is_empty() {
            self.solid_static_bounds.insert(owner, aggregate_aabb(&solid_static));
            self.solid_static.insert(owner, solid_static);
        }
        if !placed_static.is_empty() {
            self.placed_static.insert(owner, placed_static);
        }
    }

    /// Returns the placed-element owner of any solid placed element whose world AABB overlaps `(lo, hi)`.
    pub fn solid_placed_overlapping(&self, lo: [f32; 3], hi: [f32; 3]) -> Vec<u32> {
        let mut owners = Vec::new();
        let overlaps = |a_lo: [f32; 3], a_hi: [f32; 3]| (0..3).all(|i| a_hi[i] >= lo[i] && a_lo[i] <= hi[i]);
        for (&owner, list) in &self.solid_static {
            if is_area_owner(owner) || owners.contains(&owner) {
                continue;
            }
            if let Some(&(olo, ohi)) = self.solid_static_bounds.get(&owner)
                && !overlaps(olo, ohi)
            {
                continue;
            }
            if list.iter().any(|l| overlaps(l.world_lo, l.world_hi)) {
                owners.push(owner);
            }
        }
        for (&(owner, _), live) in &self.dynamic {
            if is_area_owner(owner) || !live.visible || !live.instance.solid || owners.contains(&owner) {
                continue;
            }
            if overlaps(live.world_lo, live.world_hi) {
                owners.push(owner);
            }
        }
        owners.sort_unstable();
        owners
    }

    /// Updates instance transforms & AABBs for an existing `owner` layer in-place without
    /// rebuilding `MeshBounds` or BVHs (used every frame for smooth bobbing, sailing, & toppling).
    pub fn relocate_layer_fast(&mut self, owner: u32, local_scene: &Scene, transform: PlacementTransform, skip_solid: bool) -> bool {
        let Some(bounds) = self.bounds.get(&owner) else {
            return false;
        };
        let mut solid_static = Vec::new();
        let mut placed_static = Vec::new();
        for &raw in &local_scene.instances {
            if skip_solid && local_scene.is_body(&raw) {
                continue;
            }
            let Some(b) = bounds.get(raw.mesh as usize) else { continue };
            if b.tris.is_empty() {
                continue;
            }
            let inst = transform.transform_instance(raw);
            if inst.id > 0 {
                // A dynamic instance goes where it is in its owner's frame (as its script or the
                // world last put it), not back where the scene first had it.
                if let Some(existing) = self.dynamic.get_mut(&(owner, inst.id)) {
                    let at = transform.transform_instance(existing.local);
                    existing.instance = Instance { pos: at.pos, rot: at.rot, scale: at.scale, ..existing.instance };
                    existing.shown = None;
                    if let Some(b) = bounds.get(existing.instance.mesh as usize) {
                        existing.recompute_aabb(b);
                    }
                } else {
                    self.dynamic.insert((owner, inst.id), LiveInstance::new(owner, raw, inst, b, local_scene.moves(&raw)));
                }
            } else if inst.solid {
                solid_static.push(LiveInstance::new(owner, raw, inst, b, local_scene.moves(&raw)));
            } else if !is_area_owner(owner) {
                placed_static.push(LiveInstance::new(owner, raw, inst, b, local_scene.moves(&raw)));
            }
        }
        // Its lights, as they were last set (where, how bright, what colour), go with it.
        for (&key, &local) in self.light_local.iter().filter(|(k, _)| k.0 == owner) {
            if self.lights.contains_key(&key) {
                self.lights.insert(key, transform.transform_light(local));
            }
        }
        self.placed_at.insert(owner, transform);
        if solid_static.is_empty() {
            self.solid_static.remove(&owner);
            self.solid_static_bounds.remove(&owner);
        } else {
            self.solid_static_bounds.insert(owner, aggregate_aabb(&solid_static));
            self.solid_static.insert(owner, solid_static);
        }
        if placed_static.is_empty() {
            self.placed_static.remove(&owner);
        } else {
            self.placed_static.insert(owner, placed_static);
        }
        true
    }


    /// The areas' own solid instances (static, then dynamic and visible) whose world bounds meet
    /// `lo..hi`, but `except` (by `(owner, id)`), in an order every machine walks alike.
    pub fn area_solids_overlapping(&self, lo: [f32; 3], hi: [f32; 3], except: &[(u32, u32)]) -> Vec<AreaSolid> {
        let overlaps = |l: &LiveInstance| (0..3).all(|i| l.world_hi[i] >= lo[i] && l.world_lo[i] <= hi[i]);
        let mut owners: Vec<u32> = self.solid_static.keys().copied().filter(|&o| is_area_owner(o)).collect();
        owners.sort_unstable();
        let mut out = Vec::new();
        for owner in owners {
            if let Some(&(olo, ohi)) = self.solid_static_bounds.get(&owner)
                && !(0..3).all(|i| ohi[i] >= lo[i] && olo[i] <= hi[i])
            {
                continue;
            }
            for l in &self.solid_static[&owner] {
                if overlaps(l) {
                    out.push(AreaSolid { owner, id: 0, instance: l.instance });
                }
            }
        }
        let mut dynamic: Vec<(&(u32, u32), &LiveInstance)> =
            self.dynamic.iter().filter(|((o, _), l)| is_area_owner(*o) && l.visible && l.instance.solid && overlaps(l)).collect();
        dynamic.sort_by_key(|(k, _)| **k);
        for (&(owner, id), l) in dynamic {
            if !except.contains(&(owner, id)) {
                out.push(AreaSolid { owner, id, instance: l.instance });
            }
        }
        out
    }

    /// Whether all of the area's solid `s` gives way to a solid moving through it (a lily pad of
    /// leaf): a move passes through it, as through the same in an area's `sample`; a body stands on
    /// it and what falls rests on it.
    pub fn area_solid_gives_way(&self, s: &AreaSolid) -> bool {
        self.bounds.get(&s.owner).and_then(|v| v.get(s.instance.mesh as usize)).is_some_and(|b| b.gives_way)
    }

    /// Whether the area's solid `s` gives way to something `span` across let down on it: leaves, to what
    /// is larger than they are (a lily pad carries a tiny's acorn, not a crown).
    pub fn area_solid_gives_way_to(&self, s: &AreaSolid, span: f32) -> bool {
        self.area_solid_gives_way(s)
            && self.bounds.get(&s.owner).and_then(|v| v.get(s.instance.mesh as usize)).is_some_and(|b| {
                let own = [0, 1, 2].map(|a| (b.hi[a] - b.lo[a]) * s.instance.scale[a].abs());
                span > own[0].most(own[1]).most(own[2])
            })
    }

    /// Signed distance from `p` to the area's solid `s`, if nearer than `far` (or inside it).
    pub fn area_solid_distance(&self, s: &AreaSolid, p: [f32; 3], far: f32) -> Option<f32> {
        let sdf = self.area_sdfs.get(&(s.owner, s.instance.mesh))?;
        let ms = s.instance.scale.iter().fold(f32::INFINITY, |m, c| m.least(c.abs())).most(1e-5);
        let local = instance_world_to_local(p, &s.instance);
        sdf.sample(local, far / ms).map(|a| a.distance * ms)
    }

    /// The triangles of the mesh `mesh` of `owner`, in its own frame.
    pub fn mesh_triangles(&self, owner: u32, mesh: u32) -> Vec<[[f32; 3]; 3]> {
        self.bounds.get(&owner).and_then(|v| v.get(mesh as usize)).map_or_else(Vec::new, |b| b.tris.iter().map(|&(a, b, c, _)| [a, b, c]).collect())
    }

    /// The area's dynamic solid instance directly under a body `size` tall standing at `feet`, if
    /// any (the pond's raft): what it rides.
    pub fn standing_on_area_object(&self, feet: [f64; 3], size: f32) -> Option<(u32, u32)> {
        let lift = (0.18 * size).most(0.005);
        let reach = (0.45 * size).most(0.025);
        let origin = [feet[0] as f32, feet[1] as f32 + lift, feet[2] as f32];
        let dir = [0.0, -1.0, 0.0];
        let mut best: Option<(f32, (u32, u32))> = None;
        let mut keys: Vec<&(u32, u32)> = self.dynamic.keys().filter(|(o, _)| is_area_owner(*o)).collect();
        keys.sort_unstable();
        for key in keys {
            let live = &self.dynamic[key];
            if !live.visible || !live.instance.solid || ray_aabb(origin, dir, live.world_lo, live.world_hi, reach).is_none() {
                continue;
            }
            let Some(b) = self.bounds.get(&key.0).and_then(|v| v.get(live.instance.mesh as usize)) else { continue };
            let ro = world_to_local(origin, &live.instance);
            let rd = world_dir_to_local(dir, &live.instance);
            let max_t = best.map_or(reach, |(bt, _)| bt);
            if let Some((world_t, _)) = b.raycast_local(ro, rd, max_t) {
                best = Some((world_t, *key));
            }
        }
        best.map(|(_, k)| k)
    }

    /// Shows the dynamic instance `key` at `shown` (drawn only; where it is does not change).
    pub fn show_at(&mut self, key: (u32, u32), shown: Option<Instance>) -> bool {
        match self.dynamic.get_mut(&key) {
            Some(live) => {
                live.shown = shown;
                true
            }
            None => false,
        }
    }

    /// Makes the dynamic instance `key` solid (collided with), as the world allowed.
    pub fn make_solid(&mut self, key: (u32, u32)) -> bool {
        match self.dynamic.get_mut(&key) {
            Some(live) => {
                live.instance.solid = true;
                true
            }
            None => false,
        }
    }

    /// Puts the dynamic instance `key` at `inst` (where it is: collided with), shown there.
    pub fn place_dynamic(&mut self, key: (u32, u32), inst: Instance) -> bool {
        let Some(b) = self.bounds.get(&key.0).and_then(|v| v.get(inst.mesh as usize)) else { return false };
        let Some(live) = self.dynamic.get_mut(&key) else { return false };
        live.instance = inst;
        live.local = self.placed_at.get(&key.0).map_or(inst, |tf| tf.untransform_instance(inst));
        live.shown = None;
        live.recompute_aabb(b);
        true
    }

    /// Adds `owner`'s layer again (`add_layer_filtered`, at `transform`), its dynamic instances and
    /// lights kept as they were (where, shown or hidden, solid or not, which mesh; how lit), moved
    /// with it: for an element whose script goes on (moved, carved, set down), not one begun anew.
    pub fn readd_layer(&mut self, owner: u32, scene: &Scene, transform: PlacementTransform, skip_solid: bool) {
        let kept: Vec<((u32, u32), LiveInstance)> = self.dynamic.iter().filter(|(k, _)| k.0 == owner).map(|(k, l)| (*k, l.clone())).collect();
        let lights: Vec<((u32, u32), Light)> = self.light_local.iter().filter(|(k, _)| k.0 == owner).map(|(k, l)| (*k, *l)).collect();
        let existed = self.bounds.contains_key(&owner);
        self.add_layer_filtered(owner, scene, Some(transform), skip_solid);
        for (key, old) in kept {
            let Some(live) = self.dynamic.get_mut(&key) else { continue };
            let Some(b) = self.bounds.get(&owner).and_then(|v| v.get(old.local.mesh as usize)) else { continue };
            let at = transform.transform_instance(old.local);
            live.local = old.local;
            live.instance = Instance { solid: old.instance.solid && (!skip_solid || scene.is_moving_solid(&old.local)), ..at };
            live.visible = old.visible;
            live.shown = None;
            live.recompute_aabb(b);
        }
        if existed {
            self.lights.retain(|k, _| k.0 != owner);
            self.light_local.retain(|k, _| k.0 != owner);
            for (key, local) in lights {
                self.lights.insert(key, transform.transform_light(local));
                self.light_local.insert(key, local);
            }
        }
    }

    /// Every dynamic instance and light as scripts and moves have left it. An owner `at_rest` gives a
    /// place for is told of as if it stood there: it is only shown elsewhere (falling, bobbing).
    pub fn dynamics(&self, at_rest: &dyn Fn(u32) -> Option<PlacementTransform>) -> Dynamics {
        let instances = self
            .dynamic
            .iter()
            .map(|(&key, l)| {
                let instance = match at_rest(key.0) {
                    Some(tf) => {
                        let at = tf.transform_instance(l.local);
                        Instance { pos: at.pos, rot: at.rot, scale: at.scale, ..l.instance }
                    }
                    None => l.instance,
                };
                (key, DynamicState { instance, local: l.local, visible: l.visible })
            })
            .collect();
        let mut lights: Vec<((u32, u32), Light)> = self.light_local.iter().map(|(&k, &l)| (k, l)).collect();
        lights.sort_unstable_by_key(|(k, _)| *k);
        Dynamics { instances, lights }
    }

    /// Puts every dynamic instance and light back as `kept` has it (the layers the same as when it
    /// was asked).
    pub fn set_dynamics(&mut self, kept: &Dynamics) {
        for (key, d) in &kept.instances {
            let Some(live) = self.dynamic.get_mut(key) else { continue };
            let moved = live.instance != d.instance;
            (live.instance, live.local, live.visible, live.shown) = (d.instance, d.local, d.visible, None);
            if moved && let Some(b) = self.bounds.get(&key.0).and_then(|v| v.get(d.instance.mesh as usize)) {
                live.recompute_aabb(b);
            }
        }
        self.light_local = kept.lights.iter().copied().collect();
        self.lights = kept.lights.iter().map(|&(k, l)| (k, self.placed_at.get(&k.0).map_or(l, |tf| tf.transform_light(l)))).collect();
    }

    /// Removes every mesh, static/dynamic instance, and light owned by `owner`.
    pub fn remove_layer(&mut self, owner: u32) {
        self.area_sdfs.retain(|&(o, _), _| o != owner);
        self.bounds.remove(&owner);
        self.solid_static.remove(&owner);
        self.solid_static_bounds.remove(&owner);
        self.placed_static.remove(&owner);
        self.dynamic.retain(|&(o, _), _| o != owner);
        self.lights.retain(|&(o, _), _| o != owner);
        self.light_local.retain(|&(o, _), _| o != owner);
        self.placed_at.remove(&owner);
    }

    /// Applies validated runtime `Command`s for the base area (`owner = 0`).
    pub fn apply(&mut self, commands: &[Command]) -> Applied {
        self.apply_for(BASE_OWNER, commands, None)
    }

    /// Applies validated runtime `Command`s strictly within `owner`'s namespace. When `transform`
    /// is `Some`, local transforms, lights, and impulses are converted to world space first.
    pub fn apply_for(&mut self, owner: u32, commands: &[Command], transform: Option<PlacementTransform>) -> Applied {
        let mut applied = Applied { owner, ..Applied::default() };
        for raw_cmd in commands {
            let cmd = match transform {
                Some(tf) => tf.transform_command(raw_cmd.clone()),
                None => raw_cmd.clone(),
            };
            match cmd {
                Command::SetTransform(inst) => {
                    if inst.id == 0 {
                        continue;
                    }
                    let key = (owner, inst.id);
                    if self.defer_solid_moves
                        && inst.solid
                        && let Some(live) = self.dynamic.get(&key)
                        && live.instance.solid
                        && live.visible
                    {
                        let mesh = if self.bounds.get(&owner).is_some_and(|v| (inst.mesh as usize) < v.len()) { inst.mesh } else { live.instance.mesh };
                        applied.asked.retain(|(k, _)| *k != key);
                        applied.asked.push((key, Instance { mesh, ..inst }));
                        continue;
                    }
                    let defer = self.defer_solid_moves;
                    if let Some(live) = self.dynamic.get_mut(&key) {
                        live.shown = None;
                        let owner_bounds = self.bounds.get(&owner);
                        let mesh_len = owner_bounds.map_or(0, Vec::len);
                        let mesh_idx = if (inst.mesh as usize) < mesh_len { inst.mesh } else { live.instance.mesh };
                        // Passable where it was, it is put where it is asked passable; solid there
                        // only if the world finds room for it.
                        let becomes_solid = defer && inst.solid && !(live.instance.solid && live.visible) && live.visible;
                        live.instance = Instance { mesh: mesh_idx, solid: inst.solid && !becomes_solid, ..inst };
                        live.local = match raw_cmd {
                            Command::SetTransform(local) => Instance { mesh: mesh_idx, ..*local },
                            _ => live.instance,
                        };
                        if let Some(b) = owner_bounds.and_then(|v| v.get(mesh_idx as usize)) {
                            live.recompute_aabb(b);
                        }
                        applied.dirty_instances.push(key);
                        applied.solidify.retain(|k| *k != key);
                        if becomes_solid {
                            applied.solidify.push(key);
                        } else if !inst.solid {
                            applied.passable.push(key);
                        }
                    }
                }
                Command::SetVisible(id, vis) => {
                    let key = (owner, id);
                    let defer = self.defer_solid_moves;
                    if let Some(live) = self.dynamic.get_mut(&key) {
                        // A hidden solid shown again is collided with again: the world's to allow.
                        if defer && vis && !live.visible && live.instance.solid {
                            live.instance.solid = false;
                            applied.solidify.retain(|k| *k != key);
                            applied.solidify.push(key);
                        } else if !vis {
                            applied.solidify.retain(|k| *k != key);
                            applied.passable.push(key);
                        }
                        live.visible = vis;
                        applied.dirty_instances.push(key);
                    }
                }
                Command::SetSolid(id, sol) => {
                    let key = (owner, id);
                    let defer = self.defer_solid_moves;
                    if let Some(live) = self.dynamic.get_mut(&key) {
                        applied.solidify.retain(|k| *k != key);
                        if defer && sol && !live.instance.solid && live.visible {
                            applied.solidify.push(key);
                        } else {
                            live.instance.solid = sol;
                            if !sol {
                                applied.passable.push(key);
                            }
                        }
                    }
                }
                Command::ApplyImpulse(dv) => {
                    for (acc, v) in applied.impulse.iter_mut().zip(dv) {
                        *acc += v;
                    }
                }
                Command::SetLight(l) => {
                    if l.id > 0 {
                        let key = (owner, l.id);
                        if l.intensity <= 0.0 {
                            self.lights.remove(&key);
                            self.light_local.remove(&key);
                        } else {
                            self.lights.insert(key, l);
                            let local = match raw_cmd {
                                Command::SetLight(local) => *local,
                                _ => l,
                            };
                            self.light_local.insert(key, local);
                        }
                        applied.dirty_lights.push(key);
                    }
                }
                Command::Say(msg) => {
                    applied.said = Some(msg);
                }
                Command::Propel(forward, turn) => {
                    if !is_area_owner(owner) {
                        applied.propel = Some((forward, turn));
                    }
                }
                Command::Jolt(seat, dv) => applied.jolts.push((seat, dv)),
                Command::Drive(input) => {
                    if !is_area_owner(owner) {
                        applied.drives.push(input.clamped());
                    }
                }
                Command::Relate(tie) => {
                    if !is_area_owner(owner) {
                        applied.ties.push((owner, true, tie));
                    }
                }
                Command::Unrelate(tie) => {
                    if !is_area_owner(owner) {
                        applied.ties.push((owner, false, tie));
                    }
                }
            }
        }
        applied
    }

    /// Whether there are any solid procedural instances to collide with.
    pub fn has_solids(&self) -> bool {
        !self.solid_static.is_empty() || self.dynamic.values().any(|l| l.visible && l.instance.solid)
    }

    /// Add solid interiors to a survey of the field. The surface distance used
    /// for walking is unsigned, even inside a closed mesh. Ask only meshes
    /// containing a probe in their bounds, at their live collision transforms.
    pub(crate) fn survey_solids<'a>(&self, points: &[[f32; 3]], answers: &mut [Answer], mesh: impl Fn(u32, u32) -> Option<&'a MeshData>) -> Result<()> {
        let mut built = BTreeMap::new();
        let solids = self.solid_static.values().flatten().chain(self.dynamic.values().filter(|l| l.visible && l.instance.solid));
        for live in solids {
            let key = (live.owner, live.instance.mesh);
            for (&p, answer) in points.iter().zip(answers.iter_mut()) {
                if (0..3).any(|i| p[i] < live.world_lo[i] || p[i] > live.world_hi[i]) {
                    continue;
                }
                let sdf = match self.area_sdfs.get(&key) {
                    Some(sdf) => sdf.as_ref(),
                    None => built.entry(key).or_insert_with(|| mesh(key.0, key.1).and_then(solid_mesh))
                        .as_ref().ok_or_else(|| wasmtime::format_err!("cannot survey solid of #{}", live.owner))?,
                };
                let local = instance_world_to_local(p, &live.instance);
                if let Some(mut hit) = sdf.sample(local, f32::EPSILON) {
                    hit.distance *= live.min_scale;
                    if hit.distance <= 0.0 && (hit.distance < answer.distance || !answer.material.is_solid()) {
                        *answer = hit;
                    }
                }
            }
        }
        Ok(())
    }

    /// Unsigned distance from `p` to the nearest solid procedural mesh triangle (fast per-owner + per-instance AABB reject).
    pub fn distance_to_solids(&self, p: [f32; 3], best: f32) -> Option<Answer> {
        let mut d_best = best;
        let mut hit: Option<Answer> = None;
        for (&owner, list) in &self.solid_static {
            if let Some(&(olo, ohi)) = self.solid_static_bounds.get(&owner)
                && aabb_distance(p, olo, ohi) >= d_best
            {
                continue;
            }
            let Some(owner_bounds) = self.bounds.get(&owner) else { continue };
            for live in list {
                if aabb_distance(p, live.world_lo, live.world_hi) >= d_best {
                    continue;
                }
                let Some(b) = owner_bounds.get(live.instance.mesh as usize) else { continue };
                let local = world_to_local(p, &live.instance);
                let max_local = d_best / live.min_scale.most(1e-5);
                if let Some((d_local, mat)) = b.nearest_local(local, max_local) {
                    let d_world = d_local * live.min_scale;
                    if d_world < d_best {
                        d_best = d_world;
                        hit = Some(Answer::new(d_world, mat));
                    }
                }
            }
        }
        for live in self.dynamic.values().filter(|l| l.visible && l.instance.solid) {
            if aabb_distance(p, live.world_lo, live.world_hi) >= d_best {
                continue;
            }
            let Some(b) = self.bounds.get(&live.owner).and_then(|v| v.get(live.instance.mesh as usize)) else {
                continue;
            };
            let local = world_to_local(p, &live.instance);
            let max_local = d_best / live.min_scale.most(1e-5);
            if let Some((d_local, mat)) = b.nearest_local(local, max_local) {
                let d_world = d_local * live.min_scale;
                if d_world < d_best {
                    d_best = d_world;
                    hit = Some(Answer::new(d_world, mat));
                }
            }
        }
        hit
    }

    /// Unsigned distance from `p` to the nearest solid mesh triangle of `owner` alone, if nearer
    /// than `best`.
    pub fn distance_to_solids_of(&self, owner: u32, p: [f32; 3], best: f32) -> Option<f32> {
        self.nearest_of(&self.solids_of(owner), p, best)
    }

    /// `distance_to_solids_of` its body alone: not what its script moves.
    pub fn distance_to_body_of(&self, owner: u32, p: [f32; 3], best: f32) -> Option<f32> {
        let solids: Vec<&LiveInstance> = self.solids_of(owner).into_iter().filter(|l| !l.moves).collect();
        self.nearest_of(&solids, p, best)
    }

    /// Where the placed layer `owner` is, if there is one.
    pub fn layer_at(&self, owner: u32) -> Option<PlacementTransform> {
        self.placed_at.get(&owner).copied()
    }

    /// The solid instances of the layer `owner`, to ask many points of (`nearest_of`).
    pub fn solids_of(&self, owner: u32) -> Vec<&LiveInstance> {
        let statics = self.solid_static.get(&owner).into_iter().flatten();
        statics.chain(self.dynamic.range((owner, 0)..=(owner, u32::MAX)).map(|(_, l)| l).filter(|l| l.visible && l.instance.solid)).collect()
    }

    /// The distance from `p` to the nearest of `solids`, if one is nearer than `best`.
    pub fn nearest_of(&self, solids: &[&LiveInstance], p: [f32; 3], best: f32) -> Option<f32> {
        let mut d_best = best;
        let mut hit = None;
        for live in solids {
            if aabb_distance(p, live.world_lo, live.world_hi) >= d_best {
                continue;
            }
            let Some(b) = self.bounds.get(&live.owner).and_then(|v| v.get(live.instance.mesh as usize)) else { continue };
            let local = world_to_local(p, &live.instance);
            if let Some((d_local, _)) = b.nearest_local(local, d_best / live.min_scale.most(1e-5)) {
                let d_world = d_local * live.min_scale;
                if d_world < d_best {
                    d_best = d_world;
                    hit = Some(d_world);
                }
            }
        }
        hit
    }

    /// Raycasts against visible dynamic instances (`id > 0`) across all owners, returning
    /// `(owner, local_id, hit_t)`.
    pub fn raycast_dynamic_owned(&self, origin: [f32; 3], dir: [f32; 3], max_dist: f32) -> Option<(u32, u32, f32)> {
        let mut best_t = max_dist;
        let mut best = None;
        for (&(owner, id), live) in &self.dynamic {
            if !live.visible {
                continue;
            }
            if let Some(t) = ray_aabb(origin, dir, live.world_lo, live.world_hi, best_t) {
                best_t = t;
                best = Some((owner, id));
            }
        }
        best.map(|(owner, id)| (owner, id, best_t))
    }

    /// Raycasts against visible dynamic instances (`id > 0`) of the base area (`owner = 0`).
    pub fn raycast_dynamic(&self, origin: [f32; 3], dir: [f32; 3], max_dist: f32) -> Option<(u32, f32)> {
        let mut best_t = max_dist;
        let mut best_id = None;
        for (&(owner, id), live) in &self.dynamic {
            if owner != BASE_OWNER || !live.visible {
                continue;
            }
            if let Some(t) = ray_aabb(origin, dir, live.world_lo, live.world_hi, best_t) {
                best_t = t;
                best_id = Some(id);
            }
        }
        best_id.map(|id| (id, best_t))
    }

    /// Raycasts against any visible static or dynamic instance belonging to a placed element,
    /// returning `(placement_id, hit_t)` for interactive removal/selection.
    pub fn raycast_placed_owner(&self, origin: [f32; 3], dir: [f32; 3], max_dist: f32) -> Option<(u32, f32)> {
        let mut best_t = max_dist;
        let mut best_owner = None;
        for (&owner, list) in self.solid_static.iter().chain(self.placed_static.iter()) {
            if is_area_owner(owner) {
                continue;
            }
            for live in list {
                if let Some(t) = ray_aabb(origin, dir, live.world_lo, live.world_hi, best_t) {
                    best_t = t;
                    best_owner = Some(owner);
                }
            }
        }
        for (&(owner, _), live) in &self.dynamic {
            if is_area_owner(owner) || !live.visible {
                continue;
            }
            if let Some(t) = ray_aabb(origin, dir, live.world_lo, live.world_hi, best_t) {
                best_t = t;
                best_owner = Some(owner);
            }
        }
        best_owner.map(|o| (o, best_t))
    }

    /// Exact ray-triangle hit against any visible static or dynamic instance belonging to a placed
    /// element, returning `(placement_id, hit_t, hit_world_point)`.
    pub fn raycast_placed_surface(&self, origin: [f32; 3], dir: [f32; 3], max_dist: f32) -> Option<(u32, f32, [f32; 3])> {
        self.raycast_placed_surface_material(origin, dir, max_dist).map(|(o, t, p, _)| (o, t, p))
    }

    /// Exact ray-triangle hit against any visible static or dynamic instance belonging to a placed
    /// element, returning `(placement_id, hit_t, hit_world_point, hit_material)`.
    /// Prefers solid triangles when a solid hit exists at or near the ray, falling back to
    /// non-solid triangles so both cutting trunks and grabbing decorative items work cleanly.
    pub fn raycast_placed_surface_material(&self, origin: [f32; 3], dir: [f32; 3], max_dist: f32) -> Option<(u32, f32, [f32; 3], Material)> {
        let mut best_solid: Option<(u32, f32, Material)> = None;
        let mut best_any: Option<(u32, f32, Material)> = None;

        let mut test_live = |owner: u32, live: &LiveInstance| {
            let max_t = best_any.map_or(max_dist, |(_, t, _)| t);
            if ray_aabb(origin, dir, live.world_lo, live.world_hi, max_dist).is_none() {
                return;
            }
            let Some(b) = self.bounds.get(&owner).and_then(|v| v.get(live.instance.mesh as usize)) else {
                return;
            };
            // Transform ray into the instance's mesh-local space for exact BVH-accelerated hit.
            let ro = world_to_local(origin, &live.instance);
            let rd = world_dir_to_local(dir, &live.instance);
            let limit = if live.instance.solid {
                best_solid.map_or(max_dist, |(_, bt, _)| bt)
            } else {
                max_t
            };
            if let Some((local_best, (.., local_mat))) = b.raycast_local(ro, rd, limit) {
                if live.instance.solid && best_solid.is_none_or(|(_, bt, _)| local_best < bt) {
                    best_solid = Some((owner, local_best, local_mat));
                }
                if local_best < max_t {
                    best_any = Some((owner, local_best, local_mat));
                }
            }
        };

        for (&owner, list) in self.solid_static.iter().chain(self.placed_static.iter()) {
            if is_area_owner(owner) {
                continue;
            }
            for live in list {
                test_live(owner, live);
            }
        }
        for (&(owner, _), live) in &self.dynamic {
            if is_area_owner(owner) || !live.visible {
                continue;
            }
            test_live(owner, live);
        }

        // Prefer a solid surface hit (e.g., oak trunk behind outer canopy leaves) over a non-solid hit.
        let (owner, t, mat) = best_solid.or(best_any)?;
        let p = [origin[0] + dir[0] * t, origin[1] + dir[1] * t, origin[2] + dir[2] * t];
        Some((owner, t, p, mat))
    }

    /// The box about all that is seen of the placed element `owner`, solid or not, in the world.
    pub fn seen_box(&self, owner: u32) -> Option<([f32; 3], [f32; 3])> {
        let still = [&self.solid_static, &self.placed_static].into_iter().filter_map(|kept| kept.get(&owner)).flatten();
        let moving = self.dynamic.range((owner, 0)..=(owner, u32::MAX)).map(|(_, live)| live);
        still.chain(moving).filter(|live| live.visible).map(|live| (live.world_lo, live.world_hi)).reduce(|(lo, hi), (a, b)| {
            ([0, 1, 2].map(|i| lo[i].least(a[i])), [0, 1, 2].map(|i| hi[i].most(b[i])))
        })
    }

    /// What a ray from `origin` along `dir` (a unit long) first meets, nearer than `far`, of what is
    /// seen here and is not solid: a placed element's leaves, or anything that moves and can be walked
    /// through. How far off it is, which way it faces (towards where the ray comes from) and what it is
    /// of. An area's own reeds and grasses that never move are not kept here.
    pub fn raycast_unsolid(&self, origin: [f32; 3], dir: [f32; 3], far: f32) -> Option<(f32, [f32; 3], Material)> {
        let mut best: Option<(f32, SceneTri, &LiveInstance)> = None;
        for live in self.placed_static.values().flatten().chain(self.dynamic.values()) {
            let most = best.map_or(far, |b| b.0);
            if live.instance.solid || !live.visible || ray_aabb(origin, dir, live.world_lo, live.world_hi, most).is_none() {
                continue;
            }
            let Some(b) = self.bounds.get(&live.owner).and_then(|v| v.get(live.instance.mesh as usize)) else { continue };
            if let Some((t, tri)) = b.raycast_local(world_to_local(origin, &live.instance), world_dir_to_local(dir, &live.instance), most) {
                best = Some((t, tri, live));
            }
        }
        let (t, (a, b, c, material), live) = best?;
        let [a, b, c] = [a, b, c].map(|p| instance_local_to_world(p, &live.instance));
        let (u, v) = ([0, 1, 2].map(|i| b[i] - a[i]), [0, 1, 2].map(|i| c[i] - a[i]));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let long = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().most(1e-20);
        let toward = if n[0] * dir[0] + n[1] * dir[1] + n[2] * dir[2] > 0.0 { -1.0 } else { 1.0 };
        Some((t, n.map(|c| toward * c / long), material))
    }

    /// Whether anything seen here but the element `but` is in the way of a ray from `origin` along `dir`
    /// (a unit long), nearer than `far`: solid or not, leaves too.
    pub fn shades(&self, origin: [f32; 3], dir: [f32; 3], far: f32, but: u32) -> bool {
        self.solid_static.values().chain(self.placed_static.values()).flatten().chain(self.dynamic.values()).any(|live| {
            live.owner != but
                && live.visible
                && ray_aabb(origin, dir, live.world_lo, live.world_hi, far).is_some()
                && self.bounds.get(&live.owner).and_then(|v| v.get(live.instance.mesh as usize)).is_some_and(|b| b.raycast_local(world_to_local(origin, &live.instance), world_dir_to_local(dir, &live.instance), far).is_some())
        })
    }

    /// Returns the `placement_id` of the solid placed element directly supporting a player's `feet`
    /// (if any), for platform riding and piloting floating boats/logs.
    pub fn standing_on_placed(&self, feet: [f64; 3], size: f32) -> Option<u32> {
        let lift = (0.18 * size).most(0.005);
        let reach = (0.45 * size).most(0.025);
        let origin = [feet[0] as f32, feet[1] as f32 + lift, feet[2] as f32];
        let (owner, t, _, _) = self.raycast_placed_surface_material(origin, [0.0, -1.0, 0.0], reach)?;
        let is_solid = self.solid_static.contains_key(&owner)
            || self.dynamic.iter().any(|(&(o, _), l)| o == owner && l.visible && l.instance.solid);
        (is_solid && t <= reach).then_some(owner)
    }
}

/// Combines an SDF `Region` with `SceneWorld`'s solid procedural instances so `Body::step` and
/// `body::look` walk on and collide with solid procedural meshes automatically.
pub struct Combined<'a, R: Region + ?Sized> {
    pub region: &'a mut R,
    pub world: &'a SceneWorld,
}

impl<R: Region + ?Sized> Region for Combined<'_, R> {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        self.region.sample(points, size, out)?;
        if !self.world.has_solids() {
            return Ok(());
        }
        let hulls = !self.world.dry.is_empty();
        for (&p, ans) in points.iter().zip(out.iter_mut()) {
            // No water stands in a hull: the nearest is outside it.
            if hulls
                && ans.material == Material::Water
                && let Some(within) = self.world.dry_at(p)
            {
                ans.distance = within.most(1e-4);
            }
            if ans.distance > 0.0 {
                if let Some(hit) = self.world.distance_to_solids(p, ans.distance) {
                    *ans = hit;
                }
            } else if !ans.material.is_solid() {
                // Solid procedural geometry (boat hulls, floating logs, submerged piers, sunken
                // stone) displaces liquid water so wading players stand cleanly on submerged decks.
                // Whom the water holds up it holds up to the solid itself: that answers only where
                // it is nearer than the water's surface.
                let least = if size < crate::body::FLOATS_BELOW { -ans.distance } else { 0.03 };
                if let Some(hit) = self.world.distance_to_solids(p, least.least((size * 0.08).most(0.03))) {
                    *ans = hit;
                }
            }
        }
        Ok(())
    }

    fn built(&self, lo: [f32; 3], hi: [f32; 3]) -> bool {
        self.region.built(lo, hi)
    }

    fn describe(&mut self) -> Result<Description> {
        self.region.describe()
    }

    fn element_bounds(&mut self) -> Result<Option<ElementBounds>> {
        self.region.element_bounds()
    }

    fn holds(&mut self, lo: [f32; 3], hi: [f32; 3]) -> Result<Vec<crate::Hold>> {
        Ok(self.world.holds_near(lo, hi))
    }

    fn scatter(&mut self) -> Result<Vec<crate::Scatter>> {
        self.region.scatter()
    }
}

fn quat_rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let [qx, qy, qz, qw] = q;
    let tx = 2.0 * (qy * v[2] - qz * v[1]);
    let ty = 2.0 * (qz * v[0] - qx * v[2]);
    let tz = 2.0 * (qx * v[1] - qy * v[0]);
    [
        v[0] + qw * tx + (qy * tz - qz * ty),
        v[1] + qw * ty + (qz * tx - qx * tz),
        v[2] + qw * tz + (qx * ty - qy * tx),
    ]
}

/// `p` (world) in the frame of the instance `inst`'s mesh.
pub fn instance_world_to_local(p: [f32; 3], inst: &Instance) -> [f32; 3] {
    world_to_local(p, inst)
}

/// `p`, in the frame of the instance `inst`'s mesh, in the world.
pub fn instance_local_to_world(p: [f32; 3], inst: &Instance) -> [f32; 3] {
    let s = [p[0] * inst.scale[0], p[1] * inst.scale[1], p[2] * inst.scale[2]];
    let r = quat_rotate(inst.rot, s);
    [r[0] + inst.pos[0], r[1] + inst.pos[1], r[2] + inst.pos[2]]
}

fn world_to_local(p: [f32; 3], inst: &Instance) -> [f32; 3] {
    let d = [p[0] - inst.pos[0], p[1] - inst.pos[1], p[2] - inst.pos[2]];
    let inv_q = [-inst.rot[0], -inst.rot[1], -inst.rot[2], inst.rot[3]];
    let r = quat_rotate(inv_q, d);
    [
        r[0] / inst.scale[0].abs().most(1e-5).copysign(inst.scale[0]),
        r[1] / inst.scale[1].abs().most(1e-5).copysign(inst.scale[1]),
        r[2] / inst.scale[2].abs().most(1e-5).copysign(inst.scale[2]),
    ]
}

fn world_dir_to_local(d: [f32; 3], inst: &Instance) -> [f32; 3] {
    let inv_q = [-inst.rot[0], -inst.rot[1], -inst.rot[2], inst.rot[3]];
    let r = quat_rotate(inv_q, d);
    [
        r[0] / inst.scale[0].abs().most(1e-5).copysign(inst.scale[0]),
        r[1] / inst.scale[1].abs().most(1e-5).copysign(inst.scale[1]),
        r[2] / inst.scale[2].abs().most(1e-5).copysign(inst.scale[2]),
    ]
}

/// Möller–Trumbore ray-triangle intersection (both faces), returning ray parameter `t` in `(0, max_t]`.
fn ray_triangle(ro: [f32; 3], rd: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3], max_t: f32) -> Option<f32> {
    let sub = |u: [f32; 3], v: [f32; 3]| [u[0] - v[0], u[1] - v[1], u[2] - v[2]];
    let dot = |u: [f32; 3], v: [f32; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
    let cross = |u: [f32; 3], v: [f32; 3]| [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let h = cross(rd, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-8 {
        return None;
    }
    let inv_det = 1.0 / det;
    let s = sub(ro, a);
    let u = dot(s, h) * inv_det;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = dot(rd, q) * inv_det;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = dot(e2, q) * inv_det;
    if t > 1e-5 && t <= max_t { Some(t) } else { None }
}

fn aabb_distance(p: [f32; 3], lo: [f32; 3], hi: [f32; 3]) -> f32 {
    let mut s = 0.0;
    for a in 0..3 {
        let d = (lo[a] - p[a]).most(0.0).most(p[a] - hi[a]);
        s += d * d;
    }
    s.sqrt()
}

/// How far along `rd` from `ro` the box is met, if it is within `max_t`: 0 from inside it.
pub(crate) fn ray_aabb(ro: [f32; 3], rd: [f32; 3], lo: [f32; 3], hi: [f32; 3], max_t: f32) -> Option<f32> {
    let (mut tmin, mut tmax) = (0.0f32, max_t);
    for a in 0..3 {
        if rd[a].abs() < 1e-6 {
            if ro[a] < lo[a] || ro[a] > hi[a] {
                return None;
            }
        } else {
            let inv = 1.0 / rd[a];
            let mut t0 = (lo[a] - ro[a]) * inv;
            let mut t1 = (hi[a] - ro[a]) * inv;
            if t0 > t1 {
                std::mem::swap(&mut t0, &mut t1);
            }
            tmin = tmin.most(t0);
            tmax = tmax.least(t1);
            if tmin > tmax {
                return None;
            }
        }
    }
    Some(tmin)
}

use crate::mesh_sdf::point_triangle_distance;

fn aggregate_aabb(list: &[LiveInstance]) -> ([f32; 3], [f32; 3]) {
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for l in list {
        for a in 0..3 {
            lo[a] = lo[a].least(l.world_lo[a]);
            hi[a] = hi[a].most(l.world_hi[a]);
        }
    }
    (lo, hi)
}
