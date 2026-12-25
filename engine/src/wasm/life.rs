//! Canonical ABI for durable element events. A guest is discarded after one call,
//! including on success. No script memory, allocator or mutable globals survive.
use super::{Bytes, Compiled, FUEL_PER_TICK, MOST_PARAMS, Wasm};
use crate::{Command, Light, Result, Scene};
use wasmtime::{bail, format_err};

pub(crate) type Anchors = std::collections::BTreeMap<u16, [f32; 3]>;
const MOST_ANCHORS: usize = 64;
pub const MOST_STATE: usize = 4096;
const MOST_FORMS: usize = 32;
pub const MOST_OBSERVATIONS: usize = 16;
const MOST_PROBES: usize = 32;
/// Bound both the authored offset and its reach after placement scaling.
pub(crate) const PROBE_RADIUS: f32 = 4.0;

/// What a probe asks about its point (`region.wit`'s `fact`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fact {
    Wet,
    Occupied,
    Light,
    Moisture,
    Warmth,
    Season,
    Kin,
}

impl Fact {
    /// By the interface's number; `supported` (0) is not yet answered.
    fn from_number(n: u8) -> Option<Fact> {
        Some(match n {
            1 => Fact::Wet,
            2 => Fact::Occupied,
            3 => Fact::Light,
            4 => Fact::Moisture,
            5 => Fact::Warmth,
            6 => Fact::Season,
            7 => Fact::Kin,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Fact::Wet => "wet",
            Fact::Occupied => "occupied",
            Fact::Light => "light",
            Fact::Moisture => "moisture",
            Fact::Warmth => "warmth",
            Fact::Season => "season",
            Fact::Kin => "kin",
        }
    }

    /// Whether it is answered by a number, not by yes or no.
    pub fn is_measured(self) -> bool {
        !matches!(self, Fact::Wet | Fact::Occupied)
    }
}

/// What a probe found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sensed {
    Is(bool),
    Much(f32),
}

impl From<bool> for Sensed {
    fn from(b: bool) -> Sensed {
        Sensed::Is(b)
    }
}

impl Sensed {
    pub fn yes(self) -> Option<bool> {
        match self {
            Sensed::Is(b) => Some(b),
            Sensed::Much(_) => None,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Probe {
    pub id: u16,
    pub at: [f32; 3],
    pub required: bool,
    pub fact: Fact,
}

#[derive(Debug)]
pub struct Form {
    pub id: u16,
    pub name: String,
    pub use_item: bool,
    pub immersion: bool,
    pub(crate) probes: Vec<Probe>,
    truncated: bool,
}

#[derive(Debug)]
struct Parameter {
    name: String,
    low: f32,
    high: f32,
    initial: f32,
}

#[derive(Default, Debug)]
pub struct Definition {
    pub forms: Vec<Form>,
    parameters: Vec<Parameter>,
    /// For discrete bodies, parameter zero is the zero-based form ordinal.
    pub(crate) staged: bool,
    pub(crate) switch: Option<SwitchedLight>,
    /// The room a staged body asks for: local `lo` and `hi`, before its placement's scale and turn.
    pub(crate) mature: Option<([f32; 3], [f32; 3])>,
    /// How it seeds others (`Workings::seeding`), if it does.
    pub(crate) seeding: Option<crate::workings::Seeding>,
}

/// The most children one answer lets go.
pub const MOST_BIRTHS: usize = 4;

/// A child a living thing lets go: the form it begins in, where in its parent's frame, and what of
/// the parent's reserve it is given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Birth {
    pub form: u16,
    pub at: [f32; 3],
    pub stock: u64,
}

/// What a life answered an event with, checked: what it is next, and the children it lets go, each
/// already paid for in its stock.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    pub life: Life,
    pub births: Vec<Birth>,
}

/// I1's fixed-body use binding. The light and the switch share a local ID.
/// The first form emits the declared light, the second is dark.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SwitchedLight {
    pub light: Light,
    pub lit: u16,
    dark_immersion: bool,
}

impl SwitchedLight {
    pub const CAPACITY: u64 = 300;

    pub fn output(self, lit: bool) -> Light {
        Light {
            intensity: if lit { self.light.intensity } else { 0.0 },
            ..self.light
        }
    }

    pub fn check_scene(self, scene: &Scene) -> Result<()> {
        let mut anchors = scene.instances.iter().filter(|i| i.id == self.light.id);
        if scene.lights.as_slice() != [self.light]
            || !anchors
                .next()
                .is_some_and(|i| !i.solid && scene.meshes.get(i.mesh as usize).is_some_and(|mesh| !mesh.indices.is_empty()))
            || anchors.next().is_some()
        {
            bail!("expected a fixed light and a matching switch instance");
        }
        Ok(())
    }

