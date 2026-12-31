//! Bodies made of parts in the live world (`WORLD_PLAN.md`, phase N): an element that says what it
//! is made of (`Region::parts`) is a rigid body the world steps, at a fixed rate on its clock
//! (`TICK_HZ`, `vehicle::STEPS_PER_TICK` steps a tick), deterministically, within a budget each
//! action (`DRIVE_BUDGET`) as settling is: what is left over is owed to the next.
//!
//! - **What moves it** (`vehicle`): gravity, what it touches (its wheels and legs on their own
//!   contacts, the rest of it by its solid's points), what it is in (buoyancy, drag), and what its
//!   parts do there, each only in its own medium. Its `control` (phase M) works its parts
//!   (`Command::Drive`), which keep what they were asked until asked again; with no one working it,
//!   nothing drives it and what brakes is braked (parked).
//! - **In proportion** (`vehicle::in_proportion`), as a player's body is: at any size it moves as
//!   one made at a person's size, that much smaller, under gravity and wind scaled with it, its parts
//!   reckoned in its own frame. Its springs ring as fast, and its steps hold them, at every size.
//! - **Nothing enters a solid.** It meets the terrain and every element as falls do
//!   (`World::solid_distances`): a step that would leave a point of it deeper in something than
//!   `PEN_MOST` of its size, and deeper than it was, is not taken, nor one that takes its deepest
//!   point deeper past `PEN_HARD`: what it was moving into it with is taken away, and it goes on with
//!   what is left, so it slides along what it touches and can always leave the way it came. Another body of
//!   parts is met both ways: its points are asked of this one's solid as this one's are of it. A
//!   step is cut shorter where a point would cross more than the room it has.
//! - **What it runs into goes with it**, if that is a body of parts too, or afloat (`Struck`): what it
//!   was moving into it with is shared by how heavy the two are, where they meet, so the other is
//!   pushed off and turned, and wakes. It is a wall still to one who may not move it (`rules`), and
//!   to what stands on it. What is afloat and no craft keeps how fast it goes with what pushed it.
//! - **Its blades meet things too** (`vehicle::blades`): a rotor or a propeller is as solid as the disc
//!   it sweeps, and stops its body; water, cloud and leaves it goes through. An oar gives way: it is
//!   turned about its oarlock until it is clear (`World::oars_aside`), and only shown so.
//! - **Logged.** `Action::Drive { ticks }` steps every body awake (`World::tick` asks it each frame,
//!   for the ticks the clock ran), so a session replays bit for bit without the window; what parts
//!   were asked comes from `Action::Work`. A body still for `STILL_TICKS` with nothing asked of its
//!   parts sleeps, and costs nothing; what changes about it wakes it (`World::wake_near`).
//! - **What rides it** goes with it at the end of each `Drive`, through the one move's carrying
//!   (`World::carry_along`); who sits in it follows their seat.
//! - **Held up by itself.** Its footing is `Footing::Body`: support and falling (`falls`) leave it
//!   to its own physics, and so does buoyancy of old (`floating`).

use std::collections::BTreeMap;
use std::sync::Arc;
use crate::math::Exact;

use serde::{Deserialize, Serialize};

use super::action::{Actor, Outcome, Summary};
use super::moves::{Except, Mover, Pose};
use super::{TICK_HZ, World};
use crate::compose::{PlacementTransform, quat_conj, quat_rotate};
use crate::graph::Node;
use crate::physics::{WATER_DENSITY, material_props};
use crate::rules::Strengths;
use crate::vehicle::{self, Build, By, Contact, Medium, Pushes, State, add, cross, dot, len, scale, sub, unit};
use crate::{Answer, LARGEST, Material, PartInput, PartKind, Parts, SMALLEST};

/// The most points one `Drive` asks of the world, all its bodies together: beyond, the rest of their
/// ticks are owed to the next.
pub const DRIVE_BUDGET: usize = 240_000;
/// The most ticks one `Drive` may ask, and a body may be owed.
pub const MOST_DRIVE_TICKS: u32 = 16;
/// Still this many ticks, with nothing asked of its parts, a body sleeps.
pub const STILL_TICKS: u32 = 20;
/// A body is still while no point of it goes faster than this (m/s, times its scale: it moves in
/// proportion, `vehicle::in_proportion`), and over `STILL_TICKS` none of it moved further than
/// `STILL_SHARE` of its size: a body trembling on its springs is still, one rolling slowly away is
/// not.
const STILL_SPEED: f32 = 0.15;
const STILL_SHARE: f32 = 0.003;
/// A step is not taken that leaves a point of a body deeper in something than this share of its
/// size (and deeper than it was): well within the one move's tolerance (`MOVE_TOLERANCE`).
pub const PEN_MOST: f32 = 0.012;
/// Nor one that leaves its deepest point deeper past this share of its size than its deepest was,
/// however little: a point past `PEN_MOST` could go on a little deeper each step (a tumbled
/// quadcopter 8 cm into a stone ledge, movers line 880, I0). Just within `MOVE_TOLERANCE`: a boat
/// slipping out from under a log it left at a bar rides its stern's corner 1.6 % into the log, and
/// stuck there below this. A body deeper already may go any way that takes it no deeper.
const PEN_HARD: f32 = 0.019;
/// A blade's point deeper than this share of its body's size in something did not come there turning: it
/// neither holds it nor is held.
const LODGED: f32 = 1.1 * PEN_HARD;
/// How hard it is pressed out of what a blade is through, as a share of its weight.
const OUT_OF_IT: f32 = 0.3;
/// A point within this share of its size of something is touching it: its step is not shortened
/// for it (its contact holds it).
const NEAR: f32 = 0.01;
/// How far apart the points all over a body are that another is not let over, as a share of its size,
/// and the most of them. By the 512 it touches by, a boat's stern went 22 cm into a car between them
/// (hand test, G18).
const SKIN_GAP: f32 = 0.04;
const MOST_SKIN: usize = 2048;
/// How far to either side of a point the way out of what it is in is asked, as a share of the body's
/// size: a hull is thin, and a little further through it the way out is the other.
const CLOSE_BY: f32 = 3e-4;
/// Two surfaces that face one another no more than this (the cosine between the ways they face) are
/// not the two that met (`met`).
const FACING: f32 = -0.5;
/// Two that face as much the same way as this do not press on one another at all.
const ALIKE: f32 = 0.1;
/// The most of a body's points asked which way the surface they are in faces, each step.
const MOST_NORMALS: usize = 32;
/// How often a step refused is tried again with what it moved into things with taken away, and how
/// often all that stops it is gone over each time: two surfaces it is between each turn it into the
/// other.
const MOST_TRIES: usize = 5;
const STOP_SWEEPS: usize = 12;
/// The most of a turn about a body's middle its wheels and legs together stop in a step, holding it
/// against sliding. Stopping all of it or more, a turn came back the other way each step, as fast,
/// for ever: a tiny car on the lawn's bumps, three wheels down and the fourth touching every other
/// step, rocked so and crept and never slept (played by hand, 2026-12-12).
const TURN_HELD: f32 = 0.75;
/// How long a body placed or set down is let settle at once, in ticks (six seconds), if
/// `SETTLE_AT_ONCE` lasts.
pub const SETTLE_TICKS: u32 = 360;
/// The most points a body placed or set down asks of the world as it is put there: what it has not
/// settled by then, it settles as the clock runs (`Action::Drive`, within `DRIVE_BUDGET`), as what
/// falls goes on later (`SETTLE_BUDGET`). Without it a vehicle placed among many things took a
/// second, on every replica at once (four bots, 2026-12-12, `WORLD_PLAN.md`).
pub const SETTLE_AT_ONCE: usize = DRIVE_BUDGET / 10;

/// What a body's build was made for: its module, seed, params, scale, cuts, and carving (when it
/// was promoted, its own edits' content hash, and the terrain's edit revision when promoted).
#[derive(Clone, PartialEq, Eq)]
struct BuildKey {
    module: String,
    seed: u64,
    params: Vec<u32>,
    scale: u32,
    clips: Vec<[u32; 4]>,
    promoted: Option<usize>,
    local_edits_len: usize,
    local_edits_hash: u64,
    terrain_rev: u64,
}

/// A body of parts the world steps: how it moves, what its parts were last asked, and whether it is
/// awake.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Vehicle {
    pub v: [f32; 3],
    pub w: [f32; 3],
    /// What each part was last asked, by its place in the parts.
    pub inputs: BTreeMap<u32, PartInput>,
    pub awake: bool,
    still: u32,
    /// How long it has been stuck in something further than it goes by itself, worked or not, in ticks.
    #[serde(default)]
    stuck: u32,
    /// Where it was when it began to be still: its middle and its turn.
    rest: Option<([f32; 3], [f32; 4])>,
    /// What rested on it and was left behind (stopped going with it): no longer its cargo, but in
    /// its way, for as long as it still rests on it.
    dropped: std::collections::BTreeSet<u32>,
    /// How fast what it ran into goes that is afloat and no body of parts: over the ground, and
    /// turning about the upright.
    #[serde(default)]
    drifting: BTreeMap<u32, Drift>,
    owed: u32,
    #[serde(skip)]
    build: Option<(BuildKey, Arc<Build>)>,
}

impl Vehicle {
    /// Forgets what it was built as, if carved by the terrain's strokes: that is kept by the edits'
    /// revision, which may have gone back (`World::restore`).
    pub(super) fn forget_carved_build(&mut self) {
        if self.build.as_ref().is_some_and(|(k, _)| k.promoted.is_some()) {
            self.build = None;
        }
    }
}

impl std::fmt::Debug for Vehicle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Vehicle").field("v", &self.v).field("w", &self.w).field("inputs", &self.inputs).field("awake", &self.awake).field("still", &self.still).field("owed", &self.owed).finish()
    }
}

/// What a body's `Drive` did, for the log and the law that nothing moves itself
/// (`laws::moved_by_parts`): the energy it gained (moving, turning, its height: joules), what its
/// parts gave it, and what what it is in gave it (buoyancy, drag, lift, wind), how heavy it was, and
/// what its middle ended in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Driven {
    pub id: u32,
    pub ticks: u32,
    pub gained: f32,
    pub parts: f32,
    pub medium: f32,
    pub mass: f32,
    pub within: String,
}

/// How fast a thing afloat goes that was run into: over the ground (x, z), and turning (radians a
/// second about the upright).
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct Drift {
    v: [f32; 2],
    turn: f32,
}

/// How much of its speed what drifts loses to the water each second, and how slow it stops (m/s,
/// times its size).
const DRIFT_SLOWS: f32 = 0.8;
const DRIFT_STOPS: f32 = 0.01;
/// What is asked nothing of its parts wakes no other with less than this (m/s, times its scale): two
/// boats lying side by side sleep.
const WAKES: f32 = 0.02;
/// The way out of what a body meets is no steeper than this where it pushes it on: it stands on what
/// is under it.
const ASIDE: f32 = 0.5;

/// Where a body presses on something: the point, the way out, how deep, and the element it is, if one.
type Pressed = ([f32; 3], [f32; 3], f32, Option<u32>);

/// What a body may run into and push on: as it moves, and how heavy it is.
#[derive(Clone, Debug)]
struct Struck {
    state: State,
    was: State,
    mass: f32,
    inertia: [f32; 3],
    /// It is afloat, and no body of parts: it goes over the water, and turns about the upright.
    drifts: bool,
}

impl Struck {
    /// Whether a body in `state` goes toward it: going from it, it is held by it as by a wall, and slides
    /// off (hooked over a boat's side, a car took it along backwards and never came off: G18).
    fn ahead_of(&self, state: &State) -> bool {
        let to = sub(self.state.com, state.com);
        to[0] * state.v[0] + to[2] * state.v[2] > 0.0
    }

    /// How heavy it is at `at` along `way`, as what one over it.
    fn lightness(&self, at: [f32; 3], way: [f32; 3]) -> f32 {
        let r = sub(at, self.state.com);
        1.0 / self.mass.most(1e-18) + dot(way, cross(turns(self.inertia, self.state.rot, cross(r, way)), r))
    }

