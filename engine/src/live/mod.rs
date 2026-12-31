//! The live world (`WORLD_PLAN.md`, phase E): everything a world is while someone plays it, and
//! every change to it.
//!
//! `World` owns the areas, the sculpting, water, placed elements and their sandboxed runtimes, the
//! procedural scenes, the rule book and the undo history. A change is asked for as an `Action` and
//! made by `World::apply`, which checks the rules and the tool, makes it, and runs what follows from
//! it (promotion of a carved element, water flooding a carve, buoyancy); each is written to the
//! action log, if one is open (`log`), so a log replays onto the save it began from.
//!
//! What a window must show of a change it learns afterwards, by draining `World::take_changes`: the
//! new SDF snapshots with the chunks each makes stale, the placed elements' scene layers to make
//! again, move, or take away, and what to tell the player. The engine knows nothing of Bevy.
//!
//! **What is logical and what is only shown.** Everything a save keeps changes only by an action:
//! a fall is decided by the action that set it off (`falls`), and the element is where it comes to
//! rest at once; an element settles on water at rest, unloaded. What only the player sees and
//! stands on (a fall under way, `tick_falling`; bobbing; a rider's weight pressing a boat down) is
//! shown between actions and moves no saved transform, so a log replays without it.
//!
//! **Support** (`falls`, phase G): after an action, what it carved or cut and no longer holds
//! together comes apart, and what nothing reaching the ground holds up falls, onto whatever is
//! beneath it; undone with the action.
//!
//! **The graph** (`graph`, phase F): what each element was cut from, rests on and is owned by,
//! written by the actions that make it so (`relations`), reported in their `Summary`, undone with
//! them, and saved.

pub mod action;
mod afloat;
mod births;
mod buried;
pub mod characters;
mod clearance;
pub mod condition;
pub mod clock;
mod declared;
mod falls;
pub mod fitted;
pub mod feet;
mod growth;
pub mod hands;
pub mod features;
pub mod fire;
pub mod history;
mod land;
pub mod lives;
pub mod projects;
mod routes;
pub mod log;
pub mod moves;
mod seats;
mod senses;
mod setting;
mod near;
mod oars;
mod objects;
mod partition;
mod openings;
mod parts;
pub mod relations;
mod rights;
pub mod room;
pub mod shared;
pub mod stakes;
pub mod stood;
pub mod state;
mod taken;
pub mod upgrade;
pub mod tools;
pub mod vehicles;
pub mod works;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use crate::math::Exact;

use tracing::info_span;
use wasmtime::bail;

use crate::atlas::{Atlas, CompiledAtlas, TileSpec};
use crate::body::Body;
use crate::carved::Carving;
use crate::character::CharacterCatalog;
use crate::compose;
use crate::compose::{Composed, ComposedLog, ElementCatalog, ElementRuntime, Marked, NO_ELEMENT, PlacedElement, PlacementTransform, SdfElementEntry, quat_normalize};
use crate::cut::{ObjectPhysics, check_carry_with_strength, world_edit_to_local};
use crate::edit::{Edit, EditLog, Edited, MaskField, Op, SavedTile, Shape, WorldSave};
use crate::MeshSdf;
use crate::graph::{Graph, GraphDelta, Node, Relation};
use crate::modules::{ModuleCheck, SavedModule, relative_to_root};
use crate::physics::{BuoyancyState, Inventory, LEAST_DEPTH, Tool, WorldMode, compute_buoyancy};
use crate::rules::RuleBook;
use crate::scene::{Combined, SceneWorld, ray_aabb};
use crate::water::{WaterLog, bounds_affect_chunk};
use crate::{Compiled, ElementBounds, Limits, Material, Result, Scene, Wasm, chunk, math};

use afloat::Afloat;
pub use action::{Action, Actor, Outcome, SculptTarget, Summary};
pub use characters::ActiveCharacter;
pub use clock::{EARSHOT, Gaze, MOST_TICKS, Told};
pub use land::{Keeping, Notice};
pub use lives::Refusal;
pub use rights::{Land, RuleChange};
pub use stakes::{LEAST_STAKE, MOST_FENCED, MOST_STAKE, STAKED_FOR, Stake, USUAL_STAKE, stake_at};
pub use stood::Stood;
pub use state::{Checkpoint, State};
pub use history::{History, WorldAction};
pub use log::{ActionLog, Carried, LoggedPlayer, LOG_VERSION, Logged, replay, verify_save_edits};
pub use falls::{FALL_LIMIT, MAX_ROUNDS, MOST_FALLS_OF_ONE, SETTLE_BUDGET};
pub use moves::{Asked, MOVE_TOLERANCE, Moved, Mover, Pose, TICK_HZ, TICKS_PER_FRAME};
pub use seats::{ControlPlace, SeatPlace};
pub use upgrade::Upgrade;
pub use hands::Hold;
pub use vehicles::{DRIVE_BUDGET, Driven, MOST_DRIVE_TICKS, SETTLE_AT_ONCE, SETTLE_TICKS, Vehicle};

/// A scene element as a brush meets it alone (`World::element_brush`): where it stands, its exact
/// solid, the edits its save records on it, and all that carves it now.
pub(crate) type ElementBrush = (PlacementTransform, Arc<crate::mesh_sdf::MeshSdf>, Vec<Edit>, Vec<Edit>);
pub use relations::Footing;
pub use routes::{HEAD_HEIGHT, ROWER_HEADROOM};
pub use shared::Reach;

/// Elements a carve promoted (id, edit index), their bounds, and their names.
type Promoted = (Vec<(u32, usize)>, Vec<(PlacementTransform, ElementBounds)>, Vec<String>);

/// Which chunks a change makes stale.
#[derive(Clone, Debug, PartialEq)]
pub enum Invalidation {
    /// Every chunk (a reload).
    All,
    /// Those an edit, a placed SDF element's bounds (where it was and where it is), or water's
    /// changed bounds reach.
    Some {
        edits: Vec<Edit>,
        bounds: Vec<(PlacementTransform, ElementBounds)>,
        water: Option<([f32; 3], [f32; 3])>,
    },
}

impl Invalidation {
    pub fn edit(edit: Edit) -> Invalidation {
        Invalidation::Some { edits: vec![edit], bounds: Vec::new(), water: None }
    }

    pub fn element(tf: PlacementTransform, bounds: ElementBounds) -> Invalidation {
        Invalidation::Some { edits: Vec::new(), bounds: vec![(tf, bounds)], water: None }
    }

    /// Whether the chunk `key` is made stale, as the viewer whose finest level is `viewer` sees it.
    pub fn affects(&self, key: chunk::Key, viewer: i32) -> bool {
        match self {
            Invalidation::All => true,
            Invalidation::Some { edits, bounds, water } => {
                edits.iter().any(|e| e.affects_chunk(key, viewer))
                    || bounds.iter().any(|&(tf, b)| tf.affects_chunk(b, key, viewer))
                    || water.is_some_and(|(lo, hi)| bounds_affect_chunk(lo, hi, key, viewer))
            }
        }
    }
}

/// A placed element's scene layer, as a window must show it.
#[derive(Clone, Debug)]
pub enum LayerChange {
    /// Make the layer of `owner` again from `scene` (world space): all of it is drawn (a promoted
    /// element's solid is in it carved, `carved`; the terrain's chunks do not draw it).
    Spawn { owner: u32, scene: Scene },
    /// Take the layer of `owner` away.
    Despawn { owner: u32 },
    /// Every placed element's layer away (a reload).
    DespawnAllPlaced,
    /// The layer of `owner`, made at `from`, now stands at `to` (its meshes unchanged); `ticked`
    /// if the world's clock moved it (`World::tick`: a body of parts driven, what rides it, what a
    /// script moved), which a window draws between the clock's last two ticks
    /// (`World::tick_fraction`), else shown at once (a fall, bobbing, a move the player made).
    Moved { owner: u32, from: PlacementTransform, to: PlacementTransform, ticked: bool },
}

/// Cells an element was made into, with the element and the edits reaching it as they were.
type KeptCells = (PlacedElement, Vec<Edit>, Arc<falls::Cells>);

/// What changed since the window last looked, in order.
#[derive(Default)]
pub struct Changes {
    pub composed: Vec<(Arc<ComposedLog>, Invalidation)>,
    pub layers: Vec<LayerChange>,
    pub said: Vec<String>,
    /// What scripts did to players while a session's clock ran (`clock`): each player's window does
    /// its own.
    pub told: Vec<Told>,
    /// What began to fall, or goes on falling further (from where it began). In a shared world the next line ends every fall (`finish_all_falls`), so a
    /// window there draws them by itself.
    pub falls: Vec<FallingElement>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.composed.is_empty() && self.layers.is_empty() && self.said.is_empty() && self.told.is_empty() && self.falls.is_empty()
    }
}

/// An element falling, as it is shown (it is already where it comes to rest): eased as if by
/// gravity, swung about `pivot` if it tipped over one.
#[derive(Clone, Copy, Debug)]
pub struct FallingElement {
    pub id: u32,
    pub from_pos: [f32; 3],
    pub from_rot: [f32; 4],
    pub to_pos: [f32; 3],
    pub to_rot: [f32; 4],
    pub scale: f32,
    pub elapsed: f32,
    pub duration: f32,
    pub pivot: Option<[f32; 3]>,
    /// What it falls with, if not by itself.
    pub with: Option<u32>,
}

impl FallingElement {
    /// Where it is shown `seconds` after it began.
    pub fn sample_at(&self, seconds: f32) -> PlacementTransform {
        FallingElement { elapsed: seconds, ..*self }.sample()
    }

    pub fn sample(&self) -> PlacementTransform {
        let u = (self.elapsed / self.duration.most(1e-3)).clamp(0.0, 1.0);
        // Quadratic ease-in: tipping over, faster and faster.
        let t = u * u;
        let rot = nlerp_quat(self.from_rot, self.to_rot, t);
        let pos = match self.pivot {
            // Swung about the edge it tipped over, and moved the rest of the way as it goes.
            Some(pv) => {
                let turn = compose::quat_mul(self.to_rot, compose::quat_conj(self.from_rot));
                let arm = [0, 1, 2].map(|a| self.from_pos[a] - pv[a]);
                let swung = compose::quat_rotate(nlerp_quat([0.0, 0.0, 0.0, 1.0], turn, t), arm);
                let ends = compose::quat_rotate(turn, arm);
                [0, 1, 2].map(|a| pv[a] + swung[a] + (self.to_pos[a] - (pv[a] + ends[a])) * t)
            }
            None => [0, 1, 2].map(|a| self.from_pos[a] + (self.to_pos[a] - self.from_pos[a]) * t),
        };
        PlacementTransform::with_rot(pos, rot, self.scale)
    }

    pub fn end(&self) -> PlacementTransform {
        PlacementTransform::with_rot(self.to_pos, self.to_rot, self.scale)
    }
}

/// The element carried, and where it was picked up from.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Held {
    pub id: u32,
    pub from: PlacementTransform,
    /// It was still falling there: put back, it falls on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub falling: bool,
    /// Something has changed there since: put back, it is asked how it stands.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shaken: bool,
    /// What is fastened to it, and so in the hands with it (`World::goes_along`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub with: Vec<u32>,
    /// By which hand it is held, and by which of its grips: what it can be worked with (`tools`).
    /// `None`: it is only carried.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<hands::Hold>,
}

impl Held {
    /// Whether the element `id` is in the hands: this one, or fastened to it.
    pub fn has(&self, id: u32) -> bool {
        self.id == id || self.with.contains(&id)
    }

    /// Everything in the hands, the thing itself first.
    pub fn all(&self) -> impl Iterator<Item = u32> + '_ {
        std::iter::once(self.id).chain(self.with.iter().copied())
    }
}

