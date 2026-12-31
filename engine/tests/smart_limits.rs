//! A tiny independent producer of the region ABI. Each response scribbles on
//! its own memory. Every subsequent call must still see the initial image.
mod made_wrong;
use plateau_engine::Limits;
use plateau_engine::body::Body;
use plateau_engine::compose::CompiledElement;
use plateau_engine::edit::{SavedTile, WorldSave};
use plateau_engine::live::lives::{Refusal, WAKES_PER_OWNER};
use plateau_engine::live::{Action, Actor, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::wasm::life::{Event, Sample};

fn module(statement: &str) -> Vec<u8> {
    with_declaration("nop", statement)
}

fn with_declaration(declaration: &str, statement: &str) -> Vec<u8> {
    let base = made_wrong::area(made_wrong::GROUND);
    let base = base.trim_end().strip_suffix(')').unwrap();
    let source = format!(
        r#"{base}
        (func (export "describe-forms") (result i32)
          (i32.store (i32.const 128) (i32.const 256))
          (i32.store (i32.const 132) (i32.const 1))
          (i32.store (i32.const 256) (i32.const 1))
          (i32.store (i32.const 260) (i32.const 2048))
          (i32.store (i32.const 264) (i32.const 1))
          {declaration}
          (i32.const 128))
        (func (export "cabi_post_describe-forms") (param i32))
        (func (export "initial") (param i64 i32 i32 i32 i64 i64 i32 i64 i32 i32 i32) (result i32)
          (i32.store (i32.const 520) (i32.const 1))
          (i32.store (i32.const 536) (i32.const 1))
          (i64.store (i32.const 544) (i64.const 1))
          (i32.const 512))
        (func (export "cabi_post_initial") (param i32))
        (func (export "validate-life") (param i64 i32 i32 i32 i32 i32) (result i32)
          (i32.const 768))
        (func (export "respond") (param i64 i32 i32 i32 i32 i32 i32 i32 i64 i64 i32 i64 i32 i32 i32) (result i32)
          (if (i32.load (i32.const 800)) (then unreachable))
          (i32.store (i32.const 800) (i32.const 1))
          (i32.store (i32.const 520) (i32.const 1))
          (if (i64.ne (local.get 8) (i64.const 2)) (then {statement}))
          (i32.const 512))
        (func (export "cabi_post_respond") (param i32))
    )"#
    );
    wat::parse_str(source).unwrap()
}

#[test]
fn malformed_declarations_fail_before_placement() {
    for bad in [
        "(i32.store (i32.const 132) (i32.const 33))", // too many forms
        "(i32.store (i32.const 256) (i32.const 0))", // reserved id
        "(i32.store (i32.const 264) (i32.const 0))", // empty name
        "(i32.store8 (i32.const 268) (i32.const 2))", // invalid boolean
        "(i32.store8 (i32.const 269) (i32.const 1))", // immersion without a site
        "(i32.store8 (i32.const 270) (i32.const 1))", // unsupported support subscription
        "(i32.store (i32.const 280) (i32.const 1))", // probe with reserved id zero
        // A second copy of the same form id.
        "(i32.store (i32.const 132) (i32.const 2))
         (memory.copy (i32.const 284) (i32.const 256) (i32.const 28))",
        // Copy the valid id and name, then declare a non-finite upper bound.
        "(i32.store (i32.const 136) (i32.const 320))
         (i32.store (i32.const 140) (i32.const 1))
         (memory.copy (i32.const 320) (i32.const 256) (i32.const 12))
         (f32.store (i32.const 336) (f32.const inf))",
        // A body that never grows asks for no room.
        "(i32.store8 (i32.const 144) (i32.const 1))",
        // An invalid option tag for the mature size.
        "(i32.store8 (i32.const 144) (i32.const 2))",
    ] {
        let bytes = with_declaration(bad, "nop");
        assert!(CompiledElement::load("fixture", &bytes, Limits::default()).is_err(), "{bad}");
    }
}

