//! Plateau's engine (POC_PLAN.md). An area as the engine sees it: a `Region`, answering what is
//! where for a viewer of a size and what it is, from its module (`Wasm`, checked on load by
//! `check`, run in wasmtime with the limits the engine keeps) or, in tests, from its source played
//! natively. The interface is the WIT world `plateau:region` (`sdk/wit/region.wit`), one version
//! of it (`check::HOST`; a module built for another is refused and built again from its source);
//! the engine writes and reads its canonical ABI itself (`wasm`).
//!
//! What the engine makes of an area, without a window: the surface in chunks at the detail each
//! size needs (`chunk`, `rings`), a player's body walking it at their size (`body`), where each
//! size can go (`reach`), pictures (`picture`), sketched maps (`sketch`), and the laws an area
//! must keep (`laws`). What players make of it: sculpting (`edit`), placed elements (`compose`,
//! `scene`, `cut`, `physics`), water (`water`), and measured sites (`site`) for elements made to fit
//! them (`fit`). The window is `play/`.

#![cfg_attr(not(test), deny(clippy::disallowed_methods))]

pub mod asked;
pub mod atlas;
pub mod blueprint;
pub mod body;
pub mod carved;
pub mod character;
pub mod check;
pub mod chunk;
pub mod compose;
pub mod cut;
pub mod edit;
pub mod fastened;
pub mod fit;
pub mod gallery;
pub mod ghost;
pub mod hanging;
pub mod hull;
pub mod gait;
pub mod gear;
pub mod pose;
pub mod look;
pub mod lost;
pub mod graph;
pub mod landscape;
pub mod laws;
pub mod limb;
pub mod live;
pub mod math;
pub mod mesh_sdf;
pub mod modules;
pub mod pace;
pub mod physics;
pub mod picture;
pub mod reach;
pub mod revision;
pub mod rings;
pub mod rules;
pub mod scatter;
pub mod scene;
pub mod session;
pub mod site;
pub mod spent;
pub mod sketch;
pub mod support;
pub mod trial;
pub mod vehicle;
pub mod wasm;
pub mod water;
pub mod world;

pub use atlas::{Atlas, AtlasTile, BorderProfile, BorderSample, CompiledAtlas, SEAM_HALF, Side, TileSpec};
pub use character::{
    Ability, AbilityVerb, Ball, BodyShape, BodySpec, Capabilities, CapabilityCaps, CharacterCatalog, CharacterSpec, CompiledCharacter,
    check_character,
};
pub use compose::{CompiledElement, Composed, ComposedLog, ElementCatalog, ElementRuntime, PlacedElement, PlacementTransform, SdfElementEntry, SdfSource};
pub use cut::{CarryDecision, ClipPlane, ObjectPhysics, check_carry, check_carry_with_load, check_carry_with_strength};
pub use edit::{Edit, EditLog, Edited, Op, SavedBody, SavedCharacter, SavedTile, Shape, WorldSave};
pub use gear::{Deed, Gear};
pub use fit::{CavityFit, RimFit, SiteRegion, cavity_fit, fit_check, fit_transform, ground_fit};
pub use mesh_sdf::MeshSdf;
pub use modules::{ModuleCheck, ModuleRead, SavedModule};
pub use physics::{
    BrushCheck, BuoyancyState, Inventory, MaterialProps, Tool, WATER_DENSITY, WorldMode, check_carve_brush, compute_buoyancy,
    effective_displacement_m3, estimate_add_mass_kg, material_props, player_mass_kg, step_floating_move, verify_edit_tool,
};
pub use rules::{Action, AreaPolicy, CutCarryPolicy, Denial, Plot, Role, RolePolicy, RuleBook, Strengths};
pub use site::{Cavity, SiteContext, SiteProbe};
pub use wasm::{Compiled, Limits, Wasm};
pub use water::{WaterBasin, WaterBody, WaterLog};
pub use world::{OpenWorld, Solids};
pub use wasmtime::{Error, Result};
use crate::math::Exact;

/// A relation of a declared kind as an element it joins sees it (`host.relations`,
/// WORLD_PLAN.md phase O): its kind's full name, whether the element is its
/// `from`, the other end as a save writes it (`terrain`, `7`, `@name`, `obj:0:100`), its numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Related {
    pub kind: String,
    pub outgoing: bool,
    pub other: String,
    pub values: Vec<f32>,
}

