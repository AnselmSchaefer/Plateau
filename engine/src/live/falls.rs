//! Support and falling in the live world (`WORLD_PLAN.md`, phase G): after every action that
//! changed the world, what no longer holds together comes apart, and what nothing holds up falls.
//!
//! An action notes what it may have shaken (`Pending`): elements it carved or cut (`reshaped`),
//! elements the world changed under (`mend`: their rests found again where they are), and pieces
//! that may not stand as they are (`unsteady`, `pushed` the way a cut pushed them). Then
//! `settle_support`, in rounds:
//!
//! 1. **Mend**: each loose element noted rests on what it now touches (terrain dug from under a log,
//!    a bridge gone from under it).
//! 2. **Come apart**: an element carved or cut is made into cells in its own frame
//!    (`support::Grid`, from the SDF the world has of it: its meshes, its own carving, the terrain's
//!    carves since it was promoted). A part not joined to what holds it up (its roots in the ground,
//!    what it rests on or hangs from) comes away along a plane between them — or, where no single
//!    plane parts them (interlocking, a ring cut round), by complementary box-carve masks in
//!    `local_edits` (`support::mask_boxes`): the original is retired, the two pieces `derived_from`
//!    it, as a cut makes them. Where it still holds together,
//!    each height a carve reached is asked whether its cross-section holds what is above it (the
//!    mass not overhanging it by more than `support::SECTION_GRIP` of its width): a notch half
//!    through holds, a deeper one breaks there.
//! 3. **Fall**: every loose element that nothing bears, and every piece unsteady or pushed, lowest
//!    first. A touch bears it only from below, on a face not too steep to lie on (`relations::LEVEL`),
//!    and only if what it touches stands without it (`World::borne_without`: two pieces holding each
//!    other up do not, nor does someone standing on it). It drops straight down to the first thing
//!    beneath it; if its weight (less what water bears of it: `afloat`) is not over what it then
//!    stands on, it tips over the edge it overhangs, turning about it until it meets something; and so
//!    on, a few times. It meets the terrain and every other element (`obstacle_distances`), so a felled
//!    tree lands on a bridge, not through it; but what would stop it and does not stand without it is
//!    taken along (`World::falls_with`). What rested on it, or hung from it, is mended and asked again
//!    in the next round; what is mounted on it goes with it, and stays so.
//!
//! Wedged is only what is held from two sides: what lies against one steep face goes off it, and falls. Two
//! pieces that stop each other as they tip (the halves of a sawn bench) both give way, as far as they need.
//!
//! What only was placed is not asked until something near it changes: an element cannot say yet how it
//! is fastened. Picked up, a thing is gone from what leaned on it at once; put back, it is asked only if
//! something changed there meanwhile (`Held::shaken`).
//!
//! Each pass has at most `World::fall_limit` falls and `MAX_ROUNDS` rounds. Protected changes
//! check bounded continuations before committing. Other work can continue on a later action. Every split and fall is undone with the action that set it off. Only IEEE
//! arithmetic and `math`: the same falls on every machine, so the action log replays.
//!
//! What is seen of a fall is shown only (`FallingElement`, by `tick_falling`): the element is where
//! it comes to rest at once, as the save and every later action see it.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use crate::math::Exact;

use super::partition::PartitionCut;
use super::relations::{LEVEL, Nothing, solid_points};
use super::{FallingElement, Footing, Invalidation, LayerChange, World, WorldAction};
use crate::compose::{Composed, ComposedLog, PlacedElement, PlacementTransform, SdfElementEntry, quat_conj, quat_mul, quat_normalize, quat_rotate};
use crate::cut::{ClipPlane, local_edit_to_world, world_edit_to_local};
use crate::edit::{Edit, EditLog, Op};
use crate::graph::{Data, Graph, Kind, Node, Relation};
use crate::limb::{Found, Limb};
use crate::support::{self, CELLS, Grid, SECTION_GRIP};
use crate::water::WaterLog;
use crate::{LARGEST, Region, SMALLEST, math};

/// Falls one action may set off, unless the world says otherwise (`World::fall_limit`).
pub const FALL_LIMIT: usize = 24;
/// Rounds of falls one action may set off (what rested on what fell, and so on).
pub const MAX_ROUNDS: usize = 8;
/// How often one element may fall, or run out of budget falling, by one change, settled further as often as it takes
/// (`Action::Settle`): then it stays as it lies. A fall that brought it lower is not counted. Two pieces lying on each other may tip each other
/// over without end, and one whose question costs more than `SETTLE_BUDGET` would ask it again for
/// ever (both found by chance, R3: a session settling one change never came to the next).
pub const MOST_FALLS_OF_ONE: u32 = 16;
/// Pieces one action may break elements into.
const MAX_SPLITS: usize = 8;
/// What a body stands on: its points within this share of its size of what is beneath.
pub(super) const STAND_TOLERANCE: f32 = 0.015;
/// What is fitted into an opening touches what is within this of it, in its own metres (`fit::wall_fit`
/// gives as much, and a hair).
const FITTED_WITHIN: f32 = 0.025;
/// A fall stops this share of the body's size short of what it meets.
pub(super) const STOP: f32 = 0.01;
/// The most a body tips at once before it is asked again how it stands.
const MAX_TIP: f32 = std::f32::consts::FRAC_PI_2;
const MIN_TIP_STEP: f32 = 0.004;
const MAX_TIP_STEP: f32 = 0.26;
/// How far on a point near something is asked as a body turns, in `STOP`s, and at how many places on
/// the way.
const LOOK: f32 = 4.0;
const LOOKS: usize = 3;
/// And at most how many on a longer way along the ground.
const MOST_LOOKS: usize = 12;
const MOST_ON_THE_WAY: usize = SETTLE_BUDGET / 4;
/// The most points asked how far a thing turns until it lies, before it makes room for that.
const GIVES_BY: usize = 96;
/// The most points asked which way what they touch faces.
const MOST_FACES: usize = 48;
/// How many of the points that stopped a slide going down are asked first a step on.
const MOST_FIRST: usize = 8;
/// The most a body slides off an edge it hangs over, a tenth of its size each time, in one fall.
const MAX_SLIDES: usize = 6;
/// The farthest a body drops at once.
const MAX_DROP: f32 = 256.0;
const MAX_DROP_STEPS: usize = 256;
/// Heights a carve's reach is asked at, and the most asked of one element.
const HEIGHTS_PER_CARVE: usize = 5;
const MAX_HEIGHTS: usize = 12;
/// What settling may ask in one action: points asked of what is near (`obstacle_distances`). Past
/// it, no further fall is begun; what is left is carried over (`World::unsettled`) and settles with
/// the next action, or an `Action::Settle` the window sends each frame while some is left. Counted,
/// not timed, so it comes out the same on every machine and the log replays.
pub const SETTLE_BUDGET: usize = 20_000;
/// A protected operation can check two bodies through their full allowance.
const MAX_GUARDED_PASSES: usize = 2 * MOST_FALLS_OF_ONE as usize;
const INCOMPLETE: &str = "cannot verify all falls within the support budget";
/// Elements whose cells are kept between actions, at most.
const MAX_KEPT_CELLS: usize = 256;
/// The side of the blocks an element's cells are first asked in, in cells.
const LARGEST_BLOCK: usize = 8;
/// The forms an element's cells are kept in: with the terrain's carves its own, and not, as a fall
/// asks by turns (`World::with_carves_taken`, put back if it did not move).
const KEPT_FORMS: usize = 2;
/// A cross-section is sampled on a square of this many points a side.
const SECTION_SAMPLES: usize = 24;

/// What an action may have shaken, for `settle_support`.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Pending {
    /// Carved or cut: does it still hold together?
    pub reshaped: BTreeSet<u32>,
    /// The world changed under or round it: what does it rest on now?
    pub mend: BTreeSet<u32>,
    /// Does it stand as it is?
    pub unsteady: BTreeSet<u32>,
    /// Rooted by its shape: do its roots still hold in the terrain?
    pub roots: BTreeSet<u32>,
    /// Pushed over the way (x, z) it was cut, about the edge it broke at if that is known.
    pub pushed: BTreeMap<u32, ([f32; 2], Option<[f32; 3]>)>,
    /// How often each has fallen (or run out of budget) since the change that set it off, while that
    /// settles further.
    #[serde(default)]
    pub fallen: BTreeMap<u32, u32>,
    /// What has once given way backwards to what jammed it, since then, and to what: jammed there again, it
    /// takes that along.
    #[serde(default)]
    pub gave_way: BTreeSet<(u32, u32)>,
}

impl Pending {
    /// Whether anything was noted.
    pub fn any(&self) -> bool {
        !(self.reshaped.is_empty() && self.mend.is_empty() && self.unsteady.is_empty() && self.roots.is_empty() && self.pushed.is_empty())
    }
}

/// What `settle_support` did.
#[derive(Clone, Debug, Default)]
pub(super) struct Settled {
    pub added: Vec<u32>,
    pub removed: Vec<u32>,
    pub fell: Vec<u32>,
}

/// Only for changes whose consequences have to be approved as a whole.
#[derive(Clone, Copy)]
pub(super) struct Guard<'a> {
    pub who: &'a str,
    pub size: f32,
    pub excavation: bool,
    pub boundaries: bool,
}

/// How a disconnected part comes away from the rest of an element: along a single plane where one
/// parts them, or else by complementary element-local carve masks (`support::mask_boxes`).
enum Parting {
    Plane(ClipPlane),
    /// What comes away is the cells of part `part` of `labels` (over `grid`): an anchor there goes
    /// with it (phase O).
    Mask { for_rest: Vec<Edit>, for_part: Vec<Edit>, grid: crate::support::Grid, labels: Vec<u32>, part: u32 },
}

/// What falls as one: the thing itself, what is borne by it alone, and who stands on any of it.
#[derive(Clone, Debug, Default)]
struct Falling {
    elements: Vec<u32>,
    aboard: Vec<String>,
}

/// How a fall came out.
#[derive(Clone, Copy, Debug)]
struct Fell {
    moved: bool,
    /// Whether it is decided: it stands, or lies as it may. Else it goes on later, from where it is.
    rests: bool,
}

impl Fell {
    const NOT: Self = Self { moved: false, rests: true };
}

/// A fall, as it is shown.
#[derive(Clone, Copy, Debug)]
struct Shown {
    id: u32,
    /// What it goes with, if it does not fall by itself.
    with: Option<u32>,
    from: PlacementTransform,
    to: PlacementTransform,
    pivot: Option<[f32; 3]>,
}

/// An element's solid alone, as the world's SDF has it: its meshes (clipped), its own carving, and
/// the terrain's carves since it was promoted.
struct Solid {
    log: Arc<ComposedLog>,
    size: f32,
}

impl Solid {
    fn distances(&self, pts: &[[f32; 3]]) -> Vec<f32> {
        let mut out = Vec::new();
        match Composed::new(Nothing, self.log.clone()).sample(pts, self.size, &mut out) {
            Ok(()) => out.iter().map(|a| a.distance).collect(),
            Err(_) => vec![f32::INFINITY; pts.len()],
        }
    }
}

/// An element made into cells, in its own frame.
pub(super) struct Cells {
    grid: Grid,
    /// The solid cells, in order, their centres in the element's frame, and how deep inside the
    /// surface each centre is (in the world, nought if just outside it; of cells with none but solid
    /// ones about them, no more than at least how deep).
    solid: Vec<usize>,
    centres: Vec<[f32; 3]>,
    inside: Vec<f32>,
}

/// The most points of each thing fastened to a falling body.
const TIED_POINTS: usize = 256;
/// The most points a falling body is asked about by.
const BODY_POINTS: usize = 1536;

impl Cells {
    pub(super) fn world(&self, tf: PlacementTransform) -> Vec<[f32; 3]> {
        self.centres.iter().map(|&c| tf.local_to_world_point(c)).collect()
    }

    /// The body as balls: the centres of the solid cells on its surface (a face open), each as deep
    /// as it is inside, at most `BODY_POINTS` of them, taken evenly.
    fn body(&self) -> (Vec<[f32; 3]>, Vec<f32>) {
        let g = &self.grid;
        let open = |i: usize| {
            let c = g.coords(i);
            (0..3).any(|a| {
                [-1isize, 1].iter().any(|&s| {
                    let n = c[a] as isize + s;
                    if n < 0 || n as usize >= g.dims[a] {
                        return true;
                    }
                    let mut nc = c;
                    nc[a] = n as usize;
                    !g.solid[g.index(nc)]
                })
            })
        };
        let surface: Vec<usize> = (0..self.solid.len()).filter(|&k| open(self.solid[k])).collect();
        let step = surface.len().div_ceil(BODY_POINTS).max(1);
        let kept: Vec<usize> = surface.into_iter().step_by(step).collect();
        (kept.iter().map(|&k| self.centres[k]).collect(), kept.iter().map(|&k| self.inside[k]).collect())
    }
}

