//! Composable standalone `.wasm` elements (POC_PLAN.md, step 8b; AGENTS.md).
//!
//! Lets players and Claude compose standalone sandboxed `.wasm` elements (trees, bridges,
//! lanterns, carvable hills/arches, contraptions) onto any existing area at any scale
//! (`tiny` to `person`) without recompiling the base area:
//!
//! - **Same strict Wasmtime sandbox**: every element uses the one `plateau:region` interface
//!   (`check::check`, fuel & memory caps, zero host capabilities beyond `seed()` and the pure data
//!   of its placement's `params()`).
//! - **Hybrid Layer Ownership**:
//!   - Pure procedural `Scene` elements (`element_bounds() == None`) never touch SDF sampling or
//!     invalidate terrain chunks; they add isolated meshes, solid collision, lights, and local-space
//!     `tick` / `interact` behavior to `SceneWorld`.
//!   - Carvable SDF landform elements (`element_bounds() == Some(bounds)`) compose chronologically
//!     with `EditLog` inside `Composed<R>`, preserving exact Lipschitz safety (`|grad d| <= 1`)
//!     under uniform scaling and rotation so players can carve caves into placed hills at any scale.
//! - **Deterministic local↔world transforms**: uses deterministic IEEE-754 + polynomial `sin`/`cos`
//!   matching `plateau-sdk` so chunks and physics are bit-identical across machines and builds.

use std::time::Instant;
use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use crate::math::Exact;

use wasmtime::bail;

use crate::carved::{Carver, Carving, Eye};
use crate::fastened::carve_parts;
use crate::cut::{ClipPlane, ObjectPhysics, clip_scene, clip_scene_scoped, revalidate_affordances, revalidate_gear};
use crate::edit::{Edit, EditLog, Op};
use crate::mesh_sdf::MeshSdf;
use crate::modules::{ModuleCheck, SavedModule};
use crate::scene::{Applied, SceneWorld};
use crate::wasm::{FUEL_PER_PLAYER_TICK, FUEL_TO_ASK, MAX_IMPULSE};
use crate::water::WaterLog;
use crate::{Answer, Command, Compiled, Description, ElementBounds, Instance, LARGEST, Light, Limits, PlayerState, Region, Result, SMALLEST, Scene, Wasm, chunk};

/// Maximum number of clip planes stored on one `PlacedElement`.
pub const MAX_CLIPS: usize = 16;

/// Maximum `viewer_size / placed.scale` ratio at which a lazily promoted `Scene` `MeshSdf` is
/// rendered in Surface Nets SDF chunks. Above this ratio (e.g., a person viewing a tiny-scale
/// carved oak trunk whose diameter is smaller than a 6 cm person voxel), coarse SDF chunks
/// skip the sub-voxel `MeshSdf` while the element's crisp procedural `Scene` mesh takes over as a
/// macro-scale proxy — preventing thin trunks/planks from disintegrating at coarser LOD.
pub const PROMOTED_SDF_MAX_SIZE_RATIO: f32 = 6.5;

/// World placement transform of a standalone element: position, full 3D unit quaternion rotation,
/// and uniform scale. Rigid rotation + uniform scale preserves exact SDF Lipschitz safety (`|grad d| <= 1`).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlacementTransform {
    pub pos: [f32; 3],
    /// Unit quaternion `[x, y, z, w]`.
    pub rot: [f32; 4],
    pub scale: f32,
}

impl PlacementTransform {
    pub const IDENTITY: PlacementTransform = PlacementTransform { pos: [0.0; 3], rot: [0.0, 0.0, 0.0, 1.0], scale: 1.0 };

    /// Upright placement rotated by `yaw` radians around +Y.
    pub fn new(pos: [f32; 3], yaw: f32, scale: f32) -> PlacementTransform {
        PlacementTransform { pos, rot: yaw_quat(yaw), scale }
    }

    /// Full 3D placement with normalized unit quaternion `rot`.
    pub fn with_rot(pos: [f32; 3], rot: [f32; 4], scale: f32) -> PlacementTransform {
        PlacementTransform { pos, rot: quat_normalize(rot), scale }
    }

    /// Placement from intrinsic YXZ Euler angles (`yaw` about +Y, `pitch` about +X, `roll` about +Z).
    pub fn from_euler(pos: [f32; 3], yaw: f32, pitch: f32, roll: f32, scale: f32) -> PlacementTransform {
        PlacementTransform { pos, rot: euler_quat(yaw, pitch, roll), scale }
    }

    #[inline]
    pub fn local_to_world_dir(self, d: [f32; 3]) -> [f32; 3] {
        quat_rotate(self.rot, d)
    }

    #[inline]
    pub fn world_to_local_dir(self, d: [f32; 3]) -> [f32; 3] {
        quat_rotate(quat_conj(self.rot), d)
    }

    #[inline]
    pub fn local_to_world_point(self, p: [f32; 3]) -> [f32; 3] {
        let r = self.local_to_world_dir([p[0] * self.scale, p[1] * self.scale, p[2] * self.scale]);
        [self.pos[0] + r[0], self.pos[1] + r[1], self.pos[2] + r[2]]
    }

    #[inline]
    pub fn world_to_local_point(self, p: [f32; 3]) -> [f32; 3] {
        let d = [p[0] - self.pos[0], p[1] - self.pos[1], p[2] - self.pos[2]];
        let r = self.world_to_local_dir(d);
        let inv = 1.0 / self.scale;
        [r[0] * inv, r[1] * inv, r[2] * inv]
    }

    #[inline]
    pub fn local_to_world_rot(self, q: [f32; 4]) -> [f32; 4] {
        quat_mul(self.rot, q)
    }

    /// Transforms an element-local `Instance` into world coordinates.
    pub fn transform_instance(self, inst: Instance) -> Instance {
        Instance {
            id: inst.id,
            mesh: inst.mesh,
            pos: self.local_to_world_point(inst.pos),
            rot: self.local_to_world_rot(inst.rot),
            scale: [inst.scale[0] * self.scale, inst.scale[1] * self.scale, inst.scale[2] * self.scale],
            solid: inst.solid,
        }
    }

    /// The element-local `Instance` that `transform_instance` makes `inst` (world coordinates).
    pub fn untransform_instance(self, inst: Instance) -> Instance {
        let inv = 1.0 / self.scale;
        Instance {
            id: inst.id,
            mesh: inst.mesh,
            pos: self.world_to_local_point(inst.pos),
            rot: quat_normalize(quat_mul(quat_conj(self.rot), inst.rot)),
            scale: [inst.scale[0] * inv, inst.scale[1] * inv, inst.scale[2] * inv],
            solid: inst.solid,
        }
    }

    /// Transforms an element-local `Light` into world coordinates with physically scaled intensity
    /// (`intensity * scale^2`) and range (`radius * scale`).
    pub fn transform_light(self, l: Light) -> Light {
        Light {
            id: l.id,
            pos: self.local_to_world_point(l.pos),
            color: l.color,
            intensity: (l.intensity * self.scale * self.scale).clamp(0.0, 100_000.0),
            radius: (l.radius * self.scale).clamp(0.01, 64.0),
        }
    }

    /// Transforms a world `PlayerState` into this element's local coordinate space, with
    /// `target` what of its own instances they aim at (0 for none).
    pub fn world_to_local_player(self, p: &PlayerState, target: u32) -> PlayerState {
        let inv = 1.0 / self.scale;
        let vel = self.world_to_local_dir(p.velocity);
        PlayerState {
            feet: self.world_to_local_point(p.feet),
            eye: self.world_to_local_point(p.eye),
            look: self.world_to_local_dir(p.look),
            velocity: [vel[0] * inv, vel[1] * inv, vel[2] * inv],
            size: (p.size * inv).clamp(SMALLEST, LARGEST),
            grounded: p.grounded,
            holding_use: p.holding_use,
            target,
            aim: self.world_to_local_point(p.aim),
            spin: self.world_to_local_dir(p.spin),
        }
    }

    /// Transforms an element-local `Command` into world space, clamping physical impulses.
    pub fn transform_command(self, cmd: Command) -> Command {
        match cmd {
            Command::SetTransform(inst) => Command::SetTransform(self.transform_instance(inst)),
            Command::SetLight(l) => Command::SetLight(self.transform_light(l)),
            Command::ApplyImpulse(dv) => {
                let mut w = self.local_to_world_dir([dv[0] * self.scale, dv[1] * self.scale, dv[2] * self.scale]);
                let mag = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
                if mag > MAX_IMPULSE {
                    let s = MAX_IMPULSE / mag;
                    w = [w[0] * s, w[1] * s, w[2] * s];
                }
                Command::ApplyImpulse(w)
            }
            // A jolt is told in the world's frame, as large as the element is; a propel stays in the
            // element's own frame (the world moves it as it is placed).
            Command::Jolt(seat, dv) => {
                let mut w = self.local_to_world_dir([dv[0] * self.scale, dv[1] * self.scale, dv[2] * self.scale]);
                let mag = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
                if mag > MAX_IMPULSE {
                    w = w.map(|v| v * MAX_IMPULSE / mag);
                }
                Command::Jolt(seat, w)
            }
            other => other,
        }
    }

    /// Tight world-space AABB enclosing rotated & scaled local `bounds` (without smooth blend).
    pub fn world_bounds(self, bounds: ElementBounds) -> ([f32; 3], [f32; 3]) {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for sx in [bounds.lo[0], bounds.hi[0]] {
            for sy in [bounds.lo[1], bounds.hi[1]] {
                for sz in [bounds.lo[2], bounds.hi[2]] {
                    let wp = self.local_to_world_point([sx, sy, sz]);
                    for a in 0..3 {
                        lo[a] = min_f32(lo[a], wp[a]);
                        hi[a] = max_f32(hi[a], wp[a]);
                    }
                }
            }
        }
        (lo, hi)
    }

    /// World-space AABB expanded by the scaled smooth blend width.
    pub fn world_influence_bounds(self, bounds: ElementBounds) -> ([f32; 3], [f32; 3]) {
        let (lo, hi) = self.world_bounds(bounds);
        let b = bounds.blend * self.scale;
        ([lo[0] - b, lo[1] - b, lo[2] - b], [hi[0] + b, hi[1] + b, hi[2] + b])
    }

    /// Whether an SDF element with `bounds` at this transform can affect chunk `key`, as the viewer
    /// whose finest level is `viewer` sees it.
    pub fn affects_chunk(self, bounds: ElementBounds, key: chunk::Key, viewer: i32) -> bool {
        let (elo, ehi) = self.world_influence_bounds(bounds);
        crate::math::bounds_affect_chunk(elo, ehi, key, viewer)
    }
}

/// One placed standalone `.wasm` element record (persisted in `WorldSave`).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PlacedElement {
    /// Monotonic placement id (`>= 1`; `0` is reserved for the base area).
    pub id: u32,
    /// Relative or canonical module path (no whitespace), e.g. `elements/modules/tree.wasm`.
    pub module: String,
    pub seed: u64,
    pub pos: [f32; 3],
    pub yaw: f32,
    /// Optional full 3D unit quaternion `[x, y, z, w]` overriding `yaw` (for felled/tilted objects).
    pub rot: Option<[f32; 4]>,
    pub scale: f32,
    /// Player height in metres when placed.
    pub stamp_size: f32,
    /// Number of SDF `Edit`s that existed before this element was placed (preserves chronological
    /// CSG order so later carves cut into placed SDF hills while earlier pits stay beneath them).
    pub after_edits: usize,
    /// When a pure-`Scene` element is lazily promoted to carvable SDF on first sculpt/carve, holds
    /// the chronological edit index before which its solid `MeshSdf` is inserted (`None` until carved).
    pub promoted: Option<usize>,
    /// Optional local half-space clip planes created by chopping/cutting this element (Step 8c).
    pub clips: Vec<ClipPlane>,
    /// Optional per-clip instance limit (empty when every clip applies to the whole scene;
    /// otherwise same length as `clips`, where `0` means all instances and `k > 0` restricts
    /// `clips[i]` to instances `0..k` so post-cut growth such as a resprouting stump is not clipped
    /// by pre-cut planes).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub clip_limits: Vec<u32>,
    /// Optional element-local SDF edits (tunnels, notches, additions) sculpted directly onto this
    /// promoted `Scene` element so they travel and rotate with the object when chopped or carried!
    pub local_edits: Vec<Edit>,
    /// What was carved into (or built onto) its moving solids, a door's leaf say: each stroke in the
    /// frame of the part it reached, where the part was when it was made (hand test, G39).
    pub part_edits: Vec<PartEdit>,
    /// Optional creator/owner player identifier (`None` for an unclaimed element).
    pub author: Option<String>,
    /// What the element was given to fit, as `host.params` gives them (empty
    /// for none). For a site, `SiteContext::params`.
    pub params: Vec<f32>,    /// Whether its owner locked it (`WORLD_PLAN.md`, V): no one else moves, carries, cuts or takes
    /// it away, on any tile. The pieces cut of it are locked as it was.
    pub locked: bool,
}

/// A stroke on one moving solid of an element: `part` is its instance's `id`, `edit` is in its own
/// frame (`fastened::part_frame`), so it goes where the part's script moves it.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PartEdit {
    pub part: u32,
    pub edit: Edit,
}

impl PlacedElement {
    pub fn transform(&self) -> PlacementTransform {
        match self.rot {
            Some(q) => PlacementTransform::with_rot(self.pos, q, self.scale),
            None => PlacementTransform::new(self.pos, self.yaw, self.scale),
        }
    }

    /// Updates `pos`, `scale`, and orientation (`yaw` / `rot`) from a world `PlacementTransform`.
    pub fn set_transform(&mut self, tf: PlacementTransform) {
        self.pos = tf.pos;
        self.scale = tf.scale;
        let q = quat_normalize(tf.rot);
        if quat_is_yaw_only(q) {
            self.yaw = 2.0 * crate::math::atan2(q[1], q[3]);
            self.rot = None;
        } else {
            self.rot = Some(q);
        }
    }

    /// Chronological `EditLog` split index where this element enters the SDF timeline.
    pub fn sdf_after_edits(&self) -> usize {
        self.promoted.unwrap_or(self.after_edits)
    }

    pub fn is_promoted(&self) -> bool {
        self.promoted.is_some()
    }

    pub fn has_scoped_clips(&self) -> bool {
        self.clip_limits.iter().any(|&l| l > 0)
    }

