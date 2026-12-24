//! Undo and redo (`WORLD_PLAN.md`, phase E): what each change did, kept so it can be undone, across
//! sculpting, promotion, placing, chopping and moving.
//!
//! **Each player their own** (R1): every change keeps who made it. A player's undo takes back
//! their own last change, wherever it is among the others' (`World::undo`), and is refused when a
//! later change of another's rests on it or relates to it; what they undid is theirs to redo.
//! The terrain's edits are numbered by their place in the log, so a stroke taken out from among
//! the others moves those after it one place down, wherever they are named (`renumber_edits`).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::Material;
use crate::math::Exact;
use crate::compose::{PlacedElement, PlacementTransform};
use crate::edit::Edit;
use crate::graph::GraphDelta;

/// One change, as undo and redo need it.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum WorldAction {
    /// A stamp on the terrain, made at `index` in the edit log, and the scene elements it promoted
    /// (id, edit index). A carve that takes only some materials keeps its field, to be done again.
    SdfEdit { edit: Edit, index: usize, promoted_ids: Vec<(u32, usize)>, mask: Option<Arc<crate::edit::MaskField>> },
    /// A stamp on a placed element, in its frame, and whether it promoted it (at that edit index).
    ElementSdfEdit { id: u32, edit: Edit, newly_promoted: Option<usize> },
    PlaceElement(PlacedElement),
    RemoveElement(PlacedElement),
    /// An element chopped into a lower and an upper piece.
    CutElement { original: Box<PlacedElement>, lower: Box<PlacedElement>, upper: Box<PlacedElement> },
    /// Another's thing on the author's land sent back to its owner `to` after notice (V), kept aside
    /// for them as it was.
    SendBack { pl: Box<PlacedElement>, to: String },
    /// What was sent back to `from` put down again by them, as it now stands.
    PutBack { pl: Box<PlacedElement>, from: String },
    /// An element moved: carried and set down (`dropped`), or shoved.
    RelocateElement { id: u32, before: PlacementTransform, after: PlacementTransform, dropped: bool },
    /// An element fallen (phase G): as it was, and as it came to rest (with the terrain's carves
    /// into it its own, if it was promoted).
    /// Keep each swept box even on open ground. A new plot can exist by redo.
    Fell { before: PlacedElement, after: PlacedElement, sweeps: Vec<super::shared::Box3> },
    /// An element fitted again to the opening it fills, once a change reached it (phase I): as it
    /// was, and as it was made for the opening as it is now (new params, where the new site is).
    Refit { before: PlacedElement, after: PlacedElement },
    /// An element given another version of its module (`upgrade`): as it was and as it was made,
    /// the bytes of each version (SHA-256), and the life it had, if it lived.
    Upgrade {
        before: Box<PlacedElement>,
        after: Box<PlacedElement>,
        from: String,
        to: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        life: Option<Box<super::lives::Record>>,
        /// What was parted from it, each a thing placed and fitted by the changes after this one.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        parted: Vec<(u32, super::Parted)>,
    },
    /// A player became a character, or themself again (`None`), phase L: what they were and are,
    /// and their body's height before and after, so undo and redo restore `Body` cleanly.
    Become {
        player: String,
        before: Option<super::ActiveCharacter>,
        after: Option<super::ActiveCharacter>,
        before_size: f32,
        after_size: f32,
    },
    /// Several changes one action made (a cut, then what came apart and fell), in order.
    Many(Vec<WorldAction>),
    /// A declared relation begun or ended (phase O): only the graph changed (its delta, kept with
    /// it, is undone and redone).
    Related,
    /// What a stroke or a filled tank changed of the things themselves (ISLAND_PLAN.md, I5): the parts
    /// worn, by element and part, and by how many strokes; joules drawn from a tank, and put in one. Undone and
    /// redone as differences, so what the clock used meanwhile stays used.
    Worked { worn: Vec<(u32, u16, u32)>, spent: Option<(u32, u64)>, filled: Option<(u32, u64)> },
}

/// Whether a pose an action names is where the element stood before it, or stands after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    Before,
    After,
}