#[test]
fn traps_excess_outputs_and_bad_proposals_cannot_change_a_life() {
    for statement in [
        "unreachable",
        "(loop br 0)",
        "(i32.store (i32.const 520) (i32.const 2))",
        "(i32.store (i32.const 528) (i32.const 4097))",
        "(i32.store (i32.const 536) (i32.const 1))",
        "(i32.store (i32.const 552) (i32.const 1))",
        "(i32.store (i32.const 560) (i32.const 1))",
        "(i32.store (i32.const 568) (i32.const 1))",
        "(i32.store (i32.const 576) (i32.const 1))",
    ] {
        let el = CompiledElement::load("fixture", &module(statement), Limits::default()).unwrap();
        let initial = el.initial(1, &[], 1, 0, 0, &[]).unwrap();
        assert!(el.respond(1, &[], &initial, 1, Event::Wake, &[]).is_err(), "{statement}");
        let (next, _) = el.respond(1, &[], &initial, 2, Event::Wake, &[]).unwrap();
        assert_eq!(next.last, 2);
        assert_eq!(next.wake_at, None);
        assert_eq!(initial.wake_at, Some(1));
    }
}

#[test]
fn the_state_limit_is_inclusive_and_out_of_bounds_bytes_are_refused() {
    let at_limit = module("(i32.store (i32.const 528) (i32.const 4096))");
    let el = CompiledElement::load("fixture", &at_limit, Limits::default()).unwrap();
    let life = el.initial(1, &[], 1, 0, 0, &[]).unwrap();
    assert_eq!(el.respond(1, &[], &life, 1, Event::Wake, &[]).unwrap().0.state.len(), 4096);
    let outside = module("(i32.store (i32.const 524) (i32.const -1)) (i32.store (i32.const 528) (i32.const 1))");
    let el = CompiledElement::load("fixture", &outside, Limits::default()).unwrap();
    assert!(el.respond(1, &[], &life, 1, Event::Wake, &[]).is_err());
}

fn open(root: &std::path::Path, save: WorldSave) -> World {
    World::open(save, None, root, Limits::default(), ModuleCheck::Strict, 1.7).unwrap().0
}

fn clock_world(root: &std::path::Path) -> World {
    std::fs::write(root.join("ground.wasm"), made_wrong::module(made_wrong::GROUND)).unwrap();
    let mut save = WorldSave::new("Clock", 1, vec![]);
    save.tiles.push(SavedTile { at: [0, 0], module: "ground.wasm".into(), seed: 1 });
    open(root, save)
}

fn place(world: &mut World, body: &mut Body, owner: &str, name: &str) {
    let place = Action::Place {
        module: name.into(),
        pos: [20.0 + world.next_id as f32, 0.0, 24.0],
        yaw: 0.0,
        rot: None,
        scale: 1.0,
        fitted: false,
        opening: None,
        seed: None,
        params: vec![],
    };
    let outcome = world.apply_settled(Actor { id: owner, body }, place);
    assert!(outcome.is_done(), "{outcome:?}");
}