    /// Appends a full-scene clip plane, keeping `clip_limits` aligned if already scoped.
    pub fn push_clip(&mut self, plane: ClipPlane) {
        // The clipped mesh is sampled before its local log. Cut through material
        // added in that log too, without restricting a later repair. Bound the
        // subtraction to the additions so it stays in the spatial index.
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for edit in self.local_edits.iter().filter(|e| e.op == Op::Add) {
            let (a, b) = edit.influence_bounds();
            for i in 0..3 {
                lo[i] = lo[i].least(a[i]);
                hi[i] = hi[i].most(b[i]);
            }
        }
        if lo[0].is_finite() {
            let center = [0, 1, 2].map(|i| (lo[i] + hi[i]) * 0.5);
            let half = [0, 1, 2].map(|i| (hi[i] - lo[i]) * 0.5 + 0.001);
            let mut mask = Edit::carve(crate::Shape::Box { half, round: 0.0 }, center, 0.0, None, self.stamp_size / self.scale);
            mask.cut = Some(plane);
            self.local_edits.push(mask);
        }
        self.clips.push(plane);
        if !self.clip_limits.is_empty() {
            self.clip_limits.push(0);
        }
    }

    /// Freezes any full-scene clips (`limit == 0`) to apply only to the `count` instances present
    /// before a post-cut growth revision.
    pub fn freeze_clip_limits(&mut self, count: u32) {
        if self.clips.is_empty() {
            return;
        }
        self.clip_limits.resize(self.clips.len(), 0);
        for lim in &mut self.clip_limits {
            if *lim == 0 {
                *lim = count;
            }
        }
    }

    pub fn validate(&self) -> Result<()> {
        if self.id == 0 {
            bail!("placed element id must be >= 1 (0 is reserved for the base area)");
        }
        if self.module.is_empty() || self.module.chars().any(char::is_whitespace) {
            bail!("placed element module path must be non-empty without whitespace, got {:?}", self.module);
        }
        if !self.pos.iter().all(|c| c.is_finite()) {
            bail!("placed element pos must be finite, got {:?}", self.pos);
        }
        if !self.yaw.is_finite() {
            bail!("placed element yaw must be finite, got {}", self.yaw);
        }
        if let Some(q) = self.rot {
            if !q.iter().all(|c| c.is_finite()) {
                bail!("placed element rot must be finite, got {:?}", q);
            }
            let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
            if !(0.95..=1.05).contains(&len) {
                bail!("placed element rot must be a unit quaternion, got length {len}");
            }
        }
        if !self.scale.is_finite() || self.scale <= 0.0 || self.scale > 100.0 {
            bail!("placed element scale must be finite and in (0, 100], got {}", self.scale);
        }
        if !self.stamp_size.is_finite() || self.stamp_size <= 0.0 {
            bail!("placed element stamp_size must be finite and positive, got {}", self.stamp_size);
        }
        if self.clips.len() > MAX_CLIPS {
            bail!("placed element has {} clip planes (max {MAX_CLIPS})", self.clips.len());
        }
        if !self.clip_limits.is_empty() && self.clip_limits.len() != self.clips.len() {
            bail!("placed element clip_limits length {} does not match clips length {}", self.clip_limits.len(), self.clips.len());
        }
        for c in &self.clips {
            c.validate()?;
        }
        for e in &self.part_edits {
            e.edit.validate()?;
            if e.part == 0 || e.edit.cut.is_some() || e.edit.only.is_some() {
                bail!("a stroke on a moving part names the part, and is whole");
            }
        }
        for e in &self.local_edits {
            e.validate()?;
        }
        crate::wasm::check_params(&self.params)?;
        if let Some(a) = &self.author
            && (a.is_empty() || a.chars().any(char::is_whitespace))
        {
            bail!("placed element author must be non-empty without whitespace, got {:?}", a);
        }
        Ok(())
    }
}

/// A compiled, sandbox-verified standalone element module with cached metadata & preview scene.
pub struct CompiledElement {
    pub definition: crate::wasm::life::Definition,
    pub module: String,
    pub sha256: String,
    pub name: String,
    pub compiled: Arc<Compiled>,
    /// Its bounds in the SDF layer given no params (`None`: it is all `Scene`); see `sdf_bounds_for`.
    pub sdf_bounds: Option<ElementBounds>,
    /// Its scene given no params, to show before it is placed.
    pub preview_scene: Scene,
    /// It is rooted in what it stands on, given no params (`Footing::Rooted`): placed in water it stands
    /// on the floor, not on the water.
    pub rooted: bool,
    /// What it scatters over its own surface, a landform's (`Region::scatter`; phase Q).
    pub scatter: Arc<Vec<crate::Scatter>>,
    /// The kinds of relation it declares (phase O), named after it (`rope/tether`).
    pub kinds: Vec<crate::graph::Declaration>,
    /// Its bounds for each set of params asked (by their bits).
    bounds_by_params: std::sync::Mutex<HashMap<Vec<u32>, Option<ElementBounds>>>,
    /// What it calls itself for each set of params asked (`name_for`).
    names_by_params: std::sync::Mutex<HashMap<Vec<u32>, String>>,
}

/// The name a module's declared kinds of relation are put under: its file's name without `.wasm`
/// (`elements/modules/rope.wasm` declares `rope/...`).
pub fn namespace_of(module: &str) -> String {
    std::path::Path::new(module).file_stem().map_or_else(|| module.to_string(), |s| s.to_string_lossy().into_owned())
}

fn param_bits(params: &[f32]) -> Vec<u32> {
    params.iter().map(|p| p.to_bits()).collect()
}

impl CompiledElement {
    /// Whether its body grows, stage by stage.
    pub fn grows(&self) -> bool {
        self.definition.staged
    }

    /// Verifies, compiles, and probes metadata (`describe`, `element_bounds`, `scene`) for `bytes`.
    pub fn load(module: impl Into<String>, bytes: &[u8], limits: Limits) -> Result<Arc<CompiledElement>> {
        let module = module.into();
        let sha256 = crate::modules::sha256_hex(bytes);
        let compiled = Arc::new(Compiled::new(bytes, limits)?);
        let mut probe = compiled.instantiate(1)?;
        let desc = probe.describe()?;
        let sdf_bounds = probe.element_bounds()?;
        let preview_scene = probe.scene()?;
        preview_scene.check_fastened()?;
        let scatter = Arc::new(probe.scatter()?);
        // What it offers a character is checked now, not when first sat in (phase M), and what it is
        // made of that moves it (phase N).
        probe.affordances()?;
        probe.parts()?;
        let gear = geared(probe.gear()?, &preview_scene)?;
        // The kinds of relation it declares, named after it (phase O).
        let kinds = probe.declares(&namespace_of(&module))?;
        let mut definition = compiled.definition()?;
        definition.bind_switch(&preview_scene)?;
        if definition.staged && !gear.is_empty() {
            wasmtime::bail!("a body that grows has no gear: what is worked with keeps its shape");
        }
        let rooted = sdf_bounds.is_none() && ObjectPhysics::compute(&preview_scene, 1.0).rooted && probe.parts()?.parts.is_empty();
        Ok(Arc::new(CompiledElement { definition, module, sha256, name: desc.name, compiled, sdf_bounds, preview_scene, rooted, scatter, kinds, bounds_by_params: Default::default(), names_by_params: Default::default() }))
    }

    /// Its gear for a placement given `seed` and `params`, whole, as `ElementRuntime::gear_of` has it.
    pub fn gear(&self, seed: u64, params: &[f32]) -> Result<crate::Gear> {
        let mut wasm = self.compiled.instantiate_with(seed, params)?;
        let gear = wasm.gear()?;
        geared(gear, &wasm.scene()?)
    }

    /// Its bounds in the SDF layer for a placement given `params`: an element with params may grow
    /// or shrink with them. `None` for a `Scene` element (which it is is not changed by params: one
    /// that answers bounds for some params and not others counts as what it is given none), and if
    /// the module cannot be asked (it is then refused where it is placed).
    pub fn sdf_bounds_for(&self, params: &[f32]) -> Option<ElementBounds> {
        let given = self.sdf_bounds?;
        if params.is_empty() {
            return Some(given);
        }
        let mut cache = self.bounds_by_params.lock().unwrap_or_else(|e| e.into_inner());
        *cache
            .entry(param_bits(params))
            .or_insert_with(|| self.compiled.instantiate_with(1, params).and_then(|mut w| w.element_bounds()).ok().flatten())
    }

    pub fn is_sdf(&self) -> bool {
        self.sdf_bounds.is_some()
    }

    /// What it calls itself given `params`: a module may be a shovel or its blade alone.
    pub fn name_for(&self, params: &[f32]) -> String {
        if params.is_empty() {
            return self.name.clone();
        }
        let mut cache = self.names_by_params.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .entry(param_bits(params))
            .or_insert_with(|| self.compiled.instantiate_with(1, params).and_then(|mut w| w.describe()).map_or_else(|_| self.name.clone(), |d| d.name))
            .clone()
    }

    /// Builds a deterministic element-local `MeshSdf` from all `solid: true` instances emitted by
    /// this element for `seed`, clipped by `clips` (and optional per-clip instance `limits`).
    /// Returns `Ok(None)` if no solid triangles remain.
    pub fn build_mesh_sdf(&self, seed: u64, params: &[f32], clips: &[ClipPlane]) -> Result<Option<Arc<MeshSdf>>> {
        self.build_mesh_sdf_scoped(seed, params, clips, &[])
    }

    pub fn build_mesh_sdf_scoped(&self, seed: u64, params: &[f32], clips: &[ClipPlane], limits: &[u32]) -> Result<Option<Arc<MeshSdf>>> {
        let _span = tracing::info_span!("mesh_sdf", clips = clips.len()).entered();
        let mut inst = self.compiled.instantiate_with(seed, params)?;
        let raw = inst.scene()?;
        let sc = clip_scene_scoped(&raw, clips, limits);
        Ok(MeshSdf::from_solid_scene(&sc).map(Arc::new))
    }
}

/// `gear` checked against the `scene` of its element: every edge on a solid hard enough for it.
fn geared(gear: crate::Gear, scene: &Scene) -> Result<crate::Gear> {
    if gear.edges.is_empty() {
        return Ok(gear);
    }
    let solid = MeshSdf::from_solid_scene(scene);
    gear.on(|p| solid.as_ref()?.sample(p, f32::INFINITY).map(|a| (a.distance, a.material)))
}

/// What of `raw` is left to `placed`, cut and carved as it is.
fn left_of(raw: &Arc<crate::Gear>, placed: &PlacedElement, sdf: Option<&MeshSdf>) -> Arc<crate::Gear> {
    if raw.is_empty() || placed.clips.is_empty() && placed.local_edits.is_empty() {
        return raw.clone();
    }
    Arc::new(revalidate_gear(raw, &placed.clips, &placed.clip_limits, sdf, &placed.local_edits))
}

/// `scene` without what was fastened where `placed` is carved away (`fastened::carve_parts`), and the
/// scene as it was if any was: a second cut, a carve undone or growth starts from that again. Carved
/// by `carving`, which has the terrain's carves too, or by its own edits of `sdf` if there is none; its
/// moving solids each by its own (`fastened::carve_moving`), whether its body is carved too or not.
fn dressed(placed: &PlacedElement, scene: Scene, sdf: Option<&MeshSdf>, carving: Option<&Carving>) -> (Scene, Option<Box<Scene>>) {
    let left = match (carving, sdf) {
        _ if !placed.is_promoted() => None,
        (Some(c), _) => carve_parts(&scene, &c.sdf, &c.edits),
        (None, Some(sdf)) => carve_parts(&scene, sdf, &placed.local_edits),
        (None, None) => None,
    };
    let left = match crate::fastened::carve_moving(left.as_ref().unwrap_or(&scene), &placed.part_edits) {
        Some(carved) => Some(carved),
        None => left,
    };
    match left {
        Some(left) => (left, Some(Box::new(scene))),
        None => (scene, None),
    }
}

/// What `pl` weighs and how far it reaches: `base`, that of its scene `whole` (uncarved), less what its
/// edits took. Its body is counted; a part that moves (a door's leaf) is there whole, or gone with the
/// wood it is fastened to.
fn weighed(pl: &PlacedElement, base: ObjectPhysics, sdf: Option<&MeshSdf>, whole: &Scene) -> ObjectPhysics {
    let Some(sdf) = sdf.filter(|_| !pl.local_edits.is_empty()) else { return base };
    let only = |scene: &Scene, moves: bool| {
        let instances: Vec<_> = scene.instances.iter().filter(|i| i.solid && scene.moves(i) == moves).copied().collect();
        (!instances.is_empty()).then(|| ObjectPhysics::compute(&Scene { meshes: scene.meshes.clone(), instances, lights: Vec::new() }, pl.scale))
    };
    if !whole.instances.iter().any(|i| i.solid && whole.moves(i)) {
        return ObjectPhysics::compute_edited(base, sdf, &pl.local_edits, pl.scale);
    }
    let Some(body) = only(whole, false) else { return base };
    let left = ObjectPhysics::compute_edited(body, sdf, &pl.local_edits, pl.scale);
    let moving = only(carve_parts(whole, sdf, &pl.local_edits).as_ref().unwrap_or(whole), true);
    ObjectPhysics { rooted: base.rooted, solid_triangles: base.solid_triangles, dominant_material: base.dominant_material, material_mask: base.material_mask | left.material_mask, ..moving.map_or(left, |m| left.with(&m, pl.scale)) }
}

type PromotedKey = (String, u64, Vec<u32>, Vec<[u32; 4]>, Vec<u32>);

fn promoted_key(module: &str, seed: u64, params: &[f32], clips: &[ClipPlane], limits: &[u32]) -> PromotedKey {
    let norm_limits = if limits.iter().any(|&l| l > 0) { limits.to_vec() } else { Vec::new() };
    (module.to_string(), seed, param_bits(params), clips.iter().map(|c| c.key_bits()).collect(), norm_limits)
}

/// Caches compiled standalone element `.wasm` modules and lazily promoted `MeshSdf`s.
#[derive(Default)]
pub struct ElementCatalog {
    root: PathBuf,
    limits: Limits,
    entries: HashMap<String, Arc<CompiledElement>>,
    promoted_sdfs: HashMap<PromotedKey, Option<Arc<MeshSdf>>>,
    /// The hashes a loaded save recorded for its modules, checked as each is loaded.
    expected: HashMap<String, String>,
    check: ModuleCheck,
    /// Modules loaded although their bytes differ from the save's (`ModuleCheck::AcceptChanged`).
    changed: Vec<String>,
}

