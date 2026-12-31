//! Everything about a world that what is done to it next can depend on (`WORLD_PLAN.md`, R3), so
//! that a world can be put back where it was (`World::restore`: a client's guess the session
//! answered otherwise), compared with another (`World::hash`: a replica with the session's), and
//! begun where another is (`Checkpoint`: a player joining late).
//!
//! A save (`WorldSave`) keeps what a world is when no one plays it. While it is played, more than
//! that decides what an action comes to: what each player may undo, what they carry, where their
//! bodies are, how a vehicle goes and what its driver holds, what a script has done to its layer,
//! and the clock. `State` is both; what only a window shows (a fall under way, bobbing, carvings
//! drawn) is none of it.
//!
//! **What grows is shared, not copied**: the strokes, the water and each change in the history are
//! behind an `Arc`, so a state costs what is placed and tied, not how much was ever done. Putting
//! the world back makes again only the elements, chunks and layers that differ.
//!
//! **Scripts** keep their own state in their modules' memory, which `State` does not hold: nothing
//! that runs one is ever taken back (`session`: a client guesses no such action). An element taken
//! away meanwhile keeps its script aside (`ElementRuntime::keep_scripts`) and is given it again. A
//! `Checkpoint`, for another process, holds every script's memory.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::clock::Gaze;
use super::falls::Pending;
use super::log::{Carried, LoggedPlayer};
use super::moves::{ObjectState, Unsolid};
use super::{ActiveCharacter, CachedBuoyancy, Held, History, Invalidation, LayerChange, Vehicle, World};
use crate::body::Body;
use crate::compose::{PlacedElement, PlacementTransform};
use crate::edit::{EditLog, WorldSave};
use crate::graph::Graph;
use crate::modules::ModuleCheck;
use crate::physics::{BuoyancyState, Inventory, WorldMode};
use crate::rules::{RuleBook, tile_of_point};
use crate::scene::Dynamics;
use crate::wasm::ScriptMemory;
use crate::water::WaterLog;
use crate::{Instance, Limits, Result};

/// A world as it is between two actions: what it would save, and what only its players know.
#[derive(Clone)]
pub struct State {
    lives: super::lives::Lives,
    projects: super::projects::Projects,
    conditions: super::condition::Conditions,
    edits: Arc<EditLog>,
    edit_authors: Arc<Vec<Option<String>>>,
    placed: Vec<PlacedElement>,
    water: Arc<WaterLog>,
    rules: RuleBook,
    mode: WorldMode,
    inventories: BTreeMap<String, Inventory>,
    graph: Graph,
    characters: BTreeMap<String, ActiveCharacter>,
    history: History,
    live: Live,
    /// Which instance runs each element's script (`ElementRuntime::script_of`), by id: this
    /// world's own, so not told to another.
    scripts: BTreeMap<u32, u64>,
}

/// What a world knows while it is played that no save keeps, but for its history.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Live {
    clock: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    tick_open: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    scripts_waiting: Vec<u32>,
    next_id: u32,
    held: BTreeMap<String, Held>,
    /// What floats (how it does is worked out again).
    floating: Vec<u32>,
    /// What of it lies on the bottom.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    aground: Vec<u32>,
    /// `World::fall_limit`, if it is not the usual one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fall_limit: Option<usize>,
    piloting: BTreeMap<String, u32>,
    held_inputs: BTreeMap<String, crate::Inputs>,
    unsettled: Option<Pending>,
    /// Each object's place in its scene, and the last asked of it that was refused.
    objects: Vec<((u32, u32), Instance, Option<Instance>)>,
    /// Its pairs, as JSON has no such keys.
    unsolid: Vec<<Unsolid as IntoIterator>::Item>,
    vehicles: BTreeMap<u32, Vehicle>,
    players: BTreeMap<String, Body>,
    gazes: BTreeMap<String, Gaze>,
    carried: BTreeMap<String, Carried>,
    moved_bodies: BTreeSet<String>,
    /// The tile whose caps each character is held to (a save keeps none).
    character_tiles: BTreeMap<String, [i32; 2]>,
    dynamics: Dynamics,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    stakes: BTreeMap<String, Vec<super::Stake>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    stood: BTreeMap<String, super::Stood>,
    #[serde(default, skip_serializing_if = "super::Keeping::is_empty")]
    keeping: super::Keeping,
}

