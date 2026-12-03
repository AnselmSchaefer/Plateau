//! Plateau's engine (POC_PLAN.md). An area as the engine sees it: a `Region`, answering what is
//! where for a viewer of a size and what it is, from its module (`Wasm`, checked on load by
//! `check`, run in wasmtime with the limits the engine keeps) or, in tests, from its source played
//! natively. The interface is the WIT world `plateau:region@0.3.0` (`sdk/wit/region.wit`; modules
//! of `0.2.0` load as they did, scattering nothing, and of `0.1.0`, given no params too); the
//! engine writes and reads its canonical ABI itself (`wasm`).
//!
//! What the engine makes of an area, without a window: the surface in chunks at the detail each
//! size needs (`chunk`, `rings`), a player's body walking it at their size (`body`), where each
//! size can go (`reach`), pictures (`picture`), sketched maps (`sketch`), and the laws an area
//! must keep (`laws`). What players make of it: sculpting (`edit`), placed elements (`compose`,
//! `scene`, `cut`, `physics`), water (`water`), and measured sites (`site`) for elements made to fit
//! them (`fit`). The window is `play/`.

pub mod atlas;
pub mod body;
pub mod carved;
pub mod character;
pub mod check;
pub mod chunk;
pub mod compose;
pub mod cut;
pub mod edit;
pub mod fit;
pub mod gait;
pub mod pose;
pub mod look;
pub mod graph;
pub mod laws;
pub mod live;
pub mod math;
pub mod mesh_sdf;
pub mod modules;
pub mod parts;
pub mod physics;
pub mod picture;
pub mod reach;
pub mod rings;
pub mod rules;
pub mod scatter;
pub mod scene;
pub mod site;
pub mod spent;
pub mod sketch;
pub mod support;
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
pub use edit::{Edit, EditLog, Edited, Op, SavedCharacter, SavedTile, Shape, WorldSave};
pub use fit::{CavityFit, RimFit, SiteRegion, cavity_fit, fit_check, fit_transform, ground_fit};
pub use mesh_sdf::MeshSdf;
pub use modules::{ModuleCheck, ModuleRead, SavedModule};
pub use parts::{
    HullPart, JetPart, LegPart, MAX_ANG_SPEED, MAX_SPEED, MAX_VEHICLE_STEPS, MOST_PARTS, Medium, MotorPart, PaddlePart, Part, PartInput, PartProbe,
    PropellerPart, RigidBody, RotorPart, SailPart, StepForces, VEHICLE_BUDGET, VEHICLE_DT, WheelPart, WingPart, check_parts, compute_part_forces,
};
pub use physics::{
    AIR_DENSITY, BrushCheck, BuoyancyState, Inventory, MaterialProps, Tool, WATER_DENSITY, WorldMode, check_carve_brush, compute_buoyancy,
    effective_displacement_m3, estimate_add_mass_kg, material_props, player_mass_kg, step_floating_move, verify_edit_tool,
};
pub use rules::{Action, AreaPolicy, CutCarryPolicy, Denial, LOCAL_PLAYER, PhysicsRules, Plot, Role, RolePolicy, RuleBook};
pub use site::{Cavity, SiteContext, SiteProbe};
pub use wasm::{Compiled, Limits, Wasm};
pub use water::{WaterBasin, WaterBody, WaterLog};
pub use world::{OpenWorld, Solids};
pub use wasmtime::{Error, Result};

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
    /// Sandboxed runtime update called each frame/step, returning clamped commands.
    fn tick(&mut self, _dt: f32, _player: &PlayerState) -> Result<Vec<Command>> {
        Ok(Vec::new())
    }
    /// Sandboxed runtime interaction called when the player presses interact (`F` / right-click).
    fn interact(&mut self, _player: &PlayerState) -> Result<Vec<Command>> {
        Ok(Vec::new())
    }
    /// Local SDF bounding box & smooth blend width when this module is a standalone carvable
    /// landform element (`None` for full areas and pure procedural `Scene` elements).
    fn element_bounds(&mut self) -> Result<Option<ElementBounds>> {
        Ok(None)
    }
    /// What it scatters over its surface (`Scatter`; `plateau:region@0.3.0`): asked once.
    fn scatter(&mut self) -> Result<Vec<Scatter>> {
        Ok(Vec::new())
    }
    /// What it offers a character (`Affordances`; `plateau:region@0.4.0`): asked once.
    fn affordances(&mut self) -> Result<Affordances> {
        Ok(Affordances::default())
    }
    /// One of its controls worked (`plateau:region@0.4.0`): what it does about it.
    fn control(&mut self, _inputs: &Inputs, _player: &PlayerState) -> Result<Vec<Command>> {
        Ok(Vec::new())
    }
    /// Physical parts the element is made of (`plateau:region@0.5.0`, phase N): asked once.
    fn parts(&mut self) -> Result<Vec<Part>> {
        Ok(Vec::new())
    }
}

