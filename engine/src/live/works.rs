//! What turns what (ISLAND_PLAN.md, I5): an engine fitted in a socket drives the parts that socket
//! names, for as long as it has something to burn; a wheel hung in running water, or an engine, turns
//! the shaft that ends at another's; and that drives a mill, which saws what wood lies on its bed
//! into pieces. What fits and what drives is known by what the pieces say of themselves (`Gear`),
//! never by whose module they are, and what is sawn by what it is of.
//!
//! It goes by itself, on the world's clock: `Action::Works`, asked for the ticks that ran whenever a
//! mill's beat fell in them. No one's to undo. What is under way (how far a cut is, what is burnt,
//! what is dust) is in the element's `Condition`, and saved. What turns what is a tie of the engine's
//! own (`TURNS`), so a script sees it and turns what it draws; the tie shows it and decides nothing.

use super::action::{Actor, Outcome};
use super::moves::TICK_HZ;
use super::condition::Cutting;
use super::moves::{Mover, Pose};
use super::partition::PartitionCut;
use super::World;
use crate::compose::PlacementTransform;
use crate::cut::ClipPlane;
use crate::gear::Mill;
use crate::graph::{Cardinality, Data, Declaration, Ends, Kind, KindName, Lasting, Node, OnCut, Relation, Values};
use crate::math::{self, Exact, cross3, dot3, sub3};
use crate::physics::material_props;
use crate::{Material, PartInput, PartKind, PartSpec, Parts};

/// How much of what an engine burns it turns into work.
pub const EFFICIENCY: f32 = 0.25;
/// What a kilogram of dry wood gives as it burns (joules).
pub const WOOD_BURNS: f32 = 16.0e6;

/// How often a mill goes on (ticks), each at its own turn.
const BEAT: u32 = 15;
/// How often it is asked anew whether a wheel is in running water, while it turns nothing.
const LOOKS: u32 = 240;
/// How far a mill draws what lies on it along, each beat (metres).
const FEED: f32 = 0.08;
/// What sawing takes for each cubic metre the blade makes dust of (joules).
const SAWING: f32 = 20.0e6;
/// What is left shorter than this share of a piece's length is no longer cut.
const STUMP: f32 = 0.25;
/// Two shafts are coupled whose ends are no farther apart than this (metres), and whose ways are in one
/// line to within some ten degrees.
const COUPLED: f32 = 0.15;
const IN_LINE: f32 = 0.985;
/// How fast water runs for the slope of its top (Manning's rule for a brook half a metre deep), and
/// the fastest it is taken to run (m/s).
const RUNS: f32 = 18.0;
const FASTEST: f32 = 4.0;
/// How much of what the water that meets a wheel's blades carries, the wheel gives.
const WHEEL_GIVES: f32 = 0.35;

/// The engine's own tie: `from` turns `to`; or, to the terrain, is turned by the water there.
pub const TURNS: &str = "engine/turns";

fn turns() -> Kind {
    Kind::Declared(KindName::new(TURNS).expect("a kind's name"))
}

fn turns_kind() -> Declaration {
    Declaration {
        name: KindName::new(TURNS).expect("a kind's name"),
        from: Ends::ELEMENT,
        to: Ends::ELEMENT | Ends::TERRAIN,
        cardinality: Cardinality::Many,
        holds_up: false,
        moves_with: false,
        acyclic: false,
        on_cut: OnCut::Ends,
        on_remove: Lasting::Ends,
        on_move: Lasting::Ends,
        length: false,
        values: 0,
    }
}

/// Whether the turn of `id`, once every `every` ticks, came in the `ticks` ticks up to `clock`.
pub(super) fn beats(id: u32, clock: u64, ticks: u32, every: u32) -> bool {
    let (every, at) = (u64::from(every), clock + u64::from(id));
    at / every != at.saturating_sub(u64::from(ticks)) / every
}

/// How much stronger what is made `scale` times its size is, in the world (`vehicle::power_to`).
fn strength_of(scale: f32) -> f32 {
    scale * scale * scale * scale * scale
}

