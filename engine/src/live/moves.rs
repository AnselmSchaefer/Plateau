//! One way things move (`WORLD_PLAN.md`, phase P): every solid that moves goes through
//! `World::move_solid`, whoever asks: a script's `SetTransform` of a solid (an area's raft, an
//! element's part), a boat paddled (`Steer`), and what rides on either.
//!
//! - **Swept, stopped at first contact.** A move goes from where the solid is toward where it is
//!   asked, a step at a time, each step as long as what is nearest allows (the distances of the
//!   terrain without water, every SDF element, every placed element's exact solid, every solid of
//!   an area's own scene, and a body in the way), and stops where a point of it would go into
//!   something: a script asks, the engine decides. It never goes further in one move than its own
//!   size, nor turns more than `MOST_TURN`.
//! - **What rests on it goes with it.** A body standing on it, and the elements resting on it alone
//!   (`rests_on`, followed through the graph: a log on a boat, a crate on the log), each moved as it
//!   moved and swept in its turn. What is blocked is left where it was stopped, and falls as
//!   anything does (`falls`); what rests on it and on something else is asked again where it is.
//! - **A body in the way** is pushed along, if it has room where it would go, or the mover stops.
//! - **Scripts on the world's clock.** Areas' and elements' `tick` is run by the world at `TICK_HZ`,
//!   at most `TICKS_PER_FRAME` a frame (a long frame slows the world rather than leaping it), with
//!   the world's time. What a script asks of a solid within its band about where it rests (bobbing,
//!   rocking: `within_band`) is only shown; beyond it, it is a move, asked of `World::apply` as an
//!   `Action::Move` and so logged, and a log replays it bit for bit without the script. Where a
//!   moved area object rests is saved (`object` records).
//!
//! Only IEEE arithmetic and `math`: the same move on every machine.

use std::collections::{BTreeMap, BTreeSet};
use crate::math::Exact;

use serde::{Deserialize, Serialize};

use super::action::{Actor, Outcome, Summary};
use super::{Footing, World};
use crate::body::{Body, RADIUS, STEP};
use crate::compose::{PlacementTransform, quat_conj, quat_mul, quat_normalize, quat_rotate};
use crate::graph::{Node, Relation};
use crate::scene::{Applied, BASE_OWNER};
use crate::{Instance, LARGEST, PlayerState, SMALLEST, math};

/// How often the world runs its scripts, a second.
pub const TICK_HZ: f32 = 60.0;
/// The most ticks a frame runs: past it, the world runs slower than the clock.
pub const TICKS_PER_FRAME: u32 = 4;
/// The most a move turns a solid, in radians.
pub const MOST_TURN: f32 = 0.5;
/// A move stops this share of the solid's size short of what it meets.
const STOP: f32 = 0.01;
/// The most points a moving solid is asked about by.
const MOVE_POINTS: usize = 768;
/// The most steps one move is swept in.
const MOST_STEPS: usize = 48;
/// Band about where a solid rests within which a script's asking is only shown, as shares of its
/// size: across, up and down, and turned (radians).
const BAND_ACROSS: f32 = 0.005;
const BAND_UP: f32 = 0.05;
const BAND_TURN: f32 = 0.05;

/// What moves: a placed element, or a solid object of a scene (an area's, or an element's part),
/// by its owner and id.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Mover {
    Element(u32),
    Object { owner: u32, id: u32 },
}

impl Mover {
    /// The graph's node for it: an area's object is a node of its own; an element's part is the
    /// element's.
    pub fn node(self) -> Node {
        match self {
            Mover::Element(id) => Node::Element(id),
            Mover::Object { owner, id } if crate::scene::is_area_owner(owner) => Node::Object(owner, id),
            Mover::Object { owner, .. } => Node::Element(owner),
        }
    }
}

/// Where a solid is: its place, how it is turned, and how large (along each of its own axes).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pose {
    pub pos: [f32; 3],
    pub rot: [f32; 4],
    pub scale: [f32; 3],
}

impl Pose {
    pub fn of_transform(tf: PlacementTransform) -> Pose {
        Pose { pos: tf.pos, rot: tf.rot, scale: [tf.scale; 3] }
    }

    pub fn of_instance(i: &Instance) -> Pose {
        Pose { pos: i.pos, rot: i.rot, scale: i.scale }
    }

    pub fn transform(self) -> PlacementTransform {
        PlacementTransform::with_rot(self.pos, self.rot, self.scale[0])
    }

    fn finite(&self) -> bool {
        self.pos.iter().chain(&self.rot).chain(&self.scale).all(|c| c.is_finite())
    }

    /// A point of its own frame, in the world.
    pub fn to_world(self, p: [f32; 3]) -> [f32; 3] {
        let s = [p[0] * self.scale[0], p[1] * self.scale[1], p[2] * self.scale[2]];
        let r = quat_rotate(self.rot, s);
        [r[0] + self.pos[0], r[1] + self.pos[1], r[2] + self.pos[2]]
    }

    /// Part of the way from `self` to `to`.
    fn toward(self, to: Pose, t: f32) -> Pose {
        let lerp = |a: f32, b: f32| a + (b - a) * t;
        Pose {
            pos: [0, 1, 2].map(|a| lerp(self.pos[a], to.pos[a])),
            rot: nlerp(self.rot, to.rot, t),
            scale: [0, 1, 2].map(|a| lerp(self.scale[a], to.scale[a])),
        }
    }
}

/// The way a solid moved, applied to what rode it: from where it was to where it is.
#[derive(Clone, Copy, Debug)]
struct Carry {
    from: Pose,
    to: Pose,
}

impl Carry {
    /// The turn it made.
    fn turn(&self) -> [f32; 4] {
        quat_normalize(quat_mul(self.to.rot, quat_conj(self.from.rot)))
    }

    /// Where a point that rode it is now.
    fn point(&self, p: [f32; 3]) -> [f32; 3] {
        let d = [0, 1, 2].map(|a| p[a] - self.from.pos[a]);
        let r = quat_rotate(self.turn(), d);
        [0, 1, 2].map(|a| self.to.pos[a] + r[a])
    }

    /// Where a solid that rode it is now (its size unchanged).
    fn pose(&self, p: Pose) -> Pose {
        Pose { pos: self.point(p.pos), rot: quat_normalize(quat_mul(self.turn(), p.rot)), scale: p.scale }
    }

    /// How far it turned about the vertical, in radians.
    fn yaw(&self) -> f32 {
        let f = quat_rotate(self.turn(), [0.0, 0.0, -1.0]);
        math::atan2(-f[0], -f[2])
    }
}

/// How far into something a move may leave a solid, as a share of its size (`laws::moves_keep_clear`).
pub const MOVE_TOLERANCE: f32 = 0.02;

/// A solid a script asked to move, and where: what `Action::Move` carries, so a log replays the
/// motion without the script.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Asked {
    pub what: Mover,
    pub to: Pose,
}

/// What a move did, for the log and the inspector: what moved from where to where, whether it was
/// stopped short and by what, and what it carried and what it left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Moved {
    pub what: Node,
    pub from: [f32; 3],
    pub to: [f32; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub met: Option<Node>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub carried: Vec<Node>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<Node>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pushed: Vec<Node>,
}

/// What a move asks no question of: itself, and what rides it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Except {
    pub elements: Vec<u32>,
    pub objects: Vec<(u32, u32)>,
}

impl Except {
    pub fn one(id: u32) -> Except {
        Except { elements: vec![id], objects: Vec::new() }
    }

    fn of(m: Mover) -> Except {
        match m {
            Mover::Element(id) => Except::one(id),
            Mover::Object { owner, id } => Except { elements: Vec::new(), objects: vec![(owner, id)] },
        }
    }
}

/// A body in a move's way: where it stands and how tall it is.
#[derive(Clone, Copy, Debug)]
pub(crate) struct InTheWay {
    feet: [f64; 3],
    size: f32,
}

/// A player's body in the way of what moves: who, and where it stands (R1: every player's).
pub(crate) type InBody = (String, InTheWay);

impl InTheWay {
    /// A body `size` tall standing at `feet`, in the way.
    pub(crate) fn of(feet: [f64; 3], size: f32) -> InTheWay {
        InTheWay { feet, size }
    }

