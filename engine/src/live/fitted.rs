//! What is fitted together (ISLAND_PLAN.md, I5): a blade in a handle, an engine in a car. A piece
//! whose plug fits a socket is put in it (`Action::Fit`) and is one body with that until it is taken
//! off (`Action::Unfit`, or picked up by itself). It is a mount like any other
//! (`Declaration::mounts_at_anchor`), of the one kind the engine declares itself: what is mounted
//! falls, is carried, is cut and rides by the same rule, whoever fastened it and how.
//!
//! What fits is known by the names its authors share, its width and what it weighs, never by whose
//! module it is.

use super::action::{Actor, Outcome};
use super::{World, WorldAction};
use crate::compose::{PlacedElement, PlacementTransform, quat_mul};
use crate::cut::format_mass;
use crate::gear::{Plug, Socket};
use crate::graph::{Cardinality, Declaration, Ends, Kind, KindName, Lasting, Node, OnCut, Relation, Values};
use crate::math::{Exact, cross3};

/// How much wider or narrower than its socket a plug may be.
const LOOSE: f32 = 0.05;

/// The engine's own mount: the piece `from` is in the socket of `to` that its number names.
pub fn fitted_kind() -> Declaration {
    Declaration {
        name: KindName::new(FITTED).expect("a kind's name"),
        from: Ends::ELEMENT,
        to: Ends::ELEMENT,
        cardinality: Cardinality::OnePerFrom,
        holds_up: true,
        moves_with: true,
        acyclic: true,
        on_cut: OnCut::Anchor,
        on_remove: Lasting::Ends,
        on_move: Lasting::Ends,
        length: false,
        values: 1,
    }
}

pub const FITTED: &str = "engine/fitted";

pub(super) fn fitted() -> Kind {
    Kind::Declared(KindName::new(FITTED).expect("a kind's name"))
}

/// Where an element of size `scale` comes, a point of it with the two ways `along` and `front` from
/// there (`local`) laid onto the same in the world (`onto`).
pub(super) fn frame_onto(local: ([f32; 3], [f32; 3], [f32; 3]), onto: ([f32; 3], [f32; 3], [f32; 3]), scale: f32) -> PlacementTransform {
    let turn = |(_, y, z): ([f32; 3], [f32; 3], [f32; 3])| {
        let unit = |v: [f32; 3]| {
            let l = crate::math::len3(v).most(1e-9);
            v.map(|c| c / l)
        };
        let y = unit(y);
        let x = unit(cross3(y, z));
        crate::site::quat(x, y, cross3(x, y))
    };
    let rot = crate::compose::quat_normalize(quat_mul(turn(onto), crate::compose::quat_conj(turn(local))));
    let there = PlacementTransform::with_rot([0.0; 3], rot, scale).local_to_world_point(local.0);
    PlacementTransform::with_rot([0, 1, 2].map(|a| onto.0[a] - there[a]), rot, scale)
}

/// Where a piece of size `scale` comes with its `plug` in the `socket` of what stands at `host`.
fn seated(host: PlacementTransform, socket: &Socket, plug: &Plug, scale: f32) -> PlacementTransform {
    let into = host.local_to_world_dir(socket.along).map(|c| -c);
    frame_onto((plug.at, plug.along, plug.front), (host.local_to_world_point(socket.at), into, host.local_to_world_dir(socket.front)), scale)
}

/// Why a plug of a piece of size `piece` does not go into a socket of a thing of size `host`.
pub(super) fn suits(socket: &Socket, host: f32, plug: &Plug, piece: f32) -> Result<(), String> {
    if socket.takes != plug.fits {
        return Err(format!("the {} takes what fits `{}`, and this fits `{}`", socket.name, socket.takes, plug.fits));
    }
    let (hole, peg) = (socket.width * host, plug.width * piece);
    if (peg - hole).abs() > LOOSE * hole {
        return Err(format!("it is {:.1} cm wide there, and the {} {:.1} cm", peg * 100.0, socket.name, hole * 100.0));
    }
    Ok(())
}

impl World {
    /// The pieces fitted in the element `host`, each by the id of its socket: none that is in
    /// someone's hand by itself.
    pub fn pieces_of(&self, host: u32) -> Vec<(u16, u32)> {
        let on = Node::Element(host);
        let mut out: Vec<(u16, u32)> = self
            .graph
            .to_node(fitted(), &on)
            .filter_map(|r| Some((r.data.declared().values().first().copied()? as u16, r.from.element()?)))
            .filter(|(_, p)| !self.held.values().any(|h| h.id == *p))
            .collect();
        out.sort_unstable();
        out
    }

