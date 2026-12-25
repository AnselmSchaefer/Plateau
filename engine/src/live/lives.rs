//! Durable element events and fixed-body switches. Keep one queue key per sleeping placement.
//! The queue is an index, rebuilt from the records on a cold open.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wasmtime::{bail, format_err};

use super::{Actor, Invalidation, Outcome, World};
use super::births::Family;
use super::room::{OutOfRoom, Room};
use crate::{Region, Result};
use crate::compose::{Composed, ElementCatalog, Marked, PlacedElement};
use crate::edit::WorldSave;
use crate::wasm::life::{Event, Fact, Form, Life, MOST_STATE, PROBE_RADIUS, Response, Sensed, SwitchedLight};

/// A delayed wake keeps its original key, ahead of any newer work.
pub const WAKES_PER_TICK: usize = 16;
/// No single owner can take more than half the scheduled calls, even on failure.
/// Placements with no owner share a single allowance.
pub const WAKES_PER_OWNER: usize = WAKES_PER_TICK / 2;

type Wake = (u64, u32, u64);
type Owner = Option<Arc<str>>;

/// Derived from the durable records and the ownership graph. Only one head
/// per owner competes for the next tick, even with a large overdue backlog.
#[derive(Default)]
pub(super) struct WakeQueue {
    pending: BTreeMap<Owner, BTreeSet<Wake>>,
    heads: BTreeMap<Wake, Owner>,
    assigned: BTreeMap<u32, (Wake, Owner)>,
    /// Only clean, subscribed sites. A dirty site already has one queue
    /// entry and needs no more invalidations until that check runs.
    sites: BTreeMap<u32, [f32; 3]>,
    cells: BTreeSet<([i32; 3], u32)>,
}

impl WakeQueue {
    fn cell(at: [f32; 3]) -> [i32; 3] {
        at.map(|v| v.floor() as i32)
    }

    fn watch(&mut self, id: u32, at: [f32; 3]) {
        self.sites.insert(id, at);
        self.cells.insert((Self::cell(at), id));
    }

    fn touched(&self, (lo, hi): ([f32; 3], [f32; 3]), ids: &mut BTreeSet<u32>) {
        if (0..3).any(|i| lo[i] > hi[i]) {
            return;
        }
        // Range over occupied cells, even for an edit spanning kilometres.
        for &(_, id) in self.cells.range((Self::cell(lo), 0)..=(Self::cell(hi), u32::MAX)) {
            let p = self.sites[&id];
            if (0..3).all(|i| lo[i] <= p[i] && p[i] <= hi[i]) {
                ids.insert(id);
            }
        }
    }

    pub(super) fn remove(&mut self, id: u32) {
        if let Some(at) = self.sites.remove(&id) {
            self.cells.remove(&(Self::cell(at), id));
        }
        let Some((key, owner)) = self.assigned.remove(&id) else { return };
        let queue = self.pending.get_mut(&owner).expect("a queued wake has an owner bucket");
        queue.remove(&key);
        if self.heads.remove(&key).is_some() {
            if let Some(&next) = queue.first() {
                self.heads.insert(next, owner);
            } else {
                self.pending.remove(&owner);
            }
        }
    }

    fn insert(&mut self, key: Wake, owner: Option<&str>) {
        let owner = owner.map(Arc::from);
        let queue = self.pending.entry(owner.clone()).or_default();
        let old = queue.first().copied();
        queue.insert(key);
        if queue.first() == Some(&key) {
            if let Some(first) = old {
                self.heads.remove(&first);
            }
            self.heads.insert(key, owner.clone());
        }
        self.assigned.insert(key.1, (key, owner));
    }

    fn due(&self, clock: u64) -> Vec<Wake> {
        // Later owners cannot win a slot: each earlier head already qualifies.
        // Look at most WAKES_PER_TICK * WAKES_PER_OWNER keys, without polling
        // sleeping placements or walking past an entire throttled queue.
        let mut batch = Vec::new();
        for (&(tick, _, _), owner) in self.heads.iter().take(WAKES_PER_TICK) {
            if tick > clock {
                break;
            }
            batch.extend(self.pending[owner].iter().take(WAKES_PER_OWNER).copied().take_while(|key| key.0 <= clock));
        }
        batch.sort_unstable();
        batch.truncate(WAKES_PER_TICK);
        batch
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub value: Life,
    /// The tick its life began, by planting or placing. Its age is the clock less this.
    pub born: u64,
    /// The tick its current form began: a callback that keeps the form keeps this.
    pub since: u64,
    pub generation: u64,
    pub sequence: Option<u64>,
    pub refusal: Option<Refusal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub immersion: Option<Immersion>,
    /// A growing body's room, fixed at planting (`room`). Only a staged body has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub room: Option<Room>,
    /// The tick it was paused at (`Action::Pause`): nothing wakes it, and its time stands still,
    /// until it is let go on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<u64>,
    /// The family it is of (`births`): of what seeds, from the first of them on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<Family>,
    /// It has come to its end: nothing wakes it again.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<Ended>,
}

/// How a life ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ended {
    /// Spent, in the form its module ends in: it goes back into the ground with the clock's next toil.
    Withered,
    /// Burnt too far to live: its wood stands, and grows no more.
    Dead,
}

/// What a new record keeps of the life it continues: when that life and its form began, its room,
/// and whether it is paused.
#[derive(Clone, Copy)]
pub(super) struct Kept {
    pub(super) born: u64,
    pub(super) since: u64,
    pub(super) room: Option<Room>,
    pub(super) paused: Option<u64>,
    pub(super) family: Option<Family>,
}

