//! I4: the tests an entry carries, run on open ground. The carried ones keep theirs; what a test
//! asks and is not so is told with the step it was asked at; and a test that asks nothing, too
//! much, or what a thing of its kind has not, is refused before it is run.
use std::path::{Path, PathBuf};

use plateau_engine::gallery::Kind;
use plateau_engine::revision::{GROUND, facts, try_tests};
use plateau_engine::trial::{Tests, Tried, run, stands};

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn module(path: &str) -> Vec<u8> {
    std::fs::read(repo().join(path)).unwrap()
}

/// How `steps` go for the carried `path`.
fn tried(path: &str, kind: Kind, case: &str) -> Result<Tried, String> {
    let tests: Tests = serde_json::from_str(&format!("{{\"cases\": [{case}]}}")).map_err(|e| e.to_string())?;
    let stem = Path::new(path).file_stem().unwrap().to_str().unwrap();
    Ok(run(&module(GROUND), &module(path), kind, stem, &tests)?.remove(0))
}

fn oak(steps: &str) -> Result<Tried, String> {
    tried("elements/modules/spreading-oak.wasm", Kind::Element, &format!("{{\"name\": \"it\", \"scale\": 0.5, \"wet\": true, \"steps\": [{steps}]}}"))
}

fn broke(t: Result<Tried, String>) -> String {
    t.unwrap().broke.expect("it is not so")
}

#[test]
fn everything_carried_keeps_the_tests_beside_its_source() {
    let mut run = 0;
    for (folder, kind) in [("elements", Kind::Element), ("characters", Kind::Character)] {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(repo().join(folder)).unwrap().flatten().map(|e| e.path()).filter(|p| p.join("tests.json").is_file()).collect();
        dirs.sort();
        for dir in dirs {
            let name = dir.file_name().unwrap().to_str().unwrap();
            let text = std::fs::read_to_string(dir.join("tests.json")).unwrap();
            let tests: Tests = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(serde_json::from_str::<Tests>(&serde_json::to_string(&tests).unwrap()).unwrap(), tests, "kept as it is written");
            let bytes = module(&format!("{folder}/modules/{name}.wasm"));
            let tried = try_tests(repo(), &bytes, kind, name, &tests).unwrap();
            assert_eq!(tried.len(), tests.cases.len());
            assert!(tried.iter().all(|t| t.broke.is_none()), "{name}: {tried:?}");
            assert_eq!(try_tests(repo(), &bytes, kind, name, &tests).unwrap(), tried, "{name} comes to the same again");
            assert!(facts(&bytes, kind, name, &tests).unwrap().len() > tests.cases.len());
            run += tried.len();
        }
    }
    assert!(run >= 8, "only {run} tests");
}

#[test]
fn what_is_not_so_is_told_with_its_step() {
    assert_eq!(broke(oak("{\"wait\": 0.5}, {\"expect\": {\"form\": \"a pine\"}}")), "step 2: it is \"an old oak\", not \"a pine\"");
    assert_eq!(broke(oak("{\"expect\": {\"solid\": [[0, 1, 0], [3, 1, 3]]}}")), "step 1: [3.0, 1.0, 3.0] is open, not solid");
    assert_eq!(broke(oak("{\"expect\": {\"open\": [[0, 1, 0]]}}")), "step 1: [0.0, 1.0, 0.0] is solid, not open");
    assert!(broke(oak("{\"expect\": {\"tall\": [1, 2]}}")).starts_with("step 1: it is this tall (m): "));
    assert!(broke(oak("{\"expect\": {\"can\": [\"grows\", \"seat\"]}}")).starts_with("step 1: it has no `seat` (it has grows"));
    assert!(broke(oak("{\"carve\": {\"at\": [9, 1, 9], \"radius\": 0.1}}, {\"expect\": {\"form\": \"an old oak\"}}")).starts_with("step 1: there is nothing within 0.1 m"));
    // One that does not fit where it grows is told so, not left out.
    let whole = tried("elements/modules/spreading-oak.wasm", Kind::Element, "{\"name\": \"whole\", \"steps\": [{\"expect\": {\"form\": \"an old oak\"}}]}");
    assert!(broke(whole).contains("Its room here is 4 m"));
    let given = tried("elements/modules/tree.wasm", Kind::Element, "{\"name\": \"given\", \"params\": {\"speed\": 2}, \"steps\": [{\"expect\": {\"can\": [\"solid\"]}}]}");
    assert_eq!(broke(given), "it declares no parameter \"speed\"");
    let plain = |expect: &str| tried("characters/modules/plain-person.wasm", Kind::Character, &format!("{{\"name\": \"it\", \"steps\": [{{\"walk\": 1}}, {{\"expect\": {expect}}}]}}"));
    assert!(broke(plain("{\"went\": [5, 9]}")).starts_with("step 2: it went (m) "));
    assert!(broke(plain("{\"carries\": [1, 2]}")).starts_with("step 2: it carries (kg) 1400"));
    assert_eq!(plain("{\"tall\": [1.7, 1.7], \"went\": [1, 1.5]}").unwrap().broke, None);
}

