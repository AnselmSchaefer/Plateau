//! Canonical ABI for durable element events. A guest is discarded after one call,
//! including on success. No script memory, allocator or mutable globals survive.
use super::{Bytes, Compiled, FUEL_PER_TICK, MOST_PARAMS, Wasm};
use crate::{Command, Light, Result, Scene};
use wasmtime::{bail, format_err};

pub const MOST_STATE: usize = 4096;
const MOST_FORMS: usize = 32;

#[derive(Debug)]
pub struct Form {
    pub id: u16,
    pub name: String,
    pub use_item: bool,
}

#[derive(Debug)]
struct Parameter {
    low: f32,
    high: f32,
    initial: f32,
}

#[derive(Default, Debug)]
pub struct Definition {
    pub forms: Vec<Form>,
    parameters: Vec<Parameter>,
    pub(crate) switch: Option<SwitchedLight>,
}

/// I1's fixed-body use binding. The light and the switch share a local ID.
/// The first form emits the declared light, the second is dark.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SwitchedLight {
    pub light: Light,
    pub lit: u16,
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
        if (!retrying && life.wake_at != due) || (retrying && !lit) {
            bail!("invalid light deadline");
        }
        Ok(())
    }
}

impl Definition {
    pub(crate) fn bind_switch(&mut self, scene: &Scene) -> Result<()> {
        if !self.forms.iter().any(|f| f.use_item) {
            return Ok(());
        }
        let [light] = scene.lights.as_slice() else {
            bail!("use-item needs one fixed light")
        };
        if self.forms.len() != 2
            || !self.forms.iter().all(|f| f.use_item)
            || light.id == 0
            || light.id > u16::MAX as u32
            || light.intensity <= 0.0
        {
            bail!("invalid switched light declaration");
        }
        let switch = SwitchedLight {
            light: *light,
            lit: self.forms[0].id,
        };
        switch.check_scene(scene)?;
        self.switch = Some(switch);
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
                if !(p.low..=p.high).contains(&value) {
                    bail!("lifecycle parameter {i} out of range");
                }
                Ok(value)
            })
            .collect()
    }

    fn form(&self, id: u16) -> Result<&Form> {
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
}

impl Compiled {
    pub fn definition(&self) -> Result<Definition> {
        if self.module.get_export("describe-forms").is_none() {
            return Ok(Definition::default());
        }
        let mut guest = self.instantiate(1)?;
        let ret = guest.call_life("describe-forms", ())?;
        let d = Bytes(guest.memory.data(&guest.store));
        d.slice(ret, 1, 16)?;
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
            // Until the world can supply each observation and event, refuse the
            // declaration rather than silently treating missing input as false.
            if d.slice(at + 13, 4, 1)? != [0; 4] || d.u32(at + 24)? != 0 {
                bail!("unavailable lifecycle observation or subscription");
            }
            definition.forms.push(Form {
                id,
                name,
                use_item: d.flag(at + 12)?,
            });
        }
        let mut ids = std::collections::BTreeSet::new();
        for i in 0..m {
            let at = params + i * 24;
            let p = Parameter {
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
            definition.parameters.push(p);
        }
        guest.finish_life("describe-forms", ret)?;
        Ok(definition)
    }
}

impl crate::compose::CompiledElement {
    /// Stage a new life. The caller supplies the host balance, never the guest.
    pub fn initial(&self, seed: u64, params: &[f32], form: u16, tick: u64, stock: u64) -> Result<Life> {
        self.definition.form(form)?;
        let params = self.definition.parameters(params)?;
        let mut guest = self.compiled.instantiate_with(seed, &params)?;
        let (p, n) = guest.life_params(&params)?;
        let ret = guest.call_life("initial", (seed, p, n, u32::from(form), tick, tick, 0u32, stock, 2u32, 0u32, 0u32))?;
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
        let s = guest.life_bytes(&life.state, 1)?;
        let ret = guest.call_life("validate-life", (seed, p, n, u32::from(life.form), s, life.state.len() as u32))?;
        Bytes(guest.memory.data(&guest.store)).success(ret, 1)
    }

    /// Do not expose a partial result if an effect is
    /// unsupported, the debit fails or a second, clean guest rejects the bytes.
    pub fn respond(&self, seed: u64, params: &[f32], life: &Life, tick: u64, event: Event) -> Result<Life> {
        self.validate_life(seed, params, life)?;
        let (cause, arg) = match event {
            Event::Wake if life.wake_at.is_some_and(|t| t <= tick) => (0u32, 0u32),
            Event::Use(id) if id != 0 && self.definition.form(life.form)?.use_item => (1, u32::from(id)),
            _ => bail!("unexpected lifecycle event"),
        };
        if tick < life.last {
            bail!("bad-deadline");
        }
        let params = self.definition.parameters(params)?;
        let mut guest = self.compiled.instantiate_with(seed, &params)?;
        let (p, n) = guest.life_params(&params)?;
        let s = guest.life_bytes(&life.state, 1)?;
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
                0u32,
                life.stock,
                2u32,
                0u32,
                0u32,
            ),
        )?;
        let d = Bytes(guest.memory.data(&guest.store));
        d.success(ret, 8)?;
        d.slice(ret, 1, 72)?;
        let switch = self.definition.switch;
        if d.flag(ret + 48)? || d.u32(ret + 56)? != u32::from(switch.is_some()) || d.u32(ret + 64)? != 0 {
            bail!("unavailable lifecycle effect");
        }
        let stock = life.stock.checked_sub(d.long(ret + 40)?).ok_or_else(|| format_err!("exhausted"))?;
        let next = guest.read_start(ret, tick, stock)?;
        if let Some(switch) = switch {
            // A guest cannot extend the burn time, light another instance or
            // leave a different appearance after a cold open.
            let lit = life.form == switch.lit;
            let pressed = matches!(event, Event::Use(_));
            let cost = if lit { (tick - life.last).min(life.stock) } else { 0 };
            let on = (lit ^ pressed) && stock > 0;
            if matches!(event, Event::Use(id) if u32::from(id) != switch.light.id)
                || life.stock == 0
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
        self.validate_life(seed, &params, &next)?;
        Ok(next)
    }
}

impl Wasm {
    fn call_life<P: wasmtime::WasmParams>(&mut self, name: &str, args: P) -> Result<u32> {
        let f = self.instance.get_typed_func::<P, u32>(&mut self.store, name)?;
        Ok(f.call(&mut self.store, args)?)
    }

    fn finish_life(&mut self, name: &str, ret: u32) -> Result<()> {
        let post = self.instance.get_typed_func::<u32, ()>(&mut self.store, &format!("cabi_post_{name}"))?;
        Ok(post.call(&mut self.store, ret)?)
    }

    fn life_params(&mut self, params: &[f32]) -> Result<(u32, u32)> {
        self.fuel(|_| FUEL_PER_TICK)?;
        let bytes: Vec<_> = params.iter().flat_map(|x| x.to_le_bytes()).collect();
        Ok((self.life_bytes(&bytes, 4)?, params.len() as u32))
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
            bail!("lifecycle refused: {}", failures.get(code as usize).unwrap_or(&"invalid failure code"));
        }
        Ok(())
    }
}