    /// What the element `piece` is fitted in, and in which of its sockets.
    pub fn fitted_in(&self, piece: u32) -> Option<(u32, u16)> {
        if self.held.values().any(|h| h.id == piece) {
            return None;
        }
        let r = self.graph.from_node(fitted(), &Node::Element(piece)).next()?;
        Some((r.to.element()?, r.data.declared().values().first().copied()? as u16))
    }

    /// What the element `id` is a piece of: what bears all of it (itself, if it is fitted in nothing).
    pub fn whole_of(&self, id: u32) -> u32 {
        let mut at = id;
        // Acyclic: it ends.
        while let Some((host, _)) = self.fitted_in(at) {
            at = host;
        }
        at
    }

    /// The first empty socket of `host` that `piece` goes into, and by which of its plugs; or why none does.
    pub fn socket_for(&self, piece: u32, host: u32) -> Result<(u16, u16), String> {
        let (name, on) = (self.element_name(piece), self.element_name(host));
        let (Some(gear), Some(own)) = (self.runtime.gear_of(host), self.runtime.gear_of(piece)) else { return Err(format!("{name} is not here")) };
        let (Some(h), Some(p)) = (self.find(host), self.find(piece)) else { return Err(format!("{name} is not here")) };
        if gear.sockets.is_empty() {
            return Err(format!("{on} has nowhere to fit anything"));
        }
        let full: Vec<u16> = self.pieces_of(host).into_iter().map(|(s, _)| s).collect();
        let mut why = format!("{name} fits nothing");
        for s in &gear.sockets {
            for plug in &own.plugs {
                match suits(s, h.scale, plug, p.scale) {
                    Ok(()) if full.contains(&s.id) => why = format!("the {} of {on} has something in it already", s.name),
                    Ok(()) => return Ok((s.id, plug.id)),
                    Err(e) => why = format!("{name} does not fit {on}: {e}"),
                }
            }
        }
        Err(why)
    }

    /// `Action::Fit`: the element `piece`, in the actor's hand or within reach, put into the socket
    /// of `host` by its plug: it is one with that from now on.
    pub(super) fn fit(&mut self, actor: &mut Actor<'_>, piece: u32, host: u32, socket: u16, plug: u16) -> Outcome {
        let (Some(pl), Some(on)) = (self.find(piece).cloned(), self.find(host).cloned()) else { return Outcome::Denied("aim at what it is to be fitted in".into()) };
        let (name, whose) = (self.element_name(piece), self.element_name(host));
        let mine = self.held_by(actor.id);
        let (lifted, in_hand) = (mine.as_ref().is_some_and(|h| h.id == piece), mine.as_ref().is_some_and(|h| h.id == host || h.with.contains(&host)));
        for id in [piece, host] {
            let by_me = mine.as_ref().is_some_and(|h| h.id == id || h.with.contains(&id));
            if self.is_held(id) && !by_me {
                return Outcome::Denied(format!("{} is being carried by someone else", self.element_name(id)));
            }
            if let Err(why) = self.may_relate(actor.id, &Node::Element(id)) {
                return Outcome::Denied(why);
            }
            if !by_me && let Some(why) = self.out_of_reach(actor.body, id) {
                return Outcome::Denied(why);
            }
        }
        if self.goes_along(piece).contains(&host) {
            return Outcome::Denied(format!("{whose} is on {name} itself"));
        }
        if self.graph.declared_len() >= crate::graph::MOST_DECLARED {
            return Outcome::Denied(format!("the world holds {} ties, no more", crate::graph::MOST_DECLARED));
        }
        if piece == host || !lifted && (self.is_held(piece) || self.fitted_in(piece).is_some()) {
            return Outcome::Denied(format!("take {name} off first"));
        }
        if let Some(why) = self.others_rest_on(actor.id, piece).or_else(|| self.common_crossing(piece)) {
            return Outcome::Denied(why);
        }
        let gears = self.runtime.gear_of(host).cloned().zip(self.runtime.gear_of(piece).cloned());
        let Some((s, p)) = gears.as_ref().and_then(|(h, p)| h.socket(socket).zip(p.plugs.iter().find(|x| x.id == plug))) else {
            return Outcome::Denied(format!("{name} does not fit {whose} so"));
        };
        if let Err(why) = suits(s, on.scale, p, pl.scale) {
            return Outcome::Denied(format!("{name} does not fit {whose}: {why}"));
        }
        if self.pieces_of(host).iter().any(|(k, _)| *k == socket) {
            return Outcome::Denied(format!("the {} of {whose} has something in it already", s.name));
        }
        let Some(phys) = self.carry_physics(piece) else { return Outcome::Denied(format!("{name} is part of the ground")) };
        let bears = s.heaviest * on.scale * on.scale * on.scale;
        if phys.rooted || phys.world_mass_kg > bears {
            return Outcome::Denied(format!("{name} ({}) is more than the {} of {whose} bears ({})", format_mass(phys.world_mass_kg), s.name, format_mass(bears)));
        }
        let tf = seated(on.transform(), s, p, pl.scale);
        let at = (p.at, s.at);
        let along: Vec<u32> = std::iter::once(piece).chain(self.goes_along(piece)).collect();
        if !in_hand {
            // Room for it there, among all but what it becomes one with.
            let mut one: Vec<u32> = vec![self.whole_of(host)];
            one.extend(self.goes_along(one[0]));
            one.extend(&along);
            match self.place_among(piece, tf, &one) {
                Ok(there) if there.pos == tf.pos => {}
                Ok(_) => return Outcome::Denied(format!("there is no room for {name} in {whose}: something is in the way")),
                Err(why) => return Outcome::Denied(format!("{name} does not go in there: {why}")),
            }
        }
        // It leaves where it is: the hand, or what it lay on and what lay on it.
        if lifted {
            self.release_held(actor.id, tf, true, None);
        } else {
            let from = pl.transform();
            for &id in &along {
                let Some(was) = self.find(id).map(|e| e.transform()) else { continue };
                let to = if id == piece { tf } else { super::hands::along(was, from, tf) };
                self.shaken(id);
                self.relocate_placed(id, to, None);
                self.history.push(WorldAction::RelocateElement { id, before: was, after: to, dropped: true });
            }
        }
        self.unrelate_moved_together(&along);
        if let Err(why) = self.tie_in(piece, host, socket, at) {
            // Checked above but for the caps on ties; the pieces have been moved, so say what stands.
            return Outcome::Denied(why);
        }
        if in_hand {
            self.hold_along(actor.id, &along);
        } else {
            for &id in &along {
                self.settle_relations(id);
            }
            let whole = self.whole_of(host);
            self.settle_relations(whole);
            self.pending.mend.insert(whole);
            self.pending.unsteady.insert(whole);
        }
        self.history.push(WorldAction::Related);
        Outcome::Done(self.summary(format!("fitted {name} to {whose}")))
    }