/// A world for another process to go on from: what `State` holds, with every script's memory,
/// as data (`serde`). The save names its modules by their hashes; what they are is not in it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Checkpoint {
    /// The save's text, sealed (`WorldSave::seal`).
    save: String,
    /// The height of the viewer it is opened for: which of the promoted elements' solids the very
    /// large still collide with, so the same for every replica.
    viewer_size: f32,
    history: History,
    live: Live,
    areas: Vec<ScriptMemory>,
    elements: Vec<(u32, ScriptMemory)>,
}

impl Checkpoint {
    /// How many bytes of scripts' memory it holds.
    pub fn script_bytes(&self) -> usize {
        self.areas.iter().chain(self.elements.iter().map(|(_, m)| m)).map(ScriptMemory::bytes).sum()
    }

    /// The world it was taken of, going on from where it was, opened from the modules under `root`
    /// (refused unless they are, by their hashes, those it was made of).
    pub fn open(&self, root: &Path, limits: Limits) -> Result<World> {
        let save = WorldSave::from_text(&self.save)?;
        let (mut world, _) = World::open(save.clone(), None, root, limits, ModuleCheck::Strict, self.viewer_size)?;
        let mut characters = world.characters.clone();
        for (player, &tile) in &self.live.character_tiles {
            if let Some(c) = characters.get_mut(player) {
                c.spec = Arc::new(save.rules.capability_caps(tile).clamp_spec(&c.raw));
                c.tile = Some(tile);
            }
        }
        if world.clock != self.live.clock {
            wasmtime::bail!("checkpoint and save clocks differ");
        }
        let state = State {
            lives: world.lives.clone(),
            projects: world.projects.clone(),
            conditions: world.conditions.clone(),
            // As opened: its masks and bricks made again from the same strokes.
            edits: world.edits.clone(),
            edit_authors: Arc::new(save.edit_authors),
            placed: save.elements,
            water: Arc::new(WaterLog::from_bodies(save.water)?),
            rules: save.rules,
            mode: save.mode,
            inventories: save.inventories,
            graph: Graph::from_save(save.kinds, save.relations)?,
            characters,
            history: self.history.clone(),
            live: self.live.clone(),
            scripts: BTreeMap::new(),
        };
        world.restore(&state)?;
        world.region.region.set_script_memories(&self.areas)?;
        world.runtime.set_script_memories(&self.elements)?;
        world.dirty = false;
        let _ = world.take_changes();
        Ok(world)
    }
}

impl State {
    /// Whether the script `script` runs an element of it.
    pub(crate) fn runs(&self, script: u64) -> bool {
        self.scripts.values().any(|s| *s == script)
    }

    /// Whether `player` is, here, as they are in `world`, and walking to where `player` will stand
    /// (including any carried offset since `player.carried`) changes nothing but where they are:
    /// they sit nowhere, and no other caps hold their character there.
    pub(crate) fn walks_plainly(&self, world: &World, player: &LoggedPlayer) -> bool {
        let mut feet = player.feet;
        if let Some(said) = player.carried {
            let now = world.carried(&player.id);
            for (f, (n, s)) in feet.iter_mut().zip(now.by.iter().zip(said.by)) {
                *f += n - s;
            }
        }
        let tile = tile_of_point(feet.map(|c| c as f32));
        let who = player.id.as_str();
        self.live.players.get(who).is_some_and(|b| b.seat.is_none() && world.players.get(who) == Some(b))
            && self.live.carried.get(who) == world.carried.get(who)
            && self.characters.get(who).is_none_or(|c| c.tile == Some(tile))
            && world.characters.get(who).is_none_or(|c| c.tile == Some(tile))
    }

    /// `player` walked since, as `world` now has them (`walks_plainly`).
    pub(crate) fn walked(&mut self, world: &World, player: &str) {
        if let Some(b) = world.players.get(player) {
            self.live.players.insert(player.to_string(), b.clone());
        }
        if let Some(g) = world.gazes.get(player) {
            self.live.gazes.insert(player.to_string(), *g);
        }
        self.live.moved_bodies.remove(player);
    }
}

