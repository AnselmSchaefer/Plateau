//! What works by itself as the clock runs (ISLAND_PLAN.md, I5), every half second: heat passing from
//! what gives it to what is near, fire taking hold and eating what it burns, wheels turned by water
//! turning machines that cut what lies in them. `Action::Toil`, asked as `Drive` is, and only while
//! there is any of it: a world with nothing hot, nothing coupled and nothing spent asks nothing.
//!
//! **Fire.** A thing takes heat by how near it is and how much of it there is. Water in it goes first:
//! nothing burns while it is damp, and nothing in water warms at all. Hotter than it takes fire at,
//! it burns by itself, giving heat to what is near, and loses the wood it burns; what does not burn is
//! left. Fire goes where its owner might cut: across the line of another's plot or tile, in a world
//! several play in, it stops. Nothing burnt comes back by undoing.
//!
//! **Mills.** Power comes by a shaft from a wheel in running water (or an engine). The work it does is
//! kept until it is enough for the next cut; the cut is the world's own (`partition_element`), at the
//! same place across the longest way of whatever lies in the bed, whoever made it. The kerf is wasted
//! and counted. With the shaft uncoupled, the mill stands.
//!
//! What this does is no player's to undo, as nothing the clock does is.

use std::collections::BTreeMap;

use super::action::Outcome;
use super::lives::Ended;
use super::partition::PartitionCut;
use super::{Footing, World};
use crate::cut::ClipPlane;
use crate::graph::{Kind, Node};
use crate::math::{Exact, dot3};
use crate::physics::material_props;
use crate::rules::Action as Rule;
use crate::workings::has_material;
use crate::{Material, Region};

/// Ticks from one step of it to the next: half a second.
pub const TOIL_EVERY: u64 = 30;
/// The most steps one `Toil` takes.
pub const MOST_TOILS: u32 = 4;
/// The most sources of heat asked in a step, the most things one warms, and the most cuts all mills
/// make: the rest wait their turn.
const MOST_SOURCES: usize = 32;
const MOST_WARMED: usize = 32;
const MOST_CUTS: usize = 2;
/// Seconds in a step.
const DT: f32 = TOIL_EVERY as f32 / 60.0;
/// How deep heat goes into a thing while it is warmed (metres), and what a kilogram of it takes for a
/// degree and what a kilogram of water takes to boil off (joules).
const SKIN: f32 = 0.002;
const HEAT_PER_KG: f32 = 1700.0;
const BOIL_PER_KG: f32 = 2.26e6;
/// How much water a kilogram of wet wood holds.
const WATER_IN: f32 = 0.6;
/// What is lost to the air of the warmth of a thing in a step.
const COOLS: f32 = 0.002;
/// Kilograms a square metre burns in a second, what a kilogram gives (joules), and the share of it
/// that warms what is about.
const BURNS: f32 = 0.03;
const FIRE_PER_KG: f32 = 1.6e7;
const RADIATES: f32 = 0.3;
/// What takes fire if its module does not say, how damp it is made, and how damp it may be and burn
/// (thousandths).
const IGNITES: f32 = 250.0;
const DAMP: u32 = 120;
const BURNS_UNDER: u32 = 300;
/// How hot a thing burning is above the air.
const BURNING_AT: u64 = 600_000;
/// How much of what burns of a living thing burns before it is dead (millionths).
const DEAD_AT: u64 = 250_000;
/// The spot a fire held to a thing warms (kilograms of it).
const SPOT: f32 = 0.05;
/// How much of the water's going a wheel takes, and Chezy's number for how fast water runs down a
/// slope in a bed (√m/s).
const WHEEL_TAKES: f32 = 0.35;
const CHEZY: f32 = 30.0;

impl World {
    /// Whether anything is there to toil at.
    pub fn toils(&self) -> bool {
        self.lives.records.values().any(|r| r.ended == Some(Ended::Withered))
            || self.things.values().any(|t| t.hot > 0 || t.burning)
            || self.graph.of_kind(Kind::Turns).next().is_some()
            || self.runtime.hearths().iter().copied().any(|id| self.gives_heat(id))
    }

