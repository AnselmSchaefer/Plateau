//! Durable element events and fixed-body switches. Keep one queue key per sleeping placement.
//! The queue is an index, rebuilt from the records on a cold open.
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use wasmtime::{bail, format_err};

use super::{Actor, Outcome, World};
use crate::Result;
use crate::compose::{ElementCatalog, PlacedElement};
use crate::edit::WorldSave;
use crate::wasm::life::{Event, Life, MOST_STATE, SwitchedLight};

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
}

impl WakeQueue {
    pub(super) fn remove(&mut self, id: u32) {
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub value: Life,
    pub generation: u64,
    pub sequence: Option<u64>,
    pub refusal: Option<Refusal>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    Failed,
    OverBudget,
}

impl Record {
    fn key(&self, id: u32) -> Option<Wake> {
        Some((self.value.wake_at?, id, self.sequence?))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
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
                || v.wake_at.is_some_and(|at| at <= v.last)
                || v.wake_at.is_some() != r.sequence.is_some()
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
            if el.definition.forms.is_empty() || !pl.clips.is_empty() || fragments.contains(&pl.id) {
                if lives.get(pl.id).is_some() {
                    bail!("unexpected life on #{}", pl.id);
                }
                continue;
            }
            let r = lives.get(pl.id).ok_or_else(|| format_err!("missing life on #{}", pl.id))?;
            if let Some(switch) = el.definition.switch {
                switch.check_balance(&r.value, r.refusal.is_some())?;
            } else if r.value.stock != 0 {
                bail!("unexpected balance on #{}", pl.id);
            }
            if el.definition.parameters(&pl.params)? != pl.params {
                bail!("invalid lifecycle inputs on #{}", pl.id);
            }
            el.validate_life(pl.seed, &pl.params, &r.value)?;
        }
        Ok(lives.clone())
    }

    fn stage(&self, value: Life, generation: u64, refusal: Option<Refusal>) -> Result<Record> {
        let sequence = value.wake_at.map(|_| self.next);
        if sequence == Some(u64::MAX) {
            bail!("wake sequence exhausted");
        }
        Ok(Record {
            value,
            generation,
            sequence,
            refusal,
        })
    }
}

impl World {
    /// An owner change moves the wake without resetting its deadline or sequence.
    pub(super) fn requeue(&mut self, id: u32) {
        self.wakes.remove(id);
        if let Some(key) = self.lives.get(id).and_then(|r| r.key(id)) {
            self.wakes.insert(key, self.graph.owner_of(id));
        }
    }

    pub(super) fn rebuild_wakes(&mut self) {
        self.wakes = WakeQueue::default();
        for (&id, record) in &self.lives.records {
            if let Some(key) = record.key(id) {
                self.wakes.insert(key, self.graph.owner_of(id));
            }
        }
    }

    pub fn life(&self, id: u32) -> Option<&Record> {
        self.lives.get(id)
    }

    pub(super) fn start_life(&mut self, pl: &mut PlacedElement) -> Result<Option<Record>> {
        let el = self.catalog.get_or_load(&pl.module)?;
        let Some(form) = el.definition.forms.first() else { return Ok(None) };
        if let Some(previous) = self.history.dormant.get(&pl.id) {
            pl.params = el.definition.parameters(&pl.params)?;
            el.validate_life(pl.seed, &pl.params, &previous.value)?;
            // The old queue entry was removed. Give its replacement a fresh
            // sequence, even if it is overdue by the time the object returns.
            let generation = previous.generation.checked_add(1).ok_or_else(|| format_err!("generation exhausted"))?;
            return self.lives.stage(previous.value.clone(), generation, previous.refusal).map(Some);
        }
        // A split cannot reproduce the parent's initial state on every fragment.
        if !pl.clips.is_empty() || !pl.local_edits.is_empty() {
            return Ok(None);
        }
        pl.params = el.definition.parameters(&pl.params)?;
        let stock = el.definition.switch.map_or(0, |_| SwitchedLight::CAPACITY);
        let value = el.initial(pl.seed, &pl.params, form.id, self.clock, stock)?;
        self.lives.stage(value, 1, None).map(Some)
    }

    fn switch(&self, id: u32) -> Option<SwitchedLight> {
        self.catalog.get(&self.find(id)?.module)?.definition.switch
    }

    /// Whether a press on this placement belongs to the lifecycle input phase.
    pub fn has_switch(&self, id: u32) -> bool {
        self.life(id).is_some() && self.switch(id).is_some()
    }

    pub(super) fn show_life(&mut self, id: u32) {
        let Some(record) = self.life(id) else { return };
        let Some(switch) = self.switch(id) else { return };
        // A failed callback cannot keep an unpaid light burning indefinitely.
        let light = switch.output(record.refusal.is_none() && record.value.form == switch.lit);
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

    fn transition(&self, id: u32, event: Event) -> Result<Record> {
        let old = self.life(id).ok_or_else(|| format_err!("missing life"))?;
        let pl = self.find(id).ok_or_else(|| format_err!("missing placement"))?;
        let el = self.catalog.get(&pl.module).ok_or_else(|| format_err!("missing definition"))?;
        let generation = old.generation.checked_add(1).ok_or_else(|| format_err!("generation exhausted"))?;
        let next = el.respond(pl.seed, &pl.params, &old.value, self.clock, event)?;
        self.lives.stage(next, generation, None)
    }

    /// The client identifies a switch. Use the actual instance in the world
    /// for reach and occlusion, never a position supplied with the press.
    pub(super) fn press_switch(&mut self, actor: &Actor<'_>, hit: (u32, u32)) -> Outcome {
        let (id, anchor) = hit;
        let Some(switch) = self.switch(id) else {
            return Outcome::Denied("no switch".into());
        };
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
        match self.transition(id, Event::Use(anchor as u16)) {
            Err(error) => Outcome::Denied(error.to_string()),
            Ok(record) => {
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

    pub(super) fn advance_lives(&mut self) {
        if !self.tick_open {
            self.begin_tick();
        }
        self.tick_open = false;
        // A successful press has already replaced or cancelled its old key.
        // Select only now, so a cancelled wake spends no slot in either budget.
        for (_, id, _) in self.wakes.due(self.clock) {
            let old = &self.lives.records[&id];
            let record = self.transition(id, Event::Wake).unwrap_or_else(|error| {
                tracing::warn!(id, tick = self.clock, %error, "wake refused");
                // One retry. Never change committed bytes, stock or last on failure.
                let mut value = old.value.clone();
                let exhausted = old.generation == u64::MAX || self.lives.next == u64::MAX;
                value.wake_at = if old.refusal.is_none() && !exhausted {
                    self.clock.checked_add(60)
                } else {
                    None
                };
                let refusal = if exhausted { Refusal::OverBudget } else { Refusal::Failed };
                self.lives
                    .stage(value, old.generation.saturating_add(1), Some(refusal))
                    .expect("retry has a sequence or is parked")
            });
            self.commit_life(id, record);
        }
    }
}
