//! Many players in one world (`WORLD_PLAN.md`, R1): what each change reaches, so one player's undo
//! is refused when another's later change rests on it or relates to it.
//!
//! A change reaches the elements it placed, took away, cut, moved, carved or promoted, and those its
//! graph delta names (what was set down on it, tied to it); and the space it changed: a stroke's
//! reach, an element's box where it was and where it is. Two changes meet where they share an
//! element or their spaces overlap. Overlapping is a bound, not a proof: a stroke beside a bridge
//! that does not touch it may still be refused, never one that does let through.

use crate::compose::PlacedElement;
use crate::graph::{Graph, Kind, Node};

use super::World;
use super::history::{Done, WorldAction};

/// A box's least and greatest corners.
pub type Box3 = ([f32; 3], [f32; 3]);

/// What a change reaches: the elements, and the space.
#[derive(Clone, Debug, Default)]
pub struct Reach {
    pub elements: Vec<u32>,
    pub boxes: Vec<Box3>,
}

impl Reach {
    /// Whether two changes meet: an element both reach, or space both changed.
    pub fn meets(&self, other: &Reach) -> bool {
        self.elements.iter().any(|e| other.elements.binary_search(e).is_ok())
            || self.boxes.iter().any(|a| other.boxes.iter().any(|b| (0..3).all(|k| a.1[k] >= b.0[k] && a.0[k] <= b.1[k])))
    }
}

pub(super) fn corners_box(tf: crate::compose::PlacementTransform, lo: [f32; 3], hi: [f32; 3]) -> Box3 {
    tf.world_bounds(crate::ElementBounds { lo, hi, blend: 0.0 })
}

impl World {
    /// The box round `pl`, in its own frame: its SDF's, its exact solid's, or what its physics
    /// measured (an element without a solid: a flower).
    pub(super) fn local_box(&mut self, pl: &PlacedElement) -> Option<Box3> {
        if let Some(b) = self.sdf_bounds_of(pl) {
            return Some(([0, 1, 2].map(|a| b.lo[a] - b.blend), [0, 1, 2].map(|a| b.hi[a] + b.blend)));
        }
        if let Ok(Some(sdf)) = self.catalog.mesh_sdf_of(pl) {
            let b = sdf.bounds();
            return Some((b.lo, b.hi));
        }
        self.physics_of(pl.id).map(|p| (p.local_lo, p.local_hi))
    }

    /// The box round `pl` where it stands.
    pub(super) fn placed_box(&mut self, pl: &PlacedElement) -> Option<Box3> {
        let (lo, hi) = self.local_box(pl)?;
        Some(corners_box(pl.transform(), lo, hi))
    }

    fn reach_into(&mut self, action: &WorldAction, out: &mut Reach) {
        match action {
            WorldAction::SdfEdit { edit, .. } => out.boxes.push(edit.influence_bounds()),
            WorldAction::ElementSdfEdit { id, edit, .. } => {
                if let Some(pl) = self.find(*id).cloned() {
                    let w = crate::cut::local_edit_to_world(edit, pl.transform());
                    out.boxes.push(w.influence_bounds());
                }
            }
            WorldAction::PlaceElement(pl) | WorldAction::RemoveElement(pl) => out.boxes.extend(self.placed_box(pl)),
            WorldAction::SendBack { pl, .. } | WorldAction::PutBack { pl, .. } => out.boxes.extend(self.placed_box(pl)),
            WorldAction::CutElement { original, .. } => out.boxes.extend(self.placed_box(original)),
            WorldAction::RelocateElement { id, before, after, .. } => {
                if let Some(pl) = self.find(*id).cloned()
                    && let Some((lo, hi)) = self.local_box(&pl)
                {
                    out.boxes.push(corners_box(*before, lo, hi));
                    out.boxes.push(corners_box(*after, lo, hi));
                }
            }
            WorldAction::Fell { before, after, .. } | WorldAction::Refit { before, after } => {
                out.boxes.extend(self.placed_box(before));
                out.boxes.extend(self.placed_box(after));
            }
            WorldAction::Upgrade { before, after, .. } => {
                out.boxes.extend(self.placed_box(before));
                out.boxes.extend(self.placed_box(after));
            }
            WorldAction::Many(all) => {
                for a in all {
                    self.reach_into(a, out);
                }
            }
            WorldAction::Worked { .. } => {}
            WorldAction::Become { .. } | WorldAction::Related => {}
        }
    }

    /// What the change `done` reaches.
    pub fn reach_of(&mut self, done: &Done) -> Reach {
        let mut out = Reach { elements: done.action.elements(), boxes: Vec::new() };
        out.elements.extend(done.graph.elements());
        out.elements.sort_unstable();
        out.elements.dedup();
        self.reach_into(&done.action, &mut out);
        out
    }

