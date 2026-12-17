//! Durable, state-only element events. Keep one queue key per sleeping placement.
//! The queue is an index, rebuilt from the records on a cold open.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use wasmtime::{bail, format_err};

use super::World;
use crate::Result;
use crate::compose::{ElementCatalog, PlacedElement};
use crate::edit::WorldSave;
use crate::wasm::life::{Event, Life, MOST_STATE};

/// A delayed wake keeps its original key, ahead of any newer work.
pub const WAKES_PER_TICK: usize = 16;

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
    fn key(&self, id: u32) -> Option<(u64, u32, u64)> {
        Some((self.value.wake_at?, id, self.sequence?))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lives {
    pub(crate) next: u64,
    pub(crate) records: BTreeMap<u32, Record>,
    due: BTreeSet<(u64, u32, u64)>,
}

impl Default for Lives {
    fn default() -> Self {
        Self {
            next: 1,
            records: BTreeMap::new(),
            due: BTreeSet::new(),
        }
    }
}

impl Lives {
    pub fn get(&self, id: u32) -> Option<&Record> {
        self.records.get(&id)
    }

    pub(crate) fn restore(&mut self, clock: u64, elements: &[PlacedElement], returned: &[(String, PlacedElement)]) -> Result<()> {
        // Leave headroom for timers expressed relative to this tick.
        if self.next == 0 || clock > i64::MAX as u64 {
            bail!("invalid lifecycle clock or sequence");
        }
        let ids: BTreeSet<_> = elements.iter().map(|pl| pl.id).collect();
        let away: BTreeSet<_> = returned.iter().map(|(_, pl)| pl.id).collect();
        let mut sequences = BTreeSet::new();
        self.due.clear();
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
            if let Some(key) = r.key(id) {
                if key.2 == 0 || key.2 >= self.next || !sequences.insert(key.2) {
                    bail!("invalid wake sequence for #{id}");
                }
                if ids.contains(&id) {
                    self.due.insert(key);
                }
            }
        }
        Ok(())
    }

    pub(super) fn check_save(save: &WorldSave, catalog: &mut ElementCatalog) -> Result<Self> {
        let mut lives = save.lives.clone();
        lives.restore(save.clock, &save.elements, &save.returned)?;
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
            if r.value.stock != 0 || el.definition.parameters(&pl.params)? != pl.params || el.definition.forms.iter().any(|f| f.use_item) {
                bail!("invalid lifecycle inputs on #{}", pl.id);
            }
            el.validate_life(pl.seed, &pl.params, &r.value)?;
        }
        Ok(lives)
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

    pub(super) fn remove(&mut self, id: u32) -> Option<Record> {
        let record = self.records.remove(&id)?;
        if let Some(key) = record.key(id) {
            self.due.remove(&key);
        }
        Some(record)
    }

    pub(super) fn commit(&mut self, id: u32, record: Record) {
        self.remove(id);
        if let Some(key) = record.key(id) {
            self.due.insert(key);
            self.next += 1;
        }
        self.records.insert(id, record);
    }
}

impl World {
    pub fn life(&self, id: u32) -> Option<&Record> {
        self.lives.get(id)
    }

    pub(super) fn start_life(&mut self, pl: &mut PlacedElement) -> Result<Option<Record>> {
        let el = self.catalog.get_or_load(&pl.module)?;
        let Some(form) = el.definition.forms.first() else { return Ok(None) };
        if el.definition.forms.iter().any(|f| f.use_item) {
            bail!("use-item needs a checked anchor before placement");
        }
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
        let value = el.initial(pl.seed, &pl.params, form.id, self.clock, 0)?;
        self.lives.stage(value, 1, None).map(Some)
    }

    pub(super) fn advance_lives(&mut self) {
        self.clock = self.clock.saturating_add(1);
        if !self.lives.records.is_empty() {
            self.dirty = true;
        }
        for _ in 0..WAKES_PER_TICK {
            let Some(&(due, id, _)) = self.lives.due.first() else { break };
            if due > self.clock {
                break;
            }
            let old = &self.lives.records[&id];
            let stage = || -> Result<Record> {
                let pl = self.find(id).ok_or_else(|| format_err!("missing placement"))?;
                let el = self.catalog.get(&pl.module).ok_or_else(|| format_err!("missing definition"))?;
                let generation = old.generation.checked_add(1).ok_or_else(|| format_err!("generation exhausted"))?;
                let next = el.respond(pl.seed, &pl.params, &old.value, self.clock, Event::Wake)?;
                self.lives.stage(next, generation, None)
            };
            let record = stage().unwrap_or_else(|error| {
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
            self.lives.commit(id, record);
        }
    }
}