    pub fn settled_stock(self, life: &Life, tick: u64) -> Result<u64> {
        if tick < life.last || life.stock > Self::CAPACITY {
            bail!("invalid light balance");
        }
        let cost = if life.form == self.lit { (tick - life.last).min(life.stock) } else { 0 };
        Ok(life.stock - cost)
    }

    pub fn check_balance(self, life: &Life, retrying: bool) -> Result<()> {
        let lit = life.form == self.lit;
        if life.stock > Self::CAPACITY || (lit && life.stock == 0) {
            bail!("invalid light balance");
        }
        let due = if lit {
            Some(
                life.last
                    .checked_add(life.stock.min(60))
                    .ok_or_else(|| format_err!("light deadline overflow"))?,
            )
        } else {
            None
        };
        if (!retrying && life.wake_at != due) || (retrying && !lit && !self.dark_immersion) {
            bail!("invalid light deadline");
        }
        Ok(())
    }
}

impl Definition {
    /// The parameters it declares, each its name, lowest, highest and initial value: what a
    /// placement may be given (the Gallery shows them, `gallery::Observed`).
    pub fn declared_parameters(&self) -> Vec<(String, f32, f32, f32)> {
        self.parameters.iter().map(|p| (p.name.clone(), p.low, p.high, p.initial)).collect()
    }

    pub(crate) fn bind_switch(&mut self, scene: &Scene) -> Result<()> {
        if !self.forms.iter().any(|f| f.use_item) {
            return Ok(());
        }
        let [light] = scene.lights.as_slice() else {
            bail!("use-item needs one fixed light")
        };
        let switch_forms: Vec<&Form> = self.forms.iter().filter(|f| f.use_item).collect();
        if switch_forms.len() != 2
            || self.forms[0].id != switch_forms[0].id
            || light.id == 0
            || light.id > u16::MAX as u32
            || light.intensity <= 0.0
        {
            bail!("invalid switched light declaration");
        }
        let switch = SwitchedLight {
            light: *light,
            lit: switch_forms[0].id,
            dark_immersion: switch_forms[1].immersion,
        };
        switch.check_scene(scene)?;
        self.switch = Some(switch);
        Ok(())
    }

    /// Only what lives and grows seeds others, in a form of its own.
    pub(crate) fn bind_seeding(&mut self, workings: &crate::workings::Workings) -> Result<()> {
        let Some(s) = workings.seeding else { return Ok(()) };
        if !self.staged || self.switch.is_some() {
            bail!("only a body that grows seeds others");
        }
        self.form(s.child)?;
        if let Some(end) = s.ends {
            self.form(end)?;
            if end == s.child {
                bail!("a child cannot begin in the form it ends in");
            }
        }
        self.seeding = Some(s);
        Ok(())
    }