/// A floating element's buoyancy, kept while nothing about it changes, so still boats ask nothing.
#[derive(Clone, Copy, Debug)]
pub struct CachedBuoyancy {
    pub state: BuoyancyState,
    /// It lies on the bottom, in water it can be paddled off in: held up as anything loose is.
    pub aground: bool,
    pub world_rev: u64,
    pub rider_kg: f32,
}

/// Where a tile does not meet the landscape (`World::broken_joins`).
#[derive(Clone, Debug)]
pub struct TileJoins {
    pub at: [i32; 2],
    /// Made on the landscape (it reads it), or before it, and blended.
    pub reads_landscape: bool,
    /// Each break, the first the law's verdict (`laws::meets_the_landscape`).
    pub broken: Vec<crate::laws::BrokenJoin>,
}

/// The most of their strength whoever carries dug material has on their back.
const PACKED: f32 = 0.75;

/// The live world.
pub struct World {
    /// The areas' modules, compiled: what chunk workers make their own instances of.
    pub atlas: Arc<CompiledAtlas>,
    /// The areas with the sculpting, water and SDF elements over them, on this thread: what bodies,
    /// rays and measures ask.
    pub region: Composed<Atlas<Wasm>, Arc<ComposedLog>>,
    /// The areas' and placed elements' procedural scenes.
    pub scene: SceneWorld,
    pub runtime: ElementRuntime,
    pub catalog: ElementCatalog,
    /// The elements in the world, in order of id (`find` halves it).
    pub placed: Vec<PlacedElement>,
    pub edits: Arc<EditLog>,
    pub edit_authors: Arc<Vec<Option<String>>>,
    pub water: Arc<WaterLog>,
    pub rules: RuleBook,
    /// Play vs workshop mode (`WORLD_PLAN.md`, phase H).
    pub mode: WorldMode,
    /// Per-player carried bulk materials in kilograms (`world` mode economy).
    pub inventories: BTreeMap<String, Inventory>,
    /// What each element was cut from, rests on, and is owned by.
    pub graph: Graph,
    pub tiles: Vec<SavedTile>,
    /// The landscape it lies on, as its save names it (phase T).
    pub landscape: Option<crate::edit::SavedLandscape>,
    /// The tiles that do not meet the landscape they lie on (`laws::joins_broken`), and where.
    /// A tile made on it that breaks a join is kept, and shown, in workshop mode; in world mode such
    /// a world is not opened. A tile made before the landscape (it does not read it, as the
    /// garden) is blended with its neighbours, and where its joins break is shown in either mode.
    pub broken_joins: Vec<TileJoins>,
    /// The loaded save's module hashes: kept for a module that cannot be read when saving again.
    pub modules: Vec<SavedModule>,
    /// The folder modules are named relative to (the repository).
    pub root: PathBuf,
    pub module_check: ModuleCheck,
    pub area_name: String,
    pub seed: u64,
    pub history: History,
    pub next_id: u32,
    /// Changed since last saved.
    pub dirty: bool,
    /// The height of whoever the world is shown to, for elements' macro proxies.
    pub viewer_size: f32,
    /// What each player carries, by player (`WORLD_PLAN.md`, R1): out of the SDF and of collisions
    /// while it is. One thing a player.
    pub held: BTreeMap<String, Held>,
    pub falling: Vec<FallingElement>,
    /// Elements floating, by id (ordered, so every machine walks them alike).
    pub floating: BTreeMap<u32, CachedBuoyancy>,
    /// What each player paddles (`Action::Pilot`), by player.
    pub piloting: BTreeMap<String, u32>,
    /// What each player last held the control they work at (`Action::Work`'s inputs, as clamped):
    /// a body of parts' control is worked again with them each time the world's clock steps it
    /// (`World::poll_controls`), as a stick is held, not pressed. Made again from the log's `work`
    /// lines, never saved (a world opened has no one holding anything).
    held_inputs: BTreeMap<String, crate::Inputs>,
    /// Time for bobbing (shown only).
    pub float_time: f32,
    /// Where floating elements are shown, bobbing about their rest (their height), by id.
    shown: BTreeMap<u32, f32>,
    /// Modules opened although their bytes are not those the save recorded
    /// (`ModuleCheck::AcceptChanged`).
    pub changed_modules: Vec<String>,
    composed_revision: u64,
    changes: Changes,
    log: Option<ActionLog>,
    /// The graph's changes during the action being applied.
    journal: GraphDelta,
    /// Inventory deltas `(player_id, material, delta_kg)` during the action being applied.
    inv_journal: Vec<(String, Material, f32)>,
    /// The most falls one action may set off (`FALL_LIMIT`); what is still loose falls with the next.
    /// What settling left for later, out of budget (`falls::SETTLE_BUDGET`): settled with the
    /// next action, or an `Action::Settle`.
    unsettled: Option<falls::Pending>,
    /// Points settling has asked in this action.
    settle_spent: usize,
    pub fall_limit: usize,
    /// What the action being applied may have shaken (`falls`).
    pending: falls::Pending,
    /// Elements made into cells, by id, with the edits' revision and the element as they were.
    cells: BTreeMap<u32, Vec<KeptCells>>,
    /// SDF elements asked alone (`entry_distances`), by id, with the edits' revision and the element.
    alone: BTreeMap<u32, (u64, PlacedElement, Arc<ComposedLog>)>,
    /// Their modules' instances, kept from one ask to the next (made afresh, 14 µs an ask).
    alone_instances: crate::compose::ElementInstances,
    /// Each promoted element's own edits as a log (`local_log`), with the solid it was baked on.
    local_logs: BTreeMap<u32, (Arc<MeshSdf>, Arc<EditLog>)>,
    /// What the areas scatter over their surfaces (`scatter`, phase Q): for the chunks to place.
    pub scatters: Arc<crate::scatter::Scatters>,
    /// The world's clock for its scripts (`moves`): ticks run, and time owed to the next.
    pub clock: u64,
    /// Between BeginTick and the first scheduler pass of Tick or Advance.
    pub(crate) tick_open: bool,
    lives: lives::Lives,
    projects: projects::Projects,
    /// How worn things are, and what their engines hold (ISLAND_PLAN.md, I5).
    conditions: condition::Conditions,
    /// What the action under way has worn, for its undo.
    wear_journal: Vec<condition::Worn>,
    wakes: lives::WakeQueue,
    clock_owed: f32,
    /// Elements whose scripts did not run last tick, their owner's having spent what one player's
    /// may (`FUEL_PER_PLAYER_TICK`): the first to run the next, in this order.
    scripts_waiting: Vec<u32>,
    /// The areas' solid objects, by `(owner, id)`: where each was spawned, what was refused.
    objects: BTreeMap<(u32, u32), moves::ObjectState>,
    /// Scripted instances refused becoming solid (`World::solidify_asked`).
    unsolid: moves::Unsolid,
    /// Active player-made characters (`WORLD_PLAN.md`, phase L), keyed by player id.
    pub characters: BTreeMap<String, ActiveCharacter>,
    /// Compiled cache & hash checker for `plateau:character@0.3.0` `.wasm` modules.
    pub char_catalog: CharacterCatalog,
    /// Bodies made of parts the world steps (`vehicles`, phase N), by id: how each moves, what its
    /// parts were asked, whether it is awake. Not saved: a body saved is at rest.
    vehicles: BTreeMap<u32, vehicles::Vehicle>,
    /// How each oar was last found to be clear of what is about it (`oars`): only shown.
    oars: BTreeMap<(u32, u32), oars::Asked>,
    /// The graph's `declared_revision` the elements were last shown their relations at (phase O).
    relations_shown: Option<u64>,
    /// The terrain edit an undo took out from among others (R1), for the graph to be renumbered
    /// once the undo's own delta is reverted.
    gone_edit: Option<usize>,
    /// Every player in the world, by id, their body as the world last knows it (`WORLD_PLAN.md`,
    /// R1): joined by their first action, gone by `Action::Depart`. What moves stops at each of
    /// them; walking, each meets the others (`World::walking`). Not saved: a world opened has no
    /// one in it.
    pub players: BTreeMap<String, Body>,
    /// Players whose bodies the world moved since they last acted (carried, moved with a seat):
    /// given back to them as they next act (`World::take_moved`).
    moved_bodies: std::collections::BTreeSet<String>,
    /// How far the world has carried each player who stands on what moves, in all.
    carried: BTreeMap<String, Carried>,
    /// What each player last said they look at (`Action::Walk`, `Action::Press`).
    gazes: BTreeMap<String, Gaze>,
    /// The plots players hold (`stakes`, R6), by whose they are.
    stakes: BTreeMap<String, Vec<Stake>>,
    /// Where each player who left stood last (`stood`).
    stood: BTreeMap<String, Stood>,
    /// Notices on others' things, what was sent back to whom, when claimed tiles lapse (`land`).
    keeping: land::Keeping,
    /// What came of the actions applied as part of one other (`clock::together`), while it is.
    within: Option<Vec<Outcome>>,
    /// True while `Action::Tick` (`clock::run_clock`) is executing: internal actions do not wipe
    /// any player's redo stack and script ties resolve `@` to the nearest player.
    in_clock: bool,
    /// SHA-256 digests of checked modules, including those awaiting return, used by
    /// `World::checkpoint` so sealing never reads potentially modified files from disk.
    loaded_hashes: BTreeMap<String, String>,
}

/// `atlas` on the landscape `save` lies on, if it lies on one (phase T): the landscape read and
/// checked against its hash, its wilderness's module against the hash the save recorded.
pub fn land_of(save: &WorldSave, atlas: CompiledAtlas, root: &Path, limits: Limits, check: ModuleCheck) -> Result<CompiledAtlas> {
    let (Some(l), Some(landscape)) = (&save.landscape, save.read_landscape(root)?) else { return Ok(atlas) };
    let wild = save.read_module(&relative_to_root(&l.wild, root), root, check)?;
    Ok(atlas.with_land(crate::atlas::LandSpec { landscape: Arc::new(landscape), wild: Arc::new(Compiled::new(&wild.bytes, limits)?), seed: save.seed }))
}