/// Whether `a` and `b` are the same thing in the same form, wherever each is and whatever its
/// record says of when it was placed: its layer need not be made again.
pub(super) fn same_form(a: &PlacedElement, b: &PlacedElement) -> bool {
    a.module == b.module && a.seed == b.seed && a.params == b.params && a.scale == b.scale && a.clips == b.clips && a.clip_limits == b.clip_limits && a.promoted == b.promoted && a.local_edits == b.local_edits && a.part_edits == b.part_edits
}

impl World {
    fn live_state(&self) -> Live {
        // Falling or bobbing, an element is only shown where it is not.
        let at_rest = |owner: u32| -> Option<PlacementTransform> {
            let elsewhere = self.shown.contains_key(&owner) || self.falling.iter().any(|f| f.id == owner);
            elsewhere.then(|| self.find(owner).map(PlacedElement::transform)).flatten()
        };
        Live {
            clock: self.clock,
            tick_open: self.tick_open,
            scripts_waiting: self.scripts_waiting.clone(),
            next_id: self.next_id,
            held: self.held.clone(),
            floating: self.floating.keys().copied().collect(),
            aground: self.floating.iter().filter(|(_, c)| c.aground).map(|(&id, _)| id).collect(),
            fall_limit: (self.fall_limit != super::FALL_LIMIT).then_some(self.fall_limit),
            piloting: self.piloting.clone(),
            held_inputs: self.held_inputs.clone(),
            unsettled: self.unsettled.clone(),
            objects: self.objects.iter().map(|(&k, o)| (k, o.spawned, o.refused)).collect(),
            unsolid: self.unsolid.clone().into_iter().collect(),
            vehicles: self.vehicles.clone(),
            players: self.players.clone(),
            gazes: self.gazes.clone(),
            carried: self.carried.clone(),
            moved_bodies: self.moved_bodies.clone(),
            character_tiles: self.characters.iter().filter_map(|(p, c)| Some((p.clone(), c.tile?))).collect(),
            dynamics: self.scene.dynamics(&at_rest),
            stakes: self.stakes.clone(),
            stood: self.stood.clone(),
            keeping: self.keeping.clone(),
        }
    }

    /// The world as it is now, to be put back to (`restore`).
    pub fn state(&self) -> State {
        let _span = tracing::info_span!("state").entered();
        State {
            lives: self.lives.clone(),
            projects: self.projects.clone(),
            conditions: self.conditions.clone(),
            edits: self.edits.clone(),
            edit_authors: self.edit_authors.clone(),
            placed: self.placed.clone(),
            water: self.water.clone(),
            rules: self.rules.clone(),
            mode: self.mode,
            inventories: self.inventories.clone(),
            graph: self.graph.clone(),
            characters: self.characters.clone(),
            history: self.history.clone(),
            live: self.live_state(),
            scripts: self.placed.iter().filter_map(|p| Some((p.id, self.runtime.script_of(p.id)?))).collect(),
        }
    }

    /// A hash of everything `State` holds: two replicas that were told the same lines in the same
    /// order have the same, and so will answer the next one alike. Of each change that may be
    /// undone, only whose it is and what it changed (undone, what it comes to is its line's outcome,
    /// which is compared too). What each module's script keeps to itself is not in it (except
    /// whether it has stopped): it shows in what the script next does.
    pub fn hash(&self) -> u64 {
        let _span = tracing::info_span!("hash").entered();
        let mut h = Sha256Writer(Sha256::new());
        let mut save = self.to_save();
        // Which modules it was made of is checked as it is opened, and kept by whoever saves it.
        save.modules.clear();
        h.0.update(save.to_text().as_bytes());
        h.0.update(self.viewer_size.to_bits().to_le_bytes());
        for stopped in self.region.region.stopped_scripts() {
            h.0.update([u8::from(stopped)]);
        }
        for id in self.runtime.stopped_scripts() {
            h.0.update(id.to_le_bytes());
        }
        let live = self.live_state();
        serde_json::to_writer(&mut h, &live).expect("what a world knows is written as JSON");
        if !self.history.dormant.is_empty() {
            serde_json::to_writer(&mut h, &self.history.dormant).expect("dormant lives");
        }
        if !self.history.gone_conditions.is_empty() {
            serde_json::to_writer(&mut h, &self.history.gone_conditions).expect("conditions of what is gone");
        }
        for d in &self.history.undo {
            serde_json::to_writer(&mut h, &(None::<&String>, &d.author, d.continues, d.action.terrain_edit(), d.action.elements()))
                .expect("what a world knows is written as JSON");
            if let Some(change) = &d.project {
                serde_json::to_writer(&mut h, change).expect("project undo");
            }
            if !d.worn.is_empty() {
                serde_json::to_writer(&mut h, &d.worn).expect("wear undo");
            }
        }
        for (p, s) in &self.history.redo {
            for d in s {
                serde_json::to_writer(&mut h, &(Some(p), &d.author, d.continues, d.action.terrain_edit(), d.action.elements()))
                    .expect("what a world knows is written as JSON");
                if let Some(change) = &d.project {
                    serde_json::to_writer(&mut h, change).expect("project redo");
                }
                if !d.worn.is_empty() {
                    serde_json::to_writer(&mut h, &d.worn).expect("wear redo");
                }
            }
        }
        let out = h.0.finalize();
        u64::from_le_bytes(out[..8].try_into().expect("eight bytes of thirty-two"))
    }