    /// Why the change at `at` (in `history.undo`) may not be undone by `caller`, if it may not:
    /// another's later change rests on it or relates to it, someone carries what it made, another
    /// paddles it, another is in it or tied to it now, or undone it would bury someone or something
    /// (I2). `caller` is its author in `undo`, or an owner of the land in `take_back`; `group` holds
    /// the indices in `history.undo` being undone together. When `caller` is not the author, later
    /// entries of the author's own outside `group` also refuse it, and active player locks and
    /// stakes are checked against `caller`.
    pub(super) fn undo_refused_by(&mut self, at: usize, caller: &str, group: &[usize], known_reach: Option<&Reach>) -> Option<String> {
        let done = self.history.undo[at].clone();
        if done.project.as_ref().is_some_and(|change| !self.project_matches(change, false)) {
            return Some("a later project step depends on it".into());
        }
        let computed;
        let reach = match known_reach {
            Some(r) => r,
            None => {
                computed = self.reach_of(&done);
                &computed
            }
        };
        for &id in &reach.elements {
            if let Some((who, _)) = self.held.iter().find(|(_, h)| h.id == id) {
                if *who == caller {
                    return Some(format!("you are carrying {}: set it down before undoing", self.element_name(id)));
                }
                return Some(format!("{who} is carrying {}: it cannot be undone now", self.element_name(id)));
            }
            // What a hand holds is undone only as it is held: the strokes made with it, not where it
            // came from.
            if let Some(h) = self.holder_of(id)
                && !matches!(&done.action, WorldAction::Worked { .. })
                && !(matches!(&done.action, WorldAction::Many(_)) && only_worked(&done.action, id))
            {
                let whose = if h.player == caller { "you are holding".into() } else { format!("{} is holding", h.player) };
                return Some(format!("{whose} {}: put it down first", self.element_name(id)));
            }
            if let Some((who, _)) = self.piloting.iter().find(|(p, b)| **b == id && **p != caller) {
                return Some(format!("{who} is paddling {}: it cannot be undone now", self.element_name(id)));
            }
            if let Some(why) = self.common_crossing(id) {
                return Some(why);
            }
            let me = Node::Element(id);
            let other = self.graph.touching(&me).into_iter().find(|r| {
                r.kind != Kind::OwnedBy
                    && ((r.from == me && matches!(&r.to, Node::Player(p) if *p != caller)) || (r.to == me && matches!(&r.from, Node::Player(p) if *p != caller)))
            });
            if let Some(r) = other {
                let who = if r.from == me { r.to } else { r.from };
                return Some(format!("{who} is in or tied to {}: it cannot be undone now", self.element_name(id)));
            }
        }
        if let Some(why) = self.staked_off_action(caller, &done.action, false) {
            return Some(why);
        }
        // Re-adding a removed joint relation must keep one item per hand, one part per socket, and one driver per mill.
        if let Some(why) = self.restore_joints_refused(&done.action, false, &done.graph.removed, &done.graph.added, false) {
            return Some(why);
        }
        let taking_back = caller != done.author;
        for j in at + 1..self.history.undo.len() {
            if group.contains(&j) {
                continue;
            }
            if !taking_back && self.history.undo[j].author == done.author {
                continue;
            }
            let later = self.history.undo[j].clone();
            if reach.meets(&self.reach_of(&later)) {
                return Some(format!("{} has built on it since: undo is refused", later.author));
            }
        }
        if (group.len() > 1 || matches!(done.action, WorldAction::Many(_)))
            && let Some(why) = self.upgrade_undo_blocked(&done.action, caller)
        {
            return Some(why);
        }
        // Undone, what the ground held back buries no one and nothing (I2): a carve filled again
        // about whoever stands in it, a lake taken away, a landform laid again.
        let mut moved = reach.elements.clone();
        let others: Vec<_> = group.iter().filter(|&&g| g != at).filter_map(|&g| self.history.undo.get(g).cloned()).collect();
        for d in others {
            moved.extend(self.reach_of(&d).elements);
        }
        match &done.action {
            WorldAction::SdfEdit { edit, index, .. } if edit.op == crate::edit::Op::Carve => self.buries_but(super::buried::Change::Unstroke(edit, *index), &[], &moved),
            WorldAction::PlaceElement(pl) if self.find(pl.id).is_some() => self.buries_but(super::buried::Change::Lift(pl.id), &[], &moved),
            WorldAction::RemoveElement(pl) => self.buries_but(super::buried::Change::Lay(pl), &[], &moved),
            _ => None,
        }
    }

    /// Why `who` may not undo or redo `action` because of another's held plot, respecting any
    /// `Edit::spare` carried by an `SdfEdit`. With `skip_settled`, `Fell` and `Refit` are passed
    /// over (redo checks the swept path of every fall separately).
    pub(super) fn staked_off_action(&mut self, who: &str, action: &WorldAction, skip_settled: bool) -> Option<String> {
        if self.stakes.is_empty() {
            return None;
        }
        match action {
            WorldAction::SdfEdit { edit, .. } => {
                self.staked_off_sparing(who, &edit.influence_bounds(), edit.spare.as_ref().map(|sp| (sp, edit.blend)))
            }
            WorldAction::Many(all) => all.iter().find_map(|a| self.staked_off_action(who, a, skip_settled)),
            WorldAction::Fell { .. } | WorldAction::Refit { .. } if skip_settled => None,
            WorldAction::Become { .. } | WorldAction::Related | WorldAction::Worked { .. } => None,
            other => {
                let mut reach = Reach::default();
                self.reach_into(other, &mut reach);
                reach.boxes.iter().find_map(|b| self.staked_off(who, b))
            }
        }
    }