impl WorldAction {
    /// Every place in the edit log it names (an edit's, or where an element begins to be carved)
    /// renumbered by `to`.
    pub fn renumber_edits(&mut self, to: &dyn Fn(usize) -> usize) {
        fn element(pl: &mut PlacedElement, to: &dyn Fn(usize) -> usize) {
            pl.after_edits = to(pl.after_edits);
            pl.promoted = pl.promoted.map(to);
        }
        match self {
            WorldAction::SdfEdit { index, promoted_ids, .. } => {
                *index = to(*index);
                for (_, i) in promoted_ids {
                    *i = to(*i);
                }
            }
            WorldAction::ElementSdfEdit { newly_promoted, .. } => *newly_promoted = newly_promoted.map(to),
            WorldAction::PlaceElement(pl) | WorldAction::RemoveElement(pl) => element(pl, to),
            WorldAction::SendBack { pl, .. } | WorldAction::PutBack { pl, .. } => element(pl, to),
            WorldAction::CutElement { original, lower, upper } => {
                for pl in [original, lower, upper] {
                    element(pl, to);
                }
            }
            WorldAction::Fell { before, after, .. } | WorldAction::Refit { before, after } => {
                element(before, to);
                element(after, to);
            }
            WorldAction::Upgrade { before, after, .. } => {
                element(before, to);
                element(after, to);
            }
            WorldAction::Many(all) => {
                for a in all {
                    a.renumber_edits(to);
                }
            }
            WorldAction::RelocateElement { .. } | WorldAction::Become { .. } | WorldAction::Related | WorldAction::Worked { .. } => {}
        }
    }

    /// Every place it names an element standing, in order, and whether the
    /// element stood there before the change or stands there after it.
    pub fn visit_poses(&mut self, f: &mut dyn FnMut(u32, &mut [f32; 3], When)) {
        match self {
            WorldAction::PlaceElement(pl) => f(pl.id, &mut pl.pos, When::After),
            WorldAction::RemoveElement(pl) => f(pl.id, &mut pl.pos, When::Before),
            WorldAction::SendBack { pl, .. } => f(pl.id, &mut pl.pos, When::Before),
            WorldAction::PutBack { pl, .. } => f(pl.id, &mut pl.pos, When::After),
            WorldAction::CutElement { original, lower, upper } => {
                f(original.id, &mut original.pos, When::Before);
                f(lower.id, &mut lower.pos, When::After);
                f(upper.id, &mut upper.pos, When::After);
            }
            WorldAction::Fell { before, after, sweeps } => {
                let (from, to) = (before.pos, after.pos);
                f(before.id, &mut before.pos, When::Before);
                f(after.id, &mut after.pos, When::After);
                // Growth can carry either endpoint of a stored fall. Enclose
                // both translations when only one end moved with its support.
                if (from, to) != (before.pos, after.pos) {
                    for i in 0..3 {
                        let a = before.pos[i] - from[i];
                        let b = after.pos[i] - to[i];
                        for (lo, hi) in &mut *sweeps {
                            lo[i] += a.least(b);
                            hi[i] += a.most(b);
                        }
                    }
                }
            }
            WorldAction::Refit { before, after } => {
                f(before.id, &mut before.pos, When::Before);
                f(after.id, &mut after.pos, When::After);
            }
            WorldAction::Upgrade { before, after, .. } => {
                f(before.id, &mut before.pos, When::Before);
                f(after.id, &mut after.pos, When::After);
            }
            WorldAction::RelocateElement { id, before, after, .. } => {
                f(*id, &mut before.pos, When::Before);
                f(*id, &mut after.pos, When::After);
            }
            WorldAction::Many(all) => all.iter_mut().for_each(|a| a.visit_poses(f)),
            WorldAction::SdfEdit { .. } | WorldAction::ElementSdfEdit { .. } | WorldAction::Become { .. } | WorldAction::Related | WorldAction::Worked { .. } => {}
        }
    }

    pub(super) fn excavates(&self) -> bool {
        match self {
            WorldAction::SdfEdit { edit, .. } => edit.op == crate::edit::Op::Carve,
            WorldAction::Many(all) => all.iter().any(Self::excavates),
            _ => false,
        }
    }

    /// The terrain edit it made, and where in the log, if it made one.
    pub fn terrain_edit(&self) -> Option<usize> {
        match self {
            WorldAction::SdfEdit { index, .. } => Some(*index),
            WorldAction::Many(all) => all.iter().find_map(WorldAction::terrain_edit),
            _ => None,
        }
    }

    /// The elements it changed (placed, took away, cut, moved, carved, promoted), in order, once
    /// each.
    pub fn elements(&self) -> Vec<u32> {
        let mut out = Vec::new();
        self.elements_into(&mut out);
        out.sort_unstable();
        out.dedup();
        out
    }

