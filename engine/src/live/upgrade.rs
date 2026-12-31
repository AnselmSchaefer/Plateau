//! Upgrading one thing (ISLAND_PLAN.md, I4): a placement, or the character a player is, given
//! another version of its module by its owner, and nothing else in the world changed.
//!
//! **Worked out first, changing nothing** (`World::try_upgrade`): the version it is and the one it
//! would be, by their bytes; what stays, what it is given and what it would lose. What cannot be
//! carried over refuses the upgrade, so nothing is lost without being asked for.
//!
//! **What it is made of decides.** A version with the same solids keeps everything made of the old
//! ones: carving, cuts, ties, what rests on it. A version of another shape is let in only where
//! nothing was made of the old one, as if taken away and placed again under the same id.
//!
//! **A life is carried by its form's id**, its state read by the new version, its stock and its
//! room never more than they were. A thing without a life that is given one begins it now, in the
//! first form that has its solids: nothing sprouts by being upgraded, it grows from then on.
//!
//! **What is in its owner's hand is upgraded there** (I5): the same hand keeps the same grip, or it
//! is refused. A part is as worn as it was, by its id: on the new version, or on the piece it comes
//! with that has that part now.
//!
//! Undo puts the earlier version back where the thing is by then, not as it was: the clock may have
//! moved it or grown it since. Redo works the upgrade out again.
use std::sync::Arc;

use super::action::{Actor, Outcome, Refused};
use super::lives::{Immersion, Kept, Record};
use super::moves::InTheWay;
use super::{Footing, Invalidation, LayerChange, World, WorldAction};
use crate::{Region, Scene};
use crate::body::Body;
use crate::compose::{CompiledElement, PlacedElement};
use crate::cut::{check_carry_with_strength, clip_scene_scoped};
use crate::graph::{Kind, Node};
use crate::math::{Exact, dot3};
use crate::rules::Action as Rule;

/// How far (metres in its own frame, or the parts of a turn) a solid may be from where its module
/// put it and still be in its place.
const IN_PLACE: f32 = 1e-3;
/// A body of parts slower than this is at rest (m/s, rad/s).
const AT_REST: f32 = 0.05;

/// What an upgrade would do, worked out and not done.
#[derive(Clone, Debug, PartialEq)]
pub struct Upgrade {
    /// The names of the version it is and of the one it would be.
    pub names: (String, String),
    /// The SHA-256 of the bytes of each: what `Action::Upgrade` is asked with.
    pub from: String,
    pub to: String,
    /// What the new version would be given.
    pub params: Vec<f32>,
    /// Whether its solids are the same, so what was made of them stays.
    pub same_shape: bool,
    /// What its owner should know, a line each.
    pub notes: Vec<String>,
}

/// A checked upgrade of a placement, ready to be made.
struct Planned {
    before: PlacedElement,
    after: PlacedElement,
    life: Option<Record>,
    /// How worn each part is that was: which, and what share of what it lasts.
    worn: Vec<(u16, u32, u32)>,
    says: Upgrade,
}

impl World {
    /// What `Action::Upgrade` would do for `actor`, changing nothing, or why it would be refused.
    /// `id`: a placement of theirs, or `None` for the character they are.
    pub fn try_upgrade(&mut self, actor: &Actor<'_>, id: Option<u32>, module: &str, params: &[f32]) -> Result<Upgrade, String> {
        match id {
            Some(id) => self.plan_upgrade(actor.id, actor.body.size, id, module, params).map(|p| p.says),
            None => self.plan_character(actor, module, params).map(|(_, _, says)| says),
        }
    }

    pub(super) fn upgrade(&mut self, actor: &mut Actor<'_>, id: Option<u32>, module: &str, from: &str, to: &str, params: &[f32]) -> Outcome {
        let checked = |says: &Upgrade| {
            if says.from != from {
                return Err(format!("{} has been changed since: look at it again", says.names.0));
            }
            if says.to != to {
                return Err(format!("{module} is not the version that was shown"));
            }
            Ok(())
        };
        let said = |says: &Upgrade| {
            let what = if says.from == says.to { format!("{} set up again", says.names.1) } else { format!("{} upgraded to {}", says.names.0, says.names.1) };
            if says.notes.is_empty() { what } else { format!("{what}: {}", says.notes.join("; ")) }
        };
        match id {
            Some(id) => {
                let plan = match self.plan_upgrade(actor.id, actor.body.size, id, module, params).and_then(|p| checked(&p.says).map(|()| p)) {
                    Ok(plan) => plan,
                    Err(why) => return Outcome::Denied(why),
                };
                let was = self.life(id).cloned();
                if let Some((has, _)) = self.fuel(id) {
                    self.conditions.change(id, |c| c.fuel = Some(has));
                }
                if let Err(why) = self.change_version(plan.after.clone(), plan.life, plan.says.same_shape) {
                    return Outcome::Denied(why);
                }
                let held = self.held_by(actor.id).filter(|h| h.has(id));
                self.history.push(WorldAction::Upgrade {
                    before: Box::new(plan.before),
                    after: Box::new(plan.after),
                    from: plan.says.from.clone(),
                    to: plan.says.to.clone(),
                    life: was.map(Box::new),
                });
                let made = match self.fill(id) {
                    Ok(made) => made,
                    Err(why) => return Outcome::Denied(why),
                };
                self.carry_wear(id, &made, &plan.worn);
                if let Some(held) = held {
                    self.hold_along(actor.id, &made);
                    if let Err(why) = self.still_held(actor, &held) {
                        return Outcome::Denied(why);
                    }
                    // Only carried until now, it is taken by the grip it has now.
                    self.hold_anew(actor.id, actor.body.size);
                }
                let mut summary = self.summary(said(&plan.says));
                summary.added = made;
                Outcome::Done(summary)
            }
            None => match self.plan_character(actor, module, params).and_then(|(c, way, says)| checked(&says).map(|()| (c, way, says))) {
                Ok((character, way, says)) => {
                    let from = actor.body.feet;
                    self.take_on(actor, character, way, from);
                    Outcome::Done(self.summary(said(&says)))
                }
                Err(why) => Outcome::Denied(why),
            },
        }
    }