/// An engine at work over some ticks, burning `joules` a tick.
pub(super) struct Burning {
    pub engine: u32,
    joules: u64,
}

impl Burning {
    /// What it burns over `ticks` ticks.
    pub(super) fn over(&self, ticks: u32) -> u64 {
        self.joules * u64::from(ticks)
    }
}

impl World {
    /// What the engine of the element `id` still holds and holds at most (joules), if it is one.
    pub fn fuel(&self, id: u32) -> Option<(u64, u64)> {
        let engine = self.runtime.gear_of(id)?.engine?;
        let most = u64::from(engine.holds) * 1000;
        let has = self.conditions.get(id).and_then(|c| c.fuel).unwrap_or(u64::from(engine.starts) * 1000);
        Some((has.min(most), most))
    }

    /// `Action::Fuel`: wood from the actor's pack put into the engine of the element `id`, which is
    /// within their reach or in their hand: no more than it has room for. Burnt or not, it does not
    /// come back.
    pub(super) fn refuel(&mut self, actor: &Actor<'_>, id: u32, kg: f32) -> Outcome {
        let name = self.element_name(id);
        let Some((has, most)) = self.fuel(id) else { return Outcome::Denied(format!("{name} burns nothing")) };
        if let Err(why) = self.may_relate(actor.id, &crate::graph::Node::Element(id)) {
            return Outcome::Denied(why);
        }
        let by_me = self.held_by(actor.id).is_some_and(|h| h.has(id));
        if self.is_held(id) && !by_me {
            return Outcome::Denied(format!("{name} is being carried by someone else"));
        }
        if !by_me && let Some(why) = self.out_of_reach(actor.body, id) {
            return Outcome::Denied(why);
        }
        let room = (most - has) as f32 / WOOD_BURNS;
        let kg = if self.counts_material() { kg.least(self.inventory(actor.id).get(Material::Wood)) } else { kg }.least(room);
        let joules = if kg > 0.0 { (kg * WOOD_BURNS) as u64 } else { 0 };
        if joules == 0 {
            return Outcome::Denied(if room * WOOD_BURNS < 1.0 { format!("{name} holds all it can") } else { "no wood in the pack to burn".into() });
        }
        if self.counts_material() {
            self.record_inventory(actor.id, Material::Wood, -kg);
        }
        self.conditions.change(id, |c| c.fuel = Some((has + joules).min(most)));
        self.dirty = true;
        Outcome::Done(self.summary(format!("put {} of wood into {name}: it holds {:.1} of {:.1} MJ", crate::cut::format_mass(kg), (has + joules) as f32 / 1e6, most as f32 / 1e6)))
    }

    /// `joules` of what the engine `id` holds burnt.
    pub(super) fn burn(&mut self, id: u32, joules: u64) {
        if joules > 0 && let Some((has, _)) = self.fuel(id) {
            self.conditions.change(id, |c| c.fuel = Some(has.saturating_sub(joules)));
            self.dirty = true;
        }
    }

    /// How strong the engine of the element `id` is at its most (watts in the world).
    fn engine_watts(&self, id: u32) -> f32 {
        let watts = self.runtime.gear_of(id).and_then(|g| g.engine).map_or(0.0, |e| e.watts);
        watts * strength_of(self.find(id).map_or(1.0, |p| p.scale))
    }

    /// What an engine asked for `watts` gives over `ticks` ticks, and what it burns each: less than is
    /// asked, if that is all it has.
    pub(super) fn engine_gives(&self, id: u32, watts: f32, ticks: u32) -> (f32, Burning) {
        let watts = watts.least(self.engine_watts(id));
        let has = self.fuel(id).map_or(0, |f| f.0) / u64::from(ticks.max(1));
        // Whole joules: never less than it does.
        let asks = if watts > 0.0 { ((watts / EFFICIENCY / TICK_HZ).ceil() as u64).max(1) } else { 0 };
        let joules = asks.min(has);
        (if joules == 0 { 0.0 } else { watts * joules as f32 / asks as f32 }, Burning { engine: id, joules })
    }