    /// Complete a placement's inputs before either drawing it or running its events.
    pub fn parameters(&self, given: &[f32]) -> Result<Vec<f32>> {
        super::check_params(given)?;
        if self.forms.is_empty() {
            return Ok(given.to_vec());
        }
        if given.len() > self.parameters.len() {
            bail!("too many lifecycle parameters");
        }
        self.parameters
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let value = given.get(i).copied().unwrap_or(p.initial);
                if !(p.low..=p.high).contains(&value) || (self.staged && i == 0 && value.fract() != 0.0) {
                    bail!("lifecycle parameter {i} out of range");
                }
                Ok(value)
            })
            .collect()
    }

    pub(crate) fn revision(&self, form: u16) -> Result<u32> {
        if !self.staged {
            return Ok(0);
        }
        self.forms.iter().position(|f| f.id == form).map(|i| i as u32).ok_or_else(|| format_err!("unknown-form {form}"))
    }

    pub(crate) fn form(&self, id: u16) -> Result<&Form> {
        self.forms.iter().find(|f| f.id == id).ok_or_else(|| format_err!("unknown-form {id}"))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Life {
    pub form: u16,
    pub state: Vec<u8>,
    pub last: u64,
    pub stock: u64,
    pub wake_at: Option<u64>,
}

#[derive(Clone, Copy)]
pub enum Event {
    Wake,
    Use(u16),
    Immersion(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Separation {
    Plane = 0,
    Mask = 1,
}

#[derive(Clone, Debug)]
pub(crate) struct Fragment {
    pub index: u16,
    pub anchors: Vec<u16>,
    pub parts: Vec<u16>,
    pub mass_kg: f32,
    pub supported: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Survivor {
    pub index: u16,
    pub life: Life,
}

impl Compiled {
    pub fn definition(&self) -> Result<Definition> {
        if self.module.get_export("describe-forms").is_none() {
            return Ok(Definition::default());
        }
        let mut guest = self.instantiate(1)?;
        let ret = guest.call_life("describe-forms", ())?;
        let d = Bytes(guest.memory.data(&guest.store));
        d.slice(ret, 1, 44)?;
        let (forms, n) = (d.u32(ret)?, d.u32(ret + 4)?);
        let (params, m) = (d.u32(ret + 8)?, d.u32(ret + 12)?);
        if n as usize > MOST_FORMS || m as usize > MOST_PARAMS || (n == 0 && m != 0) {
            bail!("invalid lifecycle declaration size");
        }
        d.slice(forms, n as usize, 28)?;
        d.slice(params, m as usize, 24)?;
        let mut definition = Definition::default();
        for i in 0..n {
            let at = forms + i * 28;
            let id = d.id(at)?;
            let name = d.name(at + 4)?;
            if name.trim().is_empty() || definition.forms.iter().any(|f| f.id == id) {
                bail!("invalid lifecycle form {id}");
            }
            let immersion = d.flag(at + 13)?;
            if d.slice(at + 14, 3, 1)? != [0; 3] {
                bail!("unavailable lifecycle subscription");
            }
            let (base, count) = (d.u32(at + 20)?, d.u32(at + 24)? as usize);
            if count > MOST_PROBES {
                bail!("too many lifecycle probes");
            }
            d.slice(base, count, 20)?;
            let mut probes = Vec::with_capacity(count);
            for j in 0..count as u32 {
                let ptr = base + j * 20;
                let id = d.id(ptr)?;
                let at = [d.f32(ptr + 4)?, d.f32(ptr + 8)?, d.f32(ptr + 12)?];
                if !at.iter().all(|v| v.is_finite()) || crate::math::dot3(at, at) > PROBE_RADIUS * PROBE_RADIUS {
                    bail!("probe {id} outside local radius");
                }
                let fact = Fact::from_number(d.slice(ptr + 16, 1, 1)?[0]).ok_or_else(|| format_err!("unavailable probe {id}"))?;
                probes.push(Probe { id, at, fact, required: d.flag(ptr + 17)? });
            }
            probes.sort_unstable_by_key(|p| p.id);
            if probes.windows(2).any(|w| w[0].id == w[1].id) {
                bail!("duplicate probe id on form {id}");
            }
            // Reserve room for every required reading, then the lowest optional
            // IDs. Validate even the declarations that will be truncated.
            let required = probes.iter().filter(|p| p.required).count();
            // The boolean event refers to one unambiguous point. A missing
            // reading can never stand in for leaving the water.
            if immersion && (count != 1 || required != 1 || probes[0].fact != Fact::Wet) {
                bail!("immersion needs one required wet probe on form {id}");
            }
            let Some(mut left) = MOST_OBSERVATIONS.checked_sub(required) else {
                bail!("too many required probes on form {id}");
            };
            probes.retain(|p| {
                if p.required || left == 0 {
                    return p.required;
                }
                left -= 1;
                true
            });
            definition.forms.push(Form {
                id,
                name,
                use_item: d.flag(at + 12)?,
                immersion,
                truncated: probes.len() < count,
                probes,
            });
        }
        let mut ids = std::collections::BTreeSet::new();
        for i in 0..m {
            let at = params + i * 24;
            let p = Parameter {
                name: d.name(at + 4)?,
                low: d.f32(at + 12)?,
                high: d.f32(at + 16)?,
                initial: d.f32(at + 20)?,
            };
            if !ids.insert(d.id(at)?)
                || d.name(at + 4)?.trim().is_empty()
                || !p.low.is_finite()
                || !p.high.is_finite()
                || !(p.low..=p.high).contains(&p.initial)
            {
                bail!("invalid lifecycle parameter {i}");
            }
            if i == 0 && d.name(at + 4)? == "body revision" {
                if p.low != 0.0 || p.high != (n - 1) as f32 || p.initial != 0.0 || definition.forms.iter().any(|f| f.use_item || f.immersion) {
                    bail!("invalid body revision declaration");
                }
                definition.staged = true;
            }
            definition.parameters.push(p);
        }
        if d.flag(ret + 16)? {
            let lo = [d.f32(ret + 20)?, d.f32(ret + 24)?, d.f32(ret + 28)?];
            let hi = [d.f32(ret + 32)?, d.f32(ret + 36)?, d.f32(ret + 40)?];
            if !lo.iter().chain(&hi).all(|v| v.is_finite()) || (0..3).any(|i| lo[i] > hi[i]) {
                bail!("invalid mature size");
            }
            definition.mature = Some((lo, hi));
        }
        // A body that grows asks for its room. Nothing else has one to ask for.
        if definition.staged != definition.mature.is_some() {
            bail!("a staged body, and only a staged body, declares its mature size");
        }
        guest.finish_life("describe-forms", ret)?;
        Ok(definition)
    }
}

impl crate::compose::CompiledElement {
    /// Stage a new life. The caller supplies the host balance, never the guest.
    pub fn initial(&self, seed: u64, params: &[f32], form: u16, tick: u64, stock: u64, samples: &[Option<Sensed>]) -> Result<Life> {
        let declaration = self.definition.form(form)?;
        let params = self.definition.parameters(params)?;
        let mut guest = self.compiled.instantiate_with(seed, &params)?;
        let (p, n) = guest.life_params(&params)?;
        let (ptr, len, incomplete) = guest.observations(declaration, samples)?;
        let revision = if self.definition.staged { params[0] as u32 } else { 0 };
        let ret = guest.call_life("initial", (seed, p, n, u32::from(form), tick, tick, revision, stock, ptr, len, incomplete))?;
        let life = guest.read_start(ret, tick, stock)?;
        guest.finish_life("initial", ret)?;
        self.validate_life(seed, &params, &life)?;
        if let Some(switch) = self.definition.switch {
            if life.form != switch.lit || stock != SwitchedLight::CAPACITY {
                bail!("invalid initial light");
            }
            switch.check_balance(&life, false)?;
        }
        Ok(life)
    }

    pub fn validate_life(&self, seed: u64, params: &[f32], life: &Life) -> Result<()> {
        self.definition.form(life.form)?;
        if life.state.len() > MOST_STATE || life.wake_at.is_some_and(|t| t <= life.last) {
            bail!("invalid life size or deadline");
        }
        let params = self.definition.parameters(params)?;
        let mut guest = self.compiled.instantiate_with(seed, &params)?;
        let (p, n) = guest.life_params(&params)?;
        if self.definition.staged && params[0] != self.definition.revision(life.form)? as f32 {
            bail!("body revision disagrees with form");
        }
        let s = guest.life_bytes(&life.state, 1)?;
        let ret = guest.call_life("validate-life", (seed, p, n, u32::from(life.form), s, life.state.len() as u32))?;
        Bytes(guest.memory.data(&guest.store)).success(ret, 1)
    }

    /// Do not expose a partial result if an effect is
    /// unsupported, the debit fails or a second, clean guest rejects the bytes.
    pub fn respond(&self, seed: u64, params: &[f32], life: &Life, tick: u64, event: Event, samples: &[Option<Sensed>]) -> Result<Response> {
        self.validate_life(seed, params, life)?;
        let (cause, arg) = match event {
            Event::Wake if life.wake_at.is_some_and(|t| t <= tick) => (0u32, 0u32),
            Event::Use(id) if id != 0 && self.definition.form(life.form)?.use_item => (1, u32::from(id)),
            Event::Immersion(wet) if self.definition.form(life.form)?.immersion && samples == [Some(Sensed::Is(wet))] => (2, u32::from(wet)),
            _ => bail!("unexpected lifecycle event"),
        };
        if tick < life.last {
            bail!("bad-deadline");
        }
        let params = self.definition.parameters(params)?;
        let mut guest = self.compiled.instantiate_with(seed, &params)?;
        let (p, n) = guest.life_params(&params)?;
        let s = guest.life_bytes(&life.state, 1)?;
        let (ptr, len, incomplete) = guest.observations(self.definition.form(life.form)?, samples)?;
        let ret = guest.call_life(
            "respond",
            (
                seed,
                p,
                n,
                u32::from(life.form),
                s,
                life.state.len() as u32,
                cause,
                arg,
                tick,
                life.last,
                self.definition.revision(life.form)?,
                life.stock,
                ptr,
                len,
                incomplete,
            ),
        )?;
        let d = Bytes(guest.memory.data(&guest.store));
        d.success(ret, 8)?;
        d.slice(ret, 1, 72)?;
        let switch = self.definition.switch;
        let revise = d.flag(ret + 48)?;
        if (revise && !self.definition.staged) || d.u32(ret + 56)? != u32::from(switch.is_some()) || (d.u32(ret + 64)? != 0 && self.definition.seeding.is_none()) {
            bail!("unavailable lifecycle effect");
        }
        let spend = d.long(ret + 40)?;
        let stock = life.stock.checked_sub(spend).ok_or_else(|| format_err!("exhausted"))?;
        // Children: a form, a place, what each is given (24 bytes), paid for in full by what is spent.
        let mut births = Vec::new();
        if let Some(seeding) = self.definition.seeding {
            let (ptr, n) = (d.u32(ret + 60)?, d.u32(ret + 64)? as usize);
            if n > MOST_BIRTHS {
                bail!("{n} children at once, at most {MOST_BIRTHS}");
            }
            d.slice(ptr, n, 24)?;
            let mut cost = 0u64;
            for i in 0..n as u32 {
                let row = ptr + 24 * i;
                let birth = Birth { form: d.id(row)?, at: [d.f32(row + 4)?, d.f32(row + 8)?, d.f32(row + 12)?], stock: d.long(row + 16)? };
                let reach = seeding.spread;
                if birth.form != seeding.child || !birth.at.iter().all(|v| v.is_finite() && v.abs() <= reach) || birth.stock > seeding.holds {
                    bail!("a child outside what it declares");
                }
                cost = seeding.costs.checked_add(birth.stock).and_then(|c| c.checked_add(cost)).ok_or_else(|| format_err!("exhausted"))?;
                births.push(birth);
            }
            if cost != spend {
                bail!("its children cost {cost}, and it spends {spend}");
            }
        }
        let next = guest.read_start(ret, tick, stock)?;
        if let Some(switch) = switch {
            // A guest cannot extend the burn time, light another instance or
            // leave a different appearance after a cold open.
            let lit = life.form == switch.lit;
            let pressed = matches!(event, Event::Use(_));
            let cost = if lit { (tick - life.last).min(life.stock) } else { 0 };
            let on = (lit ^ pressed) && stock > 0;
            if matches!(event, Event::Use(id) if u32::from(id) != switch.light.id)
                || (life.stock == 0 && (pressed || !switch.dark_immersion))
                || life.stock > SwitchedLight::CAPACITY
                || life.stock - stock != cost
                || (next.form == switch.lit) != on
            {
                bail!("invalid switch or debit");
            }
            switch.check_balance(&next, false)?;
            let commands = super::read_commands(Bytes(guest.memory.data(&guest.store)), ret + 52)?;
            if !matches!(commands.as_slice(), [Command::SetLight(l)] if *l == switch.output(on)) {
                bail!("light command disagrees with the committed form");
            }
        }
        guest.finish_life("respond", ret)?;
        let mut params = params;
        if revise {
            let revision = self.definition.revision(next.form)?;
            if revision != self.definition.revision(life.form)? + 1 {
                bail!("a revision must advance one form");
            }
            params[0] = revision as f32;
        }
        self.validate_life(seed, &params, &next)?;
        Ok(Response { life: next, births })
    }

    /// The proposed body's shape must also be reproducible by scene(seed, params)
    /// for the ordinary placement, clipping and promotion paths. Of its offers,
    /// only holds to climb by, each running between two of its own anchors.
    pub(crate) fn proposed_body(&self, seed: u64, params: &[f32], life: &Life) -> Result<ProposedBody> {
        let revision = self.definition.revision(life.form)?;
        let mut guest = self.compiled.instantiate_with(seed, params)?;
        let (p, n) = guest.life_params(params)?;
        let s = guest.life_bytes(&life.state, 1)?;
        guest.fuel(|_| super::FUEL_TO_DESCRIBE)?;
        let ret = guest.call_life("describe-body", (seed, p, n, u32::from(life.form), s, life.state.len() as u32, revision))?;
        let d = Bytes(guest.memory.data(&guest.store));
        d.success(ret, 4)?;
        d.slice(ret, 1, 100)?;
        // Result tag, scene (24 bytes), parts, part IDs, anchors, the offers'
        // seats, controls and climbs, then seat, control and climb anchors.
        for len in [32, 40, 56, 64, 80, 88] {
            if d.u32(ret + len)? != 0 {
                bail!("unsupported body parts, seats or controls");
            }
        }
        let anchors = d.anchors(ret + 44)?;
        let offers = super::read_affordances(d, ret + 52)?;
        let ends = d.climb_anchors(ret + 92)?;
        if ends.len() != offers.climbs.len() {
            bail!("each climb needs its two anchors");
        }
        for (c, (low, high)) in offers.climbs.iter().zip(&ends) {
            if low == high || anchors.get(low) != Some(&c.low) || anchors.get(high) != Some(&c.high) {
                bail!("climb `{}` does not run between its anchors", c.name);
            }
        }
        let scene = super::read_scene(d, ret + 4)?;
        guest.finish_life("describe-body", ret)?;
        let ends = ends.into_iter().flat_map(|(low, high)| [low, high]).collect();
        Ok(ProposedBody { scene, anchors, ends, climbs: offers.climbs })
    }

    /// Growth and partition both persist a revision that a fresh instance must
    /// reproduce from the seed and parameters alone.
    pub(crate) fn standalone_body(&self, seed: u64, params: &[f32], life: &Life) -> Result<ProposedBody> {
        use crate::Region;
        let body = self.proposed_body(seed, params, life)?;
        let mut guest = self.compiled.instantiate_with(seed, params)?;
        let offers = crate::Affordances { climbs: body.climbs.clone(), ..Default::default() };
        if body.scene != guest.scene()? || guest.affordances()? != offers || !guest.parts()?.is_empty() || !body.scene.lights.is_empty() {
            bail!("proposed body must reproduce the standalone scene and offers without other effects");
        }
        Ok(body)
    }

    /// Asks a fresh guest to classify the surviving fragments of a physical break (I3).
    /// Returns validated raw survivors; the host still enforces shape preservation, room,
    /// anchor/grip retention, and resource conservation before committing any life.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn partition(
        &self,
        seed: u64,
        params: &[f32],
        life: &Life,
        cut: Separation,
        pieces: &[Fragment],
        tick: u64,
        samples: &[Option<Sensed>],
    ) -> Result<Vec<Survivor>> {
        if self.compiled.module.get_export("partition").is_none() {
            bail!("module does not export partition");
        }
        self.validate_life(seed, params, life)?;
        if tick < life.last {
            bail!("bad-deadline");
        }
        let params = self.definition.parameters(params)?;
        let mut guest = self.compiled.instantiate_with(seed, &params)?;
        let (p, n) = guest.life_params(&params)?;
        let s = guest.life_bytes(&life.state, 1)?;
        let (f_ptr, f_len) = guest.fragments(pieces)?;
        let (o_ptr, o_len, incomplete) = guest.observations(self.definition.form(life.form)?, samples)?;
        let ret = guest.call_life(
            "partition",
            (
                seed,
                p,
                n,
                u32::from(life.form),
                s,
                life.state.len() as u32,
                cut as u32,
                f_ptr,
                f_len,
                tick,
                life.last,
                self.definition.revision(life.form)?,
                life.stock,
                o_ptr,
                o_len,
                incomplete,
            ),
        )?;
        let d = Bytes(guest.memory.data(&guest.store));
        d.success(ret, 4)?;
        d.slice(ret, 1, 12)?;
        let ptr = d.u32(ret + 4)?;
        let count = d.u32(ret + 8)? as usize;
        if count > pieces.len() {
            bail!("partition returned more survivors than fragments");
        }
        d.slice(ptr, count, 48)?;
        let mut seen = std::collections::BTreeSet::new();
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let row = ptr + 48 * i as u32;
            let index = u16::from_le_bytes(d.slice(row, 2, 1)?.try_into().unwrap());
            if usize::from(index) >= pieces.len() || !seen.insert(index) {
                bail!("invalid or duplicate survivor index {index}");
            }
            let form = d.id(row + 8)?;
            let state_ptr = d.u32(row + 12)?;
            let state_len = d.u32(row + 16)? as usize;
            if state_len > MOST_STATE {
                bail!("survivor state exceeds {MOST_STATE} bytes");
            }
            let state = d.slice(state_ptr, state_len, 1)?.to_vec();
            let wake_at = d.flag(row + 24)?.then(|| d.long(row + 32)).transpose()?;
            let stock = d.long(row + 40)?;
            if wake_at.is_some_and(|at| at <= tick) {
                bail!("bad-deadline");
            }
            out.push(Survivor {
                index,
                life: Life { form, state, last: tick, stock, wake_at },
            });
        }
        guest.finish_life("partition", ret)?;
        Ok(out)
    }
}

/// A body a lifecycle guest proposed, checked: its shape, its anchors and the
/// holds it offers to climb by, each found to run between two of those anchors.
/// An anchor that ends a hold is no place to mount anything.
pub(crate) struct ProposedBody {
    pub scene: Scene,
    pub anchors: Anchors,
    pub ends: std::collections::BTreeSet<u16>,
    pub climbs: Vec<crate::ClimbOffer>,
}

/// Per-thread diagnostics for a measured interval. Includes both validation
/// calls, guest allocation and cleanup, and the actual area/element queries
/// (a point on a seam may be queried more than once). Never simulation input.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Work {
    pub lifecycle_fuel: u64,
    pub sample_fuel: u64,
    pub sample_points: u64,
}

thread_local! {
    static WORK: std::cell::Cell<Option<Work>> = const { std::cell::Cell::new(None) };
}

/// Count only the calls made on this thread while `run` is executing.
pub fn measure<T>(run: impl FnOnce() -> T) -> (T, Work) {
    struct Reset(Option<Work>);
    impl Drop for Reset {
        fn drop(&mut self) {
            WORK.set(self.0);
        }
    }
    let _reset = Reset(WORK.replace(Some(Work::default())));
    (run(), WORK.get().unwrap())
}

impl Wasm {
    pub(super) fn record_batch(&self, count: usize) {
        if let Some(mut work) = WORK.get() {
            work.sample_points += count as u64;
            if let Some(per) = self.fuel_per_sample {
                let budget = super::FUEL_PER_CALL + per * count as u64;
                work.sample_fuel += budget.saturating_sub(self.store.get_fuel().unwrap_or(0));
            }
            WORK.set(Some(work));
        }
    }

    fn record_life(&self, budget: u64) {
        if let Some(mut work) = WORK.get() && self.fuel_per_sample.is_some() {
            work.lifecycle_fuel += budget.saturating_sub(self.store.get_fuel().unwrap_or(0));
            WORK.set(Some(work));
        }
    }

    fn call_life<P: wasmtime::WasmParams>(&mut self, name: &str, args: P) -> Result<u32> {
        let f = self.instance.get_typed_func::<P, u32>(&mut self.store, name)?;
        let result = f.call(&mut self.store, args);
        self.record_life(match name {
            "describe-forms" => super::FUEL_PER_CALL,
            "describe-body" => super::FUEL_TO_DESCRIBE,
            _ => FUEL_PER_TICK,
        });
        result
    }

    fn finish_life(&mut self, name: &str, ret: u32) -> Result<()> {
        let post = self.instance.get_typed_func::<u32, ()>(&mut self.store, &format!("cabi_post_{name}"))?;
        let before = WORK.get().map(|_| self.store.get_fuel().unwrap_or(0));
        let result = post.call(&mut self.store, ret);
        if let Some(before) = before {
            self.record_life(before);
        }
        result
    }

    fn life_params(&mut self, params: &[f32]) -> Result<(u32, u32)> {
        self.fuel(|_| FUEL_PER_TICK)?;
        let bytes: Vec<_> = params.iter().flat_map(|x| x.to_le_bytes()).collect();
        Ok((self.life_bytes(&bytes, 4)?, params.len() as u32))
    }

    /// Canonical list<fragment>: 28 bytes per entry, align 4.
    fn fragments(&mut self, pieces: &[Fragment]) -> Result<(u32, u32)> {
        let mut table = Vec::with_capacity(pieces.len() * 28);
        for f in pieces {
            let a_bytes: Vec<u8> = f.anchors.iter().flat_map(|id| id.to_le_bytes()).collect();
            let a_ptr = self.life_bytes(&a_bytes, 2)?;
            let p_bytes: Vec<u8> = f.parts.iter().flat_map(|id| id.to_le_bytes()).collect();
            let p_ptr = self.life_bytes(&p_bytes, 2)?;
            let mut row = [0u8; 28];
            row[0..2].copy_from_slice(&f.index.to_le_bytes());
            row[4..8].copy_from_slice(&a_ptr.to_le_bytes());
            row[8..12].copy_from_slice(&(f.anchors.len() as u32).to_le_bytes());
            row[12..16].copy_from_slice(&p_ptr.to_le_bytes());
            row[16..20].copy_from_slice(&(f.parts.len() as u32).to_le_bytes());
            row[20..24].copy_from_slice(&f.mass_kg.to_le_bytes());
            row[24] = u8::from(f.supported);
            table.extend_from_slice(&row);
        }
        let ptr = self.life_bytes(&table, 4)?;
        Ok((ptr, pieces.len() as u32))
    }

    /// Canonical list<observation>, 12 bytes each: its id, an option of a bool (its tag and it), an
    /// option of a number (its tag, then 4 bytes on, it).
    fn observations(&mut self, form: &Form, samples: &[Option<Sensed>]) -> Result<(u32, u32, u32)> {
        if samples.len() != form.probes.len() {
            bail!("wrong number of observations");
        }
        let mut bytes = [0; MOST_OBSERVATIONS * 12];
        let mut incomplete = form.truncated;
        for ((probe, sample), row) in form.probes.iter().zip(samples).zip(bytes.as_chunks_mut::<12>().0) {
            row[..2].copy_from_slice(&probe.id.to_le_bytes());
            match sample {
                Some(Sensed::Is(yes)) if !probe.fact.is_measured() => row[2..4].copy_from_slice(&[1, u8::from(*yes)]),
                Some(Sensed::Much(x)) if probe.fact.is_measured() && x.is_finite() => {
                    row[4] = 1;
                    row[8..].copy_from_slice(&x.to_le_bytes());
                }
                Some(_) => bail!("probe {} was answered otherwise than it asks", probe.id),
                None if probe.required && probe.fact == Fact::Occupied => bail!("required occupancy probe {} unavailable", probe.id),
                None if probe.required && probe.fact == Fact::Wet => bail!("required water probe {} unavailable", probe.id),
                None if probe.required => bail!("required {} probe {} unavailable", probe.fact.name(), probe.id),
                None => incomplete = true,
            }
        }
        let ptr = self.life_bytes(&bytes[..samples.len() * 12], 4)?;
        Ok((ptr, samples.len() as u32, u32::from(incomplete)))
    }

    fn life_bytes(&mut self, bytes: &[u8], align: u32) -> Result<u32> {
        if bytes.is_empty() {
            return Ok(align);
        }
        let at = self.realloc.call(&mut self.store, (0, 0, align, bytes.len() as u32))?;
        if at == 0 || !at.is_multiple_of(align) {
            bail!("invalid lifecycle allocation");
        }
        self.memory.write(&mut self.store, at as usize, bytes)?;
        Ok(at)
    }

    fn read_start(&self, ret: u32, tick: u64, stock: u64) -> Result<Life> {
        let d = Bytes(self.memory.data(&self.store));
        d.success(ret, 8)?;
        d.slice(ret, 1, 40)?;
        let len = d.u32(ret + 16)? as usize;
        if len > MOST_STATE {
            bail!("lifecycle state exceeds {MOST_STATE} bytes");
        }
        let form = d.id(ret + 8)?;
        let state = d.slice(d.u32(ret + 12)?, len, 1)?.to_vec();
        let wake_at = d.flag(ret + 24)?.then(|| d.long(ret + 32)).transpose()?;
        Ok(Life {
            form,
            state,
            last: tick,
            stock,
            wake_at,
        })
    }
}

impl Bytes<'_> {
    fn anchors(&self, at: u32) -> Result<Anchors> {
        let n = self.u32(at + 4)? as usize;
        if n > MOST_ANCHORS {
            bail!("more than {MOST_ANCHORS} anchors");
        }
        let mut anchors = Anchors::new();
        if n > 0 {
            let ptr = self.u32(at)?;
            self.slice(ptr, n, 20)?;
            for i in 0..n {
                let row = ptr + 20 * i as u32;
                let id = self.id(row)?;
                let p = [self.f32(row + 4)?, self.f32(row + 8)?, self.f32(row + 12)?];
                if self.flag(row + 16)? || !p.iter().all(|v| v.abs() <= PROBE_RADIUS) || anchors.insert(id, p).is_some() {
                    bail!("invalid body anchor");
                }
            }
        }
        Ok(anchors)
    }

    fn climb_anchors(&self, at: u32) -> Result<Vec<(u16, u16)>> {
        let n = self.u32(at + 4)? as usize;
        if n > crate::Affordances::MOST_CLIMBS {
            bail!("more than {} climbs", crate::Affordances::MOST_CLIMBS);
        }
        // A pair of u16 is aligned to two, not four.
        let ptr = self.u32(at)?;
        if !ptr.is_multiple_of(2) {
            bail!("climb anchors out of line");
        }
        self.slice(ptr, 4 * n, 1)?;
        (0..n as u32).map(|i| Ok((self.id(ptr + 4 * i)?, self.id(ptr + 4 * i + 2)?))).collect()
    }

    fn id(&self, at: u32) -> Result<u16> {
        let id = u16::from_le_bytes(self.slice(at, 2, 1)?.try_into().unwrap());
        if id == 0 {
            bail!("zero lifecycle id");
        }
        Ok(id)
    }

    fn flag(&self, at: u32) -> Result<bool> {
        match self.slice(at, 1, 1)?[0] {
            0 => Ok(false),
            1 => Ok(true),
            _ => bail!("invalid lifecycle tag"),
        }
    }

    fn long(&self, at: u32) -> Result<u64> {
        Ok(u64::from_le_bytes(self.slice(at, 1, 8)?.try_into().unwrap()))
    }

    fn success(&self, ret: u32, offset: u32) -> Result<()> {
        if self.flag(ret)? {
            let code = self.slice(ret + offset, 1, 1)?[0];
            let failures = [
                "unknown-form",
                "bad-state",
                "bad-reference",
                "unavailable",
                "bad-deadline",
                "exhausted",
                "occupied",
                "forbidden",
                "over-budget",
                "trapped",
            ];
            // A player reads what they can do something about, its author the code.
            match *failures.get(code as usize).unwrap_or(&"invalid failure code") {
                "occupied" => bail!("something is in its way (occupied)"),
                "unavailable" => bail!("it cannot tell what is about it (unavailable)"),
                "exhausted" => bail!("it has used up what it had (exhausted)"),
                "forbidden" => bail!("it may not do that here (forbidden)"),
                code => bail!("its module refused: {code}"),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchor_rows_are_bounded_and_keyed_by_nonzero_id() {
        let mut data = [0u8; 48];
        data[0] = 8;
        data[4] = 2;
        data[8] = 9;
        data[28] = 3;
        data[32..36].copy_from_slice(&0.25f32.to_le_bytes());
        let points = Bytes(&data).anchors(0).unwrap();
        assert_eq!(points[&3], [0.25, 0.0, 0.0]);
        assert_eq!(points[&9], [0.0; 3]);
        for (byte, value) in [(0, 12), (4, 65), (8, 0), (8, 3), (24, 1), (44, 2)] {
            let mut bad = data;
            bad[byte] = value;
            assert!(Bytes(&bad).anchors(0).is_err());
        }
        for x in [f32::NAN, f32::INFINITY, -4.01] {
            data[32..36].copy_from_slice(&x.to_le_bytes());
            assert!(Bytes(&data).anchors(0).is_err());
        }
    }
}