impl ElementCatalog {
    pub fn new(root: impl Into<PathBuf>, limits: Limits) -> ElementCatalog {
        ElementCatalog {
            root: root.into(),
            limits,
            entries: HashMap::new(),
            promoted_sdfs: HashMap::new(),
            expected: HashMap::new(),
            check: ModuleCheck::Strict,
            changed: Vec::new(),
        }
    }

    /// Checks every module loaded from now on against the hashes `modules` records (a save's),
    /// refusing or accepting a changed one as `check` says. Modules already loaded whose bytes
    /// were not checked are loaded again on next use.
    pub fn expect_hashes(&mut self, modules: &[SavedModule], check: ModuleCheck) {
        self.expected = modules.iter().map(|m| (m.path.clone(), m.sha256.clone())).collect();
        self.check = check;
        self.changed.clear();
        let expected = &self.expected;
        self.entries.retain(|name, _| !expected.contains_key(name));
        self.promoted_sdfs.clear();
    }

    /// Modules loaded although they differ from the save they were expected for.
    pub fn changed_modules(&self) -> &[String] {
        &self.changed
    }

    /// Rescanning may pick up rebuilt drafts, but must keep the bytes already in use,
    /// including placements made since the last save, and what undo and redo would put back
    /// (`needed`: `World::modules_needed`).
    pub fn forget_drafts(&mut self, needed: &std::collections::BTreeSet<String>) {
        self.entries.retain(|name, _| self.expected.contains_key(name) || needed.contains(name));
        self.promoted_sdfs.retain(|key, _| self.entries.contains_key(&key.0));
    }

    /// Builds (or retrieves from cache) the exact local `MeshSdf` for a lazily promoted `Scene`
    /// element `(module, seed, params, clips)`.
    pub fn get_or_build_mesh_sdf(&mut self, module: &str, seed: u64, params: &[f32], clips: &[ClipPlane]) -> Result<Option<Arc<MeshSdf>>> {
        self.get_or_build_mesh_sdf_scoped(module, seed, params, clips, &[])
    }

    pub fn get_or_build_mesh_sdf_scoped(&mut self, module: &str, seed: u64, params: &[f32], clips: &[ClipPlane], limits: &[u32]) -> Result<Option<Arc<MeshSdf>>> {
        let key = promoted_key(module, seed, params, clips, limits);
        if let Some(cached) = self.promoted_sdfs.get(&key) {
            return Ok(cached.clone());
        }
        let el = self.get_or_load(module)?;
        let sdf = el.build_mesh_sdf_scoped(seed, params, clips, limits)?;
        self.promoted_sdfs.insert(key, sdf.clone());
        Ok(sdf)
    }

    /// `get_or_build_mesh_sdf` for the placement `pl` as it is.
    pub fn mesh_sdf_of(&mut self, pl: &PlacedElement) -> Result<Option<Arc<MeshSdf>>> {
        self.get_or_build_mesh_sdf_scoped(&pl.module, pl.seed, &pl.params, &pl.clips, &pl.clip_limits)
    }

    /// Keep a solid built off the commit path for `pl` as it now is.
    pub(crate) fn keep_mesh_sdf(&mut self, pl: &PlacedElement, sdf: Arc<MeshSdf>) {
        self.promoted_sdfs.insert(promoted_key(&pl.module, pl.seed, &pl.params, &pl.clips, &pl.clip_limits), Some(sdf));
    }

    pub fn cached_mesh_sdf(&self, module: &str, seed: u64, params: &[f32], clips: &[ClipPlane]) -> Option<&Arc<MeshSdf>> {
        self.cached_mesh_sdf_scoped(module, seed, params, clips, &[])
    }

    pub fn cached_mesh_sdf_scoped(&self, module: &str, seed: u64, params: &[f32], clips: &[ClipPlane], limits: &[u32]) -> Option<&Arc<MeshSdf>> {
        self.promoted_sdfs.get(&promoted_key(module, seed, params, clips, limits)).and_then(Option::as_ref)
    }

    pub fn cached_mesh_sdf_of(&self, pl: &PlacedElement) -> Option<&Arc<MeshSdf>> {
        self.cached_mesh_sdf_scoped(&pl.module, pl.seed, &pl.params, &pl.clips, &pl.clip_limits)
    }

    pub(crate) fn limits(&self) -> Limits {
        self.limits
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Inserts an already-compiled element directly (useful in tests or in-memory modules).
    pub fn insert(&mut self, element: Arc<CompiledElement>) {
        self.entries.insert(element.module.clone(), element);
    }

    /// Resolves `module` (either absolute or relative to `self.root`), compiles once, and caches it.
    pub fn get_or_load(&mut self, module: &str) -> Result<Arc<CompiledElement>> {
        if let Some(existing) = self.entries.get(module) {
            return Ok(existing.clone());
        }
        let path = Path::new(module);
        let full = if path.is_absolute() { path.to_path_buf() } else { self.root.join(path) };
        // Its bytes as the save recorded them: from the Gallery, if they are no longer where it names.
        let read = crate::modules::exact_bytes(module, Ok(full), &self.root, self.expected.get(module).map(String::as_str), self.check)?;
        if read.changed && !self.changed.iter().any(|m| m == module) {
            self.changed.push(module.to_string());
        }
        let bytes = read.bytes;
        let compiled = CompiledElement::load(module.to_string(), &bytes, self.limits)?;
        self.entries.insert(module.to_string(), compiled.clone());
        Ok(compiled)
    }

    pub fn get(&self, module: &str) -> Option<&Arc<CompiledElement>> {
        self.entries.get(module)
    }

    /// The SHA-256 hex digest of an already-loaded module, if any.
    pub fn sha256_of(&self, module: &str) -> Option<&str> {
        self.entries.get(module).map(|e| e.sha256.as_str())
    }

    /// Discovers `.wasm` files under `elements/modules/*.wasm` and `made/elements/*/element.wasm`,
    /// then the Gallery's elements (`catalog/<sha256>/`) whose bytes are not among them.
    pub fn discover(&mut self) -> Vec<Arc<CompiledElement>> {
        let mut found: Vec<Arc<CompiledElement>> = Vec::new();
        let root = self.root.clone();
        // Use the same cache and hash resolution as the world. In particular a rebuilt
        // file may already have been resolved to its saved version in the Gallery.
        let mut try_add = |found: &mut Vec<Arc<CompiledElement>>, rel: String| {
            if let Ok(el) = self.get_or_load(&rel) {
                found.push(el);
            }
        };

        let modules_dir = root.join("elements/modules");
        if let Ok(read) = std::fs::read_dir(&modules_dir) {
            let mut paths: Vec<PathBuf> = read.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|ext| ext == "wasm")).collect();
            paths.sort();
            for p in paths {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
                    try_add(&mut found, format!("elements/modules/{name}"));
                }
            }
        }

        let made_dir = root.join("made/elements");
        if let Ok(read) = std::fs::read_dir(&made_dir) {
            let mut dirs: Vec<PathBuf> = read.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            dirs.sort();
            for d in dirs {
                let wasm = d.join("element.wasm");
                if wasm.exists()
                    && let Some(name) = d.file_name().and_then(|n| n.to_str())
                {
                    try_add(&mut found, format!("made/elements/{name}/element.wasm"));
                }
            }
        }

        // The Gallery's elements (ISLAND_PLAN.md, I4) not already found by their bytes elsewhere,
        // named by their entry, which never changes.
        let gallery = crate::gallery::Gallery::at(&root);
        let (entries, _) = gallery.entries();
        for m in entries.into_iter().filter(|m| m.kind == crate::gallery::Kind::Element && m.refusal().is_none()) {
            if found.iter().any(|e| e.sha256 == m.sha256) {
                continue;
            }
            try_add(&mut found, m.placed_path());
        }
        found
    }
}

/// Where an SDF element entry gets its local-space signed distance field.
#[derive(Clone)]
pub enum SdfSource {
    /// Native carvable SDF `.wasm` element (`element_bounds() == Some(...)`).
    Wasm(Arc<Compiled>),
    /// Solid triangle meshes of a `Scene` element lazily promoted to carvable SDF on first sculpt.
    PromotedMesh(Arc<MeshSdf>),
}

/// One placed SDF element entry inside `ComposedLog`, with precomputed world AABB for fast pruning.
#[derive(Clone)]
pub struct SdfElementEntry {
    pub placed: PlacedElement,
    pub source: SdfSource,
    pub bounds: ElementBounds,
    pub world_lo: [f32; 3],
    pub world_hi: [f32; 3],
    pub world_blend: f32,
    /// Optional element-local SDF edits (tunnels, notches, additions) applied in local space.
    pub local_edits: Arc<EditLog>,
    /// True if `local_edits` contains at least one `Op::Add` (which can expand surface past `MeshSdf`).
    pub has_local_add: bool,
    /// What it scatters over its surface (a landform's: `CompiledElement::scatter`), placed within
    /// its bounds (`scatter::place`).
    pub scatter: Arc<Vec<crate::Scatter>>,
}

impl SdfElementEntry {
    pub fn new(placed: PlacedElement, compiled: Arc<Compiled>, bounds: ElementBounds) -> SdfElementEntry {
        let tf = placed.transform();
        let (world_lo, world_hi) = tf.world_bounds(bounds);
        let world_blend = bounds.blend * placed.scale;
        SdfElementEntry {
            placed,
            source: SdfSource::Wasm(compiled),
            bounds,
            world_lo,
            world_hi,
            world_blend,
            local_edits: Arc::new(EditLog::new()),
            has_local_add: false,
            scatter: Arc::new(Vec::new()),
        }
    }

    /// The same, scattering `scatter` over its surface.
    pub fn with_scatter(mut self, scatter: Arc<Vec<crate::Scatter>>) -> SdfElementEntry {
        self.scatter = scatter;
        self
    }

    pub fn from_promoted_mesh(placed: PlacedElement, mesh_sdf: Arc<MeshSdf>) -> SdfElementEntry {
        let local_edits = Arc::new(EditLog::from_edits(placed.local_edits.clone()).unwrap_or_default());
        SdfElementEntry::from_promoted_mesh_with(placed, mesh_sdf, local_edits)
    }

    /// `from_promoted_mesh`, its own edits given as a log already made of them (baked, perhaps:
    /// `World::local_log`).
    pub fn from_promoted_mesh_with(placed: PlacedElement, mesh_sdf: Arc<MeshSdf>, local_edits: Arc<EditLog>) -> SdfElementEntry {
        let mut bounds = mesh_sdf.bounds();
        let mut has_local_add = false;
        for e in &placed.local_edits {
            if e.op == Op::Add {
                has_local_add = true;
                let (elo, ehi) = e.influence_bounds();
                for a in 0..3 {
                    bounds.lo[a] = min_f32(bounds.lo[a], elo[a]);
                    bounds.hi[a] = max_f32(bounds.hi[a], ehi[a]);
                }
            }
        }
        let tf = placed.transform();
        let (world_lo, world_hi) = tf.world_bounds(bounds);
        SdfElementEntry {
            placed,
            source: SdfSource::PromotedMesh(mesh_sdf),
            bounds,
            world_lo,
            world_hi,
            world_blend: 0.0,
            local_edits,
            has_local_add,
            scatter: Arc::new(Vec::new()),
        }
    }

    pub fn affects_chunk(&self, key: chunk::Key, viewer: i32) -> bool {
        self.placed.transform().affects_chunk(self.bounds, key, viewer)
    }
}

/// Immutable, thread-safe snapshot of all terrain edits (`EditLog`), placed SDF elements
/// (both native SDF landforms and lazily promoted `Scene` meshes), and engine-managed hydrostatic
/// water bodies (`WaterLog`), shared via `Arc<ComposedLog>`.
#[derive(Clone)]
pub struct ComposedLog {
    pub edits: Arc<EditLog>,
    /// Chronologically ordered by `(placed.sdf_after_edits(), placed.id)`.
    pub sdf_elements: Vec<SdfElementEntry>,
    /// Hydrostatic water bodies composited after all solid edits and SDF elements.
    pub water: Arc<WaterLog>,
    revision: u64,
}

impl Default for ComposedLog {
    fn default() -> Self {
        ComposedLog::empty()
    }
}

impl ComposedLog {
    pub fn empty() -> ComposedLog {
        ComposedLog { edits: Arc::new(EditLog::new()), sdf_elements: Vec::new(), water: Arc::new(WaterLog::new()), revision: 0 }
    }

    pub fn new(edits: Arc<EditLog>, mut sdf_elements: Vec<SdfElementEntry>, revision: u64) -> ComposedLog {
        sdf_elements.sort_by_key(|e| (e.placed.sdf_after_edits(), e.placed.id));
        ComposedLog { edits, sdf_elements, water: Arc::new(WaterLog::new()), revision }
    }

    pub fn new_with_water(edits: Arc<EditLog>, mut sdf_elements: Vec<SdfElementEntry>, water: Arc<WaterLog>, revision: u64) -> ComposedLog {
        sdf_elements.sort_by_key(|e| (e.placed.sdf_after_edits(), e.placed.id));
        ComposedLog { edits, sdf_elements, water, revision }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The same log without its promoted `Scene` elements: what the terrain's chunks draw (a
    /// promoted element draws itself, carved: `carved`). Physics and `reach` read the whole log.
    pub fn without_promoted(&self) -> ComposedLog {
        let mut out = self.clone();
        out.sdf_elements.retain(|e| !matches!(e.source, SdfSource::PromotedMesh(_)));
        out
    }

    pub fn with_edits(edits: Arc<EditLog>) -> ComposedLog {
        let rev = edits.revision();
        ComposedLog { edits, sdf_elements: Vec::new(), water: Arc::new(WaterLog::new()), revision: rev }
    }
}

/// Wraps any base `Region` with `ComposedLog` (`EditLog` + placed SDF `.wasm` elements) so chunk
/// meshing, `Body::step`, `body::look`, `rings::open`, `reach`, `picture`, and `laws` all see both
/// sculpt edits and placed SDF elements automatically in chronological order.
pub struct Composed<R, L = Arc<ComposedLog>> {
    pub region: R,
    pub log: L,
    instances: ElementInstances,
}

/// Instances of the SDF elements' modules, by `PlacedElement::id`, each with the seed, params and
/// module it was made of (an id is given again after a guess is put back, perhaps to another
/// module): kept from one `Composed` to the next by who asks often (`Composed::with_instances`).
#[derive(Default)]
pub struct ElementInstances(HashMap<u32, (u64, Vec<u32>, Arc<Compiled>, Wasm)>);

impl ElementInstances {
    /// Only those of elements in `log`.
    pub fn keep_to(&mut self, log: &ComposedLog) {
        self.0.retain(|id, _| log.sdf_elements.iter().any(|e| e.placed.id == *id));
    }
}

impl<R, L> Composed<R, L> {
    pub fn new(region: R, log: L) -> Composed<R, L> {
        Composed::with_instances(region, log, ElementInstances::default())
    }