    fn plan_upgrade(&mut self, who: &str, size: f32, id: u32, module: &str, given: &[f32]) -> Result<Planned, String> {
        let before = self.find(id).cloned().ok_or_else(|| format!("no element #{id} here"))?;
        let name = self.element_name(id);
        if self.owner_of(id) != Some(who) {
            return Err(format!("only its owner can upgrade {name}"));
        }
        let held = self.held_by(who).filter(|h| h.has(id));
        if let Some(why) = self.in_use(id, who).filter(|_| held.is_none()).or_else(|| self.seat_in_use(id)) {
            return Err(why);
        }
        if self.piloting.values().any(|&b| b == id) {
            return Err(format!("you are paddling {name}: let go of the helm first"));
        }
        self.check_rule(who, &Rule::PlaceElement { at: before.pos, player_size: size }).map_err(|d| d.reason)?;
        if let Some(why) = self.common_crossing(id) {
            return Err(why);
        }
        let old = self.catalog.get_or_load(&before.module).map_err(|e| format!("{e:#}"))?;
        let new = self.catalog.get_or_load(module).map_err(|e| format!("the new version could not be loaded: {e:#}"))?;
        if old.is_sdf() || new.is_sdf() {
            return Err("a landform is part of the land: it is not upgraded, but sculpted or placed again".into());
        }
        if let Some(d) = new.kinds.iter().find(|d| self.graph.declaration(Kind::Declared(d.name)).is_some_and(|had| had != *d)) {
            return Err(format!("the new version means something else by `{}` than this world does", d.name));
        }
        self.at_rest(id, &name)?;

        let mut notes = Vec::new();
        let mut after = before.clone();
        after.module = module.to_string();
        after.params = carried_params(&old, &new, &before.params, given, &mut notes)?;
        let record = self.life(id).cloned();
        let shape = raw_scene(&old, &before)?;
        let living = !new.definition.forms.is_empty();
        let life = match (&record, living) {
            (Some(r), true) => {
                self.keep_form(&mut after, &new, r)?;
                Some(self.carry_life(&after, &new, r, r.room, &mut notes)?)
            }
            (Some(r), false) => {
                if r.value.stock > 0 || !r.bears.is_empty() {
                    let unit = if old.definition.switch.is_some() { " mJ" } else { "" };
                    return Err(format!("{name} still holds {}{unit}, which the new version has no place for", r.value.stock));
                }
                notes.push("it lives no longer: it stays as it is".into());
                None
            }
            (None, true) => {
                if !before.clips.is_empty() || self.graph.parent_of(id).is_some() || !old.definition.forms.is_empty() {
                    return Err(format!("{name} is a piece cut from something: only a whole thing can be given a life"));
                }
                if new.definition.switch.is_some() && before.is_promoted() {
                    return Err(format!("{name} has been carved: its switch may be gone"));
                }
                Some(self.first_life(&mut after, &new, &shape)?)
            }
            (None, false) => None,
        };
        let next = raw_scene(&new, &after)?;
        let same_shape = same_solids(&shape, &next);
        if same_shape {
            // Scoped cuts are counted by instance: those they reach must be the same ones still.
            let reached = before.clip_limits.iter().copied().max().unwrap_or(0) as usize;
            if reached > 0 && !(shape.instances.len() >= reached && same_first(&shape, &next, reached)) {
                return Err(format!("{name} has been cut, and the new version is put together otherwise"));
            }
            if !before.local_edits.is_empty() || !before.part_edits.is_empty() || !before.clips.is_empty() || before.is_promoted() {
                notes.push("what was carved and cut of it stays".into());
            }
        } else {
            self.may_reshape(who, &name, &before, &after, held.is_some())?;
            notes.push(if held.is_some() { "it is another shape" } else { "it is another shape, set where it stood" }.into());
        }
        self.ties_kept(id, &name, &old, &new, &after, life.as_ref())?;
        let worn = self.gear_kept(who, &name, &before, &after, &new, &mut notes)?;
        if let Some(life) = &life {
            let form = new.definition.form(life.value.form).map_err(|e| format!("{e:#}"))?;
            if let Some(switch) = new.definition.switch
                && (life.value.form == switch.lit || form.use_item)
                && (!after.clips.is_empty() || self.graph.parent_of(id).is_some())
            {
                super::partition::check_light_fragment(&after, &next, switch.light.id).map_err(|e| format!("{e:#}"))?;
            }
            notes.push(match &record {
                Some(_) => format!("it stays {}", form.name),
                None => format!("it begins as {}", form.name),
            });
            if new.definition.staged {
                let body = clip_scene_scoped(&next, &after.clips, &after.clip_limits);
                let room = life.room.ok_or("a growing body has no room")?;
                let reach = super::room::reach(&after, &body).ok_or("a growing body needs a shape")?;
                let mature = new.definition.mature.ok_or("a growing body has no size")?;
                super::room::fits(&new.name, &super::room::Bounds::of(after.transform(), mature, room, self.rules.growth_room), &reach).map_err(|e| e.0)?;
                if same_shape && self.footing(id) != Some(Footing::Rooted) {
                    notes.push("it is not rooted here: it will not grow".into());
                } else if before.locked {
                    notes.push("it is locked: it will not grow until it is let be".into());
                }
            }
        }
        if old.sha256 == new.sha256 && after.params == before.params {
            return Err(format!("{name} is that version already"));
        }
        let says = Upgrade {
            names: (name, new.name.clone()),
            from: old.sha256.clone(),
            to: new.sha256.clone(),
            params: after.params.clone(),
            same_shape,
            notes,
        };
        Ok(Planned { before, after, life, worn, says })
    }