    /// Whether `id` gives heat now: it burns, or has a hearth that is lit, or needs no lighting.
    pub fn gives_heat(&self, id: u32) -> bool {
        self.things.get(&id).is_some_and(|t| t.burning) || self.workings_of(id).and_then(|w| w.hearth).is_some_and(|h| !h.lit || self.is_lit(id))
    }

    /// `Action::Toil { steps }`.
    pub(super) fn toil(&mut self, steps: u32) -> Outcome {
        if steps == 0 || steps > MOST_TOILS {
            return Outcome::Denied(format!("a toil is 1 to {MOST_TOILS} steps"));
        }
        let before = (self.things_rev, self.placed.len(), self.next_id);
        let mut summary = self.summary("");
        summary.said = None;
        let (mut said, mut gone, mut made) = (Vec::new(), Vec::new(), Vec::new());
        for _ in 0..steps {
            gone.extend(self.bury_withered());
            self.pass_heat(&mut gone, &mut said);
            self.mill(&mut gone, &mut made, &mut said);
        }
        if before == (self.things_rev, self.placed.len(), self.next_id) && gone.is_empty() {
            return Outcome::Unchanged(String::new());
        }
        summary.removed = gone;
        summary.added = made.into_iter().filter(|id| self.find(*id).is_some()).collect();
        (summary.edits, summary.elements) = (self.edits.len(), self.placed.len());
        if !said.is_empty() {
            summary.said = Some(said.join("; "));
        }
        Outcome::Done(summary)
    }

    /// How hot `id` must be to take fire (degrees), if it burns at all.
    pub fn ignites_at(&self, id: u32) -> Option<f32> {
        if let Some(t) = self.workings_of(id)?.tinder {
            return Some(t.ignites);
        }
        self.physics_of(id).filter(|p| material_props(p.dominant_material).fibrous).map(|_| IGNITES)
    }

    /// How damp `id` is, in thousandths.
    pub fn damp_of(&self, id: u32) -> u32 {
        self.things.get(&id).and_then(|t| t.damp).unwrap_or_else(|| self.workings_of(id).and_then(|w| w.tinder).map_or(DAMP, |t| (t.damp * 1000.0) as u32))
    }

    /// The outside of `id` in square metres, about.
    fn skin_of(&self, id: u32) -> f32 {
        let Some(p) = self.physics_of(id) else { return 0.0 };
        let s = self.find(id).map_or(1.0, |pl| pl.scale);
        let volume = p.local_volume_m3 * s * s * s;
        6.0 * crate::math::pow(volume.most(1e-12), 2.0 / 3.0)
    }

    /// Why fire of `owner`'s may not take hold of `id`, if it may not: the rule book, and whose it is.
    fn fire_refused(&mut self, owner: Option<&str>, id: u32) -> Option<String> {
        if self.rules.fire == Some(0) {
            return Some("nothing burns in this world".into());
        }
        if !self.shared() || (owner.is_some() && self.owner_of(id) == owner && !self.is_locked(id)) {
            return None;
        }
        let who = owner.unwrap_or("");
        let pl = self.find(id)?;
        if let Err(denial) = self.check_rule(who, &Rule::CutOrCarry { at: pl.pos, owner: self.owner_of(id), given: &self.given_of(id), locked: self.is_locked(id) }) {
            return Some(denial.reason);
        }
        self.staked_off_thing(who, id)
    }