    /// `new`, with the instances an earlier one made (`into_instances`).
    pub fn with_instances(region: R, log: L, instances: ElementInstances) -> Composed<R, L> {
        Composed { region, log, instances }
    }

    /// The instances it made, for the next.
    pub fn into_instances(self) -> ElementInstances {
        self.instances
    }

    /// Evicts cached Wasmtime instances for elements that were removed from the current log.
    pub fn prune_instances(&mut self)
    where
        L: Borrow<ComposedLog>,
    {
        self.instances.keep_to(self.log.borrow());
    }
}

thread_local! {
    static ELEMENT_WORK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The work asking placed SDF elements has taken on this thread, ever: a bounds test for each
/// element a batch passes, and a point for each point of a batch an element is asked at or
/// searched through (`Composed::sample`). Counted, not timed, for budgets.
pub fn element_work() -> u64 {
    ELEMENT_WORK.with(|c| c.get())
}

/// Who answered a point of `Composed::sample_marked`: no element, the area or its edits.
pub const NO_ELEMENT: u32 = u32::MAX;

/// What `Composed::sample_marked` is asked beside the points: elements left out, whether the
/// world's water is poured in, and who answered each point.
pub struct Marked<'a> {
    /// The elements not asked, as if they were not placed.
    pub skip: &'a [u32],
    /// Whether the world's hydrostatic water (`WaterLog`) is poured over what is solid.
    pub water: bool,
    /// For each point, the SDF element whose answer it is (nearest, or blended nearer), or
    /// `NO_ELEMENT`; an opening cut into what was there leaves it whose it was.
    pub who: Vec<u32>,
}

impl<R: Region, L: Borrow<ComposedLog>> Composed<R, L> {
    /// `sample`, leaving out `marked.skip`, and the world's water unless `marked.water`; and who
    /// answered each point into `marked.who`. What physics asks: what is solid, all of it as one
    /// field, as walking and the eye see it (a lake's basin opened in the ground, a hill blended
    /// into it), and what each point is nearest. Left out nothing and with water, the same as
    /// `sample` to the bit.
    pub fn sample_marked(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>, marked: &mut Marked) -> Result<()> {
        marked.who.clear();
        marked.who.resize(points.len(), NO_ELEMENT);
        self.sample_in(points, size, out, marked.skip, marked.water, Some(&mut marked.who))
    }

    fn sample_in(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>, skip: &[u32], water: bool, mut who: Option<&mut Vec<u32>>) -> Result<()> {
        use crate::spent::{Part, add};
        let started = Instant::now();
        self.region.sample(points, size, out)?;
        add(Part::Area, started);
        let log = self.log.borrow();
        let exact_within = crate::edit::EXACT_WITHIN_A_SIZE * size;
        if log.sdf_elements.is_empty() {
            let started = Instant::now();
            log.edits.apply_batch_range_baked(0, log.edits.len(), points, out, exact_within, &mut |_| true);
            if water {
                log.water.apply_batch(points, out);
            }
            add(Part::Edits, started);
            return Ok(());
        }
        // Edits applied after an element answered a point: where they bring the surface nearer (an
        // addition over it), the point is the edits' again.
        let mut before: Vec<f32> = Vec::new();
        let started = Instant::now();
        let mut in_edits = std::time::Duration::ZERO;
        // A bake brick is used where no element placed among the baked edits could change what
        // they made: none nearer than a distance there can grow to (`EditLog::rebaked`).
        let reach = log.edits.bake().map_or(0.0, |b| b.reach);
        let mut usable_at: HashMap<[u32; 4], bool> = HashMap::new();
        let mut usable = |b: &crate::edit::BakeBrick| -> bool {
            let key = [b.origin[0].to_bits(), b.origin[1].to_bits(), b.origin[2].to_bits(), b.cell.to_bits()];
            *usable_at.entry(key).or_insert_with(|| {
                let (lo, hi) = b.bounds();
                let r = max_f32(b.base_reach, reach);
                log.sdf_elements.iter().all(|e| aabb_to_aabb_distance(lo, hi, e.world_lo, e.world_hi) > r + e.world_blend)
            })
        };
        if points.is_empty() {
            return Ok(());
        }

        let mut blo = [f32::INFINITY; 3];
        let mut bhi = [f32::NEG_INFINITY; 3];
        for p in points {
            for a in 0..3 {
                blo[a] = min_f32(blo[a], p[a]);
                bhi[a] = max_f32(bhi[a], p[a]);
            }
        }

        let mut cursor = 0usize;
        let mut local_pts: Vec<[f32; 3]> = Vec::new();
        let mut active_idx: Vec<usize> = Vec::new();
        let mut elem_out: Vec<Answer> = Vec::new();
        let mut opened: Vec<f32> = Vec::new();
        // The farthest any point of the batch says the surface is, outside it and either side of it,
        // while nothing has changed since it was found: an element whose bounds are further than
        // that from the batch's changes nothing in it (one that opens, nothing either side). Found
        // again only after the edits or an element have changed the answers, so an element far off
        // costs a bounds test, not a pass over the batch: 200 elements about the area cost a batch
        // what 20 did (`WORLD_PLAN.md`, phase J).
        let mut farthest: Option<(f32, f32)> = None;
        let mut work = 0u64;
        // While the answers are still an empty region's, what an element opens opens nothing: over
        // it, carving the opening leaves a billion metres, and the element's own answer is taken
        // whatever it opens (an element asked alone, `World::entry_distances`: a lake's module
        // asked once a point, not twice).
        let mut bare = self.region.empty();

        for entry in &log.sdf_elements {
            let end = entry.placed.sdf_after_edits().min(log.edits.len());
            if cursor < end {
                let t = Instant::now();
                let marking = who.as_deref().is_some_and(|w| w.iter().any(|&e| e != NO_ELEMENT));
                if marking {
                    before.clear();
                    before.extend(out.iter().map(|a| a.distance));
                }
                log.edits.apply_batch_range_baked(cursor, end, points, out, exact_within, &mut usable);
                if marking && let Some(w) = who.as_deref_mut() {
                    unmark_nearer(w, &before, out);
                }
                in_edits += t.elapsed();
                cursor = end;
                farthest = None;
                bare = false;
            }

            if skip.contains(&entry.placed.id) {
                continue;
            }
            work += 1;
            // What opens (a lake's basin: `Region::opens`, phase S) may change a point inside the
            // ground as well as one outside it.
            let opens = !bare && matches!(&entry.source, SdfSource::Wasm(c) if c.opens());
            let box_d = aabb_to_aabb_distance(blo, bhi, entry.world_lo, entry.world_hi);
            if box_d > 0.0 {
                let (batch_max_d, batch_max_abs) = *farthest.get_or_insert_with(|| {
                    work += out.len() as u64;
                    out.iter().fold((f32::NEG_INFINITY, 0.0), |(m, a), ans| (max_f32(m, ans.distance), max_f32(a, ans.distance.abs())))
                });
                if (if opens { batch_max_abs } else { batch_max_d }) <= box_d - entry.world_blend {
                    continue;
                }
            }
            // It may change the answers: what is farthest is found again after it.
            farthest = None;
            bare = false;
            work += points.len() as u64;

            let tf = entry.placed.transform();
            let scale = entry.placed.scale;
            let blend = entry.world_blend;

            match &entry.source {
                SdfSource::PromotedMesh(mesh_sdf) => {
                    // Macro-LOD guard: when the chunk/viewer scale is far coarser than the promoted
                    // element (e.g., person voxels over a tiny-scale tree trunk), skip the
                    // sub-voxel `PromotedMesh` so thin trunks never disintegrate into floating shards;
                    // the crisp procedural `Scene` proxy renders & collides at macro scale instead.
                    if size > scale * PROMOTED_SDF_MAX_SIZE_RATIO {
                        continue;
                    }
                    let inv_scale = 1.0 / scale;
                    let has_local_edits = !entry.local_edits.is_empty();
                    let has_local_add = entry.has_local_add;
                    // Its solid at every point it may change, then its own edits on them all at
                    // once (kept by place, and baked past many: `World::local_log`), not one
                    // point at a time.
                    local_pts.clear();
                    active_idx.clear();
                    elem_out.clear();
                    for (idx, (&p, cur)) in points.iter().zip(out.iter()).enumerate() {
                        let pd = point_to_aabb_distance(p, entry.world_lo, entry.world_hi);
                        if pd > 0.0 && cur.distance <= pd {
                            continue;
                        }
                        let local_p = tf.world_to_local_point(p);
                        // Tight upper bound: only care about triangles closer than `cur.distance`,
                        // or interior depth when already in a solid (`0.0`: `MeshSdf::sample` still
                        // finds exact depth when inside its AABB, while skipping every mesh outside).
                        let max_local = if has_local_add {
                            f32::INFINITY
                        } else if cur.distance > 0.0 {
                            cur.distance * inv_scale
                        } else {
                            0.0
                        };
                        let ans_local = match mesh_sdf.sample(local_p, max_local) {
                            Some(a) => a,
                            None if has_local_add => Answer::new(1e4, cur.material),
                            None => continue,
                        };
                        active_idx.push(idx);
                        local_pts.push(local_p);
                        elem_out.push(ans_local);
                    }
                    if has_local_edits && !local_pts.is_empty() {
                        entry.local_edits.apply_batch_range_baked(0, entry.local_edits.len(), &local_pts, &mut elem_out, exact_within / scale, &mut |_| true);
                    }
                    for (&idx, ans_local) in active_idx.iter().zip(elem_out.iter()) {
                        let d_world = ans_local.distance * scale;
                        if d_world < out[idx].distance {
                            out[idx] = Answer { distance: d_world, material: ans_local.material, ..out[idx] };
                            if let Some(w) = who.as_deref_mut() {
                                w[idx] = entry.placed.id;
                            }
                        }
                    }
                }
                SdfSource::Wasm(compiled) => {
                    local_pts.clear();
                    active_idx.clear();
                    for (idx, (&p, ans)) in points.iter().zip(out.iter()).enumerate() {
                        let pd = point_to_aabb_distance(p, entry.world_lo, entry.world_hi);
                        let reach = if opens { ans.distance.abs() } else { ans.distance };
                        if pd > 0.0 && reach <= pd - blend {
                            continue;
                        }
                        active_idx.push(idx);
                        local_pts.push(tf.world_to_local_point(p));
                    }
                    if local_pts.is_empty() {
                        continue;
                    }

                    let id = entry.placed.id;
                    let seed = entry.placed.seed;
                    let bits = param_bits(&entry.placed.params);
                    let need_new = self.instances.0.get(&id).is_none_or(|(s, b, c, _)| *s != seed || *b != bits || !Arc::ptr_eq(c, compiled));
                    if need_new {
                        let inst = compiled.instantiate_with(seed, &entry.placed.params)?;
                        self.instances.0.insert(id, (seed, bits, compiled.clone(), inst));
                    }
                    let local_size = (size / scale).clamp(SMALLEST, crate::FARTHEST);
                    let res = {
                        let (_, _, _, wasm) = self.instances.0.get_mut(&id).unwrap();
                        wasm.sample(&local_pts, local_size, &mut elem_out).and_then(|()| if opens { wasm.opens(&local_pts, local_size, &mut opened) } else { Ok(false) })
                    };
                    let did_open = match res {
                        Ok(did) => did,
                        Err(e) => {
                            self.instances.0.remove(&id);
                            return Err(e);
                        }
                    };

                    if did_open {
                        // What it opens carved out first, smoothly, its walls left of what they were;
                        // then what it answers (the water in it, a bed) added, not blended.
                        for ((&idx, &ans_e), &o) in active_idx.iter().zip(elem_out.iter()).zip(opened.iter()) {
                            let cur = out[idx];
                            let o_world = o * scale;
                            let carved = if blend > 0.0 { -smooth_union(-cur.distance, o_world, blend) } else { max_f32(cur.distance, -o_world) };
                            let d_world = ans_e.distance * scale;
                            // Its water too: what it opens is cut out of the water about it, then its
                            // own added.
                            let carved_water = if cur.water < 0.5 * crate::DRY {
                                if blend > 0.0 { -smooth_union(-cur.water, o_world, blend) } else { max_f32(cur.water, -o_world) }
                            } else {
                                cur.water
                            };
                            let water = min_f32(carved_water, water_of(ans_e, scale));
                            out[idx] = if d_world < carved { Answer { distance: d_world, material: ans_e.material, water } } else { Answer { distance: carved, material: cur.material, water } };
                            if d_world < carved && let Some(w) = who.as_deref_mut() {
                                w[idx] = id;
                            }
                        }
                        continue;
                    }
                    for (&idx, &ans_e) in active_idx.iter().zip(elem_out.iter()) {
                        let d_world = ans_e.distance * scale;
                        let cur = out[idx];
                        let mat = if d_world < cur.distance { ans_e.material } else { cur.material };
                        let dist = if blend > 0.0 { smooth_union(cur.distance, d_world, blend) } else { min_f32(cur.distance, d_world) };
                        out[idx] = Answer { distance: dist, material: mat, water: min_f32(cur.water, water_of(ans_e, scale)) };
                        if d_world < cur.distance && let Some(w) = who.as_deref_mut() {
                            w[idx] = id;
                        }
                    }
                }
            }
        }

        ELEMENT_WORK.with(|c| c.set(c.get() + work));
        let t = Instant::now();
        if cursor < log.edits.len() {
            let marking = who.as_deref().is_some_and(|w| w.iter().any(|&e| e != NO_ELEMENT));
            if marking {
                before.clear();
                before.extend(out.iter().map(|a| a.distance));
            }
            log.edits.apply_batch_range_baked(cursor, log.edits.len(), points, out, exact_within, &mut usable);
            if marking && let Some(w) = who {
                unmark_nearer(w, &before, out);
            }
        }
        if water {
            log.water.apply_batch(points, out);
        }
        in_edits += t.elapsed();
        // What was not the edits was the elements.
        add(Part::Edits, Instant::now() - in_edits);
        add(Part::Elements, started + in_edits);
        Ok(())
    }
}

/// Points whose surface edits brought nearer than `before` are the edits', no element's.
fn unmark_nearer(who: &mut [u32], before: &[f32], out: &[Answer]) {
    for ((w, &b), a) in who.iter_mut().zip(before).zip(out) {
        if a.distance < b {
            *w = NO_ELEMENT;
        }
    }
}

impl<R: Region, L: Borrow<ComposedLog>> Region for Composed<R, L> {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        self.sample_in(points, size, out, &[], true, None)
    }