    /// Whether what `before` is worked with stays so as `after`: its pieces in their sockets, itself
    /// in its host's, the grip it is held by, what it has to burn, and the parts that are worn. How
    /// worn each is.
    fn gear_kept(&mut self, who: &str, name: &str, before: &PlacedElement, after: &PlacedElement, new: &CompiledElement, notes: &mut Vec<String>) -> Result<Vec<(u16, u32, u32)>, String> {
        let id = before.id;
        let words = |e: wasmtime::Error| format!("{e:#}");
        let gear = new.gear(after.seed, &after.params).map_err(words)?;
        for (socket, piece) in self.pieces_of(id) {
            let had = self.runtime.gear_of(id).and_then(|g| g.socket(socket)).cloned();
            let what = self.element_name(piece);
            let same = had.zip(gear.socket(socket)).is_some_and(|(a, b)| (a.at, a.along, a.front) == (b.at, b.along, b.front));
            let fits = same && self.find(piece).is_some_and(|pl| {
                self.runtime.gear_of(piece).is_some_and(|g| g.plugs.iter().any(|p| gear.socket(socket).is_some_and(|s| super::fitted::suits(s, after.scale, p, pl.scale).is_ok())))
            });
            if !fits {
                return Err(format!("{what} is fitted to {name}, and the new version has no such place for it: take it off first"));
            }
        }
        if let Some((host, socket)) = self.fitted_in(id) {
            let scale = self.find(host).map_or(1.0, |pl| pl.scale);
            let was: Vec<_> = self.runtime.gear_of(id).map(|g| g.plugs.clone()).unwrap_or_default();
            let fits = self.runtime.gear_of(host).and_then(|g| g.socket(socket)).is_some_and(|s| {
                gear.plugs.iter().any(|p| super::fitted::suits(s, scale, p, after.scale).is_ok() && was.iter().any(|w| (w.at, w.along, w.front) == (p.at, p.along, p.front)))
            });
            if !fits {
                return Err(format!("{name} is fitted to {}, and the new version does not go there: take it off first", self.element_name(host)));
            }
        }
        if let Some(held) = self.held_by(who).filter(|h| h.id == id)
            && let Some(hold) = held.hold
        {
            let hand = self.hands_of(who, self.players.get(who).map_or(crate::math::PERSON_HEIGHT, |b| b.size)).into_iter().find(|h| h.id == hold.hand);
            let had = self.runtime.gear_of(id).and_then(|g| g.grip(hold.grip)).map_or_else(String::new, |g| g.name.clone());
            match gear.grip(hold.grip) {
                None => return Err(format!("you hold {name} by its {had}, and the new version has no such grip: put it down first")),
                Some(g) if hand.is_none_or(|h| g.thick * after.scale > h.opening) => return Err(format!("your hand would not close about the new version's {}: put it down first", g.name)),
                Some(_) => notes.push("it stays in your hand".into()),
            }
        }
        // What its engine still holds is neither lost nor made more.
        let kept = self.fuel(id).map(|(has, _)| has);
        if let Some(has) = kept.filter(|&has| has > gear.engine.map_or(0, |e| u64::from(e.holds) * 1000)) {
            return Err(format!("{name} holds {:.1} MJ to burn, and the new version does not hold as much", has as f64 / 1e6));
        }
        // A worn part is worn still, on it or on the piece it comes with that has it now.
        let mut has: Vec<u16> = gear.wears.iter().map(|w| w.id).collect();
        for x in gear.sockets.iter().filter_map(|s| s.filled) {
            let mut params = after.params.clone();
            match params.first_mut() {
                Some(first) => *first = x,
                None => params.push(x),
            }
            has.extend(new.gear(after.seed, &params).map_err(words)?.wears.iter().map(|w| w.id));
        }
        let mut worn = Vec::new();
        let used: Vec<u16> = self.condition(id).map(|c| c.worn.keys().copied().collect()).unwrap_or_default();
        for w in used {
            let Some((done, lasts)) = self.worn(id, w).filter(|(done, _)| *done > 0) else { continue };
            if !has.contains(&w) {
                let part = self.runtime.gear_of(id).and_then(|g| g.wear(w)).map_or_else(|| "part".into(), |w| w.name.clone());
                return Err(format!("the {part} of {name} is worn, and the new version has no such part: it would be as new"));
            }
            worn.push((w, done, lasts));
        }
        if !worn.is_empty() {
            notes.push("it is as worn as it was".into());
        }
        Ok(worn)
    }