    /// `parts` of the element `id` with a motor for each engine fitted in it, as strong as it is asked
    /// (`inputs`) and has something to burn for over `ticks` ticks. A socket that drives parts is
    /// their motor, empty or not: nothing else turns them.
    pub(super) fn with_engines(&self, id: u32, mut parts: Parts, inputs: &[PartInput], ticks: u32) -> (Parts, Vec<Burning>) {
        let mut burning = Vec::new();
        let sockets: Vec<(u16, u32)> = self.runtime.gear_of(id).map(|g| g.sockets.iter().filter(|s| s.drives != 0).map(|s| (s.id, s.drives)).collect()).unwrap_or_default();
        if sockets.is_empty() {
            return (parts, burning);
        }
        let pieces = self.pieces_of(id);
        for (socket, drives) in sockets {
            let share = inputs.iter().filter(|i| i.part < 32 && drives >> i.part & 1 == 1).map(|i| i.throttle.abs()).fold(0.0, f32::most);
            let engine = pieces.iter().find(|(s, _)| *s == socket).map(|p| p.1).filter(|&e| self.fuel(e).is_some());
            let mut power = 0.0;
            if let Some(engine) = engine.filter(|_| share > 0.0) {
                let (watts, burns) = self.engine_gives(engine, share.least(1.0) * self.engine_watts(engine), ticks);
                // `power_to` gives a part all of its motor's, reckoned in the body's own frame, and the
                // part does as much of that as it is asked.
                power = watts / share.least(1.0) / strength_of(self.find(id).map_or(1.0, |p| p.scale));
                burning.push(burns);
            }
            parts.parts.push(PartSpec { kind: PartKind::Motor, at: [0.0; 3], axis: [0.0, 1.0, 0.0], size: [0.0; 3], mass: 0.0, power, drives, steers: 0.0, brakes: false });
        }
        (parts, burning)
    }

    /// Whether anything of `Action::Works` is due in the `ticks` ticks that ran.
    pub(super) fn works_due(&self, ticks: u32) -> bool {
        !self.wakes.bearing.is_empty() || !self.due_fires(ticks).is_empty() || !self.due_mills(ticks).is_empty() || !self.due_wheels(ticks).is_empty()
    }

    fn due_mills(&self, ticks: u32) -> Vec<u32> {
        let mut ids = self.runtime.geared(|g| !g.mills.is_empty());
        ids.retain(|&id| beats(id, self.clock, ticks, BEAT) && !self.is_held(id));
        ids
    }

    fn due_wheels(&self, ticks: u32) -> Vec<u32> {
        let mut ids = self.runtime.geared(|g| g.wheel.is_some());
        ids.retain(|&id| beats(id, self.clock, ticks, LOOKS) && !self.is_held(id));
        ids
    }

    /// `Action::Works`: what the world does by itself, over the `ticks` ticks that ran.
    pub(super) fn works(&mut self, ticks: u32) -> Outcome {
        let mut summary = self.summary("");
        summary.said = None;
        let mut any = self.bring_up(&mut summary);
        for id in self.due_fires(ticks) {
            self.burn_on(id, &mut summary);
            any = true;
        }
        for id in self.due_wheels(ticks) {
            let wet = self.wheel_watts(id) > 0.0;
            any |= self.shows_turning(id, Node::Terrain, wet);
        }
        for id in self.due_mills(ticks) {
            let mills = self.runtime.gear_of(id).map(|g| g.mills.clone()).unwrap_or_default();
            // One blade at a time: what it is at is the element's (`Condition::cut`).
            for m in &mills {
                if self.mill(id, m, &mut summary) {
                    any = true;
                    break;
                }
            }
        }
        if any { Outcome::Done(summary) } else { Outcome::Unchanged(String::new()) }
    }