    /// The body as balls up its axis, as `Body` collides: the middles and how wide.
    pub(crate) fn balls(&self) -> ([[f32; 3]; 5], f32) {
        let (h, r) = (self.size, RADIUS * self.size);
        let (low, high) = (STEP * h + r, h - r);
        let f = self.feet.map(|c| c as f32);
        let mut out = [[f[0], f[1] + r, f[2]]; 5];
        for (k, o) in out.iter_mut().enumerate().skip(1) {
            o[1] = f[1] + low + (high - low) * (k - 1) as f32 / 3.0;
        }
        (out, r)
    }
}

/// An area's object as the world keeps it besides its scene: where its scene put it (so a save
/// records it only once it has moved), the last place a script asked it to that was refused (so it
/// is not asked again while the script asks the same), and its points.
#[derive(Clone, Debug)]
pub struct ObjectState {
    pub spawned: Instance,
    pub refused: Option<Instance>,
    pub(super) points: Option<Vec<[f32; 3]>>,
}

/// Instances refused becoming solid, each with where it was, and where everyone stood, when it was
/// last asked (`World::solidify_asked`).
pub(super) type Unsolid = BTreeMap<(u32, u32), (Instance, Vec<[f64; 3]>)>;

/// What scripts did and asked while they ran (`World::run_scripts`, `World::interact`).
#[derive(Default)]
pub(super) struct Ran {
    /// Ticks of the clock they ran for.
    ticks: u32,
    /// Solids asked to move, where last.
    asked: BTreeMap<(u32, u32), Instance>,
    solidify: BTreeSet<(u32, u32)>,
    ties: Vec<(u32, bool, crate::Tie)>,
    effects: Vec<Applied>,
}