    /// What was worn of the element `id`, on it or on the one of its new pieces `made` that has that
    /// part now: of what it lasts now, the share that was gone is gone, and no less.
    fn carry_wear(&mut self, id: u32, made: &[u32], worn: &[(u16, u32, u32)]) {
        for &(w, done, lasts) in worn {
            let now = i64::from(self.conditions.get(id).and_then(|c| c.worn.get(&w)).copied().unwrap_or(0));
            let Some((to, of)) = std::iter::once(&id).chain(made).find_map(|&e| self.worn(e, w).map(|(_, of)| (e, of))) else { continue };
            let gone = (u64::from(done) * u64::from(of)).div_ceil(u64::from(lasts.max(1))) as i64;
            if to == id {
                self.wear(id, w, gone - now);
            } else {
                self.wear(id, w, -now);
                self.wear(to, w, gone);
            }
        }
    }

    /// Whether `actor` still holds what they held (`was`), as heavy as it is now, and as they did.
    fn still_held(&mut self, actor: &Actor<'_>, was: &super::Held) -> Result<(), String> {
        let name = self.element_name(was.id);
        let phys = self.carry_physics(was.id).ok_or_else(|| format!("{name} has no weight to carry"))?;
        let strength = self.characters.get(actor.id).map_or_else(|| crate::cut::max_carry_mass_kg(actor.body.size), |c| c.spec.capabilities.strength);
        if !check_carry_with_strength(&phys, false, actor.body.size, strength, self.carried_pack_kg(actor.id)).is_allowed() {
            return Err(format!("the new version is too heavy for you: put {name} down first"));
        }
        let hands = self.hands_of(actor.id, actor.body.size);
        if was.hold.is_some_and(|h| !self.keeps_hold(h, &hands, was.id)) {
            return Err(format!("the new version is too heavy for that hand: put {name} down first"));
        }
        Ok(())
    }

    /// Refuses a thing moving, or with a solid out of its place (a door standing open): made again,
    /// it would be back in its place without having gone there.
    fn at_rest(&self, id: u32, name: &str) -> Result<(), String> {
        let busy = self.vehicles.get(&id).is_some_and(|v| dot3(v.v, v.v) > AT_REST * AT_REST || dot3(v.w, v.w) > AT_REST * AT_REST);
        let away = self.runtime.local_scene_of(id).is_some_and(|scene| {
            scene.instances.iter().filter(|i| i.solid && i.id > 0).any(|i| {
                self.unsolid.contains_key(&(id, i.id))
                    || self.scene.dynamic.get(&(id, i.id)).is_some_and(|l| {
                        let is = l.local;
                        (0..3).any(|a| (is.pos[a] - i.pos[a]).abs() > IN_PLACE || (is.scale[a] - i.scale[a]).abs() > IN_PLACE)
                            || (0..4).map(|a| is.rot[a] * i.rot[a]).sum::<f32>().abs() < 1.0 - IN_PLACE
                    })
            })
        });
        if busy || away {
            return Err(format!("{name} is moving, or a part of it is out of its place: let it come to rest first"));
        }
        Ok(())
    }

    /// `pl`, of the version `el`, in the form its life `r` is in.
    fn keep_form(&self, pl: &mut PlacedElement, el: &CompiledElement, r: &Record) -> Result<(), String> {
        let form = r.value.form;
        el.definition.form(form).map_err(|_| {
            let now = self.find(pl.id).and_then(|p| self.catalog.get(&p.module)).and_then(|c| c.definition.form(form).ok()).map_or_else(|| form.to_string(), |f| f.name.clone());
            format!("it is {now} now, a form the other version does not have")
        })?;
        if el.definition.staged {
            pl.params[0] = el.definition.revision(form).map_err(|e| format!("{e:#}"))? as f32;
        }
        Ok(())
    }