    /// Ties `from` to `to`, that it turns it, or ends that: whether it was otherwise.
    fn shows_turning(&mut self, from: u32, to: Node, does: bool) -> bool {
        let had = self.graph.from_node(turns(), &Node::Element(from)).find(|r| r.to == to);
        match (had, does) {
            (Some(tie), false) => {
                self.unrelate(&tie);
                true
            }
            (None, true) => {
                let tie = Values::new(&[], None, None).map(|v| Relation { kind: turns(), from: Node::Element(from), to, data: Data::Declared(v) });
                let Ok(tie) = tie else { return false };
                if self.graph.declare(turns_kind()).is_err() || self.graph.declared_len() >= crate::graph::MOST_DECLARED || self.graph.admits(&tie).is_err() {
                    return false;
                }
                self.relate(tie);
                true
            }
            _ => false,
        }
    }

    /// How strong the wheel of the element `id` turns where it hangs (watts): by how fast the water at
    /// its lowest blades runs across its axle, as the slope of the water's top there says. Nought
    /// out of the water, or in water that stands.
    pub fn wheel_watts(&mut self, id: u32) -> f32 {
        let (Some(wheel), Some(tf)) = (self.runtime.gear_of(id).and_then(|g| g.wheel), self.find(id).map(|p| p.transform())) else { return 0.0 };
        let axle = tf.local_to_world_dir(wheel.axle);
        let r = wheel.radius * tf.scale;
        let down = [0.0, -1.0, 0.0];
        let across = cross3(axle, down);
        // An axle on end turns in no brook.
        let l = math::len3(across);
        if l < 0.7 {
            return 0.0;
        }
        let across = across.map(|c| c / l);
        let hub = tf.local_to_world_point(wheel.at);
        let foot = [hub[0], hub[1] - 0.9 * r, hub[2]];
        let Some(top) = self.water_top(foot) else { return 0.0 };
        // The slope of its top as far to either side as there is water, a metre at most.
        let reach = (2.0 * r).clamp(0.2, 1.0);
        let along = |k: f32| [0, 1, 2].map(|a| foot[a] + across[a] * k * reach);
        let (before, after) = (self.water_top(along(-1.0)), self.water_top(along(1.0)));
        let slope = match (before, after) {
            (Some(b), Some(a)) => (b - a).abs() / (2.0 * reach),
            (Some(o), None) | (None, Some(o)) => (o - top).abs() / reach,
            (None, None) => 0.0,
        };
        // Water that stands is laid level: a thousandth is no slope.
        if slope < 1e-3 {
            return 0.0;
        }
        let v = (RUNS * slope.sqrt()).least(FASTEST);
        WHEEL_GIVES * 0.5 * crate::physics::WATER_DENSITY * wheel.area * tf.scale * tf.scale * v * v * v
    }

    /// How high the water's top is over `p`, if `p` is in water.
    fn water_top(&mut self, p: [f32; 3]) -> Option<f32> {
        let mut out = Vec::new();
        let mut marked = crate::compose::Marked { skip: &[], water: true, who: Vec::new() };
        self.region.sample_marked(&[p], 1.0, &mut out, &mut marked).ok()?;
        let a = out.first()?;
        (a.material == Material::Water && a.distance < 0.0).then_some(p[1] - a.distance)
    }

    /// What turns the shaft `shaft` of the element `id`: the elements whose own turning shafts end at
    /// it, in line with it, in order.
    fn turned_by(&self, id: u32, shaft: u16) -> Vec<u32> {
        let (Some(gear), Some(tf)) = (self.runtime.gear_of(id), self.find(id).map(|p| p.transform())) else { return Vec::new() };
        let Some(s) = gear.shafts.iter().find(|s| s.id == shaft && !s.gives) else { return Vec::new() };
        let (at, way) = (tf.local_to_world_point(s.at), tf.local_to_world_dir(s.along));
        let (lo, hi) = (at.map(|c| c - 1.0), at.map(|c| c + 1.0));
        let mut near = self.scene.solid_placed_overlapping(lo, hi);
        near.sort_unstable();
        near.retain(|&e| e != id && !self.is_held(e) && self.ends_at(e, at, way) > 0);
        near
    }

