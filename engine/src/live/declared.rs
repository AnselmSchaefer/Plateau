//! Relations players define (`WORLD_PLAN.md`, phase O): kinds declared by element modules (and a
//! world's rule book, `world/...`), written and ended by `Action::Relate` and `Action::Unrelate`,
//! carried through cuts, ended by removals and moves, and held to as their declarations say. The
//! engine handles every declared kind by its properties alone (`graph::Declaration`); none writes
//! an engine kind.
//!
//! What follows from a declared kind's properties, and where:
//!
//! | Property | Where it is kept |
//! |---|---|
//! | endpoints, numbers, cardinality, acyclic | `Graph::admits`, asked by `relate_declared`, a save's reading, and the law `declared_relations_hold` |
//! | `holds_up` | support (`falls`): the `from` is held up by its `to` |
//! | `moves_with` | the one move (`moves::riders_of`): the `from` goes with its `to` |
//! | `on_cut` | `carry_declared_through_cut`: each piece, the piece holding the anchor, or none |
//! | `on_remove` | `Graph::leaving`: ends, or stays as history |
//! | `on_move` | `unrelate_moved` (carried and set down, fallen): ends, or stays |

use super::action::{Actor, Outcome};
use super::{World, WorldAction};
use crate::compose::PlacementTransform;
use crate::cut::ClipPlane;
use crate::graph::{Kind, MOST_DECLARED, MOST_DECLARED_AN_END, Node, OnCut, Relation, Values};
use crate::rules::Action as Rule;
use crate::math::Exact;

/// Whether `clips` (a piece's, in its element's own frame) keep the point `p`, and by how much (the
/// least margin over its planes: below nought, outside).
fn margin(clips: &[ClipPlane], p: [f32; 3]) -> f32 {
    clips.iter().map(|c| c.normal[0] * p[0] + c.normal[1] * p[1] + c.normal[2] * p[2] - c.offset).fold(f32::INFINITY, f32::least)
}

/// Which of the pieces (each its clips, in the original's own frame) strictly keeps the point `p`:
/// `None` if the cut passes right through `p` (ambiguous) or neither piece keeps it.
#[allow(dead_code)]
pub(super) fn by_clips(pieces: &[&[ClipPlane]], p: [f32; 3]) -> Option<usize> {
    const EPS: f32 = 1e-4;
    let mut found = None;
    for (k, clips) in pieces.iter().enumerate() {
        if margin(clips, p) > EPS {
            if found.is_some() {
                return None;
            }
            found = Some(k);
        }
    }
    found
}

impl World {
    /// The kinds of relation `module` declares, declared in the world's graph: refused if one is
    /// declared already otherwise (a module changed since the save was made), or there are too many.
    pub(super) fn declare_kinds(&mut self, kinds: &[crate::graph::Declaration]) -> crate::Result<()> {
        for d in kinds {
            self.graph.declare(*d)?;
        }
        Ok(())
    }

    /// A kind the world's rule book declares (`world/<name>`), as an element module declares its
    /// own. Not undone: a kind declared stays declared, and is saved.
    pub fn declare_world_kind(&mut self, mut d: crate::graph::Declaration, name: &str) -> crate::Result<()> {
        d.name = crate::graph::KindName::declared_by(crate::graph::WORLD_NAMESPACE, name).map_err(|e| wasmtime::format_err!("{e}"))?;
        self.graph.declare(d)?;
        self.dirty = true;
        Ok(())
    }

    /// Lets the rule book count a declared kind joining an element to a player as owning it
    /// (`RuleBook::grants`): who is so joined to an element may cut, carry, sculpt or take it away
    /// where only its owner may. Not undone, as a rule book's change is not; saved.
    pub fn grant(&mut self, kind: &str) -> crate::Result<()> {
        let mut rules = self.rules.clone();
        rules.grants.insert(kind.to_string());
        rules.check_grants(&self.graph.kinds().copied().collect::<Vec<_>>())?;
        self.rules = rules;
        self.dirty = true;
        Ok(())
    }

    /// Whether `node` is in the world for a declared relation to join: an element placed (not
    /// carried), an area's solid object, a player, the terrain.
    fn end_here(&self, node: &Node) -> Result<(), String> {
        match node {
            Node::Element(id) if self.find(*id).is_none() => Err(format!("there is no element #{id}")),
            Node::Element(id) if self.is_held(*id) => Err(format!("{} is carried: set it down first", self.element_name(*id))),
            Node::Object(o, i) if !self.scene.dynamic.contains_key(&(*o, *i)) => Err(format!("there is no {node}")),
            _ => Ok(()),
        }
    }

