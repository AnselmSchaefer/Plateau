//! Seats, controls, and what a character can work (`WORLD_PLAN.md`, phase M): an element says, as
//! data, what it offers a character (`Affordances`: seats and controls); the engine matches the two
//! and carries what each does to the other. Neither module calls the other.
//!
//! - **Matching**: a character takes a seat it fits (its height and weight within the seat's,
//!   within reach, the seat free) and works a control it can (its height within the control's,
//!   from the control's seat or standing within its reach, no one else working it). Refused, the
//!   engine says why: a tiny is told a person's bench is for 1.0 to 2.4 m, and it is 1.7 cm.
//! - **Actions**: `Sit`, `Work` and `Leave`, logged and replayed. While a character works a
//!   control its input goes to the element (`control`), whose commands the engine clamps: `propel`
//!   moves the whole element through the one move (afloat as water lets it, over the ground as a
//!   shove does), carrying who sits in it or works it; `jolt` tells who sits in a seat what befalls
//!   them, and they hold on or are thrown out as their grip lets them.
//! - **In the graph**: `seated_in` and `works` (a player → the element, with the seat or control),
//!   ended by `Leave`, by the element cut apart, carried or removed, and by the character no longer
//!   fitting (`Become`).

use super::action::{Actor, Outcome, Summary};
use super::moves::{Mover, Pose};
use super::World;
use crate::body::{Body, Seat};
use crate::graph::{Data, Kind, Node, Relation};
use crate::laws::length;
use crate::physics::{BuoyancyState, compute_buoyancy, step_floating_move};
use crate::{ControlOffer, Inputs, PlayerState, SeatOffer, math};
use crate::math::Exact;

/// A seat as it is in the world: its offer held to the element's size, its top, which way the one
/// sitting faces (a body's yaw), and the element's name.
#[derive(Clone, Debug, PartialEq)]
pub struct SeatPlace {
    pub offer: SeatOffer,
    pub at: [f32; 3],
    pub facing: f32,
}

/// A control as it is in the world: its offer held to the element's size, and where it is reached.
#[derive(Clone, Debug, PartialEq)]
pub struct ControlPlace {
    pub offer: ControlOffer,
    pub at: [f32; 3],
}

/// The most a held-on sitter takes of a jolt, in metres a second per square root of its height in
/// metres, with no grip; each unit of grip lets it hold on to five times more.
const HOLDS: f32 = 1.2;
/// How high a sitter's head reaches above their seat, as a share of their height (their eye at
/// `body::SEATED_EYE`, and the crown of the head above it).
const SITTING: f32 = 0.6;
const GRIP_HOLDS: f32 = 5.0;