#[test]
fn a_test_that_can_ask_nothing_is_not_run() {
    for (steps, why) in [
        ("", "1 to 32 steps"),
        ("{\"wait\": 1}", "it expects nothing"),
        ("{\"expect\": {}}", "it expects nothing"),
        ("{\"wait\": 601}, {\"expect\": {\"form\": \"an old oak\"}}", "0 to 600 s"),
        ("{\"wait\": 400}, {\"wait\": 400}, {\"expect\": {\"form\": \"an old oak\"}}", "it runs 800 s, at most 600"),
        ("{\"walk\": 1}, {\"expect\": {\"form\": \"an old oak\"}}", "an element does not walk"),
        ("{\"expect\": {\"went\": [0, 1]}}", "it expects what no element has"),
        ("{\"expect\": {\"tall\": [2, 1]}}", "it expects what no number can be"),
        ("{\"carve\": {\"at\": [0, 1, 0], \"radius\": 0}}, {\"expect\": {\"form\": \"an old oak\"}}", "it carves or puts a stone where it cannot"),
        ("{\"expect\": {\"piece\": 1}}", "it expects nothing"),
        ("{\"expect\": {\"can\": [\"fly\"]}}", "no element is ever seen to `fly` (it may be or have: burns, carvable"),
        ("{\"guest\": {\"at\": [0, 0, 0], \"size\": 9, \"stay\": 1}}, {\"expect\": {\"form\": \"an old oak\"}}", "0.0085 to 4 m tall"),
        ("{\"refused\": {\"wait\": 1}}, {\"expect\": {\"form\": \"an old oak\"}}", "can be refused, not that 1 s pass"),
        ("{\"expect\": {\"colour\": \"red\"}}", "unknown field `colour`"),
        ("{\"burn\": 1}", "unknown variant `burn`"),
    ] {
        let said = oak(steps).unwrap_err();
        assert!(said.contains(why), "{steps}: {said}");
    }
    let twice: Tests = serde_json::from_str("{\"cases\": [{\"name\": \"a\", \"steps\": [{\"expect\": {\"can\": [\"solid\"]}}]}, {\"name\": \"a\", \"steps\": [{\"expect\": {\"can\": [\"solid\"]}}]}]}").unwrap();
    assert_eq!(twice.check(Kind::Element).unwrap_err(), "two tests are named \"a\"");
}

/// `case` of the carried element `name`, as it went.
fn went(name: &str, case: &str) -> Tried {
    let t = tried(&format!("elements/modules/{name}.wasm"), Kind::Element, &format!("{{\"name\": \"it\", {case}}}")).unwrap();
    println!("{}", t.saw.join("\n"));
    t
}

