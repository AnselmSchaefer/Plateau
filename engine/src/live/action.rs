//! What a player asks of the world, and what came of it (`WORLD_PLAN.md`, phase E).
//!
//! An `Action` says everything the change needs, already resolved by whoever asks: the edit a brush
//! makes (not the mouse), the element aimed at (not the ray), the tool in hand. So applying it again
//! to the same world gives the same world, which is what lets the action log replay.

use std::sync::Arc;
use crate::math::Exact;

use serde::{Deserialize, Serialize};
use tracing::info_span;

use super::history::Done;
use super::shared::Box3;
use super::{ActionLog, ElementBrush, Invalidation, World, WorldAction};
use crate::body::Body;
use crate::compose::PlacedElement;
use crate::cut::{local_edit_to_world, world_edit_to_local};
use crate::edit::{Edit, MaskField, Op};
use crate::graph::{GraphDelta, Opening, Relation};
use crate::laws::length;
use crate::physics::{BrushCheck, BrushTarget, NearSolid, Tool, WorldMode, carve_yield_kg, check_carve_brush, estimate_add_mass_kg};
use crate::rules::Action as Rule;
use crate::water::WaterLog;
use crate::Material;

/// What a stroke is checked against when its tool is checked: the element as its save records it
/// (what `verify_save_edits` checks again), or the world.
fn recorded_target<'a>(region: &'a mut dyn crate::Region, brush: &'a Option<ElementBrush>, near: &'a [NearSolid]) -> BrushTarget<'a> {
    match brush {
        Some((tf, sdf, recorded, _)) => BrushTarget::Element { sdf, edits: recorded, scale: tf.scale },
        None => BrushTarget::World { region, near },
    }
}

/// Who acts: their id (for the rule book and authorship) and their body (size, where they stand).
pub struct Actor<'a> {
    pub id: &'a str,
    pub body: &'a mut Body,
}

/// Where a sculpting stroke goes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum SculptTarget {
    /// The terrain; `aimed` is the solid scene element the stroke was aimed at, if any, promoted
    /// along with any the stroke reaches.
    Terrain { aimed: Option<u32> },
    /// A placed scene element itself, in its own frame, so the carve travels with it.
    Element(u32),
}

/// A change asked of the world.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Action {
    /// Bind an immutable preview to the actor and site.
    StartProject { plan: Arc<super::projects::Plan> },
    /// The step `step` of a project, as its plan has it: done now, or, `found`, looked for where the
    /// owner made it by hand, and nothing done.
    BuildStep {
        project: u32,
        step: String,
        delegated: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        found: bool,
    },
    /// The steps of a project that are not done yet changed to those of `plan`: what they do, what
    /// they cost, and which are to be done without the owner.
    ReviseProject { plan: Arc<super::projects::Plan> },
    /// Timber or stone brought to a project whose world makes things of what there is
    /// (`RuleBook::real_tools`): out of the pack, or a thing of the actor's taken apart for it.
    Supply { project: u32, what: super::projects::Supplied },
    /// A project given up: what it held is free again, and what was built stays.
    CancelProject { project: u32 },
    /// One brush stamp, `edit` in world space, made at `hit` (where the tool meets the surface)
    /// with `tool`.
    Sculpt { edit: Edit, hit: [f32; 3], tool: Tool, target: SculptTarget },
    /// An element of `module` placed at `pos`, turned by `yaw` (or `rot`), `scale` times its size;
    /// `fitted` if it was fitted to an opening, and `opening`, where that opening was measured (it
    /// then fills it, attached to what it is in); `seed`, the one it was made and judged with, if
    /// it must be that one (else the world gives it one).
    Place {
        module: String,
        pos: [f32; 3],
        yaw: f32,
        rot: Option<[f32; 4]>,
        scale: f32,
        fitted: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        opening: Option<Opening>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seed: Option<u64>,
        /// What it is given to fit (`host.params`): for an opening, `SiteContext::params`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        params: Vec<f32>,
    },
    /// The placed element `id` taken away.
    Remove { id: u32 },
    /// The placed element `id` chopped where `hit` is, with `tool`, which found `material` there;
    /// what stood upright topples away along `dir`.
    Cut { id: u32, hit: [f32; 3], dir: [f32; 3], tool: Tool, material: Option<Material> },
    /// The placed element `id` picked up.
    Grab { id: u32 },
    /// What is carried set down at `pos`, turned by `rot`.
    Drop { pos: [f32; 3], rot: [f32; 4] },
    /// What is carried put back where it was picked up.
    Return,
    /// The helm of the floating element `id` taken, or let go (`None`).
    Pilot { id: Option<u32> },
    /// What is piloted paddled for `dt` seconds, `forward` and `turn` from -1 to 1.
    Steer { forward: f32, turn: f32, dt: f32 },
    /// `F` on what is at `at`: allowed or not (what it does is the element's own, not the world's).
    Interact { at: [f32; 3] },
    /// Solids moved where scripts asked them (`World::tick`, on the world's clock: phase P), each
    /// swept from where it is and stopped at first contact, carrying what rides it.
    Move { moves: Vec<super::Asked> },
    /// Switches between `world` mode (tools & material economy) and `workshop` mode (sandbox).
    SetMode { mode: WorldMode },
    /// Adopts a player-made character `.wasm` module (`WORLD_PLAN.md`, phase L).
    Become {
        module: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        params: Vec<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        seed: Option<u64>,
    },
    /// The player is themself again, no character (phase L), as tall as before they became one.
    Unbecome,
    /// The player's own placed element `id`, or the character they are (`None`), given the version
    /// `module` of it (`upgrade`), and nothing else changed. `from` and `to` are the SHA-256 of the
    /// bytes it is and would be, as they were shown: refused if either is another by now. `params`:
    /// what the new version is given (empty: what it had, by name).
    Upgrade {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<u32>,
        module: String,
        from: String,
        to: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        params: Vec<f32>,
        /// What the new version has as things of their own that the old had as parts of itself: each put
        /// in the socket its new version has for it, with the wear and the fuel the part had.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        parted: Vec<super::Parted>,
    },
    /// The thing `id` taken in the actor's hand `hand` by its grip `grip` (ISLAND_PLAN.md, I5: `hands`).
    Hold { id: u32, hand: u16, grip: u16 },
    /// What the hand `hand` holds set down at `pos`, turned by `rot`.
    Release { hand: u16, pos: [f32; 3], rot: [f32; 4] },
    /// One stroke `stroke` of `id` (held, fitted to what is held, or worked), made the way `aim` looks:
    /// where it lands and what it does there the world finds.
    Use { id: u32, stroke: u16, aim: [f32; 3] },
    /// `id` put in the socket `socket` of `to`, and taken off again.
    Fit { id: u32, to: u32, socket: u16 },
    Unfit { id: u32 },
    /// The shaft of `from` joined (`on`) to turn that of `to`, or parted from it.
    Couple { from: u32, to: u32, on: bool },
    /// At most `kg` of the actor's `material` put in the tank of `id`.
    Fill { id: u32, material: Material, kg: f32 },
    /// What works by itself done for `steps` half seconds of the clock (`toil`): heat, fire, mills. The
    /// clock's, as `Drive` is.
    Toil { steps: u32 },
    /// The loose element `id` shoved along `way` (across the ground) by a character with a shove
    /// ability (phase L): slid as far as its weight against the shove lets it, through the one
    /// move (phase P).
    Shove { id: u32, way: [f32; 2] },
    /// The player takes seat `seat` of the element `id`, if they fit it and reach it (phase M).
    Sit { id: u32, seat: u32 },
    /// The player works control `control` of the element `id` for `dt` seconds with `inputs`
    /// (phase M): from its seat, or standing within its reach. The element answers; what it asks
    /// of itself (`propel`) and of who sits in it (`jolt`) the world does.
    Work {
        id: u32,
        control: u32,
        #[serde(default)]
        inputs: crate::Inputs,
        dt: f32,
    },
    /// The player gets up from where they sit and stops working what they work (phase M).
    Leave,
    /// `from` related to `to` by the declared kind `kind` (`module/name`, phase O), carrying
    /// `values` (as many as its kind declares) and, on an end that is an element, where it is fixed
    /// in that element's own frame (its anchor: which piece of a cut keeps it).
    Relate {
        kind: String,
        from: crate::graph::Node,
        to: crate::graph::Node,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        values: Vec<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_at: Option<[f32; 3]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_at: Option<[f32; 3]>,
    },
    /// The declared relation `kind` from `from` to `to` ended (phase O).
    Unrelate { kind: String, from: crate::graph::Node, to: crate::graph::Node },
    /// Every body of parts awake stepped `ticks` ticks of the world's clock (phase N: `World::tick`
    /// asks it for the ticks its clock ran), with what it was owed; what rides each goes with it.
    Drive { ticks: u32 },
    /// What is tied to the actor by a kind of some length that moves with (phase O: a sled on a
    /// lead), and is farther from their hand than its length, drawn back to it: slid over the
    /// ground, or floated, as far as it is free to go. Asked by `World::tick` when there is any.
    Draw,
    /// The player enters the world (R1), as any action of theirs does: so their body is in it
    /// before they do anything else.
    Join,
    /// The player leaves the world (R1): what they carry is put down where they are, they get up
    /// from their seat; they join again by acting.
    Depart,
    /// The world's clock run `ticks` ticks for everyone in it (R3): the scripts run, and what they
    /// ask is done (`clock`). A session's to ask, never a player's.
    Tick { ticks: u32 },
    /// Open the first tick of a clock batch for ordered input. The following
    /// Tick or Advance includes this tick and runs its wakes after the input.
    BeginTick,
    /// A solo frame's clock and durable wakes. Ordinary script effects follow as separate lines.
    Advance { ticks: u32 },
    /// The owner asks for one more scheduled attempt on this parked generation.
    Reactivate { id: u32, generation: u64 },
    /// The living element `id` held as it is, its time standing still, or let go on
    /// (`lives::pause`): by its owner, or an owner of the land it stands on.
    Pause {
        id: u32,
        paused: bool,
        /// And all of its family (`births`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        family: bool,
    },
    /// The player is where their line says, as their window walked them (R3): going as fast as
    /// `velocity`, standing on `on`, looking at what `gaze` says. Nothing else of theirs changes.
    Walk {
        #[serde(default)]
        velocity: [f32; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on: Option<Material>,
        #[serde(default)]
        gaze: super::Gaze,
    },
    /// `F` on what `gaze` aims at (R3): asked as `Interact` is, and the scripts answer as part of
    /// it, on every replica alike.
    Press { gaze: super::Gaze },
    /// The ground about `at`, `half` to each side, is the player's plot while they build (R6,
    /// `stakes`): no one else changes anything in it without their leave.
    Stake { at: [f32; 3], half: f32 },
    /// The player's plot let go; or another's (`whose`), on land the player owns.
    Unstake {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        whose: Option<String>,
    },
    /// `who` may build in the player's plot, or may no longer.
    Welcome { who: String, may: bool },
    /// The latest change of another's that reached `at`, where `at` is in land of the player's own (a
    /// plot or tile they own, or the plot they hold), taken back (`WORLD_PLAN.md`, V: a tiny's owner
    /// undoes a stray edit in their plot). Refused if it reaches beyond that land, or another has
    /// built on it since. Its author cannot redo it.
    TakeBack { at: [f32; 3] },
    /// The rule of land the player owns changed (`WORLD_PLAN.md`, V's tier C, never granted): the
    /// roles it names, whom it gives them, what everyone is given there (`rights`).
    Rule { land: super::Land, change: super::RuleChange },
    /// The player's own thing locked, or let be: locked, no one else moves, carries, cuts or takes it
    /// away, on any tile.
    Lock { id: u32, locked: bool },
    /// Notice given on another's thing on land the player owns, or taken back (`given: false`):
    /// once it runs out (the rule book's `notice-for`, ten minutes of the world's clock if it does
    /// not say), the player may send it back (`land`).
    Notice { id: u32, given: bool },
    /// Another's thing on the player's land, its notice run out, sent back to its owner: taken away
    /// and kept aside for them, never destroyed.
    SendBack { id: u32 },
    /// What was sent back to the player put down again at `pos`, turned `yaw`.
    PutBack { id: u32, pos: [f32; 3], yaw: f32 },
    /// The tile `tile` made the player's, as it is (`land`).
    Claim { tile: [i32; 2] },
    /// What stands in a route (a river's channel, a path, a road) moved to the nearest place
    /// beside it, by anyone, locked or not (`routes`).
    Clear { id: u32 },
    /// The player no longer owns `tile`; owned by no one, it is the wilderness again.
    Unclaim { tile: [i32; 2] },
    Undo,
    Redo,
    /// What an earlier action left unsettled (out of settling's budget) settles further: undone and
    /// redone with that action.
    Settle,
}