/// How a body's yaw is reckoned from a way it faces across the ground.
fn yaw_of(way: [f32; 3]) -> f32 {
    math::atan2(-way[0], -way[2])
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// How many rows of points someone seated is touched by, from their head down to their chest.
const ROWS: usize = 5;

impl World {
    /// Seat `seat` of the element `id` as it is now, if it offers it (not carried, not cut apart).
    pub fn seat_place(&self, id: u32, seat: u32) -> Option<SeatPlace> {
        let offer = self.runtime.affordances_of(id)?.seats.get(seat as usize)?.clone();
        let tf = self.find(id)?.transform();
        let s = tf.scale;
        let way = tf.local_to_world_dir([-math::sin(offer.facing), 0.0, -math::cos(offer.facing)]);
        let at = tf.local_to_world_point(offer.at);
        Some(SeatPlace {
            at,
            facing: yaw_of(way),
            offer: SeatOffer { shortest: offer.shortest * s, tallest: offer.tallest * s, heaviest: offer.heaviest * s * s * s, ..offer },
        })
    }

    /// The outside of whoever sits in `id` (at scale `scale`), as points of its own frame (unscaled),
    /// each with the way it faces: each sitter upright from their seat to the top of their head
    /// (`SITTING` of their height), as wide as their body (`body::RADIUS`), the head's top, and their
    /// sides from there down to the chest, so close that no bar passes between two. A body of parts
    /// touches by them as by its own: an arch too low for its rower stops the boat. `actor`, if they
    /// sit in it, is as tall as their body; others as the world keeps theirs.
    pub(super) fn sitters_points(&self, id: u32, actor: Option<(&str, f32)>, scale: f32) -> Vec<([f32; 3], [f32; 3])> {
        let Some(seats) = self.runtime.affordances_of(id).map(|a| &a.seats) else { return Vec::new() };
        let inv = 1.0 / scale.most(1e-6);
        let mut out = Vec::new();
        for r in self.graph.to_node(Kind::SeatedIn, &Node::Element(id)) {
            let (Node::Player(p), Data::Seat(k)) = (&r.from, r.data) else { continue };
            let Some(seat) = seats.get(k as usize) else { continue };
            let size = match actor {
                Some((a, size)) if a == p => size,
                _ => self.players.get(p).map_or(crate::SIZES[1].1, |b| b.size),
            };
            let (h, w) = (size * inv, crate::body::RADIUS * size * inv);
            let top = seat.at[1] + SITTING * h;
            let (head, chest) = (top - w, seat.at[1] + 0.5 * (SITTING * h));
            out.push(([seat.at[0], top, seat.at[2]], [0.0, 1.0, 0.0]));
            for row in 0..ROWS {
                let y = head + (chest - head) * row as f32 / (ROWS - 1) as f32;
                for (x, z) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    out.push(([seat.at[0] + x * w, y, seat.at[2] + z * w], [x, 0.0, z]));
                }
            }
        }
        out
    }

    /// Control `control` of the element `id` as it is now.
    pub fn control_place(&self, id: u32, control: u32) -> Option<ControlPlace> {
        let offer = self.runtime.affordances_of(id)?.controls.get(control as usize)?.clone();
        let tf = self.find(id)?.transform();
        let s = tf.scale;
        Some(ControlPlace { at: tf.local_to_world_point(offer.at), offer: ControlOffer { reach: offer.reach * s, shortest: offer.shortest * s, tallest: offer.tallest * s, ..offer } })
    }

    /// Where `player` sits: the element and the seat.
    pub fn seat_of(&self, player: &str) -> Option<(u32, u32)> {
        let r = self.graph.from_node(Kind::SeatedIn, &Node::Player(player.to_string())).next()?;
        match (r.to, r.data) {
            (Node::Element(id), Data::Seat(k)) => Some((id, k)),
            _ => None,
        }
    }

    /// What `player` works: the element and the control.
    pub fn work_of(&self, player: &str) -> Option<(u32, u32)> {
        let r = self.graph.from_node(Kind::Works, &Node::Player(player.to_string())).next()?;
        match (r.to, r.data) {
            (Node::Element(id), Data::Control(k)) => Some((id, k)),
            _ => None,
        }
    }

    /// Who sits in seat `seat` of `id`.
    pub fn sitter_of(&self, id: u32, seat: u32) -> Option<String> {
        self.graph.to_node(Kind::SeatedIn, &Node::Element(id)).find(|r| r.data == Data::Seat(seat)).and_then(|r| match r.from {
            Node::Player(p) => Some(p),
            _ => None,
        })
    }

    /// Who works `id`.
    pub fn worker_of(&self, id: u32) -> Option<String> {
        self.graph.to_node(Kind::Works, &Node::Element(id)).next().and_then(|r| match r.from {
            Node::Player(p) => Some(p),
            _ => None,
        })
    }

    /// The seats a body might take, nearest first: every seat offered within `far` of its feet, as
    /// `(element, seat, how far)`. Whether it fits is `Sit`'s to say.
    pub fn seats_near(&self, feet: [f64; 3], far: f32) -> Vec<(u32, u32, f32)> {
        let f = feet.map(|c| c as f32);
        let mut out = Vec::new();
        for id in self.runtime.offering() {
            let n = self.runtime.affordances_of(id).map_or(0, |a| a.seats.len());
            for k in 0..n as u32 {
                if let Some(p) = self.seat_place(id, k) {
                    let d = dist(p.at, f);
                    if d <= far {
                        out.push((id, k, d));
                    }
                }
            }
        }
        out.sort_by(|a, b| a.2.total_cmp(&b.2));
        out
    }

    /// The seats one standing at `feet` and looking along `look` means, best first: of what they aim
    /// at (`aimed`), then those before them or within `at_hand` of their feet, nearest first. One
    /// further off behind them is not meant, though it be the only one (hand test, G14: `C` took who
    /// stood on one piece of a bench to another, 1.6 m behind them).
    pub fn seats_meant(&self, feet: [f64; 3], look: [f32; 3], aimed: Option<u32>, far: f32, at_hand: f32) -> Vec<(u32, u32, f32)> {
        let mut near = self.seats_near(feet, far);
        near.retain(|&(id, k, d)| {
            let before = || self.seat_place(id, k).is_some_and(|p| (p.at[0] - feet[0] as f32) * look[0] + (p.at[2] - feet[2] as f32) * look[2] > 0.0);
            aimed == Some(id) || d <= at_hand || before()
        });
        near.sort_by_key(|&(id, ..)| aimed != Some(id));
        near
    }

    /// The controls a body standing at `feet` might work without a seat, nearest first, within
    /// `far`: `(element, control, how far)`.
    pub fn controls_near(&self, feet: [f64; 3], far: f32) -> Vec<(u32, u32, f32)> {
        let f = feet.map(|c| c as f32);
        let mut out = Vec::new();
        for id in self.runtime.offering() {
            let n = self.runtime.affordances_of(id).map_or(0, |a| a.controls.len());
            for k in 0..n as u32 {
                if let Some(c) = self.control_place(id, k).filter(|c| c.offer.seat.is_none()) {
                    let d = dist([c.at[0], f[1], c.at[2]], f);
                    if d <= far {
                        out.push((id, k, d));
                    }
                }
            }
        }
        out.sort_by(|a, b| a.2.total_cmp(&b.2));
        out
    }

    /// Whether a body `height` tall and `mass` kg fits the seat; why not, if not.
    pub(super) fn fits_seat(height: f32, mass: f32, seat: &SeatOffer, what: &str) -> std::result::Result<(), String> {
        if height < seat.shortest || height > seat.tallest {
            let (big, small) = (height > seat.tallest, height < seat.shortest);
            let too = if big { "too tall" } else if small { "too small" } else { "" };
            return Err(format!("{too} for {what}: it fits {} to {}, and you are {}", length(seat.shortest), length(seat.tallest), length(height)));
        }
        if mass > seat.heaviest {
            return Err(format!("too heavy for {what}: it holds {:.1} kg, and you weigh {:.1} kg", seat.heaviest, mass));
        }
        Ok(())
    }

    /// Ends every seat and control of the element `id` (it is cut apart, carried, or gone).
    pub(super) fn unseat_from(&mut self, id: u32) {
        let it = Node::Element(id);
        let gone: Vec<Relation> = self.graph.to_node(Kind::SeatedIn, &it).chain(self.graph.to_node(Kind::Works, &it)).collect();
        for r in gone {
            self.unrelate(&r);
        }
    }

    /// Ends `player`'s seat and what they work.
    fn unseat_player(&mut self, player: &str) {
        let me = Node::Player(player.to_string());
        let gone: Vec<Relation> = self.graph.from_node(Kind::SeatedIn, &me).chain(self.graph.from_node(Kind::Works, &me)).collect();
        for r in gone {
            self.unrelate(&r);
        }
    }

    /// Puts `body` where `player` sits, as the seat is now (it moves with what it is on), or, if the
    /// seat they sat in is gone (cut apart, carried, removed), stands them up where it was.
    pub fn follow_seat(&self, player: &str, body: &mut Body) {
        match self.seat_of(player).and_then(|(id, k)| self.seat_place(id, k).map(|p| (id, k, p))) {
            Some((id, k, p)) => {
                let at = p.at.map(|c| c as f64);
                let stood = body.seat.filter(|s| s.element == Some((id, k))).map_or(body.feet, |s| s.stood);
                body.seat = Some(Seat { at, stood, element: Some((id, k)), facing: Some(p.facing) });
                body.feet = at;
                body.velocity = [0.0; 3];
            }
            None => {
                if let Some(s) = body.seat.filter(|s| s.element.is_some()) {
                    body.feet = s.at;
                    body.seat = None;
                    body.on = None;
                }
            }
        }
    }

    /// The player state a module is told of while `body` works it (phase M).
    pub(super) fn player_state_of(&self, body: &Body) -> PlayerState {
        let feet = body.feet.map(|c| c as f32);
        let [fx, fz] = body.forward();
        PlayerState {
            feet,
            eye: body.eye().map(|c| c as f32),
            look: [fx, 0.0, fz],
            velocity: body.velocity,
            size: body.size,
            grounded: body.on.is_some(),
            holding_use: false,
            target: 0,
            aim: feet,
            spin: [0.0; 3],
        }
    }

    /// Every player as the scripts are told of them (R2): `actor` first, as `ps` (their window's)
    /// says, aiming at `hit`; then the others in the world, as their bodies stand, looking at
    /// what they last said they do (`clock::Gaze`).
    pub(super) fn seen(&self, actor: &str, ps: &PlayerState, hit: (u32, u32)) -> Vec<crate::Seen> {
        let mut out = vec![crate::Seen { state: *ps, hit }];
        out.extend(self.others_seen(Some(actor)));
        out
    }

    /// The world's clock, in seconds, as a script is told it.
    pub(super) fn time(&self) -> f32 {
        self.clock as f32 / super::TICK_HZ
    }

    /// `Sit { id, seat }`: the actor takes seat `seat` of `id`, if they fit it, reach it, it is free,
    /// and what it is on would hold them up.
    pub(super) fn sit(&mut self, actor: &mut Actor<'_>, id: u32, seat: u32) -> Outcome {
        let Some(pl) = self.find(id).cloned() else { return Outcome::Denied(format!("no element #{id} to sit in")) };
        let name = self.element_name(id);
        if self.is_held(id) {
            return Outcome::Denied(format!("{name} is being carried: no one sits in it"));
        }
        let Some(place) = self.seat_place(id, seat) else { return Outcome::Denied(format!("{name} has no seat there")) };
        let what = format!("{name}'s {}", place.offer.name);
        if !pl.clips.is_empty() || !pl.local_edits.is_empty() || !pl.part_edits.is_empty() {
            let up = crate::compose::quat_rotate(pl.transform().rot, [0.0, 1.0, 0.0]);
            if up[1] < 0.7 {
                return Outcome::Denied(format!("{what} is tipped over and cannot be sat on"));
            }
            if !self.grounded().contains(&id) {
                return Outcome::Denied(format!("{what} has no stable support"));
            }
        }
        if self.seat_of(actor.id) == Some((id, seat)) {
            return Outcome::Unchanged(format!("already in {what}"));
        }
        if let Some(other) = self.sitter_of(id, seat) {
            return Outcome::Denied(format!("{what} is taken: {other} sits in it"));
        }
        let mass = self.player_mass_kg(actor.id, actor.body.size);
        if let Err(why) = Self::fits_seat(actor.body.size, mass, &place.offer, &what) {
            return Outcome::Denied(why);
        }
        // Sat down onto from beside it: about a body's height away at most.
        let far = actor.body.size;
        let d = dist(place.at, actor.body.feet.map(|c| c as f32));
        if d > far {
            return Outcome::Denied(format!("{what} is out of reach ({} away): come closer", length(d)));
        }
        // What floats must hold them up as well as whoever is in it already.
        let load = mass + self.carried_pack_kg(actor.id) + self.aboard_kg(id, None);
        if self.is_vehicle(id) && self.would_sink(id, load) {
            return Outcome::Denied(format!("{name} would sink under you"));
        }
        if self.floating.contains_key(&id)
            && let Some(phys) = self.runtime.physics_of(id)
            && let Ok(BuoyancyState::Sinking { .. }) = compute_buoyancy(&phys, pl.transform(), &mut self.region, load)
        {
            return Outcome::Denied(format!("{name} would sink under you"));
        }
        self.unseat_player(actor.id);
        self.relate(Relation::seated_in(actor.id, id, seat));
        // Heavier now, a body of parts settles under them (phase N).
        self.wake(id);
        actor.body.seat = Some(Seat { at: place.at.map(|c| c as f64), stood: actor.body.feet, element: Some((id, seat)), facing: Some(place.facing) });
        actor.body.feet = place.at.map(|c| c as f64);
        actor.body.velocity = [0.0; 3];
        actor.body.change = None;
        self.dirty = true;
        Outcome::Done(Summary { said: Some(format!("sitting in {what}")), ..self.summary("") })
    }

    /// What sits in `id`, in kg: each sitter as their character weighs, or a person (the world does
    /// not keep others' bodies); `actor` (a player and their height) as they are.
    pub(super) fn aboard_kg(&self, id: u32, actor: Option<(&str, f32)>) -> f32 {
        let sitters: Vec<String> = self
            .graph
            .to_node(Kind::SeatedIn, &Node::Element(id))
            .filter_map(|r| match r.from {
                Node::Player(p) => Some(p),
                _ => None,
            })
            .collect();
        sitters
            .iter()
            .map(|p| match actor {
                Some((a, size)) if a == p => self.player_mass_kg(p, size) + self.carried_pack_kg(p),
                _ => self.player_mass_kg(p, crate::SIZES[1].1),
            })
            .sum()
    }

    /// Who sits in `id`, each as heavy as `aboard_kg` says, at their seat (in its own frame,
    /// unscaled; phase N: they weigh where they sit, not at its middle).
    pub(super) fn aboard_at(&self, id: u32, actor: Option<(&str, f32)>) -> Vec<(f32, [f32; 3])> {
        let seats = self.runtime.affordances_of(id).map(|a| a.seats.clone()).unwrap_or_default();
        self.graph
            .to_node(Kind::SeatedIn, &Node::Element(id))
            .filter_map(|r| match (r.from, r.data) {
                (Node::Player(p), Data::Seat(k)) => {
                    let kg = match actor {
                        Some((a, size)) if a == p => self.player_mass_kg(&p, size) + self.carried_pack_kg(&p),
                        _ => self.player_mass_kg(&p, crate::SIZES[1].1),
                    };
                    // A little above the seat's top: where a sitter's weight is.
                    let at = seats.get(k as usize).map(|s| [s.at[0], s.at[1] + 0.15, s.at[2]])?;
                    Some((kg, at))
                }
                _ => None,
            })
            .collect()
    }

    /// What weighs on the body `id` besides itself: who sits in it (`aboard_at`), and what is fastened
    /// to it, each piece where its middle is.
    pub(super) fn load_at(&self, id: u32, actor: Option<(&str, f32)>) -> Vec<(f32, [f32; 3])> {
        let mut load = self.aboard_at(id, actor);
        let along = self.goes_along(id);
        if let Some(on) = self.find(id).filter(|_| !along.is_empty()).map(|p| p.transform()) {
            load.extend(along.into_iter().filter_map(|e| {
                let (at, phys) = (self.find(e)?.transform(), self.physics_of(e)?);
                Some((phys.world_mass_kg, on.world_to_local_point(at.local_to_world_point(phys.local_center))))
            }));
        }
        load
    }

    /// `Leave`: the actor gets up from their seat (and stops working what they work), standing
    /// beside it if there is room there, else on it.
    pub(super) fn leave(&mut self, actor: &mut Actor<'_>) -> Outcome {
        let seat = self.seat_of(actor.id);
        let work = self.work_of(actor.id);
        if seat.is_none() && work.is_none() {
            return Outcome::Unchanged("not sitting in or working anything".into());
        }
        let mut said = String::from("stopped working");
        self.held_inputs.remove(actor.id);
        if let Some((id, k)) = seat {
            let name = self.element_name(id);
            let place = self.seat_place(id, k);
            self.unseat_player(actor.id);
            let top = place.as_ref().map_or(actor.body.feet, |p| p.at.map(|c| c as f64));
            // Beside the seat, the way it faces, on whatever is there, if there is room; else on it.
            let mut stood = top;
            if let Some(p) = &place {
                let h = actor.body.size as f64;
                let way = [-math::sin(p.facing) as f64, -math::cos(p.facing) as f64];
                let from = [top[0] + way[0] * 0.45 * h, top[1] + 0.6 * h, top[2] + way[1] * 0.45 * h];
                let mut combined = self.combined();
                if let Ok(b) = Body::standing(&mut combined, from, actor.body.size)
                    && b.feet[1] > top[1] - 1.2 * h
                    && Body::fits_dimensions(&mut combined, b.feet, actor.body.size, actor.body.radius()).unwrap_or(false)
                {
                    stood = b.feet;
                }
            }
            actor.body.seat = None;
            actor.body.feet = stood;
            actor.body.on = None;
            actor.body.velocity = [0.0; 3];
            if self.floating.contains_key(&id) {
                let _ = self.settle_buoyancy_for(id, self.aboard_kg(id, None));
            }
            self.wake(id);
            said = format!("got up from {name}");
        } else {
            self.unseat_player(actor.id);
        }
        self.dirty = true;
        Outcome::Done(Summary { said: Some(said), ..self.summary("") })
    }

    /// `Work { id, control, inputs, dt }`: the actor works control `control` of `id` for `dt`
    /// seconds with `inputs` (its axes clamped to -1..1, its buttons to those it has), if they can
    /// (its height, its seat or reach, no one else at it); the element answers (`control`), and
    /// what it asks of itself (`propel`) and of who sits in it (`jolt`) is done here.
    pub(super) fn work(&mut self, actor: &mut Actor<'_>, id: u32, control: u32, inputs: &Inputs, dt: f32) -> Outcome {
        if self.find(id).is_none() {
            return Outcome::Denied(format!("no element #{id} to work"));
        }
        if let Some(why) = self.locked_off(actor.id, id) {
            return Outcome::Denied(why);
        }
        let name = self.element_name(id);
        let Some(place) = self.control_place(id, control) else { return Outcome::Denied(format!("{name} has no such control")) };
        let what = format!("{name}'s {}", place.offer.name);
        let c = &place.offer;
        let h = actor.body.size;
        if h < c.shortest || h > c.tallest {
            let too = if h > c.tallest { "too tall" } else { "too small" };
            return Outcome::Denied(format!("you are {too} to work {what}: it is for {} to {}, and you are {}", length(c.shortest), length(c.tallest), length(h)));
        }
        match c.seat {
            Some(s) if self.seat_of(actor.id) != Some((id, s)) => {
                let seat = self.seat_place(id, s).map_or_else(|| "seat".to_string(), |p| p.offer.name);
                return Outcome::Denied(format!("sit in {name}'s {seat} to work its {} (C)", c.name));
            }
            Some(_) => {}
            None => {
                let hand = [actor.body.feet[0] as f32, actor.body.feet[1] as f32 + 0.55 * h, actor.body.feet[2] as f32];
                let d = dist(place.at, hand);
                if d > c.reach + 0.35 * h {
                    self.unseat_player(actor.id);
                    return Outcome::Denied(format!("{what} is out of reach ({} away): come closer", length(d)));
                }
            }
        }
        if let Some(other) = self.worker_of(id).filter(|p| p != actor.id) {
            return Outcome::Denied(format!("{other} is working {what}"));
        }
        if !(dt.is_finite() && dt > 0.0 && dt <= 0.25) {
            return Outcome::Denied("a step of work is more than nought and at most a quarter of a second".into());
        }
        if self.work_of(actor.id) != Some((id, control)) {
            let mine: Vec<Relation> = self.graph.from_node(Kind::Works, &Node::Player(actor.id.to_string())).collect();
            for r in mine {
                self.unrelate(&r);
            }
            self.relate(Relation::works(actor.id, id, control));
            // Taking hold of a handle, they step behind it, facing the way it goes, if there is room.
            if c.seat.is_none() {
                self.step_behind(actor, id, place.at);
            }
        }
        let held = Inputs {
            control,
            axes: (0..c.axes.len()).map(|k| inputs.axes.get(k).copied().filter(|a| a.is_finite()).unwrap_or(0.0).clamp(-1.0, 1.0)).collect(),
            buttons: inputs.buttons & ((1u32 << c.buttons.len()) - 1),
        };
        self.held_inputs.insert(actor.id.to_string(), held.clone());
        let mut ps = self.player_state_of(actor.body);
        // Riding a body of parts, or walking with it at its handle, they move as it moves (and the
        // element is told how fast it goes and turns).
        if (self.seat_of(actor.id).is_some_and(|(e, _)| e == id) || c.seat.is_none())
            && let Some(v) = self.vehicle(id)
        {
            ps.velocity = v.v;
            ps.spin = v.w;
        }
        self.show_relations();
        let applied = match self.runtime.control(id, &held, self.time(), &ps, &mut self.scene) {
            Ok(a) => a,
            Err(e) => return Outcome::Denied(format!("{what} failed: {e:#}")),
        };
        self.dirty = true;
        let mut summary = self.summary("");
        summary.said = applied.said.clone();
        if self.is_vehicle(id) {
            // Made of parts, it is moved by them (phase N): what it asked of them is kept, and the
            // world's clock steps it (`Action::Drive`). It is not propelled.
            let drives = applied.drives.clone();
            self.ask_parts(id, &drives);
        } else if let Some((forward, turn)) = applied.propel
            && (forward.abs() > 1e-5 || turn.abs() > 1e-5)
        {
            summary.moved = self.propel(actor, id, forward, turn, dt);
        }
        for (seat, impulse) in applied.jolts {
            let Some(sitter) = self.sitter_of(id, seat) else { continue };
            if sitter == actor.id {
                if let Some(t) = self.jolted(actor, id, impulse) {
                    summary.said = Some(t);
                }
            } else {
                // Another player, whose body the world does not keep: as their character holds on
                // (a person, if they are none); thrown, they stand up where they sat when next seen.
                let (size, grip) = self.characters.get(&sitter).map_or((crate::SIZES[1].1, 0.0), |c| (c.spec.body.height, c.spec.effective_climb()));
                if Self::holds_on(impulse, size, grip) {
                    continue;
                }
                let sitting = Node::Player(sitter.clone());
                let gone: Vec<Relation> = self.graph.from_node(Kind::SeatedIn, &sitting).chain(self.graph.from_node(Kind::Works, &sitting)).collect();
                for r in gone {
                    self.unrelate(&r);
                }
                summary.said = Some(format!("{sitter} was thrown out of {name}!"));
            }
        }
        Outcome::Done(summary)
    }

    /// Whether one `size` tall with `grip` (0 to 1) holds on through a jolt of `impulse` (m/s).
    pub fn holds_on(impulse: [f32; 3], size: f32, grip: f32) -> bool {
        let strength = (impulse[0] * impulse[0] + impulse[1] * impulse[1] + impulse[2] * impulse[2]).sqrt();
        strength <= (HOLDS + GRIP_HOLDS * grip) * size.sqrt()
    }

    /// Puts the actor behind the handle at `handle` of `id`: a third of their height behind it along
    /// the element's forward, on the ground there, facing the way it goes; left where they are if
    /// there is no room.
    fn step_behind(&mut self, actor: &mut Actor<'_>, id: u32, handle: [f32; 3]) {
        let Some(tf) = self.find(id).map(|p| p.transform()) else { return };
        let way = tf.local_to_world_dir([0.0, 0.0, -1.0]);
        let flat = (way[0] * way[0] + way[2] * way[2]).sqrt().most(1e-6);
        let (wx, wz) = (way[0] / flat, way[2] / flat);
        let h = actor.body.size;
        let from = [(handle[0] - wx * 0.38 * h) as f64, (handle[1] + 0.5 * h) as f64, (handle[2] - wz * 0.38 * h) as f64];
        let mut combined = self.combined();
        if let Ok(b) = Body::standing(&mut combined, from, h)
            && (b.feet[1] - handle[1] as f64).abs() < h as f64
            && Body::fits_dimensions(&mut combined, b.feet, h, actor.body.radius()).unwrap_or(false)
        {
            actor.body.feet = b.feet;
            actor.body.on = b.on;
            actor.body.yaw = yaw_of([wx, 0.0, wz]);
        }
    }

    /// What the actor does about a jolt (an impulse, m/s): holds on if their grip lets them (their
    /// character's `grip` or climb, scaled to their size), else is thrown out with it. What they are
    /// told if thrown.
    fn jolted(&mut self, actor: &mut Actor<'_>, id: u32, impulse: [f32; 3]) -> Option<String> {
        if Self::holds_on(impulse, actor.body.size, actor.body.climb_grip()) {
            return None;
        }
        let name = self.element_name(id);
        let at = actor.body.seat.map_or(actor.body.feet, |s| s.at);
        self.unseat_player(actor.id);
        actor.body.seat = None;
        actor.body.feet = [at[0], at[1] + 0.05 * actor.body.size as f64, at[2]];
        actor.body.velocity = impulse;
        actor.body.on = None;
        Some(format!("thrown out of {name}!"))
    }

    /// Moves the element `id` as its control asked (`propel`: forward along its -z, m/s of its own,
    /// and turning, rad/s) for `dt`: afloat as the water lets it (the paddle stroke of before),
    /// on the ground sliding over it as a shove does; through the one move, carrying the actor if
    /// they sit in it or work it standing.
    fn propel(&mut self, actor: &mut Actor<'_>, id: u32, forward: f32, turn: f32, dt: f32) -> Vec<super::Moved> {
        let Some(pl) = self.find(id).cloned() else { return Vec::new() };
        let tf = pl.transform();
        let speed = forward * tf.scale;
        let rides = self.seat_of(actor.id).is_some_and(|(e, _)| e == id) || self.work_of(actor.id).is_some_and(|(e, _)| e == id);
        if self.floating.contains_key(&id)
            && let Some(phys) = self.runtime.physics_of(id)
        {
            let load = self.aboard_kg(id, Some((actor.id, actor.body.size)));
            let (new_tf, buoy) = match step_floating_move(&phys, tf, speed, turn, dt, &mut self.region, load, 0.0) {
                Ok(s) => s,
                Err(_) => return Vec::new(),
            };
            if let BuoyancyState::Sinking { .. } = buoy {
                return Vec::new();
            }
            let rider = rides.then_some((actor.id, &mut *actor.body));
            let moved = self.move_solid(Mover::Element(id), Pose::of_transform(new_tf), rider, true);
            self.paddled(id, &buoy);
            return moved.into_iter().collect();
        }
        // On the ground: turned, then slid along its forward over the ground (`slide`).
        let mut out = Vec::new();
        if turn.abs() > 1e-6 {
            let q = crate::compose::yaw_quat(turn * dt);
            let to = Pose { rot: crate::compose::quat_normalize(crate::compose::quat_mul(q, tf.rot)), ..Pose::of_transform(tf) };
            let rider = rides.then_some((actor.id, &mut *actor.body));
            if let Ok(m) = self.move_solid(Mover::Element(id), to, rider, true) {
                out.push(m);
            }
        }
        if speed.abs() > 1e-6 {
            let now = self.find(id).map_or(tf, |p| p.transform());
            let way = now.local_to_world_dir([0.0, 0.0, -speed.signum()]);
            let flat = (way[0] * way[0] + way[2] * way[2]).sqrt().most(1e-6);
            let rider = rides.then_some((actor.id, &mut *actor.body));
            out.extend(self.slide(id, [way[0] / flat, way[2] / flat], speed.abs() * dt, rider).0);
        }
        self.settle_relations(id);
        self.pending.mend.insert(id);
        self.pending.unsteady.insert(id);
        out
    }
}