    /// Fire held to `id` by one player's stroke: `joules` into one spot of it.
    pub(super) fn kindle(&mut self, who: &str, id: u32, joules: f32) -> Outcome {
        let name = self.element_name(id);
        let Some(at) = self.ignites_at(id) else { return Outcome::Denied(format!("{name} does not burn")) };
        if let Some(why) = self.fire_refused(Some(who), id) {
            return Outcome::Denied(why);
        }
        if self.things.get(&id).is_some_and(|t| t.burning) {
            return Outcome::Unchanged(format!("{name} burns already"));
        }
        if self.in_water(id) {
            return Outcome::Denied(format!("{name} is in water"));
        }
        self.warm(id, joules, SPOT);
        let air = self.find(id).map_or(12.0, |pl| self.warmth(pl.pos));
        if self.take_fire(id, at, air) {
            return Outcome::Done(self.summary(format!("{name} is alight")));
        }
        let hot = air + self.thing(id).hot as f32 * 1e-3;
        Outcome::Done(self.summary(if self.damp_of(id) >= BURNS_UNDER { format!("{name} steams: it is damp") } else { format!("{name} is at {hot:.0} degrees, and takes fire at {at:.0}") }))
    }

    /// `joules` into `kg` of `id`: its water boiled off first, then it is warmed.
    fn warm(&mut self, id: u32, joules: f32, kg: f32) {
        let kg = kg.least(self.weight_of(id)).most(1e-9);
        let damp = self.damp_of(id);
        let water = kg * WATER_IN * damp as f32 * 1e-3;
        let boils = joules.least(water * BOIL_PER_KG).most(0.0);
        let dried = if water > 0.0 { (damp as f32 * boils / (water * BOIL_PER_KG)).ceil() as u32 } else { 0 };
        let degrees = (joules - boils) / (kg * HEAT_PER_KG);
        self.change_thing(id, |t| {
            if dried > 0 {
                t.damp = Some(damp.saturating_sub(dried));
            }
            t.hot = (t.hot + (degrees * 1000.0).most(0.0) as u64).min(BURNING_AT);
        });
    }

    fn take_fire(&mut self, id: u32, ignites: f32, air: f32) -> bool {
        let t = self.thing(id);
        if t.burning || t.burnt >= 1_000_000 || self.damp_of(id) >= BURNS_UNDER || air + t.hot as f32 * 1e-3 < ignites {
            return false;
        }
        self.change_thing(id, |t| {
            t.burning = true;
            t.hot = BURNING_AT;
        });
        true
    }

    /// Whether the middle of `id` is in water.
    fn in_water(&mut self, id: u32) -> bool {
        let (Some(tf), Some(p)) = (self.place_of(id), self.physics_of(id)) else { return false };
        self.wet_at(id, tf.local_to_world_point(p.local_center))
    }

    fn wet_at(&mut self, id: u32, p: [f32; 3]) -> bool {
        if self.atlas.land().is_none() && self.region.region.tile_index_at(p[0].into(), p[2].into()).is_none() {
            return false;
        }
        let mut marked = crate::compose::Marked { skip: &[id], water: true, who: Vec::new() };
        let mut out = Vec::new();
        self.region.sample_marked(&[p], crate::SIZES[1].1, &mut out, &mut marked).is_ok()
            && out.first().is_some_and(|a| a.material == Material::Water && a.distance < 0.0)
    }