impl Action {
    /// Every module it names, those of a project's plan too: sessions apply their allowlist to them.
    pub(crate) fn module_paths(&self) -> Vec<&str> {
        match self {
            Self::StartProject { plan } | Self::ReviseProject { plan } => plan.steps.iter().filter_map(|s| s.work.action()).flat_map(Self::module_paths).collect(),
            Self::Place { module, .. } | Self::Become { module, .. } => vec![module],
            Self::Upgrade { module, parted, .. } => std::iter::once(module.as_str()).chain(parted.iter().map(|p| p.module.as_str())).collect(),
            _ => Vec::new(),
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Action::StartProject { .. } => "start_project",
            Action::BuildStep { .. } => "build_step",
            Action::ReviseProject { .. } => "revise_project",
            Action::CancelProject { .. } => "cancel_project",
            Action::Supply { .. } => "supply",
            Action::Sculpt { .. } => "sculpt",
            Action::Place { .. } => "place",
            Action::Remove { .. } => "remove",
            Action::Cut { .. } => "cut",
            Action::Grab { .. } => "grab",
            Action::Drop { .. } => "drop",
            Action::Return => "return",
            Action::Pilot { .. } => "pilot",
            Action::Steer { .. } => "steer",
            Action::Interact { .. } => "interact",
            Action::Move { .. } => "move",
            Action::SetMode { .. } => "set_mode",
            Action::Become { .. } => "become",
            Action::Unbecome => "unbecome",
            Action::Upgrade { .. } => "upgrade",
            Action::Hold { .. } => "hold",
            Action::Release { .. } => "release",
            Action::Use { .. } => "use",
            Action::Fit { .. } => "fit",
            Action::Unfit { .. } => "unfit",
            Action::Couple { .. } => "couple",
            Action::Fill { .. } => "fill",
            Action::Toil { .. } => "toil",
            Action::Shove { .. } => "shove",
            Action::Sit { .. } => "sit",
            Action::Work { .. } => "work",
            Action::Leave => "leave",
            Action::Relate { .. } => "relate",
            Action::Unrelate { .. } => "unrelate",
            Action::Drive { .. } => "drive",
            Action::Draw => "draw",
            Action::Join => "join",
            Action::Depart => "depart",
            Action::Tick { .. } => "tick",
            Action::BeginTick => "begin_tick",
            Action::Advance { .. } => "advance",
            Action::Reactivate { .. } => "reactivate",
            Action::Pause { .. } => "pause",
            Action::Walk { .. } => "walk",
            Action::Press { .. } => "press",
            Action::Stake { .. } => "stake",
            Action::Unstake { .. } => "unstake",
            Action::Welcome { .. } => "welcome",
            Action::TakeBack { .. } => "take_back",
            Action::Rule { .. } => "rule",
            Action::Lock { .. } => "lock",
            Action::Notice { .. } => "notice",
            Action::SendBack { .. } => "send_back",
            Action::Clear { .. } => "clear",
            Action::PutBack { .. } => "put_back",
            Action::Claim { .. } => "claim",
            Action::Unclaim { .. } => "unclaim",
            Action::Undo => "undo",
            Action::Redo => "redo",
            Action::Settle => "settle",
        }
    }

    /// Whether it is the world's own, asked by whoever runs its clock (a window playing alone, a
    /// session): never by a player of a session.
    pub fn is_the_clocks(&self) -> bool {
        matches!(self, Action::Tick { .. } | Action::BeginTick | Action::Advance { .. } | Action::Drive { .. } | Action::Toil { .. } | Action::Move { .. } | Action::Draw | Action::Settle)
    }

    /// Whether a client may make it at once and take it back (`session`): it runs no script, whose
    /// state could not be taken back with it.
    pub fn is_guessed(&self) -> bool {
        !(self.is_the_clocks()
            || matches!(
                self,
                Action::Press { .. } | Action::Interact { .. } | Action::Work { .. } | Action::Steer { .. } | Action::Join | Action::Depart
            ))
    }

    /// Every placed element it names, each through `to`.
    pub fn rename_elements(&mut self, to: &mut dyn FnMut(&mut u32)) {
        use crate::graph::Node;
        let node = |n: &mut Node, to: &mut dyn FnMut(&mut u32)| {
            if let Node::Element(id) = n {
                to(id);
            }
        };
        match self {
            Action::Sculpt { target: SculptTarget::Element(id) | SculptTarget::Terrain { aimed: Some(id) }, .. }
            | Action::Remove { id }
            | Action::Cut { id, .. }
            | Action::Grab { id }
            | Action::Pilot { id: Some(id) }
            | Action::Upgrade { id: Some(id), .. }
            | Action::Shove { id, .. }
            | Action::Supply { what: super::projects::Supplied::Thing { id }, .. }
            | Action::Hold { id, .. }
            | Action::Use { id, .. }
            | Action::Unfit { id }
            | Action::Fill { id, .. }
            | Action::Sit { id, .. }
            | Action::Work { id, .. }
            | Action::Reactivate { id, .. }
            | Action::Pause { id, .. }
            | Action::Lock { id, .. }
            | Action::Notice { id, .. }
            | Action::SendBack { id }
            | Action::Clear { id } => to(id),
            Action::Fit { id, to: host, .. } => {
                to(id);
                to(host);
            }
            Action::Couple { from, to: other, .. } => {
                to(from);
                to(other);
            }
            Action::Relate { from, to: other, .. } | Action::Unrelate { from, to: other, .. } => {
                node(from, to);
                node(other, to);
            }
            Action::Walk { gaze, .. } | Action::Press { gaze } if !crate::scene::is_area_owner(gaze.hit.0) => to(&mut gaze.hit.0),
            _ => {}
        }
    }

    /// Whether every float carried by this action is finite (so it can safely round-trip over JSON
    /// without turning into `null`).
    pub fn is_finite(&self) -> bool {
        let f3 = |v: &[f32; 3]| v.iter().all(|c| c.is_finite());
        let edit_ok = |e: &Edit| {
            let shape = match e.shape {
                crate::edit::Shape::Sphere { radius } => radius.is_finite(),
                crate::edit::Shape::Box { half, round } => f3(&half) && round.is_finite(),
                crate::edit::Shape::Cylinder { radius, half_height, round } => radius.is_finite() && half_height.is_finite() && round.is_finite(),
            };
            shape && f3(&e.center) && e.blend.is_finite() && e.stamp_size.is_finite()
                && e.cut.is_none_or(|plane| f3(&plane.normal) && plane.offset.is_finite())
        };
        match self {
            Action::StartProject { plan } | Action::ReviseProject { plan } => plan.steps.iter().filter_map(|s| s.work.action()).all(Action::is_finite),
            Action::Sculpt { edit, hit, .. } => edit_ok(edit) && f3(hit),
            Action::Place { pos, yaw, rot, scale, opening, params, .. } => {
                f3(pos)
                    && yaw.is_finite()
                    && rot.is_none_or(|r| r.iter().all(|c| c.is_finite()))
                    && scale.is_finite()
                    && opening.is_none_or(|o| f3(&o.target) && f3(&o.normal) && o.size.is_finite())
                    && params.iter().all(|p| p.is_finite())
            }
            Action::Cut { hit, dir, .. } => f3(hit) && f3(dir),
            Action::Drop { pos, rot } | Action::Release { pos, rot, .. } => f3(pos) && rot.iter().all(|c| c.is_finite()),
            Action::Supply { what: super::projects::Supplied::Pack { kg, .. }, .. } => kg.is_finite(),
            Action::Use { aim, .. } => f3(aim),
            Action::Fill { kg, .. } => kg.is_finite(),
            Action::Steer { forward, turn, dt } => forward.is_finite() && turn.is_finite() && dt.is_finite(),
            Action::Interact { at } => f3(at),
            Action::Move { moves } => moves.iter().all(|m| m.to.pos.iter().chain(&m.to.rot).chain(&m.to.scale).all(|c| c.is_finite())),
            Action::Become { params, .. } | Action::Upgrade { params, .. } => params.iter().all(|p| p.is_finite()),
            Action::Shove { way, .. } => way.iter().all(|c| c.is_finite()),
            Action::Work { inputs, dt, .. } => dt.is_finite() && inputs.axes.iter().all(|a| a.is_finite()),
            Action::Relate { values, from_at, to_at, .. } => {
                values.iter().all(|v| v.is_finite()) && from_at.is_none_or(|a| f3(&a)) && to_at.is_none_or(|a| f3(&a))
            }
            Action::Walk { velocity, gaze, .. } => f3(velocity) && gaze.is_finite(),
            Action::Press { gaze } => gaze.is_finite(),
            Action::Stake { at, half } => f3(at) && half.is_finite(),
            Action::TakeBack { at } => f3(at),
            Action::PutBack { pos, yaw, .. } => f3(pos) && yaw.is_finite(),
            _ => true,
        }
    }

    /// Replaces any non-finite float with `0.0` so a refused `Line` can always be serialized and
    /// deserialized as JSON by every replica.
    pub fn sanitize_non_finite(&mut self) {
        let fix = |x: &mut f32| {
            if !x.is_finite() {
                *x = 0.0;
            }
        };
        let fix3 = |v: &mut [f32; 3]| v.iter_mut().for_each(fix);
        match self {
            Action::StartProject { plan } | Action::ReviseProject { plan } => {
                Arc::make_mut(plan).steps.iter_mut().filter_map(|s| s.work.action_mut()).for_each(Action::sanitize_non_finite);
            }
            Action::Sculpt { edit, hit, .. } => {
                match &mut edit.shape {
                    crate::edit::Shape::Sphere { radius } => fix(radius),
                    crate::edit::Shape::Box { half, round } => {
                        fix3(half);
                        fix(round);
                    }
                    crate::edit::Shape::Cylinder { radius, half_height, round } => {
                        fix(radius);
                        fix(half_height);
                        fix(round);
                    }
                }
                fix3(&mut edit.center);
                fix(&mut edit.blend);
                fix(&mut edit.stamp_size);
                if let Some(plane) = &mut edit.cut {
                    fix3(&mut plane.normal);
                    fix(&mut plane.offset);
                }
                fix3(hit);
            }
            Action::Place { pos, yaw, rot, scale, opening, params, .. } => {
                fix3(pos);
                fix(yaw);
                if let Some(r) = rot {
                    r.iter_mut().for_each(fix);
                }
                fix(scale);
                if let Some(o) = opening {
                    fix3(&mut o.target);
                    fix3(&mut o.normal);
                    fix(&mut o.size);
                }
                params.iter_mut().for_each(fix);
            }
            Action::Cut { hit, dir, .. } => {
                fix3(hit);
                fix3(dir);
            }
            Action::Supply { what: super::projects::Supplied::Pack { kg, .. }, .. } => fix(kg),
            Action::Use { aim, .. } => fix3(aim),
            Action::Fill { kg, .. } => fix(kg),
            Action::Drop { pos, rot } | Action::Release { pos, rot, .. } => {
                fix3(pos);
                rot.iter_mut().for_each(fix);
            }
            Action::Steer { forward, turn, dt } => {
                fix(forward);
                fix(turn);
                fix(dt);
            }
            Action::Interact { at } => fix3(at),
            Action::Move { moves } => {
                for m in moves {
                    fix3(&mut m.to.pos);
                    m.to.rot.iter_mut().for_each(fix);
                    fix3(&mut m.to.scale);
                }
            }
            Action::Become { params, .. } | Action::Upgrade { params, .. } => params.iter_mut().for_each(fix),
            Action::Shove { way, .. } => way.iter_mut().for_each(fix),
            Action::Work { inputs, dt, .. } => {
                fix(dt);
                inputs.axes.iter_mut().for_each(fix);
            }
            Action::Relate { values, from_at, to_at, .. } => {
                values.iter_mut().for_each(fix);
                if let Some(a) = from_at {
                    fix3(a);
                }
                if let Some(a) = to_at {
                    fix3(a);
                }
            }
            Action::Walk { velocity, gaze, .. } => {
                fix3(velocity);
                fix3(&mut gaze.look);
                fix3(&mut gaze.aim);
            }
            Action::Press { gaze } => {
                fix3(&mut gaze.look);
                fix3(&mut gaze.aim);
            }
            Action::Stake { at, half } => {
                fix3(at);
                fix(half);
            }
            Action::TakeBack { at } => fix3(at),
            Action::PutBack { pos, yaw, .. } => {
                fix3(pos);
                fix(yaw);
            }
            _ => {}
        }
    }
}

