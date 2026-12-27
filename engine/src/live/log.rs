//! The action log (`WORLD_PLAN.md`, phase E): one JSON line an action, so a session can be read
//! (by people, by the inspector of phase K) and replayed (`replay`) onto the save it began from.
//!
//! ```text
//! {"log":"plateau-log 2"}
//! {"seq":1,"player":{"id":"local","feet":[..],"size":1.7,"yaw":0.0},"action":{..},"outcome":{..},"clock":0,"revision":[3,4]}
//! ```
//!
//! Numbers are written shortest and read back to the same bits (`f32`, `f64`), so a replayed action
//! is the very action that was applied. Ids are the save's, so a log and its save read together.

use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wasmtime::{bail, format_err};

use super::{Action, Actor, Invalidation, Outcome, World};
use crate::body::Body;
use crate::edit::{Edit, Op, SavedTile, Shape, WorldSave};
use crate::graph::{Data, Kind};
use crate::modules::ModuleCheck;
use crate::physics::{BrushTarget, Tool, verify_edit_tool};
use crate::{Limits, Result, SIZES};

/// The log format's name and version, on its first line.
pub const LOG_VERSION: &str = "plateau-log 2";

#[derive(Serialize, Deserialize)]
struct Header {
    log: String,
}

/// Who acted, as they were when they did.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoggedPlayer {
    pub id: String,
    pub feet: [f64; 3],
    pub size: f32,
    pub yaw: f32,
    /// How far the world had carried them (`World::carried`) where `feet` and `yaw` were said, if
    /// that was elsewhere (a client of a session, R3): what it has carried them since is added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<Carried>,
}

/// How far the world has carried a player who stands on what moves, and turned them, in all since
/// they joined.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Carried {
    pub by: [f64; 3],
    pub turned: f32,
}

/// One line of the log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Logged {
    pub seq: u64,
    pub player: LoggedPlayer,
    pub action: Action,
    pub outcome: Outcome,
    /// The world's clock (`World::clock`, ticks) when it was done: what a control is told the time
    /// is (a quadcopter's lever moves for as long as it is held), which only the window's frames
    /// move on (`World::tick`), so a log keeps it.
    pub clock: u64,
    /// The world's SDF revision before and after.
    pub revision: [u64; 2],
}

/// A log being written, flushed after every line.
pub struct ActionLog {
    out: BufWriter<File>,
    seq: u64,
}

impl ActionLog {
    /// Starts a log at `path` (replacing what is there).
    pub fn create(path: &Path) -> Result<ActionLog> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let mut out = BufWriter::new(File::create(path).map_err(|e| format_err!("{}: {e}", path.display()))?);
        serde_json::to_writer(&mut out, &Header { log: LOG_VERSION.into() })?;
        out.write_all(b"\n")?;
        out.flush()?;
        Ok(ActionLog { out, seq: 0 })
    }

    /// The `seq` the next line written will have.
    pub fn next_seq(&self) -> u64 {
        self.seq + 1
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn write(&mut self, id: &str, feet: [f64; 3], size: f32, yaw: f32, clock: u64, action: &Action, outcome: &Outcome, before: u64, after: u64) -> Result<()> {
        self.seq += 1;
        let line = Logged {
            seq: self.seq,
            player: LoggedPlayer { id: id.to_string(), feet, size, yaw, carried: None },
            action: action.clone(),
            outcome: outcome.clone(),
            clock,
            revision: [before, after],
        };
        serde_json::to_writer(&mut self.out, &line)?;
        self.out.write_all(b"\n")?;
        self.out.flush()?;
        Ok(())
    }

    /// Reads the log at `path`: its lines, in order.
    pub fn read(path: &Path) -> Result<Vec<Logged>> {
        let file = File::open(path).map_err(|e| format_err!("{}: {e}", path.display()))?;
        let mut lines = BufReader::new(file).lines();
        let header: Header = match lines.next() {
            Some(line) => serde_json::from_str(&line?).map_err(|e| format_err!("{}: line 1: {e}", path.display()))?,
            None => bail!("{}: empty, not a {LOG_VERSION}", path.display()),
        };
        if header.log != LOG_VERSION {
            bail!("{}: `{}`, not {LOG_VERSION}", path.display(), header.log);
        }
        let mut out = Vec::new();
        for (n, line) in lines.enumerate() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            out.push(serde_json::from_str(&line).map_err(|e| format_err!("{}: line {}: {e}", path.display(), n + 2))?);
        }
        Ok(out)
    }
}