#[test]
fn a_trap_retries_once_then_parks_without_blocking_a_neighbour() {
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("retry");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("good.wasm"), module("nop")).unwrap();
    std::fs::write(root.join("bad.wasm"), module("unreachable")).unwrap();
    let mut world = clock_world(&root);
    let mut body = Body::of_size(1.7);
    // Every trap spends one of Ann's slots. Her next wake waits, but Bea's runs.
    let waiting = WAKES_PER_OWNER as u32 + 1;
    for id in 1..=waiting + 1 {
        let (owner, name) = if id <= waiting { ("ann", "bad.wasm") } else { ("bea", "good.wasm") };
        place(&mut world, &mut body, owner, name);
    }
    world.apply(Actor { id: "ann", body: &mut body }, Action::Advance { ticks: 1 });
    assert_eq!(world.life(waiting + 1).unwrap().value.last, 1);
    assert_eq!(world.life(waiting).unwrap().refusal, None);
    assert_eq!(world.life(waiting).unwrap().value.wake_at, Some(1));
    let retry = |generation| Action::Reactivate { id: 1, generation };
    let failed = world.life(1).unwrap().clone();
    assert_eq!(failed.refusal, Some(Refusal::Failed));
    assert_eq!(failed.value.last, 0);
    assert_eq!(failed.value.wake_at, Some(61));
    // A player cannot bring forward the automatic retry or wake a healthy sleeper.
    let early = world.apply(Actor { id: "ann", body: &mut body }, retry(failed.generation));
    assert!(early.said().unwrap().contains("already scheduled"));
    let sleeping = Action::Reactivate { id: waiting + 1, generation: 2 };
    let asleep = world.apply(Actor { id: "bea", body: &mut body }, sleeping);
    assert!(asleep.said().unwrap().contains("asleep"));
    assert_eq!(world.life(1), Some(&failed));
    let mut cold = open(&root, WorldSave::from_text(&world.to_save().to_text()).unwrap());
    for _ in 0..15 {
        cold.apply(Actor { id: "ann", body: &mut body }, Action::Advance { ticks: 4 });
    }
    // The test guest succeeds only at tick 2.
    assert_eq!(cold.life(waiting).unwrap().value.last, 2);
    let parked = cold.life(1).unwrap().clone();
    assert_eq!(parked.value.last, 0);
    assert_eq!(parked.value.wake_at, None);
    assert_eq!(parked.refusal, Some(Refusal::Failed));
    let notices = cold.take_changes().told;
    assert_eq!(notices.len(), WAKES_PER_OWNER);
    assert!(notices.iter().all(|n| n.player == "ann" && n.said.is_some()));

    let mut cold = open(&root, WorldSave::from_text(&cold.to_save().to_text()).unwrap());
    let denied = cold.apply(Actor { id: "bea", body: &mut body }, retry(parked.generation));
    assert!(denied.said().unwrap().contains("only the owner"));
    assert_eq!(cold.life(1), Some(&parked));
    assert!(cold.apply(Actor { id: "ann", body: &mut body }, retry(parked.generation)).is_done());
    let pending = cold.life(1).unwrap().clone();
    assert_eq!(pending.value.wake_at, Some(62));
    assert_eq!(pending.refusal, parked.refusal);
    assert!(pending.sequence > failed.sequence);
    assert!(!cold.apply(Actor { id: "ann", body: &mut body }, retry(parked.generation)).is_done());
    assert_eq!(cold.life(1), Some(&pending));

    // The trap on the explicit attempt cannot grant a further automatic retry.
    cold.apply(Actor { id: "ann", body: &mut body }, Action::Advance { ticks: 1 });
    assert_eq!(cold.life(1).unwrap().value, parked.value);
    assert_eq!(cold.life(1).unwrap().generation, parked.generation + 2);
    assert!(!cold.apply(Actor { id: "ann", body: &mut body }, retry(parked.generation)).is_done());
    for _ in 0..16 {
        cold.apply(Actor { id: "ann", body: &mut body }, Action::Advance { ticks: 4 });
    }
    assert_eq!(cold.life(1).unwrap().generation, parked.generation + 2);
    assert_eq!(cold.life(1).unwrap().sequence, None);
}

mod guest;

#[test]
fn the_host_checks_spend_light_and_deadline_even_when_the_guest_accepts_everything() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("bad-light");
    guest::build_element(&dir, "bad-light", include_str!("corpus/smart/bad-light.rs"));
    let bytes = std::fs::read(dir.join("elements/modules/bad-light.wasm")).unwrap();
    let el = CompiledElement::load("fixture", &bytes, Limits::default()).unwrap();
    let original = el.initial(1, &[], 7, 0, 300, &[]).unwrap();
    for (tick, reason) in [(60, "debit"), (61, "light command"), (62, "light command"), (63, "deadline")] {
        let err = el.respond(1, &[], &original, tick, Event::Wake, &[]).unwrap_err();
        assert!(err.to_string().contains(reason), "{tick}: {err}");
    }
    assert_eq!(original.stock, 300);
    let (valid, _) = el.respond(1, &[], &original, 64, Event::Wake, &[]).unwrap();
    assert_eq!((valid.stock, valid.wake_at), (236, Some(124)));
}