    /// The life `r` as the version `el` goes on with it: its form, state, stock and birth kept, its
    /// room (`room`, or a new one for what did not grow before) never more than it was.
    fn carry_life(&self, pl: &PlacedElement, el: &CompiledElement, r: &Record, room: Option<super::room::Room>, notes: &mut Vec<String>) -> Result<Record, String> {
        let words = |e: wasmtime::Error| format!("{e:#}");
        let form = el.definition.form(r.value.form).map_err(words)?;
        let mut value = r.value.clone();
        // What waits to be brought up is not: it is asked for again, by the version it is then.
        value.stock += r.bears.iter().map(|b| b.stock + 1).sum::<u64>();
        el.validate_life(pl.seed, &pl.params, &value).map_err(|e| format!("the other version cannot read its state: {e:#}"))?;
        if el.definition.switch.is_none() && value.stock > u64::from(el.definition.stocked) {
            return Err(format!("it still holds {}, and the other version has room for {}", value.stock, el.definition.stocked));
        }
        let room = match el.definition.mature {
            None => None,
            Some(mature) => {
                let asks = super::room::planted(pl, mature, self.rules.growth_room);
                Some(match room {
                    None => asks,
                    Some([lo, hi]) => {
                        if (0..3).any(|a| asks[0][a] < lo[a] || asks[1][a] > hi[a]) {
                            notes.push("it asks for more room than it was planted with: it keeps the room it has".into());
                        }
                        [[0, 1, 2].map(|a| lo[a].most(asks[0][a])), [0, 1, 2].map(|a| hi[a].least(asks[1][a]))]
                    }
                })
            }
        };
        // Stopped for want of room, it has none to want once nothing grows.
        let refusal = r.refusal.filter(|&why| why != super::lives::Refusal::OutOfRoom || room.is_some());
        let samples = self.observations(pl, form).map_err(words)?;
        let immersion = self.baseline(pl, form, &samples, form).map_err(words)?.map(|now| {
            // The same point watched: an edge not told yet is told by the next tick.
            let old = self.find(pl.id).and_then(|p| self.catalog.get(&p.module)).and_then(|c| c.definition.form(r.value.form).ok());
            match (r.immersion, old) {
                (Some(was), Some(f)) if f.immersion && f.probes[0].at == form.probes[0].at => Immersion { wet: was.wet, check_at: (refusal.is_none() && r.paused.is_none()).then_some(self.clock + 1) },
                _ => now,
            }
        });
        // Asleep where the other version has more to do: it wakes as a thing begun in this form.
        if value.wake_at.is_none() && immersion.is_none() && refusal.is_none() && el.definition.switch.is_none()
            && let Ok(start) = el.initial(pl.seed, &pl.params, form.id, self.clock, value.stock, &samples)
            && start.form == value.form
            && let Some(at) = start.wake_at
        {
            // Paused, as long after it is let go on.
            value.wake_at = Some(r.paused.map_or(at, |since| since + (at - self.clock)));
        }
        if let Some(switch) = el.definition.switch {
            switch.check_balance(&value, refusal.is_some()).map_err(words)?;
        }
        let generation = r.generation.checked_add(1).ok_or("generation exhausted")?;
        self.lives.stage(value, Kept { room, ..r.kept() }, generation, refusal, immersion).map_err(words)
    }

    /// The first life of `pl`, until now without one: in the first form of `el` that has the solids
    /// `shape` and can be begun, or, if none has them, the form its params ask for.
    fn first_life(&mut self, pl: &mut PlacedElement, el: &CompiledElement, shape: &Scene) -> Result<Record, String> {
        let words = |e: wasmtime::Error| format!("{e:#}");
        if !el.definition.staged {
            return self.new_life(pl, el, el.definition.forms[0].id, None).map_err(words);
        }
        let asked = pl.params[0];
        let mut why = None;
        for (i, form) in el.definition.forms.iter().enumerate() {
            pl.params[0] = i as f32;
            if !raw_scene(el, pl).is_ok_and(|s| same_solids(shape, &s)) {
                continue;
            }
            match self.new_life(pl, el, form.id, None) {
                Ok(record) => return Ok(record),
                Err(e) => why = why.or(Some(words(e))),
            }
        }
        if let Some(why) = why {
            return Err(why);
        }
        pl.params[0] = asked;
        self.new_life(pl, el, el.definition.forms[asked as usize].id, None).map_err(words)
    }

    /// Why `before` may not become the other shape `after`, if it may not: something was made of
    /// what it is now, or the new shape may not stand there.
    fn may_reshape(&mut self, who: &str, name: &str, before: &PlacedElement, after: &PlacedElement, held: bool) -> Result<(), String> {
        let id = before.id;
        if before.is_promoted() || !before.clips.is_empty() || !before.local_edits.is_empty() || !before.part_edits.is_empty() || self.graph.parent_of(id).is_some() {
            return Err(format!("{name} has been carved or cut, and the new version is another shape: what was made of it would be lost"));
        }
        self.nothing_joined(id, name)?;
        // In the hand it stands in no one's way: it is asked where it is set down.
        if held {
            return Ok(());
        }
        if let Some(why) = self.drop_refused(who, after, after.pos).or_else(|| self.staked_off_at(who, after)) {
            return Err(why);
        }
        self.clear_of_players(before, after, Some(who))
    }

    /// A shape change can include a fall. Check the replacement at its recorded pose
    /// before undo moves any part of the group. Undo also checks the actual pose and
    /// form, since a living body may have changed on the clock.
    pub(super) fn upgrade_undo_blocked(&mut self, action: &WorldAction, caller: &str) -> Option<String> {
        match action {
            WorldAction::Upgrade { before, after, .. } => self.clear_of_players(after, before, Some(caller)).err(),
            WorldAction::Many(actions) => actions.iter().find_map(|a| self.upgrade_undo_blocked(a, caller)),
            _ => None,
        }
    }

    /// Check the space newly occupied by a replacement, in either direction.
    fn clear_of_players(&mut self, before: &PlacedElement, after: &PlacedElement, who: Option<&str>) -> Result<(), String> {
        let was = self.catalog.mesh_sdf_of(before).map_err(|e| format!("{e:#}"))?;
        let Some(sdf) = self.catalog.mesh_sdf_of(after).map_err(|e| format!("{e:#}"))? else { return Ok(()) };
        let tf = after.transform();
        for (player, body) in &self.players {
            let (balls, r) = InTheWay::of(body.feet, body.size).balls();
            let within = |solid: &crate::MeshSdf, p: [f32; 3]| solid.sample(tf.world_to_local_point(p), r / tf.scale).map_or(r, |a| a.distance * tf.scale);
            if balls.iter().any(|&p| {
                let d = within(&sdf, p);
                d < 0.9 * r && was.as_ref().is_none_or(|w| within(w, p) > d + 1e-4)
            }) {
                let whose = if Some(player.as_str()) == who { "you stand".into() } else { format!("{player} stands") };
                return Err(format!("{whose} where the new shape would be"));
            }
        }
        Ok(())
    }