/// Applies the logged actions to `world` in order, each by its player as they then stood, and checks
/// each comes out as it did: an error names the first that does not.
pub fn replay(world: &mut World, log: &[Logged]) -> Result<()> {
    for line in log {
        if line.clock > i64::MAX as u64 || (!world.lives.records.is_empty() && line.clock != world.clock) {
            bail!("replaying action {}: expected tick {}, logged {}", line.seq, world.clock, line.clock);
        }
        world.clock = line.clock;
        let outcome = world.apply_as(&line.player, line.action.clone());
        if outcome != line.outcome {
            bail!("replaying action {} ({}): came out {:?}, logged {:?}", line.seq, line.action.name(), outcome, line.outcome);
        }
    }
    Ok(())
}

impl World {
    /// How far the world has carried `player` in all (`Carried`).
    pub fn carried(&self, player: &str) -> Carried {
        self.carried.get(player).copied().unwrap_or_default()
    }

    /// Makes the change `action` as `player`, who stood as it says, their body otherwise as the world
    /// last had it: how a log is replayed, and how every replica of a shared world applies a line
    /// (R3), so all of it that matters is in the line or the world.
    pub fn apply_as(&mut self, player: &LoggedPlayer, action: Action) -> Outcome {
        let in_world = self.players.contains_key(&player.id);
        let mut body = self.players.get(&player.id).cloned().unwrap_or_else(|| Body::of_size(player.size));
        // Settling further is no one's doing: where they said they were is no news of them.
        if !matches!(action, Action::Settle) {
            (body.feet, body.size, body.yaw) = (player.feet, player.size, player.yaw);
            // Only apply carried delta while the player is continuously in the world: after a
            // `Depart` resets `self.carried`, a stale `said` must not shift them back by lifetime drift.
            if in_world && let Some(said) = player.carried {
                let now = self.carried(&player.id);
                for a in 0..3 {
                    body.feet[a] += now.by[a] - said.by[a];
                }
                body.yaw += now.turned - said.turned;
            }
            // Where they are is said: what the world did to them is in it.
            self.moved_bodies.remove(&player.id);
        }
        self.sync_body_profile(&player.id, &mut body);
        self.apply(Actor { id: &player.id, body: &mut body }, action)
    }
}