    fn elements_into(&self, out: &mut Vec<u32>) {
        match self {
            WorldAction::SdfEdit { promoted_ids, .. } => out.extend(promoted_ids.iter().map(|&(id, _)| id)),
            WorldAction::ElementSdfEdit { id, .. } | WorldAction::RelocateElement { id, .. } => out.push(*id),
            WorldAction::PlaceElement(pl) | WorldAction::RemoveElement(pl) => out.push(pl.id),
            WorldAction::SendBack { pl, .. } | WorldAction::PutBack { pl, .. } => out.push(pl.id),
            WorldAction::CutElement { original, lower, upper } => out.extend([original.id, lower.id, upper.id]),
            WorldAction::Fell { before, after, .. } | WorldAction::Refit { before, after } => out.extend([before.id, after.id]),
            WorldAction::Upgrade { before, parted, .. } => out.extend(std::iter::once(before.id).chain(parted.iter().map(|p| p.0))),
            WorldAction::Many(all) => {
                for a in all {
                    a.elements_into(out);
                }
            }
            WorldAction::Worked { worn, spent, filled } => {
                out.extend(worn.iter().map(|w| w.0));
                out.extend(spent.iter().chain(filled).map(|t| t.0));
            }
            WorldAction::Become { .. } | WorldAction::Related => {}
        }
    }

    /// The modules of every element it names as it was or as it was made: what undoing or redoing
    /// it may need again.
    pub(super) fn modules_into(&self, out: &mut std::collections::BTreeSet<String>) {
        let all: Vec<&PlacedElement> = match self {
            WorldAction::PlaceElement(pl) | WorldAction::RemoveElement(pl) => vec![pl],
            WorldAction::SendBack { pl, .. } | WorldAction::PutBack { pl, .. } => vec![pl],
            WorldAction::CutElement { original, lower, upper } => vec![original, lower, upper],
            WorldAction::Fell { before, after, .. } | WorldAction::Refit { before, after } => vec![before, after],
            WorldAction::Upgrade { before, after, parted, .. } => {
                out.extend(parted.iter().map(|p| p.1.module.clone()));
                vec![before, after]
            }
            WorldAction::Many(all) => return all.iter().for_each(|a| a.modules_into(out)),
            WorldAction::SdfEdit { .. } | WorldAction::ElementSdfEdit { .. } | WorldAction::RelocateElement { .. } | WorldAction::Become { .. } | WorldAction::Related | WorldAction::Worked { .. } => vec![],
        };
        out.extend(all.into_iter().map(|pl| pl.module.clone()));
    }
}

/// A change kept for undo: who made it, what it did to the world, to the graph, and to player
/// inventories.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Done {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<super::projects::Change>,
    pub action: WorldAction,
    pub graph: GraphDelta,
    /// Signed material mass deltas `(player_id, material, delta_kg)` applied by this action.
    pub inventory: Vec<(String, Material, f32)>,
    /// It settled further what the change before it left unsettled (`Action::Settle`): undone and
    /// redone with that one.
    pub continues: bool,
    /// The player who made it (`World::apply` names it once the action is done); only they undo it.
    pub author: String,
}

impl Done {
    /// Every place in the edit log it names renumbered by `to`, in what it did and in its graph
    /// delta; what its delta says of the edit `gone` (taken out) is dropped.
    pub fn renumber_edits(&mut self, to: &dyn Fn(usize) -> usize, gone: Option<usize>) {
        self.action.renumber_edits(to);
        self.graph.renumber_edits(&|i| (Some(i as usize) != gone).then(|| to(i as usize) as u32));
    }