/// What a change did, in brief: for the log and the inspector.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// Edits and placed elements the world holds afterwards.
    pub edits: usize,
    pub elements: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub promoted: Vec<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub water: bool,
    /// Elements that fell because of it (phase G), in the order they fell.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fell: Vec<u32>,
    /// What it did to the world graph.
    #[serde(default, skip_serializing_if = "GraphDelta::is_empty")]
    pub graph: GraphDelta,
    /// Net material mass deltas `(material, kg)` for the actor (phase H, `world` mode).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inventory: Vec<(Material, f32)>,
    /// What moved (phase P): a solid swept where it was asked, or as far as it went, with what it
    /// carried, left, and pushed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub moved: Vec<super::Moved>,
    /// What each body of parts stepped gained and was given (phase N), for the law that nothing
    /// moves itself (`laws::moved_by_parts`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub driven: Vec<super::Driven>,
    /// What the player is told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<String>,
}

impl Summary {
    /// What was done next (`more`) with it, as one change: what the world holds is as it was left.
    pub fn add(&mut self, more: Summary) {
        fn each(into: &mut Vec<u32>, more: Vec<u32>) {
            for id in more {
                if !into.contains(&id) {
                    into.push(id);
                }
            }
        }
        each(&mut self.added, more.added);
        each(&mut self.removed, more.removed);
        each(&mut self.promoted, more.promoted);
        each(&mut self.fell, more.fell);
        self.water |= more.water;
        self.graph.added.extend(more.graph.added);
        self.graph.removed.extend(more.graph.removed);
        self.inventory.extend(more.inventory);
        self.moved.extend(more.moved);
        self.driven.extend(more.driven);
        (self.edits, self.elements) = (more.edits, more.elements);
        self.said = match (self.said.take().filter(|s| !s.is_empty()), more.said.filter(|s| !s.is_empty())) {
            (Some(a), Some(b)) => Some(format!("{a}; {b}")),
            (a, b) => a.or(b),
        };
    }
}

/// A refused operation or an idempotent retry.
pub(super) enum Refused {
    Unchanged(String),
    Denied(String),
}

/// What came of an action.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Outcome {
    Done(Summary),
    /// Refused, and why: by the rule book, the tool, or the world (nothing there).
    Denied(String),
    /// Nothing to do (the same stamp again, nothing to undo).
    Unchanged(String),
}

impl Outcome {
    /// What to tell the player, if anything.
    pub fn said(&self) -> Option<&str> {
        match self {
            Outcome::Done(s) => s.said.as_deref(),
            Outcome::Denied(r) | Outcome::Unchanged(r) => Some(r),
        }
    }

    pub fn is_done(&self) -> bool {
        matches!(self, Outcome::Done(_))
    }
}

impl World {
    /// Makes the change `action` asks for, as `actor`: checked by the rule book and the tool, made,
    /// and followed by what it entails. Written to the action log if one is open.
    pub fn apply(&mut self, mut actor: Actor<'_>, action: Action) -> Outcome {
        // Part of another action (`clock::together`), it is that one's to write down.
        if self.within.is_some() {
            let outcome = self.make(&mut actor, action);
            if let Some(done) = &mut self.within {
                done.push(outcome.clone());
            }
            return outcome;
        }
        if matches!(action, Action::BeginTick) {
            if self.tick_open {
                return Outcome::Denied("a tick is already open".into());
            }
            let before = self.clock;
            self.begin_tick();
            let outcome = Outcome::Done(self.summary(""));
            let said = (actor.body.feet, actor.body.size, actor.body.yaw);
            self.write_log(actor.id, said, before, &action, &outcome, self.composed().revision());
            return outcome;
        }
        if let Action::Advance { ticks } = action {
            if !(1..=super::MOST_TICKS).contains(&ticks) {
                return Outcome::Denied("invalid clock step".into());
            }
            // The solo window samples the current actor pose before waking
            // elements. Replay gets that same pose from the clock line.
            if self.players.contains_key(actor.id) {
                self.bring_in(actor.id, actor.body);
            }
            for _ in 0..ticks {
                self.advance_lives(Some(&actor));
            }
            return Outcome::Done(self.summary(""));
        }
        // What bobs is met at its rest.
        let bobbing = self.lay_still();
        // Where those it may carry stand: every player but the actor, whom no one else's line moves
        // (and the clock's is everyone's).
        let clocks = matches!(action, Action::Tick { .. });
        let who = actor.id.to_string();
        let stood: Vec<(String, [f64; 3], f32)> =
            self.players.iter().filter(|(p, b)| b.seat.is_none() && (clocks || **p != who)).map(|(p, b)| (p.clone(), b.feet, b.yaw)).collect();
        let outcome = match action {
            // Each is many actions made together, logged as one.
            Action::Tick { .. } | Action::Press { .. } => {
                let (before, clock) = (self.composed().revision(), self.clock);
                let said = (actor.body.feet, actor.body.size, actor.body.yaw);
                let outcome = match &action {
                    Action::Tick { ticks } => self.run_clock(*ticks),
                    Action::Press { gaze } => self.press(&mut actor, *gaze),
                    _ => unreachable!("matched above"),
                };
                self.write_log(actor.id, said, clock, &action, &outcome, before);
                outcome
            }
            action => self.make(&mut actor, action),
        };
        for (p, feet, yaw) in stood {
            let Some(b) = self.players.get(&p).filter(|b| b.seat.is_none() && (b.feet != feet || b.yaw != yaw)) else { continue };
            let carried = self.carried.entry(p).or_default();
            for (by, (is, was)) in carried.by.iter_mut().zip(b.feet.iter().zip(feet)) {
                *by += is - was;
            }
            carried.turned += b.yaw - yaw;
        }
        self.show_bobbing(bobbing);
        outcome
    }