/// Elements that carry a component-mask split's engine-made mask boxes in their `local_edits`: the
/// pieces of a split (`derived_from` with `Data::Split`), and every piece later cut from one of
/// those (which keeps its parent's edits).
fn carries_mask_boxes(save: &WorldSave) -> BTreeSet<u32> {
    let mut out = BTreeSet::new();
    loop {
        let before = out.len();
        for r in save.relations.iter().filter(|r| r.kind == Kind::DerivedFrom) {
            let (Some(piece), Some(parent)) = (r.from.clone().element(), r.to.clone().element()) else { continue };
            if r.data == Data::Split || out.contains(&parent) {
                out.insert(piece);
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

/// Whether `le` is one of the engine's component-mask boxes (sharp box carves made with `Tool::All`).
fn is_mask_box(le: &Edit) -> bool {
    le.op == Op::Carve && le.tool == Tool::All && le.blend == 0.0 && matches!(le.shape, Shape::Box { .. })
}

/// Replays every SDF edit in `save` chronologically against its base area(s), checking each
/// edit's recorded `Edit::tool` under the mode it was made in (`Edit::mode`; `WORLD_PLAN.md`,
/// phase H), the way the stroke was checked when it was made:
///
/// - a terrain edit against the base areas, the SDF landforms placed before it, and the edits
///   before it;
/// - an edit on a scene element (`local_edits`) against that element alone, in its own frame,
///   carved by the edits recorded on it before — so where it has since been carried, or what
///   it fell onto, does not matter.
///
/// Returns `Ok(Ok(()))` if every edit is valid for its tool, `Ok(Err(reason))` naming the first
/// edit whose tool cannot perform it (e.g. a tampered save), or `Err` on module load error.
pub fn verify_save_edits(
    save: &WorldSave,
    tiles: Option<Vec<SavedTile>>,
    root: &Path,
    limits: Limits,
    check: ModuleCheck,
) -> Result<std::result::Result<(), String>> {
    // Start from the save's base areas, modules, and mode, with no edits or elements yet.
    let mut base = WorldSave::new(save.area.clone(), save.seed, Vec::new());
    base.mode = save.mode;
    base.tiles = save.tiles.clone();
    base.landscape = save.landscape.clone();
    base.modules = save.modules.clone();
    base.rules = save.rules.clone();
    let (mut world, _) = World::open(base, tiles, root, limits, check, SIZES[1].1)?;

    // 1. Terrain edits, in order, each against what was there when it was made.
    let total_edits = save.edits.len();
    for edit_idx in 0..=total_edits {
        // SDF landforms placed at this point in the edit timeline are part of the terrain.
        for pl in save.elements.iter().filter(|e| e.after_edits.min(total_edits) == edit_idx) {
            world.catalog.get_or_load(&pl.module)?;
            if world.is_sdf_element(pl) {
                world.spawn_placed(pl.clone(), None)?;
            }
        }
        if edit_idx == total_edits {
            break;
        }
        let edit = save.edits[edit_idx];
        if let Err(why) = verify_edit_tool(&edit, &mut BrushTarget::World { region: &mut world.region, near: &[] })? {
            return Ok(Err(format!("edit #{edit_idx} ({} with {}): {why}", edit.op.name(), edit.tool.save_name())));
        }
        // Apply this edit to the running world so subsequent edits see its result.
        let water_bounds = if edit.op == Op::Carve {
            let mut next = (*world.water).clone();
            match next.expand_from_carve(&mut world.region, &world.edits, &edit, None)? {
                Some(b) => {
                    world.water = Arc::new(next);
                    Some(b)
                }
                None => None,
            }
        } else {
            None
        };
        let mut next = (*world.edits).clone();
        match edit.only {
            Some(_) => {
                let field = world.bake_mask(&edit)?;
                next.push_masked(edit, field)?;
            }
            None => {
                next.push(edit)?;
            }
        }
        world.edits = Arc::new(next);
        world.commit(Invalidation::Some { edits: vec![edit], bounds: Vec::new(), water: water_bounds });
    }

    // 2. Each scene element's own edits, in its frame, against it alone.
    let masked = carries_mask_boxes(save);
    for pl in save.elements.iter().filter(|e| !e.local_edits.is_empty()) {
        world.catalog.get_or_load(&pl.module)?;
        if world.is_sdf_element(pl) {
            continue;
        }
        let Some(sdf) = world.catalog.mesh_sdf_of(pl)? else {
            return Ok(Err(format!("element #{} has edits recorded on it but no solid to carve", pl.id)));
        };
        for (li, le) in pl.local_edits.iter().enumerate() {
            if masked.contains(&pl.id) && is_mask_box(le) {
                continue;
            }
            let mut target = BrushTarget::Element { sdf: &sdf, edits: &pl.local_edits[..li], scale: 1.0 };
            if let Err(why) = verify_edit_tool(le, &mut target)? {
                return Ok(Err(format!("element #{} local edit #{li} ({} with {}): {why}", pl.id, le.op.name(), le.tool.save_name())));
            }
        }
    }
    // 3. Each stroke on a part an element's script moves, in that part's frame, against it alone.
    for pl in save.elements.iter().filter(|e| !e.part_edits.is_empty()) {
        let element = world.catalog.get_or_load(&pl.module)?;
        let made = crate::Region::scene(&mut element.compiled.instantiate_with(pl.seed, &pl.params)?)?;
        for (li, le) in pl.part_edits.iter().enumerate() {
            let part = made.instances.iter().find(|i| i.id == le.part && made.is_moving_solid(i)).and_then(|i| crate::fastened::part_alone(&made, i));
            let Some((_, sdf)) = part else {
                return Ok(Err(format!("element #{} has edits recorded on its part {}, and no such part that moves", pl.id, le.part)));
            };
            let before: Vec<Edit> = pl.part_edits[..li].iter().filter(|e| e.part == le.part).map(|e| e.edit).collect();
            if let Err(why) = verify_edit_tool(&le.edit, &mut BrushTarget::Element { sdf: &sdf, edits: &before, scale: 1.0 })? {
                return Ok(Err(format!("element #{} part {} edit #{li} ({} with {}): {why}", pl.id, le.part, le.edit.op.name(), le.edit.tool.save_name())));
            }
        }
    }
    Ok(Ok(()))
}