/// Whether `ask` is within `rest`'s band (a solid `span` large): only shown, not a move.
fn within_band(rest: &Instance, ask: &Instance, span: f32) -> bool {
    let d = [0, 1, 2].map(|a| ask.pos[a] - rest.pos[a]);
    let across = (d[0] * d[0] + d[2] * d[2]).sqrt();
    let q = quat_mul(quat_conj(quat_normalize(rest.rot)), quat_normalize(ask.rot));
    let turn = 2.0 * math::atan2((q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt(), q[3].abs());
    across <= BAND_ACROSS * span && d[1].abs() <= BAND_UP * span && turn <= BAND_TURN && ask.scale == rest.scale && ask.mesh == rest.mesh
}

/// What gives way to a solid moving through it, rather than stopping it (`Material::gives_way`).
pub fn gives_way(m: crate::Material) -> bool {
    m.gives_way()
}

fn nlerp(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    let dot = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    let s = if dot < 0.0 { -1.0 } else { 1.0 };
    quat_normalize([0, 1, 2, 3].map(|i| a[i] + (b[i] * s - a[i]) * t))
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

/// Points over the triangles `tris`, evenly, at most about `n`: every corner once, and the corners
/// of each face split along its longest edge until no edge is longer than the points' spacing, so
/// a log whose faces are long thin strips is met all along its length, not only at its ends, and a
/// thin rail between two corners is met.
pub(crate) fn surface_points(tris: &[[[f32; 3]; 3]], n: usize) -> Vec<[f32; 3]> {
    let area = |t: &[[f32; 3]; 3]| {
        let (u, v) = ([0, 1, 2].map(|a| t[1][a] - t[0][a]), [0, 1, 2].map(|a| t[2][a] - t[0][a]));
        let c = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        0.5 * (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt()
    };
    let total: f32 = tris.iter().map(area).sum();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    let mut push = |p: [f32; 3], out: &mut Vec<[f32; 3]>| {
        if seen.insert(p.map(f32::to_bits)) {
            out.push(p);
        }
    };
    // Spacing so that about `n` points cover the surface; each face split at most so far.
    let h = (2.0 * total / n.max(1) as f32).sqrt().most(1e-6);
    split_faces(tris, h, &mut |p| push(p, &mut out));
    if out.len() > n {
        let step = out.len().div_ceil(n);
        out = out.into_iter().step_by(step).collect();
    }
    out
}

/// Gives `push` every corner of the triangles `tris`, then the corners of each split along its longest
/// edge until no edge is longer than `h`.
pub(crate) fn split_faces(tris: &[[[f32; 3]; 3]], h: f32, push: &mut dyn FnMut([f32; 3])) {
    for t in tris {
        t.iter().for_each(|c| push(*c));
    }
    for t in tris {
        let mut stack = vec![(*t, 0u32)];
        while let Some((t, depth)) = stack.pop() {
            let len = |a: usize, b: usize| dist(t[a], t[b]);
            let edges = [(0, 1, len(0, 1)), (1, 2, len(1, 2)), (2, 0, len(2, 0))];
            let (a, b, l) = edges.iter().copied().fold(edges[0], |m, e| if e.2 > m.2 { e } else { m });
            if l <= h || depth >= 12 {
                continue;
            }
            let c = 3 - a - b;
            let mid = [0, 1, 2].map(|k| 0.5 * (t[a][k] + t[b][k]));
            push(mid);
            stack.push(([t[a], mid, t[c]], depth + 1));
            stack.push(([mid, t[b], t[c]], depth + 1));
        }
    }
}

/// Where something at `was`, tied at `from_at` (in its own frame; `None`, its middle) by a tie
/// `len` long to the point `to`, is drawn to: moved straight toward it until the tie is no longer
/// than its length, turned not at all. `None` while the tie is slack.
fn drawn_to(was: Pose, from_at: Option<[f32; 3]>, to: [f32; 3], len: f32) -> Option<Pose> {
    let a = from_at.map_or(was.pos, |p| was.to_world(p));
    let d = [to[0] - a[0], to[1] - a[1], to[2] - a[2]];
    let dist = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if dist <= len + 1e-4 {
        return None;
    }
    let k = (dist - len) / dist;
    Some(Pose { pos: [0, 1, 2].map(|i| was.pos[i] + d[i] * k), ..was })
}

/// `name` with its article, unless it has one.
fn an(name: &str) -> String {
    if ["a ", "an ", "the "].iter().any(|a| name.starts_with(a)) {
        return name.into();
    }
    let a = if name.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
    format!("{a} {name}")
}

impl World {
    /// Where `what` is, if it is in the world.
    pub fn pose_of(&self, what: Mover) -> Option<Pose> {
        match what {
            Mover::Element(id) => self.find(id).map(|pl| Pose::of_transform(pl.transform())),
            Mover::Object { owner, id } => self.scene.dynamic.get(&(owner, id)).map(|l| Pose::of_instance(&l.instance)),
        }
    }

    /// How large `what` is (its longest side, in the world).
    pub fn span_of(&self, what: Mover) -> f32 {
        match what {
            Mover::Element(id) => self.physics_of(id).map_or(1.0, |p| p.world_span),
            Mover::Object { owner, id } => self.scene.dynamic.get(&(owner, id)).map_or(1.0, |l| (0..3).map(|a| l.world_hi[a] - l.world_lo[a]).fold(0.0, f32::most)),
        }
        .most(1e-4)
    }

    /// `what`'s solid as points (and, for a carved element, balls) in its own frame.
    fn points_of(&mut self, what: Mover) -> Option<(Vec<[f32; 3]>, Vec<f32>)> {
        match what {
            Mover::Element(id) => self.body_points(id),
            Mover::Object { owner, id } => {
                let mesh = self.scene.dynamic.get(&(owner, id))?.instance.mesh;
                if let Some(pts) = self.objects.get(&(owner, id)).and_then(|o| o.points.clone()) {
                    let n = pts.len();
                    return Some((pts, vec![0.0; n]));
                }
                let pts = surface_points(&self.scene.mesh_triangles(owner, mesh), MOVE_POINTS);
                if let Some(o) = self.objects.get_mut(&(owner, id)) {
                    o.points = Some(pts.clone());
                }
                let n = pts.len();
                Some((pts, vec![0.0; n]))
            }
        }
    }

    /// Signed distances from `pts` to the players' bodies in the world (of those asked for), as a
    /// body collides (`InTheWay::balls`): `far` where none is nearer, and whose is nearest.
    pub(super) fn body_distances(&self, pts: &[[f32; 3]], whom: impl Fn(&str) -> bool, far: f32) -> (Vec<f32>, Vec<Option<String>>) {
        let mut d = vec![far; pts.len()];
        let mut whose = vec![None; pts.len()];
        for (p, b) in self.players.iter().filter(|(p, _)| whom(p)) {
            let (balls, r) = InTheWay::of(b.feet, b.size).balls();
            for (i, &q) in pts.iter().enumerate() {
                for c in &balls {
                    let x = dist(q, *c) - r;
                    if x < d[i] {
                        d[i] = x;
                        whose[i] = Some(p.clone());
                    }
                }
            }
        }
        (d, whose)
    }

    /// What a body `size` tall standing at `feet` stands on that moves: an area's object, or a
    /// placed element.
    pub fn standing_on(&self, feet: [f64; 3], size: f32) -> Option<Mover> {
        if let Some((owner, id)) = self.scene.standing_on_area_object(feet, size) {
            return Some(Mover::Object { owner, id });
        }
        self.scene.standing_on_placed(feet, size).filter(|id| !self.is_held(*id)).map(Mover::Element)
    }

    /// Signed distances from `pts` to everything solid but what `ex` names, at most `far`, as the
    /// world now is: the terrain without water, every SDF element, every placed scene element's
    /// exact solid, every solid of an area's scene, and `body` if it is in the way; with what each
    /// point is nearest (`Node::Player` for the body).
    pub(crate) fn solid_distances(&mut self, pts: &[[f32; 3]], size: f32, far: f32, ex: &Except, bodies: &[InBody]) -> (Vec<f32>, Vec<Node>) {
        self.solid_distances_wet(pts, size, far, far, ex, bodies)
    }

    /// What is solid at `pts`, as one field (the areas, their sculpting, and every SDF element but
    /// `skip`, without the world's water): each point's answer, and the element it is, if any
    /// (`compose::NO_ELEMENT` if none). An element is asked with what it was placed on: a lake's
    /// basin is opened in the ground, a hill blended into it, as walking and the eye have them.
    pub(super) fn solid_field(&mut self, pts: &[[f32; 3]], size: f32, skip: &[u32]) -> Option<(Vec<crate::Answer>, Vec<u32>)> {
        let _span = tracing::info_span!("solid_field").entered();
        let mut marked = crate::compose::Marked { skip, water: false, who: Vec::new() };
        let mut out = Vec::new();
        self.region.sample_marked(pts, size, &mut out, &mut marked).ok()?;
        Some((out, marked.who))
    }

    /// The ground's surface straight below each of `pts` (the areas, their sculpting and the SDF
    /// elements but `skip`, through water and cloud, and leaves), within `down` metres: its height,
    /// if it is there.
    pub(crate) fn ground_below(&mut self, pts: &[[f32; 3]], down: f32, size: f32, skip: &[u32]) -> Vec<Option<f32>> {
        const STEPS: usize = 8;
        let mut probe = Vec::with_capacity(pts.len() * STEPS);
        for p in pts {
            for k in 0..STEPS {
                probe.push([p[0], p[1] - down * k as f32 / (STEPS - 1) as f32, p[2]]);
            }
        }
        let Some((out, _)) = self.solid_field(&probe, size, skip) else {
            return vec![None; pts.len()];
        };
        let solid = |a: &crate::Answer| a.distance < 0.0 && !gives_way(a.material);
        // Each column's last point clear and first in the ground, then halved between them: an area's
        // distances may be shorter than the truth, so where it is is found, not read off them.
        let mut brackets: Vec<Option<(f32, f32)>> = (0..pts.len())
            .map(|i| {
                let col = &out[i * STEPS..(i + 1) * STEPS];
                let k = col.iter().position(solid)?;
                if k == 0 {
                    return Some((pts[i][1], pts[i][1]));
                }
                Some((probe[i * STEPS + k - 1][1], probe[i * STEPS + k][1]))
            })
            .collect();
        for _ in 0..7 {
            let asked: Vec<usize> = (0..pts.len()).filter(|&i| brackets[i].is_some_and(|(a, b)| a > b)).collect();
            if asked.is_empty() {
                break;
            }
            let mid: Vec<[f32; 3]> = asked.iter().map(|&i| {
                let (a, b) = brackets[i].unwrap_or_default();
                [pts[i][0], 0.5 * (a + b), pts[i][2]]
            }).collect();
            let Some((ans, _)) = self.solid_field(&mid, size, skip) else { break };
            for (j, &i) in asked.iter().enumerate() {
                if let Some((a, b)) = brackets[i] {
                    brackets[i] = Some(if solid(&ans[j]) { (a, mid[j][1]) } else { (mid[j][1], b) });
                }
            }
        }
        brackets.iter().map(|b| b.map(|(a, b)| 0.5 * (a + b))).collect()
    }

    /// `solid_distances`, a point in an area's water clear by at most `wet`.
    #[allow(clippy::too_many_arguments)]
    fn solid_distances_wet(&mut self, pts: &[[f32; 3]], size: f32, far: f32, wet: f32, ex: &Except, bodies: &[InBody]) -> (Vec<f32>, Vec<Node>) {
        let (d, what, _) = self.solid_distances_marked(pts, size, far, wet, None, ex, bodies);
        (d, what)
    }

    /// `solid_distances_wet`, and for each point whether what it is nearest is the terrain's water,
    /// cloud or leaves (`gives_way`): its distance then only says how far that surface is, not how
    /// far what is solid beyond it is.
    ///
    /// Given `beyond`, no answer is read past it: each answer past it is it, and what is no nearer
    /// than it is not asked (an element whose bounds are no nearer than it to any point, a mesh no
    /// nearer than it to a point).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn solid_distances_marked(&mut self, pts: &[[f32; 3]], size: f32, far: f32, wet: f32, beyond: Option<f32>, ex: &Except, bodies: &[InBody]) -> (Vec<f32>, Vec<Node>, Vec<bool>) {
        let _span = tracing::info_span!("solid_distances").entered();
        let n = pts.len();
        let mut what = vec![Node::Terrain; n];
        if n == 0 {
            return (Vec::new(), what, Vec::new());
        }
        let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for p in pts {
            for a in 0..3 {
                lo[a] = lo[a].least(p[a]);
                hi[a] = hi[a].most(p[a]);
            }
        }
        let (qlo, qhi) = (lo.map(|v| v - far), hi.map(|v| v + far));
        let carried = self.held_ids();
        let mut left_out: Vec<u32> = ex.elements.clone();
        left_out.extend(carried.iter().copied());
        let skip = |id: u32| ex.elements.contains(&id) || carried.contains(&id);
        // The terrain and the SDF elements as one field. What gives way to a mover (water, an area's
        // or a lake's; an area's leaves and cloud) is no solid: a point in it is clear by what its
        // answer says, at most `wet` (an answer in water says how far its surface is, not the
        // floor's: the floor is found straight below, `ground_below`). An element's cloud says how
        // far its surface is.
        let (mut best, mut gave) = match self.solid_field(pts, size, &left_out) {
            Some((out, who)) => {
                let mut gave = vec![false; n];
                let best = (0..n)
                    .map(|i| {
                        let a = out[i];
                        let element = who[i] != crate::compose::NO_ELEMENT;
                        if element {
                            what[i] = Node::Element(who[i]);
                        }
                        if gives_way(a.material) && (!element || a.material == crate::Material::Water) {
                            gave[i] = true;
                            a.distance.abs().least(wet)
                        } else if !a.material.is_solid() {
                            a.distance.abs()
                        } else {
                            a.distance
                        }
                    })
                    .collect();
                (best, gave)
            }
            None => (vec![far; n], vec![false; n]),
        };
        if let Some(beyond) = beyond {
            for d in &mut best {
                *d = d.least(beyond);
            }
        }
        let meshes = tracing::info_span!("placed_meshes").entered();
        for other in self.scene.solid_placed_overlapping(qlo, qhi) {
            if skip(other) {
                continue;
            }
            let Some(pl) = self.find(other).cloned() else { continue };
            if pl.is_promoted() || self.is_sdf_element(&pl) {
                continue;
            }
            let Ok(Some(msdf)) = self.catalog.mesh_sdf_of(&pl) else { continue };
            let tf = pl.transform();
            let inv = 1.0 / tf.scale.most(1e-4);
            for i in 0..n {
                // A point already in something is asked only how deep it is in this, if it is in
                // it: no nearer than nought, it changes nothing (and asked without a bound, every
                // mesh about a wheel in the ground was searched whole, triangle by triangle).
                let limit = if best[i] > 0.0 { best[i].least(far) * inv } else { 0.0 };
                if let Some(a) = msdf.sample(tf.world_to_local_point(pts[i]), limit) {
                    let d = a.distance * tf.scale;
                    if d < best[i] {
                        best[i] = d;
                        what[i] = Node::Element(other);
                        gave[i] = false;
                    }
                }
            }
        }
        drop(meshes);
        let _areas = tracing::info_span!("area_solids").entered();
        // An area's solid all of what gives way (a lily pad) is passed through, as its terrain's.
        for s in self.scene.area_solids_overlapping(qlo, qhi, &ex.objects).into_iter().filter(|s| !self.scene.area_solid_gives_way(s)) {
            let node = if s.id == 0 { Node::Terrain } else { Node::Object(s.owner, s.id) };
            for i in 0..n {
                // Already in something: ask only interior depth if inside this solid (`MeshSdf::sample`
                // with `0.0` skips outside AABBs and still evaluates exact depth when inside).
                let limit = if best[i] > 0.0 { best[i].least(far) } else { 0.0 };
                if let Some(d) = self.scene.area_solid_distance(&s, pts[i], limit)
                    && d < best[i]
                {
                    best[i] = d;
                    what[i] = node.clone();
                    gave[i] = false;
                }
            }
        }
        for (who, b) in bodies {
            let (balls, r) = b.balls();
            for i in 0..n {
                for c in &balls {
                    let d = dist(pts[i], *c) - r;
                    if d < best[i] {
                        best[i] = d;
                        what[i] = Node::Player(who.clone());
                        gave[i] = false;
                    }
                }
            }
        }
        (best, what, gave)
    }

    /// How far (0 to 1) the solid of points `local` (balls `radii`) goes from `from` toward `to`
    /// before a point of it would go into something but `ex` (and `body`, if in the way): and what
    /// it met, if it was stopped.
    #[allow(clippy::too_many_arguments)]
    fn sweep(&mut self, local: &[[f32; 3]], radii: &[f32], from: Pose, to: Pose, span: f32, ex: &Except, bodies: &[InBody]) -> (f32, Option<Node>) {
        let _span = tracing::info_span!("sweep").entered();
        if local.is_empty() {
            return (1.0, None);
        }
        let size = span.clamp(SMALLEST, LARGEST);
        let stop = (STOP * span).most(1e-4);
        let end: Vec<[f32; 3]> = local.iter().map(|&p| to.to_world(p)).collect();
        let mut t = 0.0f32;
        // How far each point may be in something: as far as it was as it set off, or a quarter of a
        // stop (a raft the area moored a little into the sand is not stuck there), and no further,
        // however many moves it is asked in.
        let mut began: Option<Vec<f32>> = None;
        for _ in 0..MOST_STEPS {
            let at = from.toward(to, t);
            let cur: Vec<[f32; 3]> = local.iter().map(|&p| at.to_world(p)).collect();
            let disp: Vec<f32> = cur.iter().zip(&end).map(|(c, e)| dist(*c, *e)).collect();
            let most = disp.iter().fold(0.0f32, |m, &d| m.most(d));
            if most <= 1e-6 || t >= 1.0 {
                return (1.0, None);
            }
            let far = most + 4.0 * stop;
            let (d, what) = self.solid_distances_wet(&cur, size, far, 2.0 * stop, ex, bodies);
            let clear: Vec<f32> = d.iter().zip(radii).map(|(d, r)| d - r).collect();
            let began = began.get_or_insert_with(|| clear.iter().map(|&c| c.least(-0.25 * stop)).collect());
            // Of the points within a stop of something, those that would go further into it.
            let near: Vec<usize> = (0..cur.len()).filter(|&i| clear[i] <= stop && disp[i] > 1e-7).collect();
            if !near.is_empty() {
                let ahead: Vec<[f32; 3]> = near.iter().map(|&i| [0, 1, 2].map(|a| cur[i][a] + (end[i][a] - cur[i][a]) / disp[i] * stop)).collect();
                let (da, _) = self.solid_distances_wet(&ahead, size, 4.0 * stop, 2.0 * stop, ex, bodies);
                let mut met: Option<(f32, usize)> = None;
                for (k, &i) in near.iter().enumerate() {
                    let c = da[k] - radii[i];
                    let deeper = c < clear[i] && c < began[i];
                    if deeper && met.is_none_or(|(m, _)| c < m) {
                        met = Some((c, i));
                    }
                }
                if let Some((_, i)) = met {
                    return (t, Some(what[i].clone()));
                }
            }
            // As far on as every point is known to be free (a little less), at least half a stop.
            let mut s = 1.0f32;
            for i in 0..cur.len() {
                if disp[i] > 1e-7 {
                    s = s.least((0.9 * clear[i]).most(0.5 * stop) / disp[i]);
                }
            }
            if s >= 1.0 {
                return (1.0, None);
            }
            t += (1.0 - t) * s;
        }
        (t, None)
    }

    /// The elements riding `on`: resting on it, or on what rides it, and on nothing else, or tied to
    /// either by a declared kind that `moves_with` (phase O: a rope tethering a raft, loose or
    /// afloat); nearest first (wave by wave, sorted by id within each wave).
    pub(super) fn riders_of(&self, on: Node) -> Vec<(u32, Node)> {
        let mut riding: Vec<(u32, Node)> = Vec::new();
        let mut seen: BTreeSet<u32> = BTreeSet::new();
        let mut moving: BTreeSet<Node> = BTreeSet::from([on.clone()]);
        let mut frontier: Vec<Node> = vec![on];
        while !frontier.is_empty() {
            let mut candidates: BTreeSet<u32> = BTreeSet::new();
            for cur in &frontier {
                for r in self.graph.into_node(cur) {
                    if (r.kind == crate::graph::Kind::RestsOn || self.graph.moves_with(r.kind))
                        && let Some(id) = r.from.element()
                        && !seen.contains(&id)
                    {
                        candidates.insert(id);
                    }
                }
            }
            let mut next_frontier = Vec::new();
            for id in candidates {
                let footing = self.footing(id);
                if matches!(footing, Some(Footing::Loose | Footing::Floating))
                    && let Some(r) = self.graph.out_of(&Node::Element(id)).find(|r| self.graph.moves_with(r.kind) && moving.contains(&r.to))
                {
                    seen.insert(id);
                    riding.push((id, r.to));
                    next_frontier.push(Node::Element(id));
                    continue;
                }
                if footing != Some(Footing::Loose) {
                    continue;
                }
                let supports = self.graph.supports_of(id);
                if !supports.is_empty() && supports.iter().all(|s| moving.contains(s)) {
                    seen.insert(id);
                    riding.push((id, supports[0].clone()));
                    next_frontier.push(Node::Element(id));
                }
            }
            for n in &next_frontier {
                moving.insert(n.clone());
            }
            frontier = next_frontier;
        }
        riding
    }

    /// Puts `what` at `pose` (where it is: what collides and is saved), shown there.
    pub(super) fn set_pose(&mut self, what: Mover, pose: Pose) {
        match what {
            Mover::Element(id) => {
                let tf = pose.transform();
                let sdf = self.find(id).is_some_and(|pl| pl.is_promoted() || self.is_sdf_element(pl));
                if sdf {
                    self.relocate_placed(id, tf, None);
                } else {
                    self.relocate_placed_fast(id, tf);
                }
            }
            Mover::Object { owner, id } => {
                if let Some(live) = self.scene.dynamic.get(&(owner, id)) {
                    let inst = Instance { pos: pose.pos, rot: pose.rot, scale: pose.scale, ..live.instance };
                    self.scene.place_dynamic((owner, id), inst);
                }
            }
        }
        self.dirty = true;
    }

    /// Moves `what` toward `to`, swept and stopped at first contact, carrying what rides it (and
    /// `rider`'s body if it stands on it, or always if `aboard`): what it did, or, if it did not
    /// move at all, what stopped it (`None` if nothing did: it was already there, or is not).
    pub(crate) fn move_solid(&mut self, what: Mover, to: Pose, rider: Option<(&str, &mut Body)>, aboard: bool) -> Result<Moved, Option<Node>> {
        let _span = tracing::info_span!("move", what = ?what).entered();
        let from = self.pose_of(what).ok_or(None)?;
        if !to.finite() {
            return Err(None);
        }
        let span = self.span_of(what);
        // A move goes no further than the solid's size, nor turns more than `MOST_TURN`: what is
        // asked beyond is reached by later moves.
        let mut to = Pose { pos: to.pos, rot: quat_normalize(to.rot), scale: from.scale };
        let travel = dist(from.pos, to.pos);
        let turn = {
            let q = quat_mul(quat_conj(from.rot), to.rot);
            2.0 * math::atan2((q[0] * q[0] + q[1] * q[1] + q[2] * q[2]).sqrt(), q[3].abs())
        };
        let k = (span / travel.most(1e-9)).least(MOST_TURN / turn.most(1e-9)).least(1.0);
        if k < 1.0 {
            to = from.toward(to, k);
        }
        if to.pos == from.pos && to.rot == from.rot {
            return Err(None);
        }
        let (local, radii) = self.points_of(what).ok_or(None)?;
        let node = what.node();
        let riders = self.riders_of(node.clone());
        let rides = rider.as_ref().is_some_and(|(_, b)| aboard || self.standing_on(b.feet, b.size) == Some(what));
        let mut ex = Except::of(what);
        ex.elements.extend(riders.iter().map(|(r, _)| *r));
        // Every player's body is in its way (R1), but for those who ride it: the rider, if they
        // stand on it (or are carried aboard), and every other player standing on it or seated in
        // it. A body is pushed by nothing: what meets one stops at it.
        let me = rider.as_ref().map(|(who, _)| who.to_string());
        let others_aboard = self.others_aboard(what, me.as_deref());
        let mut except: Vec<&str> = others_aboard.iter().map(String::as_str).collect();
        except.extend(me.as_deref());
        let mut in_way = self.others_in_way(&except);
        if let Some((who, b)) = &rider
            && !rides
        {
            in_way.push((who.to_string(), InTheWay::of(b.feet, b.size)));
        }
        let (t, met) = self.sweep(&local, &radii, from, to, span, &ex, &in_way);
        let pushed = Vec::new();
        if t <= 1e-6 {
            return Err(met);
        }
        let reached = if t >= 1.0 { to } else { from.toward(to, t) };
        self.set_pose(what, reached);
        let (mut carried, mut left) = self.carry_along(what, from, reached, &riders, rider, rides);
        let (c, l) = self.carry_others(&others_aboard, from, reached);
        carried.extend(c);
        left.extend(l);
        Ok(Moved { what: node, from: from.pos, to: reached.pos, met: if t < 1.0 { met } else { None }, carried, left, pushed })
    }

    /// What rides `what` goes with it from `from` to `reached` (where it now is): the elements
    /// resting on it alone (`riders`, from `riders_of`), each as what it rests on went, each swept in
    /// its turn, and `rider`'s body if it `rides` (stands on it, or is carried aboard), if it has room
    /// there; what rested on it and on something else too is asked again. What it carried, and what
    /// it left (stopped, to fall as anything does).
    pub(crate) fn carry_along(&mut self, what: Mover, from: Pose, reached: Pose, riders: &[(u32, Node)], rider: Option<(&str, &mut Body)>, rides: bool) -> (Vec<Node>, Vec<Node>) {
        let node = what.node();
        // What rested on it, and on something else too, is asked again where it now is.
        let dependents: Vec<u32> = self.graph.into_node(&node).filter(|r| crate::graph::Graph::rests_on_host(r.kind)).filter_map(|r| r.from.element()).collect();
        for d in dependents {
            if !riders.iter().any(|(r, _)| *r == d) {
                self.pending.mend.insert(d);
                self.pending.unsteady.insert(d);
            }
        }
        // What rides it goes with it, each as what it rests on went, each swept in its turn.
        let mut carries: BTreeMap<Node, Carry> = BTreeMap::from([(node.clone(), Carry { from, to: reached })]);
        let (mut carried, mut left) = (Vec::new(), Vec::new());
        for (r, on) in riders {
            let Some(c) = carries.get(on).copied() else { continue };
            let Some(was) = self.pose_of(Mover::Element(*r)) else { continue };
            let goal = match self.tie_of(*r, on) {
                // Tied by a length (phase O): it goes only once farther than that, drawn back to it.
                Some((len, from_at, to_at)) => match drawn_to(was, from_at, to_at.map_or(c.to.pos, |p| c.to.to_world(p)), len) {
                    Some(g) => g,
                    None => continue,
                },
                None => c.pose(was),
            };
            let Some((rl, rr)) = self.points_of(Mover::Element(*r)) else { continue };
            let rspan = self.span_of(Mover::Element(*r));
            // Not asked of: itself, what it rides, and what rode before it (all moved alike).
            let mut rex = Except::of(what);
            rex.elements.push(*r);
            rex.elements.extend(carries.keys().filter_map(|n| n.clone().element()));
            let (rt, _) = self.sweep(&rl, &rr, was, goal, rspan, &rex, &[]);
            let now = if rt >= 1.0 { goal } else { was.toward(goal, rt) };
            if rt > 1e-6 {
                self.set_pose(Mover::Element(*r), now);
            }
            if rt >= 1.0 {
                carried.push(Node::Element(*r));
                carries.insert(Node::Element(*r), Carry { from: was, to: now });
                // Tied to what moved (phase O), not resting on it: what it rested on it rests on no
                // longer, and it is asked again where it now is; afloat, it floats there.
                let stale: Vec<Node> = self.graph.supports_of(*r).into_iter().filter(|s| !carries.contains_key(s)).collect();
                for s in stale {
                    self.unrelate(&Relation::rests_on(*r, s));
                    self.pending.mend.insert(*r);
                    self.pending.unsteady.insert(*r);
                }
                if self.floating.contains_key(r) {
                    let _ = self.settle_buoyancy_for(*r, 0.0);
                }
            } else {
                // Stopped: left where it was stopped, to fall as anything does.
                left.push(Node::Element(*r));
                self.unrelate(&Relation::rests_on(*r, on.clone()));
                self.pending.mend.insert(*r);
                self.pending.unsteady.insert(*r);
            }
        }
        // The body standing on it, moved as it moved, if it has room there.
        if rides && let Some((who, body)) = rider {
            let c = Carry { from, to: reached };
            let f = body.feet.map(|v| v as f32);
            let p = c.point(f);
            let feet = [0, 1, 2].map(|a| body.feet[a] + (p[a] - f[a]) as f64);
            if self.body_fits(feet, body.size, &Except::default(), who) {
                body.feet = feet;
                body.yaw += c.yaw();
                carried.push(Node::Player(who.to_string()));
            } else {
                left.push(Node::Player(who.to_string()));
            }
        }
        (carried, left)
    }

    /// Whether the element `id` would meet something going straight down to `y` (water lets
    /// nothing down through what is above it: a log let fall over the raft lands on the raft).
    pub(super) fn blocked_going_to(&mut self, id: u32, y: f32) -> bool {
        let Some(from) = self.pose_of(Mover::Element(id)) else { return false };
        let Some((local, radii)) = self.points_of(Mover::Element(id)) else { return false };
        let to = Pose { pos: [from.pos[0], y, from.pos[2]], ..from };
        let span = self.span_of(Mover::Element(id));
        self.sweep(&local, &radii, from, to, span, &Except::one(id), &[]).0 < 1.0
    }

    /// The players but `me` who ride `what`: standing on it, or seated in it.
    pub(super) fn others_aboard(&self, what: Mover, me: Option<&str>) -> Vec<String> {
        self.players
            .iter()
            .filter(|(p, _)| Some(p.as_str()) != me)
            .filter(|(p, b)| self.standing_on(b.feet, b.size) == Some(what) || matches!(what, Mover::Element(id) if self.seat_of(p).is_some_and(|(e, _)| e == id)))
            .map(|(p, _)| p.clone())
            .collect()
    }

    /// The players `others` who ride what moved from `from` to `reached`, those standing on it
    /// moved as it moved, if they have room there (those seated follow their seats once the action
    /// is done): whom it carried, and whom it left.
    pub(super) fn carry_others(&mut self, others: &[String], from: Pose, reached: Pose) -> (Vec<Node>, Vec<Node>) {
        let (mut carried, mut left) = (Vec::new(), Vec::new());
        let c = Carry { from, to: reached };
        for p in others {
            let Some(mut body) = self.players.get(p).cloned() else { continue };
            if self.seat_of(p).is_some() {
                continue;
            }
            let f = body.feet.map(|v| v as f32);
            let at = c.point(f);
            let feet = [0, 1, 2].map(|a| body.feet[a] + (at[a] - f[a]) as f64);
            if self.body_fits(feet, body.size, &Except::default(), p) {
                body.feet = feet;
                body.yaw += c.yaw();
                self.players.insert(p.clone(), body);
                self.moved_bodies.insert(p.clone());
                carried.push(Node::Player(p.clone()));
            } else {
                left.push(Node::Player(p.clone()));
            }
        }
        (carried, left)
    }

    /// Whether a body `size` tall has room standing at `feet`: its balls above its step clear of
    /// everything but `ex`.
    fn body_fits(&mut self, feet: [f64; 3], size: f32, ex: &Except, who: &str) -> bool {
        let _span = tracing::info_span!("body_fits").entered();
        let (balls, r) = InTheWay { feet, size }.balls();
        let pts = balls[1..].to_vec();
        let others = self.others_in_way(&[who]);
        let (d, _) = self.solid_distances(&pts, size.clamp(SMALLEST, LARGEST), 2.0 * r, ex, &others);
        d.iter().all(|&d| d >= 0.5 * r)
    }

    /// `Action::Draw`: what is tied to the actor by a length (`taut_toward`), drawn after them: slid
    /// over the ground (`slide`) if it rests there, moved and floated again if afloat. What moved.
    pub(super) fn draw(&mut self, actor: &mut Actor<'_>) -> Outcome {
        let mut done = Vec::new();
        for (id, way) in self.taut_toward(actor.id, actor.body) {
            let far = (way[0] * way[0] + way[2] * way[2]).sqrt();
            let dir = [way[0] / far, way[2] / far];
            match self.footing(id) {
                Some(Footing::Floating) => {
                    let Some(at) = self.pose_of(Mover::Element(id)) else { continue };
                    let to = Pose { pos: [at.pos[0] + way[0], at.pos[1], at.pos[2] + way[2]], ..at };
                    if let Ok(m) = self.move_solid(Mover::Element(id), to, None, false) {
                        done.push(m);
                        let _ = self.settle_buoyancy_for(id, 0.0);
                    }
                }
                _ => {
                    let (moved, _) = self.slide(id, dir, far, None);
                    if !moved.is_empty() {
                        done.extend(moved);
                        self.refloat(id);
                        self.settle_relations(id);
                        self.pending.mend.insert(id);
                        self.pending.unsteady.insert(id);
                    }
                }
            }
        }
        if done.is_empty() {
            return Outcome::Unchanged(String::new());
        }
        Outcome::Done(Summary { edits: self.edits.len(), elements: self.placed.len(), moved: done, ..Summary::default() })
    }

    /// The elements tied to the player `who` (standing as `body` does) by a kind of some length that
    /// moves with (phase O), loose or afloat, farther from their hand than that length: each with
    /// the way across the ground (y nought) it would be drawn to be no farther.
    pub(super) fn taut_toward(&self, who: &str, body: &Body) -> Vec<(u32, [f32; 3])> {
        let player = Node::Player(who.to_string());
        let hand = [body.feet[0] as f32, body.feet[1] as f32 + 0.5 * body.size, body.feet[2] as f32];
        let mut out = Vec::new();
        for r in self.graph.into_node(&player) {
            let Some(id) = r.from.element() else { continue };
            let Some((len, from_at, _)) = self.tie_of(id, &player) else { continue };
            if !matches!(self.footing(id), Some(Footing::Loose | Footing::Floating)) {
                continue;
            }
            let Some(was) = self.pose_of(Mover::Element(id)) else { continue };
            let Some(goal) = drawn_to(was, from_at, hand, len) else { continue };
            // Across the ground: as far as it must go for its tie to be no longer than its length.
            let a = from_at.map_or(was.pos, |p| was.to_world(p));
            let dy = hand[1] - a[1];
            let level = (len * len - dy * dy).most(0.0).sqrt();
            let (dx, dz) = (hand[0] - a[0], hand[2] - a[2]);
            let across = (dx * dx + dz * dz).sqrt();
            let far = across - level;
            if far > 1e-3 && across > 1e-6 && goal.finite() {
                out.push((id, [dx / across * far, 0.0, dz / across * far]));
            }
        }
        out
    }

    /// Moves what scripts asked (`Action::Move`), each in order: what each did.
    pub(super) fn move_asked(&mut self, actor: &mut Actor<'_>, moves: &[Asked]) -> Outcome {
        let mut done = Vec::new();
        for m in moves {
            let moved = self.move_solid(m.what, m.to, Some((actor.id, &mut *actor.body)), false);
            if let Mover::Object { owner, id } = m.what
                && let Some(o) = self.objects.get_mut(&(owner, id))
            {
                o.refused = moved.is_err().then_some(Instance { pos: m.to.pos, rot: m.to.rot, scale: m.to.scale, ..o.spawned });
            }
            if let Ok(mv) = moved {
                done.push(mv);
            }
        }
        if done.is_empty() {
            return Outcome::Unchanged(String::new());
        }
        Outcome::Done(Summary { edits: self.edits.len(), elements: self.placed.len(), moved: done, ..Summary::default() })
    }

    /// Keeps the areas' solid dynamic objects (`objects`): where each was spawned.
    pub(super) fn note_area_objects(&mut self) {
        let mut keys: Vec<(u32, u32)> = self.scene.dynamic.iter().filter(|((o, _), l)| crate::scene::is_area_owner(*o) && l.instance.solid).map(|(k, _)| *k).collect();
        keys.sort_unstable();
        for k in keys {
            let inst = self.scene.dynamic[&k].instance;
            self.objects.entry(k).or_insert(ObjectState { spawned: inst, refused: None, points: None });
        }
    }

    /// The areas' and elements' scripts run for `dt` on the world's clock (`TICK_HZ`, at most
    /// `TICKS_PER_FRAME`), told of every player near them (R2): the actor as `ps` (their window's)
    /// says, aiming at `(hit_owner, hit_id)`, the others as their bodies stand; what they ask of
    /// solids is shown or moved (`Action::Move`, as `actor`). What else they did, for the window.
    pub fn tick(&mut self, dt: f32, actor: Actor<'_>, ps: &PlayerState, hit_owner: u32, hit_id: u32) -> Vec<Applied> {
        self.tick_with_presses(dt, actor, ps, (hit_owner, hit_id), &mut Vec::new())
    }

    /// Consume switch presses on the first simulation tick of the frame.
    /// Sub-tick frames leave the original targets in the window's input buffer.
    pub fn tick_with_presses(&mut self, dt: f32, actor: Actor<'_>, ps: &PlayerState, hit: (u32, u32), presses: &mut Vec<super::Gaze>) -> Vec<Applied> {
        let _span = tracing::info_span!("tick").entered();
        // The actor, if in the world (joined by an action, which the log keeps), with what it did to
        // their body since (R1).
        if self.players.contains_key(actor.id) {
            self.bring_in(actor.id, actor.body);
        }
        let tick = 1.0 / TICK_HZ;
        self.clock_owed = (self.clock_owed + dt.most(0.0)).least(TICKS_PER_FRAME as f32 * tick);
        let mut ticks = 0;
        while ticks < TICKS_PER_FRAME && self.clock_owed + 1e-6 >= tick {
            self.clock_owed -= tick;
            ticks += 1;
        }
        let mut ran = Ran::default();
        if ticks > 0 && !presses.is_empty() {
            if !self.tick_open {
                self.apply(Actor { id: actor.id, body: actor.body }, super::Action::BeginTick);
            }
            for gaze in presses.drain(..) {
                if self.has_switch(gaze.hit.0) {
                    ran.effects.push(self.use_switch(Actor { id: actor.id, body: actor.body }, gaze));
                }
            }
        }
        let players = self.seen(actor.id, ps, hit);
        let shown_before = self.changes.layers.len();
        let clock = self.clock;
        self.run_scripts(ticks, &players, &mut ran, Some(&actor));
        // Solo logs already carry the ordinary scripts' effects. Record only the
        // passage of time here, including a final frame with no other actions.
        if ticks > 0 && self.log.is_some() {
            let said = (actor.body.feet, actor.body.size, actor.body.yaw);
            let outcome = super::Outcome::Done(self.summary(""));
            self.write_log(actor.id, said, clock, &super::Action::Advance { ticks }, &outcome, self.composed().revision());
        }
        let effects = self.after_scripts(actor, ran);
        // What the clock moved is drawn between its last two ticks (`LayerChange::Moved`).
        if ticks > 0 {
            for change in &mut self.changes.layers[shown_before..] {
                if let super::LayerChange::Moved { ticked, .. } = change {
                    *ticked = true;
                }
            }
        }
        effects
    }

    /// The scripts run for `ticks` ticks of the clock, told of `players`: what they did and asked,
    /// into `ran`.
    pub(super) fn run_scripts(&mut self, ticks: u32, players: &[crate::Seen], ran: &mut Ran, solo: Option<&Actor<'_>>) {
        // The scripts see the relations they are in as they now are (phase O).
        self.show_relations();
        let tick = 1.0 / TICK_HZ;
        for _ in 0..ticks {
            self.advance_lives(solo);
            ran.ticks += 1;
            let time = self.clock as f32 / TICK_HZ;
            let mut ticked = self.region.region.tick_all(tick, time, players, &mut self.scene);
            let graph = &self.graph;
            ticked.extend(self.runtime.tick_all(tick, time, players, &mut self.scene, &|id| graph.owner_of(id), &mut self.scripts_waiting));
            for a in ticked {
                self.note_asked(a, ran);
            }
        }
    }

    /// What one script asked, sorted into `ran`, the rest of it kept as its effect.
    fn note_asked(&mut self, mut a: Applied, ran: &mut Ran) {
        ran.ties.append(&mut a.ties);
        ran.asked.extend(a.asked.drain(..));
        for k in a.passable.drain(..) {
            ran.solidify.remove(&k);
            self.unsolid.remove(&k);
        }
        ran.solidify.extend(a.solidify.drain(..));
        ran.effects.push(a);
    }

    /// What the scripts asked, done (`run_scripts`): made solid, moved and tied, as `actor`; the
    /// bodies of parts awake stepped as far as the clock ran; what is tied to a player by a length
    /// drawn after them. What else they did, for the window.
    pub(super) fn after_scripts(&mut self, actor: Actor<'_>, mut ran: Ran) -> Vec<Applied> {
        // What was refused becoming solid is asked again, as long as it waits (the door shut while
        // the player stood in its doorway is solid once they step out).
        if ran.ticks > 0 {
            ran.solidify.extend(self.unsolid.keys().copied());
        }
        self.solidify_asked(actor.body, ran.solidify);
        // The bodies of parts awake, stepped as far as the clock ran (phase N), logged.
        if ran.ticks > 0 && self.vehicles_awake() {
            self.apply(Actor { id: actor.id, body: &mut *actor.body }, super::Action::Drive { ticks: ran.ticks });
        }
        if ran.ticks > 0 && self.works_due(ran.ticks) {
            self.apply(Actor { id: actor.id, body: &mut *actor.body }, super::Action::Works { ticks: ran.ticks });
        }
        // What the scripts asked of their relations (phase O), as the actor's.
        let refused = self.ask_ties(Actor { id: actor.id, body: &mut *actor.body }, ran.ties);
        if let Some(why) = refused.into_iter().next() {
            ran.effects.push(Applied { said: Some(why), ..Applied::default() });
        }
        // What is tied to a player by a length is drawn after them (phase O): the actor's, and
        // every other player's (R1).
        if ran.ticks > 0 {
            if !self.taut_toward(actor.id, actor.body).is_empty() {
                self.apply(Actor { id: actor.id, body: &mut *actor.body }, super::Action::Draw);
            }
            let others: Vec<String> = self.players.keys().filter(|p| *p != actor.id).cloned().collect();
            for p in others {
                let Some(mut body) = self.players.get(&p).cloned() else { continue };
                if !self.taut_toward(&p, &body).is_empty() {
                    self.apply(Actor { id: &p, body: &mut body }, super::Action::Draw);
                }
            }
        }
        self.ask_moves(actor, ran.asked);
        ran.effects
    }

    /// How far the world's clock is from its last tick to its next, 0 to 1: where a window draws
    /// what the clock moves (`LayerChange::Moved`'s `ticked`), between where its last two ticks
    /// left it.
    pub fn tick_fraction(&self) -> f32 {
        (self.clock_owed * TICK_HZ).clamp(0.0, 1.0)
    }

    fn use_switch(&mut self, actor: Actor<'_>, gaze: super::Gaze) -> Applied {
        let outcome = self.apply(actor, super::Action::Press { gaze });
        Applied { owner: gaze.hit.0, said: outcome.said().map(str::to_owned), ..Applied::default() }
    }

    /// `F` pressed on `(hit_owner, hit_id)`: the scripts' own answer; what they ask of solids is
    /// shown or moved, as `tick`'s is.
    pub fn interact(&mut self, actor: Actor<'_>, ps: &PlayerState, hit_owner: u32, hit_id: u32) -> Vec<Applied> {
        if self.has_switch(hit_owner) {
            // Solo uses the same logged press as a session, including refusals.
            let gaze = super::Gaze { look: ps.look, aim: ps.aim, hit: (hit_owner, hit_id), using: ps.holding_use };
            return vec![self.use_switch(actor, gaze)];
        }
        let time = self.clock as f32 / TICK_HZ;
        // Every player near is told of, the one who pressed first (R2).
        let players = self.seen(actor.id, ps, (hit_owner, hit_id));
        self.show_relations();
        let mut answers = Vec::new();
        if crate::scene::is_area_owner(hit_owner)
            && let Some(eff) = self.region.region.interact_tile(time, &players, 0, &mut self.scene)
        {
            answers.push(eff);
        }
        answers.extend(self.runtime.interact(time, &players, 0, &mut self.scene));
        let mut ran = Ran::default();
        for a in answers {
            self.note_asked(a, &mut ran);
        }
        let body = actor.body.clone();
        let mut effects = self.after_scripts(actor, ran);
        if effects.is_empty() {
            effects.push(Applied { owner: hit_owner, said: Some(self.why_no_use(&body, ps, hit_owner)), ..Applied::default() });
        }
        effects
    }

    /// What a press of `F` that nothing answered is answered with: what is aimed at and why it does
    /// nothing, a handle a step off, or that there is nothing (hand test, G47: a lamp sawn in two was
    /// pressed again and again, and nothing was said).
    fn why_no_use(&mut self, body: &Body, ps: &PlayerState, hit_owner: u32) -> String {
        let far = body.reach_distance().most(4.0 * body.size);
        let aimed = if self.find(hit_owner).is_some() { Some(hit_owner) } else { self.aimed_at(ps.eye.map(f64::from), ps.look, body.size, far) };
        if let Some(pl) = aimed.and_then(|id| self.find(id)) {
            let name = self.element_name(pl.id);
            let el = self.catalog.get(&pl.module);
            if let Some((el, form)) = el.zip(self.life(pl.id).map(|r| r.value.form)) {
                // Named for what it is by now, if it could be used as something else.
                let now = el.definition.form(form).ok().filter(|f| !f.use_item);
                if let Some(now) = now.filter(|_| el.definition.forms.iter().any(|f| f.use_item)) {
                    return format!("{name} is {} now: it can no longer be used", an(&now.name));
                }
            }
            if !pl.clips.is_empty() {
                return format!("this piece of {name} does nothing by itself");
            }
        }
        if let Some(&(id, control, d)) = self.controls_near(body.feet, 3.0 * body.size.most(0.6)).first() {
            let what = self.control_place(id, control).map_or_else(String::new, |c| c.offer.name);
            return format!("{}'s {what} is {d:.1} m away: stand at it and press F to take hold", self.element_name(id));
        }
        match aimed {
            Some(id) => format!("{} does nothing when it is used", self.element_name(id)),
            None => "there is nothing here to use".into(),
        }
    }

    /// The placed element one `size` tall sees from `from` along `dir`, within `far`.
    fn aimed_at(&mut self, from: [f64; 3], dir: [f32; 3], size: f32, far: f32) -> Option<u32> {
        let drawn = self.scene.raycast_placed_surface(from.map(|c| c as f32), dir, far).map(|(id, t, _)| (id, t));
        let carved = self.raycast_placed_sdf(from, dir, size, far);
        drawn.into_iter().chain(carved).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(id, _)| id)
    }

    /// What one `size` tall who looks from `from` along `dir` would use (`Gaze::hit`): the moving
    /// thing that is first there, by whose it is and its number, if nothing of the SDF is before it.
    /// What has one switch is used by it wherever it is aimed at (hand test, G47: aimed at the post of
    /// a lamp, 9 cm from its switch, `F` did nothing).
    pub fn would_use(&mut self, from: [f64; 3], dir: [f32; 3], size: f32) -> (u32, u32) {
        let from32 = from.map(|c| c as f32);
        let far = size * 12.0;
        let moving = self.scene.raycast_dynamic_owned(from32, dir, far);
        let switched = self.placed.iter().any(|p| self.has_switch(p.id));
        let placed = if switched { self.scene.raycast_placed_surface(from32, dir, far).filter(|h| self.has_switch(h.0)) } else { None };
        let hit = match (moving, placed) {
            (Some(m), Some((id, t, _))) if m.0 == id || t < m.2 => Some((id, 0, t)),
            (None, Some((id, t, _))) => Some((id, 0, t)),
            (m, _) => m,
        };
        // Something moving behind the SDF layer (a carved trunk, the ground) is not what is aimed at:
        // the oak's own triangles, drawn carved, are still whole for this ray.
        let Some((owner, id, t)) = hit else { return (BASE_OWNER, 0) };
        let before = crate::body::look(&mut self.region, from, dir, size, t).ok().flatten().map(|h| {
            let d = [0, 1, 2].map(|a| h[a] - from[a]);
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() as f32
        });
        if before.is_some_and(|d| d < t - size * 0.05) {
            return (BASE_OWNER, 0);
        }
        match self.switch_of(owner) {
            Some(switch) => (owner, switch),
            None => (owner, id),
        }
    }

    /// What scripts asked to become solid again (`Applied::solidify`): made so where it is clear of
    /// everything solid (past `MOVE_TOLERANCE` of its size) and of the player's body; else it stays
    /// passable and waits (`World::tick` asks again once it or the body moved), until it is made so
    /// or the script makes it passable.
    pub fn solidify_asked(&mut self, body: &Body, keys: BTreeSet<(u32, u32)>) {
        if keys.is_empty() {
            return;
        }
        let standing: Vec<[f64; 3]> = std::iter::once(body.feet).chain(self.players.values().map(|b| b.feet)).collect();
        for key in keys {
            let Some(live) = self.scene.dynamic.get(&key) else {
                self.unsolid.remove(&key);
                continue;
            };
            let at = live.instance;
            // Asked again only once it or someone moved.
            if self.unsolid.get(&key).is_some_and(|(was, who)| *was == at && *who == standing) {
                continue;
            }
            let what = Mover::Object { owner: key.0, id: key.1 };
            // Its points as its mesh now is (it may be another mesh than when it was last solid).
            if let Some(o) = self.objects.get_mut(&key) {
                o.points = None;
            }
            let span = self.span_of(what);
            let into = self.depth_in_solids(what).map_or(0.0, |(d, _)| d);
            let (pts, _) = self.points_of(what).unwrap_or_default();
            let pose = Pose::of_instance(&at);
            let world: Vec<[f32; 3]> = pts.iter().map(|&p| pose.to_world(p)).collect();
            // Not on anyone: the body asked about, nor any player in the world (R1).
            let on_body = std::iter::once((body.feet, body.size)).chain(self.players.values().map(|b| (b.feet, b.size))).any(|(feet, size)| {
                let (balls, r) = InTheWay { feet, size }.balls();
                world.iter().any(|p| balls.iter().any(|c| dist(*p, *c) < r))
            });
            if into <= MOVE_TOLERANCE * span && !on_body {
                self.scene.make_solid(key);
                self.unsolid.remove(&key);
                self.dirty = true;
            } else {
                self.unsolid.insert(key, (at, standing.clone()));
            }
        }
    }

    /// What scripts asked of solids: shown where within their band, else asked of the world.
    fn ask_moves(&mut self, actor: Actor<'_>, asked: BTreeMap<(u32, u32), Instance>) {
        let mut moves = Vec::new();
        for (key, inst) in asked {
            let Some(live) = self.scene.dynamic.get(&key) else { continue };
            let rest = live.instance;
            let span = (0..3).map(|a| live.world_hi[a] - live.world_lo[a]).fold(0.0f32, f32::most).most(1e-4);
            if within_band(&rest, &inst, span) {
                self.scene.show_at(key, Some(inst));
                continue;
            }
            if self.objects.get(&key).and_then(|o| o.refused).is_some_and(|r| within_band(&r, &inst, span)) {
                continue;
            }
            if inst.mesh != rest.mesh || inst.scale != rest.scale {
                // A different mesh or size is not a move: it is shown, and it is where it was.
                self.scene.show_at(key, Some(inst));
                continue;
            }
            self.objects.entry(key).or_insert(ObjectState { spawned: rest, refused: None, points: None });
            moves.push(Asked { what: Mover::Object { owner: key.0, id: key.1 }, to: Pose::of_instance(&inst) });
        }
        if !moves.is_empty() {
            self.apply(actor, super::Action::Move { moves });
        }
    }

    /// The areas' objects not where their scenes put them: what a save records (`object`).
    pub fn moved_objects(&self) -> Vec<(u32, u32, Pose)> {
        self.objects
            .iter()
            .filter_map(|(&(o, i), st)| {
                let l = self.scene.dynamic.get(&(o, i))?;
                (crate::scene::is_area_owner(o) && l.instance != st.spawned).then(|| (o, i, Pose::of_instance(&l.instance)))
            })
            .collect()
    }

    /// Puts the areas' objects where a save says they rest.
    pub(super) fn restore_objects(&mut self, saved: &[(u32, u32, Pose)]) {
        for &(o, i, pose) in saved {
            if let Some(live) = self.scene.dynamic.get(&(o, i)) {
                let inst = Instance { pos: pose.pos, rot: pose.rot, scale: pose.scale, ..live.instance };
                self.scene.place_dynamic((o, i), inst);
            }
        }
    }

    /// How far into solids `what` is where it now is: the deepest of its points, past nought
    /// (nought if none is in anything), and what that is. For the law `laws::moves_clear`.
    pub fn depth_in_solids(&mut self, what: Mover) -> Option<(f32, Option<Node>)> {
        let _span = tracing::info_span!("depth_in_solids").entered();
        let pose = self.pose_of(what)?;
        let (local, radii) = self.points_of(what)?;
        let span = self.span_of(what);
        let pts: Vec<[f32; 3]> = local.iter().map(|&p| pose.to_world(p)).collect();
        let mut ex = Except::of(what);
        // What it carries is let through: it rests on it, as it must.
        if let Mover::Element(id) = what {
            ex.elements.extend(self.riders_of(Node::Element(id)).into_iter().map(|(r, _)| r));
        }
        let (d, who) = self.solid_distances(&pts, span.clamp(SMALLEST, LARGEST), span, &ex, &[]);
        let mut worst = (0.0f32, None);
        for i in 0..pts.len() {
            let into = radii[i] - d[i];
            if into > worst.0 {
                worst = (into, Some(who[i].clone()));
            }
        }
        Some(worst)
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::body::Body;
    use crate::edit::{SavedTile, WorldSave};
    use crate::live::{Action, Actor, Outcome};
    use crate::modules::ModuleCheck;
    use crate::Limits;

    fn garden_world() -> World {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let mut save = WorldSave::new("The garden", 7, Vec::new());
        save.tiles = vec![SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 }];
        World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, 1.7).unwrap().0
    }

    #[test]
    fn solid_distances_beyond_and_interior_mesh_limit_match_uncapped() {
        let mut world = garden_world();
        let mut body = Body::standing(&mut world.combined(), [32.0, 5.0, 46.0], 1.7).unwrap();
        let ground = world.ground_height(36.0, 46.0).unwrap();
        // Place a solid pillar on the lawn so we have points inside ground, inside the pillar,
        // near the pillar, and far from both.
        let pillar = match world.apply_settled(
            Actor { id: "local", body: &mut body },
            Action::Place {
                module: "elements/modules/pillar.wasm".into(),
                pos: [36.0, ground, 46.0],
                yaw: 0.0,
                rot: None,
                scale: 1.0,
                fitted: false,
                opening: None,
                seed: Some(7),
                params: Vec::new(),
            },
        ) {
            Outcome::Done(s) => s.added[0],
            other => panic!("place pillar: {other:?}"),
        };
        let p = world.find(pillar).unwrap().pos;
        let pts = vec![
            [p[0], p[1] - 0.1, p[2]], // inside both ground and pillar base
            [p[0], p[1] + 0.5, p[2]], // inside pillar
            [p[0] + 0.6, p[1] + 0.5, p[2]], // near pillar
            [p[0], p[1] + 4.0, p[2]], // far above both
        ];
        let beyond = 0.8f32;
        let ex = Except::default();
        let (uncapped, u_who, u_gave) = world.solid_distances_marked(&pts, 1.7, 5.0, 5.0, None, &ex, &[]);
        let (capped, c_who, c_gave) = world.solid_distances_marked(&pts, 1.7, beyond, beyond, Some(beyond), &ex, &[]);
        for i in 0..pts.len() {
            if uncapped[i] < beyond {
                assert!((capped[i] - uncapped[i]).abs() < 1e-5, "pt {i}: capped {} != uncapped {}", capped[i], uncapped[i]);
                assert_eq!(c_who[i], u_who[i], "pt {i} who");
                assert_eq!(c_gave[i], u_gave[i], "pt {i} gave");
            } else {
                assert_eq!(capped[i], beyond, "pt {i}: past beyond must be capped at {beyond}");
            }
        }
        assert!(capped[0] < 0.0 && capped[1] < 0.0, "interior points remain negative: {capped:?}");
    }
}