/// An area, to the engine: an answer for each point, at a size, what it says it is, any procedural
/// meshes/instances/lights it emits, and optional sandboxed runtime behavior (`tick`, `interact`).
pub trait Region {
    /// Fills `out` with an answer for each of `points`, in order, for a viewer `size` metres tall.
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()>;
    /// What the area says it is.
    fn describe(&mut self) -> Result<Description>;
    /// Raw procedural meshes, static/dynamic instances, and initial lights emitted once on load.
    fn scene(&mut self) -> Result<Scene> {
        Ok(Scene::default())
    }
    /// Its scripts run for `dt` on the world's clock (`time`, seconds), told of the `players`
    /// nearest it, nearest first (at most `MOST_NEAR`), in its own frame: clamped commands.
    fn tick(&mut self, _dt: f32, _time: f32, _players: &[PlayerState]) -> Result<Vec<Command>> {
        Ok(Vec::new())
    }
    /// `who` used it (`F` / right-click), `players` as `tick` is told them.
    fn interact(&mut self, _time: f32, _who: &PlayerState, _players: &[PlayerState]) -> Result<Vec<Command>> {
        Ok(Vec::new())
    }
    /// Local SDF bounding box & smooth blend width when this module is a standalone carvable
    /// landform element (`None` for full areas and pure procedural `Scene` elements).
    fn element_bounds(&mut self) -> Result<Option<ElementBounds>> {
        Ok(None)
    }
    /// What it scatters over its surface (`Scatter`): asked once.
    fn scatter(&mut self) -> Result<Vec<Scatter>> {
        Ok(Vec::new())
    }
    /// What it offers a character (`Affordances`): asked once.
    fn affordances(&mut self) -> Result<Affordances> {
        Ok(Affordances::default())
    }
    /// The holds offered to climb by (`Hold`, ISLAND_PLAN.md I2) that may come within reach of a
    /// body in the box from `lo` to `hi`, in the world: what a body asks as it moves.
    fn holds(&mut self, _lo: [f32; 3], _hi: [f32; 3]) -> Result<Vec<Hold>> {
        Ok(Vec::new())
    }
    /// One of its controls worked by `worker` (their `velocity` and `spin` what it does) at the
    /// world's `time`: what it does about it.
    fn control(&mut self, _inputs: &Inputs, _time: f32, _worker: &PlayerState) -> Result<Vec<Command>> {
        Ok(Vec::new())
    }
    /// What it is made of that moves it (`Parts`): asked once.
    fn parts(&mut self) -> Result<Parts> {
        Ok(Parts::default())
    }
    /// What it is to work with, wear, fit and drive (`Gear`, ISLAND_PLAN.md I5): asked once.
    fn gear(&mut self) -> Result<Gear> {
        Ok(Gear::default())
    }
    /// What an element takes away from what it is placed on (WORLD_PLAN.md
    /// phase S): fills `out` with how far each of `points` is from the space it opens (negative
    /// inside) and says so, or says it opens nothing (`false`, `out` as it was).
    fn opens(&mut self, _points: &[[f32; 3]], _size: f32, _out: &mut Vec<f32>) -> Result<bool> {
        Ok(false)
    }
    /// Whether anything a player built or carved comes within the box from `lo` to `hi`: a stroke on
    /// the ground, not an area's own shape nor an element's (`lost`).
    fn built(&self, _lo: [f32; 3], _hi: [f32; 3]) -> bool {
        false
    }
    /// Whether it says nothing anywhere: every answer a billion metres off and dry. What an element
    /// opens in it opens nothing (`Composed` does not ask).
    fn empty(&self) -> bool {
        false
    }
    /// What a ray from `origin` along `dir` first meets, nearer than `far`, that is seen here and is
    /// not solid, so that `sample` says nothing of it (a tree's leaves): how far off, which way it
    /// faces and what it is of (`SceneWorld::raycast_unsolid`). A picture asks.
    fn unsolid(&self, _origin: [f32; 3], _dir: [f32; 3], _far: f32) -> Option<(f32, [f32; 3], Material)> {
        None
    }
}

impl<R: Region + ?Sized> Region for &mut R {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        (**self).sample(points, size, out)
    }

    fn empty(&self) -> bool {
        (**self).empty()
    }

    fn built(&self, lo: [f32; 3], hi: [f32; 3]) -> bool {
        (**self).built(lo, hi)
    }

    fn describe(&mut self) -> Result<Description> {
        (**self).describe()
    }

    fn scene(&mut self) -> Result<Scene> {
        (**self).scene()
    }

    fn tick(&mut self, dt: f32, time: f32, players: &[PlayerState]) -> Result<Vec<Command>> {
        (**self).tick(dt, time, players)
    }

    fn interact(&mut self, time: f32, who: &PlayerState, players: &[PlayerState]) -> Result<Vec<Command>> {
        (**self).interact(time, who, players)
    }

    fn element_bounds(&mut self) -> Result<Option<ElementBounds>> {
        (**self).element_bounds()
    }

    fn scatter(&mut self) -> Result<Vec<Scatter>> {
        (**self).scatter()
    }

    fn holds(&mut self, lo: [f32; 3], hi: [f32; 3]) -> Result<Vec<Hold>> {
        (**self).holds(lo, hi)
    }
    fn affordances(&mut self) -> Result<Affordances> {
        (**self).affordances()
    }

    fn control(&mut self, inputs: &Inputs, time: f32, worker: &PlayerState) -> Result<Vec<Command>> {
        (**self).control(inputs, time, worker)
    }

    fn parts(&mut self) -> Result<Parts> {
        (**self).parts()
    }

    fn gear(&mut self) -> Result<Gear> {
        (**self).gear()
    }

    fn opens(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<f32>) -> Result<bool> {
        (**self).opens(points, size, out)
    }

    fn unsolid(&self, origin: [f32; 3], dir: [f32; 3], far: f32) -> Option<(f32, [f32; 3], Material)> {
        (**self).unsolid(origin, dir, far)
    }
}