/// Last delivered level and the first tick that needs a fresh comparison.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Immersion {
    pub wet: bool,
    pub check_at: Option<u64>,
}

/// Everything a wake or a press would commit, checked and not yet done.
struct Proposed {
    record: Record,
    growth: Option<super::growth::Growth>,
    births: Vec<crate::wasm::life::Birth>,
    /// It has come to the form its module ends in.
    withers: bool,
}

/// What a living element shows a player who reads it, as in a trial: its
/// committed facts and what a wake now would do. Reading commits nothing.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub stage: String,
    /// The tick its life began: its age is the clock less this.
    pub born: u64,
    /// The tick its stage began.
    pub since: u64,
    /// The tick of its last committed callback, which may have left its stage
    /// as it was: a dry acorn's wake updates it and stays an acorn.
    pub updated: u64,
    /// Its stage's probes as they read now, in order: whether each senses
    /// occupancy (or else water), and its value (`None`: unavailable).
    pub probes: Vec<(bool, Option<bool>)>,
    /// What its stage's other probes measure now (`weather`), in order.
    pub measures: Vec<(Fact, Option<f32>)>,
    pub next: Next,
    /// A wake now: the stage it would commit, or why it would be refused.
    /// `None` if it would not run at all: no water edge and no deadline.
    pub then: Option<std::result::Result<String, String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Wake(u64),
    Retry(u64),
    Stopped,
    /// Held as it is by its owner, or the land's, since this tick.
    Paused(u64),
    Watching,
    Asleep,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    Failed,
    OverBudget,
    /// A step would leave its room (`room::OutOfRoom`): parked at once, with no automatic retry.
    OutOfRoom,
}

impl Record {
    /// Move the last commit and deadline together so callbacks see only active time.
    pub(super) fn shift_deadlines(&mut self, by: u64) -> Result<()> {
        let shift = |tick: u64| tick.checked_add(by).ok_or_else(|| format_err!("clock exhausted"));
        self.value.wake_at = self.value.wake_at.map(shift).transpose()?;
        self.value.last = shift(self.value.last)?;
        Ok(())
    }

    pub(super) fn kept(&self) -> Kept {
        Kept { born: self.born, since: self.since, room: self.room, paused: self.paused, family: self.family }
    }