    /// What `unlike` compares: the save's text, what it does not keep, and each change that may be
    /// undone or redone.
    fn told(&self) -> (String, Live, Vec<Vec<u8>>) {
        let mut save = self.to_save();
        save.modules.clear();
        let changes = self.history.undo.iter().map(|d| (None, d)).chain(self.history.redo.iter().flat_map(|(p, s)| s.iter().map(move |d| (Some(p), d))));
        let changes = changes.map(|(undone_by, d)| json(&(undone_by, &d.author, d.continues, d.action.terrain_edit(), d.action.elements()))).collect();
        (save.to_text(), self.live_state(), changes)
    }

    /// Where this world and `other` are not the same, if `hash` says they are not: the first few
    /// things that differ, as each has them. For whoever looks into why two replicas diverged.
    pub fn unlike(&self, other: &World) -> Vec<String> {
        const MOST: usize = 12;
        let ((text, live, changes), (their_text, their_live, their_changes)) = (self.told(), other.told());
        let mut out: Vec<String> = Vec::new();
        if self.viewer_size.to_bits() != other.viewer_size.to_bits() {
            out.push(format!("viewer_size: {} here, {} there", self.viewer_size, other.viewer_size));
        }
        if self.region.region.stopped_scripts() != other.region.region.stopped_scripts() {
            out.push(format!("stopped area scripts: {:?} here, {:?} there", self.region.region.stopped_scripts(), other.region.region.stopped_scripts()));
        }
        if self.runtime.stopped_scripts() != other.runtime.stopped_scripts() {
            out.push(format!("stopped element scripts: {:?} here, {:?} there", self.runtime.stopped_scripts(), other.runtime.stopped_scripts()));
        }
        let (ours, theirs): (Vec<&str>, Vec<&str>) = (text.lines().collect(), their_text.lines().collect());
        out.extend(ours.iter().filter(|l| !theirs.contains(l)).map(|l| format!("saved here: {l}")).take(MOST));
        out.extend(theirs.iter().filter(|l| !ours.contains(l)).map(|l| format!("saved there: {l}")).take(MOST));
        let of = |l: &Live| serde_json::to_value(l).expect("what a world knows is written as JSON");
        if let (serde_json::Value::Object(a), serde_json::Value::Object(b)) = (of(&live), of(&their_live)) {
            out.extend(a.iter().filter(|(k, v)| b.get(*k) != Some(v)).map(|(k, v)| format!("{k}: {v} here, {} there", b.get(k).cloned().unwrap_or_default())));
        }
        if changes != their_changes {
            let at = changes.iter().zip(&their_changes).take_while(|(a, b)| a == b).count();
            out.push(format!("{} and {} changes to undo or redo, the {at}th the first unlike", changes.len(), their_changes.len()));
        }
        out
    }

    /// A snapshot pinned to the bytes actually loaded, for saves, checkpoints and site exports.
    pub fn sealed_save(&self) -> Result<WorldSave> {
        let mut save = self.to_save();
        // Seal using the hashes of the modules actually loaded in memory rather than re-reading
        // disk (which could stall on I/O or pick up files rebuilt mid-session).
        let mut known = self.loaded_hashes.clone();
        for pl in save.all_elements() {
            let rel = crate::modules::relative_to_root(&pl.module, &self.root);
            if let Some(h) = self.catalog.sha256_of(&pl.module).or_else(|| self.catalog.sha256_of(&rel)) {
                known.insert(rel, h.to_string());
            }
        }
        for c in self.characters.values() {
            let rel = crate::modules::relative_to_root(&c.module, &self.root);
            let h = self.char_catalog.sha256_of(&c.module).or_else(|| self.char_catalog.sha256_of(&rel)).unwrap_or(&c.sha256);
            known.insert(rel, h.to_string());
        }
        save.seal_with(&self.root, &known)?;
        Ok(save)
    }