#[test]
fn a_cut_tree_is_asked_piece_by_piece_and_what_can_grow_again_does() {
    let t = went("growing-oak", r#""wet": true, "params": {"body revision": 2}, "steps": [
        {"expect": {"form": "mature oak", "tall": [3, 4], "can": ["climb", "grows"]}},
        {"cut": {"at": [0, 0.55, 0]}},
        {"expect": {"form": "oak stump", "alive": true, "tall": [0.4, 0.7], "solid": [[0, 0.3, 0]], "open": [[0, 1, 0]]}},
        {"expect": {"piece": 1, "alive": false, "solid": [[0, 1, 0]], "open": [[0, 0.3, 0]]}},
        {"take": 1},
        {"wait": 3},
        {"expect": {"form": "resprouted oak", "grew": [0, 0.3]}}
    ]"#);
    assert_eq!(t.broke, None);
    assert!(t.saw[1].starts_with("step 2, it is sawn through at [0.0, 0.55, 0.0]: \"oak stump\"") && t.saw[1].contains("; piece 1 without life, "), "{:?}", t.saw);
    // Its own trunk left lying on it, it stops after a second try.
    let t = went("growing-oak", r#""wet": true, "params": {"body revision": 2}, "steps": [{"cut": {"at": [0, 0.55, 0]}}, {"wait": 3}, {"expect": {"form": "oak stump"}}]"#);
    assert_eq!(t.broke, None);
    assert!(t.saw[2].contains("(stopped: unsupported attachment)"), "{:?}", t.saw);
    // The same in dry ground: it lives, and does not sprout.
    let t = went("growing-oak", r#""params": {"body revision": 2}, "steps": [{"cut": {"at": [0, 0.55, 0]}}, {"take": 1}, {"wait": 5}, {"expect": {"form": "resprouted oak"}}]"#);
    assert_eq!(t.broke.as_deref(), Some("step 4: it is \"oak stump\", not \"resprouted oak\""));
    // How it came to that goes with what broke.
    assert_eq!(t.told().len(), 1 + t.saw.len());
}

#[test]
fn someone_in_the_way_or_a_stone_stops_growth_and_it_goes_on_when_they_are_gone() {
    let t = went("growing-oak", r#""wet": true, "steps": [
        {"guest": {"at": [0, 0.12, 0], "size": 0.17, "stay": 1.5}},
        {"expect": {"form": "acorn"}},
        {"wait": 1},
        {"expect": {"form": "sapling", "grew": [0.1, 0.3]}}
    ]"#);
    assert_eq!(t.broke, None);
    // Someone having come by, the one who tries it does as they did before.
    let t = went("growing-oak", r#""params": {"body revision": 2}, "steps": [
        {"guest": {"at": [2, 0, 0], "size": 1.7, "stay": 0.1}},
        {"carve": {"at": [0, 0.8, 0.12], "radius": 0.06}},
        {"block": {"at": [2, 0, 0], "radius": 0.3}},
        {"cut": {"at": [0, 0.55, 0]}},
        {"expect": {"form": "oak stump"}}
    ]"#);
    assert_eq!(t.broke, None);
    let t = went("growing-oak", r#""wet": true, "steps": [{"block": {"at": [0, 0.6, 0], "radius": 0.4}}, {"wait": 6}, {"expect": {"form": "acorn"}}]"#);
    assert_eq!(t.broke, None);
}

#[test]
fn a_lantern_and_a_lamp_are_pressed() {
    let t = went("lantern", r#""steps": [{"expect": {"lit": true}}, {"press": 1}, {"expect": {"lit": false}}, {"press": 1}, {"wait": 0.5}, {"expect": {"lit": true}}]"#);
    assert_eq!(t.broke, None);
    let t = went("lamp", r#""steps": [{"wait": 1}, {"press": 1}, {"expect": {"lit": false, "alive": true}}, {"press": 1}, {"wait": 7}, {"expect": {"lit": false}}, {"refused": {"press": 1}}]"#);
    assert_eq!(t.broke, None);
    let t = went("lantern", r#""steps": [{"press": 4}, {"expect": {"lit": false}}]"#);
    assert_eq!(t.broke.as_deref(), Some("step 1: it shows no instance 4 to press (it has 1)"));
}

#[test]
fn what_it_offers_is_asked_of_it_as_it_is() {
    // The acorn has nothing to climb by; the oak it becomes has.
    let t = went("growing-oak", r#""wet": true, "steps": [{"wait": 3}, {"expect": {"form": "mature oak", "can": ["climb"]}}]"#);
    assert_eq!(t.broke, None);
    let t = went("growing-oak", r#""steps": [{"wait": 3}, {"expect": {"can": ["climb"]}}]"#);
    assert_eq!(t.broke.as_deref(), Some("step 2: it has no `climb` (it has grows, lifecycle, solid)"));
    assert_eq!(went("bench", r#""steps": [{"expect": {"can": ["seat"]}}]"#).broke, None);
}

#[test]
fn only_what_the_world_refuses_is_refused() {
    // A tiny's saw does not go through a grown oak; a person's does, so that is not refused.
    let saw = |size: f32| went("growing-oak", &format!(r#""size": {size}, "params": {{"body revision": 2}}, "steps": [{{"refused": {{"cut": {{"at": [0, 0.55, 0]}}}}}}, {{"expect": {{"form": "mature oak"}}}}]"#)).broke;
    assert_eq!(saw(0.017), None);
    assert_eq!(saw(1.7).as_deref(), Some("step 1: it was not refused that it is sawn through at [0.0, 0.55, 0.0]"));
    // What cannot be asked shows nothing.
    for (step, why) in [
        (r#"{"press": 9}"#, "it shows no instance 9 to press"),
        (r#"{"take": 3}"#, "it has no piece 3: it was not cut"),
        (r#"{"carve": {"at": [9, 9, 9], "radius": 0.1}}"#, "there is nothing within 0.1 m"),
    ] {
        let broke = went("lantern", &format!(r#""steps": [{{"refused": {step}}}, {{"expect": {{"lit": true}}}}]"#)).broke.unwrap();
        assert!(broke.contains(why), "{step}: {broke}");
    }
}

#[test]
fn a_thing_is_set_out_to_be_walked_about() {
    use plateau_engine::live::World;
    use plateau_engine::modules::ModuleCheck;
    let open = |module: &str| {
        let (save, stands) = stands(repo(), GROUND, module, Kind::Element, None, "ann").unwrap();
        let (world, _) = World::open(save, None, repo(), plateau_engine::Limits::default(), ModuleCheck::Strict, 1.7).unwrap();
        (world, stands)
    };
    // What grows does so in a puddle, and neither in the dry nor under a stone.
    let (mut world, oaks) = open("elements/modules/growing-oak.wasm");
    assert_eq!(oaks.iter().map(|s| s.set).collect::<Vec<_>>(), ["in dry ground", "in a puddle", "under a stone"]);
    let mut body = plateau_engine::body::Body::of_size(1.7);
    body.feet = [32.0, 5.0, 50.0];
    let ps = plateau_engine::PlayerState::default();
    for _ in 0..60 {
        world.tick(4.0 / 60.0, plateau_engine::live::Actor { id: "ann", body: &mut body }, &ps, 0, 0);
    }
    let forms: Vec<String> = oaks.iter().map(|s| world.reading(s.id, None).unwrap().stage).collect();
    assert_eq!(forms, ["acorn", "mature oak", "sapling"]);
    // What does not is set out twice.
    let (world, benches) = open("elements/modules/bench.wasm");
    assert_eq!(benches.iter().map(|s| s.set).collect::<Vec<_>>(), ["in dry ground", "in a puddle"]);
    assert!(benches.iter().all(|s| world.find(s.id).is_some() && world.owner_of(s.id) == Some("ann")));
}

#[test]
fn inert_pieces_do_not_offer_their_parents_lifecycle() {
    for capability in ["grows", "lifecycle"] {
        let t = went("growing-oak", &format!(r#""wet": true, "params": {{"body revision": 2}}, "steps": [
            {{"cut": {{"at": [0, 0.55, 0]}}}},
            {{"expect": {{"alive": true, "can": ["grows", "lifecycle"]}}}},
            {{"expect": {{"piece": 1, "alive": false, "can": ["{capability}"]}}}}
        ]"#));
        assert!(t.broke.unwrap().starts_with(&format!("step 3: it has no `{capability}`")));
    }
    let base = went("lamp", r#""steps": [
        {"cut": {"at": [0, 0.22, 0]}},
        {"expect": {"alive": true, "can": ["lifecycle"]}},
        {"expect": {"can": ["use"]}}
    ]"#);
    assert!(base.broke.unwrap().starts_with("step 3: it has no `use`"));
}

/// What a thing does with others is seen in its bytes, and found by (ISLAND_PLAN.md, I5).
#[test]
fn what_a_tool_an_engine_and_a_hand_can_do_is_seen_in_them() {
    use plateau_engine::gallery::{Kind, observe};
    let of = |kind: Kind, folder: &str, name: &str| {
        let bytes = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../{folder}/modules/{name}.wasm"))).unwrap();
        observe(&bytes, kind, name).unwrap().capabilities
    };
    for (name, has) in [
        ("shovel", vec!["dig", "grip"]),
        ("shovel-shaft", vec!["grip", "socket"]),
        ("excavator", vec!["dig", "seat", "tank"]),
        ("saw-bench", vec!["mill", "shaft"]),
        ("torch", vec!["grip", "heat", "kindle"]),
        ("wildflower", vec!["burns", "grows", "seeds"]),
    ] {
        let seen = of(Kind::Element, "elements", name);
        assert!(has.iter().all(|h| seen.contains(&h.to_string())), "{name}: {seen:?}");
        let said = plateau_engine::gallery::ELEMENT_CAPABILITIES;
        assert!(seen.iter().all(|s| said.contains(&s.as_str()) || s.contains(' ')), "{name}: {seen:?}");
    }
    assert!(of(Kind::Character, "characters", "digger").contains(&"hold".to_string()));
    assert!(!of(Kind::Character, "characters", "plain-person").contains(&"hold".to_string()));
}