pub(super) fn bounds(pts: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
    for p in pts {
        for a in 0..3 {
            lo[a] = lo[a].least(p[a]);
            hi[a] = hi[a].most(p[a]);
        }
    }
    (lo, hi)
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn len(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// Turning about (u.z, 0, -u.x) carries up towards u.
fn tipped(tf: PlacementTransform, pivot: [f32; 3], u: [f32; 2], angle: f32) -> PlacementTransform {
    let (s, c) = (math::sin(0.5 * angle), math::cos(0.5 * angle));
    let q = [u[1] * s, 0.0, -u[0] * s, c];
    let r = quat_rotate(q, sub(tf.pos, pivot));
    PlacementTransform::with_rot([pivot[0] + r[0], pivot[1] + r[1], pivot[2] + r[2]], quat_normalize(quat_mul(q, tf.rot)), tf.scale)
}

/// The way (x, z) that leads away from all the faces that look out along `faces`, if they are all on one side:
/// the middle of the ways they look, seen from above. Of those too steep to lie on. `None`: some look at others,
/// or all look up or down.
fn away_from(faces: &[[f32; 3]]) -> Option<[f32; 2]> {
    // How far round the ways they look may reach: any further, and going on from the one is going into the other.
    const ROUND: f32 = 0.92 * std::f32::consts::PI;
    let mut ways: Vec<f32> = faces.iter().filter(|n| { let l = len(**n); l > 1e-9 && n[1] < LEVEL * l && (n[0] * n[0] + n[2] * n[2]).sqrt() > 0.1 * l }).map(|n| math::atan2(n[2], n[0])).collect();
    ways.sort_by(f32::total_cmp);
    let (first, last) = (*ways.first()?, *ways.last()?);
    // The widest gap between two that follow each other round is what none of them looks towards.
    let whole = 2.0 * std::f32::consts::PI;
    let (mut gap, mut from) = (first + whole - last, first);
    for w in ways.windows(2) {
        if w[1] - w[0] > gap {
            (gap, from) = (w[1] - w[0], w[1]);
        }
    }
    let round = whole - gap;
    (round <= ROUND).then(|| [math::cos(from + 0.5 * round), math::sin(from + 0.5 * round)])
}

/// For each short arc the distance from its chord is at most
/// radius * angle² / 8. Allow twice the span for an off-centre pivot.
fn trace_turn(path: &mut Vec<(PlacementTransform, f32)>, tf: PlacementTransform, pivot: [f32; 3], u: [f32; 2], angle: f32, span: f32) {
    let step = angle / 16.0;
    let pad = 0.25 * span * step * step;
    for i in 1..16 {
        path.push((tipped(tf, pivot, u, step * i as f32), pad));
    }
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

impl World {
    /// The carved element `id`'s body as balls on its surface, at `tf` (see `Cells::body`): what it
    /// touches with, where its meshes no longer say (they do not know its carving).
    pub(super) fn carved_body(&mut self, id: u32, tf: PlacementTransform) -> Option<(Vec<[f32; 3]>, Vec<f32>)> {
        let _span = tracing::info_span!("carved_body").entered();
        if !self.find(id)?.is_promoted() {
            return None;
        }
        let (local, radii) = self.cells_of(id)?.body();
        if local.is_empty() {
            return None;
        }
        Some((local.iter().map(|&p| tf.local_to_world_point(p)).collect(), radii))
    }

    /// The element `id`'s solid as points in its own frame, unscaled: the balls on its carved surface
    /// (`Cells::body`) if it is made into cells, else its solid meshes' points.
    pub(super) fn body_points(&mut self, id: u32) -> Option<(Vec<[f32; 3]>, Vec<f32>)> {
        if self.find(id)?.is_promoted()
            && let Some(c) = self.cells_of(id)
            && !c.solid.is_empty()
        {
            return Some(c.body());
        }
        let scene = self.runtime.local_scene_of(id)?.clone();
        let pts = solid_points(&scene, PlacementTransform::with_rot([0.0; 3], [0.0, 0.0, 0.0, 1.0], 1.0));
        let n = pts.len();
        (n > 0).then(|| (pts, vec![0.0; n]))
    }

    /// The element `id`'s solid as balls in its own frame, for what it meets: on its surface (its
    /// carving, too) if it is made into cells, else its meshes' points.
    pub(super) fn balls_of(&mut self, id: u32) -> Option<(Vec<[f32; 3]>, Vec<f32>)> {
        if let Some(c) = self.cells_of(id).filter(|c| !c.solid.is_empty()) {
            return Some(c.body());
        }
        let scene = self.runtime.local_scene_of(id)?.clone();
        let pts = solid_points(&scene, PlacementTransform::with_rot([0.0; 3], [0.0, 0.0, 0.0, 1.0], 1.0));
        let n = pts.len();
        Some((pts, vec![0.0; n]))
    }

    /// The centres of the element `id`'s solid cells, in its own frame.
    pub(super) fn solid_centres(&mut self, id: u32) -> Option<Vec<[f32; 3]>> {
        self.cells_of(id).map(|c| c.centres.clone()).filter(|c| !c.is_empty())
    }

    /// The elements held up by what reaches the ground: SDF landforms, rooted, afloat or carried
    /// ones, and every loose one resting on or attached to the terrain or one of these.
    ///
    /// Spread up once from what stands of itself, along what holds what up (`Graph::into_node`):
    /// each element and relation is read once, where asking every loose element again until none
    /// changed took a round for each level of a stack.
    pub fn grounded(&self) -> BTreeSet<u32> {
        let mut grounded = BTreeSet::new();
        let mut loose = BTreeSet::new();
        for pl in &self.placed {
            match self.footing(pl.id) {
                Some(Footing::Loose) => {
                    loose.insert(pl.id);
                }
                Some(_) => {
                    grounded.insert(pl.id);
                }
                None => {}
            }
        }
        // An area's object is held up by its area, as the terrain is.
        // A player's body stands of itself: what rests on it is held up while it is there (when it
        // moves, what rests on it is shaken: `World::shake_off`).
        let on_ground = self.graph.of_kinds(|k| self.graph.holds_up(k)).filter(|r| matches!(r.to, Node::Terrain | Node::Object(..) | Node::Player(_))).filter_map(|r| r.from.element());
        let mut next: Vec<u32> = grounded.iter().copied().collect();
        for id in on_ground {
            if loose.contains(&id) && grounded.insert(id) {
                next.push(id);
            }
        }
        while let Some(under) = next.pop() {
            for r in self.graph.into_node(&Node::Element(under)) {
                if let Some(id) = r.from.element()
                    && self.graph.holds_up(r.kind)
                    && loose.contains(&id)
                    && grounded.insert(id)
                {
                    next.push(id);
                }
            }
        }
        grounded
    }

    /// Whether the ground bears `node` without any of `without`: it stands of itself, or on something
    /// that is so borne. Reads what is under it, however much else there is.
    fn borne_without(&self, node: &Node, without: &[u32]) -> bool {
        let mut seen = BTreeSet::from([node.clone()]);
        let mut next = vec![node.clone()];
        while let Some(n) = next.pop() {
            let on: Vec<Node> = match &n {
                Node::Element(id) if without.contains(id) => continue,
                Node::Element(id) if self.footing(*id) == Some(Footing::Loose) => {
                    self.graph.out_of(&n).filter(|r| self.graph.holds_up(r.kind)).map(|r| r.to).collect()
                }
                // Someone stands on what falls, or on what stands without it.
                Node::Player(p) => match self.players.get(p).and_then(|b| self.standing_on(b.feet, b.size)) {
                    Some(on) => vec![on.node()],
                    None => return true,
                },
                _ => return true,
            };
            next.extend(on.into_iter().filter(|o| seen.insert(o.clone())));
        }
        false
    }

    /// The loose elements that nothing bears, each with what it rests on: none, once all has settled.
    /// Each rests on (or hangs from, or is wedged in) something the ground bears without it.
    pub fn unborne(&self) -> Vec<(u32, Vec<Node>)> {
        let on = |id: u32| -> Vec<Node> { self.graph.out_of(&Node::Element(id)).filter(|r| self.graph.holds_up(r.kind)).map(|r| r.to).collect() };
        let loose = self.placed.iter().map(|p| p.id).filter(|&id| self.footing(id) == Some(Footing::Loose));
        loose.map(|id| (id, on(id))).filter(|(id, on)| !on.iter().any(|n| self.borne_without(n, &[*id]))).collect()
    }

    /// Asks every loose element again how it stands, wherever it is, and lets fall what does: how far
    /// each that fell went. None, once all has settled.
    pub fn ask_all_again(&mut self) -> Vec<(u32, f32)> {
        // Asked where they are, not where they are seen on their way.
        self.lay_down_falls();
        let was: Vec<PlacedElement> = self.placed.iter().filter(|p| self.footing(p.id) == Some(Footing::Loose)).cloned().collect();
        self.pending = Pending { mend: was.iter().map(|p| p.id).collect(), unsteady: was.iter().map(|p| p.id).collect(), ..Pending::default() };
        for _ in 0..MOST_FALLS_OF_ONE {
            let _ = self.settle_support(None);
            if self.unsettled.is_none() {
                break;
            }
        }
        was.iter().filter_map(|w| self.find(w.id).map(|p| (w.id, len(sub(p.pos, w.pos))))).filter(|(_, d)| *d > 0.0).collect()
    }

    /// Adds the element `id` to what is `falling`, and what the ground no longer bears without it: what
    /// rests on it alone, or on what does. It goes with it as it falls, and stops it no more than its
    /// own bough does (played by hand, 2026-12-24: an oak stood on its cut, held by the deck of 44 g
    /// that lay on it).
    fn falls_with(&self, falling: &mut Falling, id: u32) {
        let mut next = vec![if falling.elements.is_empty() { id } else { self.bears_it(id) }];
        while let Some(id) = next.pop() {
            if falling.elements.contains(&id) {
                continue;
            }
            falling.elements.push(id);
            let on_it: BTreeSet<u32> = self.graph.into_node(&Node::Element(id)).filter(|r| self.graph.holds_up(r.kind)).filter_map(|r| r.from.element()).collect();
            // What is fastened to another goes as that does.
            let tied = |d: u32| self.graph.fastened_to(d).contains(&Node::Element(id));
            let on_it: BTreeSet<u32> = on_it.into_iter().map(|d| if tied(d) { d } else { self.bears_it(d) }).collect();
            next.extend(on_it.into_iter().filter(|&d| self.footing(d) == Some(Footing::Loose) && (tied(d) || !self.borne_without(&Node::Element(d), &falling.elements))));
        }
        falling.aboard = self
            .players
            .iter()
            .filter(|(_, b)| matches!(self.standing_on(b.feet, b.size), Some(super::Mover::Element(on)) if falling.elements.contains(&on)))
            .map(|(p, _)| p.clone())
            .collect();
    }

    /// The loose element the element `id` is fastened to, or what that is fastened to, and so on; else itself.
    fn bears_it(&self, id: u32) -> u32 {
        let on = |id: u32| self.graph.fastened_to(id).into_iter().filter_map(Node::element).find(|&on| self.footing(on) == Some(Footing::Loose));
        let (mut body, mut seen) = (id, BTreeSet::from([id]));
        while let Some(next) = on(body).filter(|&next| seen.insert(next)) {
            body = next;
        }
        body
    }

    /// Adds to a body (`local`, its balls `radii`, its middle `com`, in the frame `tf`, `mass` heavy) what is `tied`
    /// to it.
    fn with_tied(&mut self, tied: &[u32], tf: PlacementTransform, mass: f32, local: &mut Vec<[f32; 3]>, radii: &mut Vec<f32>, com: &mut [f32; 3]) {
        let mut all = mass;
        for &e in tied {
            let (Some(at), Some(phys), Some((pts, r))) = (self.find(e).map(|p| p.transform()), self.physics_of(e), self.balls_of(e)) else { continue };
            let here = |p: [f32; 3]| tf.world_to_local_point(at.local_to_world_point(p));
            let (_, mid) = self.solid_and_com(e, &pts);
            let (mid, m) = (here(mid), phys.world_mass_kg);
            all += m;
            let share = m / all.most(1e-9);
            *com = [0, 1, 2].map(|a| com[a] + (mid[a] - com[a]) * share);
            let step = pts.len().div_ceil(TIED_POINTS).max(1);
            local.extend(pts.iter().step_by(step).map(|&p| here(p)));
            radii.extend(r.iter().step_by(step));
        }
    }

    /// What rests on `player`'s body.
    pub(super) fn resting_on_player(&self, player: &str) -> Vec<u32> {
        self.graph.to_node(Kind::RestsOn, &Node::Player(player.to_string())).filter_map(|r| r.from.element()).collect()
    }

    /// Notes that what rests on `player`'s body may have lost it: they moved, changed size, or left.
    /// Whether anything did.
    pub(super) fn shake_off(&mut self, player: &str) -> bool {
        let on = self.resting_on_player(player);
        for &d in &on {
            self.pending.mend.insert(d);
            self.pending.unsteady.insert(d);
        }
        !on.is_empty()
    }

    /// Notes that what rests on, hangs from, fills, or leans against the element `id` may have lost it.
    pub(super) fn shaken(&mut self, id: u32) {
        let node = Node::Element(id);
        let deps: Vec<u32> = self.graph.into_node(&node).filter(|r| Graph::rests_on_host(r.kind) || self.graph.holds_up(r.kind)).filter_map(|r| r.from.element()).collect();
        for d in deps {
            self.pending.mend.insert(d);
            self.pending.unsteady.insert(d);
        }
        // Loose neighbours touching or propped against `id` (e.g. a sibling cut piece blocked from
        // the side during tipping) also need re-checking once `id` moves away.
        if let Some((lo, hi)) = self.world_box(id) {
            self.shaken_where_held(lo, hi, Some(id));
            let ids: Vec<u32> = self.placed.iter().map(|p| p.id).filter(|&other| other != id).collect();
            for other in ids {
                if self.footing(other) != Some(Footing::Loose) {
                    continue;
                }
                let Some((olo, ohi)) = self.world_box(other) else { continue };
                let margin = self.physics_of(other).map_or(0.0, |p| 0.05 * p.world_span);
                if (0..3).all(|a| ohi[a] + margin >= lo[a] && olo[a] - margin <= hi[a]) {
                    self.pending.mend.insert(other);
                    self.pending.unsteady.insert(other);
                }
            }
        }
    }

    /// Notes what is carried and was picked up from within the box `lo..hi`, where something changed: put
    /// back there (`Action::Return`), it is asked how it stands, as it would have been standing there.
    fn shaken_where_held(&mut self, lo: [f32; 3], hi: [f32; 3], but: Option<u32>) {
        let held: Vec<(String, u32)> = self.held.iter().filter(|(_, h)| !h.shaken && !but.is_some_and(|b| h.has(b))).map(|(p, h)| (p.clone(), h.id)).collect();
        for (player, id) in held {
            let Some((hlo, hhi)) = self.world_box(id) else { continue };
            let margin = self.physics_of(id).map_or(0.0, |p| 0.05 * p.world_span);
            if (0..3).all(|a| hhi[a] + margin >= lo[a] && hlo[a] - margin <= hi[a])
                && let Some(h) = self.held.get_mut(&player)
            {
                h.shaken = true;
            }
        }
    }

    /// Notes what placing the SDF element `id` that opens what it is placed on (a lake's basin) may
    /// have shaken: every loose element within its bounds rests on what it now touches, and every
    /// rooted one is asked whether its roots still hold.
    pub(super) fn shaken_by_opening(&mut self, id: u32) {
        let Some(pl) = self.find(id) else { return };
        let opens = self.catalog.get(&pl.module).is_some_and(|c| c.is_sdf() && c.compiled.opens());
        let Some((lo, hi)) = self.world_box(id).filter(|_| opens) else { return };
        self.shaken_where_held(lo, hi, Some(id));
        let ids: Vec<u32> = self.placed.iter().map(|p| p.id).filter(|&other| other != id).collect();
        for other in ids {
            let Some((olo, ohi)) = self.world_box(other) else { continue };
            let margin = self.physics_of(other).map_or(0.0, |p| 0.05 * p.world_span);
            if !(0..3).all(|a| ohi[a] + margin >= lo[a] && olo[a] - margin <= hi[a]) {
                continue;
            }
            match self.footing(other) {
                Some(Footing::Loose) => {
                    self.pending.mend.insert(other);
                    self.pending.unsteady.insert(other);
                }
                Some(Footing::Rooted) => {
                    self.pending.roots.insert(other);
                }
                _ => {}
            }
        }
    }

    /// Notes what a terrain stroke `edit` may have shaken: the elements it carved into, if it is
    /// large enough to part them, and every loose element round it.
    pub(super) fn shaken_by_edit(&mut self, edit: &Edit, carved: &[Node]) {
        for id in carved.iter().filter_map(|n| n.clone().element()) {
            if self.worth_asking(id, edit.shape.radius() + edit.blend) {
                self.pending.reshaped.insert(id);
                self.shaken(id);
            }
        }
        let (lo, hi) = edit.influence_bounds();
        self.shaken_where_held(lo, hi, None);
        let ids: Vec<u32> = self.placed.iter().map(|p| p.id).collect();
        for id in ids {
            let Some((blo, bhi)) = self.world_box(id) else { continue };
            let margin = self.physics_of(id).map_or(0.0, |p| 0.05 * p.world_span);
            if (0..3).all(|a| bhi[a] + margin >= lo[a] && blo[a] - margin <= hi[a]) {
                match self.footing(id) {
                    Some(Footing::Loose) => {
                        self.pending.mend.insert(id);
                    }
                    Some(Footing::Rooted) if edit.op == Op::Carve => {
                        self.pending.roots.insert(id);
                    }
                    _ => {}
                }
            }
        }
    }

    /// Whether a carve reaching `radius` (in the world: its shape's, and its blend, which cuts
    /// that much further) could part the element `id`: at least half a
    /// cell of its grid. (A tiny's strokes into an oak are asked about with the next larger change.)
    pub(super) fn worth_asking(&self, id: u32, radius: f32) -> bool {
        self.physics_of(id).is_some_and(|p| radius >= 0.5 * p.world_span / CELLS as f32)
    }

    /// The element `pl`'s solid alone, if it is a scene element with solid meshes.
    fn solid_of(&mut self, pl: &PlacedElement) -> Option<Solid> {
        let _span = tracing::info_span!("solid_of").entered();
        if self.is_sdf_element(pl) {
            return None;
        }
        let mesh = self.catalog.mesh_sdf_of(pl).ok().flatten()?;
        let about = pl.transform().world_bounds(self.sdf_bounds_of(pl).unwrap_or(mesh.bounds()));
        let carves = if pl.is_promoted() { self.carves_since(pl.sdf_after_edits(), &about) } else { Vec::new() };
        let mut alone = pl.clone();
        alone.promoted = Some(0);
        let local = self.local_log(&alone, &mesh);
        let entry = SdfElementEntry::from_promoted_mesh_with(alone, mesh, local);
        let log = ComposedLog::new_with_water(Arc::new(EditLog::from_edits(carves).ok()?), vec![entry], Arc::new(WaterLog::new()), 0);
        Some(Solid { log: Arc::new(log), size: pl.scale.clamp(SMALLEST, LARGEST) })
    }

    /// The element `pl` as its own solid in its own frame (placed at the origin, unturned, at its
    /// scale), with the terrain's carves since it was promoted that reach where it stands, brought
    /// into that frame; and what that solid is made of (`pl` so placed, and those carves).
    fn own_solid(&mut self, pl: &PlacedElement) -> Option<(Solid, PlacedElement, Vec<Edit>)> {
        if self.is_sdf_element(pl) {
            return None;
        }
        let mesh = self.catalog.mesh_sdf_of(pl).ok().flatten()?;
        let tf = pl.transform();
        let own = PlacementTransform::with_rot([0.0; 3], [0.0, 0.0, 0.0, 1.0], tf.scale);
        let mut carves = Vec::new();
        if pl.is_promoted()
            && let Some(bounds) = self.sdf_bounds_of(pl).or_else(|| Some(mesh.bounds()))
        {
            let (blo, bhi) = tf.world_bounds(bounds);
            for e in &self.edits.edits()[pl.sdf_after_edits().min(self.edits.len())..] {
                let (lo, hi) = e.influence_bounds();
                if e.op == Op::Carve
                    && (0..3).all(|a| hi[a] >= blo[a] && lo[a] <= bhi[a])
                    && !e.spare.is_some_and(|sp| sp.holds_grown(blo, bhi, e.blend))
                {
                    carves.push(local_edit_to_world(&world_edit_to_local(e, tf), own));
                }
            }
        }
        // Where among the edits it entered the SDF says which carves are its (`carves`), and no more:
        // left in, a piece that moved (and so took its carves along) was told apart from itself.
        let mut at_home = pl.clone();
        at_home.set_transform(own);
        at_home.after_edits = 0;
        at_home.promoted = Some(0);
        let alone = at_home.clone();
        let local = self.local_log(&alone, &mesh);
        let entry = SdfElementEntry::from_promoted_mesh_with(alone, mesh, local);
        let log = ComposedLog::new_with_water(Arc::new(EditLog::from_edits(carves.clone()).ok()?), vec![entry], Arc::new(WaterLog::new()), 0);
        Some((Solid { log: Arc::new(log), size: pl.scale.clamp(SMALLEST, LARGEST) }, at_home, carves))
    }

    /// The limb of the element `id` hit at `hit` (in its frame), or that the leaves hit there hang on, if
    /// a saw takes it off alone: `None` where one saws through the stem, or the whole thing at its
    /// narrowest, which is `whole`, the cut across its longest side. Why not, if so little would come
    /// off that it is no thing.
    pub(super) fn limb_at(&mut self, id: u32, hit: [f32; 3], whole: ClipPlane, stamp: f32) -> Result<Option<Limb>, String> {
        self.limb_found(id, hit, whole, stamp).transpose()
    }

    fn limb_found(&mut self, id: u32, hit: [f32; 3], whole: ClipPlane, stamp: f32) -> Option<Result<Limb, String>> {
        const TOO_LITTLE: &str = "too little would come off — aim nearer the stem";
        let _span = tracing::info_span!("limb_at").entered();
        let pl = self.find(id)?.clone();
        let phys = self.physics_of(id)?;
        let (solid, at_home, _) = self.own_solid(&pl)?;
        let home = at_home.transform();
        let ask = |pts: &[[f32; 3]]| -> Vec<f32> {
            let world: Vec<[f32; 3]> = pts.iter().map(|&p| home.local_to_world_point(p)).collect();
            solid.distances(&world).into_iter().map(|d| d / home.scale).collect()
        };
        let long = (0..3).map(|a| phys.local_hi[a] - phys.local_lo[a]).fold(0.0, f32::most);
        let hit = if ask(&[hit])[0] > 0.02 * long { self.runtime.local_scene_of(id)?.fastened_nearest(hit)? } else { hit };
        // All there may be of it, however small what is left of it: `phys` says that of what it counted.
        let all = self.sdf_bounds_of(&at_home).map_or((phys.local_lo, phys.local_hi), |b| (b.lo, b.hi));
        let limb = match crate::limb::limb(ask, long, all, hit, whole, stamp)? {
            Found::Limb(limb) => limb,
            Found::Stub => return Some(Err(TOO_LITTLE.into())),
        };
        // Is it all, or nearly all, that the cut across the whole would take off on its side, and that
        // cut across it too, then it is no limb of it but its stem. Nor is what holds it up one.
        // (What is rooted its roots hold up, and no bough of it that lies on something, as on the piece
        // sawn off it before.)
        let cells = self.cells_of(id)?;
        let mut holders = self.holders_of(id);
        if holders.contains(&Node::Terrain) {
            holders = vec![Node::Terrain];
        }
        let anchored = self.anchored_by(id, &holders, &cells, pl.transform());
        let side = |n: [f32; 3], offset: f32, p: [f32; 3]| n[0] * p[0] + n[1] * p[1] + n[2] * p[2] > offset;
        let lean = (0..3).map(|a| limb.plane.normal[a] * whole.normal[a]).sum::<f32>();
        let (mut comes, mut held, mut beyond) = (0usize, false, 0usize);
        for (&p, &a) in cells.centres.iter().zip(&anchored) {
            if limb.holds(p) {
                comes += 1;
                held |= a;
            }
            beyond += usize::from(side(whole.normal, whole.offset, p) == (lean > 0.0));
        }
        let stem = lean.abs() > 0.8 && comes as f32 > 0.7 * beyond as f32;
        // What is left of a limb is little beside what bears it: a stump on its roots is not.
        let most = if limb.stub { 0.2 } else { 0.45 };
        (!stem && !held && comes as f32 <= most * cells.centres.len() as f32).then(|| if comes == 0 { Err(TOO_LITTLE.into()) } else { Ok(limb) })
    }

    /// The element `id` made into cells, in its own frame: kept while it (wherever it stands) and the
    /// carves that reach it are as they were, so a piece tipping or carried over is not made again
    /// at every place it passes (played by hand 2026-11-28: a cut's settling made its pieces' cells
    /// again some twenty times, and every terrain stroke anywhere made all of them again).
    pub(super) fn cells_of(&mut self, id: u32) -> Option<Arc<Cells>> {
        let _span = tracing::info_span!("cells_of").entered();
        let pl = self.find(id)?.clone();
        let (solid, at_home, carves) = self.own_solid(&pl)?;
        if let Some(kept) = self.cells.get_mut(&id)
            && let Some(i) = kept.iter().position(|(was, was_carves, _)| *was == at_home && *was_carves == carves)
        {
            kept[..=i].rotate_right(1);
            return Some(kept[0].2.clone());
        }
        let _made = tracing::info_span!("cells_made").entered();
        let phys = self.physics_of(id)?;
        let tf = at_home.transform();
        let mut grid = Grid::over(phys.local_lo, phys.local_hi, CELLS)?;
        let cell_w = grid.cell * tf.scale;
        let near = 0.25 * cell_w;
        let mut depth = vec![0.0f32; grid.len()];
        // In blocks of eight cells a side, then of four and two: one whose centre is further from the
        // surface than any of its cells is all solid or all empty, and they are not asked each.
        let mut blocks: Vec<[usize; 3]> = Vec::new();
        for z in (0..grid.dims[2]).step_by(LARGEST_BLOCK) {
            for y in (0..grid.dims[1]).step_by(LARGEST_BLOCK) {
                for x in (0..grid.dims[0]).step_by(LARGEST_BLOCK) {
                    blocks.push([x, y, z]);
                }
            }
        }
        let mut side = LARGEST_BLOCK;
        while side > 1 {
            let ends = |lo: [usize; 3]| [0, 1, 2].map(|a| (lo[a] + side).min(grid.dims[a]));
            let middles: Vec<[f32; 3]> = blocks
                .iter()
                .map(|&lo| {
                    let hi = ends(lo);
                    tf.local_to_world_point([0, 1, 2].map(|a| grid.lo[a] + (lo[a] + hi[a]) as f32 * 0.5 * grid.cell))
                })
                .collect();
            let reach = 0.866_025_4 * side as f32 * cell_w;
            let mut parts = Vec::new();
            for (&lo, d) in blocks.iter().zip(solid.distances(&middles)) {
                let hi = ends(lo);
                if d > reach + near {
                    continue;
                }
                // So deep that every cell round it is solid too: none of its own is on the surface,
                // and how deep each is is asked of no one (`Cells::body`).
                if -d > reach + 1.1 * cell_w && (0..3).all(|a| lo[a] > 0 && hi[a] < grid.dims[a]) {
                    for z in lo[2]..hi[2] {
                        for y in lo[1]..hi[1] {
                            for x in lo[0]..hi[0] {
                                let i = grid.index([x, y, z]);
                                grid.solid[i] = true;
                                depth[i] = -d - reach;
                            }
                        }
                    }
                    continue;
                }
                let half = side / 2;
                for z in (lo[2]..hi[2]).step_by(half) {
                    for y in (lo[1]..hi[1]).step_by(half) {
                        for x in (lo[0]..hi[0]).step_by(half) {
                            parts.push([x, y, z]);
                        }
                    }
                }
            }
            blocks = parts;
            side /= 2;
        }
        let asked: Vec<usize> = blocks.iter().map(|&c| grid.index(c)).collect();
        let pts: Vec<[f32; 3]> = asked.iter().map(|&i| tf.local_to_world_point(grid.centre(i))).collect();
        for (&i, d) in asked.iter().zip(solid.distances(&pts)) {
            if d <= near {
                grid.solid[i] = true;
                depth[i] = (-d).most(0.0);
            }
        }
        let solid_cells: Vec<usize> = (0..grid.len()).filter(|&i| grid.solid[i]).collect();
        let centres = solid_cells.iter().map(|&i| grid.centre(i)).collect();
        let inside = solid_cells.iter().map(|&i| depth[i]).collect();
        let cells = Arc::new(Cells { grid, solid: solid_cells, centres, inside });
        if self.cells.len() >= MAX_KEPT_CELLS {
            self.cells.clear();
        }
        let kept = self.cells.entry(id).or_default();
        kept.truncate(KEPT_FORMS - 1);
        kept.insert(0, (at_home, carves, cells.clone()));
        Some(cells)
    }

    /// What holds the element `id` up: the terrain if it is rooted, and what it rests on or hangs from.
    fn holders_of(&self, id: u32) -> Vec<Node> {
        let mut h = BTreeSet::new();
        if self.footing(id) == Some(Footing::Rooted) {
            h.insert(Node::Terrain);
        }
        h.extend(self.graph.supports_of(id));
        h.extend(self.graph.fastened_to(id));
        h.into_iter().collect()
    }

    /// Distances from `pts` to `node` alone (the terrain, or an element), at most `far`.
    pub(super) fn node_distances(&mut self, node: &Node, pts: &[[f32; 3]], size: f32, far: f32) -> Vec<f32> {
        let _span = tracing::info_span!("node_distances").entered();
        match node {
            Node::Terrain => self.terrain_field(pts, size).unwrap_or_else(|| vec![far; pts.len()]),
            Node::Element(x) => {
                if let Some(entry) = self.region.log.sdf_elements.iter().find(|e| e.placed.id == *x).cloned() {
                    self.entry_distances(&entry, pts, size, Some(&vec![far; pts.len()])).unwrap_or_else(|| vec![far; pts.len()])
                } else {
                    {
                        let its = self.scene.solids_of(*x);
                        pts.iter().map(|&p| self.scene.nearest_of(&its, p, far).unwrap_or(far)).collect()
                    }
                }
            }
            Node::Player(p) => self.body_distances(pts, |who| who == p, far).0,
            Node::Object(o, i) => {
                let lo = pts.iter().fold([f32::INFINITY; 3], |m, p| [0, 1, 2].map(|a| m[a].least(p[a] - far)));
                let hi = pts.iter().fold([f32::NEG_INFINITY; 3], |m, p| [0, 1, 2].map(|a| m[a].most(p[a] + far)));
                match self.scene.area_solids_overlapping(lo, hi, &[]).into_iter().find(|s| (s.owner, s.id) == (*o, *i)) {
                    Some(s) => pts.iter().map(|&p| self.scene.area_solid_distance(&s, p, far).unwrap_or(far)).collect(),
                    None => vec![far; pts.len()],
                }
            }
            _ => vec![far; pts.len()],
        }
    }

    /// Which of the element `id`'s solid cells touch what holds it up (within a cell).
    fn anchored(&mut self, id: u32, cells: &Cells, tf: PlacementTransform) -> Vec<bool> {
        let holders = self.holders_of(id);
        self.anchored_by(id, &holders, cells, tf)
    }

    fn anchored_by(&mut self, id: u32, holders: &[Node], cells: &Cells, tf: PlacementTransform) -> Vec<bool> {
        let _span = tracing::info_span!("anchored").entered();
        let world = cells.world(tf);
        let cell_w = cells.grid.cell * tf.scale;
        let size = self.physics_of(id).map_or(1.0, |p| p.world_span).clamp(SMALLEST, LARGEST);
        let mut anchored = vec![false; world.len()];
        for holder in holders {
            for (a, d) in anchored.iter_mut().zip(self.node_distances(holder, &world, size, 4.0 * cell_w)) {
                *a |= d <= cell_w;
            }
        }
        anchored
    }

    /// Distances from `pts` to everything but what is `falling` (and what is carried), at most
    /// `far`: to the field (the terrain and every other SDF element as one, without water, as
    /// walking and vehicles have it: a lake's basin opened in the lawn) and the players' bodies,
    /// signed, and to every other scene element's solid meshes, unsigned. A field carved into says
    /// less than the distance near the carve's lip (never more), so whether a point is really there
    /// is asked again further on (`meets`).
    fn obstacle_distances(&mut self, falling: &Falling, pts: &[[f32; 3]], size: f32, far: f32) -> (Vec<f32>, Vec<f32>) {
        let (field, meshes, _) = self.obstacles_marked(falling, pts, size, far);
        (field, meshes)
    }

    /// `obstacle_distances`, and which points of the field are nearest something not solid (`field_marked`).
    fn obstacles_marked(&mut self, falling: &Falling, pts: &[[f32; 3]], size: f32, far: f32) -> (Vec<f32>, Vec<f32>, Vec<bool>) {
        let _span = tracing::info_span!("obstacle_distances").entered();
        self.settle_spent += pts.len();
        let (mut field, mut open) = self.field_marked(pts, size, &falling.elements).map_or_else(|| (vec![far; pts.len()], vec![false; pts.len()]), |(d, _, open)| (d, open));
        // What falls onto someone stops on them, whatever their size (decided 2026-12-13).
        for (i, b) in self.body_distances(pts, |p| !falling.aboard.iter().any(|a| a == p), far).0.into_iter().enumerate() {
            if b < field[i] {
                (field[i], open[i]) = (b, false);
            }
        }
        let mut meshes = vec![far; pts.len()];
        let (lo, hi) = bounds(pts);
        let (qlo, qhi) = (lo.map(|v| v - far), hi.map(|v| v + far));
        let carried = self.held_ids();
        for other in self.scene.solid_placed_overlapping(qlo, qhi) {
            if falling.elements.contains(&other) || carried.contains(&other) {
                continue;
            }
            let its = self.scene.solids_of(other);
            for (i, p) in pts.iter().enumerate() {
                if let Some(x) = self.scene.nearest_of(&its, *p, meshes[i]) {
                    meshes[i] = meshes[i].least(x);
                }
            }
        }
        // The areas' own solids (the pond's raft, a stone of its scene), signed, as fields are.
        let span = falling.elements.first().and_then(|&id| self.physics_of(id)).map_or(size, |p| p.world_span);
        for s in self.scene.area_solids_overlapping(qlo, qhi, &[]) {
            if self.scene.area_solid_gives_way_to(&s, span) {
                continue;
            }
            for (i, p) in pts.iter().enumerate() {
                let limit = if field[i] > 0.0 { field[i] } else { far };
                if let Some(d) = self.scene.area_solid_distance(&s, *p, limit)
                    && d < field[i]
                {
                    (field[i], open[i]) = (d, false);
                }
            }
        }
        (field, meshes, open)
    }

    /// Whether each point `pts[i]` moving along unit direction `ways[i]` is entering (not exiting
    /// or grazing away from) any other solid scene element (not `falling`, not carried), using its cached
    /// exact `MeshSdf` signed distance and Signorini's directional condition (`d(p + eps*way) < d(p)`).
    fn entering_other_mesh(&mut self, falling: &Falling, pts: &[[f32; 3]], ways: &[[f32; 3]], eps: f32) -> Vec<bool> {
        let _span = tracing::info_span!("entering_other_mesh").entered();
        let mut hit = vec![false; pts.len()];
        if pts.is_empty() {
            return hit;
        }
        let (lo, hi) = bounds(pts);
        let pad = eps.most(1e-3);
        let qlo = lo.map(|v| v - pad);
        let qhi = hi.map(|v| v + pad);
        let carried = self.held_ids();
        for other in self.scene.solid_placed_overlapping(qlo, qhi) {
            if falling.elements.contains(&other) || carried.contains(&other) {
                continue;
            }
            let Some(pl) = self.find(other).cloned() else { continue };
            let Ok(Some(msdf)) = self.catalog.mesh_sdf_of(&pl) else {
                for (i, &p) in pts.iter().enumerate() {
                    if !hit[i] && self.scene.distance_to_solids_of(other, p, 1e-3).is_some() {
                        hit[i] = true;
                    }
                }
                continue;
            };
            let tf = pl.transform();
            let eps_local = pad / tf.scale.most(1e-4);
            for (i, (&p, &w)) in pts.iter().zip(ways).enumerate() {
                if hit[i] {
                    continue;
                }
                let lp = tf.world_to_local_point(p);
                let Some(a0) = msdf.sample(lp, 1e-3) else { continue };
                if a0.distance > 0.0 {
                    continue;
                }
                let lw = tf.world_to_local_dir(w);
                let lp1 = [lp[0] + lw[0] * eps_local, lp[1] + lw[1] * eps_local, lp[2] + lw[2] * eps_local];
                let d1 = msdf.sample(lp1, f32::INFINITY).map_or(f32::INFINITY, |a| a.distance);
                // Only block when moving along `way` goes deeper into `other` (not exiting a piece
                // resting on top of `id`, nor sliding along a vertical wall).
                if d1 < a0.distance - 0.1 * eps_local {
                    hit[i] = true;
                }
            }
        }
        hit
    }

    /// Of the points `pts` (balls of `radii`) whose distances say they are within `stop` of
    /// something, those that actually enter a solid (scene mesh or field) when moved on by `stop`
    /// along `ways` (each its own way of going). Checking that signed distance decreases along
    /// `ways` keeps a piece resting on top of `id` from blocking `id` from dropping away beneath it.
    #[allow(clippy::too_many_arguments)]
    fn meets(&mut self, falling: &Falling, pts: &[[f32; 3]], radii: &[f32], ways: &[[f32; 3]], field: &[f32], meshes: &[f32], stop: f32, size: f32) -> Vec<bool> {
        let _span = tracing::info_span!("meets").entered();
        let mut met = vec![false; pts.len()];
        let ask_mesh: Vec<usize> = (0..pts.len()).filter(|&i| meshes[i] - radii[i] <= stop).collect();
        if !ask_mesh.is_empty() {
            let eps = (0.25 * stop).most(1e-3);
            let mways: Vec<[f32; 3]> = ask_mesh.iter().map(|&i| ways[i]).collect();
            let on: Vec<[f32; 3]> = ask_mesh.iter().map(|&i| [0, 1, 2].map(|a| pts[i][a] + ways[i][a] * (radii[i] + stop))).collect();
            let mid: Vec<[f32; 3]> = ask_mesh.iter().map(|&i| [0, 1, 2].map(|a| pts[i][a] + ways[i][a] * (radii[i] + 0.25 * stop))).collect();
            let hit_on = self.entering_other_mesh(falling, &on, &mways, eps);
            let hit_mid = self.entering_other_mesh(falling, &mid, &mways, eps);
            for (k, &i) in ask_mesh.iter().enumerate() {
                met[i] = hit_on[k] || hit_mid[k];
            }
        }
        let ask_field: Vec<usize> = (0..pts.len()).filter(|&i| !met[i] && field[i] - radii[i] <= stop).collect();
        if !ask_field.is_empty() {
            let on: Vec<[f32; 3]> = ask_field.iter().map(|&i| [0, 1, 2].map(|a| pts[i][a] + ways[i][a] * (radii[i] + stop))).collect();
            let (further, _) = self.obstacle_distances(falling, &on, size, 4.0 * stop);
            for (&i, d) in ask_field.iter().zip(further) {
                // Just in it already (a sawn piece in its stump's cut, by the grain of the cells), it may
                // still go out; and further in, if it goes mostly outwards.
                let least = if field[i] > -stop { 0.0 } else { 0.25 * (radii[i] + stop) };
                let leaves = field[i] <= 0.0 && field[i] > -LOOK * stop && d > field[i] + least;
                met[i] = d <= 0.0 && !leaves;
            }
        }
        met
    }

    /// Whether each of the points `pts` may go on by `LOOK` stops along `ways` without coming into
    /// anything. `near` is its ball, and how far it is from anything (less its ball) and from any mesh.
    /// Where the budget has no room to ask that of all of them (three times what a step asks), none is
    /// known to: it goes on by its distance, and later, when there is room again.
    fn passes_by(&mut self, falling: &Falling, pts: &[[f32; 3]], ways: &[[f32; 3]], near: &[(f32, f32, f32)], stop: f32, size: f32) -> Vec<bool> {
        let g = LOOK * stop / LOOKS as f32;
        let on: Vec<[f32; 3]> = pts.iter().zip(ways).flat_map(|(p, w)| (1..=LOOKS).map(|n| [0, 1, 2].map(|a| p[a] + w[a] * n as f32 * g))).collect();
        if self.settle_spent + on.len() > SETTLE_BUDGET {
            return vec![false; pts.len()];
        }
        let far = 2.0 * LOOK * stop + near.iter().map(|n| n.0).fold(0.0, f32::most);
        let (field, meshes, open) = self.obstacles_marked(falling, &on, size, far);
        // In the field it is no deeper there than it is here.
        let mut clear: Vec<bool> = near.iter().enumerate().map(|(k, &(r, d, _))| (k * LOOKS..(k + 1) * LOOKS).all(|j| open[j] || field[j] - r >= (0.25 * stop).least(d - 0.25 * stop))).collect();
        // Meshes are asked unsigned: nothing lies between two places whose distances meet. Where they
        // do not (going along a face it touches), how deep it is in them says.
        let unsure: Vec<usize> = (0..pts.len())
            .filter(|&k| {
                let mut last = near[k].2 - near[k].0;
                clear[k] && !(k * LOOKS..(k + 1) * LOOKS).all(|j| std::mem::replace(&mut last, meshes[j] - near[k].0) + meshes[j] - near[k].0 >= g)
            })
            .collect();
        if !unsure.is_empty() {
            let q: Vec<[f32; 3]> = unsure.iter().flat_map(|&k| std::iter::once(pts[k]).chain(on[k * LOOKS..(k + 1) * LOOKS].iter().copied())).collect();
            let deep = self.mesh_depths(falling, &q, far);
            for (&k, d) in unsure.iter().zip(deep.chunks(1 + LOOKS)) {
                let r = near[k].0;
                clear[k] = d[1..].iter().all(|&x| x - r >= (0.25 * stop).least(d[0] - r - 0.25 * stop));
            }
        }
        clear
    }

    /// Signed distance from each of the points `pts` to the nearest mesh in the way of what is `falling`,
    /// `far` if there is none so near; in one that has no signed distance, nothing is known to be free.
    fn mesh_depths(&mut self, falling: &Falling, pts: &[[f32; 3]], far: f32) -> Vec<f32> {
        let mut depth = vec![far; pts.len()];
        let (lo, hi) = bounds(pts);
        let carried = self.held_ids();
        for other in self.scene.solid_placed_overlapping(lo.map(|v| v - far), hi.map(|v| v + far)) {
            if falling.elements.contains(&other) || carried.contains(&other) {
                continue;
            }
            let Some(pl) = self.find(other).cloned() else { continue };
            let sdf = self.catalog.mesh_sdf_of(&pl).ok().flatten();
            let tf = pl.transform();
            for (p, d) in pts.iter().zip(&mut depth) {
                let near = match &sdf {
                    // In something already: asked only how deep it is in this (`solid_distances_marked`).
                    Some(sdf) => sdf.sample(tf.world_to_local_point(*p), if *d > 0.0 { *d / tf.scale.most(1e-4) } else { 0.0 }).map(|a| a.distance * tf.scale),
                    None => self.scene.distance_to_solids_of(other, *p, *d).map(|_| f32::NEG_INFINITY),
                };
                *d = near.map_or(*d, |n| d.least(n));
            }
        }
        depth
    }

    /// Whether the rooted element `id`'s roots still hold: some cell of it touches the terrain.
    pub(super) fn roots_hold(&mut self, id: u32) -> bool {
        let _span = tracing::info_span!("roots_hold").entered();
        let Some(tf) = self.find(id).map(|pl| pl.transform()) else { return true };
        let Some(cells) = self.cells_of(id) else { return true };
        let world = cells.world(tf);
        let cell_w = cells.grid.cell * tf.scale;
        let size = self.physics_of(id).map_or(1.0, |p| p.world_span).clamp(SMALLEST, LARGEST);
        self.touches_anywhere(&Node::Terrain, &world, cell_w, size)
    }

    /// Whether any of `pts` is within `near` of `node`, on any side. A field carved into says less than
    /// the distance near the carve's lip (over a hole in flat ground, how high it is over the ground
    /// that was there): what it says is near is asked again, that far on each way.
    fn touches_anywhere(&mut self, node: &Node, pts: &[[f32; 3]], near: f32, size: f32) -> bool {
        const WAYS: [[f32; 3]; 6] = [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]];
        let d = self.node_distances(node, pts, size, 4.0 * near);
        if d.iter().any(|&d| d <= 0.0) {
            return true;
        }
        let close: Vec<[f32; 3]> = pts.iter().zip(&d).filter(|(_, d)| **d <= near).map(|(p, _)| *p).collect();
        // Meshes are asked unsigned, and exactly.
        if close.is_empty() || !self.is_field(node) {
            return !close.is_empty();
        }
        WAYS.iter().any(|w| {
            let on: Vec<[f32; 3]> = close.iter().map(|p| [0, 1, 2].map(|a| p[a] + near * w[a])).collect();
            self.node_distances(node, &on, size, 4.0 * near).iter().any(|&d| d <= 0.0)
        })
    }

    /// Whether `node` is asked as a field, signed (`node_distances`): the terrain, or an SDF element.
    fn is_field(&self, node: &Node) -> bool {
        match node {
            Node::Terrain => true,
            Node::Element(x) => self.region.log.sdf_elements.iter().any(|e| e.placed.id == *x),
            _ => false,
        }
    }

    /// Which of the parts `labels` (1 to `n`) of `cells` come away, `anchored` those cells that touch
    /// what holds the element up; and which are only crumbs, a few cells that nothing holds.
    fn coming_away(cells: &Cells, labels: &[u32], n: u32, anchored: &[bool]) -> (Vec<u32>, Vec<u32>) {
        let mut sizes = vec![0usize; n as usize + 1];
        let mut held = vec![false; n as usize + 1];
        for (&i, &a) in cells.solid.iter().zip(anchored) {
            sizes[labels[i] as usize] += 1;
            held[labels[i] as usize] |= a;
        }
        // What is held up stays (each part of it held, as a root the cells see apart from its trunk);
        // held by nothing, the largest part stays and the rest come away.
        let any_held = held.iter().any(|&h| h);
        let kept = (1..=n).max_by_key(|&l| (sizes[l as usize], std::cmp::Reverse(l))).unwrap_or(1);
        let stays = |l: u32| if any_held { held[l as usize] } else { l == kept };
        let dust = (cells.solid.len() / 100).max(3);
        (1..=n).filter(|&l| !stays(l) && sizes[l as usize] > 0).partition(|&l| sizes[l as usize] >= dust)
    }

    /// How a part of the element `id` no longer joined to what holds it up comes away: along a
    /// separating plane if one parts it from the rest, else by complementary element-local carve
    /// boxes (`support::mask_boxes`). `None` if it holds together.
    fn parting(&mut self, id: u32) -> Option<Parting> {
        let _span = tracing::info_span!("parting").entered();
        if !matches!(self.footing(id), Some(Footing::Rooted | Footing::Loose)) {
            return None;
        }
        let tf = self.find(id)?.transform();
        let cells = self.cells_of(id)?;
        let (mut labels, n) = cells.grid.parts();
        if n < 2 {
            return None;
        }
        let anchored = self.anchored(id, &cells, tf);
        let (mut loose, _) = Self::coming_away(&cells, &labels, n, &anchored);
        if !loose.is_empty() {
            // Seen apart: is it, or is the wood between only thinner than the cells?
            let pl = self.find(id)?.clone();
            let (solid, at_home, _) = self.own_solid(&pl)?;
            let home = at_home.transform();
            cells.grid.join_thin(&mut labels, &loose, |pts| {
                let world: Vec<[f32; 3]> = pts.iter().map(|&p| home.local_to_world_point(p)).collect();
                solid.distances(&world).into_iter().map(|d| d / home.scale).collect()
            });
            let crumbs;
            (loose, crumbs) = Self::coming_away(&cells, &labels, n, &anchored);
            // A crumb goes with the part it is nearest to, as a twig's end the cells see apart from its
            // crown: with what stays, it was in the way of the plane between the two.
            let was = labels.clone();
            let of_parts: Vec<u32> = was.iter().map(|l| if crumbs.contains(l) { 0 } else { *l }).collect();
            for i in (0..was.len()).filter(|&i| crumbs.contains(&was[i])) {
                labels[i] = cells.grid.part_at(&of_parts, cells.grid.centre(i));
            }
        }
        let up = tf.world_to_local_dir([0.0, 1.0, 0.0]);
        if let Some(plane) = loose.iter().find_map(|&l| support::separating_plane(&cells.grid, &labels, l, up)) {
            return Some(Parting::Plane(plane));
        }
        // No single plane separates them (interlocking or ring-cut): fall back to a box-carve mask.
        // (Every bit of its wood given to one of its parts first: what no cell saw stayed with both.)
        let stamp = cells.grid.cell.most(1e-4);
        let pl = self.find(id)?.clone();
        let (solid, at_home, _) = self.own_solid(&pl)?;
        let home = at_home.transform();
        let (near, _) = cells.grid.nearness(1.0, &mut |pts| {
            let world: Vec<[f32; 3]> = pts.iter().map(|&p| home.local_to_world_point(p)).collect();
            solid.distances(&world).into_iter().map(|d| d / home.scale).collect()
        });
        cells.grid.share_out(&mut labels, &near);
        loose.into_iter().find_map(|l| {
            let for_rest = support::mask_boxes(&cells.grid, &labels, |x| x == l, stamp)?;
            let for_part = support::mask_boxes(&cells.grid, &labels, |x| x != l, stamp)?;
            Some(Parting::Mask { for_rest, for_part, grid: cells.grid.clone(), labels: labels.clone(), part: l })
        })
    }

    /// A plane, in the element `id`'s frame, level in the world, along which it breaks because the
    /// cross-section a carve left there cannot hold what is above it (the part above on its kept
    /// side); and the way the part above tips (x, z), over which edge of the section.
    fn breaking(&mut self, id: u32) -> Option<(ClipPlane, [f32; 2], [f32; 3])> {
        let _span = tracing::info_span!("breaking").entered();
        if !matches!(self.footing(id), Some(Footing::Rooted | Footing::Loose)) {
            return None;
        }
        let pl = self.find(id)?.clone();
        if !pl.is_promoted() {
            return None;
        }
        let tf = pl.transform();
        let mut reaches: Vec<(f32, f32)> = pl
            .local_edits
            .iter()
            // The plane already separated these pieces. Its mask only trims
            // earlier additions, so its box is not a new structural notch.
            .filter(|e| e.op == Op::Carve && e.cut.is_none())
            .map(|e| {
                let c = tf.local_to_world_point(e.center);
                let r = (e.shape.radius() + e.blend) * tf.scale;
                (c[1] - r, c[1] + r)
            })
            .collect();
        let (blo, bhi) = self.world_box(id)?;
        for e in &self.edits.edits()[pl.sdf_after_edits().min(self.edits.len())..] {
            let (lo, hi) = e.influence_bounds();
            if e.op == Op::Carve && (0..3).all(|a| hi[a] >= blo[a] && lo[a] <= bhi[a]) {
                reaches.push((lo[1], hi[1]));
            }
        }
        if reaches.is_empty() {
            return None;
        }
        let cells = self.cells_of(id)?;
        let world = cells.world(tf);
        let cell_w = cells.grid.cell * tf.scale;
        let anchored = self.anchored(id, &cells, tf);
        // Held from above or beside (hanging), it is not asked what it holds up.
        let top_anchor = world.iter().zip(&anchored).filter(|(_, a)| **a).map(|(p, _)| p[1]).fold(f32::NEG_INFINITY, f32::most);
        if !top_anchor.is_finite() {
            return None;
        }
        let (ylo, yhi) = world.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), p| (lo.least(p[1]), hi.most(p[1])));
        let mut heights = Vec::new();
        for (lo, hi) in reaches {
            let (lo, hi) = (lo.most(ylo), hi.least(yhi));
            if lo >= hi {
                continue;
            }
            for k in 0..HEIGHTS_PER_CARVE {
                heights.push(lo + (hi - lo) * (k as f32 + 0.5) / HEIGHTS_PER_CARVE as f32);
            }
        }
        heights.retain(|&h| h > top_anchor + 0.5 * cell_w);
        heights.sort_by(f32::total_cmp);
        heights.dedup_by(|a, b| (*a - *b).abs() < 0.25 * cell_w);
        if heights.len() > MAX_HEIGHTS {
            let step = heights.len().div_ceil(MAX_HEIGHTS);
            heights = heights.into_iter().step_by(step).collect();
        }
        let solid = self.solid_of(&pl)?;
        let mut weakest: Option<(usize, f32, [f32; 2], [f32; 3])> = None;
        for h in heights {
            let above: Vec<[f32; 3]> = world.iter().copied().filter(|p| p[1] > h).collect();
            if above.len() < 2 || above.len() == world.len() {
                continue;
            }
            let com = support::mean(&above)?;
            let slab: Vec<[f32; 3]> = world.iter().copied().filter(|p| (p[1] - h).abs() <= cell_w).collect();
            let (slo, shi) = bounds(&slab);
            let mut grid_pts = Vec::with_capacity(SECTION_SAMPLES * SECTION_SAMPLES);
            if !slab.is_empty() {
                let (x0, z0) = (slo[0] - cell_w, slo[2] - cell_w);
                let (dx, dz) = ((shi[0] - slo[0] + 2.0 * cell_w) / SECTION_SAMPLES as f32, (shi[2] - slo[2] + 2.0 * cell_w) / SECTION_SAMPLES as f32);
                for j in 0..SECTION_SAMPLES {
                    for i in 0..SECTION_SAMPLES {
                        grid_pts.push([x0 + (i as f32 + 0.5) * dx, h, z0 + (j as f32 + 0.5) * dz]);
                    }
                }
            }
            let section: Vec<[f32; 2]> = grid_pts.iter().zip(solid.distances(&grid_pts)).filter(|(_, d)| *d <= 0.0).map(|(p, _)| [p[0], p[2]]).collect();
            // Cut right through (between the cells), it tips the way its mass leans off what was there.
            let tips = if section.is_empty() {
                let mid = support::mean(&slab).unwrap_or(com);
                let (dx, dz) = (com[0] - mid[0], com[2] - mid[2]);
                let l = (dx * dx + dz * dz).sqrt();
                let u = if l > 1e-6 { [dx / l, dz / l] } else { [1.0, 0.0] };
                Some((u, [com[0], com[2]]))
            } else {
                support::overhang(&section, [com[0], com[2]], SECTION_GRIP).map(|(u, k)| (u, section[k]))
            };
            if let Some((u, edge)) = tips
                && weakest.as_ref().is_none_or(|(n, ..)| section.len() < *n)
            {
                weakest = Some((section.len(), h, u, [edge[0], h, edge[1]]));
            }
        }
        let (_, h, u, edge) = weakest?;
        let n = tf.world_to_local_dir([0.0, 1.0, 0.0]);
        let p = tf.world_to_local_point([tf.pos[0], h, tf.pos[2]]);
        Some((ClipPlane::new(n, n[0] * p[0] + n[1] * p[1] + n[2] * p[2]), u, edge))
    }

    /// Breaks the element `id` according to `parting` (a plane or complementary carve masks) into
    /// the rest and the part, through the unified `partition_element` path (I3): both `derived_from`
    /// it and owned by its owner; the rest keeps what it hung from; what rested on, hung from or
    /// filled it is found again; and any lifecycle module classifies its survivors.
    fn split(&mut self, id: u32, parting: Parting, settled: &mut Settled) -> Option<(u32, u32)> {
        let _span = tracing::info_span!("split").entered();
        let cut = match parting {
            Parting::Plane(plane) => PartitionCut::Plane { plane, nudge: None, kerf: 0.0 },
            Parting::Mask { for_rest, for_part, grid, labels, part } => PartitionCut::Mask { for_rest, for_part, grid, labels, part },
        };
        let res = self.partition_element(id, cut, true, None).ok()?;
        settled.added.extend([res.lower_id, res.upper_id]);
        settled.removed.push(id);
        Some((res.lower_id, res.upper_id))
    }

    /// A promoted element about to move (a body of parts driven, phase N) takes the terrain's
    /// carves into it along, as a fall does.
    pub(super) fn take_carves(&mut self, id: u32) {
        let Some(pl) = self.find(id).cloned() else { return };
        let taken = self.with_carves_taken(&pl);
        if taken != pl {
            self.restore_placed(taken);
        }
    }

    /// Which of `pts` (in the element `id`'s own frame, unscaled: its mesh's surface) its solid,
    /// carved as it is, still has: those within `share` of its size of it. `None` if it is not one
    /// that is carved (all are kept).
    pub(super) fn carved_keeps(&mut self, id: u32, pts: &[[f32; 3]], share: f32) -> Option<Vec<bool>> {
        let pl = self.find(id)?.clone();
        if !pl.is_promoted() {
            return None;
        }
        let (solid, at_home, _) = self.own_solid(&pl)?;
        let tf = at_home.transform();
        let span = self.physics_of(id).map_or(1.0, |p| p.world_span).most(1e-4);
        let world: Vec<[f32; 3]> = pts.iter().map(|&p| tf.local_to_world_point(p)).collect();
        Some(solid.distances(&world).into_iter().map(|d| d <= share * span).collect())
    }

    /// The element `pl` with the terrain's carves into it since it was promoted made its own (in its
    /// frame, so they go where it goes), entering the SDF after every edit there is now.
    pub(super) fn with_carves_taken(&self, pl: &PlacedElement) -> PlacedElement {
        let mut out = pl.clone();
        if !pl.is_promoted() {
            return out;
        }
        let Some((blo, bhi)) = self.world_box(pl.id) else { return out };
        let tf = pl.transform();
        for e in &self.edits.edits()[pl.sdf_after_edits().min(self.edits.len())..] {
            let (lo, hi) = e.influence_bounds();
            if e.op == Op::Carve
                && (0..3).all(|a| hi[a] >= blo[a] && lo[a] <= bhi[a])
                && !e.spare.is_some_and(|sp| sp.holds_grown(blo, bhi, e.blend))
            {
                out.local_edits.push(world_edit_to_local(e, tf));
            }
        }
        out.promoted = Some(self.edits.len());
        out
    }

    /// Puts the element back as `pl` says (where it is, its carving and cuts), its layer and SDF made
    /// again only if more than where it is changed; nothing settles on water.
    pub(super) fn restore_placed(&mut self, pl: PlacedElement) {
        let Some(idx) = self.index_of(pl.id) else { return };
        let cur = self.placed[idx].clone();
        if cur.transform() != pl.transform() {
            self.check_immersion(pl.id);
        }
        if super::state::same_form(&cur, &pl) {
            let moved = cur.transform() != pl.transform();
            let at = self.sdf_bounds_of(&cur).filter(|_| moved).map(|b| vec![(cur.transform(), b), (pl.transform(), b)]);
            self.put_record(&pl);
            if let Some(bounds) = at {
                self.commit(Invalidation::Some { edits: Vec::new(), bounds, water: None });
            }
            self.dirty |= moved;
            return;
        }
        let old = self.sdf_bounds_of(&cur).map(|b| (cur.transform(), b));
        self.runtime.remove(pl.id, &mut self.scene);
        self.changes.layers.push(LayerChange::Despawn { owner: pl.id });
        self.placed.remove(idx);
        if self.spawn_layer_for(pl.clone()).is_err() {
            let _ = self.spawn_layer_for(cur);
        }
        let new = self.find(pl.id).and_then(|p| self.sdf_bounds_of(p).map(|b| (p.transform(), b)));
        self.dirty = true;
        self.commit(Invalidation::Some { edits: Vec::new(), bounds: old.into_iter().chain(new).collect(), water: None });
    }

    /// Signed distance from each point in `pts` to the nearest obstacle other than what is
    /// `falling` (and not carried), combining terrain/SDF fields with cached exact `MeshSdf`s for scene elements.
    fn signed_obstacle_distances(&mut self, falling: &Falling, pts: &[[f32; 3]], size: f32, far: f32) -> Vec<f32> {
        let _span = tracing::info_span!("signed_obstacle_distances").entered();
        let (best, _) = self.obstacle_distances(falling, pts, size, far);
        if pts.is_empty() {
            return best;
        }
        self.mesh_depths(falling, pts, far).into_iter().zip(best).map(|(m, d)| if m.is_finite() { m.least(d) } else { d }).collect()
    }

    /// Which way the faces look out, not made a unit, of what is not `falling`, at each of `pts`, asked `eps` to
    /// either side.
    fn faces_out(&mut self, falling: &Falling, pts: &[[f32; 3]], eps: f32, stop: f32, size: f32) -> Vec<[f32; 3]> {
        let probes: Vec<[f32; 3]> = pts
            .iter()
            .flat_map(|p| {
                (0..6).map(|k| {
                    let mut q = *p;
                    q[k / 2] += if k % 2 == 0 { eps } else { -eps };
                    q
                })
            })
            .collect();
        let d = self.signed_obstacle_distances(falling, &probes, size, 4.0 * eps + stop);
        d.as_chunks::<6>().0.iter().map(|d| [d[0] - d[1], d[2] - d[3], d[4] - d[5]]).collect()
    }

    /// When a loose body has nothing it can stand on (`stand.is_empty()`) yet cannot drop straight
    /// down (`drop_distance == 0`) because a point is snagged on a steep slanted face (e.g. a
    /// fallen trunk's cut lip overhanging a severed stump's rim), slides the body the minimum
    /// distance down and away along the slope's tangent until it clears the snag without entering
    /// any obstacle. Returns the world-space displacement, or `None` if it cannot move safely.
    /// `aside`: only straight away from all it touches, if that is all on one side of it.
    fn slide_off_snag(&mut self, falling: &Falling, pts: &[[f32; 3]], radii: &[f32], aside: bool, span: f32, size: f32) -> Option<[f32; 3]> {
        let _span = tracing::info_span!("slide_off_snag").entered();
        let stop = (STOP * span).most(1e-4);
        let far = 4.0 * span + 8.0;
        let down = vec![[0.0, -1.0, 0.0]; pts.len()];
        let (field, meshes) = self.obstacle_distances(falling, pts, size, far);
        let met = if aside { Vec::new() } else { self.meets(falling, pts, radii, &down, &field, &meshes, stop, size) };
        let snags: Vec<[f32; 3]> = met
            .iter()
            .enumerate()
            .filter(|&(_, &m)| m)
            .map(|(i, _)| [pts[i][0], pts[i][1] - radii[i] - 0.5 * stop, pts[i][2]])
            .collect();
        if snags.is_empty() && !aside {
            return None;
        }
        let eps = (0.5 * stop).most(2e-3);
        let n = self.faces_out(falling, &snags, eps, stop, size).iter().fold([0.0f32; 3], |s, n| [0, 1, 2].map(|a| s[a] + n[a]));
        let nl = len(n);
        let mut ways = Vec::new();
        // Only slide off a steep side/slanted face, not a flat horizontal floor.
        if nl > 1e-6 && !aside {
            let n = n.map(|c| c / nl);
            if n[0] * n[0] + n[2] * n[2] > 1e-4 {
                // Downward tangent to `n` plus a small outward clearance so it separates cleanly from the snag;
                // where that is closed to it (caught on a corner), level, straight off it.
                ways.push([n[1] * n[0] + 0.2 * n[0], (n[1] * n[1] - 1.0 + 0.2 * n[1]).least(0.0), n[1] * n[2] + 0.2 * n[2]]);
                ways.push([n[0], 0.0, n[2]]);
            }
        }
        // Or away from all it touches, if all that is on one side of it: only from two sides is it held.
        let close: Vec<usize> = (0..pts.len()).filter(|&i| field[i].least(meshes[i]) - radii[i] <= STAND_TOLERANCE * span).collect();
        let step = close.len().div_ceil(MOST_FACES).max(1);
        let close: Vec<[f32; 3]> = close.into_iter().step_by(step).map(|i| pts[i]).collect();
        if self.settle_spent < SETTLE_BUDGET {
            ways.extend(away_from(&self.faces_out(falling, &close, eps, stop, size)).map(|u| [u[0], 0.0, u[1]]));
        }
        let step = (2.0 * stop).most(5e-3);
        let max_dist = (0.35 * span).most(4.0 * step);
        let steps = ((max_dist / step).ceil() as usize).clamp(1, 32);
        for raw in ways {
            let rl = len(raw);
            if rl <= 1e-6 {
                continue;
            }
            let dir = raw.map(|c| c / rl);
            // How far each point is known to be free, from where it began: only those that something is
            // near enough to are asked again.
            let mut free: Vec<f32> = (0..pts.len()).map(|i| field[i].least(meshes[i]) - radii[i]).collect();
            let mut moved = 0.0f32;
            // Those of the body `at` along the way, and as much lower, that meet something going on along `way`.
            // `first`: of these alone, if they do; else of all, and `first` is then those that do.
            let mut meets = |world: &mut World, at: f32, lower: f32, way: [f32; 3], first: &mut Vec<usize>| {
                for again in [true, false] {
                    let near: Vec<usize> = if again { std::mem::take(first) } else { (0..pts.len()).filter(|&i| free[i] <= at + lower + 2.0 * stop).collect() };
                    if near.is_empty() {
                        continue;
                    }
                    let q: Vec<[f32; 3]> = near.iter().map(|&i| [pts[i][0] + dir[0] * at, pts[i][1] + dir[1] * at - lower, pts[i][2] + dir[2] * at]).collect();
                    let qr: Vec<f32> = near.iter().map(|&i| radii[i]).collect();
                    let (f, m) = world.obstacle_distances(falling, &q, size, far);
                    for (k, &i) in near.iter().enumerate() {
                        free[i] = free[i].most(f[k].least(m[k]) - qr[k] - at - lower);
                    }
                    let met = world.meets(falling, &q, &qr, &vec![way; q.len()], &f, &m, stop, size);
                    first.extend(near.into_iter().zip(met).filter(|&(_, m)| m).map(|(i, _)| i).take(MOST_FIRST));
                    if !first.is_empty() {
                        return true;
                    }
                }
                false
            };
            // What stopped it going down a step back mostly does so again.
            let (mut on, mut under, mut deeper) = (Vec::new(), Vec::new(), Vec::new());
            for _ in 0..steps {
                // Out of budget, it has come so far, and goes on later.
                if self.settle_spent >= SETTLE_BUDGET || meets(self, moved, 0.0, dir, &mut on) {
                    break;
                }
                moved += step;
                // Down a steep face it slides on, until it can drop a good way; and a good way itself, or it
                // went down a long slope by millimetres, a settling for each.
                if moved >= 4.0 * step && !meets(self, moved, 0.0, down[0], &mut under) && !meets(self, moved, LOOK * stop, down[0], &mut deeper) {
                    break;
                }
            }
            if moved > 1e-5 {
                return Some(dir.map(|c| c * moved));
            }
        }
        None
    }

    /// Lets the element `id` go from what it was fitted into, if it touches that nowhere any more (dug
    /// free all round, hand test, G40): it hangs there by nothing. Whether it did.
    fn comes_off(&mut self, id: u32) -> bool {
        let hosts = self.graph.fastened_to(id);
        let (false, Some(pl), Some((local, radii))) = (hosts.is_empty(), self.find(id).cloned(), self.balls_of(id)) else { return false };
        let pts: Vec<[f32; 3]> = local.iter().map(|&p| pl.transform().local_to_world_point(p)).collect();
        let span = self.physics_of(id).map_or(0.0, |p| p.world_span);
        let near = (STAND_TOLERANCE * span).most(FITTED_WITHIN * pl.scale);
        let ball = radii.iter().fold(0.0, |a: f32, r| a.most(*r));
        let mut off = false;
        for host in hosts {
            if self.touches_anywhere(&host, &pts, near + ball, span.clamp(SMALLEST, LARGEST)) {
                continue;
            }
            let ties: Vec<Relation> = self.graph.out_of(&Node::Element(id)).filter(|r| r.to == host && (matches!(r.kind, Kind::AttachedTo | Kind::Fills) || self.graph.mounts(r.kind))).collect();
            for tie in ties {
                self.unrelate(&tie);
                off = true;
            }
        }
        off
    }

    /// What the element `id` rests on that it touches from above, however steep it is there: it lies on it
    /// or is wedged in it.
    pub fn touched_steeply(&mut self, id: u32) -> Vec<Node> {
        let on: Vec<Node> = self.graph.supports_of(id);
        self.steep_of(id, &on)
    }

    /// Those of `on` the element `id` touches from above, however steep they are there.
    fn steep_of(&mut self, id: u32, on: &[Node]) -> Vec<Node> {
        let (false, Some(tf), Some((local, radii))) = (on.is_empty(), self.find(id).map(|p| p.transform()), self.balls_of(id)) else { return Vec::new() };
        let pts: Vec<[f32; 3]> = local.iter().map(|&p| tf.local_to_world_point(p)).collect();
        let span = self.physics_of(id).map_or(0.0, |p| p.world_span);
        self.touching(id, &pts, Some(&radii), STAND_TOLERANCE, STAND_TOLERANCE * span, 0.0).into_keys().filter(|n| on.contains(n)).collect()
    }

    /// How far the points `pts` of the element `id` can drop straight down before one meets
    /// something from above; nought if nothing is beneath them.
    fn drop_distance(&mut self, falling: &Falling, pts: &[[f32; 3]], radii: &[f32], span: f32, size: f32) -> f32 {
        let _span = tracing::info_span!("drop_distance").entered();
        let stop = (STOP * span).most(1e-4);
        let far = 4.0 * span + 8.0;
        // Where one of its points has passed, the next above it in its column passes too: each is asked
        // only down to where that one began.
        let bottom = |i: usize| pts[i][1] - radii[i];
        let w = (span / CELLS as f32).most(1e-5);
        let mut order: Vec<(i64, i64, usize)> = (0..pts.len()).map(|i| ((pts[i][0] / w).floor() as i64, (pts[i][2] / w).floor() as i64, i)).collect();
        order.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(bottom(a.2).total_cmp(&bottom(b.2))).then(a.2.cmp(&b.2)));
        let mut asked = vec![f32::INFINITY; pts.len()];
        for pair in order.windows(2) {
            if (pair[0].0, pair[0].1) == (pair[1].0, pair[1].1) {
                asked[pair[1].2] = bottom(pair[1].2) - bottom(pair[0].2);
            }
        }
        let mut t = vec![0.0f32; pts.len()];
        let mut active: Vec<usize> = (0..pts.len()).collect();
        let (mut best, mut hit) = (MAX_DROP, false);
        for _ in 0..MAX_DROP_STEPS {
            // Out of budget, it drops as far as every point is known to be free, and on later.
            if active.is_empty() || self.settle_spent >= SETTLE_BUDGET {
                break;
            }
            let q: Vec<[f32; 3]> = active.iter().map(|&i| [pts[i][0], pts[i][1] - t[i], pts[i][2]]).collect();
            let qr: Vec<f32> = active.iter().map(|&i| radii[i]).collect();
            let (field, meshes, open) = self.obstacles_marked(falling, &q, size, far);
            let met = self.meets(falling, &q, &qr, &vec![[0.0, -1.0, 0.0]; q.len()], &field, &meshes, stop, size);
            let (mut slow, mut near) = (Vec::new(), Vec::new());
            for (k, &i) in active.iter().enumerate() {
                if met[k] {
                    best = best.least(t[i]);
                    hit = true;
                    continue;
                }
                let d = field[k].least(meshes[k]) - radii[i];
                if 0.9 * d < LOOK * stop {
                    slow.push((k, d, open[k]));
                    near.push((radii[i], d, meshes[k]));
                } else {
                    t[i] += 0.9 * d;
                }
            }
            // Beside a wall it goes on down as in the open.
            let at: Vec<[f32; 3]> = slow.iter().map(|&(k, ..)| q[k]).collect();
            let clear = if slow.is_empty() { Vec::new() } else { self.passes_by(falling, &at, &vec![[0.0, -1.0, 0.0]; at.len()], &near, stop, size) };
            for (&(k, d, open), clear) in slow.iter().zip(clear) {
                // Through the top of water faster than up to what is solid.
                t[active[k]] += if clear { LOOK * stop } else { (0.9 * d).most(if open { stop } else { 0.5 * stop }) };
            }
            active = active.iter().enumerate().filter(|&(k, &i)| !met[k] && t[i] < best && t[i] < asked[i]).map(|(_, &i)| i).collect();
        }
        if active.is_empty() {
            return if hit { best } else { 0.0 };
        }
        active.iter().map(|&i| t[i]).fold(best, f32::least)
    }

    /// The element `id` (its points `local`, in its frame) at `tf`, tipped about `pivot` the way `u`
    /// (x, z) until a point going down meets something, or by `most`: where it ends, how far it turned,
    /// how far along `u` from `pivot` the farthest of what it met is, and which of its points did.
    #[allow(clippy::too_many_arguments)]
    fn tip(&mut self, falling: &Falling, local: &[[f32; 3]], radii: &[f32], tf: PlacementTransform, pivot: [f32; 3], u: [f32; 2], most: f32, span: f32, size: f32) -> (PlacementTransform, f32, f32, Vec<usize>) {
        let _span = tracing::info_span!("tip").entered();
        let k = [u[1], 0.0, -u[0]];
        let stop = (STOP * span).most(1e-4);
        let near = 0.05 * span;
        let at = |angle| tipped(tf, pivot, u, angle);
        let (mut angle, mut prev, mut reach) = (0.0f32, 0.0f32, f32::NEG_INFINITY);
        let mut stopped = Vec::new();
        for _ in 0..256 {
            // Out of budget, it stops where it has safely turned to, and turns on later.
            if self.settle_spent >= SETTLE_BUDGET {
                break;
            }
            let now = at(angle);
            let pts: Vec<[f32; 3]> = local.iter().map(|&p| now.local_to_world_point(p)).collect();
            let (mut step, mut met, mut pressed) = (MAX_TIP_STEP, false, false);
            let (mut ask, mut ways, mut arms) = (Vec::new(), Vec::new(), Vec::new());
            for (i, p) in pts.iter().enumerate() {
                let r = sub(*p, pivot);
                let along = r[0] * k[0] + r[1] * k[1] + r[2] * k[2];
                let rl = len([r[0] - along * k[0], r[1] - along * k[1], r[2] - along * k[2]]);
                let v = cross(k, r);
                let vl = len(v);
                // What turns about the line, or nearly, stays where it is. Everything else may meet
                // something, going down or across: a log tipped off a wall's top swung its end into
                // the wall's face, which was not asked (played by hand, 2026-11-28).
                if rl < near || vl < 1e-9 {
                    continue;
                }
                ask.push(i);
                ways.push(v.map(|c| c / vl.most(1e-9)));
                arms.push(rl);
            }
            let apts: Vec<[f32; 3]> = ask.iter().map(|&i| pts[i]).collect();
            let aradii: Vec<f32> = ask.iter().map(|&i| radii[i]).collect();
            // Nothing further than a whole step's turn (and a ball and a stop) changes the step or
            // what is met: asked no further, the step comes out the same, with fewer elements near.
            let far = arms.iter().zip(&aradii).map(|(a, r)| MAX_TIP_STEP * a / 0.9 + r + 2.0 * stop).fold(4.0 * stop, f32::most);
            let (afield, ameshes) = self.obstacle_distances(falling, &apts, size, far);
            let hits = self.meets(falling, &apts, &aradii, &ways, &afield, &ameshes, stop, size);
            let mut slow = Vec::new();
            for k in 0..ask.len() {
                let d = afield[k].least(ameshes[k]) - aradii[k];
                if hits[k] {
                    met = true;
                    stopped.push(ask[k]);
                    let r = sub(apts[k], pivot);
                    reach = reach.most(r[0] * u[0] + r[2] * u[1]);
                    pressed |= d < -stop;
                } else if 0.9 * d < LOOK * stop {
                    slow.push((k, d));
                } else {
                    step = step.least(0.9 * d / arms[k]);
                }
            }
            // Near something, most points only pass by it: they hold the turn up only if something is in
            // the way where they go. (Each was let on by its distance, a tip over a sloping bed crept a
            // quarter of a degree at a time until it might fall no more.)
            if !met && !slow.is_empty() {
                let (at, way): (Vec<_>, Vec<_>) = slow.iter().map(|&(k, _)| (apts[k], ways[k])).unzip();
                let near: Vec<(f32, f32, f32)> = slow.iter().map(|&(k, d)| (aradii[k], d, ameshes[k])).collect();
                for (&(k, d), clear) in slow.iter().zip(self.passes_by(falling, &at, &way, &near, stop, size)) {
                    step = step.least(if clear { LOOK * stop } else { 0.9 * d.most(0.0) } / arms[k]);
                }
            }
            if met {
                if pressed {
                    angle = prev;
                }
                break;
            }
            if angle >= most {
                break;
            }
            prev = angle;
            angle = (angle + step.most(MIN_TIP_STEP)).least(most);
        }
        (at(angle), angle, reach, stopped)
    }

    /// Whether the body `pts` (balls `radii`) slides the way `u` (x, z), a tenth of its size, off an edge it
    /// overhangs: no point of it enters anything on the way.
    fn slid(&mut self, falling: &Falling, pts: &[[f32; 3]], radii: &[f32], u: [f32; 2], span: f32, size: f32) -> Option<[f32; 3]> {
        let step = 0.1 * span;
        (self.free_along(falling, pts, radii, [u[0], 0.0, u[1]], step, span, size) >= step).then_some([u[0] * step, 0.0, u[1] * step])
    }

    /// How far of `most` the body `pts` (balls `radii`) goes along `way` before a point of it goes further
    /// into anything than it is.
    #[allow(clippy::too_many_arguments)]
    fn free_along(&mut self, falling: &Falling, pts: &[[f32; 3]], radii: &[f32], way: [f32; 3], most: f32, span: f32, size: f32) -> f32 {
        let _span = tracing::info_span!("slid").entered();
        let stop = (STOP * span).most(1e-4);
        let now = self.signed_obstacle_distances(falling, pts, size, most + 4.0 * stop);
        // Only what something is near enough to can meet it.
        let near: Vec<usize> = (0..pts.len()).filter(|&i| now[i] - radii[i] <= most).collect();
        let looks = ((most * (LOOKS * 10) as f32 / span).ceil() as usize).clamp(LOOKS, MOST_LOOKS);
        // On a long way fewer of its points: asked of all, it took the whole budget, and began again for ever.
        let fewer = (near.len() * looks).div_ceil(MOST_ON_THE_WAY).max(1);
        let near: Vec<usize> = near.into_iter().step_by(fewer).collect();
        for k in 1..=looks {
            // Out of budget, it is not known to.
            if self.settle_spent >= SETTLE_BUDGET {
                return 0.0;
            }
            let along = most * k as f32 / looks as f32;
            let moved: Vec<[f32; 3]> = near.iter().map(|&i| [0, 1, 2].map(|a| pts[i][a] + way[a] * along)).collect();
            let field = self.signed_obstacle_distances(falling, &moved, size, 4.0 * stop);
            if near.iter().zip(field).any(|(&i, d)| d - radii[i] < -stop && d < now[i] - 0.5 * stop) {
                return most * (k - 1) as f32 / looks as f32;
            }
        }
        most
    }

    /// What stops the element `id`, by those of its points (and balls) given, beside it as it starts to tip, if something it does not stand on does: of
    /// that, the loose elements that do not stand without it, or have themselves just given way.
    /// `None`: what it stands on stops it, or the terrain.
    #[allow(clippy::too_many_arguments)]
    fn stopped_beside(&mut self, id: u32, falling: &Falling, stood: &[Node], gave_way: &BTreeSet<(u32, u32)>, (local, radii): &(Vec<[f32; 3]>, Vec<f32>), tf: PlacementTransform, pivot: [f32; 3], u: [f32; 2], span: f32, size: f32) -> Option<Vec<u32>> {
        let mut near = self.close_to(id, tf, falling, span);
        near.retain(|other| !stood.contains(&Node::Element(*other)));
        if near.is_empty() || !self.tips_without(falling, &near, local, radii, tf, pivot, u, span, size) {
            return None;
        }
        let by: Vec<u32> = near.iter().copied().filter(|&other| self.footing(other) == Some(Footing::Loose) && (gave_way.contains(&(other, id)) || !self.stands_without(other, id))).collect();
        // What is firm may stop it as well.
        let alone = by.len() == near.len() || (!by.is_empty() && self.tips_without(falling, &by, local, radii, tf, pivot, u, span, size));
        Some(if alone { by } else { Vec::new() })
    }

    /// The elements the element `id` at `tf` may touch, but what is `falling`, in order.
    fn close_to(&mut self, id: u32, tf: PlacementTransform, falling: &Falling, span: f32) -> Vec<u32> {
        let Some((lo, hi)) = self.find(id).cloned().and_then(|pl| self.local_box(&pl)).map(|(lo, hi)| super::shared::corners_box(tf, lo, hi)) else { return Vec::new() };
        let pad = 2.0 * STOP * span;
        let (lo, hi) = (lo.map(|v| v - pad), hi.map(|v| v + pad));
        let mut near = self.scene.solid_placed_overlapping(lo, hi);
        // Carved ones (a sawn limb among them) are solid in the SDF layer, not in the scene.
        near.extend(self.sdf_entries_near(lo, hi, Some(id)).iter().map(|e| e.placed.id));
        near.retain(|other| !falling.elements.contains(other));
        near.sort_unstable();
        near.dedup();
        near
    }

    /// Whether the element `id` slides (`slid`) if what does not stand without it is taken along, that stops it: a
    /// splinter in the way of the trunk it leans on. Then that falls with it.
    #[allow(clippy::too_many_arguments)]
    fn slides_with(&mut self, id: u32, falling: &mut Falling, pts: &[[f32; 3]], radii: &[f32], tf: PlacementTransform, u: [f32; 2], span: f32, size: f32) -> Option<[f32; 3]> {
        let near = self.close_to(id, tf, falling, span);
        let by: Vec<u32> = near.into_iter().filter(|&other| self.footing(other) == Some(Footing::Loose) && !self.stands_without(other, id)).collect();
        if by.is_empty() || self.settle_spent >= SETTLE_BUDGET {
            return None;
        }
        let mut with = falling.clone();
        by.into_iter().for_each(|other| self.falls_with(&mut with, other));
        let d = self.slid(&with, pts, radii, u, span, size)?;
        *falling = with;
        Some(d)
    }

    /// Those of `ids` within `far` of the element `id` at `tf`, but what is `falling` or it has `stood` on.
    fn near_among(&mut self, id: u32, tf: PlacementTransform, far: f32, ids: &BTreeSet<u32>, falling: &Falling, stood: &[Node]) -> Vec<u32> {
        let Some((lo, hi)) = self.find(id).cloned().and_then(|pl| self.local_box(&pl)).map(|(lo, hi)| super::shared::corners_box(tf, lo, hi)) else { return Vec::new() };
        let near = |other: &u32| self.world_box(*other).is_some_and(|(olo, ohi)| (0..3).all(|a| ohi[a] + far >= lo[a] && olo[a] - far <= hi[a]));
        ids.iter().copied().filter(|other| !falling.elements.contains(other) && !stood.contains(&Node::Element(*other)) && near(other)).collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn tips_without(&mut self, falling: &Falling, gone: &[u32], local: &[[f32; 3]], radii: &[f32], tf: PlacementTransform, pivot: [f32; 3], u: [f32; 2], span: f32, size: f32) -> bool {
        let mut without = falling.clone();
        without.elements.extend(gone);
        self.tip(&without, local, radii, tf, pivot, u, MIN_TIP_STEP, span, size).1 >= 0.5 * MIN_TIP_STEP
    }

    /// How far the element at `tf` has to go back, away from `u`, to have room to tip over `pivot` that way beside
    /// what stops it (`by`), as the feet of two halves are pushed apart: as far as it comes over that, turning until
    /// it lies. Along the ground, up a gentle rise if need be; less if it has not that much room; `None` if it
    /// has none, or needs none.
    #[allow(clippy::too_many_arguments)]
    fn gives_way(&mut self, falling: &Falling, by: &[u32], local: &[[f32; 3]], radii: &[f32], tf: PlacementTransform, pivot: [f32; 3], u: [f32; 2], most: f32, span: f32, size: f32) -> Option<[f32; 3]> {
        let mut without = falling.clone();
        without.elements.extend(by);
        // How far it turns until it lies, asked of a few of its points at a few angles at once: to a step's grain.
        const ANGLES: usize = 12;
        let few = local.len().div_ceil(GIVES_BY).max(1);
        let some: Vec<usize> = (0..local.len()).step_by(few).collect();
        let turned: Vec<[f32; 3]> = (0..=ANGLES)
            .flat_map(|k| {
                let at = tipped(tf, pivot, u, most * k as f32 / ANGLES as f32);
                some.iter().map(move |&i| at.local_to_world_point(local[i]))
            })
            .collect();
        let deep = self.signed_obstacle_distances(&without, &turned, size, 0.1 * span);
        let stop = STOP * span;
        let lands = |k: &usize| (0..some.len()).any(|j| { let d = deep[k * some.len() + j]; d - radii[some[j]] < -2.0 * stop && d < deep[j] - stop });
        let lies = most * (1..=ANGLES).find(lands).unwrap_or(ANGLES) as f32 / ANGLES as f32;
        let pts: Vec<[f32; 3]> = local.iter().map(|&p| tf.local_to_world_point(p)).collect();
        let reaches = |angle: f32| {
            let (s, c) = (math::sin(angle), math::cos(angle));
            pts.iter().zip(radii).map(|(p, r)| { let d = sub(*p, pivot); (d[0] * u[0] + d[2] * u[1]) * c + d[1] * s + r }).fold(f32::NEG_INFINITY, f32::most)
        };
        // How far off the nearest of them begins; no nearer than it reaches now.
        let mut begins = f32::INFINITY;
        for &other in by {
            let (Some(at), Some((theirs, r))) = (self.find(other).map(|p| p.transform()), self.balls_of(other)) else { continue };
            begins = theirs.iter().zip(&r).map(|(&p, r)| { let d = sub(at.local_to_world_point(p), pivot); d[0] * u[0] + d[2] * u[1] - r }).fold(begins, f32::least);
        }
        let far = (1..=16).map(|k| reaches(lies * k as f32 / 16.0)).fold(0.0, f32::most) - begins.most(reaches(0.0)) + 2.0 * stop;
        if far <= stop {
            return None;
        }
        for rise in [0.0, super::objects::SHOVE_CLIMB] {
            let way = [-u[0], rise, -u[1]];
            let went = self.free_along(falling, &pts, radii, way, far, span, size);
            if went >= 0.1 * far {
                return Some(way.map(|c| c * went));
            }
        }
        None
    }

    /// Whether the loose element `id` would stand where it is without the element `without`.
    fn stands_without(&mut self, id: u32, without: u32) -> bool {
        let (Some(tf), Some((local, radii)), Some(span)) = (self.find(id).map(|p| p.transform()), self.balls_of(id), self.physics_of(id).map(|p| p.world_span)) else { return true };
        let pts: Vec<[f32; 3]> = local.iter().map(|&p| tf.local_to_world_point(p)).collect();
        let mut stands = vec![false; pts.len()];
        for (on, touch) in self.touching(id, &pts, Some(&radii), STAND_TOLERANCE, STAND_TOLERANCE * span, LEVEL) {
            if self.borne_without(&on, &[id, without]) {
                stands.iter_mut().zip(touch).for_each(|(s, t)| *s |= t);
            }
        }
        let on: Vec<[f32; 2]> = pts.iter().zip(&stands).filter(|(_, s)| **s).map(|(p, _)| [p[0], p[2]]).collect();
        let (solid, com) = self.solid_and_com(id, &local);
        let over = self.load_over(id, &solid, tf, tf.local_to_world_point(com));
        !on.is_empty() && support::overhang(&on, over, 0.0).is_none()
    }

    /// Lets the element `id` fall, if it is loose, to where it comes to rest: down to what is beneath
    /// it, then over the edge its centre of mass overhangs (first the way `push` says, if given),
    /// until it stands; then onto water. It stands on what it touches that is borne without it
    /// (`borne_without`); what is not falls with it (`falls_with`). It rests on what it then touches, or
    /// is wedged in.
    fn fall(&mut self, id: u32, push: &mut Option<([f32; 2], Option<[f32; 3]>)>, gave_way: &mut BTreeSet<(u32, u32)>, shown: &mut Vec<Shown>, guard: Option<Guard<'_>>) -> Result<Fell, String> {
        let _span = tracing::info_span!("fall").entered();
        if self.footing(id) != Some(Footing::Loose) {
            return Ok(Fell::NOT);
        }
        let Some(before) = self.find(id).cloned() else { return Ok(Fell::NOT) };
        let (Some(phys), Some(scene)) = (self.physics_of(id), self.runtime.local_scene_of(id).cloned()) else { return Ok(Fell::NOT) };
        // A piece that moves takes the terrain's carves into it along.
        let taken = self.with_carves_taken(&before);
        if taken != before {
            self.restore_placed(taken);
        }
        let start = before.transform();
        let span = phys.world_span.most(1e-4);
        let size = span.clamp(SMALLEST, LARGEST);
        let cells = self.cells_of(id);
        // Its body as balls on its surface (its carving, too); else its meshes' points.
        let (mut local, mut radii) = match &cells {
            Some(c) if !c.solid.is_empty() => c.body(),
            _ => {
                let pts = solid_points(&scene, PlacementTransform::with_rot([0.0; 3], [0.0, 0.0, 0.0, 1.0], 1.0));
                let n = pts.len();
                (pts, vec![0.0; n])
            }
        };
        if local.is_empty() {
            return Ok(Fell::NOT);
        }
        let (solid, mut com_local) = self.solid_and_com(id, &local);
        let mut falling = Falling::default();
        self.falls_with(&mut falling, id);
        // What is fastened to it is of its body as it falls: it comes to lie on that, too.
        let tied: Vec<u32> = self.graph.tied_to(id).into_iter().filter(|e| falling.elements.contains(e)).collect();
        self.with_tied(&tied, start, phys.world_mass_kg, &mut local, &mut radii, &mut com_local);
        // Fixed to what stands without it, it hangs there.
        if self.graph.fastened_to(id).iter().any(|on| self.borne_without(on, &falling.elements)) {
            return Ok(Fell::NOT);
        }
        // Nor does it fall by itself, but what it is fastened to does, and it with that.
        let body = self.bears_it(id);
        if body != id {
            if self.find(id) != Some(&before) {
                self.restore_placed(before);
            }
            self.pending.unsteady.insert(body);
            return Ok(Fell::NOT);
        }
        let (mut tf, mut pivot) = (start, None);
        // Keep the actual drops, slides and turns. A straight line between
        // the start and the end misses a crown swinging through a reserve.
        let mut path = Vec::new();
        let mut slides = 0;
        // What it stands on as it falls, and is held between.
        let (mut stood, mut wedged) = (Vec::new(), Vec::new());
        let mut rests = false;
        for _ in 0..8 {
            if self.settle_spent >= SETTLE_BUDGET {
                break;
            }
            path.push((tf, 0.0));
            // Broken at a known edge, it first tips over that edge.
            if let Some((u, Some(edge))) = *push {
                *push = None;
                let (next, angle, ..) = self.tip(&falling, &local, &radii, tf, edge, u, MAX_TIP, span, size);
                if angle >= 0.5 * MIN_TIP_STEP {
                    trace_turn(&mut path, tf, edge, u, angle, span);
                    pivot.get_or_insert(edge);
                    tf = next;
                }
                continue;
            }
            let pts: Vec<[f32; 3]> = local.iter().map(|&p| tf.local_to_world_point(p)).collect();
            let mut stands = vec![false; pts.len()];
            stood.clear();
            for (on, touch) in self.touching(id, &pts, Some(&radii), STAND_TOLERANCE, STAND_TOLERANCE * span, LEVEL) {
                if self.borne_without(&on, &falling.elements) {
                    stands.iter_mut().zip(touch).for_each(|(s, t)| *s |= t);
                    stood.push(on);
                } else if let Node::Element(with) = on {
                    self.falls_with(&mut falling, with);
                }
            }
            let stand: Vec<[f32; 3]> = pts.iter().zip(&stands).filter(|(_, t)| **t).map(|(p, _)| *p).collect();
            if stand.is_empty() {
                let dy = self.drop_distance(&falling, &pts, &radii, span, size);
                if dy <= 1e-5 {
                    // Out of budget, it did not drop for want of asking, not for being snagged: it
                    // goes on later.
                    if self.settle_spent >= SETTLE_BUDGET {
                        break;
                    }
                    let delta = self.slide_off_snag(&falling, &pts, &radii, false, span, size);
                    if let Some(delta) = delta {
                        tf.pos = [tf.pos[0] + delta[0], tf.pos[1] + delta[1], tf.pos[2] + delta[2]];
                        continue;
                    }
                    if self.settle_spent >= SETTLE_BUDGET {
                        break;
                    }
                    // Held between faces too steep to lie on.
                    let between = self.touching(id, &pts, Some(&radii), STAND_TOLERANCE, STAND_TOLERANCE * span, 0.0);
                    wedged = between.into_keys().filter(|on| self.borne_without(on, &falling.elements)).collect();
                    rests = true;
                    break;
                }
                tf.pos[1] -= dy;
                continue;
            }
            let com = tf.local_to_world_point(com_local);
            let xz: Vec<[f32; 2]> = stand.iter().map(|p| [p[0], p[2]]).collect();
            let pushed = push.take().map(|(u, _)| u);
            let tip = match pushed {
                Some(u) => {
                    let far = (0..xz.len()).max_by(|&a, &b| (xz[a][0] * u[0] + xz[a][1] * u[1]).total_cmp(&(xz[b][0] * u[0] + xz[b][1] * u[1]))).unwrap_or(0);
                    Some((u, far))
                }
                None => support::overhang(&xz, self.load_over(id, &solid, tf, com), 0.0),
            };
            let Some((u, k)) = tip else {
                rests = true;
                break;
            };
            // No further than to where its mass hangs under what it turns about: hooked over a lip by its
            // own cut, it swung past that and back without end.
            let r = sub(com, stand[k]);
            let hung = std::f32::consts::PI - math::atan2(r[0] * u[0] + r[2] * u[1], r[1]);
            if hung < 0.5 * MIN_TIP_STEP {
                // Hooked over it, if that holds it: only grazing it, it goes down past it.
                let dy = self.drop_distance(&falling, &pts, &radii, span, size);
                if dy > 2.0 * STOP * span {
                    tf.pos[1] -= dy;
                    continue;
                }
                if self.settle_spent >= SETTLE_BUDGET {
                    break;
                }
                rests = true;
                break;
            }
            // What has just given way for it makes room for the one of them: it gives way for the other.
            let has_given = |to: &BTreeSet<(u32, u32)>| to.range((id, 0)..=(id, u32::MAX)).next().is_some();
            let made_room = if pushed.is_some() || has_given(gave_way) { Vec::new() } else { let for_it = gave_way.iter().filter(|g| g.1 == id).map(|g| g.0).collect(); self.near_among(id, tf, phys.world_span, &for_it, &falling, &stood) };
            if !made_room.is_empty()
                && let Some(d) = self.gives_way(&falling, &made_room, &local, &radii, tf, stand[k], u, MAX_TIP.least(hung), span, size)
            {
                if self.settle_spent >= SETTLE_BUDGET {
                    break;
                }
                gave_way.extend(made_room.iter().map(|&for_it| (id, for_it)));
                tf.pos = [0, 1, 2].map(|a| tf.pos[a] + d[a]);
                continue;
            }
            let (next, angle, leans, stopped) = self.tip(&falling, &local, &radii, tf, stand[k], u, MAX_TIP.least(hung), span, size);
            if angle < 0.5 * MIN_TIP_STEP {
                // Out of budget, it did not turn for want of asking, not for meeting a face: it goes
                // on later. (Taken for meeting one, it slid as well, two more askings of its whole
                // body past the budget: 22,986 points in one action of the carved bridge's session,
                // 2026-12-13.)
                if self.settle_spent >= SETTLE_BUDGET {
                    break;
                }
                // Its mass over the edge, but stopped as it starts to turn (leaning on the face
                // below the edge, as a log hung over a wall's top): it slides off the way it
                // overhangs, if nothing is in its way, and drops.
                if slides < MAX_SLIDES {
                    // But not towards what is beside it: that would put it over it (the one half of a bench over
                    // the other; hand test, G90).
                    let by_these: (Vec<_>, Vec<_>) = stopped.iter().map(|&i| (local[i], radii[i])).unzip();
                    let d = match self.stopped_beside(id, &falling, &stood, gave_way, &by_these, tf, stand[k], u, span, size) {
                        _ if self.settle_spent >= SETTLE_BUDGET => break,
                        None => self.slid(&falling, &pts, &radii, u, span, size).or_else(|| self.slides_with(id, &mut falling, &pts, &radii, tf, u, span, size)),
                        // It leans on what is firm, if its weight is between that and what it stands on.
                        Some(by) if by.is_empty() => if leans < r[0] * u[0] + r[2] * u[1] { self.slid(&falling, &pts, &radii, u, span, size) } else { None },
                        // Up against something that would fall but for it, it is held by nothing: it gives way
                        // backwards (the halves of a trunk sawn over a ditch), or takes it along.
                        Some(by) => {
                            // Once: come back there, it would go to and fro without end.
                            let d = if has_given(gave_way) { None } else { self.gives_way(&falling, &by, &local, &radii, tf, stand[k], u, MAX_TIP.least(hung), span, size) };
                            if self.settle_spent >= SETTLE_BUDGET {
                                break;
                            }
                            gave_way.extend(by.iter().map(|&for_it| (id, for_it)));
                            if d.is_none() {
                                by.into_iter().for_each(|other| self.falls_with(&mut falling, other));
                                continue;
                            }
                            d
                        }
                    };
                    if let Some(d) = d {
                        slides += 1;
                        tf.pos = [0, 1, 2].map(|a| tf.pos[a] + d[a]);
                        continue;
                    }
                }
                // Nor is it known that nothing gives way, if the budget ran out over asking.
                if self.settle_spent >= SETTLE_BUDGET {
                    break;
                }
                // It may go another way than it was pushed.
                if pushed.is_some() {
                    continue;
                }
                // Leaning, it has its weight between what it stands on and what it leans on. Against one steep
                // face only, no farther out than its middle, it is held by nothing, and slips off (a house on a
                // deck tipped on its side; hand test, G96).
                if slides < MAX_SLIDES && leans < r[0] * u[0] + r[2] * u[1] {
                    let delta = self.slide_off_snag(&falling, &pts, &radii, true, span, size);
                    if let Some(delta) = delta {
                        slides += 1;
                        tf.pos = [0, 1, 2].map(|a| tf.pos[a] + delta[a]);
                        continue;
                    }
                    if self.settle_spent >= SETTLE_BUDGET {
                        break;
                    }
                }
                rests = true;
                break;
            }
            trace_turn(&mut path, tf, stand[k], u, angle, span);
            pivot.get_or_insert(stand[k]);
            tf = next;
        }
        if tf == start {
            if self.find(id) != Some(&before) {
                self.restore_placed(before);
            }
            if rests && self.graph.supports_of(id).is_empty() {
                wedged.append(&mut stood);
            }
            for on in wedged {
                self.relate(Relation::rests_on(id, on));
            }
            return Ok(Fell { moved: false, rests });
        }
        self.may_be_undermined(id, guard)?;
        self.shaken(id);
        let mut after = self.find(id).cloned().unwrap_or(before.clone());
        after.set_transform(tf);
        self.restore_placed(after);
        let _ = self.settle_buoyancy_for(id, 0.0);
        let fixed: Vec<Relation> = self.graph.into_node(&Node::Element(id)).filter(|r| r.kind == Kind::AttachedTo || self.graph.mounts(r.kind)).collect();
        self.unrelate_moved(id);
        // What it came to lie on is asked how it stands with it.
        for on in self.settle_relations(id).into_iter().filter_map(Node::element) {
            self.pending.mend.insert(on);
            self.pending.unsteady.insert(on);
        }
        // Standing by the reach of a fall, it does too, where it does not touch as closely as it lies.
        if rests && self.graph.supports_of(id).is_empty() && !self.floating.contains_key(&id) {
            wedged.extend(stood.iter().cloned());
        }
        for on in wedged {
            self.relate(Relation::rests_on(id, on));
        }
        let after = self.find(id).cloned().unwrap_or(before.clone());
        // A plot or a stake can be added between undo and redo. Retain the
        // motion even when this change needed no permission at the time.
        path.extend([(tf, 0.0), (after.transform(), 0.0)]);
        let with: Vec<u32> = falling.elements.iter().copied().filter(|&e| e != id).collect();
        let to = after.transform();
        shown.push(Shown { id, with: None, from: start, to, pivot });
        self.fell(before, after, &path, guard)?;
        self.bring_down(id, start, to, &with, &path, pivot, fixed, shown, guard)?;
        // What is fastened to it is there now, and it lies on that.
        if !tied.is_empty() && self.settle_relations(id).is_empty() && rests && !self.floating.contains_key(&id) {
            for on in stood {
                self.relate(Relation::rests_on(id, on));
            }
        }
        // It goes on from where it has come to.
        if !rests {
            self.pending.unsteady.insert(id);
        }
        Ok(Fell { moved: true, rests })
    }

    /// Whether the element `id` may be let fall by what `guard` guards against: digging under what
    /// someone else owns.
    fn may_be_undermined(&self, id: u32, guard: Option<Guard<'_>>) -> Result<(), String> {
        match guard.filter(|g| g.excavation).and_then(|g| self.protected_owner(id, g.who)) {
            Some(owner) => Err(format!("would remove support from {owner}'s {}", self.element_name(id))),
            None => Ok(()),
        }
    }

    /// Writes down that an element went from `before` to `after` along `path`, if it may.
    fn fell(&mut self, before: PlacedElement, after: PlacedElement, path: &[(PlacementTransform, f32)], guard: Option<Guard<'_>>) -> Result<(), String> {
        let (lo, hi) = self.local_box(&before).or_else(|| self.physics_of(before.id).map(|p| (p.local_lo, p.local_hi))).unwrap_or_default();
        let mut sweeps = Vec::with_capacity(path.len().saturating_sub(1));
        for pair in path.windows(2) {
            let (a, b) = (super::shared::corners_box(pair[0].0, lo, hi), super::shared::corners_box(pair[1].0, lo, hi));
            let pad = pair[0].1.most(pair[1].1);
            let sweep = ([0, 1, 2].map(|k| a.0[k].least(b.0[k]) - pad), [0, 1, 2].map(|k| a.1[k].most(b.1[k]) + pad));
            if let Some(g) = guard.filter(|g| g.boundaries)
                && let Some(why) = self.fall_refused(g.who, g.size, sweep)
            {
                return Err(format!("{} would fall into another's plot: {why}", self.element_name(before.id)));
            }
            sweeps.push(sweep);
        }
        self.history.push(WorldAction::Fell { before, after, sweeps });
        Ok(())
    }

    /// What fell `with` the element `host` as it went from `start` to `end` along `path`: each as if it
    /// were one with it. What is fastened to another of them, or to `host`, stays exactly where it is on that (`fixed`:
    /// what fastened to `host`, that it moved has ended). If something is in the way of another there (the ground the
    /// bough it lay on now lies on), it comes out beside or above that, else it lands on top. Then it falls by itself.
    #[allow(clippy::too_many_arguments)]
    fn bring_down(&mut self, host: u32, start: PlacementTransform, end: PlacementTransform, with: &[u32], path: &[(PlacementTransform, f32)], pivot: Option<[f32; 3]>, mut fixed: Vec<Relation>, shown: &mut Vec<Shown>, guard: Option<Guard<'_>>) -> Result<(), String> {
        for &id in with {
            fixed.extend(self.graph.into_node(&Node::Element(id)).filter(|r| r.kind == Kind::AttachedTo || self.graph.mounts(r.kind)));
        }
        // How each has moved; what one is fastened to before it, and all that is first of what lay about there.
        let mut moved = BTreeMap::from([(host, (start, end))]);
        let on = |id: u32| fixed.iter().find(|r| r.from == Node::Element(id)).and_then(|r| r.to.clone().element()).filter(|to| *to == host || with.contains(to));
        let mut order: Vec<u32> = Vec::new();
        for root in std::iter::once(host).chain(with.iter().copied().filter(|&id| on(id).is_none())) {
            let mut next = vec![root];
            while let Some(id) = next.pop() {
                if id != host {
                    order.push(id);
                }
                next.extend(with.iter().rev().copied().filter(|&e| on(e) == Some(id)));
            }
        }
        for (k, &id) in order.iter().enumerate() {
            let Some(before) = self.find(id).cloned() else { continue };
            self.may_be_undermined(id, guard)?;
            let was = before.transform();
            let going = |from: PlacementTransform, to: PlacementTransform| {
                let turn = quat_normalize(quat_mul(to.rot, quat_conj(from.rot)));
                let arm = quat_rotate(turn, sub(was.pos, from.pos));
                PlacementTransform::with_rot([0, 1, 2].map(|a| to.pos[a] + arm[a]), quat_normalize(quat_mul(turn, was.rot)), was.scale)
            };
            let goal = going(start, end);
            let tied = on(id).and_then(|to| moved.get(&to)).map(|&(from, to)| going(from, to));
            // Those that come after it are not there yet.
            let there = tied.or_else(|| self.place_among(id, goal, &order[k + 1..]).ok()).or_else(|| {
                let mut there = before.clone();
                there.set_transform(goal);
                let (lo, _) = self.placed_box(&there)?;
                let (_, top) = self.world_box(host)?;
                let over = PlacementTransform { pos: [goal.pos[0], goal.pos[1] + (top[1] - lo[1]).most(0.0), goal.pos[2]], ..goal };
                self.place_among(id, over, &order[k + 1..]).ok()
            });
            let tf = there.unwrap_or(was);
            moved.insert(id, (was, tf));
            self.shaken(id);
            let taken = self.with_carves_taken(&before);
            let after = { let mut a = taken; a.set_transform(tf); a };
            self.restore_placed(after);
            let _ = self.settle_buoyancy_for(id, 0.0);
            self.pending.mend.insert(id);
            self.pending.unsteady.insert(id);
            if tf != goal {
                self.unrelate_moved(id);
            }
            if tied.is_some() {
                for r in fixed.iter().filter(|r| r.from == Node::Element(id)) {
                    self.relate(r.clone());
                }
            }
            self.settle_relations(id);
            let after = self.find(id).cloned().unwrap_or(before.clone());
            let way: Vec<_> = path.iter().map(|&(p, pad)| (going(start, p), pad)).chain([(after.transform(), 0.0)]).collect();
            shown.push(Shown { id, with: Some(host), from: was, to: after.transform(), pivot });
            self.fell(before, after, &way, guard)?;
        }
        Ok(())
    }

    /// What the action shook settles: mended, come apart, fallen (see the module).
    pub(super) fn settle_support(&mut self, guard: Option<Guard<'_>>) -> Result<Settled, String> {
        let _span = tracing::info_span!("support").entered();
        let mut settled = Settled::default();
        let mut shown = Vec::new();
        // Unprotected work can continue on another frame. For protected
        // work check every continuation under the initiating actor, before
        // publishing falls or receipts. Never approve a partial simulation.
        let mut total = 0;
        for _ in 0..MAX_GUARDED_PASSES {
            let result = self.settle_pass(&mut settled, &mut shown, guard);
            total += self.settle_spent;
            self.settle_spent = total;
            self.alone.clear();
            result?;
            if guard.is_none() || self.unsettled.is_none() {
                self.show_falls(shown);
                return Ok(settled);
            }
        }
        Err(INCOMPLETE.into())
    }

    fn settle_pass(&mut self, settled: &mut Settled, shown: &mut Vec<Shown>, guard: Option<Guard<'_>>) -> Result<(), String> {
        let (mut falls, mut splits) = (0usize, 0usize);
        // What an earlier action left unsettled settles first.
        let (mut fallen, mut gave_way) = (BTreeMap::new(), BTreeSet::new());
        if let Some(left) = self.unsettled.take() {
            (fallen, gave_way) = (left.fallen, left.gave_way);
            let p = &mut self.pending;
            p.reshaped.extend(left.reshaped);
            p.mend.extend(left.mend);
            p.unsteady.extend(left.unsteady);
            p.roots.extend(left.roots);
            for (id, push) in left.pushed {
                p.pushed.entry(id).or_insert(push);
            }
        }
        self.settle_spent = 0;
        'rounds: for _ in 0..MAX_ROUNDS {
            let pending = std::mem::take(&mut self.pending);
            let mut changed = false;
            let mut unsteady = pending.unsteady.clone();
            // Rooted by its shape, but its roots dug round or carved away: it is loose now.
            for &id in pending.roots.iter().chain(&pending.reshaped) {
                if self.footing(id) == Some(Footing::Rooted) && !self.roots_hold(id) {
                    self.relate(Relation::uprooted(id));
                    self.comes_off(id);
                    unsteady.insert(id);
                    self.settle_relations(id);
                    changed = true;
                }
            }
            // Its socket carved away, what was fitted in it is loose.
            for &id in &pending.reshaped {
                self.loosen_broken(id);
            }
            // What was carved rests on what it now touches too, not only what rests on it.
            // Held between steep faces, it lies on none: while it still touches those that held it, it is
            // asked whether they do.
            let mut held: BTreeMap<u32, Vec<Node>> = BTreeMap::new();
            let mut left: BTreeMap<u32, Vec<Node>> = BTreeMap::new();
            for &id in pending.mend.iter().chain(&pending.reshaped) {
                if self.footing(id) == Some(Footing::Floating) {
                    self.settle_relations(id);
                }
                if self.find(id).is_some() && self.footing(id) == Some(Footing::Loose) {
                    if self.comes_off(id) {
                        unsteady.insert(id);
                        changed = true;
                    }
                    let was = self.graph.supports_of(id);
                    let on = self.settle_relations(id);
                    let lost: Vec<Node> = was.into_iter().filter(|n| !on.contains(n)).collect();
                    let steep = self.steep_of(id, &lost);
                    if !lost.is_empty() {
                        left.insert(id, lost);
                        unsteady.insert(id);
                    }
                    if !steep.is_empty() {
                        for on in &steep {
                            self.relate(Relation::rests_on(id, on.clone()));
                        }
                        held.insert(id, steep);
                    }
                }
            }
            let mut pushed = pending.pushed.clone();
            for &id in &pending.reshaped {
                if guard.is_some() && splits >= MAX_SPLITS {
                    return Err(INCOMPLETE.into());
                }
                if splits >= MAX_SPLITS || self.find(id).is_none() {
                    continue;
                }
                let (parting, broke) = match self.parting(id) {
                    Some(p) => (Some(p), None),
                    None => match self.breaking(id) {
                        Some((p, u, edge)) => (Some(Parting::Plane(p)), Some((u, Some(edge)))),
                        None => (None, None),
                    },
                };
                let Some(parting) = parting else { continue };
                if let Some((rest, part)) = self.split(id, parting, settled) {
                    splits += 1;
                    changed = true;
                    self.pending.roots.extend([rest, part]);
                    if broke.is_none() {
                        // Come apart, the rest may still be in more parts.
                        self.pending.reshaped.insert(rest);
                    }
                    unsteady.extend([rest, part]);
                    unsteady.remove(&id);
                    // Broken there, what is above goes over; pushed, all that came of it does (hand test,
                    // G42: a bough that came away first took the push, and the tree stood on its stump).
                    if let Some(p) = pushed.remove(&id) {
                        pushed.extend([(rest, p), (part, p)]);
                    }
                    if let Some(p) = broke {
                        pushed.insert(part, p);
                    }
                }
            }
            let grounded = self.grounded();
            let mut movers: Vec<u32> = self.placed.iter().map(|p| p.id).filter(|id| (!grounded.contains(id) && self.footing(*id) == Some(Footing::Loose)) || unsteady.contains(id) || pushed.contains_key(id)).collect();
            if guard.is_some() && movers.iter().any(|id| fallen.get(id).is_some_and(|&n| n >= MOST_FALLS_OF_ONE)) {
                return Err(INCOMPLETE.into());
            }
            movers.retain(|id| fallen.get(id).is_none_or(|&n| n < MOST_FALLS_OF_ONE));
            let height = |w: &World, id: u32| w.find(id).zip(w.physics_of(id)).map_or(0.0, |(pl, p)| pl.transform().local_to_world_point(p.local_center)[1]);
            let low = |w: &World, id: u32| w.world_box(id).map_or(0.0, |(lo, _)| lo[1]);
            movers.sort_by(|&a, &b| low(self, a).total_cmp(&low(self, b)).then(a.cmp(&b)));
            for (k, &id) in movers.iter().enumerate() {
                if guard.is_some() && falls >= self.fall_limit {
                    return Err(INCOMPLETE.into());
                }
                // Out of budget, or enough has fallen: what has not yet, and what this round noted, is
                // left for later, as it is.
                if falls >= self.fall_limit || self.settle_spent >= SETTLE_BUDGET {
                    let mut left = std::mem::take(&mut self.pending);
                    left.mend.extend(held.keys());
                    for &rest in &movers[k..] {
                        left.unsteady.insert(rest);
                        if let Some(p) = pushed.get(&rest) {
                            left.pushed.insert(rest, *p);
                        }
                    }
                    self.unsettled = Some(left);
                    break;
                }
                // Held up by nothing that reaches the ground (resting only on each other, say), it
                // rests on what it touches now, which may be the ground after all.
                if !grounded.contains(&id) && self.footing(id) == Some(Footing::Loose) {
                    self.settle_relations(id);
                }
                // A push is given once: a fall that used it, and goes on later (out of budget), goes
                // on as it then stands. (Given again, a felled tree tipped on over its crown into
                // the pond, and stood on it; played by hand, 2026-11-28.)
                let mut push = pushed.get(&id).copied();
                for on in held.remove(&id).into_iter().flatten() {
                    self.unrelate(&Relation::rests_on(id, on));
                }
                let high = height(self, id);
                let Fell { moved: fell, rests } = self.fall(id, &mut push, &mut gave_way, shown, guard)?;
                // Out of budget before it fell, it would ask the same again: that counts too. Coming down,
                // it comes to the bottom some time, however slowly; stopped by the budget on its way,
                // any way down will do.
                let least = if rests { STOP } else { 1e-2 * STOP } * self.physics_of(id).map_or(0.0, |p| p.world_span);
                if if fell { height(self, id) > high - least } else { !rests } {
                    *fallen.entry(id).or_insert(0) += 1;
                }
                match push {
                    Some(p) => pushed.insert(id, p),
                    None => pushed.remove(&id),
                };
                // Where it was, but no longer on what it was on: what rests on it may have been borne
                // by that, through it.
                if !fell && let Some(lost) = left.remove(&id) {
                    let on = self.graph.supports_of(id);
                    let above: Vec<u32> = self.graph.to_node(Kind::RestsOn, &Node::Element(id)).filter_map(|r| r.from.element()).collect();
                    if !above.is_empty() && lost.iter().any(|n| !on.contains(n)) {
                        *fallen.entry(id).or_insert(0) += 1;
                        self.pending.unsteady.extend(above);
                    }
                }
                if fell {
                    falls += 1;
                    changed = true;
                    if !settled.fell.contains(&id) {
                        settled.fell.push(id);
                    }
                }
                // Out of budget, what has not yet fallen goes on later, and this one if it is not at rest.
                if self.settle_spent >= SETTLE_BUDGET {
                    let mut left = std::mem::take(&mut self.pending);
                    left.mend.extend(held.keys());
                    for &rest in &movers[k + usize::from(rests)..] {
                        left.unsteady.insert(rest);
                        if let Some(p) = pushed.get(&rest) {
                            left.pushed.insert(rest, *p);
                        }
                    }
                    self.unsettled = left.any().then_some(left);
                    break 'rounds;
                }
            }
            if self.unsettled.is_some() {
                break;
            }
            let more = !self.pending.reshaped.is_empty() || !self.pending.mend.is_empty() || !self.pending.unsteady.is_empty() || !self.pending.roots.is_empty();
            if !changed && !more {
                break;
            }
            if falls >= self.fall_limit || self.settle_spent >= SETTLE_BUDGET {
                break;
            }
        }
        if guard.is_some() && self.unsettled.is_none() && self.pending.any() {
            return Err(INCOMPLETE.into());
        }
        // Out of rounds, what the last one noted is settled further too.
        if self.unsettled.is_none() && self.pending.any() {
            self.unsettled = Some(std::mem::take(&mut self.pending));
        }
        if let Some(left) = &mut self.unsettled {
            (left.fallen, left.gave_way) = (fallen, gave_way);
        }
        self.pending = Pending::default();
        Ok(())
    }

    /// Shows each fall from where it began (its first) to where it ended (its last); the element is
    /// already there.
    fn show_falls(&mut self, shown: Vec<Shown>) {
        let mut merged: Vec<Shown> = Vec::new();
        for s in shown {
            match merged.iter_mut().find(|m| m.id == s.id) {
                Some(m) => m.to = s.to,
                None => merged.push(s),
            }
        }
        let mut stale = Vec::new();
        for s in merged {
            // A piece split by a component mask has its geometry in the SDF (not its unmasked
            // parent mesh), so leave it committed at its resting place rather than flashing the
            // parent's uncarved mesh during easing.
            if self.graph.parent_of(s.id).is_some_and(|(_, d)| d == Data::Split) {
                continue;
            }
            // What goes with something is there when that is.
            let its = s.with.and_then(|host| self.falling.iter().rev().find(|f| f.id == host)).map(|f| f.duration);
            let duration = its.unwrap_or_else(|| fall_time(s.from, s.to, s.pivot.is_some()));
            let fall = FallingElement {
                id: s.id,
                from_pos: s.from.pos,
                from_rot: s.from.rot,
                to_pos: s.to.pos,
                to_rot: s.to.rot,
                scale: s.to.scale,
                elapsed: 0.0,
                duration,
                pivot: s.pivot,
                with: s.with,
            };
            self.falling.push(fall);
            self.changes.falls.push(fall);
            // Shown from where it began, as its meshes (a carved piece too: its SDF is back where
            // it lands).
            if let Some(bounds) = self.find(s.id).and_then(|pl| self.sdf_bounds_of(pl)) {
                stale.push((s.to, bounds));
            }
            self.show_solid_at(s.id, s.from);
        }
        if !stale.is_empty() {
            self.commit(Invalidation::Some { edits: Vec::new(), bounds: stale, water: None });
        }
    }

    /// The falls being shown, put where they end before settling goes on (`Action::Settle`), as before
    /// any action; `carry_on_falls` shows them on. With the layers made for a window before.
    pub(super) fn lay_down_falls(&mut self) -> (Vec<FallingElement>, usize) {
        let was = (self.falling.clone(), self.changes.layers.len());
        self.finish_all_falls(None);
        was
    }

    /// The falls shown before settling went on (`lay_down_falls`) shown on from where they were, to
    /// where they now end: it is one fall, however many actions it took to work out (played by hand,
    /// 2026-12-24: a felled oak lay on the ground at once). Only shown: nothing kept changes.
    pub(super) fn carry_on_falls(&mut self, (was, layers): (Vec<FallingElement>, usize)) {
        if was.is_empty() {
            return;
        }
        let ids: Vec<u32> = was.iter().map(|f| f.id).filter(|&id| self.find(id).is_some() && !self.is_held(id)).collect();
        // Their layers are as they were made where each fall began: laid down is not told, and what
        // settling made of one again is told once, below.
        let mut made: BTreeMap<u32, usize> = BTreeMap::new();
        let mut k = 0;
        self.changes.layers.retain(|l| {
            k += 1;
            match l {
                LayerChange::Spawn { owner, .. } if k > layers && ids.contains(owner) => {
                    *made.entry(*owner).or_insert(0) += 1;
                    false
                }
                _ => true,
            }
        });
        for old in was.into_iter().filter(|f| ids.contains(&f.id)) {
            let Some(to) = self.find(old.id).map(|pl| pl.transform()) else { continue };
            let now = self.falling.iter().position(|f| f.id == old.id);
            let from = PlacementTransform::with_rot(old.from_pos, old.from_rot, old.scale);
            let mut fall = FallingElement { to_pos: to.pos, to_rot: to.rot, ..old };
            if let Some(k) = now {
                fall.pivot = old.pivot.or(self.falling[k].pivot);
                fall.duration = fall_time(from, to, fall.pivot.is_some());
            }
            if let Some(host) = old.with.and_then(|host| self.falling.iter().find(|f| f.id == host)) {
                fall.duration = host.duration;
            }
            match now {
                Some(k) => {
                    self.falling[k] = fall;
                    if let Some(told) = self.changes.falls.iter_mut().rev().find(|f| f.id == old.id) {
                        *told = fall;
                    }
                }
                None => self.falling.push(fall),
            }
            if made.get(&old.id).is_some_and(|&n| n > 1) {
                self.show_solid_at(old.id, from);
            }
            let shown = fall.sample();
            if self.runtime.relocate_fast(old.id, shown, &mut self.scene) {
                self.changes.layers.push(LayerChange::Moved { owner: old.id, from, to: shown, ticked: false });
            }
        }
    }
}

/// How long a fall is shown for.
fn fall_time(from: PlacementTransform, to: PlacementTransform, tips: bool) -> f32 {
    0.25 + (2.0 * (from.pos[1] - to.pos[1]).abs() / 9.81).sqrt() + if tips { 0.35 } else { 0.0 }
}