    /// Refuses where anything rests on the element `id`, is tied to it, or it is fixed to anything:
    /// what another shape would leave in the air, or pull on.
    fn nothing_joined(&self, id: u32, name: &str) -> Result<(), String> {
        let me = Node::Element(id);
        let Some(r) = self.graph.touching(&me).into_iter().find(|r| match r.kind {
            Kind::OwnedBy | Kind::DerivedFrom | Kind::Uprooted | Kind::CarvedInto => false,
            Kind::RestsOn => r.to == me,
            // A piece stays in its socket, or the upgrade is refused (`gear_kept`).
            kind if kind == super::fitted::fitted() => false,
            _ => true,
        }) else {
            return Ok(());
        };
        let other = if r.from == me { &r.to } else { &r.from };
        let what = match other {
            Node::Element(o) => self.element_name(*o),
            other => other.to_string(),
        };
        Err(match r.kind {
            Kind::RestsOn => format!("{what} rests on {name}, and the shape would change under it: take it off first"),
            Kind::Fills | Kind::AttachedTo => format!("{name} is fixed to {what}, and the shape would change: take it away and place the new one there"),
            _ => format!("{name} is tied to {what} ({}), and the shape would change: end that first", r.kind.name()),
        })
    }

    /// Refuses where a tie of the element `id` would mean nothing to the new version: a kind it no
    /// longer declares, or an anchor something is mounted at that is gone or elsewhere.
    fn ties_kept(&self, id: u32, name: &str, old: &CompiledElement, new: &CompiledElement, after: &PlacedElement, life: Option<&Record>) -> Result<(), String> {
        let me = Node::Element(id);
        let mut anchors = None;
        for tie in self.graph.declared_of(&me) {
            let Some(d) = self.graph.declaration(tie.kind).filter(|_| tie.kind != super::fitted::fitted()) else { continue };
            if tie.from == me && old.kinds.contains(d) && !new.kinds.contains(d) {
                return Err(format!("the new version knows no `{}`: end that tie of {name} first", d.name));
            }
            if tie.to != me || !d.mounts_at_anchor() || !old.definition.staged {
                continue;
            }
            let (was, now) = match &anchors {
                Some(known) => known,
                None => {
                    let was = self.body_anchors(id).map_err(|e| format!("{e:#}"))?;
                    let now = match life {
                        Some(r) if new.definition.staged => {
                            let body = new.standalone_body(after.seed, &after.params, &r.value).map_err(|e| format!("{e:#}"))?;
                            super::growth::world_anchors(after, &body.scene, body.anchors, &body.ends).map_err(|e| format!("{e:#}"))?
                        }
                        _ => Default::default(),
                    };
                    anchors.insert((was, now))
                }
            };
            let key = tie.data.declared().values().first().map_or(0, |&v| v as u16);
            if was.contains_key(&key) && was.get(&key) != now.get(&key) {
                return Err(format!("something is mounted on {name} at a point the new version has not there: take it off first"));
            }
        }
        Ok(())
    }

    /// Puts `after` (the same thing, of another version) in place of what it is, with the life
    /// `life`: all of it, or nothing and why.
    fn change_version(&mut self, after: PlacedElement, life: Option<Record>, same_shape: bool) -> Result<(), String> {
        let id = after.id;
        let at = self.index_of(id).ok_or_else(|| format!("no element #{id} here"))?;
        let cur = self.placed[at].clone();
        let old = self.sdf_bounds_of(&cur).map(|b| (cur.transform(), b));
        let was = self.lives.records.remove(&id);
        self.wakes.remove(id);
        self.runtime.remove(id, &mut self.scene);
        self.changes.layers.push(LayerChange::Despawn { owner: id });
        self.placed.remove(at);
        if let Err(e) = self.spawn_layer_for(after.clone()) {
            // What it was, was here a moment ago: it is loaded, and spawned as it did then.
            let _ = self.spawn_layer_for(cur);
            if let Some(record) = was {
                self.lives.records.insert(id, record);
                self.requeue(id);
                self.show_life(id);
            }
            return Err(format!("the new version could not be put there: {e:#}"));
        }
        // What the old version's scripts moved was at rest, and is the new one's to move.
        self.objects.retain(|&(owner, _), _| owner != id);
        self.unsolid.retain(|&(owner, _), _| owner != id);
        if let Some(record) = life {
            self.commit_life(id, record);
        }
        let new = self.sdf_bounds_of(&after).map(|b| (after.transform(), b));
        self.dirty = true;
        self.commit(Invalidation::Some { edits: Vec::new(), bounds: old.into_iter().chain(new).collect(), water: None });
        if self.is_held(id) {
            self.lift_out(id);
            return Ok(());
        }
        if !same_shape {
            let _ = self.settle_buoyancy_for(id, 0.0);
            self.settle_relations(id);
            self.pending.unsteady.insert(id);
            self.shaken(id);
        }
        // At rest, a body of parts stays where it is until its new parts say otherwise.
        self.forget_vehicle(id);
        if same_shape {
            self.wake(id);
        } else {
            self.settle_vehicle(id);
        }
        Ok(())
    }