    /// One step of heat: from everything that gives it to what is near, then what came of each.
    fn pass_heat(&mut self, gone: &mut Vec<u32>, said: &mut Vec<String>) {
        // What gives heat: where, how much, how far, and whose.
        let mut sources: Vec<u32> = self.runtime.hearths().iter().copied().filter(|&id| self.gives_heat(id)).collect();
        sources.extend(self.things.iter().filter(|(_, t)| t.burning).map(|(id, _)| *id));
        sources.sort_unstable();
        sources.dedup();
        if sources.is_empty() && !self.things.values().any(|t| t.hot > 0) {
            return;
        }
        if sources.len() > MOST_SOURCES {
            let turn = (self.clock / TOIL_EVERY) as usize * MOST_SOURCES % sources.len();
            sources.rotate_left(turn);
            sources.truncate(MOST_SOURCES);
        }
        let mut given: BTreeMap<u32, f32> = BTreeMap::new();
        for id in sources {
            let (Some(tf), Some(phys)) = (self.place_of(id), self.physics_of(id)) else { continue };
            let owner = self.owner_of(id).map(str::to_string);
            let hearth = self.workings_of(id).and_then(|w| w.hearth);
            let (at, watts, reach) = match hearth.filter(|h| !h.lit || self.is_lit(id)) {
                Some(h) => (tf.local_to_world_point(h.at), h.watts * tf.scale * tf.scale, h.reach * tf.scale),
                None => {
                    let watts = (BURNS * self.skin_of(id) * FIRE_PER_KG * RADIATES).least(crate::workings::Workings::MOST_WATTS);
                    (tf.local_to_world_point(phys.local_center), watts, (0.75 * phys.world_span + tf.scale).least(crate::workings::Workings::MOST_WARMED))
                }
            };
            if self.wet_at(id, at) {
                continue;
            }
            let (lo, hi) = (at.map(|c| c - reach), at.map(|c| c + reach));
            let mut near = self.scene.solid_placed_overlapping(lo, hi);
            near.extend(self.sdf_entries_near(lo, hi, Some(id)).into_iter().filter(|e| e.placed.is_promoted()).map(|e| e.placed.id));
            near.sort_unstable();
            near.dedup();
            near.retain(|&n| n != id && !self.is_held(n));
            near.truncate(MOST_WARMED);
            for n in near {
                let Some((blo, bhi)) = self.world_box(n) else { continue };
                let d = [0, 1, 2].map(|a| (blo[a] - at[a]).most(at[a] - bhi[a]).most(0.0));
                let away = dot3(d, d).sqrt();
                if away >= reach || self.fire_refused(owner.as_deref(), n).is_some() {
                    continue;
                }
                // As much of what goes out as meets it: by how large it is from there.
                let span = self.physics_of(n).map_or(0.0, |p| p.world_span);
                let share = (1.0 - away / reach) * (span / (span + 2.0 * away + 0.25 * reach)).least(1.0);
                *given.entry(n).or_default() += watts * share * DT;
            }
        }
        let mut warm: Vec<u32> = self.things.iter().filter(|(_, t)| t.hot > 0 || t.burning).map(|(id, _)| *id).chain(given.keys().copied()).collect();
        warm.sort_unstable();
        warm.dedup();
        for id in warm {
            self.heat_one(id, given.get(&id).copied().unwrap_or(0.0), gone, said);
        }
    }

    /// What a step of `joules` from about it comes to for `id`: soaked, cooled, warmed, burning on.
    fn heat_one(&mut self, id: u32, joules: f32, gone: &mut Vec<u32>, said: &mut Vec<String>) {
        let Some(pl) = self.find(id).cloned() else {
            if self.things.remove(&id).is_some() {
                self.things_rev = self.things_rev.wrapping_add(1);
            }
            return;
        };
        let name = self.element_name(id);
        if self.in_water(id) {
            let burnt = self.thing(id).burning;
            // As damp as wood gets, and as cool as the water.
            self.change_thing(id, |t| {
                t.damp = Some(1000);
                t.hot = 0;
                t.burning = false;
            });
            if burnt {
                said.push(format!("the water put {name} out"));
            }
            return;
        }
        let (skin, air) = (self.skin_of(id), self.warmth(pl.pos));
        if self.thing(id).burning {
            let whole = (self.physics_of(id).map_or(0.0, |p| p.world_mass_kg) + self.part_kg(id)) * (1.0 - self.keeps(id));
            let dry = 1.0 - self.damp_of(id) as f32 * 1e-3;
            let eaten = BURNS * skin * dry.most(0.0) * DT / whole.most(1e-9);
            let refused = self.rules.fire == Some(0);
            self.change_thing(id, |t| {
                t.burnt = (t.burnt + (eaten * 1e6).ceil().most(1.0) as u64).min(1_000_000);
                t.hot = BURNING_AT;
                if refused {
                    (t.burning, t.hot) = (false, 0);
                }
            });
            let burnt = self.thing(id).burnt;
            if burnt >= DEAD_AT && self.lives.get(id).is_some_and(|r| r.ended.is_none()) {
                self.end_life(id, Ended::Dead);
                said.push(format!("{name} is dead"));
            }
            if burnt >= 1_000_000 {
                let left = self.weight_of(id);
                if self.keeps(id) > 0.2 {
                    // What does not burn of it stands, charred and out.
                    self.change_thing(id, |t| (t.burning, t.hot) = (false, 0));
                    said.push(format!("{name} has burnt out"));
                } else {
                    self.use_up(id);
                    gone.push(id);
                    said.push(format!("{name} has burnt up: {} of ash", crate::cut::format_mass(left)));
                }
            }
            return;
        }
        if joules > 0.0 {
            let density = self.physics_of(id).map_or(600.0, |p| material_props(p.dominant_material).density_kg_m3);
            // Its near side.
            self.warm(id, joules, 0.5 * skin * SKIN * density);
        }
        self.change_thing(id, |t| t.hot = t.hot.saturating_sub(((t.hot as f32 * COOLS) as u64).max(20)));
        if let Some(at) = self.ignites_at(id)
            && self.rules.fire != Some(0)
            && self.take_fire(id, at, air)
        {
            said.push(format!("{name} has caught fire"));
        }
    }