    /// `Action::Unfit`: the piece `piece` of what the actor holds taken off it and laid down at
    /// their feet. (What stands in the world is taken off by picking it up.)
    pub(super) fn unfit(&mut self, actor: &mut Actor<'_>, piece: u32) -> Outcome {
        let Some(held) = self.held_by(actor.id).filter(|h| h.with.contains(&piece)) else {
            return Outcome::Denied("that is on nothing in your hand".into());
        };
        let (Some((host, _)), Some(pl)) = (self.fitted_in(piece), self.find(piece).cloned()) else {
            return Outcome::Denied(format!("{} was not fitted by hand: it does not come off", self.element_name(piece)));
        };
        let name = self.element_name(piece);
        let feet = actor.body.feet.map(|c| c as f32);
        let ahead = actor.body.size * 0.3;
        let at = [feet[0] - ahead * crate::math::sin(actor.body.yaw), feet[1], feet[2] - ahead * crate::math::cos(actor.body.yaw)];
        if let Err(denial) = self.check_rule(actor.id, &crate::rules::Action::PlaceElement { at, player_size: actor.body.size }) {
            return Outcome::Denied(denial.reason);
        }
        let to = PlacementTransform::with_rot(at, pl.transform().rot, pl.scale);
        let along: Vec<u32> = std::iter::once(piece).chain(self.goes_along(piece)).collect();
        let to = match self.place_among(piece, to, &along) {
            Ok(to) => to,
            Err(why) => return Outcome::Denied(why),
        };
        let mut moved = pl.clone();
        moved.set_transform(to);
        if let Some(why) = self.drop_refused(actor.id, &moved, held.from.pos).or_else(|| self.staked_off_at(actor.id, &moved)) {
            return Outcome::Denied(why);
        }
        let tie = self.graph.from_node(fitted(), &Node::Element(piece)).next();
        if let Some(tie) = tie {
            self.unrelate(&tie);
        }
        if let Some(h) = self.held.get_mut(actor.id) {
            h.with.retain(|e| !along.contains(e));
        }
        let from = pl.transform();
        for &id in &along {
            let Some(was) = self.find(id).map(|e| e.transform()) else { continue };
            let there = if id == piece { to } else { super::hands::along(was, from, to) };
            self.put_back_in(id, there);
            self.history.push(WorldAction::RelocateElement { id, before: was, after: there, dropped: true });
        }
        for &id in &along {
            self.settle_relations(id);
            self.pending.mend.insert(id);
            self.pending.unsteady.insert(id);
        }
        let whose = self.element_name(host);
        Outcome::Done(self.summary(format!("took {name} off {whose}")))
    }