    fn key(&self, id: u32) -> Option<Wake> {
        if self.paused.is_some() || self.ended.is_some() {
            return None;
        }
        let check = self.immersion.and_then(|i| i.check_at);
        let due = self.value.wake_at.into_iter().chain(check).min()?;
        Some((due, id, self.sequence.unwrap_or(0)))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lives {
    pub(crate) next: u64,
    pub(crate) records: BTreeMap<u32, Record>,
}

impl Default for Lives {
    fn default() -> Self {
        Self {
            next: 1,
            records: BTreeMap::new(),
        }
    }
}

impl Lives {
    pub fn get(&self, id: u32) -> Option<&Record> {
        self.records.get(&id)
    }

    pub(crate) fn validate(&self, clock: u64, elements: &[PlacedElement], returned: &[(String, PlacedElement)]) -> Result<()> {
        // Leave headroom for timers expressed relative to this tick.
        if self.next == 0 || clock > i64::MAX as u64 {
            bail!("invalid lifecycle clock or sequence");
        }
        let ids: BTreeSet<_> = elements.iter().map(|pl| pl.id).collect();
        let away: BTreeSet<_> = returned.iter().map(|(_, pl)| pl.id).collect();
        let mut sequences = BTreeSet::new();
        for (&id, r) in &self.records {
            let v = &r.value;
            if id == 0
                || ids.contains(&id) == away.contains(&id)
                || r.generation == 0
                || v.form == 0
                || v.state.len() > MOST_STATE
                || v.last > clock
                || r.born > r.since
                || r.since > v.last
                || r.room.is_some_and(|room| !super::room::valid(&room))
                // Only an owner's Reactivate can queue a stopped body's next tick.
                // A busy queue can leave that tick overdue across a save.
                || (r.refusal == Some(Refusal::OutOfRoom)
                    && (r.room.is_none() || v.wake_at.is_some_and(|at| at > clock + 1 || r.generation < 3)))
                || v.wake_at.is_some_and(|at| at <= v.last)
                || v.wake_at.is_some() != r.sequence.is_some()
                || r.immersion.and_then(|i| i.check_at).is_some_and(|at| {
                    at == 0 || at > clock + 1 || r.refusal.is_some() || r.paused.is_some()
                })
                // Paused after whatever it did last.
                || r.paused.is_some_and(|at| at > clock || at < v.last)
                || r.family.is_some_and(|f| !f.check(id))
                || (r.ended.is_some() && v.wake_at.is_some())
            {
                bail!("invalid lifecycle record for #{id}");
            }
            if let Some(seq) = r.sequence
                && (seq == 0 || seq >= self.next || !sequences.insert(seq))
            {
                bail!("invalid wake sequence for #{id}");
            }
        }
        Ok(())
    }

    pub(super) fn check_save(save: &WorldSave, catalog: &mut ElementCatalog) -> Result<Self> {
        let lives = &save.lives;
        lives.validate(save.clock, &save.elements, &save.returned)?;
        let fragments: BTreeSet<_> = save
            .relations
            .iter()
            .filter(|r| r.kind == crate::graph::Kind::DerivedFrom)
            .filter_map(|r| r.from.clone().element())
            .collect();
        for pl in save.all_elements() {
            let el = catalog.get_or_load(&pl.module)?;
            if el.definition.forms.is_empty() {
                if lives.get(pl.id).is_some() {
                    bail!("unexpected life on #{}", pl.id);
                }
                continue;
            }
            let is_fragment = !pl.clips.is_empty() || fragments.contains(&pl.id);
            let Some(r) = lives.get(pl.id) else {
                if is_fragment {
                    continue;
                }
                bail!("missing life on #{}", pl.id);
            };
            let form = el.definition.form(r.value.form)?;
            if form.immersion != r.immersion.is_some() {
                bail!("invalid immersion subscription on #{}", pl.id);
            }
            if let Some(switch) = el.definition.switch {
                switch.check_balance(&r.value, r.refusal.is_some())?;
                if is_fragment && (r.value.form == switch.lit || form.use_item) {
                    let mut guest = el.compiled.instantiate_with(pl.seed, &pl.params)?;
                    super::partition::check_light_fragment(pl, &guest.scene()?, switch.light.id)?;
                }
            } else if r.value.stock > el.definition.seeding.map_or(0, |s| s.holds) {
                bail!("unexpected balance on #{}", pl.id);
            }
            if el.definition.seeding.is_some() != r.family.is_some() {
                bail!("invalid family on #{}", pl.id);
            }
            if el.definition.staged != r.room.is_some() {
                bail!("invalid growth room on #{}", pl.id);
            }
            if el.definition.parameters(&pl.params)? != pl.params {
                bail!("invalid lifecycle inputs on #{}", pl.id);
            }
            el.validate_life(pl.seed, &pl.params, &r.value)?;
        }
        Ok(lives.clone())
    }

    pub(super) fn stage(&self, value: Life, kept: Kept, generation: u64, refusal: Option<Refusal>, immersion: Option<Immersion>) -> Result<Record> {
        let sequence = value.wake_at.map(|_| self.next);
        if sequence == Some(u64::MAX) {
            bail!("wake sequence exhausted");
        }
        let Kept { born, since, room, paused, family } = kept;
        Ok(Record {
            value,
            born,
            since,
            generation,
            sequence,
            refusal,
            immersion,
            room,
            paused,
            family,
            ended: None,
        })
    }
}

impl World {
    /// An owner change moves the wake without resetting its deadline or sequence.
    pub(super) fn requeue(&mut self, id: u32) {
        self.wakes.remove(id);
        let Some(record) = self.lives.get(id) else { return };
        if let Some(key) = record.key(id) {
            self.wakes.insert(key, self.graph.owner_of(id));
        }
        if record.refusal.is_none() && record.paused.is_none() && record.immersion.is_some_and(|i| i.check_at.is_none())
            && let Some(pl) = self.find(id)
            && let Some(el) = self.catalog.get(&pl.module)
            && let Ok(form) = el.definition.form(record.value.form)
        {
            self.wakes.watch(id, pl.transform().local_to_world_point(form.probes[0].at));
        }
    }

    pub(super) fn rebuild_wakes(&mut self) {
        self.wakes = WakeQueue::default();
        for id in self.lives.records.keys().copied().collect::<Vec<_>>() {
            self.requeue(id);
        }
    }

    pub(super) fn check_immersion(&mut self, id: u32) {
        if !self.wakes.sites.contains_key(&id) {
            return;
        }
        let at = if self.tick_open { self.clock } else { self.clock + 1 };
        let record = self.lives.records.get_mut(&id).expect("indexed life");
        record.immersion.as_mut().expect("indexed subscription").check_at = Some(at);
        self.requeue(id);
        self.dirty = true;
    }

    pub(super) fn water_changed(&mut self, inv: &Invalidation) {
        if self.wakes.sites.is_empty() {
            return;
        }
        let mut ids = BTreeSet::new();
        match inv {
            Invalidation::All => ids.extend(self.wakes.sites.keys().copied()),
            Invalidation::Some { edits, bounds, water } => {
                for edit in edits {
                    self.wakes.touched(edit.influence_bounds(), &mut ids);
                }
                for &(tf, b) in bounds {
                    self.wakes.touched(tf.world_influence_bounds(b), &mut ids);
                }
                if let Some(b) = water {
                    self.wakes.touched(*b, &mut ids);
                }
            }
        }
        for id in ids {
            self.check_immersion(id);
        }
    }

    pub fn life(&self, id: u32) -> Option<&Record> {
        self.lives.get(id)
    }

    /// Whether the element `id` gives light now.
    pub fn is_lit(&self, id: u32) -> bool {
        self.scene.lights.iter().any(|(k, l)| k.0 == id && l.intensity > 0.0)
    }

    /// Of the elements `ids` that live and give light, those whose light goes out by itself within
    /// `seconds`, each with after how many. The clock runs on meanwhile, `actor` standing by: it is
    /// asked of a copy of a world.
    pub fn going_out(&mut self, actor: Actor<'_>, ids: &[u32], seconds: u32) -> Vec<(u32, u32)> {
        let mut lit: Vec<u32> = ids.iter().copied().filter(|&id| self.life(id).is_some() && self.is_lit(id)).collect();
        let mut out = Vec::new();
        for second in 1..=seconds {
            if lit.is_empty() {
                break;
            }
            for _ in 0..super::TICK_HZ as u32 / super::MOST_TICKS {
                self.apply(Actor { id: actor.id, body: &mut *actor.body }, super::Action::Advance { ticks: super::MOST_TICKS });
            }
            out.extend(lit.extract_if(.., |id| !self.is_lit(*id)).map(|id| (id, second)));
        }
        out
    }

    /// Read the element `id`'s life without waking it, its private state left
    /// to its module. The answer to a wake now is the scheduler's own check
    /// run on the world as it is, so it names the reason a step would wait.
    /// `solo` is the window's player as it stands now: the scheduler counts
    /// that body as an `Advance` does, even before it has joined, and so does
    /// the reading. The players are left as they were.
    pub fn reading(&mut self, id: u32, solo: Option<(&str, &crate::body::Body)>) -> Option<Reading> {
        // As `bring_in`: a body the world has moved since keeps where the world put it.
        let swapped = solo.filter(|(who, _)| !self.moved_bodies.contains(*who))
            .map(|(who, body)| (who, self.players.insert(who.to_owned(), body.clone())));
        let mut reading = self.read_life(id);
        // As `transition` asks after planning: whether carved riders still touch their supports.
        let due = |r: &Reading| match r.next {
            Next::Wake(at) | Next::Retry(at) => Some(at),
            Next::Stopped => Some(self.clock + 1),
            Next::Watching | Next::Asleep | Next::Paused(_) => None,
        };
        if let Some(r) = &mut reading
            && let Some(Ok(_)) = &r.then
            && let Some(Ok(Some(Proposed { growth: Some(growth), .. }))) = due(r).map(|at| self.propose(id, None, Some(at)))
            && let Err(e) = self.carved_members_rest(&growth)
        {
            r.then = Some(Err(format!("{e:#}")));
        }
        match swapped {
            Some((who, Some(kept))) => drop(self.players.insert(who.to_owned(), kept)),
            Some((who, None)) => drop(self.players.remove(who)),
            None => {}
        }
        reading
    }

    fn read_life(&self, id: u32) -> Option<Reading> {
        let record = self.life(id)?;
        let pl = self.find(id)?;
        let el = self.catalog.get(&pl.module)?;
        let form = el.definition.form(record.value.form).ok()?;
        let samples = self.observations(pl, form).unwrap_or_else(|_| vec![None; form.probes.len()]);
        let asked = || form.probes.iter().zip(&samples);
        let probes = asked().filter(|(p, _)| !p.fact.is_measured()).map(|(p, v)| (p.fact == Fact::Occupied, v.and_then(Sensed::yes))).collect();
        let measures: Vec<(Fact, Option<f32>)> = asked()
            .filter(|(p, _)| p.fact.is_measured())
            .map(|(p, v)| (p.fact, v.and_then(|v| if let Sensed::Much(x) = v { Some(x) } else { None })))
            .collect();
        let next = match (record.refusal, record.value.wake_at) {
            _ if record.paused.is_some() => Next::Paused(record.paused.unwrap_or_default()),
            _ if record.ended.is_some() => Next::Asleep,
            (Some(_), Some(t)) => Next::Retry(t),
            (Some(_), None) => Next::Stopped,
            (None, Some(t)) => Next::Wake(t),
            (None, None) if record.immersion.is_some() => Next::Watching,
            (None, None) => Next::Asleep,
        };
        // As the wake it waits for, or the one a retry would ask for, would find the world now.
        let due = match next {
            Next::Wake(at) | Next::Retry(at) => Some(at),
            Next::Stopped => Some(self.clock + 1),
            Next::Watching => None,
            Next::Asleep | Next::Paused(_) => return Some(Reading { stage: form.name.clone(), born: record.born, since: record.since, updated: record.value.last, probes, measures, next, then: None }),
        };
        let then = match self.propose(id, None, due) {
            Ok(None) => None,
            Ok(Some(Proposed { record: next, .. })) => Some(Ok(el.definition.form(next.value.form).map_or_else(|e| e.to_string(), |f| f.name.clone()))),
            Err(error) => Some(Err(format!("{error:#}"))),
        };
        Some(Reading { stage: form.name.clone(), born: record.born, since: record.since, updated: record.value.last, probes, measures, next, then })
    }

    /// Sample once in ID order, at the placement's scale and logical pose.
    /// The edited water field excludes the sensing element itself. An atlas
    /// with no wilderness normally extrapolates beyond its edge for rendering,
    /// but those points cannot supply an observation.
    pub(super) fn observations(&self, pl: &PlacedElement, form: &Form) -> Result<Vec<Option<Sensed>>> {
        if form.probes.is_empty() {
            return Ok(Vec::new());
        }
        let tf = pl.transform();
        let mut samples = vec![None; form.probes.len()];
        let mut points = Vec::with_capacity(form.probes.len());
        for probe in &form.probes {
            let offset = probe.at.map(|v| v * tf.scale);
            if crate::math::dot3(offset, offset) > PROBE_RADIUS * PROBE_RADIUS {
                bail!("probe {} exceeds world radius", probe.id);
            }
            let point = tf.local_to_world_point(probe.at);
            if !point.iter().all(|v| v.is_finite()) {
                bail!("invalid world probe position");
            }
            points.push(point);
        }
        let answers = self.field_at(pl.id, &points, pl.stamp_size)?;
        for (((sample, probe), p), a) in samples.iter_mut().zip(&form.probes).zip(points).zip(answers) {
            let Some(a) = a else { continue };
            *sample = Some(match probe.fact {
                Fact::Occupied => Sensed::Is((a.material.is_solid() && a.distance <= 0.0) || self.occupied(pl.id, p, p)),
                Fact::Wet => Sensed::Is(a.material == crate::Material::Water && a.distance < 0.0),
                fact => Sensed::Much(self.measured(pl, form, fact, p)?),
            });
        }
        Ok(samples)
    }

    /// The world's field at each of `points` without the element `id`, water in it, as one `size` tall
    /// sees it; none where there is no world.
    pub(super) fn field_at(&self, id: u32, points: &[[f32; 3]], size: f32) -> Result<Vec<Option<crate::Answer>>> {
        let mut out = vec![None; points.len()];
        let slots: Vec<usize> = (0..points.len())
            .filter(|&i| self.atlas.land().is_some() || self.region.region.tile_index_at(points[i][0].into(), points[i][2].into()).is_some())
            .collect();
        if slots.is_empty() {
            return Ok(out);
        }
        let asked: Vec<[f32; 3]> = slots.iter().map(|&i| points[i]).collect();
        let atlas = self.atlas.for_probes(&self.region.region, &asked)?;
        let mut field = Composed::new(atlas, self.composed());
        let mut marked = Marked { skip: &[id], water: true, who: Vec::new() };
        let mut answers = Vec::new();
        field.sample_marked(&asked, size.clamp(crate::SMALLEST, crate::LARGEST), &mut answers, &mut marked)?;
        for (slot, a) in slots.into_iter().zip(answers) {
            out[slot] = Some(a).filter(|a| a.distance.is_finite() && a.water.is_finite());
        }
        Ok(out)
    }

    /// A newly subscribed site starts at its actual level. Reuse the
    /// callback's sample when its new form watches the same point.
    pub(super) fn baseline(&self, pl: &PlacedElement, form: &Form, samples: &[Option<Sensed>], next: &Form) -> Result<Option<Immersion>> {
        if !next.immersion {
            return Ok(None);
        }
        let wet = if form.immersion && form.probes[0].at == next.probes[0].at {
            samples[0]
        } else {
            self.observations(pl, next)?[0]
        };
        Ok(Some(Immersion { wet: wet.and_then(Sensed::yes).ok_or_else(|| format_err!("immersion probe unavailable"))?, check_at: None }))
    }

    pub(super) fn start_life(&mut self, pl: &mut PlacedElement) -> Result<Option<Record>> {
        let el = self.catalog.get_or_load(&pl.module)?;
        let Some(form) = el.definition.forms.first() else { return Ok(None) };
        if let Some(previous) = self.history.dormant.get(&pl.id) {
            pl.params = el.definition.parameters(&pl.params)?;
            // Redo of the original planting restores the dormant body, too.
            if el.definition.staged {
                pl.params[0] = el.definition.revision(previous.value.form)? as f32;
            }
            el.validate_life(pl.seed, &pl.params, &previous.value)?;
            // The old queue entry was removed. Give its replacement a fresh
            // sequence, even if it is overdue by the time the object returns.
            let generation = previous.generation.checked_add(1).ok_or_else(|| format_err!("generation exhausted"))?;
            let mut site = previous.immersion;
            if let Some(i) = &mut site && previous.refusal.is_none() && previous.paused.is_none() {
                // The field may have changed while this object was gone.
                i.check_at = Some(self.clock + 1);
            }
            return self.lives.stage(previous.value.clone(), previous.kept(), generation, previous.refusal, site).map(Some);
        }
        // A split cannot reproduce the parent's initial state on every fragment.
        if !pl.clips.is_empty() || !pl.local_edits.is_empty() {
            return Ok(None);
        }
        pl.params = el.definition.parameters(&pl.params)?;
        let form = if el.definition.staged { &el.definition.forms[pl.params[0] as usize] } else { form };
        {
            let stock = el.definition.switch.map_or(0, |_| SwitchedLight::CAPACITY);
            self.new_life(pl, &el, form.id, stock).map(Some)
        }
    }

    /// A life for `pl` that begins now, in the form `form` of `el` its params are for.
    /// It begins with `stock`: a light's charge, or what a seed was given.
    pub(super) fn new_life(&self, pl: &PlacedElement, el: &crate::compose::CompiledElement, form: u16, stock: u64) -> Result<Record> {
        let form = el.definition.form(form)?;
        let samples = self.observations(pl, form)?;
        let value = el.initial(pl.seed, &pl.params, form.id, self.clock, stock, &samples)?;
        let site = self.baseline(pl, form, &samples, el.definition.form(value.form)?)?;
        // A body that grows is planted with its room, and must fit it as planted.
        let room = match el.definition.mature {
            Some(mature) => {
                let room = super::room::planted(pl, mature, self.rules.growth_room);
                let body = el.proposed_body(pl.seed, &pl.params, &value)?;
                let reach = super::room::reach(pl, &body.scene).ok_or_else(|| format_err!("a growing body needs a shape"))?;
                super::room::fits(&el.name, &super::room::Bounds::of(pl.transform(), mature, room, self.rules.growth_room), &reach)?;
                Some(room)
            }
            None => None,
        };
        let family = el.definition.seeding.map(|s| Family::begun_by(pl, s));
        let kept = Kept { born: value.last, since: value.last, room, paused: None, family };
        self.lives.stage(value, kept, 1, None, site)
    }

    fn switch(&self, id: u32) -> Option<SwitchedLight> {
        self.catalog.get(&self.find(id)?.module)?.definition.switch
    }

    /// Whether a press on this placement belongs to the lifecycle input phase.
    pub fn has_switch(&self, id: u32) -> bool {
        let Some(record) = self.life(id) else { return false };
        let Some(pl) = self.find(id) else { return false };
        let Some(el) = self.catalog.get(&pl.module) else { return false };
        el.definition.switch.is_some()
            && el.definition.form(record.value.form).is_ok_and(|f| f.use_item)
    }

    pub(super) fn show_life(&mut self, id: u32) {
        let Some(record) = self.life(id) else { return };
        let Some(switch) = self.switch(id) else { return };
        // A failed callback cannot keep an unpaid light burning indefinitely, nor can a pause.
        let light = switch.output(record.refusal.is_none() && record.paused.is_none() && record.value.form == switch.lit);
        self.runtime.set_life_light(id, light, &mut self.scene);
    }

    pub(super) fn commit_life(&mut self, id: u32, record: Record) {
        if record.sequence.is_some() {
            self.lives.next += 1;
        }
        self.lives.records.insert(id, record);
        self.requeue(id);
        self.show_life(id);
        self.dirty = true;
    }

    /// Queue the owner's request without running a guest on the input path.
    /// Keep the refusal until a successful commit. A light stays suppressed
    /// and another failure parks immediately, without a new automatic retry.
    pub(super) fn reactivate(&mut self, actor: &Actor<'_>, id: u32, generation: u64) -> Outcome {
        let Some(old) = self.life(id).filter(|_| self.find(id).is_some()) else {
            return Outcome::Denied(format!("no live element #{id} here"));
        };
        if self.owner_of(id) != Some(actor.id) {
            return Outcome::Denied("only the owner can retry a failed wake".into());
        }
        if old.generation != generation {
            return Outcome::Denied("the element has changed since that request".into());
        }
        if old.paused.is_some() {
            return Outcome::Denied(format!("{} is paused: let it go on first", self.element_name(id)));
        }
        if old.ended.is_some() {
            return Outcome::Denied(format!("{} lives no longer", self.element_name(id)));
        }
        if let Some(at) = old.value.wake_at {
            return Outcome::Denied(format!("a wake is already scheduled for tick {at}"));
        }
        match old.refusal {
            None => return Outcome::Denied("the element is asleep with no failed wake".into()),
            Some(Refusal::OverBudget) => return Outcome::Denied("wake counters exhausted".into()),
            // Its room is as it was: a retry asks the same checks again.
            Some(Refusal::Failed | Refusal::OutOfRoom) => {}
        }
        // Leave a generation for the result of the attempt as well.
        if generation >= u64::MAX - 1 {
            return Outcome::Denied("generation exhausted".into());
        }
        let Some(at) = self.clock.checked_add(1) else {
            return Outcome::Denied("clock exhausted".into());
        };
        let mut value = old.value.clone();
        value.wake_at = Some(at);
        let record = match self.lives.stage(value, old.kept(), generation + 1, old.refusal, old.immersion) {
            Ok(record) => record,
            Err(error) => return Outcome::Denied(error.to_string()),
        };
        self.commit_life(id, record);
        Outcome::Done(self.summary(format!("{} queued for retry at tick {at}", self.element_name(id))))
    }

    /// `Action::Pause`: the living element `id` held as it is, or let go on. Nothing wakes it while it
    /// is held and its time stands still, so it goes on with as long to its next step as it had left,
    /// through the same checks as ever. It is its owner's to ask, or an owner's of the land it stands
    /// on. What anyone may do to it (climb, cut, take it away) is not changed.
    /// With `family`, all of its family that the actor may ask it of.
    pub(super) fn pause(&mut self, actor: &Actor<'_>, id: u32, paused: bool, family: bool) -> Outcome {
        let kin = match self.life(id).and_then(|r| r.family).filter(|_| family) {
            Some(f) => self.family_of(f.first),
            None => return self.pause_one(actor, id, paused),
        };
        let mut done = 0;
        let mut why = Outcome::Unchanged(format!("the family of {} is so already", self.element_name(id)));
        for id in kin {
            match self.pause_one(actor, id, paused) {
                Outcome::Done(_) => done += 1,
                refused @ Outcome::Denied(_) => why = refused,
                Outcome::Unchanged(_) => {}
            }
        }
        if done == 0 {
            return why;
        }
        let name = self.element_name(id);
        Outcome::Done(self.summary(if paused { format!("{done} of the family of {name} are paused") } else { format!("{done} of the family of {name} go on") }))
    }

    fn pause_one(&mut self, actor: &Actor<'_>, id: u32, paused: bool) -> Outcome {
        let Some((old, pl)) = self.life(id).cloned().zip(self.find(id)) else {
            return Outcome::Denied(format!("nothing living is #{id} here: there is nothing to pause"));
        };
        let (name, at) = (self.element_name(id), pl.pos);
        let owner = self.owner_of(id);
        if owner != Some(actor.id) && self.landlord_at(actor.id, "", at).is_none() && (owner.is_some() || self.shared()) {
            let whose = owner.map_or_else(|| format!("{name} is no one's"), |o| format!("{name} is {o}'s"));
            return Outcome::Denied(format!("{whose}: its owner may pause it, or whoever owns the land it stands on"));
        }
        if old.paused.is_some() == paused {
            return Outcome::Unchanged(format!("{name} is {} already", if paused { "paused" } else { "going on" }));
        }
        let mut record = old;
        match record.paused.take() {
            None => {
                record.paused = Some(self.clock);
                // What it would have been told of is read again when it goes on.
                record.immersion = record.immersion.map(|i| Immersion { check_at: None, ..i });
            }
            Some(since) => {
                if let Err(why) = record.shift_deadlines(self.clock - since) {
                    return Outcome::Denied(why.to_string());
                }
                if record.refusal.is_none() {
                    record.immersion = record.immersion.map(|i| Immersion { check_at: Some(self.clock + 1), ..i });
                }
            }
        }
        self.lives.records.insert(id, record);
        self.requeue(id);
        self.show_life(id);
        self.dirty = true;
        Outcome::Done(self.summary(if paused { format!("{name} is paused: it stays as it is until it is let go on") } else { format!("{name} goes on") }))
    }

    /// A scheduled slot compares the latest level before delivering a
    /// deadline. An edge replaces the old wake in the same commit. A check
    /// that finds no edge and no deadline runs no lifecycle guest.
    fn transition(&mut self, id: u32, pressed: Option<u16>) -> Result<Option<Record>> {
        let Some(Proposed { mut record, growth, births, withers }) = self.propose(id, pressed, None)? else { return Ok(None) };
        if let Some(growth) = growth {
            self.carved_members_rest(&growth)?;
            self.commit_growth(growth);
        }
        let seeding = self.find(id).and_then(|pl| self.catalog.get(&pl.module)).and_then(|el| el.definition.seeding);
        if let Some(seeding) = seeding
            && !births.is_empty()
        {
            // The parent's own record first: the children are counted with it, and take their wakes'
            // sequences after its own.
            self.commit_life(id, record.clone());
            let (_, back) = self.bear(id, seeding, &births);
            record.value.stock = (record.value.stock + back).min(seeding.holds);
            record.sequence = record.value.wake_at.map(|_| self.lives.next);
        }
        if withers {
            // What it was stays its form until it is gone.
            let was = self.life(id).expect("a life that answered").value.form;
            record.value.form = was;
            (record.value.wake_at, record.sequence, record.ended) = (None, None, Some(Ended::Withered));
            record.value.state.clone_from(&self.life(id).expect("a life that answered").value.state);
        }
        Ok(Some(record))
    }

    /// `id`'s life ended: nothing wakes it again.
    pub(super) fn end_life(&mut self, id: u32, how: Ended) {
        if let Some(r) = self.lives.records.get_mut(&id) {
            r.ended = Some(how);
            r.value.wake_at = None;
            r.sequence = None;
            r.immersion = r.immersion.map(|i| Immersion { check_at: None, ..i });
            self.requeue(id);
            self.dirty = true;
        }
    }

    /// Everything `transition` would commit, changing nothing. `due`: as the
    /// wake due at that tick would find the world as it is now.
    fn propose(&self, id: u32, pressed: Option<u16>, due: Option<u64>) -> Result<Option<Proposed>> {
        let mut old = self.life(id).ok_or_else(|| format_err!("missing life"))?.clone();
        let tick = due.map_or(self.clock, |at| at.max(self.clock));
        if due.is_some() {
            old.value.wake_at = Some(tick);
        }
        let pl = self.find(id).ok_or_else(|| format_err!("missing placement"))?;
        let el = self.catalog.get(&pl.module).ok_or_else(|| format_err!("missing definition"))?;
        let form = el.definition.form(old.value.form)?;
        if self.things.get(&id).is_some_and(|t| t.burning) {
            bail!("it is burning");
        }
        let seeding = el.definition.seeding;
        if let Some(s) = seeding {
            old.value.stock = self.earned(pl, s, old.value.stock, old.value.last, tick)?;
        }
        let samples = self.observations(pl, form)?;
        let event = if let Some(anchor) = pressed {
            Event::Use(anchor)
        } else if let Some(site) = old.immersion {
            let wet = samples[0].and_then(Sensed::yes).ok_or_else(|| format_err!("immersion probe unavailable"))?;
            if wet != site.wet {
                Event::Immersion(wet)
            } else if old.value.wake_at.is_some_and(|at| at <= tick) {
                Event::Wake
            } else {
                return Ok(None);
            }
        } else {
            Event::Wake
        };
        let generation = old.generation.checked_add(1).ok_or_else(|| format_err!("generation exhausted"))?;
        let Response { life: next, births } = el.respond(pl.seed, &pl.params, &old.value, tick, event, &samples)?;
        let withers = seeding.is_some_and(|s| s.ends == Some(next.form));
        let after = el.definition.form(next.form)?;
        let site = if pressed.is_some() && old.refusal.is_none() && form.immersion && after.immersion && form.probes[0].at == after.probes[0].at {
            // A press on a subscribed switch does not consume its pending edge.
            old.immersion
        } else {
            self.baseline(pl, form, &samples, after)?
        };
        // A wake that keeps its form keeps when that form began.
        let since = if next.form == old.value.form { old.since } else { next.last };
        let record = self.lives.stage(next, Kept { since, ..old.kept() }, generation, None, site)?;
        // Last fallible operation. The immutable inputs, queue slot and state have
        // all passed validation before replacing the one affected layer.
        let growth = match el.definition.staged && record.value.form != old.value.form && !withers {
            true => Some(self.plan_growth(id, &record.value)?),
            false => None,
        };
        Ok(Some(Proposed { record, growth, births, withers }))
    }

    /// The client identifies a switch. Use the actual instance in the world
    /// for reach and occlusion, never a position supplied with the press.
    pub(super) fn press_switch(&mut self, actor: &Actor<'_>, hit: (u32, u32)) -> Outcome {
        let (id, anchor) = hit;
        let Some(switch) = self.switch(id) else {
            return Outcome::Denied("no switch".into());
        };
        if self.life(id).is_some_and(|r| r.paused.is_some()) {
            return Outcome::Denied(format!("{} is paused", self.element_name(id)));
        }
        let Some(instance) = self.scene.dynamic.get(&hit).filter(|i| i.visible && anchor == switch.light.id) else {
            return Outcome::Denied("aim at the switch".into());
        };
        let eye = actor.body.eye();
        let delta = [0, 1, 2].map(|a| (instance.world_lo[a] + instance.world_hi[a]) * 0.5 - eye[a] as f32);
        let distance = crate::math::dot3(delta, delta).sqrt();
        if !(distance > 0.0 && distance <= actor.body.reach_distance()) {
            return Outcome::Denied("switch out of reach".into());
        }
        let dir = delta.map(|v| v / distance);
        if !matches!(crate::body::look(&mut self.combined(), eye, dir, actor.body.size, distance), Ok(None)) {
            return Outcome::Denied("switch obstructed".into());
        }
        match self.transition(id, Some(anchor as u16)) {
            Err(error) => Outcome::Denied(error.to_string()),
            Ok(None) => unreachable!("a press always calls the guest"),
            Ok(Some(record)) => {
                let on = record.value.form == switch.lit;
                let stock = record.value.stock;
                self.commit_life(id, record);
                let state = if on { "on" } else { "off" };
                Outcome::Done(self.summary(format!("{} {state}, {stock} mJ left", self.element_name(id))))
            }
        }
    }

    pub(super) fn begin_tick(&mut self) {
        self.tick_open = true;
        self.clock = self.clock.saturating_add(1);
        if !self.lives.records.is_empty() {
            self.dirty = true;
        }
    }

    pub(super) fn advance_lives(&mut self, solo: Option<&Actor<'_>>) {
        if !self.tick_open {
            self.begin_tick();
        }
        self.tick_open = false;
        self.births_this_tick = 0;
        // A successful press has already replaced or cancelled its old key.
        // Select only now, so a cancelled wake spends no slot in either budget.
        let mut batch = self.wakes.due(self.clock);
        if batch.is_empty() {
            return;
        }
        // On a cold solo open the window may be walking before its first
        // logged world action. Include that body for this batch only, also
        // on replay, without manufacturing a persistent Join.
        let visiting = solo.filter(|actor| !self.players.contains_key(actor.id));
        if let Some(actor) = visiting {
            self.players.insert(actor.id.to_owned(), actor.body.clone());
        }
        // Select by age first to prevent starvation. Within the admitted
        // batch check changed sites before ordinary timers, in queue order.
        batch.sort_by_key(|&(_, id, _)| self.lives.records[&id].immersion.and_then(|i| i.check_at).is_none());
        for (_, id, _) in batch {
            let record = match self.transition(id, None) {
                Ok(Some(record)) => record,
                Ok(None) => {
                    let record = self.lives.records.get_mut(&id).expect("queued life");
                    record.immersion.as_mut().expect("checked site").check_at = None;
                    self.requeue(id);
                    continue;
                }
                Err(error) => {
                    tracing::warn!(id, tick = self.clock, %error, "wake refused");
                    // One retry. Preserve the last delivered level, bytes,
                    // stock and commit tick. Resample on the retry. A step
                    // out of its room parks at once: no retry would fit it.
                    let out_of_room = error.downcast_ref::<OutOfRoom>().map(|e| e.0.clone());
                    let old = &self.lives.records[&id];
                    let mut value = old.value.clone();
                    let exhausted = old.generation == u64::MAX || self.lives.next == u64::MAX;
                    value.wake_at = if old.refusal.is_none() && !exhausted && out_of_room.is_none() {
                        self.clock.checked_add(60)
                    } else {
                        None
                    };
                    let refusal = match (exhausted, &out_of_room) {
                        (true, _) => Refusal::OverBudget,
                        (false, Some(_)) => Refusal::OutOfRoom,
                        (false, None) => Refusal::Failed,
                    };
                    let site = old.immersion.map(|i| Immersion { check_at: None, ..i });
                    let record = self.lives
                        .stage(value, old.kept(), old.generation.saturating_add(1), Some(refusal), site)
                        .expect("retry has a sequence or is parked");
                    if let Some(why) = out_of_room
                        && let Some(owner) = self.owner_of(id)
                    {
                        self.changes.told.push(super::Told {
                            player: owner.to_owned(),
                            owner: id,
                            impulse: [0.0; 3],
                            said: Some(format!("{why} It has stopped growing.")),
                        });
                    }
                    record
                }
            };
            if record.refusal == Some(Refusal::Failed) && record.sequence.is_none()
                && let Some(owner) = self.owner_of(id)
            {
                self.changes.told.push(super::Told {
                    player: owner.to_owned(),
                    owner: id,
                    impulse: [0.0; 3],
                    said: Some(format!("{} stopped after a failed wake. Aim at it and press 0 to retry.", self.element_name(id))),
                });
            }
            self.commit_life(id, record);
        }
        if let Some(actor) = visiting {
            self.players.remove(actor.id);
        }
    }
}