    /// The water's level at `(x, z)` between `lo` and `hi`, if there is water there.
    fn water_level(&mut self, x: f32, z: f32, lo: f32, hi: f32, size: f32) -> Option<f32> {
        const STEPS: usize = 24;
        let mut out = Vec::new();
        let mut wet = |world: &mut World, ys: &[f32]| -> Option<Vec<bool>> {
            let pts: Vec<[f32; 3]> = ys.iter().map(|&y| [x, y, z]).collect();
            world.region.sample(&pts, size, &mut out).ok()?;
            Some(out.iter().map(|a| a.material == Material::Water && a.distance < 0.0).collect())
        };
        let ys: Vec<f32> = (0..=STEPS).map(|k| hi - (hi - lo) * k as f32 / STEPS as f32).collect();
        let first = wet(self, &ys)?.iter().position(|w| *w)?;
        let (mut in_it, mut above) = (ys[first], if first == 0 { return None } else { ys[first - 1] });
        for _ in 0..12 {
            let mid = 0.5 * (in_it + above);
            if wet(self, &[mid])?[0] { in_it = mid } else { above = mid }
        }
        Some(0.5 * (in_it + above))
    }

    /// The power the water gives the wheel of `id` (watts): from how steeply the water falls past it,
    /// how deep it is there, and how much of the wheel's blades are in it. Standing water gives none,
    /// nor does a wheel drowned past its axle or clear of the water.
    pub fn wheel_power(&mut self, id: u32) -> f32 {
        let (Some(wheel), Some(tf)) = (self.workings_of(id).and_then(|w| w.water_wheel), self.find(id).map(|pl| pl.transform())) else { return 0.0 };
        if self.is_held(id) {
            return 0.0;
        }
        let at = tf.local_to_world_point(wheel.at);
        let axis = tf.local_to_world_dir(wheel.axis);
        let flat = (axis[0] * axis[0] + axis[2] * axis[2]).sqrt();
        if flat < 0.8 * dot3(axis, axis).sqrt() {
            // Lying on its side, no stream turns it.
            return 0.0;
        }
        let (r, w) = (wheel.radius * tf.scale, wheel.width * tf.scale);
        // The way the water runs past it is across its axle.
        let along = [-axis[2] / flat, axis[0] / flat];
        let size = (2.0 * r).clamp(crate::SMALLEST, crate::SIZES[1].1);
        let (lo, hi) = (at[1] - 2.0 * r, at[1] + r);
        let d = 1.5 * r;
        let Some(here) = self.water_level(at[0], at[2], lo, hi, size) else { return 0.0 };
        let up = self.water_level(at[0] + along[0] * d, at[2] + along[1] * d, lo - d, hi + d, size);
        let down = self.water_level(at[0] - along[0] * d, at[2] - along[1] * d, lo - d, hi + d, size);
        let (Some(up), Some(down)) = (up, down) else { return 0.0 };
        let dips = here - (at[1] - r);
        if dips <= 0.0 || dips >= r {
            return 0.0;
        }
        let slope = ((up - down).abs() / (2.0 * d)).least(0.25);
        // How deep the water is there: down to where it is no more.
        let mut deep = 0.0f32;
        let mut out = Vec::new();
        let ys: Vec<[f32; 3]> = (1..=16).map(|k| [at[0], here - 2.0 * r * k as f32 / 16.0, at[2]]).collect();
        if self.region.sample(&ys, size, &mut out).is_ok() {
            deep = out.iter().take_while(|a| a.material == Material::Water && a.distance < 0.0).count() as f32 * 2.0 * r / 16.0;
        }
        let speed = CHEZY * (deep.most(dips) * slope).sqrt();
        WHEEL_TAKES * 0.5 * crate::physics::WATER_DENSITY * w * dips * speed * speed * speed * self.strength_of_stream(at)
    }