    /// Ties the piece to its host, in that socket, `at` where they meet in the frame of each.
    fn tie_in(&mut self, piece: u32, host: u32, socket: u16, at: ([f32; 3], [f32; 3])) -> Result<(), String> {
        self.graph.declare(fitted_kind()).map_err(|e| format!("{e:#}"))?;
        let data = Values::new(&[f32::from(socket)], Some(at.0), Some(at.1))?.data();
        let rel = Relation { kind: fitted(), from: Node::Element(piece), to: Node::Element(host), data };
        rel.validate().and_then(|_| self.graph.admits(&rel)).map_err(|e| format!("{e:#}"))?;
        self.relate(rel);
        Ok(())
    }

    /// The pieces the element `id` has from the start (`Socket::filled`), made and fitted in: for one
    /// just put there, or upgraded. By `who`. What was made, each undone with it.
    pub(super) fn fill(&mut self, id: u32) -> Result<Vec<u32>, String> {
        let Some(host) = self.find(id).cloned() else { return Ok(Vec::new()) };
        let sockets: Vec<Socket> = self.runtime.gear_of(id).map(|g| g.sockets.iter().filter(|s| s.filled.is_some()).cloned().collect()).unwrap_or_default();
        let mut made = Vec::new();
        for s in sockets {
            if self.pieces_of(id).iter().any(|(k, _)| *k == s.id) {
                continue;
            }
            let mut params = host.params.clone();
            match (params.first_mut(), s.filled) {
                (Some(first), Some(x)) => *first = x,
                (None, Some(x)) => params.push(x),
                _ => {}
            }
            let el = self.catalog.get_or_load(&host.module).map_err(|e| format!("{e:#}"))?;
            let gear = el.gear(host.seed, &params).map_err(|e| format!("what is in its {}: {e:#}", s.name))?;
            let plug = gear.plugs.iter().find(|p| suits(&s, 1.0, p, 1.0).is_ok()).ok_or_else(|| format!("what is said to be in its {} does not fit it", s.name))?;
            if gear.sockets.iter().any(|s| s.filled.is_some()) {
                return Err(format!("what is in its {} is itself filled: a thing is made of itself and its own pieces", s.name));
            }
            let at = plug.at;
            let piece = self.alloc_id();
            let mut pl = PlacedElement { id: piece, params, after_edits: self.edits.len(), promoted: None, clips: Vec::new(), clip_limits: Vec::new(), local_edits: Vec::new(), part_edits: Vec::new(), locked: false, ..host.clone() };
            pl.set_transform(seated(host.transform(), &s, plug, host.scale));
            self.spawn_placed(pl.clone(), None).map_err(|e| format!("what is in its {}: {e:#}", s.name))?;
            if let Some(owner) = self.owner_of(id).map(str::to_string) {
                self.relate(Relation::owned_by(piece, &owner));
            }
            self.history.push(WorldAction::PlaceElement(pl));
            self.tie_in(piece, id, s.id, (at, s.at))?;
            made.push(piece);
        }
        Ok(made)
    }

    /// Whether what `module` makes given `params` has a piece in it from the start (`Socket::filled`).
    pub(super) fn comes_filled(&mut self, module: &str, params: &[f32]) -> bool {
        self.catalog.get_or_load(module).is_ok_and(|el| el.definition.parameters(params).and_then(|p| el.gear(1, &p)).is_ok_and(|g| g.sockets.iter().any(|s| s.filled.is_some())))
    }

    /// The ties of pieces whose socket or plug is gone (sawn off, carved away) ended: they fall.
    pub(super) fn loosen_broken(&mut self, id: u32) {
        let me = Node::Element(id);
        let ties: Vec<Relation> = self.graph.touching(&me).into_iter().filter(|r| r.kind == fitted()).collect();
        for r in ties {
            let (Some(piece), Some(host)) = (r.from.clone().element(), r.to.clone().element()) else { continue };
            let socket = r.data.declared().values().first().map_or(0, |v| *v as u16);
            let stands = self.runtime.gear_of(host).is_some_and(|g| g.socket(socket).is_some()) && self.runtime.gear_of(piece).is_some_and(|g| !g.plugs.is_empty());
            if !stands {
                self.unrelate(&r);
                for id in [piece, host] {
                    self.pending.mend.insert(id);
                    self.pending.unsteady.insert(id);
                }
            }
        }
    }

    /// Why `body` cannot reach the element `id`, if it cannot.
    pub(super) fn out_of_reach(&self, body: &crate::body::Body, id: u32) -> Option<String> {
        let pl = self.find(id)?;
        let span = self.physics_of(id).map_or(0.0, |p| p.world_span);
        let eye = body.eye().map(|c| c as f32);
        let away = crate::math::len3(crate::math::sub3(pl.pos, eye)) - span;
        (away > body.reach_distance()).then(|| format!("{} is out of reach", self.element_name(id)))
    }
}