impl<R: Region + ?Sized> Region for Box<R> {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        (**self).sample(points, size, out)
    }

    fn built(&self, lo: [f32; 3], hi: [f32; 3]) -> bool {
        (**self).built(lo, hi)
    }

    fn describe(&mut self) -> Result<Description> {
        (**self).describe()
    }

    fn scene(&mut self) -> Result<Scene> {
        (**self).scene()
    }

    fn tick(&mut self, dt: f32, time: f32, players: &[PlayerState]) -> Result<Vec<Command>> {
        (**self).tick(dt, time, players)
    }

    fn interact(&mut self, time: f32, who: &PlayerState, players: &[PlayerState]) -> Result<Vec<Command>> {
        (**self).interact(time, who, players)
    }

    fn element_bounds(&mut self) -> Result<Option<ElementBounds>> {
        (**self).element_bounds()
    }

    fn scatter(&mut self) -> Result<Vec<Scatter>> {
        (**self).scatter()
    }

    fn holds(&mut self, lo: [f32; 3], hi: [f32; 3]) -> Result<Vec<Hold>> {
        (**self).holds(lo, hi)
    }
    fn affordances(&mut self) -> Result<Affordances> {
        (**self).affordances()
    }

    fn control(&mut self, inputs: &Inputs, time: f32, worker: &PlayerState) -> Result<Vec<Command>> {
        (**self).control(inputs, time, worker)
    }

    fn parts(&mut self) -> Result<Parts> {
        (**self).parts()
    }

    fn gear(&mut self) -> Result<Gear> {
        (**self).gear()
    }

    fn opens(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<f32>) -> Result<bool> {
        (**self).opens(points, size, out)
    }

    fn unsolid(&self, origin: [f32; 3], dir: [f32; 3], far: f32) -> Option<(f32, [f32; 3], Material)> {
        (**self).unsolid(origin, dir, far)
    }
}

/// How wide an area is, along x and along z, in metres (the world's `region.wit`).
pub const WIDTH: f32 = 64.0;

/// The two sizes, by name, and their heights in metres (CONCEPT.md, "Two sizes").
pub const SIZES: [(Size, f32); 2] = [(Size::Tiny, 0.017), (Size::Person, 1.7)];

/// Where a player comes into an area, across the ground (x, z): the middle of its south edge, a
/// little way in, facing north. Areas say nothing of it yet; borders will (step 9).
pub const START: [f64; 2] = [32.0, 60.0];

/// The smallest and largest a viewer may be, so an area is asked only at sizes it was made for:
/// the tiny's height halved, a person's doubled.
pub const SMALLEST: f32 = 0.0085;
pub const LARGEST: f32 = 3.4;
/// The largest viewer an area is asked for (`0.12.0`): not a player but the coarsest ring of
/// chunks far off, twenty of its voxels of 8 m tall (`chunk::level_size(rings::COARSEST)`).
pub const FARTHEST: f32 = 160.0;

/// The engine's materials, in the world's order: a material's number is its place here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum Material {
    Soil,
    Grass,
    Sand,
    Mud,
    Stone,
    Wood,
    Leaf,
    Moss,
    Water,
    /// Cloud (phase N): a volume that is not solid, as water is not; about
    /// as light as air and slowing what moves through it more.
    Cloud,
    /// Mist (phase N): as cloud, thinner: slowing what moves less.
    Mist,
}

impl Material {
    pub const ALL: [Material; 11] = [
        Material::Soil,
        Material::Grass,
        Material::Sand,
        Material::Mud,
        Material::Stone,
        Material::Wood,
        Material::Leaf,
        Material::Moss,
        Material::Water,
        Material::Cloud,
        Material::Mist,
    ];

    pub fn from_number(n: u8) -> Option<Material> {
        Material::ALL.get(n as usize).copied()
    }

    pub fn name(self) -> &'static str {
        ["soil", "grass", "sand", "mud", "stone", "wood", "leaf", "moss", "water", "cloud", "mist"][self as usize]
    }

    /// Whether it is solid: everything but water, cloud and mist, which what moves passes through.
    pub fn is_solid(self) -> bool {
        !matches!(self, Material::Water | Material::Cloud | Material::Mist)
    }

    /// Whether it gives way to a solid moving through it, rather than stopping it: water, cloud and
    /// mist, and leaves (a lily pad the raft glides over, a hedge's outer leaves), which bend aside.
    /// A body still stands on leaves, as the tiny stands on a lily pad, and what falls rests on them.
    pub fn gives_way(self) -> bool {
        matches!(self, Material::Water | Material::Leaf | Material::Cloud | Material::Mist)
    }
}

/// What is at a point: how far to the nearest surface (negative inside) and its material, and how
/// far the water's own shape is (`0.12.0`): inside a brook, or in its bed, how far its top is.
/// `distance` is what things meet; what is drawn is the nearer of the two (`drawn`), so a brook's
/// top is drawn at its level however coarse the voxels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Answer {
    pub distance: f32,
    pub material: Material,
    pub water: f32,
}