    /// How many of the shafts by which `e` turns another's end at `at`, met the way `way`.
    fn ends_at(&self, e: u32, at: [f32; 3], way: [f32; 3]) -> usize {
        let (Some(gear), Some(tf)) = (self.runtime.gear_of(e), self.find(e).map(|p| p.transform())) else { return 0 };
        gear.shafts
            .iter()
            .filter(|s| s.gives && math::len3(sub3(tf.local_to_world_point(s.at), at)) <= COUPLED && dot3(tf.local_to_world_dir(s.along), way) <= -IN_LINE)
            .count()
    }

    /// The engine that is, or is fitted in, the element `id`, if any.
    fn engine_in(&self, id: u32) -> Option<u32> {
        std::iter::once(id).chain(self.pieces_of(id).into_iter().map(|p| p.1)).find(|&e| self.fuel(e).is_some())
    }

    /// How many mills the element `id` turns by its shafts that have something on them to cut.
    fn turns_how_many(&self, id: u32) -> usize {
        self.graph.from_node(turns(), &Node::Element(id)).filter(|r| r.to.clone().element().is_some()).count().max(1)
    }

    /// Goes on with the mill `m` of the element `id` for one beat: whether anything changed.
    fn mill(&mut self, id: u32, m: &Mill, summary: &mut super::action::Summary) -> bool {
        let cutting = self.conditions.get(id).and_then(|c| c.cut);
        let Some(of) = self.on_the_bed(id, m) else {
            let stopped = self.stop_turning(id);
            if cutting.is_some() {
                self.conditions.change(id, |c| c.cut = None);
                self.dirty = true;
            }
            return stopped || cutting.is_some();
        };
        // What turns it: an engine of its own, or whatever ends at its shaft.
        let from: Vec<u32> = if m.shaft == 0 { self.engine_in(id).into_iter().collect() } else { self.turned_by(id, m.shaft) };
        let most = m.watts * strength_of(self.find(id).map_or(1.0, |p| p.scale));
        let (mut watts, mut burns) = (0.0f32, Vec::new());
        let mut changed = self.stop_turning_but(id, &from);
        for e in from {
            let mut gives = 0.0;
            if self.runtime.gear_of(e).is_some_and(|g| g.wheel.is_some()) {
                gives += self.wheel_watts(e) / self.turns_how_many(e) as f32;
            }
            if let Some(engine) = self.engine_in(e) {
                let share = self.engine_watts(engine) / self.turns_how_many(e) as f32;
                let (own, b) = self.engine_gives(engine, (most - watts - gives).most(0.0).least(share), BEAT);
                gives += own;
                burns.push(b);
            }
            if e != id && self.pieces_of(id).iter().all(|p| p.1 != e) {
                changed |= self.shows_turning(e, Node::Element(id), gives > 0.0);
            }
            watts += gives;
        }
        let joules = (watts.least(most) * BEAT as f32 / TICK_HZ) as u64;
        if joules == 0 {
            return changed;
        }
        for b in burns {
            self.burn(b.engine, b.over(BEAT));
        }
        self.dirty = true;
        // First it is drawn to where it is to be cut, then cut.
        let Some(at) = self.bed_frame(id, m, of) else { return changed };
        match cutting.filter(|c| c.of == of) {
            None => {
                let by = at.blade + 0.5 * at.kerf + at.length - at.lead;
                if by.abs() > 1e-3 && self.draws_along(of, at.way.map(|c| c * by.clamp(-FEED, FEED)), summary) {
                    return true;
                }
                // There, or stopped short of it: cut where it lies, if the blade meets it.
                if at.lead < at.blade + at.kerf || at.tail > at.blade - at.kerf {
                    return changed;
                }
                let Some(needs) = self.takes_to_cut(of, at.way, at.at, at.kerf) else { return changed };
                self.conditions.change(id, |c| c.cut = Some(Cutting { of, needs, done: joules.min(needs) }));
            }
            Some(c) if c.done + joules < c.needs => self.conditions.change(id, |k| k.cut = Some(Cutting { done: c.done + joules, ..c })),
            Some(_) => {
                self.conditions.change(id, |k| k.cut = None);
                self.saw_through(id, m, of, &at, summary);
            }
        }
        true
    }