    /// Water runs as hard as things fall where it is.
    fn strength_of_stream(&self, at: [f32; 3]) -> f32 {
        (self.rules.strengths_at(at).gravity / crate::body::GRAVITY).clamp(0.0, 10.0)
    }

    /// The power that reaches the mill `id` by its shaft now, what turns it, and whether it draws from a tank.
    fn mill_drive(&mut self, id: u32) -> Option<(u32, f32, bool)> {
        let driver = self.graph.to_node(Kind::Turns, &Node::Element(id)).next().and_then(|r| r.from.element())?;
        if !self.shafts_meet(driver, id) {
            return Some((driver, 0.0, false));
        }
        let watts = self.wheel_power(driver);
        if watts > 0.0 {
            return Some((driver, watts, false));
        }
        let motor: f32 = self.runtime.made_of(driver).map_or(0.0, |p| p.parts.iter().filter(|m| m.kind == crate::PartKind::Motor).map(|m| m.power).sum());
        let runs = motor > 0.0 && self.tank_left(driver).is_some_and(|left| left as f32 >= motor * DT);
        Some((driver, if runs { motor } else { 0.0 }, runs))
    }

    /// The power that reaches the mill `id` by its shaft now, and what turns it.
    pub fn mill_power(&mut self, id: u32) -> Option<(u32, f32)> {
        self.mill_drive(id).map(|(driver, watts, _)| (driver, watts))
    }

    /// One step of every mill a shaft turns.
    fn mill(&mut self, gone: &mut Vec<u32>, made: &mut Vec<u32>, said: &mut Vec<String>) {
        let mills: Vec<(u32, u32)> = self
            .graph
            .of_kind(Kind::Turns)
            .filter_map(|r| Some((r.from.element()?, r.to.element()?)))
            .collect();
        let mut cuts = 0;
        for (driver, id) in mills {
            let (Some(m), Some(tf)) = (self.workings_of(id).and_then(|w| w.mill.clone()), self.find(id).map(|pl| pl.transform())) else { continue };
            if !self.shafts_meet(driver, id) {
                continue;
            }
            // Check whether anything lies in the bed before sampling the stream for wheel power.
            let Some((log, plane, area, waste)) = self.next_cut(id, driver, &m, tf) else { continue };
            let Some((_, watts, from_tank)) = self.mill_drive(id).filter(|(_, w, _)| *w > 0.0) else { continue };
            // Something to cut: the work it is given is kept toward it.
            let cost = (m.work * area).ceil().most(1.0) as u64;
            let given = (watts * DT) as u64;
            if from_tank {
                self.draw_tank(driver, given);
            }
            self.change_thing(id, |t| t.fed = (t.fed + given).min(2 * cost));
            if self.thing(id).fed < cost || cuts >= MOST_CUTS {
                continue;
            }
            let name = self.element_name(log);
            match self.partition_element(log, PartitionCut::Plane { plane, nudge: None, kerf: m.kerf * tf.scale }, false, None) {
                Ok(res) => {
                    cuts += 1;
                    self.change_thing(id, |t| {
                        t.fed = t.fed.saturating_sub(cost);
                        t.cuts += 1;
                        t.waste += (waste * 1e6) as u64;
                    });
                    self.history.forget(log);
                    self.history.dormant.remove(&log);
                    gone.push(log);
                    for piece in [res.lower_id, res.upper_id] {
                        made.push(piece);
                        self.pending.reshaped.insert(piece);
                        self.pending.unsteady.insert(piece);
                    }
                    said.push(format!("{} cut {name}", self.element_name(id)));
                }
                Err(why) => tracing::debug!(id, log, %why, "the mill cannot cut it"),
            }
        }
    }