    /// Given the push `j` (newton seconds) at `at`.
    fn kick(&mut self, at: [f32; 3], j: [f32; 3]) {
        let j = if self.drifts { [j[0], 0.0, j[2]] } else { j };
        let r = sub(at, self.state.com);
        self.state.v = add(self.state.v, scale(j, 1.0 / self.mass.most(1e-18)));
        let w = turns(self.inertia, self.state.rot, cross(r, j));
        self.state.w = add(self.state.w, if self.drifts { [0.0, w[1], 0.0] } else { w });
    }
}

/// What a body of `inertia` turned by `rot` turns by for a torque `x`, in the world.
fn turns(inertia: [f32; 3], rot: [f32; 4], x: [f32; 3]) -> [f32; 3] {
    let l = quat_rotate(quat_conj(rot), x);
    quat_rotate(rot, [0, 1, 2].map(|a| l[a] / inertia[a].most(1e-24)))
}

/// What the world answers about a body where it is, for one step.
struct Query {
    /// Each touching point's distance to what is solid, and what that is.
    d: Vec<f32>,
    nodes: Vec<Node>,
    /// Whether each point's answer was the water's (or a cloud's) surface: how far what is solid is,
    /// it does not say.
    wet: Vec<bool>,
    /// Which way the surface faces at each point in something (or touching it), by point, and how
    /// fast its distance grows that way (an area's distances may be shorter than the truth: divided
    /// by this, they are near it).
    normals: BTreeMap<usize, ([f32; 3], f32)>,
    /// Each ground part's contact, if it touches, by its place in the parts.
    contacts: BTreeMap<usize, Contact>,
    /// What each cell's top and middle are in, each driven part's point, and the middle.
    cells: Vec<(Answer, Answer)>,
    at_parts: BTreeMap<usize, Answer>,
    middle: Answer,
    /// How far each of the other bodies' points (`Ctx::others`) is in this one: nought if it is not.
    others: Vec<f32>,
    /// Which way the deepest of them push this one, by point: into it where they are.
    others_push: Vec<(usize, [f32; 3])>,
    /// Which of its blades' points are through something since it began, and so held by it nowhere.
    through: std::collections::BTreeSet<usize>,
}

/// A point of another body of parts, in the world.
struct Other {
    at: [f32; 3],
    /// It is a ball so wide (a carved one's cells), or a point.
    r: f32,
    /// What it is of, and how big that is.
    of: u32,
    span: f32,
    /// Which way that one's surface faces there, if known.
    faces: Option<[f32; 3]>,
}

/// What stays the same over a body's steps in one `Drive`.
struct Ctx<'a> {
    build: &'a Build,
    parts: &'a Parts,
    inputs: Vec<PartInput>,
    power: Vec<f32>,
    mass: f32,
    inertia: [f32; 3],
    strengths: Strengths,
    ex: Except,
    /// Players' bodies in its way (R1): every one but who rides it.
    bodies: Vec<super::moves::InBody>,
    /// How fast whoever works it by hand walks (m/s; unbounded if they do not walk with it): the
    /// parts they work go no faster.
    pace: f32,
    /// Its own solid, in its frame, and the points of the other bodies of parts it may reach in
    /// this drive, in the world (they stand still while it is stepped): it is not let into them
    /// as they are not let into it. A boat's bow went 7 cm into the amphibious car between the
    /// car's points, the car stopped at its own (movers line 320, I0).
    solid: Option<OwnSolid>,
    others: Vec<Other>,
}

/// A body's own solid, in its frame: its mesh, less what was carved out of it (and with what was
/// added), so another body's points are kept out of what is left and may go where it was cut away.
struct OwnSolid {
    mesh: Arc<crate::mesh_sdf::MeshSdf>,
    edits: Vec<crate::edit::Edit>,
}

impl OwnSolid {
    /// How far `p` is from it, answered no further than `far`.
    fn distance(&self, p: [f32; 3], far: f32) -> Option<f32> {
        let whole = self.mesh.sample(p, far)?.distance;
        // Carved, it is nowhere nearer than it was whole.
        if self.edits.is_empty() || whole >= far && !self.edits.iter().any(|e| e.op == crate::Op::Add) {
            return Some(whole);
        }
        crate::cut::sample_surviving_solid(p, &self.mesh, &self.edits).map(|a| if a.material.is_solid() { a.distance } else { a.distance.abs() }.least(far))
    }
}

/// The four corners of a tetrahedron about a point, for its distance and the way it falls off.
const TETRA: [[f32; 3]; 4] = [[0.57735, 0.57735, 0.57735], [0.57735, -0.57735, -0.57735], [-0.57735, 0.57735, -0.57735], [-0.57735, -0.57735, 0.57735]];

/// Which way a body is pushed where a point of it and something else meet: `out`, the nearest way out
/// of the one the other is in, if their two surfaces face one another there (`cos`, between the ways
/// they face) or they are no deeper than things rest (`depth`, as a share of the body's size). If not,
/// the point is in so far that another surface is nearer than the one it came in by, and the body goes
/// back the way the point's own surface says (`back`), if that is towards its middle (`middle`, from
/// the point). Else, or if the two face the same way, none: a hull is thin, and it has come through it
/// to its far side. (Pushed the nearest way out, a car's bonnet was pressed further through a boat's
/// side, against its motor; pushed by both sides of a plank, it was held between them.)
fn met(cos: f32, depth: f32, out: [f32; 3], back: [f32; 3], middle: [f32; 3]) -> Option<[f32; 3]> {
    if cos > ALIKE {
        return None;
    }
    if cos <= FACING || depth <= 2.0 * vehicle::REST_DEPTH {
        return Some(out);
    }
    (dot(back, middle) > 0.0).then_some(back)
}

/// Which way the surface of `solid` faces at `p`, in its own frame, asked `h` to either side.
fn faces_at(solid: &OwnSolid, p: [f32; 3], h: f32) -> Option<[f32; 3]> {
    let [lo, hi] = [solid.mesh.lo(), solid.mesh.hi()];
    let far = 4.0 * h + len(sub(hi, lo));
    let g = [0, 1, 2].map(|a| {
        let (mut l, mut r) = (p, p);
        l[a] -= h;
        r[a] += h;
        solid.distance(r, far).zip(solid.distance(l, far)).map_or(0.0, |(r, l)| r - l)
    });
    (len(g) > 1e-9).then(|| unit(g))
}

impl World {
    /// Whether the element `id` is a body of parts the world steps: it has parts, is not carried,
    /// and is not a landform. Carved (promoted), it is one still: it takes its carves along as it
    /// goes, and touches by what of it is left.
    pub fn is_vehicle(&self, id: u32) -> bool {
        self.runtime.parts_of(id).is_some() && !self.is_held(id) && self.find(id).is_some_and(|pl| !self.is_sdf_element(pl))
    }

    /// The body `id` as the world steps it, if it is one.
    pub fn vehicle(&self, id: u32) -> Option<&Vehicle> {
        self.vehicles.get(&id)
    }

    /// Whether any body is awake (or owed ticks, or has a sail the wind fills): the window asks
    /// `Drive` while one is.
    pub fn vehicles_awake(&self) -> bool {
        self.vehicles.iter().any(|(&id, v)| (v.awake || v.owed > 0) && self.is_vehicle(id)) || self.runtime.with_parts().into_iter().any(|id| self.in_the_wind(id))
    }

    /// Whether the body `id` has a sail and the wind blows where it is: it is never still for long.
    fn in_the_wind(&self, id: u32) -> bool {
        let Some(pl) = self.find(id) else { return false };
        let w = self.rules.strengths_at(pl.pos).wind;
        self.is_vehicle(id) && self.runtime.parts_of(id).is_some_and(|p| p.parts.iter().any(|q| q.kind == PartKind::Sail)) && len(w) > 0.1
    }

    /// Wakes the body `id`, if it is one.
    pub fn wake(&mut self, id: u32) {
        if self.is_vehicle(id) {
            let v = self.vehicles.entry(id).or_default();
            v.awake = true;
            v.still = 0;
            v.rest = None;
        }
    }

    /// Wakes every body whose box comes within its own size of `lo`..`hi`.
    pub(super) fn wake_near(&mut self, lo: [f32; 3], hi: [f32; 3]) {
        let ids: Vec<u32> = self.runtime.with_parts();
        for id in ids {
            let Some((blo, bhi)) = self.world_box(id) else { continue };
            let m = (0..3).map(|a| bhi[a] - blo[a]).fold(0.0f32, f32::most);
            if (0..3).all(|a| bhi[a] + m >= lo[a] && blo[a] - m <= hi[a]) {
                self.wake(id);
            }
        }
    }

    /// Wakes the bodies an action may have changed things about (`World::apply`): near what it
    /// carved or added, and what was placed, moved or fell; every body, if something was taken away
    /// or undone, or water changed.
    pub(super) fn wake_after(&mut self, action: &super::Action, outcome: &Outcome, edits_before: usize, water_before: u64) {
        use super::Action as A;
        if self.runtime.with_parts().is_empty() {
            return;
        }
        let everything = matches!(action, A::Remove { .. } | A::Cut { .. } | A::Grab { .. } | A::Undo | A::Redo | A::Settle | A::Upgrade { .. })
            || self.water.revision() != water_before
            || self.edits.len() < edits_before;
        if everything {
            self.wake_all();
            return;
        }
        // Heavier or lighter by a piece, or with something to burn again.
        if let A::Fit { host: id, .. } | A::Fuel { id, .. } = action {
            self.wake(self.whole_of(*id));
        }
        let boxes: Vec<([f32; 3], [f32; 3])> = self.edits.edits()[edits_before.min(self.edits.len())..].iter().map(|e| e.influence_bounds()).collect();
        for (lo, hi) in boxes {
            self.wake_near(lo, hi);
        }
        if let Outcome::Done(s) = outcome {
            let mut ids: Vec<u32> = s.added.iter().chain(&s.fell).copied().collect();
            ids.extend(s.moved.iter().filter_map(|m| m.what.clone().element()));
            for id in ids {
                // A body just placed or set down has settled already.
                if self.is_vehicle(id) && matches!(action, A::Place { .. } | A::Drop { .. } | A::Return) {
                    continue;
                }
                if let Some((lo, hi)) = self.world_box(id) {
                    self.wake_near(lo, hi);
                }
            }
        }
    }

    /// Wakes every body.
    pub(super) fn wake_all(&mut self) {
        for id in self.runtime.with_parts() {
            self.wake(id);
        }
    }

    /// The bodies moving now, as a save records them (`body` records): one at rest is not.
    pub fn moving_bodies(&self) -> Vec<crate::SavedBody> {
        self.vehicles.iter().filter(|(id, v)| v.awake && self.is_vehicle(**id)).map(|(&id, v)| crate::SavedBody { id, v: v.v, w: v.w }).collect()
    }

    /// Bodies a save says were moving: awake again, going as they went.
    pub(super) fn restore_bodies(&mut self, saved: &[crate::SavedBody]) {
        for b in saved {
            if self.is_vehicle(b.id) {
                let v = self.vehicles.entry(b.id).or_default();
                v.v = b.v;
                v.w = b.w;
                v.awake = true;
            }
        }
    }

    /// Gives the body `id` a push: `dv` more velocity (m/s), and wakes it.
    pub(super) fn push_vehicle(&mut self, id: u32, dv: [f32; 3]) {
        if !self.is_vehicle(id) {
            return;
        }
        let v = self.vehicles.entry(id).or_default();
        v.v = add(v.v, dv);
        self.wake(id);
    }

    /// Forgets the body `id` (gone, carried, cut apart).
    pub(super) fn forget_vehicle(&mut self, id: u32) {
        self.vehicles.remove(&id);
    }