#[test]
fn reactivation_shares_the_wake_budget_and_commits_once_across_restart_and_replay() {
    use plateau_engine::live::{ActionLog, replay};
    use plateau_engine::session::{Replica, Session};

    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("reactivate");
    guest::build_element(&root, "bad-light", include_str!("corpus/smart/bad-light.rs"));
    let mut world = clock_world(&root);
    let mut body = Body::of_size(1.7);
    let last = WAKES_PER_OWNER as u32 + 1;
    for _ in 1..=last {
        place(&mut world, &mut body, "ann", "elements/modules/bad-light.wasm");
    }
    // The last lamp is deferred at 60 and retries at 121. All lamps fail twice.
    for _ in 0..30 {
        world.apply(Actor { id: "ann", body: &mut body }, Action::Advance { ticks: 4 });
    }
    world.apply(Actor { id: "ann", body: &mut body }, Action::Advance { ticks: 1 });
    let parked = root.join("parked.plateau");
    world.save(&parked).unwrap();
    let restart = || open(&root, WorldSave::load(&parked).unwrap());
    let mut world = restart();
    let path = root.join("retry.jsonl");
    world.set_log(Some(ActionLog::create(&path).unwrap()));
    for id in (1..=last).rev() {
        let old = world.life(id).unwrap().clone();
        assert_eq!((old.generation, old.refusal, old.sequence), (3, Some(Refusal::Failed), None));
        let outcome = world.apply(Actor { id: "ann", body: &mut body }, Action::Reactivate { id, generation: old.generation });
        assert!(outcome.is_done(), "{outcome:?}");
        let record = world.life(id).unwrap();
        assert_eq!((record.value.last, record.value.stock, record.value.wake_at), (0, 300, Some(122)));
        assert!(!world.scene.lights.contains_key(&(id, 1)));
    }
    let pending = root.join("pending.plateau");
    world.save(&pending).unwrap();
    let mut cold = open(&root, WorldSave::load(&pending).unwrap());
    cold.apply(Actor { id: "ann", body: &mut body }, Action::Join);
    for w in [&mut world, &mut cold] {
        assert!(w.scene.lights.is_empty());
        w.apply(Actor { id: "ann", body: &mut body }, Action::Tick { ticks: 1 });
        assert_eq!(w.scene.lights.len(), WAKES_PER_OWNER);
        assert_eq!(w.life(last).unwrap().value.wake_at, Some(122));
        w.apply(Actor { id: "ann", body: &mut body }, Action::Tick { ticks: 1 });
        for id in 1..=last {
            let r = w.life(id).unwrap();
            let tick = if id == last { 123 } else { 122 };
            assert_eq!((r.generation, r.refusal), (5, None));
            assert_eq!((r.value.last, r.value.stock, r.value.wake_at), (tick, 300 - tick, Some(tick + 60)));
            assert!(w.scene.lights.contains_key(&(id, 1)));
        }
    }
    let mut again = restart();
    replay(&mut again, &ActionLog::read(&path).unwrap()).unwrap();
    assert_eq!(again.hash(), world.hash());

    // Predict the retry locally, redeliver the submission and lines, and join
    // from a checkpoint between queuing the retry and running it.
    let mut session = Session::new(restart());
    session.hash_every = 1;
    let mut ann = Replica::join("ann", &session.join("ann").unwrap(), &root, Limits::default()).unwrap();
    let (asked, guess) = ann.act(&mut body, Action::Reactivate { id: 1, generation: 3 });
    assert!(guess.unwrap().is_done());
    session.submit(asked.clone()).unwrap();
    assert!(session.submit(asked).is_none());
    session.checkpoint_every = 0;
    let mut bea = Replica::join("bea", &session.join("bea").unwrap(), &root, Limits::default()).unwrap();
    session.tick(1).unwrap();
    let lines = session.since(0).unwrap();
    for replica in [&mut ann, &mut bea] {
        replica.receive(&lines).unwrap();
        replica.receive(&lines).unwrap();
        assert_eq!(replica.world.hash(), session.world().hash());
        assert_eq!(replica.world.life(1).unwrap().value, world.life(1).unwrap().value);
    }
}