    /// Undoes an upgrade: the version `before` was, put back where the thing now is and as it has
    /// been carved, with its life as it has gone on if that version can go on with it, else as it
    /// was (`was`).
    pub(super) fn undo_upgrade(&mut self, before: &PlacedElement, from: &str, was: Option<&Record>, body: &mut Body) -> Result<String, Refused> {
        let keep = |why: String| Refused::Unchanged(format!("cannot undo the upgrade: {why}"));
        let id = before.id;
        let cur = self.find(id).cloned().ok_or_else(|| Refused::Unchanged("nothing to undo".into()))?;
        let el = self.version(&before.module, from).map_err(keep)?;
        let mut back = cur.clone();
        back.module.clone_from(&before.module);
        back.params.clone_from(&before.params);
        let life = match was {
            None => None,
            Some(was) => {
                let gone_on = self.life(id).cloned().ok_or_else(|| "it has no life to go on with".to_string());
                let gone_on = gone_on.and_then(|now| {
                    let mut pl = back.clone();
                    self.keep_form(&mut pl, &el, &now)?;
                    Ok((self.carry_life(&pl, &el, &now, was.room, &mut Vec::new())?, pl))
                });
                Some(match gone_on {
                    Ok((record, pl)) => {
                        back = pl;
                        record
                    }
                    // Never what it held, which may have been spent since.
                    Err(why) if was.value.stock > 0 => return Err(keep(why)),
                    Err(_) => {
                        let generation = self.life(id).map_or(was.generation, |r| r.generation).checked_add(1).ok_or_else(|| keep("generation exhausted".into()))?;
                        self.lives.stage(was.value.clone(), was.kept(), generation, was.refusal, was.immersion).map(|r| Record { bears: was.bears.clone(), ..r }).map_err(|e| keep(format!("{e:#}")))?
                    }
                })
            }
        };
        let now = self.catalog.get_or_load(&cur.module).map_err(|e| keep(format!("{e:#}")))?;
        let same_shape = same_solids(&raw_scene(&now, &cur).map_err(keep)?, &raw_scene(&el, &back).map_err(keep)?);
        if !same_shape {
            self.nothing_joined(id, &now.name).map_err(keep)?;
            self.clear_of_players(&cur, &back, None).map_err(keep)?;
        }
        let lift = (back.scale * 3.0) as f64 + body.size as f64;
        self.change_version(back, life, same_shape).map_err(keep)?;
        if !same_shape {
            let _ = body.surface_from_solid(&mut self.combined(), lift);
        }
        Ok(format!("undo upgrade ({} again)", el.name))
    }

    /// Redoes an upgrade to `after`, of the bytes `to`, worked out again as the thing now is.
    pub(super) fn redo_upgrade(&mut self, author: &str, size: f32, after: &PlacedElement, to: &str) -> Result<String, Refused> {
        let keep = |why: String| Refused::Unchanged(format!("cannot redo the upgrade: {why}"));
        self.version(&after.module, to).map_err(keep)?;
        let plan = self.plan_upgrade(author, size, after.id, &after.module, &after.params).map_err(keep)?;
        let name = plan.says.names.1;
        self.change_version(plan.after, plan.life, plan.says.same_shape).map_err(keep)?;
        Ok(format!("redo upgrade ({name})"))
    }

    /// The module at `module` if its bytes are still `sha256`.
    fn version(&mut self, module: &str, sha256: &str) -> Result<Arc<CompiledElement>, String> {
        let el = self.catalog.get_or_load(module).map_err(|e| format!("{e:#}"))?;
        if el.sha256 != sha256 {
            return Err(format!("{module} holds another version now"));
        }
        Ok(el)
    }

    /// Every element module the world may still need: of what is placed, carried, kept aside for
    /// its owner, and of what undo and redo would put back.
    pub fn modules_needed(&self) -> std::collections::BTreeSet<String> {
        let mut out: std::collections::BTreeSet<String> = self.placed.iter().chain(self.keeping.returned.values().flatten()).map(|pl| pl.module.clone()).collect();
        for done in self.history.undo.iter().chain(self.history.redo.values().flatten()) {
            done.action.modules_into(&mut out);
        }
        out
    }

