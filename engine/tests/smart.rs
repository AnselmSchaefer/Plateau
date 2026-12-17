//! I0 reference model and the corresponding I1 sandboxed lamp transitions.
use serde::{Deserialize, Serialize};
use wit_parser::{Resolve, WorldItem};

#[test]
fn the_draft_resolves_against_the_current_region_types() {
    let mut resolve = Resolve::default();
    let region = resolve.push_str("region.wit", include_str!("../../sdk/wit/region.wit")).unwrap();
    let draft = resolve.push_str("lifecycle.wit", include_str!("corpus/smart/lifecycle.wit")).unwrap();
    let review = &resolve.worlds[resolve.packages[draft].worlds["review"]];
    for item in review.imports.values() {
        let WorldItem::Interface { id, .. } = item else { panic!("unexpected host import") };
        assert_eq!(*id, resolve.packages[region].interfaces["types"]);
        assert!(resolve.interfaces[*id].functions.is_empty());
    }
    let interface = resolve.packages[draft].interfaces["lifecycle"];
    assert!(review.exports.values().any(|item| matches!(item, WorldItem::Interface { id, .. } if *id == interface)));
    let names = resolve.interfaces[interface].functions.keys().map(String::as_str).collect::<Vec<_>>();
    assert_eq!(names, ["describe-forms", "initial", "describe-body", "respond", "partition"]);
}