impl World {
    /// Opens `save` (or a bare area) at `root`, for a viewer `viewer_size` tall: its tiles compiled
    /// from the modules it names, every module checked against the hashes it recorded (`check`), its
    /// elements spawned. `tiles` are the tiles to play if they are not the save's own. Returns the
    /// world and the areas' own scenes (owner, scene), for the window to show once.
    pub fn open(save: WorldSave, tiles: Option<Vec<SavedTile>>, root: &Path, limits: Limits, check: ModuleCheck, viewer_size: f32) -> Result<(World, Vec<(u32, Scene)>)> {
        let _span = info_span!("world_open").entered();
        let tiles = tiles.unwrap_or_else(|| save.tiles.clone());
        if tiles.is_empty() {
            bail!("the save does not say which module its area is: name it");
        }
        let mut specs = Vec::with_capacity(tiles.len());
        let mut on_land = Vec::new();
        let mut changed_modules = Vec::new();
        let mut loaded_hashes = BTreeMap::new();
        for t in &tiles {
            let name = relative_to_root(&t.module, root);
            let read = save.read_module(&name, root, check)?;
            loaded_hashes.insert(name.clone(), crate::modules::sha256_hex(&read.bytes));
            if read.changed {
                changed_modules.push(name);
            }
            let compiled = Arc::new(Compiled::new(&read.bytes, limits)?);
            on_land.push((t.at, t.seed, compiled.clone(), crate::check::reads_landscape(&read.bytes)));
            specs.push(TileSpec { at: t.at, seed: t.seed, compiled });
        }
        if let Some(l) = &save.landscape {
            let wild = relative_to_root(&l.wild, root);
            if let Ok(read) = save.read_module(&wild, root, check) {
                loaded_hashes.insert(wild, crate::modules::sha256_hex(&read.bytes));
            }
        }
        let names = save.all_elements().map(|pl| &pl.module).collect::<std::collections::BTreeSet<_>>();
        for name in names {
            let read = save.read_module(name, root, check)?;
            loaded_hashes.insert(relative_to_root(name, root), crate::modules::sha256_hex(&read.bytes));
            if read.changed && !changed_modules.contains(name) {
                changed_modules.push(name.clone());
            }
        }
        let atlas = Arc::new(land_of(&save, CompiledAtlas::new(specs)?, root, limits, check)?);
        // Each tile made on the landscape meets it at every edge (phase T): in world mode, or not
        // opened; in workshop mode, opened and the broken joins kept to be shown. A tile made
        // before the landscape is judged too, and where it breaks shown, never refused.
        let mut broken_joins = Vec::new();
        if let Some(land) = atlas.land() {
            for (at, seed, compiled, reads_landscape) in on_land {
                let window = reads_landscape.then(|| Arc::new(land.landscape.window(at)));
                let mut area = compiled.instantiate_in(seed, &crate::atlas::tile_params(at), window)?;
                let broken = crate::laws::joins_broken(&mut area, &land.landscape, at)?;
                let Some(first) = broken.first() else { continue };
                if reads_landscape && save.mode == WorldMode::World {
                    bail!("the tile at {at:?} does not meet the landscape: {}", first.why);
                }
                tracing::warn!("the tile at {at:?} does not meet the landscape ({} breaks): {}", broken.len(), first.why);
                broken_joins.push(TileJoins { at, reads_landscape, broken });
            }
        }
        let mut live = atlas.instantiate()?;
        let mut scene = SceneWorld::default();
        scene.defer_solid_moves = true;
        let area_scenes = live.load_scenes_into(&mut scene)?;
        let mut scatters = crate::scatter::Scatters::of_tiles(live.tile_scatters()?, save.seed);
        if let Some(land) = atlas.land() {
            let (lo, hi) = land.landscape.extent();
            let wild = crate::Region::scatter(&mut land.wild.instantiate_in(land.seed, &crate::atlas::tile_params([0, 0]), Some(Arc::new(land.landscape.window([0, 0]))))?)?;
            scatters = scatters.with_wild(wild, &atlas.tile_coords(), [lo, lo], [hi, hi], save.seed);
        }
        let scatters = Arc::new(scatters);
        let mut catalog = ElementCatalog::new(root, limits);
        catalog.expect_hashes(&save.modules, check);
        let mut char_catalog = CharacterCatalog::new(root.to_path_buf(), limits);
        char_catalog.expect_hashes(&save.modules, check);
        let mut characters = BTreeMap::new();
        for sc in &save.characters {
            characters.insert(sc.player.clone(), ActiveCharacter::load(&mut char_catalog, &save.rules, sc)?);
        }
        for name in &char_catalog.changed {
            if !changed_modules.contains(name) {
                changed_modules.push(name.clone());
            }
        }
        // A carve that takes only some materials is given its field again, made as it was.
        let edits = Arc::new(EditLog::from_edits_baking(save.edits.clone(), 0, &mut |before, e| MaskField::bake(&mut Edited::new(&mut live, before), e))?);
        let water = Arc::new(WaterLog::from_bodies(save.water.clone())?);
        let next_id = (save.elements.iter().map(|e| e.id).max().unwrap_or(0) + 1).max(save.projects.next_id());
        let graph = Graph::from_save(save.kinds.iter().copied(), save.relations.iter().cloned())?;
        let lives = lives::Lives::check_save(&save, &mut catalog)?;
        let mut world = World {
            atlas,
            region: Composed::new(live, Arc::new(ComposedLog::empty())),
            scene,
            runtime: ElementRuntime::new(),
            catalog,
            placed: Vec::new(),
            edits,
            edit_authors: Arc::new(save.edit_authors.clone()),
            water,
            rules: save.rules.clone(),
            mode: save.mode,
            inventories: save.inventories.clone(),
            graph,
            tiles,
            landscape: save.landscape.clone(),
            broken_joins,
            modules: save.modules.clone(),
            root: root.to_path_buf(),
            module_check: check,
            area_name: save.area.clone(),
            seed: save.seed,
            history: History::default(),
            next_id,
            dirty: false,
            viewer_size,
            held: BTreeMap::new(),
            falling: Vec::new(),
            floating: BTreeMap::new(),
            piloting: BTreeMap::new(),
            held_inputs: BTreeMap::new(),
            float_time: 0.0,
            shown: BTreeMap::new(),
            changed_modules,
            composed_revision: 0,
            changes: Changes::default(),
            log: None,
            journal: GraphDelta::default(),
            inv_journal: Vec::new(),
            wear_journal: Vec::new(),
            unsettled: None,
            settle_spent: 0,
            fall_limit: FALL_LIMIT,
            pending: falls::Pending::default(),
            cells: BTreeMap::new(),
            alone: BTreeMap::new(),
            alone_instances: Default::default(),
            local_logs: BTreeMap::new(),
            scatters,
            clock: save.clock,
            tick_open: false,
            lives,
            projects: save.projects.clone(),
            conditions: save.conditions.clone(),
            wakes: lives::WakeQueue::default(),
            clock_owed: 0.0,
            scripts_waiting: Vec::new(),
            objects: BTreeMap::new(),
            unsolid: BTreeMap::new(),
            characters,
            char_catalog,
            vehicles: BTreeMap::new(),
            oars: BTreeMap::new(),
            relations_shown: None,
            gone_edit: None,
            players: BTreeMap::new(),
            moved_bodies: std::collections::BTreeSet::new(),
            carried: BTreeMap::new(),
            gazes: BTreeMap::new(),
            stakes: BTreeMap::new(),
            stood: save.stood.iter().cloned().collect(),
            keeping: land::Keeping::default(),
            within: None,
            in_clock: false,
            loaded_hashes,
        };
        world.note_area_objects();
        world.restore_objects(&save.objects.iter().map(|o| (o.owner, o.id, moves::Pose { pos: o.pos, rot: o.rot, scale: o.scale })).collect::<Vec<_>>());
        // Pieces cut from elements no longer in the world keep their ids, so none is used again.
        // Ids an element once had stay its own: an original a piece was cut from, the gone end of a
        // declared relation kept as history.
        world.next_id = world.next_id.max(world.graph.relations().flat_map(|r| [r.from.element(), r.to.element()]).flatten().max().map_or(0, |m| m + 1));
        for (_, pl) in &save.returned {
            if let Some(record) = world.lives.records.remove(&pl.id) {
                world.history.dormant.insert(pl.id, record);
            }
        }
        world.keep_stakes_from_save(&save.stakes);
        world.keep_from_save(&save.notices, &save.returned, &save.lapses, &save.played);
        for pl in save.elements {
            world.spawn_layer_for(pl)?;
        }
        world.commit(Invalidation::All);
        world.refresh_all_buoyancy();
        world.restore_bodies(&save.bodies);
        if save.relations.is_empty() {
            world.derive_graph();
        }
        for (player, held) in save.held {
            world.take_up_saved(&player, held)?;
        }
        world.rebuild_wakes();
        world.journal = GraphDelta::default();
        world.changes.said.clear();
        world.dirty = false;
        Ok((world, area_scenes))
    }

    /// The world as it would be saved now.
    pub fn to_save(&self) -> WorldSave {
        let mut save = WorldSave::with_elements(self.area_name.clone(), self.seed, self.edits.edits().to_vec(), self.placed.clone());
        save.clock = self.clock;
        save.lives = self.lives.clone();
        // A save has no hands: what is carried lies where it was picked up, and feels that again.
        for id in self.held_ids() {
            if let Some(site) = save.lives.records.get_mut(&id).filter(|r| r.refusal.is_none() && r.paused.is_none()).and_then(|r| r.immersion.as_mut()) {
                site.check_at = Some(self.clock + 1);
            }
        }
        save.projects = self.projects.clone();
        save.conditions = self.conditions.clone();
        // But what is held by its grip stays in that hand.
        save.held = self.held.iter().filter(|(_, h)| h.hold.is_some()).map(|(p, h)| (p.clone(), h.clone())).collect();
        save.mode = self.mode;
        save.tiles = self.tiles.clone();
        save.landscape = self.landscape.clone();
        save.modules = self.modules.clone();
        save.rules = self.rules.clone();
        save.water = self.water.bodies().to_vec();
        save.edit_authors = (*self.edit_authors).clone();
        save.kinds = self.graph.kinds().copied().collect();
        save.relations = self.graph.relations().collect();
        save.inventories = self.inventories.iter().filter(|(_, inv)| !inv.is_empty()).map(|(k, v)| (k.clone(), *v)).collect();
        save.objects = self.moved_objects().into_iter().map(|(owner, id, p)| crate::edit::SavedObject { owner, id, pos: p.pos, rot: p.rot, scale: p.scale }).collect();
        save.characters = self.characters.iter().map(|(player, c)| c.saved(player)).collect();
        save.bodies = self.moving_bodies();
        (save.notices, save.returned, save.lapses, save.played) = self.saved_keeping();
        save.stakes = self.stakes().map(|(p, s)| (p.to_string(), s.clone())).collect();
        save.stood = self.stood.iter().map(|(p, s)| (p.clone(), *s)).collect();
        for (_, pl) in &save.returned {
            if let Some(record) = self.history.dormant.get(&pl.id) {
                save.lives.records.insert(pl.id, record.clone());
            }
        }
        save
    }

    /// Settles anything falling and writes the world to `path`, sealed against the root.
    pub fn save(&mut self, path: &Path) -> Result<()> {
        if self.tick_open {
            wasmtime::bail!("finish the current tick before saving");
        }
        self.finish_all_falls(None);
        let mut save = self.sealed_save()?;
        save.stood = self.all_stood();
        save.save(path)?;
        self.modules = save.modules;
        self.dirty = false;
        Ok(())
    }