    /// The world for another process to go on from (`Checkpoint::open`).
    pub fn checkpoint(&self) -> Result<Checkpoint> {
        let _span = tracing::info_span!("checkpoint").entered();
        Ok(Checkpoint {
            save: self.sealed_save()?.to_text(),
            viewer_size: self.viewer_size,
            history: self.history.clone(),
            live: self.live_state(),
            areas: self.region.region.script_memories(),
            elements: self.runtime.script_memories(),
        })
    }

    /// Puts the world back to `state`, which was this world's own (or opened from the same save):
    /// the elements, chunks and layers that differ are made again and are among the changes a window
    /// takes; what is the same is left as it is. No script may have run since, but that of an element
    /// placed since.
    pub fn restore(&mut self, state: &State) -> Result<()> {
        let _span = tracing::info_span!("restore").entered();
        self.finish_all_falls(None);
        let mut inv_edits = Vec::new();
        let mut bounds = Vec::new();
        // The ground first, and what is tied to what: an element made again is carved by the one,
        // and told of the other.
        if !Arc::ptr_eq(&self.edits, &state.edits) {
            let (was, is) = (self.edits.edits(), state.edits.edits());
            let head = was.iter().zip(is).take_while(|(a, b)| a == b).count();
            let tail = was[head..].iter().rev().zip(is[head..].iter().rev()).take_while(|(a, b)| a == b).count();
            inv_edits.extend_from_slice(&was[head..was.len() - tail]);
            inv_edits.extend_from_slice(&is[head..is.len() - tail]);
        }
        let water = self.water.diff_bounds(&state.water);
        let reground = !Arc::ptr_eq(&self.edits, &state.edits) || self.water.bodies() != state.water.bodies();
        self.edits = state.edits.clone();
        self.water = state.water.clone();
        self.edit_authors = state.edit_authors.clone();
        self.rules.clone_from(&state.rules);
        self.mode = state.mode;
        self.inventories.clone_from(&state.inventories);
        self.graph.clone_from(&state.graph);
        self.relations_shown = None;
        self.characters.clone_from(&state.characters);
        self.history.clone_from(&state.history);

        // What was kept by the edits' revision, which goes back with them, is made again. (The cells
        // are kept by what they were made of.)
        if reground {
            self.alone.clear();
        }

        // Elements that are no more, then those there were: made again where more than their place
        // differs, or their script is another's (taken away and put back since). Both `self.placed`
        // and `state.placed` are sorted by id, so unchanged elements take O(log N) and zero clones.
        let sdf_at = |world: &World, pl: &PlacedElement| world.sdf_bounds_of(pl).map(|b| (pl.transform(), b));
        let gone: Vec<PlacedElement> = self.placed.iter().filter(|p| state.placed.binary_search_by_key(&p.id, |t| t.id).is_err()).cloned().collect();
        for pl in gone {
            bounds.extend(sdf_at(self, &pl));
            self.take_out(pl.id);
        }
        for want in &state.placed {
            let script = state.scripts.get(&want.id).copied();
            let found = self.placed.binary_search_by_key(&want.id, |p| p.id).ok();
            match found {
                Some(idx) if same_form(&self.placed[idx], want) && script.is_none_or(|s| self.runtime.script_of(want.id) == Some(s)) => {
                    if self.placed[idx] == *want {
                        continue;
                    }
                    bounds.extend(sdf_at(self, &self.placed[idx]));
                    self.put_record(want);
                }
                found => {
                    if let Some(idx) = found {
                        bounds.extend(sdf_at(self, &self.placed[idx]));
                        self.take_out(want.id);
                    }
                    self.spawn_layer_for(want.clone())?;
                    if let Some(s) = script
                        && !self.runtime.give_script(want.id, s)
                        && self.runtime.is_keeping_scripts()
                    {
                        wasmtime::bail!("element {} lost its script {s}", want.id);
                    }
                }
            }
            bounds.extend(sdf_at(self, want));
        }

        // What is carried is out of the world; what no longer is, in it again.
        let live = &state.live;
        if !live.held.is_empty() || !self.held.is_empty() {
            let carried: BTreeSet<u32> = live.held.values().flat_map(Held::all).collect();
            let carried_now: BTreeSet<u32> = self.runtime.held_ids().into_iter().collect();
            for &id in carried_now.symmetric_difference(&carried) {
                bounds.extend(self.find(id).and_then(|pl| sdf_at(self, pl)));
                let held = carried.contains(&id);
                let scene = self.runtime.set_held(id, held, &mut self.scene);
                self.changes.layers.push(match scene {
                    Some(scene) if !held => LayerChange::Spawn { owner: id, scene },
                    _ => LayerChange::Despawn { owner: id },
                });
            }
        }
        self.held.clone_from(&live.held);

        // What the world knows of each, and of who plays in it.
        let meshes: BTreeMap<(u32, u32), u32> = self.scene.dynamic.iter().map(|(&k, l)| (k, l.instance.mesh)).collect();
        self.scene.set_dynamics(&live.dynamics);
        let mut objects = BTreeMap::new();
        for (key, spawned, refused) in &live.objects {
            let same_mesh = self.scene.dynamic.get(key).is_some_and(|l| meshes.get(key) == Some(&l.instance.mesh));
            let points = self.objects.remove(key).filter(|_| same_mesh).and_then(|o| o.points);
            objects.insert(*key, ObjectState { spawned: *spawned, refused: *refused, points });
        }
        self.objects = objects;
        self.unsolid = live.unsolid.iter().cloned().collect();
        let stale = |aground| CachedBuoyancy { state: BuoyancyState::Dry { floor_y: 0.0 }, aground, world_rev: u64::MAX, rider_kg: 0.0 };
        self.fall_limit = live.fall_limit.unwrap_or(super::FALL_LIMIT);
        self.floating = live.floating.iter().map(|&id| (id, stale(live.aground.contains(&id)))).collect();
        self.shown.retain(|id, _| live.floating.binary_search(id).is_ok());
        self.vehicles.clone_from(&live.vehicles);
        for v in self.vehicles.values_mut() {
            v.forget_carved_build();
        }
        self.clock = live.clock;
        self.tick_open = live.tick_open;
        self.lives.clone_from(&state.lives);
        self.projects.clone_from(&state.projects);
        self.conditions.clone_from(&state.conditions);
        // Rebuilding the field below restores the snapshot. Its pending
        // checks already describe exactly what needs to be sampled.
        self.wakes = super::lives::WakeQueue::default();
        for &id in state.lives.records.keys() {
            self.show_life(id);
        }
        self.scripts_waiting.clone_from(&live.scripts_waiting);
        self.next_id = live.next_id;
        self.piloting.clone_from(&live.piloting);
        self.held_inputs.clone_from(&live.held_inputs);
        self.unsettled.clone_from(&live.unsettled);
        self.players.clone_from(&live.players);
        self.gazes.clone_from(&live.gazes);
        self.carried.clone_from(&live.carried);
        self.stakes.clone_from(&live.stakes);
        self.stood.clone_from(&live.stood);
        self.keeping.clone_from(&live.keeping);
        self.moved_bodies.clone_from(&live.moved_bodies);
        self.pending = Pending::default();
        self.journal = Default::default();
        self.inv_journal.clear();
        self.wear_journal.clear();
        self.gone_edit = None;
        self.dirty = true;
        if reground || !bounds.is_empty() {
            self.commit(Invalidation::Some { edits: inv_edits, bounds, water });
        }
        self.rebuild_wakes();
        Ok(())
    }

    /// The element `id` out of the world's records and layers, nothing following from it.
    fn take_out(&mut self, id: u32) {
        self.runtime.remove(id, &mut self.scene);
        self.placed.retain(|p| p.id != id);
        self.shown.remove(&id);
        self.changes.layers.push(LayerChange::Despawn { owner: id });
    }
}

/// Streams bytes straight into SHA-256 so `World::hash` avoids intermediate JSON allocations.
struct Sha256Writer(Sha256);

impl std::io::Write for Sha256Writer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.update(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What is hashed, as its JSON (numbers written shortest: the same bits, the same bytes).
fn json(what: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(what).expect("what a world knows is written as JSON")
}