    /// Asks the parts of `id` as its control asked (`Command::Drive`, clamped), and wakes it.
    pub(super) fn ask_parts(&mut self, id: u32, asked: &[PartInput]) {
        let n = self.runtime.parts_of(id).map_or(0, |p| p.parts.len()) as u32;
        let v = self.vehicles.entry(id).or_default();
        for a in asked {
            if a.part < n {
                v.inputs.insert(a.part, a.clamped());
            }
        }
        self.wake(id);
    }

    /// The body `id`'s build (its mass, inertia, points and cells), made again when what it was made
    /// for changed.
    fn build_of(&mut self, id: u32) -> Option<Arc<Build>> {
        use std::hash::{Hash, Hasher};
        let pl = self.find(id)?.clone();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for e in &pl.local_edits {
            (e.op as u8, e.center.map(f32::to_bits), e.blend.to_bits(), e.stamp_size.to_bits()).hash(&mut h);
            match e.shape {
                crate::Shape::Sphere { radius } => (0u8, radius.to_bits()).hash(&mut h),
                crate::Shape::Box { half, round } => (1u8, half.map(f32::to_bits), round.to_bits()).hash(&mut h),
                crate::Shape::Cylinder { radius, half_height, round } => (2u8, radius.to_bits(), half_height.to_bits(), round.to_bits()).hash(&mut h),
            }
        }
        let key = BuildKey {
            module: pl.module.clone(),
            seed: pl.seed,
            params: pl.params.iter().map(|p| p.to_bits()).collect(),
            scale: pl.scale.to_bits(),
            clips: pl.clips.iter().map(|c| c.key_bits()).collect(),
            promoted: pl.promoted,
            local_edits_len: pl.local_edits.len(),
            local_edits_hash: h.finish(),
            terrain_rev: if pl.is_promoted() { self.edits.revision() } else { 0 },
        };
        if let Some((k, b)) = self.vehicles.get(&id).and_then(|v| v.build.as_ref())
            && *k == key
        {
            return Some(b.clone());
        }
        let parts = self.runtime.parts_of(id)?.clone();
        let phys = self.physics_of(id)?;
        let scene = self.runtime.local_scene_of(id)?.clone();
        let solid = super::relations::solid_points(&scene, PlacementTransform::with_rot([0.0; 3], [0.0, 0.0, 0.0, 1.0], 1.0));
        let sdf = self.catalog.mesh_sdf_of(&pl).ok().flatten();
        let inside = |p: [f32; 3]| sdf.as_ref().and_then(|m| m.sample(p, 0.5)).is_some_and(|a| a.distance < 0.0);
        let mid = [0, 1, 2].map(|a| 0.5 * (phys.local_lo[a] + phys.local_hi[a]));
        let centre = vehicle::mass_centre(&scene).filter(|c| (0..3).all(|a| c[a] >= phys.local_lo[a] - 1e-3 && c[a] <= phys.local_hi[a] + 1e-3)).unwrap_or(mid);
        let mut b = vehicle::build(&parts, pl.scale, &solid, centre, phys.local_lo, phys.local_hi, phys.local_volume_m3, phys.world_mass_kg, &inside);
        if !pl.is_promoted() {
            // What lies deep in another piece of it is met by nothing.
            let mut skin = super::relations::skin_points(&scene, SKIN_GAP * b.span / pl.scale.most(1e-6), MOST_SKIN);
            skin.retain(|p| sdf.as_ref().and_then(|m| m.sample(*p, 0.0)).is_none_or(|a| a.distance > -PEN_MOST * b.span / pl.scale.most(1e-6)));
            let h = CLOSE_BY * b.span / pl.scale.most(1e-6);
            let whole = sdf.clone().map(|mesh| OwnSolid { mesh, edits: Vec::new() });
            let faces = |p: [f32; 3]| whole.as_ref().and_then(|m| faces_at(m, p, h));
            b.faces = b.points.iter().map(|&p| faces(p)).collect();
            b.skin = Arc::new(skin.into_iter().map(|p| (p, faces(p))).collect());
        }
        // Carved, it touches by what of its surface is left.
        if let Some(keep) = self.carved_keeps(id, &b.points, 0.02) {
            let kept: Vec<[f32; 3]> = b.points.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| *p).collect();
            if !kept.is_empty() {
                b.points = kept;
            }
        }
        // Its blades meet things as the discs they sweep.
        let blades = vehicle::blades(&parts);
        b.faces.resize(b.points.len(), None);
        b.blades = blades.len();
        b.faces.extend(blades.iter().map(|p| p.1));
        b.points.extend(blades.iter().map(|p| p.0));
        if !b.skin.is_empty() {
            b.skin = Arc::new(b.skin.iter().copied().chain(blades).collect());
        }
        let b = Arc::new(b);
        self.vehicles.entry(id).or_default().build = Some((key, b.clone()));
        Some(b)
    }

    /// The power of whoever works `id` (watts): as heavy and as strong as they are, and in proportion
    /// to their size as their body is (`body`: gravity scaled with them, so they go as many of their
    /// heights a second as a person does), `size²` more than their weight alone; nought if no one.
    fn muscle_of(&self, id: u32, actor: Option<(&str, f32)>) -> f32 {
        let Some(worker) = self.worker_of(id) else { return 0.0 };
        let size = match actor {
            Some((a, size)) if a == worker => size,
            _ => self.characters.get(&worker).map_or(crate::SIZES[1].1, |c| c.spec.body.height),
        };
        let mass = self.player_mass_kg(&worker, size);
        let usual = crate::cut::max_carry_mass_kg(size).most(1e-6);
        let strength = (self.player_strength_kg(&worker, size) / usual).clamp(0.5, 3.0);
        let r = size / crate::SIZES[1].1;
        vehicle::MUSCLE_W_PER_KG * mass * strength * (r * r)
    }

    /// What `id`'s parts are asked now: as last asked while someone works it; with no one, nothing
    /// driven and what brakes, braked.
    fn inputs_of(&self, id: u32, parts: &Parts) -> Vec<PartInput> {
        if self.worker_of(id).is_some() {
            return self.vehicles.get(&id).map_or_else(Vec::new, |v| v.inputs.values().copied().collect());
        }
        parts.parts.iter().enumerate().filter(|(_, p)| p.brakes).map(|(k, _)| PartInput { part: k as u32, throttle: 0.0, steer: 0.0, brake: 1.0 }).collect()
    }

    /// What the medium is at `p` (world), for a viewer `size` tall: air, water, cloud, or solid.
    pub fn medium_at(&mut self, p: [f32; 3], size: f32) -> Medium {
        let mut out = Vec::new();
        if crate::Region::sample(&mut self.region, &[p], size.clamp(SMALLEST, LARGEST), &mut out).is_err() {
            return Medium::Air;
        }
        out.first().map_or(Medium::Air, |a| Medium::of(*a))
    }

    /// The ground's height at `(x, z)` (the terrain and the SDF elements on it, through water and
    /// cloud), looked for from 30 m above to 30 m below nought.
    pub fn ground_height(&mut self, x: f32, z: f32) -> Option<f32> {
        let first = self.ground_below(&[[x, 30.0, z]], 60.0, 1.7, &[])[0]?;
        self.ground_below(&[[x, first + 1.0, z]], 1.2, 0.2, &[])[0]
    }

    /// Whether `id`, carrying `load` kg more, would sink where it is: in water, heavier than all it
    /// may displace.
    pub(super) fn would_sink(&mut self, id: u32, load: f32) -> bool {
        let Some(b) = self.build_of(id) else { return false };
        let Some(tf) = self.find(id).map(|p| p.transform()) else { return false };
        let pts: Vec<[f32; 3]> = b.cells.iter().map(|c| tf.local_to_world_point(c.at)).collect();
        let mut out = Vec::new();
        let size = b.span.clamp(SMALLEST, LARGEST);
        if crate::Region::sample(&mut self.region, &pts, size, &mut out).is_err() {
            return false;
        }
        let wet = out.iter().any(|a| a.material == Material::Water && a.distance < 0.0);
        let most: f32 = b.cells.iter().map(|c| c.volume).sum::<f32>() * WATER_DENSITY;
        wet && b.mass + load > most
    }

    /// The state of `id` as the world keeps it: where its middle is, its turn, and how it moves.
    fn state_of(&self, id: u32, b: &Build) -> Option<State> {
        let tf = self.find(id)?.transform();
        let v = self.vehicles.get(&id).cloned().unwrap_or_default();
        Some(State { com: tf.local_to_world_point(b.com), rot: tf.rot, v: v.v, w: v.w })
    }

    /// The transform a body of `b` is at in `state`.
    fn transform_of(b: &Build, state: &State) -> PlacementTransform {
        let off = quat_rotate(state.rot, scale(b.com, b.scale));
        PlacementTransform::with_rot(sub(state.com, off), state.rot, b.scale)
    }

    /// What the world answers about a body in `state`: its points' distances to what is solid (and,
    /// for those in it or touching it, which way it faces), its ground parts' contacts, and what its
    /// cells, its driven parts and its middle are in. The points it asked.
    ///
    /// Of its blades, those `through` something as it began (found here, if not given) are not in it.
    fn query(&mut self, ctx: &Ctx<'_>, state: &State, h: f32, through: Option<&std::collections::BTreeSet<usize>>) -> (Query, usize) {
        let b = ctx.build;
        let tf = Self::transform_of(b, state);
        let size = b.span.clamp(SMALLEST, LARGEST);
        let mut pts: Vec<[f32; 3]> = b.points.iter().map(|&p| tf.local_to_world_point(p)).collect();
        let n_body = pts.len();
        let ground: Vec<usize> = (0..ctx.parts.parts.len()).filter(|&k| ctx.parts.parts[k].kind.touches_ground()).collect();
        for &k in &ground {
            let p = &ctx.parts.parts[k];
            let hub = tf.local_to_world_point(p.at);
            let hg = 0.25 * p.size[0] * b.scale;
            for t in TETRA {
                pts.push(add(hub, scale(t, hg)));
            }
        }
        let speed = len(state.v) + len(state.w) * b.span;
        // How far what is solid is asked exactly: as far as any answer is read. A point's room is
        // read only up to the way it goes in `h` (no point goes faster than `speed` times the root
        // of three: none is farther than that many spans from the middle), a ground part's
        // distances only within its reach, what is touched or gone into only near nought; past
        // `far` every answer is `far`, so what is there is no one's guess. (Asked out to the body's
        // whole span, a car among many things measured each of them exactly at every point: four
        // bots' placed solids 17.4 s in 40 s, 2.9 s since; 2026-12-12.)
        let reach = ground.iter().map(|&k| 2.0 * ctx.parts.parts[k].size[0] * b.scale).fold(2.0 * NEAR * b.span, f32::most);
        let far = reach.most(4.0 * speed * h);
        let (mut d, mut nodes, mut gave) = self.solid_distances_marked(&pts, size, far, far, Some(far), &ctx.ex, &ctx.bodies);
        let mut spent = pts.len();
        // Its blades turn over who stands by it: a player is in the way of its body alone.
        let blades = b.blade_points();
        let over: Vec<usize> = blades.clone().filter(|&i| matches!(nodes[i], Node::Player(_))).collect();
        if !over.is_empty() {
            let there: Vec<[f32; 3]> = over.iter().map(|&i| pts[i]).collect();
            spent += there.len();
            let (od, on, og) = self.solid_distances_marked(&there, size, far, far, Some(far), &ctx.ex, &[]);
            for (((&i, d1), n1), g1) in over.iter().zip(od).zip(on).zip(og) {
                (d[i], nodes[i], gave[i]) = (d1, n1, g1);
            }
        }
        // Which way the surface faces where a point is in it, or touching it: the deepest first. A
        // point in water (or cloud) touches nothing there: its answer is how far the water's surface
        // is.
        let near = NEAR * b.span;
        let mut touching: Vec<usize> = (0..n_body).filter(|&i| d[i] < near && !gave[i]).collect();
        touching.sort_by(|&i, &j| d[i].total_cmp(&d[j]).then(i.cmp(&j)));
        // Its blades are stopped by what they meet, and press on nothing (`pushes`).
        let (mut turning, mut body): (Vec<usize>, Vec<usize>) = touching.into_iter().partition(|i| b.blade_points().contains(i));
        body.truncate(MOST_NORMALS);
        turning.truncate(MOST_NORMALS / 2);
        let mut touching = [body, turning].concat();
        let mut normals = BTreeMap::new();
        if !touching.is_empty() {
            // One in something is asked close by: a hull is thin (`faces_there`).
            let inside: Vec<usize> = touching.iter().copied().filter(|&i| d[i] < 0.0).collect();
            touching.retain(|&i| d[i] >= 0.0);
            let there: Vec<[f32; 3]> = inside.iter().map(|&i| pts[i]).collect();
            spent += 6 * there.len();
            for (i, n) in inside.iter().zip(self.faces_there(ctx, &there)) {
                if let Some(n) = n {
                    normals.insert(*i, n);
                }
            }
            let hg = (0.01 * b.span).most(1e-3);
            let mut gp = Vec::with_capacity(touching.len() * 3);
            for &i in &touching {
                for a in 0..3 {
                    let mut q = pts[i];
                    q[a] += hg;
                    gp.push(q);
                }
            }
            let (gd, _) = self.solid_distances(&gp, size, far, &ctx.ex, &ctx.bodies);
            spent += gp.len();
            for (j, &i) in touching.iter().enumerate() {
                let g = [0, 1, 2].map(|a| (gd[3 * j + a] - d[i]) / hg);
                if len(g) > 1e-6 {
                    normals.insert(i, (unit(g), len(g).clamp(0.3, 1.5)));
                }
            }
        }
        // A disc its blades sweep that is through something as it begins (put down so, or turned over
        // there: far in it, or nearer its far side) is held by it nowhere until it is out of it: what of
        // it is in there presses toward its hub, so it comes out (`pushes`).
        let disc = |i: usize| b.disc_of(i);
        let inside: Vec<usize> = blades.clone().filter(|&i| d[i] < 0.0 && !gave[i]).collect();
        let far_in = |i: &usize| d[*i] < -LODGED * b.span || normals.get(i).zip(b.faces[*i]).is_none_or(|((n, _), way)| dot(*n, tf.local_to_world_dir(way)) > -FACING);
        let discs: std::collections::BTreeSet<usize> = match through {
            Some(was) => was.iter().map(|&i| disc(i)).collect(),
            None => inside.iter().filter(|i| far_in(i)).map(|&i| disc(i)).collect(),
        };
        let through: std::collections::BTreeSet<usize> = inside.into_iter().filter(|&i| discs.contains(&disc(i))).collect();
        for i in blades.filter(|&i| discs.contains(&disc(i))) {
            d[i] = far;
        }
        // The ground parts' contacts, from the distances about each hub; in water (where the area
        // answers only how far the water's surface is), from the ground straight below the hub.
        let mut contacts = BTreeMap::new();
        let mut contact_pts = Vec::new();
        let wet: Vec<usize> = ground.iter().enumerate().filter(|&(g, _)| (0..4).any(|i| gave[n_body + 4 * g + i])).map(|(_, &k)| k).collect();
        if !wet.is_empty() {
            let hubs: Vec<[f32; 3]> = wet.iter().map(|&k| tf.local_to_world_point(ctx.parts.parts[k].at)).collect();
            let most = wet.iter().map(|&k| 1.5 * ctx.parts.parts[k].size[0] * b.scale).fold(0.0f32, f32::most);
            let mut skip = ctx.ex.elements.clone();
            skip.extend(self.held_ids());
            let below = self.ground_below(&hubs, most, size, &skip);
            spent += 8 * hubs.len();
            for (j, &k) in wet.iter().enumerate() {
                let r = ctx.parts.parts[k].size[0] * b.scale;
                let Some(floor) = below[j] else { continue };
                let depth = r - (hubs[j][1] - floor);
                if depth > 0.0 {
                    let point = [hubs[j][0], floor, hubs[j][2]];
                    contact_pts.push((k, [point[0], floor - 0.05 * r, point[2]]));
                    contacts.insert(k, Contact { depth, normal: [0.0, 1.0, 0.0], point, grip: 0.0 });
                }
            }
        }
        for (g, &k) in ground.iter().enumerate() {
            if wet.contains(&k) {
                continue;
            }
            let p = &ctx.parts.parts[k];
            let r = p.size[0] * b.scale;
            let hg = 0.25 * r;
            let ds = &d[n_body + 4 * g..n_body + 4 * g + 4];
            let mean = 0.25 * (ds[0] + ds[1] + ds[2] + ds[3]);
            let grad = [0, 1, 2].map(|a| 0.75 / hg * (TETRA[0][a] * ds[0] + TETRA[1][a] * ds[1] + TETRA[2][a] * ds[2] + TETRA[3][a] * ds[3]));
            if len(grad) < 1e-6 {
                continue;
            }
            // How far the ground truly is: its distance divided by how fast it grows.
            let mean = mean / len(grad).clamp(0.3, 1.5);
            let normal = unit(grad);
            // A leg reaches down from its hip, less the more it lies on its side, and not up at all: on its back it
            // stood half a metre over the ground.
            let reach = if p.kind == PartKind::Leg { r * (2.0 * dot(normal, tf.local_to_world_dir([0.0, 1.0, 0.0]))).clamp(0.0, 1.0) } else { r };
            let depth = reach - mean;
            if depth <= 0.0 {
                continue;
            }
            let hub = tf.local_to_world_point(p.at);
            let point = sub(hub, scale(normal, mean.most(0.0)));
            // How well what it touches holds: an element by what it is mostly made of; the terrain
            // by what is just under the contact (asked below).
            let nearest = (0..4).min_by(|&i, &j| ds[i].total_cmp(&ds[j])).map_or(Node::Terrain, |i| nodes[n_body + 4 * g + i].clone());
            let grip = match nearest {
                Node::Element(e) => self.physics_of(e).map_or(0.6, |ph| material_props(ph.dominant_material).grip),
                Node::Player(_) => 0.3,
                Node::Object(..) => material_props(Material::Wood).grip,
                _ => {
                    contact_pts.push((k, sub(point, scale(normal, 0.05 * r))));
                    0.0
                }
            };
            contacts.insert(k, Contact { depth, normal, point, grip: grip * ctx.strengths.grip });
        }
        // What the cells, the driven parts, the terrain under contacts, and the middle are in.
        let mut mp = Vec::new();
        for c in &b.cells {
            mp.push(tf.local_to_world_point([c.at[0], c.at[1] + c.half[1], c.at[2]]));
            mp.push(tf.local_to_world_point(c.at));
        }
        let working: Vec<usize> = (0..ctx.parts.parts.len()).filter(|&k| !matches!(ctx.parts.parts[k].kind, PartKind::Wheel | PartKind::Leg | PartKind::Hull | PartKind::Motor)).collect();
        for &k in &working {
            mp.push(tf.local_to_world_point(ctx.parts.parts[k].at));
        }
        for (_, p) in &contact_pts {
            mp.push(*p);
        }
        mp.push(state.com);
        let mut out = Vec::new();
        if crate::Region::sample(&mut self.region, &mp, size, &mut out).is_err() || out.len() != mp.len() {
            out = vec![Answer::new(1.0, Material::Soil); mp.len()];
        }
        spent += mp.len();
        let nc = b.cells.len();
        let cells = (0..nc).map(|i| (out[2 * i], out[2 * i + 1])).collect();
        let at_parts = working.iter().enumerate().map(|(j, &k)| (k, out[2 * nc + j])).collect();
        for (j, (k, _)) in contact_pts.iter().enumerate() {
            let a = out[2 * nc + working.len() + j];
            let grip = if a.material.is_solid() { material_props(a.material).grip } else { material_props(Material::Soil).grip };
            if let Some(c) = contacts.get_mut(k) {
                c.grip = grip * ctx.strengths.grip;
            }
        }
        let middle = out[out.len() - 1];
        let others = Self::others_in(ctx, &tf);
        let mut within: Vec<usize> = (0..others.len()).filter(|&i| others[i] < 0.0).collect();
        within.sort_by(|&i, &j| others[i].total_cmp(&others[j]).then(i.cmp(&j)));
        within.truncate(MOST_NORMALS);
        spent += others.len() + 6 * within.len();
        let others_push = within
            .into_iter()
            .filter_map(|i| {
                let out = Self::facing_out(ctx, &tf, ctx.others[i].at)?;
                let o = &ctx.others[i];
                let push = scale(out, -1.0);
                let push = match o.faces {
                    Some(f) => met(dot(f, out), -others[i] / o.span.least(b.span), push, f, sub(state.com, o.at))?,
                    None => push,
                };
                Some((i, push))
            })
            .collect();
        (Query { d: d[..n_body].to_vec(), nodes: nodes[..n_body].to_vec(), wet: gave[..n_body].to_vec(), normals, contacts, cells, at_parts, middle, others, others_push, through }, spent)
    }

    /// How far each of the other bodies' points is in a body at `tf`: nought where it is not.
    fn others_in(ctx: &Ctx<'_>, tf: &PlacementTransform) -> Vec<f32> {
        let Some(solid) = &ctx.solid else { return Vec::new() };
        let inv = 1.0 / tf.scale.most(1e-4);
        ctx.others.iter().map(|o| solid.distance(tf.world_to_local_point(o.at), o.r * inv).map_or(0.0, |d| (d * tf.scale - o.r).least(0.0))).collect()
    }

    /// Which way a body at `tf` faces at the world point `p` (in it, or near it): out of it.
    fn facing_out(ctx: &Ctx<'_>, tf: &PlacementTransform, p: [f32; 3]) -> Option<[f32; 3]> {
        let solid = ctx.solid.as_ref()?;
        let local = tf.world_to_local_point(p);
        let h = CLOSE_BY * ctx.build.span / tf.scale.most(1e-4);
        faces_at(solid, local, h).map(|n| tf.local_to_world_dir(n))
    }

    /// What pushes a body in `state` with `q` answered about it, over a step `h`.
    /// What it presses on that it may push on (`struck`) is given as much the other way.
    fn pushes(ctx: &Ctx<'_>, state: &State, q: &Query, h: f32, struck: &mut BTreeMap<u32, Struck>) -> Pushes {
        let b = ctx.build;
        let s = b.scale;
        // What its parts push, reckoned in its own frame (speeds `1 / s` as fast, its parts as made,
        // `power_to`), is `s⁴` as hard in the world's: as its weight is, in proportion.
        let (own, world) = (1.0 / s, s * s * s * s);
        let tf = Self::transform_of(b, state);
        let g = ctx.strengths.gravity;
        let m = ctx.mass;
        let mut out = Pushes::default();
        out.push(state, state.com, [0.0, -g * m, 0.0], By::Gravity);
        let axes = [state.dir([1.0, 0.0, 0.0]), state.dir([0.0, 1.0, 0.0]), state.dir([0.0, 0.0, 1.0])];
        let forward = scale(axes[2], -1.0);
        let input = |k: usize| ctx.inputs.iter().rev().find(|i| i.part as usize == k).copied().unwrap_or_default();
        let wind = ctx.strengths.wind;
        // Turned about the element's up by `steer` of `steers`.
        let steered = |axis: [f32; 3], k: usize| {
            let p = &ctx.parts.parts[k];
            let a = input(k).steer * p.steers;
            if a == 0.0 {
                return unit(axis);
            }
            let (c, sn) = (crate::math::cos(a), crate::math::sin(a));
            unit([axis[0] * c + axis[2] * sn, axis[1], -axis[0] * sn + axis[2] * c])
        };
        // Its wheels and legs, on their contacts.
        let ground = ctx.parts.parts.iter().filter(|p| p.kind.touches_ground()).count().max(1) as f32;
        let touching = q.contacts.len().max(1) as f32;
        for (&k, c) in &q.contacts {
            let p = &ctx.parts.parts[k];
            let r = p.size[0] * s;
            let stiff = m * g.most(s) / (ground * vehicle::WHEEL_REST * r);
            let damp = 2.0 * 0.7 * (stiff * m / ground).sqrt();
            let axle = tf.local_to_world_dir(steered(p.axis, k));
            let v = state.velocity_at(c.point);
            let i = input(k);
            let along = (dot(v, forward).abs() * own).most(1.0);
            let mut drive = if ctx.power[k] > 0.0 { i.throttle * ctx.power[k] / along * world } else { 0.0 };
            // Worked by hand by one walking with it, no faster than they walk.
            if drive != 0.0 && ctx.pace.is_finite() && ctx.parts.motors_of(k).next().is_none() {
                let going = dot(v, forward) * i.throttle.signum();
                drive *= (1.0 - going / ctx.pace.most(1e-3)).clamp(0.0, 1.0);
            }
            let brake = if p.brakes { i.brake } else { 0.0 };
            let rolls = p.kind == PartKind::Wheel;
            let gravity = [0.0, -g, 0.0];
            // How much of it this contact stops along a way: its share of all of it, but no more
            // than `TURN_HELD` of a turn about its middle, which is lighter at its wheels than all of
            // it (`mass_at`), its contacts together stop in a step (each stops half its share's
            // speed).
            let share = |way: [f32; 3]| m.least(2.0 * TURN_HELD * Self::mass_at(ctx, state, c.point, way)) / touching;
            let all = vehicle::wheel_push(c, axle, forward, v, stiff, damp, share, h, drive, brake, rolls, gravity);
            if drive != 0.0 {
                let held = vehicle::wheel_push(c, axle, forward, v, stiff, damp, share, h, 0.0, brake, rolls, gravity);
                out.push(state, c.point, held, By::Contact);
                out.push(state, c.point, sub(all, held), By::Part);
            } else {
                out.push(state, c.point, all, By::Contact);
            }
        }
        // The rest of it, where its points are in something.
        let pts: Vec<[f32; 3]> = b.points.iter().map(|&p| tf.local_to_world_point(p)).collect();
        let n_expect = ((pts.len() - b.blades) as f32 / 4.0).most(4.0);
        let stiff = m * g.most(s) / (n_expect * vehicle::REST_DEPTH * b.span);
        let damp = 2.0 * 0.7 * (stiff * m / n_expect).sqrt();
        let ours = q.normals.iter().filter(|&(&i, _)| q.d[i] < 0.0 && !b.blade_points().contains(&i)).filter_map(|(&i, &(n, rate))| {
            // Ground is no thin thing, and a body dug into it comes out the nearest way; but not
            // who rides it (a bar of stone at their head).
            let faces = b.faces.get(i).copied().flatten().filter(|_| q.nodes[i] != Node::Terrain || i + b.riders >= b.points.len());
            let depth = -q.d[i] / rate;
            let n = match faces.map(|f| tf.local_to_world_dir(f)) {
                Some(f) => met(dot(f, n), depth / b.span, n, scale(f, -1.0), sub(state.com, pts[i]))?,
                None => n,
            };
            Some((pts[i], n, depth, q.nodes[i].clone().element()))
        });
        // And where another body's points are in it: what they are of stands as firm as the ground.
        // (Only kept from going deeper there, a car the water lifts under a boat was pinned on the
        // boat's edge, as deep in it as anything may be: hand test, G18.)
        let theirs = q.others_push.iter().map(|&(i, n)| {
            let o = &ctx.others[i];
            (o.at, n, -q.others[i] * (b.span / o.span.most(1e-4)).most(1.0), Some(o.of))
        });
        let pressed: Vec<Pressed> = ours.chain(theirs).collect();
        let share = m / (pressed.len().max(1) as f32);
        // Under water what it touches is slippery (wet wood on wood).
        let mu = if Medium::of(q.middle) == Medium::Water { 0.2 } else { 0.5 } * ctx.strengths.grip;
        for (at, n, depth, of) in pressed {
            let met = of.filter(|_| n[1].abs() < ASIDE).and_then(|e| struck.get_mut(&e)).filter(|s| s.ahead_of(state));
            // As fast as it goes over what it meets, and no harder than would stop the lighter of them.
            let v = met.as_ref().map_or(state.velocity_at(at), |s| sub(state.velocity_at(at), s.state.velocity_at(at)));
            let share_of_two = met.as_ref().map_or(1.0, |s| s.mass / (s.mass + m));
            let vn = dot(v, n);
            let press = (share_of_two * (stiff * depth.least(0.1 * b.span) - damp * vn)).most(0.0);
            if press <= 0.0 {
                continue;
            }
            // Friction: what would stop it sliding (half its speed this step, and gravity along the
            // surface as much as this point bears the weight), within its grip.
            let gt = sub([0.0, -g, 0.0], scale(n, -g * n[1]));
            let bears = press / (g * n[1]).abs().most(1e-3 * g.least(1.0));
            let want = add(scale(sub(v, scale(n, vn)), 0.5 * share / h), scale(gt, bears));
            let t = len(want);
            let fric = if t > 1e-18 { (mu * press).least(t) / t } else { 0.0 };
            let force = sub(scale(n, press), scale(want, fric * share_of_two));
            out.push(state, at, force, By::Contact);
            if let Some(s) = met {
                s.kick(at, scale(force, -h));
            }
        }
        // A disc its blades sweep that is through something comes out of it, as slowly as it is let.
        let (into, n) = q.through.iter().fold(([0.0; 3], 0), |(sum, n), &i| (add(sum, b.faces[i].map_or([0.0; 3], |f| tf.local_to_world_dir(f))), n + 1));
        if n > 0 && len(into) > 1e-6 {
            let way = scale(unit(into), -1.0);
            let press = m * (OUT_OF_IT * g - 2.0 * dot(state.v, way)).most(0.0);
            out.push(state, state.com, scale(way, press), By::Contact);
        }
        // What displaces water: held up as much as it displaces, slowed as it goes through it.
        for (c, (top, middle)) in b.cells.iter().zip(&q.cells) {
            let wet = vehicle::wet_share(*top, *middle, c.half[1] * s);
            if wet <= 0.0 {
                continue;
            }
            let at = tf.local_to_world_point(c.at);
            out.push(state, at, [0.0, WATER_DENSITY * g * c.volume * wet, 0.0], By::Medium);
            let f = vehicle::cell_drag(c, axes, state.velocity_at(at), Medium::Water, wet);
            out.push(state, at, f, By::Medium);
        }
        // The air (or cloud) it goes through, about its middle.
        let around = Medium::of(q.middle);
        if matches!(around, Medium::Air | Medium::Cloud | Medium::Mist) {
            let rel = sub(state.v, wind);
            let k = 0.5 * around.density() * around.drag() * 0.6 * b.frontal * len(rel);
            out.push(state, state.com, scale(rel, -k), By::Medium);
        }
        // Its parts, each in what it is in.
        for (&k, a) in &q.at_parts {
            let p = &ctx.parts.parts[k];
            if !vehicle::may_work(p.kind, &ctx.strengths) && p.kind != PartKind::Wing {
                continue;
            }
            let medium = Medium::of(*a);
            let at = tf.local_to_world_point(p.at);
            let v = state.velocity_at(at);
            let i = input(k);
            match p.kind {
                PartKind::Paddle | PartKind::Propeller | PartKind::Rotor => {
                    let axis = tf.local_to_world_dir(steered(p.axis, k));
                    let t = world * if p.kind == PartKind::Paddle {
                        vehicle::paddle_thrust(ctx.power[k], i.throttle, p.size[0], medium.density(), dot(v, axis) * own)
                    } else {
                        let area = std::f32::consts::PI * p.size[0] * p.size[0];
                        vehicle::thrust(ctx.power[k], i.throttle, area, medium.density(), dot(v, axis) * own)
                    };
                    let t = if p.kind == PartKind::Rotor { t * ctx.strengths.lift } else { t };
                    out.push(state, at, scale(axis, t), By::Part);
                }
                PartKind::Jet => {
                    let axis = tf.local_to_world_dir(steered(p.axis, k));
                    let t = world * vehicle::jet_thrust(ctx.power[k], i.throttle, medium.breathes());
                    out.push(state, at, scale(axis, t), By::Part);
                }
                PartKind::Wing => {
                    let up = tf.local_to_world_dir(unit(p.axis));
                    let chord = unit(sub(forward, scale(up, dot(forward, up))));
                    let air = if medium == Medium::Water { v } else { sub(v, wind) };
                    let f = vehicle::wing_push(up, chord, p.size[0] * p.size[2], medium.density(), scale(air, own), i.steer * p.steers, ctx.strengths.lift);
                    out.push(state, at, scale(f, world), By::Medium);
                }
                PartKind::Sail => {
                    let normal = tf.local_to_world_dir(steered(p.axis, k));
                    let rel = if medium == Medium::Water { scale(v, -1.0) } else { sub(wind, v) };
                    out.push(state, at, scale(vehicle::sail_push(normal, p.size[0], medium.density(), scale(rel, own)), world), By::Medium);
                }
                _ => {}
            }
        }
        out
    }

    /// Whether something bears a body from below, as `q` was answered about it: a wheel or leg, a point of it on
    /// something, or water. Its blades never do: they stop it, but it does not stand on them.
    fn borne(ctx: &Ctx<'_>, q: &Query) -> bool {
        let b = ctx.build;
        ctx.strengths.gravity.abs() < 1e-3
            || !q.contacts.is_empty()
            || q.normals.iter().any(|(i, n)| q.d[*i] < NEAR * b.span && n.0[1] >= super::relations::LEVEL && !b.blade_points().contains(i))
            || q.others_push.iter().any(|(_, n)| n[1] >= super::relations::LEVEL)
            || b.cells.iter().zip(&q.cells).any(|(c, (top, middle))| vehicle::wet_share(*top, *middle, c.half[1] * b.scale) > 0.0)
    }

    /// What a body in `state` turns by for a torque `x` (its inverse inertia, in the world).
    fn turns_by(ctx: &Ctx<'_>, state: &State, x: [f32; 3]) -> [f32; 3] {
        turns(ctx.inertia, state.rot, x)
    }

    /// How heavy a body in `state` is at the world point `at` along `way` (a unit): what a push there
    /// that way moves, turning it as it goes. Never more than its mass.
    fn mass_at(ctx: &Ctx<'_>, state: &State, at: [f32; 3], way: [f32; 3]) -> f32 {
        let r = sub(at, state.com);
        1.0 / (1.0 / ctx.mass.most(1e-18) + dot(way, cross(Self::turns_by(ctx, state, cross(r, way)), r))).most(1e-18)
    }

    /// Which way the surface faces that each of `pts`, points of a body, is in, and how fast its
    /// distance grows that way.
    fn faces_there(&mut self, ctx: &Ctx<'_>, pts: &[[f32; 3]]) -> Vec<Option<([f32; 3], f32)>> {
        let b = ctx.build;
        let h = CLOSE_BY * b.span;
        let mut asked = Vec::with_capacity(6 * pts.len());
        for p in pts {
            for a in 0..3 {
                for s in [-h, h] {
                    let mut q = *p;
                    q[a] += s;
                    asked.push(q);
                }
            }
        }
        let (d, _) = self.solid_distances(&asked, b.span.clamp(SMALLEST, LARGEST), 0.1 * b.span, &ctx.ex, &ctx.bodies);
        d.as_chunks::<6>().0.iter().map(|d| [d[1] - d[0], d[3] - d[2], d[5] - d[4]]).map(|g| (len(g) > 1e-9).then(|| (unit(g), (len(g) / (2.0 * h)).clamp(0.3, 1.5)))).collect()
    }

    /// Takes away what a body in `state` moves into the surface facing `n` with, at the world point
    /// `at` (an impact: it does not bounce), and has it go out of it there at `out` (m/s) at least.
    fn stop_into(ctx: &Ctx<'_>, state: &mut State, at: [f32; 3], n: [f32; 3], out: f32) {
        let vn = dot(state.velocity_at(at), n) - out;
        if vn >= 0.0 {
            return;
        }
        let r = sub(at, state.com);
        let rn = cross(r, n);
        let k = 1.0 / ctx.mass.most(1e-18) + dot(n, cross(Self::turns_by(ctx, state, rn), r));
        let j = -vn / k.most(1e-18);
        state.v = add(state.v, scale(n, j / ctx.mass.most(1e-18)));
        state.w = add(state.w, Self::turns_by(ctx, state, scale(rn, j)));
    }

    /// `stop_into` what gives way (`struck`): the two go on together there, each by how heavy it is.
    fn stop_against(ctx: &Ctx<'_>, state: &mut State, struck: &mut Struck, at: [f32; 3], n: [f32; 3]) {
        let vn = dot(sub(state.velocity_at(at), struck.state.velocity_at(at)), n);
        if vn >= 0.0 {
            return;
        }
        let j = -vn / (1.0 / Self::mass_at(ctx, state, at, n) + struck.lightness(at, n)).most(1e-18);
        state.v = add(state.v, scale(n, j / ctx.mass.most(1e-18)));
        state.w = add(state.w, Self::turns_by(ctx, state, scale(cross(sub(at, state.com), n), j)));
        struck.kick(at, scale(n, -j));
    }

    /// Where a step from `now` to `then` would take a body too deep into something: each point of it
    /// (or, counted after its own, of another body in it) deeper than `PEN_MOST` of its size and
    /// deeper than it was, the deepest first.
    fn too_deep(ctx: &Ctx<'_>, now: &Query, then: &Query) -> Vec<usize> {
        let b = ctx.build;
        let (most, hard) = (PEN_MOST * b.span, PEN_HARD * b.span);
        let own = then.d.len();
        // Another's point counts by the size of whose it is, if that is smaller: a long rowboat
        // drifted further over a small sailboat's points than that may be in anything.
        let pairs: Vec<(f32, f32)> = (0..own + then.others.len())
            .map(|i| {
                if i < own {
                    return (then.d[i], now.d[i]);
                }
                let i = i - own;
                let share = (b.span / ctx.others[i].span.most(1e-4)).most(1.0);
                (share * then.others[i], share * now.others.get(i).copied().unwrap_or(0.0))
            })
            .collect();
        // Already past `hard` (put there, or carried in), it goes any way that takes its deepest
        // point no deeper: coming out of a slab, its other points may go deeper.
        let deepest = |k: usize| pairs.iter().map(|p| if k == 0 { p.0 } else { p.1 }).fold(0.0f32, f32::least);
        let lodged = deepest(1) < -hard;
        let deeper = deepest(0) < -hard && deepest(0) < deepest(1);
        let mut over: Vec<usize> = (0..pairs.len())
            .filter(|&i| {
                let (t, n) = pairs[i];
                t < -most && ((t < n - 0.05 * most && !lodged) || (deeper && t < n))
            })
            .collect();
        over.sort_by(|&i, &j| pairs[i].0.total_cmp(&pairs[j].0).then(i.cmp(&j)));
        over.truncate(MOST_NORMALS);
        over
    }

    /// Steps a body `h` seconds from `state` (with `q` answered there, if known): in shorter steps
    /// where a point of it would cross more than the room it has. A step that would take it too deep
    /// into something (`too_deep`) is not taken: what it moved into it with there is taken away, at
    /// every point that came to be too deep at once, and it goes with what is left, sliding along
    /// what it touches, or tipping off it. (One point stopped each step, two at odds held a car
    /// under a boat's side and a copter on a wall for good, against its motor and its weight: hand
    /// test, G18, G19.) If that too is refused, however often it is tried, it stands still. What its
    /// parts and its medium gave it (joules), and the points it asked.
    ///
    /// Stopped by what it may push on (`struck`), it comes no further into it this step, as at a wall;
    /// but the two go on together (`stop_against`), and the other moves when it is stepped.
    fn advance(&mut self, ctx: &Ctx<'_>, state: &mut State, q: &mut Option<Query>, h: f32, struck: &mut BTreeMap<u32, Struck>) -> ((f32, f32), usize) {
        let b = ctx.build;
        let (mut left, mut spent, mut gave) = (h, 0usize, (0.0f32, 0.0f32));
        for round in 0..8 {
            if left <= 1e-7 {
                break;
            }
            let mut now = match q.take() {
                Some(now) => now,
                None => {
                    let (now, n) = self.query(ctx, state, left, None);
                    spent += n;
                    now
                }
            };
            // As far as every point not touching anything has room to go.
            let tf = Self::transform_of(b, state);
            let mut safe = f32::INFINITY;
            for (i, &p) in b.points.iter().enumerate() {
                if now.d[i] > NEAR * b.span && !now.wet[i] {
                    let sp = len(state.velocity_at(tf.local_to_world_point(p)));
                    if sp > 1e-6 {
                        safe = safe.least(now.d[i] / sp);
                    }
                }
            }
            let step = if round == 7 { left } else { left.least(safe.most(h / 8.0)) };
            let mut let_go = false;
            let unmoved = struck.clone();
            'again: loop {
                let pushes = Self::pushes(ctx, state, &now, step, struck);
                let pushed = vehicle::integrate(*state, &pushes, ctx.mass, ctx.inertia, step);
                let mut next = pushed;
                // What stops it: which point, where, which way that faces, and how fast it is to go out.
                let mut stops: Vec<(usize, [f32; 3], [f32; 3], f32)> = Vec::new();
                // And what that is, if it gives way.
                let mut by: BTreeMap<usize, u32> = BTreeMap::new();
                let mut slowed = 1.0;
                for tried in 0..=MOST_TRIES {
                    // Asked as far as a whole step's way: what is answered here is read again as the
                    // room of the next round, or of the next step, up to `h` on.
                    let (then, n) = self.query(ctx, &next, h, Some(&now.through));
                    spent += n;
                    let over = Self::too_deep(ctx, &now, &then);
                    // What its blades alone hold, refused every way it is pushed, or still and borne by nothing from
                    // below: they let go, and it slips off (hand test, G83: it hung on a wall by a rotor's rim).
                    if !let_go && (over.is_empty() || tried == MOST_TRIES) && !stops.is_empty() && stops.iter().all(|s| b.blade_points().contains(&s.0)) {
                        let still = len(next.v) + 0.5 * b.span * len(next.w) < STILL_SPEED * b.scale;
                        if tried == MOST_TRIES || (still && stops.iter().any(|s| s.2[1] > 0.0) && !Self::borne(ctx, &now)) {
                            let_go = true;
                            let discs: Vec<usize> = stops.iter().map(|s| b.disc_of(s.0)).collect();
                            now.through.extend(stops.iter().map(|s| s.0));
                            for i in b.blade_points().filter(|&i| discs.contains(&b.disc_of(i))) {
                                now.d[i] = f32::INFINITY;
                            }
                            struck.clone_from(&unmoved);
                            continue 'again;
                        }
                    }
                    if over.is_empty() {
                        gave.0 += pushes.parts * step;
                        gave.1 += pushes.medium * step;
                        *state = next;
                        if !by.is_empty() {
                            let mut on = State { v: pushed.v, w: scale(pushed.w, slowed), ..next };
                            for _ in 0..STOP_SWEEPS {
                                for &(i, at, n, out) in &stops {
                                    match by.get(&i).and_then(|e| struck.get_mut(e)) {
                                        Some(s) => Self::stop_against(ctx, &mut on, s, at, n),
                                        None => Self::stop_into(ctx, &mut on, at, n, out),
                                    }
                                }
                            }
                            *state = on;
                        }
                        *q = Some(then);
                        break;
                    }
                    if tried == MOST_TRIES {
                        *state = State { v: [0.0; 3], w: [0.0; 3], ..*state };
                        *q = Some(now);
                        break;
                    }
                    let ntf = Self::transform_of(b, &next);
                    let own = then.d.len();
                    for i in over {
                        let (at, facing, deeper) = if i < own {
                            let (from, to) = (tf.local_to_world_point(b.points[i]), ntf.local_to_world_point(b.points[i]));
                            (from, then.normals.get(&i).map_or_else(|| unit(sub(from, to)), |n| n.0), now.d[i] - then.d[i])
                        } else {
                            // Another's point it would close over: the way out of it there.
                            let p = ctx.others[i - own].at;
                            let Some(out) = Self::facing_out(ctx, &ntf, p) else { continue };
                            (p, scale(out, -1.0), now.others[i - own] - then.others[i - own])
                        };
                        let of = if i < own { then.nodes[i].clone().element() } else { Some(ctx.others[i - own].of) };
                        if let Some(e) = of.filter(|e| facing[1].abs() < ASIDE && struck.get(e).is_some_and(|s| s.ahead_of(&pushed))) {
                            by.insert(i, e);
                        }
                        match stops.iter_mut().find(|s| s.0 == i) {
                            // Stopped there already, it went deeper still, by a rounding or round a corner.
                            Some(s) => (s.2, s.3) = (facing, s.3 + (deeper.most(0.0) + 1e-5 * b.span) / step),
                            None => stops.push((i, at, facing, 0.0)),
                        }
                    }
                    // Hitting it hard, it loses half its spin.
                    if tried == 0 && stops.iter().any(|&(_, at, n, _)| dot(pushed.velocity_at(at), n) < -STILL_SPEED * b.scale) {
                        slowed = 0.5;
                    }
                    let mut kept = State { v: pushed.v, w: scale(pushed.w, slowed), ..*state };
                    for _ in 0..STOP_SWEEPS {
                        for &(_, at, n, out) in &stops {
                            Self::stop_into(ctx, &mut kept, at, n, out);
                        }
                    }
                    next = vehicle::going(kept, step);
                }
                break;
            }
            left -= step;
        }
        (gave, spent)
    }

    /// `Action::Drive { ticks }`: every body awake (or owed ticks) stepped `ticks` ticks of the
    /// world's clock and what it was owed, in order of id, within `DRIVE_BUDGET`; what rides each
    /// goes with it. The actor's body is in the way of those it does not ride.
    pub(super) fn drive(&mut self, actor: &mut Actor<'_>, ticks: u32) -> Outcome {
        if ticks == 0 || ticks > MOST_DRIVE_TICKS {
            return Outcome::Denied(format!("a drive is 1 to {MOST_DRIVE_TICKS} ticks"));
        }
        let mut ids: Vec<u32> = self.vehicles.iter().filter(|(_, v)| v.awake || v.owed > 0).map(|(&id, _)| id).collect();
        for id in self.runtime.with_parts() {
            if !ids.contains(&id) && self.in_the_wind(id) {
                ids.push(id);
            }
        }
        ids.sort_unstable();
        // Every player's control worked again with what they hold at it (R1): the actor's, then
        // the others', in order.
        self.poll_controls(actor);
        let others: Vec<String> = self.held_inputs.keys().filter(|p| *p != actor.id && self.players.contains_key(*p)).cloned().collect();
        for p in others {
            let Some(mut body) = self.players.get(&p).cloned() else { continue };
            self.poll_controls(&mut Actor { id: &p, body: &mut body });
        }
        let mut spent = 0usize;
        let mut summary = self.summary("");
        summary.said = None;
        for id in ids {
            if !self.is_vehicle(id) {
                self.vehicles.remove(&id);
                continue;
            }
            let owed = self.vehicles.get(&id).map_or(0, |v| v.owed);
            let n = (ticks + owed).min(MOST_DRIVE_TICKS * 2);
            // Stepped with whoever works it (R1): their seat, their muscle, their walk; the actor's
            // if no one else does.
            let worker = self.worker_of(id).filter(|p| p != actor.id && self.players.contains_key(p));
            let left = if spent >= DRIVE_BUDGET {
                n
            } else if let Some(p) = worker {
                // The actor may stand on it: where the world has their body is where they are, and
                // where it was carried to is given back to them.
                self.players.insert(actor.id.to_string(), actor.body.clone());
                let mut body = self.players.get(&p).cloned().expect("a player in the world");
                let was = (body.feet, body.yaw);
                let left = self.step_vehicle(id, n, Some(&mut Actor { id: &p, body: &mut body }), &mut spent, DRIVE_BUDGET, &mut summary);
                if (body.feet, body.yaw) != was {
                    self.moved_bodies.insert(p.clone());
                }
                self.players.insert(p, body);
                self.bring_in(actor.id, actor.body);
                left
            } else {
                self.step_vehicle(id, n, Some(actor), &mut spent, DRIVE_BUDGET, &mut summary)
            };
            if let Some(v) = self.vehicles.get_mut(&id) {
                v.owed = left.min(MOST_DRIVE_TICKS);
            }
        }
        if summary.moved.is_empty() && summary.driven.is_empty() {
            return Outcome::Unchanged(String::new());
        }
        Outcome::Done(summary)
    }

    /// Works again the control of a body of parts the actor works, with what they last held at it
    /// (played by hand, 2026-12-04: a quadcopter's controller ran only when a key changed, so it
    /// could neither hold a hover nor stop a turn). Its drives are asked as `work` asks them; what
    /// it says, and jolts, are `work`'s alone. Its element's state changes as its control runs, so
    /// a log replays it: the inputs are the log's last `work` line's, the clock the log's.
    fn poll_controls(&mut self, actor: &mut Actor<'_>) {
        let Some((id, control)) = self.work_of(actor.id) else { return };
        let Some(inputs) = self.held_inputs.get(actor.id).filter(|i| i.control == control).cloned() else { return };
        if !self.is_vehicle(id) {
            return;
        }
        let mut ps = self.player_state_of(actor.body);
        if let Some(v) = self.vehicle(id) {
            ps.velocity = v.v;
            ps.spin = v.w;
        }
        self.show_relations();
        if let Ok(applied) = self.runtime.control(id, &inputs, self.time(), &ps, &mut self.scene) {
            self.ask_parts(id, &applied.drives);
        }
    }

    /// Steps the body `id` up to `n` ticks (fewer if it falls asleep, or the budget is spent): the
    /// ticks it did not step for want of budget. What it did goes into `summary`.
    fn step_vehicle(&mut self, id: u32, n: u32, mut actor: Option<&mut Actor<'_>>, spent: &mut usize, budget: usize, summary: &mut Summary) -> u32 {
        let _span = tracing::info_span!("step_vehicle").entered();
        // Carved, it takes the terrain's carves into it along before it goes.
        if self.find(id).is_some_and(|pl| pl.is_promoted()) {
            self.take_carves(id);
        }
        let Some(empty) = self.build_of(id) else { return 0 };
        let Some(parts) = self.runtime.parts_of(id).cloned() else { return 0 };
        let Some(from) = self.find(id).map(|p| p.transform()) else { return 0 };
        let who = actor.as_ref().map(|a| (a.id.to_string(), a.body.feet, a.body.size));
        let rides_seat = who.as_ref().is_some_and(|(w, ..)| self.seat_of(w).is_some_and(|(e, _)| e == id));
        let stands = actor.as_ref().is_some_and(|a| a.body.seat.is_none() && self.standing_on(a.body.feet, a.body.size) == Some(Mover::Element(id)));
        // Working it at a handle on foot (a handcart pushed), they walk with it: its parts they work
        // by hand go no faster than they walk.
        let walks = !rides_seat
            && !stands
            && actor.as_ref().is_some_and(|a| a.body.seat.is_none() && self.work_of(a.id).is_some_and(|(e, c)| e == id && self.control_place(id, c).is_some_and(|p| p.offer.seat.is_none())));
        let pace = if walks { actor.as_ref().map_or(f32::INFINITY, |a| a.body.walk_speed()) } else { f32::INFINITY };
        // Who is aboard weighs where they are: in their seat, or standing on it (phase N, R1).
        let others_aboard = if who.is_some() { self.others_aboard(Mover::Element(id), who.as_ref().map(|(w, ..)| w.as_str())) } else { Vec::new() };
        let others_standing: Vec<String> = others_aboard.iter().filter(|p| self.seat_of(p).is_none()).cloned().collect();
        let mut load = self.load_at(id, who.as_ref().map(|(w, _, s)| (w.as_str(), *s)));
        if stands && let Some((w, feet, size)) = &who {
            let middle = [feet[0] as f32, feet[1] as f32 + 0.55 * size, feet[2] as f32];
            load.push((self.player_mass_kg(w, *size), from.world_to_local_point(middle)));
        }
        for p in &others_standing {
            if let Some(pb) = self.players.get(p) {
                let middle = [pb.feet[0] as f32, pb.feet[1] as f32 + 0.55 * pb.size, pb.feet[2] as f32];
                load.push((self.player_mass_kg(p, pb.size), from.world_to_local_point(middle)));
            }
        }
        let sitters = self.sitters_points(id, who.as_ref().map(|(w, _, s)| (w.as_str(), *s)), from.scale);
        let b = Arc::new(empty.loaded(&load).carrying(&sitters));
        let Some(mut state) = self.state_of(id, &b) else { return 0 };
        // What it left behind is in its way while it still rests on it, and no longer its cargo.
        let still_on: Vec<u32> = self.vehicles.get(&id).map_or_else(Vec::new, |v| v.dropped.iter().copied().collect());
        let kept: std::collections::BTreeSet<u32> = still_on.into_iter().filter(|&r| self.graph.supports_of(r).contains(&Node::Element(id))).collect();
        if let Some(v) = self.vehicles.get_mut(&id) {
            v.dropped = kept.clone();
        }
        let riders: Vec<(u32, Node)> = self.riders_of(Node::Element(id)).into_iter().filter(|(r, on)| !kept.contains(r) && on.clone().element().is_none_or(|e| !kept.contains(&e))).collect();
        let mut ex = Except::one(id);
        ex.elements.extend(riders.iter().map(|(r, _)| *r));
        let inputs = self.inputs_of(id, &parts);
        let muscle = self.muscle_of(id, who.as_ref().map(|(w, _, s)| (w.as_str(), *s)));
        // What is fitted in it to drive it is a motor of its parts, as strong as it burns.
        let (parts, engines) = self.with_engines(id, parts, &inputs, n);
        let power = vehicle::power_to(&parts, &inputs, muscle, b.scale);
        // Every player's body is in its way as anything solid is (R1: a body is pushed by nothing),
        // but for who rides it: seated in it, standing on it, or walking with it at its handle.
        let bodies = if who.is_some() {
            let mut aboard = others_aboard;
            if rides_seat || stands || walks {
                aboard.extend(who.as_ref().map(|(w, ..)| w.clone()));
            }
            if let Some(a) = actor.as_ref() {
                self.players.insert(a.id.to_string(), a.body.clone());
            }
            self.others_in_way(&aboard.iter().map(String::as_str).collect::<Vec<_>>())
        } else {
            Vec::new()
        };
        // The other bodies of parts it may reach in `n` ticks, by their points.
        let solid = self.find(id).cloned().and_then(|pl| Some(OwnSolid { mesh: self.catalog.mesh_sdf_of(&pl).ok().flatten()?, edits: pl.local_edits }));
        let mut others = Vec::new();
        if let Some(OwnSolid { mesh, .. }) = &solid {
            // As far about it as it may come in `n` ticks.
            let t = n as f32 / TICK_HZ;
            let g = self.rules.strengths_at(state.com).gravity.abs();
            let near = (0.1 * b.span + (len(state.v) + len(state.w) * b.span + 4.0 * g * t) * t) / b.scale.most(1e-6);
            let (lo, hi) = (mesh.lo().map(|c| c - near), mesh.hi().map(|c| c + near));
            let here = Self::transform_of(&b, &state);
            // And what is afloat, which it may push on (`may_strike`).
            let afloat: Vec<u32> = self.floating.iter().filter(|(e, c)| !c.aground && !self.is_vehicle(**e)).map(|(&e, _)| e).collect();
            let with_parts: Vec<u32> = self.runtime.with_parts().into_iter().filter(|&e| self.is_vehicle(e)).collect();
            for other in with_parts.into_iter().chain(afloat) {
                if other == id || ex.elements.contains(&other) || self.is_held(other) {
                    continue;
                }
                let Some(tf) = self.find(other).map(|pl| pl.transform()) else { continue };
                let span = self.span_of(Mover::Element(other));
                if len(sub(tf.pos, state.com)) > 2.0 * (b.span + span) + near * b.scale {
                    continue;
                }
                let skin = self.is_vehicle(other).then(|| self.build_of(other)).flatten().map(|o| o.skin.clone()).filter(|s| !s.is_empty());
                let (local, radii) = match skin {
                    Some(skin) => (skin.to_vec(), vec![0.0; skin.len()]),
                    None => match self.body_points(other) {
                        Some((points, radii)) => (points.into_iter().map(|p| (p, None)).collect(), radii),
                        None => continue,
                    },
                };
                others.extend(local.iter().zip(&radii).map(|(&(p, f), &r)| Other { at: tf.local_to_world_point(p), r, of: other, span, faces: f.map(|f| tf.local_to_world_dir(f)) }).filter(|o| {
                    let q = here.world_to_local_point(o.at);
                    (0..3).all(|a| q[a] + o.r >= lo[a] && q[a] - o.r <= hi[a])
                }));
            }
        }
        let ctx = Ctx {
            solid,
            others,
            build: &b,
            parts: &parts,
            inputs: inputs.clone(),
            power,
            mass: b.mass,
            inertia: b.inertia,
            strengths: vehicle::in_proportion(self.rules.strengths_at(state.com), b.scale),
            ex,
            bodies,
            pace,
        };
        let mut struck = self.may_strike(id, who.as_ref().map(|(w, ..)| w.as_str()), &ctx, &state, n);
        let g = ctx.strengths.gravity;
        let e0 = vehicle::energy(&state, ctx.mass, ctx.inertia, g);
        let asks = inputs.iter().any(|i| i.throttle != 0.0) || self.in_the_wind(id);
        let h = 1.0 / (TICK_HZ * vehicle::STEPS_PER_TICK as f32);
        let (mut gave_parts, mut gave_medium) = (0.0f32, 0.0f32);
        let mut q: Option<Query> = None;
        let mut done = 0u32;
        let mut asleep = false;
        // What rides it goes with it each tick (so what is stopped is left no further into it than a
        // tick's way); once something is left, the rest of its ticks wait for the next drive, which
        // meets what was left.
        let carrying = !riders.is_empty() || stands || walks || !others_standing.is_empty();
        let mut tick_from = from;
        let (mut carried, mut left_behind) = (Vec::new(), Vec::new());
        while done < n {
            if *spent >= budget {
                break;
            }
            let began = (state.com, state.rot);
            for _ in 0..vehicle::STEPS_PER_TICK {
                let ((p, m), used) = self.advance(&ctx, &mut state, &mut q, h, &mut struck);
                gave_parts += p;
                gave_medium += m;
                *spent += used;
            }
            done += 1;
            // In something further than anything goes by itself (put there, or grown round), and stuck:
            // no push takes it past the middle of what it is in. It comes out the nearest way, as what
            // is set down there would (`place_among`), and goes on from there. If there is none, it is
            // asked again as long as its parts are worked; else it sleeps where it is.
            let lodged = q.as_ref().is_some_and(|q| q.d.iter().any(|&d| d < -LODGED * b.span));
            let stuck = lodged && (len(sub(state.com, began.0)) + 0.5 * b.span * turn_between(began.1, state.rot)) * TICK_HZ < STILL_SPEED * b.scale;
            let v = self.vehicles.entry(id).or_default();
            v.stuck = if stuck { v.stuck + 1 } else { 0 };
            if v.stuck >= STILL_TICKS {
                v.stuck = 0;
                let gone: Vec<u32> = riders.iter().map(|(r, _)| *r).chain(kept.iter().copied()).collect();
                let here = Self::transform_of(&b, &state);
                if let Ok(free) = self.place_among(id, here, &gone)
                    && free.pos != here.pos
                {
                    state = State { com: add(state.com, sub(free.pos, here.pos)), v: [0.0; 3], w: [0.0; 3], ..state };
                    q = None;
                    if let Some(v) = self.vehicles.get_mut(&id) {
                        (v.still, v.rest) = (0, None);
                    }
                }
            }
            if carrying {
                let now = Self::transform_of(&b, &state);
                if now.pos != tick_from.pos || now.rot != tick_from.rot {
                    let (pf, pt) = (Pose::of_transform(tick_from), Pose::of_transform(now));
                    self.set_pose(Mover::Element(id), pt);
                    let riding: Vec<(u32, Node)> = riders.iter().filter(|(r, _)| !left_behind.contains(&Node::Element(*r))).cloned().collect();
                    let rider = if stands || walks { actor.as_mut().map(|a| (a.id, &mut *a.body)) } else { None };
                    let (c, mut l) = self.carry_along(Mover::Element(id), pf, pt, &riding, rider, stands || walks);
                    let standing_now: Vec<String> = others_standing.iter().filter(|p| !left_behind.contains(&Node::Player((*p).clone()))).cloned().collect();
                    let (oc, ol) = self.carry_others(&standing_now, pf, pt);
                    for node in c.into_iter().chain(oc) {
                        if !carried.contains(&node) {
                            carried.push(node);
                        }
                    }
                    l.extend(ol);
                    let stop = !l.is_empty();
                    if let Some(v) = self.vehicles.get_mut(&id) {
                        v.dropped.extend(l.iter().filter_map(|n| n.clone().element()));
                    }
                    left_behind.extend(l);
                    tick_from = now;
                    if stop {
                        break;
                    }
                }
            }
            // Slow as it goes, or as far as it went this tick: a body ringing on its springs, a step
            // one way and the next back (a tiny car on three wheels of four on the lawn's bumps,
            // its fourth touching every other step: played by hand, 2026-12-12), goes nowhere.
            let went = (len(sub(state.com, began.0)) + 0.5 * b.span * turn_between(began.1, state.rot)) * TICK_HZ;
            let slow = (len(state.v) + 0.5 * b.span * len(state.w)).least(went) < STILL_SPEED * b.scale;
            let v = self.vehicles.entry(id).or_default();
            let (rest_com, rest_rot) = *v.rest.get_or_insert((state.com, state.rot));
            let moved = len(sub(state.com, rest_com)) + 0.5 * b.span * turn_between(rest_rot, state.rot);
            if slow && !asks && moved < STILL_SHARE * b.span && v.drifting.is_empty() {
                v.still += 1;
            } else {
                v.still = 0;
                v.rest = Some((state.com, state.rot));
            }
            // Held by its blades alone, it is on its way.
            let hangs = q.as_ref().is_some_and(|q| b.blade_points().any(|i| q.d[i] < NEAR * b.span) && !Self::borne(&ctx, q));
            if v.still >= STILL_TICKS && !hangs {
                v.awake = false;
                v.still = 0;
                v.rest = None;
                state.v = [0.0; 3];
                state.w = [0.0; 3];
                asleep = true;
                break;
            }
        }
        let e1 = vehicle::energy(&state, ctx.mass, ctx.inertia, g);
        if let Some(v) = self.vehicles.get_mut(&id) {
            v.v = state.v;
            v.w = state.w;
            if !asleep {
                v.awake = true;
            }
        }
        for burning in engines {
            self.burn(burning.engine, burning.over(done));
        }
        let pushed = self.push_struck(id, struck, asks, b.scale, done, summary);
        let to = Self::transform_of(&b, &state);
        // Asleep, it is owed nothing.
        let undone = if asleep { 0 } else { n - done };
        if done > 0 {
            let within = Medium::of(q.as_ref().map_or(Answer::new(1.0, Material::Soil), |q| q.middle)).name().to_string();
            summary.driven.push(Driven { id, ticks: done, gained: e1 - e0, parts: gave_parts, medium: gave_medium, mass: ctx.mass, within });
        }
        if to.pos != from.pos || to.rot != from.rot {
            if !carrying {
                let (pf, pt) = (Pose::of_transform(from), Pose::of_transform(to));
                self.set_pose(Mover::Element(id), pt);
                let (c, _) = self.carry_along(Mover::Element(id), pf, pt, &[], None, false);
                carried = c;
            }
            let left = left_behind;
            let met = q.as_ref().and_then(|q| (0..q.d.len()).filter(|&i| q.d[i] < 0.0).min_by(|&i, &j| q.d[i].total_cmp(&q.d[j])).map(|i| q.nodes[i].clone()));
            summary.moved.push(super::Moved { what: Node::Element(id), from: from.pos, to: to.pos, met, carried, left, pushed });
        }
        undone
    }

    /// What the body `id`, stepped as `ctx` says from `state` for `n` ticks, may run into and push on: the
    /// other bodies of parts and what is afloat near it, but what stands on it or it stands on, and what
    /// `who` works it (or, with no one, whoever owns it) may not move.
    fn may_strike(&mut self, id: u32, who: Option<&str>, ctx: &Ctx<'_>, state: &State, n: u32) -> BTreeMap<u32, Struck> {
        let mut out = BTreeMap::new();
        let who = who.filter(|w| self.worker_of(id).as_deref() == Some(w)).map(str::to_string).or_else(|| self.worker_of(id)).or_else(|| self.owner_of(id).map(|o| o.to_string()));
        let near = (len(state.v) + len(state.w) * ctx.build.span) * n as f32 / TICK_HZ + 0.1 * ctx.build.span;
        let mut ids = self.runtime.with_parts();
        ids.extend(self.floating.iter().filter(|(_, c)| !c.aground).map(|(&e, _)| e));
        ids.sort_unstable();
        ids.dedup();
        for e in ids {
            if e == id || ctx.ex.elements.contains(&e) || self.is_held(e) || self.graph.supports_of(id).contains(&Node::Element(e)) || self.graph.supports_of(e).contains(&Node::Element(id)) {
                continue;
            }
            let (Some(tf), Some(phys)) = (self.find(e).map(|p| p.transform()), self.physics_of(e)) else { continue };
            let (lo, hi) = self.world_box(e).unwrap_or((tf.pos, tf.pos));
            let about = 0.5 * len(sub(hi, lo)) + near + ctx.build.span;
            if len(sub(scale(add(lo, hi), 0.5), state.com)) > about || !self.may_push(who.as_deref(), e) {
                continue;
            }
            let struck = if self.is_vehicle(e) {
                let Some(b) = self.build_of(e) else { continue };
                let b = b.loaded(&self.load_at(e, None));
                let Some(state) = self.state_of(e, &b) else { continue };
                Struck { state, was: state, mass: b.mass, inertia: b.inertia, drifts: false }
            } else {
                let ext = [0, 1, 2].map(|a| (phys.local_hi[a] - phys.local_lo[a]) * tf.scale);
                let m = phys.world_mass_kg.most(1e-6);
                let round = m / 12.0 * (ext[0] * ext[0] + ext[1] * ext[1] + ext[2] * ext[2]);
                let d = self.vehicles.get(&id).and_then(|v| v.drifting.get(&e)).copied().unwrap_or_default();
                let state = State { com: tf.local_to_world_point(phys.local_center), rot: tf.rot, v: [d.v[0], 0.0, d.v[1]], w: [0.0, d.turn, 0.0] };
                Struck { state, was: state, mass: m, inertia: [round; 3], drifts: true }
            };
            out.insert(e, struck);
        }
        out
    }

    /// Whether `who` may push the element `id` on by running into it: whoever may carry it off may.
    fn may_push(&mut self, who: Option<&str>, id: u32) -> bool {
        let Some(who) = who else { return !self.is_locked(id) };
        let Some(at) = self.find(id).map(|p| p.pos) else { return false };
        self.check_rule(who, &crate::rules::Action::CutOrCarry { at, owner: self.owner_of(id), given: &self.given_of(id), locked: self.is_locked(id) }).is_ok() && self.staked_off_thing(who, id).is_none()
    }

    /// Gives what the body `id` ran into over `ticks` ticks (`struck`) what it was given: a body of parts
    /// wakes and goes on by itself; what is afloat goes as far as its speed takes it, and slows. What
    /// was pushed.
    fn push_struck(&mut self, id: u32, struck: BTreeMap<u32, Struck>, asks: bool, size: f32, ticks: u32, summary: &mut Summary) -> Vec<Node> {
        let mut pushed = Vec::new();
        let dt = ticks as f32 / TICK_HZ;
        for (e, s) in struck {
            let more = len(sub(s.state.v, s.was.v));
            if s.drifts {
                let mut d = Drift { v: [s.state.v[0], s.state.v[2]], turn: s.state.w[1] };
                if more > 0.0 {
                    pushed.push(Node::Element(e));
                }
                let slow = (1.0 - DRIFT_SLOWS * dt).most(0.0);
                let going = (d.v[0] * d.v[0] + d.v[1] * d.v[1]).sqrt();
                let gone = going + d.turn.abs() * self.span_of(Mover::Element(e)) < DRIFT_STOPS * size;
                if !gone && let Some(at) = self.pose_of(Mover::Element(e)) {
                    // Turned about its middle.
                    let turn = crate::compose::yaw_quat(d.turn * dt);
                    let arm = sub(at.pos, s.state.com);
                    let shift = sub(quat_rotate(turn, arm), arm);
                    let to = Pose { pos: [at.pos[0] + d.v[0] * dt + shift[0], at.pos[1], at.pos[2] + d.v[1] * dt + shift[2]], rot: crate::compose::quat_normalize(crate::compose::quat_mul(turn, at.rot)), ..at };
                    match self.move_solid(Mover::Element(e), to, None, true) {
                        Ok(m) => {
                            if m.met.is_some() {
                                d = Drift::default();
                            }
                            summary.moved.push(m);
                            self.refloat(e);
                        }
                        Err(_) => d = Drift::default(),
                    }
                }
                let Some(v) = self.vehicles.get_mut(&id) else { continue };
                if gone || d == Drift::default() {
                    v.drifting.remove(&e);
                } else {
                    v.drifting.insert(e, Drift { v: d.v.map(|c| c * slow), turn: d.turn * slow });
                }
            } else if more > if asks || self.vehicles.get(&e).is_some_and(|v| v.awake) { 0.0 } else { WAKES * size } {
                let v = self.vehicles.entry(e).or_default();
                v.v = s.state.v;
                v.w = s.state.w;
                if !v.awake {
                    self.wake(e);
                }
                pushed.push(Node::Element(e));
            }
        }
        pushed
    }

    /// Lets the body `id` settle where it was put (placed, set down): stepped until it sleeps, at
    /// most `SETTLE_TICKS`, with no one in its way.
    pub(super) fn settle_vehicle(&mut self, id: u32) {
        if !self.is_vehicle(id) {
            return;
        }
        let v = self.vehicles.entry(id).or_default();
        v.v = [0.0; 3];
        v.w = [0.0; 3];
        v.awake = true;
        v.still = 0;
        let mut summary = Summary::default();
        let (mut left, mut spent) = (SETTLE_TICKS, 0usize);
        // Awake still once the budget is spent: the clock's next drives step it on.
        while left > 0 && spent < SETTLE_AT_ONCE && self.vehicles.get(&id).is_some_and(|v| v.awake) {
            let n = left.min(MOST_DRIVE_TICKS);
            let undone = self.step_vehicle(id, n, None, &mut spent, SETTLE_AT_ONCE, &mut summary);
            left = left.saturating_sub(n - undone);
            if undone == n {
                break;
            }
        }
    }
}

/// How far (radians) a body turned from `from` to `to`.
fn turn_between(from: [f32; 4], to: [f32; 4]) -> f32 {
    let q = crate::compose::quat_mul(quat_conj(from), to);
    2.0 * crate::math::atan2((q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt(), q[3].abs())
}