    fn built(&self, lo: [f32; 3], hi: [f32; 3]) -> bool {
        self.log.borrow().edits.any_within(lo, hi)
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

/// One live placed element running on the main thread for `tick` / `interact`.
struct LiveElement {
    placed: PlacedElement,
    /// Its scene as its module makes it, cut by its clips (and, promoted, without the parts whose
    /// points were carved away): what its physics, supports and collisions are of.
    local_scene: Scene,
    staged: bool,
    /// `local_scene` with the parts carved away, if any are.
    whole: Option<Box<Scene>>,
    /// What it draws: `local_scene`, or once promoted and carved, that with its solid carved as
    /// `carving` says (`carved::Carver::carve`; its other meshes at the same indices).
    drawn_scene: Scene,
    /// What its promoted solid is carved by (`None` until the world says, or unpromoted).
    carving: Option<Carving>,
    /// Bumped whenever what it should draw changes: a carving made in the background is shown
    /// only if it was asked for this one (`CarveWorker`).
    generation: u64,
    /// The detail level its carving is drawn at (`carved::Carver::carve_at`; `set_view`).
    level: u32,
    /// Where the viewer's eyes were and how tall they were when it was last drawn: its bricks are
    /// drawn finer near them (`carved::Carver::carve_seen`).
    seen: Option<([f64; 3], f32)>,
    physics: ObjectPhysics,
    /// Unedited clipped mesh physics, kept so local edits can recompute `physics` cleanly.
    base_physics: ObjectPhysics,
    /// Cached exact local solid of the clipped scene (only built when clipped or locally edited).
    mesh_sdf: Option<Arc<MeshSdf>>,
    // State-only lives are evicted after building the scene. Their events
    // cannot also run through a second, stateful tick or interaction hook.
    wasm: Option<Wasm>,
    /// Which of the instances made in this runtime `wasm` is (`ElementRuntime::script_of`).
    script: u64,
    /// Raw affordances declared by the module before revalidation against clips/edits.
    raw_affordances: crate::Affordances,
    /// Whether the module declared vehicle parts before any cut/mask stripped them.
    raw_has_parts: bool,
    /// What it offers a character (`Region::affordances`, phase M), revalidated against its
    /// surviving material after all clips, masks and local edits (I3).
    affordances: crate::Affordances,
    /// What it is made of that moves it (`Region::parts`, phase N), in its own frame: nothing once
    /// it is cut apart or masked (half a car is no car).
    parts: crate::Parts,
    /// What it is to work with, wear, fit and drive (`Region::gear`, ISLAND_PLAN.md I5): as its module
    /// says, and what of that is left to it cut and carved as it is.
    raw_gear: Arc<crate::Gear>,
    gear: Arc<crate::Gear>,
    held: bool,
    /// When true for a promoted element (viewer size > `scale * PROMOTED_SDF_MAX_SIZE_RATIO`),
    /// keeps its solid mesh collidable in `SceneWorld` as a macro-scale proxy (the coarse SDF
    /// skips it).
    solid_proxy: bool,
}

impl LiveElement {
    fn skip_solid(&self) -> bool {
        self.placed.is_promoted() && !self.solid_proxy
    }
}

/// Owns live per-placement sandboxed Wasmtime instances for runtime `tick` / `interact` and
/// synchronizes their procedural `Scene` layers into `SceneWorld`.
#[derive(Default)]
pub struct ElementRuntime {
    /// In order of id: every replica of a world (R3) runs their scripts in the same order, however
    /// each came to have them.
    live: Vec<LiveElement>,
    /// Instances made, ever.
    scripts: u64,
    /// The scripts of elements taken away since `keep_scripts`, by which each is: an element put
    /// back as it was is given its own again (`give_script`), not one begun anew.
    kept: Option<BTreeMap<u64, Wasm>>,
    carver: Carver,
    /// With it, carvings are made on its thread and shown when done (`carve_in_background`).
    worker: Option<CarveWorker>,
    generations: u64,
    /// What an element about to be spawned shows while its carving is made (`show_meanwhile`).
    meanwhile: HashMap<u32, Scene>,
    /// Where the viewer's eyes are and how tall they are (`set_view`).
    view: Option<([f64; 3], f32)>,
}

/// Viewer heights away within which a carved element is drawn at its finest; each doubling of that
/// is a level coarser (`carved::MAX_LEVEL` at most).
const FINEST_WITHIN: f64 = 8.0;
/// Viewer heights the viewer moves (or a change in their height) before a carved element near
/// enough to be drawn finer about them is drawn again for where they are.
const REDRAW_HEIGHTS: f64 = 1.0;
/// How far past (or short of) a level's distance an element must be to be drawn at the next level:
/// it does not flicker between two as one walks about the line.
const LEVEL_HYSTERESIS: f64 = 1.25;

/// The level `placed` (its `physics`) is drawn at for a viewer `size` tall with eyes at `eye`, kept
/// at `now` while it is near the line between two.
fn level_for(placed: &PlacedElement, physics: &ObjectPhysics, eye: [f64; 3], size: f32, now: Option<u32>) -> u32 {
    let tf = placed.transform();
    let c = tf.local_to_world_point(physics.local_center);
    let d = ((0..3).map(|a| (c[a] as f64 - eye[a]).powi(2)).sum::<f64>().sqrt() - 0.5 * physics.world_span as f64).most(0.0);
    let heights = d / size.most(1e-4) as f64;
    let at = |k: f64| -> u32 {
        let mut level = 0;
        while level < crate::carved::MAX_LEVEL && heights > FINEST_WITHIN * k * 2f64.powi(level as i32) {
            level += 1;
        }
        level
    };
    let plain = at(1.0);
    match now {
        Some(n) if plain > n => at(LEVEL_HYSTERESIS).max(n),
        Some(n) if plain < n => at(1.0 / LEVEL_HYSTERESIS).min(n),
        Some(n) => n,
        None => plain,
    }
}

/// A carving asked of the worker: the element `id`'s solid of `scene`, as `carving` carves it.
struct CarveJob {
    id: u32,
    generation: u64,
    level: u32,
    eye: Option<Eye>,
    scene: Scene,
    carving: Carving,
}

/// Makes carvings on its own thread (`carved::Carver`, with its caches), so drawing a carved
/// element never holds up an action (`WORLD_PLAN.md`, phase J: a stroke beside a much-carved
/// element took up to three seconds, played by hand 2026-11-28). What an element draws is not part
/// of the world's state: physics, saves and replays are as they were; only when it is seen changes.
struct CarveWorker {
    jobs: std::sync::mpsc::Sender<CarveJob>,
    done: std::sync::mpsc::Receiver<(u32, u64, Option<Scene>)>,
    /// The generation each element wants drawn: a job asked for an older one is skipped unmade.
    wanted: Arc<std::sync::Mutex<HashMap<u32, u64>>>,
    pending: usize,
}

impl CarveWorker {
    fn start() -> CarveWorker {
        let (jobs, inbox) = std::sync::mpsc::channel::<CarveJob>();
        let (outbox, done) = std::sync::mpsc::channel();
        let wanted: Arc<std::sync::Mutex<HashMap<u32, u64>>> = Arc::default();
        let still = wanted.clone();
        std::thread::Builder::new()
            .name("carver".into())
            .spawn(move || {
                let mut carver = Carver::new();
                for job in inbox {
                    let current = still.lock().map(|w| w.get(&job.id) == Some(&job.generation)).unwrap_or(false);
                    let made = current.then(|| carver.carve_seen(&job.scene, &job.carving, job.level, job.eye));
                    if outbox.send((job.id, job.generation, made)).is_err() {
                        return;
                    }
                }
            })
            .expect("a thread for carving");
        CarveWorker { jobs, done, wanted, pending: 0 }
    }

    fn ask(&mut self, id: u32, generation: u64, level: u32, eye: Option<Eye>, scene: &Scene, carving: &Carving) {
        if let Ok(mut w) = self.wanted.lock() {
            w.insert(id, generation);
        }
        if self.jobs.send(CarveJob { id, generation, level, eye, scene: scene.clone(), carving: carving.clone() }).is_ok() {
            self.pending += 1;
        }
    }

    fn forget(&mut self, id: u32) {
        if let Ok(mut w) = self.wanted.lock() {
            w.remove(&id);
        }
    }
}

impl ElementRuntime {
    pub fn new() -> ElementRuntime {
        ElementRuntime::default()
    }

    /// Carved elements are left as their modules made them to look at (`true`): for a world no one
    /// looks at, as a session's is. What they are to everything else does not change.
    pub fn leave_undrawn(&mut self, undrawn: bool) {
        self.carver.unseen = undrawn;
    }

    /// Makes carvings on a thread of their own (`true`) and shows each when done (`finished_carvings`),
    /// or here, before an action returns (`false`, the default: tests and tools see them at once).
    pub fn carve_in_background(&mut self, on: bool) {
        match (on, self.worker.is_some()) {
            (true, false) => self.worker = Some(CarveWorker::start()),
            (false, true) => self.worker = None,
            _ => {}
        }
    }

    /// Carvings made in the background since last asked that are still wanted: each element's id
    /// and its world scene, now drawn (one being carried is drawn by whoever carries it).
    pub fn finished_carvings(&mut self) -> Vec<(u32, Scene)> {
        let mut out = Vec::new();
        let Some(worker) = &mut self.worker else { return out };
        while let Ok((id, generation, made)) = worker.done.try_recv() {
            worker.pending = worker.pending.saturating_sub(1);
            let Some(scene) = made else { continue };
            let Some(l) = self.live.iter_mut().find(|l| l.placed.id == id) else { continue };
            if l.generation != generation {
                continue;
            }
            l.drawn_scene = scene;
            if !l.held {
                out.push((id, transform_scene(&l.drawn_scene, l.placed.transform())));
            }
        }
        out
    }

    /// Waits for every carving asked of the background (for tests), then as `finished_carvings`.
    pub fn wait_for_carvings(&mut self) -> Vec<(u32, Scene)> {
        let mut out = Vec::new();
        while self.worker.as_ref().is_some_and(|w| w.pending > 0) {
            out.extend(self.finished_carvings());
            std::thread::yield_now();
        }
        out
    }

    /// Has the element `piece`, about to be spawned from `original` cut by `clip`, show `original`'s
    /// drawing cut so while its own carving is made: its carves are seen at once.
    pub fn show_meanwhile(&mut self, original: u32, piece: u32, clip: ClipPlane) {
        if self.worker.is_none() {
            return;
        }
        if let Some(l) = self.live.iter().find(|l| l.placed.id == original && l.carving.is_some()) {
            self.meanwhile.insert(piece, clip_scene(&l.drawn_scene, &[clip]));
        }
    }

    /// The viewer's eyes are at `eye`, and they are `size` tall: each carved element is drawn at the
    /// level of detail its distance in viewer heights asks (`level_for`). The world scenes of those
    /// drawn again at once (made here, without a background thread); in the background they are
    /// among `finished_carvings` once made.
    pub fn set_view(&mut self, eye: [f64; 3], size: f32) -> Vec<(u32, Scene)> {
        self.view = Some((eye, size));
        let mut out = Vec::new();
        for l in &mut self.live {
            if l.carving.is_none() {
                continue;
            }
            let level = level_for(&l.placed, &l.physics, eye, size, Some(l.level));
            let moved = l.seen.is_none_or(|(e, s)| s != size || (0..3).map(|a| (e[a] - eye[a]).powi(2)).sum::<f64>().sqrt() > REDRAW_HEIGHTS * size as f64);
            // At the coarsest level all over, where the eyes are changes nothing.
            if level == l.level && (!moved || level >= crate::carved::MAX_LEVEL) {
                continue;
            }
            l.level = level;
            let meanwhile = l.drawn_scene.clone();
            let asked = self.worker.is_some();
            Self::draw(&mut self.carver, &mut self.worker, &mut self.generations, l, meanwhile, self.view);
            if !asked && !l.held {
                out.push((l.placed.id, transform_scene(&l.drawn_scene, l.placed.transform())));
            }
        }
        out
    }

    /// The level of detail the element `id` is drawn at.
    pub fn level_of(&self, id: u32) -> Option<u32> {
        self.live.iter().find(|l| l.placed.id == id).map(|l| l.level)
    }

    /// Whether carvings asked of the background are still being made.
    pub fn carving_pending(&self) -> bool {
        self.worker.as_ref().is_some_and(|w| w.pending > 0)
    }

    /// What `l` should draw for `carving`: made now, or asked of the worker while it draws
    /// `meanwhile` (what it drew before; for a new element, its scene uncarved). Bumps its generation
    /// either way, so a carving still being made for what it was is not shown.
    fn draw(carver: &mut Carver, worker: &mut Option<CarveWorker>, generations: &mut u64, l: &mut LiveElement, meanwhile: Scene, view: Option<([f64; 3], f32)>) {
        *generations += 1;
        l.generation = *generations;
        l.seen = view;
        let tf = l.placed.transform();
        let eye = view.map(|(e, size)| Eye { at: tf.world_to_local_point(e.map(|c| c as f32)), size: size / tf.scale.most(1e-6) });
        match (&l.carving, worker) {
            (None, w) => {
                if let Some(w) = w {
                    w.forget(l.placed.id);
                }
                l.drawn_scene = l.local_scene.clone();
            }
            // No one looks: it is drawn as its module made it.
            (Some(_), _) if carver.unseen => l.drawn_scene = l.local_scene.clone(),
            (Some(c), None) => l.drawn_scene = carver.carve_seen(&l.local_scene, c, l.level, eye),
            (Some(c), Some(w)) => {
                w.ask(l.placed.id, l.generation, l.level, eye, &l.local_scene, c);
                l.drawn_scene = meanwhile;
            }
        }
    }

    pub fn placed(&self) -> impl Iterator<Item = &PlacedElement> {
        self.live.iter().map(|l| &l.placed)
    }

    pub fn len(&self) -> usize {
        self.live.len()
    }

    pub fn is_empty(&self) -> bool {
        self.live.is_empty()
    }

    pub fn get(&self, id: u32) -> Option<&PlacedElement> {
        self.live.iter().find(|l| l.placed.id == id).map(|l| &l.placed)
    }

    /// Returns the deterministic physical summary (local bounds, world mass, span, rooted state)
    /// of a live placed element.
    pub fn physics_of(&self, id: u32) -> Option<ObjectPhysics> {
        self.live.iter().find(|l| l.placed.id == id).map(|l| l.physics)
    }

    /// What the element `id`'s module answers `host.relations` with from now on (phase O).
    pub fn see_relations(&mut self, id: u32, relations: Vec<crate::Related>) {
        if let Some(wasm) = self.live.iter_mut().find(|l| l.placed.id == id).and_then(|l| l.wasm.as_mut()) {
            wasm.see_relations(relations);
        }
    }

    /// What the element `id` offers a character (phase M), in its own frame.
    pub fn affordances_of(&self, id: u32) -> Option<&crate::Affordances> {
        self.live.iter().find(|l| l.placed.id == id && !l.held).map(|l| &l.affordances)
    }

    /// What the element `id` is made of that moves it (phase N), in its own frame: none if it is
    /// carried or cut apart.
    pub fn parts_of(&self, id: u32) -> Option<&crate::Parts> {
        self.live.iter().find(|l| l.placed.id == id && !l.held).map(|l| &l.parts).filter(|p| !p.is_empty())
    }

    /// What the element `id` is to work with, wear, fit and drive, in its own frame, carried or not
    /// (ISLAND_PLAN.md, I5).
    pub fn gear_of(&self, id: u32) -> Option<&Arc<crate::Gear>> {
        self.live.binary_search_by_key(&id, |l| l.placed.id).ok().map(|i| &self.live[i].gear)
    }

    /// The placed elements whose gear is `like` that, by id, in order.
    pub fn geared(&self, like: impl Fn(&crate::Gear) -> bool) -> Vec<u32> {
        self.live.iter().filter(|l| like(&l.gear)).map(|l| l.placed.id).collect()
    }

    /// The placed elements made of parts (phase N), by id, in order.
    pub fn with_parts(&self) -> Vec<u32> {
        let mut ids: Vec<u32> = self.live.iter().filter(|l| !l.held && !l.parts.is_empty()).map(|l| l.placed.id).collect();
        ids.sort_unstable();
        ids
    }

    /// The placed elements that offer a character anything, by id.
    pub fn offering(&self) -> Vec<u32> {
        self.live.iter().filter(|l| !l.held && !l.affordances.is_empty()).map(|l| l.placed.id).collect()
    }

    /// The element `id`'s control worked with `inputs` by `worker` (phase M; their velocity and
    /// spin its own) at the world's `time`: what it did, its commands applied within its own layer
    /// (`propel` and `jolt` are the world's to do).
    pub fn control(&mut self, id: u32, inputs: &crate::Inputs, time: f32, worker: &PlayerState, world: &mut SceneWorld) -> Result<Applied> {
        let l = self.live.iter_mut().find(|l| l.placed.id == id && !l.held).ok_or_else(|| wasmtime::format_err!("element {id} is not here to work"))?;
        let tf = l.placed.transform();
        let local_ps = tf.world_to_local_player(worker, 0);
        let cmds = l.wasm.as_mut().ok_or_else(|| wasmtime::format_err!("this element has no control script"))?.control(inputs, time, &local_ps)?;
        Ok(world.apply_for(id, &cmds, Some(tf)))
    }

    /// Logical bounds for occupancy checks, including solids hidden by a
    /// drawing proxy. A promoted object's edited bounds live in the SDF log.
    pub(crate) fn solid_bounds_except<'a>(&'a self, id: u32, riders: &'a [u32]) -> impl Iterator<Item = (u32, ([f32; 3], [f32; 3]))> + 'a {
        self.live.iter().filter(move |l| l.placed.id != id && !riders.contains(&l.placed.id) && !l.held && !l.placed.is_promoted() && l.physics.solid_triangles > 0)
            .map(|l| (l.placed.id, l.placed.transform().world_bounds(ElementBounds { lo: l.physics.local_lo, hi: l.physics.local_hi, blend: 0.0 })))
    }

    /// Replace a stationary lifecycle layer and the holds it offers after all
    /// checks pass. `local` is the proposed scene (already clipped if `pl.clips` is non-empty)
    /// before carving. A carved body is carved again by the same edits; until a background
    /// carving is done it shows what it drew, never the new wood uncarved. No guest calls or
    /// other fallible work on the commit path.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn grow(
        &mut self,
        pl: &PlacedElement,
        local: Scene,
        climbs: Vec<crate::ClimbOffer>,
        base_physics: ObjectPhysics,
        mesh_sdf: Option<Arc<MeshSdf>>,
        carving: Option<Carving>,
        world: &mut SceneWorld,
    ) -> Scene {
        let l = self.live.iter_mut().find(|l| l.placed.id == pl.id).expect("checked live body");
        let tf = pl.transform();
        l.placed = pl.clone();
        l.base_physics = base_physics;
        l.mesh_sdf = mesh_sdf;
        l.physics = weighed(pl, base_physics, l.mesh_sdf.as_deref(), &local);
        l.carving = carving.filter(|_| pl.is_promoted());
        (l.local_scene, l.whole) = dressed(pl, local, l.mesh_sdf.as_deref(), l.carving.as_ref());
        world.add_layer_filtered(pl.id, &l.local_scene, Some(tf), l.skip_solid());
        l.raw_affordances = crate::Affordances { climbs, ..Default::default() };
        l.affordances = revalidate_affordances(
            &l.raw_affordances,
            &pl.clips,
            &pl.clip_limits,
            l.mesh_sdf.as_deref(),
            &pl.local_edits,
            l.raw_has_parts,
        );
        world.set_holds(pl.id, &l.affordances.climbs);
        let meanwhile = l.drawn_scene.clone();
        Self::draw(&mut self.carver, &mut self.worker, &mut self.generations, l, meanwhile, self.view);
        transform_scene(&l.drawn_scene, tf)
    }

    /// Updates the stored parameters of a live element whose shape did not change (e.g. a staged
    /// descendant transitioning from a whole-tree form to a cut-stump form at partition time).
    pub(crate) fn set_fragment_form(&mut self, id: u32, params: Vec<f32>, climbs: Vec<crate::ClimbOffer>, world: &mut SceneWorld) {
        let l = self.live.iter_mut().find(|l| l.placed.id == id).expect("validated fragment");
        l.placed.params = params;
        l.raw_affordances = crate::Affordances { climbs, ..Default::default() };
        l.affordances = l.raw_affordances.clone();
        world.set_holds(id, &l.affordances.climbs);
    }

    /// The original stage, before any carve took what was fastened to it.
    pub(crate) fn stage_scene(&self, id: u32) -> Option<&Scene> {
        let l = self.live.iter().find(|l| l.placed.id == id && l.staged)?;
        Some(l.whole.as_deref().unwrap_or(&l.local_scene))
    }

    /// The element-local `Scene` of a live placed element as its module makes it (clipped), with what is
    /// carved away of it since still there.
    pub(crate) fn whole_scene_of(&self, id: u32) -> Option<&Scene> {
        self.live.iter().find(|l| l.placed.id == id).map(|l| l.whole.as_deref().unwrap_or(&l.local_scene))
    }

    /// Returns the element-local (already clipped) `Scene` of a live placed element, useful for
    /// rendering in-hand carry previews and drop ghosts.
    pub fn local_scene_of(&self, id: u32) -> Option<&Scene> {
        self.live.iter().find(|l| l.placed.id == id).map(|l| &l.local_scene)
    }

    /// The element-local `Scene` a live element is drawn as: its `local_scene`, its promoted solid
    /// carved (in-hand previews and drop ghosts show it so).
    pub fn drawn_scene_of(&self, id: u32) -> Option<&Scene> {
        self.live.iter().find(|l| l.placed.id == id).map(|l| &l.drawn_scene)
    }

    /// What is drawn of every element not in someone's hands, where each is.
    pub fn drawn_layers(&self) -> Vec<(u32, Scene)> {
        self.live.iter().filter(|l| !l.held).map(|l| (l.placed.id, transform_scene(&l.drawn_scene, l.placed.transform()))).collect()
    }

    /// Whether `id` should currently omit its solid meshes from `SceneWorld` / Bevy rendering.
    pub fn should_skip_solid(&self, id: u32) -> bool {
        self.live.iter().find(|l| l.placed.id == id).is_some_and(LiveElement::skip_solid)
    }

    /// Instantiates a placed element, applies any `placed.clips` deterministically, registers its
    /// `Scene` layer in `world` (omitting `solid: true` instances when promoted at fine scale),
    /// and returns the world-transformed `Scene` ready for GPU upload.
    pub fn spawn(&mut self, placed: PlacedElement, compiled: &CompiledElement, world: &mut SceneWorld) -> Result<Scene> {
        self.spawn_for_size(placed, compiled, world, SIZES_PERSON)
    }

    /// Like `spawn`, initializing the macro-LOD solid proxy state for `viewer_size`.
    pub fn spawn_for_size(&mut self, placed: PlacedElement, compiled: &CompiledElement, world: &mut SceneWorld, viewer_size: f32) -> Result<Scene> {
        self.spawn_carved(placed, compiled, world, viewer_size, None)
    }

    /// Like `spawn_for_size`, its promoted solid drawn as `carving` carves it.
    pub fn spawn_carved(
        &mut self,
        placed: PlacedElement,
        compiled: &CompiledElement,
        world: &mut SceneWorld,
        viewer_size: f32,
        carving: Option<Carving>,
    ) -> Result<Scene> {
        self.spawn_carved_with(placed, compiled, world, viewer_size, carving, None)
    }

    /// Like `spawn_carved`, reusing an already-built clipped `mesh_sdf` when available.
    pub fn spawn_carved_with(
        &mut self,
        placed: PlacedElement,
        compiled: &CompiledElement,
        world: &mut SceneWorld,
        viewer_size: f32,
        carving: Option<Carving>,
        mesh_sdf: Option<Arc<MeshSdf>>,
    ) -> Result<Scene> {
        placed.validate()?;
        let mut wasm = compiled.compiled.instantiate_with(placed.seed, &placed.params)?;
        let mut raw_scene = wasm.scene()?;
        raw_scene.check_fastened()?;
        if let Some(switch) = compiled.definition.switch {
            switch.check_scene(&raw_scene)?;
            // Only a committed life can power a light. Fragments stay dark.
            raw_scene.lights.clear();
        }
        let raw_affordances = wasm.affordances()?;
        let raw_parts = wasm.parts()?;
        let raw_gear = Arc::new(geared(wasm.gear()?, &raw_scene)?);
        let raw_has_parts = !raw_parts.is_empty();
        let has_mask_or_clip = !placed.clips.is_empty() || !placed.local_edits.is_empty();
        // Articulated vehicle `parts` survive local carving (`a_carved_car_still_drives_taking_its_carving_along`)
        // and are stripped only when the body is cut apart (`!placed.clips.is_empty()`).
        let parts = if placed.clips.is_empty() { raw_parts } else { crate::Parts::default() };
        let staged = compiled.definition.staged;
        let clipped = clip_scene_scoped(&raw_scene, &placed.clips, &placed.clip_limits);
        let base_physics = ObjectPhysics::compute(&clipped, placed.scale);
        let mesh_sdf = if has_mask_or_clip {
            mesh_sdf.or_else(|| MeshSdf::from_solid_scene(&clipped).map(Arc::new))
        } else {
            mesh_sdf
        };
        let physics = weighed(&placed, base_physics, mesh_sdf.as_deref(), &clipped);
        let affordances = revalidate_affordances(
            &raw_affordances,
            &placed.clips,
            &placed.clip_limits,
            mesh_sdf.as_deref(),
            &placed.local_edits,
            raw_has_parts,
        );
        let gear = left_of(&raw_gear, &placed, mesh_sdf.as_deref());
        let carving = carving.filter(|_| placed.is_promoted());
        let (local_scene, whole) = dressed(&placed, clipped, mesh_sdf.as_deref(), carving.as_ref());
        let solid_proxy = placed.is_promoted() && viewer_size > placed.scale * PROMOTED_SDF_MAX_SIZE_RATIO;
        let skip_solid = placed.is_promoted() && !solid_proxy;
        let tf = placed.transform();
        world.add_layer_filtered(placed.id, &local_scene, Some(tf), skip_solid);
        world.set_holds(placed.id, &affordances.climbs);
        world.set_hulls(placed.id, &local_scene, &parts);
        // Spawned again as it was (an undo, a reload), it shows what it drew until made again.
        let prev = self.take_live(placed.id);
        let meanwhile = match self.meanwhile.remove(&placed.id) {
            Some(s) => s,
            None => prev.unwrap_or_else(|| local_scene.clone()),
        };
        let level = self.view.map_or(0, |(eye, size)| level_for(&placed, &physics, eye, size, None));
        self.scripts += 1;
        let script = self.scripts;
        let wasm = compiled.definition.forms.is_empty().then_some(wasm);
        let mut l = LiveElement {
            placed,
            staged,
            whole,
            drawn_scene: Scene::default(),
            local_scene,
            carving,
            generation: 0,
            level,
            seen: None,
            physics,
            base_physics,
            mesh_sdf,
            wasm,
            script,
            raw_affordances,
            raw_has_parts,
            affordances,
            parts,
            raw_gear,
            gear,
            held: false,
            solid_proxy,
        };
        Self::draw(&mut self.carver, &mut self.worker, &mut self.generations, &mut l, meanwhile, self.view);
        let world_scene = transform_scene(&l.drawn_scene, tf);
        self.live.insert(self.live.partition_point(|o| o.placed.id < l.placed.id), l);
        Ok(world_scene)
    }

    /// The element `id` taken out, its script kept if scripts are (`keep_scripts`): what it drew.
    fn take_live(&mut self, id: u32) -> Option<Scene> {
        let i = self.live.binary_search_by_key(&id, |l| l.placed.id).ok()?;
        let l = self.live.remove(i);
        if let (Some(kept), Some(wasm)) = (&mut self.kept, l.wasm) {
            kept.insert(l.script, wasm);
        }
        Some(l.drawn_scene)
    }

    /// From now on (`true`), the script of an element taken away is kept, so the element can be put
    /// back as it was (`give_script`); or (`false`) no more, and those kept are let go.
    pub fn keep_scripts(&mut self, keep: bool) {
        match (keep, &self.kept) {
            (true, None) => self.kept = Some(BTreeMap::new()),
            (false, Some(_)) => self.kept = None,
            _ => {}
        }
    }

    /// Whether scripts of removed elements are currently being kept (`keep_scripts`).
    pub fn is_keeping_scripts(&self) -> bool {
        self.kept.is_some()
    }

    /// Lets go of the scripts kept (`keep_scripts`) that `wanted` does not want.
    pub fn let_go_scripts(&mut self, wanted: &dyn Fn(u64) -> bool) {
        if let Some(kept) = &mut self.kept {
            kept.retain(|s, _| wanted(*s));
        }
    }

    /// Keep the local layer in sync so carrying or rebuilding it cannot turn a
    /// discharged light back on. The live world applies the same command now.
    pub(crate) fn set_life_light(&mut self, id: u32, light: crate::Light, world: &mut SceneWorld) {
        let Ok(i) = self.live.binary_search_by_key(&id, |l| l.placed.id) else { return };
        let l = &mut self.live[i];
        for scene in [&mut l.local_scene, &mut l.drawn_scene] {
            scene.lights.clear();
            if light.intensity > 0.0 {
                scene.lights.push(light);
            }
        }
        if !l.held {
            world.apply_for(id, &[crate::Command::SetLight(light)], Some(l.placed.transform()));
        }
    }

    /// Which of the instances made here runs the element `id`'s script.
    pub fn script_of(&self, id: u32) -> Option<u64> {
        let i = self.live.binary_search_by_key(&id, |l| l.placed.id).ok()?;
        self.live[i].wasm.as_ref().map(|_| self.live[i].script)
    }

    /// Gives the element `id`, put back, the script it had (`script_of`), if it was kept. Whether it
    /// now has it.
    pub fn give_script(&mut self, id: u32, script: u64) -> bool {
        let Ok(i) = self.live.binary_search_by_key(&id, |l| l.placed.id) else { return false };
        let l = &mut self.live[i];
        if l.script == script {
            return true;
        }
        let Some(kept) = self.kept.as_mut() else { return false };
        let Some(wasm) = kept.remove(&script) else { return false };
        l.wasm = Some(wasm);
        l.script = script;
        true
    }

    /// What each scripted element's module keeps between calls (`Wasm::memory`), by id, in order.
    /// Stateless elements (no `tick`, `interact`, or `control`) are omitted.
    pub fn script_memories(&self) -> Vec<(u32, crate::wasm::ScriptMemory)> {
        self.live.iter().filter_map(|l| {
            let wasm = l.wasm.as_ref()?;
            wasm.has_script().then(|| (l.placed.id, wasm.memory()))
        }).collect()
    }

    /// The elements' scripts going on from `kept` (`script_memories` of another runtime).
    pub fn set_script_memories(&mut self, kept: &[(u32, crate::wasm::ScriptMemory)]) -> Result<()> {
        for (id, memory) in kept {
            let i = self.live.binary_search_by_key(id, |l| l.placed.id).map_err(|_| wasmtime::format_err!("there is no element {id} to give its script"))?;
            self.live[i].wasm.as_mut().ok_or_else(|| wasmtime::format_err!("element {id} has no script"))?.set_memory(memory)?;
        }
        Ok(())
    }

    /// Placed element ids whose scripts have stopped (`Wasm::is_stopped`), in order.
    pub fn stopped_scripts(&self) -> Vec<u32> {
        self.live.iter().filter(|l| l.wasm.as_ref().is_some_and(Wasm::is_stopped)).map(|l| l.placed.id).collect()
    }

    /// Update the placement's carving and return its world scene if the drawing changed.
    pub fn set_carving(&mut self, pl: &PlacedElement, carving: Option<Carving>, world: &mut SceneWorld) -> Option<Scene> {
        let l = self.live.iter_mut().find(|l| l.placed.id == pl.id)?;
        let edits_changed = l.placed.local_edits != pl.local_edits;
        if edits_changed {
            l.placed.local_edits.clone_from(&pl.local_edits);
            if !pl.local_edits.is_empty() && l.mesh_sdf.is_none() {
                l.mesh_sdf = MeshSdf::from_solid_scene(&l.local_scene).map(Arc::new);
            }
            l.physics = weighed(pl, l.base_physics, l.mesh_sdf.as_deref(), l.whole.as_deref().unwrap_or(&l.local_scene));
            l.affordances = revalidate_affordances(
                &l.raw_affordances,
                &l.placed.clips,
                &l.placed.clip_limits,
                l.mesh_sdf.as_deref(),
                &pl.local_edits,
                l.raw_has_parts,
            );
            world.set_holds(pl.id, &l.affordances.climbs);
            l.gear = left_of(&l.raw_gear, &l.placed, l.mesh_sdf.as_deref());
        }
        let carving = carving.filter(|_| l.placed.is_promoted());
        let parts_changed = l.placed.part_edits != pl.part_edits;
        l.placed.part_edits.clone_from(&pl.part_edits);
        let same = !parts_changed
            && match (&l.carving, &carving) {
                (None, None) => true,
                (Some(a), Some(b)) => a.same_as(b),
                _ => false,
            };
        if same {
            return None;
        }
        l.carving = carving;
        // What was fastened where it is now carved is gone, and is back where it no longer is.
        let had = l.local_scene.fastenings();
        let base = l.whole.take().map_or_else(|| std::mem::take(&mut l.local_scene), |s| *s);
        (l.local_scene, l.whole) = dressed(&l.placed, base, l.mesh_sdf.as_deref(), l.carving.as_ref());
        if !l.held && (parts_changed || had != l.local_scene.fastenings()) {
            world.readd_layer(pl.id, &l.local_scene, pl.transform(), l.skip_solid());
        }
        let meanwhile = l.drawn_scene.clone();
        let asked = self.worker.is_some() && l.carving.is_some();
        Self::draw(&mut self.carver, &mut self.worker, &mut self.generations, l, meanwhile, self.view);
        // Made in the background, it is shown when done (`finished_carvings`).
        if asked {
            return None;
        }
        Some(transform_scene(&l.drawn_scene, l.placed.transform()))
    }

    /// Whether the element `id` is drawn carved (its solid as its carving makes it).
    pub fn is_carved(&self, id: u32) -> bool {
        self.live.iter().any(|l| l.placed.id == id && l.carving.is_some())
    }

    /// Syncs macro-LOD solid proxies for all promoted elements against `viewer_size`.
    /// Returns `(id, world_scene, skip_solid)` for any element whose proxy visibility flipped.
    pub fn sync_macro_proxies(&mut self, viewer_size: f32, world: &mut SceneWorld) -> Vec<(u32, Scene, bool)> {
        let mut changed = Vec::new();
        for l in &mut self.live {
            if !l.placed.is_promoted() || l.held {
                continue;
            }
            let want_proxy = viewer_size > l.placed.scale * PROMOTED_SDF_MAX_SIZE_RATIO;
            if want_proxy != l.solid_proxy {
                l.solid_proxy = want_proxy;
                let tf = l.placed.transform();
                let skip = l.skip_solid();
                world.readd_layer(l.placed.id, &l.local_scene, tf, skip);
                changed.push((l.placed.id, transform_scene(&l.drawn_scene, tf), skip));
            }
        }
        changed
    }

    /// Moves and/or rotates a live placed element to `tf` without resetting its WASM instance,
    /// refreshing its `SceneWorld` layer (unless currently held) and returning the updated
    /// world-transformed `Scene` for GPU refresh.
    pub fn relocate(&mut self, id: u32, tf: PlacementTransform, world: &mut SceneWorld) -> Option<Scene> {
        let l = self.live.iter_mut().find(|l| l.placed.id == id)?;
        let scale_changed = l.placed.scale != tf.scale;
        l.placed.set_transform(tf);
        let tf = l.placed.transform();
        if scale_changed {
            let whole = l.whole.as_deref().unwrap_or(&l.local_scene);
            l.base_physics = ObjectPhysics::compute(whole, l.placed.scale);
            l.physics = weighed(&l.placed, l.base_physics, l.mesh_sdf.as_deref(), whole);
        }
        if !l.held {
            world.readd_layer(id, &l.local_scene, tf, l.skip_solid());
        }
        Some(transform_scene(&l.drawn_scene, tf))
    }

    /// The element `record.id` put exactly where `record` says (to the bit: no angle worked out
    /// again), its layer with it, as `relocate_fast` moves it. Its world scene, if it is here.
    pub fn put_record(&mut self, record: &PlacedElement, world: &mut SceneWorld) -> Option<Scene> {
        let i = self.live.binary_search_by_key(&record.id, |l| l.placed.id).ok()?;
        let l = &mut self.live[i];
        let scale_changed = l.placed.scale != record.scale;
        (l.placed.pos, l.placed.yaw, l.placed.rot, l.placed.scale) = (record.pos, record.yaw, record.rot, record.scale);
        let tf = l.placed.transform();
        if scale_changed {
            let whole = l.whole.as_deref().unwrap_or(&l.local_scene);
            l.base_physics = ObjectPhysics::compute(whole, l.placed.scale);
            l.physics = weighed(&l.placed, l.base_physics, l.mesh_sdf.as_deref(), whole);
        }
        if !l.held {
            world.relocate_layer_fast(record.id, &l.local_scene, tf, l.skip_solid());
        }
        Some(transform_scene(&l.drawn_scene, tf))
    }

    /// The elements in someone's hands, by id, in order.
    pub fn held_ids(&self) -> Vec<u32> {
        self.live.iter().filter(|l| l.held).map(|l| l.placed.id).collect()
    }

    /// Fast in-place transform update for bobbing, sailing, or falling un-held elements: updates
    /// `SceneWorld` instance transforms & AABBs directly while reusing existing `MeshBounds`/BVHs
    /// (zero triangle-BVH rebuilds, zero `ObjectPhysics` recomputation when scale is unchanged).
    pub fn relocate_fast(&mut self, id: u32, tf: PlacementTransform, world: &mut SceneWorld) -> bool {
        let Some(l) = self.live.iter_mut().find(|l| l.placed.id == id) else {
            return false;
        };
        let scale_changed = (l.placed.scale - tf.scale).abs() > 1e-6;
        l.placed.set_transform(tf);
        let tf = l.placed.transform();
        if scale_changed {
            l.physics = ObjectPhysics::compute(&l.local_scene, l.placed.scale);
        }
        if !l.held {
            world.relocate_layer_fast(id, &l.local_scene, tf, l.skip_solid())
        } else {
            true
        }
    }

    /// Marks a live element as carried in-hand (`held = true`, removing its solid collision from
    /// `SceneWorld` and pausing its `tick`/`interact`) or sets it back down into the world
    /// (`held = false`, restoring solid collision and returning its world `Scene`).
    pub fn set_held(&mut self, id: u32, held: bool, world: &mut SceneWorld) -> Option<Scene> {
        let l = self.live.iter_mut().find(|l| l.placed.id == id)?;
        l.held = held;
        let tf = l.placed.transform();
        if held {
            world.remove_layer(id);
        } else {
            world.add_layer_filtered(id, &l.local_scene, Some(tf), l.skip_solid());
        }
        Some(transform_scene(&l.drawn_scene, tf))
    }

    /// Updates a live element's promotion state (`promoted: Option<usize>`), refreshing its
    /// `SceneWorld` layer so promoted elements hide their solid meshes (now owned by the SDF layer)
    /// while keeping non-solid decorative parts and lights alive. Returns the world-transformed
    /// `Scene` so the renderer can refresh that layer.
    pub fn set_promoted(&mut self, id: u32, promoted: Option<usize>, world: &mut SceneWorld) -> Option<Scene> {
        let l = self.live.iter_mut().find(|l| l.placed.id == id)?;
        l.placed.promoted = promoted;
        if promoted.is_none() {
            if let Some(whole) = l.whole.take() {
                l.local_scene = *whole;
            }
            // set_carving compares against the previous edits to restore mass, offers
            // and climb holds when undo removes the first local stroke.
            l.solid_proxy = false;
            if l.carving.take().is_some() {
                let meanwhile = l.local_scene.clone();
                Self::draw(&mut self.carver, &mut self.worker, &mut self.generations, l, meanwhile, self.view);
            }
        }
        let tf = l.placed.transform();
        if !l.held {
            world.readd_layer(id, &l.local_scene, tf, l.skip_solid());
        }
        Some(transform_scene(&l.drawn_scene, tf))
    }

    /// Removes a placed element by `id`, dropping its Wasmtime store and removing its `SceneWorld` layer.
    pub fn remove(&mut self, id: u32, world: &mut SceneWorld) -> Option<PlacedElement> {
        let placed = self.get(id)?.clone();
        self.take_live(id);
        world.remove_layer(id);
        world.set_holds(id, &[]);
        world.set_hulls(id, &Scene::default(), &crate::Parts::default());
        if let Some(w) = &mut self.worker {
            w.forget(id);
        }
        Some(placed)
    }

    /// Removes all placed elements and clears their layers from `world`.
    pub fn clear(&mut self, world: &mut SceneWorld) {
        self.meanwhile.clear();
        for l in self.live.drain(..) {
            world.remove_layer(l.placed.id);
            world.set_holds(l.placed.id, &[]);
            world.set_hulls(l.placed.id, &Scene::default(), &crate::Parts::default());
            if let Some(w) = &mut self.worker {
                w.forget(l.placed.id);
            }
        }
    }

    /// Runs `tick` on every placed element in its own local coordinate frame, told of the players
    /// nearest it, applying transformed commands strictly within each element's own `SceneWorld`
    /// layer.
    ///
    /// Once the elements `owner` says are one player's have spent `FUEL_PER_PLAYER_TICK` between
    /// them, the rest of that player's wait: their ids are left in `waiting`, and they are the first
    /// to run the next tick, so each has its turn, only less often. (What is no one's is the
    /// world's own, and always runs.)
    pub fn tick_all<'a>(
        &mut self,
        dt: f32,
        time: f32,
        players: &[crate::Seen],
        world: &mut SceneWorld,
        owner: &dyn Fn(u32) -> Option<&'a str>,
        waiting: &mut Vec<u32>,
    ) -> Vec<Applied> {
        let mut results = Vec::new();
        let waited = std::mem::take(waiting);
        let mut spent: BTreeMap<&str, u64> = BTreeMap::new();
        let first: Vec<usize> = waited.iter().filter_map(|id| self.live.binary_search_by_key(id, |l| l.placed.id).ok()).collect();
        let ahead: BTreeSet<usize> = first.iter().copied().collect();
        let rest = (0..self.live.len()).filter(|i| !ahead.contains(i));
        for i in first.iter().copied().chain(rest) {
            let l = &mut self.live[i];
            let Some(wasm) = &mut l.wasm else { continue };
            if l.held || !wasm.ticks() {
                continue;
            }
            let whose = owner(l.placed.id);
            if whose.is_some_and(|p| spent.get(p).is_some_and(|s| *s >= FUEL_PER_PLAYER_TICK)) {
                waiting.push(l.placed.id);
                continue;
            }
            let tf = l.placed.transform();
            let near = crate::nearest(players, l.placed.pos, false, l.placed.id, |p, target| tf.world_to_local_player(p, target));
            match wasm.tick(dt, time, &near) {
                Ok(cmds) if !cmds.is_empty() => {
                    results.push(world.apply_for(l.placed.id, &cmds, Some(tf)));
                }
                Ok(_) => {}
                Err(e) => eprintln!("element {} ({}) tick error: {e}", l.placed.id, l.placed.module),
            }
            if let Some(p) = whose {
                *spent.entry(p).or_default() += wasm.spent() + FUEL_TO_ASK;
            }
        }
        results
    }