/// How far water is where none is near (`Answer::water`), as `plateau_sdk::DRY`.
pub const DRY: f32 = 1.0e9;

impl Answer {
    /// What is at a point, with no water near.
    pub const fn new(distance: f32, material: Material) -> Answer {
        Answer { distance, material, water: DRY }
    }

    /// How far the surface drawn is: the nearer of what is met and the water's top.
    pub fn drawn(&self) -> f32 {
        if self.water < self.distance { self.water } else { self.distance }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub enum Size {
    Tiny,
    Person,
}

impl Size {
    pub const ALL: [Size; 2] = [Size::Tiny, Size::Person];

    pub fn height(self) -> f32 {
        SIZES[self as usize].1
    }

    pub fn name(self) -> &'static str {
        ["tiny", "person"][self as usize]
    }
}

/// A place an area means for one size.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub size: Size,
    pub at: [f32; 3],
}

/// One edge of an area: the ground's height every metre along it, and any water's level.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub ground: Vec<f32>,
    pub water: Option<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Borders {
    pub north: Edge,
    pub east: Edge,
    pub south: Edge,
    pub west: Edge,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Description {
    pub name: String,
    pub places: Vec<Place>,
    pub borders: Borders,
}

/// One vertex of a raw procedural mesh emitted by an area.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub material: Material,
    pub tint: [u8; 3],
}

/// A raw procedural triangle mesh emitted by an area.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// Where each part of it is fastened (`fastened`), in order; empty for what is an element's body.
    pub fastened: Vec<Fastening>,
}

/// How a part of a mesh sits where it is fastened (`region.wit`'s `fixing`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Fixing {
    /// It goes with what it is fastened to, just as it is.
    Stiff,
    /// It hangs from there, down in the world however its element lies (`hang`).
    Hanging,
    /// The element's script moves it about there.
    Moving,
}

/// Where a part of a mesh is fastened, and how (`region.wit`'s `fastening`): the part is the mesh's
/// indices from `first` to the next part's.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Fastening {
    pub first: u32,
    /// A point inside the solid it is fastened to, in the mesh's own frame.
    pub at: [f32; 3],
    /// The moving solid instance it is fastened to, or 0 for the element's body.
    pub to: u32,
    pub how: Fixing,
}

/// One placed instance of a mesh (`id == 0` static, `id > 0` dynamic/controllable).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Instance {
    pub id: u32,
    pub mesh: u32,
    pub pos: [f32; 3],
    /// Unit quaternion `[x, y, z, w]`.
    pub rot: [f32; 4],
    pub scale: [f32; 3],
    pub solid: bool,
}

/// A point light placed in the area (`intensity <= 0.0` disables/removes it).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Light {
    pub id: u32,
    pub pos: [f32; 3],
    pub color: [f32; 3],
    pub intensity: f32,
    pub radius: f32,
}

/// The initial procedural scene emitted once on load.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub meshes: Vec<MeshData>,
    pub instances: Vec<Instance>,
    pub lights: Vec<Light>,
}

/// One kind of thing an area scatters over its surface (`WORLD_PLAN.md`, phase Q; `region.wit`'s
/// `scatter`): a mesh in its own frame (its foot at the origin, up +y), how many to a square metre,
/// on which materials (`on`, one bit each) and how level a ground, for which heights of viewer,
/// tipped and varied how much, swaying how far. Placed by the engine (`scatter::place`), seen only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scatter {
    pub mesh: MeshData,
    pub density: f32,
    pub on: u32,
    pub upright: f32,
    pub seen: [f32; 2],
    pub lean: f32,
    pub vary: f32,
    pub sway: f32,
}

impl Scatter {
    /// The most kinds an area may scatter, and the most a kind's mesh may be.
    pub const MOST_KINDS: usize = 8;
    pub const MOST_VERTICES: usize = 2048;
    pub const MOST_INDICES: usize = 6144;
    /// The most a square metre (a blade every half centimetre).
    pub const MOST_DENSITY: f32 = 40_000.0;

