//! Energy rule for the I0 trace. No scene or switch geometry in this ABI test.
use plateau_sdk::{Element, element, life::*};

struct Lamp;
impl Element for Lamp {
    fn new(_: u64) -> Self { Self }
    fn name(&self) -> &str { "Charge test" }
    fn lifecycle(&self) -> Option<&dyn Lifecycle> { Some(self) }
}

fn start(tick: u64, on: bool, left: u64) -> Result<Start, Failure> {
    let wake_at = if on {
        Some(tick.checked_add(60.min(left)).ok_or(Failure::BadDeadline)?)
    } else {
        None
    };
    let value = Life { form_id: if on { 2 } else { 1 }, state: counter(1, (300 - left) as u16) };
    Ok(Start { value, wake_at })
}

impl Lifecycle for Lamp {
    fn describe_forms(&self) -> Definition {
        let form = |id, name: &str| Form {
            id, name: name.into(), events: Subscriptions { use_item: true, ..Default::default() }, probes: vec![],
        };
        Definition { forms: vec![form(2, "lit"), form(1, "off")], parameters: vec![] }
    }

    fn initial(&self, _: DefinitionInput, form: u16, now: Context) -> Result<Start, Failure> {
        if now.stock != 300 {
            return Err(Failure::BadState);
        }
        start(now.tick, form == 2, now.stock)
    }

    fn validate_life(&self, _: DefinitionInput, current: Life) -> Result<(), Failure> {
        match (current.form_id, read_counter(1, &current.state)?) {
            (1, 0..=300) | (2, 0..=299) => Ok(()),
            _ => Err(Failure::BadState),
        }
    }

    fn respond(&self, _: DefinitionInput, current: Life, event: Cause, now: Context) -> Result<Proposal, Failure> {
        let lit = current.form_id == 2;
        let pressed = match event {
            Cause::UseItem(1) => true,
            Cause::Wake if lit => false,
            _ => return Err(Failure::BadReference),
        };
        if u64::from(read_counter(1, &current.state)?) + now.stock != 300 {
            return Err(Failure::BadState);
        }
        if !lit && now.stock == 0 {
            return Err(Failure::Exhausted);
        }
        let spend = if lit { (now.tick - now.last_commit).min(now.stock) } else { 0 };
        let left = now.stock - spend;
        let next = start(now.tick, (lit ^ pressed) && left > 0, left)?;
        Ok(Proposal { next, spend, revise_body: false, commands: vec![], births: vec![] })
    }
}
element!(Lamp);