    /// Replaces the world's sculpting, water, rules and elements with those of the save at `path`
    /// (its areas stay those already open). Every module it names is checked first, so a refused
    /// save leaves the world as it was. Returns how many edits and elements it holds.
    pub fn reload(&mut self, path: &Path) -> Result<(usize, usize)> {
        let saved = WorldSave::load(path)?;
        let kept = (saved.notices.clone(), saved.returned.clone(), saved.lapses.clone(), saved.played.clone());
        let mut checked = BTreeMap::new();
        for name in saved.named_modules() {
            let read = saved.read_module(&name, &self.root, self.module_check)?;
            checked.insert(name, crate::modules::sha256_hex(&read.bytes));
        }
        let mut catalog = ElementCatalog::new(&self.root, self.catalog.limits());
        catalog.expect_hashes(&saved.modules, self.module_check);
        let lives = lives::Lives::check_save(&saved, &mut catalog)?;
        // Returned elements have no live layer to ask for a module hash.
        for (_, pl) in &saved.returned {
            self.loaded_hashes.insert(relative_to_root(&pl.module, &self.root), checked[&pl.module].clone());
        }
        self.held.clear();
        self.falling.clear();
        self.floating.clear();
        self.shown.clear();
        self.vehicles.clear();
        self.piloting.clear();
        self.held_inputs.clear();
        self.cells.clear();
        self.alone.clear();
        self.local_logs.clear();
        self.clock = saved.clock;
        self.tick_open = false;
        self.wakes = lives::WakeQueue::default();
        self.lives = lives;
        self.projects = saved.projects.clone();
        self.conditions = saved.conditions.clone();
        self.clock_owed = 0.0;
        self.float_time = 0.0;
        self.pending = falls::Pending::default();
        self.moved_bodies.clear();
        self.gazes.clear();
        self.keep_stakes_from_save(&saved.stakes);
        self.stood = saved.stood.iter().cloned().collect();
        self.carried.clear();
        self.gone_edit = None;
        self.inv_journal.clear();
        self.modules = saved.modules.clone();
        self.catalog = catalog;
        self.char_catalog.expect_hashes(&saved.modules, self.module_check);
        self.characters.clear();
        for sc in &saved.characters {
            let c = ActiveCharacter::load(&mut self.char_catalog, &saved.rules, sc)?;
            self.characters.insert(sc.player.clone(), c);
        }
        let next_rev = self.edits.revision() + 1;
        let region = &mut self.region.region;
        self.edits = Arc::new(EditLog::from_edits_baking(saved.edits, next_rev, &mut |before, e| MaskField::bake(&mut Edited::new(&mut *region, before), e))?);
        self.edit_authors = Arc::new(saved.edit_authors);
        self.water = Arc::new(WaterLog::from_bodies(saved.water)?);
        self.rules = saved.rules;
        self.mode = saved.mode;
        self.inventories = saved.inventories;
        self.graph = Graph::from_save(saved.kinds.iter().copied(), saved.relations.iter().cloned())?;
        self.relations_shown = None;
        // The areas' objects back where their scenes put them, then where the save says.
        self.unsolid.clear();
        let spawned: Vec<((u32, u32), crate::Instance)> = self.objects.iter().map(|(k, o)| (*k, o.spawned)).collect();
        for (k, inst) in spawned {
            self.scene.place_dynamic(k, inst);
            if let Some(o) = self.objects.get_mut(&k) {
                o.refused = None;
            }
        }
        self.restore_objects(&saved.objects.iter().map(|o| (o.owner, o.id, moves::Pose { pos: o.pos, rot: o.rot, scale: o.scale })).collect::<Vec<_>>());
        self.runtime.clear(&mut self.scene);
        self.changes.layers.push(LayerChange::DespawnAllPlaced);
        self.placed.clear();
        self.history = History::default();
        self.unsettled = None;
        self.next_id = self.projects.next_id();
        let edit_count = self.edits.len();
        for pl in saved.elements {
            let id = pl.id;
            self.spawn_layer_for(pl)?;
            self.next_id = self.next_id.max(id + 1);
        }
        self.next_id = self.next_id.max(self.graph.relations().flat_map(|r| [r.from.element(), r.to.element()]).flatten().max().map_or(0, |m| m + 1));
        for (_, pl) in &kept.1 {
            if let Some(record) = self.lives.records.remove(&pl.id) {
                self.history.dormant.insert(pl.id, record);
            }
        }
        self.keep_from_save(&kept.0, &kept.1, &kept.2, &kept.3);
        self.commit(Invalidation::All);
        self.refresh_all_buoyancy();
        self.restore_bodies(&saved.bodies);
        if saved.relations.is_empty() {
            self.derive_graph();
        }
        for (player, held) in saved.held {
            self.take_up_saved(&player, held)?;
        }
        self.rebuild_wakes();
        self.journal = GraphDelta::default();
        self.dirty = false;
        Ok((edit_count, self.placed.len()))
    }

    /// Opens an action log at `path` (written as actions are applied), or closes it with `None`.
    pub fn set_log(&mut self, log: Option<ActionLog>) {
        self.log = log;
    }

    /// What changed since this was last asked, for the window to show.
    pub fn take_changes(&mut self) -> Changes {
        for (owner, scene) in self.runtime.finished_carvings() {
            self.changes.layers.push(LayerChange::Spawn { owner, scene });
        }
        std::mem::take(&mut self.changes)
    }

    /// For a window that comes to a world already open: each tile's scene, as `open` gives it, and
    /// every placed element's layer among the changes. No script of the world's runs.
    pub fn draw_all(&mut self) -> Result<Vec<(u32, Scene)>> {
        let areas = self.atlas.instantiate()?.load_scenes_into(&mut SceneWorld::default())?;
        self.changes.layers.extend(self.runtime.drawn_layers().into_iter().map(|(owner, scene)| LayerChange::Spawn { owner, scene }));
        Ok(areas)
    }

    /// Points settling asked in the last action (`SETTLE_BUDGET`), for budgets.
    pub fn settle_work(&self) -> usize {
        self.settle_spent
    }

    /// Whether settling left something for later (out of its budget): the window sends
    /// `Action::Settle` while it does.
    pub fn unsettled(&self) -> bool {
        self.unsettled.is_some()
    }

    /// Draws carved elements on a thread of their own (`ElementRuntime::carve_in_background`): an
    /// action returns without them, and each is among the changes (`take_changes`) once made.
    pub fn carve_in_background(&mut self, on: bool) {
        self.runtime.carve_in_background(on);
    }

    /// The viewer's eyes are at `eye` and they are `size` tall: carved elements are drawn at the level
    /// of detail their distance asks (`ElementRuntime::set_view`); what that drew again at once is
    /// among the changes.
    pub fn set_view(&mut self, eye: [f64; 3], size: f32) {
        for (owner, scene) in self.runtime.set_view(eye, size) {
            self.changes.layers.push(LayerChange::Spawn { owner, scene });
        }
    }

    /// Waits until every carving asked of the background is made (they are then among the changes).
    pub fn wait_for_carvings(&mut self) {
        for (owner, scene) in self.runtime.wait_for_carvings() {
            self.changes.layers.push(LayerChange::Spawn { owner, scene });
        }
    }

    /// The SDF the world now is, as last committed.
    pub fn composed(&self) -> Arc<ComposedLog> {
        self.region.log.clone()
    }