    /// Whether it may be scattered as it says, and if not, why.
    pub fn check(&self) -> Result<()> {
        let m = &self.mesh;
        if m.vertices.len() > Scatter::MOST_VERTICES || m.indices.len() > Scatter::MOST_INDICES || !m.indices.len().is_multiple_of(3) {
            wasmtime::bail!("a scattered mesh has {} vertices and {} indices, more than the {} and {} it may", m.vertices.len(), m.indices.len(), Scatter::MOST_VERTICES, Scatter::MOST_INDICES);
        }
        if m.indices.iter().any(|&i| i as usize >= m.vertices.len()) || m.vertices.iter().any(|v| !v.pos.iter().chain(&v.normal).all(|c| c.is_finite() && c.abs() <= 64.0)) {
            wasmtime::bail!("a scattered mesh has an index or a coordinate out of range");
        }
        let finite = [self.density, self.upright, self.seen[0], self.seen[1], self.lean, self.vary, self.sway].iter().all(|c| c.is_finite());
        if !finite || !(self.density > 0.0 && self.density <= Scatter::MOST_DENSITY) {
            wasmtime::bail!("a scatter's density is {}, not more than 0 and at most {}", self.density, Scatter::MOST_DENSITY);
        }
        if self.on == 0 || self.on >> Material::ALL.len() != 0 {
            wasmtime::bail!("a scatter grows on materials {:#b}: at least one, and only the {} there are", self.on, Material::ALL.len());
        }
        if !(0.0..=1.0).contains(&self.upright) || !(self.seen[0] > 0.0 && self.seen[0] <= self.seen[1]) {
            wasmtime::bail!("a scatter's upright is {} (0 to 1) and it is seen from {} to {} (above 0, in order)", self.upright, self.seen[0], self.seen[1]);
        }
        if !(0.0..=1.2).contains(&self.lean) || !(0.0..=0.9).contains(&self.vary) || !(0.0..=0.5).contains(&self.sway) {
            wasmtime::bail!("a scatter's lean {} (0 to 1.2), vary {} (0 to 0.9) or sway {} (0 to 0.5) is out of range", self.lean, self.vary, self.sway);
        }
        Ok(())
    }

    /// Whether it grows on `m`.
    pub fn grows_on(&self, m: Material) -> bool {
        self.on >> m as u32 & 1 == 1
    }

    /// How tall its mesh is, at most.
    pub fn height(&self) -> f32 {
        self.mesh.vertices.iter().map(|v| v.pos[1]).fold(0.0, f32::most)
    }
}

/// What a script senses of one player (`plateau:region`'s `player-state`): where they stand and
/// look, how they move; to a control, how what they work moves and turns (`spin`, radians a second
/// about its own axes).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerState {
    pub feet: [f32; 3],
    pub eye: [f32; 3],
    pub look: [f32; 3],
    pub velocity: [f32; 3],
    pub size: f32,
    pub grounded: bool,
    pub holding_use: bool,
    pub target: u32,
    pub aim: [f32; 3],
    pub spin: [f32; 3],
}

/// The most players a script is told of (`Region::tick`): those nearest it.
pub const MOST_NEAR: usize = 8;

/// A player as the world tells its scripts of them (R2): their state in the world's frame, and
/// what they aim at (`(owner, id)` of an instance; `(0, 0)` for nothing).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    pub state: PlayerState,
    pub hit: (u32, u32),
}

impl Seen {
    /// The instance of `owner`'s they aim at, as `owner`'s script is told (`target`), or 0.
    pub fn target_in(&self, owner: u32) -> u32 {
        if self.hit.0 == owner { self.hit.1 } else { 0 }
    }
}

/// The players nearest `at`, nearest first, at most `MOST_NEAR` (across the ground only if
/// `flat`: a tile is near whoever is over it), each made the script's own by `local` (given what
/// they aim at of `owner`'s). Those as near keep the order they are given in.
pub fn nearest(players: &[Seen], at: [f32; 3], flat: bool, owner: u32, local: impl Fn(&PlayerState, u32) -> PlayerState) -> Vec<PlayerState> {
    nearest_with(players, at, flat, owner, None, local)
}

/// `nearest`, making sure `must` (if any, an index into `players`) is among those returned
/// (replacing the farthest if `MOST_NEAR` others are nearer, so `interact`'s `who` is always in its
/// `players` list as the contract promises).
pub fn nearest_with(
    players: &[Seen],
    at: [f32; 3],
    flat: bool,
    owner: u32,
    must: Option<usize>,
    local: impl Fn(&PlayerState, u32) -> PlayerState,
) -> Vec<PlayerState> {
    let far = |p: &Seen| {
        let d = [p.state.feet[0] - at[0], if flat { 0.0 } else { p.state.feet[1] - at[1] }, p.state.feet[2] - at[2]];
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
    };
    let mut order: Vec<usize> = (0..players.len()).collect();
    order.sort_by(|&a, &b| far(&players[a]).total_cmp(&far(&players[b])));
    order.truncate(MOST_NEAR);
    if let Some(m) = must
        && m < players.len()
        && !order.contains(&m)
        && !order.is_empty()
    {
        *order.last_mut().unwrap() = m;
    }
    order.into_iter().map(|k| local(&players[k].state, players[k].target_in(owner))).collect()
}

/// Local SDF bounding box and optional smooth blend width for a standalone composable element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElementBounds {
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub blend: f32,
}

/// Orthogonal physical & world verbs a WASM plugin may request (all validated & clamped by engine).
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    SetTransform(Instance),
    SetVisible(u32, bool),
    SetSolid(u32, bool),
    ApplyImpulse([f32; 3]),
    SetLight(Light),
    Say(String),
    /// The whole element asked to move in its own frame: forward (its -z, metres a second at scale
    /// 1) and turning (radians a second), clamped (`MOST_PROPEL`, `MOST_TURN_RATE`).
    Propel(f32, f32),
    /// Whoever sits in seat `0` told what befalls them: an impulse (m/s, the element's frame),
    /// clamped to `MAX_IMPULSE`.
    Jolt(u32, [f32; 3]),
    /// One of the element's parts worked (`PartInput`, clamped).
    Drive(PartInput),
    /// The element asks to be related by a kind its module declares (`Tie`).
    Relate(Tie),
    /// The element asks such a relation ended.
    Unrelate(Tie),
}