    /// The ties by which anything turns the element `id` ended: whether there were any.
    fn stop_turning(&mut self, id: u32) -> bool {
        self.stop_turning_but(id, &[])
    }

    fn stop_turning_but(&mut self, id: u32, but: &[u32]) -> bool {
        let ties: Vec<Relation> = self.graph.to_node(turns(), &Node::Element(id)).filter(|r| r.from.clone().element().is_some_and(|e| !but.contains(&e))).collect();
        ties.iter().for_each(|t| self.unrelate(t));
        !ties.is_empty()
    }

    /// What lies on the bed of the mill `m` of `id` to be cut: loose wood resting on it, reaching into
    /// the bed's box, longer than a piece, that whoever owns the mill may cut. The first by its id.
    fn on_the_bed(&mut self, id: u32, m: &Mill) -> Option<u32> {
        let who = self.owner_of(id).map(str::to_string);
        self.graph.resting_on(id).into_iter().find(|&e| {
            let sawn = self.physics_of(e).is_some_and(|p| !p.rooted && (0..Material::ALL.len()).all(|k| p.material_mask >> k & 1 == 0 || material_props(Material::ALL[k]).fibrous));
            if !sawn || self.is_vehicle(e) || !self.goes_along(e).is_empty() || self.fitted_in(e).is_some() {
                return false;
            }
            let Some(at) = self.bed_frame(id, m, e) else { return false };
            if !at.on_bed || at.lead - at.tail <= at.length * (1.0 + STUMP) + at.kerf {
                return false;
            }
            match &who {
                Some(who) => self.may_relate(who, &Node::Element(e)).is_ok(),
                None => self.owner_of(e).is_none() && !self.is_locked(e),
            }
        })
    }

    /// Where `of` lies on the bed of the mill `m` of `id`, along the way it is drawn.
    fn bed_frame(&mut self, id: u32, m: &Mill, of: u32) -> Option<Lies> {
        let (bed, it) = (self.find(id)?.transform(), self.find(of)?.transform());
        let (points, _) = self.body_points(of)?;
        let way = bed.local_to_world_dir(m.along);
        let (mut lead, mut tail, mut on_bed) = (f32::NEG_INFINITY, f32::INFINITY, false);
        for p in points {
            let w = it.local_to_world_point(p);
            lead = lead.most(dot3(w, way));
            tail = tail.least(dot3(w, way));
            let b = bed.world_to_local_point(w);
            on_bed |= (0..3).all(|a| b[a] >= m.low[a] && b[a] <= m.high[a]);
        }
        let at = bed.local_to_world_point(m.blade);
        Some(Lies { way, at, blade: dot3(at, way), lead, tail, on_bed, kerf: m.kerf * bed.scale, length: m.length * bed.scale })
    }

    /// Draws `of` by `by` along its bed: whether it went at all.
    fn draws_along(&mut self, of: u32, by: [f32; 3], summary: &mut super::action::Summary) -> bool {
        let Some(from) = self.pose_of(Mover::Element(of)) else { return false };
        // Over what it lies on, not through its bumps; and where that holds it, lifted out of it first: what
        // rests may be as deep in what bears it as `STAND_TOLERANCE` lets it (a log in the groove
        // between two rails stood there for good).
        let over = 0.1 * math::len3(by);
        let deep = super::falls::STAND_TOLERANCE * self.span_of(Mover::Element(of));
        let mut drawn = None;
        for up in [over, over.most(1.5 * deep)] {
            if up > over && self.move_solid(Mover::Element(of), Pose { pos: [from.pos[0], from.pos[1] + up, from.pos[2]], ..from }, None, false).is_err() {
                break;
            }
            let to = Pose { pos: [from.pos[0] + by[0], from.pos[1] + by[1] + up, from.pos[2] + by[2]], ..from };
            if let Ok(moved) = self.move_solid(Mover::Element(of), to, None, false) {
                drawn = Some((moved, up));
                break;
            }
        }
        let Some((moved, up)) = drawn else { return false };
        let went = math::len3(sub3(moved.to, moved.from));
        summary.moved.push(moved);
        if let Some(now) = self.pose_of(Mover::Element(of)) {
            let down = Pose { pos: [now.pos[0], now.pos[1] - 2.0 * up, now.pos[2]], ..now };
            if let Ok(m) = self.move_solid(Mover::Element(of), down, None, false) {
                summary.moved.push(m);
            }
        }
        self.settle_relations(of);
        self.pending.mend.insert(of);
        self.pending.unsteady.insert(of);
        went > 0.25 * math::len3(by)
    }