    /// Routes `who`'s interaction (one of `players`; `F` / right-click):
    /// - If their crosshair targets a placed element, calls `interact` on that element.
    /// - If it targets none, or the one it targets does nothing with it (a door fitted in an oak:
    ///   the crosshair on the oak's bark beside it), calls `interact` on placed elements within
    ///   reasonable proximity of them, in order.
    pub fn interact(&mut self, time: f32, players: &[crate::Seen], who: usize, world: &mut SceneWorld) -> Vec<Applied> {
        let mut results = Vec::new();
        let Some(seen) = players.get(who).copied() else { return results };
        let (player, hit_owner) = (seen.state, seen.hit.0);
        let mut ask = |l: &mut LiveElement, results: &mut Vec<Applied>| {
            let tf = l.placed.transform();
            let near = crate::nearest_with(players, l.placed.pos, false, l.placed.id, Some(who), |p, target| tf.world_to_local_player(p, target));
            let me = tf.world_to_local_player(&player, seen.target_in(l.placed.id));
            let Some(wasm) = &mut l.wasm else { return false };
            match wasm.interact(time, &me, &near) {
                Ok(cmds) if !cmds.is_empty() => {
                    results.push(world.apply_for(l.placed.id, &cmds, Some(tf)));
                    true
                }
                Ok(_) => false,
                Err(e) => {
                    eprintln!("element {} ({}) interact error: {e}", l.placed.id, l.placed.module);
                    false
                }
            }
        };
        if hit_owner != 0
            && let Some(l) = self.live.iter_mut().find(|l| l.placed.id == hit_owner && !l.held)
            && ask(l, &mut results)
        {
            return results;
        }
        for l in &mut self.live {
            if l.held || l.placed.id == hit_owner {
                continue;
            }
            let d2: f32 = (0..3).map(|a| (player.feet[a] - l.placed.pos[a]).powi(2)).sum();
            let reach = max_f32(player.size * 6.0, l.placed.scale * 6.0);
            if d2 > reach * reach {
                continue;
            }
            ask(l, &mut results);
        }
        results
    }
}