// A list in reverse ID order. ID 17 is required, so truncation must keep
// it even when a smaller optional ID has to be left out.
fn probes(n: u32) -> String {
    let mut declaration = format!(
        "(i32.store (i32.const 276) (i32.const 4096))
         (i32.store (i32.const 280) (i32.const {n}))"
    );
    for i in 0..n {
        let p = 4096 + i * 20;
        let id = n - i;
        let required = u8::from(id == 17);
        declaration += &format!(
            "(i32.store (i32.const {p}) (i32.const {id}))
             (i32.store8 offset=16 (i32.const {p}) (i32.const 1))
             (i32.store8 offset=17 (i32.const {p}) (i32.const {required}))"
        );
    }
    declaration
}

#[test]
fn immersion_needs_one_required_wet_site_and_a_matching_cause() {
    let watch = "(i32.store8 (i32.const 269) (i32.const 1))";
    let required = "(i32.store8 (i32.const 4113) (i32.const 1))";
    let load = |decl: &str| CompiledElement::load("fixture", &with_declaration(decl, "nop"), Limits::default());
    assert!(load(&(probes(1) + watch)).is_err());
    assert!(load(&(probes(2) + watch + required)).is_err());
    let occupied = "(i32.store8 (i32.const 4112) (i32.const 2))";
    assert!(load(&(probes(1) + required + occupied)).is_ok());
    assert!(load(&(probes(1) + required + occupied + watch)).is_err());
    assert!(load(&(probes(1) + required + "(i32.store8 (i32.const 269) (i32.const 2))")).is_err());
    for (decl, subscribed) in [(probes(1) + required + watch, true), (probes(1) + required, false)] {
        let el = load(&decl).unwrap();
        let life = el.initial(1, &[], 1, 0, 0, &[Some(Sample::Is(false))]).unwrap();
        assert_eq!(el.respond(1, &[], &life, 1, Event::Immersion(true), &[Some(Sample::Is(true))]).is_ok(), subscribed);
        assert!(el.respond(1, &[], &life, 1, Event::Immersion(true), &[Some(Sample::Is(false))]).is_err());
        assert!(el.respond(1, &[], &life, 1, Event::Immersion(false), &[None]).is_err());
    }
}

#[test]
fn an_optional_missing_value_is_distinct_from_a_dry_reading() {
    let check = r#"
        (if (i32.ne (local.get 13) (i32.const 2)) (then unreachable))
        (if (i32.ne (local.get 14) (i32.const 1)) (then unreachable))
        (if (i32.ne (i32.load (local.get 12)) (i32.const 0x00000001)) (then unreachable))
        (if (i32.ne (i32.load offset=12 (local.get 12)) (i32.const 0x00010002)) (then unreachable))
    "#;
    let el = CompiledElement::load("fixture", &with_declaration(&probes(2), check), Limits::default()).unwrap();
    let values = [None, Some(Sample::Is(false))];
    let life = el.initial(1, &[], 1, 0, 0, &values).unwrap();
    el.respond(1, &[], &life, 1, Event::Wake, &values).unwrap();
}