    /// The plane across `of` at the world point `at`, facing `way`, in its own frame, moved `by` metres on.
    fn plane_in(tf: PlacementTransform, way: [f32; 3], at: [f32; 3], by: f32) -> ClipPlane {
        let n = tf.world_to_local_dir(way);
        ClipPlane::new(n, dot3(n, tf.world_to_local_point([0, 1, 2].map(|a| at[a] + way[a] * by))))
    }

    /// The work a cut `kerf` wide through `of` takes there (joules): by how much of it the blade is to
    /// make dust of.
    fn takes_to_cut(&self, of: u32, way: [f32; 3], at: [f32; 3], kerf: f32) -> Option<u64> {
        let tf = self.find(of)?.transform();
        // A slice as wide as the blade is thin for its solid to be weighed by: ten times as wide, a tenth.
        let wide = 10.0 * kerf;
        let (a, b) = (Self::plane_in(tf, way, at, -0.5 * wide), Self::plane_in(tf, way, at, 0.5 * wide));
        let slice = crate::cut::clip_scene(self.runtime.local_scene_of(of)?, &[a, b.flipped()]);
        let volume = crate::cut::ObjectPhysics::compute(&slice, tf.scale).local_volume_m3 * tf.scale * tf.scale * tf.scale * 0.1;
        (volume > 0.0).then_some(((volume * SAWING) as u64).max(1))
    }

    /// `of` sawn through on the mill `m` of `id`: the piece before the blade comes off the bed's end,
    /// the rest stays on it, and what the blade took is dust.
    fn saw_through(&mut self, id: u32, m: &Mill, of: u32, at: &Lies, summary: &mut super::action::Summary) {
        let (Some(tf), Some(was)) = (self.find(of).map(|p| p.transform()), self.physics_of(of)) else { return };
        let plane = Self::plane_in(tf, at.way, at.at, -0.5 * at.kerf);
        let cut = PartitionCut::Plane { plane, nudge: None, kerf: at.kerf / tf.scale };
        let Ok(res) = self.partition_element(of, cut, false, None) else { return };
        let (rest, piece) = (res.lower_id, res.upper_id);
        summary.removed.push(of);
        summary.added.extend([rest, piece]);
        let left: f32 = [rest, piece].iter().filter_map(|&e| self.physics_of(e)).map(|p| p.world_mass_kg).sum();
        let dust = ((was.world_mass_kg - left).most(0.0) * 1e6) as u64;
        self.conditions.change(id, |c| c.dust += dust);
        // Off the bed's end, wherever there is room there; else it lies in the way of the next.
        if let (Some(bed), Some(from)) = (self.find(id).map(|p| p.transform()), self.find(piece).map(|p| p.transform())) {
            let end = [m.low, m.high].map(|c| dot3(bed.local_to_world_point(c), at.way));
            let by = end[0].most(end[1]) + 0.05 - at.blade;
            let to = PlacementTransform { pos: [0, 1, 2].map(|a| from.pos[a] + at.way[a] * by), ..from };
            if let Ok(to) = self.place_among(piece, to, &[]) {
                self.relocate_placed(piece, to, None);
                self.settle_relations(piece);
            }
        }
        for e in [rest, piece] {
            self.pending.reshaped.insert(e);
            self.pending.unsteady.insert(e);
        }
    }
}

/// How something lies on a mill's bed, in metres along the way it is drawn.
struct Lies {
    way: [f32; 3],
    at: [f32; 3],
    blade: f32,
    /// Where it begins and ends, foremost and hindmost.
    lead: f32,
    tail: f32,
    on_bed: bool,
    kerf: f32,
    length: f32,
}
