//! A tiny independent producer of the region ABI. Each response scribbles on
//! its own memory. Every subsequent call must still see the initial image.
mod made_wrong;
use plateau_engine::Limits;
use plateau_engine::compose::CompiledElement;
use plateau_engine::wasm::life::Event;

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
        "(i32.store8 (i32.const 269) (i32.const 1))", // unsupported event
        "(i32.store (i32.const 280) (i32.const 1))", // unsupported probe
        // A second copy of the same form id.
        "(i32.store (i32.const 132) (i32.const 2))
         (memory.copy (i32.const 284) (i32.const 256) (i32.const 28))",
        // Copy the valid id and name, then declare a non-finite upper bound.
        "(i32.store (i32.const 136) (i32.const 320))
         (i32.store (i32.const 140) (i32.const 1))
         (memory.copy (i32.const 320) (i32.const 256) (i32.const 12))
         (f32.store (i32.const 336) (f32.const inf))",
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
        let initial = el.initial(1, &[], 1, 0, 0).unwrap();
        assert!(el.respond(1, &[], &initial, 1, Event::Wake).is_err(), "{statement}");
        let next = el.respond(1, &[], &initial, 2, Event::Wake).unwrap();
        assert_eq!(next.last, 2);
        assert_eq!(next.wake_at, None);
        assert_eq!(initial.wake_at, Some(1));
    }
}

#[test]
fn the_state_limit_is_inclusive_and_out_of_bounds_bytes_are_refused() {
    let at_limit = module("(i32.store (i32.const 528) (i32.const 4096))");
    let el = CompiledElement::load("fixture", &at_limit, Limits::default()).unwrap();
    let life = el.initial(1, &[], 1, 0, 0).unwrap();
    assert_eq!(el.respond(1, &[], &life, 1, Event::Wake).unwrap().state.len(), 4096);
    let outside = module("(i32.store (i32.const 524) (i32.const -1)) (i32.store (i32.const 528) (i32.const 1))");
    let el = CompiledElement::load("fixture", &outside, Limits::default()).unwrap();
    assert!(el.respond(1, &[], &life, 1, Event::Wake).is_err());
}

#[test]
fn a_trap_retries_once_then_parks_without_blocking_a_neighbour() {
    use plateau_engine::body::Body;
    use plateau_engine::edit::{SavedTile, WorldSave};
    use plateau_engine::live::{Action, Actor, World, lives::{Refusal, WAKES_PER_OWNER}};
    use plateau_engine::modules::ModuleCheck;

    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("retry");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("ground.wasm"), made_wrong::module(made_wrong::GROUND)).unwrap();
    std::fs::write(root.join("good.wasm"), module("nop")).unwrap();
    std::fs::write(root.join("bad.wasm"), module("unreachable")).unwrap();
    let mut save = WorldSave::new("Clock", 1, vec![]);
    save.tiles.push(SavedTile {
        at: [0, 0],
        module: "ground.wasm".into(),
        seed: 1,
    });
    let open = |save| World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, 1.7).unwrap().0;
    let mut world = open(save);
    let mut body = Body::of_size(1.7);
    // Every trap spends one of Ann's slots. Her next wake waits, but Bea's runs.
    let waiting = WAKES_PER_OWNER as u32 + 1;
    for id in 1..=waiting + 1 {
        let (owner, name) = if id <= waiting { ("ann", "bad.wasm") } else { ("bea", "good.wasm") };
        let place = Action::Place {
            module: name.into(),
            pos: [20.0, 0.0, 24.0],
            yaw: 0.0,
            rot: None,
            scale: 1.0,
            fitted: false,
            opening: None,
            seed: None,
            params: vec![],
        };
        let outcome = world.apply_settled(Actor { id: owner, body: &mut body }, place);
        assert!(outcome.is_done(), "{outcome:?}");
    }
    world.apply(Actor { id: "ann", body: &mut body }, Action::Advance { ticks: 1 });
    assert_eq!(world.life(waiting + 1).unwrap().value.last, 1);
    assert_eq!(world.life(waiting).unwrap().refusal, None);
    assert_eq!(world.life(waiting).unwrap().value.wake_at, Some(1));
    let failed = world.life(1).unwrap();
    assert_eq!(failed.refusal, Some(Refusal::Failed));
    assert_eq!(failed.value.last, 0);
    assert_eq!(failed.value.wake_at, Some(61));
    let mut cold = open(WorldSave::from_text(&world.to_save().to_text()).unwrap());
    for _ in 0..15 {
        cold.apply(Actor { id: "ann", body: &mut body }, Action::Advance { ticks: 4 });
    }
    // The test guest succeeds only at tick 2.
    assert_eq!(cold.life(waiting).unwrap().value.last, 2);
    let parked = cold.life(1).unwrap();
    assert_eq!(parked.value.last, 0);
    assert_eq!(parked.value.wake_at, None);
    assert_eq!(parked.refusal, Some(Refusal::Failed));
}

mod guest;

#[test]
fn the_host_checks_spend_light_and_deadline_even_when_the_guest_accepts_everything() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("bad-light");
    guest::build_element(&dir, "bad-light", include_str!("corpus/smart/bad-light.rs"));
    let bytes = std::fs::read(dir.join("elements/modules/bad-light.wasm")).unwrap();
    let el = CompiledElement::load("fixture", &bytes, Limits::default()).unwrap();
    let original = el.initial(1, &[], 7, 0, 300).unwrap();
    for (tick, reason) in [(60, "debit"), (61, "light command"), (62, "light command"), (63, "deadline")] {
        let err = el.respond(1, &[], &original, tick, Event::Wake).unwrap_err();
        assert!(err.to_string().contains(reason), "{tick}: {err}");
    }
    assert_eq!(original.stock, 300);
    let valid = el.respond(1, &[], &original, 64, Event::Wake).unwrap();
    assert_eq!((valid.stock, valid.wake_at), (236, Some(124)));
}