    /// What lies in the bed of the mill `id` that it cuts next, where, across how much of it (m²), and
    /// what the kerf wastes (kg): the longest first, whatever it is, as long as a piece comes off it
    /// and half a piece is left.
    fn next_cut(&mut self, id: u32, driver: u32, m: &crate::workings::Mill, tf: crate::compose::PlacementTransform) -> Option<(u32, ClipPlane, f32, f32)> {
        let (blo, bhi) = tf.world_bounds(crate::ElementBounds { lo: [0, 1, 2].map(|a| m.at[a] - m.half[a]), hi: [0, 1, 2].map(|a| m.at[a] + m.half[a]), blend: 0.0 });
        let mut near = self.scene.solid_placed_overlapping(blo, bhi);
        near.extend(self.sdf_entries_near(blo, bhi, Some(id)).into_iter().filter(|e| e.placed.is_promoted()).map(|e| e.placed.id));
        near.sort_unstable();
        near.dedup();
        let owner = self.owner_of(id).map(str::to_string);
        let mut best: Option<(f32, (u32, ClipPlane, f32, f32))> = None;
        for n in near {
            if n == id || n == driver || self.is_held(n) || self.footing(n) != Some(Footing::Loose) {
                continue;
            }
            let (Some(p), Some(pl)) = (self.physics_of(n), self.find(n)) else { continue };
            // In the bed by its middle, or by what is in it: a long log lies out of both ends.
            let mine = Material::ALL.into_iter().filter(|k| p.material_mask >> (*k as u16) & 1 == 1).all(|k| has_material(m.takes, k));
            if !mine || pl.clips.len() + 2 > crate::compose::MAX_CLIPS || !self.workings_of(n).is_none_or(|w| w.sockets.is_empty() && w.mill.is_none()) {
                continue;
            }
            let ext = [0, 1, 2].map(|a| p.local_hi[a] - p.local_lo[a]);
            let axis = if ext[1] >= ext[0] && ext[1] >= ext[2] { 1 } else if ext[2] >= ext[0] { 2 } else { 0 };
            let piece = m.piece * tf.scale / pl.scale;
            if ext[axis] < 1.5 * piece || p.world_span < 1.5 * m.piece * tf.scale {
                continue;
            }
            let kerf = m.kerf * tf.scale / pl.scale;
            let mut normal = [0.0; 3];
            normal[axis] = 1.0;
            let plane = ClipPlane { normal, offset: p.local_lo[axis] + piece };
            let across = (ext[(axis + 1) % 3] * ext[(axis + 2) % 3]) * pl.scale * pl.scale;
            // A log is round, more or less, and what is hollow is less: by what it holds of its box.
            let filled = (p.local_volume_m3 / (ext[0] * ext[1] * ext[2]).most(1e-9)).clamp(0.05, 1.0);
            let waste = self.weight_of(n) * (kerf / ext[axis].most(1e-6)).least(1.0);
            let may = match &owner {
                _ if !self.shared() => true,
                Some(o) => {
                    let (at, given, locked) = (pl.pos, self.given_of(n), self.is_locked(n));
                    self.check_rule(o, &Rule::CutOrCarry { at, owner: self.owner_of(n), given: &given, locked }).is_ok() && self.staked_off_thing(o, n).is_none()
                }
                None => false,
            };
            if may && best.as_ref().is_none_or(|(long, _)| p.world_span > *long) {
                best = Some((p.world_span, (n, plane, across * filled, waste)));
            }
        }
        best.map(|(_, b)| b)
    }
}