/// A relation an element asks for or ends itself (`Command::Relate`): one
/// of its own module's kinds, by its bare name; whether the element is its `from`; the other end,
/// as `Related::other` names one, or `@` (the player whose interact or tick it is); its numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tie {
    pub kind: String,
    pub outgoing: bool,
    pub other: String,
    pub values: Vec<f32>,
}

/// What kind of part an element is made of (phase N): each pushes only in
/// the medium it is in (`engine::vehicle`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum PartKind {
    Wheel,
    Hull,
    Paddle,
    Propeller,
    Wing,
    Rotor,
    Sail,
    Leg,
    Jet,
    Motor,
}

impl PartKind {
    pub const ALL: [PartKind; 10] =
        [PartKind::Wheel, PartKind::Hull, PartKind::Paddle, PartKind::Propeller, PartKind::Wing, PartKind::Rotor, PartKind::Sail, PartKind::Leg, PartKind::Jet, PartKind::Motor];

    pub fn from_number(n: u8) -> Option<PartKind> {
        PartKind::ALL.get(n as usize).copied()
    }

    pub fn name(self) -> &'static str {
        ["wheel", "hull", "paddle", "propeller", "wing", "rotor", "sail", "leg", "jet", "motor"][self as usize]
    }

    /// Whether it is driven (by a motor, or by whoever works the element): a hull, a wing or a sail
    /// is not, a motor drives.
    pub fn is_driven(self) -> bool {
        matches!(self, PartKind::Wheel | PartKind::Paddle | PartKind::Propeller | PartKind::Rotor | PartKind::Leg | PartKind::Jet)
    }

    /// Whether it stands on the ground: a wheel or a leg.
    pub fn touches_ground(self) -> bool {
        matches!(self, PartKind::Wheel | PartKind::Leg)
    }
}

/// One part of an element (phase N), in its own frame and metres at scale 1:
/// as `region.wit`'s `part` says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartSpec {
    pub kind: PartKind,
    pub at: [f32; 3],
    pub axis: [f32; 3],
    pub size: [f32; 3],
    pub mass: f32,
    pub power: f32,
    pub drives: u32,
    pub steers: f32,
    pub brakes: bool,
}

/// What moves an element (phase N): its parts, checked on load.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parts {
    pub parts: Vec<PartSpec>,
}

impl Parts {
    /// The most parts an element may have.
    pub const MOST: usize = 32;
    /// The most a part may weigh (kg), a motor give (watts), a size be (metres, or square metres).
    pub const HEAVIEST: f32 = 50_000.0;
    pub const MOST_POWER: f32 = 2_000_000.0;
    pub const LARGEST: f32 = 64.0;
    pub const MOST_AREA: f32 = 400.0;

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// Checked on load, as every output of a module is: at most `MOST`, every number finite and in
    /// range, every axis a direction, a motor's `drives` only parts it has (and none a motor), and
    /// only a motor with power.
    pub fn check(&self) -> Result<()> {
        if self.parts.len() > Self::MOST {
            wasmtime::bail!("an element has {} parts, at most {}", self.parts.len(), Self::MOST);
        }
        let within = |p: [f32; 3], most: f32| p.iter().all(|c| c.is_finite() && c.abs() <= most);
        for (k, p) in self.parts.iter().enumerate() {
            let what = format!("part {k} ({})", p.kind.name());
            if !within(p.at, 64.0) || !within(p.axis, 64.0) || !within(p.size, Self::MOST_AREA) || p.size.iter().any(|&c| c < 0.0) {
                wasmtime::bail!("{what} is out of range: at {:?}, axis {:?}, size {:?}", p.at, p.axis, p.size);
            }
            let len = (p.axis[0] * p.axis[0] + p.axis[1] * p.axis[1] + p.axis[2] * p.axis[2]).sqrt();
            if len.is_nan() || len <= 1e-3 {
                wasmtime::bail!("{what}'s axis {:?} is no direction", p.axis);
            }
            if !(p.mass.is_finite() && (0.0..=Self::HEAVIEST).contains(&p.mass)) || !(p.steers.is_finite() && (0.0..=1.6).contains(&p.steers)) {
                wasmtime::bail!("{what} weighs {} kg (0 to {}) and steers {} rad (0 to 1.6)", p.mass, Self::HEAVIEST, p.steers);
            }
            let size_ok = match p.kind {
                PartKind::Wheel | PartKind::Propeller | PartKind::Rotor | PartKind::Leg => p.size[0] > 1e-3 && p.size[0] <= Self::LARGEST,
                PartKind::Paddle | PartKind::Sail => p.size[0] > 1e-6 && p.size[0] <= Self::MOST_AREA,
                PartKind::Wing => p.size[0] > 1e-3 && p.size[2] > 1e-3 && p.size[0] <= Self::LARGEST && p.size[2] <= Self::LARGEST,
                PartKind::Hull => p.size.iter().all(|&c| c > 1e-3 && c <= Self::LARGEST),
                PartKind::Jet | PartKind::Motor => true,
            };
            if !size_ok {
                wasmtime::bail!("{what} has size {:?}, out of range for a {}", p.size, p.kind.name());
            }
            match p.kind {
                PartKind::Motor => {
                    if !(p.power.is_finite() && p.power > 0.0 && p.power <= Self::MOST_POWER) {
                        wasmtime::bail!("{what} gives {} W, more than 0 and at most {}", p.power, Self::MOST_POWER);
                    }
                    let mut bits = p.drives;
                    while bits != 0 {
                        let i = bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        match self.parts.get(i) {
                            Some(d) if d.kind.is_driven() => {}
                            Some(d) => wasmtime::bail!("{what} drives part {i}, a {}, which nothing drives", d.kind.name()),
                            None => wasmtime::bail!("{what} drives part {i}, which the element has not"),
                        }
                    }
                }
                _ if p.power != 0.0 || p.drives != 0 => wasmtime::bail!("{what} has power or drives parts: only a motor does"),
                _ => {}
            }
        }
        Ok(())
    }