impl<R: Region + ?Sized> Region for &mut R {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        (**self).sample(points, size, out)
    }

    fn describe(&mut self) -> Result<Description> {
        (**self).describe()
    }

    fn scene(&mut self) -> Result<Scene> {
        (**self).scene()
    }

    fn tick(&mut self, dt: f32, player: &PlayerState) -> Result<Vec<Command>> {
        (**self).tick(dt, player)
    }

    fn interact(&mut self, player: &PlayerState) -> Result<Vec<Command>> {
        (**self).interact(player)
    }

    fn element_bounds(&mut self) -> Result<Option<ElementBounds>> {
        (**self).element_bounds()
    }

    fn scatter(&mut self) -> Result<Vec<Scatter>> {
        (**self).scatter()
    }

    fn affordances(&mut self) -> Result<Affordances> {
        (**self).affordances()
    }

    fn control(&mut self, inputs: &Inputs, player: &PlayerState) -> Result<Vec<Command>> {
        (**self).control(inputs, player)
    }

    fn parts(&mut self) -> Result<Vec<Part>> {
        (**self).parts()
    }
}

impl<R: Region + ?Sized> Region for Box<R> {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<Answer>) -> Result<()> {
        (**self).sample(points, size, out)
    }

    fn describe(&mut self) -> Result<Description> {
        (**self).describe()
    }

    fn scene(&mut self) -> Result<Scene> {
        (**self).scene()
    }

    fn tick(&mut self, dt: f32, player: &PlayerState) -> Result<Vec<Command>> {
        (**self).tick(dt, player)
    }

    fn interact(&mut self, player: &PlayerState) -> Result<Vec<Command>> {
        (**self).interact(player)
    }

    fn element_bounds(&mut self) -> Result<Option<ElementBounds>> {
        (**self).element_bounds()
    }

    fn scatter(&mut self) -> Result<Vec<Scatter>> {
        (**self).scatter()
    }

    fn affordances(&mut self) -> Result<Affordances> {
        (**self).affordances()
    }

    fn control(&mut self, inputs: &Inputs, player: &PlayerState) -> Result<Vec<Command>> {
        (**self).control(inputs, player)
    }

    fn parts(&mut self) -> Result<Vec<Part>> {
        (**self).parts()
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
    Cloud,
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

    /// Whether this material is a solid surface (false for fluid/gas media: water, cloud, mist).
    pub const fn is_solid(self) -> bool {
        !matches!(self, Material::Water | Material::Cloud | Material::Mist)
    }

    /// Whether this material is a non-solid atmospheric volume (cloud or mist).
    pub const fn is_vapor(self) -> bool {
        matches!(self, Material::Cloud | Material::Mist)
    }
}

/// What is at a point: how far to the nearest surface (negative inside) and its material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Answer {
    pub distance: f32,
    pub material: Material,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub material: Material,
    pub tint: [u8; 3],
}

/// A raw procedural triangle mesh emitted by an area.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MeshData {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

/// One placed instance of a mesh (`id == 0` static, `id > 0` dynamic/controllable).
#[derive(Clone, Copy, Debug, PartialEq)]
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
#[derive(Clone, Copy, Debug, PartialEq)]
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
        self.mesh.vertices.iter().map(|v| v.pos[1]).fold(0.0, f32::max)
    }
}

/// What the runtime WASM plugin senses about the player on each tick or interaction.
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
    pub time: f32,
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
    /// 1) and turning (radians a second), clamped (`MOST_PROPEL`, `MOST_TURN_RATE`). Since 0.4.0.
    Propel(f32, f32),
    /// Whoever sits in seat `0` told what befalls them: an impulse (m/s, the element's frame),
    /// clamped to `MAX_IMPULSE`. Since 0.4.0.
    Jolt(u32, [f32; 3]),
    /// Input to one declared physical part (`parts()`), clamped to `-1..1` (`brake` `0..1`).
    /// Since 0.5.0.
    Drive(PartInput),
}

/// A place a character may sit on an element (`plateau:region@0.4.0`, phase M), in its own frame.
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

/// Something a character works on an element (`plateau:region@0.4.0`, phase M): from one of its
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

/// What an element offers a character (`plateau:region@0.4.0`, phase M).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Affordances {
    pub seats: Vec<SeatOffer>,
    pub controls: Vec<ControlOffer>,
}

impl Affordances {
    /// The most seats and controls an element may offer, and axes and buttons a control may have.
    pub const MOST_SEATS: usize = 8;
    pub const MOST_CONTROLS: usize = 8;
    pub const MOST_AXES: usize = 4;
    pub const MOST_BUTTONS: usize = 8;
    /// The longest name a seat, control, axis or button may have (bytes).
    pub const LONGEST: usize = 64;

    pub fn is_empty(&self) -> bool {
        self.seats.is_empty() && self.controls.is_empty()
    }

    /// Checked on load, as every output of a module is: within the caps, every number finite and in
    /// range, every name given, every control's seat one it has.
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
        Ok(())
    }
}

/// What a character working a control asks of it (`plateau:region@0.4.0`, phase M).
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