const SECOND: u64 = 60;
const RESTART: &str = include_str!("corpus/smart/restart.json");
const TRACE: &str = include_str!("corpus/smart/transitions.json");

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Life {
    id: u32,
    example: String,
    form: u16,
    state: Vec<u8>,
    stock: u64,
    revision: u32,
    last: u64,
    generation: u64,
    wake: Option<(u64, u64)>, // absolute deadline, insertion sequence
    refusal: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    tick: u64,
    wet: bool,
    occupied: bool,
    next_sequence: u64,
    lives: Vec<Life>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Step {
    tick: u64,
    occupied: Option<bool>,
    press: Option<u32>,
    delivered: Vec<Life>,
}

#[derive(Clone)]
struct Proposal {
    form: u16,
    state: Vec<u8>,
    spend: u64,
    revise: bool,
    wake_at: Option<u64>,
}

type Checked<T> = Result<T, &'static str>;

// The two example schemas both use a version byte and a little-endian u16.
// Only the author knows what the number means.
fn encode(value: u16) -> Vec<u8> {
    let [lo, hi] = value.to_le_bytes();
    vec![1, lo, hi]
}

fn decode(example: &str, form: u16, bytes: &[u8]) -> Checked<u16> {
    if bytes.len() > 4096 {
        return Err("over-budget");
    }
    let &[1, lo, hi] = bytes else { return Err("bad-state") };
    let value = u16::from_le_bytes([lo, hi]);
    match (example, form) {
        ("oak", 1..=3) if value == [0, 250, 3000][usize::from(form - 1)] => Ok(value),
        ("lamp", 1..=2) if value <= 300 => Ok(value),
        ("oak", 1..=3) | ("lamp", 1..=2) => Err("bad-state"),
        _ => Err("unknown-form"),
    }
}

// These are fixture-specific invariants. The host owns the stock. In the
// draft ABI the SDK validates the author's schema, and the engine checks the
// resource cost of the requested effects independently of those bytes.
fn validate(example: &str, form: u16, bytes: &[u8], stock: u64, scheduled: bool) -> Checked<()> {
    let value = decode(example, form, bytes)?;
    let valid = match example {
        "oak" => stock == u64::from(3 - form) && scheduled == (form != 3),
        "lamp" => stock == u64::from(300 - value) && scheduled == (form == 2) && (!scheduled || stock > 0),
        _ => false,
    };
    valid.then_some(()).ok_or("bad-state")
}

// Stand-ins for the two pure guest responses. Occupancy is deliberately
// checked later by the host, even if a guest never asked to observe it.
fn respond(life: &Life, now: u64, wet: bool, pressed: bool) -> Checked<Proposal> {
    let value = decode(&life.example, life.form, &life.state)?;
    let later = |delay| now.checked_add(delay).map(Some).ok_or("bad-deadline");
    match life.example.as_str() {
        "oak" if !pressed && life.form < 3 => {
            let form = life.form + u16::from(wet);
            let height = [0, 250, 3000][usize::from(form - 1)];
            let wake_at = if form == 3 { None } else { later(SECOND)? };
            Ok(Proposal { form, state: encode(height), spend: u64::from(wet), revise: wet, wake_at })
        }
        "lamp" => {
            let lit = life.form == 2;
            let elapsed = now.checked_sub(life.last).ok_or("bad-deadline")?;
            let spend = if lit { elapsed.min(life.stock) } else { 0 };
            let left = life.stock - spend;
            if pressed && !lit && left == 0 {
                return Err("exhausted");
            }
            let on = (lit ^ pressed) && left > 0;
            let wake_at = if on { later(SECOND.min(left))? } else { None };
            let burned = u16::try_from(u64::from(value) + spend).map_err(|_| "bad-state")?;
            Ok(Proposal { form: if on { 2 } else { 1 }, state: encode(burned), spend, revise: false, wake_at })
        }
        _ => Err("bad-reference"),
    }
}

impl Snapshot {
    // At tick zero both definitions request a one-second wake. The lamp's
    // request is scheduled first, even though its placement ID sorts second.
    fn placed() -> Self {
        let start = |id, name: &str, form, stock, sequence| Life {
            id,
            example: name.into(),
            form,
            state: encode(0),
            stock,
            revision: 0,
            last: 0,
            generation: 1,
            wake: Some((SECOND, sequence)),
            refusal: None,
        };
        let lives = vec![start(10, "oak", 1, 2, 2), start(20, "lamp", 2, 300, 1)];
        Self { tick: 0, wet: true, occupied: false, next_sequence: 3, lives }
    }

    // Only the two example schemas, with no deferred work. Validate before
    // accepting a cold image, including the host's half of each record.
    fn restore(bytes: &[u8]) -> Checked<Self> {
        let image: Self = serde_json::from_slice(bytes).map_err(|_| "bad-state")?;
        let mut ids = std::collections::BTreeSet::new();
        let mut sequences = std::collections::BTreeSet::new();
        for l in &image.lives {
            if l.id == 0 || !ids.insert(l.id) || l.generation == 0 {
                return Err("bad-reference");
            }
            if l.last > image.tick {
                return Err("bad-deadline");
            }
            if let Some((at, seq)) = l.wake
                && (at <= image.tick || seq == 0 || seq >= image.next_sequence || !sequences.insert(seq))
            {
                return Err("bad-deadline");
            }
            let blocked = match l.refusal.as_deref() {
                None => false,
                Some("occupied") if l.example == "oak" && l.form < 3 => true,
                _ => return Err("bad-state"),
            };
            // A parked oak still wants a wake, but has used its one retry.
            validate(&l.example, l.form, &l.state, l.stock, l.wake.is_some() || blocked)?;
        }
        Ok(image)
    }

    fn commit(&mut self, i: usize, p: Proposal) -> Checked<()> {
        let mut next = self.lives[i].clone();
        if p.wake_at.is_some_and(|at| at <= self.tick) {
            return Err("bad-deadline");
        }
        let stock = next.stock.checked_sub(p.spend).ok_or("exhausted")?;
        validate(&next.example, p.form, &p.state, stock, p.wake_at.is_some())?;
        let body_changes = next.example == "oak" && next.form != p.form;
        if body_changes != p.revise {
            return Err("bad-state");
        }
        let deadline = if p.revise && self.occupied {
            // Only the refusal and the host's replacement wake survive rejection.
            if next.refusal.is_some() {
                None
            } else {
                next.refusal = Some("occupied".into());
                Some(self.tick.checked_add(SECOND).ok_or("bad-deadline")?)
            }
        } else {
            next.form = p.form;
            next.state = p.state;
            next.stock = stock;
            next.last = self.tick;
            next.revision = next.revision.checked_add(u32::from(p.revise)).ok_or("over-budget")?;
            next.refusal = None;
            p.wake_at
        };
        next.generation = next.generation.checked_add(1).ok_or("over-budget")?;
        next.wake = deadline.map(|at| (at, self.next_sequence));
        let sequence = self.next_sequence.checked_add(u64::from(deadline.is_some())).ok_or("over-budget")?;
        self.lives[i] = next;
        self.next_sequence = sequence;
        Ok(())
    }

    fn deliver(&mut self, i: usize, pressed: bool) -> Checked<Life> {
        let proposal = respond(&self.lives[i], self.tick, self.wet, pressed)?;
        self.commit(i, proposal)?;
        Ok(self.lives[i].clone())
    }

    // One authoritative tick. Deliberately scan two rows rather than modelling
    // the production queue. Replacement makes a cancelled entry unreachable.
    fn step(&mut self, press: Option<u32>) -> Vec<Life> {
        self.tick += 1;
        let mut delivered = Vec::new();
        if let Some(id) = press {
            let i = self.lives.iter().position(|l| l.id == id).unwrap();
            delivered.push(self.deliver(i, true).unwrap());
        }
        let mut due = Vec::new();
        for (i, life) in self.lives.iter().enumerate() {
            if let Some((at, seq)) = life.wake && at <= self.tick {
                due.push((at, life.id, seq, i));
            }
        }
        due.sort_unstable();
        for (_, _, _, i) in due {
            delivered.push(self.deliver(i, false).unwrap());
        }
        delivered
    }
}

fn restart() -> Snapshot {
    Snapshot::restore(RESTART.as_bytes()).unwrap()
}

#[test]
fn a_cold_oak_and_lamp_agree_at_every_event() {
    assert_eq!(plateau_engine::live::TICK_HZ, SECOND as f32);
    let steps: Vec<Step> = serde_json::from_str(TRACE).unwrap();
    let mut warm = Snapshot::placed();
    for _ in 1..SECOND {
        assert!(warm.step(None).is_empty());
    }
    let mut cold = restart();
    assert_eq!(warm, cold);
    cold.lives.reverse(); // Arrival order must not decide ties.
    for step in steps {
        assert!(step.tick > warm.tick);
        while warm.tick < step.tick {
            let event = warm.tick + 1 == step.tick;
            let press = if event { step.press } else { None };
            let expected = if event { step.delivered.as_slice() } else { &[] };
            if event && let Some(occupied) = step.occupied {
                warm.occupied = occupied;
                cold.occupied = occupied;
            }
            assert_eq!(warm.step(press), expected, "warm tick {}", warm.tick);
            assert_eq!(cold.step(press), expected, "cold tick {}", cold.tick);
        }
        cold = Snapshot::restore(&serde_json::to_vec(&cold).unwrap()).unwrap();
        cold.lives.sort_by_key(|life| life.id);
        assert_eq!(cold, warm);
    }
    assert_eq!(warm.tick, 600);
    assert!(warm.lives.iter().all(|l| l.wake.is_none() && l.stock == 0));
    assert_eq!(cold.deliver(1, true), Err("exhausted"));
    assert_eq!(cold, warm);
}

#[test]
fn a_press_at_the_deadline_cancels_the_wake_and_a_dry_seed_waits() {
    let mut world = restart();
    world.wet = false;
    let events = world.step(Some(20));
    assert_eq!(events.iter().map(|l| l.id).collect::<Vec<_>>(), [20, 10]);
    let lamp = &events[0];
    assert_eq!((lamp.form, lamp.stock, lamp.wake), (1, 240, None));
    let oak = &events[1];
    assert_eq!((oak.form, oak.stock, oak.revision, oak.wake), (1, 2, 0, Some((120, 3))));
    for _ in 0..SECOND {
        world.step(None);
    }
    assert_eq!(world.lives[1], *lamp);
}

#[test]
fn invalid_proposals_leave_the_life_and_its_schedule_untouched() {
    let before = restart();
    let good = respond(&before.lives[0], before.tick, true, false).unwrap();
    for (proposal, reason) in [
        (Proposal { form: 0, ..good.clone() }, "unknown-form"),
        (Proposal { state: vec![2, 250, 0], ..good.clone() }, "bad-state"),
        (Proposal { state: vec![1, 0, 250], ..good.clone() }, "bad-state"),
        (Proposal { state: vec![1, 250, 0, 0], ..good.clone() }, "bad-state"),
        (Proposal { state: vec![0; 4097], ..good.clone() }, "over-budget"),
        (Proposal { spend: 0, ..good.clone() }, "bad-state"),
        (Proposal { revise: false, ..good.clone() }, "bad-state"),
        (Proposal { spend: 3, ..good.clone() }, "exhausted"),
        (Proposal { wake_at: Some(before.tick), ..good }, "bad-deadline"),
    ] {
        let mut world = before.clone();
        assert_eq!(world.commit(0, proposal), Err(reason));
        assert_eq!(world, before);
    }
}

#[test]
fn a_cold_image_cannot_duplicate_a_wake_or_refill_a_lamp() {
    let bad = |image: &Snapshot| Snapshot::restore(&serde_json::to_vec(image).unwrap()).unwrap_err();
    let mut image = restart();
    image.lives[1].wake = image.lives[0].wake;
    assert_eq!(bad(&image), "bad-deadline");
    let mut image = restart();
    image.lives[1].id = image.lives[0].id;
    assert_eq!(bad(&image), "bad-reference");
    let mut image = restart();
    image.step(None);
    image.lives[1].stock = 300;
    assert_eq!(bad(&image), "bad-state");
}

#[test]
fn restarting_does_not_grant_another_growth_retry() {
    let mut image = restart();
    image.occupied = true;
    image.step(None);
    assert_eq!(image.lives[0].wake, Some((120, 3)));
    let mut world = Snapshot::restore(&serde_json::to_vec(&image).unwrap()).unwrap();
    for _ in 0..SECOND {
        world.step(None);
    }
    let parked = &world.lives[0];
    assert_eq!((parked.form, parked.stock, parked.revision, parked.last), (1, 2, 0, 0));
    assert_eq!(parked.refusal.as_deref(), Some("occupied"));
    assert_eq!(parked.wake, None);
    let mut again = Snapshot::restore(&serde_json::to_vec(&world).unwrap()).unwrap();
    for _ in 0..SECOND {
        again.step(None);
    }
    assert_eq!(again.lives[0], *parked);
    assert_eq!(again.lives[1].stock, 120);
}

mod guest;

#[test]
fn the_sandboxed_lamp_matches_every_charge_and_switch_in_the_trace() {
    use plateau_engine::{Limits, compose::CompiledElement, wasm::life::Event};
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("lamp");
    guest::build_element(&root, "lamp", include_str!("corpus/smart/lamp.rs"));
    let bytes = std::fs::read(root.join("elements/modules/lamp.wasm")).unwrap();
    let lamp = CompiledElement::load("lamp", &bytes, Limits::default()).unwrap();
    let initial = lamp.initial(1, &[], 2, 0, 300).unwrap();
    let off = lamp.respond(1, &[], &initial, 60, Event::Use(1)).unwrap();
    assert_eq!((off.form, off.stock, off.wake_at), (1, 240, None));
    assert!(lamp.respond(1, &[], &off, 60, Event::Wake).is_err());
    let mut life = initial;
    for step in serde_json::from_str::<Vec<Step>>(TRACE).unwrap() {
        let Some(expected) = step.delivered.iter().find(|r| r.id == 20) else { continue };
        let cause = if step.press == Some(20) { Event::Use(1) } else { Event::Wake };
        life = lamp.respond(1, &[], &life, step.tick, cause).unwrap();
        assert_eq!((life.form, &life.state, life.stock, life.last, life.wake_at),
            (expected.form, &expected.state, expected.stock, expected.last, expected.wake.map(|w| w.0)), "tick {}", step.tick);
    }
    let error = lamp.respond(1, &[], &life, 600, Event::Use(1)).unwrap_err();
    assert!(error.to_string().contains("exhausted"), "{error}");
}