    /// Moves `done`'s own undone terrain edit from `old` to `now` (at the end of the edit log on
    /// redo): its `SdfEdit` index, promotions at or after `old`, and `Node::Edit(old)` in its
    /// graph delta. Pre-existing `after_edits` of elements placed before `old` stay untouched.
    pub fn retarget_terrain_edit(&mut self, old: usize, now: usize) {
        if old == now {
            return;
        }
        let shift = |i: usize| if i >= old { i - old + now } else { i };
        fn shift_promoted(pl: &mut PlacedElement, shift: &impl Fn(usize) -> usize) {
            pl.promoted = pl.promoted.map(shift);
        }
        fn retarget_action(action: &mut WorldAction, shift: &impl Fn(usize) -> usize) {
            match action {
                WorldAction::SdfEdit { index, promoted_ids, .. } => {
                    *index = shift(*index);
                    for (_, i) in promoted_ids {
                        *i = shift(*i);
                    }
                }
                WorldAction::ElementSdfEdit { newly_promoted, .. } => *newly_promoted = newly_promoted.map(shift),
                WorldAction::PlaceElement(pl) | WorldAction::RemoveElement(pl) => shift_promoted(pl, shift),
                WorldAction::SendBack { pl, .. } | WorldAction::PutBack { pl, .. } => shift_promoted(pl, shift),
                WorldAction::CutElement { original, lower, upper } => {
                    for pl in [original, lower, upper] {
                        shift_promoted(pl, shift);
                    }
                }
                WorldAction::Fell { before, after, .. } | WorldAction::Refit { before, after } => {
                    shift_promoted(before, shift);
                    shift_promoted(after, shift);
                }
                WorldAction::Upgrade { before, after, .. } => {
                    shift_promoted(before, shift);
                    shift_promoted(after, shift);
                }
                WorldAction::Many(all) => {
                    for a in all {
                        retarget_action(a, shift);
                    }
                }
                WorldAction::RelocateElement { .. } | WorldAction::Become { .. } | WorldAction::Related | WorldAction::Worked { .. } => {}
            }
        }
        retarget_action(&mut self.action, &shift);
        self.graph.renumber_edits(&|i| Some(if i as usize == old { now as u32 } else { i }));
    }
}

/// Changes to undo, every player's in the order they were made, and what each player undid, to
/// redo.
///
/// Each change is shared (`Arc`), so the history a world's state keeps (`State`, R3) costs a pointer a
/// change, however much was played.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct History {
    /// Removed lives stay dormant while they can be undone or put back.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) dormant: BTreeMap<u32, super::lives::Record>,
    /// And what was kept of each thing itself (`things`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(super) dormant_things: BTreeMap<u32, super::things::Thing>,
    pub undo: Vec<Arc<Done>>,
    pub redo: BTreeMap<String, Vec<Arc<Done>>>,
    /// Changes pushed, ever: so `World::apply` knows whether the action it applied pushed one, to
    /// give it the action's graph delta.
    pub pushed: u64,
    /// Nothing is kept while it is (`Action::Toil`).
    #[serde(skip)]
    pub(super) muted: bool,
}

impl History {
    /// A new change: undoable. Its author and its graph and inventory deltas are given once the
    /// action is done (`World::apply`), and what of others' undoing it overlaps is no longer
    /// redone then.
    pub fn push(&mut self, action: WorldAction) {
        if self.muted {
            return;
        }
        self.undo.push(Arc::new(Done { project: None, action, graph: GraphDelta::default(), inventory: Vec::new(), continues: false, author: String::new() }));
        self.pushed += 1;
    }

    /// The last `n` changes pushed made one, undone and redone together.
    pub fn join_last(&mut self, n: usize) {
        let n = n.min(self.undo.len());
        if n < 2 {
            return;
        }
        let tail = self.undo.split_off(self.undo.len() - n);
        let mut actions = Vec::with_capacity(tail.len());
        let mut graph = GraphDelta::default();
        let mut inventory = Vec::new();
        let mut continues = false;
        let mut author = String::new();
        for (i, d) in tail.into_iter().map(Arc::unwrap_or_clone).enumerate() {
            if i == 0 {
                continues = d.continues;
            }
            if author.is_empty() && !d.author.is_empty() {
                author = d.author;
            }
            actions.push(d.action);
            graph.extend(d.graph);
            inventory.extend(d.inventory);
        }
        self.undo.push(Arc::new(Done { project: None, action: WorldAction::Many(actions), graph, inventory, continues, author }));
    }

    /// Where `player`'s last change is among every player's.
    pub fn last_by(&self, player: &str) -> Option<usize> {
        self.undo.iter().rposition(|d| d.author == player)
    }

    /// What `player` undid, to redo, the next on top.
    pub fn redo_of(&mut self, player: &str) -> &mut Vec<Arc<Done>> {
        self.redo.entry(player.to_string()).or_default()
    }