    /// The character `actor` is, as another version of it: what they would be, refused where what
    /// they hold, sit in or stand under could not stay as it is.
    fn plan_character(&mut self, actor: &Actor<'_>, module: &str, params: &[f32]) -> Result<(super::ActiveCharacter, crate::body::Way, Upgrade), String> {
        let was = self.characters.get(actor.id).cloned().ok_or("you are no character: become one first")?;
        let name = was.spec.body.name.clone();
        let params = if params.is_empty() { &was.params } else { params };
        let (next, way) = self.eval_character(actor, module, params, Some(was.seed))?;
        if next.sha256 == was.sha256 && next.params == was.params {
            return Err(format!("you are that version of {name} already"));
        }
        if actor.body.seat.is_some() || self.seat_of(actor.id).is_some() || self.work_of(actor.id).is_some() {
            return Err("get up first".into());
        }
        if self.piloting.contains_key(actor.id) {
            return Err("let go of the helm first".into());
        }
        let spec = next.spec.clone();
        if let Some(held) = self.held_by(actor.id) {
            if held.hold.is_some_and(|h| !self.keeps_hold(h, &spec.hands, held.id)) {
                return Err(format!("{} has no such hand to hold {} with: put it down first", spec.body.name, self.element_name(held.id)));
            }
            let can = self.carry_physics(held.id).is_some_and(|phys| {
                let landform = self.find(held.id).is_some_and(|pl| self.is_sdf_element(pl));
                check_carry_with_strength(&phys, landform, spec.body.height, spec.capabilities.strength, self.carried_pack_kg(actor.id)).is_allowed()
            });
            if !can {
                return Err(format!("{} could not carry {}: put it down first", spec.body.name, self.element_name(held.id)));
            }
        }
        let mut notes = Vec::new();
        if *next.spec != *next.raw {
            notes.push("held to this area's caps".into());
        }
        if spec.body.height != was.spec.body.height {
            notes.push(format!("{:.2} m tall, not {:.2} m", spec.body.height, was.spec.body.height));
        }
        let says = Upgrade {
            names: (name, spec.body.name.clone()),
            from: was.sha256.clone(),
            to: next.sha256.clone(),
            params: next.params.clone(),
            same_shape: spec.body.height == was.spec.body.height && spec.body.shape == was.spec.body.shape,
            notes,
        };
        Ok((next, way, says))
    }
}

/// The scene `el` makes for `pl`, before anything is cut of it.
fn raw_scene(el: &CompiledElement, pl: &PlacedElement) -> Result<Scene, String> {
    el.compiled.instantiate_with(pl.seed, &pl.params).and_then(|mut w| w.scene()).map_err(|e| format!("{e:#}"))
}

/// What the new version is given: `given`, or what the thing had, by the names the versions give
/// their settings. One the new version has not is dropped and said, one it adds has its own first
/// value.
fn carried_params(old: &CompiledElement, new: &CompiledElement, had: &[f32], given: &[f32], notes: &mut Vec<String>) -> Result<Vec<f32>, String> {
    if !given.is_empty() {
        return new.definition.parameters(given).map_err(|e| format!("{e:#}"));
    }
    let names = old.definition.declared_parameters();
    let wanted = new.definition.declared_parameters();
    // Which form a growing body is in is its life's to say, not a setting.
    let staged = |el: &CompiledElement, i: usize| el.definition.staged && i == 0;
    let settings: Vec<(&str, f32)> = names.iter().zip(had).enumerate().filter(|(i, _)| !staged(old, *i)).map(|(_, (p, v))| (p.0.as_str(), *v)).collect();
    if new.definition.forms.is_empty() {
        if names.is_empty() {
            return Ok(had.to_vec());
        }
        if !settings.is_empty() {
            notes.push(format!("no longer has: {}", settings.iter().map(|s| s.0).collect::<Vec<_>>().join(", ")));
        }
        return Ok(Vec::new());
    }
    if names.is_empty() && !had.is_empty() {
        return Err("what it was given has no names to carry it over by: say what the new version is given".into());
    }
    let mut out = Vec::with_capacity(wanted.len());
    let mut added = Vec::new();
    for (i, (name, low, high, initial)) in wanted.iter().enumerate() {
        out.push(match settings.iter().find(|s| s.0 == name && !staged(new, i)) {
            Some(&(_, v)) if !(*low..=*high).contains(&v) => {
                return Err(format!("its {name} is {v}, and the new version takes {low} to {high}: say what it is given"));
            }
            Some(&(_, v)) => v,
            None => {
                if !staged(new, i) {
                    added.push(format!("{name} = {initial}"));
                }
                *initial
            }
        });
    }
    if !added.is_empty() {
        notes.push(format!("new: {}", added.join(", ")));
    }
    let gone: Vec<&str> = settings.iter().map(|s| s.0).filter(|n| !wanted.iter().any(|w| w.0 == *n)).collect();
    if !gone.is_empty() {
        notes.push(format!("no longer has: {}", gone.join(", ")));
    }
    Ok(out)
}

/// Whether two scenes have the same solids in the same order, each of the same surface and
/// material where it stood. A scene with none is compared by all it has.
fn same_solids(a: &Scene, b: &Scene) -> bool {
    let solid = |s: &Scene| s.instances.iter().any(|i| i.solid);
    let any = !solid(a) && !solid(b);
    let of = |s: &Scene| (0..s.instances.len()).filter(|&i| any || s.instances[i].solid).collect::<Vec<_>>();
    let (x, y) = (of(a), of(b));
    x.len() == y.len() && x.into_iter().zip(y).all(|(i, j)| same_piece(a, i, b, j))
}

/// Whether the first `n` pieces of two scenes are the same, solid or not.
fn same_first(a: &Scene, b: &Scene, n: usize) -> bool {
    b.instances.len() >= n && (0..n).all(|i| same_piece(a, i, b, i))
}

fn same_piece(a: &Scene, i: usize, b: &Scene, j: usize) -> bool {
    let (x, y) = (&a.instances[i], &b.instances[j]);
    let (Some(m), Some(n)) = (a.meshes.get(x.mesh as usize), b.meshes.get(y.mesh as usize)) else { return false };
    (x.pos, x.rot, x.scale, x.solid) == (y.pos, y.rot, y.scale, y.solid)
        && m.indices == n.indices
        && m.vertices.len() == n.vertices.len()
        && m.vertices.iter().zip(&n.vertices).all(|(p, q)| p.pos == q.pos && p.material == q.material)
}