/// Transforms a local `Scene`'s instances and lights into world coordinates (meshes stay local).
pub fn transform_scene(scene: &Scene, tf: PlacementTransform) -> Scene {
    Scene {
        meshes: scene.meshes.clone(),
        instances: scene.instances.iter().map(|&inst| tf.transform_instance(inst)).collect(),
        lights: scene.lights.iter().map(|&l| tf.transform_light(l)).collect(),
    }
}

// Deterministic math & quaternion helpers (matching `plateau-sdk` and `edit.rs`).

const SIZES_PERSON: f32 = 1.7;

/// Deterministic unit quaternion for rotation by `yaw` radians around +Y.
#[inline]
pub fn yaw_quat(yaw: f32) -> [f32; 4] {
    let half = yaw * 0.5;
    [0.0, sin_f32(half), 0.0, cos_f32(half)]
}

/// Deterministic unit quaternion from YXZ Euler angles (`yaw` about +Y, `pitch` about +X, `roll` about +Z).
#[inline]
pub fn euler_quat(yaw: f32, pitch: f32, roll: f32) -> [f32; 4] {
    let qy = yaw_quat(yaw);
    let qx = [sin_f32(pitch * 0.5), 0.0, 0.0, cos_f32(pitch * 0.5)];
    let qz = [0.0, 0.0, sin_f32(roll * 0.5), cos_f32(roll * 0.5)];
    quat_mul(qy, quat_mul(qx, qz))
}