    /// Every change kept, to undo and to redo, renumbered by `to` (`Done::renumber_edits`).
    ///
    /// A redo entry that made a terrain edit at `own` (and any `continues` entry below it) is
    /// already undone: if `gone >= own`, the removed edit was made after it and cannot be anything
    /// it names (`gone == own` is another player's edit shifted into its old slot, not its own).
    pub fn renumber_edits(&mut self, to: &dyn Fn(usize) -> usize, gone: Option<usize>) {
        for d in &mut self.undo {
            Arc::make_mut(d).renumber_edits(to, gone);
        }
        for stack in self.redo.values_mut() {
            let mut group_own: Option<usize> = None;
            for d in stack.iter_mut().rev() {
                if !d.continues {
                    group_own = d.action.terrain_edit();
                }
                if let (Some(g), Some(own)) = (gone, group_own)
                    && g >= own
                {
                    continue;
                }
                Arc::make_mut(d).renumber_edits(to, gone);
            }
        }
    }

    /// Keeps `clip_limits` in sync across history entries when a clipped living body resprouts on
    /// the clock, so undo and redo restore the frozen pre-resprout clip scopes cleanly.
    pub(super) fn sync_clip_limits(&mut self, id: u32, limits: &[u32]) {
        fn update(action: &mut WorldAction, id: u32, limits: &[u32]) {
            match action {
                WorldAction::PlaceElement(pl) | WorldAction::RemoveElement(pl) => {
                    if pl.id == id && pl.clips.len() == limits.len() {
                        pl.clip_limits = limits.to_vec();
                    }
                }
                WorldAction::CutElement { original, lower, upper } => {
                    for pl in [original, lower, upper] {
                        if pl.id == id && pl.clips.len() == limits.len() {
                            pl.clip_limits = limits.to_vec();
                        }
                    }
                }
                WorldAction::Fell { before, after, .. } | WorldAction::Refit { before, after } => {
                    for pl in [before, after] {
                        if pl.id == id && pl.clips.len() == limits.len() {
                            pl.clip_limits = limits.to_vec();
                        }
                    }
                }
                WorldAction::Many(all) => {
                    for a in all {
                        update(a, id, limits);
                    }
                }
                _ => {}
            }
        }
        for d in &mut self.undo {
            if d.action.elements().contains(&id) {
                update(&mut Arc::make_mut(d).action, id, limits);
            }
        }
        for stack in self.redo.values_mut() {
            for d in stack {
                if d.action.elements().contains(&id) {
                    update(&mut Arc::make_mut(d).action, id, limits);
                }
            }
        }
    }

    /// Every change that names the element `id`, and what settled further after it, gone from what may
    /// be undone and redone: what the clock used up cannot be brought back in pieces.
    pub(super) fn forget(&mut self, id: u32) {
        fn drop_named(stack: &mut Vec<Arc<Done>>, id: u32, of_one: bool) {
            let named: Vec<bool> = stack.iter().map(|d| d.action.elements().contains(&id) || d.graph.elements().contains(&id)).collect();
            if !named.contains(&true) {
                return;
            }
            let mut out = named.clone();
            // An author's change and what continues it go together, whichever of them names it.
            for (i, d) in stack.iter().enumerate() {
                if d.continues
                    && let Some(j) = (0..i).rev().find(|&j| of_one || stack[j].author == d.author)
                {
                    out[i] |= out[j];
                }
            }
            for (i, d) in stack.iter().enumerate().rev() {
                if d.continues && out[i]
                    && let Some(j) = (0..i).rev().find(|&j| of_one || stack[j].author == d.author)
                {
                    out[j] = true;
                }
            }
            let mut keep = out.into_iter().map(|o| !o);
            stack.retain(|_| keep.next().unwrap_or(true));
        }
        drop_named(&mut self.undo, id, false);
        for stack in self.redo.values_mut() {
            drop_named(stack, id, true);
        }
        self.redo.retain(|_, s| !s.is_empty());
    }

    /// Whether `player` has anything to undo.
    pub fn can_undo(&self, player: &str) -> bool {
        self.last_by(player).is_some()
    }

    /// Whether `player` has anything to redo.
    pub fn can_redo(&self, player: &str) -> bool {
        self.redo.get(player).is_some_and(|r| !r.is_empty())
    }
}

/// The edit-log place `i` once the edit at `gone` is taken out: those after it one place down (a
/// place between edits, where an element begins to be carved, at `gone` stays).
pub fn without_edit(gone: usize) -> impl Fn(usize) -> usize {
    move |i| match i.cmp(&gone) {
        std::cmp::Ordering::Greater => i - 1,
        _ => i,
    }
}