    /// `apply`, for one action alone.
    fn make(&mut self, actor: &mut Actor<'_>, action: Action) -> Outcome {
        // The log line it will be (0 if none is written), so a trace's spans and the log read
        // together (the inspector, phase K).
        let seq = self.log.as_ref().map_or(0, ActionLog::next_seq);
        let _span = info_span!("apply", action = action.name(), seq).entered();
        // A topple under way has ended by the time anything else is done, seen or not: so a world
        // replayed without frames between its actions is the world that was played.
        self.finish_all_falls(None);
        // Where the world last knew the actor's body: moved since (by their window, or by this
        // action), what rested on it is shaken.
        let was = self.players.get(actor.id).map(|b| (b.feet, b.size));
        // The actor is in the world, with what the world did to their body since (R1). Settling
        // further is no one's doing.
        if self.within.is_none() && !matches!(action, Action::Settle) {
            self.bring_in(actor.id, actor.body);
        }
        // A character is held to the caps where its body now stands, before it does anything there
        // (the window asks every frame; a replayed log asks here, where the body was).
        if !matches!(action, Action::Settle) {
            let _ = self.hold_to_caps(actor.id, actor.body);
        }
        let before = self.composed().revision();
        let (edits_before, water_before) = (self.edits.len(), self.water.revision());
        let feet = actor.body.feet;
        let size = actor.body.size;
        let yaw = actor.body.yaw;
        let id = actor.id.to_string();
        let clock = self.clock;
        self.journal = GraphDelta::default();
        self.inv_journal.clear();
        self.pending = Default::default();
        let pushed = self.history.pushed;
        // What the clock uses up or cuts is no one's to undo, nor what falls of it (nor returning a carried item).
        self.history.muted = matches!(action, Action::Toil { .. } | Action::Return);
        // Run the resolved action through the ordinary dispatch, refit,
        // support and history paths. The log retains the whole request.
        let request = action;
        let prepared = self.prepare_project(actor, &request);
        let planned = match (&request, &prepared) {
            (Action::BuildStep { project, step, found: false, .. }, Ok(_)) => self.planned(*project, step),
            _ => None,
        };
        // A stroke becomes the ordinary change it makes, under the same guards.
        let struck = match &request {
            Action::Use { id, stroke, aim } => Some(self.aim_stroke(actor, *id, *stroke, *aim)),
            _ => None,
        };
        // What a step of a project is dug with, found before the ground is changed.
        let digs = match (&request, &planned) {
            (Action::BuildStep { project, .. }, Some(Action::Sculpt { edit, tool, .. })) if edit.op == Op::Carve && self.project(*project).is_some_and(|p| p.is_real()) => self.digging(actor.id, edit, *tool).ok(),
            _ => None,
        };
        let struck_action = struck.as_ref().and_then(|s| s.as_ref().ok()).and_then(|s| s.action.clone());
        let action = planned.as_ref().or(struck_action.as_ref()).unwrap_or(&request);
        let planned_carve = matches!(request, Action::BuildStep { .. });
        // A protected edit and all it sets in motion commit together. Keep
        // the initiating actor through continuations, including delegated cuts.
        let physical = matches!(
            action,
            Action::Sculpt { .. } | Action::Cut { .. } | Action::Remove { .. } | Action::Grab { .. } | Action::Place { .. } | Action::Drop { .. } | Action::Shove { .. } | Action::PutBack { .. } | Action::Unrelate { .. } | Action::Upgrade { id: Some(_), .. }
                | Action::Hold { .. } | Action::Release { .. } | Action::Fit { .. } | Action::Unfit { .. }
        );
        let terrain = matches!(action, Action::Sculpt { target: SculptTarget::Terrain { .. }, .. });
        let excavation = terrain && matches!(action, Action::Sculpt { edit, .. } if edit.op == Op::Carve)
            && self.placed.iter().any(|pl| self.protected_owner(pl.id, &id).is_some());
        let boundaries = physical && (self.stakes().any(|(p, s)| p != id && !s.guests.contains(id.as_str()))
            || self.rules.plots.iter().any(|p| !p.is_owner(&id))
            || self.rules.areas.iter().any(|a| a.policy_of(&id).is_some_and(|p| !crate::rules::size_allowed(p.place_max, size))));
        let refit = terrain && self.graph.of_kind(crate::graph::Kind::Fills).next().is_some();
        let guard = (boundaries || excavation || refit || (physical && planned_carve))
            .then_some(super::falls::Guard { who: &id, size, excavation, boundaries });
        let rollback = guard.map(|_| {
            let c = &self.changes;
            (self.state(), self.dirty, (c.composed.len(), c.layers.len(), c.said.len(), c.told.len(), c.falls.len()))
        });
        let mut refused = None;
        let belt = self.belt_refused(&request);
        let mut outcome = match action {
            _ if belt.is_some() => Outcome::Denied(belt.unwrap_or_default()),
            Action::StartProject { .. } | Action::BuildStep { .. } | Action::ReviseProject { .. } | Action::CancelProject { .. } => match &prepared {
                Err(Refused::Unchanged(why)) => Outcome::Unchanged(why.clone()),
                Err(Refused::Denied(why)) => Outcome::Denied(why.clone()),
                Ok(_) => {
                    self.history.push(WorldAction::Related);
                    Outcome::Done(self.summary("project recorded"))
                }
            },
            Action::Supply { what, .. } => match (&prepared, what) {
                (Err(Refused::Unchanged(why)), _) => Outcome::Unchanged(why.clone()),
                (Err(Refused::Denied(why)), _) => Outcome::Denied(why.clone()),
                (Ok(_), super::projects::Supplied::Pack { material, kg }) => {
                    self.record_inventory(actor.id, *material, -kg);
                    self.history.push(WorldAction::Related);
                    Outcome::Done(self.summary(format!("brought {} of {}", crate::cut::format_mass(*kg), material.name())))
                }
                (Ok(_), super::projects::Supplied::Thing { id }) => self.remove(actor, *id),
            },
            Action::Sculpt { edit, hit, tool, target } => self.sculpt(actor, *edit, *hit, *tool, *target, planned_carve),
            Action::Place { module, pos, yaw, rot, scale, fitted, opening, seed, params } => {
                self.place(actor, module, *pos, *yaw, *rot, *scale, *fitted, *opening, *seed, params)
            }
            Action::Remove { id } => self.remove(actor, *id),
            Action::Cut { id, hit, dir, tool, material } => self.cut(actor, *id, *hit, *dir, *tool, *material),
            Action::Grab { id } => self.grab(actor, *id),
            Action::Drop { pos, rot } => self.drop_held(actor, *pos, *rot),
            Action::Return => self.return_held(actor.id),
            Action::Pilot { id } => self.pilot(actor.id, *id),
            Action::Steer { forward, turn, dt } => self.steer(actor, *forward, *turn, *dt),
            Action::Interact { at } => self.may_interact(actor, *at),
            Action::Move { moves } => self.move_asked(actor, moves),
            Action::SetMode { mode } => self.set_mode(actor, *mode),
            Action::Become { module, params, seed } => self.become_character(actor, module, params, *seed),
            Action::Unbecome => self.unbecome(actor),
            Action::Upgrade { id, module, from, to, params, parted } => self.upgrade(actor, *id, module, from, to, params, parted),
            Action::Hold { id, hand, grip } => self.hold(actor, *id, *hand, *grip),
            Action::Release { hand, pos, rot } => self.release(actor, *hand, *pos, *rot),
            Action::Use { .. } => match &struck {
                Some(Err(why)) => Outcome::Denied(why.clone()),
                Some(Ok(s)) => match s.kindles {
                    Some(target) => {
                        let scale = self.find(s.id).map_or(1.0, |pl| pl.scale);
                        let watts = self.workings_of(s.id).and_then(|w| w.hearth).map_or(2_000.0, |h| h.watts) * scale * scale;
                        self.kindle(actor.id, target, watts * s.stroke.every as f32 / super::TICK_HZ)
                    }
                    None => Outcome::Denied("nothing to do".into()),
                },
                None => unreachable!("a stroke is aimed before it is made"),
            },
            Action::Fit { id, to, socket } => self.fit(actor, *id, *to, *socket),
            Action::Unfit { id } => self.unfit(actor, *id),
            Action::Couple { from, to, on } => self.couple(actor, *from, *to, *on),
            Action::Fill { id, material, kg } => self.fill(actor, *id, *material, *kg),
            Action::Toil { steps } => self.toil(*steps),
            Action::Shove { id, way } => self.shove(actor, *id, *way),
            Action::Sit { id, seat } => self.sit(actor, *id, *seat),
            Action::Work { id, control, inputs, dt } => self.work(actor, *id, *control, inputs, *dt),
            Action::Leave => self.leave(actor),
            Action::Relate { kind, from, to, values, from_at, to_at } => self.relate_declared(actor, kind, from, to, values, *from_at, *to_at),
            Action::Unrelate { kind, from, to } => self.unrelate_declared(actor, kind, from, to),
            Action::Drive { ticks } => self.drive(actor, *ticks),
            Action::Draw => self.draw(actor),
            Action::Join => Outcome::Done(self.summary(format!("{} is in the world", actor.id))),
            Action::Depart => self.depart(actor),
            Action::Walk { velocity, on, gaze } => self.walk(actor, *velocity, *on, *gaze),
            Action::Tick { .. } | Action::BeginTick | Action::Advance { .. } | Action::Press { .. } => Outcome::Denied("it is no part of another action".into()),
            Action::Stake { at, half } => self.stake(actor, *at, *half),
            Action::Unstake { whose } => self.unstake(actor, whose.as_deref()),
            Action::Welcome { who, may } => self.welcome(actor, who, *may),
            Action::TakeBack { at } => self.take_back(actor, *at),
            Action::Rule { land, change } => self.rule_land(actor, *land, change),
            Action::Reactivate { id, generation } => self.reactivate(actor, *id, *generation),
            Action::Pause { id, paused, family } => self.pause(actor, *id, *paused, *family),
            Action::Lock { id, locked } => self.lock(actor, *id, *locked),
            Action::Notice { id, given } => self.give_notice(actor, *id, *given),
            Action::SendBack { id } => self.send_back(actor, *id),
            Action::Clear { id } => self.clear_route(actor, *id),
            Action::PutBack { id, pos, yaw } => self.put_back(actor, *id, *pos, *yaw),
            Action::Claim { tile } => self.claim(actor, *tile),
            Action::Unclaim { tile } => self.unclaim(actor, *tile),
            Action::Undo => self.undo(actor),
            Action::Redo => self.redo(actor),
            Action::Settle => match self.unsettled {
                Some(_) => Outcome::Done(Summary { edits: self.edits.len(), elements: self.placed.len(), ..Summary::default() }),
                None => Outcome::Unchanged("nothing to settle".into()),
            },
        };
        if let (Some(Ok(struck)), Outcome::Done(_)) = (&struck, &outcome) {
            self.pay_stroke(struck);
        }
        if let (Some(d), Outcome::Done(_)) = (digs, &outcome) {
            self.pay_digging(d);
        }
        // Capture the placement before settling can add unrelated pieces.
        let project_change = if let (Ok(Some(mut change)), Outcome::Done(summary)) = (prepared, &outcome) {
            if let super::projects::Change::Step { component, .. } = &mut change && matches!(action, Action::Place { .. }) {
                *component = Some(summary.added[0]);
            }
            self.change_project(&change, true);
            Some(change)
        } else {
            None
        };
        // Undone or redone, what was left unsettled is left as it is (it went with what was undone,
        // or is settled as it was when redone).
        if matches!(action, Action::Undo | Action::Redo | Action::TakeBack { .. }) && outcome.is_done() {
            self.unsettled = None;
        }
        if refit && outcome.is_done()
            && let Some(edit) = self.edits.edits().last().copied()
            && let Err(why) = self.refit_openings(&edit)
        {
            refused = Some(why);
        }
        // What comes to rest settles about them where they are now: set down at their own feet, a thing
        // lifted them onto itself, and was held to lie on who had stood there.
        let stood = guard.and_then(|_| self.players.get(&id).cloned());
        if let Some(b) = self.players.get_mut(&id)
            && b.feet != actor.body.feet
        {
            b.feet = actor.body.feet;
        }
        // What rested on the actor is shaken if they moved, changed size, or left: a walk that
        // stepped out from under something has done something, which settles.
        if refused.is_none() && !matches!(outcome, Outcome::Denied(_))
            && !matches!(action, Action::Settle)
            && (was.is_some_and(|w| w != (actor.body.feet, actor.body.size)) || matches!(action, Action::Depart))
            && self.shake_off(&id)
            && !outcome.is_done()
        {
            outcome = Outcome::Done(self.summary(String::new()));
        }
        // What it shook settles: what came apart, and what fell (undone with it).
        // A move, paddle stroke, or character swap settles only what it left or dropped.
        let moving = matches!(
            action,
            Action::Steer { .. } | Action::Move { .. } | Action::Become { .. } | Action::Unbecome | Action::Upgrade { .. } | Action::Sit { .. } | Action::Work { .. } | Action::Leave | Action::Drive { .. } | Action::Toil { .. } | Action::Draw | Action::Walk { .. } | Action::Couple { .. } | Action::Fill { .. }
        );
        let mut settled_any = false;
        if refused.is_none() && outcome.is_done()
            && !matches!(
                action,
                Action::StartProject { .. } | Action::BuildStep { .. } | Action::ReviseProject { .. } | Action::CancelProject { .. } | Action::Undo | Action::Redo | Action::TakeBack { .. } | Action::SetMode { .. } | Action::Rule { .. } | Action::Reactivate { .. } | Action::Pause { .. } | Action::Lock { .. } | Action::Notice { .. } | Action::Claim { .. } | Action::Unclaim { .. } | Action::Join
            )
            && (!moving || self.pending.any())
        {
            settled_any = true;
            let settled = self.settle_support(guard).unwrap_or_else(|why| {
                refused = Some(why);
                Default::default()
            });
            if let Outcome::Done(summary) = &mut outcome
                && !(settled.added.is_empty() && settled.fell.is_empty())
            {
                summary.added.extend(settled.added);
                summary.removed.extend(settled.removed);
                summary.edits = self.edits.len();
                summary.elements = self.placed.len();
                let mut names: Vec<String> = Vec::new();
                for &id in &settled.fell {
                    let name = self.element_name(id);
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
                if !names.is_empty() && !matches!(action, Action::Settle) {
                    let fell = format!("{} fell", names.join(", "));
                    summary.said = Some(match summary.said.take() {
                        Some(s) if !s.is_empty() => format!("{s}; {fell}"),
                        _ => fell,
                    });
                }
                summary.fell = settled.fell;
            }
        }
        if refused.is_none() && outcome.is_done() && guard.is_some()
            && let Some(super::projects::Change::Step { id, index, .. }) = &project_change
        {
            // The window can still show a falling solid at its starting point.
            self.finish_all_falls(None);
            refused = self.check_surveys(*id, *index).err();
        }
        let rolled_back = refused.is_some();
        if let Some(why) = refused {
            let (state, dirty, (composed, layers, said, told, falls)) = rollback.expect("checked changes keep their starting state");
            if let Err(e) = self.restore(&state) {
                self.say(format!("the world could not be put back: {e:#}"));
            } else {
                // Neither the failed edit nor its reversal reached the window.
                self.changes.composed.truncate(composed);
                self.changes.layers.truncate(layers);
                self.changes.said.truncate(said);
                self.changes.told.truncate(told);
                self.changes.falls.truncate(falls);
                self.dirty = dirty;
            }
            if let Some(body) = stood {
                *actor.body = body.clone();
                self.players.insert(id.clone(), body);
            }
            outcome = Outcome::Denied(why);
        }
        self.pending = Default::default();
        // What is held and fitted, and what no longer is.
        let may_change_held = !matches!(
            action,
            Action::Walk { .. }
                | Action::Fill { .. }
                | Action::Couple { .. }
                | Action::Pause { .. }
                | Action::Lock { .. }
                | Action::Rule { .. }
                | Action::SetMode { .. }
                | Action::Stake { .. }
                | Action::Unstake { .. }
                | Action::Welcome { .. }
                | Action::Notice { .. }
                | Action::Claim { .. }
                | Action::Unclaim { .. }
                | Action::Join
                | Action::Reactivate { .. }
        );
        if (may_change_held || settled_any) && (outcome.is_done() || rolled_back) {
            self.sync_held();
        }
        self.history.muted = false;
        // What changed about a body of parts wakes it (phase N).
        if outcome.is_done()
            && !matches!(action, Action::Drive { .. } | Action::Work { .. } | Action::SetMode { .. } | Action::Rule { .. } | Action::Reactivate { .. } | Action::Pause { .. } | Action::Lock { .. } | Action::Notice { .. } | Action::Claim { .. } | Action::Unclaim { .. })
        {
            self.wake_after(action, &outcome, edits_before, water_before);
        }
        // Whoever sits in something is where its seat now is (it may have moved, or be gone): the
        // actor, and every other player.
        self.follow_seat(&id, actor.body);
        if !matches!(action, Action::Depart) && self.players.contains_key(&id) {
            self.players.insert(id.clone(), actor.body.clone());
        }
        self.follow_others_seats(&id);
        let joined = (self.history.pushed - pushed) as usize;
        self.history.join_last(joined);
        // Settling further continues what was left: undone and redone with it.
        if matches!(action, Action::Settle)
            && joined > 0
            && let Some(done) = self.history.undo.last_mut()
        {
            Arc::make_mut(done).continues = true;
        }
        // What it did to the graph and player inventories goes with its undo, and is said in its outcome.
        let delta = self.take_journal();
        let inv_delta = self.take_inv_journal();
        if self.history.pushed != pushed
            && let Some(done) = self.history.undo.last_mut()
        {
            let done = Arc::make_mut(done);
            done.project = project_change;
            done.graph = delta.clone();
            done.inventory = inv_delta.clone();
        }
        // Its change is the actor's (settling further, the change's it continues), and what of
        // others' undoing it meets is no longer redone (R1).
        if self.history.pushed != pushed {
            let n = self.history.undo.len();
            let author = match n {
                2.. if self.history.undo[n - 1].continues => self.history.undo[n - 2].author.clone(),
                _ => id.clone(),
            };
            Arc::make_mut(&mut self.history.undo[n - 1]).author = author;
            if !self.in_clock {
                self.after_new_change();
                self.keep_stakes(&id, feet);
                self.keep_land(&id, feet.map(|c| c as f32));
            }
        }
        if let Outcome::Done(summary) = &mut outcome {
            summary.graph = delta;
            summary.inventory = inv_delta.iter().filter(|(p, _, _)| p == &id).map(|(_, m, kg)| (*m, *kg)).collect();
        }
        // A move that moved nothing changed nothing: a script asking its raft into the shelf it
        // rests against again and again is not logged each time.
        let unlogged = matches!(action, Action::Move { .. } | Action::Drive { .. } | Action::Toil { .. } | Action::Draw) && !outcome.is_done();
        if !unlogged && self.within.is_none() {
            self.write_log(&id, (feet, size, yaw), clock, &request, &outcome, before);
        }
        outcome
    }

    /// Why `asked` may not be done with the tools of the belt, if the rule book asks for real ones
    /// (`RuleBook::real_tools`): what digs, breaks or saws is a tool in a hand or a machine.
    fn belt_refused(&self, asked: &Action) -> Option<String> {
        if self.rules.real_tools.unwrap_or(0) == 0 {
            return None;
        }
        let deed = match asked {
            Action::Sculpt { edit, .. } if edit.op == Op::Carve => "digging",
            Action::Cut { .. } => "sawing",
            _ => return None,
        };
        Some(format!("{deed} here takes a tool in your hand, or a machine"))
    }

    /// Writes down what was asked and what came of it, if a log is open.
    pub(super) fn write_log(&mut self, id: &str, (feet, size, yaw): ([f64; 3], f32, f32), clock: u64, action: &Action, outcome: &Outcome, before: u64) {
        let Some(log) = &mut self.log else { return };
        let after = self.region.log.revision();
        if let Err(e) = log.write(id, feet, size, yaw, clock, action, outcome, before, after) {
            self.changes.said.push(format!("action log failed: {e}"));
            self.log = None;
        }
    }

    /// Applies `action`, then settles all it left unsettled (`Action::Settle`, as the window does
    /// a frame at a time): what it did in the end, the settling's additions, removals, falls and
    /// graph changes with its own. For tests and tools that want a world at rest after each action.
    pub fn apply_settled(&mut self, actor: Actor<'_>, action: Action) -> Outcome {
        let mut outcome = self.apply(Actor { id: actor.id, body: &mut *actor.body }, action);
        while self.unsettled() {
            let more = self.apply(Actor { id: actor.id, body: &mut *actor.body }, Action::Settle);
            if let (Outcome::Done(s), Outcome::Done(m)) = (&mut outcome, more) {
                s.add(m);
            }
        }
        outcome
    }

    pub(super) fn summary(&self, said: impl Into<String>) -> Summary {
        Summary { edits: self.edits.len(), elements: self.placed.len(), said: Some(said.into()), ..Summary::default() }
    }

    fn set_mode(&mut self, actor: &Actor<'_>, mode: WorldMode) -> Outcome {
        if self.mode == mode {
            return Outcome::Unchanged(format!("already in {} mode", mode.name()));
        }
        // The mode holds for everyone in the world: only who owns all of it may change it; a world
        // shared with wilderness in it (a landscape's, or a tile no one claimed) is no one's.
        let wild = self.shared() && (self.landscape.is_some() || self.tiles.iter().any(|t| self.rules.area_policy(t.at).is_none_or(|a| !a.is_claimed())));
        if let Err(denial) = self.rules.check_world_in(actor.id, wild) {
            return Outcome::Denied(denial.reason);
        }
        self.mode = mode;
        self.dirty = true;
        Outcome::Done(self.summary(format!("mode: {} (tool: {})", mode.name(), mode.default_tool().short_name())))
    }

    /// Whether `stroke` (in `target`'s frame: the world, or the element's own) is the stamp last made there.
    fn is_duplicate_stamp(&self, target: SculptTarget, stroke: &Edit) -> bool {
        match target {
            SculptTarget::Terrain { .. } => self.edits.edits().last() == Some(stroke),
            SculptTarget::Element(id) => self.find(id).is_some_and(|pl| pl.local_edits.last() == Some(stroke)),
        }
    }

    /// Why the element `id` cannot be sculpted as itself.
    fn unsculptable(&mut self, id: u32) -> Outcome {
        let Some(pl) = self.find(id).cloned() else { return Outcome::Denied(format!("no element #{id} to sculpt")) };
        if self.is_sdf_element(&pl) {
            return Outcome::Denied("an SDF landform is sculpted as terrain".into());
        }
        match self.catalog.mesh_sdf_of(&pl) {
            Err(e) => Outcome::Denied(format!("sculpt error: {e}")),
            _ => Outcome::Denied(format!("{} has no solid to sculpt", self.element_name(id))),
        }
    }

    fn sculpt(&mut self, actor: &mut Actor<'_>, mut edit: Edit, hit: [f32; 3], tool: Tool, target: SculptTarget, planned: bool) -> Outcome {
        if edit.cut.is_some() {
            return Outcome::Denied("a cut mask can only be made by a split".into());
        }
        if let Err(e) = edit.validate() {
            return Outcome::Denied(format!("sculpt error: {e}"));
        }
        // Mode rules (`WORLD_PLAN.md`, phase H), in the mode where the stroke is (V: a tile's own,
        // for its owners and those they give roles, if the stroke stays in it).
        let (lo, hi) = edit.influence_bounds();
        let mode = self.mode_at(actor.id, lo, hi);
        if mode == WorldMode::World {
            if tool == Tool::All {
                return Outcome::Denied("Workshop tool (all) is only available in workshop mode — switch to Saw, Pickaxe, or Shovel".into());
            }
            if edit.op == Op::Carve && edit.material.is_some() {
                return Outcome::Denied("carving cannot repaint walls in world mode".into());
            }
        }
        // Record the tool that made this edit, and the mode it was made in, so saves and replays
        // can verify it again under the rules it was made by. Any spared box is computed by the
        // engine below, never taken from the caller.
        edit.tool = tool;
        edit.mode = mode;
        edit.spare = None;
        // A course stays passable on every tile, by its owner too (V).
        if matches!(target, SculptTarget::Terrain { .. })
            && let Some(why) = self.stroke_blocks_route(&edit)
        {
            return Outcome::Denied(why);
        }
        // A stroke on the ground that reaches from outside into one plot where it may not be made
        // carves about it (`WORLD_PLAN.md`, V: a person's brush beside a tiny's reserve).
        if matches!(target, SculptTarget::Terrain { .. })
            && let Some(sp) = self.spare_needed(actor.id, actor.body.size, &edit)
        {
            if planned {
                return Outcome::Denied("project cut would leave a protected volume".into());
            }
            edit.spare = Some(sp);
        }

        // What the stroke is checked against: only what it changes. A stroke on an element carves
        // that element alone (in its own frame), so the ground under it neither yields nor refuses.
        let brush = match target {
            SculptTarget::Element(id) => match self.element_brush(id) {
                Some(b) => Some(b),
                None => return self.unsculptable(id),
            },
            SculptTarget::Terrain { .. } => None,
        };
        let (mut stroke, stroke_hit) = match &brush {
            Some((tf, ..)) => (world_edit_to_local(&edit, *tf), tf.world_to_local_point(hit)),
            None => (edit, hit),
        };
        // The same stamp as the last changes nothing but the log.
        if self.is_duplicate_stamp(target, &stroke) {
            return Outcome::Unchanged(String::new());
        }
        let near = match (target, &brush) {
            (SculptTarget::Terrain { aimed }, None) => self.solids_near(&edit, aimed),
            _ => Vec::new(),
        };

        // Whole-brush tool check and material economy (`WORLD_PLAN.md`, phase H).
        let mut carve_yield = [0.0f32; Material::ALL.len()];
        let mut add_cost: Option<(Material, f32)> = None;
        let mut shrink_note: Option<String> = None;
        match edit.op {
            Op::Carve => {
                let _span = info_span!("tool").entered();
                // A terrain stroke with nothing placed in its reach may take only what the tool may
                // (`Edit::only`): its field is then made of the areas and edits alone, as a save
                // opened makes it again.
                let may_mask = brush.is_none() && near.is_empty() && !self.sdf_elements_near(&stroke);
                let check = check_carve_brush(tool, stroke, stroke_hit, &mut recorded_target(&mut self.region, &brush, &near), may_mask);
                match check {
                    Ok(BrushCheck::Ok { yield_kg }) => carve_yield = yield_kg,
                    // A reduced stroke is useful by hand, but cannot earn a
                    // receipt for the entire approved excavation.
                    Ok(BrushCheck::Shrunk { blocked, .. } | BrushCheck::Masked { blocked, .. }) if planned => {
                        return Outcome::Denied(format!("the {} does not dig the {} that is there, and it is all to be dug", tool.short_name(), blocked.name()));
                    }
                    Ok(BrushCheck::Shrunk { edit: shrunk, blocked, yield_kg }) => {
                        stroke = shrunk;
                        carve_yield = yield_kg;
                        let radius = brush.as_ref().map_or(1.0, |(tf, ..)| tf.scale) * stroke.shape.radius();
                        shrink_note = Some(format!("{} stopped at {} — shrunk brush to {}", tool.short_name(), blocked.name(), length(radius)));
                        if self.is_duplicate_stamp(target, &stroke) {
                            return Outcome::Unchanged(String::new());
                        }
                    }
                    Ok(BrushCheck::Masked { edit: masked, blocked, yield_kg }) => {
                        stroke = masked;
                        carve_yield = yield_kg;
                        shrink_note = Some(format!("{} leaves the {} and takes the rest", tool.short_name(), blocked.name()));
                    }
                    Ok(BrushCheck::Refused { reason, .. }) => return Outcome::Denied(reason),
                    Err(e) => return Outcome::Denied(format!("tool check failed: {e}")),
                }
                // What an element yields is what it is carved to now, not only what was recorded.
                if self.counts_material_in(mode)
                    && let Some((tf, sdf, _, carving)) = &brush
                {
                    match carve_yield_kg(&stroke, &mut BrushTarget::Element { sdf, edits: carving, scale: tf.scale }) {
                        Ok(y) => carve_yield = y,
                        Err(e) => return Outcome::Denied(format!("tool check failed: {e}")),
                    }
                }
            }
            Op::Add if mode == WorldMode::World => {
                let _span = info_span!("tool").entered();
                let mat = edit.material.unwrap_or(Material::Soil);
                if let Err(reason) = tool.can_add(mat) {
                    return Outcome::Denied(reason);
                }
                // Without the economy, what is built is made out of nothing.
                if self.rules.economy {
                    let need = match &brush {
                        Some((tf, sdf, _, carving)) => estimate_add_mass_kg(&stroke, mat, &mut BrushTarget::Element { sdf, edits: carving, scale: tf.scale }),
                        None => estimate_add_mass_kg(&stroke, mat, &mut recorded_target(&mut self.region, &brush, &near)),
                    };
                    let need_kg = match need {
                        Ok(kg) => kg,
                        Err(e) => return Outcome::Denied(format!("material check failed: {e}")),
                    };
                    if need_kg > 0.0 {
                        let mut preview = self.inventory(actor.id);
                        if let Err(reason) = preview.take(mat, need_kg) {
                            return Outcome::Denied(reason);
                        }
                        add_cost = Some((mat, need_kg));
                    }
                }
            }
            // Workshop mode: any tool adds, for free.
            Op::Add => {}
        }

        let mut outcome = match (target, &brush) {
            (SculptTarget::Element(id), Some((tf, ..))) => {
                let world = if stroke == world_edit_to_local(&edit, *tf) { edit } else { local_edit_to_world(&stroke, *tf) };
                self.sculpt_element(actor, id, world, stroke)
            }
            (SculptTarget::Terrain { aimed }, _) => self.sculpt_terrain(actor, stroke, aimed),
            (SculptTarget::Element(id), None) => self.unsculptable(id),
        };
        if let Outcome::Done(summary) = &mut outcome {
            if self.counts_material_in(mode) {
                let share = if edit.op == Op::Carve { self.share_kept(actor, carve_yield.iter().sum()) } else { 0.0 };
                for m in Material::ALL {
                    let kg = carve_yield[m as usize] * share;
                    if edit.op == Op::Carve && kg > 0.0 {
                        self.record_inventory(actor.id, m, kg);
                    }
                }
                if edit.op == Op::Carve && share < 1.0 {
                    let left = carve_yield.iter().sum::<f32>() * (1.0 - share);
                    summary.said = Some(match summary.said.take() {
                        Some(s) if !s.is_empty() => format!("{s}; {} left lying: your pack is full", crate::cut::format_mass(left)),
                        _ => format!("{} left lying: your pack is full", crate::cut::format_mass(left)),
                    });
                }
                if let Some((mat, kg)) = add_cost {
                    // Taken as far as the pack holds (the check allowed a rounding's slack).
                    self.record_inventory(actor.id, mat, -kg);
                }
            }
            if let Some(note) = shrink_note {
                summary.said = Some(match summary.said.take() {
                    Some(s) if !s.is_empty() => format!("{note}; {s}"),
                    _ => note,
                });
            }
        }
        outcome
    }

    /// How much of `dug` kilograms the actor's pack takes, 0 to 1: all of it, but where tools are real
    /// (`RuleBook::real_tools`), only as much as they can carry beside what they have.
    fn share_kept(&self, actor: &Actor<'_>, dug: f32) -> f32 {
        if self.rules.real_tools.unwrap_or(0) == 0 || dug <= 0.0 {
            return 1.0;
        }
        let room = self.player_strength_kg(actor.id, actor.body.size) - self.inventory_mass_kg(actor.id);
        (room / dug).clamp(0.0, 1.0)
    }

    /// Whether any placed SDF element reaches within the grid a carve's field would cover (its
    /// bounds and a cell about them): the field is made without them, so it is not used there.
    fn sdf_elements_near(&self, edit: &Edit) -> bool {
        let (lo, hi) = edit.influence_bounds();
        let pad = (0..3).map(|a| hi[a] - lo[a]).fold(0.0f32, f32::most) * 0.1;
        let log = self.composed();
        log.sdf_elements.iter().any(|e| (0..3).all(|a| e.world_hi[a] + e.world_blend >= lo[a] - pad && e.world_lo[a] - e.world_blend <= hi[a] + pad))
    }

    /// The field of a carve that takes only some materials (`MaskField::bake`), made from the areas
    /// and the edits so far, each applied exactly: what opening the save makes again.
    pub(crate) fn bake_mask(&mut self, edit: &Edit) -> crate::Result<Arc<MaskField>> {
        let _span = info_span!("mask").entered();
        let edits = self.edits.clone();
        let mut before = crate::edit::Edited::new(&mut self.region.region, &*edits);
        Ok(Arc::new(MaskField::bake(&mut before, edit)?))
    }

    /// Sculpts the element `id` itself: `edit` in world space, `local_edit` the same in its frame.
    fn sculpt_element(&mut self, actor: &Actor<'_>, id: u32, edit: Edit, local_edit: Edit) -> Outcome {
        let Some(pl) = self.find(id).cloned() else { return Outcome::Denied(format!("no element #{id} to sculpt")) };
        if let Some(why) = self.in_use(id, actor.id).or_else(|| self.seat_in_use(id)) {
            return Outcome::Denied(why);
        }
        {
            let _span = info_span!("rules").entered();
            let check = Rule::SculptElement { at: edit.center, player_size: actor.body.size, owner: self.owner_of(id), given: &self.given_of(id), locked: self.is_locked(id) };
            if let Err(denial) = self.check_rule(actor.id, &check) {
                return Outcome::Denied(denial.reason);
            }
            if let Some(why) = self.staked_off_thing(actor.id, id).or_else(|| self.common_crossing(id)) {
                return Outcome::Denied(why);
            }
            // A carve may bring down what rests on it; adding to it does not.
            if edit.op == Op::Carve
                && let Some(why) = self.others_rest_on(actor.id, id)
            {
                return Outcome::Denied(why);
            }
        }
        let edit_idx = self.edits.len();
        let tf = pl.transform();
        let newly_promoted = (!pl.is_promoted()).then_some(edit_idx);
        let pos = self.index_of(id).unwrap();
        {
            let _span = info_span!("edit_log").entered();
            self.placed[pos].local_edits.push(local_edit);
        }
        self.dirty = true;
        if let Some(idx) = newly_promoted {
            self.set_promoted(id, Some(idx));
            let bounds = self.sdf_bounds_of(&self.placed[pos]).into_iter().map(|b| (tf, b)).collect();
            self.commit(Invalidation::Some { edits: vec![edit], bounds, water: None });
        } else {
            self.commit(Invalidation::edit(edit));
        }
        self.history.push(WorldAction::ElementSdfEdit { id, edit: local_edit, newly_promoted });
        if edit.op == Op::Carve && self.worth_asking(id, edit.shape.radius() + edit.blend) {
            self.pending.reshaped.insert(id);
            self.shaken(id);
        }
        let name = self.element_name(id);
        let mut summary = self.summary(if newly_promoted.is_some() {
            format!("{name} sculpted (still choppable & carriable)")
        } else {
            format!("{name} sculpted")
        });
        summary.promoted = newly_promoted.map(|_| id).into_iter().collect();
        Outcome::Done(summary)
    }

    fn sculpt_terrain(&mut self, actor: &mut Actor<'_>, edit: Edit, aimed: Option<u32>) -> Outcome {
        let size = actor.body.size;
        let (lo, hi) = edit.influence_bounds();
        {
            let _span = info_span!("rules").entered();
            if let Some(why) = self.terrain_refused(actor.id, size, &edit) {
                return Outcome::Denied(why);
            }
        }
        // Soil added buries no other player and nothing placed (I2); whoever adds it is lifted.
        if edit.op == Op::Add
            && let Some(why) = self.buries(super::buried::Change::Stroke(&edit), &[actor.id])
        {
            return Outcome::Denied(why);
        }
        // A carve that opens onto water below its level floods (it, and any dry carve it joins).
        let water_before = self.water.clone();
        let water_bounds = if edit.op == Op::Carve && self.check_rule(actor.id, &Rule::ModifyWater { lo, hi, player_size: size }).is_ok() {
            let _span = info_span!("water").entered();
            let mut next = (*self.water).clone();
            match next.expand_from_carve(&mut self.region, &self.edits, &edit, Some(actor.id.to_string())) {
                Ok(Some(bounds)) => {
                    self.water = Arc::new(next);
                    Some(bounds)
                }
                _ => None,
            }
        } else {
            None
        };
        if let Some(bounds) = &water_bounds
            && self.staked_off(actor.id, bounds).is_some()
        {
            self.water = water_before;
            return Outcome::Denied("it would let water into another's plot".into());
        }
        // Carving (never adding) beside a scene element promotes it, so the carve cuts it.
        let edit_idx = self.edits.len();
        let (promoted_ids, promo_bounds, promo_names) =
            if edit.op == Op::Carve { self.promote_overlapping_scene_elements(&edit, aimed, edit_idx) } else { (Vec::new(), Vec::new(), Vec::new()) };
        let carved = self.carved_by_edit(&edit, &promoted_ids.iter().map(|&(id, _)| id).collect::<Vec<_>>());
        if let Some(why) = carved.iter().filter_map(|n| match n { crate::graph::Node::Element(id) => Some(*id), _ => None }).find_map(|id| self.others_rest_on(actor.id, id)) {
            self.water = water_before;
            let demote: Vec<_> = promoted_ids.iter().map(|&(id, _)| (id, None)).collect();
            self.set_elements_promoted(&demote);
            return Outcome::Denied(why);
        }
        let mut next = (*self.edits).clone();
        let mask = match edit.only {
            Some(_) => match self.bake_mask(&edit) {
                Ok(field) => Some(field),
                Err(e) => {
                    self.water = water_before;
                    let demote: Vec<_> = promoted_ids.iter().map(|&(id, _)| (id, None)).collect();
                    self.set_elements_promoted(&demote);
                    return Outcome::Denied(format!("sculpt error: {e}"));
                }
            },
            None => None,
        };
        let pushed = {
            let _span = info_span!("edit_log").entered();
            match &mask {
                Some(field) => next.push_masked(edit, field.clone()),
                None => next.push(edit),
            }
        };
        if let Err(e) = pushed {
            self.water = water_before;
            let demote: Vec<_> = promoted_ids.iter().map(|&(id, _)| (id, None)).collect();
            self.set_elements_promoted(&demote);
            return Outcome::Denied(format!("sculpt error: {e}"));
        }
        self.edits = Arc::new(next);
        self.record_edit_author(actor.id);
        self.dirty = true;
        self.history.push(WorldAction::SdfEdit { edit, index: edit_idx, promoted_ids: promoted_ids.clone(), mask });
        for what in carved.iter().cloned() {
            self.relate(Relation::carved_into(edit_idx as u32, what));
        }
        self.shaken_by_edit(&edit, &carved);
        if water_bounds.is_some() {
            for (body, idx) in self.newly_flooded(&water_before) {
                self.relate(Relation::flooded_by(body, idx));
            }
        }
        self.commit(Invalidation::Some { edits: vec![edit], bounds: promo_bounds, water: water_bounds });
        if water_bounds.is_some() || !self.floating.is_empty() {
            self.refresh_all_buoyancy();
        }
        if edit.op == Op::Add {
            let max_lift = (hi[1] as f64 - actor.body.feet[1]).most(0.0) + size as f64 * 2.0;
            self.lift(actor.body, max_lift);
        }
        let said = if promo_names.is_empty() { String::new() } else { format!("{} converted to carvable solid", promo_names.join(", ")) };
        let mut summary = self.summary(said);
        if summary.said.as_deref() == Some("") {
            summary.said = None;
        }
        summary.promoted = promoted_ids.iter().map(|&(id, _)| id).collect();
        summary.water = water_bounds.is_some();
        Outcome::Done(summary)
    }

    #[allow(clippy::too_many_arguments)]
    fn place(
        &mut self,
        actor: &mut Actor<'_>,
        module: &str,
        pos: [f32; 3],
        yaw: f32,
        rot: Option<[f32; 4]>,
        scale: f32,
        fitted: bool,
        opening: Option<Opening>,
        seed: Option<u64>,
        params: &[f32],
    ) -> Outcome {
        let size = actor.body.size;
        if !(scale.is_finite() && scale > 0.0)
            || !pos.iter().all(|c| c.is_finite())
            || !yaw.is_finite()
            || rot.is_some_and(|r| !r.iter().all(|c| c.is_finite()))
            || opening.is_some_and(|o| o.validate().is_err())
            || crate::wasm::check_params(params).is_err()
        {
            return Outcome::Denied("cannot place there".into());
        }
        if let Err(denial) = self.check_rule(actor.id, &Rule::PlaceElement { at: pos, player_size: size }) {
            return Outcome::Denied(denial.reason);
        }
        if let Err(e) = self.catalog.get_or_load(module) {
            return Outcome::Denied(format!("place error: {e}"));
        }
        // What the opening is in, asked before the element is there to be mistaken for it.
        let host = opening.and_then(|o| self.host_at(o).map(|h| (o, h)));
        let id = self.alloc_id();
        let pl = PlacedElement {
            id,
            module: module.to_string(),
            seed: seed.unwrap_or_else(|| self.seed.wrapping_mul(31).wrapping_add(id as u64)),
            pos,
            yaw,
            rot,
            scale,
            stamp_size: size,
            after_edits: self.edits.len(),
            promoted: None,
            clips: Vec::new(),
            clip_limits: Vec::new(),
            local_edits: Vec::new(),
            author: Some(actor.id.to_string()),
            params: params.to_vec(),
            locked: false,
        };
        // In the wilderness (R1): no landform, within a quota, and out of every route. Nowhere in
        // another's plot (R6).
        if let Some(why) = self.place_refused(actor.id, &pl).or_else(|| self.staked_off_at(actor.id, &pl)) {
            self.next_id = id;
            return Outcome::Denied(why);
        }
        // A landform buries no one and nothing there (I2); whoever lays it is lifted onto it.
        if self.is_sdf_element(&pl)
            && let Some(why) = self.buries(super::buried::Change::Lay(&pl), &[actor.id])
        {
            self.next_id = id;
            return Outcome::Denied(why);
        }
        match self.spawn_placed(pl.clone(), Some(&mut *actor.body)) {
            Ok(name) => {
                self.relate(Relation::owned_by(id, actor.id));
                if let Some((o, host)) = host {
                    self.relate(Relation::fills(id, host.clone(), o));
                    self.relate(Relation::attached_to(id, host));
                }
                self.settle_relations(id);
                self.shaken_by_opening(id);
                let floating = self.floating.contains_key(&id);
                self.history.push(WorldAction::PlaceElement(pl));
                let said = if fitted {
                    format!("placed fitted {name} ({scale:.3}x — press F to interact)")
                } else if floating {
                    format!("placed {name} ({scale:.2}x, floating — step aboard & press F to paddle)")
                } else {
                    format!("placed {name} ({scale:.2}x)")
                };
                let mut summary = self.summary(said);
                summary.added = vec![id];
                Outcome::Done(summary)
            }
            Err(e) => {
                self.next_id = id;
                Outcome::Denied(format!("place error: {e}"))
            }
        }
    }

    fn remove(&mut self, actor: &Actor<'_>, id: u32) -> Outcome {
        let Some(pl) = self.find(id) else { return Outcome::Denied(format!("no element #{id} to remove")) };
        if let Some(why) = self.in_use(id, actor.id) {
            return Outcome::Denied(why);
        }
        if let Some((_, on)) = self.fitted_on(id).first() {
            return Outcome::Denied(format!("{} is fitted on {}: take it off first", self.element_name(*on), self.element_name(id)));
        }
        if let Err(denial) = self.check_rule(actor.id, &Rule::RemoveElement { at: pl.pos, owner: self.owner_of(id), given: &self.given_of(id), locked: self.is_locked(id) }) {
            return Outcome::Denied(denial.reason);
        }
        // A plot held about it first, then whose it is (V: another's goes back after notice), then
        // what rests on it.
        if let Some(why) = self.staked_off_thing(actor.id, id).or_else(|| self.anothers_kept(actor.id, id)).or_else(|| self.others_rest_on(actor.id, id)).or_else(|| self.common_crossing(id)) {
            return Outcome::Denied(why);
        }
        // What a landform held back (a lake's ground) buries no one and nothing when it goes (I2).
        if let Some(why) = self.buries(super::buried::Change::Lift(id), &[]) {
            return Outcome::Denied(why);
        }
        self.shaken(id);
        self.unrelate_leaving(id);
        match self.remove_placed(id) {
            Some(removed) => {
                self.history.push(WorldAction::RemoveElement(removed));
                let mut summary = self.summary(format!("removed element #{id}"));
                summary.removed = vec![id];
                Outcome::Done(summary)
            }
            None => Outcome::Denied(format!("no element #{id} to remove")),
        }
    }

    /// The save can omit trailing anonymous authors. Fill their slots before
    /// crediting the terrain edit just appended, including on redo.
    fn record_edit_author(&mut self, author: &str) {
        let authors = Arc::make_mut(&mut self.edit_authors);
        authors.resize(self.edits.len() - 1, None);
        authors.push(Some(author.to_string()));
    }

    /// Water made again from the base areas and the edits, after an edit that may have flooded
    /// was undone or redone: the bounds that changed.
    fn rebuild_water(&mut self) -> Option<([f32; 3], [f32; 3])> {
        let rebuilt = WaterLog::recompute_from_edits(&mut self.region.region, &self.edits).ok()?;
        let diff = self.water.diff_bounds(&rebuilt);
        if rebuilt.bodies() != self.water.bodies() {
            self.water = Arc::new(rebuilt);
        }
        diff
    }

    fn lift(&mut self, body: &mut Body, max_lift: f64) {
        let _ = body.surface_from_solid(&mut self.combined(), max_lift);
    }

    /// The actor's last change undone (and what settled further after it), wherever it is among
    /// others' (R1): refused when another's later change rests on it or relates to it.
    fn undo(&mut self, actor: &mut Actor<'_>) -> Outcome {
        let player = actor.id.to_string();
        let body = &mut *actor.body;
        self.finish_all_falls(Some(&mut *body));
        let Some(last) = self.history.last_by(&player) else { return Outcome::Unchanged("nothing to undo".into()) };
        // It, and the changes of theirs it continued, latest first.
        let mut group = vec![last];
        while let Some(&g) = group.last()
            && self.history.undo[g].continues
        {
            match self.history.undo[..g].iter().rposition(|d| d.author == player) {
                Some(i) => group.push(i),
                None => break,
            }
        }
        for &g in &group {
            if let Some(why) = self.undo_refused_by(g, &player, &group, None) {
                return Outcome::Denied(why);
            }
        }
        let (undone, refused, said) = self.undo_group(group, body);
        if !undone.is_empty() {
            self.history.redo_of(&player).extend(undone);
        }
        refused.unwrap_or_else(|| Outcome::Done(self.summary(said)))
    }

    /// Takes back the latest change of another's that reached `at`, in land `actor` owns there
    /// (`World::own_land`), with the changes of theirs it continued (both earlier and later in the
    /// same `continues` chain): none of it is anyone's to redo, and dependent redo entries are
    /// trimmed.
    fn take_back(&mut self, actor: &mut Actor<'_>, at: [f32; 3]) -> Outcome {
        let player = actor.id.to_string();
        let body = &mut *actor.body;
        self.finish_all_falls(Some(&mut *body));
        let mut found = None;
        for g in (0..self.history.undo.len()).rev() {
            let done = self.history.undo[g].clone();
            if done.author.is_empty() || done.author == player || matches!(done.action, WorldAction::Become { .. } | WorldAction::Related) {
                continue;
            }
            let reach = self.reach_of(&done);
            if reach.boxes.iter().any(|b| (0..3).all(|k| at[k] >= b.0[k] && at[k] <= b.1[k])) {
                found = Some((g, reach));
                break;
            }
        }
        let Some((matched, matched_reach)) = found else { return Outcome::Unchanged("nothing another made here to take back".into()) };
        let author = self.history.undo[matched].author.clone();
        let land = self.own_land(&player, &author, at);
        if land.is_empty() {
            return Outcome::Denied(format!("this is not your land: {author}'s change here is theirs to undo"));
        }
        // Collect the full `continues` chain of `author` containing `matched` (both forward
        // continuations and earlier entries it continued), ordered latest-first for `undo_group`.
        let mut group = vec![matched];
        for j in matched + 1..self.history.undo.len() {
            if self.history.undo[j].author == author {
                if self.history.undo[j].continues {
                    group.push(j);
                } else {
                    break;
                }
            }
        }
        let mut cur = matched;
        while self.history.undo[cur].continues {
            match self.history.undo[..cur].iter().rposition(|d| d.author == author) {
                Some(i) => {
                    group.push(i);
                    cur = i;
                }
                None => break,
            }
        }
        group.sort_unstable_by(|a, b| b.cmp(a));
        let mut reaches = Vec::with_capacity(group.len());
        let inside = |b: &Box3| land.iter().any(|l| (0..3).all(|k| b.0[k] >= l.0[k] && b.1[k] <= l.1[k]));
        let mut matched_reach = Some(matched_reach);
        for &g in &group {
            let reach = if g == matched {
                matched_reach.take().unwrap()
            } else {
                let done = self.history.undo[g].clone();
                self.reach_of(&done)
            };
            if !reach.boxes.iter().all(inside) {
                return Outcome::Denied(format!("{author}'s change reaches beyond your land: it is theirs to undo"));
            }
            if let Some(why) = self.undo_refused_by(g, &player, &group, Some(&reach)) {
                return Outcome::Denied(why);
            }
            reaches.push(reach);
        }
        // What the author placed (or put back) and is taken back is kept aside for them, as a thing
        // sent back is (V: another's thing is never destroyed).
        let mut placed = Vec::new();
        for &g in &group {
            placements(&self.history.undo[g].action, &mut placed);
        }
        let kept: Vec<PlacedElement> = placed.into_iter().filter(|id| self.owner_of(*id) == Some(author.as_str())).filter_map(|id| self.find(id).cloned()).collect();
        let (undone, refused, said) = self.undo_group(group, body);
        for reach in reaches.iter().take(undone.len()) {
            self.trim_redo_reach(reach, None);
        }
        let mut back = 0;
        for pl in kept {
            if self.find(pl.id).is_none() {
                self.keep_returned(&author, pl);
                back += 1;
            }
        }
        let said = if back > 0 { format!("{said}; kept for {author} to put down again (8)") } else { said };
        refused.unwrap_or_else(|| Outcome::Done(self.summary(format!("took back {author}'s change: {said}"))))
    }

    /// Undoes the changes at `group` in `history.undo` (latest first): those undone, what refused
    /// the rest, and what the last said.
    pub(super) fn undo_group(&mut self, group: Vec<usize>, body: &mut Body) -> (Vec<Arc<Done>>, Option<Outcome>, String) {
        let mut said = String::new();
        // What is undone, onto the redo stack once all of it is: what settled further after a carve
        // names the carve's own place in the log, and is not renumbered as the carve is taken out.
        let mut undone = Vec::new();
        let mut refused = None;
        for g in group {
            let done = self.history.undo.remove(g);
            self.gone_edit = None;
            said = match self.undo_one(done.action.clone(), body) {
                Ok(said) => said,
                Err(Refused::Unchanged(why)) => {
                    self.history.undo.insert(g, done);
                    refused = Some(Outcome::Unchanged(why));
                    break;
                }
                Err(Refused::Denied(why)) => {
                    refused = Some(Outcome::Denied(why));
                    break;
                }
            };
            if let Some(change) = &done.project {
                self.change_project(change, false);
            }
            self.revert_graph(&done.graph, false);
            for r in &done.graph.removed {
                if r.kind == crate::graph::Kind::FittedTo
                    && let Some(part) = r.from.clone().element()
                {
                    self.rest_on(part, &[]);
                }
            }
            self.revert_inventory(&done.inventory, false);
            // A stroke taken out from among others: the graph names those after it one place down.
            if let Some(gone) = self.gone_edit.take() {
                let to = super::history::without_edit(gone);
                self.graph.renumber_edits(&|i| (i as usize != gone).then(|| to(i as usize) as u32));
            }
            undone.push(done);
        }
        (undone, refused, said)
    }

    /// Undoes one change (its graph is reverted by `undo`): what to say, or why it could not be.
    fn undo_one(&mut self, action: WorldAction, body: &mut Body) -> std::result::Result<String, Refused> {
        Ok(match action {
            WorldAction::SdfEdit { edit, index, promoted_ids, .. } => {
                let mut next = (*self.edits).clone();
                let last = index + 1 == next.len();
                if next.remove(index).is_none() {
                    return Err(Refused::Unchanged("nothing to undo".into()));
                }
                self.edits = Arc::new(next);
                if index < self.edit_authors.len() {
                    Arc::make_mut(&mut self.edit_authors).remove(index);
                }
                // Taken out from among others' strokes (R1): every place after it, one down.
                if !last {
                    let to = super::history::without_edit(index);
                    for pl in &mut self.placed {
                        pl.after_edits = to(pl.after_edits);
                        pl.promoted = pl.promoted.map(&to);
                    }
                    self.history.renumber_edits(&to, Some(index));
                    self.gone_edit = Some(index);
                }
                self.dirty = true;
                let water = if edit.op == Op::Carve && !self.water.is_empty() { self.rebuild_water() } else { None };
                let demote: Vec<_> = promoted_ids.iter().map(|&(id, _)| (id, None)).collect();
                let bounds = self.set_elements_promoted(&demote);
                self.commit(Invalidation::Some { edits: vec![edit], bounds, water });
                if water.is_some() || !self.floating.is_empty() {
                    self.refresh_all_buoyancy();
                }
                format!("undo sculpt ({} edits)", self.edits.len())
            }
            WorldAction::ElementSdfEdit { id, newly_promoted, .. } => {
                let Some(pos) = self.index_of(id) else {
                    return Err(Refused::Unchanged("nothing to undo".into()));
                };
                let old_bounds = self.sdf_bounds_of(&self.placed[pos]);
                let tf = self.placed[pos].transform();
                self.placed[pos].local_edits.pop();
                if newly_promoted.is_some() {
                    self.set_promoted(id, None);
                }
                self.dirty = true;
                self.commit(old_bounds.map_or(Invalidation::All, |b| Invalidation::element(tf, b)));
                "undo object sculpt".into()
            }
            WorldAction::PlaceElement(pl) => {
                self.remove_placed(pl.id);
                format!("undo place ({} elements)", self.placed.len())
            }
            WorldAction::RemoveElement(pl) => {
                if let Err(e) = self.spawn_placed(pl, Some(&mut *body)) {
                    return Err(Refused::Denied(format!("undo failed: {e}")));
                }
                format!("restored element ({} elements)", self.placed.len())
            }
            WorldAction::SendBack { pl, to } => {
                let Some(kept) = self.take_returned(&to, pl.id) else {
                    return Err(Refused::Unchanged(format!("{to} has put it down again")));
                };
                if let Err(e) = self.spawn_placed(kept.clone(), Some(&mut *body)) {
                    self.keep_returned(&to, kept);
                    return Err(Refused::Denied(format!("undo failed: {e}")));
                }
                "undo sending back".into()
            }
            WorldAction::PutBack { pl, from } => {
                if let Some(was) = self.remove_placed(pl.id) {
                    self.keep_returned(&from, was);
                }
                "undo putting back".into()
            }
            WorldAction::CutElement { original, lower, upper } => {
                self.remove_placed(upper.id);
                self.remove_placed(lower.id);
                if let Err(e) = self.spawn_placed(*original, Some(&mut *body)) {
                    return Err(Refused::Denied(format!("undo failed: {e}")));
                }
                "undo chop".into()
            }
            WorldAction::RelocateElement { id, before, .. } => {
                self.relocate_placed(id, before, Some(&mut *body));
                "undo move".into()
            }
            WorldAction::Fell { before, .. } => {
                let id = before.id;
                self.restore_placed(before);
                let _ = self.settle_buoyancy_for(id, 0.0);
                "undo fall".into()
            }
            WorldAction::Refit { before, .. } => {
                self.restore_placed(before);
                "undo refit".into()
            }
            WorldAction::Upgrade { before, from, life, parted, .. } => self.undo_upgrade(&before, &from, life.as_deref(), &parted, body)?,
            WorldAction::Become { player, before, before_size, .. } => {
                self.switch_character(&player, body, before, before_size).map_err(|why| Refused::Unchanged(format!("cannot undo the change of character: {why}")))?;
                "undo character".into()
            }
            WorldAction::Worked { .. } => {
                self.undo_worked(&action).map_err(Refused::Unchanged)?;
                "undo work".into()
            }
            WorldAction::Related => "undo relation".into(),
            WorldAction::Many(actions) => {
                let mut said = String::new();
                for a in actions.into_iter().rev() {
                    said = self.undo_one(a, body)?;
                }
                said
            }
        })
    }

    /// What the actor last undid done again (and what settled further after it), at the end of
    /// every player's changes.
    fn redo(&mut self, actor: &mut Actor<'_>) -> Outcome {
        let author = actor.id.to_string();
        let body = &mut *actor.body;
        self.finish_all_falls(Some(&mut *body));
        let Some(mut done) = self.history.redo_of(&author).pop() else { return Outcome::Unchanged("nothing to redo".into()) };
        if let Some(change) = &done.project
            && let Err(why) = self.check_project_redo(change, body.size)
        {
            self.history.redo_of(&author).push(done);
            return Outcome::Denied(why);
        }
        let excavation = done.action.excavates();
        let refused = self
            .redo_refused(&author, body.size, &done.action, &done.graph)
            .or_else(|| self.redo_graph_refused(&author, &done))
            .or_else(|| {
                let further = self.history.redo[&author].iter().rev().take_while(|d| d.continues);
                std::iter::once(&done).chain(further).find_map(|d| self.redo_falls_refused(&author, body.size, &d.action, excavation))
            });
        if let Some(why) = refused {
            self.history.redo_of(&author).push(done);
            return Outcome::Denied(why);
        }
        let retarget = done.action.terrain_edit().map(|old| (old, self.edits.len()));
        self.retarget_edit(Arc::make_mut(&mut done));
        let redo_author = if done.author.is_empty() { author.as_str() } else { done.author.as_str() };
        let mut said = match self.redo_one(done.action.clone(), redo_author, body) {
            Ok(said) => said,
            Err(Refused::Unchanged(why)) => {
                self.history.redo_of(&author).push(done);
                return Outcome::Unchanged(why);
            }
            Err(Refused::Denied(why)) => {
                self.history.redo_of(&author).push(done);
                return Outcome::Denied(why);
            }
        };
        if let Some(change) = &done.project {
            self.change_project(change, true);
        }
        self.revert_graph(&done.graph, true);
        if matches!(done.action, WorldAction::Related) {
            for r in &done.graph.removed {
                if r.kind == crate::graph::Kind::FittedTo
                    && let Some(part) = r.from.clone().element()
                    && let Some(from) = self.find(part).map(|pl| pl.transform())
                {
                    let feet = body.feet.map(|c| c as f32);
                    let [fx, fz] = body.forward();
                    let h = body.size;
                    let beside = crate::compose::PlacementTransform::with_rot([feet[0] - fz * 0.6 * h, feet[1], feet[2] + fx * 0.6 * h], from.rot, from.scale);
                    let tf = self.lifted_clear(part, beside);
                    self.held.insert(redo_author.to_string(), super::Held { id: part, from: tf });
                }
            }
        }
        self.revert_inventory(&done.inventory, true);
        self.trim_others_redo(&done);
        self.history.undo.push(done);
        // And what settled further after it.
        while self.history.redo_of(&author).last().is_some_and(|d| d.continues) {
            let Some(mut next) = self.history.redo_of(&author).pop() else { break };
            if let Some((old, now)) = retarget {
                Arc::make_mut(&mut next).retarget_terrain_edit(old, now);
            } else {
                self.retarget_edit(Arc::make_mut(&mut next));
            }
            let next_author = if next.author.is_empty() { author.as_str() } else { next.author.as_str() };
            said = match self.redo_one(next.action.clone(), next_author, body) {
                Ok(s) => s,
                Err(_) => {
                    self.history.redo_of(&author).push(next);
                    break;
                }
            };
            self.revert_graph(&next.graph, true);
            self.revert_inventory(&next.inventory, true);
            self.trim_others_redo(&next);
            self.history.undo.push(next);
        }
        self.history.redo.retain(|_, s| !s.is_empty());
        Outcome::Done(self.summary(said))
    }

    /// Redoes one change (its graph is redone by `redo`): what to say, or why it could not be, the
    /// world then as it was before.
    fn redo_one(&mut self, action: WorldAction, author: &str, body: &mut Body) -> std::result::Result<String, Refused> {
        Ok(match action {
            WorldAction::SdfEdit { edit, promoted_ids, mask, .. } => {
                let repromote: Vec<_> = promoted_ids.iter().map(|&(id, idx)| (id, Some(idx))).collect();
                let bounds = self.set_elements_promoted(&repromote);
                let mut next = (*self.edits).clone();
                let pushed = match mask {
                    Some(field) => next.push_masked(edit, field),
                    None => next.push(edit),
                };
                if let Err(e) = pushed {
                    let demote: Vec<_> = promoted_ids.iter().map(|&(id, _)| (id, None)).collect();
                    self.set_elements_promoted(&demote);
                    return Err(Refused::Denied(format!("redo failed: {e}")));
                }
                self.edits = Arc::new(next);
                self.record_edit_author(author);
                self.dirty = true;
                let water = if edit.op == Op::Carve { self.rebuild_water() } else { None };
                self.commit(Invalidation::Some { edits: vec![edit], bounds, water });
                if edit.op == Op::Add {
                    let (_, hi) = edit.influence_bounds();
                    let max_lift = (hi[1] as f64 - body.feet[1]).most(0.0) + body.size as f64 * 2.0;
                    self.lift(body, max_lift);
                }
                format!("redo sculpt ({} edits)", self.edits.len())
            }
            WorldAction::ElementSdfEdit { id, edit, newly_promoted } => {
                let Some(pos) = self.index_of(id) else {
                    return Err(Refused::Unchanged("nothing to redo".into()));
                };
                let pl = self.placed[pos].clone();
                let _ = self.catalog.mesh_sdf_of(&pl);
                self.placed[pos].local_edits.push(edit);
                if let Some(idx) = newly_promoted {
                    self.set_promoted(id, Some(idx));
                }
                self.dirty = true;
                let tf = self.placed[pos].transform();
                let bounds = self.sdf_bounds_of(&self.placed[pos]);
                self.commit(bounds.map_or(Invalidation::All, |b| Invalidation::element(tf, b)));
                "redo object sculpt".into()
            }
            WorldAction::PlaceElement(pl) => {
                if let Err(e) = self.spawn_placed(pl, Some(&mut *body)) {
                    return Err(Refused::Denied(format!("redo failed: {e}")));
                }
                format!("redo place ({} elements)", self.placed.len())
            }
            WorldAction::RemoveElement(pl) => {
                self.remove_placed(pl.id);
                format!("redo remove ({} elements)", self.placed.len())
            }
            WorldAction::SendBack { pl, to } => {
                if let Some(was) = self.remove_placed(pl.id) {
                    self.keep_returned(&to, was);
                }
                "redo sending back".into()
            }
            WorldAction::PutBack { pl, from } => {
                let Some(kept) = self.take_returned(&from, pl.id) else {
                    return Err(Refused::Unchanged("it is no longer kept aside".into()));
                };
                if let Err(e) = self.spawn_placed(*pl, Some(&mut *body)) {
                    self.keep_returned(&from, kept);
                    return Err(Refused::Denied(format!("redo failed: {e}")));
                }
                "redo putting back".into()
            }
            WorldAction::CutElement { original, lower, upper } => {
                let pieces = [lower.id, upper.id];
                self.check_cut_charge(&original, pieces).map_err(|e| Refused::Unchanged(format!("{e:#}")))?;
                self.remove_placed(original.id);
                if let Err(e) = self.spawn_placed(*lower, Some(&mut *body)).and_then(|_| self.spawn_placed(*upper, Some(&mut *body))) {
                    for id in pieces {
                        self.remove_placed(id);
                    }
                    let _ = self.spawn_placed(*original, None);
                    return Err(Refused::Denied(format!("redo failed: {e}")));
                }
                "redo chop".into()
            }
            WorldAction::RelocateElement { id, after, .. } => {
                self.relocate_placed(id, after, Some(&mut *body));
                "redo move".into()
            }
            WorldAction::Fell { after, .. } => {
                let id = after.id;
                self.restore_placed(after);
                let _ = self.settle_buoyancy_for(id, 0.0);
                "redo fall".into()
            }
            WorldAction::Refit { after, .. } => {
                self.restore_placed(after);
                "redo refit".into()
            }
            WorldAction::Upgrade { after, to, parted, .. } => self.redo_upgrade(author, body.size, &after, &to, &parted)?,
            WorldAction::Become { player, after, after_size, .. } => {
                let name = after.as_ref().map_or_else(|| "yourself".to_string(), |a| a.spec.body.name.clone());
                self.switch_character(&player, body, after, after_size).map_err(|why| Refused::Unchanged(format!("cannot redo the change of character: {why}")))?;
                format!("redo character ({name})")
            }
            WorldAction::Worked { .. } => {
                self.redo_worked(&action);
                "redo work".into()
            }
            WorldAction::Related => "redo relation".into(),
            WorldAction::Many(actions) => {
                let mut said = String::new();
                let was = body.clone();
                for (i, a) in actions.iter().enumerate() {
                    match self.redo_one(a.clone(), author, body) {
                        Ok(s) if i == 0 => said = s,
                        Ok(_) => {}
                        Err(why) => {
                            // All of it or none: it stays to be redone, so what was is taken back.
                            for done in actions[..i].iter().rev() {
                                let _ = self.undo_one(done.clone(), body);
                            }
                            *body = was;
                            return Err(why);
                        }
                    }
                }
                said
            }
        })
    }
}

/// The elements `action` brought into the world: placed, or put back.
fn placements(action: &WorldAction, out: &mut Vec<u32>) {
    match action {
        WorldAction::PlaceElement(pl) => out.push(pl.id),
        WorldAction::PutBack { pl, .. } => out.push(pl.id),
        WorldAction::Many(all) => all.iter().for_each(|a| placements(a, out)),
        _ => {}
    }
}