#[inline]
pub fn quat_normalize(q: [f32; 4]) -> [f32; 4] {
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 1e-8 { [q[0] / len, q[1] / len, q[2] / len, q[3] / len] } else { [0.0, 0.0, 0.0, 1.0] }
}

#[inline]
pub fn quat_is_yaw_only(q: [f32; 4]) -> bool {
    abs_f32(q[0]) < 1e-5 && abs_f32(q[2]) < 1e-5
}

#[inline]
pub fn quat_conj(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}

#[inline]
pub fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

#[inline]
pub fn quat_rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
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

/// An element's water in the world's metres: none near stays none.
fn water_of(a: Answer, scale: f32) -> f32 {
    if a.water < 0.5 * crate::DRY { a.water * scale } else { crate::DRY }
}

use crate::math::{aabb_to_aabb_distance, abs_f32, max_f32, min_f32, point_to_aabb_distance, smooth_union};

/// The engine's deterministic sine (`math::sin`), under the name `site` and `cut` know it by.
#[inline]
pub(crate) fn sin_f32(x: f32) -> f32 {
    crate::math::sin(x)
}

#[inline]
pub(crate) fn cos_f32(x: f32) -> f32 {
    crate::math::cos(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{Edit, EditLog, Shape};
    use crate::water::WaterLog;
    use crate::{Limits, Material};

    struct EmptyRegion;
    impl Region for EmptyRegion {
        fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> Result<()> {
            out.clear();
            out.resize(points.len(), Answer::new(1e9, Material::Soil));
            Ok(())
        }
        fn empty(&self) -> bool {
            true
        }
        fn describe(&mut self) -> Result<Description> {
            unreachable!()
        }
    }

    struct FlatGround;
    impl Region for FlatGround {
        fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> Result<()> {
            out.clear();
            out.extend(points.iter().map(|p| Answer::new(p[1], Material::Grass)));
            Ok(())
        }
        fn describe(&mut self) -> Result<Description> {
            unreachable!()
        }
    }

    fn repo_root() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
    }

    fn load_sdf_entry(id: u32, rel: &str, seed: u64, params: Vec<f32>, after_edits: usize) -> SdfElementEntry {
        let mut catalog = ElementCatalog::new(repo_root(), Limits::default());
        let elem = catalog.get_or_load(rel).unwrap();
        let bounds = elem.sdf_bounds.expect("SDF element");
        let placed = PlacedElement {
            id,
            module: rel.into(),
            pos: [0.0, 0.0, 0.0],
            yaw: 0.0,
            rot: None,
            scale: 1.0,
            seed,
            params,
            after_edits,
            clips: Vec::new(),
            clip_limits: Vec::new(),
            promoted: None,
            local_edits: Vec::new(),
            part_edits: Vec::new(),
            stamp_size: 1.7,
            author: None,
            locked: false,
        };
        SdfElementEntry::new(placed, elem.compiled.clone(), bounds)
    }

    #[test]
    fn element_instances_reuse_invalidate_on_module_or_seed_and_evict() {
        let lake = load_sdf_entry(1, "elements/modules/lake.wasm", 7, Vec::new(), 0);
        let hill = load_sdf_entry(1, "elements/modules/hill.wasm", 7, Vec::new(), 0);
        let lake_other_seed = load_sdf_entry(1, "elements/modules/lake.wasm", 99, Vec::new(), 0);
        let pts = [[0.0, 0.0, 0.0], [0.5, -0.5, 0.5]];

        let log_lake = Arc::new(ComposedLog::new_with_water(Arc::new(EditLog::new()), vec![lake.clone()], Arc::new(WaterLog::new()), 0));
        let mut c = Composed::new(EmptyRegion, log_lake.clone());
        let mut out_lake = Vec::new();
        c.sample(&pts, 1.7, &mut out_lake).unwrap();
        let mut instances = c.into_instances();
        assert_eq!(instances.0.len(), 1);

        // Same id reused for a *different* module (e.g. after rollback): `Arc::ptr_eq` must catch it.
        let log_hill = Arc::new(ComposedLog::new_with_water(Arc::new(EditLog::new()), vec![hill.clone()], Arc::new(WaterLog::new()), 0));
        let mut c2 = Composed::with_instances(EmptyRegion, log_hill.clone(), instances);
        let mut out_hill = Vec::new();
        c2.sample(&pts, 1.7, &mut out_hill).unwrap();
        let mut fresh_hill = Vec::new();
        Composed::new(EmptyRegion, log_hill).sample(&pts, 1.7, &mut fresh_hill).unwrap();
        assert_eq!(out_hill, fresh_hill, "reused id with different module must not return stale module answers");
        instances = c2.into_instances();

        // Same id with different seed invalidates cached instance.
        let log_seed = Arc::new(ComposedLog::new_with_water(Arc::new(EditLog::new()), vec![lake_other_seed], Arc::new(WaterLog::new()), 0));
        let mut c3 = Composed::with_instances(EmptyRegion, log_seed.clone(), instances);
        let mut out_seed = Vec::new();
        c3.sample(&pts, 1.7, &mut out_seed).unwrap();
        let mut fresh_seed = Vec::new();
        Composed::new(EmptyRegion, log_seed).sample(&pts, 1.7, &mut fresh_seed).unwrap();
        assert_eq!(out_seed, fresh_seed);
        instances = c3.into_instances();

        // `keep_to` evicts ids no longer in the log.
        let empty_log = ComposedLog::new_with_water(Arc::new(EditLog::new()), Vec::new(), Arc::new(WaterLog::new()), 0);
        instances.keep_to(&empty_log);
        assert!(instances.0.is_empty());
    }

    #[test]
    fn empty_region_skips_opens_identically_and_prior_edit_disables_bare() {
        // A lake opens a basin (`opens() == true`). Over an empty region (`EmptyRegion`) with no
        // prior edits, skipping `opens` matches evaluating over a non-empty-flagged `1e9` region.
        struct OpaqueEmpty;
        impl Region for OpaqueEmpty {
            fn sample(&mut self, points: &[[f32; 3]], _size: f32, out: &mut Vec<Answer>) -> Result<()> {
                out.clear();
                out.resize(points.len(), Answer::new(1e9, Material::Soil));
                Ok(())
            }
            fn describe(&mut self) -> Result<Description> {
                unreachable!()
            }
        }
        let lake = load_sdf_entry(1, "elements/modules/lake.wasm", 7, Vec::new(), 0);
        let pts = [[0.0, 0.2, 0.0], [0.0, -0.5, 0.0], [2.0, -0.2, 0.0], [10.0, 0.0, 0.0]];
        let log = Arc::new(ComposedLog::new_with_water(Arc::new(EditLog::new()), vec![lake], Arc::new(WaterLog::new()), 0));
        let (mut bare_out, mut full_out) = (Vec::new(), Vec::new());
        Composed::new(EmptyRegion, log.clone()).sample(&pts, 1.7, &mut bare_out).unwrap();
        Composed::new(OpaqueEmpty, log).sample(&pts, 1.7, &mut full_out).unwrap();
        assert_eq!(bare_out, full_out);

        // When an edit precedes the lake (`after_edits = 1`), `bare` becomes false so the lake
        // still carves its basin into the added ground.
        let mound = Edit::add(Shape::Box { half: [6.0, 2.0, 6.0], round: 0.0 }, [0.0, -2.0, 0.0], 0.0, Material::Soil, 1.7);
        let lake_after = load_sdf_entry(1, "elements/modules/lake.wasm", 7, Vec::new(), 1);
        let edits = Arc::new(EditLog::from_edits(vec![mound]).unwrap());
        let log_after = Arc::new(ComposedLog::new_with_water(edits, vec![lake_after], Arc::new(WaterLog::new()), 0));
        let (mut carved_empty, mut carved_opaque) = (Vec::new(), Vec::new());
        Composed::new(EmptyRegion, log_after.clone()).sample(&pts, 1.7, &mut carved_empty).unwrap();
        Composed::new(OpaqueEmpty, log_after).sample(&pts, 1.7, &mut carved_opaque).unwrap();
        assert_eq!(carved_empty, carved_opaque);
        // The centre of the basin at y = -0.5 is now water (carved out of the solid mound), not soil.
        assert_eq!(carved_empty[1].material, Material::Water, "lake opened basin in preceding edit: {:?}", carved_empty[1]);

        // And over FlatGround (`empty() == false`), the basin is carved as usual.
        let mut over_ground = Vec::new();
        let lake0 = load_sdf_entry(1, "elements/modules/lake.wasm", 7, Vec::new(), 0);
        let log_g = Arc::new(ComposedLog::new_with_water(Arc::new(EditLog::new()), vec![lake0], Arc::new(WaterLog::new()), 0));
        Composed::new(FlatGround, log_g).sample(&pts, 1.7, &mut over_ground).unwrap();
        assert_eq!(over_ground[1].material, Material::Water);
    }
}