    /// The land at `at` that `player` owns and `author` does not: a plot of the rule book, the
    /// tile, or the plot `player` holds (R6). What another made in it is the owner's to take back.
    pub(super) fn own_land(&self, player: &str, author: &str, at: [f32; 3]) -> Vec<Box3> {
        let has = |list: &[String], who: &str| list.iter().any(|x| x == who);
        let mut out = Vec::new();
        for plot in &self.rules.plots {
            if plot.contains_point(at) && has(&plot.owners, player) && !has(&plot.owners, author) {
                out.push((plot.lo, plot.hi));
            }
        }
        let tile = crate::rules::tile_of_point(at);
        if self.rules.areas.iter().any(|t| t.tile == tile && has(&t.owners, player) && !has(&t.owners, author)) {
            let w = crate::WIDTH;
            out.push(([tile[0] as f32 * w, f32::MIN, tile[1] as f32 * w], [(tile[0] + 1) as f32 * w, f32::MAX, (tile[1] + 1) as f32 * w]));
        }
        if let Some(s) = self.stake_of(player)
            && s.contains(at)
        {
            out.push((s.lo, s.hi));
        }
        out
    }

    /// The change just made (the last in `history.undo`) is its author's: what they undid is no
    /// longer theirs to redo, and what others undid that it meets is no longer theirs.
    pub(super) fn after_new_change(&mut self) {
        let Some(done) = self.history.undo.last().cloned() else { return };
        self.history.redo_of(&done.author).clear();
        self.trim_others_redo(&done);
    }

    /// What others undid that `done` meets is no longer theirs to redo (called after a new change
    /// and after a redo, so two players cannot redo conflicting changes on top of each other).
    pub(super) fn trim_others_redo(&mut self, done: &Done) {
        let reach = self.reach_of(done);
        self.trim_redo_reach(&reach, Some(&done.author));
    }

    /// Trims every player's redo stack (except `skip_player`, if given) of any entry meeting
    /// `reach` and everything made after it.
    pub(super) fn trim_redo_reach(&mut self, reach: &Reach, skip_player: Option<&str>) {
        let players: Vec<String> = self.history.redo.keys().filter(|p| skip_player != Some(p.as_str())).cloned().collect();
        for p in players {
            let stack = self.history.redo.get(&p).cloned().unwrap_or_default();
            let mut last_met = None;
            for (i, d) in stack.iter().enumerate() {
                if reach.meets(&self.reach_of(d)) {
                    last_met = Some(i);
                }
            }
            // Undone after it (nearer the top) is earlier made, and stays; it and what was made
            // after it (below) go.
            if let Some(i) = last_met
                && let Some(s) = self.history.redo.get_mut(&p)
            {
                s.drain(..=i);
            }
        }
        self.history.redo.retain(|_, s| !s.is_empty());
    }

    /// Check the entire recorded fall before the first part of a redo is
    /// applied. Its cut may be allowed even when the crown crosses a boundary.
    pub(super) fn redo_falls_refused(&self, author: &str, size: f32, action: &WorldAction, excavation: bool) -> Option<String> {
        match action {
            WorldAction::Many(all) => all.iter().find_map(|a| self.redo_falls_refused(author, size, a, excavation)),
            WorldAction::Fell { before, sweeps, .. } => {
                if excavation && let Some(owner) = self.protected_owner(before.id, author) {
                    return Some(format!("would remove support from {owner}'s {}", self.element_name(before.id)));
                }
                self.locked_off(author, before.id).or_else(|| sweeps.iter().find_map(|&b| self.fall_refused(author, size, b)))
            }
            _ => None,
        }
    }

    /// Whether `action` (undone when `!redo`, redone when `redo`) will spawn element `id` into `self.placed`.
    fn action_spawns(action: &WorldAction, redo: bool, id: u32) -> bool {
        match action {
            WorldAction::Many(all) => all.iter().any(|a| Self::action_spawns(a, redo, id)),
            WorldAction::PlaceElement(pl) => redo && pl.id == id,
            WorldAction::PutBack { pl, .. } => redo && pl.id == id,
            WorldAction::RemoveElement(pl) => !redo && pl.id == id,
            WorldAction::SendBack { pl, .. } => !redo && pl.id == id,
            WorldAction::CutElement { original, lower, upper } => {
                if redo { lower.id == id || upper.id == id } else { original.id == id }
            }
            WorldAction::Upgrade { parted, .. } => redo && parted.iter().any(|(pid, _)| *pid == id),
            _ => false,
        }
    }