    /// The region with the procedural scenes' solids in it: what bodies and rays meet.
    pub fn combined(&mut self) -> Combined<'_, Composed<Atlas<Wasm>, Arc<ComposedLog>>> {
        Combined { region: &mut self.region, world: &self.scene }
    }

    /// Something to tell the player.
    pub fn say(&mut self, what: impl Into<String>) {
        self.changes.said.push(what.into());
    }

    /// Carried bulk materials for `player` (empty if none).
    pub fn inventory(&self, player: &str) -> Inventory {
        self.inventories.get(player).copied().unwrap_or_default()
    }

    /// Total carried bulk material mass (kg) for `player`.
    pub fn inventory_mass_kg(&self, player: &str) -> f32 {
        self.inventories.get(player).map_or(0.0, Inventory::total_mass_kg)
    }

    /// Whether material is counted: in `world` mode, where the rule book's `economy` is on.
    pub fn counts_material(&self) -> bool {
        self.counts_material_in(self.mode)
    }

    /// Whether material is counted in `mode`.
    pub fn counts_material_in(&self, mode: WorldMode) -> bool {
        mode == WorldMode::World && self.rules.economy
    }

    /// The mode `player` builds in between `lo` and `hi` (`WORLD_PLAN.md`, V: mode per tile): the
    /// tile's own if its owners set one, `player` is one of them or given a role there, and it all
    /// lies in that tile; else the world's.
    pub fn mode_at(&self, player: &str, lo: [f32; 3], hi: [f32; 3]) -> WorldMode {
        let tile = crate::rules::tile_of_point(lo);
        if tile != crate::rules::tile_of_point(hi) {
            return self.mode;
        }
        self.rules.area_policy(tile).and_then(|a| a.mode_for(player)).unwrap_or(self.mode)
    }

    /// The mode `player` builds in at `at`.
    pub fn mode_where(&self, player: &str, at: [f32; 3]) -> WorldMode {
        self.mode_at(player, at, at)
    }

    /// Extra carried pack mass counted toward carry limits & speed (`0.0` unless material is counted).
    /// No one has a hill on their back: of what they dug or quarried, what is more than they could
    /// carry with a hand still free lies where they had it from, theirs to build with all the same.
    pub fn carried_pack_kg(&self, player: &str) -> f32 {
        if !self.counts_material() {
            return 0.0;
        }
        let size = self.players.get(player).map_or(crate::SIZES[1].1, |b| b.size);
        self.inventory_mass_kg(player).least(PACKED * self.player_strength_kg(player, size))
    }

    /// Movement speed multiplier in `[0.35..=1.0]` accounting for both any held object and carried
    /// bulk materials in `world` mode (`WORLD_PLAN.md`, phase H & L).
    pub fn carry_speed_factor(&self, player: &str, player_size: f32) -> f32 {
        let obj_kg = self.held.get(player).and_then(|h| self.carry_physics(h.id)).map_or(0.0, |p| p.world_mass_kg);
        let total = obj_kg + self.carried_pack_kg(player);
        if total <= 0.0 {
            return 1.0;
        }
        let max_m = self.player_strength_kg(player, player_size).most(1e-9);
        if total <= max_m {
            1.0 - 0.36 * (total / max_m).clamp(0.0, 1.0)
        } else {
            let over = ((total - max_m) / max_m).clamp(0.0, 1.0);
            (0.64 - 0.29 * over).most(0.35)
        }
    }

    /// Whether `player` at `player_size` can still hold whatever object they are currently carrying
    /// (counting their carried material pack in `world` mode and active character strength).
    pub fn can_still_hold(&self, player: &str, player_size: f32) -> bool {
        let Some(held) = self.held.get(player) else { return true };
        let Some(phys) = self.carry_physics(held.id) else { return false };
        let is_sdf = self.find(held.id).is_some_and(|pl| self.is_sdf_element(pl));
        let max_m = self.player_strength_kg(player, player_size);
        check_carry_with_strength(&phys, is_sdf, player_size, max_m, self.carried_pack_kg(player)).is_allowed()
    }

    /// Default tool for the world's current mode (`Hands` in `world`, `All` in `workshop`).
    pub fn default_tool(&self) -> Tool {
        self.mode.default_tool()
    }

    /// Next tool to cycle to for the mode `player` builds in at `at` (so `play` never inspects `Tool`
    /// variants).
    pub fn next_tool(&self, player: &str, at: [f32; 3], cur: Tool) -> Tool {
        let tools = self.mode_where(player, at).tools();
        let i = tools.iter().position(|&t| t == cur).map_or(0, |p| (p + 1) % tools.len());
        tools[i]
    }

    /// `kg` of `mat` put into the pack of `who`, from nowhere: for a trial of what it would take.
    pub(crate) fn stock(&mut self, who: &str, mat: Material, kg: f32) {
        if kg > 0.0 {
            self.inventories.entry(who.to_string()).or_default().add(mat, kg);
        }
    }

    pub(super) fn record_inventory(&mut self, player: &str, mat: Material, delta_kg: f32) {
        if !delta_kg.is_finite() || delta_kg == 0.0 {
            return;
        }
        let inv = self.inventories.entry(player.to_string()).or_default();
        let before = inv.get(mat);
        inv.apply_delta(mat, delta_kg);
        // What was actually applied (a debit is clamped at empty), so undo gives back no more.
        let applied = inv.get(mat) - before;
        if inv.is_empty() {
            self.inventories.remove(player);
        }
        if applied != 0.0 {
            self.inv_journal.push((player.to_string(), mat, applied));
        }
    }

    pub(super) fn take_inv_journal(&mut self) -> Vec<(String, Material, f32)> {
        std::mem::take(&mut self.inv_journal)
    }

    pub(super) fn revert_inventory(&mut self, deltas: &[(String, Material, f32)], redo: bool) {
        let iter: Box<dyn Iterator<Item = &(String, Material, f32)>> =
            if redo { Box::new(deltas.iter()) } else { Box::new(deltas.iter().rev()) };
        for (player, mat, delta) in iter {
            let signed = if redo { *delta } else { -*delta };
            let inv = self.inventories.entry(player.clone()).or_default();
            inv.apply_delta(*mat, signed);
            if inv.is_empty() {
                self.inventories.remove(player);
            }
        }
    }

    /// The solid scene elements that `edit` (or `target_id`) overlaps (`NearSolid`): whole-brush
    /// tool checks and material yields see the unpromoted ones' exact solids and materials without
    /// promoting them, and every one's planks and rails however thin, carved or not.
    pub(super) fn solids_near(&mut self, edit: &Edit, target_id: Option<u32>) -> Vec<crate::physics::NearSolid> {
        let (elo, ehi) = edit.influence_bounds();
        let mut ids = self.scene.solid_placed_overlapping(elo, ehi);
        // Promoted ones are solid in the SDF layer, not the scene's.
        for e in self.sdf_entries_near(elo, ehi, None) {
            if e.placed.is_promoted() && !ids.contains(&e.placed.id) {
                ids.push(e.placed.id);
            }
        }
        if let Some(id) = target_id
            && !ids.contains(&id)
        {
            ids.push(id);
        }
        ids.sort_unstable();
        let mut out = Vec::new();
        for id in ids {
            let Some(pl) = self.find(id).cloned() else { continue };
            if self.is_sdf_element(&pl) {
                continue;
            }
            let Ok(Some(sdf)) = self.catalog.mesh_sdf_of(&pl) else { continue };
            // What carves it now: its own strokes and the terrain's since it was promoted.
            let edits = if pl.is_promoted() { self.carving_of(&pl).map_or_else(|| pl.local_edits.clone(), |c| c.edits) } else { Vec::new() };
            out.push(crate::physics::NearSolid { id, tf: pl.transform(), sdf, edits, promoted: pl.is_promoted() });
            for (_, (tf, sdf, edits, _)) in self.part_brushes(id, edit) {
                out.push(crate::physics::NearSolid { id, tf, sdf, edits, promoted: false });
            }
        }
        out
    }

    /// What a stroke on the scene element `id` alone is checked against: where it stands, its exact
    /// solid, the edits recorded on it (`local_edits`: what a save can check again) and all that
    /// carves it now (`carving_of`: those and the terrain's carves into it since it was promoted).
    pub(super) fn element_brush(&mut self, id: u32) -> Option<ElementBrush> {
        let pl = self.find(id)?.clone();
        if self.is_sdf_element(&pl) {
            return None;
        }
        let sdf = self.catalog.mesh_sdf_of(&pl).ok().flatten()?;
        let carving = self.carving_of(&pl).map_or_else(|| pl.local_edits.clone(), |c| c.edits);
        Some((pl.transform(), sdf, pl.local_edits.clone(), carving))
    }

    /// The element `id`, if it is in the world: found by halving, as `placed` is kept in order of id
    /// (`spawn_layer_for`).
    pub fn find(&self, id: u32) -> Option<&PlacedElement> {
        self.index_of(id).map(|i| &self.placed[i])
    }

    pub(super) fn index_of(&self, id: u32) -> Option<usize> {
        self.placed.binary_search_by_key(&id, |e| e.id).ok()
    }

    /// What the element `id` calls itself, or `#id`.
    pub fn element_name(&self, id: u32) -> String {
        self.find(id).and_then(|pl| Some(self.catalog.get(&pl.module)?.name_for(&pl.params))).unwrap_or_else(|| format!("#{id}"))
    }

    /// Whether `pl` is an SDF landform element (rather than a procedural scene).
    pub fn is_sdf_element(&self, pl: &PlacedElement) -> bool {
        self.catalog.get(&pl.module).is_some_and(|c| c.is_sdf())
    }

    pub fn physics_of(&self, id: u32) -> Option<ObjectPhysics> {
        let mut p = self.runtime.physics_of(id)?;
        // What has burnt of it weighs nothing.
        if let Some(c) = self.conditions.get(id).filter(|c| c.burnt > 0) {
            p.world_mass_kg = (p.world_mass_kg - c.burnt as f32 * 1e-6).most(0.05 * p.world_mass_kg);
        }
        Some(p)
    }

    pub fn alloc_id(&mut self) -> u32 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// The bounds of `pl` in the SDF layer, if it is there (an SDF element, or a promoted one, grown
    /// by what was added to it).
    pub fn sdf_bounds_of(&self, pl: &PlacedElement) -> Option<ElementBounds> {
        if let Some(el) = self.catalog.get(&pl.module)
            && let Some(bounds) = el.sdf_bounds_for(&pl.params)
        {
            return Some(bounds);
        }
        if pl.is_promoted()
            && let Some(mesh_sdf) = self.catalog.cached_mesh_sdf_of(pl)
        {
            return Some(promoted_bounds(pl, mesh_sdf.bounds()));
        }
        None
    }

    /// The placed SDF element (native, or carved: promoted) that is the first thing of the SDF a viewer
    /// `size` tall sees from `from` along `dir`, and how far off: whose own the surface is, not whose
    /// box is met first, which the pieces of a tree that came apart have in common (hand test, G43).
    pub fn raycast_placed_sdf(&mut self, from: [f64; 3], dir: [f32; 3], size: f32, far: f32) -> Option<(u32, f32)> {
        let from32 = from.map(|c| c as f32);
        // Asked only where there is one to be met.
        let meets = |pl: &PlacedElement| {
            let (lo, hi) = pl.transform().world_bounds(self.sdf_bounds_of(pl)?);
            ray_aabb(from32, dir, lo, hi, far)
        };
        self.placed.iter().find_map(meets)?;
        let mut marked = Marked { skip: &[], water: true, who: Vec::new() };
        let mut out = Vec::new();
        let hit = crate::body::look_with(from, dir, size, far, false, &mut |p| {
            self.region.sample_marked(&[p], size, &mut out, &mut marked)?;
            Ok(out[0])
        });
        let hit = hit.ok().flatten()?;
        let who = *marked.who.first().filter(|&&id| id != NO_ELEMENT)?;
        let d = [0, 1, 2].map(|k| (hit[k] - from[k]) as f32);
        Some((who, crate::math::dot3(d, d).sqrt()))
    }

    /// Where `el` is put by one `size` tall who aims from `from` along `dir`, up to `far` off, and the way
    /// out of what is there. What is rooted stands on the floor of the water it is aimed at, where its
    /// foot is wet; all else on the water (hand test, G51).
    pub fn aimed_for(&mut self, el: &crate::compose::CompiledElement, from: [f64; 3], dir: [f32; 3], size: f32, far: f32) -> Option<([f64; 3], [f32; 3])> {
        let mut all = self.combined();
        let look = if el.rooted { crate::body::look_through } else { crate::body::look };
        let hit = look(&mut all, from, dir, size, far).ok().flatten()?;
        let normal = crate::edit::surface_normal(&mut all, hit, size).unwrap_or([0.0, 1.0, 0.0]);
        Some((hit, normal))
    }

    /// The SDF as it is (the edits, water and every placed SDF element not carried or falling), but
    /// for the elements `left_out`: a new snapshot, under a revision of its own.
    pub(super) fn composed_without(&mut self, left_out: &[u32]) -> Arc<ComposedLog> {
        self.composed_as(self.edits.clone(), left_out, None)
    }

    /// `composed_without`, of the strokes `edits` and with `added` (an element not yet placed) laid
    /// last: the field as a change would leave it, asked before it is made.
    pub(super) fn composed_as(&mut self, edits: Arc<EditLog>, left_out: &[u32], added: Option<&PlacedElement>) -> Arc<ComposedLog> {
        let mut exclude: Vec<u32> = self.falling.iter().map(|f| f.id).collect();
        exclude.extend(self.held_ids());
        exclude.extend_from_slice(left_out);
        self.composed_revision += 1;
        let mut sdf_elements = Vec::new();
        let mut placed = self.placed.clone();
        placed.extend(added.cloned());
        for pl in &placed {
            if exclude.contains(&pl.id) {
                continue;
            }
            if let Ok(compiled) = self.catalog.get_or_load(&pl.module) {
                if let Some(bounds) = compiled.sdf_bounds_for(&pl.params) {
                    sdf_elements.push(SdfElementEntry::new(pl.clone(), compiled.compiled.clone(), bounds).with_scatter(compiled.scatter.clone()));
                } else if pl.is_promoted()
                    && let Ok(Some(mesh_sdf)) = self.catalog.mesh_sdf_of(pl)
                {
                    let local = self.local_log(pl, &mesh_sdf);
                    sdf_elements.push(SdfElementEntry::from_promoted_mesh_with(pl.clone(), mesh_sdf, local));
                }
            }
        }
        Arc::new(ComposedLog::new_with_water(edits, sdf_elements, self.water.clone(), self.composed_revision))
    }

    /// The promoted element `pl`'s own edits as a log, kept by element: moving on, the edits since
    /// are added (the log is not made again from all of them at every commit); otherwise (an undo,
    /// another solid) made again.
    ///
    /// Not baked: baked as the terrain's are (`EditLog::rebaked` on its solid), the piece of an oak
    /// a tiny had dug 192 strokes into stopped for 22 s at the bake, its bricks a twentieth of the
    /// tiny (`WORLD_PLAN.md`, phase J, step 3).
    pub(super) fn local_log(&mut self, pl: &PlacedElement, mesh: &Arc<MeshSdf>) -> Arc<EditLog> {
        let edits = &pl.local_edits;
        let log = match self.local_logs.get(&pl.id) {
            Some((m, log)) if Arc::ptr_eq(m, mesh) && log.len() <= edits.len() && log.edits() == &edits[..log.len()] => {
                if log.len() == edits.len() {
                    return log.clone();
                }
                let mut next = (**log).clone();
                for e in &edits[log.len()..] {
                    if next.push(*e).is_err() {
                        return Arc::new(EditLog::from_edits(edits.clone()).unwrap_or_default());
                    }
                }
                next
            }
            _ => match EditLog::from_edits(edits.clone()) {
                Ok(log) => log,
                Err(_) => return Arc::new(EditLog::default()),
            },
        };
        let log = Arc::new(log);
        self.local_logs.insert(pl.id, (mesh.clone(), log.clone()));
        log
    }

    /// A new SDF snapshot from the edits, water and every placed SDF element not carried or falling,
    /// given to the region here and, with the chunks `inv` makes stale, to the window.
    pub fn commit(&mut self, inv: Invalidation) {
        let _span = info_span!("commit").entered();
        let inv = self.bake_edits(inv);
        self.water_changed(&inv);
        let composed = self.composed_without(&[]);
        self.region.log = composed.clone();
        self.region.prune_instances();
        self.alone_instances.keep_to(&composed);
        self.changes.composed.push((composed, inv));
        let carved: Vec<u32> = self.placed.iter().filter(|pl| pl.is_promoted() || self.runtime.is_carved(pl.id)).map(|pl| pl.id).collect();
        for id in carved {
            self.sync_carving(id);
        }
    }

    /// The edits baked as their count says (`EditLog::bake_target`; `WORLD_PLAN.md`, phase J): once
    /// committed, a world's edits are baked so whether it was played, replayed, opened or undone
    /// to. Where that changed what they give is made stale too.
    fn bake_edits(&mut self, inv: Invalidation) -> Invalidation {
        let _span = info_span!("bake").entered();
        let area = &mut self.region.region;
        match self.edits.rebaked(&mut |pts, size, out| crate::Region::sample(area, pts, size, out)) {
            Ok(Some((log, changed))) => {
                self.edits = Arc::new(log);
                match inv {
                    Invalidation::All => Invalidation::All,
                    Invalidation::Some { mut edits, bounds, water } => {
                        // Each changed box stands for an edit of its bounds: what it makes stale.
                        for (lo, hi) in changed {
                            let half = [0, 1, 2].map(|a| (0.5 * (hi[a] - lo[a])).most(1e-4));
                            let centre = [0, 1, 2].map(|a| 0.5 * (lo[a] + hi[a]));
                            edits.push(Edit::carve(Shape::Box { half, round: 0.0 }, centre, 0.0, None, 1.0));
                        }
                        Invalidation::Some { edits, bounds, water }
                    }
                }
            }
            Ok(None) => inv,
            Err(e) => {
                self.changes.said.push(format!("baking the edits failed: {e:#}"));
                inv
            }
        }
    }

    /// What the promoted element `pl` is carved by, in its frame: its own edits, then the terrain's
    /// carves since it was promoted that reach where it is (as `Composed` applies them to it).
    pub fn carving_of(&mut self, pl: &PlacedElement) -> Option<Carving> {
        if !pl.is_promoted() || self.is_sdf_element(pl) {
            return None;
        }
        let edits = self.edits_shaping(pl);
        if pl.has_scoped_clips() {
            let sdf = self.catalog.mesh_sdf_of(pl).ok().flatten()?;
            let mut key_params = pl.params.clone();
            for (c, &lim) in pl.clips.iter().zip(&pl.clip_limits) {
                key_params.extend_from_slice(&c.normal);
                key_params.push(c.offset);
                key_params.push(lim as f32);
            }
            return Some(Carving { source: Carving::source_of(&pl.module, pl.seed, &key_params), sdf, clips: Vec::new(), edits });
        }
        // Drawn from its module's uncut solid and its cut planes, so a piece shares its original's
        // bricks (`carved::Carving::clips`).
        let sdf = self.catalog.get_or_build_mesh_sdf(&pl.module, pl.seed, &pl.params, &[]).ok().flatten()?;
        Some(Carving { source: Carving::source_of(&pl.module, pl.seed, &pl.params), sdf, clips: pl.clips.clone(), edits })
    }

    /// The ground's carves from the `from`th on that shape what stands in the box `about`, alone: one
    /// that takes only some materials reached it only if its solid there is of those (else it leaves
    /// it alone, `kept_from_next`), so it cuts that as any does.
    pub(super) fn carves_since(&self, from: usize, about: &shared::Box3) -> Vec<Edit> {
        let (blo, bhi) = about;
        self.edits.edits()[from.min(self.edits.len())..]
            .iter()
            .filter(|e| {
                let (lo, hi) = e.influence_bounds();
                e.op == Op::Carve && (e.only.is_none() || (0..3).all(|a| hi[a] >= blo[a] && lo[a] <= bhi[a]))
            })
            .map(|e| Edit { only: None, ..*e })
            .collect()
    }

    /// The edits that shape the promoted `pl`, in its own frame and in order: its own, then the
    /// terrain's carves since it was promoted that reach it.
    pub(super) fn edits_shaping(&self, pl: &PlacedElement) -> Vec<Edit> {
        self.edits_shaping_in(pl, self.sdf_bounds_of(pl))
    }

    /// `edits_shaping` as if `pl`'s solid had the bounds `own` (a revision not yet installed).
    pub(super) fn edits_shaping_in(&self, pl: &PlacedElement, own: Option<ElementBounds>) -> Vec<Edit> {
        // Its own edits, but for the carves that no longer reach it: a piece of a cut keeps all its
        // original's, and those on the other piece change nothing it draws (`WORLD_PLAN.md`,
        // phase J, step 2). Adds are kept: they may make it larger.
        let mut edits: Vec<Edit> = match own {
            Some(b) => pl
                .local_edits
                .iter()
                .filter(|e| {
                    let (lo, hi) = e.influence_bounds();
                    e.op != Op::Carve || (0..3).all(|a| hi[a] >= b.lo[a] - b.blend && lo[a] <= b.hi[a] + b.blend)
                })
                .copied()
                .collect(),
            None => pl.local_edits.clone(),
        };
        if let Some(bounds) = own {
            let tf = pl.transform();
            let (blo, bhi) = tf.world_bounds(bounds);
            for e in &self.edits.edits()[pl.sdf_after_edits().min(self.edits.len())..] {
                let (lo, hi) = e.influence_bounds();
                if e.op == Op::Carve
                    && (0..3).all(|a| hi[a] >= blo[a] && lo[a] <= bhi[a])
                    && !e.spare.is_some_and(|sp| sp.holds_grown(blo, bhi, e.blend))
                {
                    edits.push(world_edit_to_local(e, tf));
                }
            }
        }
        edits
    }

    /// Draws the element `id` as it is now carved (its layer made again if that changed).
    pub(super) fn sync_carving(&mut self, id: u32) {
        let Some(pl) = self.find(id).cloned() else { return };
        let carving = self.carving_of(&pl);
        if let Some(scene) = self.runtime.set_carving(&pl, carving, &mut self.scene) {
            self.changes.layers.push(LayerChange::Spawn { owner: id, scene });
        }
        // If carving removed a seat or control someone still held, end it cleanly.
        let valid_seats = self.runtime.affordances_of(id).map_or(0, |a| a.seats.len());
        let valid_controls = self.runtime.affordances_of(id).map_or(0, |a| a.controls.len());
        let it = Node::Element(id);
        let stale: Vec<Relation> = self
            .graph
            .to_node(crate::graph::Kind::SeatedIn, &it)
            .filter(|r| !matches!(r.data, crate::graph::Data::Seat(k) if (k as usize) < valid_seats))
            .chain(
                self.graph
                    .to_node(crate::graph::Kind::Works, &it)
                    .filter(|r| !matches!(r.data, crate::graph::Data::Control(k) if (k as usize) < valid_controls)),
            )
            .collect();
        for r in stale {
            self.unrelate(&r);
        }
    }

    /// Promoted elements keep a solid proxy (in collisions) for viewers far larger than they are.
    pub fn sync_viewer_size(&mut self, viewer_size: f32) {
        self.viewer_size = viewer_size;
        self.runtime.sync_macro_proxies(viewer_size, &mut self.scene);
    }

    /// Spawns `pl`'s runtime and scene layer, adds it to the placed elements in order of id (no SDF
    /// commit).
    fn spawn_layer_for(&mut self, pl: PlacedElement) -> Result<Arc<crate::compose::CompiledElement>> {
        let compiled = self.catalog.get_or_load(&pl.module)?;
        // The kinds of relation it declares, declared (phase O): refused if declared otherwise.
        self.declare_kinds(&compiled.kinds)?;
        let mesh_sdf = if pl.is_promoted() || !pl.clips.is_empty() || !pl.local_edits.is_empty() {
            self.catalog.mesh_sdf_of(&pl)?
        } else {
            None
        };
        let carving = self.carving_of(&pl);
        let scene = self.runtime.spawn_carved_with(pl.clone(), &compiled, &mut self.scene, self.viewer_size, carving, mesh_sdf)?;
        self.changes.layers.push(LayerChange::Spawn { owner: pl.id, scene });
        // In order of id, so a world undone to where it was saves as it did.
        let at = self.placed.partition_point(|e| e.id < pl.id);
        let id = pl.id;
        self.placed.insert(at, pl);
        self.show_life(id);
        // Made again, it is told the relations it is in.
        self.show_relations_to(id);
        Ok(compiled)
    }

    /// Places `pl` (its id already allocated): spawned, in the SDF if it is an SDF element or
    /// promoted, settled on water if it floats; `body`, if given, lifted out of it. Its name.
    pub fn spawn_placed(&mut self, pl: PlacedElement, body: Option<&mut Body>) -> Result<String> {
        self.spawn_placed_inner(pl, body, Begins::Anew)
    }

    /// Places a newly partitioned fragment without running `initial` (its lifecycle classification
    /// belongs to `partition_element`).
    pub(super) fn spawn_placed_fragment(&mut self, pl: PlacedElement, body: Option<&mut Body>) -> Result<String> {
        self.spawn_placed_inner(pl, body, Begins::Not)
    }

    /// Places `pl` with the life it is born with (`births`).
    pub(super) fn spawn_with_life(&mut self, pl: PlacedElement, life: lives::Record) -> Result<String> {
        self.spawn_placed_inner(pl, None, Begins::With(Box::new(life)))
    }

    fn spawn_placed_inner(&mut self, mut pl: PlacedElement, body: Option<&mut Body>, begins: Begins) -> Result<String> {
        let _span = info_span!("spawn_placed", id = pl.id).entered();
        let record = match begins {
            Begins::Anew => self.start_life(&mut pl)?,
            Begins::With(life) => Some(*life),
            Begins::Not => None,
        };
        let compiled = self.spawn_layer_for(pl.clone())?;
        if let Some(record) = record {
            self.history.dormant.remove(&pl.id);
            self.commit_life(pl.id, record);
        }
        if let Some(c) = self.history.gone_conditions.take(pl.id) {
            self.conditions.set(pl.id, c);
        }
        self.dirty = true;
        let sdf_bounds = compiled.sdf_bounds_for(&pl.params).or_else(|| if pl.is_promoted() { self.sdf_bounds_of(&pl) } else { None });
        let max_lift = if let Some(bounds) = sdf_bounds {
            self.commit(Invalidation::element(pl.transform(), bounds));
            let (_, hi) = pl.transform().world_influence_bounds(bounds);
            body.as_ref().map(|b| (hi[1] as f64 - b.feet[1]).most(0.0) + b.size as f64 * 2.0)
        } else {
            // A boat floats, a stone sinks; a body of parts settles as its own physics says.
            let _ = self.settle_buoyancy_for(pl.id, 0.0);
            self.settle_vehicle(pl.id);
            body.as_ref().map(|b| (pl.scale * 3.0) as f64 + b.size as f64)
        };
        if let (Some(body), Some(lift)) = (body, max_lift) {
            let _ = body.surface_from_solid(&mut self.combined(), lift);
        }
        Ok(compiled.name.clone())
    }

    /// Takes the element `id` out of the world.
    pub fn remove_placed(&mut self, id: u32) -> Option<PlacedElement> {
        let _span = info_span!("remove_placed", id).entered();
        self.forget_motion(id);
        self.held.retain(|_, h| h.id != id);
        self.held.values_mut().for_each(|h| h.with.retain(|e| *e != id));
        let idx = self.index_of(id)?;
        // Gone, no one sits in it or works it (phase M).
        self.unseat_from(id);
        let removed = self.placed.remove(idx);
        self.wakes.remove(id);
        if let Some(record) = self.lives.records.remove(&id) {
            self.history.dormant.insert(id, record);
        }
        if let Some(c) = self.conditions.take(id) {
            self.history.gone_conditions.set(id, c);
        }
        let sdf_bounds = self.sdf_bounds_of(&removed);
        self.runtime.remove(id, &mut self.scene);
        self.changes.layers.push(LayerChange::Despawn { owner: id });
        self.dirty = true;
        if let Some(bounds) = sdf_bounds {
            self.commit(Invalidation::element(removed.transform(), bounds));
        }
        Some(removed)
    }

    /// Forgets `id` falling, floating or piloted.
    fn forget_motion(&mut self, id: u32) {
        self.forget_vehicle(id);
        self.falling.retain(|f| f.id != id);
        self.floating.remove(&id);
        self.shown.remove(&id);
        self.piloting.retain(|_, p| *p != id);
    }

    /// Moves the element `id` to `tf`, its scene made again there and (unless it is falling) its SDF
    /// committed where it was and is; `body`, if given, lifted out of it.
    pub fn relocate_placed(&mut self, id: u32, tf: PlacementTransform, body: Option<&mut Body>) -> bool {
        let Some(pos) = self.index_of(id) else { return false };
        let old_tf = self.placed[pos].transform();
        let old_bounds = self.sdf_bounds_of(&self.placed[pos]);
        self.placed[pos].set_transform(tf);
        if old_tf != tf {
            self.check_immersion(id);
        }
        self.shown.remove(&id);
        let scale = self.placed[pos].scale;
        let mid_fall = self.falling.iter().any(|f| f.id == id);
        if let Some(scene) = self.runtime.relocate(id, tf, &mut self.scene) {
            self.changes.layers.push(LayerChange::Spawn { owner: id, scene });
        }
        if !mid_fall && let Some(bounds) = old_bounds {
            self.commit(Invalidation::Some { edits: Vec::new(), bounds: vec![(old_tf, bounds), (tf, bounds)], water: None });
        }
        self.dirty = true;
        if let Some(body) = body {
            let max_lift = (scale * 3.0) as f64 + body.size as f64;
            let _ = body.surface_from_solid(&mut self.combined(), max_lift);
        }
        true
    }

    /// Moves the element `id` to `tf` without making its meshes again (bobbing, sailing, falling).
    pub fn relocate_placed_fast(&mut self, id: u32, tf: PlacementTransform) -> bool {
        let Some(pos) = self.index_of(id) else { return false };
        let old_tf = self.placed[pos].transform();
        self.placed[pos].set_transform(tf);
        if old_tf != tf {
            self.check_immersion(id);
        }
        self.shown.remove(&id);
        if self.runtime.relocate_fast(id, tf, &mut self.scene) {
            self.changes.layers.push(LayerChange::Moved { owner: id, from: old_tf, to: tf, ticked: false });
            true
        } else {
            self.relocate_placed(id, tf, None)
        }
    }

    /// Promotes or demotes the element `id` (`Some(edit index)` / `None`), its layer made again
    /// (carved as it now is).
    pub fn set_promoted(&mut self, id: u32, state: Option<usize>) {
        let _span = info_span!("promote", id).entered();
        if let Some(pos) = self.index_of(id) {
            self.placed[pos].promoted = state;
        }
        let was_carved = self.runtime.is_carved(id);
        let Some(scene) = self.runtime.set_promoted(id, state, &mut self.scene) else { return };
        let Some(pl) = self.find(id).cloned() else { return };
        let carving = self.carving_of(&pl);
        match self.runtime.set_carving(&pl, carving, &mut self.scene) {
            Some(scene) => self.changes.layers.push(LayerChange::Spawn { owner: id, scene }),
            None if was_carved => self.changes.layers.push(LayerChange::Spawn { owner: id, scene }),
            None => {}
        }
    }

    /// Sets promotion on several elements (for undo and redo): their bounds, for invalidation.
    pub fn set_elements_promoted(&mut self, ids: &[(u32, Option<usize>)]) -> Vec<(PlacementTransform, ElementBounds)> {
        let mut bounds_list = Vec::new();
        for &(id, next_state) in ids {
            let Some(pos) = self.index_of(id) else { continue };
            let pl = self.placed[pos].clone();
            if let Ok(Some(mesh_sdf)) = self.catalog.mesh_sdf_of(&pl) {
                bounds_list.push((pl.transform(), mesh_sdf.bounds()));
            }
            self.set_promoted(id, next_state);
        }
        bounds_list
    }

    /// Promotes every solid scene element `edit` reaches (and `aimed`, but none of `left`), before it is applied at
    /// `edit_idx`, so the carve cuts them: their ids, bounds, and names.
    pub fn promote_overlapping_scene_elements(
        &mut self,
        edit: &Edit,
        aimed: Option<u32>,
        left: &[u32],
        edit_idx: usize,
    ) -> Promoted {
        let _span = info_span!("promote").entered();
        let (elo, ehi) = edit.influence_bounds();
        let mut candidates = self.scene.solid_placed_overlapping(elo, ehi);
        candidates.retain(|id| !left.contains(id));
        if let Some(owner) = aimed
            && !candidates.contains(&owner)
        {
            candidates.push(owner);
        }
        let (mut promoted, mut bounds_list, mut names) = (Vec::new(), Vec::new(), Vec::new());
        // An element with no solid triangle of its body within this reach is only overlapped by its
        // box (e.g. a fallen tree's boughs behind a stump), or reached at a part its script moves,
        // which is carved on its own (`part_strokes`).
        let reach = parts::brush_reach(edit);
        for id in candidates {
            // An element wholly inside the box this stroke spares is not touched by it, and must
            // not be promoted into voxels (`WORLD_PLAN.md`, V: a brush beside a tiny's reserve).
            if let Some(sp) = edit.spare
                && self.world_box(id).is_some_and(|(blo, bhi)| sp.holds_grown(blo, bhi, edit.blend))
            {
                continue;
            }
            // A floating boat, or a body of parts, is not turned to voxels by sculpting beside it.
            if (self.floating.contains_key(&id) || self.is_vehicle(id)) && aimed != Some(id) {
                continue;
            }
            let near = self.scene.distance_to_body_of(id, edit.center, reach).is_some();
            if !near && (aimed != Some(id) || !self.part_brushes(id, edit).is_empty()) {
                continue;
            }
            let Some(pos) = self.index_of(id) else { continue };
            if self.placed[pos].is_promoted() {
                continue;
            }
            let pl = self.placed[pos].clone();
            let Ok(compiled) = self.catalog.get_or_load(&pl.module) else { continue };
            if compiled.is_sdf() {
                continue;
            }
            let Ok(Some(mesh_sdf)) = self.catalog.mesh_sdf_of(&pl) else { continue };
            self.set_promoted(id, Some(edit_idx));
            promoted.push((id, edit_idx));
            bounds_list.push((pl.transform(), mesh_sdf.bounds()));
            names.push(compiled.name.clone());
        }
        (promoted, bounds_list, names)
    }

    /// What `player` carries, if anything.
    pub fn held_by(&self, player: &str) -> Option<Held> {
        self.held.get(player).cloned()
    }

    /// Whether anyone carries the element `id`.
    pub fn is_held(&self, id: u32) -> bool {
        self.held.values().any(|h| h.has(id))
    }

    /// Every element carried, by anyone (in order of who carries it).
    pub fn held_ids(&self) -> Vec<u32> {
        self.held.values().flat_map(Held::all).collect()
    }

    /// `player` picks the element `id` up, with all that is fastened to it: out of collisions, its
    /// layer away, out of the SDF.
    pub fn take_held(&mut self, player: &str, id: u32) {
        let Some(from) = self.find(id).map(|pl| pl.transform()) else { return };
        let with = self.goes_along(id);
        let hands = self.hands_of(player, self.players.get(player).map_or(crate::math::PERSON_HEIGHT, |b| b.size));
        let hold = self.hold_with(&hands, id);
        let falling = self.unsettled.as_ref().is_some_and(|p| std::iter::once(&id).chain(&with).any(|e| p.unsteady.contains(e)));
        self.lift_out(id);
        self.held.insert(player.to_string(), Held { id, from, falling, shaken: false, with: Vec::new(), hold });
        self.hold_along(player, &with);
        // It feels at once that it was taken out of the water.
        self.check_immersion(id);
    }

    /// The elements `ids` in `player`'s hands too, fastened to what they hold.
    pub(super) fn hold_along(&mut self, player: &str, ids: &[u32]) {
        for &id in ids {
            self.lift_out(id);
        }
        if let Some(h) = self.held.get_mut(player) {
            h.with.extend(ids);
        }
        for &id in ids {
            self.check_immersion(id);
        }
    }

    /// The element `id` out of the world as it is carried: no one sits in it or works it (phase M),
    /// and it is no body the world steps.
    fn lift_out(&mut self, id: u32) {
        let Some(pl) = self.find(id).cloned() else { return };
        let sdf_bounds = self.sdf_bounds_of(&pl);
        self.runtime.set_held(id, true, &mut self.scene);
        self.changes.layers.push(LayerChange::Despawn { owner: id });
        self.unseat_from(id);
        self.forget_vehicle(id);
        self.floating.remove(&id);
        self.shown.remove(&id);
        self.piloting.retain(|_, p| *p != id);
        if let Some(bounds) = sdf_bounds {
            self.commit(Invalidation::element(pl.transform(), bounds));
        }
    }

    /// The element `id`, carried until now (`held` says so no more), in the world again at `tf`:
    /// back in collisions and the SDF, settled on water.
    pub(super) fn put_back_in(&mut self, id: u32, tf: PlacementTransform) {
        let Some(from) = self.find(id).map(|pl| pl.transform()) else { return };
        let sdf_bounds = self.find(id).and_then(|pl| self.sdf_bounds_of(pl));
        if let Some(pos) = self.index_of(id) {
            self.placed[pos].set_transform(tf);
            self.check_immersion(id);
        }
        let _ = self.runtime.relocate(id, tf, &mut self.scene);
        if let Some(scene) = self.runtime.set_held(id, false, &mut self.scene) {
            self.changes.layers.push(LayerChange::Spawn { owner: id, scene });
        }
        let _ = self.settle_buoyancy_for(id, 0.0);
        self.settle_vehicle(id);
        if let Some(bounds) = sdf_bounds {
            self.commit(Invalidation::Some { edits: Vec::new(), bounds: vec![(from, bounds), (tf, bounds)], water: None });
        }
        self.dirty = true;
    }

    /// Sets what `player` carries down at `tf`, and what is fastened to it as it was to that;
    /// the move recorded for undo if `undoable`; `body`, if given, lifted out of it.
    pub fn release_held(&mut self, player: &str, tf: PlacementTransform, undoable: bool, body: Option<&mut Body>) -> Option<u32> {
        let Held { id, from, with, .. } = self.held.remove(player)?;
        let scale = self.find(id).map_or(1.0, |pl| pl.scale);
        for e in std::iter::once(id).chain(with) {
            let Some(was) = self.find(e).map(|pl| pl.transform()) else { continue };
            let to = if e == id { tf } else if from == tf { was } else { hands::along(was, from, tf) };
            self.put_back_in(e, to);
            if undoable {
                self.history.push(WorldAction::RelocateElement { id: e, before: was, after: to, dropped: true });
            }
        }
        if let Some(body) = body {
            let max_lift = (scale * 3.0) as f64 + body.size as f64;
            let _ = body.surface_from_solid(&mut self.combined(), max_lift);
        }
        Some(id)
    }

    /// Shows the element `id` at `tf` (as it starts to fall: a carved one carved, as it lands).
    pub fn show_solid_at(&mut self, id: u32, tf: PlacementTransform) {
        if let Some(scene) = self.runtime.relocate(id, tf, &mut self.scene) {
            self.changes.layers.push(LayerChange::Spawn { owner: id, scene });
        }
    }

    /// Shows every fall under way where it ends (where the element already is).
    pub fn finish_all_falls(&mut self, body: Option<&mut Body>) {
        let pending = std::mem::take(&mut self.falling);
        for fall in pending {
            self.finish_fall(fall.id);
        }
        if let Some(body) = body {
            let max_lift = body.size as f64 * 3.0;
            let _ = body.surface_from_solid(&mut self.combined(), max_lift);
        }
    }

    /// The element `id`, no longer shown falling, shown (and in the SDF) where it is.
    fn finish_fall(&mut self, id: u32) {
        let Some(pl) = self.find(id).cloned() else { return };
        let old = self.sdf_bounds_of(&pl);
        self.shown.remove(&id);
        if let Some(scene) = self.runtime.put_record(&pl, &mut self.scene) {
            self.changes.layers.push(LayerChange::Spawn { owner: id, scene });
        }
        if let Some(bounds) = old {
            self.commit(Invalidation::element(pl.transform(), bounds));
        }
        self.dirty = true;
    }

    /// The element `pl.id` put where its record `pl` says, its layer with it and the record kept to
    /// the bit (moving it, `relocate_placed`, works its angle out again): nothing made again but
    /// its place, nor the SDF committed.
    pub(super) fn put_record(&mut self, pl: &PlacedElement) {
        let Some(i) = self.index_of(pl.id) else { return };
        let from = self.placed[i].transform();
        self.placed[i] = pl.clone();
        self.shown.remove(&pl.id);
        if let Some(scene) = self.runtime.put_record(pl, &mut self.scene)
            && from != pl.transform()
        {
            self.changes.layers.push(LayerChange::Spawn { owner: pl.id, scene });
        }
    }

    /// What is shown bobbing put at its rest, where it is, before an action meets it: so an action
    /// comes to the same whether a window shows the world or not. `show_bobbing` puts it back.
    fn lay_still(&mut self) -> BTreeMap<u32, (f32, PlacementTransform)> {
        let mut was = BTreeMap::new();
        for (id, y) in std::mem::take(&mut self.shown) {
            if let Some(pl) = self.find(id).cloned() {
                self.runtime.put_record(&pl, &mut self.scene);
                was.insert(id, (y, pl.transform()));
            }
        }
        was
    }

    /// What was shown bobbing before an action (`lay_still`), and is still floating where it was,
    /// shown as it was: nothing for a window to draw again.
    fn show_bobbing(&mut self, was: BTreeMap<u32, (f32, PlacementTransform)>) {
        for (id, (y, rest)) in was {
            let Some(pl) = self.find(id).filter(|pl| pl.transform() == rest && !pl.is_promoted()) else { continue };
            if self.is_held(id) || self.shown.contains_key(&id) || self.falling.iter().any(|f| f.id == id) {
                continue;
            }
            let mut tf = pl.transform();
            tf.pos[1] = y;
            if self.runtime.relocate_fast(id, tf, &mut self.scene) {
                self.shown.insert(id, y);
            }
        }
    }

    /// Carries the falls under way on by `dt` (shown only: nothing kept moves).
    pub fn tick_falling(&mut self, dt: f32, body: &mut Body) {
        if self.falling.is_empty() {
            return;
        }
        let mut updates = Vec::new();
        for fall in &mut self.falling {
            fall.elapsed += dt;
            let from = PlacementTransform::with_rot(fall.from_pos, fall.from_rot, fall.scale);
            updates.push((fall.id, from, fall.sample(), fall.elapsed >= fall.duration));
        }
        self.falling.retain(|f| f.elapsed < f.duration);
        for (id, from, tf, finished) in updates {
            if finished {
                self.finish_fall(id);
                let max_lift = body.size as f64 * 3.0;
                let _ = body.surface_from_solid(&mut self.combined(), max_lift);
            } else if self.runtime.relocate_fast(id, tf, &mut self.scene) {
                // Its layer was made where the fall began.
                self.changes.layers.push(LayerChange::Moved { owner: id, from, to: tf, ticked: false });
            }
        }
    }

    fn world_rev(&self) -> u64 {
        (self.edits.revision() << 32) ^ self.water.revision()
    }

    /// Archimedes buoyancy for the un-rooted scene element `id`: snapped to its waterline if it
    /// floats, to the bed if it sinks.
    pub fn settle_buoyancy_for(&mut self, id: u32, extra_load_kg: f32) -> Option<BuoyancyState> {
        let pos = self.index_of(id)?;
        let pl = self.placed[pos].clone();
        // Carved or a landform it does not float; a body of parts floats by its own physics.
        if pl.is_promoted() || self.is_sdf_element(&pl) || self.is_vehicle(id) {
            self.floating.remove(&id);
            return None;
        }
        // Rooted by its shape, it floats once its roots hold in nothing (a stump pulled up and
        // carried: kept from floating, it stood on the pond; played by hand, 2026-11-28).
        let phys = self.carry_physics(id)?;
        if phys.rooted {
            self.floating.remove(&id);
            return None;
        }
        let old_tf = pl.transform();
        let world_rev = self.world_rev();
        let mut buoy = compute_buoyancy(&phys, old_tf, &mut self.region, extra_load_kg).ok()?;
        // Water knows only the terrain: what rests on another element (a bridge over a channel, a
        // pier) is held up by it, and does not sink or float down through it. (Lifted off it by
        // water rising, it floats.)
        // Nor is it let down through what is above the water (a log let fall over the raft).
        if let BuoyancyState::Floating { target_y, water_y, .. } | BuoyancyState::Sinking { target_y, water_y, .. } = buoy
            && target_y < old_tf.pos[1]
            && (self.contacts_at(id, old_tf).iter().any(|n| matches!(n, Node::Element(_) | Node::Object(..))) || {
                let lowest = old_tf.pos[1] + phys.rotated_y_extents(old_tf.rot, old_tf.scale).0;
                lowest > water_y && self.blocked_going_to(id, old_tf.pos[1] - (lowest - water_y))
            })
        {
            buoy = BuoyancyState::Dry { floor_y: old_tf.pos[1] };
        }
        // Where the bottom or the bank is in its way, it is not afloat: it lies there, or falls.
        let mut aground = false;
        match &mut buoy {
            BuoyancyState::Floating { target_y, aground: shallow, bob_amplitude, water_y, bed_y, .. } => match self.how_afloat(id, old_tf, *target_y, *shallow) {
                Afloat::Free => {}
                // In hardly any, it just lies there.
                Afloat::Aground if *water_y - *bed_y < LEAST_DEPTH * old_tf.scale => buoy = BuoyancyState::Dry { floor_y: old_tf.pos[1] },
                Afloat::Aground => (aground, *target_y, *bob_amplitude) = (true, old_tf.pos[1], 0.0),
                Afloat::Not => {
                    self.pending.mend.insert(id);
                    self.pending.unsteady.insert(id);
                    buoy = BuoyancyState::Dry { floor_y: old_tf.pos[1] };
                }
            },
            // Lying on the bottom, it has sunk.
            BuoyancyState::Sinking { target_y, .. } if !self.contacts_at(id, old_tf).is_empty() => *target_y = old_tf.pos[1],
            _ => {}
        }
        match buoy {
            BuoyancyState::Floating { target_y, .. } | BuoyancyState::Sinking { target_y, .. } => {
                if buoy.is_floating() {
                    // Off the bottom, or on it, it rests on something else now.
                    if self.floating.get(&id).is_some_and(|c| c.aground) != aground {
                        self.pending.mend.insert(id);
                    }
                    self.floating.insert(id, CachedBuoyancy { state: buoy, aground, world_rev, rider_kg: extra_load_kg });
                } else {
                    self.floating.remove(&id);
                    self.piloting.retain(|_, p| *p != id);
                }
                let mut tf = old_tf;
                tf.pos[1] = target_y;
                if (tf.pos[1] - old_tf.pos[1]).abs() > 1e-4 {
                    self.relocate_placed_fast(id, tf);
                }
            }
            BuoyancyState::Dry { .. } => {
                self.floating.remove(&id);
                self.piloting.retain(|_, p| *p != id);
            }
        }
        Some(buoy)
    }

    /// Buoyancy again for every placed element (after water changed under them, or a load).
    pub fn refresh_all_buoyancy(&mut self) {
        let ids: Vec<u32> = self.placed.iter().map(|e| e.id).collect();
        for id in ids {
            let _ = self.settle_buoyancy_for(id, 0.0);
        }
    }

    /// Where the element `id` is as it is shown, bobbing about its rest: where who stands on it has
    /// been carried to (`animate`).
    pub fn bobbed(&self, id: u32) -> Option<PlacementTransform> {
        let mut tf = self.find(id)?.transform();
        if let Some(&y) = self.shown.get(&id) {
            tf.pos[1] = y;
        }
        Some(tf)
    }

    /// What is only shown, for `dt`: floating elements bobbing about their rest, a rider's weight
    /// pressing a boat down (or under), and `body` carried up and down with what it stands on. No
    /// saved transform moves.
    pub fn animate(&mut self, dt: f32, body: &mut Body) {
        self.animate_with_load(dt, body, body.mass_kg());
    }

    /// As `animate`, accounting for `player`'s active character and carried pack mass.
    pub fn animate_for(&mut self, player: &str, dt: f32, body: &mut Body) {
        let rider_kg = self.player_mass_kg(player, body.size) + self.carried_pack_kg(player);
        self.animate_with_load(dt, body, rider_kg);
    }

    fn animate_with_load(&mut self, dt: f32, body: &mut Body, rider_kg: f32) {
        let _span = info_span!("animate").entered();
        self.float_time += dt;
        let standing = self.scene.standing_on_placed(body.feet, body.size);
        let world_rev = self.world_rev();
        let mut ids: Vec<u32> = self.floating.keys().copied().collect();
        if let Some(sid) = standing
            && !ids.contains(&sid)
        {
            ids.push(sid);
        }
        for id in ids {
            if self.is_held(id) || self.falling.iter().any(|f| f.id == id) {
                continue;
            }
            let Some(pl) = self.find(id).cloned() else {
                self.floating.remove(&id);
                self.shown.remove(&id);
                continue;
            };
            if pl.is_promoted() || self.is_vehicle(id) {
                continue;
            }
            let Some(phys) = self.carry_physics(id) else { continue };
            if phys.rooted {
                continue;
            }
            let rest = pl.transform();
            let load = if standing == Some(id) { rider_kg } else { 0.0 };
            let buoy = match self.floating.get(&id).copied() {
                // Resting on something (the bottom, a bridge over water), a rider's weight does not
                // press it down through what holds it.
                None => Some(BuoyancyState::Dry { floor_y: rest.pos[1] }),
                Some(c) if c.aground => Some(BuoyancyState::Dry { floor_y: rest.pos[1] }),
                Some(c) if c.world_rev == world_rev && (c.rider_kg - load).abs() <= 1e-2 => Some(c.state),
                _ => compute_buoyancy(&phys, rest, &mut self.region, load).ok(),
            };
            let Some(buoy) = buoy else { continue };
            let (desired, rate) = match buoy {
                BuoyancyState::Floating { target_y, bob_amplitude, .. } => {
                    // Only what floats is kept so: showing it changes nothing the world knows.
                    if let Some(c) = self.floating.get_mut(&id) {
                        *c = CachedBuoyancy { state: buoy, aground: false, world_rev, rider_kg: load };
                    }
                    (target_y + math::sin(self.float_time * 2.2 + id as f32 * 1.13) * bob_amplitude, 6.0)
                }
                BuoyancyState::Sinking { target_y, .. } => (target_y, 4.0),
                BuoyancyState::Dry { .. } => (rest.pos[1], 6.0),
            };
            let shown = self.shown.get(&id).copied().unwrap_or(rest.pos[1]);
            let next = shown + (desired - shown) * (dt * rate).least(1.0);
            if (next - shown).abs() <= 1e-5 {
                continue;
            }
            let mut tf = rest;
            tf.pos[1] = next;
            if self.runtime.relocate_fast(id, tf, &mut self.scene) {
                self.changes.layers.push(LayerChange::Moved { owner: id, from: rest, to: tf, ticked: false });
            }
            self.shown.insert(id, next);
            if standing == Some(id) {
                body.feet[1] += (next - shown) as f64;
            }
        }
    }
}

fn nlerp_quat(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    let s = if dot < 0.0 { -1.0 } else { 1.0 };
    quat_normalize([0, 1, 2, 3].map(|i| a[i] + (b[i] * s - a[i]) * t))
}

/// The bounds of the promoted `pl` whose solid's are `solid`: grown by what is added to it.
pub(super) fn promoted_bounds(pl: &PlacedElement, mut b: ElementBounds) -> ElementBounds {
    for e in &pl.local_edits {
        if e.op == Op::Add {
            let (elo, ehi) = e.influence_bounds();
            for a in 0..3 {
                b.lo[a] = b.lo[a].least(elo[a]);
                b.hi[a] = b.hi[a].most(ehi[a]);
            }
        }
    }
    b
}

/// How the life of what is placed begins: by its module, as that born of another, or not at all (a
/// piece cut off, whose life `partition` says).
enum Begins {
    Anew,
    With(Box<lives::Record>),
    Not,
}
