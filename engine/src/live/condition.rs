//! What the world keeps of a placed thing besides its shape and its life (ISLAND_PLAN.md, I5): how
//! worn its parts are, when its edges make the next stroke, what its engine still holds and how far
//! its mill has cut. By the ids its module gives them, so another version of it goes on from there.
//! It goes where the thing goes, and is saved with it, a line for each that has any.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use wasmtime::bail;

use super::World;
use crate::Result;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    /// How much each part has done (`Wear::id`), in ticks of work in what is as soft as earth.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub worn: BTreeMap<u16, u32>,
    /// The tick its next stroke may be made at.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ready: u64,
    /// What its engine holds (joules), once that is not what it starts with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fuel: Option<u64>,
    /// The cut its mill is making.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut: Option<Cutting>,
    /// What its mill has made dust of, in milligrams.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub dust: u64,
}

/// A cut being made: through which element, how much work it takes and has had (joules).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cutting {
    pub of: u32,
    pub needs: u64,
    pub done: u64,
}

fn is_zero(v: &u64) -> bool {
    *v == 0
}

/// The condition of everything that has any, by its element's id.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Conditions(BTreeMap<u32, Condition>);

/// Work done with a part or taken back: the element, the part's id, and how many ticks.
pub type Worn = (u32, u16, i64);

impl Conditions {
    /// The most bytes a line of a save may have for one.
    const LONGEST: usize = 1024;

    pub fn get(&self, id: u32) -> Option<&Condition> {
        self.0.get(&id)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.0.keys().copied()
    }

    pub(super) fn set(&mut self, id: u32, c: Condition) {
        if c == Condition::default() {
            self.0.remove(&id);
        } else {
            self.0.insert(id, c);
        }
    }

    pub(super) fn take(&mut self, id: u32) -> Option<Condition> {
        self.0.remove(&id)
    }

    pub(super) fn change(&mut self, id: u32, by: impl FnOnce(&mut Condition)) {
        let mut c = self.0.remove(&id).unwrap_or_default();
        by(&mut c);
        self.set(id, c);
    }

    pub(crate) fn write(&self, text: &mut String) {
        for (id, c) in &self.0 {
            text.push_str(&format!("condition {id} {}\n", serde_json::to_string(c).expect("a finite condition")));
        }
    }

    pub(crate) fn read(&mut self, rest: &str) -> Result<()> {
        let Some((id, json)) = rest.split_once(' ').filter(|(_, json)| json.len() <= Self::LONGEST) else { bail!("bad condition") };
        let c: Condition = serde_json::from_str(json)?;
        if c.worn.contains_key(&0) || c.worn.len() > crate::Gear::MOST_WEARS || self.0.insert(id.parse()?, c).is_some() {
            bail!("bad condition of element {id}");
        }
        Ok(())
    }

    /// Checked on opening a save: each of something that is there.
    pub(crate) fn check(&self, is: impl Fn(u32) -> bool) -> Result<()> {
        match self.ids().find(|&id| !is(id)) {
            Some(id) => bail!("the condition of element {id}, which is not there"),
            None => Ok(()),
        }
    }
}

impl World {
    pub fn condition(&self, id: u32) -> Option<&Condition> {
        self.conditions.get(id)
    }

    /// How worn the part `wear` of the element `id` is, and how much it lasts in all, in ticks of work.
    pub fn worn(&self, id: u32, wear: u16) -> Option<(u32, u32)> {
        let gear = self.runtime.gear_of(id)?;
        let part = gear.wear(wear)?;
        // What it is of is what the hardest of its edges is of, or as its author says.
        let of = gear.edges.iter().filter(|e| e.wears == wear).map(|e| crate::Gear::lasts(part, e.of)).min();
        let lasts = of.unwrap_or(part.lasts);
        Some((self.conditions.get(id).and_then(|c| c.worn.get(&wear)).copied().unwrap_or(0).min(lasts), lasts))
    }

    /// `ticks` of work done with the part `wear` of the element `id` (or taken back), undone with
    /// what did it.
    pub(super) fn wear(&mut self, id: u32, wear: u16, ticks: i64) {
        if ticks == 0 {
            return;
        }
        self.wear_by((id, wear, ticks));
        self.wear_journal.push((id, wear, ticks));
    }

    /// `wear`, not written down for undo: undo and redo themselves.
    pub(super) fn wear_by(&mut self, (id, wear, ticks): Worn) {
        // Taken away since, it is as worn when it comes back.
        let of = if self.find(id).is_some() { &mut self.conditions } else { &mut self.history.gone_conditions };
        of.change(id, |c| {
            let now = i64::from(c.worn.get(&wear).copied().unwrap_or(0)) + ticks;
            match u32::try_from(now.max(0)).unwrap_or(u32::MAX) {
                0 => drop(c.worn.remove(&wear)),
                now => drop(c.worn.insert(wear, now)),
            }
        });
        self.dirty = true;
    }
}