    /// Whether `actor` may tie, fix or join the element `id` (as they may cut or carry it).
    pub(super) fn may_relate(&mut self, actor: &str, node: &Node) -> Result<(), String> {
        let Node::Element(id) = node else { return Ok(()) };
        if let Some(why) = self.staked_off_thing(actor, *id) {
            return Err(why);
        }
        let Some(pl) = self.find(*id) else { return Ok(()) };
        self.check_rule(actor, &Rule::CutOrCarry { at: pl.pos, owner: self.owner_of(*id), given: &self.given_of(*id), locked: self.is_locked(*id) }).map_err(|d| d.reason)
    }

    fn node_name(&self, node: &Node) -> String {
        match node {
            Node::Element(id) => format!("{} #{id}", self.element_name(*id)),
            n => n.to_string(),
        }
    }

    /// `Action::Relate`: `from` related to `to` by the declared kind `kind`, carrying `values` and
    /// the anchors given, if its declaration, its laws, the caps and the rule book allow.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn relate_declared(&mut self, actor: &Actor<'_>, kind: &str, from: &Node, to: &Node, values: &[f32], from_at: Option<[f32; 3]>, to_at: Option<[f32; 3]>) -> Outcome {
        let kind = match Kind::from_name(kind) {
            Some(Kind::Declared(n)) if n.namespace() == crate::graph::ENGINE_NAMESPACE => return Outcome::Denied(format!("`{kind}` is written by fitting one thing into another")),
            Some(k @ Kind::Declared(_)) if self.graph.declaration(k).is_some() => k,
            Some(Kind::Declared(_)) => return Outcome::Denied(format!("no module or rule book here declares `{kind}`")),
            Some(_) => return Outcome::Denied(format!("`{kind}` is a relation only the engine writes")),
            None => return Outcome::Denied(format!("`{kind}` is not a kind of relation")),
        };
        for end in [from, to] {
            if let Err(why) = self.end_here(end).and_then(|_| self.may_relate(actor.id, end)) {
                return Outcome::Denied(why);
            }
        }
        let data = match Values::new(values, from_at, to_at) {
            Ok(v) => v.data(),
            Err(why) => return Outcome::Denied(why),
        };
        let rel = Relation { kind, from: from.clone(), to: to.clone(), data };
        if self.graph.contains(&rel) {
            return Outcome::Unchanged(format!("{} {kind} {} already", self.node_name(from), self.node_name(to), kind = kind.name()));
        }
        if let Err(why) = rel.validate().and_then(|_| self.graph.admits(&rel)) {
            return Outcome::Denied(why.to_string());
        }
        // Caps: an end's, and the world's (a relation of the same kind and ends is replaced).
        let replaced = self.graph.get(rel.kind, &rel.from, &rel.to).is_some();
        if !replaced {
            if self.graph.declared_len() >= MOST_DECLARED {
                return Outcome::Denied(format!("the world holds {MOST_DECLARED} declared relations, no more"));
            }
            for end in [from, to].into_iter().filter(|n| !matches!(n, Node::Terrain)) {
                if self.graph.declared_of(end).count() >= MOST_DECLARED_AN_END {
                    return Outcome::Denied(format!("{} is in {MOST_DECLARED_AN_END} declared relations, no more", self.node_name(end)));
                }
            }
        }
        let said = format!("{} {} {}", self.node_name(from), kind.name(), self.node_name(to));
        self.relate(rel.clone());
        // What it now holds up, or no longer does, is asked again.
        self.shaken_by_declared(&rel);
        self.history.push(WorldAction::Related);
        Outcome::Done(self.summary(said))
    }

    /// `Action::Unrelate`: the declared relation `kind` from `from` to `to` ended, if the rule book
    /// allows.
    pub(super) fn unrelate_declared(&mut self, actor: &Actor<'_>, kind: &str, from: &Node, to: &Node) -> Outcome {
        let Some(kind @ Kind::Declared(_)) = Kind::from_name(kind) else {
            return Outcome::Denied(format!("`{kind}` is not a declared kind of relation: only the engine ends its own"));
        };
        if kind == super::fitted::fitted() {
            return Outcome::Denied("what is fitted is taken off, not untied".into());
        }
        let Some(rel) = self.graph.get(kind, from, to) else {
            return Outcome::Unchanged(format!("{} {} {} not", self.node_name(from), kind.name(), self.node_name(to)));
        };
        for end in [from, to] {
            if let Err(why) = self.may_relate(actor.id, end) {
                return Outcome::Denied(why);
            }
        }
        let said = format!("{} no longer {} {}", self.node_name(from), kind.name(), self.node_name(to));
        self.unrelate(&rel);
        self.shaken_by_declared(&rel);
        self.history.push(WorldAction::Related);
        Outcome::Done(self.summary(said))
    }

    /// What tying `from` (aimed at where `from_hit` is) to `to` (at `to_hit`) would ask, as a window
    /// asks it: the first kind declared by `from`'s module, then by `to`'s, then by the rule book,
    /// that may join them as they are now; anchored on each end that is an element where it was
    /// aimed at, in its own frame. For a rigid mount, identify the contact
    /// by its stable ID instead of saving the two arbitrary aiming points.
    pub fn tie(&self, from: &Node, from_hit: [f32; 3], to: &Node, to_hit: [f32; 3]) -> Option<super::Action> {
        let namespace = |n: &Node| n.clone().element().and_then(|id| self.find(id)).map(|pl| crate::compose::namespace_of(&pl.module));
        let local = |n: &Node, hit: [f32; 3]| n.clone().element().and_then(|id| self.find(id)).map(|pl| pl.transform().world_to_local_point(hit));
        let order: Vec<String> = [namespace(from), namespace(to), Some(crate::graph::WORLD_NAMESPACE.to_string())].into_iter().flatten().collect();
        let (from_at, to_at) = (local(from, from_hit), local(to, to_hit));
        for ns in order.into_iter().filter(|ns| ns != crate::graph::ENGINE_NAMESPACE) {
            for d in self.graph.kinds().filter(|d| d.name.namespace() == ns) {
                let (values, from_at, to_at) = if d.mounts_at_anchor() {
                    let (Node::Element(child), Node::Element(host)) = (from, to) else { continue };
                    let pl = self.find(*child)?;
                    if !self.catalog.get(&pl.module)?.kinds.contains(d) || !self.graph.contains(&Relation::rests_on(*child, to.clone())) {
                        continue;
                    }
                    let anchors = self.body_anchors(*host).ok()?;
                    let mut keys = anchors.iter().filter(|(_, at)| **at == pl.pos);
                    let Some((&key, _)) = keys.next() else { continue };
                    if keys.next().is_some() {
                        continue;
                    }
                    (vec![key as f32], None, None)
                } else {
                    (vec![0.0; d.values as usize], from_at, to_at)
                };
                let data = Values::new(&values, from_at, to_at).ok()?.data();
                let rel = Relation { kind: Kind::Declared(d.name), from: from.clone(), to: to.clone(), data };
                if !self.graph.contains(&rel) && rel.validate().is_ok() && self.graph.admits(&rel).is_ok() {
                    return Some(super::Action::Relate { kind: d.name.to_string(), from: from.clone(), to: to.clone(), values, from_at, to_at });
                }
            }
        }
        None
    }

    /// The tie of some length from the element `id` to `to` (a kind that moves with and has a
    /// length, phase O): its length, and where it is tied on each end, in that end's own frame
    /// (`None`: its middle). `None` if they are not so tied, or are tied rigidly as well.
    #[allow(clippy::type_complexity)]
    pub(super) fn tie_of(&self, id: u32, to: &Node) -> Option<(f32, Option<[f32; 3]>, Option<[f32; 3]>)> {
        let from = Node::Element(id);
        let mut ties = self.graph.out_of(&from).filter(|r| r.to == *to && self.graph.moves_with(r.kind));
        let mut found = None;
        for r in ties.by_ref() {
            if !self.graph.declaration(r.kind).is_some_and(|d| d.length) {
                return None;
            }
            let v = r.data.declared();
            let len = v.values().first().copied().unwrap_or(0.0);
            if found.is_none_or(|(l, _, _)| len < l) {
                found = Some((len, v.from_at, v.to_at));
            }
        }
        found
    }

    /// What elements asked of their own relations (`Command::Relate`, `Command::Unrelate`; by the
    /// element asking, whether to begin it, the tie): each of its own module's kinds only, it one
    /// end, `@` the actor; written as the actor's (`Action::Relate`, `Action::Unrelate`: checked as
    /// a player's tie is, logged, undone). Why each refused one was refused.
    pub(super) fn ask_ties(&mut self, actor: Actor<'_>, ties: Vec<(u32, bool, crate::Tie)>) -> Vec<String> {
        let mut refused = Vec::new();
        for (id, begin, tie) in ties {
            let Some(pl) = self.find(id) else { continue };
            let own = crate::compose::namespace_of(&pl.module);
            let kind = match tie.kind.split_once('/') {
                Some((ns, _)) if ns == own => tie.kind.clone(),
                Some(_) => {
                    refused.push(format!("{} may write only its own kinds, not `{}`", self.element_name(id), tie.kind));
                    continue;
                }
                None => format!("{own}/{}", tie.kind),
            };
            let other = if tie.other == "@" {
                let target = if self.in_clock { self.nearest_player(id) } else { Some(actor.id.to_string()) };
                target.map(Node::Player)
            } else {
                Node::from_token(&tie.other)
            };
            let Some(other) = other else {
                refused.push(format!("{} named `{}`, which is no end", self.element_name(id), tie.other));
                continue;
            };
            let me = Node::Element(id);
            let (from, to) = if tie.outgoing { (me, other) } else { (other, me) };
            let action = if begin {
                super::Action::Relate { kind, from, to, values: tie.values, from_at: None, to_at: None }
            } else {
                super::Action::Unrelate { kind, from, to }
            };
            // On the session clock, a script's tie runs under its element's owner (not whichever
            // player happens to sort first in `World::players`).
            let as_who = if self.in_clock { self.graph.owner_of(id).map(str::to_string) } else { None };
            let outcome = match as_who.filter(|who| who != actor.id) {
                // Theirs is the body it is asked with: the world keeps what an action leaves of it.
                Some(who) => {
                    let mut body = self.players.get(&who).cloned().unwrap_or_else(|| actor.body.clone());
                    self.apply(Actor { id: &who, body: &mut body }, action)
                }
                None => self.apply(Actor { id: actor.id, body: &mut *actor.body }, action),
            };
            if let Outcome::Denied(why) = outcome {
                refused.push(why);
            }
        }
        refused
    }

    /// What a declared relation that holds up began or ended may have shaken: its `from`; and its `to`, if that is
    /// mounted on: it may have lain on what is fastened to it, or does now.
    fn shaken_by_declared(&mut self, rel: &Relation) {
        if !self.graph.holds_up(rel.kind) {
            return;
        }
        let on = self.graph.mounts(rel.kind).then_some(&rel.to);
        for id in [Some(&rel.from), on].into_iter().flatten().filter_map(|n| n.clone().element()) {
            self.pending.mend.insert(id);
            self.pending.unsteady.insert(id);
        }
    }

    /// The declared relations `taken` (those the element `original` was an end of, before it was cut
    /// apart or split) carried to its `pieces`, as each kind's `on_cut` says: each piece keeps it,
    /// the piece holding its anchor on that end keeps it (`holder`: the place among `pieces` of the
    /// one holding a point of the original's own frame: by its clips for a cut, by its cells for a
    /// masked split), or it ends. One the cut would break a law of is not carried.
    /// The original stood at `tf`.
    pub(super) fn carry_declared_through_cut(&mut self, original: u32, tf: PlacementTransform, taken: &[Relation], pieces: &[u32], holder: &dyn Fn([f32; 3]) -> Option<usize>) {
        let node = Node::Element(original);
        for r in taken {
            let Some(d) = self.graph.declaration(r.kind).copied() else { continue };
            let is_from = r.from == node;
            let swap = |piece: u32| -> Relation {
                let mut n = r.clone();
                if is_from {
                    n.from = Node::Element(piece);
                } else {
                    n.to = Node::Element(piece);
                }
                n
            };
            let keepers: Vec<u32> = match d.on_cut {
                OnCut::Ends => Vec::new(),
                OnCut::Each => pieces.to_vec(),
                OnCut::Anchor => {
                    let v = r.data.declared();
                    let given = if is_from { v.from_at } else { v.to_at };
                    // What is mounted at one of a body's anchors (it has its number) has its own middle there.
                    let mounted = || if is_from { Some([0.0; 3]) } else { self.find(r.from.clone().element()?).map(|rider| tf.world_to_local_point(rider.pos)) };
                    // (Fitted, it says where itself.)
                    let anchor = if d.mounts_at_anchor() { given.or_else(mounted) } else { given };
                    anchor.and_then(holder).and_then(|k| pieces.get(k).copied()).into_iter().collect()
                }
            };
            for piece in keepers {
                let n = swap(piece);
                if self.graph.admits(&n).is_ok() {
                    self.relate(n);
                }
            }
        }
    }

    /// The declared relations the element `id` is an end of, before it is cut apart or split.
    pub(super) fn declared_of_element(&self, id: u32) -> Vec<Relation> {
        self.graph.declared_of(&Node::Element(id)).collect()
    }

    /// The relations of declared kinds each element is in, as `host.relations` answers it: given
    /// to every live element again after the graph's declared relations changed (and to one just
    /// spawned, `show_relations_to`).
    pub(super) fn show_relations(&mut self) {
        let rev = self.graph.declared_revision();
        if self.relations_shown == Some(rev) {
            return;
        }
        self.relations_shown = Some(rev);
        let ids: Vec<u32> = self.placed.iter().map(|p| p.id).collect();
        for id in ids {
            self.show_relations_to(id);
        }
    }

    /// The relations of declared kinds the element `id` is in, given to it.
    pub(super) fn show_relations_to(&mut self, id: u32) {
        let node = Node::Element(id);
        let seen: Vec<crate::Related> = self
            .graph
            .declared_of(&node)
            .map(|r| {
                let outgoing = r.from == node;
                let other = if outgoing { &r.to } else { &r.from };
                crate::Related { kind: r.kind.name().to_string(), outgoing, other: other.to_token(), values: r.data.declared().values().to_vec() }
            })
            .collect();
        self.runtime.see_relations(id, seen);
    }
}