#[test]
fn validate_even_omitted_probes_and_reserve_slots_for_required_readings() {
    let load = |decl: &str, check: &str| CompiledElement::load("fixture", &with_declaration(decl, check), Limits::default());
    let check = r#"
        (if (i32.ne (local.get 13) (i32.const 16)) (then unreachable))
        (if (i32.ne (local.get 14) (i32.const 1)) (then unreachable))
        (if (i32.ne (i32.load (local.get 12)) (i32.const 0x00010001)) (then unreachable))
        (if (i32.ne (i32.load offset=168 (local.get 12)) (i32.const 0x0001000f)) (then unreachable))
        (if (i32.ne (i32.load offset=180 (local.get 12)) (i32.const 0x01010011)) (then unreachable))
    "#;
    for n in [17, 32] {
        let el = load(&probes(n), check).unwrap();
        let mut values = [Some(Sample::Is(false)); 16];
        values[15] = Some(Sample::Is(true));
        let life = el.initial(1, &[], 1, 0, 0, &values).unwrap();
        el.respond(1, &[], &life, 1, Event::Wake, &values).unwrap();
        values[15] = None;
        let err = el.respond(1, &[], &life, 1, Event::Wake, &values).unwrap_err();
        assert!(err.to_string().contains("required water probe 17 unavailable"));
    }
    let mut mandatory = probes(17);
    for i in 0..17 {
        mandatory += &format!("(i32.store8 (i32.const {}) (i32.const 1))", 4113 + i * 20);
    }
    assert!(load(&mandatory, "nop").is_err());
    assert!(load(&probes(33), "nop").is_err());
    for bad in [
        "(i32.store (i32.const 276) (i32.const -4))",
        "(i32.store (i32.const 4116) (i32.const 0))",
        "(i32.store (i32.const 4116) (i32.const 15))",
        "(f32.store (i32.const 4120) (f32.const nan))",
        "(f32.store (i32.const 4120) (f32.const 4.001))",
        "(i32.store8 (i32.const 4132) (i32.const 8))",
        "(i32.store8 (i32.const 4133) (i32.const 2))",
    ] {
        assert!(load(&(probes(17) + bad), "nop").is_err(), "{bad}");
    }
}

#[test]
fn missing_required_water_refuses_placement_or_retries_without_changing_state() {
    use plateau_engine::compose::PlacementTransform;
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("required-water");
    std::fs::create_dir_all(&root).unwrap();
    let decl = probes(1) + "(i32.store8 (i32.const 4113) (i32.const 1)) (f32.store (i32.const 4100) (f32.const 4))";
    std::fs::write(root.join("required.wasm"), with_declaration(&decl, "nop")).unwrap();
    let mut world = clock_world(&root);
    let mut body = Body::of_size(1.7);
    for (x, scale, reason) in [(62.0, 1.0, "unavailable"), (20.0, 1.01, "radius")] {
        let action = Action::Place {
            module: "required.wasm".into(),
            pos: [x, 0.0, 24.0],
            yaw: 0.0, rot: None, scale, fitted: false, opening: None, seed: None, params: vec![],
        };
        let outcome = world.apply(Actor { id: "ann", body: &mut body }, action);
        assert!(outcome.said().unwrap().contains(reason), "{outcome:?}");
        assert!(world.placed.is_empty());
        assert_eq!(world.next_id, 1);
    }
    place(&mut world, &mut body, "ann", "required.wasm");
    assert!(world.relocate_placed(1, PlacementTransform::new([62.0, 0.0, 24.0], 0.0, 1.0), None));
    world.apply(Actor { id: "ann", body: &mut body }, Action::Advance { ticks: 1 });
    let r = world.life(1).unwrap();
    assert_eq!((r.refusal, r.value.last, r.value.wake_at), (Some(Refusal::Failed), 0, Some(61)));
    assert!(world.relocate_placed(1, PlacementTransform::new([21.0, 0.0, 24.0], 0.0, 1.0), None));
    for _ in 0..15 {
        world.apply(Actor { id: "ann", body: &mut body }, Action::Advance { ticks: 4 });
    }
    let r = world.life(1).unwrap();
    assert_eq!((r.refusal, r.value.last, r.value.wake_at), (None, 61, None));
}