    /// The motors that drive part `k`.
    pub fn motors_of(&self, k: usize) -> impl Iterator<Item = &PartSpec> + '_ {
        self.parts.iter().filter(move |m| m.kind == PartKind::Motor && k < 32 && m.drives >> k & 1 == 1)
    }
}

/// How hard a part is worked (`part-input`): `throttle` -1 to 1, `steer` -1
/// to 1, `brake` 0 to 1, clamped where it is read.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PartInput {
    pub part: u32,
    pub throttle: f32,
    pub steer: f32,
    pub brake: f32,
}

impl PartInput {
    /// Held to its ranges (what is not finite is nought).
    pub fn clamped(self) -> PartInput {
        let f = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { 0.0 };
        PartInput { part: self.part, throttle: f(self.throttle, -1.0, 1.0), steer: f(self.steer, -1.0, 1.0), brake: f(self.brake, 0.0, 1.0) }
    }
}

/// A place a character may sit on an element (phase M), in its own frame.
#[derive(Clone, Debug, PartialEq)]
pub struct SeatOffer {
    pub name: String,
    /// The seat's top.
    pub at: [f32; 3],
    /// Which way the one sitting faces: radians about +y from the element's forward (-z).
    pub facing: f32,
    /// The heights of the characters it fits (metres at scale 1), and the most one may weigh (kg).
    pub shortest: f32,
    pub tallest: f32,
    pub heaviest: f32,
}

/// Something a character works on an element (phase M): from one of its
/// seats, or standing within `reach` of `at`.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlOffer {
    pub name: String,
    pub seat: Option<u32>,
    pub at: [f32; 3],
    pub reach: f32,
    pub shortest: f32,
    pub tallest: f32,
    pub axes: Vec<String>,
    pub buttons: Vec<String>,
}

/// A hold a character climbs by (ISLAND_PLAN.md, I2), in its element's own frame: a straight run
/// from `low` to `high`, taken within `reach` of it by bodies `shortest` to `tallest` tall (metres
/// at scale 1), whatever their own grip (`body`, `Body::step`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClimbOffer {
    pub name: String,
    pub low: [f32; 3],
    pub high: [f32; 3],
    pub reach: f32,
    pub shortest: f32,
    pub tallest: f32,
}

/// A hold offered to climb by, in the world (`ClimbOffer` where its element is): its run, how near
/// a body's axis must come to it, and the heights of the bodies it is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hold {
    pub low: [f32; 3],
    pub high: [f32; 3],
    pub reach: f32,
    pub shortest: f32,
    pub tallest: f32,
}

/// What an element offers a character (phase M; climbs, ISLAND_PLAN.md I2).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Affordances {
    pub seats: Vec<SeatOffer>,
    pub controls: Vec<ControlOffer>,
    pub climbs: Vec<ClimbOffer>,
}

impl Affordances {
    /// The most seats and controls an element may offer, and axes and buttons a control may have.
    pub const MOST_SEATS: usize = 8;
    pub const MOST_CONTROLS: usize = 8;
    pub const MOST_CLIMBS: usize = 8;
    pub const MOST_AXES: usize = 4;
    pub const MOST_BUTTONS: usize = 8;
    /// The longest name a seat, control, axis or button may have (bytes).
    pub const LONGEST: usize = 64;

    pub fn is_empty(&self) -> bool {
        self.seats.is_empty() && self.controls.is_empty() && self.climbs.is_empty()
    }

    /// Whether it offers nothing but holds to climb by: what moves with its element as a solid
    /// does, carrying no one (no seat to be sat in, no control being worked).
    pub fn only_climbs(&self) -> bool {
        self.seats.is_empty() && self.controls.is_empty()
    }