    /// Why re-adding the joint relations in `to_add` (while removing `to_remove`) would break a
    /// joint invariant (`Holds`, `FittedTo`, `Turns`), if it would.
    pub(super) fn restore_joints_refused(
        &self,
        action: &WorldAction,
        redo: bool,
        to_add: &[crate::graph::Relation],
        to_remove: &[crate::graph::Relation],
        check_shafts: bool,
    ) -> Option<String> {
        use crate::graph::Data;
        for r in to_add {
            match (r.kind, &r.from, &r.to, r.data) {
                (Kind::Holds, Node::Player(p), Node::Element(id), Data::Grip { hand, grip }) => {
                    let spawned = Self::action_spawns(action, redo, *id);
                    if !spawned && self.find(*id).is_none() {
                        return Some(format!("{} is gone", self.element_name(*id)));
                    }
                    let freed = to_remove.iter().any(|x| x.kind == Kind::Holds && x.from == r.from && matches!(x.data, Data::Grip { hand: h, .. } if h == hand));
                    if !freed && self.in_hands(p).into_iter().any(|(k, _, other)| k == hand && other != *id) {
                        return Some("that hand holds something else already: put it down first".into());
                    }
                    let taken_off = to_remove.iter().any(|x| (x.kind == Kind::Holds && x.to == r.to) || (x.kind == Kind::FittedTo && x.from == r.to));
                    if !taken_off && self.is_held(*id) {
                        return Some(format!("{} is held or fitted already", self.element_name(*id)));
                    }
                    if self.characters.get(p).is_none_or(|c| c.spec.hand(hand).is_none())
                        || (!spawned && self.workings_of(*id).is_none_or(|w| w.grip(grip).is_none()))
                    {
                        return Some(format!("{} can no longer be held that way", self.element_name(*id)));
                    }
                }
                (Kind::FittedTo, Node::Element(part), Node::Element(host), Data::Socket(socket)) => {
                    if *part == *host {
                        return Some("cannot fit a thing on itself".into());
                    }
                    let part_spawned = Self::action_spawns(action, redo, *part);
                    let host_spawned = Self::action_spawns(action, redo, *host);
                    let freed_socket = to_remove.iter().any(|x| x.kind == Kind::FittedTo && x.to == r.to && x.data == Data::Socket(socket));
                    if !host_spawned && !freed_socket && self.fitted_on(*host).into_iter().any(|(s, other)| s == socket && other != *part) {
                        return Some(format!("something else is already fitted on {}", self.element_name(*host)));
                    }
                    let freed_part = to_remove.iter().any(|x| (x.kind == Kind::FittedTo && x.from == r.from) || (x.kind == Kind::Holds && x.to == r.from));
                    if !part_spawned && !freed_part && (self.fitted_to(*part).is_some() || self.holder_of(*part).is_some() || self.held.values().any(|h| h.id == *part)) {
                        return Some(format!("{} is held or fitted already", self.element_name(*part)));
                    }
                    if part_spawned || host_spawned {
                        continue;
                    }
                    let (Some(pl), Some(on)) = (self.find(*part), self.find(*host)) else {
                        return Some("one of them is gone".into());
                    };
                    if !pl.clips.is_empty() || !on.clips.is_empty() {
                        return Some("a piece cut from something fits nothing any more".into());
                    }
                    let plug = self.workings_of(*part).and_then(|w| w.plug.as_ref());
                    let sock = self.workings_of(*host).and_then(|w| w.socket(socket));
                    if !matches!((plug, sock), (Some(p), Some(s)) if p.fits == s.fits) {
                        return Some(format!("{} no longer fits on {}", self.element_name(*part), self.element_name(*host)));
                    }
                    if self.assembly_of(*part).contains(host) || self.depth_above(*host) + 1 + self.depth_below(*part) > Self::MOST_DEEP {
                        return Some("too much is fitted on one thing already".into());
                    }
                }
                (Kind::Turns, Node::Element(from), Node::Element(to), _) => {
                    if *from == *to {
                        return Some("a thing cannot turn itself".into());
                    }
                    let freed_from = to_remove.iter().any(|x| x.kind == Kind::Turns && x.from == r.from);
                    if !freed_from && self.graph.from_node(Kind::Turns, &r.from).any(|x| x.to != r.to) {
                        return Some(format!("{} turns something else already", self.element_name(*from)));
                    }
                    let freed_to = to_remove.iter().any(|x| x.kind == Kind::Turns && x.to == r.to);
                    if !freed_to && self.graph.to_node(Kind::Turns, &r.to).any(|x| x.from != r.from) {
                        return Some(format!("{} is turned by something else already", self.element_name(*to)));
                    }
                    if check_shafts && self.find(*from).is_some() && self.find(*to).is_some() && !self.shafts_meet(*from, *to) {
                        return Some(format!("the shafts of {} and {} no longer meet", self.element_name(*from), self.element_name(*to)));
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// Why `author` may not redo the graph changes recorded on `done`, if they may not.
    pub(super) fn redo_graph_refused(&mut self, author: &str, done: &Done) -> Option<String> {
        use crate::rules::Action as Rule;
        if let Some(why) = self.restore_joints_refused(&done.action, true, &done.graph.added, &done.graph.removed, true) {
            return Some(why);
        }
        for r in &done.graph.removed {
            match (r.kind, &r.from, &r.to) {
                (Kind::FittedTo, Node::Element(part), Node::Element(host)) => {
                    if !self.graph.contains(r) {
                        return Some(format!("{} is no longer fitted on {}", self.element_name(*part), self.element_name(*host)));
                    }
                    if matches!(done.action, WorldAction::Related) && self.held_by(author).is_some() {
                        return Some("you are carrying something: set it down before redoing".into());
                    }
                    if self.held.iter().any(|(p, h)| h.id == self.root_of(*part) && p != author)
                        || self.holder_of(*part).is_some_and(|h| h.player != author)
                    {
                        return Some(format!("someone else has {}", self.element_name(*host)));
                    }
                    let at = self.find(*host).map_or([0.0; 3], |pl| pl.pos);
                    for e in [*part, *host] {
                        if let Err(denial) = self.check_rule(author, &Rule::CutOrCarry { at, owner: self.owner_of(e), given: &self.given_of(e), locked: self.is_locked(e) }) {
                            return Some(denial.reason);
                        }
                    }
                    if let Some(why) = self.staked_off_thing(author, *host) {
                        return Some(why);
                    }
                }
                (Kind::Holds, Node::Player(p), Node::Element(id)) if !self.graph.contains(r) => {
                    return Some(format!("{} is no longer held by {p}", self.element_name(*id)));
                }
                _ => {}
            }
        }
        None
    }

    /// Why `author` (of height `size`) may not redo `action` under the world's current rules and
    /// wilderness state, if they may not. A piece the same change made (a cut's, split again as it
    /// settled) is not in the world yet: what it came of is asked, once.
    pub(super) fn redo_refused(&mut self, author: &str, size: f32, action: &WorldAction, graph: &crate::graph::GraphDelta) -> Option<String> {
        use crate::rules::Action as Rule;
        if !matches!(action, WorldAction::Many(_))
            && let Some(why) = self.staked_off_action(author, action, true)
        {
            return Some(why);
        }
        match action {
            WorldAction::SdfEdit { edit, promoted_ids, .. } => {
                if edit.op == crate::edit::Op::Add
                    && let Some(why) = self.buries(super::buried::Change::Stroke(edit), &[])
                {
                    return Some(why);
                }
                let (lo, hi) = edit.influence_bounds();
                let spare = edit.spare.as_ref().map(|sp| (sp, edit.blend));
                if let Err(d) = self.rules.check_sparing(author, &Rule::Sculpt { lo, hi, player_size: size, is_water: edit.material == Some(crate::Material::Water) }, self.shared(), spare) {
                    return Some(d.reason);
                }
                if let Some(why) = self.stroke_blocks_route(edit) {
                    return Some(why);
                }
                if edit.op == crate::edit::Op::Carve
                    && let Some(why) = promoted_ids.iter().find_map(|&(id, _)| self.others_rest_on(author, id))
                {
                    return Some(why);
                }
                None
            }
            WorldAction::ElementSdfEdit { id, edit, .. } => {
                let pl = self.find(*id)?.clone();
                if let Some(why) = self.in_use(*id, author).or_else(|| self.seat_in_use(*id)) {
                    return Some(why);
                }
                if edit.op == crate::edit::Op::Carve
                    && let Some(why) = self.others_rest_on(author, *id)
                {
                    return Some(why);
                }
                let world = crate::cut::local_edit_to_world(edit, pl.transform());
                self.check_rule(author, &Rule::SculptElement { at: world.center, player_size: size, owner: self.owner_of(*id), given: &self.given_of(*id), locked: self.is_locked(*id) })
                    .err()
                    .map(|d| d.reason)
            }
            WorldAction::PlaceElement(pl) => {
                if let Err(d) = self.check_rule(author, &Rule::PlaceElement { at: pl.pos, player_size: size }) {
                    return Some(d.reason);
                }
                self.place_refused(author, pl).or_else(|| self.buries(super::buried::Change::Lay(pl), &[]))
            }
            WorldAction::RemoveElement(pl) => {
                self.find(pl.id)?;
                if let Some((_, on)) = self.fitted_on(pl.id).first() {
                    return Some(format!("{} is fitted on {}: take it off first", self.element_name(*on), self.element_name(pl.id)));
                }
                if let Some(why) = self.in_use(pl.id, author).or_else(|| self.anothers_kept(author, pl.id)).or_else(|| self.others_rest_on(author, pl.id)).or_else(|| self.buries(super::buried::Change::Lift(pl.id), &[])) {
                    return Some(why);
                }
                self.check_rule(author, &Rule::RemoveElement { at: pl.pos, owner: self.owner_of(pl.id), given: &self.given_of(pl.id), locked: self.is_locked(pl.id) })
                    .err()
                    .map(|d| d.reason)
            }
            WorldAction::CutElement { original, .. } => {
                self.find(original.id)?;
                if let Some((_, on)) = self.fitted_on(original.id).first() {
                    return Some(format!("{} is fitted on {}: take it off first", self.element_name(*on), self.element_name(original.id)));
                }
                if let Some(why) = self.in_use(original.id, author).or_else(|| self.seat_in_use(original.id)).or_else(|| self.others_rest_on(author, original.id)) {
                    return Some(why);
                }
                if let Err(d) = self.check_rule(author, &Rule::CutOrCarry { at: original.pos, owner: self.owner_of(original.id), given: &self.given_of(original.id), locked: self.is_locked(original.id) }) {
                    return Some(d.reason);
                }
                if self.in_wilderness(original.pos) { self.wild_quota_refused(author, self.owner_of(original.id)) } else { None }
            }
            WorldAction::RelocateElement { id, before, after, dropped } => {
                let mut pl = self.find(*id)?.clone();
                let releasing = graph.removed.iter().any(|r| {
                    (r.kind == Kind::Holds && r.to == Node::Element(*id) && r.from == Node::Player(author.to_string()))
                        || (r.kind == Kind::FittedTo && r.from == Node::Element(*id))
                });
                let blocked = if releasing { None } else { self.in_use(*id, author) };
                if let Some(why) = blocked.or_else(|| self.others_rest_on(author, *id)) {
                    return Some(why);
                }
                // Taken up, or shoved, where it was; and set down, if it was, where it went.
                if let Err(d) = self.check_rule(author, &Rule::CutOrCarry { at: before.pos, owner: self.owner_of(*id), given: &self.given_of(*id), locked: self.is_locked(*id) }) {
                    return Some(d.reason);
                }
                if !dropped {
                    return None;
                }
                if let Err(d) = self.check_rule(author, &Rule::PlaceElement { at: after.pos, player_size: size }) {
                    return Some(d.reason);
                }
                pl.set_transform(*after);
                self.drop_refused(author, &pl, before.pos)
            }
            WorldAction::SendBack { pl, .. } => self.send_back_redo_refused(author, pl.id),
            WorldAction::PutBack { pl, from } => {
                if !self.returned_to(from).iter().any(|p| p.id == pl.id) {
                    return Some("it is no longer kept aside for you".into());
                }
                self.put_back_refused(author, size, pl)
            }
            WorldAction::Many(all) => all.iter().find_map(|a| self.redo_refused(author, size, a, graph)),
            // An upgrade is worked out again as it is redone, its owner asked first (`upgrade`).
            WorldAction::Fell { .. } | WorldAction::Refit { .. } | WorldAction::Upgrade { .. } | WorldAction::Become { .. } | WorldAction::Related => None,
            WorldAction::Worked { spent, .. } => spent
                .filter(|(id, j)| self.tank_left(*id).unwrap_or(0) < *j)
                .map(|(id, _)| format!("{} has not enough left in its tank", self.element_name(id))),
        }
    }

    /// `done`, to be redone now, its terrain edit (if it made one) at the end of the log: its edit
    /// index, its promotions, and its graph delta moved there.
    pub(super) fn retarget_edit(&self, done: &mut Done) {
        let Some(old) = done.action.terrain_edit() else { return };
        done.retarget_terrain_edit(old, self.edits.len());
    }
}


impl World {
    /// Whether the world is shared: more than one player is in it. Played alone, every tile no one
    /// claimed is its player's; shared, such a tile is the wilderness (`RolePolicy::wilderness`).
    pub fn shared(&self) -> bool {
        self.players.len() > 1
    }

    /// `player`'s `rule` checked by the rule book, the world shared or not.
    pub(super) fn check_rule(&self, player: &str, rule: &crate::rules::Action<'_>) -> Result<(), crate::rules::Denial> {
        self.rules.check_in(player, rule, self.shared())
    }

    /// Whether `at` is in the wilderness: the world is shared, and no one claimed its tile or a plot
    /// about it.
    pub fn in_wilderness(&self, at: [f32; 3]) -> bool {
        self.shared() && self.rules.area_policy(crate::rules::tile_of_point(at)).is_none_or(|a| !a.is_claimed()) && !self.rules.plots.iter().any(|p| !p.owners.is_empty() && p.contains_point(at))
    }

    /// How many elements `player` currently owns in the wilderness.
    pub(super) fn wild_count(&self, player: &str) -> usize {
        self.placed.iter().filter(|e| self.graph.owner_of(e.id) == Some(player) && self.in_wilderness(e.pos)).count()
    }

    /// Why `player` may not bring one thing more into the wilderness for `owner` (themself, if no
    /// one owns it): its owner has their quota there already.
    pub(super) fn wild_quota_refused(&self, player: &str, owner: Option<&str>) -> Option<String> {
        let who = owner.unwrap_or(player);
        let count = self.wild_count(who);
        if count < self.rules.wild_quota(self.played(who)) as usize {
            return None;
        }
        Some(if who == player {
            format!("you have placed {count} things in the wilderness, as many as one may: take one up first")
        } else {
            format!("{who} has placed {count} things in the wilderness, as many as one may: one must be taken up first")
        })
    }

    /// Why `player` may not carry, cut, shove or take away the element `id`, if they may not:
    /// another's things rest on it or hang from it, through any number of others, and that one has
    /// not given them leave (`WORLD_PLAN.md`, V: a person does not carry off the log a tiny's house
    /// rests on). Leave is being let into their plot (`Action::Welcome`), or building where they
    /// own the land (a role the rule book gives).
    pub(super) fn others_rest_on(&self, player: &str, id: u32) -> Option<String> {
        /// The most things asked above one: a deeper stack is refused rather than letting another's
        /// work past the cap be moved out from under them.
        const MOST: usize = 256;
        let mut seen = std::collections::BTreeSet::from([id]);
        let mut next = vec![id];
        while let Some(at) = next.pop() {
            let above: Vec<u32> = self
                .graph
                .into_node(&Node::Element(at))
                .filter(|r| Graph::rests_on_host(r.kind) || self.graph.holds_up(r.kind))
                .filter_map(|r| r.from.element())
                .collect();
            for e in above {
                if !seen.insert(e) {
                    continue;
                }
                if let Some(owner) = self.owner_of(e).filter(|o| *o != player)
                    && !self.has_leave(owner, player)
                {
                    let (whose, what) = (owner.to_string(), self.element_name(e));
                    let on = if at == id { "it" } else { "what rests on it" };
                    return Some(format!("{whose}'s {what} rests on {on}: it is moved only with {whose}'s leave"));
                }
                if seen.len() >= MOST {
                    return Some("too many things rest on it to check safely".into());
                }
                next.push(e);
            }
        }
        None
    }

    /// Excavation may not set someone else's placement falling without
    /// leave. Use the same test to decide whether to stage the excavation.
    pub(super) fn protected_owner(&self, id: u32, player: &str) -> Option<&str> {
        self.owner_of(id).filter(|&owner| owner != player && (!self.has_leave(owner, player) || self.locked_off(player, id).is_some()))
    }

    /// Whether `owner` has let `player` build among their things: into the plot they hold, or as a
    /// player given a role in a plot or a tile of theirs.
    pub(super) fn has_leave(&self, owner: &str, player: &str) -> bool {
        self.stake_of(owner).is_some_and(|s| s.guests.contains(player))
            || self.rules.plots.iter().any(|plot| plot.is_owner(owner) && (plot.is_owner(player) || plot.is_member(player)))
            || self.rules.areas.iter().any(|a| a.is_owner(owner) && (a.is_owner(player) || a.role_of(player) == crate::rules::Role::Member))
    }

    /// Why `player` may not change the element `id` now, if they may not: someone carries it, or
    /// another paddles it.
    pub(super) fn in_use(&self, id: u32, player: &str) -> Option<String> {
        if self.is_held(id) {
            return Some(format!("{} is being carried: set it down first", self.element_name(id)));
        }
        let (who, _) = self.piloting.iter().find(|(p, b)| **b == id && **p != player)?;
        Some(format!("{who} is paddling {}: it cannot be changed now", self.element_name(id)))
    }

    /// Why the element `id` cannot be cut, split, or carved right now: someone is sitting on it or
    /// working one of its controls (I3).
    pub(super) fn seat_in_use(&self, id: u32) -> Option<String> {
        if let Some(r) = self.graph.to_node(crate::graph::Kind::SeatedIn, &crate::graph::Node::Element(id)).next() {
            let who = match &r.from {
                crate::graph::Node::Player(p) => p.as_str(),
                _ => "someone",
            };
            return Some(format!("{who} is sitting on {}: it cannot be changed now", self.element_name(id)));
        }
        if let Some(r) = self.graph.to_node(crate::graph::Kind::Works, &crate::graph::Node::Element(id)).next() {
            let who = match &r.from {
                crate::graph::Node::Player(p) => p.as_str(),
                _ => "someone",
            };
            return Some(format!("{who} is working {}: it cannot be changed now", self.element_name(id)));
        }
        None
    }

    /// Why `player` may not place `pl` (not yet in the world), if they may not: anywhere, it would
    /// stand in a route; in the wilderness, a landform changes the land, or they have placed their
    /// quota there.
    pub(super) fn place_refused(&mut self, player: &str, pl: &PlacedElement) -> Option<String> {
        if self.in_wilderness(pl.pos) {
            if self.catalog.get(&pl.module).is_some_and(|c| c.is_sdf()) {
                return Some("a landform changes the land: none is placed in the wilderness".into());
            }
            if let Some(why) = self.wild_quota_refused(player, None) {
                return Some(why);
            }
        }
        self.blocks_route(pl)
    }

    /// Why `player` may not set `pl` (already in the world, picked up from `from_pos`) down at
    /// `pl.pos`, if they may not: anywhere, it would stand in a route; in the wilderness, bringing
    /// a landform or exceeding the wilderness quota when crossing into it from outside.
    pub(super) fn drop_refused(&mut self, player: &str, pl: &PlacedElement, from_pos: [f32; 3]) -> Option<String> {
        if self.in_wilderness(pl.pos) && !self.in_wilderness(from_pos) {
            if self.catalog.get(&pl.module).is_some_and(|c| c.is_sdf()) {
                return Some("a landform changes the land: none is placed in the wilderness".into());
            }
            if let Some(why) = self.wild_quota_refused(player, self.owner_of(pl.id)) {
                return Some(why);
            }
        }
        self.blocks_route(pl)
    }

    /// `actor` in the world: joined if they were not; what the world did to their body since they
    /// last acted (carried by what they stood on, moved with their seat) given to it; then their
    /// body, as they bring it, kept (`World::players`).
    pub(super) fn bring_in(&mut self, id: &str, body: &mut crate::body::Body) {
        if self.moved_bodies.remove(id)
            && let Some(kept) = self.players.get(id)
        {
            body.feet = kept.feet;
            body.yaw = kept.yaw;
            body.seat = kept.seat;
            body.velocity = kept.velocity;
        }
        self.players.insert(id.to_string(), body.clone());
    }

    /// `player`'s body as the world knows it, if they are in it.
    pub fn body_of(&self, player: &str) -> Option<&crate::body::Body> {
        self.players.get(player)
    }

    /// What the world did to `player`'s body since they last acted (carried, moved with a seat),
    /// given to `body`: whether it did anything. A window asks it each frame before stepping.
    pub fn take_moved(&mut self, player: &str, body: &mut crate::body::Body) -> bool {
        if !self.moved_bodies.contains(player) {
            return false;
        }
        self.bring_in(player, body);
        true
    }

    /// The bodies of every player but `except`, as things in the way: `(who, body)`.
    pub(super) fn others_in_way(&self, except: &[&str]) -> Vec<super::moves::InBody> {
        self.players
            .iter()
            .filter(|(p, _)| !except.contains(&p.as_str()))
            .map(|(p, b)| (p.clone(), super::moves::InTheWay::of(b.feet, b.size)))
            .collect()
    }

    /// Every other player's body moved where their seat now is, if they sit in something (it may
    /// have moved, or be gone).
    pub(super) fn follow_others_seats(&mut self, actor: &str) {
        let others: Vec<String> = self.players.keys().filter(|p| *p != actor).cloned().collect();
        for p in others {
            let Some(mut body) = self.players.get(&p).cloned() else { continue };
            if body.seat.is_none() && self.seat_of(&p).is_none() {
                continue;
            }
            let was = (body.feet, body.yaw, body.seat.map(|s| (s.at, s.facing, s.element)));
            self.follow_seat(&p, &mut body);
            if (body.feet, body.yaw, body.seat.map(|s| (s.at, s.facing, s.element))) != was {
                self.players.insert(p.clone(), body);
                self.moved_bodies.insert(p);
            }
        }
    }

    /// `Action::Depart`: the actor leaves the world. What they carry is put down where they are and
    /// falls as anything falls (or returned to where they picked it up if putting it down here is
    /// refused by rules or a route); they get up from their seat and let go of what they work (a
    /// vehicle they drive stops where it is); they let go of a helm. Nothing they made changes
    /// hands.
    pub(super) fn depart(&mut self, actor: &mut super::Actor<'_>) -> super::Outcome {
        let mut said = Vec::new();
        if let Some(held) = self.held_by(actor.id) {
            let scale = self.find(held.id).map_or(held.from.scale, |pl| pl.scale);
            let at = actor.body.feet.map(|c| c as f32);
            let tf = self.lifted_clear(held.id, crate::compose::PlacementTransform::with_rot(at, held.from.rot, scale));
            let may_drop = self.check_rule(actor.id, &crate::rules::Action::PlaceElement { at: tf.pos, player_size: actor.body.size }).is_ok()
                && self.find(held.id).cloned().is_none_or(|mut pl| {
                    pl.set_transform(tf);
                    self.drop_refused(actor.id, &pl, held.from.pos).or_else(|| self.staked_off_at(actor.id, &pl)).is_none()
                });
            if may_drop {
                self.release_held(actor.id, tf, true, None);
                self.shaken(held.id);
                self.unrelate_moved(held.id);
                if self.physics_of(held.id).is_some_and(|p| p.rooted) && !self.graph.contains(&crate::graph::Relation::uprooted(held.id)) {
                    self.relate(crate::graph::Relation::uprooted(held.id));
                }
                self.settle_relations(held.id);
                self.pending.mend.insert(held.id);
                self.pending.unsteady.insert(held.id);
                said.push(format!("put {} down", self.element_name(held.id)));
            } else {
                self.release_held(actor.id, held.from, false, None);
                said.push(format!("returned {}", self.element_name(held.id)));
            }
        }
        said.extend(self.empty_hands(actor, |_| true));
        if self.seat_of(actor.id).is_some() || self.work_of(actor.id).is_some() {
            let _ = self.leave(actor);
            said.push("got up".into());
        }
        self.piloting.remove(actor.id);
        self.held_inputs.remove(actor.id);
        self.moved_bodies.remove(actor.id);
        self.gazes.remove(actor.id);
        self.carried.remove(actor.id);
        if self.players.remove(actor.id).is_none() && said.is_empty() {
            return super::Outcome::Unchanged("not in the world".into());
        }
        said.push("left the world".into());
        super::Outcome::Done(self.summary(said.join("; ")))
    }
}

/// Whether all that `action` says of the element `id` is that it was worked with.
fn only_worked(action: &WorldAction, id: u32) -> bool {
    match action {
        WorldAction::Many(all) => all.iter().all(|a| only_worked(a, id)),
        WorldAction::Worked { .. } => true,
        other => !other.elements().contains(&id),
    }
}

/// A region with players' bodies in it, solid (R1): what a player walks in, so they meet each
/// other as they meet a wall (`World::walking`). A body is balls up its axis, as `Body` collides.
pub struct AmongBodies<R: crate::Region> {
    pub region: R,
    /// Each other body: its balls' middles and how wide they are.
    pub bodies: Vec<([[f32; 3]; 5], f32)>,
}

impl<R: crate::Region> crate::Region for AmongBodies<R> {
    fn sample(&mut self, points: &[[f32; 3]], size: f32, out: &mut Vec<crate::Answer>) -> crate::Result<()> {
        self.region.sample(points, size, out)?;
        for (p, ans) in points.iter().zip(out.iter_mut()) {
            for (balls, r) in &self.bodies {
                for c in balls {
                    let d = ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2)).sqrt() - r;
                    if d < ans.distance {
                        *ans = crate::Answer { distance: d, material: crate::Material::Wood, ..*ans };
                    }
                }
            }
        }
        Ok(())
    }

    fn describe(&mut self) -> crate::Result<crate::Description> {
        self.region.describe()
    }

    fn element_bounds(&mut self) -> crate::Result<Option<crate::ElementBounds>> {
        self.region.element_bounds()
    }

    fn holds(&mut self, lo: [f32; 3], hi: [f32; 3]) -> crate::Result<Vec<crate::Hold>> {
        self.region.holds(lo, hi)
    }

    fn scatter(&mut self) -> crate::Result<Vec<crate::Scatter>> {
        self.region.scatter()
    }
}

impl World {
    /// What `player` walks in: the world as bodies meet it (`combined`), with every other player's
    /// body solid in it (R1).
    pub fn walking(&mut self, player: &str) -> AmongBodies<crate::scene::Combined<'_, crate::compose::Composed<crate::atlas::Atlas<crate::Wasm>, std::sync::Arc<crate::compose::ComposedLog>>>> {
        let bodies = self.others_in_way(&[player]).into_iter().map(|(_, b)| b.balls()).collect();
        AmongBodies { region: self.combined(), bodies }
    }
}