    /// Checked on load, as every output of a module is: within the caps, every number finite and in
    /// range, every name given, every control's seat one it has, every climb rising.
    pub fn check(&self) -> Result<()> {
        let name = |what: &str, n: &str| -> Result<()> {
            if n.is_empty() || n.len() > Self::LONGEST {
                wasmtime::bail!("a {what}'s name must be 1 to {} bytes, not `{n}`", Self::LONGEST);
            }
            Ok(())
        };
        let within = |p: [f32; 3]| p.iter().all(|c| c.is_finite() && c.abs() <= 64.0);
        let heights = |lo: f32, hi: f32| lo.is_finite() && hi.is_finite() && (SMALLEST..=LARGEST).contains(&lo) && (SMALLEST..=LARGEST).contains(&hi) && lo <= hi;
        if self.seats.len() > Self::MOST_SEATS || self.controls.len() > Self::MOST_CONTROLS {
            wasmtime::bail!("an element offers {} seats and {} controls, at most {} and {}", self.seats.len(), self.controls.len(), Self::MOST_SEATS, Self::MOST_CONTROLS);
        }
        for s in &self.seats {
            name("seat", &s.name)?;
            if !within(s.at) || !s.facing.is_finite() || !heights(s.shortest, s.tallest) || !(s.heaviest.is_finite() && s.heaviest > 0.0 && s.heaviest <= 100_000.0) {
                wasmtime::bail!("seat `{}` is out of range: at {:?}, facing {}, fits {} to {} m and {} kg", s.name, s.at, s.facing, s.shortest, s.tallest, s.heaviest);
            }
        }
        for c in &self.controls {
            name("control", &c.name)?;
            if c.seat.is_some_and(|k| k as usize >= self.seats.len()) {
                wasmtime::bail!("control `{}` is worked from seat {:?}, which it does not offer", c.name, c.seat);
            }
            if !within(c.at) || !(c.reach.is_finite() && c.reach > 0.0 && c.reach <= 8.0) || !heights(c.shortest, c.tallest) {
                wasmtime::bail!("control `{}` is out of range: at {:?}, reach {}, worked by {} to {} m", c.name, c.at, c.reach, c.shortest, c.tallest);
            }
            if c.axes.len() > Self::MOST_AXES || c.buttons.len() > Self::MOST_BUTTONS {
                wasmtime::bail!("control `{}` has {} axes and {} buttons, at most {} and {}", c.name, c.axes.len(), c.buttons.len(), Self::MOST_AXES, Self::MOST_BUTTONS);
            }
            for n in c.axes.iter().chain(&c.buttons) {
                name("control's axis or button", n)?;
            }
        }
        if self.climbs.len() > Self::MOST_CLIMBS {
            wasmtime::bail!("an element offers {} climbs, at most {}", self.climbs.len(), Self::MOST_CLIMBS);
        }
        for c in &self.climbs {
            name("climb", &c.name)?;
            let length = (0..3).map(|i| (c.high[i] - c.low[i]) * (c.high[i] - c.low[i])).sum::<f32>().sqrt();
            if !within(c.low) || !within(c.high) || c.high[1] <= c.low[1] || length > 16.0
                || !(c.reach.is_finite() && c.reach > 0.0 && c.reach <= 1.0) || !heights(c.shortest, c.tallest)
            {
                wasmtime::bail!("climb `{}` is out of range: from {:?} up to {:?}, reach {}, for {} to {} m", c.name, c.low, c.high, c.reach, c.shortest, c.tallest);
            }
        }
        Ok(())
    }
}

/// What a character working a control asks of it (phase M).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Inputs {
    pub control: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub axes: Vec<f32>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub buttons: u32,
}

fn is_zero(b: &u32) -> bool {
    *b == 0
}

/// FNV-1a over answers' bits: the same answers give the same hash on every machine.
pub fn hash(answers: &[Answer]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for a in answers {
        for b in a.distance.to_bits().to_le_bytes().into_iter().chain([a.material as u8]) {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// Numbers from 0 to 1, the same every time for the same seed (xorshift).
pub(crate) fn numbers(seed: u32) -> impl FnMut() -> f32 {
    let mut state = seed | 1;
    move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as f32 / u32::MAX as f32
    }
}

/// Points scattered over an area, from 3 m below its ground to `above` metres over it, the same
/// every time for the same `n` and `seed`: for hashing, comparing and timing.
pub fn points(n: usize, above: f32, seed: u32) -> Vec<[f32; 3]> {
    let mut next = numbers(seed);
    (0..n).map(|_| [next() * WIDTH, next() * (above + 3.0) - 3.0, next() * WIDTH]).collect()
}

/// Points scattered within `reach` metres of `at` along each axis, the same every time: for
/// looking closely at a place, as the tiny see it.
pub fn points_near(at: [f32; 3], reach: f32, n: usize, seed: u32) -> Vec<[f32; 3]> {
    let mut next = numbers(seed);
    (0..n).map(|_| [0, 1, 2].map(|i| at[i] + (next() * 2.0 - 1.0) * reach)).collect()
}
